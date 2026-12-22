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
pub use job::{
    File, Format, IconFile, Job, Made, Note, check, example, kinds, make, mermaid_example,
    schema_of,
};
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
    render_with_until(doc, packs, limits, &deadline)
}

/// Draws a diagram with icons from packs as part of a step whose clock is
/// running.
pub(crate) fn render_with_until(
    doc: &Document,
    packs: &[icons::IconPack],
    limits: &Limits,
    deadline: &limits::Deadline,
) -> Result<Drawn> {
    let scene = render::render_until(doc, limits, deadline)?;
    let asked = icons::asked();
    // Which icons are needed is known once the diagram is drawn.
    let Some(more) = with_icons(doc, packs, &asked, limits, deadline)? else {
        return Ok(Drawn::new(scene, asked));
    };
    let scene = render::render_until(&more, limits, deadline)?;
    Ok(Drawn::new(scene, icons::asked()))
}

/// The diagram with the icons it asks for taken out of packs, so that it can
/// be handed on without them.
pub fn include_icons(
    doc: &Document,
    packs: &[icons::IconPack],
    limits: &Limits,
) -> Result<Document> {
    let deadline = limits::Deadline::start(limits.max_time);
    include_icons_until(doc, packs, limits, &deadline)
}

/// Takes the icons a diagram asks for out of packs as part of a step whose
/// clock is running.
pub(crate) fn include_icons_until(
    doc: &Document,
    packs: &[icons::IconPack],
    limits: &Limits,
    deadline: &limits::Deadline,
) -> Result<Document> {
    render::render_until(doc, limits, deadline)?;
    let more = with_icons(doc, packs, &icons::asked(), limits, deadline)?;
    Ok(more.unwrap_or_else(|| doc.clone()))
}

/// The diagram with more icons, if the packs have some that are asked for.
/// Making them is part of the step: its clock is asked for each, and none of
/// them gets more time than is left. The pictures of those that are painted
/// count as pictures of the diagram do.
fn with_icons(
    doc: &Document,
    packs: &[icons::IconPack],
    asked: &std::collections::BTreeMap<String, bool>,
    limits: &Limits,
    deadline: &limits::Deadline,
) -> Result<Option<Document>> {
    if packs.is_empty() {
        return Ok(None);
    }
    let own = icons::Names::of(&doc.meta.icons);
    let mut found = Vec::new();
    let mut painted = 0;
    let mut made = icons::Made::default();
    for name in asked.keys().filter(|name| !own.has(name)) {
        deadline.check()?;
        let icon = (packs.iter()).find_map(|p| p.icon_until(name, deadline, &mut made));
        if let Some(icon) = icon {
            // If the time of the step is over, that is what is said.
            deadline.check()?;
            let icon = icon?;
            painted += icon.picture.as_ref().map_or(0, |p| p.data().len());
            Limits::check(
                "the size of all pictures in bytes",
                painted,
                limits.max_picture_bytes,
            )?;
            found.push((name.clone(), icon));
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::time::Duration;

    fn asked(names: &[&str]) -> BTreeMap<String, bool> {
        names.iter().map(|n| ((*n).to_string(), false)).collect()
    }

    #[test]
    fn icons_are_taken_from_packs_within_the_time_of_the_step() {
        let pack = icons::IconPack::from_json(
            r#"{"prefix": "p", "icons": {"a": {"body": "<path d='M0 0h9v9z'/>"}},
                "aliases": {"b": {"parent": "a"}, "c": {"parent": "a"}}}"#,
        )
        .unwrap();
        let packs = std::slice::from_ref(&pack);
        let limits = Limits::default();
        let doc = from_mermaid("flowchart LR\n A", &limits).unwrap();
        let names = asked(&["p:a", "p:b", "p:c"]);
        let clock = limits::Deadline::start(Duration::from_secs(600));
        icons::DRAWN.set(0);
        let more = with_icons(&doc, packs, &names, &limits, &clock).unwrap();
        assert_eq!(more.unwrap().meta.icons.len(), 3);
        // One drawing under three names.
        assert_eq!(icons::DRAWN.get(), 1);
        // Once the time is over no icon is made, and the limit is named.
        let late = limits::Deadline::start(Duration::ZERO);
        icons::DRAWN.set(0);
        let e = with_icons(&doc, packs, &names, &limits, &late).unwrap_err();
        assert!(matches!(e, Error::Limit(_)), "{e}");
        assert_eq!(icons::DRAWN.get(), 0);
    }

    #[test]
    fn painted_icons_from_packs_count_as_pictures() {
        // A gradient makes the icon a picture.
        let pack = icons::IconPack::from_json(
            r##"{"prefix": "p", "icons": {"a": {"body": "<linearGradient id='g'><stop stop-color='red'/><stop offset='1' stop-color='blue'/></linearGradient><path fill='url(#g)' d='M0 0h9v9z'/>"}}}"##,
        )
        .unwrap();
        let packs = std::slice::from_ref(&pack);
        let doc = from_mermaid("flowchart LR\n A", &Limits::default()).unwrap();
        let clock = limits::Deadline::start(Duration::from_secs(600));
        let found = |limits: &Limits| with_icons(&doc, packs, &asked(&["p:a"]), limits, &clock);
        let more = found(&Limits::default()).unwrap().unwrap();
        assert!(more.meta.icons["p:a"].picture.is_some());
        let few = Limits {
            max_picture_bytes: 10,
            ..Limits::default()
        };
        let e = found(&few).unwrap_err();
        assert!(
            matches!(&e, Error::Limit(m) if m.contains("pictures")),
            "{e}"
        );
    }
}
