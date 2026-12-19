//! Reads Ishikawa diagrams in the Mermaid notation: the problem on the first
//! line, its causes below, causes of causes further in.

use super::{Cursor, Marks, accessibility, unquote};
use crate::error::Result;
use crate::limits::Limits;
use crate::model::{Cause, Diagram, Ishikawa, Meta};

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    let _ = c.eat_word("ishikawa-beta") || c.eat_word("ishikawa");
    let mut d = Ishikawa::default();
    let mut seen = false;
    let mut open: Vec<(usize, usize)> = Vec::new();
    let mut count = 0usize;
    loop {
        c.skip_blank();
        if c.at_end() {
            break;
        }
        if accessibility(c, meta)? {
            continue;
        }
        let at = c.pos();
        let col = c.line_col(at).1;
        let text = unquote(c.take_line().trim()).to_string();
        if !seen {
            marks.at("/problem".into(), at);
            d.problem = text;
            seen = true;
            continue;
        }
        count += 1;
        Limits::check("the number of causes", count, limits.max_nodes)?;
        // Whether the causes stand further in than the problem says nothing:
        // only how they stand to one another counts.
        while open.last().is_some_and(|(o, _)| *o >= col) {
            open.pop();
        }
        Limits::check("the nesting of causes", open.len() + 1, limits.max_depth)?;
        let mut list = &mut d.causes;
        let mut path = "/causes".to_string();
        for (_, i) in &open {
            list = &mut list[*i].causes;
            path.push_str(&format!("/{i}/causes"));
        }
        marks.at(format!("{path}/{}", list.len()), at);
        open.push((col, list.len()));
        list.push(Cause {
            label: text,
            causes: Vec::new(),
        });
    }
    Ok(Diagram::Ishikawa(d))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse as read;

    #[test]
    fn reads_the_problem_and_its_causes() {
        let src = "ishikawa\n    Late delivery\n    People\n        Too few\n            Sick leave\n        No training\n    \"Machines\"\n";
        let Diagram::Ishikawa(d) = read(src, &Limits::default()).unwrap().diagram else {
            panic!("not an Ishikawa diagram");
        };
        assert_eq!(d.problem, "Late delivery");
        assert_eq!(d.causes.len(), 2);
        assert_eq!(d.causes[0].causes.len(), 2);
        assert_eq!(d.causes[0].causes[0].causes[0].label, "Sick leave");
        assert_eq!(d.causes[1].label, "Machines");
    }
}
