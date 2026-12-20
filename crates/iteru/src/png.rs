//! Draws a scene as a PNG picture.
//!
//! Text is drawn from the outlines of the bundled font, so the picture looks
//! the same on every machine.

use std::collections::HashMap;
use std::rc::Rc;

use zeno::{Cap, Command, Fill, Join, Stroke as PenStroke, Style, Vector};

use crate::error::{Error, Result};
use crate::font::{Bitmap, Fonts, PathSink, SLANT};
use crate::geom::{Color, Point};
use crate::limits::{Deadline, Limits};
use crate::paint::{Cover, MAX_PATH_POINTS, MAX_PEN, MAX_SIDE, Matrix, Pixels, Sheet, cover};
use crate::picture::Picture;
use crate::scene::{Geom, Item, Scene, Seg, Shape, TextLine};

/// A quarter circle as one cubic curve: how far the control points are out.
const KAPPA: f64 = 0.552_284_8;

/// A solid line of more straight pieces than twice this is drawn in parts
/// of this many.
const LINE_PART: usize = 1024;

/// The picture being drawn: straight (not premultiplied) RGBA, row by row.
struct Canvas {
    width: usize,
    height: usize,
    data: Vec<u8>,
    scale: f64,
    /// The most pixels of a picture in the scene.
    max_pixels: u64,
    /// Pictures that were read, by their place in memory and how many pixels
    /// in a row were made one.
    read: HashMap<(usize, usize), Rc<Pixels>>,
}

/// The side of the pieces a picture in a font is drawn in.
const TILE: f64 = 512.0;
/// The longest side a painted glyph is worked out with, in pixels.
const LARGEST: f64 = 1536.0;
/// The most pixels of one picture in a font.
const MAX_GLYPH_PIXELS: u64 = 4 << 20;
/// How many bytes of pictures are kept for the next time they are shown.
const KEPT: usize = 128 << 20;

/// Whether a picture has no more pixels than are allowed.
pub(crate) fn check_pixels(p: &Picture, most: u64) -> Result<()> {
    if u64::from(p.width()) * u64::from(p.height()) > most {
        return Err(Error::limit(
            "the number of pixels of a picture in a diagram",
            most,
        ));
    }
    Ok(())
}

/// The pixels of a picture, or why there are none.
pub(crate) fn read_picture(p: &Picture, max_pixels: u64) -> Result<Vec<u8>> {
    check_pixels(p, max_pixels)?;
    p.pixels(max_pixels).ok_or_else(|| {
        Error::Output(format!(
            "a picture of {} by {} pixels cannot be read: its file is damaged",
            p.width(),
            p.height()
        ))
    })
}

/// Makes `by` times `by` pixels one.
pub(crate) fn reduce(from: &Pixels, by: usize) -> Pixels {
    let width = from.width.div_ceil(by);
    let row = from.width * 4;
    let mut data = Vec::new();
    for rows in from.data.chunks(row * by) {
        let mut sums = vec![[0u64; 5]; width];
        for line in rows.chunks_exact(row) {
            for (x, px) in line.as_chunks::<4>().0.iter().enumerate() {
                let sum = &mut sums[x / by];
                let a = u64::from(px[3]);
                for c in 0..3 {
                    sum[c] += u64::from(px[c]) * a;
                }
                sum[3] += a;
                sum[4] += 1;
            }
        }
        for s in sums {
            let a = s[3].max(1);
            let part = |v: u64| ((v + a / 2) / a).min(255) as u8;
            let count = s[4].max(1);
            let cover = ((s[3] + count / 2) / count) as u8;
            data.extend_from_slice(&[part(s[0]), part(s[1]), part(s[2]), cover]);
        }
    }
    Pixels { width, data }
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
        // Far beyond any picture, but still a number an f32 can hold: a
        // shape that reaches that far is cut at the edge, not dropped.
        let far = |v: f64| v.clamp(-1.0e9, 1.0e9) as f32;
        Vector::new(far(x * self.scale), far(y * self.scale))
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

impl Canvas {
    /// How much of each pixel a path covers; see [`cover`].
    fn cover(&self, commands: &mut [Command], style: Style<'_>, grow: f32) -> Option<Cover> {
        cover((self.width, self.height), commands, style, grow)
    }

    /// Lays a sheet of coverage onto the picture in one colour.
    fn lay(&mut self, sheet: &Cover, color: Color) {
        let Cover {
            ref alpha,
            left,
            top,
            width: mw,
            height: mh,
        } = *sheet;
        for row in 0..mh {
            let y = top + row as i64;
            if y < 0 || y >= self.height as i64 {
                continue;
            }
            let line = &alpha[row * mw..(row + 1) * mw];
            for (col, cover) in line.iter().enumerate() {
                if *cover == 0 {
                    continue;
                }
                let x = left + col as i64;
                if x < 0 || x >= self.width as i64 {
                    continue;
                }
                let i = (y as usize * self.width + x as usize) * 4;
                blend(&mut self.data[i..i + 4], color, *cover);
            }
        }
    }

    /// Paints a path in one colour.
    fn paint(&mut self, commands: &mut [Command], style: Style<'_>, grow: f32, color: Color) {
        if color.a == 0 {
            return;
        }
        if let Some(sheet) = self.cover(commands, style, grow) {
            self.lay(&sheet, color);
        }
    }

    /// Draws a long line of straight pieces a part at a time, so that the
    /// clock can be asked in between. The parts are gathered on one sheet
    /// and laid onto the picture together: where they overlap, a colour one
    /// can see through is still painted once.
    fn long_line(
        &mut self,
        commands: &[Command],
        pen: &dyn Fn() -> PenStroke<'static>,
        grow: f32,
        color: Color,
        deadline: &Deadline,
    ) -> Result<()> {
        if color.a == 0 || commands.len() > MAX_PATH_POINTS {
            return Ok(());
        }
        let (w, h) = (self.width, self.height);
        let mut sheet: Vec<u8> = Vec::new();
        let mut start = 0;
        while start + 1 < commands.len() {
            deadline.check()?;
            let end = (start + LINE_PART).min(commands.len());
            let mut part: Vec<Command> = commands[start..end].to_vec();
            if let Command::LineTo(p) = part[0] {
                part[0] = Command::MoveTo(p);
            }
            if let Some(c) = self.cover(&mut part, Style::Stroke(pen()), grow) {
                let (mw, mh) = (c.width, c.height);
                if sheet.is_empty() {
                    sheet = vec![0; w * h];
                }
                for row in 0..mh {
                    let y = c.top + row as i64;
                    if y < 0 || y >= h as i64 {
                        continue;
                    }
                    for col in 0..mw {
                        let x = c.left + col as i64;
                        if x < 0 || x >= w as i64 {
                            continue;
                        }
                        let at = y as usize * w + x as usize;
                        sheet[at] = sheet[at].max(c.alpha[row * mw + col]);
                    }
                }
            }
            if end == commands.len() {
                break;
            }
            // The next part begins one piece back, so that the corner
            // between two parts is drawn as a corner.
            start = end - 2;
        }
        if !sheet.is_empty() {
            let sheet = Cover {
                alpha: sheet,
                left: 0,
                top: 0,
                width: w,
                height: h,
            };
            self.lay(&sheet, color);
        }
        Ok(())
    }

    fn shape(&mut self, s: &Shape, deadline: &Deadline) -> Result<()> {
        let map = Map {
            scale: self.scale,
            turn: None,
        };
        let mut commands = commands_of(&s.geom, &map);
        let open = matches!(s.geom, Geom::Line { .. });
        if let (Some(fill), false) = (s.fill, open) {
            self.paint(&mut commands.clone(), Style::Fill(Fill::NonZero), 1.0, fill);
        }
        if let Some(st) = &s.stroke
            && st.thickness.is_finite()
            && st.thickness > 0.0
        {
            let width = ((st.thickness * self.scale) as f32).min(MAX_PEN);
            // A pattern shorter than half a pixel would show as a grey line
            // at best; it is drawn solid.
            let mut dash: Vec<f32> = Vec::new();
            let pattern = st.pattern();
            if pattern.iter().sum::<f64>() * self.scale >= 0.5 {
                dash = pattern.iter().map(|v| (*v * self.scale) as f32).collect();
            }
            let round = st.round;
            let solid = || {
                let mut pen = PenStroke::new(width);
                if round {
                    pen.cap(Cap::Round);
                    pen.join(Join::Round);
                }
                pen
            };
            // A mitred corner reaches out up to the mitre limit of 4 half widths.
            let grow = width * 2.0 + 1.0;
            let straight = commands
                .iter()
                .all(|c| matches!(c, Command::MoveTo(_) | Command::LineTo(_)));
            if dash.is_empty() && straight && commands.len() > 2 * LINE_PART {
                self.long_line(&commands, &solid, grow, st.paint, deadline)?;
            } else {
                let mut pen = solid();
                if !dash.is_empty() {
                    pen.dash(&dash, 0.0);
                }
                self.paint(&mut commands, Style::Stroke(pen), grow, st.paint);
            }
        }
        Ok(())
    }

    /// The pixels of a picture, made coarser by a whole number.
    fn pixels(&mut self, p: &Picture, by: usize) -> Result<Rc<Pixels>> {
        let most = self.max_pixels;
        self.kept(p.data(), by, || {
            let data = read_picture(p, most)?;
            Ok(Pixels {
                width: p.width() as usize,
                data,
            })
        })
    }

    /// The pixels of a file read before, or else those that `read` gives.
    fn kept(
        &mut self,
        file: &[u8],
        by: usize,
        read: impl FnOnce() -> Result<Pixels>,
    ) -> Result<Rc<Pixels>> {
        let file_at = file.as_ptr() as usize;
        if let Some(known) = self.read.get(&(file_at, by)) {
            return Ok(known.clone());
        }
        let made = if by > 1 {
            reduce(&*self.kept(file, 1, read)?, by)
        } else {
            read()?
        };
        let held: usize = self.read.values().map(|p| p.data.len()).sum();
        if held + made.data.len() > KEPT {
            self.read.clear();
        }
        let made = Rc::new(made);
        self.read.insert((file_at, by), made.clone());
        Ok(made)
    }

    /// Draws a picture into the box of an outline.
    fn picture(&mut self, s: &Shape, p: &Picture) -> Result<()> {
        let Some(r) = s.geom.bounds() else {
            return Ok(());
        };
        let k = self.scale;
        let (left, top) = (r.x * k, r.y * k);
        let (wide, high) = (r.w * k, r.h * k);
        if !(wide >= 0.5 && high >= 0.5 && left.is_finite() && top.is_finite()) {
            return Ok(());
        }
        let (full_w, full_h) = (f64::from(p.width()), f64::from(p.height()));
        // Much too large pictures are made smaller once and not each time.
        let by = ((full_w / wide).min(full_h / high) / 2.0).floor().max(1.0) as usize;
        let pixels = self.pixels(p, by)?;
        let pw = pixels.width;
        let (count_w, count_h) = (full_w / by as f64, full_h / by as f64);
        // Which pixels of the file one pixel of the result covers, with the
        // share of each: at least two, so that a picture made larger is soft.
        let spans =
            |from: f64, size: f64, count: f64, end: usize| -> Vec<(usize, Vec<(usize, f32)>)> {
                let first = from.floor().max(0.0) as usize;
                let last = ((from + size).ceil().max(0.0) as usize).min(end);
                let step = count / size;
                let reach = step.max(1.0);
                (first..last)
                    .map(|i| {
                        let mid = ((i as f64 + 0.5 - from) * step).clamp(0.0, count);
                        let (lo, hi) = (mid - reach / 2.0, mid + reach / 2.0);
                        let shares = (lo.floor() as i64..hi.ceil() as i64)
                            .map(|j| {
                                let cover = (hi.min(j as f64 + 1.0) - lo.max(j as f64)).max(0.0);
                                let j = j.clamp(0, count.ceil() as i64 - 1) as usize;
                                (j, (cover / reach) as f32)
                            })
                            .collect();
                        (i, shares)
                    })
                    .collect()
            };
        let columns = spans(left, wide, count_w, self.width);
        for (y, rows) in spans(top, high, count_h, self.height) {
            // The rows together first, then the columns.
            let mut line = vec![[0.0f32; 4]; pw];
            for (row, share) in rows {
                let source = &pixels.data[row * pw * 4..(row + 1) * pw * 4];
                for (sum, px) in line.iter_mut().zip(source.as_chunks::<4>().0) {
                    let a = f32::from(px[3]) * share;
                    for c in 0..3 {
                        sum[c] += f32::from(px[c]) * a;
                    }
                    sum[3] += a;
                }
            }
            for (x, shares) in &columns {
                let mut sum = [0.0f32; 4];
                for (column, share) in shares {
                    for c in 0..4 {
                        sum[c] += line[*column][c] * share;
                    }
                }
                let a = sum[3];
                if a < 0.5 {
                    continue;
                }
                let part = |v: f32| (v / a).round().clamp(0.0, 255.0) as u8;
                let color = Color {
                    r: part(sum[0]),
                    g: part(sum[1]),
                    b: part(sum[2]),
                    a: a.round().clamp(0.0, 255.0) as u8,
                };
                let i = (y * self.width + x) * 4;
                blend(&mut self.data[i..i + 4], color, 255);
            }
        }
        Ok(())
    }

    /// Draws a glyph with colours of its own. Returns whether it has any.
    fn coloured(
        &mut self,
        fonts: &Fonts,
        font: usize,
        glyph: u32,
        place: Place,
        ink: Color,
        deadline: &Deadline,
    ) -> Result<bool> {
        let em = place.scale * self.scale * fonts.units_of(font);
        let Some(found) = fonts.coloured(font, glyph, em, ink) else {
            return Ok(false);
        };
        let matrix = place.matrix(found.slants());
        let [x0, y0, x1, y1] = matrix.around(found.bounds());
        if ![x0, y0, x1, y1].iter().all(|v| v.is_finite()) {
            return Ok(false);
        }
        // Nothing of it is seen, such as of a space.
        let (w, h) = (self.width as f64, self.height as f64);
        if x1 <= 0.0 || y1 <= 0.0 || x0 >= w || y0 >= h || x1 <= x0 || y1 <= y0 {
            return Ok(true);
        }
        let (pixels, place) = match found.image() {
            None => {
                // Painted as a whole, as outlines that are cut lose their
                // slope; a very large one is painted smaller and enlarged.
                let part = (LARGEST / (x1 - x0).max(y1 - y0)).min(1.0);
                let (left, top) = ((x0 * part).floor() - 1.0, (y0 * part).floor() - 1.0);
                let side = |end: f64, start: f64| ((end * part).ceil() + 1.0 - start) as usize;
                let mut sheet = Sheet::new(side(x1, left), side(y1, top), deadline);
                let to_sheet = Matrix::moved(-left, -top).then(Matrix::scaled(part, part));
                found.paint(&mut sheet, to_sheet.then(matrix));
                let pixels = sheet.finish()?;
                if part >= 1.0 {
                    self.put(&pixels, left as i64, top as i64);
                    return Ok(true);
                }
                let back = Matrix::scaled(1.0 / part, 1.0 / part).then(Matrix::moved(left, top));
                (Rc::new(pixels), back)
            }
            Some(Bitmap::Ready(pixels)) => (Rc::new(pixels), matrix.then(found.image_place())),
            Some(Bitmap::File(file)) => {
                // A damaged picture in a font leaves a gap, as a glyph
                // without an outline does.
                let Ok(p) = Picture::new(file) else {
                    return Ok(true);
                };
                let most = self.max_pixels.min(MAX_GLYPH_PIXELS);
                let side = f64::from(p.width().max(p.height()));
                let by = (side / (x1 - x0).max(y1 - y0).max(1.0)).floor().max(1.0) as usize;
                let read = || {
                    let data = read_picture(&p, most)?;
                    Ok(Pixels {
                        width: p.width() as usize,
                        data,
                    })
                };
                let Ok(pixels) = self.kept(file, by, read) else {
                    return Ok(true);
                };
                let by = by as f64;
                let place = matrix.then(found.image_place());
                (pixels, place.then(Matrix::scaled(by, by)))
            }
        };
        // Only what can be seen, in pieces: it may be very large.
        let (left, right) = ((x0 - 1.0).floor().max(0.0), (x1 + 1.0).ceil().min(w));
        let (top, bottom) = ((y0 - 1.0).floor().max(0.0), (y1 + 1.0).ceil().min(h));
        let mut y = top;
        while y < bottom {
            let mut x = left;
            while x < right {
                let (wide, high) = ((right - x).min(TILE), (bottom - y).min(TILE));
                let mut sheet = Sheet::new(wide as usize, high as usize, deadline);
                sheet.image(&pixels, Matrix::moved(-x, -y).then(place));
                self.put(&sheet.finish()?, x as i64, y as i64);
                x += TILE;
            }
            y += TILE;
        }
        Ok(true)
    }

    /// Lays a painted sheet onto the picture.
    fn put(&mut self, sheet: &Pixels, left: i64, top: i64) {
        let (w, h) = (self.width as i64, self.height as i64);
        for (row, line) in sheet.data.chunks_exact(sheet.width * 4).enumerate() {
            let y = top + row as i64;
            if y < 0 || y >= h {
                continue;
            }
            for (col, px) in line.as_chunks::<4>().0.iter().enumerate() {
                let x = left + col as i64;
                if x < 0 || x >= w {
                    continue;
                }
                let [r, g, b, a] = *px;
                let i = (y * w + x) as usize * 4;
                blend(&mut self.data[i..i + 4], Color { r, g, b, a }, 255);
            }
        }
    }

    fn text(&mut self, t: &TextLine, deadline: &Deadline) -> Result<()> {
        if !(t.size.is_finite() && t.size > 0.0 && t.x.is_finite() && t.y.is_finite()) {
            return Ok(());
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
        let runs: Vec<(&str, bool)> = t.runs.iter().map(|r| (r.text.as_str(), r.bold)).collect();
        let left = t.left();
        for piece in fonts.place_line(&runs, t.size).0 {
            let run = &t.runs[piece.run];
            let (x, width) = (left + piece.x, piece.width);
            let mut sink = GlyphSink {
                commands: Vec::new(),
                map,
                scale: 1.0,
                dx: 0.0,
                dy: 0.0,
                slant: if run.italic { SLANT } else { 0.0 },
            };
            for p in &piece.glyphs {
                let Some(g) = p.glyph else { continue };
                // The font may come from anywhere, and one sign may have as
                // many points as a whole page.
                deadline.check()?;
                let place = Place {
                    map,
                    scale: t.size / fonts.units_of(p.font),
                    x: left + p.x,
                    y: t.y - p.y,
                    slant: sink.slant,
                };
                if fonts.is_coloured(p.font) {
                    // What comes before lies below it.
                    self.paint(
                        &mut sink.commands,
                        Style::Fill(Fill::NonZero),
                        1.0,
                        run.color,
                    );
                    sink.commands.clear();
                    if self.coloured(&fonts, p.font, g, place, run.color, deadline)? {
                        continue;
                    }
                }
                sink.scale = t.size / fonts.units_of(p.font);
                sink.dx = left + p.x;
                sink.dy = t.y - p.y;
                fonts.outline_of(p.font, g, &mut sink);
                // A long run is painted in pieces: a path has a limit, and
                // text beyond it must not vanish.
                if sink.commands.len() > MAX_PATH_POINTS / 4 {
                    self.paint(
                        &mut sink.commands,
                        Style::Fill(Fill::NonZero),
                        1.0,
                        run.color,
                    );
                    sink.commands.clear();
                }
            }
            self.paint(
                &mut sink.commands,
                Style::Fill(Fill::NonZero),
                1.0,
                run.color,
            );
            let th = (t.size / 16.0).max(0.5);
            let mut bar = |y: f64| {
                let mut c = [
                    Command::MoveTo(map.apply(x, y - th / 2.0)),
                    Command::LineTo(map.apply(x + width, y - th / 2.0)),
                    Command::LineTo(map.apply(x + width, y + th / 2.0)),
                    Command::LineTo(map.apply(x, y + th / 2.0)),
                    Command::Close,
                ];
                self.paint(&mut c, Style::Fill(Fill::NonZero), 1.0, run.color);
            };
            if run.underline {
                bar(t.y + t.size * 0.12);
            }
            if run.strike {
                bar(t.y - t.size * 0.28);
            }
        }
        Ok(())
    }

    fn items(&mut self, items: &[Item], depth: usize, deadline: &Deadline) -> Result<()> {
        if depth > 64 {
            return Ok(());
        }
        for item in items {
            deadline.check()?;
            match item {
                Item::Group(g) => self.items(&g.items, depth + 1, deadline)?,
                Item::Shape(s) => {
                    self.shape(s, deadline)?;
                    if let Some(p) = &s.picture {
                        self.picture(s, p)?;
                    }
                }
                Item::Text(t) => self.text(t, deadline)?,
            }
        }
        Ok(())
    }
}

/// Where a glyph stands.
#[derive(Clone, Copy)]
struct Place {
    map: Map,
    scale: f64,
    x: f64,
    y: f64,
    slant: f64,
}

impl Place {
    /// Leads from the units of the font to pixels.
    fn matrix(&self, slants: bool) -> Matrix {
        let k = self.map.scale;
        let turn = match self.map.turn {
            Some((sin, cos, p)) => Matrix::moved(p.x, p.y)
                .then(Matrix([cos, sin, -sin, cos, 0.0, 0.0]))
                .then(Matrix::moved(-p.x, -p.y)),
            None => Matrix::NONE,
        };
        let slant = if slants { self.slant * self.scale } else { 0.0 };
        Matrix::scaled(k, k).then(turn).then(Matrix([
            self.scale,
            0.0,
            slant,
            -self.scale,
            self.x,
            self.y,
        ]))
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
    let side = limits.max_dimension.min(MAX_SIDE);
    if w > side || h > side {
        return Err(Error::limit(
            "the width and height of a PNG in pixels",
            side,
        ));
    }
    Limits::check(
        "the number of shapes in the picture",
        scene.count(),
        limits.max_scene_items,
    )?;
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
        max_pixels: limits.max_pixels,
        read: HashMap::new(),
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
