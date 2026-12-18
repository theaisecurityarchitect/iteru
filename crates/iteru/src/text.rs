//! Labels: reading their markup, breaking them into lines and placing them.
//!
//! A label may hold line breaks (`<br>`), a little HTML-like markup for bold,
//! italic, underline and strike-through, character codes such as `#quot;`,
//! and, where the notation says so, Markdown. Every other tag is dropped:
//! labels are data and nothing in them is ever run.

use crate::font::{ASCENT, DESCENT, Fonts};
use crate::geom::{Color, Point};
use crate::scene::{Anchor, Item, TextLine, TextRun};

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
            .map(|l| l.iter().map(|s| s.text.as_str()).collect::<String>())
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
        }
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
}

struct Word {
    span: usize,
    text: String,
    width: f64,
    space_before: bool,
}

impl TextBlock {
    /// Breaks a label into lines no wider than `max_width` and measures it.
    pub fn layout(rich: &RichText, style: &TextStyle, max_width: Option<f64>) -> Self {
        let fonts = Fonts::get();
        let size = style.size;
        let leading = size * style.line_height;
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
                let flush = |cur: &mut String, pending: &mut bool, words: &mut Vec<Word>| {
                    if !cur.is_empty() {
                        let width = fonts.width(cur, size, look(i).0);
                        words.push(Word {
                            span: i,
                            text: std::mem::take(cur),
                            width,
                            space_before: *pending,
                        });
                        *pending = false;
                    }
                };
                for ch in span.text.chars() {
                    if ch == ' ' || ch == '\t' {
                        flush(&mut cur, &mut pending_space, &mut words);
                        pending_space = true;
                    } else {
                        cur.push(ch);
                    }
                }
                flush(&mut cur, &mut pending_space, &mut words);
            }
            let space = |bold: bool| fonts.width(" ", size, bold);
            let mut line: Vec<Word> = Vec::new();
            let mut line_w = 0.0;
            let emit = |line: &mut Vec<Word>, lines: &mut Vec<BlockLine>| {
                let mut runs: Vec<TextRun> = Vec::new();
                let mut last_span = usize::MAX;
                for (wi, w) in line.iter().enumerate() {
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
                    }
                }
                let mut width = 0.0;
                for r in &mut runs {
                    r.width = fonts.width(&r.text, size, r.bold);
                    width += r.width;
                }
                // A space at the very end of a line shows nothing.
                if let Some(last) = runs.last_mut()
                    && last.text.ends_with(' ')
                {
                    let trimmed = last.text.trim_end().to_string();
                    let w = fonts.width(&trimmed, size, last.bold);
                    width -= last.width - w;
                    last.width = w;
                    last.text = trimmed;
                }
                lines.push(BlockLine { runs, width });
                line.clear();
            };
            if words.is_empty() {
                lines.push(BlockLine::default());
                continue;
            }
            for mut w in words {
                let sp = if line.is_empty() || !w.space_before {
                    0.0
                } else {
                    space(look(w.span).0)
                };
                if let Some(max) = max_width {
                    if !line.is_empty() && line_w + sp + w.width > max && w.space_before {
                        emit(&mut line, &mut lines);
                        line_w = 0.0;
                    }
                    // A single word wider than the line is cut into pieces.
                    while line.is_empty() && w.width > max && w.text.chars().count() > 1 {
                        let bold = look(w.span).0;
                        // The longest start of the word that fits: found by
                        // doubling and then halving, so that a long word is
                        // not measured once for each of its characters.
                        let ends: Vec<usize> = w
                            .text
                            .char_indices()
                            .map(|(i, c)| i + c.len_utf8())
                            .collect();
                        let fits =
                            |k: usize| fonts.width(&w.text[..ends[k - 1]], size, bold) <= max;
                        let n = ends.len();
                        let mut over = 2;
                        while over < n && fits(over) {
                            over *= 2;
                        }
                        // `under` characters fit (or it is the single first
                        // one), `over` do not (or it is past the end).
                        let mut under = over / 2;
                        let mut over = over.min(n + 1);
                        while under + 1 < over {
                            let mid = under + (over - under) / 2;
                            if mid <= n && fits(mid) {
                                under = mid;
                            } else {
                                over = mid;
                            }
                        }
                        let cut = ends[under - 1];
                        if cut == 0 || cut >= w.text.len() {
                            break;
                        }
                        let head: String = w.text[..cut].to_string();
                        let tail: String = w.text[cut..].to_string();
                        line.push(Word {
                            span: w.span,
                            width: fonts.width(&head, size, bold),
                            text: head,
                            space_before: false,
                        });
                        emit(&mut line, &mut lines);
                        w = Word {
                            span: w.span,
                            width: fonts.width(&tail, size, bold),
                            text: tail,
                            space_before: false,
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
        let height = if lines.is_empty() {
            0.0
        } else {
            leading * lines.len() as f64
        };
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

    /// Whether there is nothing to draw.
    pub fn is_empty(&self) -> bool {
        self.lines.iter().all(|l| l.runs.is_empty())
    }

    /// Adds the lines to `out`. `at` is the top of the block and, depending on
    /// `anchor`, its left edge, middle or right edge.
    pub fn draw(&self, out: &mut Vec<Item>, at: Point, anchor: Anchor) {
        // The line's own height is centred in the leading.
        let extra = (self.leading - (ASCENT + DESCENT) * self.size) / 2.0;
        for (i, line) in self.lines.iter().enumerate() {
            if line.runs.is_empty() {
                continue;
            }
            out.push(Item::Text(TextLine {
                x: at.x,
                y: at.y + self.leading * i as f64 + extra + ASCENT * self.size,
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
}
