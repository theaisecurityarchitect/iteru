//! The history a git graph describes: which commit stands on which branch
//! and what it follows. The checks and the drawing both read it from here.

use std::collections::HashMap;

use serde_json::{Map, Value};

use crate::error::{Problem, suggest};
use crate::model::{CommitType, GitAction, GitGraph};

/// A commit.
#[derive(Debug, Clone, PartialEq)]
pub struct Commit {
    /// Its name.
    pub id: String,
    /// Whether the name is shown: a merge or a picked commit that was given
    /// none does not show the one made up for it.
    pub named: bool,
    /// The place of its branch in the list of branches.
    pub branch: usize,
    /// The commits it follows: one, or two for a merge.
    pub parents: Vec<usize>,
    /// How it is drawn.
    pub kind: CommitType,
    /// Its tag.
    pub tag: Option<String>,
    /// Whether it merges a branch in.
    pub merge: bool,
    /// Whether it repeats a commit of another branch.
    pub cherry: bool,
}

/// A branch.
#[derive(Debug, Clone, PartialEq)]
pub struct Branch {
    /// Its name.
    pub name: String,
    /// Where it stands among the others: smaller numbers first. Branches
    /// without a number stand between 0 and 1, in the order they were made.
    pub order: Option<f64>,
    /// Its last commit.
    pub head: Option<usize>,
}

/// Commits and branches in the order they were made.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct History {
    /// The commits.
    pub commits: Vec<Commit>,
    /// The branches; the first is the main branch.
    pub branches: Vec<Branch>,
}

/// The name and the place of the main branch, from the settings.
pub fn main_branch(config: &Map<String, Value>) -> (String, f64) {
    let settings = config.get("gitGraph").and_then(Value::as_object);
    let name = settings
        .and_then(|m| m.get("mainBranchName"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|n| !n.is_empty() && n.chars().count() <= 200)
        .unwrap_or("main");
    let order = settings
        .and_then(|m| m.get("mainBranchOrder"))
        .and_then(Value::as_f64)
        .filter(|o| (0.0..=1e9).contains(o))
        .unwrap_or(0.0);
    (name.to_string(), order)
}

/// A name for a commit that has none: its number and a few letters that
/// look like a hash and are the same every time.
fn made_up(n: usize) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in (n as u64).to_le_bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{n}-{:07x}", h & 0x0fff_ffff)
}

fn shown(s: &str) -> String {
    s.chars().take(40).collect()
}

/// Plays the steps of a git graph. What cannot be done is added to
/// `problems` and left out.
pub fn history(g: &GitGraph, main: &str, main_order: f64, problems: &mut Vec<Problem>) -> History {
    let mut h = History {
        commits: Vec::new(),
        branches: vec![Branch {
            name: main.to_string(),
            order: Some(main_order),
            head: None,
        }],
    };
    let mut branch_at: HashMap<String, usize> = HashMap::from([(main.to_string(), 0)]);
    let mut commit_at: HashMap<String, usize> = HashMap::new();
    let mut current = 0usize;
    let mut problem = |i: usize, message: String, hint: Option<String>| {
        if problems.len() < 20 {
            problems.push(Problem::at_path(format!("/actions/{i}"), message).hint_opt(hint));
        }
    };
    for (i, action) in g.actions.iter().enumerate() {
        // The name a new commit gets, unless it is taken.
        let name = |id: &Option<String>,
                    h: &History,
                    commit_at: &HashMap<String, usize>|
         -> Option<String> {
            match id {
                Some(id) if commit_at.contains_key(id) => None,
                Some(id) => Some(id.clone()),
                None => {
                    let mut n = h.commits.len();
                    let mut made = made_up(n);
                    while commit_at.contains_key(&made) {
                        n += 1;
                        made = made_up(n);
                    }
                    Some(made)
                }
            }
        };
        let taken = |id: &Option<String>| {
            format!(
                "there is a commit named \"{}\" already",
                shown(id.as_deref().unwrap_or_default())
            )
        };
        match action {
            GitAction::Commit { id, tag, kind, .. } => {
                let Some(made) = name(id, &h, &commit_at) else {
                    problem(i, taken(id), Some("give every commit its own id".into()));
                    continue;
                };
                commit_at.insert(made.clone(), h.commits.len());
                // It follows the last commit of its branch; on a new branch
                // that is the commit the branch started at.
                let parents = h.branches[current].head.into_iter().collect();
                h.branches[current].head = Some(h.commits.len());
                h.commits.push(Commit {
                    id: made,
                    named: true,
                    branch: current,
                    parents,
                    kind: *kind,
                    tag: tag.clone(),
                    merge: false,
                    cherry: false,
                });
            }
            GitAction::Branch { name, order } => {
                if branch_at.contains_key(name) {
                    problem(
                        i,
                        format!("there is a branch named \"{}\" already", shown(name)),
                        Some(format!("to go on there, write: checkout {}", shown(name))),
                    );
                    continue;
                }
                branch_at.insert(name.clone(), h.branches.len());
                let head = h.branches[current].head;
                current = h.branches.len();
                h.branches.push(Branch {
                    name: name.clone(),
                    order: *order,
                    head,
                });
            }
            GitAction::Checkout { name } => match branch_at.get(name) {
                Some(&b) => current = b,
                None => problem(
                    i,
                    format!("there is no branch named \"{}\"", shown(name)),
                    suggest(name, h.branches.iter().map(|b| b.name.as_str()))
                        .or_else(|| Some(format!("make it first: branch {}", shown(name)))),
                ),
            },
            GitAction::Merge {
                name: other,
                id,
                tag,
                kind,
            } => {
                let Some(&from) = branch_at.get(other) else {
                    problem(
                        i,
                        format!("there is no branch named \"{}\" to merge", shown(other)),
                        suggest(other, h.branches.iter().map(|b| b.name.as_str())),
                    );
                    continue;
                };
                if from == current {
                    problem(i, "a branch cannot be merged into itself".into(), None);
                    continue;
                }
                let (Some(ours), Some(theirs)) = (h.branches[current].head, h.branches[from].head)
                else {
                    problem(
                        i,
                        "both branches need a commit before one is merged into the other".into(),
                        None,
                    );
                    continue;
                };
                if ours == theirs {
                    problem(
                        i,
                        format!("the branch \"{}\" has nothing new to merge", shown(other)),
                        Some("commit on it first".into()),
                    );
                    continue;
                }
                let Some(made) = name(id, &h, &commit_at) else {
                    problem(i, taken(id), Some("give every commit its own id".into()));
                    continue;
                };
                commit_at.insert(made.clone(), h.commits.len());
                h.branches[current].head = Some(h.commits.len());
                h.commits.push(Commit {
                    id: made,
                    named: id.is_some(),
                    branch: current,
                    parents: vec![ours, theirs],
                    kind: *kind,
                    tag: tag.clone(),
                    merge: true,
                    cherry: false,
                });
            }
            GitAction::CherryPick {
                commit,
                parent,
                tag,
            } => {
                let Some(&source) = commit_at.get(commit) else {
                    problem(
                        i,
                        format!("there is no commit named \"{}\" to pick", shown(commit)),
                        Some("a commit gets its name with id: \"name\"".into()),
                    );
                    continue;
                };
                if h.commits[source].branch == current {
                    problem(
                        i,
                        "the commit is on the current branch already".into(),
                        Some("check out another branch first".into()),
                    );
                    continue;
                }
                let Some(ours) = h.branches[current].head else {
                    problem(
                        i,
                        "the current branch needs a commit before one is picked onto it".into(),
                        None,
                    );
                    continue;
                };
                if h.commits[source].merge {
                    let fits = parent
                        .as_ref()
                        .and_then(|p| commit_at.get(p))
                        .is_some_and(|p| h.commits[source].parents.contains(p));
                    if !fits {
                        problem(
                            i,
                            "to pick a merge commit, name one of the two commits it merged".into(),
                            Some("write: cherry-pick id: \"merge\" parent: \"commit\"".into()),
                        );
                        continue;
                    }
                }
                let made = name(&None, &h, &commit_at).unwrap_or_default();
                commit_at.insert(made.clone(), h.commits.len());
                h.branches[current].head = Some(h.commits.len());
                let note = match parent {
                    Some(p) if h.commits[source].merge => {
                        format!("cherry-pick:{commit}|parent:{p}")
                    }
                    _ => format!("cherry-pick:{commit}"),
                };
                h.commits.push(Commit {
                    id: made,
                    named: false,
                    branch: current,
                    parents: vec![ours],
                    kind: CommitType::Normal,
                    tag: Some(tag.clone().unwrap_or(note)).filter(|t| !t.is_empty()),
                    merge: false,
                    cherry: true,
                });
            }
        }
    }
    h
}

impl History {
    /// The branches from the first lane to the last, as places in the list.
    pub fn lanes(&self) -> Vec<usize> {
        let n = self.branches.len() as f64 + 1.0;
        let key = |i: usize| self.branches[i].order.unwrap_or(i as f64 / n);
        let mut lanes: Vec<usize> = (0..self.branches.len()).collect();
        lanes.sort_by(|a, b| key(*a).total_cmp(&key(*b)));
        lanes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(json: &str) -> (History, Vec<Problem>) {
        let g: GitGraph = serde_json::from_str(json).unwrap();
        let mut problems = Vec::new();
        let h = history(&g, "main", 0.0, &mut problems);
        (h, problems)
    }

    #[test]
    fn commits_follow_their_branch_and_merges_have_two_parents() {
        let (h, problems) = play(
            r#"{"actions":[{"action":"commit","id":"a"},{"action":"branch","name":"dev"},{"action":"commit","id":"b"},{"action":"checkout","name":"main"},{"action":"commit","id":"c"},{"action":"merge","name":"dev","id":"m"},{"action":"checkout","name":"dev"},{"action":"cherry_pick","commit":"c"}]}"#,
        );
        assert!(problems.is_empty(), "{problems:?}");
        let by = |id: &str| h.commits.iter().position(|c| c.id == id).unwrap();
        assert_eq!(h.commits[by("a")].parents, Vec::<usize>::new());
        assert_eq!(h.commits[by("b")].parents, [by("a")]);
        assert_eq!(h.commits[by("b")].branch, 1);
        assert_eq!(h.commits[by("c")].parents, [by("a")]);
        assert_eq!(h.commits[by("m")].parents, [by("c"), by("b")]);
        assert!(h.commits[by("m")].merge);
        let picked = h.commits.last().unwrap();
        assert!(picked.cherry && picked.parents == [by("b")]);
        assert_eq!(picked.tag.as_deref(), Some("cherry-pick:c"));
        assert_eq!(h.branches[1].head, Some(h.commits.len() - 1));
    }

    #[test]
    fn what_cannot_be_done_is_said() {
        for (steps, word) in [
            (
                r#"{"action":"commit","id":"a"},{"action":"commit","id":"a"}"#,
                "already",
            ),
            (r#"{"action":"branch","name":"main"}"#, "already"),
            (r#"{"action":"checkout","name":"mian"}"#, "did you mean"),
            (r#"{"action":"merge","name":"none"}"#, "no branch"),
            (
                r#"{"action":"commit"},{"action":"merge","name":"main"}"#,
                "into itself",
            ),
            (
                r#"{"action":"commit"},{"action":"branch","name":"b"},{"action":"merge","name":"main"}"#,
                "nothing new",
            ),
            (
                r#"{"action":"branch","name":"b"},{"action":"merge","name":"main"}"#,
                "need a commit",
            ),
            (
                r#"{"action":"commit","id":"a"},{"action":"cherry_pick","commit":"a"}"#,
                "current branch",
            ),
            (r#"{"action":"cherry_pick","commit":"zz"}"#, "no commit"),
        ] {
            let (_, problems) = play(&format!(r#"{{"actions":[{steps}]}}"#));
            assert!(
                problems.iter().any(|p| p.to_string().contains(word)),
                "{steps}: {problems:?}"
            );
        }
    }
}
