//! Filters: shadows, blurs and changes of colour.

use super::Wrong;
use super::css;
use super::xml::{Node, Tree};
use crate::geom::Color;
use crate::limits::Deadline;
use crate::paint::{Mode, Px};

/// The most steps of one filter.
const MAX_STEPS: usize = 40;
/// The widest blur in pixels.
const MAX_BLUR: f64 = 200.0;

type Area = Vec<Px>;

/// One step: what it takes, what its result is called, and what it does.
struct Step {
    input: String,
    second: String,
    result: String,
    linear: bool,
    act: Act,
}

enum Act {
    Blur(f64, f64),
    Offset(f64, f64),
    Flood(Color),
    /// Four rows of five numbers.
    Colors(Box<[f32; 20]>),
    Merge(Vec<String>),
    Composite(Mode),
    Arithmetic([f32; 4]),
    Blend(Mode),
    Shadow(f64, f64, f64, f64, Color),
    Curves([Curve; 4]),
}

#[derive(Clone)]
enum Curve {
    Same,
    Table(Vec<f32>),
    Steps(Vec<f32>),
    Linear(f32, f32),
    Gamma(f32, f32, f32),
}

impl Curve {
    fn at(&self, v: f32) -> f32 {
        let out = match self {
            Self::Same => v,
            Self::Table(t) => match t.as_slice() {
                [] => v,
                [one] => *one,
                many => {
                    let x = v.clamp(0.0, 1.0) * (many.len() - 1) as f32;
                    let i = (x as usize).min(many.len() - 2);
                    many[i] + (many[i + 1] - many[i]) * (x - i as f32)
                }
            },
            Self::Steps(t) => {
                let i = (v.clamp(0.0, 1.0) * t.len() as f32) as usize;
                t.get(i.min(t.len().saturating_sub(1)))
                    .copied()
                    .unwrap_or(v)
            }
            Self::Linear(slope, base) => slope * v + base,
            Self::Gamma(size, power, base) => size * v.max(0.0).powf(*power) + base,
        };
        out.clamp(0.0, 1.0)
    }
}

/// A filter that was read.
pub(super) struct Filter {
    steps: Vec<Step>,
}

fn list(text: Option<&str>) -> Vec<f64> {
    text.and_then(super::numbers).unwrap_or_default()
}

/// The colour of `flood-color` and `flood-opacity`.
fn flood(node: &Node) -> Color {
    let style = node.get("style").unwrap_or_default();
    let get = |key: &str| {
        css::properties(style)
            .filter(|(k, _)| *k == key)
            .last()
            .map(|(_, v)| v)
            .or_else(|| node.get(key))
    };
    let color = get("flood-color")
        .and_then(Color::parse)
        .unwrap_or(Color::BLACK);
    let share = get("flood-opacity").map_or(1.0, super::share);
    color.with_alpha(color.alpha() * share)
}

/// The ways two pictures are mixed, by their names in CSS.
pub(super) fn blend(name: &str) -> Option<Mode> {
    Some(match name {
        "normal" => Mode::Over,
        "multiply" => Mode::Multiply,
        "screen" => Mode::Screen,
        "overlay" => Mode::Overlay,
        "darken" => Mode::Darken,
        "lighten" => Mode::Lighten,
        "color-dodge" => Mode::Dodge,
        "color-burn" => Mode::Burn,
        "hard-light" => Mode::HardLight,
        "soft-light" => Mode::SoftLight,
        "difference" => Mode::Difference,
        "exclusion" => Mode::Exclusion,
        "hue" => Mode::Hue,
        "saturation" => Mode::Saturation,
        "color" => Mode::Colour,
        "luminosity" => Mode::Luminosity,
        "plus-lighter" => Mode::Plus,
        _ => return None,
    })
}

fn color_matrix(node: &Node) -> [f32; 20] {
    let values = list(node.get("values"));
    let one = values.first().copied();
    let mut out = [0.0f32; 20];
    for i in 0..4 {
        out[i * 6] = 1.0;
    }
    let rows = |m: [[f64; 3]; 3], out: &mut [f32; 20]| {
        for (r, row) in m.iter().enumerate() {
            for (c, v) in row.iter().enumerate() {
                out[r * 5 + c] = *v as f32;
            }
        }
    };
    const LIGHT: [f64; 3] = [0.213, 0.715, 0.072];
    match node.get("type").unwrap_or("matrix") {
        "saturate" => {
            let s = one.unwrap_or(1.0);
            let m = std::array::from_fn(|r| {
                std::array::from_fn(|c| LIGHT[c] * (1.0 - s) + if r == c { s } else { 0.0 })
            });
            rows(m, &mut out);
        }
        "hueRotate" => {
            let (s, c) = one.unwrap_or(0.0).to_radians().sin_cos();
            let turn = [
                [-0.213, -0.715, 0.928],
                [0.143, 0.140, -0.283],
                [-0.787, 0.715, 0.072],
            ];
            let m = std::array::from_fn(|r| {
                std::array::from_fn(|k| {
                    let same = if r == k { 1.0 } else { 0.0 };
                    LIGHT[k] + c * (same - LIGHT[k]) + s * turn[r][k]
                })
            });
            rows(m, &mut out);
        }
        "luminanceToAlpha" => {
            out = [0.0; 20];
            for (i, v) in [0.2125, 0.7154, 0.0721].into_iter().enumerate() {
                out[15 + i] = v;
            }
        }
        _ if values.len() == 20 => {
            for (o, v) in out.iter_mut().zip(values) {
                *o = v as f32;
            }
        }
        _ => {}
    }
    out
}

impl Filter {
    /// Reads a filter. `size` is the box of what it is used on, for filters
    /// that measure by it.
    pub fn read(tree: &Tree, node: usize, size: (f64, f64)) -> Result<Self, Wrong> {
        let own = &tree.nodes[node];
        let (kx, ky) = match own.get("primitiveUnits") {
            Some("objectBoundingBox") => size,
            _ => (1.0, 1.0),
        };
        let mut steps = Vec::new();
        for i in tree.inside(node) {
            let n = &tree.nodes[i];
            let number = |key: &str, other: f64| list(n.get(key)).first().copied().unwrap_or(other);
            let pair = |key: &str| match list(n.get(key)).as_slice() {
                [x, y] => (x * kx, y * ky),
                [x] => (x * kx, x * ky),
                _ => (0.0, 0.0),
            };
            let act = match n.name.as_str() {
                "feGaussianBlur" => {
                    let (x, y) = pair("stdDeviation");
                    Act::Blur(x, y)
                }
                "feOffset" => Act::Offset(number("dx", 0.0) * kx, number("dy", 0.0) * ky),
                "feFlood" => Act::Flood(flood(n)),
                "feColorMatrix" => Act::Colors(Box::new(color_matrix(n))),
                "feMerge" => Act::Merge(
                    tree.inside(i)
                        .filter(|c| tree.nodes[*c].name == "feMergeNode")
                        .take(MAX_STEPS)
                        .map(|c| tree.nodes[c].get("in").unwrap_or_default().to_string())
                        .collect(),
                ),
                "feComposite" => match n.get("operator").unwrap_or("over") {
                    "in" => Act::Composite(Mode::In),
                    "out" => Act::Composite(Mode::Out),
                    "atop" => Act::Composite(Mode::Atop),
                    "xor" => Act::Composite(Mode::Xor),
                    "lighter" => Act::Composite(Mode::Plus),
                    "arithmetic" => {
                        Act::Arithmetic(["k1", "k2", "k3", "k4"].map(|k| number(k, 0.0) as f32))
                    }
                    _ => Act::Composite(Mode::Over),
                },
                "feBlend" => Act::Blend(n.get("mode").and_then(blend).unwrap_or(Mode::Over)),
                "feDropShadow" => {
                    let (x, y) = if n.get("stdDeviation").is_some() {
                        pair("stdDeviation")
                    } else {
                        (2.0 * kx, 2.0 * ky)
                    };
                    Act::Shadow(
                        x,
                        y,
                        number("dx", 2.0) * kx,
                        number("dy", 2.0) * ky,
                        flood(n),
                    )
                }
                "feComponentTransfer" => {
                    let mut curves = [const { Curve::Same }; 4];
                    for c in tree.inside(i) {
                        let f = &tree.nodes[c];
                        let Some(at) = ["feFuncR", "feFuncG", "feFuncB", "feFuncA"]
                            .iter()
                            .position(|name| *name == f.name)
                        else {
                            continue;
                        };
                        let number = |key: &str, other: f64| {
                            list(f.get(key)).first().copied().unwrap_or(other) as f32
                        };
                        let table = || {
                            let all = list(f.get("tableValues"));
                            all.iter().take(256).map(|v| *v as f32).collect()
                        };
                        curves[at] = match f.get("type").unwrap_or_default() {
                            "table" => Curve::Table(table()),
                            "discrete" => Curve::Steps(table()),
                            "linear" => {
                                Curve::Linear(number("slope", 1.0), number("intercept", 0.0))
                            }
                            "gamma" => Curve::Gamma(
                                number("amplitude", 1.0),
                                number("exponent", 1.0),
                                number("offset", 0.0),
                            ),
                            _ => Curve::Same,
                        };
                    }
                    Act::Curves(curves)
                }
                "title" | "desc" | "metadata" => continue,
                other => {
                    let shown: String = other.chars().take(40).collect();
                    return Err(format!("its filter uses <{shown}>, which is not drawn"));
                }
            };
            if steps.len() >= MAX_STEPS {
                return Err(format!("a filter in it has more than {MAX_STEPS} steps"));
            }
            let text = |key: &str| n.get(key).unwrap_or_default().to_string();
            let style = n.get("style").unwrap_or_default();
            let space = css::properties(style)
                .find(|(k, _)| *k == "color-interpolation-filters")
                .map(|(_, v)| v)
                .or_else(|| n.get("color-interpolation-filters"))
                .or_else(|| own.get("color-interpolation-filters"));
            steps.push(Step {
                input: text("in"),
                second: text("in2"),
                result: text("result"),
                linear: space != Some("sRGB"),
                act,
            });
        }
        Ok(Self { steps })
    }

    /// Changes what was painted. `scale` is how many pixels a unit has, and
    /// `width` the length of a row.
    pub fn run(&self, source: Area, width: usize, scale: f64, deadline: &Deadline) -> Area {
        let mut results: Vec<(String, Area)> = Vec::new();
        let mut last = source.clone();
        for step in &self.steps {
            // Whoever painted the sheet asks the clock again and says so.
            if deadline.passed() {
                break;
            }
            let get = |name: &str| -> Area {
                let mut a = match name {
                    "" => last.clone(),
                    "SourceGraphic" => source.clone(),
                    "SourceAlpha" => source.iter().map(|p| [0.0, 0.0, 0.0, p[3]]).collect(),
                    "BackgroundImage" | "BackgroundAlpha" => vec![[0.0; 4]; source.len()],
                    name => {
                        let found = results.iter().rev().find(|(n, _)| n == name);
                        found.map_or_else(|| last.clone(), |(_, a)| a.clone())
                    }
                };
                if step.linear {
                    change(&mut a, to_linear);
                }
                a
            };
            let input = get(&step.input);
            let ready = |c: Color| {
                let mut one = vec![crate::paint::px(c, 1.0)];
                if step.linear {
                    change(&mut one, to_linear);
                }
                one[0]
            };
            let mut out = match &step.act {
                Act::Blur(x, y) => blur(input, width, x * scale, y * scale),
                Act::Offset(x, y) => offset(&input, width, x * scale, y * scale),
                Act::Flood(c) => vec![ready(*c); source.len()],
                Act::Colors(m) => input.into_iter().map(|p| colored(p, m)).collect(),
                Act::Merge(names) => {
                    let mut out = vec![[0.0; 4]; source.len()];
                    for name in names {
                        mix(&mut out, &get(name), Mode::Over);
                    }
                    out
                }
                Act::Composite(mode) | Act::Blend(mode) => {
                    let mut out = get(&step.second);
                    mix(&mut out, &input, *mode);
                    out
                }
                Act::Arithmetic([a, b, c, d]) => {
                    let other = get(&step.second);
                    let each = input.iter().zip(other).map(|(p, q)| {
                        let mut out: Px = std::array::from_fn(|i| {
                            (a * p[i] * q[i] + b * p[i] + c * q[i] + d).clamp(0.0, 1.0)
                        });
                        for i in 0..3 {
                            out[i] = out[i].min(out[3]);
                        }
                        out
                    });
                    each.collect()
                }
                Act::Shadow(sx, sy, dx, dy, c) => {
                    let color = ready(*c);
                    let below = input.iter().map(|p| color.map(|v| v * p[3])).collect();
                    let below = blur(below, width, sx * scale, sy * scale);
                    let mut out = offset(&below, width, dx * scale, dy * scale);
                    mix(&mut out, &input, Mode::Over);
                    out
                }
                Act::Curves(curves) => input
                    .into_iter()
                    .map(|p| {
                        let pure = pure(p);
                        let new: Px = std::array::from_fn(|i| curves[i].at(pure[i]));
                        [new[0] * new[3], new[1] * new[3], new[2] * new[3], new[3]]
                    })
                    .collect(),
            };
            if step.linear {
                change(&mut out, to_srgb);
            }
            if !step.result.is_empty() {
                results.push((step.result.clone(), out.clone()));
            }
            last = out;
        }
        last
    }
}

fn pure(p: Px) -> Px {
    let a = p[3].max(1e-6);
    [p[0] / a, p[1] / a, p[2] / a, p[3]]
}

fn change(area: &mut Area, f: fn(f32) -> f32) {
    for p in area {
        // Black, white and clear stay.
        if p[3] <= 0.0 || p[..3] == [0.0; 3] {
            continue;
        }
        let q = pure(*p);
        for i in 0..3 {
            p[i] = f(q[i].min(1.0)) * p[3];
        }
    }
}

fn to_linear(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn to_srgb(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

fn mix(below: &mut Area, above: &Area, mode: Mode) {
    for (b, s) in below.iter_mut().zip(above) {
        *b = mode.mix(*s, *b);
    }
}

fn colored(p: Px, m: &[f32; 20]) -> Px {
    let q = pure(p);
    let new: Px = std::array::from_fn(|r| {
        let row = &m[r * 5..r * 5 + 5];
        let sum = row[0] * q[0] + row[1] * q[1] + row[2] * q[2] + row[3] * q[3] + row[4];
        sum.clamp(0.0, 1.0)
    });
    [new[0] * new[3], new[1] * new[3], new[2] * new[3], new[3]]
}

/// Moves by whole pixels and the parts between them.
fn offset(from: &Area, width: usize, dx: f64, dy: f64) -> Area {
    let (w, h) = (width as i64, (from.len() / width.max(1)) as i64);
    let (dx, dy) = (dx.clamp(-1e6, 1e6), dy.clamp(-1e6, 1e6));
    let (ix, iy) = (dx.floor(), dy.floor());
    let (fx, fy) = ((dx - ix) as f32, (dy - iy) as f32);
    let (ix, iy) = (ix as i64, iy as i64);
    let get = |x: i64, y: i64| {
        if x < 0 || y < 0 || x >= w || y >= h {
            [0.0; 4]
        } else {
            from[(y * w + x) as usize]
        }
    };
    let mut out = Vec::with_capacity(from.len());
    for y in 0..h {
        for x in 0..w {
            let (x, y) = (x - ix, y - iy);
            let four = [
                (get(x, y), (1.0 - fx) * (1.0 - fy)),
                (get(x - 1, y), fx * (1.0 - fy)),
                (get(x, y - 1), (1.0 - fx) * fy),
                (get(x - 1, y - 1), fx * fy),
            ];
            out.push(std::array::from_fn(|i| {
                four.iter().map(|(p, s)| p[i] * s).sum()
            }));
        }
    }
    out
}

/// Three averages one after the other, which is nearly a bell curve.
fn blur(mut area: Area, width: usize, x: f64, y: f64) -> Area {
    let height = area.len() / width.max(1);
    let side = |s: f64| {
        let s = if s.is_finite() {
            s.clamp(0.0, MAX_BLUR)
        } else {
            0.0
        };
        s * 3.0 * (2.0 * std::f64::consts::PI).sqrt() / 4.0
    };
    for _ in 0..3 {
        average(&mut area, 0..height, |r| r * width, 1, width, side(x));
        average(&mut area, 0..width, |c| c, width, height, side(y));
    }
    area
}

/// Makes every pixel of each line the average of those within `side` pixels,
/// the outermost two counted in part.
fn average(
    area: &mut Area,
    lines: std::ops::Range<usize>,
    start: impl Fn(usize) -> usize,
    step: usize,
    count: usize,
    side: f64,
) {
    if side <= 1.0 || count == 0 {
        return;
    }
    let reach = (side - 1.0) / 2.0;
    let whole = reach.floor() as usize;
    let part = reach - whole as f64;
    // Sums of doubles, so that nothing is left over behind a bright place.
    let mut sums: Vec<[f64; 4]> = Vec::with_capacity(count + 1);
    for line in lines {
        let from = start(line);
        sums.clear();
        let mut sum = [0.0f64; 4];
        sums.push(sum);
        for i in 0..count {
            for (s, v) in sum.iter_mut().zip(area[from + i * step]) {
                *s += f64::from(v);
            }
            sums.push(sum);
        }
        let between = |a: usize, b: usize, c: usize| sums[b.min(count)][c] - sums[a.min(count)][c];
        for i in 0..count {
            let p = &mut area[from + i * step];
            for (c, p) in p.iter_mut().enumerate() {
                let mut v = between(i.saturating_sub(whole), i + whole + 1, c);
                if i > whole {
                    v += part * between(i - whole - 1, i - whole, c);
                }
                v += part * between(i + whole + 1, i + whole + 2, c);
                *p = (v / side) as f32;
            }
        }
    }
}
