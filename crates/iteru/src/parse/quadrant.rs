//! Reads quadrant charts: `quadrantChart`.

use super::{Cursor, Marks, accessibility, excerpt, unquote};
use crate::error::Result;
use crate::geom::Color;
use crate::limits::Limits;
use crate::model::{Diagram, Meta, PointClass, Quadrant, QuadrantAxis, QuadrantPoint, StrokeParts};
use crate::theme::parse_px;

/// The widest line around a point.
const MAX_LINE: f64 = 100.0;
const POINT_HINT: &str = "a point looks like: Campaign A: [0.3, 0.6]";
const LOOK_HINT: &str = "the look of a point is written like: radius: 12, color: #ff3300, stroke-color: #000000, stroke-width: 2px";

fn is_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
}

/// Reads `radius: 12, color: #f00, stroke-color: #000, stroke-width: 2px`.
fn look(text: &str) -> std::result::Result<PointClass, String> {
    let mut out = PointClass::default();
    for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let Some((key, value)) = part.split_once(':') else {
            return Err(format!("\"{}\" has no colon", excerpt(part)));
        };
        let (key, value) = (key.trim(), value.trim());
        let colour =
            || Color::parse(value).ok_or_else(|| format!("\"{}\" is not a colour", excerpt(value)));
        // A size, no larger than the checks of the diagram allow.
        let number = |most: f64| {
            let v = parse_px(value)
                .filter(|v| *v >= 0.0)
                .ok_or_else(|| format!("\"{}\" is not a size", excerpt(value)))?;
            if v > most {
                return Err(format!("{key} is at most {most}, not {}", excerpt(value)));
            }
            Ok(v)
        };
        match key {
            "radius" => out.radius = Some(number(200.0)?),
            "color" => out.style.fill = Some(colour()?),
            "stroke-color" => {
                out.style
                    .stroke
                    .get_or_insert_with(StrokeParts::default)
                    .paint = Some(colour()?);
            }
            "stroke-width" => {
                out.style
                    .stroke
                    .get_or_insert_with(StrokeParts::default)
                    .thickness = Some(number(MAX_LINE)?);
            }
            _ => {
                return Err(format!(
                    "\"{}\" is not a part of the look of a point",
                    excerpt(key)
                ));
            }
        }
    }
    Ok(out)
}

/// The texts of an axis: `low --> high`, or only `low`.
fn axis(rest: &str) -> QuadrantAxis {
    let text = |s: &str| {
        let s = unquote(s.trim());
        (!s.is_empty()).then(|| s.to_string())
    };
    match rest.split_once("-->") {
        Some((low, high)) => QuadrantAxis {
            low: text(low),
            high: text(high),
        },
        None => QuadrantAxis {
            low: text(rest),
            high: None,
        },
    }
}

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    c.eat_word("quadrantChart");
    let mut q = Quadrant::default();
    loop {
        c.skip_blank();
        if c.at_end() {
            break;
        }
        if accessibility(c, meta)? {
            continue;
        }
        let at = c.pos();
        let line = c.take_line().trim();
        let (word, rest) = match line.find([' ', '\t']) {
            Some(i) => (&line[..i], line[i..].trim()),
            None => (line, ""),
        };
        // A word of the notation with a colon after it is the text of a
        // point.
        let setting = !rest.starts_with(':') && !word.ends_with(':');
        match word.to_ascii_lowercase().as_str() {
            "title" if setting => {
                if !rest.is_empty() {
                    meta.title = Some(unquote(rest).to_string());
                }
            }
            "x-axis" if setting => {
                marks.at("/x_axis".to_string(), at);
                q.x_axis = axis(rest);
            }
            "y-axis" if setting => {
                marks.at("/y_axis".to_string(), at);
                q.y_axis = axis(rest);
            }
            "quadrant-1" if setting => {
                marks.at("/top_right".to_string(), at);
                q.top_right = Some(unquote(rest).to_string());
            }
            "quadrant-2" if setting => {
                marks.at("/top_left".to_string(), at);
                q.top_left = Some(unquote(rest).to_string());
            }
            "quadrant-3" if setting => {
                marks.at("/bottom_left".to_string(), at);
                q.bottom_left = Some(unquote(rest).to_string());
            }
            "quadrant-4" if setting => {
                marks.at("/bottom_right".to_string(), at);
                q.bottom_right = Some(unquote(rest).to_string());
            }
            "classdef" if setting => {
                let (name, text) = match rest.find([' ', '\t']) {
                    Some(i) => (&rest[..i], rest[i..].trim()),
                    None => (rest, ""),
                };
                if !is_name(name) {
                    return fail(
                        c,
                        at,
                        format!("\"{}\" is not the name of a class", excerpt(name)),
                        "write: classDef name color: #ff3300, radius: 10",
                    );
                }
                Limits::check(
                    "the number of classes",
                    q.classes.len() + 1,
                    limits.max_nodes,
                )?;
                match look(text) {
                    Ok(l) => {
                        marks.at(format!("/classes/{name}"), at);
                        q.classes.insert(name.to_string(), l);
                    }
                    Err(m) => return fail(c, at, m, LOOK_HINT),
                }
            }
            _ => {
                // A point: text, perhaps a class, a colon, a place, and
                // perhaps how it looks.
                // A text in quotes may hold brackets and colons: the place
                // is looked for after it.
                let text_end = match line.chars().next() {
                    Some(q @ ('"' | '\'')) => line[1..].find(q).map_or(0, |i| i + 2),
                    _ => 0,
                };
                let Some(open) = line[text_end..].find('[').map(|i| i + text_end) else {
                    return fail(
                        c,
                        at,
                        format!("cannot read \"{}\" here", excerpt(line)),
                        POINT_HINT,
                    );
                };
                let head = line[..open].trim_end();
                let Some(head) = head.strip_suffix(':') else {
                    return fail(
                        c,
                        at,
                        "a colon stands between the text of a point and its place".into(),
                        POINT_HINT,
                    );
                };
                let (label, class) = match head[text_end..].split_once(":::") {
                    Some((_, class)) => (
                        head[..head.len() - class.len() - 3].trim(),
                        Some(class.trim()),
                    ),
                    None => (head.trim(), None),
                };
                let label = unquote(label);
                if label.is_empty() {
                    return fail(c, at, "the point has no text".into(), POINT_HINT);
                }
                let Some(close) = line[open..].find(']') else {
                    return fail(c, at, "the place is not closed with ]".into(), POINT_HINT);
                };
                let inside = &line[open + 1..open + close];
                let numbers: Vec<Option<f64>> = inside
                    .split(',')
                    .map(|n| n.trim().parse::<f64>().ok().filter(|v| v.is_finite()))
                    .collect();
                let [Some(x), Some(y)] = numbers.as_slice() else {
                    return fail(
                        c,
                        at,
                        format!("\"[{}]\" is not a place", excerpt(inside)),
                        "a place is two numbers from 0 to 1, such as [0.3, 0.6]",
                    );
                };
                let own = match look(line[open + close + 1..].trim()) {
                    Ok(l) => l,
                    Err(m) => return fail(c, at, m, LOOK_HINT),
                };
                let mut point = QuadrantPoint {
                    label: label.to_string(),
                    x: *x,
                    y: *y,
                    radius: own.radius,
                    style: own.style,
                    classes: Vec::new(),
                };
                if let Some(class) = class {
                    if !is_name(class) {
                        return fail(
                            c,
                            at,
                            format!("\"{}\" is not the name of a class", excerpt(class)),
                            "write: Campaign A:::name: [0.3, 0.6]",
                        );
                    }
                    point.classes.push(class.to_string());
                }
                Limits::check("the number of points", q.points.len() + 1, limits.max_nodes)?;
                marks.at(format!("/points/{}", q.points.len()), at);
                q.points.push(point);
            }
        }
    }
    Ok(Diagram::Quadrant(q))
}

/// Refuses the text, pointing at the line that starts at `at`.
fn fail<T>(c: &mut Cursor<'_>, at: usize, message: String, hint: &str) -> Result<T> {
    c.set_pos(at);
    c.fail(message, Some(hint))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(src: &str) -> Result<(Quadrant, Meta)> {
        let doc = crate::parse::parse(src, &Limits::default())?;
        match doc.diagram {
            Diagram::Quadrant(q) => Ok((q, doc.meta)),
            _ => panic!("a quadrant chart"),
        }
    }

    #[test]
    fn axes_quadrants_and_points() {
        let (q, meta) = read(
            "quadrantChart\n title Reach and engagement\n x-axis Low Reach --> High Reach\n y-axis Low Engagement\n quadrant-1 We should expand\n quadrant-2 Need to promote\n quadrant-3 Re-evaluate\n quadrant-4 \"May be improved\"\n Campaign A: [0.3, 0.6]\n Campaign B:::big: [0.45, 0.23] radius: 12, color: #ff3300, stroke-color: #10f0f0, stroke-width: 5px\n \"title: the point\": [1, 0]\n classDef big color: #109060, radius: 10\n",
        )
        .unwrap();
        assert_eq!(meta.title.as_deref(), Some("Reach and engagement"));
        assert_eq!(q.x_axis.low.as_deref(), Some("Low Reach"));
        assert_eq!(q.x_axis.high.as_deref(), Some("High Reach"));
        assert_eq!(q.y_axis.low.as_deref(), Some("Low Engagement"));
        assert_eq!(q.y_axis.high, None);
        assert_eq!(q.top_right.as_deref(), Some("We should expand"));
        assert_eq!(q.top_left.as_deref(), Some("Need to promote"));
        assert_eq!(q.bottom_left.as_deref(), Some("Re-evaluate"));
        assert_eq!(q.bottom_right.as_deref(), Some("May be improved"));
        assert_eq!(q.points.len(), 3);
        assert_eq!((q.points[0].x, q.points[0].y), (0.3, 0.6));
        let b = &q.points[1];
        assert_eq!(b.label, "Campaign B");
        assert_eq!(b.classes, ["big"]);
        assert_eq!(b.radius, Some(12.0));
        assert_eq!(b.style.fill, Color::parse("#ff3300"));
        let stroke = b.style.stroke.as_ref().unwrap();
        assert_eq!(stroke.paint, Color::parse("#10f0f0"));
        assert_eq!(stroke.thickness, Some(5.0));
        assert_eq!(q.points[2].label, "title: the point");
        assert_eq!(q.classes["big"].radius, Some(10.0));
        assert_eq!(q.classes["big"].style.fill, Color::parse("#109060"));
    }

    #[test]
    fn errors_say_what_to_write() {
        for (src, line, word) in [
            ("quadrantChart\n Campaign A [0.3, 0.6]", 2, "colon"),
            ("quadrantChart\n\n Campaign A: 0.3, 0.6", 3, "cannot read"),
            ("quadrantChart\n A: [0.3]", 2, "not a place"),
            ("quadrantChart\n A: [0.3, x]", 2, "not a place"),
            ("quadrantChart\n A: [0.3, 0.6", 2, "not closed"),
            ("quadrantChart\n A: [0.3, 0.6] radius: big", 2, "not a size"),
            (
                "quadrantChart\n A: [0.3, 0.6] color: nonsense",
                2,
                "not a colour",
            ),
            (
                "quadrantChart\n A: [0.3, 0.6] shape: square",
                2,
                "not a part",
            ),
            ("quadrantChart\n classDef a b c: 1", 2, "not a part"),
            (
                "quadrantChart\n classDef a! color: red",
                2,
                "name of a class",
            ),
            ("quadrantChart\n : [0.3, 0.6]", 2, "no text"),
        ] {
            let e = read(src).unwrap_err();
            let p = &e.problems()[0];
            assert_eq!(p.line, line, "{src}: {}", p.message);
            assert!(p.message.contains(word), "{src}: {}", p.message);
            assert!(p.hint.is_some(), "{src}");
        }
    }
}
