//! Draws pie charts.

use std::f64::consts::{FRAC_PI_2, TAU};

use crate::error::Result;
use crate::geom::{Point, Rect};
use crate::limits::Deadline;
use crate::model::Pie;
use crate::scene::{Anchor, Geom, Group, Item, PathBuilder, Role, Shape, Stroke};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::Config;

/// The radius of the pie.
const RADIUS: f64 = 185.0;
/// The side of the square of a legend entry.
const SQUARE: f64 = 18.0;
/// The room between two legend entries, and between a square and its text.
const GAP: f64 = 4.0;
/// The room between the pie and the legend.
const LEGEND_AWAY: f64 = 31.0;

/// The part of a circle around `c` from the angle `a0` to `a1`, clockwise.
fn sector(c: Point, r: f64, a0: f64, a1: f64) -> Geom {
    let at = |a: f64| (c.x + r * a.cos(), c.y + r * a.sin());
    let mut p = PathBuilder::new();
    p.move_to(c.x, c.y);
    let (x, y) = at(a0);
    p.line_to(x, y);
    // A curve stands in for at most a quarter of the circle.
    let n = ((a1 - a0) / FRAC_PI_2).ceil().clamp(1.0, 4.0);
    let step = (a1 - a0) / n;
    let k = 4.0 / 3.0 * (step / 4.0).tan() * r;
    for i in 0..n as usize {
        let s = a0 + step * i as f64;
        let e = s + step;
        let (sx, sy) = at(s);
        let (ex, ey) = at(e);
        p.cubic_to(
            sx - k * s.sin(),
            sy + k * s.cos(),
            ex + k * e.sin(),
            ey - k * e.cos(),
            ex,
            ey,
        );
    }
    p.close();
    p.build()
}

/// A number as it was written: without a fraction where there is none.
fn number(v: f64) -> String {
    super::draw::plain_number(v)
}

pub(super) fn draw(pie: &Pie, cfg: &Config, deadline: &Deadline) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let look = &theme.pie;
    let centre = Point::new(0.0, 0.0);
    let mut out = Vec::new();

    // The circle around the pie.
    if look.outer_stroke_width > 0.0 {
        let r = RADIUS + look.outer_stroke_width / 2.0;
        out.push(Item::Shape(Shape::new(
            Geom::Ellipse {
                center: centre,
                rx: r,
                ry: r,
            },
            None,
            Some(Stroke::new(look.outer_stroke, look.outer_stroke_width)),
        )));
    }

    let colour = |i: usize| {
        theme
            .palette
            .get(i % theme.palette.len().max(1))
            .copied()
            .unwrap_or(theme.main_bkg)
    };
    let between = (look.stroke_width > 0.0).then(|| Stroke::new(look.stroke, look.stroke_width));
    let total: f64 = pie.slices.iter().map(|s| s.value.max(0.0)).sum();
    let share_style = TextStyle::new(
        look.section_size.unwrap_or(theme.font_size + 1.0),
        look.section_text.unwrap_or(theme.text),
    );

    // The slices, clockwise from the top. The shares are written on top of
    // all of them, so that no slice covers the text of its neighbour.
    let mut shares = Vec::new();
    let mut share_boxes: Vec<Rect> = Vec::new();
    let mut angle = -FRAC_PI_2;
    let mut slices = Vec::new();
    for (i, s) in pie.slices.iter().enumerate() {
        if i % 256 == 0 {
            deadline.check()?;
        }
        let part = if total > 0.0 {
            (s.value.max(0.0) / total).clamp(0.0, 1.0)
        } else {
            0.0
        };
        if part <= 0.0 {
            continue;
        }
        let end = angle + part * TAU;
        let fill = Some(colour(i).with_alpha(look.opacity));
        let geom = if part >= 1.0 - 1e-9 {
            Geom::Ellipse {
                center: centre,
                rx: RADIUS,
                ry: RADIUS,
            }
        } else {
            sector(centre, RADIUS, angle, end)
        };
        slices.push(Item::Group(Group {
            role: Role::Node,
            id: Some(s.label.clone()),
            items: vec![Item::Shape(Shape::new(geom, fill, between.clone()))],
            ..Group::default()
        }));
        // A share that would read "0%" is left out.
        let percent = (part * 100.0).round();
        if percent >= 1.0 {
            let middle = (angle + end) / 2.0;
            let away = RADIUS * cfg.pie_text_position;
            let block = TextBlock::simple(&format!("{percent}%"), &share_style);
            let at = Point::new(
                centre.x + away * middle.cos(),
                centre.y + away * middle.sin(),
            );
            // A share that would be written over another is left out; the
            // legend still names the slice.
            let area = Rect::centered(at, block.width, block.height);
            let free = share_boxes.iter().all(|b: &Rect| {
                area.x >= b.right()
                    || b.x >= area.right()
                    || area.y >= b.bottom()
                    || b.y >= area.bottom()
            });
            if free {
                share_boxes.push(area);
                block.draw_centered(&mut shares, at);
            }
        }
        angle = end;
    }
    out.extend(slices);
    out.extend(shares);

    // The legend, to the right of the pie and centred on it.
    let legend_style = TextStyle::new(
        look.legend_size.unwrap_or(theme.font_size + 1.0),
        look.legend_text.unwrap_or(theme.text),
    );
    let mut rows = Vec::with_capacity(pie.slices.len());
    let mut height = 0.0;
    for (i, s) in pie.slices.iter().enumerate() {
        if i % 256 == 0 {
            deadline.check()?;
        }
        let text = if pie.show_data {
            format!("{} [{}]", s.label, number(s.value))
        } else {
            s.label.clone()
        };
        let block = TextBlock::layout(&RichText::parse(&text, false), &legend_style, None);
        let h = block.height.max(SQUARE);
        rows.push((block, h));
        height += h + GAP;
    }
    let left = centre.x + RADIUS + look.outer_stroke_width + LEGEND_AWAY;
    let mut top = centre.y - (height - GAP).max(0.0) / 2.0;
    for (i, (block, h)) in rows.into_iter().enumerate() {
        let c = colour(i);
        let mut items = vec![Item::Shape(Shape::rect(
            Rect {
                x: left,
                y: top + (h - SQUARE) / 2.0,
                w: SQUARE,
                h: SQUARE,
            },
            0.0,
            Some(c.with_alpha(look.opacity)),
            Some(Stroke::new(c, 1.0)),
        ))];
        block.draw(
            &mut items,
            Point::new(left + SQUARE + GAP, top + (h - block.height) / 2.0),
            Anchor::Start,
        );
        out.push(Item::Group(Group {
            role: Role::Other,
            items,
            ..Group::default()
        }));
        top += h + GAP;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sector_starts_and_ends_on_the_circle() {
        let c = Point::new(10.0, 20.0);
        for (a0, a1) in [(0.0, 0.1), (-FRAC_PI_2, 1.0), (0.0, TAU * 0.99), (1.0, 4.5)] {
            let Geom::Path { segments } = sector(c, 50.0, a0, a1) else {
                panic!("a path")
            };
            let mut ends = Vec::new();
            for s in &segments {
                match s {
                    crate::scene::Seg::Line(p) | crate::scene::Seg::Cubic(_, _, p) => ends.push(*p),
                    _ => {}
                }
            }
            for p in &ends {
                assert!((p.dist(c) - 50.0).abs() < 1e-9, "{p:?}");
            }
            let last = ends.last().unwrap();
            assert!((last.x - (c.x + 50.0 * a1.cos())).abs() < 1e-9);
            assert!((last.y - (c.y + 50.0 * a1.sin())).abs() < 1e-9);
            assert!(ends.len() <= 5);
        }
    }

    #[test]
    fn numbers_read_as_written() {
        assert_eq!(number(386.0), "386");
        assert_eq!(number(42.96), "42.96");
        assert_eq!(number(0.5), "0.5");
        assert_eq!(number(1e15), "1000000000000000");
        // Nothing is nothing, whatever its sign, and a number with hundreds
        // of digits is written short.
        assert_eq!(number(-0.0), "0");
        assert_eq!(number(1e-300), "1e-300");
        assert_eq!(number(0.000001), "0.000001");
    }
}
