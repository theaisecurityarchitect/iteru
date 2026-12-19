//! Draws requirement diagrams.

use std::collections::HashMap;

use super::draw::{Look, clip_end, clip_start, line_path, open_head, rect_points, shorten_end};
use super::flowchart::dir_of;
use crate::error::Result;
use crate::geom::{Point, Rect};
use crate::layout::layered::{self, Graph};
use crate::limits::{Deadline, Limits};
use crate::model::{Direction, RequirementLink, RequirementType, Requirements, Style};
use crate::scene::{Anchor, Geom, Group, Item, Role, Shape, Stroke};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::Config;

const PAD: f64 = 12.0;
/// The width at which a line of a box breaks.
const WIDEST: f64 = 320.0;

/// A box with its texts.
struct Card<'a> {
    id: &'a str,
    look: Look,
    /// What it is, and its name.
    head: [TextBlock; 2],
    rows: Vec<TextBlock>,
    head_h: f64,
    w: f64,
    h: f64,
}

/// A word with a large first letter.
fn capital(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn type_name(ty: RequirementType) -> &'static str {
    match ty {
        RequirementType::Requirement => "Requirement",
        RequirementType::Functional => "Functional Requirement",
        RequirementType::Interface => "Interface Requirement",
        RequirementType::Performance => "Performance Requirement",
        RequirementType::Physical => "Physical Requirement",
        RequirementType::Design => "Design Constraint",
    }
}

pub(super) fn draw(
    d: &Requirements,
    cfg: &Config,
    limits: &Limits,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let mut g = Graph {
        dir: dir_of(d.direction.unwrap_or(Direction::Tb)),
        node_sep: cfg.node_spacing,
        rank_sep: cfg.rank_spacing,
        edge_sep: 20.0,
        cluster_pad: 20.0,
        max_points: limits.max_layout_points,
        ..Graph::default()
    };
    let card = |id,
                markdown: bool,
                kind: &str,
                rows: Vec<(&str, String)>,
                classes: &[String],
                own: &Style| {
        let mut style = Style::default();
        for name in std::iter::once("default").chain(classes.iter().map(String::as_str)) {
            if let Some(class) = d.classes.get(name) {
                style.apply(class);
            }
        }
        style.apply(own);
        let look = Look::new(
            theme.main_bkg,
            theme.node_border,
            theme.node_text,
            theme.font_size * 0.9,
        )
        .with(&style);
        let mut ts = TextStyle::new(look.size, look.text).growing();
        ts.italic = look.italic;
        let head = [
            TextBlock::layout(&RichText::plain(&format!("<<{kind}>>")), &ts, None),
            TextBlock::layout(&RichText::parse(id, markdown), &ts.bold(), Some(WIDEST)),
        ];
        ts.bold = look.bold;
        let rows: Vec<TextBlock> = rows
            .into_iter()
            .map(|(key, value)| {
                // Only what was written goes through the reader of texts.
                TextBlock::layout(
                    &RichText::parse(&format!("{key}: {value}"), markdown),
                    &ts,
                    Some(WIDEST),
                )
            })
            .collect();
        let head_h = head[0].height + head[1].height + PAD * 1.5;
        let w = head
            .iter()
            .chain(&rows)
            .map(|b| b.width)
            .fold(100.0, f64::max)
            + 2.0 * PAD;
        let h = head_h
            + if rows.is_empty() {
                0.0
            } else {
                rows.iter().map(|r| r.height).sum::<f64>() + PAD * 1.5
            };
        Card {
            id,
            look,
            head,
            rows,
            head_h,
            w,
            h,
        }
    };
    let mut cards: Vec<Card<'_>> = Vec::new();
    for r in &d.requirements {
        deadline.check()?;
        let mut rows = Vec::new();
        if let Some(n) = &r.number {
            rows.push(("ID", n.clone()));
        }
        if let Some(t) = &r.text {
            rows.push(("Text", t.clone()));
        }
        if let Some(risk) = r.risk {
            rows.push(("Risk", capital(risk.as_str())));
        }
        if let Some(v) = r.verify_method {
            rows.push(("Verification", capital(v.as_str())));
        }
        cards.push(card(
            &r.id,
            r.markdown,
            type_name(r.ty),
            rows,
            &r.classes,
            &r.style,
        ));
    }
    for e in &d.elements {
        deadline.check()?;
        let mut rows = Vec::new();
        if let Some(t) = &e.ty {
            rows.push(("Type", t.clone()));
        }
        if let Some(t) = &e.doc_ref {
            rows.push(("Doc Ref", t.clone()));
        }
        cards.push(card(
            &e.id, e.markdown, "Element", rows, &e.classes, &e.style,
        ));
    }
    let mut index: HashMap<&str, usize> = HashMap::new();
    for (i, card) in cards.iter().enumerate() {
        index.insert(card.id, i);
        g.nodes.push(layered::Node {
            w: card.w,
            h: card.h,
            ..layered::Node::default()
        });
    }
    let label_style = TextStyle::new(theme.font_size * 0.8, theme.text);
    let mut labels = Vec::with_capacity(d.relations.len());
    for r in &d.relations {
        let b = TextBlock::simple(&format!("<<{}>>", r.ty.as_str()), &label_style);
        g.edges.push(layered::Edge {
            from: index.get(r.from.as_str()).copied().unwrap_or(usize::MAX),
            to: index.get(r.to.as_str()).copied().unwrap_or(usize::MAX),
            minlen: 1,
            weight: 1,
            label_w: b.width + 8.0,
            label_h: b.height + 4.0,
            clear: 0.0,
        });
        labels.push(b);
    }
    let placed = cfg.place(&g, &[&index], deadline)?;

    let mut out = Vec::new();
    let mut label_items = Vec::new();
    for (i, r) in d.relations.iter().enumerate() {
        let route = &placed.edges[i];
        let (Some(&a), Some(&b)) = (index.get(r.from.as_str()), index.get(r.to.as_str())) else {
            continue;
        };
        let mut pts = route.points.clone();
        if pts.len() < 2 {
            continue;
        }
        if a == b {
            pts.remove(0);
            pts.pop();
        } else {
            clip_start(&mut pts, &rect_points(&placed.nodes[a]));
            clip_end(&mut pts, &rect_points(&placed.nodes[b]));
        }
        if pts.len() < 2 {
            continue;
        }
        let solid = Stroke::new(theme.line, 1.3);
        let contains = r.ty == RequirementLink::Contains;
        let mut items = Vec::new();
        if contains {
            // The whole carries a circle with a plus.
            pts.reverse();
            let tip = pts[pts.len() - 1];
            let dir = shorten_end(&mut pts, 0.0);
            // Far enough out that the box and its line do not cover it, also
            // where the line meets the box at a slant.
            let edge = placed.nodes[a];
            let upright = (tip.y - edge.y).abs() < 0.5 || (tip.y - edge.bottom()).abs() < 0.5;
            let straight = if upright { dir.y } else { dir.x }.abs().max(0.4);
            let line = cards[a].look.stroke.as_ref().map_or(0.0, |s| s.thickness);
            let away = (8.0 + line / 2.0) / straight;
            shorten_end(&mut pts, away);
            pts.reverse();
            let c = Point::new(tip.x - dir.x * away, tip.y - dir.y * away);
            items.push(Item::Shape(Shape::new(
                line_path(&pts, cfg.line_curve()),
                None,
                Some(solid.clone()),
            )));
            items.push(Item::Shape(Shape::new(
                Geom::Ellipse {
                    center: c,
                    rx: 8.0,
                    ry: 8.0,
                },
                Some(theme.background),
                Some(solid.clone()),
            )));
            for (dx, dy) in [(8.0, 0.0), (0.0, 8.0)] {
                items.push(Item::Shape(Shape::line(
                    Point::new(c.x - dx, c.y - dy),
                    Point::new(c.x + dx, c.y + dy),
                    solid.clone(),
                )));
            }
        } else {
            let tip = pts[pts.len() - 1];
            let dir = shorten_end(&mut pts, 0.0);
            items.push(Item::Shape(Shape::new(
                line_path(&pts, cfg.line_curve()),
                None,
                Some(solid.clone().dashed(&[7.0, 5.0])),
            )));
            items.push(open_head(tip, dir, 12.0, 6.0, solid));
        }
        let ends = (Some(r.from.clone()), Some(r.to.clone()));
        out.push(Item::Group(Group {
            role: Role::Edge,
            from: ends.0.clone(),
            to: ends.1.clone(),
            items,
            ..Group::default()
        }));
        if let Some(at) = route.label {
            let b = &labels[i];
            let mut items = vec![Item::Shape(Shape::rect(
                Rect::centered(at, b.width + 6.0, b.height),
                0.0,
                Some(theme.label_ground()),
                None,
            ))];
            b.draw_centered(&mut items, at);
            label_items.push(Item::Group(Group {
                role: Role::EdgeLabel,
                from: ends.0,
                to: ends.1,
                items,
                ..Group::default()
            }));
        }
    }
    out.extend(label_items);

    for (i, card) in cards.iter().enumerate() {
        if i % 64 == 0 {
            deadline.check()?;
        }
        let r = Rect::centered(placed.nodes[i].center(), card.w, card.h);
        let mid = r.center().x;
        let mut items = vec![card.look.shape(Geom::Rect {
            x: r.x,
            y: r.y,
            width: r.w,
            height: r.h,
            radius: 0.0,
        })];
        let mut y = r.y + PAD * 0.75;
        for block in &card.head {
            block.draw(&mut items, Point::new(mid, y), Anchor::Middle);
            y += block.height;
        }
        if !card.rows.is_empty() {
            let y0 = r.y + card.head_h;
            if let Some(s) = &card.look.stroke {
                items.push(Item::Shape(Shape::line(
                    Point::new(r.x, y0),
                    Point::new(r.right(), y0),
                    s.clone(),
                )));
            }
            let mut y = y0 + PAD * 0.75;
            for row in &card.rows {
                row.draw(&mut items, Point::new(r.x + PAD, y), Anchor::Start);
                y += row.height;
            }
        }
        out.push(Item::Group(Group {
            role: Role::Node,
            id: Some(card.id.to_string()),
            items,
            ..Group::default()
        }));
    }
    Ok(out)
}
