//! Lines made of level and upright pieces that keep clear of boxes.
//!
//! First the simple courses are tried: straight, one corner, two corners.
//! Only if each of them runs into something, a way is searched on the lines
//! beside the boxes, with a price for each corner.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use crate::geom::{Point, Rect};

/// The way a line leaves a box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// Up.
    Up,
    /// Down.
    Down,
    /// To the left.
    Left,
    /// To the right.
    Right,
}

impl Way {
    /// One step this way.
    pub fn step(self) -> Point {
        match self {
            Self::Up => Point::new(0.0, -1.0),
            Self::Down => Point::new(0.0, 1.0),
            Self::Left => Point::new(-1.0, 0.0),
            Self::Right => Point::new(1.0, 0.0),
        }
    }

    /// Whether it runs to the left or right.
    pub fn level(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }

    /// The middle of the side of a box this way.
    pub fn side_of(self, r: &Rect) -> Point {
        let c = r.center();
        match self {
            Self::Up => Point::new(c.x, r.y),
            Self::Down => Point::new(c.x, r.bottom()),
            Self::Left => Point::new(r.x, c.y),
            Self::Right => Point::new(r.right(), c.y),
        }
    }
}

/// How far a line runs straight before its first corner.
const STUB: f64 = 14.0;
/// The distance lines keep from boxes.
const AIR: f64 = 8.0;
/// What a corner costs, as a length.
const CORNER: f64 = 40.0;
/// The most boxes that are looked at in a search; the nearest ones count.
const MOST: usize = 120;

/// Finds courses around a set of boxes.
pub struct Router {
    boxes: Vec<Rect>,
    /// Frames may be crossed, but no line runs along their outlines.
    frames: Vec<Rect>,
    /// What is left to spend on searches. When it is used up, lines take the
    /// best of the simple courses.
    budget: usize,
}

impl Router {
    /// What all searches together may cost at first.
    pub const BUDGET: usize = 12_000_000;

    /// What is left for searches.
    pub fn budget(&self) -> usize {
        self.budget
    }

    /// Sets what is left for searches.
    pub fn set_budget(&mut self, budget: usize) {
        self.budget = budget;
    }

    /// The best of the courses with two corners at most, and its price: its
    /// length, more for each corner, and far more for all it runs into.
    pub fn simple(&self, p: Point, out: Way, q: Point, into: Way) -> (Vec<Point>, f64) {
        let (best, ..) = self.courses(p, out, q, into);
        match best {
            Some((hits, cost, pts)) => (pts, cost + hits as f64 * 1e5),
            None => (vec![p, q], 1e9),
        }
    }

    /// A router around boxes.
    pub fn new(boxes: Vec<Rect>) -> Self {
        Self {
            boxes,
            frames: Vec::new(),
            budget: Self::BUDGET,
        }
    }

    /// Adds frames, which may be crossed but not followed.
    pub fn with_frames(mut self, frames: Vec<Rect>) -> Self {
        self.frames = frames;
        self
    }

    /// Whether a piece runs along the outline of a frame.
    fn follows(&self, a: Point, b: Point) -> usize {
        let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
        let (y0, y1) = (a.y.min(b.y), a.y.max(b.y));
        let near = |u: f64, v: f64| (u - v).abs() < AIR - 1.0;
        self.frames
            .iter()
            .filter(|r| {
                let beside = y1 - y0 > AIR
                    && y1 > r.y
                    && y0 < r.bottom()
                    && (near(x0, r.x) || near(x0, r.right()));
                let over = x1 - x0 > AIR
                    && x1 > r.x
                    && x0 < r.right()
                    && (near(y0, r.y) || near(y0, r.bottom()));
                beside || over
            })
            .count()
    }

    /// Whether a level or upright piece runs through a box or along it.
    fn hits(&self, a: Point, b: Point) -> usize {
        let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
        let (y0, y1) = (a.y.min(b.y), a.y.max(b.y));
        self.boxes
            .iter()
            .filter(|r| {
                x1 > r.x - AIR + 1.0
                    && x0 < r.right() + AIR - 1.0
                    && y1 > r.y - AIR + 1.0
                    && y0 < r.bottom() + AIR - 1.0
            })
            .count()
    }

    /// Tries the simple courses. Gives back the best with what it runs into
    /// and its price, and where the straight starts at both ends lead.
    #[allow(clippy::type_complexity)]
    fn courses(
        &self,
        p: Point,
        out: Way,
        q: Point,
        into: Way,
    ) -> (Option<(usize, f64, Vec<Point>)>, Point, Point) {
        // Two boxes that face each other closely: the stubs must not pass.
        let gap = if out.level() {
            (q.x - p.x).abs()
        } else {
            (q.y - p.y).abs()
        };
        let stub = if gap < 2.0 * STUB && out.level() == into.level() && out != into {
            (gap / 2.0).max(1.0)
        } else {
            STUB
        };
        let move_by = |p: Point, w: Way| {
            let s = w.step();
            Point::new(p.x + s.x * stub, p.y + s.y * stub)
        };
        let (s, e) = (move_by(p, out), move_by(q, into));
        let mid = s.lerp(e, 0.5);
        let mut best: Option<(usize, f64, Vec<Point>)> = None;
        let mut offer = |inner: Vec<Point>, router: &Self| {
            let mut pts = Vec::with_capacity(inner.len() + 4);
            pts.push(p);
            pts.push(s);
            pts.extend(inner);
            pts.push(e);
            pts.push(q);
            // A line that turns back on itself is none.
            for w in pts.windows(3) {
                let (a, b) = (
                    Point::new(w[1].x - w[0].x, w[1].y - w[0].y),
                    Point::new(w[2].x - w[1].x, w[2].y - w[1].y),
                );
                if a.x * b.x + a.y * b.y < -1e-6 {
                    return;
                }
            }
            // The stubs lie beside their own boxes; what is between counts.
            let hits: usize = pts[1..pts.len() - 1]
                .windows(2)
                .map(|w| router.hits(w[0], w[1]) + router.follows(w[0], w[1]))
                .sum();
            let pts = tidy(pts);
            let length: f64 = pts.windows(2).map(|w| w[0].dist(w[1])).sum();
            let cost = length + CORNER * pts.len().saturating_sub(2) as f64;
            if best
                .as_ref()
                .is_none_or(|b| (hits, cost) < (b.0, b.1 - 1e-6))
            {
                best = Some((hits, cost, pts));
            }
        };
        if (s.x - e.x).abs() < 0.01 || (s.y - e.y).abs() < 0.01 {
            offer(Vec::new(), self);
        }
        // Of two that cost the same, the corners in the middle look better.
        offer(vec![Point::new(mid.x, s.y), Point::new(mid.x, e.y)], self);
        offer(vec![Point::new(s.x, mid.y), Point::new(e.x, mid.y)], self);
        offer(vec![Point::new(e.x, s.y)], self);
        offer(vec![Point::new(s.x, e.y)], self);
        (best, s, e)
    }

    /// The course from `p`, which it leaves by `out`, to `q`, where it comes
    /// in against `into`: both name the side of their box.
    pub fn route(&mut self, p: Point, out: Way, q: Point, into: Way) -> Vec<Point> {
        let (best, s, e) = self.courses(p, out, q, into);
        if let Some((0, _, pts)) = best {
            return pts;
        }
        if let Some(mut way) = self.search(s, out, e, into) {
            way.insert(0, p);
            way.push(q);
            return tidy(way);
        }
        match best {
            Some((_, _, pts)) => pts,
            // Nothing simple fits: go out, over and in.
            None => tidy(vec![p, s, Point::new(e.x, s.y), e, q]),
        }
    }

    /// Searches a way on the lines beside the boxes.
    fn search(&mut self, s: Point, out: Way, e: Point, into: Way) -> Option<Vec<Point>> {
        let mid = s.lerp(e, 0.5);
        let mut near: Vec<&Rect> = self.boxes.iter().collect();
        if near.len() > MOST {
            near.sort_by(|a, b| a.center().dist(mid).total_cmp(&b.center().dist(mid)));
            near.truncate(MOST);
        }
        let mut xs = vec![s.x, e.x, mid.x];
        let mut ys = vec![s.y, e.y, mid.y];
        for r in &near {
            xs.extend([r.x - AIR - 2.0, r.right() + AIR + 2.0]);
            ys.extend([r.y - AIR - 2.0, r.bottom() + AIR + 2.0]);
        }
        let mut frames: Vec<&Rect> = self.frames.iter().collect();
        if frames.len() > MOST / 4 {
            frames.sort_by(|a, b| a.center().dist(mid).total_cmp(&b.center().dist(mid)));
            frames.truncate(MOST / 4);
        }
        for r in &frames {
            for d in [-AIR - 2.0, AIR + 2.0] {
                xs.extend([r.x + d, r.right() + d]);
                ys.extend([r.y + d, r.bottom() + d]);
            }
        }
        for v in [&mut xs, &mut ys] {
            v.sort_by(f64::total_cmp);
            v.dedup_by(|a, b| (*a - *b).abs() < 0.01);
        }
        let (nx, ny) = (xs.len(), ys.len());
        let work = nx * ny * 2;
        if work > self.budget {
            return None;
        }
        self.budget -= work;
        // Which pieces between neighbouring points are free.
        let mut level = vec![true; nx * ny];
        let mut upright = vec![true; nx * ny];
        for r in &near {
            let (x0, x1) = (r.x - AIR + 1.0, r.right() + AIR - 1.0);
            let (y0, y1) = (r.y - AIR + 1.0, r.bottom() + AIR - 1.0);
            let ia = xs.partition_point(|x| *x <= x0);
            let ib = xs.partition_point(|x| *x < x1);
            let ja = ys.partition_point(|y| *y <= y0);
            let jb = ys.partition_point(|y| *y < y1);
            for j in ja..jb {
                for i in ia.saturating_sub(1)..ib {
                    level[j * nx + i] = false;
                }
            }
            for j in ja.saturating_sub(1)..jb {
                for i in ia..ib {
                    upright[j * nx + i] = false;
                }
            }
        }
        for r in &frames {
            let span = |v: &[f64], a: f64, b: f64| {
                let i = v.partition_point(|x| *x <= a).saturating_sub(1);
                (i, v.partition_point(|x| *x < b))
            };
            let (ia, ib) = span(&xs, r.x, r.right());
            let (ja, jb) = span(&ys, r.y, r.bottom());
            for (i, x) in xs.iter().enumerate() {
                if (x - r.x).abs() < AIR - 1.0 || (x - r.right()).abs() < AIR - 1.0 {
                    for j in ja..jb {
                        upright[j * nx + i] = false;
                    }
                }
            }
            for (j, y) in ys.iter().enumerate() {
                if (y - r.y).abs() < AIR - 1.0 || (y - r.bottom()).abs() < AIR - 1.0 {
                    level[j * nx + ia..j * nx + ib].fill(false);
                }
            }
        }
        let find = |v: &[f64], a: f64| v.iter().position(|x| (*x - a).abs() < 0.01);
        let start = (find(&xs, s.x)?, find(&ys, s.y)?);
        let end = (find(&xs, e.x)?, find(&ys, e.y)?);
        // The state is a point and whether the line came in level.
        let id = |i: usize, j: usize, lv: bool| (j * nx + i) * 2 + usize::from(lv);
        let mut cost = vec![f64::INFINITY; nx * ny * 2];
        let mut from = vec![usize::MAX; nx * ny * 2];
        let mut heap = BinaryHeap::new();
        let first = id(start.0, start.1, out.level());
        cost[first] = 0.0;
        heap.push(Open(0.0, first));
        let goal = id(end.0, end.1, into.level());
        let mut found = false;
        while let Some(Open(c, at)) = heap.pop() {
            if c > cost[at] {
                continue;
            }
            if at == goal {
                found = true;
                break;
            }
            let (cell, lv) = (at / 2, at % 2 == 1);
            let (i, j) = (cell % nx, cell / nx);
            let mut go = |i2: usize, j2: usize, lv2: bool, way: Way, len: f64| {
                // Not back into the box it just left, nor through the one
                // it ends at.
                let back = |w: Way, side: Way| {
                    let (a, b) = (w.step(), side.step());
                    a.x * b.x + a.y * b.y < -0.5
                };
                if at == first && back(way, out) {
                    return;
                }
                let next = id(i2, j2, lv2);
                if next == goal && !back(way, into) {
                    return;
                }
                let c2 = c + len + if lv2 == lv { 0.0 } else { CORNER };
                if c2 < cost[next] {
                    cost[next] = c2;
                    from[next] = at;
                    heap.push(Open(c2, next));
                }
            };
            if i + 1 < nx && level[j * nx + i] {
                go(i + 1, j, true, Way::Right, xs[i + 1] - xs[i]);
            }
            if i > 0 && level[j * nx + i - 1] {
                go(i - 1, j, true, Way::Left, xs[i] - xs[i - 1]);
            }
            if j + 1 < ny && upright[j * nx + i] {
                go(i, j + 1, false, Way::Down, ys[j + 1] - ys[j]);
            }
            if j > 0 && upright[(j - 1) * nx + i] {
                go(i, j - 1, false, Way::Up, ys[j] - ys[j - 1]);
            }
        }
        if !found {
            // Turning at the very end is better than no way at all.
            let turned = id(end.0, end.1, !into.level());
            if !cost[turned].is_finite() {
                return None;
            }
            return Some(trace(turned, &from, &xs, &ys));
        }
        Some(trace(goal, &from, &xs, &ys))
    }
}

fn trace(mut at: usize, from: &[usize], xs: &[f64], ys: &[f64]) -> Vec<Point> {
    let nx = xs.len();
    let mut pts = Vec::new();
    while at != usize::MAX && pts.len() <= from.len() {
        let cell = at / 2;
        pts.push(Point::new(xs[cell % nx], ys[cell / nx]));
        at = from[at];
    }
    pts.reverse();
    pts
}

/// Drops points that are there twice or lie on a straight piece.
fn tidy(pts: Vec<Point>) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::with_capacity(pts.len());
    for p in pts {
        if out.last().is_some_and(|l| l.dist(p) < 0.01) {
            continue;
        }
        while out.len() >= 2 {
            let (a, b) = (out[out.len() - 2], out[out.len() - 1]);
            let level = (a.y - b.y).abs() < 0.01 && (b.y - p.y).abs() < 0.01;
            let upright = (a.x - b.x).abs() < 0.01 && (b.x - p.x).abs() < 0.01;
            if level || upright {
                out.pop();
            } else {
                break;
            }
        }
        out.push(p);
    }
    out
}

/// A state that is still to be looked at, the cheapest first.
struct Open(f64, usize);

impl PartialEq for Open {
    fn eq(&self, o: &Self) -> bool {
        self.cmp(o) == Ordering::Equal
    }
}
impl Eq for Open {}
impl PartialOrd for Open {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Open {
    fn cmp(&self, o: &Self) -> Ordering {
        o.0.total_cmp(&self.0).then(o.1.cmp(&self.1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clear(pts: &[Point], boxes: &[Rect]) -> bool {
        pts.windows(2).all(|w| {
            let (x0, x1) = (w[0].x.min(w[1].x), w[0].x.max(w[1].x));
            let (y0, y1) = (w[0].y.min(w[1].y), w[0].y.max(w[1].y));
            boxes.iter().all(|r| {
                x1 <= r.x + 0.01
                    || x0 >= r.right() - 0.01
                    || y1 <= r.y + 0.01
                    || y0 >= r.bottom() - 0.01
            })
        })
    }

    #[test]
    fn takes_the_simple_course_where_it_is_free() {
        let a = Rect::new(0.0, 0.0, 40.0, 40.0);
        let b = Rect::new(140.0, 0.0, 40.0, 40.0);
        let c = Rect::new(140.0, 100.0, 40.0, 40.0);
        let mut r = Router::new(vec![a, b, c]);
        let w = Way::Right;
        let straight = r.route(w.side_of(&a), w, Way::Left.side_of(&b), Way::Left);
        assert_eq!(straight.len(), 2);
        let two = r.route(w.side_of(&a), w, Way::Left.side_of(&c), Way::Left);
        assert_eq!(two.len(), 4);
        assert!(clear(&two, &[a, b, c]));
        let one = r.route(
            Way::Down.side_of(&a),
            Way::Down,
            Way::Left.side_of(&c),
            Way::Left,
        );
        assert_eq!(one.len(), 3);
    }

    #[test]
    fn goes_around_what_is_in_the_way() {
        let a = Rect::new(0.0, 0.0, 40.0, 40.0);
        let wall = Rect::new(80.0, -50.0, 40.0, 120.0);
        let b = Rect::new(160.0, 0.0, 40.0, 40.0);
        let boxes = vec![a, wall, b];
        let mut r = Router::new(boxes.clone());
        let w = Way::Right;
        let pts = r.route(w.side_of(&a), w, Way::Left.side_of(&b), Way::Left);
        assert!(clear(&pts, &boxes), "{pts:?}");
        assert!(pts.len() >= 4);
        // From side to side with the box itself between the ends.
        for (out, into) in [
            (Way::Left, Way::Right),
            (Way::Up, Way::Up),
            (Way::Down, Way::Up),
            (Way::Left, Way::Left),
        ] {
            let pts = r.route(out.side_of(&a), out, into.side_of(&b), into);
            assert!(clear(&pts, &boxes), "{out:?} {into:?} {pts:?}");
            assert_eq!(pts.first().copied(), Some(out.side_of(&a)));
            assert_eq!(pts.last().copied(), Some(into.side_of(&b)));
        }
        // A frame is crossed, not followed.
        let frame = Rect::new(-30.0, -100.0, 130.0, 300.0);
        let mut r = Router::new(vec![a, b]).with_frames(vec![frame]);
        let low = Rect::new(160.0, 120.0, 40.0, 40.0);
        let pts = r.route(w.side_of(&a), w, Way::Left.side_of(&low), Way::Left);
        assert!(pts.iter().all(|p| (p.x - 100.0).abs() > 6.0), "{pts:?}");
        // Without money left there is still a line.
        r.budget = 0;
        let pts = r.route(w.side_of(&a), w, Way::Left.side_of(&b), Way::Left);
        assert!(pts.len() >= 2);
    }
}
