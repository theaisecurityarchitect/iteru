//! Draws event models: frames from left to right in time, in lanes for
//! screens, for commands and read models, and for events.

use std::collections::HashMap;

use serde_json::{Map, Value};

use super::draw::{arrow_head, ink_on, shorten_end};
use crate::error::Result;
use crate::geom::{Color, Point, Rect};
use crate::layout::orthogonal::{Router, Way};
use crate::limits::Deadline;
use crate::model::{EventFrame, EventModel, FrameKind};
use crate::scene::{Anchor, Geom, Group, Item, Role, Shape, Stroke};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::{Config, num};

/// The band of lanes a frame belongs to: screens, then what is asked and
/// answered, then what has happened.
fn band(kind: FrameKind) -> usize {
    match kind {
        FrameKind::Ui | FrameKind::Processor => 0,
        FrameKind::Command | FrameKind::ReadModel => 1,
        FrameKind::Event => 2,
    }
}

const BANDS: [&str; 3] = ["UI / Automation", "Commands / Read models", "Events"];

/// Whether a frame can follow from another by itself.
fn follows(from: FrameKind, to: FrameKind) -> bool {
    use FrameKind::{Command, Event, Processor, ReadModel, Ui};
    matches!(
        (from, to),
        (Ui | Processor, Command)
            | (Command, Event)
            | (Event, ReadModel | Processor)
            | (ReadModel, Ui | Processor)
    )
}

/// The edges: those that are written, and for other frames the one from the
/// last frame that can be their cause.
fn relations(frames: &[EventFrame]) -> Vec<(usize, usize)> {
    let index: HashMap<&str, usize> = frames
        .iter()
        .enumerate()
        .map(|(i, f)| (f.id.as_str(), i))
        .collect();
    // The last frame of each kind since the last new start.
    let mut last: [Option<usize>; 5] = [None; 5];
    let kinds = [
        FrameKind::Ui,
        FrameKind::Processor,
        FrameKind::Command,
        FrameKind::ReadModel,
        FrameKind::Event,
    ];
    let mut out = Vec::new();
    for (i, f) in frames.iter().enumerate() {
        if f.reset {
            last = [None; 5];
        }
        if f.from.is_empty() {
            let cause = kinds
                .iter()
                .zip(last)
                .filter(|(k, _)| follows(**k, f.kind))
                .filter_map(|(_, at)| at)
                .max();
            out.extend(cause.map(|a| (a, i)));
        } else {
            out.extend(
                f.from
                    .iter()
                    .filter_map(|n| Some((*index.get(n.as_str())?, i))),
            );
        }
        if let Some(k) = kinds.iter().position(|k| *k == f.kind) {
            last[k] = Some(i);
        }
    }
    out
}

/// The colour of a kind of frame.
fn colour(kind: FrameKind, dark: bool) -> Color {
    Color::hex(match (kind, dark) {
        (FrameKind::Ui, false) => 0xffffff,
        (FrameKind::Processor, false) => 0xe4e4ea,
        (FrameKind::Command, false) => 0xbcd6fe,
        (FrameKind::ReadModel, false) => 0xd3f1a2,
        (FrameKind::Event, false) => 0xffc98a,
        (FrameKind::Ui, true) => 0x3a3d42,
        (FrameKind::Processor, true) => 0x50505c,
        (FrameKind::Command, true) => 0x2b4f86,
        (FrameKind::ReadModel, true) => 0x46661f,
        (FrameKind::Event, true) => 0x8a5314,
    })
}

struct Lane<'a> {
    band: usize,
    namespace: Option<&'a str>,
    /// From the top of the lane to its bottom.
    y: f64,
    h: f64,
    /// Where its last frame ends.
    right: f64,
}

pub(super) fn draw(
    d: &EventModel,
    cfg: &Config,
    config: &Map<String, Value>,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    const PAD: f64 = 10.0;
    const GAP: f64 = 26.0;
    const LANE_PAD: f64 = 22.0;
    let theme = &cfg.theme;
    if d.frames.is_empty() {
        return Ok(Vec::new());
    }
    let settings = config.get("eventmodeling").and_then(Value::as_object);
    let size = num(settings, "fontSize", theme.font_size, 4.0, 100.0);
    let room = num(settings, "wrappingWidth", 220.0, 40.0, 4000.0);

    // A lane for each band and namespace, in the order they come up.
    let mut lanes: Vec<Lane<'_>> = Vec::new();
    let mut found: HashMap<(usize, Option<&str>), usize> = HashMap::new();
    let mut of = Vec::with_capacity(d.frames.len());
    for f in &d.frames {
        let key = (band(f.kind), f.namespace.as_deref());
        of.push(*found.entry(key).or_insert_with(|| {
            lanes.push(Lane {
                band: key.0,
                namespace: key.1,
                y: 0.0,
                h: 0.0,
                right: 0.0,
            });
            lanes.len() - 1
        }));
    }
    let mut order: Vec<usize> = (0..lanes.len()).collect();
    order.sort_by_key(|&i| (lanes[i].band, i));

    // The texts and the size of each frame.
    let mut texts = Vec::with_capacity(d.frames.len());
    for f in &d.frames {
        deadline.check()?;
        let fill = colour(f.kind, theme.dark);
        let ink = ink_on(fill, theme.text);
        let name = TextBlock::layout(
            &RichText::parse(&f.name, false),
            &TextStyle::new(size, ink).bold(),
            Some(room),
        );
        let data = f.data.as_ref().filter(|t| !t.trim().is_empty()).map(|t| {
            TextBlock::layout(
                &RichText::plain(t),
                &TextStyle::new(size * 0.8, ink),
                Some(room * 1.3),
            )
        });
        let w = name.width.max(data.as_ref().map_or(0.0, |b| b.width)) + PAD * 2.0;
        let h = name.height + data.as_ref().map_or(0.0, |b| b.height + 8.0) + PAD * 2.0;
        texts.push((name, data, w.max(90.0), h.max(size * 3.2)));
    }
    for (&lane, t) in of.iter().zip(&texts) {
        lanes[lane].h = lanes[lane].h.max(t.3 + LANE_PAD * 2.0);
    }

    // The names of the lanes at the left.
    let mut heads = Vec::with_capacity(lanes.len());
    for l in &lanes {
        let name = l.namespace.unwrap_or(BANDS[l.band]);
        let mut items = vec![TextBlock::layout(
            &RichText::plain(name),
            &TextStyle::new(size, theme.text).bold(),
            Some(130.0),
        )];
        if l.namespace.is_some() {
            items.push(TextBlock::layout(
                &RichText::plain(BANDS[l.band]),
                &TextStyle::new(size * 0.8, theme.text),
                Some(130.0),
            ));
        }
        heads.push(items);
    }
    let head_w = heads.iter().flatten().map(|b| b.width).fold(0.0, f64::max) + 28.0;
    let mut y = 0.0;
    for &i in &order {
        let need: f64 = heads[i].iter().map(|b| b.height).sum();
        lanes[i].y = y;
        lanes[i].h = lanes[i].h.max(need + 16.0);
        lanes[i].right = head_w;
        y += lanes[i].h;
    }
    let high = y;

    // Each frame stands so far to the right that its middle is free of the
    // frame before it: a line from there comes straight down or up.
    let mut boxes: Vec<Rect> = Vec::with_capacity(d.frames.len());
    for (&lane, (_, _, w, h)) in of.iter().zip(&texts) {
        let l = &mut lanes[lane];
        let mut x = l.right + GAP;
        if let Some(p) = boxes.last() {
            x = x.max(p.right() + GAP - w / 2.0);
        }
        l.right = x + w;
        boxes.push(Rect::new(x, l.y + (l.h - h) / 2.0, *w, *h));
    }
    let wide = boxes.iter().map(Rect::right).fold(0.0, f64::max) + GAP;

    let mut out = Vec::new();
    for (k, &i) in order.iter().enumerate() {
        let l = &lanes[i];
        let place = Rect::new(0.0, l.y, wide, l.h);
        let ground = if k % 2 == 0 {
            theme.cluster_bkg.with_alpha(0.35)
        } else {
            theme.background
        };
        let mut items = vec![Item::Shape(Shape::rect(
            place,
            0.0,
            Some(ground),
            Some(Stroke::new(theme.cluster_border.with_alpha(0.6), 1.0)),
        ))];
        let need: f64 = heads[i].iter().map(|b| b.height).sum();
        let mut at = place.center().y - need / 2.0;
        for b in &heads[i] {
            b.draw(&mut items, Point::new(12.0, at), Anchor::Start);
            at += b.height;
        }
        let name = match l.namespace {
            Some(n) => format!("{n}: {}", BANDS[l.band]),
            None => BANDS[l.band].to_string(),
        };
        out.push(Item::Group(Group {
            role: Role::Cluster,
            id: Some(name),
            items,
            ..Group::default()
        }));
    }
    out.push(Item::Shape(Shape::new(
        Geom::Line {
            from: Point::new(head_w, 0.0),
            to: Point::new(head_w, high),
        },
        None,
        Some(Stroke::new(theme.cluster_border.with_alpha(0.6), 1.0)),
    )));

    let mut router = Router::new(boxes.clone());
    for (a, b) in relations(&d.frames) {
        deadline.check()?;
        let (p, q) = (&boxes[a], &boxes[b]);
        let (pc, qc) = (p.center(), q.center());
        let out_way = if pc.x < qc.x { Way::Right } else { Way::Left };
        let into = if (pc.y - qc.y).abs() < 1.0 || of[a] == of[b] {
            if pc.x < qc.x { Way::Left } else { Way::Right }
        } else if pc.y < qc.y {
            Way::Up
        } else {
            Way::Down
        };
        let mut pts = router.route(out_way.side_of(p), out_way, into.side_of(q), into);
        let tip = pts.last().copied().unwrap_or(qc);
        let dir = shorten_end(&mut pts, 8.0);
        out.push(Item::Group(Group {
            role: Role::Edge,
            id: Some(format!("{}-{}", d.frames[a].id, d.frames[b].id)),
            items: vec![
                Item::Shape(Shape::new(
                    Geom::Polyline { points: pts },
                    None,
                    Some(Stroke::new(theme.line, 1.5)),
                )),
                arrow_head(tip, dir, 9.0, 4.5, theme.line),
            ],
            ..Group::default()
        }));
    }
    for ((f, r), (name, data, _, _)) in d.frames.iter().zip(&boxes).zip(&texts) {
        let mut items = vec![Item::Shape(Shape::rect(
            *r,
            3.0,
            Some(colour(f.kind, theme.dark)),
            Some(Stroke::new(theme.node_border, 1.0)),
        ))];
        match data {
            None => name.draw_centered(&mut items, r.center()),
            Some(b) => {
                let mid = r.y + PAD + name.height / 2.0;
                name.draw_centered(&mut items, Point::new(r.center().x, mid));
                let line = r.y + PAD + name.height + 4.0;
                items.push(Item::Shape(Shape::new(
                    Geom::Line {
                        from: Point::new(r.x + PAD, line),
                        to: Point::new(r.right() - PAD, line),
                    },
                    None,
                    Some(Stroke::new(theme.node_border.with_alpha(0.5), 1.0)),
                )));
                b.draw(&mut items, Point::new(r.x + PAD, line + 4.0), Anchor::Start);
            }
        }
        out.push(Item::Group(Group {
            role: Role::Node,
            id: Some(f.id.clone()),
            items,
            ..Group::default()
        }));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_follow_from_what_can_cause_them() {
        let frame = |id: &str, kind, reset| EventFrame {
            id: id.into(),
            kind,
            name: id.into(),
            namespace: None,
            data: None,
            data_type: None,
            from: Vec::new(),
            reset,
        };
        let mut all = vec![
            frame("1", FrameKind::Ui, false),
            frame("2", FrameKind::Command, false),
            frame("3", FrameKind::Event, false),
            frame("4", FrameKind::Command, false),
            frame("5", FrameKind::Event, true),
            frame("6", FrameKind::Processor, false),
            frame("7", FrameKind::ReadModel, false),
        ];
        all[6].from = vec!["3".into(), "5".into()];
        // The command takes the screen, not the event before it, and the
        // event after the new start nothing.
        assert_eq!(
            relations(&all),
            [(0, 1), (1, 2), (0, 3), (4, 5), (2, 6), (4, 6)]
        );
    }
}
