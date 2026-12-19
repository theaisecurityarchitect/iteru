//! Nodes that show an icon or a picture, with their text under or over it.

use super::draw::{Look, fitted, rect_points};
use crate::geom::{Point, Rect};
use crate::icons::{self, Ready};
use crate::model::{IconForm, LabelPosition, Node};
use crate::picture::Picture;
use crate::scene::{Anchor, Geom, Item, Shape, Stroke};
use crate::text::TextBlock;

/// How high an icon is, unless the node says so.
const ICON: f64 = 48.0;
/// The longest side of a picture, unless the node says so.
const PICTURE: f64 = 300.0;
/// Room between an icon and the frame around it.
const PAD: f64 = 12.0;
/// Room between the figure and its text.
const GAP: f64 = 6.0;

enum What {
    Icon(Ready),
    Picture(Picture),
    /// A name that stands for nothing.
    Missing(String),
}

/// What a node shows instead of an outline with text in it.
pub(super) struct Figure {
    what: What,
    form: IconForm,
    over: bool,
    /// The icon or picture itself.
    inner: (f64, f64),
    /// With its frame.
    outer: (f64, f64),
}

/// The end of a name, to be shown for what is missing.
fn tail(name: &str) -> String {
    if name.starts_with("data:") {
        return "picture".into();
    }
    let name = name.trim_end_matches('/');
    let end = name.rsplit([':', '/']).next().unwrap_or(name);
    end.chars()
        .take(60)
        .collect::<String>()
        .replace(['-', '_'], " ")
}

/// The shortest closed line around points.
fn convex(mut points: Vec<Point>) -> Vec<Point> {
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let half = |points: &mut dyn Iterator<Item = Point>| {
        let mut out: Vec<Point> = Vec::new();
        for p in points {
            while let [.., a, b] = out[..]
                && (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x) <= 0.0
            {
                out.pop();
            }
            out.push(p);
        }
        out.pop();
        out
    };
    let mut out = half(&mut points.iter().copied());
    out.extend(half(&mut points.iter().rev().copied()));
    out
}

impl Figure {
    /// The figure of a node, if it has one.
    pub fn of(node: &Node) -> Option<Self> {
        let (what, inner) = if let Some(name) = &node.picture {
            let what = icons::picture(name);
            let natural = what
                .as_ref()
                .map(|p| (f64::from(p.width()), f64::from(p.height())));
            let (w, h) = natural.unwrap_or((90.0, 60.0));
            let size = match (node.picture_width, node.picture_height) {
                (Some(a), Some(b)) if node.keep_ratio => {
                    let k = (a / w).min(b / h);
                    (w * k, h * k)
                }
                (Some(a), Some(b)) => (a, b),
                (Some(a), None) => (a, h * a / w),
                (None, Some(b)) => (w * b / h, b),
                (None, None) => {
                    let k = (PICTURE / w.max(h)).min(1.0);
                    (w * k, h * k)
                }
            };
            let what = what.map_or_else(|| What::Missing(tail(name)), What::Picture);
            // A very long and thin one still fits into a picture.
            (what, (size.0.clamp(1.0, 4000.0), size.1.clamp(1.0, 4000.0)))
        } else {
            let name = node.icon.as_ref()?;
            let high = node.icon_size.unwrap_or(ICON);
            match icons::find(name) {
                Some(icon) => {
                    let wide = (high * icon.ratio()).clamp(1.0, 8.0 * high);
                    (What::Icon(icon), (wide, high))
                }
                None => (What::Missing(tail(name)), (high, high)),
            }
        };
        let form = if node.picture.is_some() {
            IconForm::None
        } else {
            node.icon_form
        };
        let outer = match form {
            IconForm::None => inner,
            IconForm::Square | IconForm::Rounded => {
                let side = inner.0.max(inner.1) + 2.0 * PAD;
                (side, side)
            }
            IconForm::Circle => {
                let side = inner.0.hypot(inner.1) + PAD;
                (side, side)
            }
        };
        Some(Self {
            what,
            form,
            over: node.label_position == LabelPosition::Top,
            inner,
            outer,
        })
    }

    /// The size of the node with its text.
    pub fn size(&self, text: &TextBlock) -> (f64, f64) {
        if text.is_empty() {
            return self.outer;
        }
        (
            self.outer.0.max(text.width),
            self.outer.1 + GAP + text.height,
        )
    }

    /// Draws the figure and its text into `r`. Returns the outline around
    /// both, at which edges end.
    pub fn draw(&self, r: &Rect, look: &Look, text: &TextBlock, out: &mut Vec<Item>) -> Vec<Point> {
        let (w, h) = self.outer;
        let room = if text.is_empty() {
            0.0
        } else {
            text.height + GAP
        };
        let top = r.center().y - (h + room) / 2.0;
        let (figure_top, text_top) = if self.over {
            (top + room, top)
        } else {
            (top, top + h + GAP)
        };
        let c = Point::new(r.center().x, figure_top + h / 2.0);
        let frame = Rect::centered(c, w, h);
        let geom = match self.form {
            IconForm::None => None,
            IconForm::Circle => Some(Geom::Ellipse {
                center: c,
                rx: w / 2.0,
                ry: h / 2.0,
            }),
            IconForm::Square | IconForm::Rounded => {
                let radius = if self.form == IconForm::Rounded {
                    10.0
                } else {
                    0.0
                };
                Some(Shape::rect(frame, radius, None, None).geom)
            }
        };
        if let Some(geom) = geom {
            out.push(Item::Shape(Shape::new(
                geom,
                look.fill,
                look.stroke.clone(),
            )));
        }
        let inner = Rect::centered(c, self.inner.0, self.inner.1);
        // An icon has the colour of the lines, and that of the text if there
        // are none.
        let ink = look.stroke.as_ref().map_or(look.text, |s| s.paint);
        match &self.what {
            What::Icon(icon) => icon.draw(inner, ink, out),
            What::Picture(p) => {
                let mut shape = Shape::rect(inner, 0.0, None, None);
                shape.picture = Some(p.clone());
                out.push(Item::Shape(shape));
            }
            What::Missing(name) => {
                let line = Stroke::new(ink, 1.0).dashed(&[3.0, 3.0]);
                out.push(Item::Shape(Shape::rect(inner, 3.0, None, Some(line))));
                fitted(
                    name,
                    look.size * 0.75,
                    look.text,
                    inner.w - 6.0,
                    inner.h - 6.0,
                )
                .draw_centered(out, c);
            }
        }
        text.draw(out, Point::new(c.x, text_top), Anchor::Middle);
        let mut points = if self.form == IconForm::Circle {
            (0..32)
                .map(|i| {
                    let (s, k) = (f64::from(i) * std::f64::consts::TAU / 32.0).sin_cos();
                    Point::new(c.x + k * w / 2.0, c.y + s * h / 2.0)
                })
                .collect()
        } else {
            rect_points(&frame)
        };
        if !text.is_empty() {
            points.extend(rect_points(&Rect::new(
                c.x - text.width / 2.0,
                text_top,
                text.width,
                text.height,
            )));
        }
        convex(points)
    }
}
