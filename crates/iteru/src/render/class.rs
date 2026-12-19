//! Draws class diagrams.

use std::collections::HashMap;

use super::draw::{
    Look, bounds, clip_end, clip_start, crosses, flatten, frame_title, line_path, open_head,
    point_along, polygon, polyline_length, rect_points, safe_link, shorten_end,
};
use super::flowchart::dir_of;
use crate::error::Result;
use crate::geom::{Color, Point, Rect};
use crate::layout::layered::{self, Graph};
use crate::limits::{Deadline, Limits};
use crate::model::{Class, ClassDiagram, Direction, Member, RelationEnd, RelationLine, Style};
use crate::scene::{Anchor, Geom, Group, Item, Role, Shape, Stroke};
use crate::text::{RichText, Span, TextBlock, TextStyle};
use crate::theme::Config;

/// Room left and right of the text in a class.
const PAD_X: f64 = 12.0;
/// Room above and below the text of a part of a class.
const PAD_Y: f64 = 8.0;
/// The height of a part that holds no member.
const EMPTY_PART: f64 = 12.0;
/// The widest a member is before it is broken.
const MEMBER_WIDTH: f64 = 800.0;

/// A class measured: its head and its two parts.
struct Card {
    /// The lines of the head: annotations, then the name.
    head: Vec<TextBlock>,
    attributes: Vec<TextBlock>,
    methods: Vec<TextBlock>,
    /// Whether the parts for members are drawn at all.
    parts: bool,
    head_h: f64,
    attributes_h: f64,
    methods_h: f64,
    w: f64,
    h: f64,
}

fn part_height(blocks: &[TextBlock]) -> f64 {
    if blocks.is_empty() {
        EMPTY_PART
    } else {
        blocks.iter().map(|b| b.height).sum::<f64>() + 2.0 * PAD_Y
    }
}

/// The text of a member as it is shown.
fn member_text(m: &Member) -> String {
    let mut text = String::with_capacity(m.text.len() + 8);
    if let Some(v) = m.visibility {
        text.push(v.sign());
    }
    text.push_str(&m.text);
    if let Some(r) = m.returns.as_deref().filter(|r| !r.trim().is_empty()) {
        text.push_str(" : ");
        text.push_str(r);
    }
    text
}

fn measure(c: &Class, look: &Look, hide_empty: bool) -> Card {
    let mut ts = TextStyle::new(look.size, look.text);
    ts.italic = look.italic;
    ts.bold = look.bold;
    let mut head: Vec<TextBlock> = c
        .annotations
        .iter()
        .map(|a| TextBlock::layout(&RichText::plain(&format!("«{a}»")), &ts, Some(MEMBER_WIDTH)))
        .collect();
    let mut name = c.label.clone().unwrap_or_else(|| c.id.clone());
    if let Some(g) = c.generic.as_deref().filter(|g| !g.is_empty()) {
        name.push('<');
        name.push_str(g);
        name.push('>');
    }
    // The name of a class nobody can make an object of is set in italics.
    let abstract_class = c
        .annotations
        .iter()
        .any(|a| a.eq_ignore_ascii_case("abstract") || a.eq_ignore_ascii_case("interface"));
    let mut name_style = ts.bold();
    name_style.italic = ts.italic || abstract_class;
    head.push(TextBlock::layout(
        &RichText::plain(&name),
        &name_style,
        Some(MEMBER_WIDTH),
    ));
    let line = |m: &Member| {
        let rich = RichText {
            lines: vec![vec![Span {
                text: member_text(m),
                bold: false,
                italic: m.is_abstract,
                underline: m.is_static,
                strike: false,
                formula: false,
                icon: false,
            }]],
        };
        TextBlock::layout(&rich, &ts, Some(MEMBER_WIDTH))
    };
    let attributes: Vec<TextBlock> = c
        .members
        .iter()
        .filter(|m| !m.is_method())
        .map(line)
        .collect();
    let methods: Vec<TextBlock> = c
        .members
        .iter()
        .filter(|m| m.is_method())
        .map(line)
        .collect();
    let parts = !(hide_empty && c.members.is_empty());
    let widest = head
        .iter()
        .chain(&attributes)
        .chain(&methods)
        .map(|b| b.width)
        .fold(0.0, f64::max);
    let head_h = head.iter().map(|b| b.height).sum::<f64>() + 2.0 * PAD_Y;
    let (attributes_h, methods_h) = if parts {
        (part_height(&attributes), part_height(&methods))
    } else {
        (0.0, 0.0)
    };
    Card {
        w: (widest + 2.0 * PAD_X).max(60.0),
        h: head_h + attributes_h + methods_h,
        head,
        attributes,
        methods,
        parts,
        head_h,
        attributes_h,
        methods_h,
    }
}

/// How far the line stops before the outline to make room for the mark.
fn mark_length(end: RelationEnd) -> f64 {
    match end {
        RelationEnd::None | RelationEnd::Arrow => 0.0,
        RelationEnd::Inheritance => 14.0,
        RelationEnd::Composition | RelationEnd::Aggregation => 18.0,
        RelationEnd::Lollipop => 12.0,
    }
}

/// The mark at one end of a relation. `tip` is on the outline of the class
/// and `dir` points into the class.
fn mark(end: RelationEnd, tip: Point, dir: Point, line: Color, bkg: Color, out: &mut Vec<Item>) {
    let n = Point::new(-dir.y, dir.x);
    let at = |d: f64, side: f64| {
        Point::new(
            tip.x - dir.x * d + n.x * side,
            tip.y - dir.y * d + n.y * side,
        )
    };
    let stroke = Stroke::new(line, 1.2);
    match end {
        RelationEnd::None => {}
        RelationEnd::Arrow => out.push(open_head(tip, dir, 11.0, 6.0, stroke)),
        RelationEnd::Inheritance => out.push(Item::Shape(Shape::new(
            polygon(vec![tip, at(14.0, 8.0), at(14.0, -8.0)]),
            Some(bkg),
            Some(stroke),
        ))),
        RelationEnd::Composition | RelationEnd::Aggregation => {
            let fill = if end == RelationEnd::Composition {
                line
            } else {
                bkg
            };
            out.push(Item::Shape(Shape::new(
                polygon(vec![tip, at(9.0, 6.0), at(18.0, 0.0), at(9.0, -6.0)]),
                Some(fill),
                Some(stroke),
            )));
        }
        RelationEnd::Lollipop => out.push(Item::Shape(Shape::new(
            Geom::Ellipse {
                center: at(6.0, 0.0),
                rx: 6.0,
                ry: 6.0,
            },
            Some(bkg),
            Some(stroke),
        ))),
    }
}

/// Finds places for the texts at the ends of relations.
#[derive(Default)]
struct EndTexts {
    /// The lines of all relations with the boxes around them.
    lines: Vec<(Rect, Vec<Point>)>,
    /// What no text may cover: classes, notes and other texts.
    taken: Vec<Rect>,
    /// How many of them are no texts.
    fixed: usize,
    /// How many comparisons were made.
    spent: usize,
}

impl EndTexts {
    /// What all searches together may cost.
    const BUDGET: usize = 60_000_000;

    fn add_line(&mut self, line: Vec<Point>) {
        self.lines.push((bounds(&line), line));
    }

    /// The place for a text of size `w` by `h` that belongs to the start of
    /// line `own`, at least `from` along it. The second value says that it
    /// stands on the line, which is the last choice, and not beside it.
    fn find(&mut self, own: usize, backwards: bool, w: f64, h: f64, from: f64) -> (Point, bool) {
        let mut line = self.lines[own].1.clone();
        if backwards {
            line.reverse();
        }
        let length = polyline_length(&line).max(1e-9);
        let most = (length * 0.45).max(from).min(from + 120.0);
        // Only what is near the first part of the line can be in the way.
        let mut room = bounds(&line);
        let start = line[0];
        let reach = most + w.max(h) + 20.0;
        room = overlap(
            &room_around(&room, w.max(h) + 20.0),
            &Rect::centered(start, 2.0 * reach, 2.0 * reach),
        );
        self.spent += self.lines.len() + self.taken.len();
        let near: Vec<(usize, Point, Point)> = (self.lines.iter().enumerate())
            .filter(|(_, (b, _))| meets(b, &room))
            .flat_map(|(i, (_, pts))| pts.windows(2).map(move |p| (i, p[0], p[1])))
            .filter(|(_, a, b)| meets(&bounds(&[*a, *b]), &room))
            .collect();
        let boxes: Vec<Rect> = (self.taken.iter())
            .filter(|b| meets(b, &room))
            .copied()
            .collect();
        // Those after the classes and notes are texts.
        let fixed = (self.taken[..self.fixed.min(self.taken.len())].iter())
            .filter(|b| meets(b, &room))
            .count();
        let mut best: Option<(f64, Point, bool)> = None;
        // Beside the line on its left, on its right, and on the line.
        for (kind, side) in [(0, 1.0), (1, -1.0), (2, 0.0)] {
            let mut along = from.min(length / 2.0);
            loop {
                let price = f64::from(kind) * 6.0 + (along - from) * 0.1;
                let spent = self.spent > Self::BUDGET;
                if best.as_ref().is_none_or(|b| price < b.0) && !(spent && best.is_some()) {
                    let p = point_along(&line, along / length);
                    let q = point_along(&line, (along + 1.0).min(length) / length);
                    let len = p.dist(q).max(1e-9);
                    let n = Point::new(-(q.y - p.y) / len * side, (q.x - p.x) / len * side);
                    let off = 8.0 + (w * n.x.abs() + h * n.y.abs()) / 2.0;
                    let at = Point::new(p.x + n.x * off, p.y + n.y * off);
                    let r = Rect::centered(at, w + 4.0, h);
                    let mut cost = price + if kind == 2 { 40.0 } else { 0.0 };
                    for b in &boxes {
                        if meets(b, &r) {
                            cost += 1000.0;
                        }
                    }
                    for (i, a, b) in &near {
                        if !(kind == 2 && *i == own) && crosses(*a, *b, &r) {
                            cost += if *i == own { 100.0 } else { 200.0 };
                        }
                    }
                    // Where another line or text is as near as the own line,
                    // nobody sees what it belongs to.
                    let wide = room_around(&r, 9.0);
                    if kind != 2
                        && near
                            .iter()
                            .any(|(i, a, b)| *i != own && crosses(*a, *b, &wide))
                    {
                        cost += 60.0;
                    }
                    if boxes[fixed..]
                        .iter()
                        .any(|b| meets(b, &room_around(&r, 4.0)))
                    {
                        cost += 30.0;
                    }
                    self.spent += 2 * near.len() + boxes.len();
                    if best.as_ref().is_none_or(|b| cost < b.0) {
                        best = Some((cost, at, kind == 2));
                    }
                }
                along += 6.0;
                if along > most {
                    break;
                }
            }
        }
        let (_, at, on) = best.unwrap_or((0.0, start, false));
        self.taken.push(Rect::centered(at, w + 4.0, h));
        (at, on)
    }
}

fn room_around(r: &Rect, by: f64) -> Rect {
    Rect::new(r.x - by, r.y - by, r.w + 2.0 * by, r.h + 2.0 * by)
}

fn overlap(a: &Rect, b: &Rect) -> Rect {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    let (right, bottom) = (a.right().min(b.right()), a.bottom().min(b.bottom()));
    Rect::new(x, y, (right - x).max(0.0), (bottom - y).max(0.0))
}

fn meets(a: &Rect, b: &Rect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
        || a.w * a.h == 0.0
            && a.x <= b.right()
            && b.x <= a.right()
            && a.y <= b.bottom()
            && b.y <= a.bottom()
}

/// Draws a class diagram as items anywhere on the plane.
pub(crate) fn draw(
    d: &ClassDiagram,
    cfg: &Config,
    limits: &Limits,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let mut g = Graph {
        dir: dir_of(d.direction.unwrap_or(Direction::Tb)),
        node_sep: 50.0,
        rank_sep: 60.0,
        edge_sep: 20.0,
        cluster_pad: 20.0,
        compact: true,
        max_points: limits.max_layout_points,
        ..Graph::default()
    };
    // Nodes of the layout: the classes, then the notes, then the namespaces.
    let n_classes = d.classes.len();
    let n_notes = d.notes.len();
    let mut index: HashMap<&str, usize> = HashMap::new();
    let mut looks = Vec::with_capacity(n_classes);
    let mut cards = Vec::with_capacity(n_classes);
    for (i, c) in d.classes.iter().enumerate() {
        deadline.check()?;
        index.insert(&c.id, i);
        let mut st = Style::default();
        if let Some(s) = d.css_classes.get("default") {
            st.apply(s);
        }
        for name in &c.css_classes {
            if let Some(s) = d.css_classes.get(name) {
                st.apply(s);
            }
        }
        st.apply(&c.style);
        let look = Look::new(
            theme.main_bkg,
            theme.node_border,
            theme.node_text,
            theme.font_size,
        )
        .with(&st);
        let card = measure(c, &look, cfg.class_hide_empty);
        g.nodes.push(layered::Node {
            w: card.w,
            h: card.h,
            ..layered::Node::default()
        });
        looks.push(look);
        cards.push(card);
    }
    let note_style = TextStyle::new(theme.font_size, theme.note_text);
    let mut note_blocks = Vec::with_capacity(n_notes);
    for note in &d.notes {
        deadline.check()?;
        let b = TextBlock::layout(
            &RichText::parse(&note.text, false),
            &note_style,
            Some(260.0),
        );
        g.nodes.push(layered::Node {
            w: b.width + 2.0 * PAD_X,
            h: b.height.max(note_style.size * note_style.line_height) + 2.0 * PAD_Y,
            ..layered::Node::default()
        });
        note_blocks.push(b);
    }
    let space_at = n_classes + n_notes;
    let title_style = TextStyle::new(theme.font_size, theme.title).bold();
    let mut space_index: HashMap<&str, usize> = HashMap::new();
    let mut titles = Vec::with_capacity(d.namespaces.len());
    for (i, ns) in d.namespaces.iter().enumerate() {
        space_index.insert(&ns.id, space_at + i);
        let b = TextBlock::layout(
            &RichText::plain(ns.label.as_deref().unwrap_or(&ns.id)),
            &title_style,
            Some(400.0),
        );
        g.nodes.push(layered::Node {
            cluster: true,
            title_w: b.width,
            title_h: b.height,
            ..layered::Node::default()
        });
        titles.push(b);
    }
    for (i, ns) in d.namespaces.iter().enumerate() {
        for m in &ns.members {
            let child = index
                .get(m.as_str())
                .or_else(|| space_index.get(m.as_str()));
            if let Some(&child) = child
                && child != space_at + i
                && g.nodes[child].parent.is_none()
            {
                g.nodes[child].parent = Some(space_at + i);
            }
        }
    }

    let label_style = TextStyle::new(theme.font_size * 0.875, theme.text);
    let mut labels = Vec::with_capacity(d.relations.len());
    for r in &d.relations {
        let b = TextBlock::layout(&RichText::parse(&r.label, false), &label_style, Some(200.0));
        let has = !b.is_empty();
        // Texts at the ends need room along the line.
        let ends = !(r.from_label.is_empty() && r.to_label.is_empty());
        let sideways = matches!(d.direction, Some(Direction::Lr | Direction::Rl));
        let end_size = [&r.from_label, &r.to_label]
            .into_iter()
            .filter(|t| !t.trim().is_empty())
            .map(|t| {
                let b = TextBlock::layout(&RichText::plain(t), &label_style, Some(160.0));
                if sideways { b.width } else { b.height }
            })
            .fold(0.0, f64::max);
        g.edges.push(layered::Edge {
            from: index.get(r.from.as_str()).copied().unwrap_or(usize::MAX),
            to: index.get(r.to.as_str()).copied().unwrap_or(usize::MAX),
            minlen: if ends { 2 } else { 1 },
            weight: 1,
            label_w: if has { b.width + 8.0 } else { 0.0 },
            label_h: if has { b.height + 4.0 } else { 0.0 },
            // On a relation of a class with itself the texts at the ends
            // stand above and below the loop.
            clear: if ends { end_size + 10.0 } else { 0.0 },
        });
        labels.push(b);
    }
    // A note is tied to its class by an edge of its own.
    let mut note_edges = Vec::new();
    for (i, note) in d.notes.iter().enumerate() {
        if let Some(&c) = note.target.as_deref().and_then(|t| index.get(t)) {
            note_edges.push((i, c, g.edges.len()));
            g.edges.push(layered::Edge {
                from: n_classes + i,
                to: c,
                minlen: 1,
                weight: 1,
                ..layered::Edge::default()
            });
        }
    }
    let placed = cfg.place(&g, &[&index, &space_index], deadline)?;

    let mut out: Vec<Item> = Vec::new();
    // Namespaces lie behind everything, outer ones first.
    let depth_of = |mut i: usize| {
        let mut depth = 0;
        while let Some(p) = g.nodes[i].parent {
            depth += 1;
            i = p;
            if depth > g.nodes.len() {
                break;
            }
        }
        depth
    };
    let mut label_items = Vec::new();
    let mut order: Vec<usize> = (0..d.namespaces.len()).collect();
    order.sort_by_key(|i| depth_of(space_at + *i));
    for i in order {
        let r = placed.nodes[space_at + i];
        let mut items = vec![Item::Shape(Shape::rect(
            r,
            0.0,
            Some(theme.cluster_bkg),
            Some(Stroke::new(theme.cluster_border, 1.0)),
        ))];
        let (w, h) = (titles[i].width, titles[i].height);
        frame_title(
            &placed,
            &g,
            space_at + i,
            (w, h),
            r.y + 6.0,
            theme.cluster_bkg,
            &mut items,
            &mut label_items,
            |x, out| titles[i].draw_centered(out, Point::new(x, r.y + 6.0 + h / 2.0)),
        );
        out.push(Item::Group(Group {
            role: Role::Cluster,
            id: Some(d.namespaces[i].id.clone()),
            items,
            ..Group::default()
        }));
    }

    let mut ends = EndTexts {
        taken: placed.nodes[..space_at].to_vec(),
        fixed: space_at,
        ..EndTexts::default()
    };
    // Texts at the ends wait until all lines are known: the relation, the
    // line, the start or the end, the text and how far from the end it stands.
    let mut waiting: Vec<(usize, usize, bool, TextBlock, f64)> = Vec::new();
    for (ri, r) in d.relations.iter().enumerate() {
        let route = &placed.edges[ri];
        let (Some(&a), Some(&b)) = (index.get(r.from.as_str()), index.get(r.to.as_str())) else {
            continue;
        };
        if route.points.len() < 2 {
            continue;
        }
        let mut stroke = Stroke::new(theme.line, 1.2);
        if r.line == RelationLine::Dotted {
            stroke.dash = vec![3.0, 3.0];
        }
        let mut pts = route.points.clone();
        if a != b {
            clip_start(&mut pts, &rect_points(&placed.nodes[a]));
            clip_end(&mut pts, &rect_points(&placed.nodes[b]));
        } else {
            pts.remove(0);
            pts.pop();
        }
        if pts.len() < 2 {
            continue;
        }
        // Where the texts at the ends go is found on the whole line as it
        // is drawn.
        let whole = flatten(&line_path(&pts, cfg.line_curve()));
        let middle = whole
            .iter()
            .fold(Point::default(), |m, p| Point::new(m.x + p.x, m.y + p.y));
        let middle = Point::new(
            middle.x / whole.len().max(1) as f64,
            middle.y / whole.len().max(1) as f64,
        );
        ends.add_line(whole.clone());
        let tip_b = pts[pts.len() - 1];
        let dir_b = shorten_end(&mut pts, mark_length(r.to_end));
        pts.reverse();
        let tip_a = pts[pts.len() - 1];
        let dir_a = shorten_end(&mut pts, mark_length(r.from_end));
        pts.reverse();
        let mut items = vec![Item::Shape(Shape::new(
            line_path(&pts, cfg.line_curve()),
            None,
            Some(stroke),
        ))];
        mark(
            r.from_end,
            tip_a,
            dir_a,
            theme.line,
            theme.background,
            &mut items,
        );
        mark(
            r.to_end,
            tip_b,
            dir_b,
            theme.line,
            theme.background,
            &mut items,
        );
        out.push(Item::Group(Group {
            role: Role::Edge,
            from: Some(r.from.clone()),
            to: Some(r.to.clone()),
            items,
            ..Group::default()
        }));
        let mut items = Vec::new();
        if let (Some(at), false) = (route.label, labels[ri].is_empty()) {
            let b = &labels[ri];
            items.push(Item::Shape(Shape::rect(
                Rect::centered(at, b.width + 8.0, b.height),
                0.0,
                Some(theme.label_ground()),
                None,
            )));
            b.draw_centered(&mut items, at);
            ends.taken.push(Rect::centered(at, b.width + 8.0, b.height));
        }
        // The texts at the ends stand beside the line, clear of the mark.
        let length = polyline_length(&whole);
        for (text, end, from_start) in [
            (&r.from_label, r.from_end, true),
            (&r.to_label, r.to_end, false),
        ] {
            if text.trim().is_empty() || length < 1.0 || whole.len() < 2 {
                continue;
            }
            let b = TextBlock::layout(&RichText::plain(text), &label_style, Some(160.0));
            if r.from == r.to {
                // Around a loop the texts stand outside it: the one above
                // where the loop leaves the class, the other below where
                // it comes back.
                let (first, last) = (whole[0], whole[whole.len() - 1]);
                let face = Point::new(last.x - first.x, last.y - first.y);
                let face_len = first.dist(last).max(1e-9);
                let f = Point::new(face.x / face_len, face.y / face_len);
                let base = Point::new((first.x + last.x) / 2.0, (first.y + last.y) / 2.0);
                let out_len = base.dist(middle).max(1e-9);
                let o = Point::new((middle.x - base.x) / out_len, (middle.y - base.y) / out_len);
                let (end, sign) = if from_start {
                    (first, -1.0)
                } else {
                    (last, 1.0)
                };
                let beyond = whole
                    .iter()
                    .map(|p| ((p.x - end.x) * f.x + (p.y - end.y) * f.y) * sign)
                    .fold(0.0, f64::max);
                let size_along = |d: Point| (b.width * d.x.abs() + b.height * d.y.abs()) / 2.0;
                let away = beyond + 3.0 + size_along(f);
                let side = 6.0 + size_along(o);
                let c = Point::new(
                    end.x + f.x * sign * away + o.x * side,
                    end.y + f.y * sign * away + o.y * side,
                );
                b.draw_centered(&mut items, c);
                ends.taken.push(Rect::centered(c, b.width + 4.0, b.height));
                continue;
            }
            let along = mark_length(end) + 4.0 + b.height / 2.0;
            waiting.push((ri, ends.lines.len() - 1, from_start, b, along));
        }
        if !items.is_empty() {
            label_items.push(Item::Group(Group {
                role: Role::EdgeLabel,
                from: Some(r.from.clone()),
                to: Some(r.to.clone()),
                items,
                ..Group::default()
            }));
        }
    }
    for (ri, line, from_start, b, along) in waiting {
        deadline.check()?;
        let (at, on) = ends.find(line, !from_start, b.width, b.height, along);
        let mut items = Vec::new();
        if on {
            items.push(Item::Shape(Shape::rect(
                Rect::centered(at, b.width + 6.0, b.height),
                0.0,
                Some(theme.label_ground()),
                None,
            )));
        }
        b.draw_centered(&mut items, at);
        label_items.push(Item::Group(Group {
            role: Role::EdgeLabel,
            from: Some(d.relations[ri].from.clone()),
            to: Some(d.relations[ri].to.clone()),
            items,
            ..Group::default()
        }));
    }
    for &(note, class, edge) in &note_edges {
        let mut pts = placed.edges[edge].points.clone();
        if pts.len() < 2 {
            continue;
        }
        clip_start(&mut pts, &rect_points(&placed.nodes[n_classes + note]));
        clip_end(&mut pts, &rect_points(&placed.nodes[class]));
        if pts.len() < 2 {
            continue;
        }
        let mut stroke = Stroke::new(theme.line, 1.0);
        stroke.dash = vec![3.0, 3.0];
        out.push(Item::Group(Group {
            role: Role::Edge,
            to: Some(d.classes[class].id.clone()),
            items: vec![Item::Shape(Shape::new(
                line_path(&pts, cfg.line_curve()),
                None,
                Some(stroke),
            ))],
            ..Group::default()
        }));
    }
    out.extend(label_items);

    for (i, c) in d.classes.iter().enumerate() {
        let card = &cards[i];
        let look = &looks[i];
        let r = Rect::centered(placed.nodes[i].center(), card.w, card.h);
        let mut items = vec![look.shape(Geom::Rect {
            x: r.x,
            y: r.y,
            width: r.w,
            height: r.h,
            radius: 0.0,
        })];
        let mut y = r.y + PAD_Y;
        for b in &card.head {
            b.draw(&mut items, Point::new(r.center().x, y), Anchor::Middle);
            y += b.height;
        }
        if card.parts {
            let mut top = r.y + card.head_h;
            for (blocks, h) in [
                (&card.attributes, card.attributes_h),
                (&card.methods, card.methods_h),
            ] {
                if let Some(s) = &look.stroke {
                    let mut s = s.clone();
                    s.dash.clear();
                    items.push(Item::Shape(Shape::line(
                        Point::new(r.x, top),
                        Point::new(r.right(), top),
                        s,
                    )));
                }
                let mut y = top + PAD_Y;
                for b in blocks {
                    b.draw(&mut items, Point::new(r.x + PAD_X, y), Anchor::Start);
                    y += b.height;
                }
                top += h;
            }
        }
        out.push(Item::Group(Group {
            role: Role::Node,
            id: Some(c.id.clone()),
            link: safe_link(c.link.as_ref()),
            tooltip: c.tooltip.clone(),
            items,
            ..Group::default()
        }));
    }
    for (i, b) in note_blocks.iter().enumerate() {
        let r = placed.nodes[n_classes + i];
        let mut items = vec![Item::Shape(Shape::rect(
            r,
            0.0,
            Some(theme.note_bkg),
            Some(Stroke::new(theme.note_border, 1.0)),
        ))];
        b.draw_centered(&mut items, r.center());
        out.push(Item::Group(Group {
            role: Role::Note,
            items,
            ..Group::default()
        }));
    }
    Ok(out)
}
