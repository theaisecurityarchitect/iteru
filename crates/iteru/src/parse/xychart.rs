//! Reads XY charts: `xychart`.

use super::{Cursor, Marks, accessibility, excerpt, unquote};
use crate::error::Result;
use crate::limits::Limits;
use crate::model::{Diagram, Meta, SeriesType, XyAxis, XyChart, XySeries};

const AXIS_HINT: &str = "write an axis like this: x-axis \"Months\" [jan, feb, mar]   or   y-axis \"Revenue\" 0 --> 100";
const SERIES_HINT: &str =
    "write a series like this: bar [5, 7.5, 9]   or   line \"Costs\" [3, 4, 6]";

/// Takes a text from the start of `s`: in quotes, or one word. `None` if a
/// list or a number starts there.
fn lead_text(s: &str) -> std::result::Result<(Option<String>, &str), &'static str> {
    let s = s.trim_start();
    match s.chars().next() {
        Some(q @ ('"' | '\'')) => match s[1..].find(q) {
            Some(end) => Ok((Some(s[1..=end].to_string()), s[end + 2..].trim_start())),
            None => Err("the text in quotes is not closed"),
        },
        Some('[') | None => Ok((None, s)),
        Some(_) => {
            let end = s
                .find(|ch: char| ch.is_whitespace() || ch == '[')
                .unwrap_or(s.len());
            let word = &s[..end];
            if number(word).is_some() {
                Ok((None, s))
            } else {
                Ok((Some(word.to_string()), s[end..].trim_start()))
            }
        }
    }
}

/// A plain decimal number, as the notation writes them.
fn number(word: &str) -> Option<f64> {
    let plain = !word.is_empty()
        && word
            .chars()
            .all(|ch| ch.is_ascii_digit() || matches!(ch, '.' | '-' | '+' | 'e' | 'E'));
    word.parse::<f64>().ok().filter(|v| plain && v.is_finite())
}

/// The entries of `[a, b, "c, d"]`, and what follows the list.
fn list(s: &str) -> std::result::Result<(Vec<&str>, &str), &'static str> {
    let Some(body) = s.strip_prefix('[') else {
        return Err("a list in square brackets is missing");
    };
    let mut entries = Vec::new();
    let mut start = 0;
    let mut quote = None;
    for (i, ch) in body.char_indices() {
        match (quote, ch) {
            (Some(q), _) if ch == q => quote = None,
            (Some(_), _) => {}
            // A quote opens a text only at the start of an entry, so that
            // an apostrophe inside a word is just a character.
            (None, '"' | '\'') if body[start..i].trim().is_empty() => quote = Some(ch),
            // After a number comes the text of its point.
            (None, '"') if number(body[start..i].trim()).is_some() => quote = Some(ch),
            (None, ',') => {
                entries.push(body[start..i].trim());
                start = i + 1;
            }
            (None, ']') => {
                let last = body[start..i].trim();
                // "[]" is a list of nothing, and "[a,]" ends after a.
                if !last.is_empty() {
                    entries.push(last);
                }
                return Ok((entries, body[i + 1..].trim()));
            }
            _ => {}
        }
    }
    Err("the list is not closed with ]")
}

struct Reader<'a, 'b> {
    c: &'b mut Cursor<'a>,
    limits: &'b Limits,
    marks: &'b mut Marks,
    chart: XyChart,
    values: usize,
}

impl Reader<'_, '_> {
    fn fail_at<T>(&mut self, at: usize, message: impl Into<String>, hint: &str) -> Result<T> {
        self.c.set_pos(at);
        self.c.fail(message, Some(hint))
    }

    fn axis(&mut self, at: usize, rest: &str, x: bool) -> Result<()> {
        let (title, rest) = match lead_text(rest) {
            Ok(v) => v,
            Err(m) => return self.fail_at(at, m, AXIS_HINT),
        };
        let mut axis = XyAxis {
            title,
            ..XyAxis::default()
        };
        if rest.starts_with('[') {
            if !x {
                return self.fail_at(
                    at,
                    "the y-axis has numbers, not names",
                    "write a range such as: y-axis \"Revenue\" 0 --> 100",
                );
            }
            let (entries, more) = match list(rest) {
                Ok(v) => v,
                Err(m) => return self.fail_at(at, m, AXIS_HINT),
            };
            if !more.is_empty() {
                return self.fail_at(
                    at,
                    format!("\"{}\" is too much after the list", excerpt(more)),
                    AXIS_HINT,
                );
            }
            Limits::check(
                "the number of names on the axis",
                entries.len(),
                self.limits.max_layout_points,
            )?;
            axis.categories = entries.iter().map(|e| unquote(e).to_string()).collect();
        } else if !rest.is_empty() {
            let parts: Vec<&str> = rest.split("-->").map(str::trim).collect();
            let range = match parts.as_slice() {
                [a, b] => number(a).zip(number(b)),
                _ => None,
            };
            let Some((min, max)) = range else {
                return self.fail_at(
                    at,
                    format!("\"{}\" is not a list of names or a range", excerpt(rest)),
                    AXIS_HINT,
                );
            };
            axis.min = Some(min);
            axis.max = Some(max);
        }
        self.marks
            .at(format!("/{}", if x { "x_axis" } else { "y_axis" }), at);
        // A second line for the same axis adds to the first: what it does
        // not say stays as it was.
        let old = if x {
            &mut self.chart.x_axis
        } else {
            &mut self.chart.y_axis
        };
        if axis.title.is_some() {
            old.title = axis.title;
        }
        if !axis.categories.is_empty() {
            old.categories = axis.categories;
            (old.min, old.max) = (None, None);
        }
        if axis.min.is_some() {
            (old.min, old.max) = (axis.min, axis.max);
            old.categories.clear();
        }
        Ok(())
    }

    fn series(&mut self, at: usize, rest: &str, kind: SeriesType) -> Result<()> {
        let (name, rest) = match lead_text(rest) {
            Ok(v) => v,
            Err(m) => return self.fail_at(at, m, SERIES_HINT),
        };
        let (entries, more) = match list(rest) {
            Ok(v) => v,
            Err(m) => return self.fail_at(at, m, SERIES_HINT),
        };
        if !more.is_empty() {
            return self.fail_at(
                at,
                format!("\"{}\" is too much after the list", excerpt(more)),
                SERIES_HINT,
            );
        }
        Limits::check(
            "the number of series",
            self.chart.series.len() + 1,
            self.limits.max_nodes,
        )?;
        self.values += entries.len();
        Limits::check(
            "the number of values",
            self.values,
            self.limits.max_layout_points,
        )?;
        let mut values = Vec::with_capacity(entries.len());
        let mut labels = Vec::new();
        for e in entries {
            // A text in quotes may follow the number.
            let (e, text) = match e.split_once('"') {
                Some((n, t)) if t.ends_with('"') && !n.trim().is_empty() => {
                    (n.trim(), &t[..t.len() - 1])
                }
                _ => (e, ""),
            };
            if !text.is_empty() {
                labels.resize(values.len(), String::new());
                labels.push(text.to_string());
            }
            let Some(v) = number(e) else {
                return self.fail_at(
                    at,
                    format!("\"{}\" is not a number", excerpt(e)),
                    SERIES_HINT,
                );
            };
            values.push(v);
        }
        self.marks
            .at(format!("/series/{}", self.chart.series.len()), at);
        self.chart.series.push(XySeries {
            kind,
            name,
            values,
            labels,
        });
        Ok(())
    }

    fn statement(&mut self, meta: &mut Meta) -> Result<()> {
        if accessibility(self.c, meta)? {
            return Ok(());
        }
        let at = self.c.pos();
        let line = self.c.take_line().trim();
        let (word, rest) = match line.find(|ch: char| ch.is_whitespace() || ch == '[') {
            Some(i) => (&line[..i], line[i..].trim()),
            None => (line, ""),
        };
        match word.to_ascii_lowercase().as_str() {
            "title" => {
                let text = unquote(rest);
                if !text.is_empty() {
                    meta.title = Some(text.to_string());
                }
                Ok(())
            }
            "x-axis" => self.axis(at, rest, true),
            "y-axis" => self.axis(at, rest, false),
            "bar" => self.series(at, rest, SeriesType::Bar),
            "line" => self.series(at, rest, SeriesType::Line),
            _ => self.fail_at(
                at,
                format!("\"{}\" is not a part of an XY chart", excerpt(word)),
                "an XY chart has the lines title, x-axis, y-axis, bar and line",
            ),
        }
    }
}

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    if !c.eat_word("xychart-beta") {
        c.eat_word("xychart");
    }
    let mut chart = XyChart::default();
    let at = c.pos();
    match c.take_line().trim() {
        "" | "vertical" => {}
        "horizontal" => chart.horizontal = true,
        other => {
            c.set_pos(at);
            return c.fail(
                format!("\"{}\" cannot follow \"xychart\"", excerpt(other)),
                Some("after \"xychart\" comes \"horizontal\", or nothing"),
            );
        }
    }
    let mut r = Reader {
        c,
        limits,
        marks,
        chart,
        values: 0,
    };
    loop {
        r.c.skip_blank();
        if r.c.at_end() {
            break;
        }
        r.statement(meta)?;
    }
    Ok(Diagram::XyChart(r.chart))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(src: &str) -> Result<(XyChart, Meta)> {
        let doc = crate::parse::parse(src, &Limits::default())?;
        match doc.diagram {
            Diagram::XyChart(x) => Ok((x, doc.meta)),
            _ => panic!("an XY chart"),
        }
    }

    #[test]
    fn axes_and_series() {
        let (x, meta) = read(
            "xychart-beta horizontal\n  title \"Sales, all shops\"\n  x-axis Months [jan, \"feb, short\", mar]\n  y-axis \"Revenue (in $)\" 4000 --> 11000\n  bar [5000, 6000.5, -7e3]\n  line \"Costs\" [1, 2]\n  line[3]\n  bar Plan []\n",
        )
        .unwrap();
        assert!(x.horizontal);
        assert_eq!(meta.title.as_deref(), Some("Sales, all shops"));
        assert_eq!(x.x_axis.title.as_deref(), Some("Months"));
        assert_eq!(x.x_axis.categories, ["jan", "feb, short", "mar"]);
        assert_eq!(x.y_axis.title.as_deref(), Some("Revenue (in $)"));
        assert_eq!((x.y_axis.min, x.y_axis.max), (Some(4000.0), Some(11000.0)));
        assert_eq!(x.series.len(), 4);
        assert_eq!(x.series[0].kind, SeriesType::Bar);
        assert_eq!(x.series[0].values, [5000.0, 6000.5, -7000.0]);
        assert_eq!(x.series[1].name.as_deref(), Some("Costs"));
        assert_eq!(x.series[2].values, [3.0]);
        assert_eq!(x.series[3].name.as_deref(), Some("Plan"));
        assert!(x.series[3].values.is_empty());

        // An axis may have only a title, only a range, or a range of numbers
        // for x.
        let (x, _) = read("xychart\n x-axis 1 --> 5\n y-axis Height\n line [1, 2]").unwrap();
        assert_eq!((x.x_axis.min, x.x_axis.max), (Some(1.0), Some(5.0)));
        assert_eq!(x.y_axis.title.as_deref(), Some("Height"));
        assert_eq!(x.y_axis.min, None);
        assert!(!x.horizontal);
    }

    #[test]
    fn errors_say_what_to_write() {
        for (src, line, word) in [
            ("xychart sideways", 1, "sideways"),
            ("xychart\n pie [1]", 2, "not a part"),
            ("xychart\n bar [1, two]", 2, "two"),
            ("xychart\n bar [1, 2", 2, "not closed"),
            ("xychart\n bar 1, 2", 2, "square brackets"),
            ("xychart\n bar [1] 2", 2, "too much"),
            ("xychart\n\n y-axis [a, b]", 3, "numbers, not names"),
            ("xychart\n x-axis \"open [a]", 2, "quotes"),
            ("xychart\n y-axis 1 -> 5", 2, "range"),
            ("xychart\n y-axis 1 --> ", 2, "range"),
            ("xychart\n bar [0x10]", 2, "0x10"),
            ("xychart\n bar [inf]", 2, "inf"),
        ] {
            let e = read(src).unwrap_err();
            let p = &e.problems()[0];
            assert_eq!(p.line, line, "{src}: {}", p.message);
            assert!(p.message.contains(word), "{src}: {}", p.message);
            assert!(p.hint.is_some(), "{src}");
        }
    }
}
