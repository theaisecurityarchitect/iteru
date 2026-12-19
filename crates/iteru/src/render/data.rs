//! Draws data as cards: one for each list and object, linked to the line it
//! belongs to.

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value};

use super::draw::Look;
use crate::data::{Data, read_path, with_key};
use crate::error::Result;
use crate::geom::{Point, Rect};
use crate::limits::{Deadline, Limits};
use crate::model::{DataTree, DataView, Direction, Style};
use crate::scene::{Anchor, Geom, Group, Item, PathBuilder, Role, Shape, Stroke};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::{Config, num};

/// Room around the texts of a card.
const PAD: f64 = 10.0;
/// Room above and below a line.
const ROW: f64 = 3.0;
/// Room between a key and its value.
const BETWEEN: f64 = 14.0;
/// The widths at which keys and values break.
const KEY: f64 = 200.0;
const VALUE: f64 = 300.0;
/// Room between two cards side by side, and between two levels.
const GAP: f64 = 18.0;
const LEVEL: f64 = 60.0;

struct Row {
    key: TextBlock,
    value: TextBlock,
    look: Option<Look>,
    /// The card with what is in it.
    child: Option<usize>,
    y: f64,
    h: f64,
}

struct Card {
    path: String,
    level: usize,
    look: Look,
    title: Option<TextBlock>,
    head_h: f64,
    key_w: f64,
    rows: Vec<Row>,
    w: f64,
    h: f64,
    /// The room it takes with all that hangs on it, across the way.
    room: f64,
    /// Its upper left corner.
    at: Point,
}

struct Walk<'a> {
    cfg: &'a Config,
    d: &'a DataTree,
    deadline: &'a Deadline,
    entries: HashMap<Vec<usize>, (Option<DataView>, Style, bool)>,
    depth: usize,
    cards: Vec<Card>,
}

fn rounded(r: Rect, radius: f64) -> Geom {
    Geom::Rect {
        x: r.x,
        y: r.y,
        width: r.w,
        height: r.h,
        radius,
    }
}

impl Walk<'_> {
    fn look(&self, at: &[usize]) -> Look {
        let theme = &self.cfg.theme;
        let mut style = self.d.classes.get("default").cloned().unwrap_or_default();
        if let Some((_, own, _)) = self.entries.get(at) {
            style.apply(own);
        }
        Look::new(
            theme.main_bkg,
            theme.node_border,
            theme.node_text,
            theme.font_size * 0.85,
        )
        .with(&style)
    }

    /// Whether what is in a part is shown as a card.
    fn shown(&self, at: &[usize], v: &Data) -> bool {
        if v.parts().is_none_or(|n| n == 0) {
            return false;
        }
        match self.entries.get(at).and_then(|e| e.0) {
            Some(view) => view == DataView::Expanded,
            None => at.len() < self.depth,
        }
    }

    /// Makes the card of a list or an object and those of what is in it.
    fn card(&mut self, v: &Data, path: &str, name: &str, at: &mut Vec<usize>) -> Result<usize> {
        self.deadline.check()?;
        let look = self.look(at);
        let mut ts = TextStyle::new(look.size, look.text);
        ts.bold = look.bold;
        ts.italic = look.italic;
        let title = (!name.is_empty())
            .then(|| TextBlock::layout(&RichText::plain(name), &ts.bold(), Some(KEY + VALUE)));
        let list = matches!(v, Data::List(_));
        let parts: Vec<(String, String, &Data)> = match v {
            Data::List(a) => a
                .iter()
                .enumerate()
                .map(|(i, v)| (i.to_string(), format!("{path}[{i}]"), v))
                .collect(),
            Data::Object(o) => o
                .iter()
                .map(|(k, v)| (k.clone(), with_key(path, k), v))
                .collect(),
            // Data that is one value is one line without a key.
            one => vec![(String::new(), path.to_string(), one)],
        };
        let me = self.cards.len();
        self.cards.push(Card {
            path: if path.is_empty() { "$" } else { path }.to_string(),
            level: at.len(),
            head_h: title.as_ref().map_or(0.0, |t| t.height + 2.0 * ROW + 4.0),
            look,
            title,
            key_w: 0.0,
            rows: Vec::with_capacity(parts.len()),
            w: 0.0,
            h: 0.0,
            room: 0.0,
            at: Point::new(0.0, 0.0),
        });
        let mut rows = Vec::with_capacity(parts.len());
        for (i, (key, path, v)) in parts.into_iter().enumerate() {
            if i % 64 == 0 {
                self.deadline.check()?;
            }
            let single = key.is_empty() && v.parts().is_none_or(|n| n == 0) && at.is_empty();
            at.push(i);
            let child = self.shown(at, v);
            // What is drawn as a card of its own carries its style there.
            let own = (!child && !single)
                .then(|| self.entries.get(at.as_slice()))
                .flatten()
                .filter(|e| e.2)
                .map(|e| {
                    let mut l = self.cards[me].look.clone();
                    l.stroke = None;
                    l.fill = None;
                    l.with(&e.1)
                });
            let mut ks = ts;
            let mut vs = ts;
            if let Some(l) = &own {
                for s in [&mut ks, &mut vs] {
                    (s.color, s.size, s.bold, s.italic) = (l.text, l.size, l.bold, l.italic);
                }
            }
            ks.bold = true;
            let text = match v {
                Data::Text(t) if t.is_empty() => "\"\"".to_string(),
                v => v.plain().unwrap_or_else(|| {
                    let n = v.parts().unwrap_or(0);
                    if matches!(v, Data::List(_)) {
                        format!("[{n}]")
                    } else {
                        format!("{{{n}}}")
                    }
                }),
            };
            // Texts stand upright, what is not a text is set apart from them.
            vs.italic ^= !matches!(v, Data::Text(_));
            let key_b = TextBlock::layout(&RichText::plain(&key), &ks, Some(KEY));
            let value = TextBlock::layout(&RichText::plain(text.trim_end()), &vs, Some(VALUE));
            let child = if child {
                // A part of a list is called by its place.
                let title = if list {
                    format!("{name}[{i}]")
                } else {
                    key.clone()
                };
                Some(self.card(v, &path, &title, at)?)
            } else {
                None
            };
            at.pop();
            let h = key_b.height.max(value.height) + 2.0 * ROW;
            rows.push(Row {
                key: key_b,
                value,
                look: own,
                child,
                y: 0.0,
                h,
            });
        }
        let card = &mut self.cards[me];
        card.key_w = rows.iter().map(|r| r.key.width).fold(0.0, f64::max);
        let value_w = rows.iter().map(|r| r.value.width).fold(0.0, f64::max);
        let between = if card.key_w > 0.0 { BETWEEN } else { 0.0 };
        let title_w = card.title.as_ref().map_or(0.0, |t| t.width);
        card.w = (card.key_w + between + value_w).max(title_w) + 2.0 * PAD;
        let mut y = card.head_h + 4.0;
        for r in &mut rows {
            r.y = y;
            y += r.h;
        }
        card.h = y + 4.0;
        card.rows = rows;
        Ok(me)
    }
}

pub(super) fn draw(
    d: &DataTree,
    cfg: &Config,
    config: &Map<String, Value>,
    limits: &Limits,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let settings = config.get("json").and_then(Value::as_object);
    let depth = d.collapse_depth.unwrap_or_else(|| {
        num(
            settings,
            "collapseDepth",
            limits.max_depth as f64,
            0.0,
            1000.0,
        ) as usize
    });
    let mut entries: HashMap<Vec<usize>, (Option<DataView>, Style, bool)> = HashMap::new();
    for e in &d.entries {
        let Some(at) = read_path(&e.path).and_then(|(s, _)| d.data.find(&s)) else {
            continue;
        };
        let have = entries.entry(at).or_default();
        have.0 = e.view.or(have.0);
        for class in &e.classes {
            if let Some(s) = d.classes.get(class) {
                have.1.apply(s);
            }
        }
        have.1.apply(&e.style);
        have.2 = !have.1.is_empty();
    }
    let mut walk = Walk {
        cfg,
        d,
        deadline,
        entries,
        depth,
        cards: Vec::new(),
    };
    let holds = d.data.parts().is_some_and(|n| n > 0);
    if !holds || walk.shown(&[], &d.data) {
        walk.card(&d.data, "", "", &mut Vec::new())?;
    } else {
        // All is folded: only how much there is.
        let n = d.data.parts().unwrap_or(0);
        let short = if matches!(d.data, Data::List(_)) {
            format!("[{n}]")
        } else {
            format!("{{{n}}}")
        };
        walk.card(&Data::Text(short), "", "", &mut Vec::new())?;
    }
    let mut cards = walk.cards;

    // Places are found left to right and turned at the end: `along` is the
    // way from the outside in, `across` the other one.
    let dir = d.direction.unwrap_or(Direction::Lr);
    let flat = matches!(dir, Direction::Lr | Direction::Rl);
    let size = |c: &Card| if flat { (c.w, c.h) } else { (c.h, c.w) };
    let mut levels: Vec<f64> = Vec::new();
    for c in &cards {
        if levels.len() <= c.level {
            levels.resize(c.level + 1, 0.0);
        }
        levels[c.level] = levels[c.level].max(size(c).0);
    }
    let mut starts = Vec::with_capacity(levels.len());
    let mut x = 0.0;
    for w in &levels {
        starts.push(x);
        x += w + LEVEL;
    }
    let total = x - LEVEL;
    // A card stands after the one it hangs on, so backwards all that hangs
    // on a card is known before it.
    for i in (0..cards.len()).rev() {
        let below: Vec<usize> = cards[i].rows.iter().filter_map(|r| r.child).collect();
        let inner = below.iter().map(|&j| cards[j].room).sum::<f64>()
            + GAP * below.len().saturating_sub(1) as f64;
        cards[i].room = inner.max(size(&cards[i]).1);
    }
    let mut tops = vec![0.0; cards.len()];
    for i in 0..cards.len() {
        let c = &cards[i];
        let (along, across) = size(c);
        let below: Vec<usize> = c.rows.iter().filter_map(|r| r.child).collect();
        let inner = below.iter().map(|&j| cards[j].room).sum::<f64>()
            + GAP * below.len().saturating_sub(1) as f64;
        let mut y = tops[i] + (c.room - inner) / 2.0;
        for j in below {
            tops[j] = y;
            y += cards[j].room + GAP;
        }
        let a = starts[c.level];
        let b = tops[i] + (c.room - across) / 2.0;
        cards[i].at = match dir {
            Direction::Lr => Point::new(a, b),
            Direction::Rl => Point::new(total - a - along, b),
            Direction::Tb => Point::new(b, a),
            Direction::Bt => Point::new(b, total - a - along),
        };
    }

    let mut out = Vec::new();
    let line = Stroke::new(theme.line, 1.2);
    for (n, c) in cards.iter().enumerate() {
        if n % 64 == 0 {
            deadline.check()?;
        }
        // Where the level ends, on the side the links leave.
        let level_end = starts[c.level] + levels[c.level];
        let links = c.rows.iter().filter(|r| r.child.is_some()).count() as f64;
        let mut nth = 0.0;
        for r in &c.rows {
            let Some(to) = r.child.map(|j| &cards[j]) else {
                continue;
            };
            nth += 1.0;
            let title = to.head_h / 2.0;
            let mut b = PathBuilder::new();
            let (from, turn, tip, forth);
            if flat {
                let (side, end, s) = if dir == Direction::Lr {
                    (c.at.x + c.w, to.at.x, 1.0)
                } else {
                    (c.at.x, to.at.x + to.w, -1.0)
                };
                let edge = if dir == Direction::Lr {
                    level_end
                } else {
                    total - level_end
                };
                from = Point::new(side, c.at.y + r.y + r.h / 2.0);
                turn = Point::new(edge, from.y);
                tip = Point::new(end, to.at.y + title);
                forth = Point::new(s * LEVEL / 2.0, 0.0);
            } else {
                let (side, end, s) = if dir == Direction::Tb {
                    (c.at.y + c.h, to.at.y, 1.0)
                } else {
                    (c.at.y, to.at.y + to.h, -1.0)
                };
                let edge = if dir == Direction::Tb {
                    level_end
                } else {
                    total - level_end
                };
                from = Point::new(c.at.x + c.w * nth / (links + 1.0), side);
                turn = Point::new(from.x, edge);
                tip = Point::new(to.at.x + to.w / 2.0, end);
                forth = Point::new(0.0, s * LEVEL / 2.0);
            }
            b.move_to(from.x, from.y).line_to(turn.x, turn.y).cubic_to(
                turn.x + forth.x,
                turn.y + forth.y,
                tip.x - forth.x,
                tip.y - forth.y,
                tip.x,
                tip.y,
            );
            out.push(Item::Group(Group {
                role: Role::Edge,
                from: Some(c.path.clone()),
                to: Some(to.path.clone()),
                items: vec![
                    Item::Shape(Shape::new(b.build(), None, Some(line.clone()))),
                    Item::Shape(Shape::new(
                        Geom::Ellipse {
                            center: from,
                            rx: 3.0,
                            ry: 3.0,
                        },
                        Some(theme.line),
                        None,
                    )),
                ],
                ..Group::default()
            }));
        }
    }
    let mut seen: HashSet<&str> = HashSet::new();
    for (n, c) in cards.iter().enumerate() {
        if n % 64 == 0 {
            deadline.check()?;
        }
        let r = Rect::new(c.at.x, c.at.y, c.w, c.h);
        let mut items = vec![c.look.shape(rounded(r, 5.0))];
        for row in &c.rows {
            if let Some(look) = &row.look {
                let place = Rect::new(r.x + 3.0, r.y + row.y, r.w - 6.0, row.h);
                if look.fill.is_some() || look.stroke.is_some() {
                    items.push(look.shape(rounded(place, 3.0)));
                }
            }
        }
        if let Some(t) = &c.title {
            t.draw(
                &mut items,
                Point::new(r.x + PAD, r.y + ROW + 3.0),
                Anchor::Start,
            );
            if let Some(s) = &c.look.stroke {
                items.push(Item::Shape(Shape::line(
                    Point::new(r.x, r.y + c.head_h),
                    Point::new(r.right(), r.y + c.head_h),
                    s.clone(),
                )));
            }
        }
        let between = if c.key_w > 0.0 { BETWEEN } else { 0.0 };
        for row in &c.rows {
            let y = r.y + row.y + ROW;
            row.key
                .draw(&mut items, Point::new(r.x + PAD, y), Anchor::Start);
            row.value.draw(
                &mut items,
                Point::new(r.x + PAD + c.key_w + between, y),
                Anchor::Start,
            );
        }
        out.push(Item::Group(Group {
            role: Role::Node,
            id: seen.insert(&c.path).then(|| c.path.clone()),
            items,
            ..Group::default()
        }));
    }
    Ok(out)
}
