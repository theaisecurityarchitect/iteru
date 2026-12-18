//! Draws quadrant charts.

use serde_json::{Map, Value};

use crate::error::Result;
use crate::geom::{Color, Point, Rect};
use crate::limits::Deadline;
use crate::model::{PointClass, Quadrant};
use crate::scene::{Anchor, Geom, Group, Item, Role, Shape, Stroke};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::{Config, num};

use super::xychart::draw_upright;

pub(super) fn draw(
    q: &Quadrant,
    cfg: &Config,
    config: &Map<String, Value>,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let settings = config.get("quadrantChart").and_then(Value::as_object);
    let vars = config.get("themeVariables").and_then(Value::as_object);
    let colour = |name: &str, default: Color| {
        vars.and_then(|m| m.get(name))
            .and_then(Value::as_str)
            .and_then(Color::parse)
            .unwrap_or(default)
    };
    let w = num(settings, "chartWidth", 500.0, 100.0, 4000.0);
    let h = num(settings, "chartHeight", 500.0, 100.0, 4000.0);
    let pad = num(settings, "quadrantPadding", 5.0, 0.0, 100.0);
    // No text is larger than an eighth of the chart.
    let most = (w.min(h) / 8.0).max(4.0);
    let size = |name: &str, default: f64| num(settings, name, default, 4.0, 96.0).min(most);
    let point_radius = num(settings, "pointRadius", 5.0, 0.0, 200.0);

    // The four quarters, each a shade further from the first.
    let shade = |steps: f64| {
        if theme.dark {
            theme.main_bkg.lighten(4.0 * steps)
        } else {
            theme.main_bkg.darken(3.0 * steps)
        }
    };
    let border_in = colour("quadrantInternalBorderStrokeFill", theme.node_border);
    let border_out = colour("quadrantExternalBorderStrokeFill", theme.node_border);
    let (hw, hh) = (w / 2.0, h / 2.0);
    // In the order the notation numbers them: top right, top left, bottom
    // left, bottom right.
    let quarters = [
        (&q.top_right, hw, 0.0),
        (&q.top_left, 0.0, 0.0),
        (&q.bottom_left, 0.0, hh),
        (&q.bottom_right, hw, hh),
    ];
    let mut out = Vec::new();
    // Where texts and points already are, for the texts of the points to
    // keep clear of.
    let mut taken: Vec<Rect> = Vec::new();
    for (i, (text, x, y)) in quarters.into_iter().enumerate() {
        let fill = colour(&format!("quadrant{}Fill", i + 1), shade(i as f64));
        let ink = colour(&format!("quadrant{}TextFill", i + 1), theme.node_text);
        let mut items = vec![Item::Shape(Shape::rect(
            Rect::new(x, y, hw, hh),
            0.0,
            Some(fill),
            None,
        ))];
        if let Some(text) = text.as_deref().filter(|t| !t.trim().is_empty()) {
            let style = TextStyle::new(size("quadrantLabelFontSize", 16.0), ink);
            let block = TextBlock::layout(
                &RichText::parse(text, false),
                &style,
                Some((hw - 2.0 * pad - 10.0).max(20.0)),
            );
            // In the middle of an empty chart; at the top where there are
            // points, to leave them the room.
            let top = if q.points.is_empty() {
                y + (hh - block.height) / 2.0
            } else {
                y + pad + 5.0
            };
            block.draw(&mut items, Point::new(x + hw / 2.0, top), Anchor::Middle);
            taken.push(Rect::new(
                x + (hw - block.width) / 2.0,
                top,
                block.width,
                block.height,
            ));
        }
        out.push(Item::Group(Group {
            role: Role::Cluster,
            id: text.clone(),
            items,
            ..Group::default()
        }));
    }
    // The lines between the quarters and the line around all four.
    let lines = vec![
        Item::Shape(Shape::line(
            Point::new(hw, 0.0),
            Point::new(hw, h),
            Stroke::new(border_in, 1.0),
        )),
        Item::Shape(Shape::line(
            Point::new(0.0, hh),
            Point::new(w, hh),
            Stroke::new(border_in, 1.0),
        )),
        Item::Shape(Shape::rect(
            Rect::new(0.0, 0.0, w, h),
            0.0,
            None,
            Some(Stroke::new(border_out, 2.0)),
        )),
    ];

    // The texts of the axes: under the chart and up its left side. One text
    // alone stands in the middle of its axis.
    let text_of = |text: &Option<String>, style: &TextStyle, room: f64| {
        text.as_deref()
            .filter(|t| !t.trim().is_empty())
            .map(|t| TextBlock::layout(&RichText::parse(t, false), style, Some(room)))
    };
    let x_style = TextStyle::new(
        size("xAxisLabelFontSize", 16.0),
        colour("quadrantXAxisTextFill", theme.text),
    );
    let y_style = TextStyle::new(
        size("yAxisLabelFontSize", 16.0),
        colour("quadrantYAxisTextFill", theme.text),
    );
    let mut axis_texts = Vec::new();
    let both = |axis: &crate::model::QuadrantAxis| axis.low.is_some() && axis.high.is_some();
    let (x_room, y_room) = (
        if both(&q.x_axis) { hw - 10.0 } else { w - 10.0 },
        if both(&q.y_axis) { hh - 10.0 } else { h - 10.0 },
    );
    let mid = |low: bool, two: bool, whole: f64| match (two, low) {
        (false, _) => whole / 2.0,
        (true, true) => whole / 4.0,
        (true, false) => whole * 3.0 / 4.0,
    };
    for (text, low) in [(&q.x_axis.low, true), (&q.x_axis.high, false)] {
        if let Some(block) = text_of(text, &x_style, x_room) {
            let x = mid(low, both(&q.x_axis), w);
            block.draw(&mut axis_texts, Point::new(x, h + 8.0), Anchor::Middle);
        }
    }
    for (text, low) in [(&q.y_axis.low, true), (&q.y_axis.high, false)] {
        if let Some(block) = text_of(text, &y_style, y_room) {
            // Up the side, the low end is at the bottom.
            let y = h - mid(low, both(&q.y_axis), h);
            draw_upright(
                &block,
                &mut axis_texts,
                Point::new(-8.0 - block.height / 2.0, y),
            );
        }
    }
    out.push(Item::Group(Group {
        role: Role::Other,
        items: lines,
        ..Group::default()
    }));

    // The points, each with its text under it.
    let point_fill = colour("quadrantPointFill", theme.series_colour(0));
    let label_style = TextStyle::new(
        size("pointLabelFontSize", 12.0),
        colour("quadrantPointTextFill", theme.text),
    );
    // First where every point is and how it looks, then the texts, so
    // that a text can keep clear of all points.
    struct Dot {
        c: Point,
        r: f64,
        shape: Item,
    }
    let mut dots: Vec<Dot> = Vec::with_capacity(q.points.len());
    for (i, p) in q.points.iter().enumerate() {
        if i % 256 == 0 {
            deadline.check()?;
        }
        // What the classes say, then what the point says itself.
        let mut look = PointClass::default();
        for name in &p.classes {
            if let Some(class) = q.classes.get(name) {
                look.radius = class.radius.or(look.radius);
                look.style.apply(&class.style);
            }
        }
        look.radius = p.radius.or(look.radius);
        look.style.apply(&p.style);
        let r = look.radius.unwrap_or(point_radius).clamp(0.0, 200.0);
        let c = Point::new(p.x.clamp(0.0, 1.0) * w, h - p.y.clamp(0.0, 1.0) * h);
        let opacity = look.style.opacity.unwrap_or(1.0).clamp(0.0, 1.0);
        let see_through = |c: Color| c.with_alpha(c.alpha() * opacity);
        let stroke = look.style.stroke.as_ref().and_then(|s| {
            let width = s.thickness.unwrap_or(1.0).clamp(0.0, 100.0);
            (width > 0.0).then(|| Stroke::new(see_through(s.paint.unwrap_or(point_fill)), width))
        });
        let shape = Item::Shape(Shape::new(
            Geom::Ellipse {
                center: c,
                rx: r,
                ry: r,
            },
            Some(see_through(look.style.fill.unwrap_or(point_fill))),
            stroke,
        ));
        taken.push(Rect::new(c.x - r, c.y - r, 2.0 * r, 2.0 * r));
        dots.push(Dot { c, r, shape });
    }
    let first_dot = taken.len() - dots.len();
    let hits = |a: &Rect, b: &Rect| {
        a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
    };
    for (i, (p, dot)) in q.points.iter().zip(dots).enumerate() {
        if i % 64 == 0 {
            deadline.check()?;
        }
        let (c, r) = (dot.c, dot.r);
        let mut items = vec![dot.shape];
        let block = TextBlock::layout(&RichText::parse(&p.label, false), &label_style, Some(w));
        // Under the point, over it, to its right or to its left: the first
        // place inside the chart where nothing else is. A text under or
        // over a point near the side is moved in to stay on the chart.
        let (tw, th) = (block.width, block.height);
        let mid = if tw <= w {
            c.x.clamp(tw / 2.0, w - tw / 2.0)
        } else {
            c.x
        };
        let places = [
            (
                Rect::new(mid - tw / 2.0, c.y + r + 3.0, tw, th),
                Anchor::Middle,
            ),
            (
                Rect::new(mid - tw / 2.0, c.y - r - 3.0 - th, tw, th),
                Anchor::Middle,
            ),
            (
                Rect::new(c.x + r + 4.0, c.y - th / 2.0, tw, th),
                Anchor::Start,
            ),
            (
                Rect::new(c.x - r - 4.0 - tw, c.y - th / 2.0, tw, th),
                Anchor::End,
            ),
        ];
        let inside = |b: &Rect| b.x >= 0.0 && b.x + b.w <= w && b.y >= 0.0 && b.y + b.h <= h;
        let free = |b: &Rect| {
            !taken
                .iter()
                .enumerate()
                .any(|(k, t)| k != first_dot + i && hits(b, t))
        };
        // Where neither fits, the text moves further down or up, past
        // what is in its way.
        let slide = |start: &Rect, down: bool| {
            let mut b = *start;
            for _ in 0..6 {
                let hit = taken
                    .iter()
                    .enumerate()
                    .find(|(k, t)| *k != first_dot + i && hits(&b, t))
                    .map(|(_, t)| *t);
                match hit {
                    None => return inside(&b).then_some(b),
                    Some(t) if down => b.y = t.y + t.h + 2.0,
                    Some(t) => b.y = t.y - 2.0 - b.h,
                }
            }
            None
        };
        let slid;
        let (place, anchor) = match places.iter().find(|(b, _)| inside(b) && free(b)) {
            Some(found) => found,
            None => match slide(&places[0].0, true).or_else(|| slide(&places[1].0, false)) {
                Some(b) => {
                    slid = (b, Anchor::Middle);
                    &slid
                }
                None => places.iter().find(|(b, _)| inside(b)).unwrap_or(&places[0]),
            },
        };
        let x = match anchor {
            Anchor::Start => place.x,
            Anchor::End => place.x + place.w,
            _ => place.x + place.w / 2.0,
        };
        if !block.is_empty() {
            block.draw(&mut items, Point::new(x, place.y), *anchor);
            taken.push(*place);
        }
        out.push(Item::Group(Group {
            role: Role::Node,
            id: Some(p.label.clone()),
            items,
            ..Group::default()
        }));
    }
    // The texts of the axes lie over everything, so that a large point at
    // the edge does not hide them.
    out.push(Item::Group(Group {
        role: Role::Other,
        items: axis_texts,
        ..Group::default()
    }));
    Ok(out)
}
