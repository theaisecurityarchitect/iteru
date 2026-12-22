//! One call from a diagram and the files that go with it to the bytes of a
//! picture, for programs that use Iteru as a library, such as an agent that
//! has the command line program built in.
//!
//! Everything comes in as text or bytes, never as a path: Iteru reads no
//! file, opens no connection, starts no thread and reads no variable of the
//! environment. It reads the clock, for [`Limits::max_time`].
//!
//! ```
//! let job = iteru::Job::new("flowchart LR\n  A --> B");
//! let made = iteru::make(job, &iteru::Limits::default()).unwrap();
//! assert!(made.bytes.starts_with(b"<svg"));
//! assert_eq!(made.kind, "flowchart");
//! ```

use crate::error::printable;
use crate::font::{FontFile, FontSet};
use crate::icons::{self, IconPack};
use crate::limits::Deadline;
use crate::picture::Picture;
use crate::svg::SvgOptions;
use crate::{Diagram, Document, Error, Limits, Problem, Result};

/// The most pixels for each unit of a PNG.
pub const MAX_SCALE: f64 = 16.0;

/// What comes out of a [`Job`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Format {
    /// An SVG document.
    #[default]
    Svg,
    /// A PNG file.
    Png,
    /// The scene as JSON, which Medu, Hieratic and Kheru draw themselves.
    Scene,
    /// The diagram as JSON, with the icons of the packs it uses in it.
    Diagram,
}

impl Format {
    /// The format of a name: `svg`, `png`, `scene` or `json` (the diagram).
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "svg" => Some(Self::Svg),
            "png" => Some(Self::Png),
            "scene" => Some(Self::Scene),
            "json" | "diagram" => Some(Self::Diagram),
            _ => None,
        }
    }
}

/// A file that is handed over: its bytes, and how messages name it, such as
/// the name of the file it came from.
#[derive(Debug, Clone, Default)]
pub struct File {
    /// How messages name the file.
    pub label: String,
    /// What is in it.
    pub data: Vec<u8>,
}

impl File {
    /// A file of these bytes that messages call `label`.
    pub fn new(label: impl Into<String>, data: impl Into<Vec<u8>>) -> Self {
        Self {
            label: label.into(),
            data: data.into(),
        }
    }
}

/// An icon that is handed over.
#[derive(Debug, Clone)]
pub enum IconFile {
    /// One drawing in SVG, and the name the diagram uses for it.
    Svg {
        /// The name, such as `server`.
        name: String,
        /// The SVG document.
        file: File,
    },
    /// A pack of icons in the JSON format of Iconify, whose prefix goes in
    /// front of each name, as in `logos:aws`.
    Pack(File),
}

/// A diagram and what goes with it. Only `text` is needed.
#[derive(Debug, Clone)]
pub struct Job {
    /// The diagram, in the Mermaid notation or as JSON.
    pub text: String,
    /// What to make of it.
    pub format: Format,
    /// Pixels for each unit of a PNG, more than 0 and at most [`MAX_SCALE`].
    pub scale: f64,
    /// No background behind the picture.
    pub transparent: bool,
    /// Links in an SVG work (http, https and mailto). Only for diagrams whose
    /// author is trusted to send readers places.
    pub links: bool,
    /// Icons, which go before the ones Iteru brings along.
    pub icons: Vec<IconFile>,
    /// PNG or JPEG files, under the names nodes use for them.
    pub pictures: Vec<(String, File)>,
    /// TrueType or OpenType files, for characters Iteru's font lacks.
    pub fonts: Vec<File>,
    /// Font files for all text; the normal and the bold file of one family.
    pub main_fonts: Vec<File>,
    /// The day a Gantt chart marks, such as `2026-12-31`.
    pub today: Option<String>,
}

impl Default for Job {
    fn default() -> Self {
        Self::new("")
    }
}

impl Job {
    /// A job that makes an SVG of the diagram.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            format: Format::Svg,
            scale: 2.0,
            transparent: false,
            links: false,
            icons: Vec::new(),
            pictures: Vec::new(),
            fonts: Vec::new(),
            main_fonts: Vec::new(),
            today: None,
        }
    }
}

/// Something that is probably not meant, or that a picture lacks. The
/// picture is made anyway.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    /// What kind of note: `missing-icon`, `missing-characters`, `empty` or
    /// `unknown-theme`.
    pub code: &'static str,
    /// The same said for a person.
    pub message: String,
}

/// What a [`Job`] made.
#[derive(Debug, Clone)]
pub struct Made {
    /// The picture or JSON. Empty after [`check`].
    pub bytes: Vec<u8>,
    /// The kind of the diagram, such as `flowchart`.
    pub kind: String,
    /// What is probably not meant.
    pub notes: Vec<Note>,
}

/// Makes what the job asks for.
pub fn make(job: Job, limits: &Limits) -> Result<Made> {
    let mut notes = Vec::new();
    let (bytes, kind) = run(job, limits, false, &mut notes)?;
    Ok(Made { bytes, kind, notes })
}

/// Reads and draws the diagram as [`make`] does, which finds everything that
/// is wrong with it, and gives back no bytes.
pub fn check(job: Job, limits: &Limits) -> Result<Made> {
    let mut notes = Vec::new();
    let (bytes, kind) = run(job, limits, true, &mut notes)?;
    Ok(Made { bytes, kind, notes })
}

/// Does what [`make`] or, with `only_check`, [`check`] does, and puts the
/// notes in `notes` as they are found, so that they are there also when a
/// later step fails. Gives back the bytes and the kind of the diagram.
pub fn run(
    job: Job,
    limits: &Limits,
    only_check: bool,
    notes: &mut Vec<Note>,
) -> Result<(Vec<u8>, String)> {
    if job.text.len() > limits.max_input_bytes {
        return Err(Error::limit(
            "the input",
            format!("{} bytes", limits.max_input_bytes),
        ));
    }
    if !only_check && job.format == Format::Png && !(job.scale > 0.0 && job.scale <= MAX_SCALE) {
        return Err(Error::input(Problem::general(format!(
            "the scale is a number above 0 and at most {MAX_SCALE}"
        ))));
    }
    let files = job.icons.len() + job.pictures.len() + job.fonts.len() + job.main_fonts.len();
    Limits::check("the number of files handed over", files, limits.max_files)?;
    // One clock for all that follows: the files, the drawing and the PNG.
    let deadline = Deadline::start(limits.max_time);
    let mut doc = crate::read(&job.text, limits)?;
    let packs = hand_over(&mut doc, &job, limits, &deadline)?;
    let fonts = fonts(job.main_fonts, job.fonts, limits)?;
    let settings = Settings {
        format: job.format,
        scale: job.scale,
        transparent: job.transparent,
        links: job.links,
        only_check,
    };
    fonts.with(|| work(&settings, &doc, &packs, limits, &deadline, notes))
}

/// What a job asks for besides the diagram and its files.
struct Settings {
    format: Format,
    scale: f64,
    transparent: bool,
    links: bool,
    only_check: bool,
}

/// An error in a file that was handed over, with the file named. A place in
/// it is said in the message, as it is no place in the diagram.
fn within(label: &str, e: Error) -> Error {
    let label = printable(label);
    match e {
        Error::Input(problems) => Error::Input(
            problems
                .into_iter()
                .map(|p| Problem::general(format!("{label}: {p}")))
                .collect(),
        ),
        Error::Limit(m) => Error::Limit(format!("{label}: {m}")),
        Error::Output(m) => Error::Output(format!("{label}: {m}")),
    }
}

/// Text of a file that has to be UTF-8.
fn text_of<'a>(file: &'a File, limits: &Limits) -> Result<&'a str> {
    if file.data.len() > limits.max_icon_file_bytes {
        let e = Error::limit(
            "a file of icons",
            format!("{} bytes", limits.max_icon_file_bytes),
        );
        return Err(within(&file.label, e));
    }
    std::str::from_utf8(&file.data).map_err(|_| {
        Error::input(Problem::general(format!(
            "{} is not UTF-8 text",
            printable(&file.label)
        )))
    })
}

/// Gives the diagram the icons and pictures of the job, and returns the packs,
/// from which only what is needed is taken later. The diagram is checked
/// again with them, as if they had been in it. Reading the drawings is part
/// of the step whose clock is `deadline`.
fn hand_over(
    doc: &mut Document,
    job: &Job,
    limits: &Limits,
    deadline: &Deadline,
) -> Result<Vec<IconPack>> {
    let mut packs = Vec::new();
    for icon in &job.icons {
        deadline.check()?;
        match icon {
            IconFile::Pack(file) => {
                let text = text_of(file, limits)?;
                packs.push(IconPack::from_json(text).map_err(|e| within(&file.label, e))?);
            }
            IconFile::Svg { name, file } => {
                let text = text_of(file, limits)?;
                if let Some(other) =
                    (doc.meta.icons.keys()).find(|n| *n != name && icons::same_name(n, name))
                {
                    return Err(Error::input(Problem::general(format!(
                        "{}: there is an icon \"{}\" already, which is the same name",
                        printable(&file.label),
                        printable(other)
                    ))));
                }
                let icon = icons::from_svg_until(name, text, deadline);
                // If the time of the step is over, that is what is said.
                deadline.check()?;
                let icon = icon.map_err(|e| within(&file.label, e))?;
                doc.meta.icons.insert(name.clone(), icon);
            }
        }
    }
    for (name, file) in &job.pictures {
        if file.data.len() > limits.max_picture_bytes {
            let e = Error::limit("a picture", format!("{} bytes", limits.max_picture_bytes));
            return Err(within(&file.label, e));
        }
        let picture = Picture::new(&file.data).map_err(|e| within(&file.label, e))?;
        doc.meta.pictures.insert(name.clone(), picture);
    }
    if let (Some(day), Diagram::Gantt(g)) = (&job.today, &mut doc.diagram)
        && !g.hide_today
    {
        g.today = Some(day.clone());
    }
    if !(job.icons.is_empty() && job.pictures.is_empty() && job.today.is_none()) {
        crate::validate::check(doc, limits)?;
    }
    Ok(packs)
}

/// The fonts of the job, which are read without being copied.
fn fonts(main: Vec<File>, others: Vec<File>, limits: &Limits) -> Result<FontSet> {
    let total: usize = main.iter().chain(&others).map(|f| f.data.len()).sum();
    if total > limits.max_font_bytes {
        let most = format!("{} bytes together", limits.max_font_bytes);
        return Err(Error::limit("the fonts handed over", most));
    }
    let read = |files: Vec<File>| -> Result<Vec<FontFile>> {
        let mut all = Vec::new();
        for file in files {
            let found = FontFile::read(file.data).map_err(|e| within(&file.label, e))?;
            all.extend(found);
        }
        Ok(all)
    };
    Ok(FontSet::new(&read(main)?, &read(others)?))
}

fn work(
    job: &Settings,
    doc: &Document,
    packs: &[IconPack],
    limits: &Limits,
    deadline: &Deadline,
    notes: &mut Vec<Note>,
) -> Result<(Vec<u8>, String)> {
    let kind = doc.diagram.kind().to_string();
    if !job.only_check && job.format == Format::Diagram {
        let mut json = if packs.is_empty() {
            doc.to_json()
        } else {
            let more = crate::include_icons_until(doc, packs, limits, deadline)?;
            // What is written has to be read again.
            crate::validate::check(&more, limits)?;
            more.to_json()
        };
        json.push('\n');
        return Ok((json.into_bytes(), kind));
    }
    let drawn = crate::render_with_until(doc, packs, limits, deadline)?;
    notes.extend(missing(&drawn.missing));
    notes.extend(doubts(doc, &drawn.scene));
    let mut scene = drawn.scene;
    if job.only_check || job.format != Format::Svg {
        notes.extend(characters(&scene.missing_characters()));
    }
    if job.only_check {
        // Drawing finds what reading alone cannot, such as a picture that
        // would be too large.
        scene.check_pictures_until(limits, deadline)?;
        return Ok((Vec::new(), kind));
    }
    if job.transparent {
        scene.background = None;
    }
    let bytes = match job.format {
        Format::Svg => scene
            .to_svg_with(SvgOptions { links: job.links })
            .into_bytes(),
        Format::Png => crate::png::to_png_until(&scene, job.scale, limits, deadline)?,
        Format::Scene | Format::Diagram => {
            let mut s = scene.to_json();
            s.push('\n');
            s.into_bytes()
        }
    };
    Ok((bytes, kind))
}

/// The icons and pictures that were not found. The diagram is drawn without
/// them, so this is no error.
fn missing(names: &[String]) -> Vec<Note> {
    names
        .iter()
        .map(|name| {
            let name: String = printable(name).chars().take(100).collect();
            Note {
                code: "missing-icon",
                message: format!("there is no icon or picture named \"{name}\""),
            }
        })
        .collect()
}

/// The characters no font has. A PNG or a scene shows nothing for them; an
/// SVG leaves them to the fonts of the reader.
fn characters(missing: &[char]) -> Option<Note> {
    if missing.is_empty() {
        return None;
    }
    let some: String = missing.iter().take(20).collect();
    let some = printable(&some);
    let more = if missing.len() > 20 { " and more" } else { "" };
    Some(Note {
        code: "missing-characters",
        message: format!(
            "no font has the characters {some}{more}, so a PNG or a scene shows nothing for them: \
             hand over a font file that has them, or make an SVG, which takes the fonts of \
             whoever opens it"
        ),
    })
}

/// What in a diagram that can be drawn is probably not meant.
fn doubts(doc: &Document, scene: &crate::Scene) -> Vec<Note> {
    let mut notes = Vec::new();
    if scene.items.is_empty() {
        notes.push(Note {
            code: "empty",
            message: "there is nothing in the diagram, so the picture is empty".into(),
        });
    }
    let themes = crate::theme::THEMES;
    if let Some(name) = doc.meta.config.get("theme").and_then(|t| t.as_str())
        && !themes.contains(&name)
    {
        let name: String = printable(name).chars().take(100).collect();
        let all = themes.join(", ");
        notes.push(Note {
            code: "unknown-theme",
            message: format!("there is no theme \"{name}\", so default is used; there are {all}"),
        });
    }
    notes
}

/// The description of the format, which has an example of every kind.
const FORMAT: &str = include_str!("../../../docs/JSON.md");

/// A diagram of a kind in JSON, such as `flowchart`, to begin with.
pub fn example(kind: &str) -> Option<&'static str> {
    let parts = FORMAT.split("```json\n").skip(1);
    let mut all = parts.filter_map(|p| p.split_once("\n```").map(|(text, _)| text));
    let named = format!("\"kind\": \"{kind}\"");
    all.find(|text| text.contains("\"iteru\": 1") && text.contains(&named))
}

/// An example of every kind in the Mermaid notation.
const MERMAID: &str = include_str!("../../../docs/MERMAID.md");

/// A short diagram of a kind in the Mermaid notation, to begin with. The
/// kinds are those of [`kinds`]; [`example`] has the same in JSON.
pub fn mermaid_example(kind: &str) -> Option<&'static str> {
    MERMAID.split("\n## ").skip(1).find_map(|part| {
        let (name, rest) = part.split_once("\n\n```mermaid\n")?;
        let (text, _) = rest.split_once("\n```")?;
        (name == kind).then_some(text)
    })
}

/// The JSON Schema of one kind of diagram, `diagram` for all of them
/// together, or `scene`.
pub fn schema_of(kind: &str) -> Option<String> {
    match kind {
        "diagram" => Some(crate::schema()),
        "scene" => Some(crate::json::scene_schema()),
        kind => crate::json::schema_of(kind),
    }
}

/// The kinds of diagrams, as the JSON names them.
pub fn kinds() -> Vec<String> {
    crate::json::kinds()
}

impl Error {
    /// What went wrong as JSON, for a program:
    /// `{"error": "input" | "limit" | "output", "message": "…", "problems":
    /// [{"line", "column", "path", "message", "hint"}]}`. Line and column
    /// count from 1 in the Mermaid text of the diagram and are 0 for JSON,
    /// where `path` is a JSON Pointer, and for a file that was handed over,
    /// whose message names it.
    pub fn to_json(&self) -> String {
        let kind = match self {
            Self::Input(_) => "input",
            Self::Limit(_) => "limit",
            Self::Output(_) => "output",
        };
        let problems: Vec<serde_json::Value> = self
            .problems()
            .iter()
            .map(|p| {
                serde_json::json!({
                    "line": p.line,
                    "column": p.column,
                    "path": printable(&p.path),
                    "message": printable(&p.message),
                    "hint": p.hint.as_deref().map(printable),
                })
            })
            .collect();
        serde_json::json!({
            "error": kind,
            "message": self.to_string(),
            "problems": problems,
        })
        .to_string()
    }
}
