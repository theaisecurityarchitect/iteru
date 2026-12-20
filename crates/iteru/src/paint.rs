//! Paints outlines with gradients, clips and layers onto a small sheet:
//! what coloured letters and drawings with more than plain colours need.

use zeno::{Command, Fill, Mask, Style, Vector};

use crate::error::Error;
use crate::geom::{Color, Point};
use crate::limits::Deadline;

/// The rasterizer counts in fixed point and can only take shapes that span
/// less than 32768 pixels. So a picture is at most this many pixels wide and
/// high, points that lie more than `OUTSIDE` pixels outside of it are moved
/// to that distance (nothing of that can be seen, apart from the slope of a
/// line that comes from very far), and a pen is at most `MAX_PEN` wide.
pub(crate) const MAX_SIDE: f64 = 32_000.0;
const OUTSIDE: f32 = 64.0;
pub(crate) const MAX_PEN: f32 = 128.0;

/// The most points one outline may have.
pub(crate) const MAX_PATH_POINTS: usize = 200_000;

/// The deepest nesting of layers and of clips. What lies deeper is painted
/// without one of its own.
const MAX_NESTED: usize = 64;
/// The most pixels of all layers together.
const MAX_LAYERED: usize = 24 << 20;
/// How many steps a gradient is worked out in.
const STEPS: usize = 1024;

/// A change of place: x' = a·x + c·y + e, y' = b·x + d·y + f.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Matrix(pub [f64; 6]);

impl Matrix {
    pub const NONE: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    pub fn moved(x: f64, y: f64) -> Self {
        Self([1.0, 0.0, 0.0, 1.0, x, y])
    }

    pub fn scaled(x: f64, y: f64) -> Self {
        Self([x, 0.0, 0.0, y, 0.0, 0.0])
    }

    /// `inner` first and then this one.
    pub fn then(self, inner: Self) -> Self {
        let [a, b, c, d, e, f] = self.0;
        let [g, h, i, j, k, l] = inner.0;
        Self([
            a * g + c * h,
            b * g + d * h,
            a * i + c * j,
            b * i + d * j,
            a * k + c * l + e,
            b * k + d * l + f,
        ])
    }

    pub fn at(self, p: Point) -> Point {
        let [a, b, c, d, e, f] = self.0;
        Point::new(a * p.x + c * p.y + e, b * p.x + d * p.y + f)
    }

    /// The same for the rasterizer: numbers an `f32` can hold.
    pub fn vector(self, x: f64, y: f64) -> Vector {
        let p = self.at(Point::new(x, y));
        let far = |v: f64| v.clamp(-1.0e9, 1.0e9) as f32;
        Vector::new(far(p.x), far(p.y))
    }

    /// How much a length grows, on average.
    pub fn scale(self) -> f64 {
        let [a, b, c, d, ..] = self.0;
        (a * d - b * c).abs().sqrt()
    }

    /// The way back, if there is one.
    pub fn back(self) -> Option<Self> {
        let [a, b, c, d, e, f] = self.0;
        let det = a * d - b * c;
        let out = Self([
            d / det,
            -b / det,
            -c / det,
            a / det,
            (c * f - d * e) / det,
            (b * e - a * f) / det,
        ]);
        (det != 0.0 && out.0.iter().all(|v| v.is_finite())).then_some(out)
    }

    /// The box around a box that was moved with it: left, top, right, bottom.
    pub fn around(self, [x0, y0, x1, y1]: [f64; 4]) -> [f64; 4] {
        let corners = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
        let mut out = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for p in corners.map(|(x, y)| self.at(Point::new(x, y))) {
            out = [
                out[0].min(p.x),
                out[1].min(p.y),
                out[2].max(p.x),
                out[3].max(p.y),
            ];
        }
        out
    }
}

/// Moves every point of a path into the box from `lo` to `hi` and then by
/// `-shift`. Returns the box around all points, control points included, or
/// nothing if the path is empty or has a point that is not a number.
fn tame(
    commands: &mut [Command],
    lo: Vector,
    hi: Vector,
    shift: Option<Vector>,
) -> Option<(f32, f32, f32, f32)> {
    let mut b: Option<(f32, f32, f32, f32)> = None;
    let mut ok = true;
    let mut fix = |p: &mut Vector| {
        if !(p.x.is_finite() && p.y.is_finite()) {
            ok = false;
            return;
        }
        p.x = p.x.clamp(lo.x, hi.x);
        p.y = p.y.clamp(lo.y, hi.y);
        if let Some(s) = shift {
            p.x -= s.x;
            p.y -= s.y;
        }
        b = Some(match b {
            None => (p.x, p.y, p.x, p.y),
            Some((x0, y0, x1, y1)) => (x0.min(p.x), y0.min(p.y), x1.max(p.x), y1.max(p.y)),
        });
    };
    for c in commands {
        match c {
            Command::MoveTo(p) | Command::LineTo(p) => fix(p),
            Command::QuadTo(a, p) => {
                fix(a);
                fix(p);
            }
            Command::CurveTo(a, b, p) => {
                fix(a);
                fix(b);
                fix(p);
            }
            Command::Close => {}
        }
    }
    if ok { b } else { None }
}

/// How much of each pixel a path covers.
pub(crate) struct Cover {
    pub alpha: Vec<u8>,
    /// Where the corner lies in the picture.
    pub left: i64,
    pub top: i64,
    pub width: usize,
    pub height: usize,
}

/// Works out the cover of a path in a picture of a given size. `grow` is how
/// far the paint may reach beyond the points of the path (half the pen width,
/// more at corners).
pub(crate) fn cover(
    (width, height): (usize, usize),
    commands: &mut [Command],
    style: Style<'_>,
    grow: f32,
) -> Option<Cover> {
    if commands.len() > MAX_PATH_POINTS {
        return None;
    }
    let (cw, ch) = (width as f32, height as f32);
    let lo = Vector::new(-OUTSIDE, -OUTSIDE);
    let hi = Vector::new(cw + OUTSIDE, ch + OUTSIDE);
    let (x0, y0, x1, y1) = tame(commands, lo, hi, None)?;
    if x1 + grow < 0.0 || y1 + grow < 0.0 || x0 - grow > cw || y0 - grow > ch {
        return None;
    }
    // The shape is drawn at the corner of a sheet of its own size and
    // then laid onto the picture where it belongs. The move is by whole
    // pixels, so the edges come out the same.
    let (tx, ty) = ((x0 - grow).floor(), (y0 - grow).floor());
    tame(commands, lo, hi, Some(Vector::new(tx, ty)))?;
    let mut mask = Mask::new(&*commands);
    mask.style(style);
    let (alpha, place) = mask.render();
    let (mw, mh) = (place.width as usize, place.height as usize);
    if mw == 0 || mh == 0 || alpha.len() < mw * mh {
        return None;
    }
    Some(Cover {
        alpha,
        left: i64::from(place.left) + tx as i64,
        top: i64::from(place.top) + ty as i64,
        width: mw,
        height: mh,
    })
}

/// Colour multiplied by opacity, and the opacity, each from 0 to 1.
type Px = [f32; 4];

fn px(c: Color, alpha: f32) -> Px {
    let a = f32::from(c.a) / 255.0 * alpha.clamp(0.0, 1.0);
    let part = |v: u8| f32::from(v) / 255.0 * a;
    [part(c.r), part(c.g), part(c.b), a]
}

/// How a gradient goes on beyond its ends.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Extend {
    Pad,
    Repeat,
    Reflect,
}

/// Where the colours of a gradient lie.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Course {
    Linear {
        from: Point,
        to: Point,
    },
    /// Between two circles.
    Radial {
        from: Point,
        r0: f64,
        to: Point,
        r1: f64,
    },
    /// Around a point, with angles in degrees against the direction from the
    /// x to the y axis.
    Sweep {
        center: Point,
        start: f64,
        end: f64,
    },
}

/// What an outline is filled with.
pub(crate) enum Brush {
    Solid(Color, f32),
    Gradient {
        course: Course,
        extend: Extend,
        /// The colours in `STEPS` steps.
        ramp: Vec<Px>,
    },
}

impl Brush {
    /// A gradient. Each stop has a place from 0 to 1, a colour and an opacity.
    /// `together` says whether colours are mixed with their opacity, as in
    /// fonts, or apart from it, as in SVG.
    pub fn gradient(
        course: Course,
        extend: Extend,
        stops: &[(f32, Color, f32)],
        together: bool,
    ) -> Self {
        let mut stops: Vec<(f32, Px)> = stops
            .iter()
            .map(|(at, c, alpha)| {
                let mut p = px(*c, *alpha);
                if !together {
                    p = [c.r, c.g, c.b, 0].map(|v| f32::from(v) / 255.0);
                    p[3] = px(*c, *alpha)[3];
                }
                (if at.is_finite() { *at } else { 0.0 }, p)
            })
            .collect();
        // A stop never lies before the one in front of it.
        let mut least = 0.0f32;
        for (at, _) in &mut stops {
            least = least.max(at.clamp(0.0, 1.0));
            *at = least;
        }
        let mut next = 0;
        let ramp = (0..STEPS)
            .map(|i| {
                let t = i as f32 / (STEPS - 1) as f32;
                while stops.get(next).is_some_and(|s| s.0 <= t) {
                    next += 1;
                }
                let p = match (
                    next.checked_sub(1).and_then(|i| stops.get(i)),
                    stops.get(next),
                ) {
                    (None, None) => [0.0; 4],
                    (Some(s), None) | (None, Some(s)) => s.1,
                    (Some(a), Some(b)) => {
                        let part = (t - a.0) / (b.0 - a.0);
                        std::array::from_fn(|i| a.1[i] + (b.1[i] - a.1[i]) * part)
                    }
                };
                if together {
                    p
                } else {
                    [p[0] * p[3], p[1] * p[3], p[2] * p[3], p[3]]
                }
            })
            .collect();
        Self::Gradient {
            course,
            extend,
            ramp,
        }
    }

    /// The colour at a point.
    fn at(&self, p: Point) -> Px {
        match self {
            Self::Solid(c, alpha) => px(*c, *alpha),
            Self::Gradient {
                course,
                extend,
                ramp,
            } => {
                let Some(t) = course.at(p).filter(|t| t.is_finite()) else {
                    return [0.0; 4];
                };
                let t = match extend {
                    Extend::Pad => t.clamp(0.0, 1.0),
                    Extend::Repeat => t.rem_euclid(1.0),
                    Extend::Reflect => {
                        let t = t.rem_euclid(2.0);
                        if t > 1.0 { 2.0 - t } else { t }
                    }
                };
                let i = (t * (STEPS - 1) as f64).round() as usize;
                ramp.get(i).copied().unwrap_or_default()
            }
        }
    }
}

impl Course {
    fn at(&self, p: Point) -> Option<f64> {
        match *self {
            Self::Linear { from, to } => {
                let (dx, dy) = (to.x - from.x, to.y - from.y);
                let long = dx * dx + dy * dy;
                if long == 0.0 {
                    // Both ends in one place: the last colour.
                    return Some(1.0);
                }
                Some(((p.x - from.x) * dx + (p.y - from.y) * dy) / long)
            }
            Self::Radial { from, r0, to, r1 } => {
                // The largest t whose circle goes through the point and has
                // no negative size.
                let (dx, dy, dr) = (to.x - from.x, to.y - from.y, r1 - r0);
                let (px, py) = (p.x - from.x, p.y - from.y);
                let a = dx * dx + dy * dy - dr * dr;
                let b = px * dx + py * dy + r0 * dr;
                let c = px * px + py * py - r0 * r0;
                let fits = |t: f64| t.is_finite() && r0 + t * dr >= 0.0;
                let tiny = 1e-9 * (dx * dx + dy * dy + dr * dr);
                if a.abs() <= tiny {
                    return Some(c / (2.0 * b)).filter(|t| fits(*t));
                }
                let d = b * b - a * c;
                if d < 0.0 {
                    return None;
                }
                let root = d.sqrt();
                let (s, t) = ((b + root) / a, (b - root) / a);
                let (high, low) = if s > t { (s, t) } else { (t, s) };
                [high, low].into_iter().find(|t| fits(*t))
            }
            Self::Sweep { center, start, end } => {
                let angle = (p.y - center.y).atan2(p.x - center.x).to_degrees();
                let angle = (-angle).rem_euclid(360.0);
                if end == start {
                    return Some(if angle < start { 0.0 } else { 1.0 });
                }
                Some((angle - start) / (end - start))
            }
        }
    }
}

/// How a layer is put onto what is below it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Mode {
    Clear,
    Source,
    Below,
    Over,
    Under,
    In,
    BelowIn,
    Out,
    BelowOut,
    Atop,
    BelowAtop,
    Xor,
    Plus,
    Screen,
    Overlay,
    Darken,
    Lighten,
    Dodge,
    Burn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Multiply,
    Hue,
    Saturation,
    Colour,
    Luminosity,
}

impl Mode {
    /// Puts `s` onto `b`.
    fn mix(self, s: Px, b: Px) -> Px {
        let (sa, ba) = (s[3], b[3]);
        // How much of each is kept.
        let keep = |fs: f32, fb: f32| std::array::from_fn(|i| (s[i] * fs + b[i] * fb).min(1.0));
        match self {
            Self::Clear => [0.0; 4],
            Self::Source => s,
            Self::Below => b,
            Self::Over => keep(1.0, 1.0 - sa),
            Self::Under => keep(1.0 - ba, 1.0),
            Self::In => keep(ba, 0.0),
            Self::BelowIn => keep(0.0, sa),
            Self::Out => keep(1.0 - ba, 0.0),
            Self::BelowOut => keep(0.0, 1.0 - sa),
            Self::Atop => keep(ba, 1.0 - sa),
            Self::BelowAtop => keep(1.0 - ba, sa),
            Self::Xor => keep(1.0 - ba, 1.0 - sa),
            Self::Plus => keep(1.0, 1.0),
            _ => {
                if sa <= 0.0 {
                    return b;
                }
                if ba <= 0.0 {
                    return s;
                }
                let pure = |p: Px, a: f32| [p[0] / a, p[1] / a, p[2] / a];
                let mixed = self.blend(pure(s, sa), pure(b, ba));
                let mut out = [0.0; 4];
                for i in 0..3 {
                    let v = mixed[i].clamp(0.0, 1.0);
                    out[i] = s[i] * (1.0 - ba) + b[i] * (1.0 - sa) + sa * ba * v;
                }
                out[3] = sa + ba - sa * ba;
                out
            }
        }
    }

    /// Mixes two solid colours.
    fn blend(self, s: [f32; 3], b: [f32; 3]) -> [f32; 3] {
        let light = |c: [f32; 3]| 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
        let spread = |c: [f32; 3]| c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2]);
        let with_light = |c: [f32; 3], l: f32| {
            let d = l - light(c);
            let c = c.map(|v| v + d);
            let (l, low, high) = (light(c), c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
            let mut c = c;
            if low < 0.0 {
                c = c.map(|v| l + (v - l) * l / (l - low));
            }
            if high > 1.0 {
                c = c.map(|v| l + (v - l) * (1.0 - l) / (high - l));
            }
            c
        };
        let with_spread = |c: [f32; 3], wanted: f32| {
            let low = c[0].min(c[1]).min(c[2]);
            let now = spread(c);
            if now <= 0.0 {
                return [0.0; 3];
            }
            c.map(|v| (v - low) * wanted / now)
        };
        match self {
            Self::Hue => with_light(with_spread(s, spread(b)), light(b)),
            Self::Saturation => with_light(with_spread(b, spread(s)), light(b)),
            Self::Colour => with_light(s, light(b)),
            Self::Luminosity => with_light(b, light(s)),
            _ => std::array::from_fn(|i| self.part(s[i], b[i])),
        }
    }

    fn part(self, s: f32, b: f32) -> f32 {
        let hard = |s: f32, b: f32| {
            if s <= 0.5 {
                b * 2.0 * s
            } else {
                let t = 2.0 * s - 1.0;
                b + t - b * t
            }
        };
        match self {
            Self::Screen => b + s - b * s,
            Self::Overlay => hard(b, s),
            Self::Darken => b.min(s),
            Self::Lighten => b.max(s),
            Self::Dodge if b <= 0.0 => 0.0,
            Self::Dodge if s >= 1.0 => 1.0,
            Self::Dodge => (b / (1.0 - s)).min(1.0),
            Self::Burn if b >= 1.0 => 1.0,
            Self::Burn if s <= 0.0 => 0.0,
            Self::Burn => 1.0 - ((1.0 - b) / s).min(1.0),
            Self::HardLight => hard(s, b),
            Self::SoftLight if s <= 0.5 => b - (1.0 - 2.0 * s) * b * (1.0 - b),
            Self::SoftLight => {
                let d = if b <= 0.25 {
                    ((16.0 * b - 12.0) * b + 4.0) * b
                } else {
                    b.sqrt()
                };
                b + (2.0 * s - 1.0) * (d - b)
            }
            Self::Difference => (b - s).abs(),
            Self::Exclusion => b + s - 2.0 * b * s,
            Self::Multiply => b * s,
            _ => s,
        }
    }
}

/// Straight RGBA, row by row.
pub(crate) struct Pixels {
    pub width: usize,
    pub data: Vec<u8>,
}

impl Pixels {
    pub fn height(&self) -> usize {
        self.data.len() / (self.width * 4).max(1)
    }

    /// The colour between the pixels around a point, clear outside.
    fn at(&self, x: f64, y: f64) -> Px {
        let (x, y) = (x - 0.5, y - 0.5);
        let (left, top) = (x.floor(), y.floor());
        let (fx, fy) = ((x - left) as f32, (y - top) as f32);
        let (w, h) = (self.width as i64, self.height() as i64);
        let mut out = [0.0; 4];
        for (dx, dy, share) in [
            (0, 0, (1.0 - fx) * (1.0 - fy)),
            (1, 0, fx * (1.0 - fy)),
            (0, 1, (1.0 - fx) * fy),
            (1, 1, fx * fy),
        ] {
            let (x, y) = (left as i64 + dx, top as i64 + dy);
            if x < 0 || y < 0 || x >= w || y >= h {
                continue;
            }
            let i = (y * w + x) as usize * 4;
            let Some([r, g, b, a]) = self.data.get(i..i + 4).and_then(|p| p.as_array().copied())
            else {
                continue;
            };
            let p = px(Color { r, g, b, a }, 1.0);
            for c in 0..4 {
                out[c] += p[c] * share;
            }
        }
        out
    }
}

/// A part of a picture that is painted by itself.
pub(crate) struct Sheet<'d> {
    width: usize,
    height: usize,
    /// What is painted so far; the last one is being painted on.
    layers: Vec<Vec<Px>>,
    /// How much of each pixel may be painted. The last one has all in it.
    clips: Vec<Option<Vec<u8>>>,
    /// How many layers and clips too many were begun.
    skipped: (usize, usize),
    deadline: &'d Deadline,
    late: Option<Error>,
}

impl<'d> Sheet<'d> {
    pub fn new(width: usize, height: usize, deadline: &'d Deadline) -> Self {
        Self {
            width,
            height,
            layers: vec![vec![[0.0; 4]; width * height]],
            clips: Vec::new(),
            skipped: (0, 0),
            deadline,
            late: None,
        }
    }

    /// Whether there is still time. Asked before everything that takes some.
    fn goes_on(&mut self) -> bool {
        if self.late.is_none() {
            self.late = self.deadline.check().err();
        }
        self.late.is_none()
    }

    fn cover(&self, commands: &mut [Command], style: Style<'_>, grow: f32) -> Option<Cover> {
        cover((self.width, self.height), commands, style, grow)
    }

    /// Fills or strokes an outline given in pixels. `place` leads from the
    /// brush to the pixels.
    pub fn paint(
        &mut self,
        commands: &mut [Command],
        style: Style<'_>,
        grow: f32,
        brush: &Brush,
        place: Matrix,
    ) {
        if !self.goes_on() {
            return;
        }
        if let Some(c) = self.cover(commands, style, grow) {
            self.lay(Some(&c), brush, place);
        }
    }

    /// Fills everything that may be painted.
    pub fn flood(&mut self, brush: &Brush, place: Matrix) {
        if self.goes_on() {
            self.lay(None, brush, place);
        }
    }

    fn lay(&mut self, cover: Option<&Cover>, brush: &Brush, place: Matrix) {
        // A brush pressed flat has no colours to give.
        let Some(back) = place.back() else {
            return;
        };
        let plain = match brush {
            Brush::Solid(c, alpha) => Some(px(*c, *alpha)),
            Brush::Gradient { .. } => None,
        };
        self.each(cover, |x, y| {
            plain.unwrap_or_else(|| brush.at(back.at(Point::new(x, y))))
        });
    }

    /// Paints every pixel that is covered and may be painted.
    fn each(&mut self, cover: Option<&Cover>, color: impl Fn(f64, f64) -> Px) {
        let (w, h) = (self.width as i64, self.height as i64);
        let (left, top, cw, ch) = cover.map_or((0, 0, w, h), |c| {
            (c.left, c.top, c.width as i64, c.height as i64)
        });
        let clip = self.clips.last().and_then(Option::as_ref);
        let Some(layer) = self.layers.last_mut() else {
            return;
        };
        for y in top.max(0)..(top + ch).min(h) {
            for x in left.max(0)..(left + cw).min(w) {
                let at = (y * w + x) as usize;
                let mut share = cover.map_or(255, |c| {
                    u32::from(c.alpha[((y - top) * cw + x - left) as usize])
                });
                if let Some(clip) = clip {
                    share = share * u32::from(clip[at]) / 255;
                }
                if share == 0 {
                    continue;
                }
                let k = share as f32 / 255.0;
                let s = color(x as f64 + 0.5, y as f64 + 0.5).map(|v| v * k);
                layer[at] = Mode::Over.mix(s, layer[at]);
            }
        }
    }

    /// Draws a picture. `place` leads from its pixels to those of the sheet.
    pub fn image(&mut self, picture: &Pixels, place: Matrix) {
        let (w, h) = (picture.width as f64, picture.height() as f64);
        let Some(back) = place.back().filter(|_| self.goes_on()) else {
            return;
        };
        let [a, b, c, d, ..] = back.0;
        // A few looks per pixel, so that a picture made smaller is smooth.
        let looks = if back.scale() < 0.6 { 1 } else { 3 };
        self.each(None, |x, y| {
            let p = back.at(Point::new(x, y));
            let mut sum = [0.0f32; 4];
            for i in 0..looks * looks {
                let step = |i: usize| (i as f64 + 0.5) / looks as f64 - 0.5;
                let (dx, dy) = (step(i % looks), step(i / looks));
                let (x, y) = (p.x + a * dx + c * dy, p.y + b * dx + d * dy);
                if !(x >= 0.0 && y >= 0.0 && x <= w && y <= h) {
                    continue;
                }
                let (x, y) = (
                    x.clamp(0.5, (w - 0.5).max(0.5)),
                    y.clamp(0.5, (h - 0.5).max(0.5)),
                );
                for (sum, v) in sum.iter_mut().zip(picture.at(x, y)) {
                    *sum += v;
                }
            }
            sum.map(|v| v / (looks * looks) as f32)
        });
    }

    /// Lets only what lies inside of outlines be painted, until
    /// [`Sheet::pop_clip`]. An outline that covers nothing hides everything.
    pub fn push_clip(&mut self, paths: &mut [(Vec<Command>, Fill)]) {
        if self.clips.len() >= MAX_NESTED {
            self.skipped.1 += 1;
            return;
        }
        let mut mask = vec![0u8; self.width * self.height];
        if self.goes_on() {
            for (commands, rule) in paths {
                let Some(c) = self.cover(commands, Style::Fill(*rule), 1.0) else {
                    continue;
                };
                for row in 0..c.height {
                    let y = c.top + row as i64;
                    for col in 0..c.width {
                        let x = c.left + col as i64;
                        if x >= 0 && y >= 0 && x < self.width as i64 && y < self.height as i64 {
                            let m = &mut mask[y as usize * self.width + x as usize];
                            *m = (*m).max(c.alpha[row * c.width + col]);
                        }
                    }
                }
            }
        }
        self.push_mask(mask);
    }

    /// The same with the part of each pixel that may be painted.
    pub fn push_mask(&mut self, mut mask: Vec<u8>) {
        if self.clips.len() >= MAX_NESTED {
            self.skipped.1 += 1;
            return;
        }
        if let Some(outer) = self.clips.last().and_then(Option::as_ref) {
            for (m, o) in mask.iter_mut().zip(outer) {
                *m = (u32::from(*m) * u32::from(*o) / 255) as u8;
            }
        }
        self.clips.push(Some(mask));
    }

    pub fn pop_clip(&mut self) {
        if self.skipped.1 > 0 {
            self.skipped.1 -= 1;
        } else {
            self.clips.pop();
        }
    }

    /// Begins a layer. All that is painted until [`Sheet::pop_layer`] is put
    /// onto the rest as one.
    pub fn push_layer(&mut self) {
        let all = (self.layers.len() + 1) * self.width * self.height;
        if self.layers.len() >= MAX_NESTED || all > MAX_LAYERED {
            self.skipped.0 += 1;
            return;
        }
        self.layers.push(vec![[0.0; 4]; self.width * self.height]);
    }

    /// Takes the last layer away without painting it.
    pub fn take_layer(&mut self) -> Option<Vec<Px>> {
        if self.skipped.0 > 0 {
            self.skipped.0 -= 1;
            return None;
        }
        (self.layers.len() > 1).then(|| self.layers.pop()).flatten()
    }

    /// Puts the last layer onto what is below. Modes that take something
    /// away do so only where may be painted.
    pub fn pop_layer(&mut self, mode: Mode, opacity: f32) {
        let Some(top) = self.take_layer() else {
            return;
        };
        if !self.goes_on() {
            return;
        }
        let clip = self.clips.last().and_then(Option::as_ref);
        let Some(below) = self.layers.last_mut() else {
            return;
        };
        for (i, (b, s)) in below.iter_mut().zip(top).enumerate() {
            let share = clip.map_or(1.0, |c| f32::from(c[i]) / 255.0);
            if share <= 0.0 {
                continue;
            }
            let new = mode.mix(s.map(|v| v * opacity), *b);
            *b = if matches!(mode, Mode::Over) || share >= 1.0 {
                new
            } else {
                std::array::from_fn(|c| b[c] + (new[c] - b[c]) * share)
            };
        }
    }

    /// What was painted, as straight RGBA.
    pub fn finish(mut self) -> Result<Pixels, Error> {
        if let Some(e) = self.late {
            return Err(e);
        }
        let mut data = Vec::with_capacity(self.width * self.height * 4);
        for p in self.layers.swap_remove(0) {
            let a = p[3].clamp(0.0, 1.0);
            let part = |v: f32| {
                if a > 0.0 {
                    (v / a * 255.0).round().clamp(0.0, 255.0) as u8
                } else {
                    0
                }
            };
            data.extend_from_slice(&[
                part(p[0]),
                part(p[1]),
                part(p[2]),
                (a * 255.0).round() as u8,
            ]);
        }
        Ok(Pixels {
            width: self.width,
            data,
        })
    }
}
