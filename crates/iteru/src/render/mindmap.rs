//! Draws mind maps: the root in the middle, its branches to both sides or
//! all around it.

use serde_json::{Map, Value};

use super::draw::{Look, crosses, fill_for_text, ink_on, line_path, polygon};
use crate::error::Result;
use crate::geom::{Color, Point, Rect};
use crate::icons::{self, Ready};
use crate::layout::layered::{self, Graph};
use crate::limits::Deadline;
use crate::model::{MindNode, MindShape, Mindmap};
use crate::scene::{Geom, Group, Item, PathBuilder, Role, Shape, Stroke};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::{Config, num};

/// Room between a node and its branches, and between branches.
const ACROSS: f64 = 44.0;
const BETWEEN: f64 = 12.0;

/// Room between an icon and the text behind it.
const ICON_GAP: f64 = 6.0;
/// Larger maps are not laid out all around the root.
const MOST_AROUND: usize = 400;

/// A node with its place.
struct Placed<'a> {
    node: &'a MindNode,
    parent: Option<usize>,
    /// How far from the root: the root is 0.
    depth: usize,
    children: Vec<usize>,
    look: Look,
    block: TextBlock,
    /// The icon in front of the text, its width and its height.
    icon: Option<(Ready, f64, f64)>,
    /// The size of the outline.
    w: f64,
    h: f64,
    /// The height the node needs with all that branches off it.
    span: f64,
    /// The middle.
    x: f64,
    y: f64,
    /// 1 for the right side of the root, -1 for the left.
    side: f64,
}

/// The name a node has in the scene.
fn name_of(node: &MindNode) -> String {
    node.id.clone().unwrap_or_else(|| node.label.clone())
}

/// A closed outline with `n` round bumps around an ellipse.
pub(super) fn cloud(c: Point, rx: f64, ry: f64, bump: f64, n: usize) -> Geom {
    let at =
        |a: f64, grow: f64| Point::new(c.x + (rx + grow) * a.cos(), c.y + (ry + grow) * a.sin());
    let step = std::f64::consts::TAU / n as f64;
    let mut p = PathBuilder::new();
    let start = at(0.0, 0.0);
    p.move_to(start.x, start.y);
    for i in 0..n {
        let a = i as f64 * step;
        let (over, end) = (at(a + step / 2.0, bump * 2.0), at(a + step, 0.0));
        p.quad_to(over.x, over.y, end.x, end.y);
    }
    p.close();
    p.build()
}

/// A closed outline with `n` spikes around an ellipse.
pub(super) fn bang(c: Point, rx: f64, ry: f64, spike: f64, n: usize) -> Geom {
    let step = std::f64::consts::TAU / (n * 2) as f64;
    let points = (0..n * 2)
        .map(|i| {
            let a = i as f64 * step;
            let grow = if i % 2 == 0 { spike } else { 0.0 };
            Point::new(c.x + (rx + grow) * a.cos(), c.y + (ry + grow) * a.sin())
        })
        .collect();
    polygon(points)
}

pub(super) fn draw(
    m: &Mindmap,
    cfg: &Config,
    config: &Map<String, Value>,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let settings = config.get("mindmap").and_then(Value::as_object);
    let padding = num(settings, "padding", 10.0, 0.0, 100.0);
    let widest = num(settings, "maxNodeWidth", 200.0, 20.0, 2000.0);
    let Some(root) = &m.root else {
        return Ok(Vec::new());
    };

    // The nodes in a list, a node before what branches off it.
    let mut nodes: Vec<Placed> = Vec::new();
    // What is still to place: the node, its parent and the colour it takes.
    let mut todo: Vec<(&MindNode, Option<usize>, usize, usize)> = vec![(root, None, 0, 0)];
    while let Some((node, parent, depth, section)) = todo.pop() {
        if nodes.len().is_multiple_of(64) {
            deadline.check()?;
        }
        let i = nodes.len();
        if let Some(p) = parent {
            nodes[p].children.push(i);
        }
        let (fill, ink) = fill_for_text(theme.series_colour(section), theme.dark);
        let mut look = Look::new(fill, fill, ink, theme.font_size);
        look.stroke = None;
        let mut own_ink = false;
        for name in &node.classes {
            if let Some(class) = m.classes.get(name) {
                look = look.with(class);
                own_ink |= class.color.is_some();
            }
        }
        if !own_ink && let Some(fill) = look.fill {
            look.text = ink_on(fill, look.text);
        }
        let mut style = TextStyle::new(look.size, look.text).growing();
        if look.bold || depth == 0 {
            style = style.bold();
        }
        if look.italic {
            style = style.italic();
        }
        let block = TextBlock::layout(
            &RichText::parse(&node.label, node.markdown),
            &style,
            Some(widest),
        );
        let icon = node.icon.as_deref().and_then(icons::find).map(|icon| {
            let high = look.size * 1.5;
            let wide = (high * icon.ratio()).min(8.0 * high);
            (icon, wide, high)
        });
        let (side, high) = icon
            .as_ref()
            .map_or((0.0, 0.0), |(_, w, h)| (w + ICON_GAP, *h));
        let (bw, bh) = (
            block.width + side + padding * 2.0,
            (block.height.max(high) + padding * 1.2).max(look.size),
        );
        let (w, h) = match node.shape {
            MindShape::Circle => {
                let d = (bw * bw + bh * bh).sqrt().max(bh + padding * 2.0);
                (d, d)
            }
            MindShape::Cloud | MindShape::Bang => {
                (bw * 1.3 + padding * 2.0, bh * 1.42 + padding * 2.0)
            }
            MindShape::Hexagon => (bw + bh / 2.0, bh),
            _ => (bw, bh),
        };
        nodes.push(Placed {
            node,
            parent,
            depth,
            children: Vec::new(),
            look,
            block,
            icon,
            w,
            h,
            span: h,
            x: 0.0,
            y: 0.0,
            side: 1.0,
        });
        // Pushed last first, so that the branches come off the list in the
        // order they are written.
        for (k, child) in node.children.iter().enumerate().rev() {
            let section = if depth == 0 { k + 1 } else { section };
            todo.push((child, Some(i), depth + 1, section));
        }
    }
    deadline.check()?;

    // The height each node needs: its own, or that of its branches. A node
    // stands before its branches in the list, so from the end.
    for i in (1..nodes.len()).rev() {
        let below: f64 = nodes[i]
            .children
            .iter()
            .map(|&c| nodes[c].span)
            .sum::<f64>()
            + BETWEEN * nodes[i].children.len().saturating_sub(1) as f64;
        nodes[i].span = nodes[i].h.max(below);
    }

    // The branches of the root go to both sides: the first ones to the
    // right, the rest to the left, as even in height as they can be.
    let first = nodes[0].children.clone();
    let spans: Vec<f64> = first.iter().map(|&c| nodes[c].span + BETWEEN).collect();
    let all: f64 = spans.iter().sum();
    let (mut right, mut best, mut sum) = (first.len(), f64::INFINITY, 0.0);
    for (k, span) in spans.iter().enumerate() {
        // With the same balance, more stands on the right.
        sum += span;
        let uneven = (all - 2.0 * sum).abs();
        if uneven <= best {
            (best, right) = (uneven, k + 1);
        }
    }
    for (k, &c) in first.iter().enumerate() {
        nodes[c].side = if k < right { 1.0 } else { -1.0 };
    }

    // From the root outwards: the branches of a node stand under one
    // another beside it, their middle at its middle.
    for i in 0..nodes.len() {
        if i % 64 == 0 {
            deadline.check()?;
        }
        let (x, y, w, side, depth) = (
            nodes[i].x,
            nodes[i].y,
            nodes[i].w,
            nodes[i].side,
            nodes[i].depth,
        );
        let children = nodes[i].children.clone();
        let sides: &[f64] = if depth == 0 { &[1.0, -1.0] } else { &[side] };
        for &to in sides {
            let list: Vec<usize> = children
                .iter()
                .copied()
                .filter(|&c| depth > 0 || nodes[c].side == to)
                .collect();
            let total: f64 = list.iter().map(|&c| nodes[c].span).sum::<f64>()
                + BETWEEN * list.len().saturating_sub(1) as f64;
            let mut top = y - total / 2.0;
            for c in list {
                nodes[c].side = to;
                nodes[c].x = x + to * (w / 2.0 + ACROSS + nodes[c].w / 2.0);
                nodes[c].y = top + nodes[c].span / 2.0;
                top += nodes[c].span + BETWEEN;
            }
        }
    }

    // Mermaid's name for the layout that puts branches all around the root.
    let around = matches!(
        config.get("layout").and_then(Value::as_str),
        Some("radial" | "cose-bilkent")
    ) && nodes.len() <= MOST_AROUND;
    let around = around && {
        // With very many branches the circle gets larger than a picture may
        // be. Then they stay on both sides.
        let before: Vec<(f64, f64)> = nodes.iter().map(|n| (n.x, n.y)).collect();
        let round = all_around(&mut nodes, cfg, deadline)?;
        if !round {
            for (n, at) in nodes.iter_mut().zip(before) {
                (n.x, n.y) = at;
            }
        }
        round
    };

    let mut routes = Vec::new();
    if let Some(grid) = &cfg.grid {
        let mut g = Graph::default();
        for (i, n) in nodes.iter().enumerate() {
            g.nodes.push(layered::Node {
                w: n.w,
                h: n.h,
                ..layered::Node::default()
            });
            if let Some(p) = n.parent {
                g.edges.push(layered::Edge {
                    from: p,
                    to: i,
                    ..layered::Edge::default()
                });
            }
        }
        let names: Vec<String> = nodes.iter().map(|n| name_of(n.node)).collect();
        let ids: Vec<&str> = names.iter().map(String::as_str).collect();
        let placed = grid.layout(&g, &ids, &|p| cfg.fits(p), deadline)?;
        for (n, r) in nodes.iter_mut().zip(&placed.nodes) {
            let c = r.center();
            (n.x, n.y) = (c.x, c.y);
        }
        routes = placed.edges;
    }

    // The lines first, so that the nodes lie on them: thick at the root and
    // thinner further out.
    let mut out = Vec::with_capacity(nodes.len() * 2);
    for (i, n) in nodes.iter().enumerate().skip(1) {
        if i % 64 == 0 {
            deadline.check()?;
        }
        let Some(p) = n.parent.map(|p| &nodes[p]) else {
            continue;
        };
        let from = Point::new(p.x + n.side * p.w / 2.0 * 0.6, p.y);
        let to = Point::new(n.x - n.side * n.w / 2.0 * 0.6, n.y);
        let mid = (from.x + to.x) / 2.0;
        // On a grid the line to a node has the number before the node's.
        let line = if let Some(route) = routes.get(i - 1) {
            line_path(&route.points, cfg.curve)
        } else if around {
            Geom::Line {
                from: Point::new(p.x, p.y),
                to: Point::new(n.x, n.y),
            }
        } else {
            let mut path = PathBuilder::new();
            path.move_to(from.x, from.y);
            path.cubic_to(mid, from.y, mid, to.y, to.x, to.y);
            path.build()
        };
        let ink = n
            .look
            .fill
            .filter(|f| f.alpha() > 0.5)
            .unwrap_or(theme.line);
        let thick = (10.5 - 2.5 * n.depth as f64).max(2.0);
        out.push(Item::Group(Group {
            role: Role::Edge,
            from: Some(name_of(p.node)),
            to: Some(name_of(n.node)),
            items: vec![Item::Shape(Shape::new(
                line,
                None,
                Some(Stroke::new(ink, thick)),
            ))],
            ..Group::default()
        }));
    }
    for (i, n) in nodes.iter().enumerate() {
        if i % 64 == 0 {
            deadline.check()?;
        }
        let c = Point::new(n.x, n.y);
        let r = Rect::centered(c, n.w, n.h);
        let mut items = Vec::new();
        let bump = (n.h * 0.12).clamp(3.0, 14.0);
        // So many bumps that each is about as wide as the node is tall.
        let around = ((n.w + n.h) * 2.0 / n.h.max(1.0) * 1.6)
            .round()
            .clamp(8.0, 18.0) as usize;
        let geom = match n.node.shape {
            MindShape::Default => Shape::rect(r, 5.0, None, None).geom,
            MindShape::Square => Shape::rect(r, 0.0, None, None).geom,
            MindShape::Rounded => Shape::rect(r, (n.h / 2.0).min(16.0), None, None).geom,
            MindShape::Circle => Geom::Ellipse {
                center: c,
                rx: n.w / 2.0,
                ry: n.h / 2.0,
            },
            MindShape::Hexagon => {
                let point = n.h / 4.0;
                polygon(vec![
                    Point::new(r.x + point, r.y),
                    Point::new(r.right() - point, r.y),
                    Point::new(r.right(), c.y),
                    Point::new(r.right() - point, r.bottom()),
                    Point::new(r.x + point, r.bottom()),
                    Point::new(r.x, c.y),
                ])
            }
            MindShape::Cloud => cloud(c, n.w / 2.0 - bump, n.h / 2.0 - bump, bump, around),
            MindShape::Bang => bang(c, n.w / 2.0 - bump, n.h / 2.0 - bump, bump, around),
        };
        items.push(n.look.shape(geom));
        if n.node.shape == MindShape::Default
            && n.look.stroke.is_none()
            && let Some(fill) = n.look.fill
        {
            // The line under a plain node.
            let under: Color = if theme.dark {
                fill.lighten(18.0)
            } else {
                fill.darken(18.0)
            };
            items.push(Item::Shape(Shape::line(
                Point::new(r.x + 4.0, r.bottom() - 1.0),
                Point::new(r.right() - 4.0, r.bottom() - 1.0),
                Stroke::new(under, 2.0),
            )));
        }
        let mut at = c;
        if let Some((icon, w, h)) = &n.icon {
            // Icon and text together stand in the middle.
            let left = c.x - (w + ICON_GAP + n.block.width) / 2.0;
            let r = Rect::new(left, c.y - h / 2.0, *w, *h);
            icon.draw(r, n.look.text, &mut items);
            at.x = left + w + ICON_GAP + n.block.width / 2.0;
        }
        n.block.draw_centered(&mut items, at);
        out.push(Item::Group(Group {
            role: Role::Node,
            id: Some(name_of(n.node)),
            items,
            ..Group::default()
        }));
    }
    Ok(out)
}

/// Puts the branches of every node on rays from the root. Each has a share of
/// the circle as large as what is on it, and the branches of one node are all
/// as far out as it takes for nothing to lie on anything else. Says whether
/// all that fits into a picture of size `most`.
fn all_around(nodes: &mut [Placed], cfg: &Config, deadline: &Deadline) -> Result<bool> {
    let most = cfg.max_dimension;
    use std::f64::consts::{PI, TAU};
    const WIDER: f64 = 1.7;
    let size = |n: &Placed| n.w.hypot(n.h) * 0.5 + n.h * 0.5 + BETWEEN;
    let mut weight: Vec<f64> = nodes.iter().map(size).collect();
    for i in (1..nodes.len()).rev() {
        let below: f64 = nodes[i].children.iter().map(|&c| weight[c]).sum();
        weight[i] = weight[i].max(below);
    }
    (nodes[0].x, nodes[0].y) = (0.0, 0.0);
    // For every node the middle of its part of the circle, how much that is,
    // and how far out it stands.
    let mut part = vec![(0.0, TAU, 0.0); nodes.len()];
    let mut done = vec![0];
    let mut at = 0;
    while at < done.len() {
        deadline.check()?;
        let i = done[at];
        at += 1;
        let children = nodes[i].children.clone();
        if children.is_empty() {
            continue;
        }
        let (middle, share, out) = part[i];
        // What stands further out stays on its side of the root.
        let share = if i == 0 { share } else { share.min(PI * 0.8) };
        let all: f64 = children.iter().map(|&c| weight[c]).sum();
        let mut angle = match (i, children.len()) {
            // One or two stand beside the root, more start at the top.
            (0, 1 | 2) => -share * weight[children[0]] / all / 2.0,
            (0, _) => -PI / 2.0,
            _ => middle - share / 2.0,
        };
        for &c in &children {
            let own = share * weight[c] / all;
            part[c] = (angle + own / 2.0, own, 0.0);
            angle += own;
        }
        let angles: Vec<f64> = part.iter().map(|p| p.0).collect();
        let place = |nodes: &[Placed], c: usize, far: f64| {
            let (sin, cos) = angles[c].sin_cos();
            let (w, h) = (nodes[c].w + BETWEEN, nodes[c].h + BETWEEN);
            // Texts are wider than high: so is the whole.
            Rect::centered(Point::new(cos * far * WIDER, sin * far), w, h)
        };
        let meet = |a: &Rect, b: &Rect| {
            a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
        };
        let boxes: Vec<(usize, Rect)> = (done.iter())
            .map(|&k| {
                let n = &nodes[k];
                (k, Rect::centered(Point::new(n.x, n.y), n.w, n.h))
            })
            .collect();
        let start = Point::new(nodes[i].x, nodes[i].y);
        let free = |far: f64| {
            let own: Vec<Rect> = children.iter().map(|&c| place(nodes, c, far)).collect();
            own.iter().enumerate().all(|(k, r)| {
                let c = r.center();
                own[k + 1..].iter().all(|o| !meet(r, o))
                    && (boxes.iter()).all(|(b, o)| {
                        !meet(r, o)
                            // Nor may lines run through nodes.
                            && (*b == i || !crosses(start, c, o))
                            && nodes[*b].parent.is_none_or(|p| {
                                !crosses(
                                    Point::new(nodes[p].x, nodes[p].y),
                                    Point::new(nodes[*b].x, nodes[*b].y),
                                    r,
                                )
                            })
                    })
                    && (own.iter().enumerate()).all(|(j, o)| j == k || !crosses(start, c, o))
            })
        };
        let mut far = out + ACROSS / 2.0;
        while far < most && !free(far) {
            far += (far * 0.02).max(4.0);
        }
        // A little of the line should be seen.
        far += ACROSS / 2.0;
        while far < most && !free(far) {
            deadline.check()?;
            far += (far * 0.02).max(4.0);
        }
        if far >= most {
            return Ok(false);
        }
        for &c in &children {
            let p = place(nodes, c, far).center();
            (nodes[c].x, nodes[c].y) = (p.x, p.y);
            part[c].2 = far;
        }
        done.extend(children);
    }
    let reach = |size: &dyn Fn(&Placed) -> (f64, f64)| {
        let ends = nodes
            .iter()
            .map(size)
            .map(|(at, s)| (at - s / 2.0, at + s / 2.0));
        let (lo, hi) = ends.fold((0.0f64, 0.0f64), |a, e| (a.0.min(e.0), a.1.max(e.1)));
        hi - lo
    };
    let room = 400.0f64.min(most / 4.0);
    let wide = reach(&|n| (n.x, n.w)) + room;
    let high = reach(&|n| (n.y, n.h)) + room;
    // A PNG usually has two pixels for one unit each way.
    Ok(wide.max(high) <= most && wide * high * 4.0 <= cfg.max_pixels)
}
