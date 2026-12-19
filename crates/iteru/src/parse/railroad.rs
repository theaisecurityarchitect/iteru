//! Reads railroad diagrams: grammars written as EBNF, ABNF or PEG, or put
//! together from calls such as `sequence(terminal("a"), nonterminal("b"))`.

use std::collections::HashMap;

use super::{Cursor, Marks, accessibility, excerpt, unquote};
use crate::error::Result;
use crate::limits::Limits;
use crate::model::{Diagram, Meta, RailRule, Railroad, Track, TrackType};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Notation {
    Ebnf,
    Abnf,
    Peg,
    Calls,
}

impl Notation {
    fn hint(self) -> &'static str {
        match self {
            Self::Ebnf => {
                "write rules like: number = digit+ ; or: list = item , { \",\" , item } ;"
            }
            Self::Abnf => "write rules like: number = 1*DIGIT [ \".\" 1*DIGIT ] ;",
            Self::Peg => "write rules like: Factor <- Number / \"(\" Sum \")\" ;",
            Self::Calls => {
                "write rules like: number = sequence(optional(terminal(\"-\")), oneOrMore(nonterminal(\"digit\"))) ;"
            }
        }
    }
}

const CALLS: &[&str] = &[
    "terminal",
    "nonterminal",
    "special",
    "sequence",
    "choice",
    "optional",
    "zeroOrMore",
    "oneOrMore",
];

fn leaf(kind: TrackType, text: impl Into<String>) -> Track {
    Track {
        kind,
        text: Some(text.into()),
        items: Vec::new(),
        min: None,
        max: None,
    }
}

fn node(kind: TrackType, items: Vec<Track>) -> Track {
    Track {
        kind,
        text: None,
        items,
        min: None,
        max: None,
    }
}

fn framed(text: &str, item: Track) -> Track {
    Track {
        text: Some(text.to_string()),
        ..node(TrackType::Group, inside(item))
    }
}

fn repeat(min: u32, max: Option<u32>, item: Track) -> Track {
    Track {
        min: (min != 1).then_some(min),
        max,
        ..node(TrackType::Repeat, inside(item))
    }
}

/// The parts of a sequence, or the part itself.
fn inside(item: Track) -> Vec<Track> {
    if item.kind == TrackType::Sequence {
        item.items
    } else {
        vec![item]
    }
}

/// One part stays what it is, several make a node.
fn one_or(kind: TrackType, mut items: Vec<Track>) -> Track {
    if items.len() == 1
        && let Some(only) = items.pop()
    {
        return only;
    }
    node(kind, items)
}

struct Parser<'c, 'a, 'l> {
    c: &'c mut Cursor<'a>,
    how: Notation,
    limits: &'l Limits,
    count: usize,
}

impl Parser<'_, '_, '_> {
    fn fail<T>(&mut self, at: usize, message: impl Into<String>) -> Result<T> {
        self.c.set_pos(at);
        self.c.fail(message.into(), Some(self.how.hint()))
    }

    /// Skips space, ends of lines and comments.
    fn skip(&mut self) -> Result<()> {
        loop {
            self.c.skip_blank();
            let at = self.c.pos();
            let close = match self.how {
                Notation::Ebnf if self.c.eat("(*") => "*)",
                Notation::Ebnf if self.c.eat("/*") => "*/",
                Notation::Peg if self.c.eat("#") => {
                    self.c.take_line();
                    continue;
                }
                _ => return Ok(()),
            };
            match self.c.rest().find(close) {
                Some(n) => {
                    let end = self.c.pos() + n + close.len();
                    self.c.set_pos(end);
                }
                None => return self.fail(at, format!("the comment is not closed with {close}")),
            }
        }
    }

    /// Reads the name of a rule.
    fn name(&mut self) -> Option<String> {
        if self.how != Notation::Peg && self.c.starts_with("<") {
            let rest = self.c.rest();
            let n = rest.find('>').filter(|n| !rest[..*n].contains('\n'))?;
            let name = rest[1..n].trim().to_string();
            self.c.set_pos(self.c.pos() + n + 1);
            return (!name.is_empty()).then_some(name);
        }
        let rest = self.c.rest();
        let mut end = 0;
        for (i, ch) in rest.char_indices() {
            let next = rest[i + ch.len_utf8()..].chars().next();
            let fits = if i == 0 {
                ch.is_alphabetic() || ch == '_'
            } else {
                // A hyphen belongs to a name only between its letters.
                ch.is_alphanumeric()
                    || ch == '_'
                    || (ch == '-' && next.is_some_and(|n| n.is_alphanumeric()))
            };
            if !fits {
                break;
            }
            end = i + ch.len_utf8();
        }
        self.c.set_pos(self.c.pos() + end);
        (end > 0).then(|| rest[..end].to_string())
    }

    /// Eats the sign between a rule and what it stands for. The second value
    /// says whether it adds to a rule that is there.
    fn sign(&mut self) -> Option<bool> {
        let signs: &[&str] = match self.how {
            Notation::Ebnf => &["::=", ":=", "="],
            Notation::Abnf => &["=/", "="],
            Notation::Peg => &["<-", "\u{2190}"],
            Notation::Calls => &["="],
        };
        signs.iter().find(|s| self.c.eat(s)).map(|s| *s == "=/")
    }

    /// Whether a rule starts here.
    fn at_rule(&mut self) -> bool {
        let at = self.c.pos();
        let found = self.name().is_some() && {
            self.c.skip_blank();
            self.sign().is_some()
        };
        self.c.set_pos(at);
        found
    }

    fn add(&mut self) -> Result<()> {
        self.count += 1;
        Limits::check("the number of parts", self.count, self.limits.max_nodes)
    }

    /// Reads a text in quotes.
    fn quoted(&mut self) -> Result<Option<String>> {
        let at = self.c.pos();
        let quote = match self.c.peek() {
            Some('"') => '"',
            Some('\'') if self.how != Notation::Abnf => '\'',
            _ => return Ok(None),
        };
        self.c.bump();
        let escapes = matches!(self.how, Notation::Peg | Notation::Calls);
        let mut text = String::new();
        loop {
            match self.c.bump() {
                Some(ch) if ch == quote => return Ok(Some(text)),
                Some('\\') if escapes => match self.c.bump() {
                    Some(ch) if ch == quote || ch == '\\' => text.push(ch),
                    Some(ch) if ch != '\n' => {
                        text.push('\\');
                        text.push(ch);
                    }
                    _ => return self.fail(at, "the text is not closed with its quote"),
                },
                Some('\n') | None => {
                    return self.fail(at, "the text is not closed with its quote");
                }
                Some(ch) => text.push(ch),
            }
        }
    }

    /// Reads one of several parts.
    fn choice(&mut self, depth: usize) -> Result<Track> {
        Limits::check("the nesting of parts", depth, self.limits.max_depth)?;
        let mut items = vec![self.sequence(depth)?];
        loop {
            self.skip()?;
            let more = match self.how {
                Notation::Ebnf => self.c.eat("|"),
                _ => self.c.eat("/"),
            };
            if !more {
                return Ok(one_or(TrackType::Choice, items));
            }
            items.push(self.sequence(depth)?);
        }
    }

    /// Whether nothing more of a sequence can follow.
    fn ends(&mut self) -> bool {
        match self.c.peek() {
            None | Some(';' | ')' | ']' | '}') => true,
            Some('|') => self.how == Notation::Ebnf,
            Some('/') => self.how != Notation::Ebnf,
            _ => self.at_rule(),
        }
    }

    fn sequence(&mut self, depth: usize) -> Result<Track> {
        let mut items = Vec::new();
        loop {
            self.skip()?;
            if self.ends() {
                break;
            }
            items.push(self.part(depth)?);
            self.skip()?;
            if self.how == Notation::Ebnf && self.c.eat(",") {
                self.skip()?;
                if self.ends() {
                    let at = self.c.pos();
                    return self.fail(at, "after the comma comes another part");
                }
            }
        }
        // An empty side is a way past the others.
        Ok(one_or(TrackType::Sequence, items))
    }

    fn number(&mut self) -> Result<Option<u32>> {
        let at = self.c.pos();
        let digits = self.c.take_while(|ch| ch.is_ascii_digit());
        if digits.is_empty() {
            return Ok(None);
        }
        match digits.parse::<u32>() {
            Ok(n) => Ok(Some(n)),
            Err(_) => self.fail(at, "this number is too large"),
        }
    }

    /// Reads a part with what stands before and after it.
    fn part(&mut self, depth: usize) -> Result<Track> {
        let at = self.c.pos();
        match self.how {
            Notation::Abnf => {
                let low = self.number()?;
                let star = self.c.eat("*");
                let high = if star { self.number()? } else { low };
                let item = self.primary(depth)?;
                if !star && low.is_none() {
                    return Ok(item);
                }
                self.add()?;
                let low = low.unwrap_or(0);
                if high.is_some_and(|h| h == 0 || h < low) {
                    return self.fail(at, "this can never be repeated");
                }
                Ok(repeat(low, high, item))
            }
            Notation::Peg => {
                for (sign, text) in [("&", "followed by"), ("!", "not followed by")] {
                    if self.c.eat(sign) {
                        self.skip()?;
                        self.add()?;
                        Limits::check("the nesting of parts", depth + 1, self.limits.max_depth)?;
                        let item = self.part(depth + 1)?;
                        return Ok(framed(text, item));
                    }
                }
                let item = self.primary(depth)?;
                self.suffix(item)
            }
            _ => {
                // ISO writes 3 * A for three of them.
                if let Some(n) = self.number()? {
                    self.skip()?;
                    if n == 0 || !self.c.eat("*") {
                        return self
                            .fail(at, "after a number above 0 comes * and what is repeated");
                    }
                    self.skip()?;
                    self.add()?;
                    let item = self.primary(depth)?;
                    return Ok(repeat(n, Some(n), item));
                }
                let item = self.primary(depth)?;
                let item = self.suffix(item)?;
                self.skip()?;
                if !self.c.eat("-") {
                    return Ok(item);
                }
                self.skip()?;
                self.add()?;
                let not = self.primary(depth)?;
                let not = self.suffix(not)?;
                let mut items = inside(item);
                items.push(framed("but not", not));
                Ok(node(TrackType::Sequence, items))
            }
        }
    }

    /// Reads `?`, `*` and `+` right behind a part.
    fn suffix(&mut self, mut item: Track) -> Result<Track> {
        let mut signs = 0usize;
        loop {
            let next = if self.c.eat("?") {
                node(TrackType::Optional, inside(item))
            } else if self.c.starts_with("*)") {
                return Ok(item);
            } else if self.c.eat("*") {
                repeat(0, None, item)
            } else if self.c.eat("+") {
                repeat(1, None, item)
            } else {
                return Ok(item);
            };
            signs += 1;
            Limits::check("the nesting of parts", signs, self.limits.max_depth)?;
            self.add()?;
            item = next;
        }
    }

    fn close(&mut self, at: usize, sign: &str) -> Result<()> {
        self.skip()?;
        if self.c.eat(sign) {
            return Ok(());
        }
        if self.c.at_end() || self.c.starts_with(";") {
            return self.fail(at, format!("this is not closed with {sign}"));
        }
        self.cannot()
    }

    fn cannot<T>(&mut self) -> Result<T> {
        let at = self.c.pos();
        let m = format!("cannot read \"{}\" here", excerpt(self.c.line_from(at)));
        self.fail(at, m)
    }

    fn primary(&mut self, depth: usize) -> Result<Track> {
        self.add()?;
        let at = self.c.pos();
        if let Some(text) = self.quoted()? {
            return Ok(leaf(TrackType::Terminal, text));
        }
        if self.how == Notation::Peg && self.c.eat("[") {
            // A set of characters is shown as it is written.
            let mut last = ' ';
            let set = self.c.take_while(|ch| {
                let open = ch != '\n' && (ch != ']' || last == '\\');
                last = if last == '\\' { ' ' } else { ch };
                open
            });
            let text = format!("[{set}]");
            if !self.c.eat("]") {
                return self.fail(at, "this is not closed with ]");
            }
            return Ok(leaf(TrackType::Terminal, text));
        }
        if self.how == Notation::Ebnf
            && let Some(len) = character_class(self.c.line_from(at))
        {
            // The set of characters the W3C writes in its grammars.
            let text = self.c.rest()[..len].to_string();
            self.c.set_pos(at + len);
            return Ok(leaf(TrackType::Terminal, text));
        }
        if self.how == Notation::Peg && self.c.eat(".") {
            return Ok(leaf(TrackType::Special, "any character"));
        }
        for (open, close, kind) in [
            ("(", ")", TrackType::Sequence),
            ("[", "]", TrackType::Optional),
            ("{", "}", TrackType::Repeat),
        ] {
            let there = match kind {
                TrackType::Sequence => true,
                TrackType::Optional => self.how != Notation::Peg,
                _ => self.how == Notation::Ebnf,
            };
            if !there || !self.c.eat(open) {
                continue;
            }
            let item = self.choice(depth + 1)?;
            self.close(at, close)?;
            if item.items.is_empty() && item.text.is_none() {
                return self.fail(at, "there is nothing in here");
            }
            return Ok(match kind {
                TrackType::Sequence => item,
                TrackType::Optional => node(TrackType::Optional, inside(item)),
                _ => repeat(0, None, item),
            });
        }
        if self.how == Notation::Ebnf && self.c.eat("?") {
            let text = self.c.take_while(|ch| ch != '?' && ch != '\n').trim();
            let text = text.to_string();
            if !self.c.eat("?") {
                return self.fail(at, "the words are not closed with ?");
            }
            return Ok(leaf(TrackType::Special, text));
        }
        if self.how == Notation::Abnf && self.c.starts_with("%") {
            self.c.bump();
            let kind = self.c.bump().unwrap_or(' ').to_ascii_lowercase();
            if matches!(kind, 's' | 'i') {
                if let Some(text) = self.quoted()? {
                    return Ok(leaf(TrackType::Terminal, text));
                }
            } else if matches!(kind, 'x' | 'd' | 'b') {
                let digits = self
                    .c
                    .take_while(|ch| ch.is_ascii_hexdigit() || matches!(ch, '-' | '.'));
                if !digits.is_empty() {
                    return Ok(leaf(TrackType::Terminal, format!("%{kind}{digits}")));
                }
            }
            self.c.set_pos(at);
            return self.cannot();
        }
        match self.name() {
            Some(name) => Ok(leaf(TrackType::Nonterminal, name)),
            None => self.cannot(),
        }
    }

    /// Reads a call such as `choice(a, b)`.
    fn call(&mut self, depth: usize) -> Result<Track> {
        Limits::check("the nesting of parts", depth, self.limits.max_depth)?;
        self.add()?;
        let at = self.c.pos();
        let word = self.c.take_while(|ch| ch.is_alphanumeric() || ch == '_');
        if !CALLS.contains(&word) {
            let hint = crate::error::suggest(word, CALLS.iter().copied());
            self.c.set_pos(at);
            let m = format!("cannot read \"{}\" here", excerpt(self.c.line_from(at)));
            return self
                .c
                .fail(m, Some(hint.as_deref().unwrap_or(self.how.hint())));
        }
        self.c.skip_blank();
        let open = self.c.pos();
        if !self.c.eat("(") {
            return self.fail(open, format!("after {word} comes ("));
        }
        self.c.skip_blank();
        let simple = match word {
            "terminal" => Some(TrackType::Terminal),
            "nonterminal" => Some(TrackType::Nonterminal),
            "special" => Some(TrackType::Special),
            _ => None,
        };
        if let Some(kind) = simple {
            let here = self.c.pos();
            let Some(text) = self.quoted()? else {
                return self.fail(here, format!("a {word} needs a text in quotes"));
            };
            self.close(open, ")")?;
            return Ok(leaf(kind, text));
        }
        let mut items = Vec::new();
        loop {
            self.c.skip_blank();
            if items.is_empty() && self.c.starts_with(")") {
                return self.fail(at, format!("a {word} needs at least one part"));
            }
            items.push(self.call(depth + 1)?);
            self.c.skip_blank();
            if !self.c.eat(",") {
                break;
            }
        }
        self.close(open, ")")?;
        Ok(match word {
            "sequence" => node(TrackType::Sequence, items),
            "choice" => node(TrackType::Choice, items),
            "optional" => node(TrackType::Optional, items),
            "zeroOrMore" => Track {
                min: Some(0),
                ..node(TrackType::Repeat, items)
            },
            _ => node(TrackType::Repeat, items),
        })
    }

    /// Reads what a rule stands for, with the `;` at its end.
    fn body(&mut self, at: usize) -> Result<Track> {
        if self.how == Notation::Calls {
            self.c.skip_blank();
            let item = self.call(1)?;
            self.close_rule(at)?;
            return Ok(item);
        }
        let mut item = self.choice(1)?;
        self.close_rule(at)?;
        if self.how != Notation::Abnf {
            return Ok(item);
        }
        // In ABNF a `;` also starts a comment. What follows it on the line
        // is one unless it is a rule, and the rule goes on below unless
        // another one starts there.
        loop {
            self.c.skip_space();
            if !self.at_rule() {
                self.c.take_line();
            }
            self.skip()?;
            if self.c.eat(";") {
                continue;
            }
            let word = self.c.line_from(self.c.pos());
            let other = ["title", "accTitle", "accDescr"]
                .iter()
                .any(|w| word.starts_with(w));
            if self.c.at_end() || other || self.at_rule() {
                return Ok(item);
            }
            let choice = self.c.eat("/");
            let more = self.choice(1)?;
            self.close_rule(at)?;
            let kind = if choice {
                TrackType::Choice
            } else {
                TrackType::Sequence
            };
            let mut items = if item.kind == kind {
                item.items
            } else {
                vec![item]
            };
            if more.kind == kind {
                items.extend(more.items);
            } else {
                items.push(more);
            }
            item = node(kind, items);
        }
    }

    fn close_rule(&mut self, at: usize) -> Result<()> {
        self.skip()?;
        if self.c.eat(";") {
            return Ok(());
        }
        if self.c.at_end() {
            // The last rule may lack it; ABNF itself has none.
            return Ok(());
        }
        if self.how == Notation::Abnf && self.at_rule() {
            return Ok(());
        }
        if self.at_rule() {
            return self.fail(at, "this rule does not end with ;");
        }
        self.cannot()
    }
}

/// How long the set of characters is that `text` starts with, such as
/// `[a-zA-Z_]`, `[^"]` or `[#x20-#x7E]`. In EBNF the same brackets hold what
/// may be left out, so a set has to show itself: by a `^`, or by being made
/// of ranges, codes and signs only, with no blanks. `[a]` and `[ab]` are
/// names that may be left out, and `["-"]` is a text.
fn character_class(text: &str) -> Option<usize> {
    let inner = text.strip_prefix('[')?;
    let not = inner.starts_with('^');
    let body = inner.strip_prefix('^').unwrap_or(inner);
    let len = body.find(']')?;
    let set = &body[..len];
    let whole = text.len() - body.len() + len + 1;
    if set.is_empty() {
        return None;
    }
    if not {
        return Some(whole);
    }
    /// A character or a code like #x20 at the start of a text.
    fn one(s: &str) -> Option<(char, usize)> {
        if let Some(hex) = s.strip_prefix("#x") {
            let n = hex.chars().take_while(char::is_ascii_hexdigit).count();
            if n > 0 {
                return Some(('#', n + 2));
            }
        }
        s.chars().next().map(|ch| (ch, ch.len_utf8()))
    }
    /// What may be the two ends of one range.
    fn sort(ch: char) -> u8 {
        match ch {
            '0'..='9' => 0,
            'a'..='z' => 1,
            'A'..='Z' => 2,
            '#' => 3,
            c if c.is_alphabetic() => 4,
            _ => 5,
        }
    }
    let mut rest = set;
    let mut shown = false;
    while let Some((from, n)) = one(rest) {
        let after = &rest[n..];
        let range = after.strip_prefix('-').and_then(one);
        if let Some((to, m)) = range.filter(|(to, _)| sort(*to) == sort(from) && sort(from) < 5) {
            let next = after[1 + m..].chars().next();
            // In [a-z] the range ends here; in [a-zone] it is a name.
            if sort(to) != 3
                && next.is_some_and(|c| c.is_lowercase() && sort(c) == sort(to))
                && one(&after[1 + m..]).is_some_and(|(_, k)| !after[1 + m + k..].starts_with('-'))
            {
                return None;
            }
            shown = true;
            rest = &after[1 + m..];
            continue;
        }
        if from == '#' && n > 1 {
            shown = true;
        } else if from.is_alphanumeric() || matches!(from, ' ' | '"' | '\'' | '<' | '|' | ',') {
            return None;
        }
        // An underscore alone is a name.
        shown |= from != '_';
        rest = after;
    }
    shown.then_some(whole)
}

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    let how = [
        ("railroad-ebnf", Notation::Ebnf),
        ("railroad-abnf", Notation::Abnf),
        ("railroad-peg", Notation::Peg),
        ("railroad", Notation::Calls),
    ]
    .iter()
    .find(|(word, _)| c.eat(word))
    .map_or(Notation::Calls, |(_, how)| *how);
    c.eat("-beta");
    let mut d = Railroad::default();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut p = Parser {
        c,
        how,
        limits,
        count: 0,
    };
    loop {
        p.skip()?;
        if p.c.at_end() {
            return Ok(Diagram::Railroad(d));
        }
        // A stray end of a rule.
        if p.c.eat(";") {
            if how == Notation::Abnf && !p.at_rule() {
                p.c.take_line();
            }
            continue;
        }
        if accessibility(p.c, meta)? {
            continue;
        }
        let at = p.c.pos();
        if !p.at_rule() && p.c.eat_word("title") {
            let text = p.c.take_line().trim().trim_end_matches(';');
            meta.title = Some(unquote(text).to_string());
            continue;
        }
        let Some(name) = p.name() else {
            return p.cannot();
        };
        p.c.skip_blank();
        let Some(adds) = p.sign() else {
            return p.fail(
                at,
                format!("what \"{}\" stands for is missing", excerpt(&name)),
            );
        };
        let body = p.body(at)?;
        p.add()?;
        // `=/` adds another choice to a rule.
        if adds && let Some(&i) = index.get(&name) {
            let rule: &mut RailRule = &mut d.rules[i];
            let old = one_or(TrackType::Sequence, std::mem::take(&mut rule.items));
            let mut items = if old.kind == TrackType::Choice {
                old.items
            } else {
                vec![old]
            };
            if body.kind == TrackType::Choice {
                items.extend(body.items);
            } else {
                items.push(body);
            }
            rule.items = vec![node(TrackType::Choice, items)];
            continue;
        }
        marks.at(format!("/rules/{}", d.rules.len()), at);
        index.entry(name.clone()).or_insert(d.rules.len());
        d.rules.push(RailRule {
            name,
            items: inside(body),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse as read;

    /// Writes a part in short, so that tests can be read.
    fn short(t: &Track) -> String {
        let all = |sep: &str| t.items.iter().map(short).collect::<Vec<_>>().join(sep);
        let text = t.text.as_deref().unwrap_or("");
        match t.kind {
            TrackType::Terminal => format!("'{text}'"),
            TrackType::Nonterminal => text.to_string(),
            TrackType::Special => format!("?{text}?"),
            TrackType::Sequence => format!("({})", all(" ")),
            TrackType::Choice => format!("({})", all("|")),
            TrackType::Optional => format!("[{}]", all(" ")),
            TrackType::Group => format!("<{text}: {}>", all(" ")),
            TrackType::Repeat => format!(
                "{{{}}}{}..{}",
                all(" "),
                t.min.unwrap_or(1),
                t.max.map(|m| m.to_string()).unwrap_or_default()
            ),
        }
    }

    fn rules(src: &str) -> Vec<String> {
        let doc = read(src, &Limits::default()).unwrap_or_else(|e| panic!("{src}: {e}"));
        let Diagram::Railroad(d) = doc.diagram else {
            panic!("not a railroad diagram");
        };
        d.rules
            .iter()
            .map(|r| {
                let body: Vec<String> = r.items.iter().map(short).collect();
                format!("{}: {}", r.name, body.join(" "))
            })
            .collect()
    }

    #[test]
    fn reads_ebnf() {
        assert_eq!(
            rules(
                "railroad-ebnf\ntitle \"Numbers\"\nsign = \"+\" | '-' ; (* one *) number = sign? digit+ ;\n/* two */ list ::= item , { \",\" , item } , [ end-mark ] ;\nrest = ( a b | c )* ;\nword = letter - 'x' ;\nthree = 3 * x, ? any sign ? ;\nnone = a | ;"
            ),
            [
                "sign: ('+'|'-')",
                "number: [sign] {digit}1..",
                "list: item {',' item}0.. [end-mark]",
                "rest: {((a b)|c)}0..",
                "word: letter <but not: 'x'>",
                "three: {x}3..3 ?any sign?",
                "none: (a|())"
            ]
        );
    }

    #[test]
    fn reads_abnf() {
        assert_eq!(
            rules(
                "railroad-abnf\nnumber = 1*DIGIT [ \".\" *4DIGIT ] ; a comment\nDIGIT = %x30-39 ;\nhex = 2*4(DIGIT / \"A\") 3x ; first\n   / %d65.66 ; second\nhex =/ \"B\" ; c = d ;\nlast = <any text>"
            ),
            [
                "number: {DIGIT}1.. ['.' {DIGIT}0..4]",
                "DIGIT: '%x30-39'",
                "hex: (({(DIGIT|'A')}2..4 {x}3..3)|'%d65.66'|'B')",
                "c: d",
                "last: any text"
            ]
        );
    }

    #[test]
    fn reads_peg_and_calls() {
        assert_eq!(
            rules(
                "railroad-peg-beta\nFactor <- Number / \"(\" Sum \")\" ; # one\nWord <- !Key [a-z\\]]+ &'\\'' .* ;"
            ),
            [
                "Factor: (Number|('(' Sum ')'))",
                "Word: <not followed by: Key> {'[a-z\\]]'}1.. <followed by: '''> {?any character?}0.."
            ]
        );
        assert_eq!(
            rules(
                "railroad\ntitle Sums\nsum = sequence(\n  nonterminal(\"term\"),\n  zeroOrMore(choice(terminal(\"+\"), terminal('\"'))),\n  optional(special(\"end\")), oneOrMore(terminal(\"a\")) ) ;"
            ),
            ["sum: term {('+'|'\"')}0.. [?end?] {'a'}1.."]
        );
    }

    #[test]
    fn says_what_is_wrong_and_where() {
        for (src, word, line) in [
            (
                "railroad-ebnf\na = \"b ;",
                "not closed with its quote",
                "line 2",
            ),
            ("railroad-ebnf\na = ( b ;", "not closed with )", "line 2"),
            ("railroad-ebnf\na = b\nc = d ;", "does not end", "line 2"),
            ("railroad-ebnf\na b ;", "stands for", "line 2"),
            ("railroad-ebnf\na = (* b ;", "comment", "line 2"),
            ("railroad-ebnf\na = () ;", "nothing in here", "line 2"),
            ("railroad-abnf\na = 4*2b ;", "never", "line 2"),
            ("railroad-abnf\na = %q ;", "cannot read", "line 2"),
            ("railroad-peg\na <- [b ;", "not closed with ]", "line 2"),
            ("railroad\na = seqence(b) ;", "cannot read", "line 2"),
            ("railroad\na = choice() ;", "at least one part", "line 2"),
            ("railroad\na = terminal(b) ;", "in quotes", "line 2"),
        ] {
            let e = read(src, &Limits::default()).unwrap_err().to_string();
            assert!(e.contains(word) && e.contains(line), "{src}: {e}");
        }
    }
}
