//! The rules of a `<style>`: which properties an element has.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use super::xml::{Node, Tree};

/// The most rules that are read, each selector counted.
const MAX_RULES: usize = 2000;
/// The most properties that are read, counted for each selector they hold
/// for.
const MAX_PROPERTIES: usize = 20_000;
/// The most steps of one selector.
const MAX_STEPS: usize = 8;
/// The most classes one step of a selector asks for.
const MAX_CLASSES: usize = 8;
/// What finding the rules of all elements may cost: about four for each
/// comparison of an element with a step, and one for each byte of the classes
/// that are compared.
const MAX_WORK: usize = 100_000_000;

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
        (out.classes.len() <= MAX_CLASSES).then_some(out)
    }

    /// Whether the element is what the step asks for. `spent` counts the
    /// work; once it is over what it may be, nothing fits.
    fn fits(&self, n: &Node, spent: &Cell<usize>) -> bool {
        let of = n.get("class").unwrap_or_default();
        spent.set(
            spent
                .get()
                .saturating_add(4 + self.classes.len() * of.len()),
        );
        if spent.get() > MAX_WORK {
            return false;
        }
        self.tag.as_ref().is_none_or(|t| *t == n.name)
            && self.id.as_ref().is_none_or(|i| n.get("id") == Some(i))
            && (self.classes.iter()).all(|c| of.split_ascii_whitespace().any(|o| o == c))
    }
}

struct Rule {
    steps: Vec<Asked>,
    /// Ids, classes and names: the more, the later it is applied.
    weight: (usize, usize, usize),
    /// The same ones for every selector they are written behind.
    properties: Rc<[(String, String)]>,
}

impl Rule {
    fn fits(&self, tree: &Tree, node: usize, spent: &Cell<usize>) -> bool {
        let Some((last, before)) = self.steps.split_last() else {
            return false;
        };
        if !last.fits(&tree.nodes[node], spent) {
            return false;
        }
        let mut right_inside = last.right_inside;
        let mut at = node;
        // The nearest fitting element is taken each time.
        'steps: for step in before.iter().rev() {
            while at != 0 {
                at = tree.nodes[at].parent;
                if at != 0 && step.fits(&tree.nodes[at], spent) {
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
    /// The properties read so far, counted for each selector.
    properties: usize,
    /// What finding the rules of elements has cost so far.
    spent: Cell<usize>,
    /// The rules of the elements that were asked for, so that an element that
    /// is used many times is compared with the rules once.
    found: RefCell<HashMap<usize, Rc<[u16]>>>,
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
            // Read once, however many selectors stand in front.
            let read: Rc<[(String, String)]> = properties(&body[..end])
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            for selector in head.split(',') {
                if self.rules.len() >= MAX_RULES || self.properties + read.len() > MAX_PROPERTIES {
                    return;
                }
                let Some(steps) = steps(selector) else {
                    continue;
                };
                self.properties += read.len();
                let count = |f: fn(&Asked) -> usize| steps.iter().map(f).sum::<usize>();
                self.rules.push(Rule {
                    weight: (
                        count(|s| usize::from(s.id.is_some())),
                        count(|s| s.classes.len()),
                        count(|s| usize::from(s.tag.is_some())),
                    ),
                    steps,
                    properties: read.clone(),
                });
            }
        }
    }

    /// To be called when all rules are added.
    pub fn sort(&mut self) {
        self.rules.sort_by_key(|r| r.weight);
        self.found.get_mut().clear();
    }

    /// Whether finding the rules of the elements took more than it may. The
    /// drawing cannot be used then: rules would be missing.
    pub fn over(&self) -> bool {
        self.spent.get() > MAX_WORK
    }

    /// The rules that hold for an element, by their place in the list.
    fn fitting(&self, tree: &Tree, node: usize) -> Rc<[u16]> {
        if let Some(known) = self.found.borrow().get(&node) {
            return known.clone();
        }
        let fitting: Rc<[u16]> = (0..self.rules.len())
            .filter(|r| self.rules[*r].fits(tree, node, &self.spent))
            .map(|r| r as u16)
            .collect();
        self.found.borrow_mut().insert(node, fitting.clone());
        fitting
    }

    /// What the rules say about an element, the most important last.
    pub fn of<'a>(
        &'a self,
        tree: &'a Tree,
        node: usize,
    ) -> impl Iterator<Item = (&'a str, &'a str)> {
        let fitting = self.fitting(tree, node);
        (0..fitting.len())
            .map(move |i| &self.rules[usize::from(fitting[i])])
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

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(text: &str) -> Sheet {
        let mut sheet = Sheet::default();
        sheet.add(text);
        sheet.sort();
        sheet
    }

    #[test]
    fn the_properties_of_a_rule_are_kept_once_for_all_its_selectors() {
        let sheet = sheet("a, b, c { fill: red; stroke: blue } d { fill: red }");
        assert_eq!(sheet.rules.len(), 4);
        let shared =
            |i: usize, j: usize| Rc::ptr_eq(&sheet.rules[i].properties, &sheet.rules[j].properties);
        assert!(shared(0, 1) && shared(1, 2) && !shared(2, 3));
        assert_eq!(sheet.rules[0].properties.len(), 2);
    }

    #[test]
    fn properties_are_counted_for_each_selector_they_hold_for() {
        let each = 100;
        let text = format!(
            "{} {{ {} }} z {{ fill: red }}",
            vec!["a"; 2 * MAX_PROPERTIES / each].join(","),
            "fill: red;".repeat(each)
        );
        let sheet = sheet(&text);
        // As many selectors as the properties have room for, and no rule
        // after them.
        assert_eq!(sheet.rules.len(), MAX_PROPERTIES / each);
        assert_eq!(sheet.properties, MAX_PROPERTIES);
    }

    #[test]
    fn a_step_asks_for_a_few_classes_at_most() {
        assert!(steps(&".a".repeat(MAX_CLASSES)).is_some());
        assert!(steps(&".a".repeat(MAX_CLASSES + 1)).is_none());
    }

    #[test]
    fn the_rules_of_an_element_are_looked_for_once_and_the_work_is_counted() {
        let tree =
            Tree::read("<svg><g class='a'><path class='b'/><path class='b'/></g></svg>").unwrap();
        let sheet = sheet(".a .b { fill: red } .b { stroke: blue }");
        let path = tree.nodes.iter().position(|n| n.name == "path").unwrap();
        assert_eq!(sheet.of(&tree, path).count(), 2);
        let spent = sheet.spent.get();
        assert!(spent > 0);
        // Asked again, as for every use of the element: no more work.
        assert_eq!(sheet.of(&tree, path).count(), 2);
        assert_eq!(sheet.spent.get(), spent);
        assert!(!sheet.over());
        // Once the work is over what it may be, nothing fits and that is
        // known.
        sheet.spent.set(MAX_WORK);
        assert_eq!(sheet.of(&tree, path + 1).count(), 0);
        assert!(sheet.over());
    }
}
