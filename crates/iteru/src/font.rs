//! The fonts: how wide text is and what its letters look like.
//!
//! Iteru ships Liberation Sans in regular and bold (SIL Open Font License 1.1,
//! see `fonts/LICENSE-LiberationFonts.txt`). It has the same letter widths as
//! Arial, so an SVG shown with Arial or Helvetica fits the boxes drawn here.
//! Italic text is the upright face slanted. A program can hand over more fonts
//! with a [`FontSet`], for other scripts or for a look of its own.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::ops::Range;
use std::sync::{Arc, Mutex, OnceLock};

use harfrust::font::glyph::outline::{DrawMemory, DrawOptions};
use harfrust::{Buffer, Direction, Font, GlyphId, Script, ShapeOptions, ShaperFont};
use unicode_bidi::{BidiClass, ParagraphBidiInfo};

pub use harfrust::font::glyph::outline::PathSink;

mod color;
mod file;
pub(crate) mod packed;

pub(crate) use color::Bitmap;

pub use file::{FontFile, FontSet};
use packed::{Packed, packed};

static REGULAR: Packed = packed!("LiberationSans-Regular.ttf");
static BOLD: Packed = packed!("LiberationSans-Bold.ttf");

/// The bundled font files, Liberation Sans regular and bold, for programs that
/// set the texts of a [`Scene`](crate::Scene) or an SVG themselves and should
/// not carry the same files twice. Their licence, the SIL Open Font License,
/// is in `fonts/LICENSE-LiberationFonts.txt` and goes along with them. They
/// are packed in the program and unpacked at the first call, once.
pub fn bundled_files() -> [&'static [u8]; 2] {
    [REGULAR.get(), BOLD.get()]
}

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
/// How many characters around a piece of text its letters may join with.
const CONTEXT: usize = 5;

/// The fonts Iteru measures and draws text with.
pub struct Fonts {
    faces: Vec<FontFile>,
    /// How many of them come before the others of the caller.
    others: usize,
    /// For normal and for bold text: the fonts in the order they are asked
    /// for a character. Never empty.
    order: [Vec<usize>; 2],
    /// Widths in em of words measured before, normal and bold.
    widths: [Mutex<HashMap<String, f64>>; 2],
    family: String,
}

/// One glyph of a line that has been set: which glyph and where it goes.
#[derive(Debug, Clone, Copy)]
pub struct Placed {
    /// The glyph in the font, or nothing if no font has the character.
    pub glyph: Option<u32>,
    /// Which font of the set the glyph is from.
    pub font: usize,
    /// Distance from the start of the text, at the size asked for.
    pub x: f64,
    /// How far the glyph is raised above the baseline.
    pub y: f64,
}

/// A part of a line that stands in one place. A run of text in which the
/// direction changes can fall into several.
#[derive(Debug, Clone)]
pub struct Piece {
    /// Which run of the line it belongs to.
    pub run: usize,
    /// Where it begins, from the left end of the line.
    pub x: f64,
    /// How wide it is.
    pub width: f64,
    /// Its glyphs; their places are counted from the left end of the line.
    pub glyphs: Vec<Placed>,
}

/// Text of one run in one font, one script and one direction.
struct Segment {
    text: Range<usize>,
    run: usize,
    font: usize,
    script: Option<Script>,
    rtl: bool,
}

impl Fonts {
    /// The fonts in use: those of the [`FontSet`] at work, or else the
    /// bundled ones.
    pub fn get() -> Arc<Self> {
        file::current().unwrap_or_else(Self::bundled)
    }

    /// The bundled fonts. They are read once.
    fn bundled() -> Arc<Self> {
        static FONTS: OnceLock<Arc<Fonts>> = OnceLock::new();
        FONTS.get_or_init(|| Arc::new(Self::of(&[], &[]))).clone()
    }

    fn of(main: &[FontFile], others: &[FontFile]) -> Self {
        static OWN: OnceLock<Vec<FontFile>> = OnceLock::new();
        let own = OWN.get_or_init(|| {
            bundled_files()
                .into_iter()
                .map(|data| {
                    Font::new(data, 0)
                        .and_then(|f| FontFile::from_font(f, None))
                        .expect("the bundled fonts are valid")
                })
                .collect()
        });
        let faces: Vec<FontFile> = main.iter().chain(own).chain(others).cloned().collect();
        // Families by name: the main ones, the bundled one with those that
        // are as wide, the others.
        let mut family = String::new();
        let mut named: Vec<&str> = own.iter().map(FontFile::family).collect();
        for (i, f) in faces.iter().enumerate() {
            if i == main.len() {
                family.push_str(SVG_FAMILY.trim_end_matches("sans-serif"));
            }
            if !f.family().is_empty() && !named.contains(&f.family()) {
                let _ = write!(family, "'{}', ", f.family());
                named.push(f.family());
            }
        }
        family.push_str("sans-serif");
        drop(named);
        Self {
            order: [file::order(&faces, false), file::order(&faces, true)],
            faces,
            others: main.len() + own.len(),
            widths: Default::default(),
            family,
        }
    }

    /// The font families an SVG names, in order.
    pub fn svg_family(&self) -> &str {
        &self.family
    }

    /// Cuts a run of text where the font changes to one that a viewer of an
    /// SVG would not take by itself, because others come before it in
    /// [`Fonts::svg_family`]. Gives each part with the name it needs.
    pub fn named_parts<'t>(&self, text: &'t str, bold: bool) -> Vec<(&'t str, Option<&str>)> {
        if self.faces.len() <= self.others || text.is_ascii() {
            return vec![(text, None)];
        }
        let mut out: Vec<(&str, Option<&str>)> = Vec::new();
        let (mut from, mut at) = (0, 0);
        let mut open: Option<&str> = None;
        while at < text.len() {
            let len = cluster(&text[at..]);
            let font = self.font_for(&text[at..at + len], bold);
            let name = (font >= self.others)
                .then(|| self.faces[font].family())
                .filter(|n| !n.is_empty());
            if name != open && at > from {
                out.push((&text[from..at], open));
                from = at;
            }
            open = name;
            at += len;
        }
        out.push((&text[from..], open));
        out
    }

    fn main(&self, bold: bool) -> usize {
        self.order[usize::from(bold)][0]
    }

    /// The font for a character and the marks that go with it.
    fn font_for(&self, cluster: &str, bold: bool) -> usize {
        let order = &self.order[usize::from(bold)];
        if order.len() == 1 {
            return order[0];
        }
        let shown = |c: &char| {
            !matches!(*c, '\u{fe00}'..='\u{fe0f}') && (!is_zero_width(*c) || is_mark(*c))
        };
        // A sign of its own asks for the colourful or the plain form.
        let asks = |sign: char| cluster.contains(sign);
        if asks('\u{fe0f}') || asks('\u{fe0e}') {
            let of_kind = order.iter().find(|i| {
                let face = &self.faces[**i];
                face.0.coloured == asks('\u{fe0f}')
                    && cluster.chars().filter(shown).all(|c| face.has(c))
            });
            if let Some(found) = of_kind {
                return *found;
            }
        }
        let whole = order.iter().find(|i| {
            cluster
                .chars()
                .filter(shown)
                .all(|c| self.faces[**i].has(c))
        });
        let base = || {
            let c = cluster.chars().next()?;
            order.iter().find(|i| self.faces[**i].has(c))
        };
        whole.or_else(base).copied().unwrap_or(order[0])
    }

    /// Sets `text` in one line: shapes it with the font's own rules (kerning,
    /// ligatures, marks) and returns where each glyph goes and the whole
    /// width.
    pub fn place(&self, text: &str, size: f64, bold: bool) -> (Vec<Placed>, f64) {
        let (pieces, width) = self.place_line(&[(text, bold)], size);
        (pieces.into_iter().flat_map(|p| p.glyphs).collect(), width)
    }

    /// Sets a line of runs, each of them bold or not. Where the line has text
    /// that is read from right to left, its parts are put in the order they
    /// are seen in; the first letter says which way the line as a whole goes.
    pub fn place_line(&self, runs: &[(&str, bool)], size: f64) -> (Vec<Piece>, f64) {
        let mut line = String::new();
        let mut ends = Vec::with_capacity(runs.len());
        for (text, _) in runs {
            // Control characters take no room, and a tab is a space.
            line.extend(text.chars().filter_map(clean));
            ends.push(line.len());
        }
        let mut pieces: Vec<Piece> = Vec::new();
        let mut x = 0.0;
        for s in self.segments(&line, &ends, runs) {
            let from = x;
            let mut glyphs = Vec::new();
            x = self.shape(&line, &s, size, x, &mut glyphs);
            match pieces.last_mut() {
                Some(last) if last.run == s.run => {
                    last.width = x - last.x;
                    last.glyphs.append(&mut glyphs);
                }
                _ => pieces.push(Piece {
                    run: s.run,
                    x: from,
                    width: x - from,
                    glyphs,
                }),
            }
        }
        (pieces, x)
    }

    /// Cuts a line into parts that are shaped in one go, from left to right.
    fn segments(&self, line: &str, ends: &[usize], runs: &[(&str, bool)]) -> Vec<Segment> {
        let mut out = Vec::new();
        // Text from left to right only, which nearly all is.
        if !turns(line) {
            self.cut(line, 0..line.len(), false, ends, runs, &mut out);
            return out;
        }
        let info = ParagraphBidiInfo::new(line, None);
        let (levels, parts) = info.visual_runs(0..line.len());
        for part in parts {
            let rtl = levels.get(part.start).is_some_and(|l| l.is_rtl());
            let from = out.len();
            self.cut(line, part, rtl, ends, runs, &mut out);
            if rtl {
                out[from..].reverse();
            }
        }
        out
    }

    /// Cuts a part of one direction where the run, the font or the script
    /// changes, in the order it is read.
    fn cut(
        &self,
        line: &str,
        part: Range<usize>,
        rtl: bool,
        ends: &[usize],
        runs: &[(&str, bool)],
        out: &mut Vec<Segment>,
    ) {
        let mut at = part.start;
        let mut run = ends.partition_point(|e| *e <= at);
        let mut open: Option<Segment> = None;
        let mut chars = 0;
        while at < part.end {
            while run + 1 < ends.len() && ends[run] <= at {
                run += 1;
            }
            let stop = part.end.min(ends.get(run).copied().unwrap_or(part.end));
            let Some(rest) = line.get(at..stop).filter(|r| !r.is_empty()) else {
                break;
            };
            let bold = runs.get(run).is_some_and(|r| r.1);
            let main = self.main(bold);
            // Plain text in one go, the rest one character after the other.
            let plain = if self.faces[main].0.ascii {
                let n = rest.bytes().take(MAX_SHAPE_CHARS).take_while(u8::is_ascii);
                // The last one may have marks behind it.
                let n = n.count();
                if n < rest.len() {
                    n.saturating_sub(1)
                } else {
                    n
                }
            } else {
                0
            };
            let (len, count, font, script) = if plain > 0 {
                let len = plain;
                let script = rest[..len]
                    .bytes()
                    .any(|b| b.is_ascii_alphabetic())
                    .then(|| harfrust::unicode::script(u32::from('a')));
                (len, len, main, script)
            } else {
                let len = cluster(rest);
                let text = &rest[..len];
                let script = text
                    .chars()
                    .map(|c| harfrust::unicode::script(u32::from(c)))
                    .find(|s| ![Script::COMMON, Script::INHERITED, Script::UNKNOWN].contains(s));
                (len, text.chars().count(), self.font_for(text, bold), script)
            };
            match &mut open {
                Some(s)
                    if s.run == run
                        && s.font == font
                        && chars + count <= MAX_SHAPE_CHARS
                        && (s.script.is_none() || script.is_none() || s.script == script) =>
                {
                    s.text.end = at + len;
                    s.script = s.script.or(script);
                    chars += count;
                }
                _ => {
                    out.extend(open.take());
                    open = Some(Segment {
                        text: at..at + len,
                        run,
                        font,
                        script,
                        rtl,
                    });
                    chars = count;
                }
            }
            at += len;
        }
        out.extend(open);
    }

    /// Shapes one segment and adds its glyphs to `out`, starting at `x`.
    /// Returns where it ends.
    fn shape(&self, line: &str, s: &Segment, size: f64, mut x: f64, out: &mut Vec<Placed>) -> f64 {
        let Some(piece) = line.get(s.text.clone()) else {
            return x;
        };
        let face = &self.faces[s.font].0;
        let scale = size / face.upem;
        let nothing = |x: f64| Placed {
            glyph: None,
            font: s.font,
            x,
            y: 0.0,
        };
        let mut buffer = Buffer::new();
        buffer.push_str(piece);
        if s.rtl || s.script.is_some() {
            buffer.set_script(s.script);
            buffer.set_direction(if s.rtl {
                Direction::RightToLeft
            } else {
                Direction::LeftToRight
            });
        }
        if s.rtl {
            // Letters join across the border to the next run or font.
            let before = &line[..s.text.start];
            let start = before
                .char_indices()
                .rev()
                .nth(CONTEXT - 1)
                .map_or(0, |(i, _)| i);
            buffer.set_pre_context(&before[start..]);
            let after = &line[s.text.end..];
            let end = after
                .char_indices()
                .nth(CONTEXT)
                .map_or(after.len(), |(i, _)| i);
            buffer.set_post_context(&after[..end]);
        }
        buffer.guess_segment_properties();
        if harfrust::shape(
            &ShaperFont::new(&face.font),
            &mut buffer,
            ShapeOptions::new(),
        )
        .is_err()
        {
            // Not shaped: every character still takes the room of a digit.
            for ch in piece.chars() {
                out.push(nothing(x));
                x += fallback_advance(ch) * size;
            }
            return x;
        }
        for (info, pos) in buffer.glyph_infos().iter().zip(buffer.glyph_positions()) {
            if info.glyph_id == 0 {
                // No font has the character. The viewer of an SVG picks
                // another font for it; leave the room that will most likely
                // take.
                let ch = piece
                    .get(info.cluster as usize..)
                    .and_then(|s| s.chars().next())
                    .unwrap_or(' ');
                out.push(nothing(x));
                if !is_zero_width(ch) {
                    x += fallback_advance(ch) * size;
                }
            } else {
                out.push(Placed {
                    glyph: Some(info.glyph_id),
                    font: s.font,
                    x: x + f64::from(pos.x_offset) * scale,
                    y: f64::from(pos.y_offset) * scale,
                });
                x += f64::from(pos.x_advance) * scale;
            }
        }
        x
    }

    /// The width of `text` set in one line.
    pub fn width(&self, text: &str, size: f64, bold: bool) -> f64 {
        if text.is_empty() {
            return 0.0;
        }
        if text.len() > REMEMBERED_BYTES {
            return self.place(text, size, bold).1;
        }
        let widths = &self.widths[usize::from(bold)];
        // A width grows with the size, so one em is remembered.
        if let Ok(known) = widths.lock()
            && let Some(w) = known.get(text)
        {
            return w * size;
        }
        let w = self.place(text, 1.0, bold).1;
        if let Ok(mut known) = widths.lock() {
            if known.len() >= REMEMBERED {
                known.clear();
            }
            known.insert(text.to_string(), w);
        }
        w * size
    }

    /// The size of the design grid of the first font.
    pub fn units_per_em(&self, bold: bool) -> f64 {
        self.units_of(self.main(bold))
    }

    /// The size of the design grid of a font a glyph was [`Placed`] from.
    pub fn units_of(&self, font: usize) -> f64 {
        self.faces.get(font).map_or(1000.0, |f| f.0.upem)
    }

    /// Whether one of the fonts has a glyph for the character.
    pub fn has(&self, ch: char) -> bool {
        self.order[0].iter().any(|i| self.faces[*i].has(ch))
    }

    /// Whether the character should be seen and no font has a glyph for it.
    pub fn lacks(&self, ch: char) -> bool {
        clean(ch).is_some_and(|c| !is_zero_width(c) && !self.has(c))
    }

    /// Feeds the outline of a glyph of the first font to `sink`, in font
    /// units with `y` up. Returns whether the glyph has an outline.
    pub fn outline(&self, glyph: u32, bold: bool, sink: &mut dyn PathSink) -> bool {
        self.outline_of(self.main(bold), glyph, sink)
    }

    /// The same for a font a glyph was [`Placed`] from.
    pub fn outline_of(&self, font: usize, glyph: u32, sink: &mut dyn PathSink) -> bool {
        self.faces.get(font).is_some_and(|f| {
            f.0.font
                .outline_glyphs()
                .get(GlyphId::new(glyph))
                .is_some_and(|g| {
                    g.draw(&DrawOptions::new(), DrawMemory::Scratch, sink)
                        .is_ok()
                })
        })
    }
}

/// How many bytes the first character and what belongs to it take.
pub(crate) fn cluster(text: &str) -> usize {
    let mut joined = false;
    for (i, c) in text.char_indices() {
        let goes_on = is_mark(c) || is_zero_width(c) || matches!(c, '\u{1f3fb}'..='\u{1f3ff}');
        if i > 0 && !joined && !goes_on {
            return i;
        }
        joined = c == '\u{200d}';
    }
    text.len()
}

/// Whether the character stands on the one before it.
pub(crate) fn is_mark(c: char) -> bool {
    c >= '\u{300}' && unicode_bidi::bidi_class(c) == BidiClass::NSM
}

/// Whether the character belongs to a script read from right to left.
fn is_rtl(c: char) -> bool {
    c >= '\u{590}' && matches!(unicode_bidi::bidi_class(c), BidiClass::R | BidiClass::AL)
}

/// Whether part of the text is read from right to left.
pub fn turns(text: &str) -> bool {
    text.chars().any(is_rtl)
}

/// Whether a text as a whole is read from right to left, which its first
/// letter decides.
pub fn starts_rtl(text: &str) -> bool {
    turns(text) && {
        let shown: String = text.chars().filter_map(clean).collect();
        unicode_bidi::get_base_direction(shown.as_str()) == unicode_bidi::Direction::Rtl
    }
}

/// Whether a line may end between two characters without a space: between
/// the signs of Chinese and Japanese, but not in front of a mark that closes
/// something or after one that opens it.
pub(crate) fn may_part(before: char, after: char) -> bool {
    const NOT_FIRST: &str = "、。，．・：；？！ー々ゝゞヽヾ」』】〕〉》〗〙）］｝…‥ぁぃぅぇぉっゃゅょゎァィゥェォッャュョヮヵヶ,.:;?!)]}%”’";
    const NOT_LAST: &str = "「『【〔〈《〖〘（［｛([{“‘";
    if before == '\u{200b}' {
        return true;
    }
    (is_ideograph(before) || is_ideograph(after))
        && !is_mark(after)
        && !is_zero_width(after)
        && !is_zero_width(before)
        && !NOT_FIRST.contains(after)
        && !NOT_LAST.contains(before)
}

fn is_ideograph(c: char) -> bool {
    matches!(c, '\u{2e80}'..='\u{312f}' | '\u{3190}'..='\u{a4cf}' | '\u{f900}'..='\u{faff}'
        | '\u{ff01}'..='\u{ff9f}' | '\u{20000}'..='\u{3fffd}')
}

/// The parts of a line in the order they are seen from left to right, each
/// with whether it runs from right to left. Within such a part, what is read
/// first stands at the right.
pub(crate) fn visual_parts(line: &str, rtl: bool) -> Vec<(Range<usize>, bool)> {
    let base = if rtl {
        unicode_bidi::Level::rtl()
    } else {
        unicode_bidi::Level::ltr()
    };
    let info = ParagraphBidiInfo::new(line, Some(base));
    let (levels, parts) = info.visual_runs(0..line.len());
    parts
        .into_iter()
        .map(|p| {
            let rtl = levels.get(p.start).is_some_and(|l| l.is_rtl());
            (p, rtl)
        })
        .collect()
}

/// The text without what is not shown and what turns the direction around.
pub(crate) fn cleaned(text: &str) -> String {
    text.chars().filter_map(clean).collect()
}

/// The character as it is shaped: nothing for those that are not text or
/// that turn the direction around, and a space for other white space. The
/// SVG leaves out the same.
fn clean(c: char) -> Option<char> {
    match c {
        '\t' | '\u{2028}' | '\u{2029}' => Some(' '),
        '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => None,
        c if is_control(c) => None,
        c => Some(c),
    }
}

/// Whether the character only says which way the text around it goes.
pub(crate) fn is_direction_mark(c: char) -> bool {
    matches!(c, '\u{200e}' | '\u{200f}' | '\u{61c}')
}

/// Whether the text has marks for its direction and no letter that is read
/// from right to left. Such marks do nothing but make it read as something it
/// is not: 5 - 3 as 3 - 5.
pub(crate) fn misleads<'a>(parts: impl IntoIterator<Item = &'a str>) -> bool {
    let mut marks = false;
    for c in parts.into_iter().flat_map(str::chars) {
        if is_direction_mark(c) {
            marks = true;
        } else if is_rtl(c) {
            return false;
        }
    }
    marks
}

/// The text without marks for a direction it does not have.
pub(crate) fn honest(text: &str) -> std::borrow::Cow<'_, str> {
    if misleads([text]) {
        text.replace(is_direction_mark, "").into()
    } else {
        text.into()
    }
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
        | '\u{61c}'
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
    fn the_bundled_files_are_the_fonts_in_use() {
        let of = |data: &'static [u8]| FontFile::read(data).unwrap().remove(0);
        let [regular, bold] = bundled_files().map(of);
        assert_eq!(regular.family(), "Liberation Sans");
        assert_eq!(bold.family(), "Liberation Sans");
        assert!(!regular.is_bold() && bold.is_bold());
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

    #[test]
    fn the_bundled_fonts_are_unpacked_as_they_were_published() {
        let [regular, bold] = bundled_files();
        let same = |data: &[u8], file: &[u8]| assert!(data == file);
        same(
            regular,
            include_bytes!("../fonts/LiberationSans-Regular.ttf"),
        );
        same(bold, include_bytes!("../fonts/LiberationSans-Bold.ttf"));
        #[cfg(feature = "bundled-math-font")]
        same(crate::formula::bundled_font(), MATH);
        // They are unpacked once.
        assert!(std::ptr::eq(regular, bundled_files()[0]));
    }

    const MATH: &[u8] = include_bytes!("../fonts/NewCMMath-Regular.otf");

    /// The characters of a line as they are seen from left to right, told
    /// from their glyphs.
    fn seen(runs: &[(&str, bool)]) -> String {
        let f = Fonts::get();
        let (pieces, width) = f.place_line(runs, 10.0);
        let mut at = 0.0;
        let mut out = String::new();
        for p in &pieces {
            assert!((p.x - at).abs() < 1e-9, "pieces lie side by side");
            at += p.width;
            for g in &p.glyphs {
                let c = runs
                    .iter()
                    .flat_map(|r| r.0.chars())
                    .chain("()".chars())
                    .find(|c| {
                        f.faces[g.font]
                            .0
                            .font
                            .charmap()
                            .map_unicode(*c)
                            .map(|g| g.to_u32())
                            == g.glyph
                    });
                out.push(c.unwrap_or('?'));
            }
        }
        assert!((at - width).abs() < 1e-9);
        out
    }

    #[test]
    fn right_to_left_text_is_put_in_the_order_it_is_seen_in() {
        assert_eq!(seen(&[("ab אבג cd", false)]), "ab גבא cd");
        // The first letter turns the whole line.
        assert_eq!(seen(&[("אב (12) cd", false)]), "cd (12) בא");
        // Runs change places too.
        assert_eq!(seen(&[("אב ", false), ("גד", true)]), "דג בא");
        // A mark without width turns it as well.
        assert!(seen(&[("\u{200f}ab, אב", false)]).starts_with("בא"));
        // Signs that only turn the direction are left out.
        assert_eq!(seen(&[("ab\u{202e}cd", false)]), "abcd");
    }

    #[test]
    fn other_fonts_are_asked_in_order() {
        let sign = '∳';
        assert!(Fonts::get().lacks(sign));
        assert!(!Fonts::get().lacks('\u{200b}'));
        let math = FontFile::read(MATH).unwrap();
        assert_eq!(math.len(), 1);
        let name = math[0].family().to_string();
        let set = FontSet::new(&[], &math);
        set.with(|| {
            let f = Fonts::get();
            assert!(f.has(sign));
            let (glyphs, _) = f.place("a∳b", 10.0, false);
            let from: Vec<usize> = glyphs.iter().map(|g| g.font).collect();
            assert_eq!(from, [0, 2, 0]);
            assert!(f.svg_family().starts_with("'Liberation Sans'"));
            assert!(f.svg_family().ends_with(&format!("'{name}', sans-serif")));
        });
        FontSet::new(&math, &[]).with(|| {
            let f = Fonts::get();
            assert_eq!(f.place("a", 10.0, false).0[0].font, 0);
            assert!(f.svg_family().starts_with(&format!("'{name}', ")));
        });
        // After that the bundled fonts are back, and their widths too.
        assert!(Fonts::get().lacks(sign));
        assert_eq!(Fonts::get().svg_family(), SVG_FAMILY);
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            set.with(|| panic!("on purpose"))
        }));
        assert!(Fonts::get().lacks(sign));
    }

    #[test]
    fn normal_and_bold_find_their_font() {
        let files: Vec<FontFile> = [BOLD.get(), REGULAR.get()]
            .iter()
            .flat_map(|d| FontFile::read(*d).unwrap())
            .collect();
        assert!(files[0].is_bold() && !files[1].is_bold());
        assert_eq!(file::order(&files, false), [1, 0]);
        assert_eq!(file::order(&files, true), [0, 1]);
    }

    #[test]
    fn damaged_fonts_are_refused() {
        assert!(FontFile::read(Vec::new()).is_err());
        assert!(FontFile::read(b"ttcf\0\x01\0\0\xff\xff\xff\xff".to_vec()).is_err());
        assert!(FontFile::read(b"<svg/>".to_vec()).is_err());
    }

    /// The font with one table more, or with another content for one.
    fn with_table(font: &[u8], tag: &[u8; 4], table: &[u8]) -> Vec<u8> {
        let count = usize::from(u16::from_be_bytes([font[4], font[5]]));
        let mut tables: Vec<([u8; 4], Vec<u8>)> = (0..count)
            .map(|i| {
                let r = &font[12 + 16 * i..][..16];
                let at = |k: usize| u32::from_be_bytes(r[k..k + 4].try_into().unwrap()) as usize;
                (r[..4].try_into().unwrap(), font[at(8)..][..at(12)].to_vec())
            })
            .filter(|(t, _)| t != tag)
            .collect();
        tables.push((*tag, table.to_vec()));
        tables.sort();
        let mut out = font[..4].to_vec();
        out.extend((tables.len() as u16).to_be_bytes());
        out.extend([0; 6]);
        let mut at = 12 + 16 * tables.len();
        for (t, data) in &tables {
            out.extend(t);
            out.extend([0; 4]);
            out.extend((at as u32).to_be_bytes());
            out.extend((data.len() as u32).to_be_bytes());
            at += data.len().next_multiple_of(4);
        }
        for (_, data) in &tables {
            out.extend(data);
            out.resize(out.len().next_multiple_of(4), 0);
        }
        out
    }

    #[test]
    fn a_font_needs_outlines_or_pictures() {
        let colours = [0, 0, 0, 0, 0, 0, 0, 14, 0, 0, 0, 14, 0, 0];
        let font = with_table(REGULAR.get(), b"COLR", &colours);
        assert_eq!(FontFile::read(font).unwrap().len(), 1);
        // The same with another name for the table of outlines.
        let mut bare = REGULAR.get().to_vec();
        let at = bare.windows(4).position(|w| w == b"glyf").unwrap();
        bare[at] = b'x';
        let e = FontFile::read(bare).unwrap_err().to_string();
        assert!(e.contains("neither outlines nor pictures"), "{e}");
        // Whatever is broken in a file, nothing panics or runs on.
        let mut seed = 7_u32;
        for _ in 0..60 {
            let mut data = REGULAR.get().to_vec();
            for _ in 0..40 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let near = if seed & 1 == 0 { 4096 } else { data.len() };
                let at = (seed >> 8) as usize % near;
                data[at] = (seed >> 3) as u8;
            }
            let Ok(files) = FontFile::read(data) else {
                continue;
            };
            FontSet::new(&files, &[]).with(|| {
                let f = Fonts::get();
                let (glyphs, w) = f.place("Hello אב fi é", 10.0, false);
                assert!(w.is_finite());
                let mut path = harfrust::font::glyph::outline::NullSink;
                for g in glyphs {
                    if let Some(id) = g.glyph {
                        f.outline_of(g.font, id, &mut path);
                    }
                }
            });
        }
    }

    #[test]
    fn marks_stay_with_their_letter_and_lines_part_between_signs() {
        assert_eq!(cluster("e\u{301}a"), 3);
        assert_eq!(cluster("👩\u{200d}💻x"), 11);
        assert!(may_part('漢', '字') && may_part('a', '字'));
        assert!(!may_part('漢', '。') && !may_part('「', '漢') && !may_part('a', 'b'));
    }

    #[test]
    fn long_text_is_set_in_time_that_grows_with_its_length() {
        let text = format!("{}é אב", "word ".repeat(40_000));
        let start = std::time::Instant::now();
        assert!(Fonts::get().width(&text, 10.0, false) > 1000.0);
        assert!(start.elapsed().as_secs() < 10);
    }
}
