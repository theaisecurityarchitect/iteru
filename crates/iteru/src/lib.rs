//! Draw Mermaid diagrams without a browser.
//!
//! Iteru reads a diagram in the Mermaid notation or as JSON, lays it out and
//! gives back a [`Scene`]: positioned shapes, lines and text. A scene can be
//! written as SVG or PNG, or handed on as it is.
//!
//! ```
//! let limits = iteru::Limits::default();
//! let doc = iteru::read("flowchart LR\n  A[Start] --> B{Ready?}", &limits).unwrap();
//! let scene = iteru::render(&doc, &limits).unwrap();
//! let svg = scene.to_svg();
//! assert!(svg.starts_with("<svg"));
//! let png = scene.to_png(2.0, &limits).unwrap();
//! assert_eq!(&png[1..4], b"PNG");
//! ```
//!
//! The input is data. Nothing in it is run, no file is opened and no network
//! connection is made; [`Limits`] bound what a diagram may ask for.

pub mod data;
pub mod date;
pub mod error;
pub mod font;
pub mod formula;
pub mod gantt;
pub mod geom;
pub mod gitgraph;
pub mod icons;
pub mod json;
pub mod layout;
pub mod limits;
pub mod model;
pub mod parse;
pub mod picture;
pub mod png;
pub mod render;
pub mod scene;
pub mod svg;
pub mod text;
pub mod theme;
pub mod validate;

pub use error::{Error, Problem, Result};
pub use limits::Limits;
pub use model::{Diagram, Document};
pub use scene::Scene;

/// Reads a diagram in the Mermaid notation.
pub fn from_mermaid(text: &str, limits: &Limits) -> Result<Document> {
    parse::parse(text, limits)
}

/// Reads a diagram written as JSON.
pub fn from_json(text: &str, limits: &Limits) -> Result<Document> {
    json::from_json(text, limits)
}

/// Reads a diagram in either form: text that starts with `{` is JSON,
/// everything else is the Mermaid notation.
pub fn read(text: &str, limits: &Limits) -> Result<Document> {
    // A byte order mark in front of the text is not part of it; both
    // readers drop it the same way.
    let start = text.strip_prefix('\u{feff}').unwrap_or(text);
    if start.trim_start().starts_with('{') {
        from_json(text, limits)
    } else {
        from_mermaid(text, limits)
    }
}

/// Lays a diagram out and draws it.
pub fn render(doc: &Document, limits: &Limits) -> Result<Scene> {
    render::render(doc, limits)
}

/// A diagram that is drawn, and what it asked for by name.
#[derive(Debug, Clone)]
pub struct Drawn {
    /// The drawing.
    pub scene: Scene,
    /// The names of icons and pictures that were not found. An icon in a text
    /// is left out then, and a node shows the name in a frame.
    pub missing: Vec<String>,
}

/// Lays a diagram out and draws it like [`render`], with icons from packs,
/// which go before the ones Iteru brings along. The icons and pictures the
/// diagram has with it, in its [`model::Meta`], go before both.
pub fn render_with(doc: &Document, packs: &[icons::IconPack], limits: &Limits) -> Result<Drawn> {
    let mut scene = render(doc, limits)?;
    let mut asked = icons::asked();
    // Which icons are needed is known once the diagram is drawn.
    let mut more = doc.clone();
    for name in asked.keys() {
        if icons::has(&doc.meta.icons, name) {
            continue;
        }
        if let Some(icon) = packs.iter().find_map(|p| p.icon(name)) {
            more.meta.icons.insert(name.clone(), icon?);
        }
    }
    if more.meta.icons.len() > doc.meta.icons.len() {
        scene = render(&more, limits)?;
        asked = icons::asked();
    }
    Ok(Drawn {
        scene,
        missing: asked
            .into_iter()
            .filter(|(_, found)| !found)
            .map(|(name, _)| name)
            .collect(),
    })
}

/// The JSON Schema of the diagram format.
pub fn schema() -> String {
    json::schema()
}

impl Document {
    /// The diagram as JSON.
    pub fn to_json(&self) -> String {
        json::to_json(self)
    }
}

impl Scene {
    /// The scene as an SVG document, without links.
    pub fn to_svg(&self) -> String {
        svg::to_svg(self, svg::SvgOptions::default())
    }

    /// The scene as an SVG document with what the options ask for.
    pub fn to_svg_with(&self, options: svg::SvgOptions) -> String {
        svg::to_svg(self, options)
    }

    /// The scene as a PNG file with `scale` pixels for each unit.
    pub fn to_png(&self, scale: f64, limits: &Limits) -> Result<Vec<u8>> {
        png::to_png(self, scale, limits)
    }
}
