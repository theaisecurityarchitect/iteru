//! Gaps in lines where others cross them, for right-angled edges.

use crate::error::Result;
use crate::geom::Point;
use crate::limits::Deadline;
use crate::scene::{Geom, Item, Role, Seg};

/// Half the width of a gap.
const HALF: f64 = 5.0;
/// So many crossings are looked at; a drawing with more is a tangle anyway.
const MOST: usize = 4_000_000;

/// An upright piece: the edge it is of, where it stands, its top and bottom.
type Upright = (usize, f64, f64, f64);

/// Calls `f` with the number and the line of every edge, in order.
fn each_line(
    items: &mut [Item],
    in_edge: bool,
    n: &mut usize,
    f: &mut dyn FnMut(usize, &mut Vec<Seg>),
) {
    for item in items {
        match item {
            Item::Group(g) => {
                let edge = g.role == Role::Edge;
                each_line(&mut g.items, edge, n, f);
                *n += usize::from(edge);
            }
            Item::Shape(s) if in_edge && s.fill.is_none() && s.stroke.is_some() => {
                if let Geom::Path { segments } = &mut s.geom {
                    f(*n, segments);
                }
            }
            _ => {}
        }
    }
}

/// Cuts every level piece of an edge where an upright one of another edge
/// crosses it.
pub fn cut(items: &mut [Item], deadline: &Deadline) -> Result<()> {
    let mut upright: Vec<Upright> = Vec::new();
    each_line(items, false, &mut 0, &mut |n, segs| {
        let mut cur = Point::default();
        for seg in segs.iter() {
            let next = match *seg {
                Seg::Move(p) | Seg::Line(p) | Seg::Quad(_, p) | Seg::Cubic(_, _, p) => p,
                Seg::Close => cur,
            };
            if matches!(seg, Seg::Line(_)) && (cur.x - next.x).abs() < 0.01 {
                upright.push((n, cur.x, cur.y.min(next.y), cur.y.max(next.y)));
            }
            cur = next;
        }
    });
    upright.sort_by(|a, b| a.1.total_cmp(&b.1));
    deadline.check()?;
    let mut left = MOST;
    each_line(items, false, &mut 0, &mut |n, segs| {
        let mut out = Vec::with_capacity(segs.len());
        let mut cur = Point::default();
        for seg in segs.iter() {
            if let Seg::Line(p) = *seg
                && (cur.y - p.y).abs() < 0.01
            {
                let (from, to) = (cur.x.min(p.x) + 2.0 * HALF, cur.x.max(p.x) - 2.0 * HALF);
                let mut at: Vec<f64> = Vec::new();
                let start = upright.partition_point(|u| u.1 < from);
                for u in &upright[start..] {
                    left = left.saturating_sub(1);
                    if u.1 > to || left == 0 {
                        break;
                    }
                    if u.0 != n && u.2 < p.y - HALF && u.3 > p.y + HALF {
                        at.push(u.1);
                    }
                }
                let way = if cur.x <= p.x { 1.0 } else { -1.0 };
                if way < 0.0 {
                    at.reverse();
                }
                // Where the last gap ends: gaps that meet become one.
                let mut open: Option<f64> = None;
                for x in at {
                    let before = x - way * HALF;
                    if open.is_none_or(|o| (before - o) * way > 1.0) {
                        if let Some(o) = open {
                            out.push(Seg::Move(Point::new(o, p.y)));
                        }
                        out.push(Seg::Line(Point::new(before, p.y)));
                    }
                    open = Some(x + way * HALF);
                }
                if let Some(o) = open {
                    out.push(Seg::Move(Point::new(o, p.y)));
                }
            }
            out.push(*seg);
            cur = match *seg {
                Seg::Move(p) | Seg::Line(p) | Seg::Quad(_, p) | Seg::Cubic(_, _, p) => p,
                Seg::Close => cur,
            };
        }
        *segs = out;
    });
    deadline.check()
}
