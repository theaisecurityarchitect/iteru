//! Draws sankey diagrams.

use std::collections::HashMap;

use serde_json::{Map, Value};

use super::draw::{plain_number, sum_of, tidy};
use crate::error::Result;
use crate::geom::{Color, Point, Rect};
use crate::limits::Deadline;
use crate::model::Sankey;
use crate::scene::{Anchor, Group, Item, PathBuilder, Role, Shape};
use crate::text::{RichText, TextBlock, TextStyle};
use crate::theme::{Config, flag, num};

/// A thing flows start or end at.
struct Node {
    name: String,
    /// The column, from the left.
    column: usize,
    /// The larger of what flows in and what flows out.
    value: f64,
    y: f64,
    h: f64,
    /// The flows out of and into the thing, as places in the list of flows.
    out: Vec<usize>,
    into: Vec<usize>,
}

struct Link {
    source: usize,
    target: usize,
    value: f64,
    /// Where the band leaves its source and reaches its target: the
    /// middle of its width.
    y0: f64,
    y1: f64,
}

/// Puts the things of one column under one another without overlap, as
/// near as possible to where they are: pushed down from the top, then up
/// from the bottom.
fn settle(column: &mut [usize], nodes: &mut [Node], gap: f64, height: f64) {
    column.sort_by(|a, b| nodes[*a].y.total_cmp(&nodes[*b].y));
    let mut y = 0.0;
    for &i in column.iter() {
        if nodes[i].y < y {
            nodes[i].y = y;
        }
        y = nodes[i].y + nodes[i].h + gap;
    }
    let mut y = height;
    for &i in column.iter().rev() {
        if nodes[i].y + nodes[i].h > y {
            nodes[i].y = y - nodes[i].h;
        }
        y = nodes[i].y - gap;
    }
}

/// The place of the thing with a name in the list, added if it is new.
fn place_of<'a>(
    name: &'a str,
    nodes: &mut Vec<Node>,
    place: &mut HashMap<&'a str, usize>,
) -> usize {
    let next = nodes.len();
    let i = *place.entry(name).or_insert(next);
    if i == next {
        nodes.push(Node {
            name: name.to_string(),
            column: 0,
            value: 0.0,
            y: 0.0,
            h: 0.0,
            out: Vec::new(),
            into: Vec::new(),
        });
    }
    i
}

pub(super) fn draw(
    s: &Sankey,
    cfg: &Config,
    config: &Map<String, Value>,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let settings = config.get("sankey").and_then(Value::as_object);
    let text = |key: &str| settings.and_then(|m| m.get(key)).and_then(Value::as_str);
    let width = num(settings, "width", 800.0, 100.0, 4000.0);
    let height = num(settings, "height", 500.0, 100.0, 4000.0);
    let node_w = num(settings, "nodeWidth", 12.0, 1.0, 200.0).min(width / 4.0);
    let show_values = flag(settings, "showValues", true);
    let prefix = text("prefix")
        .filter(|p| p.chars().count() <= 16)
        .unwrap_or("");
    let suffix = text("suffix")
        .filter(|p| p.chars().count() <= 16)
        .unwrap_or("");
    let alignment = text("nodeAlignment").unwrap_or("justify");
    let link_colour = text("linkColor").unwrap_or("gradient");
    let size = (theme.font_size * 0.8).min(height / 8.0).max(4.0);

    // The things, in the order they are first named.
    let mut nodes: Vec<Node> = Vec::new();
    let mut place: HashMap<&str, usize> = HashMap::new();
    let mut links: Vec<Link> = Vec::new();
    for link in &s.links {
        let (source, target) = (
            place_of(link.source.as_str(), &mut nodes, &mut place),
            place_of(link.target.as_str(), &mut nodes, &mut place),
        );
        if source == target {
            continue;
        }
        let value = if link.value.is_finite() {
            link.value.max(0.0)
        } else {
            0.0
        };
        nodes[source].out.push(links.len());
        nodes[target].into.push(links.len());
        links.push(Link {
            source,
            target,
            value,
            y0: 0.0,
            y1: 0.0,
        });
    }
    if nodes.is_empty() {
        return Ok(Vec::new());
    }
    deadline.check()?;

    // How far from a start each thing is, and how far from an end: by
    // taking the things away in the order of the flows.
    let n = nodes.len();
    let mut depth = vec![0usize; n];
    let mut waiting: Vec<usize> = nodes.iter().map(|node| node.into.len()).collect();
    let mut ready: Vec<usize> = (0..n).filter(|&i| waiting[i] == 0).collect();
    let mut order = Vec::with_capacity(n);
    while let Some(i) = ready.pop() {
        order.push(i);
        for &l in &nodes[i].out {
            let t = links[l].target;
            depth[t] = depth[t].max(depth[i] + 1);
            waiting[t] -= 1;
            if waiting[t] == 0 {
                ready.push(t);
            }
        }
    }
    // Flows in a circle are refused before; should one get here, what is
    // left stands in the first column.
    let mut above = vec![0usize; n];
    for &i in order.iter().rev() {
        for &l in &nodes[i].out {
            above[i] = above[i].max(above[links[l].target] + 1);
        }
    }
    let last = depth.iter().copied().max().unwrap_or(0);
    for i in 0..n {
        nodes[i].column = match alignment {
            "left" => depth[i],
            "right" => last - above[i].min(last),
            "center" => {
                if !nodes[i].into.is_empty() || nodes[i].out.is_empty() {
                    depth[i]
                } else {
                    // A start stands right before the first thing it feeds.
                    let first = nodes[i].out.iter().map(|&l| depth[links[l].target]).min();
                    first.unwrap_or(1).saturating_sub(1)
                }
            }
            // An end stands in the last column.
            _ if nodes[i].out.is_empty() => last,
            _ => depth[i],
        };
        let sum = |list: &[usize]| sum_of(list.iter().map(|&l| links[l].value));
        nodes[i].value = sum(&nodes[i].out).max(sum(&nodes[i].into));
    }
    let mut columns: Vec<Vec<usize>> = vec![Vec::new(); last + 1];
    for i in 0..n {
        columns[nodes[i].column].push(i);
    }

    // One scale for all columns: the fullest column fills the height.
    let tallest = columns.iter().map(Vec::len).max().unwrap_or(1);
    let wanted = num(
        settings,
        "nodePadding",
        if show_values { 22.0 } else { 10.0 },
        0.0,
        200.0,
    );
    let gap = wanted.min(height / 2.0 / tallest.max(2).saturating_sub(1) as f64);
    // No bar is thinner than this, so that small amounts can be seen.
    let thinnest = (height / 4.0 / tallest.max(1) as f64).min(1.0);
    // Bars at that size take room from the others, which may push more of
    // them down to it: again until nothing changes.
    let mut scale = f64::INFINITY;
    for _ in 0..50 {
        deadline.check()?;
        let mut next = f64::INFINITY;
        for column in &columns {
            let thin = |&&i: &&usize| nodes[i].value * scale < thinnest;
            let few = if scale.is_finite() {
                column.iter().filter(thin).count()
            } else {
                0
            };
            let sum: f64 = column
                .iter()
                .filter(|i| !scale.is_finite() || !thin(i))
                .map(|&i| nodes[i].value)
                .sum();
            let room = height - gap * column.len().saturating_sub(1) as f64 - thinnest * few as f64;
            if sum > 0.0 {
                next = next.min(room / sum);
            }
        }
        if !next.is_finite() || next >= scale {
            break;
        }
        scale = next;
    }
    let scale = if scale.is_finite() { scale } else { 0.0 };
    for column in &columns {
        let used: f64 = column
            .iter()
            .map(|&i| (nodes[i].value * scale).max(thinnest))
            .sum::<f64>()
            + gap * column.len().saturating_sub(1) as f64;
        let mut y = ((height - used) / 2.0).max(0.0);
        for &i in column {
            nodes[i].h = (nodes[i].value * scale).max(thinnest);
            nodes[i].y = y;
            y += nodes[i].h + gap;
        }
    }

    // Move every thing towards the things it is joined with, a little less
    // each time, from the right to the left and back.
    let rounds = 24;
    for round in 0..rounds {
        deadline.check()?;
        let pull = 0.99f64.powi(round);
        for pass in 0..2 {
            let cols: Vec<usize> = if pass == 0 {
                (0..columns.len()).rev().collect()
            } else {
                (0..columns.len()).collect()
            };
            for c in cols {
                for &i in &columns[c] {
                    let list = if pass == 0 {
                        &nodes[i].out
                    } else {
                        &nodes[i].into
                    };
                    let (mut sum, mut weight) = (0.0, 0.0);
                    for &l in list {
                        let other = if pass == 0 {
                            links[l].target
                        } else {
                            links[l].source
                        };
                        sum += (nodes[other].y + nodes[other].h / 2.0) * links[l].value;
                        weight += links[l].value;
                    }
                    if weight > 0.0 {
                        let centre = nodes[i].y + nodes[i].h / 2.0;
                        nodes[i].y += (sum / weight - centre) * pull;
                    }
                }
                settle(&mut columns[c], &mut nodes, gap, height);
            }
        }
    }

    // The bands at each thing, in the order of where they come from or go
    // to, so that they do not cross where they need not.
    for i in 0..n {
        let mut out = nodes[i].out.clone();
        out.sort_by(|a, b| {
            nodes[links[*a].target]
                .y
                .total_cmp(&nodes[links[*b].target].y)
        });
        let mut y = nodes[i].y;
        for l in out {
            let w = links[l].value * scale;
            links[l].y0 = y + w / 2.0;
            y += w;
        }
        let mut into = nodes[i].into.clone();
        into.sort_by(|a, b| {
            nodes[links[*a].source]
                .y
                .total_cmp(&nodes[links[*b].source].y)
        });
        let mut y = nodes[i].y;
        for l in into {
            let w = links[l].value * scale;
            links[l].y1 = y + w / 2.0;
            y += w;
        }
    }

    let step = if last == 0 {
        0.0
    } else {
        (width - node_w) / last as f64
    };
    let x_of = |column: usize| column as f64 * step;
    let colour_of = |i: usize| theme.series_colour(i);
    let mut bands = Vec::new();
    for (k, link) in links.iter().enumerate() {
        if k % 256 == 0 {
            deadline.check()?;
        }
        let w = link.value * scale;
        if w <= 0.0 {
            continue;
        }
        let (a, b) = (colour_of(link.source), colour_of(link.target));
        let ink = match link_colour {
            "source" => a,
            "target" => b,
            "gradient" => a.mix(b, 0.5),
            other => Color::parse(other).unwrap_or_else(|| a.mix(b, 0.5)),
        };
        let (x0, x1) = (
            x_of(nodes[link.source].column) + node_w,
            x_of(nodes[link.target].column),
        );
        let mid = (x0 + x1) / 2.0;
        let mut p = PathBuilder::new();
        // A filled band, not a thick line: a pen has a largest width.
        let half = w.max(1.0) / 2.0;
        p.move_to(x0, link.y0 - half);
        p.cubic_to(mid, link.y0 - half, mid, link.y1 - half, x1, link.y1 - half);
        p.line_to(x1, link.y1 + half);
        p.cubic_to(mid, link.y1 + half, mid, link.y0 + half, x0, link.y0 + half);
        p.close();
        bands.push(Item::Group(Group {
            role: Role::Edge,
            from: Some(nodes[link.source].name.clone()),
            to: Some(nodes[link.target].name.clone()),
            items: vec![Item::Shape(Shape::new(
                p.build(),
                Some(ink.with_alpha(0.45)),
                None,
            ))],
            ..Group::default()
        }));
    }
    let mut out = bands;
    let style = TextStyle::new(size, theme.text);
    // The texts: the largest things first, and a text that would run into
    // one that is already there is left out.
    let mut by_size: Vec<usize> = (0..n).collect();
    by_size.sort_by(|a, b| nodes[*b].h.total_cmp(&nodes[*a].h));
    // The bars themselves are in the way of a text as well.
    let mut taken: Vec<Rect> = nodes
        .iter()
        .map(|node| Rect::new(x_of(node.column), node.y, node_w, node.h))
        .collect();
    let mut texts: Vec<Option<(TextBlock, Point, Anchor)>> = (0..n).map(|_| None).collect();
    // A text stays on one line as long as it is not longer than half the
    // picture.
    let room = width / 2.0;
    for (k, &i) in by_size.iter().enumerate() {
        if k % 64 == 0 {
            deadline.check()?;
        }
        let node = &nodes[i];
        let x = x_of(node.column);
        let value = format!("{prefix}{}{suffix}", plain_number(tidy(node.value)));
        // First the name with its amount, then the name alone.
        let mut wishes = Vec::new();
        if show_values {
            wishes.push(format!("{} {value}", node.name));
        }
        wishes.push(node.name.clone());
        for label in wishes {
            let block = TextBlock::layout(&RichText::plain(&label), &style, Some(room));
            let top = node.y + (node.h - block.height) / 2.0;
            // In the left half the text stands to the right of its thing.
            let (at, anchor, left) = if x < width / 2.0 {
                (
                    Point::new(x + node_w + 6.0, top),
                    Anchor::Start,
                    x + node_w + 6.0,
                )
            } else {
                (Point::new(x - 6.0, top), Anchor::End, x - 6.0 - block.width)
            };
            let area = Rect::new(left, top, block.width, block.height);
            let hit = taken.iter().any(|t| {
                area.x < t.x + t.w
                    && t.x < area.x + area.w
                    && area.y < t.y + t.h
                    && t.y < area.y + area.h
            });
            if !hit {
                taken.push(area);
                texts[i] = Some((block, at, anchor));
                break;
            }
        }
    }
    for (i, node) in nodes.iter().enumerate() {
        let x = x_of(node.column);
        let mut items = vec![Item::Shape(Shape::rect(
            Rect::new(x, node.y, node_w, node.h),
            0.0,
            Some(colour_of(i)),
            None,
        ))];
        if let Some((block, at, anchor)) = texts[i].take() {
            block.draw(&mut items, at, anchor);
        }
        out.push(Item::Group(Group {
            role: Role::Node,
            id: Some(node.name.clone()),
            items,
            ..Group::default()
        }));
    }
    Ok(out)
}
