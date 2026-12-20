//! Checks a diagram before it is drawn: names that are used exist, numbers
//! are sane, and nothing is larger than the limits allow.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::error::{Error, Problem, Result, suggest};
use crate::layout::grid::Grid;
use crate::limits::Limits;
use crate::model::{
    ArrowHead, ClassDiagram, Diagram, Direction, Document, Embedded, Er, Flowchart, IconForm,
    Journey, Kanban, LabelPosition, MindNode, Mindmap, Node, NotePosition, Packet, Pie, Quadrant,
    Radar, Sankey, SeqEvent, Sequence, StateDiagram, StateKind, Style, Timeline, Treemap,
    TreemapNode, XyChart,
};

/// The longest name a node, participant or class may have, in characters.
pub const MAX_ID_CHARS: usize = 256;

/// The most problems that are reported at once.
/// How far the texts of a relation in a C4 diagram can be moved.
const MAX_C4_OFFSET: f64 = 2000.0;
const MAX_PROBLEMS: usize = 20;

/// A field by its key.
type Named<'a, T> = (&'static str, &'a T);

/// What frames, their members and the lines are called in a kind of diagram.
struct Nesting {
    groups: &'static str,
    group: &'static str,
    member: &'static str,
    links: &'static str,
    link: &'static str,
}

struct Checker<'a> {
    limits: &'a Limits,
    problems: Vec<Problem>,
    text_chars: usize,
    formula_chars: usize,
    /// Whether the labels of this kind of diagram show formulas.
    formulas: bool,
}

impl Checker<'_> {
    fn problem(&mut self, path: String, message: String, hint: Option<String>) {
        if self.problems.len() < MAX_PROBLEMS {
            self.problems
                .push(Problem::at_path(path, message).hint_opt(hint));
        }
    }

    fn id(&mut self, path: &str, id: &str) {
        if id.is_empty() {
            self.problem(path.to_string(), "a name must not be empty".into(), None);
        } else if id.chars().count() > MAX_ID_CHARS {
            self.problem(
                path.to_string(),
                format!("a name has at most {MAX_ID_CHARS} characters"),
                None,
            );
        }
        self.text_chars += id.chars().count();
    }

    fn label(&mut self, path: &str, text: &str) -> Result<()> {
        self.length(path, text)?;
        for source in crate::text::formulas(text) {
            self.formula_chars += source.len();
            Limits::check(
                "the length of all formulas in characters",
                self.formula_chars,
                self.limits.max_formula_chars,
            )?;
            if self.formulas
                && let Err((message, hint)) = crate::text::read_formula(source)
            {
                self.problem(
                    path.to_string(),
                    format!(
                        "the formula $${}$$ cannot be read: {message}",
                        short(source)
                    ),
                    Some(hint.unwrap_or_else(|| {
                        "for two dollar signs that begin no formula, write #36;#36;".into()
                    })),
                );
            }
        }
        Ok(())
    }

    /// Checks the length of a text that is not drawn as a label.
    fn length(&mut self, path: &str, text: &str) -> Result<()> {
        let n = text.chars().count();
        if n > self.limits.max_label_chars {
            let what = if path.is_empty() {
                "the length of a label in characters".to_string()
            } else {
                format!("the length of the text at {path} in characters")
            };
            return Err(Error::limit(&what, self.limits.max_label_chars));
        }
        self.text_chars += n;
        Ok(())
    }

    /// Checks the icon or picture of a node.
    fn figure(&mut self, path: &str, n: &Node) -> Result<()> {
        self.opt_link(&format!("{path}/icon"), n.icon.as_ref())?;
        if n.icon.is_some() && n.picture.is_some() {
            self.problem(
                format!("{path}/icon"),
                "a node shows an icon or a picture, not both".into(),
                Some("take one of them away".into()),
            );
        }
        for (field, v) in [
            ("icon_size", n.icon_size),
            ("picture_width", n.picture_width),
            ("picture_height", n.picture_height),
        ] {
            if v.is_some_and(|v| !(1.0..=4000.0).contains(&v)) {
                self.problem(
                    format!("{path}/{field}"),
                    "a size is a number from 1 to 4000".into(),
                    None,
                );
            }
        }
        // What changes nothing was meant for something else.
        let (icon, picture) = (n.icon.is_some(), n.picture.is_some());
        for (field, given, works, needs) in [
            ("icon_size", n.icon_size.is_some(), icon, "an icon"),
            (
                "icon_form",
                n.icon_form != IconForm::default(),
                icon,
                "an icon",
            ),
            (
                "picture_width",
                n.picture_width.is_some(),
                picture,
                "a picture",
            ),
            (
                "picture_height",
                n.picture_height.is_some(),
                picture,
                "a picture",
            ),
            ("keep_ratio", n.keep_ratio, picture, "a picture"),
            (
                "label_position",
                n.label_position != LabelPosition::default(),
                icon || picture,
                "an icon or a picture",
            ),
            (
                "icon",
                icon && n.diagram.is_some(),
                false,
                "no diagram in it",
            ),
            (
                "picture",
                picture && n.diagram.is_some(),
                false,
                "no diagram in it",
            ),
        ] {
            if given && !works {
                self.problem(
                    format!("{path}/{field}"),
                    format!("\"{field}\" only works on a node with {needs}"),
                    Some("take it away".into()),
                );
            }
        }
        let Some(name) = &n.picture else {
            return Ok(());
        };
        let path = format!("{path}/picture");
        // A whole file is as long as it is.
        if !name.trim_start().starts_with("data:") {
            return self.length(&path, name);
        }
        if let Err(Error::Input(list)) = crate::picture::Picture::from_uri(name) {
            for p in list {
                self.problem(path.clone(), p.message, p.hint);
            }
        }
        Ok(())
    }

    /// Checks the icons a diagram has with it.
    fn icons(&mut self, icons: &BTreeMap<String, crate::icons::Icon>) -> Result<()> {
        Limits::check("the number of icons", icons.len(), self.limits.max_nodes)?;
        let mut names: BTreeMap<String, &str> = BTreeMap::new();
        for (name, icon) in icons {
            if let Some(other) = names.insert(crate::icons::bare_key(name), name) {
                self.problem(
                    "/icons".into(),
                    format!(
                        "\"{}\" and \"{}\" are the same name",
                        short(other),
                        short(name)
                    ),
                    Some("capitals, spaces, - and _ make no difference".into()),
                );
            }
            let path = format!("/icons/{}", name.replace('~', "~0").replace('/', "~1"));
            self.id(&path, name);
            if let Err((at, why)) = icon.ready() {
                self.problem(format!("{path}{at}"), why, None);
            }
        }
        Ok(())
    }

    fn opt_link(&mut self, path: &str, text: Option<&String>) -> Result<()> {
        text.map_or(Ok(()), |t| self.length(path, t))
    }

    fn opt_label(&mut self, path: &str, text: Option<&String>) -> Result<()> {
        match text {
            Some(t) => self.label(path, t),
            None => Ok(()),
        }
    }

    fn style(&mut self, path: &str, s: &Style) {
        let mut bad = |field: &str, what: &str| {
            self.problem(format!("{path}/{field}"), what.to_string(), None);
        };
        if s.size.is_some_and(|v| !(1.0..=200.0).contains(&v)) {
            bad("size", "a font size is a number from 1 to 200");
        }
        if s.weight.is_some_and(|w| !(1..=1000).contains(&w)) {
            bad("weight", "a font weight is a number from 1 to 1000");
        }
        if s.opacity.is_some_and(|v| !(0.0..=1.0).contains(&v)) {
            bad("opacity", "an opacity is a number from 0 to 1");
        }
        if let Some(st) = &s.stroke {
            if st.thickness.is_some_and(|v| !(0.0..=100.0).contains(&v)) {
                bad("stroke/thickness", "a line width is a number from 0 to 100");
            }
            if let Some(d) = &st.dash
                && (d.len() > 16 || d.iter().any(|v| !(0.0..=1000.0).contains(v)))
            {
                bad(
                    "stroke/dash",
                    "a dash pattern has at most 16 numbers from 0 to 1000",
                );
            }
        }
    }

    fn unknown(&mut self, path: String, what: &str, name: &str, known: &HashSet<&str>) {
        // Past the last problem that is reported there is nothing to look
        // up: finding the closest name costs time for every name there is.
        if self.problems.len() >= MAX_PROBLEMS {
            return;
        }
        let shown: String = name.chars().take(40).collect();
        let mut names: Vec<&str> = known.iter().copied().collect();
        names.sort_unstable();
        let hint = suggest(name, names.iter().copied());
        self.problem(path, format!("there is no {what} named \"{shown}\""), hint);
    }

    /// Checks a diagram in a node with the same limits.
    fn embedded(&mut self, path: &str, inner: Option<&Embedded>) -> Result<()> {
        let Some(inner) = inner else {
            return Ok(());
        };
        let Some(max_embedded) = self.limits.max_embedded.checked_sub(1) else {
            return Err(Error::Limit(
                "the nesting of diagrams in nodes of other diagrams is too deep".into(),
            ));
        };
        let limits = Limits {
            max_embedded,
            ..self.limits.clone()
        };
        match check(&inner.0, &limits) {
            Err(Error::Input(problems)) => {
                for p in problems {
                    let path = format!("{path}{}", p.path);
                    self.problem(path, p.message, p.hint);
                }
                Ok(())
            }
            other => other,
        }
    }

    fn flowchart(&mut self, f: &Flowchart) -> Result<()> {
        let l = self.limits;
        Limits::check(
            "the number of nodes and subgraphs",
            f.nodes.len() + f.subgraphs.len(),
            l.max_nodes,
        )?;
        Limits::check("the number of edges", f.edges.len(), l.max_edges)?;
        Limits::check("the number of classes", f.classes.len(), l.max_nodes)?;
        let mut names: HashSet<&str> = HashSet::new();
        for (i, n) in f.nodes.iter().enumerate() {
            self.id(&format!("/nodes/{i}/id"), &n.id);
            if !names.insert(&n.id) {
                self.problem(
                    format!("/nodes/{i}/id"),
                    format!("the name \"{}\" is used twice", short(&n.id)),
                    None,
                );
            }
            self.opt_label(&format!("/nodes/{i}/label"), n.label.as_ref())?;
            self.opt_label(&format!("/nodes/{i}/tooltip"), n.tooltip.as_ref())?;
            self.opt_link(&format!("/nodes/{i}/link"), n.link.as_ref())?;
            self.style(&format!("/nodes/{i}/style"), &n.style);
            Limits::check("the number of classes of a node", n.classes.len(), 32)?;
            self.embedded(&format!("/nodes/{i}/diagram"), n.diagram.as_deref())?;
            self.figure(&format!("/nodes/{i}"), n)?;
        }
        for (i, s) in f.subgraphs.iter().enumerate() {
            self.id(&format!("/subgraphs/{i}/id"), &s.id);
            if !names.insert(&s.id) {
                self.problem(
                    format!("/subgraphs/{i}/id"),
                    format!("the name \"{}\" is used twice", short(&s.id)),
                    None,
                );
            }
            self.opt_label(&format!("/subgraphs/{i}/label"), s.label.as_ref())?;
            self.opt_label(&format!("/subgraphs/{i}/tooltip"), s.tooltip.as_ref())?;
            self.opt_link(&format!("/subgraphs/{i}/link"), s.link.as_ref())?;
            self.style(&format!("/subgraphs/{i}/style"), &s.style);
            Limits::check("the number of classes of a subgraph", s.classes.len(), 32)?;
            Limits::check(
                "the number of members of a subgraph",
                s.members.len(),
                l.max_nodes,
            )?;
        }
        for (i, e) in f.edges.iter().enumerate() {
            for (field, name) in [("from", &e.from), ("to", &e.to)] {
                if !names.contains(name.as_str()) {
                    self.unknown(
                        format!("/edges/{i}/{field}"),
                        "node or subgraph",
                        name,
                        &names,
                    );
                }
            }
            if !(1..=64).contains(&e.length) {
                self.problem(
                    format!("/edges/{i}/length"),
                    "the length of an edge is a number from 1 to 64".into(),
                    None,
                );
            }
            if let Some(id) = &e.id {
                self.id(&format!("/edges/{i}/id"), id);
            }
            self.opt_label(&format!("/edges/{i}/label"), e.label.as_ref())?;
            self.style(&format!("/edges/{i}/style"), &e.style);
        }
        for (name, st) in &f.classes {
            self.id(&format!("/classes/{name}"), name);
            self.style(&format!("/classes/{name}"), st);
        }
        self.style("/edge_style", &f.edge_style);
        let groups: Vec<(&str, &[String])> = f
            .subgraphs
            .iter()
            .map(|s| (s.id.as_str(), s.members.as_slice()))
            .collect();
        let links: Vec<(&str, &str)> = f
            .edges
            .iter()
            .map(|e| (e.from.as_str(), e.to.as_str()))
            .collect();
        let words = Nesting {
            groups: "subgraphs",
            group: "subgraph",
            member: "node or subgraph",
            links: "edges",
            link: "an edge",
        };
        self.nesting(&words, &groups, &links, &names)
    }

    /// Checks things in frames: everything is in at most one frame, no frame
    /// is inside itself, and no line joins a frame with what is in it.
    fn nesting(
        &mut self,
        words: &Nesting,
        groups: &[(&str, &[String])],
        links: &[(&str, &str)],
        names: &HashSet<&str>,
    ) -> Result<()> {
        let Nesting { group, .. } = *words;
        let mut parent: HashMap<&str, usize> = HashMap::new();
        for (i, (id, members)) in groups.iter().enumerate() {
            Limits::check(
                &format!("the number of members of a {group}"),
                members.len(),
                self.limits.max_nodes,
            )?;
            for (j, m) in members.iter().enumerate() {
                let path = format!("/{}/{i}/members/{j}", words.groups);
                if !names.contains(m.as_str()) {
                    self.unknown(path, words.member, m, names);
                } else if m == id {
                    self.problem(
                        path,
                        format!("a {group} cannot be a member of itself"),
                        None,
                    );
                } else if let Some(prev) = parent.insert(m, i)
                    && prev != i
                {
                    self.problem(
                        path,
                        format!(
                            "\"{}\" is already in {group} \"{}\"",
                            short(m),
                            short(groups[prev].0)
                        ),
                        None,
                    );
                }
            }
        }
        for (i, (id, _)) in groups.iter().enumerate() {
            let mut depth = 1;
            let mut cur = *id;
            while let Some(&p) = parent.get(cur) {
                depth += 1;
                if depth > groups.len() + 1 {
                    self.problem(
                        format!("/{}/{i}", words.groups),
                        format!("{} contain one another in a ring", words.groups),
                        None,
                    );
                    break;
                }
                cur = groups[p].0;
            }
            if depth <= groups.len() + 1 {
                Limits::check(
                    &format!("the nesting of {}", words.groups),
                    depth,
                    self.limits.max_depth,
                )?;
            }
        }
        // A line cannot join a frame with something inside it: there is no
        // way to draw that.
        let inside = |inner: &str, outer: &str| {
            let mut cur = inner;
            for _ in 0..=groups.len() {
                match parent.get(cur) {
                    Some(&p) if groups[p].0 == outer => return true,
                    Some(&p) => cur = groups[p].0,
                    None => return false,
                }
            }
            false
        };
        let frames: HashSet<&str> = groups.iter().map(|(id, _)| *id).collect();
        for (i, &(from, to)) in links.iter().enumerate() {
            let path = || format!("/{}/{i}", words.links);
            if from != to && (inside(from, to) || inside(to, from)) {
                self.problem(
                    path(),
                    format!(
                        "{} cannot join \"{}\" and \"{}\": one is inside the other",
                        words.link,
                        short(from),
                        short(to)
                    ),
                    Some(format!(
                        "join the {group} with something outside it, or two things inside it"
                    )),
                );
            }
            // Nor a frame with itself: the loop would have to hang on one of
            // the things inside.
            if from == to && frames.contains(from) {
                self.problem(
                    path(),
                    format!(
                        "{} cannot join the {group} \"{}\" with itself",
                        words.link,
                        short(from)
                    ),
                    Some("join something inside it with itself".into()),
                );
            }
        }
        Ok(())
    }

    fn block(&mut self, d: &crate::model::Blocks) -> Result<()> {
        use crate::model::{Block, BlockType};
        /// The most columns of a diagram and the widest block.
        const MAX_COLUMNS: u32 = 1000;
        let l = self.limits;
        Limits::check("the number of edges", d.edges.len(), l.max_edges)?;
        Limits::check("the number of classes", d.classes.len(), l.max_nodes)?;
        let columns = |c: &mut Self, path: String, n: Option<u32>| {
            if n.is_some_and(|n| !(1..=MAX_COLUMNS).contains(&n)) {
                c.problem(
                    path,
                    format!("the number of columns is from 1 to {MAX_COLUMNS}"),
                    None,
                );
            }
        };
        columns(self, "/columns".into(), d.columns);
        let mut names: HashSet<&str> = HashSet::new();
        // Every group with what is right inside it.
        let mut groups: Vec<(&str, Vec<String>)> = Vec::new();
        let mut todo: Vec<(&Block, String, usize)> = Vec::new();
        for (i, b) in d.blocks.iter().enumerate().rev() {
            todo.push((b, format!("/blocks/{i}"), 1));
        }
        let mut count = 0usize;
        while let Some((b, path, depth)) = todo.pop() {
            count += 1;
            Limits::check("the number of blocks", count, l.max_nodes)?;
            if b.ty == BlockType::Group || !b.blocks.is_empty() {
                Limits::check("the nesting of blocks", depth, l.max_depth)?;
            }
            if b.id.is_empty() {
                if matches!(b.ty, BlockType::Block | BlockType::Arrow) {
                    self.problem(
                        format!("{path}/id"),
                        "a block needs a name".into(),
                        Some("give it an \"id\", or the type \"space\" for an empty place".into()),
                    );
                }
            } else {
                self.id(&format!("{path}/id"), &b.id);
                if !names.insert(&b.id) {
                    self.problem(
                        format!("{path}/id"),
                        format!("the name \"{}\" is used twice", short(&b.id)),
                        None,
                    );
                }
            }
            self.opt_label(&format!("{path}/label"), b.label.as_ref())?;
            self.style(&format!("{path}/style"), &b.style);
            Limits::check("the number of classes of a block", b.classes.len(), 32)?;
            if !(1..=MAX_COLUMNS).contains(&b.span) {
                self.problem(
                    format!("{path}/span"),
                    format!("a block is 1 to {MAX_COLUMNS} columns wide"),
                    None,
                );
            }
            if b.ty == BlockType::Arrow && b.arrows.is_empty() {
                self.problem(
                    format!("{path}/arrows"),
                    "an arrow points to at least one side".into(),
                    Some("such as \"arrows\": [\"right\"]".into()),
                );
            }
            if b.ty != BlockType::Arrow && !b.arrows.is_empty() {
                self.problem(
                    format!("{path}/arrows"),
                    "only an entry of the type \"arrow\" points to a side".into(),
                    None,
                );
            }
            Limits::check("the number of sides of an arrow", b.arrows.len(), 4)?;
            if b.ty == BlockType::Group {
                columns(self, format!("{path}/columns"), b.columns);
                groups.push((
                    &b.id,
                    b.blocks
                        .iter()
                        .filter(|c| !c.id.is_empty())
                        .map(|c| c.id.clone())
                        .collect(),
                ));
            } else if b.columns.is_some() || !b.blocks.is_empty() {
                self.problem(
                    path.clone(),
                    "only a group has blocks and columns of its own".into(),
                    Some("add \"type\": \"group\"".into()),
                );
            }
            for (i, c) in b.blocks.iter().enumerate().rev() {
                todo.push((c, format!("{path}/blocks/{i}"), depth + 1));
            }
        }
        for (i, e) in d.edges.iter().enumerate() {
            for (field, name) in [("from", &e.from), ("to", &e.to)] {
                if !names.contains(name.as_str()) {
                    self.unknown(format!("/edges/{i}/{field}"), "block", name, &names);
                }
            }
            if let Some(id) = &e.id {
                self.id(&format!("/edges/{i}/id"), id);
            }
            self.opt_label(&format!("/edges/{i}/label"), e.label.as_ref())?;
            self.style(&format!("/edges/{i}/style"), &e.style);
        }
        for (name, st) in &d.classes {
            self.id(&format!("/classes/{name}"), name);
            self.style(&format!("/classes/{name}"), st);
        }
        self.style("/edge_style", &d.edge_style);
        if !self.problems.is_empty() {
            return Ok(());
        }
        // No edge joins a group with what is in it.
        let mut parent: HashMap<&str, &str> = HashMap::new();
        for (id, members) in &groups {
            for m in members {
                if let Some(m) = names.get(m.as_str()) {
                    parent.insert(m, id);
                }
            }
        }
        let inside = |inner: &str, outer: &str| {
            let mut cur = inner;
            for _ in 0..=l.max_depth {
                match parent.get(cur) {
                    Some(p) if *p == outer => return true,
                    Some(p) => cur = p,
                    None => return false,
                }
            }
            false
        };
        for (i, e) in d.edges.iter().enumerate() {
            if inside(&e.from, &e.to) || inside(&e.to, &e.from) {
                self.problem(
                    format!("/edges/{i}"),
                    format!(
                        "an edge cannot join \"{}\" and \"{}\": one is inside the other",
                        short(&e.from),
                        short(&e.to)
                    ),
                    None,
                );
            }
        }
        Ok(())
    }

    fn architecture(&mut self, d: &crate::model::Architecture) -> Result<()> {
        let l = self.limits;
        Limits::check(
            "the number of services, junctions and groups",
            d.services.len() + d.junctions.len() + d.groups.len(),
            l.max_nodes,
        )?;
        Limits::check("the number of edges", d.edges.len(), l.max_edges)?;
        Limits::check("the number of alignments", d.align.len(), l.max_nodes)?;
        let mut names: HashSet<&str> = HashSet::new();
        let all = (d.services.iter().enumerate())
            .map(|(i, s)| (format!("/services/{i}"), &s.id))
            .chain(
                (d.junctions.iter().enumerate()).map(|(i, j)| (format!("/junctions/{i}"), &j.id)),
            )
            .chain((d.groups.iter().enumerate()).map(|(i, g)| (format!("/groups/{i}"), &g.id)));
        for (path, id) in all {
            self.id(&format!("{path}/id"), id);
            if !names.insert(id) {
                self.problem(
                    format!("{path}/id"),
                    format!("the name \"{}\" is used twice", short(id)),
                    None,
                );
            }
        }
        let texts = (d.services.iter().enumerate())
            .map(|(i, s)| (format!("/services/{i}"), &s.label, &s.icon))
            .chain(
                (d.groups.iter().enumerate())
                    .map(|(i, g)| (format!("/groups/{i}"), &g.label, &g.icon)),
            );
        for (path, label, icon) in texts {
            self.opt_label(&format!("{path}/label"), label.as_ref())?;
            self.opt_label(&format!("{path}/icon"), icon.as_ref())?;
        }
        let frames: HashSet<&str> = d.groups.iter().map(|g| g.id.as_str()).collect();
        let mut points = names.clone();
        points.retain(|n| !frames.contains(n));
        let groups: Vec<(&str, &[String])> = d
            .groups
            .iter()
            .map(|g| (g.id.as_str(), g.members.as_slice()))
            .collect();
        let words = Nesting {
            groups: "groups",
            group: "group",
            member: "service, junction or group",
            links: "edges",
            link: "an edge",
        };
        self.nesting(&words, &groups, &[], &names)?;
        let mut parent: HashMap<&str, &str> = HashMap::new();
        for g in &d.groups {
            for m in &g.members {
                parent.insert(m, &g.id);
            }
        }
        for (i, e) in d.edges.iter().enumerate() {
            for (field, name, frame) in [("from", &e.from, e.from_group), ("to", &e.to, e.to_group)]
            {
                if frames.contains(name.as_str()) {
                    self.problem(
                        format!("/edges/{i}/{field}"),
                        format!("\"{}\" is a group, and an edge joins services", short(name)),
                        Some(format!(
                            "name a service in the group and set \"{field}_group\": true (service{{group}} in Mermaid)"
                        )),
                    );
                } else if !points.contains(name.as_str()) {
                    self.unknown(
                        format!("/edges/{i}/{field}"),
                        "service or junction",
                        name,
                        &points,
                    );
                } else if frame && !parent.contains_key(name.as_str()) {
                    self.problem(
                        format!("/edges/{i}/{field}_group"),
                        format!("\"{}\" is in no group", short(name)),
                        None,
                    );
                }
            }
            if e.from == e.to {
                self.problem(
                    format!("/edges/{i}"),
                    format!("an edge cannot join \"{}\" with itself", short(&e.from)),
                    None,
                );
            }
            self.opt_label(&format!("/edges/{i}/label"), e.label.as_ref())?;
        }
        let mut members = 0usize;
        for (i, a) in d.align.iter().enumerate() {
            members += a.members.len();
            Limits::check("the number of things in alignments", members, l.max_edges)?;
            let path = format!("/align/{i}");
            if a.members.len() < 2 {
                self.problem(
                    path.clone(),
                    "an alignment names at least two things".into(),
                    None,
                );
            }
            let mut seen = HashSet::new();
            for (j, m) in a.members.iter().enumerate() {
                let path = format!("{path}/members/{j}");
                if !names.contains(m.as_str()) {
                    self.unknown(path, "service, junction or group", m, &names);
                } else if !seen.insert(m.as_str()) {
                    self.problem(path, format!("\"{}\" is there twice", short(m)), None);
                }
            }
        }
        Ok(())
    }

    fn treeview(&mut self, d: &crate::model::TreeView) -> Result<()> {
        Limits::check(
            "the number of classes",
            d.classes.len(),
            self.limits.max_nodes,
        )?;
        for (name, st) in &d.classes {
            self.id(&format!("/classes/{name}"), name);
            self.style(&format!("/classes/{name}"), st);
        }
        let mut count = 0usize;
        let mut todo: Vec<(&crate::model::TreeEntry, String, usize)> = Vec::new();
        for (i, n) in d.nodes.iter().enumerate().rev() {
            todo.push((n, format!("/nodes/{i}"), 1));
        }
        while let Some((n, path, depth)) = todo.pop() {
            count += 1;
            Limits::check("the number of lines", count, self.limits.max_nodes)?;
            Limits::check("the nesting of lines", depth, self.limits.max_depth)?;
            self.label(&format!("{path}/label"), &n.label)?;
            self.opt_label(&format!("{path}/description"), n.description.as_ref())?;
            self.opt_label(&format!("{path}/icon"), n.icon.as_ref())?;
            Limits::check("the number of classes of a line", n.classes.len(), 32)?;
            for (j, class) in n.classes.iter().enumerate() {
                self.id(&format!("{path}/classes/{j}"), class);
            }
            for (i, c) in n.children.iter().enumerate().rev() {
                todo.push((c, format!("{path}/children/{i}"), depth + 1));
            }
        }
        Ok(())
    }

    fn ishikawa(&mut self, d: &crate::model::Ishikawa) -> Result<()> {
        self.label("/problem", &d.problem)?;
        let mut count = 0usize;
        let mut todo: Vec<(&crate::model::Cause, String, usize)> = Vec::new();
        for (i, n) in d.causes.iter().enumerate().rev() {
            todo.push((n, format!("/causes/{i}"), 1));
        }
        while let Some((n, path, depth)) = todo.pop() {
            count += 1;
            Limits::check("the number of causes", count, self.limits.max_nodes)?;
            Limits::check("the nesting of causes", depth, self.limits.max_depth)?;
            self.label(&format!("{path}/label"), &n.label)?;
            for (i, c) in n.causes.iter().enumerate().rev() {
                todo.push((c, format!("{path}/causes/{i}"), depth + 1));
            }
        }
        Ok(())
    }

    fn venn(&mut self, d: &crate::model::Venn) -> Result<()> {
        let l = self.limits;
        Limits::check(
            "the number of sets",
            d.sets.len(),
            MAX_VENN_SETS.min(l.max_nodes),
        )?;
        Limits::check(
            "the number of unions",
            d.unions.len(),
            l.max_nodes.min(1000),
        )?;
        let mut names: HashSet<&str> = HashSet::new();
        let mut texts = 0usize;
        let sizes = |c: &mut Self, path: &str, size: Option<f64>| {
            if size.is_some_and(|s| !(s > 0.0 && s <= MAX_SLICE_VALUE)) {
                c.problem(
                    format!("{path}/size"),
                    format!("a size is a number above 0 and at most {MAX_SLICE_VALUE}"),
                    None,
                );
            }
        };
        for (i, s) in d.sets.iter().enumerate() {
            let path = format!("/sets/{i}");
            self.id(&format!("{path}/id"), &s.id);
            if !names.insert(&s.id) {
                self.problem(
                    format!("{path}/id"),
                    format!("the name \"{}\" is used twice", short(&s.id)),
                    None,
                );
            }
            self.opt_label(&format!("{path}/label"), s.label.as_ref())?;
            self.style(&format!("{path}/style"), &s.style);
            sizes(self, &path, s.size);
        }
        for (i, u) in d.unions.iter().enumerate() {
            let path = format!("/unions/{i}");
            Limits::check("the number of sets of a union", u.sets.len(), MAX_VENN_SETS)?;
            if u.sets.len() < 2 {
                self.problem(
                    format!("{path}/sets"),
                    "a union names at least two sets".into(),
                    None,
                );
            }
            let mut seen: HashSet<&str> = HashSet::new();
            for (j, s) in u.sets.iter().enumerate() {
                let path = format!("{path}/sets/{j}");
                if !names.contains(s.as_str()) {
                    self.unknown(path, "set", s, &names);
                } else if !seen.insert(s) {
                    self.problem(path, format!("\"{}\" is there twice", short(s)), None);
                }
            }
            self.opt_label(&format!("{path}/label"), u.label.as_ref())?;
            self.style(&format!("{path}/style"), &u.style);
            sizes(self, &path, u.size);
        }
        let all = (d.sets.iter().enumerate())
            .map(|(i, s)| (format!("/sets/{i}"), &s.texts))
            .chain((d.unions.iter().enumerate()).map(|(i, u)| (format!("/unions/{i}"), &u.texts)));
        for (path, list) in all {
            texts += list.len();
            Limits::check("the number of texts", texts, l.max_nodes)?;
            for (i, t) in list.iter().enumerate() {
                self.id(&format!("{path}/texts/{i}/id"), &t.id);
                self.opt_label(&format!("{path}/texts/{i}/label"), t.label.as_ref())?;
                self.style(&format!("{path}/texts/{i}/style"), &t.style);
            }
        }
        Ok(())
    }

    fn cynefin(&mut self, d: &crate::model::Cynefin) -> Result<()> {
        let l = self.limits;
        let lists = [
            ("complex", &d.complex),
            ("complicated", &d.complicated),
            ("clear", &d.clear),
            ("chaotic", &d.chaotic),
            ("confusion", &d.confusion),
        ];
        Limits::check(
            "the number of entries",
            lists.iter().map(|(_, v)| v.len()).sum(),
            l.max_nodes,
        )?;
        for (name, list) in lists {
            for (i, t) in list.iter().enumerate() {
                self.label(&format!("/{name}/{i}"), t)?;
            }
        }
        Limits::check(
            "the number of transitions",
            d.transitions.len(),
            l.max_edges.min(100),
        )?;
        for (i, t) in d.transitions.iter().enumerate() {
            self.opt_label(&format!("/transitions/{i}/label"), t.label.as_ref())?;
            if t.from == t.to {
                self.problem(
                    format!("/transitions/{i}"),
                    "a transition leads from one domain to another".into(),
                    None,
                );
            }
        }
        Ok(())
    }

    fn eventmodeling(&mut self, d: &crate::model::EventModel) -> Result<()> {
        let l = self.limits;
        Limits::check("the number of frames", d.frames.len(), l.max_nodes)?;
        Limits::check(
            "the number of relations",
            d.frames.iter().map(|f| f.from.len()).sum(),
            l.max_edges,
        )?;
        let names: HashSet<&str> = d.frames.iter().map(|f| f.id.as_str()).collect();
        let mut seen: HashSet<&str> = HashSet::new();
        for (i, f) in d.frames.iter().enumerate() {
            let path = format!("/frames/{i}");
            self.id(&format!("{path}/id"), &f.id);
            if !seen.insert(&f.id) {
                self.problem(
                    format!("{path}/id"),
                    format!("the number \"{}\" is used twice", short(&f.id)),
                    None,
                );
            }
            self.label(&format!("{path}/name"), &f.name)?;
            self.opt_label(&format!("{path}/namespace"), f.namespace.as_ref())?;
            self.opt_label(&format!("{path}/data"), f.data.as_ref())?;
            self.opt_label(&format!("{path}/data_type"), f.data_type.as_ref())?;
            for (j, from) in f.from.iter().enumerate() {
                let path = format!("{path}/from/{j}");
                if !names.contains(from.as_str()) {
                    self.unknown(path, "frame", from, &names);
                } else if *from == f.id {
                    self.problem(path, "a frame cannot follow from itself".into(), None);
                }
            }
        }
        Ok(())
    }

    fn wardley(&mut self, d: &crate::model::Wardley) -> Result<()> {
        let l = self.limits;
        let parts: usize = d.components.iter().map(|c| c.pipeline.len()).sum();
        let points: usize = d.annotations.iter().map(|a| a.at.len()).sum();
        Limits::check(
            "the number of components",
            d.components.len() + parts,
            l.max_nodes,
        )?;
        Limits::check("the number of links", d.links.len(), l.max_edges)?;
        Limits::check(
            "the number of notes, annotations and forces",
            d.notes.len() + d.annotations.len() + points + d.forces.len(),
            l.max_nodes,
        )?;
        Limits::check("the number of stages", d.stages.len(), 20)?;
        for (name, v) in [("width", d.width), ("height", d.height)] {
            if v.is_some_and(|v| !(100.0..=10_000.0).contains(&v)) {
                self.problem(
                    format!("/{name}"),
                    "the size of the map is from 100 to 10000".into(),
                    None,
                );
            }
        }
        let place = |c: &mut Self, path: &str, name: &str, v: f64| {
            if !(0.0..=1.0).contains(&v) {
                c.problem(
                    format!("{path}/{name}"),
                    "a place on the map is from 0 to 1".into(),
                    None,
                );
            }
        };
        let mut before = 0.0;
        for (i, s) in d.stages.iter().enumerate() {
            let path = format!("/stages/{i}");
            self.label(&format!("{path}/name"), &s.name)?;
            self.opt_label(&format!("{path}/note"), s.note.as_ref())?;
            if let Some(v) = s.until {
                if !(v > before && v <= 1.0) {
                    self.problem(
                        format!("{path}/until"),
                        "a stage ends after the one before it, at 1 at the latest".into(),
                        None,
                    );
                }
                before = v;
            }
        }
        let mut names: HashSet<&str> = HashSet::new();
        for (i, c) in d.components.iter().enumerate() {
            let path = format!("/components/{i}");
            let all = std::iter::once((format!("{path}/name"), &c.name)).chain(
                c.pipeline
                    .iter()
                    .enumerate()
                    .map(|(j, p)| (format!("{path}/pipeline/{j}/name"), &p.name)),
            );
            for (path, name) in all {
                self.id(&path, name);
                if !names.insert(name) {
                    let m = format!("the name \"{}\" is used twice", short(name));
                    self.problem(path, m, None);
                }
            }
            place(self, &path, "visibility", c.visibility);
            place(self, &path, "evolution", c.evolution);
            if let Some(v) = c.evolve_to {
                place(self, &path, "evolve_to", v);
            }
            if let Some(t) = &c.trend {
                place(self, &format!("{path}/trend"), "visibility", t.visibility);
                place(self, &format!("{path}/trend"), "evolution", t.evolution);
            }
            for (j, p) in c.pipeline.iter().enumerate() {
                place(
                    self,
                    &format!("{path}/pipeline/{j}"),
                    "evolution",
                    p.evolution,
                );
            }
            if c.label_offset
                .is_some_and(|o| o.iter().any(|v| !(-2000.0..=2000.0).contains(v)))
            {
                self.problem(
                    format!("{path}/label_offset"),
                    "a name stands at most 2000 from its point".into(),
                    None,
                );
            }
        }
        for (i, e) in d.links.iter().enumerate() {
            let path = format!("/links/{i}");
            for (end, name) in [("from", &e.from), ("to", &e.to)] {
                if !names.contains(name.as_str()) {
                    self.unknown(format!("{path}/{end}"), "component", name, &names);
                }
            }
            if e.from == e.to {
                self.problem(path.clone(), "a link joins two things".into(), None);
            }
            self.opt_label(&format!("{path}/label"), e.label.as_ref())?;
        }
        let mut spots: Vec<(String, f64, f64)> = Vec::new();
        for (i, n) in d.notes.iter().enumerate() {
            self.label(&format!("/notes/{i}/text"), &n.text)?;
            spots.push((format!("/notes/{i}"), n.visibility, n.evolution));
        }
        for (i, a) in d.annotations.iter().enumerate() {
            self.label(&format!("/annotations/{i}/text"), &a.text)?;
            for (j, p) in a.at.iter().enumerate() {
                let path = format!("/annotations/{i}/at/{j}");
                spots.push((path, p.visibility, p.evolution));
            }
        }
        if let Some(p) = &d.annotations_at {
            spots.push(("/annotations_at".into(), p.visibility, p.evolution));
        }
        for (i, f) in d.forces.iter().enumerate() {
            self.label(&format!("/forces/{i}/text"), &f.text)?;
            spots.push((format!("/forces/{i}"), f.visibility, f.evolution));
        }
        for (path, v, e) in spots {
            place(self, &path, "visibility", v);
            place(self, &path, "evolution", e);
        }
        Ok(())
    }

    fn railroad(&mut self, d: &crate::model::Railroad) -> Result<()> {
        use crate::model::TrackType;
        let mut count = d.rules.len();
        Limits::check("the number of rules", count, self.limits.max_nodes)?;
        let mut todo: Vec<(&crate::model::Track, String, usize)> = Vec::new();
        for (i, r) in d.rules.iter().enumerate() {
            let path = format!("/rules/{i}");
            self.id(&format!("{path}/name"), &r.name);
            for (j, t) in r.items.iter().enumerate() {
                todo.push((t, format!("{path}/items/{j}"), 1));
            }
            while let Some((t, path, depth)) = todo.pop() {
                count += 1;
                Limits::check("the number of parts", count, self.limits.max_nodes)?;
                Limits::check("the nesting of parts", depth, self.limits.max_depth)?;
                self.opt_label(&format!("{path}/text"), t.text.as_ref())?;
                let leaf = matches!(
                    t.kind,
                    TrackType::Terminal | TrackType::Nonterminal | TrackType::Special
                );
                if leaf && t.text.is_none() {
                    let m = format!("a {} has a text", t.kind.as_str());
                    self.problem(format!("{path}/text"), m, None);
                }
                // A sequence without parts is a way past the others.
                if t.kind != TrackType::Sequence && leaf != t.items.is_empty() {
                    let m = if leaf {
                        format!("a {} has no parts", t.kind.as_str())
                    } else {
                        format!("a {} needs at least one part", t.kind.as_str())
                    };
                    self.problem(format!("{path}/items"), m, None);
                }
                if t.kind != TrackType::Repeat && (t.min.is_some() || t.max.is_some()) {
                    self.problem(path.clone(), "only a repeat has min and max".into(), None);
                }
                if t.max.is_some_and(|m| m == 0 || m < t.min.unwrap_or(1)) {
                    self.problem(
                        format!("{path}/max"),
                        "the most is at least 1 and not below min".into(),
                        None,
                    );
                }
                for (j, t) in t.items.iter().enumerate() {
                    todo.push((t, format!("{path}/items/{j}"), depth + 1));
                }
            }
        }
        Ok(())
    }

    fn swimlane(&mut self, f: &Flowchart) -> Result<()> {
        self.flowchart(f)
    }

    fn agentflow(&mut self, d: &crate::model::AgentFlow) -> Result<()> {
        Limits::check(
            "the number of nodes and flows",
            d.nodes.len() + d.flows.len(),
            self.limits.max_nodes,
        )?;
        let before = self.problems.len();
        self.flowchart(&d.chart())?;
        for p in &mut self.problems[before..] {
            if let Some(rest) = p.path.strip_prefix("/subgraphs/") {
                p.path = format!("/flows/{rest}");
                p.message = p.message.replace("subgraph", "flow");
            }
        }
        Ok(())
    }

    fn data(&mut self, d: &crate::model::DataTree) -> Result<()> {
        use crate::data::{Data, read_path};
        let l = self.limits;
        Limits::check("the nesting of the data", d.data.depth(), l.max_depth)?;
        Limits::check("the number of entries", d.entries.len(), l.max_nodes)?;
        Limits::check("the number of classes", d.classes.len(), l.max_nodes)?;
        let (mut lists, mut values) = (0, 0);
        let mut todo = vec![&d.data];
        while let Some(v) = todo.pop() {
            values += 1;
            Limits::check(
                "the number of values",
                values,
                l.max_nodes.saturating_mul(10),
            )?;
            match v {
                Data::Text(t) => self.label("/data", t)?,
                Data::List(a) => todo.extend(a),
                Data::Object(o) => {
                    for (k, v) in o {
                        self.label("/data", k)?;
                        todo.push(v);
                    }
                }
                _ => {}
            }
            lists += usize::from(v.parts().is_some_and(|n| n > 0));
            Limits::check("the number of lists and objects", lists, l.max_nodes)?;
        }
        for (i, e) in d.entries.iter().enumerate() {
            let path = format!("/entries/{i}");
            self.label(&format!("{path}/path"), &e.path)?;
            let steps = read_path(&e.path).filter(|(_, rest)| rest.trim().is_empty());
            let at = steps.as_ref().and_then(|(s, _)| d.data.find(s));
            if steps.is_none() {
                self.problem(
                    format!("{path}/path"),
                    format!("cannot read the path \"{}\"", short(&e.path)),
                    Some("write it like jobs.build, regions[0], [\"a key\"] or $".into()),
                );
            } else if at.is_none() {
                self.problem(
                    format!("{path}/path"),
                    format!("there is nothing at \"{}\" in the data", short(&e.path)),
                    Some("a path names the keys from the outside in: jobs.build.steps[0]".into()),
                );
            }
            Limits::check("the number of classes of one entry", e.classes.len(), 32)?;
            for (j, class) in e.classes.iter().enumerate() {
                self.id(&format!("{path}/classes/{j}"), class);
            }
            self.style(&format!("{path}/style"), &e.style);
        }
        for (name, st) in &d.classes {
            self.id(&format!("/classes/{name}"), name);
            self.style(&format!("/classes/{name}"), st);
        }
        Ok(())
    }

    fn usecase(&mut self, d: &crate::model::UseCases) -> Result<()> {
        use crate::model::{ActorType, UseCaseShape, UseRelationType as Rel};
        #[derive(Clone, Copy, PartialEq)]
        enum Is {
            Actor,
            UseCase,
            Boundary,
            Table,
        }
        let l = self.limits;
        Limits::check(
            "the number of actors, use cases, boundaries, tables and notes",
            d.actors.len() + d.usecases.len() + d.boundaries.len() + d.tables.len() + d.notes.len(),
            l.max_nodes,
        )?;
        Limits::check("the number of relations", d.relations.len(), l.max_edges)?;
        Limits::check("the number of classes", d.classes.len(), l.max_nodes)?;
        let mut kinds: HashMap<&str, Is> = HashMap::new();
        let things = d
            .actors
            .iter()
            .enumerate()
            .map(|(i, a)| {
                (
                    format!("/actors/{i}"),
                    &a.id,
                    Is::Actor,
                    &a.classes,
                    &a.style,
                )
            })
            .chain(d.usecases.iter().enumerate().map(|(i, u)| {
                (
                    format!("/usecases/{i}"),
                    &u.id,
                    Is::UseCase,
                    &u.classes,
                    &u.style,
                )
            }))
            .chain(d.boundaries.iter().enumerate().map(|(i, b)| {
                (
                    format!("/boundaries/{i}"),
                    &b.id,
                    Is::Boundary,
                    &b.classes,
                    &b.style,
                )
            }))
            .chain(d.tables.iter().enumerate().map(|(i, t)| {
                (
                    format!("/tables/{i}"),
                    &t.id,
                    Is::Table,
                    &t.classes,
                    &t.style,
                )
            }));
        for (path, id, is, classes, style) in things {
            self.id(&format!("{path}/id"), id);
            if kinds.insert(id, is).is_some() {
                self.problem(
                    format!("{path}/id"),
                    format!("the name \"{}\" is used twice", short(id)),
                    None,
                );
            }
            Limits::check("the number of classes of one thing", classes.len(), 32)?;
            for (j, class) in classes.iter().enumerate() {
                self.id(&format!("{path}/classes/{j}"), class);
            }
            self.style(&format!("{path}/style"), style);
        }
        for (i, a) in d.actors.iter().enumerate() {
            let path = format!("/actors/{i}");
            self.opt_label(&format!("{path}/label"), a.label.as_ref())?;
            self.opt_label(&format!("{path}/stereotype"), a.stereotype.as_ref())?;
            self.opt_label(&format!("{path}/icon"), a.icon.as_ref())?;
            if a.icon.is_some() && (a.kind != ActorType::Normal || a.business) {
                self.problem(
                    format!("{path}/icon"),
                    "an actor with a picture has no other type and no business slash".into(),
                    Some("take icon, or type and business, away".into()),
                );
            } else if a.business && a.kind == ActorType::Awesome {
                self.problem(
                    format!("{path}/business"),
                    "an awesome actor has no business slash".into(),
                    Some("use the type normal or hollow".into()),
                );
            }
        }
        for (i, u) in d.usecases.iter().enumerate() {
            let path = format!("/usecases/{i}");
            self.opt_label(&format!("{path}/label"), u.label.as_ref())?;
            self.opt_label(&format!("{path}/stereotype"), u.stereotype.as_ref())?;
            if u.business && u.shape == UseCaseShape::Rect {
                self.problem(
                    format!("{path}/business"),
                    "only an ellipse has the business slash".into(),
                    None,
                );
            }
        }
        let known: HashSet<&str> = kinds.keys().copied().collect();
        let mut held: HashSet<&str> = HashSet::new();
        for (i, b) in d.boundaries.iter().enumerate() {
            let path = format!("/boundaries/{i}");
            self.opt_label(&format!("{path}/label"), b.label.as_ref())?;
            Limits::check(
                "the number of members of a boundary",
                b.members.len(),
                l.max_nodes,
            )?;
            for (j, m) in b.members.iter().enumerate() {
                let path = format!("{path}/members/{j}");
                match kinds.get(m.as_str()) {
                    None => self.unknown(path, "actor or use case", m, &known),
                    Some(Is::Actor | Is::UseCase) if held.insert(m) => {}
                    Some(Is::Actor | Is::UseCase) => self.problem(
                        path,
                        format!("\"{}\" is in a boundary already", short(m)),
                        Some("an actor or a use case is in one boundary at most".into()),
                    ),
                    Some(_) => self.problem(
                        path,
                        format!("\"{}\" is not an actor or a use case", short(m)),
                        Some("a boundary holds actors and use cases".into()),
                    ),
                }
            }
        }
        let mut values = 0;
        for (i, t) in d.tables.iter().enumerate() {
            let path = format!("/tables/{i}/data");
            if !matches!(t.data, crate::data::Data::Object(_)) {
                self.problem(
                    path.clone(),
                    "the data of a table is an object".into(),
                    None,
                );
            }
            Limits::check("the nesting of the data", t.data.depth(), l.max_depth)?;
            let mut todo = vec![&t.data];
            while let Some(v) = todo.pop() {
                values += 1;
                Limits::check(
                    "the number of values",
                    values,
                    l.max_nodes.saturating_mul(10),
                )?;
                match v {
                    crate::data::Data::Text(t) => self.label(&path, t)?,
                    crate::data::Data::List(a) => todo.extend(a),
                    crate::data::Data::Object(o) => {
                        for (k, v) in o {
                            self.label(&path, k)?;
                            todo.push(v);
                        }
                    }
                    _ => {}
                }
            }
        }
        for (i, n) in d.notes.iter().enumerate() {
            self.label(&format!("/notes/{i}/text"), &n.text)?;
            match kinds.get(n.target.as_str()) {
                Some(Is::Actor | Is::UseCase) => {}
                Some(_) => self.problem(
                    format!("/notes/{i}/for"),
                    "a note hangs on an actor or a use case".into(),
                    None,
                ),
                None => self.unknown(
                    format!("/notes/{i}/for"),
                    "actor or use case",
                    &n.target,
                    &known,
                ),
            }
        }
        let mut names: HashSet<&str> = HashSet::new();
        for (i, r) in d.relations.iter().enumerate() {
            let path = format!("/relations/{i}");
            if let Some(id) = &r.id {
                self.id(&format!("{path}/id"), id);
                if known.contains(id.as_str()) || !names.insert(id) {
                    self.problem(
                        format!("{path}/id"),
                        format!("the name \"{}\" is used twice", short(id)),
                        None,
                    );
                }
            }
            self.opt_label(&format!("{path}/label"), r.label.as_ref())?;
            Limits::check("the number of classes of one thing", r.classes.len(), 32)?;
            for (j, class) in r.classes.iter().enumerate() {
                self.id(&format!("{path}/classes/{j}"), class);
            }
            self.style(&format!("{path}/style"), &r.style);
            if !(1..=20).contains(&r.length) {
                self.problem(
                    format!("{path}/length"),
                    "a length is a number from 1 to 20".into(),
                    None,
                );
            }
            let mut ends = [None, None];
            for (end, (field, name)) in ends.iter_mut().zip([("from", &r.from), ("to", &r.to)]) {
                *end = kinds.get(name.as_str()).copied();
                match end {
                    None => self.unknown(
                        format!("{path}/{field}"),
                        "actor, use case or table",
                        name,
                        &known,
                    ),
                    Some(Is::Boundary) => {
                        self.problem(
                            format!("{path}/{field}"),
                            format!("\"{}\" is a boundary", short(name)),
                            Some("a relation joins actors, use cases and tables".into()),
                        );
                        *end = None;
                    }
                    Some(_) => {}
                }
            }
            let [Some(a), Some(b)] = ends else { continue };
            let wrong = match r.kind {
                Rel::Association => None,
                Rel::Include | Rel::Extend => (a != Is::UseCase || b != Is::UseCase)
                    .then(|| format!("\"{}\" joins two use cases", r.kind.as_str())),
                Rel::Generalization => (a != b || a == Is::Table)
                    .then(|| "a generalization joins two actors or two use cases".to_string()),
            };
            if let Some(m) = wrong {
                self.problem(path.clone(), m, None);
            }
            if r.kind != Rel::Association
                && (r.label.is_some()
                    || r.arrow_start != ArrowHead::None
                    || r.arrow_end != ArrowHead::None)
            {
                self.problem(
                    path,
                    format!(
                        "\"{}\" has a label and an arrow of its own",
                        r.kind.as_str()
                    ),
                    Some("only an association takes label, arrow_start and arrow_end".into()),
                );
            }
        }
        for (name, st) in &d.classes {
            self.id(&format!("/classes/{name}"), name);
            self.style(&format!("/classes/{name}"), st);
        }
        Ok(())
    }

    /// Checks the names of the classes of one thing of a C4 diagram.
    fn c4_classes(&mut self, path: &str, classes: &[String]) -> Result<()> {
        Limits::check("the number of classes of one thing", classes.len(), 32)?;
        for (j, class) in classes.iter().enumerate() {
            self.id(&format!("{path}/classes/{j}"), class);
        }
        Ok(())
    }

    fn c4(&mut self, d: &crate::model::C4) -> Result<()> {
        let l = self.limits;
        Limits::check(
            "the number of elements and boundaries",
            d.elements.len() + d.boundaries.len(),
            l.max_nodes,
        )?;
        Limits::check("the number of relations", d.relations.len(), l.max_edges)?;
        Limits::check("the number of classes", d.classes.len(), l.max_nodes)?;
        self.opt_label("/legend_title", d.legend_title.as_ref())?;
        for (name, class) in &d.classes {
            let path = format!("/classes/{name}");
            self.id(&path, name);
            self.style(&path, &class.style());
            for (key, text) in [
                ("icon", &class.icon),
                ("technology", &class.technology),
                ("legend", &class.legend),
                ("legend_icon", &class.legend_icon),
            ] {
                self.opt_label(&format!("{path}/{key}"), text.as_ref())?;
            }
        }
        for (key, n) in [
            ("columns", d.columns),
            ("boundary_columns", d.boundary_columns),
        ] {
            if n.is_some_and(|n| !(1..=1000).contains(&n)) {
                self.problem(
                    format!("/{key}"),
                    format!("\"{key}\" is a number from 1 to 1000"),
                    None,
                );
            }
        }
        let mut names: HashSet<&str> = HashSet::new();
        for (i, e) in d.elements.iter().enumerate() {
            let path = format!("/elements/{i}");
            self.id(&format!("{path}/id"), &e.id);
            if !names.insert(&e.id) {
                self.problem(
                    path.clone(),
                    format!("the name \"{}\" is used twice", short(&e.id)),
                    None,
                );
            }
            for (key, text) in [
                ("label", &e.label),
                ("technology", &e.technology),
                ("description", &e.description),
                ("icon", &e.icon),
                ("link", &e.link),
                ("legend", &e.legend),
                ("legend_icon", &e.legend_icon),
            ] {
                self.opt_label(&format!("{path}/{key}"), text.as_ref())?;
            }
            self.c4_classes(&path, &e.classes)?;
            self.style(&format!("{path}/style"), &e.style);
        }
        for (i, b) in d.boundaries.iter().enumerate() {
            let path = format!("/boundaries/{i}");
            self.id(&format!("{path}/id"), &b.id);
            if !names.insert(&b.id) {
                self.problem(
                    path.clone(),
                    format!("the name \"{}\" is used twice", short(&b.id)),
                    None,
                );
            }
            for (key, text) in [
                ("label", &b.label),
                ("type", &b.ty),
                ("description", &b.description),
                ("icon", &b.icon),
                ("link", &b.link),
                ("legend", &b.legend),
                ("legend_icon", &b.legend_icon),
            ] {
                self.opt_label(&format!("{path}/{key}"), text.as_ref())?;
            }
            if matches!(
                b.shape,
                crate::model::C4Shape::Db | crate::model::C4Shape::Queue
            ) {
                self.problem(
                    format!("{path}/shape"),
                    format!("a boundary cannot have the shape \"{}\"", b.shape.as_str()),
                    Some("one of box, rounded, octagon".into()),
                );
            }
            self.c4_classes(&path, &b.classes)?;
            self.style(&format!("{path}/style"), &b.style);
        }
        for (i, r) in d.relations.iter().enumerate() {
            let path = format!("/relations/{i}");
            for (field, name) in [("from", &r.from), ("to", &r.to)] {
                if !names.contains(name.as_str()) {
                    self.unknown(
                        format!("{path}/{field}"),
                        "element or boundary",
                        name,
                        &names,
                    );
                }
            }
            for (key, text) in [
                ("label", &r.label),
                ("technology", &r.technology),
                ("description", &r.description),
                ("icon", &r.icon),
                ("link", &r.link),
                ("legend", &r.legend),
                ("legend_icon", &r.legend_icon),
            ] {
                self.opt_label(&format!("{path}/{key}"), text.as_ref())?;
            }
            self.c4_classes(&path, &r.classes)?;
            if r.offset
                .is_some_and(|o| !o.iter().all(|v| v.abs() <= MAX_C4_OFFSET))
            {
                self.problem(
                    format!("{path}/offset"),
                    format!("an offset is two numbers from -{MAX_C4_OFFSET} to {MAX_C4_OFFSET}"),
                    Some("write it like [10, -20]: to the right and down".into()),
                );
            }
            self.style(&format!("{path}/style"), &r.style);
        }
        let groups: Vec<(&str, &[String])> = d
            .boundaries
            .iter()
            .map(|b| (b.id.as_str(), b.members.as_slice()))
            .collect();
        let links: Vec<(&str, &str)> = d
            .relations
            .iter()
            .map(|r| (r.from.as_str(), r.to.as_str()))
            .collect();
        let words = Nesting {
            groups: "boundaries",
            group: "boundary",
            member: "element or boundary",
            links: "relations",
            link: "a relation",
        };
        self.nesting(&words, &groups, &links, &names)
    }

    fn events(
        &mut self,
        path: &str,
        events: &[SeqEvent],
        names: &HashSet<&str>,
        depth: usize,
        count: &mut usize,
    ) -> Result<()> {
        Limits::check("the nesting of blocks", depth, self.limits.max_depth)?;
        for (i, ev) in events.iter().enumerate() {
            *count += 1;
            Limits::check(
                "the number of messages, notes and blocks",
                *count,
                self.limits.max_edges,
            )?;
            let here = format!("{path}/{i}");
            let who = |c: &mut Self, field: &str, name: &str| {
                if !names.contains(name) {
                    c.unknown(format!("{here}/{field}"), "participant", name, names);
                }
            };
            match ev {
                SeqEvent::Message { from, to, text, .. } => {
                    who(self, "from", from);
                    who(self, "to", to);
                    self.label(&here, text)?;
                }
                SeqEvent::Note {
                    position,
                    participants,
                    text,
                    ..
                } => {
                    let ok = match position {
                        NotePosition::Over => (1..=2).contains(&participants.len()),
                        _ => participants.len() == 1,
                    };
                    if !ok {
                        self.problem(
                            format!("{here}/participants"),
                            "a note names one participant, or two when it is over them".into(),
                            None,
                        );
                    }
                    for (j, p) in participants.iter().enumerate() {
                        who(self, &format!("participants/{j}"), p);
                    }
                    self.label(&here, text)?;
                }
                SeqEvent::Activate { participant }
                | SeqEvent::Deactivate { participant }
                | SeqEvent::Create { participant }
                | SeqEvent::Destroy { participant } => who(self, "participant", participant),
                SeqEvent::Block { sections, .. } => {
                    if sections.is_empty() {
                        self.problem(
                            format!("{here}/sections"),
                            "a block has at least one section".into(),
                            None,
                        );
                    }
                    Limits::check("the number of sections of a block", sections.len(), 256)?;
                    for (j, s) in sections.iter().enumerate() {
                        self.label(&here, &s.label)?;
                        self.events(
                            &format!("{here}/sections/{j}/events"),
                            &s.events,
                            names,
                            depth + 1,
                            count,
                        )?;
                    }
                }
                SeqEvent::Autonumber { step, .. } => {
                    if *step == Some(0) {
                        self.problem(
                            format!("{here}/step"),
                            "the step of the numbering must not be 0".into(),
                            None,
                        );
                    }
                }
            }
        }
        Ok(())
    }

    fn sequence(&mut self, s: &Sequence) -> Result<()> {
        Limits::check(
            "the number of participants",
            s.participants.len(),
            self.limits.max_nodes,
        )?;
        Limits::check("the number of boxes", s.boxes.len(), self.limits.max_nodes)?;
        let mut names: HashSet<&str> = HashSet::new();
        for (i, p) in s.participants.iter().enumerate() {
            self.id(&format!("/participants/{i}/id"), &p.id);
            if !names.insert(&p.id) {
                self.problem(
                    format!("/participants/{i}/id"),
                    format!("the name \"{}\" is used twice", short(&p.id)),
                    None,
                );
            }
            self.opt_label(&format!("/participants/{i}/label"), p.label.as_ref())?;
            self.opt_link(&format!("/participants/{i}/link"), p.link.as_ref())?;
            self.opt_label(&format!("/participants/{i}/icon"), p.icon.as_ref())?;
            if p.width.is_some_and(|w| !(0.0..=2000.0).contains(&w)) {
                self.problem(
                    format!("/participants/{i}/width"),
                    "a width is a number from 0 to 2000".into(),
                    None,
                );
            }
            Limits::check(
                "the number of links of a participant",
                p.menu.len(),
                MAX_MENU,
            )?;
            for (j, m) in p.menu.iter().enumerate() {
                self.label(&format!("/participants/{i}/menu/{j}/label"), &m.label)?;
                self.length(&format!("/participants/{i}/menu/{j}/link"), &m.link)?;
            }
        }
        let order: HashMap<&str, usize> = s
            .participants
            .iter()
            .enumerate()
            .map(|(i, p)| (p.id.as_str(), i))
            .collect();
        let mut boxed: HashSet<&str> = HashSet::new();
        for (i, b) in s.boxes.iter().enumerate() {
            self.opt_label(&format!("/boxes/{i}/label"), b.label.as_ref())?;
            Limits::check(
                "the number of participants in a box",
                b.participants.len(),
                self.limits.max_nodes,
            )?;
            let mut places = Vec::new();
            for (j, p) in b.participants.iter().enumerate() {
                match order.get(p.as_str()) {
                    None => self.unknown(
                        format!("/boxes/{i}/participants/{j}"),
                        "participant",
                        p,
                        &names,
                    ),
                    Some(&at) => {
                        places.push(at);
                        if !boxed.insert(p) {
                            self.problem(
                                format!("/boxes/{i}/participants/{j}"),
                                format!("\"{}\" is in more than one box", short(p)),
                                None,
                            );
                        }
                    }
                }
            }
            places.sort_unstable();
            if places.windows(2).any(|w| w[1] != w[0] + 1) {
                self.problem(
                    format!("/boxes/{i}/participants"),
                    "the participants of a box must follow one another in the list of participants"
                        .into(),
                    None,
                );
            }
        }
        let mut count = 0;
        self.events("/events", &s.events, &names, 1, &mut count)
    }

    fn er(&mut self, e: &Er) -> Result<()> {
        Limits::check(
            "the number of entities",
            e.entities.len() + e.subgraphs.len(),
            self.limits.max_nodes,
        )?;
        Limits::check(
            "the number of relationships",
            e.relationships.len(),
            self.limits.max_edges,
        )?;
        Limits::check(
            "the number of classes",
            e.classes.len(),
            self.limits.max_nodes,
        )?;
        let mut names: HashSet<&str> = HashSet::new();
        let mut rows = 0usize;
        for (i, en) in e.entities.iter().enumerate() {
            self.id(&format!("/entities/{i}/id"), &en.id);
            if !names.insert(&en.id) {
                self.problem(
                    format!("/entities/{i}/id"),
                    format!("the name \"{}\" is used twice", short(&en.id)),
                    None,
                );
            }
            self.opt_label(&format!("/entities/{i}/label"), en.label.as_ref())?;
            self.style(&format!("/entities/{i}/style"), &en.style);
            Limits::check("the number of classes of an entity", en.classes.len(), 32)?;
            rows += en.attributes.len();
            Limits::check(
                "the number of attributes",
                rows,
                self.limits.max_nodes.saturating_mul(10),
            )?;
            for (j, a) in en.attributes.iter().enumerate() {
                let p = format!("/entities/{i}/attributes/{j}");
                self.label(&p, &a.ty)?;
                self.label(&p, &a.name)?;
                self.opt_label(&p, a.comment.as_ref())?;
                Limits::check("the number of keys of an attribute", a.keys.len(), 3)?;
            }
        }
        for (i, s) in e.subgraphs.iter().enumerate() {
            self.id(&format!("/subgraphs/{i}/id"), &s.id);
            if !names.insert(&s.id) {
                self.problem(
                    format!("/subgraphs/{i}/id"),
                    format!("the name \"{}\" is used twice", short(&s.id)),
                    None,
                );
            }
            self.opt_label(&format!("/subgraphs/{i}/label"), s.label.as_ref())?;
            self.style(&format!("/subgraphs/{i}/style"), &s.style);
            Limits::check("the number of classes of a subgraph", s.classes.len(), 32)?;
        }
        for (i, r) in e.relationships.iter().enumerate() {
            for (field, name) in [("from", &r.from), ("to", &r.to)] {
                if !names.contains(name.as_str()) {
                    self.unknown(
                        format!("/relationships/{i}/{field}"),
                        "entity",
                        name,
                        &names,
                    );
                }
            }
            self.label(&format!("/relationships/{i}/label"), &r.label)?;
        }
        let groups: Vec<(&str, &[String])> = (e.subgraphs.iter())
            .map(|s| (s.id.as_str(), s.members.as_slice()))
            .collect();
        let links: Vec<(&str, &str)> = (e.relationships.iter())
            .map(|r| (r.from.as_str(), r.to.as_str()))
            .collect();
        let words = Nesting {
            groups: "subgraphs",
            group: "subgraph",
            member: "entity or subgraph",
            links: "relationships",
            link: "a relationship",
        };
        self.nesting(&words, &groups, &links, &names)?;
        for (name, st) in &e.classes {
            self.id(&format!("/classes/{name}"), name);
            self.style(&format!("/classes/{name}"), st);
        }
        Ok(())
    }

    fn class(&mut self, d: &ClassDiagram) -> Result<()> {
        let l = self.limits;
        Limits::check("the number of classes", d.classes.len(), l.max_nodes)?;
        Limits::check("the number of relations", d.relations.len(), l.max_edges)?;
        Limits::check("the number of notes", d.notes.len(), l.max_nodes)?;
        Limits::check("the number of namespaces", d.namespaces.len(), l.max_nodes)?;
        Limits::check(
            "the number of style classes",
            d.css_classes.len(),
            l.max_nodes,
        )?;
        let mut names: HashSet<&str> = HashSet::new();
        let mut members = 0usize;
        for (i, c) in d.classes.iter().enumerate() {
            let p = format!("/classes/{i}");
            self.id(&format!("{p}/id"), &c.id);
            if !names.insert(&c.id) {
                self.problem(
                    format!("{p}/id"),
                    format!("the name \"{}\" is used twice", short(&c.id)),
                    None,
                );
            }
            self.opt_label(&format!("{p}/label"), c.label.as_ref())?;
            self.opt_label(&format!("{p}/generic"), c.generic.as_ref())?;
            self.opt_label(&format!("{p}/tooltip"), c.tooltip.as_ref())?;
            self.opt_link(&format!("{p}/link"), c.link.as_ref())?;
            self.style(&format!("{p}/style"), &c.style);
            Limits::check(
                "the number of style classes of a class",
                c.css_classes.len(),
                32,
            )?;
            Limits::check(
                "the number of annotations of a class",
                c.annotations.len(),
                8,
            )?;
            for (j, a) in c.annotations.iter().enumerate() {
                self.label(&format!("{p}/annotations/{j}"), a)?;
            }
            members += c.members.len();
            Limits::check(
                "the number of members",
                members,
                l.max_nodes.saturating_mul(10),
            )?;
            for (j, m) in c.members.iter().enumerate() {
                let p = format!("{p}/members/{j}");
                self.label(&format!("{p}/text"), &m.text)?;
                self.opt_label(&format!("{p}/returns"), m.returns.as_ref())?;
                if m.text.trim().is_empty() {
                    self.problem(
                        format!("{p}/text"),
                        "a member must not be empty".into(),
                        Some("write it like \"owner: String\" or \"deposit(amount)\"".into()),
                    );
                }
            }
        }
        let mut spaces: HashSet<&str> = HashSet::new();
        for (i, ns) in d.namespaces.iter().enumerate() {
            let p = format!("/namespaces/{i}");
            self.id(&format!("{p}/id"), &ns.id);
            if names.contains(ns.id.as_str()) || !spaces.insert(&ns.id) {
                self.problem(
                    format!("{p}/id"),
                    format!("the name \"{}\" is used twice", short(&ns.id)),
                    Some("classes and namespaces share their names".into()),
                );
            }
            self.opt_label(&format!("{p}/label"), ns.label.as_ref())?;
            Limits::check(
                "the number of members of a namespace",
                ns.members.len(),
                l.max_nodes,
            )?;
        }
        for (i, r) in d.relations.iter().enumerate() {
            for (field, name) in [("from", &r.from), ("to", &r.to)] {
                if !names.contains(name.as_str()) {
                    self.unknown(format!("/relations/{i}/{field}"), "class", name, &names);
                }
            }
            self.label(&format!("/relations/{i}/label"), &r.label)?;
            self.label(&format!("/relations/{i}/from_label"), &r.from_label)?;
            self.label(&format!("/relations/{i}/to_label"), &r.to_label)?;
        }
        for (i, n) in d.notes.iter().enumerate() {
            self.label(&format!("/notes/{i}/text"), &n.text)?;
            if n.text.trim().is_empty() {
                self.problem(
                    format!("/notes/{i}/text"),
                    "a note needs a text".into(),
                    None,
                );
            }
            if let Some(t) = &n.target
                && !names.contains(t.as_str())
            {
                self.unknown(format!("/notes/{i}/for"), "class", t, &names);
            }
        }
        for (name, st) in &d.css_classes {
            self.id(&format!("/css_classes/{name}"), name);
            self.style(&format!("/css_classes/{name}"), st);
        }
        // Every class and namespace is in at most one namespace, and no
        // namespace is inside itself.
        let index: HashMap<&str, usize> = d
            .namespaces
            .iter()
            .enumerate()
            .map(|(i, ns)| (ns.id.as_str(), i))
            .collect();
        let mut parent: HashMap<&str, usize> = HashMap::new();
        let mut known = names.clone();
        known.extend(spaces.iter().copied());
        for (i, ns) in d.namespaces.iter().enumerate() {
            let mut seen: HashSet<&str> = HashSet::new();
            for (j, m) in ns.members.iter().enumerate() {
                let p = format!("/namespaces/{i}/members/{j}");
                if !seen.insert(m.as_str()) {
                    self.problem(
                        p,
                        format!("\"{}\" is named twice in this namespace", short(m)),
                        None,
                    );
                } else if !known.contains(m.as_str()) {
                    self.unknown(p, "class or namespace", m, &known);
                } else if m == &ns.id {
                    self.problem(p, "a namespace cannot be a member of itself".into(), None);
                } else if let Some(prev) = parent.insert(m, i)
                    && prev != i
                {
                    self.problem(
                        p,
                        format!(
                            "\"{}\" is already in namespace \"{}\"",
                            short(m),
                            short(&d.namespaces[prev].id)
                        ),
                        Some("a class is in one namespace at most".into()),
                    );
                }
            }
        }
        for (i, ns) in d.namespaces.iter().enumerate() {
            let mut depth = 1;
            let mut cur = ns.id.as_str();
            while let Some(&p) = parent.get(cur) {
                depth += 1;
                if depth > d.namespaces.len() + 1 {
                    self.problem(
                        format!("/namespaces/{i}"),
                        "namespaces contain one another in a ring".into(),
                        None,
                    );
                    break;
                }
                cur = d.namespaces[p].id.as_str();
                if !index.contains_key(cur) {
                    break;
                }
            }
            if depth <= d.namespaces.len() + 1 {
                Limits::check("the nesting of namespaces", depth, l.max_depth)?;
            }
        }
        Ok(())
    }

    fn state(&mut self, d: &StateDiagram) -> Result<()> {
        let l = self.limits;
        Limits::check("the number of states", d.states.len(), l.max_nodes)?;
        Limits::check(
            "the number of transitions",
            d.transitions.len(),
            l.max_edges,
        )?;
        Limits::check("the number of notes", d.notes.len(), l.max_nodes)?;
        Limits::check("the number of classes", d.classes.len(), l.max_nodes)?;
        let mut names: HashSet<&str> = HashSet::new();
        let mut index: HashMap<&str, usize> = HashMap::new();
        for (i, s) in d.states.iter().enumerate() {
            let p = format!("/states/{i}");
            self.id(&format!("{p}/id"), &s.id);
            if !names.insert(&s.id) {
                self.problem(
                    format!("{p}/id"),
                    format!("the name \"{}\" is used twice", short(&s.id)),
                    None,
                );
            }
            index.insert(&s.id, i);
            self.opt_label(&format!("{p}/label"), s.label.as_ref())?;
            self.style(&format!("{p}/style"), &s.style);
            Limits::check("the number of classes of a state", s.classes.len(), 32)?;
            self.embedded(&format!("{p}/diagram"), s.diagram.as_deref())?;
            if s.diagram.is_some() && (s.kind != StateKind::State || !s.members.is_empty()) {
                self.problem(
                    format!("{p}/diagram"),
                    "only a state of the kind \"state\" without members holds a diagram".into(),
                    None,
                );
            }
            Limits::check(
                "the number of members of a state",
                s.members.len(),
                l.max_nodes,
            )?;
            let frame = matches!(s.kind, StateKind::State | StateKind::Region);
            if !frame && !s.members.is_empty() {
                self.problem(
                    format!("{p}/members"),
                    format!(
                        "a state of the kind \"{}\" holds no other states",
                        s.kind.as_str()
                    ),
                    Some("only the kinds \"state\" and \"region\" have members".into()),
                );
            }
        }
        // Every state is in at most one other state, and none is inside
        // itself.
        let mut parent: HashMap<&str, usize> = HashMap::new();
        for (i, s) in d.states.iter().enumerate() {
            let mut seen: HashSet<&str> = HashSet::new();
            let mut regions = 0;
            for (j, m) in s.members.iter().enumerate() {
                let p = format!("/states/{i}/members/{j}");
                if index
                    .get(m.as_str())
                    .is_some_and(|&k| d.states[k].kind == StateKind::Region)
                {
                    regions += 1;
                    Limits::check(
                        "the number of regions of a state",
                        regions,
                        crate::parse::MAX_REGIONS,
                    )?;
                }
                if !seen.insert(m.as_str()) {
                    self.problem(
                        p,
                        format!("\"{}\" is named twice in this state", short(m)),
                        None,
                    );
                } else if !names.contains(m.as_str()) {
                    self.unknown(p, "state", m, &names);
                } else if m == &s.id {
                    self.problem(p, "a state cannot be a member of itself".into(), None);
                } else if let Some(prev) = parent.insert(m, i)
                    && prev != i
                {
                    self.problem(
                        p,
                        format!(
                            "\"{}\" is already in state \"{}\"",
                            short(m),
                            short(&d.states[prev].id)
                        ),
                        Some("a state is inside one other state at most".into()),
                    );
                }
            }
        }
        for (i, s) in d.states.iter().enumerate() {
            let mut depth = 1;
            let mut cur = s.id.as_str();
            while let Some(&p) = parent.get(cur) {
                depth += 1;
                if depth > d.states.len() + 1 {
                    self.problem(
                        format!("/states/{i}"),
                        "states contain one another in a ring".into(),
                        None,
                    );
                    break;
                }
                cur = d.states[p].id.as_str();
            }
            if depth <= d.states.len() + 1 {
                Limits::check("the nesting of states", depth, l.max_depth)?;
            }
            // A region is a part of a state, so it must be inside one.
            if s.kind == StateKind::Region && s.members.is_empty() {
                self.problem(
                    format!("/states/{i}/members"),
                    "a region holds at least one state".into(),
                    None,
                );
            }
            if s.kind == StateKind::Region && !parent.contains_key(s.id.as_str()) {
                self.problem(
                    format!("/states/{i}/kind"),
                    "a region must be a member of a state".into(),
                    Some("name it in the \"members\" of the state it is a part of".into()),
                );
            }
        }
        let inside = |inner: &str, outer: &str| {
            let mut cur = inner;
            for _ in 0..=d.states.len() {
                match parent.get(cur) {
                    Some(&p) if d.states[p].id == outer => return true,
                    Some(&p) => cur = d.states[p].id.as_str(),
                    None => return false,
                }
            }
            false
        };
        for (i, t) in d.transitions.iter().enumerate() {
            let mut known = true;
            for (field, name) in [("from", &t.from), ("to", &t.to)] {
                if !names.contains(name.as_str()) {
                    self.unknown(format!("/transitions/{i}/{field}"), "state", name, &names);
                    known = false;
                }
            }
            self.label(&format!("/transitions/{i}/label"), &t.label)?;
            if known && (inside(&t.from, &t.to) || inside(&t.to, &t.from)) {
                self.problem(
                    format!("/transitions/{i}"),
                    format!(
                        "a transition cannot join \"{}\" and \"{}\": one is inside the other",
                        short(&t.from),
                        short(&t.to)
                    ),
                    Some(
                        "join the outer state with a state outside it, or two states inside it"
                            .into(),
                    ),
                );
            }
            if known
                && t.from == t.to
                && index
                    .get(t.from.as_str())
                    .is_some_and(|&k| !d.states[k].members.is_empty())
            {
                self.problem(
                    format!("/transitions/{i}"),
                    format!(
                        "a transition cannot join \"{}\" with itself, because it has states inside",
                        short(&t.from)
                    ),
                    Some("join a state inside it with itself".into()),
                );
            }
            if known
                && index
                    .get(t.to.as_str())
                    .is_some_and(|&k| d.states[k].kind == StateKind::Start)
            {
                self.problem(
                    format!("/transitions/{i}/to"),
                    "a transition cannot end at a start".into(),
                    Some("use a state of the kind \"end\"".into()),
                );
            }
            if known
                && index
                    .get(t.from.as_str())
                    .is_some_and(|&k| d.states[k].kind == StateKind::End)
            {
                self.problem(
                    format!("/transitions/{i}/from"),
                    "a transition cannot begin at an end".into(),
                    Some("use a state of the kind \"start\"".into()),
                );
            }
        }
        for (i, n) in d.notes.iter().enumerate() {
            self.label(&format!("/notes/{i}/text"), &n.text)?;
            if n.text.trim().is_empty() {
                self.problem(
                    format!("/notes/{i}/text"),
                    "a note needs a text".into(),
                    None,
                );
            }
            if !names.contains(n.target.as_str()) {
                self.unknown(format!("/notes/{i}/for"), "state", &n.target, &names);
            }
        }
        for (name, st) in &d.classes {
            self.id(&format!("/classes/{name}"), name);
            self.style(&format!("/classes/{name}"), st);
        }
        Ok(())
    }
}

impl Checker<'_> {
    fn pie(&mut self, d: &Pie) -> Result<()> {
        Limits::check(
            "the number of slices",
            d.slices.len(),
            self.limits.max_nodes,
        )?;
        for (i, s) in d.slices.iter().enumerate() {
            self.label(&format!("/slices/{i}/label"), &s.label)?;
            // Written so that a value that is not a number is refused too.
            if !(s.value >= 0.0 && s.value <= MAX_SLICE_VALUE) {
                self.problem(
                    format!("/slices/{i}/value"),
                    "the value of a slice is a number from 0 to 1e15".into(),
                    None,
                );
            }
        }
        Ok(())
    }
}

/// The most bits a packet diagram shows.
pub const MAX_PACKET_BITS: u64 = 65_536;

impl Checker<'_> {
    fn treemap(&mut self, t: &Treemap) -> Result<()> {
        Limits::check(
            "the number of classes",
            t.classes.len(),
            self.limits.max_nodes,
        )?;
        for (name, style) in &t.classes {
            self.id(&format!("/classes/{name}"), name);
            self.style(&format!("/classes/{name}"), style);
        }
        // Walked with a list of what is still to do, not by calling itself:
        // the nesting is checked before it can use up the stack.
        let mut count = 0usize;
        let mut todo: Vec<(&TreemapNode, String, usize)> = t
            .nodes
            .iter()
            .enumerate()
            .rev()
            .map(|(i, n)| (n, format!("/nodes/{i}"), 1))
            .collect();
        while let Some((node, path, depth)) = todo.pop() {
            Limits::check("the nesting of parts", depth, self.limits.max_depth)?;
            count += 1;
            Limits::check("the number of parts", count, self.limits.max_nodes)?;
            self.label(&format!("{path}/label"), &node.label)?;
            if node.label.trim().is_empty() {
                self.problem(format!("{path}/label"), "a part needs a name".into(), None);
            }
            Limits::check("the number of classes of a part", node.classes.len(), 32)?;
            for (j, class) in node.classes.iter().enumerate() {
                self.id(&format!("{path}/classes/{j}"), class);
            }
            match node.value {
                Some(_) if !node.children.is_empty() => self.problem(
                    format!("{path}/value"),
                    "a group has no value of its own: its size is the sum of its parts".into(),
                    Some("leave the value out, or the parts".into()),
                ),
                Some(v) if !(0.0..=MAX_SLICE_VALUE).contains(&v) => self.problem(
                    format!("{path}/value"),
                    "a value is a number from 0 to 1e15".into(),
                    None,
                ),
                _ => {}
            }
            for (i, child) in node.children.iter().enumerate().rev() {
                todo.push((child, format!("{path}/children/{i}"), depth + 1));
            }
        }
        Ok(())
    }

    fn requirement(&mut self, d: &crate::model::Requirements) -> Result<()> {
        let l = self.limits;
        Limits::check(
            "the number of requirements and elements",
            d.requirements.len() + d.elements.len(),
            l.max_nodes,
        )?;
        Limits::check("the number of relations", d.relations.len(), l.max_edges)?;
        Limits::check("the number of classes", d.classes.len(), l.max_nodes)?;
        let mut names: HashSet<&str> = HashSet::new();
        let boxes = d
            .requirements
            .iter()
            .enumerate()
            .map(|(i, r)| (format!("/requirements/{i}"), &r.id, &r.classes, &r.style))
            .chain(
                d.elements
                    .iter()
                    .enumerate()
                    .map(|(i, e)| (format!("/elements/{i}"), &e.id, &e.classes, &e.style)),
            );
        for (path, id, classes, style) in boxes {
            self.id(&format!("{path}/id"), id);
            if !names.insert(id) {
                self.problem(
                    path.clone(),
                    format!("the name \"{}\" is used twice", short(id)),
                    None,
                );
            }
            Limits::check("the number of classes of one box", classes.len(), 32)?;
            for (j, class) in classes.iter().enumerate() {
                self.id(&format!("{path}/classes/{j}"), class);
            }
            self.style(&format!("{path}/style"), style);
        }
        for (i, r) in d.requirements.iter().enumerate() {
            self.opt_label(&format!("/requirements/{i}/number"), r.number.as_ref())?;
            self.opt_label(&format!("/requirements/{i}/text"), r.text.as_ref())?;
        }
        for (i, e) in d.elements.iter().enumerate() {
            self.opt_label(&format!("/elements/{i}/type"), e.ty.as_ref())?;
            self.opt_label(&format!("/elements/{i}/doc_ref"), e.doc_ref.as_ref())?;
        }
        for (i, r) in d.relations.iter().enumerate() {
            for (field, name) in [("from", &r.from), ("to", &r.to)] {
                if !names.contains(name.as_str()) {
                    self.unknown(
                        format!("/relations/{i}/{field}"),
                        "requirement or element",
                        name,
                        &names,
                    );
                }
            }
        }
        for (name, st) in &d.classes {
            self.id(&format!("/classes/{name}"), name);
            self.style(&format!("/classes/{name}"), st);
        }
        Ok(())
    }

    fn gitgraph(
        &mut self,
        g: &crate::model::GitGraph,
        config: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<()> {
        use crate::model::GitAction;
        Limits::check(
            "the number of steps",
            g.actions.len(),
            self.limits.max_nodes,
        )?;
        if g.direction == Some(Direction::Rl) {
            self.problem(
                "/direction".into(),
                "a git graph runs LR, TB or BT".into(),
                None,
            );
        }
        for (i, action) in g.actions.iter().enumerate() {
            let path = format!("/actions/{i}");
            let (names, texts): (Vec<Named<'_, String>>, Vec<Named<'_, Option<String>>>) =
                match action {
                    GitAction::Commit {
                        id, message, tag, ..
                    } => (vec![], vec![("id", id), ("message", message), ("tag", tag)]),
                    GitAction::Branch { name, order } => {
                        if order.is_some_and(|o| !(0.0..=1e9).contains(&o)) {
                            self.problem(
                                format!("{path}/order"),
                                "an order is a number from 0 to 1e9".into(),
                                None,
                            );
                        }
                        (vec![("name", name)], vec![])
                    }
                    GitAction::Checkout { name } => (vec![("name", name)], vec![]),
                    GitAction::Merge { name, id, tag, .. } => {
                        (vec![("name", name)], vec![("id", id), ("tag", tag)])
                    }
                    GitAction::CherryPick {
                        commit,
                        parent,
                        tag,
                    } => (
                        vec![("commit", commit)],
                        vec![("parent", parent), ("tag", tag)],
                    ),
                };
            for (key, name) in names {
                self.id(&format!("{path}/{key}"), name);
            }
            for (key, text) in texts {
                if let Some(text) = text {
                    self.label(&format!("{path}/{key}"), text)?;
                    if key == "id" && text.trim().is_empty() {
                        self.problem(
                            format!("{path}/id"),
                            "a name must not be empty".into(),
                            None,
                        );
                    }
                }
            }
        }
        let (main, order) = crate::gitgraph::main_branch(config);
        let mut problems = Vec::new();
        crate::gitgraph::history(g, &main, order, &mut problems);
        for p in problems {
            if self.problems.len() < MAX_PROBLEMS {
                self.problems.push(p);
            }
        }
        Ok(())
    }

    fn mindmap(&mut self, m: &Mindmap) -> Result<()> {
        Limits::check(
            "the number of classes",
            m.classes.len(),
            self.limits.max_nodes,
        )?;
        for (name, style) in &m.classes {
            self.id(&format!("/classes/{name}"), name);
            self.style(&format!("/classes/{name}"), style);
        }
        // Walked with a list of what is still to do, not by calling itself.
        let mut count = 0usize;
        let mut todo: Vec<(&MindNode, String, usize)> =
            m.root.iter().map(|n| (n, "/root".to_string(), 1)).collect();
        while let Some((node, path, depth)) = todo.pop() {
            Limits::check("the nesting of nodes", depth, self.limits.max_depth)?;
            count += 1;
            Limits::check("the number of nodes", count, self.limits.max_nodes)?;
            self.label(&format!("{path}/label"), &node.label)?;
            if let Some(id) = &node.id {
                self.id(&format!("{path}/id"), id);
            }
            if let Some(icon) = &node.icon {
                self.id(&format!("{path}/icon"), icon);
            }
            Limits::check("the number of classes of a node", node.classes.len(), 32)?;
            for (j, class) in node.classes.iter().enumerate() {
                self.id(&format!("{path}/classes/{j}"), class);
            }
            for (i, child) in node.children.iter().enumerate().rev() {
                todo.push((child, format!("{path}/children/{i}"), depth + 1));
            }
        }
        Ok(())
    }

    fn sankey(&mut self, s: &Sankey) -> Result<()> {
        Limits::check("the number of flows", s.links.len(), self.limits.max_edges)?;
        let mut names: Vec<&str> = Vec::new();
        for (i, link) in s.links.iter().enumerate() {
            let path = format!("/links/{i}");
            for (end, name) in [("source", &link.source), ("target", &link.target)] {
                self.label(&format!("{path}/{end}"), name)?;
                if name.trim().is_empty() {
                    self.problem(
                        format!("{path}/{end}"),
                        "a name must not be empty".into(),
                        None,
                    );
                }
                names.push(name);
            }
            if link.source == link.target {
                self.problem(
                    path.clone(),
                    "a flow cannot run from a thing to itself".into(),
                    None,
                );
            }
            if !(0.0..=MAX_SLICE_VALUE).contains(&link.value) {
                self.problem(
                    format!("{path}/value"),
                    "a value is a number from 0 to 1e15".into(),
                    None,
                );
            }
        }
        names.sort_unstable();
        names.dedup();
        Limits::check("the number of things", names.len(), self.limits.max_nodes)?;
        // The flows must not run in a circle: things are taken away one by
        // one once nothing flows into them any more.
        let place: HashMap<&str, usize> = names.iter().enumerate().map(|(i, n)| (*n, i)).collect();
        let mut incoming = vec![0usize; names.len()];
        let mut out: Vec<Vec<usize>> = vec![Vec::new(); names.len()];
        let mut ends: Vec<(usize, usize, usize)> = Vec::new();
        for (i, link) in s.links.iter().enumerate() {
            let (Some(&a), Some(&b)) = (
                place.get(link.source.as_str()),
                place.get(link.target.as_str()),
            ) else {
                continue;
            };
            if a != b {
                incoming[b] += 1;
                out[a].push(b);
                ends.push((i, a, b));
            }
        }
        let mut free: Vec<usize> = (0..names.len()).filter(|&i| incoming[i] == 0).collect();
        while let Some(i) = free.pop() {
            for &b in &out[i] {
                incoming[b] -= 1;
                if incoming[b] == 0 {
                    free.push(b);
                }
            }
        }
        // Whatever is left has a flow into it from something else that is
        // left: going back along those leads into a circle.
        let mut back: HashMap<usize, (usize, usize)> = HashMap::new();
        for &(i, a, b) in &ends {
            if incoming[a] > 0 && incoming[b] > 0 {
                back.entry(b).or_insert((a, i));
            }
        }
        if let Some(mut at) = (0..names.len()).find(|i| back.contains_key(i)) {
            for _ in 0..names.len() {
                at = back.get(&at).map_or(at, |(a, _)| *a);
            }
            // Once around for the flow written last, which closes the
            // circle, and once more for the way from its end.
            let walk = |start: usize| {
                let (mut at, mut last, mut round) = (start, (0, start), vec![names[start]]);
                while let Some(&(a, i)) = back.get(&at) {
                    last = last.max((i, at));
                    round.push(names[a]);
                    at = a;
                    if at == start {
                        break;
                    }
                }
                (last, round)
            };
            let ((last, end), _) = walk(at);
            let (_, mut round) = walk(end);
            round.reverse();
            let mut way: Vec<String> = round
                .iter()
                .map(|n| n.chars().take(40).collect::<String>())
                .collect();
            if way.len() > 6 {
                way.splice(3..way.len() - 2, ["...".to_string()]);
            }
            self.problem(
                format!("/links/{last}"),
                format!("the flows run in a circle: {}", way.join(" -> ")),
                Some("a sankey diagram runs one way: take out the flow that leads back".into()),
            );
        }
        Ok(())
    }

    fn packet(&mut self, p: &Packet) -> Result<()> {
        Limits::check(
            "the number of fields",
            p.fields.len(),
            self.limits.max_nodes,
        )?;
        let mut total = 0u64;
        for (i, field) in p.fields.iter().enumerate() {
            self.label(&format!("/fields/{i}/label"), &field.label)?;
            if field.bits == 0 {
                self.problem(
                    format!("/fields/{i}/bits"),
                    "a field has at least one bit".into(),
                    None,
                );
            }
            total += u64::from(field.bits);
        }
        if total > MAX_PACKET_BITS {
            self.problem(
                "/fields".into(),
                format!("the packet has {total} bits; at most {MAX_PACKET_BITS} are drawn"),
                None,
            );
        }
        Ok(())
    }

    fn kanban(&mut self, k: &Kanban) -> Result<()> {
        Limits::check(
            "the number of columns",
            k.columns.len(),
            self.limits.max_nodes,
        )?;
        Limits::check(
            "the number of tasks",
            k.columns.iter().map(|c| c.tasks.len()).sum(),
            self.limits.max_nodes,
        )?;
        for (i, column) in k.columns.iter().enumerate() {
            let path = format!("/columns/{i}");
            self.label(&format!("{path}/label"), &column.label)?;
            if let Some(id) = &column.id {
                self.id(&format!("{path}/id"), id);
            }
            for (j, task) in column.tasks.iter().enumerate() {
                let path = format!("{path}/tasks/{j}");
                self.label(&format!("{path}/label"), &task.label)?;
                if let Some(id) = &task.id {
                    self.id(&format!("{path}/id"), id);
                }
                self.opt_label(&format!("{path}/ticket"), task.ticket.as_ref())?;
                self.opt_label(&format!("{path}/assigned"), task.assigned.as_ref())?;
            }
        }
        Ok(())
    }

    fn timeline(&mut self, t: &Timeline) -> Result<()> {
        Limits::check(
            "the number of sections",
            t.sections.len(),
            self.limits.max_nodes,
        )?;
        Limits::check(
            "the number of times and events",
            t.sections
                .iter()
                .flat_map(|s| &s.periods)
                .map(|p| 1 + p.events.len())
                .sum(),
            self.limits.max_nodes,
        )?;
        if matches!(t.direction, Some(Direction::Bt | Direction::Rl)) {
            self.problem(
                "/direction".into(),
                "a timeline runs to the right or downwards".into(),
                Some("write LR or TB".into()),
            );
        }
        for (i, section) in t.sections.iter().enumerate() {
            self.opt_label(&format!("/sections/{i}/label"), section.label.as_ref())?;
            for (j, period) in section.periods.iter().enumerate() {
                let path = format!("/sections/{i}/periods/{j}");
                self.label(&format!("{path}/label"), &period.label)?;
                for (k, event) in period.events.iter().enumerate() {
                    self.label(&format!("{path}/events/{k}"), event)?;
                }
            }
        }
        Ok(())
    }

    fn journey(&mut self, j: &Journey) -> Result<()> {
        Limits::check(
            "the number of sections",
            j.sections.len(),
            self.limits.max_nodes,
        )?;
        Limits::check(
            "the number of steps",
            j.sections.iter().map(|s| s.tasks.len()).sum(),
            self.limits.max_nodes,
        )?;
        let mut people: Vec<&str> = Vec::new();
        for (i, section) in j.sections.iter().enumerate() {
            self.opt_label(&format!("/sections/{i}/label"), section.label.as_ref())?;
            for (k, task) in section.tasks.iter().enumerate() {
                let path = format!("/sections/{i}/tasks/{k}");
                self.label(&format!("{path}/label"), &task.label)?;
                if !(0.0..=5.0).contains(&task.score) {
                    self.problem(
                        format!("{path}/score"),
                        "a score is a number from 0 to 5".into(),
                        Some("0 is the worst and 5 the best".into()),
                    );
                }
                Limits::check("the number of people of a step", task.actors.len(), 32)?;
                for (a, actor) in task.actors.iter().enumerate() {
                    self.label(&format!("{path}/actors/{a}"), actor)?;
                    if actor.trim().is_empty() {
                        self.problem(
                            format!("{path}/actors/{a}"),
                            "a name must not be empty".into(),
                            None,
                        );
                    }
                    people.push(actor);
                }
            }
        }
        people.sort_unstable();
        people.dedup();
        Limits::check("the number of people", people.len(), self.limits.max_nodes)?;
        Ok(())
    }

    fn quadrant(&mut self, q: &Quadrant) -> Result<()> {
        Limits::check(
            "the number of points",
            q.points.len(),
            self.limits.max_nodes,
        )?;
        Limits::check(
            "the number of classes",
            q.classes.len(),
            self.limits.max_nodes,
        )?;
        for (name, axis) in [("x_axis", &q.x_axis), ("y_axis", &q.y_axis)] {
            self.opt_label(&format!("/{name}/low"), axis.low.as_ref())?;
            self.opt_label(&format!("/{name}/high"), axis.high.as_ref())?;
        }
        for (name, text) in [
            ("top_right", &q.top_right),
            ("top_left", &q.top_left),
            ("bottom_left", &q.bottom_left),
            ("bottom_right", &q.bottom_right),
        ] {
            self.opt_label(&format!("/{name}"), text.as_ref())?;
        }
        let radius = |v: Option<f64>| v.is_some_and(|v| !(0.0..=200.0).contains(&v));
        for (name, class) in &q.classes {
            let path = format!("/classes/{name}");
            self.id(&path, name);
            if radius(class.radius) {
                self.problem(
                    format!("{path}/radius"),
                    "a radius is a number from 0 to 200".into(),
                    None,
                );
            }
            self.style(&format!("{path}/style"), &class.style);
        }
        for (i, p) in q.points.iter().enumerate() {
            let path = format!("/points/{i}");
            self.label(&format!("{path}/label"), &p.label)?;
            for (field, v) in [("x", p.x), ("y", p.y)] {
                if !(0.0..=1.0).contains(&v) {
                    self.problem(
                        format!("{path}/{field}"),
                        "a place is a number from 0 to 1".into(),
                        Some("0 is the low end of the axis and 1 the high end".into()),
                    );
                }
            }
            if radius(p.radius) {
                self.problem(
                    format!("{path}/radius"),
                    "a radius is a number from 0 to 200".into(),
                    None,
                );
            }
            self.style(&format!("{path}/style"), &p.style);
            Limits::check("the number of classes of a point", p.classes.len(), 32)?;
            // A class that is not described changes nothing, as in a
            // flowchart.
            for (j, class) in p.classes.iter().enumerate() {
                self.id(&format!("{path}/classes/{j}"), class);
            }
        }
        Ok(())
    }

    fn radar(&mut self, r: &Radar) -> Result<()> {
        Limits::check("the number of axes", r.axes.len(), self.limits.max_nodes)?;
        Limits::check(
            "the number of curves",
            r.series.len(),
            self.limits.max_nodes,
        )?;
        Limits::check(
            "the number of values",
            r.series.iter().map(|s| s.values.len()).sum(),
            self.limits.max_layout_points,
        )?;
        for (i, axis) in r.axes.iter().enumerate() {
            self.label(&format!("/axes/{i}"), axis)?;
        }
        if r.axes.is_empty() {
            self.problem(
                "/axes".into(),
                "a radar chart needs at least one axis".into(),
                Some("name the axes the curves run over".into()),
            );
        }
        for (i, s) in r.series.iter().enumerate() {
            let path = format!("/series/{i}");
            self.label(&format!("{path}/name"), &s.name)?;
            if !r.axes.is_empty() && s.values.len() != r.axes.len() {
                self.problem(
                    format!("{path}/values"),
                    format!(
                        "the curve has {} but the chart has {}",
                        count(s.values.len(), "value", "values"),
                        count(r.axes.len(), "axis", "axes")
                    ),
                    Some("give one value for each axis, in the order of the axes".into()),
                );
            }
            if let Some(j) = s
                .values
                .iter()
                .position(|v| v.is_nan() || v.abs() > MAX_SLICE_VALUE)
            {
                self.problem(
                    format!("{path}/values/{j}"),
                    "a value is a number from -1e15 to 1e15".into(),
                    None,
                );
            }
        }
        for (end, v) in [("min", r.min), ("max", r.max)] {
            if v.is_some_and(|v| v.is_nan() || v.abs() > MAX_SLICE_VALUE) {
                self.problem(
                    format!("/{end}"),
                    "an end of the scale is a number from -1e15 to 1e15".into(),
                    None,
                );
            }
        }
        let min = r.floor();
        if let Some(max) = r.max
            && (max.is_nan() || min.is_nan() || max - min <= max.abs().max(min.abs()) * 1e-9)
        {
            self.problem(
                "/max".into(),
                format!(
                    "the scale must end above where it starts, at {}",
                    crate::render::draw::plain_number(min)
                ),
                Some("the end of the scale is a larger number than its start".into()),
            );
        } else if let (Some(min), None, Some(highest)) = (r.min, r.max, r.highest())
            && highest < min
        {
            // Every curve would be a dot in the middle.
            self.problem(
                "/min".into(),
                format!(
                    "the scale starts at {}, above every value; the highest is {}",
                    crate::render::draw::plain_number(min),
                    crate::render::draw::plain_number(highest)
                ),
                Some("start the scale lower, or give it an end above its start".into()),
            );
        }
        if r.ticks
            .is_some_and(|t| t.fract() != 0.0 || !(1.0..=100.0).contains(&t))
        {
            self.problem(
                "/ticks".into(),
                "the number of rings is a whole number from 1 to 100".into(),
                None,
            );
        }
        Ok(())
    }

    fn xychart(&mut self, d: &XyChart) -> Result<()> {
        Limits::check(
            "the number of series",
            d.series.len(),
            self.limits.max_nodes,
        )?;
        Limits::check(
            "the number of values",
            d.series.iter().map(|s| s.values.len()).sum(),
            self.limits.max_layout_points,
        )?;
        Limits::check(
            "the number of names on the axis",
            d.x_axis.categories.len(),
            self.limits.max_layout_points,
        )?;
        for (name, axis) in [("x_axis", &d.x_axis), ("y_axis", &d.y_axis)] {
            self.opt_label(&format!("/{name}/title"), axis.title.as_ref())?;
            for (end, v) in [("min", axis.min), ("max", axis.max)] {
                if v.is_some_and(|v| v.is_nan() || v.abs() > MAX_SLICE_VALUE) {
                    self.problem(
                        format!("/{name}/{end}"),
                        "an end of an axis is a number from -1e15 to 1e15".into(),
                        None,
                    );
                }
            }
            if let (Some(min), Some(max)) = (axis.min, axis.max)
                && (min.is_nan()
                    || max.is_nan()
                    || max - min <= min.abs().max(max.abs()) * 1e-9
                    || max - min < 1e-280)
            {
                self.problem(
                    format!("/{name}"),
                    "the axis must end above where it starts".into(),
                    Some("the lower end comes first and is the smaller number".into()),
                );
            }
        }
        if d.x_axis.min.is_some() != d.x_axis.max.is_some() {
            self.problem(
                "/x_axis".into(),
                "the x-axis has only one of its two ends".into(),
                Some("give both ends, or names for the places, or neither".into()),
            );
        }
        if !d.y_axis.categories.is_empty() {
            self.problem(
                "/y_axis/categories".into(),
                "the y-axis has numbers, not names".into(),
                Some("give the names to \"x_axis\"; for bars that lie, set \"horizontal\"".into()),
            );
        }
        let names = d.x_axis.categories.len();
        if names > 0 && (d.x_axis.min.is_some() || d.x_axis.max.is_some()) {
            self.problem(
                "/x_axis".into(),
                "the x-axis has names or a range of numbers, not both".into(),
                Some("leave out \"categories\", or \"min\" and \"max\"".into()),
            );
        }
        for (i, c) in d.x_axis.categories.iter().enumerate() {
            self.label(&format!("/x_axis/categories/{i}"), c)?;
        }
        for (i, s) in d.series.iter().enumerate() {
            self.opt_label(&format!("/series/{i}/name"), s.name.as_ref())?;
            if let Some(j) = s
                .values
                .iter()
                .position(|v| v.is_nan() || v.abs() > MAX_SLICE_VALUE)
            {
                self.problem(
                    format!("/series/{i}/values/{j}"),
                    "a value is a number from -1e15 to 1e15".into(),
                    None,
                );
            }
            if s.labels.len() > s.values.len() {
                self.problem(
                    format!("/series/{i}/labels"),
                    "the series has more labels than values".into(),
                    Some("give a label for each value; an empty one shows nothing".into()),
                );
            }
            for (j, l) in s.labels.iter().enumerate() {
                self.label(&format!("/series/{i}/labels/{j}"), l)?;
            }
            if names > 0 && s.values.len() > names {
                self.problem(
                    format!("/series/{i}/values"),
                    format!(
                        "the series has {}, but the x-axis has only {}",
                        count(s.values.len(), "value", "values"),
                        count(names, "name", "names")
                    ),
                    Some("give the x-axis a name for each value".into()),
                );
            }
        }
        Ok(())
    }
}

/// The most sets of a Venn diagram. More circles say nothing to anyone.
const MAX_VENN_SETS: usize = 24;

/// The most links a participant of a sequence diagram has in its menu.
pub const MAX_MENU: usize = 100;

/// The largest value a slice of a pie chart may have.
pub const MAX_SLICE_VALUE: f64 = 1e15;

fn short(s: &str) -> String {
    s.chars().take(40).collect()
}

/// Checks a diagram against the limits and against itself.
pub fn check(doc: &Document, limits: &Limits) -> Result<()> {
    let mut c = Checker {
        limits,
        problems: Vec::new(),
        text_chars: 0,
        formula_chars: 0,
        formulas: !matches!(
            doc.diagram,
            Diagram::Class(_)
                | Diagram::Data(_)
                | Diagram::EventModel(_)
                | Diagram::GitGraph(_)
                | Diagram::Railroad(_)
                | Diagram::Sankey(_)
                | Diagram::TreeView(_)
        ),
    };
    if let Some(title) = &doc.meta.title {
        c.label("/title", title)?;
    }
    for text in [&doc.meta.acc_title, &doc.meta.acc_descr]
        .into_iter()
        .flatten()
    {
        c.length("", text)?;
    }
    c.icons(&doc.meta.icons)?;
    match &doc.diagram {
        Diagram::Flowchart(f) => c.flowchart(f)?,
        Diagram::Sequence(s) => c.sequence(s)?,
        Diagram::Er(e) => c.er(e)?,
        Diagram::Class(d) => c.class(d)?,
        Diagram::State(d) => c.state(d)?,
        Diagram::Pie(p) => c.pie(p)?,
        Diagram::XyChart(x) => c.xychart(x)?,
        Diagram::Quadrant(q) => c.quadrant(q)?,
        Diagram::Radar(r) => c.radar(r)?,
        Diagram::Timeline(t) => c.timeline(t)?,
        Diagram::Journey(j) => c.journey(j)?,
        Diagram::Packet(p) => c.packet(p)?,
        Diagram::Kanban(k) => c.kanban(k)?,
        Diagram::Treemap(t) => c.treemap(t)?,
        Diagram::Sankey(s) => c.sankey(s)?,
        Diagram::Mindmap(m) => c.mindmap(m)?,
        Diagram::GitGraph(g) => c.gitgraph(g, &doc.meta.config)?,
        Diagram::Requirement(r) => c.requirement(r)?,
        Diagram::C4(d) => c.c4(d)?,
        Diagram::UseCase(d) => c.usecase(d)?,
        Diagram::Data(d) => c.data(d)?,
        Diagram::AgentFlow(d) => c.agentflow(d)?,
        Diagram::Swimlane(d) => c.swimlane(d)?,
        Diagram::Railroad(d) => c.railroad(d)?,
        Diagram::Wardley(d) => c.wardley(d)?,
        Diagram::EventModel(d) => c.eventmodeling(d)?,
        Diagram::Cynefin(d) => c.cynefin(d)?,
        Diagram::Venn(d) => c.venn(d)?,
        Diagram::Ishikawa(d) => c.ishikawa(d)?,
        Diagram::TreeView(d) => c.treeview(d)?,
        Diagram::Architecture(d) => c.architecture(d)?,
        Diagram::Blocks(d) => c.block(d)?,
        Diagram::Gantt(g) => {
            let deadline = crate::limits::Deadline::start(limits.max_time);
            match crate::gantt::schedule(g, limits, &deadline) {
                Ok(_) => {}
                Err(Error::Input(problems)) => {
                    for p in problems {
                        if c.problems.len() < MAX_PROBLEMS {
                            c.problems.push(p);
                        }
                    }
                }
                Err(other) => return Err(other),
            }
            for (i, s) in g.sections.iter().enumerate() {
                c.label(&format!("/sections/{i}/label"), &s.label)?;
                for (j, t) in s.tasks.iter().enumerate() {
                    c.label(&format!("/sections/{i}/tasks/{j}/label"), &t.label)?;
                    c.opt_link(&format!("/sections/{i}/tasks/{j}/link"), t.link.as_ref())?;
                    if let Some(id) = &t.id {
                        c.id(&format!("/sections/{i}/tasks/{j}/id"), id);
                    }
                }
            }
        }
    }
    let on_grid = matches!(
        doc.diagram,
        Diagram::Flowchart(_)
            | Diagram::AgentFlow(_)
            | Diagram::State(_)
            | Diagram::Class(_)
            | Diagram::Er(_)
            | Diagram::Requirement(_)
            | Diagram::UseCase(_)
            | Diagram::Mindmap(_)
            | Diagram::C4(_)
    );
    if on_grid {
        let room = MAX_PROBLEMS.saturating_sub(c.problems.len());
        c.problems
            .extend(Grid::problems(&doc.meta.config).into_iter().take(room));
    }
    Limits::check(
        "the amount of text in characters",
        c.text_chars,
        limits.max_text_chars,
    )?;
    if c.problems.is_empty() {
        Ok(())
    } else {
        Err(Error::Input(c.problems))
    }
}

/// A number with its word, as in "1 value" and "2 values".
fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}
