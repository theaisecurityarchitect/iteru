//! Reads treemaps: `treemap`.

use super::{Cursor, Marks, accessibility, excerpt, unquote};
use crate::error::Result;
use crate::limits::Limits;
use crate::model::{Diagram, Meta, Style, Treemap, TreemapNode};

const HINT: &str = "write a group as \"Name\" and a tile under it, further in, as \"Name\": 10";

/// The parts of a line: the name, the value if there is one, and the class.
fn node(line: &str) -> std::result::Result<(&str, Option<f64>, Option<&str>), String> {
    // The name: to its closing quote, or all up to the value.
    let (name, rest) = match line.chars().next() {
        Some(q @ ('"' | '\'')) => match line[1..].find(q) {
            Some(end) => (&line[1..end + 1], line[end + 2..].trim()),
            None => return Err("the name is not closed with its quote".into()),
        },
        _ => match line.find(":::") {
            Some(class_at) => match line[..class_at].rfind([':', ',']) {
                Some(i) => (line[..i].trim(), line[i..].trim()),
                None => (line[..class_at].trim(), line[class_at..].trim()),
            },
            None => match line.rfind([':', ',']) {
                Some(i) => (line[..i].trim(), line[i..].trim()),
                None => (line.trim(), ""),
            },
        },
    };
    let (rest, class) = match rest.split_once(":::") {
        Some((before, class)) => (before.trim(), Some(class.trim())),
        None => (rest, None),
    };
    if let Some(class) = class
        && (class.is_empty()
            || !class
                .chars()
                .all(|ch| ch.is_alphanumeric() || matches!(ch, '_' | '-')))
    {
        return Err(format!(
            "\"{}\" is not the name of a class; the class comes last, as in \"Name\": 10:::class",
            excerpt(class)
        ));
    }
    let value = match rest.strip_prefix([':', ',']) {
        Some(text) => {
            let digits: String = text
                .trim()
                .chars()
                .filter(|c| !matches!(c, '_' | ','))
                .collect();
            match digits.parse::<f64>() {
                Ok(v) if v.is_finite() => Some(v),
                _ => return Err(format!("\"{}\" is not a number", excerpt(text.trim()))),
            }
        }
        None if rest.is_empty() => None,
        None => return Err(format!("cannot read \"{}\" after the name", excerpt(rest))),
    };
    Ok((name, value, class))
}

/// The list of parts at `path`, a list of places from the top down.
fn list_at<'a>(nodes: &'a mut Vec<TreemapNode>, path: &[usize]) -> &'a mut Vec<TreemapNode> {
    let mut list = nodes;
    for &i in path {
        list = &mut list[i].children;
    }
    list
}

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    if !c.eat_word("treemap-beta") {
        c.eat_word("treemap");
    }
    let mut t = Treemap::default();
    // The parts the next line may belong to: how far in each stands, and
    // its place among the parts of the one before.
    let mut open: Vec<(usize, usize)> = Vec::new();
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
        let line = c.take_line().trim().trim_end_matches(';').trim();
        let (word, rest) = match line.find([' ', '\t']) {
            Some(i) => (&line[..i], line[i..].trim()),
            None => (line, ""),
        };
        if word == "title" && !rest.is_empty() && !rest.starts_with([':', ',']) {
            meta.title = Some(unquote(rest).to_string());
            continue;
        }
        if word == "classDef" {
            let (name, css) = match rest.find([' ', '\t']) {
                Some(i) => (&rest[..i], rest[i..].trim()),
                None => (rest, ""),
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
                t.classes.len() + 1,
                limits.max_nodes,
            )?;
            marks.at(format!("/classes/{name}"), at);
            t.classes.insert(name.to_string(), Style::from_css(css));
            continue;
        }
        let (name, value, class) = match node(line) {
            Ok(parts) => parts,
            Err(m) => return fail(c, at, m, HINT),
        };
        if name.is_empty() {
            return fail(c, at, "the part has no name".into(), HINT);
        }
        while open.last().is_some_and(|(i, _)| *i >= indent) {
            open.pop();
        }
        Limits::check("the nesting of parts", open.len() + 1, limits.max_depth)?;
        count += 1;
        Limits::check("the number of parts", count, limits.max_nodes)?;
        let path: Vec<usize> = open.iter().map(|(_, place)| *place).collect();
        if let Some((last, before)) = path.split_last() {
            let parent = &list_at(&mut t.nodes, before)[*last];
            if parent.value.is_some() {
                let message = format!(
                    "this line stands further in than \"{}\", but a part with a value has no parts of its own",
                    excerpt(&parent.label)
                );
                return fail(
                    c,
                    at,
                    message,
                    "leave out that value, or move this line to the left; a tab counts as one space",
                );
            }
        }
        let list = list_at(&mut t.nodes, &path);
        let place = list.len();
        list.push(TreemapNode {
            label: name.to_string(),
            value,
            children: Vec::new(),
            classes: class.into_iter().map(str::to_string).collect(),
        });
        let mut pointer = String::new();
        for (depth, i) in path.iter().chain([&place]).enumerate() {
            pointer.push_str(if depth == 0 { "/nodes/" } else { "/children/" });
            pointer.push_str(&i.to_string());
        }
        marks.at(pointer, at);
        open.push((indent, place));
    }
    Ok(Diagram::Treemap(t))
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

    fn treemap(src: &str) -> Treemap {
        match read(src, &Limits::default()).unwrap().diagram {
            Diagram::Treemap(t) => t,
            other => panic!("not a treemap: {other:?}"),
        }
    }

    #[test]
    fn reads_groups_tiles_values_and_classes() {
        let t = treemap(
            "treemap-beta\n\"Category A\"\n    \"Item A1\": 10\n    \"Item: A2\", 1,000.5:::big\n    Group\n        Plain leaf: 3\n\"Category B\":::other\n    Item B1: 15\nclassDef big fill:#f96,stroke:#000;\n",
        );
        assert_eq!(t.nodes.len(), 2);
        let a = &t.nodes[0];
        assert_eq!((a.label.as_str(), a.value), ("Category A", None));
        assert_eq!(a.children.len(), 3);
        assert_eq!(
            (a.children[0].label.as_str(), a.children[0].value),
            ("Item A1", Some(10.0))
        );
        assert_eq!(
            (a.children[1].label.as_str(), a.children[1].value),
            ("Item: A2", Some(1000.5))
        );
        assert_eq!(a.children[1].classes, ["big"]);
        assert_eq!(a.children[2].children[0].label, "Plain leaf");
        assert_eq!(a.children[2].children[0].value, Some(3.0));
        assert_eq!(t.nodes[1].classes, ["other"]);
        assert_eq!(t.nodes[1].children[0].value, Some(15.0));
        assert!(t.classes["big"].fill.is_some());
    }

    #[test]
    fn says_what_is_wrong() {
        for (src, word) in [
            ("treemap\n\"a\n", "not closed"),
            ("treemap\n\"a\": ten\n", "not a number"),
            ("treemap\n\"a\" 10\n", "after the name"),
            ("treemap\n\"\": 1\n", "no name"),
        ] {
            let e = read(src, &Limits::default()).unwrap_err().to_string();
            assert!(e.contains(word) && e.contains("line 2"), "{src}: {e}");
        }
    }
}
