//! Reads pie charts: `pie`.

use super::{Cursor, Marks, accessibility, excerpt};
use crate::error::Result;
use crate::limits::Limits;
use crate::model::{Diagram, Meta, Pie, Slice};

const EXAMPLE: &str = "write a slice like this: \"Dogs\" : 40";

/// Reads `title ...` if it starts here.
fn title(c: &mut Cursor<'_>, meta: &mut Meta) -> bool {
    if !c.eat_word("title") {
        return false;
    }
    let text = c.take_line().trim();
    if !text.is_empty() {
        meta.title = Some(text.to_string());
    }
    true
}

/// Reads one slice: a label in quotes, a colon and a number.
fn slice(c: &mut Cursor<'_>) -> Result<Slice> {
    let Some(quote) = c.peek().filter(|q| matches!(q, '"' | '\'')) else {
        let word = c.clone().take_while(|ch| !ch.is_whitespace());
        return c.fail(
            format!("\"{}\" is not a part of a pie chart", excerpt(word)),
            Some(EXAMPLE),
        );
    };
    c.bump();
    let rest = c.rest();
    let Some(end) = rest.find(quote).filter(|e| !rest[..*e].contains('\n')) else {
        return c.fail("the label in quotes is not closed", Some(EXAMPLE));
    };
    let label = rest[..end].to_string();
    c.set_pos(c.pos() + end + 1);
    c.skip_space();
    if !c.eat(":") {
        return c.fail("a colon and a number follow the label", Some(EXAMPLE));
    }
    c.skip_space();
    let at = c.pos();
    let word = c.take_while(|ch| !ch.is_whitespace());
    let plain = !word.is_empty()
        && word
            .chars()
            .all(|ch| ch.is_ascii_digit() || matches!(ch, '.' | '-' | '+'));
    let value = word.parse::<f64>().ok().filter(|v| plain && v.is_finite());
    let Some(value) = value else {
        c.set_pos(at);
        return c.fail(
            if word.is_empty() {
                "the number of the slice is missing".to_string()
            } else {
                format!("\"{}\" is not a number", excerpt(word))
            },
            Some(EXAMPLE),
        );
    };
    if value < 0.0 {
        c.set_pos(at);
        return c.fail(
            "a slice cannot be less than nothing",
            Some("write a number that is not negative"),
        );
    }
    c.skip_space();
    if !c.at_line_end() {
        let more = c.clone().take_line();
        return c.fail(
            format!("\"{}\" is too much after the number", excerpt(more.trim())),
            Some(if more.trim_start().starts_with("%%") {
                "a comment that starts with %% stands on a line of its own"
            } else {
                "write one slice on each line"
            }),
        );
    }
    Ok(Slice { label, value })
}

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    c.eat_word("pie");
    let mut pie = Pie::default();
    // "showData" and the title may stand on the first line.
    c.skip_space();
    if c.eat_word("showData") {
        pie.show_data = true;
        c.skip_space();
    }
    if !title(c, meta) && !c.at_line_end() {
        let more = c.clone().take_line();
        return c.fail(
            format!("\"{}\" cannot follow \"pie\"", excerpt(more.trim())),
            Some("after \"pie\" come \"showData\" and \"title\" with a text, or nothing"),
        );
    }
    loop {
        c.skip_blank();
        if c.at_end() {
            break;
        }
        if accessibility(c, meta)? || title(c, meta) {
            continue;
        }
        if c.eat_word("showData") {
            pie.show_data = true;
            continue;
        }
        Limits::check(
            "the number of slices",
            pie.slices.len() + 1,
            limits.max_nodes,
        )?;
        marks.at(format!("/slices/{}", pie.slices.len()), c.pos());
        pie.slices.push(slice(c)?);
    }
    Ok(Diagram::Pie(pie))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Document;

    fn read(src: &str) -> (Meta, Pie) {
        match crate::parse::parse(src, &Limits::default()) {
            Ok(Document {
                meta,
                diagram: Diagram::Pie(p),
            }) => (meta, p),
            other => panic!("{other:?}"),
        }
    }

    fn problem(src: &str) -> crate::error::Problem {
        crate::parse::parse(src, &Limits::default())
            .unwrap_err()
            .problems()[0]
            .clone()
    }

    #[test]
    fn slices_title_and_data() {
        let (meta, p) = read(
            "pie showData title Pets we know\n  \"Dogs\" : 386\n  'Cats':85.5\n \"Rats\" : .5\n",
        );
        assert_eq!(meta.title.as_deref(), Some("Pets we know"));
        assert!(p.show_data);
        let got: Vec<(&str, f64)> = p
            .slices
            .iter()
            .map(|s| (s.label.as_str(), s.value))
            .collect();
        assert_eq!(got, [("Dogs", 386.0), ("Cats", 85.5), ("Rats", 0.5)]);

        let (meta, p) = read(
            "pie\n  title On its own line\n  accTitle: Short\n  accDescr: Longer\n  \"A: with a colon\" : 1\n  \"\" : 0",
        );
        assert_eq!(meta.title.as_deref(), Some("On its own line"));
        assert_eq!(meta.acc_title.as_deref(), Some("Short"));
        assert_eq!(meta.acc_descr.as_deref(), Some("Longer"));
        assert!(!p.show_data);
        assert_eq!(p.slices[0].label, "A: with a colon");
        assert_eq!(p.slices[1].value, 0.0);

        let (meta, p) = read("pie title Only a title");
        assert_eq!(meta.title.as_deref(), Some("Only a title"));
        assert!(p.slices.is_empty());
        let (_, p) = read("pie\n showData\n \"A\" : 2");
        assert!(p.show_data);
    }

    #[test]
    fn errors_say_what_to_write() {
        let p = problem("pie\n  Dogs : 3");
        assert_eq!((p.line, p.column), (2, 3));
        assert!(p.message.contains("Dogs"), "{}", p.message);
        assert!(p.hint.unwrap().contains("\"Dogs\" : 40"));
        let p = problem("pie\n  \"Dogs : 3");
        assert!(p.message.contains("not closed"), "{}", p.message);
        let p = problem("pie\n  \"Dogs\" 3");
        assert!(p.message.contains("colon"), "{}", p.message);
        let p = problem("pie\n  \"Dogs\" : ");
        assert!(p.message.contains("missing"), "{}", p.message);
        let p = problem("pie\n  \"Dogs\" : many");
        assert!(p.message.contains("not a number"), "{}", p.message);
        for odd in ["inf", "NaN", "1e400", "1e5", "0x10", "1,5"] {
            let p = problem(&format!("pie\n  \"Dogs\" : {odd}"));
            assert!(p.message.contains("not a number"), "{odd}: {}", p.message);
        }
        let p = problem("pie\n  \"Dogs\" : -3");
        assert!(p.message.contains("less than nothing"), "{}", p.message);
        assert_eq!((p.line, p.column), (2, 12));
        let p = problem("pie\n  \"Dogs\" : 3 \"Cats\" : 4");
        assert!(p.message.contains("too much"), "{}", p.message);
        let p = problem("pie chart\n  \"Dogs\" : 3");
        assert!(p.message.contains("cannot follow"), "{}", p.message);
        let p = problem("pie\n  \"Dogs\" : 9999999999999999999");
        assert!(
            p.message.contains("slice \"Dogs\"") || p.message.contains("slice 1"),
            "{}",
            p.message
        );
    }
}
