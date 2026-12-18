//! The command line program: `iteru render`, `iteru check`, `iteru schema`.

use std::io::{Read, Write};
use std::process::ExitCode;

use iteru::{Error, Limits};

const USAGE: &str = "\
Iteru draws Mermaid diagrams without a browser.

Usage:
  iteru render <input> [-o <output>] [--format svg|png|scene] [--scale <n>] [--transparent]
  iteru check <input>
  iteru convert <input> [-o <output>]
  iteru schema [diagram|scene]

<input> is a file in the Mermaid notation or in JSON, or - for standard input.
Without -o the result goes to standard output. The format follows the ending
of the output file (.svg, .png, .json) unless --format says otherwise.

  render   draws the diagram
  check    reads the diagram and reports what is wrong with it
  convert  writes the diagram as JSON
  schema   prints the JSON Schema of diagrams or of scenes
";

fn read_input(path: &str, limits: &Limits) -> Result<String, String> {
    let mut data = Vec::new();
    // One byte more than allowed is enough to know the input is too large.
    let cap = limits.max_input_bytes as u64 + 1;
    let result = if path == "-" {
        std::io::stdin().lock().take(cap).read_to_end(&mut data)
    } else {
        std::fs::File::open(path).and_then(|f| f.take(cap).read_to_end(&mut data))
    };
    result.map_err(|e| format!("cannot read {path}: {e}"))?;
    String::from_utf8(data).map_err(|_| format!("{path} is not UTF-8 text"))
}

fn write_output(path: Option<&str>, data: &[u8]) -> Result<(), String> {
    match path {
        Some(p) => std::fs::write(p, data).map_err(|e| format!("cannot write {p}: {e}")),
        None => match std::io::stdout().lock().write_all(data) {
            // The reader has seen enough and closed the pipe: not an error.
            Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
            other => other.map_err(|e| format!("cannot write: {e}")),
        },
    }
}

struct Args {
    input: Option<String>,
    output: Option<String>,
    format: Option<String>,
    scale: f64,
    transparent: bool,
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut a = Args {
        input: None,
        output: None,
        format: None,
        scale: 2.0,
        transparent: false,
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
            "-f" | "--format" => a.format = Some(value("--format")?),
            "--scale" => {
                a.scale = value("--scale")?
                    .parse::<f64>()
                    .ok()
                    .filter(|s| s.is_finite() && *s > 0.0 && *s <= 16.0)
                    .ok_or("--scale needs a number above 0 and up to 16")?;
            }
            "--transparent" => a.transparent = true,
            s if s.starts_with('-') && s != "-" => return Err(format!("unknown option {s}")),
            s => {
                if a.input.is_some() {
                    return Err(format!("unexpected argument {s}"));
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
                Some(other) => return Err(usage(format!("there is no schema called {other}"))),
            };
            println!("{text}");
            Ok(())
        }
        "render" | "check" | "convert" => {
            let a = parse_args(&args[1..]).map_err(usage)?;
            let Some(input) = a.input.as_deref() else {
                return Err(usage("the input is missing".into()));
            };
            let text = read_input(input, &limits).map_err(|m| (1, m))?;
            let doc = iteru::read(&text, &limits).map_err(fail)?;
            match command.as_str() {
                "check" => {
                    // Drawing finds what reading alone cannot, such as a
                    // picture that would be too large.
                    iteru::render(&doc, &limits).map_err(fail)?;
                    eprintln!("ok: {}", doc.diagram.kind());
                    Ok(())
                }
                "convert" => {
                    let mut json = doc.to_json();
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
                    let mut scene = iteru::render(&doc, &limits).map_err(fail)?;
                    if a.transparent {
                        scene.background = None;
                    }
                    let data = match format.as_str() {
                        "svg" => scene.to_svg().into_bytes(),
                        "png" => scene.to_png(a.scale, &limits).map_err(fail)?,
                        "scene" => {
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
        other => Err(usage(format!("there is no command called {other}"))),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err((code, message)) => {
            eprintln!("{}", message.trim_end());
            ExitCode::from(code)
        }
    }
}
