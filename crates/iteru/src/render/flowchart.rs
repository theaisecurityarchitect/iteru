//! Draws flowcharts.

use std::collections::HashMap;

use super::draw::{
    Look, arrow_head, clip_end, clip_start, cross_head, ellipse_points, frame_title, line_path,
    polygon, rect_points, safe_link, shorten_end, steps, still_on,
};
use super::embed::Inset;
use super::figure::Figure;
use super::shapes::{shows_text, text_at};
use crate::error::Result;
use crate::geom::{Point, Rect};
use crate::layout::layered::{self, Dir, Graph};
use crate::limits::{Deadline, Limits};
use crate::model::{ArrowHead, Direction, Edge, EdgeLine, Flowchart, Motion, NodeShape, Style};
use crate::scene::{Geom, Group, Item, PathBuilder, Role, Shape, Stroke};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::{Config, Curve, Theme};

pub(crate) fn dir_of(d: Direction) -> Dir {
    match d {
        Direction::Tb => Dir::Tb,
        Direction::Bt => Dir::Bt,
        Direction::Lr => Dir::Lr,
        Direction::Rl => Dir::Rl,
    }
}

/// The size of a node of a shape around a text of a size.
pub(super) fn node_size(shape: NodeShape, tw: f64, th: f64, pad: f64) -> (f64, f64) {
    let w = tw + 2.0 * pad;
    let h = th + 2.0 * pad;
    match shape {
        NodeShape::Rect | NodeShape::Rounded => (w, h),
        NodeShape::Stadium => (w + h / 4.0, h),
        NodeShape::Subroutine => (w + 16.0, h),
        NodeShape::Cylinder => {
            let ry = cylinder_ry(w);
            (w, h + 2.0 * ry)
        }
        NodeShape::Circle => {
            let d = (tw + pad).max(th + pad).max(2.0 * pad);
            (d, d)
        }
        // An ellipse around a box is wider and higher by the root of 2.
        NodeShape::Ellipse => (
            (tw + pad) * std::f64::consts::SQRT_2,
            (th + pad) * std::f64::consts::SQRT_2,
        ),
        NodeShape::DoubleCircle => {
            let d = (tw + pad).max(th + pad).max(2.0 * pad) + 10.0;
            (d, d)
        }
        NodeShape::Odd => (w + h / 4.0, h),
        NodeShape::Diamond => {
            let s = tw + th + 2.0 * pad;
            (s, s)
        }
        NodeShape::Hexagon => (w + h / 2.0, h),
        NodeShape::LeanRight
        | NodeShape::LeanLeft
        | NodeShape::Trapezoid
        | NodeShape::InvTrapezoid => (w + h / 2.0, h),
        NodeShape::Text => (tw + pad, th + pad),
        NodeShape::SmallCircle | NodeShape::FilledCircle => (14.0, 14.0),
        NodeShape::FramedCircle => (20.0, 20.0),
        NodeShape::Fork => (70.0, 10.0),
        _ => super::shapes::size(shape, tw, th, pad),
    }
}

pub(super) fn cylinder_ry(w: f64) -> f64 {
    let rx = w / 2.0;
    rx / (2.5 + w / 50.0)
}

/// Draws the outline of a node into `out` and returns a closed shape with
/// straight sides that edges are cut at.
pub(super) fn draw_node(
    shape: NodeShape,
    r: &Rect,
    look: &Look,
    out: &mut Vec<Item>,
) -> Vec<Point> {
    let c = r.center();
    let (x, y, w, h) = (r.x, r.y, r.w, r.h);
    match shape {
        NodeShape::Rect => {
            out.push(Item::Shape(Shape::rect(
                *r,
                0.0,
                look.fill,
                look.stroke.clone(),
            )));
            rect_points(r)
        }
        NodeShape::Rounded => {
            out.push(Item::Shape(Shape::rect(
                *r,
                5.0,
                look.fill,
                look.stroke.clone(),
            )));
            rect_points(r)
        }
        NodeShape::Stadium => {
            out.push(Item::Shape(Shape::rect(
                *r,
                h / 2.0,
                look.fill,
                look.stroke.clone(),
            )));
            // The half-circle ends, as points.
            let rad = h / 2.0;
            let mut pts = Vec::new();
            for i in 0..=12 {
                let a = -std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * f64::from(i) / 12.0;
                pts.push(Point::new(
                    r.right() - rad + rad * a.cos(),
                    c.y + rad * a.sin(),
                ));
            }
            for i in 0..=12 {
                let a = std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * f64::from(i) / 12.0;
                pts.push(Point::new(x + rad + rad * a.cos(), c.y + rad * a.sin()));
            }
            pts
        }
        NodeShape::Subroutine => {
            out.push(Item::Shape(Shape::rect(
                *r,
                0.0,
                look.fill,
                look.stroke.clone(),
            )));
            if let Some(st) = &look.stroke {
                for lx in [x + 8.0, r.right() - 8.0] {
                    out.push(Item::Shape(Shape::line(
                        Point::new(lx, y),
                        Point::new(lx, r.bottom()),
                        st.clone(),
                    )));
                }
            }
            rect_points(r)
        }
        NodeShape::Cylinder => {
            let rx = w / 2.0;
            let ry = cylinder_ry(w);
            let mut pb = PathBuilder::new();
            pb.move_to(x, y + ry)
                .arc_to(rx, ry, false, true, r.right(), y + ry)
                .line_to(r.right(), r.bottom() - ry)
                .arc_to(rx, ry, false, true, x, r.bottom() - ry)
                .close();
            out.push(look.shape(pb.build()));
            let mut lid = PathBuilder::new();
            lid.move_to(x, y + ry)
                .arc_to(rx, ry, false, false, r.right(), y + ry);
            out.push(look.outline(lid.build()));
            let mut pts = Vec::new();
            for i in 0..=12 {
                let a = std::f64::consts::PI + std::f64::consts::PI * f64::from(i) / 12.0;
                pts.push(Point::new(c.x + rx * a.cos(), y + ry + ry * a.sin()));
            }
            for i in 0..=12 {
                let a = std::f64::consts::PI * f64::from(i) / 12.0;
                pts.push(Point::new(
                    c.x + rx * a.cos(),
                    r.bottom() - ry + ry * a.sin(),
                ));
            }
            pts
        }
        NodeShape::Circle | NodeShape::SmallCircle | NodeShape::FilledCircle => {
            let rad = w.min(h) / 2.0;
            let mut l = look.clone();
            if shape != NodeShape::Circle {
                // Start and junction marks are solid in the line colour.
                l.fill = look.stroke.as_ref().map(|s| s.paint);
            }
            out.push(l.shape(Geom::Ellipse {
                center: c,
                rx: rad,
                ry: rad,
            }));
            ellipse_points(c, rad, rad)
        }
        NodeShape::Ellipse => {
            out.push(look.shape(Geom::Ellipse {
                center: c,
                rx: w / 2.0,
                ry: h / 2.0,
            }));
            ellipse_points(c, w / 2.0, h / 2.0)
        }
        NodeShape::DoubleCircle | NodeShape::FramedCircle => {
            let rad = w.min(h) / 2.0;
            let gap = if shape == NodeShape::DoubleCircle {
                5.0
            } else {
                4.0
            };
            out.push(look.shape(Geom::Ellipse {
                center: c,
                rx: rad,
                ry: rad,
            }));
            let mut inner = look.clone();
            if shape == NodeShape::FramedCircle {
                inner.fill = look.stroke.as_ref().map(|s| s.paint);
            }
            out.push(inner.shape(Geom::Ellipse {
                center: c,
                rx: rad - gap,
                ry: rad - gap,
            }));
            ellipse_points(c, rad, rad)
        }
        NodeShape::Diamond => {
            let pts = vec![
                Point::new(c.x, y),
                Point::new(r.right(), c.y),
                Point::new(c.x, r.bottom()),
                Point::new(x, c.y),
            ];
            out.push(look.shape(polygon(pts.clone())));
            pts
        }
        NodeShape::Hexagon => {
            let m = h / 4.0;
            let pts = vec![
                Point::new(x + m, y),
                Point::new(r.right() - m, y),
                Point::new(r.right(), c.y),
                Point::new(r.right() - m, r.bottom()),
                Point::new(x + m, r.bottom()),
                Point::new(x, c.y),
            ];
            out.push(look.shape(polygon(pts.clone())));
            pts
        }
        NodeShape::Odd => {
            let notch = h / 4.0;
            let pts = vec![
                Point::new(x, y),
                Point::new(r.right(), y),
                Point::new(r.right(), r.bottom()),
                Point::new(x, r.bottom()),
                Point::new(x + notch, c.y),
            ];
            out.push(look.shape(polygon(pts.clone())));
            pts
        }
        NodeShape::LeanRight
        | NodeShape::LeanLeft
        | NodeShape::Trapezoid
        | NodeShape::InvTrapezoid => {
            let s = h / 4.0;
            // How far each corner is pulled in: top left, top right, bottom
            // right, bottom left.
            let (tl, tr, br, bl) = match shape {
                NodeShape::LeanRight => (s, 0.0, s, 0.0),
                NodeShape::LeanLeft => (0.0, s, 0.0, s),
                NodeShape::Trapezoid => (s, s, 0.0, 0.0),
                _ => (0.0, 0.0, s, s),
            };
            let pts = vec![
                Point::new(x + tl, y),
                Point::new(r.right() - tr, y),
                Point::new(r.right() - br, r.bottom()),
                Point::new(x + bl, r.bottom()),
            ];
            out.push(look.shape(polygon(pts.clone())));
            pts
        }
        NodeShape::Text => rect_points(r),
        NodeShape::Fork => {
            let mut l = look.clone();
            l.fill = look.stroke.as_ref().map(|s| s.paint);
            out.push(l.shape(Geom::Rect {
                x,
                y,
                width: w,
                height: h,
                radius: 0.0,
            }));
            rect_points(r)
        }
        _ => super::shapes::draw(shape, r, look, out),
    }
}

struct Mark {
    /// How far the line stops before the end point.
    gap: f64,
}

fn mark_of(head: ArrowHead, thick: bool) -> Mark {
    Mark {
        gap: match head {
            ArrowHead::None => 0.0,
            ArrowHead::Arrow => {
                if thick {
                    9.0
                } else {
                    6.0
                }
            }
            ArrowHead::Circle => 10.0,
            ArrowHead::Cross => 0.0,
        },
    }
}

fn draw_mark(
    head: ArrowHead,
    tip: Point,
    dir: Point,
    stroke: &Stroke,
    thick: bool,
    out: &mut Vec<Item>,
) {
    let color = stroke.paint;
    match head {
        ArrowHead::None => {}
        ArrowHead::Arrow => {
            let (len, half) = if thick { (13.0, 6.5) } else { (10.0, 5.0) };
            out.push(arrow_head(tip, dir, len, half, color));
        }
        ArrowHead::Circle => {
            let r = 5.0;
            out.push(Item::Shape(Shape::new(
                Geom::Ellipse {
                    center: Point::new(tip.x - dir.x * r, tip.y - dir.y * r),
                    rx: r,
                    ry: r,
                },
                Some(color),
                None,
            )));
        }
        ArrowHead::Cross => {
            let c = Point::new(tip.x - dir.x * 6.0, tip.y - dir.y * 6.0);
            out.push(cross_head(
                c,
                dir,
                5.5,
                Stroke::new(color, stroke.thickness.max(1.5) + 0.5),
            ));
        }
    }
}

/// How an edge looks, and whether it is thick. Nothing if it is not drawn.
pub(super) fn edge_look(e: &Edge, all: &Style, theme: &Theme) -> Option<(Look, bool)> {
    if e.line == EdgeLine::Invisible {
        return None;
    }
    let mut st = Style::default();
    st.apply(all);
    st.apply(&e.style);
    let thick = e.line == EdgeLine::Thick;
    let mut stroke = Stroke::new(theme.line, if thick { 3.5 } else { 1.5 });
    if e.line == EdgeLine::Dotted {
        stroke.dash = vec![3.0, 3.0];
    }
    let look = Look {
        fill: None,
        stroke: Some(stroke),
        text: theme.text,
        size: theme.font_size,
        bold: false,
        italic: false,
    };
    Some((look.with(&st), thick))
}

/// A line can only be seen to move if it has dashes.
pub(super) fn dashes_for(motion: Option<Motion>, line: &mut Stroke) {
    if motion.is_some() && line.dash.is_empty() {
        line.dash = vec![9.0, 5.0];
    }
}

/// The line of an edge and what is at its ends. `pts` runs from outline to
/// outline and has at least two points.
pub(super) fn edge_items(
    e: &Edge,
    mut pts: Vec<Point>,
    stroke: &Stroke,
    thick: bool,
    curve: Curve,
) -> Vec<Item> {
    let tip_end = pts[pts.len() - 1];
    let dir_end = shorten_end(&mut pts, mark_of(e.arrow_end, thick).gap);
    pts.reverse();
    let tip_start = pts[pts.len() - 1];
    let dir_start = shorten_end(&mut pts, mark_of(e.arrow_start, thick).gap);
    pts.reverse();
    let mut line = stroke.clone();
    dashes_for(e.animation, &mut line);
    let mut items = vec![Item::Shape(Shape::new(
        line_path(&pts, curve),
        None,
        Some(line),
    ))];
    draw_mark(e.arrow_end, tip_end, dir_end, stroke, thick, &mut items);
    draw_mark(
        e.arrow_start,
        tip_start,
        dir_start,
        stroke,
        thick,
        &mut items,
    );
    items
}

/// Draws a flowchart as items anywhere on the plane.
pub(crate) fn draw(
    f: &Flowchart,
    cfg: &Config,
    limits: &Limits,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    draw_as(f, false, cfg, limits, deadline)
}

/// Draws a flowchart whose outermost subgraphs are lanes.
pub(crate) fn draw_lanes(
    f: &Flowchart,
    cfg: &Config,
    limits: &Limits,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    draw_as(f, true, cfg, limits, deadline)
}

fn draw_as(
    f: &Flowchart,
    lanes: bool,
    cfg: &Config,
    limits: &Limits,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let n = f.nodes.len();
    let class_style = |classes: &[String], own: &Style, with_default: bool| -> Style {
        let mut st = Style::default();
        if with_default && let Some(d) = f.classes.get("default") {
            st.apply(d);
        }
        for c in classes {
            if let Some(cs) = f.classes.get(c) {
                st.apply(cs);
            }
        }
        st.apply(own);
        st
    };

    // --- Measure -----------------------------------------------------------
    let mut index: HashMap<&str, usize> = HashMap::new();
    let mut looks = Vec::with_capacity(n);
    let mut blocks = Vec::with_capacity(n);
    let mut insets: Vec<Option<Inset>> = Vec::with_capacity(n);
    let mut figures: Vec<Option<Figure>> = Vec::with_capacity(n);
    let mut g = Graph {
        dir: dir_of(f.direction),
        node_sep: cfg.node_spacing,
        rank_sep: cfg.rank_spacing,
        edge_sep: 20.0,
        cluster_pad: 20.0,
        lanes,
        max_points: limits.max_layout_points,
        ..Graph::default()
    };
    for (i, node) in f.nodes.iter().enumerate() {
        index.insert(&node.id, i);
        let look = Look::new(
            theme.main_bkg,
            theme.node_border,
            theme.node_text,
            theme.font_size,
        )
        .with(&class_style(&node.classes, &node.style, true));
        if let Some(inner) = &node.diagram {
            let title = node.label.as_deref();
            let inset = Inset::new(inner, &node.id, title, &look, cfg, limits, deadline)?;
            g.nodes.push(layered::Node {
                w: inset.w,
                h: inset.h,
                ..layered::Node::default()
            });
            insets.push(Some(inset));
            figures.push(None);
            looks.push(look);
            blocks.push(TextBlock::default());
            continue;
        }
        insets.push(None);
        let figure = Figure::of(node);
        // An icon says enough; only a label that is given stands by it.
        let own = if figure.is_some() {
            ""
        } else {
            node.id.as_str()
        };
        let raw = node.label.as_deref().unwrap_or(own);
        let rich = RichText::parse(raw, node.markdown);
        let mut ts = TextStyle::new(look.size, look.text).growing();
        ts.bold = look.bold;
        ts.italic = look.italic;
        let block = if figure.is_some() || shows_text(node.shape) {
            TextBlock::layout(&rich, &ts, Some(cfg.wrapping_width))
        } else {
            TextBlock::default()
        };
        let (w, h) = match &figure {
            Some(f) => f.size(&block),
            None => node_size(
                node.shape,
                block.width,
                block.height.max(ts.size * ts.line_height),
                cfg.node_padding,
            ),
        };
        figures.push(figure);
        g.nodes.push(layered::Node {
            w,
            h,
            ..layered::Node::default()
        });
        looks.push(look);
        blocks.push(block);
    }
    let mut sub_looks = Vec::with_capacity(f.subgraphs.len());
    let mut sub_blocks = Vec::with_capacity(f.subgraphs.len());
    for (i, s) in f.subgraphs.iter().enumerate() {
        index.insert(&s.id, n + i);
        let look = Look::new(
            theme.cluster_bkg,
            theme.cluster_border,
            theme.title,
            theme.font_size,
        )
        .with(&class_style(&s.classes, &s.style, false));
        let raw = s.label.as_deref().unwrap_or(&s.id);
        let mut ts = TextStyle::new(look.size, look.text).growing();
        ts.bold = look.bold;
        ts.italic = look.italic;
        let block = TextBlock::layout(
            &RichText::parse(raw, s.markdown),
            &ts,
            Some(cfg.wrapping_width.max(200.0)),
        );
        g.nodes.push(layered::Node {
            cluster: true,
            title_w: block.width,
            title_h: block.height,
            dir: s.direction.map(dir_of),
            ..layered::Node::default()
        });
        sub_looks.push(look);
        sub_blocks.push(block);
    }
    for (i, s) in f.subgraphs.iter().enumerate() {
        for m in &s.members {
            if let Some(&mi) = index.get(m.as_str())
                && g.nodes[mi].parent.is_none()
            {
                g.nodes[mi].parent = Some(n + i);
            }
        }
    }
    if lanes {
        // An empty lane keeps its place with a node that is not drawn.
        let full: Vec<bool> = {
            let mut full = vec![false; f.subgraphs.len()];
            for nd in &g.nodes {
                if let Some(i) = nd.parent.and_then(|p| p.checked_sub(n)) {
                    full[i] = true;
                }
            }
            full
        };
        for (i, _) in full.iter().enumerate().filter(|(_, full)| !**full) {
            if g.nodes[n + i].parent.is_none() {
                g.nodes.push(layered::Node {
                    w: 40.0,
                    h: 20.0,
                    parent: Some(n + i),
                    ..layered::Node::default()
                });
            }
        }
    }
    let label_style = TextStyle::new(theme.font_size, theme.text).growing();
    let mut edge_blocks = Vec::with_capacity(f.edges.len());
    for e in &f.edges {
        let block = match &e.label {
            Some(l) => {
                let mut ts = label_style;
                if let Some(c) = e.style.color.or(f.edge_style.color) {
                    ts.color = c;
                }
                TextBlock::layout(
                    &RichText::parse(l, e.markdown),
                    &ts,
                    Some(cfg.wrapping_width),
                )
            }
            None => TextBlock::default(),
        };
        let has = !block.is_empty();
        g.edges.push(layered::Edge {
            from: index.get(e.from.as_str()).copied().unwrap_or(usize::MAX),
            to: index.get(e.to.as_str()).copied().unwrap_or(usize::MAX),
            minlen: e.length,
            weight: 1,
            label_w: if has { block.width + 8.0 } else { 0.0 },
            label_h: if has { block.height + 4.0 } else { 0.0 },
            clear: 0.0,
        });
        edge_blocks.push(block);
    }

    let flow = layered::flows(&g);
    let placed = cfg.place(&g, &[&index], deadline)?;

    // --- Draw: subgraphs, edges, edge labels, nodes --------------------------
    let mut out: Vec<Item> = Vec::new();
    // Outer subgraphs first, so that inner ones lie on top.
    let depth_of = |mut i: usize| {
        let mut d = 0;
        while let Some(p) = g.nodes[i].parent {
            d += 1;
            i = p;
            if d > g.nodes.len() {
                break;
            }
        }
        d
    };
    let mut label_items: Vec<Item> = Vec::new();
    let mut order: Vec<usize> = (0..f.subgraphs.len()).collect();
    order.sort_by_key(|i| depth_of(n + *i));
    for i in order {
        let r = placed.nodes[n + i];
        let look = &sub_looks[i];
        let mut items = vec![Item::Shape(Shape::rect(
            r,
            0.0,
            look.fill,
            look.stroke.clone(),
        ))];
        let (w, h) = (sub_blocks[i].width, sub_blocks[i].height);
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
            |x, out| sub_blocks[i].draw_centered(out, Point::new(x, r.y + 6.0 + h / 2.0)),
        );
        out.push(Item::Group(Group {
            role: Role::Cluster,
            id: Some(f.subgraphs[i].id.clone()),
            link: safe_link(f.subgraphs[i].link.as_ref()),
            tooltip: f.subgraphs[i].tooltip.clone(),
            items,
            ..Group::default()
        }));
    }

    // Outlines of nodes are needed to cut the edges, so nodes are drawn into
    // their own list first.
    let mut node_items: Vec<Item> = Vec::with_capacity(n);
    let mut hulls: Vec<Vec<Point>> = Vec::with_capacity(n + f.subgraphs.len());
    for (i, node) in f.nodes.iter().enumerate() {
        let r = placed.nodes[i];
        let mut items = Vec::new();
        let hull = if let Some(inset) = &mut insets[i] {
            inset.draw(&r, &looks[i], cfg, &mut items);
            rect_points(&r)
        } else if let Some(figure) = &figures[i] {
            figure.draw(&r, &looks[i], &blocks[i], &mut items)
        } else {
            let hull = draw_node(node.shape, &r, &looks[i], &mut items);
            let c = text_at(node.shape, &r, blocks[i].height);
            blocks[i].draw_centered(&mut items, c);
            hull
        };
        node_items.push(Item::Group(Group {
            role: Role::Node,
            id: Some(node.id.clone()),
            link: safe_link(node.link.as_ref()),
            tooltip: node.tooltip.clone(),
            items,
            ..Group::default()
        }));
        hulls.push(hull);
    }
    for i in 0..f.subgraphs.len() {
        hulls.push(rect_points(&placed.nodes[n + i]));
    }

    for (ei, e) in f.edges.iter().enumerate() {
        let route = &placed.edges[ei];
        if e.line == EdgeLine::Invisible || route.points.len() < 2 {
            continue;
        }
        let (Some(&a), Some(&b)) = (index.get(e.from.as_str()), index.get(e.to.as_str())) else {
            continue;
        };
        let Some((look, thick)) = edge_look(e, &f.edge_style, theme) else {
            continue;
        };
        let Some(stroke) = look.stroke else { continue };
        let mut pts = route.points.clone();
        if a != b {
            clip_start(&mut pts, &hulls[a]);
            clip_end(&mut pts, &hulls[b]);
        } else {
            // A loop leaves and enters at the side of the node.
            pts.remove(0);
            pts.pop();
        }
        if pts.len() < 2 {
            continue;
        }
        let label_at = route
            .label
            .map(|at| if a == b { at } else { still_on(&pts, at) });
        let curve = match e.curve {
            Some(c) if cfg.grid.is_none() => Curve::parse(c.as_str()).unwrap_or(cfg.curve),
            _ => cfg.curve,
        };
        if a != b {
            pts = steps(pts, curve, flow.around[a].horizontal());
        }
        let items = edge_items(e, pts, &stroke, thick, curve);
        out.push(Item::Group(Group {
            motion: e.animation,
            role: Role::Edge,
            id: e.id.clone(),
            from: Some(e.from.clone()),
            to: Some(e.to.clone()),
            items,
            ..Group::default()
        }));
        if let (Some(at), false) = (label_at, edge_blocks[ei].is_empty()) {
            let b = &edge_blocks[ei];
            let bg = Rect::centered(at, b.width + 8.0, b.height);
            let mut items = vec![Item::Shape(Shape::rect(
                bg,
                0.0,
                Some(theme.label_ground()),
                None,
            ))];
            b.draw_centered(&mut items, at);
            label_items.push(Item::Group(Group {
                role: Role::EdgeLabel,
                from: Some(e.from.clone()),
                to: Some(e.to.clone()),
                items,
                ..Group::default()
            }));
        }
    }
    out.extend(label_items);
    out.extend(node_items);
    Ok(out)
}
