//! The rules of a `<style>`: which properties an element has.

use super::xml::{Node, Tree};

/// The most rules that are read, each selector counted.
const MAX_RULES: usize = 2000;
/// The most steps of one selector.
const MAX_STEPS: usize = 8;

/// What a selector asks of one element, as in `rect.a#b`.
#[derive(Default)]
struct Asked {
    tag: Option<String>,
    id: Option<String>,
    classes: Vec<String>,
    /// Whether the step before has to hold for the element right around.
    right_inside: bool,
}

impl Asked {
    fn read(text: &str) -> Option<Self> {
        let mut out = Self::default();
        let mut rest = text;
        while !rest.is_empty() {
            let mark = rest.chars().next().filter(|c| matches!(c, '.' | '#'));
            let body = &rest[mark.map_or(0, char::len_utf8)..];
            let end = body.find(['.', '#']).unwrap_or(body.len());
            let name = &body[..end];
            let plain = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_');
            match mark {
                None if name == "*" => {}
                _ if name.is_empty() || !name.chars().all(plain) => return None,
                Some('.') => out.classes.push(name.to_string()),
                Some(_) => out.id = Some(name.to_string()),
                None => out.tag = Some(name.to_string()),
            }
            rest = &body[end..];
        }
        Some(out)
    }

    fn fits(&self, n: &Node) -> bool {
        let of = n.get("class").unwrap_or_default();
        self.tag.as_ref().is_none_or(|t| *t == n.name)
            && self.id.as_ref().is_none_or(|i| n.get("id") == Some(i))
            && (self.classes.iter()).all(|c| of.split_ascii_whitespace().any(|o| o == c))
    }
}

struct Rule {
    steps: Vec<Asked>,
    /// Ids, classes and names: the more, the later it is applied.
    weight: (usize, usize, usize),
    properties: Vec<(String, String)>,
}

impl Rule {
    fn fits(&self, tree: &Tree, node: usize) -> bool {
        let Some((last, before)) = self.steps.split_last() else {
            return false;
        };
        if !last.fits(&tree.nodes[node]) {
            return false;
        }
        let mut right_inside = last.right_inside;
        let mut at = node;
        // The nearest fitting element is taken each time.
        'steps: for step in before.iter().rev() {
            while at != 0 {
                at = tree.nodes[at].parent;
                if at != 0 && step.fits(&tree.nodes[at]) {
                    right_inside = step.right_inside;
                    continue 'steps;
                }
                if right_inside {
                    return false;
                }
            }
            return false;
        }
        true
    }
}

/// Properties written as `fill: red; opacity: .5`.
pub(super) fn properties(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.split(';').filter_map(|part| {
        let (key, value) = part.split_once(':')?;
        let value = value.trim();
        let value = value.strip_suffix("!important").unwrap_or(value);
        Some((key.trim(), value.trim()))
    })
}

#[derive(Default)]
pub(super) struct Sheet {
    rules: Vec<Rule>,
}

impl Sheet {
    /// Adds the text of one `<style>`. What is not understood, such as rules
    /// for a screen of some size, is passed over.
    pub fn add(&mut self, text: &str) {
        // Without the remarks.
        let mut plain = String::with_capacity(text.len());
        let mut rest = text;
        while let Some((before, remark)) = rest.split_once("/*") {
            plain.push_str(before);
            plain.push(' ');
            rest = remark.split_once("*/").map_or("", |(_, after)| after);
        }
        plain.push_str(rest);
        let mut rest = plain.as_str();
        while let Some(open) = rest.find('{') {
            let (head, body) = (&rest[..open], &rest[open + 1..]);
            let head = head.rsplit(';').next().unwrap_or(head).trim();
            let mut depth = 1;
            let end = body
                .char_indices()
                .find(|(_, c)| {
                    depth += match c {
                        '{' => 1,
                        '}' => -1,
                        _ => 0,
                    };
                    depth == 0
                })
                .map_or(body.len(), |(i, _)| i);
            rest = body.get(end + 1..).unwrap_or_default();
            if head.starts_with('@') {
                continue;
            }
            for selector in head.split(',') {
                if self.rules.len() >= MAX_RULES {
                    return;
                }
                let Some(steps) = steps(selector) else {
                    continue;
                };
                let count = |f: fn(&Asked) -> usize| steps.iter().map(f).sum::<usize>();
                self.rules.push(Rule {
                    weight: (
                        count(|s| usize::from(s.id.is_some())),
                        count(|s| s.classes.len()),
                        count(|s| usize::from(s.tag.is_some())),
                    ),
                    steps,
                    properties: properties(&body[..end])
                        .map(|(k, v)| (k.to_string(), v.to_string()))
                        .collect(),
                });
            }
        }
    }

    /// To be called when all rules are added.
    pub fn sort(&mut self) {
        self.rules.sort_by_key(|r| r.weight);
    }

    /// What the rules say about an element, the most important last.
    pub fn of<'a>(
        &'a self,
        tree: &'a Tree,
        node: usize,
    ) -> impl Iterator<Item = (&'a str, &'a str)> {
        self.rules
            .iter()
            .filter(move |r| r.fits(tree, node))
            .flat_map(|r| r.properties.iter().map(|(k, v)| (k.as_str(), v.as_str())))
    }
}

fn steps(selector: &str) -> Option<Vec<Asked>> {
    let spaced = selector.replace('>', " > ");
    let mut out = Vec::new();
    let mut right_inside = false;
    for word in spaced.split_ascii_whitespace() {
        if word == ">" {
            right_inside = true;
            continue;
        }
        out.push(Asked {
            right_inside,
            ..Asked::read(word)?
        });
        right_inside = false;
    }
    (!out.is_empty() && out.len() <= MAX_STEPS && !right_inside).then_some(out)
}
