//! Reads the Mermaid notation.
//!
//! What all kinds of diagram share is handled here: the front matter, the
//! `%%{init: ...}%%` settings, comments, and finding out the kind. Nothing in
//! the text is run; settings are data and only the ones Iteru knows are used.

use serde_json::{Map, Value};

use crate::error::{Error, Problem, Result, suggest};
use crate::limits::Limits;
use crate::model::{Document, Meta};
use crate::validate;

mod agentflow;
mod architecture;
mod block;
mod c4;
mod class;
mod cynefin;
mod data;
mod embed;
mod er;
mod eventmodeling;
mod flowchart;
mod gantt;
mod gitgraph;
mod ishikawa;
mod journey;
mod kanban;
mod mindmap;
mod packet;
mod pie;
mod quadrant;
mod radar;
mod railroad;
mod requirement;
mod sankey;
mod sequence;
mod state;
mod timeline;
mod treemap;
mod treeview;
mod usecase;
mod venn;
mod wardley;
mod xychart;
mod yaml;
mod zenuml;

pub(crate) use state::MAX_REGIONS;

#[cfg(test)]
thread_local! {
    /// How many bytes were looked at for the ends of lines, for the tests.
    static SCANNED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A place in the text that is read character by character.
#[derive(Debug, Clone)]
pub(crate) struct Cursor<'a> {
    src: &'a str,
    pos: usize,
    /// A place whose line is known: (byte position, line counted from 0).
    /// Asking for the line of a later place counts on from here.
    known: std::cell::Cell<(usize, usize)>,
    /// A stretch without a line end, and where its line ends. A line of many
    /// statements is then not read to its end again for each of them.
    line: std::cell::Cell<(usize, usize)>,
}

impl<'a> Cursor<'a> {
    pub(crate) fn new(src: &'a str) -> Self {
        Self {
            src,
            pos: 0,
            known: std::cell::Cell::new((0, 0)),
            // Nothing is known yet: no place lies in this stretch.
            line: std::cell::Cell::new((usize::MAX, 0)),
        }
    }

    pub(crate) fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    pub(crate) fn pos(&self) -> usize {
        self.pos
    }

    pub(crate) fn set_pos(&mut self, pos: usize) {
        self.pos = pos.min(self.src.len());
    }

    pub(crate) fn at_end(&self) -> bool {
        self.pos >= self.src.len()
    }

    pub(crate) fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    pub(crate) fn starts_with(&self, s: &str) -> bool {
        self.rest().starts_with(s)
    }

    /// The character before the current place.
    pub(crate) fn before(&self) -> Option<char> {
        self.src[..self.pos].chars().next_back()
    }

    pub(crate) fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }

    pub(crate) fn eat(&mut self, s: &str) -> bool {
        if self.starts_with(s) {
            self.pos += s.len();
            true
        } else {
            false
        }
    }

    /// Eats a word if it is followed by something that cannot be part of it.
    pub(crate) fn eat_word(&mut self, word: &str) -> bool {
        if self.starts_with(word) {
            let after = self.rest()[word.len()..].chars().next();
            if after.is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '-')) {
                self.pos += word.len();
                return true;
            }
        }
        false
    }

    /// Skips spaces and tabs, not line ends.
    pub(crate) fn skip_space(&mut self) {
        while matches!(self.peek(), Some(' ' | '\t')) {
            self.pos += 1;
        }
    }

    /// Skips spaces, tabs and line ends.
    pub(crate) fn skip_blank(&mut self) {
        loop {
            while matches!(self.peek(), Some(' ' | '\t' | '\n')) {
                self.pos += 1;
            }
            if !self.at_remark() {
                break;
            }
            self.take_line();
        }
    }

    /// Whether the line ends here, with no remark in between.
    pub(crate) fn at_break(&self) -> bool {
        matches!(self.peek(), None | Some('\n'))
    }

    /// Whether a remark behind a statement starts here. Those on lines of
    /// their own are gone before anything is read.
    fn at_remark(&self) -> bool {
        self.starts_with("%%") && matches!(self.before(), Some(' ' | '\t'))
    }

    /// Whether the line or statement ends here.
    pub(crate) fn at_line_end(&self) -> bool {
        self.at_break() || self.at_remark()
    }

    /// Takes the rest of the line, without its end.
    pub(crate) fn take_line(&mut self) -> &'a str {
        let rest = self.rest();
        let end = rest.find('\n').unwrap_or(rest.len());
        self.pos += end;
        &rest[..end]
    }

    /// Takes characters while `f` holds.
    pub(crate) fn take_while(&mut self, mut f: impl FnMut(char) -> bool) -> &'a str {
        let rest = self.rest();
        let mut end = rest.len();
        for (i, c) in rest.char_indices() {
            if !f(c) {
                end = i;
                break;
            }
        }
        self.pos += end;
        &rest[..end]
    }

    /// The text from a byte position to the end of its line.
    pub(crate) fn line_from(&self, pos: usize) -> &'a str {
        let pos = pos.min(self.src.len());
        let (from, mut end) = self.line.get();
        if !(from..=end).contains(&pos) {
            let rest = &self.src[pos..];
            end = pos + rest.find('\n').unwrap_or(rest.len());
            self.line.set((pos, end));
            #[cfg(test)]
            SCANNED.with(|n| n.set(n.get() + end - pos));
        }
        &self.src[pos..end]
    }

    /// Line and column of a byte position, both counted from 1.
    pub(crate) fn line_col(&self, pos: usize) -> (usize, usize) {
        let pos = pos.min(self.src.len());
        let bytes = self.src.as_bytes();
        let (mut at, mut line) = self.known.get();
        if at > pos {
            (at, line) = (0, 0);
        }
        line += bytes[at..pos].iter().filter(|b| **b == b'\n').count();
        self.known.set((pos, line));
        let start = bytes[..pos]
            .iter()
            .rposition(|b| *b == b'\n')
            .map_or(0, |i| i + 1);
        let column = self.src.get(start..pos).map_or(0, |s| s.chars().count());
        (line + 1, column + 1)
    }

    /// A problem at the current place.
    pub(crate) fn problem(&self, message: impl Into<String>) -> Problem {
        self.problem_at(self.pos, message)
    }

    /// A problem at a byte position.
    pub(crate) fn problem_at(&self, pos: usize, message: impl Into<String>) -> Problem {
        let (line, col) = self.line_col(pos);
        Problem::at(line, col, message)
    }

    /// An error at the current place.
    pub(crate) fn fail<T>(&self, message: impl Into<String>, hint: Option<&str>) -> Result<T> {
        Err(Error::input(
            self.problem(message).hint_opt(hint.map(str::to_string)),
        ))
    }
}

/// Where in the text the parts of a diagram were written, by their place in
/// the JSON form. With it, what the checks find can be shown with its line.
#[derive(Debug, Default)]
pub(crate) struct Marks(std::collections::HashMap<String, usize>);

impl Marks {
    /// Notes that the part at `path` was written at `pos`.
    pub(crate) fn at(&mut self, path: String, pos: usize) {
        if self.0.len() < 100_000 {
            self.0.entry(path).or_insert(pos);
        }
    }

    /// Gives a place that was noted under another path its final one.
    pub(crate) fn rename(&mut self, from: &str, to: &str) {
        if let Some(pos) = self.0.remove(from) {
            self.0.insert(to.to_string(), pos);
        }
    }

    /// Where the part at `path`, or the part it belongs to, was written.
    fn find(&self, path: &str) -> Option<usize> {
        let mut p = path;
        loop {
            if let Some(&pos) = self.0.get(p) {
                return Some(pos);
            }
            match p.rfind('/') {
                Some(i) if i > 0 => p = &p[..i],
                _ => return None,
            }
        }
    }
}

/// Shows a piece of the input in an error message.
pub(crate) fn excerpt(s: &str) -> String {
    let line = s.lines().next().unwrap_or("");
    let mut out: String = line.chars().take(30).collect();
    if line.chars().count() > 30 {
        out.push('…');
    }
    out
}

/// The most classes one thing may have.
const MAX_CLASSES: usize = 32;

/// The names of classes in what a line gives to a list of things: each once,
/// with blanks or commas between them. Every thing of the list gets a copy,
/// so how many there are and how long they are is bounded here.
pub(crate) fn class_list(text: &str) -> Result<Vec<&str>> {
    let mut out: Vec<&str> = Vec::new();
    for name in text.split([',', ' ', '\t']).filter(|c| !c.is_empty()) {
        if !out.contains(&name) {
            Limits::check(
                "the number of classes in a line",
                out.len() + 1,
                MAX_CLASSES,
            )?;
            Limits::check("the length of the name of a class", name.len(), 400)?;
            out.push(name);
        }
    }
    Ok(out)
}

/// Cuts a list of names off the start of a line: names, bare or in double
/// quotes, with commas between them and spaces around the commas as one
/// likes. Returns them and what follows.
pub(crate) fn listed(line: &str) -> (Vec<&str>, &str) {
    let mut out = Vec::new();
    let mut rest = line.trim_start();
    loop {
        let inner = rest
            .strip_prefix('"')
            .and_then(|r| Some((&r[..r.find('"')?], r)));
        let name = match inner {
            Some((name, r)) => {
                rest = &r[name.len() + 1..];
                name.trim()
            }
            None => {
                let end = rest
                    .find(|ch: char| ch == ',' || ch.is_whitespace())
                    .unwrap_or(rest.len());
                let name = &rest[..end];
                rest = &rest[end..];
                name
            }
        };
        if !name.is_empty() {
            out.push(name);
        }
        match rest.trim_start().strip_prefix(',') {
            Some(r) => rest = r.trim_start(),
            None => return (out, rest.trim()),
        }
    }
}

/// Where the brace that `text` starts with is closed. Braces inside are
/// counted. Those in quotes are not, where a quote opens after a blank or a
/// sign and is closed on its line: the one in "don't" opens nothing.
pub(crate) fn closing_brace(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut before = ' ';
    let mut chars = text.char_indices();
    while let Some((i, ch)) = chars.next() {
        match quote {
            Some(q) => {
                if ch == '\\' && q == '"' {
                    chars.next();
                } else if ch == q {
                    quote = None;
                }
            }
            None => match ch {
                '"' | '\'' if !before.is_alphanumeric() => {
                    let line = &text[i + 1..];
                    let end = line.find([ch, '\n']);
                    quote = end.filter(|e| line[*e..].starts_with(ch)).map(|_| ch);
                }
                '{' => depth += 1,
                '}' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Some(i);
                    }
                }
                _ => {}
            },
        }
        before = ch;
    }
    None
}

/// A line without the remark at its end. A remark starts with `%%` after a
/// space, outside double quotes.
pub(crate) fn uncommented(line: &str) -> &str {
    let mut quoted = false;
    let mut space = true;
    for (i, ch) in line.char_indices() {
        if !quoted && space && line[i..].starts_with("%%") {
            return line[..i].trim_end();
        }
        quoted ^= ch == '"';
        space = ch.is_whitespace();
    }
    line
}

/// Removes quotes around a text, if it has them.
pub(crate) fn unquote(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2
        && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')))
    {
        &t[1..t.len() - 1]
    } else {
        t
    }
}

// ---------------------------------------------------------------------------
// Settings in the text
// ---------------------------------------------------------------------------

const MAX_SETTING_DEPTH: usize = 16;

/// Reads a value written like JSON, but also with single quotes, names
/// without quotes and commas at the end, as `%%{init: ...}%%` allows.
struct Loose<'a> {
    c: Cursor<'a>,
}

impl Loose<'_> {
    fn value(&mut self, depth: usize) -> Option<Value> {
        if depth > MAX_SETTING_DEPTH {
            return None;
        }
        self.c.skip_blank();
        match self.c.peek()? {
            '{' => {
                self.c.bump();
                let mut map = Map::new();
                loop {
                    self.c.skip_blank();
                    if self.c.eat("}") {
                        return Some(Value::Object(map));
                    }
                    let key = match self.c.peek()? {
                        '"' | '\'' => self.string()?,
                        _ => self
                            .c
                            .take_while(|c| c.is_alphanumeric() || c == '_' || c == '-' || c == '.')
                            .to_string(),
                    };
                    if key.is_empty() {
                        return None;
                    }
                    self.c.skip_blank();
                    if !self.c.eat(":") {
                        return None;
                    }
                    let v = self.value(depth + 1)?;
                    if map.len() < 256 {
                        map.insert(key, v);
                    }
                    self.c.skip_blank();
                    if !self.c.eat(",") {
                        self.c.skip_blank();
                        if self.c.eat("}") {
                            return Some(Value::Object(map));
                        }
                        return None;
                    }
                }
            }
            '[' => {
                self.c.bump();
                let mut list = Vec::new();
                loop {
                    self.c.skip_blank();
                    if self.c.eat("]") {
                        return Some(Value::Array(list));
                    }
                    let v = self.value(depth + 1)?;
                    if list.len() < 256 {
                        list.push(v);
                    }
                    self.c.skip_blank();
                    if !self.c.eat(",") {
                        self.c.skip_blank();
                        if self.c.eat("]") {
                            return Some(Value::Array(list));
                        }
                        return None;
                    }
                }
            }
            '"' | '\'' => self.string().map(Value::String),
            _ => {
                let word = self
                    .c
                    .take_while(|c| !matches!(c, ',' | '}' | ']' | '\n' | ':'))
                    .trim();
                if word.is_empty() {
                    return None;
                }
                Some(scalar(word))
            }
        }
    }

    fn string(&mut self) -> Option<String> {
        let quote = self.c.bump()?;
        let mut out = String::new();
        loop {
            let c = self.c.bump()?;
            if c == quote {
                return Some(out);
            }
            if c == '\\' {
                match self.c.bump()? {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    other => out.push(other),
                }
            } else {
                out.push(c);
            }
        }
    }
}

/// A word without quotes as the value it stands for.
fn scalar(word: &str) -> Value {
    match word {
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        "null" | "~" => Value::Null,
        _ => {
            if let Ok(i) = word.parse::<i64>() {
                return Value::from(i);
            }
            if let Ok(f) = word.parse::<f64>()
                && f.is_finite()
            {
                return Value::from(f);
            }
            Value::String(word.to_string())
        }
    }
}

/// Reads a loosely written value. `None` if it cannot be read.
pub(crate) fn loose_value(text: &str) -> Option<Value> {
    let mut l = Loose {
        c: Cursor::new(text),
    };
    let v = l.value(0)?;
    l.c.skip_blank();
    l.c.at_end().then_some(v)
}

/// Reads the front matter: nested `name: value` lines, the part of YAML that
/// diagrams use. Lines that cannot be read are reported.
fn front_matter(lines: &[&str], first_line: usize) -> Result<Map<String, Value>> {
    // (indent, map being filled, key under which it goes into its parent)
    let mut stack: Vec<(usize, Map<String, Value>, String)> = vec![(0, Map::new(), String::new())];
    let fold = |stack: &mut Vec<(usize, Map<String, Value>, String)>| {
        if let Some((_, map, key)) = stack.pop()
            && let Some(parent) = stack.last_mut()
        {
            parent.1.insert(key, Value::Object(map));
        }
    };
    let mut i = 0;
    while i < lines.len() {
        let raw = lines[i];
        let line_no = first_line + i;
        i += 1;
        let without_comment = match raw.find(" #") {
            Some(p) if !raw[..p].contains('"') && !raw[..p].contains('\'') => &raw[..p],
            _ => raw,
        };
        let trimmed = without_comment.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = raw.len() - raw.trim_start().len();
        while stack.len() > 1 && indent < stack.last().map_or(0, |s| s.0) {
            fold(&mut stack);
        }
        let Some((key, value)) = trimmed.split_once(':') else {
            return Err(Error::input(
                Problem::at(
                    line_no,
                    indent + 1,
                    format!("cannot read \"{}\" in the front matter", excerpt(trimmed)),
                )
                .hint("each line is written as name: value"),
            ));
        };
        let key = unquote(key).to_string();
        let value = value.trim();
        if value.is_empty() {
            // A nested map follows, more indented than this line.
            let next_indent = lines[i..]
                .iter()
                .find(|l| !l.trim().is_empty())
                .map_or(0, |l| l.len() - l.trim_start().len());
            if next_indent > indent {
                if stack.len() > MAX_SETTING_DEPTH {
                    return Err(Error::limit(
                        "the nesting of the front matter",
                        MAX_SETTING_DEPTH,
                    ));
                }
                stack.push((next_indent, Map::new(), key));
            } else if let Some(top) = stack.last_mut() {
                top.1.insert(key, Value::Null);
            }
            continue;
        }
        let v = if value == "|" || value == ">" || value == "|-" || value == ">-" {
            // A block of text: the more indented lines that follow.
            let mut text = String::new();
            while i < lines.len() {
                let l = lines[i];
                if !l.trim().is_empty() && l.len() - l.trim_start().len() <= indent {
                    break;
                }
                if !text.is_empty() {
                    text.push(if value.starts_with('|') { '\n' } else { ' ' });
                }
                text.push_str(l.trim());
                i += 1;
            }
            Value::String(text.trim_end().to_string())
        } else if value.starts_with(['{', '[', '"', '\'']) {
            loose_value(value).unwrap_or_else(|| Value::String(value.to_string()))
        } else {
            scalar(value)
        };
        if let Some(top) = stack.last_mut()
            && top.1.len() < 256
        {
            top.1.insert(key, v);
        }
    }
    while stack.len() > 1 {
        fold(&mut stack);
    }
    Ok(stack.pop().map(|s| s.1).unwrap_or_default())
}

/// Lays `over` on `base`; maps are merged, everything else is replaced.
fn merge(base: &mut Map<String, Value>, over: Map<String, Value>) {
    for (k, v) in over {
        match (base.get_mut(&k), v) {
            (Some(Value::Object(b)), Value::Object(o)) => merge(b, o),
            (_, v) => {
                base.insert(k, v);
            }
        }
    }
}

/// The text of a diagram with settings and comments taken out. Every line
/// keeps its number.
pub(crate) struct Prepared {
    /// The text that is left.
    pub text: String,
    /// Title and settings found on the way.
    pub meta: Meta,
}

/// Takes front matter, `%%{...}%%` settings and `%%` comments out of the text.
pub(crate) fn prepare(src: &str) -> Result<Prepared> {
    let src = src.strip_prefix('\u{feff}').unwrap_or(src);
    let normalized = src.replace("\r\n", "\n").replace('\r', "\n");
    let mut meta = Meta::default();
    let mut lines: Vec<&str> = normalized.split('\n').collect();
    let mut blank_until = 0;

    // Front matter: from a first line "---" to the next line "---".
    let first = lines.iter().position(|l| !l.trim().is_empty());
    if let Some(f) = first
        && lines[f].trim() == "---"
    {
        let Some(len) = lines[f + 1..].iter().position(|l| l.trim() == "---") else {
            return Err(Error::input(
                Problem::at(f + 1, 1, "the front matter that starts here is not closed")
                    .hint("end it with a line that holds only ---"),
            ));
        };
        let inner = &lines[f + 1..f + 1 + len];
        // It is YAML. What is not quite, but clear, is read loosely.
        let strict = yaml::read(&mut Cursor::new(&inner.join("\n")), &Limits::default())
            .ok()
            .and_then(|d| serde_json::to_value(&d).ok());
        let fm = match strict {
            Some(Value::Object(map)) => map,
            _ => front_matter(inner, f + 2)?,
        };
        for (k, v) in fm {
            match (k.as_str(), v) {
                ("title", Value::String(s)) => meta.title = Some(s),
                ("title", Value::Number(n)) => meta.title = Some(n.to_string()),
                ("config", Value::Object(o)) => merge(&mut meta.config, o),
                // The one setting that is written beside "config".
                ("displayMode", v @ Value::String(_)) => {
                    meta.config.entry("displayMode").or_insert(v);
                }
                _ => {}
            }
        }
        blank_until = f + len + 2;
    }
    for l in lines.iter_mut().take(blank_until) {
        *l = "";
    }
    let text = lines.join("\n");

    // Comments are lines that start with %%. Settings are written as
    // %%{init: {...}}%% at the start of a line and may run over several
    // lines. Both are replaced by spaces, so that every other character
    // keeps its line and column.
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    let mut started = false;
    let mut embeds = false;
    while pos < text.len() {
        let line_end = text[pos..].find('\n').map_or(text.len(), |i| pos + i);
        let line = &text[pos..line_end];
        let lead = line.len() - line.trim_start().len();
        if !started && !line[lead..].is_empty() && !line[lead..].starts_with("%%") {
            started = true;
            let word = line[lead..].split_whitespace().next().unwrap_or("");
            if matches!(word, "yaml" | "yaml-beta") {
                // A text of the data may have lines that only look like
                // remarks. Which are some is known when YAML is read.
                out.push_str(&text[pos..]);
                break;
            }
            embeds = word.starts_with("flowchart")
                || word.starts_with("stateDiagram")
                || word.starts_with("swimlane")
                || word == "graph";
        }
        if embeds && line[lead..].starts_with("mermaid") && embed::opens(line).is_some() {
            // What a diagram in a node has of its own stays with it.
            let body = (line_end + 1).min(text.len());
            match embed::closes(&text[body..]) {
                Some(len) => {
                    out.push_str(&text[pos..body + len]);
                    // The line that closes it starts with }.
                    let end = text[body + len..]
                        .find('\n')
                        .map_or(text.len(), |i| body + len + i + 1);
                    out.push_str(&text[body + len..end]);
                    pos = end;
                    continue;
                }
                // The reader says what is missing.
                None => embeds = false,
            }
        }
        if line[lead..].starts_with("%%{") {
            let start = pos + lead;
            let Some(len) = text[start..].find("}%%") else {
                let c = Cursor::new(&text);
                return Err(Error::input(
                    c.problem_at(start, "the settings that start with %%{ are not closed")
                        .hint("end them with }%%"),
                ));
            };
            let end = start + len + 3;
            let inner = text[start + 3..start + len].trim();
            if let Some((name, value)) = inner.split_once(':') {
                let name = name.trim();
                if name == "init" || name == "initialize" {
                    match loose_value(value.trim()) {
                        Some(Value::Object(o)) => merge(&mut meta.config, o),
                        _ => {
                            let c = Cursor::new(&text);
                            return Err(Error::input(
                                c.problem_at(start, "cannot read these settings")
                                    .hint("write them like %%{init: {\"theme\": \"forest\"}}%%"),
                            ));
                        }
                    }
                }
            } else if inner == "wrap" {
                meta.config.insert("wrap".into(), Value::Bool(true));
            }
            out.extend(
                text[pos..end]
                    .chars()
                    .map(|c| if c == '\n' { '\n' } else { ' ' }),
            );
            // What follows on the line is read as a line of its own.
            pos = end;
            continue;
        }
        // A comment is a whole line, as in Mermaid. Two percent signs after
        // other text on a line are text: "50 %% of the price".
        if !line[lead..].starts_with("%%") {
            out.push_str(line);
        }
        if line_end < text.len() {
            out.push('\n');
        }
        pos = line_end + 1;
    }
    Ok(Prepared { text: out, meta })
}

/// Says where a value of the diagram is in words, for a place that the checks
/// give as a JSON Pointer. Someone who wrote Mermaid text never saw the JSON.
/// The word the notation has for a key of the JSON form.
fn as_written(key: &str) -> String {
    match key {
        "week_start" => "weekday".to_string(),
        "x_axis" => "x-axis".to_string(),
        "y_axis" => "y-axis".to_string(),
        "top_right" => "quadrant-1".to_string(),
        "top_left" => "quadrant-2".to_string(),
        "bottom_left" => "quadrant-3".to_string(),
        "bottom_right" => "quadrant-4".to_string(),
        "from_group" | "to_group" => "{group}".to_string(),
        _ => {
            // tick_interval is written tickInterval.
            let mut out = String::with_capacity(key.len());
            let mut upper = false;
            for ch in key.chars() {
                if ch == '_' {
                    upper = true;
                } else if upper {
                    out.extend(ch.to_uppercase());
                    upper = false;
                } else {
                    out.push(ch);
                }
            }
            out
        }
    }
}

fn in_words(path: &str, doc: &Document) -> String {
    if let Some(setting) = path.strip_prefix("/config/") {
        let names: Vec<String> = (setting.split('/').take(16))
            .map(|seg| excerpt(&seg.replace("~1", "/").replace("~0", "~")))
            .collect();
        return format!("the setting \"{}\"", names.join("."));
    }
    let mut value = serde_json::from_str(&crate::json::to_json(doc)).unwrap_or(Value::Null);
    let mut words: Vec<String> = Vec::new();
    let mut list: Option<String> = None;
    for seg in path.split('/').skip(1).take(16) {
        let seg = seg.replace("~1", "/").replace("~0", "~");
        let next = match (&mut value, seg.parse::<usize>()) {
            (Value::Array(a), Ok(i)) if i < a.len() => a.swap_remove(i),
            (Value::Object(o), _) => o.remove(&seg).unwrap_or(Value::Null),
            _ => Value::Null,
        };
        match (seg.parse::<usize>(), list.take()) {
            (Ok(i), Some(name)) => {
                let one = if name == "series" {
                    // A radar chart calls them curves.
                    if matches!(doc.diagram, crate::model::Diagram::Radar(_)) {
                        "curve".to_string()
                    } else {
                        name.clone()
                    }
                } else if name == "axes" {
                    "axis".to_string()
                } else if name == "links" {
                    // A sankey diagram is made of flows, a treemap of parts.
                    "flow".to_string()
                } else if name == "children"
                    && matches!(doc.diagram, crate::model::Diagram::Mindmap(_))
                {
                    "branch".to_string()
                } else if matches!(doc.diagram, crate::model::Diagram::TreeView(_)) {
                    "line".to_string()
                } else if name == "children"
                    || (name == "nodes" && matches!(doc.diagram, crate::model::Diagram::Treemap(_)))
                {
                    "part".to_string()
                } else if let Some(stem) = name.strip_suffix("ies") {
                    format!("{stem}y")
                } else if let Some(stem) = name.strip_suffix("sses") {
                    format!("{stem}ss")
                } else {
                    name.strip_suffix('s').unwrap_or(&name).to_string()
                }
                .replace('_', " ");
                // The parts of a tree are found by their text.
                let keys: &[&str] = if matches!(one.as_str(), "part" | "branch" | "line" | "cause")
                {
                    &["label"]
                } else {
                    &["id", "name", "path"]
                };
                let named = keys
                    .iter()
                    .find_map(|k| next.get(*k).and_then(Value::as_str));
                let ends = (
                    next.get("from").and_then(Value::as_str),
                    next.get("to").and_then(Value::as_str),
                );
                words.push(match (named, ends) {
                    (Some(id), _) => format!("{one} \"{}\"", excerpt(id)),
                    (None, (Some(a), Some(b))) => format!(
                        "{one} {} (from \"{}\" to \"{}\")",
                        i + 1,
                        excerpt(a),
                        excerpt(b)
                    ),
                    _ => format!("{one} {}", i + 1),
                });
            }
            (_, pending) => {
                if let Some(name) = pending {
                    words.push(name);
                }
                if next.is_array() {
                    list = Some(seg);
                } else {
                    words.push(format!("\"{}\"", as_written(&seg)));
                }
            }
        }
        value = next;
    }
    if let Some(name) = list {
        words.push(if name == "links" {
            "the flows".to_string()
        } else {
            name
        });
    }
    words.join(", ")
}

/// The words a Mermaid diagram can start with, and the kind they mean.
/// `None` marks the one that has nothing to draw: `info` only shows which
/// version of Mermaid is running.
const HEADERS: &[(&str, Option<&str>)] = &[
    ("flowchart", Some("flowchart")),
    ("flowchart-elk", Some("flowchart")),
    ("graph", Some("flowchart")),
    ("sequenceDiagram", Some("sequence")),
    ("erDiagram", Some("er")),
    ("classDiagram", Some("class")),
    ("classDiagram-v2", Some("class")),
    ("stateDiagram", Some("state")),
    ("stateDiagram-v2", Some("state")),
    ("gantt", Some("gantt")),
    ("pie", Some("pie")),
    ("xychart", Some("xychart")),
    ("xychart-beta", Some("xychart")),
    ("quadrantChart", Some("quadrant")),
    ("radar-beta", Some("radar")),
    ("radar", Some("radar")),
    ("timeline", Some("timeline")),
    ("journey", Some("journey")),
    ("gitGraph", Some("gitgraph")),
    ("requirementDiagram", Some("requirement")),
    ("treeView", Some("treeview")),
    ("venn", Some("venn")),
    ("cynefin", Some("cynefin")),
    ("wardley", Some("wardley")),
    ("railroad", Some("railroad")),
    ("railroad-ebnf", Some("railroad")),
    ("railroad-ebnf-beta", Some("railroad")),
    ("railroad-abnf", Some("railroad")),
    ("railroad-abnf-beta", Some("railroad")),
    ("railroad-peg", Some("railroad")),
    ("railroad-peg-beta", Some("railroad")),
    ("swimlane-beta", Some("swimlane")),
    ("agentflow-beta", Some("agentflow")),
    ("json", Some("data")),
    ("json-beta", Some("data")),
    ("yaml", Some("data")),
    ("yaml-beta", Some("data")),
    ("usecase-beta", Some("usecase")),
    ("C4Context", Some("c4")),
    ("C4Container", Some("c4")),
    ("C4Component", Some("c4")),
    ("C4Dynamic", Some("c4")),
    ("C4Deployment", Some("c4")),
    ("sankey", Some("sankey")),
    ("sankey-beta", Some("sankey")),
    ("block", Some("block")),
    ("block-beta", Some("block")),
    ("packet", Some("packet")),
    ("packet-beta", Some("packet")),
    ("architecture", Some("architecture")),
    ("architecture-beta", Some("architecture")),
    ("kanban", Some("kanban")),
    ("mindmap", Some("mindmap")),
    ("treemap", Some("treemap")),
    ("treemap-beta", Some("treemap")),
    ("zenuml", Some("zenuml")),
    ("venn-beta", Some("venn")),
    ("ishikawa", Some("ishikawa")),
    ("ishikawa-beta", Some("ishikawa")),
    ("treeView-beta", Some("treeview")),
    ("wardley-beta", Some("wardley")),
    ("railroad-beta", Some("railroad")),
    ("usecase", Some("usecase")),
    ("swimlane", Some("swimlane")),
    ("cynefin-beta", Some("cynefin")),
    ("eventmodeling", Some("eventmodeling")),
    ("agentflow", Some("agentflow")),
    ("info", None),
];

/// Reads a diagram in the Mermaid notation and checks it.
pub fn parse(src: &str, limits: &Limits) -> Result<Document> {
    Limits::check(
        "the size of the input in bytes",
        src.len(),
        limits.max_input_bytes,
    )?;
    let Prepared { text, mut meta } = prepare(src)?;
    let mut c = Cursor::new(&text);
    c.skip_blank();
    if c.at_end() {
        return Err(Error::input(
            Problem::at(1, 1, "there is no diagram here")
                .hint("start with the kind, for example: flowchart TD"),
        ));
    }
    let word = c
        .clone()
        .take_while(|ch| ch.is_alphanumeric() || ch == '-' || ch == '_');
    let kind = HEADERS.iter().find(|(h, _)| *h == word);
    let mut marks = Marks::default();
    let diagram = match kind {
        Some((_, Some("flowchart"))) => flowchart::parse(&mut c, &mut meta, limits)?,
        Some((_, Some("sequence"))) => sequence::parse(&mut c, &mut meta, limits)?,
        Some((_, Some("zenuml"))) => zenuml::parse(&mut c, &mut meta, limits, &mut marks)?,
        Some((_, Some("er"))) => er::parse(&mut c, &mut meta, limits)?,
        Some((_, Some("class"))) => class::parse(&mut c, &mut meta, limits, &mut marks)?,
        Some((_, Some("state"))) => state::parse(&mut c, &mut meta, limits, &mut marks)?,
        Some((_, Some("pie"))) => pie::parse(&mut c, &mut meta, limits, &mut marks)?,
        Some((_, Some("gantt"))) => gantt::parse(&mut c, &mut meta, limits, &mut marks)?,
        Some((_, Some("xychart"))) => xychart::parse(&mut c, &mut meta, limits, &mut marks)?,
        Some((_, Some("quadrant"))) => quadrant::parse(&mut c, &mut meta, limits, &mut marks)?,
        Some((_, Some("radar"))) => radar::parse(&mut c, &mut meta, limits, &mut marks)?,
        Some((_, Some("timeline"))) => timeline::parse(&mut c, &mut meta, limits, &mut marks)?,
        Some((_, Some("journey"))) => journey::parse(&mut c, &mut meta, limits, &mut marks)?,
        Some((_, Some("packet"))) => packet::parse(&mut c, &mut meta, limits, &mut marks)?,
        Some((_, Some("kanban"))) => kanban::parse(&mut c, &mut meta, limits, &mut marks)?,
        Some((_, Some("c4"))) => c4::parse(&mut c, &mut meta, limits, &mut marks)?,
        Some((_, Some("usecase"))) => usecase::parse(&mut c, &mut meta, limits, &mut marks)?,
        Some((_, Some("data"))) => data::parse(&mut c, &mut meta, limits, &mut marks)?,
        Some((_, Some("agentflow"))) => agentflow::parse(&mut c, &mut meta, limits, &mut marks)?,
        Some((_, Some("swimlane"))) => flowchart::parse_lanes(&mut c, &mut meta, limits)?,
        Some((_, Some("railroad"))) => railroad::parse(&mut c, &mut meta, limits, &mut marks)?,
        Some((_, Some("wardley"))) => wardley::parse(&mut c, &mut meta, limits, &mut marks)?,
        Some((_, Some("eventmodeling"))) => {
            eventmodeling::parse(&mut c, &mut meta, limits, &mut marks)?
        }
        Some((_, Some("cynefin"))) => cynefin::parse(&mut c, &mut meta, limits, &mut marks)?,
        Some((_, Some("venn"))) => venn::parse(&mut c, &mut meta, limits, &mut marks)?,
        Some((_, Some("ishikawa"))) => ishikawa::parse(&mut c, &mut meta, limits, &mut marks)?,
        Some((_, Some("treeview"))) => treeview::parse(&mut c, &mut meta, limits, &mut marks)?,
        Some((_, Some("architecture"))) => {
            architecture::parse(&mut c, &mut meta, limits, &mut marks)?
        }
        Some((_, Some("block"))) => block::parse(&mut c, &mut meta, limits, &mut marks)?,
        Some((_, Some("requirement"))) => {
            requirement::parse(&mut c, &mut meta, limits, &mut marks)?
        }
        Some((_, Some("gitgraph"))) => gitgraph::parse(&mut c, &mut meta, limits, &mut marks)?,
        Some((_, Some("mindmap"))) => mindmap::parse(&mut c, &mut meta, limits, &mut marks)?,
        Some((_, Some("treemap"))) => treemap::parse(&mut c, &mut meta, limits, &mut marks)?,
        Some((_, Some("sankey"))) => sankey::parse(&mut c, &mut meta, limits, &mut marks)?,
        Some((name, _)) => {
            return Err(Error::input(
                c.problem(format!("\"{name}\" is not a diagram: it only shows the version of Mermaid, and there is no Mermaid in here"))
                    .hint(
                        "this build draws flowchart, sequenceDiagram, zenuml, erDiagram, classDiagram, stateDiagram, pie, gantt, xychart, quadrantChart, radar-beta, timeline, journey, packet, kanban, treemap, sankey, mindmap, gitGraph, requirementDiagram, block, architecture, treeView, ishikawa, venn, cynefin, eventmodeling, wardley, railroad, swimlane, agentflow, json, usecase and the C4 kinds (C4Context, C4Container, C4Component, C4Dynamic, C4Deployment)",
                    ),
            ));
        }
        None => {
            let shown = excerpt(word);
            let hint = suggest(word, HEADERS.iter().map(|(h, _)| *h)).unwrap_or_else(|| {
                "a diagram starts with its kind, for example: flowchart TD".into()
            });
            return Err(Error::input(
                c.problem(format!("\"{shown}\" is not a kind of diagram"))
                    .hint(hint),
            ));
        }
    };
    let doc = Document { meta, diagram };
    if let Err(e) = validate::check(&doc, limits) {
        // The checks name places as in JSON; say them in words here.
        return Err(match e {
            Error::Input(problems) => Error::Input(
                problems
                    .into_iter()
                    .map(|mut p| {
                        if p.line == 0 && !p.path.is_empty() {
                            let place = in_words(&p.path, &doc);
                            if !place.is_empty() {
                                p.message = format!("{place}: {}", p.message);
                            }
                            if let Some(pos) = marks.find(&p.path) {
                                (p.line, p.column) = c.line_col(pos);
                            }
                            p.path.clear();
                        }
                        p
                    })
                    .collect(),
            ),
            // A text that is too long: say where it was written.
            Error::Limit(message) => {
                let place = message
                    .split_once(" at /")
                    .and_then(|(head, tail)| Some((head, tail.split_once(" in characters")?)));
                match place {
                    Some((head, (path, tail))) => {
                        let path = format!("/{path}");
                        let words = in_words(&path, &doc);
                        let line = marks
                            .find(&path)
                            .map(|pos| format!("line {}: ", c.line_col(pos).0))
                            .unwrap_or_default();
                        Error::Limit(format!("{line}{head} of {words} in characters{tail}"))
                    }
                    None => Error::Limit(message),
                }
            }
            other => other,
        });
    }
    Ok(doc)
}

/// Reads `accTitle: ...`, `accDescr: ...` or `accDescr { ... }` if one starts
/// here. Returns whether it did.
pub(crate) fn accessibility(c: &mut Cursor<'_>, meta: &mut Meta) -> Result<bool> {
    let start = c.pos();
    if c.eat_word("accTitle") {
        c.skip_space();
        if c.eat(":") {
            meta.acc_title = Some(c.take_line().trim().to_string());
            return Ok(true);
        }
    } else if c.eat_word("accDescr") {
        c.skip_space();
        if c.eat(":") {
            meta.acc_descr = Some(c.take_line().trim().to_string());
            return Ok(true);
        }
        if c.eat("{") {
            let rest = c.rest();
            let Some(end) = rest.find('}') else {
                return c.fail("this description is not closed", Some("end it with }"));
            };
            let text: Vec<&str> = rest[..end]
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect();
            meta.acc_descr = Some(text.join("\n"));
            c.set_pos(c.pos() + end + 1);
            return Ok(true);
        }
    }
    c.set_pos(start);
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_of_a_line_is_looked_for_once() {
        let src = "a;b;c;d\nsecond\n\nlast";
        let c = Cursor::new(src);
        assert_eq!(c.line_from(0), "a;b;c;d");
        assert_eq!(c.line.get(), (0, 7));
        // Later places in the line are answered from what is known.
        assert_eq!(c.line_from(4), "c;d");
        assert_eq!(c.line_from(7), "");
        assert_eq!(c.line.get(), (0, 7));
        // Another line is looked at, before or behind.
        assert_eq!(c.line_from(8), "second");
        assert_eq!(c.line_from(10), "cond");
        assert_eq!(c.line.get(), (8, 14));
        assert_eq!(c.line_from(2), "b;c;d");
        assert_eq!(c.line_from(15), "");
        assert_eq!(c.line_from(16), "last");
        assert_eq!(c.line_from(99), "");
    }

    #[test]
    fn a_line_of_many_statements_is_not_read_again_for_each() {
        for (head, statement) in [("flowchart TD", "a;"), ("flowchart TD", "mermaid a;")] {
            let src = format!("{head}\n {}", statement.repeat(2_000));
            SCANNED.set(0);
            // Whether it is a diagram or not: the work is what counts.
            let _ = parse(&src, &Limits::default());
            assert!(
                SCANNED.get() <= 4 * src.len(),
                "{statement}: {}",
                SCANNED.get()
            );
        }
    }

    #[test]
    fn front_matter_and_init_set_the_config() {
        let src = "---\ntitle: My \"best\" chart\nconfig:\n  theme: forest\n  themeVariables:\n    primaryColor: \"#ff0000\"\n  flowchart:\n    curve: linear # comment\n---\n%%{init: {'theme': 'dark', 'flowchart': {nodeSpacing: 10,}}}%%\n%% a comment\nflowchart LR\n  A-->B\n";
        let p = prepare(src).unwrap();
        assert_eq!(p.meta.title.as_deref(), Some("My \"best\" chart"));
        assert_eq!(p.meta.config["theme"], "dark");
        assert_eq!(p.meta.config["themeVariables"]["primaryColor"], "#ff0000");
        assert_eq!(p.meta.config["flowchart"]["curve"], "linear");
        assert_eq!(p.meta.config["flowchart"]["nodeSpacing"], 10);
        // Line numbers survive.
        assert_eq!(
            p.text.lines().position(|l| l.starts_with("flowchart")),
            Some(11)
        );
    }

    #[test]
    fn unknown_kinds_get_a_suggestion() {
        let e = parse("flowchrat TD\nA-->B", &Limits::default()).unwrap_err();
        let p = &e.problems()[0];
        assert_eq!((p.line, p.column), (1, 1));
        assert_eq!(p.hint.as_deref(), Some("did you mean \"flowchart\"?"));
        let e = parse("\n\n  info\n", &Limits::default()).unwrap_err();
        assert_eq!((e.problems()[0].line, e.problems()[0].column), (3, 3));
        assert!(parse("", &Limits::default()).is_err());
        assert!(parse("---\ntitle: x\n", &Limits::default()).is_err());
        assert!(parse("%%{init: {", &Limits::default()).is_err());
    }

    #[test]
    fn loose_values() {
        assert_eq!(
            loose_value("{a: 1, 'b': \"x\", c: [true, 2.5,],}"),
            Some(serde_json::json!({"a": 1, "b": "x", "c": [true, 2.5]}))
        );
        assert_eq!(loose_value("{a: "), None);
        let deep = format!("{}1{}", "[".repeat(100), "]".repeat(100));
        assert_eq!(loose_value(&deep), None);
    }
}
