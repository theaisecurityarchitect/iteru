//! Reads requirement diagrams in the Mermaid notation.

use std::collections::HashMap;

use super::{Cursor, Marks, accessibility, excerpt, unquote};
use crate::error::Result;
use crate::limits::Limits;
use crate::model::{
    Diagram, Direction, Meta, Requirement, RequirementElement, RequirementLink,
    RequirementRelation, RequirementType, Requirements, Risk, Style, VerifyMethod,
};

const HINT: &str = "write a box as: requirement name { id: 1 ... } or element name { type: ... }, and a relation as: name - satisfies -> name";

/// The words that start a requirement.
const TYPES: &[(&str, RequirementType)] = &[
    ("requirement", RequirementType::Requirement),
    ("functionalRequirement", RequirementType::Functional),
    ("interfaceRequirement", RequirementType::Interface),
    ("performanceRequirement", RequirementType::Performance),
    ("physicalRequirement", RequirementType::Physical),
    ("designConstraint", RequirementType::Design),
];

/// A name as written: without its quotes.
fn name_of(s: &str) -> &str {
    unquote(s.trim())
}

/// Where a name in quotes at the start of `s` ends, or 0.
fn quoted_end(s: &str) -> usize {
    match s.strip_prefix('"').and_then(|r| r.find('"')) {
        Some(i) => i + 2,
        None => 0,
    }
}

/// Cuts a name from the classes after it: `name:::a,b`.
fn with_classes(s: &str) -> (&str, Vec<String>) {
    let skip = quoted_end(s);
    match s[skip..].split_once(":::") {
        Some((more, classes)) => (
            name_of(&s[..skip + more.len()]),
            classes
                .split(',')
                .map(str::trim)
                .filter(|c| !c.is_empty())
                .map(str::to_string)
                .collect(),
        ),
        None => (name_of(s), Vec::new()),
    }
}

/// The parts of a relation, `from - type -> to` or `to <- type - from`, as
/// from, type and to.
fn relation(line: &str) -> Option<(&str, &str, &str)> {
    let skip = quoted_end(line);
    let tail = &line[skip..];
    let back = tail.find("<-");
    let forth = tail.find("->");
    match (back, forth) {
        (Some(i), f) if f.is_none_or(|f| i < f) => {
            let to = &line[..skip + i];
            let (ty, from) = tail[i + 2..].split_once('-')?;
            Some((name_of(from), ty.trim(), name_of(to)))
        }
        (_, Some(i)) => {
            let to = &tail[i + 2..];
            let before = &tail[..i];
            let dash = before.rfind('-')?;
            let from = &line[..skip + dash];
            Some((name_of(from), before[dash + 1..].trim(), name_of(to)))
        }
        _ => None,
    }
}

/// Where a box stands.
#[derive(Clone, Copy)]
enum At {
    Requirement(usize),
    Element(usize),
}

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    c.eat_word("requirementDiagram");
    let mut d = Requirements::default();
    let mut known: HashMap<String, At> = HashMap::new();
    // Styles and classes may be given before the box they belong to.
    let mut later: Vec<(usize, String, Vec<String>, Style)> = Vec::new();
    loop {
        c.skip_blank();
        if c.at_end() {
            break;
        }
        if accessibility(c, meta)? {
            continue;
        }
        let at = c.pos();
        let line = c.take_line().trim().trim_end_matches(';').trim();
        let (word, rest) = match line.find([' ', '\t']) {
            Some(i) => (&line[..i], line[i..].trim()),
            None => (line, ""),
        };
        // A relation first: a box may be named like a word of the notation.
        if let Some((from, ty, to)) = relation(line) {
            let Some(ty) = RequirementLink::parse(ty) else {
                return fail(
                    c,
                    at,
                    format!(
                        "\"{}\" is not a relation; the relations are {}",
                        excerpt(ty),
                        RequirementLink::NAMES.join(", ")
                    ),
                    HINT,
                );
            };
            if from.is_empty() || to.is_empty() {
                return fail(c, at, "a name is missing in the relation".into(), HINT);
            }
            Limits::check(
                "the number of relations",
                d.relations.len() + 1,
                limits.max_edges,
            )?;
            marks.at(format!("/relations/{}", d.relations.len()), at);
            d.relations.push(RequirementRelation {
                from: from.to_string(),
                to: to.to_string(),
                ty,
            });
            continue;
        }
        if word == "direction" {
            match Direction::parse(rest) {
                Some(dir) => d.direction = Some(dir),
                None => {
                    return fail(
                        c,
                        at,
                        format!("\"{}\" is not a direction", excerpt(rest)),
                        "one of TB, BT, LR, RL",
                    );
                }
            }
            continue;
        }
        let ty = TYPES.iter().find(|(w, _)| *w == word).map(|(_, t)| *t);
        if ty.is_some() || word == "element" {
            let (head, open) = match rest.split_once('{') {
                Some((head, tail)) => (head.trim(), Some(tail)),
                None => (rest, None),
            };
            let (name, classes) = with_classes(head);
            if name.is_empty() {
                return fail(c, at, format!("a name is missing after {word}"), HINT);
            }
            let Some(tail) = open else {
                return fail(c, at, "a { is missing after the name".into(), HINT);
            };
            let fields = body(c, at, tail)?;
            let count = d.requirements.len() + d.elements.len() + 1;
            Limits::check(
                "the number of requirements and elements",
                count,
                limits.max_nodes,
            )?;
            if known.contains_key(name) {
                return fail(
                    c,
                    at,
                    format!("the name \"{}\" is used twice", excerpt(name)),
                    "give every requirement and element its own name",
                );
            }
            if let Some(ty) = ty {
                let mut r = Requirement {
                    id: name.to_string(),
                    ty,
                    classes,
                    ..Requirement::default()
                };
                for (pos, key, value) in fields {
                    let text = Some(value.to_string());
                    match key.to_ascii_lowercase().as_str() {
                        "id" => r.number = text,
                        "text" => r.text = text,
                        "risk" => match Risk::parse(&value.to_ascii_lowercase()) {
                            Some(v) => r.risk = Some(v),
                            None => {
                                return fail(
                                    c,
                                    pos,
                                    format!("\"{}\" is not a risk", excerpt(value)),
                                    "one of low, medium, high",
                                );
                            }
                        },
                        "verifymethod" => match VerifyMethod::parse(&value.to_ascii_lowercase()) {
                            Some(v) => r.verify_method = Some(v),
                            None => {
                                return fail(
                                    c,
                                    pos,
                                    format!("\"{}\" is not a way to verify", excerpt(value)),
                                    "one of analysis, inspection, test, demonstration",
                                );
                            }
                        },
                        _ => {
                            return fail(
                                c,
                                pos,
                                format!("a requirement has no \"{}\"", excerpt(key)),
                                "a requirement has id, text, risk and verifymethod",
                            );
                        }
                    }
                }
                marks.at(format!("/requirements/{}", d.requirements.len()), at);
                known.insert(name.to_string(), At::Requirement(d.requirements.len()));
                d.requirements.push(r);
            } else {
                let mut e = RequirementElement {
                    id: name.to_string(),
                    classes,
                    ..RequirementElement::default()
                };
                for (pos, key, value) in fields {
                    match key.to_ascii_lowercase().as_str() {
                        "type" => e.ty = Some(value.to_string()),
                        "docref" => e.doc_ref = Some(value.to_string()),
                        _ => {
                            return fail(
                                c,
                                pos,
                                format!("an element has no \"{}\"", excerpt(key)),
                                "an element has type and docref",
                            );
                        }
                    }
                }
                marks.at(format!("/elements/{}", d.elements.len()), at);
                known.insert(name.to_string(), At::Element(d.elements.len()));
                d.elements.push(e);
            }
            continue;
        }
        if matches!(word, "classDef" | "class" | "style") && !rest.is_empty() {
            // The names, separated by commas, then what they get.
            let (names, what) = match rest.find([' ', '\t']) {
                Some(i) => (&rest[..i], rest[i..].trim()),
                None => (rest, ""),
            };
            for name in names.split(',').map(name_of).filter(|n| !n.is_empty()) {
                Limits::check(
                    "the number of styles",
                    later.len() + d.classes.len() + 1,
                    limits.max_nodes,
                )?;
                match word {
                    "classDef" => {
                        marks.at(format!("/classes/{name}"), at);
                        d.classes
                            .entry(name.to_string())
                            .or_default()
                            .apply(&Style::from_css(what));
                    }
                    "class" => {
                        let classes = what
                            .split([',', ' '])
                            .filter(|c| !c.is_empty())
                            .map(str::to_string)
                            .collect();
                        later.push((at, name.to_string(), classes, Style::default()));
                    }
                    _ => later.push((at, name.to_string(), Vec::new(), Style::from_css(what))),
                }
            }
            continue;
        }
        // name:::class on a line of its own.
        let (name, classes) = with_classes(line);
        if !classes.is_empty() && !name.is_empty() {
            Limits::check("the number of styles", later.len() + 1, limits.max_nodes)?;
            later.push((at, name.to_string(), classes, Style::default()));
            continue;
        }
        return fail(c, at, format!("cannot read \"{}\"", excerpt(line)), HINT);
    }
    for (at, name, classes, style) in later {
        let (have, own) = match known.get(&name) {
            Some(At::Requirement(i)) => {
                let r = &mut d.requirements[*i];
                (&mut r.classes, &mut r.style)
            }
            Some(At::Element(i)) => {
                let e = &mut d.elements[*i];
                (&mut e.classes, &mut e.style)
            }
            None => {
                let hint = crate::error::suggest(&name, known.keys().map(String::as_str));
                return fail(
                    c,
                    at,
                    format!(
                        "there is no requirement or element named \"{}\"",
                        excerpt(&name)
                    ),
                    hint.as_deref().unwrap_or(HINT),
                );
            }
        };
        own.apply(&style);
        for class in classes {
            if !have.contains(&class) {
                Limits::check("the number of classes of one box", have.len() + 1, 32)?;
                have.push(class);
            }
        }
    }
    Ok(Diagram::Requirement(d))
}

/// A line of a box: where it stands, its key and its value.
type Field<'a> = (usize, &'a str, &'a str);

/// Reads the lines of a box up to its `}`. `first` is what stands after the
/// `{` on the same line, and `at` is where the box starts.
fn body<'a>(c: &mut Cursor<'a>, at: usize, first: &'a str) -> Result<Vec<Field<'a>>> {
    let mut out = Vec::new();
    let mut line = first.trim();
    let mut pos = at;
    loop {
        // The box ends with a } at the end of a line, unless a text in
        // quotes is still open.
        let (text, end) = match line.strip_suffix('}') {
            Some(t) if t.matches('"').count() % 2 == 0 => (t.trim(), true),
            _ => (line, false),
        };
        if !text.is_empty() {
            let Some((key, value)) = text.split_once(':') else {
                return fail(
                    c,
                    pos,
                    format!("cannot read \"{}\"", excerpt(text)),
                    "a line of a box is a key and a value: text: what is required",
                );
            };
            if out.len() >= 16 {
                return fail(c, pos, "the box has too many lines".into(), HINT);
            }
            out.push((pos, key.trim(), unquote(value.trim().trim_end_matches(';'))));
        }
        if end {
            return Ok(out);
        }
        c.skip_blank();
        if c.at_end() {
            return fail(c, at, "the box is not closed".into(), "end it with }");
        }
        pos = c.pos();
        line = c.take_line().trim();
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
    use crate::parse::parse as read;

    fn diagram(src: &str) -> Requirements {
        match read(src, &Limits::default()).unwrap().diagram {
            Diagram::Requirement(d) => d,
            other => panic!("not a requirement diagram: {other:?}"),
        }
    }

    #[test]
    fn reads_boxes_relations_and_styles() {
        let d = diagram(
            "requirementDiagram\n direction LR\n requirement test_req:::big {\n id: 1.1\n text: \"the {test} text: all\"\n risk: High\n verifymethod: Test\n }\n designConstraint \"a - b\" {\n }\n element my entity { type: simulation\n docRef: reqs/x }\n my entity - satisfies -> test_req\n \"a - b\" <- copies - test_req\n test_req - traces -> a-c\n element a-c {\n}\n classDef big fill:#f00\n class a-c big,small\n style test_req stroke:#0f0\n my entity:::small\n",
        );
        assert_eq!(d.direction, Some(Direction::Lr));
        let r = &d.requirements[0];
        assert_eq!(
            (r.id.as_str(), r.number.as_deref()),
            ("test_req", Some("1.1"))
        );
        assert_eq!(r.text.as_deref(), Some("the {test} text: all"));
        assert_eq!(
            (r.risk, r.verify_method),
            (Some(Risk::High), Some(VerifyMethod::Test))
        );
        assert_eq!(r.classes, ["big"]);
        assert!(r.style.stroke.is_some());
        assert_eq!(d.requirements[1].id, "a - b");
        assert_eq!(d.requirements[1].ty, RequirementType::Design);
        let e = &d.elements[0];
        assert_eq!(
            (e.id.as_str(), e.ty.as_deref(), e.doc_ref.as_deref()),
            ("my entity", Some("simulation"), Some("reqs/x"))
        );
        assert_eq!(e.classes, ["small"]);
        assert_eq!(d.elements[1].classes, ["big", "small"]);
        let ends: Vec<_> = d
            .relations
            .iter()
            .map(|r| (r.from.as_str(), r.ty.as_str(), r.to.as_str()))
            .collect();
        assert_eq!(
            ends,
            [
                ("my entity", "satisfies", "test_req"),
                ("test_req", "copies", "a - b"),
                ("test_req", "traces", "a-c")
            ]
        );
    }

    #[test]
    fn says_what_is_wrong() {
        for (body, word, line) in [
            ("requirement a {\n risk: big\n}", "not a risk", "line 3"),
            (
                "requirement a {\n verifymethod: x\n}",
                "not a way",
                "line 3",
            ),
            ("requirement a {\n size: x\n}", "has no \"size\"", "line 3"),
            ("element a {\n text: x\n}", "has no \"text\"", "line 3"),
            ("requirement a {\n id: 1\n", "not closed", "line 2"),
            ("requirement a\n", "{ is missing", "line 2"),
            ("requirement {\n}\n", "name is missing", "line 2"),
            ("element a {\n}\nelement a {\n}", "used twice", "line 4"),
            ("element a {\n}\na - likes -> a", "not a relation", "line 4"),
            (
                "element a {\n}\na - traces -> b",
                "no requirement or element",
                "line 4",
            ),
            (
                "element a {\n}\nclass b c",
                "no requirement or element",
                "line 4",
            ),
            ("hello there", "cannot read", "line 2"),
        ] {
            let src = format!("requirementDiagram\n{body}");
            let e = read(&src, &Limits::default()).unwrap_err().to_string();
            assert!(e.contains(word) && e.contains(line), "{src}: {e}");
        }
    }
}
