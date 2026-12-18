//! Draws timelines.

use serde_json::{Map, Value};

use super::draw::{arrow_head, fill_for_text, ink_on, text_box};
use crate::error::Result;
use crate::geom::{Color, Point, Rect};
use crate::limits::Deadline;
use crate::model::{Direction, Timeline};
use crate::scene::{Group, Item, Role, Shape, Stroke};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::{Config, flag};

/// The least width of a box.
const BOX_W: f64 = 150.0;
/// The room between a text and the edge of its box.
const PAD: f64 = 10.0;
/// The room between two times.
const GAP: f64 = 40.0;
/// The room between two events of one time.
const EVENT_GAP: f64 = 10.0;
/// The room between the row of times, the line of time and the events.
const LINE_ROOM: f64 = 22.0;

/// One time with its texts laid out, or the empty place of a section
/// without times.
struct Slot {
    section: usize,
    label: Option<(String, TextBlock)>,
    events: Vec<(String, TextBlock)>,
    /// The colour of the lines, and the fill under the label.
    colour: Color,
    fill: Color,
    /// Where it starts along the line of time, and how much room it takes.
    at: f64,
    room: f64,
}

fn group(role: Role, id: &str, items: Vec<Item>) -> Item {
    Item::Group(Group {
        role,
        id: Some(id.to_string()),
        items,
        ..Group::default()
    })
}

pub(super) fn draw(
    t: &Timeline,
    cfg: &Config,
    config: &Map<String, Value>,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let settings = config.get("timeline").and_then(Value::as_object);
    let vars = config.get("themeVariables").and_then(Value::as_object);
    let one_colour = flag(settings, "disableMulticolor", false);
    let down = t.direction == Some(Direction::Tb);
    let size = theme.font_size * 0.875;
    let has_text = |s: &Option<String>| s.as_deref().is_some_and(|l| !l.trim().is_empty());
    let named = t.sections.iter().any(|s| has_text(&s.label));
    let colour_at = |i: usize| {
        let i = if one_colour { 0 } else { i };
        vars.and_then(|m| m.get(&format!("cScale{}", i % 12)))
            .and_then(Value::as_str)
            .and_then(Color::parse)
            .unwrap_or_else(|| theme.series_colour(i))
    };
    // The fill of a box with a heading and the colour of its text: a colour
    // that was asked for stays as it is, one of ours is made to carry text.
    let solid = |i: usize| {
        let colour = colour_at(i);
        let own = if one_colour { 0 } else { i } % 12;
        if vars.is_some_and(|m| m.contains_key(&format!("cScale{own}"))) {
            let label = vars
                .and_then(|m| m.get(&format!("cScaleLabel{own}")))
                .and_then(Value::as_str)
                .and_then(Color::parse);
            (
                colour,
                label.unwrap_or_else(|| ink_on(colour, theme.node_text)),
            )
        } else {
            fill_for_text(colour, theme.dark)
        }
    };
    let lay = |text: &str, style: &TextStyle| {
        TextBlock::layout(
            &RichText::parse(text, false),
            style,
            Some(BOX_W - 2.0 * PAD),
        )
    };

    // Every time gets a slot; a section without times gets an empty one,
    // so that its heading has a place.
    let mut slots: Vec<Slot> = Vec::new();
    let mut periods = 0usize;
    for (si, section) in t.sections.iter().enumerate() {
        deadline.check()?;
        if section.periods.is_empty() && has_text(&section.label) {
            slots.push(Slot {
                section: si,
                label: None,
                events: Vec::new(),
                colour: colour_at(si),
                fill: colour_at(si),
                at: 0.0,
                room: 0.0,
            });
        }
        for period in &section.periods {
            let index = if named { si } else { periods };
            let colour = colour_at(index);
            let (fill, ink) = solid(index);
            periods += 1;
            slots.push(Slot {
                section: si,
                label: Some((
                    period.label.clone(),
                    lay(&period.label, &TextStyle::new(size, ink)),
                )),
                events: period
                    .events
                    .iter()
                    .map(|e| (e.clone(), lay(e, &TextStyle::new(size, theme.text))))
                    .collect(),
                colour,
                fill,
                at: 0.0,
                room: 0.0,
            });
        }
    }
    // The headings of the sections.
    let headings: Vec<Option<TextBlock>> = t
        .sections
        .iter()
        .enumerate()
        .map(|(si, s)| {
            s.label
                .as_deref()
                .filter(|l| !l.trim().is_empty())
                .map(|l| lay(l, &TextStyle::new(size, solid(si).1).bold()))
        })
        .collect();
    let widest = |blocks: &mut dyn Iterator<Item = &TextBlock>| {
        blocks.fold(BOX_W, |w, b| w.max(b.width + 2.0 * PAD))
    };
    let tallest = |blocks: &mut dyn Iterator<Item = &TextBlock>| {
        blocks.fold(20.0, |h: f64, b| h.max(b.height)) + 2.0 * PAD
    };
    let line = Stroke::new(theme.line, 2.0);
    let soft = |c: Color| c.mix(theme.background, 0.8);
    let dashes = |c: Color| Stroke::new(c, 1.5).dashed(&[4.0, 4.0]);

    let mut back = Vec::new();
    let mut out = Vec::new();
    if down {
        // Times one under the other; the events of each to its right.
        let label_w = widest(&mut slots.iter().filter_map(|s| s.label.as_ref().map(|l| &l.1)));
        let heading_w = widest(&mut headings.iter().flatten());
        for s in &mut slots {
            let texts = s.label.iter().chain(&s.events).map(|l| &l.1);
            s.room = tallest(&mut texts.into_iter());
        }
        // A heading that is taller than its times makes the last of them taller.
        for (si, heading) in headings.iter().enumerate() {
            let Some(heading) = heading else { continue };
            let mine: Vec<usize> = (0..slots.len())
                .filter(|&i| slots[i].section == si)
                .collect();
            let have: f64 = mine.iter().map(|&i| slots[i].room).sum::<f64>()
                + GAP / 2.0 * mine.len().saturating_sub(1) as f64;
            if let Some(&last) = mine.last() {
                slots[last].room += (heading.height + 2.0 * PAD - have).max(0.0);
            }
        }
        let mut y = 0.0;
        for s in &mut slots {
            s.at = y;
            y += s.room + GAP / 2.0;
        }
        let length = (y - GAP / 2.0).max(0.0);
        let label_x = if named { heading_w + EVENT_GAP } else { 0.0 };
        let line_x = label_x + label_w + LINE_ROOM;
        for (si, heading) in headings.iter().enumerate() {
            let Some(heading) = heading else { continue };
            let mut mine = slots.iter().filter(|s| s.section == si);
            let Some(first) = mine.next() else { continue };
            let last = mine.next_back().unwrap_or(first);
            let r = Rect::new(0.0, first.at, heading_w, last.at + last.room - first.at);
            let mut items = Vec::new();
            text_box(&mut items, r, solid(si).0, None, heading);
            let id = t.sections[si].label.as_deref().unwrap_or_default();
            out.push(group(Role::Cluster, id, items));
        }
        for (i, s) in slots.iter().enumerate() {
            if i % 256 == 0 {
                deadline.check()?;
            }
            let Some((text, block)) = &s.label else {
                continue;
            };
            let r = Rect::new(label_x, s.at, label_w, s.room);
            let mut items = Vec::new();
            text_box(&mut items, r, s.fill, None, block);
            out.push(group(Role::Node, text, items));
            let mut x = line_x + LINE_ROOM;
            for (text, block) in &s.events {
                let w = BOX_W.max(block.width + 2.0 * PAD);
                let mut items = Vec::new();
                let border = Some(Stroke::new(s.colour, 1.0));
                text_box(
                    &mut items,
                    Rect::new(x, s.at, w, s.room),
                    soft(s.colour),
                    border,
                    block,
                );
                out.push(group(Role::Note, text, items));
                x += w + EVENT_GAP;
            }
            if !s.events.is_empty() {
                let mid = s.at + s.room / 2.0;
                back.push(Item::Shape(Shape::line(
                    Point::new(label_x + label_w, mid),
                    Point::new(x - EVENT_GAP, mid),
                    dashes(s.colour),
                )));
            }
        }
        let end = Point::new(line_x, length + 30.0);
        back.push(Item::Shape(Shape::line(
            Point::new(line_x, -15.0),
            Point::new(end.x, end.y - 8.0),
            line,
        )));
        back.push(arrow_head(end, Point::new(0.0, 1.0), 12.0, 6.0, theme.line));
    } else {
        // Times side by side; the events of each under it.
        for s in &mut slots {
            let texts = s.label.iter().chain(&s.events).map(|l| &l.1);
            s.room = widest(&mut texts.into_iter());
        }
        // A heading that is wider than its times makes the last of them wider.
        for (si, heading) in headings.iter().enumerate() {
            let Some(heading) = heading else { continue };
            let mine: Vec<usize> = (0..slots.len())
                .filter(|&i| slots[i].section == si)
                .collect();
            let have: f64 = mine.iter().map(|&i| slots[i].room).sum::<f64>()
                + GAP * mine.len().saturating_sub(1) as f64;
            if let Some(&last) = mine.last() {
                slots[last].room += (heading.width + 2.0 * PAD - have).max(0.0);
            }
        }
        let mut x = 0.0;
        for s in &mut slots {
            s.at = x;
            x += s.room + GAP;
        }
        let length = (x - GAP).max(0.0);
        let heading_h = tallest(&mut headings.iter().flatten());
        let label_h = tallest(&mut slots.iter().filter_map(|s| s.label.as_ref().map(|l| &l.1)));
        let label_y = if named { heading_h + EVENT_GAP } else { 0.0 };
        let line_y = label_y + label_h + LINE_ROOM;
        for (si, heading) in headings.iter().enumerate() {
            let Some(heading) = heading else { continue };
            let mut mine = slots.iter().filter(|s| s.section == si);
            let Some(first) = mine.next() else { continue };
            let last = mine.next_back().unwrap_or(first);
            let r = Rect::new(first.at, 0.0, last.at + last.room - first.at, heading_h);
            let mut items = Vec::new();
            text_box(&mut items, r, solid(si).0, None, heading);
            let id = t.sections[si].label.as_deref().unwrap_or_default();
            out.push(group(Role::Cluster, id, items));
        }
        for (i, s) in slots.iter().enumerate() {
            if i % 256 == 0 {
                deadline.check()?;
            }
            let Some((text, block)) = &s.label else {
                continue;
            };
            let r = Rect::new(s.at, label_y, s.room, label_h);
            let mut items = Vec::new();
            text_box(&mut items, r, s.fill, None, block);
            out.push(group(Role::Node, text, items));
            let mut y = line_y + LINE_ROOM;
            for (text, block) in &s.events {
                let h = block.height.max(20.0) + 2.0 * PAD;
                let mut items = Vec::new();
                let border = Some(Stroke::new(s.colour, 1.0));
                text_box(
                    &mut items,
                    Rect::new(s.at, y, s.room, h),
                    soft(s.colour),
                    border,
                    block,
                );
                out.push(group(Role::Note, text, items));
                y += h + EVENT_GAP;
            }
            if !s.events.is_empty() {
                let mid = s.at + s.room / 2.0;
                back.push(Item::Shape(Shape::line(
                    Point::new(mid, label_y + label_h),
                    Point::new(mid, y - EVENT_GAP),
                    dashes(s.colour),
                )));
            }
        }
        let end = Point::new(length + 30.0, line_y);
        back.push(Item::Shape(Shape::line(
            Point::new(-15.0, line_y),
            Point::new(end.x - 8.0, end.y),
            line,
        )));
        back.push(arrow_head(end, Point::new(1.0, 0.0), 12.0, 6.0, theme.line));
    }
    let mut all = vec![Item::Group(Group {
        role: Role::Other,
        items: back,
        ..Group::default()
    })];
    all.append(&mut out);
    Ok(all)
}
