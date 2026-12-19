//! Icons from files: SVG drawings and packs in the format of Iconify. Only
//! plain outlines are read; whatever else an SVG can hold is named as the
//! reason why the icon cannot be used.

use std::collections::BTreeMap;

use serde::Deserialize;

use super::{Icon, IconShape, MAX_SHAPES, path};
use crate::error::{Error, Problem, Result};
use crate::geom::{Color, Point};
use crate::model::StrokeParts;
use crate::scene::Seg;

/// The longest drawing of one icon in bytes.
const MAX_SVG: usize = 1 << 20;
/// The deepest nesting of groups in a drawing.
const MAX_GROUPS: usize = 32;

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

/// A pack of icons in the format of Iconify: `{"prefix": "logos", "icons":
/// {"rust": {"body": "<path …/>"}}, "width": 24, "height": 24}`.
#[derive(Debug, Clone, Deserialize)]
pub struct IconPack {
    prefix: String,
    icons: BTreeMap<String, Drawing>,
    #[serde(default)]
    aliases: BTreeMap<String, Alias>,
    left: Option<f64>,
    top: Option<f64>,
    width: Option<f64>,
    height: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
struct Drawing {
    body: String,
    left: Option<f64>,
    top: Option<f64>,
    width: Option<f64>,
    height: Option<f64>,
    #[serde(flatten)]
    turn: Turn,
}

#[derive(Debug, Clone, Deserialize)]
struct Alias {
    parent: String,
    left: Option<f64>,
    top: Option<f64>,
    width: Option<f64>,
    height: Option<f64>,
    #[serde(flatten)]
    turn: Turn,
}

/// How a drawing is turned over and around: first mirrored, then turned by
/// quarters with the clock.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
struct Turn {
    #[serde(default, rename = "hFlip")]
    across: bool,
    #[serde(default, rename = "vFlip")]
    down: bool,
    #[serde(default, rename = "rotate")]
    quarters: i64,
}

impl Turn {
    /// Both one after the other, as Iconify counts them.
    fn and(self, o: Self) -> Self {
        Self {
            across: self.across != o.across,
            down: self.down != o.down,
            quarters: (self.quarters.rem_euclid(4) + o.quarters.rem_euclid(4)) % 4,
        }
    }

    /// Where a point of a drawing of the given size comes to lie.
    fn at(self, p: Point, w: f64, h: f64) -> Point {
        let x = if self.across { w - p.x } else { p.x };
        let y = if self.down { h - p.y } else { p.y };
        match self.quarters.rem_euclid(4) {
            0 => Point::new(x, y),
            1 => Point::new(h - y, x),
            2 => Point::new(w - x, h - y),
            _ => Point::new(y, w - x),
        }
    }
}

impl IconPack {
    /// Reads a pack from JSON.
    pub fn from_json(text: &str) -> Result<Self> {
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| {
            Error::input(
                Problem::at(
                    e.line(),
                    e.column(),
                    format!(
                        "this is no pack of icons: {}",
                        e.to_string().chars().take(200).collect::<String>()
                    ),
                )
                .hint("a pack has a \"prefix\" and \"icons\", each with a \"body\" of SVG"),
            )
        })
    }

    /// The name in front of the icons, as in `logos:rust`.
    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    /// The icon with a name such as `logos:rust`. `None` if the pack has
    /// another prefix or no such icon.
    pub fn icon(&self, name: &str) -> Option<Result<Icon>> {
        let key = super::bare_key(name);
        let short = key.strip_prefix(&format!("{}:", self.prefix))?;
        let mut short = short;
        let mut turn = Turn::default();
        // What an alias says wins over what it stands for.
        let mut given = [None; 4];
        for _ in 0..8 {
            if let Some(d) = self.icons.get(short) {
                let size = |own: Option<f64>, all: Option<f64>| own.or(all).unwrap_or(16.0);
                let [left, top, width, height] = given;
                let view = [
                    left.or(d.left).or(self.left).unwrap_or(0.0),
                    top.or(d.top).or(self.top).unwrap_or(0.0),
                    size(width.or(d.width), self.width),
                    size(height.or(d.height), self.height),
                ];
                let turn = turn.and(d.turn);
                return Some(drawing(&d.body, Some(view), turn).map_err(|why| cannot(name, &why)));
            }
            let alias = self.aliases.get(short)?;
            turn = turn.and(alias.turn);
            for (held, own) in
                given
                    .iter_mut()
                    .zip([alias.left, alias.top, alias.width, alias.height])
            {
                *held = held.or(own);
            }
            short = &alias.parent;
        }
        None
    }
}

fn cannot(name: &str, why: &str) -> Error {
    let name: String = name.chars().take(60).collect();
    Error::input(Problem::at_path(
        "",
        format!("the icon \"{name}\" cannot be used: {why}"),
    ))
}

/// Reads an SVG file as an icon. `name` is for messages.
pub fn from_svg(name: &str, text: &str) -> Result<Icon> {
    drawing(text, None, Turn::default()).map_err(|why| cannot(name, &why))
}

/// A change of place: x' = a·x + c·y + e, y' = b·x + d·y + f.
#[derive(Debug, Clone, Copy)]
struct Matrix([f64; 6]);

impl Matrix {
    const NONE: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    fn then(self, inner: Self) -> Self {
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

    fn at(self, p: Point) -> Point {
        let [a, b, c, d, e, f] = self.0;
        Point::new(a * p.x + c * p.y + e, b * p.x + d * p.y + f)
    }

    /// How much a length grows, on average.
    fn scale(self) -> f64 {
        let [a, b, c, d, ..] = self.0;
        (a * d - b * c).abs().sqrt()
    }

    fn read(text: &str) -> Option<Self> {
        let mut out = Self::NONE;
        let mut rest = text.trim();
        while !rest.is_empty() {
            let (name, tail) = rest.split_once('(')?;
            let (inner, tail) = tail.split_once(')')?;
            let n = numbers(inner)?;
            let turn = |deg: f64| {
                let (s, c) = deg.to_radians().sin_cos();
                Self([c, s, -s, c, 0.0, 0.0])
            };
            let moved = |x: f64, y: f64| Self([1.0, 0.0, 0.0, 1.0, x, y]);
            let m = match (name.trim(), n.as_slice()) {
                ("translate", [x]) => moved(*x, 0.0),
                ("translate", [x, y]) => moved(*x, *y),
                ("scale", [k]) => Self([*k, 0.0, 0.0, *k, 0.0, 0.0]),
                ("scale", [x, y]) => Self([*x, 0.0, 0.0, *y, 0.0, 0.0]),
                ("rotate", [a]) => turn(*a),
                ("rotate", [a, x, y]) => moved(*x, *y).then(turn(*a)).then(moved(-x, -y)),
                ("skewX", [a]) => Self([1.0, 0.0, a.to_radians().tan(), 1.0, 0.0, 0.0]),
                ("skewY", [a]) => Self([1.0, a.to_radians().tan(), 0.0, 1.0, 0.0, 0.0]),
                ("matrix", [a, b, c, d, e, f]) => Self([*a, *b, *c, *d, *e, *f]),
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
}

/// Numbers with spaces or commas between them.
fn numbers(text: &str) -> Option<Vec<f64>> {
    text.split([' ', ',', '\n', '\t', '\r'])
        .filter(|p| !p.is_empty())
        .map(|p| p.parse::<f64>().ok().filter(|v| v.is_finite()))
        .collect()
}

/// What a group hands on to the drawings in it.
#[derive(Debug, Clone)]
struct Look {
    /// `None` is the colour of the text.
    fill: Option<Color>,
    filled: bool,
    line: Option<Color>,
    lined: bool,
    thickness: f64,
    dash: Vec<f64>,
    even_odd: bool,
    fill_opacity: f64,
    line_opacity: f64,
    /// Of this and everything around it.
    opacity: f64,
    /// What `currentColor` means, if not the colour of the text.
    current: Option<Color>,
    round: bool,
    /// Neither it nor anything in it is drawn.
    gone: bool,
    hidden: bool,
    matrix: Matrix,
}

type Wrong = String;

impl Look {
    fn read(&mut self, name: &str, value: &str) -> std::result::Result<(), Wrong> {
        let value = value.trim();
        let paint = || -> std::result::Result<(Option<Color>, bool), Wrong> {
            match value {
                "none" | "transparent" => Ok((None, false)),
                "currentColor" | "currentcolor" => Ok((None, true)),
                v => Color::parse(v).map(|c| (Some(c), true)).ok_or_else(|| {
                    let shown: String = v.chars().take(40).collect();
                    format!("\"{shown}\" is no plain colour")
                }),
            }
        };
        let share = || {
            let v = match value.strip_suffix('%') {
                Some(v) => v.parse::<f64>().map(|v| v / 100.0),
                None => value.parse::<f64>(),
            };
            v.map_or(1.0, |v| v.clamp(0.0, 1.0))
        };
        match name {
            "fill" => (self.fill, self.filled) = paint()?,
            "stroke" => (self.line, self.lined) = paint()?,
            "color" => {
                if let (Some(c), _) = paint()? {
                    self.current = Some(c);
                }
            }
            "stroke-linecap" | "stroke-linejoin" if value == "round" => self.round = true,
            "stroke-width" => self.thickness = length(value).unwrap_or(1.0),
            "stroke-dasharray" => {
                self.dash = if value == "none" {
                    Vec::new()
                } else {
                    numbers(value).unwrap_or_default()
                };
                self.dash.truncate(16);
            }
            "fill-rule" => self.even_odd = value == "evenodd",
            "fill-opacity" => self.fill_opacity = share(),
            "stroke-opacity" => self.line_opacity = share(),
            "opacity" => self.opacity *= share(),
            "transform" => {
                let m = Matrix::read(value).ok_or("a transform in it cannot be read")?;
                self.matrix = self.matrix.then(m);
            }
            "display" if value == "none" => self.gone = true,
            "visibility" => self.hidden = matches!(value, "hidden" | "collapse"),
            "clip-path" | "mask" | "filter" if value != "none" => {
                return Err(format!("it uses {name}, which is not drawn"));
            }
            _ => {}
        }
        Ok(())
    }
}

fn length(text: &str) -> Option<f64> {
    text.trim()
        .trim_end_matches("px")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && v.abs() < 1e5)
}

/// One tag: its name, its attributes, and whether it opens, closes or both.
struct Tag<'a> {
    name: &'a str,
    attributes: Vec<(&'a str, &'a str)>,
    closing: bool,
    empty: bool,
}

/// Reads the next tag of an SVG and what follows it.
fn next_tag(text: &str) -> std::result::Result<Option<(Tag<'_>, &str)>, Wrong> {
    let mut rest = text;
    loop {
        let Some(at) = rest.find('<') else {
            return Ok(None);
        };
        rest = &rest[at..];
        let skip = |end: &str| {
            rest.find(end)
                .map(|i| &rest[i + end.len()..])
                .ok_or_else(|| "a tag in it is not closed".to_string())
        };
        if rest.starts_with("<!--") {
            rest = skip("-->")?;
        } else if rest.starts_with("<?") {
            rest = skip("?>")?;
        } else if rest.starts_with("<!") {
            rest = skip(">")?;
        } else {
            break;
        }
    }
    rest = &rest[1..];
    let closing = rest.starts_with('/');
    rest = rest.trim_start_matches('/');
    let end = rest
        .find(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>')
        .ok_or("a tag in it is not closed")?;
    let mut tag = Tag {
        name: &rest[..end],
        attributes: Vec::new(),
        closing,
        empty: false,
    };
    rest = &rest[end..];
    loop {
        rest = rest.trim_start();
        if let Some(tail) = rest.strip_prefix("/>") {
            tag.empty = true;
            return Ok(Some((tag, tail)));
        }
        if let Some(tail) = rest.strip_prefix('>') {
            return Ok(Some((tag, tail)));
        }
        let broken = || "a tag in it cannot be read".to_string();
        let (name, tail) = rest.split_once('=').ok_or_else(broken)?;
        let tail = tail.trim_start();
        let quote = tail
            .chars()
            .next()
            .filter(|c| *c == '"' || *c == '\'')
            .ok_or_else(broken)?;
        let (value, tail) = tail[1..].split_once(quote).ok_or_else(broken)?;
        if tag.attributes.len() < 100 {
            tag.attributes.push((name.trim(), value));
        }
        rest = tail;
    }
}

/// Reads a drawing. `view` is its area, if the drawing is the inside of an
/// SVG and not a whole one.
fn drawing(text: &str, view: Option<[f64; 4]>, turn: Turn) -> std::result::Result<Icon, Wrong> {
    if text.len() > MAX_SVG {
        return Err(format!("it has more than {MAX_SVG} bytes"));
    }
    if text.contains("<!ENTITY") {
        return Err("it declares entities".into());
    }
    let mut area = view;
    let mut shapes: Vec<(Vec<Seg>, Look)> = Vec::new();
    let mut steps = 0;
    let mut looks = vec![Look {
        fill: None,
        filled: true,
        line: None,
        lined: false,
        thickness: 1.0,
        dash: Vec::new(),
        even_odd: false,
        fill_opacity: 1.0,
        line_opacity: 1.0,
        opacity: 1.0,
        current: None,
        round: false,
        gone: false,
        hidden: false,
        matrix: Matrix::NONE,
    }];
    // The text in elements that only describe the picture is passed over.
    let mut silent: Option<&str> = None;
    let mut rest = text;
    while let Some((tag, tail)) = next_tag(rest)? {
        rest = tail;
        let name = tag.name.rsplit(':').next().unwrap_or(tag.name);
        if let Some(open) = silent {
            if tag.closing && name == open {
                silent = None;
            }
            continue;
        }
        if tag.closing {
            if matches!(name, "g" | "svg" | "a") && looks.len() > 1 {
                looks.pop();
            }
            continue;
        }
        if matches!(name, "title" | "desc" | "metadata") {
            silent = (!tag.empty).then_some(name);
            continue;
        }
        let get = |key: &str| {
            tag.attributes
                .iter()
                .find(|(n, _)| *n == key)
                .map(|(_, v)| *v)
        };
        let mut look = looks.last().cloned().ok_or("it is empty")?;
        for (key, value) in &tag.attributes {
            look.read(key, value)?;
        }
        for part in get("style").unwrap_or_default().split(';') {
            if let Some((key, value)) = part.split_once(':') {
                look.read(key.trim(), value)?;
            }
        }
        let n = |key: &str| get(key).and_then(length).unwrap_or(0.0);
        let path = match name {
            "svg" => {
                if area.is_none() {
                    let given = get("viewBox").and_then(numbers);
                    area = Some(match given.as_deref() {
                        Some([x, y, w, h]) => [*x, *y, *w, *h],
                        _ => [0.0, 0.0, n("width"), n("height")],
                    });
                }
                None
            }
            "g" | "a" => None,
            "path" => Some(get("d").unwrap_or_default().to_string()),
            "circle" => Some(ellipse(n("cx"), n("cy"), n("r"), n("r"))),
            "ellipse" => Some(ellipse(n("cx"), n("cy"), n("rx"), n("ry"))),
            "rect" => {
                let (rx, ry) = match (get("rx"), get("ry")) {
                    (Some(_), None) => (n("rx"), n("rx")),
                    (None, Some(_)) => (n("ry"), n("ry")),
                    _ => (n("rx"), n("ry")),
                };
                Some(rect(n("x"), n("y"), n("width"), n("height"), rx, ry))
            }
            "line" => Some(format!("M{} {}L{} {}", n("x1"), n("y1"), n("x2"), n("y2"))),
            "polyline" | "polygon" => {
                let points = get("points").unwrap_or_default();
                let end = if name == "polygon" { "Z" } else { "" };
                Some(format!("M{points}{end}"))
            }
            // Names of things that are drawn somewhere else.
            "defs" if tag.empty => continue,
            other => {
                let shown: String = other.chars().take(40).collect();
                return Err(format!("it uses <{shown}>, which is not drawn"));
            }
        };
        let Some(path) = path else {
            if !tag.empty {
                if looks.len() > MAX_GROUPS {
                    return Err(format!("its groups are nested deeper than {MAX_GROUPS}"));
                }
                looks.push(look);
            }
            continue;
        };
        if !(look.filled || look.lined) || look.gone || look.hidden || path.trim().is_empty() {
            continue;
        }
        let segs = path::parse(&path)?;
        steps += segs.len();
        if steps > 4 * path::MAX_STEPS || shapes.len() >= MAX_SHAPES {
            return Err("it has too many outlines".into());
        }
        shapes.push((segs, look));
    }
    let [x, y, w, h] = area.ok_or("it is no SVG")?;
    if ![x, y, w, h].iter().all(|v| v.is_finite()) || w <= 0.0 || h <= 0.0 {
        return Err("it does not say how large it is".into());
    }
    if shapes.is_empty() {
        return Err("it has no outlines".into());
    }
    let origin = Point::new(x, y);
    let mut out: Vec<IconShape> = Vec::with_capacity(shapes.len());
    // What may be spent on looking for outlines that cross.
    let mut left = 20_000_000;
    for (segs, look) in shapes {
        let segs = path::map(&segs, |p| look.matrix.at(p) - origin);
        let segs = if look.even_odd && look.filled {
            path::for_non_zero(&segs, &mut left).ok_or(
                "an outline filled by the even-odd rule crosses itself, which is not drawn",
            )?
        } else {
            segs
        };
        let path = path::write(&path::map(&segs, |p| turn.at(p, w, h)));
        let part = |share: f64| Some(share * look.opacity).filter(|v| *v < 1.0);
        let stroke = look.lined.then(|| StrokeParts {
            paint: look.line.or(look.current),
            thickness: Some(look.thickness * look.matrix.scale()),
            dash: (!look.dash.is_empty()).then(|| {
                let k = look.matrix.scale();
                look.dash.iter().map(|d| d * k).collect()
            }),
        });
        let fill = look.fill.or(look.current);
        let inside = IconShape {
            path: path.clone(),
            fill,
            opacity: part(look.fill_opacity),
            ..IconShape::default()
        };
        let line = IconShape {
            path,
            stroke,
            opacity: part(look.line_opacity),
            round: (!look.round).then_some(false),
            ..IconShape::default()
        };
        match (look.filled, look.lined) {
            // One shape can say both if nothing is left to the text.
            (true, true) if fill.is_some() && inside.opacity == line.opacity => {
                out.push(IconShape { fill, ..line });
            }
            (true, true) => out.extend([inside, line]),
            (true, false) => out.push(inside),
            _ => out.push(line),
        }
    }
    let (w, h) = if turn.quarters.rem_euclid(2) == 1 {
        (h, w)
    } else {
        (w, h)
    };
    let icon = Icon {
        view: [w, h],
        shapes: out,
        ..Icon::default()
    };
    icon.ready().map_err(|(_, why)| why)?;
    Ok(icon)
}
