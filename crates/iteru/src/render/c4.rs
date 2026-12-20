//! Draws C4 diagrams.

use std::collections::{BTreeSet, HashMap};

use serde_json::{Map, Value};

use super::draw::{
    Look, arrow_head, clip_end, clip_start, frame_title, ink_on, line_path, polygon, rect_points,
    safe_link, shorten_end, still_on,
};
use super::flowchart::{cylinder_ry, dir_of, draw_node, node_size};
use crate::error::Result;
use crate::geom::{Color, Point, Rect};
use crate::icons;
use crate::layout::grid::Grid;
use crate::layout::layered::{self, Graph, Placed, loop_step, parents};
use crate::limits::{Deadline, Limits};
use crate::model::{C4, C4Class, C4Level, C4Shape, C4Towards, C4Type, Direction, NodeShape, Style};
use crate::scene::{Anchor, Geom, Group, Item, PathBuilder, Role, Shape, Stroke, bounds_of};
use crate::text::{RichText, Span, TextBlock, TextStyle};
use crate::theme::{Config, Curve, num};

const PAD: f64 = 14.0;
/// The size of the figure of a person.
const FIGURE: f64 = 34.0;
/// The radius of round corners.
const ROUND: f64 = 14.0;
/// How much of each side is cut off at the corners of an octagon.
const CUT: f64 = 12.0;

/// Fill and line of an element.
fn colours(ty: C4Type, external: bool) -> (Color, Color) {
    let (fill, line) = match (ty, external) {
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

/// The corners of a box whose corners are cut off.
fn octagon(r: &Rect, cut: f64) -> Vec<Point> {
    let k = cut.min(r.w / 4.0).min(r.h / 4.0);
    let (x, y, right, bottom) = (r.x, r.y, r.right(), r.bottom());
    vec![
        Point::new(x + k, y),
        Point::new(right - k, y),
        Point::new(right, y + k),
        Point::new(right, bottom - k),
        Point::new(right - k, bottom),
        Point::new(x + k, bottom),
        Point::new(x, bottom - k),
        Point::new(x, y + k),
    ]
}

/// Draws an outline and returns where lines are cut at it. `corner` is how
/// round the corners of a plain box are.
fn outline(shape: C4Shape, corner: f64, r: &Rect, look: &Look, out: &mut Vec<Item>) -> Vec<Point> {
    let mut boxed = |radius: f64| {
        let line = look.stroke.clone();
        out.push(Item::Shape(Shape::rect(*r, radius, look.fill, line)));
    };
    match shape {
        C4Shape::Box => {
            boxed(corner);
            rect_points(r)
        }
        C4Shape::Rounded => {
            let radius = ROUND.min(r.w / 4.0).min(r.h / 4.0);
            boxed(radius);
            // The cut that touches the arc.
            octagon(r, radius * 0.586)
        }
        C4Shape::Octagon => {
            let points = octagon(r, CUT);
            out.push(look.shape(polygon(points.clone())));
            points
        }
        C4Shape::Db => draw_node(NodeShape::Cylinder, r, look, out),
        C4Shape::Queue => {
            queue(r, look, out);
            rect_points(r)
        }
    }
}

/// The shadow of an outline: a few pale ones on one another, each smaller
/// than the one before, so that its edge is soft.
fn shadow(shape: C4Shape, corner: f64, r: &Rect, out: &mut Vec<Item>) {
    let look = Look {
        fill: Some(Color::BLACK.with_alpha(0.055)),
        stroke: None,
        ..Look::new(Color::BLACK, Color::BLACK, Color::BLACK, 1.0)
    };
    for more in [3.0, 2.0, 1.0, 0.0, -1.0, -2.0] {
        let more = f64::max(more, -r.w.min(r.h) / 4.0);
        let r = Rect::new(
            r.x + 3.0 - more,
            r.y + 4.0 - more,
            r.w + 2.0 * more,
            r.h + 2.0 * more,
        );
        let mut items = Vec::new();
        outline(shape, corner + more.max(0.0), &r, &look, &mut items);
        // What follows the outline are lines inside of it.
        items.truncate(1);
        out.append(&mut items);
    }
}

/// What the legend shows in front of a text.
#[derive(PartialEq)]
enum Sample {
    Area {
        look: Look,
        shape: C4Shape,
        corner: f64,
        shadow: bool,
    },
    Line(Stroke),
}

/// One line of the legend.
struct Entry {
    sample: Sample,
    icon: Option<String>,
    text: String,
}

/// Collects the lines of the legend, each once.
struct Legend {
    /// Whether everything is explained, or only what has a text for it.
    all: bool,
    /// Whether nothing is.
    none: bool,
    entries: Vec<Entry>,
    classes: BTreeSet<String>,
}

impl Legend {
    fn add(&mut self, sample: Sample, icon: Option<&String>, text: &str) {
        let same = |e: &Entry| e.text == text && e.icon.as_ref() == icon && e.sample == sample;
        if self.none || self.entries.iter().any(same) {
            return;
        }
        self.entries.push(Entry {
            sample,
            icon: icon.cloned(),
            text: text.to_string(),
        });
    }

    /// Adds the classes of a thing that are new. `sample` shows what a class
    /// makes of such a thing.
    fn classes(&mut self, d: &C4, names: &[String], sample: impl Fn(&[String]) -> Sample) {
        for name in names {
            let Some(class) = d.classes.get(name) else {
                continue;
            };
            let Some(text) = class.legend.as_ref().or(self.all.then_some(name)) else {
                continue;
            };
            if self.none || !self.classes.insert(name.clone()) {
                continue;
            }
            let icon = class.legend_icon.as_ref().or(class.icon.as_ref());
            self.add(sample(std::slice::from_ref(name)), icon, text);
        }
    }

    /// Draws the legend below what there is, at its right end.
    fn draw(&self, d: &C4, cfg: &Config, widest: f64, size: f64, out: &mut Vec<Item>) {
        const SAMPLE: (f64, f64) = (34.0, 20.0);
        const GAP: f64 = 8.0;
        if self.entries.is_empty() {
            return;
        }
        let theme = &cfg.theme;
        let ts = TextStyle::new(size * 0.9, theme.text);
        let title = d.legend_title.as_deref().unwrap_or("Legend");
        let title = RichText::parse(title, false);
        let title = TextBlock::layout(&title, &ts.bold(), Some(widest));
        let texts: Vec<TextBlock> = (self.entries.iter())
            .map(|e| TextBlock::layout(&with_icon(e.icon.as_ref(), &e.text), &ts, Some(widest)))
            .collect();
        let around = bounds_of(out).unwrap_or_default();
        let cell = texts.iter().map(|t| t.width).fold(0.0, f64::max) + SAMPLE.0 + GAP;
        let (pad, apart) = (12.0, 20.0);
        // As many side by side as the diagram is wide, but no row with fewer
        // than it needs.
        let room = (around.w - 2.0 * pad + apart) / (cell + apart);
        let columns = (room.floor().max(1.0) as usize).min(texts.len());
        let w = (columns as f64 * (cell + apart) - apart).max(title.width) + 2.0 * pad;
        let rows: Vec<f64> = (texts.chunks(columns))
            .map(|row| row.iter().map(|t| t.height).fold(SAMPLE.1, f64::max) + GAP)
            .collect();
        let h = rows.iter().sum::<f64>() - GAP + title.height + GAP + 2.0 * pad;
        let x = if w > around.w {
            around.x + (around.w - w) / 2.0
        } else {
            around.right() - w
        };
        let frame = Rect::new(x, around.bottom() + 24.0, w, h);
        let mut items = vec![Item::Shape(Shape::rect(
            frame,
            3.0,
            Some(theme.background),
            Some(Stroke::new(theme.line, 1.0)),
        ))];
        let (x, mut y) = (frame.x + pad, frame.y + pad);
        title.draw(&mut items, Point::new(x, y), Anchor::Start);
        y += title.height + GAP;
        let cells = self.entries.iter().zip(&texts).collect::<Vec<_>>();
        for (row, high) in cells.chunks(columns).zip(&rows) {
            let mut x = x;
            let mid = y + (high - GAP) / 2.0;
            for (entry, text) in row {
                let r = Rect::new(x, mid - SAMPLE.1 / 2.0, SAMPLE.0, SAMPLE.1);
                entry.sample.draw(&r, &mut items);
                let at = Point::new(r.right() + GAP, mid - text.height / 2.0);
                text.draw(&mut items, at, Anchor::Start);
                x += cell + apart;
            }
            y += high;
        }
        out.push(Item::Group(Group {
            items,
            ..Group::default()
        }));
    }
}

impl Sample {
    fn draw(&self, r: &Rect, out: &mut Vec<Item>) {
        let thin = |s: &Stroke| Stroke {
            thickness: s.thickness.min(3.0),
            ..s.clone()
        };
        match self {
            Self::Area {
                look,
                shape,
                corner,
                shadow: dark,
            } => {
                // It is small: so are its corners.
                let corner = corner.min(3.0);
                if *dark && look.fill.is_some() {
                    shadow(*shape, corner, r, out);
                }
                let look = Look {
                    stroke: look.stroke.as_ref().map(thin),
                    ..look.clone()
                };
                outline(*shape, corner, r, &look, out);
            }
            Self::Line(stroke) => {
                let stroke = thin(stroke);
                let y = r.center().y;
                let (from, tip) = (Point::new(r.x, y), Point::new(r.right(), y));
                let paint = stroke.paint;
                out.push(Item::Shape(Shape::line(
                    from,
                    Point::new(tip.x - 8.0, y),
                    stroke,
                )));
                out.push(arrow_head(tip, Point::new(1.0, 0.0), 10.0, 5.0, paint));
            }
        }
    }
}

struct Card {
    look: Look,
    blocks: Vec<TextBlock>,
    /// The icon above the texts, or the figure of a person.
    icon: Option<icons::Ready>,
    person: bool,
    shape: C4Shape,
    shadow: bool,
}

impl Card {
    /// How round the corners of a plain box are.
    fn corner(&self) -> f64 {
        if self.person { 5.0 } else { 0.0 }
    }
}

/// Texts under one another, each with the same middle.
fn stack(blocks: &[TextBlock], mid: f64, mut y: f64, out: &mut Vec<Item>) {
    for b in blocks {
        b.draw(out, Point::new(mid, y), Anchor::Middle);
        y += b.height;
    }
}

/// A text with an icon in front of it, if there is one.
fn with_icon(icon: Option<&String>, text: &str) -> RichText {
    let mut t = RichText::parse(text, false);
    if let Some(name) = icon {
        if t.lines.is_empty() {
            t.lines.push(Vec::new());
        }
        if !text.trim().is_empty() {
            let space = Span {
                text: " ".into(),
                ..Span::default()
            };
            t.lines[0].insert(0, space);
        }
        t.lines[0].insert(0, Span::of_icon(name));
    }
    t
}

/// The style of one thing: what its classes say, then what it says itself.
fn styled(d: &C4, classes: &[String], own: &Style) -> Style {
    let mut style = Style::default();
    for class in classes.iter().filter_map(|c| d.classes.get(c)) {
        style.apply(&class.style());
    }
    style.apply(own);
    style
}

/// What the last of the classes that say something about it says.
fn from_classes<'a, T>(
    d: &'a C4,
    classes: &[String],
    what: impl Fn(&'a C4Class) -> Option<T>,
) -> Option<T> {
    (classes.iter().rev())
        .filter_map(|c| d.classes.get(c))
        .find_map(what)
}

/// The outline of a thing with the shape `own`. Only a plain box takes that of
/// its classes.
fn shape_of(d: &C4, classes: &[String], own: C4Shape, boundary: bool) -> C4Shape {
    if own != C4Shape::Box {
        return own;
    }
    from_classes(d, classes, |c| c.shape)
        .filter(|s| !boundary || !matches!(s, C4Shape::Db | C4Shape::Queue))
        .unwrap_or_default()
}

/// Whether a thing throws a shadow.
fn shadowed(d: &C4, classes: &[String], own: Option<bool>) -> bool {
    own.or_else(|| from_classes(d, classes, |c| c.shadow))
        .unwrap_or(false)
}

/// The elements that stand side by side because a relation says that one is
/// on the left or the right of the other. Each list runs from left to right.
/// Only elements of the same boundary can stand like this.
fn side_by_side(d: &C4, g: &Graph, index: &HashMap<&str, usize>) -> Vec<Vec<usize>> {
    let n = d.elements.len();
    let mut after: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut near: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut before = vec![0usize; n];
    for r in &d.relations {
        let (a, b) = match r.towards {
            C4Towards::Right => (&r.from, &r.to),
            C4Towards::Left => (&r.to, &r.from),
            C4Towards::Any | C4Towards::Back => continue,
        };
        let (Some(&a), Some(&b)) = (index.get(a.as_str()), index.get(b.as_str())) else {
            continue;
        };
        if a == b || a >= n || b >= n || g.nodes[a].parent != g.nodes[b].parent {
            continue;
        }
        after[a].push(b);
        before[b] += 1;
        near[a].push(b);
        near[b].push(a);
    }
    let mut rows = Vec::new();
    let mut seen = vec![false; n];
    for first in 0..n {
        if seen[first] || near[first].is_empty() {
            continue;
        }
        seen[first] = true;
        let mut left = BTreeSet::from([first]);
        let mut todo = vec![first];
        while let Some(i) = todo.pop() {
            for &k in &near[i] {
                if !seen[k] {
                    seen[k] = true;
                    left.insert(k);
                    todo.push(k);
                }
            }
        }
        // Those with nothing on their left come first. Where the relations
        // lead in a circle the first one written does.
        let mut ready: BTreeSet<usize> = left.iter().copied().filter(|&i| before[i] == 0).collect();
        let mut row = Vec::with_capacity(left.len());
        while let Some(i) = ready.pop_first().or_else(|| left.first().copied()) {
            left.remove(&i);
            row.push(i);
            for &k in &after[i] {
                before[k] = before[k].saturating_sub(1);
                if before[k] == 0 && left.contains(&k) {
                    ready.insert(k);
                }
            }
        }
        rows.push(row);
    }
    rows
}

/// Lays the graph out with each list of `rows` as one piece, and then puts
/// the elements of the list side by side in it.
fn with_rows(
    g: &Graph,
    rows: &[Vec<usize>],
    more: f64,
    cfg: &Config,
    deadline: &Deadline,
) -> Result<Vec<Rect>> {
    let mut row_of = vec![None; g.nodes.len()];
    for (k, row) in rows.iter().enumerate() {
        for (at, &i) in row.iter().enumerate() {
            row_of[i] = Some((k, at));
        }
    }
    // The room between neighbours: for the texts between them, and for the
    // ways of the left one back to itself.
    let mut gaps: Vec<Vec<f64>> = (rows.iter())
        .map(|row| vec![g.node_sep * more; row.len()])
        .collect();
    for e in &g.edges {
        let (Some(Some((k, a))), Some(Some((l, b)))) = (row_of.get(e.from), row_of.get(e.to))
        else {
            continue;
        };
        if k == l && a.abs_diff(*b) == 1 {
            let gap = &mut gaps[*k][*a.min(b)];
            *gap = gap.max(more * (e.label_w + 44.0));
        }
    }
    for e in g.edges.iter().filter(|e| e.from == e.to) {
        if let Some(Some((k, a))) = row_of.get(e.from) {
            gaps[*k][*a] += loop_step(e.label_w);
        }
    }
    let wide = |k: usize| -> f64 {
        let all: f64 = rows[k]
            .iter()
            .zip(&gaps[k])
            .map(|(&i, gap)| g.nodes[i].w + gap)
            .sum();
        all - gaps[k].last().map_or(0.0, |gap| *gap)
    };
    let mut new = vec![usize::MAX; g.nodes.len()];
    let mut small = Graph {
        nodes: Vec::with_capacity(g.nodes.len()),
        edges: Vec::with_capacity(g.edges.len()),
        rank_sep: g.rank_sep * more,
        ..g.clone()
    };
    for (i, node) in g.nodes.iter().enumerate() {
        let mut node = node.clone();
        if let Some((k, at)) = row_of[i] {
            if at > 0 {
                continue;
            }
            node.w = wide(k);
            node.h = rows[k].iter().map(|&i| g.nodes[i].h).fold(0.0, f64::max);
        }
        new[i] = small.nodes.len();
        small.nodes.push(node);
    }
    for i in 0..g.nodes.len() {
        if let Some((k, at)) = row_of[i]
            && at > 0
        {
            new[i] = new[rows[k][0]];
        }
    }
    for node in &mut small.nodes {
        node.parent = node.parent.map(|p| new[p]);
    }
    for e in &g.edges {
        let mut e = e.clone();
        let inside = matches!((row_of[e.from], row_of[e.to]), (Some(a), Some(b)) if a.0 == b.0);
        if !inside {
            (e.from, e.to) = (new[e.from], new[e.to]);
            small.edges.push(e);
        }
    }
    let placed = cfg.place(&small, &[], deadline)?;
    Ok((0..g.nodes.len())
        .map(|i| {
            let whole = placed.nodes[new[i]];
            let Some((k, at)) = row_of[i] else {
                return whole;
            };
            let x: f64 = (rows[k].iter().zip(&gaps[k]).take(at))
                .map(|(&i, gap)| g.nodes[i].w + gap)
                .sum();
            let (w, h) = (g.nodes[i].w, g.nodes[i].h);
            Rect::new(whole.x + x, whole.y + (whole.h - h) / 2.0, w, h)
        })
        .collect())
}

/// Puts everything in rows in its order: in each boundary first the elements,
/// `columns` in a row, and under them the boundaries in it.
fn in_rows(
    g: &Graph,
    columns: (usize, usize),
    more: f64,
    deadline: &Deadline,
) -> Result<Vec<Rect>> {
    let n = g.nodes.len();
    let parent = parents(g);
    let mut inside: Vec<[Vec<usize>; 2]> = vec![Default::default(); n + 1];
    for i in 0..n {
        inside[parent[i].unwrap_or(n)][usize::from(g.nodes[i].cluster)].push(i);
    }
    let mut order = vec![n];
    let mut at = 0;
    while at < order.len() {
        order.extend(&inside[order[at]][1]);
        at += 1;
    }
    let widest = g.edges.iter().map(|e| e.label_w).fold(0.0, f64::max);
    let gap = more * (widest + 32.0).clamp(g.node_sep, g.node_sep.max(260.0));
    let (down, pad) = (more * g.rank_sep, more * g.cluster_pad);
    let mut size: Vec<(f64, f64)> = g.nodes.iter().map(|d| (d.w, d.h)).collect();
    size.push((0.0, 0.0));
    let mut offset = vec![Point::default(); n];
    for &group in order.iter().rev() {
        deadline.check()?;
        let rows: Vec<&[usize]> = (inside[group][0].chunks(columns.0))
            .chain(inside[group][1].chunks(columns.1))
            .collect();
        let wide = |row: &[usize]| {
            row.iter().map(|&i| size[i].0).sum::<f64>() + gap * (row.len() - 1) as f64
        };
        let mut w = rows.iter().map(|r| wide(r)).fold(0.0, f64::max);
        let mut y = 0.0;
        if group < n {
            let node = &g.nodes[group];
            w = w.max(node.title_w + 16.0).max(40.0);
            y = (6.0 + node.title_h + 14.0).max(pad);
            w += 2.0 * pad;
        }
        for row in &rows {
            let high = row.iter().map(|&i| size[i].1).fold(0.0, f64::max);
            let mut x = (w - wide(row)) / 2.0;
            for &i in *row {
                // Boundaries of one row begin at the same height.
                let spare = if g.nodes[i].cluster {
                    0.0
                } else {
                    high - size[i].1
                };
                offset[i] = Point::new(x, y + spare / 2.0);
                x += size[i].0 + gap;
            }
            y += high + down;
        }
        if !rows.is_empty() {
            y -= down;
        }
        size[group] = (w, if group < n { y + pad } else { y });
    }
    let mut out = vec![Rect::default(); n];
    for &group in &order {
        let from = out
            .get(group)
            .map_or(Point::default(), |r| Point::new(r.x, r.y));
        for &i in inside[group].iter().flatten() {
            let at = Point::new(from.x + offset[i].x, from.y + offset[i].y);
            out[i] = Rect::new(at.x, at.y, size[i].0, size[i].1);
        }
    }
    Ok(out)
}

/// Finds a place for everything, and how the lines bend.
fn arrange(
    d: &C4,
    g: &Graph,
    index: &HashMap<&str, usize>,
    cfg: &Config,
    deadline: &Deadline,
) -> Result<(Placed, Curve)> {
    let in_order = d.columns.is_some() || d.boundary_columns.is_some();
    let rows = if in_order || cfg.grid.is_some() {
        Vec::new()
    } else {
        side_by_side(d, g, index)
    };
    if cfg.grid.is_some() || !in_order && rows.is_empty() {
        return Ok((cfg.place(g, &[index], deadline)?, cfg.line_curve()));
    }
    let columns = |n: Option<u32>, usual: u32| n.unwrap_or(usual).max(1) as usize;
    let columns = (columns(d.columns, 4), columns(d.boundary_columns, 2));
    // The lines go around what has its place. With more room fewer texts lie
    // on something.
    let mut best: Option<(Placed, usize)> = None;
    for more in [1.0, 1.4, 1.9] {
        let nodes = if in_order {
            in_rows(g, columns, more, deadline)?
        } else {
            with_rows(g, &rows, more, cfg, deadline)?
        };
        let (edges, covered) = Grid::around(g, &nodes, deadline)?;
        let placed = Placed {
            width: nodes.iter().map(Rect::right).fold(0.0, f64::max),
            height: nodes.iter().map(Rect::bottom).fold(0.0, f64::max),
            nodes,
            edges,
        };
        if best
            .as_ref()
            .is_none_or(|b| covered < b.1 && cfg.fits(&placed))
        {
            best = Some((placed, covered));
        }
        if best.as_ref().is_some_and(|b| b.1 == 0) || g.nodes.len() > 200 {
            break;
        }
    }
    let placed = best.map(|b| b.0).unwrap_or_default();
    Ok((placed, Curve::Rounded))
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
    // How an element of a kind looks, with a style on it.
    let element_look = |ty: C4Type, external: bool, style: &Style| {
        let (fill, line) = colours(ty, external);
        let side = if external { "external_" } else { "" };
        let kind = ty.as_str();
        let fill = colour(format!("{side}{kind}_bg_color")).unwrap_or(fill);
        let line = colour(format!("{side}{kind}_border_color")).unwrap_or(line);
        let mut look = Look::new(fill, line, Color::WHITE, size).with(style);
        if style.color.is_none() {
            look.text = ink_on(look.fill.unwrap_or(theme.background), Color::WHITE);
        }
        look
    };
    let boundary_look = |deployment: bool, dark: bool, style: &Style| {
        let line = if deployment {
            theme.node_border
        } else {
            theme.line
        };
        let mut look = Look::new(theme.background, line, theme.text, size).with(style);
        // Its own shadow must not shine through a frame.
        if style.fill.is_none() && !dark {
            look.fill = None;
        }
        if !deployment
            && let Some(s) = &mut look.stroke
            && style.stroke.as_ref().is_none_or(|s| s.dash.is_none())
        {
            s.dash = vec![7.0, 7.0];
        }
        look
    };
    let line_look = |style: &Style| {
        Look {
            stroke: Some(Stroke::new(theme.line, 1.2)),
            ..Look::new(theme.background, theme.line, theme.text, size)
        }
        .with(style)
    };
    let mut legend = Legend {
        all: d.legend == Some(true),
        none: d.legend == Some(false),
        entries: Vec::new(),
        classes: BTreeSet::new(),
    };
    if legend.all {
        for e in &d.elements {
            let what = if e.external { "external " } else { "" };
            let sample = Sample::Area {
                look: element_look(e.ty, e.external, &Style::default()),
                shape: C4Shape::Box,
                corner: if e.ty == C4Type::Person { 5.0 } else { 0.0 },
                shadow: false,
            };
            legend.add(sample, None, &format!("{what}{}", e.ty.as_str()));
        }
        for b in &d.boundaries {
            let sample = Sample::Area {
                look: boundary_look(b.deployment, false, &Style::default()),
                shape: C4Shape::Box,
                corner: if b.deployment { 0.0 } else { 3.0 },
                shadow: false,
            };
            let what = ["boundary", "deployment node"][usize::from(b.deployment)];
            legend.add(sample, None, what);
        }
    }
    let mut index: HashMap<&str, usize> = HashMap::new();
    let mut cards = Vec::with_capacity(d.elements.len());
    for (i, e) in d.elements.iter().enumerate() {
        deadline.check()?;
        index.insert(&e.id, i);
        let style = styled(d, &e.classes, &e.style);
        let look = element_look(e.ty, e.external, &style);
        let (kind, person) = (e.ty.as_str(), e.ty == C4Type::Person);
        let shape = shape_of(d, &e.classes, e.shape, false);
        let dark = shadowed(d, &e.classes, e.shadow);
        let icon = (e.icon.as_ref()).or_else(|| from_classes(d, &e.classes, |c| c.icon.as_ref()));
        let corner = if person { 5.0 } else { 0.0 };
        legend.classes(d, &e.classes, |only| Sample::Area {
            look: element_look(e.ty, e.external, &styled(d, only, &Style::default())),
            shape: shape_of(d, only, C4Shape::Box, false),
            corner,
            shadow: shadowed(d, only, None),
        });
        if let Some(text) = &e.legend {
            let sample = Sample::Area {
                look: look.clone(),
                shape,
                corner,
                shadow: dark,
            };
            legend.add(sample, e.legend_icon.as_ref().or(icon), text);
        }
        let mut ts = TextStyle::new(look.size, look.text);
        ts.italic = look.italic;
        ts.bold = look.bold;
        let mut small = ts;
        small.size = look.size * 0.8;
        let what = match shape {
            C4Shape::Db => format!("{kind} db"),
            C4Shape::Queue => format!("{kind} queue"),
            _ => kind.to_string(),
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
        let made_with = (e.technology.as_ref())
            .or_else(|| from_classes(d, &e.classes, |c| c.technology.as_ref()));
        if let Some(t) = made_with {
            let mut slanted = small;
            slanted.italic = true;
            blocks.push(lay(&format!("[{t}]"), &slanted));
        }
        if let Some(t) = &e.description {
            blocks.push(lay(t, &ts));
        }
        let icon = icon.and_then(|name| icons::find(name));
        let high = if person || icon.is_some() {
            FIGURE
        } else {
            0.0
        };
        let tw = blocks.iter().map(|b| b.width).fold(widest * 0.6, f64::max);
        let th = blocks.iter().map(|b| b.height).sum::<f64>() + high;
        let hull = match shape {
            C4Shape::Db => NodeShape::Cylinder,
            _ => NodeShape::Rect,
        };
        let (mut w, h) = node_size(hull, tw, th, PAD);
        if shape == C4Shape::Queue {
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
            icon,
            person,
            shape,
            shadow: dark,
        });
    }
    let n = d.elements.len();
    let mut frames = Vec::with_capacity(d.boundaries.len());
    for (i, b) in d.boundaries.iter().enumerate() {
        deadline.check()?;
        index.insert(&b.id, n + i);
        let style = styled(d, &b.classes, &b.style);
        let dark = shadowed(d, &b.classes, b.shadow);
        let shape = shape_of(d, &b.classes, b.shape, true);
        let look = boundary_look(b.deployment, dark, &style);
        let corner = if b.deployment { 0.0 } else { 3.0 };
        let icon = (b.icon.as_ref()).or_else(|| from_classes(d, &b.classes, |c| c.icon.as_ref()));
        legend.classes(d, &b.classes, |only| {
            let dark = shadowed(d, only, None);
            Sample::Area {
                look: boundary_look(b.deployment, dark, &styled(d, only, &Style::default())),
                shape: shape_of(d, only, C4Shape::Box, true),
                corner,
                shadow: dark,
            }
        });
        if let Some(text) = &b.legend {
            let sample = Sample::Area {
                look: look.clone(),
                shape,
                corner,
                shadow: dark,
            };
            legend.add(sample, b.legend_icon.as_ref().or(icon), text);
        }
        let mut ts = TextStyle::new(look.size, look.text);
        ts.italic = look.italic;
        let mut small = ts;
        small.size = look.size * 0.85;
        let lay = |t: &str, s: &TextStyle| {
            TextBlock::layout(&RichText::parse(t, false), s, Some(widest * 1.5))
        };
        let head = with_icon(icon, b.label.as_deref().unwrap_or(&b.id));
        let mut blocks = vec![TextBlock::layout(&head, &ts.bold(), Some(widest * 1.5))];
        let kind =
            (b.ty.as_ref()).or_else(|| from_classes(d, &b.classes, |c| c.technology.as_ref()));
        if let Some(t) = kind {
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
        frames.push((look, blocks, shape, corner, dark));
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
    let line_sample = |classes: &[String], own: &Style| {
        let look = line_look(&styled(d, classes, own));
        Sample::Line(look.stroke.unwrap_or_else(|| Stroke::new(theme.line, 0.0)))
    };
    let mut labels = Vec::with_capacity(d.relations.len());
    for (i, r) in d.relations.iter().enumerate() {
        deadline.check()?;
        let style = styled(d, &r.classes, &r.style);
        let icon = (r.icon.as_ref()).or_else(|| from_classes(d, &r.classes, |c| c.icon.as_ref()));
        legend.classes(d, &r.classes, |only| line_sample(only, &Style::default()));
        if let Some(text) = &r.legend {
            let sample = line_sample(&r.classes, &r.style);
            legend.add(sample, r.legend_icon.as_ref().or(icon), text);
        }
        let mut ts = TextStyle::new(size * 0.9, style.color.unwrap_or(theme.text));
        let mut label = r.label.clone().unwrap_or_default();
        if d.level == C4Level::Dynamic {
            label = format!("{}: {label}", i + 1);
        }
        let mut blocks = Vec::new();
        if !label.trim().is_empty() || icon.is_some() {
            blocks.push(TextBlock::layout(
                &with_icon(icon, &label),
                &ts,
                Some(widest),
            ));
        }
        let made_with = (r.technology.as_ref())
            .or_else(|| from_classes(d, &r.classes, |c| c.technology.as_ref()));
        if let Some(t) = made_with {
            ts.italic = true;
            blocks.push(TextBlock::layout(
                &RichText::parse(&format!("[{t}]"), false),
                &ts,
                Some(widest),
            ));
        }
        if let Some(t) = &r.description {
            ts.italic = false;
            ts.size *= 0.88;
            blocks.push(TextBlock::layout(
                &RichText::parse(t, false),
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
        labels.push((blocks, w, h, style));
    }
    let (placed, curve) = arrange(d, &g, &index, cfg, deadline)?;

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
    let mut frame_hulls = vec![Vec::new(); d.boundaries.len()];
    for i in order {
        let r = placed.nodes[n + i];
        let (look, blocks, shape, corner, dark) = &frames[i];
        let mut items = Vec::new();
        // What is not filled throws no shadow: it would shine through.
        if *dark && look.fill.is_some() {
            shadow(*shape, *corner, &r, &mut items);
        }
        frame_hulls[i] = outline(*shape, *corner, &r, look, &mut items);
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
        if card.shadow && card.look.fill.is_some() {
            shadow(card.shape, card.corner(), &r, &mut items);
        }
        hulls.push(outline(
            card.shape,
            card.corner(),
            &r,
            &card.look,
            &mut items,
        ));
        let mut c = r.center();
        if card.shape == C4Shape::Db {
            c.y += cylinder_ry(r.w) / 2.0;
        }
        let text_h = card.blocks.iter().map(|b| b.height).sum::<f64>();
        let high = if card.person || card.icon.is_some() {
            FIGURE
        } else {
            0.0
        };
        let mut y = c.y - (text_h + high) / 2.0;
        if let Some(icon) = &card.icon {
            let h = FIGURE - 6.0;
            let w = (h * icon.ratio()).min(r.w);
            icon.draw(
                Rect::new(c.x - w / 2.0, y, w, h),
                card.look.text,
                &mut items,
            );
            y += FIGURE;
        } else if card.person {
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
    hulls.append(&mut frame_hulls);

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
        let [dx, dy] = r.offset.unwrap_or_default();
        let label_at = route
            .label
            .map(|at| if a == b { at } else { still_on(&pts, at) })
            .map(|at| Point::new(at.x + dx, at.y + dy));
        let (blocks, w, h, style) = &labels[i];
        let look = line_look(style);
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
            line_path(&pts, curve),
            None,
            Some(stroke),
        ))];
        items.append(&mut heads);
        out.push(Item::Group(Group {
            role: Role::Edge,
            from: Some(r.from.clone()),
            to: Some(r.to.clone()),
            link: safe_link(r.link.as_ref()),
            items,
            ..Group::default()
        }));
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
    legend.draw(d, cfg, widest, size, &mut out);
    Ok(out)
}
