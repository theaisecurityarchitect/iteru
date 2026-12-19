//! Reads diagrams inside a node of another: `mermaid id["Title"] { ... }`.

use super::{Cursor, unquote};
use crate::error::{Error, Result};
use crate::limits::Limits;
use crate::model::{Document, Embedded};

/// A diagram with the node it stands in.
pub(super) struct Block {
    pub id: String,
    pub title: Option<String>,
    pub diagram: Box<Embedded>,
}

/// The name and the title in a line that opens a diagram, if it is one.
pub(super) fn opens(line: &str) -> Option<(&str, Option<&str>)> {
    let rest = line.trim().strip_prefix("mermaid")?;
    let rest = rest
        .strip_prefix([' ', '\t'])?
        .trim_start()
        .strip_suffix('{')?
        .trim_end();
    let end = rest
        .find(|ch: char| ch == '[' || ch.is_whitespace())
        .unwrap_or(rest.len());
    let (id, rest) = (&rest[..end], rest[end..].trim_start());
    if id.is_empty() || id.contains(['"', '(', '{', '}', '|', '>', ';']) {
        return None;
    }
    if rest.is_empty() {
        return Some((id, None));
    }
    let title = rest.strip_prefix('[')?.strip_suffix(']')?;
    Some((id, Some(unquote(title)).filter(|t| !t.is_empty())))
}

/// Where the line starts that closes the diagram in `body`: the first that
/// starts with `}` and closes no line of the diagram that ends with `{`.
pub(super) fn closes(body: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut at = 0;
    for line in body.split_inclusive('\n') {
        let text = line.trim();
        if text.starts_with('}') {
            if depth == 0 {
                return Some(at);
            }
            depth -= 1;
        }
        if text.ends_with('{') {
            depth += 1;
        }
        at += line.len();
    }
    None
}

/// Reads the diagram that starts here, if one does.
pub(super) fn read(c: &mut Cursor<'_>, limits: &Limits) -> Result<Option<Block>> {
    let start = c.pos();
    let line = c.line_from(start);
    let Some((id, title)) = opens(line) else {
        return Ok(None);
    };
    let fail = |c: &Cursor<'_>, message: String, hint: &str| {
        Err(Error::input(c.problem_at(start, message).hint(hint)))
    };
    let Some(inner) = limits.max_embedded.checked_sub(1) else {
        return Err(Error::Limit(
            "the nesting of diagrams in nodes of other diagrams is too deep".into(),
        ));
    };
    if let Some(t) = title {
        Limits::check(
            "the length of a label in characters",
            t.chars().count(),
            limits.max_label_chars,
        )?;
    }
    let body_at = (start + line.len() + 1).min(start + c.rest().len());
    let rest = &c.rest()[body_at - start..];
    let Some(end) = closes(rest) else {
        return fail(
            c,
            "the diagram that starts here is not closed".into(),
            "end it with a line that starts with }",
        );
    };
    let body = &rest[..end];
    // The space all lines have in front is not part of the diagram.
    let indent = body
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start_matches([' ', '\t']).len())
        .min()
        .unwrap_or(0);
    let mut text = String::with_capacity(body.len());
    for l in body.lines() {
        text.push_str(l.get(indent..).unwrap_or(""));
        text.push('\n');
    }
    let limits = Limits {
        max_embedded: inner,
        ..limits.clone()
    };
    let doc: Document = match super::parse(&text, &limits) {
        Ok(doc) => doc,
        Err(Error::Input(problems)) => {
            let (first, _) = c.line_col(body_at);
            return Err(Error::Input(
                problems
                    .into_iter()
                    .map(|mut p| {
                        if p.line > 0 {
                            p.line += first - 1;
                            p.column += indent;
                        } else {
                            p.message = crate::error::printable(&format!(
                                "in the diagram in \"{id}\": {}",
                                p.message
                            ));
                            (p.line, p.column) = c.line_col(start);
                        }
                        p
                    })
                    .collect(),
            ));
        }
        Err(other) => return Err(other),
    };
    let block = Block {
        id: id.to_string(),
        title: title.map(str::to_string),
        diagram: Box::new(Embedded(doc)),
    };
    c.set_pos(body_at + end);
    c.skip_space();
    c.bump();
    Ok(Some(block))
}
