//! Draws use case diagrams.

use std::collections::HashMap;

use serde_json::{Map, Value};

use super::architecture::picture;
use super::draw::{
    Look, arrow_head, clip_end, clip_start, cross_head, ellipse_points, frame_title, line_path,
    open_head, polygon, rect_points, shorten_end, steps, still_on,
};
use super::flowchart::{dashes_for, dir_of};
use crate::data::{Data, with_key};
use crate::error::Result;
use crate::geom::{Color, Point, Rect};
use crate::layout::layered::{self, Graph};
use crate::limits::{Deadline, Limits};
use crate::model::{
    ActorType, ArrowHead, BoundaryType, Direction, Style, UseActor, UseCaseShape, UseCases,
    UseRelationType,
};
use crate::scene::{Anchor, Geom, Group, Item, PathBuilder, Role, Shape, Stroke};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::{Config, num};

/// The size of the figure of an actor.
const FIGURE: (f64, f64) = (44.0, 64.0);
/// Room around the texts of notes and tables.
const PAD: f64 = 10.0;
/// The width at which a text breaks.
const WIDEST: f64 = 180.0;

/// What one node of the graph shows.
enum Thing {
    Actor(usize),
    UseCase(usize),
    Table(Vec<(TextBlock, TextBlock)>, f64),
    Note,
}

struct Part {
    id: Option<String>,
    thing: Thing,
    look: Look,
    /// The word between « and », and the label.
    word: TextBlock,
    text: TextBlock,
}

/// The paths of all values in an object that hold no others, with the values.
fn leaves(path: &str, v: &Data, out: &mut Vec<(String, String, bool)>) {
    if let Some(text) = v.plain() {
        out.push((path.to_string(), text, matches!(v, Data::Text(_))));
        return;
    }
    match v {
        Data::List(a) => {
            for (i, v) in a.iter().enumerate() {
                leaves(&format!("{path}[{i}]"), v, out);
            }
        }
        Data::Object(o) => {
            for (k, v) in o {
                leaves(&with_key(path, k), v, out);
            }
        }
        _ => {}
    }
}

fn ellipse(c: Point, rx: f64, ry: f64) -> Geom {
    Geom::Ellipse { center: c, rx, ry }
}

/// Whether a line through points runs through a box.
fn crosses(points: &[Point], r: &Rect) -> bool {
    points.windows(2).any(|w| {
        let (a, b) = (w[0], w[1]);
        // The share of the way that lies between the sides, then between the
        // top and the bottom as well.
        let (mut from, mut to) = (0.0_f64, 1.0_f64);
        for (p, d, low, high) in [
            (a.x, b.x - a.x, r.x, r.right()),
            (a.y, b.y - a.y, r.y, r.bottom()),
        ] {
            if d.abs() < 1e-9 {
                if p < low || p > high {
                    return false;
                }
                continue;
            }
            let (s, t) = ((low - p) / d, (high - p) / d);
            from = from.max(s.min(t));
            to = to.min(s.max(t));
        }
        from <= to
    })
}

/// The figure of an actor in a box of the size of `FIGURE`.
fn figure(a: &UseActor, r: Rect, look: &Look, ground: Color, out: &mut Vec<Item>) {
    if let Some(name) = &a.icon {
        let side = r.w.min(r.h);
        let c = r.center();
        picture(
            Some(name),
            &Rect::new(c.x - side / 2.0, r.bottom() - side - 4.0, side, side),
            out,
        );
        return;
    }
    let stroke = look.stroke.clone().map(|s| Stroke {
        thickness: s.thickness.max(1.5),
        ..s
    });
    let x = r.center().x;
    let at = |dx: f64, dy: f64| Point::new(x + dx, r.y + dy);
    let head = at(0.0, 11.0);
    match a.kind {
        ActorType::Normal => {
            let mut pb = PathBuilder::new();
            pb.move_to(x, r.y + 20.0)
                .line_to(x, r.y + 42.0)
                .move_to(x - 18.0, r.y + 28.0)
                .line_to(x + 18.0, r.y + 28.0)
                .move_to(x - 15.0, r.y + 61.0)
                .line_to(x, r.y + 42.0)
                .line_to(x + 15.0, r.y + 61.0);
            out.push(Item::Shape(Shape::new(pb.build(), None, stroke.clone())));
        }
        ActorType::Hollow => {
            let body = [
                (5.0, 20.0),
                (5.0, 24.0),
                (19.0, 24.0),
                (19.0, 32.0),
                (6.0, 32.0),
                (6.0, 40.0),
                (16.0, 57.0),
                (9.0, 61.0),
                (0.0, 46.0),
            ];
            let points = body
                .iter()
                .map(|(dx, dy)| at(*dx, *dy))
                .chain(body[..8].iter().rev().map(|(dx, dy)| at(-dx, *dy)))
                .collect();
            out.push(Item::Shape(Shape::new(
                polygon(points),
                Some(look.fill.unwrap_or(ground)),
                stroke.clone(),
            )));
        }
        ActorType::Awesome => {
            let mut pb = PathBuilder::new();
            pb.move_to(x - 20.0, r.y + 60.0)
                .line_to(x - 20.0, r.y + 44.0)
                .arc_to(20.0, 18.0, false, true, x + 20.0, r.y + 44.0)
                .line_to(x + 20.0, r.y + 60.0)
                .close();
            out.push(Item::Shape(Shape::new(
                pb.build(),
                look.fill,
                stroke.clone(),
            )));
        }
    }
    let rad = if a.kind == ActorType::Awesome {
        11.0
    } else {
        9.0
    };
    let head = if a.kind == ActorType::Awesome {
        at(0.0, 13.0)
    } else {
        head
    };
    out.push(Item::Shape(Shape::new(
        ellipse(head, rad, rad),
        Some(look.fill.unwrap_or(ground)),
        stroke.clone(),
    )));
    if a.business
        && let Some(s) = stroke
    {
        let d = rad * std::f64::consts::FRAC_1_SQRT_2;
        out.push(Item::Shape(Shape::line(
            Point::new(head.x - d * 0.35, head.y + d * 1.32),
            Point::new(head.x + d * 1.32, head.y - d * 0.35),
            s,
        )));
    }
}

pub(super) fn draw(
    d: &UseCases,
    cfg: &Config,
    config: &Map<String, Value>,
    limits: &Limits,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let settings = config.get("usecase").and_then(Value::as_object);
    let vars = config.get("themeVariables").and_then(Value::as_object);
    let colour = |name: &str, own: Color| {
        vars.and_then(|m| m.get(name))
            .and_then(Value::as_str)
            .and_then(Color::parse)
            .unwrap_or(own)
    };
    let rotate = settings
        .and_then(|m| m.get("colorScheme"))
        .and_then(Value::as_str)
        == Some("rotate");
    let actor_size = num(settings, "actorFontSize", theme.font_size * 0.9, 6.0, 48.0);
    let case_size = num(
        settings,
        "usecaseFontSize",
        theme.font_size * 0.9,
        6.0,
        48.0,
    );
    let styled = |classes: &[String], own: &Style, with_default: bool| {
        let mut st = Style::default();
        let first = with_default.then_some("default");
        for name in first.into_iter().chain(classes.iter().map(String::as_str)) {
            if let Some(s) = d.classes.get(name) {
                st.apply(s);
            }
        }
        st.apply(own);
        st
    };
    let mut slot = 0;
    let mut base = |fill: Color, border: Color, size: f64| {
        if rotate && !theme.palette.is_empty() {
            let c = theme.palette[slot % theme.palette.len()];
            slot += 1;
            return Look::new(c, border, super::draw::ink_on(c, theme.node_text), size);
        }
        Look::new(fill, border, theme.node_text, size)
    };
    let text_style = |look: &Look| {
        let mut ts = TextStyle::new(look.size, look.text).growing();
        ts.bold = look.bold;
        ts.italic = look.italic;
        ts
    };
    let stereotype = |s: Option<&String>, look: &Look| match s {
        Some(s) => {
            let mut ts = text_style(look);
            ts.size *= 0.9;
            TextBlock::layout(&RichText::plain(&format!("«{s}»")), &ts, Some(WIDEST))
        }
        None => TextBlock::default(),
    };

    let mut g = Graph {
        dir: dir_of(d.direction.unwrap_or(Direction::Tb)),
        node_sep: num(settings, "nodeSpacing", cfg.node_spacing, 0.0, 1000.0),
        rank_sep: num(settings, "rankSpacing", cfg.rank_spacing, 10.0, 1000.0),
        edge_sep: 20.0,
        cluster_pad: 20.0,
        max_points: limits.max_layout_points,
        ..Graph::default()
    };
    let mut parts: Vec<Part> = Vec::new();
    let mut index: HashMap<&str, usize> = HashMap::new();
    let mut add = |g: &mut Graph, part: Part, w: f64, h: f64| {
        g.nodes.push(layered::Node {
            w,
            h,
            ..layered::Node::default()
        });
        parts.push(part);
    };
    for (i, a) in d.actors.iter().enumerate() {
        deadline.check()?;
        index.insert(&a.id, g.nodes.len());
        let look = base(
            colour("usecaseActorBkg", theme.main_bkg),
            colour("usecaseActorBorder", theme.node_border),
            actor_size,
        )
        .with(&styled(&a.classes, &a.style, true));
        // The text stands below the figure, not on it.
        let mut below = look.clone();
        if rotate && a.style.color.is_none() {
            below.text = theme.text;
        }
        let word = stereotype(a.stereotype.as_ref(), &below);
        let text = TextBlock::layout(
            &RichText::parse(a.label.as_deref().unwrap_or(&a.id), a.markdown),
            &text_style(&below),
            Some(WIDEST),
        );
        let w = FIGURE.0.max(word.width).max(text.width) + 8.0;
        let h = FIGURE.1 + 4.0 + word.height + text.height;
        add(
            &mut g,
            Part {
                id: Some(a.id.clone()),
                thing: Thing::Actor(i),
                look,
                word,
                text,
            },
            w,
            h,
        );
    }
    for (i, u) in d.usecases.iter().enumerate() {
        deadline.check()?;
        index.insert(&u.id, g.nodes.len());
        let look = base(
            colour("usecaseBkg", theme.main_bkg),
            colour("usecaseBorder", theme.node_border),
            case_size,
        )
        .with(&styled(&u.classes, &u.style, true));
        let word = stereotype(u.stereotype.as_ref(), &look);
        let text = TextBlock::layout(
            &RichText::parse(u.label.as_deref().unwrap_or(&u.id), u.markdown),
            &text_style(&look),
            Some(WIDEST),
        );
        let (tw, th) = (word.width.max(text.width), word.height + text.height);
        let (w, h) = match u.shape {
            UseCaseShape::Rect => (tw + 30.0, th + 24.0),
            // An ellipse around a box is wider and higher by the root of 2.
            UseCaseShape::Ellipse => {
                let slash = if u.business { 24.0 } else { 0.0 };
                (
                    ((tw + 14.0) * std::f64::consts::SQRT_2 + slash).max(90.0),
                    ((th + 8.0) * std::f64::consts::SQRT_2).max(44.0),
                )
            }
        };
        add(
            &mut g,
            Part {
                id: Some(u.id.clone()),
                thing: Thing::UseCase(i),
                look,
                word,
                text,
            },
            w,
            h,
        );
    }
    for t in &d.tables {
        deadline.check()?;
        index.insert(&t.id, g.nodes.len());
        let look = Look::new(
            theme.main_bkg,
            theme.node_border,
            theme.node_text,
            theme.font_size * 0.8,
        )
        .with(&styled(&t.classes, &t.style, true));
        let ts = text_style(&look);
        let mut found = Vec::new();
        match &t.data {
            Data::Object(o) if !o.is_empty() => {
                for (k, v) in o {
                    leaves(&with_key("", k), v, &mut found);
                }
            }
            _ => {}
        }
        let mut rows = Vec::with_capacity(found.len());
        for (key, value, is_text) in found {
            let mut vs = ts;
            vs.italic ^= !is_text;
            let value = if value.is_empty() {
                "\"\"".to_string()
            } else {
                value
            };
            rows.push((
                TextBlock::layout(&RichText::plain(&key), &ts.bold(), Some(WIDEST)),
                TextBlock::layout(&RichText::plain(&value), &vs, Some(WIDEST)),
            ));
        }
        let text = TextBlock::layout(&RichText::plain(&t.id), &ts.bold(), Some(2.0 * WIDEST));
        let key_w = rows.iter().map(|r| r.0.width).fold(0.0, f64::max);
        let value_w = rows.iter().map(|r| r.1.width).fold(0.0, f64::max);
        let w = (key_w + value_w + 2.0 * PAD).max(text.width) + 2.0 * PAD;
        let h = text.height
            + 12.0
            + rows
                .iter()
                .map(|r| r.0.height.max(r.1.height) + 6.0)
                .sum::<f64>();
        add(
            &mut g,
            Part {
                id: Some(t.id.clone()),
                thing: Thing::Table(rows, key_w),
                look,
                word: TextBlock::default(),
                text,
            },
            w,
            h,
        );
    }
    let first_note = g.nodes.len();
    for n in &d.notes {
        deadline.check()?;
        let look = Look::new(
            theme.note_bkg,
            theme.note_border,
            theme.note_text,
            theme.font_size * 0.85,
        );
        let text = TextBlock::layout(
            &RichText::parse(&n.text, n.markdown),
            &text_style(&look),
            Some(WIDEST),
        );
        let (w, h) = (text.width + 2.0 * PAD + 6.0, text.height + 2.0 * PAD);
        add(
            &mut g,
            Part {
                id: None,
                thing: Thing::Note,
                look,
                word: TextBlock::default(),
                text,
            },
            w,
            h,
        );
    }
    let first_frame = g.nodes.len();
    let mut frames = Vec::with_capacity(d.boundaries.len());
    for b in &d.boundaries {
        let look = Look::new(
            colour("usecaseBoundaryBkg", theme.cluster_bkg),
            colour("usecaseBoundaryBorder", theme.cluster_border),
            theme.title,
            theme.font_size * 0.95,
        )
        .with(&styled(&b.classes, &b.style, false));
        let title = TextBlock::layout(
            &RichText::parse(b.label.as_deref().unwrap_or(&b.id), b.markdown),
            &text_style(&look).bold(),
            Some(2.0 * WIDEST),
        );
        let i = g.nodes.len();
        g.nodes.push(layered::Node {
            cluster: true,
            title_w: title.width + 24.0,
            title_h: title.height,
            ..layered::Node::default()
        });
        for m in &b.members {
            if let Some(&m) = index.get(m.as_str()) {
                g.nodes[m].parent = Some(i);
            }
        }
        frames.push((look, title));
    }
    let label_style = TextStyle::new(theme.font_size * 0.85, theme.text).growing();
    let mut labels = Vec::with_capacity(d.relations.len());
    for r in &d.relations {
        let style = styled(&r.classes, &r.style, false);
        let mut ts = label_style;
        if let Some(c) = style.color {
            ts.color = c;
        }
        let block = match (r.kind, &r.label) {
            (UseRelationType::Include | UseRelationType::Extend, _) => {
                TextBlock::simple(&format!("«{}»", r.kind.as_str()), &ts)
            }
            (_, Some(l)) => TextBlock::layout(&RichText::parse(l, r.markdown), &ts, Some(WIDEST)),
            _ => TextBlock::default(),
        };
        let has = !block.is_empty();
        g.edges.push(layered::Edge {
            from: index.get(r.from.as_str()).copied().unwrap_or(usize::MAX),
            to: index.get(r.to.as_str()).copied().unwrap_or(usize::MAX),
            minlen: r.length,
            weight: 1,
            label_w: if has { block.width + 8.0 } else { 0.0 },
            label_h: if has { block.height + 4.0 } else { 0.0 },
            clear: 0.0,
        });
        labels.push(block);
    }
    for (i, n) in d.notes.iter().enumerate() {
        g.edges.push(layered::Edge {
            from: first_note + i,
            to: index.get(n.target.as_str()).copied().unwrap_or(usize::MAX),
            minlen: 1,
            weight: 1,
            label_w: 0.0,
            label_h: 0.0,
            clear: 0.0,
        });
    }
    let placed = cfg.place(&g, &[&index], deadline)?;

    // --- Frames ------------------------------------------------------------
    let mut out = Vec::new();
    let mut over = Vec::new();
    for (i, b) in d.boundaries.iter().enumerate() {
        let r = placed.nodes[first_frame + i];
        let (look, title) = &frames[i];
        let ground = look.fill.unwrap_or(theme.background);
        let mut items = Vec::new();
        if b.kind == BoundaryType::Package {
            let tab = title.height + 8.0;
            let tab_w = (title.width + 2.0 * PAD).min(r.w);
            items.push(look.shape(polygon(vec![
                Point::new(r.x, r.y),
                Point::new(r.x + tab_w, r.y),
                Point::new(r.x + tab_w, r.y + tab),
                Point::new(r.right(), r.y + tab),
                Point::new(r.right(), r.bottom()),
                Point::new(r.x, r.bottom()),
            ])));
            if let Some(s) = &look.stroke {
                items.push(Item::Shape(Shape::line(
                    Point::new(r.x, r.y + tab),
                    Point::new(r.x + tab_w, r.y + tab),
                    s.clone(),
                )));
            }
            let place = Rect::new(r.x + PAD, r.y + 4.0, title.width, title.height);
            if placed.edges.iter().any(|e| crosses(&e.points, &place)) {
                // Above the line, on a ground of its own.
                let mut own = vec![Item::Shape(Shape::rect(
                    place,
                    0.0,
                    Some(ground.with_alpha(0.85)),
                    None,
                ))];
                title.draw(&mut own, Point::new(place.x, place.y), Anchor::Start);
                over.push(Item::Group(Group {
                    items: own,
                    ..Group::default()
                }));
            } else {
                title.draw(&mut items, Point::new(place.x, place.y), Anchor::Start);
            }
        } else {
            items.push(look.shape(Geom::Rect {
                x: r.x,
                y: r.y,
                width: r.w,
                height: r.h,
                radius: 0.0,
            }));
            frame_title(
                &placed,
                &g,
                first_frame + i,
                (title.width, title.height),
                r.y + 6.0,
                ground,
                &mut items,
                &mut over,
                |x, out| title.draw(out, Point::new(x, r.y + 6.0), Anchor::Middle),
            );
        }
        out.push(Item::Group(Group {
            role: Role::Cluster,
            id: Some(b.id.clone()),
            items,
            ..Group::default()
        }));
    }

    // --- Nodes, kept back: their outlines cut the lines ----------------------
    let mut nodes = Vec::with_capacity(parts.len());
    let mut hulls = Vec::with_capacity(parts.len());
    for (i, p) in parts.iter().enumerate() {
        if i % 64 == 0 {
            deadline.check()?;
        }
        let r = placed.nodes[i];
        let c = r.center();
        let mut items = Vec::new();
        let mut hull = rect_points(&r);
        match &p.thing {
            Thing::Actor(a) => {
                let h = FIGURE.1 + 4.0 + p.word.height + p.text.height;
                let top = c.y - h / 2.0;
                figure(
                    &d.actors[*a],
                    Rect::new(c.x - FIGURE.0 / 2.0, top, FIGURE.0, FIGURE.1),
                    &p.look,
                    theme.background,
                    &mut items,
                );
                let y = top + FIGURE.1 + 4.0;
                p.word.draw(&mut items, Point::new(c.x, y), Anchor::Middle);
                p.text.draw(
                    &mut items,
                    Point::new(c.x, y + p.word.height),
                    Anchor::Middle,
                );
                // Lines from the side go up to the figure, not to the width
                // of the name below it.
                let (f, w) = (FIGURE.0 / 2.0 + 4.0, r.w / 2.0);
                hull = [
                    (-f, r.y),
                    (f, r.y),
                    (f, y - 2.0),
                    (w, y - 2.0),
                    (w, r.bottom()),
                    (-w, r.bottom()),
                    (-w, y - 2.0),
                    (-f, y - 2.0),
                ]
                .iter()
                .map(|(dx, y)| Point::new(c.x + dx, *y))
                .collect();
            }
            Thing::UseCase(u) => {
                let u = &d.usecases[*u];
                if u.shape == UseCaseShape::Rect {
                    items.push(p.look.shape(Geom::Rect {
                        x: r.x,
                        y: r.y,
                        width: r.w,
                        height: r.h,
                        radius: 0.0,
                    }));
                } else {
                    let (rx, ry) = (r.w / 2.0, r.h / 2.0);
                    items.push(p.look.shape(ellipse(c, rx, ry)));
                    hull = ellipse_points(c, rx, ry);
                    if u.business
                        && let Some(s) = &p.look.stroke
                    {
                        // From the lower edge to the right one.
                        let on = |a: f64| Point::new(c.x + rx * a.cos(), c.y + ry * a.sin());
                        items.push(Item::Shape(Shape::line(on(1.05), on(-0.35), s.clone())));
                    }
                }
                let y = c.y - (p.word.height + p.text.height) / 2.0;
                let x = if u.business { c.x - 6.0 } else { c.x };
                p.word.draw(&mut items, Point::new(x, y), Anchor::Middle);
                p.text
                    .draw(&mut items, Point::new(x, y + p.word.height), Anchor::Middle);
            }
            Thing::Table(rows, key_w) => {
                items.push(p.look.shape(Geom::Rect {
                    x: r.x,
                    y: r.y,
                    width: r.w,
                    height: r.h,
                    radius: 0.0,
                }));
                p.text
                    .draw(&mut items, Point::new(c.x, r.y + 6.0), Anchor::Middle);
                let mut y = r.y + p.text.height + 12.0;
                let top = y;
                for (key, value) in rows {
                    if let Some(s) = &p.look.stroke {
                        items.push(Item::Shape(Shape::line(
                            Point::new(r.x, y),
                            Point::new(r.right(), y),
                            s.clone(),
                        )));
                    }
                    key.draw(&mut items, Point::new(r.x + PAD, y + 3.0), Anchor::Start);
                    value.draw(
                        &mut items,
                        Point::new(r.x + 3.0 * PAD + key_w, y + 3.0),
                        Anchor::Start,
                    );
                    y += key.height.max(value.height) + 6.0;
                }
                if let Some(s) = p.look.stroke.as_ref().filter(|_| !rows.is_empty()) {
                    let x = r.x + 2.0 * PAD + key_w;
                    items.push(Item::Shape(Shape::line(
                        Point::new(x, top),
                        Point::new(x, r.bottom()),
                        s.clone(),
                    )));
                }
            }
            Thing::Note => {
                let fold = 8.0;
                items.push(p.look.shape(polygon(vec![
                    Point::new(r.x, r.y),
                    Point::new(r.right() - fold, r.y),
                    Point::new(r.right(), r.y + fold),
                    Point::new(r.right(), r.bottom()),
                    Point::new(r.x, r.bottom()),
                ])));
                items.push(p.look.outline(Geom::Polyline {
                    points: vec![
                        Point::new(r.right() - fold, r.y),
                        Point::new(r.right() - fold, r.y + fold),
                        Point::new(r.right(), r.y + fold),
                    ],
                }));
                p.text.draw_centered(&mut items, c);
            }
        }
        nodes.push(Item::Group(Group {
            role: if matches!(p.thing, Thing::Note) {
                Role::Note
            } else {
                Role::Node
            },
            id: p.id.clone(),
            items,
            ..Group::default()
        }));
        hulls.push(hull);
    }

    // --- Lines -------------------------------------------------------------
    for (ei, edge) in g.edges.iter().enumerate() {
        if ei % 64 == 0 {
            deadline.check()?;
        }
        let route = &placed.edges[ei];
        let (a, b) = (edge.from, edge.to);
        if route.points.len() < 2 || a >= hulls.len() || b >= hulls.len() {
            continue;
        }
        let mut pts = route.points.clone();
        if a == b {
            pts.remove(0);
            pts.pop();
        } else {
            clip_start(&mut pts, &hulls[a]);
            clip_end(&mut pts, &hulls[b]);
        }
        if pts.len() < 2 {
            continue;
        }
        let label_at = route
            .label
            .map(|at| if a == b { at } else { still_on(&pts, at) });
        if a != b {
            pts = steps(pts, cfg.curve, g.dir.horizontal());
        }
        let Some(r) = d.relations.get(ei) else {
            // The line from a note to what it hangs on.
            out.push(Item::Group(Group {
                role: Role::Edge,
                to: d
                    .notes
                    .get(ei - d.relations.len())
                    .map(|n| n.target.clone()),
                items: vec![Item::Shape(Shape::new(
                    line_path(&pts, cfg.curve),
                    None,
                    Some(Stroke::new(theme.note_border, 1.2).dashed(&[2.0, 3.0])),
                ))],
                ..Group::default()
            }));
            continue;
        };
        let own = match r.kind {
            UseRelationType::Include => colour("usecaseIncludeLine", theme.line),
            UseRelationType::Extend => colour("usecaseExtendLine", theme.line),
            _ => theme.line,
        };
        let look = Look::new(theme.background, own, theme.text, theme.font_size)
            .with(&styled(&r.classes, &r.style, false));
        let Some(line) = look.stroke else { continue };
        // Heads are drawn in full lines, whatever the line is.
        let mut pen = line.clone();
        pen.dash.clear();
        let mut items = Vec::new();
        let head = |pts: &mut Vec<Point>, what: ArrowHead, items: &mut Vec<Item>| {
            let tip = pts[pts.len() - 1];
            match what {
                ArrowHead::None => {}
                ArrowHead::Arrow => {
                    let dir = shorten_end(pts, 6.0);
                    items.push(arrow_head(tip, dir, 10.0, 5.0, pen.paint));
                }
                ArrowHead::Circle => {
                    let dir = shorten_end(pts, 8.0);
                    let c = Point::new(tip.x - dir.x * 4.5, tip.y - dir.y * 4.5);
                    items.push(Item::Shape(Shape::new(
                        ellipse(c, 4.0, 4.0),
                        Some(theme.background),
                        Some(pen.clone()),
                    )));
                }
                ArrowHead::Cross => {
                    let dir = shorten_end(pts, 0.0);
                    let c = Point::new(tip.x - dir.x * 7.0, tip.y - dir.y * 7.0);
                    items.push(cross_head(c, dir, 5.0, pen.clone()));
                }
            }
        };
        let mut heads = Vec::new();
        let mut line = line;
        match r.kind {
            UseRelationType::Association => {
                head(&mut pts, r.arrow_end, &mut heads);
                pts.reverse();
                head(&mut pts, r.arrow_start, &mut heads);
                pts.reverse();
            }
            UseRelationType::Include | UseRelationType::Extend => {
                let tip = pts[pts.len() - 1];
                let dir = shorten_end(&mut pts, 0.0);
                heads.push(open_head(tip, dir, 11.0, 5.5, pen.clone()));
                if line.dash.is_empty() {
                    line = line.dashed(&[6.0, 4.0]);
                }
            }
            UseRelationType::Generalization => {
                let tip = pts[pts.len() - 1];
                let dir = shorten_end(&mut pts, 14.0);
                let base = Point::new(tip.x - dir.x * 14.0, tip.y - dir.y * 14.0);
                let n = Point::new(-dir.y * 8.0, dir.x * 8.0);
                heads.push(Item::Shape(Shape::new(
                    polygon(vec![
                        tip,
                        Point::new(base.x + n.x, base.y + n.y),
                        Point::new(base.x - n.x, base.y - n.y),
                    ]),
                    Some(theme.background),
                    Some(pen.clone()),
                )));
            }
        }
        dashes_for(r.animation, &mut line);
        items.push(Item::Shape(Shape::new(
            line_path(&pts, cfg.curve),
            None,
            Some(line),
        )));
        items.extend(heads);
        out.push(Item::Group(Group {
            role: Role::Edge,
            motion: r.animation,
            id: r.id.clone(),
            from: Some(r.from.clone()),
            to: Some(r.to.clone()),
            items,
            ..Group::default()
        }));
        if let Some(at) = label_at.filter(|_| !labels[ei].is_empty()) {
            let b = &labels[ei];
            let mut items = vec![Item::Shape(Shape::rect(
                Rect::centered(at, b.width + 8.0, b.height),
                0.0,
                Some(theme.label_ground()),
                None,
            ))];
            b.draw_centered(&mut items, at);
            over.push(Item::Group(Group {
                role: Role::EdgeLabel,
                from: Some(r.from.clone()),
                to: Some(r.to.clone()),
                items,
                ..Group::default()
            }));
        }
    }
    out.extend(over);
    out.extend(nodes);
    Ok(out)
}
