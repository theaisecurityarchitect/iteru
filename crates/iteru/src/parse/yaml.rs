//! Reads YAML into an ordered value: blocks and flows, all five kinds of
//! text, anchors and aliases. Tags and keys that start with `?` are refused.

use std::collections::{HashMap, HashSet};

use serde_json::Number;

use super::{Cursor, excerpt};
use crate::data::Data;
use crate::error::{Error, Result};
use crate::limits::Limits;

struct Yaml<'a, 'c, 'l> {
    c: &'c mut Cursor<'a>,
    limits: &'l Limits,
    /// Where the line of the cursor starts.
    line: usize,
    anchors: HashMap<String, (Data, usize, usize)>,
    /// Values and characters made so far, those of aliases included.
    values: usize,
    chars: usize,
}

fn fail<T>(c: &Cursor<'_>, at: usize, message: impl Into<String>, hint: &str) -> Result<T> {
    Err(Error::input(c.problem_at(at, message).hint(hint)))
}

/// The number of values in a value, and the characters of its texts.
fn weight(d: &Data) -> (usize, usize) {
    let add = |(a, b): (usize, usize), (c, d): (usize, usize)| (a + c, b + d);
    match d {
        Data::Text(t) => (1, t.len()),
        Data::List(a) => a.iter().map(weight).fold((1, 0), add),
        Data::Object(o) => o
            .iter()
            .map(|(k, v)| add((0, k.len()), weight(v)))
            .fold((1, 0), add),
        _ => (1, 0),
    }
}

/// What a word without quotes stands for.
fn plain(word: &str) -> Data {
    match word {
        "" | "~" | "null" | "Null" | "NULL" => return Data::Null,
        "true" | "True" | "TRUE" => return Data::Bool(true),
        "false" | "False" | "FALSE" => return Data::Bool(false),
        _ => {}
    }
    let text = || Data::Text(word.to_string());
    for (mark, radix) in [("0x", 16), ("0o", 8)] {
        if let Some(digits) = word.strip_prefix(mark)
            && digits.chars().all(|c| c.is_digit(radix))
        {
            return u64::from_str_radix(digits, radix)
                .map_or_else(|_| text(), |n| Data::Number(n.into()));
        }
    }
    let digits = word.strip_prefix(['+', '-']).unwrap_or(word);
    if !digits.starts_with(|c: char| c.is_ascii_digit() || c == '.')
        || !digits.contains(|c: char| c.is_ascii_digit())
    {
        return text();
    }
    if digits.bytes().all(|b| b.is_ascii_digit()) {
        if let Ok(n) = word.parse::<i64>() {
            return Data::Number(n.into());
        }
        // A number that does not fit is kept as it is written.
        return digits
            .parse::<u64>()
            .ok()
            .filter(|_| !word.starts_with('-'))
            .map_or_else(text, |n| Data::Number(n.into()));
    }
    if !digits
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-'))
    {
        return text();
    }
    word.parse::<f64>()
        .ok()
        .and_then(Number::from_f64)
        .map_or_else(text, Data::Number)
}

/// Where the text without quotes at the start of `line` ends: at `: ` or at
/// a remark, in a flow also at its signs.
fn plain_end(line: &str, flow: bool) -> usize {
    let bytes = line.as_bytes();
    let blank = |i: usize| {
        bytes
            .get(i)
            .is_none_or(|b| matches!(b, b' ' | b'\t' | b'\n'))
    };
    for (i, b) in bytes.iter().enumerate() {
        let ends = match b {
            b':' => {
                blank(i + 1)
                    || flow
                        && bytes
                            .get(i + 1)
                            .is_some_and(|b| matches!(b, b',' | b'[' | b']' | b'{' | b'}'))
            }
            b'#' => i == 0 || blank(i - 1),
            b',' | b'[' | b']' | b'{' | b'}' => flow,
            b'\n' => true,
            _ => false,
        };
        if ends {
            return i;
        }
    }
    bytes.len()
}

impl Yaml<'_, '_, '_> {
    fn column(&self) -> usize {
        self.c.pos() - self.line
    }

    fn fail<T>(&self, message: impl Into<String>, hint: &str) -> Result<T> {
        fail(self.c, self.c.pos(), message, hint)
    }

    /// Counts a value, or a copy of one.
    fn made(&mut self, values: usize, chars: usize) -> Result<()> {
        self.values += values;
        self.chars += chars;
        Limits::check(
            "the number of values",
            self.values,
            self.limits.max_nodes.saturating_mul(10),
        )?;
        Limits::check(
            "the number of characters of text",
            self.chars,
            self.limits.max_text_chars,
        )
    }

    /// Whether a remark may start here: only after a blank.
    fn after_blank(&self) -> bool {
        matches!(self.c.before(), None | Some(' ' | '\t' | '\n'))
    }

    /// Skips blanks and a remark up to the end of the line.
    fn rest_of_line(&mut self) -> Result<()> {
        self.c.skip_space();
        if self.c.peek() == Some('#') && self.after_blank() {
            self.c.take_line();
        }
        if self.c.at_line_end() {
            return Ok(());
        }
        let rest = excerpt(self.c.line_from(self.c.pos()));
        self.fail(
            format!("cannot read \"{rest}\" here"),
            "write one value on a line; a text that holds \": \" or \" #\" stands in quotes",
        )
    }

    /// Goes on to the next line that says something. Returns whether there is
    /// one, with the cursor at its first sign.
    fn next_line(&mut self) -> Result<bool> {
        loop {
            while self.c.peek() == Some('\n') {
                self.c.bump();
                self.line = self.c.pos();
            }
            self.c.take_while(|c| c == ' ');
            if self.c.at_end() {
                return Ok(false);
            }
            let rest = self.c.line_from(self.c.pos());
            if rest.starts_with("%%{") {
                return self.fail(
                    "settings cannot stand among the data",
                    "write them above the first line of the diagram",
                );
            }
            // Mermaid's remarks are none of YAML, but people write them.
            let start = rest.trim_start();
            if start.is_empty() || start.starts_with('#') || start.starts_with("%%") {
                self.c.take_line();
                continue;
            }
            if rest.starts_with('\t') {
                return self.fail("a line of YAML is not indented with tabs", "use spaces");
            }
            if self.column() == 0 && marker(rest) {
                return Ok(false);
            }
            return Ok(true);
        }
    }

    fn dash(&self) -> bool {
        let r = self.c.rest();
        r == "-" || r.starts_with("- ") || r.starts_with("-\n") || r.starts_with("-\t")
    }

    /// Reads the value after `key:`, after `- ` or at the start. What belongs
    /// to it stands further in than `parent`, the column of what it belongs
    /// to, or -1. `key` tells that it follows a key on the same line.
    fn value(&mut self, parent: isize, key: bool, depth: usize) -> Result<Data> {
        Limits::check("the nesting of the data", depth, self.limits.max_depth)?;
        let mut anchor: Option<String> = None;
        // After a key a block starts on the next line only.
        let mut fresh = !key;
        loop {
            self.c.skip_space();
            if self.c.at_line_end() || self.c.peek() == Some('#') {
                self.rest_of_line()?;
                let back = (self.c.pos(), self.line);
                let more = self.next_line()?;
                let col = self.column() as isize;
                // The parts of a list may stand right below their key.
                if !more || !(col > parent || key && col == parent && self.dash()) {
                    self.c.set_pos(back.0);
                    self.line = back.1;
                    self.made(1, 0)?;
                    return self.keep(anchor, Data::Null);
                }
                fresh = true;
            }
            match self.c.peek() {
                // An anchor before a key on the same line is the key's, not
                // the object's.
                Some('&') if self.is_key() => break,
                Some('&') => {
                    self.c.bump();
                    let name = self.mark()?;
                    if anchor.replace(name).is_some() {
                        return self.fail("a value has one anchor", "take one away");
                    }
                }
                Some('!') => {
                    return self.fail("tags are not read here", "write the value without !");
                }
                _ => break,
            }
        }
        let column = self.column();
        let out = match self.c.peek() {
            Some('|' | '>') => self.block_text(parent)?,
            _ if self.dash() => {
                if !fresh {
                    return self.fail(
                        "a list does not start on the line of its key",
                        "start it on the next line",
                    );
                }
                self.list(column, depth)?
            }
            Some('?')
                if plain_end(self.c.line_from(self.c.pos()), false) > 0
                    && self.c.rest()[1..].starts_with([' ', '\n']) =>
            {
                return self.fail(
                    "keys that start with ? are not read here",
                    "write key: value",
                );
            }
            _ => {
                if self.is_key() {
                    if !fresh {
                        return self.fail(
                            "a second key on one line",
                            "start the inner object on the next line, or put the text in quotes",
                        );
                    }
                    self.object(column, depth)?
                } else {
                    let v = self.scalar(parent, depth)?;
                    self.rest_of_line()?;
                    v
                }
            }
        };
        self.keep(anchor, out)
    }

    fn keep(&mut self, anchor: Option<String>, d: Data) -> Result<Data> {
        if let Some(name) = anchor {
            let (values, chars) = weight(&d);
            // The copy that is kept counts too.
            self.made(values, chars)?;
            self.anchors.insert(name, (d.clone(), values, chars));
        }
        Ok(d)
    }

    /// The name after & or *.
    fn mark(&mut self) -> Result<String> {
        let name = self.c.take_while(in_mark);
        if name.is_empty() {
            return self.fail("a name is missing here", "write it like &name and *name");
        }
        Ok(name.to_string())
    }

    fn alias(&mut self) -> Result<Data> {
        let at = self.c.pos();
        self.c.bump();
        let name = self.mark()?;
        let Some((d, values, chars)) = self.anchors.get(&name) else {
            let hint = crate::error::suggest(&name, self.anchors.keys().map(String::as_str));
            return fail(
                self.c,
                at,
                format!("there is no anchor \"{}\" above", excerpt(&name)),
                hint.as_deref()
                    .unwrap_or("write &name before the first value"),
            );
        };
        // Counted before it is copied.
        let (values, chars) = (*values, *chars);
        let total = self.values + values;
        Limits::check(
            "the number of values",
            total,
            self.limits.max_nodes.saturating_mul(10),
        )?;
        let d = d.clone();
        self.made(values, chars)?;
        Ok(d)
    }

    /// Whether a key starts here. Moves nothing.
    fn is_key(&self) -> bool {
        let mut c = self.c.clone();
        if c.eat("&") {
            c.take_while(in_mark);
            c.skip_space();
        }
        let line = c.line_from(c.pos());
        match line.chars().next() {
            Some(q @ ('"' | '\'')) => {
                c.bump();
                // A key in quotes ends on its line.
                loop {
                    match c.bump() {
                        Some('\\') if q == '"' => {
                            c.bump();
                        }
                        Some('\n') | None => return false,
                        Some(ch) if ch == q => {
                            if q == '\'' && c.peek() == Some('\'') {
                                c.bump();
                                continue;
                            }
                            c.skip_space();
                            let r = c.rest();
                            return r.starts_with(": ")
                                || r.starts_with(":\n")
                                || r.starts_with(":\t")
                                || r == ":";
                        }
                        _ => {}
                    }
                }
            }
            Some('[' | '{') | None => false,
            _ => line[plain_end(line, false)..].starts_with(':'),
        }
    }

    fn list(&mut self, column: usize, depth: usize) -> Result<Data> {
        let mut out = Vec::new();
        self.made(1, 0)?;
        loop {
            self.c.bump();
            // `- key: value` starts an object right here.
            out.push(self.value(column as isize, false, depth + 1)?);
            let back = (self.c.pos(), self.line);
            if !self.next_line()?
                || self.column() < column
                || self.column() == column && !self.dash()
            {
                self.c.set_pos(back.0);
                self.line = back.1;
                return Ok(Data::List(out));
            }
            if self.column() > column {
                return self.fail(
                    "this line is indented further than the list",
                    "give all parts of a list the same indent",
                );
            }
        }
    }

    fn object(&mut self, column: usize, depth: usize) -> Result<Data> {
        let mut out: Vec<(String, Data)> = Vec::new();
        let mut known = HashSet::new();
        let mut merged: Vec<(usize, Data)> = Vec::new();
        self.made(1, 0)?;
        loop {
            let mut anchor = None;
            if self.c.peek() == Some('&') {
                self.c.bump();
                anchor = Some(self.mark()?);
                self.c.skip_space();
            }
            let at = self.c.pos();
            let quoted = matches!(self.c.peek(), Some('"' | '\''));
            let key = if quoted {
                let t = self.quoted()?;
                self.c.skip_space();
                t
            } else {
                let line = self.c.line_from(at);
                let end = plain_end(line, false);
                self.c.set_pos(at + end);
                let key = line[..end].trim_end();
                if key.starts_with(['*', '&', '!']) {
                    return fail(
                        self.c,
                        at,
                        format!("cannot read the key \"{}\"", excerpt(key)),
                        "a key is a plain text or stands in quotes",
                    );
                }
                key.to_string()
            };
            if !self.c.eat(":") {
                return self.fail("a : is missing after this key", "write key: value");
            }
            self.made(0, key.len())?;
            if anchor.is_some() {
                let named = if quoted {
                    Data::Text(key.clone())
                } else {
                    plain(&key)
                };
                self.keep(anchor, named)?;
            }
            let v = self.value(column as isize, true, depth + 1)?;
            if key == "<<" && !quoted {
                merged.push((at, v));
            } else {
                self.add(&mut out, &mut known, key, v, at)?;
            }
            let back = (self.c.pos(), self.line);
            let more = self.next_line()?;
            if !more || self.column() < column || self.column() == column && !self.is_key() {
                if more && self.column() == column && !self.dash() {
                    let rest = excerpt(self.c.line_from(self.c.pos()));
                    return self.fail(
                        format!("\"{rest}\" is not a key with a value"),
                        "write key: value",
                    );
                }
                if more && self.column() == column {
                    return self.fail(
                        "a list cannot stand among the keys of an object",
                        "indent it, or give it a key",
                    );
                }
                self.c.set_pos(back.0);
                self.line = back.1;
                break;
            }
            if self.column() > column {
                return self.fail(
                    "this line is indented further than the keys around it",
                    "give all keys of an object the same indent",
                );
            }
        }
        self.merge(&mut out, &mut known, merged)?;
        Ok(Data::Object(out))
    }

    /// `<<: *base` adds the keys of base that are not given themselves.
    fn merge(
        &self,
        out: &mut Vec<(String, Data)>,
        known: &mut HashSet<String>,
        merged: Vec<(usize, Data)>,
    ) -> Result<()> {
        for (at, v) in merged {
            let parts = match v {
                Data::List(a) => a,
                one => vec![one],
            };
            for part in parts {
                let Data::Object(entries) = part else {
                    return fail(
                        self.c,
                        at,
                        "<< takes an object, or a list of objects",
                        "write it like <<: *base",
                    );
                };
                for (k, v) in entries {
                    if known.insert(k.clone()) {
                        out.push((k, v));
                    }
                }
            }
        }
        Ok(())
    }

    fn add(
        &self,
        out: &mut Vec<(String, Data)>,
        known: &mut HashSet<String>,
        key: String,
        v: Data,
        at: usize,
    ) -> Result<()> {
        if !known.insert(key.clone()) {
            return fail(
                self.c,
                at,
                format!(
                    "the key \"{}\" is written twice in one object",
                    excerpt(&key)
                ),
                "write every key of an object once",
            );
        }
        out.push((key, v));
        Ok(())
    }

    /// A value on its own: in quotes, a flow, an alias or plain words, which
    /// may go on in lines indented further than `parent`.
    fn scalar(&mut self, parent: isize, depth: usize) -> Result<Data> {
        match self.c.peek() {
            Some('"' | '\'') => {
                let t = self.quoted()?;
                self.made(1, t.len())?;
                Ok(Data::Text(t))
            }
            Some('[' | '{') => self.flow(depth),
            Some('*') => self.alias(),
            Some(ch @ ('@' | '`' | '%')) => self.fail(
                format!("a value cannot start with {ch}"),
                "put the text in quotes",
            ),
            _ => {
                let line = self.c.line_from(self.c.pos());
                let end = plain_end(line, false);
                let mut text = line[..end].trim_end().to_string();
                self.c.set_pos(self.c.pos() + end);
                let mut more = false;
                // A remark ends the text.
                while self.c.at_line_end() {
                    let back = (self.c.pos(), self.line);
                    let mut breaks = 0;
                    while self.c.peek() == Some('\n') {
                        self.c.bump();
                        self.line = self.c.pos();
                        self.c.skip_space();
                        breaks += 1;
                    }
                    let next = self.c.line_from(self.c.pos());
                    let stops = self.c.at_end()
                        || self.column() as isize <= parent
                        || next.starts_with('#')
                        || next.starts_with("%%")
                        || self.column() == 0 && marker(next);
                    if stops {
                        self.c.set_pos(back.0);
                        self.line = back.1;
                        break;
                    }
                    let end = plain_end(next, false);
                    if next[end..].starts_with(':') {
                        return self.fail(
                            "a key inside a text",
                            "give all keys of an object the same indent, or put the text in quotes",
                        );
                    }
                    if breaks > 1 {
                        text.push_str(&"\n".repeat(breaks - 1));
                    } else {
                        text.push(' ');
                    }
                    text.push_str(next[..end].trim_end());
                    self.c.set_pos(self.c.pos() + end);
                    more = true;
                }
                self.made(1, text.len())?;
                Ok(if more { Data::Text(text) } else { plain(&text) })
            }
        }
    }

    /// A text in quotes, which may go over lines.
    fn quoted(&mut self) -> Result<String> {
        let at = self.c.pos();
        let quote = self.c.bump().unwrap_or('"');
        let mut out = String::new();
        // Up to here nothing is trimmed: what was escaped stays.
        let mut keep = 0;
        loop {
            let Some(ch) = self.c.bump() else {
                return fail(
                    self.c,
                    at,
                    "this text is not closed",
                    &format!("end it with {quote}"),
                );
            };
            match ch {
                '\'' if quote == '\'' && self.c.peek() == Some('\'') => {
                    self.c.bump();
                    out.push('\'');
                }
                c if c == quote => return Ok(out),
                '\n' => {
                    self.line = self.c.pos();
                    let end = out[keep..].trim_end_matches([' ', '\t']).len() + keep;
                    out.truncate(end);
                    let mut breaks = 0;
                    loop {
                        self.c.skip_space();
                        if self.c.peek() != Some('\n') {
                            break;
                        }
                        self.c.bump();
                        self.line = self.c.pos();
                        breaks += 1;
                    }
                    if breaks == 0 {
                        out.push(' ');
                    } else {
                        out.push_str(&"\n".repeat(breaks));
                    }
                    keep = out.len();
                }
                '\\' if quote == '"' => {
                    let sign = self.c.pos() - 1;
                    let code = |n: usize, c: &mut Cursor<'_>| {
                        let hex = c.rest().get(..n)?;
                        let v = u32::from_str_radix(hex, 16).ok()?;
                        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                            return None;
                        }
                        c.set_pos(c.pos() + n);
                        Some(v)
                    };
                    let made = match self.c.bump() {
                        Some('0') => Some('\0'),
                        Some('a') => Some('\u{7}'),
                        Some('b') => Some('\u{8}'),
                        Some('t' | '\t') => Some('\t'),
                        Some('n') => Some('\n'),
                        Some('v') => Some('\u{b}'),
                        Some('f') => Some('\u{c}'),
                        Some('r') => Some('\r'),
                        Some('e') => Some('\u{1b}'),
                        Some('N') => Some('\u{85}'),
                        Some('_') => Some('\u{a0}'),
                        Some('L') => Some('\u{2028}'),
                        Some('P') => Some('\u{2029}'),
                        Some(c @ (' ' | '"' | '/' | '\\')) => Some(c),
                        Some('x') => code(2, self.c).and_then(char::from_u32),
                        Some('U') => code(8, self.c).and_then(char::from_u32),
                        Some('u') => match code(4, self.c) {
                            // Two halves of one sign, as JSON writes it.
                            Some(high @ 0xD800..=0xDBFF) if self.c.eat("\\u") => {
                                match code(4, self.c) {
                                    Some(low @ 0xDC00..=0xDFFF) => char::from_u32(
                                        0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00),
                                    ),
                                    _ => None,
                                }
                            }
                            other => other.and_then(char::from_u32),
                        },
                        Some('\n') => {
                            // The line goes on without a break.
                            self.line = self.c.pos();
                            self.c.skip_space();
                            keep = out.len();
                            continue;
                        }
                        _ => None,
                    };
                    let Some(made) = made else {
                        return fail(
                            self.c,
                            sign,
                            "a \\ with a sign that means nothing",
                            "write \\\\ for a \\ or use single quotes",
                        );
                    };
                    out.push(made);
                    keep = out.len();
                }
                c => out.push(c),
            }
        }
    }

    /// Skips blanks, line ends and remarks between the parts of a flow.
    fn flow_gap(&mut self) {
        loop {
            let start = self.c.before() == Some('\n');
            self.c.skip_space();
            match self.c.peek() {
                Some('\n') => {
                    self.c.bump();
                    self.line = self.c.pos();
                }
                Some('#') if self.after_blank() => {
                    self.c.take_line();
                }
                Some('%') if start && self.c.starts_with("%%") => {
                    self.c.take_line();
                }
                _ => return,
            }
        }
    }

    fn flow_value(&mut self, depth: usize) -> Result<Data> {
        match self.c.peek() {
            Some('[' | '{') => {
                Limits::check("the nesting of the data", depth + 1, self.limits.max_depth)?;
                self.flow(depth + 1)
            }
            Some('"' | '\'' | '*') => self.scalar(-1, depth),
            Some('&') => {
                self.c.bump();
                let name = self.mark()?;
                self.flow_gap();
                // Also keeps a long row of anchors from nesting calls.
                if self.c.peek() == Some('&') {
                    return self.fail("a value has one anchor", "take one away");
                }
                let v = self.flow_value(depth)?;
                self.keep(Some(name), v)
            }
            Some('!') => self.fail("tags are not read here", "write the value without !"),
            Some('?') if self.c.rest()[1..].starts_with([' ', '\n']) => self.fail(
                "keys that start with ? are not read here",
                "write key: value",
            ),
            _ => {
                let mut text = String::new();
                let mut lines = 0;
                loop {
                    // Not cut at the end of the line first: a long line of
                    // short values would be walked again for each.
                    let line = self.c.rest();
                    let end = plain_end(line, true);
                    let word = line[..end].trim_end();
                    if !word.is_empty() {
                        if lines > 0 {
                            text.push(' ');
                        }
                        text.push_str(word);
                        lines += 1;
                    }
                    self.c.set_pos(self.c.pos() + end);
                    if !self.c.at_line_end() || self.c.at_end() {
                        break;
                    }
                    self.flow_gap();
                }
                self.made(1, text.len())?;
                Ok(if lines > 1 {
                    Data::Text(text)
                } else {
                    plain(&text)
                })
            }
        }
    }

    /// `[a, b]` or `{a: 1, b: 2}`.
    fn flow(&mut self, depth: usize) -> Result<Data> {
        let at = self.c.pos();
        let object = self.c.bump() == Some('{');
        let close = if object { '}' } else { ']' };
        self.made(1, 0)?;
        let mut entries: Vec<(String, Data)> = Vec::new();
        let mut known = HashSet::new();
        let mut merged: Vec<(usize, Data)> = Vec::new();
        let mut list = Vec::new();
        loop {
            self.flow_gap();
            if self.c.peek() == Some(close) {
                self.c.bump();
                self.merge(&mut entries, &mut known, merged)?;
                return Ok(if object {
                    Data::Object(entries)
                } else {
                    Data::List(list)
                });
            }
            if self.c.at_end() {
                return fail(
                    self.c,
                    at,
                    "this bracket is not closed",
                    &format!("end it with {close}"),
                );
            }
            if self.c.peek() == Some(',') {
                return self.fail("a value is missing here", "take the comma away");
            }
            let first = self.c.pos();
            let quoted = matches!(self.c.peek(), Some('"' | '\''));
            let v = self.flow_value(depth)?;
            self.flow_gap();
            let mut pair = None;
            if self.c.peek() == Some(':') {
                let written = self.c.pos();
                let key = match (&v, quoted) {
                    (Data::Text(t), _) => t.clone(),
                    (Data::List(_) | Data::Object(_), _) => {
                        return fail(self.c, first, "a key is a text", "write key: value");
                    }
                    _ => excerpt_free(self.c, first, written),
                };
                self.c.bump();
                self.flow_gap();
                let v = if matches!(self.c.peek(), Some(',' | '}' | ']')) {
                    self.made(1, 0)?;
                    Data::Null
                } else {
                    self.flow_value(depth)?
                };
                pair = Some((key, v));
            }
            match (object, pair) {
                (true, Some((k, v))) if k == "<<" && !quoted => merged.push((first, v)),
                (true, Some((k, v))) => self.add(&mut entries, &mut known, k, v, first)?,
                (true, None) => {
                    let Some(k) = v.plain().filter(|_| v.parts().is_none()) else {
                        return fail(self.c, first, "a key is a text", "write key: value");
                    };
                    self.add(&mut entries, &mut known, k, Data::Null, first)?;
                }
                (false, Some(pair)) => {
                    self.made(1, 0)?;
                    list.push(Data::Object(vec![pair]));
                }
                (false, None) => list.push(v),
            }
            self.flow_gap();
            if !self.c.eat(",") && self.c.peek() != Some(close) && !self.c.at_end() {
                return self.fail(
                    format!("a , or {close} is missing here"),
                    "separate the parts with commas",
                );
            }
            if self.c.pos() == first {
                return self.fail("a value is missing here", "take the comma away");
            }
        }
    }

    /// `|` keeps the lines, `>` joins them.
    fn block_text(&mut self, parent: isize) -> Result<Data> {
        let folded = self.c.bump() == Some('>');
        let mut given = None;
        let mut ending = None;
        while let Some(ch) = self.c.peek() {
            match ch {
                '+' | '-' if ending.is_none() => ending = Some(ch),
                '1'..='9' if given.is_none() => given = ch.to_digit(10),
                _ => break,
            }
            self.c.bump();
        }
        self.rest_of_line()?;
        let base = parent.max(-1) + 1;
        let mut indent = given.map(|n| (parent.max(0) as usize) + n as usize);
        let mut lines: Vec<&str> = Vec::new();
        loop {
            let back = (self.c.pos(), self.line);
            if self.c.bump().is_none() {
                break;
            }
            if self.c.at_end() {
                // The end of the last line starts no line of its own.
                break;
            }
            self.line = self.c.pos();
            let line = self.c.line_from(self.c.pos());
            if base == 0 && marker(line) {
                self.c.set_pos(back.0);
                self.line = back.1;
                break;
            }
            let lead = line.len() - line.trim_start_matches(' ').len();
            let empty = line.trim().is_empty();
            let wanted = match indent {
                Some(n) => n,
                None if empty => 0,
                None => {
                    if (lead as isize) < base {
                        self.c.set_pos(back.0);
                        self.line = back.1;
                        break;
                    }
                    indent = Some(lead);
                    lead
                }
            };
            if !empty && (lead < wanted || (lead as isize) < base) {
                self.c.set_pos(back.0);
                self.line = back.1;
                break;
            }
            lines.push(if lead >= wanted && indent.is_some() {
                &line[wanted..]
            } else {
                ""
            });
            self.c.set_pos(self.c.pos() + line.len());
            if self.c.at_end() {
                break;
            }
        }
        let kept = lines
            .iter()
            .rposition(|l| !l.is_empty())
            .map_or(0, |i| i + 1);
        let mut text = String::new();
        if folded {
            let mut gaps = 0;
            let mut before: Option<&str> = None;
            for l in &lines[..kept] {
                if l.is_empty() {
                    gaps += 1;
                    continue;
                }
                if let Some(b) = before {
                    // Lines further in keep their breaks.
                    let deep = l.starts_with([' ', '\t']) || b.starts_with([' ', '\t']);
                    if deep {
                        text.push_str(&"\n".repeat(gaps + 1));
                    } else if gaps > 0 {
                        text.push_str(&"\n".repeat(gaps));
                    } else {
                        text.push(' ');
                    }
                } else {
                    text.push_str(&"\n".repeat(gaps));
                }
                text.push_str(l);
                before = Some(l);
                gaps = 0;
            }
        } else {
            text = lines[..kept].join("\n");
        }
        match ending {
            Some('-') => {}
            Some(_) => text.push_str(&"\n".repeat(lines.len() - kept + usize::from(kept > 0))),
            None if kept > 0 => text.push('\n'),
            None => {}
        }
        self.made(1, text.len())?;
        Ok(Data::Text(text))
    }
}

/// Whether a line parts documents from one another.
fn marker(line: &str) -> bool {
    ["---", "..."]
        .iter()
        .filter_map(|m| line.strip_prefix(m))
        .any(|rest| rest.is_empty() || rest.starts_with([' ', '\t']))
}

/// Whether a character can be part of the name of an anchor.
fn in_mark(c: char) -> bool {
    !c.is_whitespace() && !matches!(c, ',' | '[' | ']' | '{' | '}')
}

/// What was written between two places, without blanks around it.
fn excerpt_free(c: &Cursor<'_>, from: usize, to: usize) -> String {
    let mut c = c.clone();
    c.set_pos(from);
    c.rest()[..to - from].trim().to_string()
}

/// Reads the rest of the text as one YAML document.
pub(super) fn read(c: &mut Cursor<'_>, limits: &Limits) -> Result<Data> {
    let line = c.pos();
    let mut y = Yaml {
        c,
        limits,
        line,
        anchors: HashMap::new(),
        values: 0,
        chars: 0,
    };
    // The value may start on the line of the dashes, but no object can.
    let dashes = !y.next_line()? && y.c.eat("---");
    if !dashes {
        y.c.set_pos(line);
        y.line = line;
    }
    let start = (y.c.pos(), y.line);
    y.c.skip_space();
    if y.c.at_line_end() || y.c.peek() == Some('#') {
        y.rest_of_line()?;
        if !y.next_line()? {
            return y.fail("there is no data here", "write YAML below the first line");
        }
    }
    y.c.set_pos(start.0);
    y.line = start.1;
    if !dashes {
        y.next_line()?;
    }
    let d = y.value(-1, dashes, 0)?;
    if y.next_line()? {
        let rest = excerpt(y.c.line_from(y.c.pos()));
        return y.fail(
            format!("cannot read \"{rest}\" here"),
            "a document is one value; give all keys the same indent",
        );
    }
    if y.c.eat("...") {
        y.rest_of_line()?;
        if !y.next_line()? && y.c.at_end() {
            return Ok(d);
        }
    }
    if !y.c.at_end() {
        return y.fail("a second document", "draw each document on its own");
    }
    Ok(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn yaml(text: &str) -> Result<Data> {
        read(&mut Cursor::new(text), &Limits::default())
    }

    #[track_caller]
    fn same(text: &str, json: &str) {
        let d = yaml(text).unwrap_or_else(|e| panic!("{text}\n{e}"));
        assert_eq!(serde_json::to_string(&d).unwrap(), json, "{text}");
    }

    #[test]
    fn blocks() {
        same(
            "a: 1\nb:\n  c: x y # no\n  d: 'it''s'\ne:\n- 1\n- two\nf: ~",
            r#"{"a":1,"b":{"c":"x y","d":"it's"},"e":[1,"two"],"f":null}"#,
        );
        same(
            "- a: 1\n  b: 2\n-\n  - x\n  - - y\n    - z\n- \n- c:\n    d: 1",
            r#"[{"a":1,"b":2},["x",["y","z"]],null,{"c":{"d":1}}]"#,
        );
        same(
            "---\n# top\nname: Build\non:\n  push:\n    branches: [main, 'x y']\njobs:\n  - run: |\n      a\n        b\n\n      c\n    with: {k: v, n: 1, t}\n...\n",
            "{\"name\":\"Build\",\"on\":{\"push\":{\"branches\":[\"main\",\"x y\"]}},\"jobs\":[{\"run\":\"a\\n  b\\n\\nc\\n\",\"with\":{\"k\":\"v\",\"n\":1,\"t\":null}}]}",
        );
        same(
            "a: b\n  c\n\n  d\nurl: http://x.y/#z",
            "{\"a\":\"b c\\nd\",\"url\":\"http://x.y/#z\"}",
        );
        same("\"a b\": 1\n'c': 2\n1: x", r#"{"a b":1,"c":2,"1":"x"}"#);
        same("just text", r#""just text""#);
    }

    #[test]
    fn texts_and_numbers() {
        same(
            "a: |-\n  x\n\nb: >\n  one\n  two\n\n  three\n    deep\n  four\nc: |+\n  k\n\nd: |2\n    in\ne: >-\n  z",
            "{\"a\":\"x\",\"b\":\"one two\\nthree\\n  deep\\nfour\\n\",\"c\":\"k\\n\\n\",\"d\":\"  in\\n\",\"e\":\"z\"}",
        );
        same(
            r#"["\x41\u00e9\ud83d\ude00\n", 0x1F, 0o17, 1.5, -2e3, .5, 1.2.3, 2024-01-02, +7, "1", no]"#,
            "[\"A\u{e9}\u{1f600}\\n\",31,15,1.5,-2000.0,0.5,\"1.2.3\",\"2024-01-02\",7,\"1\",\"no\"]",
        );
        same("\"a\n  b\n\n  c \\\n  d\"", "\"a b\\nc d\"");
        same(
            "[a: 1, {b: [c\n d], \"e\":2}, ]",
            r#"[{"a":1},{"b":["c d"],"e":2}]"#,
        );
        same("99999999999999999999", "\"99999999999999999999\"");
    }

    #[test]
    fn anchors() {
        same(
            "base: &b {x: 1, y: 2}\nc:\n  <<: *b\n  y: 3\nd: *b\ne: &l\n  - 1\nf: *l",
            r#"{"base":{"x":1,"y":2},"c":{"y":3,"x":1},"d":{"x":1,"y":2},"e":[1],"f":[1]}"#,
        );
        // Copies of copies run into the limit, not into the memory.
        let mut text = String::from("a0: &a0 [x, x, x, x, x, x, x, x, x, x]\n");
        for i in 1..40 {
            text.push_str(&format!(
                "a{i}: &a{i} [{}]\n",
                vec![format!("*a{}", i - 1); 10].join(", ")
            ));
        }
        assert!(matches!(yaml(&text), Err(Error::Limit(_))));
    }

    #[test]
    fn mistakes_are_placed() {
        for (src, at, word) in [
            ("a: 1\na: 2", (2, 1), "twice"),
            ("{a: 1, a: 2}", (1, 8), "twice"),
            ("a: b: c", (1, 4), "second key"),
            ("a: 1\n  b: 2", (2, 3), "key inside a text"),
            ("a:\n  b: 1\n c: 2", (3, 2), "indent"),
            ("a: [1, 2", (1, 4), "not closed"),
            ("a: \"x", (1, 4), "not closed"),
            ("a: !!str x", (1, 4), "tags"),
            ("? a\n: b", (1, 1), "?"),
            ("a: *x", (1, 4), "anchor"),
            ("\ta: 1", (1, 1), "tabs"),
            ("a: 1\n- b", (2, 1), "list"),
            ("a: 1\nb", (2, 1), "not a key"),
            ("- a\nb: 1", (2, 1), "cannot read"),
            ("- a\n  - b: 1", (2, 3), "key inside"),
            ("a: - b", (1, 4), "does not start"),
            ("\"\\q\"", (1, 2), "means nothing"),
            ("a\n---\nb", (2, 1), "second document"),
            ("", (1, 1), "no data"),
            ("[a b] c", (1, 7), "cannot read"),
            ("[,]", (1, 2), "missing"),
        ] {
            let e = yaml(src).map(|d| panic!("{src}: {d:?}")).unwrap_err();
            let p = &e.problems()[0];
            assert!(p.message.contains(word), "{src}: {e}");
            assert_eq!((p.line, p.column), at, "{src}: {e}");
        }
    }
}
