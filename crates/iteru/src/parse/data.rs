//! Reads data drawn as a diagram: `json` and `yaml`.

use super::{Cursor, Marks, accessibility, class_list, excerpt, listed, loose_value, yaml};
use crate::data::{Data, TWICE, read_path};
use crate::error::{Error, Problem, Result};
use crate::limits::Limits;
use crate::model::{DataEntry, DataTree, DataView, Diagram, Direction, Meta, Style};

fn fail<T>(c: &Cursor<'_>, at: usize, message: impl Into<String>, hint: &str) -> Result<T> {
    Err(Error::input(c.problem_at(at, message).hint(hint)))
}

/// Cuts paths separated by commas from the start of `text`. Returns them as
/// written, and what follows.
fn paths(text: &str) -> Option<(Vec<&str>, &str)> {
    let mut out = Vec::new();
    let mut rest = text;
    loop {
        let (_, tail) = read_path(rest)?;
        out.push(&rest[..rest.len() - tail.len()]);
        rest = tail.trim_start();
        match rest.strip_prefix(',') {
            Some(r) => rest = r.trim_start(),
            None => return Some((out, rest)),
        }
    }
}

/// The entry of a path, made if there is none.
fn entry<'d>(
    c: &Cursor<'_>,
    d: &'d mut DataTree,
    path: &str,
    at: usize,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<&'d mut DataEntry> {
    let i = match d.entries.iter().position(|e| e.path == path) {
        Some(i) => i,
        None => {
            // Each is looked for among all before it.
            if d.entries.len() >= limits.max_nodes.min(1000) {
                return fail(
                    c,
                    at,
                    "too many parts of the data have a style or a view",
                    "give them to the object around them",
                );
            }
            marks.at(format!("/entries/{}", d.entries.len()), at);
            d.entries.push(DataEntry {
                path: path.to_string(),
                ..DataEntry::default()
            });
            d.entries.len() - 1
        }
    };
    Ok(&mut d.entries[i])
}

/// Reads one of the lines that may stand above the data. Returns whether
/// there was one.
fn statement(
    c: &mut Cursor<'_>,
    d: &mut DataTree,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<bool> {
    let at = c.pos();
    let line = c.line_from(at);
    let (word, rest) = match line.find([' ', '\t']) {
        Some(i) => (&line[..i], line[i..].trim().trim_end_matches(';').trim()),
        None => (line, ""),
    };
    match word {
        "direction" => {
            let Some(dir) = Direction::parse(rest) else {
                return fail(
                    c,
                    at,
                    format!("\"{}\" is not a direction", excerpt(rest)),
                    "one of TB, BT, LR, RL",
                );
            };
            d.direction = Some(dir);
        }
        "classDef" => {
            let (names, css) = listed(rest);
            if names.is_empty() || css.is_empty() {
                return fail(
                    c,
                    at,
                    "a class needs a name and a style",
                    "write it like classDef hot fill:#f96",
                );
            }
            let style = Style::from_css(css);
            for name in names {
                Limits::check(
                    "the number of classes",
                    d.classes.len() + 1,
                    limits.max_nodes,
                )?;
                marks.at(format!("/classes/{name}"), at);
                d.classes.entry(name.to_string()).or_default().apply(&style);
            }
        }
        "class" | "style" => {
            let Some((names, what)) = paths(rest).filter(|(_, w)| !w.is_empty()) else {
                return fail(
                    c,
                    at,
                    format!("\"{word}\" needs a path and what it gets"),
                    "write it like style jobs.build fill:#eef or class jobs.build hot",
                );
            };
            Limits::check(
                "the number of paths in a line",
                names.len(),
                limits.max_edges,
            )?;
            let style = Style::from_css(if word == "style" { what } else { "" });
            let classes = class_list(if word == "class" { what } else { "" })?;
            for name in names {
                let e = entry(c, d, name, at, limits, marks)?;
                if word == "style" {
                    e.style.apply(&style);
                    continue;
                }
                for &class in &classes {
                    if !e.classes.iter().any(|have| have == class) {
                        Limits::check(
                            "the number of classes of one entry",
                            e.classes.len() + 1,
                            32,
                        )?;
                        e.classes.push(class.to_string());
                    }
                }
            }
        }
        _ => {
            // path@{ view: collapsed }
            let Some((names, tail)) = paths(line) else {
                return Ok(false);
            };
            let Some(props) = tail.strip_prefix('@').filter(|t| t.starts_with('{')) else {
                return Ok(false);
            };
            let view = match loose_value(props.trim().trim_end_matches(';')) {
                Some(serde_json::Value::Object(o)) if o.len() == 1 => o
                    .get("view")
                    .and_then(|v| v.as_str())
                    .and_then(DataView::parse),
                _ => None,
            };
            let Some(view) = view else {
                return fail(
                    c,
                    at,
                    format!("cannot read \"{}\"", excerpt(tail)),
                    "write it like jobs.build@{ view: collapsed }, or with expanded",
                );
            };
            for name in names {
                entry(c, d, name, at, limits, marks)?.view = Some(view);
            }
        }
    }
    c.take_line();
    Ok(true)
}

/// Reads the rest of the text as JSON.
fn json(c: &mut Cursor<'_>, limits: &Limits) -> Result<Data> {
    let start = c.pos();
    let rest = c.rest();
    let mut found = serde_json::Deserializer::from_str(rest).into_iter::<Data>();
    let first = found.next();
    let end = found.byte_offset();
    // Lines about the look may follow the data.
    let data = match first {
        Some(Ok(data)) => {
            c.set_pos(start + end);
            return Ok(data);
        }
        Some(Err(e)) => Err(e),
        None => serde_json::from_str::<Data>(rest),
    };
    data.map_err(|e| {
        let said = e.to_string();
        if said.starts_with("recursion limit exceeded") {
            return Error::limit("the nesting of the data", limits.max_depth);
        }
        // Its lines and columns, counted in bytes, start with the data.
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
        let (line, column) = c.line_col(start + inner);
        Error::input(if said.starts_with(TWICE) {
            Problem::at(line, column, said).hint("write every key of an object once")
        } else {
            Problem::at(line, column, format!("this is not valid JSON: {said}")).hint_opt(
                rest.starts_with(|c: char| c.is_alphabetic())
                    .then(|| "data that is not JSON may be YAML: start with yaml".into()),
            )
        })
    })
}

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    let word = c.take_while(|ch| ch.is_alphanumeric() || ch == '-');
    let is_yaml = word.starts_with("yaml");
    c.skip_space();
    if !c.at_line_end() {
        let rest = excerpt(c.line_from(c.pos()));
        return c.fail(
            format!("cannot read \"{rest}\" here"),
            Some("the data starts on the next line"),
        );
    }
    let mut d = DataTree::default();
    loop {
        c.skip_blank();
        if c.at_end() {
            return c.fail(
                "there is no data here",
                Some("write it below the first line"),
            );
        }
        if accessibility(c, meta)? || statement(c, &mut d, limits, marks)? {
            continue;
        }
        if is_yaml {
            // The indent of the first line counts.
            let at = c.pos();
            c.set_pos(at - (c.line_col(at).1 - 1));
        }
        break;
    }
    d.data = if is_yaml {
        yaml::read(c, limits)?
    } else {
        json(c, limits)?
    };
    marks.at("/data".into(), 0);
    loop {
        c.skip_blank();
        if c.at_end() {
            break;
        }
        let at = c.pos();
        if !statement(c, &mut d, limits, marks)? {
            let rest = excerpt(c.line_from(at));
            return fail(
                c,
                at,
                format!("cannot read \"{rest}\" after the data"),
                "there is one value; lines with class, style or path@{ view: collapsed } may follow",
            );
        }
    }
    c.set_pos(c.pos() + c.rest().len());
    Ok(Diagram::Data(d))
}
