//! Draws git graphs: a lane for every branch, commits as dots in the order
//! they were made.

use serde_json::{Map, Value};

use super::draw::{fill_for_text, polygon};
use crate::error::Result;
use crate::geom::{Color, Point, Rect};
use crate::gitgraph::{History, history, main_branch};
use crate::limits::Deadline;
use crate::model::{CommitType, Direction, GitGraph};
use crate::scene::{Anchor, Geom, Group, Item, PathBuilder, Role, Shape, Stroke, bounds_of};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::{Config, flag, num};

/// The radius of a commit.
const DOT: f64 = 10.0;
/// The room between two commits, and between two lanes.
const STEP: f64 = 50.0;
const LANE: f64 = 50.0;
/// The width at which a name or a tag breaks.
const WIDEST: f64 = 240.0;

/// Places a point by how far along time and across the lanes it is.
#[derive(Clone, Copy)]
struct Axes {
    direction: Direction,
}

impl Axes {
    fn at(self, along: f64, across: f64) -> Point {
        match self.direction {
            Direction::Tb => Point::new(across, along),
            Direction::Bt => Point::new(across, -along),
            _ => Point::new(along, across),
        }
    }

    fn lying(self) -> bool {
        !matches!(self.direction, Direction::Tb | Direction::Bt)
    }
}

/// A line from one commit to the next, with one rounded corner if they
/// stand on different lanes. `late` turns right before the end.
fn link(a: Point, b: Point, lying: bool, late: bool) -> Geom {
    let mut p = PathBuilder::new();
    p.move_to(a.x, a.y);
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    if dx.abs() > 0.01 && dy.abs() > 0.01 {
        // The corner: along time first, or across the lanes first.
        let corner = if lying == late {
            Point::new(b.x, a.y)
        } else {
            Point::new(a.x, b.y)
        };
        let r = 20f64.min(dx.abs() / 2.0).min(dy.abs() / 2.0);
        let (la, lb) = (a.dist(corner), corner.dist(b));
        let before = corner.lerp(a, r / la);
        let after = corner.lerp(b, r / lb);
        p.line_to(before.x, before.y);
        p.quad_to(corner.x, corner.y, after.x, after.y);
    }
    p.line_to(b.x, b.y);
    p.build()
}

/// How far along time each commit stands.
fn places(h: &History, parallel: bool) -> Vec<f64> {
    let mut at: Vec<f64> = Vec::with_capacity(h.commits.len());
    for (i, c) in h.commits.iter().enumerate() {
        at.push(if parallel {
            // Right after the latest commit it follows.
            c.parents.iter().map(|&p| at[p] + 1.0).fold(0.0, f64::max)
        } else {
            i as f64
        });
    }
    at
}

pub(super) fn draw(
    g: &GitGraph,
    cfg: &Config,
    config: &Map<String, Value>,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let settings = config.get("gitGraph").and_then(Value::as_object);
    let show_branches = flag(settings, "showBranches", true);
    let show_names = flag(settings, "showCommitLabel", true);
    let turned = flag(settings, "rotateCommitLabel", true);
    let parallel = flag(settings, "parallelCommits", false);
    let vars = config.get("themeVariables").and_then(Value::as_object);
    let name_size = num(vars, "commitLabelFontSize", 10.0, 4.0, 48.0);
    let tag_size = num(vars, "tagLabelFontSize", 10.0, 4.0, 48.0);
    let colour_var = |key: &str| {
        vars.and_then(|m| m.get(key))
            .and_then(Value::as_str)
            .and_then(Color::parse)
    };
    let (main, order) = main_branch(config);
    let h = history(g, &main, order, &mut Vec::new());
    if h.commits.is_empty() && h.branches.len() == 1 {
        return Ok(Vec::new());
    }
    let axes = Axes {
        direction: g.direction.unwrap_or(Direction::Lr),
    };
    let lying = axes.lying();

    // The lanes, and the colour of each branch.
    let lanes = h.lanes();
    let mut lane_of = vec![0usize; h.branches.len()];
    for (lane, &b) in lanes.iter().enumerate() {
        lane_of[b] = lane;
    }
    let colours: Vec<Color> = (0..h.branches.len())
        .map(|b| {
            let lane = lane_of[b];
            colour_var(&format!("git{}", lane % 8)).unwrap_or_else(|| theme.series_colour(lane))
        })
        .collect();
    // A commit in front of a lane's name or tag needs its room: where
    // lanes lie, the turned names hang below; where they stand, beside.
    let name_style = TextStyle::new(name_size, theme.text);
    let names: Vec<TextBlock> = h
        .commits
        .iter()
        .map(|c| {
            // A merge that was given no name, and a picked commit, show none.
            let text = if show_names && c.named {
                c.id.as_str()
            } else {
                ""
            };
            TextBlock::layout(&RichText::plain(text), &name_style, Some(WIDEST))
        })
        .collect();
    deadline.check()?;
    let longest = names.iter().map(|b| b.width).fold(0.0, f64::max);
    let tag_style = TextStyle::new(tag_size, theme.text);
    let tags: Vec<Option<TextBlock>> = h
        .commits
        .iter()
        .map(|c| {
            c.tag
                .as_deref()
                .filter(|t| !t.trim().is_empty())
                .map(|t| TextBlock::layout(&RichText::plain(t), &tag_style, Some(WIDEST)))
        })
        .collect();
    let tag_room = tags
        .iter()
        .flatten()
        .map(|b| if lying { b.height } else { b.width })
        .fold(0.0, f64::max);
    let tallest = names
        .iter()
        .chain(tags.iter().flatten())
        .map(|b| b.height)
        .fold(0.0, f64::max);
    let at = places(&h, parallel);
    let (below, mut step) = if lying && turned {
        // Turned by 45 degrees.
        (longest * 0.71 + tallest, STEP)
    } else if lying {
        (tallest, STEP.max(longest + 10.0))
    } else {
        (longest, STEP.max(tallest + 8.0))
    };
    if lying {
        // Two tags on one lane stand side by side.
        let mut before: Vec<Option<usize>> = vec![None; h.branches.len()];
        for (i, c) in h.commits.iter().enumerate() {
            let Some(tag) = &tags[i] else { continue };
            if let Some(j) = before[c.branch].replace(i)
                && let Some(other) = &tags[j]
            {
                let apart = (tag.width + other.width) / 2.0 + 24.0;
                step = step.max(apart / (at[i] - at[j]).max(1.0));
            }
        }
    }
    // The names of the branches need their room as well.
    let branch_style = TextStyle::new(theme.font_size * 0.875, theme.text);
    let branch_room = h
        .branches
        .iter()
        .map(|b| TextBlock::layout(&RichText::plain(&b.name), &branch_style, Some(WIDEST)))
        .map(|b| {
            if lying {
                b.height + 12.0
            } else {
                b.width + 26.0
            }
        })
        .fold(0.0, f64::max);
    deadline.check()?;
    let lane_room = LANE
        .max(DOT * 2.0 + 14.0 + below + tag_room)
        .max(branch_room);
    // The first tag keeps clear of the name of the branch.
    let lead = (0..h.commits.len())
        .filter(|&i| lying && at[i] == 0.0)
        .filter_map(|i| tags[i].as_ref())
        .map(|t| t.width / 2.0 + 14.0)
        .fold(DOT + 14.0, f64::max);
    let along = |i: usize| lead + at[i] * step;
    let across = |b: usize| lane_of[b] as f64 * lane_room;
    let end = at.iter().copied().fold(0.0, f64::max) * step + lead + DOT + 14.0;

    let mut out = Vec::new();
    // The lanes with their names.
    if show_branches {
        for &b in &lanes {
            deadline.check()?;
            let y = across(b);
            let (fill, ink) = fill_for_text(colours[b], theme.dark);
            let mut items = vec![Item::Shape(Shape::line(
                axes.at(0.0, y),
                axes.at(end, y),
                Stroke::new(theme.line.with_alpha(0.5), 1.0).dashed(&[2.0, 3.0]),
            ))];
            let mut style = branch_style;
            style.color = ink;
            let block =
                TextBlock::layout(&RichText::plain(&h.branches[b].name), &style, Some(WIDEST));
            let (w, bh) = (block.width + 18.0, block.height + 6.0);
            let c = if lying {
                Point::new(-w / 2.0 - 4.0, y)
            } else {
                let p = axes.at(-bh / 2.0 - 4.0, y);
                Point::new(p.x, p.y)
            };
            items.push(Item::Shape(Shape::rect(
                Rect::centered(c, w, bh),
                4.0,
                Some(fill),
                None,
            )));
            block.draw_centered(&mut items, c);
            out.push(Item::Group(Group {
                role: Role::Cluster,
                id: Some(h.branches[b].name.clone()),
                items,
                ..Group::default()
            }));
        }
    }

    // The lines between the commits.
    for (i, c) in h.commits.iter().enumerate() {
        if i % 64 == 0 {
            deadline.check()?;
        }
        let to = axes.at(along(i), across(c.branch));
        for (k, &p) in c.parents.iter().enumerate() {
            let parent = &h.commits[p];
            let from = axes.at(along(p), across(parent.branch));
            // A merge runs along the lane it comes from and turns at its
            // end; a new branch turns at once. The line takes the colour of
            // the lane it runs along.
            let merged = k > 0;
            let ink = colours[if merged { parent.branch } else { c.branch }];
            out.push(Item::Group(Group {
                role: Role::Edge,
                from: Some(parent.id.clone()),
                to: Some(c.id.clone()),
                items: vec![Item::Shape(Shape::new(
                    link(from, to, lying, merged),
                    None,
                    Some(Stroke::new(ink, 6.0)),
                ))],
                ..Group::default()
            }));
        }
    }

    // The commits, with their names and tags.
    let paper = theme.background;
    for (i, c) in h.commits.iter().enumerate() {
        if i % 64 == 0 {
            deadline.check()?;
        }
        let p = axes.at(along(i), across(c.branch));
        let ink = colours[c.branch];
        let dot = |r: f64, fill: Color| {
            Item::Shape(Shape::new(
                Geom::Ellipse {
                    center: p,
                    rx: r,
                    ry: r,
                },
                Some(fill),
                None,
            ))
        };
        let square = |half: f64, fill: Color| {
            Item::Shape(Shape::rect(
                Rect::centered(p, half * 2.0, half * 2.0),
                0.0,
                Some(fill),
                None,
            ))
        };
        let mut items = Vec::new();
        match c.kind {
            CommitType::Highlight => {
                items.push(square(DOT, ink));
                items.push(square(DOT * 0.6, paper));
            }
            kind => {
                items.push(dot(DOT, ink));
                if c.merge {
                    items.push(dot(DOT * 0.6, paper));
                }
                if c.cherry {
                    // Two cherries on their stalks.
                    for side in [-1.0, 1.0] {
                        let berry = Point::new(p.x + side * 3.0, p.y + 2.5);
                        items.push(Item::Shape(Shape::line(
                            berry,
                            Point::new(p.x, p.y - 5.5),
                            Stroke::new(paper, 1.0),
                        )));
                        items.push(Item::Shape(Shape::new(
                            Geom::Ellipse {
                                center: berry,
                                rx: 2.4,
                                ry: 2.4,
                            },
                            Some(paper),
                            None,
                        )));
                    }
                }
                if kind == CommitType::Reverse {
                    let mark = if c.merge { ink } else { paper };
                    for side in [-1.0, 1.0] {
                        items.push(Item::Shape(Shape::line(
                            Point::new(p.x - 5.0 * side, p.y - 5.0),
                            Point::new(p.x + 5.0 * side, p.y + 5.0),
                            Stroke::new(mark, 2.5),
                        )));
                    }
                }
            }
        }
        // The name under the commit, or beside it where time runs down.
        let name = &names[i];
        if !name.is_empty() && name.width > 0.0 {
            let mut texts = Vec::new();
            if lying && turned {
                let anchor = Point::new(p.x - 4.0, p.y + DOT + 1.0);
                name.draw(&mut texts, anchor, Anchor::End);
                for t in &mut texts {
                    if let Item::Text(t) = t {
                        t.rotate = -45.0;
                    }
                }
            } else if lying {
                name.draw(&mut texts, Point::new(p.x, p.y + DOT + 3.0), Anchor::Middle);
            } else {
                name.draw(
                    &mut texts,
                    Point::new(p.x - DOT - 5.0, p.y - name.height / 2.0),
                    Anchor::End,
                );
            }
            // A pale ground, so that a line behind does not cross the name.
            if let Some(b) = bounds_of(&texts).filter(|_| !(lying && turned)) {
                items.push(Item::Shape(Shape::rect(
                    b.grow(1.0),
                    0.0,
                    Some(paper.with_alpha(0.8)),
                    None,
                )));
            }
            items.append(&mut texts);
        }
        if let Some(tag) = &tags[i] {
            let (w, th) = (tag.width + 12.0, tag.height + 4.0);
            // Above the commit, or to its right, with a point and a hole.
            let r = if lying {
                Rect::new(p.x - w / 2.0, p.y - DOT - 4.0 - th, w, th)
            } else {
                Rect::new(p.x + DOT + 10.0, p.y - th / 2.0, w, th)
            };
            let fill = theme.tertiary;
            items.push(Item::Shape(Shape::new(
                polygon(vec![
                    Point::new(r.x - 5.0, r.y + th / 2.0),
                    Point::new(r.x, r.y),
                    Point::new(r.right(), r.y),
                    Point::new(r.right(), r.bottom()),
                    Point::new(r.x, r.bottom()),
                ]),
                Some(fill),
                Some(Stroke::new(theme.node_border, 1.0)),
            )));
            items.push(Item::Shape(Shape::new(
                Geom::Ellipse {
                    center: Point::new(r.x + 1.0, r.y + th / 2.0),
                    rx: 1.5,
                    ry: 1.5,
                },
                Some(theme.node_border),
                None,
            )));
            let mut style = tag_style;
            style.color = super::draw::ink_on(fill, theme.text);
            let text = c.tag.as_deref().unwrap_or_default();
            TextBlock::layout(&RichText::plain(text), &style, Some(WIDEST))
                .draw_centered(&mut items, Point::new(r.center().x + 2.0, r.center().y));
        }
        out.push(Item::Group(Group {
            role: Role::Node,
            id: Some(c.id.clone()),
            items,
            ..Group::default()
        }));
    }
    Ok(out)
}
