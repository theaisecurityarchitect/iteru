//! The one call for programs that use Iteru as a library: text and bytes in,
//! bytes out, and what is wrong said in a way a program can read.

use iteru::{File, Format, IconFile, Job, Limits};

const FLOW: &str = "flowchart LR\n  A[Start] --> B[End]";

#[test]
fn a_job_makes_every_format() {
    let limits = Limits::default();
    let mut job = Job::new(FLOW);
    let svg = iteru::make(job.clone(), &limits).unwrap();
    assert!(svg.bytes.starts_with(b"<svg"));
    assert_eq!(svg.kind, "flowchart");
    assert!(svg.notes.is_empty());
    job.format = Format::Png;
    let png = iteru::make(job.clone(), &limits).unwrap();
    assert!(png.bytes.starts_with(b"\x89PNG"));
    job.format = Format::Scene;
    let scene = iteru::make(job.clone(), &limits).unwrap();
    let scene: serde_json::Value = serde_json::from_slice(&scene.bytes).unwrap();
    assert!(scene["items"].is_array());
    job.format = Format::Diagram;
    let diagram = iteru::make(job.clone(), &limits).unwrap();
    let text = String::from_utf8(diagram.bytes).unwrap();
    assert_eq!(
        iteru::read(&text, &limits).unwrap().diagram.kind(),
        "flowchart"
    );
}

#[test]
fn a_check_gives_no_bytes_and_says_what_is_not_meant() {
    let limits = Limits::default();
    let job = Job::new("flowchart LR\n  A@{ icon: \"nothing-here\" } --> B");
    let made = iteru::check(job.clone(), &limits).unwrap();
    assert!(made.bytes.is_empty());
    assert_eq!(made.kind, "flowchart");
    let codes: Vec<_> = made.notes.iter().map(|n| n.code).collect();
    assert_eq!(codes, ["missing-icon"], "{:?}", made.notes);
    let job = Job::new("%%{init: {\"theme\": \"nope\"}}%%\nflowchart LR\n  A --> B");
    let made = iteru::check(job.clone(), &limits).unwrap();
    assert!(made.notes.iter().any(|n| n.code == "unknown-theme"));
}

#[test]
fn what_is_wrong_can_be_read_by_a_program() {
    let limits = Limits::default();
    let job = Job::new(
        "{\"iteru\": 1, \"kind\": \"flowchart\", \"nodes\": [{\"id\": \"a\", \"shape\": \"stadum\"}]}",
    );
    let e = iteru::check(job.clone(), &limits).unwrap_err();
    let v: serde_json::Value = serde_json::from_str(&e.to_json()).unwrap();
    assert_eq!(v["error"], "input");
    let first = &v["problems"][0];
    assert!(
        first["path"].as_str().unwrap().starts_with("/nodes/0"),
        "{v}"
    );
    assert!(first["message"].as_str().unwrap().contains("stadum"), "{v}");
    let job = Job::new("flowchart LR\n  A --> B\n  B -->");
    let v: serde_json::Value =
        serde_json::from_str(&iteru::check(job.clone(), &limits).unwrap_err().to_json()).unwrap();
    assert_eq!(v["problems"][0]["line"], 3, "{v}");
}

#[test]
fn every_kind_has_an_example_and_a_schema() {
    let limits = Limits::default();
    for kind in iteru::kinds() {
        let example = iteru::example(&kind).unwrap_or_else(|| panic!("no example of {kind}"));
        let made = iteru::check(Job::new(example), &limits).unwrap();
        assert_eq!(made.kind, kind);
        let schema = iteru::schema_of(&kind).unwrap();
        serde_json::from_str::<serde_json::Value>(&schema).unwrap();
    }
    assert!(iteru::example("nope").is_none());
    assert!(iteru::schema_of("nope").is_none());
    assert!(iteru::schema_of("diagram").is_some());
    assert!(iteru::schema_of("scene").is_some());
}

/// The examples in the Mermaid notation are drawn without a remark, say what
/// they are, and are shorter than those in JSON taken together.
#[test]
fn every_kind_has_an_example_in_the_mermaid_notation() {
    let limits = Limits::default();
    let (mut short, mut long) = (0, 0);
    for kind in iteru::kinds() {
        let text = iteru::mermaid_example(&kind).unwrap_or_else(|| panic!("no Mermaid for {kind}"));
        assert!(!text.starts_with('{') && !text.contains("```"), "{kind}");
        let made = iteru::make(Job::new(text), &limits).unwrap_or_else(|e| panic!("{kind}: {e}"));
        assert_eq!(made.kind, kind);
        assert!(made.notes.is_empty(), "{kind}: {:?}", made.notes);
        // It can also be written as JSON and read again.
        let mut job = Job::new(text);
        job.format = Format::Diagram;
        let json = String::from_utf8(iteru::make(job, &limits).unwrap().bytes).unwrap();
        assert_eq!(iteru::check(Job::new(json), &limits).unwrap().kind, kind);
        assert!(text.len() < 700, "{kind}: {} bytes", text.len());
        short += text.len();
        long += iteru::example(&kind).unwrap().len();
    }
    assert!(short < long, "{short} bytes, in JSON {long}");
    for none in ["nope", "", "flow", "Diagrams in the Mermaid notation"] {
        assert!(iteru::mermaid_example(none).is_none(), "{none}");
    }
}

#[test]
fn a_note_about_missing_characters_says_what_to_do() {
    let limits = Limits::default();
    let mut job = Job::new("flowchart LR\n  A[日本語]");
    job.format = Format::Png;
    for made in [
        iteru::make(job.clone(), &limits).unwrap(),
        iteru::check(job.clone(), &limits).unwrap(),
    ] {
        let [note] = &made.notes[..] else {
            panic!("{:?}", made.notes);
        };
        assert_eq!(note.code, "missing-characters");
        for part in [
            "日",
            "本",
            "語",
            "hand over a font file",
            "make an SVG",
            "whoever opens it",
        ] {
            assert!(note.message.contains(part), "{}", note.message);
        }
    }
    // In an SVG the viewer finds the font, so there is nothing to say.
    job.format = Format::Svg;
    assert!(iteru::make(job, &limits).unwrap().notes.is_empty());
}

#[test]
fn files_come_as_bytes() {
    let limits = Limits::default();
    let mut job =
        Job::new("flowchart LR\n  A@{ icon: \"box\", label: \"Box\" } --> P@{ img: \"photo\" }");
    job.icons.push(IconFile::Svg {
        name: "box".into(),
        file: File::new("box.svg", "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\"><rect width=\"10\" height=\"10\"/></svg>"),
    });
    let photo = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/pictures/plain.jpg"
    ))
    .unwrap();
    job.pictures
        .push(("photo".into(), File::new("plain.jpg", photo)));
    job.format = Format::Png;
    let made = iteru::make(job.clone(), &limits).unwrap();
    assert!(made.notes.is_empty(), "{:?}", made.notes);
    // A font that is no font is an error, not a crash.
    job.fonts
        .push(File::new("broken.ttf", b"not a font".to_vec()));
    assert!(iteru::make(job.clone(), &limits).is_err());
}

#[test]
fn the_limits_of_a_job_hold() {
    let limits = Limits {
        max_input_bytes: 10,
        ..Limits::default()
    };
    let e = iteru::make(Job::new(FLOW), &limits).unwrap_err();
    assert!(matches!(e, iteru::Error::Limit(_)));
    let limits = Limits {
        max_picture_bytes: 10,
        ..Limits::default()
    };
    let mut job = Job::new(FLOW);
    job.pictures
        .push(("p".into(), File::new("p.png", vec![0; 11])));
    assert!(matches!(
        iteru::make(job.clone(), &limits),
        Err(iteru::Error::Limit(_))
    ));
}

#[test]
fn files_handed_over_are_named_and_counted() {
    let limits = Limits::default();
    let mut job = Job::new(FLOW);
    job.icons
        .push(IconFile::Pack(File::new("packs/aws.json", "{\"nope\": 1}")));
    let e = iteru::make(job, &limits).unwrap_err().to_string();
    assert!(e.starts_with("packs/aws.json: "), "{e}");
    let mut job = Job::new(FLOW);
    job.fonts
        .push(File::new("fonts/x.ttf", b"not a font".to_vec()));
    let e = iteru::make(job, &limits).unwrap_err().to_string();
    assert!(e.starts_with("fonts/x.ttf: "), "{e}");
    // Icons handed over count as the diagram's own, also their names.
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 1 1\"><rect width=\"1\" height=\"1\"/></svg>";
    let mut job = Job::new(FLOW);
    job.icons.push(IconFile::Svg {
        name: String::new(),
        file: File::new("x.svg", svg),
    });
    assert!(iteru::make(job, &limits).is_err());
    let few = Limits {
        max_nodes: 3,
        ..Limits::default()
    };
    let mut job = Job::new(FLOW);
    for i in 0..4 {
        job.icons.push(IconFile::Svg {
            name: format!("i{i}"),
            file: File::new("x.svg", svg),
        });
    }
    assert!(matches!(
        iteru::make(job, &few),
        Err(iteru::Error::Limit(_))
    ));
    let few = Limits {
        max_files: 2,
        ..Limits::default()
    };
    let mut job = Job::new(FLOW);
    for i in 0..3 {
        job.fonts.push(File::new(format!("{i}.ttf"), Vec::new()));
    }
    assert!(matches!(
        iteru::make(job, &few),
        Err(iteru::Error::Limit(_))
    ));
    let few = Limits {
        max_font_bytes: 10,
        ..Limits::default()
    };
    let mut job = Job::new(FLOW);
    job.fonts.push(File::new("big.ttf", vec![0; 11]));
    assert!(matches!(
        iteru::make(job, &few),
        Err(iteru::Error::Limit(_))
    ));
    let few = Limits {
        max_icon_file_bytes: 10,
        ..Limits::default()
    };
    let mut job = Job::new(FLOW);
    job.icons
        .push(IconFile::Pack(File::new("big.json", vec![b' '; 11])));
    assert!(matches!(
        iteru::make(job, &few),
        Err(iteru::Error::Limit(_))
    ));
}

#[test]
fn a_job_has_a_scale_that_works() {
    let limits = Limits::default();
    let job = Job {
        format: Format::Png,
        ..Job::new(FLOW)
    };
    assert!(iteru::make(job, &limits).is_ok());
    for scale in [0.0, -1.0, f64::NAN, 17.0] {
        let job = Job {
            format: Format::Png,
            scale,
            ..Job::new(FLOW)
        };
        assert!(iteru::make(job, &limits).is_err(), "{scale}");
    }
}

#[test]
fn notes_are_kept_when_a_later_step_fails() {
    let limits = Limits {
        max_pixels: 10,
        ..Limits::default()
    };
    let job = Job {
        format: Format::Png,
        ..Job::new("flowchart LR\n  A@{ icon: \"nothing-here\" } --> B")
    };
    let mut notes = Vec::new();
    assert!(iteru::job::run(job, &limits, false, &mut notes).is_err());
    assert_eq!(notes.len(), 1, "{notes:?}");
}

#[test]
fn the_files_of_a_job_are_read_within_its_time() {
    let svg = "<svg viewBox=\"0 0 1 1\"><rect width=\"1\" height=\"1\"/></svg>";
    let mut job = Job::new(FLOW);
    job.format = Format::Diagram;
    job.icons.push(IconFile::Svg {
        name: "mine".into(),
        file: File::new("mine.svg", svg),
    });
    let made = iteru::make(job.clone(), &Limits::default()).unwrap();
    assert!(String::from_utf8(made.bytes).unwrap().contains("mine"));
    // Without time no drawing is read: the clock of the job is for all it
    // does.
    let none = Limits {
        max_time: std::time::Duration::ZERO,
        ..Limits::default()
    };
    let e = iteru::make(job, &none).unwrap_err();
    assert!(matches!(e, iteru::Error::Limit(_)), "{e}");
}
