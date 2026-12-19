//! Draws treemaps.

use serde_json::{Map, Value};

use super::draw::{fill_for_text, fitted, ink_on, sum_of, tidy};
use crate::error::Result;
use crate::geom::{Color, Point, Rect};
use crate::limits::Deadline;
use crate::model::{Style, Treemap, TreemapNode};
use crate::scene::{Anchor, Group, Item, Role, Shape, Stroke};
use crate::text::{TextBlock, TextStyle};
use crate::theme::{Config, flag, num};

/// Divides `r` into one tile for each value, each as near to a square as
/// the others allow. The values come largest first; the tiles are returned
/// in the same order.
fn squarify(values: &[f64], r: Rect) -> Vec<Rect> {
    let n = values.len();
    let total: f64 = values.iter().sum();
    // Nothing to tell apart: all tiles are the same size.
    let even = 1.0 / n.max(1) as f64;
    let areas: Vec<f64> = values
        .iter()
        .map(|v| {
            let share = if total > 0.0 { v / total } else { even };
            share * r.w * r.h
        })
        .collect();
    let mut out = Vec::with_capacity(n);
    let mut rest = r;
    let mut i = 0;
    while i < n {
        let side = rest.w.min(rest.h).max(1e-9);
        // Take tiles into the row while that makes its worst tile squarer.
        let (mut j, mut sum, mut best) = (i, 0.0, f64::INFINITY);
        while j < n {
            let with = sum + areas[j];
            let (largest, smallest) = (areas[i], areas[j]);
            let worst = if smallest > 0.0 && with > 0.0 {
                (side * side * largest / (with * with)).max(with * with / (side * side * smallest))
            } else {
                f64::INFINITY
            };
            if j > i && worst > best {
                break;
            }
            best = worst;
            sum = with;
            j += 1;
        }
        let thick = sum / side;
        let wide = rest.w >= rest.h;
        let mut along = if wide { rest.y } else { rest.x };
        for &area in &areas[i..j] {
            let len = if thick > 0.0 { area / thick } else { 0.0 };
            out.push(if wide {
                Rect::new(rest.x, along, thick, len)
            } else {
                Rect::new(along, rest.y, len, thick)
            });
            along += len;
        }
        if wide {
            rest.x += thick;
            rest.w = (rest.w - thick).max(0.0);
        } else {
            rest.y += thick;
            rest.h = (rest.h - thick).max(0.0);
        }
        i = j;
    }
    out
}

/// A whole number with a comma after every three digits.
fn grouped(digits: &str) -> String {
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// A value written the way the format asks: `$` in front, `,` between
/// thousands, `.2f` for two decimals, `%` for a share of a hundred.
fn written(v: f64, format: &str) -> String {
    let percent = format.ends_with('%');
    let v = tidy(if percent { v * 100.0 } else { v });
    let decimals = format
        .split_once('.')
        .and_then(|(_, tail)| {
            let digits: String = tail.chars().take_while(char::is_ascii_digit).collect();
            digits.parse::<usize>().ok()
        })
        .map(|d| d.min(9));
    let text = match decimals {
        Some(d) => format!("{:.d$}", v.abs()),
        None => super::draw::plain_number(v.abs()),
    };
    let (whole, part) = match text.split_once('.') {
        Some((w, p)) => (w, Some(p)),
        None => (text.as_str(), None),
    };
    let mut out = String::new();
    if v < 0.0 {
        out.push('-');
    }
    if format.starts_with('$') {
        out.push('$');
    }
    if format.contains(',') && whole.chars().all(|c| c.is_ascii_digit()) {
        out.push_str(&grouped(whole));
    } else {
        out.push_str(whole);
    }
    if let Some(part) = part {
        out.push('.');
        out.push_str(part);
    }
    if percent {
        out.push('%');
    }
    out
}

/// The sum of the tiles in a part.
fn total(node: &TreemapNode) -> f64 {
    if node.children.is_empty() {
        node.value.filter(|v| v.is_finite()).unwrap_or(0.0).max(0.0)
    } else {
        sum_of(node.children.iter().map(total))
    }
}

/// How many groups lie in one another here, counting this one.
fn levels(node: &TreemapNode) -> usize {
    if node.children.is_empty() {
        0
    } else {
        1 + node.children.iter().map(levels).max().unwrap_or(0)
    }
}

struct Look<'a> {
    t: &'a Treemap,
    deadline: &'a Deadline,
    dark: bool,
    background: Color,
    text: Color,
    show_values: bool,
    format: &'a str,
    label_size: f64,
    value_size: f64,
    border: f64,
    padding: f64,
    drawn: usize,
    /// The colour of the part with a place at the top.
    series: &'a dyn Fn(usize) -> Color,
}

impl Look<'_> {
    fn style_of(&self, node: &TreemapNode) -> Style {
        let mut style = Style::default();
        for name in &node.classes {
            if let Some(class) = self.t.classes.get(name) {
                style.apply(class);
            }
        }
        style
    }

    /// Draws `node` into `r`, with the colour of the part at the top it
    /// belongs to.
    fn part(
        &mut self,
        node: &TreemapNode,
        r: Rect,
        colour: Color,
        out: &mut Vec<Item>,
    ) -> Result<()> {
        self.drawn += 1;
        if self.drawn.is_multiple_of(128) {
            self.deadline.check()?;
        }
        let style = self.style_of(node);
        let line = |default: Color| {
            let s = style.stroke.as_ref();
            let width = s
                .and_then(|s| s.thickness)
                .unwrap_or(self.border)
                .clamp(0.0, 100.0);
            (width > 0.0).then(|| Stroke::new(s.and_then(|s| s.paint).unwrap_or(default), width))
        };
        let mut items = Vec::new();
        if node.children.is_empty() {
            let fill = style
                .fill
                .unwrap_or_else(|| colour.mix(self.background, 0.35));
            let ink = style.color.unwrap_or_else(|| ink_on(fill, self.text));
            items.push(Item::Shape(Shape::rect(
                r,
                0.0,
                Some(fill),
                line(self.background),
            )));
            let value = self.show_values.then(|| written(total(node), self.format));
            let (w, h) = (r.w - 6.0, r.h - 4.0);
            if w > 6.0 && h > 6.0 {
                let label = fitted(&node.label, self.label_size, ink, w, h);
                let small = value
                    .as_deref()
                    .map(|v| TextBlock::simple(v, &TextStyle::new(self.value_size, ink)))
                    .filter(|v| v.width <= w && label.height + v.height + 2.0 <= h);
                let all = label.height + small.as_ref().map_or(0.0, |v| v.height + 2.0);
                let top = r.y + (r.h - all) / 2.0;
                let mid = r.x + r.w / 2.0;
                if label.width <= w + 0.5 && label.height <= h + 0.5 {
                    label.draw(&mut items, Point::new(mid, top), Anchor::Middle);
                    if let Some(v) = small {
                        v.draw(
                            &mut items,
                            Point::new(mid, top + label.height + 2.0),
                            Anchor::Middle,
                        );
                    }
                }
            }
        } else {
            // A group: a frame with its name and its sum on top, its parts
            // inside.
            let (head_fill, head_ink) = match style.fill {
                Some(fill) => (fill, style.color.unwrap_or_else(|| ink_on(fill, self.text))),
                None => fill_for_text(colour, self.dark),
            };
            let head_ink = style.color.unwrap_or(head_ink);
            items.push(Item::Shape(Shape::rect(
                r,
                0.0,
                Some(colour.mix(self.background, 0.75)),
                line(colour),
            )));
            // Headings and frames take at most this share of the room, so
            // that what lies deep inside keeps some: where many groups lie
            // in one another, they get smaller.
            const SHARE: f64 = 0.65;
            let deep = levels(node).max(1) as f64;
            let frames = self.padding * 2.5 * deep;
            let tall = self.label_size * 1.5 * deep + frames;
            let shrink = (r.h * SHARE / tall).min(1.0);
            let narrow = if frames > 0.0 {
                (r.w * SHARE / frames).min(1.0)
            } else {
                1.0
            };
            let label_size = self.label_size * shrink;
            let head_h = label_size * 1.5;
            let head = Rect::new(r.x, r.y, r.w, head_h);
            items.push(Item::Shape(Shape::rect(head, 0.0, Some(head_fill), None)));
            let room = r.w - 8.0;
            if room > 8.0 && label_size >= 6.0 {
                let style = TextStyle::new(label_size * 0.9, head_ink).bold();
                let sum = self
                    .show_values
                    .then(|| TextBlock::simple(&written(total(node), self.format), &style))
                    .filter(|s| s.width <= room / 2.0);
                let name_room = room - sum.as_ref().map_or(0.0, |s| s.width + 8.0);
                let name = fitted(&node.label, style.size, head_ink, name_room, head_h);
                let name = TextBlock::layout(
                    &crate::text::RichText::parse(&node.label, false),
                    &TextStyle::new(name.size, head_ink).bold(),
                    None,
                );
                if name.width <= name_room + 0.5 {
                    let y = head.y + (head_h - name.height) / 2.0;
                    name.draw(&mut items, Point::new(r.x + 4.0, y), Anchor::Start);
                    if let Some(sum) = sum {
                        sum.draw(&mut items, Point::new(r.x + r.w - 4.0, y), Anchor::End);
                    }
                }
            }
            let (pad_x, pad_y) = (self.padding * narrow, self.padding * shrink);
            let inner = Rect::new(
                r.x + pad_x,
                r.y + head_h + pad_y,
                (r.w - 2.0 * pad_x).max(0.0),
                (r.h - head_h - 2.0 * pad_y).max(0.0),
            );
            self.parts(&node.children, inner, Some(colour), &mut items)?;
        }
        out.push(Item::Group(Group {
            role: if node.children.is_empty() {
                Role::Node
            } else {
                Role::Cluster
            },
            id: Some(node.label.clone()),
            items,
            ..Group::default()
        }));
        Ok(())
    }

    /// Lays `nodes` out in `r`, the largest first. Without a colour each
    /// gets its own.
    fn parts(
        &mut self,
        nodes: &[TreemapNode],
        r: Rect,
        colour: Option<Color>,
        out: &mut Vec<Item>,
    ) -> Result<()> {
        // What has no size is not drawn.
        let mut order: Vec<(usize, f64)> = nodes
            .iter()
            .map(total)
            .enumerate()
            .filter(|(_, v)| *v > 0.0)
            .collect();
        order.sort_by(|a, b| b.1.total_cmp(&a.1));
        let values: Vec<f64> = order.iter().map(|(_, v)| *v).collect();
        let tiles = squarify(&values, r);
        for ((i, _), tile) in order.into_iter().zip(tiles) {
            // A gap between neighbours, as long as there is room for one.
            let gap = (self.padding / 2.0).min(tile.w / 4.0).min(tile.h / 4.0);
            let tile = if colour.is_some() {
                Rect::new(
                    tile.x + gap / 2.0,
                    tile.y + gap / 2.0,
                    tile.w - gap,
                    tile.h - gap,
                )
            } else {
                tile
            };
            // Nor is what would be too small to see at any size.
            if tile.w < 0.01 || tile.h < 0.01 {
                continue;
            }
            let own = colour.unwrap_or_else(|| (self.series)(i));
            self.part(&nodes[i], tile, own, out)?;
        }
        Ok(())
    }
}

pub(super) fn draw(
    t: &Treemap,
    cfg: &Config,
    config: &Map<String, Value>,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let settings = config.get("treemap").and_then(Value::as_object);
    let width = num(settings, "width", 960.0, 100.0, 4000.0);
    let height = num(settings, "height", 500.0, 100.0, 4000.0);
    let most = (width.min(height) / 8.0).max(4.0);
    let format = settings
        .and_then(|m| m.get("valueFormat"))
        .and_then(Value::as_str)
        .filter(|f| f.len() <= 16)
        .unwrap_or(",");
    let mut look = Look {
        t,
        deadline,
        dark: theme.dark,
        background: theme.background,
        text: theme.text,
        show_values: flag(settings, "showValues", true),
        format,
        label_size: num(settings, "labelFontSize", 14.0, 4.0, 96.0).min(most),
        value_size: num(settings, "valueFontSize", 12.0, 4.0, 96.0).min(most),
        border: num(settings, "borderWidth", 1.0, 0.0, 20.0),
        padding: num(settings, "padding", 6.0, 0.0, 100.0),
        drawn: 0,
        series: &|i| theme.series_colour(i),
    };
    let mut out = Vec::new();
    look.parts(&t.nodes, Rect::new(0.0, 0.0, width, height), None, &mut out)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_fill_the_room_in_shares_of_their_values() {
        let r = Rect::new(0.0, 0.0, 600.0, 400.0);
        let values = [6.0, 6.0, 4.0, 3.0, 2.0, 2.0, 1.0];
        let tiles = squarify(&values, r);
        assert_eq!(tiles.len(), values.len());
        let area: f64 = tiles.iter().map(|t| t.w * t.h).sum();
        assert!((area - 240_000.0).abs() < 1e-6);
        for (t, v) in tiles.iter().zip(values) {
            assert!((t.w * t.h - v / 24.0 * 240_000.0).abs() < 1e-6, "{t:?}");
            assert!(
                t.x >= -1e-9
                    && t.y >= -1e-9
                    && t.x + t.w <= 600.0 + 1e-6
                    && t.y + t.h <= 400.0 + 1e-6
            );
            // Near enough to squares.
            assert!(t.w / t.h < 3.0 && t.h / t.w < 3.0, "{t:?}");
        }
        // Nothing, all nothing, and one that is nothing.
        assert!(squarify(&[], r).is_empty());
        let even = squarify(&[0.0, 0.0], r);
        assert!((even[0].w * even[0].h - 120_000.0).abs() < 1e-6);
        let some = squarify(&[5.0, 0.0], r);
        assert!((some[0].w * some[0].h - 240_000.0).abs() < 1e-6);
        assert!(some[1].w * some[1].h < 1e-6 && some[1].w.is_finite() && some[1].h.is_finite());
    }

    #[test]
    fn values_are_written_as_asked() {
        assert_eq!(written(1234567.0, ","), "1,234,567");
        assert_eq!(written(1234.5, ","), "1,234.5");
        assert_eq!(written(999.0, ","), "999");
        assert_eq!(written(1234.5, "$,.2f"), "$1,234.50");
        assert_eq!(written(0.256, ".1%"), "25.6%");
        assert_eq!(written(-1500.0, "$0,0"), "-$1,500");
        assert_eq!(written(12.0, ""), "12");
    }
}
