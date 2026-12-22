//! Limits that keep hostile input from using up memory or time.

use std::time::{Duration, Instant};

use crate::error::{Error, Result};

/// How much a diagram may ask for. Reaching a limit is an error, not a crash.
#[derive(Debug, Clone, PartialEq)]
pub struct Limits {
    /// The largest input in bytes.
    pub max_input_bytes: usize,
    /// The most nodes, participants, entities and the like in one diagram.
    pub max_nodes: usize,
    /// The most edges, messages, relationships and the like in one diagram.
    pub max_edges: usize,
    /// The deepest nesting of subgraphs, blocks and JSON values.
    pub max_depth: usize,
    /// How deep diagrams may stand in nodes of other diagrams.
    pub max_embedded: usize,
    /// The longest single label in characters.
    pub max_label_chars: usize,
    /// The most characters of text in the whole diagram.
    pub max_text_chars: usize,
    /// The most characters of formulas in the whole diagram. Setting a formula
    /// takes far more time than setting words.
    pub max_formula_chars: usize,
    /// The most points the layout may place: nodes, the points where long
    /// edges pass a rank, and the sides of subgraphs on each rank.
    pub max_layout_points: usize,
    /// The most shapes and lines of text in the finished scene.
    pub max_scene_items: usize,
    /// The most bytes of picture files in the finished scene. A picture that is
    /// shown twice counts twice.
    pub max_picture_bytes: usize,
    /// The most pieces of outlines (lines and curves) of all icons together, as
    /// often as they are drawn.
    pub max_icon_pieces: usize,
    /// The largest width or height of the finished picture in pixels, and the
    /// largest number of pixels a PNG may have on one side after scaling.
    pub max_dimension: f64,
    /// The most pixels a PNG may have in total.
    pub max_pixels: u64,
    /// The most files a program hands over with a diagram: icons, packs of
    /// icons, pictures and fonts together.
    pub max_files: usize,
    /// The largest pack of icons or SVG drawing that is handed over, in bytes.
    pub max_icon_file_bytes: usize,
    /// The most bytes of the font files that are handed over, together.
    /// Fonts for Chinese and Japanese are large.
    pub max_font_bytes: usize,
    /// How long one step may take. Drawing a diagram is one step and writing
    /// a PNG is another: each starts its own clock. A job ([`crate::make`],
    /// [`crate::check`]) is one step with one clock for all of it: the files
    /// handed over, the icons taken from packs, the drawing and the PNG.
    /// Reading the diagram is not stopped by the clock: the length of the
    /// input and the numbers of things bound it.
    pub max_time: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_input_bytes: 1 << 20,
            max_nodes: 2_000,
            max_edges: 4_000,
            max_depth: 32,
            max_embedded: 4,
            max_label_chars: 4_000,
            max_text_chars: 400_000,
            max_formula_chars: 20_000,
            max_layout_points: 100_000,
            max_scene_items: 400_000,
            max_picture_bytes: 32 << 20,
            max_icon_pieces: 1_000_000,
            max_dimension: 32_000.0,
            max_pixels: 64_000_000,
            max_files: 256,
            max_icon_file_bytes: 32 << 20,
            max_font_bytes: 256 << 20,
            max_time: Duration::from_secs(20),
        }
    }
}

impl Limits {
    /// Fails if `count` is over `max`.
    pub fn check(what: &str, count: usize, max: usize) -> Result<()> {
        if count > max {
            Err(Error::limit(what, max))
        } else {
            Ok(())
        }
    }
}

/// A clock that says when layout has run out of time.
#[derive(Debug, Clone, Copy)]
pub struct Deadline {
    start: Instant,
    max: Duration,
}

impl Deadline {
    /// Starts the clock.
    pub fn start(max: Duration) -> Self {
        Self {
            start: Instant::now(),
            max,
        }
    }

    /// A clock for a part of the work: it runs out after `max`, or when this
    /// one does if that is sooner.
    pub fn within(&self, max: Duration) -> Self {
        Self {
            start: Instant::now(),
            max: max.min(self.max.saturating_sub(self.start.elapsed())),
        }
    }

    /// Whether the time is used up.
    pub fn passed(&self) -> bool {
        self.start.elapsed() > self.max
    }

    /// Fails if the time is used up.
    pub fn check(&self) -> Result<()> {
        if self.passed() {
            Err(Error::Limit(format!(
                "the time to draw one diagram is limited to {} ms",
                self.max.as_millis()
            )))
        } else {
            Ok(())
        }
    }
}
