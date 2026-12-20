//! Draws tree views: one line of text for each entry, joined by lines at
//! the left.

use serde_json::{Map, Value};

use super::draw::{Look, ink_on, polygon};
use crate::error::Result;
use crate::geom::{Color, Point, Rect};
use crate::limits::Deadline;
use crate::model::{Style, TreeEntry, TreeView};
use crate::scene::{Anchor, Geom, Group, Item, Role, Shape, Stroke};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::{Config, flag, num};

/// A sheet with a folded corner, or a folder.
fn icon(folder: bool, at: Point, size: f64, ink: Color, out: &mut Vec<Item>) {
    let p = |x: f64, y: f64| Point::new(at.x + x * size, at.y + y * size);
    let pen = Stroke::new(ink, (size / 12.0).max(0.5));
    let mut push = |pts: Vec<Point>, fill: Option<Color>| {
        out.push(Item::Shape(Shape::new(
            polygon(pts),
            fill,
            Some(pen.clone()),
        )));
    };
    if folder {
        push(
            vec![
                p(0.05, 0.2),
                p(0.4, 0.2),
                p(0.5, 0.32),
                p(0.95, 0.32),
                p(0.95, 0.85),
                p(0.05, 0.85),
            ],
            Some(ink.with_alpha(0.25)),
        );
    } else {
        push(
            vec![
                p(0.18, 0.08),
                p(0.6, 0.08),
                p(0.82, 0.3),
                p(0.82, 0.92),
                p(0.18, 0.92),
            ],
            None,
        );
        push(vec![p(0.6, 0.08), p(0.6, 0.3), p(0.82, 0.3)], None);
    }
}

/// The icon the settings give an entry by its name or its ending.
fn icon_for(label: &str, folder: bool, settings: Option<&Map<String, Value>>) -> Option<String> {
    let settings = settings?;
    if folder {
        return None;
    }
    let by = |key: &str, name: &str| settings.get(key)?.get(name)?.as_str();
    let name = by("filenameIcons", label).or_else(|| {
        // The longest ending first: `.test.ts` before `.ts`.
        label
            .match_indices('.')
            .find_map(|(i, _)| by("extensionIcons", &label[i..]))
    })?;
    Some(match settings.get("defaultIconPack") {
        Some(Value::String(pack)) if name != "none" && !name.contains(':') => {
            format!("{pack}:{name}")
        }
        _ => name.to_string(),
    })
}

/// A text whose runs of spaces are all shown.
fn spaced(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut before = true;
    for ch in text.chars() {
        let space = ch == ' ';
        // The first of them is a space like any other.
        out.push(if space && before { '\u{a0}' } else { ch });
        before = space;
    }
    out
}

pub(super) fn draw(
    d: &TreeView,
    cfg: &Config,
    config: &Map<String, Value>,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let settings = config.get("treeView").and_then(Value::as_object);
    let vars = config
        .get("themeVariables")
        .and_then(|v| v.get("treeView"))
        .and_then(Value::as_object);
    let colour = |key: &str, own: Color| {
        vars.and_then(|v| v.get(key))
            .and_then(Value::as_str)
            .and_then(Color::parse)
            .unwrap_or(own)
    };
    let dark = theme.background.is_dark();
    let pick = |light: u32, night: u32| Color::hex(if dark { night } else { light });
    let size = vars
        .and_then(|v| v.get("labelFontSize"))
        .and_then(|v| v.as_f64().or_else(|| crate::theme::parse_px(v.as_str()?)))
        .unwrap_or(theme.font_size)
        .clamp(4.0, 100.0);
    let indent = num(settings, "rowIndent", 10.0, 0.0, 400.0);
    let pad_x = num(settings, "paddingX", 5.0, 0.0, 200.0);
    let pad_y = num(settings, "paddingY", 5.0, 0.0, 200.0);
    let thick = num(settings, "lineThickness", 1.0, 0.1, 20.0);
    let icons = flag(settings, "showIcons", false);
    let label_ink = colour("labelColor", theme.text);
    let folder_ink = colour("dirLabelColor", pick(0x2f3391, 0xb9bcff));
    let line_ink = colour("lineColor", theme.line);
    let icon_ink = colour("iconColor", pick(0x546e7a, 0x90a4ae));
    let note_ink = colour("descriptionColor", pick(0x4f7a42, 0x8fbf7f));
    let mark = colour("highlightBg", Color::hex(0xffc107).with_alpha(0.15));
    let mark_line = colour("highlightStroke", Color::hex(0xffc107));
    // One step to the right: the line at the left, its arm and the text.
    let step = indent + pad_x + size * 0.75;

    let mut lines = Vec::new();
    let mut out = Vec::new();
    let mut y = 0.0;
    // What is still to come, the next one last: the entry, how deep it is,
    // and where the arm to its parent starts.
    let mut todo: Vec<(&TreeEntry, usize, Option<f64>)> =
        d.nodes.iter().rev().map(|n| (n, 0, None)).collect();
    while let Some((n, depth, from)) = todo.pop() {
        deadline.check()?;
        let folder = n.label.ends_with('/') || !n.children.is_empty();
        let ink = if folder { folder_ink } else { label_ink };
        let mut own = Style::default();
        for class in n.classes.iter().filter_map(|c| d.classes.get(c)) {
            own.apply(class);
        }
        let look = Look::new(theme.background, line_ink, ink, size).with(&own);
        let mut ts = TextStyle::new(look.size, look.text);
        ts.bold = folder || look.bold;
        ts.italic = look.italic;
        if own.color.is_none()
            && let Some(fill) = own.fill
        {
            ts.color = ink_on(fill, ink);
        }
        let text = TextBlock::layout(&RichText::plain(&spaced(&n.label)), &ts, None);
        let line_h = look.size.max(size) * ts.line_height;
        let h = text.height.max(line_h) + 2.0 * pad_y;
        let mid = y + h / 2.0;
        let mut x = depth as f64 * step;
        let left = x;
        let mut items = Vec::new();
        let name = n.icon.clone().or_else(|| {
            let found = icons.then(|| icon_for(&n.label, folder, settings))?;
            found.filter(|name| name == "none" || crate::icons::find(name).is_some())
        });
        let drawing = name
            .as_deref()
            .filter(|name| !matches!(*name, "folder" | "file" | "none"))
            .and_then(crate::icons::find);
        let shown = match name.as_deref() {
            Some("folder") => Some(true),
            Some("file") => Some(false),
            None if icons => Some(folder),
            _ => None,
        };
        x += pad_x;
        if let Some(drawing) = drawing {
            let r = Rect::new(x, mid - size * 0.55, size * 1.1, size * 1.1);
            drawing.draw(r, icon_ink, &mut items);
            x += size * 1.1 + pad_x;
        } else if let Some(folder) = shown {
            icon(
                folder,
                Point::new(x, mid - size / 2.0),
                size,
                icon_ink,
                &mut items,
            );
            x += size + pad_x;
        }
        text.draw(
            &mut items,
            Point::new(x, mid - text.height / 2.0),
            Anchor::Start,
        );
        x += text.width;
        if let Some(t) = &n.description {
            let ts = TextStyle::new(size * 0.875, note_ink).italic();
            let note = TextBlock::layout(&RichText::plain(t), &ts, None);
            x += size;
            note.draw(
                &mut items,
                Point::new(x, mid - note.height / 2.0),
                Anchor::Start,
            );
            x += note.width;
        }
        let described = own.fill.is_some() || own.stroke.is_some();
        if described {
            items.insert(
                0,
                Item::Shape(Shape::rect(
                    Rect::new(left, y + 1.0, x + pad_x - left, h - 2.0),
                    3.0,
                    own.fill,
                    own.stroke.as_ref().and(look.stroke.clone()),
                )),
            );
        }
        if !described && n.classes.iter().any(|c| c == "highlight") {
            items.insert(
                0,
                Item::Shape(Shape::rect(
                    Rect::new(left, y + 1.0, x + pad_x - left, h - 2.0),
                    3.0,
                    Some(mark),
                    Some(Stroke::new(mark_line, 1.0)),
                )),
            );
        }
        out.push(Item::Group(Group {
            role: Role::Node,
            id: Some(n.label.clone()),
            items,
            ..Group::default()
        }));
        if let Some(from) = from {
            // Down from the parent and to the right.
            let at = left - step + pad_x + size * 0.4;
            lines.push(Item::Shape(Shape::new(
                Geom::Polyline {
                    points: vec![
                        Point::new(at, from),
                        Point::new(at, mid),
                        Point::new(left - 1.0, mid),
                    ],
                },
                None,
                Some(Stroke::new(line_ink, thick)),
            )));
        }
        y += h;
        for c in n.children.iter().rev() {
            todo.push((c, depth + 1, Some(y - pad_y * 0.6)));
        }
    }
    lines.extend(out);
    Ok(lines)
}
