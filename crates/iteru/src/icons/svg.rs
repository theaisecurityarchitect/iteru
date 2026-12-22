//! Reads SVG drawings as icons. What can be told with plain outlines stays
//! outlines; a drawing with gradients, clips, masks, filters or pictures is
//! painted here, and the icon then holds a picture.
//!
//! Nothing is loaded, and nothing runs. What is not drawn is named as the
//! reason why an icon cannot be used, instead of showing it wrong.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use super::{Icon, IconShape, MAX_SHAPES, path};
use crate::font::{Fonts, PathSink, SLANT};
use crate::geom::{Color, Point};
use crate::limits::Deadline;
use crate::model::StrokeParts;
use crate::paint::{Course, Extend, Matrix, Mode};
use crate::picture::Picture;
use crate::scene::Seg;

mod css;
mod filter;
mod paint;
mod xml;

use filter::Filter;
use xml::{Child, Node, Tree};

pub(super) type Wrong = String;

/// The longest drawing of one icon in bytes.
const MAX_SVG: usize = 1 << 20;
/// The most elements that are drawn, each use counted.
const MAX_DRAWN: usize = 5000;
/// The most steps of all outlines together.
const MAX_STEPS: usize = 100_000;
/// How deep things may stand in each other, through links too.
const MAX_DEPTH: usize = 80;
/// How many gradients may stand on each other.
const MAX_LINKS: usize = 8;
/// The most bytes of text that are set, each use counted, and what is not
/// seen too.
const MAX_TEXT: usize = 20_000;
/// How long reading and painting one drawing may take.
pub(super) const MAX_TIME: Duration = Duration::from_secs(5);

/// The outline of an ellipse.
pub(super) fn ellipse(x: f64, y: f64, rx: f64, ry: f64) -> String {
    if rx <= 0.0 || ry <= 0.0 {
        return String::new();
    }
    format!(
        "M{} {y}A{rx} {ry} 0 1 1 {} {y}A{rx} {ry} 0 1 1 {} {y}Z",
        x - rx,
        x + rx,
        x - rx
    )
}

/// The outline of a box with round corners.
pub(super) fn rect(x: f64, y: f64, w: f64, h: f64, rx: f64, ry: f64) -> String {
    if w <= 0.0 || h <= 0.0 {
        return String::new();
    }
    let (rx, ry) = (rx.clamp(0.0, w / 2.0), ry.clamp(0.0, h / 2.0));
    if rx <= 0.0 || ry <= 0.0 {
        return format!("M{x} {y}H{}V{}H{x}Z", x + w, y + h);
    }
    let (r, b) = (x + w, y + h);
    format!(
        "M{} {y}H{}A{rx} {ry} 0 0 1 {r} {}V{}A{rx} {ry} 0 0 1 {} {b}H{}A{rx} {ry} 0 0 1 {x} {}V{}A{rx} {ry} 0 0 1 {} {y}Z",
        x + rx,
        r - rx,
        y + ry,
        b - ry,
        r - rx,
        x + rx,
        b - ry,
        y + ry,
        x + rx
    )
}

/// Numbers with spaces or commas between them.
fn numbers(text: &str) -> Option<Vec<f64>> {
    text.split([' ', ',', '\n', '\t', '\r'])
        .filter(|p| !p.is_empty())
        .map(|p| p.parse::<f64>().ok().filter(|v| v.is_finite()))
        .collect()
}

/// A part of one, as `0.5` or `50%`.
fn share(text: &str) -> f64 {
    let v = match text.trim().strip_suffix('%') {
        Some(v) => v.parse::<f64>().map(|v| v / 100.0),
        None => text.trim().parse::<f64>(),
    };
    v.ok()
        .filter(|v| v.is_finite())
        .map_or(1.0, |v| v.clamp(0.0, 1.0))
}

/// A length in units of the drawing. `whole` is what 100 % are and `em` the
/// size of the letters.
fn length(text: &str, whole: f64, em: f64) -> Option<f64> {
    let text = text.trim();
    let end = text
        .char_indices()
        .find(|(i, c)| {
            !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+'))
                && !(matches!(c, 'e' | 'E')
                    && text[i + 1..].starts_with(|n: char| n.is_ascii_digit() || n == '-'))
        })
        .map_or(text.len(), |(i, _)| i);
    let unit = match text[end..].trim() {
        "" | "px" => 1.0,
        "%" => whole / 100.0,
        "em" | "rem" => em,
        "ex" => em / 2.0,
        "pt" => 4.0 / 3.0,
        "pc" => 16.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        _ => return None,
    };
    let v = text[..end].parse::<f64>().ok()? * unit;
    (v.is_finite() && v.abs() < 1e6).then_some(v)
}

/// The name in `url(#name)`, and what is written behind it.
fn address(value: &str) -> Option<(&str, &str)> {
    let (inner, rest) = value.strip_prefix("url(")?.split_once(')')?;
    let inner = inner.trim().trim_matches(['"', '\'']);
    Some((inner.strip_prefix('#')?, rest.trim()))
}

fn read_matrix(text: &str) -> Option<Matrix> {
    let mut out = Matrix::NONE;
    let mut rest = text.trim();
    while !rest.is_empty() {
        let (name, tail) = rest.split_once('(')?;
        let (inner, tail) = tail.split_once(')')?;
        let plain = inner.replace("px", "").replace("deg", "");
        let n = numbers(&plain)?;
        let turn = |deg: f64| {
            let (s, c) = deg.to_radians().sin_cos();
            Matrix([c, s, -s, c, 0.0, 0.0])
        };
        let moved = Matrix::moved;
        let m = match (name.trim(), n.as_slice()) {
            ("translate" | "translateX", [x]) => moved(*x, 0.0),
            ("translateY", [y]) => moved(0.0, *y),
            ("translate", [x, y]) => moved(*x, *y),
            ("scale", [k]) => Matrix::scaled(*k, *k),
            ("scale", [x, y]) => Matrix::scaled(*x, *y),
            ("scaleX", [x]) => Matrix::scaled(*x, 1.0),
            ("scaleY", [y]) => Matrix::scaled(1.0, *y),
            ("rotate", [a]) => turn(*a),
            ("rotate", [a, x, y]) => moved(*x, *y).then(turn(*a)).then(moved(-x, -y)),
            ("skewX", [a]) => Matrix([1.0, 0.0, a.to_radians().tan(), 1.0, 0.0, 0.0]),
            ("skewY", [a]) => Matrix([1.0, a.to_radians().tan(), 0.0, 1.0, 0.0, 0.0]),
            ("matrix", [a, b, c, d, e, f]) => Matrix([*a, *b, *c, *d, *e, *f]),
            _ => return None,
        };
        out = out.then(m);
        rest = tail.trim_start_matches([' ', ',', '\n', '\t', '\r']);
    }
    out.0
        .iter()
        .all(|v| v.is_finite() && v.abs() < 1e6)
        .then_some(out)
}

/// Brings an area into a box as `preserveAspectRatio` says.
fn fitted(area: [f64; 4], into: [f64; 4], how: Option<&str>) -> Option<Matrix> {
    let ([x, y, w, h], [tx, ty, tw, th]) = (area, into);
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let how = how.unwrap_or("xMidYMid meet").trim();
    let (kx, ky) = (tw / w, th / h);
    let (kx, ky) = if how.starts_with("none") {
        (kx, ky)
    } else if how.ends_with("slice") {
        (kx.max(ky), kx.max(ky))
    } else {
        (kx.min(ky), kx.min(ky))
    };
    let part = |low: &str, high: &str| {
        if how.contains(low) {
            0.0
        } else if how.contains(high) {
            1.0
        } else {
            0.5
        }
    };
    let dx = tx + (tw - w * kx) * part("xMin", "xMax");
    let dy = ty + (th - h * ky) * part("YMin", "YMax");
    Some(Matrix([kx, 0.0, 0.0, ky, dx - x * kx, dy - y * ky]))
}

/// What something is painted with, as it is written.
#[derive(Debug, Clone)]
enum Paint {
    None,
    /// `currentColor`.
    Ink,
    Own(Color),
    /// A gradient by its name, and what is taken without one.
    Server(String, Option<Color>),
}

/// How the ends and the corners of a line look.
#[derive(Debug, Clone, Copy, PartialEq)]
enum End {
    Butt,
    Round,
    Square,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Corner {
    Sharp,
    Round,
    Cut,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Side {
    Start,
    Middle,
    End,
}

/// What a group hands on to the drawings in it.
#[derive(Debug, Clone)]
struct Look {
    fill: Paint,
    line: Paint,
    thickness: f64,
    dash: Vec<f64>,
    dash_offset: f64,
    end: End,
    corner: Corner,
    miter: f64,
    even_odd: bool,
    clip_even_odd: bool,
    fill_opacity: f64,
    line_opacity: f64,
    /// What `currentColor` means, if not the colour of the text.
    current: Option<Color>,
    hidden: bool,
    size: f64,
    bold: bool,
    italic: bool,
    side: Side,
    raise: f64,
    /// Leads to the area of the icon.
    matrix: Matrix,
}

/// What holds for one element as a whole.
#[derive(Default)]
struct Own {
    opacity: Option<f64>,
    mode: Option<Mode>,
    clip: Option<String>,
    mask: Option<String>,
    filter: Option<String>,
    transform: Option<String>,
    /// Neither it nor anything in it is drawn.
    gone: bool,
}

/// What an outline is filled with, worked out.
#[derive(Debug, Clone)]
enum Fill {
    None,
    Ink,
    Own(Color),
    Gradient(Rc<Gradient>),
}

impl Fill {
    fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }
}

#[derive(Debug)]
struct Gradient {
    course: Course,
    extend: Extend,
    stops: Vec<(f32, Color, f32)>,
    /// Leads from the gradient to the coordinates of the outline.
    place: Matrix,
}

#[derive(Clone)]
struct Line {
    paint: Fill,
    thickness: f64,
    dash: Vec<f64>,
    dash_offset: f64,
    end: End,
    corner: Corner,
    miter: f64,
    opacity: f64,
}

/// One outline in its own coordinates.
struct Drawing {
    segs: Vec<Seg>,
    matrix: Matrix,
    even_odd: bool,
    fill: Fill,
    fill_opacity: f64,
    line: Option<Line>,
}

/// Outlines in the area of the icon, each with whether it follows the
/// even-odd rule. What lies in one of them is seen.
type Clip = Vec<(Vec<Seg>, bool)>;

struct Mask {
    ops: Vec<Op>,
    /// Where it holds; outside nothing is seen.
    region: Vec<Seg>,
    /// Whether opacity counts, and not brightness.
    alpha: bool,
}

struct Group {
    ops: Vec<Op>,
    opacity: f64,
    mode: Mode,
    clips: Vec<Clip>,
    mask: Option<Mask>,
    /// With how many pixels a unit has.
    filter: Option<(Filter, f64)>,
}

enum Op {
    Shape(Box<Drawing>),
    /// With what leads from its pixels to the area of the icon.
    Image(Picture, Matrix),
    Group(Box<Group>),
}

/// Reads a drawing. `view` is its area, if the drawing is the inside of an
/// SVG and not a whole one. `turn` gives the size of the finished icon and
/// what leads to it, from the size of the drawing. `until` is the clock for
/// all of it.
pub(super) fn drawing(
    text: &str,
    view: Option<[f64; 4]>,
    turn: impl Fn(f64, f64) -> ([f64; 2], Matrix),
    until: &Deadline,
) -> Result<Icon, Wrong> {
    if text.len() > MAX_SVG {
        return Err(format!("it has more than {MAX_SVG} bytes"));
    }
    if text.contains("<!ENTITY") {
        return Err("it declares entities".into());
    }
    let tree = Tree::read(text)?;
    let mut sheet = css::Sheet::default();
    for (i, n) in tree.nodes.iter().enumerate() {
        if n.name == "style" {
            sheet.add(&tree.words(i));
        }
    }
    sheet.sort();
    let mut whole = None;
    let area = match view {
        Some(area) => area,
        None => {
            let root = tree
                .inside(0)
                .find(|i| tree.nodes[*i].name == "svg")
                .ok_or("it is no SVG")?;
            whole = Some(root);
            let n = &tree.nodes[root];
            let side = |key: &str| n.get(key).and_then(|v| length(v, 0.0, 16.0));
            match n.get("viewBox").and_then(numbers).as_deref() {
                Some([x, y, w, h]) => [*x, *y, *w, *h],
                _ => [
                    0.0,
                    0.0,
                    side("width").unwrap_or(0.0),
                    side("height").unwrap_or(0.0),
                ],
            }
        }
    };
    let [x, y, w, h] = area;
    let fits = |v: f64| v.is_finite() && v > 0.0 && v < 1e6;
    if !(fits(w) && fits(h) && x.abs() < 1e6 && y.abs() < 1e6) {
        return Err("it does not say how large it is".into());
    }
    let (size, turned) = turn(w, h);
    let look = Look {
        // What says nothing about its colour takes that of the text.
        fill: Paint::Ink,
        line: Paint::None,
        thickness: 1.0,
        dash: Vec::new(),
        dash_offset: 0.0,
        end: End::Butt,
        corner: Corner::Sharp,
        miter: 4.0,
        even_odd: false,
        clip_even_odd: false,
        fill_opacity: 1.0,
        line_opacity: 1.0,
        current: None,
        hidden: false,
        size: 16.0,
        bold: false,
        italic: false,
        side: Side::Start,
        raise: 0.0,
        matrix: turned.then(Matrix::moved(-x, -y)),
    };
    let mut reader = Reader {
        tree: &tree,
        sheet: &sheet,
        size: (w, h),
        drawn: 0,
        steps: 0,
        open: HashSet::new(),
        clipping: false,
        until,
        text: 0,
        pictures: HashMap::new(),
        pixels: 0,
    };
    let mut ops = Vec::new();
    match whole {
        Some(root) => {
            let (own, look) = reader.look(root, &look)?;
            if !own.gone {
                let mut inner = Vec::new();
                reader.children(root, &look, 0, &mut inner)?;
                reader.wrapped(own, &look, inner, &mut ops)?;
            }
        }
        None => reader.children(0, &look, 0, &mut ops)?,
    }
    // Also for what was read last: rules may be missing from it.
    reader.in_time()?;
    if !ops.iter().any(shows) {
        return Err("it has no outlines".into());
    }
    let mut shapes = Vec::new();
    // What may be spent on looking for outlines that cross.
    let mut left = 20_000_000;
    let icon = if plain(&ops, 1.0, size, &mut left, &mut shapes).is_some() {
        Icon {
            view: size,
            shapes,
            ..Icon::default()
        }
    } else {
        Icon {
            view: size,
            picture: Some(paint::picture(&ops, size, until)?),
            ..Icon::default()
        }
    };
    icon.ready().map_err(|(_, why)| why)?;
    Ok(icon)
}

fn shows(op: &Op) -> bool {
    match op {
        Op::Shape(_) | Op::Image(..) => true,
        Op::Group(g) => g.ops.iter().any(shows),
    }
}

/// Makes the open ends of a line longer by `by`: what square ends look like.
fn longer(segs: &[Seg], by: f64) -> Vec<Seg> {
    let mut out = Vec::with_capacity(segs.len() + 4);
    // From one point away from the first of some others that is elsewhere.
    let beyond = |p: Point, others: &[Point]| {
        let q = others.iter().find(|q| p.dist(**q) > 1e-9);
        let q = q.copied().unwrap_or(Point::new(p.x - 1.0, p.y));
        let k = by / p.dist(q);
        Point::new(p.x + (p.x - q.x) * k, p.y + (p.y - q.y) * k)
    };
    let (mut start, mut last) = (Point::default(), Point::default());
    let mut i = 0;
    while i < segs.len() {
        if let Seg::Move(p) = segs[i] {
            (start, last) = (p, p);
            i += 1;
            continue;
        }
        let rest = &segs[i..];
        let end = rest
            .iter()
            .position(|s| matches!(s, Seg::Move(_) | Seg::Close));
        let part = &rest[..end.unwrap_or(rest.len())];
        let closed = matches!(end.map(|e| rest[e]), Some(Seg::Close));
        let first = match part.first() {
            Some(Seg::Line(p)) => vec![*p],
            Some(Seg::Quad(a, p)) => vec![*a, *p],
            Some(Seg::Cubic(a, b, p)) => vec![*a, *b, *p],
            _ => Vec::new(),
        };
        if closed || first.is_empty() {
            out.push(Seg::Move(last));
        } else {
            out.extend([Seg::Move(beyond(last, &first)), Seg::Line(last)]);
        }
        let mut before = Vec::new();
        for s in part {
            (before, last) = match *s {
                Seg::Line(p) => (vec![last], p),
                Seg::Quad(a, p) => (vec![a, last], p),
                Seg::Cubic(a, b, p) => (vec![b, a, last], p),
                Seg::Move(p) => (Vec::new(), p),
                Seg::Close => (Vec::new(), start),
            };
            out.push(*s);
        }
        i += part.len();
        if closed {
            out.push(Seg::Close);
            last = start;
            i += 1;
        } else if !before.is_empty() {
            out.push(Seg::Line(beyond(last, &before)));
        }
    }
    out
}

/// The outlines of an icon, if they are all it needs.
fn plain(
    ops: &[Op],
    opacity: f64,
    size: [f64; 2],
    left: &mut usize,
    out: &mut Vec<IconShape>,
) -> Option<()> {
    for op in ops {
        let d = match op {
            Op::Image(..) => return None,
            Op::Group(g) => {
                if !g.clips.is_empty()
                    || g.mask.is_some()
                    || g.filter.is_some()
                    || g.mode != Mode::Over
                {
                    return None;
                }
                plain(&g.ops, opacity * g.opacity, size, left, out)?;
                continue;
            }
            Op::Shape(d) => d,
        };
        if out.len() + 2 > MAX_SHAPES || d.segs.len() > path::MAX_STEPS {
            return None;
        }
        let color = |f: &Fill| match f {
            Fill::Ink => Some(None),
            Fill::Own(c) => Some(Some(*c)),
            Fill::None | Fill::Gradient(_) => None,
        };
        let mut segs = None;
        if let Some(l) = &d.line {
            let round = [l.end == End::Round, l.corner == Corner::Round];
            // The ends of dashes can be seen: they must be just so.
            if !l.dash.is_empty()
                && (l.dash_offset != 0.0 || l.end == End::Square || round[0] != round[1])
            {
                return None;
            }
            if l.end == End::Square {
                if !d.fill.is_none() {
                    return None;
                }
                segs = Some(longer(&d.segs, l.thickness / 2.0));
            }
        }
        let segs = path::map(segs.as_ref().unwrap_or(&d.segs), |p| d.matrix.at(p));
        // Larger than an icon may be as an outline.
        let over = 0.25 * size[0].max(size[1]);
        if path::flatten(&segs)
            .iter()
            .any(|p| p.x < -over || p.y < -over || p.x > size[0] + over || p.y > size[1] + over)
        {
            return None;
        }
        let segs = if d.even_odd && !d.fill.is_none() {
            path::for_non_zero(&segs, left)?
        } else {
            segs
        };
        let path = path::write(&segs);
        let part = |share: f64| Some(share * opacity).filter(|v| *v < 1.0);
        let fill = if d.fill.is_none() {
            None
        } else {
            Some(color(&d.fill)?)
        };
        let inside = fill.map(|fill| IconShape {
            path: path.clone(),
            fill,
            opacity: part(d.fill_opacity),
            ..IconShape::default()
        });
        let line = match &d.line {
            None => None,
            Some(l) => {
                let k = d.matrix.scale();
                let round = l.end == End::Round || l.corner == Corner::Round;
                Some(IconShape {
                    path,
                    stroke: Some(StrokeParts {
                        paint: color(&l.paint)?,
                        thickness: Some(l.thickness * k),
                        dash: (!l.dash.is_empty()).then(|| l.dash.iter().map(|d| d * k).collect()),
                    }),
                    opacity: part(l.opacity),
                    round: (!round).then_some(false),
                    ..IconShape::default()
                })
            }
        };
        match (inside, line) {
            // One shape can say both if nothing is left to the text.
            (Some(i), Some(l)) if i.fill.is_some() && i.opacity == l.opacity => {
                out.push(IconShape { fill: i.fill, ..l });
            }
            (i, l) => out.extend(i.into_iter().chain(l)),
        }
    }
    Some(())
}

/// The box around outlines: left, top, width and height.
fn around(points: impl IntoIterator<Item = Point>) -> Option<[f64; 4]> {
    let mut b: Option<[f64; 4]> = None;
    for p in points {
        b = Some(match b {
            None => [p.x, p.y, p.x, p.y],
            Some([x0, y0, x1, y1]) => [x0.min(p.x), y0.min(p.y), x1.max(p.x), y1.max(p.y)],
        });
    }
    b.map(|[x0, y0, x1, y1]| [x0, y0, x1 - x0, y1 - y0])
}

struct Reader<'t> {
    tree: &'t Tree,
    sheet: &'t css::Sheet,
    /// What 100 % are.
    size: (f64, f64),
    drawn: usize,
    steps: usize,
    /// What is being followed, so that nothing holds itself.
    open: HashSet<usize>,
    /// Whether outlines are gathered that only say what is seen.
    clipping: bool,
    /// The clock of the whole drawing.
    until: &'t Deadline,
    /// The bytes of text set so far.
    text: usize,
    /// The pictures read so far, by their element: one that is used many
    /// times is read once.
    pictures: HashMap<usize, Picture>,
    /// The pixels of all of them together.
    pixels: u64,
}

impl<'t> Reader<'t> {
    fn node(&self, i: usize) -> &'t Node {
        &self.tree.nodes[i]
    }

    /// Fails if the drawing took more time or work than it may. Asked for
    /// each element, as often as it is used.
    fn in_time(&self) -> Result<(), Wrong> {
        if self.until.passed() {
            return Err("it takes too long to read".into());
        }
        if self.sheet.over() {
            return Err("it has too many rules of style for its elements".into());
        }
        Ok(())
    }

    /// The properties of an element, the one that counts last.
    fn properties(&self, i: usize) -> Vec<(&'t str, &'t str)> {
        let n = self.node(i);
        let mut out: Vec<(&str, &str)> = n
            .attributes
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        out.extend(self.sheet.of(self.tree, i));
        out.extend(css::properties(n.get("style").unwrap_or_default()));
        out
    }

    /// A length of an element; style sheets can give some of them too.
    fn length(&self, i: usize, key: &str, look: &Look) -> Option<f64> {
        let (w, h) = self.size;
        let whole = match key {
            "x" | "cx" | "x1" | "x2" | "width" | "dx" | "rx" | "fx" => w,
            "y" | "cy" | "y1" | "y2" | "height" | "dy" | "ry" | "fy" => h,
            _ => (w * h).sqrt(),
        };
        let props = self.properties(i);
        let found = props.iter().rev().find(|(k, _)| *k == key)?;
        length(found.1, whole, look.size)
    }

    fn look(&self, i: usize, outer: &Look) -> Result<(Own, Look), Wrong> {
        let mut own = Own::default();
        let mut look = outer.clone();
        for (key, value) in self.properties(i) {
            let value = value.trim();
            if value != "inherit" {
                self.read(&mut own, &mut look, key, value)?;
            }
        }
        if let Some(t) = &own.transform
            && t != "none"
        {
            let m = read_matrix(t).ok_or("a transform in it cannot be read")?;
            look.matrix = look.matrix.then(m);
        }
        Ok((own, look))
    }

    fn read(&self, own: &mut Own, look: &mut Look, key: &str, value: &str) -> Result<(), Wrong> {
        let named = |v: &str| address(v).map(|(id, _)| id.to_string());
        match key {
            "fill" => look.fill = paint_of(value)?,
            "stroke" => look.line = paint_of(value)?,
            "color" => {
                if let Paint::Own(c) = paint_of(value)? {
                    look.current = Some(c);
                }
            }
            "stroke-linecap" => {
                look.end = match value {
                    "round" => End::Round,
                    "square" => End::Square,
                    _ => End::Butt,
                }
            }
            "stroke-linejoin" => {
                look.corner = match value {
                    "round" => Corner::Round,
                    "bevel" => Corner::Cut,
                    _ => Corner::Sharp,
                }
            }
            "stroke-miterlimit" => {
                look.miter = value.parse().ok().filter(|v| *v >= 1.0).unwrap_or(4.0);
            }
            "stroke-width" => {
                look.thickness = length(value, (self.size.0 * self.size.1).sqrt(), look.size)
                    .unwrap_or(1.0)
                    .max(0.0);
            }
            "stroke-dasharray" => {
                let plain = value.replace("px", "");
                look.dash = numbers(&plain).unwrap_or_default();
                look.dash.truncate(16);
                if look.dash.iter().any(|d| *d < 0.0) {
                    look.dash.clear();
                }
            }
            "stroke-dashoffset" => {
                look.dash_offset = length(value, self.size.0, look.size).unwrap_or(0.0);
            }
            "fill-rule" => look.even_odd = value == "evenodd",
            "clip-rule" => look.clip_even_odd = value == "evenodd",
            "fill-opacity" => look.fill_opacity = share(value),
            "stroke-opacity" => look.line_opacity = share(value),
            "font-size" => {
                look.size = length(value, look.size, look.size).unwrap_or(look.size);
            }
            "font-weight" => {
                look.bold = matches!(value, "bold" | "bolder")
                    || value.parse::<f64>().is_ok_and(|v| v >= 600.0);
            }
            "font-style" => look.italic = matches!(value, "italic" | "oblique"),
            "text-anchor" => {
                look.side = match value {
                    "middle" => Side::Middle,
                    "end" => Side::End,
                    _ => Side::Start,
                }
            }
            "dominant-baseline" | "alignment-baseline" => {
                look.raise = match value {
                    "middle" | "central" => 0.35,
                    "hanging" | "text-before-edge" | "text-top" => 0.73,
                    "text-after-edge" | "text-bottom" => -0.2,
                    _ => 0.0,
                }
            }
            "visibility" => look.hidden = matches!(value, "hidden" | "collapse"),
            "display" => own.gone = value == "none",
            "opacity" => own.opacity = Some(share(value)),
            "mix-blend-mode" => {
                own.mode = Some(
                    filter::blend(value)
                        .ok_or_else(|| "a mix-blend-mode in it is unknown".to_string())?,
                );
            }
            "transform" => own.transform = Some(value.to_string()),
            "clip-path" => {
                if value != "none" && address(value).is_none() {
                    return Err("it uses a clip-path without an outline, which is not drawn".into());
                }
                own.clip = named(value);
            }
            "mask" => own.mask = named(value),
            "filter" => {
                if value != "none" && address(value).is_none() {
                    return Err("it uses a filter by its name, which is not drawn".into());
                }
                own.filter = named(value);
            }
            "marker-start" | "marker-mid" | "marker-end" | "marker" if value != "none" => {
                return Err("it uses a marker, which is not drawn".into());
            }
            _ => {}
        }
        Ok(())
    }

    /// Begins something a link leads to, unless it holds itself.
    fn enter(&mut self, i: usize) -> Result<(), Wrong> {
        if self.open.insert(i) {
            Ok(())
        } else {
            Err("a part of it holds itself".into())
        }
    }

    fn children(
        &mut self,
        i: usize,
        look: &Look,
        depth: usize,
        out: &mut Vec<Op>,
    ) -> Result<(), Wrong> {
        for c in self.tree.inside(i) {
            self.element(c, look, depth + 1, out)?;
        }
        Ok(())
    }

    fn element(
        &mut self,
        i: usize,
        outer: &Look,
        depth: usize,
        out: &mut Vec<Op>,
    ) -> Result<(), Wrong> {
        let n = self.node(i);
        match n.name.as_str() {
            // Told by others, or not to be seen.
            "defs" | "title" | "desc" | "metadata" | "style" | "symbol" | "clipPath" | "mask"
            | "linearGradient" | "radialGradient" | "filter" | "marker" | "pattern" | "view"
            | "cursor" => return Ok(()),
            _ => {}
        }
        self.drawn += 1;
        if self.drawn > MAX_DRAWN || depth > MAX_DEPTH {
            return Err("it has too many parts".into());
        }
        self.in_time()?;
        let (own, look) = self.look(i, outer)?;
        if own.gone {
            return Ok(());
        }
        let len = |key: &str| self.length(i, key, &look).unwrap_or(0.0);
        let outline = match n.name.as_str() {
            "path" => n.get("d").unwrap_or_default().to_string(),
            "circle" => ellipse(len("cx"), len("cy"), len("r"), len("r")),
            "ellipse" => ellipse(len("cx"), len("cy"), len("rx"), len("ry")),
            "rect" => {
                let given = |key: &str| self.length(i, key, &look);
                let (rx, ry) = match (given("rx"), given("ry")) {
                    (Some(r), None) | (None, Some(r)) => (r, r),
                    (rx, ry) => (rx.unwrap_or(0.0), ry.unwrap_or(0.0)),
                };
                rect(len("x"), len("y"), len("width"), len("height"), rx, ry)
            }
            "line" => format!("M{} {}L{} {}", len("x1"), len("y1"), len("x2"), len("y2")),
            "polyline" | "polygon" => {
                let points = n.get("points").unwrap_or_default();
                let end = if n.name == "polygon" { "Z" } else { "" };
                if points.trim().is_empty() {
                    String::new()
                } else {
                    format!("M{points}{end}")
                }
            }
            _ => {
                let mut inner = Vec::new();
                self.holder(i, &look, depth, &mut inner)?;
                return self.wrapped(own, &look, inner, out);
            }
        };
        if look.hidden || outline.trim().is_empty() {
            return Ok(());
        }
        let segs = path::parse(&outline)?;
        let mut inner = Vec::new();
        self.shape(segs, &look, &mut inner)?;
        self.wrapped(own, &look, inner, out)
    }

    /// What holds other things, and what is no outline.
    fn holder(
        &mut self,
        i: usize,
        look: &Look,
        depth: usize,
        out: &mut Vec<Op>,
    ) -> Result<(), Wrong> {
        let n = self.node(i);
        let given = |key: &str| self.length(i, key, look);
        let (x, y) = (given("x").unwrap_or(0.0), given("y").unwrap_or(0.0));
        let (w, h) = (given("width"), given("height"));
        match n.name.as_str() {
            "g" | "a" => self.children(i, look, depth, out),
            "switch" => match self.tree.inside(i).next() {
                Some(first) => self.element(first, look, depth + 1, out),
                None => Ok(()),
            },
            "svg" => {
                let (w, h) = (w.unwrap_or(self.size.0), h.unwrap_or(self.size.1));
                self.window(i, look, [x, y, w, h], depth, out)
            }
            "use" => {
                let Some(id) = n.link().and_then(|l| l.trim().strip_prefix('#')) else {
                    return Err("it uses a drawing of another file, which is not loaded".into());
                };
                let Some(target) = self.tree.by_id(id) else {
                    return Ok(());
                };
                self.enter(target)?;
                let mut look = look.clone();
                look.matrix = look.matrix.then(Matrix::moved(x, y));
                let t = self.node(target);
                if matches!(t.name.as_str(), "symbol" | "svg") {
                    let (own, inner_look) = self.look(target, &look)?;
                    let size = |given: Option<f64>, key: &str, whole: f64| {
                        given
                            .or_else(|| self.length(target, key, &inner_look))
                            .unwrap_or(whole)
                    };
                    let (w, h) = (
                        size(w, "width", self.size.0),
                        size(h, "height", self.size.1),
                    );
                    let mut inner = Vec::new();
                    if !own.gone {
                        self.window(target, &inner_look, [0.0, 0.0, w, h], depth + 1, &mut inner)?;
                        self.wrapped(own, &inner_look, inner, out)?;
                    }
                } else {
                    self.element(target, &look, depth + 1, out)?;
                }
                self.open.remove(&target);
                Ok(())
            }
            "text" => self.text(i, look, out),
            "image" => {
                let Some(link) = n.link() else {
                    return Ok(());
                };
                if !link.trim_start().starts_with("data:") {
                    return Err("it shows a picture of another file, which is not loaded".into());
                }
                let p = match self.pictures.get(&i) {
                    Some(read) => read.clone(),
                    None => {
                        let p = Picture::from_uri(link)
                            .map_err(|_| "a picture in it is no whole PNG or JPEG".to_string())?;
                        self.pixels += u64::from(p.width()) * u64::from(p.height());
                        if self.pixels > paint::MAX_PIXELS {
                            return Err("the pictures in it are too large".into());
                        }
                        self.pictures.insert(i, p.clone());
                        p
                    }
                };
                let (pw, ph) = (f64::from(p.width()), f64::from(p.height()));
                let (w, h) = match (w, h) {
                    (Some(w), Some(h)) => (w, h),
                    (Some(w), None) => (w, w * ph / pw),
                    (None, Some(h)) => (h * pw / ph, h),
                    (None, None) => (pw, ph),
                };
                let how = n.get("preserveAspectRatio");
                if look.hidden || self.clipping || w <= 0.0 || h <= 0.0 {
                    return Ok(());
                }
                let Some(m) = fitted([0.0, 0.0, pw, ph], [x, y, w, h], how) else {
                    return Ok(());
                };
                let image = Op::Image(p, look.matrix.then(m));
                if how.is_some_and(|h| h.trim().ends_with("slice")) {
                    let clip = path::parse(&rect(x, y, w, h, 0.0, 0.0))?;
                    let clip = path::map(&clip, |p| look.matrix.at(p));
                    out.push(group(vec![image], vec![vec![(clip, false)]]));
                } else {
                    out.push(image);
                }
                Ok(())
            }
            other => {
                let shown: String = other.chars().take(40).collect();
                Err(format!("it uses <{shown}>, which is not drawn"))
            }
        }
    }

    /// Something with an area of its own inside: an SVG in an SVG.
    fn window(
        &mut self,
        i: usize,
        look: &Look,
        into: [f64; 4],
        depth: usize,
        out: &mut Vec<Op>,
    ) -> Result<(), Wrong> {
        let n = self.node(i);
        let [x, y, w, h] = into;
        if w <= 0.0 || h <= 0.0 {
            return Ok(());
        }
        let outer = self.size;
        let mut inner = look.clone();
        match n.get("viewBox").and_then(numbers).as_deref() {
            Some([vx, vy, vw, vh]) => {
                let how = n.get("preserveAspectRatio");
                let Some(m) = fitted([*vx, *vy, *vw, *vh], into, how) else {
                    return Ok(());
                };
                inner.matrix = look.matrix.then(m);
                self.size = (*vw, *vh);
            }
            _ => {
                inner.matrix = look.matrix.then(Matrix::moved(x, y));
                self.size = (w, h);
            }
        }
        let mut ops = Vec::new();
        self.children(i, &inner, depth, &mut ops)?;
        self.size = outer;
        let open = (self.properties(i).iter())
            .any(|(k, v)| *k == "overflow" && matches!(*v, "visible" | "auto"));
        if open {
            out.append(&mut ops);
            return Ok(());
        }
        let clip = path::parse(&rect(x, y, w, h, 0.0, 0.0))?;
        let clip = path::map(&clip, |p| look.matrix.at(p));
        let clips = vec![vec![(clip, false)]];
        if covers(&clips[0], &ops) {
            out.append(&mut ops);
        } else {
            out.push(group(ops, clips));
        }
        Ok(())
    }

    /// Adds one outline with its fill and its line.
    fn shape(&mut self, segs: Vec<Seg>, look: &Look, out: &mut Vec<Op>) -> Result<(), Wrong> {
        self.steps += segs.len();
        if self.steps > MAX_STEPS {
            return Err("it has too many outlines".into());
        }
        if self.clipping {
            out.push(Op::Shape(Box::new(Drawing {
                segs,
                matrix: look.matrix,
                even_odd: look.clip_even_odd,
                fill: Fill::Ink,
                fill_opacity: 1.0,
                line: None,
            })));
            return Ok(());
        }
        let bounds = around(path::flatten(&segs));
        let fill = self.worked_out(&look.fill, look, bounds)?;
        let paint = self.worked_out(&look.line, look, bounds)?;
        let line = (!paint.is_none() && look.thickness > 0.0).then(|| Line {
            paint,
            thickness: look.thickness,
            dash: look.dash.clone(),
            dash_offset: look.dash_offset,
            end: look.end,
            corner: look.corner,
            miter: look.miter,
            opacity: look.line_opacity,
        });
        if !fill.is_none() || line.is_some() {
            out.push(Op::Shape(Box::new(Drawing {
                segs,
                matrix: look.matrix,
                even_odd: look.even_odd,
                fill,
                fill_opacity: look.fill_opacity,
                line,
            })));
        }
        Ok(())
    }

    fn worked_out(
        &self,
        paint: &Paint,
        look: &Look,
        bounds: Option<[f64; 4]>,
    ) -> Result<Fill, Wrong> {
        let own = |c: Option<Color>| c.map_or(Fill::None, Fill::Own);
        Ok(match paint {
            Paint::None => Fill::None,
            Paint::Ink => look.current.map_or(Fill::Ink, Fill::Own),
            Paint::Own(c) => Fill::Own(*c),
            Paint::Server(id, other) => match self.tree.by_id(id) {
                None => own(*other),
                Some(i) => self.gradient(i, look, bounds)?,
            },
        })
    }

    /// Reads a gradient. What it does not say itself it may take from others.
    fn gradient(&self, first: usize, look: &Look, bounds: Option<[f64; 4]>) -> Result<Fill, Wrong> {
        let kind = self.node(first).name.as_str();
        if !matches!(kind, "linearGradient" | "radialGradient") {
            let shown: String = kind.chars().take(40).collect();
            return Err(format!("it is filled with <{shown}>, which is not drawn"));
        }
        let mut chain = vec![first];
        while let Some(next) = self
            .node(chain[chain.len() - 1])
            .link()
            .and_then(|l| self.tree.by_id(l.trim().strip_prefix('#')?))
        {
            if chain.contains(&next) || chain.len() >= MAX_LINKS {
                break;
            }
            chain.push(next);
        }
        let say = |key: &str| chain.iter().find_map(|i| self.node(*i).get(key));
        let of_box = say("gradientUnits") != Some("userSpaceOnUse");
        let (w, h) = if of_box { (1.0, 1.0) } else { self.size };
        let len = |key: &str, other: f64, whole: f64| {
            let given = say(key).and_then(|v| length(v, whole, look.size));
            given.unwrap_or(other * whole)
        };
        let course = if kind == "linearGradient" {
            Course::Linear {
                from: Point::new(len("x1", 0.0, w), len("y1", 0.0, h)),
                to: Point::new(len("x2", 1.0, w), len("y2", 0.0, h)),
            }
        } else {
            let r = ((w * w + h * h) / 2.0).sqrt();
            let to = Point::new(len("cx", 0.5, w), len("cy", 0.5, h));
            let near = |key: &str, own: f64, whole: f64| {
                say(key)
                    .and_then(|v| length(v, whole, look.size))
                    .unwrap_or(own)
            };
            Course::Radial {
                from: Point::new(near("fx", to.x, w), near("fy", to.y, h)),
                r0: len("fr", 0.0, r),
                to,
                r1: len("r", 0.5, r).max(0.0),
            }
        };
        let mut stops = Vec::new();
        let holder = chain
            .iter()
            .find(|i| (self.tree.inside(**i)).any(|c| self.node(c).name == "stop"));
        for i in holder.into_iter().flat_map(|i| self.tree.inside(*i)) {
            if self.node(i).name != "stop" || stops.len() >= 256 {
                continue;
            }
            let (mut color, mut opacity, mut at) = (Paint::Own(Color::BLACK), 1.0, 0.0);
            for (key, value) in self.properties(i) {
                match key {
                    "stop-color" => color = paint_of(value.trim())?,
                    "stop-opacity" => opacity = share(value),
                    "offset" => at = share(value),
                    _ => {}
                }
            }
            let color = match color {
                Paint::Own(c) => c,
                Paint::Ink => look.current.unwrap_or(paint::INK),
                _ => Color::rgba(0, 0, 0, 0),
            };
            stops.push((at as f32, color, opacity as f32));
        }
        match stops.as_slice() {
            [] => return Ok(Fill::None),
            [(_, c, o)] => return Ok(Fill::Own(c.with_alpha(c.alpha() * f64::from(*o)))),
            _ => {}
        }
        let mut place = Matrix::NONE;
        if of_box {
            let Some([x, y, w, h]) = bounds.filter(|b| b[2] > 0.0 && b[3] > 0.0) else {
                return Ok(Fill::None);
            };
            place = Matrix([w, 0.0, 0.0, h, x, y]);
        }
        if let Some(t) = say("gradientTransform") {
            let m = read_matrix(t).ok_or("a transform in it cannot be read")?;
            place = place.then(m);
        }
        Ok(Fill::Gradient(Rc::new(Gradient {
            course,
            extend: match say("spreadMethod") {
                Some("reflect") => Extend::Reflect,
                Some("repeat") => Extend::Repeat,
                _ => Extend::Pad,
            },
            stops,
            place,
        })))
    }

    /// Puts what an element says about itself as a whole around what it
    /// draws.
    fn wrapped(
        &mut self,
        own: Own,
        look: &Look,
        mut ops: Vec<Op>,
        out: &mut Vec<Op>,
    ) -> Result<(), Wrong> {
        if ops.is_empty() {
            return Ok(());
        }
        let opacity = own.opacity.unwrap_or(1.0);
        let mode = own.mode.unwrap_or(Mode::Over);
        // The box around it in its own coordinates.
        let bounds = || {
            let back = look.matrix.back()?;
            let mut points = Vec::new();
            extent(&ops, &mut points);
            around(points.into_iter().map(|p| back.at(p)))
        };
        let needs = own.clip.is_some() || own.mask.is_some() || own.filter.is_some();
        let bounds = if needs { bounds() } else { None };
        let mut clips = Vec::new();
        if let Some(i) = own.clip.and_then(|id| self.tree.by_id(&id)) {
            self.clip(i, look, bounds, &mut clips)?;
            clips.retain(|c| !covers(c, &ops));
        }
        let mask = match own.mask.and_then(|id| self.tree.by_id(&id)) {
            Some(i) if !self.clipping => self.mask(i, look, bounds)?,
            _ => None,
        };
        let filter = match own.filter.and_then(|id| self.tree.by_id(&id)) {
            Some(i) if !self.clipping => {
                if self.node(i).name != "filter" {
                    return Err("a filter in it is none".into());
                }
                let [_, _, w, h] = bounds.unwrap_or_default();
                let filter = Filter::read(self.tree, i, (w, h))?;
                Some((filter, look.matrix.scale()))
            }
            _ => None,
        };
        let whole = clips.is_empty() && mask.is_none() && filter.is_none();
        if whole && opacity >= 1.0 && mode == Mode::Over {
            out.append(&mut ops);
        } else {
            out.push(Op::Group(Box::new(Group {
                ops,
                opacity,
                mode,
                clips,
                mask,
                filter,
            })));
        }
        Ok(())
    }

    /// Reads a `<clipPath>`. One that has a clip itself gives several.
    fn clip(
        &mut self,
        i: usize,
        user: &Look,
        bounds: Option<[f64; 4]>,
        out: &mut Vec<Clip>,
    ) -> Result<(), Wrong> {
        let n = self.node(i);
        if n.name != "clipPath" {
            return Ok(());
        }
        self.enter(i)?;
        let mut outer = Look {
            clip_even_odd: false,
            hidden: false,
            ..user.clone()
        };
        if n.get("clipPathUnits") == Some("objectBoundingBox") {
            let [x, y, w, h] = bounds.unwrap_or_default();
            outer.matrix = outer.matrix.then(Matrix([w, 0.0, 0.0, h, x, y]));
        }
        let (own, look) = self.look(i, &outer)?;
        let before = std::mem::replace(&mut self.clipping, true);
        let mut ops = Vec::new();
        let done = self.children(i, &look, 0, &mut ops);
        self.clipping = before;
        done?;
        let mut clip = Vec::new();
        gather(ops, &mut clip)?;
        out.push(clip);
        if let Some(next) = own.clip.and_then(|id| self.tree.by_id(&id)) {
            self.clip(next, user, bounds, out)?;
        }
        self.open.remove(&i);
        Ok(())
    }

    fn mask(
        &mut self,
        i: usize,
        user: &Look,
        bounds: Option<[f64; 4]>,
    ) -> Result<Option<Mask>, Wrong> {
        let n = self.node(i);
        if n.name != "mask" {
            return Ok(None);
        }
        self.enter(i)?;
        let of_box = |key: &str, usual: bool| match n.get(key) {
            Some("userSpaceOnUse") => false,
            Some("objectBoundingBox") => true,
            _ => usual,
        };
        let [bx, by, bw, bh] = bounds.unwrap_or_default();
        let place = Matrix([bw, 0.0, 0.0, bh, bx, by]);
        let region = {
            let boxed = of_box("maskUnits", true);
            let (w, h) = if boxed { (1.0, 1.0) } else { self.size };
            let len = |key: &str, other: f64, whole: f64| {
                let given = n.get(key).and_then(|v| length(v, whole, user.size));
                given.unwrap_or(other * whole)
            };
            let r = rect(
                len("x", -0.1, w),
                len("y", -0.1, h),
                len("width", 1.2, w),
                len("height", 1.2, h),
                0.0,
                0.0,
            );
            let m = if boxed {
                user.matrix.then(place)
            } else {
                user.matrix
            };
            path::map(&path::parse(&r)?, |p| m.at(p))
        };
        // Nothing of what is masked goes into the mask but its place.
        let mut outer = Look {
            fill: Paint::Own(Color::BLACK),
            line: Paint::None,
            hidden: false,
            fill_opacity: 1.0,
            line_opacity: 1.0,
            ..user.clone()
        };
        if of_box("maskContentUnits", false) {
            outer.matrix = outer.matrix.then(place);
        }
        let (_, look) = self.look(i, &outer)?;
        let mut ops = Vec::new();
        self.children(i, &look, 0, &mut ops)?;
        self.open.remove(&i);
        let alpha = (self.properties(i).iter())
            .any(|(k, v)| matches!(*k, "mask-type" | "mask-mode") && *v == "alpha");
        Ok(Some(Mask { ops, region, alpha }))
    }

    /// Sets the lines of a `<text>` and takes the outlines of their letters.
    fn text(&mut self, i: usize, look: &Look, out: &mut Vec<Op>) -> Result<(), Wrong> {
        let mut words = Vec::new();
        self.words(i, look, Place::default(), 0, &mut words)?;
        // A space at the start of a line, and behind another one, is left out.
        let mut before = ' ';
        for w in &mut words {
            if w.place.x.is_some() || w.place.y.is_some() {
                before = ' ';
            }
            let mut text = String::new();
            for c in w.text.chars() {
                let c = if c.is_whitespace() { ' ' } else { c };
                if !(c == ' ' && before == ' ') {
                    text.push(c);
                }
                before = c;
            }
            w.text = text;
        }
        let fonts = Fonts::get();
        let (mut x, mut y) = (0.0, 0.0);
        let mut at = 0;
        while at < words.len() {
            // Up to the next word with a place of its own.
            let end = (words[at + 1..].iter())
                .position(|w| w.place.x.is_some() || w.place.y.is_some())
                .map_or(words.len(), |n| at + 1 + n);
            let line = &mut words[at..end];
            if let Some(last) = line.last_mut() {
                last.text.truncate(last.text.trim_end().len());
            }
            x = line[0].place.x.unwrap_or(x);
            y = line[0].place.y.unwrap_or(y);
            let wide: f64 = (line.iter())
                .map(|w| w.place.dx + fonts.width(&w.text, w.look.size, w.look.bold))
                .sum();
            x -= match line[0].look.side {
                Side::Start => 0.0,
                Side::Middle => wide / 2.0,
                Side::End => wide,
            };
            for w in line {
                x += w.place.dx;
                y += w.place.dy;
                let size = w.look.size;
                let (glyphs, width) = fonts.place(&w.text, size, w.look.bold);
                let mut pen = Pen {
                    segs: Vec::new(),
                    place: Matrix::NONE,
                };
                for g in glyphs {
                    let Some(id) = g.glyph else {
                        if !w.look.hidden {
                            return Err("it has a letter no font in use has".into());
                        }
                        continue;
                    };
                    let k = size / fonts.units_of(g.font);
                    let slant = if w.look.italic { SLANT * k } else { 0.0 };
                    let down = y + w.look.raise * size - g.y;
                    pen.place = Matrix([k, 0.0, slant, -k, x + g.x, down]);
                    fonts.outline_of(g.font, id, &mut pen);
                    if pen.segs.len() > path::MAX_STEPS / 2 {
                        let segs = std::mem::take(&mut pen.segs);
                        self.letters(segs, &w.look, out)?;
                    }
                }
                self.letters(pen.segs, &w.look, out)?;
                x += width;
            }
            at = end;
        }
        Ok(())
    }

    fn letters(&mut self, segs: Vec<Seg>, look: &Look, out: &mut Vec<Op>) -> Result<(), Wrong> {
        if segs.is_empty() || look.hidden {
            return Ok(());
        }
        let look = Look {
            even_odd: false,
            clip_even_odd: false,
            ..look.clone()
        };
        self.shape(segs, &look, out)
    }

    /// Collects the words of a `<text>` with how they look.
    fn words(
        &mut self,
        i: usize,
        look: &Look,
        mut place: Place,
        depth: usize,
        out: &mut Vec<Word>,
    ) -> Result<(), Wrong> {
        self.drawn += 1;
        if self.drawn > MAX_DRAWN || depth > MAX_DEPTH {
            return Err("it has too many parts".into());
        }
        self.in_time()?;
        let first = |key: &str| {
            let list = self.node(i).get(key)?;
            let one = list.split([' ', ',']).find(|p| !p.is_empty())?;
            let whole = if key.ends_with('x') {
                self.size.0
            } else {
                self.size.1
            };
            length(one, whole, look.size)
        };
        place.x = first("x").or(place.x);
        place.y = first("y").or(place.y);
        place.dx += first("dx").unwrap_or(0.0);
        place.dy += first("dy").unwrap_or(0.0);
        for c in &self.node(i).children {
            match c {
                Child::Text(t) => {
                    // Counted before it is copied and set, and also where it
                    // is not seen: it takes its room all the same.
                    self.text += t.len();
                    if self.text > MAX_TEXT {
                        return Err("it has too much text".into());
                    }
                    out.push(Word {
                        text: t.clone(),
                        look: look.clone(),
                        place: std::mem::take(&mut place),
                    });
                }
                Child::Node(c) => {
                    let n = self.node(*c);
                    match n.name.as_str() {
                        "tspan" | "a" => {
                            let (own, look) = self.look(*c, look)?;
                            if !own.gone {
                                let place = std::mem::take(&mut place);
                                self.words(*c, &look, place, depth + 1, out)?;
                            }
                        }
                        "title" | "desc" | "metadata" => {}
                        other => {
                            let shown: String = other.chars().take(40).collect();
                            return Err(format!("it uses <{shown}>, which is not drawn"));
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

/// Where words begin, if they say so, and how far they are moved.
#[derive(Default, Clone, Copy)]
struct Place {
    x: Option<f64>,
    y: Option<f64>,
    dx: f64,
    dy: f64,
}

struct Word {
    text: String,
    look: Look,
    place: Place,
}

/// Collects the outline of a letter.
struct Pen {
    segs: Vec<Seg>,
    place: Matrix,
}

impl Pen {
    fn at(&self, x: f32, y: f32) -> Point {
        self.place.at(Point::new(f64::from(x), f64::from(y)))
    }
}

impl PathSink for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.segs.push(Seg::Move(self.at(x, y)));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.segs.push(Seg::Line(self.at(x, y)));
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.segs.push(Seg::Quad(self.at(a, b), self.at(x, y)));
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        let seg = Seg::Cubic(self.at(a, b), self.at(c, d), self.at(x, y));
        self.segs.push(seg);
    }
    fn close(&mut self) {
        self.segs.push(Seg::Close);
    }
}

fn group(ops: Vec<Op>, clips: Vec<Clip>) -> Op {
    Op::Group(Box::new(Group {
        ops,
        opacity: 1.0,
        mode: Mode::Over,
        clips,
        mask: None,
        filter: None,
    }))
}

fn paint_of(value: &str) -> Result<Paint, Wrong> {
    Ok(match value {
        "none" | "transparent" => Paint::None,
        "currentColor" | "currentcolor" => Paint::Ink,
        v if v.starts_with("url(") => {
            let (id, rest) = address(v).ok_or("it is filled from another file")?;
            let other = match rest {
                "" | "none" => None,
                c => Color::parse(c),
            };
            Paint::Server(id.to_string(), other)
        }
        v => Paint::Own(Color::parse(v).ok_or_else(|| {
            let shown: String = v.chars().take(40).collect();
            format!("\"{shown}\" is no plain colour")
        })?),
    })
}

/// The corners of everything that is drawn, without the width of lines.
fn extent(ops: &[Op], out: &mut Vec<Point>) {
    for op in ops {
        match op {
            Op::Shape(d) => {
                out.extend(path::flatten(&d.segs).into_iter().map(|p| d.matrix.at(p)));
            }
            Op::Image(p, m) => {
                let (w, h) = (f64::from(p.width()), f64::from(p.height()));
                let corners = [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)];
                out.extend(corners.map(|(x, y)| m.at(Point::new(x, y))));
            }
            Op::Group(g) => extent(&g.ops, out),
        }
    }
}

/// How far the widest line reaches beyond its outline.
fn reach(ops: &[Op]) -> f64 {
    let each = ops.iter().map(|op| match op {
        // The tips of corners do not count; they are a hair at most.
        Op::Shape(d) => {
            let line = d.line.as_ref();
            line.map_or(0.0, |l| l.thickness * d.matrix.scale() / 2.0)
        }
        Op::Image(..) => 0.0,
        // What a filter does is seen further out.
        Op::Group(g) if g.filter.is_some() => f64::MAX,
        Op::Group(g) => reach(&g.ops),
    });
    each.fold(0.0, f64::max)
}

/// Whether a clip is a box around all that is drawn, as many programs write
/// it. It changes nothing then.
fn covers(clip: &Clip, ops: &[Op]) -> bool {
    let [(segs, _)] = clip.as_slice() else {
        return false;
    };
    let corners = path::flatten(segs);
    if segs
        .iter()
        .any(|s| matches!(s, Seg::Quad(..) | Seg::Cubic(..)))
    {
        return false;
    }
    let [a, b, c, d] = corners.as_slice() else {
        return false;
    };
    let same = |x: f64, y: f64| (x - y).abs() < 1e-6;
    let level = |p: &Point, q: &Point| same(p.y, q.y) && !same(p.x, q.x);
    let upright = |p: &Point, q: &Point| same(p.x, q.x) && !same(p.y, q.y);
    let boxed = (level(a, b) && upright(b, c) && level(c, d) && upright(d, a))
        || (upright(a, b) && level(b, c) && upright(c, d) && level(d, a));
    if !boxed {
        return false;
    }
    let mut points = Vec::new();
    extent(ops, &mut points);
    let (Some([x, y, w, h]), Some([cx, cy, cw, ch])) = (around(points), around(corners)) else {
        return true;
    };
    // A hair over the edge is not seen.
    let more = reach(ops) - 1e-3 * cw.max(ch);
    x - more >= cx && y - more >= cy && x + w + more <= cx + cw && y + h + more <= cy + ch
}

/// The outlines in a clip, in the area of the icon.
fn gather(ops: Vec<Op>, out: &mut Clip) -> Result<(), Wrong> {
    for op in ops {
        match op {
            Op::Shape(d) => out.push((path::map(&d.segs, |p| d.matrix.at(p)), d.even_odd)),
            Op::Image(..) => {}
            Op::Group(g) if g.clips.is_empty() => gather(g.ops, out)?,
            Op::Group(_) => return Err("a clip in it is clipped itself, which is not drawn".into()),
        }
    }
    Ok(())
}
