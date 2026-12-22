//! Icons: the ones Iteru brings along, those a diagram has with it, and those
//! of packs a program hands over. Nothing is ever loaded from elsewhere.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::geom::{Color, Point, Rect};
use crate::limits::Limits;
use crate::model::{Meta, StrokeParts};
use crate::picture::Picture;
use crate::scene::{Geom, Item, Seg, Shape, Stroke};

mod names;
mod pack;
mod path;
mod set;
mod svg;

#[cfg(test)]
pub(crate) use pack::DRAWN;
pub use pack::{IconPack, from_svg};
pub(crate) use pack::{Made, from_svg_until};

/// The side of the square the icons of Iteru are drawn in.
const SIDE: f64 = 24.0;
/// How thick their lines are.
const LINE: f64 = 2.0;
/// The most names that are written down.
const MAX_ASKED: usize = 10_000;
/// The most outlines in one icon.
const MAX_SHAPES: usize = 500;

fn square() -> [f64; 2] {
    [SIDE, SIDE]
}

fn is_square(v: &[f64; 2]) -> bool {
    *v == square()
}

/// A small drawing with a name of its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Icon {
    /// The width and height of the area the icon is drawn in, 24 by 24 unless
    /// given. The icon is brought to the size it is needed in.
    #[serde(default = "square", skip_serializing_if = "is_square")]
    pub view: [f64; 2],
    /// The outline in the notation of SVG paths.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The colour inside. Without `fill` and `stroke` the outline is filled
    /// with the colour of the text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Color>,
    /// The line along the outline, such as `{"thickness": 2}`. Without
    /// `paint` it has the colour of the text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<StrokeParts>,
    /// Instead of one outline: several, from back to front.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shapes: Vec<IconShape>,
    /// Instead of outlines: a PNG or JPEG file as `data:image/png;base64,…`,
    /// stretched to the area. It keeps its colours.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<Picture>,
}

impl Default for Icon {
    fn default() -> Self {
        Self {
            view: square(),
            path: None,
            fill: None,
            stroke: None,
            shapes: Vec::new(),
            picture: None,
        }
    }
}

/// One outline of an icon.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IconShape {
    /// The outline in the notation of SVG paths.
    pub path: String,
    /// The colour inside. Without `fill` and `stroke` the outline is filled
    /// with the colour of the text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Color>,
    /// The line along the outline. Without `paint` it has the colour of the
    /// text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<StrokeParts>,
    /// How much of it is seen, from 0 to 1. Without it, all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f64>,
    /// Whether the ends and corners of the line are round. They are, unless
    /// this says `false`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round: Option<bool>,
}

/// An icon whose paths are read.
#[derive(Debug, Clone)]
pub(crate) struct Ready {
    view: [f64; 2],
    shapes: Rc<[Outline]>,
    picture: Option<Picture>,
}

#[derive(Debug)]
struct Outline {
    segs: Vec<Seg>,
    fill: Paint,
    line: Option<Line>,
    opacity: f64,
}

/// What an outline is filled with.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Paint {
    None,
    Ink,
    Own(Color),
}

#[derive(Debug, Clone)]
struct Line {
    paint: Option<Color>,
    thickness: f64,
    dash: Vec<f64>,
    round: bool,
}

impl Ready {
    /// Whether a part of the icon has the colour of the text.
    pub fn needs_ink(&self) -> bool {
        self.shapes.iter().any(|Outline { fill, line, .. }| {
            *fill == Paint::Ink || line.as_ref().is_some_and(|l| l.paint.is_none())
        })
    }

    /// Whether the icon has colours of its own.
    pub fn coloured(&self) -> bool {
        self.picture.is_some()
            || self.shapes.iter().any(|Outline { fill, line, .. }| {
                matches!(fill, Paint::Own(_)) || line.as_ref().is_some_and(|l| l.paint.is_some())
            })
    }

    /// The width for each unit of height.
    pub fn ratio(&self) -> f64 {
        self.view[0] / self.view[1]
    }

    /// Draws the icon as large as it fits into a box, in its middle. Once the
    /// limit for all icons is reached it draws nothing, and [`Open::check`]
    /// says so.
    pub fn draw(&self, r: Rect, ink: Color, out: &mut Vec<Item>) {
        let pieces: usize = self.shapes.iter().map(|o| o.segs.len() + 1).sum();
        let room = SHELF.with_borrow_mut(|s| {
            s.drawn = s.drawn.saturating_add(pieces);
            s.own.is_empty() || s.drawn <= s.most
        });
        if !room {
            return;
        }
        let k = (r.w / self.view[0]).min(r.h / self.view[1]);
        let c = r.center();
        let from = Point::new(c.x - self.view[0] * k / 2.0, c.y - self.view[1] * k / 2.0);
        if let Some(p) = &self.picture {
            let area = Geom::Rect {
                x: from.x,
                y: from.y,
                width: self.view[0] * k,
                height: self.view[1] * k,
                radius: 0.0,
            };
            let mut shape = Shape::new(area, None, None);
            shape.picture = Some(p.clone());
            out.push(Item::Shape(shape));
        }
        for o in self.shapes.iter() {
            let seen = |c: Color| {
                if o.opacity < 1.0 {
                    c.with_alpha(c.alpha() * o.opacity)
                } else {
                    c
                }
            };
            let segments = path::map(&o.segs, |p| Point::new(from.x + p.x * k, from.y + p.y * k));
            let fill = match o.fill {
                Paint::None => None,
                Paint::Ink => Some(seen(ink)),
                Paint::Own(c) => Some(seen(c)),
            };
            let stroke = o.line.as_ref().map(|l| Stroke {
                paint: seen(l.paint.unwrap_or(ink)),
                thickness: l.thickness * k,
                dash: l.dash.iter().map(|d| d * k).collect(),
                round: l.round,
            });
            out.push(Item::Shape(Shape::new(
                Geom::Path { segments },
                fill,
                stroke,
            )));
        }
    }
}

impl Icon {
    /// Reads the paths, or says what is wrong and in which part.
    pub(crate) fn ready(&self) -> Result<Ready, (String, String)> {
        let here = |m: &str| (String::new(), m.to_string());
        if self.view.iter().any(|v| !(0.1..=1.0e5).contains(v)) {
            return Err((
                "/view".into(),
                "the width and height of an icon are numbers from 0.1 to 100000".into(),
            ));
        }
        let one = IconShape {
            path: self.path.clone().unwrap_or_default(),
            fill: self.fill,
            stroke: self.stroke.clone(),
            ..IconShape::default()
        };
        let shapes = match (&self.path, self.shapes.as_slice()) {
            (Some(_), []) => std::slice::from_ref(&one),
            (None, shapes @ [_, ..]) if one == IconShape::default() => shapes,
            (None, []) if self.picture.is_some() && one == IconShape::default() => &[],
            (None, []) => return Err(here("an icon needs a path, shapes or a picture")),
            _ => {
                return Err(here(
                    "an icon has either a path, with fill and stroke, or shapes",
                ));
            }
        };
        if self.picture.is_some() && !shapes.is_empty() {
            return Err(here("an icon has either outlines or a picture"));
        }
        if shapes.len() > MAX_SHAPES {
            return Err(here(&format!("an icon has at most {MAX_SHAPES} shapes")));
        }
        let mut out = Vec::with_capacity(shapes.len());
        for (i, s) in shapes.iter().enumerate() {
            let at = |field: &str| {
                if self.path.is_some() {
                    format!("/{field}")
                } else {
                    format!("/shapes/{i}/{field}")
                }
            };
            let segs = path::parse(&s.path).map_err(|e| (at("path"), e))?;
            let round = s.round != Some(false);
            let line = s.stroke.as_ref().map(|s| Line {
                paint: s.paint,
                thickness: s.thickness.unwrap_or(LINE),
                dash: s.dash.clone().unwrap_or_default(),
                round,
            });
            if let Some(l) = &line
                && (!(0.0..=1.0e4).contains(&l.thickness)
                    || l.dash.len() > 16
                    || l.dash.iter().any(|d| !(0.0..=1.0e4).contains(d)))
            {
                return Err((
                    at("stroke"),
                    "the width of a line and up to 16 dashes are numbers from 0 to 10000".into(),
                ));
            }
            let fill = match (s.fill, &line) {
                (Some(c), _) => Paint::Own(c),
                (None, None) => Paint::Ink,
                (None, Some(_)) => Paint::None,
            };
            let opacity = s.opacity.unwrap_or(1.0);
            if !(0.0..=1.0).contains(&opacity) {
                return Err((at("opacity"), "an opacity is a number from 0 to 1".into()));
            }
            // What lies outside the area would cover other things.
            let [w, h] = self.view;
            let over = 0.25 * w.max(h);
            if path::flatten(&segs)
                .iter()
                .any(|p| p.x < -over || p.y < -over || p.x > w + over || p.y > h + over)
            {
                return Err((
                    at("path"),
                    format!("the outline reaches far out of the area of the icon ({w} by {h})"),
                ));
            }
            out.push(Outline {
                segs,
                fill,
                line,
                opacity,
            });
        }
        Ok(Ready {
            view: self.view,
            shapes: out.into(),
            picture: self.picture.clone(),
        })
    }
}

/// Reads one of the icons Iteru brings along.
fn built_in(drawing: &str) -> Option<Ready> {
    let mut text = String::new();
    for piece in drawing.split(';').map(str::trim) {
        let numbers: Vec<f64> = piece
            .get(1..)?
            .split_ascii_whitespace()
            .filter_map(|n| n.parse().ok())
            .collect();
        match (piece.chars().next(), numbers.as_slice()) {
            // A line without a length is not drawn everywhere.
            (Some('.'), [x, y]) => text.push_str(&format!("M{} {y}H{}", x - 0.2, x + 0.2)),
            (Some('o'), [x, y, r]) => text.push_str(&svg::ellipse(*x, *y, *r, *r)),
            (Some('b'), [x, y, w, h, r]) => text.push_str(&svg::rect(*x, *y, *w, *h, *r, *r)),
            _ => text.push_str(piece),
        }
    }
    Icon {
        path: Some(text),
        stroke: Some(StrokeParts::default()),
        ..Icon::default()
    }
    .ready()
    .ok()
}

/// The names of the icons Iteru brings along, each with its other names.
pub fn built_in_names() -> impl Iterator<Item = &'static [&'static str]> {
    set::ICONS.iter().map(|(names, _)| *names)
}

/// The name without the pack in front, in the spelling of the built-in set.
fn bare(name: &str) -> String {
    let name = name.trim();
    let name = name.rsplit([':', ' ']).next().unwrap_or(name);
    let name = name.to_ascii_lowercase().replace('-', "_");
    name.strip_prefix("fa_").unwrap_or(&name).to_string()
}

pub(crate) fn find_built_in(name: &str) -> Option<&'static str> {
    let drawing = |name: &str| {
        let name = names::OTHERS
            .iter()
            .find(|(other, _)| *other == name)
            .map_or(name, |(_, own)| own);
        set::ICONS
            .iter()
            .find(|(names, _)| names.contains(&name))
            .map(|(_, d)| *d)
    };
    let mut name = bare(name);
    if let Some(d) = drawing(&name) {
        return Some(d);
    }
    // The same icon in another style: `user-outline`, `truck-bold`.
    while let Some((head, tail)) = name.rsplit_once('_') {
        if !names::STYLES.contains(&tail) {
            return None;
        }
        name = head.to_string();
        if let Some(d) = drawing(&name) {
            return Some(d);
        }
    }
    None
}

/// The icons of the diagrams that are being drawn, the innermost last, and
/// the names that were asked for. Labels are set in many places, and all of
/// them may hold icons, so this is kept for the thread and not handed through
/// every function.
#[derive(Default)]
struct Shelf {
    own: Vec<Rc<BTreeMap<String, Ready>>>,
    pictures: Vec<BTreeMap<String, Picture>>,
    asked: BTreeMap<String, bool>,
    /// The pieces of outlines drawn so far, and how many may be.
    drawn: usize,
    most: usize,
}

thread_local! {
    static SHELF: RefCell<Shelf> = RefCell::default();
}

/// The time in which the icons of a diagram can be found.
pub(crate) struct Open(());

impl Open {
    /// Puts the icons of a diagram where its labels find them.
    pub fn new(meta: &Meta, limits: &Limits) -> Self {
        let ready = meta
            .icons
            .iter()
            .filter_map(|(name, icon)| Some((bare_key(name), icon.ready().ok()?)))
            .collect();
        SHELF.with_borrow_mut(|s| {
            if s.own.is_empty() {
                s.asked.clear();
                s.drawn = 0;
                s.most = limits.max_icon_pieces;
            }
            s.own.push(Rc::new(ready));
            s.pictures.push(meta.pictures.clone());
        });
        Self(())
    }

    /// Fails if the icons took more than they may.
    pub fn check(&self) -> Result<(), Error> {
        SHELF.with_borrow(|s| Limits::check("the number of pieces in all icons", s.drawn, s.most))
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        SHELF.with_borrow_mut(|s| {
            s.own.pop();
            s.pictures.pop();
        });
    }
}

/// The names asked for since the drawing began, and whether there was such an
/// icon.
pub(crate) fn asked() -> BTreeMap<String, bool> {
    SHELF.with_borrow_mut(|s| std::mem::take(&mut s.asked))
}

/// How the name of a caller's icon is compared: `fa:fa-car`, `fa fa-car` and
/// `fa:car` are the same.
pub(crate) fn bare_key(name: &str) -> String {
    let name = name.trim().to_ascii_lowercase().replace([' ', '_'], "-");
    match name.split_once(':') {
        Some((pack, rest)) => {
            let rest = rest.strip_prefix("fa-").unwrap_or(rest);
            format!("{pack}:{rest}")
        }
        None => match name.split_once("-fa-") {
            Some((pack, rest)) => format!("{pack}:{rest}"),
            None => name,
        },
    }
}

/// Finds an icon only among those of the diagram.
pub(crate) fn find_own(name: &str) -> Option<Ready> {
    let key = bare_key(name);
    let short = key.rsplit(':').next().unwrap_or(&key);
    SHELF.with_borrow(|s| {
        s.own
            .iter()
            .rev()
            .find_map(|icons| icons.get(&key).or_else(|| icons.get(short)))
            .cloned()
    })
}

/// The names of icons as they are compared.
pub(crate) struct Names(BTreeSet<String>);

impl Names {
    pub fn of(icons: &BTreeMap<String, Icon>) -> Self {
        Self(icons.keys().map(|name| bare_key(name)).collect())
    }

    /// Whether there is an icon with the name among these.
    pub fn has(&self, name: &str) -> bool {
        let key = bare_key(name);
        let short = key.rsplit(':').next().unwrap_or(&key);
        self.0.contains(&key) || self.0.contains(short)
    }
}

/// Whether two names mean the same icon, such as `my_icon` and `my-icon`.
pub fn same_name(a: &str, b: &str) -> bool {
    bare_key(a) == bare_key(b)
}

/// Finds a picture by its name, or reads the one that the name holds.
pub(crate) fn picture(name: &str) -> Option<Picture> {
    if name.trim_start().starts_with("data:") {
        return Picture::from_uri(name).ok();
    }
    SHELF.with_borrow_mut(|s| {
        let found = s
            .pictures
            .iter()
            .rev()
            .find_map(|p| p.get(name.trim()))
            .cloned();
        if s.asked.len() < MAX_ASKED {
            s.asked.insert(name.trim().to_string(), found.is_some());
        }
        found
    })
}

/// Finds an icon by its name: first among those of the diagram, with the
/// name of the pack and without it, then among the built-in ones.
pub(crate) fn find(name: &str) -> Option<Ready> {
    let found = find_own(name).or_else(|| find_built_in(name).and_then(built_in));
    SHELF.with_borrow_mut(|s| {
        if s.asked.len() < MAX_ASKED {
            s.asked.insert(name.trim().to_string(), found.is_some());
        }
    });
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_drawn_inside_its_square() {
        for (names, drawing) in set::ICONS {
            let ready = built_in(drawing).unwrap_or_else(|| panic!("{names:?}"));
            let mut out = Vec::new();
            ready.draw(Rect::new(0.0, 0.0, SIDE, SIDE), Color::BLACK, &mut out);
            let b = crate::scene::bounds_of(&out).expect("something is drawn");
            assert!(
                b.x >= -0.01 && b.y >= -0.01 && b.right() <= 24.01 && b.bottom() <= 24.01,
                "{names:?}: {b:?}"
            );
        }
    }

    #[test]
    fn other_names_lead_to_an_icon_and_are_needed() {
        let own: Vec<&str> = built_in_names().flatten().copied().collect();
        for (other, name) in names::OTHERS {
            assert!(own.contains(name), "{other}: {name}");
            assert!(!own.contains(other), "{other} is a name already");
            assert_eq!(
                names::OTHERS.iter().filter(|(o, _)| o == other).count(),
                1,
                "{other}"
            );
        }
    }

    #[test]
    fn the_description_of_the_format_lists_every_name() {
        // Lines are broken between the names.
        let format = include_str!("../../../../docs/JSON.md").replace('\n', " ");
        for names in built_in_names() {
            let entry = match names {
                [one] => format!("`{one}`"),
                [first, others @ ..] => format!("`{first}` ({})", others.join(", ")),
                [] => panic!("an icon without a name"),
            };
            assert!(format.contains(&entry), "{entry}");
        }
        assert!(format.contains(&format!("brings {} icons", set::ICONS.len())));
    }

    #[test]
    fn names_are_found_in_every_spelling() {
        for name in [
            "user",
            "fa:fa-user",
            "fa fa-user",
            "fas:user",
            "mdi:account",
            "mdi:account-outline",
            "fa:fa-user-large",
            "Trend-Up",
        ] {
            assert!(find(name).is_some(), "{name}");
        }
        for name in ["logos:aws-s3", "fab:fa-twitter", "", "user-of-things"] {
            assert!(find(name).is_none(), "{name}");
        }
    }

    #[test]
    fn icons_of_the_diagram_come_first_and_go_with_it() {
        let icon = Icon {
            path: Some("M0 0H9V9Z".into()),
            fill: Some(Color::BLACK),
            ..Icon::default()
        };
        let open = Open::new(
            &Meta {
                icons: BTreeMap::from([("fa:fa-user".to_string(), icon)]),
                ..Meta::default()
            },
            &Limits::default(),
        );
        assert!(find("fa fa-user").unwrap().coloured());
        assert!(!find("mdi:user").unwrap().coloured());
        assert!(find("nothing").is_none());
        drop(open);
        assert!(!find("fa:user").unwrap().coloured());
        let asked = asked();
        assert!(!asked["nothing"] && asked["mdi:user"]);
    }
}
