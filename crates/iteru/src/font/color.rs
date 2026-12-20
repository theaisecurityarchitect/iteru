//! Glyphs with colours of their own: painted from outlines and gradients
//! (the table `COLR`) or kept as pictures (`sbix`, `CBDT`, `EBDT`).

use harfrust::GlyphId;
use harfrust::font::glyph::bitmap::{BitmapGlyph, Origin, Pixels as Stored};
use harfrust::font::glyph::color::{
    Brush as FontBrush, ColorGlyph, ColorStop, CompositeMode, Extend as FontExtend, PaintSink,
};
use harfrust::font::glyph::outline::{DrawMemory, DrawOptions, PathSink};
use read_fonts::types::{BoundingBox, Matrix as FontMatrix, Point as FontPoint};
use zeno::{Command, Fill, Style};

use super::Fonts;
use super::file::Face;
use crate::geom::{Color, Point};
use crate::paint::{Brush, Course, Extend, Matrix, Mode, Pixels, Sheet};

/// The most points of the outlines of one glyph, all layers together.
const MAX_POINTS: usize = 400_000;
/// The entry of a palette that stands for the colour of the text.
const INK: u16 = 0xffff;

/// A glyph with colours of its own.
pub(crate) struct Coloured<'f> {
    face: &'f Face,
    kind: Kind<'f>,
    bounds: [f64; 4],
    ink: Color,
}

enum Kind<'f> {
    Painted(ColorGlyph<'f>),
    Bitmap(BitmapGlyph<'f>),
}

/// The picture of a glyph.
pub(crate) enum Bitmap<'f> {
    /// A PNG file.
    File(&'f [u8]),
    Ready(Pixels),
}

/// Whether some glyphs of a font may have colours or are pictures.
pub(super) fn may_have(font: &harfrust::Font) -> bool {
    !font.color_glyphs().is_empty() || !font.bitmap_strikes().is_empty()
}

impl Fonts {
    /// Whether some glyphs of a font of the set may have colours.
    pub(crate) fn is_coloured(&self, font: usize) -> bool {
        self.faces.get(font).is_some_and(|f| f.0.coloured)
    }

    /// The coloured form of a glyph, if it has one, for text of a size in
    /// pixels and a colour.
    pub(crate) fn coloured(
        &self,
        font: usize,
        glyph: u32,
        size: f64,
        ink: Color,
    ) -> Option<Coloured<'_>> {
        let face = &*self.faces.get(font)?.0;
        let id = GlyphId::new(glyph);
        if let Some(found) = face.font.color_glyphs().get(id)
            && let Ok(e) = found.extents()
        {
            let (x, y) = (f64::from(e.x_bearing), f64::from(e.y_bearing));
            let (w, h) = (f64::from(e.width), f64::from(e.height));
            return Some(Coloured {
                face,
                kind: Kind::Painted(found),
                // The bearing is to the upper left corner.
                bounds: [x, y - h, x + w, y],
                ink,
            });
        }
        let found = face
            .font
            .bitmap_strikes()
            .select_bitmap(id, Some(size.clamp(1.0, 10_000.0) as f32))?;
        // Pictures in one colour are made for coarse screens. The outlines
        // are better, if there are any.
        if matches!(found.pixels(), Stored::Mask(_))
            && face.font.outline_glyphs().source().is_some()
        {
            return None;
        }
        let (w, h) = size_of(&found);
        let bounds = image_place(&found, face.upem).around([0.0, 0.0, w, h]);
        Some(Coloured {
            face,
            kind: Kind::Bitmap(found),
            bounds,
            ink,
        })
    }
}

/// The size of a picture in pixels. The one in the file counts, as the font
/// may say something else.
fn size_of(b: &BitmapGlyph<'_>) -> (f64, f64) {
    if let Stored::Png(file) = b.pixels()
        && let Ok(p) = crate::picture::Picture::new(file)
    {
        return (f64::from(p.width()), f64::from(p.height()));
    }
    (f64::from(b.width()), f64::from(b.height()))
}

/// Leads from the pixels of a picture to the units of the font.
fn image_place(b: &BitmapGlyph<'_>, upem: f64) -> Matrix {
    let kx = upem / f64::from(b.ppem_x().max(1));
    let ky = upem / f64::from(b.ppem_y().max(1));
    let over = match b.origin() {
        Origin::TopLeft => 0.0,
        Origin::BottomLeft => size_of(b).1,
    };
    Matrix([
        kx,
        0.0,
        0.0,
        -ky,
        f64::from(b.x_bearing()) + f64::from(b.inner_x_bearing()) * kx,
        f64::from(b.y_bearing()) + (f64::from(b.inner_y_bearing()) + over) * ky,
    ])
}

impl<'f> Coloured<'f> {
    /// The box around it, in units of the font with `y` up.
    pub fn bounds(&self) -> [f64; 4] {
        self.bounds
    }

    /// Whether it leans over in italic text. Pictures stay as they are.
    pub fn slants(&self) -> bool {
        matches!(self.kind, Kind::Painted(_))
    }

    /// Its picture, if it is one.
    pub fn image(&self) -> Option<Bitmap<'f>> {
        let Kind::Bitmap(b) = &self.kind else {
            return None;
        };
        let (w, h) = (b.width(), b.height());
        let mut data = Vec::new();
        let each = (0..h).flat_map(|y| (0..w).map(move |x| (x, y)));
        match b.pixels() {
            Stored::Png(file) => return Some(Bitmap::File(file)),
            Stored::Bgra(p) => {
                for (x, y) in each {
                    let [b, g, r, a] = p.pixel(x, y).unwrap_or_default();
                    let part = |v: u8| {
                        let a = u32::from(a).max(1);
                        ((u32::from(v) * 255 + a / 2) / a).min(255) as u8
                    };
                    data.extend_from_slice(&[part(r), part(g), part(b), a]);
                }
            }
            Stored::Mask(p) => {
                let Color { r, g, b, a } = self.ink;
                for (x, y) in each {
                    let seen = u32::from(p.pixel(x, y).unwrap_or(0)) * u32::from(a) / 255;
                    data.extend_from_slice(&[r, g, b, seen as u8]);
                }
            }
        }
        Some(Bitmap::Ready(Pixels {
            width: w as usize,
            data,
        }))
    }

    /// Leads from the pixels of its picture to the units of the font.
    pub fn image_place(&self) -> Matrix {
        match &self.kind {
            Kind::Bitmap(b) => image_place(b, self.face.upem),
            Kind::Painted(_) => Matrix::NONE,
        }
    }

    /// Paints it. `place` leads from the units of the font to the sheet. A
    /// glyph whose description is damaged is painted as far as it goes.
    pub fn paint(&self, sheet: &mut Sheet<'_>, place: Matrix) {
        let Kind::Painted(glyph) = &self.kind else {
            return;
        };
        let palette = self.face.font.palettes();
        let mut sink = Sink {
            face: self.face,
            colors: palette.get(0).map(|p| p.colors()).unwrap_or_default(),
            ink: self.ink,
            places: vec![place],
            sheet,
            points: 0,
        };
        let _ = glyph.paint(&mut sink);
    }
}

struct Sink<'a, 'd> {
    face: &'a Face,
    colors: &'a [harfrust::font::glyph::color::Color],
    ink: Color,
    /// The last one is in force.
    places: Vec<Matrix>,
    sheet: &'a mut Sheet<'d>,
    points: usize,
}

impl Sink<'_, '_> {
    fn place(&self) -> Matrix {
        self.places.last().copied().unwrap_or(Matrix::NONE)
    }

    fn color(&self, index: u16) -> Color {
        if index == INK {
            return self.ink;
        }
        self.colors
            .get(usize::from(index))
            .map_or(self.ink, |c| Color::rgba(c.red, c.green, c.blue, c.alpha))
    }

    fn outline(&mut self, glyph: GlyphId) -> Vec<Command> {
        let mut pen = Pen {
            place: self.place(),
            commands: Vec::new(),
            left: MAX_POINTS.saturating_sub(self.points),
        };
        if let Some(g) = self.face.font.outline_glyphs().get(glyph) {
            let _ = g.draw(&DrawOptions::new(), DrawMemory::Scratch, &mut pen);
        }
        self.points += pen.commands.len();
        pen.commands
    }

    fn brush(&self, brush: &FontBrush<'_>) -> Brush {
        let at = |p: FontPoint<f32>| Point::new(f64::from(p.x), f64::from(p.y));
        let (course, stops, extend): (_, &[ColorStop], _) = match brush {
            FontBrush::Solid {
                palette_index,
                alpha,
            } => return Brush::Solid(self.color(*palette_index), *alpha),
            FontBrush::LinearGradient {
                p0,
                p1,
                color_stops,
                extend,
            } => (
                Course::Linear {
                    from: at(*p0),
                    to: at(*p1),
                },
                color_stops,
                extend,
            ),
            FontBrush::RadialGradient {
                c0,
                r0,
                c1,
                r1,
                color_stops,
                extend,
            } => (
                Course::Radial {
                    from: at(*c0),
                    r0: f64::from(*r0),
                    to: at(*c1),
                    r1: f64::from(*r1),
                },
                color_stops,
                extend,
            ),
            FontBrush::SweepGradient {
                c0,
                start_angle,
                end_angle,
                color_stops,
                extend,
            } => (
                Course::Sweep {
                    center: at(*c0),
                    start: f64::from(*start_angle),
                    end: f64::from(*end_angle),
                },
                color_stops,
                extend,
            ),
        };
        let stops: Vec<_> = stops
            .iter()
            .map(|s| (s.offset, self.color(s.palette_index), s.alpha))
            .collect();
        if let [one] = stops.as_slice() {
            return Brush::Solid(one.1, one.2);
        }
        let extend = match extend {
            FontExtend::Repeat => Extend::Repeat,
            FontExtend::Reflect => Extend::Reflect,
            _ => Extend::Pad,
        };
        Brush::gradient(course, extend, &stops, true)
    }
}

impl PaintSink for Sink<'_, '_> {
    fn push_transform(&mut self, m: FontMatrix<f32>) {
        let inner = Matrix([m.xx, m.yx, m.xy, m.yy, m.dx, m.dy].map(f64::from));
        self.places.push(self.place().then(inner));
    }

    fn pop_transform(&mut self) {
        self.places.pop();
    }

    fn push_clip_glyph(&mut self, glyph: GlyphId) {
        let outline = self.outline(glyph);
        self.sheet.push_clip(&mut [(outline, Fill::NonZero)]);
    }

    fn push_clip_box(&mut self, b: BoundingBox<f32>) {
        let place = self.place();
        let at = |x: f32, y: f32| place.vector(f64::from(x), f64::from(y));
        let outline = vec![
            Command::MoveTo(at(b.x_min, b.y_min)),
            Command::LineTo(at(b.x_max, b.y_min)),
            Command::LineTo(at(b.x_max, b.y_max)),
            Command::LineTo(at(b.x_min, b.y_max)),
            Command::Close,
        ];
        self.sheet.push_clip(&mut [(outline, Fill::NonZero)]);
    }

    fn pop_clip(&mut self) {
        self.sheet.pop_clip();
    }

    fn fill(&mut self, brush: FontBrush<'_>) {
        let (brush, place) = (self.brush(&brush), self.place());
        self.sheet.flood(&brush, place);
    }

    fn fill_glyph(
        &mut self,
        glyph: GlyphId,
        brush_transform: Option<FontMatrix<f32>>,
        brush: FontBrush<'_>,
    ) {
        let mut outline = self.outline(glyph);
        if let Some(m) = brush_transform {
            self.push_transform(m);
        }
        let (brush, place) = (self.brush(&brush), self.place());
        self.sheet
            .paint(&mut outline, Style::Fill(Fill::NonZero), 1.0, &brush, place);
        if brush_transform.is_some() {
            self.pop_transform();
        }
    }

    fn push_layer(&mut self, _: CompositeMode) {
        self.sheet.push_layer();
    }

    fn pop_layer_with_mode(&mut self, mode: CompositeMode) {
        self.sheet.pop_layer(
            match mode {
                CompositeMode::Clear => Mode::Clear,
                CompositeMode::Src => Mode::Source,
                CompositeMode::Dest => Mode::Below,
                CompositeMode::DestOver => Mode::Under,
                CompositeMode::SrcIn => Mode::In,
                CompositeMode::DestIn => Mode::BelowIn,
                CompositeMode::SrcOut => Mode::Out,
                CompositeMode::DestOut => Mode::BelowOut,
                CompositeMode::SrcAtop => Mode::Atop,
                CompositeMode::DestAtop => Mode::BelowAtop,
                CompositeMode::Xor => Mode::Xor,
                CompositeMode::Plus => Mode::Plus,
                CompositeMode::Screen => Mode::Screen,
                CompositeMode::Overlay => Mode::Overlay,
                CompositeMode::Darken => Mode::Darken,
                CompositeMode::Lighten => Mode::Lighten,
                CompositeMode::ColorDodge => Mode::Dodge,
                CompositeMode::ColorBurn => Mode::Burn,
                CompositeMode::HardLight => Mode::HardLight,
                CompositeMode::SoftLight => Mode::SoftLight,
                CompositeMode::Difference => Mode::Difference,
                CompositeMode::Exclusion => Mode::Exclusion,
                CompositeMode::Multiply => Mode::Multiply,
                CompositeMode::HslHue => Mode::Hue,
                CompositeMode::HslSaturation => Mode::Saturation,
                CompositeMode::HslColor => Mode::Colour,
                CompositeMode::HslLuminosity => Mode::Luminosity,
                _ => Mode::Over,
            },
            1.0,
        );
    }
}

/// Collects an outline in pixels.
struct Pen {
    place: Matrix,
    commands: Vec<Command>,
    left: usize,
}

impl Pen {
    fn add(&mut self, c: Command) {
        if self.left > 0 {
            self.left -= 1;
            self.commands.push(c);
        }
    }

    fn at(&self, x: f32, y: f32) -> zeno::Vector {
        self.place.vector(f64::from(x), f64::from(y))
    }
}

impl PathSink for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.add(Command::MoveTo(self.at(x, y)));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.add(Command::LineTo(self.at(x, y)));
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.add(Command::QuadTo(self.at(a, b), self.at(x, y)));
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.add(Command::CurveTo(
            self.at(a, b),
            self.at(c, d),
            self.at(x, y),
        ));
    }
    fn close(&mut self) {
        self.add(Command::Close);
    }
}
