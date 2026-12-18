//! Reads Gantt charts: `gantt`.

use super::{Cursor, Marks, accessibility, excerpt, unquote};
use crate::date;
use crate::error::{Error, Result};
use crate::gantt::{MAX_AFTER, MAX_DAYS_NAMED};
use crate::limits::Limits;
use crate::model::{Diagram, Gantt, GanttSection, GanttTask, Meta, Weekday};

const TASK_HINT: &str = "a task looks like: Write the report :done, r1, 2024-03-01, 3d";
const END_HINT: &str =
    "an end is a date, a length of time such as 3d, or \"until\" and the name of a task";

struct Parser<'a, 'c> {
    c: &'c mut Cursor<'a>,
    limits: &'c Limits,
    g: Gantt,
    date_format: String,
    tasks: usize,
    marks: &'c mut Marks,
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
        Limits::check(
            "the number of tasks a task comes after",
            names.len(),
            MAX_AFTER,
        )?;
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
                        "a start is a date written like {}, or \"after\" and the names of tasks",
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
            let mut names = self.names(at, rest, "until")?;
            if names.len() != 1 {
                return self.fail_at(at, "\"until\" takes one name".to_string(), END_HINT);
            }
            task.until = names.pop();
        } else if let Some(d) = self.date(end) {
            task.end = Some(d);
        } else if date::parse_duration(end).is_some() {
            task.duration = Some(end.to_string());
        } else {
            return self.fail_at(at, format!("\"{}\" is not an end", excerpt(end)), END_HINT);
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
        let mut words = line.split_whitespace();
        let (Some(names), Some("href"), Some(link)) = (words.next(), words.next(), words.next())
        else {
            return;
        };
        let link = unquote(link);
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
        // a task.
        let setting = !rest.starts_with(':');
        if setting {
            match word {
                "dateFormat" if !rest.is_empty() => {
                    Limits::check("the length of the date format", rest.len(), 100)?;
                    self.date_format = rest.to_string();
                    return Ok(());
                }
                "axisFormat" if !rest.is_empty() => {
                    self.g.axis_format = Some(rest.to_string());
                    return Ok(());
                }
                "tickInterval" if !rest.is_empty() => {
                    self.marks.at("/tick_interval".to_string(), at);
                    self.g.tick_interval = Some(rest.to_string());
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
                    let (name, list) = if word == "excludes" {
                        ("excludes", &mut self.g.excludes)
                    } else {
                        ("includes", &mut self.g.includes)
                    };
                    self.marks.at(format!("/{name}"), at);
                    for entry in rest.split([',', ' ', '\t']).filter(|e| !e.is_empty()) {
                        Limits::check(
                            "the number of days left out",
                            list.len() + 1,
                            MAX_DAYS_NAMED,
                        )?;
                        // A date may be written in the format of the chart.
                        let entry = date::parse_with(&self.date_format, entry)
                            .filter(|_| date::parse_iso(entry).is_none())
                            .map_or_else(|| entry.to_string(), date::to_iso);
                        self.marks.at(format!("/{name}/{}", list.len()), at);
                        list.push(entry);
                    }
                    return Ok(());
                }
                "weekday" | "weekend" => {
                    let Some(day) = Weekday::parse(rest) else {
                        return self.fail_at(
                            at,
                            format!("\"{}\" is not a day of the week", excerpt(rest)),
                            "write it in small letters, such as monday",
                        );
                    };
                    self.marks.at(
                        format!(
                            "/{}",
                            if word == "weekday" {
                                "week_start"
                            } else {
                                "weekend"
                            }
                        ),
                        at,
                    );
                    if word == "weekday" {
                        self.g.week_start = Some(day);
                    } else {
                        self.g.weekend = Some(day);
                    }
                    return Ok(());
                }
                "inclusiveEndDates" if rest.is_empty() => {
                    self.g.inclusive_end_dates = true;
                    return Ok(());
                }
                "topAxis" if rest.is_empty() => {
                    self.g.top_axis = true;
                    return Ok(());
                }
                // Today is not marked from text: the chart would change
                // from day to day.
                "todayMarker" => return Ok(()),
                "click" => {
                    self.click(rest);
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
    };
    loop {
        p.c.skip_blank();
        if p.c.at_end() {
            break;
        }
        p.statement(meta)?;
    }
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
        assert_eq!(g.sections[2].tasks[0].until.as_deref(), Some("m1"));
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
        assert!(p.message.contains("one name"), "{}", p.message);
        let p = problem("gantt\n weekday Monday");
        assert!(p.message.contains("day of the week"), "{}", p.message);
        // What the checks find has its line.
        let p = problem("gantt\n A :a, 2024-01-01, 1d\n\n B :after x, 1d");
        assert_eq!(p.line, 4);
        assert!(p.message.contains("no task named"), "{}", p.message);
        let p = problem("gantt\n A :1d");
        assert_eq!(p.line, 2);
        assert!(p.message.contains("needs a start"), "{}", p.message);
    }
}
