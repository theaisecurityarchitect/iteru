//! Draws Cynefin diagrams: four fields around a middle, with entries in them
//! and arrows between them.

use serde_json::{Map, Value};

use super::draw::{arrow_head, contrast, free_place, shorten_end};
use crate::error::Result;
use crate::geom::{Color, Point, Rect};
use crate::limits::Deadline;
use crate::model::{Cynefin, CynefinDomain as Domain};
use crate::scene::{Geom, Group, Item, PathBuilder, Role, Shape, Stroke};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::{Config, flag, num, parse_px};

/// A line from `a` to `b` that swings from side to side.
fn wavy(a: Point, b: Point, swing: f64, seed: u64) -> Vec<Point> {
    let len = a.dist(b);
    let n = ((len / 45.0).ceil() as usize).clamp(2, 400);
    let dir = Point::new((b.x - a.x) / len.max(1e-9), (b.y - a.y) / len.max(1e-9));
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut pts = vec![a];
    for i in 1..n {
        // A plain shift register: the same seed gives the same line.
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let share = 0.5 + 0.5 * (state % 1000) as f64 / 1000.0;
        let side = if i % 2 == 0 { swing } else { -swing } * share;
        let p = a.lerp(b, i as f64 / n as f64);
        pts.push(Point::new(p.x - dir.y * side, p.y + dir.x * side));
    }
    pts.push(b);
    pts
}

/// A smooth line through points, drawn on from where the path is.
fn smooth(p: &mut PathBuilder, pts: &[Point]) {
    for i in 0..pts.len().saturating_sub(1) {
        let (a, b) = (pts[i], pts[i + 1]);
        let before = if i > 0 { pts[i - 1] } else { a };
        let after = pts.get(i + 2).copied().unwrap_or(b);
        p.cubic_to(
            a.x + (b.x - before.x) / 6.0,
            a.y + (b.y - before.y) / 6.0,
            b.x - (after.x - a.x) / 6.0,
            b.y - (after.y - a.y) / 6.0,
            b.x,
            b.y,
        );
    }
}

/// The room for one arrow between the entries and the middle.
const LANE: f64 = 34.0;

struct Field<'a> {
    domain: Domain,
    name: &'static str,
    /// What to do there, and what kind of practice it is.
    advice: [&'static str; 2],
    entries: &'a [String],
    key: &'static str,
    colour: u32,
    night: u32,
}

pub(super) fn draw(
    d: &Cynefin,
    cfg: &Config,
    config: &Map<String, Value>,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let settings = config.get("cynefin").and_then(Value::as_object);
    let vars = config
        .get("themeVariables")
        .and_then(|v| v.get("cynefin"))
        .and_then(Value::as_object);
    let colour = |key: &str, own: Color| {
        vars.and_then(|v| v.get(key))
            .and_then(Value::as_str)
            .and_then(Color::parse)
            .unwrap_or(own)
    };
    let length = |key: &str, own: f64, lo: f64, hi: f64| {
        vars.and_then(|v| v.get(key))
            .and_then(|v| v.as_f64().or_else(|| parse_px(v.as_str()?)))
            .unwrap_or(own)
            .clamp(lo, hi)
    };
    let dark = theme.background.is_dark();
    let w = num(settings, "width", 800.0, 200.0, 8000.0);
    let h = num(settings, "height", 600.0, 200.0, 8000.0);
    let pad = num(settings, "padding", 40.0, 0.0, 400.0);
    let swing = num(settings, "boundaryAmplitude", 8.0, 0.0, 60.0);
    let seed = num(settings, "seed", 0.0, 0.0, 1e15) as u64 + 7;
    let advice = flag(settings, "showDomainDescriptions", true);
    let head_size = length("domainFontSize", theme.font_size * 1.125, 4.0, 100.0);
    let size = length("itemFontSize", theme.font_size * 0.875, 4.0, 100.0);
    let head_ink = colour("labelColor", theme.title);
    let ink = colour("textColor", theme.text);

    let fields = [
        Field {
            domain: Domain::Complex,
            name: "Complex",
            advice: ["Probe → Sense → Respond", "Emergent practices"],
            entries: &d.complex,
            key: "complexBg",
            colour: 0xe3f0e0,
            night: 0x24382a,
        },
        Field {
            domain: Domain::Complicated,
            name: "Complicated",
            advice: ["Sense → Analyse → Respond", "Good practices"],
            entries: &d.complicated,
            key: "complicatedBg",
            colour: 0xe1ebf7,
            night: 0x22304a,
        },
        Field {
            domain: Domain::Chaotic,
            name: "Chaotic",
            advice: ["Act → Sense → Respond", "Novel practices"],
            entries: &d.chaotic,
            key: "chaoticBg",
            colour: 0xf8e2e0,
            night: 0x452626,
        },
        Field {
            domain: Domain::Clear,
            name: "Clear",
            advice: ["Sense → Categorise → Respond", "Best practices"],
            entries: &d.clear,
            key: "clearBg",
            colour: 0xfbf3d6,
            night: 0x42391e,
        },
    ];
    let text = |t: &str, size: f64, ink: Color, wide: f64| {
        TextBlock::layout(
            &RichText::parse(t, false),
            &TextStyle::new(size, ink),
            Some(wide),
        )
    };
    let half_w = w / 2.0;
    // The middle, as large as its entries need.
    let shown = d.confusion.len().min(3);
    let mut core: Vec<TextBlock> = Vec::new();
    let mut head = TextStyle::new(head_size, head_ink).bold();
    core.push(TextBlock::layout(
        &RichText::plain("Confusion"),
        &head,
        None,
    ));
    for t in &d.confusion[..shown] {
        core.push(text(t, size, ink, w * 0.22));
    }
    if d.confusion.len() > shown {
        let more = format!("+{} more", d.confusion.len() - shown);
        core.push(text(&more, size, ink, w * 0.22));
    }
    let core_w = core.iter().map(|b| b.width).fold(0.0, f64::max);
    let core_h: f64 = core.iter().map(|b| b.height + 2.0).sum();
    let rx = (core_w * 0.75 + 12.0).clamp(w * 0.11, w * 0.2);
    let ry = (core_h * 0.72 + 12.0).max(h * 0.09);

    // The entries of each field as small boxes, in rows that keep clear of
    // the middle.
    let wide = half_w - pad - 24.0;
    let mut boxes: Vec<Vec<(Rect, TextBlock)>> = Vec::new();
    let mut needs = h / 2.0;
    // The arrows between upper and between lower fields have lanes between
    // the entries and the middle.
    let lanes = [
        (Domain::Complex, Domain::Complicated),
        (Domain::Chaotic, Domain::Clear),
    ]
    .map(|(a, b)| {
        d.transitions
            .iter()
            .filter(|t| (t.from == a && t.to == b) || (t.from == b && t.to == a))
            .count() as f64
    });
    let mut ends = [0.0f64; 2];
    for f in &fields {
        let mut y = pad * 0.5 + head_size * 1.5 + 8.0;
        if advice {
            y += size * 3.2;
        }
        let mut list = Vec::new();
        let (mut x, mut row) = (0.0f64, 0.0f64);
        for t in f.entries {
            deadline.check()?;
            let b = text(t, size, ink, (wide * 0.8).max(60.0));
            let (bw, bh) = (b.width + 16.0, b.height + 10.0);
            if x > 0.0 && x + bw > wide {
                y += row + 8.0;
                x = 0.0;
                row = 0.0;
            }
            list.push((Rect::new(x, y, bw, bh), b));
            x += bw + 8.0;
            row = row.max(bh);
        }
        let side = &mut ends[boxes.len() / 2];
        *side = side.max(y + row);
        needs = needs.max(y + row + lanes[boxes.len() / 2] * LANE + ry + 34.0);
        boxes.push(list);
    }
    let half_h = needs;
    let mid = Point::new(half_w, half_h);
    let full = Rect::new(0.0, 0.0, w, half_h * 2.0);

    let mut out = Vec::new();
    let border = colour("boundaryColor", theme.line);
    let border_w = length("boundaryWidth", 2.0, 0.1, 40.0);
    // The lines from the middle outwards: up, right, down and left. The one
    // down is the cliff between clear and chaotic, and straight.
    let rim = [
        Point::new(mid.x, 0.0),
        Point::new(w, mid.y),
        Point::new(mid.x, full.h),
        Point::new(0.0, mid.y),
    ];
    let rays: Vec<Vec<Point>> = rim
        .iter()
        .enumerate()
        .map(|(i, p)| {
            if i == 2 {
                vec![mid, *p]
            } else {
                wavy(mid, *p, swing, seed + i as u64)
            }
        })
        .collect();
    let corners = [
        (0, 3, Point::new(0.0, 0.0)),
        (0, 1, Point::new(w, 0.0)),
        (2, 3, Point::new(0.0, full.h)),
        (2, 1, Point::new(w, full.h)),
    ];
    let mut grounds = Vec::new();
    for (f, (one, two, corner)) in fields.iter().zip(corners) {
        let mut p = PathBuilder::new();
        p.move_to(mid.x, mid.y);
        smooth(&mut p, &rays[one]);
        p.line_to(corner.x, corner.y);
        p.line_to(rim[two].x, rim[two].y);
        let back: Vec<Point> = rays[two].iter().rev().copied().collect();
        smooth(&mut p, &back);
        p.close();
        let ground = colour(f.key, Color::hex(if dark { f.night } else { f.colour }));
        grounds.push(ground);
        out.push(Item::Shape(Shape::new(p.build(), Some(ground), None)));
    }
    for (i, ray) in rays.iter().enumerate() {
        let mut p = PathBuilder::new();
        p.move_to(mid.x, mid.y);
        smooth(&mut p, ray);
        let stroke = if i == 2 {
            Stroke::new(
                colour("cliffColor", Color::hex(0xc0392b)),
                length("cliffWidth", 4.0, 0.1, 40.0),
            )
        } else {
            Stroke::new(border, border_w)
        };
        out.push(Item::Shape(Shape::new(p.build(), None, Some(stroke))));
    }
    out.push(Item::Shape(Shape::rect(
        full,
        0.0,
        None,
        Some(Stroke::new(border, 1.0)),
    )));

    // The arrows lie under the texts. Between neighbours they cross the line
    // between them far from the middle, corner to corner they pass beside it.
    let centre = |d: Domain| match d {
        Domain::Complex => Point::new(half_w * 0.5, half_h * 0.5),
        Domain::Complicated => Point::new(half_w * 1.5, half_h * 0.5),
        Domain::Chaotic => Point::new(half_w * 0.5, half_h * 1.5),
        Domain::Clear => Point::new(half_w * 1.5, half_h * 1.5),
        Domain::Confusion => mid,
    };
    let arrow = colour("arrowColor", theme.line);
    let arrow_w = length("arrowWidth", 2.0, 0.1, 40.0);
    let mut over = Vec::new();
    // The middle and the texts of the arrows drawn so far.
    let mut taken = vec![Rect::centered(mid, rx * 1.6, ry * 1.6)];
    for (i, t) in d.transitions.iter().enumerate() {
        let (a, b) = (centre(t.from), centre(t.to));
        // How many went between the same two fields before.
        let before = d.transitions[..i]
            .iter()
            .filter(|o| (o.from == t.from && o.to == t.to) || (o.from == t.to && o.to == t.from))
            .count() as f64;
        let label = t.label.as_ref().map(|l| text(l, size * 0.9, ink, 150.0));
        let mut around: Vec<Point> = Vec::new();
        let (p, q);
        if t.from == Domain::Confusion || t.to == Domain::Confusion {
            let other = if t.from == Domain::Confusion { b } else { a };
            let dir = Point::new(other.x - mid.x, other.y - mid.y);
            let k = 1.0 / ((dir.x / rx).powi(2) + (dir.y / ry).powi(2)).sqrt();
            let turn = before * 22.0;
            let near = Point::new(mid.x + dir.x * k, mid.y + dir.y * k - turn);
            let far = Point::new(
                near.x + dir.x.signum() * 50.0,
                near.y + dir.y.signum() * 40.0,
            );
            (p, q) = if t.from == Domain::Confusion {
                (near, far)
            } else {
                (far, near)
            };
        } else if (a.y - b.y).abs() < 1.0 {
            // Side by side: across the upright line, in its lane.
            let deep = ends[usize::from(a.y > mid.y)] + LANE * (before + 0.85);
            let y = if a.y < mid.y { deep } else { full.h - deep };
            let wide = label.as_ref().map_or(0.0, |b| b.width / 2.0 + 30.0);
            let s = (b.x - a.x).signum();
            p = Point::new(mid.x - s * wide.max(55.0), y);
            q = Point::new(mid.x + s * wide.max(55.0), y);
        } else if (a.x - b.x).abs() < 1.0 {
            let outer = if a.x < mid.x { -1.0 } else { 1.0 };
            let free = half_w - rx;
            let x = mid.x + outer * (rx + free * 0.4 + before * 60.0);
            let s = (b.y - a.y).signum();
            p = Point::new(x, mid.y - s * 40.0);
            q = Point::new(x, mid.y + s * 40.0);
        } else {
            // Corner to corner: around the middle, clockwise there and back.
            let start = (a.y - mid.y).atan2(a.x - mid.x).to_degrees();
            let start = (start / 90.0).floor() * 90.0 + 62.0;
            let far = 16.0 + before * 14.0;
            around = (0..=16)
                .map(|k| {
                    let t = (start + 142.0 * f64::from(k) / 16.0).to_radians();
                    Point::new(mid.x + (rx + far) * t.cos(), mid.y + (ry + far) * t.sin())
                })
                .collect();
            (p, q) = (around[0], around[16]);
        }
        // A light bend, to the same side seen from the start.
        let m = p.lerp(q, 0.5);
        let ctl = Point::new(m.x + (q.y - p.y) * 0.12, m.y - (q.x - p.x) * 0.12);
        let mut path = PathBuilder::new();
        path.move_to(p.x, p.y);
        let dir;
        let course: Vec<Point> = if around.is_empty() {
            let mut pts = [ctl, q];
            dir = shorten_end(&mut pts, 8.0);
            path.quad_to(ctl.x, ctl.y, pts[1].x, pts[1].y);
            let top = Point::new((m.x + ctl.x) / 2.0, (m.y + ctl.y) / 2.0);
            vec![p, top, q]
        } else {
            dir = shorten_end(&mut around, 8.0);
            smooth(&mut path, &around);
            // Beside the arc, away from the middle.
            let by = label.as_ref().map_or(0.0, |b| b.width / 2.0 - 6.0);
            (around.iter())
                .map(|p| Point::new(p.x + (p.x - mid.x).signum() * by, p.y))
                .collect()
        };
        out.push(Item::Group(Group {
            role: Role::Edge,
            from: Some(t.from.as_str().to_string()),
            to: Some(t.to.as_str().to_string()),
            items: vec![
                Item::Shape(Shape::new(
                    path.build(),
                    None,
                    Some(Stroke::new(arrow, arrow_w)),
                )),
                arrow_head(q, dir, 11.0, 5.5, arrow),
            ],
            ..Group::default()
        }));
        if let Some(b) = label {
            let at = free_place(&course, b.width + 8.0, b.height + 2.0, &taken);
            taken.push(Rect::centered(at, b.width + 8.0, b.height + 2.0));
            let mut items = vec![Item::Shape(Shape::rect(
                Rect::centered(at, b.width + 8.0, b.height + 2.0),
                3.0,
                Some(theme.background.with_alpha(0.88)),
                None,
            ))];
            b.draw_centered(&mut items, at);
            over.push(Item::Group(Group {
                role: Role::EdgeLabel,
                from: Some(t.from.as_str().to_string()),
                to: Some(t.to.as_str().to_string()),
                items,
                ..Group::default()
            }));
        }
    }

    for (k, (f, list)) in fields.iter().zip(boxes).enumerate() {
        let left = k % 2 == 0;
        let upper = k < 2;
        let ox = if left {
            pad * 0.5
        } else {
            half_w + 24.0 + pad * 0.5
        };
        let cx = if left { half_w / 2.0 } else { half_w * 1.5 };
        let mut items = Vec::new();
        if contrast(head_ink, grounds[k]) < 3.0 {
            head.color = super::draw::ink_on(grounds[k], head_ink);
        } else {
            head.color = head_ink;
        }
        let mut lines = vec![TextBlock::layout(&RichText::plain(f.name), &head, None)];
        if advice {
            let soft = ink.mix(grounds[k], 0.3);
            for t in f.advice {
                lines.push(text(t, size * 0.9, soft, half_w));
            }
        }
        // The heading stands at the outer edge, the entries between it and
        // the middle.
        let high: f64 = lines.iter().map(|b| b.height).sum();
        let mut y = if upper {
            pad * 0.5
        } else {
            full.h - pad * 0.5 - high
        };
        for b in lines {
            b.draw_centered(&mut items, Point::new(cx, y + b.height / 2.0));
            y += b.height;
        }
        let end = list.iter().map(|(r, _)| r.bottom()).fold(0.0, f64::max);
        let start = list.first().map_or(0.0, |(r, _)| r.y);
        let shift = if upper { 0.0 } else { full.h - end - start };
        out.push(Item::Group(Group {
            role: Role::Cluster,
            id: Some(f.domain.as_str().to_string()),
            items,
            ..Group::default()
        }));
        for (r, b) in list {
            let place = Rect::new(ox + r.x, r.y + shift, r.w, r.h);
            let mut items = vec![Item::Shape(Shape::rect(
                place,
                4.0,
                Some(theme.background.with_alpha(0.85)),
                Some(Stroke::new(border.with_alpha(0.5), 1.0)),
            ))];
            b.draw_centered(&mut items, place.center());
            out.push(Item::Group(Group {
                role: Role::Node,
                items,
                ..Group::default()
            }));
        }
    }
    let ground = colour(
        "confusionBg",
        if dark {
            Color::hex(0x3a3a3a)
        } else {
            Color::hex(0xf2f2f2)
        },
    );
    let mut items = vec![Item::Shape(Shape::new(
        Geom::Ellipse {
            center: mid,
            rx,
            ry,
        },
        Some(ground),
        Some(Stroke::new(border, border_w)),
    ))];
    let mut y = mid.y - core_h / 2.0;
    for b in core {
        b.draw_centered(&mut items, Point::new(mid.x, y + b.height / 2.0));
        y += b.height + 2.0;
    }
    out.push(Item::Group(Group {
        role: Role::Cluster,
        id: Some("confusion".into()),
        items,
        ..Group::default()
    }));
    out.extend(over);
    Ok(out)
}
