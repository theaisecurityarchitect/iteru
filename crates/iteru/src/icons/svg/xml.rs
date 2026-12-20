//! The elements of an SVG, as far as icons need them.

use std::collections::HashMap;

use super::Wrong;

/// The most elements of a drawing.
const MAX_NODES: usize = 20_000;
/// The deepest nesting.
const MAX_DEPTH: usize = 64;
/// The most attributes of one element.
const MAX_ATTRIBUTES: usize = 100;

pub(super) enum Child {
    Node(usize),
    Text(String),
}

#[derive(Default)]
pub(super) struct Node {
    /// Without the name of its language, as in `svg:path`.
    pub name: String,
    pub attributes: Vec<(String, String)>,
    pub children: Vec<Child>,
    pub parent: usize,
}

impl Node {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(n, _)| n == key)
            .map(|(_, v)| v.as_str())
    }

    /// What it refers to: the address of a link.
    pub fn link(&self) -> Option<&str> {
        self.get("href").or_else(|| self.get("xlink:href"))
    }
}

/// All elements. The first one stands around the others.
pub(super) struct Tree {
    pub nodes: Vec<Node>,
    ids: HashMap<String, usize>,
}

impl Tree {
    pub fn by_id(&self, id: &str) -> Option<usize> {
        self.ids.get(id).copied()
    }

    /// The elements right inside of one.
    pub fn inside(&self, node: usize) -> impl Iterator<Item = usize> {
        self.nodes[node].children.iter().filter_map(|c| match c {
            Child::Node(i) => Some(*i),
            Child::Text(_) => None,
        })
    }

    /// The words of an element.
    pub fn words(&self, node: usize) -> String {
        let own = self.nodes[node].children.iter().filter_map(|c| match c {
            Child::Text(t) => Some(t.as_str()),
            Child::Node(_) => None,
        });
        own.collect()
    }

    pub fn read(text: &str) -> Result<Self, Wrong> {
        let mut tree = Self {
            nodes: vec![Node::default()],
            ids: HashMap::new(),
        };
        let mut open = vec![0];
        let mut rest = text;
        loop {
            let at = rest.find('<').unwrap_or(rest.len());
            let here = open.last().copied().unwrap_or(0);
            let words = |tree: &mut Self, text: String| {
                if !text.is_empty() {
                    tree.nodes[here].children.push(Child::Text(text));
                }
            };
            words(&mut tree, decoded(&rest[..at]));
            rest = &rest[at..];
            if rest.is_empty() {
                return Ok(tree);
            }
            let skip = |end: &str| {
                rest.find(end)
                    .map(|i| &rest[i + end.len()..])
                    .ok_or_else(|| "a tag in it is not closed".to_string())
            };
            if rest.starts_with("<!--") {
                rest = skip("-->")?;
                continue;
            }
            if let Some(tail) = rest.strip_prefix("<![CDATA[") {
                let after = skip("]]>")?;
                let end = tail.len() - after.len() - 3;
                words(&mut tree, tail[..end].to_string());
                rest = after;
                continue;
            }
            if rest.starts_with("<?") {
                rest = skip("?>")?;
                continue;
            }
            if rest.starts_with("<!") {
                rest = skip(">")?;
                continue;
            }
            let (tag, tail) = tag(&rest[1..])?;
            rest = tail;
            if tag.closing {
                // One that closes nothing is passed over.
                if let Some(i) = open.iter().rposition(|n| tree.nodes[*n].name == tag.name)
                    && i > 0
                {
                    open.truncate(i);
                }
                continue;
            }
            if tree.nodes.len() >= MAX_NODES {
                return Err(format!("it has more than {MAX_NODES} elements"));
            }
            let new = tree.nodes.len();
            if let Some((_, id)) = tag.attributes.iter().find(|(k, _)| k == "id") {
                tree.ids.entry(id.clone()).or_insert(new);
            }
            tree.nodes.push(Node {
                name: tag.name,
                attributes: tag.attributes,
                children: Vec::new(),
                parent: here,
            });
            tree.nodes[here].children.push(Child::Node(new));
            if !tag.empty {
                if open.len() > MAX_DEPTH {
                    return Err(format!("its groups are nested deeper than {MAX_DEPTH}"));
                }
                open.push(new);
            }
        }
    }
}

/// One tag: its name, its attributes, and whether it closes or has nothing in
/// it.
struct Tag {
    name: String,
    attributes: Vec<(String, String)>,
    closing: bool,
    empty: bool,
}

/// Reads a tag behind its `<` and returns what follows it.
fn tag(text: &str) -> Result<(Tag, &str), Wrong> {
    let broken = || "a tag in it cannot be read".to_string();
    let closing = text.starts_with('/');
    let mut rest = text.trim_start_matches('/');
    let end = rest
        .find(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>')
        .ok_or("a tag in it is not closed")?;
    let name = match rest[..end].split_once(':') {
        Some(("svg", name)) => name,
        // Notes of the program that wrote it.
        Some(_) => "metadata",
        None => &rest[..end],
    };
    let mut tag = Tag {
        name: name.to_string(),
        attributes: Vec::new(),
        closing,
        empty: false,
    };
    rest = &rest[end..];
    loop {
        rest = rest.trim_start();
        if let Some(tail) = rest.strip_prefix("/>") {
            tag.empty = true;
            return Ok((tag, tail));
        }
        if let Some(tail) = rest.strip_prefix('>') {
            return Ok((tag, tail));
        }
        let (name, tail) = rest.split_once('=').ok_or_else(broken)?;
        let tail = tail.trim_start();
        let quote = tail
            .chars()
            .next()
            .filter(|c| *c == '"' || *c == '\'')
            .ok_or_else(broken)?;
        let (value, tail) = tail[1..].split_once(quote).ok_or_else(broken)?;
        if tag.attributes.len() < MAX_ATTRIBUTES {
            tag.attributes
                .push((name.trim().to_string(), decoded(value)));
        }
        rest = tail;
    }
}

/// Text with the signs that are written as `&lt;` or `&#233;`.
fn decoded(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let found = rest[1..]
            .find(';')
            .filter(|end| *end <= 10)
            .and_then(|end| {
                let name = &rest[1..=end];
                let sign = match name {
                    "lt" => '<',
                    "gt" => '>',
                    "amp" => '&',
                    "quot" => '"',
                    "apos" => '\'',
                    _ => {
                        let number = name.strip_prefix('#')?;
                        let code = match number.strip_prefix(['x', 'X']) {
                            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                            None => number.parse().ok()?,
                        };
                        char::from_u32(code)?
                    }
                };
                Some((sign, end + 2))
            });
        match found {
            Some((sign, len)) => {
                out.push(sign);
                rest = &rest[len..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}
