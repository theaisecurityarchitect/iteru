//! Draws Ishikawa diagrams: the problem is the head of a fish, its causes
//! are the bones, above and below the spine in turn.

use serde_json::{Map, Value};

use super::draw::ink_on;
use crate::error::Result;
use crate::geom::{Point, Rect};
use crate::limits::Deadline;
use crate::model::{Cause, Ishikawa};
use crate::scene::{Anchor, Group, Item, PathBuilder, Role, Shape, Stroke};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::{Config, num};

/// How far a bone leans for each step up.
const LEAN: f64 = 0.45;
/// How much further to the left each level of causes hangs.
const STEP: f64 = 26.0;
const GAP: f64 = 30.0;

/// A cause on a bone: how deep it is and the row it belongs under.
struct Row<'a> {
    cause: &'a Cause,
    level: usize,
    parent: Option<usize>,
    text: TextBlock,
    /// Distance of its line from the end of the bone.
    at: f64,
}

struct Bone<'a> {
    cause: &'a Cause,
    label: TextBlock,
    rows: Vec<Row<'a>>,
    /// How far it reaches to the left of itself.
    reach: f64,
    /// How long it has to be, measured upright.
    high: f64,
}

/// How long the line of a cause is: its text ends before the bone, which
/// leans over it.
fn span(text: &TextBlock) -> f64 {
    text.width + 8.0 + (text.height + 1.0) * LEAN
}

pub(super) fn draw(
    d: &Ishikawa,
    cfg: &Config,
    config: &Map<String, Value>,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let settings = config.get("ishikawa").and_then(Value::as_object);
    let size = num(settings, "fontSize", theme.font_size, 4.0, 100.0);
    let wide = num(settings, "wrappingWidth", 160.0, 40.0, 1000.0);
    let small = TextStyle::new(size * 0.875, theme.text);

    let mut bones = Vec::with_capacity(d.causes.len());
    for (i, cause) in d.causes.iter().enumerate() {
        let fill = theme.series_colour(i);
        let ink = ink_on(fill, theme.node_text);
        let label = TextBlock::layout(
            &RichText::parse(&cause.label, false),
            &TextStyle::new(size, ink).bold(),
            Some(wide),
        );
        let mut rows: Vec<Row> = Vec::new();
        let mut at = 14.0;
        let mut reach = 0.0f64;
        let mut todo: Vec<(&Cause, usize, Option<usize>)> =
            cause.causes.iter().rev().map(|c| (c, 0, None)).collect();
        while let Some((c, level, parent)) = todo.pop() {
            deadline.check()?;
            let text = TextBlock::layout(&RichText::parse(&c.label, false), &small, Some(wide));
            // The text lies between its line and the end of the bone.
            at += text.height + 6.0;
            reach = reach.max(level as f64 * STEP + span(&text) + 4.0);
            for k in c.causes.iter().rev() {
                todo.push((k, level + 1, Some(rows.len())));
            }
            rows.push(Row {
                cause: c,
                level,
                parent,
                text,
                at,
            });
        }
        bones.push(Bone {
            cause,
            label,
            rows,
            reach,
            high: at + 22.0,
        });
    }

    // All bones of a side are equally long, so that their labels line up.
    let mut high = [60.0f64; 2];
    let mut label_h = [0.0f64; 2];
    for (i, b) in bones.iter().enumerate() {
        high[i % 2] = high[i % 2].max(b.high);
        label_h[i % 2] = label_h[i % 2].max(b.label.height + 12.0);
    }
    let spine = Stroke::new(theme.line, 3.0);
    let pen = Stroke::new(theme.line, 1.2);
    let mut out = Vec::new();
    let mut groups = Vec::new();
    // Where the bones of each side meet the spine, from left to right.
    let mut x = [0.0f64; 2];
    let mut half = [0.0f64; 2];
    let mut last = 0.0f64;
    for (i, b) in bones.iter().enumerate() {
        deadline.check()?;
        let s = i % 2;
        let sign = if s == 0 { -1.0 } else { 1.0 };
        let lean = high[s] * LEAN;
        let box_w = b.label.width + 20.0;
        let first = i < 2;
        let mut foot = if first {
            lean + box_w / 2.0
        } else {
            (x[s] + b.reach + GAP).max(x[s] + half[s] + box_w / 2.0 + GAP)
        };
        // The two bones of a pair meet the spine near one another.
        if s == 1 {
            foot = foot.max(x[0]);
        } else {
            foot = foot.max(x[1] + GAP);
        }
        x[s] = foot;
        half[s] = box_w / 2.0;
        last = last.max(foot);
        // A point on the bone, `up` away from its outer end.
        let on = |up: f64| {
            let off = high[s] - up;
            Point::new(foot - off * LEAN, sign * off)
        };
        let top = on(0.0);
        let mut items = vec![Item::Shape(Shape::line(
            top,
            on(high[s]),
            Stroke::new(theme.line, 2.0),
        ))];
        for r in &b.rows {
            let p = on(r.at);
            let from = p.x - r.level as f64 * STEP;
            let to = from - span(&r.text);
            items.push(Item::Shape(Shape::line(
                Point::new(to, p.y),
                Point::new(from, p.y),
                pen.clone(),
            )));
            if let Some(parent) = r.parent.map(|i| &b.rows[i]) {
                let q = on(parent.at);
                items.push(Item::Shape(Shape::line(
                    Point::new(q.x - r.level as f64 * STEP, q.y),
                    Point::new(from, p.y),
                    pen.clone(),
                )));
            }
            let ty = if s == 0 {
                p.y - r.text.height - 1.0
            } else {
                p.y + 1.0
            };
            let mut text = Vec::new();
            r.text
                .draw(&mut text, Point::new(to + 4.0, ty), Anchor::Start);
            items.push(Item::Group(Group {
                role: Role::Node,
                id: Some(r.cause.label.clone()),
                items: text,
                ..Group::default()
            }));
        }
        let place = Rect::new(
            top.x - box_w / 2.0,
            if s == 0 { top.y - label_h[0] } else { top.y },
            box_w,
            label_h[s],
        );
        let fill = theme.series_colour(i);
        let mut own = vec![Item::Shape(Shape::rect(
            place,
            4.0,
            Some(fill),
            Some(Stroke::new(theme.node_border, 1.0)),
        ))];
        b.label.draw_centered(&mut own, place.center());
        items.push(Item::Group(Group {
            role: Role::Node,
            id: Some(b.cause.label.clone()),
            items: own,
            ..Group::default()
        }));
        groups.push(Item::Group(Group {
            items,
            ..Group::default()
        }));
    }

    // The head: flat at the spine and round in front.
    let ink = ink_on(theme.main_bkg, theme.node_text);
    let text = TextBlock::layout(
        &RichText::parse(&d.problem, false),
        &TextStyle::new(size * 1.125, ink).bold(),
        Some(wide * 1.25),
    );
    let (w, h) = (text.width + 24.0, (text.height + 28.0).max(60.0));
    // A tall head keeps clear of the names of the last bones too.
    let neck = (0..2)
        .filter(|s| h / 2.0 + 8.0 > high[*s] && bones.len() > *s)
        .map(|s| x[s] - high[s] * LEAN + half[s] + GAP / 2.0)
        .fold(last + GAP, f64::max);
    let mut p = PathBuilder::new();
    p.move_to(neck, -h / 2.0);
    p.line_to(neck + w, -h / 2.0);
    p.cubic_to(
        neck + w + h * 0.45,
        -h * 0.35,
        neck + w + h * 0.45,
        h * 0.35,
        neck + w,
        h / 2.0,
    );
    p.line_to(neck, h / 2.0);
    p.close();
    // The spine starts left of everything that hangs on it.
    let left = bones
        .iter()
        .enumerate()
        .take(2)
        .map(|(i, b)| high[i % 2] * LEAN + b.label.width / 2.0 + 10.0 - b.reach)
        .fold(0.0f64, f64::min);
    out.push(Item::Shape(Shape::line(
        Point::new(left, 0.0),
        Point::new(neck, 0.0),
        spine,
    )));
    out.extend(groups);
    let mut items = vec![Item::Shape(Shape::new(
        p.build(),
        Some(theme.main_bkg),
        Some(Stroke::new(theme.node_border, 1.5)),
    ))];
    text.draw_centered(&mut items, Point::new(neck + w / 2.0 + h * 0.05, 0.0));
    out.push(Item::Group(Group {
        role: Role::Node,
        id: Some(d.problem.clone()),
        items,
        ..Group::default()
    }));
    Ok(out)
}
