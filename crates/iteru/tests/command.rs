//! Tests for what the program prints to those who write diagrams.

use std::process::Command;

use iteru::{Limits, json};

fn run(args: &[&str]) -> (bool, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_iteru"))
        .args(args)
        .output()
        .unwrap();
    let text = |b: Vec<u8>| String::from_utf8(b).unwrap();
    (out.status.success(), text(out.stdout), text(out.stderr))
}

#[test]
fn every_kind_has_an_example_that_can_be_drawn() {
    let limits = Limits::default();
    let kinds = json::kinds();
    assert_eq!(kinds.len(), 33);
    for kind in &kinds {
        let (ok, text, said) = run(&["example", kind]);
        assert!(ok, "{kind}: {said}");
        let doc = iteru::from_json(&text, &limits).unwrap_or_else(|e| panic!("{kind}: {e}"));
        assert_eq!(doc.diagram.kind(), kind);
        iteru::render(&doc, &limits).unwrap();
    }
}

#[test]
fn an_example_can_be_had_in_the_mermaid_notation() {
    let expected = format!("{}\n", iteru::mermaid_example("pie").unwrap());
    for args in [
        ["example", "pie", "--mermaid"],
        ["example", "--mermaid", "pie"],
    ] {
        let (ok, text, said) = run(&args);
        assert!(ok, "{said}");
        assert_eq!(text, expected);
    }
    let (ok, _, said) = run(&["example", "pie", "--mermiad"]);
    assert!(!ok && said.contains("no option --mermiad"), "{said}");
    let (ok, _, said) = run(&["example", "piee", "--mermaid"]);
    assert!(!ok && said.contains("did you mean \"pie\"?"), "{said}");
}

#[test]
fn the_schema_of_one_kind_is_whole_and_short() {
    for kind in json::kinds() {
        let (ok, text, _) = run(&["schema", &kind]);
        assert!(ok);
        assert!(text.len() < 30_000, "{kind}: {} bytes", text.len());
        let schema: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(schema["properties"]["kind"]["const"], kind.as_str());
        // Everything it names is in it.
        for part in text.split("\"#/$defs/").skip(1) {
            let name = part.split('"').next().unwrap();
            assert!(schema["$defs"][name].is_object(), "{kind}: {name}");
        }
    }
}

/// The tasks for models name kinds there are, and the broken file in them is
/// broken in the way a message can help with.
#[test]
fn the_tasks_for_models_can_be_done() {
    let file = include_str!("../../../evals/tasks.json");
    let tasks: serde_json::Value = serde_json::from_str(file).unwrap();
    let known = json::kinds();
    for task in tasks["tasks"].as_array().unwrap() {
        for kind in task["kinds"].as_array().unwrap() {
            assert!(known.iter().any(|k| k == kind.as_str().unwrap()), "{kind}");
        }
        if let Some(given) = task["give"]["given.json"].as_str() {
            let e = iteru::from_json(given, &Limits::default()).unwrap_err();
            assert!(e.to_string().contains("stadium"), "{e}");
        }
    }
}

#[test]
fn a_code_block_is_read_as_what_is_in_it() {
    let limits = Limits::default();
    let plain = iteru::read("flowchart LR\n A --> B\n", &limits).unwrap();
    for text in [
        "```mermaid\nflowchart LR\n A --> B\n```\n",
        "\n\n``` mermaid\r\nflowchart LR\r\n A --> B\r\n```",
        "\u{feff}```\nflowchart LR\n A --> B\n",
    ] {
        assert!(iteru::read(text, &limits).unwrap() == plain, "{text:?}");
    }
    let json = format!("```json\n{}\n```\n", plain.to_json());
    assert!(iteru::read(&json, &limits).unwrap() == plain);
    let titled = "```mermaid\n---\ntitle: T\n---\nflowchart LR\n A --> B\n```";
    let titled = iteru::read(titled, &limits).unwrap();
    assert_eq!(titled.meta.title.as_deref(), Some("T"));
    // Faults are told with the lines of the file.
    let e = iteru::read("\n```mermaid\nflowchart LR\n A --> (((\n```", &limits).unwrap_err();
    assert_eq!(e.problems()[0].line, 4, "{e}");
    for odd in ["```", "```\n", "```\n```", "```a b\nflowchart LR"] {
        assert!(iteru::read(odd, &limits).is_err(), "{odd:?}");
    }
}

#[test]
fn messages_use_words_for_those_who_write_diagrams() {
    let said = |rest: &str| {
        let text = format!(r#"{{"iteru":1,"kind":"flowchart",{rest}}}"#);
        let e = iteru::from_json(&text, &Limits::default()).unwrap_err();
        e.to_string()
    };
    let e = said(r#""nodes":["a"]"#);
    assert!(e.contains("expected an object in braces"), "{e}");
    let e = said(r#""nodes":{"a":1}"#);
    assert!(e.contains("expected a list in square brackets"), "{e}");
    let e = said(r#""nodes":[{"id":"a","style":{"fill":"bluish"}}]"#);
    assert!(e.contains("#336699"), "{e}");
}

#[test]
fn doubts_are_told() {
    let file = std::env::temp_dir().join(format!("iteru-doubts-{}.json", std::process::id()));
    let check = |text: &str| {
        std::fs::write(&file, text).unwrap();
        run(&["check", file.to_str().unwrap()]).2
    };
    let said = check(r#"{"iteru":1,"kind":"flowchart","config":{"theme":"pretty"}}"#);
    assert!(said.contains("picture is empty"), "{said}");
    assert!(said.contains("no theme \"pretty\""), "{said}");
    let said = check(r#"{"iteru":1,"kind":"pie","slices":[{"label":"a","value":1}]}"#);
    assert_eq!(said, "ok: pie\n");
    std::fs::remove_file(&file).unwrap();
}

#[test]
fn a_wrong_kind_says_which_there_are() {
    for command in ["schema", "example"] {
        let (ok, _, said) = run(&[command, "flowchrat"]);
        assert!(!ok);
        assert!(said.contains("did you mean \"flowchart\"?"), "{said}");
        assert!(said.contains("sequence, er, class"), "{said}");
    }
}

#[test]
fn a_file_that_is_too_large_is_called_that() {
    let path = std::env::temp_dir().join(format!("iteru-large-{}.mmd", std::process::id()));
    // The cut falls into a letter of two bytes, which is not the fault here.
    let text = "ä".repeat(Limits::default().max_input_bytes / 2 + 2);
    std::fs::write(&path, text).unwrap();
    let (ok, _, said) = run(&["check", path.to_str().unwrap()]);
    std::fs::remove_file(&path).unwrap();
    assert!(!ok);
    assert!(said.contains("the most a diagram may have"), "{said}");
}
