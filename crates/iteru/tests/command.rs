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
fn a_wrong_kind_says_which_there_are() {
    for command in ["schema", "example"] {
        let (ok, _, said) = run(&[command, "flowchrat"]);
        assert!(!ok);
        assert!(said.contains("did you mean \"flowchart\"?"), "{said}");
        assert!(said.contains("sequence, er, class"), "{said}");
    }
}
