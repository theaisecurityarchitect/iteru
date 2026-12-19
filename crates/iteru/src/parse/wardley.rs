//! Reads Wardley maps in the Mermaid notation.

use std::collections::HashMap;

use super::{Cursor, Marks, accessibility, excerpt, unquote};
use crate::error::{Result, suggest};
use crate::limits::Limits;
use crate::model::{
    Diagram, Flow, ForceType, Meta, PipelinePart, Sourcing, Wardley, WardleyAnnotation,
    WardleyComponent, WardleyForce, WardleyLink, WardleyNote, WardleyPoint, WardleyStage,
    WardleyType,
};

const HINT: &str = "write lines like: component Tea [0.6, 0.8], anchor Guest [0.95, 0.6], Guest -> Tea, evolve Tea 0.9, note \"Text\" [0.3, 0.5]";
const PLACE: &str = "a place is written [visibility, evolution], both from 0 to 1";
const WORDS: &[&str] = &[
    "component",
    "anchor",
    "evolve",
    "evolution",
    "pipeline",
    "note",
    "annotation",
    "annotations",
    "accelerator",
    "deaccelerator",
    "title",
    "size",
];

/// Reads `[a, b]` or `(a, b)`.
fn pair(c: &mut Cursor<'_>, open: &str, close: &str) -> Result<[f64; 2]> {
    c.skip_space();
    let at = c.pos();
    if c.eat(open) {
        let inner = c.take_while(|ch| !close.contains(ch) && ch != '\n');
        let two = inner
            .split_once(',')
            .and_then(|(a, b)| Some([number(a)?, number(b)?]));
        if let (Some(v), true) = (two, c.eat(close)) {
            return Ok(v);
        }
    }
    let m = format!(
        "two numbers in {open} {close} are missing at \"{}\"",
        excerpt(c.line_from(at))
    );
    fail(c, at, m, PLACE)
}

fn point(c: &mut Cursor<'_>) -> Result<WardleyPoint> {
    let [visibility, evolution] = pair(c, "[", "]")?;
    Ok(WardleyPoint {
        visibility,
        evolution,
    })
}

fn number(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Reads a name in quotes, or up to one of the `stops`.
fn name(c: &mut Cursor<'_>, stops: &str) -> Result<String> {
    c.skip_space();
    let at = c.pos();
    let text = if c.eat("\"") {
        let text = c.take_while(|ch| ch != '"' && ch != '\n');
        if !c.eat("\"") {
            return fail(c, at, "the name is not closed with its quote".into(), HINT);
        }
        text
    } else {
        c.take_while(|ch| !stops.contains(ch) && ch != '\n').trim()
    };
    if text.is_empty() {
        return fail(c, at, "a name is missing here".into(), HINT);
    }
    Ok(text.to_string())
}

/// Reads a text in quotes.
fn quoted(c: &mut Cursor<'_>) -> Result<String> {
    c.skip_space();
    let at = c.pos();
    if c.eat("\"") {
        let text = c.take_while(|ch| ch != '"' && ch != '\n').to_string();
        if c.eat("\"") {
            return Ok(text);
        }
    }
    fail(c, at, "a text in quotes is missing here".into(), HINT)
}

fn end(c: &mut Cursor<'_>) -> Result<()> {
    c.skip_space();
    if c.at_line_end() {
        return Ok(());
    }
    let m = format!("cannot read \"{}\" here", excerpt(c.line_from(c.pos())));
    c.fail(m, Some(HINT))
}

/// A line between two names, as found in the text.
struct Arrow<'a> {
    from: &'a str,
    rest: &'a str,
    flow: Flow,
    dashed: bool,
    label: Option<&'a str>,
    trend: bool,
}

/// Looks for an arrow outside of quotes.
fn arrow(line: &str) -> Option<Arrow<'_>> {
    let mut quoted = false;
    for (i, ch) in line.char_indices() {
        if ch == '"' {
            quoted = !quoted;
        }
        if quoted || !matches!(ch, '-' | '+') {
            continue;
        }
        let here = &line[i..];
        let found = |len: usize, flow, dashed, label, trend| {
            Some(Arrow {
                from: line[..i].trim(),
                rest: here[len..].trim(),
                flow,
                dashed,
                label,
                trend,
            })
        };
        for (sign, flow, dashed, trend) in [
            ("-.->", Flow::None, true, false),
            ("-.-", Flow::None, false, true),
            ("-->", Flow::None, false, false),
            ("->", Flow::None, false, false),
            ("+<>", Flow::Both, false, false),
            ("+>", Flow::Forward, false, false),
            ("+<", Flow::Back, false, false),
        ] {
            if here.starts_with(sign) {
                return found(sign.len(), flow, dashed, None, trend);
            }
        }
        if let Some(inner) = here.strip_prefix("+'")
            && let Some((label, after)) = inner.split_once('\'')
        {
            let start = here.len() - after.len();
            for (sign, flow) in [("<>", Flow::Both), (">", Flow::Forward), ("<", Flow::Back)] {
                if after.starts_with(sign) {
                    return found(start + sign.len(), flow, false, Some(label), false);
                }
            }
        }
    }
    None
}

/// Reads what may follow the place of a component.
fn extras(c: &mut Cursor<'_>, to: &mut WardleyComponent) -> Result<()> {
    loop {
        c.skip_space();
        if c.at_line_end() {
            return Ok(());
        }
        let at = c.pos();
        if c.eat_word("label") {
            to.label_offset = Some(pair(c, "[", "]")?);
            continue;
        }
        if c.eat("(") {
            let word = c.take_while(|ch| ch != ')' && ch != '\n').trim();
            if c.eat(")") {
                if word == "inertia" {
                    to.inertia = true;
                    continue;
                }
                if let Some(s) = Sourcing::parse(word) {
                    if to.sourcing.is_some_and(|old| old != s) {
                        let m = format!("\"{}\" has two origins", excerpt(&to.name));
                        return fail(
                            c,
                            at,
                            m,
                            "write one of (build), (buy), (outsource) and (market)",
                        );
                    }
                    to.sourcing = Some(s);
                    continue;
                }
            }
        }
        let m = format!("cannot read \"{}\" here", excerpt(c.line_from(at)));
        return fail(
            c,
            at,
            m,
            "after the place may come: label [10, -5], (build), (buy), (outsource), (market), (inertia)",
        );
    }
}

/// What waits for its component, which may come later.
enum Late {
    Evolve(f64),
    Trend(WardleyPoint),
    Pipeline(Vec<PipelinePart>),
}

fn pipeline(c: &mut Cursor<'_>, count: &mut usize, limits: &Limits) -> Result<Vec<PipelinePart>> {
    c.skip_space();
    let at = c.pos();
    if !c.eat("{") {
        return c.fail("the parts of the pipeline in { } are missing", Some(HINT));
    }
    let mut parts = Vec::new();
    loop {
        c.skip_blank();
        if c.eat("}") {
            return Ok(parts);
        }
        if c.at_end() {
            return fail(c, at, "the pipeline is not closed with }".into(), HINT);
        }
        if !c.eat_word("component") {
            return c.fail(
                "cannot read this part of the pipeline",
                Some("write: component \"Name\" [0.5]"),
            );
        }
        let name = name(c, "[}")?;
        c.skip_space();
        let at = c.pos();
        let evolution = c
            .eat("[")
            .then(|| number(c.take_while(|ch| ch != ']' && ch != '\n')))
            .flatten();
        let (Some(evolution), true) = (evolution, c.eat("]")) else {
            return fail(
                c,
                at,
                "how far the part has evolved is missing here".into(),
                "write: component \"Name\" [0.5]",
            );
        };
        *count += 1;
        Limits::check("the number of components", *count, limits.max_nodes)?;
        parts.push(PipelinePart { name, evolution });
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    let _ = c.eat_word("wardley-beta") || c.eat_word("wardley");
    let mut d = Wardley::default();
    let mut late: Vec<(String, usize, Late)> = Vec::new();
    let mut count = 0usize;
    let mut extra = 0usize;
    loop {
        c.skip_blank();
        if c.at_end() {
            break;
        }
        if accessibility(c, meta)? {
            continue;
        }
        let at = c.pos();
        // A name may be a word of the notation: an arrow decides.
        if let Some(a) = arrow(c.line_from(at))
            && !starts_statement(a.from)
        {
            let from = unquote(a.from).to_string();
            if from.is_empty() {
                return c.fail("the name before the arrow is missing", Some(HINT));
            }
            if a.trend {
                // The rest is the end of the line.
                let start = c.line_from(at).trim_end().len() - a.rest.len();
                c.set_pos(at + start);
                let [evolution, visibility] = pair(c, "(", ")")?;
                end(c)?;
                late.push((
                    from,
                    at,
                    Late::Trend(WardleyPoint {
                        visibility,
                        evolution,
                    }),
                ));
            } else {
                let (to, note) = match a.rest.split_once(';') {
                    Some((to, note)) => (to, Some(unquote(note))),
                    None => (a.rest, None),
                };
                let to = unquote(to).to_string();
                if to.is_empty() {
                    return c.fail("the name after the arrow is missing", Some(HINT));
                }
                let n = d.links.len();
                Limits::check("the number of links", n + 1, limits.max_edges)?;
                for path in ["", "/from", "/to"] {
                    marks.at(format!("/links/{n}{path}"), at);
                }
                let label = a.label.or(note).map(str::trim).filter(|l| !l.is_empty());
                d.links.push(WardleyLink {
                    from,
                    to,
                    label: label.map(str::to_string),
                    flow: a.flow,
                    dashed: a.dashed,
                });
                c.take_line();
            }
            extra += 1;
            Limits::check("the number of links", extra, limits.max_edges)?;
            continue;
        }
        let word = c.take_while(char::is_alphabetic);
        match word {
            "title" => meta.title = Some(unquote(c.take_line()).to_string()),
            "size" => {
                let [w, h] = pair(c, "[", "]")?;
                (d.width, d.height) = (Some(w), Some(h));
                marks.at("/width".into(), at);
                marks.at("/height".into(), at);
                end(c)?;
            }
            "component" | "anchor" => {
                count += 1;
                Limits::check("the number of components", count, limits.max_nodes)?;
                marks.at(format!("/components/{}", d.components.len()), at);
                let name = name(c, "[")?;
                let p = point(c)?;
                let mut new = WardleyComponent {
                    name,
                    kind: if word == "anchor" {
                        WardleyType::Anchor
                    } else {
                        WardleyType::Component
                    },
                    visibility: p.visibility,
                    evolution: p.evolution,
                    label_offset: None,
                    sourcing: None,
                    inertia: false,
                    evolve_to: None,
                    trend: None,
                    pipeline: Vec::new(),
                };
                extras(c, &mut new)?;
                d.components.push(new);
            }
            "evolve" => {
                let line = c.take_line().trim();
                let cut = line.rsplit_once([' ', '\t']);
                let Some((who, to)) = cut.and_then(|(a, b)| Some((a.trim(), number(b)?))) else {
                    return fail(
                        c,
                        at,
                        "how far it evolves is missing here".into(),
                        "write: evolve Name 0.8",
                    );
                };
                late.push((unquote(who).to_string(), at, Late::Evolve(to)));
            }
            "evolution" => {
                for part in c.take_line().split("->") {
                    let (names, until) = match part.rsplit_once('@') {
                        Some((names, v)) => match number(v) {
                            Some(v) => (names, Some(v)),
                            None => {
                                let m = format!("\"{}\" is not a number", excerpt(v.trim()));
                                return fail(
                                    c,
                                    at,
                                    m,
                                    "after @ comes where the stage ends, from 0 to 1",
                                );
                            }
                        },
                        None => (part, None),
                    };
                    let (name, note) = match names.split_once('/') {
                        Some((a, b)) => (a, Some(unquote(b.trim()).to_string())),
                        None => (names, None),
                    };
                    let name = unquote(name.trim()).to_string();
                    if name.is_empty() {
                        return fail(
                            c,
                            at,
                            "a stage has no name".into(),
                            "write: evolution One -> Two -> Three",
                        );
                    }
                    marks.at(format!("/stages/{}", d.stages.len()), at);
                    Limits::check("the number of stages", d.stages.len() + 1, 20)?;
                    d.stages.push(WardleyStage { name, note, until });
                }
            }
            "pipeline" => {
                let who = name(c, "{")?;
                let parts = pipeline(c, &mut count, limits)?;
                end(c)?;
                late.push((who, at, Late::Pipeline(parts)));
            }
            "note" | "accelerator" | "deaccelerator" => {
                extra += 1;
                Limits::check("the number of notes and forces", extra, limits.max_nodes)?;
                let text = quoted(c)?;
                let p = point(c)?;
                end(c)?;
                if word == "note" {
                    marks.at(format!("/notes/{}", d.notes.len()), at);
                    d.notes.push(WardleyNote {
                        text,
                        visibility: p.visibility,
                        evolution: p.evolution,
                    });
                } else {
                    marks.at(format!("/forces/{}", d.forces.len()), at);
                    d.forces.push(WardleyForce {
                        kind: if word == "accelerator" {
                            ForceType::Accelerator
                        } else {
                            ForceType::Deaccelerator
                        },
                        text,
                        visibility: p.visibility,
                        evolution: p.evolution,
                    });
                }
            }
            "annotations" => {
                d.annotations_at = Some(point(c)?);
                marks.at("/annotations_at".into(), at);
                end(c)?;
            }
            "annotation" => {
                c.skip_space();
                let digits = c.take_while(|ch| ch.is_ascii_digit());
                let Ok(number) = digits.parse::<u32>() else {
                    return c.fail(
                        "the number of the annotation is missing here",
                        Some("write: annotation 1,[0.6, 0.5] \"Text\""),
                    );
                };
                c.skip_space();
                c.eat(",");
                c.skip_space();
                let mut places = Vec::new();
                // One place, or a list of places.
                if c.starts_with("[[") {
                    c.eat("[");
                    loop {
                        places.push(point(c)?);
                        Limits::check("the number of places", places.len(), limits.max_nodes)?;
                        c.skip_space();
                        if c.eat("]") {
                            break;
                        }
                        if !c.eat(",") {
                            return c.fail("the list of places is not closed with ]", Some(PLACE));
                        }
                    }
                } else {
                    places.push(point(c)?);
                }
                let text = quoted(c)?;
                end(c)?;
                extra += 1;
                Limits::check("the number of annotations", extra, limits.max_nodes)?;
                marks.at(format!("/annotations/{}", d.annotations.len()), at);
                d.annotations.push(WardleyAnnotation {
                    number,
                    text,
                    at: places,
                });
            }
            _ => {
                let hint = suggest(word, WORDS.iter().copied());
                c.set_pos(at);
                let m = format!("cannot read \"{}\"", excerpt(c.line_from(at)));
                return c.fail(m, Some(hint.as_deref().unwrap_or(HINT)));
            }
        }
    }
    // What was said about a component goes to it.
    let index: HashMap<String, usize> = d
        .components
        .iter()
        .enumerate()
        .map(|(i, c)| (c.name.clone(), i))
        .collect();
    for (who, at, what) in late {
        let Some(&i) = index.get(&who) else {
            let hint = suggest(&who, index.keys().map(String::as_str));
            return fail(
                c,
                at,
                format!("there is no component \"{}\"", excerpt(&who)),
                hint.as_deref().unwrap_or(HINT),
            );
        };
        let to = &mut d.components[i];
        match what {
            Late::Evolve(v) => {
                marks.at(format!("/components/{i}/evolve_to"), at);
                to.evolve_to = Some(v);
            }
            Late::Trend(p) => {
                marks.at(format!("/components/{i}/trend"), at);
                to.trend = Some(p);
            }
            Late::Pipeline(parts) => {
                marks.at(format!("/components/{i}/pipeline"), at);
                to.pipeline.extend(parts);
            }
        }
    }
    Ok(Diagram::Wardley(d))
}

/// Whether the text before an arrow is the start of a statement in which
/// arrows or signs like them may stand: names before an arrow are only names.
fn starts_statement(before: &str) -> bool {
    let word = before.split([' ', '\t', '"', '[']).next().unwrap_or("");
    let rest = before[word.len()..].trim_start();
    match word {
        "evolution" | "title" => !rest.is_empty(),
        "component" | "anchor" => rest.contains('['),
        "note" | "accelerator" | "deaccelerator" => rest.starts_with('"'),
        "annotation" => rest.contains('['),
        _ => false,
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

    fn map(body: &str) -> Wardley {
        let doc = read(&format!("wardley\n{body}"), &Limits::default()).unwrap();
        let Diagram::Wardley(d) = doc.diagram else {
            panic!("not a map");
        };
        d
    }

    #[test]
    fn reads_components_and_links() {
        let d = map(
            "title A -> B\nanchor Guest [1, .6]\ncomponent Cup of Tea [0.79, 0.61] label [-50, 10] (buy) (inertia)\ncomponent \"On-line [x]\" [0.5,0.5]\ncomponent end-user [0.1, 0.2]\nGuest -> Cup of Tea\nCup of Tea+'hot'>\"On-line [x]\"\nend-user -.-> Guest; asks\nCup of Tea +<> Guest\nCup of Tea +< Guest\nend-user --> Guest\nCup of Tea -.- (0.9, 0.7)\nevolve Cup of Tea 0.8\n",
        );
        assert_eq!(d.components.len(), 4);
        let tea = &d.components[1];
        assert_eq!(tea.label_offset, Some([-50.0, 10.0]));
        assert_eq!(tea.sourcing, Some(Sourcing::Buy));
        assert!(tea.inertia && tea.evolve_to == Some(0.8));
        let trend = tea.trend.as_ref().unwrap();
        assert_eq!((trend.visibility, trend.evolution), (0.7, 0.9));
        assert_eq!(d.components[2].name, "On-line [x]");
        let flows: Vec<Flow> = d.links.iter().map(|l| l.flow).collect();
        assert_eq!(
            flows,
            [
                Flow::None,
                Flow::Forward,
                Flow::None,
                Flow::Both,
                Flow::Back,
                Flow::None
            ]
        );
        assert_eq!(d.links[1].label.as_deref(), Some("hot"));
        assert_eq!(d.links[1].to, "On-line [x]");
        assert_eq!(d.links[2].label.as_deref(), Some("asks"));
        assert!(d.links[2].dashed && d.links[2].from == "end-user");
    }

    #[test]
    fn reads_stages_pipelines_and_remarks() {
        let d = map(
            "size [800, 400]\nevolution Genesis / Concept@0.2 -> Custom@0.4 -> Rest\npipeline Data {\n component \"File System\" [0.25]\n component SQL [0.5]\n}\ncomponent Data [0.4, 0.6]\nnote \"a -> b\" [0.3, 0.4]\nannotations [0.1, 0.2]\nannotation 1,[0.6, 0.5] \"One\"\nannotation 2,[[0.6, 0.5],[0.1, 0.2]] \"Two\"\naccelerator \"Go\" [0.2, 0.3]\ndeaccelerator \"No\" [0.2, 0.4]",
        );
        assert_eq!((d.width, d.height), (Some(800.0), Some(400.0)));
        assert_eq!(d.stages[0].note.as_deref(), Some("Concept"));
        assert_eq!(d.stages[1].until, Some(0.4));
        assert_eq!(d.stages[2].until, None);
        assert_eq!(d.components[0].pipeline.len(), 2);
        assert_eq!(d.annotations[1].at.len(), 2);
        assert_eq!(d.forces[1].kind, ForceType::Deaccelerator);
        assert_eq!(d.notes[0].text, "a -> b");
    }

    #[test]
    fn says_what_is_wrong_and_where() {
        for (body, word, line) in [
            ("component A", "two numbers", "line 2"),
            ("component A [1, x]", "two numbers", "line 2"),
            ("component A [2, 0.5]", "from 0 to 1", "line 2"),
            ("component A [1, 0] (own)", "cannot read", "line 2"),
            ("component A [1, 0] (buy) (build)", "two origins", "line 2"),
            ("component A [1, 0]\nA -> B", "component", "line 3"),
            ("component A [1, 0]\n-> A", "before the arrow", "line 3"),
            ("evolve A 0.5", "no component", "line 2"),
            ("component A [1, 0]\nevolve A", "how far", "line 3"),
            (
                "component A [1, 0]\npipeline A {\ncomponent B [1]",
                "not closed",
                "line 3",
            ),
            ("evolution A@x -> B", "not a number", "line 2"),
            ("note x [1, 0]", "in quotes", "line 2"),
            ("componet A [1, 0]", "cannot read", "line 2"),
        ] {
            let e = read(&format!("wardley\n{body}"), &Limits::default())
                .unwrap_err()
                .to_string();
            assert!(e.contains(word) && e.contains(line), "{body}: {e}");
        }
    }
}
