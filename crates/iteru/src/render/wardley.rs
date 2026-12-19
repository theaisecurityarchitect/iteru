//! Draws Wardley maps.

use std::collections::HashMap;

use serde_json::{Map, Value};

use super::draw::{arrow_head, polygon, rect_points, shorten_end};
use crate::error::Result;
use crate::geom::{Color, Point, Rect};
use crate::limits::Deadline;
use crate::model::{Flow, ForceType, Sourcing, Wardley, WardleyType};
use crate::scene::{Anchor, Geom, Group, Item, PathBuilder, Role, Shape, Stroke};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::{Config, num};

/// The radius of a component.
const R: f64 = 6.5;

fn circle(center: Point, r: f64, fill: Option<Color>, stroke: Option<Stroke>) -> Shape {
    let geom = Geom::Ellipse {
        center,
        rx: r,
        ry: r,
    };
    Shape::new(geom, fill, stroke)
}

/// Whether a piece of a line runs through a box.
fn crosses(a: Point, b: Point, r: &Rect) -> bool {
    let (mut from, mut to) = (0.0f64, 1.0f64);
    for (p, d, low, high) in [
        (a.x, b.x - a.x, r.x, r.right()),
        (a.y, b.y - a.y, r.y, r.bottom()),
    ] {
        if d.abs() < 1e-9 {
            if p < low || p > high {
                return false;
            }
            continue;
        }
        let (u, v) = ((low - p) / d, (high - p) / d);
        from = from.max(u.min(v));
        to = to.min(u.max(v));
    }
    from < to
}

fn overlap(a: &Rect, b: &Rect) -> f64 {
    let w = a.right().min(b.right()) - a.x.max(b.x);
    let h = a.bottom().min(b.bottom()) - a.y.max(b.y);
    if w > 0.0 && h > 0.0 { w * h } else { 0.0 }
}

/// What texts must not lie on.
struct Taken {
    boxes: Vec<Rect>,
    lines: Vec<(Point, Point)>,
    all: Rect,
}

impl Taken {
    /// Picks the place that lies on the least. The first ones are preferred.
    fn best(&mut self, places: Vec<Rect>) -> Rect {
        let mut best: Option<(f64, Rect)> = None;
        for (i, r) in places.into_iter().enumerate() {
            let mut cost = i as f64 * 3.0;
            let room = r.grow(1.5);
            for b in &self.boxes {
                let o = overlap(&room, b);
                if o > 0.0 {
                    cost += 400.0 + o * 4.0;
                }
            }
            cost += self
                .lines
                .iter()
                .filter(|(a, b)| crosses(*a, *b, &room))
                .count() as f64
                * 40.0;
            // Outside of the map is worse than on something.
            let inside = overlap(&r, &self.all);
            cost += (r.w * r.h - inside).max(0.0) * 8.0;
            if best.as_ref().is_none_or(|(c, _)| cost < *c) {
                best = Some((cost, r));
            }
            if cost <= i as f64 * 3.0 {
                break;
            }
        }
        let r = best.map_or_else(Rect::default, |(_, r)| r);
        self.boxes.push(r);
        r
    }
}

/// Places for a text around a point, the best first.
fn around(p: Point, w: f64, h: f64, gap: f64) -> Vec<Rect> {
    let mut out = Vec::with_capacity(16);
    for far in [gap, gap * 1.9] {
        let up = p.y - far - h + 3.0;
        let down = p.y + far - 3.0;
        for (x, y) in [
            (p.x + far, up),
            (p.x + far, p.y - h / 2.0),
            (p.x - far - w, up),
            (p.x - w / 2.0, p.y - far - h),
            (p.x + far, down),
            (p.x - far - w, p.y - h / 2.0),
            (p.x - w / 2.0, p.y + far),
            (p.x - far - w, down),
        ] {
            out.push(Rect::new(x, y, w, h));
        }
    }
    out
}

/// The names of the stages and where each ends.
fn stages(d: &Wardley) -> Vec<(String, Option<String>, f64)> {
    if d.stages.is_empty() {
        return ["Genesis", "Custom built", "Product", "Commodity"]
            .iter()
            .zip(1..)
            .map(|(n, i)| ((*n).to_string(), None, f64::from(i) / 4.0))
            .collect();
    }
    let n = d.stages.len();
    let mut out = Vec::with_capacity(n);
    let mut before = 0.0;
    for (i, s) in d.stages.iter().enumerate() {
        // Those without an end share what is left up to the next end.
        let until = s.until.unwrap_or_else(|| {
            let next = d.stages[i..].iter().position(|s| s.until.is_some());
            let (steps, limit) = match next {
                Some(k) => (k + 1, d.stages[i + k].until.unwrap_or(1.0)),
                None => (n - i, 1.0),
            };
            before + (limit - before) / steps as f64
        });
        out.push((s.name.clone(), s.note.clone(), until));
        before = until;
    }
    out
}

struct Dot {
    at: Point,
    /// How far lines end from it.
    air: f64,
}

#[allow(clippy::too_many_lines)]
pub(super) fn draw(
    d: &Wardley,
    cfg: &Config,
    config: &Map<String, Value>,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let settings = config.get("wardley").and_then(Value::as_object);
    let wide = d
        .width
        .unwrap_or_else(|| num(settings, "width", 1100.0, 100.0, 10_000.0));
    let high = d
        .height
        .unwrap_or_else(|| num(settings, "height", 600.0, 100.0, 10_000.0));
    let size = num(settings, "fontSize", theme.font_size * 0.85, 4.0, 100.0);
    let all = Rect::new(0.0, 0.0, wide, high);
    let spot =
        |visibility: f64, evolution: f64| Point::new(evolution * wide, (1.0 - visibility) * high);
    let ink = theme.text;
    let red = Color::hex(if theme.dark { 0xff8a80 } else { 0xc62828 });
    let blue = Color::hex(if theme.dark { 0x82b1ff } else { 0x1e66d0 });
    let words = |t: &str, style: &TextStyle, max: f64| {
        TextBlock::layout(&RichText::parse(t, false), style, Some(max))
    };
    let plain = TextStyle::new(size, ink);

    let mut out = Vec::new();
    // The map with its strips and axes.
    out.push(Item::Shape(Shape::rect(
        all,
        0.0,
        Some(theme.background),
        None,
    )));
    let axis = Stroke::new(theme.line, 1.5);
    let line = |from, to, stroke: &Stroke| {
        Item::Shape(Shape::new(
            Geom::Line { from, to },
            None,
            Some(stroke.clone()),
        ))
    };
    let faint = Stroke::new(theme.line.with_alpha(0.35), 1.0).dashed(&[5.0, 5.0]);
    let mut before = 0.0;
    let names = stages(d);
    let last = names.len().saturating_sub(1);
    for (i, (name, note, until)) in names.iter().enumerate() {
        let (a, b) = (before * wide, until * wide);
        if i != last {
            out.push(line(Point::new(b, 0.0), Point::new(b, high), &faint));
        }
        let room = (b - a - 8.0).max(30.0);
        let mut y = high + 8.0;
        for (text, scale) in std::iter::once((name, 1.0)).chain(note.iter().map(|n| (n, 0.85))) {
            let t = words(text, &TextStyle::new(size * scale, ink), room);
            t.draw(&mut out, Point::new(a + 4.0, y), Anchor::Start);
            y += t.height;
        }
        before = *until;
    }
    let (corner, end, top) = (
        Point::new(0.0, high),
        Point::new(wide, high),
        Point::new(0.0, 0.0),
    );
    out.push(line(corner, Point::new(wide - 6.0, high), &axis));
    out.push(arrow_head(end, Point::new(1.0, 0.0), 9.0, 4.5, theme.line));
    out.push(line(corner, Point::new(0.0, 6.0), &axis));
    out.push(arrow_head(top, Point::new(0.0, -1.0), 9.0, 4.5, theme.line));
    let bold = TextStyle::new(size, ink).bold();
    let evolution = words("Evolution", &bold, 400.0);
    let under = out
        .iter()
        .filter_map(|i| match i {
            Item::Text(t) => Some(t.bounds().bottom()),
            _ => None,
        })
        .fold(high, f64::max);
    evolution.draw(
        &mut out,
        Point::new(wide / 2.0, under + 6.0),
        Anchor::Middle,
    );
    for (text, style, y, anchor) in [
        ("Visible", &plain, 4.0, Anchor::End),
        ("Value chain", &bold, high / 2.0, Anchor::Middle),
        ("Invisible", &plain, high - 4.0, Anchor::Start),
    ] {
        let b = words(text, style, 400.0);
        let mut items = Vec::new();
        b.draw(&mut items, Point::new(0.0, 0.0), anchor);
        for i in items {
            if let Item::Text(mut t) = i {
                (t.x, t.y, t.rotate) = (-8.0, y, -90.0);
                out.push(Item::Text(t));
            }
        }
    }

    // Where everything stands.
    let mut dots: HashMap<&str, Dot> = HashMap::new();
    let mut taken = Taken {
        boxes: Vec::new(),
        lines: Vec::new(),
        all,
    };
    const PIPE: f64 = 24.0;
    for c in &d.components {
        let at = spot(c.visibility, c.evolution);
        let air = match c.kind {
            WardleyType::Anchor => {
                let t = words(&c.name, &bold, 160.0);
                let r = Rect::centered(at, t.width, t.height);
                taken.boxes.push(r);
                t.height / 2.0 + 2.0
            }
            WardleyType::Component => {
                let r = if c.sourcing.is_some() { R * 2.2 } else { R };
                taken.boxes.push(Rect::centered(at, r * 2.0, r * 2.0));
                r + 1.0
            }
        };
        dots.insert(&c.name, Dot { at, air });
        for p in &c.pipeline {
            let at = Point::new(p.evolution * wide, at.y + R + 3.0 + PIPE / 2.0);
            taken
                .boxes
                .push(Rect::centered(at, R * 2.0 + 4.0, R * 2.0 + 4.0));
            dots.insert(&p.name, Dot { at, air: R });
        }
    }

    // Links below everything else.
    let mut over = Vec::new();
    let mut labels = Vec::new();
    for l in &d.links {
        deadline.check()?;
        let (Some(a), Some(b)) = (dots.get(l.from.as_str()), dots.get(l.to.as_str())) else {
            continue;
        };
        let far = a.at.dist(b.at);
        if far <= a.air + b.air {
            continue;
        }
        let p = a.at.lerp(b.at, a.air / far);
        let q = a.at.lerp(b.at, 1.0 - b.air / far);
        taken.lines.push((p, q));
        let mut items = Vec::new();
        let flows = l.flow != Flow::None;
        let tone = if flows { blue } else { theme.line };
        let mut pts = [p, q];
        let mut heads = Vec::new();
        if matches!(l.flow, Flow::Forward | Flow::Both) {
            let dir = shorten_end(&mut pts, 8.0);
            heads.push(arrow_head(q, dir, 10.0, 5.0, tone));
        }
        if matches!(l.flow, Flow::Back | Flow::Both) {
            pts.reverse();
            let dir = shorten_end(&mut pts, 8.0);
            heads.push(arrow_head(p, dir, 10.0, 5.0, tone));
        }
        let mut pen = Stroke::new(tone, if flows { 2.5 } else { 1.2 });
        if l.dashed {
            pen = pen.dashed(&[4.0, 4.0]);
        }
        items.push(line(pts[0], pts[1], &pen));
        items.extend(heads);
        out.push(Item::Group(Group {
            role: Role::Edge,
            id: Some(format!("{}-{}", l.from, l.to)),
            items,
            ..Group::default()
        }));
        if let Some(t) = l.label.as_ref().filter(|t| !t.is_empty()) {
            let t = words(t, &TextStyle::new(size * 0.9, tone), 160.0);
            labels.push((p, q, t));
        }
    }

    // The pipelines, the arrows of evolution and the components.
    for c in &d.components {
        deadline.check()?;
        let at = spot(c.visibility, c.evolution);
        let mut items = Vec::new();
        let mut parts = Vec::new();
        let air = dots.get(c.name.as_str()).map_or(R, |d| d.air);
        if !c.pipeline.is_empty() {
            let xs = || c.pipeline.iter().map(|p| p.evolution * wide);
            let (x0, x1) = (
                xs().fold(at.x, f64::min) - R - 10.0,
                xs().fold(at.x, f64::max) + R + 10.0,
            );
            let frame = Rect::new(x0, at.y + R + 3.0, x1 - x0, PIPE);
            items.push(Item::Shape(Shape::rect(
                frame,
                3.0,
                Some(theme.main_bkg.with_alpha(0.5)),
                Some(Stroke::new(theme.line, 1.2)),
            )));
            taken.lines.extend([
                (Point::new(x0, frame.y), Point::new(x1, frame.y)),
                (
                    Point::new(x0, frame.bottom()),
                    Point::new(x1, frame.bottom()),
                ),
            ]);
            for p in &c.pipeline {
                let at = Point::new(p.evolution * wide, frame.center().y);
                parts.push(Item::Group(Group {
                    role: Role::Node,
                    id: Some(p.name.clone()),
                    items: vec![Item::Shape(circle(
                        at,
                        R - 1.0,
                        Some(theme.background),
                        Some(Stroke::new(theme.line, 1.5)),
                    ))],
                    ..Group::default()
                }));
            }
        }
        let moves = c
            .evolve_to
            .map(|v| (spot(c.visibility, v), red, true))
            .into_iter()
            .chain(
                c.trend
                    .as_ref()
                    .map(|t| (spot(t.visibility, t.evolution), ink, false)),
            );
        for (to, tone, ring) in moves {
            let far = at.dist(to);
            if far < R * 3.0 {
                continue;
            }
            let p = at.lerp(to, air.min(far / 2.0) / far);
            let q = at.lerp(to, 1.0 - if ring { R + 1.0 } else { 0.0 } / far);
            let mut pts = [p, q];
            let dir = shorten_end(&mut pts, 8.0);
            items.push(line(
                pts[0],
                pts[1],
                &Stroke::new(tone, 1.5).dashed(&[5.0, 4.0]),
            ));
            items.push(arrow_head(q, dir, 9.0, 4.5, tone));
            taken.lines.push((p, q));
            if ring {
                items.push(Item::Shape(circle(
                    to,
                    R,
                    Some(theme.background),
                    Some(Stroke::new(tone, 1.5)),
                )));
                taken.boxes.push(Rect::centered(to, R * 2.0, R * 2.0));
            }
        }
        if c.kind == WardleyType::Component {
            if let Some(s) = c.sourcing {
                let r = R * 2.2;
                let (tone, geom) = match s {
                    Sourcing::Build => (
                        0x8bc34a,
                        polygon(vec![
                            Point::new(at.x, at.y - r * 1.15),
                            Point::new(at.x + r * 1.1, at.y + r * 0.75),
                            Point::new(at.x - r * 1.1, at.y + r * 0.75),
                        ]),
                    ),
                    Sourcing::Buy => (
                        0x64b5f6,
                        polygon(vec![
                            Point::new(at.x, at.y - r * 1.1),
                            Point::new(at.x + r * 1.1, at.y),
                            Point::new(at.x, at.y + r * 1.1),
                            Point::new(at.x - r * 1.1, at.y),
                        ]),
                    ),
                    Sourcing::Outsource => (
                        0xffb74d,
                        polygon(rect_points(&Rect::centered(at, r * 1.8, r * 1.8))),
                    ),
                    Sourcing::Market => (
                        0xba9be0,
                        Geom::Ellipse {
                            center: at,
                            rx: r,
                            ry: r,
                        },
                    ),
                };
                items.push(Item::Shape(Shape::new(
                    geom,
                    Some(Color::hex(tone).with_alpha(0.75)),
                    Some(Stroke::new(theme.line, 1.0)),
                )));
            }
            let ground = Some(theme.background);
            let edge = Some(Stroke::new(theme.line, 1.5));
            items.push(Item::Shape(if c.pipeline.is_empty() {
                circle(at, R, ground, edge)
            } else {
                Shape::rect(Rect::centered(at, R * 2.0, R * 2.0), 0.0, ground, edge)
            }));
            if c.inertia {
                // A wall in front of the way to the right.
                let x = at.x + R * 4.0;
                let wall = Rect::centered(Point::new(x, at.y), 5.0, R * 4.4);
                items.push(Item::Shape(Shape::rect(wall, 0.0, Some(ink), None)));
                taken.boxes.push(wall);
            }
        }
        over.push(Item::Group(Group {
            role: Role::Node,
            id: Some(c.name.clone()),
            items,
            ..Group::default()
        }));
        over.extend(parts);
    }

    // Numbers, forces and the list: they stand where they are put.
    let white = Color::hex(0xffffff);
    let badge = Color::hex(0xb3261e);
    for a in &d.annotations {
        for p in &a.at {
            let at = spot(p.visibility, p.evolution);
            let n = words(
                &a.number.to_string(),
                &TextStyle::new(size * 0.85, white).bold(),
                200.0,
            );
            let r = (n.width / 2.0 + 4.0).max(9.5);
            let mut items = vec![Item::Shape(circle(at, r, Some(badge), None))];
            n.draw_centered(&mut items, at);
            taken.boxes.push(Rect::centered(at, r * 2.0, r * 2.0));
            over.push(Item::Group(Group {
                role: Role::EdgeLabel,
                items,
                ..Group::default()
            }));
        }
    }
    if d.annotations.iter().any(|a| !a.text.is_empty()) {
        let mut list: Vec<_> = d
            .annotations
            .iter()
            .filter(|a| !a.text.is_empty())
            .collect();
        list.sort_by_key(|a| a.number);
        let rows: Vec<TextBlock> = list
            .iter()
            .map(|a| {
                let text = format!("{}. {}", a.number, a.text);
                TextBlock::layout(&RichText::parse(&text, false), &plain, Some(260.0))
            })
            .collect();
        let w = rows.iter().map(|r| r.width).fold(0.0, f64::max) + 16.0;
        let h = rows.iter().map(|r| r.height).sum::<f64>() + 12.0;
        let fit = |x: f64, y: f64| {
            Rect::new(
                x.min(wide - w - 4.0).max(4.0),
                y.min(high - h - 4.0).max(4.0),
                w,
                h,
            )
        };
        let place = match &d.annotations_at {
            Some(p) => {
                let at = spot(p.visibility, p.evolution);
                let r = fit(at.x, at.y);
                taken.boxes.push(r);
                r
            }
            None => taken.best(
                [0.0, 0.5, 1.0]
                    .iter()
                    .flat_map(|x| [1.0, 0.0].map(|y| fit(x * wide, y * high)))
                    .collect(),
            ),
        };
        let mut items = vec![Item::Shape(Shape::rect(
            place,
            3.0,
            Some(theme.background.with_alpha(0.9)),
            Some(Stroke::new(theme.line.with_alpha(0.6), 1.0)),
        ))];
        let mut y = place.y + 6.0;
        for r in rows {
            r.draw(&mut items, Point::new(place.x + 8.0, y), Anchor::Start);
            y += r.height;
        }
        over.push(Item::Group(Group {
            role: Role::Note,
            items,
            ..Group::default()
        }));
    }
    for f in &d.forces {
        deadline.check()?;
        let at = spot(f.visibility, f.evolution);
        // A thick arrow: to the right it drives, to the left it holds back.
        let s = if f.kind == ForceType::Accelerator {
            1.0
        } else {
            -1.0
        };
        let shape = [
            (-26.0, -7.0),
            (6.0, -7.0),
            (6.0, -14.0),
            (26.0, 0.0),
            (6.0, 14.0),
            (6.0, 7.0),
            (-26.0, 7.0),
        ]
        .map(|(x, y)| Point::new(at.x + s * x, at.y + y));
        let tone = if f.kind == ForceType::Accelerator {
            Color::hex(0x66bb6a)
        } else {
            Color::hex(0xef8a80)
        };
        let mut items = vec![Item::Shape(Shape::new(
            polygon(shape.to_vec()),
            Some(tone),
            Some(Stroke::new(theme.line, 1.0)),
        ))];
        taken.boxes.push(Rect::centered(at, 52.0, 28.0));
        let t = words(&f.text, &bold, 180.0);
        let (w, h) = (t.width, t.height);
        let place = taken.best(vec![
            Rect::new(at.x - w / 2.0, at.y + 17.0, w, h),
            Rect::new(at.x - w / 2.0, at.y - 17.0 - h, w, h),
            Rect::new(at.x + 30.0, at.y - h / 2.0, w, h),
            Rect::new(at.x - 30.0 - w, at.y - h / 2.0, w, h),
        ]);
        t.draw_centered(&mut items, place.center());
        over.push(Item::Group(Group {
            role: Role::Node,
            items,
            ..Group::default()
        }));
    }

    // The names. Those with a place of their own come first, so that the
    // others go around them.
    let mut named: Vec<Item> = Vec::new();
    let mut show = |t: &TextBlock, r: Rect, clear: bool| {
        let mut items = Vec::new();
        // The lines between the stages stop at a name.
        if clear
            && names
                .iter()
                .any(|(_, _, x)| r.x < x * wide && x * wide < r.right())
        {
            let ground = Some(theme.background.with_alpha(0.85));
            items.push(Item::Shape(Shape::rect(r, 2.0, ground, None)));
        }
        t.draw_centered(&mut items, r.center());
        named.push(Item::Group(Group {
            items,
            ..Group::default()
        }));
    };
    for c in &d.components {
        let at = spot(c.visibility, c.evolution);
        if c.kind == WardleyType::Anchor {
            let t = words(&c.name, &bold, 160.0);
            show(&t, Rect::centered(at, t.width, t.height), true);
        } else if let Some([x, y]) = c.label_offset {
            let t = words(&c.name, &plain, 160.0);
            let r = Rect::new(at.x + x, at.y + y - t.height / 2.0, t.width, t.height);
            taken.boxes.push(r);
            show(&t, r, false);
        }
    }
    for c in &d.components {
        deadline.check()?;
        let at = spot(c.visibility, c.evolution);
        if c.kind == WardleyType::Component && c.label_offset.is_none() {
            let t = words(&c.name, &plain, 160.0);
            let gap = if c.sourcing.is_some() {
                R * 2.6 + 2.0
            } else {
                R + 5.0
            };
            let r = taken.best(around(at, t.width, t.height, gap));
            show(&t, r, true);
        }
        for p in &c.pipeline {
            let t = words(&p.name, &TextStyle::new(size * 0.85, ink), 110.0);
            let x = p.evolution * wide;
            let y = at.y + R + 3.0 + PIPE + 3.0;
            let r = taken.best(
                [0.0, 1.0, 2.0]
                    .iter()
                    .flat_map(|k| {
                        let y = y + k * (t.height + 3.0);
                        [0.0, 0.35, -0.35]
                            .map(|s| Rect::new(x - t.width * (0.5 - s), y, t.width, t.height))
                    })
                    .collect(),
            );
            if r.y > y + 1.0 {
                // Out of the first row, a thin line says whose name it is.
                let mut path = PathBuilder::new();
                path.move_to(x, y - PIPE / 2.0 - 3.0 + 5.5);
                path.line_to(x, r.y);
                let thin = Stroke::new(theme.line.with_alpha(0.5), 0.8);
                over.push(Item::Shape(Shape::new(path.build(), None, Some(thin))));
            }
            show(&t, r, true);
        }
    }
    for n in &d.notes {
        deadline.check()?;
        let at = spot(n.visibility, n.evolution);
        let t = words(
            &n.text,
            &TextStyle::new(size, theme.note_text).italic(),
            200.0,
        );
        let (w, h) = (t.width + 12.0, t.height + 8.0);
        let keep = |x: f64, y: f64| {
            Rect::new(
                x.min(wide - w - 2.0).max(2.0),
                y.min(high - h - 2.0).max(2.0),
                w,
                h,
            )
        };
        let mut places = vec![keep(at.x, at.y - h / 2.0)];
        for step in [0.6, 1.2, 1.8] {
            for (dx, dy) in [
                (0.0, 1.0),
                (0.0, -1.0),
                (-1.0, 0.0),
                (-1.0, 1.0),
                (-1.0, -1.0),
            ] {
                places.push(keep(
                    at.x + dx * w * step / 1.8,
                    at.y - h / 2.0 + dy * h * step,
                ));
            }
        }
        let r = taken.best(places);
        let mut items = vec![Item::Shape(Shape::rect(
            r,
            3.0,
            Some(theme.note_bkg),
            Some(Stroke::new(theme.note_border, 1.0)),
        ))];
        t.draw_centered(&mut items, r.center());
        over.push(Item::Group(Group {
            role: Role::Note,
            items,
            ..Group::default()
        }));
    }
    for (p, q, t) in labels {
        deadline.check()?;
        let places = [0.5, 0.4, 0.6, 0.3, 0.7, 0.2, 0.8]
            .iter()
            .map(|k| Rect::centered(p.lerp(q, *k), t.width + 6.0, t.height))
            .collect();
        let r = taken.best(places);
        let mut items = vec![Item::Shape(Shape::rect(
            r,
            2.0,
            Some(theme.background.with_alpha(0.9)),
            None,
        ))];
        t.draw_centered(&mut items, r.center());
        over.push(Item::Group(Group {
            role: Role::EdgeLabel,
            items,
            ..Group::default()
        }));
    }
    out.extend(over);
    out.extend(named);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::WardleyStage;

    #[test]
    fn stages_without_an_end_share_the_room() {
        let stage = |until| WardleyStage {
            name: "s".into(),
            note: None,
            until,
        };
        let ends = |list: Vec<Option<f64>>| -> Vec<f64> {
            let d = Wardley {
                stages: list.into_iter().map(stage).collect(),
                ..Wardley::default()
            };
            stages(&d).iter().map(|s| (s.2 * 100.0).round()).collect()
        };
        assert_eq!(ends(vec![]), [25.0, 50.0, 75.0, 100.0]);
        assert_eq!(ends(vec![None, None]), [50.0, 100.0]);
        assert_eq!(
            ends(vec![Some(0.2), None, Some(0.6), None, None]),
            [20.0, 40.0, 60.0, 80.0, 100.0]
        );
    }

    #[test]
    fn lines_through_boxes_are_seen() {
        let r = Rect::new(10.0, 10.0, 10.0, 10.0);
        let p = Point::new;
        assert!(crosses(p(0.0, 0.0), p(30.0, 30.0), &r));
        assert!(crosses(p(15.0, 0.0), p(15.0, 30.0), &r));
        assert!(!crosses(p(0.0, 0.0), p(5.0, 5.0), &r));
        assert!(!crosses(p(0.0, 25.0), p(30.0, 25.0), &r));
    }
}
