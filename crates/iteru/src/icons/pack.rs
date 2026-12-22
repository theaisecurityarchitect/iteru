//! Icons from files: SVG drawings and packs in the format of Iconify.

use std::collections::BTreeMap;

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
                return Some(
                    drawing(
                        &d.body,
                        Some(view),
                        |w, h| turn.place(w, h),
                        &Deadline::start(MAX_TIME),
                    )
                    .map_err(|why| cannot(name, &why)),
                );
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
    drawing(
        text,
        None,
        |w, h| ([w, h], Matrix::NONE),
        &Deadline::start(MAX_TIME),
    )
    .map_err(|why| cannot(name, &why))
}
