//! Draws radar charts.

use std::f64::consts::{FRAC_PI_2, TAU};

use serde_json::{Map, Value};

use crate::error::Result;
use crate::geom::{Color, Point, Rect};
use crate::limits::Deadline;
use crate::model::{Graticule, Radar};
use crate::scene::{Anchor, Geom, Group, Item, PathBuilder, Role, Shape, Stroke, bounds_of};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::{Config, num};

/// The most rings the web has.
pub const MAX_RINGS: usize = 100;

/// A closed curve through `points` that bends softly at each of them. The
/// higher `tension`, from 0 to 1, the straighter the pieces between them.
fn closed_curve(points: &[Point], tension: f64) -> Geom {
    let n = points.len();
    let k = (1.0 - tension.clamp(0.0, 1.0)) / 6.0;
    let at = |i: usize| points[i % n];
    let mut p = PathBuilder::new();
    p.move_to(points[0].x, points[0].y);
    for i in 0..n {
        let (before, from, to, after) = (at(i + n - 1), at(i), at(i + 1), at(i + 2));
        p.cubic_to(
            from.x + (to.x - before.x) * k,
            from.y + (to.y - before.y) * k,
            to.x - (after.x - from.x) * k,
            to.y - (after.y - from.y) * k,
            to.x,
            to.y,
        );
    }
    p.close();
    p.build()
}

pub(super) fn draw(
    r: &Radar,
    cfg: &Config,
    config: &Map<String, Value>,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let settings = config.get("radar").and_then(Value::as_object);
    let vars = config
        .get("themeVariables")
        .and_then(Value::as_object)
        .and_then(|m| m.get("radar"))
        .and_then(Value::as_object);
    let colour = |name: &str, default: Color| {
        vars.and_then(|m| m.get(name))
            .and_then(Value::as_str)
            .and_then(Color::parse)
            .unwrap_or(default)
    };
    let width = num(settings, "width", 600.0, 100.0, 4000.0);
    let height = num(settings, "height", 600.0, 100.0, 4000.0);
    let margin = num(settings, "marginTop", 50.0, 0.0, 1000.0);
    let tension = num(settings, "curveTension", 0.17, 0.0, 1.0);
    let radius = (width.min(height) / 2.0 - margin).max(20.0);
    let axis_colour = colour("axisColor", theme.line);
    let web_colour = colour(
        "graticuleColor",
        if theme.dark {
            Color::hex(0x777777)
        } else {
            Color::hex(0xcccccc)
        },
    );
    let opacity = num(vars, "curveOpacity", 0.5, 0.0, 1.0);
    let curve_width = num(vars, "curveStrokeWidth", 2.0, 0.0, 20.0);
    // No text is larger than an eighth of the chart.
    let most = (width.min(height) / 8.0).max(4.0);
    let label_style = TextStyle::new(
        num(vars, "axisLabelFontSize", 12.0, 4.0, 96.0).min(most),
        theme.text,
    );
    let legend_style = TextStyle::new(
        num(vars, "legendFontSize", 12.0, 4.0, 96.0).min(most),
        theme.text,
    );
    let square = num(vars, "legendBoxSize", 12.0, 2.0, 100.0);

    let n = r.axes.len();
    // Clockwise from the top.
    let dir = |i: usize| {
        let a = -FRAC_PI_2 + TAU * i as f64 / n.max(1) as f64;
        (a.cos(), a.sin())
    };
    let at = |i: usize, far: f64| {
        let (cos, sin) = dir(i);
        Point::new(far * cos, far * sin)
    };
    let min = r.floor();
    let mut max = r.max.or(r.highest()).unwrap_or(f64::NEG_INFINITY);
    if !(max - min > min.abs().max(max.abs()) * 1e-9 && max - min >= 1e-290) {
        // Nothing to tell apart: any rim will do.
        max = min + min.abs().max(1.0);
    }
    let rings = r.ticks.map_or(5, |t| t as usize).clamp(1, MAX_RINGS);

    // The web: rings, with a corner on each axis if asked, and the axes.
    let mut web = Vec::new();
    for k in 1..=rings {
        let far = radius * k as f64 / rings as f64;
        let geom = if r.graticule == Graticule::Polygon && n >= 3 {
            Geom::Polygon {
                points: (0..n).map(|i| at(i, far)).collect(),
            }
        } else {
            Geom::Ellipse {
                center: Point::new(0.0, 0.0),
                rx: far,
                ry: far,
            }
        };
        // The whole web is tinted once, by its outermost ring.
        let fill = (k == rings).then(|| web_colour.with_alpha(0.15));
        web.push(Item::Shape(Shape::new(
            geom,
            fill,
            Some(Stroke::new(web_colour, 1.0)),
        )));
        if k % 16 == 0 {
            deadline.check()?;
        }
    }
    for (i, name) in r.axes.iter().enumerate() {
        if i % 256 == 0 {
            deadline.check()?;
        }
        web.push(Item::Shape(Shape::line(
            Point::new(0.0, 0.0),
            at(i, radius),
            Stroke::new(axis_colour, 1.0),
        )));
        // The name stands beyond the end of the axis, away from the chart.
        let block = TextBlock::layout(&RichText::parse(name, false), &label_style, None);
        let (cos, sin) = dir(i);
        let p = at(i, radius * 1.05 + 4.0);
        let anchor = if cos > 0.2 {
            Anchor::Start
        } else if cos < -0.2 {
            Anchor::End
        } else {
            Anchor::Middle
        };
        let top = if sin < -0.2 {
            p.y - block.height
        } else if sin > 0.2 {
            p.y
        } else {
            p.y - block.height / 2.0
        };
        block.draw(&mut web, Point::new(p.x, top), anchor);
    }
    let mut out = vec![Item::Group(Group {
        role: Role::Other,
        items: web,
        ..Group::default()
    })];

    // The curves.
    for (si, s) in r.series.iter().enumerate() {
        deadline.check()?;
        let ink = theme.series_colour(si);
        let points: Vec<Point> = s
            .values
            .iter()
            .take(n)
            .enumerate()
            .map(|(i, &v)| {
                let share = if v.is_finite() {
                    ((v - min) / (max - min)).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                at(i, radius * share)
            })
            .collect();
        let stroke = (curve_width > 0.0).then(|| Stroke::new(ink, curve_width));
        let fill = Some(ink.with_alpha(opacity));
        let geom = match points.len() {
            0 => None,
            // One value is a dot, two are a line.
            1 => Some(Geom::Ellipse {
                center: points[0],
                rx: 3.0,
                ry: 3.0,
            }),
            2 => Some(Geom::Polyline {
                points: points.clone(),
            }),
            _ if r.graticule == Graticule::Polygon => Some(Geom::Polygon { points }),
            _ => Some(closed_curve(&points, tension)),
        };
        let items = geom
            .map(|g| {
                let line_only = matches!(g, Geom::Polyline { .. });
                vec![Item::Shape(Shape::new(
                    g,
                    if line_only { None } else { fill },
                    stroke.or_else(|| line_only.then(|| Stroke::new(ink, 2.0))),
                ))]
            })
            .unwrap_or_default();
        out.push(Item::Group(Group {
            role: Role::Node,
            id: Some(s.name.clone()),
            items,
            ..Group::default()
        }));
    }

    // The legend, to the right of all that is drawn, from the top down.
    if r.show_legend && !r.series.is_empty() {
        let drawn = bounds_of(&out).unwrap_or_default();
        let left = drawn.x + drawn.w + 24.0;
        let mut top = -radius;
        for (si, s) in r.series.iter().enumerate().take(200) {
            let block = TextBlock::layout(&RichText::parse(&s.name, false), &legend_style, None);
            let row = block.height.max(square);
            let ink = theme.series_colour(si);
            let mut items = vec![Item::Shape(Shape::rect(
                Rect::new(left, top + (row - square) / 2.0, square, square),
                0.0,
                Some(ink.with_alpha(opacity)),
                Some(Stroke::new(ink, 1.0)),
            ))];
            block.draw(
                &mut items,
                Point::new(left + square + 6.0, top + (row - block.height) / 2.0),
                Anchor::Start,
            );
            out.push(Item::Group(Group {
                role: Role::Other,
                items,
                ..Group::default()
            }));
            top += row + 6.0;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Seg;

    #[test]
    fn a_closed_curve_runs_through_its_points() {
        let points = vec![
            Point::new(0.0, -10.0),
            Point::new(10.0, 0.0),
            Point::new(0.0, 10.0),
            Point::new(-10.0, 0.0),
        ];
        let Geom::Path { segments } = closed_curve(&points, 0.17) else {
            panic!("a path")
        };
        let ends: Vec<Point> = segments
            .iter()
            .filter_map(|s| match s {
                Seg::Cubic(_, _, p) => Some(*p),
                _ => None,
            })
            .collect();
        assert_eq!(ends, [points[1], points[2], points[3], points[0]]);
        // With all the tension there is, the pieces are straight.
        let Geom::Path { segments } = closed_curve(&points, 1.0) else {
            panic!("a path")
        };
        for (s, from) in segments.iter().skip(1).zip(&points) {
            if let Seg::Cubic(a, _, _) = s {
                assert_eq!(a, from);
            }
        }
    }
}
