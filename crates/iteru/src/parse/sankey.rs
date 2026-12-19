//! Reads sankey diagrams: `sankey`.

use super::{Cursor, Marks, accessibility, excerpt};
use crate::error::Result;
use crate::limits::Limits;
use crate::model::{Diagram, Meta, Sankey, SankeyLink};

const HINT: &str =
    "write a flow like this: Source,Target,10   and put a name with a comma in \"quotes\"";

/// The fields of a line with commas between them. A field in quotes may
/// hold commas, and two quotes in it stand for one.
fn fields(line: &str) -> std::result::Result<Vec<String>, &'static str> {
    let mut out = Vec::new();
    let mut chars = line.chars().peekable();
    loop {
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        let mut field = String::new();
        if chars.peek() == Some(&'"') {
            chars.next();
            loop {
                match chars.next() {
                    Some('"') if chars.peek() == Some(&'"') => {
                        chars.next();
                        field.push('"');
                    }
                    Some('"') => break,
                    Some(ch) => field.push(ch),
                    None => return Err("a name in quotes is not closed"),
                }
            }
            while chars.peek().is_some_and(|c| c.is_whitespace()) {
                chars.next();
            }
            match chars.next() {
                None => {
                    out.push(field);
                    return Ok(out);
                }
                Some(',') => out.push(field),
                Some(_) => return Err("after a name in quotes comes a comma"),
            }
        } else {
            loop {
                match chars.next() {
                    Some(',') => {
                        out.push(field.trim().to_string());
                        break;
                    }
                    Some(ch) => field.push(ch),
                    None => {
                        out.push(field.trim().to_string());
                        return Ok(out);
                    }
                }
            }
        }
    }
}

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    if !c.eat_word("sankey-beta") {
        c.eat_word("sankey");
    }
    let mut s = Sankey::default();
    loop {
        c.skip_blank();
        if c.at_end() {
            break;
        }
        let at = c.pos();
        // A thing may be named like a keyword: a line that is a flow is one.
        let is_flow = fields(c.line_from(at).trim())
            .is_ok_and(|p| matches!(p.as_slice(), [_, _, v] if v.parse::<f64>().is_ok()));
        if !is_flow && accessibility(c, meta)? {
            continue;
        }
        let line = c.take_line().trim();
        let parts = match fields(line) {
            Ok(parts) => parts,
            Err(m) => return fail(c, at, m.to_string(), HINT),
        };
        let [source, target, value] = parts.as_slice() else {
            return fail(
                c,
                at,
                format!(
                    "a flow has three parts, this line has {}: \"{}\"",
                    parts.len(),
                    excerpt(line)
                ),
                HINT,
            );
        };
        let value = match value.parse::<f64>() {
            Ok(v) if v.is_finite() => v,
            _ => {
                return fail(
                    c,
                    at,
                    format!("\"{}\" is not a number", excerpt(value)),
                    HINT,
                );
            }
        };
        Limits::check("the number of flows", s.links.len() + 1, limits.max_edges)?;
        marks.at(format!("/links/{}", s.links.len()), at);
        s.links.push(SankeyLink {
            source: source.clone(),
            target: target.clone(),
            value,
        });
    }
    Ok(Diagram::Sankey(s))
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

    #[test]
    fn reads_flows_with_and_without_quotes() {
        let doc = read(
            "sankey-beta\n\nElectricity grid,Over generation / exports,104.453\n\"Heating, cooling\" , \"said \"\"homes\"\"\",113.726\nA,B,0\n",
            &Limits::default(),
        )
        .unwrap();
        let Diagram::Sankey(s) = doc.diagram else {
            panic!("not a sankey diagram")
        };
        assert_eq!(s.links.len(), 3);
        assert_eq!(s.links[0].source, "Electricity grid");
        assert_eq!(s.links[0].target, "Over generation / exports");
        assert_eq!(s.links[0].value, 104.453);
        assert_eq!(s.links[1].source, "Heating, cooling");
        assert_eq!(s.links[1].target, "said \"homes\"");
    }

    #[test]
    fn says_what_is_wrong() {
        for (src, word) in [
            ("sankey\nA,B\n", "three parts"),
            ("sankey\nA,B,C,4\n", "three parts"),
            ("sankey\nA,B,much\n", "not a number"),
            ("sankey\n\"A,B,3\n", "not closed"),
            ("sankey\n\"A\"x,B,3\n", "comes a comma"),
        ] {
            let e = read(src, &Limits::default()).unwrap_err().to_string();
            assert!(e.contains(word) && e.contains("line 2"), "{src}: {e}");
        }
    }
}
