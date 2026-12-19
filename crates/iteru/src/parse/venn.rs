//! Reads Venn diagrams in the Mermaid notation.

use super::{Cursor, Marks, accessibility, excerpt, unquote};
use crate::error::{Result, suggest};
use crate::geom::Color;
use crate::limits::Limits;
use crate::model::{Diagram, Meta, Style, Venn, VennSet, VennText, VennUnion};

const HINT: &str = "write lines like: set A[\"Alpha\"]:20, union A,B[\"Both\"]:3, text A1[\"More\"], style A fill:#f96";

/// A name, bare or in quotes.
fn name(c: &mut Cursor<'_>) -> Result<String> {
    c.skip_space();
    let at = c.pos();
    if c.eat("\"") {
        let text = c.take_while(|ch| ch != '"' && ch != '\n').to_string();
        if !c.eat("\"") {
            return fail(c, at, "the name is not closed with its quote".into(), HINT);
        }
        return Ok(text);
    }
    let text = c.take_while(|ch| ch.is_alphanumeric() || ch == '_' || ch == '-');
    if text.is_empty() {
        return fail(c, at, "a name is missing here".into(), HINT);
    }
    Ok(text.to_string())
}

fn names(c: &mut Cursor<'_>) -> Result<Vec<String>> {
    let mut list = vec![name(c)?];
    loop {
        let at = c.pos();
        c.skip_space();
        if !c.eat(",") {
            c.set_pos(at);
            return Ok(list);
        }
        Limits::check("the number of names", list.len() + 1, 64)?;
        list.push(name(c)?);
    }
}

/// Reads `["Text"]` and `:20`, both of which may be missing.
fn tail(c: &mut Cursor<'_>, sized: bool) -> Result<(Option<String>, Option<f64>)> {
    let mut label = None;
    let mut size = None;
    c.skip_space();
    let at = c.pos();
    if c.eat("[") {
        c.skip_space();
        let text = if c.eat("\"") {
            let t = c.take_while(|ch| ch != '"' && ch != '\n');
            c.eat("\"");
            c.skip_space();
            t
        } else {
            c.take_while(|ch| ch != ']' && ch != '\n').trim()
        };
        if !c.eat("]") {
            return fail(c, at, "the text is not closed with ]".into(), HINT);
        }
        label = Some(text.to_string()).filter(|t| !t.is_empty());
        c.skip_space();
    }
    let at = c.pos();
    if sized && c.eat(":") {
        c.skip_space();
        let word = c.take_while(|ch| !ch.is_whitespace());
        match word.parse::<f64>() {
            Ok(v) if v.is_finite() && v > 0.0 => size = Some(v),
            _ => {
                let m = format!("\"{}\" is not a size", excerpt(word));
                return fail(
                    c,
                    at,
                    m,
                    "after the : comes a number above 0, as in set A:20",
                );
            }
        }
    }
    c.skip_space();
    if c.starts_with("%%") {
        c.take_line();
    } else if !c.at_line_end() {
        let m = format!("cannot read \"{}\" here", excerpt(c.rest()));
        return c.fail(m, Some(HINT));
    }
    Ok((label, size))
}

/// Where the texts that follow belong.
#[derive(Clone, Copy)]
enum At {
    Set(usize),
    Union(usize),
}

/// Reads a style; `fill-opacity` thins the fill alone.
fn style(css: &str) -> (Style, Option<f64>) {
    let thin = css
        .split([',', ';'])
        .filter_map(|p| p.split_once(':'))
        .filter(|(k, _)| k.trim() == "fill-opacity")
        .find_map(|(_, v)| v.trim().parse::<f64>().ok())
        .filter(|v| (0.0..=1.0).contains(v));
    (Style::from_css(css), thin)
}

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    let _ = c.eat_word("venn-beta") || c.eat_word("venn");
    let mut d = Venn::default();
    let mut here: Option<At> = None;
    let mut texts = 0usize;
    // Styles come after what they are for, but need not: they wait.
    let mut styles: Vec<(usize, Vec<String>, Style, Option<f64>)> = Vec::new();
    loop {
        c.skip_blank();
        if c.at_end() {
            break;
        }
        if accessibility(c, meta)? {
            continue;
        }
        let at = c.pos();
        let word = c.take_while(char::is_alphabetic);
        match word {
            "title" => meta.title = Some(unquote(c.take_line()).to_string()),
            "set" => {
                let id = name(c)?;
                let (label, size) = tail(c, true)?;
                Limits::check("the number of sets", d.sets.len() + 1, limits.max_nodes)?;
                marks.at(format!("/sets/{}", d.sets.len()), at);
                here = Some(At::Set(d.sets.len()));
                d.sets.push(VennSet {
                    id,
                    label,
                    size,
                    ..VennSet::default()
                });
            }
            "union" => {
                let sets = names(c)?;
                let (label, size) = tail(c, true)?;
                Limits::check("the number of unions", d.unions.len() + 1, limits.max_nodes)?;
                marks.at(format!("/unions/{}", d.unions.len()), at);
                here = Some(At::Union(d.unions.len()));
                d.unions.push(VennUnion {
                    sets,
                    label,
                    size,
                    ..VennUnion::default()
                });
            }
            "text" => {
                let id = name(c)?;
                let (label, _) = tail(c, false)?;
                texts += 1;
                Limits::check("the number of texts", texts, limits.max_nodes)?;
                let (path, list) = match here {
                    Some(At::Set(i)) => (format!("/sets/{i}"), &mut d.sets[i].texts),
                    Some(At::Union(i)) => (format!("/unions/{i}"), &mut d.unions[i].texts),
                    None => {
                        return fail(
                            c,
                            at,
                            "a text stands below the set or union it belongs to".into(),
                            HINT,
                        );
                    }
                };
                marks.at(format!("{path}/texts/{}", list.len()), at);
                list.push(VennText {
                    id,
                    label,
                    style: Style::default(),
                });
            }
            "style" => {
                let list = names(c)?;
                let (st, thin) = style(c.take_line());
                Limits::check("the number of styles", styles.len() + 1, limits.max_nodes)?;
                styles.push((at, list, st, thin));
            }
            _ => {
                let line = c.line_from(at);
                let hint = suggest(word, ["set", "union", "text", "style", "title"]);
                return fail(
                    c,
                    at,
                    format!("cannot read \"{}\"", excerpt(line.trim())),
                    hint.as_deref().unwrap_or(HINT),
                );
            }
        }
    }
    for (at, list, st, thin) in styles {
        let lay = |own: &mut Style| {
            own.apply(&st);
            if let (Some(t), Some(f)) = (thin, own.fill) {
                own.fill = Some(Color::with_alpha(f, t));
            }
        };
        let mut sorted = list.clone();
        sorted.sort_unstable();
        let mut found = false;
        if list.len() > 1 {
            for u in &mut d.unions {
                let mut sets = u.sets.clone();
                sets.sort_unstable();
                if sets == sorted {
                    lay(&mut u.style);
                    found = true;
                }
            }
        } else {
            let all = d
                .sets
                .iter_mut()
                .map(|s| (&mut s.texts, Some((&s.id, &mut s.style))))
                .chain(d.unions.iter_mut().map(|u| (&mut u.texts, None)));
            for (texts, set) in all {
                if let Some((_, own)) = set.filter(|(id, _)| **id == list[0]) {
                    lay(own);
                    found = true;
                }
                for t in texts.iter_mut().filter(|t| t.id == list[0]) {
                    lay(&mut t.style);
                    found = true;
                }
            }
        }
        if !found {
            return fail(
                c,
                at,
                format!("there is nothing named \"{}\"", excerpt(&list.join(","))),
                "a style names a set, a union as it is written, or a text",
            );
        }
    }
    Ok(Diagram::Venn(d))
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
    fn reads_sets_unions_texts_and_styles() {
        let src = "venn-beta\n title \"Teams\"\n set A[\"Alpha\"]:20\n  text A1[\"React\"]\n set \"Foo Bar\"\n union A,\"Foo Bar\"[\"AB\"]:3.5\n  text AB1\n style A fill:#ff0000,fill-opacity:0.5\n style \"Foo Bar\",A color:#333\n style AB1 color:red\n";
        let doc = read(src, &Limits::default()).unwrap();
        assert_eq!(doc.meta.title.as_deref(), Some("Teams"));
        let Diagram::Venn(d) = doc.diagram else {
            panic!("not a Venn diagram");
        };
        assert_eq!(d.sets[0].size, Some(20.0));
        assert_eq!(d.sets[0].texts[0].label.as_deref(), Some("React"));
        assert_eq!(d.sets[0].style.fill.map(|f| f.a), Some(128));
        assert_eq!(d.unions[0].sets, ["A", "Foo Bar"]);
        assert_eq!(d.unions[0].size, Some(3.5));
        assert!(d.unions[0].style.color.is_some());
        assert!(d.unions[0].texts[0].style.color.is_some());
        for (body, word, line) in [
            ("set", "name is missing", "line 2"),
            ("set A:0", "not a size", "line 2"),
            ("set A[\"x\"", "not closed", "line 2"),
            ("set A b", "cannot read", "line 2"),
            ("text A", "below the set", "line 2"),
            ("set A\nunion A,B", "no set named", "line 3"),
            ("set A\nunion A", "at least two", "line 3"),
            ("set A\nset A", "used twice", "line 3"),
            ("set A\nstyle B fill:red", "nothing named", "line 3"),
            ("unon A,B", "cannot read", "line 2"),
        ] {
            let e = read(&format!("venn\n{body}"), &Limits::default())
                .unwrap_err()
                .to_string();
            assert!(e.contains(word) && e.contains(line), "{body}: {e}");
        }
    }
}
