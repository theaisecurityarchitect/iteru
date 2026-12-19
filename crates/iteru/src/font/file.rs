//! Font files a program hands over, and the sets they are used in.

use std::cell::RefCell;
use std::fmt;
use std::sync::Arc;

use harfrust::font::Blob;
use harfrust::font::attribute::Style;
use harfrust::font::glyph::outline::{DrawMemory, DrawOptions, PathSink};
use harfrust::font::name::NameId;
use harfrust::{Font, Tag};
use read_fonts::TableProvider;

use super::Fonts;
use crate::error::{Error, Problem, Result};

/// The most fonts read from one file.
const MAX_FACES: u32 = 128;
/// The longest family name that is kept.
const MAX_NAME: usize = 100;
/// The weights of normal and of bold text.
const WEIGHTS: [f32; 2] = [400.0, 700.0];

pub(super) struct Face {
    pub font: Font,
    pub upem: f64,
    /// Whether it has every printable ASCII character.
    pub ascii: bool,
    family: String,
    weight: f32,
    /// Whether the letters stand upright and are as wide as usual.
    plain: bool,
}

/// One font of a TrueType or OpenType file.
#[derive(Clone)]
pub struct FontFile(pub(super) Arc<Face>);

impl fmt::Debug for FontFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FontFile({}, {})", self.0.family, self.0.weight)
    }
}

impl FontFile {
    /// Reads every font in a file: one in most files, several in a
    /// collection. A font whose weight can be varied gives a normal and a
    /// bold one.
    pub fn read(data: impl Into<Vec<u8>>) -> Result<Vec<Self>> {
        let wrong =
            |why: &str| Error::input(Problem::general(why).hint("use a .ttf, .otf or .ttc file"));
        let data: Vec<u8> = data.into();
        let count = match (data.starts_with(b"ttcf"), data.get(8..12)) {
            (true, Some(n)) => u32::from_be_bytes([n[0], n[1], n[2], n[3]]).min(MAX_FACES),
            _ => 1,
        };
        let blob = Blob::from(data);
        let mut out = Vec::new();
        let mut drawable = true;
        for index in 0..count {
            let Some(font) = Font::new(blob.clone(), index) else {
                continue;
            };
            if !has_outlines(&font) {
                drawable = false;
                continue;
            }
            for (font, weight) in weights(font) {
                out.extend(Self::from_font(font, weight));
            }
        }
        if !out.is_empty() {
            Ok(out)
        } else if drawable {
            Err(wrong("this is not a font file Iteru can read"))
        } else {
            Err(wrong(
                "the font has pictures instead of outlines, which Iteru does not draw",
            ))
        }
    }

    /// `weight` is what the font was set to, if it can be varied.
    pub(super) fn from_font(font: Font, weight: Option<f32>) -> Option<Self> {
        let upem = f64::from(font.units_per_em());
        if upem <= 0.0 {
            return None;
        }
        let looks = font.default_attributes();
        let weight = weight.unwrap_or(looks.weight.value());
        let map = font.charmap();
        let ascii = (' '..='~').all(|c| map.map_unicode(c).is_some());
        Some(Self(Arc::new(Face {
            upem,
            ascii,
            family: family_name(&font),
            weight: if weight.is_finite() { weight } else { 400.0 },
            plain: matches!(looks.style, Style::Normal) && (looks.width.ratio() - 1.0).abs() < 0.01,
            font,
        })))
    }

    /// The name of the family, such as `Noto Sans Arabic`.
    pub fn family(&self) -> &str {
        &self.0.family
    }

    /// Whether the letters are bold.
    pub fn is_bold(&self) -> bool {
        self.0.weight >= 600.0
    }

    /// Whether the font has a glyph for the character.
    pub fn has(&self, ch: char) -> bool {
        self.0.font.charmap().map_unicode(ch).is_some()
    }
}

/// Whether glyphs can be drawn as shapes. Fonts with colourful pictures often
/// carry empty outlines beside them. Those whose colours are made of shapes
/// may have whole letters too, which are drawn in one colour then.
fn has_outlines(font: &Font) -> bool {
    let tables = font.tables();
    font.outline_glyphs().source().is_some()
        && tables.sbix().is_err()
        && tables.cbdt().is_err()
        && (tables.colr().is_err() || mostly_drawn(font))
}

/// Whether most characters have an outline that is not empty.
fn mostly_drawn(font: &Font) -> bool {
    struct Any(bool);
    impl PathSink for Any {
        fn move_to(&mut self, _: f32, _: f32) {}
        fn line_to(&mut self, _: f32, _: f32) {
            self.0 = true;
        }
        fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {
            self.0 = true;
        }
        fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {
            self.0 = true;
        }
        fn close(&mut self) {}
    }
    let glyphs = font.outline_glyphs();
    let (mut asked, mut drawn) = (0, 0);
    let map = font.charmap();
    let visible = ('!'..='\u{1ffff}').filter(|c| !c.is_whitespace() && !c.is_control());
    for glyph in visible.filter_map(|c| map.map_unicode(c)).take(2000) {
        let mut any = Any(false);
        let outline = glyphs.get(glyph);
        let done = outline.map(|g| g.draw(&DrawOptions::new(), DrawMemory::Scratch, &mut any));
        asked += 1;
        drawn += usize::from(any.0 && done.is_some_and(|d| d.is_ok()));
    }
    drawn * 2 > asked
}

/// The lightest, usual and heaviest weight of a font that can be varied.
fn weight_axis(font: &Font) -> Option<(f32, f32, f32)> {
    font.axes()
        .iter()
        .take(64)
        .find(|a| a.tag() == Tag::new(b"wght"))
        .map(|a| (a.min_value(), a.default_value(), a.max_value()))
        .filter(|(min, usual, max)| min <= usual && usual <= max)
}

/// The font itself, or a normal and a bold one if its weight can be varied.
fn weights(font: Font) -> Vec<(Font, Option<f32>)> {
    let Some((min, _, max)) = weight_axis(&font) else {
        return vec![(font, None)];
    };
    let mut wanted = WEIGHTS.map(|w| w.clamp(min, max)).to_vec();
    wanted.dedup();
    wanted
        .into_iter()
        .map(|w| {
            let one = font.instance_builder().variations([("wght", w)]).build();
            (one, Some(w))
        })
        .collect()
}

/// The name of the family without anything that means something in a list of
/// families.
fn family_name(font: &Font) -> String {
    let names = font.names();
    [NameId::TYPOGRAPHIC_FAMILY_NAME, NameId::FAMILY_NAME]
        .into_iter()
        .filter_map(|id| names.get(id).and_then(|n| n.english_or_first()))
        .map(|name| {
            let kept: String = name
                .name()
                .chars()
                .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '+'))
                .take(MAX_NAME)
                .collect();
            kept.trim().to_string()
        })
        // A name with a dot in front is hidden from programs.
        .find(|name| !name.is_empty() && !name.starts_with('.'))
        .unwrap_or_default()
}

/// The fonts one drawing uses.
///
/// Every character is taken from the first font that has it: the main ones,
/// then Liberation Sans that Iteru brings along, then the others in the order
/// given. Fonts installed on the machine are never used, so that a diagram
/// looks the same everywhere.
#[derive(Clone)]
pub struct FontSet(Arc<Fonts>);

impl Default for FontSet {
    fn default() -> Self {
        Self(Fonts::bundled())
    }
}

impl fmt::Debug for FontSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FontSet({})", self.0.svg_family())
    }
}

thread_local! {
    static CURRENT: RefCell<Option<Arc<Fonts>>> = const { RefCell::new(None) };
}

/// The fonts in use on this thread, if they are not the bundled ones.
pub(super) fn current() -> Option<Arc<Fonts>> {
    CURRENT.with(|c| c.borrow().clone())
}

/// Puts back what was there before, even after a panic.
struct Back(Option<Arc<Fonts>>);

impl Drop for Back {
    fn drop(&mut self) {
        let before = self.0.take();
        CURRENT.with(|c| *c.borrow_mut() = before);
    }
}

impl FontSet {
    /// A set with `main` fonts, which may be empty, for all text they have
    /// the characters for, and `others` for what is still missing. Give the
    /// normal and the bold font of a family together, in any order.
    pub fn new(main: &[FontFile], others: &[FontFile]) -> Self {
        Self(Arc::new(Fonts::of(main, others)))
    }

    /// Runs `work` with these fonts. Laying out, writing the SVG and
    /// painting the PNG of one diagram belong in the same call or in calls
    /// with the same set.
    pub fn with<R>(&self, work: impl FnOnce() -> R) -> R {
        let before = CURRENT.with(|c| c.borrow_mut().replace(self.0.clone()));
        let _back = Back(before);
        work()
    }
}

/// The order in which fonts are asked for a character, as places in `faces`:
/// family by family, and in each the font nearest to what is wanted first.
pub(super) fn order(faces: &[FontFile], bold: bool) -> Vec<usize> {
    let mut families: Vec<(&str, Vec<usize>)> = Vec::new();
    for (i, face) in faces.iter().enumerate() {
        // Fonts that do not say their name have nothing in common.
        let same = |name: &str| !name.is_empty() && name == face.family();
        match families.iter_mut().find(|(name, _)| same(name)) {
            Some((_, list)) => list.push(i),
            None => families.push((face.family(), vec![i])),
        }
    }
    let wanted = WEIGHTS[usize::from(bold)];
    families
        .into_iter()
        .flat_map(|(_, mut list)| {
            list.sort_by(|a, b| {
                let far = |i: usize| (!faces[i].0.plain, (faces[i].0.weight - wanted).abs());
                let (a, b) = (far(*a), far(*b));
                a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
            });
            list
        })
        .collect()
}
