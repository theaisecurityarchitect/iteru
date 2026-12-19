//! Reads Gantt charts: `gantt`.

use super::{Cursor, Marks, accessibility, excerpt};
use crate::date;
use crate::error::{Error, Result};
use crate::gantt::{MAX_AFTER, MAX_DAYS_NAMED};
use crate::limits::Limits;
use crate::model::{Diagram, Gantt, GanttSection, GanttTask, Meta, Weekday};

const TASK_HINT: &str = "a task looks like: Write the report :done, r1, 2024-03-01, 3d";
const COMMENT_HINT: &str = "a comment that starts with %% stands on a line of its own";
const END_HINT: &str =
    "an end is a date, a length of time such as 3d, or \"until\" and the names of tasks";

struct Parser<'a, 'c> {
    c: &'c mut Cursor<'a>,
    limits: &'c Limits,
    g: Gantt,
    date_format: String,
    tasks: usize,
    marks: &'c mut Marks,
    /// What `excludes` (true) and `includes` name, with where it stands.
    /// Read at the end, when the date format is known.
    days: Vec<(bool, String, usize)>,
    /// The `click` lines, read at the end, when all tasks are known.
    clicks: Vec<String>,
}

fn is_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

impl<'a> Parser<'a, '_> {
    /// A date in the format of the chart, as JSON holds it.
    fn date(&self, text: &str) -> Option<String> {
        date::parse_with(&self.date_format, text)
            .or_else(|| date::parse_iso(text))
            .map(date::to_iso)
    }

    fn fail_at<T>(&self, at: usize, message: String, hint: &str) -> Result<T> {
        Err(Error::input(self.c.problem_at(at, message).hint(hint)))
    }

    /// The names after `after` or `until`.
    fn names(&self, at: usize, text: &str, word: &str) -> Result<Vec<String>> {
        let names: Vec<String> = text.split_whitespace().map(str::to_string).collect();
        if names.is_empty() {
            return self.fail_at(
                at,
                format!("the name of a task is missing after \"{word}\""),
                TASK_HINT,
            );
        }
        if let Some(bad) = names.iter().find(|n| !is_name(n)) {
            return self.fail_at(
                at,
                format!("\"{}\" is not the name of a task", excerpt(bad)),
                "names are made of letters, digits, _ and -",
            );
        }
        if names.len() > MAX_AFTER {
            return self.fail_at(
                at,
                format!("\"{word}\" has {} names", names.len()),
                &format!("a task waits for {MAX_AFTER} others at most"),
            );
        }
        Ok(names)
    }

    fn task(&mut self, at: usize, label: &str, data: &str) -> Result<()> {
        let mut task = GanttTask {
            label: label.to_string(),
            ..GanttTask::default()
        };
        let mut items: Vec<&str> = data.split(',').map(str::trim).collect();
        // The words that say what the task is like come first.
        while let Some(first) = items.first() {
            match *first {
                "done" => task.done = true,
                "active" => task.active = true,
                "crit" => task.crit = true,
                "milestone" => task.milestone = true,
                "vert" => task.vert = true,
                _ => break,
            }
            items.remove(0);
        }
        if items.iter().any(|i| i.is_empty()) || items.is_empty() {
            return self.fail_at(
                at,
                if items.is_empty() || items == [""] {
                    "the task has no end".to_string()
                } else {
                    "there is nothing between two commas".to_string()
                },
                TASK_HINT,
            );
        }
        if items.len() > 3 {
            return self.fail_at(
                at,
                format!("\"{}\" is too much for a task", excerpt(items[3])),
                "after the words done, active, crit and milestone come a name, a start and an end at most",
            );
        }
        if items.len() == 3 {
            if !is_name(items[0]) {
                return self.fail_at(
                    at,
                    format!("\"{}\" is not the name of a task", excerpt(items[0])),
                    "names are made of letters, digits, _ and -",
                );
            }
            task.id = Some(items[0].to_string());
        }
        if items.len() >= 2 {
            let start = items[items.len() - 2];
            if let Some(rest) = start
                .strip_prefix("after")
                .filter(|r| r.starts_with([' ', '\t']))
            {
                task.after = self.names(at, rest, "after")?;
            } else if let Some(d) = self.date(start) {
                task.start = Some(d);
            } else {
                return self.fail_at(
                    at,
                    format!("\"{}\" is not a start", excerpt(start)),
                    &format!(
                        "a start is a date written like {}, or \"after\" and the names of tasks; a task with a name has three parts: name, start, end",
                        self.date_format
                    ),
                );
            }
        }
        let end = items[items.len() - 1];
        if let Some(rest) = end
            .strip_prefix("until")
            .filter(|r| r.starts_with([' ', '\t']))
        {
            task.until = self.names(at, rest, "until")?;
        } else if let Some(d) = self.date(end) {
            task.end = Some(d);
        } else if date::parse_duration(end).is_some() {
            task.duration = Some(end.to_string());
        } else {
            return self.fail_at(
                at,
                format!("\"{}\" is not an end", excerpt(end)),
                if end.contains("%%") {
                    COMMENT_HINT
                } else {
                    END_HINT
                },
            );
        }
        Limits::check("the number of tasks", self.tasks + 1, self.limits.max_nodes)?;
        self.tasks += 1;
        if self.g.sections.is_empty() {
            self.g.sections.push(GanttSection::default());
        }
        let si = self.g.sections.len() - 1;
        self.marks.at(
            format!("/sections/{si}/tasks/{}", self.g.sections[si].tasks.len()),
            at,
        );
        self.g.sections[si].tasks.push(task);
        Ok(())
    }

    /// `click name href "address"`. Anything else a click could ask for
    /// would be run, and nothing is.
    fn click(&mut self, line: &str) {
        let (names, rest) = match line.find([' ', '\t']) {
            Some(i) => (&line[..i], line[i..].trim()),
            None => return,
        };
        let Some(rest) = rest
            .strip_prefix("href")
            .filter(|r| r.starts_with([' ', '\t']))
        else {
            return;
        };
        let rest = rest.trim();
        // The address stands in quotes, or is one word.
        let link = match rest.chars().next() {
            Some(q @ ('"' | '\'')) => rest[1..].find(q).map(|end| &rest[1..=end]),
            _ => rest.split_whitespace().next(),
        };
        let Some(link) = link.filter(|l| !l.is_empty()) else {
            return;
        };
        for name in names.split(',') {
            for task in self.g.sections.iter_mut().flat_map(|s| s.tasks.iter_mut()) {
                if task.id.as_deref() == Some(name) {
                    task.link = Some(link.to_string());
                }
            }
        }
    }

    fn statement(&mut self, meta: &mut Meta) -> Result<()> {
        if accessibility(self.c, meta)? {
            return Ok(());
        }
        let at = self.c.pos();
        let line = self.c.take_line().trim();
        let (word, rest) = match line.find([' ', '\t']) {
            Some(i) => (&line[..i], line[i..].trim()),
            None => (line, ""),
        };
        // A word of the notation with a colon right after it is the text of
        // a task. The words are read whatever their capitals.
        if !rest.starts_with(':') {
            let lower = word.to_ascii_lowercase();
            let valued = matches!(lower.as_str(), "dateformat" | "axisformat" | "tickinterval");
            if valued && rest.is_empty() {
                return self.fail_at(
                    at,
                    format!("\"{word}\" needs a value"),
                    match lower.as_str() {
                        "dateformat" => "for example: dateFormat YYYY-MM-DD",
                        "axisformat" => "for example: axisFormat %d.%m.",
                        _ => "for example: tickInterval 1week",
                    },
                );
            }
            if valued && rest.chars().count() > 100 {
                return self.fail_at(
                    at,
                    format!("the value of \"{word}\" has more than 100 characters"),
                    "write a shorter one",
                );
            }
            match lower.as_str() {
                "dateformat" => {
                    self.date_format = rest.to_string();
                    return Ok(());
                }
                "axisformat" => {
                    self.marks.at("/axis_format".to_string(), at);
                    self.g.axis_format = Some(rest.to_string());
                    return Ok(());
                }
                "tickinterval" => {
                    // A unit nobody knows, as in 1decade, leaves the choice
                    // to the chart: Mermaid reads it like that.
                    let unit = rest.trim_start_matches(|c: char| c.is_ascii_digit());
                    if unit.len() < rest.len()
                        && !unit.is_empty()
                        && unit.chars().all(char::is_alphabetic)
                        && crate::gantt::parse_interval(&rest.to_ascii_lowercase()).is_none()
                    {
                        return Ok(());
                    }
                    self.marks.at("/tick_interval".to_string(), at);
                    self.g.tick_interval = Some(rest.to_ascii_lowercase());
                    return Ok(());
                }
                "title" => {
                    if !rest.is_empty() {
                        meta.title = Some(rest.to_string());
                    }
                    return Ok(());
                }
                "section" => {
                    Limits::check(
                        "the number of sections",
                        self.g.sections.len() + 1,
                        self.limits.max_nodes,
                    )?;
                    self.marks
                        .at(format!("/sections/{}", self.g.sections.len()), at);
                    self.g.sections.push(GanttSection {
                        label: rest.to_string(),
                        tasks: Vec::new(),
                    });
                    return Ok(());
                }
                "excludes" | "includes" => {
                    let excludes = lower == "excludes";
                    for entry in rest.split([',', ' ', '\t']).filter(|e| !e.is_empty()) {
                        let so_far = self.days.iter().filter(|d| d.0 == excludes).count();
                        if so_far >= MAX_DAYS_NAMED {
                            return self.fail_at(
                                at,
                                format!("\"{word}\" names more than {MAX_DAYS_NAMED} days"),
                                "name fewer days",
                            );
                        }
                        self.days.push((excludes, entry.to_string(), at));
                    }
                    return Ok(());
                }
                "weekday" | "weekend" => {
                    match Weekday::parse(&rest.to_ascii_lowercase()) {
                        Some(day) if lower == "weekday" => {
                            self.marks.at("/week_start".to_string(), at);
                            self.g.week_start = Some(day);
                            return Ok(());
                        }
                        Some(day) => {
                            self.marks.at("/weekend".to_string(), at);
                            self.g.weekend = Some(day);
                            return Ok(());
                        }
                        // Any other line that starts with the word and has
                        // a colon is a task.
                        None if !line.contains(':') => {
                            return self.fail_at(
                                at,
                                format!("\"{}\" is not a day of the week", excerpt(rest)),
                                "write a day such as monday",
                            );
                        }
                        None => {}
                    }
                }
                "inclusiveenddates" | "topaxis" => {
                    if rest.is_empty() {
                        if lower == "topaxis" {
                            self.g.top_axis = true;
                        } else {
                            self.g.inclusive_end_dates = true;
                        }
                        return Ok(());
                    }
                    if !line.contains(':') {
                        return self.fail_at(
                            at,
                            format!("\"{}\" is too much after \"{word}\"", excerpt(rest)),
                            "the word stands alone on its line",
                        );
                    }
                }
                // Today is not marked from text: the chart would change
                // from day to day.
                "todaymarker" => {
                    self.g.hide_today = rest.trim().eq_ignore_ascii_case("off");
                    return Ok(());
                }
                "click" => {
                    if self.clicks.len() < self.limits.max_nodes {
                        self.clicks.push(rest.to_string());
                    }
                    return Ok(());
                }
                _ => {}
            }
        }
        let Some(colon) = line.find(':') else {
            return self.fail_at(
                at,
                format!("cannot read \"{}\" here", excerpt(line)),
                TASK_HINT,
            );
        };
        let label = line[..colon].trim();
        if label.is_empty() {
            return self.fail_at(at, "the task has no text".to_string(), TASK_HINT);
        }
        self.task(at, label, line[colon + 1..].trim())
    }

    /// What can only be read when the whole chart is known.
    fn finish(&mut self) {
        for (excludes, entry, at) in std::mem::take(&mut self.days) {
            let (name, list) = if excludes {
                ("excludes", &mut self.g.excludes)
            } else {
                ("includes", &mut self.g.includes)
            };
            // A date may be written in the format of the chart.
            let entry = date::parse_with(&self.date_format, &entry)
                .filter(|_| date::parse_iso(&entry).is_none())
                .map_or(entry, date::to_iso);
            self.marks.at(format!("/{name}"), at);
            self.marks.at(format!("/{name}/{}", list.len()), at);
            list.push(entry);
        }
        for line in std::mem::take(&mut self.clicks) {
            self.click(&line);
        }
    }
}

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    c.eat_word("gantt");
    let mut p = Parser {
        c,
        limits,
        g: Gantt::default(),
        date_format: "YYYY-MM-DD".to_string(),
        tasks: 0,
        marks,
        days: Vec::new(),
        clicks: Vec::new(),
    };
    loop {
        p.c.skip_blank();
        if p.c.at_end() {
            break;
        }
        p.statement(meta)?;
    }
    p.finish();
    Ok(Diagram::Gantt(p.g))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Document;

    fn read(src: &str) -> (Meta, Gantt) {
        match crate::parse::parse(src, &Limits::default()) {
            Ok(Document {
                meta,
                diagram: Diagram::Gantt(g),
            }) => (meta, g),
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
    fn settings_sections_and_tasks() {
        let (meta, g) = read(
            "gantt\n  dateFormat DD.MM.YYYY\n  title A plan\n  axisFormat %d.%m.\n  tickInterval 1week\n  weekday monday\n  weekend friday\n  excludes weekends, 24.12.2024 2024-12-25\n  includes 2024-12-28\n  inclusiveEndDates\n  topAxis\n  todayMarker off\n  Before any section :a0, 02.12.2024, 1d\n  section Writing\n  Draft :done, crit, d1, 03.12.2024, 3d\n  Review :active, after d1 a0, 2d\n  Ship it :milestone, m1, 20.12.2024, 0d\n  section Later\n  Rest :until m1\n  Cut-off :vert, v1, 18.12.2024, 0d\n  Fixed :09.12.2024, 11.12.2024\n  click d1 href \"https://example.org/draft\"\n  click m1 call doIt()\n",
        );
        assert_eq!(meta.title.as_deref(), Some("A plan"));
        assert_eq!(g.axis_format.as_deref(), Some("%d.%m."));
        assert_eq!(g.tick_interval.as_deref(), Some("1week"));
        assert_eq!(g.week_start, Some(Weekday::Monday));
        assert_eq!(g.weekend, Some(Weekday::Friday));
        assert_eq!(g.excludes, ["weekends", "2024-12-24", "2024-12-25"]);
        assert_eq!(g.includes, ["2024-12-28"]);
        assert!(g.inclusive_end_dates && g.top_axis);
        assert_eq!(g.today, None);
        assert!(g.hide_today);
        assert_eq!(g.sections.len(), 3);
        assert_eq!(g.sections[0].label, "");
        assert_eq!(g.sections[1].label, "Writing");
        let draft = &g.sections[1].tasks[0];
        assert!(draft.done && draft.crit && !draft.active);
        assert_eq!(draft.id.as_deref(), Some("d1"));
        assert_eq!(draft.start.as_deref(), Some("2024-12-03"));
        assert_eq!(draft.duration.as_deref(), Some("3d"));
        assert_eq!(draft.link.as_deref(), Some("https://example.org/draft"));
        let review = &g.sections[1].tasks[1];
        assert!(review.active);
        assert_eq!(review.after, ["d1", "a0"]);
        assert_eq!(review.id, None);
        let ship = &g.sections[1].tasks[2];
        assert!(ship.milestone);
        assert_eq!(ship.link, None);
        assert_eq!(g.sections[2].tasks[0].until, ["m1"]);
        assert!(g.sections[2].tasks[1].vert);
        let fixed = &g.sections[2].tasks[2];
        assert_eq!(fixed.start.as_deref(), Some("2024-12-09"));
        assert_eq!(fixed.end.as_deref(), Some("2024-12-11"));

        // Times, and words that are settings elsewhere as texts of tasks.
        let (_, g) = read(
            "gantt\n dateFormat HH:mm\n axisFormat %H:%M\n title : 08:00, 30m\n section : 2h\n excludes : 15m\n",
        );
        let t = &g.sections[0].tasks;
        assert_eq!(t[0].start.as_deref(), Some("1970-01-01T08:00"));
        assert_eq!(t[1].label, "section");
        assert_eq!(t[2].label, "excludes");
    }

    #[test]
    fn errors_say_what_to_write() {
        let p = problem("gantt\n Draft");
        assert_eq!((p.line, p.column), (2, 2));
        assert!(p.hint.unwrap().contains("looks like"));
        let p = problem("gantt\n Draft :");
        assert!(p.message.contains("no end"), "{}", p.message);
        let p = problem("gantt\n : 2024-01-01, 1d");
        assert!(p.message.contains("no text"), "{}", p.message);
        let p = problem("gantt\n Draft :done");
        assert!(p.message.contains("no end"), "{}", p.message);
        let p = problem("gantt\n Draft :a, 2024-01-01, 1d, more");
        assert!(p.message.contains("too much"), "{}", p.message);
        let p = problem("gantt\n Draft :a, , 1d");
        assert!(p.message.contains("between two commas"), "{}", p.message);
        let p = problem("gantt\n Draft :01.02.2024, 1d");
        assert!(p.message.contains("not a start"), "{}", p.message);
        assert!(p.hint.unwrap().contains("YYYY-MM-DD"));
        let p = problem("gantt\n Draft :2024-01-01, soon");
        assert!(p.message.contains("not an end"), "{}", p.message);
        let p = problem("gantt\n Draft :a b, 2024-01-01, 1d");
        assert!(p.message.contains("not the name"), "{}", p.message);
        let p = problem("gantt\n Draft :after, 1d");
        assert!(p.message.contains("not a start"), "{}", p.message);
        let p = problem("gantt\n Draft :2024-01-01, until a b");
        assert!(p.message.contains("no task named"), "{}", p.message);
        let p = problem("gantt\n weekday Moonday");
        assert!(p.message.contains("day of the week"), "{}", p.message);
        let p = problem("gantt\n dateFormat");
        assert!(p.message.contains("needs a value"), "{}", p.message);
        let p = problem("gantt\n inclusiveEndDates true");
        assert!(p.hint.unwrap().contains("alone"));
        let p = problem(&format!("gantt\n axisFormat {}", "%d".repeat(51)));
        assert_eq!((p.line, p.column), (2, 2));
        let names = vec!["a"; 33].join(" ");
        let p = problem(&format!(
            "gantt\n A :a, 2024-01-01, 1d\n B :after {names}, 1d"
        ));
        assert_eq!(p.line, 3);
        assert!(p.hint.unwrap().contains("32"));
        let p = problem("gantt\n A :a, 2024-01-01, 1d %% for now");
        assert!(p.hint.unwrap().contains("line of its own"));
        // What the checks find has its line.
        let p = problem("gantt\n A :a, 2024-01-01, 1d\n\n B :after x, 1d");
        assert_eq!(p.line, 4);
        assert!(p.message.contains("no task named"), "{}", p.message);
        let p = problem("gantt\n A :1d");
        assert_eq!(p.line, 2);
        assert!(p.message.contains("needs a start"), "{}", p.message);
    }
}
