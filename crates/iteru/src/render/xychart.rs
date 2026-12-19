//! Draws XY charts: bars and lines over two axes.

use serde_json::{Map, Value};

use super::draw::crosses;
use crate::error::Result;
use crate::geom::{Color, Point, Rect};
use crate::limits::Deadline;
use crate::model::{SeriesType, XyChart};
use crate::scene::{Anchor, Geom, Group, Item, Role, Shape, Stroke};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::{Config, flag, num};

/// The most marks on the axis of the values.
const MAX_TICKS: usize = 50;
/// The length of a mark on an axis.
const TICK: f64 = 5.0;
/// The side of the square of a legend entry.
const SQUARE: f64 = 12.0;

/// How one axis looks.
struct AxisLook {
    show_label: bool,
    show_title: bool,
    show_tick: bool,
    show_line: bool,
    label: TextStyle,
    title: TextStyle,
    tick: Color,
    line: Color,
}

fn axis_look(
    settings: Option<&Map<String, Value>>,
    vars: Option<&Map<String, Value>>,
    name: &str,
    cfg: &Config,
    most: f64,
) -> AxisLook {
    let own = settings
        .and_then(|m| m.get(name))
        .and_then(Value::as_object);
    let colour = |part: &str, default: Color| {
        vars.and_then(|m| m.get(&format!("{name}{part}Color")))
            .and_then(Value::as_str)
            .and_then(Color::parse)
            .unwrap_or(default)
    };
    let theme = &cfg.theme;
    AxisLook {
        show_label: flag(own, "showLabel", true),
        show_title: flag(own, "showTitle", true),
        show_tick: flag(own, "showTick", true),
        show_line: flag(own, "showAxisLine", true),
        label: TextStyle::new(
            num(own, "labelFontSize", 14.0, 4.0, 96.0).min(most),
            colour("Label", theme.text),
        ),
        title: TextStyle::new(
            num(own, "titleFontSize", 16.0, 4.0, 96.0).min(most),
            colour("Title", theme.text),
        ),
        tick: colour("Tick", theme.text),
        line: colour("Line", theme.text),
    }
}

/// A distance between marks that reads well: 1, 2 or 5 times a power of
/// ten, so that about `about` marks fit into `span`.
fn nice_step(span: f64, about: usize) -> f64 {
    let raw = span / about.max(1) as f64;
    let mag = 10f64.powf(raw.log10().floor());
    let n = raw / mag;
    let nice = if n <= 1.0 {
        1.0
    } else if n <= 2.0 {
        2.0
    } else if n <= 5.0 {
        5.0
    } else {
        10.0
    };
    nice * mag
}

/// The marks from `lo` to `hi`, `step` apart, on whole multiples of `step`.
fn ticks(lo: f64, hi: f64, step: f64) -> Vec<f64> {
    let mut out = Vec::new();
    if !(step > 0.0 && step.is_finite()) {
        return out;
    }
    let first = (lo / step - 1e-9).ceil();
    for i in 0..=MAX_TICKS {
        let t = (first + i as f64) * step;
        if t > hi + step * 1e-9 {
            break;
        }
        // No "-0".
        out.push(if t == 0.0 { 0.0 } else { t });
    }
    out
}

/// A number on an axis, with as many decimals as the distance between
/// marks needs.
/// `scale` is the largest number on the axis: all its numbers are written
/// the same way.
fn number(v: f64, step: f64, scale: f64) -> String {
    if scale >= 1e12 || step < 1e-9 {
        if v == 0.0 {
            return "0".into();
        }
        // A power of ten, with no more digits than tell the marks apart.
        let text = format!("{v:.3e}");
        let (digits, power) = text.split_once('e').unwrap_or((&text, "0"));
        let digits = digits.trim_end_matches('0').trim_end_matches('.');
        return format!("{digits}e{power}");
    }
    let decimals = (-step.log10().floor()).clamp(0.0, 9.0) as usize;
    format!("{v:.decimals$}")
}

/// A value as it was written.
fn plain(v: f64) -> String {
    super::draw::plain_number(v)
}

/// The range `lo..hi` made wide enough to divide by.
fn widen(lo: f64, hi: f64) -> (f64, f64) {
    let scale = lo.abs().max(hi.abs());
    if hi - lo > scale * 1e-9 && hi - lo >= 1e-290 {
        (lo, hi)
    } else {
        let pad = if scale > 0.0 {
            (scale * 0.1).max(1e-290)
        } else {
            1.0
        };
        (lo - pad, hi + pad)
    }
}

/// Turns the lines of a text so that they read from bottom to top, centred
/// on `c`.
pub(super) fn draw_upright(block: &TextBlock, out: &mut Vec<Item>, c: Point) {
    let mut lines = Vec::new();
    block.draw(&mut lines, Point::new(0.0, 0.0), Anchor::Middle);
    let n = lines.len() as f64;
    for (i, item) in lines.into_iter().enumerate() {
        if let Item::Text(mut t) = item {
            // The lines stand side by side, the first one on the left.
            t.x = c.x + (i as f64 - (n - 1.0) / 2.0) * block.leading + t.size * 0.35;
            t.y = c.y;
            t.rotate = -90.0;
            out.push(Item::Text(t));
        }
    }
}

/// A line with many more points than the picture is wide keeps, for each
/// unit of width, its first, lowest, highest and last point. It looks the
/// same and is far shorter.
fn thin(points: &[Point], horizontal: bool) -> Vec<Point> {
    let (first, last) = match (points.first(), points.last()) {
        (Some(a), Some(b)) => (*a, *b),
        _ => return Vec::new(),
    };
    // Along the x-axis and across it.
    let along = |p: &Point| if horizontal { p.y } else { p.x };
    let across = |p: &Point| if horizontal { p.x } else { p.y };
    let span = (along(&last) - along(&first)).abs();
    if points.len() as f64 <= span.max(1.0) * 4.0 {
        return points.to_vec();
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i < points.len() {
        let cell = along(&points[i]).floor();
        let mut j = i;
        let (mut low, mut high) = (i, i);
        while j < points.len() && along(&points[j]).floor() == cell {
            if across(&points[j]) < across(&points[low]) {
                low = j;
            }
            if across(&points[j]) > across(&points[high]) {
                high = j;
            }
            j += 1;
        }
        let mut keep = [i, low.min(high), low.max(high), j - 1];
        keep.sort_unstable();
        for (k, &at) in keep.iter().enumerate() {
            if k == 0 || at != keep[k - 1] {
                out.push(points[at]);
            }
        }
        i = j;
    }
    out
}

pub(super) fn draw(
    chart: &XyChart,
    cfg: &Config,
    config: &Map<String, Value>,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let settings = config.get("xyChart").and_then(Value::as_object);
    let vars = config
        .get("themeVariables")
        .and_then(Value::as_object)
        .and_then(|m| m.get("xyChart"))
        .and_then(Value::as_object);
    let width = num(settings, "width", 700.0, 100.0, 4000.0);
    let height = num(settings, "height", 500.0, 100.0, 4000.0);
    let show_data = flag(settings, "showDataLabel", false);
    let horizontal = chart.horizontal
        || settings
            .and_then(|m| m.get("chartOrientation"))
            .and_then(Value::as_str)
            == Some("horizontal");
    // No text is larger than an eighth of the chart.
    let most = (width.min(height) / 8.0).max(4.0);
    let x_look = axis_look(settings, vars, "xAxis", cfg, most);
    let y_look = axis_look(settings, vars, "yAxis", cfg, most);
    // The colours of the series: those of the chart, or those of the theme.
    let own: Vec<Color> = vars
        .and_then(|m| m.get("plotColorPalette"))
        .and_then(Value::as_str)
        .map(|s| s.split(',').take(64).filter_map(Color::parse).collect())
        .unwrap_or_default();
    let colour = |i: usize| {
        if own.is_empty() {
            theme.series_colour(i)
        } else {
            own[i % own.len()]
        }
    };

    // The places along the x-axis.
    let x = &chart.x_axis;
    let longest = chart
        .series
        .iter()
        .map(|s| s.values.len())
        .max()
        .unwrap_or(0);
    let n = x.categories.len().max(longest).max(1);
    let x_range = x
        .categories
        .is_empty()
        .then(|| x.min.zip(x.max))
        .flatten()
        .filter(|(a, b)| a < b);
    // How far along the axis the place `i` is, from 0 to 1. A bar has half
    // a place of room at each end.
    let inset = 0.5 / n as f64;
    let along = |i: usize| inset + i as f64 / n as f64;
    let band = 1.0 / n as f64;

    // The axis of the values.
    let bars = chart
        .series
        .iter()
        .filter(|s| s.kind == SeriesType::Bar)
        .count();
    let all = || {
        chart
            .series
            .iter()
            .flat_map(|s| &s.values)
            .copied()
            .filter(|v| v.is_finite())
    };
    let mut lo = all().fold(f64::INFINITY, f64::min);
    let mut hi = all().fold(f64::NEG_INFINITY, f64::max);
    if lo > hi {
        (lo, hi) = (0.0, 1.0);
    }
    if bars > 0 {
        // Bars grow from nothing.
        lo = lo.min(0.0);
        hi = hi.max(0.0);
    }
    let fixed = (chart.y_axis.min, chart.y_axis.max);
    // An end that is given stays where it is; the other gives way to it.
    let (lo, hi) = match fixed {
        (Some(a), Some(b)) => (a.min(b), b.max(a)),
        (Some(a), None) => (a, hi.max(a)),
        (None, Some(b)) => (lo.min(b), b),
        (None, None) => (lo, hi),
    };
    let (mut lo, mut hi) = widen(lo, hi);
    if let Some(a) = fixed.0.filter(|a| *a < hi) {
        lo = a;
    }
    if let Some(b) = fixed.1.filter(|b| *b > lo) {
        hi = b;
    }
    let about = if horizontal {
        (width / 90.0) as usize
    } else {
        (height / 55.0) as usize
    }
    .clamp(2, 12);
    let step = nice_step(hi - lo, about);
    // An end the chart does not name moves out to the next mark.
    if fixed.0.is_none() {
        lo = (lo / step + 1e-9).floor() * step;
        if show_data && bars > 0 && lo < 0.0 {
            // Room for the values written at the ends of bars below nothing.
            lo -= step;
        }
    }
    if fixed.1.is_none() {
        hi = (hi / step - 1e-9).ceil() * step;
    }
    let (lo, hi) = widen(lo, hi);
    let marks = ticks(lo, hi, step);
    let up = |v: f64| ((v - lo) / (hi - lo)).clamp(0.0, 1.0);

    // The texts on the axes.
    let (c_look, v_look) = (&x_look, &y_look);
    let v_labels: Vec<TextBlock> = if v_look.show_label {
        marks
            .iter()
            .map(|&t| TextBlock::simple(&number(t, step, lo.abs().max(hi.abs())), &v_look.label))
            .collect()
    } else {
        Vec::new()
    };
    let mut c_labels: Vec<(f64, TextBlock)> = Vec::new();
    if c_look.show_label {
        if let Some((a, b)) = x_range {
            // Numbers along the x-axis: the first place is `a`, the last `b`.
            let step = nice_step(b - a, 8);
            for t in ticks(a, b, step) {
                let at = inset + (t - a) / (b - a) * (1.0 - 2.0 * inset);
                c_labels.push((
                    at,
                    TextBlock::simple(&number(t, step, a.abs().max(b.abs())), &c_look.label),
                ));
            }
        } else {
            for (i, name) in x.categories.iter().enumerate() {
                if i % 256 == 0 {
                    deadline.check()?;
                }
                c_labels.push((
                    along(i),
                    TextBlock::layout(&RichText::parse(name, false), &c_look.label, None),
                ));
            }
        }
    }
    let widest =
        |blocks: &mut dyn Iterator<Item = &TextBlock>| blocks.map(|b| b.width).fold(0.0, f64::max);
    let highest =
        |blocks: &mut dyn Iterator<Item = &TextBlock>| blocks.map(|b| b.height).fold(0.0, f64::max);
    let title_of = |axis: &crate::model::XyAxis, look: &AxisLook| {
        axis.title
            .as_deref()
            .filter(|t| look.show_title && !t.trim().is_empty())
            .map(|t| TextBlock::layout(&RichText::parse(t, false), &look.title, None))
    };
    let c_title = title_of(&chart.x_axis, c_look);
    let v_title = title_of(&chart.y_axis, v_look);

    // The legend: a row of names above the plot, broken where it is full.
    let legend_style = TextStyle::new(theme.font_size.min(14.0), theme.text);
    let mut legend: Vec<(usize, TextBlock)> = Vec::new();
    for (i, s) in chart.series.iter().enumerate() {
        if let Some(name) = s.name.as_deref().filter(|n| !n.trim().is_empty())
            && legend.len() < 200
        {
            legend.push((
                i,
                TextBlock::layout(&RichText::parse(name, false), &legend_style, None),
            ));
        }
    }
    // Each row with its width, its height and its entries.
    type Row = (f64, f64, Vec<(usize, TextBlock)>);
    let mut legend_rows: Vec<Row> = Vec::new();
    for (i, block) in legend {
        let w = SQUARE + 4.0 + block.width + 16.0;
        let h = block.height.max(SQUARE) + 6.0;
        match legend_rows.last_mut() {
            Some((row_w, row_h, row)) if *row_w + w <= width => {
                *row_w += w;
                *row_h = row_h.max(h);
                row.push((i, block));
            }
            _ => legend_rows.push((w, h, vec![(i, block)])),
        }
    }
    let legend_h: f64 = legend_rows.iter().map(|r| r.1).sum::<f64>()
        + if legend_rows.is_empty() { 0.0 } else { 8.0 };

    // The room around the plot. The axis on the left has upright texts, the
    // one at the bottom has lying ones.
    let (left_labels, bottom_labels): (f64, f64) = if horizontal {
        (
            widest(&mut c_labels.iter().map(|(_, b)| b)),
            highest(&mut v_labels.iter()),
        )
    } else {
        (
            widest(&mut v_labels.iter()),
            highest(&mut c_labels.iter().map(|(_, b)| b)),
        )
    };
    let (left_title, bottom_title) = if horizontal {
        (&c_title, &v_title)
    } else {
        (&v_title, &c_title)
    };
    let (left_look, bottom_look) = if horizontal {
        (c_look, v_look)
    } else {
        (v_look, c_look)
    };
    let room = |look: &AxisLook, labels: f64| {
        (if look.show_tick { TICK } else { 0.0 }) + if labels > 0.0 { labels + 6.0 } else { 0.0 }
    };
    let left = room(left_look, left_labels) + left_title.as_ref().map_or(0.0, |t| t.height + 10.0);
    let bottom =
        room(bottom_look, bottom_labels) + bottom_title.as_ref().map_or(0.0, |t| t.height + 8.0);
    // Room above a standing chart for the value on its highest bar.
    let data_style = TextStyle::new((x_look.label.size - 2.0).max(4.0), theme.text);
    let head = if show_data && bars > 0 && !horizontal {
        legend_h + TextBlock::simple("0", &data_style).height + 6.0
    } else {
        legend_h
    };
    let plot = Rect::new(
        left,
        head,
        (width - left - 12.0).max(60.0),
        (height - head - bottom).max(60.0),
    );
    // A point of the plot from how far along the x-axis and how far up the
    // values it is.
    let at = |c: f64, v: f64| {
        if horizontal {
            Point::new(plot.x + v * plot.w, plot.y + c * plot.h)
        } else {
            Point::new(plot.x + c * plot.w, plot.bottom() - v * plot.h)
        }
    };
    let band_px = band * if horizontal { plot.h } else { plot.w };

    let mut out = Vec::new();

    // The series: bars side by side in each place, lines over them.
    let mut bar_index = 0;
    let mut drawn: Vec<Item> = Vec::new();
    let mut lines_drawn: Vec<Item> = Vec::new();
    for (si, s) in chart.series.iter().enumerate() {
        deadline.check()?;
        let fill = colour(si);
        let mut items = Vec::new();
        match s.kind {
            SeriesType::Bar => {
                let each = band * 0.8 / bars.max(1) as f64;
                let from = -band * 0.4 + bar_index as f64 * each;
                bar_index += 1;
                let base = up(0.0);
                let bar_px = each * if horizontal { plot.h } else { plot.w };
                if bar_px < 0.5 {
                    // Bars far thinner than can be seen: for each unit of
                    // width one bar, from the lowest to the highest of them.
                    let mut run: Option<(i64, f64, f64)> = None;
                    let flush = |run: Option<(i64, f64, f64)>, items: &mut Vec<Item>| {
                        if let Some((unit, low, high)) = run {
                            let c0 = unit as f64 / band_px.max(1e-9) * band;
                            let c1 = (unit + 1) as f64 / band_px.max(1e-9) * band;
                            let (a, b) = (at(c0, low), at(c1.min(1.0), high));
                            items.push(Item::Shape(Shape::rect(
                                Rect::new(
                                    a.x.min(b.x),
                                    a.y.min(b.y),
                                    (a.x - b.x).abs(),
                                    (a.y - b.y).abs(),
                                ),
                                0.0,
                                Some(fill),
                                None,
                            )));
                        }
                    };
                    for (i, &v) in s.values.iter().enumerate().take(n) {
                        if i % 1024 == 0 {
                            deadline.check()?;
                        }
                        if !v.is_finite() {
                            continue;
                        }
                        let unit = ((along(i) + from) / band * band_px).floor() as i64;
                        let (low, high) = (base.min(up(v)), base.max(up(v)));
                        run = match run {
                            Some((u, l, h)) if u == unit => Some((u, l.min(low), h.max(high))),
                            other => {
                                flush(other, &mut items);
                                Some((unit, low, high))
                            }
                        };
                    }
                    flush(run, &mut items);
                }
                for (i, &v) in s.values.iter().enumerate().take(n) {
                    if bar_px < 0.5 {
                        break;
                    }
                    if i % 1024 == 0 {
                        deadline.check()?;
                    }
                    if !v.is_finite() {
                        continue;
                    }
                    let c0 = along(i) + from;
                    let (a, b) = (at(c0, base), at(c0 + each, up(v)));
                    let r = Rect::new(
                        a.x.min(b.x),
                        a.y.min(b.y),
                        (a.x - b.x).abs(),
                        (a.y - b.y).abs(),
                    );
                    items.push(Item::Shape(Shape::rect(r, 0.0, Some(fill), None)));
                    if show_data && bar_px >= 6.0 {
                        let text = TextBlock::simple(&plain(v), &data_style);
                        // A value that is wider than its bar would run into
                        // its neighbours: it is left out.
                        let room = if horizontal { text.height } else { text.width };
                        if room > bar_px + 2.0 {
                            continue;
                        }
                        let end = at(c0 + each / 2.0, up(v));
                        let below = v < 0.0;
                        if horizontal {
                            let (x, anchor) = if below {
                                (end.x - 4.0, Anchor::End)
                            } else {
                                (end.x + 4.0, Anchor::Start)
                            };
                            text.draw(&mut items, Point::new(x, end.y - text.height / 2.0), anchor);
                        } else {
                            let y = if below {
                                end.y + 3.0
                            } else {
                                end.y - 3.0 - text.height
                            };
                            text.draw(&mut items, Point::new(end.x, y), Anchor::Middle);
                        }
                    }
                }
            }
            SeriesType::Line => {
                let points: Vec<Point> = s
                    .values
                    .iter()
                    .enumerate()
                    .take(n)
                    .filter(|(_, v)| v.is_finite())
                    .map(|(i, &v)| at(along(i), up(v)))
                    .collect();
                if points.len() > 1 {
                    items.push(Item::Shape(Shape::new(
                        Geom::Polyline {
                            points: thin(&points, horizontal),
                        },
                        None,
                        Some(Stroke::new(fill, 2.0)),
                    )));
                }
                // The texts at the points: over them, or to the right.
                let shown = s.labels.iter().zip(&s.values).enumerate().take(n);
                for (i, (text, &v)) in shown {
                    if i % 256 == 0 {
                        deadline.check()?;
                    }
                    if text.trim().is_empty() || !v.is_finite() {
                        continue;
                    }
                    let style = TextStyle::new(12.0, fill);
                    let t = TextBlock::layout(&RichText::parse(text, false), &style, Some(160.0));
                    let p = at(along(i), up(v));
                    if horizontal {
                        let spot = Point::new(p.x + 8.0, p.y - t.height / 2.0);
                        t.draw(&mut items, spot, Anchor::Start);
                    } else {
                        // Where the line does not run through the text.
                        let beside = |k: usize| Some(at(along(k), up(*s.values.get(k)?)));
                        let near = [i.checked_sub(1).and_then(beside), beside(i + 1)];
                        let (w, h) = (t.width, t.height);
                        let spots = [
                            (p.x - w / 2.0, p.y - 7.0 - h),
                            (p.x + 5.0, p.y - 5.0 - h),
                            (p.x - w - 5.0, p.y - 5.0 - h),
                            (p.x - w / 2.0, p.y + 7.0),
                        ]
                        .map(|(x, y)| Rect::new(x, y, w, h));
                        let free = |r: &&Rect| {
                            r.y >= plot.y
                                && r.bottom() <= plot.bottom()
                                && !near.iter().flatten().any(|q| crosses(p, *q, r))
                        };
                        let r = spots.iter().find(free).unwrap_or(&spots[0]);
                        t.draw_centered(&mut items, r.center());
                    }
                }
                // A dot on each value, where there is room for dots.
                if band_px >= 12.0 || points.len() == 1 {
                    for p in &points {
                        items.push(Item::Shape(Shape::new(
                            Geom::Ellipse {
                                center: *p,
                                rx: 3.0,
                                ry: 3.0,
                            },
                            Some(fill),
                            None,
                        )));
                    }
                }
            }
        }
        let group = Item::Group(Group {
            role: Role::Node,
            id: Some(
                s.name
                    .clone()
                    .filter(|n| !n.trim().is_empty())
                    .unwrap_or_else(|| format!("series {}", si + 1)),
            ),
            items,
            ..Group::default()
        });
        match s.kind {
            SeriesType::Bar => drawn.push(group),
            SeriesType::Line => lines_drawn.push(group),
        }
    }
    out.extend(drawn);

    // The axes, over the bars and under the lines.
    let mut axes = Vec::new();
    let (c0, c1) = (at(0.0, 0.0), at(1.0, 0.0));
    // The values are written on the left of a standing chart and under a
    // lying one.
    let v_side = if horizontal { 1.0 } else { 0.0 };
    let (v0, v1) = (at(v_side, 0.0), at(v_side, 1.0));
    // Where the bars start, if that is not the edge of the plot.
    if bars > 0 && lo < 0.0 && hi > 0.0 {
        axes.push(Item::Shape(Shape::line(
            at(0.0, up(0.0)),
            at(1.0, up(0.0)),
            Stroke::new(c_look.line.with_alpha(0.5), 1.0),
        )));
    }
    if c_look.show_line {
        axes.push(Item::Shape(Shape::line(
            c0,
            c1,
            Stroke::new(c_look.line, 2.0),
        )));
    }
    if v_look.show_line {
        axes.push(Item::Shape(Shape::line(
            v0,
            v1,
            Stroke::new(v_look.line, 2.0),
        )));
    }
    // Away from the plot: down for the axis at the bottom, left for the one
    // on the left.
    let c_out = if horizontal {
        Point::new(-1.0, 0.0)
    } else {
        Point::new(0.0, 1.0)
    };
    let v_out = if horizontal {
        Point::new(0.0, 1.0)
    } else {
        Point::new(-1.0, 0.0)
    };
    let place = |axes: &mut Vec<Item>,
                 look: &AxisLook,
                 p: Point,
                 away: Point,
                 label: Option<&TextBlock>| {
        let tick = if look.show_tick { TICK } else { 0.0 };
        if look.show_tick {
            axes.push(Item::Shape(Shape::line(
                p,
                Point::new(p.x + away.x * TICK, p.y + away.y * TICK),
                Stroke::new(look.tick, 2.0),
            )));
        }
        if let Some(text) = label {
            if away.x < 0.0 {
                text.draw(
                    axes,
                    Point::new(p.x - tick - 6.0, p.y - text.height / 2.0),
                    Anchor::End,
                );
            } else {
                text.draw(axes, Point::new(p.x, p.y + tick + 4.0), Anchor::Middle);
            }
        }
    };
    // Texts along an axis are left out where they would run into the one
    // before.
    let mut last_end = f64::NEG_INFINITY;
    for (i, (c, text)) in c_labels.iter().enumerate() {
        if i % 256 == 0 {
            deadline.check()?;
        }
        let p = at(*c, 0.0);
        let (from, to) = if horizontal {
            (p.y - text.height / 2.0, p.y + text.height / 2.0)
        } else {
            (p.x - text.width / 2.0, p.x + text.width / 2.0)
        };
        let fits = from >= last_end + 4.0;
        if fits {
            last_end = to;
        }
        // Marks stand closer than texts, but not closer than they can be
        // told apart.
        if fits || band_px >= 4.0 {
            place(&mut axes, c_look, p, c_out, fits.then_some(text));
        }
    }
    if !c_look.show_label && c_look.show_tick && band_px >= 4.0 {
        for i in 0..n {
            place(&mut axes, c_look, at(along(i), 0.0), c_out, None);
        }
    }
    let mut last_end = f64::NEG_INFINITY;
    for (i, &t) in marks.iter().enumerate() {
        let p = at(v_side, up(t));
        let text = v_labels.get(i);
        let fits = text.is_none_or(|text| {
            // Along the bottom the texts run to the right; up the side the
            // marks come from the bottom.
            let (from, to) = if horizontal {
                (p.x - text.width / 2.0, p.x + text.width / 2.0)
            } else {
                (-(p.y + text.height / 2.0), -(p.y - text.height / 2.0))
            };
            let fits = from >= last_end + 4.0;
            if fits {
                last_end = to;
            }
            fits
        });
        place(&mut axes, v_look, p, v_out, text.filter(|_| fits));
    }
    // The titles of the axes.
    if let Some(t) = left_title {
        draw_upright(
            t,
            &mut axes,
            Point::new(t.height / 2.0, plot.y + plot.h / 2.0),
        );
    }
    if let Some(t) = bottom_title {
        t.draw(
            &mut axes,
            Point::new(
                plot.x + plot.w / 2.0,
                plot.bottom() + room(bottom_look, bottom_labels) + 4.0,
            ),
            Anchor::Middle,
        );
    }
    out.push(Item::Group(Group {
        role: Role::Other,
        items: axes,
        ..Group::default()
    }));
    out.extend(lines_drawn);

    // The legend.
    let mut y = 0.0;
    for (row_w, row_h, row) in legend_rows {
        let mut x = plot.x + ((plot.w - row_w) / 2.0).max(-plot.x);
        for (i, block) in row {
            let mut items = vec![Item::Shape(Shape::rect(
                Rect::new(x, y + (row_h - SQUARE) / 2.0, SQUARE, SQUARE),
                0.0,
                Some(colour(i)),
                None,
            ))];
            block.draw(
                &mut items,
                Point::new(x + SQUARE + 4.0, y + (row_h - block.height) / 2.0),
                Anchor::Start,
            );
            x += SQUARE + 4.0 + block.width + 16.0;
            out.push(Item::Group(Group {
                role: Role::Other,
                items,
                ..Group::default()
            }));
        }
        y += row_h;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_stand_on_round_numbers() {
        assert_eq!(nice_step(100.0, 10), 10.0);
        assert_eq!(nice_step(7000.0, 8), 1000.0);
        assert_eq!(nice_step(1.0, 8), 0.2);
        assert_eq!(nice_step(30.0, 8), 5.0);
        assert_eq!(ticks(0.0, 10.0, 2.5), [0.0, 2.5, 5.0, 7.5, 10.0]);
        assert_eq!(ticks(-1.0, 1.0, 1.0), [-1.0, 0.0, 1.0]);
        assert_eq!(ticks(4000.0, 11000.0, 1000.0).len(), 8);
        assert_eq!(ticks(0.3, 0.9, 0.2).len(), 3);
        // Never more than the most, whatever the numbers.
        assert!(ticks(0.0, 1e15, 1.0).len() <= MAX_TICKS + 1);
        assert!(ticks(0.0, 1.0, 0.0).is_empty());
        assert!(ticks(0.0, 1.0, f64::NAN).is_empty());
    }

    #[test]
    fn long_lines_are_thinned_without_losing_their_shape() {
        let few: Vec<Point> = (0..100).map(|i| Point::new(i as f64 * 5.0, 1.0)).collect();
        assert_eq!(thin(&few, false), few);
        // 50000 points over 500 units: at most four are kept for each unit.
        let many: Vec<Point> = (0..50_000)
            .map(|i| Point::new(i as f64 / 100.0, ((i * 7919) % 1000) as f64))
            .collect();
        let out = thin(&many, false);
        assert!(
            out.len() <= 4 * 501 && out.len() >= 2 * 500,
            "{}",
            out.len()
        );
        assert_eq!((out[0], out[out.len() - 1]), (many[0], many[49_999]));
        assert!(out.windows(2).all(|p| p[0].x <= p[1].x));
        // The highest and the lowest point of every unit are still there.
        for cell in [0usize, 17, 499] {
            let of = |ps: &[Point], pick: fn(f64, f64) -> f64, start: f64| {
                ps.iter()
                    .filter(|p| p.x.floor() as usize == cell)
                    .map(|p| p.y)
                    .fold(start, pick)
            };
            assert_eq!(of(&many, f64::max, f64::MIN), of(&out, f64::max, f64::MIN));
            assert_eq!(of(&many, f64::min, f64::MAX), of(&out, f64::min, f64::MAX));
        }
        // Lying down, the same along the other direction.
        let lying: Vec<Point> = many.iter().map(|p| Point::new(p.y, p.x)).collect();
        assert_eq!(thin(&lying, true).len(), out.len());
        assert!(thin(&[], false).is_empty());
    }

    #[test]
    fn numbers_on_the_axis() {
        assert_eq!(number(5000.0, 1000.0, 5000.0), "5000");
        assert_eq!(number(0.5, 0.5, 1.0), "0.5");
        assert_eq!(number(1.0, 0.25, 1.0), "1.0");
        assert_eq!(number(0.0, 0.2, 1.0), "0.0");
        assert_eq!(number(1e15, 1e14, 1e15), "1e15");
        // All numbers of one axis are written the same way, without noise.
        assert_eq!(number(5e14, 1e14, 1e15), "5e14");
        assert_eq!(number(-2.5e14, 5e13, 1e15), "-2.5e14");
        assert_eq!(number(0.0, 1e14, 1e15), "0");
        assert_eq!(number(1.9999999999999999e-290, 1e-290, 2e-290), "2e-290");
        assert_eq!(number(2e-12, 1e-12, 4e-12), "2e-12");
        assert_eq!(plain(42.5), "42.5");
        assert_eq!(plain(7.0), "7");
    }

    #[test]
    fn a_range_of_nothing_is_made_wider() {
        assert_eq!(widen(0.0, 10.0), (0.0, 10.0));
        assert_eq!(widen(0.0, 0.0), (-1.0, 1.0));
        let (a, b) = widen(5.0, 5.0);
        assert!(a < 5.0 && b > 5.0);
        let (a, b) = widen(1e15, 1e15);
        assert!(b - a > 1e13);
        let (a, b) = widen(1e-320, 1e-320);
        assert!(b - a >= 1e-290);
        for (lo, hi) in [(0.0, 0.0), (1e15, 1e15), (-1e-320, 1e-320), (-1e15, 1e15)] {
            let (lo, hi) = widen(lo, hi);
            let step = nice_step(hi - lo, 8);
            assert!(step.is_finite() && step > 0.0, "{lo} {hi}");
            let t = ticks(lo, hi, step);
            assert!(t.windows(2).all(|p| p[0] < p[1]), "{t:?}");
        }
    }
}
