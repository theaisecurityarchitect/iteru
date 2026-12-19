//! Works out when the tasks of a Gantt chart start and end.

use std::collections::{HashMap, HashSet};

use crate::date::{self, DAY};
use crate::error::{Error, Problem, Result};
use crate::limits::{Deadline, Limits};
use crate::model::{Gantt, GanttTask, Weekday};

/// The most names a task can wait for.
pub const MAX_AFTER: usize = 32;
/// The most days and dates `excludes` and `includes` can name.
pub const MAX_DAYS_NAMED: usize = 1000;
/// The most days a duration is stretched over days that do not count.
const MAX_STRETCH: usize = 20_000;

/// When a task starts and ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// The start.
    pub start: i64,
    /// The end. Never before the start. Tasks that come after this one
    /// start here.
    pub end: i64,
    /// Where the bar ends. A task made longer by days that do not count may
    /// end on such days; its bar stops before them.
    pub shown_end: i64,
}

/// The days that do not count towards a duration.
#[derive(Debug, Default)]
pub struct Calendar {
    weekdays: [bool; 7],
    dates: HashSet<i64>,
    includes: HashSet<i64>,
}

impl Calendar {
    /// Whether nothing is excluded.
    pub fn is_empty(&self) -> bool {
        !self.weekdays.contains(&true) && self.dates.is_empty()
    }

    /// Whether the day a moment is in does not count.
    pub fn excluded(&self, t: i64) -> bool {
        let day = date::start_of_day(t);
        if self.includes.contains(&day) {
            return false;
        }
        self.weekdays[date::weekday(t)] || self.dates.contains(&day)
    }

    fn read(g: &Gantt, problems: &mut Vec<Problem>) -> Self {
        let mut cal = Self::default();
        for (i, entry) in g.excludes.iter().enumerate() {
            let word = entry.trim().to_ascii_lowercase();
            if word == "weekends" {
                let first = match g.weekend {
                    Some(Weekday::Friday) => 5,
                    _ => 6,
                };
                cal.weekdays[first] = true;
                cal.weekdays[(first + 1) % 7] = true;
            } else if let Some(day) = Weekday::parse(&word) {
                cal.weekdays[day.number()] = true;
            } else if let Some(t) = date::parse_iso(entry.trim()) {
                cal.dates.insert(date::start_of_day(t));
            } else {
                problems.push(
                    Problem::at_path(
                        format!("/excludes/{i}"),
                        format!("\"{}\" is not a day to leave out", short(entry)),
                    )
                    .hint("write weekends, a day of the week such as friday, or a date such as 2024-03-01"),
                );
            }
        }
        for (i, entry) in g.includes.iter().enumerate() {
            match date::parse_iso(entry.trim()) {
                Some(t) => {
                    cal.includes.insert(date::start_of_day(t));
                }
                None => problems.push(
                    Problem::at_path(
                        format!("/includes/{i}"),
                        format!("\"{}\" is not a date", short(entry)),
                    )
                    .hint("write a date such as 2024-03-01"),
                ),
            }
        }
        if cal.weekdays.iter().all(|d| *d) {
            problems.push(Problem::at_path(
                "/excludes",
                "every day of the week is left out, so no task could ever end",
            ));
        }
        cal
    }
}

fn short(s: &str) -> String {
    s.chars().take(40).collect()
}

/// A task that cannot be, at `path`.
fn refuse(path: &str, message: &str, hint: &str) -> Error {
    Error::input(Problem::at_path(path.to_string(), message).hint(hint))
}

fn after_time(path: &str) -> Error {
    refuse(
        path,
        "the task would end after the year 9999",
        "dates lie between the years 1 and 9999",
    )
}

/// The end of a task that starts at `start` and takes until `end`, made
/// longer by every day in between that does not count. Returns the end and
/// where the bar ends: before the days that do not count, if the task ends
/// on such days.
fn stretch(
    cal: &Calendar,
    start: i64,
    mut end: i64,
    path: &str,
    deadline: &Deadline,
) -> Result<(i64, i64)> {
    let mut t = start + DAY;
    let mut steps = 0;
    let mut shown = end;
    let mut skipped = false;
    while t <= end {
        if !skipped {
            shown = end;
        }
        skipped = cal.excluded(t);
        if skipped {
            end += DAY;
        }
        t += DAY;
        steps += 1;
        if !date::in_range(end) {
            return Err(after_time(path));
        }
        if steps > MAX_STRETCH {
            return Err(refuse(
                path,
                "the task runs over more than 20000 days, those that do not count included",
                "make the task shorter or leave fewer days out",
            ));
        }
        if steps % 1024 == 0 {
            deadline.check()?;
        }
    }
    Ok((end, shown))
}

/// What the result of [`schedule`] holds.
#[derive(Debug, Default)]
pub struct Plan {
    /// When each task starts and ends, section by section in the order
    /// written.
    pub spans: Vec<Span>,
    /// The days that do not count.
    pub calendar: Calendar,
    /// The moment to mark as today.
    pub today: Option<i64>,
}

/// Works out when every task starts and ends. What is wrong with the chart
/// comes back as problems that name the place.
pub fn schedule(g: &Gantt, limits: &Limits, deadline: &Deadline) -> Result<Plan> {
    Limits::check("the number of sections", g.sections.len(), limits.max_nodes)?;
    let count: usize = g.sections.iter().map(|s| s.tasks.len()).sum();
    Limits::check("the number of tasks", count, limits.max_nodes)?;
    Limits::check(
        "the number of days left out",
        g.excludes.len().max(g.includes.len()),
        MAX_DAYS_NAMED,
    )?;
    let mut problems: Vec<Problem> = Vec::new();
    let calendar = Calendar::read(g, &mut problems);
    for (field, text) in [
        ("axis_format", &g.axis_format),
        ("tick_interval", &g.tick_interval),
    ] {
        if let Some(text) = text {
            if text.chars().count() > 100 {
                problems.push(Problem::at_path(
                    format!("/{field}"),
                    "this has at most 100 characters",
                ));
            } else if field == "tick_interval" && parse_interval(text).is_none() {
                problems.push(
                    Problem::at_path(
                        "/tick_interval",
                        format!("\"{}\" is not a distance between marks", short(text)),
                    )
                    .hint("write a number and millisecond, second, minute, hour, day, week, month or year, such as 1week"),
                );
            }
        }
    }
    if let Some(day) = g.weekend
        && !matches!(day, Weekday::Friday | Weekday::Saturday)
    {
        problems.push(Problem::at_path(
            "/weekend",
            "the weekend starts on friday or on saturday",
        ));
    }
    let today = match g.today.as_ref().filter(|_| !g.hide_today) {
        Some(text) => {
            let t = date::parse_iso(text.trim());
            if t.is_none() {
                problems.push(
                    Problem::at_path("/today", format!("\"{}\" is not a date", short(text)))
                        .hint("write a date such as 2024-03-01 or 2024-03-01T14:30"),
                );
            }
            t
        }
        None => None,
    };

    let tasks: Vec<(String, &GanttTask)> = g
        .sections
        .iter()
        .enumerate()
        .flat_map(|(si, s)| {
            s.tasks
                .iter()
                .enumerate()
                .map(move |(ti, t)| (format!("/sections/{si}/tasks/{ti}"), t))
        })
        .collect();
    let mut by_id: HashMap<&str, usize> = HashMap::new();
    for (i, (path, t)) in tasks.iter().enumerate() {
        if let Some(id) = &t.id
            && by_id.insert(id.as_str(), i).is_some()
        {
            problems.push(Problem::at_path(
                format!("{path}/id"),
                format!("the name \"{}\" is used twice", short(id)),
            ));
        }
    }

    // What is written on each task, read once.
    struct Given {
        start: Option<i64>,
        after: Vec<usize>,
        end: Option<i64>,
        duration: Option<(f64, date::Unit)>,
        until: Vec<usize>,
    }
    let mut given: Vec<Given> = Vec::with_capacity(tasks.len());
    for (i, (path, t)) in tasks.iter().enumerate() {
        let mut gv = Given {
            start: None,
            after: Vec::new(),
            end: None,
            duration: None,
            until: Vec::new(),
        };
        let date_of = |field: &str, text: &str, problems: &mut Vec<Problem>| {
            let at = date::parse_iso(text.trim());
            if at.is_none() {
                problems.push(
                    Problem::at_path(
                        format!("{path}/{field}"),
                        format!("\"{}\" is not a date", short(text)),
                    )
                    .hint("write a date such as 2024-03-01 or 2024-03-01T14:30"),
                );
            }
            at
        };
        let task_of = |field: &str, name: &str, problems: &mut Vec<Problem>| {
            let found = by_id.get(name).copied();
            if found.is_none() {
                problems.push(
                    Problem::at_path(
                        format!("{path}/{field}"),
                        format!("there is no task named \"{}\"", short(name)),
                    )
                    .hint_opt(crate::error::suggest(
                        name,
                        by_id.keys().copied().take(5000),
                    )),
                );
            }
            found
        };
        if let Some(text) = &t.start {
            gv.start = date_of("start", text, &mut problems);
        }
        Limits::check(
            "the number of tasks a task comes after",
            t.after.len(),
            MAX_AFTER,
        )?;
        for (k, name) in t.after.iter().enumerate() {
            if let Some(j) = task_of(&format!("after/{k}"), name, &mut problems) {
                gv.after.push(j);
            }
        }
        if t.start.is_some() && !t.after.is_empty() {
            problems.push(Problem::at_path(
                format!("{path}/after"),
                "a task has a start or comes after other tasks, not both",
            ));
        }
        if t.start.is_none() && t.after.is_empty() && i == 0 {
            problems.push(
                Problem::at_path(path.clone(), "the first task needs a start")
                    .hint("give it a date to start at, such as 2024-03-01"),
            );
        }
        if let Some(text) = &t.end {
            gv.end = date_of("end", text, &mut problems);
        }
        if let Some(text) = &t.duration {
            gv.duration = date::parse_duration(text.trim());
            if gv.duration.is_none() {
                problems.push(
                    Problem::at_path(
                        format!("{path}/duration"),
                        format!("\"{}\" is not a length of time", short(text)),
                    )
                    .hint("write a number and ms, s, m, h, d, w, M or y, such as 3d"),
                );
            }
        }
        Limits::check(
            "the number of tasks a task ends before",
            t.until.len(),
            MAX_AFTER,
        )?;
        for (k, name) in t.until.iter().enumerate() {
            if let Some(j) = task_of(&format!("until/{k}"), name, &mut problems) {
                gv.until.push(j);
            }
        }
        let ends = [t.end.is_some(), t.duration.is_some(), !t.until.is_empty()]
            .iter()
            .filter(|b| **b)
            .count();
        if ends != 1 {
            problems.push(
                Problem::at_path(
                    path.clone(),
                    if ends == 0 {
                        "the task has no end"
                    } else {
                        "the task has more than one end"
                    },
                )
                .hint("give it one of \"end\", \"duration\" and \"until\""),
            );
        }
        given.push(gv);
        if problems.len() > 20 {
            break;
        }
    }
    if !problems.is_empty() {
        problems.truncate(20);
        return Err(Error::Input(problems));
    }

    // Tasks wait for one another, so the times are found round by round.
    let n = tasks.len();
    let mut start: Vec<Option<i64>> = vec![None; n];
    let mut end: Vec<Option<i64>> = vec![None; n];
    let mut shown: Vec<Option<i64>> = vec![None; n];
    loop {
        deadline.check()?;
        let mut moved = false;
        for i in 0..n {
            let gv = &given[i];
            if start[i].is_none() {
                start[i] = if let Some(s) = gv.start {
                    Some(s)
                } else if !gv.after.is_empty() {
                    gv.after
                        .iter()
                        .map(|&j| end[j])
                        .try_fold(i64::MIN, |m, e| e.map(|e| m.max(e)))
                } else if i > 0 {
                    end[i - 1]
                } else {
                    None
                };
                moved |= start[i].is_some();
            }
            if end[i].is_none() {
                let path = &tasks[i].0;
                end[i] = if let Some(e) = gv.end {
                    let e = if g.inclusive_end_dates { e + DAY } else { e };
                    if !date::in_range(e) {
                        return Err(after_time(path));
                    }
                    Some(e)
                } else if let Some((amount, unit)) = gv.duration {
                    match start[i] {
                        Some(s) => {
                            let e = date::add(s, amount, unit).ok_or_else(|| after_time(path))?;
                            if calendar.is_empty() {
                                Some(e)
                            } else {
                                let (e, bar) = stretch(&calendar, s, e, path, deadline)?;
                                shown[i] = Some(bar);
                                Some(e)
                            }
                        }
                        None => None,
                    }
                } else {
                    (gv.until.iter().map(|&j| start[j]))
                        .try_fold(i64::MAX, |m, s| s.map(|s| m.min(s)))
                        .filter(|_| !gv.until.is_empty())
                };
                moved |= end[i].is_some();
            }
        }
        if !moved {
            break;
        }
    }
    let mut spans = Vec::with_capacity(n);
    for i in 0..n {
        let path = &tasks[i].0;
        let (Some(s), Some(e)) = (start[i], end[i]) else {
            return Err(Error::input(
                Problem::at_path(
                    path.clone(),
                    "when this task starts and ends cannot be worked out: it waits for a task that waits for it",
                )
                .hint("give one of the tasks a date"),
            ));
        };
        if e < s {
            return Err(Error::input(
                Problem::at_path(path.clone(), "the task ends before it starts").hint(format!(
                    "it starts at {} and ends at {}",
                    date::to_iso(s),
                    date::to_iso(e)
                )),
            ));
        }
        spans.push(Span {
            start: s,
            end: e,
            shown_end: shown[i].unwrap_or(e).clamp(s, e),
        });
    }
    Ok(Plan {
        spans,
        calendar,
        today,
    })
}

/// Reads a distance between marks on the axis, such as `1week`.
pub fn parse_interval(s: &str) -> Option<(i64, date::Unit)> {
    let s = s.trim();
    let split = s.find(|c: char| !c.is_ascii_digit())?;
    let (number, unit) = s.split_at(split);
    if number.is_empty() || number.len() > 6 || number.starts_with('0') {
        return None;
    }
    let n = number.parse::<i64>().ok()?;
    let unit = match unit {
        "millisecond" => date::Unit::Millisecond,
        "second" => date::Unit::Second,
        "minute" => date::Unit::Minute,
        "hour" => date::Unit::Hour,
        "day" => date::Unit::Day,
        "week" => date::Unit::Week,
        "month" => date::Unit::Month,
        "year" => date::Unit::Year,
        _ => return None,
    };
    Some((n, unit))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::GanttSection;
    use std::time::Duration;

    fn task(label: &str) -> GanttTask {
        GanttTask {
            label: label.into(),
            ..GanttTask::default()
        }
    }

    fn plan(g: &Gantt) -> Result<Plan> {
        schedule(
            g,
            &Limits::default(),
            &Deadline::start(Duration::from_secs(5)),
        )
    }

    fn chart(tasks: Vec<GanttTask>) -> Gantt {
        Gantt {
            sections: vec![GanttSection {
                label: String::new(),
                tasks,
            }],
            ..Gantt::default()
        }
    }

    fn day(s: &str) -> i64 {
        date::parse_iso(s).unwrap()
    }

    #[test]
    fn tasks_follow_one_another() {
        let g = chart(vec![
            GanttTask {
                id: Some("a".into()),
                start: Some("2014-01-06".into()),
                end: Some("2014-01-08".into()),
                ..task("A")
            },
            GanttTask {
                duration: Some("3d".into()),
                ..task("B")
            },
            GanttTask {
                id: Some("c".into()),
                after: vec!["a".into(), "d".into()],
                duration: Some("12h".into()),
                ..task("C")
            },
            GanttTask {
                id: Some("d".into()),
                start: Some("2014-01-20".into()),
                duration: Some("1w".into()),
                ..task("D")
            },
            GanttTask {
                start: Some("2014-01-01".into()),
                until: vec!["c".into()],
                ..task("E")
            },
        ]);
        let p = plan(&g).unwrap();
        let s: Vec<(String, String)> = p
            .spans
            .iter()
            .map(|s| (date::to_iso(s.start), date::to_iso(s.end)))
            .collect();
        let want = [
            ("2014-01-06", "2014-01-08"),
            ("2014-01-08", "2014-01-11"),
            ("2014-01-27", "2014-01-27T12:00"),
            ("2014-01-20", "2014-01-27"),
            ("2014-01-01", "2014-01-27"),
        ];
        for (got, want) in s.iter().zip(want) {
            assert_eq!((got.0.as_str(), got.1.as_str()), want);
        }
    }

    #[test]
    fn days_that_do_not_count_make_a_task_longer() {
        let mut g = chart(vec![GanttTask {
            start: Some("2024-03-01".into()),
            duration: Some("3d".into()),
            ..task("A")
        }]);
        // The first of March 2024 is a Friday.
        g.excludes = vec!["weekends".into()];
        assert_eq!(plan(&g).unwrap().spans[0].end, day("2024-03-06"));
        g.includes = vec!["2024-03-02".into()];
        assert_eq!(plan(&g).unwrap().spans[0].end, day("2024-03-05"));
        g.includes.clear();
        g.weekend = Some(Weekday::Friday);
        assert_eq!(plan(&g).unwrap().spans[0].end, day("2024-03-05"));
        g.excludes = vec!["2024-03-02".into(), "Monday".into()];
        assert_eq!(plan(&g).unwrap().spans[0].end, day("2024-03-06"));
        // An end written as a date is not moved.
        g.sections[0].tasks[0].duration = None;
        g.sections[0].tasks[0].end = Some("2024-03-04".into());
        assert_eq!(plan(&g).unwrap().spans[0].end, day("2024-03-04"));
        g.inclusive_end_dates = true;
        assert_eq!(plan(&g).unwrap().spans[0].end, day("2024-03-05"));
    }

    #[test]
    fn what_cannot_be_is_named() {
        let first = |g: &Gantt| match plan(g) {
            Err(Error::Input(p)) => p[0].clone(),
            other => panic!("{other:?}"),
        };
        let ok = GanttTask {
            id: Some("a".into()),
            start: Some("2024-03-01".into()),
            duration: Some("1d".into()),
            ..task("A")
        };
        let with = |t: GanttTask| chart(vec![ok.clone(), t]);
        let p = first(&chart(vec![GanttTask {
            duration: Some("1d".into()),
            ..task("A")
        }]));
        assert_eq!(p.path, "/sections/0/tasks/0");
        assert!(p.message.contains("needs a start"));
        let p = first(&with(task("B")));
        assert!(p.message.contains("no end"), "{}", p.message);
        let p = first(&with(GanttTask {
            duration: Some("1d".into()),
            end: Some("2024-03-09".into()),
            ..task("B")
        }));
        assert!(p.message.contains("more than one end"), "{}", p.message);
        let p = first(&with(GanttTask {
            duration: Some("soon".into()),
            ..task("B")
        }));
        assert_eq!(p.path, "/sections/0/tasks/1/duration");
        let p = first(&with(GanttTask {
            start: Some("1.3.2024".into()),
            duration: Some("1d".into()),
            ..task("B")
        }));
        assert_eq!(p.path, "/sections/0/tasks/1/start");
        let p = first(&with(GanttTask {
            after: vec!["b".into()],
            duration: Some("1d".into()),
            ..task("B")
        }));
        assert_eq!(p.path, "/sections/0/tasks/1/after/0");
        assert_eq!(p.hint.as_deref(), Some("did you mean \"a\"?"));
        let p = first(&with(GanttTask {
            id: Some("a".into()),
            duration: Some("1d".into()),
            ..task("B")
        }));
        assert_eq!(p.path, "/sections/0/tasks/1/id");
        let p = first(&with(GanttTask {
            start: Some("2024-03-05".into()),
            end: Some("2024-03-01".into()),
            ..task("B")
        }));
        assert!(p.message.contains("before it starts"), "{}", p.message);
        let p = first(&with(GanttTask {
            duration: Some("99999y".into()),
            ..task("B")
        }));
        assert!(p.message.contains("after the year 9999"), "{}", p.message);
        // Two tasks that wait for one another.
        let p = first(&chart(vec![
            GanttTask {
                id: Some("a".into()),
                after: vec!["b".into()],
                duration: Some("1d".into()),
                ..task("A")
            },
            GanttTask {
                id: Some("b".into()),
                after: vec!["a".into()],
                duration: Some("1d".into()),
                ..task("B")
            },
        ]));
        assert!(p.message.contains("waits for"), "{}", p.message);
        let mut g = with(GanttTask {
            duration: Some("1d".into()),
            ..task("B")
        });
        g.excludes = vec!["someday".into()];
        assert_eq!(first(&g).path, "/excludes/0");
        g.excludes = [
            "monday",
            "tuesday",
            "wednesday",
            "thursday",
            "friday",
            "weekends",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert!(first(&g).message.contains("every day"));
        g.excludes.clear();
        g.tick_interval = Some("0day".into());
        assert_eq!(first(&g).path, "/tick_interval");
        g.tick_interval = Some("2week".into());
        g.today = Some("now".into());
        assert_eq!(first(&g).path, "/today");
        g.today = None;
        g.weekend = Some(Weekday::Monday);
        assert_eq!(first(&g).path, "/weekend");
    }

    #[test]
    fn long_chains_are_worked_out_in_time() {
        // Each task waits for the one written after it.
        let n = 2000;
        let mut tasks = Vec::new();
        for i in 0..n {
            tasks.push(GanttTask {
                id: Some(format!("t{i}")),
                after: if i + 1 < n {
                    vec![format!("t{}", i + 1)]
                } else {
                    Vec::new()
                },
                start: (i + 1 == n).then(|| "2024-01-01".to_string()),
                duration: Some("1d".into()),
                ..task("T")
            });
        }
        // The first task has no start of its own but comes after another.
        let mut g = chart(tasks);
        g.excludes = vec!["weekends".into()];
        let started = std::time::Instant::now();
        let p = plan(&g).unwrap();
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(p.spans[0].start > day("2029-01-01"));
    }
}
