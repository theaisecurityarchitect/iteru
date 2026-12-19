//! Draws a diagram as the content of a node of another.

use super::draw::Look;
use crate::error::Result;
use crate::geom::{Point, Rect};
use crate::limits::{Deadline, Limits};
use crate::model::Embedded;
use crate::scene::{Item, Shape, bounds_of};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::Config;

/// Room around the diagram in its frame.
const PAD: f64 = 12.0;
/// Room above and below the title.
const TITLE_PAD: f64 = 6.0;

/// A diagram that is drawn and waits for its place.
pub(super) struct Inset {
    items: Vec<Item>,
    bounds: Rect,
    title: TextBlock,
    /// The size of the node it stands in.
    pub w: f64,
    pub h: f64,
}

/// Gives the names in a diagram the name of the node in front, so that they
/// are not taken for those of the diagram around it.
fn rename(items: &mut [Item], node: &str) {
    for item in items {
        if let Item::Group(g) = item {
            for name in [&mut g.id, &mut g.from, &mut g.to].into_iter().flatten() {
                *name = format!("{node}/{name}");
            }
            rename(&mut g.items, node);
        }
    }
}

impl Inset {
    /// Draws the diagram in node `id`.
    pub fn new(
        inner: &Embedded,
        id: &str,
        title: Option<&str>,
        look: &Look,
        cfg: &Config,
        limits: &Limits,
        deadline: &Deadline,
    ) -> Result<Self> {
        deadline.check()?;
        let doc = &inner.0;
        // Theme, fonts and the like are those of the diagram around it. Its
        // own settings count for its own part only.
        let mut map = cfg.all.clone();
        map.remove("layout");
        map.remove("grid");
        for (key, value) in &doc.meta.config {
            if value.is_object() && key != "themeVariables" {
                map.insert(key.clone(), value.clone());
            }
        }
        let cfg = Config::from_map(&map);
        let mut items = super::items_of(doc, &cfg, limits, deadline)?;
        rename(&mut items, id);
        let bounds = bounds_of(&items).unwrap_or_default();
        let mut ts = TextStyle::new(look.size, look.text).bold();
        ts.italic = look.italic;
        let title = title.map_or_else(TextBlock::default, |t| {
            TextBlock::layout(&RichText::parse(t, false), &ts, Some(bounds.w.max(200.0)))
        });
        let strip = if title.is_empty() {
            0.0
        } else {
            title.height + 2.0 * TITLE_PAD
        };
        Ok(Self {
            w: bounds.w.max(title.width) + 2.0 * PAD,
            h: bounds.h + 2.0 * PAD + strip,
            items,
            bounds,
            title,
        })
    }

    /// Draws frame, title and diagram in `r`.
    pub fn draw(&mut self, r: &Rect, look: &Look, cfg: &Config, out: &mut Vec<Item>) {
        out.push(Item::Shape(Shape::rect(
            *r,
            4.0,
            Some(cfg.theme.background),
            look.stroke.clone(),
        )));
        let mut top = r.y;
        if !self.title.is_empty() {
            let strip = Rect::new(r.x, r.y, r.w, self.title.height + 2.0 * TITLE_PAD);
            out.push(Item::Shape(Shape::rect(
                strip,
                4.0,
                look.fill,
                look.stroke.clone(),
            )));
            self.title.draw_centered(out, strip.center());
            top = strip.bottom();
        }
        let c = Point::new(r.center().x, (top + r.bottom()) / 2.0);
        let from = self.bounds.center();
        for mut item in std::mem::take(&mut self.items) {
            item.shift(c.x - from.x, c.y - from.y);
            out.push(item);
        }
    }
}
