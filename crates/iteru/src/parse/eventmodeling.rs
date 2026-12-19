//! Reads event models in the Mermaid notation.

use std::collections::HashMap;

use super::{Cursor, Marks, accessibility, closing_brace, excerpt, unquote};
use crate::error::{Result, suggest};
use crate::limits::Limits;
use crate::model::{Diagram, EventFrame, EventModel, FrameKind, Meta};

const HINT: &str = "write lines like: tf 01 ui Cart, tf 02 cmd AddItem { id: 1 }, tf 03 evt Shop.ItemAdded [[Data1]], rf 04 rmo Items ->> 03, data Data1 { id: 1 }";
const KINDS: &[&str] = &[
    "ui",
    "pcr",
    "processor",
    "cmd",
    "command",
    "rmo",
    "readmodel",
    "evt",
    "event",
];

/// What stands between braces, with the type in front of them.
struct Data {
    kind: Option<String>,
    text: String,
}

/// Reads `` `type`{ … } ``, over several lines if need be. `None` if there
/// is none here.
fn data(c: &mut Cursor<'_>) -> Result<Option<Data>> {
    let at = c.pos();
    let mut kind = None;
    if c.eat("`") {
        let word = c.take_while(|ch| ch != '`' && ch != '\n').trim();
        if !c.eat("`") {
            return fail(c, at, "the type is not closed with `".into(), HINT);
        }
        kind = Some(word.to_string()).filter(|w| !w.is_empty());
        c.skip_space();
    }
    if !c.starts_with("{") {
        if kind.is_some() {
            return c.fail("after the type come the data in { }", Some(HINT));
        }
        return Ok(None);
    }
    let Some(end) = closing_brace(c.rest()) else {
        return fail(c, at, "the data are not closed with }".into(), HINT);
    };
    let text = &c.rest()[1..end];
    c.set_pos(c.pos() + end + 1);
    // Without the space all lines have in front.
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    let common = lines
        .iter()
        .skip(1)
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start().len())
        .min()
        .unwrap_or(0);
    let mut out: Vec<&str> = Vec::with_capacity(lines.len());
    for (i, l) in lines.iter().enumerate() {
        out.push(if i == 0 {
            l.trim_start()
        } else {
            l.get(common..).unwrap_or("")
        });
    }
    let text = out.join("\n").trim_matches('\n').to_string();
    Ok(Some(Data { kind, text }))
}

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    let _ = c.eat_word("eventmodeling");
    let mut d = EventModel::default();
    let mut blocks: HashMap<String, Data> = HashMap::new();
    // Frames that take their data from a block, with the place of its name.
    let mut waiting: Vec<(usize, String, usize)> = Vec::new();
    let mut relations = 0usize;
    loop {
        c.skip_blank();
        if c.at_end() {
            break;
        }
        if accessibility(c, meta)? {
            continue;
        }
        let at = c.pos();
        let word = c.take_while(char::is_alphabetic);
        let reset = match word {
            "tf" | "timeframe" => false,
            "rf" | "resetframe" => true,
            "title" => {
                meta.title = Some(unquote(c.take_line()).to_string());
                continue;
            }
            "data" => {
                c.skip_space();
                let place = c.pos();
                let name = c.take_while(|ch| !ch.is_whitespace() && ch != '{' && ch != '`');
                if name.is_empty() {
                    return c.fail("the data have no name", Some(HINT));
                }
                c.skip_space();
                let Some(found) = data(c)? else {
                    return c.fail("the data in { } are missing here", Some(HINT));
                };
                end_of_line(c)?;
                Limits::check("the number of data", blocks.len() + 1, limits.max_nodes)?;
                if blocks.insert(name.to_string(), found).is_some() {
                    let m = format!("the data \"{}\" are there twice", excerpt(name));
                    return fail(c, place, m, "give each of them a name of its own");
                }
                continue;
            }
            _ => {
                let hint = suggest(
                    word,
                    ["tf", "rf", "timeframe", "resetframe", "data", "title"],
                );
                c.set_pos(at);
                let m = format!("cannot read \"{}\"", excerpt(c.line_from(at)));
                return c.fail(m, Some(hint.as_deref().unwrap_or(HINT)));
            }
        };
        c.skip_space();
        let id = c.take_while(|ch| ch.is_alphanumeric() || ch == '_');
        if id.is_empty() {
            return c.fail("the number of the frame is missing here", Some(HINT));
        }
        c.skip_space();
        let place = c.pos();
        let word = c.take_while(char::is_alphabetic);
        let Some(kind) = FrameKind::parse(word) else {
            let hint = suggest(word, KINDS.iter().copied());
            return fail(
                c,
                place,
                format!("\"{}\" is not a type of frame", excerpt(word)),
                hint.as_deref()
                    .unwrap_or("a frame is a ui, pcr, cmd, rmo or evt"),
            );
        };
        c.skip_space();
        let full = if c.eat("\"") {
            let text = c.take_while(|ch| ch != '"' && ch != '\n');
            if !c.eat("\"") {
                return c.fail("the name is not closed with its quote", Some(HINT));
            }
            text
        } else {
            let word = c.take_while(|ch| ch.is_alphanumeric() || matches!(ch, '_' | '.' | '-'));
            // The arrow may stand right behind the name.
            match word.strip_suffix('-').filter(|_| c.starts_with(">>")) {
                Some(w) => {
                    c.set_pos(c.pos() - 1);
                    w
                }
                None => word,
            }
        };
        if full.is_empty() {
            return c.fail("the name of the frame is missing here", Some(HINT));
        }
        // The last dot parts the name from the namespace.
        let (namespace, name) = match full.rsplit_once('.') {
            Some((space, name)) if !space.is_empty() && !name.is_empty() => {
                (Some(space.to_string()), name)
            }
            _ => (None, full),
        };
        let mut frame = EventFrame {
            id: id.to_string(),
            kind,
            name: name.to_string(),
            namespace,
            data: None,
            data_type: None,
            from: Vec::new(),
            reset,
        };
        Limits::check("the number of frames", d.frames.len() + 1, limits.max_nodes)?;
        loop {
            c.skip_space();
            if c.at_line_end() {
                break;
            }
            let place = c.pos();
            if c.eat("->>") {
                c.skip_space();
                let from = c.take_while(|ch| ch.is_alphanumeric() || ch == '_');
                if from.is_empty() {
                    return c.fail("after ->> comes the number of a frame", Some(HINT));
                }
                relations += 1;
                Limits::check("the number of relations", relations, limits.max_edges)?;
                marks.at(
                    format!("/frames/{}/from/{}", d.frames.len(), frame.from.len()),
                    place,
                );
                frame.from.push(from.to_string());
            } else if c.eat("[[") {
                let name = c.take_while(|ch| ch != ']' && ch != '\n').trim();
                if !c.eat("]]") {
                    return fail(
                        c,
                        place,
                        "the name of the data is not closed with ]]".into(),
                        HINT,
                    );
                }
                waiting.push((d.frames.len(), name.to_string(), place));
            } else if let Some(found) = data(c)? {
                if frame.data.is_some() {
                    let m = "a frame has its data in one place".into();
                    return fail(c, place, m, "write all of them into one pair of braces");
                }
                frame.data = Some(found.text);
                frame.data_type = found.kind;
            } else {
                let m = format!("cannot read \"{}\" here", excerpt(c.line_from(place)));
                return c.fail(m, Some(HINT));
            }
        }
        marks.at(format!("/frames/{}", d.frames.len()), at);
        d.frames.push(frame);
    }
    // One block may serve many frames: what that adds up to is counted.
    let mut chars = 0usize;
    for (frame, name, place) in waiting {
        let Some(found) = blocks.get(&name) else {
            let hint = suggest(&name, blocks.keys().map(String::as_str));
            return fail(
                c,
                place,
                format!("there are no data \"{}\"", excerpt(&name)),
                hint.as_deref()
                    .unwrap_or("write them down with: data Name { key: value }"),
            );
        };
        chars += found.text.len();
        Limits::check("the length of all data", chars, limits.max_text_chars)?;
        d.frames[frame].data = Some(found.text.clone());
        d.frames[frame].data_type.clone_from(&found.kind);
    }
    Ok(Diagram::EventModel(d))
}

fn end_of_line(c: &mut Cursor<'_>) -> Result<()> {
    c.skip_space();
    if c.at_line_end() {
        return Ok(());
    }
    let m = format!("cannot read \"{}\" here", excerpt(c.line_from(c.pos())));
    c.fail(m, Some(HINT))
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

    #[test]
    fn reads_frames_data_and_relations() {
        let src = "eventmodeling\ntitle Shop\ntf 01 ui CartUI\ntimeframe 02 command AddItem { a: 'x}' }\ntf 03 evt My.Shop.ItemAdded [[D]]\nrf 04 rmo Items `json`{ \"a\": {\"b\": 1} } ->> 03 ->>01\ndata D `md`{\n  one: 'it\n    two: 2\n}\n";
        let doc = read(src, &Limits::default()).unwrap();
        let Diagram::EventModel(d) = doc.diagram else {
            panic!("not an event model");
        };
        assert_eq!(d.frames.len(), 4);
        assert_eq!(d.frames[1].data.as_deref(), Some("a: 'x}'"));
        assert_eq!(d.frames[2].namespace.as_deref(), Some("My.Shop"));
        assert_eq!(d.frames[2].name, "ItemAdded");
        assert_eq!(d.frames[2].data.as_deref(), Some("one: 'it\n  two: 2"));
        assert_eq!(d.frames[2].data_type.as_deref(), Some("md"));
        assert_eq!(d.frames[3].data.as_deref(), Some("\"a\": {\"b\": 1}"));
        assert!(d.frames[3].reset && d.frames[3].from == ["03", "01"]);
        for (body, word, line) in [
            ("tf 01 uo A", "not a type", "line 2"),
            ("tf ui A", "not a type", "line 2"),
            ("tf 01 ui", "name of the frame", "line 2"),
            ("tf 01 ui A { x", "not closed", "line 2"),
            ("tf 01 ui A\ntf 02 ui B [[X]]", "no data", "line 3"),
            ("tf 01 ui A\ntf 01 ui B", "used twice", "line 3"),
            ("tf 01 ui A ->> 9", "frame", "line 2"),
            ("tf 01 ui A what", "cannot read", "line 2"),
            ("frame 01", "cannot read", "line 2"),
        ] {
            let e = read(&format!("eventmodeling\n{body}"), &Limits::default())
                .unwrap_err()
                .to_string();
            assert!(e.contains(word) && e.contains(line), "{body}: {e}");
        }
    }
}
