//! Layered layout: nodes on ranks, edges running from rank to rank.
//!
//! The steps follow the literature on drawing layered graphs (K. Sugiyama,
//! S. Tagawa and M. Toda, 1981; Gansner et al., 1993):
//!
//! 1. Edges that close a cycle are turned around.
//! 2. Nodes are put on ranks with network simplex.
//! 3. Edges that span several ranks get a stand-in node on each rank between;
//!    an edge label is such a stand-in with a size.
//! 4. The order within each rank is chosen to give few crossings, by sweeping
//!    up and down and sorting by the average position of the neighbours.
//!    Members of a cluster stay together, and clusters keep the same order
//!    on every rank they share.
//! 5. Places within the ranks come from a second network simplex run, in
//!    which each cluster has one left and one right border.
//! 6. Ranks are stacked with room for cluster frames and their titles.

use std::collections::{BTreeMap, HashMap};

use super::ns;
use crate::error::Result;
use crate::geom::{Point, Rect};
use crate::limits::Deadline;

/// The direction ranks follow one another in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Dir {
    /// Top to bottom.
    #[default]
    Tb,
    /// Bottom to top.
    Bt,
    /// Left to right.
    Lr,
    /// Right to left.
    Rl,
}

impl Dir {
    /// Whether ranks run sideways.
    pub fn horizontal(self) -> bool {
        matches!(self, Self::Lr | Self::Rl)
    }
}

/// A node or a cluster to lay out.
#[derive(Debug, Clone, Default)]
pub struct Node {
    /// Width. For a cluster: ignored.
    pub w: f64,
    /// Height. For a cluster: ignored.
    pub h: f64,
    /// The cluster this is in.
    pub parent: Option<usize>,
    /// Whether this is a cluster that frames other nodes.
    pub cluster: bool,
    /// Width of the cluster's title.
    pub title_w: f64,
    /// Height of the cluster's title.
    pub title_h: f64,
    /// Width and height of the part in the middle that edges attach to,
    /// when the node keeps room around it. Without one it is the whole node.
    pub core: Option<(f64, f64)>,
    /// The room before that part, on the left or above when ranks run
    /// sideways; the rest is behind it. Without a number it is in the middle.
    pub before: Option<f64>,
    /// The direction a cluster asks for inside. See [`flows`].
    pub dir: Option<Dir>,
    /// On a grid: the width and height of what stands on its left and on its
    /// right and belongs to it.
    pub aside: [(f64, f64); 2],
}

/// An edge to lay out.
#[derive(Debug, Clone, Default)]
pub struct Edge {
    /// Start node or cluster.
    pub from: usize,
    /// End node or cluster.
    pub to: usize,
    /// The least number of ranks the edge spans.
    pub minlen: u32,
    /// How strongly the edge wants to be short and straight.
    pub weight: u32,
    /// Width of its label, 0 without one.
    pub label_w: f64,
    /// Height of its label.
    pub label_h: f64,
    /// For an edge from a node to itself: room to keep free above and below
    /// its loop, for texts at its ends.
    pub clear: f64,
}

/// The room one edge from a node to itself takes beside the node, given the
/// size of its label across the rank (0 without one).
pub fn loop_step(label_across: f64) -> f64 {
    LOOP_W + label_across + if label_across > 0.0 { 6.0 } else { 0.0 }
}

/// What to lay out.
#[derive(Debug, Clone)]
pub struct Graph {
    /// Nodes and clusters.
    pub nodes: Vec<Node>,
    /// Edges.
    pub edges: Vec<Edge>,
    /// The direction of ranks.
    pub dir: Dir,
    /// Room between neighbours on a rank.
    pub node_sep: f64,
    /// Room between ranks.
    pub rank_sep: f64,
    /// Room between edges that run side by side.
    pub edge_sep: f64,
    /// Room between a cluster's frame and what is in it.
    pub cluster_pad: f64,
    /// Whether the outermost clusters are lanes: side by side in the order of
    /// the nodes, without room between them, each from the first rank to the
    /// last.
    pub lanes: bool,
    /// Whether things that no edge holds in place may stand where they take
    /// least room: parts without edges between them in several rows, and
    /// nodes without edges on any rank of their cluster.
    pub compact: bool,
    /// The most points the layout may place; see `Limits::max_layout_points`.
    pub max_points: usize,
}

/// The course of an edge.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Route {
    /// From the centre of the start node to the centre of the end node.
    pub points: Vec<Point>,
    /// The centre of the label, if the edge has one.
    pub label: Option<Point>,
}

/// A finished layout.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Placed {
    /// The box of every node and cluster.
    pub nodes: Vec<Rect>,
    /// The course of every edge.
    pub edges: Vec<Route>,
    /// The width of everything.
    pub width: f64,
    /// The height of everything.
    pub height: f64,
}

impl Placed {
    /// The middle of a title of width `w` in the frame of cluster `i`, in the
    /// band from `top` down to `bottom`: the place nearest to the middle of
    /// the frame where no line runs through it. Nothing if there is none.
    pub fn title_x(&self, g: &Graph, i: usize, w: f64, top: f64, bottom: f64) -> Option<f64> {
        const AIR: f64 = 5.0;
        let r = self.nodes[i];
        let mid = r.center().x;
        if w <= 0.0 {
            return Some(mid);
        }
        let least = (r.x + w / 2.0 + AIR).min(mid);
        let most = (r.right() - w / 2.0 - AIR).max(mid);
        // Where the middle of the title must not be.
        let mut taken: Vec<(f64, f64)> = Vec::new();
        let mut block = |a: Point, b: Point| {
            let (a, b) = if a.y <= b.y { (a, b) } else { (b, a) };
            if b.y < top || a.y > bottom {
                return;
            }
            let at = |y: f64| {
                if b.y - a.y < 1e-9 {
                    a.x
                } else {
                    a.x + (b.x - a.x) * ((y - a.y) / (b.y - a.y)).clamp(0.0, 1.0)
                }
            };
            let (p, q) = if b.y - a.y < 1e-9 {
                (a.x, b.x)
            } else {
                (at(top), at(bottom))
            };
            let (p, q) = (p.min(q), p.max(q));
            if q >= r.x && p <= r.right() {
                taken.push((p - w / 2.0 - AIR, q + w / 2.0 + AIR));
            }
        };
        for (e, route) in g.edges.iter().zip(&self.edges) {
            // A line to the frame itself ends at its outline.
            if e.from == i || e.to == i {
                continue;
            }
            let p = &route.points;
            for s in p.windows(2) {
                block(s[0], s[1]);
            }
            // The rounded line cuts the corners.
            for s in p.windows(3) {
                let near = |k: usize| {
                    Point::new((s[k].x + 2.0 * s[1].x) / 3.0, (s[k].y + 2.0 * s[1].y) / 3.0)
                };
                block(near(0), near(2));
            }
        }
        taken.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut best: Option<f64> = None;
        let mut offer = |x: f64| {
            if best.is_none_or(|b| (x - mid).abs() < (b - mid).abs()) {
                best = Some(x);
            }
        };
        let mut free = least;
        for (a, b) in taken {
            if a >= free {
                offer(mid.clamp(free, a.min(most)));
            }
            free = free.max(b);
            if free > most {
                break;
            }
        }
        if free <= most {
            offer(mid.clamp(free, most));
        }
        best
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Real(usize),
    Dummy,
    Label,
    BorderL(usize),
    BorderR(usize),
}

#[derive(Debug, Clone)]
struct V {
    kind: Kind,
    /// How far it reaches to the left and to the right of its place.
    left: f64,
    right: f64,
    h: f64,
    rank: usize,
    parent: Option<usize>,
}

#[derive(Debug, Clone, Copy)]
struct Seg {
    from: usize,
    to: usize,
    weight: i64,
}

const NONE: usize = usize::MAX;

/// The place of every stand-in and node within its rank, and the left and
/// right border of every cluster.
type Placement = (Vec<f64>, HashMap<usize, (f64, f64)>);
/// The width kept free beside a node for an edge from the node to itself.
pub(crate) const LOOP_W: f64 = 30.0;

struct State<'a> {
    g: &'a Graph,
    vs: Vec<V>,
    segs: Vec<Seg>,
    layers: Vec<Vec<usize>>,
    preds: Vec<Vec<(usize, i64)>>,
    succs: Vec<Vec<(usize, i64)>>,
    /// Clusters that frame at least one node, with their rank span.
    span: HashMap<usize, (usize, usize)>,
    /// Scratch for sorting a rank: the weighted place of each node's
    /// neighbours on the rank that stays fixed.
    bary: Vec<Option<(f64, f64)>>,
    /// Whether nodes with the same average change places.
    swap_ties: bool,
    /// The clusters that are lanes, in their order.
    lanes: Vec<usize>,
    deadline: &'a Deadline,
}

/// An entry of a rank while it is being sorted: a node, or a cluster with
/// its members on that rank.
enum Item {
    Leaf(usize),
    Block {
        cluster: usize,
        left: usize,
        right: usize,
        items: Vec<Item>,
    },
}

impl State<'_> {
    /// Reads a rank as nested items; borders work as brackets.
    fn parse_layer(&self, layer: &[usize]) -> Vec<Item> {
        let mut stack: Vec<(usize, usize, Vec<Item>)> = Vec::new();
        let mut top: Vec<Item> = Vec::new();
        for &v in layer {
            match self.vs[v].kind {
                Kind::BorderL(c) => stack.push((c, v, Vec::new())),
                Kind::BorderR(_) => {
                    if let Some((cluster, left, items)) = stack.pop() {
                        let block = Item::Block {
                            cluster,
                            left,
                            right: v,
                            items,
                        };
                        match stack.last_mut() {
                            Some(s) => s.2.push(block),
                            None => top.push(block),
                        }
                    }
                }
                _ => match stack.last_mut() {
                    Some(s) => s.2.push(Item::Leaf(v)),
                    None => top.push(Item::Leaf(v)),
                },
            }
        }
        top
    }

    /// Sorts the items of one cluster on one rank by the average position of
    /// their neighbours. Returns the sum and count behind the average of all.
    fn sort_items(
        &self,
        parent: Option<usize>,
        items: Vec<Item>,
        bary: &[Option<(f64, f64)>],
        seq: &mut HashMap<Option<usize>, Vec<usize>>,
        out: &mut Vec<usize>,
    ) -> (f64, f64) {
        // Sort the insides first; each block then counts as one entry.
        struct Entry {
            flat: Vec<usize>,
            cluster: Option<usize>,
            sum: f64,
            weight: f64,
        }
        let mut entries: Vec<Entry> = Vec::with_capacity(items.len());
        for item in items {
            match item {
                Item::Leaf(v) => {
                    let (sum, weight) = bary[v].unwrap_or((0.0, 0.0));
                    entries.push(Entry {
                        flat: vec![v],
                        cluster: None,
                        sum,
                        weight,
                    });
                }
                Item::Block {
                    cluster,
                    left,
                    right,
                    items,
                } => {
                    let mut flat = vec![left];
                    let (sum, weight) = self.sort_items(Some(cluster), items, bary, seq, &mut flat);
                    flat.push(right);
                    entries.push(Entry {
                        flat,
                        cluster: Some(cluster),
                        sum,
                        weight,
                    });
                }
            }
        }
        // Entries without neighbours keep their place; the others are sorted
        // into the places that remain.
        let slots: Vec<usize> = (0..entries.len())
            .filter(|i| entries[*i].weight > 0.0)
            .collect();
        let mut sorted = slots.clone();
        sorted.sort_by(|a, b| {
            let ka = entries[*a].sum / entries[*a].weight;
            let kb = entries[*b].sum / entries[*b].weight;
            // Two with the same average stay as they are, or change places:
            // only trying tells which way gives fewer crossings.
            let tie = if self.swap_ties { b.cmp(a) } else { a.cmp(b) };
            ka.total_cmp(&kb).then(tie)
        });
        let mut order: Vec<usize> = (0..entries.len()).collect();
        for (slot, src) in slots.iter().zip(&sorted) {
            order[*slot] = *src;
        }
        // Clusters keep the order they have on the ranks sorted before.
        let known = seq.entry(parent).or_default();
        let block_slots: Vec<usize> = (0..order.len())
            .filter(|i| entries[order[*i]].cluster.is_some())
            .collect();
        if !block_slots.is_empty() {
            let cluster_at = |i: usize| entries[order[i]].cluster.unwrap_or(NONE);
            let seen_slots: Vec<usize> = block_slots
                .iter()
                .copied()
                .filter(|i| known.contains(&cluster_at(*i)))
                .collect();
            let mut seen_entries: Vec<usize> = seen_slots.iter().map(|i| order[*i]).collect();
            seen_entries.sort_by_key(|e| {
                let c = entries[*e].cluster.unwrap_or(NONE);
                known.iter().position(|k| *k == c).unwrap_or(NONE)
            });
            for (slot, e) in seen_slots.iter().zip(&seen_entries) {
                order[*slot] = *e;
            }
            // New clusters join the order after the one before them here.
            let mut before: Option<usize> = None;
            for &slot in &block_slots {
                let c = entries[order[slot]].cluster.unwrap_or(NONE);
                match known.iter().position(|k| *k == c) {
                    Some(_) => {}
                    None => {
                        let at = match before {
                            Some(b) => known
                                .iter()
                                .position(|k| *k == b)
                                .map_or(known.len(), |p| p + 1),
                            None => 0,
                        };
                        known.insert(at, c);
                    }
                }
                before = Some(c);
            }
        }
        let (mut sum, mut weight) = (0.0, 0.0);
        let mut taken: Vec<Option<Entry>> = entries.into_iter().map(Some).collect();
        for i in order {
            if let Some(e) = taken[i].take() {
                sum += e.sum;
                weight += e.weight;
                out.extend(e.flat);
            }
        }
        (sum, weight)
    }

    /// Sorts rank `r` by its neighbours on rank `fixed`, or only notes the
    /// order of its clusters if there is no such rank.
    fn sort_layer(
        &mut self,
        r: usize,
        fixed: Option<usize>,
        pos: &mut [usize],
        seq: &mut HashMap<Option<usize>, Vec<usize>>,
    ) {
        let layer = std::mem::take(&mut self.layers[r]);
        // One scratch list for all ranks: only the entries of this rank are
        // used, and they are cleared first.
        let mut bary = std::mem::take(&mut self.bary);
        bary.resize(self.vs.len(), None);
        for &v in &layer {
            bary[v] = None;
        }
        if let Some(f) = fixed {
            for &v in &layer {
                let near = if f < r {
                    &self.preds[v]
                } else {
                    &self.succs[v]
                };
                let (mut sum, mut weight) = (0.0, 0.0);
                for &(u, w) in near {
                    sum += pos[u] as f64 * w as f64;
                    weight += w as f64;
                }
                if weight > 0.0 {
                    bary[v] = Some((sum, weight));
                }
            }
        }
        let items = self.parse_layer(&layer);
        let mut out = Vec::with_capacity(layer.len());
        self.sort_items(None, items, &bary, seq, &mut out);
        // Nothing may be lost, whatever the brackets looked like.
        if out.len() != layer.len() {
            out = layer;
        }
        for (i, &v) in out.iter().enumerate() {
            pos[v] = i;
        }
        self.layers[r] = out;
        self.bary = bary;
    }

    /// How many pairs of edges cross between neighbouring ranks.
    fn crossings(&self, pos: &[usize]) -> u64 {
        let mut total = 0u64;
        let mut by_rank: Vec<Vec<(usize, usize)>> = vec![Vec::new(); self.layers.len()];
        for s in &self.segs {
            by_rank[self.vs[s.from].rank].push((pos[s.from], pos[s.to]));
        }
        for (r, pairs) in by_rank.iter_mut().enumerate() {
            if pairs.len() < 2 || r + 1 >= self.layers.len() {
                continue;
            }
            pairs.sort_unstable();
            // Count pairs whose lower ends are in the other order, with a
            // tree of partial sums over the lower rank.
            let size = self.layers[r + 1].len() + 1;
            let mut tree = vec![0u64; size + 1];
            let mut seen = 0u64;
            let mut i = 0;
            while i < pairs.len() {
                // Edges from the same upper node do not cross each other.
                let mut j = i;
                while j < pairs.len() && pairs[j].0 == pairs[i].0 {
                    let mut k = pairs[j].1 + 1;
                    let mut le = 0u64;
                    while k > 0 {
                        le += tree[k];
                        k &= k - 1;
                    }
                    total += seen - le;
                    j += 1;
                }
                for p in &pairs[i..j] {
                    let mut k = p.1 + 1;
                    while k <= size {
                        tree[k] += 1;
                        k += k.isolate_lowest_one();
                    }
                    seen += 1;
                }
                i = j;
            }
        }
        total
    }

    fn positions(&self) -> Vec<usize> {
        let mut pos = vec![0usize; self.vs.len()];
        for layer in &self.layers {
            for (i, &v) in layer.iter().enumerate() {
                pos[v] = i;
            }
        }
        pos
    }

    /// Step 4: few crossings.
    fn order(&mut self) -> Result<()> {
        let ranks = self.layers.len();
        if ranks < 2 {
            return Ok(());
        }
        let mut pos = self.positions();
        let mut best = self.layers.clone();
        let mut best_cross = self.crossings(&pos);
        let mut stale = 0;
        for round in 0..24 {
            if best_cross == 0 || stale >= 4 {
                break;
            }
            self.deadline.check()?;
            let mut seq: HashMap<Option<usize>, Vec<usize>> = HashMap::new();
            if !self.lanes.is_empty() {
                seq.insert(None, self.lanes.clone());
            }
            self.swap_ties = round % 4 >= 2;
            if round % 2 == 0 {
                self.sort_layer(0, None, &mut pos, &mut seq);
                for r in 1..ranks {
                    if r % 64 == 0 {
                        self.deadline.check()?;
                    }
                    self.sort_layer(r, Some(r - 1), &mut pos, &mut seq);
                }
            } else {
                self.sort_layer(ranks - 1, None, &mut pos, &mut seq);
                for r in (0..ranks - 1).rev() {
                    if r % 64 == 0 {
                        self.deadline.check()?;
                    }
                    self.sort_layer(r, Some(r + 1), &mut pos, &mut seq);
                }
            }
            let c = self.crossings(&pos);
            if c < best_cross {
                best_cross = c;
                best.clone_from(&self.layers);
                stale = 0;
            } else {
                stale += 1;
            }
        }
        self.layers = best;
        Ok(())
    }

    /// The least room between two neighbours on a rank, edge to edge.
    fn gap(&self, a: usize, b: usize) -> f64 {
        let g = self.g;
        use Kind::{BorderL, BorderR, Dummy};
        // In a layout that runs sideways the title lies across the ranks,
        // at the start of the cluster.
        let title = |c: usize| {
            if g.dir.horizontal() {
                g.nodes[c].title_h
            } else {
                0.0
            }
        };
        match (self.vs[a].kind, self.vs[b].kind) {
            (BorderR(a), BorderL(b)) if self.lanes.contains(&a) && self.lanes.contains(&b) => 0.0,
            (BorderL(c), BorderR(_)) => 2.0 * g.cluster_pad + title(c),
            (BorderL(c), _) => g.cluster_pad + title(c),
            (_, BorderR(_)) => g.cluster_pad,
            (BorderR(_), BorderL(_)) => g.node_sep,
            (BorderR(_), Dummy) | (Dummy, BorderL(_)) => g.node_sep / 2.0,
            (BorderR(_), _) | (_, BorderL(_)) => g.node_sep,
            (Dummy, Dummy) => g.edge_sep,
            (Dummy, _) | (_, Dummy) => (g.edge_sep + g.node_sep) / 2.0,
            _ => g.node_sep,
        }
    }

    /// Step 5: places within the ranks. Returns the place of every stand-in
    /// and node, and the left and right border of every cluster.
    ///
    /// With `straight`, the stand-ins of one long edge share one place, so
    /// the middle of the edge is a straight line and the problem is much
    /// smaller. That can contradict itself, for example where an edge has to
    /// go round a cluster; then this fails and the caller asks again without.
    fn place_x(&self, straight: bool) -> Result<Placement> {
        let nv = self.vs.len();
        let inner = |v: usize| matches!(self.vs[v].kind, Kind::Dummy | Kind::Label);
        // For a stand-in, the stand-in one rank up that it stands under.
        let mut under = vec![NONE; nv];
        if straight {
            let mut pos = vec![0usize; nv];
            for layer in &self.layers {
                for (i, &v) in layer.iter().enumerate() {
                    pos[v] = i;
                }
            }
            let mut by_rank: Vec<Vec<(usize, usize, usize)>> = vec![Vec::new(); self.layers.len()];
            for s in &self.segs {
                let (a, b) = if self.vs[s.from].rank <= self.vs[s.to].rank {
                    (s.from, s.to)
                } else {
                    (s.to, s.from)
                };
                if inner(a) && inner(b) && self.vs[a].rank + 1 == self.vs[b].rank {
                    by_rank[self.vs[a].rank].push((pos[a], pos[b], b));
                    under[b] = a;
                }
            }
            // Of pieces that cross, only one can be upright.
            for list in &mut by_rank {
                list.sort_unstable();
                let mut reach: Option<usize> = None;
                for &(_, lower, b) in list.iter() {
                    if reach.is_some_and(|r| lower <= r) {
                        under[b] = NONE;
                    } else {
                        reach = Some(lower);
                    }
                }
            }
        }
        // One variable for each node that is not a border, then two for each
        // cluster, then one for each piece of an edge that may slant.
        let mut var = vec![NONE; nv];
        let mut count = 0;
        for layer in &self.layers {
            for &v in layer {
                if matches!(self.vs[v].kind, Kind::BorderL(_) | Kind::BorderR(_)) {
                    continue;
                }
                if under[v] != NONE && var[under[v]] != NONE {
                    var[v] = var[under[v]];
                } else {
                    under[v] = NONE;
                    var[v] = count;
                    count += 1;
                }
            }
        }
        // Nodes that are on no rank still need a variable.
        for (v, vv) in self.vs.iter().enumerate() {
            if var[v] == NONE && !matches!(vv.kind, Kind::BorderL(_) | Kind::BorderR(_)) {
                var[v] = count;
                count += 1;
            }
        }
        let mut clusters: Vec<usize> = self.span.keys().copied().collect();
        clusters.sort_unstable();
        let mut left_var = HashMap::new();
        for &c in &clusters {
            left_var.insert(c, count);
            count += 2;
        }
        for (v, vv) in self.vs.iter().enumerate() {
            match vv.kind {
                Kind::BorderL(c) => var[v] = left_var[&c],
                Kind::BorderR(c) => var[v] = left_var[&c] + 1,
                _ => {}
            }
        }
        let mut edges: Vec<ns::Edge> = Vec::new();
        let sep = |a: usize, b: usize| {
            (self.vs[a].right + self.vs[b].left + self.gap(a, b)).ceil() as i64
        };
        for layer in &self.layers {
            for pair in layer.windows(2) {
                edges.push(ns::Edge {
                    tail: var[pair[0]],
                    head: var[pair[1]],
                    minlen: sep(pair[0], pair[1]),
                    weight: 0,
                });
            }
        }
        for &c in &clusters {
            let n = &self.g.nodes[c];
            let title = if self.g.dir.horizontal() {
                n.title_h
            } else {
                n.title_w
            };
            edges.push(ns::Edge {
                tail: left_var[&c],
                head: left_var[&c] + 1,
                minlen: (title + 2.0 * self.g.cluster_pad).ceil().max(1.0) as i64,
                weight: 1,
            });
        }
        for s in &self.segs {
            if under[s.from] == s.to || under[s.to] == s.from {
                // The two ends share a variable: the piece is upright.
                continue;
            }
            let real = |v: usize| matches!(self.vs[v].kind, Kind::Real(_));
            let omega = match (real(s.from), real(s.to)) {
                (true, true) => 1,
                (false, false) => 8,
                _ => 2,
            };
            let aux = count;
            count += 1;
            for end in [s.from, s.to] {
                edges.push(ns::Edge {
                    tail: aux,
                    head: var[end],
                    minlen: 0,
                    weight: omega * s.weight.max(1),
                });
            }
        }
        let solved = ns::solve(count, &edges, 20_000, self.deadline)?;
        let mut x: Vec<f64> = (0..nv).map(|v| solved[var[v]] as f64).collect();

        // A node between an even number of neighbours may stand anywhere
        // between the two middle ones at the same cost; put it in the middle.
        for pass in 0..4 {
            let down = pass % 2 == 0;
            let ranks: Vec<usize> = if down {
                (0..self.layers.len()).collect()
            } else {
                (0..self.layers.len()).rev().collect()
            };
            for r in ranks {
                let layer = &self.layers[r];
                for (i, &v) in layer.iter().enumerate() {
                    // Stand-ins stay where the solver put them: it keeps
                    // long edges straight.
                    if !matches!(self.vs[v].kind, Kind::Real(_)) {
                        continue;
                    }
                    let mut near: Vec<f64> = Vec::new();
                    for &(u, w) in self.preds[v].iter().chain(&self.succs[v]) {
                        for _ in 0..w.clamp(1, 4) {
                            near.push(x[u]);
                        }
                    }
                    if near.len() < 2 {
                        continue;
                    }
                    near.sort_by(f64::total_cmp);
                    let (lo, hi) = if near.len().is_multiple_of(2) {
                        (near[near.len() / 2 - 1], near[near.len() / 2])
                    } else {
                        (near[near.len() / 2], near[near.len() / 2])
                    };
                    if x[v] < lo - 0.5 || x[v] > hi + 0.5 {
                        continue;
                    }
                    let mut min = f64::NEG_INFINITY;
                    let mut max = f64::INFINITY;
                    if i > 0 {
                        min = x[layer[i - 1]] + sep(layer[i - 1], v) as f64;
                    }
                    if i + 1 < layer.len() {
                        max = x[layer[i + 1]] - sep(v, layer[i + 1]) as f64;
                    }
                    if min > max {
                        continue;
                    }
                    let (from, to) = (min.max(lo), max.min(hi));
                    if from <= to {
                        x[v] = ((lo + hi) / 2.0).round().clamp(from, to);
                    }
                }
            }
        }
        let mut borders = HashMap::new();
        for &c in &clusters {
            let l = solved[left_var[&c]] as f64;
            let r = solved[left_var[&c] + 1] as f64;
            borders.insert(c, (l, r));
        }
        Ok((x, borders))
    }
}

impl Default for Graph {
    fn default() -> Self {
        Self {
            nodes: Vec::new(),
            edges: Vec::new(),
            dir: Dir::default(),
            node_sep: 50.0,
            rank_sep: 50.0,
            edge_sep: 20.0,
            cluster_pad: 15.0,
            lanes: false,
            compact: false,
            max_points: crate::limits::Limits::default().max_layout_points,
        }
    }
}

fn too_many_points(g: &Graph) -> crate::error::Error {
    crate::error::Error::limit(
        "the number of points the layout places (nodes, long edges and subgraphs on every rank they pass)",
        g.max_points,
    )
}

/// The parent of every node. Parents that are not clusters, or that form a
/// ring, are left out.
pub fn parents(g: &Graph) -> Vec<Option<usize>> {
    let n = g.nodes.len();
    let mut parent: Vec<Option<usize>> = g
        .nodes
        .iter()
        .enumerate()
        .map(|(i, nd)| {
            nd.parent
                .filter(|p| *p < n && *p != i && g.nodes[*p].cluster)
        })
        .collect();
    for i in 0..n {
        // Cut rings of parents.
        let mut steps = 0;
        let mut p = parent[i];
        while let Some(q) = p {
            steps += 1;
            if steps > n {
                parent[i] = None;
                break;
            }
            p = parent[q];
        }
    }
    parent
}

/// Which way things run in a graph whose clusters ask for directions.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Flows {
    /// For every node and cluster, the direction of what it stands among.
    pub around: Vec<Dir>,
    /// The clusters that are laid out on their own, in their direction.
    pub alone: Vec<bool>,
    /// For every node and cluster, the clusters around it that are laid out
    /// on their own: the innermost and the outermost.
    home: Vec<Option<(usize, usize)>>,
}

/// Finds the direction of every part of a graph. A cluster gets the direction
/// it asks for if no edge leads from something in it to something outside;
/// an edge to the cluster itself is no hindrance. A cluster with such an edge
/// is laid out on its own in any direction, for the edge is to meet the frame
/// and not one of the nodes in it. Sizes do not matter.
pub fn flows(g: &Graph) -> Flows {
    let n = g.nodes.len();
    let mut out = Flows {
        around: vec![g.dir; n],
        alone: vec![false; n],
        home: vec![None; n],
    };
    // The clusters that edges end at.
    let mut met = vec![false; n];
    for e in g.edges.iter().filter(|e| e.from < n && e.to < n) {
        for i in [e.from, e.to] {
            met[i] = g.nodes[i].cluster;
        }
    }
    if (g.nodes.iter().zip(&met)).all(|(nd, met)| !met && (!nd.cluster || nd.dir.is_none())) {
        return out;
    }
    let parent = parents(g);
    let above = |i: usize| std::iter::successors(parent[i], |p| parent[*p]);
    let mut alone: Vec<bool> = (g.nodes.iter().zip(&parent))
        .map(|(nd, up)| nd.cluster && !(g.lanes && up.is_none()))
        .collect();
    let mut full = vec![false; n];
    for up in parent.iter().flatten() {
        full[*up] = true;
    }
    for (a, full) in alone.iter_mut().zip(full) {
        *a &= full;
    }
    for e in &g.edges {
        if e.from >= n || e.to >= n {
            continue;
        }
        let (a, b): (Vec<usize>, Vec<usize>) = (above(e.from).collect(), above(e.to).collect());
        for (here, there) in [(&a, &b), (&b, &a)] {
            for c in here.iter().filter(|c| !there.contains(c)) {
                alone[*c] = false;
            }
        }
    }
    let mut order: Vec<(usize, usize)> = (0..n).map(|i| (above(i).count(), i)).collect();
    order.sort_unstable();
    for (_, i) in order {
        if let Some(up) = parent[i] {
            if alone[up] {
                out.around[i] = g.nodes[up].dir.unwrap_or(out.around[up]);
                out.home[i] = Some((up, out.home[up].map_or(up, |h| h.1)));
            } else {
                out.around[i] = out.around[up];
                out.home[i] = out.home[up];
            }
        }
        // One that runs the way of its surroundings is nothing special.
        alone[i] &= met[i] || g.nodes[i].dir.is_some_and(|d| d != out.around[i]);
    }
    out.alone = alone;
    out
}

impl Flows {
    /// What stands for `i` in the layout that the cluster `frame` is part
    /// of: `i`, or the outermost cluster in `frame` that is laid out on its
    /// own and has `i` in it.
    pub fn stands_for(&self, i: usize, frame: usize) -> usize {
        let mut at = i;
        while let Some((up, _)) = self.home[at] {
            if up == frame || self.home[frame].is_some_and(|h| h.0 == up) {
                break;
            }
            at = up;
        }
        at
    }
}

/// Lays out a graph. Parents that are not clusters, or that form a ring, are
/// ignored; edge ends that do not exist make the edge a point at the origin.
/// Clusters with a direction of their own are laid out first, each as a graph
/// of its own, and then stand in the graph around them as one node.
pub fn layout(g: &Graph, deadline: &Deadline) -> Result<Placed> {
    let mut left = g.max_points;
    if g.compact {
        return packed(g, &mut left, deadline);
    }
    nested(g, &mut left, deadline)
}

/// Lays the parts of a graph that nothing joins out on their own, and puts
/// them side by side in as many rows as it takes to be about as wide as high.
fn packed(g: &Graph, left: &mut usize, deadline: &Deadline) -> Result<Placed> {
    let n = g.nodes.len();
    // Every part has a name: the first of its nodes.
    let mut name: Vec<usize> = (0..n).collect();
    fn find(name: &mut [usize], mut i: usize) -> usize {
        while name[i] != i {
            name[i] = name[name[i]];
            i = name[i];
        }
        i
    }
    let parent = parents(g);
    let up = (parent.iter().enumerate()).filter_map(|(i, p)| Some((i, (*p)?)));
    let along = (g.edges.iter())
        .filter(|e| e.from < n && e.to < n)
        .map(|e| (e.from, e.to));
    for (a, b) in up.chain(along) {
        let (a, b) = (find(&mut name, a), find(&mut name, b));
        name[a.max(b)] = a.min(b);
    }
    let mut parts: BTreeMap<usize, (Vec<usize>, Vec<usize>)> = BTreeMap::new();
    for i in 0..n {
        let k = find(&mut name, i);
        parts.entry(k).or_default().0.push(i);
    }
    if parts.len() < 2 {
        return nested(g, left, deadline);
    }
    for (ei, e) in g.edges.iter().enumerate() {
        if e.from < n && e.to < n {
            let k = find(&mut name, e.from);
            parts.entry(k).or_default().1.push(ei);
        }
    }
    let mut place = vec![NONE; n];
    let mut done = Vec::with_capacity(parts.len());
    for (nodes, edges) in parts.into_values() {
        deadline.check()?;
        for (k, &i) in nodes.iter().enumerate() {
            place[i] = k;
        }
        let sub = Graph {
            nodes: (nodes.iter())
                .map(|&i| Node {
                    parent: parent[i].map(|p| place[p]),
                    ..g.nodes[i].clone()
                })
                .collect(),
            edges: (edges.iter())
                .map(|&ei| Edge {
                    from: place[g.edges[ei].from],
                    to: place[g.edges[ei].to],
                    ..g.edges[ei].clone()
                })
                .collect(),
            ..*g
        };
        done.push((nodes, edges, nested(&sub, left, deadline)?));
    }
    // Rows run across the ranks.
    let horiz = g.dir.horizontal();
    let size = |p: &Placed| {
        if horiz {
            (p.height, p.width)
        } else {
            (p.width, p.height)
        }
    };
    let sep = g.node_sep;
    let (mut widest, mut area) = (0.0f64, 0.0);
    for (_, _, p) in &done {
        let (w, h) = size(p);
        widest = widest.max(w);
        area += (w + sep) * (h + sep);
    }
    // Few small things stand in one row, as everywhere.
    let most = widest.max((area * 1.6f64).sqrt()).max(800.0);
    let mut out = Placed {
        nodes: vec![Rect::default(); n],
        edges: vec![Route::default(); g.edges.len()],
        width: 0.0,
        height: 0.0,
    };
    let (mut breadth, mut length, mut at) = (0.0f64, 0.0, 0);
    while at < done.len() {
        let (mut end, mut w, mut h) = (at, 0.0, 0.0f64);
        while end < done.len() {
            let (pw, ph) = size(&done[end].2);
            if end > at && w + sep + pw > most {
                break;
            }
            w += pw + if end > at { sep } else { 0.0 };
            h = h.max(ph);
            end += 1;
        }
        let mut x = 0.0;
        for (nodes, edges, p) in &mut done[at..end] {
            let (pw, ph) = size(p);
            // The first ranks of a row stand in one line.
            let back = if matches!(g.dir, Dir::Bt | Dir::Rl) {
                h - ph
            } else {
                0.0
            };
            let by = if horiz {
                Point::new(length + back, x)
            } else {
                Point::new(x, length + back)
            };
            for (k, &i) in nodes.iter().enumerate() {
                let r = p.nodes[k];
                out.nodes[i] = Rect::new(r.x + by.x, r.y + by.y, r.w, r.h);
            }
            for (k, &ei) in edges.iter().enumerate() {
                let mut route = std::mem::take(&mut p.edges[k]);
                for q in route.points.iter_mut().chain(&mut route.label) {
                    *q = *q + by;
                }
                out.edges[ei] = route;
            }
            x += pw + sep;
        }
        breadth = breadth.max(w);
        length += h + g.rank_sep;
        at = end;
    }
    length -= g.rank_sep;
    (out.width, out.height) = if horiz {
        (length, breadth)
    } else {
        (breadth, length)
    };
    Ok(out)
}

/// Moves nodes without edges to ranks where their cluster has room. Clusters
/// in which nothing has edges get a block of a few rows.
fn fill_ranks(
    rank: &mut [i64],
    step: i64,
    linked: &[bool],
    // For each node the clusters around it, the nearest first.
    around: &[Vec<usize>],
    width: &dyn Fn(usize) -> f64,
    height: &dyn Fn(usize) -> f64,
) {
    // The ranks every cluster takes because of edges.
    let mut span: HashMap<usize, (i64, i64)> = HashMap::new();
    for (k, r) in rank.iter().enumerate().filter(|(k, _)| linked[*k]) {
        for &c in &around[k] {
            let s = span.entry(c).or_insert((*r, *r));
            *s = (s.0.min(*r), s.1.max(*r));
        }
    }
    let mut free: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for k in (0..rank.len()).filter(|k| !linked[*k]) {
        if let Some(&c) = around[k].first() {
            free.entry(c).or_default().push(k);
        }
    }
    for (c, list) in free {
        // How wide every rank of the cluster is already.
        let mut used: BTreeMap<i64, f64> = BTreeMap::new();
        let mut area: f64 = list.iter().map(|&k| width(k) * height(k)).sum();
        for k in (0..rank.len()).filter(|k| linked[*k] && around[*k].contains(&c)) {
            *used.entry(rank[k]).or_default() += width(k);
            area += width(k) * height(k);
        }
        let (lo, hi) = match span.get(&c) {
            Some(s) => *s,
            // It starts where the nearest cluster with edges around it does.
            None => {
                let lo = (around[list[0]].iter())
                    .find_map(|c| span.get(c))
                    .map_or(0, |s| s.0);
                (lo, lo)
            }
        };
        let most = (list.iter().map(|&k| width(k)))
            .chain(used.values().copied())
            .fold((area * 2.0).sqrt(), f64::max);
        let mut last = hi;
        for k in list {
            let w = width(k);
            let mut r = lo;
            while r <= last && used.get(&r).copied().unwrap_or(0.0) + w > most + 1.0 {
                r += step;
            }
            last = last.max(r);
            *used.entry(r).or_default() += w;
            rank[k] = r;
        }
    }
}

fn nested(g: &Graph, left: &mut usize, deadline: &Deadline) -> Result<Placed> {
    let flow = flows(g);
    if !flow.alone.contains(&true) {
        return flat(g, left, deadline);
    }
    deadline.check()?;
    let n = g.nodes.len();
    let parent = parents(g);
    // Every node and edge belongs to the outermost cluster on its own around
    // it, or to the graph that is left: a list of nodes and one of edges.
    let mut parts: BTreeMap<Option<usize>, (Vec<usize>, Vec<usize>)> = BTreeMap::new();
    let part = |i: usize| flow.home[i].map(|h| h.1);
    for i in 0..n {
        parts.entry(part(i)).or_default().0.push(i);
    }
    for (ei, e) in g.edges.iter().enumerate() {
        if e.from < n && e.to < n {
            parts.entry(part(e.from)).or_default().1.push(ei);
        }
    }
    let mut out = Placed {
        nodes: vec![Rect::default(); n],
        edges: vec![Route::default(); g.edges.len()],
        width: 0.0,
        height: 0.0,
    };
    let mut place = vec![NONE; n];
    let mut inner: BTreeMap<usize, Placed> = BTreeMap::new();
    // The graph that is left comes last: it needs the sizes of the others.
    let outer = parts.remove(&None).unwrap_or_default();
    let all = (parts.iter().map(|(c, p)| (*c, p))).chain([(None, &outer)]);
    for (c, (nodes, edges)) in all {
        for (k, &i) in nodes.iter().enumerate() {
            place[i] = k;
        }
        let sub = Graph {
            nodes: (nodes.iter())
                .map(|&i| {
                    let mut nd = g.nodes[i].clone();
                    nd.parent = parent[i].filter(|p| Some(*p) != c).map(|p| place[p]);
                    if let Some(done) = inner.get(&i) {
                        nd.cluster = false;
                        nd.dir = None;
                        nd.core = None;
                        nd.before = None;
                        nd.w = done.width.max(nd.title_w) + 2.0 * g.cluster_pad;
                        nd.h = done.height + nd.title_h + 2.0 * g.cluster_pad;
                    }
                    nd
                })
                .collect(),
            edges: (edges.iter())
                .map(|&ei| {
                    let e = &g.edges[ei];
                    Edge {
                        from: place[e.from],
                        to: place[e.to],
                        ..e.clone()
                    }
                })
                .collect(),
            dir: match c {
                Some(c) => g.nodes[c].dir.unwrap_or(flow.around[c]),
                None => g.dir,
            },
            lanes: g.lanes && c.is_none(),
            ..*g
        };
        let mut done = nested(&sub, left, deadline)?;
        if let Some(c) = c {
            // The parts of it are moved into place when its own is known.
            for (k, &i) in nodes.iter().enumerate() {
                out.nodes[i] = done.nodes[k];
            }
            for (k, &ei) in edges.iter().enumerate() {
                out.edges[ei] = std::mem::take(&mut done.edges[k]);
            }
            inner.insert(c, done);
            continue;
        }
        for (k, &i) in nodes.iter().enumerate() {
            out.nodes[i] = done.nodes[k];
        }
        for (k, &ei) in edges.iter().enumerate() {
            out.edges[ei] = std::mem::take(&mut done.edges[k]);
        }
        (out.width, out.height) = (done.width, done.height);
    }
    for (c, done) in &inner {
        let r = out.nodes[*c];
        let by = Point::new(
            r.center().x - done.width / 2.0,
            r.y + g.cluster_pad + g.nodes[*c].title_h,
        );
        let Some((nodes, edges)) = parts.get(&Some(*c)) else {
            continue;
        };
        for &i in nodes {
            out.nodes[i].x += by.x;
            out.nodes[i].y += by.y;
        }
        for &ei in edges {
            let route = &mut out.edges[ei];
            for p in route.points.iter_mut().chain(&mut route.label) {
                p.x += by.x;
                p.y += by.y;
            }
        }
    }
    Ok(out)
}

/// Lays out a graph in one direction.
fn flat(g: &Graph, left: &mut usize, deadline: &Deadline) -> Result<Placed> {
    let n = g.nodes.len();
    let horiz = g.dir.horizontal();
    let mut out = Placed {
        nodes: vec![Rect::default(); n],
        edges: vec![Route::default(); g.edges.len()],
        width: 0.0,
        height: 0.0,
    };
    if n == 0 {
        return Ok(out);
    }

    // --- The tree of clusters -------------------------------------------
    let parent = parents(g);
    let ancestors = |i: usize| -> Vec<usize> {
        let mut v = Vec::new();
        let mut p = parent[i];
        while let Some(q) = p {
            v.push(q);
            p = parent[q];
        }
        v
    };
    let mut has_members = vec![false; n];
    for (i, node) in g.nodes.iter().enumerate() {
        if !node.cluster {
            for a in ancestors(i) {
                has_members[a] = true;
            }
        }
    }
    // A cluster without nodes in it is laid out as a node of its title's size.
    // An empty cluster inside an empty cluster would be lost; lift such
    // clusters to count as members.
    for i in 0..n {
        if g.nodes[i].cluster && !has_members[i] {
            for a in ancestors(i) {
                has_members[a] = true;
            }
        }
    }
    let is_leaf_final: Vec<bool> = (0..n)
        .map(|i| !g.nodes[i].cluster || !has_members[i])
        .collect();
    let pad = g.cluster_pad;
    let size = |i: usize| -> (f64, f64) {
        let nd = &g.nodes[i];
        let (w, h) = if nd.cluster {
            (nd.title_w + 2.0 * pad, nd.title_h + 2.0 * pad)
        } else {
            (nd.w.max(0.0), nd.h.max(0.0))
        };
        if horiz { (h, w) } else { (w, h) }
    };
    // The part of a node that edges attach to.
    let core = |i: usize| -> (f64, f64) {
        let (w, h) = size(i);
        match g.nodes[i].core {
            Some((cw, ch)) if !g.nodes[i].cluster => {
                let (cw, ch) = if horiz { (ch, cw) } else { (cw, ch) };
                (cw.clamp(0.0, w), ch.clamp(0.0, h))
            }
            _ => (w, h),
        }
    };
    // How far a node reaches to the left of the middle of that part.
    let before = |i: usize| -> f64 {
        let ((w, _), (cw, _)) = (size(i), core(i));
        match g.nodes[i].before {
            Some(b) if g.nodes[i].core.is_some() => (b + cw / 2.0).clamp(cw / 2.0, w - cw / 2.0),
            _ => w / 2.0,
        }
    };
    // The node that stands for a cluster when an edge ends at the cluster.
    let mut first_leaf = vec![NONE; n];
    for i in 0..n {
        if is_leaf_final[i] {
            first_leaf[i] = i;
            for a in ancestors(i) {
                if first_leaf[a] == NONE {
                    first_leaf[a] = i;
                }
            }
        }
    }

    // --- Leaves and their edges -----------------------------------------
    let leaves: Vec<usize> = (0..n).filter(|i| is_leaf_final[*i]).collect();
    let mut leaf_index = vec![NONE; n];
    for (k, &i) in leaves.iter().enumerate() {
        leaf_index[i] = k;
    }
    // (tail leaf, head leaf, edge index, reversed)
    let mut links: Vec<(usize, usize, usize, bool)> = Vec::new();
    let mut loops: Vec<(usize, usize)> = Vec::new();
    for (ei, e) in g.edges.iter().enumerate() {
        if e.from >= n || e.to >= n {
            continue;
        }
        let (a, b) = (first_leaf[e.from], first_leaf[e.to]);
        if a == NONE || b == NONE {
            continue;
        }
        if a == b {
            loops.push((a, ei));
        } else {
            links.push((leaf_index[a], leaf_index[b], ei, false));
        }
    }
    let ln = leaves.len();
    // Room for edges from a node to itself. They hang beside the node, each
    // around the ones before it, with its label after it.
    let mut loop_extra = vec![0.0f64; n];
    let mut loop_half = vec![0.0f64; n];
    let mut loop_count = vec![0usize; n];
    // For each loop: where it starts beside the node and how far it reaches
    // from the middle of the node along the rank.
    let mut loop_place: Vec<(f64, f64)> = Vec::with_capacity(loops.len());
    for &(i, ei) in &loops {
        let e = &g.edges[ei];
        let (lw, lh) = if horiz {
            (e.label_h, e.label_w)
        } else {
            (e.label_w, e.label_h)
        };
        let reach = if loop_extra[i] == 0.0 {
            let (_, h) = core(i);
            (h / 4.0).min(12.0)
        } else {
            loop_half[i]
        };
        loop_place.push((loop_extra[i], reach));
        loop_extra[i] += loop_step(lw);
        // The next loop around this one clears its label.
        loop_half[i] = reach.max(lh / 2.0).max(reach + e.clear.clamp(0.0, 1000.0)) + 6.0;
        loop_count[i] += 1;
    }

    // --- Step 1: no cycles ----------------------------------------------
    let mut out_edges: Vec<Vec<usize>> = vec![Vec::new(); ln];
    for (li, l) in links.iter().enumerate() {
        out_edges[l.0].push(li);
    }
    let mut state = vec![0u8; ln];
    for start in 0..ln {
        if state[start] != 0 {
            continue;
        }
        let mut stack: Vec<(usize, usize)> = vec![(start, 0)];
        state[start] = 1;
        while let Some(top) = stack.len().checked_sub(1) {
            let (v, next) = stack[top];
            if let Some(&li) = out_edges[v].get(next) {
                stack[top].1 += 1;
                let head = if links[li].3 {
                    links[li].0
                } else {
                    links[li].1
                };
                match state[head] {
                    0 => {
                        state[head] = 1;
                        stack.push((head, 0));
                    }
                    1 => {
                        let l = &mut links[li];
                        if !l.3 {
                            std::mem::swap(&mut l.0, &mut l.1);
                            l.3 = true;
                        }
                    }
                    _ => {}
                }
            } else {
                state[v] = 2;
                stack.pop();
            }
        }
    }

    // --- Step 2: ranks --------------------------------------------------
    let any_label = g.edges.iter().any(|e| e.label_w > 0.0 || e.label_h > 0.0);
    let factor: i64 = if any_label { 2 } else { 1 };
    let ns_edges: Vec<ns::Edge> = links
        .iter()
        .map(|l| ns::Edge {
            tail: l.0,
            head: l.1,
            minlen: i64::from(g.edges[l.2].minlen.clamp(1, 64)) * factor,
            weight: i64::from(g.edges[l.2].weight.clamp(1, 1000)),
        })
        .collect();
    let mut rank = ns::solve(ln, &ns_edges, 10_000, deadline)?;
    if g.compact {
        let mut linked = vec![false; ln];
        for l in &links {
            linked[l.0] = true;
            linked[l.1] = true;
        }
        let around: Vec<Vec<usize>> = leaves.iter().map(|&i| ancestors(i)).collect();
        fill_ranks(
            &mut rank,
            factor,
            &linked,
            &around,
            &|k| size(leaves[k]).0 + g.node_sep,
            &|k| size(leaves[k]).1 + g.rank_sep,
        );
    }
    let max_rank = rank.iter().copied().max().unwrap_or(0) as usize;

    // --- Step 3: stand-ins ----------------------------------------------
    let mut vs: Vec<V> = Vec::with_capacity(ln);
    for (k, &i) in leaves.iter().enumerate() {
        let (w, h) = size(i);
        vs.push(V {
            kind: Kind::Real(i),
            left: before(i),
            // A node with room around its middle has kept room for its
            // loops itself.
            right: w - before(i)
                + if g.nodes[i].core.is_some() {
                    0.0
                } else {
                    loop_extra[i]
                },
            // More than one loop reaches further than the node is tall.
            h: if loop_count[i] > 1 {
                h.max(2.0 * loop_half[i])
            } else {
                h
            },
            rank: rank[k] as usize,
            parent: parent[i],
        });
    }
    let mut span: HashMap<usize, (usize, usize)> = HashMap::new();
    for (k, &i) in leaves.iter().enumerate() {
        let r = rank[k] as usize;
        for a in ancestors(i) {
            let s = span.entry(a).or_insert((r, r));
            s.0 = s.0.min(r);
            s.1 = s.1.max(r);
        }
    }
    let mut lanes: Vec<usize> = Vec::new();
    if g.lanes {
        lanes = (span.keys().copied())
            .filter(|c| parent[*c].is_none())
            .collect();
        lanes.sort_unstable();
        for c in &lanes {
            span.insert(*c, (0, max_rank));
        }
    }
    let mut segs: Vec<Seg> = Vec::new();
    // For every link the nodes and stand-ins it runs through.
    let mut chains: Vec<Vec<usize>> = Vec::with_capacity(links.len());
    for l in &links {
        let e = &g.edges[l.2];
        let (rt, rh) = (rank[l.0] as usize, rank[l.1] as usize);
        let has_label = e.label_w > 0.0 || e.label_h > 0.0;
        let mid = (rt + rh) / 2;
        let anc_t = ancestors(leaves[l.0]);
        let anc_h = ancestors(leaves[l.1]);
        let common = anc_t.iter().find(|a| anc_h.contains(a)).copied();
        let weight = i64::from(e.weight.clamp(1, 1000));
        let mut chain = vec![l.0];
        let mut prev = l.0;
        for r in rt + 1..rh {
            let mut p = common;
            let mut found = false;
            for &c in &anc_t {
                if Some(c) == common {
                    break;
                }
                if span.get(&c).is_some_and(|s| r <= s.1) {
                    p = Some(c);
                    found = true;
                    break;
                }
            }
            if !found {
                for &c in &anc_h {
                    if Some(c) == common {
                        break;
                    }
                    if span.get(&c).is_some_and(|s| r >= s.0) {
                        p = Some(c);
                        break;
                    }
                }
            }
            let (kind, w, h) = if has_label && r == mid {
                let (w, h) = if horiz {
                    (e.label_h, e.label_w)
                } else {
                    (e.label_w, e.label_h)
                };
                (Kind::Label, w, h)
            } else {
                (Kind::Dummy, 0.0, 0.0)
            };
            let d = vs.len();
            if vs.len() >= *left {
                return Err(too_many_points(g));
            }
            vs.push(V {
                kind,
                left: w / 2.0,
                right: w / 2.0,
                h,
                rank: r,
                parent: p,
            });
            segs.push(Seg {
                from: prev,
                to: d,
                weight,
            });
            chain.push(d);
            prev = d;
        }
        segs.push(Seg {
            from: prev,
            to: l.1,
            weight,
        });
        chain.push(l.1);
        chains.push(chain);
    }
    deadline.check()?;

    // --- Initial order: depth first, clusters kept together ---------------
    let nv_plain = vs.len();
    let mut succs: Vec<Vec<(usize, i64)>> = vec![Vec::new(); nv_plain];
    let mut preds: Vec<Vec<(usize, i64)>> = vec![Vec::new(); nv_plain];
    for s in &segs {
        succs[s.from].push((s.to, s.weight));
        preds[s.to].push((s.from, s.weight));
    }
    let mut init = vec![NONE; nv_plain];
    let mut counter = 0usize;
    let mut starts: Vec<usize> = (0..ln).collect();
    starts.sort_by_key(|v| (vs[*v].rank, *v));
    for s in starts {
        if init[s] != NONE {
            continue;
        }
        let mut stack = vec![s];
        while let Some(v) = stack.pop() {
            if init[v] != NONE {
                continue;
            }
            init[v] = counter;
            counter += 1;
            for &(o, _) in succs[v].iter().rev() {
                if init[o] == NONE {
                    stack.push(o);
                }
            }
        }
    }
    for slot in init.iter_mut().take(nv_plain) {
        if *slot == NONE {
            *slot = counter;
            counter += 1;
        }
    }
    let mut cluster_key: HashMap<usize, i64> = HashMap::new();
    for v in 0..nv_plain {
        let mut p = vs[v].parent;
        while let Some(c) = p {
            let k = cluster_key.entry(c).or_insert(i64::MAX);
            *k = (*k).min(init[v] as i64);
            p = parent[c];
        }
    }
    for (i, c) in lanes.iter().enumerate() {
        cluster_key.insert(*c, i as i64 - lanes.len() as i64);
    }
    // Borders: one pair for each cluster on each rank it spans.
    let mut clusters: Vec<usize> = span.keys().copied().collect();
    clusters.sort_unstable();
    for &c in &clusters {
        let (lo, hi) = span[&c];
        for r in lo..=hi {
            for kind in [Kind::BorderL(c), Kind::BorderR(c)] {
                if vs.len() >= *left {
                    return Err(too_many_points(g));
                }
                vs.push(V {
                    kind,
                    left: 0.0,
                    right: 0.0,
                    h: 0.0,
                    rank: r,
                    parent: Some(c),
                });
            }
        }
    }
    let nv = vs.len();
    succs.resize(nv, Vec::new());
    preds.resize(nv, Vec::new());
    let path_key = |v: usize| -> Vec<i64> {
        let mut chain_c = Vec::new();
        let mut p = vs[v].parent;
        while let Some(c) = p {
            chain_c.push(c);
            p = parent[c];
        }
        let mut key: Vec<i64> = chain_c
            .iter()
            .rev()
            .map(|c| cluster_key.get(c).copied().unwrap_or(i64::MAX))
            .collect();
        key.push(match vs[v].kind {
            Kind::BorderL(_) => i64::MIN,
            Kind::BorderR(_) => i64::MAX,
            _ => init[v] as i64,
        });
        key
    };
    let mut layers: Vec<Vec<usize>> = vec![Vec::new(); max_rank + 1];
    for (v, vv) in vs.iter().enumerate() {
        layers[vv.rank].push(v);
    }
    for layer in &mut layers {
        let mut keyed: Vec<(Vec<i64>, usize)> = layer.iter().map(|v| (path_key(*v), *v)).collect();
        keyed.sort();
        *layer = keyed.into_iter().map(|(_, v)| v).collect();
    }

    *left = left.saturating_sub(vs.len());
    let mut st = State {
        g,
        vs,
        segs,
        layers,
        preds,
        succs,
        span,
        swap_ties: false,
        lanes,
        bary: Vec::new(),
        deadline,
    };
    let first_order = st.layers.clone();
    st.order()?;
    let place = |st: &State| {
        st.place_x(true).or_else(|_| {
            deadline.check()?;
            st.place_x(false)
        })
    };
    let (x, borders) = match place(&st) {
        Ok(v) => v,
        Err(_) => {
            // The first order is free of contradictions by construction.
            deadline.check()?;
            st.layers = first_order;
            place(&st)?
        }
    };

    // --- Step 6: stack the ranks ------------------------------------------
    let ranks = st.layers.len();
    let mut rank_h = vec![0.0f64; ranks];
    for v in &st.vs {
        rank_h[v.rank] = rank_h[v.rank].max(v.h);
    }
    let title_len = |c: usize| {
        if horiz {
            g.nodes[c].title_w
        } else {
            g.nodes[c].title_h
        }
    };
    // Room a cluster needs above its first and below its last rank; deeper
    // clusters are computed first.
    let mut by_depth: Vec<usize> = clusters.clone();
    by_depth.sort_by_key(|c| std::cmp::Reverse(ancestors(*c).len()));
    let mut top_need: HashMap<usize, f64> = HashMap::new();
    let mut bottom_need: HashMap<usize, f64> = HashMap::new();
    // In a layout that runs sideways or upwards the title still sits at the
    // top of the frame, which is then not the start of the ranks.
    let title_at_start = g.dir == Dir::Tb;
    let title_at_end = g.dir == Dir::Bt;
    for &c in &by_depth {
        let mut t = *top_need.entry(c).or_insert(0.0)
            + pad
            + if title_at_start { title_len(c) } else { 0.0 };
        let mut b = *bottom_need.entry(c).or_insert(0.0)
            + pad
            + if title_at_end { title_len(c) } else { 0.0 };
        if horiz {
            // The title lies along the ranks: the frame must be long enough.
            let (lo, hi) = st.span[&c];
            let natural: f64 = (lo..=hi).map(|r| rank_h[r]).sum::<f64>()
                + (hi - lo) as f64 * g.rank_sep / factor as f64
                + t
                + b;
            let lack = g.nodes[c].title_w + 2.0 * pad - natural;
            if lack > 0.0 {
                t += lack / 2.0;
                b += lack / 2.0;
            }
        }
        top_need.insert(c, t);
        bottom_need.insert(c, b);
        if let Some(p) = parent[c]
            && st.span.contains_key(&p)
        {
            if st.span[&p].0 == st.span[&c].0 {
                let e = top_need.entry(p).or_insert(0.0);
                *e = e.max(t);
            }
            if st.span[&p].1 == st.span[&c].1 {
                let e = bottom_need.entry(p).or_insert(0.0);
                *e = e.max(b);
            }
        }
    }
    // All lanes start and end at the same place.
    for need in [&mut top_need, &mut bottom_need] {
        let most = st.lanes.iter().map(|c| need[c]).fold(0.0, f64::max);
        need.extend(st.lanes.iter().map(|c| (*c, most)));
    }
    let mut top_extra = vec![0.0f64; ranks];
    let mut bottom_extra = vec![0.0f64; ranks];
    for &c in &clusters {
        let (lo, hi) = st.span[&c];
        top_extra[lo] = top_extra[lo].max(top_need[&c]);
        bottom_extra[hi] = bottom_extra[hi].max(bottom_need[&c]);
    }
    let rank_gap = g.rank_sep / factor as f64;
    let mut y_top = vec![0.0f64; ranks];
    let mut cursor = 0.0;
    for r in 0..ranks {
        cursor += top_extra[r];
        y_top[r] = cursor;
        cursor += rank_h[r] + bottom_extra[r];
        if r + 1 < ranks {
            cursor += rank_gap;
        }
    }
    let length = cursor;
    let y_mid = |r: usize| y_top[r] + rank_h[r] / 2.0;

    // --- Results in rank space, then turned to the direction --------------
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    for (v, vv) in st.vs.iter().enumerate() {
        if matches!(vv.kind, Kind::BorderL(_) | Kind::BorderR(_)) {
            continue;
        }
        min_x = min_x.min(x[v] - vv.left);
        max_x = max_x.max(x[v] + vv.right);
    }
    for (l, r) in borders.values() {
        min_x = min_x.min(*l);
        max_x = max_x.max(*r);
    }
    if !min_x.is_finite() {
        min_x = 0.0;
        max_x = 0.0;
    }
    let breadth = max_x - min_x;
    // From rank space (across, along) to the page.
    let turn = |across: f64, along: f64| -> Point {
        let a = across - min_x;
        match g.dir {
            Dir::Tb => Point::new(a, along),
            Dir::Bt => Point::new(a, length - along),
            Dir::Lr => Point::new(along, a),
            Dir::Rl => Point::new(length - along, a),
        }
    };
    let turn_rect = |x0: f64, y0: f64, x1: f64, y1: f64| -> Rect {
        let p = turn(x0, y0);
        let q = turn(x1, y1);
        Rect::new(
            p.x.min(q.x),
            p.y.min(q.y),
            (p.x - q.x).abs(),
            (p.y - q.y).abs(),
        )
    };
    for (k, &i) in leaves.iter().enumerate() {
        let (w, h) = size(i);
        let (x0, y0) = (x[k] - before(i), y_mid(st.vs[k].rank) - h / 2.0);
        out.nodes[i] = turn_rect(x0, y0, x0 + w, y0 + h);
    }
    for &c in &clusters {
        let (l, r) = borders[&c];
        let (lo, hi) = st.span[&c];
        out.nodes[c] = turn_rect(
            l,
            y_top[lo] - top_need[&c],
            r,
            y_top[hi] + rank_h[hi] + bottom_need[&c],
        );
    }
    // A rank reaches from the frame of a cluster that starts in it to the
    // frame of one that ends in it.
    // Where a frame is, the edge keeps a little way off it.
    let clear = (rank_gap / 3.0).min(10.0);
    let straight = (rank_gap / 3.0).min(12.0);
    let band_top =
        |r: usize| y_top[r] - top_extra[r] - if top_extra[r] > 0.0 { clear } else { 0.0 };
    let band_bottom = |r: usize| {
        y_top[r] + rank_h[r] + bottom_extra[r] + if bottom_extra[r] > 0.0 { clear } else { 0.0 }
    };
    // Edges that leave a node on the same side share that side: each has a
    // place of its own, in the order of where it goes. One edge alone leaves
    // from the middle.
    // (where the other end is, which link, whether this is its first end)
    type Leaving = Vec<(f64, usize, bool)>;
    let mut sides: HashMap<(usize, bool), Leaving> = HashMap::new();
    for (li, chain) in chains.iter().enumerate() {
        if chain.len() < 2 {
            continue;
        }
        for first in [true, false] {
            let (v, o) = if first {
                (chain[0], chain[1])
            } else {
                (chain[chain.len() - 1], chain[chain.len() - 2])
            };
            if st.vs[o].rank != st.vs[v].rank {
                sides
                    .entry((v, st.vs[o].rank > st.vs[v].rank))
                    .or_default()
                    .push((x[o], li, first));
            }
        }
    }
    let mut port: HashMap<(usize, bool), f64> = HashMap::new();
    for ((v, _), mut list) in sides {
        list.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let reach = match st.vs[v].kind {
            Kind::Real(i) => core(i).0,
            _ => st.vs[v].left + st.vs[v].right,
        } * 0.35;
        let n = list.len() as f64;
        for (i, &(_, li, first)) in list.iter().enumerate() {
            let t = 2.0 * (i as f64 + 1.0) / (n + 1.0) - 1.0;
            port.insert((li, first), x[v] + reach * t);
        }
    }
    for (li, l) in links.iter().enumerate() {
        let chain = &chains[li];
        let mut pts: Vec<Point> = Vec::with_capacity(chain.len() * 2);
        let mut label = None;
        for (ci, &v) in chain.iter().enumerate() {
            let vv = &st.vs[v];
            let r = vv.rank;
            let ends = ci == 0 || ci + 1 == chain.len();
            let roomy = band_bottom(r) - band_top(r) > vv.h + 8.0;
            if ends {
                // A node has neighbours or frames beside it in its rank. The
                // edge leaves the rank straight, so that it cannot cut
                // through one of them.
                let other = if ci == 0 {
                    chain.get(1)
                } else {
                    chain.get(ci.wrapping_sub(1))
                };
                let edge_of_rank = other.map(|&o| st.vs[o].rank).filter(|&o| o != r).map(|o| {
                    // Even beside the tallest node of the rank there is
                    // a straight piece, for a head to stand on.
                    let half = match vv.kind {
                        Kind::Real(i) => core(i).1 / 2.0,
                        _ => vv.h / 2.0,
                    };
                    if o > r {
                        band_bottom(r).max(y_mid(r) + half + straight)
                    } else {
                        band_top(r).min(y_mid(r) - half - straight)
                    }
                });
                let across = port.get(&(li, ci == 0)).copied().unwrap_or(x[v]);
                if ci != 0
                    && let Some(y) = edge_of_rank
                {
                    pts.push(turn(across, y));
                }
                // The line starts inside the node behind its place on the
                // side, so that it leaves the node straight.
                pts.push(turn(across, y_mid(r)));
                if ci == 0
                    && let Some(y) = edge_of_rank
                {
                    pts.push(turn(across, y));
                }
            } else if vv.kind == Kind::Label {
                if roomy {
                    pts.push(turn(x[v], band_top(r)));
                }
                pts.push(turn(x[v], y_mid(r)));
                if roomy {
                    pts.push(turn(x[v], band_bottom(r)));
                }
                label = Some(turn(x[v], y_mid(r)));
            } else if band_bottom(r) - band_top(r) > 1.0 {
                pts.push(turn(x[v], band_top(r)));
                pts.push(turn(x[v], band_bottom(r)));
            } else {
                pts.push(turn(x[v], y_mid(r)));
            }
        }
        if l.3 {
            pts.reverse();
        }
        out.edges[l.2] = Route { points: pts, label };
    }
    for (li, &(i, ei)) in loops.iter().enumerate() {
        let k = leaf_index[i];
        let (w, h) = core(i);
        let e = &g.edges[ei];
        let (cx, cy) = (x[k], y_mid(st.vs[k].rank));
        let right = cx + w / 2.0;
        let (start, dy) = loop_place[li];
        // It leaves and enters the node on its side, however far it reaches.
        let on = dy.min((h / 2.0 - 2.0).max(0.0));
        let far = right + start + LOOP_W * 0.8;
        let mut pts = vec![turn(cx, cy), turn(right, cy - on)];
        if start > 0.0 {
            pts.push(turn(right + 8.0, cy - dy));
        }
        pts.push(turn(far, cy - dy));
        pts.push(turn(far, cy + dy));
        if start > 0.0 {
            pts.push(turn(right + 8.0, cy + dy));
        }
        pts.push(turn(right, cy + on));
        pts.push(turn(cx, cy));
        let lw = if horiz { e.label_h } else { e.label_w };
        let label = (e.label_w > 0.0 || e.label_h > 0.0)
            .then(|| turn(right + start + LOOP_W + lw / 2.0, cy));
        out.edges[ei] = Route { points: pts, label };
    }
    if horiz {
        out.width = length;
        out.height = breadth;
    } else {
        out.width = breadth;
        out.height = length;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn node(w: f64, h: f64) -> Node {
        Node {
            w,
            h,
            ..Node::default()
        }
    }

    fn edge(from: usize, to: usize) -> Edge {
        Edge {
            from,
            to,
            minlen: 1,
            weight: 1,
            ..Edge::default()
        }
    }

    fn graph(nodes: Vec<Node>, edges: Vec<Edge>, dir: Dir) -> Graph {
        Graph {
            nodes,
            edges,
            dir,
            node_sep: 50.0,
            rank_sep: 50.0,
            ..Graph::default()
        }
    }

    fn run(g: &Graph) -> Placed {
        layout(g, &Deadline::start(Duration::from_secs(10))).unwrap()
    }

    fn overlap(a: &Rect, b: &Rect) -> bool {
        a.x < b.right() - 0.01
            && b.x < a.right() - 0.01
            && a.y < b.bottom() - 0.01
            && b.y < a.bottom() - 0.01
    }

    #[test]
    fn chain_runs_down_in_a_straight_line() {
        let g = graph(
            vec![node(80.0, 40.0); 3],
            vec![edge(0, 1), edge(1, 2)],
            Dir::Tb,
        );
        let p = run(&g);
        let c: Vec<Point> = p.nodes.iter().map(Rect::center).collect();
        assert_eq!(c[0].x, c[1].x);
        assert_eq!(c[1].x, c[2].x);
        assert_eq!(c[1].y - c[0].y, 90.0);
        assert_eq!(p.height, 220.0);
        assert_eq!(p.width, 80.0);
    }

    #[test]
    fn nodes_with_the_same_average_are_tried_both_ways() {
        // 0 leads to 2 and 3, 1 leads to 2: with 3 first nothing crosses.
        let n = || node(40.0, 20.0);
        let p = run(&graph(
            vec![n(), n(), n(), n()],
            vec![edge(0, 2), edge(0, 3), edge(1, 2)],
            Dir::Tb,
        ));
        let x = |i: usize| p.nodes[i].center().x;
        assert_eq!(x(0) < x(1), x(3) < x(2));
    }

    #[test]
    fn directions_turn_the_picture() {
        for (dir, check) in [
            (
                Dir::Tb,
                (|a: Point, b: Point| b.y > a.y) as fn(Point, Point) -> bool,
            ),
            (Dir::Bt, |a, b| b.y < a.y),
            (Dir::Lr, |a, b| b.x > a.x),
            (Dir::Rl, |a, b| b.x < a.x),
        ] {
            let g = graph(vec![node(80.0, 40.0); 2], vec![edge(0, 1)], dir);
            let p = run(&g);
            assert!(check(p.nodes[0].center(), p.nodes[1].center()), "{dir:?}");
            assert!(p.nodes.iter().all(|r| r.x >= 0.0
                && r.y >= 0.0
                && r.right() <= p.width
                && r.bottom() <= p.height));
        }
    }

    #[test]
    fn a_parent_stands_over_the_middle_of_two_children() {
        let g = graph(
            vec![node(60.0, 30.0); 3],
            vec![edge(0, 1), edge(0, 2)],
            Dir::Tb,
        );
        let p = run(&g);
        let c: Vec<Point> = p.nodes.iter().map(Rect::center).collect();
        assert_eq!(c[0].x, (c[1].x + c[2].x) / 2.0);
        assert!(!overlap(&p.nodes[1], &p.nodes[2]));
    }

    #[test]
    fn cycles_and_self_loops_are_laid_out() {
        let g = graph(
            vec![node(60.0, 30.0); 3],
            vec![edge(0, 1), edge(1, 2), edge(2, 0), edge(1, 1)],
            Dir::Tb,
        );
        let p = run(&g);
        assert_eq!(p.edges.len(), 4);
        // The edge that closes the cycle runs upwards.
        let back = &p.edges[2].points;
        assert!(back.first().unwrap().y > back.last().unwrap().y);
        assert_eq!(p.edges[3].points.len(), 6);
    }

    #[test]
    fn titles_of_frames_keep_clear_of_lines() {
        // 0 above, 1 and then 2 in the frame 3, which 2 makes wide.
        let mut nodes = vec![node(60.0, 30.0); 3];
        nodes[2].w = 200.0;
        nodes.push(Node {
            cluster: true,
            title_w: 40.0,
            title_h: 20.0,
            ..Node::default()
        });
        nodes[1].parent = Some(3);
        nodes[2].parent = Some(3);
        let g = graph(nodes, vec![edge(0, 1), edge(1, 2)], Dir::Tb);
        let p = run(&g);
        let r = p.nodes[3];
        let line = p.nodes[1].center().x;
        let x = p.title_x(&g, 3, 40.0, r.y + 6.0, r.y + 26.0).unwrap();
        assert!((x - line).abs() >= 24.9, "{x} {line}");
        assert!(x - 20.0 >= r.x && x + 20.0 <= r.right());
        // A title as wide as the frame has no such place.
        let x = p.title_x(&g, 3, r.w, r.y + 6.0, r.y + 26.0);
        assert_eq!(x, None);
        // Without a line it stands in the middle.
        let g = graph(g.nodes.clone(), Vec::new(), Dir::Tb);
        let p = run(&g);
        let r = p.nodes[3];
        let x = p.title_x(&g, 3, 40.0, r.y + 6.0, r.y + 26.0);
        assert_eq!(x, Some(r.center().x));
    }

    #[test]
    fn labels_get_a_place_between_ranks() {
        let mut e = edge(0, 1);
        e.label_w = 100.0;
        e.label_h = 24.0;
        let g = graph(vec![node(60.0, 30.0); 2], vec![e], Dir::Tb);
        let p = run(&g);
        let l = p.edges[0].label.unwrap();
        assert!(l.y > p.nodes[0].bottom() + 12.0 && l.y < p.nodes[1].y - 12.0);
        assert!(p.width >= 100.0);
    }

    #[test]
    fn clusters_frame_their_members_and_keep_others_out() {
        // 0 and 1 in cluster 4, 2 in cluster 5, 3 outside.
        let mut nodes = vec![node(60.0, 30.0); 4];
        nodes.push(Node {
            cluster: true,
            title_w: 40.0,
            title_h: 20.0,
            ..Node::default()
        });
        nodes.push(Node {
            cluster: true,
            title_w: 40.0,
            title_h: 20.0,
            ..Node::default()
        });
        nodes[0].parent = Some(4);
        nodes[1].parent = Some(4);
        nodes[2].parent = Some(5);
        for dir in [Dir::Tb, Dir::Lr, Dir::Bt, Dir::Rl] {
            let g = graph(
                nodes.clone(),
                vec![edge(0, 1), edge(0, 2), edge(3, 1), edge(3, 2), edge(1, 3)],
                dir,
            );
            let p = run(&g);
            let inside = |inner: &Rect, outer: &Rect| {
                inner.x >= outer.x
                    && inner.y >= outer.y
                    && inner.right() <= outer.right()
                    && inner.bottom() <= outer.bottom()
            };
            assert!(inside(&p.nodes[0], &p.nodes[4]), "{dir:?}");
            assert!(inside(&p.nodes[1], &p.nodes[4]), "{dir:?}");
            assert!(inside(&p.nodes[2], &p.nodes[5]), "{dir:?}");
            assert!(
                !overlap(&p.nodes[4], &p.nodes[5]),
                "{dir:?} {:?} {:?}",
                p.nodes[4],
                p.nodes[5]
            );
            assert!(!overlap(&p.nodes[3], &p.nodes[4]), "{dir:?}");
            assert!(!overlap(&p.nodes[3], &p.nodes[5]), "{dir:?}");
        }
    }

    #[test]
    fn nested_and_empty_clusters() {
        let mut nodes = vec![node(60.0, 30.0); 2];
        for _ in 0..3 {
            nodes.push(Node {
                cluster: true,
                title_w: 50.0,
                title_h: 20.0,
                ..Node::default()
            });
        }
        nodes[0].parent = Some(3);
        nodes[3].parent = Some(2);
        // Cluster 4 is empty.
        let g = graph(nodes, vec![edge(0, 1), edge(1, 4)], Dir::Tb);
        let p = run(&g);
        assert!(p.nodes[3].x > p.nodes[2].x && p.nodes[3].y > p.nodes[2].y);
        assert!(
            p.nodes[3].right() < p.nodes[2].right() && p.nodes[3].bottom() < p.nodes[2].bottom()
        );
        assert!(p.nodes[4].w > 0.0 && p.nodes[4].y > p.nodes[1].y);
    }

    #[test]
    fn clusters_run_in_their_own_direction() {
        // 0 and 1 in cluster 2, which is in cluster 3; 4 leads to 3.
        let mut nodes = vec![node(40.0, 20.0); 5];
        for (i, dir) in [(2, Some(Dir::Lr)), (3, None)] {
            nodes[i] = Node {
                cluster: true,
                title_w: 300.0,
                title_h: 10.0,
                dir,
                ..Node::default()
            };
        }
        nodes[0].parent = Some(2);
        nodes[1].parent = Some(2);
        nodes[2].parent = Some(3);
        let mut g = graph(nodes, vec![edge(0, 1), edge(4, 3)], Dir::Tb);
        g.cluster_pad = 20.0;
        let flow = flows(&g);
        assert_eq!(flow.alone, [false, false, true, true, false]);
        assert_eq!(flow.around[0], Dir::Lr);
        assert_eq!(flow.around[2], Dir::Tb);
        assert_eq!(flow.stands_for(0, 3), 2);
        assert_eq!(flow.stands_for(0, 2), 0);
        let p = run(&g);
        assert!(p.nodes[1].x > p.nodes[0].right());
        assert!((p.nodes[1].y - p.nodes[0].y).abs() < 0.01);
        assert!((p.nodes[4].center().x - p.nodes[3].center().x).abs() < 0.01);
        for (i, up) in [(0, 2), (1, 2), (2, 3)] {
            let (a, b) = (p.nodes[i], p.nodes[up]);
            assert!(a.x >= b.x + 20.0 && a.right() <= b.right() - 20.0);
            assert!(a.y >= b.y + 30.0 && a.bottom() <= b.bottom() - 20.0);
        }
        assert!(p.nodes[2].w >= 340.0);
        assert_eq!(p.edges[0].points[0], p.nodes[0].center());

        // An edge out of it takes its direction away.
        g.edges.push(edge(4, 1));
        assert_eq!(flows(&g).alone, [false; 5]);
        let p = run(&g);
        assert!(p.nodes[1].y > p.nodes[0].bottom());
    }

    #[test]
    fn wrong_references_do_no_harm() {
        let mut nodes = vec![node(10.0, 10.0); 2];
        nodes[0].parent = Some(1); // not a cluster
        nodes[1].parent = Some(99);
        let g = graph(nodes, vec![edge(0, 7), edge(9, 9)], Dir::Tb);
        let p = run(&g);
        assert_eq!(p.edges[0].points.len(), 0);
    }
}
