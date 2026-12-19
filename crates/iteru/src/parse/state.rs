//! Reads state diagrams: `stateDiagram` and `stateDiagram-v2`.

use std::collections::{HashMap, HashSet};

use super::{Cursor, Marks, accessibility, class_list, excerpt, unquote};
use crate::error::{Error, Result};
use crate::limits::Limits;
use crate::model::{
    Diagram, Direction, Meta, NoteSide, State, StateDiagram, StateKind, StateNote, Style,
    Transition,
};

/// A state whose braces are open.
struct Scope {
    /// The state.
    state: usize,
    /// Where its `{` is.
    open_at: usize,
    /// The region that is being read, once the state has been divided.
    region: Option<usize>,
    /// How many regions the state has.
    regions: usize,
    /// Whether `--` was read and nothing has followed it yet.
    divided: bool,
}

struct Parser<'a, 'c> {
    c: &'c mut Cursor<'a>,
    limits: &'c Limits,
    d: StateDiagram,
    index: HashMap<String, usize>,
    scopes: Vec<Scope>,
    /// States that are inside another state already.
    placed: HashSet<String>,
    /// The state each state is inside.
    parent: HashMap<usize, usize>,
    /// Where the statement that is read now starts.
    stmt: usize,
    marks: &'c mut Marks,
}

const HINT: &str = "a transition looks like A --> B : text, a description like A : text, and a state with states inside like state A { ... }";

impl<'a> Parser<'a, '_> {
    fn label_ok(&self, text: &str) -> Result<()> {
        Limits::check(
            "the length of a label in characters",
            text.chars().count(),
            self.limits.max_label_chars,
        )
    }

    /// The state that holds what is read now, if any.
    fn container(&self) -> Option<usize> {
        self.scopes.last().map(|s| s.region.unwrap_or(s.state))
    }

    /// Finds a state or makes it, and puts it into the state that is open.
    fn state(&mut self, id: &str, kind: StateKind) -> Result<usize> {
        self.open_region()?;
        let i = match self.index.get(id) {
            Some(&i) => i,
            None => {
                Limits::check(
                    "the number of states",
                    self.d.states.len() + 1,
                    self.limits.max_nodes,
                )?;
                self.index.insert(id.to_string(), self.d.states.len());
                self.marks
                    .at(format!("/states/{}", self.d.states.len()), self.stmt);
                self.d.states.push(State {
                    id: id.to_string(),
                    kind,
                    ..State::default()
                });
                self.d.states.len() - 1
            }
        };
        if let Some(c) = self.container()
            && c != i
            && !self.scopes.iter().any(|s| s.state == i)
            && !self.placed.contains(id)
        {
            // A state cannot go into a state that is inside it.
            let mut up = Some(c);
            let mut steps = 0;
            while let Some(u) = up {
                if u == i {
                    return Err(Error::input(
                        self.c
                            .problem_at(
                                self.stmt,
                                format!(
                                    "the state \"{}\" cannot be inside \"{}\", which is inside it",
                                    excerpt(id),
                                    excerpt(
                                        &self.d.states[self.scopes.last().map_or(c, |s| s.state)]
                                            .id
                                    )
                                ),
                            )
                            .hint("a state is inside one other state at most"),
                    ));
                }
                steps += 1;
                up = self
                    .parent
                    .get(&u)
                    .copied()
                    .filter(|_| steps <= self.d.states.len());
            }
            self.placed.insert(id.to_string());
            self.parent.insert(i, c);
            self.d.states[c].members.push(id.to_string());
        }
        Ok(i)
    }

    /// Reads the name of a state, or `[*]`. `source` says which of the two
    /// things `[*]` means here: the start or the end.
    fn name(&mut self, source: bool) -> Result<Option<usize>> {
        let i = if self.c.starts_with("[*]") {
            self.open_region()?;
            self.c.eat("[*]");
            let scope = self
                .container()
                .map(|c| self.d.states[c].id.clone())
                .unwrap_or_default();
            let (id, kind) = if source {
                (format!("{scope}[start]"), StateKind::Start)
            } else {
                (format!("{scope}[end]"), StateKind::End)
            };
            self.state(&id, kind)?
        } else {
            let rest = self.c.rest();
            let mut end = 0;
            let mut chars = rest.char_indices().peekable();
            while let Some((i, ch)) = chars.next() {
                let joins = matches!(ch, '-' | '.')
                    && i > 0
                    && chars
                        .peek()
                        .is_some_and(|(_, n)| n.is_alphanumeric() || *n == '_');
                if !(ch.is_alphanumeric() || ch == '_' || joins) {
                    break;
                }
                end = i + ch.len_utf8();
            }
            if end == 0 {
                return Ok(None);
            }
            self.c.set_pos(self.c.pos() + end);
            self.state(&rest[..end], StateKind::State)?
        };
        while self.c.eat(":::") {
            let class = self
                .c
                .take_while(|c| c.is_alphanumeric() || c == '_' || c == '-')
                .to_string();
            if class.is_empty() {
                return self.c.fail("a class name is missing after :::", None);
            }
            self.add_class(i, &class);
        }
        Ok(Some(i))
    }

    fn add_class(&mut self, state: usize, class: &str) {
        let s = &mut self.d.states[state];
        if !s.classes.iter().any(|c| c == class) && s.classes.len() < 32 {
            s.classes.push(class.to_string());
        }
    }

    /// Adds a line to what a state shows.
    fn describe(&mut self, state: usize, text: &str) -> Result<()> {
        let text = unquote(text.trim());
        if text.is_empty() {
            return Ok(());
        }
        let s = &mut self.d.states[state];
        let label = match s.label.take() {
            Some(old) => format!("{old}\n{text}"),
            None => text.to_string(),
        };
        self.label_ok(&label)?;
        self.d.states[state].label = Some(label);
        Ok(())
    }

    /// Takes the text up to the end of the line. Inside a state a `}` at
    /// the end of the line, after a space, closes the state and is left.
    fn take_text(&mut self) -> &'a str {
        let from = self.c.pos();
        let line = self.c.take_line();
        if self.scopes.is_empty() {
            return line;
        }
        let trimmed = line.trim_end();
        match trimmed.strip_suffix('}') {
            Some(before) if before.is_empty() || before.ends_with([' ', '\t']) => {
                self.c.set_pos(from + before.len());
                before
            }
            _ => line,
        }
    }

    fn end_of_line(&mut self) -> Result<()> {
        self.c.skip_space();
        self.c.eat(";");
        self.c.skip_space();
        if self.c.at_line_end() || (self.c.starts_with("}") && !self.scopes.is_empty()) {
            return Ok(());
        }
        let found = excerpt(self.c.rest());
        Err(Error::input(
            self.c
                .problem(format!("cannot read \"{found}\" here"))
                .hint(HINT),
        ))
    }

    /// `state "text" as A`, `state A <<choice>>`, `state A { ... }`.
    fn state_statement(&mut self) -> Result<()> {
        self.c.skip_space();
        let mut label = None;
        if self.c.starts_with("\"") {
            let at = self.c.pos();
            self.c.bump();
            let rest = self.c.rest();
            let Some(end) = rest.find('"').filter(|e| !rest[..*e].contains('\n')) else {
                return Err(Error::input(
                    self.c
                        .problem_at(at, "the text in quotes is not closed")
                        .hint("end it with \""),
                ));
            };
            label = Some(rest[..end].to_string());
            self.c.set_pos(self.c.pos() + end + 1);
            self.c.skip_space();
            if !self.c.eat_word("as") {
                return self.c.fail(
                    "the name of the state is missing after its text",
                    Some("write it like: state \"A long text\" as A"),
                );
            }
            self.c.skip_space();
        }
        let at = self.c.pos();
        let Some(i) = self.name(true)? else {
            let found = excerpt(self.c.rest());
            return Err(Error::input(
                self.c
                    .problem(format!("expected the name of a state, found \"{found}\""))
                    .hint("names are made of letters, digits, _ and -"),
            ));
        };
        if let Some(text) = label {
            self.label_ok(&text)?;
            self.d.states[i].label = Some(text);
        }
        self.c.skip_space();
        for (open, close) in [("<<", ">>"), ("[[", "]]")] {
            if self.c.eat(open) {
                let word = self.c.take_while(|c| c.is_ascii_alphabetic());
                let kind = match word {
                    "choice" => StateKind::Choice,
                    "fork" => StateKind::Fork,
                    "join" => StateKind::Join,
                    _ => {
                        return self.c.fail(
                            format!("\"{}\" is not a kind of state", excerpt(word)),
                            Some("one of <<choice>>, <<fork>>, <<join>>"),
                        );
                    }
                };
                if !self.c.eat(close) {
                    return self.c.fail(
                        format!("{close} is missing"),
                        Some("write it like <<choice>>"),
                    );
                }
                if !self.d.states[i].members.is_empty() {
                    return Err(Error::input(
                        self.c
                            .problem_at(
                                at,
                                format!(
                                    "the state \"{}\" holds other states, so it cannot be a {word}",
                                    excerpt(&self.d.states[i].id)
                                ),
                            )
                            .hint("give the choice, fork or join a name of its own"),
                    ));
                }
                if self.d.states[i].kind == StateKind::State {
                    self.d.states[i].kind = kind;
                }
                self.c.skip_space();
            }
        }
        if self.c.starts_with(":") && !self.c.starts_with(":::") {
            self.c.bump();
            let text = self.take_text();
            return self.describe(i, text);
        }
        if self.c.starts_with("{") {
            if self.d.states[i].kind != StateKind::State {
                return Err(Error::input(
                    self.c
                        .problem_at(at, "only a plain state can hold other states")
                        .hint("a start, an end, a choice, a fork and a join have no braces"),
                ));
            }
            if self.scopes.iter().any(|s| s.state == i) {
                return Err(Error::input(self.c.problem_at(
                    at,
                    format!(
                        "the state \"{}\" is opened inside itself",
                        excerpt(&self.d.states[i].id)
                    ),
                )));
            }
            Limits::check(
                "the nesting of states",
                self.scopes.len() + 2,
                self.limits.max_depth,
            )?;
            let open_at = self.c.pos();
            self.c.bump();
            // A state that is opened again goes on where it was left: in
            // the last of its regions, if it has some.
            let regions: Vec<usize> = self.d.states[i]
                .members
                .iter()
                .filter_map(|m| self.index.get(m.as_str()).copied())
                .filter(|&m| self.d.states[m].kind == StateKind::Region)
                .collect();
            self.scopes.push(Scope {
                state: i,
                open_at,
                region: regions.last().copied(),
                regions: regions.len(),
                divided: false,
            });
            return Ok(());
        }
        self.end_of_line()
    }

    /// `--` inside a state: what follows runs beside what came before. The
    /// region is made when something follows, so that a `--` with nothing
    /// before or after it makes no empty region.
    fn divide(&mut self) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.divided = true;
        }
    }

    /// Makes the region that a `--` asked for, now that it gets a state.
    fn open_region(&mut self) -> Result<()> {
        let Some(scope) = self.scopes.last_mut().filter(|s| s.divided) else {
            return Ok(());
        };
        scope.divided = false;
        let (owner, first) = (scope.state, scope.regions == 0);
        let owner_id = self.d.states[owner].id.clone();
        if first {
            if self.d.states[owner].members.is_empty() {
                // Nothing came before the `--`: there is nothing to divide.
                return Ok(());
            }
            // What was read so far becomes the first region.
            let id = format!("{owner_id}[region 1]");
            let r = self.region(&id, owner)?;
            let members = std::mem::take(&mut self.d.states[owner].members);
            for m in &members {
                if let Some(&k) = self.index.get(m.as_str()) {
                    self.parent.insert(k, r);
                }
            }
            self.d.states[r].members = members;
            self.d.states[owner].members.push(id);
            if let Some(s) = self.scopes.last_mut() {
                s.regions = 1;
            }
        }
        let n = self.scopes.last().map_or(1, |s| s.regions) + 1;
        Limits::check("the number of regions of a state", n, MAX_REGIONS)?;
        let id = format!("{owner_id}[region {n}]");
        let r = self.region(&id, owner)?;
        self.d.states[owner].members.push(id);
        if let Some(s) = self.scopes.last_mut() {
            s.regions = n;
            s.region = Some(r);
        }
        Ok(())
    }

    fn region(&mut self, id: &str, owner: usize) -> Result<usize> {
        if self.index.contains_key(id) {
            return Err(Error::input(
                self.c
                    .problem_at(
                        self.stmt,
                        format!("the name \"{}\" is taken by a state", excerpt(id)),
                    )
                    .hint("names that end in [region 1], [region 2] and so on are made for the parts between --"),
            ));
        }
        Limits::check(
            "the number of states",
            self.d.states.len() + 1,
            self.limits.max_nodes,
        )?;
        Limits::check(
            "the nesting of states",
            self.scopes.len() + 2,
            self.limits.max_depth,
        )?;
        self.index.insert(id.to_string(), self.d.states.len());
        self.placed.insert(id.to_string());
        self.parent.insert(self.d.states.len(), owner);
        self.marks
            .at(format!("/states/{}", self.d.states.len()), self.stmt);
        self.d.states.push(State {
            id: id.to_string(),
            kind: StateKind::Region,
            ..State::default()
        });
        Ok(self.d.states.len() - 1)
    }

    /// `note left of A : text`, or with the text on lines of its own up to
    /// `end note`.
    fn note_statement(&mut self) -> Result<()> {
        let at = self.c.pos();
        self.c.skip_space();
        let position = if self.c.eat_word("left") {
            NoteSide::LeftOf
        } else if self.c.eat_word("right") {
            NoteSide::RightOf
        } else {
            return self.c.fail(
                "a note stands left of or right of a state",
                Some("write it like: note right of A : text"),
            );
        };
        self.c.skip_space();
        if !self.c.eat_word("of") {
            return self.c.fail(
                "\"of\" is missing",
                Some("write it like: note right of A : text"),
            );
        }
        self.c.skip_space();
        let Some(i) = self.name(true)? else {
            return self.c.fail(
                "the state the note belongs to is missing",
                Some("write it like: note right of A : text"),
            );
        };
        self.c.skip_space();
        let text = if self.c.eat(":") {
            self.take_text().trim().to_string()
        } else if self.c.at_line_end() {
            self.c.take_line();
            let mut lines: Vec<&str> = Vec::new();
            loop {
                if self.c.at_end() {
                    return Err(Error::input(
                        self.c
                            .problem_at(at, "the note that starts here is not closed")
                            .hint("end it with a line that holds only: end note"),
                    ));
                }
                self.c.bump();
                let line = self.c.take_line().trim();
                let mut words = line.split_whitespace();
                if words.next() == Some("end")
                    && words.next() == Some("note")
                    && words.next().is_none()
                {
                    break;
                }
                lines.push(line);
            }
            lines.join("\n").trim().to_string()
        } else {
            let found = excerpt(self.c.rest());
            return self.c.fail(
                format!("cannot read \"{found}\" here"),
                Some("write it like: note right of A : text"),
            );
        };
        if text.is_empty() {
            return Err(Error::input(
                self.c
                    .problem_at(at, "the note has no text")
                    .hint("write it like: note right of A : text"),
            ));
        }
        self.label_ok(&text)?;
        self.marks
            .at(format!("/notes/{}", self.d.notes.len()), self.stmt);
        Limits::check(
            "the number of notes",
            self.d.notes.len() + 1,
            self.limits.max_nodes,
        )?;
        self.d.notes.push(StateNote {
            text,
            target: self.d.states[i].id.clone(),
            position,
        });
        Ok(())
    }

    /// `classDef`, `class` and `style`.
    fn style_statement(&mut self, keyword: &str) -> Result<()> {
        // The names, with commas between them and spaces as one likes.
        let mut names: Vec<&str> = Vec::new();
        loop {
            self.c.skip_space();
            let at = self.c.pos();
            let name = self.c.take_while(|c| !c.is_whitespace() && c != ',');
            let plain = !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'));
            if !plain {
                return Err(Error::input(
                    self.c
                        .problem_at(
                            at,
                            if name.is_empty() {
                                format!("a name is missing after {keyword}")
                            } else {
                                format!("\"{}\" is not a name", excerpt(name))
                            },
                        )
                        .hint("names are made of letters, digits, _ and -"),
                ));
            }
            Limits::check(
                "the number of names",
                names.len() + 1,
                self.limits.max_nodes,
            )?;
            names.push(name);
            self.c.skip_space();
            if !self.c.eat(",") {
                break;
            }
        }
        let rest = self.c.take_line().trim().trim_end_matches(';').trim();
        let classes = class_list(if keyword == "class" { rest } else { "" })?;
        let style = Style::from_css(if keyword == "class" { "" } else { rest });
        for name in names {
            match keyword {
                "classDef" => {
                    Limits::check(
                        "the number of classes",
                        self.d.classes.len() + 1,
                        self.limits.max_nodes,
                    )?;
                    self.d
                        .classes
                        .entry(name.to_string())
                        .or_default()
                        .apply(&style);
                }
                "class" => {
                    let i = self.state(name, StateKind::State)?;
                    for class in &classes {
                        self.add_class(i, class);
                    }
                }
                _ => {
                    let i = self.state(name, StateKind::State)?;
                    self.d.states[i].style.apply(&style);
                }
            }
        }
        Ok(())
    }

    fn statement(&mut self, meta: &mut Meta) -> Result<()> {
        if accessibility(self.c, meta)? {
            return Ok(());
        }
        if self.c.starts_with("}") && !self.scopes.is_empty() {
            self.c.bump();
            self.scopes.pop();
            return Ok(());
        }
        if self.c.line_from(self.c.pos()).trim() == "--" && !self.scopes.is_empty() {
            self.c.take_line();
            self.divide();
            return Ok(());
        }
        let start = self.c.pos();
        self.stmt = start;
        if let Some(block) = super::embed::read(self.c, self.limits)? {
            let i = self.state(&block.id, StateKind::State)?;
            self.d.states[i].label = block.title;
            self.d.states[i].diagram = Some(block.diagram);
            return self.end_of_line();
        }
        for keyword in [
            "direction",
            "state",
            "note",
            "classDef",
            "class",
            "style",
            "hide",
            "scale",
        ] {
            if !self.c.eat_word(keyword) {
                continue;
            }
            // The word is a state if a transition or a description follows.
            let rest = self.c.line_from(self.c.pos()).trim_start();
            if rest.starts_with("-->") || (rest.starts_with(':') && !rest.starts_with(":::")) {
                self.c.set_pos(start);
                break;
            }
            return match keyword {
                "direction" => {
                    self.c.skip_space();
                    let word = self.c.take_while(|c| c.is_ascii_alphabetic());
                    let Some(dir) = Direction::parse(word) else {
                        return self.c.fail(
                            format!("\"{}\" is not a direction", excerpt(word)),
                            Some("one of TB, BT, LR, RL"),
                        );
                    };
                    match self.scopes.last() {
                        Some(s) => self.d.states[s.state].direction = Some(dir),
                        None => self.d.direction = Some(dir),
                    }
                    self.end_of_line()
                }
                "state" => self.state_statement(),
                "note" => self.note_statement(),
                // Settings of other renderers that change nothing here.
                "hide" | "scale" => {
                    self.c.take_line();
                    Ok(())
                }
                _ => self.style_statement(keyword),
            };
        }
        let Some(from) = self.name(true)? else {
            let found = excerpt(self.c.rest());
            return Err(Error::input(
                self.c
                    .problem(format!("cannot read \"{found}\" here"))
                    .hint(HINT),
            ));
        };
        self.c.skip_space();
        if self.c.eat("-->") {
            self.c.skip_space();
            let Some(to) = self.name(false)? else {
                return self.c.fail(
                    "the state the transition leads to is missing",
                    Some("write it like A --> B, or A --> [*] for the end"),
                );
            };
            self.c.skip_space();
            let mut label = String::new();
            if self.c.eat(":") {
                label = self.take_text().trim().to_string();
                self.label_ok(&label)?;
            }
            self.marks.at(
                format!("/transitions/{}", self.d.transitions.len()),
                self.stmt,
            );
            Limits::check(
                "the number of transitions",
                self.d.transitions.len() + 1,
                self.limits.max_edges,
            )?;
            self.d.transitions.push(Transition {
                from: self.d.states[from].id.clone(),
                to: self.d.states[to].id.clone(),
                label,
            });
            return self.end_of_line();
        }
        if self.c.starts_with(":") {
            self.c.bump();
            let text = self.take_text();
            return self.describe(from, text);
        }
        self.end_of_line()
    }

    fn finish(self) -> Result<StateDiagram> {
        if let Some(s) = self.scopes.last() {
            return Err(Error::input(
                self.c
                    .problem_at(s.open_at, "the state that starts with { is not closed")
                    .hint("end it with }"),
            ));
        }
        Ok(self.d)
    }
}

/// The most regions one state can have.
pub(crate) const MAX_REGIONS: usize = 64;

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    if !c.eat_word("stateDiagram-v2") {
        c.eat_word("stateDiagram");
    }
    let mut p = Parser {
        c,
        limits,
        d: StateDiagram::default(),
        index: HashMap::new(),
        scopes: Vec::new(),
        placed: HashSet::new(),
        parent: HashMap::new(),
        stmt: 0,
        marks,
    };
    loop {
        p.c.skip_blank();
        if p.c.at_end() {
            break;
        }
        p.statement(meta)?;
    }
    Ok(Diagram::State(p.finish()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Document;

    fn read(src: &str) -> StateDiagram {
        match crate::parse::parse(src, &Limits::default()) {
            Ok(Document {
                diagram: Diagram::State(d),
                ..
            }) => d,
            other => panic!("{other:?}"),
        }
    }

    fn problem(src: &str) -> crate::error::Problem {
        crate::parse::parse(src, &Limits::default())
            .unwrap_err()
            .problems()[0]
            .clone()
    }

    fn get<'a>(d: &'a StateDiagram, id: &str) -> &'a State {
        d.states
            .iter()
            .find(|s| s.id == id)
            .unwrap_or_else(|| panic!("no state {id}"))
    }

    #[test]
    fn states_transitions_and_descriptions() {
        let d = read(
            "stateDiagram-v2\n  [*] --> Still\n  Still --> Moving : push\n  Moving --> Still\n  Moving --> Crash:::bad\n  Crash --> [*]\n  state \"Not moving at all\" as Still\n  Moving : In motion\n  Moving : and fast\n  Lonely\n  state Other",
        );
        let ids: Vec<&str> = d.states.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "[start]", "Still", "Moving", "Crash", "[end]", "Lonely", "Other"
            ]
        );
        assert_eq!(get(&d, "[start]").kind, StateKind::Start);
        assert_eq!(get(&d, "[end]").kind, StateKind::End);
        assert_eq!(get(&d, "Still").label.as_deref(), Some("Not moving at all"));
        assert_eq!(
            get(&d, "Moving").label.as_deref(),
            Some("In motion\nand fast")
        );
        assert_eq!(get(&d, "Crash").classes, ["bad"]);
        assert_eq!(d.transitions.len(), 5);
        assert_eq!(d.transitions[1].label, "push");
        assert_eq!(d.transitions[4].to, "[end]");
        // The older header and no spaces.
        let d = read("stateDiagram\n  A-->B\n  B-->[*]");
        assert_eq!(d.transitions.len(), 2);
    }

    #[test]
    fn states_inside_states() {
        let d = read(
            "stateDiagram-v2\n  [*] --> First\n  state First {\n    direction LR\n    [*] --> Second\n    state Second {\n      [*] --> third\n      third --> [*]\n    }\n    Second --> [*]\n  }\n  First --> Done\n  state \"Really done\" as Done {\n    x --> y\n  }",
        );
        assert_eq!(
            get(&d, "First").members,
            ["First[start]", "Second", "First[end]"]
        );
        assert_eq!(get(&d, "First").direction, Some(Direction::Lr));
        assert_eq!(
            get(&d, "Second").members,
            ["Second[start]", "third", "Second[end]"]
        );
        assert_eq!(get(&d, "Done").members, ["x", "y"]);
        assert_eq!(get(&d, "Done").label.as_deref(), Some("Really done"));
        assert!(d.direction.is_none());
        assert_eq!(get(&d, "First[start]").kind, StateKind::Start);
        // A state that was named outside first moves inside when it is
        // named there; one that is inside stays where it is.
        let d = read(
            "stateDiagram-v2\n  A --> B\n  state C {\n    B --> D\n  }\n  state E {\n    D --> A\n  }",
        );
        assert_eq!(get(&d, "C").members, ["B", "D"]);
        assert_eq!(get(&d, "E").members, ["A"]);
    }

    #[test]
    fn choices_forks_and_regions() {
        let d = read(
            "stateDiagram-v2\n  state decide <<choice>>\n  state split <<fork>>\n  state merge [[join]]\n  [*] --> decide\n  decide --> split : if yes\n  split --> A\n  split --> B\n  A --> merge\n  B --> merge\n  state Active {\n    [*] --> NumOff\n    NumOff --> NumOn : press\n    --\n    [*] --> CapsOff\n    --\n    [*] --> ScrollOff\n  }",
        );
        assert_eq!(get(&d, "decide").kind, StateKind::Choice);
        assert_eq!(get(&d, "split").kind, StateKind::Fork);
        assert_eq!(get(&d, "merge").kind, StateKind::Join);
        assert_eq!(
            get(&d, "Active").members,
            ["Active[region 1]", "Active[region 2]", "Active[region 3]"]
        );
        let r1 = get(&d, "Active[region 1]");
        assert_eq!(r1.kind, StateKind::Region);
        assert_eq!(r1.members, ["Active[start]", "NumOff", "NumOn"]);
        assert_eq!(
            get(&d, "Active[region 2]").members,
            ["Active[region 2][start]", "CapsOff"]
        );
        assert_eq!(
            get(&d, "Active[region 3]").members,
            ["Active[region 3][start]", "ScrollOff"]
        );
    }

    #[test]
    fn notes_and_styles() {
        let d = read(
            "stateDiagram-v2\n  direction LR\n  A --> B\n  note right of A : Short one\n  note left of B\n    First line\n    second line\n  end note\n  classDef hot,cold fill:#f00\n  class A,B hot\n  style B stroke:#00f\n  hide empty description\n  scale 350 width",
        );
        assert_eq!(d.direction, Some(Direction::Lr));
        assert_eq!(d.notes.len(), 2);
        assert_eq!(
            (d.notes[0].target.as_str(), d.notes[0].position),
            ("A", NoteSide::RightOf)
        );
        assert_eq!(d.notes[0].text, "Short one");
        assert_eq!(d.notes[1].position, NoteSide::LeftOf);
        assert_eq!(d.notes[1].text, "First line\nsecond line");
        assert_eq!(d.classes.len(), 2);
        assert_eq!(get(&d, "A").classes, ["hot"]);
        assert!(get(&d, "B").style.stroke.is_some());
        assert_eq!(d.states.len(), 2);
    }

    #[test]
    fn keywords_can_be_names() {
        let d = read(
            "stateDiagram-v2\n  state --> note : go\n  note --> class\n  class : A text\n  direction --> hide",
        );
        assert_eq!(d.transitions.len(), 3);
        assert_eq!(d.transitions[0].from, "state");
        assert_eq!(get(&d, "class").label.as_deref(), Some("A text"));
    }

    #[test]
    fn errors_say_what_to_write() {
        let p = problem("stateDiagram-v2\n  state A {\n    B --> C\n");
        assert_eq!((p.line, p.column), (2, 11));
        assert!(p.message.contains("not closed"));
        let p = problem("stateDiagram-v2\n  A => B");
        assert_eq!(p.line, 2);
        assert!(p.hint.unwrap().contains("A --> B"));
        let p = problem("stateDiagram-v2\n  A --> ");
        assert!(p.message.contains("leads to"));
        let p = problem("stateDiagram-v2\n  note over A : x");
        assert!(p.message.contains("left of or right of"));
        let p = problem("stateDiagram-v2\n  note left of A\n  never closed");
        assert_eq!(p.line, 2);
        assert!(p.hint.unwrap().contains("end note"));
        let p = problem("stateDiagram-v2\n  state x <<maybe>>");
        assert!(p.message.contains("not a kind of state"));
        let p = problem("stateDiagram-v2\n  state \"text\" A");
        assert!(p.hint.unwrap().contains("as A"));
        let p = problem("stateDiagram-v2\n  state c <<choice>> {\n  }");
        assert!(p.message.contains("plain state"));
        let p = problem("stateDiagram-v2\n  state A {\n    state A {\n    }\n  }");
        assert!(p.message.contains("inside itself"));
        let p = problem("stateDiagram-v2\n  direction UP");
        assert!(p.message.contains("not a direction"));
    }
}
