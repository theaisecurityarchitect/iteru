//! Reads user journeys: `journey`.

use super::{Cursor, Marks, accessibility, excerpt};
use crate::error::Result;
use crate::limits::Limits;
use crate::model::{Diagram, Journey, JourneySection, JourneyTask, Meta};

const HINT: &str = "write a step like this: Make tea: 5: Me, Cat";

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    c.eat_word("journey");
    let mut j = Journey::default();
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
        if !line.contains(':') {
            if word.eq_ignore_ascii_case("title") {
                if !rest.is_empty() {
                    meta.title = Some(rest.to_string());
                }
                continue;
            }
            if word.eq_ignore_ascii_case("section") {
                Limits::check(
                    "the number of sections",
                    j.sections.len() + 1,
                    limits.max_nodes,
                )?;
                marks.at(format!("/sections/{}", j.sections.len()), at);
                j.sections.push(JourneySection {
                    label: (!rest.is_empty()).then(|| rest.to_string()),
                    tasks: Vec::new(),
                });
                continue;
            }
            return fail(
                c,
                at,
                format!("the step \"{}\" has no score", excerpt(line)),
                HINT,
            );
        }
        // The name ends at the first colon, the score at the second.
        let mut parts = line.splitn(3, ':').map(str::trim);
        let label = parts.next().unwrap_or("");
        let score_text = parts.next().unwrap_or("");
        let actors_text = parts.next().unwrap_or("");
        if label.is_empty() {
            return fail(c, at, "the step has no name".into(), HINT);
        }
        let score = match score_text.parse::<f64>() {
            Ok(v) if v.is_finite() => v,
            _ => {
                return fail(
                    c,
                    at,
                    format!("\"{}\" is not a score", excerpt(score_text)),
                    "a score is a number from 0 to 5, as in: Make tea: 5: Me",
                );
            }
        };
        let actors: Vec<String> = actors_text
            .split(',')
            .map(str::trim)
            .filter(|a| !a.is_empty())
            .map(str::to_string)
            .collect();
        count += 1;
        Limits::check("the number of steps", count, limits.max_nodes)?;
        Limits::check("the number of people of a step", actors.len(), 32)?;
        if j.sections.is_empty() {
            j.sections.push(JourneySection::default());
        }
        let si = j.sections.len() - 1;
        let section = &mut j.sections[si];
        marks.at(format!("/sections/{si}/tasks/{}", section.tasks.len()), at);
        section.tasks.push(JourneyTask {
            label: label.to_string(),
            score,
            actors,
        });
    }
    Ok(Diagram::Journey(j))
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

    fn journey(src: &str) -> (Journey, Meta) {
        let doc = read(src, &Limits::default()).unwrap();
        match doc.diagram {
            Diagram::Journey(j) => (j, doc.meta),
            other => panic!("not a journey: {other:?}"),
        }
    }

    #[test]
    fn reads_sections_steps_scores_and_people() {
        let (j, meta) = journey(
            "journey\n    title My working day\n    section Go to work\n      Make tea: 5: Me\n      Go upstairs: 3: Me\n      Do work: 1: Me, Cat\n    section Go home\n      Sit down: 5\n",
        );
        assert_eq!(meta.title.as_deref(), Some("My working day"));
        assert_eq!(j.sections.len(), 2);
        assert_eq!(j.sections[0].label.as_deref(), Some("Go to work"));
        let t = &j.sections[0].tasks;
        assert_eq!((t[0].label.as_str(), t[0].score), ("Make tea", 5.0));
        assert_eq!(t[2].actors, ["Me", "Cat"]);
        assert!(j.sections[1].tasks[0].actors.is_empty());
    }

    #[test]
    fn says_what_is_wrong_with_a_step() {
        for (src, word) in [
            ("journey\n Make tea", "no score"),
            ("journey\n Make tea: good: Me", "not a score"),
            ("journey\n : 5: Me", "no name"),
            ("journey\n Make tea: 9: Me", "from 0 to 5"),
        ] {
            let e = read(src, &Limits::default()).unwrap_err().to_string();
            assert!(e.contains(word) && e.contains("line 2"), "{src}: {e}");
        }
    }
}
