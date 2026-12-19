//! Drawing helpers shared by the kinds of diagram: outlines of nodes, lines
//! through points, arrowheads and where a line meets an outline.

use crate::error::Result;
use crate::geom::{Color, Point, Rect};
use crate::layout::layered::{Graph, Placed, parents};
use crate::limits::Deadline;
use crate::model::Style;
use crate::scene::{Geom, Group, Item, PathBuilder, Seg, Shape, Stroke};
use crate::theme::Curve;

/// How a box looks once theme, classes and its own style are put together.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    /// The colour inside.
    pub fill: Option<Color>,
    /// The line around.
    pub stroke: Option<Stroke>,
    /// The text colour.
    pub text: Color,
    /// The font size.
    pub size: f64,
    /// Bold text.
    pub bold: bool,
    /// Italic text.
    pub italic: bool,
}

impl Look {
    /// A look from the theme's colours.
    pub fn new(fill: Color, border: Color, text: Color, size: f64) -> Self {
        Self {
            fill: Some(fill),
            stroke: Some(Stroke::new(border, 1.0)),
            text,
            size,
            bold: false,
            italic: false,
        }
    }

    /// Lays a style on top.
    #[must_use]
    pub fn with(mut self, s: &Style) -> Self {
        if let Some(f) = s.fill {
            self.fill = (f.a > 0).then_some(f);
        }
        if let Some(st) = &s.stroke {
            let mut cur = self
                .stroke
                .take()
                .unwrap_or_else(|| Stroke::new(Color::BLACK, 1.0));
            if let Some(p) = st.paint {
                cur.paint = p;
            }
            if let Some(t) = st.thickness {
                cur.thickness = t.clamp(0.0, 100.0);
            }
            if let Some(d) = &st.dash {
                cur.dash = d.iter().take(16).map(|v| v.clamp(0.0, 1000.0)).collect();
                if cur.dash.iter().all(|v| *v == 0.0) {
                    cur.dash.clear();
                }
            }
            self.stroke = (cur.paint.a > 0 && cur.thickness > 0.0).then_some(cur);
        }
        if let Some(c) = s.color {
            self.text = c;
        } else if let Some(f) = s.fill.filter(|f| f.a > 127)
            && contrast(f, self.text) < 3.0
        {
            // Whoever sets only the fill still wants to read the text.
            self.text = ink_on(f, self.text);
        }
        if let Some(sz) = s.size {
            self.size = sz.clamp(1.0, 200.0);
        }
        if let Some(w) = s.weight {
            self.bold = w >= 600;
        }
        if let Some(i) = s.italic {
            self.italic = i;
        }
        if let Some(o) = s.opacity {
            let o = o.clamp(0.0, 1.0);
            if let Some(f) = &mut self.fill {
                *f = f.with_alpha(f.alpha() * o);
            }
            if let Some(st) = &mut self.stroke {
                st.paint = st.paint.with_alpha(st.paint.alpha() * o);
            }
        }
        self
    }

    /// A shape with this fill and line.
    pub fn shape(&self, geom: Geom) -> Item {
        Item::Shape(Shape::new(geom, self.fill, self.stroke.clone()))
    }

    /// A shape with this line and no fill.
    pub fn outline(&self, geom: Geom) -> Item {
        Item::Shape(Shape::new(geom, None, self.stroke.clone()))
    }
}

/// A closed shape with straight sides.
pub fn polygon(points: Vec<Point>) -> Geom {
    Geom::Polygon { points }
}

/// The corners of a box, clockwise from the top left.
pub fn rect_points(r: &Rect) -> Vec<Point> {
    vec![
        Point::new(r.x, r.y),
        Point::new(r.right(), r.y),
        Point::new(r.right(), r.bottom()),
        Point::new(r.x, r.bottom()),
    ]
}

/// Points around an ellipse, for finding where lines meet it.
pub fn ellipse_points(c: Point, rx: f64, ry: f64) -> Vec<Point> {
    (0..48)
        .map(|i| {
            let a = std::f64::consts::TAU * f64::from(i) / 48.0;
            Point::new(c.x + rx * a.cos(), c.y + ry * a.sin())
        })
        .collect()
}

/// Whether a point is inside a closed shape with straight sides.
pub fn inside(poly: &[Point], p: Point) -> bool {
    let mut odd = false;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            odd = !odd;
        }
    }
    odd
}

/// Where the line from `a` to `b` crosses the sides of a shape; the crossing
/// nearest to `b` is returned.
fn crossing(poly: &[Point], a: Point, b: Point) -> Option<Point> {
    let n = poly.len();
    let mut best: Option<(f64, Point)> = None;
    for i in 0..n {
        let (c, d) = (poly[i], poly[(i + 1) % n]);
        let r = (b.x - a.x, b.y - a.y);
        let s = (d.x - c.x, d.y - c.y);
        let den = r.0 * s.1 - r.1 * s.0;
        if den.abs() < 1e-12 {
            continue;
        }
        let t = ((c.x - a.x) * s.1 - (c.y - a.y) * s.0) / den;
        let u = ((c.x - a.x) * r.1 - (c.y - a.y) * r.0) / den;
        if (-1e-9..=1.0 + 1e-9).contains(&t)
            && (-1e-9..=1.0 + 1e-9).contains(&u)
            && best.is_none_or(|(bt, _)| t > bt)
        {
            best = Some((t, a.lerp(b, t.clamp(0.0, 1.0))));
        }
    }
    best.map(|(_, p)| p)
}

/// Draws the title of frame `i` of a graph, `size` wide and high, with its
/// top at `y`. It goes into `items` where no line runs through it. If there
/// is no such place, it goes into `over`, which is drawn above the lines, on
/// a ground of its own.
#[allow(clippy::too_many_arguments)]
pub fn frame_title(
    placed: &Placed,
    g: &Graph,
    i: usize,
    size: (f64, f64),
    y: f64,
    ground: Color,
    items: &mut Vec<Item>,
    over: &mut Vec<Item>,
    paint: impl FnOnce(f64, &mut Vec<Item>),
) {
    let (w, h) = size;
    if let Some(x) = placed.title_x(g, i, w, y, y + h) {
        paint(x, items);
        return;
    }
    let x = placed.nodes[i].center().x;
    let mut own = vec![Item::Shape(Shape::rect(
        Rect::new(x - w / 2.0 - 3.0, y, w + 6.0, h),
        0.0,
        Some(ground.with_alpha(0.85)),
        None,
    ))];
    paint(x, &mut own);
    over.push(Item::Group(Group {
        items: own,
        ..Group::default()
    }));
}

/// Cuts the start of a line off where it leaves a shape. The line starts
/// inside the shape; what is left starts on its outline.
pub fn clip_start(points: &mut Vec<Point>, hull: &[Point]) {
    if points.len() < 2 || hull.len() < 3 {
        return;
    }
    // The first point outside decides where the line leaves.
    let Some(k) = points.iter().position(|p| !inside(hull, *p)) else {
        return;
    };
    if k == 0 {
        return;
    }
    let cut = crossing(hull, points[k - 1], points[k]).unwrap_or(points[k - 1]);
    points.drain(..k);
    // Not if that would leave two points on top of one another. A very short
    // first piece would give the line, and a head on it, a direction of its
    // own: then the line leads straight to the point after it.
    while points.len() > 1 && points[0].dist(cut) < 5.0 && points[1].dist(cut) > 5.0 {
        points.remove(0);
    }
    if points.len() < 2 || points.first().is_none_or(|p| p.dist(cut) > 0.5) {
        points.insert(0, cut);
    }
}

/// How far a point is from a line through points.
pub(crate) fn distance(points: &[Point], at: Point) -> f64 {
    (points.windows(2))
        .map(|w| {
            let (dx, dy) = (w[1].x - w[0].x, w[1].y - w[0].y);
            let len = dx * dx + dy * dy;
            let t = if len > 0.0 {
                (((at.x - w[0].x) * dx + (at.y - w[0].y) * dy) / len).clamp(0.0, 1.0)
            } else {
                0.0
            };
            w[0].lerp(w[1], t).dist(at)
        })
        .fold(f64::INFINITY, f64::min)
}

/// How far a text on a curve may be from the points that bend it.
const OFF: f64 = 8.0;

/// The place for the text of a line whose ends were cut off: `at`, if the
/// line still runs there, else the middle of what is left.
pub fn still_on(points: &[Point], at: Point) -> Point {
    if distance(points, at) < OFF {
        at
    } else {
        point_along(points, 0.5)
    }
}

/// A curve cuts corners, and now and then a node stands there. Such a line
/// gets more points, so that it follows its course more closely.
pub(crate) fn keep_clear(
    g: &Graph,
    placed: &mut Placed,
    curve: Curve,
    deadline: &Deadline,
) -> Result<()> {
    /// What looking for nodes in the way may cost.
    const MOST: usize = 40_000_000;
    let mut spent = 0;
    let parent = parents(g);
    for (e, route) in g.edges.iter().zip(&mut placed.edges) {
        if route.points.len() < 3 || e.from == e.to || spent > MOST {
            continue;
        }
        deadline.check()?;
        // A line to a frame starts in the middle of what is in it.
        spent += g.nodes.len();
        let own: Vec<bool> = (0..g.nodes.len())
            .map(|i| {
                let mut up = std::iter::successors(Some(i), |p| parent[*p]);
                g.nodes[i].cluster || up.any(|p| p == e.from || p == e.to)
            })
            .collect();
        let mut over = |points: &[Point]| {
            let line = flatten(&line_path(points, curve));
            let around = bounds(&line);
            spent += placed.nodes.len();
            let mut count = 0;
            for (r, own) in placed.nodes.iter().zip(&own) {
                let meets = r.x < around.right()
                    && around.x < r.right()
                    && r.y < around.bottom()
                    && around.y < r.bottom();
                if *own || !meets {
                    continue;
                }
                let inner = room_of(r, (2.0, 2.0));
                spent += line.len();
                count += usize::from(line.windows(2).any(|w| crosses(w[0], w[1], &inner)));
            }
            count
        };
        let mut left = over(&route.points);
        let mut points = route.points.clone();
        for _ in 0..3 {
            if left == 0 {
                break;
            }
            let mut more = Vec::with_capacity(points.len() * 2);
            for w in points.windows(2) {
                more.extend([w[0], w[0].lerp(w[1], 0.5)]);
            }
            more.extend(points.last());
            points = more;
            let still = over(&points);
            if still < left {
                left = still;
                route.points.clone_from(&points);
            }
        }
        // If its course itself cuts a corner, it goes around that corner.
        for _ in 0..3 {
            if left == 0 {
                break;
            }
            let hit = route.points.windows(2).enumerate().find_map(|(k, w)| {
                let blocks = |i: usize| {
                    let wide = room_of(&placed.nodes[i], (2.0, 2.0));
                    !own[i] && crosses(w[0], w[1], &wide)
                };
                (0..g.nodes.len()).find(|&i| blocks(i)).map(|i| (k, i))
            });
            let Some((k, i)) = hit else {
                break;
            };
            let mut best = None;
            for air in [12.0, 24.0] {
                let r = room_of(&placed.nodes[i], (air, air));
                let corners = [
                    Point::new(r.x, r.y),
                    Point::new(r.right(), r.y),
                    Point::new(r.right(), r.bottom()),
                    Point::new(r.x, r.bottom()),
                ];
                for c in corners {
                    let mut points = route.points.clone();
                    points.splice(k + 1..k + 1, [c, c]);
                    let count = over(&points);
                    let length = polyline_length(&points);
                    if count < left
                        && best
                            .as_ref()
                            .is_none_or(|b: &(usize, f64, _)| (count, length) < (b.0, b.1))
                    {
                        best = Some((count, length, points));
                    }
                }
            }
            let Some((count, _, points)) = best else {
                break;
            };
            left = count;
            route.points = points;
        }
    }
    Ok(())
}

/// Moves texts that another line runs through along their own line, to the
/// nearest place where they cover nothing. Where there is none they stay;
/// the number of these comes back.
pub(crate) fn clear_labels(
    g: &Graph,
    placed: &mut Placed,
    curve: Curve,
    deadline: &Deadline,
) -> Result<usize> {
    /// What looking for crossings may cost.
    const MOST: usize = 40_000_000;
    let size = |i: usize| (g.edges[i].label_w, g.edges[i].label_h);
    let box_at = |i: usize, at: Point| {
        let (w, h) = size(i);
        Rect::centered(at, w + 4.0, h + 4.0)
    };
    if !g.edges.iter().any(|e| e.label_w > 0.0) {
        return Ok(0);
    }
    let mut left = 0;
    let mut lines: Vec<(Rect, Vec<Point>)> = Vec::with_capacity(placed.edges.len());
    for r in &placed.edges {
        let line = if r.points.len() < 2 {
            Vec::new()
        } else {
            flatten(&line_path(&r.points, curve))
        };
        lines.push((bounds(&line), line));
    }
    let nodes: Vec<Rect> = (g.nodes.iter().zip(&placed.nodes))
        .filter(|(n, _)| !n.cluster)
        .map(|(_, r)| *r)
        .collect();
    let meet = |a: &Rect, b: &Rect| {
        a.x <= b.right() && b.x <= a.right() && a.y <= b.bottom() && b.y <= a.bottom()
    };
    let mut spent = 0;
    for i in 0..g.edges.len() {
        let (Some(at), e) = (placed.edges[i].label, &g.edges[i]) else {
            continue;
        };
        if e.label_w <= 0.0 || e.from == e.to || lines[i].1.len() < 2 || spent > MOST {
            continue;
        }
        deadline.check()?;
        let cut = |r: &Rect, near: &[usize]| {
            near.iter().any(|&k| {
                let (b, line) = &lines[k];
                meet(b, r) && line.windows(2).any(|w| crosses(w[0], w[1], r))
            })
        };
        let here = box_at(i, at);
        spent += lines.len();
        let touched: Vec<usize> = (0..lines.len())
            .filter(|&k| k != i && meet(&lines[k].0, &here))
            .collect();
        if !cut(&here, &touched) {
            continue;
        }
        let line = &lines[i].1;
        let length = polyline_length(line).max(1e-9);
        // Where on its line it stands now.
        let steps = ((length / 5.0) as usize).clamp(1, 400);
        let share = |k: usize| k as f64 / steps as f64;
        let now = (0..=steps)
            .min_by(|a, b| {
                let d = |k: usize| point_along(line, share(k)).dist(at);
                d(*a).total_cmp(&d(*b))
            })
            .unwrap_or(0);
        let reach = room_of(&lines[i].0, size(i));
        let near: Vec<usize> = (0..lines.len())
            .filter(|&k| k != i && meet(&lines[k].0, &reach))
            .collect();
        let mut blocks: Vec<Rect> = nodes.iter().filter(|r| meet(r, &reach)).copied().collect();
        for (k, r) in placed.edges.iter().enumerate() {
            if let Some(at) = r.label
                && k != i
                && g.edges[k].label_w > 0.0
            {
                blocks.push(box_at(k, at));
            }
        }
        let points: usize = near.iter().map(|&k| lines[k].1.len()).sum();
        left += 1;
        for far in 1..=steps {
            let mut found = None;
            for k in [now.checked_add(far), now.checked_sub(far)] {
                let Some(k) = k.filter(|k| *k <= steps) else {
                    continue;
                };
                let p = point_along(line, share(k));
                let r = box_at(i, p);
                spent += blocks.len() + points;
                if distance(&placed.edges[i].points, p) < OFF - 1.0
                    && !blocks.iter().any(|b| meet(b, &r))
                    && !cut(&r, &near)
                {
                    found = Some(p);
                    break;
                }
            }
            if found.is_some() {
                placed.edges[i].label = found;
                left -= 1;
                break;
            }
        }
    }
    Ok(left)
}

/// The box around a line with room for a text on it.
fn room_of(line: &Rect, (w, h): (f64, f64)) -> Rect {
    Rect::new(line.x - w, line.y - h, line.w + 2.0 * w, line.h + 2.0 * h)
}

/// The box around an outline or a line.
pub fn bounds(hull: &[Point]) -> Rect {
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

/// How much of `taken` a text of size `w` by `h` around `p` covers.
fn covered(p: Point, w: f64, h: f64, taken: &[Rect]) -> f64 {
    let r = Rect::centered(p, w + 4.0, h + 4.0);
    taken
        .iter()
        .map(|t| {
            let x = r.right().min(t.right()) - r.x.max(t.x);
            let y = r.bottom().min(t.bottom()) - r.y.max(t.y);
            if x > 0.0 && y > 0.0 { x * y } else { 0.0 }
        })
        .sum()
}

/// Like [`free_place`], and of the free places on the line the one where the
/// text covers the least of `lines`, which it may lie on if it has to. The
/// search starts at `share` of the line.
pub fn place_on(
    line: &[Point],
    share: f64,
    w: f64,
    h: f64,
    taken: &[Rect],
    lines: &[Rect],
) -> Point {
    let mut best: Option<(f64, Point)> = None;
    for step in 0..=88 {
        // From the middle to both ends in turn.
        let off = f64::from((step + 1) / 2) * 0.02;
        let at = if step % 2 == 0 {
            share + off
        } else {
            share - off
        };
        if !(0.05..=0.95).contains(&at) {
            continue;
        }
        let p = point_along(line, at);
        if best.is_some_and(|b| b.0 == 0.0) || covered(p, w, h, taken) > 0.0 {
            continue;
        }
        let c = covered(p, w, h, lines);
        if best.is_none_or(|b| c < b.0 - 1e-6) {
            best = Some((c, p));
        }
    }
    best.map_or_else(|| free_place(line, w, h, taken), |b| b.1)
}

/// The place for a text of size `w` by `h` on a line where it covers the
/// least of `taken`, as near to the middle of the line as it can be. If there
/// is no free place on the line, places beside it are tried too.
pub fn free_place(line: &[Point], w: f64, h: f64, taken: &[Rect]) -> Point {
    const SHARES: [f64; 13] = [
        0.5, 0.44, 0.56, 0.38, 0.62, 0.32, 0.68, 0.26, 0.74, 0.2, 0.8, 0.14, 0.86,
    ];
    let covers = |p: Point| covered(p, w, h, taken);
    let mut best = (f64::INFINITY, Point::default());
    let beside = [
        (0.0, 0.0),
        (0.0, -0.5),
        (0.0, 0.5),
        (-0.5, 0.0),
        (0.5, 0.0),
        (0.0, -1.0),
        (0.0, 1.0),
    ];
    for (dx, dy) in beside {
        for t in SHARES {
            let on = point_along(line, t);
            let p = Point::new(on.x + dx * (w + 8.0), on.y + dy * (h + 8.0));
            let c = covers(p);
            if c < best.0 - 1e-6 {
                best = (c, p);
            }
            if c == 0.0 {
                return p;
            }
        }
    }
    best.1
}

/// Whether a piece of a line runs through a box.
pub fn crosses(a: Point, b: Point, r: &Rect) -> bool {
    let (mut from, mut to) = (0.0f64, 1.0f64);
    for (p, d, low, high) in [
        (a.x, b.x - a.x, r.x, r.right()),
        (a.y, b.y - a.y, r.y, r.bottom()),
    ] {
        if d.abs() < 1e-9 {
            if p < low || p > high {
                return false;
            }
            continue;
        }
        let (u, v) = ((low - p) / d, (high - p) / d);
        from = from.max(u.min(v));
        to = to.min(u.max(v));
    }
    from < to
}

/// Cuts the end of a line off where it enters a shape.
pub fn clip_end(points: &mut Vec<Point>, hull: &[Point]) {
    points.reverse();
    clip_start(points, hull);
    points.reverse();
}

/// Moves the end of a line back by `d` along itself, to make room for an
/// arrowhead. Returns the direction the line had at its end.
pub fn shorten_end(points: &mut [Point], d: f64) -> Point {
    let n = points.len();
    if n < 2 {
        return Point::new(0.0, 1.0);
    }
    let (a, b) = (points[n - 2], points[n - 1]);
    let len = a.dist(b);
    if len < 1e-9 {
        return Point::new(0.0, 1.0);
    }
    let dir = Point::new((b.x - a.x) / len, (b.y - a.y) / len);
    if d > 0.0 {
        // Never past the point before.
        let back = d.min(len * 0.9);
        points[n - 1] = Point::new(b.x - dir.x * back, b.y - dir.y * back);
    }
    dir
}

/// The points of a line with right angles, for the curves that are made of
/// steps; others stay as they are. Steps leave and arrive along the way the
/// diagram runs, so that no line runs along the side of a node and heads
/// point at it straight.
pub fn steps(points: Vec<Point>, curve: Curve, horizontal: bool) -> Vec<Point> {
    /// Room for a turn at the start, and at the end with a head on it.
    const TURN: (f64, f64) = (10.0, 20.0);
    let share = match curve {
        Curve::Step => None,
        Curve::StepBefore => Some(false),
        Curve::StepAfter => Some(true),
        _ => return points,
    };
    let Some(first) = points.first().copied() else {
        return points;
    };
    let mut out = vec![first];
    let mut push = |p: Point| {
        // A point on the way between two others says nothing.
        if let [.., a, b] = out[..]
            && ((a.x - b.x).abs() < 1e-6
                && (b.x - p.x).abs() < 1e-6
                && (p.y - b.y) * (b.y - a.y) >= 0.0
                || (a.y - b.y).abs() < 1e-6
                    && (b.y - p.y).abs() < 1e-6
                    && (p.x - b.x) * (b.x - a.x) >= 0.0)
        {
            out.pop();
        }
        out.push(p);
    };
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (along, across) = if horizontal {
            (b.x - a.x, b.y - a.y)
        } else {
            (b.y - a.y, b.x - a.x)
        };
        if along.abs() > 1e-6 && across.abs() > 1e-6 {
            let half = along.abs() / 2.0;
            let way = match share {
                None => half,
                Some(false) => half.min(TURN.0),
                Some(true) => along.abs() - half.min(TURN.1),
            } * along.signum();
            if horizontal {
                push(Point::new(a.x + way, a.y));
                push(Point::new(a.x + way, b.y));
            } else {
                push(Point::new(a.x, a.y + way));
                push(Point::new(b.x, a.y + way));
            }
        }
        push(b);
    }
    out
}

/// A line through points, drawn the way `curve` says.
pub fn line_path(points: &[Point], curve: Curve) -> Geom {
    let mut pb = PathBuilder::new();
    let Some(first) = points.first() else {
        return pb.build();
    };
    pb.move_to(first.x, first.y);
    if points.len() < 2 {
        return pb.build();
    }
    if points.len() == 2 {
        pb.line_to(points[1].x, points[1].y);
        return pb.build();
    }
    match curve {
        // The steps are points of their own by now: see `steps`.
        Curve::Linear | Curve::Step | Curve::StepBefore | Curve::StepAfter => {
            for p in &points[1..] {
                pb.line_to(p.x, p.y);
            }
        }
        Curve::Rounded | Curve::Corners(_) => {
            let r = match curve {
                Curve::Corners(r) => f64::from(r),
                _ => 8.0,
            };
            for i in 1..points.len() - 1 {
                let (a, b, c) = (points[i - 1], points[i], points[i + 1]);
                let (la, lc) = (a.dist(b), b.dist(c));
                if la < 1e-6 || lc < 1e-6 {
                    continue;
                }
                let ra = r.min(la / 2.0);
                let rc = r.min(lc / 2.0);
                let p1 = b.lerp(a, ra / la);
                let p2 = b.lerp(c, rc / lc);
                pb.line_to(p1.x, p1.y);
                pb.quad_to(b.x, b.y, p2.x, p2.y);
            }
            let last = points[points.len() - 1];
            pb.line_to(last.x, last.y);
        }
        Curve::Smooth => {
            // A Catmull-Rom curve through the points, as cubic pieces.
            for i in 0..points.len() - 1 {
                let p0 = points[i.saturating_sub(1)];
                let p1 = points[i];
                let p2 = points[i + 1];
                let p3 = points[(i + 2).min(points.len() - 1)];
                let c1 = Point::new(p1.x + (p2.x - p0.x) / 6.0, p1.y + (p2.y - p0.y) / 6.0);
                let c2 = Point::new(p2.x - (p3.x - p1.x) / 6.0, p2.y - (p3.y - p1.y) / 6.0);
                pb.cubic_to(c1.x, c1.y, c2.x, c2.y, p2.x, p2.y);
            }
        }
        Curve::Basis => {
            // A uniform cubic B-spline with the end points held.
            let n = points.len();
            let (mut p0, mut p1) = (points[0], points[1]);
            pb.line_to((5.0 * p0.x + p1.x) / 6.0, (5.0 * p0.y + p1.y) / 6.0);
            let piece = |pb: &mut PathBuilder, p0: Point, p1: Point, p: Point| {
                pb.cubic_to(
                    (2.0 * p0.x + p1.x) / 3.0,
                    (2.0 * p0.y + p1.y) / 3.0,
                    (p0.x + 2.0 * p1.x) / 3.0,
                    (p0.y + 2.0 * p1.y) / 3.0,
                    (p0.x + 4.0 * p1.x + p.x) / 6.0,
                    (p0.y + 4.0 * p1.y + p.y) / 6.0,
                );
            };
            for p in &points[2..n] {
                piece(&mut pb, p0, p1, *p);
                p0 = p1;
                p1 = *p;
            }
            piece(&mut pb, p0, p1, p1);
            pb.line_to(p1.x, p1.y);
        }
    }
    pb.build()
}

/// The points of an outline, with every curve cut into short straight
/// pieces. Good for measuring along a line as it is drawn.
pub fn flatten(geom: &Geom) -> Vec<Point> {
    const PIECES: usize = 8;
    if let Geom::Polygon { points } | Geom::Polyline { points } = geom {
        return points.clone();
    }
    let Geom::Path { segments } = geom else {
        return Vec::new();
    };
    let mut out: Vec<Point> = Vec::with_capacity(segments.len() * PIECES);
    let mut start = Point::default();
    let mut cur = Point::default();
    for seg in segments {
        match *seg {
            Seg::Move(p) => {
                start = p;
                cur = p;
                out.push(p);
            }
            Seg::Line(p) => {
                cur = p;
                out.push(p);
            }
            Seg::Quad(c, p) => {
                for i in 1..=PIECES {
                    let t = i as f64 / PIECES as f64;
                    out.push(cur.lerp(c, t).lerp(c.lerp(p, t), t));
                }
                cur = p;
            }
            Seg::Cubic(a, b, p) => {
                for i in 1..=PIECES {
                    let t = i as f64 / PIECES as f64;
                    let (ab, bc, cd) = (cur.lerp(a, t), a.lerp(b, t), b.lerp(p, t));
                    out.push(ab.lerp(bc, t).lerp(bc.lerp(cd, t), t));
                }
                cur = p;
            }
            Seg::Close => {
                cur = start;
                out.push(start);
            }
        }
    }
    out
}

/// The length of a line through points, measured along straight pieces.
pub fn polyline_length(points: &[Point]) -> f64 {
    points.windows(2).map(|w| w[0].dist(w[1])).sum()
}

/// The point a share `t` of the way along a line through points.
pub fn point_along(points: &[Point], t: f64) -> Point {
    let total = polyline_length(points);
    let mut want = total * t.clamp(0.0, 1.0);
    for w in points.windows(2) {
        let d = w[0].dist(w[1]);
        if want <= d && d > 0.0 {
            return w[0].lerp(w[1], want / d);
        }
        want -= d;
    }
    points.last().copied().unwrap_or_default()
}

/// A filled triangle with its tip at `tip`, pointing along `dir`.
pub fn arrow_head(tip: Point, dir: Point, length: f64, half_width: f64, color: Color) -> Item {
    let base = Point::new(tip.x - dir.x * length, tip.y - dir.y * length);
    let n = Point::new(-dir.y, dir.x);
    Item::Shape(Shape::new(
        polygon(vec![
            tip,
            Point::new(base.x + n.x * half_width, base.y + n.y * half_width),
            Point::new(base.x - n.x * half_width, base.y - n.y * half_width),
        ]),
        Some(color),
        None,
    ))
}

/// An open arrowhead: two strokes that meet at `tip`.
pub fn open_head(tip: Point, dir: Point, length: f64, half_width: f64, stroke: Stroke) -> Item {
    let base = Point::new(tip.x - dir.x * length, tip.y - dir.y * length);
    let n = Point::new(-dir.y, dir.x);
    Item::Shape(Shape::new(
        Geom::Polyline {
            points: vec![
                Point::new(base.x + n.x * half_width, base.y + n.y * half_width),
                tip,
                Point::new(base.x - n.x * half_width, base.y - n.y * half_width),
            ],
        },
        None,
        Some(stroke),
    ))
}

/// A cross centred on `c`, turned to the direction of the line.
pub fn cross_head(c: Point, dir: Point, half: f64, stroke: Stroke) -> Item {
    let n = Point::new(-dir.y, dir.x);
    let a = Point::new(dir.x + n.x, dir.y + n.y);
    let b = Point::new(dir.x - n.x, dir.y - n.y);
    let k = half / std::f64::consts::SQRT_2;
    Item::Shape(Shape::new(
        Geom::Path {
            segments: vec![
                Seg::Move(Point::new(c.x - a.x * k, c.y - a.y * k)),
                Seg::Line(Point::new(c.x + a.x * k, c.y + a.y * k)),
                Seg::Move(Point::new(c.x - b.x * k, c.y - b.y * k)),
                Seg::Line(Point::new(c.x + b.x * k, c.y + b.y * k)),
            ],
        },
        None,
        Some(stroke),
    ))
}

/// The sum of many numbers, with what each addition would lose carried
/// along.
pub fn sum_of(values: impl IntoIterator<Item = f64>) -> f64 {
    let (mut sum, mut lost) = (0.0f64, 0.0f64);
    for v in values {
        let next = sum + v;
        lost += if sum.abs() >= v.abs() {
            (sum - next) + v
        } else {
            (v - next) + sum
        };
        sum = next;
    }
    sum + lost
}

/// A calculated number without the noise at its end: 0.1 + 0.2 is 0.3. All
/// 15 digits a number surely holds stay.
pub fn tidy(v: f64) -> f64 {
    format!("{v:.14e}").parse().unwrap_or(v)
}

/// A number as it was written: without a fraction where there is none, and
/// short where it would have very many digits.
pub fn plain_number(v: f64) -> String {
    if v == 0.0 {
        "0".to_string()
    } else if v.abs() > 1e18 || v.abs() < 1e-6 {
        format!("{v:e}")
    } else {
        format!("{v}")
    }
}

/// Keeps only links that lead to web pages or mail, so that a scene never
/// carries a link that runs script.
pub fn safe_link(link: Option<&String>) -> Option<String> {
    let l = link?.trim();
    let lower = l.to_ascii_lowercase();
    (["http://", "https://", "mailto:"]
        .iter()
        .any(|s| lower.starts_with(s))
        && l.len() <= 2048
        // Nothing that could end an attribute or a tag where a program
        // writes the link into markup without care.
        && !l
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || "\"'<>`\\".contains(c)))
    .then(|| l.to_string())
}

/// How bright a colour is to the eye, from 0 to 1.
fn luminance(c: Color) -> f64 {
    let part = |v: u8| {
        let v = f64::from(v) / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * part(c.r) + 0.7152 * part(c.g) + 0.0722 * part(c.b)
}

/// How well two colours can be told apart, from 1 (not at all) to 21.
pub fn contrast(a: Color, b: Color) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// The near black that texts on light fills are written in.
const DARK_INK: Color = Color::hex(0x1f1f1f);

/// The colour for a text on `fill`: `wish` if it reads well there, else
/// white or near black, whichever reads better.
pub fn ink_on(fill: Color, wish: Color) -> Color {
    if contrast(fill, wish) >= 4.5 {
        wish
    } else if contrast(fill, Color::WHITE) >= contrast(fill, DARK_INK) {
        Color::WHITE
    } else {
        DARK_INK
    }
}

/// A fill close to `colour` on which a text reads well: made darker until
/// white stands out on it, or on a dark picture lighter until near black
/// does. Returns the fill and the colour of the text.
pub fn fill_for_text(colour: Color, dark: bool) -> (Color, Color) {
    let ink = if dark { DARK_INK } else { Color::WHITE };
    let mut fill = colour;
    for _ in 0..12 {
        if contrast(fill, ink) >= 4.5 {
            break;
        }
        fill = if dark {
            fill.lighten(4.0)
        } else {
            fill.darken(4.0)
        };
    }
    (fill, ink)
}

/// A box with rounded corners and a text in its middle.
pub fn text_box(
    out: &mut Vec<Item>,
    r: Rect,
    fill: Color,
    border: Option<Stroke>,
    block: &crate::text::TextBlock,
) {
    out.push(Item::Shape(Shape::rect(r, 4.0, Some(fill), border)));
    block.draw_centered(out, r.center());
}

/// A text, as large as asked for if it fits into `w` by `h`:
/// on one line, else broken between words into lines, else smaller.
pub fn fitted(text: &str, size: f64, ink: Color, w: f64, h: f64) -> crate::text::TextBlock {
    let rich = crate::text::RichText::parse(text, false);
    let style = crate::text::TextStyle::new(size, ink);
    let one = crate::text::TextBlock::layout(&rich, &style, None);
    if one.width <= w && one.height <= h {
        return one;
    }
    // Lines break between words: the longest one says how large it can be.
    let longest = rich
        .lines
        .iter()
        .flatten()
        .filter(|span| !span.formula)
        .flat_map(|span| {
            let mut look = crate::text::TextStyle::new(size, ink);
            look.bold = span.bold;
            look.italic = span.italic;
            span.text
                .split_whitespace()
                .map(move |word| crate::text::TextBlock::simple(word, &look).width)
        })
        .fold(0.0, f64::max);
    let size = if longest > w {
        size * w / longest * 0.98
    } else {
        size
    };
    let style = crate::text::TextStyle::new(size.max(4.0), ink);
    let broken = crate::text::TextBlock::layout(&rich, &style, Some(w));
    if broken.width <= w && broken.height <= h {
        return broken;
    }
    let one = crate::text::TextBlock::layout(&rich, &style, None);
    let scale = (w / one.width.max(1.0))
        .min(h / one.height.max(1.0))
        .min(1.0);
    crate::text::TextBlock::layout(
        &rich,
        &crate::text::TextStyle::new((size * scale).max(4.0), ink),
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_have_right_angles_and_run_along_the_flow_at_both_ends() {
        let route = vec![
            Point::new(0.0, 0.0),
            Point::new(40.0, 60.0),
            Point::new(40.0, 90.0),
            Point::new(-20.0, 150.0),
        ];
        for curve in [Curve::Step, Curve::StepBefore, Curve::StepAfter] {
            for horizontal in [false, true] {
                let turn = |p: &Point| if horizontal { Point::new(p.y, p.x) } else { *p };
                let pts = steps(route.iter().map(turn).collect(), curve, horizontal);
                let pts: Vec<Point> = pts.iter().map(turn).collect();
                for w in pts.windows(2) {
                    let (dx, dy) = ((w[0].x - w[1].x).abs(), (w[0].y - w[1].y).abs());
                    assert!(dx < 1e-6 || dy < 1e-6, "{curve:?} {w:?}");
                    assert!(dx + dy > 1e-6, "{curve:?} {w:?}");
                }
                let n = pts.len();
                assert_eq!((pts[0], pts[n - 1]), (route[0], route[3]));
                assert!(pts[1].x == pts[0].x && pts[1].y > pts[0].y, "{pts:?}");
                assert!(pts[n - 2].x == pts[n - 1].x && pts[n - 2].y < pts[n - 1].y);
            }
        }
        // Other curves keep their points.
        assert_eq!(steps(route.clone(), Curve::Smooth, false), route);
        assert_eq!(steps(Vec::new(), Curve::Step, false), vec![]);
    }

    #[test]
    fn lines_are_cut_at_the_outline() {
        let hull = rect_points(&Rect::new(0.0, 0.0, 100.0, 50.0));
        let mut pts = vec![Point::new(50.0, 25.0), Point::new(50.0, 200.0)];
        clip_start(&mut pts, &hull);
        assert_eq!(pts, vec![Point::new(50.0, 50.0), Point::new(50.0, 200.0)]);
        let mut pts = vec![
            Point::new(50.0, -200.0),
            Point::new(50.0, 10.0),
            Point::new(50.0, 25.0),
        ];
        clip_end(&mut pts, &hull);
        assert_eq!(pts, vec![Point::new(50.0, -200.0), Point::new(50.0, 0.0)]);
    }

    #[test]
    fn only_harmless_links_survive() {
        assert_eq!(
            safe_link(Some(&"https://example.com/a".to_string())).as_deref(),
            Some("https://example.com/a")
        );
        assert_eq!(safe_link(Some(&"javascript:alert(1)".to_string())), None);
        assert_eq!(safe_link(Some(&" JaVaScRiPt:alert(1)".to_string())), None);
        assert_eq!(
            safe_link(Some(&"data:text/html,<script>".to_string())),
            None
        );
        assert_eq!(safe_link(Some(&"file:///etc/passwd".to_string())), None);
    }

    #[test]
    fn basis_curve_starts_and_ends_at_the_points() {
        let pts = [
            Point::new(0.0, 0.0),
            Point::new(10.0, 50.0),
            Point::new(0.0, 100.0),
        ];
        let Geom::Path { segments } = line_path(&pts, Curve::Basis) else {
            panic!()
        };
        assert_eq!(segments.first(), Some(&Seg::Move(pts[0])));
        assert_eq!(segments.last(), Some(&Seg::Line(pts[2])));
    }
}
