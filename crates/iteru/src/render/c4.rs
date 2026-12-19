//! Draws C4 diagrams.

use std::collections::HashMap;

use serde_json::{Map, Value};

use super::draw::{
    Look, arrow_head, clip_end, clip_start, frame_title, ink_on, line_path, rect_points, safe_link,
    shorten_end, still_on,
};
use super::flowchart::{cylinder_ry, dir_of, draw_node, node_size};
use crate::error::Result;
use crate::geom::{Color, Point, Rect};
use crate::layout::layered::{self, Graph};
use crate::limits::{Deadline, Limits};
use crate::model::{C4, C4Element, C4Level, C4Shape, C4Towards, C4Type, Direction, NodeShape};
use crate::scene::{Anchor, Geom, Group, Item, PathBuilder, Role, Shape, Stroke};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::{Config, num};

const PAD: f64 = 14.0;
/// The size of the figure of a person.
const FIGURE: f64 = 34.0;

/// Fill and line of an element.
fn colours(e: &C4Element) -> (Color, Color) {
    let (fill, line) = match (e.ty, e.external) {
        (C4Type::Person, false) => (0x08427b, 0x073b6f),
        (C4Type::Person, true) => (0x686868, 0x5e5e5e),
        (C4Type::System, false) => (0x1168bd, 0x0e5dab),
        (C4Type::System, true) => (0x999999, 0x8a8a8a),
        (C4Type::Container, false) => (0x438dd5, 0x3a7fc2),
        (C4Type::Container, true) => (0xb3b3b3, 0xa0a0a0),
        (C4Type::Component, false) => (0x85bbf0, 0x78a9da),
        (C4Type::Component, true) => (0xcccccc, 0xb8b8b8),
    };
    (Color::hex(fill), Color::hex(line))
}

/// A lying cylinder: the round end is on the right.
fn queue(r: &Rect, look: &Look, out: &mut Vec<Item>) {
    let rx = (r.h / 8.0).min(r.w / 6.0);
    let ry = r.h / 2.0;
    let k = 0.5523;
    let (x0, x1, y, b, m) = (r.x + rx, r.right() - rx, r.y, r.bottom(), r.y + ry);
    let mut p = PathBuilder::new();
    p.move_to(x0, y);
    p.line_to(x1, y);
    p.cubic_to(x1 + rx * k, y, x1 + rx, m - ry * k, x1 + rx, m);
    p.cubic_to(x1 + rx, m + ry * k, x1 + rx * k, b, x1, b);
    p.line_to(x0, b);
    p.cubic_to(x0 - rx * k, b, x0 - rx, m + ry * k, x0 - rx, m);
    p.cubic_to(x0 - rx, m - ry * k, x0 - rx * k, y, x0, y);
    p.close();
    out.push(look.shape(p.build()));
    let mut lid = PathBuilder::new();
    lid.move_to(x1, y);
    lid.cubic_to(x1 - rx * k, y, x1 - rx, m - ry * k, x1 - rx, m);
    lid.cubic_to(x1 - rx, m + ry * k, x1 - rx * k, b, x1, b);
    out.push(look.outline(lid.build()));
}

/// The figure of a person: a head and shoulders.
fn figure(top: Point, ink: Color, out: &mut Vec<Item>) {
    out.push(Item::Shape(Shape::new(
        Geom::Ellipse {
            center: Point::new(top.x, top.y + 8.0),
            rx: 7.0,
            ry: 7.0,
        },
        Some(ink),
        None,
    )));
    let (y, b) = (top.y + 17.0, top.y + FIGURE - 4.0);
    let mut p = PathBuilder::new();
    p.move_to(top.x - 13.0, b);
    p.cubic_to(top.x - 13.0, y + 2.0, top.x - 7.0, y, top.x, y);
    p.cubic_to(top.x + 7.0, y, top.x + 13.0, y + 2.0, top.x + 13.0, b);
    p.close();
    out.push(Item::Shape(Shape::new(p.build(), Some(ink), None)));
}

struct Card {
    look: Look,
    blocks: Vec<TextBlock>,
    person: bool,
    shape: NodeShape,
}

/// Texts under one another, each with the same middle.
fn stack(blocks: &[TextBlock], mid: f64, mut y: f64, out: &mut Vec<Item>) {
    for b in blocks {
        b.draw(out, Point::new(mid, y), Anchor::Middle);
        y += b.height;
    }
}

pub(super) fn draw(
    d: &C4,
    cfg: &Config,
    config: &Map<String, Value>,
    limits: &Limits,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let settings = config.get("c4").and_then(Value::as_object);
    let widest = num(settings, "width", 216.0, 40.0, 1000.0);
    let size = theme.font_size * 0.875;
    let colour = |key: String| {
        settings
            .and_then(|m| m.get(&key))
            .and_then(Value::as_str)
            .and_then(Color::parse)
    };
    let mut g = Graph {
        dir: dir_of(d.direction.unwrap_or(Direction::Tb)),
        node_sep: num(settings, "c4ShapeMargin", 50.0, 0.0, 400.0),
        rank_sep: num(settings, "c4BoundaryMargin", 60.0, 0.0, 400.0).max(30.0),
        edge_sep: 20.0,
        cluster_pad: 20.0,
        // What no relation holds in place stands where there is room.
        compact: true,
        max_points: limits.max_layout_points,
        ..Graph::default()
    };
    let mut index: HashMap<&str, usize> = HashMap::new();
    let mut cards = Vec::with_capacity(d.elements.len());
    for (i, e) in d.elements.iter().enumerate() {
        deadline.check()?;
        index.insert(&e.id, i);
        let (fill, line) = colours(e);
        let side = if e.external { "external_" } else { "" };
        let kind = e.ty.as_str();
        let fill = colour(format!("{side}{kind}_bg_color")).unwrap_or(fill);
        let line = colour(format!("{side}{kind}_border_color")).unwrap_or(line);
        let mut look = Look::new(fill, line, Color::WHITE, size).with(&e.style);
        if e.style.color.is_none() {
            look.text = ink_on(look.fill.unwrap_or(theme.background), Color::WHITE);
        }
        let mut ts = TextStyle::new(look.size, look.text);
        ts.italic = look.italic;
        ts.bold = look.bold;
        let mut small = ts;
        small.size = look.size * 0.8;
        let what = match e.shape {
            C4Shape::Box => kind.to_string(),
            C4Shape::Db => format!("{kind} db"),
            C4Shape::Queue => format!("{kind} queue"),
        };
        let what = if e.external {
            format!("external {what}")
        } else {
            what
        };
        let mut head = ts.bold();
        head.size = look.size * 1.1;
        let lay =
            |t: &str, s: &TextStyle| TextBlock::layout(&RichText::parse(t, false), s, Some(widest));
        let mut blocks = vec![
            TextBlock::layout(&RichText::plain(&format!("<<{what}>>")), &small, None),
            lay(e.label.as_deref().unwrap_or(&e.id), &head),
        ];
        if let Some(t) = &e.technology {
            let mut slanted = small;
            slanted.italic = true;
            blocks.push(lay(&format!("[{t}]"), &slanted));
        }
        if let Some(t) = &e.description {
            blocks.push(lay(t, &ts));
        }
        let person = e.ty == C4Type::Person;
        let tw = blocks.iter().map(|b| b.width).fold(widest * 0.6, f64::max);
        let th = blocks.iter().map(|b| b.height).sum::<f64>() + if person { FIGURE } else { 0.0 };
        let shape = match e.shape {
            C4Shape::Db => NodeShape::Cylinder,
            _ if person => NodeShape::Rounded,
            _ => NodeShape::Rect,
        };
        let (mut w, h) = node_size(shape, tw, th, PAD);
        if e.shape == C4Shape::Queue {
            // Room for the round ends.
            w += h * 0.4;
        }
        g.nodes.push(layered::Node {
            w,
            h,
            ..layered::Node::default()
        });
        cards.push(Card {
            look,
            blocks,
            person,
            shape,
        });
    }
    let n = d.elements.len();
    let mut frames = Vec::with_capacity(d.boundaries.len());
    for (i, b) in d.boundaries.iter().enumerate() {
        deadline.check()?;
        index.insert(&b.id, n + i);
        let line = if b.deployment {
            theme.node_border
        } else {
            theme.line
        };
        let mut look = Look::new(theme.background, line, theme.text, size).with(&b.style);
        if b.style.fill.is_none() {
            look.fill = None;
        }
        if !b.deployment
            && let Some(s) = &mut look.stroke
            && s.dash.is_empty()
        {
            s.dash = vec![7.0, 7.0];
        }
        let mut ts = TextStyle::new(look.size, look.text);
        ts.italic = look.italic;
        let mut small = ts;
        small.size = look.size * 0.85;
        let lay = |t: &str, s: &TextStyle| {
            TextBlock::layout(&RichText::parse(t, false), s, Some(widest * 1.5))
        };
        let mut blocks = vec![lay(b.label.as_deref().unwrap_or(&b.id), &ts.bold())];
        if let Some(t) = &b.ty {
            blocks.push(lay(&format!("[{t}]"), &small));
        }
        if let Some(t) = &b.description {
            blocks.push(lay(t, &small));
        }
        g.nodes.push(layered::Node {
            cluster: true,
            title_w: blocks.iter().map(|b| b.width).fold(0.0, f64::max),
            title_h: blocks.iter().map(|b| b.height).sum(),
            ..layered::Node::default()
        });
        frames.push((look, blocks));
    }
    for (i, b) in d.boundaries.iter().enumerate() {
        for m in &b.members {
            if let Some(&mi) = index.get(m.as_str())
                && g.nodes[mi].parent.is_none()
            {
                g.nodes[mi].parent = Some(n + i);
            }
        }
    }
    let mut labels = Vec::with_capacity(d.relations.len());
    for (i, r) in d.relations.iter().enumerate() {
        let mut ts = TextStyle::new(size * 0.9, r.style.color.unwrap_or(theme.text));
        let mut label = r.label.clone().unwrap_or_default();
        if d.level == C4Level::Dynamic {
            label = format!("{}: {label}", i + 1);
        }
        let mut blocks = Vec::new();
        if !label.trim().is_empty() {
            blocks.push(TextBlock::layout(
                &RichText::parse(&label, false),
                &ts,
                Some(widest),
            ));
        }
        if let Some(t) = &r.technology {
            ts.italic = true;
            blocks.push(TextBlock::layout(
                &RichText::parse(&format!("[{t}]"), false),
                &ts,
                Some(widest),
            ));
        }
        let w = blocks.iter().map(|b| b.width).fold(0.0, f64::max);
        let h: f64 = blocks.iter().map(|b| b.height).sum();
        // A relation that leads back is laid out the other way round.
        let back = r.towards == C4Towards::Back;
        let (a, b) = if back {
            (&r.to, &r.from)
        } else {
            (&r.from, &r.to)
        };
        g.edges.push(layered::Edge {
            from: index.get(a.as_str()).copied().unwrap_or(usize::MAX),
            to: index.get(b.as_str()).copied().unwrap_or(usize::MAX),
            minlen: 1,
            weight: 1,
            label_w: if w > 0.0 { w + 8.0 } else { 0.0 },
            label_h: if w > 0.0 { h + 4.0 } else { 0.0 },
            clear: 0.0,
        });
        labels.push((blocks, w, h));
    }
    let placed = cfg.place(&g, &[&index], deadline)?;

    let mut out = Vec::new();
    // Outer boundaries first, so that inner ones lie on top.
    let depth_of = |mut i: usize| {
        let mut depth = 0;
        while let Some(p) = g.nodes[i].parent {
            depth += 1;
            i = p;
            if depth > g.nodes.len() {
                break;
            }
        }
        depth
    };
    let mut label_items = Vec::new();
    let mut order: Vec<usize> = (0..d.boundaries.len()).collect();
    order.sort_by_key(|i| depth_of(n + *i));
    for i in order {
        let r = placed.nodes[n + i];
        let (look, blocks) = &frames[i];
        let mut items = vec![Item::Shape(Shape::rect(
            r,
            if d.boundaries[i].deployment { 0.0 } else { 3.0 },
            look.fill,
            look.stroke.clone(),
        ))];
        let (w, h) = (g.nodes[n + i].title_w, g.nodes[n + i].title_h);
        let ground = look.fill.unwrap_or(theme.background);
        frame_title(
            &placed,
            &g,
            n + i,
            (w, h),
            r.y + 6.0,
            ground,
            &mut items,
            &mut label_items,
            |x, out| stack(blocks, x, r.y + 6.0, out),
        );
        out.push(Item::Group(Group {
            role: Role::Cluster,
            id: Some(d.boundaries[i].id.clone()),
            link: safe_link(d.boundaries[i].link.as_ref()),
            items,
            ..Group::default()
        }));
    }

    // The elements go into a list of their own: the relations lie under
    // them and need their outlines.
    let mut node_items = Vec::with_capacity(n);
    let mut hulls: Vec<Vec<Point>> = Vec::with_capacity(g.nodes.len());
    for (i, e) in d.elements.iter().enumerate() {
        let r = placed.nodes[i];
        let card = &cards[i];
        let mut items = Vec::new();
        if e.shape == C4Shape::Queue {
            queue(&r, &card.look, &mut items);
            hulls.push(rect_points(&r));
        } else {
            hulls.push(draw_node(card.shape, &r, &card.look, &mut items));
        }
        let mut c = r.center();
        if e.shape == C4Shape::Db {
            c.y += cylinder_ry(r.w) / 2.0;
        }
        let text_h = card.blocks.iter().map(|b| b.height).sum::<f64>();
        let mut y = c.y - (text_h + if card.person { FIGURE } else { 0.0 }) / 2.0;
        if card.person {
            figure(Point::new(c.x, y), card.look.text, &mut items);
            y += FIGURE;
        }
        stack(&card.blocks, c.x, y, &mut items);
        node_items.push(Item::Group(Group {
            role: Role::Node,
            id: Some(e.id.clone()),
            link: safe_link(e.link.as_ref()),
            items,
            ..Group::default()
        }));
    }
    for i in 0..d.boundaries.len() {
        hulls.push(rect_points(&placed.nodes[n + i]));
    }

    for (i, r) in d.relations.iter().enumerate() {
        let route = &placed.edges[i];
        let (Some(&a), Some(&b)) = (index.get(r.from.as_str()), index.get(r.to.as_str())) else {
            continue;
        };
        let mut pts = route.points.clone();
        if r.towards == C4Towards::Back {
            pts.reverse();
        }
        if pts.len() < 2 {
            continue;
        }
        if a == b {
            pts.remove(0);
            pts.pop();
        } else {
            clip_start(&mut pts, &hulls[a]);
            clip_end(&mut pts, &hulls[b]);
        }
        if pts.len() < 2 {
            continue;
        }
        let label_at = route
            .label
            .map(|at| if a == b { at } else { still_on(&pts, at) });
        let look = Look {
            stroke: Some(Stroke::new(theme.line, 1.2)),
            ..Look::new(theme.background, theme.line, theme.text, size)
        }
        .with(&r.style);
        let Some(stroke) = look.stroke else { continue };
        let tip = pts[pts.len() - 1];
        let dir = shorten_end(&mut pts, 8.0);
        let mut heads = vec![arrow_head(tip, dir, 10.0, 5.0, stroke.paint)];
        if r.both_ways {
            pts.reverse();
            let tip = pts[pts.len() - 1];
            let dir = shorten_end(&mut pts, 8.0);
            pts.reverse();
            heads.push(arrow_head(tip, dir, 10.0, 5.0, stroke.paint));
        }
        let mut items = vec![Item::Shape(Shape::new(
            line_path(&pts, cfg.line_curve()),
            None,
            Some(stroke),
        ))];
        items.append(&mut heads);
        out.push(Item::Group(Group {
            role: Role::Edge,
            from: Some(r.from.clone()),
            to: Some(r.to.clone()),
            items,
            ..Group::default()
        }));
        let (blocks, w, h) = &labels[i];
        if let (Some(at), false) = (label_at, blocks.is_empty()) {
            let mut items = vec![Item::Shape(Shape::rect(
                Rect::centered(at, w + 6.0, *h),
                0.0,
                Some(theme.background.with_alpha(0.85)),
                None,
            ))];
            stack(blocks, at.x, at.y - h / 2.0, &mut items);
            label_items.push(Item::Group(Group {
                role: Role::EdgeLabel,
                from: Some(r.from.clone()),
                to: Some(r.to.clone()),
                items,
                ..Group::default()
            }));
        }
    }
    out.extend(label_items);
    out.extend(node_items);
    Ok(out)
}
