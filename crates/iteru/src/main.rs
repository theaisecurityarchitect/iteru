//! The command line program: `iteru render`, `iteru check`, `iteru schema`.

use std::io::{Read, Write};
use std::process::ExitCode;

use iteru::error::printable;
use iteru::font::{FontFile, FontSet};
use iteru::icons::IconPack;
use iteru::picture::Picture;
use iteru::svg::SvgOptions;
use iteru::{Document, Error, Limits};

const USAGE: &str = "\
Iteru draws Mermaid diagrams without a browser.

Usage:
  iteru render <input> [-o <output>] [--format svg|png|scene] [--scale <n>] [--transparent] [--links]
               [--icons <file>]... [--picture <name>=<file>]...
               [--font <file>]... [--main-font <file>]... [--today <date>]
  iteru check <input>
  iteru convert <input> [-o <output>]
  iteru schema [<kind>|scene]
  iteru example <kind>

<input> is a file in the Mermaid notation or in JSON, or - for standard input.
Without -o the result goes to standard output. The format follows the ending
of the output file (.svg, .png, .json) unless --format says otherwise.

--icons takes an SVG file, whose name without the ending is the name of the
icon, or a pack of icons in the JSON format of Iconify. --picture gives a PNG
or JPEG file the name a node uses for it. Both can be given more than once.
Nothing is ever loaded from an address.

--font gives a TrueType or OpenType file for characters the font of Iteru
lacks, such as Arabic or Chinese ones. --main-font gives one for all text.
Name the normal and the bold file of a family, each with its own option.
Fonts installed on the machine are not used by themselves.

--today marks a day such as 2026-12-31 in a Gantt chart, unless the chart
says todayMarker off.

--links makes the links in a diagram work in an SVG (http, https and mailto).
Use it only for diagrams whose author you trust to send your readers places.

  render   draws the diagram
  check    reads the diagram and reports what is wrong with it
  convert  writes the diagram as JSON
  schema   prints the JSON Schema of one kind of diagram, such as flowchart,
           of all kinds together (long), or of scenes
  example  prints a diagram of a kind in JSON, to begin with
";

/// The description of the format, which has an example of every kind.
const FORMAT: &str = include_str!("../../../docs/JSON.md");

/// The first example of a kind in the description of the format.
fn example(kind: &str) -> Option<&'static str> {
    let parts = FORMAT.split("```json\n").skip(1);
    let mut all = parts.filter_map(|p| p.split_once("\n```").map(|(text, _)| text));
    let named = format!("\"kind\": \"{kind}\"");
    all.find(|text| text.contains("\"iteru\": 1") && text.contains(&named))
}

/// The usage message for a name that is no kind of diagram.
fn no_kind(name: &str) -> String {
    let all = iteru::json::kinds();
    let near = iteru::error::suggest(name, all.iter().map(String::as_str));
    let near = near.map_or(String::new(), |n| format!("; {n}"));
    format!(
        "there is no kind of diagram called {}{near}; the kinds are: {}",
        printable(name),
        all.join(", ")
    )
}

fn read_input(path: &str, limits: &Limits) -> Result<String, String> {
    let mut data = Vec::new();
    // One byte more than allowed is enough to know the input is too large.
    let cap = limits.max_input_bytes as u64 + 1;
    let result = if path == "-" {
        std::io::stdin().lock().take(cap).read_to_end(&mut data)
    } else {
        std::fs::File::open(path).and_then(|f| f.take(cap).read_to_end(&mut data))
    };
    result.map_err(|e| format!("cannot read {}: {e}", printable(path)))?;
    if data.len() as u64 == cap {
        return Err(format!(
            "{} has more than {} bytes, the most a diagram may have",
            printable(path),
            limits.max_input_bytes
        ));
    }
    String::from_utf8(data).map_err(|_| format!("{} is not UTF-8 text", printable(path)))
}

fn write_output(path: Option<&str>, data: &[u8]) -> Result<(), String> {
    match path {
        Some(p) => {
            std::fs::write(p, data).map_err(|e| format!("cannot write {}: {e}", printable(p)))
        }
        None => match std::io::stdout().lock().write_all(data) {
            // The reader has seen enough and closed the pipe: not an error.
            Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
            other => other.map_err(|e| format!("cannot write: {e}")),
        },
    }
}

/// Files of icons and pictures may be larger than a diagram.
const MAX_FILE: u64 = 32 << 20;
/// Fonts for Chinese and Japanese are large.
const MAX_FONT_FILE: u64 = 128 << 20;

fn read_file(path: &str, most: u64) -> Result<Vec<u8>, String> {
    let mut data = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(most + 1).read_to_end(&mut data))
        .map_err(|e| format!("cannot read {}: {e}", printable(path)))?;
    if data.len() as u64 > most {
        return Err(format!("{} has more than {most} bytes", printable(path)));
    }
    Ok(data)
}

/// Gives the diagram the icons and pictures named on the command line.
/// Returns the packs, from which only what is needed is taken later.
fn hand_over(doc: &mut Document, a: &Args) -> Result<Vec<IconPack>, String> {
    let mut packs = Vec::new();
    for path in &a.icons {
        let text = String::from_utf8(read_file(path, MAX_FILE)?)
            .map_err(|_| format!("{} is not UTF-8 text", printable(path)))?;
        let within = |e: Error| format!("{}: {e}", printable(path));
        if text
            .trim_start_matches('\u{feff}')
            .trim_start()
            .starts_with('{')
        {
            packs.push(IconPack::from_json(&text).map_err(within)?);
        } else {
            let name = std::path::Path::new(path)
                .file_stem()
                .and_then(|n| n.to_str())
                .ok_or_else(|| format!("{} gives no name for the icon", printable(path)))?;
            if let Some(other) =
                (doc.meta.icons.keys()).find(|n| *n != name && iteru::icons::same_name(n, name))
            {
                return Err(format!(
                    "{}: there is an icon \"{}\" already, which is the same name",
                    printable(path),
                    printable(other)
                ));
            }
            let icon = iteru::icons::from_svg(name, &text).map_err(within)?;
            doc.meta.icons.insert(name.to_string(), icon);
        }
    }
    for given in &a.pictures {
        // A name can be an address with a = in it, and so can a file: the
        // first split that leads to a file counts.
        let splits = || {
            given
                .match_indices('=')
                .map(|(i, _)| (&given[..i], &given[i + 1..]))
                .filter(|(name, _)| !name.is_empty())
        };
        let (name, path) = splits()
            .find(|(_, path)| std::path::Path::new(path).is_file())
            .or_else(|| splits().next())
            .ok_or("--picture is written as <name>=<file>")?;
        let picture = Picture::new(&read_file(path, MAX_FILE)?)
            .map_err(|e| format!("{}: {e}", printable(path)))?;
        doc.meta.pictures.insert(name.to_string(), picture);
    }
    if let (Some(day), iteru::Diagram::Gantt(g)) = (&a.today, &mut doc.diagram)
        && !g.hide_today
    {
        g.today = Some(day.clone());
    }
    Ok(packs)
}

/// Reads the fonts named on the command line.
fn fonts(a: &Args) -> Result<FontSet, String> {
    let read = |paths: &[String]| -> Result<Vec<FontFile>, String> {
        let mut all = Vec::new();
        for path in paths {
            let found = FontFile::read(read_file(path, MAX_FONT_FILE)?);
            all.extend(found.map_err(|e| format!("{}: {e}", printable(path)))?);
        }
        Ok(all)
    };
    Ok(FontSet::new(&read(&a.main_fonts)?, &read(&a.fonts)?))
}

/// Says which characters a picture does not show.
fn note_characters(missing: &[char]) {
    if missing.is_empty() {
        return;
    }
    let some: String = missing.iter().take(20).collect();
    let some = printable(&some);
    let more = if missing.len() > 20 { " and more" } else { "" };
    eprintln!(
        "note: no font has the characters {some}{more}; name a font file that has them with --font"
    );
}

/// Says what in a diagram that can be drawn is probably not meant.
fn note_doubts(doc: &Document, scene: &iteru::Scene) {
    if scene.items.is_empty() {
        eprintln!("note: there is nothing in the diagram, so the picture is empty");
    }
    let themes = iteru::theme::THEMES;
    if let Some(name) = doc.meta.config.get("theme").and_then(|t| t.as_str())
        && !themes.contains(&name)
    {
        let name: String = printable(name).chars().take(100).collect();
        let all = themes.join(", ");
        eprintln!("note: there is no theme \"{name}\", so default is used; there are {all}");
    }
}

/// Says which icons and pictures were not found. The diagram is drawn without
/// them, so this is no error.
fn note(missing: &[String]) {
    for name in missing {
        let name: String = printable(name).chars().take(100).collect();
        eprintln!("note: there is no icon or picture named \"{name}\"");
    }
}

struct Args {
    input: Option<String>,
    output: Option<String>,
    format: Option<String>,
    scale: f64,
    transparent: bool,
    links: bool,
    icons: Vec<String>,
    pictures: Vec<String>,
    fonts: Vec<String>,
    main_fonts: Vec<String>,
    today: Option<String>,
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut a = Args {
        input: None,
        output: None,
        format: None,
        scale: 2.0,
        transparent: false,
        links: false,
        icons: Vec::new(),
        pictures: Vec::new(),
        fonts: Vec::new(),
        main_fonts: Vec::new(),
        today: None,
    };
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| format!("{name} needs a value"))
        };
        match arg.as_str() {
            "-o" | "--output" => a.output = Some(value("-o")?),
            "-f" | "--format" => {
                let format = value("--format")?;
                if !["svg", "png", "scene"].contains(&format.as_str()) {
                    return Err(format!(
                        "{} is not a format; use svg, png or scene",
                        printable(&format)
                    ));
                }
                a.format = Some(format);
            }
            "--scale" => {
                a.scale = value("--scale")?
                    .parse::<f64>()
                    .ok()
                    .filter(|s| s.is_finite() && *s > 0.0 && *s <= 16.0)
                    .ok_or("--scale needs a number above 0 and up to 16")?;
            }
            "--icons" => a.icons.push(value("--icons")?),
            "--picture" => a.pictures.push(value("--picture")?),
            "--font" => a.fonts.push(value("--font")?),
            "--main-font" => a.main_fonts.push(value("--main-font")?),
            "--today" => a.today = Some(value("--today")?),
            "--links" => a.links = true,
            "--transparent" => a.transparent = true,
            s if s.starts_with('-') && s != "-" => {
                return Err(format!("unknown option {}", printable(s)));
            }
            s => {
                if a.input.is_some() {
                    return Err(format!("unexpected argument {}", printable(s)));
                }
                a.input = Some(s.to_string());
            }
        }
    }
    Ok(a)
}

fn run(args: &[String]) -> Result<(), (u8, String)> {
    let usage = |m: String| (2, format!("{m}\n\n{USAGE}"));
    let Some(command) = args.first() else {
        return Err((2, USAGE.to_string()));
    };
    let limits = Limits::default();
    let fail = |e: Error| (1, e.to_string());
    match command.as_str() {
        "-h" | "--help" | "help" => {
            print!("{USAGE}");
            Ok(())
        }
        "-V" | "--version" => {
            println!("iteru {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "schema" => {
            let text = match args.get(1).map(String::as_str) {
                None | Some("diagram") => iteru::schema(),
                Some("scene") => iteru::json::scene_schema(),
                Some(kind) => iteru::json::schema_of(kind).ok_or_else(|| (2, no_kind(kind)))?,
            };
            println!("{text}");
            Ok(())
        }
        "example" => {
            let Some(kind) = args.get(1) else {
                let all = iteru::json::kinds().join(", ");
                return Err((2, format!("example needs a kind: {all}")));
            };
            let text = example(kind).ok_or_else(|| (2, no_kind(kind)))?;
            println!("{text}");
            Ok(())
        }
        "render" | "check" | "convert" => {
            let a = parse_args(&args[1..]).map_err(usage)?;
            let Some(input) = a.input.as_deref() else {
                return Err(usage("the input is missing".into()));
            };
            let text = read_input(input, &limits).map_err(|m| (1, m))?;
            let mut doc = iteru::read(&text, &limits).map_err(fail)?;
            let packs = hand_over(&mut doc, &a).map_err(|m| (1, m))?;
            let set = fonts(&a).map_err(|m| (1, m))?;
            set.with(|| work(command, &a, &doc, &packs, &limits))
        }
        other => Err(usage(format!(
            "there is no command called {}",
            printable(other)
        ))),
    }
}

/// Does what the command says with a diagram that was read.
fn work(
    command: &str,
    a: &Args,
    doc: &Document,
    packs: &[IconPack],
    limits: &Limits,
) -> Result<(), (u8, String)> {
    let usage = |m: String| (2, format!("{m}\n\n{USAGE}"));
    let fail = |e: Error| (1, e.to_string());
    match command {
        "check" => {
            // Drawing finds what reading alone cannot, such as a
            // picture that would be too large.
            let drawn = iteru::render_with(doc, packs, limits).map_err(fail)?;
            note(&drawn.missing);
            note_doubts(doc, &drawn.scene);
            note_characters(&drawn.scene.missing_characters());
            drawn.scene.check_pictures(limits).map_err(fail)?;
            eprintln!("ok: {}", doc.diagram.kind());
            Ok(())
        }
        "convert" => {
            // The icons of the packs that are used go with the diagram.
            let mut json = if packs.is_empty() {
                doc.to_json()
            } else {
                iteru::include_icons(doc, packs, limits)
                    .map_err(fail)?
                    .to_json()
            };
            json.push('\n');
            write_output(a.output.as_deref(), json.as_bytes()).map_err(|m| (1, m))
        }
        _ => {
            let format = a.format.clone().unwrap_or_else(|| {
                match a
                    .output
                    .as_deref()
                    .and_then(|o| o.rsplit_once('.'))
                    .map(|(_, e)| e.to_ascii_lowercase())
                {
                    Some(e) if e == "png" => "png".into(),
                    Some(e) if e == "json" => "scene".into(),
                    _ => "svg".into(),
                }
            });
            let drawn = iteru::render_with(doc, packs, limits).map_err(fail)?;
            note(&drawn.missing);
            note_doubts(doc, &drawn.scene);
            let mut scene = drawn.scene;
            if a.transparent {
                scene.background = None;
            }
            let data = match format.as_str() {
                "svg" => scene
                    .to_svg_with(SvgOptions { links: a.links })
                    .into_bytes(),
                "png" => {
                    note_characters(&scene.missing_characters());
                    scene.to_png(a.scale, limits).map_err(fail)?
                }
                "scene" => {
                    note_characters(&scene.missing_characters());
                    let mut s = scene.to_json();
                    s.push('\n');
                    s.into_bytes()
                }
                other => {
                    return Err(usage(format!(
                        "{other} is not a format; use svg, png or scene"
                    )));
                }
            };
            write_output(a.output.as_deref(), &data).map_err(|m| (1, m))
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err((code, message)) => {
            // Names of files and words of the command line may come from
            // somebody else. They were made printable where they are quoted,
            // so that they cannot add a line; this is for all the rest.
            for line in message.trim_end().lines() {
                eprintln!("{}", printable(line));
            }
            ExitCode::from(code)
        }
    }
}
