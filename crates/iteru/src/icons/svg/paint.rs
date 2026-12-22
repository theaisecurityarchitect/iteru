//! Paints a drawing that plain outlines cannot tell.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use zeno::{Cap, Command, Fill as Rule, Join, Stroke, Style};

use super::{Corner, Drawing, End, Fill, Group, Line, Op, Wrong};
use crate::geom::Color;
use crate::limits::Deadline;
use crate::paint::{Brush, MAX_PEN, Matrix, Mode, Pixels, Sheet};
use crate::picture::Picture;
use crate::scene::Seg;

/// The longest side of the painted picture in pixels.
const SIDE: f64 = 512.0;
/// The most pixels of all pictures in a drawing together.
pub(super) const MAX_PIXELS: u64 = 16 << 20;
/// A picture of pixels cannot take the colour of the text later. This is the
/// one of the usual theme.
pub(super) const INK: Color = Color::hex(0x333333);

#[cfg(test)]
thread_local! {
    /// How many pictures were read from their files, for the tests.
    static READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

struct Painter<'d> {
    deadline: &'d Deadline,
    size: (usize, usize),
    scale: Matrix,
    /// The pixels of the pictures read so far, by where their file lies and
    /// by how many times smaller they are made. A picture that is shown many
    /// times is read once.
    read: RefCell<HashMap<(usize, usize), Rc<Pixels>>>,
}

/// Paints everything onto a picture with a clear ground, until the clock of
/// the drawing runs out.
pub(super) fn picture(ops: &[Op], [w, h]: [f64; 2], deadline: &Deadline) -> Result<Picture, Wrong> {
    let k = SIDE / w.max(h);
    let side = |v: f64| ((v * k).round().max(1.0)) as usize;
    let size = (side(w), side(h));
    let painter = Painter {
        deadline,
        size,
        scale: Matrix::scaled(size.0 as f64 / w, size.1 as f64 / h),
        read: RefCell::default(),
    };
    let mut sheet = Sheet::new(size.0, size.1, deadline);
    painter.all(ops, &mut sheet)?;
    let pixels = sheet
        .finish()
        .map_err(|_| "it takes too long to paint".to_string())?;
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, size.0 as u32, size.1 as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let written = encoder.write_header().and_then(|mut w| {
        w.write_image_data(&pixels.data)?;
        w.finish()
    });
    written.map_err(|e| e.to_string())?;
    Picture::new(&file).map_err(|e| e.to_string())
}

impl Painter<'_> {
    fn all(&self, ops: &[Op], sheet: &mut Sheet<'_>) -> Result<(), Wrong> {
        for op in ops {
            // Asked before each part: one that is used very many times does
            // not go on once the time is over.
            if self.deadline.passed() {
                return Err("it takes too long to paint".into());
            }
            match op {
                Op::Shape(d) => self.shape(d, sheet),
                Op::Image(p, m) => {
                    // Made smaller by whole steps first, so that it is smooth.
                    let m = self.scale.then(*m);
                    let by = (1.0 / m.scale().max(1e-6)).floor().clamp(1.0, 64.0) as usize;
                    let small = self.pixels(p, by)?;
                    let by = by as f64;
                    sheet.image(&small, m.then(Matrix::scaled(by, by)));
                }
                Op::Group(g) => self.group(g, sheet)?,
            }
        }
        Ok(())
    }

    /// The pixels of a picture, `by` times smaller. They are read and made
    /// smaller once, however often the picture is shown.
    fn pixels(&self, p: &Picture, by: usize) -> Result<Rc<Pixels>, Wrong> {
        let file = p.data().as_ptr() as usize;
        if let Some(known) = self.read.borrow().get(&(file, by)) {
            return Ok(known.clone());
        }
        let made = if by > 1 {
            crate::png::reduce(&*self.pixels(p, 1)?, by)
        } else {
            #[cfg(test)]
            READ.with(|n| n.set(n.get() + 1));
            Pixels {
                width: p.width() as usize,
                data: p
                    .pixels(MAX_PIXELS)
                    .ok_or("a picture in it is too large or damaged")?,
            }
        };
        let made = Rc::new(made);
        self.read.borrow_mut().insert((file, by), made.clone());
        Ok(made)
    }

    fn commands(&self, segs: &[Seg], matrix: Matrix) -> Vec<Command> {
        let m = self.scale.then(matrix);
        segs.iter()
            .map(|s| match s {
                Seg::Move(p) => Command::MoveTo(m.vector(p.x, p.y)),
                Seg::Line(p) => Command::LineTo(m.vector(p.x, p.y)),
                Seg::Quad(a, p) => Command::QuadTo(m.vector(a.x, a.y), m.vector(p.x, p.y)),
                Seg::Cubic(a, b, p) => {
                    Command::CurveTo(m.vector(a.x, a.y), m.vector(b.x, b.y), m.vector(p.x, p.y))
                }
                Seg::Close => Command::Close,
            })
            .collect()
    }

    /// The brush, and what leads from it to the sheet.
    fn brush(&self, fill: &Fill, opacity: f64, matrix: Matrix) -> Option<(Brush, Matrix)> {
        let opacity = opacity as f32;
        Some(match fill {
            Fill::None => return None,
            Fill::Ink => (Brush::Solid(INK, opacity), Matrix::NONE),
            Fill::Own(c) => (Brush::Solid(*c, opacity), Matrix::NONE),
            Fill::Gradient(g) => {
                let stops: Vec<_> = (g.stops.iter())
                    .map(|(at, c, share)| (*at, *c, share * opacity))
                    .collect();
                (
                    Brush::gradient(g.course, g.extend, &stops, false),
                    self.scale.then(matrix).then(g.place),
                )
            }
        })
    }

    fn shape(&self, d: &Drawing, sheet: &mut Sheet<'_>) {
        let mut commands = self.commands(&d.segs, d.matrix);
        if let Some((brush, place)) = self.brush(&d.fill, d.fill_opacity, d.matrix) {
            sheet.paint(
                &mut commands.clone(),
                Style::Fill(rule(d.even_odd)),
                1.0,
                &brush,
                place,
            );
        }
        let Some(l) = &d.line else {
            return;
        };
        if let Some((brush, place)) = self.brush(&l.paint, l.opacity, d.matrix) {
            let k = self.scale.then(d.matrix).scale();
            let dash: Vec<f32> = l.dash.iter().map(|v| (v * k) as f32).collect();
            let pen = pen(l, k, &dash);
            let grow = pen.width * l.miter.clamp(1.5, 10.0) as f32 + 1.0;
            sheet.paint(&mut commands, Style::Stroke(pen), grow, &brush, place);
        }
    }

    fn group(&self, g: &Group, sheet: &mut Sheet<'_>) -> Result<(), Wrong> {
        let mut clips = 0;
        for clip in &g.clips {
            let mut paths: Vec<_> = clip
                .iter()
                .map(|(segs, even_odd)| (self.commands(segs, Matrix::NONE), rule(*even_odd)))
                .collect();
            sheet.push_clip(&mut paths);
            clips += 1;
        }
        if let Some(m) = &g.mask {
            let (w, h) = self.size;
            let mut inner = Sheet::new(w, h, self.deadline);
            inner.push_clip(&mut [(self.commands(&m.region, Matrix::NONE), Rule::NonZero)]);
            self.all(&m.ops, &mut inner)?;
            sheet.push_mask(inner.into_mask(m.alpha));
            clips += 1;
        }
        let layered = g.opacity < 1.0 || g.mode != Mode::Over || g.filter.is_some();
        if !layered {
            self.all(&g.ops, sheet)?;
        } else if let Some((filter, scale)) = &g.filter {
            // A filter sees all of it, also what is cut off later.
            let (w, h) = self.size;
            let mut inner = Sheet::new(w, h, self.deadline);
            self.all(&g.ops, &mut inner)?;
            if let Some(area) = inner.into_area() {
                let k = self.scale.scale() * scale;
                sheet.push_layer();
                sheet.put(&filter.run(area, w, k, self.deadline));
                sheet.pop_layer(g.mode, g.opacity as f32);
            }
        } else {
            sheet.push_layer();
            self.all(&g.ops, sheet)?;
            sheet.pop_layer(g.mode, g.opacity as f32);
        }
        for _ in 0..clips {
            sheet.pop_clip();
        }
        Ok(())
    }
}

fn rule(even_odd: bool) -> Rule {
    if even_odd {
        Rule::EvenOdd
    } else {
        Rule::NonZero
    }
}

fn pen<'a>(l: &Line, k: f64, dash: &'a [f32]) -> Stroke<'a> {
    let mut pen = Stroke::new(((l.thickness * k) as f32).min(4.0 * MAX_PEN));
    pen.cap(match l.end {
        End::Butt => Cap::Butt,
        End::Round => Cap::Round,
        End::Square => Cap::Square,
    });
    pen.join(match l.corner {
        Corner::Sharp => Join::Miter,
        Corner::Round => Join::Round,
        Corner::Cut => Join::Bevel,
    });
    pen.miter_limit(l.miter as f32);
    // A pattern too fine to be seen would take long.
    if dash.iter().sum::<f32>() >= 0.5 {
        pen.dash(dash, (l.dash_offset * k) as f32);
    }
    pen
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// A picture of two by two pixels.
    fn small() -> Picture {
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, 2, 2);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[200; 16]).unwrap();
        writer.finish().unwrap();
        Picture::new(&file).unwrap()
    }

    #[test]
    fn a_picture_that_is_shown_many_times_is_read_once() {
        let text = format!(
            "<svg viewBox='0 0 9 9'><defs><image id='i' width='9' height='9' href='{}'/></defs>{}</svg>",
            small().to_uri(),
            "<use href='#i'/>".repeat(6)
        );
        READ.set(0);
        let clock = Deadline::start(Duration::from_secs(600));
        let icon = super::super::drawing(&text, None, |w, h| ([w, h], Matrix::NONE), &clock);
        assert!(icon.unwrap().picture.is_some());
        assert_eq!(READ.get(), 1);
    }

    #[test]
    fn no_picture_is_read_once_the_time_is_over() {
        let ops = [
            Op::Image(small(), Matrix::NONE),
            Op::Image(small(), Matrix::NONE),
        ];
        READ.set(0);
        let late = picture(&ops, [9.0, 9.0], &Deadline::start(Duration::ZERO));
        assert!(late.unwrap_err().contains("too long"));
        assert_eq!(READ.get(), 0);
        // With time, each of the two files is read.
        picture(&ops, [9.0, 9.0], &Deadline::start(Duration::from_secs(600))).unwrap();
        assert_eq!(READ.get(), 2);
    }
}
