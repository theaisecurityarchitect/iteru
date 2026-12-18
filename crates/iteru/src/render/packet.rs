//! Draws packet diagrams.

use serde_json::{Map, Value};

use crate::error::Result;
use crate::geom::{Color, Point, Rect};
use crate::limits::Deadline;
use crate::model::Packet;
use crate::scene::{Anchor, Group, Item, Role, Shape, Stroke};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::{Config, flag, num};

/// The text of a field, as large as asked for if it fits into `w` by `h`:
/// on one line, else broken into lines, else smaller on one line.
fn fitted(text: &str, size: f64, ink: Color, w: f64, h: f64) -> TextBlock {
    let rich = RichText::parse(text, false);
    let style = TextStyle::new(size, ink);
    let one = TextBlock::layout(&rich, &style, None);
    if one.width <= w && one.height <= h {
        return one;
    }
    let broken = TextBlock::layout(&rich, &style, Some(w));
    if broken.width <= w && broken.height <= h {
        return broken;
    }
    let scale = (w / one.width.max(1.0))
        .min(h / one.height.max(1.0))
        .min(1.0);
    TextBlock::layout(&rich, &TextStyle::new((size * scale).max(4.0), ink), None)
}

pub(super) fn draw(
    p: &Packet,
    cfg: &Config,
    config: &Map<String, Value>,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let settings = config.get("packet").and_then(Value::as_object);
    let vars = config
        .get("themeVariables")
        .and_then(Value::as_object)
        .and_then(|m| m.get("packet"))
        .and_then(Value::as_object);
    let colour = |name: &str, default: Color| {
        vars.and_then(|m| m.get(name))
            .and_then(Value::as_str)
            .and_then(Color::parse)
            .unwrap_or(default)
    };
    let row_h = num(settings, "rowHeight", 32.0, 12.0, 400.0);
    let bit_w = num(settings, "bitWidth", 32.0, 4.0, 400.0);
    let per_row = num(settings, "bitsPerRow", 32.0, 1.0, 256.0).round() as u64;
    let show_bits = flag(settings, "showBits", true);
    let gap_x = num(settings, "paddingX", 5.0, 0.0, 100.0).min(bit_w / 2.0);
    let gap_y = num(settings, "paddingY", 5.0, 0.0, 100.0);
    let bit_size = num(vars, "byteFontSize", 10.0, 4.0, 96.0);
    let label_size = num(vars, "labelFontSize", 12.0, 4.0, 96.0);
    let fill = colour("blockFillColor", theme.main_bkg);
    let border = Stroke::new(
        colour("blockStrokeColor", theme.node_border),
        num(vars, "blockStrokeWidth", 1.0, 0.0, 20.0),
    );
    let label_ink = colour("labelColor", theme.node_text);
    let start_style = TextStyle::new(bit_size, colour("startByteColor", theme.text));
    let end_style = TextStyle::new(bit_size, colour("endByteColor", theme.text));
    // The numbers of the bits stand over each row.
    let numbers_h = if show_bits { bit_size * 1.3 + 2.0 } else { 0.0 };
    let pitch = numbers_h + row_h + gap_y;

    let mut out = Vec::new();
    let mut bit = 0u64;
    for (i, field) in p.fields.iter().enumerate() {
        if i % 64 == 0 {
            deadline.check()?;
        }
        let end = bit + u64::from(field.bits);
        let mut items = Vec::new();
        // A field that runs over the end of a row goes on in the next.
        let mut from = bit;
        let mut parts = 0;
        while from < end {
            parts += 1;
            if parts % 256 == 0 {
                deadline.check()?;
            }
            let row = from / per_row;
            let to = end.min((row + 1) * per_row);
            let x = (from % per_row) as f64 * bit_w;
            let w = ((to - from) as f64 * bit_w - gap_x).max(1.0);
            let y = row as f64 * pitch + numbers_h;
            let r = Rect::new(x, y, w, row_h);
            items.push(Item::Shape(Shape::rect(
                r,
                0.0,
                Some(fill),
                Some(border.clone()),
            )));
            fitted(&field.label, label_size, label_ink, w - 4.0, row_h - 2.0)
                .draw_centered(&mut items, r.center());
            if show_bits {
                let top = y - numbers_h;
                let first = TextBlock::simple(&from.to_string(), &start_style);
                if to - from == 1 {
                    first.draw(&mut items, Point::new(x + w / 2.0, top), Anchor::Middle);
                } else {
                    let last = TextBlock::simple(&(to - 1).to_string(), &end_style);
                    // Both numbers only where they do not run into each other.
                    first.draw(&mut items, Point::new(x, top), Anchor::Start);
                    if first.width + last.width + 4.0 <= w {
                        last.draw(&mut items, Point::new(x + w, top), Anchor::End);
                    }
                }
            }
            from = to;
        }
        out.push(Item::Group(Group {
            role: Role::Node,
            id: Some(field.label.clone()),
            items,
            ..Group::default()
        }));
        bit = end;
    }
    Ok(out)
}
