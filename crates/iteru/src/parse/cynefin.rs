//! Reads Cynefin diagrams in the Mermaid notation.

use super::{Cursor, Marks, accessibility, excerpt, uncommented, unquote};
use crate::error::{Result, suggest};
use crate::limits::Limits;
use crate::model::{Cynefin, CynefinDomain, CynefinMove, Diagram, Meta};

const HINT: &str = "name a domain (complex, complicated, clear, chaotic or confusion), then write its entries in quotes below it, or write: complex --> clear : \"Text\"";
const DOMAINS: &[&str] = &["complex", "complicated", "clear", "chaotic", "confusion"];

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    let _ = c.eat_word("cynefin-beta") || c.eat_word("cynefin");
    let mut d = Cynefin::default();
    let mut here: Option<CynefinDomain> = None;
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
        let line = uncommented(c.take_line()).trim();
        if line.starts_with('"') {
            let text = unquote(line);
            if text.contains('"') || line.len() < 2 || !line.ends_with('"') {
                return fail(
                    c,
                    at,
                    "this entry is not closed with its quote".into(),
                    HINT,
                );
            }
            let Some(domain) = here else {
                return fail(c, at, "an entry stands below its domain".into(), HINT);
            };
            count += 1;
            Limits::check("the number of entries", count, limits.max_nodes)?;
            let (name, list) = match domain {
                CynefinDomain::Complex => ("complex", &mut d.complex),
                CynefinDomain::Complicated => ("complicated", &mut d.complicated),
                CynefinDomain::Clear => ("clear", &mut d.clear),
                CynefinDomain::Chaotic => ("chaotic", &mut d.chaotic),
                CynefinDomain::Confusion => ("confusion", &mut d.confusion),
            };
            marks.at(format!("/{name}/{}", list.len()), at);
            list.push(text.to_string());
            continue;
        }
        if let Some((from, rest)) = line.split_once("-->") {
            let (to, label) = match rest.split_once(':') {
                Some((to, l)) => (to, Some(unquote(l).to_string())),
                None => (rest, None),
            };
            let mut ends = [CynefinDomain::Clear; 2];
            for (end, word) in ends.iter_mut().zip([from.trim(), to.trim()]) {
                let Some(found) = CynefinDomain::parse(word) else {
                    let hint = suggest(word, DOMAINS.iter().copied());
                    return fail(
                        c,
                        at,
                        format!("\"{}\" is not a domain", excerpt(word)),
                        hint.as_deref().unwrap_or(HINT),
                    );
                };
                *end = found;
            }
            // Mermaid skips a move to where it starts, and so does Iteru.
            if ends[0] == ends[1] {
                continue;
            }
            marks.at(format!("/transitions/{}", d.transitions.len()), at);
            d.transitions.push(CynefinMove {
                from: ends[0],
                to: ends[1],
                label: label.filter(|l| !l.is_empty()),
            });
            Limits::check(
                "the number of transitions",
                d.transitions.len(),
                limits.max_edges,
            )?;
            continue;
        }
        if let Some(t) = line
            .strip_prefix("title")
            .filter(|t| t.starts_with([' ', '\t']))
        {
            meta.title = Some(unquote(t).to_string());
            continue;
        }
        match CynefinDomain::parse(line) {
            Some(found) => here = Some(found),
            None => {
                let hint = suggest(line, DOMAINS.iter().copied());
                return fail(
                    c,
                    at,
                    format!("cannot read \"{}\"", excerpt(line)),
                    hint.as_deref().unwrap_or(HINT),
                );
            }
        }
    }
    Ok(Diagram::Cynefin(d))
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
    fn reads_domains_entries_and_moves() {
        let src = "cynefin-beta\n title Work\n complex\n  \"Look: why?\"\n  \"Try\"\n clear\n confusion\n \"What?\"\n complex\n \"More\"\n complex --> complicated : \"Found: a pattern\"\n clear-->chaotic\n clear --> clear\n";
        let doc = read(src, &Limits::default()).unwrap();
        assert_eq!(doc.meta.title.as_deref(), Some("Work"));
        let Diagram::Cynefin(d) = doc.diagram else {
            panic!("not a Cynefin diagram");
        };
        assert_eq!(d.complex, ["Look: why?", "Try", "More"]);
        assert_eq!(d.confusion, ["What?"]);
        assert_eq!(d.transitions.len(), 2);
        assert_eq!(d.transitions[0].label.as_deref(), Some("Found: a pattern"));
        for (body, word, line) in [
            ("\"x\"", "below its domain", "line 2"),
            ("clear\n\"x", "not closed", "line 3"),
            ("complx", "cannot read", "line 2"),
            ("clear --> simpel", "not a domain", "line 2"),
        ] {
            let e = read(&format!("cynefin\n{body}"), &Limits::default())
                .unwrap_err()
                .to_string();
            assert!(e.contains(word) && e.contains(line), "{body}: {e}");
        }
    }
}
