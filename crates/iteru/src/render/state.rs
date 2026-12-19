//! Draws state diagrams.

use std::collections::HashMap;

use super::draw::{
    Look, arrow_head, clip_end, clip_start, ellipse_points, frame_title, line_path, polygon,
    rect_points, shorten_end, still_on,
};
use super::embed::Inset;
use super::flowchart::dir_of;
use crate::error::Result;
use crate::geom::{Point, Rect};
use crate::layout::layered::{self, Graph};
use crate::limits::{Deadline, Limits};
use crate::model::{Direction, NoteSide, State, StateDiagram, StateKind, Style};
use crate::scene::{Geom, Group, Item, Role, Shape, Stroke};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::Config;

/// Room left and right of the text in a state.
const PAD_X: f64 = 14.0;
/// Room above and below the text in a state.
const PAD_Y: f64 = 9.0;
/// The radius of the dot a diagram starts at.
const DOT: f64 = 7.0;
/// The side of the diamond of a choice.
const CHOICE: f64 = 28.0;
/// Length and thickness of the bar of a fork or join.
const BAR: (f64, f64) = (70.0, 10.0);
/// Room between a state and a note beside it.
const NOTE_GAP: f64 = 24.0;
/// Room between two notes on the same side.
const NOTE_BETWEEN: f64 = 8.0;

/// A note measured.
struct Note {
    block: TextBlock,
    w: f64,
    h: f64,
}

/// Where the parts of a state with notes lie inside the room the layout gave
/// it: the state itself and the notes before and after it.
#[derive(Default)]
struct Spot {
    /// Size of the state itself.
    w: f64,
    h: f64,
    /// Room kept free before and after the state: left and right, or above
    /// and below when ranks run sideways.
    before: f64,
    after: f64,
    /// Room between the state and the notes after it that an arrow from the
    /// state to itself takes.
    loop_room: f64,
    /// Notes before and after, as indices into the notes.
    notes_before: Vec<usize>,
    notes_after: Vec<usize>,
}

fn is_frame(s: &State) -> bool {
    !s.members.is_empty() || s.kind == StateKind::Region
}

/// The height of notes one below the other.
fn stack_of(notes: &[Note], list: &[usize]) -> f64 {
    list.iter().map(|&k| notes[k].h).sum::<f64>()
        + NOTE_BETWEEN * list.len().saturating_sub(1) as f64
}

/// Draws a state diagram as items anywhere on the plane.
pub(crate) fn draw(
    d: &StateDiagram,
    cfg: &Config,
    limits: &Limits,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let dir = dir_of(d.direction.unwrap_or(Direction::Tb));
    let mut g = Graph {
        dir,
        node_sep: 50.0,
        rank_sep: 50.0,
        edge_sep: 20.0,
        cluster_pad: if dir.horizontal() { 30.0 } else { 18.0 },
        max_points: limits.max_layout_points,
        ..Graph::default()
    };
    let n = d.states.len();
    let index: HashMap<&str, usize> = d
        .states
        .iter()
        .enumerate()
        .map(|(i, s)| (s.id.as_str(), i))
        .collect();

    // Which way things run around every state. Notes on frames stand among
    // the neighbours of the frame, so they never lead out of anything.
    let mut tree = Graph {
        nodes: (d.states.iter())
            .map(|s| layered::Node {
                cluster: is_frame(s),
                dir: s.direction.map(dir_of),
                ..layered::Node::default()
            })
            .collect(),
        edges: (d.transitions.iter())
            .map(|t| layered::Edge {
                from: index.get(t.from.as_str()).copied().unwrap_or(usize::MAX),
                to: index.get(t.to.as_str()).copied().unwrap_or(usize::MAX),
                ..layered::Edge::default()
            })
            .collect(),
        ..g.clone()
    };
    for (i, s) in d.states.iter().enumerate() {
        for m in &s.members {
            if let Some(&child) = index.get(m.as_str())
                && child != i
                && tree.nodes[child].parent.is_none()
                && tree.nodes[i].cluster
            {
                tree.nodes[child].parent = Some(i);
            }
        }
    }
    for note in &d.notes {
        if let Some(&i) = index.get(note.target.as_str())
            && tree.nodes[i].cluster
        {
            tree.edges.push(layered::Edge {
                from: i,
                to: i,
                ..layered::Edge::default()
            });
        }
    }
    let flow = layered::flows(&tree);
    // On a grid all that stands beside a state is on its left and right.
    let sideways = |i: usize| cfg.grid.is_none() && flow.around[i].horizontal();

    // Notes are measured first: a note beside a plain state takes room in
    // the same place of the layout as the state.
    let note_style = TextStyle::new(theme.font_size * 0.9, theme.note_text).growing();
    let mut notes: Vec<Note> = Vec::with_capacity(d.notes.len());
    for note in &d.notes {
        deadline.check()?;
        let block = TextBlock::layout(
            &RichText::parse(&note.text, false),
            &note_style,
            Some(220.0),
        );
        notes.push(Note {
            w: block.width + 2.0 * 10.0,
            h: block.height.max(note_style.size * note_style.line_height) + 2.0 * 6.0,
            block,
        });
    }
    let mut spots: Vec<Spot> = (0..n).map(|_| Spot::default()).collect();
    // Notes of states that frame others get a place of their own. So do all
    // where ranks run sideways: one rank before or after the state, which is
    // on its left or right. With each goes whether it stands before the state.
    let mut loose: Vec<(usize, usize, bool)> = Vec::new();
    for (ni, note) in d.notes.iter().enumerate() {
        let Some(&si) = index.get(note.target.as_str()) else {
            continue;
        };
        // On a grid there is room on both sides of everything.
        if (is_frame(&d.states[si]) && cfg.grid.is_none()) || sideways(si) {
            let left = note.position == NoteSide::LeftOf;
            loose.push((ni, si, left != (flow.around[si] == layered::Dir::Rl)));
        } else if note.position == NoteSide::LeftOf {
            spots[si].notes_before.push(ni);
        } else {
            spots[si].notes_after.push(ni);
        }
    }

    let label_style = TextStyle::new(theme.font_size * 0.875, theme.text).growing();
    let mut labels = Vec::with_capacity(d.transitions.len());
    for t in &d.transitions {
        let b = TextBlock::layout(&RichText::parse(&t.label, false), &label_style, Some(200.0));
        // An arrow from a state to itself is drawn after the state, where
        // its notes would stand.
        if t.from == t.to
            && let Some(&i) = index.get(t.from.as_str())
        {
            let across = if b.is_empty() {
                0.0
            } else if sideways(i) {
                b.height + 4.0
            } else {
                b.width + 8.0
            };
            spots[i].loop_room += layered::loop_step(across);
        }
        labels.push(b);
    }
    // A little air between the loops and what stands after them.
    for spot in &mut spots {
        if spot.loop_room > 0.0 {
            spot.loop_room += 10.0;
        }
    }

    let mut looks = Vec::with_capacity(n);
    let mut blocks = Vec::with_capacity(n);
    let mut insets: Vec<Option<Inset>> = Vec::with_capacity(n);
    for (i, s) in d.states.iter().enumerate() {
        deadline.check()?;
        let mut st = Style::default();
        if s.kind == StateKind::State
            && let Some(c) = d.classes.get("default")
        {
            st.apply(c);
        }
        for c in &s.classes {
            if let Some(cs) = d.classes.get(c) {
                st.apply(cs);
            }
        }
        st.apply(&s.style);
        let look = Look::new(
            theme.main_bkg,
            theme.node_border,
            theme.node_text,
            theme.font_size,
        )
        .with(&st);
        let mut ts = TextStyle::new(look.size, look.text).growing();
        ts.bold = look.bold;
        ts.italic = look.italic;
        let text = s.label.as_deref().unwrap_or(&s.id);
        let frame = is_frame(s);
        let horiz = sideways(i);
        let inset = match &s.diagram {
            Some(inner) if !frame && s.kind == StateKind::State => Some(Inset::new(
                inner,
                &s.id,
                s.label.as_deref(),
                &look,
                cfg,
                limits,
                deadline,
            )?),
            _ => None,
        };
        let block = match s.kind {
            _ if inset.is_some() => TextBlock::default(),
            StateKind::State => TextBlock::layout(
                &RichText::parse(text, false),
                &ts,
                Some(if frame { 400.0 } else { 240.0 }),
            ),
            _ => TextBlock::default(),
        };
        if frame {
            let titled = s.kind == StateKind::State;
            let aside = |list: &[usize], more: f64| {
                if list.is_empty() {
                    return (0.0, 0.0);
                }
                let widest = list.iter().map(|&k| notes[k].w).fold(0.0, f64::max);
                (widest + NOTE_GAP + more, stack_of(&notes, list))
            };
            let spot = &spots[i];
            g.nodes.push(layered::Node {
                cluster: true,
                dir: s.direction.map(dir_of),
                title_w: if titled { block.width } else { 0.0 },
                title_h: if titled { block.height + 6.0 } else { 0.0 },
                aside: [
                    aside(&spot.notes_before, 0.0),
                    aside(&spot.notes_after, spot.loop_room),
                ],
                ..layered::Node::default()
            });
        } else {
            let (w, h) = match s.kind {
                _ if let Some(inset) = &inset => (inset.w, inset.h),
                StateKind::Start | StateKind::End => (2.0 * DOT + 4.0, 2.0 * DOT + 4.0),
                StateKind::Choice => (CHOICE, CHOICE),
                StateKind::Fork | StateKind::Join => {
                    if horiz {
                        (BAR.1, BAR.0)
                    } else {
                        BAR
                    }
                }
                _ => (
                    (block.width + 2.0 * PAD_X).max(50.0),
                    block.height.max(ts.size * ts.line_height) + 2.0 * PAD_Y,
                ),
            };
            let spot = &mut spots[i];
            spot.w = w;
            spot.h = h;
            // Notes stand left and right of the state, one below the other.
            let mut across = if horiz { w } else { h };
            let mut room = |list: &[usize], more: f64| {
                if list.is_empty() {
                    return 0.0;
                }
                let widest = list.iter().map(|&k| notes[k].w).fold(0.0, f64::max);
                across = across.max(stack_of(&notes, list));
                widest + NOTE_GAP + more
            };
            spot.before = room(&spot.notes_before, 0.0);
            // Loops hang after the state even where no note stands.
            spot.after = room(&spot.notes_after, spot.loop_room).max(spot.loop_room);
            if cfg.grid.is_some() {
                // What stands in one column keeps to its middle.
                spot.before = spot.before.max(spot.after);
                spot.after = spot.before;
            }
            let along = if horiz { h } else { w } + spot.before + spot.after;
            let (nw, nh) = if horiz {
                (across, along)
            } else {
                (along, across)
            };
            g.nodes.push(layered::Node {
                w: nw,
                h: nh,
                core: Some((spot.w, spot.h)),
                before: Some(spot.before),
                ..layered::Node::default()
            });
        }
        looks.push(look);
        blocks.push(block);
        insets.push(inset);
    }
    for (node, t) in g.nodes.iter_mut().zip(&tree.nodes) {
        node.parent = t.parent;
    }
    for &(ni, si, _) in &loose {
        g.nodes.push(layered::Node {
            parent: g.nodes[si].parent,
            w: notes[ni].w,
            h: notes[ni].h,
            ..layered::Node::default()
        });
    }

    for (t, b) in d.transitions.iter().zip(&labels) {
        let has = !b.is_empty();
        g.edges.push(layered::Edge {
            from: index.get(t.from.as_str()).copied().unwrap_or(usize::MAX),
            to: index.get(t.to.as_str()).copied().unwrap_or(usize::MAX),
            minlen: 1,
            weight: 1,
            label_w: if has { b.width + 8.0 } else { 0.0 },
            label_h: if has { b.height + 4.0 } else { 0.0 },
            clear: 0.0,
        });
    }
    let loose_edges_at = g.edges.len();
    for (k, &(_, si, before)) in loose.iter().enumerate() {
        let (note, state) = (n + k, si);
        let (from, to) = if before { (note, state) } else { (state, note) };
        g.edges.push(layered::Edge {
            from,
            to,
            minlen: 1,
            weight: 1,
            ..layered::Edge::default()
        });
    }
    // An arrow to a state with states inside is laid out as an arrow to one
    // of them. Without more, the others could stand anywhere along the way.
    // So every state inside that nothing inside leads to is held behind the
    // start of the arrow, and every one that leads nowhere inside before its
    // end. These helpers are laid out and never drawn.
    let ancestors = |mut i: usize| {
        let mut list = Vec::new();
        while let Some(p) = g.nodes[i].parent {
            if list.len() > n {
                break;
            }
            list.push(p);
            i = p;
        }
        list
    };
    let above: Vec<Vec<usize>> = (0..n).map(ancestors).collect();
    let within = |i: usize, frame: usize| above[i].contains(&frame);
    let mut ends: HashMap<usize, (Vec<usize>, Vec<usize>)> = HashMap::new();
    let mut helpers: Vec<layered::Edge> = Vec::new();
    for t in &d.transitions {
        let (Some(&a), Some(&b)) = (index.get(t.from.as_str()), index.get(t.to.as_str())) else {
            continue;
        };
        for (frame, other, entering) in [(b, a, true), (a, b, false)] {
            if !g.nodes[frame].cluster
                || flow.alone[frame]
                || within(other, frame)
                || other == frame
            {
                continue;
            }
            if let std::collections::hash_map::Entry::Vacant(slot) = ends.entry(frame) {
                deadline.check()?;
                let mut entered = vec![false; n];
                let mut left = vec![false; n];
                for t in &d.transitions {
                    if let (Some(&x), Some(&y)) =
                        (index.get(t.from.as_str()), index.get(t.to.as_str()))
                        && within(x, frame)
                        && within(y, frame)
                        && let (x, y) = (flow.stands_for(x, frame), flow.stands_for(y, frame))
                        && x != y
                    {
                        left[x] = true;
                        entered[y] = true;
                    }
                }
                let leaves = |flags: &[bool]| -> Vec<usize> {
                    (0..n)
                        .filter(|&i| (!g.nodes[i].cluster || flow.alone[i]) && within(i, frame))
                        .filter(|&i| flow.stands_for(i, frame) == i && !flags[i])
                        .collect()
                };
                slot.insert((leaves(&entered), leaves(&left)));
            }
            let (first, last) = &ends[&frame];
            for &leaf in if entering { first } else { last } {
                if helpers.len() >= limits.max_edges {
                    break;
                }
                let (from, to) = if entering {
                    (other, leaf)
                } else {
                    (leaf, other)
                };
                // A start or an end as the other side of the arrow is a leaf.
                if g.nodes[other].cluster && !flow.alone[other] {
                    continue;
                }
                helpers.push(layered::Edge {
                    from,
                    to,
                    minlen: 1,
                    weight: 1,
                    ..layered::Edge::default()
                });
            }
        }
    }
    helpers.sort_by_key(|e| (e.from, e.to));
    helpers.dedup_by_key(|e| (e.from, e.to));
    // They only help to find layers; on a grid every place is given.
    if cfg.grid.is_none() {
        g.edges.extend(helpers);
    }
    let placed = cfg.place(&g, &[&index], deadline)?;

    // Where each state itself lies inside the room it was given.
    let rect_of = |i: usize| -> Rect {
        let (r, spot) = (placed.nodes[i], &spots[i]);
        if g.nodes[i].cluster {
            return r;
        }
        let c = r.center();
        if sideways(i) {
            Rect::new(c.x - spot.w / 2.0, r.y + spot.before, spot.w, spot.h)
        } else {
            Rect::new(r.x + spot.before, c.y - spot.h / 2.0, spot.w, spot.h)
        }
    };

    let mut out: Vec<Item> = Vec::new();
    // Frames lie behind everything, outer ones first.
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
    let mut frames: Vec<usize> = (0..n).filter(|&i| g.nodes[i].cluster).collect();
    frames.sort_by_key(|&i| depth_of(i));
    for i in frames {
        let s = &d.states[i];
        let r = placed.nodes[i];
        let look = &looks[i];
        let mut items = Vec::new();
        if s.kind == StateKind::Region {
            // A part of a state: a dashed frame without a name.
            let mut stroke = Stroke::new(theme.node_border, 1.0);
            stroke.dash = vec![4.0, 4.0];
            items.push(Item::Shape(Shape::rect(r, 4.0, None, Some(stroke))));
        } else {
            let own_fill = s.style.fill.is_some() || !s.classes.is_empty();
            items.push(Item::Shape(Shape::rect(
                r,
                5.0,
                if own_fill {
                    look.fill
                } else {
                    Some(theme.background)
                },
                look.stroke.clone(),
            )));
            // The name stands in a band at the top.
            let band = blocks[i].height + 10.0;
            if !own_fill {
                items.push(Item::Shape(Shape::rect(
                    Rect::new(r.x, r.y, r.w, band.min(r.h)),
                    5.0,
                    look.fill,
                    look.stroke.clone(),
                )));
            } else if let Some(stroke) = &look.stroke {
                items.push(Item::Shape(Shape::line(
                    Point::new(r.x, r.y + band),
                    Point::new(r.right(), r.y + band),
                    stroke.clone(),
                )));
            }
            let (w, h) = (blocks[i].width, blocks[i].height);
            let ground = look.fill.unwrap_or(theme.background);
            frame_title(
                &placed,
                &g,
                i,
                (w, h),
                r.y + 5.0,
                ground,
                &mut items,
                &mut label_items,
                |x, out| blocks[i].draw_centered(out, Point::new(x, r.y + band / 2.0)),
            );
        }
        out.push(Item::Group(Group {
            role: Role::Cluster,
            id: Some(s.id.clone()),
            items,
            ..Group::default()
        }));
    }

    // The outline of every state, to cut the arrows at.
    let hulls: Vec<Vec<Point>> = (0..n)
        .map(|i| {
            let r = rect_of(i);
            match d.states[i].kind {
                StateKind::Start | StateKind::End => {
                    ellipse_points(r.center(), DOT + 1.0, DOT + 1.0)
                }
                StateKind::Choice => vec![
                    Point::new(r.center().x, r.y),
                    Point::new(r.right(), r.center().y),
                    Point::new(r.center().x, r.bottom()),
                    Point::new(r.x, r.center().y),
                ],
                _ => rect_points(&r),
            }
        })
        .collect();

    for (ti, t) in d.transitions.iter().enumerate() {
        let route = &placed.edges[ti];
        let (Some(&a), Some(&b)) = (index.get(t.from.as_str()), index.get(t.to.as_str())) else {
            continue;
        };
        if route.points.len() < 2 {
            continue;
        }
        let stroke = Stroke::new(theme.line, 1.4);
        let mut pts = route.points.clone();
        if a != b {
            clip_start(&mut pts, &hulls[a]);
            clip_end(&mut pts, &hulls[b]);
        } else {
            pts.remove(0);
            pts.pop();
        }
        if pts.len() < 2 {
            continue;
        }
        let label_at = route
            .label
            .map(|at| if a == b { at } else { still_on(&pts, at) });
        let tip = pts[pts.len() - 1];
        let dir = shorten_end(&mut pts, 7.0);
        let items = vec![
            Item::Shape(Shape::new(
                line_path(&pts, cfg.line_curve()),
                None,
                Some(stroke),
            )),
            arrow_head(tip, dir, 9.0, 4.5, theme.line),
        ];
        out.push(Item::Group(Group {
            role: Role::Edge,
            from: Some(t.from.clone()),
            to: Some(t.to.clone()),
            items,
            ..Group::default()
        }));
        if let (Some(at), false) = (label_at, labels[ti].is_empty()) {
            let b = &labels[ti];
            let mut items = vec![Item::Shape(Shape::rect(
                Rect::centered(at, b.width + 8.0, b.height),
                0.0,
                Some(theme.label_ground()),
                None,
            ))];
            b.draw_centered(&mut items, at);
            label_items.push(Item::Group(Group {
                role: Role::EdgeLabel,
                from: Some(t.from.clone()),
                to: Some(t.to.clone()),
                items,
                ..Group::default()
            }));
        }
    }
    out.extend(label_items);

    // How far the loops of each state reach from its middle along the rank.
    let mut loop_reach = vec![0.0f64; n];
    for (ti, t) in d.transitions.iter().enumerate() {
        if t.from == t.to
            && let Some(&i) = index.get(t.from.as_str())
        {
            let c = rect_of(i).center();
            let horiz = sideways(i);
            for p in &placed.edges[ti].points {
                let away = if horiz { p.x - c.x } else { p.y - c.y };
                loop_reach[i] = loop_reach[i].max(away.abs());
            }
        }
    }
    let note_box = |ni: usize, r: Rect, tie: Option<Geom>, out: &mut Vec<Item>| {
        let mut items = Vec::new();
        if let Some(tie) = tie {
            let mut stroke = Stroke::new(theme.line, 1.0);
            stroke.dash = vec![3.0, 3.0];
            items.push(Item::Shape(Shape::new(tie, None, Some(stroke))));
        }
        items.push(Item::Shape(Shape::rect(
            r,
            0.0,
            Some(theme.note_bkg),
            Some(Stroke::new(theme.note_border, 1.0)),
        )));
        notes[ni].block.draw_centered(&mut items, r.center());
        out.push(Item::Group(Group {
            role: Role::Note,
            to: Some(d.notes[ni].target.clone()),
            items,
            ..Group::default()
        }));
    };

    for (i, s) in d.states.iter().enumerate() {
        let r = rect_of(i);
        let c = r.center();
        let look = &looks[i];
        let mut items = Vec::new();
        match s.kind {
            _ if g.nodes[i].cluster => {}
            StateKind::Start => items.push(Item::Shape(Shape::new(
                Geom::Ellipse {
                    center: c,
                    rx: DOT,
                    ry: DOT,
                },
                Some(theme.line),
                None,
            ))),
            StateKind::End => {
                items.push(Item::Shape(Shape::new(
                    Geom::Ellipse {
                        center: c,
                        rx: DOT + 1.0,
                        ry: DOT + 1.0,
                    },
                    Some(theme.background),
                    Some(Stroke::new(theme.line, 1.2)),
                )));
                items.push(Item::Shape(Shape::new(
                    Geom::Ellipse {
                        center: c,
                        rx: DOT - 3.0,
                        ry: DOT - 3.0,
                    },
                    Some(theme.line),
                    None,
                )));
            }
            StateKind::Choice => items.push(look.shape(polygon(hulls[i].clone()))),
            StateKind::Fork | StateKind::Join => {
                items.push(Item::Shape(Shape::rect(r, 2.0, Some(theme.line), None)))
            }
            _ if let Some(inset) = &mut insets[i] => inset.draw(&r, look, cfg, &mut items),
            _ => {
                items.push(look.shape(Geom::Rect {
                    x: r.x,
                    y: r.y,
                    width: r.w,
                    height: r.h,
                    radius: 5.0,
                }));
                blocks[i].draw_centered(&mut items, c);
            }
        }
        if !g.nodes[i].cluster {
            out.push(Item::Group(Group {
                role: Role::Node,
                id: Some(s.id.clone()),
                items,
                ..Group::default()
            }));
        }

        // The notes beside it, in a row along the state.
        let spot = &spots[i];
        for (before, list) in [(true, &spot.notes_before), (false, &spot.notes_after)] {
            if list.is_empty() {
                continue;
            }
            let mut at = c.y - stack_of(&notes, list) / 2.0;
            for (j, &k) in list.iter().enumerate() {
                let (w, h) = (notes[k].w, notes[k].h);
                let x = if before {
                    r.x - NOTE_GAP - w
                } else {
                    r.right() + NOTE_GAP + spot.loop_room
                };
                let nr = Rect::new(x, at, w, h);
                at += h + NOTE_BETWEEN;
                // The dotted line from the state to the note.
                let tie = if !before && spot.loop_room > 0.0 {
                    // Around the loops: out of the state at its end, past
                    // the loops, and along the notes to this one. Notes
                    // further out take the outer way, so no two ties cross.
                    let upper = list.len().div_ceil(2);
                    let (first_half, group, t) = if j < upper {
                        (true, upper, j)
                    } else {
                        (false, list.len() - upper, list.len() - 1 - j)
                    };
                    let inner = (group - 1 - t) as f64;
                    let s = if first_half { -1.0 } else { 1.0 };
                    let half = r.h / 2.0;
                    let level = c.y + s * (loop_reach[i].max(half) + 8.0 + 5.0 * inner);
                    let leave = (r.right() - 5.0 - 5.0 * inner).max(r.x + 3.0);
                    let lane = (nr.x - 6.0 - 5.0 * t as f64).max(nr.x - NOTE_GAP + 2.0);
                    let enter = nr.center().y;
                    vec![
                        Point::new(leave, c.y + s * half),
                        Point::new(leave, level),
                        Point::new(lane, level),
                        Point::new(lane, enter),
                        Point::new(nr.x, enter),
                    ]
                } else {
                    let y = nr.center().y.clamp(r.y + 4.0, r.bottom() - 4.0);
                    let ny = nr.center().y;
                    if before {
                        vec![Point::new(r.x, y), Point::new(nr.right(), ny)]
                    } else {
                        vec![Point::new(r.right(), y), Point::new(nr.x, ny)]
                    }
                };
                note_box(k, nr, Some(Geom::Polyline { points: tie }), &mut out);
            }
        }
    }
    for (k, &(ni, si, before)) in loose.iter().enumerate() {
        let r = placed.nodes[n + k];
        // Tied to the frame by the course the layout gave the edge.
        let mut pts = placed.edges[loose_edges_at + k].points.clone();
        let mut tie = None;
        if pts.len() >= 2 {
            if before {
                pts.reverse();
            }
            // Now from the state to the note.
            clip_start(&mut pts, &rect_points(&placed.nodes[si]));
            clip_end(&mut pts, &rect_points(&r));
            if pts.len() >= 2 {
                tie = Some(line_path(&pts, cfg.line_curve()));
            }
        }
        note_box(ni, r, tie, &mut out);
    }
    Ok(out)
}
