//! Reads timelines: `timeline`.

use super::{Cursor, Marks, accessibility, excerpt};
use crate::error::Result;
use crate::limits::Limits;
use crate::model::{Diagram, Direction, Meta, Timeline, TimelinePeriod, TimelineSection};

const HINT: &str = "write a time and what happened like this: 2004 : Facebook : Google";

/// Splits at colons that are followed by a space or end the line, so that
/// a time such as 12:30 stays whole.
pub(super) fn split_colons(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut chars = line.char_indices().peekable();
    while let Some((i, ch)) = chars.next() {
        if ch == ':' && chars.peek().is_none_or(|(_, next)| next.is_whitespace()) {
            out.push(line[start..i].trim());
            start = i + 1;
        }
    }
    out.push(line[start..].trim());
    out
}

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    c.eat_word("timeline");
    let mut t = Timeline::default();
    // The direction may follow on the first line.
    let at = c.pos();
    let first = c.take_line().trim();
    if !first.is_empty() {
        t.direction = Some(match first {
            "LR" | "lr" => Direction::Lr,
            "TD" | "td" | "TB" | "tb" => Direction::Tb,
            _ => {
                return fail(
                    c,
                    at,
                    format!("\"{}\" is not a direction of a timeline", excerpt(first)),
                    "write LR for times side by side or TD for times one under the other",
                );
            }
        });
    }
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
        let line = c.take_line().trim();
        let (word, rest) = match line.find([' ', '\t']) {
            Some(i) => (&line[..i], line[i..].trim()),
            None => (line, ""),
        };
        if word.eq_ignore_ascii_case("title") && !rest.starts_with(':') {
            if !rest.is_empty() {
                meta.title = Some(rest.to_string());
            }
            continue;
        }
        if word.eq_ignore_ascii_case("section") && !rest.starts_with(':') {
            Limits::check(
                "the number of sections",
                t.sections.len() + 1,
                limits.max_nodes,
            )?;
            marks.at(format!("/sections/{}", t.sections.len()), at);
            t.sections.push(TimelineSection {
                label: (!rest.is_empty()).then(|| rest.to_string()),
                periods: Vec::new(),
            });
            continue;
        }
        let mut parts = split_colons(line).into_iter();
        let period = parts.next().unwrap_or("");
        let events: Vec<String> = parts
            .filter(|e| !e.is_empty())
            .map(str::to_string)
            .collect();
        count += 1 + events.len();
        Limits::check("the number of times and events", count, limits.max_nodes)?;
        if period.is_empty() {
            // A line that starts with a colon adds to the time before it.
            let Some(last) = t.sections.last_mut().and_then(|s| s.periods.last_mut()) else {
                return fail(
                    c,
                    at,
                    "these events have no time they belong to".into(),
                    HINT,
                );
            };
            last.events.extend(events);
            continue;
        }
        if t.sections.is_empty() {
            t.sections.push(TimelineSection::default());
        }
        let si = t.sections.len() - 1;
        let section = &mut t.sections[si];
        marks.at(
            format!("/sections/{si}/periods/{}", section.periods.len()),
            at,
        );
        section.periods.push(TimelinePeriod {
            label: period.to_string(),
            events,
        });
    }
    Ok(Diagram::Timeline(t))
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

    fn timeline(src: &str) -> (Timeline, Meta) {
        let doc = read(src, &Limits::default()).unwrap();
        match doc.diagram {
            Diagram::Timeline(t) => (t, doc.meta),
            other => panic!("not a timeline: {other:?}"),
        }
    }

    #[test]
    fn reads_times_events_and_sections() {
        let (t, meta) = timeline(
            "timeline\n    title History of Social Media\n    2002 : LinkedIn\n    2004 : Facebook : Google\n         : Orkut at 12:30\n    section Later\n    2005 : YouTube\n    2006\n",
        );
        assert_eq!(meta.title.as_deref(), Some("History of Social Media"));
        assert_eq!(t.direction, None);
        assert_eq!(t.sections.len(), 2);
        assert_eq!(t.sections[0].label, None);
        let p = &t.sections[0].periods;
        assert_eq!(p[0].label, "2002");
        assert_eq!(p[0].events, ["LinkedIn"]);
        assert_eq!(p[1].events, ["Facebook", "Google", "Orkut at 12:30"]);
        assert_eq!(t.sections[1].label.as_deref(), Some("Later"));
        assert_eq!(t.sections[1].periods[1].label, "2006");
        assert!(t.sections[1].periods[1].events.is_empty());
    }

    #[test]
    fn reads_the_direction() {
        assert_eq!(
            timeline("timeline TD\n a : b").0.direction,
            Some(Direction::Tb)
        );
        assert_eq!(
            timeline("timeline LR\n a : b").0.direction,
            Some(Direction::Lr)
        );
        let e = read("timeline sideways\n a : b", &Limits::default()).unwrap_err();
        assert!(e.to_string().contains("not a direction"), "{e}");
    }

    #[test]
    fn events_need_a_time() {
        let e = read("timeline\n : alone", &Limits::default()).unwrap_err();
        let text = e.to_string();
        assert!(
            text.contains("line 2") && text.contains("no time"),
            "{text}"
        );
    }

    #[test]
    fn a_word_like_a_keyword_can_be_a_time() {
        let (t, meta) = timeline("timeline\n title : the first\n section : the second\n");
        assert_eq!(meta.title, None);
        let p = &t.sections[0].periods;
        assert_eq!(
            (p[0].label.as_str(), p[1].label.as_str()),
            ("title", "section")
        );
    }
}
