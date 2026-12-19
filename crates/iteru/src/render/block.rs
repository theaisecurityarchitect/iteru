//! Draws block diagrams: a grid whose columns are equally wide, with grids
//! inside its groups.

use std::collections::HashMap;

use serde_json::{Map, Value};

use super::draw::{Look, clip_end, clip_start, crosses, point_along, polygon, rect_points};
use super::flowchart::{draw_node, edge_items, edge_look, node_size};
use super::shapes::{shows_text, text_at};
use crate::error::Result;
use crate::geom::{Point, Rect};
use crate::layout::grid;
use crate::layout::layered::{self, Dir, Graph, Route};
use crate::limits::Deadline;
use crate::model::{Block, BlockSide, BlockType, Blocks, Edge, EdgeLine, Style};
use crate::scene::{Group, Item, Role, Shape};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::{Config, Curve, num};

/// The room between a text and the outline around it.
const PAD: f64 = 12.0;
/// How far the head of an arrow reaches.
const HEAD: f64 = 14.0;
/// The gap between blocks that lines have to pass.
const PASS: f64 = 40.0;

/// A block that has been measured.
struct Cell<'a> {
    block: &'a Block,
    look: Look,
    text: TextBlock,
    /// The size it needs.
    w: f64,
    h: f64,
    grid: Grid,
}

/// The blocks of a group in their columns.
#[derive(Default)]
struct Grid {
    cells: Vec<usize>,
    /// For each of them: row, column, columns it spans.
    at: Vec<(usize, usize, usize)>,
    cols: usize,
    col_w: f64,
    row_h: Vec<f64>,
}

impl Grid {
    fn width(&self, gap: f64) -> f64 {
        self.cols as f64 * self.col_w + self.cols.saturating_sub(1) as f64 * gap
    }
    fn height(&self, gap: f64) -> f64 {
        self.row_h.iter().sum::<f64>() + self.row_h.len().saturating_sub(1) as f64 * gap
    }
}

struct Measure<'a, 'c> {
    cells: Vec<Cell<'a>>,
    d: &'a Blocks,
    cfg: &'c Config,
    deadline: &'c Deadline,
    gap: f64,
}

impl<'a> Measure<'a, '_> {
    /// Measures a list of blocks. Groups are nested no deeper than the limit.
    fn grid(&mut self, blocks: &'a [Block], columns: Option<u32>) -> Result<Grid> {
        let mut g = Grid::default();
        let all: usize = blocks.iter().map(|b| b.span as usize).sum();
        g.cols = columns.map_or(all, |c| (c as usize).min(all));
        let (mut row, mut col) = (0, 0);
        for b in blocks {
            self.deadline.check()?;
            let span = (b.span as usize).min(g.cols);
            if col + span > g.cols {
                row += 1;
                col = 0;
            }
            let i = self.cell(b)?;
            let c = &self.cells[i];
            let share = (c.w - (span - 1) as f64 * self.gap) / span as f64;
            g.col_w = g.col_w.max(share);
            if g.row_h.len() <= row {
                g.row_h.push(0.0);
            }
            g.row_h[row] = g.row_h[row].max(c.h);
            g.cells.push(i);
            g.at.push((row, col, span));
            col += span;
        }
        // A row of empty places is as high as a line of text.
        let least = self.cfg.theme.font_size * 1.5 + PAD;
        for h in &mut g.row_h {
            if *h <= 0.0 {
                *h = least;
            }
        }
        Ok(g)
    }

    fn cell(&mut self, b: &'a Block) -> Result<usize> {
        let theme = &self.cfg.theme;
        let group = b.ty == BlockType::Group;
        let mut style = Style::default();
        if !group && let Some(s) = self.d.classes.get("default") {
            style.apply(s);
        }
        for c in &b.classes {
            if let Some(s) = self.d.classes.get(c) {
                style.apply(s);
            }
        }
        style.apply(&b.style);
        let (fill, line, ink) = if group {
            (theme.cluster_bkg, theme.cluster_border, theme.title)
        } else {
            (theme.main_bkg, theme.node_border, theme.node_text)
        };
        let look = Look::new(fill, line, ink, theme.font_size).with(&style);
        let mut ts = TextStyle::new(look.size, look.text);
        ts.bold = look.bold;
        ts.italic = look.italic;
        let shown = match (b.ty, &b.label) {
            (BlockType::Space, _) | (BlockType::Group, None) => None,
            (_, Some(l)) => Some(l),
            (_, None) => Some(&b.id),
        };
        let text = shown.map_or_else(TextBlock::default, |t| {
            TextBlock::layout(
                &RichText::parse(t, b.markdown),
                &ts,
                Some(self.cfg.wrapping_width),
            )
        });
        let line_h = ts.size * ts.line_height;
        let mut grid = Grid::default();
        let (w, h) = match b.ty {
            BlockType::Space => (0.0, 0.0),
            BlockType::Block => node_size(b.shape, text.width, text.height.max(line_h), PAD),
            BlockType::Arrow => {
                let (x, y) = heads(b);
                // Heads on one axis only are broader than the box.
                let flare = |other: f64| if other > 0.0 { 0.0 } else { PAD };
                (
                    (text.width + PAD + flare(x) + HEAD * x).max(48.0),
                    text.height.max(line_h) + PAD / 2.0 + flare(y) + HEAD * y,
                )
            }
            BlockType::Group => {
                grid = self.grid(&b.blocks, b.columns)?;
                let w = grid.width(self.gap).max(text.width).max(20.0);
                let h = grid.height(self.gap).max(20.0) + title_room(&text);
                (w + 2.0 * self.gap, h + 2.0 * self.gap)
            }
        };
        self.cells.push(Cell {
            block: b,
            look,
            text,
            w,
            h,
            grid,
        });
        Ok(self.cells.len() - 1)
    }
}

/// The height the title of a group takes.
fn title_room(text: &TextBlock) -> f64 {
    if text.is_empty() {
        0.0
    } else {
        text.height + 4.0
    }
}

/// How many heads an arrow has sideways, and how many up and down.
fn heads(b: &Block) -> (f64, f64) {
    let has = |s: BlockSide| f64::from(u8::from(b.arrows.contains(&s)));
    (
        has(BlockSide::Left) + has(BlockSide::Right),
        has(BlockSide::Up) + has(BlockSide::Down),
    )
}

/// The outline of a block arrow in its place, and where its text goes.
fn arrow(b: &Block, r: &Rect) -> (Vec<Point>, Point) {
    let has = |s: BlockSide| b.arrows.contains(&s);
    let (x, y) = heads(b);
    let reach = |s: BlockSide| if has(s) { HEAD } else { 0.0 };
    // The box the text stands in.
    let mut x0 = r.x + reach(BlockSide::Left);
    let mut x1 = r.right() - reach(BlockSide::Right);
    let mut y0 = r.y + reach(BlockSide::Up);
    let mut y1 = r.bottom() - reach(BlockSide::Down);
    // With heads on one axis only, the heads are broader than the box.
    // Otherwise they stand in the middle of their sides on short necks.
    let cross = x > 0.0 && y > 0.0;
    if !cross {
        if x > 0.0 {
            y0 += PAD / 2.0;
            y1 -= PAD / 2.0;
        } else {
            x0 += PAD / 2.0;
            x1 -= PAD / 2.0;
        }
    }
    let mid = Point::new((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let mut pts = Vec::new();
    // One side of the box: from corner `a` to corner `b`, with `out` the
    // direction away from the box.
    let mut side = |s: BlockSide, a: Point, b: Point, out: Point| {
        pts.push(a);
        if has(s) {
            let len = a.dist(b);
            let m = a.lerp(b, 0.5);
            let d = Point::new((b.x - a.x) / len.max(1e-9), (b.y - a.y) / len.max(1e-9));
            let at = |along: f64, away: f64| {
                Point::new(
                    m.x + d.x * along + out.x * away,
                    m.y + d.y * along + out.y * away,
                )
            };
            let tip = at(0.0, HEAD);
            if cross {
                let half = (len / 2.0).min(11.0);
                let neck = HEAD * 0.35;
                pts.extend([
                    at(-half / 2.0, 0.0),
                    at(-half / 2.0, neck),
                    at(-half, neck),
                    tip,
                    at(half, neck),
                    at(half / 2.0, neck),
                    at(half / 2.0, 0.0),
                ]);
            } else {
                let half = len / 2.0 + PAD / 2.0;
                pts.extend([at(-half, 0.0), tip, at(half, 0.0)]);
            }
        }
    };
    let (tl, tr) = (Point::new(x0, y0), Point::new(x1, y0));
    let (br, bl) = (Point::new(x1, y1), Point::new(x0, y1));
    side(BlockSide::Up, tl, tr, Point::new(0.0, -1.0));
    side(BlockSide::Right, tr, br, Point::new(1.0, 0.0));
    side(BlockSide::Down, br, bl, Point::new(0.0, 1.0));
    side(BlockSide::Left, bl, tl, Point::new(-1.0, 0.0));
    (pts, mid)
}

struct Canvas<'a> {
    cells: Vec<Cell<'a>>,
    gap: f64,
    out: Vec<Item>,
    /// The outline of every block with a name.
    hulls: HashMap<&'a str, Vec<Point>>,
    /// Every block that is drawn, as a node of a graph: the group it is in,
    /// the size of its title, and its box.
    nodes: Vec<layered::Node>,
    boxes: Vec<Rect>,
    /// The node of every block with a name.
    names: HashMap<&'a str, usize>,
}

impl<'a> Canvas<'a> {
    /// Draws the blocks of a grid into a place at least as large as it needs.
    fn grid(&mut self, g: &Grid, r: &Rect, parent: Option<usize>) {
        let (cols, rows) = (g.cols.max(1) as f64, g.row_h.len().max(1) as f64);
        let more_w = ((r.w - g.width(self.gap)) / cols).max(0.0);
        let more_h = ((r.h - g.height(self.gap)) / rows).max(0.0);
        let col_w = g.col_w + more_w;
        let mut tops = Vec::with_capacity(g.row_h.len());
        let mut y = r.y;
        for h in &g.row_h {
            tops.push(y);
            y += h + more_h + self.gap;
        }
        for (&i, &(row, col, span)) in g.cells.iter().zip(&g.at) {
            let place = Rect::new(
                r.x + col as f64 * (col_w + self.gap),
                tops[row],
                span as f64 * col_w + (span - 1) as f64 * self.gap,
                g.row_h[row] + more_h,
            );
            self.cell(i, &place, parent);
        }
    }

    fn cell(&mut self, i: usize, r: &Rect, parent: Option<usize>) {
        let c = &self.cells[i];
        let b = c.block;
        let mut items = Vec::new();
        let mut role = Role::Node;
        let hull = match b.ty {
            BlockType::Space => return,
            BlockType::Block => {
                let hull = draw_node(b.shape, r, &c.look, &mut items);
                if shows_text(b.shape) {
                    let mid = text_at(b.shape, r, c.text.height);
                    c.text.draw_centered(&mut items, mid);
                }
                hull
            }
            BlockType::Arrow => {
                // It grows along its heads, so that it keeps its form.
                let (x, y) = heads(b);
                let w = if y > 0.0 { c.w.min(r.w) } else { r.w };
                let h = if x > 0.0 { c.h.min(r.h) } else { r.h };
                let own = Rect::centered(r.center(), w, h);
                let (pts, mid) = arrow(b, &own);
                items.push(c.look.shape(polygon(pts)));
                c.text.draw_centered(&mut items, mid);
                // Edges end at the box around it: the outline has bays.
                rect_points(&own)
            }
            BlockType::Group => {
                role = Role::Cluster;
                items.push(Item::Shape(Shape::rect(
                    *r,
                    3.0,
                    c.look.fill,
                    c.look.stroke.clone(),
                )));
                c.text.draw_centered(
                    &mut items,
                    Point::new(r.center().x, r.y + self.gap + c.text.height / 2.0),
                );
                rect_points(r)
            }
        };
        let cluster = b.ty == BlockType::Group;
        let of_title = |v: f64| if cluster { v } else { 0.0 };
        let node = self.nodes.len();
        self.boxes.push(bounds(&hull));
        self.nodes.push(layered::Node {
            parent,
            cluster,
            title_w: of_title(c.text.width),
            // The router looks for it right below the frame.
            title_h: of_title(self.gap + c.text.height - 6.0),
            ..layered::Node::default()
        });
        if !b.id.is_empty() {
            self.hulls.insert(&b.id, hull);
            self.names.insert(&b.id, node);
        }
        self.out.push(Item::Group(Group {
            role,
            id: (!b.id.is_empty()).then(|| b.id.clone()),
            items,
            ..Group::default()
        }));
        if b.ty == BlockType::Group {
            let top = title_room(&self.cells[i].text);
            let inner = Rect::new(
                r.x + self.gap,
                r.y + self.gap + top,
                r.w - 2.0 * self.gap,
                r.h - 2.0 * self.gap - top,
            );
            let grid = std::mem::take(&mut self.cells[i].grid);
            self.grid(&grid, &inner, Some(node));
        }
    }
}

/// The box around an outline.
fn bounds(hull: &[Point]) -> Rect {
    let (mut x0, mut y0) = (f64::INFINITY, f64::INFINITY);
    let (mut x1, mut y1) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in hull {
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x);
        y1 = y1.max(p.y);
    }
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

/// Where a line from one box to another runs: straight down or across if
/// the boxes face each other, and from middle to middle if not.
fn course(a: &Rect, b: &Rect) -> (Point, Point) {
    let (mut p, mut q) = (a.center(), b.center());
    let facing = |a0: f64, a1: f64, b0: f64, b1: f64, am: f64, bm: f64| {
        let (lo, hi) = (a0.max(b0), a1.min(b1));
        (hi - lo >= 10.0).then(|| {
            // The middle of the smaller one, if the other reaches there.
            let wish = if a1 - a0 < b1 - b0 { am } else { bm };
            wish.clamp(lo + 5.0, hi - 5.0)
        })
    };
    if a.bottom() <= b.y || b.bottom() <= a.y {
        if let Some(x) = facing(a.x, a.right(), b.x, b.right(), p.x, q.x) {
            (p.x, q.x) = (x, x);
        }
    } else if let Some(y) = facing(a.y, a.bottom(), b.y, b.bottom(), p.y, q.y) {
        (p.y, q.y) = (y, y);
    }
    (p, q)
}

/// The two ends of an edge, the same for both directions.
fn key(e: &Edge) -> (&str, &str) {
    if e.from <= e.to {
        (&e.from, &e.to)
    } else {
        (&e.to, &e.from)
    }
}

fn label_of(label: &str, e: &Edge, ts: &TextStyle, cfg: &Config) -> TextBlock {
    TextBlock::layout(
        &RichText::parse(label, e.markdown),
        ts,
        Some(cfg.wrapping_width),
    )
}

/// Puts all blocks in their places, with a gap between them.
fn arrange<'a>(d: &'a Blocks, cfg: &Config, gap: f64, deadline: &Deadline) -> Result<Canvas<'a>> {
    let mut m = Measure {
        cells: Vec::new(),
        d,
        cfg,
        deadline,
        gap,
    };
    let grid = m.grid(&d.blocks, d.columns)?;
    let mut canvas = Canvas {
        cells: m.cells,
        gap,
        out: Vec::new(),
        hulls: HashMap::new(),
        nodes: Vec::new(),
        boxes: Vec::new(),
        names: HashMap::new(),
    };
    let size = Rect::new(0.0, 0.0, grid.width(gap), grid.height(gap));
    canvas.grid(&grid, &size, None);
    Ok(canvas)
}

impl Canvas<'_> {
    /// The nodes of the ends of an edge between two blocks.
    fn ends(&self, e: &Edge) -> Option<(usize, usize)> {
        let (a, b) = (
            *self.names.get(e.from.as_str())?,
            *self.names.get(e.to.as_str())?,
        );
        (a != b && e.line != EdgeLine::Invisible).then_some((a, b))
    }

    /// Whether a straight line between two blocks runs over a third one.
    fn blocked(&self, d: &Blocks, deadline: &Deadline) -> Result<bool> {
        // Groups come before what is in them.
        let mut last: Vec<usize> = (0..self.nodes.len()).collect();
        for i in (0..self.nodes.len()).rev() {
            if let Some(p) = self.nodes[i].parent {
                last[p] = last[p].max(last[i]);
            }
        }
        let holds = |a: usize, b: usize| a <= b && b <= last[a];
        for e in &d.edges {
            deadline.check()?;
            let Some((a, b)) = self.ends(e) else { continue };
            let (p, q) = course(&self.boxes[a], &self.boxes[b]);
            let over = self.boxes.iter().enumerate().any(|(i, r)| {
                let apart = !holds(i, a) && !holds(i, b) && !holds(a, i) && !holds(b, i);
                let r = Rect::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, r.h - 2.0);
                apart && crosses(p, q, &r)
            });
            if over {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Courses of all lines around the blocks, one for each edge. Those that
    /// are drawn otherwise have no points.
    fn courses(&self, d: &Blocks, cfg: &Config, deadline: &Deadline) -> Result<Vec<Route>> {
        let mut of = Vec::new();
        let mut edges = Vec::new();
        for (i, e) in d.edges.iter().enumerate() {
            let Some((from, to)) = self.ends(e) else {
                continue;
            };
            let ts = TextStyle::new(cfg.theme.font_size, cfg.theme.text);
            let text =
                (e.label.as_ref()).map_or_else(TextBlock::default, |l| label_of(l, e, &ts, cfg));
            let pad = if text.is_empty() { 0.0 } else { 6.0 };
            of.push(i);
            edges.push(layered::Edge {
                from,
                to,
                label_w: text.width + pad,
                label_h: text.height,
                ..layered::Edge::default()
            });
        }
        let g = Graph {
            nodes: self.nodes.clone(),
            edges,
            dir: Dir::Tb,
            node_sep: 0.0,
            rank_sep: 0.0,
            edge_sep: 0.0,
            cluster_pad: 0.0,
            lanes: false,
            max_points: 0,
        };
        let mut out = vec![Route::default(); d.edges.len()];
        for (i, r) in of
            .into_iter()
            .zip(grid::Grid::around(&g, &self.boxes, deadline)?)
        {
            out[i] = r;
        }
        Ok(out)
    }
}

pub(super) fn draw(
    d: &Blocks,
    cfg: &Config,
    config: &Map<String, Value>,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let settings = config.get("block").and_then(Value::as_object);
    let gap = num(settings, "padding", 8.0, 0.0, 200.0);
    let mut canvas = arrange(d, cfg, gap, deadline)?;
    // Lines that would run over other blocks go around them, and then all
    // lines have right angles. They need room between the blocks, unless the
    // diagram says how much there is.
    let around = canvas.blocked(d, deadline)?;
    if around && settings.is_none_or(|s| !s.contains_key("padding")) {
        let texts = d.edges.iter().any(|e| e.label.is_some());
        let pass = if texts { PASS + 12.0 } else { PASS };
        canvas = arrange(d, cfg, pass, deadline)?;
    }
    let around = around && canvas.gap >= 28.0;
    let courses = if around {
        canvas.courses(d, cfg, deadline)?
    } else {
        Vec::new()
    };
    let Canvas { mut out, hulls, .. } = canvas;

    // Lines between the same two blocks stand side by side: how many there
    // are, and how many have been drawn.
    let mut together: HashMap<(&str, &str), (usize, usize, f64)> = HashMap::new();
    for e in &d.edges {
        let t = together.entry(key(e)).or_default();
        t.0 += 1;
        // How far apart: texts need more room than lines.
        t.2 = t.2.max(if e.label.is_some() { 26.0 } else { 14.0 });
    }
    let mut labels = Vec::new();
    for (i, e) in d.edges.iter().enumerate() {
        deadline.check()?;
        let (Some(from), Some(to)) = (hulls.get(e.from.as_str()), hulls.get(e.to.as_str())) else {
            continue;
        };
        let Some((look, thick)) = edge_look(e, &d.edge_style, theme) else {
            continue;
        };
        let Some(stroke) = look.stroke.clone() else {
            continue;
        };
        let (a, b) = (bounds(from), bounds(to));
        let mut pts;
        // How far along its line the text stands.
        let mut along = 0.5;
        let mut place = None;
        let mut curve = Curve::Linear;
        if e.from == e.to {
            // A loop at the right side,
            // near the top, away from the lines that leave in the middle.
            let (x, y) = (a.right(), a.y + (a.h / 8.0).min(6.0));
            let dy = (a.h / 4.0).min(12.0);
            pts = vec![
                Point::new(x, y),
                Point::new(x + 18.0, y),
                Point::new(x + 18.0, y + dy),
                Point::new(x, y + dy),
            ];
        } else if let Some(course) = courses.get(i).filter(|c| c.points.len() > 1) {
            pts = course.points.clone();
            place = course.label;
            curve = Curve::Corners(5);
            clip_start(&mut pts, from);
            clip_end(&mut pts, to);
        } else {
            let (mut p, mut q) = course(&a, &b);
            if let Some((all, done, apart)) = together.get_mut(&key(e)) {
                // The same side for both directions.
                let turn = if e.from <= e.to { 1.0 } else { -1.0 };
                let off = (*done as f64 - (*all as f64 - 1.0) / 2.0) * *apart * turn;
                *done += 1;
                along = *done as f64 / (*all as f64 + 1.0);
                if turn < 0.0 {
                    along = 1.0 - along;
                }
                let len = p.dist(q).max(1e-9);
                let room = a.w.min(a.h).min(b.w).min(b.h) / 2.0 - 3.0;
                let off = off.clamp(-room.max(0.0), room.max(0.0));
                let n = Point::new(-(q.y - p.y) / len * off, (q.x - p.x) / len * off);
                p = Point::new(p.x + n.x, p.y + n.y);
                q = Point::new(q.x + n.x, q.y + n.y);
            }
            pts = vec![p, q];
            clip_start(&mut pts, from);
            clip_end(&mut pts, to);
        }
        if pts.len() < 2 {
            continue;
        }
        let mid = place.unwrap_or_else(|| point_along(&pts, along));
        out.push(Item::Group(Group {
            role: Role::Edge,
            id: e.id.clone(),
            from: Some(e.from.clone()),
            to: Some(e.to.clone()),
            items: edge_items(e, pts, &stroke, thick, curve),
            ..Group::default()
        }));
        if let Some(l) = &e.label {
            let ts = TextStyle::new(theme.font_size, look.text);
            let text = label_of(l, e, &ts, cfg);
            if text.is_empty() {
                continue;
            }
            let mut items = vec![Item::Shape(Shape::rect(
                Rect::centered(mid, text.width + 6.0, text.height),
                0.0,
                Some(theme.label_ground()),
                None,
            ))];
            text.draw_centered(&mut items, mid);
            labels.push(Item::Group(Group {
                role: Role::EdgeLabel,
                from: Some(e.from.clone()),
                to: Some(e.to.clone()),
                items,
                ..Group::default()
            }));
        }
    }
    out.extend(labels);
    Ok(out)
}
