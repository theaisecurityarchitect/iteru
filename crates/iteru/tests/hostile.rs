//! Input is hostile: every limit is reached once, and broken, huge and
//! malicious input ends in an error or a harmless picture, never in a crash.

mod common;

use std::time::{Duration, Instant};

use common::{Rng, check_svg_is_harmless, read_png, read_xml};
use iteru::{Error, Limits};

const FIXTURES: &[&str] = &[
    include_str!("fixtures/flowchart.mmd"),
    include_str!("fixtures/flowchart_shapes.mmd"),
    include_str!("fixtures/sequence.mmd"),
    include_str!("fixtures/er.mmd"),
    include_str!("fixtures/class.mmd"),
    include_str!("fixtures/state.mmd"),
    include_str!("fixtures/pie.mmd"),
    include_str!("fixtures/gantt.mmd"),
    include_str!("fixtures/xychart.mmd"),
    include_str!("fixtures/quadrant.mmd"),
    include_str!("fixtures/radar.mmd"),
    include_str!("fixtures/timeline.mmd"),
    include_str!("fixtures/journey.mmd"),
    include_str!("fixtures/packet.mmd"),
    include_str!("fixtures/kanban.mmd"),
    include_str!("fixtures/treemap.mmd"),
    include_str!("fixtures/sankey.mmd"),
    include_str!("fixtures/mindmap.mmd"),
    include_str!("fixtures/gitgraph.mmd"),
    include_str!("fixtures/requirement.mmd"),
    include_str!("fixtures/c4.mmd"),
    include_str!("fixtures/usecase.mmd"),
    include_str!("fixtures/data.mmd"),
    include_str!("fixtures/zenuml.mmd"),
    include_str!("fixtures/agentflow.mmd"),
    include_str!("fixtures/swimlane.mmd"),
    include_str!("fixtures/railroad.mmd"),
    include_str!("fixtures/wardley.mmd"),
    include_str!("fixtures/eventmodeling.mmd"),
    include_str!("fixtures/cynefin.mmd"),
    include_str!("fixtures/venn.mmd"),
    include_str!("fixtures/ishikawa.mmd"),
    include_str!("fixtures/treeview.mmd"),
    include_str!("fixtures/architecture.mmd"),
    include_str!("fixtures/block.mmd"),
];

fn draw(src: &str, limits: &Limits) -> Result<iteru::Scene, Error> {
    let doc = iteru::read(src, limits)?;
    iteru::render(&doc, limits)
}

fn is_limit(r: Result<iteru::Scene, Error>, word: &str) {
    match r {
        Err(Error::Limit(m)) => assert!(m.contains(word), "the limit says {m:?}, not {word:?}"),
        Err(e) => panic!("expected the limit on {word}, got the error {e}"),
        Ok(_) => panic!("expected the limit on {word}, got a picture"),
    }
}

/// Draws and checks that the result, if there is one, is a clean SVG.
fn survive(src: &str, limits: &Limits) -> Option<String> {
    match draw(src, limits) {
        Ok(scene) => {
            let svg = scene.to_svg();
            let xml = read_xml(&svg).unwrap_or_else(|e| panic!("{e}\ninput: {src:?}"));
            check_svg_is_harmless(&xml).unwrap_or_else(|e| panic!("{e}\ninput: {src:?}"));
            assert!(scene.width.is_finite() && scene.height.is_finite());
            Some(svg)
        }
        Err(Error::Input(problems)) => {
            // An error is fine; it must say what is wrong, and where if it
            // names a place.
            assert!(!problems.is_empty(), "an error without a problem");
            for p in &problems {
                assert!(!p.message.trim().is_empty(), "an empty message for {src:?}");
                assert_eq!(p.line == 0, p.column == 0, "half a place: {p:?}");
            }
            None
        }
        Err(Error::Limit(m)) => {
            assert!(m.contains("limited to"), "{m}");
            None
        }
        // Reading and drawing write nothing, so nothing can fail to be written.
        Err(e) => panic!("an error of the wrong kind: {e}\ninput: {src:?}"),
    }
}

// --- Every limit is reached once ---------------------------------------------

#[test]
fn limit_input_bytes() {
    let limits = Limits {
        max_input_bytes: 64,
        ..Limits::default()
    };
    let long = format!("flowchart TB\n  A[{}]", "x".repeat(100));
    is_limit(draw(&long, &limits), "input");
    let json = format!(
        r#"{{"iteru":1,"kind":"flowchart","nodes":[{{"id":"a","label":"{}"}}]}}"#,
        "x".repeat(100)
    );
    is_limit(draw(&json, &limits), "input");
    assert!(draw("flowchart TB\n  A --> B", &limits).is_ok());
}

#[test]
fn limit_nodes() {
    let limits = Limits {
        max_nodes: 5,
        ..Limits::default()
    };
    is_limit(
        draw("flowchart TB\n  A-->B-->C-->D-->E-->F", &limits),
        "nodes",
    );
    assert!(draw("flowchart TB\n  A-->B-->C-->D-->E", &limits).is_ok());
    let seq = "sequenceDiagram\n  participant A\n  participant B\n  participant C\n  participant D\n  participant E\n  participant F";
    is_limit(draw(seq, &limits), "participants");
    let er = "erDiagram\n  A\n  B\n  C\n  D\n  E\n  F";
    is_limit(draw(er, &limits), "entities");
}

#[test]
fn limit_edges() {
    let limits = Limits {
        max_edges: 3,
        ..Limits::default()
    };
    is_limit(draw("flowchart TB\n  A-->B-->C-->D-->E", &limits), "edges");
    assert!(draw("flowchart TB\n  A-->B-->C-->D", &limits).is_ok());
    let seq = "sequenceDiagram\n  A->>B: 1\n  B->>A: 2\n  A->>B: 3\n  B->>A: 4";
    is_limit(draw(seq, &limits), "messages");
    let er = "erDiagram\n  A ||--o{ B : x\n  B ||--o{ C : x\n  C ||--o{ D : x\n  D ||--o{ E : x";
    is_limit(draw(er, &limits), "relationships");
}

#[test]
fn limit_depth() {
    let limits = Limits {
        max_depth: 3,
        ..Limits::default()
    };
    let mut flow = String::from("flowchart TB\n");
    for i in 0..5 {
        flow.push_str(&format!("subgraph s{i}\n"));
    }
    flow.push_str("A\n");
    flow.push_str(&"end\n".repeat(5));
    is_limit(draw(&flow, &limits), "nesting");
    let mut seq = String::from("sequenceDiagram\n  participant A\n");
    seq.push_str(&"loop x\n".repeat(5));
    seq.push_str("A->>A: hi\n");
    seq.push_str(&"end\n".repeat(5));
    is_limit(draw(&seq, &limits), "nesting");
    // JSON that is nested deeper than any diagram needs.
    let json = format!(
        r#"{{"iteru":1,"kind":"flowchart","config":{}1{}}}"#,
        "[".repeat(200),
        "]".repeat(200)
    );
    is_limit(draw(&json, &limits), "nesting");
}

#[test]
fn limit_label_and_text_chars() {
    let limits = Limits {
        max_label_chars: 20,
        ..Limits::default()
    };
    let long = format!("flowchart TB\n  A[{}]", "x".repeat(21));
    is_limit(draw(&long, &limits), "label");
    let fits = format!("flowchart TB\n  A[{}]", "x".repeat(20));
    assert!(draw(&fits, &limits).is_ok());

    let limits = Limits {
        max_text_chars: 50,
        ..Limits::default()
    };
    let mut many = String::from("flowchart TB\n");
    for i in 0..10 {
        many.push_str(&format!("  n{i}[{}]\n", "y".repeat(10)));
    }
    is_limit(draw(&many, &limits), "text");
}

#[test]
fn limit_scene_items() {
    let limits = Limits {
        max_scene_items: 10,
        ..Limits::default()
    };
    is_limit(
        draw("flowchart TB\n  A-->B-->C-->D-->E-->F-->G", &limits),
        "shapes",
    );
    assert!(draw("flowchart TB\n  A", &limits).is_ok());
}

#[test]
fn limit_dimension_and_pixels() {
    let limits = Limits {
        max_dimension: 300.0,
        ..Limits::default()
    };
    is_limit(
        draw("flowchart TB\n  A-->B-->C-->D-->E-->F-->G-->H", &limits),
        "width and height",
    );
    let small = draw("flowchart TB\n  A", &limits).unwrap();
    // The PNG has its own check, after scaling.
    match small.to_png(50.0, &limits) {
        Err(Error::Limit(m)) => assert!(m.contains("width and height"), "{m}"),
        other => panic!("expected a limit, got {:?}", other.map(|v| v.len())),
    }
    let limits = Limits {
        max_pixels: 1_000,
        ..Limits::default()
    };
    match small.to_png(1.0, &limits) {
        Err(Error::Limit(m)) => assert!(m.contains("pixels"), "{m}"),
        other => panic!("expected a limit, got {:?}", other.map(|v| v.len())),
    }
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(matches!(
            small.to_png(bad, &Limits::default()),
            Err(Error::Output(_))
        ));
    }
}

#[test]
fn limit_time() {
    let limits = Limits {
        max_time: Duration::ZERO,
        ..Limits::default()
    };
    let mut src = String::from("flowchart TB\n");
    for i in 0..60 {
        src.push_str(&format!(
            "  n{i} --> n{}\n  n{i} --> n{}\n",
            (i * 7 + 3) % 60,
            (i * 11 + 5) % 60
        ));
    }
    is_limit(draw(&src, &limits), "time");
    // With time, the same diagram is drawn.
    assert!(draw(&src, &Limits::default()).is_ok());
    let scene = draw("flowchart TB\n  A-->B", &Limits::default()).unwrap();
    assert!(matches!(scene.to_png(1.0, &limits), Err(Error::Limit(_))));
}

// --- Malicious content -------------------------------------------------------

#[test]
fn scripts_and_links_do_not_reach_the_svg() {
    let limits = Limits::default();
    let cases = [
        "flowchart TB\n  A[\"<script>alert(1)</script>Hello\"] --> B[\"<img src=x onerror=alert(1)>\"]\n  click A \"javascript:alert(1)\" \"tip\"\n  click B href \"data:text/html,<script>1</script>\"",
        "flowchart TB\n  A[\"<a href='javascript:alert(1)'>x</a>\"]\n  A -- \"<style>*{display:none}</style>label\" --> B\n  subgraph S [\"<svg onload=alert(1)>\"]\n  B\n  end",
        "flowchart TB\n  A[\"]]><script>x</script>\"] --> B[\"&lt;script&gt;alert(1)&lt;/script&gt;\"]\n  style A fill:url(#x),stroke:javascript:alert(1)",
        "sequenceDiagram\n  participant A as <script>alert(1)</script>\n  A->>A: <iframe src=\"javascript:alert(1)\"></iframe>\n  Note over A: <b onclick=\"alert(1)\">bold</b>\n  link A: Evil @ javascript:alert(1)",
        "erDiagram\n  \"<script>alert(1)</script>\" {\n    string name \"<img src=x onerror=alert(1)>\"\n  }\n  A ||--o{ B : \"<script>x</script>\"",
        "---\ntitle: \"<script>alert(1)</script>\"\n---\nflowchart TB\n  accTitle: </title><script>alert(1)</script>\n  accDescr: </desc><script>alert(2)</script>\n  A",
    ];
    for src in cases {
        let svg = survive(src, &limits).unwrap_or_else(|| panic!("no picture for {src:?}"));
        let xml = read_xml(&svg).unwrap();
        assert_eq!(xml.count("script"), 0);
        for bad in [
            "<script", "<img", "<iframe", "<a ", "onerror=", "onload=", "onclick=", "href",
        ] {
            assert!(!svg.contains(bad), "{bad:?} in the SVG for {src:?}");
        }
        for e in &xml.elements {
            for (k, v) in &e.attributes {
                assert!(!k.starts_with("on"), "the attribute {k}");
                assert!(
                    !v.to_ascii_lowercase().contains("javascript:") || k.starts_with("aria"),
                    "{k}={v:?}"
                );
            }
        }
    }
}

#[test]
fn json_with_wrong_values_is_refused_with_a_place() {
    let limits = Limits::default();
    let cases = [
        (
            r#"{"iteru":1,"kind":"flowchart","nodes":[{"id":"a"}],"edges":[{"from":"a","to":"b"}]}"#,
            "/edges/0/to",
        ),
        (
            r#"{"iteru":1,"kind":"flowchart","nodes":[{"id":"a"},{"id":"a"}]}"#,
            "/nodes/1",
        ),
        (
            r#"{"iteru":1,"kind":"flowchart","nodes":[{"id":"a","shape":"blob"}]}"#,
            "/nodes/0/shape",
        ),
        (
            r#"{"iteru":1,"kind":"flowchart","nodes":[{"id":"a","fill":"url(#x)"}]}"#,
            "/nodes/0",
        ),
        (r#"{"iteru":2,"kind":"flowchart"}"#, ""),
        (r#"{"iteru":1,"kind":"hologram"}"#, ""),
        (
            r#"{"iteru":1,"kind":"sequence","participants":[{"id":"a"}],"events":[{"type":"message","from":"a","to":"zz","text":"x"}]}"#,
            "/events/0",
        ),
        (
            r#"{"iteru":1,"kind":"er","entities":[{"id":"A"}],"relationships":[{"from":"A","to":"B","from_cardinality":"exactly-one","to_cardinality":"zero-or-more"}]}"#,
            "/relationships/0",
        ),
        (
            r#"{"iteru":1,"kind":"flowchart","nodes":[{"id":"a"}],"subgraphs":[{"id":"s","members":["t"]},{"id":"t","members":["s"]}]}"#,
            "/subgraphs",
        ),
    ];
    for (json, place) in cases {
        match draw(json, &limits) {
            Err(Error::Input(problems)) => {
                assert!(!problems.is_empty());
                assert!(
                    problems.iter().any(|p| p.path.starts_with(place)),
                    "{json}: the problems {problems:?} do not point to {place}"
                );
            }
            other => panic!(
                "{json}: expected an input error, got {:?}",
                other.map(|_| ())
            ),
        }
    }
    for junk in [
        "{",
        "{}",
        "[]",
        "{\"iteru\":1}",
        "{\"iteru\":\"1\",\"kind\":\"er\"}",
        "null",
        "{\"iteru\":1,\"kind\":\"er\",\"entities\":7}",
    ] {
        assert!(draw(junk, &limits).is_err(), "{junk} was accepted");
    }
}

#[test]
fn wild_numbers_in_the_config_are_tamed() {
    let limits = Limits::default();
    for value in [
        "1e308",
        "-1e308",
        "0",
        "-5",
        "99999999999",
        "\"NaN\"",
        "null",
        "true",
        "[1,2]",
        "{}",
    ] {
        let src = format!(
            "%%{{init: {{\"fontSize\": {value}, \"flowchart\": {{\"nodeSpacing\": {value}, \"rankSpacing\": {value}, \"padding\": {value}, \"wrappingWidth\": {value}, \"diagramPadding\": {value}}}, \"sequence\": {{\"actorMargin\": {value}, \"width\": {value}, \"height\": {value}, \"messageMargin\": {value}}}, \"er\": {{\"minEntityWidth\": {value}, \"entityPadding\": {value}}}, \"themeVariables\": {{\"primaryColor\": {value}, \"fontSize\": {value}}}}}}}%%\n"
        );
        for body in [
            "flowchart TB\n  A[One] --> B[Two]",
            "sequenceDiagram\n  A->>B: hi",
            "erDiagram\n  A ||--o{ B : has",
        ] {
            let scene =
                draw(&format!("{src}{body}"), &limits).unwrap_or_else(|e| panic!("{value}: {e}"));
            assert!(
                scene.width >= 8.0 && scene.width < 20_000.0,
                "{value}: {}",
                scene.width
            );
            assert!(
                scene.height >= 8.0 && scene.height < 20_000.0,
                "{value}: {}",
                scene.height
            );
        }
    }
}

#[test]
fn odd_text_does_no_harm() {
    let limits = Limits::default();
    let cases = [
        "",
        " ",
        "\n\n\n",
        "\u{feff}",
        "flowchart",
        "flowchart TB",
        "flowchart TB\n",
        "flowchart XX\n A",
        "graph\nA",
        "flowchart TB\n  A[",
        "flowchart TB\n  A[\"unclosed",
        "flowchart TB\n  A --",
        "flowchart TB\n  -->",
        "flowchart TB\n  A --> ",
        "flowchart TB\n  subgraph",
        "flowchart TB\n  end",
        "flowchart TB\n  subgraph a\n  subgraph a\n  end\n  end",
        "flowchart TB\n  A\u{0}B --> C\u{7}",
        "flowchart TB\n  A[\u{202e}reversed\u{202c}] --> B[\u{200b}\u{200b}]",
        "flowchart TB\n  A[😀👨‍👩‍👧‍👦 漢字 العربية עברית देवनागरी]",
        "flowchart TB\n  A[a\u{0301}\u{0301}\u{0301}\u{0301}]",
        "flowchart TB\n  A[\"`**unclosed bold`\"]",
        "flowchart TB\n  A[\"&#99999999999; &#x110000; &nosuch; #35; #9999999;\"]",
        "flowchart TB\n  A & B & C --> A & B & C",
        "flowchart TB\n  A --> A --> A --> A",
        "flowchart TB\n  classDef x fill:#zzz,stroke-width:1e99px\n  A:::x",
        "flowchart TB\n  style A fill:\n  linkStyle 99 stroke:red\n  A-->B",
        "flowchart TB\n  linkStyle -1 stroke:red\n  A-->B",
        "sequenceDiagram",
        "sequenceDiagram\n  A->>",
        "sequenceDiagram\n  end",
        "sequenceDiagram\n  loop\n",
        "sequenceDiagram\n  else x",
        "sequenceDiagram\n  deactivate A",
        "sequenceDiagram\n  A->>B: x\n  deactivate A\n  deactivate A\n  destroy A\n  A->>B: again",
        "sequenceDiagram\n  Note over A,B,C: x",
        "sequenceDiagram\n  box\n  box\n  end",
        "sequenceDiagram\n  autonumber 99999999999999999999 -5",
        "erDiagram",
        "erDiagram\n  A {",
        "erDiagram\n  A ||--",
        "erDiagram\n  A ||--o{ A : self",
        "erDiagram\n  A { int }",
        "erDiagram\n  A }{ B",
        "%%{init: {",
        "%%{init: {\"theme\": \"nosuch\"}}%%\nflowchart TB\n A",
        "---\n---\n",
        "---\ntitle: x\n",
        "---\nconfig:\n  theme: [\n---\nflowchart TB\n A",
        "pie\n  \"a\": 1",
        "holo TB",
    ];
    for src in cases {
        survive(src, &limits);
    }
    // Long runs of one character.
    for piece in [
        "[",
        "]",
        "(",
        "{",
        "-",
        ">",
        "&",
        "|",
        "\"",
        "`",
        "<",
        "%",
        ":",
        ";",
        "\n",
        "\t",
        "A-->",
        "subgraph a\n",
        "end\n",
        "#",
        "*",
        "_",
        "~",
    ] {
        for head in ["flowchart TB\n", "sequenceDiagram\n", "erDiagram\n"] {
            let src = format!("{head}{}", piece.repeat(3000));
            survive(&src, &limits);
        }
    }
}

#[test]
fn large_diagrams_finish_in_time() {
    let limits = Limits::default();
    // A long chain, a wide fan and a dense tangle.
    let mut chain = String::from("flowchart TB\n");
    for i in 0..300 {
        chain.push_str(&format!("  n{i} --> n{}\n", i + 1));
    }
    let mut fan = String::from("flowchart LR\n");
    for i in 0..250 {
        fan.push_str(&format!("  root --> leaf{i}[Leaf number {i}]\n"));
    }
    let mut tangle = String::from("flowchart TB\n");
    for i in 0..120 {
        for k in [1, 7, 31] {
            tangle.push_str(&format!("  n{i} -- l{k} --> n{}\n", (i * k + k) % 120));
        }
    }
    let mut seq = String::from("sequenceDiagram\n");
    for i in 0..600 {
        seq.push_str(&format!(
            "  P{} ->> P{}: Message {i}\n",
            i % 30,
            (i * 7 + 1) % 30
        ));
    }
    let mut er = String::from("erDiagram\n");
    for i in 0..150 {
        er.push_str(&format!("  E{i} ||--o{{ E{} : rel\n", (i * 13 + 1) % 150));
    }
    for (name, src) in [
        ("chain", chain),
        ("fan", fan),
        ("tangle", tangle),
        ("sequence", seq),
        ("er", er),
    ] {
        let start = Instant::now();
        let result = draw(&src, &limits);
        let took = start.elapsed();
        // Each of these is drawn, and well inside the time limit, even in a
        // build without optimisation on a busy machine.
        assert!(took < limits.max_time, "{name} took {took:?}");
        let scene = result.unwrap_or_else(|e| panic!("{name}: {e}"));
        let xml = read_xml(&scene.to_svg()).unwrap();
        check_svg_is_harmless(&xml).unwrap();
    }
}

#[test]
fn a_scene_from_elsewhere_cannot_hurt_the_png_writer() {
    // A scene can be read from JSON, so the PNG writer may see anything.
    let limits = Limits::default();
    let json = r##"{
      "width": 120, "height": 80, "background": "#ffffff", "kind": "flowchart",
      "items": [
        {"type":"shape","geom":{"kind":"rect","x":-1e30,"y":-1e30,"width":2e30,"height":2e30,"radius":1e30},"fill":"#ff0000"},
        {"type":"shape","geom":{"kind":"rect","x":-5000,"y":-5000,"width":10000,"height":10000},"fill":"#00ff0080"},
        {"type":"shape","geom":{"kind":"ellipse","center":[60,40],"rx":1e300,"ry":-5},"fill":"#0000ff","stroke":{"paint":"#000000","thickness":1e300,"dash":[1e-300,1e-300]}},
        {"type":"shape","geom":{"kind":"line","from":[-1e9,40],"to":[1e9,40]},"stroke":{"paint":"#000000","thickness":3,"dash":[0,0]}},
        {"type":"shape","geom":{"kind":"polygon","points":[]},"fill":"#000000"},
        {"type":"shape","geom":{"kind":"path","segments":[{"line":[1,1]},"close"]},"fill":"#000000"},
        {"type":"text","x":1e30,"y":10,"size":1e30,"width":5,"runs":[{"text":"far away","color":"#000000","width":40}]},
        {"type":"text","x":10,"y":20,"size":12,"width":50,"rotate":1e30,"runs":[{"text":"turned","color":"#000000","width":40}]},
        {"type":"text","x":10,"y":60,"size":12,"width":50,"runs":[{"text":"seen","color":"#000000","width":40,"underline":true,"strike":true}]}
      ]
    }"##;
    let scene: iteru::Scene = match serde_json::from_str(json) {
        Ok(s) => s,
        Err(e) => panic!("the scene JSON of this test is wrong: {e}"),
    };
    let png = scene.to_png(2.0, &limits).unwrap();
    let pic = read_png(&png);
    assert_eq!((pic.width, pic.height), (240, 160));
    // The green veil of the second shape lies over the whole picture.
    let p = pic.pixel(5, 5);
    assert!(p[1] > p[0] && p[1] > p[2], "{p:?}");
    let xml = read_xml(&scene.to_svg()).unwrap();
    check_svg_is_harmless(&xml).unwrap();
}

#[test]
fn mutated_diagrams_do_no_harm() {
    let limits = Limits {
        max_time: Duration::from_secs(5),
        ..Limits::default()
    };
    const TOKENS: &[&str] = &[
        "-->",
        "---",
        "-.->",
        "==>",
        "~~~",
        "--x",
        "<|--",
        "..|>",
        "*--",
        "()--",
        "~",
        "<<",
        ">>",
        "o--o",
        "<-->",
        "[",
        "]",
        "(",
        ")",
        "{",
        "}",
        "((",
        "))",
        "[[",
        "]]",
        "[(",
        ")]",
        "{{",
        "}}",
        "[/",
        "/]",
        "[\\",
        "\\]",
        ">",
        "|",
        "\"",
        "`",
        "&",
        ":::",
        "@{",
        ";",
        ":",
        "\n",
        "end\n",
        "subgraph ",
        "direction LR\n",
        "classDef ",
        "class ",
        "style ",
        "linkStyle ",
        "click ",
        "%%",
        "%%{init: {",
        "}}%%",
        "loop ",
        "alt ",
        "else ",
        "opt ",
        "par ",
        "and ",
        "critical ",
        "option ",
        "break ",
        "rect ",
        "box ",
        "Note over ",
        "Note right of ",
        "activate ",
        "deactivate ",
        "create participant ",
        "destroy ",
        "autonumber\n",
        "->>",
        "-->>",
        "-x",
        "--)",
        "+",
        "-",
        "||--o{",
        "}|..|{",
        "|o--||",
        " : ",
        "PK",
        "FK",
        "<br/>",
        "<b>",
        "</b>",
        "<script>",
        "&amp;",
        "#quot;",
        "#35;",
        "\u{0}",
        "\u{202e}",
        "\u{feff}",
        "é",
        "漢",
        "😀",
        "1e308",
        "-0",
        "999999999999999999999",
        "---\n",
        "title: ",
        "accTitle: ",
        "accDescr { ",
        "flowchart TB\n",
        "sequenceDiagram\n",
        "erDiagram\n",
        "stateDiagram-v2\n",
        "pie ",
        "gantt\n",
        "xychart-beta\n",
        "quadrantChart\n",
        "packet-beta\n",
        "0-15: \"a\"\n",
        "+4294967295: \"b\"\n",
        "kanban\n",
        "treemap-beta\n",
        "mindmap\n",
        "gitGraph\n",
        "requirementDiagram\n",
        "block\n",
        "block:a:3\n",
        "columns 3\n",
        "space:2 ",
        "a<[\"x\"]>(right)",
        "<[",
        "end\n",
        "architecture-beta\n",
        "group g(cloud)[G]\n",
        "service a(disk)[A] in g\n",
        "junction j\n",
        "a:R --> L:b\n",
        "a{group}:T <-[x]- B:j\n",
        "align row a b\n",
        "treeView\n",
        "\u{251c}\u{2500}\u{2500} a\n",
        "a :::highlight ## b\n",
        "ishikawa-beta\n",
        "venn-beta\n",
        "set A[a]:3\n",
        "union A,B[c]:1\n",
        "text t[d]\n",
        "cynefin-beta\n",
        "complex\n\"a\"\n",
        "clear --> confusion : \"b\"\n",
        "eventmodeling\n",
        "tf 01 ui A.B { x: 1 }\n",
        "rf 02 evt C [[D]] ->> 01\n",
        "data D `json`{\n a\n}\n",
        "wardley\n",
        "component A [0.5, 0.5] label [1, 2] (buy)\n",
        "A +'x'> B\n",
        "pipeline A {\ncomponent B [0.5]\n}\n",
        "annotation 1,[0.5, 0.5] \"x\"\n",
        "evolve A 0.7\n",
        "railroad-ebnf\n",
        "railroad-abnf\n",
        "railroad-peg\n",
        "railroad\n",
        "a = b? | { c } ;\n",
        "a <- !b / [c] ;\n",
        "a = sequence(terminal(\"x\")) ;\n",
        "a =/ 2*3b ;\n",
        "swimlane LR\n",
        "agentflow\n",
        "flow f[\"F\"]\n",
        "global\n",
        "connector c[\"C\"]@{ shape: tool, x: 1 }\n",
        "f@{ view: \"collapsed\" }\n",
        "zenuml\n",
        "A.b(c) {\n",
        "x = new A(1)\n",
        "} else {\n",
        "try {\n",
        "@return A->B: x\n",
        "// note\n",
        "json\n",
        "yaml\n",
        "a.b[0]@{ view: collapsed }\n",
        "a: &x {b: [1, 2]}\n",
        "- *x\n",
        "{\"a\": [1, {\"b\": null}]}\n",
        "k: |\n  text\n",
        "usecase\n",
        "actor A(\"B\")@{ type: hollow } <<C>>\n",
        "systemBoundary s[\"T\"]@{ type: package }\n",
        "A ..> : include B\n",
        "A e@-- \"x\" ---> B\n",
        "json P@{\"a\": [1]}\n",
        "note for A \"`x`\"\n",
        "C4Context\n",
        "C4Deployment\n",
        "Person(a, \"A\")\n",
        "ContainerQueue_Ext(q, $label=\"",
        "Boundary(b, \"B\") {\n",
        "Deployment_Node(n, \"N\", \"x\")",
        "BiRel(a, b, \"x\")\n",
        "Rel_Back(a, b)\n",
        "UpdateElementStyle(a, $bgColor=\"red\")\n",
        "requirement a {\n",
        "element b { type: x }\n",
        "a - satisfies -> b\n",
        "a <- copies - b\n",
        "commit id: \"a\" tag: \"b\"\n",
        "branch b order: 1\n",
        "checkout main\n",
        "merge b type: REVERSE\n",
        "cherry-pick id: \"a\"\n",
        "  id))a((\n",
        "  id)a(\n",
        "  [\"`",
        "`\"]",
        "::icon(a)\n",
        ":::a b\n",
        "sankey-beta\n",
        "\"a\": 10:::c\n",
        "classDef c fill:#f96;\n",
        "a,b,1\n",
        "\"a,\"\"b\",",
        "@{ ticket: X-1, assigned: 'a', priority: 'High' }",
        "@{",
        "    [task]\n",
        "timeline TD\n",
        "timeline\n",
        " : ",
        "\n : event\n",
        "journey\n",
        ": 5: Me, Cat\n",
        ": -1e308: ,,,\n",
        "section\n",
        "quadrant-1 ",
        ": [0.5, 0.5]",
        " radius: 1e9, color: #f00, stroke-width: 9px",
        ":::",
        "classDef c color: red\n",
        "radar-beta\n",
        "axis a[\"A\"], b\n",
        "curve c{1, 2}\n",
        "{ a: 1, b: -1e308 }",
        "ticks 1e9\n",
        "max -1\n",
        "graticule polygon\n",
        "showLegend false\n",
        "x-axis ",
        "y-axis ",
        " --> ",
        "bar [",
        "line [",
        "1e308, ",
        "-0, ",
        "horizontal",
        "dateFormat ",
        "axisFormat %",
        "tickInterval 1",
        "excludes ",
        "weekends",
        "after ",
        "until ",
        ":milestone, ",
        ":vert, ",
        ", 9999-12-31",
        ", 0001-01-01, 99999w",
        "YYYY",
        "section ",
        "showData",
        "\"x\" : -1\n",
        " : ",
        "[*]",
        "<<choice>>",
        "\n--\n",
        "state ",
        "note right of ",
        "end note\n",
        "}",
    ];
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut pictures = 0;
    let mut errors = 0;
    for fixture in FIXTURES {
        for round in 0..70 {
            let mut text: Vec<char> = fixture.chars().collect();
            for _ in 0..1 + rng.below(4) {
                let at = rng.below(text.len().max(1));
                match rng.below(6) {
                    0 => {
                        let n = rng.below(12).min(text.len() - at);
                        text.drain(at..at + n);
                    }
                    1 | 2 => {
                        let token: Vec<char> = TOKENS[rng.below(TOKENS.len())].chars().collect();
                        let times = if rng.below(8) == 0 { 40 } else { 1 };
                        for _ in 0..times {
                            text.splice(at..at, token.iter().copied());
                        }
                    }
                    3 => {
                        text.truncate(at);
                    }
                    4 => {
                        let from = rng.below(text.len().max(1));
                        let n = rng.below(40).min(text.len() - from);
                        let piece: Vec<char> = text[from..from + n].to_vec();
                        text.splice(at..at, piece);
                    }
                    _ => {
                        if at < text.len() {
                            let other = rng.below(text.len());
                            text.swap(at, other);
                        }
                    }
                }
                if text.is_empty() {
                    break;
                }
            }
            let src: String = text.into_iter().collect();
            match survive(&src, &limits) {
                Some(_) => pictures += 1,
                None => errors += 1,
            }
            // Now and then the picture is drawn as a PNG too.
            if round % 10 == 0
                && let Ok(scene) = draw(&src, &limits)
                && scene.width * scene.height < 4.0e6
            {
                let png = scene
                    .to_png(1.0, &limits)
                    .unwrap_or_else(|e| panic!("{e}\ninput: {src:?}"));
                read_png(&png);
            }
        }
    }
    // The test is only worth something if both paths were taken.
    assert!(pictures > 20, "only {pictures} pictures");
    assert!(errors > 20, "only {errors} errors");
}

// --- Class diagrams ----------------------------------------------------------

#[test]
fn limits_on_the_parts_of_a_class_diagram() {
    let few = Limits {
        max_nodes: 3,
        max_edges: 2,
        max_depth: 2,
        max_label_chars: 30,
        ..Limits::default()
    };
    let read = |src: &str| iteru::read(src, &few).map(|_| ());
    is_limit_of(
        read("classDiagram\n  class A\n  class B\n  class C\n  class D"),
        "classes",
    );
    is_limit_of(
        read("classDiagram\n  A --> B\n  B --> A\n  A ..> B"),
        "relations",
    );
    let mut src = String::from("classDiagram\n  class A {\n");
    for i in 0..31 {
        src.push_str(&format!("    +int f{i}\n"));
    }
    src.push_str("  }\n");
    is_limit_of(read(&src), "members");
    is_limit_of(
        read("classDiagram\n  note \"a\"\n  note \"b\"\n  note \"c\"\n  note \"d\""),
        "notes",
    );
    is_limit_of(
        read(
            "classDiagram\n  namespace A {\n  }\n  namespace B {\n  }\n  namespace C {\n  }\n  namespace D {\n  }",
        ),
        "namespaces",
    );
    is_limit_of(
        read("classDiagram\n  namespace A.B.C {\n    class X\n  }"),
        "nesting of namespaces",
    );
    is_limit_of(
        read(
            "classDiagram\n  namespace A {\n  namespace B {\n  namespace C {\n  class X\n  }\n  }\n  }",
        ),
        "nesting of namespaces",
    );
    is_limit_of(
        read(
            "classDiagram\n  classDef a fill:#fff\n  classDef b fill:#fff\n  classDef c fill:#fff\n  classDef d fill:#fff",
        ),
        "style classes",
    );
    let long = "x".repeat(31);
    for src in [
        format!("classDiagram\n  class A {{\n    +{long}\n  }}"),
        format!("classDiagram\n  A : {long}"),
        format!("classDiagram\n  class A[\"{long}\"]"),
        format!("classDiagram\n  A --> B : {long}"),
        format!("classDiagram\n  A \"{long}\" --> B"),
        format!("classDiagram\n  note \"{long}\""),
        format!("classDiagram\n  class A\n  <<{long}>> A"),
    ] {
        is_limit_of(read(&src), "length of");
    }
    // The same limits hold for JSON.
    let d = Limits::default();
    let json = |body: &str| {
        iteru::read(&format!(r#"{{"iteru":1,"kind":"class",{body}}}"#), &few).map(|_| ())
    };
    is_limit_of(
        json(r#""classes":[{"id":"A"},{"id":"B"},{"id":"C"},{"id":"D"}]"#),
        "classes",
    );
    is_limit_of(
        json(
            r#""classes":[{"id":"A"}],"relations":[{"from":"A","to":"A"},{"from":"A","to":"A"},{"from":"A","to":"A"}]"#,
        ),
        "relations",
    );
    is_limit_of(
        json(r#""classes":[{"id":"A"}],"namespaces":[{"id":"N","members":["A","A","A","A"]}]"#),
        "members of a namespace",
    );
    is_limit_of(
        json(
            r#""classes":[{"id":"A"}],"namespaces":[{"id":"N","members":["M"]},{"id":"M","members":["O"]},{"id":"O","members":["A"]}]"#,
        ),
        "nesting of namespaces",
    );
    let many = (0..9)
        .map(|i| format!("\"a{i}\""))
        .collect::<Vec<_>>()
        .join(",");
    let r = iteru::read(
        &format!(r#"{{"iteru":1,"kind":"class","classes":[{{"id":"A","annotations":[{many}]}}]}}"#),
        &d,
    );
    is_limit_of(r.map(|_| ()), "annotations");
    let many = (0..33)
        .map(|i| format!("\"c{i}\""))
        .collect::<Vec<_>>()
        .join(",");
    let r = iteru::read(
        &format!(r#"{{"iteru":1,"kind":"class","classes":[{{"id":"A","css_classes":[{many}]}}]}}"#),
        &d,
    );
    is_limit_of(r.map(|_| ()), "style classes of a class");
}

fn is_limit_of(r: Result<(), Error>, word: &str) {
    match r {
        Err(Error::Limit(m)) => assert!(m.contains(word), "the limit says {m:?}, not {word:?}"),
        Err(e) => panic!("expected the limit on {word}, got the error {e}"),
        Ok(()) => panic!("expected the limit on {word}, got a diagram"),
    }
}

#[test]
fn class_diagram_json_is_checked() {
    let d = Limits::default();
    let problem = |body: &str| {
        let src = format!(r#"{{"iteru":1,"kind":"class",{body}}}"#);
        match iteru::read(&src, &d) {
            Err(Error::Input(p)) => p[0].clone(),
            Err(e) => panic!("{e}"),
            Ok(_) => panic!("read: {src}"),
        }
    };
    let p = problem(r#""classes":[{"id":"Duck"}],"relations":[{"from":"Duck","to":"Duk"}]"#);
    assert_eq!(p.path, "/relations/0/to");
    assert_eq!(p.hint.as_deref(), Some("did you mean \"Duck\"?"));
    let p = problem(r#""classes":[{"id":"A"},{"id":"A"}]"#);
    assert_eq!(p.path, "/classes/1/id");
    let p = problem(r#""classes":[{"id":"A"}],"notes":[{"text":"x","for":"B"}]"#);
    assert_eq!(p.path, "/notes/0/for");
    let p = problem(r#""classes":[{"id":"A"}],"notes":[{"text":""}]"#);
    assert_eq!(p.path, "/notes/0/text");
    let p = problem(r#""classes":[{"id":"A"}],"namespaces":[{"id":"N","members":["A","A"]}]"#);
    assert!(p.message.contains("named twice"), "{}", p.message);
    let p = problem(r#""classes":[{"id":"A"}],"namespaces":[{"id":"A","members":[]}]"#);
    assert_eq!(p.path, "/namespaces/0/id");
    let p = problem(r#""classes":[{"id":"A"}],"namespaces":[{"id":"N","members":["N"]}]"#);
    assert!(p.message.contains("member of itself"), "{}", p.message);
    let p = problem(
        r#""classes":[{"id":"A"}],"namespaces":[{"id":"N","members":["M"]},{"id":"M","members":["N"]}]"#,
    );
    assert!(p.message.contains("ring"), "{}", p.message);
    let p = problem(
        r#""classes":[{"id":"A"}],"namespaces":[{"id":"N","members":["A"]},{"id":"M","members":["A"]}]"#,
    );
    assert!(p.message.contains("already in namespace"), "{}", p.message);
    let p = problem(r#""classes":[{"id":"A","members":[{"text":" "}]}]"#);
    assert_eq!(p.path, "/classes/0/members/0/text");
    let p = problem(r#""classes":[{"id":"A","members":[{"text":"x","visibility":"open"}]}]"#);
    assert_eq!(p.path, "/classes/0/members/0/visibility");
    let p =
        problem(r#""classes":[{"id":"A"}],"relations":[{"from":"A","to":"A","to_end":"arow"}]"#);
    assert_eq!(p.hint.as_deref(), Some("did you mean \"arrow\"?"));
    let p = problem(r#""classes":[{"id":"A","style":{"size":1000}}]"#);
    assert_eq!(p.path, "/classes/0/style/size");
    let p = problem(r#""classes":[{"id":"A","methods":[]}]"#);
    assert!(p.message.contains("unknown field"), "{}", p.message);

    // What is written is what is read, and it draws.
    let src = r##"{"iteru":1,"kind":"class","direction":"LR",
      "classes":[
        {"id":"Account","annotations":["entity"],"generic":"T","members":[
          {"text":"owner: String","visibility":"private"},
          {"text":"deposit(amount: int)","returns":"bool","visibility":"public","static":true},
          {"text":"close()","abstract":true}]},
        {"id":"Bank","label":"The bank","css_classes":["big"],"style":{"fill":"#ffeeee"}}],
      "relations":[{"from":"Bank","to":"Account","from_end":"composition","to_end":"arrow","line":"dotted","label":"keeps","from_label":"1","to_label":"*"}],
      "notes":[{"text":"<script>alert(1)</script>Safe","for":"Bank"}],
      "namespaces":[{"id":"Money","label":"Money matters","members":["Account","Inner"]},{"id":"Inner","members":["Bank"]}],
      "css_classes":{"big":{"stroke":{"paint":"#ff0000","thickness":3}}}}"##;
    let doc = iteru::read(src, &d).unwrap();
    let again = iteru::read(&doc.to_json(), &d).unwrap();
    assert_eq!(doc, again);
    let scene = iteru::render(&doc, &d).unwrap();
    let svg = scene.to_svg();
    let xml = read_xml(&svg).unwrap();
    check_svg_is_harmless(&xml).unwrap();
    for text in [
        "«entity»",
        "Account<T>",
        "-owner: String",
        "+deposit(amount: int) : bool",
        "The bank",
        "Money matters",
        "keeps",
        "Safe",
    ] {
        assert!(xml.text.contains(text), "the SVG lacks {text:?}");
    }
    assert!(!xml.text.contains("alert"));
    read_png(&scene.to_png(1.0, &d).unwrap());
}

// --- State diagrams ----------------------------------------------------------

#[test]
fn limits_on_the_parts_of_a_state_diagram() {
    let few = Limits {
        max_nodes: 3,
        max_edges: 2,
        max_depth: 2,
        max_label_chars: 30,
        ..Limits::default()
    };
    let read = |src: &str| iteru::read(src, &few).map(|_| ());
    is_limit_of(
        read("stateDiagram-v2\n  state A\n  state B\n  state C\n  state D"),
        "states",
    );
    // The dots of a start and an end are states too.
    is_limit_of(
        read("stateDiagram-v2\n  [*] --> A\n  A --> B\n  B --> [*]"),
        "states",
    );
    is_limit_of(
        read("stateDiagram-v2\n  A --> B\n  B --> A\n  A --> A"),
        "transitions",
    );
    is_limit_of(
        read(
            "stateDiagram-v2\n  note right of A : a\n  note right of A : b\n  note right of A : c\n  note right of A : d",
        ),
        "notes",
    );
    is_limit_of(
        read("stateDiagram-v2\n  state A {\n  state B {\n  state C {\n  D\n  }\n  }\n  }"),
        "nesting of states",
    );
    is_limit_of(
        read(
            "stateDiagram-v2\n  classDef a fill:#fff\n  classDef b fill:#fff\n  classDef c fill:#fff\n  classDef d fill:#fff",
        ),
        "classes",
    );
    let long = "x".repeat(31);
    for src in [
        format!("stateDiagram-v2\n  A : {long}"),
        format!("stateDiagram-v2\n  state \"{long}\" as A"),
        format!("stateDiagram-v2\n  A --> B : {long}"),
        format!("stateDiagram-v2\n  note right of A : {long}"),
        format!("stateDiagram-v2\n  note left of A\n  {long}\n  end note"),
    ] {
        is_limit_of(read(&src), "length of");
    }
    // A state has a bounded number of regions, however many states are allowed.
    let d = Limits::default();
    let mut src = String::from("stateDiagram-v2\n  state A {\n");
    for i in 0..70 {
        src.push_str(&format!("    s{i}\n    --\n"));
    }
    src.push_str("    last\n  }\n");
    is_limit_of(iteru::read(&src, &d).map(|_| ()), "regions");

    // The same limits hold for JSON.
    let json = |body: &str| {
        iteru::read(&format!(r#"{{"iteru":1,"kind":"state",{body}}}"#), &few).map(|_| ())
    };
    is_limit_of(
        json(r#""states":[{"id":"A"},{"id":"B"},{"id":"C"},{"id":"D"}]"#),
        "states",
    );
    is_limit_of(
        json(
            r#""states":[{"id":"A"}],"transitions":[{"from":"A","to":"A"},{"from":"A","to":"A"},{"from":"A","to":"A"}]"#,
        ),
        "transitions",
    );
    is_limit_of(
        json(
            r#""states":[{"id":"A"}],"notes":[{"text":"a","for":"A"},{"text":"a","for":"A"},{"text":"a","for":"A"},{"text":"a","for":"A"}]"#,
        ),
        "notes",
    );
    is_limit_of(
        json(r#""states":[{"id":"A","members":["B","B","B","B"]},{"id":"B"}]"#),
        "members of a state",
    );
    is_limit_of(
        json(r#""states":[{"id":"A","members":["B"]},{"id":"B","members":["C"]},{"id":"C"}]"#),
        "nesting of states",
    );
    is_limit_of(
        json(&format!(r#""states":[{{"id":"A","label":"{long}"}}]"#)),
        "length of",
    );
    is_limit_of(
        json(&format!(
            r#""states":[{{"id":"A"}}],"notes":[{{"text":"{long}","for":"A"}}]"#
        )),
        "length of",
    );
    let many = (0..33)
        .map(|i| format!("\"c{i}\""))
        .collect::<Vec<_>>()
        .join(",");
    let r = iteru::read(
        &format!(r#"{{"iteru":1,"kind":"state","states":[{{"id":"A","classes":[{many}]}}]}}"#),
        &d,
    );
    is_limit_of(r.map(|_| ()), "classes of a state");
}

#[test]
fn state_diagram_json_is_checked() {
    let d = Limits::default();
    let problem = |body: &str| {
        let src = format!(r#"{{"iteru":1,"kind":"state",{body}}}"#);
        match iteru::read(&src, &d) {
            Err(Error::Input(p)) => p[0].clone(),
            Err(e) => panic!("{e}"),
            Ok(_) => panic!("read: {src}"),
        }
    };
    let p = problem(r#""states":[{"id":"Open"}],"transitions":[{"from":"Open","to":"Opn"}]"#);
    assert_eq!(p.path, "/transitions/0/to");
    assert_eq!(p.hint.as_deref(), Some("did you mean \"Open\"?"));
    let p = problem(r#""states":[{"id":"A"},{"id":"A"}]"#);
    assert_eq!(p.path, "/states/1/id");
    let p = problem(r#""states":[{"id":""}]"#);
    assert_eq!(p.path, "/states/0/id");
    let p = problem(r#""states":[{"id":"A"}],"notes":[{"text":"x","for":"B"}]"#);
    assert_eq!(p.path, "/notes/0/for");
    let p = problem(r#""states":[{"id":"A","members":["B"]}]"#);
    assert_eq!(p.path, "/states/0/members/0");
    let p = problem(r#""states":[{"id":"A","members":["A"]}]"#);
    assert!(p.message.contains("member of itself"), "{}", p.message);
    let p = problem(r#""states":[{"id":"A","members":["B"]},{"id":"B","members":["A"]}]"#);
    assert!(p.message.contains("ring"), "{}", p.message);
    let p =
        problem(r#""states":[{"id":"A","members":["C"]},{"id":"B","members":["C"]},{"id":"C"}]"#);
    assert!(p.message.contains("already in state"), "{}", p.message);
    let p = problem(r#""states":[{"id":"A","kind":"region","members":["B"]},{"id":"B"}]"#);
    assert_eq!(p.path, "/states/0/kind");
    let p = problem(r#""states":[{"id":"A","members":["R"]},{"id":"R","kind":"region"}]"#);
    assert_eq!(p.path, "/states/1/members");
    let p = problem(r#""states":[{"id":"A","members":["B","B"]},{"id":"B"}]"#);
    assert!(p.message.contains("named twice"), "{}", p.message);
    let p = problem(r#""states":[{"id":"A"}],"notes":[{"text":" ","for":"A"}]"#);
    assert_eq!(p.path, "/notes/0/text");
    // A state has a bounded number of regions in JSON as in text.
    let regions: Vec<String> = (0..65).map(|i| format!("r{i}")).collect();
    let mut states = format!(
        r#"{{"id":"A","members":[{}]}}"#,
        regions
            .iter()
            .map(|r| format!("\"{r}\""))
            .collect::<Vec<_>>()
            .join(",")
    );
    for r in &regions {
        states.push_str(&format!(
            r#",{{"id":"{r}","kind":"region","members":["s{r}"]}},{{"id":"s{r}"}}"#
        ));
    }
    let r = iteru::read(
        &format!(r#"{{"iteru":1,"kind":"state","states":[{states}]}}"#),
        &d,
    );
    is_limit_of(r.map(|_| ()), "regions");
    let p = problem(r#""states":[{"id":"A","kind":"choice","members":["B"]},{"id":"B"}]"#);
    assert_eq!(p.path, "/states/0/members");
    let p = problem(r#""states":[{"id":"A","kind":"choise"}]"#);
    assert_eq!(p.hint.as_deref(), Some("did you mean \"choice\"?"));
    let p = problem(
        r#""states":[{"id":"A","members":["B"]},{"id":"B"}],"transitions":[{"from":"A","to":"B"}]"#,
    );
    assert!(p.message.contains("inside the other"), "{}", p.message);
    let p = problem(
        r#""states":[{"id":"A","members":["B"]},{"id":"B"}],"transitions":[{"from":"A","to":"A"}]"#,
    );
    assert!(p.message.contains("with itself"), "{}", p.message);
    let p = problem(
        r#""states":[{"id":"s","kind":"start"},{"id":"A"}],"transitions":[{"from":"A","to":"s"}]"#,
    );
    assert_eq!(p.path, "/transitions/0/to");
    let p = problem(
        r#""states":[{"id":"e","kind":"end"},{"id":"A"}],"transitions":[{"from":"e","to":"A"}]"#,
    );
    assert_eq!(p.path, "/transitions/0/from");
    let p = problem(r#""states":[{"id":"A"}],"notes":[{"text":"x","for":"A","position":"over"}]"#);
    assert_eq!(p.path, "/notes/0/position");
    let p = problem(r#""states":[{"id":"A","style":{"size":1000}}]"#);
    assert_eq!(p.path, "/states/0/style/size");
    let p = problem(r#""states":[{"id":"A","text":"x"}]"#);
    assert!(p.message.contains("unknown field"), "{}", p.message);

    // What is written is what is read, and it draws in every direction.
    for direction in ["TB", "BT", "LR", "RL"] {
        let src = format!(
            r##"{{"iteru":1,"kind":"state","direction":"{direction}",
      "states":[
        {{"id":"go","kind":"start"}},
        {{"id":"Idle","label":"Waiting <script>alert(1)</script>","classes":["calm"]}},
        {{"id":"Work","members":["one","two"]}},
        {{"id":"one","kind":"region","members":["Dig","pick"]}},
        {{"id":"two","kind":"region","members":["Sing"]}},
        {{"id":"Dig","style":{{"fill":"#ffeeee"}}}},
        {{"id":"pick","kind":"choice"}},
        {{"id":"Sing"}},
        {{"id":"split","kind":"fork"}},
        {{"id":"meet","kind":"join"}},
        {{"id":"stop","kind":"end"}}],
      "transitions":[
        {{"from":"go","to":"Idle"}},
        {{"from":"Idle","to":"split","label":"wake"}},
        {{"from":"split","to":"Work"}},
        {{"from":"split","to":"meet"}},
        {{"from":"Dig","to":"pick","label":"hit"}},
        {{"from":"pick","to":"Dig"}},
        {{"from":"Sing","to":"Sing","label":"again"}},
        {{"from":"Work","to":"meet"}},
        {{"from":"meet","to":"stop"}}],
      "notes":[
        {{"text":"Most of the day","for":"Idle","position":"left-of"}},
        {{"text":"Loud","for":"Sing"}},
        {{"text":"Two things at once","for":"Work"}}],
      "classes":{{"calm":{{"stroke":{{"paint":"#0000ff","thickness":3}}}}}}}}"##
        );
        let doc = iteru::read(&src, &d).unwrap();
        let again = iteru::read(&doc.to_json(), &d).unwrap();
        assert_eq!(doc, again);
        let scene = iteru::render(&doc, &d).unwrap();
        let svg = scene.to_svg();
        let xml = read_xml(&svg).unwrap();
        check_svg_is_harmless(&xml).unwrap();
        for text in [
            "Waiting",
            "Work",
            "Dig",
            "hit",
            "again",
            "Loud",
            "Two things at once",
        ] {
            assert!(
                xml.text.contains(text),
                "{direction}: the SVG lacks {text:?}"
            );
        }
        assert!(!xml.text.contains("alert"));
        read_png(&scene.to_png(1.0, &d).unwrap());
    }
}

// --- Pie charts --------------------------------------------------------------

#[test]
fn pie_charts_are_checked_and_bounded() {
    let few = Limits {
        max_nodes: 3,
        max_label_chars: 30,
        ..Limits::default()
    };
    let read = |src: &str| iteru::read(src, &few).map(|_| ());
    is_limit_of(
        read("pie\n \"a\" : 1\n \"b\" : 1\n \"c\" : 1\n \"d\" : 1"),
        "slices",
    );
    let long = "x".repeat(31);
    is_limit_of(read(&format!("pie\n \"{long}\" : 1")), "length of");
    is_limit_of(read(&format!("pie title {long}\n \"a\" : 1")), "length of");
    let json = |body: &str| {
        iteru::read(&format!(r#"{{"iteru":1,"kind":"pie",{body}}}"#), &few).map(|_| ())
    };
    is_limit_of(
        json(
            r#""slices":[{"label":"a","value":1},{"label":"a","value":1},{"label":"a","value":1},{"label":"a","value":1}]"#,
        ),
        "slices",
    );
    is_limit_of(
        json(&format!(r#""slices":[{{"label":"{long}","value":1}}]"#)),
        "length of",
    );

    let d = Limits::default();
    let problem = |body: &str| {
        let src = format!(r#"{{"iteru":1,"kind":"pie",{body}}}"#);
        match iteru::read(&src, &d) {
            Err(Error::Input(p)) => p[0].clone(),
            Err(e) => panic!("{e}"),
            Ok(_) => panic!("read: {src}"),
        }
    };
    let p = problem(r#""slices":[{"label":"a","value":1},{"label":"b","value":-1}]"#);
    assert_eq!(p.path, "/slices/1/value");
    let p = problem(r#""slices":[{"label":"a","value":1e16}]"#);
    assert_eq!(p.path, "/slices/0/value");
    let p = problem(r#""slices":[{"label":"a","value":"1"}]"#);
    assert_eq!(p.path, "/slices/0/value");
    let p = problem(r#""slices":[{"label":"a"}]"#);
    assert!(p.message.contains("value"), "{}", p.message);
    let p = problem(r#""slices":[{"label":"a","value":1,"colour":"red"}]"#);
    assert!(p.message.contains("unknown field"), "{}", p.message);
    let p = problem(r#""showData":true,"slices":[]"#);
    assert_eq!(p.hint.as_deref(), Some("did you mean \"show_data\"?"));

    // As many slices as are allowed are drawn in time, or refused for the
    // size of the picture, and never anything else.
    let mut src = String::from("pie showData\n");
    for i in 0..2000 {
        src.push_str(&format!(" \"slice {i}\" : {}\n", i % 7));
    }
    let started = std::time::Instant::now();
    match draw(&src, &d) {
        Ok(scene) => assert!(scene.height <= d.max_dimension),
        Err(Error::Limit(m)) => assert!(m.contains("width and height"), "{m}"),
        Err(e) => panic!("{e}"),
    }
    assert!(started.elapsed() < d.max_time);
    let mut src = String::from("pie\n");
    for i in 0..1000 {
        src.push_str(&format!(" \"s{i}\" : 1\n"));
    }
    let scene = draw(&src, &d).unwrap();
    read_png(&scene.to_png(0.25, &d).unwrap());
}

#[test]
fn gantt_charts_are_checked_and_bounded() {
    let few = Limits {
        max_nodes: 3,
        max_label_chars: 30,
        ..Limits::default()
    };
    let read = |src: &str| iteru::read(src, &few).map(|_| ());
    is_limit_of(
        read("gantt\n A : 2024-01-01, 1d\n B : 1d\n C : 1d\n D : 1d"),
        "tasks",
    );
    is_limit_of(
        read("gantt\n section a\n section b\n section c\n section d"),
        "sections",
    );
    let long = "x".repeat(31);
    is_limit_of(
        read(&format!("gantt\n {long} : 2024-01-01, 1d")),
        "length of",
    );
    is_limit_of(read(&format!("gantt\n section {long}")), "length of");
    let json = |body: &str| {
        iteru::read(&format!(r#"{{"iteru":1,"kind":"gantt",{body}}}"#), &few).map(|_| ())
    };
    let task = r#"{"label":"a","start":"2024-01-01","duration":"1d"}"#;
    is_limit_of(
        json(&format!(
            r#""sections":[{{"tasks":[{task},{task}]}},{{"tasks":[{task},{task}]}}]"#
        )),
        "tasks",
    );
    is_limit_of(
        json(&format!(
            r#""sections":[{{"tasks":[{{"label":"{long}","start":"2024-01-01","duration":"1d"}}]}}]"#
        )),
        "length of",
    );

    let d = Limits::default();
    let problem = |body: &str| {
        let src = format!(r#"{{"iteru":1,"kind":"gantt",{body}}}"#);
        match iteru::read(&src, &d) {
            Err(Error::Input(p)) => p[0].clone(),
            Err(e) => panic!("{e}"),
            Ok(_) => panic!("read: {src}"),
        }
    };
    let tasks = |list: &str| format!(r#""sections":[{{"tasks":[{list}]}}]"#);
    let first = r#"{"label":"a","id":"a","start":"2024-01-01","duration":"1d"}"#;
    for (list, path) in [
        (
            r#"{"label":"a","duration":"1d"}"#.to_string(),
            "/sections/0/tasks/0",
        ),
        (
            r#"{"label":"a","start":"2024-01-01"}"#.to_string(),
            "/sections/0/tasks/0",
        ),
        (
            r#"{"label":"a","start":"01.03.2024","duration":"1d"}"#.to_string(),
            "/sections/0/tasks/0/start",
        ),
        (
            r#"{"label":"a","start":"2024-02-30","duration":"1d"}"#.to_string(),
            "/sections/0/tasks/0/start",
        ),
        (
            r#"{"label":"a","start":"10000-01-01","duration":"1d"}"#.to_string(),
            "/sections/0/tasks/0/start",
        ),
        (
            r#"{"label":"a","start":"2024-01-01","duration":"1 fortnight"}"#.to_string(),
            "/sections/0/tasks/0/duration",
        ),
        (
            r#"{"label":"a","start":"2024-01-01","duration":"-1d"}"#.to_string(),
            "/sections/0/tasks/0/duration",
        ),
        (
            r#"{"label":"a","start":"2024-01-01","duration":"1e400d"}"#.to_string(),
            "/sections/0/tasks/0/duration",
        ),
        (
            r#"{"label":"a","start":"9999-12-30","duration":"1w"}"#.to_string(),
            "/sections/0/tasks/0",
        ),
        (
            r#"{"label":"a","start":"2024-01-01","duration":"1d","end":"2024-01-05"}"#.to_string(),
            "/sections/0/tasks/0",
        ),
        (
            r#"{"label":"a","id":"a","start":"2024-01-01","after":["a"],"duration":"1d"}"#
                .to_string(),
            "/sections/0/tasks/0/after",
        ),
        (
            format!(r#"{first},{{"label":"b","after":["zz"],"duration":"1d"}}"#),
            "/sections/0/tasks/1/after/0",
        ),
        (
            format!(r#"{first},{{"label":"b","until":"zz"}}"#),
            "/sections/0/tasks/1/until",
        ),
        (
            format!(r#"{first},{{"label":"b","id":"a","duration":"1d"}}"#),
            "/sections/0/tasks/1/id",
        ),
        (
            format!(
                r#"{first},{{"label":"b","id":"b","after":["c"],"duration":"1d"}},{{"label":"c","id":"c","after":["b"],"duration":"1d"}}"#
            ),
            "/sections/0/tasks/1",
        ),
        (
            format!(r#"{first},{{"label":"b","id":"b","after":["b"],"duration":"1d"}}"#),
            "/sections/0/tasks/1",
        ),
    ] {
        let p = problem(&tasks(&list));
        assert_eq!(p.path, path, "{}: {list}", p.message);
    }
    for (body, path) in [
        (r#""excludes":["someday"],"sections":[]"#, "/excludes/0"),
        (r#""includes":["weekends"],"sections":[]"#, "/includes/0"),
        (r#""tick_interval":"0day","sections":[]"#, "/tick_interval"),
        (r#""today":"tomorrow","sections":[]"#, "/today"),
        (
            r#""excludes":["monday","tuesday","wednesday","thursday","friday","weekends"],"sections":[]"#,
            "/excludes",
        ),
    ] {
        let p = problem(body);
        assert_eq!(p.path, path, "{}: {body}", p.message);
    }
    let p = problem(r#""week_start":"Monday","sections":[]"#);
    assert_eq!(p.path, "/week_start");
    let p = problem(r#""dateFormat":"YYYY","sections":[]"#);
    assert!(p.message.contains("unknown field"), "{}", p.message);
    let p = problem(
        r#""sections":[{"tasks":[{"label":"a","start":"2024-01-01","duration":"1d","colour":"red"}]}]"#,
    );
    assert!(p.message.contains("unknown field"), "{}", p.message);

    // From text the problem is shown where it was written.
    let at = |src: &str| match iteru::read(src, &d) {
        Err(Error::Input(p)) => (p[0].line, p[0].column),
        other => panic!("{other:?}"),
    };
    assert_eq!(
        at("gantt\n A : a, 2024-01-01, 1d\n\n  B : after nobody, 1d"),
        (4, 3)
    );
    assert_eq!(
        at("gantt\n tickInterval soon\n A : a, 2024-01-01, 1d"),
        (2, 2)
    );
    assert_eq!(
        at("gantt\n A : a, 2024-01-01, 1d\n excludes sometimes"),
        (3, 2)
    );
    assert_eq!(
        at("gantt\n dateFormat DD.MM.YYYY\n A : a, 2024-13-01, 1d"),
        (3, 2)
    );
    assert_eq!(at("gantt\n A : a, 2024-01-01, 1d\n weekday funday"), (3, 2));

    // A long chain, each task after the one before, and every day but one
    // left out: worked out in time or refused, and never anything else.
    let mut src = String::from(
        "gantt\n excludes monday, tuesday, wednesday, thursday, friday, saturday\n t0 : t0, 2024-01-01, 3d\n",
    );
    for i in 1..2000 {
        src.push_str(&format!(" t{i} : t{i}, after t{}, 1d\n", i - 1));
    }
    let started = std::time::Instant::now();
    match draw(&src, &d) {
        Ok(scene) => assert!(scene.height <= d.max_dimension),
        Err(Error::Limit(_) | Error::Input(_)) => {}
        Err(e) => panic!("{e}"),
    }
    assert!(started.elapsed() < d.max_time);
    // The same chain written backwards, so that each round settles one task.
    let mut src = String::from("gantt\n");
    for i in (1..2000).rev() {
        src.push_str(&format!(" t{i} : t{i}, after t{}, 1h\n", i - 1));
    }
    src.push_str(" t0 : t0, 2024-01-01, 1h\n");
    let started = std::time::Instant::now();
    match draw(&src, &d) {
        Ok(scene) => {
            assert!(scene.height <= d.max_dimension);
            read_png(&scene.to_png(0.25, &d).unwrap());
        }
        Err(Error::Limit(_) | Error::Input(_)) => {}
        Err(e) => panic!("{e}"),
    }
    assert!(started.elapsed() < d.max_time);
    // Many tasks that each wait for many others.
    let mut src = String::from("gantt\n a0 : a0, 2024-01-01, 1d\n");
    for i in 1..2000 {
        let after: Vec<String> = (1..=32).map(|k| format!("a{}", (i * k * 7) % i)).collect();
        src.push_str(&format!(" a{i} : a{i}, after {}, 1d\n", after.join(" ")));
    }
    let started = std::time::Instant::now();
    match draw(&src, &d) {
        Ok(scene) => assert!(scene.height <= d.max_dimension),
        Err(Error::Limit(_) | Error::Input(_)) => {}
        Err(e) => panic!("{e}"),
    }
    assert!(started.elapsed() < d.max_time);
}

#[test]
fn xy_charts_are_checked_and_bounded() {
    let few = Limits {
        max_nodes: 2,
        max_layout_points: 5,
        max_label_chars: 30,
        ..Limits::default()
    };
    let read = |src: &str| iteru::read(src, &few).map(|_| ());
    is_limit_of(read("xychart\n bar [1]\n bar [1]\n line [1]"), "series");
    is_limit_of(read("xychart\n bar [1,2,3]\n line [1,2,3]"), "values");
    is_limit_of(read("xychart\n x-axis [a,b,c,d,e,f]"), "names");
    let long = "x".repeat(31);
    is_limit_of(read(&format!("xychart\n x-axis [{long}]")), "length of");
    is_limit_of(read(&format!("xychart\n y-axis \"{long}\"")), "length of");
    is_limit_of(read(&format!("xychart\n bar \"{long}\" [1]")), "length of");
    let json = |body: &str| {
        iteru::read(&format!(r#"{{"iteru":1,"kind":"xychart",{body}}}"#), &few).map(|_| ())
    };
    let one = r#"{"type":"bar","values":[1]}"#;
    is_limit_of(json(&format!(r#""series":[{one},{one},{one}]"#)), "series");
    is_limit_of(
        json(r#""series":[{"type":"bar","values":[1,2,3,4,5,6]}]"#),
        "values",
    );
    is_limit_of(
        json(r#""x_axis":{"categories":["a","b","c","d","e","f"]},"series":[]"#),
        "names",
    );

    let d = Limits::default();
    let problem = |body: &str| {
        let src = format!(r#"{{"iteru":1,"kind":"xychart",{body}}}"#);
        match iteru::read(&src, &d) {
            Err(Error::Input(p)) => p[0].clone(),
            Err(e) => panic!("{e}"),
            Ok(_) => panic!("read: {src}"),
        }
    };
    for (body, path) in [
        (
            r#""series":[{"type":"bar","values":[1,1e16]}]"#,
            "/series/0/values/1",
        ),
        (r#""y_axis":{"min":5,"max":5},"series":[]"#, "/y_axis"),
        (r#""y_axis":{"min":5,"max":1},"series":[]"#, "/y_axis"),
        (r#""y_axis":{"max":-1e16},"series":[]"#, "/y_axis/max"),
        (
            r#""y_axis":{"categories":["a"]},"series":[]"#,
            "/y_axis/categories",
        ),
        (
            r#""x_axis":{"categories":["a"],"min":1,"max":2},"series":[]"#,
            "/x_axis",
        ),
        (
            r#""x_axis":{"categories":["a"]},"series":[{"type":"line","values":[1]},{"type":"line","values":[1,2]}]"#,
            "/series/1/values",
        ),
        (
            r#""series":[{"type":"area","values":[1]}]"#,
            "/series/0/type",
        ),
        (r#""series":[{"values":[1]}]"#, "/series/0"),
        (
            r#""series":[{"type":"bar","values":["1"]}]"#,
            "/series/0/values/0",
        ),
        (
            r#""series":[{"type":"bar","values":[null]}]"#,
            "/series/0/values/0",
        ),
    ] {
        let p = problem(body);
        assert_eq!(p.path, path, "{}: {body}", p.message);
    }
    let p = problem(r#""xAxis":{},"series":[]"#);
    assert_eq!(p.hint.as_deref(), Some("did you mean \"x_axis\"?"));
    let p = problem(r#""series":[{"type":"bar","label":"a","values":[1]}]"#);
    assert!(p.message.contains("unknown field"), "{}", p.message);

    // From text the problem is shown where it was written.
    let at = |src: &str| match iteru::read(src, &d) {
        Err(Error::Input(p)) => (p[0].line, p[0].column),
        other => panic!("{other:?}"),
    };
    assert_eq!(at("xychart\n x-axis [a]\n\n  bar [1, 2]"), (4, 3));
    assert_eq!(at("xychart\n y-axis 5 --> 1\n bar [1]"), (2, 2));
    assert_eq!(at("xychart\n bar [1, 1e300]"), (2, 2));

    // As many values as are allowed are drawn in time, or refused for a
    // limit, and never anything else.
    for kind in ["bar", "line"] {
        let values: Vec<String> = (0..50_000)
            .map(|i| ((i * 7919) % 1000).to_string())
            .collect();
        let names: Vec<String> = (0..50_000).map(|i| format!("n{i}")).collect();
        let src = format!(
            "xychart\n x-axis [{}]\n {kind} [{}]\n {kind} [{}]\n",
            names.join(","),
            values.join(","),
            values.join(",")
        );
        let started = std::time::Instant::now();
        match draw(&src, &d) {
            Ok(scene) => {
                assert!(scene.width <= d.max_dimension);
                read_png(&scene.to_png(1.0, &d).unwrap());
            }
            Err(Error::Limit(_)) => {}
            Err(e) => panic!("{e}"),
        }
        assert!(started.elapsed() < d.max_time, "{kind}");
    }
    let mut src = String::from("xychart\n");
    for i in 0..2000 {
        src.push_str(&format!(" bar \"series {i}\" [{}, {}]\n", i % 9, i % 5));
    }
    let started = std::time::Instant::now();
    match draw(&src, &d) {
        Ok(scene) => assert!(scene.height <= d.max_dimension),
        Err(Error::Limit(_)) => {}
        Err(e) => panic!("{e}"),
    }
    assert!(started.elapsed() < d.max_time);
}

#[test]
fn a_very_long_line_is_painted_in_time_and_once() {
    use iteru::geom::{Color, Point};
    use iteru::scene::{Geom, Item, Scene, Shape, Stroke};
    let zigzag = |n: usize, w: f64, h: f64| -> Vec<Point> {
        (0..n)
            .map(|i| Point::new(i as f64 * w / n as f64, if i % 2 == 0 { 0.0 } else { h }))
            .collect()
    };
    let scene = |points: Vec<Point>, paint: &str, w: f64, h: f64| Scene {
        width: w,
        height: h,
        background: Color::parse("#ffffff"),
        kind: String::new(),
        title: None,
        description: None,
        items: vec![Item::Shape(Shape::new(
            Geom::Polyline { points },
            None,
            Some(Stroke::new(Color::parse(paint).unwrap(), 2.0)),
        ))],
    };
    // A colour one can see through is painted once everywhere, also where
    // the parts the line is drawn in overlap: half red over white never
    // gets darker than half.
    let limits = Limits::default();
    let s = scene(zigzag(6000, 300.0, 40.0), "#ff000080", 300.0, 40.0);
    let png = read_png(&s.to_png(1.0, &limits).unwrap());
    let mut painted = 0;
    for px in png.data.chunks(4) {
        assert!(px[1] >= 126, "painted twice: {px:?}");
        if px[1] < 250 {
            painted += 1;
        }
    }
    assert!(painted > 300 * 40 / 2, "{painted}");
    // The same picture as when the line is short enough to be drawn at once.
    let short = scene(zigzag(1500, 300.0, 40.0), "#000000", 300.0, 40.0);
    let png = read_png(&short.to_png(1.0, &limits).unwrap());
    assert!(png.data.chunks(4).filter(|px| px[0] < 128).count() > 1000);

    // Far more ink than there is time for: the clock is asked while the
    // line is drawn.
    let quick = Limits {
        max_time: Duration::from_millis(300),
        ..Limits::default()
    };
    let s = scene(zigzag(150_000, 2000.0, 2000.0), "#000000", 2000.0, 2000.0);
    let started = Instant::now();
    match s.to_png(1.0, &quick) {
        Ok(bytes) => {
            read_png(&bytes);
        }
        Err(Error::Limit(m)) => assert!(m.contains("time"), "{m}"),
        Err(e) => panic!("{e}"),
    }
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn quadrant_and_radar_charts_keep_to_the_limits() {
    let few = Limits {
        max_nodes: 2,
        max_label_chars: 10,
        max_layout_points: 4,
        ..Limits::default()
    };
    let read = |src: &str| draw(src, &few);
    is_limit(
        read("quadrantChart\n a: [0,0]\n b: [1,1]\n c: [0.5,0.5]"),
        "points",
    );
    is_limit(
        read("quadrantChart\n classDef a color:red\n classDef b color:red\n classDef c color:red"),
        "classes",
    );
    let long = "x".repeat(11);
    is_limit(read(&format!("quadrantChart\n {long}: [0,0]")), "length of");
    is_limit(
        read(&format!("quadrantChart\n quadrant-3 {long}")),
        "length of",
    );
    is_limit(
        read(&format!("quadrantChart\n x-axis a --> {long}")),
        "length of",
    );
    is_limit(read("radar-beta\n axis a, b, c"), "axes");
    is_limit(
        read("radar-beta\n axis a\n curve x{1}\n curve y{1}\n curve z{1}"),
        "curves",
    );
    is_limit(
        read("radar-beta\n axis a, b\n curve x{1,2}\n curve y{1,2,3}"),
        "values",
    );
    is_limit(
        read(&format!("radar-beta\n axis a[\"{long}\"]")),
        "length of",
    );
    is_limit(
        read(&format!("radar-beta\n axis a\n curve c[\"{long}\"]{{1}}")),
        "length of",
    );

    // What is wrong is refused with its place, never drawn and never a crash.
    let limits = Limits::default();
    let refused = |body: &str, place: &str| {
        let e = iteru::read(&format!(r#"{{"iteru":1,{body}}}"#), &limits)
            .map(|_| ())
            .expect_err(body);
        assert!(e.to_string().contains(place), "{body}: {e}");
    };
    refused(
        r#""kind":"quadrant","points":[{"label":"a","x":1.5,"y":0}]"#,
        "/points/0/x",
    );
    refused(
        r#""kind":"quadrant","points":[{"label":"a","x":0,"y":-0.1}]"#,
        "/points/0/y",
    );
    refused(
        r#""kind":"quadrant","points":[{"label":"a","x":0,"y":0,"radius":1e9}]"#,
        "/points/0/radius",
    );
    refused(
        r#""kind":"quadrant","classes":{"c":{"radius":-1}}"#,
        "/classes/c/radius",
    );
    refused(r#""kind":"radar","axes":[]"#, "/axes");
    refused(
        r#""kind":"radar","axes":["a","b"],"series":[{"name":"s","values":[1]}]"#,
        "/series/0/values",
    );
    refused(
        r#""kind":"radar","axes":["a"],"series":[{"name":"s","values":[1e300]}]"#,
        "/series/0/values/0",
    );
    refused(r#""kind":"radar","axes":["a"],"min":5,"max":5"#, "/max");
    refused(r#""kind":"radar","axes":["a"],"max":-1"#, "/max");
    refused(r#""kind":"radar","axes":["a"],"ticks":0"#, "/ticks");
    refused(r#""kind":"radar","axes":["a"],"ticks":2.5"#, "/ticks");
    refused(r#""kind":"radar","axes":["a"],"ticks":1e9"#, "/ticks");

    // Many points and many axes are drawn in time.
    let mut src = String::from("quadrantChart\n");
    for i in 0..2000 {
        src.push_str(&format!(
            " p{i}: [{}, {}] radius: 200\n",
            (i % 37) as f64 / 36.0,
            (i % 91) as f64 / 90.0
        ));
    }
    survive(&src, &limits).expect("2000 points are a picture");
    let names: Vec<String> = (0..2000).map(|i| format!("a{i}")).collect();
    let values: Vec<String> = (0..2000).map(|i| (i % 7).to_string()).collect();
    let src = format!(
        "radar-beta\n axis {}\n curve c{{{}}}\n curve d{{{}}}\n ticks 100\n",
        names.join(", "),
        values.join(", "),
        values.join(", ")
    );
    survive(&src, &limits).expect("2000 axes are a picture");
}

#[test]
fn timelines_and_journeys_keep_to_the_limits() {
    let few = Limits {
        max_nodes: 3,
        max_label_chars: 10,
        ..Limits::default()
    };
    let read = |src: &str| draw(src, &few);
    is_limit(read("timeline\n a : b : c : d"), "times and events");
    is_limit(read("timeline\n a\n b\n : c\n : d"), "times and events");
    is_limit(
        read("timeline\n section a\n section b\n section c\n section d"),
        "sections",
    );
    let long = "x".repeat(11);
    is_limit(read(&format!("timeline\n {long}")), "length of");
    is_limit(read(&format!("timeline\n a : {long}")), "length of");
    is_limit(read(&format!("timeline\n section {long}")), "length of");
    is_limit(read("journey\n a: 1\n b: 1\n c: 1\n d: 1"), "steps");
    is_limit(
        read("journey\n section a\n section b\n section c\n section d"),
        "sections",
    );
    is_limit(read(&format!("journey\n {long}: 1")), "length of");
    is_limit(read(&format!("journey\n a: 1: {long}")), "length of");
    is_limit(read("journey\n a: 1: b,c,d,e\n b: 2: f"), "people");
    let crowd: Vec<String> = (0..40).map(|i| format!("p{i}")).collect();
    is_limit(
        draw(
            &format!("journey\n a: 1: {}", crowd.join(",")),
            &Limits::default(),
        ),
        "people of a step",
    );

    // What is wrong is refused with its place.
    let limits = Limits::default();
    let refused = |body: &str, place: &str| {
        let e = iteru::read(&format!(r#"{{"iteru":1,{body}}}"#), &limits)
            .map(|_| ())
            .expect_err(body);
        assert!(e.to_string().contains(place), "{body}: {e}");
    };
    refused(r#""kind":"timeline","direction":"BT""#, "/direction");
    refused(r#""kind":"timeline","direction":"RL""#, "/direction");
    refused(
        r#""kind":"timeline","sections":[{"periods":[{"events":[]}]}]"#,
        "label",
    );
    refused(
        r#""kind":"journey","sections":[{"tasks":[{"label":"a","score":6}]}]"#,
        "/sections/0/tasks/0/score",
    );
    refused(
        r#""kind":"journey","sections":[{"tasks":[{"label":"a","score":-1}]}]"#,
        "/sections/0/tasks/0/score",
    );
    refused(
        r#""kind":"journey","sections":[{"tasks":[{"label":"a","score":1,"actors":[" "]}]}]"#,
        "/sections/0/tasks/0/actors/0",
    );
    refused(
        r#""kind":"journey","sections":[{"tasks":[{"label":"a"}]}]"#,
        "score",
    );

    // A long timeline is drawn in time, in both directions; one that would
    // be wider than a picture may be is refused.
    for head in ["timeline", "timeline TD"] {
        let mut src = format!("{head}\n");
        for i in 0..150 {
            if i % 50 == 0 {
                src.push_str(&format!(" section Part {i}\n"));
            }
            src.push_str(&format!(" {i} : one : two : three : four\n"));
        }
        survive(&src, &limits).expect("150 times are a picture");
    }
    let wide: String = (0..400).map(|i| format!(" {i} : event\n")).collect();
    is_limit(draw(&format!("timeline\n{wide}"), &limits), "width");
    let mut src = String::from("journey\n");
    for i in 0..150 {
        if i % 100 == 0 {
            src.push_str(&format!(" section Part {i}\n"));
        }
        src.push_str(&format!(" Step {i}: {}: A{}, B{}\n", i % 6, i % 300, i % 7));
    }
    survive(&src, &limits).expect("150 steps are a picture");
}

#[test]
fn packets_and_kanban_boards_keep_to_the_limits() {
    let few = Limits {
        max_nodes: 2,
        max_label_chars: 10,
        ..Limits::default()
    };
    let read = |src: &str| draw(src, &few);
    is_limit(read("packet\n+1: \"a\"\n+1: \"b\"\n+1: \"c\""), "fields");
    let long = "x".repeat(11);
    is_limit(read(&format!("packet\n+1: \"{long}\"")), "length of");
    is_limit(read("kanban\n a\n b\n c"), "columns");
    is_limit(read("kanban\n a\n  b\n  c\n  d"), "tasks");
    is_limit(read(&format!("kanban\n {long}")), "length of");
    is_limit(read(&format!("kanban\n a\n  [{long}]")), "length of");
    is_limit(
        read(&format!("kanban\n a\n  [b]@{{ ticket: {long} }}")),
        "length of",
    );
    is_limit(
        read(&format!("kanban\n a\n  [b]@{{ assigned: {long} }}")),
        "length of",
    );

    let limits = Limits::default();
    let refused = |src: &str, word: &str| {
        let e = iteru::read(src, &limits).map(|_| ()).expect_err(src);
        assert!(e.to_string().contains(word), "{src}: {e}");
    };
    refused(
        r#"{"iteru":1,"kind":"packet","fields":[{"label":"a","bits":0}]}"#,
        "/fields/0/bits",
    );
    refused(
        r#"{"iteru":1,"kind":"packet","fields":[{"label":"a","bits":-1}]}"#,
        "/fields/0/bits",
    );
    refused(
        r#"{"iteru":1,"kind":"packet","fields":[{"label":"a","bits":1.5}]}"#,
        "/fields/0/bits",
    );
    refused(
        r#"{"iteru":1,"kind":"packet","fields":[{"label":"a","bits":4294967295},{"label":"b","bits":4294967295}]}"#,
        "at most 65536",
    );
    refused("packet\n+65537: \"a\"", "at most 65536");
    refused("packet\n0-70000: \"a\"", "line 2");
    refused(
        r#"{"iteru":1,"kind":"kanban","columns":[{"label":"a","tasks":[{"label":"b","priority":"urgent"}]}]}"#,
        "/columns/0/tasks/0/priority",
    );
    refused(
        r#"{"iteru":1,"kind":"kanban","columns":[{"tasks":[]}]}"#,
        "label",
    );

    // The largest packet, bit by bit, and settings at their ends.
    let bits: String = (0..2000).map(|i| format!("+1: \"b{i}\"\n")).collect();
    survive(&format!("packet\n{bits}"), &limits).expect("2000 single bits are a picture");
    for (per_row, bit_w) in [(1, 4), (256, 400), (-5, -5), (7, 13)] {
        let src = format!(
            "---\nconfig:\n  packet:\n    bitsPerRow: {per_row}\n    bitWidth: {bit_w}\n    rowHeight: 1\n    paddingX: 1000\n---\npacket\n+3: \"a\"\n+70: \"a far longer name than fits\"\n"
        );
        // A picture, or the limit on its size; never a crash.
        let _ = survive(&src, &limits);
    }
    is_limit(
        draw(
            "---\nconfig:\n  packet:\n    bitsPerRow: 1\n---\npacket\n+65536: \"a\"\n",
            &limits,
        ),
        "height",
    );

    // A board as large as the limits allow.
    let mut src = String::from("kanban\n");
    for i in 0..100 {
        src.push_str(&format!(" c{i}[Column {i}]\n"));
        for j in 0..19 {
            src.push_str(&format!(
                "  t{i}x{j}[Task {j}]@{{ ticket: T-{j}, assigned: 'someone', priority: 'Low' }}\n"
            ));
        }
    }
    survive(&src, &limits).expect("a large board is a picture");
    // A link is kept only if it is harmless.
    for (base, kept) in [
        ("https://example.org/#TICKET#", true),
        ("javascript:alert(#TICKET#)", false),
        ("https://example.org/\\\"onload=x #TICKET#", false),
    ] {
        let src = format!(
            r#"{{"iteru":1,"kind":"kanban","config":{{"kanban":{{"ticketBaseUrl":"{base}"}}}},"columns":[{{"label":"a","tasks":[{{"label":"b","ticket":"T-1"}}]}}]}}"#
        );
        let scene = draw(&src, &limits).unwrap();
        assert_eq!(scene.to_json().contains("\"link\""), kept, "{base}");
        let svg = scene.to_svg();
        check_svg_is_harmless(&read_xml(&svg).unwrap()).unwrap();
    }
    let src = r#"{"iteru":1,"kind":"kanban","config":{"kanban":{"ticketBaseUrl":"https://example.org/#TICKET#"}},"columns":[{"label":"a","tasks":[{"label":"b","ticket":"T 1\" onload=\"x"}]}]}"#;
    // The ticket is written so that it stays a part of the address.
    let json = draw(src, &limits).unwrap().to_json();
    assert!(
        json.contains("\"link\":\"https://example.org/T%201%22%20onload%3D%22x\""),
        "{json}"
    );
}

#[test]
fn treemaps_and_sankey_diagrams_keep_to_the_limits() {
    let few = Limits {
        max_nodes: 3,
        max_edges: 2,
        max_depth: 2,
        max_label_chars: 10,
        ..Limits::default()
    };
    let read = |src: &str| draw(src, &few);
    is_limit(read("treemap\na: 1\nb: 1\nc: 1\nd: 1"), "parts");
    is_limit(read("treemap\na\n b\n  c: 1"), "nesting");
    let long = "x".repeat(11);
    is_limit(read(&format!("treemap\n\"{long}\": 1")), "length of");
    is_limit(read("sankey\na,b,1\na,b,1\na,b,1"), "flows");
    is_limit(read("sankey\na,b,1\nc,d,1"), "things");
    is_limit(read(&format!("sankey\n{long},b,1")), "length of");
    is_limit(
        read(
            r#"{"iteru":1,"kind":"treemap","nodes":[{"label":"a","children":[{"label":"b","children":[{"label":"c","value":1}]}]}]}"#,
        ),
        "nesting",
    );

    let limits = Limits::default();
    let refused = |src: &str, word: &str| {
        let e = iteru::read(src, &limits).map(|_| ()).expect_err(src);
        assert!(e.to_string().contains(word), "{src}: {e}");
    };
    refused("sankey\na,b,1\nb,c,1\nc,a,1", "in a circle");
    refused("sankey\na,b,1\nb,b,1", "line 3");
    refused("sankey\na,b,1\nb,b,1", "to itself");
    refused("sankey\na,b,-1", "from 0 to 1e15");
    refused("sankey\na,b,1e16", "from 0 to 1e15");
    refused("sankey\na,b,NaN", "not a number");
    refused("sankey\na,b,inf", "not a number");
    refused("sankey\na,b", "three parts");
    refused("sankey\na,b,1,2", "three parts");
    refused("sankey\n,b,1", "must not be empty");
    refused("sankey\n\"a,b,1", "line 2");
    refused(
        r#"{"iteru":1,"kind":"sankey","links":[{"source":"a","target":"b"}]}"#,
        "value",
    );
    refused(
        r#"{"iteru":1,"kind":"sankey","links":[{"source":"a","target":"b","value":"1"}]}"#,
        "/links/0/value",
    );
    refused("treemap\n\"a\": 1\n  \"b\": 2", "has no parts of its own");
    refused("treemap\n\"a\": 1\n  \"b\": 2", "line 3");
    refused("treemap\n\"a\": -1", "from 0 to 1e15");
    refused("treemap\n\"a\": 1e16", "from 0 to 1e15");
    refused("treemap\n\"a\": x", "not a number");
    refused("treemap\n\"a", "line 2");
    refused("treemap\n\"a\":::b: 1", "class comes last");
    refused(
        r#"{"iteru":1,"kind":"treemap","nodes":[{"label":"a","value":"1"}]}"#,
        "/nodes/0/value",
    );
    refused(
        r#"{"iteru":1,"kind":"treemap","nodes":[{"label":"a","child":[]}]}"#,
        "children",
    );

    // As large as the limits allow: many tiles in one group, tiles nested as
    // deep as may be, a long chain of flows, many flows side by side, and
    // every thing joined with many others.
    let mut src = String::from("treemap\n");
    for i in 0..1990 {
        src.push_str(&format!("\"t{i}\": {}\n", (i * 7919) % 1000));
    }
    survive(&src, &limits).expect("many tiles are a picture");
    let mut src = String::from("treemap\n");
    for i in 0..31 {
        src.push_str(&format!("{}\"g{i}\"\n", " ".repeat(i)));
    }
    src.push_str(&format!("{}\"leaf\": 1\n", " ".repeat(31)));
    survive(&src, &limits).expect("deep nesting is a picture");
    let mut src = String::from("sankey\n");
    for i in 0..1999 {
        src.push_str(&format!("n{i},n{},{}\n", i + 1, 1 + i % 5));
    }
    survive(&src, &limits).expect("a long chain is a picture or an honest error");
    let mut src = String::from("sankey\n");
    for i in 0..1000 {
        src.push_str(&format!("a{i},b{i},{}\n", 1 + i % 9));
    }
    survive(&src, &limits).expect("many flows side by side are a picture");
    let mut src = String::from("sankey\n");
    for i in 0..60 {
        for j in 0..60 {
            src.push_str(&format!("a{i},b{j},{}\n", 1 + (i * j) % 13));
        }
    }
    survive(&src, &limits).expect("a dense picture is a picture");
}

#[test]
fn mind_maps_keep_to_the_limits() {
    let few = Limits {
        max_nodes: 3,
        max_depth: 2,
        max_label_chars: 10,
        ..Limits::default()
    };
    let read = |src: &str| draw(src, &few);
    is_limit(read("mindmap\nr\n a\n b\n c"), "nodes");
    is_limit(read("mindmap\nr\n a\n  b"), "nesting");
    let long = "x".repeat(11);
    is_limit(read(&format!("mindmap\n{long}")), "length of");
    is_limit(read(&format!("mindmap\nr\n a[\"{long}\"]")), "length of");
    is_limit(
        read(
            r#"{"iteru":1,"kind":"mindmap","root":{"label":"a","children":[{"label":"b","children":[{"label":"c"}]}]}}"#,
        ),
        "nesting",
    );

    let limits = Limits::default();
    let refused = |src: &str, word: &str| {
        let e = iteru::read(src, &limits).map(|_| ()).expect_err(src);
        assert!(e.to_string().contains(word), "{src}: {e}");
    };
    refused("mindmap\nroot\nsecond", "one root");
    refused("mindmap\nroot\n a((b", "line 3");
    refused("mindmap\nroot\n a[\"b", "not closed");
    refused(
        &format!("mindmap\nroot\n :::{}", "c ".repeat(33)),
        "classes of a node",
    );
    refused(
        r#"{"iteru":1,"kind":"mindmap","root":{"label":"a","shape":"star"}}"#,
        "/root/shape",
    );
    refused(
        r#"{"iteru":1,"kind":"mindmap","root":{"children":[]}}"#,
        "label",
    );
    refused(
        r#"{"iteru":1,"kind":"mindmap","root":[{"label":"a"}]}"#,
        "/root",
    );
    // JSON nested deeper than any reader follows is an error, not a crash.
    let deep = format!(
        r#"{{"iteru":1,"kind":"mindmap","root":{}{{"label":"x"}}{}}}"#,
        r#"{"label":"a","children":["#.repeat(5000),
        "]}".repeat(5000)
    );
    assert!(iteru::read(&deep, &limits).is_err());

    // As large as the limits allow: many branches at the root, a chain as
    // deep as may be, and a full tree. A picture or an honest limit.
    let mut src = String::from("mindmap\nroot\n");
    for i in 0..1999 {
        src.push_str(&format!(" b{i}[Branch {i}]\n"));
    }
    let _ = survive(&src, &limits);
    let mut src = String::from("mindmap\n");
    for i in 0..32 {
        src.push_str(&format!("{}n{i}))deep((\n", " ".repeat(i)));
    }
    survive(&src, &limits).expect("a deep chain is a picture");
    let mut src = String::from("mindmap\nroot\n");
    for i in 0..6 {
        src.push_str(&format!(" a{i}\n"));
        for j in 0..6 {
            src.push_str(&format!("  b{i}x{j})cloud(\n"));
            for k in 0..6 {
                src.push_str(&format!("   c{i}x{j}x{k}{{{{six}}}}\n"));
            }
        }
    }
    survive(&src, &limits).expect("a full tree is a picture");
}

#[test]
fn git_graphs_keep_to_the_limits() {
    let few = Limits {
        max_nodes: 2,
        max_label_chars: 10,
        ..Limits::default()
    };
    let read = |src: &str| draw(src, &few);
    is_limit(read("gitGraph\ncommit\ncommit\ncommit"), "steps");
    let long = "x".repeat(11);
    for part in ["id", "msg", "tag"] {
        is_limit(
            read(&format!("gitGraph\ncommit {part}: \"{long}\"")),
            "length of",
        );
    }

    let limits = Limits::default();
    let refused = |src: &str, word: &str| {
        let e = iteru::read(src, &limits).map(|_| ()).expect_err(src);
        assert!(e.to_string().contains(word), "{src}: {e}");
    };
    refused("gitGraph\ncommit\nbranch main", "line 3");
    refused("gitGraph\ncommit\nmerge main", "into itself");
    refused(
        "gitGraph\ncommit\nbranch b\ncheckout main\nmerge b",
        "nothing new",
    );
    refused("gitGraph\ncommit\nbranch b order: -1", "an order is");
    refused(
        &format!("gitGraph\ncommit\nbranch {}", "b".repeat(5000)),
        "characters",
    );
    refused(
        r#"{"iteru":1,"kind":"gitgraph","actions":[{"action":"push"}]}"#,
        "/actions/0",
    );
    refused(
        r#"{"iteru":1,"kind":"gitgraph","direction":"RL"}"#,
        "LR, TB or BT",
    );
    refused(
        r#"{"iteru":1,"kind":"gitgraph","actions":[{"action":"commit","id":""}]}"#,
        "/actions/0/id",
    );
    // A commit may carry the name that would be made up for another one.
    let doc = iteru::read("gitGraph\ncommit\n", &limits).unwrap();
    let name = iteru::render(&doc, &limits).unwrap().to_json();
    let name = name
        .split("\"id\":\"")
        .nth(2)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    survive(
        &format!("gitGraph\ncommit id: \"{name}\"\ncommit\ncommit\n"),
        &limits,
    )
    .expect("made-up names give way");

    // As large as the limits allow: one long line, and many branches.
    let mut src = String::from("gitGraph\n");
    for _ in 0..600 {
        src.push_str("commit\n");
    }
    survive(&src, &limits).expect("a long history is a picture");
    let mut src = String::from("gitGraph\ncommit\n");
    for i in 0..150 {
        src.push_str(&format!(
            "branch b{i}\ncommit\ncheckout main\nmerge b{i} tag: \"v{i}\"\n"
        ));
    }
    survive(&src, &limits).expect("many branches are a picture");
    let mut src = String::from("gitGraph\n");
    for i in 0..1990 {
        src.push_str(&format!("branch b{i}\n"));
    }
    // Wider than a picture may be: a limit, not a crash.
    let _ = survive(&src, &limits);
}

#[test]
fn requirement_diagrams_keep_to_the_limits() {
    let few = Limits {
        max_nodes: 2,
        max_edges: 1,
        max_label_chars: 10,
        ..Limits::default()
    };
    let read = |body: &str| draw(&format!("requirementDiagram\n{body}"), &few);
    is_limit(
        read("element a {\n}\nelement b {\n}\nelement c {\n}"),
        "requirements and elements",
    );
    is_limit(
        read("element a {\n}\na - copies -> a\na - copies -> a"),
        "relations",
    );
    let long = "x".repeat(11);
    is_limit(
        read(&format!("requirement a {{\ntext: {long}\n}}")),
        "length of",
    );
    is_limit(
        read(&format!("element a {{\ntype: {long}\n}}")),
        "length of",
    );
    is_limit(read("class a b\nclass a b\nclass a b"), "styles");

    let limits = Limits::default();
    let refused = |src: &str, word: &str| {
        let e = iteru::read(src, &limits).map(|_| ()).expect_err(src);
        assert!(e.to_string().contains(word), "{src}: {e}");
    };
    for (body, word) in [
        (
            r#""requirements":[{"id":"a","risk":"big"}]"#,
            "/requirements/0/risk",
        ),
        (
            r#""requirements":[{"id":"a"}],"elements":[{"id":"a"}]"#,
            "used twice",
        ),
        (
            r#""elements":[{"id":"a"}],"relations":[{"from":"a","to":"b","type":"traces"}]"#,
            "/relations/0/to",
        ),
        (r#""elements":[{"id":""}]"#, "/elements/0/id"),
    ] {
        refused(
            &format!(r#"{{"iteru":1,"kind":"requirement",{body}}}"#),
            word,
        );
    }

    let mut src = String::from("requirementDiagram\n");
    for i in 0..300 {
        src.push_str(&format!(
            "requirement r{i} {{\n id: {i}\n text: What is wanted\n risk: low\n}}\n"
        ));
        if i > 0 {
            src.push_str(&format!("r{} - contains -> r{i}\n", i / 4));
        }
    }
    // A picture, or an honest limit on its width.
    let _ = survive(&src, &limits);
}

#[test]
fn c4_diagrams_keep_to_the_limits() {
    let few = Limits {
        max_nodes: 2,
        max_edges: 1,
        max_label_chars: 10,
        max_depth: 2,
        ..Limits::default()
    };
    let read = |body: &str| draw(&format!("C4Context\n{body}"), &few);
    is_limit(
        read("System(a)\nBoundary(b) {\n}\nSystem(c)"),
        "elements and boundaries",
    );
    is_limit(read("System(a)\nRel(a, a)\nRel(a, a)"), "relations");
    let long = "x".repeat(11);
    for place in ["", "\"a\", "] {
        is_limit(read(&format!("System(a, {place}\"{long}\")")), "length of");
    }
    let deep = Limits {
        max_depth: 2,
        ..Limits::default()
    };
    is_limit(
        draw(
            "C4Context\nBoundary(a) {\nBoundary(b) {\nBoundary(c) {\n}\n}\n}",
            &deep,
        ),
        "nesting",
    );

    let limits = Limits::default();
    let refused = |src: &str, word: &str| {
        let e = iteru::read(src, &limits).map(|_| ()).expect_err(src);
        assert!(e.to_string().contains(word), "{src}: {e}");
    };
    for (body, word) in [
        (r#""elements":[{"id":"a"}]"#, "type"),
        (
            r#""elements":[{"id":"a","type":"cat"}]"#,
            "/elements/0/type",
        ),
        (
            r#""elements":[{"id":"a","type":"system"}],"boundaries":[{"id":"a"}]"#,
            "used twice",
        ),
        (
            r#""boundaries":[{"id":"a","members":["x"]}]"#,
            "/boundaries/0/members/0",
        ),
        (
            r#""boundaries":[{"id":"a","members":["b"]},{"id":"b","members":["a"]}]"#,
            "/boundaries/",
        ),
        (
            r#""elements":[{"id":"a","type":"system"}],"boundaries":[{"id":"b","members":["a"]}],"relations":[{"from":"a","to":"b"}]"#,
            "/relations/0",
        ),
        (r#""columns":0"#, "/columns"),
        (
            r#""boundaries":[{"id":"a","shape":"queue"}]"#,
            "/boundaries/0/shape",
        ),
        (r#""classes":{"a":{"shape":"star"}}"#, "/classes/a/shape"),
        (r#""classes":{"a":{"size":1e300}}"#, "/classes/a"),
        (r#""boundary_columns":4000000000"#, "/boundary_columns"),
        (r#""classes":{"":{}}"#, "must not be empty"),
        (
            r#""elements":[{"id":"a","type":"system"}],"relations":[{"from":"a","to":"a","offset":[0,1e300]}]"#,
            "/relations/0/offset",
        ),
    ] {
        refused(&format!(r#"{{"iteru":1,"kind":"c4",{body}}}"#), word);
    }

    for (line, word) in [
        ("UpdateLayoutConfig($c4ShapeInRow=\"0\")", "1 to 1000"),
        ("UpdateLayoutConfig($c4BoundaryInRow=\"x\")", "1 to 1000"),
        ("UpdateRelStyle(a, a, $offsetX=\"NaN\")", "not a number"),
        ("UpdateRelStyle(a, a, $offsetY=\"9999\")", "offset"),
        ("UpdateRelStyle(a, a, $lineStyle=Wavy())", "kind of line"),
        ("AddRelTag(\"t\", $lineThickness=\"-1\")", "thickness"),
        ("AddElementTag(\"t\", $bgColor=\"nocolor\")", "not a colour"),
        ("AddElementTag()", "needs a name"),
        ("AddElementTag(\"t\", $shadowing=\"x\")", "true or false"),
        ("AddElementTag(\"t\", $shape=Star())", "not an outline"),
        ("System(b, \"B\", $sprite=x(y)", "not closed"),
    ] {
        refused(&format!("C4Context\nSystem(a)\nRel(a, a)\n{line}"), word);
    }

    // A legend as long as it can get, with shadows, also on tiny things.
    let mut src = String::from("C4Container\nSHOW_LEGEND()\n");
    for i in 0..900 {
        let look = "$shadowing=\"true\", $shape=EightSidedShape(), $borderThickness=\"100\"";
        src.push_str(&format!("AddElementTag(\"t{i}\", {look})\n"));
        src.push_str(&format!("Container(c{i}, \"\", $tags=\"t{i}\")\n"));
    }
    let _ = survive(&src, &limits);

    // Long rows, and many of them.
    for end in ["", "UpdateLayoutConfig($c4ShapeInRow=\"1000\")"] {
        let mut src = String::from("C4Container\n");
        for i in 0..400 {
            src.push_str(&format!("System(c{i})\n"));
            if i > 0 {
                src.push_str(&format!("Rel_R(c{}, c{i}, \"x\")\n", i / 2));
            }
        }
        let _ = survive(&(src + end), &limits);
    }

    let mut src = String::from("C4Container\n");
    for i in 0..300 {
        src.push_str(&format!(
            "Container(c{i}, \"C\", \"t\", \"What it does\")\n"
        ));
        if i > 0 {
            src.push_str(&format!("Rel(c{}, c{i}, \"uses\")\n", i / 4));
        }
    }
    // A picture, or an honest limit on its width.
    let _ = survive(&src, &limits);
}

/// Every input is refused with a message that holds the word.
fn all_refused(kind: &str, cases: &[(&str, &str)]) {
    for (body, word) in cases {
        let src = format!(r#"{{"iteru":1,"kind":"{kind}",{body}}}"#);
        let e = iteru::read(&src, &Limits::default())
            .map(|_| ())
            .expect_err(&src);
        assert!(e.to_string().contains(word), "{src}: {e}");
    }
}

#[test]
fn block_diagrams_keep_to_the_limits() {
    let few = Limits {
        max_nodes: 3,
        max_edges: 1,
        max_label_chars: 10,
        max_depth: 2,
        ..Limits::default()
    };
    let read = |body: &str| draw(&format!("block\n{body}"), &few);
    is_limit(read("a b c d"), "number of");
    is_limit(read("space space space space"), "blocks");
    is_limit(read("a --> b --> a"), "edges");
    is_limit(read("a[\"12345678901\"]"), "length of");
    is_limit(read("a<[\"12345678901\"]>(up)"), "length of");
    is_limit(read("block\nblock\nblock\nend\nend\nend"), "nesting");
    all_refused(
        "block",
        &[
            (r#""columns":0"#, "/columns"),
            (r#""columns":5000"#, "/columns"),
            (r#""blocks":[{"id":"a","span":0}]"#, "/blocks/0/span"),
            (r#""blocks":[{"label":"x"}]"#, "needs a name"),
            (r#""blocks":[{"id":"a"},{"id":"a"}]"#, "used twice"),
            (
                r#""blocks":[{"id":"a","type":"arrow"}]"#,
                "at least one side",
            ),
            (
                r#""blocks":[{"id":"a","arrows":["up"]}]"#,
                "/blocks/0/arrows",
            ),
            (
                r#""blocks":[{"id":"a","blocks":[{"id":"b"}]}]"#,
                "only a group",
            ),
            (
                r#""blocks":[{"id":"a"}],"edges":[{"from":"a","to":"x"}]"#,
                "/edges/0/to",
            ),
            (
                r#""blocks":[{"type":"group","id":"g","blocks":[{"id":"a"}]}],"edges":[{"from":"a","to":"g"}]"#,
                "inside the other",
            ),
        ],
    );
    // Wide grids and deep nesting end in a picture or a limit.
    let limits = Limits::default();
    let mut src = String::from("block\n");
    src.push_str(&"block\n".repeat(32));
    src.push_str("a\n");
    src.push_str(&"end\n".repeat(32));
    assert!(survive(&src, &limits).is_some());
    let _ = survive(
        &format!("block\ncolumns 1000\n{}", "space:1000 ".repeat(1999)),
        &limits,
    );
}

#[test]
fn architecture_diagrams_keep_to_the_limits() {
    let few = Limits {
        max_nodes: 2,
        max_edges: 1,
        max_label_chars: 10,
        max_depth: 2,
        ..Limits::default()
    };
    let read = |body: &str| draw(&format!("architecture-beta\n{body}"), &few);
    is_limit(
        read("service a\njunction b\ngroup c"),
        "services, junctions",
    );
    is_limit(
        read("service a\nservice b\na:R -- L:b\na:L -- R:b"),
        "edges",
    );
    is_limit(read("service a[12345678901]"), "length of");
    is_limit(read("group a(12345678901)"), "length of");
    let deep = Limits {
        max_depth: 2,
        ..Limits::default()
    };
    is_limit(
        draw(
            "architecture-beta\ngroup a\ngroup b in a\ngroup c in b",
            &deep,
        ),
        "nesting",
    );
    all_refused(
        "architecture",
        &[
            (r#""services":[{"id":"a"},{"id":"a"}]"#, "used twice"),
            (
                r#""groups":[{"id":"a","members":["b"]},{"id":"b","members":["a"]}]"#,
                "/groups/",
            ),
            (
                r#""services":[{"id":"a"}],"edges":[{"from":"a","to":"x"}]"#,
                "/edges/0/to",
            ),
            (
                r#""services":[{"id":"a"},{"id":"b"}],"edges":[{"from":"a","to":"b","to_group":true}]"#,
                "/edges/0/to_group",
            ),
            (
                r#""services":[{"id":"a"},{"id":"b"}],"align":[{"axis":"row","members":["a","a"]}]"#,
                "/align/0/members/1",
            ),
        ],
    );
    // Many things that all want the same place, and a long way around.
    let limits = Limits::default();
    let mut src = String::from("architecture-beta\nservice a\n");
    for i in 0..150 {
        src.push_str(&format!("service s{i}(disk)[S]\na:R --> L:s{i}\n"));
    }
    for i in 0..149 {
        src.push_str(&format!("s{i}:L --> R:s{}\n", (i * 7 + 3) % 150));
    }
    let _ = survive(&src.replace("s3:L --> R:s24\n", ""), &limits);
}

#[test]
fn tree_views_keep_to_the_limits() {
    let few = Limits {
        max_nodes: 3,
        max_depth: 2,
        max_label_chars: 10,
        ..Limits::default()
    };
    let read = |body: &str| draw(&format!("treeView\n{body}"), &few);
    is_limit(read("a\nb\nc\nd"), "number of lines");
    is_limit(read("a\n b\n  c"), "nesting");
    is_limit(read("a ## 12345678901"), "length of");
    is_limit(
        draw(
            r#"{"iteru":1,"kind":"treeview","nodes":[{"label":"a","children":[{"label":"b","children":[{"label":"c"}]}]}]}"#,
            &few,
        ),
        "nesting",
    );
    all_refused(
        "treeview",
        &[
            (r#""nodes":[{"label":1}]"#, "/nodes/0/label"),
            (r#""nodes":[{"text":"a"}]"#, "/nodes/0"),
        ],
    );
    let wide: String = (0..900).map(|i| format!("  n{i}\n")).collect();
    assert!(survive(&format!("treeView\n{wide}"), &Limits::default()).is_some());
}

#[test]
fn ishikawa_diagrams_keep_to_the_limits() {
    let few = Limits {
        max_nodes: 2,
        max_depth: 2,
        max_label_chars: 10,
        ..Limits::default()
    };
    let read = |body: &str| draw(&format!("ishikawa\n{body}"), &few);
    is_limit(read("p\na\nb\nc"), "number of causes");
    is_limit(read("12345678901"), "length of");
    let deep = Limits {
        max_depth: 2,
        ..Limits::default()
    };
    is_limit(draw("ishikawa\np\n a\n  b\n   c", &deep), "nesting");
    is_limit(
        draw(
            r#"{"iteru":1,"kind":"ishikawa","problem":"p","causes":[{"label":"a","causes":[{"label":"b","causes":[{"label":"c"}]}]}]}"#,
            &deep,
        ),
        "nesting",
    );
    all_refused(
        "ishikawa",
        &[(r#""causes":[{"label":1}]"#, "/causes/0/label")],
    );
    let wide: String = (0..1500).map(|i| format!(" n{i}\n")).collect();
    let _ = survive(&format!("ishikawa\np\n{wide}"), &Limits::default());
}

#[test]
fn venn_diagrams_keep_to_the_limits() {
    let few = Limits {
        max_nodes: 2,
        max_label_chars: 10,
        ..Limits::default()
    };
    let read = |body: &str| draw(&format!("venn\n{body}"), &few);
    is_limit(read("set a\nset b\nset c"), "number of sets");
    is_limit(
        read("set a\nset b\nunion a,b\nunion a,b\nunion a,b"),
        "number of unions",
    );
    is_limit(read("set a\n text x\n text y\n text z"), "number of texts");
    is_limit(read("set a[12345678901]"), "length of");
    all_refused(
        "venn",
        &[
            (r#""sets":[{"id":"a"},{"id":"a"}]"#, "used twice"),
            (r#""sets":[{"id":"a","size":0}]"#, "/sets/0/size"),
            (r#""sets":[{"id":"a","size":-1}]"#, "/sets/0/size"),
            (
                r#""sets":[{"id":"a"}],"unions":[{"sets":["a"]}]"#,
                "/unions/0/sets",
            ),
            (
                r#""sets":[{"id":"a"}],"unions":[{"sets":["a","a"]}]"#,
                "there twice",
            ),
            (
                r#""sets":[{"id":"a"}],"unions":[{"sets":["a","x"]}]"#,
                "/unions/0/sets/1",
            ),
        ],
    );
    // As many circles and overlaps as there may be.
    let sets: Vec<String> = (0..24).map(|i| format!("s{i}")).collect();
    let mut src = String::from("venn\n");
    for s in &sets {
        src.push_str(&format!("set {s}\n"));
    }
    for i in 0..900 {
        src.push_str(&format!(
            "union {},{},{}[u{i}]\n",
            sets[i % 24],
            sets[(i + 1 + i / 24 % 11) % 24],
            sets[(i + 12 + i / 24 % 11) % 24]
        ));
    }
    let _ = survive(&src, &Limits::default());
}

#[test]
fn cynefin_diagrams_keep_to_the_limits() {
    let few = Limits {
        max_nodes: 2,
        max_edges: 1,
        max_label_chars: 10,
        ..Limits::default()
    };
    let read = |body: &str| draw(&format!("cynefin\n{body}"), &few);
    is_limit(read("clear\n\"a\"\n\"b\"\n\"c\""), "number of entries");
    is_limit(
        read("clear --> chaotic\nchaotic --> clear"),
        "number of transitions",
    );
    is_limit(read("clear\n\"12345678901\""), "length of");
    all_refused(
        "cynefin",
        &[
            (
                r#""transitions":[{"from":"clear","to":"clear"}]"#,
                "/transitions/0",
            ),
            (
                r#""transitions":[{"from":"clear","to":"x"}]"#,
                "/transitions/0/to",
            ),
        ],
    );
    let many: String = (0..1900).map(|i| format!("\"e{i}\"\n")).collect();
    let _ = survive(&format!("cynefin\nclear\n{many}"), &Limits::default());
    let moves = "complex --> clear : \"a longer text on it\"\n".repeat(100);
    let _ = survive(&format!("cynefin\n{moves}"), &Limits::default());
}

#[test]
fn event_models_keep_to_the_limits() {
    let few = Limits {
        max_nodes: 2,
        max_edges: 1,
        max_label_chars: 10,
        ..Limits::default()
    };
    let read = |body: &str| draw(&format!("eventmodeling\n{body}"), &few);
    is_limit(read("tf 1 ui a\ntf 2 ui b\ntf 3 ui c"), "number of frames");
    is_limit(
        read("tf 1 ui a\ntf 2 ui b ->> 1 ->> 1"),
        "number of relations",
    );
    is_limit(read("tf 1 ui a { 12345678901 }"), "length of");
    // One block of data in many frames is many texts.
    let mut src = format!("eventmodeling\ndata D {{ {} }}\n", "x".repeat(3000));
    for i in 0..1000 {
        src.push_str(&format!("tf {i} ui a [[D]]\n"));
    }
    is_limit(draw(&src, &Limits::default()), "length of all data");
    all_refused(
        "eventmodeling",
        &[
            (
                r#""frames":[{"id":"1","type":"ui","name":"a"},{"id":"1","type":"ui","name":"b"}]"#,
                "used twice",
            ),
            (
                r#""frames":[{"id":"1","type":"ui","name":"a","from":["2"]}]"#,
                "/frames/0/from/0",
            ),
            (
                r#""frames":[{"id":"1","type":"ui","name":"a","from":["1"]}]"#,
                "follow from itself",
            ),
            (
                r#""frames":[{"id":"1","type":"x","name":"a"}]"#,
                "/frames/0/type",
            ),
        ],
    );
    let mut src = String::from("eventmodeling\n");
    for i in 0..300 {
        let kind = ["ui", "cmd", "evt", "rmo"][i % 4];
        src.push_str(&format!(
            "tf {i} {kind} N{}.a ->> {}\n",
            i % 7,
            (i * 31 + 1) % 300
        ));
    }
    let _ = survive(&src, &Limits::default());
}

#[test]
fn wardley_maps_keep_to_the_limits() {
    let few = Limits {
        max_nodes: 2,
        max_edges: 1,
        max_label_chars: 10,
        ..Limits::default()
    };
    let read = |body: &str| draw(&format!("wardley\n{body}"), &few);
    let two = "component a [0, 0]\ncomponent b [1, 1]\n";
    is_limit(read(&format!("{two}component c [1, 1]")), "components");
    is_limit(
        read(&format!("{two}pipeline a {{\n component c [1]\n}}")),
        "components",
    );
    is_limit(read(&format!("{two}a -> b\nb -> a")), "number of links");
    is_limit(read("note \"12345678901\" [0, 0]"), "length of");
    is_limit(
        read(&format!("evolution {}a", "a -> ".repeat(30))),
        "stages",
    );
    all_refused(
        "wardley",
        &[
            (
                r#""components":[{"name":"a","visibility":2,"evolution":0}]"#,
                "/components/0/visibility",
            ),
            (
                r#""components":[{"name":"a","visibility":0,"evolution":0},{"name":"a","visibility":0,"evolution":0}]"#,
                "used twice",
            ),
            (r#""links":[{"from":"a","to":"b"}]"#, "/links/0/from"),
            (r#""width":1e9"#, "/width"),
            (
                r#""stages":[{"name":"a","until":0.5},{"name":"b","until":0.4}]"#,
                "/stages/1/until",
            ),
            (
                r#""components":[{"name":"a","visibility":0,"evolution":0,"label_offset":[1e9,0]}]"#,
                "label_offset",
            ),
        ],
    );
    // Many names that want the same place.
    let mut src = String::from("wardley\n");
    for i in 0..600 {
        src.push_str(&format!("component c{i} [0.5, 0.5]\n"));
    }
    for i in 0..1500 {
        src.push_str(&format!("c{} +'x'> c{}\n", i % 600, (i * 7 + 1) % 600));
    }
    let _ = survive(&src.replace("c99 +'x'> c94\n", ""), &Limits::default());
}

#[test]
fn railroad_diagrams_keep_to_the_limits() {
    let few = Limits {
        max_nodes: 6,
        max_depth: 4,
        max_label_chars: 10,
        ..Limits::default()
    };
    let read = |body: &str| draw(&format!("railroad-ebnf\n{body}"), &few);
    is_limit(read("a = b c d e f g h ;"), "number of parts");
    is_limit(read("a = \"12345678901\" ;"), "length of");
    let limits = Limits::default();
    for (head, open, close) in [
        ("railroad-ebnf\na = ", "(", ")"),
        ("railroad-ebnf\na = ", "[", "]"),
        ("railroad-ebnf\na = ", "{", "}"),
        ("railroad-peg\na <- ", "!", ""),
        ("railroad\na = ", "optional(", ")"),
    ] {
        let many = format!("{head}{}b{}", open.repeat(900), close.repeat(900));
        is_limit(draw(&many, &limits), "nesting");
    }
    is_limit(
        draw(
            &format!("railroad-ebnf\na = b{} ;", "?".repeat(900)),
            &limits,
        ),
        "nesting",
    );
    all_refused(
        "railroad",
        &[
            (
                r#""rules":[{"name":"a","items":[{"type":"terminal"}]}]"#,
                "/rules/0/items/0/text",
            ),
            (
                r#""rules":[{"name":"a","items":[{"type":"choice"}]}]"#,
                "/rules/0/items/0/items",
            ),
            (
                r#""rules":[{"name":"a","items":[{"type":"repeat","min":3,"max":2,"items":[{"type":"terminal","text":"x"}]}]}]"#,
                "/rules/0/items/0/max",
            ),
            (
                r#""rules":[{"name":"a","items":[{"type":"terminal","text":"x","min":2}]}]"#,
                "only a repeat",
            ),
        ],
    );
    let many: String = (0..900).map(|i| format!("w{i} | ")).collect();
    let _ = survive(&format!("railroad-ebnf\na = {many} z ;"), &limits);
    let many: String = (0..900).map(|i| format!("w{i}? ")).collect();
    let _ = survive(&format!("railroad-ebnf\na = {many} ;"), &limits);
}

#[test]
fn swimlanes_keep_to_the_limits() {
    let few = Limits {
        max_nodes: 3,
        max_depth: 1,
        ..Limits::default()
    };
    let read = |body: &str| draw(&format!("swimlane\n{body}"), &few);
    is_limit(read("a --> b\nc --> d"), "nodes and subgraphs");
    is_limit(read("subgraph a\nsubgraph b\nend\nend"), "nesting");
    // Many long lanes: each has a place on every rank.
    let mut src = String::from("swimlane\n");
    for i in 0..400 {
        src.push_str(&format!("subgraph l{i}\n n{i}\nend\n"));
    }
    for i in 0..399 {
        src.push_str(&format!("n{i} --> n{}\n", i + 1));
    }
    let _ = survive(&src, &Limits::default());
}

#[test]
fn agent_flows_keep_to_the_limits() {
    let few = Limits {
        max_nodes: 2,
        max_edges: 1,
        max_depth: 1,
        ..Limits::default()
    };
    let read = |body: &str| draw(&format!("agentflow\n{body}"), &few);
    is_limit(read("a --> b --> c"), "nodes");
    is_limit(read("a --> b\nb --> a"), "edges");
    is_limit(read("flow a\nflow b\nend\nend"), "nesting");
    is_limit(read("global\nglobal\nend\nend"), "nesting");
    all_refused(
        "agentflow",
        &[
            (
                r#""nodes":[{"id":"a"}],"edges":[{"from":"a","to":"b"}]"#,
                "/edges/0/to",
            ),
            (
                r#""nodes":[{"id":"a"}],"flows":[{"id":"a"}]"#,
                "/flows/0/id",
            ),
            (
                r#""flows":[{"id":"a","members":["b"]},{"id":"b","members":["a"]}]"#,
                "/flows/",
            ),
            (r#""nodes":[{"id":"a","type":"tsk"}]"#, "/nodes/0/type"),
        ],
    );
    // Many folded parts, one in another.
    let mut src = String::from("agentflow\n");
    for i in 0..30 {
        src.push_str(&format!("flow f{i}\nn{i}\n"));
    }
    src.push_str(&"end\n".repeat(30));
    for i in 0..30 {
        src.push_str(&format!("f{i}@{{ view: collapsed }}\nn{i} --> m{i}\n"));
    }
    assert!(survive(&src, &Limits::default()).is_some());
}

#[test]
fn zenuml_keeps_to_the_limits() {
    let few = Limits {
        max_nodes: 2,
        max_edges: 3,
        ..Limits::default()
    };
    let read = |body: &str| draw(&format!("zenuml\n{body}"), &few);
    is_limit(read("A B C"), "participants");
    is_limit(read("A.b\nA.c"), "messages");
    let deep = Limits {
        max_depth: 3,
        ..Limits::default()
    };
    for body in [
        "A.b { c { d { e { f } } } }",
        "opt { opt { opt { opt { A.b } } } }",
    ] {
        is_limit(draw(&format!("zenuml\n{body}"), &deep), "nesting");
    }
    // Deep nesting and long runs of one sign end in an answer.
    for piece in [
        "A.b {", "if(x) {", "try {", "(", "A.", "@", "==\n", "x = ", "new ", "// a\n", "else if",
    ] {
        let _ = survive(
            &format!("zenuml\n{}", piece.repeat(20_000)),
            &Limits::default(),
        );
        let _ = survive(
            &format!("zenuml\nA.b{}", piece.repeat(20_000)),
            &Limits::default(),
        );
    }
}

#[test]
fn data_keeps_to_the_limits() {
    let few = Limits {
        max_nodes: 3,
        max_depth: 3,
        ..Limits::default()
    };
    is_limit(draw("json\n[[1],[1],[1]]", &few), "lists and objects");
    is_limit(
        draw(&format!("json\n[{}1]", "1,".repeat(40)), &few),
        "values",
    );
    is_limit(
        draw(&format!("yaml\n[{}1]", "1,".repeat(40)), &few),
        "values",
    );
    for kind in ["json", "yaml"] {
        is_limit(draw(&format!("{kind}\n[[[[1]]]]"), &few), "nesting");
        is_limit(
            draw(
                &format!("{kind}\n{}", "[".repeat(100_000)),
                &Limits::default(),
            ),
            "nesting",
        );
    }
    is_limit(draw("yaml\n- - - - 1", &few), "nesting");
    all_refused(
        "data",
        &[
            (
                r#""data":{"a":1},"entries":[{"path":"b"}]"#,
                "/entries/0/path",
            ),
            (
                r#""data":{"a":1},"entries":[{"path":"a..b"}]"#,
                "/entries/0/path",
            ),
            (
                r#""data":{"a":1},"entries":[{"path":"a","view":"x"}]"#,
                "/entries/0/view",
            ),
            (r#""direction":"LR""#, "data"),
        ],
    );
    // Mistakes are placed where they were written.
    for (src, line, column) in [
        ("json\n{\n \"a\": }", 3, 7),
        ("json\n{\"a\":1,\n\"a\":2}", 3, 3),
        ("json\nstyle b fill:red\n{\"a\":1}", 2, 1),
        ("json\na@{ view: x }\n{\"a\":1}", 2, 1),
        ("json\n", 2, 1),
        ("yaml\na: 1\n b: 2", 3, 2),
    ] {
        let e = iteru::from_mermaid(src, &Limits::default()).unwrap_err();
        let p = &e.problems()[0];
        assert_eq!((p.line, p.column), (line, column), "{src}: {e}");
    }
    // Long runs of one sign end in an answer, and soon.
    for piece in [
        "- ", "a: ", "{", "\"", "a:\n", "? ", "&a ", "*a ", "|", "|\n", "- |\n", "#", "[a, ", "a,",
        "'", "\\", " ", "- a\n", "a\n", "\n ",
    ] {
        for head in ["yaml\n", "yaml\na: ", "yaml\n[", "yaml\n\"", "json\n"] {
            let _ = survive(
                &format!("{head}{}", piece.repeat(30_000)),
                &Limits::default(),
            );
        }
    }
}

#[test]
fn use_cases_keep_to_the_limits() {
    let few = Limits {
        max_nodes: 2,
        max_edges: 1,
        max_depth: 3,
        ..Limits::default()
    };
    let read = |body: &str| draw(&format!("usecase\n{body}"), &few);
    is_limit(read("A\nB\nC"), "actors");
    is_limit(read("A --> B\nB --> A"), "relations");
    is_limit(read("json A@{\"a\":[[[1]]]}"), "nesting");
    is_limit(
        read(&format!("json A@{{\"a\":[{}1]}}", "1,".repeat(40))),
        "values",
    );
    all_refused(
        "usecase",
        &[
            (
                r#""actors":[{"id":"a"}],"usecases":[{"id":"a"}]"#,
                "/usecases/0/id",
            ),
            (
                r#""actors":[{"id":"a","icon":"x","business":true}]"#,
                "/actors/0/icon",
            ),
            (
                r#""actors":[{"id":"a","type":"awesome","business":true}]"#,
                "/actors/0/business",
            ),
            (
                r#""usecases":[{"id":"a","shape":"rect","business":true}]"#,
                "/usecases/0/business",
            ),
            (
                r#""boundaries":[{"id":"a","members":["b"]}]"#,
                "/boundaries/0/members/0",
            ),
            (
                r#""boundaries":[{"id":"a","members":["a"]}]"#,
                "/boundaries/0/members/0",
            ),
            (
                r#""usecases":[{"id":"u"}],"boundaries":[{"id":"a","members":["u"]},{"id":"b","members":["u"]}]"#,
                "/boundaries/1/members/0",
            ),
            (r#""tables":[{"id":"t","data":[1]}]"#, "/tables/0/data"),
            (r#""notes":[{"for":"x","text":"y"}]"#, "/notes/0/for"),
            (
                r#""actors":[{"id":"a"}],"usecases":[{"id":"u"}],"relations":[{"from":"a","to":"u","type":"include"}]"#,
                "/relations/0",
            ),
            (
                r#""actors":[{"id":"a"}],"usecases":[{"id":"u"}],"relations":[{"from":"a","to":"u","type":"generalization"}]"#,
                "/relations/0",
            ),
            (
                r#""usecases":[{"id":"u"}],"relations":[{"from":"u","to":"u","type":"extend","label":"x"}]"#,
                "/relations/0",
            ),
            (
                r#""usecases":[{"id":"u"}],"relations":[{"from":"u","to":"u","length":99}]"#,
                "/relations/0/length",
            ),
        ],
    );
    for piece in [
        "A --> ",
        "--",
        "actor ",
        "A@{",
        "(\"",
        "<<",
        ":::",
        "\"`",
        "json P@{",
        "systemBoundary b\n",
        "end\n",
        "A -- ",
        "x--",
        "[",
        "note for ",
    ] {
        for head in ["usecase\n", "usecase\nA", "usecase\nA -- "] {
            let _ = survive(
                &format!("{head}{}", piece.repeat(20_000)),
                &Limits::default(),
            );
        }
    }
}

#[test]
fn the_largest_flowcharts_are_laid_out_in_time() {
    // As many nodes and edges as the limits allow, from one half to the other
    // and all over.
    let limits = Limits {
        max_dimension: 1e6,
        ..Limits::default()
    };
    for two_halves in [true, false] {
        let mut state = 0x2545_f491_4f6c_dd1du64;
        let mut below = |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % n
        };
        let mut src = String::from("flowchart TB\n");
        for _ in 0..limits.max_edges {
            let (a, b) = if two_halves {
                (below(1000), 1000 + below(1000))
            } else {
                (below(2000), below(2000))
            };
            src += &format!(" n{} --> n{}\n", a.min(b), a.max(b));
        }
        let doc = iteru::from_mermaid(&src, &limits).unwrap();
        let started = Instant::now();
        iteru::render(&doc, &limits).unwrap();
        assert!(started.elapsed() < limits.max_time);
    }
}
