//! Reads architecture diagrams in the Mermaid notation.

use std::collections::HashMap;

use super::{Cursor, Marks, accessibility, excerpt, unquote};
use crate::error::Result;
use crate::limits::Limits;
use crate::model::{
    ArchAlign, ArchAxis, ArchEdge, ArchGroup, ArchJunction, ArchService, ArchSide, Architecture,
    ArrowHead, Diagram, Meta,
};

const HINT: &str = "write lines like: service db(database)[Orders] in shop, or db:R --> L:web";

fn is_id(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '-'
}

/// A name. A `-` is part of it only between letters: `a--b` is an edge.
fn take_id<'a>(c: &mut Cursor<'a>) -> &'a str {
    let rest = c.rest();
    let mut end = 0;
    let mut chars = rest.char_indices().peekable();
    while let Some((i, ch)) = chars.next() {
        let inner = chars.peek().is_some_and(|(_, n)| is_id(*n) && *n != '-');
        if !is_id(ch) || ch == '-' && (i == 0 || !inner) {
            break;
        }
        end = i + ch.len_utf8();
    }
    c.set_pos(c.pos() + end);
    &rest[..end]
}

/// One end of an edge.
struct End {
    id: String,
    side: ArchSide,
    group: bool,
}

struct Reader<'c> {
    d: Architecture,
    limits: &'c Limits,
    /// The groups by name, to put things in.
    groups: HashMap<String, usize>,
}

impl Reader<'_> {
    /// Reads `(icon)[Text]`, both of which may be missing.
    fn looks(c: &mut Cursor<'_>) -> Result<(Option<String>, Option<String>)> {
        let mut icon = None;
        let mut label = None;
        c.skip_space();
        let at = c.pos();
        if c.eat("(") {
            let text = c
                .take_while(|ch| ch != ')' && ch != '\n')
                .trim()
                .to_string();
            if !c.eat(")") {
                return fail(c, at, "the name of the picture is not closed".into(), HINT);
            }
            icon = Some(unquote(&text).to_string()).filter(|t| !t.is_empty());
            c.skip_space();
        }
        let at = c.pos();
        if c.eat("[") {
            let rest = c.rest();
            let line = &rest[..rest.find('\n').unwrap_or(rest.len())];
            // A text in quotes may hold brackets.
            let t = line.trim_start();
            let skipped = line.len() - t.len();
            let quoted = t
                .strip_prefix('"')
                .and_then(|q| q.find('"'))
                .map(|end| skipped + end + 2)
                .filter(|end| line[*end..].trim_start().starts_with(']'));
            let from = quoted.unwrap_or(0);
            let Some(end) = line[from..].find(']').map(|i| i + from) else {
                return fail(c, at, "the text is not closed".into(), HINT);
            };
            label = Some(unquote(&line[..end]).to_string()).filter(|t| !t.is_empty());
            c.set_pos(c.pos() + end + 1);
        }
        Ok((icon, label))
    }

    /// Reads `in group` and puts the thing there.
    fn home(&mut self, c: &mut Cursor<'_>, id: &str) -> Result<()> {
        c.skip_space();
        let at = c.pos();
        if !c.eat_word("in") {
            return Ok(());
        }
        c.skip_space();
        let group = take_id(c).to_string();
        let Some(&g) = self.groups.get(&group) else {
            return fail(
                c,
                at,
                format!("there is no group named \"{}\" yet", excerpt(&group)),
                "write the group before what is in it, as in: group shop(cloud)[Shop]",
            );
        };
        self.d.groups[g].members.push(id.to_string());
        Ok(())
    }

    fn count(&self) -> Result<()> {
        Limits::check(
            "the number of services, junctions and groups",
            self.d.services.len() + self.d.junctions.len() + self.d.groups.len() + 1,
            self.limits.max_nodes,
        )
    }

    /// Reads `name{group}` with its side, which stands behind the name at
    /// the start of an edge and before it at the end.
    fn end(c: &mut Cursor<'_>, first: bool) -> Result<End> {
        const SIDES: &str = "an edge looks like a:R --> L:b, with T, B, L and R for the sides";
        let at = c.pos();
        let mut side = None;
        let take_side = |c: &mut Cursor<'_>| -> Result<ArchSide> {
            let at = c.pos();
            let word = c.take_while(|ch| ch.is_ascii_alphabetic());
            match word {
                "T" => Ok(ArchSide::Top),
                "B" => Ok(ArchSide::Bottom),
                "L" => Ok(ArchSide::Left),
                "R" => Ok(ArchSide::Right),
                w => {
                    let m = format!("\"{}\" is not a side", excerpt(w));
                    fail(c, at, m, SIDES)
                }
            }
        };
        if !first {
            side = Some(take_side(c)?);
            c.skip_space();
            if !c.eat(":") {
                return fail(c, at, "a : is missing after the side".into(), SIDES);
            }
            c.skip_space();
        }
        let id = take_id(c).to_string();
        if id.is_empty() {
            return fail(c, at, "the name of a service is missing here".into(), SIDES);
        }
        let mut group = false;
        if c.eat("{") {
            if !(c.eat("group") && c.eat("}")) {
                return fail(c, at, "only {group} can stand behind a name".into(), SIDES);
            }
            group = true;
        }
        if first {
            c.skip_space();
            if !c.eat(":") {
                return fail(c, at, "a side is missing after the name".into(), SIDES);
            }
            c.skip_space();
            side = Some(take_side(c)?);
        }
        Ok(End {
            id,
            side: side.unwrap_or(ArchSide::Right),
            group,
        })
    }

    fn edge(&mut self, c: &mut Cursor<'_>, marks: &mut Marks) -> Result<()> {
        let at = c.pos();
        let from = Self::end(c, true)?;
        c.skip_space();
        let back = c.eat("<");
        let mut label = None;
        if !c.eat("--") {
            if !c.eat("-[") {
                return fail(c, at, "a line is missing after the side".into(), HINT);
            }
            let rest = c.rest();
            let line = &rest[..rest.find('\n').unwrap_or(rest.len())];
            let Some(end) = line.find("]-") else {
                return fail(
                    c,
                    at,
                    "the text on the edge is not closed".into(),
                    "write it like a:R -[Text]- L:b",
                );
            };
            label = Some(unquote(&line[..end]).to_string()).filter(|t| !t.is_empty());
            c.set_pos(c.pos() + end + 2);
        }
        let there = c.eat(">");
        c.skip_space();
        let to = Self::end(c, false)?;
        Limits::check(
            "the number of edges",
            self.d.edges.len() + 1,
            self.limits.max_edges,
        )?;
        marks.at(format!("/edges/{}", self.d.edges.len()), at);
        let head = |on: bool| {
            if on {
                ArrowHead::Arrow
            } else {
                ArrowHead::None
            }
        };
        self.d.edges.push(ArchEdge {
            from: from.id,
            to: to.id,
            from_side: from.side,
            to_side: to.side,
            from_group: from.group,
            to_group: to.group,
            label,
            arrow_start: head(back),
            arrow_end: head(there),
        });
        Ok(())
    }
}

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    let _ = c.eat_word("architecture-beta") || c.eat_word("architecture");
    let mut r = Reader {
        d: Architecture::default(),
        limits,
        groups: HashMap::new(),
    };
    loop {
        c.skip_blank();
        if c.at_end() {
            break;
        }
        if accessibility(c, meta)? {
            continue;
        }
        let at = c.pos();
        let word = take_id(c).to_string();
        // A service may have the name of a word of the notation.
        let edge = c.starts_with(":") || c.starts_with("{");
        c.skip_space();
        match word.as_str() {
            _ if edge => {
                c.set_pos(at);
                r.edge(c, marks)?;
            }
            "title" => {
                meta.title = Some(c.take_line().trim().to_string());
                continue;
            }
            "group" | "service" | "junction" => {
                let id = take_id(c).to_string();
                if id.is_empty() {
                    return fail(c, at, format!("the {word} needs a name"), HINT);
                }
                r.count()?;
                let (icon, label) = if word == "junction" {
                    (None, None)
                } else {
                    Reader::looks(c)?
                };
                // Put into its group first: a group is not in itself.
                r.home(c, &id)?;
                match word.as_str() {
                    "group" => {
                        let n = r.d.groups.len();
                        marks.at(format!("/groups/{n}"), at);
                        r.groups.entry(id.clone()).or_insert(n);
                        r.d.groups.push(ArchGroup {
                            id,
                            label,
                            icon,
                            members: Vec::new(),
                        });
                    }
                    "service" => {
                        marks.at(format!("/services/{}", r.d.services.len()), at);
                        r.d.services.push(ArchService { id, label, icon });
                    }
                    _ => {
                        marks.at(format!("/junctions/{}", r.d.junctions.len()), at);
                        r.d.junctions.push(ArchJunction { id });
                    }
                }
            }
            "align" => {
                let axis = c.take_while(|ch| ch.is_ascii_alphabetic());
                let Some(axis) = ArchAxis::parse(axis) else {
                    return fail(
                        c,
                        at,
                        "after align comes row or column".into(),
                        "write it like: align row a b c",
                    );
                };
                Limits::check(
                    "the number of alignments",
                    r.d.align.len() + 1,
                    limits.max_nodes,
                )?;
                let mut members = Vec::new();
                loop {
                    c.skip_space();
                    let id = take_id(c);
                    if id.is_empty() {
                        break;
                    }
                    members.push(id.to_string());
                }
                marks.at(format!("/align/{}", r.d.align.len()), at);
                r.d.align.push(ArchAlign { axis, members });
            }
            _ => {
                let line = c.line_from(at);
                let m = format!("cannot read \"{}\"", excerpt(line.trim()));
                return fail(c, at, m, HINT);
            }
        }
        c.skip_space();
        if !(c.at_line_end() || c.starts_with("%%")) {
            let m = format!("cannot read \"{}\" here", excerpt(c.rest()));
            return c.fail(m, Some(HINT));
        }
        // What is left is a remark.
        c.take_line();
    }
    Ok(Diagram::Architecture(r.d))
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

    fn arch(src: &str) -> Architecture {
        match read(src, &Limits::default()).unwrap().diagram {
            Diagram::Architecture(d) => d,
            other => panic!("not an architecture diagram: {other:?}"),
        }
    }

    #[test]
    fn reads_groups_services_junctions_edges_and_alignments() {
        let d = arch(
            "architecture-beta\n title Shop\n group api(cloud)[API]\n group in_(cloud)[\"Inner [1]\"] in api\n service db(database)[Database] in api\n service web(logos:aws-lambda)[My Web] in in_\n service group(disk)\n junction j in api\n db:L -- R:web\n web{group}:B <--> T:db{group}\n j:R -[sends it]-> L:db\n group:T<--B:j\n align row db j\n",
        );
        assert_eq!(d.groups[0].members, ["in_", "db", "j"]);
        assert_eq!(d.groups[1].label.as_deref(), Some("Inner [1]"));
        assert_eq!(d.services[1].icon.as_deref(), Some("logos:aws-lambda"));
        assert_eq!(d.services[2].label, None);
        let e = &d.edges;
        assert_eq!(
            (e[0].from_side, e[0].to_side),
            (ArchSide::Left, ArchSide::Right)
        );
        assert_eq!(
            (e[0].arrow_start, e[0].arrow_end),
            (ArrowHead::None, ArrowHead::None)
        );
        assert!(e[1].from_group && e[1].to_group);
        assert_eq!(
            (e[1].arrow_start, e[1].arrow_end),
            (ArrowHead::Arrow, ArrowHead::Arrow)
        );
        assert_eq!(e[2].label.as_deref(), Some("sends it"));
        assert_eq!(
            (e[3].from.as_str(), e[3].arrow_start),
            ("group", ArrowHead::Arrow)
        );
        assert_eq!(d.align[0].members, ["db", "j"]);
    }

    #[test]
    fn says_what_is_wrong() {
        for (body, word, line) in [
            ("servce a", "cannot read", "line 2"),
            ("service", "needs a name", "line 2"),
            ("service a(cloud", "not closed", "line 2"),
            ("service a(cloud)[Text", "not closed", "line 2"),
            ("service a in b", "no group named", "line 2"),
            ("service a\nservice a", "used twice", "line 3"),
            ("a:R", "a line is missing", "line 2"),
            ("a:X -- L:b", "not a side", "line 2"),
            ("a:R -- L:", "is missing here", "line 2"),
            ("a{x}:R -- L:b", "only {group}", "line 2"),
            ("a:R -[x L:b", "not closed", "line 2"),
            ("service a\na:R -- L:b", "no service or junction", "line 3"),
            ("service a\na{group}:R -- L:a", "in no group", "line 3"),
            (
                "group g\nservice a in g\ng:R -- L:a",
                "is a group",
                "line 4",
            ),
            ("service a\na:R -- L:a", "with itself", "line 3"),
            ("align a b", "row or column", "line 2"),
            ("service a\nalign row a", "at least two", "line 3"),
            ("service a more", "cannot read", "line 2"),
        ] {
            let src = format!("architecture-beta\n{body}");
            let e = read(&src, &Limits::default()).unwrap_err().to_string();
            assert!(e.contains(word) && e.contains(line), "{src}: {e}");
        }
    }
}
