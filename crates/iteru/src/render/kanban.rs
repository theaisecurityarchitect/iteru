//! Draws kanban boards.

use serde_json::{Map, Value};

use super::draw::safe_link;
use crate::error::Result;
use crate::geom::{Color, Point, Rect};
use crate::limits::Deadline;
use crate::model::{Kanban, Priority};
use crate::scene::{Anchor, Group, Item, Role, Shape, Stroke};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::{Config, num};

/// The room between a text and the edge of what it stands in.
const PAD: f64 = 10.0;
/// The room between two columns and between two tasks.
const GAP: f64 = 10.0;

fn priority_colour(p: Priority) -> Color {
    Color::hex(match p {
        Priority::VeryHigh => 0xd32f2f,
        Priority::High => 0xf57c00,
        Priority::Low => 0x1976d2,
        Priority::VeryLow => 0x90caf9,
    })
}

/// Whether the place for the ticket stands behind the name of the machine in
/// an address: a ticket must not choose the machine a link leads to.
fn ticket_behind_host(base: &str) -> bool {
    let before = base.split("#TICKET#").next().unwrap_or_default();
    match before.split_once("//") {
        Some((_, rest)) => rest.contains(['/', '?', '#']),
        None => before.len() < base.len() && before.contains(':') || before.len() == base.len(),
    }
}

/// A text as a part of an address: all but letters, digits and `-._~` is
/// written as `%` with its bytes, so that it cannot change where the address
/// leads.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub(super) fn draw(
    k: &Kanban,
    cfg: &Config,
    config: &Map<String, Value>,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let settings = config.get("kanban").and_then(Value::as_object);
    let width = num(settings, "sectionWidth", 200.0, 80.0, 1000.0);
    let base_url = settings
        .and_then(|m| m.get("ticketBaseUrl"))
        .and_then(Value::as_str)
        .filter(|u| u.len() <= 1024);
    let size = theme.font_size * 0.875;
    let small = size * 0.8;
    let inner = width - 2.0 * PAD;
    let lay = |text: &str, style: &TextStyle, room: f64| {
        TextBlock::layout(&RichText::parse(text, false), style, Some(room))
    };
    let card_fill = if theme.dark {
        theme.background.lighten(8.0)
    } else {
        Color::WHITE
    };

    // Lay out every column from its top; the tallest gives all their height.
    struct Card {
        y: f64,
        h: f64,
        items: Vec<Item>,
        id: String,
        link: Option<String>,
    }
    struct Column {
        x: f64,
        w: f64,
        head: TextBlock,
        cards: Vec<Card>,
        bottom: f64,
    }
    let mut columns: Vec<Column> = Vec::new();
    let mut x = 0.0;
    for column in &k.columns {
        deadline.check()?;
        let head = lay(
            &column.label,
            &TextStyle::new(size, theme.text).bold(),
            inner,
        );
        // Texts that cannot be broken make their column wider.
        let mut texts: Vec<(TextBlock, Option<TextBlock>, Option<TextBlock>)> = Vec::new();
        let mut w = width.max(head.width + 2.0 * PAD);
        for task in &column.tasks {
            let label = lay(
                &task.label,
                &TextStyle::new(size, theme.text),
                inner - 2.0 * PAD,
            );
            let faint = TextStyle::new(small, theme.text.mix(card_fill, 0.3));
            let ticket = task
                .ticket
                .as_deref()
                .filter(|t| !t.trim().is_empty())
                .map(|t| lay(t, &faint, inner / 2.0 - PAD));
            let assigned = task
                .assigned
                .as_deref()
                .filter(|t| !t.trim().is_empty())
                .map(|t| lay(t, &faint, inner / 2.0 - PAD));
            let foot = ticket.as_ref().map_or(0.0, |b| b.width)
                + assigned.as_ref().map_or(0.0, |b| b.width)
                + GAP;
            w = w.max(label.width.max(foot) + 4.0 * PAD);
            texts.push((label, ticket, assigned));
        }
        let mut y = PAD + head.height + PAD;
        let mut cards = Vec::new();
        for (task, (label, ticket, assigned)) in column.tasks.iter().zip(texts) {
            let foot = ticket
                .as_ref()
                .into_iter()
                .chain(&assigned)
                .fold(0.0, |h: f64, b| h.max(b.height));
            let h = PAD + label.height + if foot > 0.0 { 6.0 + foot } else { 0.0 } + PAD;
            let r = Rect::new(x + PAD, y, w - 2.0 * PAD, h);
            let mut items = vec![Item::Shape(Shape::rect(
                r,
                4.0,
                Some(card_fill),
                Some(Stroke::new(theme.node_border.with_alpha(0.6), 1.0)),
            ))];
            if let Some(p) = task.priority {
                // A bar down the left edge says how urgent the task is.
                items.push(Item::Shape(Shape::rect(
                    Rect::new(r.x, r.y + 3.0, 4.0, (r.h - 6.0).max(1.0)),
                    2.0,
                    Some(priority_colour(p)),
                    None,
                )));
            }
            label.draw(&mut items, Point::new(r.x + PAD, r.y + PAD), Anchor::Start);
            let foot_y = r.y + PAD + label.height + 6.0;
            if let Some(ticket) = &ticket {
                ticket.draw(&mut items, Point::new(r.x + PAD, foot_y), Anchor::Start);
            }
            if let Some(assigned) = &assigned {
                assigned.draw(&mut items, Point::new(r.x + r.w - PAD, foot_y), Anchor::End);
            }
            let link = base_url
                .filter(|base| ticket_behind_host(base))
                .zip(task.ticket.as_ref())
                .and_then(|(base, ticket)| {
                    safe_link(Some(&base.replace("#TICKET#", &escaped(ticket.trim()))))
                });
            cards.push(Card {
                y,
                h,
                items,
                id: task.id.clone().unwrap_or_else(|| task.label.clone()),
                link,
            });
            y += h + GAP;
        }
        columns.push(Column {
            x,
            w,
            head,
            cards,
            bottom: if column.tasks.is_empty() {
                y
            } else {
                y - GAP + PAD
            },
        });
        x += w + GAP;
    }
    let height = columns.iter().fold(60.0, |h: f64, c| h.max(c.bottom));

    let mut out = Vec::new();
    for (i, (column, laid)) in k.columns.iter().zip(columns).enumerate() {
        deadline.check()?;
        let colour = theme.series_colour(i);
        let mut items = vec![Item::Shape(Shape::rect(
            Rect::new(laid.x, 0.0, laid.w, height),
            6.0,
            Some(colour.mix(theme.background, 0.82)),
            Some(Stroke::new(colour, 1.0)),
        ))];
        laid.head.draw(
            &mut items,
            Point::new(laid.x + laid.w / 2.0, PAD),
            Anchor::Middle,
        );
        for card in laid.cards {
            debug_assert!(card.y + card.h <= height + 0.5);
            items.push(Item::Group(Group {
                role: Role::Node,
                id: Some(card.id),
                link: card.link,
                items: card.items,
                ..Group::default()
            }));
        }
        out.push(Item::Group(Group {
            role: Role::Cluster,
            id: Some(column.id.clone().unwrap_or_else(|| column.label.clone())),
            items,
            ..Group::default()
        }));
    }
    Ok(out)
}
