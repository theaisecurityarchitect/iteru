//! The command line program: `iteru render`, `iteru check`, `iteru schema`.

use std::io::{Read, Write};
use std::process::ExitCode;

use iteru::error::printable;
use iteru::{Error, File, Format, IconFile, Job, Limits, Note};

const USAGE: &str = "\
Iteru draws Mermaid diagrams without a browser.

Usage:
  iteru render <input> [-o <output>] [--format svg|png|scene] [--scale <n>] [--transparent] [--links]
               [--icons <file>]... [--picture <name>=<file>]...
               [--font <file>]... [--main-font <file>]... [--today <date>]
  iteru check <input>
  iteru convert <input> [-o <output>]
  iteru schema [<kind>|scene]
  iteru example <kind> [--mermaid]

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
  example  prints a diagram of a kind in JSON, to begin with, or a shorter one
           in the Mermaid notation with --mermaid
";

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

/// The job of a command, with the files it names read. A file that is too
/// large is not read to its end.
fn job(command: &str, text: String, a: &Args, limits: &Limits) -> Result<Job, String> {
    let format = if command == "convert" {
        Format::Diagram
    } else {
        match a.format.as_deref() {
            // The arguments allow only svg, png and scene.
            Some(name) => Format::named(name).unwrap_or_default(),
            None => match a
                .output
                .as_deref()
                .and_then(|o| o.rsplit_once('.'))
                .map(|(_, e)| e.to_ascii_lowercase())
            {
                Some(e) if e == "png" => Format::Png,
                Some(e) if e == "json" => Format::Scene,
                _ => Format::Svg,
            },
        }
    };
    let icon_most = limits.max_icon_file_bytes as u64;
    let picture_most = limits.max_picture_bytes as u64;
    let font_most = limits.max_font_bytes as u64;
    let mut job = Job::new(text);
    job.format = format;
    job.scale = a.scale;
    job.transparent = a.transparent;
    job.links = a.links;
    job.today.clone_from(&a.today);
    for path in &a.icons {
        let file = File::new(path.clone(), read_file(path, icon_most)?);
        let pack = String::from_utf8_lossy(&file.data[..file.data.len().min(64)])
            .trim_start_matches('\u{feff}')
            .trim_start()
            .starts_with('{');
        if pack {
            job.icons.push(IconFile::Pack(file));
        } else {
            let name = std::path::Path::new(path)
                .file_stem()
                .and_then(|n| n.to_str())
                .ok_or_else(|| format!("{} gives no name for the icon", printable(path)))?;
            job.icons.push(IconFile::Svg {
                name: name.to_string(),
                file,
            });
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
        let file = File::new(path, read_file(path, picture_most)?);
        job.pictures.push((name.to_string(), file));
    }
    for path in &a.main_fonts {
        job.main_fonts
            .push(File::new(path.clone(), read_file(path, font_most)?));
    }
    for path in &a.fonts {
        job.fonts
            .push(File::new(path.clone(), read_file(path, font_most)?));
    }
    Ok(job)
}

/// Says what is probably not meant, or what the picture lacks.
fn notes(notes: &[Note]) {
    for note in notes {
        if note.code == "missing-characters" {
            eprintln!(
                "note: {}; name a font file that has them with --font",
                note.message
            );
        } else {
            eprintln!("note: {}", note.message);
        }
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
            let (flags, names): (Vec<&String>, Vec<&String>) =
                args[1..].iter().partition(|a| a.starts_with("--"));
            if let Some(other) = flags.iter().find(|f| **f != "--mermaid") {
                let other = printable(other);
                return Err(usage(format!("example has no option {other}")));
            }
            let Some(kind) = names.first() else {
                let all = iteru::json::kinds().join(", ");
                return Err((2, format!("example needs a kind: {all}")));
            };
            let text = if flags.is_empty() {
                iteru::example(kind)
            } else {
                iteru::mermaid_example(kind)
            };
            let text = text.ok_or_else(|| (2, no_kind(kind)))?;
            println!("{text}");
            Ok(())
        }
        "render" | "check" | "convert" => {
            let a = parse_args(&args[1..]).map_err(usage)?;
            let Some(input) = a.input.as_deref() else {
                return Err(usage("the input is missing".into()));
            };
            let text = read_input(input, &limits).map_err(|m| (1, m))?;
            // What is wrong with the diagram is said before what is wrong
            // with the files that go with it.
            iteru::read(&text, &limits).map_err(fail)?;
            let job = job(command, text, &a, &limits).map_err(|m| (1, m))?;
            let mut found = Vec::new();
            let done = iteru::job::run(job, &limits, command == "check", &mut found);
            notes(&found);
            let (bytes, kind) = done.map_err(fail)?;
            if command == "check" {
                eprintln!("ok: {kind}");
                return Ok(());
            }
            write_output(a.output.as_deref(), &bytes).map_err(|m| (1, m))
        }
        other => Err(usage(format!(
            "there is no command called {}",
            printable(other)
        ))),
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
