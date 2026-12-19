//! Reads git graphs in the Mermaid notation.

use super::{Cursor, Marks, accessibility, excerpt};
use crate::error::Result;
use crate::limits::Limits;
use crate::model::{CommitType, Diagram, Direction, GitAction, GitGraph, Meta};

const HINT: &str =
    "the steps are: commit, branch name, checkout name, merge name and cherry-pick id: \"name\"";

/// A piece of a line.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Tok<'a> {
    /// A word; a key keeps its colon, as in `id:`.
    Word(&'a str),
    /// A text in quotes, without them.
    Text(&'a str),
}

/// Cuts a line into words and texts in quotes.
fn pieces(line: &str) -> std::result::Result<Vec<Tok<'_>>, String> {
    let mut out = Vec::new();
    let mut rest = line.trim_start();
    while let Some(first) = rest.chars().next() {
        if first == '"' || first == '\'' {
            let Some(end) = rest[1..].find(first) else {
                return Err("a text is not closed with its quote".into());
            };
            out.push(Tok::Text(&rest[1..end + 1]));
            rest = &rest[end + 2..];
        } else {
            let end = rest
                .char_indices()
                .find_map(|(i, ch)| match ch {
                    ' ' | '\t' | '"' | '\'' => Some(i),
                    ':' => Some(i + 1),
                    _ => None,
                })
                .unwrap_or(rest.len());
            out.push(Tok::Word(&rest[..end]));
            rest = &rest[end..];
        }
        rest = rest.trim_start();
        if out.len() > 64 {
            return Err("the line has too many parts".into());
        }
    }
    Ok(out)
}

/// What stands after the name of a step: `id: "a" tag: "v1" type: REVERSE`.
#[derive(Default)]
struct Parts {
    id: Option<String>,
    message: Option<String>,
    tag: Option<String>,
    kind: CommitType,
    parent: Option<String>,
    order: Option<f64>,
}

fn parts(toks: &[Tok<'_>], allowed: &[&str]) -> std::result::Result<Parts, String> {
    let mut p = Parts::default();
    let mut i = 0;
    while i < toks.len() {
        match toks[i] {
            // A text on its own is the message, as older diagrams write it.
            Tok::Text(text) if allowed.contains(&"msg:") => {
                p.message = Some(text.to_string());
                i += 1;
            }
            Tok::Word(key) if allowed.contains(&key) => {
                let value = match toks.get(i + 1) {
                    Some(Tok::Text(v)) => *v,
                    Some(Tok::Word(v)) if !v.ends_with(':') => *v,
                    _ => return Err(format!("a value is missing after {key}")),
                };
                match key {
                    "id:" => p.id = Some(value.to_string()),
                    "msg:" => p.message = Some(value.to_string()),
                    "tag:" => p.tag = Some(value.to_string()),
                    "parent:" => p.parent = Some(value.to_string()),
                    "type:" => match CommitType::parse(value) {
                        Some(kind) => p.kind = kind,
                        None => {
                            return Err(format!(
                                "\"{}\" is not a type; the types are NORMAL, REVERSE and HIGHLIGHT",
                                excerpt(value)
                            ));
                        }
                    },
                    _ => match value.parse::<f64>() {
                        Ok(n) if n.is_finite() => p.order = Some(n),
                        _ => return Err(format!("\"{}\" is not a number", excerpt(value))),
                    },
                }
                i += 2;
            }
            Tok::Word(other) | Tok::Text(other) => {
                return Err(format!(
                    "cannot read \"{}\" here; what may follow is {}",
                    excerpt(other),
                    allowed.join(" ")
                ));
            }
        }
    }
    Ok(p)
}

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    c.eat_word("gitGraph");
    let mut g = GitGraph::default();
    let at = c.pos();
    let head = c.take_line().trim().trim_end_matches(':').trim();
    if !head.is_empty() {
        match Direction::parse(head) {
            Some(d) if d != Direction::Rl => {
                g.direction = Some(d);
                marks.at("/direction".to_string(), at);
            }
            _ => {
                return fail(
                    c,
                    at,
                    format!("\"{}\" is not a direction of a git graph", excerpt(head)),
                    "write gitGraph, gitGraph LR, gitGraph TB or gitGraph BT, and the steps on the lines after it",
                );
            }
        }
    }
    loop {
        c.skip_blank();
        if c.at_end() {
            break;
        }
        if accessibility(c, meta)? {
            continue;
        }
        let at = c.pos();
        let line = c.take_line().trim().trim_end_matches(';').trim();
        let toks = match pieces(line) {
            Ok(t) => t,
            Err(m) => return fail(c, at, m, HINT),
        };
        let Some((Tok::Word(step), rest)) = toks.split_first().map(|(a, b)| (*a, b)) else {
            return fail(c, at, format!("cannot read \"{}\"", excerpt(line)), HINT);
        };
        // The name of a branch stands right after the step.
        let named = |what: &str| -> std::result::Result<(String, &[Tok<'_>]), String> {
            match rest.split_first() {
                Some((Tok::Text(name), more)) => Ok((name.to_string(), more)),
                Some((Tok::Word(name), more)) if !name.ends_with(':') => {
                    Ok((name.to_string(), more))
                }
                _ => Err(format!("the name of the branch is missing after {what}")),
            }
        };
        let read = match step {
            "commit" => parts(rest, &["id:", "msg:", "tag:", "type:"]).map(|p| GitAction::Commit {
                id: p.id,
                message: p.message,
                tag: p.tag,
                kind: p.kind,
            }),
            "branch" => named("branch").and_then(|(name, more)| {
                parts(more, &["order:"]).map(|p| GitAction::Branch {
                    name,
                    order: p.order,
                })
            }),
            "checkout" | "switch" => named(step)
                .and_then(|(name, more)| parts(more, &[]).map(|_| GitAction::Checkout { name })),
            "merge" => named("merge").and_then(|(name, more)| {
                parts(more, &["id:", "tag:", "type:"]).map(|p| GitAction::Merge {
                    name,
                    id: p.id,
                    tag: p.tag,
                    kind: p.kind,
                })
            }),
            "cherry-pick" => parts(rest, &["id:", "parent:", "tag:"]).and_then(|p| match p.id {
                Some(commit) => Ok(GitAction::CherryPick {
                    commit,
                    parent: p.parent,
                    tag: p.tag,
                }),
                None => Err("cherry-pick needs the commit to repeat".into()),
            }),
            other => Err(format!(
                "\"{}\" is not a step of a git graph",
                excerpt(other)
            )),
        };
        let action = match read {
            Ok(a) => a,
            Err(m) => return fail(c, at, m, HINT),
        };
        Limits::check("the number of steps", g.actions.len() + 1, limits.max_nodes)?;
        marks.at(format!("/actions/{}", g.actions.len()), at);
        g.actions.push(action);
    }
    Ok(Diagram::GitGraph(g))
}

/// Refuses the text, pointing at the line that starts at `at`.
fn fail<T>(c: &mut Cursor<'_>, at: usize, message: String, hint: &str) -> Result<T> {
    c.set_pos(at);
    c.fail(message, Some(hint))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse as read;

    fn graph(src: &str) -> GitGraph {
        match read(src, &Limits::default()).unwrap().diagram {
            Diagram::GitGraph(g) => g,
            other => panic!("not a git graph: {other:?}"),
        }
    }

    #[test]
    fn reads_every_step() {
        let g = graph(
            "gitGraph TB:\n  commit\n  commit id: \"Alpha\" tag: \"v1.0\" type: HIGHLIGHT\n  branch develop order: 2\n  commit id:\"b\" msg: \"hello there\"\n  checkout main\n  commit \"old message\"\n  merge develop id: \"m\" tag: \"rel\" type: REVERSE\n  switch develop\n  branch \"feature/x y\"\n  cherry-pick id: \"m\" parent: \"b\"\n",
        );
        assert_eq!(g.direction, Some(Direction::Tb));
        assert_eq!(g.actions.len(), 10);
        assert_eq!(
            g.actions[1],
            GitAction::Commit {
                id: Some("Alpha".into()),
                message: None,
                tag: Some("v1.0".into()),
                kind: CommitType::Highlight
            }
        );
        assert_eq!(
            g.actions[2],
            GitAction::Branch {
                name: "develop".into(),
                order: Some(2.0)
            }
        );
        assert!(
            matches!(&g.actions[3], GitAction::Commit { id: Some(i), message: Some(m), .. } if i == "b" && m == "hello there")
        );
        assert!(
            matches!(&g.actions[5], GitAction::Commit { message: Some(m), .. } if m == "old message")
        );
        assert!(
            matches!(&g.actions[6], GitAction::Merge { name, kind: CommitType::Reverse, .. } if name == "develop")
        );
        assert_eq!(
            g.actions[7],
            GitAction::Checkout {
                name: "develop".into()
            }
        );
        assert!(matches!(&g.actions[8], GitAction::Branch { name, .. } if name == "feature/x y"));
        assert!(
            matches!(&g.actions[9], GitAction::CherryPick { commit, parent: Some(p), .. } if commit == "m" && p == "b")
        );
    }

    #[test]
    fn says_what_is_wrong() {
        for (src, word, line) in [
            ("gitGraph RL\ncommit\n", "not a direction", "line 1"),
            ("gitGraph\ncommit id:\n", "value is missing", "line 2"),
            ("gitGraph\ncommit id: \"a\n", "not closed", "line 2"),
            ("gitGraph\ncommit type: BIG\n", "not a type", "line 2"),
            ("gitGraph\ncommit\nbranch\n", "name of the branch", "line 3"),
            ("gitGraph\ncommit\npush\n", "not a step", "line 3"),
            (
                "gitGraph\ncommit\ncherry-pick tag: \"a\"\n",
                "needs the commit",
                "line 3",
            ),
            (
                "gitGraph\ncommit\ncheckout nowhere\n",
                "no branch",
                "line 3",
            ),
            (
                "gitGraph\ncommit\nbranch a order: x\n",
                "not a number",
                "line 3",
            ),
        ] {
            let e = read(src, &Limits::default()).unwrap_err().to_string();
            assert!(e.contains(word) && e.contains(line), "{src}: {e}");
        }
    }
}
