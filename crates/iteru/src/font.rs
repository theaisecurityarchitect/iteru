//! The bundled fonts: how wide text is and what its letters look like.
//!
//! Iteru ships Liberation Sans in regular and bold (SIL Open Font License 1.1,
//! see `fonts/LICENSE-LiberationFonts.txt`). It has the same letter widths as
//! Arial, so an SVG shown with Arial or Helvetica fits the boxes drawn here.
//! Italic text is the upright face slanted.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use harfrust::font::glyph::outline::{DrawMemory, DrawOptions};
use harfrust::{Buffer, Font, GlyphId, ShapeOptions, ShaperFont};

pub use harfrust::font::glyph::outline::PathSink;

static REGULAR: &[u8] = include_bytes!("../fonts/LiberationSans-Regular.ttf");
static BOLD: &[u8] = include_bytes!("../fonts/LiberationSans-Bold.ttf");

/// The font families an SVG names, in order, for normal text.
pub const SVG_FAMILY: &str = "'Liberation Sans', Arial, Helvetica, sans-serif";

/// How far the top of a line of text is above the baseline, in em.
pub const ASCENT: f64 = 0.905;
/// How far the bottom of a line of text is below the baseline, in em.
pub const DESCENT: f64 = 0.212;
/// The slant of italic text: how far a point moves right per unit of height.
pub const SLANT: f64 = 0.2;

/// The longest piece of text shaped in one go, in characters. Longer text is
/// shaped in pieces; labels are far shorter than this.
const MAX_SHAPE_CHARS: usize = 4096;

/// How many measured words are remembered, and how long a word may be to
/// be remembered. Diagrams repeat their words, and layout measures every
/// word more than once.
const REMEMBERED: usize = 20_000;
const REMEMBERED_BYTES: usize = 48;

struct Loaded {
    font: Font,
    upem: f64,
    /// Widths in em of words measured before.
    widths: Mutex<HashMap<String, f64>>,
}

impl Loaded {
    fn new(data: &'static [u8]) -> Option<Self> {
        let font = Font::new(data, 0)?;
        let upem = f64::from(font.units_per_em());
        (upem > 0.0).then(|| Self {
            font,
            upem,
            widths: Mutex::new(HashMap::new()),
        })
    }
}

/// The fonts Iteru measures and draws text with.
pub struct Fonts {
    regular: Loaded,
    bold: Loaded,
}

/// One glyph of a line that has been set: which glyph and where it goes.
#[derive(Debug, Clone, Copy)]
pub struct Placed {
    /// The glyph in the font, or nothing if the font lacks the character.
    pub glyph: Option<u32>,
    /// Distance from the start of the text, at the size asked for.
    pub x: f64,
    /// How far the glyph is raised above the baseline.
    pub y: f64,
}

impl Fonts {
    /// The bundled fonts. They are read once.
    pub fn get() -> &'static Self {
        static FONTS: OnceLock<Fonts> = OnceLock::new();
        FONTS.get_or_init(|| Self {
            regular: Loaded::new(REGULAR).expect("the bundled regular font is valid"),
            bold: Loaded::new(BOLD).expect("the bundled bold font is valid"),
        })
    }

    fn loaded(&self, bold: bool) -> &Loaded {
        if bold { &self.bold } else { &self.regular }
    }

    /// Sets `text` in one line: shapes it with the font's own rules (kerning,
    /// ligatures, marks) and returns where each glyph goes and the whole
    /// width.
    pub fn place(&self, text: &str, size: f64, bold: bool) -> (Vec<Placed>, f64) {
        let f = self.loaded(bold);
        let scale = size / f.upem;
        // Control characters take no room, and a tab is a space.
        let clean: String = text
            .chars()
            .filter(|c| !is_control(*c))
            .map(|c| if c == '\t' { ' ' } else { c })
            .collect();
        let mut out = Vec::with_capacity(clean.len());
        let mut x = 0.0;
        let shaper = ShaperFont::new(&f.font);
        let mut rest = clean.as_str();
        while !rest.is_empty() {
            let cut = rest
                .char_indices()
                .nth(MAX_SHAPE_CHARS)
                .map_or(rest.len(), |(i, _)| i);
            let (piece, tail) = rest.split_at(cut);
            rest = tail;
            x = shape_piece(&shaper, piece, scale, size, x, &mut out);
        }
        (out, x)
    }

    /// The width of `text` set in one line.
    pub fn width(&self, text: &str, size: f64, bold: bool) -> f64 {
        if text.is_empty() {
            return 0.0;
        }
        if text.len() > REMEMBERED_BYTES {
            return self.place(text, size, bold).1;
        }
        let f = self.loaded(bold);
        // A width grows with the size, so one em is remembered.
        if let Ok(known) = f.widths.lock()
            && let Some(w) = known.get(text)
        {
            return w * size;
        }
        let w = self.place(text, 1.0, bold).1;
        if let Ok(mut known) = f.widths.lock() {
            if known.len() >= REMEMBERED {
                known.clear();
            }
            known.insert(text.to_string(), w);
        }
        w * size
    }

    /// The size of the font's design grid.
    pub fn units_per_em(&self, bold: bool) -> f64 {
        self.loaded(bold).upem
    }

    /// Whether the font has a glyph for the character.
    pub fn has(&self, ch: char) -> bool {
        self.regular.font.charmap().map_unicode(ch).is_some()
    }

    /// Feeds the outline of a glyph to `sink`, in font units with `y` up.
    /// Returns whether the glyph has an outline.
    pub fn outline(&self, glyph: u32, bold: bool, sink: &mut dyn PathSink) -> bool {
        let f = self.loaded(bold);
        f.font
            .outline_glyphs()
            .get(GlyphId::new(glyph))
            .is_some_and(|g| {
                g.draw(&DrawOptions::new(), DrawMemory::Scratch, sink)
                    .is_ok()
            })
    }
}

/// Shapes one piece of text and adds its glyphs to `out`, starting at `x`.
/// Returns where the piece ends.
fn shape_piece(
    shaper: &ShaperFont<'_, '_>,
    piece: &str,
    scale: f64,
    size: f64,
    mut x: f64,
    out: &mut Vec<Placed>,
) -> f64 {
    let mut buffer = Buffer::new();
    buffer.push_str(piece);
    buffer.guess_segment_properties();
    if harfrust::shape(shaper, &mut buffer, ShapeOptions::new()).is_err() {
        // Not shaped: every character still takes the room of a digit.
        for ch in piece.chars() {
            out.push(Placed {
                glyph: None,
                x,
                y: 0.0,
            });
            x += fallback_advance(ch) * size;
        }
        return x;
    }
    let infos = buffer.glyph_infos();
    let positions = buffer.glyph_positions();
    for (info, pos) in infos.iter().zip(positions) {
        if info.glyph_id == 0 {
            // The font lacks the character. The viewer of an SVG picks
            // another font for it; leave the room that will most likely take.
            let ch = piece
                .get(info.cluster as usize..)
                .and_then(|s| s.chars().next())
                .unwrap_or(' ');
            out.push(Placed {
                glyph: None,
                x,
                y: 0.0,
            });
            x += if is_zero_width(ch) {
                0.0
            } else {
                fallback_advance(ch) * size
            };
        } else {
            out.push(Placed {
                glyph: Some(info.glyph_id),
                x: x + f64::from(pos.x_offset) * scale,
                y: f64::from(pos.y_offset) * scale,
            });
            x += f64::from(pos.x_advance) * scale;
        }
    }
    x
}

/// Characters that are not text at all.
fn is_control(ch: char) -> bool {
    matches!(ch, '\u{0}'..='\u{8}' | '\u{a}'..='\u{1f}' | '\u{7f}'..='\u{9f}')
}

/// Characters that take no room of their own.
fn is_zero_width(ch: char) -> bool {
    matches!(ch,
        '\u{0}'..='\u{8}' | '\u{a}'..='\u{1f}' | '\u{7f}'..='\u{9f}'
        | '\u{ad}'
        | '\u{300}'..='\u{36f}'
        | '\u{200b}'..='\u{200f}'
        | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{2064}'
        | '\u{fe00}'..='\u{fe0f}'
        | '\u{feff}'
        | '\u{e0100}'..='\u{e01ef}')
}

/// The width in em assumed for a character the bundled font does not have.
/// The viewer of an SVG picks its own font for it; wide scripts and emoji are
/// about one em, others about as wide as a digit.
fn fallback_advance(ch: char) -> f64 {
    let c = ch as u32;
    let wide = matches!(c,
        0x1100..=0x115f | 0x2e80..=0xa4cf | 0xac00..=0xd7a3 | 0xf900..=0xfaff
        | 0xfe30..=0xfe4f | 0xff00..=0xff60 | 0xffe0..=0xffe6
        | 0x1f000..=0x1faff | 0x20000..=0x3fffd | 0x2600..=0x27bf | 0x2b00..=0x2bff);
    if wide { 1.0 } else { 0.556 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_like_arial() {
        let f = Fonts::get();
        // Arial's digits are 0.556 em wide and a space 0.278 em.
        assert!((f.width("0", 100.0, false) - 55.6).abs() < 0.1);
        assert!((f.width(" ", 100.0, false) - 27.8).abs() < 0.1);
        assert!(f.width("Hello", 16.0, true) > f.width("Hello", 16.0, false));
        assert_eq!(f.width("", 16.0, false), 0.0);
    }

    #[test]
    fn kerning_pulls_pairs_together() {
        let f = Fonts::get();
        let av = f.width("AV", 100.0, false);
        let a = f.width("A", 100.0, false);
        let v = f.width("V", 100.0, false);
        assert!(av < a + v, "AV {av} against {a} + {v}");
    }

    #[test]
    fn unknown_characters_still_take_room() {
        let f = Fonts::get();
        assert!((f.width("漢", 10.0, false) - 10.0).abs() < 1e-9);
        assert_eq!(f.width("\u{200b}", 10.0, false), 0.0);
    }
}
