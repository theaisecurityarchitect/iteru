//! Icons from files: SVG drawings and packs in the format of Iconify.

use std::collections::{BTreeMap, HashMap};

use serde::Deserialize;

use super::Icon;
use super::svg::{MAX_TIME, drawing};
use crate::error::{Error, Problem, Result};
use crate::limits::Deadline;
use crate::paint::Matrix;

/// A pack of icons in the format of Iconify: `{"prefix": "logos", "icons":
/// {"rust": {"body": "<path …/>"}}, "width": 24, "height": 24}`.
#[derive(Debug, Clone, Deserialize)]
pub struct IconPack {
    prefix: String,
    icons: BTreeMap<String, Drawing>,
    #[serde(default)]
    aliases: BTreeMap<String, Alias>,
    left: Option<f64>,
    top: Option<f64>,
    width: Option<f64>,
    height: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
struct Drawing {
    body: String,
    left: Option<f64>,
    top: Option<f64>,
    width: Option<f64>,
    height: Option<f64>,
    #[serde(flatten)]
    turn: Turn,
}

#[derive(Debug, Clone, Deserialize)]
struct Alias {
    parent: String,
    left: Option<f64>,
    top: Option<f64>,
    width: Option<f64>,
    height: Option<f64>,
    #[serde(flatten)]
    turn: Turn,
}

/// How a drawing is turned over and around: first mirrored, then turned by
/// quarters with the clock.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
struct Turn {
    #[serde(default, rename = "hFlip")]
    across: bool,
    #[serde(default, rename = "vFlip")]
    down: bool,
    #[serde(default, rename = "rotate")]
    quarters: i64,
}

impl Turn {
    /// Both one after the other, as Iconify counts them.
    fn and(self, o: Self) -> Self {
        Self {
            across: self.across != o.across,
            down: self.down != o.down,
            quarters: (self.quarters.rem_euclid(4) + o.quarters.rem_euclid(4)) % 4,
        }
    }

    /// The size of a drawing once it is turned, and what leads to it.
    fn place(self, w: f64, h: f64) -> ([f64; 2], Matrix) {
        let mut m = Matrix::NONE;
        if self.across {
            m = Matrix([-1.0, 0.0, 0.0, 1.0, w, 0.0]).then(m);
        }
        if self.down {
            m = Matrix([1.0, 0.0, 0.0, -1.0, 0.0, h]).then(m);
        }
        let quarter = match self.quarters.rem_euclid(4) {
            0 => return ([w, h], m),
            1 => ([h, w], [0.0, 1.0, -1.0, 0.0, h, 0.0]),
            2 => ([w, h], [-1.0, 0.0, 0.0, -1.0, w, h]),
            _ => ([h, w], [0.0, -1.0, 1.0, 0.0, 0.0, w]),
        };
        (quarter.0, Matrix(quarter.1).then(m))
    }
}

/// What makes two names of a pack one icon: the drawing by its place in
/// memory, its area and how it is turned.
type Same = (usize, [u64; 4], (bool, bool, i64));

/// The icons made from packs in one step, so that a drawing with many names
/// is read and painted once.
#[derive(Default)]
pub(crate) struct Made(HashMap<Same, Icon>);

impl IconPack {
    /// Reads a pack from JSON.
    pub fn from_json(text: &str) -> Result<Self> {
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| {
            Error::input(
                Problem::at(
                    e.line(),
                    e.column(),
                    format!(
                        "this is no pack of icons: {}",
                        e.to_string().chars().take(200).collect::<String>()
                    ),
                )
                .hint("a pack has a \"prefix\" and \"icons\", each with a \"body\" of SVG"),
            )
        })
    }

    /// The name in front of the icons, as in `logos:rust`.
    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    /// The icon with a name such as `logos:rust`. `None` if the pack has
    /// another prefix or no such icon.
    pub fn icon(&self, name: &str) -> Option<Result<Icon>> {
        self.icon_until(name, &Deadline::start(MAX_TIME), &mut Made::default())
    }

    /// The icon with a name, as part of a step whose clock is running and
    /// which keeps what it made.
    pub(crate) fn icon_until(
        &self,
        name: &str,
        until: &Deadline,
        made: &mut Made,
    ) -> Option<Result<Icon>> {
        let key = super::bare_key(name);
        let short = key.strip_prefix(&format!("{}:", self.prefix))?;
        let mut short = short;
        let mut turn = Turn::default();
        // What an alias says wins over what it stands for.
        let mut given = [None; 4];
        for _ in 0..8 {
            if let Some(d) = self.icons.get(short) {
                let size = |own: Option<f64>, all: Option<f64>| own.or(all).unwrap_or(16.0);
                let [left, top, width, height] = given;
                let view = [
                    left.or(d.left).or(self.left).unwrap_or(0.0),
                    top.or(d.top).or(self.top).unwrap_or(0.0),
                    size(width.or(d.width), self.width),
                    size(height.or(d.height), self.height),
                ];
                let turn = turn.and(d.turn);
                let same = (
                    d.body.as_ptr() as usize,
                    view.map(f64::to_bits),
                    (turn.across, turn.down, turn.quarters),
                );
                if let Some(icon) = made.0.get(&same) {
                    return Some(Ok(icon.clone()));
                }
                #[cfg(test)]
                DRAWN.with(|n| n.set(n.get() + 1));
                let icon = drawing(
                    &d.body,
                    Some(view),
                    |w, h| turn.place(w, h),
                    &until.within(MAX_TIME),
                );
                if let Ok(icon) = &icon {
                    made.0.insert(same, icon.clone());
                }
                return Some(icon.map_err(|why| cannot(name, &why)));
            }
            let alias = self.aliases.get(short)?;
            turn = turn.and(alias.turn);
            for (held, own) in
                given
                    .iter_mut()
                    .zip([alias.left, alias.top, alias.width, alias.height])
            {
                *held = held.or(own);
            }
            short = &alias.parent;
        }
        None
    }
}

#[cfg(test)]
thread_local! {
    /// How many drawings of packs were read, for the tests.
    pub(crate) static DRAWN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn cannot(name: &str, why: &str) -> Error {
    let name: String = name.chars().take(60).collect();
    Error::input(Problem::at_path(
        "",
        format!("the icon \"{name}\" cannot be used: {why}"),
    ))
}

/// Reads an SVG file as an icon. `name` is for messages.
///
/// A drawing of plain outlines stays one and takes the colour of the text
/// where it has none of its own. One with gradients, clips, masks, filters or
/// pictures is painted, 512 pixels on its longer side. Reading and painting
/// it may take five seconds together.
pub fn from_svg(name: &str, text: &str) -> Result<Icon> {
    from_svg_until(name, text, &Deadline::start(MAX_TIME))
}

/// Reads an SVG file as an icon, as part of a step whose clock is running.
pub(crate) fn from_svg_until(name: &str, text: &str, until: &Deadline) -> Result<Icon> {
    drawing(
        text,
        None,
        |w, h| ([w, h], Matrix::NONE),
        &until.within(MAX_TIME),
    )
    .map_err(|why| cannot(name, &why))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const PACK: &str = r#"{"prefix": "p", "icons": {"a": {"body": "<path d='M0 0h9v9z'/>"}},
        "aliases": {"b": {"parent": "a"}, "c": {"parent": "b"}, "turned": {"parent": "a", "hFlip": true}}}"#;

    #[test]
    fn a_drawing_with_many_names_is_read_once_in_a_step() {
        let pack = IconPack::from_json(PACK).unwrap();
        let clock = Deadline::start(Duration::from_secs(600));
        let mut made = Made::default();
        DRAWN.set(0);
        let icons: Vec<Icon> = ["p:a", "p:b", "p:c", "P:A", "p:fa-b"]
            .iter()
            .map(|name| pack.icon_until(name, &clock, &mut made).unwrap().unwrap())
            .collect();
        assert_eq!(DRAWN.get(), 1);
        assert!(icons.iter().all(|i| *i == icons[0]));
        // Turned over it is another icon.
        let turned = pack.icon_until("p:turned", &clock, &mut made).unwrap();
        assert_ne!(turned.unwrap(), icons[0]);
        assert_eq!(DRAWN.get(), 2);
    }

    #[test]
    fn a_drawing_is_not_read_once_the_time_of_the_step_is_over() {
        let pack = IconPack::from_json(PACK).unwrap();
        let late = Deadline::start(Duration::ZERO);
        let e = pack.icon_until("p:a", &late, &mut Made::default()).unwrap();
        assert!(e.unwrap_err().to_string().contains("too long"));
        let e = from_svg_until(
            "x",
            "<svg viewBox='0 0 9 9'><path d='M0 0h9v9z'/></svg>",
            &late,
        );
        assert!(e.unwrap_err().to_string().contains("too long"));
    }

    #[test]
    fn a_part_of_a_step_has_no_more_time_than_the_step() {
        let step = Deadline::start(Duration::from_millis(1));
        std::thread::sleep(Duration::from_millis(3));
        assert!(step.within(Duration::from_secs(600)).passed());
        let step = Deadline::start(Duration::from_secs(600));
        assert!(!step.within(Duration::from_secs(600)).passed());
        std::thread::sleep(Duration::from_millis(3));
        assert!(step.within(Duration::ZERO).passed());
    }
}
