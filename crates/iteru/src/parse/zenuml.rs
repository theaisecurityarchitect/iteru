//! Reads ZenUML: `zenuml`. It is a second notation for sequence diagrams,
//! written like a program, and gives the same model as `sequenceDiagram`.

use std::collections::{HashMap, HashSet};

use super::{Cursor, Marks, accessibility, excerpt};
use crate::error::{Error, Result};
use crate::geom::Color;
use crate::limits::Limits;
use crate::model::{
    BlockKind, Diagram, MessageHead, MessageLine, Meta, NotePosition, Participant, ParticipantBox,
    ParticipantKind, Section, SeqEvent, Sequence,
};
use crate::text::marked;

/// Who calls when nobody is named: the one who starts it all.
const STARTER: &str = "_STARTER_";

/// The icon for a word behind an `@` that is no kind of participant. Names
/// of cloud services lead to what they do, not to the signs of their makers;
/// other words are taken as the name of an icon.
fn icon_of(word: &str) -> &str {
    const SERVICES: &[(&str, &[&str])] = &[
        ("code", &["lambda", "function", "cloudrun", "apprunner"]),
        (
            "server",
            &[
                "ec2",
                "ecs",
                "eks",
                "compute",
                "vm",
                "fargate",
                "kubernetes",
                "aks",
                "gke",
            ],
        ),
        ("archive", &["s3", "bucket", "storage", "blob", "efs"]),
        (
            "database",
            &[
                "rds",
                "dynamo",
                "aurora",
                "redshift",
                "cosmos",
                "sql",
                "redis",
                "cache",
                "firestore",
                "bigquery",
            ],
        ),
        (
            "message",
            &[
                "sqs",
                "sns",
                "pubsub",
                "eventbridge",
                "servicebus",
                "eventhub",
                "kinesis",
                "kafka",
            ],
        ),
        (
            "network",
            &["gateway", "vpc", "route53", "dns", "loadbalancer", "elb"],
        ),
        ("globe", &["cloudfront", "cdn", "browser", "web"]),
        ("activity", &["cloudwatch", "monitor", "cloudtrail"]),
        (
            "shield",
            &["iam", "cognito", "waf", "activedirectory", "auth"],
        ),
        ("key", &["kms", "secret", "vault"]),
    ];
    let hit = SERVICES
        .iter()
        .find(|(_, parts)| parts.iter().any(|p| word.contains(p)));
    match hit {
        // A word that is an icon itself stays what it is.
        Some((name, _)) if crate::icons::find_built_in(word).is_none() => name,
        _ => word,
    }
}

fn fail<T>(c: &Cursor<'_>, at: usize, message: impl Into<String>, hint: &str) -> Result<T> {
    Err(Error::input(c.problem_at(at, message).hint(hint)))
}

fn word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// Who runs the code that is being read, and who called it.
#[derive(Clone, Default)]
struct Scope {
    me: Option<String>,
    caller: Option<String>,
    /// How many braces are open.
    depth: usize,
}

struct Parser<'a, 'c, 'l> {
    c: &'c mut Cursor<'a>,
    limits: &'l Limits,
    seq: Sequence,
    index: HashMap<String, usize>,
    /// Where each participant is first written.
    places: Vec<usize>,
    /// Participants something has happened to.
    used: HashSet<String>,
    starter: Option<String>,
    /// Whether the one who starts has to be added.
    hidden: bool,
    boxed: HashSet<String>,
    events: usize,
}

impl Parser<'_, '_, '_> {
    fn count(&mut self) -> Result<()> {
        self.events += 1;
        Limits::check(
            "the number of messages, notes and blocks",
            self.events,
            self.limits.max_edges,
        )
    }

    fn push(&mut self, out: &mut Vec<SeqEvent>, ev: SeqEvent) -> Result<()> {
        self.count()?;
        out.push(ev);
        Ok(())
    }

    fn participant(&mut self, name: &str, at: usize) -> Result<usize> {
        if let Some(i) = self.index.get(name) {
            return Ok(*i);
        }
        let i = self.seq.participants.len();
        Limits::check("the number of participants", i + 1, self.limits.max_nodes)?;
        self.index.insert(name.to_string(), i);
        self.places.push(at);
        self.seq.participants.push(Participant {
            id: name.to_string(),
            ..Participant::default()
        });
        Ok(i)
    }

    /// Skips blanks, line ends and remarks. Returns the remarks that stand
    /// on lines of their own.
    fn gap(&mut self) -> Option<String> {
        let mut note: Option<String> = None;
        // A remark after something on the same line is not shown.
        let mut own_line = matches!(self.c.before(), None | Some('\n'));
        loop {
            self.c.skip_space();
            if self.c.eat("//") {
                let text = self.c.take_line().trim();
                if own_line {
                    let n = note.get_or_insert_with(String::new);
                    if !n.is_empty() {
                        n.push('\n');
                    }
                    n.push_str(text);
                }
            } else if self.c.peek() == Some('\n') {
                self.c.bump();
                own_line = true;
            } else if self.c.peek() == Some(';') {
                self.c.bump();
            } else {
                return note.filter(|n| !n.trim().is_empty());
            }
        }
    }

    /// A name: a word or a text in quotes.
    fn name(&mut self) -> Result<Option<String>> {
        let at = self.c.pos();
        if self.c.peek() != Some('"') {
            let w = self.c.take_while(word_char);
            return Ok((!w.is_empty()).then(|| w.to_string()));
        }
        self.c.bump();
        let text = self.c.take_while(|ch| ch != '"' && ch != '\n');
        if !self.c.eat("\"") {
            return fail(self.c, at, "this text is not closed", "end it with \"");
        }
        if text.trim().is_empty() {
            return fail(
                self.c,
                at,
                "a name must not be empty",
                "write it like \"My service\"",
            );
        }
        Ok(Some(text.trim().to_string()))
    }

    fn needs_name(&mut self, hint: &str) -> Result<String> {
        self.c.skip_space();
        let at = self.c.pos();
        match self.name()? {
            Some(n) => Ok(n),
            None => fail(self.c, at, "a name is missing here", hint),
        }
    }

    /// What stands between an opening bracket and the one that closes it,
    /// with line ends and runs of blanks as one blank.
    fn round(&mut self) -> Result<Option<String>> {
        let at = self.c.pos();
        if !self.c.eat("(") {
            return Ok(None);
        }
        let (mut depth, mut quoted) = (1usize, false);
        let text = self.c.take_while(|ch| {
            match ch {
                '"' => quoted = !quoted,
                '(' if !quoted => depth += 1,
                ')' if !quoted => depth -= 1,
                _ => {}
            }
            depth > 0
        });
        if !self.c.eat(")") {
            return fail(self.c, at, "this bracket is not closed", "end it with )");
        }
        let text: Vec<&str> = text.split_whitespace().collect();
        Ok(Some(text.join(" ")))
    }

    /// Whether what follows, over blanks, starts with `s`. Moves nothing.
    fn next_is(&self, s: &str) -> bool {
        let mut c = self.c.clone();
        c.skip_space();
        c.starts_with(s)
    }

    /// Whether a brace opens here, also on the next line.
    fn opens(&mut self) -> bool {
        let start = self.c.pos();
        self.c.skip_blank();
        if self.c.eat("{") {
            return true;
        }
        self.c.set_pos(start);
        false
    }

    /// Reads what stands in braces. The opening one is read already.
    fn body(&mut self, scope: &Scope, open: usize) -> Result<Vec<SeqEvent>> {
        Limits::check("the nesting of blocks", scope.depth, self.limits.max_depth)?;
        let mut out = Vec::new();
        loop {
            let note = self.gap();
            if self.c.eat("}") {
                return Ok(out);
            }
            if self.c.at_end() {
                return fail(self.c, open, "this brace is not closed", "end it with }");
            }
            self.noted(note, scope, &mut out)?;
        }
    }

    fn must_open(&mut self, scope: &Scope, word: &str) -> Result<Vec<SeqEvent>> {
        let at = self.c.pos();
        if !self.opens() {
            return fail(
                self.c,
                at,
                format!("\"{word}\" needs braces around what happens in it"),
                "write it like while(more) { A.next() }",
            );
        }
        let inner = Scope {
            depth: scope.depth + 1,
            ..scope.clone()
        };
        self.body(&inner, at)
    }

    /// A statement with the remark above it.
    fn noted(
        &mut self,
        note: Option<String>,
        scope: &Scope,
        out: &mut Vec<SeqEvent>,
    ) -> Result<()> {
        let before = out.len();
        self.statement(scope, out)?;
        let Some(text) = note else { return Ok(()) };
        if let Some((from, to)) = out.get(before..).and_then(first_message) {
            let mut participants = vec![from.to_string()];
            if from != to {
                participants.push(to.to_string());
            }
            self.count()?;
            out.insert(
                before,
                SeqEvent::Note {
                    position: NotePosition::Over,
                    participants,
                    markdown: marked(&text),
                    text,
                },
            );
        }
        Ok(())
    }

    /// The one who does what stands here.
    fn me(&mut self, scope: &Scope) -> String {
        if let Some(me) = &scope.me {
            return me.clone();
        }
        if let Some(s) = &self.starter {
            return s.clone();
        }
        self.hidden = true;
        STARTER.to_string()
    }

    /// The end of a statement.
    fn ends(&mut self) -> Result<()> {
        self.c.skip_space();
        if self.c.at_line_end() || [";", "}", "//"].iter().any(|s| self.c.starts_with(s)) {
            return Ok(());
        }
        let at = self.c.pos();
        let rest = excerpt(self.c.line_from(at));
        fail(
            self.c,
            at,
            format!("cannot read \"{rest}\" here"),
            "write a statement on a line of its own: A.call(), A->B: text, x = A.call() or new A()",
        )
    }

    fn fragment(
        &mut self,
        kind: BlockKind,
        word: &str,
        scope: &Scope,
        out: &mut Vec<SeqEvent>,
    ) -> Result<()> {
        self.count()?;
        self.c.skip_space();
        let mut label = self.round()?.unwrap_or_default();
        if label.is_empty() {
            // A name may also stand without brackets.
            self.c.skip_space();
            label = self.name()?.unwrap_or_default();
        }
        let mut sections = vec![Section {
            label,
            events: self.must_open(scope, word)?,
        }];
        loop {
            let start = self.c.pos();
            self.gap();
            let (label, word) = match kind {
                BlockKind::Alt if self.c.eat_word("else") => {
                    self.c.skip_blank();
                    if self.c.eat_word("if") {
                        self.c.skip_space();
                        (self.round()?.unwrap_or_default(), "else if")
                    } else {
                        ("else".to_string(), "else")
                    }
                }
                BlockKind::Try if self.c.eat_word("catch") => {
                    self.c.skip_space();
                    let what = self.round()?.unwrap_or_default();
                    (format!("catch {what}").trim().to_string(), "catch")
                }
                BlockKind::Try if self.c.eat_word("finally") => ("finally".to_string(), "finally"),
                _ => {
                    self.c.set_pos(start);
                    break;
                }
            };
            Limits::check("the number of sections of a block", sections.len() + 1, 256)?;
            sections.push(Section {
                label,
                events: self.must_open(scope, word)?,
            });
        }
        out.push(SeqEvent::Block {
            kind,
            sections,
            fill: None,
        });
        Ok(())
    }

    /// The rest of a call to `to`: its text, what it does, and the answer.
    fn call(
        &mut self,
        from: String,
        to: String,
        answer: Option<String>,
        scope: &Scope,
        out: &mut Vec<SeqEvent>,
    ) -> Result<()> {
        let mut text = String::new();
        loop {
            let at = self.c.pos();
            let Some(name) = self.name()? else {
                return fail(
                    self.c,
                    at,
                    "the name of the call is missing",
                    "write it like A.call() or A.call",
                );
            };
            text.push_str(&name);
            if let Some(args) = self.round()? {
                text.push_str(&format!("({args})"));
            }
            if !self.c.eat(".") {
                break;
            }
            text.push('.');
        }
        self.used.insert(from.clone());
        self.used.insert(to.clone());
        self.push(
            out,
            SeqEvent::Message {
                from: from.clone(),
                to: to.clone(),
                text,
                line: MessageLine::Solid,
                head: MessageHead::Arrow,
                both_ways: false,
                reversed: false,
                from_center: false,
                to_center: false,
                activate: true,
                deactivate: false,
            },
        )?;
        self.inside(&from, &to, scope, out)?;
        if let Some(text) = answer {
            self.push(out, reply(&to, &from, text))?;
        }
        self.ends_activity(&to, out)
    }

    /// What happens in the braces after a call or a creation, if any.
    fn inside(
        &mut self,
        from: &str,
        to: &str,
        scope: &Scope,
        out: &mut Vec<SeqEvent>,
    ) -> Result<bool> {
        let at = self.c.pos();
        if !self.opens() {
            self.ends()?;
            return Ok(false);
        }
        let inner = Scope {
            me: Some(to.to_string()),
            caller: Some(from.to_string()),
            depth: scope.depth + 1,
        };
        out.append(&mut self.body(&inner, at)?);
        Ok(true)
    }

    /// `who` is done: with the answer, if that came last.
    fn ends_activity(&mut self, who: &str, out: &mut Vec<SeqEvent>) -> Result<()> {
        if let Some(SeqEvent::Message {
            from,
            line: MessageLine::Dotted,
            activate: false,
            deactivate: done @ false,
            ..
        }) = out.last_mut()
            && from == who
        {
            *done = true;
            return Ok(());
        }
        self.push(
            out,
            SeqEvent::Deactivate {
                participant: who.to_string(),
            },
        )
    }

    fn create(
        &mut self,
        answer: Option<String>,
        scope: &Scope,
        out: &mut Vec<SeqEvent>,
    ) -> Result<()> {
        self.c.skip_space();
        let at = self.c.pos();
        let what = self.needs_name("write it like new Order(id)")?;
        let args = self.round()?.unwrap_or_default();
        let from = self.me(scope);
        self.used.insert(from.clone());
        // `order = new Order()` makes someone called "order".
        let id = answer.clone().unwrap_or_else(|| what.clone());
        let i = self.participant(&id, at)?;
        if answer.is_some() && self.seq.participants[i].label.is_none() {
            self.seq.participants[i].label = Some(format!("{id}: {what}"));
        }
        if self.used.insert(id.clone()) {
            self.push(
                out,
                SeqEvent::Create {
                    participant: id.clone(),
                },
            )?;
        }
        self.push(
            out,
            SeqEvent::Message {
                from: from.clone(),
                to: id.clone(),
                text: format!("«create» {args}").trim().to_string(),
                line: MessageLine::Dotted,
                head: MessageHead::Open,
                both_ways: false,
                reversed: false,
                from_center: false,
                to_center: false,
                activate: false,
                deactivate: false,
            },
        )?;
        let start = out.len();
        if self.inside(&from, &id, scope, out)? && out.len() > start {
            self.count()?;
            out.insert(
                start,
                SeqEvent::Activate {
                    participant: id.clone(),
                },
            );
            self.ends_activity(&id, out)?;
        }
        Ok(())
    }

    /// `-> B: text` or `-> B.call()` after the name of the sender.
    fn arrow(
        &mut self,
        from: String,
        answer: Option<String>,
        is_reply: bool,
        scope: &Scope,
        out: &mut Vec<SeqEvent>,
    ) -> Result<()> {
        let dotted = !self.c.eat("->") && self.c.eat("-->");
        self.c.skip_space();
        let at = self.c.pos();
        let to = self.needs_name("write it like A->B: text")?;
        self.participant(&to, at)?;
        if self.c.eat(".") {
            return self.call(from, to, answer, scope, out);
        }
        self.c.skip_space();
        let text = if self.c.eat(":") {
            self.c.take_line().trim().to_string()
        } else {
            self.ends()?;
            String::new()
        };
        self.used.insert(from.clone());
        self.used.insert(to.clone());
        let ev = if is_reply {
            reply(&from, &to, text)
        } else {
            SeqEvent::Message {
                from,
                to,
                text,
                line: if dotted {
                    MessageLine::Dotted
                } else {
                    MessageLine::Solid
                },
                head: MessageHead::Open,
                both_ways: false,
                reversed: false,
                from_center: false,
                to_center: false,
                activate: false,
                deactivate: false,
            }
        };
        self.push(out, ev)
    }

    /// `@Actor A` and the like, `@Starter(A)`, `@return A->B: text`.
    fn annotated(&mut self, scope: &Scope, out: &mut Vec<SeqEvent>) -> Result<()> {
        let at = self.c.pos();
        self.c.bump();
        let word = self.c.take_while(word_char);
        match word.to_ascii_lowercase().as_str() {
            "" => fail(
                self.c,
                at,
                "a word is missing after @",
                "write it like @Actor Alice",
            ),
            "starter" => {
                let who = self.c.pos();
                let name = self.round()?.unwrap_or_default();
                let name = super::unquote(&name).trim().to_string();
                if name.is_empty() || scope.depth > 0 || !out.is_empty() {
                    return fail(
                        self.c,
                        at,
                        "@Starter names who starts, before anything happens",
                        "write it like @Starter(Alice)",
                    );
                }
                self.participant(&name, who)?;
                self.starter = Some(name);
                self.ends()
            }
            "return" | "reply" => {
                self.c.skip_blank();
                let from_at = self.c.pos();
                let from = self.needs_name("write it like @return A->B: text")?;
                self.c.skip_space();
                if !self.c.starts_with("->") && !self.c.starts_with("-->") {
                    return fail(
                        self.c,
                        at,
                        format!("@{word} stands before a message"),
                        "write it like @return A->B: text",
                    );
                }
                self.participant(&from, from_at)?;
                self.arrow(from, None, true, scope, out)
            }
            lower => {
                let lower = lower.to_string();
                self.c.skip_space();
                self.declare(Some(&lower)).map(|_| ())
            }
        }
    }

    /// `A`, `A as Alice`, with a kind if one stood before it.
    fn declare(&mut self, kind: Option<&str>) -> Result<String> {
        self.c.skip_space();
        let at = self.c.pos();
        let name = self.needs_name("write it like @Actor Alice")?;
        self.declared(name, kind, at)
    }

    fn declared(&mut self, name: String, kind: Option<&str>, at: usize) -> Result<String> {
        let i = self.participant(&name, at)?;
        self.c.skip_space();
        if self.c.eat_word("as") {
            let label = self.needs_name("write it like A as Alice")?;
            self.seq.participants[i].label = Some(label);
            self.c.skip_space();
        }
        let width = self.c.take_while(|ch| ch.is_ascii_digit());
        if let Ok(w) = width.parse::<f64>() {
            self.seq.participants[i].width = Some(w);
        }
        self.c.skip_space();
        let at = self.c.pos();
        if self.c.eat("#") {
            let hex = self.c.take_while(|ch| ch.is_ascii_hexdigit());
            let Some(colour) = Color::parse(&format!("#{hex}")) else {
                return fail(
                    self.c,
                    at,
                    format!("\"#{}\" is not a colour", excerpt(hex)),
                    "write it like #ffcc00",
                );
            };
            self.seq.participants[i].fill = Some(colour);
        }
        if let Some(word) = kind {
            let p = &mut self.seq.participants[i];
            match ParticipantKind::parse(word) {
                Some(k) => p.kind = k,
                None => p.icon = Some(icon_of(word).to_string()),
            }
        }
        Ok(name)
    }

    /// `group Name { A B }`.
    fn group(&mut self) -> Result<()> {
        self.c.skip_space();
        let label = self.c.take_while(|ch| ch != '{' && ch != '\n');
        let label = super::unquote(label.trim()).trim();
        let label = (!label.is_empty()).then(|| label.to_string());
        let at = self.c.pos();
        if !self.opens() {
            return fail(
                self.c,
                at,
                "a group needs braces around its participants",
                "write it like group Back { A B }",
            );
        }
        Limits::check(
            "the number of boxes",
            self.seq.boxes.len() + 1,
            self.limits.max_nodes,
        )?;
        let mut participants = Vec::new();
        loop {
            self.gap();
            if self.c.eat("}") {
                break;
            }
            if self.c.at_end() {
                return fail(self.c, at, "this brace is not closed", "end it with }");
            }
            let at = self.c.pos();
            let kind = if self.c.eat("@") {
                let word = self.c.take_while(word_char).to_ascii_lowercase();
                Some(word)
            } else {
                None
            };
            let name = self.declare(kind.as_deref())?;
            if !self.boxed.insert(name.clone()) {
                return fail(
                    self.c,
                    at,
                    format!("\"{}\" is in a group already", excerpt(&name)),
                    "name a participant in one group only",
                );
            }
            participants.push(name);
        }
        if !participants.is_empty() {
            self.seq.boxes.push(ParticipantBox {
                label,
                fill: None,
                participants,
            });
        }
        Ok(())
    }

    /// `== text ==`: a line across everything that happens.
    fn divider(&mut self, out: &mut Vec<SeqEvent>) -> Result<()> {
        let text = self
            .c
            .take_line()
            .trim_matches(['=', ' ', '\t'])
            .to_string();
        // Who stands first and last is known at the end.
        self.push(
            out,
            SeqEvent::Note {
                position: NotePosition::Over,
                participants: Vec::new(),
                text,
                markdown: false,
            },
        )
    }

    /// `ref(text, A, B)`: a note over those it names.
    fn reference(&mut self, out: &mut Vec<SeqEvent>) -> Result<()> {
        self.c.skip_space();
        let at = self.c.pos();
        let inner = self.round()?.unwrap_or_default();
        let mut parts = inner
            .split(',')
            .map(|p| super::unquote(p.trim()).trim().to_string());
        let text = parts.next().unwrap_or_default();
        let mut ends: Option<(usize, usize)> = None;
        for name in parts.filter(|p| !p.is_empty()) {
            let i = self.participant(&name, at)?;
            ends = Some(ends.map_or((i, i), |(a, b)| (a.min(i), b.max(i))));
        }
        let Some((a, b)) = ends.filter(|_| !text.is_empty()) else {
            return fail(
                self.c,
                at,
                "a reference has a text and at least one participant",
                "write it like ref(Sign in, A, B)",
            );
        };
        let mut participants = vec![self.seq.participants[a].id.clone()];
        if a != b {
            participants.push(self.seq.participants[b].id.clone());
        }
        self.push(
            out,
            SeqEvent::Note {
                position: NotePosition::Over,
                participants,
                text,
                markdown: false,
            },
        )?;
        self.ends()
    }

    fn statement(&mut self, scope: &Scope, out: &mut Vec<SeqEvent>) -> Result<()> {
        let at = self.c.pos();
        if self.c.starts_with("==") {
            return self.divider(out);
        }
        if self.c.starts_with("@") {
            return self.annotated(scope, out);
        }
        let quoted = self.c.peek() == Some('"');
        let Some(name) = self.name()? else {
            let rest = excerpt(self.c.line_from(at));
            return fail(
                self.c,
                at,
                format!("cannot read \"{rest}\""),
                "a statement looks like A.call(), A->B: text, x = A.call() or new A()",
            );
        };
        if !quoted {
            let opens = self.next_is("(") || self.next_is("{") || {
                let mut c = self.c.clone();
                c.skip_space();
                c.at_line_end()
            };
            let named = opens || {
                // `par name {`
                let mut c = self.c.clone();
                c.skip_space();
                !c.take_while(word_char).is_empty() && {
                    c.skip_space();
                    c.starts_with("{")
                }
            };
            let kind = match name.as_str() {
                "if" => Some(BlockKind::Alt),
                "while" | "for" | "forEach" | "foreach" | "loop" => Some(BlockKind::Loop),
                "opt" => Some(BlockKind::Opt),
                "par" => Some(BlockKind::Par),
                "try" => Some(BlockKind::Try),
                "critical" => Some(BlockKind::Critical),
                "section" | "frame" => Some(BlockKind::Section),
                _ => None,
            };
            match (kind, name.as_str()) {
                (Some(kind), word) if named => return self.fragment(kind, word, scope, out),
                (_, "else" | "catch" | "finally") if opens => {
                    let first = if name == "else" { "if" } else { "try" };
                    return fail(
                        self.c,
                        at,
                        format!("\"{name}\" belongs after the braces of \"{first}\""),
                        "write it like if(ok) { A.go() } else { A.stop() }",
                    );
                }
                (_, "group")
                    if scope.depth == 0
                        && !self.next_is(".")
                        && !self.next_is("-")
                        && !self.next_is("=") =>
                {
                    return self.group();
                }
                (_, "ref") if self.next_is("(") => return self.reference(out),
                (_, "new") if !self.next_is(".") && !self.next_is("-") && !self.next_is("=") => {
                    return self.create(None, scope, out);
                }
                (_, "return") => {
                    let (Some(me), Some(caller)) = (&scope.me, &scope.caller) else {
                        return fail(
                            self.c,
                            at,
                            "\"return\" belongs in the braces of a call",
                            "write it like A.call() { return result }",
                        );
                    };
                    let (len, shown) = result(self.c.rest());
                    let text = self.c.rest()[..shown].split_whitespace();
                    let ev = reply(me, caller, text.collect::<Vec<_>>().join(" "));
                    self.c.set_pos(self.c.pos() + len);
                    return self.push(out, ev);
                }
                _ => {}
            }
        }
        // `x = ...` or `Type x = ...`
        let mut answer = None;
        {
            let start = self.c.pos();
            self.c.skip_space();
            let second = self.c.take_while(word_char);
            self.c.skip_space();
            if self.c.starts_with("=") && !self.c.starts_with("==") {
                self.c.bump();
                answer = Some(if second.is_empty() {
                    name.clone()
                } else {
                    second.to_string()
                });
            } else {
                self.c.set_pos(start);
            }
        }
        let (mut name, mut at) = (name, at);
        if answer.is_some() {
            self.c.skip_space();
            at = self.c.pos();
            name = self.needs_name("write it like x = A.call()")?;
            if name == "new" && !self.next_is(".") && !self.next_is("(") {
                return self.create(answer, scope, out);
            }
        }
        if self.c.eat(".") {
            self.participant(&name, at)?;
            let from = self.me(scope);
            return self.call(from, name, answer, scope, out);
        }
        if self.next_is("->") || self.next_is("-->") {
            self.c.skip_space();
            self.participant(&name, at)?;
            return self.arrow(name, answer, false, scope, out);
        }
        // A call of its own: `check()`, in braces also `check`.
        if self.c.starts_with("(") || answer.is_some() || scope.depth > 0 {
            self.c.set_pos(at);
            let me = self.me(scope);
            return self.call(me.clone(), me, answer, scope, out);
        }
        let stray = !quoted && {
            // Words before a call or after braces are no participants.
            let mut c = self.c.clone();
            c.set_pos(at);
            while matches!(c.before(), Some(' ' | '\t')) {
                c.set_pos(c.pos() - 1);
            }
            let closed = c.before() == Some('}');
            c.set_pos(self.c.pos());
            c.skip_space();
            let next = c.take_while(word_char);
            c.skip_space();
            closed
                || !next.is_empty()
                    && next != "as"
                    && [".", "(", "->", "-->", "="]
                        .iter()
                        .any(|s| c.starts_with(s))
        };
        if stray {
            return fail(
                self.c,
                at,
                format!("cannot read \"{}\" here", excerpt(&name)),
                "a statement looks like A.call(), A->B: text, x = A.call() or new A()",
            );
        }
        self.declared(name, None, at)?;
        // More names may follow on the line.
        self.c.skip_space();
        if self.c.peek().is_some_and(|ch| word_char(ch) || ch == '"') {
            return Ok(());
        }
        self.ends()
    }
}

/// How long the value after `return` is, with a remark behind it, and how
/// much of it is shown. It ends with the line, at a `;` or at the brace that
/// closes the call; those in quotes or in braces of its own do not count.
///
/// A value may run over several lines in brackets of its own. If those do not
/// match up, or not soon, the line is all there is.
fn result(text: &str) -> (usize, usize) {
    let line = text.find('\n').unwrap_or(text.len());
    value_end(text, text.len().min(4000))
        .or_else(|| value_end(&text[..line], line))
        .unwrap_or_else(|| {
            let end = text[..line].find([';', '}']).unwrap_or(line);
            (end, end)
        })
}

/// Where the value ends and what is shown of it, if its brackets match up
/// within so many bytes.
fn value_end(text: &str, most: usize) -> Option<(usize, usize)> {
    let mut open: Vec<char> = Vec::new();
    let mut quoted = false;
    let mut shown = None;
    let mut end = text.len();
    for (i, ch) in text.char_indices() {
        if i > most {
            return None;
        }
        let remark = shown.is_some();
        match ch {
            '\n' if open.is_empty() || remark => {
                end = i;
                break;
            }
            _ if remark => {}
            '"' => {
                // A single quote sign is text.
                quoted = !quoted
                    && text[i + 1..]
                        .find(['"', '\n'])
                        .is_some_and(|e| text[i + 1 + e..].starts_with('"'));
            }
            _ if quoted => {}
            '{' => open.push('}'),
            '[' => open.push(']'),
            '(' => open.push(')'),
            '}' | ';' if open.is_empty() => {
                end = i;
                break;
            }
            '}' | ']' | ')' if open.last() == Some(&ch) => {
                open.pop();
            }
            '}' => return None,
            '/' if open.is_empty() && text[i..].starts_with("//") && !text[..i].ends_with(':') => {
                shown = Some(i);
            }
            _ => {}
        }
    }
    open.is_empty().then(|| (end, shown.unwrap_or(end)))
}

fn reply(from: &str, to: &str, text: String) -> SeqEvent {
    SeqEvent::Message {
        from: from.to_string(),
        to: to.to_string(),
        text,
        line: MessageLine::Dotted,
        head: MessageHead::Open,
        both_ways: false,
        reversed: false,
        from_center: false,
        to_center: false,
        activate: false,
        deactivate: false,
    }
}

/// The ends of the first message in these events.
fn first_message(events: &[SeqEvent]) -> Option<(&str, &str)> {
    events.iter().find_map(|e| match e {
        SeqEvent::Message { from, to, .. } => Some((from.as_str(), to.as_str())),
        SeqEvent::Block { sections, .. } => sections.iter().find_map(|s| first_message(&s.events)),
        _ => None,
    })
}

/// Puts the lines across everything over the first and the last participant.
fn across(events: &mut Vec<SeqEvent>, ends: &[String]) {
    events.retain_mut(|e| match e {
        SeqEvent::Note { participants, .. } if participants.is_empty() => {
            participants.extend(ends.iter().cloned());
            !participants.is_empty()
        }
        SeqEvent::Block { sections, .. } => {
            for s in sections {
                across(&mut s.events, ends);
            }
            true
        }
        _ => true,
    });
}

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    c.eat_word("zenuml");
    let mut p = Parser {
        c,
        limits,
        seq: Sequence::default(),
        index: HashMap::new(),
        places: Vec::new(),
        used: HashSet::new(),
        starter: None,
        hidden: false,
        boxed: HashSet::new(),
        events: 0,
    };
    let mut events = Vec::new();
    let scope = Scope::default();
    let mut titled = false;
    loop {
        let note = p.gap();
        if p.c.at_end() {
            break;
        }
        if accessibility(p.c, meta)? {
            continue;
        }
        if !titled && events.is_empty() {
            let start = p.c.pos();
            if p.c.eat_word("title") && p.c.peek().is_none_or(|ch| ch == ' ' || ch == '\t') {
                let text = p.c.take_line().trim();
                if !text.is_empty() {
                    meta.title = Some(text.to_string());
                }
                titled = true;
                continue;
            }
            p.c.set_pos(start);
        }
        let at = p.c.pos();
        if p.c.eat("}") {
            return fail(p.c, at, "this brace closes nothing", "take it away");
        }
        p.noted(note, &scope, &mut events)?;
    }
    let mut seq = p.seq;
    let mut places = p.places;
    if p.hidden {
        seq.participants.insert(
            0,
            Participant {
                id: STARTER.to_string(),
                label: Some(String::new()),
                kind: ParticipantKind::Actor,
                ..Participant::default()
            },
        );
        places.insert(0, 0);
    }
    for (i, at) in places.iter().enumerate() {
        marks.at(format!("/participants/{i}"), *at);
    }
    let mut ends: Vec<String> = Vec::new();
    ends.extend(seq.participants.first().map(|p| p.id.clone()));
    if seq.participants.len() > 1 {
        ends.extend(seq.participants.last().map(|p| p.id.clone()));
    }
    across(&mut events, &ends);
    seq.events = events;
    Ok(Diagram::Sequence(seq))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(src: &str) -> Sequence {
        match crate::parse::parse(src, &Limits::default())
            .unwrap()
            .diagram
        {
            Diagram::Sequence(s) => s,
            other => panic!("{other:?}"),
        }
    }

    /// The events in short: `A>B text`, `+` and `-` for activity.
    fn short(events: &[SeqEvent]) -> Vec<String> {
        let mut out = Vec::new();
        for e in events {
            match e {
                SeqEvent::Message {
                    from,
                    to,
                    text,
                    line,
                    activate,
                    deactivate,
                    ..
                } => out.push(format!(
                    "{from}{}{to}{}{} {text}",
                    if *line == MessageLine::Dotted {
                        "~"
                    } else {
                        ">"
                    },
                    if *activate { "+" } else { "" },
                    if *deactivate { "-" } else { "" },
                )),
                SeqEvent::Activate { participant } => out.push(format!("+{participant}")),
                SeqEvent::Deactivate { participant } => out.push(format!("-{participant}")),
                SeqEvent::Create { participant } => out.push(format!("new {participant}")),
                SeqEvent::Note {
                    participants, text, ..
                } => out.push(format!("[{}] {text}", participants.join(","))),
                SeqEvent::Block { kind, sections, .. } => {
                    for s in sections {
                        out.push(format!("{} ({}", kind.as_str(), s.label));
                        out.extend(short(&s.events));
                        out.push(")".into());
                    }
                }
                other => panic!("{other:?}"),
            }
        }
        out
    }

    #[test]
    fn calls_answers_and_creation() {
        let s = read(
            "zenuml\n title A demo\n @Actor Alice\n @Database Bob as Store\n Alice->Bob.ask(a,\n   \"b)\") {\n  look\n  x = C.find()\n  if (x) { return x }\n  return none // not shown\n }\n Order o = new Order(1) { C.add() }\n o.pay().now()\n @return Bob->Alice: done\n new P",
        );
        let ids: Vec<&str> = s.participants.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, [STARTER, "Alice", "Bob", "C", "o", "P"]);
        assert_eq!(s.participants[2].kind, ParticipantKind::Database);
        assert_eq!(s.participants[2].label.as_deref(), Some("Store"));
        assert_eq!(s.participants[4].label.as_deref(), Some("o: Order"));
        assert_eq!(
            short(&s.events),
            [
                "Alice>Bob+ ask(a, \"b)\")",
                "Bob>Bob+ look",
                "-Bob",
                "Bob>C+ find()",
                "C~Bob- x",
                "alt (x",
                "Bob~Alice x",
                ")",
                "Bob~Alice- none",
                "new o",
                "_STARTER_~o «create» 1",
                "+o",
                "o>C+ add()",
                "-C",
                "-o",
                "_STARTER_>o+ pay().now()",
                "-o",
                "Bob~Alice done",
                "new P",
                "_STARTER_~P «create»",
            ]
        );
    }

    #[test]
    fn blocks_remarks_and_groups() {
        let s = read(
            "zenuml\ngroup Back { A @Queue B }\n@Starter(U)\n// Ask first\n// and then\nif (a (b)) { A.x } else if(c) { A.y }\nelse { B.z }\nfor(i in list)\n{\n // each\n A->B: hi } there\n}\n== half ==\ntry { A.x } catch(E) { A->B: bad\n} finally { A.y }\npar { A.x\n B.y }\nref(Sign in, B, A)\nopt { A.x }",
        );
        assert_eq!(s.boxes[0].participants, ["A", "B"]);
        assert_eq!(s.participants.len(), 3);
        assert_eq!(s.participants[1].kind, ParticipantKind::Queue);
        assert_eq!(
            short(&s.events),
            [
                "[U,A] Ask first\nand then",
                "alt (a (b)",
                "U>A+ x",
                "-A",
                ")",
                "alt (c",
                "U>A+ y",
                "-A",
                ")",
                "alt (else",
                "U>B+ z",
                "-B",
                ")",
                "loop (i in list",
                "[A,B] each",
                "A>B hi } there",
                ")",
                "[A,U] half",
                "try (",
                "U>A+ x",
                "-A",
                ")",
                "try (catch E",
                "A>B bad",
                ")",
                "try (finally",
                "U>A+ y",
                "-A",
                ")",
                "par (",
                "U>A+ x",
                "-A",
                "U>B+ y",
                "-B",
                ")",
                "[A,B] Sign in",
                "opt (",
                "U>A+ x",
                "-A",
                ")",
            ]
        );
    }

    #[test]
    fn mistakes_are_placed() {
        for (src, at, word) in [
            ("A.x {", (2, 4), "not closed"),
            ("A.x(1", (2, 4), "not closed"),
            ("}", (2, 1), "closes nothing"),
            ("return 1", (2, 1), "return"),
            ("else { A.x }", (2, 1), "else"),
            ("while(x) A.x", (2, 9), "braces"),
            ("A.x B.y", (2, 5), "B.y"),
            ("A->: x", (2, 4), "name"),
            ("A.", (2, 3), "name of the call"),
            ("\"A", (2, 1), "not closed"),
            ("?", (2, 1), "cannot read"),
            ("@return A.x", (2, 1), "message"),
            ("@Starter()", (2, 1), "starts"),
            ("group X { A A }", (2, 13), "already"),
            ("ref(x)", (2, 4), "reference"),
            ("x = ", (2, 5), "name"),
        ] {
            let e = crate::parse::parse(&format!("zenuml\n{src}"), &Limits::default()).unwrap_err();
            let p = &e.problems()[0];
            assert_eq!((p.line, p.column), at, "{src}: {e}");
            assert!(p.message.contains(word), "{src}: {e}");
        }
    }
}
