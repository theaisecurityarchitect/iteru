//! Labels: reading their markup, breaking them into lines and placing them.
//!
//! A label may hold line breaks (`<br>`), a little HTML-like markup for bold,
//! italic, underline and strike-through, character codes such as `#quot;`,
//! formulas between `$$` and `$$`, and, where the notation says so, Markdown. Every other tag is dropped:
//! labels are data and nothing in them is ever run.

use std::collections::BTreeMap;
use std::ops::Range;

use crate::font::{self, ASCENT, DESCENT, Fonts};
use crate::formula;
use crate::geom::{Color, Point, Rect};
use crate::icons;
use crate::scene::{Anchor, Group, Item, TextLine, TextRun};

/// A piece of a label with one look.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Span {
    /// The characters.
    pub text: String,
    /// Bold.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
    /// Underlined.
    pub underline: bool,
    /// Struck through.
    pub strike: bool,
    /// The text is the source of a formula.
    pub formula: bool,
    /// The text is the name of an icon.
    pub icon: bool,
}

impl Span {
    /// An icon, by its name.
    pub fn of_icon(name: &str) -> Self {
        Self {
            text: name.to_string(),
            icon: true,
            ..Self::default()
        }
    }
}

/// A label after its markup has been read: lines made of spans.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RichText {
    /// The lines the author asked for. Each may be broken further to fit.
    pub lines: Vec<Vec<Span>>,
}

#[derive(Clone, Copy, Default)]
struct Look {
    bold: u8,
    italic: u8,
    underline: u8,
    strike: u8,
}

struct Builder {
    lines: Vec<Vec<Span>>,
    look: Look,
}

impl Builder {
    fn new() -> Self {
        Self {
            lines: vec![Vec::new()],
            look: Look::default(),
        }
    }

    fn push(&mut self, s: &str) {
        if s.is_empty() {
            return;
        }
        let (bold, italic, underline, strike) = (
            self.look.bold > 0,
            self.look.italic > 0,
            self.look.underline > 0,
            self.look.strike > 0,
        );
        let line = self.lines.last_mut().expect("there is always a line");
        if let Some(last) = line.last_mut()
            && last.bold == bold
            && last.italic == italic
            && last.underline == underline
            && last.strike == strike
            && !last.formula
            && !last.icon
        {
            last.text.push_str(s);
            return;
        }
        line.push(Span {
            text: s.to_string(),
            bold,
            italic,
            underline,
            strike,
            formula: false,
            icon: false,
        });
    }

    fn icon(&mut self, name: &str) {
        let line = self.lines.last_mut().expect("there is always a line");
        line.push(Span::of_icon(name));
    }

    fn formula(&mut self, source: String) {
        let line = self.lines.last_mut().expect("there is always a line");
        line.push(Span {
            text: source,
            bold: self.look.bold > 0,
            formula: true,
            ..Span::default()
        });
    }

    fn push_char(&mut self, c: char) {
        let mut buf = [0u8; 4];
        self.push(c.encode_utf8(&mut buf));
    }

    fn newline(&mut self) {
        self.lines.push(Vec::new());
    }

    fn finish(mut self) -> RichText {
        // Outer blank lines carry nothing.
        while self.lines.len() > 1 && self.lines.last().is_some_and(|l| line_is_blank(l)) {
            self.lines.pop();
        }
        while self.lines.len() > 1 && line_is_blank(&self.lines[0]) {
            self.lines.remove(0);
        }
        for line in &mut self.lines {
            if font::misleads(line.iter().map(|s| s.text.as_str())) {
                for span in line {
                    span.text = span.text.replace(font::is_direction_mark, "");
                }
            }
        }
        RichText { lines: self.lines }
    }
}

fn line_is_blank(line: &[Span]) -> bool {
    line.iter().all(|s| s.text.trim().is_empty())
}

/// Named character codes that labels may use as `#name;` or `&name;`.
const ENTITIES: &[(&str, char)] = &[
    ("amp", '&'),
    ("apos", '\''),
    ("colon", ':'),
    ("comma", ','),
    ("copy", '©'),
    ("deg", '°'),
    ("equals", '='),
    ("gt", '>'),
    ("hellip", '…'),
    ("infin", '∞'),
    ("laquo", '«'),
    ("larr", '←'),
    ("lt", '<'),
    ("mdash", '—'),
    ("nbsp", '\u{a0}'),
    ("ndash", '–'),
    ("num", '#'),
    ("quot", '"'),
    ("raquo", '»'),
    ("rarr", '→'),
    ("reg", '®'),
    ("semi", ';'),
    ("times", '×'),
    ("trade", '™'),
];

/// Reads a character code at the start of `s` (after `#` or `&`). Returns the
/// character and how many bytes of `s` it used, including the `;`.
fn entity(s: &str, numeric_hash: bool) -> Option<(char, usize)> {
    let end = s.bytes().take(12).position(|b| b == b';')?;
    let body = &s[..end];
    let decode = |digits: &str, radix: u32| {
        u32::from_str_radix(digits, radix)
            .ok()
            .and_then(char::from_u32)
            .filter(|c| !c.is_control())
    };
    let ch = if let Some(hex) = body.strip_prefix("#x").or_else(|| body.strip_prefix("#X")) {
        decode(hex, 16)?
    } else if let Some(dec) = body.strip_prefix('#') {
        decode(dec, 10)?
    } else if numeric_hash && !body.is_empty() && body.bytes().all(|b| b.is_ascii_digit()) {
        decode(body, 10)?
    } else {
        ENTITIES.iter().find(|(n, _)| *n == body)?.1
    };
    Some((ch, end + 1))
}

/// The name of an icon at the start of `s`, as in `fa:fa-car`.
fn icon_at(s: &str) -> Option<&str> {
    let rest = s.strip_prefix("fa")?;
    let rest = rest
        .strip_prefix(['b', 'k', 'l', 'r', 's', 'd'])
        .unwrap_or(rest);
    let rest = rest.strip_prefix(":fa-")?;
    let end = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
        .unwrap_or(rest.len());
    (end > 0).then(|| &s[..s.len() - rest.len() + end])
}

/// The source of a formula at the start of `s`, and how many bytes of `s`
/// it takes with the `$$` on both sides. A formula does not reach over a line
/// break, so that two sums of money are none.
fn formula_at(s: &str) -> Option<(&str, usize)> {
    let inner = s.strip_prefix("$$")?;
    let end = inner.find("$$")?;
    let source = &inner[..end];
    let broken = source
        .match_indices('<')
        .any(|(i, _)| read_tag(&source[i..]).is_some_and(|(tag, ..)| tag == "br"));
    (!source.trim().is_empty() && !broken).then_some((source, end + 4))
}

/// The formulas in a label, as they are written.
pub fn formulas(s: &str) -> impl Iterator<Item = &str> {
    let mut rest = s;
    std::iter::from_fn(move || {
        loop {
            rest = &rest[rest.find("$$")?..];
            if let Some((source, used)) = formula_at(rest) {
                rest = &rest[used..];
                return Some(source);
            }
            rest = &rest[2..];
        }
    })
}

/// Reads the source of a formula. Character codes such as `#lt;` stand for
/// their characters there too.
pub fn read_formula(source: &str) -> Result<formula::Formula, (String, Option<String>)> {
    formula::parse(&formula_source(source))
}

fn formula_source(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(i) = rest.find(['#', '&']) {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        if let Some((ch, used)) = entity(&rest[1..], rest.starts_with('#')) {
            out.push(ch);
            rest = &rest[1 + used..];
        } else {
            out.push_str(&rest[..1]);
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

/// Turns every `\\n` into a line break, except in formulas, where it begins
/// commands such as `\\nu`.
pub fn with_breaks(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find(['$', '\\']) {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let used = if let Some((_, used)) = formula_at(rest) {
            out.push_str(&rest[..used]);
            used
        } else if rest.starts_with("\\n") {
            out.push('\n');
            2
        } else {
            out.push_str(&rest[..1]);
            1
        };
        rest = &rest[used..];
    }
    out.push_str(rest);
    out
}

/// Whether a text has marks of Markdown that change how it looks.
pub fn marked(s: &str) -> bool {
    s.contains(['*', '_', '~'])
        && RichText::parse(s, true)
            .lines
            .iter()
            .flatten()
            .any(|span| span.bold || span.italic || span.strike)
}

impl RichText {
    /// Plain text without any markup, one line per line of `s`.
    pub fn plain(s: &str) -> Self {
        let mut b = Builder::new();
        for (i, line) in s.split('\n').enumerate() {
            if i > 0 {
                b.newline();
            }
            b.push(line);
        }
        b.finish()
    }

    /// Reads a label. With `markdown`, `**bold**`, `*italic*`, `_italic_`
    /// and `~~strike~~` are understood and line ends break the line.
    pub fn parse(raw: &str, markdown: bool) -> Self {
        let mut b = Builder::new();
        let mut md_bold = false;
        let mut md_italic_star = false;
        let mut md_italic_under = false;
        let mut md_strike = false;
        let mut skip_until: Option<&'static str> = None;
        let mut rest = raw;
        let mut prev: Option<char> = None;
        while let Some(c) = rest.chars().next() {
            let clen = c.len_utf8();
            if let Some(close) = skip_until {
                // Inside <script> or <style>: nothing is kept.
                if rest
                    .as_bytes()
                    .get(..close.len())
                    .is_some_and(|head| head.eq_ignore_ascii_case(close.as_bytes()))
                {
                    skip_until = None;
                    rest = &rest[close.len()..];
                } else {
                    rest = &rest[clen..];
                }
                continue;
            }
            match c {
                '<' => {
                    // Something in angle brackets that is no HTML tag is
                    // text, such as the <String> of List<String>.
                    if let Some((tag, closing, used)) =
                        read_tag(rest).filter(|(tag, _, _)| HTML_TAGS.contains(&tag.as_str()))
                    {
                        rest = &rest[used..];
                        let step = |v: &mut u8| {
                            if closing {
                                *v = v.saturating_sub(1);
                            } else {
                                *v = v.saturating_add(1);
                            }
                        };
                        match tag.as_str() {
                            "br" => b.newline(),
                            "b" | "strong" => step(&mut b.look.bold),
                            "i" | "em" => step(&mut b.look.italic),
                            "u" | "ins" => step(&mut b.look.underline),
                            "s" | "strike" | "del" => step(&mut b.look.strike),
                            "script" if !closing => skip_until = Some("</script>"),
                            "style" if !closing => skip_until = Some("</style>"),
                            "p" | "div" | "li" if closing => b.newline(),
                            _ => {}
                        }
                        prev = None;
                        continue;
                    }
                    b.push_char('<');
                }
                'f' if !prev.is_some_and(char::is_alphanumeric) && icon_at(rest).is_some() => {
                    let name = icon_at(rest).unwrap_or_default();
                    b.icon(name);
                    rest = &rest[name.len()..];
                    prev = Some('f');
                    continue;
                }
                '$' => {
                    // What cannot be read as a formula stays as it is.
                    if let Some((source, used)) = formula_at(rest)
                        && read_formula(source).is_ok()
                    {
                        b.formula(formula_source(source));
                        rest = &rest[used..];
                        prev = Some('$');
                        continue;
                    }
                    b.push_char('$');
                }
                '#' | '&' => {
                    if let Some((ch, used)) = entity(&rest[1..], c == '#') {
                        b.push_char(ch);
                        rest = &rest[1 + used..];
                        prev = Some(ch);
                        continue;
                    }
                    b.push_char(c);
                }
                '\n' => b.newline(),
                '\r' => {}
                '\\' if rest[1..].starts_with('n') => {
                    b.newline();
                    rest = &rest[2..];
                    prev = None;
                    continue;
                }
                '\\' if markdown && rest[1..].starts_with(['*', '_', '~', '`', '\\']) => {
                    let next = rest[1..].chars().next().unwrap_or('\\');
                    b.push_char(next);
                    rest = &rest[1 + next.len_utf8()..];
                    prev = Some(next);
                    continue;
                }
                '*' if markdown => {
                    let double = rest[1..].starts_with('*');
                    let after = rest[if double { 2 } else { 1 }..].chars().next();
                    let opening = after.is_some_and(|a| !a.is_whitespace());
                    let closing = prev.is_some_and(|p| !p.is_whitespace());
                    if double && (md_bold && closing || !md_bold && opening) {
                        md_bold = !md_bold;
                        b.look.bold = if md_bold {
                            b.look.bold.saturating_add(1)
                        } else {
                            b.look.bold.saturating_sub(1)
                        };
                        rest = &rest[2..];
                        continue;
                    }
                    if !double && (md_italic_star && closing || !md_italic_star && opening) {
                        md_italic_star = !md_italic_star;
                        b.look.italic = if md_italic_star {
                            b.look.italic.saturating_add(1)
                        } else {
                            b.look.italic.saturating_sub(1)
                        };
                        rest = &rest[1..];
                        continue;
                    }
                    b.push_char('*');
                }
                '_' if markdown => {
                    let double = rest[1..].starts_with('_');
                    let n = if double { 2 } else { 1 };
                    let after = rest[n..].chars().next();
                    let word_before = prev.is_some_and(char::is_alphanumeric);
                    let word_after = after.is_some_and(char::is_alphanumeric);
                    let on = if double { md_bold } else { md_italic_under };
                    let can_open = !on && !word_before && after.is_some_and(|a| !a.is_whitespace());
                    let can_close = on && !word_after && prev.is_some_and(|p| !p.is_whitespace());
                    if can_open || can_close {
                        if double {
                            md_bold = !md_bold;
                            b.look.bold = if md_bold {
                                b.look.bold.saturating_add(1)
                            } else {
                                b.look.bold.saturating_sub(1)
                            };
                        } else {
                            md_italic_under = !md_italic_under;
                            b.look.italic = if md_italic_under {
                                b.look.italic.saturating_add(1)
                            } else {
                                b.look.italic.saturating_sub(1)
                            };
                        }
                        rest = &rest[n..];
                        continue;
                    }
                    b.push_char('_');
                }
                '~' if markdown && rest[1..].starts_with('~') => {
                    md_strike = !md_strike;
                    b.look.strike = if md_strike {
                        b.look.strike.saturating_add(1)
                    } else {
                        b.look.strike.saturating_sub(1)
                    };
                    rest = &rest[2..];
                    continue;
                }
                _ => b.push_char(c),
            }
            prev = Some(c);
            rest = &rest[clen..];
        }
        b.finish()
    }

    /// The label as plain characters, lines joined with a space.
    pub fn to_plain(&self) -> String {
        self.lines
            .iter()
            .map(|l| {
                l.iter()
                    .filter(|s| !s.icon)
                    .map(|s| s.text.as_str())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Whether there is nothing to show.
    pub fn is_empty(&self) -> bool {
        self.lines.iter().all(|l| line_is_blank(l))
    }
}

/// The HTML tags that are understood or dropped. The list is sorted.
const HTML_TAGS: &[&str] = &[
    "a",
    "abbr",
    "audio",
    "b",
    "big",
    "blockquote",
    "body",
    "br",
    "button",
    "canvas",
    "center",
    "code",
    "del",
    "div",
    "em",
    "embed",
    "font",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "hr",
    "html",
    "i",
    "iframe",
    "img",
    "input",
    "ins",
    "kbd",
    "li",
    "link",
    "mark",
    "meta",
    "object",
    "ol",
    "p",
    "pre",
    "s",
    "script",
    "small",
    "span",
    "strike",
    "strong",
    "style",
    "sub",
    "sup",
    "svg",
    "table",
    "tbody",
    "td",
    "th",
    "thead",
    "tr",
    "tt",
    "u",
    "ul",
    "video",
];

/// Reads an HTML-like tag at the start of `s`. Returns its lower-case name,
/// whether it is a closing tag, and its length in bytes.
fn read_tag(s: &str) -> Option<(String, bool, usize)> {
    let bytes = s.as_bytes();
    let mut i = 1;
    let closing = bytes.get(i) == Some(&b'/');
    if closing {
        i += 1;
    }
    let start = i;
    while i < bytes.len() && i - start < 16 && bytes[i].is_ascii_alphanumeric() {
        i += 1;
    }
    if i == start || !bytes[start].is_ascii_alphabetic() {
        return None;
    }
    let name = s[start..i].to_ascii_lowercase();
    // The tag ends at the next '>' that is not too far away.
    let end = bytes[i..].iter().take(512).position(|b| *b == b'>')?;
    let between = &bytes[i..i + end];
    if !between.is_empty() && !(between[0].is_ascii_whitespace() || between[0] == b'/') {
        return None;
    }
    Some((name, closing, i + end + 1))
}

/// How text looks where a label does not say otherwise.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextStyle {
    /// The font size.
    pub size: f64,
    /// The colour.
    pub color: Color,
    /// Everything bold.
    pub bold: bool,
    /// Everything italic.
    pub italic: bool,
    /// The distance from one baseline to the next, as a multiple of the size.
    pub line_height: f64,
    /// Whether what is around the text grows with a formula that is wider
    /// than the line. Else the formula is set smaller.
    pub grows: bool,
}

impl TextStyle {
    /// Normal text.
    pub fn new(size: f64, color: Color) -> Self {
        Self {
            size,
            color,
            bold: false,
            italic: false,
            line_height: 1.5,
            grows: false,
        }
    }

    /// The same, where a wide formula makes its box wider.
    #[must_use]
    pub fn growing(mut self) -> Self {
        self.grows = true;
        self
    }

    /// The same in bold.
    #[must_use]
    pub fn bold(mut self) -> Self {
        self.bold = true;
        self
    }

    /// The same in italic.
    #[must_use]
    pub fn italic(mut self) -> Self {
        self.italic = true;
        self
    }
}

/// A label broken into lines and measured.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TextBlock {
    /// The lines.
    pub lines: Vec<BlockLine>,
    /// The width of the widest line.
    pub width: f64,
    /// The height of all lines.
    pub height: f64,
    /// The font size.
    pub size: f64,
    /// The distance from one baseline to the next.
    pub leading: f64,
}

/// One line of a measured label.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BlockLine {
    /// The pieces.
    pub runs: Vec<TextRun>,
    /// The width.
    pub width: f64,
    /// How far the line reaches below its top.
    pub height: f64,
    /// How far the baseline is below the top of the line.
    pub baseline: f64,
    /// What a line with formulas is drawn with, seen from the start of its
    /// baseline. Its runs then only say in words what stands there.
    pub drawn: Vec<Item>,
}

struct Word {
    /// The formula that the word is, set.
    set: Option<Box<formula::Set>>,
    span: usize,
    text: String,
    width: f64,
    space_before: bool,
    /// Whether a line may begin with it though there is no space before it.
    parts: bool,
}

/// Sets an icon as a word of a line, a little higher than a capital letter.
fn icon_word(span: usize, name: &str, style: &TextStyle, space_before: bool) -> Option<Word> {
    let icon = icons::find(name)?;
    let size = style.size;
    let (high, below) = (1.1 * size, 0.2 * size);
    let width = (high * icon.ratio()).min(8.0 * size);
    let mut items = Vec::new();
    let r = Rect::new(0.0, below - high, width, high);
    icon.draw(r, style.color, &mut items);
    Some(Word {
        span,
        text: String::new(),
        width,
        space_before,
        parts: false,
        set: Some(Box::new(formula::Set {
            items,
            width,
            ascent: 0.88 * size,
            descent: below,
        })),
    })
}

/// Sets a formula as a word of a line. One that is wider than the line is set
/// smaller, because it cannot be broken.
fn formula_word(
    span: usize,
    source: &str,
    style: &TextStyle,
    max_width: Option<f64>,
    space_before: bool,
) -> Word {
    let read = formula::parse(source).ok();
    let made = read.as_ref().and_then(|f| {
        let at = |size: f64| formula::set(f, size, style.color, source.len());
        let set = at(style.size)?;
        // Nothing grows without end.
        let most = max_width.map(|w| if style.grows { 4.0 * w } else { w });
        match most {
            Some(max) if set.width > max && max > 0.0 => at(style.size * max / set.width),
            _ => Some(set),
        }
    });
    let text = read.map_or_else(|| source.to_string(), |f| f.words);
    Word {
        span,
        width: made.as_ref().map_or_else(
            || Fonts::get().width(&text, style.size, style.bold),
            |s| s.width,
        ),
        text,
        space_before,
        parts: false,
        set: made.map(Box::new),
    }
}

/// Puts a mark without width in front of a text whose first letter would
/// turn it the wrong way.
fn keep_direction(runs: &mut [TextRun], rtl: bool) {
    let text: String = runs.iter().map(|r| r.text.as_str()).collect();
    if font::starts_rtl(&text) != rtl
        && let Some(first) = runs.first_mut()
    {
        first
            .text
            .insert(0, if rtl { '\u{200f}' } else { '\u{200e}' });
    }
}

impl BlockLine {
    /// The same for a line in which the direction changes: a formula counts
    /// as one sign of the text around it, which says where it stands.
    fn with_turned_formulas(
        &mut self,
        sets: Vec<(usize, Box<formula::Set>)>,
        size: f64,
        rtl: bool,
    ) {
        const SIGN: char = '\u{fffc}';
        let fonts = Fonts::get();
        let (mut above, mut below) = (self.baseline, self.height - self.baseline);
        let mut sets: BTreeMap<usize, Box<formula::Set>> = sets.into_iter().collect();
        // The whole line, and which run each part of it is.
        let mut line = String::new();
        let mut parts: Vec<(Range<usize>, usize)> = Vec::new();
        for (i, run) in self.runs.iter().enumerate() {
            let from = line.len();
            if sets.contains_key(&i) {
                line.push(SIGN);
                parts.push((from..line.len(), i));
                // The space behind it is text.
                if run.text.ends_with(' ') {
                    line.push(' ');
                    parts.push((line.len() - 1..line.len(), i));
                }
            } else {
                line.push_str(&font::cleaned(&run.text));
                parts.push((from..line.len(), i));
            }
        }
        let mut x = 0.0;
        let mut drawn = Vec::new();
        for (range, back) in font::visual_parts(&line, rtl) {
            // What is cut out of the runs, and the formulas between.
            let mut pieces: Vec<(usize, &str)> = parts
                .iter()
                .filter_map(|(p, run)| {
                    let (from, to) = (p.start.max(range.start), p.end.min(range.end));
                    line.get(from..to)
                        .filter(|t| !t.is_empty())
                        .map(|t| (*run, t))
                })
                .collect();
            if back {
                pieces.reverse();
            }
            // Runs side by side stay one line of text.
            for group in pieces.chunk_by(|a, b| !a.1.contains(SIGN) && !b.1.contains(SIGN)) {
                let (first, text) = group[0];
                if text.contains(SIGN) {
                    let Some(set) = sets.remove(&first) else {
                        continue;
                    };
                    above = above.max(set.ascent + 0.2 * size);
                    below = below.max(set.descent + 0.2 * size);
                    for mut item in set.items {
                        item.shift(x, 0.0);
                        drawn.push(item);
                    }
                    x += set.width;
                    continue;
                }
                let mut runs: Vec<TextRun> = group
                    .iter()
                    .map(|(run, text)| TextRun {
                        text: (*text).to_string(),
                        width: fonts.width(text, size, self.runs[*run].bold),
                        ..self.runs[*run].clone()
                    })
                    .collect();
                if back {
                    runs.reverse();
                }
                let width = runs.iter().map(|r| r.width).sum();
                keep_direction(&mut runs, back);
                drawn.push(Item::Text(TextLine {
                    x,
                    y: 0.0,
                    anchor: Anchor::Start,
                    size,
                    width,
                    rotate: 0.0,
                    runs,
                }));
                x += width;
            }
        }
        self.height = above + below;
        self.baseline = above;
        self.drawn = drawn;
    }

    /// Puts the set formulas at the place of their runs, the other runs
    /// between them, and makes the line as high as they need.
    fn with_formulas(&mut self, sets: Vec<(usize, Box<formula::Set>)>, size: f64) {
        let mut sets = sets.into_iter().peekable();
        let mut x = 0.0;
        let mut words: Vec<TextRun> = Vec::new();
        let mut drawn = Vec::new();
        let flush = |words: &mut Vec<TextRun>, end: f64, drawn: &mut Vec<Item>| {
            let width: f64 = words.iter().map(|r| r.width).sum();
            if !words.is_empty() {
                drawn.push(Item::Text(TextLine {
                    x: end - width,
                    y: 0.0,
                    anchor: Anchor::Start,
                    size,
                    width,
                    rotate: 0.0,
                    runs: std::mem::take(words),
                }));
            }
        };
        let (mut above, mut below) = (self.baseline, self.height - self.baseline);
        for (i, run) in self.runs.iter().enumerate() {
            if let Some((_, set)) = sets.next_if(|(at, _)| *at == i) {
                flush(&mut words, x, &mut drawn);
                for mut item in set.items {
                    item.shift(x, 0.0);
                    drawn.push(item);
                }
                above = above.max(set.ascent + 0.2 * size);
                below = below.max(set.descent + 0.2 * size);
            } else {
                words.push(run.clone());
            }
            x += run.width;
        }
        flush(&mut words, x, &mut drawn);
        self.height = above + below;
        self.baseline = above;
        self.drawn = drawn;
    }
}

impl TextBlock {
    /// Breaks a label into lines no wider than `max_width` and measures it.
    pub fn layout(rich: &RichText, style: &TextStyle, max_width: Option<f64>) -> Self {
        let fonts = Fonts::get();
        let size = style.size;
        let leading = size * style.line_height;
        // The line's own height is centred in the leading.
        let baseline = (leading - (ASCENT + DESCENT) * size) / 2.0 + ASCENT * size;
        let mut lines = Vec::new();
        for src in &rich.lines {
            let look = |i: usize| -> (bool, bool) {
                (src[i].bold || style.bold, src[i].italic || style.italic)
            };
            // Split into words, remembering whether a space came before.
            let mut words: Vec<Word> = Vec::new();
            let mut pending_space = false;
            for (i, span) in src.iter().enumerate() {
                let mut cur = String::new();
                if span.icon {
                    // One that is not there is left out.
                    if let Some(word) = icon_word(i, &span.text, style, pending_space) {
                        words.push(word);
                        pending_space = false;
                    }
                    continue;
                }
                if span.formula {
                    words.push(formula_word(i, &span.text, style, max_width, pending_space));
                    pending_space = false;
                    continue;
                }
                let mut parts = false;
                let flush = |cur: &mut String,
                             pending: &mut bool,
                             parts: &mut bool,
                             words: &mut Vec<Word>| {
                    if !cur.is_empty() {
                        let width = fonts.width(cur, size, look(i).0);
                        words.push(Word {
                            set: None,
                            span: i,
                            text: std::mem::take(cur),
                            width,
                            space_before: *pending,
                            parts: std::mem::take(parts),
                        });
                        *pending = false;
                    }
                };
                // Where words written without spaces end, if that matters.
                let inner = match max_width {
                    Some(max)
                        if crate::words::is_needed(&span.text)
                            && fonts.width(&span.text, size, look(i).0) > max =>
                    {
                        crate::words::breaks_in(&span.text)
                    }
                    _ => Vec::new(),
                };
                let mut inner = inner.into_iter().peekable();
                for (at, ch) in span.text.char_indices() {
                    if inner.next_if_eq(&at).is_some() && !cur.is_empty() {
                        flush(&mut cur, &mut pending_space, &mut parts, &mut words);
                        parts = true;
                    }
                    if ch == ' ' || ch == '\t' {
                        flush(&mut cur, &mut pending_space, &mut parts, &mut words);
                        pending_space = true;
                    } else {
                        if max_width.is_some()
                            && cur
                                .chars()
                                .next_back()
                                .is_some_and(|c| font::may_part(c, ch))
                        {
                            flush(&mut cur, &mut pending_space, &mut parts, &mut words);
                            parts = true;
                        }
                        cur.push(ch);
                    }
                }
                flush(&mut cur, &mut pending_space, &mut parts, &mut words);
            }
            // Which way the whole text goes, not only the line it is broken to.
            let turning = words
                .iter()
                .any(|w| w.set.is_none() && font::turns(&w.text));
            let rtl = turning && {
                let first = words.iter().filter(|w| w.set.is_none());
                font::starts_rtl(&first.map(|w| w.text.as_str()).collect::<String>())
            };
            let space = |bold: bool| fonts.width(" ", size, bold);
            let mut line: Vec<Word> = Vec::new();
            let mut line_w = 0.0;
            let emit = |line: &mut Vec<Word>, lines: &mut Vec<BlockLine>| {
                let mut runs: Vec<TextRun> = Vec::new();
                let mut last_span = usize::MAX;
                let mut sets = Vec::new();
                for (wi, w) in line.iter_mut().enumerate() {
                    let (bold, italic) = look(w.span);
                    let gap = wi > 0 && w.space_before;
                    if w.span == last_span {
                        let run = runs.last_mut().expect("a run exists for the span");
                        if gap {
                            run.text.push(' ');
                        }
                        run.text.push_str(&w.text);
                    } else {
                        // The space belongs to the earlier run, so that an
                        // underline does not reach in front of its word.
                        if gap && let Some(prev) = runs.last_mut() {
                            prev.text.push(' ');
                        }
                        runs.push(TextRun {
                            text: w.text.clone(),
                            color: style.color,
                            bold,
                            italic,
                            underline: src[w.span].underline,
                            strike: src[w.span].strike,
                            width: 0.0,
                        });
                        last_span = w.span;
                        if let Some(set) = w.set.take() {
                            sets.push((runs.len() - 1, set));
                        }
                    }
                }
                let mut width = 0.0;
                for (i, r) in runs.iter_mut().enumerate() {
                    r.width = fonts.width(&r.text, size, r.bold);
                    if let Some((_, set)) = sets.iter().find(|(at, _)| *at == i) {
                        // The space after it belongs to the run.
                        let space = if r.text.ends_with(' ') {
                            fonts.width(" ", size, r.bold)
                        } else {
                            0.0
                        };
                        r.width = set.width + space;
                    }
                    width += r.width;
                }
                let count = runs.len();
                // A space at the very end of a line shows nothing.
                if let Some(last) = runs.last_mut()
                    && last.text.ends_with(' ')
                    && sets.last().is_none_or(|(at, _)| at + 1 != count)
                {
                    let trimmed = last.text.trim_end().to_string();
                    let w = fonts.width(&trimmed, size, last.bold);
                    width -= last.width - w;
                    last.width = w;
                    last.text = trimmed;
                }
                let mut made = BlockLine {
                    runs,
                    width,
                    height: leading,
                    baseline,
                    drawn: Vec::new(),
                };
                if !sets.is_empty() && turning {
                    made.with_turned_formulas(sets, size, rtl);
                } else if !sets.is_empty() {
                    made.with_formulas(sets, size);
                }
                if turning {
                    keep_direction(&mut made.runs, rtl);
                }
                lines.push(made);
                line.clear();
            };
            if words.is_empty() {
                lines.push(BlockLine {
                    height: leading,
                    baseline,
                    ..BlockLine::default()
                });
                continue;
            }
            for mut w in words {
                let sp = if line.is_empty() || !w.space_before {
                    0.0
                } else {
                    space(look(w.span).0)
                };
                if let Some(max) = max_width {
                    if !line.is_empty()
                        && line_w + sp + w.width > max
                        && (w.space_before || w.parts)
                    {
                        emit(&mut line, &mut lines);
                        line_w = 0.0;
                    }
                    // A single word wider than the line is cut into pieces.
                    // Each character is measured once and the pieces are
                    // filled from the front, so that the work grows with
                    // the length of the word and not with its square.
                    if line.is_empty()
                        && w.set.is_none()
                        && w.width > max
                        && w.text.chars().count() > 1
                    {
                        let bold = look(w.span).0;
                        let mut pieces: Vec<String> = Vec::new();
                        let mut piece = String::new();
                        let mut piece_w = 0.0;
                        let mut rest = w.text.as_str();
                        while !rest.is_empty() {
                            // Marks stay with their letter.
                            let (sign, tail) = rest.split_at(font::cluster(rest));
                            rest = tail;
                            let cw = fonts.width(sign, size, bold);
                            if !piece.is_empty() && piece_w + cw > max {
                                pieces.push(std::mem::take(&mut piece));
                                piece_w = 0.0;
                            }
                            piece.push_str(sign);
                            piece_w += cw;
                        }
                        for text in pieces {
                            line.push(Word {
                                set: None,
                                span: w.span,
                                width: fonts.width(&text, size, bold),
                                text,
                                space_before: false,
                                parts: false,
                            });
                            emit(&mut line, &mut lines);
                        }
                        w = Word {
                            set: None,
                            span: w.span,
                            width: fonts.width(&piece, size, bold),
                            text: piece,
                            space_before: false,
                            parts: false,
                        };
                    }
                }
                let sp = if line.is_empty() || !w.space_before {
                    0.0
                } else {
                    space(look(w.span).0)
                };
                line_w = if line.is_empty() {
                    w.width
                } else {
                    line_w + sp + w.width
                };
                line.push(w);
            }
            if !line.is_empty() {
                emit(&mut line, &mut lines);
            }
        }
        let width = lines.iter().map(|l| l.width).fold(0.0, f64::max);
        let height = lines.iter().map(|l| l.height).sum();
        Self {
            lines,
            width,
            height,
            size,
            leading,
        }
    }

    /// Measures a plain one-style label without breaking it.
    pub fn simple(text: &str, style: &TextStyle) -> Self {
        Self::layout(&RichText::plain(text), style, None)
    }

    /// Draws the text in another colour. Parts of a formula with a colour
    /// of their own keep it.
    pub fn recolor(&mut self, color: Color) {
        fn change(items: &mut [Item], from: Color, to: Color) {
            for item in items {
                match item {
                    Item::Group(g) => change(&mut g.items, from, to),
                    Item::Shape(s) => {
                        let line = s.stroke.as_mut().map(|s| &mut s.paint);
                        for paint in s.fill.as_mut().into_iter().chain(line) {
                            if *paint == from {
                                *paint = to;
                            }
                        }
                    }
                    Item::Text(t) => {
                        for run in &mut t.runs {
                            if run.color == from {
                                run.color = to;
                            }
                        }
                    }
                }
            }
        }
        for line in &mut self.lines {
            if let Some(first) = line.runs.first() {
                change(&mut line.drawn, first.color, color);
            }
            for run in &mut line.runs {
                run.color = color;
            }
        }
    }

    /// Whether there is nothing to draw.
    pub fn is_empty(&self) -> bool {
        self.lines.iter().all(|l| l.runs.is_empty())
    }

    /// Adds the lines to `out`. `at` is the top of the block and, depending on
    /// `anchor`, its left edge, middle or right edge.
    pub fn draw(&self, out: &mut Vec<Item>, at: Point, anchor: Anchor) {
        let mut top = at.y;
        for line in &self.lines {
            let y = top + line.baseline;
            top += line.height;
            if line.runs.is_empty() {
                continue;
            }
            if !line.drawn.is_empty() {
                let x = match anchor {
                    Anchor::Start => at.x,
                    Anchor::Middle => at.x - line.width / 2.0,
                    Anchor::End => at.x - line.width,
                };
                let mut items = line.drawn.clone();
                for item in &mut items {
                    item.shift(x, y);
                }
                out.push(Item::Group(Group {
                    items,
                    ..Group::default()
                }));
                continue;
            }
            out.push(Item::Text(TextLine {
                x: at.x,
                y,
                anchor,
                size: self.size,
                width: line.width,
                rotate: 0.0,
                runs: line.runs.clone(),
            }));
        }
    }

    /// Adds the lines to `out`, centred on `c` in both directions.
    pub fn draw_centered(&self, out: &mut Vec<Item>, c: Point) {
        self.draw(
            out,
            Point::new(c.x, c.y - self.height / 2.0),
            Anchor::Middle,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(r: &RichText) -> Vec<Vec<(String, bool, bool)>> {
        r.lines
            .iter()
            .map(|l| {
                l.iter()
                    .map(|s| (s.text.clone(), s.bold, s.italic))
                    .collect()
            })
            .collect()
    }

    #[test]
    fn reads_breaks_tags_and_codes() {
        let r = RichText::parse(
            "one<br/>two <b>bold</b> #quot;q#quot; &lt;x&gt; #35; a < b",
            false,
        );
        assert_eq!(
            texts(&r),
            vec![
                vec![("one".to_string(), false, false)],
                vec![
                    ("two ".to_string(), false, false),
                    ("bold".to_string(), true, false),
                    (" \"q\" <x> # a < b".to_string(), false, false)
                ],
            ]
        );
    }

    #[test]
    fn scripts_never_survive() {
        let r = RichText::parse(
            "a<script>alert(1)</script>b<img src=x onerror=alert(1)>c",
            false,
        );
        assert_eq!(r.to_plain(), "abc");
        let r = RichText::parse("a<SCRIPT>never closed", false);
        assert_eq!(r.to_plain(), "a");
    }

    #[test]
    fn reads_markdown() {
        let r = RichText::parse(
            "This **is** _Markdown_ and *this* too, 2 * 3 * 4 and snake_case",
            true,
        );
        assert_eq!(
            texts(&r),
            vec![vec![
                ("This ".to_string(), false, false),
                ("is".to_string(), true, false),
                (" ".to_string(), false, false),
                ("Markdown".to_string(), false, true),
                (" and ".to_string(), false, false),
                ("this".to_string(), false, true),
                (" too, 2 * 3 * 4 and snake_case".to_string(), false, false),
            ]]
        );
    }

    #[test]
    fn breaks_lines_to_fit() {
        let style = TextStyle::new(16.0, Color::BLACK);
        let r = RichText::parse("The quick brown fox jumps over the lazy dog", false);
        let one = TextBlock::layout(&r, &style, None);
        assert_eq!(one.lines.len(), 1);
        let b = TextBlock::layout(&r, &style, Some(120.0));
        assert!(b.lines.len() >= 3);
        assert!(b.width <= 120.0);
        let joined: Vec<String> = b
            .lines
            .iter()
            .map(|l| l.runs.iter().map(|r| r.text.as_str()).collect())
            .collect();
        assert_eq!(
            joined.join(" "),
            "The quick brown fox jumps over the lazy dog"
        );
    }

    #[test]
    fn cuts_words_that_are_too_long() {
        let style = TextStyle::new(16.0, Color::BLACK);
        let r = RichText::plain(&"x".repeat(100));
        let b = TextBlock::layout(&r, &style, Some(80.0));
        assert!(b.lines.len() > 5);
        assert!(b.width <= 80.0);
        let total: usize = b.lines.iter().map(|l| l.runs[0].text.len()).sum();
        assert_eq!(total, 100);
    }

    #[test]
    fn finds_formulas() {
        let all = |s: &'static str| formulas(s).collect::<Vec<_>>();
        assert_eq!(all("a $$x$$ b $$ y $$"), ["x", " y "]);
        assert!(all("$$ a<br/>b $$").is_empty());
        assert!(all("$$$$ and $").is_empty());
        assert_eq!(with_breaks("a\\nb $$\\nu$$ \\$\\n"), "a\nb $$\\nu$$ \\$\n");
        assert_eq!(formula_source("a #lt; b &amp; c # d"), "a < b & c # d");
        let r = RichText::parse("a $$x_1$$ b", true);
        assert_eq!(r.lines[0].len(), 3);
        assert!(r.lines[0][1].formula);
        // What cannot be read stays as it is.
        assert_eq!(
            RichText::parse("$$\\frac$$", false).to_plain(),
            "$$\\frac$$"
        );
    }
}
