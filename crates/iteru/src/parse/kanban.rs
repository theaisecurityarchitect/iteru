//! Reads kanban boards: `kanban`.

use super::radar::split_top;
use super::{Cursor, Marks, accessibility, excerpt, unquote};
use crate::error::Result;
use crate::limits::Limits;
use crate::model::{Diagram, Kanban, KanbanColumn, KanbanTask, Meta, Priority};

const HINT: &str =
    "write a column on a line of its own and its tasks under it, further in: id[Text]";
const DATA_HINT: &str = "write what belongs to a task like this: @{ ticket: MC-2037, assigned: 'knsv', priority: 'High' }";

/// A name and a text: `id[Text]`, `[Text]` or just `Text`.
fn node(s: &str) -> Option<(Option<&str>, &str)> {
    let s = s.trim();
    match s.find('[') {
        Some(open) if s.ends_with(']') => {
            let id = s[..open].trim();
            let text = unquote(&s[open + 1..s.len() - 1]);
            Some(((!id.is_empty()).then_some(id), text))
        }
        Some(_) => None,
        None => Some((None, s)),
    }
}

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    c.eat_word("kanban");
    let mut k = Kanban::default();
    // How far in the columns stand.
    let mut column_indent: Option<usize> = None;
    let mut tasks = 0usize;
    loop {
        c.skip_blank();
        if c.at_end() {
            break;
        }
        if accessibility(c, meta)? {
            continue;
        }
        let at = c.pos();
        let indent = c.line_col(at).1;
        let mut line = c.take_line().trim().to_string();
        // What belongs to a task may run over several lines, to its brace.
        if let Some(open) = line.find("@{") {
            let mut guard = 0;
            while !line[open..].contains('}') && !c.at_end() && guard < 64 {
                c.bump();
                line.push(' ');
                line.push_str(c.take_line().trim());
                guard += 1;
            }
            if !line[open..].contains('}') {
                return fail(
                    c,
                    at,
                    "what belongs to the task is not closed with }".into(),
                    DATA_HINT,
                );
            }
        }
        let (head, data) = match line.find("@{") {
            Some(open) => {
                let close = line.rfind('}').unwrap_or(line.len());
                (
                    line[..open].trim(),
                    Some(&line[open + 2..close.max(open + 2)]),
                )
            }
            None => (line.as_str(), None),
        };
        let Some((id, text)) = node(head) else {
            return fail(
                c,
                at,
                format!("cannot read \"{}\" here", excerpt(head)),
                HINT,
            );
        };
        if text.is_empty() {
            return fail(c, at, "there is no text here".into(), HINT);
        }
        let is_column = column_indent.is_none_or(|ci| indent <= ci);
        if is_column {
            column_indent = Some(column_indent.map_or(indent, |ci| ci.min(indent)));
            Limits::check(
                "the number of columns",
                k.columns.len() + 1,
                limits.max_nodes,
            )?;
            marks.at(format!("/columns/{}", k.columns.len()), at);
            k.columns.push(KanbanColumn {
                id: id.map(str::to_string),
                label: text.to_string(),
                tasks: Vec::new(),
            });
            continue;
        }
        let mut task = KanbanTask {
            id: id.map(str::to_string),
            label: text.to_string(),
            ..KanbanTask::default()
        };
        for part in data.map(split_top).unwrap_or_default() {
            if part.is_empty() {
                continue;
            }
            let Some((key, value)) = part.split_once(':') else {
                return fail(
                    c,
                    at,
                    format!("\"{}\" has no value", excerpt(part)),
                    DATA_HINT,
                );
            };
            let value = unquote(value);
            match key.trim() {
                "ticket" => task.ticket = Some(value.to_string()),
                "assigned" => task.assigned = Some(value.to_string()),
                "priority" => {
                    let Some(p) = Priority::parse(value) else {
                        return fail(
                            c,
                            at,
                            format!("\"{}\" is not a priority", excerpt(value)),
                            "a priority is 'Very High', 'High', 'Low' or 'Very Low'",
                        );
                    };
                    task.priority = Some(p);
                }
                // What we do not draw is left out.
                _ => {}
            }
        }
        tasks += 1;
        Limits::check("the number of tasks", tasks, limits.max_nodes)?;
        let ci = k.columns.len() - 1;
        let column = &mut k.columns[ci];
        marks.at(format!("/columns/{ci}/tasks/{}", column.tasks.len()), at);
        column.tasks.push(task);
    }
    Ok(Diagram::Kanban(k))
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

    fn kanban(src: &str) -> Kanban {
        match read(src, &Limits::default()).unwrap().diagram {
            Diagram::Kanban(k) => k,
            other => panic!("not a kanban board: {other:?}"),
        }
    }

    #[test]
    fn reads_columns_tasks_and_what_belongs_to_them() {
        let k = kanban(
            "kanban\n  Todo\n    [Create Documentation]\n    docs[Create Blog about the new diagram]\n  id7[In progress]\n    id6[Create renderer]@{ ticket: MC-2037, assigned: 'knsv', priority: 'Very High' }\n  id11[Done]\n    id5[define getData]@{\n      assigned: \"K, Sveidqvist\"\n      }\n",
        );
        assert_eq!(k.columns.len(), 3);
        assert_eq!(
            (k.columns[0].id.as_deref(), k.columns[0].label.as_str()),
            (None, "Todo")
        );
        assert_eq!(k.columns[0].tasks.len(), 2);
        assert_eq!(k.columns[0].tasks[1].id.as_deref(), Some("docs"));
        assert_eq!(k.columns[1].id.as_deref(), Some("id7"));
        let t = &k.columns[1].tasks[0];
        assert_eq!(t.ticket.as_deref(), Some("MC-2037"));
        assert_eq!(t.assigned.as_deref(), Some("knsv"));
        assert_eq!(t.priority, Some(Priority::VeryHigh));
        assert_eq!(
            k.columns[2].tasks[0].assigned.as_deref(),
            Some("K, Sveidqvist")
        );
    }

    #[test]
    fn says_what_is_wrong() {
        for (src, word) in [
            ("kanban\n a\n  b[c", "cannot read"),
            (
                "kanban\n a\n  b[c]@{ priority: 'Urgent' }",
                "not a priority",
            ),
            ("kanban\n a\n  b[c]@{ ticket }", "has no value"),
            ("kanban\n a\n  b[c]@{ ticket: 1", "not closed"),
            ("kanban\n a\n  []", "no text"),
        ] {
            let e = read(src, &Limits::default()).unwrap_err().to_string();
            assert!(e.contains(word) && e.contains("line 3"), "{src}: {e}");
        }
    }
}
