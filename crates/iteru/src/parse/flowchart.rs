//! Reads flowcharts: `flowchart TD` and `graph LR`.

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value};

use super::{
    Cursor, accessibility, class_list, closing_brace, excerpt, listed, loose_value, merge, yaml,
};
use crate::error::{Error, Problem, Result, suggest};
use crate::layout::grid;
use crate::limits::Limits;
use crate::model::{
    AgentNodeType, ArrowHead, Diagram, Direction, Edge, EdgeLine, Flowchart, IconForm,
    LabelPosition, LineCurve, Meta, Motion, Node, NodeShape, Style, Subgraph,
};

/// The frame of things that are in no subgraph.
const GLOBAL: usize = usize::MAX;

struct Frame {
    sub: usize,
    start: usize,
    mentioned: Vec<String>,
    /// The same names, to find one fast.
    seen: HashSet<String>,
}

pub(super) struct EdgeSpec {
    pub(super) line: EdgeLine,
    pub(super) start: ArrowHead,
    pub(super) end: ArrowHead,
    pub(super) length: u32,
    pub(super) label: Option<(String, bool)>,
}

/// What only an agent flow has.
#[derive(Default)]
pub(super) struct Agent {
    /// What is written in `@{ … }`, by name.
    pub(super) data: HashMap<String, Map<String, Value>>,
    pub(super) connectors: HashSet<String>,
    /// What is named between `global` and `end`: in no part of the flow.
    pub(super) globals: HashSet<String>,
}

pub(super) struct Parser<'a, 'c> {
    /// Set while an agent flow is read.
    pub(super) agent: Option<Agent>,
    /// The places nodes ask for, if the chart stands on a grid.
    places: Option<Map<String, Value>>,
    pub(super) c: &'c mut Cursor<'a>,
    limits: &'c Limits,
    pub(super) chart: Flowchart,
    pub(super) nodes: HashMap<String, usize>,
    subs: HashMap<String, usize>,
    edge_ids: HashMap<String, usize>,
    /// Names that stand for a subgraph and, until the end, for a node too.
    doubled: usize,
    stack: Vec<Frame>,
    assigned: HashSet<String>,
    auto_sub: usize,
    /// Subgraphs whose nodes all belong to subgraphs before them.
    robbed: Vec<String>,
    /// Styles and classes to apply once everything is known:
    /// (place in the text, target, class name or style).
    pending_class: Vec<(String, String)>,
    pending_style: Vec<(String, Style)>,
    pending_link: Vec<(usize, Option<usize>, Style)>,
    /// Clicks: (node, link, tooltip).
    pending_click: Vec<(String, Option<String>, Option<String>)>,
}

/// Takes the icon or the picture of a node from its properties.
fn figure(
    node: &mut Node,
    map: &Map<String, Value>,
) -> std::result::Result<(), (String, &'static str)> {
    let text = |key: &str| map.get(key).and_then(Value::as_str).map(str::trim);
    let length = |key: &str| match map.get(key) {
        None => Ok(None),
        Some(v) => v
            .as_f64()
            .or_else(|| crate::theme::parse_px(v.as_str()?))
            .filter(|v| (1.0..=4000.0).contains(v))
            .map(Some)
            .ok_or_else(|| {
                (
                    format!("{key} is a number from 1 to 4000"),
                    "write for example h: 60",
                )
            }),
    };
    if let Some(name) = text("icon").filter(|n| !n.is_empty()) {
        node.icon = Some(name.to_string());
        node.icon_size = length("h")?;
        if let Some(form) = text("form") {
            node.icon_form = IconForm::parse(form).ok_or_else(|| {
                (
                    format!("\"{}\" is no form of an icon", excerpt(form)),
                    "one of: square, rounded, circle",
                )
            })?;
        }
    }
    if let Some(name) = text("img").filter(|n| !n.is_empty()) {
        node.picture = Some(name.to_string());
        node.picture_width = length("w")?;
        node.picture_height = length("h")?;
        node.keep_ratio = text("constraint") == Some("on");
    }
    let shown = node.icon.is_some() || node.picture.is_some();
    if let Some(place) = text("pos").filter(|_| shown) {
        node.label_position = LabelPosition::parse(place).ok_or_else(|| {
            (
                format!("\"{}\" is no place for a label", excerpt(place)),
                "one of: t, b",
            )
        })?;
    }
    Ok(())
}

/// Reads what stands in `@{ }`: a flow on one line, or lines of YAML. Lines
/// that end with commas are read as a flow too.
fn properties(inner: &str, limits: &Limits) -> Result<serde_json::Map<String, Value>> {
    let lines: Vec<&str> = inner.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.is_empty() {
        return Ok(serde_json::Map::new());
    }
    let loose = || {
        // Lines inside may stand for commas.
        let parts: Vec<&str> = (lines.iter())
            .map(|l| l.trim().trim_end_matches(','))
            .collect();
        match loose_value(&format!("{{{}}}", parts.join(", "))) {
            Some(Value::Object(map)) => Some(map),
            _ => None,
        }
    };
    let strict = |text: &str| -> Result<serde_json::Map<String, Value>> {
        let data = yaml::read(&mut Cursor::new(text), limits)?;
        match serde_json::to_value(&data) {
            Ok(Value::Object(map)) => Ok(map),
            _ => Err(Error::input(Problem::at(1, 1, "they are not key: value"))),
        }
    };
    let flow = || strict(&format!("{{{inner}}}"));
    let commas = (lines.iter().rev().skip(1)).any(|l| l.trim_end().ends_with(','));
    if lines.len() > 1 && !commas {
        // What Mermaid writes on several lines is YAML as it stands.
        return match strict(inner) {
            Err(e @ Error::Limit(_)) => Err(e),
            Err(e) => loose().or_else(|| flow().ok()).ok_or(e),
            ok => ok,
        };
    }
    loose().map_or_else(flow, Ok)
}

/// Reads a text that may be quoted, and may be Markdown in backticks.
fn label_of(raw: &str) -> (String, bool) {
    // Only double quotes are marks; a text in single quotes keeps them.
    let t = raw.trim();
    let t = t
        .strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
        .unwrap_or(t);
    if t.len() >= 2 && t.starts_with('`') && t.ends_with('`') {
        (t[1..t.len() - 1].to_string(), true)
    } else {
        (t.to_string(), false)
    }
}

fn is_id_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl<'a, 'c> Parser<'a, 'c> {
    pub(super) fn new(c: &'c mut Cursor<'a>, limits: &'c Limits, chart: Flowchart) -> Self {
        Self {
            c,
            limits,
            chart,
            nodes: HashMap::new(),
            subs: HashMap::new(),
            edge_ids: HashMap::new(),
            doubled: 0,
            stack: Vec::new(),
            assigned: HashSet::new(),
            auto_sub: 0,
            robbed: Vec::new(),
            pending_class: Vec::new(),
            pending_style: Vec::new(),
            pending_link: Vec::new(),
            pending_click: Vec::new(),
            agent: None,
            places: None,
        }
    }

    /// Takes a node name: letters, digits and `_`, and `-` or `.` between them.
    pub(super) fn take_id(&mut self) -> &'a str {
        let rest = self.c.rest();
        let mut end = 0;
        let mut chars = rest.char_indices().peekable();
        while let Some((i, ch)) = chars.next() {
            if is_id_char(ch) {
                end = i + ch.len_utf8();
            } else if (ch == '-' || ch == '.') && end == i && i > 0 {
                match chars.peek() {
                    Some(&(_, next)) if is_id_char(next) => {}
                    _ => break,
                }
            } else {
                break;
            }
        }
        self.c.set_pos(self.c.pos() + end);
        &rest[..end]
    }

    fn mention(&mut self, id: &str) {
        if let Some(f) = self.stack.last_mut()
            && !f.seen.contains(id)
        {
            f.seen.insert(id.to_string());
            f.mentioned.push(id.to_string());
        }
    }

    /// Checks that there is room for one more node or subgraph.
    fn count(&self) -> Result<()> {
        Limits::check(
            "the number of nodes and subgraphs",
            (self.chart.nodes.len() + self.chart.subgraphs.len() + 1).saturating_sub(self.doubled),
            self.limits.max_nodes,
        )
    }

    pub(super) fn node_mut(&mut self, id: &str) -> Result<&mut Node> {
        let i = match self.nodes.get(id) {
            Some(&i) => i,
            None => {
                self.doubled += usize::from(self.subs.contains_key(id));
                self.count()?;
                self.chart.nodes.push(Node {
                    id: id.to_string(),
                    ..Node::default()
                });
                self.nodes
                    .insert(id.to_string(), self.chart.nodes.len() - 1);
                self.chart.nodes.len() - 1
            }
        };
        Ok(&mut self.chart.nodes[i])
    }

    /// Reads the text between brackets. `closes` are the endings that may
    /// follow; returns the text and which ending came.
    pub(super) fn bracket_text(
        &mut self,
        open_at: usize,
        open: &str,
        closes: &[&str],
    ) -> Result<(String, bool, usize)> {
        let unclosed = |p: &Self| {
            Error::input(
                p.c.problem_at(
                    open_at,
                    format!("the text that starts with {open} is not closed"),
                )
                .hint(format!("end it with {}", closes[0])),
            )
        };
        self.c.skip_space();
        if self.c.starts_with("\"") {
            self.c.bump();
            let rest = self.c.rest();
            let Some(end) = rest.find('"') else {
                return Err(Error::input(
                    self.c
                        .problem_at(self.c.pos() - 1, "the text in quotes is not closed")
                        .hint("end it with \""),
                ));
            };
            let (text, md) = label_of(&rest[..end]);
            self.c.set_pos(self.c.pos() + end + 1);
            self.c.skip_space();
            for (i, close) in closes.iter().enumerate() {
                if self.c.eat(close) {
                    return Ok((text, md, i));
                }
            }
            return Err(unclosed(self));
        }
        let rest = self.c.rest();
        // Brackets of the same kind may be nested in plain text.
        let pair = match (open, closes) {
            ("(", [")"]) => Some(('(', ')')),
            ("[", ["]"]) => Some(('[', ']')),
            ("{", ["}"]) => Some(('{', '}')),
            _ => None,
        };
        let mut depth = 0usize;
        for (i, ch) in rest.char_indices() {
            if ch == '\n' {
                break;
            }
            if let Some((o, cl)) = pair {
                if ch == o {
                    depth += 1;
                    continue;
                }
                if ch == cl && depth > 0 {
                    depth -= 1;
                    continue;
                }
            }
            for (k, close) in closes.iter().enumerate() {
                if rest[i..].starts_with(close) {
                    let (text, md) = label_of(rest[..i].trim());
                    self.c.set_pos(self.c.pos() + i + close.len());
                    return Ok((text, md, k));
                }
            }
        }
        Err(unclosed(self))
    }

    /// Reads `@{ shape: ..., label: ... }` after a node or edge name.
    fn attributes(&mut self) -> Result<serde_json::Map<String, Value>> {
        let open_at = self.c.pos();
        let rest = self.c.rest();
        let end = closing_brace(rest);
        let Some(end) = end else {
            return Err(Error::input(
                self.c
                    .problem_at(open_at, "the properties that start with @{ are not closed")
                    .hint("end them with }, and put a text with a brace in quotes"),
            ));
        };
        let map = match properties(&rest[1..end], self.limits) {
            Ok(map) => map,
            Err(e @ Error::Limit(_)) => return Err(e),
            Err(e) => {
                let why = match &e {
                    Error::Input(p) => p.first().map(|p| p.message.clone()),
                    _ => None,
                };
                return Err(Error::input(
                    self.c
                        .problem_at(
                            open_at,
                            match why {
                                Some(why) => format!("cannot read these properties: {why}"),
                                None => "cannot read these properties".to_string(),
                            },
                        )
                        .hint("write them like @{ shape: diamond, label: \"Text\" }"),
                ));
            }
        };
        self.c.set_pos(open_at + end + 1);
        Ok(map)
    }

    /// Reads one node with its text, shape and classes.
    pub(super) fn node(&mut self) -> Result<String> {
        let at = self.c.pos();
        let id = self.take_id().to_string();
        if id.is_empty() {
            let found = excerpt(self.c.rest());
            return Err(Error::input(
                self.c.problem(if found.is_empty() {
                    "a node name is missing here".to_string()
                } else {
                    format!("expected a node name, found \"{found}\"")
                })
                .hint("node names are made of letters, digits and _; put other text in brackets: A[\"Some text\"]"),
            ));
        }
        self.node_mut(&id)?;
        self.mention(&id);
        if self.c.starts_with("@{") {
            self.properties(&id, at)?;
        } else {
            self.brackets(&id)?;
            if self.c.starts_with("@{") {
                self.properties(&id, at)?;
            }
        }
        while self.c.eat(":::") {
            let class = self.c.take_while(|c| is_id_char(c) || c == '-').to_string();
            if class.is_empty() {
                return self.c.fail("a class name is missing after :::", None);
            }
            let node = self.node_mut(&id)?;
            if !node.classes.contains(&class) && node.classes.len() < 32 {
                node.classes.push(class);
            }
        }
        Ok(id)
    }

    /// Keeps the place on the grid that is among the properties of a node.
    fn place(&mut self, id: &str, map: &Map<String, Value>, at: usize) -> Result<()> {
        let Some(places) = &mut self.places else {
            return Ok(());
        };
        let own: Map<String, Value> = ["row", "column", "horizontalAlign", "verticalAlign"]
            .into_iter()
            .filter_map(|k| Some((k.to_string(), map.get(k)?.clone())))
            .collect();
        if own.is_empty() {
            return Ok(());
        }
        let own = Value::Object(own);
        let mut wrong = None;
        grid::cell(&own, "", &mut |p| {
            wrong.get_or_insert(p);
        });
        if let Some(p) = wrong {
            return Err(Error::input(
                self.c.problem_at(at, p.message).hint_opt(p.hint),
            ));
        }
        let mut given = Map::from_iter([(id.to_string(), own)]);
        merge(places, std::mem::take(&mut given));
        Ok(())
    }

    /// Reads `@{ … }` behind the name of a node.
    fn properties(&mut self, id: &str, at: usize) -> Result<()> {
        self.c.bump();
        let map = self.attributes()?;
        let mut shape = None;
        if let Some(v) = map.get("shape")
            && !(self.agent.is_some() && v.as_str().and_then(AgentNodeType::parse).is_some())
        {
            let name = v.as_str().unwrap_or_default();
            match NodeShape::parse(name) {
                Some(s) => shape = Some(s),
                None => {
                    return Err(Error::input(
                        self.c
                            .problem_at(
                                at,
                                format!("\"{}\" is not a shape this build draws", excerpt(name)),
                            )
                            .hint_opt(suggest(name, NodeShape::NAMES.iter().copied())),
                    ));
                }
            }
        }
        self.place(id, &map, at)?;
        let node = self.node_mut(id)?;
        if let Some(s) = shape {
            node.shape = s;
        }
        if self.agent.is_none() {
            let read = figure(self.node_mut(id)?, &map);
            if let Err((message, hint)) = read {
                return Err(Error::input(self.c.problem_at(at, message).hint(hint)));
            }
        }
        let node = self.node_mut(id)?;
        if let Some(l) = map.get("label") {
            let text = match l {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            let (text, md) = label_of(&text);
            node.label = Some(text);
            node.markdown = md;
        }
        if let Some(agent) = &mut self.agent {
            agent.data.entry(id.to_string()).or_default().extend(map);
        }
        Ok(())
    }

    /// Reads the text of a node in the brackets that give its shape.
    fn brackets(&mut self, id: &str) -> Result<()> {
        const SHAPES: &[(&str, &[&str], &[NodeShape])] = &[
            ("(((", &[")))"], &[NodeShape::DoubleCircle]),
            ("((", &["))"], &[NodeShape::Circle]),
            ("([", &["])"], &[NodeShape::Stadium]),
            ("[[", &["]]"], &[NodeShape::Subroutine]),
            ("[(", &[")]"], &[NodeShape::Cylinder]),
            (
                "[/",
                &["/]", "\\]"],
                &[NodeShape::LeanRight, NodeShape::Trapezoid],
            ),
            (
                "[\\",
                &["\\]", "/]"],
                &[NodeShape::LeanLeft, NodeShape::InvTrapezoid],
            ),
            ("(", &[")"], &[NodeShape::Rounded]),
            ("[", &["]"], &[NodeShape::Rect]),
            ("{{", &["}}"], &[NodeShape::Hexagon]),
            ("{", &["}"], &[NodeShape::Diamond]),
            (">", &["]"], &[NodeShape::Odd]),
        ];
        // An ellipse: (-text-). A text may start with a minus as well.
        if self.c.starts_with("(-") {
            let at = self.c.pos();
            self.c.eat("(-");
            let quoted = self.c.rest().trim_start().starts_with('"');
            if let Ok((text, md, _)) = self.bracket_text(at, "(-", &["-)"])
                && (!text.contains(['(', ')']) || quoted)
            {
                self.shaped(id, text, md, NodeShape::Ellipse)?;
                return Ok(());
            }
            self.c.set_pos(at);
        }
        for (open, closes, shapes) in SHAPES {
            if self.c.starts_with(open) {
                let open_at = self.c.pos();
                self.c.eat(open);
                let (text, md, which) = self.bracket_text(open_at, open, closes)?;
                self.shaped(id, text, md, shapes[which])?;
                break;
            }
        }
        Ok(())
    }

    /// Gives a node its text and shape.
    fn shaped(&mut self, id: &str, text: String, md: bool, shape: NodeShape) -> Result<()> {
        Limits::check(
            "the length of a label in characters",
            text.chars().count(),
            self.limits.max_label_chars,
        )?;
        let node = self.node_mut(id)?;
        node.label = Some(text);
        node.markdown = md;
        node.shape = shape;
        Ok(())
    }

    /// Reads nodes joined with `&`.
    fn node_group(&mut self) -> Result<Vec<String>> {
        let mut ids = vec![self.node()?];
        loop {
            let save = self.c.pos();
            self.c.skip_space();
            if self.c.eat("&") {
                self.c.skip_space();
                ids.push(self.node()?);
            } else {
                self.c.set_pos(save);
                return Ok(ids);
            }
        }
    }

    /// Finds where the text of an edge ends and its closing part begins.
    /// `ch` is the character the line is made of. Returns the offset of the
    /// closing part, its length, the end mark and the edge length.
    fn closing(rest: &str, ch: char) -> Option<(usize, usize, ArrowHead, u32)> {
        let line_end = rest.find('\n').unwrap_or(rest.len());
        let line = &rest[..line_end];
        let bytes = line.as_bytes();
        let mut quote = false;
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            if b == b'"' {
                quote = !quote;
            } else if !quote {
                if ch == '.' {
                    // .- or ..-> and so on
                    if b == b'.' {
                        let mut j = i;
                        while j < bytes.len() && bytes[j] == b'.' {
                            j += 1;
                        }
                        if j < bytes.len() && bytes[j] == b'-' {
                            let dots = (j - i) as u32;
                            let (head, len) = match bytes.get(j + 1) {
                                Some(b'>') => (ArrowHead::Arrow, j + 2 - i),
                                Some(b'o') => (ArrowHead::Circle, j + 2 - i),
                                Some(b'x') => (ArrowHead::Cross, j + 2 - i),
                                _ => (ArrowHead::None, j + 1 - i),
                            };
                            return Some((i, len, head, dots));
                        }
                        i = j;
                        continue;
                    }
                } else if b == ch as u8 && bytes.get(i + 1) == Some(&(ch as u8)) {
                    let mut j = i;
                    while j < bytes.len() && bytes[j] == ch as u8 {
                        j += 1;
                    }
                    let n = (j - i) as u32;
                    match bytes.get(j) {
                        Some(b'>') => return Some((i, j + 1 - i, ArrowHead::Arrow, n - 1)),
                        Some(b'o') => return Some((i, j + 1 - i, ArrowHead::Circle, n - 1)),
                        Some(b'x') => return Some((i, j + 1 - i, ArrowHead::Cross, n - 1)),
                        _ if n >= 3 => return Some((i, j - i, ArrowHead::None, n - 2)),
                        _ => {
                            i = j;
                            continue;
                        }
                    }
                }
            }
            i += 1;
        }
        None
    }

    /// Reads an edge if one starts here.
    pub(super) fn edge(&mut self) -> Result<Option<EdgeSpec>> {
        let save = self.c.pos();
        let rest = self.c.rest();
        let mut start = ArrowHead::None;
        let body_starts =
            |s: &str| s.starts_with("--") || s.starts_with("==") || s.starts_with("-.");
        if rest.starts_with('<') && body_starts(&rest[1..]) {
            start = ArrowHead::Arrow;
            self.c.bump();
        } else if (rest.starts_with('o') || rest.starts_with('x')) && body_starts(&rest[1..]) {
            start = if rest.starts_with('o') {
                ArrowHead::Circle
            } else {
                ArrowHead::Cross
            };
            self.c.bump();
        }
        let rest = self.c.rest();
        let count = |s: &str, ch: char| s.chars().take_while(|c| *c == ch).count();
        let mark = |c: Option<char>| match c {
            Some('>') => Some(ArrowHead::Arrow),
            Some('o') => Some(ArrowHead::Circle),
            Some('x') => Some(ArrowHead::Cross),
            _ => None,
        };
        let mut spec = EdgeSpec {
            line: EdgeLine::Solid,
            start,
            end: ArrowHead::None,
            length: 1,
            label: None,
        };
        // The text form: an opening part, the text, a closing part.
        let mut text_form: Option<(usize, char)> = None;
        if rest.starts_with("~~~") {
            let n = count(rest, '~');
            spec.line = EdgeLine::Invisible;
            spec.length = (n - 2) as u32;
            self.c.set_pos(self.c.pos() + n);
        } else if rest.starts_with("-.") {
            spec.line = EdgeLine::Dotted;
            let dots = count(&rest[1..], '.');
            let after = &rest[1 + dots..];
            if let Some(tail) = after.strip_prefix('-') {
                spec.length = dots as u32;
                let mut used = 2 + dots;
                if let Some(m) = mark(tail.chars().next()) {
                    spec.end = m;
                    used += 1;
                }
                self.c.set_pos(self.c.pos() + used);
            } else {
                text_form = Some((1 + dots, '.'));
            }
        } else if rest.starts_with("--") || rest.starts_with("==") {
            let ch = if rest.starts_with('-') { '-' } else { '=' };
            spec.line = if ch == '-' {
                EdgeLine::Solid
            } else {
                EdgeLine::Thick
            };
            let n = count(rest, ch);
            if let Some(m) = mark(rest[n..].chars().next()) {
                spec.end = m;
                spec.length = (n - 1) as u32;
                self.c.set_pos(self.c.pos() + n + 1);
            } else if n >= 3 {
                spec.length = (n - 2) as u32;
                self.c.set_pos(self.c.pos() + n);
            } else {
                text_form = Some((2, ch));
            }
        } else {
            self.c.set_pos(save);
            return Ok(None);
        }
        if let Some((open_len, ch)) = text_form {
            let body = &rest[open_len..];
            let Some((at, len, head, length)) = Self::closing(body, ch) else {
                let example = match ch {
                    '.' => "A -. text .-> B",
                    '=' => "A == text ==> B",
                    _ => "A -- text --> B",
                };
                return Err(Error::input(
                    self.c
                        .problem("this edge has a text but no end")
                        .hint(format!("an edge with text looks like {example}")),
                ));
            };
            spec.label = Some(label_of(body[..at].trim()));
            spec.end = head;
            spec.length = length;
            self.c.set_pos(self.c.pos() + open_len + at + len);
        }
        // A text between bars after the edge.
        let before_bar = self.c.pos();
        self.c.skip_space();
        if self.c.eat("|") {
            let rest = self.c.rest();
            let line_end = rest.find('\n').unwrap_or(rest.len());
            let mut quote = false;
            let mut end = None;
            for (i, ch) in rest[..line_end].char_indices() {
                if ch == '"' {
                    quote = !quote;
                } else if ch == '|' && !quote {
                    end = Some(i);
                    break;
                }
            }
            let Some(end) = end else {
                return Err(Error::input(
                    self.c
                        .problem_at(
                            self.c.pos() - 1,
                            "the edge text that starts with | is not closed",
                        )
                        .hint("end it with |"),
                ));
            };
            spec.label = Some(label_of(rest[..end].trim()));
            self.c.set_pos(self.c.pos() + end + 1);
        } else {
            self.c.set_pos(before_bar);
        }
        if let Some((text, _)) = &spec.label {
            Limits::check(
                "the length of a label in characters",
                text.chars().count(),
                self.limits.max_label_chars,
            )?;
            if text.is_empty() {
                spec.label = None;
            }
        }
        spec.length = spec.length.clamp(1, 64);
        Ok(Some(spec))
    }

    /// Reads `A --> B & C -- text --> D`.
    fn chain(&mut self) -> Result<()> {
        let mut left = self.node_group()?;
        loop {
            self.c.skip_space();
            // An edge may have a name in front: A e1@--> B
            let save = self.c.pos();
            let name = self.take_id().to_string();
            let edge_id =
                if !name.is_empty() && self.c.starts_with("@") && !self.c.starts_with("@{") {
                    self.c.bump();
                    Some(name)
                } else {
                    self.c.set_pos(save);
                    None
                };
            let Some(spec) = self.edge()? else {
                if edge_id.is_some() {
                    return self.c.fail(
                        "an edge is missing after this edge name",
                        Some("write it like A e1@--> B"),
                    );
                }
                break;
            };
            self.c.skip_space();
            if self.c.at_line_end() || self.c.starts_with(";") {
                return self.c.fail(
                    "this edge leads nowhere",
                    Some("name the node it ends at, as in A --> B"),
                );
            }
            let right = self.node_group()?;
            for from in &left {
                for to in &right {
                    Limits::check(
                        "the number of edges",
                        self.chart.edges.len() + 1,
                        self.limits.max_edges,
                    )?;
                    let mut e = Edge::new(from.clone(), to.clone());
                    e.line = spec.line;
                    e.arrow_start = spec.start;
                    e.arrow_end = spec.end;
                    e.length = spec.length;
                    if let Some((text, md)) = &spec.label {
                        e.label = Some(text.clone());
                        e.markdown = *md;
                    }
                    if let Some(id) = &edge_id {
                        e.id = Some(id.clone());
                        self.edge_ids.insert(id.clone(), self.chart.edges.len());
                    }
                    self.chart.edges.push(e);
                }
            }
            left = right;
        }
        self.end_of_statement()
    }

    pub(super) fn end_of_statement(&mut self) -> Result<()> {
        self.c.skip_space();
        if self.c.at_line_end() || self.c.starts_with(";") {
            return Ok(());
        }
        let found = excerpt(self.c.rest());
        Err(Error::input(
            self.c
                .problem(format!("cannot read \"{found}\" here"))
                .hint("an edge looks like A --> B; text with spaces or signs goes in brackets and quotes: A[\"Some text\"]"),
        ))
    }

    /// Takes the rest of the line for statements whose own text holds `;`.
    fn rest_of_line(&mut self) -> &'a str {
        // The statement ends at the line end or at a semicolon that is not
        // inside double quotes.
        let rest = self.c.rest();
        let mut quoted = false;
        let mut end = rest.len();
        for (i, b) in rest.bytes().enumerate() {
            match b {
                b'"' => quoted = !quoted,
                b'\n' => {
                    end = i;
                    break;
                }
                b';' if !quoted => {
                    end = i;
                    break;
                }
                _ => {}
            }
        }
        self.c.set_pos(self.c.pos() + end);
        rest[..end].trim()
    }

    /// Reads `@{ … }` behind the name of a subgraph.
    fn frame_properties(
        &mut self,
        id: &str,
        at: usize,
        title: &mut Option<(String, bool)>,
    ) -> Result<()> {
        self.c.bump();
        let map = self.attributes()?;
        if let Some(Value::String(text)) = map.get("label") {
            *title = Some(label_of(text));
        }
        self.place(id, &map, at)
    }

    fn subgraph(&mut self, start: usize) -> Result<()> {
        Limits::check(
            "the nesting of subgraphs",
            self.stack.len() + 1,
            self.limits.max_depth,
        )?;
        self.c.skip_space();
        let mut sub = Subgraph::default();
        let mut title: Option<(String, bool)> = None;
        if self.c.starts_with("\"") {
            let line = self.rest_of_line();
            title = Some(label_of(line));
        } else {
            let id = self.take_id().to_string();
            self.c.skip_space();
            if self.c.starts_with("[") {
                let open_at = self.c.pos();
                self.c.bump();
                let (text, md, _) = self.bracket_text(open_at, "[", &["]"])?;
                title = Some((text, md));
                sub.id = id;
                self.c.skip_space();
                if self.c.starts_with("@{") {
                    self.frame_properties(&sub.id, start, &mut title)?;
                }
                self.end_of_statement()?;
            } else if !id.is_empty() && self.c.starts_with("@{") {
                sub.id = id;
                self.frame_properties(&sub.id, start, &mut title)?;
                self.end_of_statement()?;
            } else if self.c.at_line_end() || self.c.starts_with(";") {
                sub.id = id;
            } else {
                // Several words: they are the title.
                let more = self.rest_of_line();
                let whole = format!("{id} {more}").trim().to_string();
                title = Some(label_of(&whole));
            }
        }
        if sub.id.is_empty() {
            self.auto_sub += 1;
            sub.id = format!("subGraph{}", self.auto_sub);
            while self.subs.contains_key(&sub.id) || self.nodes.contains_key(&sub.id) {
                self.auto_sub += 1;
                sub.id = format!("subGraph{}", self.auto_sub);
            }
        }
        if let Some((text, md)) = title {
            Limits::check(
                "the length of a label in characters",
                text.chars().count(),
                self.limits.max_label_chars,
            )?;
            sub.label = Some(text);
            sub.markdown = md;
        }
        if self.subs.contains_key(&sub.id) {
            return Err(Error::input(self.c.problem_at(
                start,
                format!("there are two subgraphs named \"{}\"", excerpt(&sub.id)),
            )));
        }
        self.doubled += usize::from(self.nodes.contains_key(&sub.id));
        self.count()?;
        self.subs.insert(sub.id.clone(), self.chart.subgraphs.len());
        self.chart.subgraphs.push(sub);
        self.stack.push(Frame {
            sub: self.chart.subgraphs.len() - 1,
            start,
            mentioned: Vec::new(),
            seen: HashSet::new(),
        });
        Ok(())
    }

    fn end_subgraph(&mut self) -> Result<()> {
        let Some(frame) = self.stack.pop() else {
            return self.c.fail(
                "this \"end\" closes nothing",
                Some("\"end\" closes a subgraph; a node cannot be called end"),
            );
        };
        if frame.sub == GLOBAL {
            if let Some(agent) = &mut self.agent {
                agent.globals.extend(frame.mentioned);
            }
            return Ok(());
        }
        let own = self.chart.subgraphs[frame.sub].id.clone();
        let mut members = Vec::new();
        let named = !frame.mentioned.is_empty();
        for m in frame.mentioned {
            if m != own && self.assigned.insert(m.clone()) {
                members.push(m);
            }
        }
        if named && members.is_empty() {
            self.robbed.push(own.clone());
        }
        self.chart.subgraphs[frame.sub].members = members;
        self.mention(&own);
        Ok(())
    }

    fn click(&mut self) -> Result<()> {
        self.c.skip_space();
        let id = self.take_id().to_string();
        if id.is_empty() {
            return self.c.fail("a node name is missing after click", None);
        }
        let line = self.rest_of_line();
        // Quoted texts in order: with href the first is the link and the
        // second the tooltip; with a callback the first is the tooltip.
        let mut quoted: Vec<&str> = Vec::new();
        let mut rest = line;
        while let Some(a) = rest.find('"') {
            let Some(b) = rest[a + 1..].find('"') else {
                break;
            };
            quoted.push(&rest[a + 1..a + 1 + b]);
            rest = &rest[a + b + 2..];
        }
        let head = line.split('"').next().unwrap_or("").trim();
        let is_link = head == "href" || (head.is_empty() && !quoted.is_empty());
        // A callback names a script function. Iteru runs nothing; only the
        // tooltip is kept. The node may be defined further down, so this is
        // applied at the end, and a click on a name that is no node does
        // nothing.
        let text = |i: usize| quoted.get(i).map(|s| (*s).to_string());
        let (link, tooltip) = if is_link {
            (text(0), text(1))
        } else {
            (None, text(0))
        };
        self.pending_click.push((id, link, tooltip));
        Ok(())
    }

    pub(super) fn statement(&mut self, meta: &mut Meta) -> Result<()> {
        if accessibility(self.c, meta)? {
            return Ok(());
        }
        let start = self.c.pos();
        if self.agent.is_none()
            && let Some(block) = super::embed::read(self.c, self.limits)?
        {
            let node = self.node_mut(&block.id)?;
            node.label = block.title;
            node.diagram = Some(block.diagram);
            self.mention(&block.id);
            return self.end_of_statement();
        }
        // A word is a keyword only if what follows is not an edge: a node
        // may be called "style".
        let keyword = |p: &mut Self, word: &str| -> bool {
            if !p.c.eat_word(word) {
                return false;
            }
            let after = p.c.pos();
            p.c.skip_space();
            let rest = p.c.rest();
            let edge_follows = [
                "--", "==", "-.", "~~~", "<--", "<==", "<-.", "o--", "x--", "&",
            ]
            .iter()
            .any(|s| rest.starts_with(s));
            let shape_follows =
                p.c.pos() == after && rest.starts_with(['[', '(', '{', '>', '@', ':']);
            if edge_follows || shape_follows {
                p.c.set_pos(start);
                return false;
            }
            true
        };
        if keyword(self, "subgraph") {
            return self.subgraph(start);
        }
        if self.agent.is_some() {
            if keyword(self, "flow") {
                return self.subgraph(start);
            }
            if keyword(self, "global") {
                Limits::check(
                    "the nesting of subgraphs",
                    self.stack.len() + 1,
                    self.limits.max_depth,
                )?;
                self.stack.push(Frame {
                    sub: GLOBAL,
                    start,
                    mentioned: Vec::new(),
                    seen: HashSet::new(),
                });
                return self.end_of_statement();
            }
            if keyword(self, "connector") {
                let id = self.node()?;
                if let Some(agent) = &mut self.agent {
                    agent.connectors.insert(id);
                }
                return self.end_of_statement();
            }
        }
        if keyword(self, "end") {
            self.end_subgraph()?;
            return self.end_of_statement();
        }
        if keyword(self, "direction") {
            let word = self.c.take_while(|c| c.is_ascii_alphabetic());
            let Some(dir) = Direction::parse(word) else {
                return self.c.fail(
                    format!("\"{}\" is not a direction", excerpt(word)),
                    Some("one of TB, TD, BT, LR, RL"),
                );
            };
            match self.stack.last() {
                Some(f) if f.sub != GLOBAL => {
                    self.chart.subgraphs[f.sub].direction = Some(dir);
                }
                _ => self.chart.direction = dir,
            }
            return self.end_of_statement();
        }
        if keyword(self, "classDef") {
            let (names, css) = listed(self.rest_of_line());
            if names.is_empty() {
                return self.c.fail(
                    "a class name is missing after classDef",
                    Some("write it like classDef important fill:#f96"),
                );
            }
            let style = Style::from_css(css);
            for name in names.into_iter().take(64) {
                Limits::check(
                    "the number of classes",
                    self.chart.classes.len() + 1,
                    self.limits.max_nodes,
                )?;
                self.chart
                    .classes
                    .entry(name.to_string())
                    .or_default()
                    .apply(&style);
            }
            return Ok(());
        }
        if keyword(self, "class") {
            let line = self.rest_of_line();
            let (targets, rest) = listed(line);
            let Some(class) = rest
                .split_whitespace()
                .next()
                .filter(|_| !targets.is_empty())
            else {
                return self.c.fail(
                    "a class statement names nodes and a class",
                    Some("write it like class A,B important"),
                );
            };
            class_list(class)?;
            for t in targets.into_iter().take(self.limits.max_nodes) {
                self.pending_class.push((t.to_string(), class.to_string()));
            }
            return Ok(());
        }
        if keyword(self, "style") {
            let (targets, css) = listed(self.rest_of_line());
            let style = Style::from_css(css);
            for t in targets.into_iter().take(self.limits.max_nodes) {
                self.pending_style.push((t.to_string(), style.clone()));
            }
            return Ok(());
        }
        if keyword(self, "linkStyle") {
            let (targets, mut css) = listed(self.rest_of_line());
            // An old way to set the curve of single edges; the style follows.
            if let Some(rest) = css.strip_prefix("interpolate") {
                css = rest.trim_start().split_once(' ').map_or("", |(_, r)| r);
            }
            let style = Style::from_css(css);
            for t in targets.into_iter().take(self.limits.max_edges) {
                if t == "default" {
                    self.pending_link.push((start, None, style.clone()));
                } else if let Ok(i) = t.parse::<usize>() {
                    self.pending_link.push((start, Some(i), style.clone()));
                } else {
                    return Err(Error::input(
                        self.c
                            .problem_at(start, format!("\"{}\" is not the number of an edge", excerpt(t)))
                            .hint("edges are numbered from 0 in the order they are written; \"default\" means all"),
                    ));
                }
            }
            return Ok(());
        }
        if keyword(self, "click") {
            return self.click();
        }
        // name@{ ... } on its own sets properties of a node or a named edge.
        let save = self.c.pos();
        let name = self.take_id().to_string();
        if !name.is_empty() && self.c.starts_with("@{") && self.edge_ids.contains_key(&name) {
            self.c.bump();
            let map = self.attributes()?;
            let motion = match motion(&map) {
                Ok(m) => m,
                Err((m, hint)) => return Err(Error::input(self.c.problem_at(save, m).hint(hint))),
            };
            let curve = match map.get("curve").and_then(Value::as_str) {
                None => None,
                Some(name) => match LineCurve::parse(name) {
                    Some(c) => Some(c),
                    None => {
                        let problem = self
                            .c
                            .problem_at(save, format!("\"{}\" is not a curve", excerpt(name)))
                            .hint(format!("one of: {}", LineCurve::NAMES.join(", ")));
                        return Err(Error::input(problem));
                    }
                },
            };
            let i = self.edge_ids.get(&name).copied();
            if let Some(e) = i.and_then(|i| self.chart.edges.get_mut(i)) {
                if let Some(m) = motion {
                    e.animation = m;
                }
                e.curve = curve.or(e.curve);
            }
            return self.end_of_statement();
        }
        self.c.set_pos(save);
        self.chain()
    }

    pub(super) fn finish(mut self) -> Result<Flowchart> {
        if let Some(f) = self.stack.last() {
            return Err(Error::input(
                self.c
                    .problem_at(f.start, "this subgraph is not closed")
                    .hint("close it with a line that says end"),
            ));
        }
        for (target, class) in std::mem::take(&mut self.pending_class) {
            if let Some(&i) = self.subs.get(&target) {
                let s = &mut self.chart.subgraphs[i];
                if !s.classes.contains(&class) && s.classes.len() < 32 {
                    s.classes.push(class);
                }
            } else if let Some(&i) = self.nodes.get(&target) {
                let n = &mut self.chart.nodes[i];
                if !n.classes.contains(&class) && n.classes.len() < 32 {
                    n.classes.push(class);
                }
            }
        }
        for (target, style) in std::mem::take(&mut self.pending_style) {
            if let Some(&i) = self.subs.get(&target) {
                self.chart.subgraphs[i].style.apply(&style);
            } else if let Some(&i) = self.nodes.get(&target) {
                self.chart.nodes[i].style.apply(&style);
            }
        }
        for (target, link, tooltip) in std::mem::take(&mut self.pending_click) {
            if let Some(&i) = self.nodes.get(&target) {
                let n = &mut self.chart.nodes[i];
                if link.is_some() {
                    n.link = link;
                }
                if tooltip.is_some() {
                    n.tooltip = tooltip;
                }
            } else if let Some(&i) = self.subs.get(&target) {
                let s = &mut self.chart.subgraphs[i];
                if link.is_some() {
                    s.link = link;
                }
                if tooltip.is_some() {
                    s.tooltip = tooltip;
                }
            }
        }
        for (at, index, style) in std::mem::take(&mut self.pending_link) {
            match index {
                None => self.chart.edge_style.apply(&style),
                Some(i) => match self.chart.edges.get_mut(i) {
                    Some(e) => e.style.apply(&style),
                    None => {
                        return Err(Error::input(
                            self.c
                                .problem_at(at, format!("there is no edge number {i}"))
                                .hint(format!(
                                    "this chart has {} edges, numbered from 0",
                                    self.chart.edges.len()
                                )),
                        ));
                    }
                },
            }
        }
        // A name used in an edge before or after it was given to a subgraph
        // means the subgraph, not a node of its own.
        let subs = &self.subs;
        self.chart.nodes.retain(|n| !subs.contains_key(&n.id));
        Ok(self.chart)
    }
}

/// What the properties of an edge say about its motion: nothing, that there
/// is none, or how fast it is.
#[allow(clippy::type_complexity)]
pub(super) fn motion(
    map: &serde_json::Map<String, Value>,
) -> std::result::Result<Option<Option<Motion>>, (String, &'static str)> {
    const HINT: &str = "write it like e1@{ animate: true } or e1@{ animation: slow }";
    let on = match map.get("animate") {
        None => None,
        Some(Value::Bool(b)) => Some(*b),
        Some(Value::String(s)) if s == "true" || s == "false" => Some(s == "true"),
        Some(_) => return Err(("\"animate\" is true or false".into(), HINT)),
    };
    let speed = match map.get("animation") {
        None => None,
        Some(v) => match v.as_str().and_then(Motion::parse) {
            Some(m) => Some(m),
            None => return Err(("\"animation\" is slow or fast".into(), HINT)),
        },
    };
    Ok(match (on, speed) {
        (Some(false), _) => Some(None),
        (_, Some(m)) => Some(Some(m)),
        (Some(true), None) => Some(Some(Motion::Fast)),
        (None, None) => None,
    })
}

pub(super) fn parse(c: &mut Cursor<'_>, meta: &mut Meta, limits: &Limits) -> Result<Diagram> {
    let _ = c.eat_word("flowchart-elk") || c.eat_word("flowchart") || c.eat_word("graph");
    Ok(Diagram::Flowchart(body(c, meta, limits, None)?.finish()?))
}

/// Reads a swimlane diagram: a flowchart whose outermost subgraphs are lanes.
pub(super) fn parse_lanes(c: &mut Cursor<'_>, meta: &mut Meta, limits: &Limits) -> Result<Diagram> {
    let _ = c.eat_word("swimlane-beta") || c.eat_word("swimlane");
    let mut p = body(c, meta, limits, None)?;
    let robbed = std::mem::take(&mut p.robbed);
    let mut chart = p.finish()?;
    // A lane that lost all its nodes to lanes before it goes away, unless an
    // edge ends at it.
    let used: HashSet<&str> = chart
        .edges
        .iter()
        .flat_map(|e| [e.from.as_str(), e.to.as_str()])
        .chain(
            chart
                .subgraphs
                .iter()
                .flat_map(|s| s.members.iter().map(String::as_str)),
        )
        .collect();
    let gone: HashSet<String> = robbed
        .into_iter()
        .filter(|id| !used.contains(id.as_str()))
        .collect();
    chart.subgraphs.retain(|s| !gone.contains(&s.id));
    Ok(Diagram::Swimlane(chart))
}

/// Reads the direction behind the first word and all statements.
pub(super) fn body<'a, 'c>(
    c: &'c mut Cursor<'a>,
    meta: &mut Meta,
    limits: &'c Limits,
    agent: Option<Agent>,
) -> Result<Parser<'a, 'c>> {
    c.skip_space();
    let mut chart = Flowchart::default();
    if !(c.at_line_end() || c.starts_with(";")) {
        let word = c.take_while(|ch| ch.is_ascii_alphabetic() || matches!(ch, '<' | '>' | '^'));
        chart.direction = match word {
            ">" => Direction::Lr,
            "<" => Direction::Rl,
            "^" => Direction::Bt,
            "v" => Direction::Tb,
            w => match Direction::parse(w) {
                Some(d) => d,
                None => {
                    return c.fail(
                        format!("\"{}\" is not a direction", excerpt(w)),
                        Some("after the kind comes one of TB, TD, BT, LR, RL, or a new line"),
                    );
                }
            },
        };
        // Nodes and edges may follow on the same line.
        c.skip_space();
    }
    let mut p = Parser::new(c, limits, chart);
    p.agent = agent;
    if meta.config.get("layout").and_then(Value::as_str) == Some("grid") {
        p.places = Some(Map::new());
    }
    loop {
        // Statements end at line ends and semicolons.
        loop {
            p.c.skip_blank();
            if !p.c.eat(";") {
                break;
            }
        }
        if p.c.at_end() {
            break;
        }
        p.statement(meta)?;
    }
    if let Some(mut places) = p.places.take().filter(|m| !m.is_empty()) {
        // A list is for names that are there more than once, which no node
        // of a flowchart is: its first place is meant.
        let given = (meta.config.get("grid"))
            .and_then(|g| g.get("placements"))
            .and_then(Value::as_object);
        for (id, own) in &mut places {
            if let Some(Value::Array(list)) = given.and_then(|g| g.get(id))
                && let Some(Value::Object(first)) = list.first()
                && let Value::Object(map) = own
            {
                let mut whole = first.clone();
                merge(&mut whole, std::mem::take(map));
                *map = whole;
            }
        }
        let grid = Map::from_iter([("placements".to_string(), Value::Object(places))]);
        merge(
            &mut meta.config,
            Map::from_iter([("grid".to_string(), Value::Object(grid))]),
        );
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Document;

    fn chart(src: &str) -> Flowchart {
        match crate::parse::parse(src, &Limits::default()) {
            Ok(Document {
                diagram: Diagram::Flowchart(f),
                ..
            }) => f,
            other => panic!("{other:?}"),
        }
    }

    fn problem(src: &str) -> crate::error::Problem {
        crate::parse::parse(src, &Limits::default())
            .unwrap_err()
            .problems()[0]
            .clone()
    }

    #[test]
    fn nodes_shapes_and_texts() {
        let f = chart(
            "flowchart LR\n A[Hard edge] --> B(Round)\n B --> C{Decision}\n C -->|One| D((Circle))\n C -- Two --> E([Stadium])\n \
             F[[Sub]] ; G[(DB)] ; H>Flag] ; I{{Hex}} ; J[/In/] ; K[\\Out\\] ; L[/Trap\\] ; M[\\Inv/] ; N(((Dbl)))\n \
             O[\"Text with (brackets) and #quot;codes#quot;\"]\n P[\"`**bold** md`\"]\n Q@{ shape: diamond, label: \"Attr\" }\n R[a (nested) [text]]",
        );
        assert_eq!(f.direction, Direction::Lr);
        let shape = |id: &str| f.nodes.iter().find(|n| n.id == id).unwrap().shape;
        let label = |id: &str| {
            f.nodes
                .iter()
                .find(|n| n.id == id)
                .unwrap()
                .label
                .clone()
                .unwrap()
        };
        assert_eq!(shape("A"), NodeShape::Rect);
        assert_eq!(shape("B"), NodeShape::Rounded);
        assert_eq!(shape("C"), NodeShape::Diamond);
        assert_eq!(shape("D"), NodeShape::Circle);
        assert_eq!(shape("E"), NodeShape::Stadium);
        assert_eq!(shape("F"), NodeShape::Subroutine);
        assert_eq!(shape("G"), NodeShape::Cylinder);
        assert_eq!(shape("H"), NodeShape::Odd);
        assert_eq!(shape("I"), NodeShape::Hexagon);
        assert_eq!(shape("J"), NodeShape::LeanRight);
        assert_eq!(shape("K"), NodeShape::LeanLeft);
        assert_eq!(shape("L"), NodeShape::Trapezoid);
        assert_eq!(shape("M"), NodeShape::InvTrapezoid);
        assert_eq!(shape("N"), NodeShape::DoubleCircle);
        assert_eq!(label("O"), "Text with (brackets) and #quot;codes#quot;");
        assert_eq!(label("P"), "**bold** md");
        assert!(f.nodes.iter().find(|n| n.id == "P").unwrap().markdown);
        assert_eq!(shape("Q"), NodeShape::Diamond);
        assert_eq!(label("Q"), "Attr");
        assert_eq!(label("R"), "a (nested) [text]");
        assert_eq!(f.edges[2].label.as_deref(), Some("One"));
        assert_eq!(f.edges[3].label.as_deref(), Some("Two"));
    }

    #[test]
    fn all_kinds_of_edges() {
        let f = chart(
            "graph TD\n A-->B\n A---B\n A-.->B\n A==>B\n A--oB\n A--xB\n A<-->B\n A o--o B\n A x--x B\n A~~~B\n \
             A--->B\n A---->B\n A-..->B\n A===>B\n A-. dotted text .->B\n A== thick text ==>B\n A-- open text ---B\n A----B\n A -.- B\n A === B\n A <-.-> B\n A <==> B",
        );
        let e = |i: usize| {
            let e = &f.edges[i];
            (
                e.line,
                e.arrow_start,
                e.arrow_end,
                e.length,
                e.label.as_deref(),
            )
        };
        use ArrowHead::{Arrow, Circle, Cross, None as No};
        use EdgeLine::{Dotted, Invisible, Solid, Thick};
        assert_eq!(e(0), (Solid, No, Arrow, 1, None));
        assert_eq!(e(1), (Solid, No, No, 1, None));
        assert_eq!(e(2), (Dotted, No, Arrow, 1, None));
        assert_eq!(e(3), (Thick, No, Arrow, 1, None));
        assert_eq!(e(4), (Solid, No, Circle, 1, None));
        assert_eq!(e(5), (Solid, No, Cross, 1, None));
        assert_eq!(e(6), (Solid, Arrow, Arrow, 1, None));
        assert_eq!(e(7), (Solid, Circle, Circle, 1, None));
        assert_eq!(e(8), (Solid, Cross, Cross, 1, None));
        assert_eq!(e(9), (Invisible, No, No, 1, None));
        assert_eq!(e(10), (Solid, No, Arrow, 2, None));
        assert_eq!(e(11), (Solid, No, Arrow, 3, None));
        assert_eq!(e(12), (Dotted, No, Arrow, 2, None));
        assert_eq!(e(13), (Thick, No, Arrow, 2, None));
        assert_eq!(e(14), (Dotted, No, Arrow, 1, Some("dotted text")));
        assert_eq!(e(15), (Thick, No, Arrow, 1, Some("thick text")));
        assert_eq!(e(16), (Solid, No, No, 1, Some("open text")));
        assert_eq!(e(17), (Solid, No, No, 2, None));
        assert_eq!(e(18), (Dotted, No, No, 1, None));
        assert_eq!(e(19), (Thick, No, No, 1, None));
        assert_eq!(e(20), (Dotted, Arrow, Arrow, 1, None));
        assert_eq!(e(21), (Thick, Arrow, Arrow, 1, None));
        assert_eq!(f.nodes.len(), 2);
    }

    #[test]
    fn chains_groups_and_subgraphs() {
        let f = chart(
            "flowchart TB\n a & b --> c --> d & e\n subgraph one [First part]\n  direction LR\n  a --> x-1\n  subgraph \"Inner title\"\n   y\n  end\n end\n subgraph two\n  a\n  z\n end\n one --> two\n style one fill:#eee\n class z,one hot\n classDef hot,cold stroke:#f00\n linkStyle 0,1 stroke-width:3px\n linkStyle default stroke:#00f\n click a href \"https://example.com\" \"Tip\"\n click b call doIt() \"Other tip\"",
        );
        assert_eq!(f.edges.len(), 2 + 2 + 1 + 1);
        let sub = |id: &str| f.subgraphs.iter().find(|s| s.id == id).unwrap();
        assert_eq!(sub("one").label.as_deref(), Some("First part"));
        assert_eq!(sub("one").direction, Some(Direction::Lr));
        assert_eq!(sub("one").members, ["a", "x-1", "subGraph1"]);
        assert_eq!(sub("subGraph1").label.as_deref(), Some("Inner title"));
        assert_eq!(sub("subGraph1").members, ["y"]);
        // "a" is already in "one".
        assert_eq!(sub("two").members, ["z"]);
        assert!(sub("one").style.fill.is_some());
        assert_eq!(sub("one").classes, ["hot"]);
        assert!(f.classes.contains_key("cold"));
        assert_eq!(
            f.edges[0].style.stroke.as_ref().unwrap().thickness,
            Some(3.0)
        );
        assert!(f.edge_style.stroke.is_some());
        let a = f.nodes.iter().find(|n| n.id == "a").unwrap();
        assert_eq!(a.link.as_deref(), Some("https://example.com"));
        assert_eq!(a.tooltip.as_deref(), Some("Tip"));
        let b = f.nodes.iter().find(|n| n.id == "b").unwrap();
        assert_eq!(
            (b.link.as_deref(), b.tooltip.as_deref()),
            (None, Some("Other tip"))
        );
    }

    #[test]
    fn keywords_can_be_node_names_when_used_as_nodes() {
        let f = chart("flowchart TD\n style --> class\n end1[End]\n click[Click me]:::big");
        assert_eq!(f.nodes.len(), 4);
        assert_eq!(f.nodes[3].classes, ["big"]);
    }

    #[test]
    fn errors_say_where_and_how() {
        let p = problem("flowchart TD\n A[Start --> B");
        assert_eq!((p.line, p.column), (2, 3));
        assert!(p.message.contains("not closed"));
        assert_eq!(p.hint.as_deref(), Some("end it with ]"));

        let p = problem("flowchart TD\n A -->");
        assert_eq!(p.line, 2);
        assert!(p.message.contains("leads nowhere"));

        let p = problem("flowchart TD\n subgraph s\n A-->B");
        assert_eq!((p.line, p.column), (2, 2));

        let p = problem("flowchart XX\n A-->B");
        assert!(p.message.contains("not a direction"));

        let p = problem("flowchart TD\n A --> B\n linkStyle 5 stroke:#f00");
        assert!(p.message.contains("no edge number 5"));

        let p = problem("flowchart TD\n A@{ shape: diamnd }");
        assert_eq!(p.hint.as_deref(), Some("did you mean \"diamond\"?"));

        let p = problem("flowchart TD\n A --> B C");
        assert_eq!((p.line, p.column), (2, 10));

        let p = problem("flowchart TD\n A -- text B");
        assert!(p.message.contains("no end"));
    }

    #[test]
    fn limits_hold() {
        let limits = Limits {
            max_nodes: 5,
            max_edges: 5,
            ..Limits::default()
        };
        let many: String = (0..10).map(|i| format!(" n{i}\n")).collect();
        assert!(matches!(
            crate::parse::parse(&format!("flowchart TD\n{many}"), &limits),
            Err(Error::Limit(_))
        ));
        assert!(matches!(
            crate::parse::parse("flowchart TD\n a & b & c --> d & e", &limits),
            Err(Error::Limit(_))
        ));
        let deep: String = (0..40).map(|i| format!("subgraph s{i}\n")).collect();
        assert!(matches!(
            crate::parse::parse(&format!("flowchart TD\n{deep}"), &Limits::default()),
            Err(Error::Limit(_))
        ));
    }
}
