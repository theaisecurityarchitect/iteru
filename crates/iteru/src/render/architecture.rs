//! Draws architecture diagrams. Every group has a grid of its own: the sides
//! of the edges say which of two things stands to the right of or below the
//! other, and the alignments say what stands in one line.

use std::collections::{HashMap, HashSet, VecDeque};

use serde_json::{Map, Value};

use super::draw::{Look, fitted, free_place};
use super::flowchart::edge_items;
use crate::error::Result;
use crate::geom::{Color, Point, Rect};
use crate::icons;
use crate::layout::orthogonal::{Router, Way};
use crate::limits::Deadline;
use crate::model::{ArchAxis, ArchSide, Architecture, Edge};
use crate::scene::{Anchor, Geom, Group, Item, PathBuilder, Role, Shape, Stroke};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::{Config, Curve, num};

fn way(s: ArchSide) -> Way {
    match s {
        ArchSide::Top => Way::Up,
        ArchSide::Bottom => Way::Down,
        ArchSide::Left => Way::Left,
        ArchSide::Right => Way::Right,
    }
}

/// The colour of the pictures.
const BLUE: u32 = 0x087ebf;

/// Draws one of the known pictures or an icon in white, or the name of an unknown one.
pub(super) fn picture(name: Option<&str>, r: &Rect, out: &mut Vec<Item>) {
    let ink = Color::WHITE;
    out.push(Item::Shape(Shape::rect(
        *r,
        r.w * 0.04,
        Some(Color::hex(BLUE)),
        None,
    )));
    // Drawn on a square of 80 and brought to size.
    let k = r.w / 80.0;
    let at = |x: f64, y: f64| Point::new(r.x + x * k, r.y + y * k);
    let pen = || Stroke::new(ink, 2.2 * k);
    let frame = |x: f64, y: f64, w: f64, h: f64, rad: f64| {
        let p = at(x, y);
        Item::Shape(Shape::rect(
            Rect::new(p.x, p.y, w * k, h * k),
            rad * k,
            None,
            Some(pen()),
        ))
    };
    let dot = |x: f64, y: f64, rad: f64| {
        Item::Shape(Shape::new(
            Geom::Ellipse {
                center: at(x, y),
                rx: rad * k,
                ry: rad * k,
            },
            Some(ink),
            None,
        ))
    };
    let ring = |x: f64, y: f64, rx: f64, ry: f64| {
        Item::Shape(Shape::new(
            Geom::Ellipse {
                center: at(x, y),
                rx: rx * k,
                ry: ry * k,
            },
            None,
            Some(pen()),
        ))
    };
    let mut path = |draw: &dyn Fn(&mut PathBuilder)| {
        let mut p = PathBuilder::new();
        draw(&mut p);
        out.push(Item::Shape(Shape::new(p.build(), None, Some(pen()))));
    };
    let own = name.and_then(icons::find_own);
    if let Some(icon) = own.as_ref().filter(|i| i.coloured() && !i.needs_ink()) {
        // A picture with colours of its own needs no ground.
        out.pop();
        icon.draw(*r, ink, out);
        return;
    }
    let within = Rect::centered(r.center(), r.w * 0.65, r.h * 0.65);
    if let Some(icon) = own {
        icon.draw(within, ink, out);
        return;
    }
    match name {
        None | Some("blank") => {}
        Some("cloud") => {
            let c = |p: &mut PathBuilder, a: (f64, f64), b: (f64, f64), e: (f64, f64)| {
                let (a, b, e) = (at(a.0, a.1), at(b.0, b.1), at(e.0, e.1));
                p.cubic_to(a.x, a.y, b.x, b.y, e.x, e.y);
            };
            path(&|p| {
                let s = at(24.0, 56.0);
                p.move_to(s.x, s.y);
                c(p, (11.0, 56.0), (9.0, 39.0), (21.0, 37.0));
                c(p, (20.0, 20.0), (44.0, 16.0), (48.0, 30.0));
                c(p, (58.0, 25.0), (66.0, 33.0), (62.0, 41.0));
                c(p, (71.0, 44.0), (69.0, 56.0), (59.0, 56.0));
                p.close();
            });
        }
        Some("database") => {
            out.push(ring(40.0, 23.0, 19.0, 7.0));
            for y in [34.0, 45.0, 57.0] {
                let mut p = PathBuilder::new();
                let (a, b, c, d) = (
                    at(21.0, y),
                    at(21.0, y + 9.3),
                    at(59.0, y + 9.3),
                    at(59.0, y),
                );
                p.move_to(a.x, a.y);
                p.cubic_to(b.x, b.y, c.x, c.y, d.x, d.y);
                out.push(Item::Shape(Shape::new(p.build(), None, Some(pen()))));
            }
            for x in [21.0, 59.0] {
                out.push(Item::Shape(Shape::line(at(x, 23.0), at(x, 57.0), pen())));
            }
        }
        Some("server") => {
            for y in [16.0, 33.0, 50.0] {
                out.push(frame(18.0, y, 44.0, 14.0, 2.0));
                out.push(dot(25.0, y + 7.0, 1.8));
                out.push(dot(31.0, y + 7.0, 1.8));
                out.push(Item::Shape(Shape::line(
                    at(42.0, y + 7.0),
                    at(56.0, y + 7.0),
                    pen(),
                )));
            }
        }
        Some("disk") => {
            out.push(frame(22.0, 14.0, 36.0, 52.0, 3.0));
            out.push(ring(40.0, 35.0, 13.0, 13.0));
            out.push(dot(40.0, 35.0, 3.0));
            out.push(Item::Shape(Shape::line(
                at(30.0, 57.0),
                at(38.0, 46.0),
                pen(),
            )));
            out.push(dot(30.0, 57.0, 2.2));
        }
        Some("internet") => {
            out.push(ring(40.0, 40.0, 24.0, 24.0));
            out.push(ring(40.0, 40.0, 10.0, 24.0));
            for (y, half) in [(28.0, 20.8), (40.0, 24.0), (52.0, 20.8)] {
                out.push(Item::Shape(Shape::line(
                    at(40.0 - half, y),
                    at(40.0 + half, y),
                    pen(),
                )));
            }
        }
        Some(other) => {
            // `pack:name`: the name alone, with its words on lines.
            if let Some(icon) = icons::find(other) {
                icon.draw(within, ink, out);
                return;
            }
            let short = other.rsplit(':').next().unwrap_or(other).replace('-', " ");
            let text = fitted(&short, 14.0 * k, ink, r.w - 8.0 * k, r.h - 8.0 * k);
            text.draw_centered(out, r.center());
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Thing {
    Service(usize),
    Junction(usize),
    Group(usize),
}

/// Anything that has a place, once it is measured.
struct Part {
    thing: Thing,
    parent: Option<usize>,
    /// Width and height.
    w: f64,
    h: f64,
    /// Which point of it stands on the lines of the grid.
    ax: f64,
    ay: f64,
    /// Where it lies in its parent, and at last in the picture.
    x: f64,
    y: f64,
    text: TextBlock,
    children: Vec<usize>,
}

/// An edge as seen in one group: between two parts right inside it.
#[derive(Clone, Copy)]
struct Link {
    a: usize,
    b: usize,
    out: Way,
    into: Way,
    edge: usize,
}

struct Plan<'a> {
    d: &'a Architecture,
    parts: Vec<Part>,
    links: HashMap<Option<usize>, Vec<Link>>,
    aligns: HashMap<Option<usize>, Vec<(ArchAxis, Vec<usize>)>>,
    ends: Vec<(usize, usize)>,
    icon: f64,
    pad: f64,
    gap_x: f64,
    gap_y: f64,
}

type Cell = (i64, i64);

/// The free cell nearest to a wish, along one axis.
fn free(taken: &HashSet<Cell>, wish: Cell, along: Cell) -> Cell {
    for k in 0.. {
        for s in [k, -k] {
            let c = (wish.0 + along.0 * s, wish.1 + along.1 * s);
            if !taken.contains(&c) {
                return c;
            }
        }
    }
    wish
}

fn cell_step(w: Way) -> Cell {
    match w {
        Way::Up => (0, -1),
        Way::Down => (0, 1),
        Way::Left => (-1, 0),
        Way::Right => (1, 0),
    }
}

impl Plan<'_> {
    /// Where a part stands on its group's grid.
    fn cells(&self, group: Option<usize>, children: &[usize]) -> HashMap<usize, Cell> {
        let none = Vec::new();
        let links = self.links.get(&group).unwrap_or(&none);
        let no_aligns = Vec::new();
        let aligns = self.aligns.get(&group).unwrap_or(&no_aligns);
        // The neighbours of each part: which, and the step to it.
        let mut next: HashMap<usize, Vec<(usize, Way, Way)>> = HashMap::new();
        for l in links {
            next.entry(l.a).or_default().push((l.b, l.out, l.into));
            next.entry(l.b).or_default().push((l.a, l.into, l.out));
        }
        let mut rows: HashMap<usize, Vec<usize>> = HashMap::new();
        for (i, (_, members)) in aligns.iter().enumerate() {
            for m in members {
                rows.entry(*m).or_default().push(i);
            }
        }
        let mut done: HashMap<usize, Cell> = HashMap::new();
        let mut shift = 0;
        let mut loose = Vec::new();
        for &first in children {
            if done.contains_key(&first) {
                continue;
            }
            if !next.contains_key(&first) && !rows.contains_key(&first) {
                loose.push(first);
                continue;
            }
            let mut at: HashMap<usize, Cell> = HashMap::new();
            let mut taken: HashSet<Cell> = HashSet::new();
            let mut queue = VecDeque::new();
            // Puts a part, and with it everything it is aligned with.
            let put = |p: usize,
                       wish: Cell,
                       along: Cell,
                       at: &mut HashMap<usize, Cell>,
                       taken: &mut HashSet<Cell>,
                       queue: &mut VecDeque<usize>| {
                let mut todo = vec![(p, wish, along)];
                while let Some((p, mut wish, along)) = todo.pop() {
                    if at.contains_key(&p) {
                        continue;
                    }
                    let mine = rows.get(&p).map_or(&[][..], Vec::as_slice);
                    // The first of a line to be placed stands so that the
                    // line has its middle where it was wished for.
                    for &i in mine {
                        let (axis, m) = &aligns[i];
                        let k = m.iter().position(|q| *q == p).unwrap_or(0) as i64;
                        let mid = (m.len() as i64 - 1) / 2;
                        let alone = m.iter().all(|q| !at.contains_key(q));
                        let same = match axis {
                            ArchAxis::Row => along.0 != 0,
                            ArchAxis::Column => along.1 != 0,
                        };
                        if alone && same {
                            wish.0 += along.0.abs() * (k - mid);
                            wish.1 += along.1.abs() * (k - mid);
                        }
                    }
                    let c = free(taken, wish, along);
                    at.insert(p, c);
                    taken.insert(c);
                    queue.push_back(p);
                    for &i in mine {
                        let (axis, m) = &aligns[i];
                        let step = match axis {
                            ArchAxis::Row => (1, 0),
                            ArchAxis::Column => (0, 1),
                        };
                        let k = m.iter().position(|q| *q == p).unwrap_or(0) as i64;
                        for (j, q) in m.iter().enumerate().rev() {
                            let by = j as i64 - k;
                            todo.push((*q, (c.0 + step.0 * by, c.1 + step.1 * by), step));
                        }
                    }
                }
            };
            put(first, (0, 0), (0, 0), &mut at, &mut taken, &mut queue);
            while let Some(p) = queue.pop_front() {
                let here = at[&p];
                let Some(list) = next.get(&p) else { continue };
                // Those that leave by the same side fan out around it.
                let mut groups: Vec<((Way, Way), Vec<usize>)> = Vec::new();
                for &(q, out, into) in list {
                    if at.contains_key(&q) {
                        continue;
                    }
                    match groups.iter_mut().find(|(k, _)| *k == (out, into)) {
                        Some((_, v)) if !v.contains(&q) => v.push(q),
                        Some(_) => {}
                        None => groups.push(((out, into), vec![q])),
                    }
                }
                for ((out, into), list) in groups {
                    let mut step = cell_step(out);
                    let mut along = if out.level() { (0, 1) } else { (1, 0) };
                    if out == into {
                        // Both leave the same way: one above the other.
                        step = along;
                    } else if out.level() != into.level() {
                        let s = cell_step(into);
                        step = (step.0 - s.0, step.1 - s.1);
                        along = cell_step(out);
                    }
                    let fan = (list.len() as i64 - 1) / 2;
                    for (k, q) in list.into_iter().enumerate() {
                        // What is aligned finds its own middle.
                        let straight = out.level() == into.level() && out != into;
                        let by = if straight && !rows.contains_key(&q) {
                            k as i64 - fan
                        } else {
                            0
                        };
                        let wish = (
                            here.0 + step.0 + along.0 * by,
                            here.1 + step.1 + along.1 * by,
                        );
                        put(q, wish, along, &mut at, &mut taken, &mut queue);
                    }
                }
            }
            // What hangs together stands beside what came before.
            let left = at.values().map(|c| c.0).min().unwrap_or(0);
            let right = at.values().map(|c| c.0).max().unwrap_or(0);
            for (p, c) in at {
                done.insert(p, (c.0 - left + shift, c.1));
            }
            shift += right - left + 1;
        }
        // What has no edge fills a block of its own.
        let wide = (loose.len() as f64).sqrt().ceil().max(1.0) as i64;
        for (k, p) in loose.into_iter().enumerate() {
            let k = k as i64;
            done.insert(p, (shift + k % wide, k / wide));
        }
        done
    }

    /// Places what is in a group and returns the size of it all.
    fn arrange(&mut self, group: Option<usize>, children: &[usize]) -> (f64, f64) {
        let cells = self.cells(group, children);
        // A group stands on the grid with the point its first edge uses.
        for l in self.links.get(&group).cloned().unwrap_or_default() {
            let (p, q) = self.ends[l.edge];
            for (part, leaf, way) in [(l.a, p, l.out), (l.b, q, l.into)] {
                if part == leaf || self.parts[part].ax >= 0.0 && self.parts[part].ay >= 0.0 {
                    continue;
                }
                let at = self.port(leaf, way, Some(part));
                let me = &mut self.parts[part];
                if way.level() && me.ay < 0.0 {
                    me.ay = at.y;
                } else if !way.level() && me.ax < 0.0 {
                    me.ax = at.x;
                }
            }
        }
        for &c in children {
            let p = &mut self.parts[c];
            if p.ax < 0.0 {
                p.ax = p.w / 2.0;
            }
            if p.ay < 0.0 {
                p.ay = p.h / 2.0;
            }
        }
        // The lines of the grid, each as broad as what stands on it.
        let line = |key: fn(&Cell) -> i64| {
            let mut v: Vec<i64> = cells.values().map(key).collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        let (xs, ys) = (line(|c| c.0), line(|c| c.1));
        let mut col = vec![(0.0f64, 0.0f64); xs.len()];
        let mut row = vec![(0.0f64, 0.0f64); ys.len()];
        let find = |v: &[i64], a: i64| v.binary_search(&a).unwrap_or(0);
        for (p, c) in &cells {
            let q = &self.parts[*p];
            let (i, j) = (find(&xs, c.0), find(&ys, c.1));
            col[i] = (col[i].0.max(q.ax), col[i].1.max(q.w - q.ax));
            row[j] = (row[j].0.max(q.ay), row[j].1.max(q.h - q.ay));
        }
        let sums = |v: &[(f64, f64)], gap: f64| {
            let mut at = 0.0;
            let mut out = Vec::with_capacity(v.len());
            for (a, b) in v {
                out.push(at + a);
                at += a + b + gap;
            }
            (out, (at - gap).max(0.0))
        };
        let (cx, w) = sums(&col, self.gap_x);
        let (cy, h) = sums(&row, self.gap_y);
        for (p, c) in &cells {
            let (i, j) = (find(&xs, c.0), find(&ys, c.1));
            let q = &mut self.parts[*p];
            q.x = cx[i] - q.ax;
            q.y = cy[j] - q.ay;
        }
        (w, h)
    }

    /// Where an edge meets a part, measured in `frame`, or in the picture.
    fn port(&self, leaf: usize, way: Way, frame: Option<usize>) -> Point {
        let p = &self.parts[leaf];
        let mut at = match p.thing {
            Thing::Service(_) => match way {
                Way::Up => Point::new(p.w / 2.0, 0.0),
                Way::Down => Point::new(p.w / 2.0, p.h),
                Way::Left => Point::new((p.w - self.icon) / 2.0, self.icon / 2.0),
                Way::Right => Point::new((p.w + self.icon) / 2.0, self.icon / 2.0),
            },
            _ => Point::new(p.w / 2.0, p.h / 2.0),
        };
        if frame.is_none() {
            // All places are final by now.
            return Point::new(at.x + p.x, at.y + p.y);
        }
        let mut cur = Some(leaf);
        while cur != frame {
            let Some(c) = cur else { break };
            at.x += self.parts[c].x;
            at.y += self.parts[c].y;
            cur = self.parts[c].parent;
        }
        at
    }

    /// Measures a part and all in it. Groups are nested no deeper than the
    /// limit.
    fn measure(&mut self, i: usize, deadline: &Deadline) -> Result<()> {
        deadline.check()?;
        let children = std::mem::take(&mut self.parts[i].children);
        for &c in &children {
            self.measure(c, deadline)?;
        }
        if matches!(self.parts[i].thing, Thing::Group(_)) {
            let (w, h) = self.arrange(Some(i), &children);
            let top = self.top(i);
            for &c in &children {
                self.parts[c].x += self.pad;
                self.parts[c].y += top;
            }
            let p = &mut self.parts[i];
            let own = p.text.width + 54.0;
            p.w = (w + 2.0 * self.pad).max(own).max(60.0);
            let more = (p.w - w) / 2.0 - self.pad;
            p.h = (h + top + self.pad).max(60.0);
            for &c in &children {
                self.parts[c].x += more;
            }
        }
        self.parts[i].children = children;
        Ok(())
    }

    /// The room above what is in a group.
    fn top(&self, i: usize) -> f64 {
        self.pad + self.parts[i].text.height.max(12.0)
    }
}

pub(super) fn draw(
    d: &Architecture,
    cfg: &Config,
    config: &Map<String, Value>,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let settings = config.get("architecture").and_then(Value::as_object);
    let icon = num(settings, "iconSize", 80.0, 16.0, 400.0);
    let size = num(settings, "fontSize", theme.font_size, 4.0, 100.0);
    let pad = num(settings, "padding", 40.0, 4.0, 400.0);
    let ts = TextStyle::new(size, theme.text);
    let text = |t: Option<&String>, wide: f64| {
        t.map_or_else(TextBlock::default, |t| {
            TextBlock::layout(&RichText::parse(t, false), &ts, Some(wide))
        })
    };

    let mut parts = Vec::new();
    let mut index: HashMap<&str, usize> = HashMap::new();
    let mut add = |thing: Thing, w: f64, h: f64, text: TextBlock| {
        let group = matches!(thing, Thing::Group(_));
        parts.push(Part {
            thing,
            parent: None,
            w,
            h,
            ax: if group { -1.0 } else { w / 2.0 },
            ay: match thing {
                Thing::Service(_) => icon / 2.0,
                Thing::Junction(_) => h / 2.0,
                Thing::Group(_) => -1.0,
            },
            x: 0.0,
            y: 0.0,
            text,
            children: Vec::new(),
        });
    };
    for (i, s) in d.services.iter().enumerate() {
        let t = text(s.label.as_ref(), icon * 1.6);
        let under = if t.is_empty() { 0.0 } else { t.height + 4.0 };
        index.insert(&s.id, i);
        add(Thing::Service(i), t.width.max(icon), icon + under, t);
    }
    let n = d.services.len();
    for (i, j) in d.junctions.iter().enumerate() {
        index.insert(&j.id, n + i);
        add(Thing::Junction(i), 8.0, 8.0, TextBlock::default());
    }
    let n = n + d.junctions.len();
    for (i, g) in d.groups.iter().enumerate() {
        index.insert(&g.id, n + i);
        let t = text(g.label.as_ref(), 400.0);
        add(Thing::Group(i), 0.0, 0.0, t);
    }
    for (i, g) in d.groups.iter().enumerate() {
        for m in &g.members {
            if let Some(&m) = index.get(m.as_str())
                && parts[m].parent.is_none()
            {
                parts[m].parent = Some(n + i);
                parts[n + i].children.push(m);
            }
        }
    }
    let roots: Vec<usize> = (0..parts.len())
        .filter(|&i| parts[i].parent.is_none())
        .collect();
    // An edge is seen in the innermost group that holds both its ends.
    let chain = |mut i: usize| {
        let mut v = vec![i];
        while let Some(p) = parts[i].parent {
            v.push(p);
            i = p;
        }
        v
    };
    let mut links: HashMap<Option<usize>, Vec<Link>> = HashMap::new();
    let mut ends = Vec::with_capacity(d.edges.len());
    let (mut label_w, mut label_h) = (0.0f64, 0.0f64);
    let mut labels = Vec::with_capacity(d.edges.len());
    for (k, e) in d.edges.iter().enumerate() {
        deadline.check()?;
        let a = index.get(e.from.as_str()).copied().unwrap_or(0);
        let b = index.get(e.to.as_str()).copied().unwrap_or(0);
        ends.push((a, b));
        let (mut ca, mut cb) = (chain(a), chain(b));
        while ca.len() > 1 && cb.len() > 1 && ca.last() == cb.last() {
            ca.pop();
            cb.pop();
        }
        let (a, b) = (ca[ca.len() - 1], cb[cb.len() - 1]);
        links.entry(parts[a].parent).or_default().push(Link {
            a,
            b,
            out: way(e.from_side),
            into: way(e.to_side),
            edge: k,
        });
        let t = text(e.label.as_ref(), 160.0);
        if way(e.from_side).level() && way(e.to_side).level() {
            label_w = label_w.max(t.width + 36.0);
        } else {
            label_h = label_h.max(t.height + 36.0);
        }
        labels.push(t);
    }
    let mut aligns: HashMap<Option<usize>, Vec<(ArchAxis, Vec<usize>)>> = HashMap::new();
    for a in &d.align {
        // Those in other groups have a grid of their own.
        let all: Vec<usize> = a
            .members
            .iter()
            .filter_map(|m| index.get(m.as_str()).copied())
            .collect();
        let Some(home) = all.first().map(|i| parts[*i].parent) else {
            continue;
        };
        let here: Vec<usize> = all
            .into_iter()
            .filter(|i| parts[*i].parent == home)
            .collect();
        aligns.entry(home).or_default().push((a.axis, here));
    }
    let mut plan = Plan {
        d,
        parts,
        links,
        aligns,
        ends,
        icon,
        pad,
        gap_x: (icon * 0.9).max(label_w),
        gap_y: (icon * 0.7).max(label_h),
    };
    for &r in &roots {
        plan.measure(r, deadline)?;
    }
    plan.arrange(None, &roots);
    // From places in groups to places in the picture, outer groups first.
    let mut order = roots;
    let mut k = 0;
    while k < order.len() {
        let i = order[k];
        let (x, y) = (plan.parts[i].x, plan.parts[i].y);
        for c in plan.parts[i].children.clone() {
            plan.parts[c].x += x;
            plan.parts[c].y += y;
            order.push(c);
        }
        k += 1;
    }
    let rect = |i: usize| {
        let p = &plan.parts[i];
        Rect::new(p.x, p.y, p.w, p.h)
    };

    let mut out = Vec::new();
    let mut nodes = Vec::new();
    let mut boxes = Vec::new();
    let mut frames = Vec::new();
    for &i in &order {
        let p = &plan.parts[i];
        let r = rect(i);
        let mut items = Vec::new();
        match p.thing {
            Thing::Group(g) => {
                frames.push(r);
                let g = &d.groups[g];
                items.push(Item::Shape(Shape::rect(
                    r,
                    0.0,
                    None,
                    Some(Stroke::new(theme.node_border, 1.5).dashed(&[8.0, 8.0])),
                )));
                let mut x = r.x + 8.0;
                let high = p.text.height.max(24.0);
                if let Some(name) = &g.icon {
                    picture(
                        Some(name),
                        &Rect::new(x, r.y + 8.0 + (high - 24.0) / 2.0, 24.0, 24.0),
                        &mut items,
                    );
                    x += 30.0;
                }
                p.text.draw(
                    &mut items,
                    Point::new(x, r.y + 8.0 + (high - p.text.height) / 2.0),
                    Anchor::Start,
                );
                // Lines keep clear of the heading.
                let wide = x + p.text.width - (r.x + 8.0);
                if wide > 0.0 {
                    boxes.push(Rect::new(r.x + 8.0, r.y + 8.0, wide, high));
                }
                out.push(Item::Group(Group {
                    role: Role::Cluster,
                    id: Some(g.id.clone()),
                    items,
                    ..Group::default()
                }));
                continue;
            }
            Thing::Service(s) => {
                let s = &d.services[s];
                let c = r.center().x;
                picture(
                    s.icon.as_deref(),
                    &Rect::new(c - icon / 2.0, r.y, icon, icon),
                    &mut items,
                );
                p.text
                    .draw(&mut items, Point::new(c, r.y + icon + 4.0), Anchor::Middle);
                boxes.push(Rect::new(c - icon / 2.0, r.y, icon, icon));
                if !p.text.is_empty() {
                    boxes.push(Rect::new(
                        c - p.text.width / 2.0,
                        r.y + icon,
                        p.text.width,
                        r.h - icon,
                    ));
                }
                nodes.push(Item::Group(Group {
                    role: Role::Node,
                    id: Some(s.id.clone()),
                    items,
                    ..Group::default()
                }));
            }
            Thing::Junction(j) => {
                items.push(Item::Shape(Shape::new(
                    Geom::Ellipse {
                        center: r.center(),
                        rx: 3.0,
                        ry: 3.0,
                    },
                    Some(theme.line),
                    None,
                )));
                nodes.push(Item::Group(Group {
                    role: Role::Node,
                    id: Some(plan.d.junctions[j].id.clone()),
                    items,
                    ..Group::default()
                }));
            }
        }
    }
    // What the texts of the edges keep clear of: pictures, names, headings,
    // and the texts before them.
    let mut taken = boxes.clone();
    let mut router = Router::new(boxes).with_frames(frames);
    let mut over = Vec::new();
    // Edges between the same sides of the same two things run side by side.
    let ends_of = |k: usize| {
        let e = &d.edges[k];
        let (a, b) = plan.ends[k];
        let p = (a, e.from_side as u8, e.from_group);
        let q = (b, e.to_side as u8, e.to_group);
        if p <= q { (p, q) } else { (q, p) }
    };
    let mut same: HashMap<_, (usize, usize)> = HashMap::new();
    for k in 0..d.edges.len() {
        same.entry(ends_of(k)).or_default().0 += 1;
    }
    for (k, e) in d.edges.iter().enumerate() {
        deadline.check()?;
        let (a, b) = plan.ends[k];
        let aside = same.get_mut(&ends_of(k)).map_or(0.0, |(all, done)| {
            let gap = (labels[k].height + 6.0).max(14.0);
            let gap = gap.min(icon * 0.8 / (*all - 1).max(1) as f64);
            *done += 1;
            (*done as f64 - (*all as f64 + 1.0) / 2.0) * gap
        });
        let end = |leaf: usize, way: Way, group: bool| {
            let mut at = plan.port(leaf, way, None);
            if matches!(plan.parts[leaf].thing, Thing::Service(_)) {
                if way.level() {
                    at.y += aside;
                } else {
                    at.x += aside;
                }
            }
            if let (true, Some(f)) = (group, plan.parts[leaf].parent) {
                let side = way.side_of(&rect(f));
                if way.level() {
                    at.x = side.x;
                } else {
                    at.y = side.y;
                }
            }
            at
        };
        let (out_way, in_way) = (way(e.from_side), way(e.to_side));
        let p = end(a, out_way, e.from_group);
        let q = end(b, in_way, e.to_group);
        let pts = router.route(p, out_way, q, in_way);
        if pts.len() < 2 {
            continue;
        }
        let look = Look {
            stroke: Some(Stroke::new(theme.line, 2.0)),
            ..Look::new(theme.background, theme.line, theme.text, size)
        };
        let Some(stroke) = look.stroke else { continue };
        let t = &labels[k];
        let mid = free_place(&pts, t.width + 6.0, t.height, &taken);
        let mut as_edge = Edge::new("", "");
        as_edge.arrow_start = e.arrow_start;
        as_edge.arrow_end = e.arrow_end;
        out.push(Item::Group(Group {
            role: Role::Edge,
            from: Some(e.from.clone()),
            to: Some(e.to.clone()),
            items: edge_items(&as_edge, pts, &stroke, false, Curve::Linear),
            ..Group::default()
        }));
        if !t.is_empty() {
            taken.push(Rect::centered(mid, t.width + 6.0, t.height));
            let mut items = vec![Item::Shape(Shape::rect(
                Rect::centered(mid, t.width + 6.0, t.height),
                0.0,
                Some(theme.background.with_alpha(0.9)),
                None,
            ))];
            t.draw_centered(&mut items, mid);
            over.push(Item::Group(Group {
                role: Role::EdgeLabel,
                from: Some(e.from.clone()),
                to: Some(e.to.clone()),
                items,
                ..Group::default()
            }));
        }
    }
    out.extend(nodes);
    out.extend(over);
    Ok(out)
}
