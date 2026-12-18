//! Reads packet diagrams: `packet`.

use super::{Cursor, Marks, accessibility, excerpt, unquote};
use crate::error::Result;
use crate::limits::Limits;
use crate::model::{Diagram, Meta, Packet, PacketField};
use crate::validate::MAX_PACKET_BITS;

const HINT: &str = "write a field like this: 0-15: \"Source Port\"   or   +16: \"Source Port\"";

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    if !c.eat_word("packet-beta") {
        c.eat_word("packet");
    }
    let mut p = Packet::default();
    // The bit the next field starts at.
    let mut next = 0u64;
    loop {
        c.skip_blank();
        if c.at_end() {
            break;
        }
        if accessibility(c, meta)? {
            continue;
        }
        let at = c.pos();
        let line = c.take_line().trim();
        let (word, rest) = match line.find([' ', '\t']) {
            Some(i) => (&line[..i], line[i..].trim()),
            None => (line, ""),
        };
        if word.eq_ignore_ascii_case("title") {
            if !rest.is_empty() {
                meta.title = Some(unquote(rest).to_string());
            }
            continue;
        }
        let Some((bits, label)) = line.split_once(':') else {
            return fail(
                c,
                at,
                format!("cannot read \"{}\" here", excerpt(line)),
                HINT,
            );
        };
        let bits = bits.trim();
        let number = |text: &str| text.trim().parse::<u32>().ok();
        let count = if let Some(count) = bits.strip_prefix('+') {
            // So many bits from where the field before ended.
            match number(count) {
                Some(n) if n > 0 => u64::from(n),
                _ => {
                    return fail(
                        c,
                        at,
                        format!("\"{}\" is not a number of bits", excerpt(bits)),
                        HINT,
                    );
                }
            }
        } else {
            let (start, end) = match bits.split_once('-') {
                Some((a, b)) => (number(a), number(b)),
                None => (number(bits), number(bits)),
            };
            let (Some(start), Some(end)) = (start, end) else {
                return fail(
                    c,
                    at,
                    format!(
                        "\"{}\" does not say which bits the field has",
                        excerpt(bits)
                    ),
                    HINT,
                );
            };
            if u64::from(start) != next {
                return fail(
                    c,
                    at,
                    format!(
                        "the field starts at bit {start}, but the one before ends at bit {}",
                        next as i128 - 1
                    ),
                    &format!(
                        "fields follow one another without a gap: start this one at {next}, or write +n for n bits"
                    ),
                );
            }
            if end < start {
                return fail(
                    c,
                    at,
                    format!("the field ends at bit {end}, before it starts at bit {start}"),
                    HINT,
                );
            }
            u64::from(end - start) + 1
        };
        Limits::check("the number of fields", p.fields.len() + 1, limits.max_nodes)?;
        next += count;
        if next > MAX_PACKET_BITS {
            return fail(
                c,
                at,
                format!(
                    "with this field the packet has {next} bits; at most {MAX_PACKET_BITS} are drawn"
                ),
                "show a part of the packet, or one field for many bits that are alike",
            );
        }
        marks.at(format!("/fields/{}", p.fields.len()), at);
        p.fields.push(PacketField {
            label: unquote(label).to_string(),
            bits: u32::try_from(count).unwrap_or(u32::MAX),
        });
    }
    Ok(Diagram::Packet(p))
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

    fn packet(src: &str) -> (Packet, Meta) {
        let doc = read(src, &Limits::default()).unwrap();
        match doc.diagram {
            Diagram::Packet(p) => (p, doc.meta),
            other => panic!("not a packet: {other:?}"),
        }
    }

    #[test]
    fn reads_ranges_single_bits_and_counts() {
        let (p, meta) = packet(
            "packet-beta\ntitle UDP Packet\n0-15: \"Source Port\"\n16-31: \"Destination Port\"\n32: \"URG\"\n+7: \"Rest: all of it\"\n40-71: 'Data'\n",
        );
        assert_eq!(meta.title.as_deref(), Some("UDP Packet"));
        let got: Vec<(&str, u32)> = p
            .fields
            .iter()
            .map(|f| (f.label.as_str(), f.bits))
            .collect();
        assert_eq!(
            got,
            [
                ("Source Port", 16),
                ("Destination Port", 16),
                ("URG", 1),
                ("Rest: all of it", 7),
                ("Data", 32)
            ]
        );
    }

    #[test]
    fn says_what_is_wrong_with_a_field() {
        for (src, word) in [
            ("packet\n0-15: \"a\"\n17-20: \"b\"", "ends at bit 15"),
            ("packet\n1-15: \"a\"", "ends at bit -1"),
            ("packet\n0-15: \"a\"\n16-10: \"b\"", "before it starts"),
            ("packet\n+0: \"a\"", "not a number of bits"),
            ("packet\na-b: \"a\"", "which bits"),
            ("packet\nnonsense", "cannot read"),
            ("packet\n0-99999999999: \"a\"", "which bits"),
        ] {
            let e = read(src, &Limits::default()).unwrap_err().to_string();
            assert!(e.contains(word), "{src}: {e}");
        }
    }
}
