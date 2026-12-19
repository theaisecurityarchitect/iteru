//! The hand-drawn look: lines that are not quite straight, outlines gone over
//! twice, and areas filled with strokes of a thick pen.
//!
//! It works on a finished scene, so every kind of diagram has it. Texts,
//! formulas, arrowheads and the places of things stay as they are. The same
//! seed always gives the same picture.

use crate::error::Result;
use crate::geom::{Color, Point, Rect};
use crate::limits::Deadline;
use crate::scene::{Geom, Item, Role, Seg, Shape, Stroke};

/// Things smaller than this are drawn as they are.
const SMALL: f64 = 14.0;
/// How far a point of a long line may be off.
const ROUGH: f64 = 1.1;
/// How thick the strokes of a filling are, and how far apart.
const PEN: f64 = 4.0;
const GAP: f64 = 5.2;
/// The most strokes in one filling; a larger area has thicker ones.
const MAX_STROKES: f64 = 400.0;
/// Outlines with more pieces than this are drawn as they are.
const MAX_PIECES: usize = 20_000;
/// The direction of the strokes: up to the right.
const ANGLE: f64 = -41.0;
/// How far the control points of a quarter circle are out.
const KAPPA: f64 = 0.552_284_8;

/// Numbers that look like chance and are the same every time.
struct Chance(u64);

impl Chance {
    /// The next number, between -1 and 1.
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        (z >> 11) as f64 / (1_u64 << 52) as f64 - 1.0
    }

    fn near(&mut self, p: Point, far: f64) -> Point {
        Point::new(p.x + far * self.next(), p.y + far * self.next())
    }
}

/// Draws all shapes again as if by hand, on the colour `paper`.
pub fn sketch(items: &mut Vec<Item>, seed: u64, paper: Color, deadline: &Deadline) -> Result<()> {
    walk(items, Role::Other, &mut Chance(seed), paper, deadline)
}

fn walk(
    items: &mut Vec<Item>,
    role: Role,
    chance: &mut Chance,
    paper: Color,
    deadline: &Deadline,
) -> Result<()> {
    let mut out = Vec::with_capacity(items.len());
    for item in items.drain(..) {
        deadline.check()?;
        match item {
            Item::Group(mut g) => {
                walk(&mut g.items, g.role, chance, paper, deadline)?;
                out.push(Item::Group(g));
            }
            Item::Shape(s) if by_hand(&s, role) => redraw(&s, chance, paper, &mut out),
            other => out.push(other),
        }
    }
    *items = out;
    Ok(())
}

/// Whether a shape is drawn anew. Letters and signs of formulas and icons are
/// outlines that are only filled; they stay readable as they are.
fn by_hand(s: &Shape, role: Role) -> bool {
    let Some(r) = s.geom.bounds() else {
        return false;
    };
    let free = matches!(s.geom, Geom::Path { .. });
    let pieces = match &s.geom {
        Geom::Path { segments } => segments.len(),
        Geom::Polygon { points } | Geom::Polyline { points } => points.len(),
        _ => 4,
    };
    s.picture.is_none()
        && pieces <= MAX_PIECES
        && r.w.max(r.h) >= SMALL
        && r.w.max(r.h) < 1.0e6
        && (s.stroke.is_some() || (!free && role != Role::EdgeLabel))
}

fn redraw(s: &Shape, chance: &mut Chance, paper: Color, out: &mut Vec<Item>) {
    let segs = outline(&s.geom);
    if let Some(fill) = s.fill.filter(|f| f.a > 0) {
        fill_by_hand(&s.geom, &segs, fill, paper, chance, out);
    }
    let Some(stroke) = &s.stroke else { return };
    let closed = matches!(
        s.geom,
        Geom::Rect { .. } | Geom::Ellipse { .. } | Geom::Polygon { .. }
    ) || segs.iter().any(|s| matches!(s, Seg::Close));
    // Dashes drawn twice would fill each other's gaps.
    let twice = closed && stroke.dash.is_empty();
    let mut drawn = rough(&segs, closed, chance);
    if twice {
        drawn.extend(rough(&segs, closed, chance));
    }
    let mut stroke = stroke.clone();
    if twice {
        stroke.thickness *= 0.8;
    }
    stroke.round = true;
    out.push(Item::Shape(Shape {
        geom: Geom::Path { segments: drawn },
        fill: None,
        stroke: Some(stroke),
        picture: None,
    }));
}

/// The outline as pieces of a path.
fn outline(geom: &Geom) -> Vec<Seg> {
    let through = |points: &[Point], close: bool| {
        let mut out: Vec<Seg> = points
            .iter()
            .enumerate()
            .map(|(i, p)| if i == 0 { Seg::Move(*p) } else { Seg::Line(*p) })
            .collect();
        if close && !out.is_empty() {
            out.push(Seg::Close);
        }
        out
    };
    match geom {
        Geom::Rect {
            x,
            y,
            width,
            height,
            radius,
        } => {
            let (l, t, r, b) = (*x, *y, x + width, y + height);
            let c = radius.min(width / 2.0).min(height / 2.0);
            let p = Point::new;
            if c <= 0.0 {
                return through(&[p(l, t), p(r, t), p(r, b), p(l, b)], true);
            }
            let k = c * (1.0 - KAPPA);
            vec![
                Seg::Move(p(l + c, t)),
                Seg::Line(p(r - c, t)),
                Seg::Cubic(p(r - k, t), p(r, t + k), p(r, t + c)),
                Seg::Line(p(r, b - c)),
                Seg::Cubic(p(r, b - k), p(r - k, b), p(r - c, b)),
                Seg::Line(p(l + c, b)),
                Seg::Cubic(p(l + k, b), p(l, b - k), p(l, b - c)),
                Seg::Line(p(l, t + c)),
                Seg::Cubic(p(l, t + k), p(l + k, t), p(l + c, t)),
                Seg::Close,
            ]
        }
        Geom::Ellipse { center, rx, ry } => {
            let at = |x: f64, y: f64| Point::new(center.x + x * rx, center.y + y * ry);
            let k = KAPPA;
            vec![
                Seg::Move(at(1.0, 0.0)),
                Seg::Cubic(at(1.0, k), at(k, 1.0), at(0.0, 1.0)),
                Seg::Cubic(at(-k, 1.0), at(-1.0, k), at(-1.0, 0.0)),
                Seg::Cubic(at(-1.0, -k), at(-k, -1.0), at(0.0, -1.0)),
                Seg::Cubic(at(k, -1.0), at(1.0, -k), at(1.0, 0.0)),
                Seg::Close,
            ]
        }
        Geom::Line { from, to } => through(&[*from, *to], false),
        Geom::Polygon { points } => through(points, true),
        Geom::Polyline { points } => through(points, false),
        Geom::Path { segments } => segments.clone(),
    }
}

/// The outline once more, a little off everywhere. Corners do not quite meet
/// in a closed outline; the ends of an open line stay where they are, because
/// something stands there.
fn rough(segs: &[Seg], closed: bool, chance: &mut Chance) -> Vec<Seg> {
    let off = |len: f64| ROUGH * (len / 40.0).min(1.0);
    let mut out = Vec::with_capacity(segs.len() * 2);
    let mut start = Point::default();
    // Where the pen should be and where it is.
    let (mut cur, mut pen) = (Point::default(), Point::default());
    // A straight side bends a little between its ends.
    let side = |from: Point, to: Point, pen: Point, last: bool, chance: &mut Chance| {
        let d = off(from.dist(to));
        let end = if last { to } else { chance.near(to, 0.6 * d) };
        let a = chance.near(pen.lerp(end, 0.35), d);
        let b = chance.near(pen.lerp(end, 0.7), d);
        (Seg::Cubic(a, b, end), end)
    };
    for (i, seg) in segs.iter().enumerate() {
        let last = !closed
            && !matches!(
                segs.get(i + 1),
                Some(Seg::Line(_) | Seg::Quad(..) | Seg::Cubic(..))
            );
        match *seg {
            Seg::Move(p) => {
                (start, cur) = (p, p);
                pen = if closed { chance.near(p, 0.5) } else { p };
                out.push(Seg::Move(pen));
            }
            Seg::Line(p) => {
                let (seg, end) = side(cur, p, pen, last, chance);
                out.push(seg);
                (cur, pen) = (p, end);
            }
            Seg::Quad(a, p) => {
                let d = off(cur.dist(a) + a.dist(p));
                let end = if last { p } else { chance.near(p, 0.4 * d) };
                out.push(Seg::Quad(chance.near(a, d), end));
                (cur, pen) = (p, end);
            }
            Seg::Cubic(a, b, p) => {
                let d = off(cur.dist(a) + a.dist(b) + b.dist(p));
                let end = if last { p } else { chance.near(p, 0.4 * d) };
                out.push(Seg::Cubic(chance.near(a, d), chance.near(b, d), end));
                (cur, pen) = (p, end);
            }
            Seg::Close => {
                if cur.dist(start) > 0.01 {
                    let (seg, end) = side(cur, start, pen, false, chance);
                    out.push(seg);
                    pen = end;
                }
                cur = start;
            }
        }
    }
    out
}

/// Fills an outline: a pale ground that hides what lies behind, and strokes
/// of a thick pen on it.
fn fill_by_hand(
    geom: &Geom,
    segs: &[Seg],
    fill: Color,
    paper: Color,
    chance: &mut Chance,
    out: &mut Vec<Item>,
) {
    // Quieter where the colour is strong, for the sake of the text on it.
    let far = |a: u8, b: u8| f64::from(a.abs_diff(b)) / 255.0;
    let strong = far(fill.r, paper.r)
        .max(far(fill.g, paper.g))
        .max(far(fill.b, paper.b));
    let mut ground = fill.mix(paper, 0.5 - 0.3 * strong);
    ground.a = fill.a;
    out.push(Item::Shape(Shape::new(geom.clone(), Some(ground), None)));
    let Some(r) = geom.bounds() else { return };
    let strokes = strokes(&parts(segs), r, chance);
    if strokes.1.is_empty() {
        return;
    }
    out.push(Item::Shape(Shape::new(
        Geom::Path {
            segments: strokes.1,
        },
        None,
        Some(Stroke::new(fill, strokes.0)),
    )));
}

/// The outline as closed rings of straight pieces.
fn parts(segs: &[Seg]) -> Vec<Vec<Point>> {
    let mut out: Vec<Vec<Point>> = Vec::new();
    let mut from = 0;
    for i in 1..=segs.len() {
        if i == segs.len() || matches!(segs[i], Seg::Move(_)) {
            let geom = Geom::Path {
                segments: segs[from..i].to_vec(),
            };
            out.push(super::draw::flatten(&geom));
            from = i;
        }
    }
    out
}

/// Strokes that fill the rings, and how thick they are.
fn strokes(rings: &[Vec<Point>], r: Rect, chance: &mut Chance) -> (f64, Vec<Seg>) {
    let (sin, cos) = ANGLE.to_radians().sin_cos();
    // Turned so that the strokes lie level.
    let turn = |p: Point| Point::new(p.x * cos + p.y * sin, p.y * cos - p.x * sin);
    let back = |x: f64, y: f64| Point::new(x * cos - y * sin, x * sin + y * cos);
    let rings: Vec<Vec<Point>> = rings
        .iter()
        .map(|ring| ring.iter().map(|p| turn(*p)).collect())
        .collect();
    let all = || rings.iter().flatten().map(|p| p.y);
    let (low, high) = (
        all().fold(f64::INFINITY, f64::min),
        all().fold(f64::NEG_INFINITY, f64::max),
    );
    if !(low.is_finite() && high.is_finite()) {
        return (PEN, Vec::new());
    }
    let grow = ((high - low) / GAP / MAX_STROKES).max(1.0);
    // Thin bars get a thinner pen, so that it stays inside them.
    let fine = (r.w.min(r.h) / 12.0).clamp(0.3, 1.0);
    let (gap, pen) = (GAP * grow * fine, PEN * grow * fine);
    let mut out = Vec::new();
    // Counted from the same place everywhere, so that areas side by side
    // look like one.
    let mut line = (low / gap).floor() + 0.5;
    let mut cuts: Vec<(f64, i32)> = Vec::new();
    while line * gap < high {
        let y = line * gap;
        line += 1.0;
        cuts.clear();
        for ring in &rings {
            for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                if (a.y <= y) != (b.y <= y) {
                    let x = a.x + (y - a.y) / (b.y - a.y) * (b.x - a.x);
                    cuts.push((x, if a.y <= y { 1 } else { -1 }));
                }
            }
        }
        cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut wind = 0;
        let mut from = 0.0;
        for (x, way) in &cuts {
            if wind == 0 {
                from = *x;
            }
            wind += way;
            // The corners of the pen stay inside.
            let (a, b) = (from + 0.45 * pen, x - 0.45 * pen);
            if wind == 0 && b - a > 0.5 {
                let sway = 0.35 * fine;
                out.push(Seg::Move(back(a, y + sway * chance.next())));
                out.push(Seg::Line(back(b, y + sway * chance.next())));
            }
        }
    }
    (pen, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strokes_stay_inside_and_the_seed_decides() {
        let geom = Geom::Ellipse {
            center: Point::new(100.0, 50.0),
            rx: 80.0,
            ry: 40.0,
        };
        let draw = |seed| {
            let shape = Shape::new(
                geom.clone(),
                Some(Color::rgb(255, 0, 0)),
                Some(Stroke::new(Color::rgb(0, 0, 0), 1.0)),
            );
            let mut items = vec![Item::Shape(shape)];
            let white = Color::rgb(255, 255, 255);
            let limits = crate::Limits::default();
            sketch(&mut items, seed, white, &Deadline::start(limits.max_time)).unwrap();
            items
        };
        let items = draw(1);
        assert_eq!(items.len(), 3);
        assert_eq!(items, draw(1));
        assert_ne!(items, draw(2));
        let Item::Shape(Shape {
            geom: Geom::Path { segments },
            ..
        }) = &items[1]
        else {
            panic!("no strokes");
        };
        assert!(segments.len() > 20);
        for s in segments {
            let (Seg::Move(p) | Seg::Line(p)) = s else {
                panic!("{s:?}")
            };
            let far = ((p.x - 100.0) / 80.0).powi(2) + ((p.y - 50.0) / 40.0).powi(2);
            assert!(far < 1.01, "{p:?}");
        }
    }

    #[test]
    fn open_lines_keep_their_ends() {
        let segs = outline(&Geom::Polyline {
            points: vec![
                Point::new(0.0, 0.0),
                Point::new(90.0, 0.0),
                Point::new(90.0, 70.0),
            ],
        });
        let drawn = rough(&segs, false, &mut Chance(3));
        assert_eq!(drawn[0], Seg::Move(Point::new(0.0, 0.0)));
        assert!(matches!(drawn[2], Seg::Cubic(_, _, p) if p == Point::new(90.0, 70.0)));
    }
}
