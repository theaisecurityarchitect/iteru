//! Draws sequence diagrams.
//!
//! Participants stand side by side, as far apart as the texts between them
//! need. Time runs downwards: every message, note and frame takes the room
//! it needs below the one before.

use std::collections::HashMap;

use super::draw::{Look, arrow_head, cross_head, ink_on, open_head, polygon, safe_link};
use crate::error::Result;
use crate::geom::{Color, Point, Rect};
use crate::icons::{self, Ready};
use crate::limits::Deadline;
use crate::model::{
    BlockKind, MessageHead, MessageLine, NotePosition, Participant, ParticipantKind, SeqEvent,
    Sequence,
};
use crate::scene::{Anchor, Geom, Group, Item, PathBuilder, Role, Shape, Stroke};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::Config;

/// Room between a message text and the lifelines it runs between.
const TEXT_MARGIN: f64 = 20.0;
/// How far the loop of a message to oneself reaches to the right.
const SELF_W: f64 = 40.0;
/// Room between a lifeline and a note beside it.
const NOTE_GAP: f64 = 15.0;
/// Room between a frame and what it holds.
const FRAME_PAD: f64 = 10.0;
/// The radius of the circle on a lifeline that a message can lead to.
const CENTER_R: f64 = 4.0;
/// The shortest bar of someone active that ends by itself.
const MIN_BAR: f64 = 16.0;

struct Frame {
    kind: BlockKind,
    fill: Option<Color>,
    top: f64,
    min_x: f64,
    max_x: f64,
    /// For each section: where it starts and its label.
    sections: Vec<(f64, TextBlock)>,
}

struct Walk<'a> {
    s: &'a Sequence,
    cfg: &'a Config,
    index: HashMap<&'a str, usize>,
    centers: Vec<f64>,
    widths: Vec<f64>,
    box_h: f64,
    text: TextStyle,
    cursor: f64,
    last_line: f64,
    numbering: Option<(i64, i64)>,
    /// For each participant the start heights of its open activations.
    active: Vec<Vec<f64>>,
    pending_create: Vec<bool>,
    pending_destroy: Vec<bool>,
    /// Where the lifeline of a participant starts, if it is created late.
    born: Vec<Option<f64>>,
    /// Where it ends, if it is destroyed.
    died: Vec<Option<f64>>,
    frames: Vec<Frame>,
    back: Vec<Item>,
    acts: Vec<Item>,
    frames_out: Vec<Item>,
    front: Vec<Item>,
    deadline: &'a Deadline,
}

fn block(text: &str, style: &TextStyle, max: Option<f64>) -> TextBlock {
    TextBlock::layout(&RichText::parse(text, false), style, max)
}

/// What is special about the ends of a message.
#[derive(Clone, Copy)]
struct Ends {
    head: MessageHead,
    both: bool,
    reversed: bool,
    from_center: bool,
    to_center: bool,
    /// Whether a bar starts at the receiver right after the message.
    met_by_bar: bool,
}

impl Walk<'_> {
    fn touch(&mut self, x0: f64, x1: f64) {
        if let Some(f) = self.frames.last_mut() {
            f.min_x = f.min_x.min(x0);
            f.max_x = f.max_x.max(x1);
        }
    }

    fn wrap(&self) -> Option<f64> {
        self.cfg
            .wrap
            .then_some(self.cfg.actor_width + self.cfg.actor_margin - 20.0)
    }

    /// The side of the lifeline, or of the activation on it, that faces `toward`.
    fn edge_x(&self, i: usize, toward: f64) -> f64 {
        let c = self.centers[i];
        let level = self.active[i].len();
        if level == 0 {
            return c;
        }
        let half = self.cfg.activation_width / 2.0;
        if toward >= c {
            c + half + (level as f64 - 1.0) * half
        } else {
            c - half
        }
    }

    fn end_activation(&mut self, i: usize, y: f64) {
        if let Some(start) = self.active[i].pop() {
            let level = self.active[i].len() as f64;
            let w = self.cfg.activation_width;
            let r = Rect::new(
                self.centers[i] - w / 2.0 + level * w / 2.0,
                start,
                w,
                (y - start).max(4.0),
            );
            self.acts.push(Item::Shape(Shape::rect(
                r,
                0.0,
                Some(self.cfg.theme.activation_bkg),
                Some(Stroke::new(self.cfg.theme.activation_border, 1.0)),
            )));
        }
    }

    fn head(&mut self, head: MessageHead, tip: Point, dir: f64, stroke: &Stroke) {
        let d = Point::new(dir, 0.0);
        match head {
            MessageHead::None => {}
            MessageHead::Arrow => self.front.push(arrow_head(tip, d, 10.0, 5.0, stroke.paint)),
            MessageHead::Open => self.front.push(open_head(
                tip,
                d,
                10.0,
                5.0,
                Stroke::new(stroke.paint, stroke.thickness),
            )),
            MessageHead::Cross => {
                let c = Point::new(tip.x - dir * 6.0, tip.y);
                self.front.push(cross_head(
                    c,
                    d,
                    6.0,
                    Stroke::new(stroke.paint, stroke.thickness + 0.5),
                ));
            }
            MessageHead::HalfTop | MessageHead::HalfBottom => {
                let up = if head == MessageHead::HalfTop {
                    -1.0
                } else {
                    1.0
                };
                // It shares the line as its lower or upper side.
                let y = tip.y - up * stroke.thickness / 2.0;
                let back = tip.x - dir * 11.0;
                self.front.push(Item::Shape(Shape::new(
                    polygon(vec![
                        Point::new(tip.x, y),
                        Point::new(back, y),
                        Point::new(back, y + up * 7.0),
                    ]),
                    Some(stroke.paint),
                    None,
                )));
            }
            MessageHead::StickTop | MessageHead::StickBottom => {
                let up = if head == MessageHead::StickTop {
                    -1.0
                } else {
                    1.0
                };
                self.front.push(Item::Shape(Shape::line(
                    tip,
                    Point::new(tip.x - dir * 10.0, tip.y + up * 7.0),
                    Stroke::new(stroke.paint, stroke.thickness),
                )));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn message(
        &mut self,
        from: &str,
        to: &str,
        text: &str,
        line: MessageLine,
        ends: Ends,
        activate: bool,
        deactivate: bool,
    ) {
        let (Some(&a), Some(&b)) = (self.index.get(from), self.index.get(to)) else {
            return;
        };
        let Ends { head, both, .. } = ends;
        let theme = &self.cfg.theme;
        let mut ts = self.text;
        ts.color = theme.signal_text;
        let tb = block(text, &ts, self.wrap());
        let mut stroke = Stroke::new(theme.signal, 1.5);
        if line == MessageLine::Dotted {
            stroke.dash = vec![3.0, 3.0];
        }
        let number = self.numbering.map(|(n, _)| n);
        if let Some((n, step)) = &mut self.numbering {
            *n = n.saturating_add(*step);
        }
        let text_top = self.cursor + 10.0;
        let line_y;
        if a == b {
            // A loop to the right and back.
            let x = self.edge_x(a, f64::INFINITY);
            let top = text_top + tb.height + 4.0;
            let bottom = top + 20.0;
            line_y = bottom;
            let mut pb = PathBuilder::new();
            pb.move_to(x, top).cubic_to(
                x + SELF_W * 1.5,
                top - 6.0,
                x + SELF_W * 1.5,
                bottom + 6.0,
                x + 1.0,
                bottom,
            );
            self.front.push(Item::Shape(Shape::new(
                pb.build(),
                None,
                Some(stroke.clone()),
            )));
            let tip = if ends.reversed { top } else { bottom };
            self.head(head, Point::new(x, tip), -1.0, &stroke);
            if both {
                self.head(head, Point::new(x, top), -1.0, &stroke);
            }
            for (at, y) in [(ends.from_center, top), (ends.to_center, bottom)] {
                if at {
                    self.center(Point::new(self.centers[a], y), &stroke);
                }
            }
            tb.draw(
                &mut self.front,
                Point::new(x + 8.0, text_top),
                Anchor::Start,
            );
            self.touch(
                self.centers[a] - 10.0,
                x + (SELF_W * 1.2).max(tb.width + 8.0),
            );
            self.number(number, Point::new(x, top));
        } else {
            line_y = text_top + tb.height + 4.0;
            // A participant that comes into being here gets its box at this
            // height, and the message ends at the box.
            // One that becomes active with it is met at the side of its bar.
            if activate || ends.met_by_bar {
                self.active[b].push(line_y);
            }
            let mut x_to = self.edge_x(b, self.centers[a]);
            if activate || ends.met_by_bar {
                self.active[b].pop();
            }
            let dir = if self.centers[b] > self.centers[a] {
                1.0
            } else {
                -1.0
            };
            if self.pending_create[b] {
                self.pending_create[b] = false;
                self.born[b] = Some(line_y - self.box_h / 2.0);
                x_to = self.centers[b] - dir * self.widths[b] / 2.0;
                let half = self.widths[b] / 2.0;
                self.touch(self.centers[b] - half, self.centers[b] + half);
            }
            let mut x_from = self.edge_x(a, self.centers[b]);
            if ends.from_center {
                x_from = self.centers[a] + dir * CENTER_R;
            }
            if ends.to_center {
                x_to = self.centers[b] - dir * CENTER_R;
            }
            let gap = match head {
                MessageHead::Arrow => 6.0,
                MessageHead::HalfTop | MessageHead::HalfBottom => 2.0,
                _ => 0.0,
            };
            let gap_to = if ends.reversed { 0.0 } else { gap };
            let gap_from = if both || ends.reversed { gap } else { 0.0 };
            self.front.push(Item::Shape(Shape::line(
                Point::new(x_from + dir * gap_from, line_y),
                Point::new(x_to - dir * gap_to, line_y),
                stroke.clone(),
            )));
            if !ends.reversed {
                self.head(head, Point::new(x_to, line_y), dir, &stroke);
            }
            if both || ends.reversed {
                self.head(head, Point::new(x_from, line_y), -dir, &stroke);
            }
            for (at, i) in [(ends.from_center, a), (ends.to_center, b)] {
                if at {
                    self.center(Point::new(self.centers[i], line_y), &stroke);
                }
            }
            let mid = (x_from + x_to) / 2.0;
            tb.draw(&mut self.front, Point::new(mid, text_top), Anchor::Middle);
            self.touch(
                x_from.min(x_to).min(mid - tb.width / 2.0),
                x_from.max(x_to).max(mid + tb.width / 2.0),
            );
            // The bars on the lifelines stand clear of the frame around them.
            for i in [a, b] {
                let w = self.cfg.activation_width;
                self.touch(self.centers[i] - w, self.centers[i] + w);
            }
            // The circle at the start stays in sight beside the number.
            let aside = if ends.from_center { dir * 13.0 } else { 0.0 };
            self.number(number, Point::new(x_from + aside, line_y));
        }
        self.last_line = line_y;
        self.cursor = line_y + 10.0;
        if let Some(top) = self.born[b] {
            // Leave room for the box that was just placed.
            if (top + self.box_h / 2.0 - line_y).abs() < 0.01 {
                self.cursor = self.cursor.max(top + self.box_h + 10.0);
            }
        }
        for i in [a, b] {
            if self.pending_destroy[i] {
                self.pending_destroy[i] = false;
                while !self.active[i].is_empty() {
                    self.end_activation(i, line_y);
                }
                self.died[i] = Some(line_y);
            }
        }
        if activate {
            self.active[b].push(line_y);
        }
        if deactivate {
            self.end_activation(a, line_y);
        }
    }

    /// The circle on a lifeline that a message starts or ends at.
    fn center(&mut self, at: Point, stroke: &Stroke) {
        self.front.push(Item::Shape(Shape::new(
            Geom::Ellipse {
                center: at,
                rx: CENTER_R,
                ry: CENTER_R,
            },
            Some(self.cfg.theme.background),
            Some(Stroke::new(stroke.paint, 1.5)),
        )));
    }

    fn number(&mut self, number: Option<i64>, at: Point) {
        let Some(n) = number else { return };
        let theme = &self.cfg.theme;
        let style = TextStyle::new(self.text.size * 0.75, theme.sequence_number).bold();
        let tb = TextBlock::simple(&n.to_string(), &style);
        let r = (tb.width / 2.0 + 4.0).max(9.0);
        self.front.push(Item::Shape(Shape::new(
            Geom::Ellipse {
                center: at,
                rx: r,
                ry: r,
            },
            Some(theme.signal),
            None,
        )));
        tb.draw_centered(&mut self.front, at);
    }

    fn note(&mut self, position: NotePosition, who: &[String], text: &str, markdown: bool) {
        let ids: Vec<usize> = who
            .iter()
            .filter_map(|w| self.index.get(w.as_str()).copied())
            .collect();
        let Some(&first) = ids.first() else { return };
        let theme = &self.cfg.theme;
        let mut ts = self.text;
        ts.color = theme.note_text;
        let m = self.cfg.note_margin;
        let widest = Some(self.cfg.actor_width.max(250.0));
        let tb = TextBlock::layout(&RichText::parse(text, markdown), &ts, widest);
        let w = tb.width + 2.0 * m;
        let h = tb.height + 2.0 * m;
        let y = self.cursor + 10.0;
        let x = match position {
            NotePosition::RightOf => self.centers[first] + NOTE_GAP,
            NotePosition::LeftOf => self.centers[first] - NOTE_GAP - w,
            NotePosition::Over => {
                let lo = ids
                    .iter()
                    .map(|i| self.centers[*i])
                    .fold(f64::INFINITY, f64::min);
                let hi = ids
                    .iter()
                    .map(|i| self.centers[*i])
                    .fold(f64::NEG_INFINITY, f64::max);
                let span = (hi - lo + 2.0 * NOTE_GAP).max(w);
                let x = (lo + hi) / 2.0 - span / 2.0;
                let r = Rect::new(x, y, span, h);
                self.note_box(r, &tb);
                self.cursor = y + h;
                return;
            }
        };
        self.note_box(Rect::new(x, y, w, h), &tb);
        self.cursor = y + h;
    }

    fn note_box(&mut self, r: Rect, tb: &TextBlock) {
        let theme = &self.cfg.theme;
        let mut items = vec![Item::Shape(Shape::rect(
            r,
            0.0,
            Some(theme.note_bkg),
            Some(Stroke::new(theme.note_border, 1.0)),
        ))];
        tb.draw_centered(&mut items, r.center());
        self.front.push(Item::Group(Group {
            role: Role::Note,
            items,
            ..Group::default()
        }));
        self.touch(r.x, r.right());
    }

    fn open_frame(&mut self, kind: BlockKind, fill: Option<Color>, label: &str) {
        self.cursor += 10.0;
        let top = self.cursor;
        let lb = self.section_label(label);
        self.frames.push(Frame {
            kind,
            fill,
            top,
            min_x: f64::INFINITY,
            max_x: f64::NEG_INFINITY,
            sections: vec![(top, lb)],
        });
        if kind != BlockKind::Rect {
            // Room for the tab with the kind and the label beside it.
            self.cursor +=
                20.0_f64.max(self.frames.last().map_or(0.0, |f| f.sections[0].1.height)) + 4.0;
        }
    }

    fn section_label(&self, label: &str) -> TextBlock {
        if label.trim().is_empty() {
            return TextBlock::default();
        }
        let mut ts = self.text;
        ts.color = self.cfg.theme.loop_text;
        block(&format!("[{}]", label.trim()), &ts, Some(400.0))
    }

    fn next_section(&mut self, label: &str) {
        self.cursor += 10.0;
        let y = self.cursor;
        let lb = self.section_label(label);
        self.cursor += lb.height.max(8.0);
        if let Some(f) = self.frames.last_mut() {
            f.sections.push((y, lb));
        }
    }

    fn close_frame(&mut self) {
        let Some(f) = self.frames.pop() else { return };
        let theme = &self.cfg.theme;
        self.cursor += 10.0;
        let bottom = self.cursor;
        let (mut x0, mut x1) = (f.min_x, f.max_x);
        if !x0.is_finite() {
            // Nothing inside: span all participants.
            x0 = self.centers.first().copied().unwrap_or(0.0);
            x1 = self.centers.last().copied().unwrap_or(100.0);
        }
        let widest = f.sections.iter().map(|s| s.1.width).fold(0.0, f64::max);
        let tab_style = TextStyle::new(self.text.size * 0.8, theme.label_text).bold();
        let tab = TextBlock::simple(f.kind.as_str(), &tab_style);
        let tab_w = tab.width + 16.0;
        x0 -= FRAME_PAD;
        x1 = (x1 + FRAME_PAD).max(x0 + tab_w + widest + 3.0 * FRAME_PAD);
        let r = Rect::new(x0, f.top, x1 - x0, bottom - f.top);
        if f.kind == BlockKind::Rect {
            let fill = f.fill.unwrap_or(theme.tertiary);
            self.back
                .push(Item::Shape(Shape::rect(r, 0.0, Some(fill), None)));
        } else {
            let line = Stroke::new(theme.label_box_border, 1.0);
            let mut items = vec![Item::Shape(Shape::rect(r, 0.0, None, Some(line.clone())))];
            // The tab: a box with its lower right corner cut off.
            let th = 20.0;
            items.push(Item::Shape(Shape::new(
                polygon(vec![
                    Point::new(x0, f.top),
                    Point::new(x0 + tab_w, f.top),
                    Point::new(x0 + tab_w, f.top + th - 7.0),
                    Point::new(x0 + tab_w - 7.0, f.top + th),
                    Point::new(x0, f.top + th),
                ]),
                Some(theme.label_box_bkg),
                Some(line.clone()),
            )));
            tab.draw_centered(&mut items, Point::new(x0 + tab_w / 2.0, f.top + th / 2.0));
            for (i, (y, lb)) in f.sections.iter().enumerate() {
                if i > 0 {
                    items.push(Item::Shape(Shape::line(
                        Point::new(x0, *y),
                        Point::new(x1, *y),
                        line.clone().dashed(&[3.0, 3.0]),
                    )));
                }
                let cx = if i == 0 {
                    (x0 + tab_w + x1) / 2.0
                } else {
                    (x0 + x1) / 2.0
                };
                lb.draw(
                    &mut items,
                    Point::new(
                        cx,
                        *y + if i == 0 {
                            (th - lb.lines.first().map_or(0.0, |l| l.height).min(th)) / 2.0
                        } else {
                            2.0
                        },
                    ),
                    Anchor::Middle,
                );
            }
            self.frames_out.push(Item::Group(Group {
                role: Role::Cluster,
                items,
                ..Group::default()
            }));
        }
        self.touch(x0, x1);
        // Who ends after the frame ends below it.
        self.last_line = bottom + 4.0;
    }

    fn events(&mut self, events: &[SeqEvent]) -> Result<()> {
        for (k, ev) in events.iter().enumerate() {
            self.deadline.check()?;
            match ev {
                SeqEvent::Message {
                    from,
                    to,
                    text,
                    line,
                    head,
                    both_ways,
                    reversed,
                    from_center,
                    to_center,
                    activate,
                    deactivate,
                } => self.message(
                    from,
                    to,
                    text,
                    *line,
                    Ends {
                        head: *head,
                        both: *both_ways,
                        reversed: *reversed,
                        from_center: *from_center,
                        to_center: *to_center,
                        met_by_bar: matches!(
                            events.get(k + 1),
                            Some(SeqEvent::Activate { participant }) if participant == to
                        ),
                    },
                    *activate,
                    *deactivate,
                ),
                SeqEvent::Note {
                    position,
                    participants,
                    text,
                    markdown,
                } => self.note(*position, participants, text, *markdown),
                SeqEvent::Activate { participant } => {
                    if let Some(&i) = self.index.get(participant.as_str()) {
                        self.active[i].push(self.last_line.max(self.cursor - 10.0));
                    }
                }
                SeqEvent::Deactivate { participant } => {
                    if let Some(&i) = self.index.get(participant.as_str()) {
                        // A bar is long enough to be seen as one.
                        let least = self.active[i].last().map_or(0.0, |s| s + MIN_BAR);
                        let y = self.last_line.max(self.cursor - 10.0).max(least);
                        self.cursor = self.cursor.max(y + 4.0);
                        // Who called stays active at least as long.
                        self.last_line = y;
                        self.end_activation(i, y);
                    }
                }
                SeqEvent::Create { participant } => {
                    if let Some(&i) = self.index.get(participant.as_str()) {
                        self.pending_create[i] = true;
                    }
                }
                SeqEvent::Destroy { participant } => {
                    if let Some(&i) = self.index.get(participant.as_str()) {
                        self.pending_destroy[i] = true;
                    }
                }
                SeqEvent::Block {
                    kind,
                    sections,
                    fill,
                } => {
                    let first = sections.first().map_or("", |s| s.label.as_str());
                    self.open_frame(*kind, *fill, first);
                    for (i, s) in sections.iter().enumerate() {
                        if i > 0 {
                            self.next_section(&s.label);
                        }
                        self.events(&s.events)?;
                    }
                    self.close_frame();
                }
                SeqEvent::Autonumber { on, start, step } => {
                    self.numbering = on.then(|| {
                        let prev = self.numbering.unwrap_or((1, 1));
                        (start.unwrap_or(prev.0), step.unwrap_or(prev.1))
                    });
                }
            }
        }
        Ok(())
    }
}

/// The symbol and label of a participant in a slot of the given box.
fn participant_items(
    kind: ParticipantKind,
    icon: Option<&Ready>,
    r: &Rect,
    label: &TextBlock,
    look: &Look,
    line: Color,
) -> Vec<Item> {
    let mut items = Vec::new();
    let c = r.center();
    let stroke = Stroke::new(line, 1.5);
    let icon_fill = look.fill;
    let under = |items: &mut Vec<Item>| {
        label.draw(
            items,
            Point::new(c.x, r.bottom() - label.height),
            Anchor::Middle,
        );
    };
    // The symbols are drawn in the room above the label.
    let ih = (r.h - label.height).max(20.0);
    let iy = r.y + ih / 2.0;
    match kind {
        ParticipantKind::Participant => {
            items.push(Item::Shape(Shape::rect(
                *r,
                3.0,
                look.fill,
                look.stroke.clone(),
            )));
            let Some(icon) = icon else {
                label.draw_centered(&mut items, c);
                return items;
            };
            let h = (r.h - label.height - 14.0).clamp(8.0, 40.0);
            let w = (h * icon.ratio()).min(r.w - 8.0);
            let top = r.y + (r.h - h - 4.0 - label.height) / 2.0;
            icon.draw(Rect::new(c.x - w / 2.0, top, w, h), look.text, &mut items);
            label.draw(&mut items, Point::new(c.x, top + h + 4.0), Anchor::Middle);
        }
        ParticipantKind::Actor => {
            let head_r = ih * 0.17;
            let top = r.y + 2.0;
            let neck = top + 2.0 * head_r;
            let hip = r.y + ih * 0.68;
            let foot = r.y + ih - 2.0;
            let arm = ih * 0.3;
            items.push(Item::Shape(Shape::new(
                Geom::Ellipse {
                    center: Point::new(c.x, top + head_r),
                    rx: head_r,
                    ry: head_r,
                },
                icon_fill,
                Some(stroke.clone()),
            )));
            let mut pb = PathBuilder::new();
            pb.move_to(c.x, neck)
                .line_to(c.x, hip)
                .move_to(c.x - arm, neck + (hip - neck) * 0.35)
                .line_to(c.x + arm, neck + (hip - neck) * 0.35)
                .move_to(c.x - arm, foot)
                .line_to(c.x, hip)
                .line_to(c.x + arm, foot);
            items.push(Item::Shape(Shape::new(pb.build(), None, Some(stroke))));
            under(&mut items);
        }
        ParticipantKind::Boundary | ParticipantKind::Control | ParticipantKind::Entity => {
            let rad = (ih / 2.0 - 3.0).max(6.0);
            items.push(Item::Shape(Shape::new(
                Geom::Ellipse {
                    center: Point::new(c.x, iy),
                    rx: rad,
                    ry: rad,
                },
                icon_fill,
                Some(stroke.clone()),
            )));
            let mut pb = PathBuilder::new();
            match kind {
                ParticipantKind::Boundary => {
                    pb.move_to(c.x - rad, iy)
                        .line_to(c.x - rad - 10.0, iy)
                        .move_to(c.x - rad - 10.0, iy - rad)
                        .line_to(c.x - rad - 10.0, iy + rad);
                }
                ParticipantKind::Control => {
                    pb.move_to(c.x + 5.0, iy - rad - 5.0)
                        .line_to(c.x - 1.0, iy - rad)
                        .line_to(c.x + 5.0, iy - rad + 5.0);
                }
                _ => {
                    pb.move_to(c.x - rad, iy + rad + 1.5)
                        .line_to(c.x + rad, iy + rad + 1.5);
                }
            }
            items.push(Item::Shape(Shape::new(pb.build(), None, Some(stroke))));
            under(&mut items);
        }
        ParticipantKind::Database => {
            let w = (ih * 0.9).max(24.0);
            let ry = 5.0;
            let (x0, x1) = (c.x - w / 2.0, c.x + w / 2.0);
            let (top, bottom) = (r.y + 2.0 + ry, r.y + ih - 2.0 - ry);
            let mut pb = PathBuilder::new();
            pb.move_to(x0, top)
                .arc_to(w / 2.0, ry, false, true, x1, top)
                .line_to(x1, bottom)
                .arc_to(w / 2.0, ry, false, true, x0, bottom)
                .close();
            items.push(Item::Shape(Shape::new(
                pb.build(),
                icon_fill,
                Some(stroke.clone()),
            )));
            let mut lid = PathBuilder::new();
            lid.move_to(x0, top)
                .arc_to(w / 2.0, ry, false, false, x1, top);
            items.push(Item::Shape(Shape::new(lid.build(), None, Some(stroke))));
            under(&mut items);
        }
        ParticipantKind::Collections => {
            let back = Rect::new(r.x + 6.0, r.y, r.w - 6.0, r.h - 6.0);
            let front = Rect::new(r.x, r.y + 6.0, r.w - 6.0, r.h - 6.0);
            items.push(Item::Shape(Shape::rect(
                back,
                0.0,
                look.fill,
                look.stroke.clone(),
            )));
            items.push(Item::Shape(Shape::rect(
                front,
                0.0,
                look.fill,
                look.stroke.clone(),
            )));
            label.draw_centered(&mut items, front.center());
        }
        ParticipantKind::Queue => {
            let rx = 8.0;
            let mut pb = PathBuilder::new();
            pb.move_to(r.x + rx, r.y)
                .line_to(r.right() - rx, r.y)
                .arc_to(rx, r.h / 2.0, false, true, r.right() - rx, r.bottom())
                .line_to(r.x + rx, r.bottom())
                .arc_to(rx, r.h / 2.0, false, true, r.x + rx, r.y)
                .close();
            items.push(look.shape(pb.build()));
            let mut end = PathBuilder::new();
            end.move_to(r.right() - rx, r.y).arc_to(
                rx,
                r.h / 2.0,
                false,
                false,
                r.right() - rx,
                r.bottom(),
            );
            items.push(look.outline(end.build()));
            label.draw_centered(&mut items, c);
        }
    }
    items
}

fn collect<'a>(events: &'a [SeqEvent], out: &mut Vec<&'a SeqEvent>) {
    for e in events {
        out.push(e);
        if let SeqEvent::Block { sections, .. } = e {
            for s in sections {
                collect(&s.events, out);
            }
        }
    }
}

/// Draws a sequence diagram as items anywhere on the plane.
pub(crate) fn draw(s: &Sequence, cfg: &Config, deadline: &Deadline) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let n = s.participants.len();
    let text = TextStyle::new(theme.font_size, theme.text).growing();
    let mut actor_text = text;
    actor_text.color = theme.actor_text;
    let index: HashMap<&str, usize> = s
        .participants
        .iter()
        .enumerate()
        .map(|(i, p)| (p.id.as_str(), i))
        .collect();
    // Symbols have their text under them, boxes around it.
    let boxed = |p: &Participant| {
        matches!(
            p.kind,
            ParticipantKind::Participant | ParticipantKind::Collections | ParticipantKind::Queue
        )
    };
    let labels: Vec<TextBlock> = s
        .participants
        .iter()
        .map(|p| {
            let mut ts = actor_text;
            if let Some(fill) = p.fill.filter(|_| boxed(p)) {
                ts.color = ink_on(fill, ts.color);
            }
            block(
                p.label.as_deref().unwrap_or(&p.id),
                &ts,
                Some(cfg.actor_width.max(250.0)),
            )
        })
        .collect();
    let widths: Vec<f64> = (labels.iter().zip(&s.participants))
        .map(|(l, p)| {
            (l.width + 20.0)
                .max(cfg.actor_width)
                .max(p.width.unwrap_or(0.0))
        })
        .collect();
    let icons: Vec<Option<Ready>> = (s.participants.iter())
        .map(|p| {
            let name = p.icon.as_deref()?;
            icons::find(name).filter(|_| p.kind == ParticipantKind::Participant)
        })
        .collect();
    let tallest = labels.iter().map(|l| l.height).fold(0.0, f64::max);
    let has_symbols = icons.iter().any(Option::is_some) || !s.participants.iter().all(boxed);
    let box_h = cfg
        .actor_height
        .max(tallest + if has_symbols { 36.0 } else { 16.0 });

    // --- Across: how far apart the lifelines must be --------------------------
    let wrap = cfg
        .wrap
        .then_some(cfg.actor_width + cfg.actor_margin - 20.0);
    let mut gaps: Vec<f64> = (0..n.saturating_sub(1))
        .map(|i| (widths[i] + widths[i + 1]) / 2.0 + cfg.actor_margin)
        .collect();
    let mut far: Vec<(usize, usize, f64)> = Vec::new();
    let mut all = Vec::new();
    collect(&s.events, &mut all);
    let mut numbered = cfg.show_sequence_numbers;
    for ev in &all {
        match ev {
            SeqEvent::Autonumber { on, .. } => numbered = *on,
            SeqEvent::Message {
                from, to, text: t, ..
            } => {
                let (Some(&a), Some(&b)) = (index.get(from.as_str()), index.get(to.as_str()))
                else {
                    continue;
                };
                let tw = block(t, &text, wrap).width;
                if a == b {
                    if a + 1 < n {
                        gaps[a] = gaps[a].max(SELF_W.max(tw + 8.0) + widths[a + 1] / 2.0 + 20.0);
                    }
                } else {
                    let need = tw + 2.0 * TEXT_MARGIN + if numbered { 20.0 } else { 0.0 };
                    let (lo, hi) = (a.min(b), a.max(b));
                    if hi == lo + 1 {
                        gaps[lo] = gaps[lo].max(need);
                    } else {
                        far.push((lo, hi, need));
                    }
                }
            }
            SeqEvent::Note {
                position,
                participants,
                text: t,
                markdown,
            } => {
                let ids: Vec<usize> = participants
                    .iter()
                    .filter_map(|w| index.get(w.as_str()).copied())
                    .collect();
                let Some(&i) = ids.first() else { continue };
                let rich = RichText::parse(t, *markdown);
                let widest = Some(cfg.actor_width.max(250.0));
                let w = TextBlock::layout(&rich, &text, widest).width + 2.0 * cfg.note_margin;
                match position {
                    NotePosition::RightOf if i + 1 < n => {
                        gaps[i] = gaps[i].max(NOTE_GAP + w + widths[i + 1] / 2.0 + 10.0)
                    }
                    NotePosition::LeftOf if i > 0 => {
                        gaps[i - 1] = gaps[i - 1].max(NOTE_GAP + w + widths[i - 1] / 2.0 + 10.0)
                    }
                    NotePosition::Over if ids.len() == 1 => {
                        if i + 1 < n {
                            gaps[i] = gaps[i].max(w / 2.0 + widths[i + 1] / 2.0 + 10.0);
                        }
                        if i > 0 {
                            gaps[i - 1] = gaps[i - 1].max(w / 2.0 + widths[i - 1] / 2.0 + 10.0);
                        }
                    }
                    NotePosition::Over if ids.len() == 2 => {
                        let (lo, hi) = (ids[0].min(ids[1]), ids[0].max(ids[1]));
                        if lo != hi {
                            far.push((lo, hi, w - 2.0 * NOTE_GAP));
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    far.sort_by_key(|f| f.1 - f.0);
    for (lo, hi, need) in far {
        let have: f64 = gaps[lo..hi].iter().sum();
        if have < need {
            let add = (need - have) / (hi - lo) as f64;
            for g in &mut gaps[lo..hi] {
                *g += add;
            }
        }
    }
    let mut centers = Vec::with_capacity(n);
    let mut x = 0.0;
    for i in 0..n {
        centers.push(x);
        x += gaps.get(i).copied().unwrap_or(0.0);
    }

    // --- Down: one event after another ----------------------------------------
    let mut w = Walk {
        s,
        cfg,
        index,
        centers,
        widths,
        box_h,
        text,
        cursor: box_h + 5.0,
        last_line: box_h + 5.0,
        numbering: cfg.show_sequence_numbers.then_some((1, 1)),
        active: vec![Vec::new(); n],
        pending_create: vec![false; n],
        pending_destroy: vec![false; n],
        born: vec![None; n],
        died: vec![None; n],
        frames: Vec::new(),
        back: Vec::new(),
        acts: Vec::new(),
        frames_out: Vec::new(),
        front: Vec::new(),
        deadline,
    };
    w.events(&s.events)?;
    let end = w.cursor + 15.0;
    for i in 0..n {
        while !w.active[i].is_empty() {
            w.end_activation(i, end - 5.0);
        }
    }

    // --- Put it together -------------------------------------------------------
    let mut out: Vec<Item> = Vec::new();
    let bottom_boxes = if cfg.mirror_actors { end + box_h } else { end };
    for b in &w.s.boxes {
        let ids: Vec<usize> = b
            .participants
            .iter()
            .filter_map(|p| w.index.get(p.as_str()).copied())
            .collect();
        if ids.is_empty() {
            continue;
        }
        let x0 = ids
            .iter()
            .map(|i| w.centers[*i] - w.widths[*i] / 2.0)
            .fold(f64::INFINITY, f64::min)
            - 10.0;
        let x1 = ids
            .iter()
            .map(|i| w.centers[*i] + w.widths[*i] / 2.0)
            .fold(f64::NEG_INFINITY, f64::max)
            + 10.0;
        let title = b.label.as_deref().map(|l| {
            let fixed = TextStyle {
                grows: false,
                ..text
            };
            block(l, &fixed, Some((x1 - x0 - 10.0).max(60.0)))
        });
        let th = title.as_ref().map_or(0.0, |t| t.height + 4.0);
        let r = Rect::new(x0, -10.0 - th, x1 - x0, bottom_boxes + 20.0 + th);
        let mut items = vec![Item::Shape(Shape::rect(
            r,
            0.0,
            Some(b.fill.unwrap_or(Color::rgba(0, 0, 0, 0))).filter(|c| c.a > 0),
            Some(Stroke::new(theme.label_box_border, 1.0)),
        ))];
        if let Some(t) = &title {
            t.draw(
                &mut items,
                Point::new((x0 + x1) / 2.0, r.y + 4.0),
                Anchor::Middle,
            );
        }
        out.push(Item::Group(Group {
            role: Role::Cluster,
            items,
            ..Group::default()
        }));
    }
    out.append(&mut w.back);
    for i in 0..n {
        let top = w.born[i].map_or(box_h, |t| t + box_h);
        let bottom = w.died[i].unwrap_or(end);
        out.push(Item::Shape(Shape::line(
            Point::new(w.centers[i], top),
            Point::new(w.centers[i], bottom),
            Stroke::new(theme.actor_line, 1.0),
        )));
        if let Some(y) = w.died[i] {
            out.push(cross_head(
                Point::new(w.centers[i], y),
                Point::new(1.0, 0.0),
                11.0,
                Stroke::new(theme.signal, 2.0),
            ));
        }
    }
    out.append(&mut w.acts);
    out.append(&mut w.frames_out);
    out.append(&mut w.front);
    let look = Look::new(
        theme.actor_bkg,
        theme.actor_border,
        theme.actor_text,
        theme.font_size,
    );
    for (i, p) in s.participants.iter().enumerate() {
        let mut tops = vec![w.born[i].unwrap_or(0.0)];
        if cfg.mirror_actors && w.died[i].is_none() {
            tops.push(end);
        }
        // A picture has no menus, but a menu of one entry is a link.
        let link = p.link.as_ref().or(match &p.menu[..] {
            [one] => Some(&one.link),
            _ => None,
        });
        let mut look = look.clone();
        if let Some(fill) = p.fill {
            look.fill = Some(fill);
            look.text = ink_on(fill, look.text);
        }
        for top in tops {
            let r = Rect::new(w.centers[i] - w.widths[i] / 2.0, top, w.widths[i], box_h);
            out.push(Item::Group(Group {
                role: Role::Node,
                id: Some(p.id.clone()),
                link: safe_link(link),
                items: participant_items(
                    p.kind,
                    icons[i].as_ref(),
                    &r,
                    &labels[i],
                    &look,
                    theme.actor_border.darken(25.0),
                ),
                ..Group::default()
            }));
        }
    }
    Ok(out)
}
