//! Reads tree views in the Mermaid notation: by how far the lines stand in,
//! or with the lines of a tree drawn in front of them.

use super::{Cursor, Marks, accessibility, uncommented};
use crate::error::Result;
use crate::limits::Limits;
use crate::model::{Diagram, Meta, Style, TreeEntry, TreeView};

const HINT: &str = "write one name on each line, such as src/ or \"my file\" ## what it is";

/// How far in a line stands, and what is written there. With `├──` or `└──`
/// in front, the place of that sign counts.
fn place(line: &str) -> (usize, &str) {
    let mut col = 0;
    for (i, ch) in line.char_indices() {
        match ch {
            ' ' | '\u{a0}' | '│' | '┃' => col += 1,
            '\t' => col += 4,
            '├' | '└' | '┣' | '┗' | '╰' | '┝' | '┠' | '╠' | '╚' => {
                let after = line[i + ch.len_utf8()..]
                    .trim_start_matches(['─', '━', '═', '-'])
                    .trim_start();
                // One further in than a name in the same column.
                return (col + 1, after.trim_end());
            }
            _ => return (col, line[i..].trim_end()),
        }
    }
    (col, "")
}

/// Cuts a line into its name and what follows: `:::class`, `icon(name)` and
/// `## text`, in any order.
fn entry(text: &str) -> std::result::Result<TreeEntry, String> {
    let mut e = TreeEntry::default();
    let mut rest = match text.strip_prefix('"') {
        Some(inner) => {
            let Some(end) = inner.find('"') else {
                return Err("the name in quotes is not closed".into());
            };
            e.label = inner[..end].to_string();
            &inner[end + 1..]
        }
        None => {
            let end = [" :::", " icon(", " ##", "\t:::", "\ticon(", "\t##"]
                .iter()
                .filter_map(|m| text.find(m))
                .min()
                .unwrap_or(text.len());
            e.label = text[..end].trim_end().to_string();
            &text[end..]
        }
    };
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            return Ok(e);
        }
        if let Some(r) = rest.strip_prefix(":::") {
            let end = r.find(char::is_whitespace).unwrap_or(r.len());
            if end == 0 {
                return Err("a name is missing after :::".into());
            }
            if e.classes.len() >= 32 {
                return Err("a line has at most 32 classes".into());
            }
            e.classes.push(r[..end].to_string());
            rest = &r[end..];
        } else if let Some(r) = rest.strip_prefix("icon(") {
            let Some(end) = r.find(')') else {
                return Err("the icon is not closed with )".into());
            };
            e.icon = Some(r[..end].trim().to_string()).filter(|n| !n.is_empty());
            rest = &r[end + 1..];
        } else if let Some(r) = rest.strip_prefix("##") {
            // The text runs to the next of the other two, or to the end.
            let end = [" :::", " icon("]
                .iter()
                .filter_map(|m| r.find(m))
                .min()
                .unwrap_or(r.len());
            e.description = Some(r[..end].trim().to_string()).filter(|t| !t.is_empty());
            rest = &r[end..];
        } else {
            return Err(format!(
                "cannot read \"{}\" after the name",
                super::excerpt(rest)
            ));
        }
    }
}

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    let _ = c.eat_word("treeView-beta") || c.eat_word("treeView");
    c.take_line();
    let mut d = TreeView::default();
    // The lines the next one may belong to: how far in each stands, and its
    // place among those beside it.
    let mut open: Vec<(usize, usize)> = Vec::new();
    let mut count = 0usize;
    while !c.at_end() {
        // Every turn ends at a line end, which is taken here.
        if c.eat("\n") {
            continue;
        }
        let start = c.pos();
        let (col, text) = place(c.line_from(start));
        if text.is_empty() || text.starts_with("%%") {
            c.take_line();
            continue;
        }
        let text = uncommented(text);
        c.skip_space();
        if accessibility(c, meta)? {
            continue;
        }
        if let Some(t) = text.strip_prefix("title ").filter(|_| count == 0) {
            meta.title = Some(super::unquote(t).to_string());
            c.take_line();
            continue;
        }
        if let Some((names, css)) = text
            .strip_prefix("classDef ")
            .and_then(|t| t.trim_start().split_once(' '))
            .filter(|(_, css)| css.contains(':'))
        {
            let style = Style::from_css(css);
            for name in names.split(',').filter(|n| !n.is_empty()) {
                Limits::check("the number of classes", d.classes.len(), limits.max_nodes)?;
                d.classes.entry(name.to_string()).or_default().apply(&style);
            }
            c.take_line();
            continue;
        }
        let e = match entry(text) {
            Ok(e) => e,
            Err(m) => {
                c.set_pos(start);
                c.skip_space();
                return c.fail(m, Some(HINT));
            }
        };
        count += 1;
        Limits::check("the number of lines", count, limits.max_nodes)?;
        while open.last().is_some_and(|(at, _)| *at >= col) {
            open.pop();
        }
        Limits::check("the nesting of lines", open.len() + 1, limits.max_depth)?;
        let mut list = &mut d.nodes;
        let mut path = "/nodes".to_string();
        for (_, i) in &open {
            list = &mut list[*i].children;
            path.push_str(&format!("/{i}/children"));
        }
        marks.at(format!("{path}/{}", list.len()), start);
        open.push((col, list.len()));
        list.push(e);
        c.take_line();
    }
    Ok(Diagram::TreeView(d))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse as read;

    fn tree(src: &str) -> TreeView {
        match read(src, &Limits::default()).unwrap().diagram {
            Diagram::TreeView(d) => d,
            other => panic!("not a tree view: {other:?}"),
        }
    }

    fn outline(list: &[TreeEntry]) -> String {
        list.iter()
            .map(|e| {
                if e.children.is_empty() {
                    e.label.clone()
                } else {
                    format!("{}({})", e.label, outline(&e.children))
                }
            })
            .collect::<Vec<_>>()
            .join(",")
    }

    #[test]
    fn reads_both_ways_to_write_a_tree() {
        let a = tree(
            "treeView-beta\n    my-project/\n        src/\n            index.js\n            \"two  words\"\n        %% no line\n\n        README.md\n    other\n",
        );
        assert_eq!(
            outline(&a.nodes),
            "my-project/(src/(index.js,two  words),README.md),other"
        );
        let b = tree(
            "treeView\nmy-project/\n├── src/\n│   ├── index.js\n│   └── \"two  words\"\n│\n└── README.md\nother\n",
        );
        assert_eq!(outline(&a.nodes), outline(&b.nodes));
        let heavy = tree("treeView\na\n┣━━ b\n┃   ┗━━ c\n┗━━ d\n");
        assert_eq!(outline(&heavy.nodes), "a(b(c),d)");
    }

    #[test]
    fn reads_what_stands_behind_a_name() {
        let d = tree(
            "treeView\n App.tsx :::highlight icon(logos:react) ## main component\n a b ## text :::x\n \"c ## d\" icon(none)\n",
        );
        let e = &d.nodes[0];
        assert_eq!(e.label, "App.tsx");
        assert_eq!(e.classes, ["highlight"]);
        assert_eq!(e.icon.as_deref(), Some("logos:react"));
        assert_eq!(e.description.as_deref(), Some("main component"));
        assert_eq!(d.nodes[1].label, "a b");
        assert_eq!(d.nodes[1].description.as_deref(), Some("text"));
        assert_eq!(d.nodes[1].classes, ["x"]);
        assert_eq!(d.nodes[2].label, "c ## d");
        for (line, word) in [
            ("\"abc", "not closed"),
            ("a icon(x", "not closed"),
            ("\"a\" b", "cannot read"),
            ("a ::: b", "missing after"),
        ] {
            let e = read(&format!("treeView\n{line}"), &Limits::default())
                .unwrap_err()
                .to_string();
            assert!(e.contains(word) && e.contains("line 2"), "{line}: {e}");
        }
    }
}
