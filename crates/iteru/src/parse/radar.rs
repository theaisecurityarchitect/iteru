//! Reads radar charts: `radar-beta`.

use super::{Cursor, Marks, accessibility, excerpt, unquote};
use crate::error::Result;
use crate::limits::Limits;
use crate::model::{Diagram, Graticule, Meta, Radar, RadarSeries};

const AXIS_HINT: &str =
    "write the axes like this: axis m[\"Math\"], s[\"Science\"], e[\"English\"]";
const CURVE_HINT: &str = "write a curve like this: curve a[\"Alice\"]{85, 90, 80}";

fn is_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
}

/// Splits at commas that stand outside of brackets, braces and quotes.
pub(super) fn split_top(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut quote = None;
    let mut start = 0;
    for (i, ch) in s.char_indices() {
        match (quote, ch) {
            (Some(q), _) if ch == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(ch),
            (None, '[' | '{') => depth += 1,
            (None, ']' | '}') => depth = depth.saturating_sub(1),
            (None, ',') if depth == 0 => {
                out.push(s[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(s[start..].trim());
    out
}

/// A name and the text in square brackets after it, if there is one:
/// `m["Math"]` or `m`. Returns what follows too.
fn named(s: &str) -> Option<(&str, Option<&str>, &str)> {
    let end = s
        .find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '-')))
        .unwrap_or(s.len());
    let (name, rest) = (&s[..end], s[end..].trim_start());
    if !is_name(name) {
        return None;
    }
    match rest.strip_prefix('[') {
        Some(inner) => {
            let close = inner.find(']')?;
            Some((
                name,
                Some(unquote(inner[..close].trim())),
                inner[close + 1..].trim_start(),
            ))
        }
        None => Some((name, None, rest)),
    }
}

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    if !c.eat_word("radar-beta") {
        c.eat_word("radar");
    }
    let mut r = Radar::default();
    // The names the text gives the axes, in their order.
    let mut ids: Vec<String> = Vec::new();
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
        let number = |c: &mut Cursor<'_>| match rest.parse::<f64>() {
            Ok(v) if v.is_finite() => Ok(v),
            _ => fail(
                c,
                at,
                format!("\"{}\" is not a number", excerpt(rest)),
                "write a number after the word, such as: max 100",
            ),
        };
        match word {
            "title" => {
                if !rest.is_empty() {
                    meta.title = Some(unquote(rest).to_string());
                }
            }
            "axis" => {
                for part in split_top(rest) {
                    let Some((name, label, "")) = named(part) else {
                        return fail(
                            c,
                            at,
                            format!("\"{}\" is not an axis", excerpt(part)),
                            AXIS_HINT,
                        );
                    };
                    if ids.iter().any(|i| i == name) {
                        return fail(
                            c,
                            at,
                            format!("the axis \"{}\" is there twice", excerpt(name)),
                            "give every axis a name of its own",
                        );
                    }
                    Limits::check("the number of axes", r.axes.len() + 1, limits.max_nodes)?;
                    ids.push(name.to_string());
                    r.axes.push(label.unwrap_or(name).to_string());
                }
            }
            "curve" => {
                for part in split_top(rest) {
                    let Some((name, label, body)) = named(part) else {
                        return fail(
                            c,
                            at,
                            format!("\"{}\" is not a curve", excerpt(part)),
                            CURVE_HINT,
                        );
                    };
                    let Some(inner) = body.strip_prefix('{').and_then(|b| b.strip_suffix('}'))
                    else {
                        return fail(
                            c,
                            at,
                            format!(
                                "the values of the curve \"{}\" stand in braces",
                                excerpt(name)
                            ),
                            CURVE_HINT,
                        );
                    };
                    let entries: Vec<&str> = inner
                        .split(',')
                        .map(str::trim)
                        .filter(|e| !e.is_empty())
                        .collect();
                    Limits::check(
                        "the number of values",
                        entries.len(),
                        limits.max_layout_points,
                    )?;
                    let value = |c: &mut Cursor<'_>, text: &str| match text.trim().parse::<f64>() {
                        Ok(v) if v.is_finite() => Ok(v),
                        _ => fail(
                            c,
                            at,
                            format!("\"{}\" is not a number", excerpt(text.trim())),
                            CURVE_HINT,
                        ),
                    };
                    let values = if entries.iter().any(|e| e.contains(':')) {
                        // Values by the names of the axes, in any order.
                        let mut values: Vec<Option<f64>> = vec![None; ids.len()];
                        for e in &entries {
                            let Some((axis, text)) = e.split_once(':') else {
                                return fail(
                                    c,
                                    at,
                                    format!("\"{}\" has no axis", excerpt(e)),
                                    "write every value with its axis, such as { m: 85, s: 90 }, or none",
                                );
                            };
                            let Some(i) = ids.iter().position(|i| i == axis.trim()) else {
                                return fail(
                                    c,
                                    at,
                                    format!("there is no axis named \"{}\"", excerpt(axis.trim())),
                                    "name the axes before the curves",
                                );
                            };
                            values[i] = Some(value(c, text)?);
                        }
                        let Some(values) = values.into_iter().collect::<Option<Vec<f64>>>() else {
                            return fail(
                                c,
                                at,
                                format!(
                                    "the curve \"{}\" has no value for some axis",
                                    excerpt(name)
                                ),
                                "give a value for every axis",
                            );
                        };
                        values
                    } else {
                        let mut values = Vec::with_capacity(entries.len());
                        for e in &entries {
                            values.push(value(c, e)?);
                        }
                        values
                    };
                    Limits::check("the number of curves", r.series.len() + 1, limits.max_nodes)?;
                    marks.at(format!("/series/{}", r.series.len()), at);
                    r.series.push(RadarSeries {
                        name: label.unwrap_or(name).to_string(),
                        values,
                    });
                }
            }
            "max" => r.max = Some(number(c)?),
            "min" => r.min = Some(number(c)?),
            "ticks" => {
                marks.at("/ticks".to_string(), at);
                r.ticks = Some(number(c)?);
            }
            "graticule" => match Graticule::parse(rest) {
                Some(g) => r.graticule = g,
                None => {
                    return fail(
                        c,
                        at,
                        format!("\"{}\" is not a kind of web", excerpt(rest)),
                        "write: graticule circle   or   graticule polygon",
                    );
                }
            },
            "showLegend" => match rest {
                "true" => r.show_legend = true,
                "false" => r.show_legend = false,
                _ => {
                    return fail(
                        c,
                        at,
                        format!("\"{}\" is not true or false", excerpt(rest)),
                        "write: showLegend false",
                    );
                }
            },
            _ => {
                return fail(
                    c,
                    at,
                    format!("\"{}\" is not a part of a radar chart", excerpt(word)),
                    "a radar chart has the lines title, axis, curve, min, max, ticks, graticule and showLegend",
                );
            }
        }
    }
    Ok(Diagram::Radar(r))
}

/// Refuses the text, pointing at the line that starts at `at`.
fn fail<T>(c: &mut Cursor<'_>, at: usize, message: String, hint: &str) -> Result<T> {
    c.set_pos(at);
    c.fail(message, Some(hint))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(src: &str) -> Result<(Radar, Meta)> {
        let doc = crate::parse::parse(src, &Limits::default())?;
        match doc.diagram {
            Diagram::Radar(r) => Ok((r, doc.meta)),
            _ => panic!("a radar chart"),
        }
    }

    #[test]
    fn axes_curves_and_settings() {
        let (r, meta) = read(
            "radar-beta\n title Grades\n axis m[\"Math\"], s[\"Science, natural\"]\n axis e\n curve a[\"Alice\"]{85, 90, 80}, b{70, 75, 85}\n curve c[\"Carol\"]{ e: 1, m: 2.5, s: -3 }\n max 100\n min 0\n ticks 4\n graticule polygon\n showLegend false\n",
        )
        .unwrap();
        assert_eq!(meta.title.as_deref(), Some("Grades"));
        assert_eq!(r.axes, ["Math", "Science, natural", "e"]);
        assert_eq!(r.series.len(), 3);
        assert_eq!(r.series[0].name, "Alice");
        assert_eq!(r.series[0].values, [85.0, 90.0, 80.0]);
        assert_eq!(r.series[1].name, "b");
        assert_eq!(r.series[2].values, [2.5, -3.0, 1.0]);
        assert_eq!((r.min, r.max, r.ticks), (Some(0.0), Some(100.0), Some(4.0)));
        assert_eq!(r.graticule, Graticule::Polygon);
        assert!(!r.show_legend);
        let (r, _) = read("radar\n axis a, b, c\n curve x{1, 2, 3}").unwrap();
        assert!(r.show_legend);
        assert_eq!(r.graticule, Graticule::Circle);
    }

    #[test]
    fn errors_say_what_to_write() {
        for (src, line, word) in [
            ("radar-beta\n axis a b", 2, "not an axis"),
            ("radar-beta\n axis a, a", 2, "twice"),
            ("radar-beta\n axis a\n curve x", 3, "braces"),
            ("radar-beta\n axis a\n curve x{1, two}", 3, "not a number"),
            ("radar-beta\n axis a, b\n curve x{a: 1, 2}", 3, "no axis"),
            (
                "radar-beta\n axis a, b\n curve x{a: 1, c: 2}",
                3,
                "no axis named",
            ),
            ("radar-beta\n axis a, b\n curve x{a: 1}", 3, "no value"),
            ("radar-beta\n max high", 2, "not a number"),
            ("radar-beta\n graticule square", 2, "kind of web"),
            ("radar-beta\n showLegend yes", 2, "true or false"),
            ("radar-beta\n\n pie [1]", 3, "not a part"),
        ] {
            let e = read(src).unwrap_err();
            let p = &e.problems()[0];
            assert_eq!(p.line, line, "{src}: {}", p.message);
            assert!(p.message.contains(word), "{src}: {}", p.message);
            assert!(p.hint.is_some(), "{src}");
        }
    }
}
