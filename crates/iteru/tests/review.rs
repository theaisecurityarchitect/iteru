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
        src.push_str(&format!("  link A: Page {i} @ https://example.org/{i}\n"));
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
        "%% first a remark\n%%{init: {\"theme\": \"forest\"}}%%\n%% and one more\nflowchart TB\n  A-->B %% after a statement\n  B[\"50 %% done\"] --> C[x %% y]\n  %% C-->D\n",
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
    let said = input_error("%% remark\n%%{init: {}}%%\nflowchart TB\n  A --> %% nothing\n");
    assert!(said.starts_with("line 4,"), "{said}");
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
