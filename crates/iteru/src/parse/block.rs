//! Reads block diagrams in the Mermaid notation. Blocks and edges are
//! written as in a flowchart; where they stand is said by their order.

use std::collections::HashMap;

use super::flowchart::Parser;
use super::{Cursor, Marks, accessibility, excerpt};
use crate::error::{Error, Result};
use crate::limits::Limits;
use crate::model::{Block, BlockSide, BlockType, Blocks, Diagram, Edge, Flowchart, Meta};

const HINT: &str =
    "write lines like: columns 3, a[\"Text\"] b:2 space, block:group ... end, and a --> b";

/// A group that is open, with where it was opened.
struct Open {
    group: Block,
    start: usize,
}

struct Reader<'a, 'c> {
    p: Parser<'a, 'c>,
    limits: &'c Limits,
    root: Block,
    open: Vec<Open>,
    /// What is known of each name besides what the flowchart parser keeps:
    /// the width, and the sides of an arrow.
    spans: HashMap<String, u32>,
    arrows: HashMap<String, Vec<BlockSide>>,
    count: usize,
}

impl Reader<'_, '_> {
    fn place(&mut self, b: Block) -> Result<()> {
        self.count += 1;
        Limits::check("the number of blocks", self.count, self.limits.max_nodes)?;
        match self.open.last_mut() {
            Some(o) => o.group.blocks.push(b),
            None => self.root.blocks.push(b),
        }
        Ok(())
    }

    /// Reads `:3` after a block, if it is there.
    fn span(&mut self) -> Result<Option<u32>> {
        let c = &mut *self.p.c;
        if c.starts_with(":::") || !c.starts_with(":") {
            return Ok(None);
        }
        let at = c.pos();
        c.bump();
        let digits = c.take_while(|ch| ch.is_ascii_digit());
        match digits.parse::<u32>() {
            Ok(n) if (1..=1000).contains(&n) => Ok(Some(n)),
            _ => fail(
                c,
                at,
                "after the : comes how many columns the block is wide".into(),
                "a number from 1 to 1000, as in a:2",
            ),
        }
    }

    /// Reads a block or an arrow and places it if it is new.
    fn element(&mut self, marks: &mut Marks) -> Result<String> {
        let at = self.p.c.pos();
        let id = self.p.take_id().to_string();
        let new = !self.p.nodes.contains_key(&id);
        let mut ty = BlockType::Block;
        if !id.is_empty() && self.p.c.starts_with("<[") {
            ty = BlockType::Arrow;
            let open_at = self.p.c.pos();
            self.p.c.eat("<[");
            let (text, md, _) = self.p.bracket_text(open_at, "<[", &["]>"])?;
            let node = self.p.node_mut(&id)?;
            node.label = Some(text);
            node.markdown = md;
            let sides = self.sides()?;
            self.arrows.insert(id.clone(), sides);
        } else {
            self.p.c.set_pos(at);
            self.p.node()?;
        }
        if let Some(n) = self.span()? {
            self.spans.insert(id.clone(), n);
        }
        if new {
            marks.at(format!("\u{0}{id}"), at);
            self.place(Block {
                id: id.clone(),
                ty,
                span: 1,
                ..Block::default()
            })?;
        }
        Ok(id)
    }

    /// Reads `(right, down)` after the text of an arrow.
    fn sides(&mut self) -> Result<Vec<BlockSide>> {
        const SIDES: &str =
            "write one or more of right, left, up, down, x and y, as in a<[\"Text\"]>(right)";
        let c = &mut *self.p.c;
        let at = c.pos();
        if !c.eat("(") {
            return fail(c, at, "where the arrow points is missing".into(), SIDES);
        }
        let words = c.take_while(|ch| ch != ')' && ch != '\n');
        if !c.eat(")") {
            return fail(c, at, "this bracket is not closed".into(), SIDES);
        }
        let mut sides = Vec::new();
        for word in words.split(',').map(str::trim).filter(|w| !w.is_empty()) {
            let found: &[BlockSide] = match word {
                "x" => &[BlockSide::Right, BlockSide::Left],
                "y" => &[BlockSide::Up, BlockSide::Down],
                w => match BlockSide::parse(w) {
                    Some(BlockSide::Right) => &[BlockSide::Right],
                    Some(BlockSide::Left) => &[BlockSide::Left],
                    Some(BlockSide::Up) => &[BlockSide::Up],
                    Some(BlockSide::Down) => &[BlockSide::Down],
                    None => {
                        let m = format!("an arrow cannot point to \"{}\"", excerpt(w));
                        return fail(c, at, m, SIDES);
                    }
                },
            };
            for s in found {
                if !sides.contains(s) {
                    sides.push(*s);
                }
            }
        }
        if sides.is_empty() {
            return fail(c, at, "where the arrow points is missing".into(), SIDES);
        }
        Ok(sides)
    }

    /// Whether a word stands here on its own: what follows is a space, a
    /// colon or the end of the line, not a bracket and not an edge.
    fn alone(&mut self, word: &str) -> bool {
        let c = &mut *self.p.c;
        let at = c.pos();
        if !c.eat_word(word) {
            return false;
        }
        let colon = c.starts_with(":") && !c.starts_with(":::");
        let gap =
            c.at_line_end() || c.starts_with(" ") || c.starts_with("\t") || c.starts_with(";");
        c.skip_space();
        let edge = ["--", "==", "-.", "~~~", "<-", "<="]
            .iter()
            .any(|s| c.starts_with(s));
        c.set_pos(at);
        if (colon || gap) && !edge {
            c.eat_word(word);
            return true;
        }
        false
    }

    fn statement(&mut self, meta: &mut Meta, marks: &mut Marks) -> Result<()> {
        let at = self.p.c.pos();
        if self.alone("columns") {
            let c = &mut *self.p.c;
            c.skip_space();
            let word = c.take_while(|ch| !ch.is_whitespace() && ch != ';');
            let columns = match word.parse::<u32>() {
                Ok(n) if (1..=1000).contains(&n) => Some(n),
                _ if word == "auto" => None,
                _ => {
                    return fail(
                        c,
                        at,
                        "after columns comes their number".into(),
                        "a number from 1 to 1000, or auto",
                    );
                }
            };
            match self.open.last_mut() {
                Some(o) => o.group.columns = columns,
                None => self.root.columns = columns,
            }
            return Ok(());
        }
        if self.alone("end") {
            let Some(o) = self.open.pop() else {
                return fail(self.p.c, at, "this end closes nothing".into(), HINT);
            };
            return self.place(o.group);
        }
        if self.alone("space") {
            let span = self.span()?.unwrap_or(1);
            return self.place(Block {
                ty: BlockType::Space,
                span,
                ..Block::default()
            });
        }
        if self.alone("block") {
            Limits::check(
                "the nesting of blocks",
                self.open.len() + 1,
                self.limits.max_depth,
            )?;
            let mut group = Block {
                ty: BlockType::Group,
                span: 1,
                ..Block::default()
            };
            if self.p.c.eat(":") {
                let id_at = self.p.c.pos();
                let name = self.p.take_id().to_string();
                if self.p.nodes.contains_key(&name) {
                    return fail(
                        self.p.c,
                        id_at,
                        format!("the name \"{}\" is used twice", excerpt(&name)),
                        "give the group its own name, and write it before the edges that use it",
                    );
                }
                self.p.c.set_pos(id_at);
                self.p.node()?;
                if let Some(n) = self.span()? {
                    group.span = n;
                }
                marks.at(format!("\u{0}{name}"), at);
                group.id = name;
            }
            self.open.push(Open { group, start: at });
            return Ok(());
        }
        if ["classDef", "class", "style", "linkStyle"]
            .iter()
            .any(|w| self.alone(w))
        {
            self.p.c.set_pos(at);
            return self.p.statement(meta);
        }
        let mut from = self.element(marks)?;
        loop {
            self.p.c.skip_space();
            let edge_at = self.p.c.pos();
            let Some(spec) = self.p.edge()? else {
                return Ok(());
            };
            self.p.c.skip_space();
            if self.p.c.at_line_end() || self.p.c.starts_with(";") {
                return self.p.c.fail(
                    "this edge leads nowhere",
                    Some("name the block it ends at, as in a --> b"),
                );
            }
            let to = self.element(marks)?;
            Limits::check(
                "the number of edges",
                self.p.chart.edges.len() + 1,
                self.limits.max_edges,
            )?;
            marks.at(format!("/edges/{}", self.p.chart.edges.len()), edge_at);
            let mut e = Edge::new(from, to.clone());
            e.line = spec.line;
            e.arrow_start = spec.start;
            e.arrow_end = spec.end;
            if let Some((text, md)) = spec.label {
                e.label = Some(text);
                e.markdown = md;
            }
            self.p.chart.edges.push(e);
            from = to;
        }
    }
}

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    let _ = c.eat_word("block-beta") || c.eat_word("block");
    let mut r = Reader {
        p: Parser::new(c, limits, Flowchart::default()),
        limits,
        root: Block::default(),
        open: Vec::new(),
        spans: HashMap::new(),
        arrows: HashMap::new(),
        count: 0,
    };
    loop {
        loop {
            r.p.c.skip_blank();
            if !r.p.c.eat(";") {
                break;
            }
        }
        if r.p.c.at_end() {
            break;
        }
        if accessibility(r.p.c, meta)? {
            continue;
        }
        r.statement(meta, marks)?;
    }
    if let Some(o) = r.open.last() {
        return Err(Error::input(
            r.p.c
                .problem_at(o.start, "this group is not closed")
                .hint("close it with a line that says end"),
        ));
    }
    let Reader {
        p,
        mut root,
        spans,
        arrows,
        ..
    } = r;
    // Texts, shapes and styles were kept by name; now they go to the blocks.
    let chart = p.finish()?;
    let mut nodes: HashMap<String, crate::model::Node> =
        chart.nodes.into_iter().map(|n| (n.id.clone(), n)).collect();
    fill(&mut root.blocks, "", &mut nodes, &spans, &arrows, marks);
    Ok(Diagram::Blocks(Blocks {
        columns: root.columns,
        blocks: root.blocks,
        edges: chart.edges,
        classes: chart.classes,
        edge_style: chart.edge_style,
    }))
}

/// Nested no deeper than the limit on groups allows.
fn fill(
    blocks: &mut [Block],
    path: &str,
    nodes: &mut HashMap<String, crate::model::Node>,
    spans: &HashMap<String, u32>,
    arrows: &HashMap<String, Vec<BlockSide>>,
    marks: &mut Marks,
) {
    for (i, b) in blocks.iter_mut().enumerate() {
        let path = format!("{path}/blocks/{i}");
        if !b.id.is_empty() {
            marks.rename(&format!("\u{0}{}", b.id), &path);
        }
        if let Some(n) = nodes.remove(&b.id) {
            b.label = n.label;
            b.markdown = n.markdown;
            if b.ty == BlockType::Block {
                b.shape = n.shape;
            }
            b.classes = n.classes;
            b.style = n.style;
        }
        if let Some(s) = spans.get(&b.id) {
            b.span = *s;
        }
        if let Some(a) = arrows.get(&b.id) {
            // A block that is first named by an edge may be an arrow.
            b.ty = BlockType::Arrow;
            b.shape = crate::model::NodeShape::default();
            b.arrows.clone_from(a);
        }
        fill(&mut b.blocks, &path, nodes, spans, arrows, marks);
    }
}

/// Refuses the text, pointing at the line that starts at `at`.
fn fail<T>(c: &mut Cursor<'_>, at: usize, message: String, hint: &str) -> Result<T> {
    c.set_pos(at);
    c.fail(message, Some(hint))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ArrowHead, NodeShape};
    use crate::parse::parse as read;

    fn blocks(src: &str) -> Blocks {
        match read(src, &Limits::default()).unwrap().diagram {
            Diagram::Blocks(d) => d,
            other => panic!("not a block diagram: {other:?}"),
        }
    }

    #[test]
    fn reads_columns_groups_spaces_arrows_and_edges() {
        let d = blocks(
            "block-beta\n columns 3\n a[\"A label\"] b:2 c((\"C\"))\n space:2 down<[\"&nbsp;Go\"]>(x, down):2\n block:g:3\n  columns 2\n  h i(\"I\") j\n  block\n   k\n  end\n end\n a-- \"X\" -->b --- k\n h ==> new\n style a fill:#969,stroke-dasharray: 5 5\n classDef blue fill:#6e6ce6;\n class b,g blue\n",
        );
        assert_eq!(d.columns, Some(3));
        let ids: Vec<_> = d.blocks.iter().map(|b| (b.id.as_str(), b.span)).collect();
        assert_eq!(
            ids,
            [
                ("a", 1),
                ("b", 2),
                ("c", 1),
                ("", 2),
                ("down", 2),
                ("g", 3),
                ("new", 1)
            ]
        );
        assert_eq!(d.blocks[0].label.as_deref(), Some("A label"));
        assert!(d.blocks[0].style.fill.is_some());
        assert_eq!(d.blocks[1].classes, ["blue"]);
        assert_eq!(d.blocks[2].shape, NodeShape::Circle);
        assert_eq!(d.blocks[3].ty, BlockType::Space);
        let arrow = &d.blocks[4];
        assert_eq!(arrow.ty, BlockType::Arrow);
        assert_eq!(
            arrow.arrows,
            [BlockSide::Right, BlockSide::Left, BlockSide::Down]
        );
        let g = &d.blocks[5];
        assert_eq!(
            (g.ty, g.columns, g.blocks.len()),
            (BlockType::Group, Some(2), 4)
        );
        assert_eq!(g.classes, ["blue"]);
        assert_eq!(g.blocks[3].blocks[0].id, "k");
        assert_eq!(d.edges.len(), 3);
        assert_eq!(d.edges[0].label.as_deref(), Some("X"));
        assert_eq!(d.edges[1].arrow_end, ArrowHead::None);
        // Words of the notation are names where a bracket or an edge follows.
        let d = blocks("block\n space[\"Room\"] end1 columns --> space\n");
        let ids: Vec<_> = d.blocks.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids, ["space", "end1", "columns"]);
    }

    #[test]
    fn says_what_is_wrong() {
        for (body, word, line) in [
            ("columns many", "their number", "line 2"),
            ("a:0", "columns the block is wide", "line 2"),
            ("a:x", "columns the block is wide", "line 2"),
            ("block:g\na", "not closed", "line 2"),
            ("a\nend", "closes nothing", "line 3"),
            ("a\nblock:a\nend", "used twice", "line 3"),
            ("a<[\"x\"]>", "points is missing", "line 2"),
            ("a<[\"x\"]>(east)", "cannot point", "line 2"),
            ("a<[\"x\"", "not closed", "line 2"),
            ("a -->", "leads nowhere", "line 2"),
            ("a ? b", "expected a node name", "line 2"),
            ("block:g\na\nend\ng --> a", "inside the other", "line 5"),
        ] {
            let src = format!("block\n{body}");
            let e = read(&src, &Limits::default()).unwrap_err().to_string();
            assert!(e.contains(word) && e.contains(line), "{src}: {e}");
        }
    }
}
