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
pub mod job;
pub mod json;
pub mod layout;
pub mod limits;
pub mod model;
mod paint;
pub mod parse;
pub mod picture;
pub mod png;
pub mod render;
pub mod scene;
pub mod svg;
pub mod text;
pub mod theme;
pub mod validate;
mod words;

pub use error::{Error, Problem, Result};
pub use job::{File, Format, IconFile, Job, Made, Note, check, example, kinds, make, schema_of};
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
/// everything else is the Mermaid notation. The fence of a code block in
/// Markdown around the whole text does no harm.
pub fn read(text: &str, limits: &Limits) -> Result<Document> {
    let inner = unfenced(text);
    let text = inner.as_deref().unwrap_or(text);
    // A byte order mark in front of the text is not part of it; both
    // readers drop it the same way.
    let start = text.strip_prefix('\u{feff}').unwrap_or(text);
    if start.trim_start().starts_with('{') {
        from_json(text, limits)
    } else {
        from_mermaid(text, limits)
    }
}

/// What stands between the fences of a code block, if the text is one. The
/// lines keep their numbers.
fn unfenced(text: &str) -> Option<String> {
    let start = text.strip_prefix('\u{feff}').unwrap_or(text);
    let block = start.trim_start();
    let (fence, inner) = block.strip_prefix("```")?.split_once('\n')?;
    // Something like mermaid or json stands there, nothing longer.
    if !fence.trim().chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    let inner = inner.trim_end();
    let inner = inner.strip_suffix("```").unwrap_or(inner);
    let before = start[..start.len() - block.len()].matches('\n').count();
    Some("\n".repeat(before + 1) + inner)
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

/// Lays a diagram out and draws it like [`render()`], with icons from packs,
/// which go before the ones Iteru brings along. The icons and pictures the
/// diagram has with it, in its [`model::Meta`], go before both.
pub fn render_with(doc: &Document, packs: &[icons::IconPack], limits: &Limits) -> Result<Drawn> {
    let deadline = limits::Deadline::start(limits.max_time);
    let scene = render::render_until(doc, limits, &deadline)?;
    let asked = icons::asked();
    // Which icons are needed is known once the diagram is drawn.
    let Some(more) = with_icons(doc, packs, &asked)? else {
        return Ok(Drawn::new(scene, asked));
    };
    let scene = render::render_until(&more, limits, &deadline)?;
    Ok(Drawn::new(scene, icons::asked()))
}

/// The diagram with the icons it asks for taken out of packs, so that it can
/// be handed on without them.
pub fn include_icons(
    doc: &Document,
    packs: &[icons::IconPack],
    limits: &Limits,
) -> Result<Document> {
    render(doc, limits)?;
    Ok(with_icons(doc, packs, &icons::asked())?.unwrap_or_else(|| doc.clone()))
}

/// The diagram with more icons, if the packs have some that are asked for.
fn with_icons(
    doc: &Document,
    packs: &[icons::IconPack],
    asked: &std::collections::BTreeMap<String, bool>,
) -> Result<Option<Document>> {
    if packs.is_empty() {
        return Ok(None);
    }
    let own = icons::Names::of(&doc.meta.icons);
    let mut found = Vec::new();
    for name in asked.keys().filter(|name| !own.has(name)) {
        if let Some(icon) = packs.iter().find_map(|p| p.icon(name)) {
            found.push((name.clone(), icon?));
        }
    }
    Ok((!found.is_empty()).then(|| {
        let mut more = doc.clone();
        let mut known = std::collections::BTreeSet::new();
        for (name, icon) in found {
            // Other spellings of one name are one icon.
            if known.insert(icons::bare_key(&name)) {
                more.meta.icons.insert(name, icon);
            }
        }
        more
    }))
}

impl Drawn {
    fn new(scene: Scene, asked: std::collections::BTreeMap<String, bool>) -> Self {
        Self {
            scene,
            missing: asked
                .into_iter()
                .filter(|(_, found)| !found)
                .map(|(name, _)| name)
                .collect(),
        }
    }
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
