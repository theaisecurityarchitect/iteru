//! Reads use case diagrams: `usecase`.

use std::collections::HashMap;

use serde_json::Value;

use super::{Cursor, Marks, accessibility, class_list, excerpt, listed, loose_value};
use crate::data::{Data, TWICE};
use crate::error::{Error, Result, suggest};
use crate::limits::Limits;
use crate::model::{
    ActorType, ArrowHead, Boundary, BoundaryType, Diagram, Direction, Meta, Style, UseActor,
    UseCaseItem, UseCaseNote, UseCaseShape, UseCaseTable, UseCases, UseRelation, UseRelationType,
};

fn fail<T>(c: &Cursor<'_>, at: usize, message: impl Into<String>, hint: &str) -> Result<T> {
    Err(Error::input(c.problem_at(at, message).hint(hint)))
}

fn word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// What a name stands for.
#[derive(Clone, Copy, PartialEq)]
enum Is {
    Actor(usize),
    UseCase(usize),
    Boundary(usize),
    Table(usize),
    Relation(usize),
}

/// A label as written.
struct Label {
    text: String,
    markdown: bool,
    /// Whether it stood in square brackets.
    square: bool,
}

/// What follows a name.
#[derive(Default)]
struct Extras {
    label: Option<Label>,
    data: Option<Vec<(String, Value)>>,
    stereotype: Option<String>,
    classes: Vec<String>,
}

impl Extras {
    fn is_empty(&self) -> bool {
        self.label.is_none()
            && self.data.is_none()
            && self.stereotype.is_none()
            && self.classes.is_empty()
    }
}

struct Parser<'a, 'c, 'l> {
    c: &'c mut Cursor<'a>,
    limits: &'l Limits,
    marks: &'l mut Marks,
    d: UseCases,
    names: HashMap<String, Is>,
    /// The names in relations, which may be declared later.
    ends: Vec<(String, usize)>,
    /// What lines that stand on their own say about a name.
    later: Vec<(usize, String, Extras, Style)>,
    /// The boundary whose lines are read.
    inside: Option<(usize, usize)>,
}

impl Parser<'_, '_, '_> {
    fn fail<T>(&self, message: impl Into<String>, hint: &str) -> Result<T> {
        fail(self.c, self.c.pos(), message, hint)
    }

    /// A name, or a text in quotes whose other signs become `_`. Returns the
    /// name and the text.
    fn name(&mut self) -> Result<Option<(String, Option<String>)>> {
        if self.c.peek() == Some('"') {
            let label = self.text()?;
            let id: String = label
                .text
                .trim()
                .chars()
                .map(|ch| if word_char(ch) { ch } else { '_' })
                .collect();
            if id.is_empty() {
                return self.fail("a name must not be empty", "write it like \"Sign in\"");
            }
            return Ok(Some((id, Some(label.text))));
        }
        let w = self.c.take_while(word_char);
        Ok((!w.is_empty()).then(|| (w.to_string(), None)))
    }

    fn needs_name(&mut self, hint: &str) -> Result<(String, Option<String>)> {
        self.c.skip_space();
        match self.name()? {
            Some(n) => Ok(n),
            None => self.fail("a name is missing here", hint),
        }
    }

    /// A text in quotes, with backticks inside them for Markdown.
    fn text(&mut self) -> Result<Label> {
        let at = self.c.pos();
        self.c.bump();
        let markdown = self.c.eat("`");
        let end = if markdown { "`\"" } else { "\"" };
        let rest = self.c.rest();
        let until = if markdown {
            rest.len()
        } else {
            rest.find('\n').unwrap_or(rest.len())
        };
        let Some(len) = rest[..until].find(end) else {
            return fail(
                self.c,
                at,
                "this text is not closed",
                &format!("end it with {end}"),
            );
        };
        let text = rest[..len].to_string();
        self.c.set_pos(self.c.pos() + len + end.len());
        Ok(Label {
            text,
            markdown,
            square: false,
        })
    }

    /// `("text")` or `[text]`.
    fn label(&mut self) -> Result<Option<Label>> {
        let at = self.c.pos();
        let (square, close) = match self.c.peek() {
            Some('(') => (false, ")"),
            Some('[') => (true, "]"),
            _ => return Ok(None),
        };
        self.c.bump();
        self.c.skip_space();
        let mut label = if self.c.peek() == Some('"') {
            self.text()?
        } else {
            let text = self
                .c
                .take_while(|ch| !matches!(ch, '(' | ')' | '[' | ']' | '\n'));
            Label {
                text: text.trim().to_string(),
                markdown: false,
                square,
            }
        };
        label.square = square;
        self.c.skip_space();
        if !self.c.eat(close) {
            return fail(
                self.c,
                at,
                "cannot read this label",
                &format!("end it with {close}, and put a text with brackets in quotes"),
            );
        }
        if label.text.trim().is_empty() {
            return fail(
                self.c,
                at,
                "a label must not be empty",
                "write a text in it",
            );
        }
        Ok(Some(label))
    }

    /// `@{ type: hollow, ... }`, which may go over lines.
    fn data(&mut self) -> Result<Vec<(String, Value)>> {
        let at = self.c.pos();
        self.c.bump();
        let mut quote = None;
        let mut depth = 0;
        let text = self.c.take_while(|ch| {
            match (quote, ch) {
                (Some(q), c) if c == q => quote = None,
                (Some(_), _) => {}
                (None, '"' | '\'') => quote = Some(ch),
                (None, '{') => depth += 1,
                (None, '}') => depth -= 1,
                _ => {}
            }
            depth > 0
        });
        if !self.c.eat("}") {
            return fail(
                self.c,
                at,
                "these settings are not closed",
                "end them with }",
            );
        }
        match loose_value(&format!("{text}}}")) {
            Some(Value::Object(o)) => Ok(o.into_iter().collect()),
            _ => fail(
                self.c,
                at,
                "cannot read these settings",
                "write them like @{ type: hollow, business: true }",
            ),
        }
    }

    /// What may follow a name: label, settings, stereotype, classes.
    fn extras(&mut self) -> Result<Extras> {
        let mut e = Extras {
            label: self.label()?,
            ..Extras::default()
        };
        if self.c.starts_with("@{") {
            e.data = Some(self.data()?);
        }
        let back = self.c.pos();
        self.c.skip_space();
        if self.c.eat("<<") {
            let text = self.c.take_while(|ch| ch != '>' && ch != '\n').trim();
            if text.is_empty() || !self.c.eat(">>") {
                return fail(
                    self.c,
                    back,
                    "cannot read this stereotype",
                    "write it like <<Employee>>",
                );
            }
            e.stereotype = Some(text.to_string());
        } else {
            self.c.set_pos(back);
        }
        let back = self.c.pos();
        self.c.skip_space();
        if self.c.eat(":::") {
            let names = self
                .c
                .take_while(|ch| word_char(ch) || ch == '-' || ch == ',');
            e.classes = names
                .split(',')
                .filter(|n| !n.is_empty())
                .map(str::to_string)
                .collect();
            if e.classes.is_empty() {
                return self.fail("a class is missing here", "write it like Login:::hot");
            }
        } else {
            self.c.set_pos(back);
        }
        Ok(e)
    }

    fn ends(&mut self) -> Result<()> {
        self.c.skip_space();
        if self.c.at_line_end() {
            return Ok(());
        }
        let rest = excerpt(self.c.line_from(self.c.pos()));
        self.fail(
            format!("cannot read \"{rest}\" here"),
            "write one statement on a line",
        )
    }

    fn room(&self) -> Result<()> {
        let d = &self.d;
        Limits::check(
            "the number of actors, use cases, boundaries, tables and notes",
            d.actors.len()
                + d.usecases.len()
                + d.boundaries.len()
                + d.tables.len()
                + d.notes.len()
                + 1,
            self.limits.max_nodes,
        )
    }

    /// Makes what a name stands for, or finds it. `actor` says which of the
    /// two is declared.
    fn declare(&mut self, id: &str, actor: bool, at: usize) -> Result<Is> {
        if let Some(is) = self.names.get(id).copied() {
            return match (is, actor) {
                (Is::Actor(_), true) | (Is::UseCase(_), false) => Ok(is),
                _ => fail(
                    self.c,
                    at,
                    format!("the name \"{}\" is used twice", excerpt(id)),
                    "actors, use cases, boundaries, tables and relations share their names",
                ),
            };
        }
        self.room()?;
        let is = if actor {
            self.marks
                .at(format!("/actors/{}", self.d.actors.len()), at);
            self.d.actors.push(UseActor {
                id: id.to_string(),
                ..UseActor::default()
            });
            Is::Actor(self.d.actors.len() - 1)
        } else {
            self.marks
                .at(format!("/usecases/{}", self.d.usecases.len()), at);
            self.d.usecases.push(UseCaseItem {
                id: id.to_string(),
                ..UseCaseItem::default()
            });
            Is::UseCase(self.d.usecases.len() - 1)
        };
        self.names.insert(id.to_string(), is);
        if let Some((b, _)) = self.inside {
            self.d.boundaries[b].members.push(id.to_string());
        }
        Ok(is)
    }

    /// Gives a thing what was written after its name.
    fn apply(&mut self, is: Is, e: Extras, style: &Style, at: usize) -> Result<()> {
        let (classes, own) = match is {
            Is::Actor(i) => {
                let a = &mut self.d.actors[i];
                if let Some(l) = e.label {
                    if l.square {
                        return fail(
                            self.c,
                            at,
                            "the label of an actor stands in round brackets",
                            "write it like actor A(\"Alice\")",
                        );
                    }
                    (a.label, a.markdown) = (Some(l.text), l.markdown);
                }
                for (key, v) in e.data.into_iter().flatten() {
                    match (key.as_str(), v) {
                        ("type", Value::String(s)) if ActorType::parse(&s).is_some() => {
                            a.kind = ActorType::parse(&s).unwrap_or_default();
                        }
                        ("icon", Value::String(s)) if !s.is_empty() => a.icon = Some(s),
                        ("business", Value::Bool(b)) => a.business = b,
                        _ => {
                            return fail(
                                self.c,
                                at,
                                format!("an actor cannot take this \"{}\"", excerpt(&key)),
                                "type is normal, hollow or awesome; icon is a name; business is true or false; colours go into style",
                            );
                        }
                    }
                }
                if e.stereotype.is_some() {
                    a.stereotype = e.stereotype;
                }
                (&mut a.classes, &mut a.style)
            }
            Is::UseCase(i) => {
                let u = &mut self.d.usecases[i];
                if let Some(l) = e.label {
                    u.shape = if l.square {
                        UseCaseShape::Rect
                    } else {
                        UseCaseShape::Ellipse
                    };
                    (u.label, u.markdown) = (Some(l.text), l.markdown);
                }
                for (key, v) in e.data.into_iter().flatten() {
                    match (key.as_str(), v) {
                        ("business", Value::Bool(b)) => u.business = b,
                        _ => {
                            return fail(
                                self.c,
                                at,
                                format!("a use case cannot take this \"{}\"", excerpt(&key)),
                                "a use case takes business: true; colours go into style",
                            );
                        }
                    }
                }
                if e.stereotype.is_some() {
                    u.stereotype = e.stereotype;
                }
                (&mut u.classes, &mut u.style)
            }
            Is::Boundary(i) => {
                let b = &mut self.d.boundaries[i];
                if let Some(l) = e.label {
                    (b.label, b.markdown) = (Some(l.text), l.markdown);
                }
                for (key, v) in e.data.into_iter().flatten() {
                    match (key.as_str(), v.as_str().and_then(BoundaryType::parse)) {
                        ("type", Some(t)) => b.kind = t,
                        _ => {
                            return fail(
                                self.c,
                                at,
                                format!("a boundary cannot take this \"{}\"", excerpt(&key)),
                                "a boundary takes type: rect or type: package",
                            );
                        }
                    }
                }
                if e.stereotype.is_some() {
                    return fail(
                        self.c,
                        at,
                        "a boundary has no stereotype",
                        "take it away, or put it into the title",
                    );
                }
                (&mut b.classes, &mut b.style)
            }
            Is::Table(i) => {
                let t = &mut self.d.tables[i];
                if e.label.is_some() || e.data.is_some() || e.stereotype.is_some() {
                    return fail(
                        self.c,
                        at,
                        "a table is declared once",
                        "here it takes classes only: Payload:::hot",
                    );
                }
                (&mut t.classes, &mut t.style)
            }
            Is::Relation(i) => {
                let r = &mut self.d.relations[i];
                if e.label.is_some() || e.stereotype.is_some() {
                    return fail(
                        self.c,
                        at,
                        "this is the name of a relation",
                        "its label stands in the relation: A name@-- \"label\" --> B",
                    );
                }
                let data: serde_json::Map<_, _> = e.data.into_iter().flatten().collect();
                match super::flowchart::motion(&data) {
                    Ok(m) => r.animation = m.unwrap_or(r.animation),
                    Err((m, hint)) => return fail(self.c, at, m, hint),
                }
                for (key, _) in data {
                    if !matches!(key.as_str(), "animate" | "animation") {
                        return fail(
                            self.c,
                            at,
                            format!("a relation cannot take this \"{}\"", excerpt(&key)),
                            "a relation takes animate and animation; colours go into style",
                        );
                    }
                }
                (&mut r.classes, &mut r.style)
            }
        };
        for class in e.classes {
            if !classes.contains(&class) {
                Limits::check("the number of classes of one thing", classes.len() + 1, 32)?;
                classes.push(class);
            }
        }
        own.apply(style);
        Ok(())
    }

    /// Whether the word just read is a keyword here: something that can be
    /// named follows it.
    fn then_name(&self) -> bool {
        let rest = self.c.rest();
        rest.starts_with([' ', '\t'])
            && rest
                .trim_start_matches([' ', '\t'])
                // `json o-- B` is a relation of something called json.
                .starts_with(|ch: char| word_char(ch) || ch == '"')
            && !["o--", "x--"]
                .iter()
                .any(|m| rest.trim_start_matches([' ', '\t']).starts_with(m))
    }

    fn actor(&mut self) -> Result<()> {
        self.c.skip_space();
        let at = self.c.pos();
        let (id, text) = self.needs_name("write it like actor Customer")?;
        let is = self.declare(&id, true, at)?;
        let mut e = self.extras()?;
        if e.label.is_none() {
            e.label = text.map(plain_label);
        }
        self.apply(is, e, &Style::default(), at)?;
        self.ends()
    }

    fn boundary(&mut self) -> Result<()> {
        self.c.skip_space();
        let at = self.c.pos();
        let (id, text) = self.needs_name("write it like systemBoundary shop[The shop]")?;
        if self.names.contains_key(&id) {
            return fail(
                self.c,
                at,
                format!("the name \"{}\" is used twice", excerpt(&id)),
                "give the boundary a name of its own",
            );
        }
        self.room()?;
        let i = self.d.boundaries.len();
        self.marks.at(format!("/boundaries/{i}"), at);
        self.d.boundaries.push(Boundary {
            id: id.clone(),
            ..Boundary::default()
        });
        self.names.insert(id, Is::Boundary(i));
        let mut e = self.extras()?;
        if e.label.is_none() {
            e.label = text.map(plain_label);
        }
        self.apply(Is::Boundary(i), e, &Style::default(), at)?;
        self.ends()?;
        self.inside = Some((i, at));
        Ok(())
    }

    fn note(&mut self, at: usize) -> Result<()> {
        self.c.skip_space();
        if !self.c.eat_word("for") {
            return self.fail(
                "a note hangs on something",
                "write it like note for Login \"Needs a session\"",
            );
        }
        let target_at = self.c.pos();
        let (target, _) = self.needs_name("write it like note for Login \"Needs a session\"")?;
        self.c.skip_space();
        if self.c.peek() != Some('"') {
            return self.fail("the text of the note is missing", "write it in quotes");
        }
        let text = self.text()?;
        self.room()?;
        self.ends.push((target.clone(), target_at));
        self.marks.at(format!("/notes/{}", self.d.notes.len()), at);
        self.d.notes.push(UseCaseNote {
            target,
            text: text.text,
            markdown: text.markdown,
        });
        self.ends()
    }

    fn table(&mut self) -> Result<()> {
        self.c.skip_space();
        let at = self.c.pos();
        let (id, _) = self.needs_name("write it like json Payload@{ \"a\": 1 }")?;
        if self.names.contains_key(&id) {
            return fail(
                self.c,
                at,
                format!("the name \"{}\" is used twice", excerpt(&id)),
                "give the table a name of its own",
            );
        }
        self.room()?;
        if !self.c.eat("@") || self.c.peek() != Some('{') {
            return self.fail(
                "the data of the table is missing",
                "write it like json Payload@{ \"a\": 1 }",
            );
        }
        let start = self.c.pos();
        let rest = self.c.rest();
        let mut read = serde_json::Deserializer::from_str(rest).into_iter::<Data>();
        let data = match read.next() {
            Some(Ok(d)) => d,
            Some(Err(e)) => {
                let said = e.to_string();
                if said.starts_with("recursion limit exceeded") {
                    return Err(Error::limit(
                        "the nesting of the data",
                        self.limits.max_depth,
                    ));
                }
                let before: usize = rest
                    .split_inclusive('\n')
                    .take(e.line().saturating_sub(1))
                    .map(str::len)
                    .sum();
                let mut inner = (before + e.column().saturating_sub(1)).min(rest.len());
                while !rest.is_char_boundary(inner) {
                    inner -= 1;
                }
                let place = format!(" at line {} column {}", e.line(), e.column());
                let said: String = said
                    .strip_suffix(place.as_str())
                    .unwrap_or(&said)
                    .chars()
                    .take(200)
                    .collect();
                return if said.starts_with(TWICE) {
                    fail(
                        self.c,
                        start + inner,
                        said,
                        "write every key of an object once",
                    )
                } else {
                    fail(
                        self.c,
                        start + inner,
                        format!("this is not valid JSON: {said}"),
                        "names and texts stand in double quotes",
                    )
                };
            }
            None => return self.fail("the data of the table is missing", "write an object"),
        };
        let used = read.byte_offset();
        self.c.set_pos(start + used);
        let i = self.d.tables.len();
        self.marks.at(format!("/tables/{i}"), at);
        self.d.tables.push(UseCaseTable {
            id: id.clone(),
            data,
            ..UseCaseTable::default()
        });
        self.names.insert(id, Is::Table(i));
        let e = self.extras()?;
        self.apply(Is::Table(i), e, &Style::default(), at)?;
        self.ends()
    }

    fn styles(&mut self, word: &str, at: usize) -> Result<()> {
        let rest = self.c.take_line().trim();
        let (names, what) = listed(rest);
        if names.is_empty() || what.is_empty() {
            return fail(
                self.c,
                at,
                format!("\"{word}\" needs a name and what it gets"),
                "write it like style Login fill:#f96, class Login hot or classDef hot fill:#f96",
            );
        }
        // Read once: a long list of names may share a long style.
        let style = if word == "class" {
            Style::default()
        } else {
            Style::from_css(what)
        };
        let classes = class_list(if word == "class" { what } else { "" })?;
        for name in names {
            if word == "classDef" {
                Limits::check(
                    "the number of classes",
                    self.d.classes.len() + 1,
                    self.limits.max_nodes,
                )?;
                self.marks.at(format!("/classes/{name}"), at);
                self.d
                    .classes
                    .entry(name.to_string())
                    .or_default()
                    .apply(&style);
                continue;
            }
            Limits::check(
                "the number of styles",
                self.later.len() + 1,
                self.limits.max_edges,
            )?;
            let mut e = Extras::default();
            if word == "class" {
                e.classes = classes.iter().map(|c| c.to_string()).collect();
            }
            self.later.push((at, name.to_string(), e, style.clone()));
        }
        Ok(())
    }

    /// A run of dashes with what may stand before and after it.
    fn dashes(&mut self) -> Option<(ArrowHead, usize, ArrowHead)> {
        let back = self.c.pos();
        let start = [
            ("<--", ArrowHead::Arrow),
            ("o--", ArrowHead::Circle),
            ("x--", ArrowHead::Cross),
        ]
        .into_iter()
        .find(|(m, _)| self.c.starts_with(m));
        if start.is_some() {
            self.c.bump();
        }
        let n = self.c.take_while(|ch| ch == '-').len();
        if n < 2 {
            self.c.set_pos(back);
            return None;
        }
        let next = self.c.rest();
        // `--o B`, but `-- other`.
        let alone = |r: &str| !r[1..].starts_with(word_char);
        let end = match next.chars().next() {
            Some('>') => ArrowHead::Arrow,
            Some('o') if alone(next) => ArrowHead::Circle,
            Some('x') if alone(next) => ArrowHead::Cross,
            _ => ArrowHead::None,
        };
        if end != ArrowHead::None {
            self.c.bump();
        }
        Some((start.map_or(ArrowHead::None, |s| s.1), n, end))
    }

    /// The operator of a relation.
    fn operator(&mut self, r: &mut UseRelation) -> Result<bool> {
        let at = self.c.pos();
        if self.c.eat("..>") {
            self.c.skip_space();
            self.c.eat(":");
            self.c.skip_space();
            r.kind = if self.c.eat_word("include") {
                UseRelationType::Include
            } else if self.c.eat_word("extend") {
                UseRelationType::Extend
            } else {
                return self.fail(
                    "include or extend is missing here",
                    "write it like Pay ..> : include Login",
                );
            };
            return Ok(true);
        }
        if self.c.eat("--|>") {
            r.kind = UseRelationType::Generalization;
            return Ok(true);
        }
        let Some((start, n, end)) = self.dashes() else {
            return Ok(false);
        };
        (r.arrow_start, r.arrow_end) = (start, end);
        let mut count = n;
        // `-- "label" -->`, or `-- label -->`.
        let back = self.c.pos();
        if end == ArrowHead::None && n == 2 {
            self.c.skip_space();
            let label = if self.c.peek() == Some('"') {
                Some(self.text()?)
            } else {
                let line = self.c.line_from(self.c.pos());
                // Not a sign of the next name: the dashes stand on their own.
                line.find("--").map(|i| {
                    let cut = match line[..i].char_indices().next_back() {
                        Some((j, '<' | 'o' | 'x')) if line[..j].ends_with([' ', '\t']) => j,
                        _ => i,
                    };
                    self.c.set_pos(self.c.pos() + cut);
                    plain_label(line[..cut].trim().to_string())
                })
            };
            self.c.skip_space();
            let second = if label.is_some() { self.dashes() } else { None };
            match (label, second) {
                (Some(l), Some((_, m, end))) if !l.text.trim().is_empty() => {
                    r.label = Some(l.text);
                    r.markdown = l.markdown;
                    r.arrow_end = end;
                    count = m;
                }
                _ => self.c.set_pos(back),
            }
        }
        let fixed = |h: ArrowHead| matches!(h, ArrowHead::Circle | ArrowHead::Cross);
        if count > 2 && (fixed(r.arrow_start) || fixed(r.arrow_end)) {
            return fail(
                self.c,
                at,
                "a relation with a circle or a cross has no length",
                "write it with two dashes: A --o B",
            );
        }
        r.length = u32::try_from(count - 1).unwrap_or(u32::MAX);
        Ok(true)
    }

    /// `Login("Sign in")`, `A --> B`, or what a name gets.
    fn element(&mut self, at: usize) -> Result<()> {
        let Some((id, text)) = self.name()? else {
            let rest = excerpt(self.c.line_from(at));
            return fail(
                self.c,
                at,
                format!("cannot read \"{rest}\""),
                "a line looks like actor A, Login(\"Sign in\"), A --> Login or note for Login \"Text\"",
            );
        };
        let mut e = self.extras()?;
        let plain = e.is_empty() && text.is_none();
        self.c.skip_space();
        if self.c.at_line_end() {
            // Settings and classes alone belong to something declared
            // elsewhere, or declare a use case.
            let elsewhere = e.label.is_none() && text.is_none() && !plain && self.inside.is_none();
            if elsewhere {
                Limits::check(
                    "the number of styles",
                    self.later.len() + 1,
                    self.limits.max_edges,
                )?;
                self.later.push((at, id, e, Style::default()));
                return Ok(());
            }
            if e.label.is_none() {
                e.label = text.map(plain_label);
            }
            let is = self.declare(&id, false, at)?;
            return self.apply(is, e, &Style::default(), at);
        }
        if self.inside.is_some() {
            let rest = excerpt(self.c.line_from(self.c.pos()));
            return self.fail(
                format!("cannot read \"{rest}\" in a boundary"),
                "a boundary holds actors and use cases; relations stand outside, after end",
            );
        }
        let mut r = UseRelation {
            from: id.clone(),
            ..UseRelation::default()
        };
        // `name@-->`
        let back = self.c.pos();
        let edge = self.c.take_while(word_char);
        if !edge.is_empty() && self.c.eat("@") {
            r.id = Some(edge.to_string());
        } else {
            self.c.set_pos(back);
        }
        if !self.operator(&mut r)? {
            let rest = excerpt(self.c.line_from(back));
            return fail(
                self.c,
                back,
                format!("cannot read \"{rest}\" here"),
                "a relation looks like A --> B, A -- \"text\" --> B, A --|> B or A ..> : include B",
            );
        }
        self.end(id, text, e, at)?;
        self.c.skip_space();
        let to_at = self.c.pos();
        let (to, text) = self.needs_name("write it like A --> B")?;
        r.to = to.clone();
        let e = self.extras()?;
        self.end(to, text, e, to_at)?;
        Limits::check(
            "the number of relations",
            self.d.relations.len() + 1,
            self.limits.max_edges,
        )?;
        let i = self.d.relations.len();
        self.marks.at(format!("/relations/{i}"), at);
        if let Some(name) = &r.id
            && self.names.insert(name.clone(), Is::Relation(i)).is_some()
        {
            return fail(
                self.c,
                back,
                format!("the name \"{}\" is used twice", excerpt(name)),
                "give the relation a name of its own",
            );
        }
        self.d.relations.push(r);
        self.ends()
    }

    /// One end of a relation. With a label it is declared right here.
    fn end(&mut self, id: String, text: Option<String>, mut e: Extras, at: usize) -> Result<()> {
        if e.label.is_none() {
            e.label = text.map(plain_label);
        }
        if e.is_empty() {
            self.ends.push((id, at));
            return Ok(());
        }
        let is = match self.names.get(&id).copied() {
            Some(is) => is,
            None => self.declare(&id, false, at)?,
        };
        self.apply(is, e, &Style::default(), at)
    }

    fn statement(&mut self) -> Result<()> {
        let at = self.c.pos();
        let word = self.c.take_while(word_char);
        if self.inside.is_some() {
            if word == "end" && self.c.line_from(self.c.pos()).trim().is_empty() {
                self.inside = None;
                return self.ends();
            }
            if word == "actor" && self.then_name() {
                return self.actor();
            }
            self.c.set_pos(at);
            return self.element(at);
        }
        if self.then_name() {
            match word {
                "actor" => return self.actor(),
                "systemBoundary" => return self.boundary(),
                "note" => return self.note(at),
                "json" => return self.table(),
                "style" | "class" | "classDef" => return self.styles(word, at),
                "direction" => {
                    let rest = self.c.take_line().trim();
                    let Some(dir) = Direction::parse(rest) else {
                        return fail(
                            self.c,
                            at,
                            format!("\"{}\" is not a direction", excerpt(rest)),
                            "one of TB, BT, LR, RL",
                        );
                    };
                    self.d.direction = Some(dir);
                    return Ok(());
                }
                _ => {}
            }
        }
        self.c.set_pos(at);
        self.element(at)
    }
}

fn plain_label(text: String) -> Label {
    Label {
        text,
        markdown: false,
        square: false,
    }
}

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    c.take_while(|ch| ch.is_alphanumeric() || ch == '-');
    let mut p = Parser {
        c,
        limits,
        marks,
        d: UseCases::default(),
        names: HashMap::new(),
        ends: Vec::new(),
        later: Vec::new(),
        inside: None,
    };
    p.ends()?;
    loop {
        p.c.skip_blank();
        if p.c.at_end() {
            break;
        }
        if accessibility(p.c, meta)? {
            continue;
        }
        p.statement()?;
    }
    if let Some((_, at)) = p.inside {
        return fail(
            p.c,
            at,
            "this boundary is not closed",
            "close it with a line that says end",
        );
    }
    // Who is in a relation and nowhere declared is a use case.
    for (id, at) in std::mem::take(&mut p.ends) {
        if !p.names.contains_key(&id) {
            p.declare(&id, false, at)?;
        }
    }
    for (at, name, e, style) in std::mem::take(&mut p.later) {
        let Some(is) = p.names.get(&name).copied() else {
            let hint = suggest(&name, p.names.keys().map(String::as_str));
            return fail(
                p.c,
                at,
                format!("there is nothing named \"{}\"", excerpt(&name)),
                hint.as_deref()
                    .unwrap_or("declare it first, for example: Login(\"Sign in\")"),
            );
        };
        p.apply(is, e, &style, at)?;
    }
    Ok(Diagram::UseCase(p.d))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(src: &str) -> UseCases {
        match crate::parse::parse(src, &Limits::default())
            .unwrap_or_else(|e| panic!("{src}\n{e}"))
            .diagram
        {
            Diagram::UseCase(d) => d,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn declarations() {
        let d = read(
            "usecase\n direction LR\n actor Customer\n actor Admin(\"Main (admin)\")@{ type: hollow,\n  business: true } <<Employee>>:::hot,cold\n actor I@{ icon: \"cloud\" }\n Login(\"Sign in\")\n Report[Generate report]\n \"Reset password\"\n Md(\"`a **b**\nc`\")\n systemBoundary sb[\"The (shop)\"]@{ type: package }:::hot\n  actor Clerk\n  %% no\n  Pay\n  Sell(Sell things) <<Core>>\n end\n systemBoundary \"Other one\"\n end\n Other_one@{ type: package }\n note for Login \"`Needs **x**`\"\n json Payload@{\n  \"b\": {\"x\": [1, {\"y\": null}]}, \"a\": \"}\"\n }:::data\n classDef hot,cold fill:#f00\n class Login,Payload hot\n style Pay stroke:#0f0\n",
        );
        assert_eq!(d.direction, Some(Direction::Lr));
        let a = &d.actors[1];
        assert_eq!((a.kind, a.business), (ActorType::Hollow, true));
        assert_eq!(a.label.as_deref(), Some("Main (admin)"));
        assert_eq!(a.stereotype.as_deref(), Some("Employee"));
        assert_eq!(a.classes, ["hot", "cold"]);
        assert_eq!(d.actors[2].icon.as_deref(), Some("cloud"));
        let names: Vec<&str> = d.usecases.iter().map(|u| u.id.as_str()).collect();
        assert_eq!(
            names,
            ["Login", "Report", "Reset_password", "Md", "Pay", "Sell"]
        );
        assert_eq!(d.usecases[1].shape, UseCaseShape::Rect);
        assert_eq!(d.usecases[2].label.as_deref(), Some("Reset password"));
        assert!(d.usecases[3].markdown);
        assert!(d.usecases[4].style.stroke.is_some());
        assert_eq!(d.usecases[5].stereotype.as_deref(), Some("Core"));
        assert_eq!(d.boundaries[0].members, ["Clerk", "Pay", "Sell"]);
        assert_eq!(d.boundaries[1].kind, BoundaryType::Package);
        assert_eq!(d.boundaries[1].label.as_deref(), Some("Other one"));
        assert_eq!(d.notes[0].target, "Login");
        assert_eq!(d.tables[0].classes, ["data", "hot"]);
        assert_eq!(
            serde_json::to_string(&d.tables[0].data).unwrap(),
            r#"{"b":{"x":[1,{"y":null}]},"a":"}"}"#
        );
    }

    #[test]
    fn relations() {
        use ArrowHead::{Arrow, Circle, Cross, None as No};
        let d = read(
            "usecase\n actor A\n A --> B\n A <-- B\n A -- B\n A --o B\n A o-- B\n A --x B\n A x-- B\n A ---> B\n A -- \"include it\" ----> B\n A -- plain text --> B\n A go@-- \"x\" --- B\n go@{ animation: fast }\n style go stroke:#f00\n B ..> : include C\n D ..> : extend B\n C --|> B\n A -- \"Reset password\"\n A --> other(\"O\")\n A --> xx\n A --- oo\n",
        );
        let got: Vec<_> = d
            .relations
            .iter()
            .map(|r| (r.arrow_start, r.arrow_end, r.length, r.label.as_deref()))
            .collect();
        assert_eq!(
            got,
            [
                (No, Arrow, 1, None),
                (Arrow, No, 1, None),
                (No, No, 1, None),
                (No, Circle, 1, None),
                (Circle, No, 1, None),
                (No, Cross, 1, None),
                (Cross, No, 1, None),
                (No, Arrow, 2, None),
                (No, Arrow, 3, Some("include it")),
                (No, Arrow, 1, Some("plain text")),
                (No, No, 2, Some("x")),
                (No, No, 1, None),
                (No, No, 1, None),
                (No, No, 1, None),
                (No, No, 1, None),
                (No, Arrow, 1, None),
                (No, Arrow, 1, None),
                (No, No, 2, None),
            ]
        );
        assert!(d.relations[10].style.stroke.is_some());
        assert_eq!(d.relations[11].kind, UseRelationType::Include);
        assert_eq!(d.relations[12].kind, UseRelationType::Extend);
        assert_eq!(d.relations[13].kind, UseRelationType::Generalization);
        assert_eq!(d.relations[14].to, "Reset_password");
        let names: Vec<&str> = d.usecases.iter().map(|u| u.id.as_str()).collect();
        assert_eq!(
            names,
            ["Reset_password", "other", "B", "C", "D", "xx", "oo"]
        );
    }

    #[test]
    fn mistakes_are_placed() {
        for (src, at, word) in [
            ("actor A\nactor A[x]", (3, 7), "round"),
            ("A(\"x", (2, 3), "not closed"),
            ("A(x", (2, 2), "label"),
            ("A --> ", (2, 7), "name"),
            ("A ~~ B", (2, 3), "cannot read"),
            ("A ..> B", (2, 7), "include or extend"),
            ("A ---o B", (2, 3), "length"),
            ("A --> B C", (2, 9), "cannot read"),
            ("systemBoundary x\n A", (2, 16), "not closed"),
            ("systemBoundary x\n A --> B\nend", (3, 4), "in a boundary"),
            ("actor A@{ type: big }", (2, 7), "type"),
            ("actor A@{ fillColor: red }", (2, 7), "fillColor"),
            ("actor A\nA(x)", (3, 1), "twice"),
            ("note for A", (2, 11), "text of the note"),
            ("json P@{ \"a\": }", (2, 15), "JSON"),
            ("style X fill:red", (2, 1), "nothing named"),
            ("actor A\nB\nA ..> : include B", (4, 1), "two use cases"),
            ("?", (2, 1), "cannot read"),
        ] {
            let e = crate::parse::parse(&format!("usecase\n{src}"), &Limits::default())
                .map(|d| panic!("{src}: {d:?}"))
                .unwrap_err();
            let p = &e.problems()[0];
            assert!(p.message.contains(word), "{src}: {e}");
            assert_eq!((p.line, p.column), at, "{src}: {e}");
        }
    }
}
