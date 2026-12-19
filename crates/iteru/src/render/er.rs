//! Draws entity relationship diagrams.

use std::collections::HashMap;

use super::draw::{Look, clip_end, clip_start, frame_title, line_path, rect_points, shorten_end};
use super::flowchart::dir_of;
use crate::error::Result;
use crate::geom::{Color, Point, Rect};
use crate::layout::layered::{self, Graph};
use crate::limits::{Deadline, Limits};
use crate::model::{Cardinality, Direction, Er, Style};
use crate::scene::{Anchor, Geom, Group, Item, PathBuilder, Role, Shape, Stroke};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::Config;

/// Room left and right of the text in a cell.
const CELL_PAD: f64 = 10.0;
/// Room above and below the text in a row.
const ROW_PAD: f64 = 5.0;

struct Table {
    name: TextBlock,
    /// For each row its cells: type, name, keys, remark.
    rows: Vec<[TextBlock; 4]>,
    cols: [f64; 4],
    head_h: f64,
    row_h: Vec<f64>,
    w: f64,
    h: f64,
}

/// The mark at the end of a relationship. `tip` is on the entity's outline
/// and `dir` points into the entity.
fn mark(
    card: Cardinality,
    tip: Point,
    dir: Point,
    stroke: &Stroke,
    bkg: Color,
    out: &mut Vec<Item>,
) {
    let n = Point::new(-dir.y, dir.x);
    let at = |d: f64, side: f64| {
        Point::new(
            tip.x - dir.x * d + n.x * side,
            tip.y - dir.y * d + n.y * side,
        )
    };
    let mut pb = PathBuilder::new();
    let bar = |pb: &mut PathBuilder, d: f64| {
        let (a, b) = (at(d, 8.0), at(d, -8.0));
        pb.move_to(a.x, a.y).line_to(b.x, b.y);
    };
    let many = matches!(card, Cardinality::ZeroOrMore | Cardinality::OneOrMore);
    if many {
        // The crow's foot: three toes that spread towards the entity.
        let heel = at(14.0, 0.0);
        for side in [8.0, -8.0] {
            let toe = at(0.0, side);
            pb.move_to(heel.x, heel.y).line_to(toe.x, toe.y);
        }
    }
    match card {
        Cardinality::ExactlyOne => {
            bar(&mut pb, 8.0);
            bar(&mut pb, 14.0);
        }
        Cardinality::ZeroOrOne => bar(&mut pb, 8.0),
        Cardinality::OneOrMore => bar(&mut pb, 18.0),
        Cardinality::ZeroOrMore => {}
    }
    out.push(Item::Shape(Shape::new(
        pb.build(),
        None,
        Some(Stroke::new(stroke.paint, stroke.thickness)),
    )));
    if matches!(card, Cardinality::ZeroOrOne | Cardinality::ZeroOrMore) {
        let d = if many { 20.0 } else { 16.0 };
        out.push(Item::Shape(Shape::new(
            Geom::Ellipse {
                center: at(d, 0.0),
                rx: 5.0,
                ry: 5.0,
            },
            Some(bkg),
            Some(Stroke::new(stroke.paint, stroke.thickness)),
        )));
    }
}

/// Draws an entity relationship diagram as items anywhere on the plane.
pub(crate) fn draw(
    er: &Er,
    cfg: &Config,
    limits: &Limits,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let dir = er
        .direction
        .or_else(|| cfg.er_direction.as_deref().and_then(Direction::parse))
        .unwrap_or(Direction::Tb);
    let mut g = Graph {
        dir: dir_of(dir),
        node_sep: 80.0,
        rank_sep: 90.0,
        edge_sep: 30.0,
        cluster_pad: 20.0,
        max_points: limits.max_layout_points,
        ..Graph::default()
    };
    let mut index: HashMap<&str, usize> = HashMap::new();
    let mut looks = Vec::with_capacity(er.entities.len());
    let mut tables = Vec::with_capacity(er.entities.len());
    for (i, e) in er.entities.iter().enumerate() {
        deadline.check()?;
        index.insert(&e.id, i);
        let mut st = Style::default();
        if let Some(d) = er.classes.get("default") {
            st.apply(d);
        }
        for c in &e.classes {
            if let Some(cs) = er.classes.get(c) {
                st.apply(cs);
            }
        }
        st.apply(&e.style);
        let look = Look::new(
            theme.main_bkg,
            theme.node_border,
            theme.node_text,
            theme.font_size,
        )
        .with(&st);
        let mut ts = TextStyle::new(look.size, look.text).growing();
        ts.italic = look.italic;
        let name = TextBlock::layout(
            &RichText::parse(e.label.as_deref().unwrap_or(&e.id), e.markdown),
            &if e.attributes.is_empty() && !look.bold {
                ts
            } else {
                ts.bold()
            },
            Some(400.0),
        );
        ts.bold = look.bold;
        let cell = |s: &str| TextBlock::layout(&RichText::parse(s, false), &ts, Some(300.0));
        let rows: Vec<[TextBlock; 4]> = e
            .attributes
            .iter()
            .map(|a| {
                let keys: Vec<&str> = a.keys.iter().map(|k| k.as_str()).collect();
                [
                    cell(&a.ty),
                    cell(&a.name),
                    cell(&keys.join(", ")),
                    cell(a.comment.as_deref().unwrap_or("")),
                ]
            })
            .collect();
        let mut cols = [0.0f64; 4];
        for r in &rows {
            for (k, c) in r.iter().enumerate() {
                if !c.is_empty() {
                    cols[k] = cols[k].max(c.width + 2.0 * CELL_PAD);
                }
            }
        }
        let row_h: Vec<f64> = rows
            .iter()
            .map(|r| {
                r.iter()
                    .map(|c| c.height)
                    .fold(ts.size * ts.line_height, f64::max)
                    + 2.0 * ROW_PAD
            })
            .collect();
        let table_w: f64 = cols.iter().sum();
        let pad = cfg.er_padding;
        let w = (name.width + 2.0 * pad).max(table_w).max(cfg.er_min_width);
        // Extra width goes to the columns in equal parts.
        let used = cols.iter().filter(|c| **c > 0.0).count();
        if used > 0 && w > table_w {
            let add = (w - table_w) / used as f64;
            for c in cols.iter_mut().filter(|c| **c > 0.0) {
                *c += add;
            }
        }
        let (head_h, h) = if rows.is_empty() {
            let h = (name.height + 2.0 * pad).max(cfg.er_min_height);
            (h, h)
        } else {
            let head = name.height + 2.0 * ROW_PAD + 4.0;
            (head, head + row_h.iter().sum::<f64>())
        };
        g.nodes.push(layered::Node {
            w,
            h,
            ..layered::Node::default()
        });
        looks.push(look);
        tables.push(Table {
            name,
            rows,
            cols,
            head_h,
            row_h,
            w,
            h,
        });
    }
    let n = er.entities.len();
    let mut frames = Vec::with_capacity(er.subgraphs.len());
    for (i, s) in er.subgraphs.iter().enumerate() {
        index.insert(&s.id, n + i);
        let mut st = Style::default();
        for c in &s.classes {
            if let Some(cs) = er.classes.get(c) {
                st.apply(cs);
            }
        }
        st.apply(&s.style);
        let look = Look::new(
            theme.cluster_bkg,
            theme.cluster_border,
            theme.title,
            theme.font_size,
        )
        .with(&st);
        let mut ts = TextStyle::new(look.size, look.text).growing();
        ts.bold = look.bold;
        ts.italic = look.italic;
        let title = TextBlock::layout(
            &RichText::parse(s.label.as_deref().unwrap_or(&s.id), s.markdown),
            &ts,
            Some(300.0),
        );
        g.nodes.push(layered::Node {
            cluster: true,
            title_w: title.width,
            title_h: title.height,
            dir: s.direction.map(dir_of),
            ..layered::Node::default()
        });
        frames.push((look, title));
    }
    for (i, s) in er.subgraphs.iter().enumerate() {
        for m in &s.members {
            if let Some(&mi) = index.get(m.as_str())
                && g.nodes[mi].parent.is_none()
            {
                g.nodes[mi].parent = Some(n + i);
            }
        }
    }
    let label_style = TextStyle::new(theme.font_size * 0.875, theme.text).growing();
    let mut labels = Vec::with_capacity(er.relationships.len());
    for r in &er.relationships {
        let b = TextBlock::layout(&RichText::parse(&r.label, false), &label_style, Some(200.0));
        let has = !b.is_empty();
        g.edges.push(layered::Edge {
            from: index.get(r.from.as_str()).copied().unwrap_or(usize::MAX),
            to: index.get(r.to.as_str()).copied().unwrap_or(usize::MAX),
            minlen: 1,
            weight: 1,
            label_w: if has { b.width + 8.0 } else { 0.0 },
            label_h: if has { b.height + 4.0 } else { 0.0 },
            clear: 0.0,
        });
        labels.push(b);
    }
    let placed = cfg.place(&g, &[&index], deadline)?;

    let mut out: Vec<Item> = Vec::new();
    let mut label_items = Vec::new();
    // Outer frames first, so that inner ones lie on top.
    let parents = layered::parents(&g);
    let mut order: Vec<(usize, usize)> = (0..er.subgraphs.len())
        .map(|i| {
            let up = std::iter::successors(parents[n + i], |p| parents[*p]);
            (up.take(limits.max_depth + 1).count(), i)
        })
        .collect();
    order.sort_unstable();
    for (_, i) in order {
        let r = placed.nodes[n + i];
        let (look, title) = &frames[i];
        let mut items = vec![Item::Shape(Shape::rect(
            r,
            0.0,
            look.fill,
            look.stroke.clone(),
        ))];
        let y = r.y + 6.0;
        frame_title(
            &placed,
            &g,
            n + i,
            (title.width, title.height),
            y,
            look.fill.unwrap_or(theme.background),
            &mut items,
            &mut label_items,
            |x, out| title.draw_centered(out, Point::new(x, y + title.height / 2.0)),
        );
        out.push(Item::Group(Group {
            role: Role::Cluster,
            id: Some(er.subgraphs[i].id.clone()),
            items,
            ..Group::default()
        }));
    }
    for (ri, r) in er.relationships.iter().enumerate() {
        let route = &placed.edges[ri];
        let (Some(&a), Some(&b)) = (index.get(r.from.as_str()), index.get(r.to.as_str())) else {
            continue;
        };
        if route.points.len() < 2 {
            continue;
        }
        let mut stroke = Stroke::new(theme.line, 1.2);
        if !r.identifying {
            stroke.dash = vec![6.0, 4.0];
        }
        // The marks at the ends are always drawn with a full line.
        let solid = Stroke::new(theme.line, 1.2);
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
        let tip_b = pts[pts.len() - 1];
        let dir_b = shorten_end(&mut pts, 0.0);
        pts.reverse();
        let tip_a = pts[pts.len() - 1];
        let dir_a = shorten_end(&mut pts, 0.0);
        pts.reverse();
        let mut items = vec![Item::Shape(Shape::new(
            line_path(&pts, cfg.line_curve()),
            None,
            Some(stroke.clone()),
        ))];
        mark(
            r.from_cardinality,
            tip_a,
            dir_a,
            &solid,
            theme.background,
            &mut items,
        );
        mark(
            r.to_cardinality,
            tip_b,
            dir_b,
            &solid,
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
        if let (Some(at), false) = (route.label, labels[ri].is_empty()) {
            let b = &labels[ri];
            let bg = Rect::centered(at, b.width + 8.0, b.height);
            let mut items = vec![Item::Shape(Shape::rect(
                bg,
                0.0,
                Some(theme.label_ground()),
                None,
            ))];
            b.draw_centered(&mut items, at);
            label_items.push(Item::Group(Group {
                role: Role::EdgeLabel,
                from: Some(r.from.clone()),
                to: Some(r.to.clone()),
                items,
                ..Group::default()
            }));
        }
    }
    out.extend(label_items);

    for (i, e) in er.entities.iter().enumerate() {
        let t = &tables[i];
        let look = &looks[i];
        let r = Rect::centered(placed.nodes[i].center(), t.w, t.h);
        let mut items = vec![Item::Shape(Shape::rect(r, 0.0, look.fill, None))];
        t.name
            .draw_centered(&mut items, Point::new(r.center().x, r.y + t.head_h / 2.0));
        let thin = look.stroke.clone().map(|mut s| {
            s.thickness = (s.thickness * 0.75).max(0.5);
            s.dash.clear();
            s
        });
        let mut y = r.y + t.head_h;
        for (ri, row) in t.rows.iter().enumerate() {
            let h = t.row_h[ri];
            let fill = if ri % 2 == 0 {
                theme.row_odd
            } else {
                theme.row_even
            };
            items.push(Item::Shape(Shape::rect(
                Rect::new(r.x, y, r.w, h),
                0.0,
                Some(fill),
                None,
            )));
            let mut x = r.x;
            for (k, cell) in row.iter().enumerate() {
                if t.cols[k] > 0.0 {
                    cell.draw(
                        &mut items,
                        Point::new(x + CELL_PAD, y + (h - cell.height) / 2.0),
                        Anchor::Start,
                    );
                    x += t.cols[k];
                }
            }
            if let Some(s) = &thin {
                items.push(Item::Shape(Shape::line(
                    Point::new(r.x, y),
                    Point::new(r.right(), y),
                    s.clone(),
                )));
            }
            y += h;
        }
        // Lines between the columns.
        if let (Some(s), false) = (&thin, t.rows.is_empty()) {
            let mut x = r.x;
            let used: Vec<f64> = t.cols.iter().copied().filter(|c| *c > 0.0).collect();
            for c in used.iter().take(used.len().saturating_sub(1)) {
                x += c;
                items.push(Item::Shape(Shape::line(
                    Point::new(x, r.y + t.head_h),
                    Point::new(x, r.bottom()),
                    s.clone(),
                )));
            }
        }
        items.push(Item::Shape(Shape::rect(r, 0.0, None, look.stroke.clone())));
        out.push(Item::Group(Group {
            role: Role::Node,
            id: Some(e.id.clone()),
            items,
            ..Group::default()
        }));
    }
    Ok(out)
}
