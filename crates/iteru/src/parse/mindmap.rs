//! Reads mind maps in the Mermaid notation.

use super::{Cursor, Marks, accessibility, excerpt};
use crate::error::Result;
use crate::limits::Limits;
use crate::model::{Diagram, Meta, MindNode, MindShape, Mindmap, Style};

const HINT: &str = "write one root and its branches under it, further in: Text, id[Box], id(Rounded), id((Circle)), id))Bang((, id)Cloud( or id{{Hexagon}}";

/// The outlines by the signs that open and close them. The longer signs
/// stand first.
const SHAPES: &[(&str, &str, MindShape)] = &[
    ("((", "))", MindShape::Circle),
    ("))", "((", MindShape::Bang),
    ("{{", "}}", MindShape::Hexagon),
    ("(", ")", MindShape::Rounded),
    (")", "(", MindShape::Cloud),
    ("[", "]", MindShape::Square),
];

/// What a node says about itself.
struct Written {
    id: Option<String>,
    label: String,
    markdown: bool,
    shape: MindShape,
    /// How many bytes of the text were read.
    len: usize,
}

/// Reads a node at the start of `text`. A text in quotes may run over
/// several lines.
fn node(text: &str) -> std::result::Result<Written, String> {
    let line_end = text.find('\n').unwrap_or(text.len());
    let line = &text[..line_end];
    let opens = line.char_indices().find_map(|(i, _)| {
        SHAPES
            .iter()
            .find(|(open, _, _)| line[i..].starts_with(open))
            .map(|found| (i, found))
    });
    let Some((at, (open, close, shape))) = opens else {
        let label = line.trim();
        return Ok(Written {
            id: None,
            label: label.to_string(),
            markdown: false,
            shape: MindShape::Default,
            len: line_end,
        });
    };
    let id = line[..at].trim();
    let inner_at = at + open.len();
    let inner = &text[inner_at..];
    let after_space = inner.trim_start_matches([' ', '\t']);
    let (label, markdown, end) = if let Some(quoted) = after_space.strip_prefix('"') {
        // To the quote that the closing sign follows.
        let lead = inner.len() - quoted.len();
        let mut found = None;
        let mut from = 0;
        while let Some(i) = quoted[from..].find('"') {
            let i = from + i;
            let rest = quoted[i + 1..].trim_start_matches([' ', '\t']);
            if rest.starts_with(close) {
                let skipped = quoted[i + 1..].len() - rest.len();
                found = Some((i, i + 1 + skipped + close.len()));
                break;
            }
            from = i + 1;
        }
        let Some((i, end)) = found else {
            return Err(format!("the text in quotes is not closed with \"{close}"));
        };
        let raw = &quoted[..i];
        let (raw, markdown) = match raw
            .trim()
            .strip_prefix('`')
            .and_then(|r| r.strip_suffix('`'))
        {
            Some(md) => (md, true),
            None => (raw, false),
        };
        (raw.trim().to_string(), markdown, inner_at + lead + end)
    } else {
        let here = &line[inner_at..];
        let Some(i) = here.find(close) else {
            return Err(format!(
                "the node opens with {open} and is not closed with {close}"
            ));
        };
        (
            here[..i].trim().to_string(),
            false,
            inner_at + i + close.len(),
        )
    };
    Ok(Written {
        id: (!id.is_empty()).then(|| id.to_string()),
        label,
        markdown,
        shape: *shape,
        len: end,
    })
}

/// The node at `path`, a list of places among the branches from the root.
fn node_at<'a>(root: &'a mut MindNode, path: &[usize]) -> &'a mut MindNode {
    let mut node = root;
    for &i in path {
        node = &mut node.children[i];
    }
    node
}

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    c.eat_word("mindmap");
    let mut m = Mindmap::default();
    // The nodes the next line may branch off: how far in each stands, and
    // its place among the branches of the one before. The first is the root.
    let mut open: Vec<(usize, usize)> = Vec::new();
    // The node read last: an icon or classes on a line of their own are its.
    let mut last: Option<Vec<usize>> = None;
    let mut count = 0usize;
    loop {
        c.skip_blank();
        if c.at_end() {
            break;
        }
        if accessibility(c, meta)? {
            continue;
        }
        let at = c.pos();
        let indent = c.line_col(at).1;
        let rest = c.rest();
        let line = &rest[..rest.find('\n').unwrap_or(rest.len())];
        let trimmed = line.trim();

        if let Some(classes) = trimmed.strip_prefix(":::") {
            let Some(path) = &last else {
                return fail(
                    c,
                    at,
                    "classes stand under the node they belong to".into(),
                    HINT,
                );
            };
            let Some(root) = m.root.as_mut() else {
                return fail(
                    c,
                    at,
                    "classes stand under the node they belong to".into(),
                    HINT,
                );
            };
            let node = node_at(root, path);
            for class in classes.split_whitespace() {
                Limits::check(
                    "the number of classes of a node",
                    node.classes.len() + 1,
                    32,
                )?;
                node.classes.push(class.to_string());
            }
            c.take_line();
            continue;
        }
        if let Some(icon) = trimmed.strip_prefix("::icon(") {
            let Some(name) = icon.strip_suffix(')') else {
                return fail(
                    c,
                    at,
                    "the icon is not closed with )".into(),
                    "write: ::icon(fa fa-book)",
                );
            };
            let (Some(path), Some(root)) = (&last, m.root.as_mut()) else {
                return fail(
                    c,
                    at,
                    "an icon stands under the node it belongs to".into(),
                    HINT,
                );
            };
            node_at(root, path).icon = Some(name.trim().to_string());
            c.take_line();
            continue;
        }
        let (word, after) = match trimmed.find([' ', '\t']) {
            Some(i) => (&trimmed[..i], trimmed[i..].trim()),
            None => (trimmed, ""),
        };
        if word == "classDef" {
            let (name, css) = match after.find([' ', '\t']) {
                Some(i) => (&after[..i], after[i..].trim()),
                None => (after, ""),
            };
            if name.is_empty() {
                return fail(
                    c,
                    at,
                    "a name is missing after classDef".into(),
                    "write: classDef name fill:#f96,color:#000",
                );
            }
            Limits::check(
                "the number of classes",
                m.classes.len() + 1,
                limits.max_nodes,
            )?;
            marks.at(format!("/classes/{name}"), at);
            m.classes
                .insert(name.to_string(), Style::from_css(css.trim_end_matches(';')));
            c.take_line();
            continue;
        }

        let written = match node(rest) {
            Ok(w) => w,
            Err(message) => return fail(c, at, message, HINT),
        };
        if written.label.is_empty() && written.id.is_none() {
            return fail(c, at, "the node has no text".into(), HINT);
        }
        c.set_pos(at + written.len);
        let tail = c.take_line();
        if !tail.trim().is_empty() {
            return fail(
                c,
                at,
                format!("cannot read \"{}\" after the node", excerpt(tail.trim())),
                HINT,
            );
        }
        while open.len() > 1 && open.last().is_some_and(|(i, _)| *i >= indent) {
            open.pop();
        }
        count += 1;
        Limits::check("the number of nodes", count, limits.max_nodes)?;
        let made = MindNode {
            // A node written as plain text is named by its text.
            label: if written.label.is_empty() {
                written.id.clone().unwrap_or_default()
            } else {
                written.label
            },
            id: written.id,
            markdown: written.markdown,
            shape: written.shape,
            ..MindNode::default()
        };
        let Some(root) = m.root.as_mut() else {
            m.root = Some(made);
            marks.at("/root".to_string(), at);
            open.push((indent, 0));
            last = Some(Vec::new());
            continue;
        };
        if open[0].0 >= indent {
            return fail(
                c,
                at,
                "a mind map has one root, and this line stands as far left as the root".into(),
                "write the branches under the root and further in than it",
            );
        }
        Limits::check("the nesting of nodes", open.len() + 1, limits.max_depth)?;
        let path: Vec<usize> = open[1..].iter().map(|(_, place)| *place).collect();
        let parent = node_at(root, &path);
        let place = parent.children.len();
        parent.children.push(made);
        let mut pointer = String::from("/root");
        let mut whole = path;
        whole.push(place);
        for i in &whole {
            pointer.push_str("/children/");
            pointer.push_str(&i.to_string());
        }
        marks.at(pointer, at);
        open.push((indent, place));
        last = Some(whole);
    }
    Ok(Diagram::Mindmap(m))
}

/// Refuses the text, pointing at the line that starts at `at`.
fn fail<T>(c: &mut Cursor<'_>, at: usize, message: String, hint: &str) -> Result<T> {
    c.set_pos(at);
    c.fail(message, Some(hint))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse as read;

    fn mindmap(src: &str) -> Mindmap {
        match read(src, &Limits::default()).unwrap().diagram {
            Diagram::Mindmap(m) => m,
            other => panic!("not a mind map: {other:?}"),
        }
    }

    #[test]
    fn reads_branches_shapes_icons_and_classes() {
        let m = mindmap(
            "mindmap\n  root((mindmap))\n    Origins\n      Long history\n      ::icon(fa fa-book)\n      pop[Popularisation]\n        British author\n    Research\n      On effectiveness<br/>and features\n    Tools\n      a(Rounded)\n      b))Bang((\n      c)Cloud(\n      d{{Hexagon}}\n      :::urgent large\n      e[\"`**Bold** and\nsecond line`\"]\n      f[\"a ] in (quotes)\"]\n",
        );
        let root = m.root.unwrap();
        assert_eq!(
            (root.id.as_deref(), root.label.as_str(), root.shape),
            (Some("root"), "mindmap", MindShape::Circle)
        );
        assert_eq!(root.children.len(), 3);
        let origins = &root.children[0];
        assert_eq!(
            (origins.id.as_deref(), origins.label.as_str()),
            (None, "Origins")
        );
        assert_eq!(origins.children[0].icon.as_deref(), Some("fa fa-book"));
        assert_eq!(origins.children[1].shape, MindShape::Square);
        assert_eq!(origins.children[1].children[0].label, "British author");
        let tools = &root.children[2].children;
        let shapes: Vec<MindShape> = tools.iter().map(|n| n.shape).collect();
        assert_eq!(
            shapes,
            [
                MindShape::Rounded,
                MindShape::Bang,
                MindShape::Cloud,
                MindShape::Hexagon,
                MindShape::Square,
                MindShape::Square
            ]
        );
        assert_eq!(tools[3].classes, ["urgent", "large"]);
        assert!(tools[4].markdown);
        assert_eq!(tools[4].label, "**Bold** and\nsecond line");
        assert_eq!(tools[5].label, "a ] in (quotes)");
    }

    #[test]
    fn says_what_is_wrong() {
        for (src, word, line) in [
            ("mindmap\nroot\nsecond\n", "one root", "line 3"),
            ("mindmap\n  root\n second\n", "one root", "line 3"),
            ("mindmap\nroot\n  a[open\n", "not closed", "line 3"),
            ("mindmap\nroot\n  a[\"open]\n", "not closed", "line 3"),
            ("mindmap\nroot\n  a[b] c\n", "after the node", "line 3"),
            ("mindmap\n:::a\n", "under the node", "line 2"),
            ("mindmap\nroot\n::icon(x\n", "not closed", "line 3"),
        ] {
            let e = read(src, &Limits::default()).unwrap_err().to_string();
            assert!(e.contains(word) && e.contains(line), "{src}: {e}");
        }
    }
}
