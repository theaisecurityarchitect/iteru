//! Draws user journeys.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::draw::{arrow_head, fill_for_text, ink_on, text_box};
use crate::error::Result;
use crate::geom::{Color, Point, Rect};
use crate::limits::Deadline;
use crate::model::Journey;
use crate::scene::{Anchor, Geom, Group, Item, PathBuilder, Role, Shape, Stroke};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::Config;

/// The least width of the box of a step.
const BOX_W: f64 = 150.0;
/// The room between a text and the edge of its box.
const PAD: f64 = 10.0;
/// The room between two steps.
const GAP: f64 = 10.0;
/// The radius of a face.
const FACE: f64 = 15.0;
/// How far a face moves down for each point of the score it lacks.
const STEP: f64 = 30.0;
/// The radius of the dot of a person.
const DOT: f64 = 7.0;

/// Colours for the people, unlike the colours of the sections.
const PEOPLE: [u32; 8] = [
    0xf2c744, 0x17bebb, 0xe4572e, 0x76b041, 0x8e6c8a, 0x3b8ea5, 0xf49d37, 0xb0b7c3,
];

/// The colours a setting lists, as an array or with commas between them.
fn colours(settings: Option<&Map<String, Value>>, key: &str) -> Vec<Color> {
    match settings.and_then(|m| m.get(key)) {
        Some(Value::Array(a)) => a
            .iter()
            .take(64)
            .filter_map(|v| v.as_str().and_then(Color::parse))
            .collect(),
        Some(Value::String(s)) => s
            .split(',')
            .take(64)
            .filter_map(|p| Color::parse(p.trim()))
            .collect(),
        _ => Vec::new(),
    }
}

/// A face that smiles for a score above 3, is sad below 3 and plain at 3.
fn face(c: Point, score: f64, ink: Color) -> Vec<Item> {
    let line = Stroke::new(ink, 1.5);
    let mut items = vec![Item::Shape(Shape::new(
        Geom::Ellipse {
            center: c,
            rx: FACE,
            ry: FACE,
        },
        Some(Color::hex(0xfff8dc)),
        Some(Stroke::new(ink, 1.0)),
    ))];
    for dx in [-FACE / 3.0, FACE / 3.0] {
        items.push(Item::Shape(Shape::new(
            Geom::Ellipse {
                center: Point::new(c.x + dx, c.y - FACE / 3.0),
                rx: 1.5,
                ry: 1.5,
            },
            Some(ink),
            None,
        )));
    }
    let half = FACE / 2.0;
    let mouth = if score != 3.0 {
        // An arc through three points: the ends and the middle below
        // them for a smile, above them for a sad mouth.
        let (y, bend) = if score > 3.0 {
            (c.y + FACE / 5.0, half)
        } else {
            (c.y + FACE / 2.0, -half)
        };
        let mut p = PathBuilder::new();
        p.move_to(c.x - half, y);
        p.quad_to(c.x, y + bend, c.x + half, y);
        p.build()
    } else {
        Geom::Line {
            from: Point::new(c.x - half, c.y + FACE / 3.0),
            to: Point::new(c.x + half, c.y + FACE / 3.0),
        }
    };
    items.push(Item::Shape(Shape::new(mouth, None, Some(line))));
    items
}

pub(super) fn draw(
    j: &Journey,
    cfg: &Config,
    config: &Map<String, Value>,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let settings = config.get("journey").and_then(Value::as_object);
    let section_fills = colours(settings, "sectionFills");
    let actor_colours = colours(settings, "actorColours");
    let size = theme.font_size * 0.875;
    let section_colour = |i: usize| {
        if section_fills.is_empty() {
            theme.series_colour(i)
        } else {
            section_fills[i % section_fills.len()]
        }
    };
    // The fill of a heading and the colour of its text: a colour that was
    // asked for stays as it is, one of ours is made to carry text.
    let heading_look = |i: usize| {
        let colour = section_colour(i);
        if section_fills.is_empty() {
            fill_for_text(colour, theme.dark)
        } else {
            (colour, ink_on(colour, theme.node_text))
        }
    };
    let lay = |text: &str, style: &TextStyle| {
        TextBlock::layout(
            &RichText::parse(text, false),
            style,
            Some(BOX_W - 2.0 * PAD),
        )
    };
    let face_ink = Color::hex(0x444444);

    // The people, in the order of their names, each with a colour.
    let mut people: BTreeMap<&str, Color> = BTreeMap::new();
    for task in j.sections.iter().flat_map(|s| &s.tasks) {
        for actor in &task.actors {
            people.entry(actor.trim()).or_insert(Color::BLACK);
        }
    }
    for (i, colour) in people.values_mut().enumerate() {
        *colour = if actor_colours.is_empty() {
            Color::hex(PEOPLE[i % PEOPLE.len()])
        } else {
            actor_colours[i % actor_colours.len()]
        };
    }
    let dot_line = Stroke::new(if theme.dark { Color::WHITE } else { face_ink }, 1.0);

    // The legend on the left: a dot and a name for each of the people.
    let mut out = Vec::new();
    let mut legend = Vec::new();
    let mut legend_w: f64 = 0.0;
    let mut y = 0.0;
    for (i, (name, colour)) in people.iter().enumerate() {
        if i % 256 == 0 {
            deadline.check()?;
        }
        let block = TextBlock::layout(
            &RichText::parse(name, false),
            &TextStyle::new(size, theme.text),
            Some(BOX_W),
        );
        let row = block.height.max(2.0 * DOT);
        legend.push(Item::Shape(Shape::new(
            Geom::Ellipse {
                center: Point::new(DOT, y + row / 2.0),
                rx: DOT,
                ry: DOT,
            },
            Some(*colour),
            Some(dot_line.clone()),
        )));
        block.draw(
            &mut legend,
            Point::new(2.0 * DOT + 8.0, y + (row - block.height) / 2.0),
            Anchor::Start,
        );
        legend_w = legend_w.max(2.0 * DOT + 8.0 + block.width);
        y += row + 8.0;
    }
    let left = if people.is_empty() {
        0.0
    } else {
        legend_w + 30.0
    };
    if !legend.is_empty() {
        out.push(Item::Group(Group {
            role: Role::Other,
            items: legend,
            ..Group::default()
        }));
    }

    // The steps, laid out from left to right.
    struct Step<'a> {
        section: usize,
        text: &'a str,
        block: TextBlock,
        score: f64,
        actors: &'a [String],
        x: f64,
        w: f64,
    }
    let has_text = |s: &Option<String>| s.as_deref().is_some_and(|l| !l.trim().is_empty());
    let named = j.sections.iter().any(|s| has_text(&s.label));
    let mut steps: Vec<Step<'_>> = Vec::new();
    for (si, section) in j.sections.iter().enumerate() {
        deadline.check()?;
        for task in &section.tasks {
            let block = lay(&task.label, &TextStyle::new(size, theme.text));
            let w = BOX_W.max(block.width + 2.0 * PAD);
            steps.push(Step {
                section: si,
                text: &task.label,
                block,
                score: if task.score.is_finite() {
                    task.score.clamp(0.0, 5.0)
                } else {
                    0.0
                },
                actors: &task.actors,
                x: 0.0,
                w,
            });
        }
    }
    let headings: Vec<Option<TextBlock>> = j
        .sections
        .iter()
        .enumerate()
        .map(|(si, s)| {
            s.label
                .as_deref()
                .filter(|l| !l.trim().is_empty())
                .map(|l| lay(l, &TextStyle::new(size, heading_look(si).1).bold()))
        })
        .collect();
    // A heading that is wider than its steps makes the last of them wider.
    for (si, heading) in headings.iter().enumerate() {
        let Some(heading) = heading else { continue };
        let mine: Vec<usize> = (0..steps.len())
            .filter(|&i| steps[i].section == si)
            .collect();
        let have: f64 = mine.iter().map(|&i| steps[i].w).sum::<f64>()
            + GAP * mine.len().saturating_sub(1) as f64;
        if let Some(&last) = mine.last() {
            steps[last].w += (heading.width + 2.0 * PAD - have).max(0.0);
        }
    }
    let mut x = left;
    for s in &mut steps {
        s.x = x;
        x += s.w + GAP;
    }
    let right = (x - GAP).max(left);
    let heading_h = headings
        .iter()
        .flatten()
        .fold(20.0, |h: f64, b| h.max(b.height))
        + 2.0 * PAD;
    let step_h = steps.iter().fold(30.0, |h: f64, s| h.max(s.block.height)) + 2.0 * PAD;
    let step_y = if named { heading_h + GAP } else { DOT };
    // The faces: the best score right under the steps, the worst lowest.
    let best_y = step_y + step_h + FACE + 20.0;
    let floor_y = best_y + 5.0 * STEP + FACE + 15.0;

    for (si, heading) in headings.iter().enumerate() {
        let Some(heading) = heading else { continue };
        let mut mine = steps.iter().filter(|s| s.section == si);
        let Some(first) = mine.next() else { continue };
        let last = mine.next_back().unwrap_or(first);
        let r = Rect::new(first.x, 0.0, last.x + last.w - first.x, heading_h);
        let mut items = Vec::new();
        text_box(&mut items, r, heading_look(si).0, None, heading);
        out.push(Item::Group(Group {
            role: Role::Cluster,
            id: j.sections[si].label.clone(),
            items,
            ..Group::default()
        }));
    }
    let mut back = Vec::new();
    for (i, s) in steps.iter().enumerate() {
        if i % 256 == 0 {
            deadline.check()?;
        }
        let colour = section_colour(s.section);
        let r = Rect::new(s.x, step_y, s.w, step_h);
        let mid = s.x + s.w / 2.0;
        let face_at = Point::new(mid, best_y + (5.0 - s.score) * STEP);
        back.push(Item::Shape(Shape::line(
            Point::new(mid, step_y + step_h),
            Point::new(mid, floor_y),
            Stroke::new(theme.line.with_alpha(0.5), 1.0).dashed(&[3.0, 3.0]),
        )));
        let mut items = Vec::new();
        text_box(
            &mut items,
            r,
            colour.mix(theme.background, 0.8),
            Some(Stroke::new(colour, 1.0)),
            &s.block,
        );
        // The people of the step, as dots on its upper edge.
        let mut seen: Vec<&str> = Vec::new();
        for actor in s.actors {
            let name = actor.trim();
            if !seen.contains(&name) {
                seen.push(name);
            }
        }
        // Where there are many, they move closer together.
        let room = s.w - 2.0 * (DOT + 3.0);
        let apart = (2.0 * DOT - 3.0).min(room / seen.len().saturating_sub(1).max(1) as f64);
        for (k, name) in seen.into_iter().enumerate() {
            let at = Point::new(s.x + DOT + 3.0 + k as f64 * apart, step_y);
            items.push(Item::Shape(Shape::new(
                Geom::Ellipse {
                    center: at,
                    rx: DOT,
                    ry: DOT,
                },
                Some(people.get(name).copied().unwrap_or(Color::BLACK)),
                Some(dot_line.clone()),
            )));
        }
        items.extend(face(face_at, s.score, face_ink));
        out.push(Item::Group(Group {
            role: Role::Node,
            id: Some(s.text.to_string()),
            items,
            ..Group::default()
        }));
    }
    // The line the journey runs along.
    if !steps.is_empty() {
        let end = Point::new(right + 30.0, floor_y);
        back.push(Item::Shape(Shape::line(
            Point::new(left - 10.0, floor_y),
            Point::new(end.x - 8.0, end.y),
            Stroke::new(theme.line, 2.0),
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
