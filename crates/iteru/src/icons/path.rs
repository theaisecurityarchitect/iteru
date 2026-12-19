//! Outlines in the notation of SVG paths: reading and writing them, and the
//! change from the even-odd rule to the non-zero one.
//!
//! The reader is taken over from Kheru, which reads the same strings.

use crate::geom::Point;
use crate::scene::{Seg, round};

/// Numbers in an outline beyond this are refused.
const MAX_NUMBER: f64 = 1.0e5;

/// The most steps an outline has.
pub const MAX_STEPS: usize = 5000;

fn scaled(p: Point, f: f64) -> Point {
    Point::new(p.x * f, p.y * f)
}

/// The point opposite to `c`, seen from `p`.
fn mirrored(p: Point, c: Point) -> Point {
    scaled(p, 2.0) - c
}

/// Draws an outline and remembers what later segments refer to.
#[derive(Default)]
struct Pen {
    items: Vec<Seg>,
    start: Point,
    last: Point,
    /// Where a cubic curve that continues smoothly has its first control point.
    next_cubic: Point,
    /// The control point that continues into the first segment smoothly.
    into_start: Point,
    /// Whether the current outline has a segment.
    open: bool,
}

impl Pen {
    fn move_to(&mut self, p: Point) {
        // Written with the first segment: a move alone draws nothing.
        self.start = p;
        self.last = p;
        self.next_cubic = p;
        self.into_start = p;
        self.open = false;
    }

    fn begin(&mut self, first_control: Point) {
        if !self.open {
            self.items.push(Seg::Move(self.start));
            self.into_start = mirrored(self.start, first_control);
            self.open = true;
        }
    }

    fn line_to(&mut self, p: Point) {
        self.begin(self.start);
        self.items.push(Seg::Line(p));
        self.last = p;
        self.next_cubic = p;
    }

    /// The control point of a quadratic curve that continues smoothly.
    fn next_quad(&self) -> Point {
        scaled(self.next_cubic, 1.5) - scaled(self.last, 0.5)
    }

    fn quad_to(&mut self, c: Point, end: Point) {
        let third = |p: Point| scaled(p + scaled(c, 2.0), 1.0 / 3.0);
        self.cubic_to(third(self.last), third(end), end);
    }

    fn cubic_to(&mut self, a: Point, b: Point, end: Point) {
        self.begin(a);
        self.items.push(Seg::Cubic(a, b, end));
        self.last = end;
        self.next_cubic = mirrored(end, b);
    }

    fn close(&mut self, smooth: bool) {
        if self.open {
            if smooth {
                self.cubic_to(self.next_cubic, self.into_start, self.start);
            }
            self.items.push(Seg::Close);
        }
        self.move_to(self.start);
    }
}

fn too_many() -> String {
    format!("an outline has at most {MAX_STEPS} pieces; an arc counts as up to four")
}

struct Scanner<'s> {
    bytes: &'s [u8],
    text: &'s str,
    pos: usize,
}

impl Scanner<'_> {
    fn skip(&mut self) {
        while let Some(b) = self.bytes.get(self.pos) {
            if b.is_ascii_whitespace() || *b == b',' {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn fail<T>(&self, what: &str) -> Result<T, String> {
        Err(format!("{what} expected at byte {} of the path", self.pos))
    }

    /// Whether another number follows.
    fn more(&mut self) -> bool {
        self.skip();
        matches!(
            self.bytes.get(self.pos),
            Some(b'0'..=b'9' | b'.' | b'-' | b'+')
        )
    }

    fn number(&mut self) -> Result<f64, String> {
        self.skip();
        let start = self.pos;
        let digits = |s: &mut Self| {
            let from = s.pos;
            while matches!(s.bytes.get(s.pos), Some(b'0'..=b'9')) {
                s.pos += 1;
            }
            s.pos > from
        };
        if matches!(self.bytes.get(self.pos), Some(b'-' | b'+')) {
            self.pos += 1;
        }
        let mut any = digits(self);
        if self.bytes.get(self.pos) == Some(&b'.') {
            self.pos += 1;
            any |= digits(self);
        }
        if !any {
            self.pos = start;
            return self.fail("a number");
        }
        if matches!(self.bytes.get(self.pos), Some(b'e' | b'E')) {
            let back = self.pos;
            self.pos += 1;
            if matches!(self.bytes.get(self.pos), Some(b'-' | b'+')) {
                self.pos += 1;
            }
            if !digits(self) {
                self.pos = back;
            }
        }
        match self.text[start..self.pos].parse::<f64>() {
            Ok(v) if v.abs() <= MAX_NUMBER => Ok(v),
            _ => Err(format!(
                "the number at byte {start} of the path is too large"
            )),
        }
    }

    /// A single 0 or 1, which may stand without a space after it.
    fn flag(&mut self) -> Result<bool, String> {
        self.skip();
        let flag = match self.bytes.get(self.pos) {
            Some(b'0') => false,
            Some(b'1') => true,
            _ => return self.fail("0 or 1"),
        };
        self.pos += 1;
        Ok(flag)
    }
}

/// Reads the notation SVG uses for outlines.
pub fn parse(text: &str) -> Result<Vec<Seg>, String> {
    let mut s = Scanner {
        bytes: text.as_bytes(),
        text,
        pos: 0,
    };
    let mut pen = Pen::default();
    // The kind of curve the last segment was; only such a one is continued.
    let mut previous = b' ';
    let mut first = true;
    loop {
        s.skip();
        let Some(&command) = s.bytes.get(s.pos) else {
            break;
        };
        let kind = command.to_ascii_uppercase();
        if !command.is_ascii_alphabetic() || first && kind != b'M' {
            return s.fail(if first {
                "the command M"
            } else {
                "a command such as M, L, C or Z"
            });
        }
        first = false;
        s.pos += 1;
        let relative = command.is_ascii_lowercase();
        if kind == b'Z' {
            pen.close(false);
            previous = kind;
            continue;
        }
        let mut kind = kind;
        loop {
            let from = if relative { pen.last } else { Point::default() };
            let point = |s: &mut Scanner| -> Result<Point, String> {
                Ok(Point::new(s.number()?, s.number()?) + from)
            };
            match kind {
                b'M' => pen.move_to(point(&mut s)?),
                b'L' => pen.line_to(point(&mut s)?),
                b'H' => pen.line_to(Point::new(s.number()? + from.x, pen.last.y)),
                b'V' => pen.line_to(Point::new(pen.last.x, s.number()? + from.y)),
                b'C' => {
                    let (a, b, c) = (point(&mut s)?, point(&mut s)?, point(&mut s)?);
                    pen.cubic_to(a, b, c);
                }
                b'S' => {
                    let a = if matches!(previous, b'C' | b'S') {
                        pen.next_cubic
                    } else {
                        pen.last
                    };
                    let (b, c) = (point(&mut s)?, point(&mut s)?);
                    pen.cubic_to(a, b, c);
                }
                b'Q' => {
                    let (c, end) = (point(&mut s)?, point(&mut s)?);
                    pen.quad_to(c, end);
                }
                b'T' => {
                    let c = if matches!(previous, b'Q' | b'T') {
                        pen.next_quad()
                    } else {
                        pen.last
                    };
                    let end = point(&mut s)?;
                    pen.quad_to(c, end);
                }
                b'A' => {
                    let (rx, ry, turn) = (s.number()?, s.number()?, s.number()?);
                    let (large, sweep) = (s.flag()?, s.flag()?);
                    let end = point(&mut s)?;
                    arc(&mut pen, rx.abs(), ry.abs(), turn, large, sweep, end);
                }
                _ => {
                    return Err(format!(
                        "\"{}\" is not a path command; use M, L, H, V, C, S, Q, T, A or Z",
                        command as char
                    ));
                }
            }
            previous = kind;
            // Stopped here, a long text costs no more than it may.
            if pen.items.len() > MAX_STEPS {
                return Err(too_many());
            }
            if !s.more() {
                break;
            }
            // Further points after a move are lines.
            if kind == b'M' {
                kind = b'L';
            }
        }
    }
    Ok(pen.items)
}

/// Draws a part of an ellipse up to `end` with cubic curves.
fn arc(pen: &mut Pen, rx: f64, ry: f64, turn: f64, large: bool, sweep: bool, end: Point) {
    use std::f64::consts::{FRAC_PI_2, TAU};
    let start = pen.last;
    if start == end {
        return;
    }
    if rx < 1.0e-9 || ry < 1.0e-9 {
        pen.line_to(end);
        return;
    }
    let (sin, cos) = turn.to_radians().sin_cos();
    // Seen from the middle between both ends, with the ellipse upright.
    let half = scaled(start - end, 0.5);
    let x = cos * half.x + sin * half.y;
    let y = -sin * half.x + cos * half.y;
    // An ellipse that cannot reach both ends is made larger.
    let need = (x / rx).powi(2) + (y / ry).powi(2);
    let grow = need.max(1.0).sqrt();
    let (rx, ry) = (rx * grow, ry * grow);
    let (u, v) = (x / rx, y / ry);
    let d = u * u + v * v;
    let mut k = ((1.0 - d) / d).max(0.0).sqrt();
    if large == sweep {
        k = -k;
    }
    // The centre on the unit circle, and the angles of both ends.
    let (cu, cv) = (k * v, -k * u);
    let a0 = (v - cv).atan2(u - cu);
    let a1 = (-v - cv).atan2(-u - cu);
    let mut sweep_angle = a1 - a0;
    if sweep && sweep_angle < 0.0 {
        sweep_angle += TAU;
    } else if !sweep && sweep_angle > 0.0 {
        sweep_angle -= TAU;
    }
    let middle = scaled(start + end, 0.5);
    let place = |u: f64, v: f64| {
        let (x, y) = ((u + cu) * rx, (v + cv) * ry);
        Point::new(cos * x - sin * y, sin * x + cos * y) + middle
    };
    let parts = (sweep_angle.abs() / FRAC_PI_2 - 1.0e-9)
        .ceil()
        .clamp(1.0, 4.0);
    let step = sweep_angle / parts;
    let reach = 4.0 / 3.0 * (step / 4.0).tan();
    for i in 0..parts as usize {
        let (s0, c0) = (a0 + step * i as f64).sin_cos();
        let (s1, c1) = (a0 + step * (i + 1) as f64).sin_cos();
        let to = if i + 1 == parts as usize {
            end
        } else {
            place(c1, s1)
        };
        pen.cubic_to(
            place(c0 - reach * s0, s0 + reach * c0),
            place(c1 + reach * s1, s1 - reach * c1),
            to,
        );
    }
}

/// Writes an outline as a path.
pub fn write(segs: &[Seg]) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for seg in segs {
        let (letter, points): (char, &[Point]) = match seg {
            Seg::Move(p) => ('M', &[*p]),
            Seg::Line(p) => ('L', &[*p]),
            Seg::Quad(a, p) => ('Q', &[*a, *p]),
            Seg::Cubic(a, b, p) => ('C', &[*a, *b, *p]),
            Seg::Close => ('Z', &[]),
        };
        out.push(letter);
        for (i, p) in points.iter().enumerate() {
            let gap = if i > 0 { " " } else { "" };
            let _ = write!(out, "{gap}{} {}", round(p.x), round(p.y));
        }
    }
    out
}

/// Changes every point of an outline.
pub fn map(segs: &[Seg], f: impl Fn(Point) -> Point) -> Vec<Seg> {
    segs.iter()
        .map(|s| match *s {
            Seg::Move(p) => Seg::Move(f(p)),
            Seg::Line(p) => Seg::Line(f(p)),
            Seg::Quad(a, p) => Seg::Quad(f(a), f(p)),
            Seg::Cubic(a, b, p) => Seg::Cubic(f(a), f(b), f(p)),
            Seg::Close => Seg::Close,
        })
        .collect()
}

/// The most parts of an outline that are looked at for the even-odd rule.
const MAX_PARTS: usize = 200;

/// Turns the parts of an outline drawn for the even-odd rule so that the
/// non-zero rule fills the same: what lies in an odd number of others runs the
/// other way round. `None` if outlines cross, which would have to be cut, or
/// if there are too many to look at. `left` is what may be spent on looking.
pub fn for_non_zero(segs: &[Seg], left: &mut usize) -> Option<Vec<Seg>> {
    let mut parts: Vec<Vec<Seg>> = Vec::new();
    for seg in segs {
        if matches!(seg, Seg::Move(_)) || parts.is_empty() {
            parts.push(Vec::new());
        }
        if let Some(part) = parts.last_mut() {
            part.push(*seg);
        }
    }
    if parts.len() > MAX_PARTS {
        return None;
    }
    let flat: Vec<Vec<Point>> = parts.iter().map(|p| flatten(p)).collect();
    if crossing(&flat, left)? {
        return None;
    }
    let mut out = Vec::with_capacity(segs.len());
    for (i, part) in parts.iter().enumerate() {
        let Some(&at) = flat[i].first() else { continue };
        let around = flat
            .iter()
            .enumerate()
            .filter(|(k, other)| *k != i && inside(other, at))
            .count();
        let area: f64 = flat[i]
            .iter()
            .zip(flat[i].iter().cycle().skip(1))
            .map(|(a, b)| a.x * b.y - b.x * a.y)
            .sum();
        if (area > 0.0) == (around % 2 == 0) {
            out.extend_from_slice(part);
        } else {
            out.extend(backwards(part));
        }
    }
    Some(out)
}

/// Whether two sides of closed outlines truly cross. `None` if there are too
/// many sides.
fn crossing(parts: &[Vec<Point>], left: &mut usize) -> Option<bool> {
    let sides: Vec<(Point, Point)> = parts
        .iter()
        .flat_map(|p| p.iter().copied().zip(p.iter().copied().cycle().skip(1)))
        .filter(|(a, b)| a.dist(*b) > 1e-9)
        .collect();
    *left = left.checked_sub(sides.len() * sides.len() / 2)?;
    let size = sides
        .iter()
        .map(|(a, _)| a.x.abs().max(a.y.abs()))
        .fold(0.0, f64::max);
    // Outlines that only touch, or overlap by a hair, look the same.
    let hair = 1e-3 * size;
    let off = |a: Point, b: Point, p: Point| {
        ((b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)) / a.dist(b)
    };
    let parted = |x: f64, y: f64| (x > hair && y < -hair) || (x < -hair && y > hair);
    Some(sides.iter().enumerate().any(|(i, (a, b))| {
        sides[i + 1..].iter().any(|(c, d)| {
            parted(off(*a, *b, *c), off(*a, *b, *d)) && parted(off(*c, *d, *a), off(*c, *d, *b))
        })
    }))
}

/// The corners of one part, curves in short straight pieces.
pub(super) fn flatten(part: &[Seg]) -> Vec<Point> {
    let mut out = Vec::new();
    let mut last = Point::default();
    for seg in part {
        match *seg {
            Seg::Move(p) | Seg::Line(p) => {
                out.push(p);
                last = p;
            }
            Seg::Quad(a, p) => {
                for i in 1..=4 {
                    let t = f64::from(i) / 4.0;
                    out.push(last.lerp(a, t).lerp(a.lerp(p, t), t));
                }
                last = p;
            }
            Seg::Cubic(a, b, p) => {
                for i in 1..=4 {
                    let t = f64::from(i) / 4.0;
                    let (q, r, s) = (last.lerp(a, t), a.lerp(b, t), b.lerp(p, t));
                    out.push(q.lerp(r, t).lerp(r.lerp(s, t), t));
                }
                last = p;
            }
            Seg::Close => {}
        }
    }
    out
}

fn inside(corners: &[Point], p: Point) -> bool {
    let mut odd = false;
    for (a, b) in corners.iter().zip(corners.iter().cycle().skip(1)) {
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
            odd = !odd;
        }
    }
    odd
}

/// One part, drawn from its end to its start.
fn backwards(part: &[Seg]) -> Vec<Seg> {
    let mut out = Vec::with_capacity(part.len());
    let mut last = Point::default();
    let mut closed = false;
    for seg in part {
        let (back, end) = match *seg {
            Seg::Move(p) => {
                last = p;
                continue;
            }
            Seg::Line(p) => (Seg::Line(last), p),
            Seg::Quad(a, p) => (Seg::Quad(a, last), p),
            Seg::Cubic(a, b, p) => (Seg::Cubic(b, a, last), p),
            Seg::Close => {
                closed = true;
                continue;
            }
        };
        out.push(back);
        last = end;
    }
    out.push(Seg::Move(last));
    out.reverse();
    if closed {
        out.push(Seg::Close);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_read_and_written() {
        let path = "M1 2h3v4H1zm5,5a2 2 0 01 4 0q1 1 2 0t2 0c0 1 1 1 1 0s1-1 1 0";
        let segs = parse(path).unwrap();
        assert_eq!(parse(&write(&segs)).unwrap().len(), segs.len());
        assert!(parse("L1 2").is_err());
        assert!(parse("M1 2 B3").is_err());
        assert!(parse("M1 1e99").is_err());
        assert!(parse(&"M0 0h1".repeat(9000)).is_err());
    }

    #[test]
    fn holes_run_the_other_way() {
        // Two squares that run the same way, one in the other.
        let segs = parse("M0 0H9V9H0ZM3 3H6V6H3Z").unwrap();
        let turned = for_non_zero(&segs, &mut 10_000).unwrap();
        assert_eq!(turned[..5], segs[..5]);
        assert_eq!(write(&turned[5..]), "M3 6L6 6L6 3L3 3Z");
    }
}
