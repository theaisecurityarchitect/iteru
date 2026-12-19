//! Reads class diagrams: `classDiagram`.

use std::collections::HashMap;

use super::{Cursor, Marks, accessibility, class_list, excerpt, listed, unquote};
use crate::error::{Error, Result};
use crate::limits::Limits;
use crate::model::{
    Class, ClassDiagram, ClassNote, ClassRelation, Diagram, Direction, Member, Meta, Namespace,
    RelationEnd, RelationLine, Style, Visibility,
};

/// A link or a tip that waits for the end, when all classes are known.
struct Click {
    class: String,
    link: Option<String>,
    tooltip: Option<String>,
}

struct Parser<'a, 'c> {
    c: &'c mut Cursor<'a>,
    limits: &'c Limits,
    /// Where the statement that is read now starts.
    stmt: usize,
    marks: &'c mut Marks,
    d: ClassDiagram,
    index: HashMap<String, usize>,
    spaces: HashMap<String, usize>,
    /// The namespaces that are open, outermost first, each with the place
    /// its `{` is at.
    open: Vec<(usize, usize)>,
    /// Classes and namespaces that are inside a namespace already.
    placed: std::collections::HashSet<String>,
    members: usize,
    clicks: Vec<Click>,
}

/// Turns type parameters written with tildes into angle brackets:
/// `List~int~` is `List<int>`, `Map~K, List~V~~` is `Map<K, List<V>>`. A
/// text whose tildes do not pair up is left as it is.
pub(crate) fn generics(text: &str) -> String {
    if !text.contains('~') {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let word = |c: Option<&char>| c.is_some_and(|c| c.is_alphanumeric() || *c == '_');
    let mut out = String::with_capacity(text.len());
    let mut depth = 0usize;
    for (i, ch) in chars.iter().enumerate() {
        if *ch != '~' {
            out.push(*ch);
            continue;
        }
        let before = i.checked_sub(1).and_then(|k| chars.get(k));
        let opens = if depth == 0 {
            true
        } else {
            word(before) && word(chars.get(i + 1))
        };
        if opens {
            depth += 1;
            out.push('<');
        } else {
            depth -= 1;
            out.push('>');
        }
    }
    if depth == 0 { out } else { text.to_string() }
}

/// Reads one member as it is written in a class: `+int size`,
/// `-find(name) Item$` or `#draw()*`.
pub(crate) fn member(raw: &str) -> Option<Member> {
    let mut text = raw.trim();
    if text.is_empty() {
        return None;
    }
    let mut m = Member::default();
    if let Some(first) = text.chars().next()
        && let Some(v) = Visibility::from_sign(first)
        && text.len() > 1
    {
        m.visibility = Some(v);
        text = text[1..].trim_start();
    }
    let mark = |m: &mut Member, c: char| match c {
        '$' => m.is_static = true,
        _ => m.is_abstract = true,
    };
    let close = text.rfind(')');
    if let (Some(open), Some(close)) = (text.find('('), close)
        && open < close
    {
        let mut tail = text[close + 1..].trim();
        if let Some(c) = tail.chars().next().filter(|c| matches!(c, '$' | '*')) {
            mark(&mut m, c);
            tail = tail[1..].trim_start();
        }
        if let Some(c) = tail.chars().next_back().filter(|c| matches!(c, '$' | '*')) {
            mark(&mut m, c);
            tail = tail[..tail.len() - 1].trim_end();
        }
        let tail = tail.strip_prefix(':').unwrap_or(tail).trim();
        m.text = generics(text[..=close].trim());
        if !tail.is_empty() {
            m.returns = Some(generics(tail));
        }
    } else {
        if let Some(c) = text.chars().next_back().filter(|c| matches!(c, '$' | '*'))
            && text.len() > 1
        {
            mark(&mut m, c);
            text = text[..text.len() - 1].trim_end();
        }
        m.text = generics(text);
    }
    Some(m)
}

/// Whether what follows a word makes the word a class and not a keyword:
/// a member (`: text`) or a relation.
fn uses_word_as_name(rest: &str) -> bool {
    let rest = rest.trim_start_matches([' ', '\t']);
    (rest.starts_with(':') && !rest.starts_with(":::"))
        || [
            "--", "..", "<|", "<-", "<.", "*-", "*.", "o--", "o..", "()-", "().",
        ]
        .iter()
        .any(|op| rest.starts_with(op))
}

impl<'a> Parser<'a, '_> {
    fn class(&mut self, id: &str) -> Result<usize> {
        if let Some(&i) = self.index.get(id) {
            return Ok(i);
        }
        Limits::check(
            "the number of classes",
            self.d.classes.len() + 1,
            self.limits.max_nodes,
        )?;
        self.index.insert(id.to_string(), self.d.classes.len());
        self.marks
            .at(format!("/classes/{}", self.d.classes.len()), self.stmt);
        self.d.classes.push(Class {
            id: id.to_string(),
            ..Class::default()
        });
        Ok(self.d.classes.len() - 1)
    }

    fn label_ok(&self, text: &str) -> Result<()> {
        Limits::check(
            "the length of a label in characters",
            text.chars().count(),
            self.limits.max_label_chars,
        )
    }

    /// Reads a text in double quotes that ends on the same line.
    fn quoted(&mut self) -> Result<Option<String>> {
        if !self.c.starts_with("\"") {
            return Ok(None);
        }
        let at = self.c.pos();
        self.c.bump();
        let rest = self.c.rest();
        let Some(end) = rest.find('"').filter(|e| !rest[..*e].contains('\n')) else {
            return Err(Error::input(
                self.c
                    .problem_at(at, "the text in quotes is not closed")
                    .hint("end it with \""),
            ));
        };
        let text = rest[..end].to_string();
        self.c.set_pos(self.c.pos() + end + 1);
        self.label_ok(&text)?;
        Ok(Some(text))
    }

    /// Reads the name of a class: a word, or anything between backticks,
    /// and type parameters between tildes after it. Gives the name and the
    /// type parameters.
    fn name(&mut self) -> Result<Option<(String, Option<String>)>> {
        let name = if self.c.starts_with("`") {
            let at = self.c.pos();
            self.c.bump();
            let rest = self.c.rest();
            let Some(end) = rest.find('`').filter(|e| !rest[..*e].contains('\n')) else {
                return Err(Error::input(
                    self.c
                        .problem_at(at, "the name that starts with ` is not closed")
                        .hint("end it with `"),
                ));
            };
            let name = rest[..end].to_string();
            self.c.set_pos(self.c.pos() + end + 1);
            name
        } else {
            let rest = self.c.rest();
            let mut end = 0;
            let mut chars = rest.char_indices().peekable();
            while let Some((i, ch)) = chars.next() {
                let joins = matches!(ch, '-' | '.')
                    && i > 0
                    && chars
                        .peek()
                        .is_some_and(|(_, n)| n.is_alphanumeric() || *n == '_');
                if !(ch.is_alphanumeric() || ch == '_' || joins) {
                    break;
                }
                end = i + ch.len_utf8();
            }
            self.c.set_pos(self.c.pos() + end);
            rest[..end].to_string()
        };
        if name.is_empty() {
            return Ok(None);
        }
        // Type parameters: from a tilde to the tilde that closes it.
        let mut generic = None;
        if self.c.starts_with("~") {
            let rest = self.c.rest();
            let line = &rest[..rest.find('\n').unwrap_or(rest.len())];
            let chars: Vec<(usize, char)> = line.char_indices().collect();
            let word = |c: Option<&(usize, char)>| {
                c.is_some_and(|(_, c)| c.is_alphanumeric() || *c == '_')
            };
            let mut depth = 0usize;
            let mut end = None;
            for (k, (i, ch)) in chars.iter().enumerate() {
                if *ch != '~' {
                    continue;
                }
                let before = k.checked_sub(1).and_then(|b| chars.get(b));
                if depth == 0 || (word(before) && word(chars.get(k + 1))) {
                    depth += 1;
                } else {
                    depth -= 1;
                    if depth == 0 {
                        end = Some(*i);
                        break;
                    }
                }
            }
            let Some(end) = end else {
                return Err(Error::input(
                    self.c
                        .problem("the type parameters that start with ~ are not closed")
                        .hint("write them like List~Item~"),
                ));
            };
            generic = Some(generics(&line[1..end]));
            self.c.set_pos(self.c.pos() + end + 1);
        }
        Ok(Some((name, generic)))
    }

    /// Reads a class name where one must be, and makes the class.
    fn class_here(&mut self, what: &str) -> Result<usize> {
        let Some((name, generic)) = self.name()? else {
            let found = excerpt(self.c.rest());
            return Err(Error::input(
                self.c
                    .problem(format!("expected {what}, found \"{found}\""))
                    .hint("names are made of letters, digits, _ and -; put other names between backticks: `My class`"),
            ));
        };
        let i = self.class(&name)?;
        if generic.is_some() {
            self.d.classes[i].generic = generic;
        }
        self.css(i)?;
        Ok(i)
    }

    /// Reads `:::name` after a class.
    fn css(&mut self, class: usize) -> Result<()> {
        while self.c.eat(":::") {
            let name = self
                .c
                .take_while(|c| c.is_alphanumeric() || c == '_' || c == '-')
                .to_string();
            if name.is_empty() {
                return self.c.fail("a style class is missing after :::", None);
            }
            self.add_css(class, &name);
        }
        Ok(())
    }

    fn add_css(&mut self, class: usize, name: &str) {
        let c = &mut self.d.classes[class];
        if !c.css_classes.iter().any(|n| n == name) && c.css_classes.len() < 32 {
            c.css_classes.push(name.to_string());
        }
    }

    fn add_member(&mut self, class: usize, raw: &str) -> Result<()> {
        let raw = raw.trim();
        if let Some(inner) = raw.strip_prefix("<<").and_then(|r| r.strip_suffix(">>")) {
            return self.annotate(class, inner);
        }
        let Some(m) = member(raw) else {
            return Ok(());
        };
        self.members += 1;
        Limits::check(
            "the number of members",
            self.members,
            self.limits.max_nodes.saturating_mul(10),
        )?;
        self.label_ok(raw)?;
        self.d.classes[class].members.push(m);
        Ok(())
    }

    fn annotate(&mut self, class: usize, word: &str) -> Result<()> {
        let word = word.trim();
        self.label_ok(word)?;
        let c = &mut self.d.classes[class];
        if !word.is_empty() && !c.annotations.iter().any(|a| a == word) && c.annotations.len() < 8 {
            c.annotations.push(word.to_string());
        }
        Ok(())
    }

    /// Reads `<<word>>` if it is here.
    fn annotation(&mut self) -> Result<Option<String>> {
        if !self.c.starts_with("<<") {
            return Ok(None);
        }
        let rest = self.c.rest();
        let line = &rest[..rest.find('\n').unwrap_or(rest.len())];
        let Some(end) = line.find(">>") else {
            return Err(Error::input(
                self.c
                    .problem("the annotation that starts with << is not closed")
                    .hint("write it like <<interface>>"),
            ));
        };
        let word = line[2..end].to_string();
        self.c.set_pos(self.c.pos() + end + 2);
        Ok(Some(word))
    }

    fn end_of_line(&mut self, hint: &str) -> Result<()> {
        self.c.skip_space();
        self.c.eat(";");
        self.c.skip_space();
        if self.c.at_line_end() {
            return Ok(());
        }
        let found = excerpt(self.c.rest());
        Err(Error::input(
            self.c
                .problem(format!("cannot read \"{found}\" here"))
                .hint(hint),
        ))
    }

    /// The members between `{` and `}`.
    fn body(&mut self, class: usize, open_at: usize) -> Result<()> {
        loop {
            self.c.skip_blank();
            if self.c.at_end() {
                return Err(Error::input(
                    self.c
                        .problem_at(open_at, "the class that starts with { is not closed")
                        .hint("end it with }"),
                ));
            }
            let line = self.c.take_line();
            let text = line.trim();
            // A } ends the class, unless it closes a { of the member itself,
            // as in "+map = {}".
            let closes = text.matches('}').count() > text.matches('{').count();
            if let Some(before) = text.strip_suffix('}').filter(|_| closes) {
                self.add_member(class, before)?;
                return Ok(());
            }
            self.add_member(class, text)?;
        }
    }

    /// `class Name`, with a label, style classes, an annotation and members.
    fn class_statement(&mut self) -> Result<()> {
        self.c.skip_space();
        let i = self.class_here("the name of a class")?;
        self.c.skip_space();
        if self.c.starts_with("[") {
            let at = self.c.pos();
            self.c.bump();
            let rest = self.c.rest();
            let Some(end) = rest.find(']').filter(|e| !rest[..*e].contains('\n')) else {
                return Err(Error::input(
                    self.c
                        .problem_at(at, "the text that starts with [ is not closed")
                        .hint("end it with ]"),
                ));
            };
            let label = unquote(&rest[..end]).to_string();
            self.label_ok(&label)?;
            self.d.classes[i].label = Some(label);
            self.c.set_pos(self.c.pos() + end + 1);
        }
        self.css(i)?;
        self.c.skip_space();
        if let Some(word) = self.annotation()? {
            self.annotate(i, &word)?;
            self.c.skip_space();
        }
        // A class that is declared inside a namespace belongs to it.
        if let Some(&(ns, _)) = self.open.last() {
            let id = self.d.classes[i].id.clone();
            if self.placed.insert(id.clone()) {
                self.d.namespaces[ns].members.push(id);
            }
        }
        if self.c.starts_with("{") {
            let at = self.c.pos();
            self.c.bump();
            return self.body(i, at);
        }
        self.end_of_line(
            "a class looks like: class Name, or class Name { +field } with one member on each line",
        )
    }

    fn namespace_statement(&mut self) -> Result<()> {
        self.c.skip_space();
        let at = self.c.pos();
        let name = if self.c.starts_with("`") {
            self.name()?.map(|(n, _)| n).unwrap_or_default()
        } else {
            self.c
                .take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
                .to_string()
        };
        if name.is_empty() {
            return Err(Error::input(
                self.c
                    .problem_at(at, "the name of the namespace is missing")
                    .hint("write it like: namespace Shapes { class Circle }"),
            ));
        }
        self.c.skip_space();
        let mut label = None;
        if self.c.starts_with("[") {
            self.c.bump();
            let rest = self.c.rest();
            let Some(end) = rest.find(']').filter(|e| !rest[..*e].contains('\n')) else {
                return self.c.fail(
                    "the text that starts with [ is not closed",
                    Some("end it with ]"),
                );
            };
            let text = unquote(&rest[..end]).to_string();
            self.label_ok(&text)?;
            label = Some(text);
            self.c.set_pos(self.c.pos() + end + 1);
            self.c.skip_space();
        }
        if !self.c.starts_with("{") {
            return self.c.fail(
                "a { is missing after the name of the namespace",
                Some("write it like: namespace Shapes { class Circle }"),
            );
        }
        let open_at = self.c.pos();
        self.c.bump();
        Limits::check(
            "the nesting of namespaces",
            self.open.len() + name.split('.').count(),
            self.limits.max_depth,
        )?;
        // A name with dots is a namespace inside namespaces: A.B is B in A.
        let mut parent = self.open.last().map(|(i, _)| *i);
        let mut full = parent.map(|p| self.d.namespaces[p].id.clone());
        let parts: Vec<&str> = name.split('.').filter(|p| !p.is_empty()).collect();
        let mut innermost = None;
        for (k, part) in parts.iter().enumerate() {
            let id = match &full {
                Some(f) => format!("{f}.{part}"),
                None => (*part).to_string(),
            };
            let i = match self.spaces.get(&id) {
                Some(&i) => i,
                None => {
                    Limits::check(
                        "the number of namespaces",
                        self.d.namespaces.len() + 1,
                        self.limits.max_nodes,
                    )?;
                    self.spaces.insert(id.clone(), self.d.namespaces.len());
                    self.marks.at(
                        format!("/namespaces/{}", self.d.namespaces.len()),
                        self.stmt,
                    );
                    self.d.namespaces.push(Namespace {
                        id: id.clone(),
                        label: (full.is_some()).then(|| (*part).to_string()),
                        members: Vec::new(),
                    });
                    self.d.namespaces.len() - 1
                }
            };
            if let Some(p) = parent
                && self.placed.insert(id.clone())
            {
                self.d.namespaces[p].members.push(id.clone());
            }
            if k + 1 == parts.len()
                && let Some(l) = label.take()
            {
                self.d.namespaces[i].label = Some(l);
            }
            parent = Some(i);
            full = Some(id);
            innermost = Some(i);
        }
        let Some(inner) = innermost else {
            return Err(Error::input(
                self.c
                    .problem_at(at, "the name of the namespace is made of dots only"),
            ));
        };
        self.open.push((inner, open_at));
        Ok(())
    }

    fn note_statement(&mut self) -> Result<()> {
        self.c.skip_space();
        let mut target = None;
        if self.c.eat_word("for") {
            self.c.skip_space();
            let i = self.class_here("the class the note is for")?;
            target = Some(self.d.classes[i].id.clone());
            self.c.skip_space();
        }
        let Some(text) = self.quoted()? else {
            return self.c.fail(
                "the text of the note is missing",
                Some("write it like: note \"text\" or note for Name \"text\""),
            );
        };
        Limits::check(
            "the number of notes",
            self.d.notes.len() + 1,
            self.limits.max_nodes,
        )?;
        self.marks
            .at(format!("/notes/{}", self.d.notes.len()), self.stmt);
        self.d.notes.push(ClassNote {
            text: crate::text::with_breaks(&text),
            target,
        });
        self.end_of_line("a note looks like: note for Name \"text\"")
    }

    /// `click`, `link` and `callback`: links are kept, scripts are not.
    fn click_statement(&mut self, keyword: &str) -> Result<()> {
        self.c.skip_space();
        let Some((name, _)) = self.name()? else {
            return self
                .c
                .fail(format!("the class is missing after {keyword}"), None);
        };
        let mut is_link = keyword == "link";
        let mut texts = Vec::new();
        loop {
            self.c.skip_space();
            if self.c.at_line_end() {
                break;
            }
            if let Some(t) = self.quoted()? {
                if texts.len() < 4 {
                    texts.push(t);
                }
            } else {
                let word = self.c.take_while(|c| !c.is_whitespace() && c != '"');
                if word == "href" {
                    is_link = true;
                }
                if word.is_empty() {
                    self.c.bump();
                }
            }
        }
        let (link, tooltip) = if is_link {
            (texts.first().cloned(), texts.get(1).cloned())
        } else if keyword == "callback" {
            (None, texts.get(1).cloned())
        } else {
            (None, texts.first().cloned())
        };
        if self.clicks.len() < self.limits.max_nodes {
            self.clicks.push(Click {
                class: name,
                link,
                tooltip,
            });
        }
        Ok(())
    }

    /// `style`, `classDef` and `cssClass`.
    fn style_statement(&mut self, keyword: &str) -> Result<()> {
        self.c.skip_space();
        // The list may stand in quotes as a whole.
        let quoted = self.quoted()?;
        let line = self.c.take_line().trim().trim_end_matches(';').trim();
        let (names, rest) = match &quoted {
            Some(q) => (q.split(',').map(str::trim).collect(), line),
            None => listed(line),
        };
        if names.iter().all(|n| n.is_empty()) {
            return self
                .c
                .fail(format!("a name is missing after {keyword}"), None);
        }
        let css = class_list(if keyword == "cssClass" { rest } else { "" })?;
        let style = Style::from_css(if keyword == "cssClass" { "" } else { rest });
        for name in names
            .into_iter()
            .filter(|n| !n.is_empty())
            .take(self.limits.max_nodes)
        {
            match keyword {
                "classDef" => {
                    Limits::check(
                        "the number of style classes",
                        self.d.css_classes.len() + 1,
                        self.limits.max_nodes,
                    )?;
                    self.d
                        .css_classes
                        .entry(name.to_string())
                        .or_default()
                        .apply(&style);
                }
                "cssClass" => {
                    let i = self.class(name)?;
                    for css in &css {
                        self.add_css(i, css);
                    }
                }
                _ => {
                    let i = self.class(name)?;
                    self.d.classes[i].style.apply(&style);
                }
            }
        }
        Ok(())
    }

    /// Reads the line and the ends of a relation, if one is here.
    fn operator(&mut self) -> Option<(RelationEnd, RelationLine, RelationEnd)> {
        let start = self.c.pos();
        let from_end = if self.c.eat("<|") {
            RelationEnd::Inheritance
        } else if self.c.eat("()") {
            RelationEnd::Lollipop
        } else if self.c.eat("<") {
            RelationEnd::Arrow
        } else if self.c.eat("*") {
            RelationEnd::Composition
        } else if self.c.starts_with("o--") || self.c.starts_with("o..") {
            self.c.bump();
            RelationEnd::Aggregation
        } else {
            RelationEnd::None
        };
        let line = if self.c.eat("--") {
            RelationLine::Solid
        } else if self.c.eat("..") {
            RelationLine::Dotted
        } else {
            self.c.set_pos(start);
            return None;
        };
        let after = |c: &Cursor<'_>, n: usize| c.rest()[n..].chars().next();
        let ends_word = |ch: Option<char>| ch.is_none_or(|ch| ch.is_whitespace() || ch == '"');
        let to_end = if self.c.eat("|>") {
            RelationEnd::Inheritance
        } else if self.c.eat("()") {
            RelationEnd::Lollipop
        } else if self.c.eat(">") {
            RelationEnd::Arrow
        } else if self.c.eat("*") {
            RelationEnd::Composition
        } else if self.c.starts_with("o") && ends_word(after(self.c, 1)) {
            self.c.bump();
            RelationEnd::Aggregation
        } else {
            RelationEnd::None
        };
        Some((from_end, line, to_end))
    }

    fn statement(&mut self, meta: &mut Meta) -> Result<()> {
        self.stmt = self.c.pos();
        if accessibility(self.c, meta)? {
            return Ok(());
        }
        if self.c.starts_with("}") && !self.open.is_empty() {
            self.c.bump();
            self.open.pop();
            return Ok(());
        }
        let start = self.c.pos();
        for keyword in [
            "direction",
            "class",
            "namespace",
            "note",
            "click",
            "link",
            "callback",
            "style",
            "classDef",
            "cssClass",
        ] {
            if !self.c.eat_word(keyword) {
                continue;
            }
            if uses_word_as_name(self.c.line_from(self.c.pos())) {
                self.c.set_pos(start);
                break;
            }
            return match keyword {
                "direction" => {
                    self.c.skip_space();
                    let word = self.c.take_while(|c| c.is_ascii_alphabetic());
                    let Some(d) = Direction::parse(word) else {
                        return self.c.fail(
                            format!("\"{}\" is not a direction", excerpt(word)),
                            Some("one of TB, BT, LR, RL"),
                        );
                    };
                    self.d.direction = Some(d);
                    self.end_of_line("a direction is one of TB, BT, LR, RL")
                }
                "class" => self.class_statement(),
                "namespace" => self.namespace_statement(),
                "note" => self.note_statement(),
                "click" | "link" | "callback" => self.click_statement(keyword),
                _ => self.style_statement(keyword),
            };
        }
        // <<interface>> Name
        if let Some(word) = self.annotation()? {
            self.c.skip_space();
            let i = self.class_here("the class the annotation is for")?;
            self.annotate(i, &word)?;
            return self.end_of_line("an annotation looks like: <<interface>> Name");
        }
        let from = self.class_here("a class, or one of: class, namespace, note, direction, style, classDef, cssClass, click")?;
        self.c.skip_space();
        if self.c.at_line_end() {
            return Ok(());
        }
        // Name : member
        if self.c.starts_with(":") {
            self.c.bump();
            let text = self.c.take_line();
            return self.add_member(from, text);
        }
        let mark_at = self.c.pos();
        let bad = |p: &Self| {
            Error::input(
                p.c.problem_at(mark_at, format!("cannot read \"{}\" here", excerpt(p.c.line_from(mark_at))))
                    .hint("a relation looks like Animal <|-- Dog : label; the ends are <|, *, o, < or () on the left and |>, *, o, > or () on the right, joined by -- or ..; a member looks like Name : +field"),
            )
        };
        let from_label = self.quoted()?.unwrap_or_default();
        self.c.skip_space();
        let Some((from_end, line, to_end)) = self.operator() else {
            return Err(bad(self));
        };
        self.c.skip_space();
        let to_label = self.quoted()?.unwrap_or_default();
        self.c.skip_space();
        let to = self.class_here("the second class of the relation")?;
        self.c.skip_space();
        let mut label = String::new();
        if self.c.eat(":") {
            label = unquote(self.c.take_line()).to_string();
            self.label_ok(&label)?;
        }
        Limits::check(
            "the number of relations",
            self.d.relations.len() + 1,
            self.limits.max_edges,
        )?;
        self.marks
            .at(format!("/relations/{}", self.d.relations.len()), self.stmt);
        self.d.relations.push(ClassRelation {
            from: self.d.classes[from].id.clone(),
            to: self.d.classes[to].id.clone(),
            from_end,
            to_end,
            line,
            label,
            from_label,
            to_label,
        });
        self.end_of_line("a relation looks like Animal <|-- Dog : label")
    }

    fn finish(mut self) -> Result<ClassDiagram> {
        if let Some(&(_, at)) = self.open.last() {
            return Err(Error::input(
                self.c
                    .problem_at(at, "the namespace that starts with { is not closed")
                    .hint("end it with }"),
            ));
        }
        for click in std::mem::take(&mut self.clicks) {
            // A link for a class that is not in the diagram is dropped.
            if let Some(&i) = self.index.get(&click.class) {
                let c = &mut self.d.classes[i];
                if click.link.is_some() {
                    c.link = click.link;
                }
                if click.tooltip.is_some() {
                    c.tooltip = click.tooltip;
                }
            }
        }
        Ok(self.d)
    }
}

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    if !c.eat_word("classDiagram-v2") {
        c.eat_word("classDiagram");
    }
    let mut p = Parser {
        c,
        limits,
        stmt: 0,
        marks,
        d: ClassDiagram::default(),
        index: HashMap::new(),
        spaces: HashMap::new(),
        open: Vec::new(),
        placed: std::collections::HashSet::new(),
        members: 0,
        clicks: Vec::new(),
    };
    loop {
        p.c.skip_blank();
        if p.c.at_end() {
            break;
        }
        p.statement(meta)?;
    }
    Ok(Diagram::Class(p.finish()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Document;

    fn read(src: &str) -> ClassDiagram {
        match crate::parse::parse(src, &Limits::default()) {
            Ok(Document {
                diagram: Diagram::Class(d),
                ..
            }) => d,
            other => panic!("{other:?}"),
        }
    }

    fn problem(src: &str) -> crate::error::Problem {
        crate::parse::parse(src, &Limits::default())
            .unwrap_err()
            .problems()[0]
            .clone()
    }

    #[test]
    fn type_parameters() {
        assert_eq!(generics("List~int~"), "List<int>");
        assert_eq!(generics("Map~K, List~V~~"), "Map<K, List<V>>");
        assert_eq!(
            generics("find(List~int~ a, Set~T~ b)"),
            "find(List<int> a, Set<T> b)"
        );
        assert_eq!(generics("List~List~int~~"), "List<List<int>>");
        assert_eq!(generics("broken~one"), "broken~one");
        assert_eq!(generics("~~"), "<>");
        assert_eq!(generics("ä~é~"), "ä<é>");
    }

    #[test]
    fn members_are_taken_apart() {
        let m = member("+String owner").unwrap();
        assert_eq!(
            (m.visibility, m.text.as_str()),
            (Some(Visibility::Public), "String owner")
        );
        assert!(!m.is_method());
        let m = member("-deposit(amount: int) bool").unwrap();
        assert_eq!(m.visibility, Some(Visibility::Private));
        assert_eq!(m.text, "deposit(amount: int)");
        assert_eq!(m.returns.as_deref(), Some("bool"));
        assert!(m.is_method());
        let m = member("#draw()*").unwrap();
        assert!(m.is_abstract && !m.is_static);
        assert_eq!(m.text, "draw()");
        let m = member("~count() int$").unwrap();
        assert_eq!(m.visibility, Some(Visibility::Package));
        assert!(m.is_static);
        assert_eq!(m.returns.as_deref(), Some("int"));
        let m = member("getItems()$ List~Item~").unwrap();
        assert!(m.is_static);
        assert_eq!(m.returns.as_deref(), Some("List<Item>"));
        let m = member("total: int$").unwrap();
        assert!(m.is_static);
        assert_eq!(m.text, "total: int");
        let m = member("size(): int").unwrap();
        assert_eq!(m.returns.as_deref(), Some("int"));
        assert!(member("   ").is_none());
        // A sign alone is a text, not a member without one.
        assert_eq!(member("+").unwrap().text, "+");
        assert_eq!(member("é").unwrap().text, "é");
        assert_eq!(member("-é$").unwrap().text, "é");
    }

    #[test]
    fn classes_with_bodies_labels_and_annotations() {
        let d = read(
            "classDiagram\n  class Shape~T~ {\n    <<interface>>\n    +int sides\n    +area() double\n  }\n  class Circle[\"A round one\"]:::round\n  class `Odd name!`\n  <<abstract>> Circle\n  class Service <<service>>\n  Circle : -double radius\n  Circle : +area() double",
        );
        assert_eq!(d.classes.len(), 4);
        let s = &d.classes[0];
        assert_eq!((s.id.as_str(), s.generic.as_deref()), ("Shape", Some("T")));
        assert_eq!(s.annotations, ["interface"]);
        assert_eq!(s.members.len(), 2);
        assert_eq!(s.members[1].returns.as_deref(), Some("double"));
        let c = &d.classes[1];
        assert_eq!(c.label.as_deref(), Some("A round one"));
        assert_eq!(c.css_classes, ["round"]);
        assert_eq!(c.annotations, ["abstract"]);
        assert_eq!(c.members.len(), 2);
        assert_eq!(d.classes[2].id, "Odd name!");
        assert_eq!(d.classes[3].annotations, ["service"]);
        // Members on the line of the braces.
        let d = read("classDiagram\n  class A { +int x }\n  class B {\n  }\n  class C {}");
        assert_eq!(d.classes[0].members.len(), 1);
        assert_eq!(d.classes.len(), 3);
    }

    #[test]
    fn every_relation() {
        use RelationEnd::{Aggregation, Arrow, Composition, Inheritance, Lollipop, None};
        let cases = [
            ("A <|-- B", Inheritance, RelationLine::Solid, None),
            ("A *-- B", Composition, RelationLine::Solid, None),
            ("A o-- B", Aggregation, RelationLine::Solid, None),
            ("A --> B", None, RelationLine::Solid, Arrow),
            ("A -- B", None, RelationLine::Solid, None),
            ("A ..> B", None, RelationLine::Dotted, Arrow),
            ("A ..|> B", None, RelationLine::Dotted, Inheritance),
            ("A .. B", None, RelationLine::Dotted, None),
            ("A --|> B", None, RelationLine::Solid, Inheritance),
            ("A --* B", None, RelationLine::Solid, Composition),
            ("A --o B", None, RelationLine::Solid, Aggregation),
            ("A <-- B", Arrow, RelationLine::Solid, None),
            ("A <.. B", Arrow, RelationLine::Dotted, None),
            ("A <|.. B", Inheritance, RelationLine::Dotted, None),
            ("A <|--|> B", Inheritance, RelationLine::Solid, Inheritance),
            ("A <--> B", Arrow, RelationLine::Solid, Arrow),
            ("A *--o B", Composition, RelationLine::Solid, Aggregation),
            ("A ()-- B", Lollipop, RelationLine::Solid, None),
            ("A --() B", None, RelationLine::Solid, Lollipop),
            ("A<|--B", Inheritance, RelationLine::Solid, None),
            ("A-->B", None, RelationLine::Solid, Arrow),
        ];
        for (src, from_end, line, to_end) in cases {
            let d = read(&format!("classDiagram\n  {src}"));
            let r = &d.relations[0];
            assert_eq!((r.from.as_str(), r.to.as_str()), ("A", "B"), "{src}");
            assert_eq!(
                (r.from_end, r.line, r.to_end),
                (from_end, line, to_end),
                "{src}"
            );
        }
        let d = read(
            "classDiagram\n  Customer \"1\" --> \"0..*\" Order : places\n  A -- other\n  List~int~ --> Item:::hot : holds",
        );
        let r = &d.relations[0];
        assert_eq!((r.from_label.as_str(), r.to_label.as_str()), ("1", "0..*"));
        assert_eq!(r.label, "places");
        assert_eq!(d.relations[1].to, "other");
        assert_eq!(d.relations[1].to_end, RelationEnd::None);
        assert_eq!(d.relations[2].from, "List");
        let item = d.classes.iter().find(|c| c.id == "Item").unwrap();
        assert_eq!(item.css_classes, ["hot"]);
        let list = d.classes.iter().find(|c| c.id == "List").unwrap();
        assert_eq!(list.generic.as_deref(), Some("int"));
    }

    #[test]
    fn notes_namespaces_styles_and_links() {
        let d = read(
            "classDiagram\n  direction LR\n  note \"Stands alone\\nin two lines\"\n  note for Duck \"can fly\"\n  namespace Animals {\n    class Duck\n    class Fish { +swim() }\n  }\n  namespace Company.Sales[\"The sales team\"] {\n    class Order\n  }\n  class Outside\n  style Duck fill:#f9f,stroke:#333\n  classDef hot,cold stroke-width:4px\n  cssClass \"Duck,Fish\" hot\n  click Duck href \"https://example.org/duck\" \"About ducks\"\n  link Fish \"https://example.org/fish\"\n  callback Outside \"run\" \"A tip\"\n  click Nobody href \"https://example.org\"",
        );
        assert_eq!(d.direction, Some(Direction::Lr));
        assert_eq!(d.notes[0].text, "Stands alone\nin two lines");
        assert_eq!(d.notes[0].target, None);
        assert_eq!(d.notes[1].target.as_deref(), Some("Duck"));
        let ids: Vec<&str> = d.namespaces.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, ["Animals", "Company", "Company.Sales"]);
        assert_eq!(d.namespaces[0].members, ["Duck", "Fish"]);
        assert_eq!(d.namespaces[1].members, ["Company.Sales"]);
        assert_eq!(d.namespaces[2].members, ["Order"]);
        assert_eq!(d.namespaces[2].label.as_deref(), Some("The sales team"));
        let duck = &d.classes[0];
        assert_eq!(duck.id, "Duck");
        assert!(duck.style.fill.is_some());
        assert_eq!(duck.css_classes, ["hot"]);
        assert_eq!(duck.link.as_deref(), Some("https://example.org/duck"));
        assert_eq!(duck.tooltip.as_deref(), Some("About ducks"));
        assert_eq!(d.css_classes.len(), 2);
        let outside = d.classes.iter().find(|c| c.id == "Outside").unwrap();
        assert_eq!(
            (outside.link.as_deref(), outside.tooltip.as_deref()),
            (None, Some("A tip"))
        );
        assert!(!d.classes.iter().any(|c| c.id == "Nobody"));
    }

    #[test]
    fn keywords_can_be_names() {
        let d = read(
            "classDiagram\n  note <|-- style\n  class : +int x\n  link --> click : uses\n  direction ..> namespace",
        );
        assert_eq!(d.relations.len(), 3);
        assert_eq!(d.relations[0].from, "note");
        let class = d.classes.iter().find(|c| c.id == "class").unwrap();
        assert_eq!(class.members.len(), 1);
    }

    #[test]
    fn errors_say_what_to_write() {
        let p = problem("classDiagram\n  class A {\n    +int x\n");
        assert_eq!((p.line, p.column), (2, 11));
        assert!(p.message.contains("not closed"));
        let p = problem("classDiagram\n  A => B");
        assert_eq!(p.line, 2);
        assert!(p.hint.unwrap().contains("<|--"));
        let p = problem("classDiagram\n  namespace N {\n  class A\n");
        assert!(p.message.contains("namespace"), "{}", p.message);
        let p = problem("classDiagram\n  note for A");
        assert!(p.message.contains("text of the note"));
        let p = problem("classDiagram\n  class List~T {\n}");
        assert!(p.message.contains("type parameters"));
        let p = problem("classDiagram\n  A --> ");
        assert!(p.message.contains("second class"));
        let p = problem("classDiagram\n  direction UP");
        assert!(p.message.contains("not a direction"));
    }
}
