//! Draws Venn diagrams. The circles have the areas of their sets; where they
//! stand is found by moving them step by step until each two of them overlap
//! as much as they should, starting from a ring, so that the same diagram
//! always gives the same picture.

use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap};
use std::f64::consts::{PI, TAU};

use super::draw::{Look, fitted, polygon};
use crate::error::Result;
use crate::geom::{Color, Point, Rect};
use crate::limits::Deadline;
use crate::model::{Style, Venn, VennText};
use crate::scene::{Geom, Group, Item, Role, Shape};
use crate::text::TextBlock;
use crate::theme::{Config, num};

/// The area two circles have in common when their middles are `d` apart.
fn overlap(a: f64, b: f64, d: f64) -> f64 {
    if d >= a + b {
        return 0.0;
    }
    if d <= (a - b).abs() {
        return PI * a.min(b).powi(2);
    }
    let part = |r: f64, o: f64| {
        let cos = ((d * d + r * r - o * o) / (2.0 * d * r)).clamp(-1.0, 1.0);
        let angle = 2.0 * cos.acos();
        r * r / 2.0 * (angle - angle.sin())
    };
    part(a, b) + part(b, a)
}

/// How far apart two circles stand to have an area in common.
fn distance(a: f64, b: f64, want: f64) -> f64 {
    let (mut lo, mut hi) = ((a - b).abs(), a + b);
    for _ in 0..60 {
        let mid = (lo + hi) / 2.0;
        if overlap(a, b, mid) > want {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo + hi) / 2.0
}

/// What two circles should do.
enum Wish {
    /// Stand this far apart.
    At(f64),
    /// Not touch: at least this far apart.
    Apart(f64),
}

fn arrange(r: &[f64], wish: &[(usize, usize, Wish)], deadline: &Deadline) -> Result<Vec<Point>> {
    let n = r.len();
    let ring = r.iter().sum::<f64>() / PI;
    let mut p: Vec<Point> = (0..n)
        .map(|i| {
            // The first at the top left, then clockwise.
            let start = if n == 2 { PI } else { -PI * 5.0 / 6.0 };
            let t = start + TAU * i as f64 / n as f64;
            Point::new(ring * t.cos(), ring * t.sin())
        })
        .collect();
    let rounds = 600;
    for round in 0..rounds {
        if round % 16 == 0 {
            deadline.check()?;
        }
        // Large steps first, small ones at the end.
        let rate = 0.4 * (1.0 - round as f64 / rounds as f64) + 0.05;
        for (i, j, w) in wish {
            let (a, b) = (p[*i], p[*j]);
            let d = a.dist(b);
            let miss = match w {
                Wish::At(t) => d - t,
                Wish::Apart(t) => (d - t).min(0.0),
            };
            // Two on the same spot part sideways.
            let dir = if d > 1e-9 {
                Point::new((b.x - a.x) / d, (b.y - a.y) / d)
            } else {
                Point::new(1.0, 0.0)
            };
            let by = miss * rate / 2.0;
            p[*i] = Point::new(a.x + dir.x * by, a.y + dir.y * by);
            p[*j] = Point::new(b.x - dir.x * by, b.y - dir.y * by);
        }
    }
    Ok(p)
}

/// The roomiest spot inside some circles and outside the others: its middle
/// and how far it is to the nearest line.
fn spot(c: &[Point], r: &[f64], inside: &[usize]) -> Option<(Point, f64)> {
    let first = *inside.first()?;
    // Inside all of them means inside the smallest.
    let base = inside
        .iter()
        .copied()
        .fold(first, |m, i| if r[i] < r[m] { i } else { m });
    let within: Vec<bool> = (0..c.len()).map(|i| inside.contains(&i)).collect();
    let room = |p: Point| {
        (0..c.len())
            .map(|i| {
                let d = c[i].dist(p);
                if within[i] { r[i] - d } else { d - r[i] }
            })
            .fold(f64::INFINITY, f64::min)
    };
    let mut best = (c[base], room(c[base]));
    let mut reach = r[base];
    let mut mid = c[base];
    // A raster over the circle, then finer ones around the best spot.
    for _ in 0..8 {
        for i in -12..=12 {
            for j in -12..=12 {
                let p = Point::new(
                    mid.x + reach * f64::from(i) / 12.0,
                    mid.y + reach * f64::from(j) / 12.0,
                );
                let v = room(p);
                if v > best.1 + 1e-9 {
                    best = (p, v);
                }
            }
        }
        mid = best.0;
        reach /= 5.0;
    }
    (best.1 > 0.0).then_some(best)
}

/// The outline of what circles have in common, with straight pieces so short
/// that they look round.
fn common(c: &[Point], r: &[f64], sets: &[usize]) -> Vec<Point> {
    const SIDES: usize = 180;
    let mut pts: Vec<Point> = Vec::new();
    for (k, &i) in sets.iter().enumerate() {
        let ring: Vec<Point> = (0..SIDES)
            .map(|s| {
                let t = TAU * s as f64 / SIDES as f64;
                Point::new(c[i].x + r[i] * t.cos(), c[i].y + r[i] * t.sin())
            })
            .collect();
        if k == 0 {
            pts = ring;
            continue;
        }
        // Cut off along each side of the ring.
        for s in 0..SIDES {
            let (a, b) = (ring[s], ring[(s + 1) % SIDES]);
            let side = |p: Point| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
            let mut out = Vec::with_capacity(pts.len() + 2);
            for (m, &p) in pts.iter().enumerate() {
                let q = pts[(m + 1) % pts.len()];
                let (u, v) = (side(p), side(q));
                if u >= 0.0 {
                    out.push(p);
                }
                if (u >= 0.0) != (v >= 0.0) {
                    out.push(p.lerp(q, u / (u - v)));
                }
            }
            pts = out;
            if pts.is_empty() {
                return pts;
            }
        }
    }
    pts
}

/// Writes headings and the texts below them around a spot.
fn write(
    headings: &[(&str, &Style)],
    texts: &[VennText],
    at: Point,
    room: f64,
    size: f64,
    ink: Color,
    out: &mut Vec<Item>,
) {
    let wide = (room * 1.75).max(30.0);
    let n = texts.len() + headings.len();
    let each = (room * 1.75 / n.max(1) as f64).max(8.0);
    let mut blocks = Vec::with_capacity(n);
    let mut add = |text: &str, st: &Style, size: f64, big: bool| {
        let look = Look::new(ink, ink, ink, size).with(st);
        let text = if big {
            format!("<b>{text}</b>")
        } else {
            text.to_string()
        };
        blocks.push(fitted(&text, look.size, look.text, wide, each));
    };
    for (t, st) in headings {
        add(t, st, size * 1.125, true);
    }
    for t in texts {
        add(
            t.label.as_deref().unwrap_or(&t.id),
            &t.style,
            size * 0.875,
            false,
        );
    }
    let high: f64 = blocks.iter().map(|b| b.height).sum();
    let mut y = at.y - high / 2.0;
    for b in blocks {
        b.draw_centered(out, Point::new(at.x, y + b.height / 2.0));
        y += b.height;
    }
}

/// The name of a circle too small to write it in, and a free place for it
/// beside the circle. Nothing if it can be read inside, or if there is no
/// such place.
#[allow(clippy::too_many_arguments)]
fn beside(
    (text, st): (&str, &Style),
    i: usize,
    c: &[Point],
    r: &[f64],
    room: f64,
    size: f64,
    ink: Color,
    names: &[Rect],
) -> Option<(TextBlock, Point)> {
    const LEAST: f64 = 9.0;
    let mut look = Look::new(ink, ink, ink, size).with(st);
    if st.color.is_none() {
        look.text = ink;
    }
    let text = format!("<b>{text}</b>");
    let wide = (room * 1.75).max(30.0);
    let inside = fitted(&text, look.size, look.text, wide, wide.max(8.0));
    if inside.size >= LEAST.min(look.size) {
        return None;
    }
    let b = fitted(&text, look.size, look.text, 200.0, 1000.0);
    let (w, h) = (b.width / 2.0 + 4.0, b.height / 2.0 + 2.0);
    let far = r[i] + 4.0;
    let at = [
        (far + w, 0.0),
        (-far - w, 0.0),
        (0.0, far + h),
        (0.0, -far - h),
    ]
    .into_iter()
    .map(|(x, y)| Point::new(c[i].x + x, c[i].y + y))
    .find(|p| {
        let free = |(c, r): (&Point, &f64)| {
            let x = ((c.x - p.x).abs() - w).max(0.0);
            let y = ((c.y - p.y).abs() - h).max(0.0);
            x.hypot(y) >= *r
        };
        let own = Rect::centered(*p, 2.0 * w, 2.0 * h);
        c.iter().zip(r).all(free)
            && names.iter().all(|n| {
                n.right() <= own.x
                    || own.right() <= n.x
                    || n.bottom() <= own.y
                    || own.bottom() <= n.y
            })
    })?;
    Some((b, at))
}

pub(super) fn draw(
    d: &Venn,
    cfg: &Config,
    config: &Map<String, Value>,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let theme = &cfg.theme;
    let settings = config.get("venn").and_then(Value::as_object);
    let wide = num(settings, "width", 800.0, 100.0, 4000.0);
    let high = num(settings, "height", 450.0, 100.0, 4000.0);
    let size = theme.font_size;
    let n = d.sets.len();
    if n == 0 {
        return Ok(Vec::new());
    }
    // Sizes as shares of the largest, so that huge and tiny ones are safe.
    let most = d
        .sets
        .iter()
        .map(|s| s.size.unwrap_or(10.0))
        .fold(1e-300, f64::max);
    let area = |v: f64| (v / most).clamp(1e-4, 1.0);
    let mut r: Vec<f64> = d
        .sets
        .iter()
        .map(|s| (area(s.size.unwrap_or(10.0)) / PI).sqrt())
        .collect();
    let index: HashMap<&str, usize> = d
        .sets
        .iter()
        .enumerate()
        .map(|(i, s)| (s.id.as_str(), i))
        .collect();
    let mut pairs: HashMap<(usize, usize), Option<f64>> = HashMap::new();
    let mut members = Vec::with_capacity(d.unions.len());
    for u in &d.unions {
        let mut list: Vec<usize> = u
            .sets
            .iter()
            .filter_map(|s| index.get(s.as_str()).copied())
            .collect();
        list.sort_unstable();
        list.dedup();
        // What three sets share, each two of them share too.
        for (k, &i) in list.iter().enumerate() {
            for &j in &list[k + 1..] {
                let e = pairs.entry((i, j)).or_default();
                if list.len() == 2 && u.size.is_some() {
                    *e = u.size;
                }
            }
        }
        members.push(list);
    }
    let mut wish = Vec::new();
    for i in 0..n {
        for j in i + 1..n {
            let (a, b) = (r[i], r[j]);
            let small = PI * a.min(b).powi(2);
            wish.push((
                i,
                j,
                match pairs.get(&(i, j)) {
                    Some(size) => {
                        let want = size.map_or(small * 0.25, |s| (s / most).min(small));
                        Wish::At(distance(a, b, want))
                    }
                    None => Wish::Apart((a + b) * 1.06),
                },
            ));
        }
    }
    let mut c = arrange(&r, &wish, deadline)?;
    // Brought to the size of the picture.
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for (p, r) in c.iter().zip(&r) {
        x0 = x0.min(p.x - r);
        y0 = y0.min(p.y - r);
        x1 = x1.max(p.x + r);
        y1 = y1.max(p.y + r);
    }
    let k = (wide / (x1 - x0).max(1e-9)).min(high / (y1 - y0).max(1e-9));
    for (p, r) in c.iter_mut().zip(&mut r) {
        *p = Point::new((p.x - x0) * k, (p.y - y0) * k);
        *r *= k;
    }

    let mut out = Vec::new();
    let mut words = Vec::new();
    // Names that stand beside their circles.
    let mut names: Vec<Rect> = Vec::new();
    let mut guests: BTreeMap<Vec<usize>, Vec<usize>> = BTreeMap::new();
    for (i, s) in d.sets.iter().enumerate() {
        let tone = theme.series_colour(i);
        let mut look = Look::new(tone.with_alpha(0.3), tone, theme.text, size);
        if let Some(st) = &mut look.stroke {
            st.thickness = 2.0;
        }
        // Text of its own colour is for the words, not for the circle.
        let look = look.with(&s.style);
        out.push(Item::Group(Group {
            role: Role::Node,
            id: Some(s.id.clone()),
            items: vec![look.shape(Geom::Ellipse {
                center: c[i],
                rx: r[i],
                ry: r[i],
            })],
            ..Group::default()
        }));
        // A set with no place of its own, for it lies inside others, shares
        // the place of all the circles around its middle.
        let Some((at, room)) = spot(&c, &r, &[i]) else {
            let around: Vec<usize> = (0..n).filter(|&j| c[j].dist(c[i]) < r[j]).collect();
            guests.entry(around).or_default().push(i);
            continue;
        };
        let mut items = Vec::new();
        let heading = (s.label.as_deref().unwrap_or(&s.id), &s.style);
        if let Some((block, at)) = beside(heading, i, &c, &r, room, size, theme.text, &names) {
            // The name is too long for the circle: it stands beside it, and
            // only what belongs to it stays inside.
            names.push(Rect::centered(at, block.width, block.height));
            block.draw_centered(&mut items, at);
            write(&[], &s.texts, c[i], room, size, theme.text, &mut items);
            words.push(Item::Group(Group {
                items,
                ..Group::default()
            }));
            continue;
        }
        write(&[heading], &s.texts, at, room, size, theme.text, &mut items);
        words.push(Item::Group(Group {
            items,
            ..Group::default()
        }));
    }
    for (u, list) in d.unions.iter().zip(&members) {
        deadline.check()?;
        let styled = u.style.fill.is_some() || u.style.stroke.is_some();
        if styled {
            let pts = common(&c, &r, list);
            if pts.len() >= 3 {
                let mut look =
                    Look::new(theme.background, theme.line, theme.text, size).with(&u.style);
                if u.style.fill.is_none() {
                    look.fill = None;
                }
                if u.style.stroke.is_none() {
                    look.stroke = None;
                }
                out.push(Item::Shape(Shape::new(
                    polygon(pts),
                    look.fill,
                    look.stroke,
                )));
            }
        }
        let with = guests.remove(list).unwrap_or_default();
        if u.label.is_none() && u.texts.is_empty() && with.is_empty() {
            continue;
        }
        // If nothing is theirs alone, anywhere in the middle of them.
        let (at, room) = spot(&c, &r, list).unwrap_or_else(|| {
            let m = list.len().max(1) as f64;
            let sum = list.iter().fold(Point::default(), |a, &i| {
                Point::new(a.x + c[i].x / m, a.y + c[i].y / m)
            });
            (sum, size * 2.0)
        });
        let mut items = Vec::new();
        let mut headings = Vec::new();
        let mut texts = Vec::new();
        for s in with.iter().map(|i| &d.sets[*i]) {
            headings.push((s.label.as_deref().unwrap_or(&s.id), &s.style));
            texts.extend(s.texts.iter().cloned());
        }
        headings.extend(u.label.as_deref().map(|l| (l, &u.style)));
        texts.extend(u.texts.iter().cloned());
        write(&headings, &texts, at, room, size, theme.text, &mut items);
        words.push(Item::Group(Group {
            role: Role::EdgeLabel,
            items,
            ..Group::default()
        }));
    }
    // Sets that lie inside others without a union that says so.
    for (around, sets) in guests {
        let (at, room) = spot(&c, &r, &around).unwrap_or((c[sets[0]], r[sets[0]] * 0.5));
        let mut items = Vec::new();
        let headings: Vec<_> = (sets.iter().map(|i| &d.sets[*i]))
            .map(|s| (s.label.as_deref().unwrap_or(&s.id), &s.style))
            .collect();
        let texts: Vec<VennText> = (sets.iter())
            .flat_map(|i| d.sets[*i].texts.iter().cloned())
            .collect();
        write(&headings, &texts, at, room, size, theme.text, &mut items);
        words.push(Item::Group(Group {
            items,
            ..Group::default()
        }));
    }
    out.extend(words);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn circles_overlap_as_much_as_they_should() {
        for want in [0.1, 0.5, 1.0, 2.0] {
            let d = distance(1.0, 1.5, want);
            assert!((overlap(1.0, 1.5, d) - want).abs() < 1e-6);
        }
        // One inside the other, and not touching.
        assert!((overlap(1.0, 3.0, 0.5) - PI).abs() < 1e-9);
        assert_eq!(overlap(1.0, 1.0, 2.5), 0.0);
    }

    #[test]
    fn what_circles_share_has_the_right_area() {
        let (c, r) = ([Point::new(0.0, 0.0), Point::new(1.2, 0.0)], [1.0, 1.0]);
        let pts = common(&c, &r, &[0, 1]);
        let area: f64 = (0..pts.len())
            .map(|i| {
                let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                a.x * b.y - b.x * a.y
            })
            .sum::<f64>()
            / 2.0;
        assert!((area - overlap(1.0, 1.0, 1.2)).abs() < 0.01);
        assert!(common(&[Point::new(0.0, 0.0), Point::new(9.0, 0.0)], &r, &[0, 1]).is_empty());
    }
}
