//! Reads sequence diagrams: `sequenceDiagram`.

use std::collections::HashMap;

use serde_json::Value;

use super::{Cursor, accessibility, excerpt, loose_value, unquote};
use crate::error::{Error, Problem, Result, suggest};
use crate::geom::Color;
use crate::limits::Limits;
use crate::model::{
    BlockKind, Diagram, MenuEntry, MessageHead, MessageLine, Meta, NotePosition, Participant,
    ParticipantBox, ParticipantKind, Section, SeqEvent, Sequence,
};
use crate::validate::MAX_MENU;

/// What an arrow stands for: text, line, head, both ways, and whether the
/// head is at the sender.
type Arrow = (&'static str, MessageLine, MessageHead, bool, bool);

/// The arrows of messages, longest first, so that the longest one that fits
/// is taken.
const ARROWS: &[Arrow] = &[
    (
        "<<-->>",
        MessageLine::Dotted,
        MessageHead::Arrow,
        true,
        false,
    ),
    ("<<->>", MessageLine::Solid, MessageHead::Arrow, true, false),
    (
        "-->>",
        MessageLine::Dotted,
        MessageHead::Arrow,
        false,
        false,
    ),
    (
        "--|\\",
        MessageLine::Dotted,
        MessageHead::HalfTop,
        false,
        false,
    ),
    (
        "/|--",
        MessageLine::Dotted,
        MessageHead::HalfTop,
        false,
        true,
    ),
    (
        "--|/",
        MessageLine::Dotted,
        MessageHead::HalfBottom,
        false,
        false,
    ),
    (
        "\\|--",
        MessageLine::Dotted,
        MessageHead::HalfBottom,
        false,
        true,
    ),
    (
        "--\\\\",
        MessageLine::Dotted,
        MessageHead::StickTop,
        false,
        false,
    ),
    (
        "//--",
        MessageLine::Dotted,
        MessageHead::StickTop,
        false,
        true,
    ),
    (
        "--//",
        MessageLine::Dotted,
        MessageHead::StickBottom,
        false,
        false,
    ),
    (
        "\\\\--",
        MessageLine::Dotted,
        MessageHead::StickBottom,
        false,
        true,
    ),
    ("->>", MessageLine::Solid, MessageHead::Arrow, false, false),
    (
        "-|\\",
        MessageLine::Solid,
        MessageHead::HalfTop,
        false,
        false,
    ),
    ("/|-", MessageLine::Solid, MessageHead::HalfTop, false, true),
    (
        "-|/",
        MessageLine::Solid,
        MessageHead::HalfBottom,
        false,
        false,
    ),
    (
        "\\|-",
        MessageLine::Solid,
        MessageHead::HalfBottom,
        false,
        true,
    ),
    (
        "-\\\\",
        MessageLine::Solid,
        MessageHead::StickTop,
        false,
        false,
    ),
    (
        "//-",
        MessageLine::Solid,
        MessageHead::StickTop,
        false,
        true,
    ),
    (
        "-//",
        MessageLine::Solid,
        MessageHead::StickBottom,
        false,
        false,
    ),
    (
        "\\\\-",
        MessageLine::Solid,
        MessageHead::StickBottom,
        false,
        true,
    ),
    ("--x", MessageLine::Dotted, MessageHead::Cross, false, false),
    ("--)", MessageLine::Dotted, MessageHead::Open, false, false),
    ("-->", MessageLine::Dotted, MessageHead::None, false, false),
    ("-x", MessageLine::Solid, MessageHead::Cross, false, false),
    ("-)", MessageLine::Solid, MessageHead::Open, false, false),
    ("->", MessageLine::Solid, MessageHead::None, false, false),
];

struct Open {
    kind: BlockKind,
    fill: Option<Color>,
    sections: Vec<Section>,
    line: usize,
    column: usize,
}

struct Parser<'l> {
    limits: &'l Limits,
    seq: Sequence,
    index: HashMap<String, usize>,
    root: Vec<SeqEvent>,
    stack: Vec<Open>,
    in_box: Option<(ParticipantBox, usize, usize)>,
    /// How many blocks were open when the box was opened.
    box_depth: usize,
    /// Participants that have a line of their own, as opposed to those that
    /// only appear in messages.
    declared: std::collections::HashSet<String>,
    events: usize,
}

/// Splits a line at semicolons that are not the end of a character code
/// such as `#59;` or `&amp;`.
fn statements(line: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut start = 0;
    let bytes = line.as_bytes();
    for (i, b) in bytes.iter().enumerate() {
        if *b != b';' {
            continue;
        }
        // Walk back over letters and digits to see whether a # or & starts them.
        let mut j = i;
        while j > start && bytes[j - 1].is_ascii_alphanumeric() {
            j -= 1;
        }
        if j > start && j < i && (bytes[j - 1] == b'#' || bytes[j - 1] == b'&') {
            continue;
        }
        out.push((start, &line[start..i]));
        start = i + 1;
    }
    out.push((start, &line[start..]));
    out
}

impl Parser<'_> {
    fn push(&mut self, ev: SeqEvent) -> Result<()> {
        self.events += 1;
        Limits::check(
            "the number of messages, notes and blocks",
            self.events,
            self.limits.max_edges,
        )?;
        match self.stack.last_mut() {
            Some(open) => {
                if let Some(s) = open.sections.last_mut() {
                    s.events.push(ev);
                }
            }
            None => self.root.push(ev),
        }
        Ok(())
    }

    /// Makes sure a participant exists and returns its name.
    fn participant(&mut self, name: &str) -> Result<String> {
        let name = name.trim();
        if !self.index.contains_key(name) {
            Limits::check(
                "the number of participants",
                self.seq.participants.len() + 1,
                self.limits.max_nodes,
            )?;
            self.index
                .insert(name.to_string(), self.seq.participants.len());
            self.seq.participants.push(Participant {
                id: name.to_string(),
                ..Participant::default()
            });
            if let Some((b, _, _)) = &mut self.in_box {
                b.participants.push(name.to_string());
            }
        }
        Ok(name.to_string())
    }

    /// Reads `participant A as Alice` after the keyword.
    fn declare(&mut self, rest: &str, kind: ParticipantKind, at: (usize, usize)) -> Result<String> {
        let mut rest = rest.trim();
        let mut kind = kind;
        let mut name = rest;
        let mut label: Option<String> = None;
        // A@{ "type": "database" } as Label
        if let Some(open) = rest.find("@{") {
            let Some(close) = rest[open..].find('}') else {
                return Err(Error::input(
                    Problem::at(
                        at.0,
                        at.1,
                        "the properties that start with @{ are not closed",
                    )
                    .hint("end them with }"),
                ));
            };
            name = rest[..open].trim();
            let props = &rest[open + 1..open + close + 1];
            match loose_value(props) {
                Some(Value::Object(map)) => {
                    if let Some(t) = map.get("type").and_then(Value::as_str) {
                        kind = ParticipantKind::parse(t).ok_or_else(|| {
                            Error::input(
                                Problem::at(
                                    at.0,
                                    at.1,
                                    format!("\"{}\" is not a type of participant", excerpt(t)),
                                )
                                .hint_opt(suggest(t, ParticipantKind::NAMES.iter().copied())),
                            )
                        })?;
                    }
                    if let Some(a) = map.get("alias").and_then(Value::as_str) {
                        label = Some(a.to_string());
                    }
                }
                _ => {
                    return Err(Error::input(
                        Problem::at(at.0, at.1, "cannot read these properties")
                            .hint("write them like A@{ \"type\": \"database\" }"),
                    ));
                }
            }
            rest = rest[open + close + 1..].trim();
            if let Some(alias) = rest.strip_prefix("as ") {
                label = Some(alias.trim().to_string());
            }
        } else if let Some((id, alias)) = rest.split_once(" as ") {
            name = id.trim();
            label = Some(alias.trim().to_string());
        }
        if name.is_empty() {
            return Err(Error::input(
                Problem::at(at.0, at.1, "a name is missing here")
                    .hint("write it like participant A as Alice"),
            ));
        }
        let id = self.participant(name)?;
        // The first line that declares a participant says what it is.
        let first = self.declared.insert(id.clone());
        let p = &mut self.seq.participants[self.index[&id]];
        if first {
            p.kind = kind;
        }
        if label.is_some() {
            p.label = label.map(|l| unquote(&l).to_string());
        }
        Ok(id)
    }

    fn message(&mut self, text: &str, at: (usize, usize)) -> Result<bool> {
        // The first arrow in the line splits sender and receiver.
        let bytes = text.as_bytes();
        let mut found = None;
        'scan: for i in 1..bytes.len() {
            if bytes[i] == b':' {
                break;
            }
            if !matches!(bytes[i], b'-' | b'<' | b'/' | b'\\') {
                continue;
            }
            for arrow in ARROWS {
                // A name may end in a slash: A/->>B is no reversed arrow.
                if text[i..].starts_with(arrow.0)
                    && !(arrow.4 && text[i + arrow.0.len()..].starts_with('>'))
                {
                    found = Some((i, arrow));
                    break 'scan;
                }
            }
        }
        let Some((i, arrow)) = found else {
            return Ok(false);
        };
        if text[..i].contains(':') {
            return Ok(false);
        }
        let from = text[..i].trim();
        // Brackets at an end mean a circle on the lifeline there.
        let (from, from_center) = match from.strip_suffix("()") {
            Some(f) if !f.trim().is_empty() => (f.trim(), true),
            _ => (from, false),
        };
        let mut rest = &text[i + arrow.0.len()..];
        let mut to_center = false;
        if let Some(r) = rest.trim_start().strip_prefix("()") {
            to_center = true;
            rest = r;
        }
        let (mut activate, mut deactivate) = (false, false);
        if let Some(r) = rest.strip_prefix('+') {
            activate = true;
            rest = r;
        } else if let Some(r) = rest.strip_prefix('-') {
            deactivate = true;
            rest = r;
        }
        if !to_center && let Some(r) = rest.trim_start().strip_prefix("()") {
            to_center = true;
            rest = r;
        }
        let (to, body) = match rest.split_once(':') {
            Some((to, body)) => (to.trim(), body.trim()),
            None => (rest.trim(), ""),
        };
        if from.is_empty() || to.is_empty() {
            return Err(Error::input(
                Problem::at(at.0, at.1, "a message needs a sender and a receiver")
                    .hint("write it like Alice->>Bob: Hello"),
            ));
        }
        let body = body
            .strip_prefix("wrap:")
            .or_else(|| body.strip_prefix("nowrap:"))
            .unwrap_or(body)
            .trim();
        Limits::check(
            "the length of a label in characters",
            body.chars().count(),
            self.limits.max_label_chars,
        )?;
        let from = self.participant(from)?;
        let to = self.participant(to)?;
        self.push(SeqEvent::Message {
            from,
            to,
            text: body.to_string(),
            line: arrow.1,
            head: arrow.2,
            both_ways: arrow.3,
            reversed: arrow.4,
            from_center,
            to_center,
            activate,
            deactivate,
        })?;
        Ok(true)
    }

    /// Reads `link Alice: Text @ https://example.org` and
    /// `links Alice: {"Text": "https://example.org"}`. `properties` and
    /// `details` hold nothing for a picture.
    fn menu(&mut self, word: &str, rest: &str, at: (usize, usize)) -> Result<()> {
        if !word.starts_with("link") {
            return Ok(());
        }
        let bad = || {
            Error::input(Problem::at(at.0, at.1, "cannot read this link").hint(
                "write it like link Alice: Text @ https://example.org or links Alice: {\"Text\": \"https://example.org\"}",
            ))
        };
        let (who, what) = rest.split_once(':').ok_or_else(bad)?;
        if who.trim().is_empty() {
            return Err(bad());
        }
        let mut entries = Vec::new();
        if word == "link" {
            let (label, link) = what.split_once('@').ok_or_else(bad)?;
            entries.push((label.trim().to_string(), link.trim().to_string()));
        } else {
            let Some(Value::Object(map)) = loose_value(what.trim()) else {
                return Err(bad());
            };
            for (label, link) in map {
                let link = link.as_str().ok_or_else(bad)?.to_string();
                entries.push((label, link));
            }
        }
        let id = self.participant(who)?;
        let menu = &mut self.seq.participants[self.index[&id]].menu;
        Limits::check(
            "the number of links of a participant",
            menu.len() + entries.len(),
            MAX_MENU,
        )?;
        for (label, link) in entries {
            if label.is_empty() || link.is_empty() {
                return Err(bad());
            }
            menu.push(MenuEntry { label, link });
        }
        Ok(())
    }

    fn note(&mut self, rest: &str, at: (usize, usize)) -> Result<()> {
        let bad = || {
            Error::input(
                Problem::at(at.0, at.1, "cannot read this note")
                    .hint("write it like Note right of Alice: Text, Note left of Alice: Text or Note over Alice,Bob: Text"),
            )
        };
        let rest = rest.trim();
        let (position, after) = if let Some(r) = rest.strip_prefix("right of ") {
            (NotePosition::RightOf, r)
        } else if let Some(r) = rest.strip_prefix("left of ") {
            (NotePosition::LeftOf, r)
        } else if let Some(r) = rest.strip_prefix("over ") {
            (NotePosition::Over, r)
        } else {
            return Err(bad());
        };
        let (who, text) = after.split_once(':').ok_or_else(bad)?;
        let mut participants = Vec::new();
        for name in who.split(',') {
            if name.trim().is_empty() {
                return Err(bad());
            }
            participants.push(self.participant(name)?);
        }
        let ok = match position {
            NotePosition::Over => participants.len() <= 2,
            _ => participants.len() == 1,
        };
        if !ok {
            return Err(bad());
        }
        let text = text.trim();
        Limits::check(
            "the length of a label in characters",
            text.chars().count(),
            self.limits.max_label_chars,
        )?;
        self.push(SeqEvent::Note {
            position,
            participants,
            text: text.to_string(),
            markdown: false,
        })
    }

    fn open(&mut self, kind: BlockKind, rest: &str, at: (usize, usize)) -> Result<()> {
        Limits::check(
            "the nesting of blocks",
            self.stack.len() + 1,
            self.limits.max_depth,
        )?;
        let rest = rest.trim();
        let (fill, label) = if kind == BlockKind::Rect {
            match Color::parse(rest) {
                Some(c) => (Some(c), String::new()),
                None if rest.is_empty() => (None, String::new()),
                None => {
                    return Err(Error::input(
                        Problem::at(at.0, at.1, format!("\"{}\" is not a colour", excerpt(rest)))
                            .hint("write it like rect rgb(200, 220, 255)"),
                    ));
                }
            }
        } else {
            (None, rest.to_string())
        };
        self.stack.push(Open {
            kind,
            fill,
            sections: vec![Section {
                label,
                events: Vec::new(),
            }],
            line: at.0,
            column: at.1,
        });
        Ok(())
    }

    fn section(&mut self, word: &str, rest: &str, at: (usize, usize)) -> Result<()> {
        let wanted = match word {
            "else" => BlockKind::Alt,
            "and" => BlockKind::Par,
            _ => BlockKind::Critical,
        };
        match self.stack.last_mut() {
            Some(open) if open.kind == wanted => {
                Limits::check(
                    "the number of sections of a block",
                    open.sections.len() + 1,
                    256,
                )?;
                open.sections.push(Section {
                    label: rest.trim().to_string(),
                    events: Vec::new(),
                });
                Ok(())
            }
            _ => Err(Error::input(
                Problem::at(
                    at.0,
                    at.1,
                    format!("\"{word}\" belongs inside \"{}\"", wanted.as_str()),
                )
                .hint(format!(
                    "open the block first with a line that starts with {}",
                    wanted.as_str()
                )),
            )),
        }
    }

    fn close(&mut self, at: (usize, usize)) -> Result<()> {
        // A box is closed by the "end" that comes when every block opened
        // after it is closed.
        if self.in_box.is_some() && self.stack.len() <= self.box_depth {
            if let Some((b, _, _)) = self.in_box.take() {
                self.seq.boxes.push(b);
            }
            return Ok(());
        }
        let Some(open) = self.stack.pop() else {
            return Err(Error::input(
                Problem::at(at.0, at.1, "this \"end\" closes nothing")
                    .hint("\"end\" closes loop, alt, opt, par, critical, break, rect or box"),
            ));
        };
        // The block itself was counted when it was opened.
        let ev = SeqEvent::Block {
            kind: open.kind,
            sections: open.sections,
            fill: open.fill,
        };
        match self.stack.last_mut() {
            Some(parent) => {
                if let Some(s) = parent.sections.last_mut() {
                    s.events.push(ev);
                }
            }
            None => self.root.push(ev),
        }
        Ok(())
    }

    fn statement(&mut self, text: &str, at: (usize, usize), meta: &mut Meta) -> Result<()> {
        let (word, rest) = match text.find(char::is_whitespace) {
            Some(i) => (&text[..i], text[i..].trim()),
            None => (text, ""),
        };
        let lower = word.to_ascii_lowercase();
        match word {
            "participant" => {
                return self
                    .declare(rest, ParticipantKind::Participant, at)
                    .map(|_| ());
            }
            "actor" => return self.declare(rest, ParticipantKind::Actor, at).map(|_| ()),
            "create" => {
                let (kind, name) = if let Some(r) = rest.strip_prefix("participant ") {
                    (ParticipantKind::Participant, r)
                } else if let Some(r) = rest.strip_prefix("actor ") {
                    (ParticipantKind::Actor, r)
                } else {
                    (ParticipantKind::Participant, rest)
                };
                let id = self.declare(name, kind, at)?;
                return self.push(SeqEvent::Create { participant: id });
            }
            "destroy" => {
                let id = self.participant(rest)?;
                return self.push(SeqEvent::Destroy { participant: id });
            }
            "activate" | "deactivate" => {
                if rest.is_empty() {
                    return Err(Error::input(Problem::at(
                        at.0,
                        at.1,
                        format!("a name is missing after {word}"),
                    )));
                }
                let participant = self.participant(rest)?;
                return self.push(if word == "activate" {
                    SeqEvent::Activate { participant }
                } else {
                    SeqEvent::Deactivate { participant }
                });
            }
            "autonumber" => {
                let mut parts = rest.split_whitespace();
                let first = parts.next();
                if first == Some("off") {
                    return self.push(SeqEvent::Autonumber {
                        on: false,
                        start: None,
                        step: None,
                    });
                }
                let number = |s: Option<&str>| -> Result<Option<i64>> {
                    match s {
                        None => Ok(None),
                        Some(t) => t.parse::<i64>().map(Some).map_err(|_| {
                            Error::input(
                                Problem::at(
                                    at.0,
                                    at.1,
                                    format!("\"{}\" is not a whole number", excerpt(t)),
                                )
                                .hint("write it like autonumber, autonumber 10 or autonumber 10 5"),
                            )
                        }),
                    }
                };
                let start = number(first)?;
                let step = number(parts.next())?;
                if step == Some(0) {
                    return Err(Error::input(Problem::at(
                        at.0,
                        at.1,
                        "the step of the numbering must not be 0",
                    )));
                }
                return self.push(SeqEvent::Autonumber {
                    on: true,
                    start,
                    step,
                });
            }
            "box" => {
                if self.in_box.is_some() {
                    return Err(Error::input(Problem::at(
                        at.0,
                        at.1,
                        "a box cannot be inside a box",
                    )));
                }
                Limits::check(
                    "the number of boxes",
                    self.seq.boxes.len() + 1,
                    self.limits.max_nodes,
                )?;
                let mut b = ParticipantBox::default();
                let rest = rest.trim();
                // A colour may come first: a name, rgb(...) and the like.
                let (first, tail) = if rest.starts_with("rgb") || rest.starts_with("hsl") {
                    match rest.find(')') {
                        Some(i) => (&rest[..=i], rest[i + 1..].trim()),
                        None => (rest, ""),
                    }
                } else {
                    match rest.split_once(char::is_whitespace) {
                        Some((a, b)) => (a, b.trim()),
                        None => (rest, ""),
                    }
                };
                if first == "transparent" {
                    b.label = (!tail.is_empty()).then(|| tail.to_string());
                } else if let Some(c) = Color::parse(first).filter(|_| !first.is_empty()) {
                    b.fill = Some(c);
                    b.label = (!tail.is_empty()).then(|| tail.to_string());
                } else if !rest.is_empty() {
                    b.label = Some(rest.to_string());
                }
                self.in_box = Some((b, at.0, at.1));
                self.box_depth = self.stack.len();
                return Ok(());
            }
            "end" if rest.is_empty() => return self.close(at),
            "loop" => return self.count_block(BlockKind::Loop, rest, at),
            "alt" => return self.count_block(BlockKind::Alt, rest, at),
            "opt" => return self.count_block(BlockKind::Opt, rest, at),
            "par" => return self.count_block(BlockKind::Par, rest, at),
            "critical" => return self.count_block(BlockKind::Critical, rest, at),
            "break" => return self.count_block(BlockKind::Break, rest, at),
            "rect" => return self.count_block(BlockKind::Rect, rest, at),
            "else" | "and" | "option" => return self.section(word, rest, at),
            "title" => {
                meta.title = Some(rest.trim_start_matches(':').trim().to_string());
                return Ok(());
            }
            "title:" => {
                meta.title = Some(rest.to_string());
                return Ok(());
            }
            "link" | "links" | "properties" | "details" => {
                // Unless it is a message from a participant of that name.
                if !self.message(text, at)? {
                    self.menu(word, rest, at)?;
                }
                return Ok(());
            }
            _ => {}
        }
        if lower == "note" {
            return self.note(rest, at);
        }
        if self.message(text, at)? {
            return Ok(());
        }
        const WORDS: &[&str] = &[
            "participant",
            "actor",
            "create",
            "destroy",
            "activate",
            "deactivate",
            "autonumber",
            "box",
            "end",
            "loop",
            "alt",
            "else",
            "opt",
            "par",
            "and",
            "critical",
            "option",
            "break",
            "rect",
            "Note",
            "title",
        ];
        Err(Error::input(
            Problem::at(at.0, at.1, format!("cannot read \"{}\"", excerpt(text))).hint(
                suggest(word, WORDS.iter().copied())
                    .unwrap_or_else(|| "a message looks like Alice->>Bob: Hello".to_string()),
            ),
        ))
    }

    fn count_block(&mut self, kind: BlockKind, rest: &str, at: (usize, usize)) -> Result<()> {
        self.events += 1;
        Limits::check(
            "the number of messages, notes and blocks",
            self.events,
            self.limits.max_edges,
        )?;
        Limits::check(
            "the length of a label in characters",
            rest.chars().count(),
            self.limits.max_label_chars,
        )?;
        self.open(kind, rest, at)
    }
}

pub(super) fn parse(c: &mut Cursor<'_>, meta: &mut Meta, limits: &Limits) -> Result<Diagram> {
    c.eat_word("sequenceDiagram");
    let mut p = Parser {
        limits,
        seq: Sequence::default(),
        index: HashMap::new(),
        root: Vec::new(),
        stack: Vec::new(),
        in_box: None,
        box_depth: 0,
        declared: std::collections::HashSet::new(),
        events: 0,
    };
    while !c.at_end() {
        c.skip_space();
        if c.at_line_end() {
            c.bump();
            continue;
        }
        if accessibility(c, meta)? {
            continue;
        }
        let line_start = c.pos();
        let (line_no, col) = c.line_col(line_start);
        let line = c.take_line();
        // Columns are counted on from the statement before, so that a line
        // of many statements is not counted from its start for each.
        let (mut counted_to, mut counted) = (0, 0);
        for (offset, piece) in statements(line) {
            let lead = piece.len() - piece.trim_start().len();
            let text = piece.trim();
            if text.is_empty() {
                continue;
            }
            let at = offset + lead;
            if at >= counted_to
                && let Some(between) = line.get(counted_to..at)
            {
                counted += between.chars().count();
                counted_to = at;
            }
            let column = col + counted;
            p.statement(text, (line_no, column), meta)?;
        }
    }
    if let Some((_, line, column)) = &p.in_box {
        return Err(Error::input(
            Problem::at(*line, *column, "this box is not closed")
                .hint("close it with a line that says end"),
        ));
    }
    if let Some(open) = p.stack.last() {
        return Err(Error::input(
            Problem::at(
                open.line,
                open.column,
                format!("this \"{}\" is not closed", open.kind.as_str()),
            )
            .hint("close it with a line that says end"),
        ));
    }
    p.seq.events = p.root;
    Ok(Diagram::Sequence(p.seq))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Document;

    fn seq(src: &str) -> Sequence {
        match crate::parse::parse(src, &Limits::default()) {
            Ok(Document {
                diagram: Diagram::Sequence(s),
                ..
            }) => s,
            other => panic!("{other:?}"),
        }
    }

    fn problem(src: &str) -> Problem {
        crate::parse::parse(src, &Limits::default())
            .unwrap_err()
            .problems()[0]
            .clone()
    }

    #[test]
    fn participants_messages_and_notes() {
        let s = seq(
            "sequenceDiagram\n  autonumber 10 5\n  participant A as Alice Smith\n  actor B\n  participant D@{ \"type\": \"database\" } as Store\n  A->>+B: Hello #59; you; B-->>-A: Hi<br/>there\n  A-xB: lost\n  A-)C: later\n  B<<->>C: both\n  A->A: self\n  Note right of A: Think\n  note over A,B: Both\n  activate C\n  deactivate C",
        );
        assert_eq!(s.participants.len(), 4);
        assert_eq!(s.participants[0].label.as_deref(), Some("Alice Smith"));
        assert_eq!(s.participants[1].kind, ParticipantKind::Actor);
        assert_eq!(s.participants[2].kind, ParticipantKind::Database);
        assert_eq!(s.participants[2].label.as_deref(), Some("Store"));
        assert_eq!(s.participants[3].id, "C");
        assert!(matches!(
            s.events[0],
            SeqEvent::Autonumber {
                on: true,
                start: Some(10),
                step: Some(5)
            }
        ));
        match &s.events[1] {
            SeqEvent::Message {
                from,
                to,
                text,
                activate,
                head,
                ..
            } => {
                assert_eq!(
                    (from.as_str(), to.as_str(), text.as_str()),
                    ("A", "B", "Hello #59; you")
                );
                assert!(*activate);
                assert_eq!(*head, MessageHead::Arrow);
            }
            other => panic!("{other:?}"),
        }
        match &s.events[2] {
            SeqEvent::Message {
                line,
                deactivate,
                text,
                ..
            } => {
                assert_eq!(*line, MessageLine::Dotted);
                assert!(*deactivate);
                assert_eq!(text, "Hi<br/>there");
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            &s.events[3],
            SeqEvent::Message {
                head: MessageHead::Cross,
                ..
            }
        ));
        assert!(matches!(
            &s.events[4],
            SeqEvent::Message {
                head: MessageHead::Open,
                ..
            }
        ));
        assert!(matches!(
            &s.events[5],
            SeqEvent::Message {
                both_ways: true,
                ..
            }
        ));
        assert!(matches!(
            &s.events[7],
            SeqEvent::Note {
                position: NotePosition::RightOf,
                ..
            }
        ));
        assert!(
            matches!(&s.events[8], SeqEvent::Note { position: NotePosition::Over, participants, .. } if participants.len() == 2)
        );
        assert_eq!(s.events.len(), 11);
    }

    #[test]
    fn blocks_and_boxes() {
        let s = seq(
            "sequenceDiagram\n box Aqua Team A\n  participant A\n  participant B\n end\n box rgb(1,2,3)\n participant C\n end\n loop Every minute\n  A->>B: ping\n  alt ok\n   B->>A: pong\n  else failed\n   B->>A: error\n  end\n end\n par one\n A->>C: x\n and two\n A->>B: y\n end\n rect rgba(0, 0, 255, .1)\n A->>B: z\n end\n critical c\n A->>B: q\n option o\n A->>B: r\n end\n create participant E\n A->>E: hi\n destroy E\n E->>A: bye",
        );
        assert_eq!(s.boxes.len(), 2);
        assert_eq!(s.boxes[0].label.as_deref(), Some("Team A"));
        assert_eq!(s.boxes[0].fill, Color::parse("aqua"));
        assert_eq!(s.boxes[0].participants, ["A", "B"]);
        assert_eq!(s.boxes[1].fill, Some(Color::rgb(1, 2, 3)));
        match &s.events[0] {
            SeqEvent::Block {
                kind: BlockKind::Loop,
                sections,
                ..
            } => {
                assert_eq!(sections[0].label, "Every minute");
                assert_eq!(sections[0].events.len(), 2);
                match &sections[0].events[1] {
                    SeqEvent::Block {
                        kind: BlockKind::Alt,
                        sections,
                        ..
                    } => {
                        assert_eq!(sections.len(), 2);
                        assert_eq!(sections[1].label, "failed");
                    }
                    other => panic!("{other:?}"),
                }
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            &s.events[2],
            SeqEvent::Block {
                kind: BlockKind::Rect,
                fill: Some(_),
                ..
            }
        ));
        assert!(matches!(&s.events[4], SeqEvent::Create { .. }));
        assert!(matches!(&s.events[6], SeqEvent::Destroy { .. }));
    }

    #[test]
    fn errors_say_where_and_how() {
        let p = problem("sequenceDiagram\n  A->>B: hi\n  loop forever\n  A->>B: again");
        assert_eq!((p.line, p.column), (3, 3));
        assert!(p.message.contains("not closed"));

        let p = problem("sequenceDiagram\n  else x");
        assert!(p.message.contains("belongs inside \"alt\""));

        let p = problem("sequenceDiagram\n  partcipant A");
        assert_eq!(p.hint.as_deref(), Some("did you mean \"participant\"?"));

        let p = problem("sequenceDiagram\n  Note beside A: x");
        assert!(p.message.contains("note"));

        let p = problem("sequenceDiagram\n  A->>B: ok; end");
        assert_eq!((p.line, p.column), (2, 14));
    }
}
