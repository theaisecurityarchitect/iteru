//! Draws a scene as a PNG picture.
//!
//! Text is drawn from the outlines of the bundled font, so the picture looks
//! the same on every machine.

use zeno::{Cap, Command, Fill, Join, Mask, Stroke as PenStroke, Style, Vector};

use crate::error::{Error, Result};
use crate::font::{Fonts, PathSink, SLANT};
use crate::geom::{Color, Point};
use crate::limits::{Deadline, Limits};
use crate::scene::{Geom, Item, Scene, Seg, Shape, TextLine};

/// A quarter circle as one cubic curve: how far the control points are out.
const KAPPA: f64 = 0.552_284_8;

/// The farthest a point may be from the picture, in pixels. Shapes beyond
/// that are not drawn: nothing of them could be seen.
const FAR: f32 = 1.0e6;

/// The picture being drawn: straight (not premultiplied) RGBA, row by row.
struct Canvas {
    width: usize,
    height: usize,
    data: Vec<u8>,
    scale: f64,
}

/// Maps a point of the scene to pixels.
#[derive(Clone, Copy)]
struct Map {
    scale: f64,
    /// A turn about a point, as (sine, cosine, point).
    turn: Option<(f64, f64, Point)>,
}

impl Map {
    fn apply(&self, x: f64, y: f64) -> Vector {
        let (x, y) = match self.turn {
            Some((sin, cos, pivot)) => {
                let (dx, dy) = (x - pivot.x, y - pivot.y);
                (pivot.x + dx * cos - dy * sin, pivot.y + dx * sin + dy * cos)
            }
            None => (x, y),
        };
        Vector::new((x * self.scale) as f32, (y * self.scale) as f32)
    }

    fn point(&self, p: Point) -> Vector {
        self.apply(p.x, p.y)
    }
}

fn commands_of(geom: &Geom, map: &Map) -> Vec<Command> {
    let mut c = Vec::new();
    let at = |x: f64, y: f64| map.apply(x, y);
    match geom {
        Geom::Rect {
            x,
            y,
            width,
            height,
            radius,
        } => {
            let (x, y, w, h) = (*x, *y, *width, *height);
            let r = radius.min(w / 2.0).min(h / 2.0).max(0.0);
            if r <= 0.0 || r.is_nan() {
                c.push(Command::MoveTo(at(x, y)));
                c.push(Command::LineTo(at(x + w, y)));
                c.push(Command::LineTo(at(x + w, y + h)));
                c.push(Command::LineTo(at(x, y + h)));
            } else {
                let k = r * KAPPA;
                c.push(Command::MoveTo(at(x + r, y)));
                c.push(Command::LineTo(at(x + w - r, y)));
                c.push(Command::CurveTo(
                    at(x + w - r + k, y),
                    at(x + w, y + r - k),
                    at(x + w, y + r),
                ));
                c.push(Command::LineTo(at(x + w, y + h - r)));
                c.push(Command::CurveTo(
                    at(x + w, y + h - r + k),
                    at(x + w - r + k, y + h),
                    at(x + w - r, y + h),
                ));
                c.push(Command::LineTo(at(x + r, y + h)));
                c.push(Command::CurveTo(
                    at(x + r - k, y + h),
                    at(x, y + h - r + k),
                    at(x, y + h - r),
                ));
                c.push(Command::LineTo(at(x, y + r)));
                c.push(Command::CurveTo(
                    at(x, y + r - k),
                    at(x + r - k, y),
                    at(x + r, y),
                ));
            }
            c.push(Command::Close);
        }
        Geom::Ellipse { center, rx, ry } => {
            let (cx, cy, rx, ry) = (center.x, center.y, *rx, *ry);
            let (kx, ky) = (rx * KAPPA, ry * KAPPA);
            c.push(Command::MoveTo(at(cx + rx, cy)));
            c.push(Command::CurveTo(
                at(cx + rx, cy + ky),
                at(cx + kx, cy + ry),
                at(cx, cy + ry),
            ));
            c.push(Command::CurveTo(
                at(cx - kx, cy + ry),
                at(cx - rx, cy + ky),
                at(cx - rx, cy),
            ));
            c.push(Command::CurveTo(
                at(cx - rx, cy - ky),
                at(cx - kx, cy - ry),
                at(cx, cy - ry),
            ));
            c.push(Command::CurveTo(
                at(cx + kx, cy - ry),
                at(cx + rx, cy - ky),
                at(cx + rx, cy),
            ));
            c.push(Command::Close);
        }
        Geom::Line { from, to } => {
            c.push(Command::MoveTo(map.point(*from)));
            c.push(Command::LineTo(map.point(*to)));
        }
        Geom::Polygon { points } | Geom::Polyline { points } => {
            for (i, p) in points.iter().enumerate() {
                c.push(if i == 0 {
                    Command::MoveTo(map.point(*p))
                } else {
                    Command::LineTo(map.point(*p))
                });
            }
            if matches!(geom, Geom::Polygon { .. }) && !c.is_empty() {
                c.push(Command::Close);
            }
        }
        Geom::Path { segments } => {
            // A path has to start with a move.
            let mut started = false;
            for s in segments {
                match s {
                    Seg::Move(p) => {
                        c.push(Command::MoveTo(map.point(*p)));
                        started = true;
                    }
                    _ if !started => {}
                    Seg::Line(p) => c.push(Command::LineTo(map.point(*p))),
                    Seg::Quad(a, p) => c.push(Command::QuadTo(map.point(*a), map.point(*p))),
                    Seg::Cubic(a, b, p) => c.push(Command::CurveTo(
                        map.point(*a),
                        map.point(*b),
                        map.point(*p),
                    )),
                    Seg::Close => c.push(Command::Close),
                }
            }
        }
    }
    c
}

/// The box around all points of a path, control points included, or nothing
/// if the path is empty or has a point that is not a number or is too far out.
fn bounds_of(commands: &[Command]) -> Option<(f32, f32, f32, f32)> {
    let mut b: Option<(f32, f32, f32, f32)> = None;
    let mut ok = true;
    let mut add = |p: &Vector| {
        if !(p.x.is_finite() && p.y.is_finite()) || p.x.abs() > FAR || p.y.abs() > FAR {
            ok = false;
        }
        b = Some(match b {
            None => (p.x, p.y, p.x, p.y),
            Some((x0, y0, x1, y1)) => (x0.min(p.x), y0.min(p.y), x1.max(p.x), y1.max(p.y)),
        });
    };
    for c in commands {
        match c {
            Command::MoveTo(p) | Command::LineTo(p) => add(p),
            Command::QuadTo(a, p) => {
                add(a);
                add(p);
            }
            Command::CurveTo(a, b, p) => {
                add(a);
                add(b);
                add(p);
            }
            Command::Close => {}
        }
    }
    if ok { b } else { None }
}

impl Canvas {
    /// Paints a path in one colour. `grow` is how far the paint may reach
    /// beyond the points of the path (half the pen width, more at corners).
    fn paint(&mut self, commands: &[Command], style: Style<'_>, grow: f32, color: Color) {
        if color.a == 0 {
            return;
        }
        let Some((x0, y0, x1, y1)) = bounds_of(commands) else {
            return;
        };
        let (x0, y0, x1, y1) = (x0 - grow, y0 - grow, x1 + grow, y1 + grow);
        let (cw, ch) = (self.width as f32, self.height as f32);
        if x1 < 0.0 || y1 < 0.0 || x0 > cw || y0 > ch {
            return;
        }
        let mut mask = Mask::new(commands);
        mask.style(style);
        // A shape that sticks out of the picture is drawn at the size of the
        // picture, so that it cannot ask for more memory than the picture.
        let inside = x0 >= -2.0 && y0 >= -2.0 && x1 <= cw + 2.0 && y1 <= ch + 2.0;
        if !inside {
            mask.size(self.width as u32, self.height as u32);
        }
        let (alpha, place) = mask.render();
        let (mw, mh) = (place.width as usize, place.height as usize);
        if mw == 0 || mh == 0 || alpha.len() < mw * mh {
            return;
        }
        for row in 0..mh {
            let y = i64::from(place.top) + row as i64;
            if y < 0 || y >= self.height as i64 {
                continue;
            }
            let line = &alpha[row * mw..(row + 1) * mw];
            for (col, cover) in line.iter().enumerate() {
                if *cover == 0 {
                    continue;
                }
                let x = i64::from(place.left) + col as i64;
                if x < 0 || x >= self.width as i64 {
                    continue;
                }
                let i = (y as usize * self.width + x as usize) * 4;
                blend(&mut self.data[i..i + 4], color, *cover);
            }
        }
    }

    fn shape(&mut self, s: &Shape) {
        let map = Map {
            scale: self.scale,
            turn: None,
        };
        let commands = commands_of(&s.geom, &map);
        let open = matches!(s.geom, Geom::Line { .. });
        if let (Some(fill), false) = (s.fill, open) {
            self.paint(&commands, Style::Fill(Fill::NonZero), 1.0, fill);
        }
        if let Some(st) = &s.stroke
            && st.thickness.is_finite()
            && st.thickness > 0.0
        {
            let width = ((st.thickness * self.scale) as f32).min(10_000.0);
            let mut pen = PenStroke::new(width);
            if st.round {
                pen.cap(Cap::Round);
                pen.join(Join::Round);
            }
            let mut dash: Vec<f32> = Vec::new();
            if st.dash.len() >= 2
                && st.dash.len() <= 64
                && st.dash.iter().all(|d| d.is_finite() && *d >= 0.0)
                && st.dash.iter().sum::<f64>() * self.scale >= 0.5
            {
                dash = st.dash.iter().map(|v| (*v * self.scale) as f32).collect();
                if dash.len() % 2 == 1 {
                    dash.extend_from_within(..);
                }
            }
            if !dash.is_empty() {
                pen.dash(&dash, 0.0);
            }
            // A mitred corner reaches out up to the mitre limit of 4 half widths.
            self.paint(&commands, Style::Stroke(pen), width * 2.0 + 1.0, st.paint);
        }
    }

    fn text(&mut self, t: &TextLine) {
        if !(t.size.is_finite() && t.size > 0.0 && t.x.is_finite() && t.y.is_finite()) {
            return;
        }
        let fonts = Fonts::get();
        let turn = (t.rotate != 0.0 && t.rotate.is_finite()).then(|| {
            let (sin, cos) = t.rotate.to_radians().sin_cos();
            (sin, cos, Point::new(t.x, t.y))
        });
        let map = Map {
            scale: self.scale,
            turn,
        };
        let mut x = t.left();
        for run in &t.runs {
            let (placed, width) = fonts.place(&run.text, t.size, run.bold);
            let mut sink = GlyphSink {
                commands: Vec::new(),
                map,
                scale: t.size / fonts.units_per_em(run.bold),
                dx: 0.0,
                dy: 0.0,
                slant: if run.italic { SLANT } else { 0.0 },
            };
            for p in &placed {
                let Some(g) = p.glyph else { continue };
                sink.dx = x + p.x;
                sink.dy = t.y - p.y;
                fonts.outline(g, run.bold, &mut sink);
            }
            self.paint(&sink.commands, Style::Fill(Fill::NonZero), 1.0, run.color);
            let th = (t.size / 16.0).max(0.5);
            let mut bar = |y: f64| {
                let c = [
                    Command::MoveTo(map.apply(x, y - th / 2.0)),
                    Command::LineTo(map.apply(x + width, y - th / 2.0)),
                    Command::LineTo(map.apply(x + width, y + th / 2.0)),
                    Command::LineTo(map.apply(x, y + th / 2.0)),
                    Command::Close,
                ];
                self.paint(&c, Style::Fill(Fill::NonZero), 1.0, run.color);
            };
            if run.underline {
                bar(t.y + t.size * 0.12);
            }
            if run.strike {
                bar(t.y - t.size * 0.28);
            }
            x += width;
        }
    }

    fn items(&mut self, items: &[Item], depth: usize, deadline: &Deadline) -> Result<()> {
        if depth > 64 {
            return Ok(());
        }
        for item in items {
            deadline.check()?;
            match item {
                Item::Group(g) => self.items(&g.items, depth + 1, deadline)?,
                Item::Shape(s) => self.shape(s),
                Item::Text(t) => self.text(t),
            }
        }
        Ok(())
    }
}

/// Puts `color`, thinned by `cover`, over one pixel.
fn blend(px: &mut [u8], color: Color, cover: u8) {
    const ONE: u32 = 255 * 255;
    // The alpha of the new paint, in 0..=ONE.
    let sa = u32::from(color.a) * u32::from(cover);
    if sa == 0 {
        return;
    }
    let da = u32::from(px[3]) * 255;
    // The alpha of what was there, as seen through the new paint.
    let rest = da * (ONE - sa) / ONE;
    let out = sa + rest;
    let src = [color.r, color.g, color.b];
    for i in 0..3 {
        let v = (u32::from(src[i]) * sa + u32::from(px[i]) * rest + out / 2) / out;
        px[i] = v.min(255) as u8;
    }
    px[3] = ((out + 127) / 255).min(255) as u8;
}

struct GlyphSink {
    commands: Vec<Command>,
    map: Map,
    scale: f64,
    dx: f64,
    dy: f64,
    slant: f64,
}

impl GlyphSink {
    fn at(&self, x: f32, y: f32) -> Vector {
        let (x, y) = (f64::from(x), f64::from(y));
        self.map.apply(
            self.dx + (x + y * self.slant) * self.scale,
            self.dy - y * self.scale,
        )
    }
}

impl PathSink for GlyphSink {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.at(x, y);
        self.commands.push(Command::MoveTo(p));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.at(x, y);
        self.commands.push(Command::LineTo(p));
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        let (a, p) = (self.at(cx0, cy0), self.at(x, y));
        self.commands.push(Command::QuadTo(a, p));
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let (a, b, p) = (self.at(cx0, cy0), self.at(cx1, cy1), self.at(x, y));
        self.commands.push(Command::CurveTo(a, b, p));
    }
    fn close(&mut self) {
        self.commands.push(Command::Close);
    }
}

/// The scene as a PNG file. `scale` is the number of pixels per scene unit;
/// 2 gives a sharp picture on dense screens and in print.
pub fn to_png(scene: &Scene, scale: f64, limits: &Limits) -> Result<Vec<u8>> {
    if !scale.is_finite() || scale <= 0.0 {
        return Err(Error::Output("the scale must be a positive number".into()));
    }
    let w = (scene.width * scale).ceil();
    let h = (scene.height * scale).ceil();
    if !(w.is_finite() && h.is_finite()) || w < 1.0 || h < 1.0 {
        return Err(Error::Output("the picture has no size".into()));
    }
    if w > limits.max_dimension || h > limits.max_dimension {
        return Err(Error::limit(
            "the width and height of a PNG in pixels",
            limits.max_dimension,
        ));
    }
    if (w * h) as u64 > limits.max_pixels {
        return Err(Error::limit(
            "the number of pixels of a PNG",
            limits.max_pixels,
        ));
    }
    let (width, height) = (w as usize, h as usize);
    let mut canvas = Canvas {
        width,
        height,
        data: vec![0; width * height * 4],
        scale,
    };
    if let Some(bg) = scene.background
        && bg.a > 0
    {
        for px in canvas.data.as_chunks_mut::<4>().0 {
            *px = [bg.r, bg.g, bg.b, bg.a];
        }
    }
    let deadline = Deadline::start(limits.max_time);
    canvas.items(&scene.items, 0, &deadline)?;

    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let fail = |e: png::EncodingError| Error::Output(e.to_string());
    let mut writer = encoder.write_header().map_err(fail)?;
    writer.write_image_data(&canvas.data).map_err(fail)?;
    writer.finish().map_err(fail)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blending_is_plain_paint_over() {
        // Opaque paint replaces what was there.
        let mut px = [10, 20, 30, 255];
        blend(&mut px, Color::rgb(200, 100, 0), 255);
        assert_eq!(px, [200, 100, 0, 255]);
        // Half cover on white lands in the middle.
        let mut px = [255, 255, 255, 255];
        blend(&mut px, Color::rgb(0, 0, 0), 128);
        assert!((126..=128).contains(&px[0]), "{px:?}");
        assert_eq!(px[3], 255);
        // On an empty pixel the colour is kept and only the alpha is thin.
        let mut px = [0, 0, 0, 0];
        blend(&mut px, Color::rgb(200, 100, 0), 128);
        assert_eq!(px, [200, 100, 0, 128]);
    }
}
