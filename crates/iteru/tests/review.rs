//! One test for every input an independent review found a fault with, and
//! for the limits that had no test before. Each case failed once: it
//! crashed, ran for too long, or drew something else than what was written.

mod common;

use std::time::{Duration, Instant};

use common::{check_svg_is_harmless, read_png, read_xml};
use iteru::{Error, Limits};
use serde_json::Value;

fn draw(src: &str, limits: &Limits) -> Result<iteru::Scene, Error> {
    let doc = iteru::read(src, limits)?;
    iteru::render(&doc, limits)
}

/// The diagram as the JSON value Iteru writes for it.
fn model(src: &str) -> Value {
    let doc = iteru::read(src, &Limits::default()).unwrap_or_else(|e| panic!("{e}\n{src}"));
    serde_json::from_str(&doc.to_json()).unwrap()
}

fn input_error(src: &str) -> String {
    match iteru::read(src, &Limits::default()) {
        Err(Error::Input(p)) => p
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n"),
        Err(e) => panic!("expected an input error, got: {e}"),
        Ok(_) => panic!("expected an input error, got a diagram for {src:?}"),
    }
}

fn is_limit<T>(r: Result<T, Error>, word: &str) {
    match r {
        Err(Error::Limit(m)) => assert!(m.contains(word), "the limit says {m:?}, not {word:?}"),
        Err(e) => panic!("expected the limit on {word}, got the error {e}"),
        Ok(_) => panic!("expected the limit on {word}, got a result"),
    }
}

/// Draws, checks the picture and says how long it took.
fn picture(src: &str) -> (String, Duration) {
    let start = Instant::now();
    let scene = draw(src, &Limits::default()).unwrap_or_else(|e| panic!("{e}"));
    let took = start.elapsed();
    let svg = scene.to_svg();
    let xml = read_xml(&svg).unwrap();
    check_svg_is_harmless(&xml).unwrap();
    (svg, took)
}

// --- Inputs that crashed -------------------------------------------------------

#[test]
fn settings_with_letters_of_several_bytes() {
    // Cutting the text inside a letter of several bytes was a crash.
    for src in [
        "%%{init: {\"theme\": \"därk\"}}%%\nflowchart TB\n  A-->B",
        "%%{ünït: é}%%\nflowchart TB\n  A-->B",
        "%%{init: {\"themeVariables\": {\"primaryColor\": \"ä\"}}}%% é\nflowchart TB\n  Ä-->Ö",
        "flowchart TB\n  A-->B\n  é %%{init: {}}%%",
        "%%{é",
        "%%é\n%%{wrap}%%é\nflowchart TB\n  A[é]",
    ] {
        match draw(src, &Limits::default()) {
            Ok(scene) => {
                check_svg_is_harmless(&read_xml(&scene.to_svg()).unwrap()).unwrap();
            }
            Err(Error::Input(p)) => assert!(!p.is_empty()),
            Err(e) => panic!("{e}\n{src}"),
        }
    }
    assert!(input_error("%%{é").contains("not closed"));
}

#[test]
fn a_script_next_to_letters_of_several_bytes() {
    let (svg, _) = picture("flowchart TB\n  A[\"<script>äöü€</script>é<style>€€€</style>ß\"]");
    let xml = read_xml(&svg).unwrap();
    assert!(xml.text.contains("éß"), "{}", xml.text);
    assert!(!xml.text.contains("äöü"));
    // A tag that is cut off, with a letter of several bytes at the cut.
    for src in [
        "flowchart TB\n  A[\"<scrip€\"]",
        "flowchart TB\n  A[\"<script€\"]",
        "flowchart TB\n  A[\"<script>€\"]",
        "flowchart TB\n  A[\"<SCRİPT>x</SCRİPT>\"]",
        "flowchart TB\n  A[\"<style€>x</styl€>\"]",
    ] {
        picture(src);
    }
}

#[test]
fn more_nested_styles_than_a_byte_counts() {
    let label = format!("{}x{}", "<b>".repeat(300), "</b>".repeat(300));
    let (svg, _) = picture(&format!("flowchart TB\n  A[\"{label}\"]"));
    assert!(read_xml(&svg).unwrap().text.contains('x'));
    let label = format!("{}x{}", "<i><u>".repeat(280), "</u></i>".repeat(280));
    picture(&format!("flowchart TB\n  A[\"`{label}`\"]"));
    let stars = format!("{}x{}", "**".repeat(400), "**".repeat(400));
    picture(&format!("flowchart TB\n  A[\"`{stars}`\"]"));
}

// --- Inputs that took too long ---------------------------------------------------

#[test]
fn long_edges_stop_at_the_limit_on_layout_points() {
    // Every edge that spans many ranks gets a point on each of them.
    let mut src = String::from("flowchart TB\n");
    for i in 0..300 {
        src.push_str(&format!("  n{i} --> n{}\n", i + 1));
    }
    for i in 0..40 {
        src.push_str(&format!("  n{i} --> n{}\n", 300 - i));
    }
    let limits = Limits {
        max_layout_points: 2_000,
        ..Limits::default()
    };
    let start = Instant::now();
    is_limit(draw(&src, &limits), "points the layout places");
    assert!(start.elapsed() < Duration::from_secs(5));
    // The limit counts the nodes too.
    let limits = Limits {
        max_layout_points: 100,
        ..Limits::default()
    };
    is_limit(draw(&src, &limits), "points the layout places");
    // An ER diagram is laid out the same way.
    let mut er = String::from("erDiagram\n");
    for i in 0..60 {
        er.push_str(&format!("  E{i} ||--o{{ E{} : has\n", i + 1));
    }
    er.push_str("  E0 ||--o{ E60 : skips\n");
    let limits = Limits {
        max_layout_points: 40,
        ..Limits::default()
    };
    is_limit(draw(&er, &limits), "points the layout places");
    assert!(draw(&er, &Limits::default()).is_ok());
}

#[test]
fn a_long_word_is_cut_quickly() {
    // One word far wider than the box: cutting it letter by letter, and
    // measuring from the start each time, was quadratic.
    let word = "x".repeat(3900);
    let (_, took) = picture(&format!("flowchart TB\n  A[\"{word}\"]"));
    assert!(took < Duration::from_secs(4), "{took:?}");
    let marks = format!("a{}", "\u{301}".repeat(3900));
    let (_, took) = picture(&format!("flowchart TB\n  A[\"{marks}\"] --> B"));
    assert!(took < Duration::from_secs(4), "{took:?}");
    let mut src = String::from("sequenceDiagram\n  participant A\n  participant B\n");
    for i in 0..8 {
        src.push_str(&format!("  Note over A,B: {}{i}\n", "w".repeat(3000)));
    }
    let (_, took) = picture(&src);
    assert!(took < Duration::from_secs(8), "{took:?}");
}

#[test]
fn many_words_are_measured_quickly() {
    let mut src = String::from("flowchart TB\n");
    for i in 0..90 {
        let words: Vec<String> = (0..600)
            .map(|k| format!("w{}", (i * 7 + k) % 900))
            .collect();
        src.push_str(&format!("  n{i}[\"{}\"]\n", words.join(" ")));
    }
    let (_, took) = picture(&src);
    assert!(took < Duration::from_secs(8), "{took:?}");
}

#[test]
fn many_lines_with_an_error_at_the_end_are_read_quickly() {
    // Finding line and column from the start for every line was quadratic.
    let mut src = String::from("sequenceDiagram\n  participant A\n");
    for i in 0..15_000 {
        src.push_str(&format!("  properties A: {{\"page\": {i}}}\n"));
    }
    let start = Instant::now();
    let r = iteru::read(&src, &Limits::default());
    assert!(
        start.elapsed() < Duration::from_secs(4),
        "{:?}",
        start.elapsed()
    );
    assert!(r.is_ok(), "{:?}", r.err().map(|e| e.to_string()));
    let mut src = String::from("flowchart TB\n");
    for i in 0..1900 {
        src.push_str(&format!("  n{i}\n"));
    }
    for _ in 0..20_000 {
        src.push_str("  %% a remark\n\n");
    }
    src.push_str("  n0 --> \n");
    let start = Instant::now();
    let said = input_error(&src);
    assert!(
        start.elapsed() < Duration::from_secs(4),
        "{:?}",
        start.elapsed()
    );
    assert!(said.starts_with("line 41902,"), "{said}");
}

#[test]
fn the_time_limit_holds_in_the_middle_of_the_work() {
    let mut src = String::from("flowchart TB\n");
    for i in 0..150 {
        for k in [1, 7, 31, 53] {
            src.push_str(&format!("  n{i} -- l{k} --> n{}\n", (i * k + k) % 150));
        }
    }
    // Far too little time for this diagram, but enough to start.
    for millis in [1, 5, 25] {
        let limits = Limits {
            max_time: Duration::from_millis(millis),
            ..Limits::default()
        };
        let start = Instant::now();
        let r = draw(&src, &limits);
        let took = start.elapsed();
        if millis < 25 {
            is_limit(r, "time");
        } else if let Err(e) = r {
            assert!(matches!(e, Error::Limit(_)), "{e}");
        }
        assert!(
            took < Duration::from_secs(3),
            "{millis} ms allowed, took {took:?}"
        );
    }
}

// --- Pictures that came out wrong --------------------------------------------

#[test]
fn a_shape_far_outside_the_picture_is_painted_where_it_shows() {
    let json = r##"{
      "width": 200, "height": 100, "background": "#ffffff", "kind": "flowchart",
      "items": [
        {"type":"shape","geom":{"kind":"polygon","points":[[-400000,-300000],[400000,350000],[0,50]]},"fill":"#ff0000"},
        {"type":"shape","geom":{"kind":"line","from":[-900000,90],"to":[900000,90]},"stroke":{"paint":"#0000ff","thickness":4}}
      ]
    }"##;
    let scene: iteru::Scene = serde_json::from_str(json).unwrap();
    let start = Instant::now();
    let png = scene.to_png(1.0, &Limits::default()).unwrap();
    assert!(start.elapsed() < Duration::from_secs(3));
    let pic = read_png(&png);
    assert_eq!((pic.width, pic.height), (200, 100));
    // The blue line runs through the whole width.
    for x in [2, 100, 197] {
        let p = pic.pixel(x, 90);
        assert!(p[2] > 200 && p[0] < 60, "at {x}: {p:?}");
    }
    // The corners far from the thin red triangle stay white.
    assert_eq!(pic.pixel(195, 3), [255, 255, 255, 255]);
    // A scale that makes the picture wider than a shape can be is refused.
    let wide: iteru::Scene = serde_json::from_str(
        r##"{"width": 30000, "height": 10, "background": "#ffffff", "kind": "flowchart", "items": []}"##,
    )
    .unwrap();
    assert!(matches!(
        wide.to_png(2.0, &Limits::default()),
        Err(Error::Limit(_))
    ));
}

#[test]
fn a_dash_pattern_is_the_same_in_both_pictures() {
    let json = r##"{
      "width": 100, "height": 20, "background": "#ffffff", "kind": "flowchart",
      "items": [
        {"type":"shape","geom":{"kind":"line","from":[0,10],"to":[100,10]},"stroke":{"paint":"#000000","thickness":4,"dash":[10,-5,1e400,0]}},
        {"type":"shape","geom":{"kind":"line","from":[0,15],"to":[100,15]},"stroke":{"paint":"#000000","thickness":2,"dash":[0,0,0]}}
      ]
    }"##;
    // Numbers that are not finite are not JSON for a scene at all.
    assert!(serde_json::from_str::<iteru::Scene>(json).is_err());
    let json = json.replace("1e400", "1e300");
    let scene: iteru::Scene = serde_json::from_str(&json).unwrap();
    let svg = scene.to_svg();
    let xml = read_xml(&svg).unwrap();
    check_svg_is_harmless(&xml).unwrap();
    for d in xml.attribute("line", "stroke-dasharray") {
        for n in d.split([' ', ',']).filter(|s| !s.is_empty()) {
            let v: f64 = n.parse().unwrap();
            assert!(v.is_finite() && v >= 0.0, "{d}");
        }
    }
    read_png(&scene.to_png(1.0, &Limits::default()).unwrap());
}

// --- Text that was read wrongly ----------------------------------------------

#[test]
fn a_statement_after_a_style_on_the_same_line() {
    let m = model(
        "flowchart TB\n  A\n  style A fill:#f00; B-->C\n  classDef hot stroke:#00f; class A hot; D",
    );
    let ids: Vec<&str> = m["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["A", "B", "C", "D"], "{m}");
    assert_eq!(m["edges"][0]["from"], "B");
    assert_eq!(m["edges"][0]["to"], "C");
    assert_eq!(m["nodes"][0]["style"]["fill"], "#ff0000");
    assert_eq!(m["nodes"][0]["classes"][0], "hot");
    // Statements may follow the header on its line.
    let m = model("flowchart LR; A-->B; B-->C");
    assert_eq!(m["edges"].as_array().unwrap().len(), 2);
    assert_eq!(m["direction"], "LR", "{m}");
}

#[test]
fn quotes_inside_a_label_stay() {
    let m = model("flowchart TB\n  A[\"'quoted'\"] --> B['single']\n  C[\"say 'hi' now\"]");
    assert_eq!(m["nodes"][0]["label"], "'quoted'");
    assert_eq!(m["nodes"][1]["label"], "'single'");
    assert_eq!(m["nodes"][2]["label"], "say 'hi' now");
}

#[test]
fn text_in_angle_brackets_that_is_no_tag_stays() {
    let (svg, _) = picture("flowchart TB\n  A[\"List<String> and a <b>bold</b> x<y\"]");
    let text = read_xml(&svg).unwrap().text;
    assert!(text.contains("List<String>"), "{text}");
    assert!(text.contains("bold"));
    assert!(!text.contains("<b>"));
    let m = model("erDiagram\n  ORDER {\n    List<String> tags \"a } b\"\n    int id PK\n  }");
    let attrs = &m["entities"][0]["attributes"];
    assert_eq!(attrs[0]["type"], "List<String>", "{m}");
    assert_eq!(attrs[0]["comment"], "a } b");
    assert_eq!(attrs[1]["name"], "id");
}

#[test]
fn comments_and_settings_in_any_order() {
    let m = model(
        "%% first a remark\n%%{init: {\"theme\": \"forest\"}}%%\n%% and one more\nflowchart TB\n  A-->B\n  B[\"50 %% done\"] --> C[x %% y]\n  %% C-->D\n",
    );
    assert_eq!(m["config"]["theme"], "forest");
    assert_eq!(m["nodes"].as_array().unwrap().len(), 3, "{m}");
    assert_eq!(m["nodes"][1]["label"], "50 %% done");
    assert_eq!(m["nodes"][2]["label"], "x %% y");
    assert_eq!(m["edges"].as_array().unwrap().len(), 2);
    // Settings in the middle of a line are text, not settings.
    let m = model("sequenceDiagram\n  A->>B: see %%{init: {\"theme\":\"dark\"}}%% here");
    assert!(m.get("config").is_none(), "{m}");
    // A place after a comment is still the place in the file.
    let said = input_error("%% remark\n%%{init: {}}%%\nflowchart TB\n  A --> \n");
    assert!(said.starts_with("line 4,"), "{said}");
}

#[test]
fn percent_signs_after_other_text_are_text() {
    // A comment is a whole line. A second review found that cutting the
    // rest of a line at " %%" lost text that Mermaid keeps.
    let m = model(
        "sequenceDiagram\n  title Save 20 %% today\n  A->>B: discount is 50 %% of the price\n  Note over A,B: 100 %% sure\n  A->>B: %%%%\n  %% a real comment",
    );
    let text = m.to_string();
    for kept in [
        "Save 20 %% today",
        "discount is 50 %% of the price",
        "100 %% sure",
        "%%%%",
    ] {
        assert!(text.contains(kept), "{kept:?} is missing in {text}");
    }
    assert!(!text.contains("a real comment"));
    let m = model(
        "flowchart TB\n  A -->|50 %% done| B\n  C[\"first line\n second %% line\"]\n  accDescr {\n    growth of 5 %% per year\n  }",
    );
    assert_eq!(m["edges"][0]["label"], "50 %% done", "{m}");
    assert!(
        m["nodes"][2]["label"]
            .as_str()
            .unwrap()
            .contains("second %% line"),
        "{m}"
    );
    assert!(
        m["acc_descr"].as_str().unwrap().contains("5 %% per year"),
        "{m}"
    );
}

#[test]
fn a_click_does_not_make_a_node() {
    let m = model(
        "flowchart TB\n  A-->B\n  click Z \"https://example.org\"\n  click A \"https://example.org/a\"",
    );
    assert_eq!(m["nodes"].as_array().unwrap().len(), 2, "{m}");
    assert_eq!(m["nodes"][0]["link"], "https://example.org/a", "{m}");
}

#[test]
fn an_edge_between_a_subgraph_and_what_it_holds_is_refused() {
    let said = input_error("flowchart TB\n  subgraph S\n    A\n  end\n  S --> A");
    assert!(said.contains("one is inside the other"), "{said}");
    // The place is said in words, not as a path into JSON nobody wrote.
    assert!(said.starts_with("edge 1 (from \"S\" to \"A\")"), "{said}");
    assert!(!said.contains("/edges"), "{said}");
    let said = input_error(
        "flowchart TB\n  subgraph S\n    subgraph T\n      A\n    end\n  end\n  A --> S",
    );
    assert!(said.contains("one is inside the other"), "{said}");
    // The same from JSON keeps the path.
    let said = input_error(
        r#"{"iteru":1,"kind":"flowchart","nodes":[{"id":"A"}],"subgraphs":[{"id":"S","members":["A"]}],"edges":[{"from":"S","to":"A"}]}"#,
    );
    assert!(said.starts_with("/edges/0"), "{said}");
    // Joining the subgraph with something outside is fine.
    picture("flowchart TB\n  subgraph S\n    A\n  end\n  S --> B\n  B --> A");
}

#[test]
fn words_of_the_sequence_notation_as_names() {
    let m = model(
        "sequenceDiagram\n  participant link\n  participant B\n  link ->> B: hi\n  links ->> B: there\n  properties -->> link: back",
    );
    let events = m["events"].as_array().unwrap();
    assert_eq!(events.len(), 3, "{m}");
    assert_eq!(events[0]["from"], "link");
    assert_eq!(events[1]["from"], "links");
    assert_eq!(events[2]["to"], "link");
    // The first declaration says what a participant is.
    let m = model(
        "sequenceDiagram\n  actor A\n  participant A\n  participant B\n  actor B\n  A->>B: hi",
    );
    assert_eq!(m["participants"].as_array().unwrap().len(), 2, "{m}");
    assert_eq!(m["participants"][0]["kind"], "actor", "{m}");
    assert!(
        m["participants"][1]
            .get("kind")
            .is_none_or(|k| k == "participant"),
        "{m}"
    );
    // "end" closes the inner block before the box.
    let m = model(
        "sequenceDiagram\n  box Front\n    participant A\n    participant B\n  end\n  loop again\n    A->>B: hi\n  end",
    );
    assert_eq!(m["boxes"].as_array().unwrap().len(), 1, "{m}");
    assert_eq!(m["events"][0]["type"], "block", "{m}");
}

#[test]
fn words_of_the_er_notation_as_names() {
    let m =
        model("erDiagram\n  class one or more to zero or more B : x\n  style ||--o{ direction : y");
    let rels = m["relationships"].as_array().unwrap();
    assert_eq!(rels.len(), 2, "{m}");
    assert_eq!(rels[0]["from"], "class");
    assert_eq!(rels[0]["to"], "B");
    assert_eq!(rels[1]["from"], "style");
    assert_eq!(rels[1]["to"], "direction");
}

// --- JSON -----------------------------------------------------------------------

#[test]
fn a_byte_order_mark_in_front_of_json() {
    let json = "\u{feff}{\"iteru\":1,\"kind\":\"flowchart\",\"nodes\":[{\"id\":\"a\"}]}";
    assert!(iteru::read(json, &Limits::default()).is_ok());
    assert!(iteru::from_json(json, &Limits::default()).is_ok());
    let json = format!("\u{feff}  \n{}", &json[3..]);
    assert!(iteru::read(&json, &Limits::default()).is_ok());
    // In front of Mermaid text too.
    assert!(iteru::read("\u{feff}flowchart TB\n  A-->B", &Limits::default()).is_ok());
    assert!(iteru::from_mermaid("\u{feff}flowchart TB\n  A-->B", &Limits::default()).is_ok());
}

#[test]
fn a_key_written_twice_is_refused() {
    for json in [
        r#"{"iteru":1,"kind":"flowchart","nodes":[{"id":"a","id":"b"}]}"#,
        r#"{"iteru":1,"kind":"flowchart","kind":"er","nodes":[]}"#,
        r#"{"iteru":1,"iteru":1,"kind":"flowchart"}"#,
        r#"{"iteru":1,"kind":"flowchart","config":{"theme":"dark","flowchart":{"a":1,"a":2}}}"#,
        "{\"iteru\":1,\"kind\":\"flowchart\",\"nodes\":[],\"n\\u006fdes\":[{\"id\":\"x\"}]}",
    ] {
        let said = input_error(json);
        assert!(said.contains("is written twice"), "{said}");
        assert!(said.starts_with("line 1, column "), "{said}");
    }
    // The same key in two different objects is fine.
    let ok = r#"{"iteru":1,"kind":"flowchart","nodes":[{"id":"a"},{"id":"b"}]}"#;
    assert!(iteru::read(ok, &Limits::default()).is_ok());
}

// --- Limits that had no test ---------------------------------------------------

#[test]
fn limits_on_the_parts_of_a_flowchart() {
    let d = Limits::default();
    let classes = (0..33)
        .map(|i| format!("\"c{i}\""))
        .collect::<Vec<_>>()
        .join(",");
    let json =
        format!(r#"{{"iteru":1,"kind":"flowchart","nodes":[{{"id":"a","classes":[{classes}]}}]}}"#);
    is_limit(iteru::read(&json, &d), "classes of a node");
    let json = format!(
        r#"{{"iteru":1,"kind":"flowchart","nodes":[{{"id":"a"}}],"subgraphs":[{{"id":"s","members":["a"],"classes":[{classes}]}}]}}"#
    );
    is_limit(iteru::read(&json, &d), "classes of a subgraph");

    let few = Limits {
        max_nodes: 4,
        ..Limits::default()
    };
    let mut src = String::from("flowchart TB\n");
    for i in 0..5 {
        src.push_str(&format!("  classDef c{i} fill:#fff\n"));
    }
    src.push_str("  A\n");
    is_limit(iteru::read(&src, &few), "classes");
    // A member that is named again and again.
    let members = ["\"a\""; 6].join(",");
    let json = format!(
        r#"{{"iteru":1,"kind":"flowchart","nodes":[{{"id":"a"}}],"subgraphs":[{{"id":"s","members":[{members}]}}]}}"#
    );
    is_limit(iteru::read(&json, &few), "members of a subgraph");
    is_limit(
        iteru::read(
            "flowchart TB\n  a-->b-->c\n  subgraph s\n  d\n  end\n",
            &few,
        ),
        "nodes and subgraphs",
    );
}

#[test]
fn limits_on_the_parts_of_a_sequence_diagram() {
    let d = Limits::default();
    let sections = vec![r#"{"label":"x","events":[]}"#; 257].join(",");
    let json = format!(
        r#"{{"iteru":1,"kind":"sequence","participants":[{{"id":"A"}}],"events":[{{"type":"block","kind":"alt","sections":[{sections}]}}]}}"#
    );
    is_limit(iteru::read(&json, &d), "sections of a block");
    let mut src = String::from("sequenceDiagram\n  participant A\n  alt one\n    A->>A: x\n");
    for i in 0..257 {
        src.push_str(&format!("  else case {i}\n    A->>A: x\n"));
    }
    src.push_str("  end\n");
    is_limit(iteru::read(&src, &d), "sections of a block");

    let few = Limits {
        max_nodes: 3,
        max_edges: 5,
        ..Limits::default()
    };
    is_limit(
        iteru::read(
            "sequenceDiagram\n  A->>B: 1\n  B->>C: 2\n  C->>D: 3\n",
            &few,
        ),
        "participants",
    );
    let mut src = String::from("sequenceDiagram\n  participant A\n");
    for i in 0..6 {
        src.push_str(&format!("  A->>A: {i}\n"));
    }
    assert!(matches!(iteru::read(&src, &few), Err(Error::Limit(_))));
    let mut src = String::from("sequenceDiagram\n");
    for i in 0..4 {
        src.push_str(&format!("  box B{i}\n  end\n"));
    }
    src.push_str("  participant A\n");
    is_limit(iteru::read(&src, &few), "boxes");
    let names = ["\"A\""; 4].join(",");
    let json = format!(
        r#"{{"iteru":1,"kind":"sequence","participants":[{{"id":"A"}}],"boxes":[{{"participants":[{names}]}}],"events":[]}}"#
    );
    is_limit(iteru::read(&json, &few), "participants in a box");
}

#[test]
fn limits_on_the_parts_of_an_er_diagram() {
    let d = Limits::default();
    let json = r#"{"iteru":1,"kind":"er","entities":[{"id":"E","attributes":[{"type":"int","name":"id","keys":["PK","FK","UK","PK"]}]}]}"#;
    is_limit(iteru::read(json, &d), "keys of an attribute");
    let classes = (0..33)
        .map(|i| format!("\"c{i}\""))
        .collect::<Vec<_>>()
        .join(",");
    let json =
        format!(r#"{{"iteru":1,"kind":"er","entities":[{{"id":"E","classes":[{classes}]}}]}}"#);
    is_limit(iteru::read(&json, &d), "classes of an entity");

    let few = Limits {
        max_nodes: 2,
        max_edges: 2,
        ..Limits::default()
    };
    let mut src = String::from("erDiagram\n  E {\n");
    for i in 0..21 {
        src.push_str(&format!("    int a{i}\n"));
    }
    src.push_str("  }\n");
    is_limit(iteru::read(&src, &few), "attributes");
    is_limit(iteru::read("erDiagram\n  A\n  B\n  C\n", &few), "entities");
    is_limit(
        iteru::read(
            "erDiagram\n  A ||--o{ B : a\n  A ||--o{ B : b\n  A ||--o{ B : c\n",
            &few,
        ),
        "relationships",
    );
}

#[test]
fn limit_on_the_nesting_of_the_front_matter() {
    let mut src = String::from("---\nconfig:\n");
    for i in 0..40 {
        src.push_str(&format!("{}k{i}:\n", " ".repeat(2 * (i + 1))));
    }
    src.push_str(&format!("{}leaf: 1\n", " ".repeat(2 * 41)));
    src.push_str("---\nflowchart TB\n  A-->B\n");
    is_limit(
        iteru::read(&src, &Limits::default()),
        "nesting of the front matter",
    );
    // And of settings written in one line.
    let deep = format!(
        "%%{{init: {}1{}}}%%\nflowchart TB\n  A",
        "{\"a\":".repeat(60),
        "}".repeat(60)
    );
    match iteru::read(&deep, &Limits::default()) {
        Err(Error::Input(_) | Error::Limit(_)) => {}
        Err(e) => panic!("{e}"),
        Ok(_) => panic!("settings nested 60 deep were read"),
    }
}

// --- Found by the second review ------------------------------------------------

#[test]
fn many_unknown_names_are_refused_quickly() {
    // The closest name was looked up for every unknown one, also for those
    // that are never reported.
    let pad = "b".repeat(56);
    let nodes: Vec<String> = (0..2000)
        .map(|i| format!(r#"{{"id":"n{i:04}{pad}"}}"#))
        .collect();
    let edges: Vec<String> = (0..4000)
        .map(|i| format!(r#"{{"from":"x{i:04}{pad}","to":"y{i:04}{pad}"}}"#))
        .collect();
    let json = format!(
        r#"{{"iteru":1,"kind":"flowchart","nodes":[{}],"edges":[{}]}}"#,
        nodes.join(","),
        edges.join(",")
    );
    let start = Instant::now();
    let r = iteru::read(&json, &Limits::default());
    let took = start.elapsed();
    let Err(Error::Input(problems)) = r else {
        panic!("expected problems")
    };
    assert_eq!(problems.len(), 20);
    assert!(took < Duration::from_secs(15), "{took:?}");
    // A name that is close is still suggested.
    let said = input_error(
        r#"{"iteru":1,"kind":"flowchart","nodes":[{"id":"Start"}],"edges":[{"from":"Start","to":"Strat"}]}"#,
    );
    assert!(said.contains("did you mean \"Start\"?"), "{said}");
}

#[test]
fn long_words_in_narrow_big_text_are_cut_quickly() {
    // One character fits on a line: cutting measured the rest of the word
    // again for every line.
    let mut src = String::from(
        "%%{init: {\"flowchart\": {\"wrappingWidth\": 20}, \"themeVariables\": {\"fontSize\": \"96px\"}}}%%\nflowchart TB\n",
    );
    for i in 0..100 {
        src.push_str(&format!("  n{i}[\"`{}`\"]\n", "x".repeat(3900)));
    }
    let start = Instant::now();
    let r = draw(&src, &Limits::default());
    let took = start.elapsed();
    assert!(took < Duration::from_secs(15), "{took:?}");
    // The picture would be far too tall, and says so.
    assert!(matches!(r, Err(Error::Limit(_))));
    // What is cut is all there, in order.
    let scene = draw(
        "%%{init: {\"flowchart\": {\"wrappingWidth\": 60}}}%%\nflowchart TB\n  A[\"`abcdefghijklmnopqrstuvwxyz0123456789`\"]",
        &Limits::default(),
    )
    .unwrap();
    let xml = read_xml(&scene.to_svg()).unwrap();
    let joined: String = xml.text.split_whitespace().collect();
    assert!(
        joined.contains("abcdefghijklmnopqrstuvwxyz0123456789"),
        "{}",
        xml.text
    );
    assert!(xml.count("text") > 3, "the word was not cut");
    // An ER diagram measures its cells the same way.
    let mut er = String::from("erDiagram\n  E {\n");
    for i in 0..60 {
        er.push_str(&format!("    {} a{i}\n", "y".repeat(3900)));
    }
    er.push_str("  }\n  style E font-size:200px\n");
    let start = Instant::now();
    let _ = draw(&er, &Limits::default());
    assert!(
        start.elapsed() < Duration::from_secs(15),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn many_statements_on_one_line_are_read_quickly() {
    let mut src = String::from("sequenceDiagram\n  participant A\n  ");
    src.push_str(&"A->>A: x;".repeat(3000));
    src.push_str(" A->>");
    let start = Instant::now();
    let said = input_error(&src);
    assert!(
        start.elapsed() < Duration::from_secs(4),
        "{:?}",
        start.elapsed()
    );
    // The column counts every statement before the one that is wrong.
    assert!(
        said.starts_with("line 3, column 27004:"),
        "{}",
        &said[..said.len().min(80)]
    );
    let mut src = String::from("sequenceDiagram\n");
    src.push_str(&"link;".repeat(200_000));
    let start = Instant::now();
    let _ = iteru::read(&src, &Limits::default());
    assert!(
        start.elapsed() < Duration::from_secs(8),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn a_long_line_of_small_text_is_all_painted() {
    // A run with more outline points than one path may have was dropped
    // from the PNG without a word.
    let text = "@".repeat(3900);
    let json = format!(
        r##"{{"width": 4000, "height": 12, "background": "#ffffff", "kind": "flowchart",
        "items": [{{"type":"text","x":2,"y":8,"size":1,"width":3960,"runs":[{{"text":"{text}","color":"#000000","width":3960}}]}}]}}"##
    );
    let scene: iteru::Scene = serde_json::from_str(&json).unwrap();
    let pic = read_png(&scene.to_png(4.0, &Limits::default()).unwrap());
    let ink = |from: u32, to: u32| {
        (from..to)
            .flat_map(|x| (0..pic.height).map(move |y| (x, y)))
            .filter(|&(x, y)| pic.pixel(x, y)[0] < 200)
            .count()
    };
    // There is ink at the start, in the middle and near the end of the run.
    assert!(ink(8, 400) > 20, "no ink at the start");
    assert!(ink(7800, 8200) > 20, "no ink in the middle");
    assert!(ink(15000, 15600) > 20, "no ink near the end");
}

#[test]
fn an_edge_from_a_frame_to_itself_is_refused() {
    let said = input_error("flowchart TB\n  subgraph S\n    A\n  end\n  S --> S");
    assert!(said.contains("with itself"), "{said}");
    let said = input_error("stateDiagram-v2\n  state S {\n    A --> B\n  }\n  S --> S");
    assert!(said.contains("with itself"), "{said}");
    // A node, and a state without states inside, may lead to itself.
    picture("flowchart TB\n  A --> A");
    picture("stateDiagram-v2\n  A --> A : again");
}

#[test]
fn errors_are_short_and_name_what_is_known() {
    let long = "z".repeat(200_000);
    for json in [
        format!(
            r#"{{"iteru":1,"kind":"flowchart","nodes":[{{"id":"a","style":{{"fill":"{long}"}}}}]}}"#
        ),
        format!(r#"{{"iteru":1,"kind":"flowchart","{long}":1}}"#),
        format!(r#"{{"iteru":1,"kind":"flowchart","nodes":[{{"id":"a","shape":"{long}"}}]}}"#),
        format!(r#"{{"iteru":1,"kind":"flowchart","nodes":"{long}"}}"#),
        format!(r#"{{"iteru":1,"kind":"{long}"}}"#),
        format!(
            r#"{{"iteru":1,"kind":"flowchart","nodes":[{{"id":"a"}}],"edges":[{{"from":"a","to":"{long}"}}]}}"#
        ),
        format!(r#"{{"iteru":1,"kind":"flowchart","nodes":[{{"id":"{long}"}}]}}"#),
        format!(r#"{{"iteru":1,"kind":"flowchart" {long}"#),
    ] {
        let said = input_error(&json);
        assert!(said.len() < 2000, "an error of {} bytes", said.len());
    }
    for src in [
        format!("flowchart TB\n  A --> B\n  {long} ==== |"),
        format!("{long}\n"),
        format!("sequenceDiagram\n  A->>B: hi\n  {long}"),
        format!("classDiagram\n  A {long} B"),
        format!("stateDiagram-v2\n  A {long} B"),
        format!("erDiagram\n  A {long} B"),
    ] {
        if let Err(e) = iteru::read(&src, &Limits::default()) {
            let n = e.to_string().len();
            assert!(n < 2000, "an error of {n} bytes");
        }
    }
    // A key with backticks does not confuse the list of known fields.
    let said =
        input_error(r#"{"iteru":1,"kind":"flowchart","nodes":[{"id":"a","la`bel`, `x`":1}]}"#);
    assert!(said.contains("the fields here are: id, label,"), "{said}");
    // At the top, the fields every kind has are suggested too.
    let said = input_error(r#"{"iteru":1,"kind":"flowchart","titel":"x"}"#);
    assert!(said.contains("did you mean \"title\"?"), "{said}");
    let said = input_error(r#"{"iteru":1,"kind":"er","acc_desc":"x"}"#);
    assert!(said.contains("did you mean \"acc_descr\"?"), "{said}");
    // Text that looks like the reader's own ending stays in the message.
    let said = input_error(
        r#"{"iteru":1,"kind":"flowchart","nodes":[{"id":"a","shape":"x at line 9 column 9"}]}"#,
    );
    assert!(said.contains("x at line 9 column 9"), "{said}");
}

#[test]
fn numbers_far_out_stay_harmless() {
    let json = r##"{
      "width": 100, "height": 100, "background": "#ffffff", "kind": "flowchart",
      "items": [
        {"type":"shape","geom":{"kind":"rect","x":-1e306,"y":-1e306,"width":2e306,"height":2e306},"fill":"#ff0000"},
        {"type":"shape","geom":{"kind":"line","from":[-1e300,50],"to":[1e300,50]},"stroke":{"paint":"#0000ff","thickness":4}},
        {"type":"shape","geom":{"kind":"polygon","points":[[-1e40,-1e40],[1e40,-1e40],[1e40,1e40],[-1e40,1e40]]},"fill":"#00ff0040"}
      ]
    }"##;
    let scene: iteru::Scene = serde_json::from_str(json).unwrap();
    let svg = scene.to_svg();
    check_svg_is_harmless(&read_xml(&svg).unwrap()).unwrap();
    assert!(
        !svg.contains("inf") && !svg.contains("NaN"),
        "a number that is none"
    );
    assert!(svg.len() < 4000, "{} bytes", svg.len());
    let pic = read_png(&scene.to_png(1.0, &Limits::default()).unwrap());
    // The shapes reach across the picture, so they are painted, not dropped.
    let p = pic.pixel(50, 20);
    assert!(p[0] > 150 && p[2] < 120, "{p:?}");
    let p = pic.pixel(50, 50);
    assert!(p[2] > 150 && p[0] < 120, "{p:?}");
}

// --- What the third review found ---------------------------------------------

fn groups_of(items: &[iteru::scene::Item], role: iteru::scene::Role) -> Vec<iteru::scene::Group> {
    let mut out = Vec::new();
    for item in items {
        if let iteru::scene::Item::Group(g) = item {
            if g.role == role {
                out.push(g.clone());
            }
            out.extend(groups_of(&g.items, role));
        }
    }
    out
}

/// Points along every line of a group, with curves cut into short pieces.
fn points_on(items: &[iteru::scene::Item]) -> Vec<(f64, f64)> {
    use iteru::scene::{Geom, Item, Seg};
    let mut out = Vec::new();
    for item in items {
        let Item::Shape(shape) = item else { continue };
        let Geom::Path { segments } = &shape.geom else {
            continue;
        };
        let mut cur = (0.0, 0.0);
        let mix =
            |a: (f64, f64), b: (f64, f64), t: f64| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        for seg in segments {
            match seg {
                Seg::Move(p) => cur = (p.x, p.y),
                Seg::Line(p) => {
                    for i in 1..=10 {
                        out.push(mix(cur, (p.x, p.y), f64::from(i) / 10.0));
                    }
                    cur = (p.x, p.y);
                }
                Seg::Cubic(a, b, p) => {
                    let (a, b, p) = ((a.x, a.y), (b.x, b.y), (p.x, p.y));
                    for i in 1..=10 {
                        let t = f64::from(i) / 10.0;
                        let (ab, bc, cd) = (mix(cur, a, t), mix(a, b, t), mix(b, p, t));
                        out.push(mix(mix(ab, bc, t), mix(bc, cd, t), t));
                    }
                    cur = p;
                }
                _ => {}
            }
        }
    }
    out
}

struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

#[test]
fn lines_do_not_run_through_boxes_they_do_not_belong_to() {
    let limits = Limits::default();
    let mut dice = Dice(0x2545_f491_4f6c_dd1d);
    let mut drawn = 0;
    for round in 0..48 {
        let dir = ["TB", "LR", "BT", "RL"][round % 4];
        let class = round % 2 == 0;
        let mut src = if class {
            format!("classDiagram\n direction {dir}\n")
        } else {
            format!("stateDiagram-v2\n direction {dir}\n")
        };
        let mut names: Vec<String> = Vec::new();
        for f in 0..1 + dice.below(2) {
            src.push_str(&if class {
                format!(" namespace N{f} {{\n")
            } else {
                format!(" state F{f} {{\n")
            });
            for k in 0..2 + dice.below(2) {
                let name = format!("in{f}x{k}");
                src.push_str(&if class {
                    format!("  class {name} {{\n   +method{k}()\n  }}\n")
                } else {
                    format!("  {name}\n")
                });
                names.push(name);
            }
            src.push_str(" }\n");
        }
        for k in 0..2 + dice.below(3) {
            let name = format!("T{k}");
            if class {
                src.push_str(&format!(" class {name}\n"));
            }
            names.push(name);
        }
        for e in 0..4 + dice.below(8) {
            let a = &names[dice.below(names.len())];
            let b = &names[dice.below(names.len())];
            if a == b {
                continue;
            }
            src.push_str(&format!(" {a} --> {b} : lbl {e}\n"));
        }
        let doc = iteru::read(&src, &limits).unwrap_or_else(|e| panic!("{e}\n{src}"));
        let scene = iteru::render(&doc, &limits).unwrap();
        drawn += 1;
        let nodes: Vec<(String, iteru::geom::Rect)> =
            groups_of(&scene.items, iteru::scene::Role::Node)
                .iter()
                .filter_map(|g| Some((g.id.clone()?, iteru::scene::bounds_of(&g.items)?)))
                .collect();
        for edge in groups_of(&scene.items, iteru::scene::Role::Edge) {
            let (Some(from), Some(to)) = (&edge.from, &edge.to) else {
                continue;
            };
            for (x, y) in points_on(&edge.items) {
                for (id, r) in &nodes {
                    if id == from || id == to {
                        continue;
                    }
                    let inside = x > r.x + 3.0
                        && x < r.x + r.w - 3.0
                        && y > r.y + 3.0
                        && y < r.y + r.h - 3.0;
                    assert!(
                        !inside,
                        "the line from {from} to {to} runs through {id}\n{src}"
                    );
                }
            }
        }
    }
    assert_eq!(drawn, 48);
}

#[test]
fn every_arrow_from_a_state_to_itself_has_its_own_loop_and_text() {
    let limits = Limits::default();
    for dir in ["TB", "LR"] {
        let src = format!(
            "stateDiagram-v2\n direction {dir}\n A --> A : first reason\n A --> A : second\n A --> A\n A --> B\n note right of A : a note\n note right of A : another note"
        );
        let scene = iteru::render(&iteru::read(&src, &limits).unwrap(), &limits).unwrap();
        let labels: Vec<iteru::geom::Rect> = groups_of(&scene.items, iteru::scene::Role::EdgeLabel)
            .iter()
            .filter_map(|g| iteru::scene::bounds_of(&g.items))
            .collect();
        assert_eq!(labels.len(), 2);
        let (a, b) = (labels[0], labels[1]);
        let apart = a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y;
        assert!(apart, "{dir}: the texts of two loops overlap: {a:?} {b:?}");
        // The three loops are three different lines.
        let loops: Vec<Vec<(f64, f64)>> = groups_of(&scene.items, iteru::scene::Role::Edge)
            .iter()
            .filter(|g| g.from.as_deref() == Some("A") && g.to.as_deref() == Some("A"))
            .map(|g| points_on(&g.items))
            .collect();
        assert_eq!(loops.len(), 3);
        let reach = |pts: &[(f64, f64)]| {
            pts.iter()
                .map(|p| if dir == "TB" { p.0 } else { p.1 })
                .fold(f64::MIN, f64::max)
        };
        assert!(reach(&loops[0]) + 10.0 < reach(&loops[1]), "{dir}");
        assert!(reach(&loops[1]) + 10.0 < reach(&loops[2]), "{dir}");
        // The dotted ties of the notes keep clear of the texts of the loops.
        for note in groups_of(&scene.items, iteru::scene::Role::Note) {
            for item in &note.items {
                let iteru::scene::Item::Shape(shape) = item else {
                    continue;
                };
                let iteru::scene::Geom::Polyline { points } = &shape.geom else {
                    continue;
                };
                for w in points.windows(2) {
                    for i in 0..=20 {
                        let t = f64::from(i) / 20.0;
                        let (x, y) = (
                            w[0].x + (w[1].x - w[0].x) * t,
                            w[0].y + (w[1].y - w[0].y) * t,
                        );
                        for l in &labels {
                            let inside = x > l.x && x < l.x + l.w && y > l.y && y < l.y + l.h;
                            assert!(!inside, "{dir}: a tie runs through the text of a loop");
                        }
                    }
                }
            }
        }
    }
    // A class that is related to itself shows the texts at both ends apart
    // from one another and from the text in the middle.
    let scene = iteru::render(
        &iteru::read(
            "classDiagram\n  Node \"parent\" --> \"children\" Node : owns",
            &limits,
        )
        .unwrap(),
        &limits,
    )
    .unwrap();
    let mut texts = Vec::new();
    fn lines(items: &[iteru::scene::Item], out: &mut Vec<iteru::geom::Rect>) {
        for item in items {
            match item {
                iteru::scene::Item::Group(g) => lines(&g.items, out),
                iteru::scene::Item::Text(t) => out.push(t.bounds()),
                iteru::scene::Item::Shape(_) => {}
            }
        }
    }
    for g in groups_of(&scene.items, iteru::scene::Role::EdgeLabel) {
        lines(&g.items, &mut texts);
    }
    assert_eq!(texts.len(), 3);
    for (i, a) in texts.iter().enumerate() {
        for b in &texts[i + 1..] {
            let apart =
                a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y;
            assert!(apart, "two texts of the loop overlap: {a:?} {b:?}");
        }
    }
}

#[test]
fn state_text_from_the_third_review_is_read_as_meant() {
    use iteru::model::StateKind;
    let limits = Limits::default();
    let read = |src: &str| match iteru::read(src, &limits)
        .unwrap_or_else(|e| panic!("{e}\n{src}"))
        .diagram
    {
        iteru::Diagram::State(d) => d,
        _ => panic!("a state diagram"),
    };
    let problem = |src: &str| match iteru::read(src, &limits) {
        Err(iteru::Error::Input(p)) => p[0].clone(),
        other => panic!("{other:?}"),
    };
    // Names in a list may have spaces after the commas.
    let d = read(
        "stateDiagram-v2\n Moving --> Crash\n class Moving, Crash movement\n style Moving ,Crash fill:#ff0000",
    );
    for s in &d.states {
        assert_eq!(s.classes, ["movement"], "{}", s.id);
        assert!(s.style.fill.is_some(), "{}", s.id);
    }
    // Only names are names.
    let p = problem("stateDiagram-v2\n class X[start] hot");
    assert_eq!((p.line, p.column), (2, 8));
    assert!(p.message.contains("not a name"), "{}", p.message);
    assert!(matches!(
        iteru::read("stateDiagram-v2\n class [*] hot", &limits),
        Err(iteru::Error::Input(_))
    ));
    // A state that is opened again goes on with its regions.
    let d = read("stateDiagram-v2\n state A {\n  a\n  --\n  b\n }\n state A {\n  c\n  --\n  d\n }");
    let regions: Vec<&iteru::model::State> = d
        .states
        .iter()
        .filter(|s| s.kind == StateKind::Region)
        .collect();
    assert_eq!(regions.len(), 3);
    assert_eq!(regions[1].members, ["b", "c"]);
    assert_eq!(regions[2].members, ["d"]);
    // A `--` with nothing before or after it makes no region.
    for src in [
        "stateDiagram-v2\n state A {\n  --\n  a\n }",
        "stateDiagram-v2\n state A {\n  a\n  --\n }",
        "stateDiagram-v2\n state A {\n  --\n  a\n  --\n  --\n }",
    ] {
        let d = read(src);
        assert!(
            d.states.iter().all(|s| s.kind != StateKind::Region),
            "{src}"
        );
        assert_eq!(d.states[0].members, ["a"], "{src}");
    }
    // A state with states inside on one line.
    let d = read(
        "stateDiagram-v2\n state A { [*] --> b : go }\n A --> c : on }\n note right of c : a }",
    );
    assert_eq!(d.states[0].members, ["A[start]", "b"]);
    assert_eq!(d.transitions[0].label, "go");
    assert_eq!(d.transitions[1].label, "on }");
    assert_eq!(d.notes[0].text, "a }");
    // What cannot be is refused where it is written.
    let p = problem("stateDiagram-v2\n state A {\n  state B {\n   x\n  }\n }\n state B {\n  A\n }");
    assert_eq!(p.line, 8);
    assert!(p.message.contains("inside"), "{}", p.message);
    let p = problem("stateDiagram-v2\n state A {\n  b\n }\n state A <<choice>>");
    assert_eq!(p.line, 5);
    assert!(p.message.contains("holds other states"), "{}", p.message);
    let p = problem("stateDiagram-v2\n state A {\n  b\n }\n\n A --> b");
    assert_eq!((p.line, p.column), (6, 2));
    let p = problem("stateDiagram-v2\n state A {\n  b\n }\n A --> A : again");
    assert_eq!(p.line, 5);
    let p = problem("stateDiagram-v2\n A --> B\n note right of A :");
    assert_eq!(p.line, 3);
    assert!(p.message.contains("no text"), "{}", p.message);
    let p = problem("stateDiagram-v2\n state A {\n  a\n }\n state A[region 1]x\n");
    assert!(p.line > 0);
    let p = problem("pie\n \"a\" : 1\n \"b\" : 99999999999999999");
    assert_eq!(p.line, 3);
}

#[test]
fn class_text_from_the_third_review_is_read_as_meant() {
    let limits = Limits::default();
    let doc = iteru::read(
        "classDiagram\nclass B{\n +int y\n +map = {}\n +z\n}\nclass C { +one }\nclass D {\n +two }",
        &limits,
    )
    .unwrap();
    let iteru::Diagram::Class(d) = &doc.diagram else {
        panic!("a class diagram")
    };
    let members = |i: usize| -> Vec<&str> {
        d.classes[i]
            .members
            .iter()
            .map(|m| m.text.as_str())
            .collect()
    };
    assert_eq!(members(0), ["int y", "map = {}", "z"]);
    assert_eq!(members(1), ["one"]);
    assert_eq!(members(2), ["two"]);
    // What the checks find is shown with its line.
    let Err(iteru::Error::Input(p)) = iteru::read(
        "classDiagram\n class A\n\n namespace A {\n  class B\n }",
        &limits,
    ) else {
        panic!("an error")
    };
    assert_eq!(p[0].line, 4);
    assert!(p[0].message.contains("used twice"), "{}", p[0].message);
    // Many unknown members are refused quickly.
    let members: Vec<String> = (0..2000).map(|i| format!("\"x{i}\"")).collect();
    let spaces: Vec<String> = (0..55)
        .map(|i| format!(r#"{{"id":"N{i}","members":[{}]}}"#, members.join(",")))
        .collect();
    let classes: Vec<String> = (0..1900).map(|i| format!(r#"{{"id":"C{i}"}}"#)).collect();
    let src = format!(
        r#"{{"iteru":1,"kind":"class","classes":[{}],"namespaces":[{}]}}"#,
        classes.join(","),
        spaces.join(",")
    );
    let started = std::time::Instant::now();
    assert!(matches!(
        iteru::read(&src, &limits),
        Err(iteru::Error::Input(_))
    ));
    assert!(started.elapsed() < std::time::Duration::from_secs(4));
}

// --- The fourth review: pie and Gantt charts ---------------------------------

/// A text of a picture: what it says, where it stands and its colour.
#[derive(Debug, Clone)]
struct Words {
    text: String,
    from: f64,
    to: f64,
    y: f64,
    anchor: iteru::scene::Anchor,
    color: iteru::geom::Color,
}

/// All filled boxes and all texts of a picture.
fn parts(
    items: &[iteru::scene::Item],
    boxes: &mut Vec<(iteru::geom::Rect, iteru::geom::Color)>,
    words: &mut Vec<Words>,
) {
    use iteru::scene::{Anchor, Item};
    for item in items {
        match item {
            Item::Group(g) => parts(&g.items, boxes, words),
            Item::Shape(s) => {
                if let (Some(b), Some(fill)) = (s.geom.bounds(), s.fill) {
                    boxes.push((b, fill));
                }
            }
            Item::Text(t) => {
                let from = match t.anchor {
                    Anchor::Start => t.x,
                    Anchor::Middle => t.x - t.width / 2.0,
                    Anchor::End => t.x - t.width,
                };
                words.push(Words {
                    text: t.runs.iter().map(|r| r.text.as_str()).collect(),
                    from,
                    to: from + t.width,
                    y: t.y,
                    anchor: t.anchor,
                    color: t
                        .runs
                        .first()
                        .map_or(iteru::geom::Color::BLACK, |r| r.color),
                });
            }
        }
    }
}

struct Chart {
    scene: iteru::Scene,
    boxes: Vec<(iteru::geom::Rect, iteru::geom::Color)>,
    words: Vec<Words>,
}

impl Chart {
    fn of(src: &str) -> Self {
        let scene = draw(src, &Limits::default()).unwrap_or_else(|e| panic!("{e}\n{src}"));
        let (mut boxes, mut words) = (Vec::new(), Vec::new());
        parts(&scene.items, &mut boxes, &mut words);
        Self {
            scene,
            boxes,
            words,
        }
    }

    /// The bar of the task with a name, and its fill.
    fn bar(&self, id: &str) -> (iteru::geom::Rect, iteru::geom::Color) {
        let group = groups_of(&self.scene.items, iteru::scene::Role::Node)
            .into_iter()
            .find(|g| g.id.as_deref() == Some(id))
            .unwrap_or_else(|| panic!("no task {id}"));
        let (mut boxes, mut words) = (Vec::new(), Vec::new());
        parts(&group.items, &mut boxes, &mut words);
        boxes[0]
    }

    fn word(&self, text: &str) -> &Words {
        self.words
            .iter()
            .find(|w| w.text == text)
            .unwrap_or_else(|| panic!("no text {text:?} in {:?}", self.words))
    }

    /// The boxes filled with one colour, from left to right.
    fn filled(&self, color: &str) -> Vec<iteru::geom::Rect> {
        let c = iteru::geom::Color::parse(color).unwrap();
        let mut found: Vec<_> = self
            .boxes
            .iter()
            .filter(|(_, fill)| *fill == c)
            .map(|(b, _)| *b)
            .collect();
        found.sort_by(|a, b| a.x.total_cmp(&b.x));
        found
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.01
}

fn brightness(c: iteru::geom::Color) -> f64 {
    (0.299 * f64::from(c.r) + 0.587 * f64::from(c.g) + 0.114 * f64::from(c.b)) / 255.0
}

#[test]
fn a_bar_stops_before_the_days_that_do_not_count() {
    // Three working days from a Wednesday end with Friday. The task after
    // starts on Monday, and the bar does not run through the weekend.
    let c = Chart::of("gantt\n excludes weekends\n A :a, 2024-03-06, 3d\n B :b, after a, 1d");
    let (a, b) = (c.bar("a").0, c.bar("b").0);
    let day = 860.0 / 6.0;
    assert!(close(a.w, 3.0 * day), "{a:?}");
    assert!(close(b.x, a.x + 5.0 * day) && close(b.w, day), "{b:?}");
    // The weekend is shaded, once, from Saturday to Monday.
    let shaded = c.filled("#eeeeee");
    assert_eq!(shaded.len(), 1);
    assert!(close(shaded[0].x, a.x + 3.0 * day) && close(shaded[0].w, 2.0 * day));

    // A weekend that starts on Friday.
    let c = Chart::of(
        "gantt\n excludes weekends\n weekend friday\n A :a, 2024-03-06, 3d\n B :b, after a, 1d",
    );
    let (a, b) = (c.bar("a").0, c.bar("b").0);
    assert!(
        close(a.w, 5.0 * day) && close(b.x, a.x + 5.0 * day),
        "{a:?} {b:?}"
    );
    let shaded = c.filled("#eeeeee");
    assert!(close(shaded[0].x, a.x + 2.0 * day) && close(shaded[0].w, 2.0 * day));

    // A Saturday that counts all the same: only the Sunday is shaded.
    let c = Chart::of(
        "gantt\n excludes weekends\n includes 2024-03-09\n A :a, 2024-03-06, 3d\n B :b, after a, 1d",
    );
    let (a, b) = (c.bar("a").0, c.bar("b").0);
    let day = 860.0 / 5.0;
    assert!(close(a.w, 3.0 * day), "{a:?}");
    assert!(close(b.x, a.x + 3.0 * day) && close(b.w, day), "{b:?}");
    let shaded = c.filled("#eeeeee");
    assert_eq!(shaded.len(), 1);
    assert!(close(shaded[0].x, a.x + 4.0 * day) && close(shaded[0].w, day));

    // A task of more days than are looked at is refused, and says why.
    let e = input_error("gantt\n excludes weekends\n A :2024-01-01, 60y");
    assert!(e.contains("20000 days") && e.starts_with("line 3"), "{e}");
    let e = input_error("gantt\n A :9999-12-31, 1d");
    assert!(e.contains("after the year 9999"), "{e}");
    let e = input_error("gantt\n inclusiveEndDates\n A :9999-12-31, 9999-12-31");
    assert!(e.contains("after the year 9999"), "{e}");
    // A chart of more days than are shaded is drawn without shading, in
    // time.
    let start = Instant::now();
    let c = Chart::of("gantt\n excludes weekends\n A :2000-01-01, 2015-01-01");
    assert!(c.filled("#eeeeee").is_empty());
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[test]
fn the_text_of_a_task_stands_where_it_can_be_read() {
    use iteru::scene::Anchor;
    let c = Chart::of(
        "gantt\n section Things to do\n Long :a, 2024-01-01, 20d\n A text too long for its little bar :b, 2024-01-02, 1d\n Another text too long for a bar :c, 2024-01-20, 1d",
    );
    // On the bar if it fits, after it if there is room, else before it.
    let (on, after, before) = (
        c.word("Long"),
        c.word("A text too long for its little bar"),
        c.word("Another text too long for a bar"),
    );
    let (a, fill) = c.bar("a");
    assert!(on.from > a.x && on.to < a.x + a.w);
    assert!((brightness(on.color) - brightness(fill)).abs() > 0.4);
    let b = c.bar("b").0;
    assert_eq!(after.anchor, Anchor::Start);
    assert!(after.from > b.x + b.w);
    let bar_c = c.bar("c").0;
    assert_eq!(before.anchor, Anchor::End);
    assert!(before.to < bar_c.x);
    assert_eq!(after.color, before.color);
    assert_ne!(after.color, on.color);

    // A text before its bar never reaches into the headings on the left.
    let long = "x".repeat(163);
    let c = Chart::of(&format!(
        "gantt\n section A long heading here ok\n {long} :a, 2024-01-30, 1d\n B :b, 2024-01-01, 1d"
    ));
    let (heading, text) = (c.word("A long heading here ok"), c.word(&long));
    assert!(text.from > heading.to, "{text:?} over {heading:?}");

    // On every theme the text on a bar can be read, whatever the bar is.
    for theme in ["default", "dark", "forest", "neutral", "base"] {
        let c = Chart::of(&format!(
            "%%{{init: {{\"theme\":\"{theme}\"}}}}%%\ngantt\n Plain :a, 2024-01-01, 9d\n Done :done, b, 2024-01-01, 9d\n Active :active, c, 2024-01-01, 9d\n Critical :crit, d, 2024-01-01, 9d\n Both :crit, done, e, 2024-01-01, 9d"
        ));
        for (id, text) in [
            ("a", "Plain"),
            ("b", "Done"),
            ("c", "Active"),
            ("d", "Critical"),
            ("e", "Both"),
        ] {
            let (fill, ink) = (c.bar(id).1, c.word(text).color);
            assert!(
                (brightness(fill) - brightness(ink)).abs() >= 0.4,
                "{theme}: {text} is {ink:?} on {fill:?}"
            );
        }
    }
}

#[test]
fn the_axis_of_a_gantt_chart_has_marks_that_can_be_read() {
    let axis = |c: &Chart| -> Vec<Words> {
        // The texts under the last bar.
        let floor = c.boxes.iter().map(|(b, _)| b.y + b.h).fold(0.0, f64::max);
        let mut found: Vec<Words> = c.words.iter().filter(|w| w.y > floor).cloned().collect();
        found.sort_by(|a, b| a.from.total_cmp(&b.from));
        found
    };
    let texts = |c: &Chart| -> Vec<String> { axis(c).into_iter().map(|w| w.text).collect() };
    // A distance that has room is picked: days, weeks, months, years.
    let c = Chart::of("gantt\n A :2024-03-01, 6d");
    assert_eq!(texts(&c).len(), 7);
    assert_eq!(texts(&c)[0], "2024-03-01");
    let c = Chart::of("gantt\n A :2024-03-01, 60d");
    assert_eq!(texts(&c)[..2], ["2024-03-01", "2024-03-08"]);
    let c = Chart::of("gantt\n A :2024-01-15, 2025-01-15");
    assert_eq!(texts(&c)[..2], ["2024-02-01", "2024-03-01"]);
    let c = Chart::of("gantt\n A :2000-06-01, 2030-01-01");
    assert_eq!(texts(&c)[..2], ["2005-01-01", "2010-01-01"]);
    // Less than two days shows the time, with the day if midnight passes.
    let c = Chart::of("gantt\n dateFormat YYYY-MM-DD HH:mm\n A :2024-03-01 08:00, 6h");
    assert_eq!(texts(&c)[..2], ["08:00", "08:30"]);
    let c = Chart::of("gantt\n dateFormat YYYY-MM-DD HH:mm\n A :2024-03-01 20:00, 8h");
    assert_eq!(texts(&c)[0], "03-01 20:00");
    // Marks of days and weeks count from the day the chart starts, or from
    // the day of the week that is asked for.
    let c =
        Chart::of("gantt\n tickInterval 7day\n axisFormat %-d.%-m.\n A :2024-01-30, 2024-02-20");
    assert_eq!(texts(&c), ["30.1.", "6.2.", "13.2.", "20.2."]);
    let c = Chart::of(
        "gantt\n tickInterval 1week\n weekday monday\n axisFormat %a %d\n A :2024-01-30, 2024-02-20",
    );
    assert_eq!(texts(&c), ["Mon 05", "Mon 12", "Mon 19"]);
    // A plan of whole weeks that starts on a Monday: the marks stand where
    // its parts begin and end, whether or not a distance is asked for.
    for asked in ["", " tickInterval 1week\n", " tickInterval 2week\n"] {
        let c = Chart::of(&format!(
            "gantt\n{asked} Concept :a, 2027-01-04, 2w\n Build :b, after a, 6w\n Test :c, after b, 2w\n Launch :milestone, after c, 0d"
        ));
        let marks = axis(&c);
        for (id, from, to) in [
            ("a", "2027-01-04", "2027-01-18"),
            ("b", "2027-01-18", "2027-03-01"),
            ("c", "2027-03-01", "2027-03-15"),
        ] {
            let bar = c.bar(id).0;
            for (date, x) in [(from, bar.x), (to, bar.x + bar.w)] {
                let mark = marks.iter().find(|w| w.text == date);
                let mark = mark.unwrap_or_else(|| panic!("no mark {date}: {asked:?}"));
                let middle = (mark.from + mark.to) / 2.0;
                assert!((middle - x).abs() < 0.5, "{date}: {middle} and {x}");
            }
        }
    }
    // A chart of one moment has its mark on that day, not on the day before.
    let c = Chart::of("gantt\n tickInterval 1week\n Launch :milestone, 2027-03-15, 0d");
    assert_eq!(texts(&c), ["03-15 00:00"]);
    // Texts that would run into each other are left out, also when the
    // chart asks for more marks than have room for their texts.
    for src in [
        "gantt\n axisFormat %A, %d %B %Y\n tickInterval 1day\n A :2024-03-01, 20d",
        "gantt\n axisFormat %A %B %A %B %A %B %A %B\n A :2024-03-01, 21d",
        "%%{init: {\"gantt\": {\"fontSize\": 96}}}%%\ngantt\n A :2024-03-01, 21d",
    ] {
        let c = Chart::of(src);
        let marks = axis(&c);
        assert!(!marks.is_empty(), "no marks: {src}");
        for pair in marks.windows(2) {
            assert!(pair[0].to <= pair[1].from, "{pair:?}");
        }
    }
    // The marks above the chart say the same as those below it.
    let c = Chart::of("gantt\n topAxis\n A :a, 2024-03-01, 6d");
    let top = c.bar("a").0.y;
    let above: Vec<&Words> = c.words.iter().filter(|w| w.y < top).collect();
    assert_eq!(above.len(), 7);
    assert_eq!(above[0].text, "2024-03-01");
    assert_eq!(texts(&c).len(), 7);

    // The texts of lines down the chart stand under the axis, and in rows
    // where they would meet.
    let c = Chart::of(
        "gantt\n dateFormat YYYY-MM-DD HH:mm\n A :a, 2024-03-01 00:00, 10d\n First stop :vert, 2024-03-05 00:00, 0d\n Second stop :vert, 2024-03-05 06:00, 0d\n Far away :vert, 2024-03-09 00:00, 0d",
    );
    let (first, second, far) = (
        c.word("First stop"),
        c.word("Second stop"),
        c.word("Far away"),
    );
    let dates = c.word("2024-03-01");
    assert!(
        first.y > dates.y && second.y > first.y,
        "{first:?} {second:?}"
    );
    assert_eq!(far.y, first.y);
    let day = 860.0 / 10.0;
    assert!(close(
        (first.from + first.to) / 2.0,
        c.bar("a").0.x + 4.0 * day
    ));
}

#[test]
fn gantt_text_from_the_fourth_review_is_read_as_meant() {
    // The words of the notation, whatever their capitals.
    let m = model(
        "gantt\n Title Plan\n DateFormat DD.MM.YYYY\n AxisFormat %d\n TickInterval 1Week\n Excludes Weekends, Monday\n Weekday Monday\n WEEKEND Friday\n InclusiveEndDates\n TopAxis\n Section One\n T :a, 01.01.2024, 02.01.2024",
    );
    assert_eq!(m["title"], "Plan");
    assert_eq!(m["tick_interval"], "1week");
    assert_eq!(m["week_start"], "monday");
    assert_eq!(m["weekend"], "friday");
    assert_eq!(m["inclusive_end_dates"], true);
    assert_eq!(m["top_axis"], true);
    assert_eq!(m["sections"][0]["label"], "One");
    assert_eq!(m["sections"][0]["tasks"][0]["start"], "2024-01-01");
    draw(
        "gantt\n Excludes Weekends, Monday\n T :a, 2024-01-01, 3d",
        &Limits::default(),
    )
    .unwrap();
    // A task whose text starts with a word of the notation.
    let m =
        model("gantt\n weekend work :b, 2024-01-06, 2d\n weekday shift: 1d\n topAxis repair :1d");
    let tasks = m["sections"][0]["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 3);
    assert_eq!(tasks[0]["label"], "weekend work");
    assert_eq!(tasks[1]["label"], "weekday shift");
    assert_eq!(tasks[2]["label"], "topAxis repair");
    // Days to leave out may be written before the format they are in, and
    // a link before its task. A link may stand in quotes and name several
    // tasks; a call is never kept.
    let m = model(
        "gantt\n excludes 02/01/2024\n click a,b href \"https://example.com/x?y=1\"\n click c href https://example.com/c\n click d call run()\n dateFormat DD/MM/YYYY\n A :a, 01/01/2024, 3d\n B :b, after a, 1d\n C :c, after b, 1d\n D :d, after c, 1d",
    );
    assert_eq!(m["excludes"][0], "2024-01-02");
    let tasks = m["sections"][0]["tasks"].as_array().unwrap();
    assert_eq!(tasks[0]["link"], "https://example.com/x?y=1");
    assert_eq!(tasks[1]["link"], "https://example.com/x?y=1");
    assert_eq!(tasks[2]["link"], "https://example.com/c");
    assert!(tasks[3].get("link").is_none());
    // A link that could do harm, or has a space, is kept out of the scene.
    for link in [
        "javascript:alert(1)",
        "https://a b.example/x y",
        "data:text/html,x",
    ] {
        let scene = draw(
            &format!("gantt\n click a href \"{link}\"\n A :a, 2024-01-01, 3d"),
            &Limits::default(),
        )
        .unwrap();
        assert!(!scene.to_json().contains("\"link\""), "{link}");
    }
    // Names of days and time zones in a date are read over.
    let m = model("gantt\n dateFormat dddd DD MMM YYYY\n A :a, Monday 01 Jan 2024, 3d");
    assert_eq!(m["sections"][0]["tasks"][0]["start"], "2024-01-01");

    // The compact form, from each place a setting can stand in.
    let tasks = " A :a, 2024-01-01, 1d\n B :b, 2024-01-05, 1d\n C :c, 2024-01-09, 1d\n";
    let height = |head: &str| {
        draw(&format!("{head}gantt\n{tasks}"), &Limits::default())
            .unwrap()
            .height
    };
    let plain = height("");
    for head in [
        "---\ndisplayMode: compact\n---\n",
        "---\nconfig:\n  gantt:\n    displayMode: compact\n---\n",
        "%%{init: {\"gantt\": {\"displayMode\": \"compact\"}}}%%\n",
    ] {
        assert!(height(head) < plain - 30.0, "{head}");
    }
    let c = Chart::of(&format!(
        "%%{{init: {{\"gantt\": {{\"barHeight\": 40, \"barGap\": 10}}}}}}%%\ngantt\n{tasks}"
    ));
    assert_eq!(c.bar("a").0.h, 40.0);
    assert_eq!(c.bar("b").0.y - c.bar("a").0.y, 50.0);

    // What is wrong is said in the words of the notation, with its line.
    for (src, line, words) in [
        (
            "gantt\n A :3d",
            2,
            vec!["needs a start", "such as 2024-03-01"],
        ),
        (
            "gantt\n\n tickInterval 1.5week\n A :2024-01-01, 1d",
            3,
            vec!["\"tickInterval\"", "1week"],
        ),
        (
            "gantt\n weekend monday\n A :2024-01-01, 1d",
            2,
            vec!["\"weekend\"", "friday"],
        ),
        (
            "gantt\n excludes someday\n A :2024-01-01, 1d",
            2,
            vec!["someday"],
        ),
        (
            "gantt\n A :2024-01-01, 1d\n excludes weekends monday tuesday wednesday thursday friday",
            3,
            vec!["every day"],
        ),
        (
            "gantt\n dateFormat\n A :2024-01-01, 1d",
            2,
            vec!["needs a value"],
        ),
        (
            "gantt\n A :2024-01-01, 1d\n B :b, 1d",
            3,
            vec!["not a start", "three parts"],
        ),
    ] {
        let e = input_error(src);
        assert!(e.starts_with(&format!("line {line},")), "{src}: {e}");
        for w in words {
            assert!(e.contains(w), "{src}: {e}");
        }
        assert!(
            !e.contains("tick_interval") && !e.contains("\"start\""),
            "{e}"
        );
    }
}

#[test]
fn pie_charts_from_the_fourth_review() {
    // On a dark background the slices can be told apart.
    let mut src = String::from("%%{init: {\"theme\":\"dark\"}}%%\npie\n");
    for i in 0..12 {
        src.push_str(&format!(" \"slice {i}\" : 1\n"));
    }
    let scene = draw(&src, &Limits::default()).unwrap();
    let fills: Vec<iteru::geom::Color> = groups_of(&scene.items, iteru::scene::Role::Node)
        .iter()
        .map(|g| match &g.items[0] {
            iteru::scene::Item::Shape(s) => s.fill.unwrap(),
            _ => panic!("a slice"),
        })
        .collect();
    assert_eq!(fills.len(), 12);
    for (i, a) in fills.iter().enumerate() {
        for b in &fills[i + 1..] {
            let apart = (i32::from(a.r) - i32::from(b.r)).abs()
                + (i32::from(a.g) - i32::from(b.g)).abs()
                + (i32::from(a.b) - i32::from(b.b)).abs();
            assert!(apart >= 40, "{a:?} and {b:?} look the same");
        }
    }
    // A share of half a percent is written as 1%, less is not written.
    let shares = |src: &str| -> Vec<String> {
        let c = Chart::of(src);
        c.words
            .iter()
            .filter(|w| w.text.ends_with('%'))
            .map(|w| w.text.clone())
            .collect()
    };
    assert_eq!(shares("pie\n \"a\" : 199\n \"b\" : 1"), ["100%", "1%"]);
    assert_eq!(shares("pie\n \"a\" : 996\n \"b\" : 4"), ["100%"]);
    // Shares of small slices side by side are not written over each other.
    let mut src = String::from("pie\n \"big\" : 89\n");
    for i in 0..11 {
        src.push_str(&format!(" \"small {i}\" : 1\n"));
    }
    let c = Chart::of(&src);
    let shares: Vec<&Words> = c.words.iter().filter(|w| w.text.ends_with('%')).collect();
    assert!(shares.len() >= 3 && shares.len() < 12, "{}", shares.len());
    for (i, a) in shares.iter().enumerate() {
        for b in &shares[i + 1..] {
            assert!(
                a.to <= b.from || b.to <= a.from || (a.y - b.y).abs() >= 10.0,
                "{a:?} over {b:?}"
            );
        }
    }
    // Values in the legend are short, and nothing has no sign.
    let c = Chart::of("pie showData\n \"tiny\" : 0.000000000000001\n \"none\" : -0\n \"some\" : 2");
    assert!(
        c.words.iter().any(|w| w.text == "tiny [1e-15]"),
        "{:?}",
        c.words
    );
    assert!(c.words.iter().any(|w| w.text == "none [0]"));
    assert!(c.scene.width < 800.0);
    // A comment after a slice is dropped.
    assert_eq!(
        model("pie\n \"Dogs\" : 386 %% note")["slices"][0]["value"],
        386.0
    );
}

#[test]
fn characters_that_turn_text_around_stay_out_of_the_svg() {
    for src in [
        "pie title \u{202e}evil\u{85}x\n \"a\u{2066}b\u{2069}\" : 1",
        "gantt\n title a\u{202d}b\n T\u{202a}x\u{202c} :2024-01-01, 1d",
        "flowchart TD\n A[\"x\u{202e}y\u{9f}z\"]",
    ] {
        let svg = draw(src, &Limits::default()).unwrap().to_svg();
        for bad in [
            '\u{202a}', '\u{202c}', '\u{202d}', '\u{202e}', '\u{2066}', '\u{2069}', '\u{85}',
            '\u{9f}',
        ] {
            assert!(
                !svg.contains(bad),
                "U+{:04X} in the SVG of {src:?}",
                bad as u32
            );
        }
    }
}

// --- What the fifth review found: XY, quadrant and radar charts --------------

/// The boxes of the shapes of the groups with a role, by the name of the group.
fn shapes_of(
    scene: &iteru::Scene,
    role: iteru::scene::Role,
) -> Vec<(String, Vec<iteru::geom::Rect>)> {
    groups_of(&scene.items, role)
        .iter()
        .map(|g| {
            let boxes = g
                .items
                .iter()
                .filter_map(|i| match i {
                    iteru::scene::Item::Shape(s) => s.geom.bounds(),
                    _ => None,
                })
                .collect();
            (g.id.clone().unwrap_or_default(), boxes)
        })
        .collect()
}

/// The boxes of the texts of the groups with a role, by the name of the group.
fn texts_of(
    scene: &iteru::Scene,
    role: iteru::scene::Role,
) -> Vec<(String, Vec<iteru::geom::Rect>)> {
    groups_of(&scene.items, role)
        .iter()
        .map(|g| {
            let boxes = g
                .items
                .iter()
                .filter_map(|i| match i {
                    iteru::scene::Item::Text(t) => Some(t.bounds()),
                    _ => None,
                })
                .collect();
            (g.id.clone().unwrap_or_default(), boxes)
        })
        .collect()
}

fn overlap(a: &iteru::geom::Rect, b: &iteru::geom::Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

#[test]
fn an_end_of_the_value_axis_that_is_given_stays() {
    let limits = Limits::default();
    // The lower end above all values: it was drawn as the upper end.
    let texts = |src: &str| {
        read_xml(&draw(src, &limits).unwrap().to_svg())
            .unwrap()
            .text
    };
    let t = texts(
        r#"{"iteru":1,"kind":"xychart","y_axis":{"min":100},"series":[{"type":"line","values":[1,5,10]}]}"#,
    );
    assert!(
        t.contains("100") && !t.contains(" 10 ") && !t.contains("50"),
        "{t}"
    );
    // The upper end below all values: the bars had no height at all, and
    // the axis ran from -100 to 0. Now it ends at -100 and starts lower.
    let scene = draw(
        r#"{"iteru":1,"kind":"xychart","y_axis":{"max":-100},"series":[{"type":"bar","name":"b","values":[1,5,10]}]}"#,
        &limits,
    )
    .unwrap();
    let t = read_xml(&scene.to_svg()).unwrap().text;
    assert!(t.contains("-100") && !t.contains("-50"), "{t}");
    // One end of the x-axis alone says nothing and is refused.
    let e = input_error(
        r#"{"iteru":1,"kind":"xychart","x_axis":{"min":5},"series":[{"type":"bar","values":[1,2]}]}"#,
    );
    assert!(e.contains("/x_axis") && e.contains("only one"), "{e}");
    // Ends too close together to tell apart are refused, not moved.
    let e = input_error(
        r#"{"iteru":1,"kind":"xychart","y_axis":{"min":1e-320,"max":2e-320},"series":[]}"#,
    );
    assert!(e.contains("/y_axis"), "{e}");
    // The numbers of one axis are written in one way, without noise.
    let t =
        texts(r#"{"iteru":1,"kind":"xychart","series":[{"type":"line","values":[-1e15,1e15]}]}"#);
    assert!(
        t.contains("5e14") && t.contains("-1e15") && !t.contains("500000000000000"),
        "{t}"
    );
    let t = texts(
        r#"{"iteru":1,"kind":"xychart","series":[{"type":"line","values":[1e-300,2e-300]}]}"#,
    );
    assert!(!t.contains("99999") && !t.contains("0.000000000"), "{t}");
}

#[test]
fn xy_text_from_the_fifth_review_is_read_as_meant() {
    // Keywords in any case.
    let m = model("xychart-beta\n X-AXIS [a, b]\n Y-Axis 0 --> 5\n Line [1, 2]\n BAR [2, 1]\n");
    assert_eq!(m["series"][0]["type"], "line");
    assert_eq!(m["series"][1]["type"], "bar");
    assert_eq!(m["x_axis"]["categories"][1], "b");
    // An apostrophe in a name is a letter; a quote at the start is a quote.
    let m = model("xychart\n x-axis [Don't, 'b, c', d\"e]\n line [1, 2, 3]\n");
    assert_eq!(
        m["x_axis"]["categories"],
        serde_json::json!(["Don't", "b, c", "d\"e"])
    );
    // A second line for an axis adds to the first.
    let m = model(
        "xychart\n x-axis \"T\" [a]\n x-axis [b, c]\n y-axis 0 --> 1\n y-axis \"only title\"\n line [1, 2]\n",
    );
    assert_eq!(m["x_axis"]["title"], "T");
    assert_eq!(m["x_axis"]["categories"], serde_json::json!(["b", "c"]));
    assert_eq!(m["y_axis"]["title"], "only title");
    assert_eq!(
        (m["y_axis"]["min"].as_f64(), m["y_axis"]["max"].as_f64()),
        (Some(0.0), Some(1.0))
    );
    // A range that runs down is refused in words of the notation.
    let e = input_error("xychart\n y-axis 10 --> 0\n line [1]\n");
    assert!(
        e.contains("line 2") && !e.contains("\"min\"") && !e.contains("\"max\""),
        "{e}"
    );
}

#[test]
fn values_on_bars_do_not_run_into_each_other() {
    let limits = Limits::default();
    let mut src = String::from(
        "---\nconfig:\n  xyChart:\n    showDataLabel: true\n---\nxychart\n x-axis [a,b,c,d,e,f,g,h,i,j,k,l]\n",
    );
    src.push_str(" bar \"one\" [4000000,3975000,1234567.5,-300000,5,6,7,8,9,10,11,12]\n");
    src.push_str(" bar \"two\" [3975000,4000000,2234567.5,-200000,5,6,7,8,9,10,11,12]\n");
    let scene = draw(&src, &limits).unwrap();
    let texts = texts_of(&scene, iteru::scene::Role::Node);
    let all: Vec<iteru::geom::Rect> = texts.iter().flat_map(|(_, t)| t.clone()).collect();
    for (i, a) in all.iter().enumerate() {
        for b in &all[i + 1..] {
            assert!(!overlap(a, b), "{a:?} and {b:?} overlap");
        }
    }
    // Short values on the same bars are still written.
    assert!(read_xml(&scene.to_svg()).unwrap().text.contains("12"));

    // Bars far thinner than can be seen are drawn as one for each unit of
    // width: the picture is the same and far smaller.
    let values: Vec<String> = (0..100_000).map(|i| ((i % 100) - 30).to_string()).collect();
    let src = format!("xychart\n bar [{}]\n", values.join(","));
    let svg = draw(&src, &limits).unwrap().to_svg();
    assert!(svg.len() < 400_000, "{} bytes", svg.len());
    assert!(svg.matches("<rect").count() > 300);
}

#[test]
fn quadrant_text_from_the_fifth_review_is_read_as_meant() {
    // Brackets and colons inside a quoted text; keywords in any case.
    let m = model(
        "quadrantChart\n \"c[1]: d\": [0.1, 0.2]\n \"e\":::k: [0.3, 0.4]\n QUADRANT-1 Top\n X-Axis low --> high\n ClassDef k color: red\n",
    );
    assert_eq!(m["points"][0]["label"], "c[1]: d");
    assert_eq!(m["points"][1]["label"], "e");
    assert_eq!(m["points"][1]["classes"][0], "k");
    assert_eq!(m["top_right"], "Top");
    assert_eq!(m["x_axis"]["high"], "high");
    assert!(m["classes"]["k"].is_object());
    // A class nobody described changes nothing and is no error.
    let limits = Limits::default();
    draw("quadrantChart\n A:::nope: [0.5, 0.5]\n", &limits).unwrap();
    // Sizes that are too large are refused where they are written, in the
    // words of the notation.
    let e = input_error("quadrantChart\n classDef big radius: 500\n");
    assert!(
        e.contains("line 2") && e.contains("radius is at most 200"),
        "{e}"
    );
    let e = input_error("quadrantChart\n A: [0.5, 0.5] stroke-width: 500px\n");
    assert!(
        e.contains("line 2") && e.contains("stroke-width is at most 100"),
        "{e}"
    );
    assert!(!e.contains("thickness"), "{e}");
}

#[test]
fn the_texts_of_points_keep_clear() {
    let limits = Limits::default();
    let scene = draw(
        "quadrantChart\n quadrant-1 Expand\n quadrant-2 Promote\n quadrant-3 Evaluate\n quadrant-4 Improve\n x-axis Low --> High\n y-axis Bad --> Good\n Left edge: [0, 0.5]\n Right edge: [1, 0.5]\n Bottom: [0.5, 0]\n Top: [0.5, 1]\n Under a title: [0.25, 0.97]\n Twin one: [0.7, 0.3]\n Twin two: [0.7, 0.3]\n Big: [0.75, 0.02] radius: 60\n",
        &limits,
    )
    .unwrap();
    let points = texts_of(&scene, iteru::scene::Role::Node);
    let titles = texts_of(&scene, iteru::scene::Role::Cluster);
    let frame = shapes_of(&scene, iteru::scene::Role::Cluster)
        .iter()
        .flat_map(|(_, b)| b.clone())
        .reduce(|a, b| a.union(&b))
        .unwrap();
    let all: Vec<(String, iteru::geom::Rect)> = points
        .iter()
        .flat_map(|(n, t)| t.iter().map(move |b| (n.clone(), *b)))
        .collect();
    assert_eq!(all.len(), 8);
    for (i, (name, a)) in all.iter().enumerate() {
        // Inside the chart, so not over the texts of the axes.
        assert!(
            a.x >= frame.x - 0.5 && a.x + a.w <= frame.x + frame.w + 0.5,
            "{name}: {a:?} leaves {frame:?}"
        );
        assert!(
            a.y >= frame.y - 0.5 && a.y + a.h <= frame.y + frame.h + 0.5,
            "{name}: {a:?}"
        );
        for (other, b) in &all[i + 1..] {
            assert!(!overlap(a, b), "{name} and {other} overlap");
        }
        for (title, boxes) in &titles {
            for b in boxes {
                assert!(!overlap(a, b), "{name} runs into the title {title}");
            }
        }
    }
}

#[test]
fn radar_charts_from_the_fifth_review() {
    let limits = Limits::default();
    // A scale that starts above every value showed nothing and said nothing.
    let e = input_error("radar-beta\n axis A\n axis B\n curve c{1,2}\n min 5\n");
    assert!(
        e.contains("line 5") && e.contains("above every value"),
        "{e}"
    );
    let e = input_error(
        r#"{"iteru":1,"kind":"radar","axes":["a","b","c"],"min":3.5,"series":[{"name":"s","values":[1,2,3]}]}"#,
    );
    assert!(e.contains("/min"), "{e}");
    // An end that is not above the start names its line and uses no JSON word.
    let e = input_error("radar-beta\n axis A\n curve c{1}\n max 0\n");
    assert!(e.contains("line 4") && !e.contains("\"min\""), "{e}");
    // A wrong number of values is said in the words of the notation.
    let e = input_error("radar-beta\n axis A, B\n curve j{1}\n");
    assert!(e.contains("curve \"j\"") && !e.contains("series"), "{e}");
    // Values below nothing: the scale starts at the lowest of them, so
    // that the curves can be told apart.
    let scene = draw(
        "radar-beta\n axis A,B,C,D\n curve c1{-5,5,-10,10}\n curve c2{0,0,0,0}\n graticule polygon\n",
        &limits,
    )
    .unwrap();
    let curves = shapes_of(&scene, iteru::scene::Role::Node);
    let (c1, c2) = (curves[0].1[0], curves[1].1[0]);
    // From -10 at the middle to 10 at the rim: -5 is a quarter of the way.
    assert!(close(c1.w, 437.5) && close(c1.h, 62.5), "{c1:?}");
    assert!(
        c2.w > 100.0 && close(c2.w, c2.h),
        "zero is not the middle: {c2:?}"
    );
    // All the same and nothing at all still draw.
    for body in [
        r#""axes":["a","b","c"],"series":[{"name":"s","values":[0,0,0]}]"#,
        r#""axes":["a","b","c"],"min":2,"series":[{"name":"s","values":[2,2,2]}]"#,
        r#""axes":["a","b","c"],"series":[{"name":"s","values":[-3,-3,-3]}]"#,
    ] {
        let svg = draw(&format!(r#"{{"iteru":1,"kind":"radar",{body}}}"#), &limits)
            .unwrap()
            .to_svg();
        assert!(!svg.contains("NaN") && !svg.contains("inf"));
    }
}

#[test]
fn messages_from_the_fifth_review_can_be_understood() {
    // A text that is too long names its line and what it is, not a path.
    let long = "x".repeat(5000);
    for (src, words) in [
        (
            format!("quadrantChart\n\n quadrant-1 {long}\n"),
            "\"quadrant-1\"",
        ),
        (
            format!("quadrantChart\n a: [0,0]\n {long}: [0.5,0.5]\n"),
            "point 2",
        ),
        (format!("radar-beta\n axis a[\"{long}\"]\n"), "axis 1"),
        (format!("xychart\n x-axis [a, {long}]\n"), "x-axis"),
    ] {
        match iteru::read(&src, &Limits::default()) {
            Err(Error::Limit(m)) => {
                assert!(m.contains(words) && !m.contains(" at /"), "{m}");
            }
            other => panic!("expected a limit, got {:?}", other.map(|_| ())),
        }
    }
    match iteru::read(
        &format!("quadrantChart\n a: [0,0]\n {long}: [0.5,0.5]\n"),
        &Limits::default(),
    ) {
        Err(Error::Limit(m)) => assert!(m.starts_with("line 3: "), "{m}"),
        other => panic!("expected a limit, got {:?}", other.map(|_| ())),
    }
    // JSON: no names of types of the programming language.
    let e =
        input_error(r#"{"iteru":1,"kind":"quadrant","points":[{"label":"a","x":"0.5","y":0}]}"#);
    assert!(e.contains("expected a number") && !e.contains("f64"), "{e}");
    let e = input_error(r#"{"iteru":1,"kind":"packet","fields":[{"label":"a","bits":"8"}]}"#);
    assert!(e.contains("whole number") && !e.contains("u32"), "{e}");
    // Half see-through is written as a half.
    let svg = draw("quadrantChart\n A: [0.5, 0.5]\n", &Limits::default())
        .unwrap()
        .to_svg();
    assert!(!svg.contains("0.502"));
    let svg = draw(
        r#"{"iteru":1,"kind":"quadrant","points":[{"label":"a","x":0.5,"y":0.5,"style":{"opacity":0.5}}]}"#,
        &Limits::default(),
    )
    .unwrap()
    .to_svg();
    assert!(svg.contains("fill-opacity=\"0.5\""), "{svg}");
    // A title is read like a label: tags are dropped.
    let svg = draw(
        "xychart\n title \"T<script>alert(1)</script> and <b>bold</b>\"\n line [1,2]\n",
        &Limits::default(),
    )
    .unwrap()
    .to_svg();
    let text = read_xml(&svg).unwrap().text;
    assert!(
        text.contains("bold") && !text.contains("alert") && !text.contains("<b>"),
        "{text}"
    );
    // Texts are no larger than the chart can hold.
    let scene = draw(
        r#"{"iteru":1,"kind":"quadrant","config":{"quadrantChart":{"chartWidth":100,"chartHeight":100,"quadrantLabelFontSize":96,"pointLabelFontSize":96}},"top_left":"A","points":[{"label":"p","x":0.5,"y":0.5}]}"#,
        &Limits::default(),
    )
    .unwrap();
    assert!(
        scene.width < 400.0 && scene.height < 400.0,
        "{} x {}",
        scene.width,
        scene.height
    );
}

// --- The sixth review --------------------------------------------------------

fn svg_of(src: &str) -> String {
    let limits = Limits::default();
    let doc = iteru::read(src, &limits).unwrap_or_else(|e| panic!("{e}: {src}"));
    iteru::render(&doc, &limits).unwrap().to_svg()
}

fn error_of(src: &str) -> String {
    iteru::read(src, &Limits::default())
        .map(|_| ())
        .expect_err(src)
        .to_string()
}

#[test]
fn amounts_keep_their_digits_and_lose_the_noise() {
    let svg = svg_of("sankey\nA,B,123456789012\nA,C,1\n");
    assert!(
        svg.contains(">A 123456789013<") && svg.contains(">B 123456789012<"),
        "{svg}"
    );
    let svg = svg_of("sankey\nA,B,0.1\nA,C,0.2\n");
    assert!(svg.contains(">A 0.3<"), "{svg}");
    let svg = svg_of("sankey\nA,B,1e15\nA,C,1e15\n");
    assert!(
        svg.contains(">A 2000000000000000<") && svg.contains(">B 1000000000000000<"),
        "{svg}"
    );
    let parts = "treemap\n\"G\"\n  \"a\": 0.1\n  \"b\": 0.2\n  \"c\": 0.07\n";
    assert!(svg_of(parts).contains(">0.37<"));
    let svg = svg_of(&format!(
        "---\nconfig:\n  treemap:\n    valueFormat: \"%\"\n---\n{parts}"
    ));
    assert!(svg.contains(">37%<") && svg.contains(">7%<"), "{svg}");
}

#[test]
fn a_tile_deep_inside_many_groups_is_still_seen() {
    for deep in [14, 31] {
        let mut src = String::from("treemap\n");
        for i in 0..deep {
            src.push_str(&format!("{}\"G{i}\"\n", " ".repeat(i)));
        }
        src.push_str(&format!("{}\"leaf\": 5\n", " ".repeat(deep)));
        let svg = svg_of(&src);
        let leaf = svg
            .split("data-id=\"leaf\"")
            .nth(1)
            .expect("the tile is drawn");
        let number = |key: &str| -> f64 {
            let at = leaf.find(&format!(" {key}=\"")).unwrap() + key.len() + 3;
            leaf[at..].split('"').next().unwrap().parse().unwrap()
        };
        assert!(number("width") > 100.0 && number("height") > 5.0, "{deep}");
    }
}

#[test]
fn what_has_no_size_is_not_drawn_in_a_treemap() {
    let svg = svg_of("treemap\n\"A\": 10\n\"Z\": 0\n\"Empty\"\n");
    assert!(svg.contains("\"A\"") && !svg.contains("\"Z\"") && !svg.contains("Empty"));
    assert!(!svg_of("treemap\n\"A\": 0\n\"B\": 0\n").contains("data-id"));
}

#[test]
fn every_person_of_a_step_has_a_dot() {
    let people: Vec<String> = (0..30).map(|i| format!("P{i}")).collect();
    let svg = svg_of(&format!("journey\n  One: 5: {}\n", people.join(", ")));
    let step = svg.split("data-id=\"One\"").nth(1).unwrap();
    assert!(
        step.matches("<ellipse").count() + step.matches("<circle").count() >= 30,
        "{step}"
    );
}

#[test]
fn the_bars_of_a_sankey_keep_to_its_height() {
    let mut src = String::from("sankey\n");
    for i in 0..60 {
        src.push_str(&format!("S,T{i},{}\n", if i == 0 { 100_000 } else { 1 }));
    }
    let limits = Limits::default();
    let doc = iteru::read(&src, &limits).unwrap();
    let scene = iteru::render(&doc, &limits).unwrap();
    assert!(scene.height < 520.0, "{}", scene.height);
}

#[test]
fn names_in_a_sankey_are_plain_text() {
    let svg = svg_of(
        "---\nconfig:\n  sankey:\n    prefix: \"<b>\"\n---\nsankey\n<script>x</script>,b,3\naccDescr: a,b,4\n",
    );
    assert!(
        svg.contains("&lt;script&gt;x&lt;/script&gt; &lt;b&gt;3"),
        "{svg}"
    );
    assert!(!svg.contains("font-weight"));
    assert!(svg.contains(">accDescr: a &lt;b&gt;4<"), "{svg}");
    // Without two more fields the line is what the keyword says.
    let doc = iteru::read("sankey\naccDescr: Some flows\na,b,1\n", &Limits::default()).unwrap();
    assert_eq!(doc.meta.acc_descr.as_deref(), Some("Some flows"));
}

#[test]
fn a_circle_of_flows_names_its_way_and_its_line() {
    let e = error_of("sankey\nx,A,1\nA,B,1\nB,C,1\nC,A,1\nC,z,1\n");
    assert!(
        e.contains("line 5") && e.contains("A -> B -> C -> A"),
        "{e}"
    );
}

#[test]
fn a_part_with_a_value_and_parts_is_refused_where_the_part_stands() {
    let e = error_of("treemap\n\"G\"\n\t\t\"a\": 1\n        \"b\": 2\n");
    assert!(
        e.contains("line 4") && e.contains("\"a\"") && e.contains("tab"),
        "{e}"
    );
    let e = error_of(r#"{"iteru":1,"kind":"treemap","nodes":[{"label":" ","value":3}]}"#);
    assert!(
        e.contains("/nodes/0/label") && e.contains("needs a name"),
        "{e}"
    );
    let e = error_of("treemap\n\"G\"\n  \"a\": -1\n");
    assert!(e.contains("part \"G\", part \"a\""), "{e}");
}

#[test]
fn a_ticket_cannot_change_where_a_link_leads() {
    let link = |base: &str, ticket: &str| -> Option<String> {
        let src = format!(
            r##"{{"iteru":1,"kind":"kanban","config":{{"kanban":{{"ticketBaseUrl":"{base}"}}}},"columns":[{{"label":"a","tasks":[{{"label":"b","ticket":"{ticket}"}}]}}]}}"##
        );
        let limits = Limits::default();
        let doc = iteru::read(&src, &limits).unwrap();
        let json = iteru::render(&doc, &limits).unwrap().to_json();
        json.split("\"link\":\"")
            .nth(1)
            .map(|r| r.split('"').next().unwrap().to_string())
    };
    assert_eq!(link("https://good.test#TICKET#", "@evil.test/"), None);
    assert_eq!(link("https://good.test#TICKET#", ".evil.test"), None);
    assert_eq!(link("#TICKET#", "https://evil.test/"), None);
    assert_eq!(
        link("https://good.test/t/#TICKET#", "../../a?x=1#b").as_deref(),
        Some("https://good.test/t/..%2F..%2Fa%3Fx%3D1%23b")
    );
    assert_eq!(
        link("https://good.test/t/#TICKET#", "MC-1").as_deref(),
        Some("https://good.test/t/MC-1")
    );
}

// --- What the seventh review found ---------------------------------------------

use iteru::scene::{Geom, Item, Role};

fn scene_of(src: &str) -> iteru::Scene {
    draw(src, &Limits::default()).unwrap_or_else(|e| panic!("{e}\n{src}"))
}

/// The boxes of all texts of groups with a role.
fn all_texts(scene: &iteru::Scene, role: Role) -> Vec<iteru::geom::Rect> {
    let all = texts_of(scene, role);
    all.into_iter().flat_map(|(_, boxes)| boxes).collect()
}

#[test]
fn lists_of_names_may_have_spaces_and_quotes() {
    for (head, name) in [
        (
            "requirementDiagram\nelement a {\n}\nelement b {\n}",
            "elements",
        ),
        ("flowchart TB\na --> b", "nodes"),
        ("erDiagram\na ||--|| b : x", "entities"),
        ("usecase\na(A)\nb(B)\n", "usecases"),
    ] {
        let doc = model(&format!(
            "{head}\nstyle a, b fill:#ff0000\nclassDef hot , cold stroke:#00ff00\nclass a ,b hot"
        ));
        for i in 0..2 {
            let it = &doc[name][i];
            assert!(it["style"]["fill"].is_string(), "{head}: {it}");
            assert_eq!(it["classes"][0], "hot", "{head}: {it}");
        }
        assert!(doc["classes"]["cold"].is_object(), "{head}");
    }
    let doc = model(
        "requirementDiagram\nelement \"login page\" {\n}\nstyle \"login page\" fill:#f00\nclass \"login page\" c",
    );
    assert!(doc["elements"][0]["style"]["fill"].is_string());
    assert_eq!(doc["elements"][0]["classes"][0], "c");
}

#[test]
fn remarks_at_the_end_of_a_line_are_left_out() {
    let doc = model(
        "architecture-beta\nservice a(server)[A] %% one\nservice b %% two\na:R -- L:b %% three",
    );
    assert_eq!(doc["edges"].as_array().unwrap().len(), 1);
    let doc =
        model("cynefin-beta\ncomplex %% c\n\"50 %% off\" %% d\ncomplex --> clear : \"x\" %% e");
    assert_eq!(doc["complex"][0], "50 %% off");
    assert_eq!(doc["transitions"][0]["label"], "x");
    let doc = model("treeView-beta\na %% b\n\"c %% d\"");
    assert_eq!(doc["nodes"][0]["label"], "a");
    assert_eq!(doc["nodes"][1]["label"], "c %% d");
    let doc = model("venn-beta\nset A %% c\nset B:3 %% d");
    assert_eq!(doc["sets"][1]["size"], 3.0);
}

#[test]
fn spaces_in_the_names_of_a_tree_are_all_shown() {
    let svg = svg_of("treeView-beta\n\"x  y.txt\"");
    assert!(svg.contains("x \u{a0}y.txt"), "{svg}");
}

#[test]
fn c4_text_says_what_is_wrong_with_it() {
    let e = error_of("C4Context\nSystem(a, \"b\", $descrr=\"x\")");
    assert!(e.contains("$descrr") && e.contains("descr\""), "{e}");
    let e = error_of("C4Context\nSystem(a, \"b\")\nUpdateElementStyle(a, $bgColor=\"nocolor\")");
    assert!(e.contains("not a colour") && e.contains("line 3"), "{e}");
    let doc = model(
        "C4Deployment\nBoundary(b, \"B\", \"t\", \"tags\", \"https://b.test\") {\nSystem_Boundary(c, \"C\", \"tags\", \"https://c.test\") {\nDeployment_Node(d, \"D\", \"t\", \"x\", \"s\", \"tags\", \"https://d.test\") {\nSystem(a, \"A\")\n}\n}\n}",
    );
    for (i, link) in ["https://b.test", "https://c.test", "https://d.test"]
        .iter()
        .enumerate()
    {
        assert_eq!(doc["boundaries"][i]["link"], *link);
    }
    let e = error_of("architecture-beta\nservice a\nservice b\na{group}:R -- L:b");
    assert!(e.contains("{group}") && !e.contains("fromGroup"), "{e}");
    let e = error_of(r#"{"iteru":1,"kind":"venn","sets":[{"id":"a","size":1e308}]}"#);
    assert!(e.contains("at most"), "{e}");
}

#[test]
fn texts_on_lines_cover_nothing() {
    // Two edges between the same sides, and one past the heading of a group.
    let scene = scene_of(
        "architecture-beta\nservice a(server)[A]\nservice b(server)[B]\na:R -[one]-> L:b\na:R -[two]-> L:b",
    );
    let t = all_texts(&scene, Role::EdgeLabel);
    assert_eq!(t.len(), 2);
    assert!(!overlap(&t[0], &t[1]));
    let lines: Vec<_> = (groups_of(&scene.items, Role::Edge).iter())
        .map(|g| points_on(&g.items))
        .collect();
    assert_ne!(lines[0], lines[1]);
    let scene = scene_of(
        "architecture-beta\nservice u(internet)[Users]\ngroup g(cloud)[A fairly long title here]\nservice s(server)[S] in g\nu:B -[HTTPS requests]-> T:s",
    );
    let label = all_texts(&scene, Role::EdgeLabel)[0];
    for heading in all_texts(&scene, Role::Cluster) {
        assert!(!overlap(&label, &heading));
    }

    let scene = scene_of(
        "cynefin-beta\ncomplex --> clear : \"diag one\"\nclear --> complex : \"diag two\"\ncomplicated --> chaotic : \"other diagonal\"\nconfusion --> complex : \"c1\"\nconfusion --> complicated : \"c2\"\nchaotic --> confusion : \"c3\"",
    );
    let t = all_texts(&scene, Role::EdgeLabel);
    assert_eq!(t.len(), 6);
    for (i, a) in t.iter().enumerate() {
        assert!(t[i + 1..].iter().all(|b| !overlap(a, b)), "{t:?}");
    }

    // The text of a relation from a boundary stands on what is drawn.
    let scene = scene_of(
        "C4Context\nSystem_Boundary(b, \"Sys\") {\nSystem(x, \"X\")\nSystem(y, \"Y\")\n}\nSystem(z, \"Z\")\nSystem(q, \"Q\")\nRel(q, y, \"in\")\nRel(x, y, \"xy\")\nRel(b, z, \"from boundary\")",
    );
    let frame = shapes_of(&scene, Role::Cluster)[0].1[0];
    let t = all_texts(&scene, Role::EdgeLabel);
    let m = t[2].center();
    assert!(
        m.x < frame.x || m.x > frame.x + frame.w || m.y < frame.y || m.y > frame.y + frame.h,
        "{m:?} {frame:?}"
    );
}

#[test]
fn names_in_a_venn_diagram_keep_clear() {
    let scene =
        scene_of("venn-beta\nset A[\"Alpha\"]:100\nset B[\"Beta\"]:5\nunion A,B[\"inner\"]:5");
    let mut t = Vec::new();
    for g in &scene.items {
        if let Item::Group(g) = g {
            t.extend(g.items.iter().filter_map(|i| match i {
                Item::Text(t) => Some(t.bounds()),
                _ => None,
            }));
        }
    }
    assert_eq!(t.len(), 3);
    for (i, a) in t.iter().enumerate() {
        assert!(t[i + 1..].iter().all(|b| !overlap(a, b)), "{t:?}");
    }
    let svg = svg_of("venn-beta\nset A:100\nset C[\"Gamma with a long name\"]:2");
    assert!(svg.contains(">Gamma with a long name<"), "{svg}");
}

#[test]
fn the_head_of_the_fish_keeps_clear_of_the_bones() {
    let scene = scene_of(
        "ishikawa-beta\nA problem whose name is long enough to take four lines or even more in the head\n  A\n  Measurement",
    );
    let boxes = shapes_of(&scene, Role::Node);
    let (head, bones) = boxes.split_last().unwrap();
    for (name, b) in bones {
        assert!(!overlap(&head.1[0], &b[0]), "{name}");
    }
}

#[test]
fn heads_point_at_what_they_stand_on() {
    let scene = scene_of(
        "flowchart TB\na1 & a2 & a3 & a4 & a5 & a6 --> db[(Data base)]\nx[(Wide and round)] --> a1 & a6",
    );
    for g in groups_of(&scene.items, Role::Edge) {
        let head = g.items.iter().rev().find_map(|i| match i {
            Item::Shape(s) if s.fill.is_some() => match &s.geom {
                Geom::Polygon { points } => Some(points.clone()),
                _ => None,
            },
            _ => None,
        });
        let h = head.expect("an edge has a head");
        // The tip is below the middle of its base.
        let mid = ((h[1].x + h[2].x) / 2.0, (h[1].y + h[2].y) / 2.0);
        assert!((h[0].x - mid.0).abs() < 0.2 * (h[0].y - mid.1), "{h:?}");
    }
}

#[test]
fn a_text_can_be_read_on_a_fill_of_its_own() {
    for src in [
        "flowchart TB\na\nstyle a fill:#ffcc66",
        "requirementDiagram\nelement a {\n}\nstyle a fill:#ffcc66",
    ] {
        let scene = scene_of(&format!("%%{{init: {{\"theme\": \"dark\"}}}}%%\n{src}"));
        for g in groups_of(&scene.items, Role::Node) {
            for i in &g.items {
                if let Item::Text(t) = i {
                    for r in &t.runs {
                        assert!(brightness(r.color) < 0.3, "{src}: {:?}", r.color);
                    }
                }
            }
        }
    }
}

#[test]
fn a_subgraph_named_before_it_is_written_counts_once() {
    let limits = Limits {
        max_nodes: 4,
        ..Limits::default()
    };
    let src = "flowchart TB\ng --> h\nsubgraph g\na\nend\nsubgraph h\nb\nend\ng --> h";
    draw(src, &limits).unwrap();
    is_limit(draw(&format!("{src}\nc"), &limits), "nodes");
}

/// The data a diagram of YAML was read as.
fn yaml_of(text: &str) -> serde_json::Value {
    model(&format!("yaml-beta\n{text}"))["data"].clone()
}

#[test]
fn long_lists_of_names_with_long_styles_are_read_quickly() {
    let names: Vec<String> = (0..1900).map(|i| format!("n{i}")).collect();
    let names = names.join(",");
    let css = "fill:#f96,".repeat(60_000);
    let classes = "c ".repeat(300_000);
    let mut all = Vec::new();
    for (head, tail) in [
        ("usecase-beta", ""),
        ("yaml-beta", "\na: 1"),
        ("json-beta", "\n{\"a\": 1}"),
        ("requirementDiagram", ""),
        ("flowchart TB", ""),
        ("stateDiagram-v2", ""),
        ("classDiagram", ""),
        ("erDiagram", ""),
    ] {
        all.push(format!("{head}\nclassDef {names} {css}{tail}"));
        all.push(format!("{head}\nstyle {names} {css}{tail}"));
        all.push(format!("{head}\nclass {names} {classes}{tail}"));
        all.push(format!(
            "{head}\nclass {names} {}{tail}",
            "c".repeat(600_000)
        ));
    }
    all.push(format!("classDiagram\ncssClass \"{names}\" {classes}"));
    let people: Vec<String> = (0..60_000).map(|i| format!("a{}", i % 1000)).collect();
    all.push(format!("zenuml\n{}", people.join(" ")));
    all.push(format!("zenuml\n{}", "return (\n".repeat(90_000)));
    all.push(format!("flowchart TB\n{}", "A@{ {}\n".repeat(90_000)));
    all.push(format!("flowchart TB\nA@{{ {} }}", "' \" ".repeat(200_000)));
    for src in all {
        let start = Instant::now();
        let _ = iteru::read(&src, &Limits::default());
        let took = start.elapsed();
        assert!(took < Duration::from_secs(5), "{took:?}: {}", &src[..40]);
    }
}

#[test]
fn yaml_is_read_as_yaml() {
    use serde_json::json;
    for (text, want) in [
        (
            "a: &b {x: 1}\nc: {<<: *b, y: 2}",
            json!({"a": {"x": 1}, "c": {"y": 2, "x": 1}}),
        ),
        (
            "a: {x: foo # no\n  , y: 2}",
            json!({"a": {"x": "foo", "y": 2}}),
        ),
        ("--- [1, 2]", json!([1, 2])),
        ("--- |\n a\n b\n", json!("a\nb\n")),
        ("--- # remark\na: 1\n...\n", json!({"a": 1})),
        ("&k a: 1\nb: *k", json!({"a": 1, "b": "a"})),
        (
            "a: &q\n  &r s: 1\nb: *q\nc: *r",
            json!({"a": {"s": 1}, "b": {"s": 1}, "c": "s"}),
        ),
        ("a: |+\n  x\n", json!({"a": "x\n"})),
        ("a: |+\n  x\n\nb: 1", json!({"a": "x\n\n", "b": 1})),
        (
            "a: |\n  %% stays\n  b\n%% gone\nc: [1,\n%% gone\n 2]",
            json!({"a": "%% stays\nb\n", "c": [1, 2]}),
        ),
        ("a: x%%y\nb: u#v", json!({"a": "x%%y", "b": "u#v"})),
    ] {
        assert_eq!(yaml_of(text), want, "{text}");
    }
    for (text, said) in [
        ("%%{init: {}}%%\na: 1", "settings"),
        ("a: {? b: c}", "?"),
        ("a: 1\n--- \nb: 2", "second document"),
        ("---\n", "no data"),
    ] {
        let e = error_of(&format!("yaml-beta\n{text}"));
        assert!(e.contains(said), "{text}: {e}");
    }
}

#[test]
fn zenuml_returns_whole_values_and_refuses_stray_words() {
    for (value, want) in [
        ("{a: 1}", "{a: 1}"),
        ("\"a}b\" // remark", "\"a}b\""),
        ("\"x // y\"", "\"x // y\""),
        ("[1,\n  2]", "[1, 2]"),
        ("don\"t", "don\"t"),
        (":(", ":("),
    ] {
        let m = model(&format!("zenuml\nA.x() {{\n return {value}\n}}\nB.y()"));
        let texts = m["events"].to_string();
        let want = serde_json::to_string(want).unwrap();
        assert!(
            texts.contains(&format!("\"text\":{want}")),
            "{value}: {texts}"
        );
        assert!(texts.contains("y()"), "{texts}");
    }
    assert!(error_of("zenuml\nawait A.x()").contains("await"));
    assert!(error_of("zenuml\nwhile(x) { A.y() } trailing").contains("trailing"));
    let m = model("zenuml\nA B C\nA.x()");
    assert_eq!(m["participants"].as_array().unwrap().len(), 4);
}

#[test]
fn properties_in_braces_may_be_yaml_and_hold_braces() {
    let label = |inner: &str| {
        let m = model(&format!("flowchart TB\nA@{{{inner}}}"));
        m["nodes"][0]["label"].as_str().unwrap().to_string()
    };
    assert_eq!(label(" shape: diamond, label: don't "), "don't");
    assert_eq!(
        label("\n shape: rect\n label: |\n  one\n  two\n"),
        "one\ntwo\n".trim_end()
    );
    assert_eq!(label("\n shape: rect,\n label: \"a } b\"\n"), "a } b");
    assert_eq!(label("\n label: 'it''s'\n"), "it's");
}

#[test]
fn agents_carry_no_keys_that_reach_into_programs() {
    let m = model(
        "agentflow-beta\nA@{ shape: rect, label: \"x\", data: {__proto__: {a: 1}, b: {constructor: 1, c: 2}} }",
    )
    .to_string();
    assert!(
        !m.contains("__proto__") && !m.contains("constructor"),
        "{m}"
    );
}

#[test]
fn frames_of_events_take_apostrophes_and_tight_arrows() {
    let m = model("eventmodeling\ntf 01 ui Cart { note: don't stop }\ntf 02 cmd Add->>01");
    assert_eq!(m["frames"][0]["data"], "note: don't stop");
    assert_eq!(m["frames"][1]["name"], "Add");
    assert_eq!(m["frames"][1]["from"][0], "01");
    assert!(error_of("eventmodeling\ntf 01 ui A {x: 1}{y: 2}").contains("one place"));
}

#[test]
fn sets_of_characters_are_told_from_optional_names() {
    let m = model(
        "railroad-ebnf\na = [a-zA-Z0-9_] [^\"] [#x20-#x7E] [+-] [name] [x-y-z] [\"-\"] [_] ;",
    );
    let items = m["rules"][0]["items"].as_array().unwrap();
    let kinds: Vec<&str> = items.iter().map(|i| i["type"].as_str().unwrap()).collect();
    assert_eq!(kinds[..4], ["terminal"; 4]);
    assert_eq!(kinds[4..], ["optional"; 4]);
}

#[test]
fn an_escaped_comma_stays_in_its_value() {
    let m = model("flowchart TB\nA\nstyle A stroke-dasharray: 5\\,3,fill:#ff0000");
    let s = &m["nodes"][0]["style"];
    assert_eq!(s["stroke"]["dash"], serde_json::json!([5.0, 3.0]), "{s}");
    assert!(s["fill"].is_string(), "{s}");
}

#[test]
fn remarks_behind_statements_are_dropped() {
    for src in [
        "stateDiagram\nA --> B %% remark\nB --> C",
        "flowchart TB\nA --> B %% remark\nB --> C",
        "erDiagram\nA ||--|| B : x\nsubgraph s %% remark\nC\nend",
    ] {
        let text = model(src).to_string();
        assert!(!text.contains("remark"), "{text}");
    }
}

#[test]
fn entities_stand_in_subgraphs() {
    let m = model(
        "erDiagram\nTOP ||--|| B : x\nsubgraph TOP [\"The top\"]\ndirection LR\nsubgraph \"in side\"\nC ||--|| D : y\nend\nC\nE\nend\nstyle TOP fill:#ff0000\nend ||--|| E : z",
    );
    let subs = m["subgraphs"].as_array().unwrap();
    assert_eq!(subs[0]["members"], serde_json::json!(["in side", "E"]));
    assert_eq!(subs[0]["label"], "The top");
    assert_eq!(subs[0]["direction"], "LR");
    assert!(subs[0]["style"]["fill"].is_string());
    assert_eq!(subs[1]["members"], serde_json::json!(["C", "D"]));
    let ids: Vec<&str> = (m["entities"].as_array().unwrap().iter())
        .map(|e| e["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["B", "C", "D", "E", "end"]);
    assert!(error_of("erDiagram\nsubgraph a\nB").contains("not closed"));
    assert!(error_of("erDiagram\nsubgraph a b\nB\nend").contains("quotes"));
    assert!(error_of("erDiagram\nsubgraph a\nB\nend\na {\nint x\n}").contains("entity"));
    let deep = format!(
        "erDiagram\n{}",
        (0..40)
            .map(|i| format!("subgraph s{i}\n"))
            .collect::<String>()
    );
    is_limit(iteru::read(&deep, &Limits::default()), "nesting");
}

#[test]
fn points_of_lines_have_texts() {
    let m = model("xychart\nx-axis [a, b, c]\nline [5 \"one, two\", 6, 7 \"x\"]\nbar [1, 2, 3]");
    assert_eq!(
        m["series"][0]["labels"],
        serde_json::json!(["one, two", "", "x"])
    );
    assert!(m["series"][1]["labels"].is_null());
    let svg = svg_of("xychart\nx-axis [a, b, c]\nline [5 \"one, two\", 6, 7 \"x\"]");
    assert!(svg.contains("one, two"));
}

#[test]
fn lines_about_the_look_may_follow_json() {
    let m = model(
        "json\n{\"a\": {\"b\": 1}}\nclassDef hot fill:#ff0000\nclass a hot\na@{ view: collapsed }",
    );
    assert_eq!(m["entries"][0]["view"], "collapsed");
    assert!(error_of("json\n{} {}").contains("after the data"));
}

#[test]
fn a_task_ends_before_the_first_of_several() {
    let m = model(
        "gantt\ntickInterval 1decade\nA :a, 2024-01-01, 1d\nB :b, 2024-01-09, 1d\nC :c, 2024-01-05, 1d\nD :2024-01-02, until b c",
    );
    assert_eq!(
        m["sections"][0]["tasks"][3]["until"],
        serde_json::json!(["b", "c"])
    );
    assert!(m["tick_interval"].is_null());
}

#[test]
fn diagrams_stand_in_nodes() {
    let src = "flowchart LR\n  A --> in\n  mermaid in[\"Head line\"] {\n    ---\n    config:\n      theme: dark\n      sequence:\n        mirrorActors: false\n    ---\n    sequenceDiagram\n      %% gone\n      A->>B: Hello\n  }\n  in --> C";
    let m = model(src);
    assert_eq!(m["nodes"][1]["diagram"]["kind"], "sequence");
    let again = iteru::read(&m.to_string(), &Limits::default()).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&again.to_json()).unwrap(),
        m
    );
    let scene = scene_of(src);
    let mut seen = Vec::new();
    fn ids(items: &[Item], out: &mut Vec<String>) {
        for i in items {
            if let Item::Group(g) = i {
                out.extend(g.id.clone());
                ids(&g.items, out);
            }
        }
    }
    ids(&scene.items, &mut seen);
    // Once each: no mirrored participants, and names of their own.
    assert_eq!(seen.iter().filter(|s| *s == "in/A").count(), 1, "{seen:?}");
    assert_eq!(seen.iter().filter(|s| *s == "A").count(), 1, "{seen:?}");

    // Errors inside name the line of the whole text.
    let e = error_of("flowchart LR\n  mermaid x {\n    pie\n      \"a\" : y\n  }");
    assert!(e.contains("line 4"), "{e}");
    assert!(error_of("flowchart LR\n  mermaid x {\n    pie").contains("not closed"));
    // At most four deep, in both forms, and quick to refuse.
    let mut deep = "flowchart LR\nA".to_string();
    for _ in 0..5 {
        deep = format!("flowchart LR\nmermaid x {{\n{deep}\n}}");
    }
    is_limit(iteru::read(&deep, &Limits::default()), "nesting");
    let start = Instant::now();
    let many = format!("flowchart LR\n{}", "mermaid x {\n".repeat(80_000));
    assert!(iteru::read(&many, &Limits::default()).is_err());
    let mut json = r#"{"iteru":1,"kind":"flowchart","nodes":[{"id":"a"}]}"#.to_string();
    for _ in 0..5 {
        json =
            format!(r#"{{"iteru":1,"kind":"flowchart","nodes":[{{"id":"a","diagram":{json}}}]}}"#);
    }
    assert!(iteru::read(&json, &Limits::default()).is_err());
    assert!(start.elapsed() < Duration::from_secs(4));
    let e = input_error(
        r#"{"iteru":1,"kind":"flowchart","nodes":[{"id":"a","diagram":{"iteru":1,"kind":"pie","slcies":[]}}]}"#,
    );
    assert!(e.contains("slcies"), "{e}");
}

#[test]
fn an_ellipse_is_not_a_text_that_starts_with_a_minus() {
    let m = model(
        "flowchart LR\n a(-in an ellipse-) --> b(-5 to 5)\n c(-\"q (b)\"-) --> d(x-)\n e(-5) --> f(y-)",
    );
    let of = |i: usize| {
        let n = &m["nodes"][i];
        (
            n["shape"].as_str().unwrap_or_default().to_string(),
            n["label"].as_str().unwrap_or_default().to_string(),
        )
    };
    let want = [
        ("ellipse", "in an ellipse"),
        ("rounded", "-5 to 5"),
        ("ellipse", "q (b)"),
        ("rounded", "x-"),
        ("rounded", "-5"),
        ("rounded", "y-"),
    ];
    for (i, (shape, label)) in want.into_iter().enumerate() {
        assert_eq!(of(i), (shape.to_string(), label.to_string()));
    }
}

#[test]
fn names_and_notes_may_have_marks_of_markdown() {
    for (src, gone) in [
        ("erDiagram\n \"This **is** _it_\"", "**"),
        (
            "requirementDiagram\n requirement \"__r__\" {\n id: 1\n text: \"*slanted* **bold**\"\n }",
            "**",
        ),
        ("zenuml\n // a **bold** word\n A.run()", "**"),
    ] {
        let svg = svg_of(src);
        let words = svg.split('>').filter_map(|s| s.split('<').next());
        assert!(!words.collect::<String>().contains(gone), "{src}: {svg}");
        assert!(svg.contains("font-weight=\"bold\""), "{src}: {svg}");
        // The JSON says it too, and draws the same.
        let json = iteru::read(src, &Limits::default()).unwrap().to_json();
        assert!(json.contains("\"markdown\""), "{json}");
        assert_eq!(svg_of(&json), svg);
    }
    // A name that only has the characters stays as it is.
    assert!(svg_of("erDiagram\n \"a_b_c\"").contains(">a_b_c<"));
    assert!(model("erDiagram\n \"a_b_c\"")["entities"][0]["markdown"].is_null());
}

#[test]
fn lines_do_not_show_through_the_texts_on_them() {
    let svg = svg_of("flowchart LR\n a ==>|text| b");
    assert!(
        !svg.contains("e8e8e8cc") && !svg.contains("fill-opacity"),
        "{svg}"
    );
}

/// The lines of text in a list of items, in the order they are drawn.
fn lines_of(items: &[Item]) -> Vec<String> {
    items
        .iter()
        .flat_map(|i| match i {
            Item::Group(g) => lines_of(&g.items),
            Item::Shape(_) => Vec::new(),
            Item::Text(t) => vec![t.runs.iter().map(|r| r.text.as_str()).collect()],
        })
        .collect()
}

/// How many outlines a list of items holds.
fn outlines(items: &[Item]) -> usize {
    items
        .iter()
        .map(|i| match i {
            Item::Group(g) => outlines(&g.items),
            Item::Shape(s) => usize::from(matches!(s.geom, Geom::Path { .. })),
            Item::Text(_) => 0,
        })
        .sum()
}

#[cfg(feature = "bundled-math-font")]
#[test]
fn formulas_are_drawn_and_not_written() {
    let plain = scene_of("flowchart LR\n  A[\"is here\"]");
    let scene = scene_of("flowchart LR\n  A[\"$$\\frac{\\nu}{2}$$ is here\"]");
    // The words stay text, the formula becomes one outline.
    assert_eq!(lines_of(&scene.items), ["is here"]);
    assert_eq!(outlines(&scene.items), outlines(&plain.items) + 1);
    // A fraction makes the box higher and wider.
    assert!(scene.height > plain.height + 5.0);
    assert!(scene.width > plain.width + 5.0);
    // What stands in a formula is no Markdown and no line break.
    let scene = scene_of("flowchart LR\n  A[\"`$$a*b*c \\neq d_1 + e_1$$ and *this*`\"]");
    assert_eq!(lines_of(&scene.items), ["and this"]);
}

#[cfg(feature = "bundled-math-font")]
#[test]
fn formulas_take_the_colour_of_the_text_and_their_own() {
    let svg =
        svg_of("flowchart LR\n  A[\"$$x + \\textcolor{#00ff00}{y}$$\"]\n  style A color:#123456");
    assert_eq!(svg.matches("fill=\"#123456\"").count(), 1, "{svg}");
    assert_eq!(svg.matches("fill=\"#00ff00\"").count(), 1, "{svg}");
    // Texts on a bar of a Gantt chart are coloured after they are set.
    let svg = svg_of(
        "gantt\n  dateFormat YYYY-MM-DD\n  section S\n  $$x + \\textcolor{#00ff00}{y}$$ :2026-01-01, 9d",
    );
    assert_eq!(svg.matches("fill=\"#00ff00\"").count(), 1, "{svg}");
}

#[test]
fn formulas_that_cannot_be_read_are_named() {
    let e = error_of("flowchart LR\n  A[\"$$\\alhpa$$\"]");
    assert!(e.contains("node \"A\""), "{e}");
    assert!(e.contains("did you mean \\alpha?"), "{e}");
    let e = error_of("sequenceDiagram\n  A->>B: from $$ 5 & 6 { to $$");
    assert!(e.contains("#36;#36;"), "{e}");
    // Dollars that stand for money are fine as they are.
    for text in [
        "5 $ and 6 $",
        "a $$ b",
        "$$",
        "$$$$",
        "$$ a<br>b $$",
        "#36;#36;x#36;#36;",
    ] {
        let scene = scene_of(&format!("flowchart LR\n  A[\"{text}\"]"));
        assert!(lines_of(&scene.items).concat().contains('$'), "{text}");
    }
    // A link is no label.
    model("flowchart LR\n  A\n  click A href \"https://example.org/$$\\x$$\"");
}

#[test]
fn formulas_have_a_limit_of_their_own() {
    let many = format!(
        "flowchart LR\n{}",
        (0..6)
            .map(|i| format!("  n{i}[\"$${}$$\"]\n", "x".repeat(3900)))
            .collect::<String>()
    );
    assert!(error_of(&many).contains("formulas"));
}

#[cfg(feature = "bundled-math-font")]
#[test]
fn wide_formulas_grow_their_box_or_shrink() {
    let wide = "$$a+b+c+d+e+f+g+h+i+j+k+l+m+n+o+p+q+r+s+t+u+v+w$$";
    let grown = scene_of(&format!("flowchart LR\n  A[\"{wide}\"]"));
    assert!(grown.width > 500.0);
    let fixed = scene_of(&format!("kanban\n  a[To do]\n    b[{wide}]"));
    let plain = scene_of("kanban\n  a[To do]\n    b[x]");
    assert_eq!(fixed.width, plain.width);
}

#[cfg(feature = "bundled-math-font")]
#[test]
fn formulas_stand_up_with_the_title_of_an_axis() {
    let scene = scene_of(
        "xychart-beta\n  x-axis [a, b]\n  y-axis \"Rate $$\\frac{dN}{dt}$$\" 0 --> 10\n  bar [3, 6]",
    );
    let group = scene
        .items
        .iter()
        .flat_map(|i| match i {
            Item::Group(g) => g.items.iter().chain(std::slice::from_ref(i)).collect::<Vec<_>>(),
            _ => Vec::new(),
        })
        .find(|i| matches!(i, Item::Group(g) if g.items.iter().any(|i| matches!(i, Item::Text(t) if t.rotate == -90.0))))
        .expect("the title is a group");
    let b = group.bounds().expect("it has a box");
    assert!(b.h > b.w, "{b:?}");
}

/// A PNG of two pixels, red and blue.
fn two_pixels() -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, 2, 1);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[255, 0, 0, 0, 0, 255]).unwrap();
    writer.finish().unwrap();
    out
}

#[test]
fn icons_stand_in_texts_and_nodes() {
    let plain = scene_of("flowchart LR\n  A[go]");
    let scene = scene_of("flowchart LR\n  A[fa:fa-car go]");
    assert_eq!(lines_of(&scene.items), ["go"]);
    assert!(outlines(&scene.items) > outlines(&plain.items));
    assert!(scene.width > plain.width + 10.0);
    // One that is not there is left out, with its space.
    let scene = scene_of("flowchart LR\n  A[fab:fa-twitter go]");
    assert_eq!(scene.width, plain.width);
    assert_eq!(lines_of(&scene.items), ["go"]);
    // A word that only looks like the start of one is text.
    let scene = scene_of("flowchart LR\n  A[alfa:fa-car]");
    assert_eq!(lines_of(&scene.items), ["alfa:fa-car"]);
    let scene = scene_of(
        "flowchart LR\n  A@{ icon: \"fa:user\", form: circle, label: \"Me\", pos: t, h: 60 }",
    );
    assert_eq!(lines_of(&scene.items), ["Me"]);
    assert!(scene.height > 100.0);
    for wrong in ["form: oval", "pos: left", "h: 0"] {
        let e = error_of(&format!("flowchart LR\n  A@{{ icon: \"user\", {wrong} }}"));
        assert!(e.contains("line 2"), "{e}");
    }
}

#[test]
fn a_diagram_has_icons_of_its_own() {
    let doc = |icon: &str| {
        format!(
            "{{\"iteru\":1,\"kind\":\"flowchart\",\"icons\":{{\"mark\":{icon}}},\"nodes\":[{{\"id\":\"a\",\"icon\":\"mark\"}},{{\"id\":\"b\",\"label\":\"fa:fa-mark\"}}]}}"
        )
    };
    let svg = svg_of(&doc("{\"path\":\"M0 0H24V24Z\",\"fill\":\"#0a0b0c\"}"));
    assert_eq!(svg.matches("fill=\"#0a0b0c\"").count(), 2);
    // What is written comes back the same.
    let text = doc(
        "{\"view\":[9.0,8.0],\"shapes\":[{\"path\":\"M0 0H9\",\"stroke\":{\"thickness\":1.0}}]}",
    );
    let value: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(model(&text)["icons"], value["icons"]);
    for (icon, at, why) in [
        ("{}", "/icons/mark", "needs a path"),
        ("{\"path\":\"L1 1\"}", "/icons/mark/path", "command M"),
        (
            "{\"path\":\"M0 0H1\",\"view\":[0,1]}",
            "/icons/mark/view",
            "0.1",
        ),
        (
            "{\"path\":\"M0 0H1\",\"shapes\":[{\"path\":\"M0 0\"}]}",
            "/icons/mark",
            "either",
        ),
        (
            "{\"shapes\":[{\"path\":\"x\"}]}",
            "/icons/mark/shapes/0/path",
            "expected",
        ),
        (
            "{\"pth\":\"M0 0\"}",
            "/icons/mark/pth",
            "did you mean \"path\"?",
        ),
    ] {
        let e = error_of(&doc(icon));
        assert!(e.contains(at) && e.contains(why), "{e}");
    }
}

#[test]
fn packs_give_what_a_diagram_asks_for() {
    let pack = iteru::icons::IconPack::from_json(
        "{\"prefix\":\"p\",\"icons\":{\"user\":{\"body\":\"<path fill='#010203' d='M0 0h9v9z'/>\"},\"bad\":{\"body\":\"<image href='x'/>\"}},\"aliases\":{\"me\":{\"parent\":\"user\"},\"a\":{\"parent\":\"b\"},\"b\":{\"parent\":\"a\"}}}",
    )
    .unwrap();
    let limits = Limits::default();
    let drawn = |name: &str| {
        let doc = iteru::read(
            &format!("architecture-beta\n  service a({name})[A]"),
            &limits,
        )
        .unwrap();
        iteru::render_with(&doc, std::slice::from_ref(&pack), &limits)
    };
    // The pack goes before the icons Iteru brings along.
    for name in ["p:user", "p:me"] {
        let d = drawn(name).unwrap();
        assert!(d.scene.to_svg().contains("#010203"), "{name}");
        assert!(d.missing.is_empty());
    }
    assert!(!drawn("q:user").unwrap().scene.to_svg().contains("#010203"));
    assert_eq!(drawn("p:nothing").unwrap().missing, ["p:nothing"]);
    assert_eq!(drawn("p:a").unwrap().missing, ["p:a"]);
    let e = drawn("p:bad").unwrap_err().to_string();
    assert!(e.contains("not loaded"), "{e}");
}

#[test]
fn what_is_not_drawn_in_a_drawing_is_told() {
    let svg = |inner: &str| {
        iteru::icons::from_svg(
            "x",
            &format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 9 9\">{inner}</svg>"),
        )
    };
    assert!(svg("<g fill=\"red\"><rect width=\"9\" height=\"9\"/></g><!-- <x> -->").is_ok());
    for (inner, why) in [
        ("<script>alert(1)</script>", "<script>"),
        ("<text>\u{6f22}</text>", "no font in use has"),
        (
            "<text><textPath href='#a'>a</textPath></text>",
            "<textPath>",
        ),
        (
            "<path fill=\"red green\" d=\"M0 0h1v1\"/>",
            "no plain colour",
        ),
        (
            "<path fill=\"url(a.svg#a)\" d=\"M0 0h1v1\"/>",
            "another file",
        ),
        ("<use href=\"a.svg#b\"/>", "another file"),
        (
            "<image href=\"https://example.org/a.png\"/>",
            "another file",
        ),
        (
            "<g filter=\"blur(2px)\"><path d=\"M0 0h1v1\"/></g>",
            "filter",
        ),
        ("<path marker-end=\"url(#m)\" d=\"M0 0h1v1\"/>", "marker"),
        ("<g id=\"a\"><use href=\"#a\"/></g>", "holds itself"),
        (
            "<pattern id='p'/><path fill='url(#p)' d='M0 0h1v1'/>",
            "<pattern>",
        ),
        (
            "<filter id='f'><feTurbulence/></filter><path filter='url(#f)' d='M0 0h1v1'/>",
            "<feTurbulence>",
        ),
        ("<path d=\"M0 0h1\"", "cannot be read"),
        ("", "no outlines"),
    ] {
        let e = svg(inner).unwrap_err().to_string();
        assert!(e.contains(why), "{inner}: {e}");
    }
    assert!(svg(&"<g>".repeat(5000)).is_err());
    assert!(svg(&"<path d='M0 0h1'/>".repeat(6000)).is_err());
    assert!(iteru::icons::from_svg("x", "no drawing").is_err());
    assert!(iteru::icons::from_svg("x", "<!DOCTYPE svg [<!ENTITY a \"b\">]><svg/>").is_err());
}

#[test]
fn pictures_are_drawn_from_what_is_handed_over() {
    let limits = Limits::default();
    let picture = iteru::picture::Picture::new(&two_pixels()).unwrap();
    let src = "flowchart LR\n  A@{ img: \"https://example.org/p.png\", w: 40, h: 20 }";
    let mut doc = iteru::read(src, &limits).unwrap();
    // An address is a name and is never opened.
    let drawn = iteru::render_with(&doc, &[], &limits).unwrap();
    assert_eq!(drawn.missing, ["https://example.org/p.png"]);
    assert!(!drawn.scene.to_svg().contains("http://e") && !drawn.scene.to_svg().contains("<image"));
    doc.meta
        .pictures
        .insert("https://example.org/p.png".into(), picture.clone());
    let drawn = iteru::render_with(&doc, &[], &limits).unwrap();
    assert!(drawn.missing.is_empty());
    let svg = drawn.scene.to_svg();
    check_svg_is_harmless(&read_xml(&svg).unwrap()).unwrap();
    assert_eq!(svg.matches("<image").count(), 1);
    // The left half is red and the right half is blue.
    let png = read_png(&drawn.scene.to_png(1.0, &limits).unwrap());
    let (w, h) = (png.width, png.height);
    assert_eq!(png.pixel(w / 2 - 12, h / 2), [255, 0, 0, 255]);
    assert_eq!(png.pixel(w / 2 + 12, h / 2), [0, 0, 255, 255]);
    // Document and scene go through JSON and back.
    let back = iteru::read(&doc.to_json(), &limits).unwrap();
    assert_eq!(back, doc);
    let scene: iteru::Scene = serde_json::from_str(&drawn.scene.to_json()).unwrap();
    assert_eq!(scene.to_svg(), svg);
    // The file itself may stand in the diagram.
    let src = format!("flowchart LR\n  A@{{ img: \"{}\" }}", picture.to_uri());
    assert!(svg_of(&src).contains("<image"));
    let e = error_of("flowchart LR\n  A@{ img: \"data:image/svg+xml;base64,PHN2Zy8+\" }");
    assert!(e.contains("PNG or a JPEG"), "{e}");
}

#[test]
fn pictures_have_a_limit() {
    let mut limits = Limits::default();
    let mut doc = iteru::read(
        "flowchart LR\n  A@{ img: \"p\" }\n  B@{ img: \"p\" }",
        &limits,
    )
    .unwrap();
    let file = two_pixels();
    doc.meta
        .pictures
        .insert("p".into(), iteru::picture::Picture::new(&file).unwrap());
    limits.max_picture_bytes = 2 * file.len() - 1;
    let e = iteru::render(&doc, &limits).unwrap_err().to_string();
    assert!(e.contains("pictures"), "{e}");
    limits.max_picture_bytes += 1;
    iteru::render(&doc, &limits).unwrap();
}

#[test]
fn links_work_only_when_asked_for() {
    let options = iteru::svg::SvgOptions { links: true };
    let mut scene = scene_of(
        "flowchart LR\n  A\n  B\n  click A \"https://example.org/?a=1&b=2\"\n  click B href \"javascript:alert(1)\"",
    );
    assert!(!scene.to_svg().contains("href"));
    let svg = scene.to_svg_with(options);
    read_xml(&svg).unwrap();
    assert_eq!(svg.matches("<a ").count(), 1);
    assert!(svg.contains(
        "href=\"https://example.org/?a=1&amp;b=2\" target=\"_blank\" rel=\"noopener noreferrer\""
    ));
    // A scene from elsewhere is not trusted, and links do not nest.
    scene.items = vec![Item::Group(iteru::scene::Group {
        link: Some("https://example.org".into()),
        items: scene.items,
        ..iteru::scene::Group::default()
    })];
    assert_eq!(scene.to_svg_with(options).matches("<a ").count(), 1);
    if let Item::Group(g) = &mut scene.items[0] {
        g.link = Some("JavaScript:alert(1)".into());
    }
    let svg = scene.to_svg_with(options);
    assert!(!svg.contains("lert"), "{svg}");
}

#[test]
fn right_to_left_labels_keep_their_direction_when_broken() {
    let src = "flowchart LR\nA[\"שלום עולם abc def ghi jkl mno pqr stu vwx yz abc def ghi jkl\"]";
    let scene = scene_of(src);
    let lines: Vec<String> = lines_of(&scene.items);
    assert!(lines.len() > 1, "{lines:?}");
    assert!(lines[0].starts_with('ש'));
    for l in &lines[1..] {
        assert!(l.starts_with('\u{200f}'), "{l:?}");
    }
    let svg = scene.to_svg();
    assert_eq!(
        svg.matches("unicode-bidi=\"plaintext\"").count(),
        lines.len()
    );
    assert!(!svg_of("flowchart LR\nA[plain]").contains("unicode-bidi"));
}

#[test]
fn chinese_labels_break_between_signs_but_not_before_a_full_stop() {
    let scene = scene_of("flowchart LR\nA[\"使用这个工具可以绘制图表图表。不需要浏览器 abc\"]");
    let lines: Vec<String> = lines_of(&scene.items);
    assert!(lines.len() > 1, "{lines:?}");
    assert!(lines.iter().all(|l| !l.starts_with('。')), "{lines:?}");
    assert!(scene.missing_characters().contains(&'使'));
}

#[test]
fn the_hand_drawn_look_is_drawn_on_request_and_the_same_every_time() {
    let with = |config: &str| {
        svg_of(&format!(
            "---\nconfig:\n  {config}\n---\nflowchart LR\n  A[One $$x^2$$] --> B((Two))"
        ))
    };
    let plain = with("look: classic");
    let drawn = with("look: handDrawn");
    assert!(plain.contains("<rect x=") && plain.contains("<ellipse"));
    assert_ne!(plain, drawn);
    assert_eq!(drawn, with("look: handDrawn"));
    assert_ne!(drawn, with("look: handDrawn\n  handDrawnSeed: 7"));
    // The places of things and the texts are the same.
    let size = |s: &str| s[..s.find('>').unwrap()].to_string();
    assert_eq!(size(&plain), size(&drawn));
    assert_eq!(
        plain.matches("<text").count(),
        drawn.matches("<text").count()
    );
    check_svg_is_harmless(&read_xml(&drawn).unwrap()).unwrap();
}

#[test]
fn lines_down_a_gantt_chart_leave_the_texts_free() {
    let mut doc = iteru::from_mermaid(
        "gantt\n dateFormat YYYY-MM-DD\n section S\n A long text that stands beside its bar :a, 2024-01-01, 1d\n Other :b, 2024-01-01, 30d\n Stop :vert, v, 2024-01-04, 0d",
        &Limits::default(),
    )
    .unwrap();
    let limits = Limits::default();
    let pieces = |doc: &iteru::Document| {
        let svg = iteru::render(doc, &limits).unwrap().to_svg();
        svg.split("<path d=\"")
            .skip(1)
            .map(|p| p.split('"').next().unwrap().matches('M').count())
            .collect::<Vec<_>>()
    };
    assert_eq!(pieces(&doc), [2]);
    let iteru::Diagram::Gantt(g) = &mut doc.diagram else {
        panic!("not a chart")
    };
    g.today = Some("2024-01-25".into());
    assert_eq!(pieces(&doc), [2, 1]);
    let iteru::Diagram::Gantt(g) = &mut doc.diagram else {
        panic!("not a chart")
    };
    g.hide_today = true;
    assert_eq!(pieces(&doc), [2]);
}

#[test]
fn a_turned_photo_stands_upright() {
    let limits = Limits::default();
    // Stored lying, with the note of the camera to turn it by a quarter.
    let photo = iteru::picture::Picture::new(include_bytes!("pictures/turned.jpg")).unwrap();
    assert_eq!(photo.turn(), 6);
    assert!(photo.height() > photo.width());
    let src = "flowchart LR\n  A@{ img: \"p\", w: 80, h: 120 }";
    let mut doc = iteru::read(src, &limits).unwrap();
    doc.meta.pictures.insert("p".into(), photo);
    let scene = iteru::render(&doc, &limits).unwrap();
    let png = read_png(&scene.to_png(1.0, &limits).unwrap());
    let (x, y) = (png.width / 2, png.height / 2);
    let near = |a: [u8; 4], b: [u8; 3]| (0..3).all(|i| a[i].abs_diff(b[i]) < 70);
    assert!(near(png.pixel(x - 20, y), [0, 200, 0]));
    assert!(near(png.pixel(x + 20, y - 30), [255, 0, 0]));
    assert!(near(png.pixel(x + 20, y + 30), [0, 0, 255]));
    // Viewers differ in whether they follow the note, so the SVG turns the
    // picture itself and the note is gone.
    let svg = scene.to_svg();
    check_svg_is_harmless(&read_xml(&svg).unwrap()).unwrap();
    assert!(svg.contains("transform=\"matrix("));
    let uri = svg
        .split('"')
        .find(|s| s.starts_with("data:image/jpeg"))
        .unwrap();
    assert_eq!(iteru::picture::Picture::from_uri(uri).unwrap().turn(), 1);
}

#[test]
fn a_damaged_picture_is_an_error_in_a_png() {
    let limits = Limits::default();
    let mut file = two_pixels();
    let at = file.windows(4).position(|w| w == b"IDAT").unwrap();
    file[at + 6] ^= 0xff;
    let mut doc = iteru::read("flowchart LR\n  A@{ img: \"p\" }", &limits).unwrap();
    let picture = iteru::picture::Picture::new(&file).unwrap();
    doc.meta.pictures.insert("p".into(), picture);
    let scene = iteru::render(&doc, &limits).unwrap();
    assert!(scene.check_pictures(&limits).is_err());
    assert!(scene.to_png(1.0, &limits).is_err());
}

#[test]
fn icons_have_a_limit_for_all_their_pieces() {
    let path = format!("M0 0{}", "L9 9L3 4".repeat(50));
    let src = format!(
        "{{\"iteru\":1,\"kind\":\"flowchart\",\"icons\":{{\"a\":{{\"path\":\"{path}\"}}}},\"nodes\":[{{\"id\":\"n\",\"label\":\"{}\"}}]}}",
        "fa:fa-a ".repeat(50)
    );
    let mut limits = Limits::default();
    draw(&src, &limits).unwrap();
    limits.max_icon_pieces = 2_000;
    is_limit(draw(&src, &limits), "icons");
}

#[test]
fn outlines_of_icons_stay_in_their_area() {
    let doc = |icon: &str| {
        format!(
            "{{\"iteru\":1,\"kind\":\"flowchart\",\"icons\":{{\"mark\":{icon}}},\"nodes\":[{{\"id\":\"a\",\"icon\":\"mark\"}}]}}"
        )
    };
    svg_of(&doc("{\"path\":\"M-2 0H26V24Z\"}"));
    let e = error_of(&doc("{\"path\":\"M0 0H900V24Z\"}"));
    assert!(
        e.contains("/icons/mark/path") && e.contains("out of the area"),
        "{e}"
    );
    let e = error_of(&doc(
        "{\"shapes\":[{\"path\":\"M0 0H9V9Z\",\"opacity\":1.5}]}",
    ));
    assert!(e.contains("/icons/mark/shapes/0/opacity"), "{e}");
    let svg = svg_of(&doc(
        "{\"shapes\":[{\"path\":\"M0 0H9V9Z\",\"fill\":\"#010203\",\"opacity\":0.5}]}",
    ));
    assert!(svg.contains("#010203") && svg.contains("opacity=\"0.5"));
    let line = |round: &str| {
        svg_of(&doc(&format!(
            "{{\"shapes\":[{{\"path\":\"M2 2H9\",\"stroke\":{{\"thickness\":2}}{round}}}]}}"
        )))
    };
    assert!(line("").contains("stroke-linecap=\"round\""));
    assert!(!line(",\"round\":false").contains("stroke-linecap=\"round\""));
}

#[test]
fn names_of_icons_that_are_the_same_are_refused() {
    let e = error_of(
        "{\"iteru\":1,\"kind\":\"flowchart\",\"icons\":{\"my_icon\":{\"path\":\"M0 0H9\"},\"My-Icon\":{\"path\":\"M0 0V9\"}},\"nodes\":[{\"id\":\"a\"}]}",
    );
    assert!(e.contains("/icons") && e.contains("same name"), "{e}");
    assert!(iteru::icons::same_name("my_icon", "My-Icon"));
}

#[test]
fn fields_that_change_nothing_are_refused() {
    for (field, value) in [
        ("icon_size", "20"),
        ("icon_form", "\"circle\""),
        ("picture_width", "20"),
        ("picture_height", "20"),
        ("keep_ratio", "true"),
        ("label_position", "\"top\""),
    ] {
        let e = error_of(&format!(
            "{{\"iteru\":1,\"kind\":\"flowchart\",\"nodes\":[{{\"id\":\"a\",\"{field}\":{value}}}]}}"
        ));
        assert!(
            e.contains(&format!("/nodes/0/{field}")) && e.contains("only works"),
            "{e}"
        );
    }
}

#[test]
fn packs_turn_and_hide_what_they_say() {
    let text = "\u{feff}{\"prefix\":\"p\",\"width\":24,\"height\":12,\"icons\":{\
        \"a\":{\"body\":\"<path d='M2 1h6v3H2z'/>\"},\
        \"hid\":{\"body\":\"<rect display='none' width='9' height='9'/><g visibility='hidden'><rect width='9' height='9'/></g><path d='M1 1h2v2z'/>\"},\
        \"dim\":{\"body\":\"<g opacity='0.5'><path fill-opacity='0.5' d='M1 1h2v2z'/></g>\"},\
        \"star\":{\"body\":\"<path fill-rule='evenodd' d='M12 1L18 11 1 4H23L6 11z'/>\"},\
        \"ring\":{\"body\":\"<path fill-rule='evenodd' d='M0 0h12v12H0zM3 3h6v6H3z'/>\"}},\
        \"aliases\":{\"across\":{\"parent\":\"a\",\"hFlip\":true},\"down\":{\"parent\":\"a\",\"vFlip\":true},\
        \"quarter\":{\"parent\":\"a\",\"rotate\":1},\"both\":{\"parent\":\"quarter\",\"rotate\":3},\
        \"part\":{\"parent\":\"a\",\"left\":2,\"width\":6}}}";
    let pack = iteru::icons::IconPack::from_json(text).unwrap();
    let limits = Limits::default();
    let icon = |name: &str| {
        let doc = iteru::read(
            &format!("flowchart LR\n  A@{{ icon: \"p:{name}\" }}"),
            &limits,
        )
        .unwrap();
        iteru::include_icons(&doc, std::slice::from_ref(&pack), &limits)
            .map(|d| d.meta.icons.into_values().next().unwrap())
            .map_err(|e| e.to_string())
    };
    // The box around an outline, by the corners it goes through.
    let frame = |name: &str| {
        let i = icon(name).unwrap();
        let doc = format!(
            "{{\"iteru\":1,\"kind\":\"flowchart\",\"icons\":{{\"x\":{}}},\"nodes\":[{{\"id\":\"a\",\"icon\":\"x\",\"icon_size\":{}}}]}}",
            serde_json::to_string(&i).unwrap(),
            i.view[1]
        );
        let scene = scene_of(&doc);
        let b = scene
            .items
            .iter()
            .find_map(iteru::scene::Item::bounds)
            .unwrap();
        let round = |v: f64| v.round() as i64;
        (i.view.map(round), round(b.w), round(b.h))
    };
    assert_eq!(frame("a"), ([24, 12], 6, 3));
    assert_eq!(frame("quarter"), ([12, 24], 3, 6));
    assert_eq!(frame("both"), ([24, 12], 6, 3));
    assert_eq!(frame("part").0, [6, 12]);
    let path = |name: &str| {
        let i = icon(name).unwrap();
        i.path.clone().unwrap_or_else(|| i.shapes[0].path.clone())
    };
    assert!(path("a").starts_with("M2 1"), "{}", path("a"));
    assert!(path("across").starts_with("M22 1"), "{}", path("across"));
    assert!(path("down").starts_with("M2 11"), "{}", path("down"));
    assert!(path("quarter").starts_with("M11 2"), "{}", path("quarter"));
    assert_eq!(path("both"), path("a"));
    assert_eq!(icon("hid").unwrap().shapes.len(), 1);
    assert_eq!(icon("dim").unwrap().shapes[0].opacity, Some(0.25));
    icon("ring").unwrap();
    // Lines that cross under the even-odd rule need a picture.
    assert!(icon("star").unwrap().picture.is_some());
}

#[test]
fn sizes_below_zero_in_a_drawing_give_no_outline() {
    for shape in [
        "<rect width='-5' height='5' rx='2'/>",
        "<circle r='-4'/>",
        "<ellipse rx='3' ry='0'/>",
    ] {
        let text =
            format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 9 9'>{shape}</svg>");
        let e = iteru::icons::from_svg("x", &text).unwrap_err().to_string();
        assert!(e.contains("no outlines"), "{shape}: {e}");
    }
    let many = format!("<svg viewBox='0 0 9 9'>{}</svg>", "<!>".repeat(300_000));
    let started = Instant::now();
    let _ = iteru::icons::from_svg("x", &many);
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_formula_keeps_its_place_between_words_from_right_to_left() {
    // In a line from left to right, two Hebrew words around a formula change
    // places: the second stands left of it.
    let mut doc = iteru::from_mermaid("flowchart LR\n A", &Limits::default()).unwrap();
    let iteru::Diagram::Flowchart(f) = &mut doc.diagram else {
        panic!("not a flowchart")
    };
    f.nodes[0].label = Some("see אבג $$x$$ דהו now".into());
    let scene = iteru::render(&doc, &Limits::default()).unwrap();
    fn texts(items: &[iteru::scene::Item], out: &mut Vec<(f64, String)>) {
        for i in items {
            match i {
                iteru::scene::Item::Group(g) => texts(&g.items, out),
                iteru::scene::Item::Text(t) => out.push((
                    i.bounds().unwrap().x,
                    t.runs.iter().map(|r| r.text.as_str()).collect(),
                )),
                _ => {}
            }
        }
    }
    let mut all = Vec::new();
    texts(&scene.items, &mut all);
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let line: String = all.iter().map(|(_, t)| t.as_str()).collect();
    let at = |word: &str| {
        line.find(word)
            .unwrap_or_else(|| panic!("{word}: {line:?}"))
    };
    assert!(at("see") < at("דהו") && at("דהו") < at("אבג") && at("אבג") < at("now"));
}

#[test]
fn spaces_in_formulas_stay_in_the_box() {
    for formula in [
        "\\hspace{-20em}abcdef",
        "\\hspace{600pt}x",
        "x\\hspace{-5em}y",
    ] {
        let scene = scene_of(&format!("flowchart LR\n A[\"$${formula}$$\"]"));
        for item in &scene.items {
            if let Some(b) = item.bounds() {
                assert!(
                    b.x >= 0.0 && b.right() <= scene.width,
                    "{formula}: {b:?} in {}",
                    scene.width
                );
            }
        }
    }
    // Widths in points follow the size of the text.
    let wide = |size: u32| {
        scene_of(&format!(
            "---\nconfig:\n  fontSize: {size}\n---\nflowchart LR\n A[\"$$x\\hspace{{90pt}}y$$\"]"
        ))
        .width
    };
    assert!(wide(32) > wide(16) + 90.0);
    error_of("flowchart LR\n A[\"$$\\hspace{9000pt}x$$\"]");
}

#[test]
fn subgraphs_have_links_and_tips() {
    let src = "flowchart LR\n  subgraph s [Group]\n    A\n  end\n  click s \"https://example.org/\" \"More\"";
    let doc = model(src);
    assert_eq!(doc["subgraphs"][0]["link"], "https://example.org/");
    assert_eq!(doc["subgraphs"][0]["tooltip"], "More");
    let svg = scene_of(src).to_svg_with(iteru::svg::SvgOptions { links: true });
    assert!(svg.contains("href=\"https://example.org/\"") && svg.contains("<title>More"));
}

#[test]
fn lines_of_block_diagrams_run_around_blocks() {
    use iteru::scene::{Item, Role};
    let src = |config: &str| {
        format!(
            "{config}block\n  columns 3\n  A[\"Shop\"] B[\"Basket\"] C[\"Payment\"]\n  D[\"Stock\"] E[\"Orders\"] F[\"Invoices\"]\n  A -- \"pays\" --> C\n  D --> F\n  A --> F\n  B --> E"
        )
    };
    // How many pieces of lines run over a block that is not theirs.
    let over = |scene: &iteru::Scene| {
        let mut blocks = Vec::new();
        let mut lines = Vec::new();
        for item in &scene.items {
            let Item::Group(g) = item else { continue };
            match g.role {
                Role::Node => blocks.push((g.id.clone(), item.bounds().unwrap())),
                Role::Edge => {
                    let Some(Item::Shape(s)) = g.items.first() else {
                        panic!("an edge without a line")
                    };
                    use iteru::scene::{Geom, Seg};
                    let points: Vec<_> = match &s.geom {
                        Geom::Line { from, to } => vec![*from, *to],
                        Geom::Path { segments } => (segments.iter())
                            .filter_map(|s| match s {
                                Seg::Move(p) | Seg::Line(p) => Some(*p),
                                Seg::Quad(_, p) | Seg::Cubic(_, _, p) => Some(*p),
                                Seg::Close => None,
                            })
                            .collect(),
                        _ => panic!("a line is a line"),
                    };
                    lines.push((g.from.clone(), g.to.clone(), points));
                }
                _ => {}
            }
        }
        assert_eq!((blocks.len(), lines.len()), (6, 4));
        let mut hits = 0;
        for (from, to, points) in &lines {
            for (id, r) in &blocks {
                if id == from || id == to {
                    continue;
                }
                for w in points.windows(2) {
                    for k in 0..=50 {
                        let p = w[0].lerp(w[1], f64::from(k) / 50.0);
                        hits += usize::from(
                            p.x > r.x && p.x < r.right() && p.y > r.y && p.y < r.bottom(),
                        );
                    }
                }
            }
        }
        hits
    };
    assert_eq!(over(&scene_of(&src(""))), 0);
    // Who gives the gap between the blocks gets it, and straight lines.
    let tight = scene_of(&src("---\nconfig:\n  block:\n    padding: 4\n---\n"));
    assert!(over(&tight) > 0);
    assert!(tight.width < scene_of(&src("")).width);
}

#[test]
fn notes_stand_on_the_side_they_ask_for() {
    use iteru::scene::{Item, Role};
    for dir in ["TB", "BT", "LR", "RL"] {
        let scene = scene_of(&format!(
            "stateDiagram-v2\n  direction {dir}\n  A --> B\n  B --> C\n  B --> B : again\n  note right of B : on the right\n  note left of B : on the left"
        ));
        let mut state = None;
        let mut notes = Vec::new();
        for item in &scene.items {
            let Item::Group(g) = item else { continue };
            // The box of a note is the first thing that is filled.
            match g.role {
                Role::Node if g.id.as_deref() == Some("B") => state = item.bounds(),
                Role::Note => notes.push(
                    (g.items.iter())
                        .find(|i| matches!(i, Item::Shape(s) if s.fill.is_some()))
                        .and_then(Item::bounds)
                        .unwrap(),
                ),
                _ => {}
            }
        }
        let state = state.unwrap();
        assert_eq!(notes.len(), 2);
        assert!(notes[0].x > state.right() || notes[1].x > state.right());
        let (l, r) = if notes[0].x < notes[1].x {
            (notes[0], notes[1])
        } else {
            (notes[1], notes[0])
        };
        assert!(l.right() < state.x && r.x > state.right(), "{dir}");
        // The words say which is which: the right one is longer.
        assert!(r.w > l.w, "{dir}");
    }
    // What stands on one side takes no room on the other.
    let note = |side: &str| {
        scene_of(&format!(
            "stateDiagram-v2\n  A\n  note {side} of A : {}",
            "many words ".repeat(3)
        ))
        .width
    };
    let alone = scene_of("stateDiagram-v2\n  A").width;
    let both = scene_of(&format!(
        "stateDiagram-v2\n  A\n  note left of A : {0}\n  note right of A : {0}",
        "many words ".repeat(3)
    ))
    .width;
    assert!((note("left") - note("right")).abs() < 1.0);
    assert!(((both - alone) - 2.0 * (note("right") - alone)).abs() < 2.0);
}

#[test]
fn namespaces_of_class_diagrams_are_compact() {
    // Twelve classes that nothing joins do not stand in one long row, alone
    // or in a namespace.
    let classes: String = (0..12).map(|i| format!("    class Part{i}\n")).collect();
    for src in [
        format!("classDiagram\n{classes}"),
        format!("classDiagram\n  namespace N {{\n{classes}  }}"),
        format!("classDiagram\n  direction LR\n  namespace N {{\n{classes}  }}"),
    ] {
        let scene = scene_of(&src);
        let shape = scene.width / scene.height;
        assert!((0.3..4.0).contains(&shape), "{shape}: {src}");
    }
    // A class without relations stands among the others of its namespace and
    // does not stretch it up to the first rank.
    let chain = "  A --> B\n  B --> C\n  C --> D";
    let with = scene_of(&format!(
        "classDiagram\n  namespace N {{\n    class D\n    class Alone\n  }}\n{chain}"
    ));
    let without = scene_of(&format!(
        "classDiagram\n  namespace N {{\n    class D\n  }}\n{chain}"
    ));
    assert!(with.height < without.height + 1.0);
}

#[test]
fn texts_at_the_ends_of_relations_cover_nothing() {
    use iteru::scene::{Item, Role};
    let targets = ["Phone", "Boss", "Desk", "Car", "House", "Person"];
    let relations: String = (targets.iter())
        .map(|t| format!("  Company \"1\" --> \"0..*\" {t} : knows\n"))
        .collect();
    for dir in ["TB", "LR"] {
        let scene = scene_of(&format!("classDiagram\n  direction {dir}\n{relations}"));
        let mut boxes = Vec::new();
        let mut texts = Vec::new();
        for item in &scene.items {
            let Item::Group(g) = item else { continue };
            match g.role {
                Role::Node => boxes.push(item.bounds().unwrap()),
                Role::EdgeLabel => texts.push(item.bounds().unwrap()),
                _ => {}
            }
        }
        assert_eq!((boxes.len(), texts.len()), (7, 18));
        let meet = |a: &iteru::geom::Rect, b: &iteru::geom::Rect| {
            a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
        };
        for (i, t) in texts.iter().enumerate() {
            assert!(boxes.iter().all(|b| !meet(t, b)), "{dir}: {t:?} on a class");
            assert!(
                texts[i + 1..].iter().all(|o| !meet(t, o)),
                "{dir}: {t:?} on a text"
            );
        }
    }
}

#[test]
fn texts_on_lines_keep_clear_of_other_lines() {
    use iteru::geom::{Point, Rect};
    use iteru::scene::{Geom, Item, Role, Seg};
    // Whether a straight piece runs through a box.
    let cuts = |a: Point, b: Point, r: &Rect| {
        (0..=200).any(|k| {
            let p = a.lerp(b, f64::from(k) / 200.0);
            p.x > r.x && p.x < r.right() && p.y > r.y && p.y < r.bottom()
        })
    };
    let mut state = 88_172_645_463_325_252u64;
    let mut below = |n: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % n
    };
    for (head, allowed) in [("", 0), ("---\nconfig:\n  layout: grid\n---\n", 13)] {
        let (mut on_lines, mut on_boxes) = (0, 0);
        for _ in 0..6 {
            let mut src = format!("{head}flowchart TB\n");
            for _ in 0..22 {
                src += &format!(" N{} -->|goes to| N{}\n", below(13), below(13));
            }
            let scene = scene_of(&src);
            let (mut lines, mut texts, mut boxes) = (Vec::new(), Vec::new(), Vec::new());
            for item in &scene.items {
                let Item::Group(g) = item else { continue };
                match g.role {
                    Role::Edge => {
                        let Some(Item::Shape(s)) = g.items.first() else {
                            continue;
                        };
                        let points: Vec<Point> = match &s.geom {
                            Geom::Line { from, to } => vec![*from, *to],
                            Geom::Path { segments } => (segments.iter())
                                .filter_map(|s| match s {
                                    Seg::Move(p) | Seg::Line(p) => Some(*p),
                                    Seg::Quad(_, p) | Seg::Cubic(_, _, p) => Some(*p),
                                    Seg::Close => None,
                                })
                                .collect(),
                            _ => continue,
                        };
                        lines.push(((g.from.clone(), g.to.clone()), points));
                    }
                    Role::EdgeLabel => {
                        texts.push(((g.from.clone(), g.to.clone()), item.bounds().unwrap()));
                    }
                    Role::Node => boxes.push(item.bounds().unwrap()),
                    _ => {}
                }
            }
            assert_eq!(texts.len(), 22);
            for (ends, r) in &texts {
                let r = Rect::new(r.x + 2.0, r.y + 2.0, r.w - 4.0, r.h - 4.0);
                on_lines += usize::from(lines.iter().any(|(other, points)| {
                    other != ends && points.windows(2).any(|w| cuts(w[0], w[1], &r))
                }));
                on_boxes += usize::from(boxes.iter().any(|b| {
                    b.x < r.right() && r.x < b.right() && b.y < r.bottom() && r.y < b.bottom()
                }));
            }
        }
        assert_eq!(on_boxes, 0, "{head}");
        assert!(on_lines <= allowed, "{head}: {on_lines}");
    }
}

#[test]
fn mind_maps_also_grow_all_around_the_root() {
    use iteru::scene::{Item, Role};
    let body: String = (0..5)
        .map(|i| {
            let leaves: String = (0..4).map(|j| format!("      Leaf {i} {j}\n")).collect();
            format!("    Branch {i}\n{leaves}")
        })
        .collect();
    let boxes = |layout: &str| {
        let scene = scene_of(&format!(
            "---\nconfig:\n  layout: {layout}\n---\nmindmap\n  Root\n{body}"
        ));
        (scene.items.iter())
            .filter_map(|i| match i {
                Item::Group(g) if g.role == Role::Node => Some((g.id.clone(), i.bounds()?)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let around = boxes("radial");
    assert_eq!(around.len(), 26);
    for (i, (_, a)) in around.iter().enumerate() {
        for (_, b) in &around[i + 1..] {
            let apart =
                a.right() <= b.x || b.right() <= a.x || a.bottom() <= b.y || b.bottom() <= a.y;
            assert!(apart, "{a:?} {b:?}");
        }
    }
    // Some stand above the root and some below, and not only beside it.
    let root = around
        .iter()
        .find(|(id, _)| id.as_deref() == Some("Root"))
        .unwrap()
        .1;
    let over = |above: bool| {
        (around.iter()).any(|(_, r)| {
            let near = (r.center().x - root.center().x).abs() < 80.0;
            near && if above {
                r.bottom() < root.y
            } else {
                r.y > root.bottom()
            }
        })
    };
    assert!(over(true) && over(false));
    // Mermaid's name for it, and its name for branches on both sides.
    assert_eq!(boxes("cose-bilkent"), around);
    assert_eq!(boxes("tidy-tree"), boxes("dagre"));
}

#[test]
fn info_says_that_there_is_nothing_to_draw() {
    let e = input_error("info\n");
    assert!(e.contains("is not a diagram"), "{e}");
}

/// A drawing around `inner`, read as an icon.
fn icon_of(inner: &str) -> Result<iteru::icons::Icon, Error> {
    iteru::icons::from_svg(
        "x",
        &format!("<svg viewBox='0 0 9 9'><path d='M0 0h9v9z'/>{inner}</svg>"),
    )
}

#[test]
fn text_in_a_drawing_is_counted_with_every_use_and_where_it_is_not_seen() {
    let words = "ab ".repeat(100);
    let hidden = |text: &str| format!("<text id='t' visibility='hidden'>{text}</text>");
    icon_of(&hidden(&words)).unwrap();
    let too_much = |inner: &str| {
        let e = icon_of(inner).unwrap_err().to_string();
        assert!(e.contains("too much text"), "{e}");
    };
    // Much text that is not seen.
    too_much(&hidden(&words.repeat(70)));
    // A little that is used many times, and in pieces of its own.
    let uses = "<use href='#t'/>".repeat(80);
    too_much(&format!("<defs>{}</defs>{uses}", hidden(&words)));
    let pieces = format!("<tspan>{words}</tspan>").repeat(70);
    too_much(&hidden(&pieces));
    too_much(&hidden(&format!("<![CDATA[{}]]>", words.repeat(70))));
    // As what says where something is seen, too.
    too_much(&format!(
        "<clipPath id='c'><text>{}</text></clipPath><path clip-path='url(#c)' d='M0 0h5v5z'/>",
        words.repeat(70)
    ));
}

#[test]
fn the_pictures_in_a_drawing_have_a_size_together() {
    // The beginning of a PNG file, which says how large it is. Two of these
    // have more pixels than all pictures of a drawing may have.
    let mut file = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    file.extend([0, 0, 0x10, 0, 0, 0, 0x08, 0x01, 1, 0, 0, 0, 0, 0, 0, 0, 0]);
    let picture = iteru::picture::Picture::new(&file).unwrap();
    assert_eq!((picture.width(), picture.height()), (4096, 2049));
    let image = |id: &str| {
        format!(
            "<image id='{id}' visibility='hidden' width='9' height='9' href='{}'/>",
            picture.to_uri()
        )
    };
    // One of them, however often it is used, is one picture.
    let uses = "<use href='#a'/>".repeat(5);
    icon_of(&format!("{}{uses}", image("a"))).unwrap();
    let e = icon_of(&format!("{}{}", image("a"), image("b"))).unwrap_err();
    assert!(
        e.to_string().contains("pictures in it are too large"),
        "{e}"
    );
}

#[test]
fn the_rules_of_style_in_a_drawing_are_work_that_is_counted() {
    // Each rule asks for many classes, and the element has a long list of
    // them: comparing them is the work.
    let classes: Vec<String> = (0..8).map(|i| format!("c{i}")).collect();
    let rule = format!(".{} {{ fill: red }}", classes.join("."));
    let long = "x ".repeat(8_000);
    let drawing = |rules: usize| {
        icon_of(&format!(
            "<style>{}</style><path class='{long}' d='M0 0h5v5z'/>",
            rule.repeat(rules)
        ))
    };
    drawing(3).unwrap();
    let e = drawing(1_000).unwrap_err().to_string();
    assert!(e.contains("too many rules of style"), "{e}");
}
