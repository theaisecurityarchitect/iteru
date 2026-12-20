//! Layout on a grid: every node stands in a row and a column of the group it
//! is in, and lines run around the nodes in level and upright pieces.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::{Map, Value};

use super::layered::{Edge, Graph, LOOP_W, Placed, Route, loop_step, parents};
use super::orthogonal::{Router, Way};
use crate::error::{Error, Problem, Result};
use crate::geom::{Point, Rect};
use crate::limits::Deadline;
use crate::render::draw::crosses;

/// Where something stands in the room it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    /// Left or at the top.
    Start,
    /// In the middle.
    #[default]
    Middle,
    /// Right or at the bottom.
    End,
}

impl Align {
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "left" | "top" => Self::Start,
            "center" => Self::Middle,
            "right" | "bottom" => Self::End,
            _ => return None,
        })
    }

    /// How much of the room that is left lies before it.
    fn share(self) -> f64 {
        match self {
            Self::Start => 0.0,
            Self::Middle => 0.5,
            Self::End => 1.0,
        }
    }
}

/// How lines that cross are told from lines that meet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Hops {
    /// One of them makes a small arc over the other.
    #[default]
    Arc,
    /// One of them leaves a gap for the other.
    Gap,
    /// They just cross.
    Plain,
}

/// The place asked for a node. What is left out is found.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Cell {
    row: Option<i64>,
    column: Option<i64>,
    across: Option<Align>,
    down: Option<Align>,
}

/// The settings of a grid, under Mermaid's names.
#[derive(Debug, Clone, PartialEq)]
pub struct Grid {
    places: HashMap<String, Vec<Cell>>,
    columns: usize,
    row_gap: f64,
    column_gap: f64,
    /// Whether the diagram says nothing about these two, so that they may grow
    /// with what has to pass.
    grows: (bool, bool),
    /// The distance between lines that run side by side, if there is room.
    track: f64,
    cell_gap: f64,
    padding: f64,
    title_gap: f64,
    across: Align,
    down: Align,
    hops: Hops,
}

/// The largest whole number that every program keeps exactly.
const MOST: i64 = (1 << 53) - 1;
/// The radius of the arc at a crossing.
const HOP: f64 = 5.0;
/// With more lines than this, labels only keep clear of nodes and labels.
const MOST_LINES: usize = 400;

/// Reads the place of one node. `say` gets what is wrong with it.
pub(crate) fn cell(v: &Value, path: &str, say: &mut dyn FnMut(Problem)) -> Cell {
    let mut out = Cell::default();
    let Some(map) = v.as_object() else {
        say(Problem::at_path(path, "a place on the grid is an object")
            .hint("write it like {\"row\": 1, \"column\": 2}"));
        return out;
    };
    for (key, slot) in [("row", &mut out.row), ("column", &mut out.column)] {
        let Some(v) = map.get(key) else { continue };
        let whole = v.as_i64().or_else(|| {
            v.as_f64()
                .filter(|f| f.fract() == 0.0 && f.abs() <= MOST as f64)
                .map(|f| f as i64)
        });
        match whole.filter(|n| (-MOST..=MOST).contains(n)) {
            Some(n) => *slot = Some(n),
            None => say(Problem::at_path(
                format!("{path}/{key}"),
                format!("a {key} of the grid is a whole number"),
            )
            .hint(format!("write it like \"{key}\": 2"))),
        }
    }
    for (key, slot, names) in [
        (
            "horizontalAlign",
            &mut out.across,
            ["left", "center", "right"],
        ),
        ("verticalAlign", &mut out.down, ["top", "center", "bottom"]),
    ] {
        let Some(v) = map.get(key) else { continue };
        match v
            .as_str()
            .filter(|s| names.contains(s))
            .and_then(Align::parse)
        {
            Some(a) => *slot = Some(a),
            None => say(Problem::at_path(
                format!("{path}/{key}"),
                format!("\"{key}\" is not known like this"),
            )
            .hint(format!("one of: {}", names.join(", ")))),
        }
    }
    out
}

impl Grid {
    /// The grid that the settings of a diagram ask for, if they do.
    pub(crate) fn from_map(map: &Map<String, Value>) -> Option<Self> {
        Self::read(map, &mut |_| {})
    }

    /// What is wrong with the settings of the grid.
    pub fn problems(map: &Map<String, Value>) -> Vec<Problem> {
        let mut out = Vec::new();
        let mut say = |p| {
            if out.len() < 20 {
                out.push(p);
            }
        };
        let _ = Self::read(map, &mut say);
        out
    }

    fn read(map: &Map<String, Value>, say: &mut dyn FnMut(Problem)) -> Option<Self> {
        if map.get("layout").and_then(Value::as_str) != Some("grid") {
            return None;
        }
        let set = map.get("grid").and_then(Value::as_object);
        let gap = |key, default| crate::theme::num(set, key, default, 0.0, 2000.0);
        let align = |key| {
            set.and_then(|s| s.get(key))
                .and_then(Value::as_str)
                .and_then(Align::parse)
                .unwrap_or_default()
        };
        let mut places = HashMap::new();
        let given = set
            .and_then(|s| s.get("placements"))
            .and_then(Value::as_object);
        for (id, v) in given.into_iter().flatten() {
            let path = format!(
                "/config/grid/placements/{}",
                id.replace('~', "~0").replace('/', "~1")
            );
            let cells = match v.as_array() {
                Some(list) => (list.iter().enumerate())
                    .map(|(i, v)| cell(v, &format!("{path}/{i}"), say))
                    .collect(),
                None => vec![cell(v, &path, say)],
            };
            places.insert(id.clone(), cells);
        }
        let hops = match set.and_then(|s| s.get("lineHops")) {
            Some(Value::Bool(false)) => Hops::Plain,
            Some(Value::String(s)) if s == "gap" => Hops::Gap,
            Some(Value::String(s)) if s == "none" => Hops::Plain,
            _ => Hops::Arc,
        };
        Some(Self {
            places,
            columns: crate::theme::num(set, "columns", 0.0, 0.0, 10_000.0) as usize,
            grows: {
                let open = |key| !crate::theme::given(set, key);
                (open("rowGap"), open("columnGap"))
            },
            track: TRACK,
            row_gap: gap("rowGap", 50.0),
            column_gap: gap("columnGap", 50.0),
            cell_gap: gap("cellGap", 20.0),
            padding: gap("containerPadding", 20.0),
            title_gap: gap("titleGap", 8.0),
            across: align("horizontalAlign"),
            down: align("verticalAlign"),
            hops,
        })
    }

    /// Leaves crossings as they are: a bent line has no room for an arc.
    pub(crate) fn without_hops(mut self) -> Self {
        self.hops = Hops::Plain;
        self
    }

    /// Whether lines are cut where others cross them.
    pub(crate) fn leaves_gaps(&self) -> bool {
        self.hops == Hops::Gap
    }

    /// The place asked for each node, by its name. A name that is there more
    /// than once takes the places of its list in turn.
    fn cells(&self, ids: &[&str]) -> Vec<Cell> {
        let mut used: HashMap<&str, usize> = HashMap::new();
        ids.iter()
            .map(|id| {
                let Some(list) = self.places.get(*id) else {
                    return Cell::default();
                };
                let k = used.entry(id).or_default();
                *k += 1;
                list.get(*k - 1).copied().unwrap_or_default()
            })
            .collect()
    }

    /// Lays a graph out. `ids` are the names of its nodes and clusters; those
    /// without one are placed as there is room.
    pub fn layout(
        &self,
        g: &Graph,
        ids: &[&str],
        fits: &dyn Fn(&Placed) -> bool,
        deadline: &Deadline,
    ) -> Result<Placed> {
        let mut grid = self.clone();
        // A text on a line between two columns needs a gap of its width.
        let widest = g.edges.iter().map(|e| e.label_w).fold(0.0, f64::max);
        if self.grows.1 && widest > 0.0 {
            grid.column_gap = (widest + 32.0).clamp(grid.column_gap, 260.0);
        }
        let (mut best, mut covered) = grid.attempt(g, ids, deadline)?;
        // Texts of lines between the same two nodes stand behind one another:
        // the room for them, level and upright.
        let mut together: HashMap<(usize, usize), (usize, f64, f64)> = HashMap::new();
        for e in g.edges.iter().filter(|e| e.label_w > 0.0 && e.from != e.to) {
            let t = (together.entry((e.from.min(e.to), e.from.max(e.to)))).or_default();
            *t = (t.0 + 1, t.1 + e.label_w + 10.0, t.2 + e.label_h + 10.0);
        }
        let (wide, high) = (together.values().filter(|t| t.0 > 1))
            .fold((0.0f64, 0.0f64), |a, t| {
                (a.0.max(t.1 + 60.0), a.1.max(t.2 + 60.0))
            });
        for _ in 0..3 {
            if covered == 0 || self.grows == (false, false) || g.nodes.len() > 200 {
                break;
            }
            grid.track = 1.7 * TRACK;
            if self.grows.0 {
                grid.row_gap = (grid.row_gap * 1.4).max(high.min(400.0));
            }
            if self.grows.1 {
                grid.column_gap = (grid.column_gap * 1.3).max(wide.min(600.0));
            }
            let (other, still) = grid.attempt(g, ids, deadline)?;
            if still < covered && fits(&other) {
                (best, covered) = (other, still);
            }
        }
        Ok(best)
    }

    /// Lays a graph out with the gaps as they are, and counts the texts that
    /// lie on something, those on other texts more than those on lines.
    fn attempt(&self, g: &Graph, ids: &[&str], deadline: &Deadline) -> Result<(Placed, usize)> {
        let n = g.nodes.len();
        let parent = parents(g);
        let mut cells = self.cells(ids);
        cells.resize(n, Cell::default());
        let mut inside: Vec<Vec<usize>> = vec![Vec::new(); n + 1];
        for i in 0..n {
            inside[parent[i].unwrap_or(n)].push(i);
        }
        // Groups from the inside out: each gets a size and the places of what
        // is in it, seen from its corner.
        let mut order = vec![n];
        let mut at = 0;
        while at < order.len() {
            order.extend(inside[order[at]].iter().filter(|i| g.nodes[**i].cluster));
            at += 1;
        }
        let mut size: Vec<(f64, f64)> = g.nodes.iter().map(|d| (d.w, d.h)).collect();
        size.push((0.0, 0.0));
        // Room for the ways of nodes back to themselves, on both sides, so
        // that the node stays in the middle. A state has made it already.
        let mut room = vec![0.0f64; n];
        for e in &g.edges {
            if e.from == e.to && e.from < n && g.nodes[e.from].core.is_none() {
                room[e.from] += loop_step(e.label_w);
            }
        }
        for (room, node) in room.iter_mut().zip(&g.nodes) {
            *room = node.aside.iter().map(|a| a.0).fold(*room, f64::max);
        }
        let mut offset = vec![Point::default(); n];
        for &group in order.iter().rev() {
            deadline.check()?;
            let (w, h) = self.place(&inside[group], g, &cells, &size, &room, &mut offset, ids)?;
            if group == n {
                size[n] = (w, h);
                continue;
            }
            let node = &g.nodes[group];
            let top = if node.title_h > 0.0 {
                (6.0 + node.title_h + self.title_gap).max(self.padding)
            } else {
                self.padding
            };
            let full = (w + 2.0 * self.padding).max(node.title_w + 16.0).max(40.0);
            for &i in &inside[group] {
                offset[i].x += (full - w) / 2.0;
                offset[i].y += top;
            }
            size[group] = (full, h + top + self.padding);
        }
        // And back in: where everything is on the whole.
        let mut nodes = vec![Rect::default(); n];
        for &group in &order {
            let from = if group == n {
                Point::default()
            } else {
                Point::new(nodes[group].x, nodes[group].y)
            };
            for &i in &inside[group] {
                nodes[i] = Rect::new(
                    from.x + offset[i].x,
                    from.y + offset[i].y,
                    size[i].0,
                    size[i].1,
                );
            }
        }
        let (edges, covered) = self.routes(g, &nodes, &parent, deadline)?;
        let placed = Placed {
            nodes,
            edges,
            width: size[n].0,
            height: size[n].1,
        };
        Ok((placed, covered))
    }

    /// The courses of lines around nodes that have their places already.
    /// Also counts the texts that lie on something, as [`Grid::attempt`] does.
    pub(crate) fn around(
        g: &Graph,
        nodes: &[Rect],
        deadline: &Deadline,
    ) -> Result<(Vec<Route>, usize)> {
        let plain = Map::from_iter([("layout".to_string(), Value::from("grid"))]);
        match Self::from_map(&plain) {
            Some(grid) => grid.routes(g, nodes, &parents(g), deadline),
            None => Ok((Vec::new(), 0)),
        }
    }

    /// Puts the things of one group on its grid. Gives back its size.
    #[allow(clippy::too_many_arguments)]
    fn place(
        &self,
        list: &[usize],
        g: &Graph,
        cells: &[Cell],
        size: &[(f64, f64)],
        room: &[f64],
        offset: &mut [Point],
        ids: &[&str],
    ) -> Result<(f64, f64)> {
        let mut taken: HashSet<(i64, i64)> = HashSet::new();
        let mut spot: BTreeMap<usize, (i64, i64)> = BTreeMap::new();
        for &i in list {
            if let (Some(r), Some(c)) = (cells[i].row, cells[i].column) {
                taken.insert((r, c));
                spot.insert(i, (r, c));
            }
        }
        let columns = if self.columns > 0 {
            self.columns as i64
        } else {
            ((list.len() as f64).sqrt().ceil() as i64).max(1)
        };
        // Where to go on looking: in each row, each column and over all.
        let mut next: HashMap<(bool, i64), i64> = HashMap::new();
        let mut free = 0i64;
        for &i in list {
            if spot.contains_key(&i) {
                continue;
            }
            let at = match (cells[i].row, cells[i].column) {
                (Some(r), _) => {
                    let c = next.entry((true, r)).or_insert(1);
                    while taken.contains(&(r, *c)) {
                        *c += 1;
                    }
                    (r, *c)
                }
                (_, Some(c)) => {
                    let r = next.entry((false, c)).or_insert(1);
                    while taken.contains(&(*r, c)) {
                        *r += 1;
                    }
                    (*r, c)
                }
                _ => loop {
                    let at = (free / columns + 1, free % columns + 1);
                    if !taken.contains(&at) {
                        break at;
                    }
                    free += 1;
                },
            };
            taken.insert(at);
            spot.insert(i, at);
        }
        // Things with the same place stand under one another in its cell.
        let mut stacks: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
        for (&i, &at) in &spot {
            stacks.entry(at).or_default().push(i);
        }
        // With what stands beside it.
        let high = |i: usize| {
            let beside = g.nodes[i].aside.iter().map(|a| a.1);
            beside.fold(size[i].1, f64::max)
        };
        let tall = |list: &[usize]| {
            list.iter().map(|&i| high(i)).sum::<f64>()
                + self.cell_gap * list.len().saturating_sub(1) as f64
        };
        let wide = |i: usize| size[i].0 + 2.0 * room[i];
        let (mut rows, mut cols) = (BTreeMap::new(), BTreeMap::new());
        for (&(r, c), list) in &stacks {
            let row: &mut f64 = rows.entry(r).or_default();
            *row = row.max(tall(list));
            let col: &mut f64 = cols.entry(c).or_default();
            *col = list.iter().map(|&i| wide(i)).fold(*col, f64::max);
        }
        let starts = |tracks: &BTreeMap<i64, f64>, gap: f64| {
            let mut at = 0.0;
            let list: HashMap<i64, f64> = (tracks.iter())
                .map(|(k, len)| {
                    let start = at;
                    at += len + gap;
                    (*k, start)
                })
                .collect();
            (list, (at - gap).max(0.0))
        };
        let (row_at, height) = starts(&rows, self.row_gap);
        let (col_at, width) = starts(&cols, self.column_gap);
        for ((r, c), list) in &stacks {
            let down = cells[list[0]].down.unwrap_or(self.down);
            if let Some(&other) =
                (list.iter()).find(|&&i| cells[i].down.unwrap_or(self.down) != down)
            {
                let name = |i: usize| ids.get(i).copied().unwrap_or_default();
                return Err(Error::input(
                    Problem::at_path(
                        "/config/grid",
                        format!(
                            "\"{}\" and \"{}\" share a cell of the grid, but not their \"verticalAlign\"",
                            name(list[0]),
                            name(other)
                        ),
                    )
                    .hint("give all in one cell the same, or other cells"),
                ));
            }
            let mut y = row_at[r] + (rows[r] - tall(list)) * down.share();
            for &i in list {
                let across = cells[i].across.unwrap_or(self.across);
                let x = col_at[c] + (cols[c] - wide(i)) * across.share() + room[i];
                offset[i] = Point::new(x, y + (high(i) - size[i].1) / 2.0);
                y += high(i) + self.cell_gap;
            }
        }
        Ok((width, height))
    }

    /// Finds the courses of all edges, and counts the texts on them that lie
    /// on something.
    fn routes(
        &self,
        g: &Graph,
        nodes: &[Rect],
        parent: &[Option<usize>],
        deadline: &Deadline,
    ) -> Result<(Vec<Route>, usize)> {
        let n = nodes.len();
        let above = |i: usize| {
            std::iter::successors(parent[i], |p| parent[*p])
                .take(n)
                .collect::<Vec<_>>()
        };
        // The part of a node that lines lead to: a state without the room
        // for its notes.
        let core = |i: usize| match g.nodes[i].core {
            Some((w, h)) if !g.nodes[i].cluster => Rect::centered(nodes[i].center(), w, h),
            _ => nodes[i],
        };
        // The ways of nodes back to themselves come first: all others go
        // around them and the texts on them.
        let mut out = vec![Route::default(); g.edges.len()];
        let mut own: Vec<Option<Rect>> = vec![None; n];
        let mut loops: HashMap<usize, (f64, f64)> = HashMap::new();
        for (i, e) in g.edges.iter().enumerate() {
            if e.from != e.to || e.from >= n {
                continue;
            }
            let r = core(e.from);
            let at = loops.entry(e.from).or_default();
            out[i] = own_loop(&r, e, at);
            let half = (at.1 - 6.0).max(8.0);
            own[e.from] = Some(Rect::new(
                r.right() + 1.0,
                r.center().y - half,
                at.0,
                2.0 * half,
            ));
        }
        // What an edge goes around is its own matter: groups it leads into or
        // out of are frames for it, all others are closed boxes.
        let beside = |i: usize| {
            let r = nodes[i];
            let [left, right] = g.nodes[i].aside;
            [(left, r.x - left.0), (right, r.right())]
                .into_iter()
                .filter(|(a, _)| a.0 > 0.0)
                .map(move |(a, x)| Rect::new(x, r.center().y - a.1 / 2.0, a.0, a.1))
        };
        // Titles, and the ways of the two ends back to themselves, are left
        // alone if there is another way.
        let router = |a: usize, b: usize, strict: bool| {
            let mut open = vec![false; n];
            for end in [a, b] {
                for i in above(end) {
                    open[i] = true;
                }
            }
            let (mut boxes, mut frames) = (Vec::new(), Vec::new());
            for i in 0..n {
                if open[i] {
                    frames.push(nodes[i]);
                    let (d, r) = (&g.nodes[i], &nodes[i]);
                    boxes.extend(beside(i));
                    if d.title_w > 0.0 && strict {
                        let left = r.center().x - d.title_w / 2.0;
                        boxes.push(Rect::new(left, r.y + 6.0, d.title_w, d.title_h));
                    }
                } else if parent[i].is_none_or(|p| open[p]) {
                    boxes.push(nodes[i]);
                    boxes.extend(beside(i));
                    boxes.extend(own[i].filter(|_| strict || (i != a && i != b)));
                }
            }
            Router::new(boxes).with_frames(frames)
        };
        // First the sides each edge leaves and enters by, with courses
        // between their middles; then the courses themselves, with the ends
        // on a side spread out.
        let mut sides: Vec<Option<(Way, Way)>> = Vec::with_capacity(g.edges.len());
        for e in &g.edges {
            deadline.check()?;
            let (a, b) = (e.from, e.to);
            if a >= n || b >= n || a == b {
                sides.push(None);
                continue;
            }
            let router = router(a, b, true);
            // A side with notes is the last choice.
            let hidden = |i: usize, w: Way| {
                let (inner, outer) = (core(i), nodes[i]);
                let room = if w.level() {
                    outer.w - inner.w
                } else {
                    outer.h - inner.h
                };
                let looped = w == Way::Right && own[i].is_some()
                    || w.level() && g.nodes[i].aside[usize::from(w == Way::Right)].0 > 0.0;
                if room > 1.0 || looped { 1.5e5 } else { 0.0 }
            };
            let (ra, rb) = (nodes[a], nodes[b]);
            let (dx, dy) = (rb.center().x - ra.center().x, rb.center().y - ra.center().y);
            let across = if dx >= 0.0 { Way::Right } else { Way::Left };
            let down = if dy >= 0.0 { Way::Down } else { Way::Up };
            let back = |w: Way| match w {
                Way::Up => Way::Down,
                Way::Down => Way::Up,
                Way::Left => Way::Right,
                Way::Right => Way::Left,
            };
            // The other sides only if none of the near ones is free.
            let mut tries = [
                (across, back(across)),
                (down, back(down)),
                (across, back(down)),
                (down, back(across)),
                (across, across),
                (down, down),
                (back(down), back(down)),
                (back(across), back(across)),
            ];
            if dy.abs() > dx.abs() {
                tries.swap(0, 1);
            }
            let mut best: Option<(f64, (Way, Way))> = None;
            for (k, (out, into)) in tries.into_iter().enumerate() {
                if k == 4 && best.as_ref().is_some_and(|b| b.0 < 5e4) {
                    break;
                }
                let pts = router.simple(out.side_of(&ra), out, into.side_of(&rb), into);
                let cost = pts.1 + hidden(a, out) + hidden(b, into);
                if best.as_ref().is_none_or(|b| cost < b.0 - 1e-6) {
                    best = Some((cost, (out, into)));
                }
            }
            sides.push(best.map(|b| b.1));
        }
        // The ends on each side of each node, sorted by where they lead.
        let mut ends: BTreeMap<(usize, u8), Vec<End>> = BTreeMap::new();
        for (i, e) in g.edges.iter().enumerate() {
            let Some((out, into)) = sides[i] else {
                continue;
            };
            for (node, way, other, first) in
                [(e.from, out, e.to, true), (e.to, into, e.from, false)]
            {
                let c = nodes[other].center();
                let to = if way.level() { c.y } else { c.x };
                (ends.entry((node, way as u8)).or_default()).push((to, i, first));
            }
        }
        let mut ports: HashMap<(usize, bool), f64> = HashMap::new();
        for list in ends.values_mut() {
            list.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            let m = list.len() as f64;
            for (k, (_, i, first)) in list.iter().enumerate() {
                ports.insert((*i, *first), (k as f64 + 1.0) / (m + 1.0));
            }
        }
        let mut budget = Router::BUDGET;
        for (i, e) in g.edges.iter().enumerate() {
            deadline.check()?;
            let Some((way, into)) = sides[i] else {
                continue;
            };
            let port = |node: usize, w: Way, share: f64| {
                // Not at the very corners, where an outline may be round.
                let (r, side) = (core(node), w.side_of(&nodes[node]));
                if w.level() {
                    Point::new(side.x, r.y + r.h * (0.1 + 0.8 * share))
                } else {
                    Point::new(r.x + r.w * (0.1 + 0.8 * share), side.y)
                }
            };
            let (ra, rb) = (core(e.from), core(e.to));
            let mut p = port(e.from, way, ports[&(i, true)]);
            let mut q = port(e.to, into, ports[&(i, false)]);
            // Two ends that nearly face each other: straight, if one of them
            // is alone on its side.
            let alone = |node: usize, w: Way| ends[&(node, w as u8)].len() == 1;
            if way.level() && into.level() && way != into {
                if alone(e.to, into) && p.y > rb.y + 6.0 && p.y < rb.bottom() - 6.0 {
                    q.y = p.y;
                } else if alone(e.from, way) && q.y > ra.y + 6.0 && q.y < ra.bottom() - 6.0 {
                    p.y = q.y;
                }
            } else if !way.level() && !into.level() && way != into {
                if alone(e.to, into) && p.x > rb.x + 6.0 && p.x < rb.right() - 6.0 {
                    q.x = p.x;
                } else if alone(e.from, way) && q.x > ra.x + 6.0 && q.x < ra.right() - 6.0 {
                    p.x = q.x;
                }
            }
            // Whether a line runs through something it does not belong to.
            let through = |pts: &[Point]| {
                let inner = |r: &Rect| Rect::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, r.h - 2.0);
                let holds = |i: usize, end: usize| {
                    i == end || std::iter::successors(parent[end], |p| parent[*p]).any(|p| p == i)
                };
                (0..n).any(|i| {
                    pts.windows(2)
                        .any(|w| crosses(w[0], w[1], &inner(&nodes[i])))
                        && !holds(i, e.from)
                        && !holds(i, e.to)
                        && !holds(e.from, i)
                        && !holds(e.to, i)
                })
            };
            let mut first = router(e.from, e.to, true);
            first.set_budget(budget);
            let mut pts = first.route(p, way, q, into);
            budget = first.budget();
            if through(&pts) {
                let mut second = router(e.from, e.to, false);
                second.set_budget(budget);
                let other = second.route(p, way, q, into);
                budget = second.budget();
                if !through(&other) {
                    pts = other;
                }
            }
            // From the middle of one node to that of the other: the drawing
            // cuts the line at the outlines.
            let inner = |r: &Rect, w: Way, p: Point| {
                let c = r.center();
                if w.level() {
                    Point::new(c.x, p.y)
                } else {
                    Point::new(p.x, c.y)
                }
            };
            pts.insert(0, inner(&ra, way, p));
            pts.push(inner(&rb, into, q));
            out[i].points = straight(pts);
        }
        spread(&mut out, g, nodes, self.track, deadline)?;
        // Labels keep clear of nodes and of one another.
        let mut taken: Vec<Rect> = (0..n)
            .filter(|i| !g.nodes[*i].cluster)
            .map(|i| nodes[i])
            .collect();
        for (r, e) in out.iter().zip(&g.edges) {
            taken.extend(r.label.map(|at| Rect::centered(at, e.label_w, e.label_h)));
        }
        // They also leave other lines alone if there is a place for that.
        let lines: Vec<Piece> = if g.edges.len() <= MOST_LINES {
            pieces(&out)
        } else {
            Vec::new()
        };
        // Texts of lines between the same two nodes stand behind one another.
        let mut beside: HashMap<(usize, usize), (usize, usize)> = HashMap::new();
        let pair = |e: &Edge| (e.from.min(e.to), e.from.max(e.to));
        for e in g.edges.iter().filter(|e| e.label_w > 0.0) {
            beside.entry(pair(e)).or_default().0 += 1;
        }
        let mut bad = 0;
        for (i, e) in g.edges.iter().enumerate() {
            if e.label_w <= 0.0 || out[i].points.len() < 2 || out[i].label.is_some() {
                continue;
            }
            deadline.check()?;
            // Only the part outside the nodes can hold a text.
            let pts = &out[i].points;
            let seen = if pts.len() > 2 {
                let mut seen = pts.clone();
                let last = seen.len() - 1;
                seen[0] = edge_of(&nodes[e.from], seen[1]);
                seen[last] = edge_of(&nodes[e.to], seen[last - 1]);
                seen
            } else {
                vec![
                    edge_of(&nodes[e.from], pts[1]),
                    edge_of(&nodes[e.to], pts[0]),
                ]
            };
            let mut thin: Vec<Rect> = (lines.iter().filter(|p| p.0 != i))
                .map(|p| {
                    if p.2 {
                        Rect::new(p.4, p.3 - 1.0, p.5 - p.4, 2.0)
                    } else {
                        Rect::new(p.3 - 1.0, p.4, 2.0, p.5 - p.4)
                    }
                })
                .collect();
            // The arrows at its own ends should be seen.
            if let [first, .., last] = seen[..] {
                thin.extend([first, last].map(|p| Rect::centered(p, 24.0, 24.0)));
            }
            let (w, h) = (e.label_w, e.label_h);
            let (all, done) = beside.entry(pair(e)).or_default();
            let mut share = (*done as f64 + 0.5) / (*all).max(1) as f64;
            if e.from > e.to {
                share = 1.0 - share;
            }
            *done += 1;
            let at = crate::render::draw::place_on(&seen, share, w, h, &taken, &thin);
            let own = Rect::centered(at, e.label_w, e.label_h);
            let lies = |list: &[Rect]| {
                list.iter().any(|r| {
                    r.x < own.right()
                        && own.x < r.right()
                        && r.y < own.bottom()
                        && own.y < r.bottom()
                })
            };
            // The texts at the ends of the line need room on it too.
            let along = if (seen[0].y - seen[seen.len() - 1].y).abs() < h {
                w
            } else {
                h
            };
            let length: f64 = seen.windows(2).map(|p| p[0].dist(p[1])).sum();
            let short = e.clear > 0.0 && length < along + 2.0 * (e.clear + 8.0);
            // A text on another one or on a node is far worse than one on a
            // line, and one beside its line is put back on it.
            let beside = crate::render::draw::distance(&seen, at) > 7.0;
            bad += 3 * usize::from(short || beside || lies(&taken)) + usize::from(lies(&thin));
            taken.push(own);
            out[i].label = Some(at);
        }
        if self.hops == Hops::Arc {
            hop(&mut out, g, nodes, deadline)?;
        }
        Ok((out, bad))
    }
}

/// Where a level or upright piece from inside a box leaves it.
fn edge_of(r: &Rect, outside: Point) -> Point {
    Point::new(
        outside.x.clamp(r.x, r.right()),
        outside.y.clamp(r.y, r.bottom()),
    )
}

/// The way from a node back to itself, on its right. `at` says where the
/// loops before it end: to the right, and up and down.
fn own_loop(r: &Rect, e: &Edge, at: &mut (f64, f64)) -> Route {
    let c = r.center();
    let (start, half) = *at;
    let dy = if start == 0.0 {
        (r.h * 0.25).min(16.0)
    } else {
        half
    };
    let on = dy.min((r.h / 2.0 - 2.0).max(0.0));
    let (right, far) = (r.right(), r.right() + start + LOOP_W * 0.8);
    let mut points = vec![c, Point::new(right, c.y - on)];
    if start > 0.0 {
        points.push(Point::new(right + 8.0, c.y - dy));
    }
    points.push(Point::new(far, c.y - dy));
    points.push(Point::new(far, c.y + dy));
    if start > 0.0 {
        points.push(Point::new(right + 8.0, c.y + dy));
    }
    points.push(Point::new(right, c.y + on));
    points.push(c);
    *at = (start + loop_step(e.label_w), dy.max(e.label_h / 2.0) + 6.0);
    Route {
        points,
        label: (e.label_w > 0.0).then(|| Point::new(right + start + LOOP_W + e.label_w / 2.0, c.y)),
    }
}

/// Drops points in the middle of a straight piece.
fn straight(pts: Vec<Point>) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::with_capacity(pts.len());
    for p in pts {
        if out.last().is_some_and(|l| l.dist(p) < 0.01) {
            continue;
        }
        if let [.., a, b] = out[..]
            && ((a.x - b.x).abs() < 0.01 && (b.x - p.x).abs() < 0.01
                || (a.y - b.y).abs() < 0.01 && (b.y - p.y).abs() < 0.01)
        {
            out.pop();
        }
        out.push(p);
    }
    out
}

/// Where a line on one side of a node leads, its number, and whether it starts
/// there.
type End = (f64, usize, bool);

/// A piece of a line: the line, its first point, whether it is level, where
/// it lies across its way, and from where to where it runs.
type Piece = (usize, usize, bool, f64, f64, f64);

fn pieces(routes: &[Route]) -> Vec<Piece> {
    let mut out = Vec::new();
    for (i, r) in routes.iter().enumerate() {
        for (k, w) in r.points.windows(2).enumerate() {
            let (a, b) = (w[0], w[1]);
            if (a.y - b.y).abs() < 0.01 {
                out.push((i, k, true, a.y, a.x.min(b.x), a.x.max(b.x)));
            } else if (a.x - b.x).abs() < 0.01 {
                out.push((i, k, false, a.x, a.y.min(b.y), a.y.max(b.y)));
            }
        }
    }
    out
}

/// The usual distance between lines that run side by side.
const TRACK: f64 = 10.0;

/// Moves pieces of lines that lie on one another or close together apart, as
/// far as the nodes and frames beside them allow.
fn spread(
    routes: &mut [Route],
    g: &Graph,
    nodes: &[Rect],
    track: f64,
    deadline: &Deadline,
) -> Result<()> {
    /// What finding neighbours may cost.
    const MOST: usize = 60_000_000;
    /// How many neighbours are remembered.
    const MOST_PAIRS: usize = 2_000_000;
    let mut spent = 0usize;
    // What lines keep away from, and how far.
    let walls = |level: bool| -> Vec<(f64, f64, f64, f64)> {
        // Lower and upper side across the piece, then its reach along it.
        let mut list = Vec::new();
        for (r, d) in nodes.iter().zip(&g.nodes) {
            let (a0, a1, b0, b1) = if level {
                (r.y, r.bottom(), r.x, r.right())
            } else {
                (r.x, r.right(), r.y, r.bottom())
            };
            if d.cluster {
                list.push((a0, a0, b0, b1));
                list.push((a1, a1, b0, b1));
            } else {
                list.push((a0, a1, b0, b1));
            }
        }
        list
    };
    for level in [true, false] {
        let mut list: Vec<Piece> = (pieces(routes).into_iter())
            .filter(|p| p.2 == level && p.5 - p.4 > 0.5)
            .collect();
        let walls = walls(level);
        // Whether the first and the last piece of a line end at a node: these
        // stay where they are.
        let fixed = |p: &Piece| p.1 == 0 || p.1 + 2 >= routes[p.0].points.len();
        // Of two that lie on one another the one whose ends lead back goes
        // before the other, so that they need not cross.
        let lean = |p: &Piece| {
            let pts = &routes[p.0].points;
            let off = |q: Point| if level { q.y - p.3 } else { q.x - p.3 };
            let mut sum = 0.0;
            if p.1 > 0 {
                sum += off(pts[p.1 - 1]).signum();
            }
            if let Some(q) = pts.get(p.1 + 2) {
                sum += off(*q).signum();
            }
            sum
        };
        list.sort_by(|a, b| {
            (a.3 * 2.0)
                .round()
                .total_cmp(&(b.3 * 2.0).round())
                .then(lean(a).total_cmp(&lean(b)))
                .then(a.4.total_cmp(&b.4))
                .then(a.0.cmp(&b.0))
        });
        let m = list.len();
        if m * (m + walls.len()) > MOST - spent.min(MOST) {
            continue;
        }
        spent += m * (m + walls.len());
        // From where to where each may move.
        let room: Vec<(f64, f64)> = (list.iter())
            .map(|p| {
                if fixed(p) {
                    return (p.3, p.3);
                }
                let (mut lo, mut hi) = (f64::NEG_INFINITY, f64::INFINITY);
                for &(a0, a1, b0, b1) in &walls {
                    if b1 < p.4 - 4.0 || b0 > p.5 + 4.0 {
                        continue;
                    }
                    if a1 <= p.3 {
                        lo = lo.max((a1 + 6.0).min(p.3));
                    } else if a0 >= p.3 {
                        hi = hi.min((a0 - 6.0).max(p.3));
                    } else {
                        return (p.3, p.3);
                    }
                }
                (lo, hi)
            })
            .collect();
        deadline.check()?;
        // Many lines beside many others are a tangle that tracks of their own
        // would not make clearer, and a list that takes much memory.
        let mut pairs = 0;
        let mut beside: Vec<Vec<usize>> = Vec::with_capacity(m);
        for i in 0..m {
            let a = &list[i];
            let near = (0..i).filter(|&j| {
                let b = &list[j];
                a.0 != b.0 && a.4 < b.5 + 2.0 && b.4 < a.5 + 2.0
            });
            beside.push(near.take(MOST_PAIRS - pairs).collect());
            pairs += beside[i].len();
            if pairs >= MOST_PAIRS {
                break;
            }
        }
        if pairs >= MOST_PAIRS {
            continue;
        }
        deadline.check()?;
        // Those on one another first go to both sides in equal parts.
        let mut at: Vec<f64> = list.iter().map(|p| p.3).collect();
        let mut start = 0;
        while start < m {
            let mut end = start + 1;
            while end < m && (list[end].3 - list[start].3).abs() < 0.6 {
                end += 1;
            }
            // How many of them lie beside one another at most.
            let mut slot = vec![0usize; end - start];
            for i in start..end {
                for &j in beside[i].iter().filter(|j| **j >= start) {
                    slot[i - start] = slot[i - start].max(slot[j - start] + 1);
                }
            }
            let last = slot.iter().copied().max().unwrap_or(0) as f64;
            for i in start..end {
                let by = (slot[i - start] as f64 - last / 2.0) * track;
                at[i] = (list[i].3 + by).clamp(room[i].0, room[i].1);
            }
            start = end;
        }
        // Then each keeps its distance, up to the end of its room and back.
        for _ in 0..3 {
            for i in 0..m {
                for &j in &beside[i] {
                    if at[i] < at[j] + track {
                        at[i] = (at[j] + track).clamp(room[i].0, room[i].1);
                    }
                }
            }
            for i in (0..m).rev() {
                for &j in &beside[i] {
                    if at[j] > at[i] - track {
                        at[j] = (at[i] - track).clamp(room[j].0, room[j].1);
                    }
                }
            }
        }
        for (p, at) in list.iter().zip(at) {
            if (at - p.3).abs() < 1e-9 {
                continue;
            }
            for q in &mut routes[p.0].points[p.1..=p.1 + 1] {
                if level {
                    q.y = at;
                } else {
                    q.x = at;
                }
            }
        }
    }
    Ok(())
}

/// Puts a small arc into a level piece where an upright one of another line
/// crosses it.
fn hop(routes: &mut [Route], g: &Graph, nodes: &[Rect], deadline: &Deadline) -> Result<()> {
    // Only what is seen can be crossed: a line starts in the middle of its
    // node, but is drawn from the outline on.
    let mut seen = routes.to_vec();
    for (r, e) in seen.iter_mut().zip(&g.edges) {
        let last = r.points.len().saturating_sub(1);
        if last == 0 || e.from == e.to {
            continue;
        }
        let (second, before) = (r.points[1], r.points[last - 1]);
        r.points[0] = edge_of(&nodes[e.from], second);
        r.points[last] = edge_of(&nodes[e.to], before);
    }
    let list = pieces(&seen);
    let mut upright: Vec<&Piece> = list.iter().filter(|p| !p.2).collect();
    upright.sort_by(|a, b| a.3.total_cmp(&b.3));
    let mut arcs: BTreeMap<(usize, usize), Vec<f64>> = BTreeMap::new();
    // So many are looked at at most: a drawing with more is a tangle anyway.
    let mut left = 4_000_000usize;
    for (n, p) in list.iter().filter(|p| p.2).enumerate() {
        if n % 64 == 0 {
            deadline.check()?;
        }
        let (from, to) = (p.4 + HOP * 2.0, p.5 - HOP * 2.0);
        let start = upright.partition_point(|u| u.3 < from);
        for u in &upright[start..] {
            left = left.saturating_sub(1);
            if u.3 > to || left == 0 {
                break;
            }
            if u.0 != p.0 && u.4 < p.3 - HOP && u.5 > p.3 + HOP {
                let list = arcs.entry((p.0, p.1)).or_default();
                // Two arcs need room side by side.
                if list.last().is_none_or(|l| u.3 - l > HOP * 2.0 + 1.0) {
                    list.push(u.3);
                }
            }
        }
    }
    for ((i, k), mut at) in arcs.into_iter().rev() {
        let pts = &mut routes[i].points;
        let (a, b) = (pts[k], pts[k + 1]);
        if a.x > b.x {
            at.reverse();
        }
        let s = if a.x <= b.x { 1.0 } else { -1.0 };
        let mut bow = Vec::with_capacity(at.len() * 9);
        for x in at {
            for step in 0..=8 {
                let t = std::f64::consts::PI * f64::from(step) / 8.0;
                bow.push(Point::new(x - s * HOP * t.cos(), a.y - HOP * t.sin()));
            }
        }
        pts.splice(k + 1..k + 1, bow);
    }
    Ok(())
}
