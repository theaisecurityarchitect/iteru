//! Draws railroad diagrams: each rule as a track from a start to an end.

use serde_json::{Map, Value};

use super::draw::{arrow_head, ink_on};
use crate::error::Result;
use crate::geom::{Color, Point, Rect};
use crate::limits::Deadline;
use crate::model::{Railroad, Track, TrackType};
use crate::scene::{Anchor, Geom, Group, Item, PathBuilder, Role, Shape, Stroke};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::{Config, Theme, num};

/// The radius of the bends.
const R: f64 = 10.0;
/// The room between parts that follow one another.
const GAP: f64 = 18.0;
/// The room between tracks above one another.
const AIR: f64 = 12.0;

enum What {
    Box(TrackType, TextBlock),
    Row(Vec<Part>),
    /// Each with its distance below the first.
    Branches(Vec<(f64, Part)>),
    /// A way past the part, so far above it.
    Skip(f64, Box<Part>),
    /// A way back, so far below the part, with how often.
    Loop(f64, Option<TextBlock>, Box<Part>),
    Frame(TextBlock, Box<Part>),
}

/// A part with its size: to the right, and up and down from its track.
struct Part {
    w: f64,
    up: f64,
    down: f64,
    what: What,
}

struct Pen<'a> {
    theme: &'a Theme,
    size: f64,
    terminal: Color,
    other: Color,
    track: Stroke,
    deadline: &'a Deadline,
}

/// How often a repeat runs, if that is worth saying.
fn times(min: u32, max: Option<u32>) -> Option<String> {
    match (min, max) {
        (0 | 1, None) => None,
        (0 | 1, Some(m)) => Some(format!("at most {m} times")),
        (n, None) => Some(format!("at least {n} times")),
        (n, Some(m)) if n == m => Some(format!("{n} times")),
        (n, Some(m)) => Some(format!("{n} to {m} times")),
    }
}

impl Pen<'_> {
    fn text(&self, t: &str, scale: f64, ink: Color) -> TextBlock {
        TextBlock::layout(
            &RichText::plain(t),
            &TextStyle::new(self.size * scale, ink),
            Some(320.0),
        )
    }

    fn row(&self, items: &[Track]) -> Result<Part> {
        if let [only] = items {
            return self.part(only);
        }
        let parts = items
            .iter()
            .map(|t| self.part(t))
            .collect::<Result<Vec<_>>>()?;
        Ok(row_of(parts))
    }

    fn part(&self, t: &Track) -> Result<Part> {
        self.deadline.check()?;
        Ok(match t.kind {
            TrackType::Terminal | TrackType::Nonterminal | TrackType::Special => {
                let fill = match t.kind {
                    TrackType::Terminal => self.terminal,
                    TrackType::Nonterminal => self.other,
                    _ => self.theme.background,
                };
                let ink = ink_on(fill, self.theme.node_text);
                let text = t.text.as_deref().unwrap_or("");
                let text = self.text(
                    if text.is_empty() {
                        "\u{201c}\u{201d}"
                    } else {
                        text
                    },
                    1.0,
                    ink,
                );
                let h = text.height + 8.0;
                Part {
                    w: (text.width + 22.0).max(h),
                    up: h / 2.0,
                    down: h / 2.0,
                    what: What::Box(t.kind, text),
                }
            }
            TrackType::Sequence => self.row(&t.items)?,
            TrackType::Choice => {
                let mut list: Vec<(f64, Part)> = Vec::with_capacity(t.items.len());
                for item in &t.items {
                    let p = self.part(item)?;
                    let y = list
                        .last()
                        .map_or(0.0, |(y, above)| y + (above.down + AIR + p.up).max(R * 2.0));
                    list.push((y, p));
                }
                let wide = list.iter().map(|(_, p)| p.w).fold(0.0, f64::max);
                let (up, down) = (
                    list.first().map_or(0.0, |(_, p)| p.up),
                    list.iter().map(|(y, p)| y + p.down).fold(0.0, f64::max),
                );
                Part {
                    w: wide + R * 4.0,
                    up,
                    down,
                    what: What::Branches(list),
                }
            }
            TrackType::Optional => skip(self.row(&t.items)?),
            TrackType::Repeat => {
                let inner = self.row(&t.items)?;
                let min = t.min.unwrap_or(1);
                let part = if t.max == Some(1) {
                    inner
                } else {
                    let label = times(min, t.max).map(|s| self.text(&s, 0.8, self.theme.text));
                    let back = (inner.down + AIR).max(R * 2.0);
                    let extra = label.as_ref().map_or(0.0, |b| b.height + 2.0);
                    let w = inner.w.max(label.as_ref().map_or(0.0, |b| b.width));
                    Part {
                        w: w + R * 4.0,
                        up: inner.up,
                        down: back + extra.max(5.0),
                        what: What::Loop(back, label, Box::new(inner)),
                    }
                };
                if min == 0 { skip(part) } else { part }
            }
            TrackType::Group => {
                let inner = self.row(&t.items)?;
                let text = self.text(t.text.as_deref().unwrap_or(""), 0.8, self.theme.text);
                Part {
                    w: inner.w.max(text.width) + 24.0,
                    up: inner.up + text.height + 8.0,
                    down: inner.down + 8.0,
                    what: What::Frame(text, Box::new(inner)),
                }
            }
        })
    }

    fn line(&self, path: &mut PathBuilder, out: &mut Vec<Item>) {
        let track = Some(self.track.clone());
        out.push(Item::Shape(Shape::new(path.build(), None, track)));
    }

    /// Draws a part from the left end of its track.
    fn put(&self, p: &Part, at: Point, out: &mut Vec<Item>) -> Result<()> {
        self.deadline.check()?;
        let end = at.x + p.w;
        match &p.what {
            What::Box(kind, text) => {
                let r = Rect::new(at.x, at.y - p.up, p.w, p.up + p.down);
                let (round, fill) = match kind {
                    // The ends of one line are round; those of several lines are
                    // no rounder, or they would cut into the text.
                    TrackType::Terminal => (p.up.min(self.size), self.terminal),
                    TrackType::Nonterminal => (0.0, self.other),
                    _ => (3.0, self.theme.background),
                };
                let mut edge = Stroke::new(self.theme.node_border, 1.2);
                if *kind == TrackType::Special {
                    edge = edge.dashed(&[4.0, 3.0]);
                }
                let mut items = vec![Item::Shape(Shape::rect(
                    r,
                    round.min(p.w / 2.0),
                    Some(fill),
                    Some(edge),
                ))];
                text.draw_centered(&mut items, r.center());
                out.push(Item::Group(Group {
                    role: Role::Node,
                    items,
                    ..Group::default()
                }));
            }
            What::Row(list) => {
                let mut x = at.x;
                for (i, q) in list.iter().enumerate() {
                    if i > 0 {
                        self.straight(x, x + GAP, at.y, out);
                        x += GAP;
                    }
                    self.put(q, Point::new(x, at.y), out)?;
                    x += q.w;
                }
                self.straight(x, end, at.y, out);
            }
            What::Branches(list) => {
                let (a, b) = (at.x + R * 2.0, end - R * 2.0);
                for (i, (dy, q)) in list.iter().enumerate() {
                    let y = at.y + dy;
                    let x = a + (b - a - q.w) / 2.0;
                    if i == 0 {
                        self.straight(at.x, x, y, out);
                        self.straight(x + q.w, end, y, out);
                    } else {
                        // All branches run down the same way; each is drawn
                        // from where the one above it ends.
                        let from = at.y + if i == 1 { 0.0 } else { list[i - 1].0 - R };
                        let mut path = PathBuilder::new();
                        if i == 1 {
                            path.move_to(at.x, from);
                            path.quad_to(at.x + R, from, at.x + R, from + R);
                        } else {
                            path.move_to(at.x + R, from);
                        }
                        path.line_to(at.x + R, y - R);
                        path.quad_to(at.x + R, y, a, y);
                        path.line_to(x, y);
                        self.line(&mut path, out);
                        let mut path = PathBuilder::new();
                        path.move_to(x + q.w, y);
                        path.line_to(b, y);
                        path.quad_to(end - R, y, end - R, y - R);
                        if i == 1 {
                            path.line_to(end - R, from + R);
                            path.quad_to(end - R, from, end, from);
                        } else {
                            path.line_to(end - R, from);
                        }
                        self.line(&mut path, out);
                    }
                    self.put(q, Point::new(x, y), out)?;
                }
            }
            What::Skip(high, q) => {
                let x = at.x + R * 2.0;
                self.straight(at.x, x, at.y, out);
                self.straight(x + q.w, end, at.y, out);
                let y = at.y - high;
                let mut path = PathBuilder::new();
                path.move_to(at.x, at.y);
                path.quad_to(at.x + R, at.y, at.x + R, at.y - R);
                path.line_to(at.x + R, y + R);
                path.quad_to(at.x + R, y, x, y);
                path.line_to(end - R * 2.0, y);
                path.quad_to(end - R, y, end - R, y + R);
                path.line_to(end - R, at.y - R);
                path.quad_to(end - R, at.y, end, at.y);
                self.line(&mut path, out);
                self.put(q, Point::new(x, at.y), out)?;
            }
            What::Loop(deep, label, q) => {
                let x = at.x + (p.w - q.w) / 2.0;
                self.straight(at.x, x, at.y, out);
                self.straight(x + q.w, end, at.y, out);
                let y = at.y + deep;
                let mut path = PathBuilder::new();
                path.move_to(end - R * 2.0, at.y);
                path.quad_to(end - R, at.y, end - R, at.y + R);
                path.line_to(end - R, y - R);
                path.quad_to(end - R, y, end - R * 2.0, y);
                path.line_to(at.x + R * 2.0, y);
                path.quad_to(at.x + R, y, at.x + R, y - R);
                path.line_to(at.x + R, at.y + R);
                path.quad_to(at.x + R, at.y, at.x + R * 2.0, at.y);
                self.line(&mut path, out);
                let mid = at.x + p.w / 2.0;
                out.push(arrow_head(
                    Point::new(mid - 4.0, y),
                    Point::new(-1.0, 0.0),
                    8.0,
                    4.0,
                    self.theme.line,
                ));
                if let Some(b) = label {
                    b.draw(out, Point::new(mid, y + 3.0), Anchor::Middle);
                }
                self.put(q, Point::new(x, at.y), out)?;
            }
            What::Frame(text, q) => {
                let r = Rect::new(at.x + 4.0, at.y - p.up, p.w - 8.0, p.up + p.down);
                out.push(Item::Shape(Shape::rect(
                    r,
                    3.0,
                    Some(self.theme.cluster_bkg.with_alpha(0.4)),
                    Some(Stroke::new(self.theme.cluster_border, 1.0).dashed(&[4.0, 3.0])),
                )));
                text.draw(out, Point::new(r.center().x, r.y + 2.0), Anchor::Middle);
                let x = at.x + (p.w - q.w) / 2.0;
                self.straight(at.x, x, at.y, out);
                self.straight(x + q.w, end, at.y, out);
                self.put(q, Point::new(x, at.y), out)?;
            }
        }
        Ok(())
    }

    fn straight(&self, from: f64, to: f64, y: f64, out: &mut Vec<Item>) {
        if to - from > 0.01 {
            let (a, b) = (Point::new(from, y), Point::new(to, y));
            out.push(Item::Shape(Shape::line(a, b, self.track.clone())));
        }
    }
}

fn row_of(parts: Vec<Part>) -> Part {
    let gaps = parts.len().saturating_sub(1) as f64 * GAP;
    Part {
        w: (parts.iter().map(|p| p.w).sum::<f64>() + gaps).max(GAP),
        up: parts.iter().map(|p| p.up).fold(0.0, f64::max),
        down: parts.iter().map(|p| p.down).fold(0.0, f64::max),
        what: What::Row(parts),
    }
}

fn skip(inner: Part) -> Part {
    let high = (inner.up + AIR).max(R * 2.0);
    Part {
        w: inner.w + R * 4.0,
        up: high + 1.0,
        down: inner.down,
        what: What::Skip(high, Box::new(inner)),
    }
}

pub(super) fn draw(
    d: &Railroad,
    cfg: &Config,
    config: &Map<String, Value>,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let settings = config.get("railroad").and_then(Value::as_object);
    let size = num(settings, "fontSize", theme.font_size, 4.0, 100.0);
    let most = num(settings, "maxWidth", 900.0, 100.0, 30_000.0);
    let pen = Pen {
        theme,
        size,
        terminal: theme.main_bkg,
        other: theme.secondary,
        track: Stroke::new(theme.line, 1.5),
        deadline,
    };
    let mut out = Vec::new();
    let mut y = 0.0;
    for rule in &d.rules {
        let mut items = Vec::new();
        let name = TextBlock::layout(
            &RichText::plain(&rule.name),
            &TextStyle::new(size, theme.text).bold(),
            Some(most),
        );
        name.draw(&mut items, Point::new(0.0, y), Anchor::Start);
        y += name.height + 8.0;
        // A long rule goes on in the next row.
        let mut rows: Vec<Vec<Part>> = vec![Vec::new()];
        let mut wide = 0.0;
        for t in &rule.items {
            let p = pen.part(t)?;
            if wide > 0.0 && wide + GAP + p.w > most {
                rows.push(Vec::new());
                wide = 0.0;
            }
            wide += p.w + if wide > 0.0 { GAP } else { 0.0 };
            if let Some(row) = rows.last_mut() {
                row.push(p);
            }
        }
        let rows: Vec<Part> = rows.into_iter().map(row_of).collect();
        let left = R * 2.0 + 14.0;
        let dot = |x: f64, y: f64, fill: Color| {
            let geom = Geom::Ellipse {
                center: Point::new(x, y),
                rx: 5.0,
                ry: 5.0,
            };
            Item::Shape(Shape::new(geom, Some(fill), Some(pen.track.clone())))
        };
        let last = rows.len() - 1;
        // Where the row above ends, and how far down it reaches.
        let mut before: Option<(f64, f64, f64)> = None;
        for (i, row) in rows.iter().enumerate() {
            let at = y + row.up;
            if let Some((x, high, low)) = before {
                let mid = low + AIR;
                let mut path = PathBuilder::new();
                path.move_to(x, high);
                path.quad_to(x + R, high, x + R, high + R);
                path.line_to(x + R, mid - R);
                path.quad_to(x + R, mid, x, mid);
                path.line_to(left - R, mid);
                path.quad_to(left - R * 2.0, mid, left - R * 2.0, mid + R);
                path.line_to(left - R * 2.0, at - R);
                path.quad_to(left - R * 2.0, at, left - R, at);
                path.line_to(left, at);
                pen.line(&mut path, &mut items);
            } else {
                pen.straight(8.0, left, at, &mut items);
                items.push(dot(5.0, at, theme.background));
            }
            pen.put(row, Point::new(left, at), &mut items)?;
            let end = left + row.w;
            if i == last {
                pen.straight(end, end + 18.0, at, &mut items);
                items.push(dot(end + 21.0, at, theme.line));
                y = at + row.down + 28.0;
            } else {
                let low = at + row.down.max(R);
                before = Some((end, at, low));
                y = low + AIR * 2.0 + R;
            }
        }
        out.push(Item::Group(Group {
            role: Role::Cluster,
            id: Some(rule.name.clone()),
            items,
            ..Group::default()
        }));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_often_only_if_it_matters() {
        assert_eq!(times(0, None), None);
        assert_eq!(times(1, None), None);
        assert_eq!(times(0, Some(4)).as_deref(), Some("at most 4 times"));
        assert_eq!(times(2, Some(4)).as_deref(), Some("2 to 4 times"));
        assert_eq!(times(3, Some(3)).as_deref(), Some("3 times"));
        assert_eq!(times(3, None).as_deref(), Some("at least 3 times"));
    }
}
