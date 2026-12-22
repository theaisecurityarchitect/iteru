//! The scene: a finished diagram as positioned shapes, lines and text.
//!
//! Every output is made from a scene, and other programs can take the scene
//! itself (as Rust values or as JSON) to place the diagram in a document.
//! Lengths are in CSS pixels (1/96 inch); `y` grows downwards.

use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::font::{ASCENT, DESCENT, Fonts};
use crate::geom::{Color, Point, Rect};
use crate::picture::Picture;

impl Serialize for Color {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Color::parse(&s).ok_or_else(|| {
            let shown: String = s.chars().take(40).collect();
            serde::de::Error::custom(format!("\"{shown}\" is not a colour"))
        })
    }
}

impl JsonSchema for Color {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Color".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "description": "A colour as #rrggbb or #rrggbbaa."
        })
    }
}

impl Serialize for Point {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        [round(self.x), round(self.y)].serialize(s)
    }
}

impl<'de> Deserialize<'de> for Point {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let [x, y] = <[f64; 2]>::deserialize(d)?;
        Ok(Point::new(x, y))
    }
}

impl JsonSchema for Point {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Point".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "array",
            "description": "A point as [x, y].",
            "items": { "type": "number" },
            "minItems": 2,
            "maxItems": 2
        })
    }
}

/// Rounds a length to a thousandth of a pixel, so that output is short and
/// the same on every machine.
pub fn round(v: f64) -> f64 {
    let r = (v * 1000.0).round() / 1000.0;
    if r == 0.0 { 0.0 } else { r }
}

fn ser_round<S: Serializer>(v: &f64, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_f64(round(*v))
}

/// A finished diagram.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    /// The width of the picture.
    #[serde(serialize_with = "ser_round")]
    pub width: f64,
    /// The height of the picture.
    #[serde(serialize_with = "ser_round")]
    pub height: f64,
    /// The colour behind everything. Without one the picture is see-through.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<Color>,
    /// The kind of diagram, such as "flowchart".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
    /// A title for people who cannot see the picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// A description for people who cannot see the picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// What is drawn, from back to front.
    pub items: Vec<Item>,
}

/// One thing in a scene.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Item {
    /// Things that belong together, such as a node with its label.
    Group(Group),
    /// A filled or outlined shape.
    Shape(Shape),
    /// One line of text.
    Text(TextLine),
}

/// What a group stands for in the diagram.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// A node, participant, entity or similar box.
    Node,
    /// A connection between nodes, with its arrowheads.
    Edge,
    /// The text on a connection.
    EdgeLabel,
    /// A frame around other things, such as a subgraph.
    Cluster,
    /// A note.
    Note,
    /// The title of the diagram.
    Title,
    /// Anything else.
    #[default]
    Other,
}

/// Things that belong together.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Group {
    /// What the group stands for.
    #[serde(default)]
    pub role: Role,
    /// The name the thing has in the diagram, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// For an edge: the name of the node it starts at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// For an edge: the name of the node it ends at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// A link the diagram attaches to the thing. It is data: Iteru never
    /// opens it, and only `http`, `https` and `mailto` links are kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// A short text shown when pointing at the thing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    /// Whether the dashes of its lines move along them, and how fast. Only an
    /// SVG moves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motion: Option<crate::model::Motion>,
    /// The members, from back to front.
    pub items: Vec<Item>,
}

/// A filled or outlined shape.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Shape {
    /// The outline.
    pub geom: Geom,
    /// The colour inside, if filled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Color>,
    /// The line around, if drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<Stroke>,
    /// A picture that fills the box of the outline, stretched to it. Only
    /// boxes have one. It lies on the fill and the line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<Picture>,
}

/// A line style.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Stroke {
    /// The colour.
    pub paint: Color,
    /// The width.
    #[serde(serialize_with = "ser_round")]
    pub thickness: f64,
    /// Lengths of dashes and gaps in turn. Empty for a solid line.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dash: Vec<f64>,
    /// Whether line ends and corners are rounded.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub round: bool,
}

impl Stroke {
    /// The dashes and gaps as they are drawn, the same in every output: an
    /// even number of lengths, or none for a solid line. A list that is
    /// longer than 16, holds a length that is not a number or is negative,
    /// or adds up to nothing gives a solid line; an odd list is taken twice.
    pub fn pattern(&self) -> Vec<f64> {
        let d = &self.dash;
        if d.is_empty()
            || d.len() > 16
            || d.iter().any(|v| !v.is_finite() || *v < 0.0)
            || d.iter().sum::<f64>() <= 0.0
        {
            return Vec::new();
        }
        if d.len() % 2 == 1 {
            d.iter().chain(d.iter()).copied().collect()
        } else {
            d.clone()
        }
    }

    /// A solid line.
    pub fn new(paint: Color, thickness: f64) -> Self {
        Self {
            paint,
            thickness,
            dash: Vec::new(),
            round: false,
        }
    }

    /// The same line with dashes.
    #[must_use]
    pub fn dashed(mut self, dash: &[f64]) -> Self {
        self.dash = dash.to_vec();
        self
    }
}

/// An outline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Geom {
    /// A box, with rounded corners if `radius` is not zero.
    Rect {
        /// Left edge.
        #[serde(serialize_with = "ser_round")]
        x: f64,
        /// Top edge.
        #[serde(serialize_with = "ser_round")]
        y: f64,
        /// Width.
        #[serde(serialize_with = "ser_round")]
        width: f64,
        /// Height.
        #[serde(serialize_with = "ser_round")]
        height: f64,
        /// Corner radius.
        #[serde(default, serialize_with = "ser_round")]
        radius: f64,
    },
    /// An ellipse.
    Ellipse {
        /// Centre.
        center: Point,
        /// Half the width.
        #[serde(serialize_with = "ser_round")]
        rx: f64,
        /// Half the height.
        #[serde(serialize_with = "ser_round")]
        ry: f64,
    },
    /// A straight line.
    Line {
        /// Start.
        from: Point,
        /// End.
        to: Point,
    },
    /// A closed shape with straight sides.
    Polygon {
        /// The corners.
        points: Vec<Point>,
    },
    /// An open line through points.
    Polyline {
        /// The points.
        points: Vec<Point>,
    },
    /// A free outline.
    Path {
        /// The pieces.
        segments: Vec<Seg>,
    },
}

/// One piece of a free outline.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Seg {
    /// Start a new part at a point.
    Move(Point),
    /// A straight line to a point.
    Line(Point),
    /// A curve with one control point.
    Quad(Point, Point),
    /// A curve with two control points.
    Cubic(Point, Point, Point),
    /// Back to the start of the part.
    Close,
}

/// Which point of a line of text its position names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Anchor {
    /// The left end.
    #[default]
    Start,
    /// The middle.
    Middle,
    /// The right end.
    End,
}

/// One line of text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TextLine {
    /// Where the anchor point is.
    #[serde(serialize_with = "ser_round")]
    pub x: f64,
    /// The baseline.
    #[serde(serialize_with = "ser_round")]
    pub y: f64,
    /// Which point of the line `x` names.
    #[serde(default)]
    pub anchor: Anchor,
    /// The font size.
    #[serde(serialize_with = "ser_round")]
    pub size: f64,
    /// The width of the line as Iteru measured it.
    #[serde(serialize_with = "ser_round")]
    pub width: f64,
    /// Turned around its anchor point by this many degrees, clockwise.
    #[serde(default, skip_serializing_if = "is_zero", serialize_with = "ser_round")]
    pub rotate: f64,
    /// The pieces of the line, each with its own look.
    pub runs: Vec<TextRun>,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

/// A piece of text with one look.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TextRun {
    /// The characters.
    pub text: String,
    /// The colour.
    pub color: Color,
    /// Bold.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bold: bool,
    /// Italic.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub italic: bool,
    /// A line under the text.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub underline: bool,
    /// A line through the text.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub strike: bool,
    /// The width of the piece as Iteru measured it.
    #[serde(serialize_with = "ser_round")]
    pub width: f64,
}

impl TextLine {
    /// The left end of the line.
    pub fn left(&self) -> f64 {
        match self.anchor {
            Anchor::Start => self.x,
            Anchor::Middle => self.x - self.width / 2.0,
            Anchor::End => self.x - self.width,
        }
    }

    /// The box the line fills, ignoring rotation.
    pub fn bounds(&self) -> Rect {
        let r = Rect::new(
            self.left(),
            self.y - ASCENT * self.size,
            self.width,
            (ASCENT + DESCENT) * self.size,
        );
        if self.rotate == 0.0 {
            return r;
        }
        let (s, c) = self.rotate.to_radians().sin_cos();
        let mut out: Option<Rect> = None;
        for (px, py) in [
            (r.x, r.y),
            (r.right(), r.y),
            (r.x, r.bottom()),
            (r.right(), r.bottom()),
        ] {
            let (dx, dy) = (px - self.x, py - self.y);
            let p = Rect::new(self.x + dx * c - dy * s, self.y + dx * s + dy * c, 0.0, 0.0);
            out = Some(out.map_or(p, |o| o.union(&p)));
        }
        out.unwrap_or(r)
    }
}

impl Shape {
    /// A shape with a fill and a line.
    pub fn new(geom: Geom, fill: Option<Color>, stroke: Option<Stroke>) -> Self {
        Self {
            geom,
            fill,
            stroke,
            picture: None,
        }
    }

    /// A box.
    pub fn rect(r: Rect, radius: f64, fill: Option<Color>, stroke: Option<Stroke>) -> Self {
        Self::new(
            Geom::Rect {
                x: r.x,
                y: r.y,
                width: r.w,
                height: r.h,
                radius,
            },
            fill,
            stroke,
        )
    }

    /// A straight line.
    pub fn line(from: Point, to: Point, stroke: Stroke) -> Self {
        Self::new(Geom::Line { from, to }, None, Some(stroke))
    }

    /// The box the shape fills, with half its line width around it.
    pub fn bounds(&self) -> Option<Rect> {
        let b = self.geom.bounds()?;
        let half = self.stroke.as_ref().map_or(0.0, |s| s.thickness / 2.0);
        Some(b.grow(half))
    }
}

impl Geom {
    /// The points that span the outline. Control points of curves count, so
    /// the box may be a little larger than the curve.
    fn extent_points(&self, out: &mut Vec<Point>) {
        match self {
            Self::Rect {
                x,
                y,
                width,
                height,
                ..
            } => {
                out.push(Point::new(*x, *y));
                out.push(Point::new(x + width, y + height));
            }
            Self::Ellipse { center, rx, ry } => {
                out.push(Point::new(center.x - rx, center.y - ry));
                out.push(Point::new(center.x + rx, center.y + ry));
            }
            Self::Line { from, to } => {
                out.push(*from);
                out.push(*to);
            }
            Self::Polygon { points } | Self::Polyline { points } => out.extend(points),
            Self::Path { segments } => {
                for s in segments {
                    match s {
                        Seg::Move(p) | Seg::Line(p) => out.push(*p),
                        Seg::Quad(a, p) => out.extend([*a, *p]),
                        Seg::Cubic(a, b, p) => out.extend([*a, *b, *p]),
                        Seg::Close => {}
                    }
                }
            }
        }
    }

    /// The box the outline fills.
    pub fn bounds(&self) -> Option<Rect> {
        let mut pts = Vec::new();
        self.extent_points(&mut pts);
        let first = pts.first()?;
        let mut r = Rect::new(first.x, first.y, 0.0, 0.0);
        for p in &pts[1..] {
            r = r.union(&Rect::new(p.x, p.y, 0.0, 0.0));
        }
        Some(r)
    }

    fn shift(&mut self, dx: f64, dy: f64) {
        if let Self::Rect { x, y, .. } = self {
            *x += dx;
            *y += dy;
        }
        self.each_point(|p| {
            p.x += dx;
            p.y += dy;
        });
    }

    /// A quarter turn against the clock around the origin.
    fn stand_up(&mut self) {
        match self {
            Self::Rect {
                x,
                y,
                width,
                height,
                ..
            } => {
                (*x, *y) = (*y, -(*x + *width));
                std::mem::swap(width, height);
            }
            Self::Ellipse { rx, ry, .. } => std::mem::swap(rx, ry),
            _ => {}
        }
        self.each_point(|p| *p = Point::new(p.y, -p.x));
    }

    /// Changes every point the outline is written with. A box has none.
    fn each_point(&mut self, mut mv: impl FnMut(&mut Point)) {
        match self {
            Self::Rect { .. } => {}
            Self::Ellipse { center, .. } => mv(center),
            Self::Line { from, to } => {
                mv(from);
                mv(to);
            }
            Self::Polygon { points } | Self::Polyline { points } => points.iter_mut().for_each(mv),
            Self::Path { segments } => {
                for s in segments {
                    match s {
                        Seg::Move(p) | Seg::Line(p) => mv(p),
                        Seg::Quad(a, p) => {
                            mv(a);
                            mv(p);
                        }
                        Seg::Cubic(a, b, p) => {
                            mv(a);
                            mv(b);
                            mv(p);
                        }
                        Seg::Close => {}
                    }
                }
            }
        }
    }
}

impl Item {
    /// The box the item fills.
    pub fn bounds(&self) -> Option<Rect> {
        match self {
            Self::Group(g) => bounds_of(&g.items),
            Self::Shape(s) => s.bounds(),
            Self::Text(t) => Some(t.bounds()),
        }
    }

    /// Moves the item.
    pub fn shift(&mut self, dx: f64, dy: f64) {
        match self {
            Self::Group(g) => g.items.iter_mut().for_each(|i| i.shift(dx, dy)),
            Self::Shape(s) => s.geom.shift(dx, dy),
            Self::Text(t) => {
                t.x += dx;
                t.y += dy;
            }
        }
    }

    /// Turns the item by a quarter against the clock around the origin, so
    /// that a text reads from bottom to top.
    pub fn stand_up(&mut self) {
        match self {
            Self::Group(g) => g.items.iter_mut().for_each(Self::stand_up),
            Self::Shape(s) => s.geom.stand_up(),
            Self::Text(t) => {
                (t.x, t.y) = (t.y, -t.x);
                t.rotate -= 90.0;
            }
        }
    }

    /// How many shapes and lines of text the item holds.
    pub fn count(&self) -> usize {
        match self {
            Self::Group(g) => 1 + g.items.iter().map(Item::count).sum::<usize>(),
            _ => 1,
        }
    }
}

/// The box a list of items fills.
pub fn bounds_of(items: &[Item]) -> Option<Rect> {
    let mut out: Option<Rect> = None;
    for b in items.iter().filter_map(Item::bounds) {
        out = Some(out.map_or(b, |o| o.union(&b)));
    }
    out
}

/// The next whole number. What is over one only because numbers are not exact
/// does not count.
fn whole(v: f64) -> f64 {
    (v - 1e-6).ceil()
}

impl Scene {
    /// Reads every picture in the scene once, and fails if one is damaged or
    /// has too many pixels for a PNG.
    pub fn check_pictures(&self, limits: &crate::Limits) -> crate::Result<()> {
        self.check_pictures_until(limits, &crate::limits::Deadline::start(limits.max_time))
    }

    /// Reads every picture once, as part of a step whose clock is running.
    pub(crate) fn check_pictures_until(
        &self,
        limits: &crate::Limits,
        deadline: &crate::limits::Deadline,
    ) -> crate::Result<()> {
        fn walk<'a>(items: &'a [Item], depth: usize, out: &mut Vec<&'a Picture>) {
            for item in items {
                match item {
                    Item::Group(g) if depth < 64 => walk(&g.items, depth + 1, out),
                    Item::Shape(s) => out.extend(&s.picture),
                    _ => {}
                }
            }
        }
        let mut all = Vec::new();
        walk(&self.items, 0, &mut all);
        all.sort_by_key(|p| p.data().as_ptr());
        all.dedup_by_key(|p| p.data().as_ptr());
        for p in all {
            deadline.check()?;
            crate::png::read_picture(p, limits.max_pixels)?;
        }
        Ok(())
    }

    /// Characters in the texts that none of the fonts in use has. A PNG does
    /// not show them; an SVG leaves the choice of a font to its viewer.
    pub fn missing_characters(&self) -> Vec<char> {
        fn walk(items: &[Item], depth: usize, out: &mut BTreeSet<char>) {
            for item in items {
                match item {
                    Item::Group(g) if depth < 64 => walk(&g.items, depth + 1, out),
                    Item::Text(t) => out.extend(t.runs.iter().flat_map(|r| r.text.chars())),
                    _ => {}
                }
            }
        }
        let mut all = BTreeSet::new();
        walk(&self.items, 0, &mut all);
        let fonts = Fonts::get();
        all.into_iter().filter(|c| fonts.lacks(*c)).collect()
    }

    /// A scene around items drawn anywhere: they are moved so that the
    /// picture starts at `padding` from the top left, and the size is set to
    /// fit them.
    pub fn fit(mut items: Vec<Item>, padding: f64) -> Self {
        let b = bounds_of(&items).unwrap_or_default();
        let (dx, dy) = (padding - b.x, padding - b.y);
        for i in &mut items {
            i.shift(dx, dy);
        }
        Self {
            width: whole(b.w + 2.0 * padding),
            height: whole(b.h + 2.0 * padding),
            background: None,
            kind: String::new(),
            title: None,
            description: None,
            items,
        }
    }

    /// How many shapes, groups and lines of text the scene holds.
    pub fn count(&self) -> usize {
        self.items.iter().map(Item::count).sum()
    }

    /// The scene as JSON, for programs that place it in their documents.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".into())
    }
}

/// Builds free outlines.
#[derive(Debug, Default, Clone)]
pub struct PathBuilder {
    segs: Vec<Seg>,
}

impl PathBuilder {
    /// An empty outline.
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a new part.
    pub fn move_to(&mut self, x: f64, y: f64) -> &mut Self {
        self.segs.push(Seg::Move(Point::new(x, y)));
        self
    }

    /// A straight line.
    pub fn line_to(&mut self, x: f64, y: f64) -> &mut Self {
        self.segs.push(Seg::Line(Point::new(x, y)));
        self
    }

    /// A curve with one control point.
    pub fn quad_to(&mut self, cx: f64, cy: f64, x: f64, y: f64) -> &mut Self {
        self.segs
            .push(Seg::Quad(Point::new(cx, cy), Point::new(x, y)));
        self
    }

    /// A curve with two control points.
    pub fn cubic_to(&mut self, ax: f64, ay: f64, bx: f64, by: f64, x: f64, y: f64) -> &mut Self {
        self.segs.push(Seg::Cubic(
            Point::new(ax, ay),
            Point::new(bx, by),
            Point::new(x, y),
        ));
        self
    }

    /// An arc of an ellipse from the current point, as in SVG's `A` command.
    pub fn arc_to(
        &mut self,
        rx: f64,
        ry: f64,
        large: bool,
        sweep: bool,
        x: f64,
        y: f64,
    ) -> &mut Self {
        let from = self.current();
        for (a, b, p) in arc_to_cubics(from, rx, ry, large, sweep, Point::new(x, y)) {
            self.segs.push(Seg::Cubic(a, b, p));
        }
        self
    }

    /// Closes the part.
    pub fn close(&mut self) -> &mut Self {
        self.segs.push(Seg::Close);
        self
    }

    fn current(&self) -> Point {
        let mut start = Point::default();
        let mut cur = Point::default();
        for s in &self.segs {
            match s {
                Seg::Move(p) => {
                    start = *p;
                    cur = *p;
                }
                Seg::Line(p) | Seg::Quad(_, p) | Seg::Cubic(_, _, p) => cur = *p,
                Seg::Close => cur = start,
            }
        }
        cur
    }

    /// The finished outline.
    pub fn build(&mut self) -> Geom {
        Geom::Path {
            segments: std::mem::take(&mut self.segs),
        }
    }
}

/// Turns an SVG-style arc (no rotation) into cubic curves.
fn arc_to_cubics(
    from: Point,
    rx: f64,
    ry: f64,
    large: bool,
    sweep: bool,
    to: Point,
) -> Vec<(Point, Point, Point)> {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx < 1e-9 || ry < 1e-9 || from.dist(to) < 1e-9 {
        return vec![(from, to, to)];
    }
    let dx = (from.x - to.x) / 2.0;
    let dy = (from.y - to.y) / 2.0;
    let lambda = (dx * dx) / (rx * rx) + (dy * dy) / (ry * ry);
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }
    let num = rx * rx * ry * ry - rx * rx * dy * dy - ry * ry * dx * dx;
    let den = rx * rx * dy * dy + ry * ry * dx * dx;
    let mut coef = (num.max(0.0) / den).sqrt();
    if large == sweep {
        coef = -coef;
    }
    let cxp = coef * rx * dy / ry;
    let cyp = -coef * ry * dx / rx;
    let cx = cxp + (from.x + to.x) / 2.0;
    let cy = cyp + (from.y + to.y) / 2.0;
    let a1 = ((dy - cyp) / ry).atan2((dx - cxp) / rx);
    let a2 = ((-dy - cyp) / ry).atan2((-dx - cxp) / rx);
    let mut delta = a2 - a1;
    if sweep && delta < 0.0 {
        delta += std::f64::consts::TAU;
    } else if !sweep && delta > 0.0 {
        delta -= std::f64::consts::TAU;
    }
    let n = (delta.abs() / (std::f64::consts::FRAC_PI_2 + 1e-9))
        .ceil()
        .max(1.0) as usize;
    let step = delta / n as f64;
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    let mut out = Vec::with_capacity(n);
    let mut a = a1;
    for i in 0..n {
        let b = a + step;
        let (sa, ca) = a.sin_cos();
        let (sb, cb) = b.sin_cos();
        let p1 = Point::new(cx + rx * (ca - k * sa), cy + ry * (sa + k * ca));
        let p2 = Point::new(cx + rx * (cb + k * sb), cy + ry * (sb - k * cb));
        let p = if i + 1 == n {
            to
        } else {
            Point::new(cx + rx * cb, cy + ry * sb)
        };
        out.push((p1, p2, p));
        a = b;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_moves_items_to_the_padding() {
        let items = vec![Item::Shape(Shape::rect(
            Rect::new(-50.0, 20.0, 100.0, 40.0),
            0.0,
            Some(Color::WHITE),
            None,
        ))];
        let s = Scene::fit(items, 8.0);
        assert_eq!((s.width, s.height), (116.0, 56.0));
        assert_eq!(s.items[0].bounds(), Some(Rect::new(8.0, 8.0, 100.0, 40.0)));
    }

    #[test]
    fn scene_json_round_trip() {
        let mut pb = PathBuilder::new();
        pb.move_to(0.0, 0.0)
            .arc_to(5.0, 5.0, false, true, 10.0, 0.0)
            .close();
        let s = Scene::fit(
            vec![Item::Group(Group {
                role: Role::Node,
                id: Some("A".into()),
                items: vec![Item::Shape(Shape::new(
                    pb.build(),
                    Some(Color::rgba(1, 2, 3, 128)),
                    Some(Stroke::new(Color::BLACK, 1.0)),
                ))],
                ..Group::default()
            })],
            0.0,
        );
        let json = s.to_json();
        let back: Scene = serde_json::from_str(&json).unwrap();
        assert_eq!(back.to_json(), json);
    }

    #[test]
    fn half_circle_arc_ends_where_asked() {
        let cubics = arc_to_cubics(
            Point::new(0.0, 0.0),
            5.0,
            5.0,
            false,
            true,
            Point::new(10.0, 0.0),
        );
        assert_eq!(cubics.len(), 2);
        assert_eq!(cubics[1].2, Point::new(10.0, 0.0));
        // Sweeping clockwise on screen from the left end goes over the top.
        assert!((cubics[0].2.y + 5.0).abs() < 1e-9);
    }
}
