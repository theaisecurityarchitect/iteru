//! Network simplex for layered graphs.
//!
//! Given a directed graph without cycles whose edges carry a least length
//! and a weight, it finds a whole number for every node such that every edge
//! is at least as long as asked and the sum of weight times length is as
//! small as possible. Iteru uses it twice: to put nodes on ranks, and to give
//! them their place within the ranks.
//!
//! After E. R. Gansner, E. Koutsofios, S. C. North and K.-P. Vo, "A Technique
//! for Drawing Directed Graphs", IEEE Transactions on Software Engineering
//! 19(3), 1993.

use std::collections::HashMap;

use crate::error::{Error, Result};
use crate::limits::Deadline;

/// An edge with the least difference of its ends and the cost of each unit
/// of length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edge {
    /// The node that gets the smaller number.
    pub tail: usize,
    /// The node that gets the larger number.
    pub head: usize,
    /// The least difference.
    pub minlen: i64,
    /// The cost of each unit of difference.
    pub weight: i64,
}

struct Solver<'a> {
    n: usize,
    edges: Vec<Edge>,
    /// For every node the edges that touch it.
    incident: Vec<Vec<usize>>,
    rank: Vec<i64>,
    in_tree: Vec<bool>,
    /// The edges of the tree, and for every edge its place in that list.
    tree_list: Vec<usize>,
    tree_pos: Vec<usize>,
    /// Where the search for an edge to take out goes on.
    cursor: usize,
    parent: Vec<usize>,
    parent_edge: Vec<usize>,
    /// The nodes below a node are numbered `low..=lim` in the order they are
    /// left by a walk through the tree; `lim` is the node's own number.
    low: Vec<usize>,
    lim: Vec<usize>,
    /// The node with number `lim`, at index `lim - 1`.
    by_lim: Vec<usize>,
    cut: Vec<i64>,
    deadline: &'a Deadline,
}

const NONE: usize = usize::MAX;

/// How many candidates are compared when choosing the edge to take out.
const SEARCH: usize = 30;

impl Solver<'_> {
    fn slack(&self, e: usize) -> i64 {
        let ed = &self.edges[e];
        self.rank[ed.head] - self.rank[ed.tail] - ed.minlen
    }

    /// Longest path ranks: every node as high as its edges allow.
    fn init_rank(&mut self) -> Result<()> {
        let mut indeg = vec![0usize; self.n];
        for e in &self.edges {
            indeg[e.head] += 1;
        }
        let mut queue: Vec<usize> = (0..self.n).filter(|v| indeg[*v] == 0).collect();
        let mut done = 0;
        while let Some(v) = queue.pop() {
            done += 1;
            for &ei in &self.incident[v] {
                let e = self.edges[ei];
                if e.tail != v {
                    continue;
                }
                self.rank[e.head] = self.rank[e.head].max(self.rank[v] + e.minlen);
                indeg[e.head] -= 1;
                if indeg[e.head] == 0 {
                    queue.push(e.head);
                }
            }
        }
        if done != self.n {
            return Err(Error::Limit(
                "the layout could not be solved: what it has to keep apart runs in a ring".into(),
            ));
        }
        Ok(())
    }

    /// Grows a spanning tree of edges without slack, moving ranks where needed.
    fn feasible_tree(&mut self) -> Result<Vec<bool>> {
        let mut node_in = vec![false; self.n];
        let mut tree_edge = vec![false; self.edges.len()];
        let mut members = vec![0usize];
        node_in[0] = true;
        let mut frontier = vec![0usize];
        loop {
            while let Some(v) = frontier.pop() {
                for i in 0..self.incident[v].len() {
                    let ei = self.incident[v][i];
                    let e = self.edges[ei];
                    let other = if e.tail == v { e.head } else { e.tail };
                    if !node_in[other] && self.slack(ei) == 0 {
                        node_in[other] = true;
                        tree_edge[ei] = true;
                        members.push(other);
                        frontier.push(other);
                    }
                }
            }
            if members.len() == self.n {
                break;
            }
            self.deadline.check()?;
            let mut best: Option<(i64, usize)> = None;
            for (ei, e) in self.edges.iter().enumerate() {
                if node_in[e.tail] != node_in[e.head] {
                    let s = self.slack(ei);
                    if best.is_none_or(|(bs, _)| s < bs) {
                        best = Some((s, ei));
                    }
                }
            }
            let Some((s, ei)) = best else {
                // Not reachable: the caller joins all parts of the graph.
                return Err(Error::Limit("the layout graph is not connected".into()));
            };
            let e = self.edges[ei];
            let delta = if node_in[e.tail] { s } else { -s };
            for &v in &members {
                self.rank[v] += delta;
            }
            let fresh = if node_in[e.tail] { e.head } else { e.tail };
            node_in[fresh] = true;
            tree_edge[ei] = true;
            members.push(fresh);
            frontier.push(fresh);
        }
        Ok(tree_edge)
    }

    /// Numbers the part of the tree below `root`, starting with `first`, and
    /// sets the parents in it. The parent of `root` itself is kept.
    fn number_subtree(&mut self, root: usize, first: usize) {
        let mut counter = first;
        // (node, next incident edge to look at)
        let mut stack: Vec<(usize, usize)> = vec![(root, 0)];
        self.low[root] = counter;
        while let Some(top) = stack.len().checked_sub(1) {
            let (v, next) = stack[top];
            if let Some(&ei) = self.incident[v].get(next) {
                stack[top].1 += 1;
                if !self.in_tree[ei] || ei == self.parent_edge[v] {
                    continue;
                }
                let e = self.edges[ei];
                let other = if e.tail == v { e.head } else { e.tail };
                self.parent[other] = v;
                self.parent_edge[other] = ei;
                self.low[other] = counter;
                stack.push((other, 0));
            } else {
                self.lim[v] = counter;
                self.by_lim[counter - 1] = v;
                counter += 1;
                stack.pop();
            }
        }
    }

    /// The cut value of every tree edge: what the total cost would gain if
    /// the edge were made longer by one, counted over the edges that join
    /// the two halves of the tree.
    fn cut_values(&mut self) {
        // In the order of the numbers every node comes after those below it.
        for idx in 0..self.by_lim.len() {
            let child = self.by_lim[idx];
            let pe = self.parent_edge[child];
            if pe == NONE {
                continue;
            }
            let child_is_tail = self.edges[pe].tail == child;
            let mut cut = self.edges[pe].weight;
            for &ei in &self.incident[child] {
                if ei == pe {
                    continue;
                }
                let e = self.edges[ei];
                let is_out = e.tail == child;
                let other = if is_out { e.head } else { e.tail };
                let points_to_head = is_out == child_is_tail;
                cut += if points_to_head { e.weight } else { -e.weight };
                if self.in_tree[ei] && self.parent[other] == child {
                    let oc = self.cut[ei];
                    cut += if points_to_head { -oc } else { oc };
                }
            }
            self.cut[pe] = cut;
        }
    }

    /// The side of tree edge `e` that hangs below it: its top node, the range
    /// of its numbers, and whether the edge points away from it.
    fn below(&self, e: usize) -> (usize, usize, bool) {
        let ed = self.edges[e];
        let (child, outward) = if self.lim[ed.tail] < self.lim[ed.head] {
            (ed.tail, false)
        } else {
            (ed.head, true)
        };
        (self.low[child], self.lim[child], outward)
    }

    /// The numbers of the smaller of the two sides of a tree edge, as two
    /// ranges of which one may be empty.
    fn smaller_side(
        &self,
        lo: usize,
        hi: usize,
    ) -> (std::ops::Range<usize>, std::ops::Range<usize>, bool) {
        if (hi + 1 - lo) * 2 <= self.n {
            (lo..hi + 1, 0..0, true)
        } else {
            (1..lo, hi + 1..self.n + 1, false)
        }
    }

    /// A tree edge that should leave: one with a negative cut value, the most
    /// negative of the next few found. The search goes round, so that no
    /// edge is picked forever.
    fn leave_edge(&mut self) -> Option<usize> {
        let len = self.tree_list.len();
        let mut best: Option<(i64, usize)> = None;
        let mut found = 0;
        for k in 0..len {
            let pos = (self.cursor + k) % len;
            let ei = self.tree_list[pos];
            let c = self.cut[ei];
            if c < 0 {
                if best.is_none_or(|(bc, _)| c < bc) {
                    best = Some((c, ei));
                }
                found += 1;
                if found >= SEARCH {
                    self.cursor = (pos + 1) % len;
                    break;
                }
            }
        }
        best.map(|(_, ei)| ei)
    }

    /// The edge outside the tree that takes the place of tree edge `leave`:
    /// of those that join the two sides against the direction of `leave`, the
    /// one with the least slack.
    fn enter_edge(&self, leave: usize) -> Option<usize> {
        let (lo, hi, outward) = self.below(leave);
        let inside = |v: usize| lo <= self.lim[v] && self.lim[v] <= hi;
        let (first, second, _) = self.smaller_side(lo, hi);
        let mut best: Option<(i64, usize)> = None;
        for number in first.chain(second) {
            let v = self.by_lim[number - 1];
            for &fi in &self.incident[v] {
                if self.in_tree[fi] {
                    continue;
                }
                let f = self.edges[fi];
                let (tail_in, head_in) = (inside(f.tail), inside(f.head));
                let joins = if outward {
                    tail_in && !head_in
                } else {
                    head_in && !tail_in
                };
                if joins {
                    let s = self.slack(fi);
                    if best.is_none_or(|(bs, bi)| s < bs || (s == bs && fi < bi)) {
                        best = Some((s, fi));
                    }
                }
            }
        }
        best.map(|(_, fi)| fi)
    }

    /// Adds the cut value of the leaving edge to the tree edges from `v` up
    /// to the first node that has `w` below it, and returns that node.
    fn update_cuts(&mut self, mut v: usize, w: usize, value: i64, dir: bool) -> usize {
        while !(self.low[v] <= self.lim[w] && self.lim[w] <= self.lim[v]) {
            let pe = self.parent_edge[v];
            if pe == NONE {
                break;
            }
            let e = self.edges[pe];
            let along = if v == e.tail { dir } else { !dir };
            if along {
                self.cut[pe] = self.cut[pe].saturating_add(value);
            } else {
                self.cut[pe] = self.cut[pe].saturating_sub(value);
            }
            v = self.parent[v];
        }
        v
    }

    /// Takes tree edge `leave` out and puts `enter` in. Only what the change
    /// touches is brought up to date: the ranks of the smaller side, the cut
    /// values round the cycle the new edge closes, and the numbers below the
    /// top of that cycle.
    fn exchange(&mut self, leave: usize, enter: usize) {
        let delta = self.slack(enter);
        if delta != 0 {
            let (lo, hi, outward) = self.below(leave);
            // The side below moves towards the other one to close the gap.
            let step = if outward { delta } else { -delta };
            let (first, second, is_below) = self.smaller_side(lo, hi);
            let step = if is_below { step } else { -step };
            for number in first.chain(second) {
                let v = self.by_lim[number - 1];
                self.rank[v] += step;
            }
        }
        let f = self.edges[enter];
        let value = self.cut[leave];
        let top = self.update_cuts(f.tail, f.head, value, true);
        self.update_cuts(f.head, f.tail, value, false);
        self.cut[enter] = -value;
        self.cut[leave] = 0;
        self.in_tree[leave] = false;
        self.in_tree[enter] = true;
        let pos = self.tree_pos[leave];
        self.tree_list[pos] = enter;
        self.tree_pos[enter] = pos;
        self.tree_pos[leave] = NONE;
        self.number_subtree(top, self.low[top]);
    }

    /// Checks the kept numbers and cut values against a fresh computation.
    #[cfg(test)]
    fn check(&mut self) {
        let (low, lim, cut, parent) = (
            self.low.clone(),
            self.lim.clone(),
            self.cut.clone(),
            self.parent.clone(),
        );
        self.parent.fill(NONE);
        self.parent_edge.fill(NONE);
        self.number_subtree(0, 1);
        self.cut_values();
        assert_eq!(self.low, low, "low");
        assert_eq!(self.lim, lim, "lim");
        assert_eq!(self.parent, parent, "parent");
        for (ei, in_tree) in self.in_tree.iter().enumerate() {
            if *in_tree {
                assert_eq!(self.cut[ei], cut[ei], "cut value of edge {ei}");
                assert_eq!(self.slack(ei), 0, "tree edge {ei} is not tight");
            } else {
                assert!(self.slack(ei) >= 0, "edge {ei} is too short");
            }
        }
    }
}

/// Solves the problem for `n` nodes. Returns a number for every node; the
/// smallest is 0. Fails if the graph has a cycle or the time runs out. After
/// `max_pivots` improvements the answer so far is returned: it keeps every
/// least length, but may not be the cheapest. The answer depends on the
/// input alone, never on how fast the machine is.
pub fn solve(n: usize, edges: &[Edge], max_pivots: usize, deadline: &Deadline) -> Result<Vec<i64>> {
    if n == 0 {
        return Ok(Vec::new());
    }
    // Parallel edges are merged; an edge from a node to itself says nothing.
    let mut merged: HashMap<(usize, usize), usize> = HashMap::new();
    let mut list: Vec<Edge> = Vec::with_capacity(edges.len());
    for e in edges {
        if e.tail == e.head {
            continue;
        }
        match merged.get(&(e.tail, e.head)) {
            Some(&i) => {
                list[i].minlen = list[i].minlen.max(e.minlen);
                list[i].weight = list[i].weight.saturating_add(e.weight);
            }
            None => {
                merged.insert((e.tail, e.head), list.len());
                list.push(*e);
            }
        }
    }
    // Join the parts of the graph through one extra node, at no cost.
    let mut comp = vec![NONE; n];
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for e in &list {
        adj[e.tail].push(e.head);
        adj[e.head].push(e.tail);
    }
    let mut firsts = Vec::new();
    for s in 0..n {
        if comp[s] != NONE {
            continue;
        }
        comp[s] = firsts.len();
        let mut stack = vec![s];
        while let Some(v) = stack.pop() {
            for &o in &adj[v] {
                if comp[o] == NONE {
                    comp[o] = comp[s];
                    stack.push(o);
                }
            }
        }
        firsts.push(s);
    }
    let total = if firsts.len() > 1 { n + 1 } else { n };
    if firsts.len() > 1 {
        for &s in &firsts {
            list.push(Edge {
                tail: n,
                head: s,
                minlen: 0,
                weight: 0,
            });
        }
    }
    let mut incident: Vec<Vec<usize>> = vec![Vec::new(); total];
    for (i, e) in list.iter().enumerate() {
        incident[e.tail].push(i);
        incident[e.head].push(i);
    }
    let m = list.len();
    let mut s = Solver {
        n: total,
        edges: list,
        incident,
        rank: vec![0; total],
        in_tree: Vec::new(),
        tree_list: Vec::new(),
        tree_pos: vec![NONE; m],
        cursor: 0,
        parent: vec![NONE; total],
        parent_edge: vec![NONE; total],
        low: vec![0; total],
        lim: vec![0; total],
        by_lim: vec![0; total],
        cut: vec![0; m],
        deadline,
    };
    s.init_rank()?;
    if total > 1 {
        // Once at the start, so that no work begins when the time is over.
        deadline.check()?;
        s.in_tree = s.feasible_tree()?;
        for (ei, in_tree) in s.in_tree.iter().enumerate() {
            if *in_tree {
                s.tree_pos[ei] = s.tree_list.len();
                s.tree_list.push(ei);
            }
        }
        s.number_subtree(0, 1);
        s.cut_values();
        for pivot in 0..max_pivots {
            // The clock is read every 256 pivots only: reading it costs more
            // than a pivot on small problems. One pivot is linear in the size
            // of the problem, which the limit on layout points bounds, so the
            // overshoot stays small against the time limit.
            if pivot % 256 == 255 {
                deadline.check()?;
            }
            let Some(leave) = s.leave_edge() else { break };
            let Some(enter) = s.enter_edge(leave) else {
                break;
            };
            s.exchange(leave, enter);
            #[cfg(test)]
            if total <= 400 {
                s.check();
            }
        }
    }
    let mut rank = s.rank;
    rank.truncate(n);
    // With several parts, each starts at zero on its own.
    let mut mins = vec![i64::MAX; firsts.len()];
    for v in 0..n {
        mins[comp[v]] = mins[comp[v]].min(rank[v]);
    }
    for v in 0..n {
        rank[v] -= mins[comp[v]];
    }
    Ok(rank)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn e(tail: usize, head: usize) -> Edge {
        Edge {
            tail,
            head,
            minlen: 1,
            weight: 1,
        }
    }

    fn run(n: usize, edges: &[Edge]) -> Vec<i64> {
        solve(n, edges, 10_000, &Deadline::start(Duration::from_secs(5))).unwrap()
    }

    fn cost(edges: &[Edge], r: &[i64]) -> i64 {
        edges
            .iter()
            .map(|e| e.weight * (r[e.head] - r[e.tail]))
            .sum()
    }

    #[test]
    fn chain() {
        assert_eq!(run(3, &[e(0, 1), e(1, 2)]), vec![0, 1, 2]);
    }

    #[test]
    fn pulls_a_late_source_down() {
        // 0→1→2→3 and 4→3: the longest path start puts 4 on rank 0, three
        // ranks from 3; the best place is right above 3.
        let edges = [e(0, 1), e(1, 2), e(2, 3), e(4, 3)];
        let r = run(5, &edges);
        assert_eq!(r, vec![0, 1, 2, 3, 2]);
    }

    #[test]
    fn gansner_example() {
        // The graph of figure 2-1 of the paper: a→b→c→d→h, a→e→g→h, a→f→g.
        let edges = [
            e(0, 1),
            e(1, 2),
            e(2, 3),
            e(3, 7),
            e(0, 4),
            e(4, 6),
            e(6, 7),
            e(0, 5),
            e(5, 6),
        ];
        let r = run(8, &edges);
        for ed in &edges {
            assert!(r[ed.head] - r[ed.tail] >= 1);
        }
        assert_eq!(cost(&edges, &r), 10);
    }

    #[test]
    fn separate_parts_each_start_at_zero() {
        let r = run(4, &[e(0, 1), e(2, 3)]);
        assert_eq!(r, vec![0, 1, 0, 1]);
    }

    #[test]
    fn cycles_are_refused() {
        let d = Deadline::start(Duration::from_secs(5));
        assert!(solve(2, &[e(0, 1), e(1, 0)], 10, &d).is_err());
    }

    #[test]
    fn respects_minlen_and_weight() {
        let edges = [
            Edge {
                tail: 0,
                head: 1,
                minlen: 3,
                weight: 1,
            },
            Edge {
                tail: 0,
                head: 2,
                minlen: 1,
                weight: 5,
            },
            Edge {
                tail: 2,
                head: 1,
                minlen: 1,
                weight: 1,
            },
        ];
        let r = run(3, &edges);
        assert_eq!(r, vec![0, 3, 1]);
    }
    /// A small repeatable random number source.
    struct Rng(u64);

    impl Rng {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n as u64) as usize
        }
    }

    /// The cheapest answer found by trying every placing of a small graph.
    fn brute(n: usize, edges: &[Edge], span: i64) -> i64 {
        fn go(v: usize, n: usize, span: i64, r: &mut Vec<i64>, edges: &[Edge], best: &mut i64) {
            if v == n {
                if edges.iter().all(|e| r[e.head] - r[e.tail] >= e.minlen) {
                    *best = (*best).min(
                        edges
                            .iter()
                            .map(|e| e.weight * (r[e.head] - r[e.tail]))
                            .sum(),
                    );
                }
                return;
            }
            for x in 0..=span {
                r[v] = x;
                go(v + 1, n, span, r, edges, best);
            }
        }
        let mut best = i64::MAX;
        go(0, n, span, &mut vec![0; n], edges, &mut best);
        best
    }

    #[test]
    fn random_graphs_stay_consistent_and_end_at_the_best() {
        // While this runs, every exchange is checked against a fresh
        // computation of the numbers and cut values (see `Solver::check`).
        let mut rng = Rng(0x2545_f491_4f6c_dd1d);
        for round in 0..300 {
            let n = 2 + rng.below(if round < 100 { 4 } else { 40 });
            let m = 1 + rng.below(n * 3);
            let mut edges = Vec::new();
            for _ in 0..m {
                let a = rng.below(n);
                let b = rng.below(n);
                if a == b {
                    continue;
                }
                // Edges go from the smaller to the larger name: no cycles.
                edges.push(Edge {
                    tail: a.min(b),
                    head: a.max(b),
                    minlen: rng.below(3) as i64,
                    weight: rng.below(5) as i64,
                });
            }
            let r = run(n, &edges);
            for e in &edges {
                assert!(r[e.head] - r[e.tail] >= e.minlen, "round {round}");
            }
            if n <= 5 {
                // No path is longer than four edges of length two.
                assert_eq!(
                    cost(&edges, &r),
                    brute(n, &edges, 8),
                    "round {round}: {edges:?}"
                );
            }
        }
    }

    #[test]
    fn a_pivot_limit_still_gives_a_valid_answer() {
        let mut rng = Rng(77);
        let n = 300;
        let mut edges = Vec::new();
        for _ in 0..900 {
            let (a, b) = (rng.below(n), rng.below(n));
            if a != b {
                edges.push(Edge {
                    tail: a.min(b),
                    head: a.max(b),
                    minlen: 1,
                    weight: 1 + rng.below(4) as i64,
                });
            }
        }
        let d = Deadline::start(Duration::from_secs(5));
        let few = solve(n, &edges, 3, &d).unwrap();
        let many = solve(n, &edges, 100_000, &d).unwrap();
        for e in &edges {
            assert!(few[e.head] - few[e.tail] >= 1);
            assert!(many[e.head] - many[e.tail] >= 1);
        }
        assert!(cost(&edges, &many) <= cost(&edges, &few));
        // The same input gives the same answer.
        assert_eq!(solve(n, &edges, 100_000, &d).unwrap(), many);
    }

    #[test]
    fn no_time_is_an_error() {
        let edges: Vec<Edge> = (0..2000)
            .map(|i| e(i, i + 1))
            .chain((0..1990).map(|i| e(i, i + 7)))
            .collect();
        let d = Deadline::start(Duration::ZERO);
        std::thread::sleep(Duration::from_millis(2));
        // The clock is read before any work starts, and the time is over.
        let r = solve(2001, &edges, 1_000_000, &d);
        assert!(matches!(r, Err(crate::error::Error::Limit(_))));
        // With time, the same problem is solved.
        let d = Deadline::start(Duration::from_secs(60));
        let ranks = solve(2001, &edges, 1_000_000, &d).unwrap();
        assert_eq!(ranks.len(), 2001);
        assert!(
            edges
                .iter()
                .all(|e| ranks[e.head] - ranks[e.tail] >= e.minlen)
        );
    }
}
