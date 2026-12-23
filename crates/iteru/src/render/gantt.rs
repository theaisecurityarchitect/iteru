//! Draws Gantt charts.

use crate::date::{self, DAY, Unit};
use crate::error::Result;
use crate::gantt::{Plan, parse_interval, schedule};
use crate::geom::{Color, Point, Rect};
use crate::limits::{Deadline, Limits};
use crate::model::{Gantt, GanttTask};
use crate::scene::{Anchor, Geom, Group, Item, PathBuilder, Role, Shape, Stroke};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::Config;

use super::draw::safe_link;

/// The width of the part of the chart that shows time.
const PLOT_W: f64 = 860.0;
/// The most marks on the axis.
const MAX_TICKS: usize = 500;
/// The most days that are looked at to shade those that do not count.
const MAX_SHADED_DAYS: i64 = 4000;

/// Where marks of days and weeks are counted from.
#[derive(Clone, Copy)]
struct Origin {
    /// The start of the day the first task starts on.
    day: i64,
    /// The day of the week that weeks begin on, if the chart names one.
    week_start: Option<usize>,
}

impl Origin {
    /// The first day a week begins on: the first day of the chart, or the
    /// first day after it that is the chosen day of the week.
    fn week(self) -> i64 {
        let ahead = self
            .week_start
            .map_or(0, |first| (first + 7 - date::weekday(self.day)) % 7);
        self.day + ahead as i64 * DAY
    }
}

/// The marks on the axis from `min` to `max`, every `n` units. Days and
/// weeks are counted from the day the chart starts, so that a mark stands
/// there and the marks of weeks meet tasks that take whole weeks. The other
/// units stand on the calendar: every `n` hours counts from midnight, every
/// `n` months from January, every `n` years from the year 0. `None` if there
/// would be too many.
fn ticks(min: i64, max: i64, n: i64, unit: Unit, origin: Origin) -> Option<Vec<i64>> {
    let mut out = Vec::new();
    let mut push = |t: i64| {
        if (min..=max).contains(&t) {
            out.push(t);
        }
        out.len() <= MAX_TICKS
    };
    if n < 1 || min > max {
        return Some(Vec::new());
    }
    match unit {
        Unit::Millisecond | Unit::Day | Unit::Week => {
            let step = unit.fixed()?.checked_mul(n)?;
            let mut t = match unit {
                Unit::Day => origin.day,
                Unit::Week => origin.week(),
                _ => min.div_euclid(step) * step,
            };
            while t <= max {
                if !push(t) {
                    return None;
                }
                t = t.checked_add(step)?;
            }
        }
        Unit::Second | Unit::Minute | Unit::Hour => {
            // Counted anew in each minute, hour or day.
            let (len, whole) = match unit {
                Unit::Second => (date::SECOND, date::MINUTE),
                Unit::Minute => (date::MINUTE, date::HOUR),
                _ => (date::HOUR, DAY),
            };
            let step = len.checked_mul(n)?;
            let mut from = min.div_euclid(whole) * whole;
            while from <= max {
                let mut t = from;
                while t < from + whole && t <= max {
                    if !push(t) {
                        return None;
                    }
                    t += step;
                }
                from += whole;
            }
        }
        Unit::Month => {
            let mut year = date::from_millis(min).year;
            'years: loop {
                let mut month = 0;
                while month < 12 {
                    let Some(t) = date::to_millis(&date::Civil::day(year, month + 1, 1)) else {
                        break 'years;
                    };
                    if t > max {
                        break 'years;
                    }
                    if !push(t) {
                        return None;
                    }
                    month += n;
                }
                year += 1;
            }
        }
        Unit::Year => {
            let mut year = (date::from_millis(min).year.div_euclid(n) * n).max(n);
            while let Some(t) = date::to_millis(&date::Civil::day(year, 1, 1)) {
                if t > max {
                    break;
                }
                if !push(t) {
                    return None;
                }
                year = year.checked_add(n)?;
            }
        }
    }
    Some(out)
}

/// Distances between marks to choose from when the chart names none.
const STEPS: [(i64, Unit); 29] = [
    (1, Unit::Millisecond),
    (10, Unit::Millisecond),
    (100, Unit::Millisecond),
    (1, Unit::Second),
    (5, Unit::Second),
    (15, Unit::Second),
    (30, Unit::Second),
    (1, Unit::Minute),
    (5, Unit::Minute),
    (15, Unit::Minute),
    (30, Unit::Minute),
    (1, Unit::Hour),
    (3, Unit::Hour),
    (6, Unit::Hour),
    (12, Unit::Hour),
    (1, Unit::Day),
    (2, Unit::Day),
    (1, Unit::Week),
    (1, Unit::Month),
    (3, Unit::Month),
    (1, Unit::Year),
    (2, Unit::Year),
    (5, Unit::Year),
    (10, Unit::Year),
    (25, Unit::Year),
    (50, Unit::Year),
    (100, Unit::Year),
    (500, Unit::Year),
    (1000, Unit::Year),
];

/// How bright a colour looks, from 0 to 1.
fn brightness(c: Color) -> f64 {
    (0.299 * f64::from(c.r) + 0.587 * f64::from(c.g) + 0.114 * f64::from(c.b)) / 255.0
}

/// The colour for a text on `fill`: `first` if it stands out, else the one
/// of the two text colours of the theme that does, else black or white.
fn readable(fill: Color, first: Color, a: Color, b: Color) -> Color {
    let apart = |c: Color| (brightness(c) - brightness(fill)).abs();
    let best = if apart(a) >= apart(b) { a } else { b };
    if apart(first) >= 0.4 {
        first
    } else if apart(best) >= 0.4 {
        best
    } else if brightness(fill) < 0.5 {
        Color::WHITE
    } else {
        Color::BLACK
    }
}

struct Row<'a> {
    task: &'a GanttTask,
    start: i64,
    end: i64,
    /// Where the bar ends.
    shown: i64,
    /// The row it is drawn in, or `None` for a line down the chart.
    row: Option<usize>,
    place: Place,
}

/// Where a task stands from left to right.
#[derive(Default)]
struct Place {
    bar: (f64, f64),
    text: Option<TextBlock>,
    text_x: f64,
    anchor: Anchor,
    inside: bool,
    /// The room the bar and its text take together.
    from: f64,
    to: f64,
}

pub(super) fn draw(
    g: &Gantt,
    cfg: &Config,
    limits: &Limits,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let Plan {
        spans,
        calendar,
        today,
    } = schedule(g, limits, deadline)?;
    let theme = &cfg.theme;
    let look = &theme.gantt;
    let compact = g.compact || cfg.gantt_compact;
    let bar_h = cfg.gantt_bar_height;
    let text_style = TextStyle::new(cfg.gantt_font_size, look.task_text);
    let section_style = TextStyle::new(cfg.gantt_section_font_size, theme.text);
    let axis_style = TextStyle::new(cfg.gantt_font_size, theme.text);

    let mut rows: Vec<Row> = Vec::with_capacity(spans.len());
    for (task, span) in g.sections.iter().flat_map(|s| &s.tasks).zip(&spans) {
        rows.push(Row {
            task,
            start: span.start,
            end: span.end,
            shown: span.shown_end,
            row: None,
            place: Place::default(),
        });
    }
    if rows.is_empty() {
        return Ok(Vec::new());
    }

    // The time the chart shows.
    let mut min = rows.iter().map(|r| r.start).min().unwrap_or(0);
    let mut max = rows.iter().map(|r| r.end).max().unwrap_or(0);
    let origin = Origin {
        day: date::start_of_day(min),
        week_start: g.week_start.map(|d| d.number()),
    };
    if max <= min {
        // Nothing but points in time: a day around them.
        min -= DAY / 2;
        max += DAY / 2;
    }
    let (min, max) = (min.max(date::earliest()), max.min(date::latest()));
    let length = (max - min).max(1) as f64;

    // Room on the left for the headings of the sections.
    let headings: Vec<TextBlock> = g
        .sections
        .iter()
        .map(|s| TextBlock::layout(&RichText::parse(&s.label, false), &section_style, None))
        .collect();
    let widest = headings.iter().map(|b| b.width).fold(0.0, f64::max);
    let left = cfg.gantt_left_padding.max(widest + 20.0);
    let x_of = |t: i64| left + (t - min) as f64 / length * PLOT_W;
    let right = left + PLOT_W;
    let top = 0.0;

    // Where the bar and the text of each task stand from left to right.
    for (i, r) in rows.iter_mut().enumerate() {
        if i % 256 == 0 {
            deadline.check()?;
        }
        let t = r.task;
        let text = TextBlock::layout(&RichText::parse(&t.label, false), &text_style, None);
        let (x0, x1) = (x_of(r.start), x_of(r.end));
        let bar = if t.milestone {
            // A diamond on the middle of the time the task takes.
            let c = (x0 + x1) / 2.0;
            (c - bar_h / 2.0, c + bar_h / 2.0)
        } else {
            (x0, x0 + (x_of(r.shown) - x0).max(1.0))
        };
        // The text: on the bar if it fits, else after it, else before it.
        let w = text.width;
        let (text_x, anchor, inside) = if !t.milestone && w + 10.0 <= bar.1 - bar.0 {
            ((bar.0 + bar.1) / 2.0, Anchor::Middle, true)
        } else if bar.1 + 5.0 + w <= right || bar.0 - 5.0 - w < left {
            (bar.1 + 5.0, Anchor::Start, false)
        } else {
            (bar.0 - 5.0, Anchor::End, false)
        };
        let (from, to) = match anchor {
            Anchor::Start => (bar.0, text_x + w + 6.0),
            Anchor::End => (text_x - w - 6.0, bar.1),
            _ => bar,
        };
        r.place = Place {
            bar,
            text: Some(text),
            text_x,
            anchor,
            inside,
            from,
            to,
        };
    }

    // Rows: one for each task, or in a compact chart one for all tasks of a
    // section that do not meet, texts included.
    // For each section: its first row and how many rows it has.
    let mut bands: Vec<(usize, usize)> = Vec::with_capacity(g.sections.len());
    let mut next_row = 0;
    let mut k = 0;
    for section in &g.sections {
        let first = next_row;
        // In a compact chart: how far to the right each row of the section
        // is taken.
        let mut taken: Vec<f64> = Vec::new();
        for task in &section.tasks {
            let r = &mut rows[k];
            k += 1;
            if task.vert {
                continue;
            }
            r.row = Some(if compact {
                let at = taken
                    .iter()
                    .position(|&end| end <= r.place.from + 0.5)
                    .unwrap_or(taken.len());
                if at == taken.len() {
                    taken.push(r.place.to);
                } else {
                    taken[at] = taken[at].max(r.place.to);
                }
                first + at
            } else {
                next_row += 1;
                next_row - 1
            });
        }
        if compact {
            next_row = first + taken.len();
        }
        bands.push((first, next_row - first));
        deadline.check()?;
    }
    // A row is as high as its highest text needs, and a section as high as
    // its heading.
    let gap = cfg.gantt_bar_gap;
    let mut heights = vec![bar_h; next_row.max(1)];
    for r in &rows {
        if let (Some(row), Some(text)) = (r.row, &r.place.text) {
            heights[row] = heights[row].max(text.height + 2.0);
        }
    }
    for (&(first, count), heading) in bands.iter().zip(&headings) {
        if count > 0 {
            let all: f64 = heights[first..first + count].iter().map(|h| h + gap).sum();
            heights[first + count - 1] += (heading.height + 4.0 - all).max(0.0);
        }
    }
    let mut tops = Vec::with_capacity(heights.len() + 1);
    let mut y = top + gap;
    for h in &heights {
        tops.push(y);
        y += h + gap;
    }
    tops.push(y);
    let bottom = y;

    let mut out = Vec::new();

    // The bands of the sections, in turn in one of four fills.
    for (i, (&(first, count), heading)) in bands.iter().zip(&headings).enumerate() {
        if count == 0 {
            continue;
        }
        let fill = match i % 4 {
            0 => look.section,
            2 => look.section2,
            _ => look.section_alt,
        };
        let band = Rect::new(
            0.0,
            tops[first] - gap / 2.0,
            // Room on the right for a diamond on the last moment.
            right + bar_h / 2.0 + 5.0,
            tops[first + count] - tops[first],
        );
        let mut items = vec![Item::Shape(Shape::rect(
            band,
            0.0,
            Some(fill.with_alpha(fill.alpha() * 0.2)),
            None,
        ))];
        heading.draw(
            &mut items,
            Point::new(10.0, band.y + (band.h - heading.height) / 2.0),
            Anchor::Start,
        );
        out.push(Item::Group(Group {
            role: Role::Cluster,
            id: Some(g.sections[i].label.clone()),
            items,
            ..Group::default()
        }));
    }

    // Days that do not count are shaded, in runs.
    let mut grid = Vec::new();
    let first_day = date::start_of_day(min);
    if !calendar.is_empty() && (max - first_day) / DAY <= MAX_SHADED_DAYS {
        let mut day = first_day;
        let mut run: Option<i64> = None;
        while day <= max + DAY {
            let off = day <= max && calendar.excluded(day);
            match (off, run) {
                (true, None) => run = Some(day),
                (false, Some(from)) => {
                    let (a, b) = (x_of(from.max(min)), x_of(day.min(max)));
                    if b > a {
                        grid.push(Item::Shape(Shape::rect(
                            Rect::new(a, top, b - a, bottom - top),
                            0.0,
                            Some(look.exclude),
                            None,
                        )));
                    }
                    run = None;
                }
                _ => {}
            }
            day += DAY;
        }
    }

    // The marks on the axis: as the chart says, or as many as have room.
    let format = g
        .axis_format
        .as_deref()
        .or(cfg.gantt_axis_format.as_deref())
        .unwrap_or_else(|| {
            // Without a format, days are written for a chart of days and
            // the time for a chart of less.
            if max - min >= 2 * DAY {
                "%Y-%m-%d"
            } else if date::start_of_day(min) != date::start_of_day(max - 1) {
                "%m-%d %H:%M"
            } else if max - min >= 2 * date::MINUTE {
                "%H:%M"
            } else if max - min >= 2 * date::SECOND {
                "%H:%M:%S"
            } else {
                "%H:%M:%S.%L"
            }
        });
    let sample = TextBlock::simple(&date::format_with(format, min), &axis_style);
    let fit = ((PLOT_W / (sample.width + 12.0)).floor() as usize).clamp(2, MAX_TICKS);
    let asked = g
        .tick_interval
        .as_deref()
        .or(cfg.gantt_tick_interval.as_deref())
        .and_then(parse_interval)
        .and_then(|(n, unit)| ticks(min, max, n, unit, origin));
    let marks = asked.filter(|t| !t.is_empty()).unwrap_or_else(|| {
        let all: Vec<Vec<i64>> = STEPS
            .iter()
            .filter_map(|&(n, unit)| ticks(min, max, n, unit, origin))
            .filter(|t| !t.is_empty())
            .collect();
        let text = |t: i64| date::format_with(format, t);
        // Not more marks than have room, and no two with the same text
        // side by side.
        let fits = all
            .iter()
            .find(|t| t.len() <= fit && t.windows(2).all(|pair| text(pair[0]) != text(pair[1])));
        match fits {
            Some(t) => t.clone(),
            // Nothing fits: the fewest marks there are, and of those only
            // as many as have room.
            None => all
                .iter()
                .min_by_key(|t| t.len())
                .map(|t| {
                    let every = t.len().div_ceil(fit);
                    t.iter().copied().step_by(every.max(1)).collect()
                })
                .unwrap_or_default(),
        }
    });
    let top_axis = g.top_axis || cfg.gantt_top_axis;
    let mut last_end = f64::NEG_INFINITY;
    for &t in &marks {
        let x = x_of(t);
        grid.push(Item::Shape(Shape::line(
            Point::new(x, top),
            Point::new(x, bottom),
            Stroke::new(look.grid, 1.0),
        )));
        let label = TextBlock::simple(&date::format_with(format, t), &axis_style);
        // A text that would run into the one before is left out.
        if x - label.width / 2.0 < last_end + 4.0 {
            continue;
        }
        last_end = x + label.width / 2.0;
        label.draw(&mut grid, Point::new(x, bottom + 4.0), Anchor::Middle);
        if top_axis {
            label.draw(
                &mut grid,
                Point::new(x, top - 4.0 - label.height),
                Anchor::Middle,
            );
        }
    }
    grid.push(Item::Shape(Shape::line(
        Point::new(left, bottom),
        Point::new(right, bottom),
        Stroke::new(look.grid, 1.0),
    )));
    out.push(Item::Group(Group {
        role: Role::Other,
        items: grid,
        ..Group::default()
    }));

    // The tasks, and where their texts stand: lines down the chart leave
    // them free.
    let mut verts = Vec::new();
    let mut texts: Vec<Rect> = Vec::with_capacity(rows.len());
    for r in &mut rows {
        let t = r.task;
        let Some(mut text) = r.place.text.take() else {
            continue;
        };
        let Some(row) = r.row else {
            verts.push((x_of(r.start), t, text));
            continue;
        };
        let (fill, border, inside) = match (t.crit, t.done, t.active) {
            (true, true, _) => (look.done, look.crit_border, look.task_text_dark),
            (true, _, true) => (look.active, look.crit_border, look.task_text_dark),
            (true, _, _) => (look.crit, look.crit_border, look.task_text),
            (_, true, _) => (look.done, look.done_border, look.task_text_dark),
            (_, _, true) => (look.active, look.active_border, look.task_text_dark),
            _ => (look.task, look.task_border, look.task_text),
        };
        // The bar is as high as its text needs, in the middle of its row.
        let high = if t.milestone {
            bar_h
        } else {
            bar_h.max(text.height + 2.0)
        };
        let y = tops[row] + (heights[row] - high) / 2.0;
        let (bar_left, bar_right) = r.place.bar;
        let mut items = Vec::new();
        if t.milestone {
            let c = Point::new((bar_left + bar_right) / 2.0, y + high / 2.0);
            let half = bar_h / 2.0;
            items.push(Item::Shape(Shape::new(
                Geom::Polygon {
                    points: vec![
                        Point::new(c.x, c.y - half),
                        Point::new(c.x + half, c.y),
                        Point::new(c.x, c.y + half),
                        Point::new(c.x - half, c.y),
                    ],
                },
                Some(fill),
                Some(Stroke::new(border, 2.0)),
            )));
        } else {
            items.push(Item::Shape(Shape::rect(
                Rect::new(bar_left, y, bar_right - bar_left, high),
                3.0,
                Some(fill),
                Some(Stroke::new(border, 2.0)),
            )));
        }
        let colour = if r.place.inside {
            readable(fill, inside, look.task_text, look.task_text_dark)
        } else {
            look.task_text_outside
        };
        text.recolor(colour);
        let text_y = y + (high - text.height) / 2.0;
        let text_left = match r.place.anchor {
            Anchor::Start => r.place.text_x,
            Anchor::Middle => r.place.text_x - text.width / 2.0,
            Anchor::End => r.place.text_x - text.width,
        };
        texts.push(Rect::new(text_left, text_y, text.width, text.height));
        text.draw(
            &mut items,
            Point::new(r.place.text_x, text_y),
            r.place.anchor,
        );
        out.push(Item::Group(Group {
            role: Role::Node,
            id: Some(t.id.clone().unwrap_or_else(|| t.label.clone())),
            link: safe_link(t.link.as_ref()),
            items,
            ..Group::default()
        }));
    }

    let down = |x: f64, colour: Color| -> Item {
        let mut across: Vec<(f64, f64)> = texts
            .iter()
            .filter(|t| t.w > 0.0 && t.x - 2.0 < x && x < t.right() + 2.0)
            .map(|t| (t.y, t.bottom()))
            .collect();
        across.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut line = PathBuilder::default();
        let mut y = top;
        for (from, to) in across {
            if from > y {
                line.move_to(x, y);
                line.line_to(x, from);
            }
            y = y.max(to);
        }
        if y < bottom {
            line.move_to(x, y);
            line.line_to(x, bottom);
        }
        Item::Shape(Shape::new(
            line.build(),
            None,
            Some(Stroke::new(colour, 2.0)),
        ))
    };

    // Lines down the chart, with their text under the axis.
    let under = bottom + 4.0 + sample.height + 2.0;
    // How far to the right each row of texts is taken.
    let mut taken: Vec<f64> = Vec::new();
    verts.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (x, task, mut label) in verts {
        deadline.check()?;
        let (from, to) = (x - label.width / 2.0, x + label.width / 2.0);
        let row = taken
            .iter()
            .position(|&end| end + 6.0 <= from)
            .unwrap_or(taken.len())
            .min(7);
        if row == taken.len() {
            taken.push(to);
        } else {
            taken[row] = taken[row].max(to);
        }
        let under = under + row as f64 * (sample.height + 2.0);
        label.recolor(look.vert);
        let mut items = vec![down(x, look.vert)];
        label.draw(&mut items, Point::new(x, under), Anchor::Middle);
        out.push(Item::Group(Group {
            role: Role::Node,
            id: Some(task.id.clone().unwrap_or_else(|| task.label.clone())),
            items,
            ..Group::default()
        }));
    }

    // Today, if the chart says when that is.
    if let Some(t) = today.filter(|t| (min..=max).contains(t)) {
        let x = x_of(t);
        out.push(down(x, look.today));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(s: &str) -> i64 {
        date::parse_iso(s).unwrap()
    }

    #[test]
    fn marks_fall_on_whole_units() {
        let (a, b) = (day("2024-02-27T10:00"), day("2024-03-20"));
        // Counted from the first day, weeks from the chosen day of the week.
        let ticks = |min: i64, max: i64, n: i64, unit: Unit, week_start: Option<usize>| {
            let day = date::start_of_day(min);
            ticks(min, max, n, unit, Origin { day, week_start })
        };
        let iso = |t: Vec<i64>| t.into_iter().map(date::to_iso).collect::<Vec<_>>();
        assert_eq!(
            iso(ticks(a, b, 1, Unit::Week, Some(1)).unwrap()),
            ["2024-03-04", "2024-03-11", "2024-03-18"]
        );
        assert_eq!(
            iso(ticks(a, b, 1, Unit::Week, Some(0)).unwrap()),
            ["2024-03-03", "2024-03-10", "2024-03-17"]
        );
        assert_eq!(
            iso(ticks(a, b, 1, Unit::Month, None).unwrap()),
            ["2024-03-01"]
        );
        assert_eq!(
            iso(ticks(a, day("2024-02-28T10:00"), 12, Unit::Hour, None).unwrap()),
            ["2024-02-27T12:00", "2024-02-28"]
        );
        assert_eq!(
            iso(ticks(day("2019-06-01"), day("2031-01-01"), 5, Unit::Year, None).unwrap()),
            ["2020-01-01", "2025-01-01", "2030-01-01"]
        );
        assert_eq!(
            iso(ticks(day("2023-11-15"), day("2024-07-01"), 3, Unit::Month, None).unwrap()),
            ["2024-01-01", "2024-04-01", "2024-07-01"]
        );
        // Days count on from the first day, over the end of a month; months
        // count from January and hours from midnight.
        assert_eq!(
            iso(ticks(day("2024-01-20"), day("2024-02-10"), 7, Unit::Day, None).unwrap()),
            ["2024-01-20", "2024-01-27", "2024-02-03", "2024-02-10"]
        );
        assert_eq!(
            iso(ticks(day("2023-12-15"), day("2025-01-01"), 5, Unit::Month, None).unwrap()),
            ["2024-01-01", "2024-06-01", "2024-11-01", "2025-01-01"]
        );
        assert_eq!(
            iso(ticks(
                day("2024-01-01T21:00"),
                day("2024-01-02T11:00"),
                5,
                Unit::Hour,
                None
            )
            .unwrap()),
            ["2024-01-02", "2024-01-02T05:00", "2024-01-02T10:00"]
        );
        assert_eq!(
            iso(ticks(
                day("2024-01-01T00:00:50"),
                day("2024-01-01T00:01:40"),
                25,
                Unit::Second,
                None
            )
            .unwrap()),
            [
                "2024-01-01T00:00:50",
                "2024-01-01T00:01",
                "2024-01-01T00:01:25"
            ]
        );
        assert_eq!(
            // Every second week, counted from the first Monday.
            iso(ticks(day("2024-01-01"), day("2024-02-01"), 2, Unit::Week, Some(1)).unwrap()),
            ["2024-01-01", "2024-01-15", "2024-01-29"]
        );
        // Without a chosen day, weeks begin on the day the chart starts.
        assert_eq!(
            iso(ticks(day("2024-02-28"), b, 1, Unit::Week, None).unwrap()),
            ["2024-02-28", "2024-03-06", "2024-03-13", "2024-03-20"]
        );
        // A distance so large that nothing stands on it gives no marks.
        assert_eq!(ticks(a, b, 999_999, Unit::Year, None), Some(Vec::new()));
        assert_eq!(ticks(a, b, 0, Unit::Day, None), Some(Vec::new()));
        assert_eq!(ticks(a, b, 999_999, Unit::Second, None), None);
        // Too many marks are refused, and the ends of time do no harm.
        assert_eq!(ticks(a, b, 1, Unit::Millisecond, None), None);
        assert!(ticks(date::earliest(), date::latest(), 1000, Unit::Year, None).is_some());
        assert!(ticks(date::earliest(), date::latest(), 1, Unit::Month, None).is_none());
        assert!(ticks(day("9999-12-01"), date::latest(), 1, Unit::Month, None).is_some());
    }
}
