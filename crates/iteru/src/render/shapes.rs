//! The further outlines a flowchart node can have: those that have no
//! brackets of their own in the Mermaid notation.

use std::f64::consts::{FRAC_PI_2, PI};

use super::draw::{Look, ellipse_points, flatten, polygon, rect_points};
use super::flowchart::cylinder_ry;
use super::mindmap::{bang, cloud};
use crate::geom::{Point, Rect};
use crate::model::NodeShape as S;
use crate::scene::{Geom, Item, PathBuilder, Shape};

/// How far sheets that lie on one another are apart.
const STEP: f64 = 5.0;

/// How high the waves of a document are.
fn wave(h: f64) -> f64 {
    (h * 0.12).clamp(4.0, 12.0)
}

/// The size of a node around a text of a size.
pub fn size(shape: S, tw: f64, th: f64, pad: f64) -> (f64, f64) {
    let (w, h) = (tw + 2.0 * pad, th + 2.0 * pad);
    match shape {
        S::Hourglass | S::CrossedCircle => (30.0, 30.0),
        S::Bolt => (35.0, 55.0),
        S::Card | S::TaggedRect | S::NotchedPentagon | S::Datastore => (w, h),
        S::Brace | S::BraceRight => (w + 8.0, h),
        S::Braces => (w + 16.0, h),
        S::Delay => (w + h / 4.0, h),
        S::LyingCylinder => (w + 3.0 * cylinder_ry(h), h),
        S::LinedCylinder => (w, h + 2.0 * cylinder_ry(w) + 8.0),
        S::CurvedTrapezoid => (w + h * 0.6, h),
        S::DividedRect => (w, h + 12.0),
        S::Document | S::TaggedDocument => (w, h + 2.0 * wave(h)),
        S::LinedDocument => (w + 12.0, h + 2.0 * wave(h)),
        S::Documents => (w + 2.0 * STEP, h + 2.0 * wave(h) + 2.0 * STEP),
        S::StackedRect => (w + 2.0 * STEP, h + 2.0 * STEP),
        S::LinedRect => (w + 10.0, h),
        S::WindowPane => (w + 10.0, h + 10.0),
        S::SlopedRect => (w, h * 1.4),
        S::PaperTape => (w, h + 4.0 * wave(h)),
        S::BowRect => (w + h * 0.5, h),
        S::Cloud | S::Bang => (w * 1.25 + 16.0, h * 1.4 + 16.0),
        S::Triangle | S::FlippedTriangle => {
            let high = tw * 0.6 + th + pad;
            let wide = (tw + 10.0) / (1.0 - (th + pad * 0.5) / high).max(0.1);
            (wide, high)
        }
        _ => (w, h),
    }
}

/// Whether a node of this shape shows its text.
pub fn shows_text(shape: S) -> bool {
    !matches!(
        shape,
        S::SmallCircle
            | S::FilledCircle
            | S::FramedCircle
            | S::Fork
            | S::Hourglass
            | S::Bolt
            | S::CrossedCircle
    )
}

/// The middle of the text in a node.
pub fn text_at(shape: S, r: &Rect, text_h: f64) -> Point {
    let c = r.center();
    let (dx, dy) = match shape {
        S::Cylinder => (0.0, cylinder_ry(r.w) / 2.0),
        S::LinedCylinder => (0.0, cylinder_ry(r.w) / 2.0 + 4.0),
        S::LyingCylinder => (-cylinder_ry(r.h) / 2.0, 0.0),
        S::Delay => (-r.h / 16.0, 0.0),
        S::DividedRect => (0.0, 6.0),
        S::Document | S::TaggedDocument => (0.0, -wave(r.h) * 0.6),
        S::LinedDocument => (5.0, -wave(r.h) * 0.6),
        S::Documents => (-STEP, STEP - wave(r.h) * 0.6),
        S::StackedRect => (-STEP, STEP),
        S::LinedRect => (5.0, 0.0),
        S::WindowPane => (5.0, 5.0),
        S::SlopedRect => (0.0, r.h * 0.14),
        S::Triangle => (0.0, r.h / 2.0 - text_h / 2.0 - 5.0),
        S::FlippedTriangle => (0.0, -r.h / 2.0 + text_h / 2.0 + 5.0),
        _ => (0.0, 0.0),
    };
    Point::new(c.x + dx, c.y + dy)
}

/// A sheet with a wave at its lower edge, and at its upper one if asked.
fn sheet(r: &Rect, both: bool) -> Geom {
    let a = wave(r.h);
    let (x0, x1) = (r.x, r.right());
    let third = r.w / 3.0;
    let mut p = PathBuilder::new();
    if both {
        let y = r.y + a;
        p.move_to(x0, y);
        p.cubic_to(x0 + third, y + 3.0 * a, x1 - third, y - 3.0 * a, x1, y);
    } else {
        p.move_to(x0, r.y);
        p.line_to(x1, r.y);
    }
    let y = r.bottom() - a;
    p.line_to(x1, y);
    p.cubic_to(x1 - third, y - 3.0 * a, x0 + third, y + 3.0 * a, x0, y);
    p.close();
    p.build()
}

/// The points of half an ellipse, from `start` on.
fn half(c: Point, rx: f64, ry: f64, start: f64) -> Vec<Point> {
    (0..=16)
        .map(|i| {
            let t = start + PI * f64::from(i) / 16.0;
            Point::new(c.x + rx * t.cos(), c.y + ry * t.sin())
        })
        .collect()
}

/// A curly brace: `s` is 1 for one that opens to the right, else -1.
fn brace(x: f64, r: &Rect, s: f64) -> Geom {
    let q = 5.0f64.min(r.h / 4.0);
    let mid = r.center().y;
    let mut p = PathBuilder::new();
    p.move_to(x + s * q * 2.0, r.y);
    p.quad_to(x + s * q, r.y, x + s * q, r.y + q);
    p.line_to(x + s * q, mid - q);
    p.quad_to(x + s * q, mid, x, mid);
    p.quad_to(x + s * q, mid, x + s * q, mid + q);
    p.line_to(x + s * q, r.bottom() - q);
    p.quad_to(x + s * q, r.bottom(), x + s * q * 2.0, r.bottom());
    p.build()
}

/// Draws the outline into `out` and returns a closed shape with straight
/// sides that edges are cut at.
#[allow(clippy::too_many_lines)]
pub fn draw(shape: S, r: &Rect, look: &Look, out: &mut Vec<Item>) -> Vec<Point> {
    let c = r.center();
    let (x, y, w, h) = (r.x, r.y, r.w, r.h);
    let (right, bottom) = (r.right(), r.bottom());
    let at = Point::new;
    let line = |a: Point, b: Point, out: &mut Vec<Item>| {
        if let Some(st) = &look.stroke {
            out.push(Item::Shape(Shape::line(a, b, st.clone())));
        }
    };
    // Outlines with straight sides.
    let corners: Option<Vec<Point>> = match shape {
        S::Card => {
            let n = (h * 0.25).min(14.0);
            Some(vec![
                at(x + n, y),
                at(right, y),
                at(right, bottom),
                at(x, bottom),
                at(x, y + n),
            ])
        }
        S::NotchedPentagon => {
            let n = (h * 0.3).min(16.0);
            Some(vec![
                at(x + n, y),
                at(right - n, y),
                at(right, y + n),
                at(right, bottom),
                at(x, bottom),
                at(x, y + n),
            ])
        }
        S::SlopedRect => Some(vec![
            at(x, y + h * 0.28),
            at(right, y),
            at(right, bottom),
            at(x, bottom),
        ]),
        S::Triangle => Some(vec![at(c.x, y), at(right, bottom), at(x, bottom)]),
        S::FlippedTriangle => Some(vec![at(x, y), at(right, y), at(c.x, bottom)]),
        S::Hourglass => Some(vec![
            at(x, y),
            at(right, y),
            at(x, bottom),
            at(right, bottom),
        ]),
        S::Bolt => Some(vec![
            at(x + w * 0.62, y),
            at(x, y + h * 0.58),
            at(x + w * 0.46, y + h * 0.58),
            at(x + w * 0.34, bottom),
            at(right, y + h * 0.38),
            at(x + w * 0.52, y + h * 0.38),
        ]),
        S::DividedRect | S::LinedRect | S::WindowPane | S::TaggedRect => Some(rect_points(r)),
        _ => None,
    };
    if let Some(pts) = corners {
        out.push(look.shape(polygon(pts.clone())));
        match shape {
            S::DividedRect => line(at(x, y + 12.0), at(right, y + 12.0), out),
            S::LinedRect => line(at(x + 10.0, y), at(x + 10.0, bottom), out),
            S::WindowPane => {
                line(at(x + 10.0, y), at(x + 10.0, bottom), out);
                line(at(x, y + 10.0), at(right, y + 10.0), out);
            }
            S::TaggedRect => {
                let n = (h * 0.25).min(14.0);
                line(at(right - n, bottom), at(right, bottom - n), out);
            }
            // Edges end at the box around these two.
            S::Hourglass | S::Bolt => return rect_points(r),
            _ => {}
        }
        return pts;
    }
    match shape {
        S::CrossedCircle => {
            let rad = w.min(h) / 2.0;
            out.push(look.shape(Geom::Ellipse {
                center: c,
                rx: rad,
                ry: rad,
            }));
            let d = rad * std::f64::consts::FRAC_1_SQRT_2;
            line(at(c.x - d, c.y - d), at(c.x + d, c.y + d), out);
            line(at(c.x - d, c.y + d), at(c.x + d, c.y - d), out);
            ellipse_points(c, rad, rad)
        }
        S::Brace | S::BraceRight | S::Braces => {
            // Only the braces are drawn, on the ground the node may have.
            if shape != S::BraceRight {
                out.push(look.outline(brace(x, r, 1.0)));
            }
            if shape != S::Brace {
                out.push(look.outline(brace(right, r, -1.0)));
            }
            rect_points(r)
        }
        S::Datastore => {
            out.push(Item::Shape(Shape::rect(*r, 0.0, look.fill, None)));
            line(at(x, y), at(right, y), out);
            line(at(x, bottom), at(right, bottom), out);
            rect_points(r)
        }
        S::Cloud | S::Bang => {
            let bump = 8.0f64.min(w.min(h) / 6.0);
            let (rx, ry) = (w / 2.0 - bump, h / 2.0 - bump);
            let around = (((w + h) / 26.0) as usize).clamp(8, 60);
            let geom = if shape == S::Cloud {
                cloud(c, rx, ry, bump, around)
            } else {
                bang(c, rx, ry, bump, around)
            };
            let pts = flatten(&geom);
            out.push(look.shape(geom));
            pts
        }
        S::LyingCylinder => {
            let rx = cylinder_ry(h);
            let ry = h / 2.0;
            let mut p = PathBuilder::new();
            p.move_to(x + rx, y)
                .line_to(right - rx, y)
                .arc_to(rx, ry, false, true, right - rx, bottom)
                .line_to(x + rx, bottom)
                .arc_to(rx, ry, false, true, x + rx, y)
                .close();
            out.push(look.shape(p.build()));
            let mut lid = PathBuilder::new();
            lid.move_to(right - rx, y)
                .arc_to(rx, ry, false, false, right - rx, bottom);
            out.push(look.outline(lid.build()));
            let mut pts = half(at(right - rx, c.y), rx, ry, -FRAC_PI_2);
            pts.extend(half(at(x + rx, c.y), rx, ry, FRAC_PI_2));
            pts
        }
        S::LinedCylinder => {
            let (rx, ry) = (w / 2.0, cylinder_ry(w));
            let mut p = PathBuilder::new();
            p.move_to(x, y + ry)
                .arc_to(rx, ry, false, true, right, y + ry)
                .line_to(right, bottom - ry)
                .arc_to(rx, ry, false, true, x, bottom - ry)
                .close();
            out.push(look.shape(p.build()));
            for down in [0.0, 8.0] {
                let y = y + ry + down;
                let mut lid = PathBuilder::new();
                lid.move_to(x, y).arc_to(rx, ry, false, false, right, y);
                out.push(look.outline(lid.build()));
            }
            let mut pts = half(at(c.x, y + ry), rx, ry, PI);
            pts.extend(half(at(c.x, bottom - ry), rx, ry, 0.0));
            pts
        }
        S::Delay => {
            let rad = (h / 2.0).min(w);
            let mut p = PathBuilder::new();
            p.move_to(x, y)
                .line_to(right - rad, y)
                .arc_to(rad, h / 2.0, false, true, right - rad, bottom)
                .line_to(x, bottom)
                .close();
            out.push(look.shape(p.build()));
            let mut pts = vec![at(x, y)];
            pts.extend(half(at(right - rad, c.y), rad, h / 2.0, -FRAC_PI_2));
            pts.push(at(x, bottom));
            pts
        }
        S::CurvedTrapezoid => {
            // A screen: a point to the left, round to the right.
            let (n, rad) = (h * 0.3, h * 0.3);
            let mut p = PathBuilder::new();
            p.move_to(x, c.y)
                .line_to(x + n, y)
                .line_to(right - rad, y)
                .arc_to(rad, h / 2.0, false, true, right - rad, bottom)
                .line_to(x + n, bottom)
                .close();
            out.push(look.shape(p.build()));
            let mut pts = vec![at(x, c.y), at(x + n, y)];
            pts.extend(half(at(right - rad, c.y), rad, h / 2.0, -FRAC_PI_2));
            pts.push(at(x + n, bottom));
            pts
        }
        S::BowRect => {
            // Both sides bend to the left.
            let rx = h * 0.2;
            let mut p = PathBuilder::new();
            p.move_to(x + rx, y)
                .line_to(right, y)
                .arc_to(rx, h / 2.0, false, false, right, bottom)
                .line_to(x + rx, bottom)
                .arc_to(rx, h / 2.0, false, true, x + rx, y)
                .close();
            out.push(look.shape(p.build()));
            let mut pts = half(at(x + rx, c.y), rx, h / 2.0, FRAC_PI_2);
            // Down the right side, which bends inwards.
            pts.extend(
                half(at(right, c.y), rx, h / 2.0, FRAC_PI_2)
                    .into_iter()
                    .rev(),
            );
            pts
        }
        S::StackedRect | S::Documents => {
            let (bw, bh) = (w - 2.0 * STEP, h - 2.0 * STEP);
            for i in [2.0, 1.0, 0.0] {
                let own = Rect::new(x + i * STEP, y + (2.0 - i) * STEP, bw, bh);
                out.push(look.shape(if shape == S::Documents {
                    sheet(&own, false)
                } else {
                    polygon(rect_points(&own))
                }));
            }
            let low = if shape == S::Documents { wave(bh) } else { 0.0 };
            vec![
                at(x, y + 2.0 * STEP),
                at(x + 2.0 * STEP, y + 2.0 * STEP),
                at(x + 2.0 * STEP, y),
                at(right, y),
                at(right, bottom - 2.0 * STEP - low),
                at(right - 2.0 * STEP, bottom - 2.0 * STEP - low),
                at(right - 2.0 * STEP, bottom - low),
                at(x, bottom - low),
            ]
        }
        S::PaperTape => {
            let geom = sheet(r, true);
            let pts = flatten(&geom);
            out.push(look.shape(geom));
            pts
        }
        _ => {
            // Documents with one sheet.
            let geom = sheet(r, false);
            let pts = flatten(&geom);
            out.push(look.shape(geom));
            // The wave at a distance from the right side.
            let low = |from: f64| {
                let t = (from / w).clamp(0.0, 1.0);
                at(
                    right - from,
                    bottom - wave(h) * (1.0 - 9.0 * t * (1.0 - t) * (2.0 * t - 1.0)),
                )
            };
            if shape == S::LinedDocument {
                line(at(x + 10.0, y), low(w - 10.0), out);
            }
            if shape == S::TaggedDocument {
                let n = (h * 0.25).min(14.0);
                line(low(n), at(right, low(0.0).y - n), out);
            }
            pts
        }
    }
}
