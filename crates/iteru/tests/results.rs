//! Tests that look at the finished files: the SVG is read back as XML, the
//! PNG is decoded, the scene and the diagram are read back from their JSON.

mod common;

use common::{check_svg_is_harmless, read_png, read_xml};
use iteru::geom::Rect;
use iteru::scene::{Item, Role, Scene};
use iteru::{Diagram, Limits};

const FLOWCHART: &str = include_str!("fixtures/flowchart.mmd");
const SHAPES: &str = include_str!("fixtures/flowchart_shapes.mmd");
const SEQUENCE: &str = include_str!("fixtures/sequence.mmd");
const ER: &str = include_str!("fixtures/er.mmd");
const CLASS: &str = include_str!("fixtures/class.mmd");
const STATE: &str = include_str!("fixtures/state.mmd");
const PIE: &str = include_str!("fixtures/pie.mmd");
const GANTT: &str = include_str!("fixtures/gantt.mmd");
const XYCHART: &str = include_str!("fixtures/xychart.mmd");
const QUADRANT: &str = include_str!("fixtures/quadrant.mmd");
const RADAR: &str = include_str!("fixtures/radar.mmd");
const TIMELINE: &str = include_str!("fixtures/timeline.mmd");
const JOURNEY: &str = include_str!("fixtures/journey.mmd");
const PACKET: &str = include_str!("fixtures/packet.mmd");
const KANBAN: &str = include_str!("fixtures/kanban.mmd");
const TREEMAP: &str = include_str!("fixtures/treemap.mmd");
const SANKEY: &str = include_str!("fixtures/sankey.mmd");
const MINDMAP: &str = include_str!("fixtures/mindmap.mmd");
const REQUIREMENT: &str = include_str!("fixtures/requirement.mmd");
const BLOCK: &str = include_str!("fixtures/block.mmd");
const ARCHITECTURE: &str = include_str!("fixtures/architecture.mmd");
const TREEVIEW: &str = include_str!("fixtures/treeview.mmd");
const ISHIKAWA: &str = include_str!("fixtures/ishikawa.mmd");
const VENN: &str = include_str!("fixtures/venn.mmd");
const CYNEFIN: &str = include_str!("fixtures/cynefin.mmd");
const EVENTMODELING: &str = include_str!("fixtures/eventmodeling.mmd");
const WARDLEY: &str = include_str!("fixtures/wardley.mmd");
const RAILROAD: &str = include_str!("fixtures/railroad.mmd");
const SWIMLANE: &str = include_str!("fixtures/swimlane.mmd");
const AGENTFLOW: &str = include_str!("fixtures/agentflow.mmd");
const ZENUML: &str = include_str!("fixtures/zenuml.mmd");
const DATA: &str = include_str!("fixtures/data.mmd");
const USECASE: &str = include_str!("fixtures/usecase.mmd");
const C4: &str = include_str!("fixtures/c4.mmd");
const C4_PLACES: &str = include_str!("fixtures/c4_places.mmd");
const C4_TAGS: &str = include_str!("fixtures/c4_tags.mmd");
const FLOWCHART_MOTION: &str = include_str!("fixtures/flowchart_motion.mmd");
const ZENUML_LOOKS: &str = include_str!("fixtures/zenuml_looks.mmd");
const TREEVIEW_CLASSES: &str = include_str!("fixtures/treeview_classes.mmd");
const GITGRAPH: &str = include_str!("fixtures/gitgraph.mmd");

const ALL: &[(&str, &str)] = &[
    ("flowchart", FLOWCHART),
    ("flowchart_shapes", SHAPES),
    ("sequence", SEQUENCE),
    ("er", ER),
    ("class", CLASS),
    ("state", STATE),
    ("pie", PIE),
    ("gantt", GANTT),
    ("xychart", XYCHART),
    ("quadrant", QUADRANT),
    ("radar", RADAR),
    ("timeline", TIMELINE),
    ("journey", JOURNEY),
    ("packet", PACKET),
    ("kanban", KANBAN),
    ("treemap", TREEMAP),
    ("sankey", SANKEY),
    ("mindmap", MINDMAP),
    ("gitgraph", GITGRAPH),
    ("requirement", REQUIREMENT),
    ("c4", C4),
    ("c4_places", C4_PLACES),
    ("c4_tags", C4_TAGS),
    ("flowchart_motion", FLOWCHART_MOTION),
    ("zenuml_looks", ZENUML_LOOKS),
    ("treeview_classes", TREEVIEW_CLASSES),
    ("usecase", USECASE),
    ("data", DATA),
    ("zenuml", ZENUML),
    ("agentflow", AGENTFLOW),
    ("swimlane", SWIMLANE),
    ("railroad", RAILROAD),
    ("wardley", WARDLEY),
    ("eventmodeling", EVENTMODELING),
    ("cynefin", CYNEFIN),
    ("venn", VENN),
    ("ishikawa", ISHIKAWA),
    ("treeview", TREEVIEW),
    ("architecture", ARCHITECTURE),
    ("block", BLOCK),
];

fn scene_of(src: &str) -> Scene {
    let limits = Limits::default();
    let doc = iteru::read(src, &limits).expect("the diagram reads");
    iteru::render(&doc, &limits).expect("the diagram is drawn")
}

fn groups(items: &[Item], role: Role, out: &mut Vec<iteru::scene::Group>) {
    for item in items {
        if let Item::Group(g) = item {
            if g.role == role {
                out.push(g.clone());
            }
            groups(&g.items, role, out);
        }
    }
}

fn texts(items: &[Item], out: &mut Vec<String>) {
    for item in items {
        match item {
            Item::Group(g) => texts(&g.items, out),
            Item::Text(t) => out.push(t.runs.iter().map(|r| r.text.as_str()).collect()),
            Item::Shape(_) => {}
        }
    }
}

#[test]
fn svg_is_well_formed_and_harmless() {
    for (name, src) in ALL {
        let scene = scene_of(src);
        let svg = scene.to_svg();
        let xml = read_xml(&svg).unwrap_or_else(|e| panic!("{name}: {e}"));
        check_svg_is_harmless(&xml).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(xml.elements[0].name, "svg", "{name}");
        assert_eq!(
            xml.attribute("svg", "xmlns"),
            ["http://www.w3.org/2000/svg"],
            "{name}"
        );
        // The size in the file is the size of the scene.
        let width: f64 = xml.attribute("svg", "width")[0].parse().unwrap();
        let height: f64 = xml.attribute("svg", "height")[0].parse().unwrap();
        assert!((width - scene.width).abs() < 0.01, "{name}");
        assert!((height - scene.height).abs() < 0.01, "{name}");
        assert!(xml.count("text") > 3, "{name}");
    }
}

#[test]
fn svg_shows_every_label() {
    let xml = read_xml(&scene_of(FLOWCHART).to_svg()).unwrap();
    for label in [
        "Order handling",
        "Order arrives",
        "In stock?",
        "Purchasing department",
        "Wait for delivery",
        "Stock database",
        "Archive",
        "Yes",
        "No",
    ] {
        assert!(xml.text.contains(label), "the SVG lacks {label:?}");
    }
    let xml = read_xml(&scene_of(SEQUENCE).to_svg()).unwrap();
    for label in [
        "User",
        "Web shop",
        "Payment service",
        "Orders",
        "Place order",
        "Checks the card",
        "with the bank",
        "alt",
        "[Payment declined]",
        "loop",
        "Shipping notice",
    ] {
        assert!(xml.text.contains(label), "the SVG lacks {label:?}");
    }
    let xml = read_xml(&scene_of(ER).to_svg()).unwrap();
    for label in [
        "CUSTOMER",
        "LINE-ITEM",
        "DELIVERY-ADDRESS",
        "customer_id",
        "PK, FK",
        "must be confirmed",
        "is ordered in",
    ] {
        assert!(xml.text.contains(label), "the SVG lacks {label:?}");
    }
}

#[test]
fn class_diagram_shows_what_was_written() {
    let scene = scene_of(CLASS);
    let xml = read_xml(&scene.to_svg()).unwrap();
    for label in [
        "Animals and their keepers",
        "«abstract»",
        "«interface»",
        "Animal",
        "+String name",
        "#Date born",
        "+isMammal() : bool",
        "+mate()",
        "+count() : int",
        "Herd<T>",
        "-List<T> members",
        "+oldest() : T",
        "The keeper",
        "+bool is_wild",
        "Zoo",
        "holds",
        "looks after",
        "0..*",
        "1..*",
        "Ducks can fly,",
        "swim and walk",
        "Seen in the zoo",
        "trains",
    ] {
        assert!(xml.text.contains(label), "the SVG lacks {label:?}");
    }
    let limits = Limits::default();
    let doc = iteru::from_mermaid(CLASS, &limits).unwrap();
    let Diagram::Class(d) = &doc.diagram else {
        panic!("a class diagram")
    };
    let mut nodes = Vec::new();
    groups(&scene.items, Role::Node, &mut nodes);
    let mut ids: Vec<&str> = nodes.iter().filter_map(|g| g.id.as_deref()).collect();
    ids.sort_unstable();
    let mut want: Vec<&str> = d.classes.iter().map(|c| c.id.as_str()).collect();
    want.sort_unstable();
    assert_eq!(ids, want);
    // One line for each relation and one for the note that belongs to a class.
    let mut edges = Vec::new();
    groups(&scene.items, Role::Edge, &mut edges);
    assert_eq!(edges.len(), d.relations.len() + 1);
    let mut notes = Vec::new();
    groups(&scene.items, Role::Note, &mut notes);
    assert_eq!(notes.len(), 2);
    let mut frames = Vec::new();
    groups(&scene.items, Role::Cluster, &mut frames);
    assert_eq!(frames.len(), 1);
    // The link is data on the class and does not reach the SVG.
    let duck = nodes
        .iter()
        .find(|g| g.id.as_deref() == Some("Duck"))
        .unwrap();
    assert_eq!(duck.link.as_deref(), Some("https://example.org/duck"));
    assert!(!scene.to_svg().contains("example.org"));

    // A static member is underlined and an abstract one is set in italics.
    fn runs(items: &[Item], out: &mut Vec<iteru::scene::TextRun>) {
        for item in items {
            match item {
                Item::Group(g) => runs(&g.items, out),
                Item::Text(t) => out.extend(t.runs.iter().cloned()),
                Item::Shape(_) => {}
            }
        }
    }
    let mut all = Vec::new();
    runs(&scene.items, &mut all);
    let run = |text: &str| {
        all.iter()
            .find(|r| r.text.contains(text))
            .unwrap_or_else(|| panic!("no text {text:?}"))
    };
    assert!(run("+count()").underline);
    assert!(run("+mate()").italic);
    assert!(!run("+swim()").italic && !run("+swim()").underline);
    let name = |text: &str| all.iter().find(|r| r.text == text).unwrap();
    assert!(name("Animal").bold && name("Animal").italic);
    assert!(name("Duck").bold && !name("Duck").italic);

    // Classes do not lie on one another, and members stay inside their class.
    let boxes: Vec<_> = nodes
        .iter()
        .map(|g| iteru::scene::bounds_of(&g.items).unwrap())
        .collect();
    for (i, a) in boxes.iter().enumerate() {
        for b in &boxes[i + 1..] {
            let apart = a.x + a.w <= b.x + 0.5
                || b.x + b.w <= a.x + 0.5
                || a.y + a.h <= b.y + 0.5
                || b.y + b.h <= a.y + 0.5;
            assert!(apart, "two classes overlap: {a:?} and {b:?}");
        }
    }

    // Without members and with the setting, a class is its name alone.
    let small = scene_of("classDiagram\n  class A\n  class B { +x }");
    let hidden = scene_of(
        "%%{init: {\"class\": {\"hideEmptyMembersBox\": true}}}%%\nclassDiagram\n  class A\n  class B { +x }",
    );
    assert!(hidden.height <= small.height);
    let count = |s: &Scene| {
        let mut n = Vec::new();
        groups(&s.items, Role::Node, &mut n);
        n.iter()
            .find(|g| g.id.as_deref() == Some("A"))
            .unwrap()
            .items
            .len()
    };
    assert_eq!(count(&small), count(&hidden) + 2);
}

#[test]
fn scene_has_one_group_for_each_thing() {
    let scene = scene_of(FLOWCHART);
    let mut nodes = Vec::new();
    groups(&scene.items, Role::Node, &mut nodes);
    let mut ids: Vec<&str> = nodes.iter().filter_map(|g| g.id.as_deref()).collect();
    ids.sort_unstable();
    let limits = Limits::default();
    let doc = iteru::from_mermaid(FLOWCHART, &limits).unwrap();
    let Diagram::Flowchart(flow) = &doc.diagram else {
        panic!("a flowchart")
    };
    let mut want: Vec<&str> = flow.nodes.iter().map(|n| n.id.as_str()).collect();
    want.sort_unstable();
    assert_eq!(ids, want);
    let mut edges = Vec::new();
    groups(&scene.items, Role::Edge, &mut edges);
    assert_eq!(edges.len(), flow.edges.len());
    for e in &edges {
        assert!(e.from.is_some() && e.to.is_some());
    }
    let mut clusters = Vec::new();
    groups(&scene.items, Role::Cluster, &mut clusters);
    assert_eq!(clusters.len(), flow.subgraphs.len());

    // Everything lies inside the picture.
    fn inside(items: &[Item], w: f64, h: f64) {
        for item in items {
            match item {
                Item::Group(g) => inside(&g.items, w, h),
                Item::Text(t) => {
                    let b = t.bounds();
                    assert!(
                        b.x >= -0.5 && b.y >= -0.5 && b.x + b.w <= w + 0.5 && b.y + b.h <= h + 0.5,
                        "text {:?} is outside: {b:?} in {w} x {h}",
                        t.runs.first().map(|r| r.text.clone())
                    );
                }
                Item::Shape(_) => {}
            }
        }
    }
    for (_, src) in ALL {
        let scene = scene_of(src);
        inside(&scene.items, scene.width, scene.height);
    }
}

#[test]
fn png_decodes_and_has_ink() {
    let limits = Limits::default();
    for (name, src) in ALL {
        let scene = scene_of(src);
        let png = scene.to_png(1.0, &limits).unwrap();
        let pic = read_png(&png);
        assert_eq!(pic.width, scene.width.ceil() as u32, "{name}");
        assert_eq!(pic.height, scene.height.ceil() as u32, "{name}");
        // The corner is the white background, and a fair part is drawn on.
        assert_eq!(pic.pixel(0, 0), [255, 255, 255, 255], "{name}");
        let ink = pic.count_unlike([255, 255, 255, 255]);
        let all = (pic.width * pic.height) as usize;
        assert!(ink > all / 50, "{name}: only {ink} of {all} pixels drawn");
        assert!(ink < all * 9 / 10, "{name}: {ink} of {all} pixels drawn");
        // Twice the scale is twice the size.
        let big = read_png(&scene.to_png(2.0, &limits).unwrap());
        assert_eq!(big.width, (scene.width * 2.0).ceil() as u32, "{name}");
        assert_eq!(big.height, (scene.height * 2.0).ceil() as u32, "{name}");
    }
}

#[test]
fn png_draws_text_where_the_scene_says() {
    let limits = Limits::default();
    let doc = iteru::from_mermaid("flowchart TB\n  A[WWWWWWWW]", &limits).unwrap();
    let scene = iteru::render(&doc, &limits).unwrap();
    let pic = read_png(&scene.to_png(4.0, &limits).unwrap());
    // Find the line of text in the scene and count dark pixels in its box and
    // around it.
    fn find(items: &[Item]) -> Option<iteru::geom::Rect> {
        items.iter().find_map(|i| match i {
            Item::Group(g) => find(&g.items),
            Item::Text(t) => Some(t.bounds()),
            Item::Shape(_) => None,
        })
    }
    let b = find(&scene.items).expect("a line of text");
    let dark = |x0: f64, y0: f64, x1: f64, y1: f64| -> usize {
        let mut n = 0;
        for y in (y0 * 4.0) as u32..(y1 * 4.0) as u32 {
            for x in (x0 * 4.0) as u32..(x1 * 4.0) as u32 {
                let p = pic.pixel(x.min(pic.width - 1), y.min(pic.height - 1));
                if u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]) < 300 {
                    n += 1;
                }
            }
        }
        n
    };
    let inside = dark(b.x, b.y, b.x + b.w, b.y + b.h);
    assert!(inside > 300, "only {inside} dark pixels in the text box");
    // Nothing dark between the text and the frame of the node.
    let above = dark(b.x, b.y - 6.0, b.x + b.w, b.y);
    assert_eq!(above, 0, "dark pixels above the text");
    // The letters fill the measured width: there is ink in the first and in
    // the last tenth of the box.
    assert!(dark(b.x, b.y, b.x + b.w / 10.0, b.y + b.h) > 10);
    assert!(dark(b.x + b.w * 0.9, b.y, b.x + b.w, b.y + b.h) > 10);
}

#[test]
fn transparent_background_stays_transparent() {
    let limits = Limits::default();
    let mut scene = scene_of(ER);
    scene.background = None;
    let pic = read_png(&scene.to_png(1.0, &limits).unwrap());
    assert_eq!(pic.pixel(0, 0), [0, 0, 0, 0]);
    let xml = read_xml(&scene.to_svg()).unwrap();
    check_svg_is_harmless(&xml).unwrap();
}

#[test]
fn scene_json_reads_back_the_same() {
    for (name, src) in ALL {
        let scene = scene_of(src);
        let json = scene.to_json();
        let back: Scene = serde_json::from_str(&json).unwrap_or_else(|e| panic!("{name}: {e}"));
        // Numbers are written with three places, so compare the second trip.
        assert_eq!(back.to_json(), json, "{name}");
        assert_eq!(back.to_svg(), scene.to_svg(), "{name}");
        let mut a = Vec::new();
        let mut b = Vec::new();
        texts(&scene.items, &mut a);
        texts(&back.items, &mut b);
        assert_eq!(a, b, "{name}");
    }
}

#[test]
fn json_and_mermaid_give_the_same_picture() {
    let limits = Limits::default();
    for (name, src) in ALL {
        let doc = iteru::from_mermaid(src, &limits).unwrap();
        let json = doc.to_json();
        let again = iteru::from_json(&json, &limits).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(again, doc, "{name}");
        assert_eq!(again.to_json(), json, "{name}");
        let a = iteru::render(&doc, &limits).unwrap().to_svg();
        let b = iteru::render(&again, &limits).unwrap().to_svg();
        assert_eq!(a, b, "{name}");
        // `read` tells the two forms apart by itself.
        assert_eq!(iteru::read(&json, &limits).unwrap(), doc, "{name}");
    }
}

#[test]
fn same_input_gives_the_same_bytes() {
    let limits = Limits::default();
    for (name, src) in ALL {
        let first = scene_of(src);
        for _ in 0..3 {
            let next = scene_of(src);
            assert_eq!(next.to_svg(), first.to_svg(), "{name}");
            assert_eq!(next.to_json(), first.to_json(), "{name}");
        }
        assert_eq!(
            first.to_png(1.0, &limits).unwrap(),
            first.to_png(1.0, &limits).unwrap(),
            "{name}"
        );
    }
}

#[test]
fn schema_accepts_what_iteru_writes() {
    // The schema is JSON, names all kinds, and every key a written diagram
    // uses is a property the schema knows.
    let schema: serde_json::Value = serde_json::from_str(&iteru::schema()).unwrap();
    let text = schema.to_string();
    let limits = Limits::default();
    for (name, src) in ALL {
        let doc = iteru::from_mermaid(src, &limits).unwrap();
        let value: serde_json::Value = serde_json::from_str(&doc.to_json()).unwrap();
        fn keys(v: &serde_json::Value, out: &mut Vec<String>) {
            match v {
                serde_json::Value::Object(m) => {
                    for (k, v) in m {
                        // The keys of `config` are Mermaid's, and those of
                        // `classes` are names the diagram chose. `data` as an
                        // object holds whatever the writer put there.
                        if k == "config"
                            || (k == "data" && v.is_object())
                            || ((k == "classes" || k == "css_classes") && v.is_object())
                        {
                            out.push(k.clone());
                            continue;
                        }
                        out.push(k.clone());
                        keys(v, out);
                    }
                }
                serde_json::Value::Array(a) => a.iter().for_each(|v| keys(v, out)),
                _ => {}
            }
        }
        let mut used = Vec::new();
        keys(&value, &mut used);
        for k in used {
            assert!(
                text.contains(&format!("\"{k}\":")),
                "{name}: the schema does not know the key {k:?}"
            );
        }
    }
}

#[test]
fn title_and_description_reach_the_svg() {
    let limits = Limits::default();
    let src =
        "flowchart LR\n  accTitle: Ordering\n  accDescr: How an order <moves> & ends\n  A --> B";
    let doc = iteru::from_mermaid(src, &limits).unwrap();
    let scene = iteru::render(&doc, &limits).unwrap();
    assert_eq!(scene.title.as_deref(), Some("Ordering"));
    let xml = read_xml(&scene.to_svg()).unwrap();
    assert_eq!(xml.count("title"), 1);
    assert_eq!(xml.count("desc"), 1);
    assert!(xml.text.contains("Ordering"));
    assert!(xml.text.contains("How an order <moves> & ends"));
    assert_eq!(xml.attribute("svg", "role"), ["img"]);
}

#[test]
fn state_diagram_shows_what_was_written() {
    use iteru::model::StateKind;
    let scene = scene_of(STATE);
    let xml = read_xml(&scene.to_svg()).unwrap();
    for label in [
        "Order life cycle",
        "New",
        "Waiting for the bank",
        "submit",
        "payment ok",
        "payment failed",
        "Paid",
        "Packing",
        "hand over",
        "Tracking",
        "every evening",
        "Sent as PDF",
        "Takes up to a minute",
        "Created by",
        "the web shop",
        "Money is in",
        "rate",
    ] {
        assert!(xml.text.contains(label), "the SVG lacks {label:?}");
    }
    // Names that only stand for a state with another text are not shown.
    assert!(!xml.text.contains("Checking"));
    assert!(!xml.text.contains("[start]"));
    assert!(!xml.text.contains("from the first click"));

    let limits = Limits::default();
    let doc = iteru::from_mermaid(STATE, &limits).unwrap();
    let Diagram::State(d) = &doc.diagram else {
        panic!("a state diagram")
    };
    let frame = |s: &&iteru::model::State| !s.members.is_empty();
    let mut nodes = Vec::new();
    groups(&scene.items, Role::Node, &mut nodes);
    let mut ids: Vec<&str> = nodes.iter().filter_map(|g| g.id.as_deref()).collect();
    ids.sort_unstable();
    let mut want: Vec<&str> = d
        .states
        .iter()
        .filter(|s| !frame(s))
        .map(|s| s.id.as_str())
        .collect();
    want.sort_unstable();
    assert_eq!(ids, want);
    let mut frames = Vec::new();
    groups(&scene.items, Role::Cluster, &mut frames);
    let mut ids: Vec<&str> = frames.iter().filter_map(|g| g.id.as_deref()).collect();
    ids.sort_unstable();
    let mut want: Vec<&str> = d
        .states
        .iter()
        .filter(frame)
        .map(|s| s.id.as_str())
        .collect();
    want.sort_unstable();
    assert_eq!(ids, want);
    assert_eq!(
        d.states
            .iter()
            .filter(|s| s.kind == StateKind::Region)
            .count(),
        2
    );
    // One line for each transition; the tie of a note is a part of the note.
    let mut edges = Vec::new();
    groups(&scene.items, Role::Edge, &mut edges);
    assert_eq!(edges.len(), d.transitions.len());
    let mut notes = Vec::new();
    groups(&scene.items, Role::Note, &mut notes);
    assert_eq!(notes.len(), 3);

    // States do not lie on one another, and every state is inside the frame
    // it is a member of.
    let place = |id: &str| {
        let g = nodes
            .iter()
            .chain(frames.iter())
            .find(|g| g.id.as_deref() == Some(id))
            .unwrap_or_else(|| panic!("no group for {id:?}"));
        iteru::scene::bounds_of(&g.items).unwrap()
    };
    let boxes: Vec<_> = nodes
        .iter()
        .chain(notes.iter())
        .map(|g| iteru::scene::bounds_of(&g.items).unwrap())
        .collect();
    for (i, a) in boxes.iter().enumerate() {
        for b in &boxes[i + 1..] {
            // The dotted tie of a note ends on the border of its state, so
            // the two may share the width of a line.
            let apart = a.x + a.w <= b.x + 1.5
                || b.x + b.w <= a.x + 1.5
                || a.y + a.h <= b.y + 1.5
                || b.y + b.h <= a.y + 1.5;
            assert!(apart, "two states or notes overlap: {a:?} and {b:?}");
        }
    }
    for s in d.states.iter().filter(frame) {
        let outer = place(&s.id);
        for m in &s.members {
            let inner = place(m);
            assert!(
                inner.x >= outer.x - 0.5
                    && inner.y >= outer.y - 0.5
                    && inner.x + inner.w <= outer.x + outer.w + 0.5
                    && inner.y + inner.h <= outer.y + outer.h + 0.5,
                "{m:?} is not inside {:?}",
                s.id
            );
        }
    }
    // The class colours the state.
    let svg = scene.to_svg();
    assert!(svg.contains("#ffdddd") && svg.contains("#cc0000"));
    // The same picture comes from the JSON form.
    let again = iteru::read(&doc.to_json(), &limits).unwrap();
    assert_eq!(doc, again);
    assert_eq!(iteru::render(&again, &limits).unwrap().to_svg(), svg);
}

#[test]
fn pie_chart_shows_what_was_written() {
    let scene = scene_of(PIE);
    let svg = scene.to_svg();
    let xml = read_xml(&svg).unwrap();
    for label in [
        "Pets adopted by volunteers",
        "Dogs [386]",
        "Cats [85]",
        "Rats [15]",
        "Birds, of all",
        "sorts and sizes [42.5]",
        "Fish [2]",
        "Snails [0]",
        "73%",
        "16%",
        "3%",
        "8%",
    ] {
        assert!(xml.text.contains(label), "the SVG lacks {label:?}");
    }
    assert!(!xml.text.contains("Replaced by"));
    assert!(!xml.text.contains("counted in spring"));
    // A share of less than half a percent is drawn but not written.
    assert!(!xml.text.contains("0%"));
    assert_eq!(scene.title.as_deref(), Some("Adopted pets"));
    assert_eq!(
        scene.description.as_deref(),
        Some("Most of the adopted pets are dogs")
    );

    // One slice for each value above nothing, in the order written.
    let mut nodes = Vec::new();
    groups(&scene.items, Role::Node, &mut nodes);
    let ids: Vec<&str> = nodes.iter().filter_map(|g| g.id.as_deref()).collect();
    assert_eq!(
        ids,
        [
            "Dogs",
            "Cats",
            "Rats",
            "Birds, of all<br>sorts and sizes",
            "Fish"
        ]
    );
    // All slices together fill the circle of the pie: their boxes reach each
    // side of it. The box of a curve may be a little larger than the curve.
    let boxes: Vec<_> = nodes
        .iter()
        .map(|g| iteru::scene::bounds_of(&g.items).unwrap())
        .collect();
    let all = boxes.iter().skip(1).fold(boxes[0], |a, b| a.union(b));
    assert!(
        (370.0..390.0).contains(&all.w) && (370.0..390.0).contains(&all.h),
        "{all:?}"
    );
    // The legend stands to the right of the pie and has a row for each slice.
    let mut other = Vec::new();
    groups(&scene.items, Role::Other, &mut other);
    assert_eq!(other.len(), 6);
    for row in &other {
        let b = iteru::scene::bounds_of(&row.items).unwrap();
        assert!(b.x >= all.x + all.w, "{b:?} is not right of {all:?}");
    }

    // The same picture comes from the JSON form, and without "show_data" the
    // values stay out of the legend.
    let limits = Limits::default();
    let doc = iteru::from_mermaid(PIE, &limits).unwrap();
    let json = doc.to_json();
    let again = iteru::read(&json, &limits).unwrap();
    assert_eq!(doc, again);
    assert_eq!(iteru::render(&again, &limits).unwrap().to_svg(), svg);
    let quiet = iteru::read(&json.replace("\"show_data\": true,", ""), &limits).unwrap();
    let xml = read_xml(&iteru::render(&quiet, &limits).unwrap().to_svg()).unwrap();
    assert!(xml.text.contains("Dogs") && !xml.text.contains("[386]"));

    // The PNG shows the first slice in its colour where the slice is.
    let png = read_png(&scene.to_png(1.0, &limits).unwrap());
    assert!(png.width > 500 && png.height > 380);
}

#[test]
fn pie_charts_at_the_edges() {
    let limits = Limits::default();
    let draw = |body: &str| {
        let src = format!(r#"{{"iteru":1,"kind":"pie",{body}}}"#);
        let doc = iteru::read(&src, &limits).unwrap_or_else(|e| panic!("{e}: {src}"));
        let scene = iteru::render(&doc, &limits).unwrap();
        let svg = scene.to_svg();
        let xml = read_xml(&svg).unwrap();
        check_svg_is_harmless(&xml).unwrap();
        assert!(!svg.contains("NaN") && !svg.contains("inf"), "{svg}");
        read_png(&scene.to_png(1.0, &limits).unwrap());
        (scene, xml)
    };
    let slices = |scene: &Scene| {
        let mut nodes = Vec::new();
        groups(&scene.items, Role::Node, &mut nodes);
        nodes.len()
    };
    // Nothing at all, and nothing but nothing: the circle and the legend.
    let (scene, _) = draw(r#""slices":[]"#);
    assert_eq!(slices(&scene), 0);
    let (scene, xml) = draw(r#""slices":[{"label":"A","value":0},{"label":"B","value":0}]"#);
    assert_eq!(slices(&scene), 0);
    assert!(xml.text.contains('A') && !xml.text.contains('%'));
    // One slice is the whole pie.
    let (scene, xml) = draw(r#""slices":[{"label":"All","value":7},{"label":"None","value":0}]"#);
    assert_eq!(slices(&scene), 1);
    assert!(xml.text.contains("100%"));
    // Very large and very small values side by side.
    let (scene, xml) = draw(
        r#""show_data":true,"slices":[{"label":"Big","value":1e15},{"label":"Small","value":1e-300},{"label":"Big too","value":1e15}]"#,
    );
    assert_eq!(slices(&scene), 3);
    assert!(xml.text.contains("50%") && xml.text.contains("Big [1000000000000000]"));
    // What a label holds is text.
    let (_, xml) = draw(
        r#""title":"<b>Bold</b> title","slices":[{"label":"<script>alert(1)</script>Safe & <i>sound</i>","value":1}]"#,
    );
    assert!(xml.text.contains("Safe & ") && xml.text.contains("sound"));
    assert!(!xml.text.contains("alert"));
    // Settings and theme variables are taken and kept in bounds.
    let (scene, _) = draw(
        r##""config":{"theme":"dark","pie":{"textPosition":99},"themeVariables":{"pie1":"#ff0000","pieOpacity":"7","pieStrokeWidth":"1000px","pieOuterStrokeWidth":-4,"pieSectionTextSize":"900px","pieLegendTextSize":"1px","pieTitleTextSize":"abc","pieStrokeColor":"#00ff00","pieOuterStrokeColor":"nonsense"}},"title":"T","slices":[{"label":"A","value":1},{"label":"B","value":3}]"##,
    );
    let svg = scene.to_svg();
    assert!(svg.contains("#ff0000") && svg.contains("#00ff00"), "{svg}");
    assert!(scene.width < 700.0 && scene.height < 700.0);
}

/// The bar or diamond of each task, by the name of the task.
fn bars(scene: &Scene) -> Vec<(String, iteru::geom::Rect)> {
    let mut nodes = Vec::new();
    groups(&scene.items, Role::Node, &mut nodes);
    nodes
        .iter()
        .map(|g| {
            let Some(Item::Shape(shape)) = g.items.first() else {
                panic!("a task without a shape")
            };
            (g.id.clone().unwrap(), shape.geom.bounds().unwrap())
        })
        .collect()
}

#[test]
fn gantt_chart_shows_what_was_written() {
    let scene = scene_of(GANTT);
    let svg = scene.to_svg();
    let xml = read_xml(&svg).unwrap();
    for label in [
        "Opening the new shop",
        "Design",
        "Build",
        "Launch",
        "Research",
        "Wireframes",
        "Signed off",
        "Backend",
        "Frontend",
        "and texts",
        "Integration",
        "Testing",
        "Go live",
        "Freeze",
        // Mondays, written as the chart asks.
        "04.03.",
        "11.03.",
        "08.04.",
    ] {
        assert!(xml.text.contains(label), "the SVG lacks {label:?}");
    }
    assert!(!xml.text.contains("builders"));
    assert!(!xml.text.contains("03.03."));
    assert!(!svg.contains("alert"));
    // A link is kept in the scene, for whoever embeds the picture.
    assert!(scene.to_json().contains("https://example.com/backend"));
    assert_eq!(scene.title.as_deref(), Some("Plan for the shop"));

    let bars = bars(&scene);
    let names: Vec<&str> = bars.iter().map(|(n, _)| n.as_str()).collect();
    // Tasks in the order written; the line down the chart comes last.
    assert_eq!(
        names,
        ["des1", "des2", "m1", "b1", "b2", "b3", "t1", "live", "v1"]
    );
    let bar = |name: &str| bars.iter().find(|(n, _)| n == name).unwrap().1;
    let near = |a: f64, b: f64| (a - b).abs() < 0.01;
    // The chart runs from the 1st of March to the 10th of April, 40 days.
    let day = 860.0 / 40.0;
    let left = bar("des1").x;
    // Five working days from a Friday end a week later.
    assert!(near(bar("des1").w, 7.0 * day), "{:?}", bar("des1"));
    // Each task begins where the one it follows ends.
    assert!(near(bar("des2").x, left + 7.0 * day));
    assert!(near(bar("des2").w, 6.0 * day));
    assert!(near(bar("b1").x, bar("des2").x + bar("des2").w));
    // Ten working days, two weekends and the day the builders are away.
    assert!(near(bar("b1").w, 15.0 * day), "{:?}", bar("b1"));
    // "until" ends a task where the named one begins.
    assert!(near(bar("b2").x + bar("b2").w, bar("b3").x));
    assert!(near(bar("t1").x, bar("b3").x + bar("b3").w));
    assert!(near(bar("t1").x + bar("t1").w, left + 860.0));
    // A milestone is a diamond as high as a bar, on its moment.
    let m = bar("m1");
    assert!(near(m.w, m.h) && near(m.x + m.w / 2.0, bar("b1").x));
    // Every task has a row of its own, top to bottom.
    for pair in bars[..8].windows(2) {
        assert!(pair[1].1.y >= pair[0].1.y + pair[0].1.h, "{pair:?}");
    }
    // The line down the chart stands on its day, over all rows.
    let v = bar("v1");
    assert!(near(v.x + v.w / 2.0, left + 24.0 * day), "{v:?}");
    assert!(v.h > bar("live").y - bar("des1").y);
    // Three sections, each around its tasks.
    let mut sections = Vec::new();
    groups(&scene.items, Role::Cluster, &mut sections);
    assert_eq!(sections.len(), 3);
    let build = iteru::scene::bounds_of(&sections[1].items).unwrap();
    for name in ["b1", "b2", "b3"] {
        let b = bar(name);
        assert!(build.y <= b.y && b.y + b.h <= build.y + build.h);
    }
    assert!(bar("t1").y >= build.y + build.h);

    // The same picture comes from the JSON form, which holds plain dates.
    let limits = Limits::default();
    let doc = iteru::from_mermaid(GANTT, &limits).unwrap();
    let json = doc.to_json();
    assert!(json.contains("\"start\": \"2024-03-01\"") && json.contains("\"2024-03-20\""));
    let again = iteru::read(&json, &limits).unwrap();
    assert_eq!(doc, again);
    assert_eq!(iteru::render(&again, &limits).unwrap().to_svg(), svg);

    let png = read_png(&scene.to_png(1.0, &limits).unwrap());
    assert!(png.width > 860 && png.height > 200);
}

#[test]
fn gantt_charts_at_the_edges() {
    let limits = Limits::default();
    let draw = |body: &str| {
        let src = format!(r#"{{"iteru":1,"kind":"gantt",{body}}}"#);
        let doc = iteru::read(&src, &limits).unwrap_or_else(|e| panic!("{e}: {src}"));
        let scene = iteru::render(&doc, &limits).unwrap();
        let svg = scene.to_svg();
        let xml = read_xml(&svg).unwrap();
        check_svg_is_harmless(&xml).unwrap();
        assert!(!svg.contains("NaN") && !svg.contains("inf"), "{svg}");
        assert!(scene.width < 2000.0, "{}: {src}", scene.width);
        read_png(&scene.to_png(1.0, &limits).unwrap());
        (scene, xml)
    };
    // Nothing at all, and sections without tasks.
    draw(r#""sections":[]"#);
    draw(r#""title":"Empty","sections":[{"label":"A","tasks":[]},{"label":"B","tasks":[]}]"#);
    // One moment and nothing else.
    let (scene, xml) = draw(
        r#""sections":[{"tasks":[{"label":"Now","start":"2024-05-05T12:00","duration":"0d","milestone":true}]}]"#,
    );
    assert_eq!(bars(&scene).len(), 1);
    assert!(xml.text.contains("Now") && xml.text.contains("12:00"));
    // All of time, and a thousandth of a second.
    let (_, xml) = draw(
        r#""sections":[{"tasks":[{"label":"Ages","start":"0001-01-01","end":"9999-12-31"},{"label":"Blink","start":"5000-01-01","duration":"1ms"}]}]"#,
    );
    assert!(xml.text.contains("Ages") && xml.text.contains("5000-01-01"));
    let (_, xml) = draw(
        r#""axis_format":"%S.%L","sections":[{"tasks":[{"label":"Blink","start":"2024-01-01T00:00:00.250","duration":"500ms"}]}]"#,
    );
    assert!(xml.text.contains("00.500"), "{}", xml.text);
    // A distance between marks that would give too many is replaced by one
    // that fits.
    let (scene, _) = draw(
        r#""tick_interval":"1millisecond","sections":[{"tasks":[{"label":"Year","start":"2024-01-01","duration":"1y"}]}]"#,
    );
    assert!(scene.count() < 200, "{}", scene.count());
    // Today is marked only when the chart says when that is.
    let today = |svg: &str| svg.matches("#ff0000").count();
    let body = r#""sections":[{"tasks":[{"label":"A","start":"2024-01-01","duration":"10d"}]}]"#;
    let (plain, _) = draw(body);
    let (marked, _) = draw(&format!(r#""today":"2024-01-04",{body}"#));
    let (outside, _) = draw(&format!(r#""today":"2025-01-04",{body}"#));
    assert_eq!(today(&plain.to_svg()), 0);
    assert_eq!(today(&marked.to_svg()), 1);
    assert_eq!(today(&outside.to_svg()), 0);
    // In a compact chart tasks that do not meet share a row; a text beside
    // a bar counts as part of it.
    let body = r#""sections":[{"label":"S","tasks":[
        {"label":"One","start":"2024-01-01","duration":"10d"},
        {"label":"A text far too long for its bar","start":"2024-01-11","duration":"1d"},
        {"label":"Three","start":"2024-01-13","duration":"10d"},
        {"label":"Four","start":"2024-02-20","duration":"10d"}]}]"#;
    let (wide, _) = draw(body);
    let (compact, _) = draw(&format!(r#""compact":true,{body}"#));
    let rows = |scene: &Scene| {
        let mut ys: Vec<i64> = bars(scene).iter().map(|(_, b)| b.y as i64).collect();
        ys.dedup();
        ys
    };
    assert_eq!(rows(&wide).len(), 4);
    let ys = rows(&compact);
    assert_eq!(ys.len(), 3, "{ys:?}");
    assert_eq!(ys[0], ys[2]);
    assert!(compact.height < wide.height);
    // What a label holds is text.
    let (_, xml) = draw(
        r#""sections":[{"label":"<script>alert(1)</script>S","tasks":[{"label":"<img src=x onerror=alert(2)>Safe & <b>sound</b>","start":"2024-01-01","duration":"1d","link":"javascript:alert(3)"}]}]"#,
    );
    assert!(xml.text.contains("Safe & ") && !xml.text.contains("alert"));
    // Settings and theme variables are taken and kept in bounds.
    let (scene, _) = draw(
        r##""config":{"theme":"forest","gantt":{"barHeight":9999,"barGap":-5,"leftPadding":1e9,"fontSize":"x","topAxis":true,"axisFormat":"%A %e","tickInterval":"2day"},"themeVariables":{"taskBkgColor":"#123456","gridColor":"nonsense"}},"sections":[{"label":"S","tasks":[{"label":"A","start":"2024-01-01","duration":"10d"}]}]"##,
    );
    let svg = scene.to_svg();
    assert!(
        svg.contains("#123456") && svg.contains("Wednesday"),
        "{svg}"
    );
    assert!(scene.height < 400.0 && scene.width < 2000.0);
}

/// The boxes of the shapes of each series, by the name of the series.
fn series_of(scene: &Scene) -> Vec<(String, Vec<iteru::geom::Rect>)> {
    let mut nodes = Vec::new();
    groups(&scene.items, Role::Node, &mut nodes);
    nodes
        .iter()
        .map(|g| {
            let boxes = g
                .items
                .iter()
                .filter_map(|i| match i {
                    Item::Shape(s) => s.geom.bounds(),
                    _ => None,
                })
                .collect();
            (g.id.clone().unwrap(), boxes)
        })
        .collect()
}

#[test]
fn xy_chart_shows_what_was_written() {
    let scene = scene_of(XYCHART);
    let svg = scene.to_svg();
    let xml = read_xml(&svg).unwrap();
    for label in [
        "Visitors and sales",
        "Month",
        "Thousands",
        "Jan",
        "Apr (fair)",
        "Jun",
        "Visitors",
        "Buyers",
        "Plan",
        // The marks of the axis and the values on the bars.
        "0",
        "10",
        "80",
        "35",
        "5",
    ] {
        assert!(xml.text.contains(label), "the SVG lacks {label:?}");
    }
    assert!(!xml.text.contains("counted"));
    // The title of the axis of the values stands upright.
    assert!(svg.contains("rotate(-90"), "{svg}");

    let series = series_of(&scene);
    let names: Vec<&str> = series.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["Visitors", "Buyers", "Plan"]);
    let (visitors, buyers, plan) = (&series[0].1, &series[1].1, &series[2].1);
    assert_eq!((visitors.len(), buyers.len()), (6, 6));
    let near = |a: f64, b: f64| (a - b).abs() < 0.01;
    // All bars stand on one line, and their heights are as the values.
    let floor = visitors[0].y + visitors[0].h;
    let unit = visitors[0].h / 20.0;
    for (boxes, values) in [
        (visitors, [20.0, 35.0, 40.0, 80.0, 60.0, 30.0]),
        (buyers, [5.0, 10.0, 10.0, 40.0, 20.0, 10.0]),
    ] {
        for (b, v) in boxes.iter().zip(values) {
            assert!(near(b.y + b.h, floor), "{b:?}");
            assert!(near(b.h, v * unit), "{b:?} for {v}");
        }
    }
    // The bars of one month stand side by side, the months in a row.
    for i in 0..6 {
        assert!(near(buyers[i].x, visitors[i].x + visitors[i].w));
        assert!(near(buyers[i].w, visitors[i].w));
        if i > 0 {
            assert!(visitors[i].x > buyers[i - 1].x + buyers[i - 1].w);
        }
    }
    // The line runs over the middle of each month, at the height of its
    // values: its box reaches from the lowest to the highest.
    let line = plan[0];
    assert!(near(line.x, buyers[0].x) && near(line.x + line.w, buyers[5].x));
    assert!(near(line.h, 35.0 * unit) && near(line.y + line.h, floor - 25.0 * unit));
    // A dot for each value of the line.
    assert_eq!(plan.len(), 7);

    // The same picture comes from the JSON form.
    let limits = Limits::default();
    let doc = iteru::from_mermaid(XYCHART, &limits).unwrap();
    let json = doc.to_json();
    assert!(json.contains("\"type\": \"bar\"") && json.contains("\"categories\""));
    let again = iteru::read(&json, &limits).unwrap();
    assert_eq!(doc, again);
    assert_eq!(iteru::render(&again, &limits).unwrap().to_svg(), svg);

    // Lying down, the bars start at one line on the left and are as long as
    // the values.
    let lying = iteru::read(
        &json.replace(
            "\"kind\": \"xychart\",",
            "\"kind\": \"xychart\", \"horizontal\": true,",
        ),
        &limits,
    )
    .unwrap();
    let scene = iteru::render(&lying, &limits).unwrap();
    let series = series_of(&scene);
    let visitors = &series[0].1;
    let unit = visitors[0].w / 20.0;
    for (b, v) in visitors.iter().zip([20.0, 35.0, 40.0, 80.0, 60.0, 30.0]) {
        assert!(near(b.x, visitors[0].x) && near(b.w, v * unit), "{b:?}");
    }
    assert!(visitors[1].y > visitors[0].y);
    let png = read_png(&scene.to_png(1.0, &limits).unwrap());
    assert!(png.width > 600 && png.height > 400);
}

#[test]
fn xy_charts_at_the_edges() {
    let limits = Limits::default();
    let draw = |body: &str| {
        let src = format!(r#"{{"iteru":1,"kind":"xychart",{body}}}"#);
        let doc = iteru::read(&src, &limits).unwrap_or_else(|e| panic!("{e}: {src}"));
        let scene = iteru::render(&doc, &limits).unwrap();
        let svg = scene.to_svg();
        let xml = read_xml(&svg).unwrap();
        check_svg_is_harmless(&xml).unwrap();
        assert!(!svg.contains("NaN") && !svg.contains("inf"), "{src}: {svg}");
        assert!(scene.width < 4200.0 && scene.height < 1500.0, "{src}");
        read_png(&scene.to_png(1.0, &limits).unwrap());
        (scene, xml)
    };
    // Nothing at all, series of nothing, and one value.
    draw(r#""series":[]"#);
    draw(r#""series":[{"type":"bar","values":[]},{"type":"line","values":[]}]"#);
    let (scene, _) = draw(r#""series":[{"type":"line","values":[3]}]"#);
    assert_eq!(series_of(&scene)[0].1.len(), 1);
    assert_eq!(series_of(&scene)[0].0, "series 1");
    // Values that are all the same, all nothing, very large, very small,
    // and on both sides of nothing.
    for values in [
        "[5,5,5]",
        "[0,0]",
        "[1e15,-1e15]",
        "[1e-300,2e-300]",
        "[1e15,1e15]",
        "[-3,-2,-1]",
        "[0.1,0.2,0.30000000000000004]",
    ] {
        for kind in ["bar", "line"] {
            for extra in ["", r#""horizontal":true,"#] {
                draw(&format!(
                    r#"{extra}"series":[{{"type":"{kind}","values":{values}}}]"#
                ));
            }
        }
    }
    // A range the values do not fit into: the bars end at its edges.
    let (scene, _) =
        draw(r#""y_axis":{"min":10,"max":20},"series":[{"type":"bar","values":[0,15,40,-5]}]"#);
    let bars = &series_of(&scene)[0].1;
    assert_eq!(bars[0].h, 0.0);
    assert!(bars[2].h > bars[1].h * 1.9 && bars[2].h < bars[1].h * 2.1);
    assert!((bars[2].y + bars[2].h - (bars[1].y + bars[1].h)).abs() < 0.01);
    // Numbers along the x-axis, from the first value to the last.
    let (_, xml) = draw(
        r#""x_axis":{"title":"Height","min":150,"max":200},"series":[{"type":"line","values":[1,4,9,4,1,0]}]"#,
    );
    assert!(xml.text.contains("150") && xml.text.contains("200") && xml.text.contains("Height"));
    // More names than have room: some are left out, none overlap.
    let names: Vec<String> = (0..300).map(|i| format!("\"name {i}\"")).collect();
    let values: Vec<String> = (0..300).map(|i| (i % 17).to_string()).collect();
    let (scene, xml) = draw(&format!(
        r#""x_axis":{{"categories":[{}]}},"series":[{{"type":"bar","values":[{}]}}]"#,
        names.join(","),
        values.join(",")
    ));
    assert!(xml.text.contains("name 0") && !xml.text.contains("name 1 "));
    assert!(xml.text.matches("name ").count() < 20);
    assert_eq!(series_of(&scene)[0].1.len(), 300);
    // What a label holds is text.
    let (_, xml) = draw(
        r#""title":"<b>Bold</b>","x_axis":{"title":"<script>alert(1)</script>X","categories":["<img src=x onerror=alert(2)>A & B"]},"series":[{"type":"bar","name":"<i>N</i><script>alert(3)</script>","values":[1]}]"#,
    );
    assert!(xml.text.contains("A & B") && !xml.text.contains("alert"));
    // Settings and theme variables are taken and kept in bounds.
    let (scene, xml) = draw(
        r##""config":{"theme":"dark","xyChart":{"width":99999,"height":-1,"chartOrientation":"horizontal","showDataLabel":"true","xAxis":{"showLabel":false,"labelFontSize":900},"yAxis":{"showTick":false,"showAxisLine":false,"titleFontSize":"x"}},"themeVariables":{"xyChart":{"plotColorPalette":"#123456, nonsense ,#abcdef","yAxisLabelColor":"#00ff00"}}},"x_axis":{"categories":["Hidden"]},"series":[{"type":"bar","values":[1]},{"type":"line","values":[2]}]"##,
    );
    let svg = scene.to_svg();
    assert!(svg.contains("#123456") && svg.contains("#abcdef") && svg.contains("#00ff00"));
    assert!(!xml.text.contains("Hidden"));
    assert!(scene.width > 3000.0 && scene.width < 4200.0 && scene.height < 300.0);
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.01
}

#[test]
fn quadrant_chart_shows_what_was_written() {
    let scene = scene_of(QUADRANT);
    let svg = scene.to_svg();
    let xml = read_xml(&svg).unwrap();
    for label in [
        "Styled points",
        "Urgent",
        "Not Urgent",
        "Not Important",
        "Important",
        "Plan",
        "Do",
        "Delegate",
        "Delete",
        "Point A",
        "Point F",
    ] {
        assert!(xml.text.contains(label), "{label} is missing");
    }
    // Six points, each a circle where the numbers say: further right is a
    // larger x, further up a larger y.
    let points = series_of(&scene);
    assert_eq!(points.len(), 6);
    let centre = |name: &str| {
        let b = points.iter().find(|(n, _)| n == name).unwrap().1[0];
        (b.x + b.w / 2.0, b.y + b.h / 2.0, b.w / 2.0)
    };
    let (a, c, f) = (centre("Point A"), centre("Point C"), centre("Point F"));
    assert!(a.0 > c.0 && c.0 > f.0, "{a:?} {c:?} {f:?}");
    assert!(a.1 > c.1 && c.1 > f.1, "{a:?} {c:?} {f:?}");
    // The chart is 500 wide: 0.9 and 0.4 lie 250 apart.
    assert!(near(a.0 - f.0, 250.0) && near(a.1 - f.1, 250.0));
    // The radius comes from the point, then from its class, then the default.
    assert!(near(a.2, 12.0) && near(c.2, 25.0), "{a:?} {c:?}");
    assert!(near(centre("Point E").2, 10.0), "the radius of the class");
    // The colours: the point's own colour wins over its class.
    assert!(svg.contains("#ff3300") && !svg.contains("#109060"));
    assert!(svg.contains("#908342") && svg.contains("#310085") && svg.contains("#0000ff"));

    // The same picture comes from the JSON form.
    let limits = Limits::default();
    let doc = iteru::from_mermaid(QUADRANT, &limits).unwrap();
    let json = doc.to_json();
    assert!(
        json.contains("\"top_right\": \"Plan\"") && json.contains("\"bottom_left\": \"Delegate\"")
    );
    let again = iteru::read(&json, &limits).unwrap();
    assert_eq!(doc, again);
    assert_eq!(iteru::render(&again, &limits).unwrap().to_svg(), svg);
    let png = read_png(&scene.to_png(1.0, &limits).unwrap());
    assert!(png.width > 500 && png.height > 500);

    // An empty chart, a chart of one text, and points on every corner.
    for body in [
        "",
        r#""top_left":"only""#,
        r#""x_axis":{"low":"l"},"y_axis":{"high":"h"}"#,
        r#""points":[{"label":"","x":0,"y":0},{"label":"b","x":1,"y":1,"radius":200},{"label":"c","x":0,"y":1,"radius":0},{"label":"d","x":1,"y":0}]"#,
    ] {
        let src = format!(r#"{{"iteru":1,"kind":"quadrant",{body}}}"#).replace(",}", "}");
        let doc = iteru::read(&src, &limits).unwrap_or_else(|e| panic!("{e}: {src}"));
        let scene = iteru::render(&doc, &limits).unwrap();
        let svg = scene.to_svg();
        check_svg_is_harmless(&read_xml(&svg).unwrap()).unwrap();
        assert!(!svg.contains("NaN") && !svg.contains("inf"), "{src}");
        assert!(scene.width < 1200.0 && scene.height < 1200.0, "{src}");
        read_png(&scene.to_png(1.0, &limits).unwrap());
    }
}

#[test]
fn radar_chart_shows_what_was_written() {
    let scene = scene_of(RADAR);
    let svg = scene.to_svg();
    let xml = read_xml(&svg).unwrap();
    for label in [
        "Grades",
        "Math",
        "Science",
        "English",
        "History",
        "Geography",
        "Art",
        "Alice",
        "Bob",
    ] {
        assert!(xml.text.contains(label), "{label} is missing");
    }
    assert_eq!(scene.title.as_deref(), Some("Grades of two pupils"));
    // Both ways of writing a curve give the values in the order of the axes.
    let limits = Limits::default();
    let doc = iteru::from_mermaid(RADAR, &limits).unwrap();
    let iteru::model::Diagram::Radar(r) = &doc.diagram else {
        panic!("not a radar chart")
    };
    assert_eq!(r.axes.len(), 6);
    assert_eq!(r.series[0].values, [85.0, 90.0, 80.0, 70.0, 75.0, 90.0]);
    assert_eq!(r.series[1].values, [70.0, 75.0, 85.0, 80.0, 90.0, 85.0]);
    assert_eq!(r.ticks, Some(4.0));
    // The curves: one shape each, and the first reaches higher up than the
    // second, since 85 is more than 70 on the axis that points up.
    let curves = series_of(&scene);
    assert_eq!(curves.len(), 2);
    assert_eq!(
        (curves[0].0.as_str(), curves[1].0.as_str()),
        ("Alice", "Bob")
    );
    assert!(curves[0].1[0].y < curves[1].1[0].y, "{curves:?}");
    // With corners, a curve of the largest value touches the outer ring and
    // one of the smallest is a point in the middle.
    let draw = |body: &str| {
        let src = format!(r#"{{"iteru":1,"kind":"radar",{body}}}"#);
        let doc = iteru::read(&src, &limits).unwrap_or_else(|e| panic!("{e}: {src}"));
        let scene = iteru::render(&doc, &limits).unwrap();
        let svg = scene.to_svg();
        check_svg_is_harmless(&read_xml(&svg).unwrap()).unwrap();
        assert!(!svg.contains("NaN") && !svg.contains("inf"), "{src}: {svg}");
        assert!(scene.width < 4500.0 && scene.height < 4500.0, "{src}");
        read_png(&scene.to_png(1.0, &limits).unwrap());
        scene
    };
    let scene = draw(
        r#""axes":["a","b","c","d"],"graticule":"polygon","max":10,"series":[{"name":"full","values":[10,10,10,10]},{"name":"none","values":[0,0,0,0]}]"#,
    );
    let curves = series_of(&scene);
    let (full, none) = (curves[0].1[0], curves[1].1[0]);
    assert!(near(full.w, full.h) && full.w > 300.0, "{full:?}");
    assert!(none.w < 1.0 && none.h < 1.0, "{none:?}");
    assert!(near(none.x, full.x + full.w / 2.0) && near(none.y, full.y + full.h / 2.0));

    // The same picture comes from the JSON form.
    let json = doc.to_json();
    let again = iteru::read(&json, &limits).unwrap();
    assert_eq!(doc, again);
    assert_eq!(iteru::render(&again, &limits).unwrap().to_svg(), svg);

    // The edges: one axis, two axes, no curve, values outside the scale,
    // all the same, negative, and no legend.
    draw(r#""axes":["a"],"series":[{"name":"s","values":[3]}]"#);
    draw(r#""axes":["a","b"],"series":[{"name":"s","values":[3,4]}]"#);
    draw(r#""axes":["a","b","c"]"#);
    draw(r#""axes":["a","b","c"],"series":[{"name":"s","values":[0,0,0]}]"#);
    draw(r#""axes":["a","b","c"],"max":1,"series":[{"name":"s","values":[1e15,-1e15,5]}]"#);
    draw(r#""axes":["a","b","c"],"min":-5,"series":[{"name":"s","values":[-1,-2,-3]}]"#);
    draw(r#""axes":["a","b","c"],"ticks":100,"series":[{"name":"s","values":[1,2,3]}]"#);
    let quiet = draw(
        r#""axes":["a","b","c"],"show_legend":false,"series":[{"name":"hidden","values":[1,2,3]}]"#,
    );
    assert!(!read_xml(&quiet.to_svg()).unwrap().text.contains("hidden"));
}

/// The box of the first shape of each group with the role, by its name.
fn boxes_of(scene: &Scene, role: Role) -> Vec<(String, iteru::geom::Rect)> {
    let mut found = Vec::new();
    groups(&scene.items, role, &mut found);
    found
        .iter()
        .filter_map(|g| {
            let first = g.items.iter().find_map(|i| match i {
                Item::Shape(s) => s.geom.bounds(),
                _ => None,
            });
            Some((g.id.clone().unwrap_or_default(), first?))
        })
        .collect()
}

#[test]
fn timeline_shows_what_was_written() {
    let scene = scene_of(TIMELINE);
    let svg = scene.to_svg();
    let xml = read_xml(&svg).unwrap();
    for label in [
        "Timeline of Industrial Revolution",
        "17th-20th century",
        "21st century",
        "Industry 1.0",
        "Industry 5.0",
        "Machinery, Water",
        "Mass production",
        "Internal combustion",
        "Internet at 12:30,",
    ] {
        assert!(xml.text.contains(label), "the SVG lacks {label:?}");
    }
    assert_eq!(scene.title.as_deref(), Some("Five steps of industry"));
    let at = |list: &[(String, iteru::geom::Rect)], name: &str| {
        list.iter()
            .find(|(n, _)| n == name)
            .unwrap_or_else(|| panic!("no {name}"))
            .1
    };
    let sections = boxes_of(&scene, Role::Cluster);
    let periods = boxes_of(&scene, Role::Node);
    let events = boxes_of(&scene, Role::Note);
    assert_eq!((sections.len(), periods.len(), events.len()), (2, 5, 6));
    // The times stand side by side in their order, all on one height.
    for pair in periods.windows(2) {
        assert!(pair[1].1.x > pair[0].1.x + pair[0].1.w, "{pair:?}");
        assert!(near(pair[0].1.y, pair[1].1.y) && near(pair[0].1.h, pair[1].1.h));
    }
    // A heading spans its times and stands over them.
    let (old, new) = (
        at(&sections, "17th-20th century"),
        at(&sections, "21st century"),
    );
    let (first, third) = (at(&periods, "Industry 1.0"), at(&periods, "Industry 3.0"));
    assert!(near(old.x, first.x) && near(old.x + old.w, third.x + third.w));
    assert!(old.y + old.h <= first.y && new.x > old.x + old.w);
    // The events of a time stand under it, one under the other.
    let second = at(&periods, "Industry 2.0");
    let (a, b, c) = (
        at(&events, "Electricity"),
        at(&events, "Mass production"),
        at(&events, "Internal combustion engine"),
    );
    assert!(near(a.x, second.x) && near(b.x, second.x) && near(c.x, second.x));
    assert!(a.y > second.y + second.h && b.y >= a.y + a.h && c.y >= b.y + b.h);

    // The same picture comes from the JSON form.
    let limits = Limits::default();
    let doc = iteru::from_mermaid(TIMELINE, &limits).unwrap();
    let json = doc.to_json();
    assert!(json.contains("\"periods\"") && json.contains("\"events\""));
    let again = iteru::read(&json, &limits).unwrap();
    assert_eq!(doc, again);
    assert_eq!(iteru::render(&again, &limits).unwrap().to_svg(), svg);

    // Downwards, the times stand one under the other and the events of a
    // time beside it.
    let down = iteru::read(
        &json.replace(
            "\"kind\": \"timeline\",",
            "\"kind\": \"timeline\", \"direction\": \"TB\",",
        ),
        &limits,
    )
    .unwrap();
    let scene = iteru::render(&down, &limits).unwrap();
    let periods = boxes_of(&scene, Role::Node);
    let events = boxes_of(&scene, Role::Note);
    for pair in periods.windows(2) {
        assert!(pair[1].1.y >= pair[0].1.y + pair[0].1.h && near(pair[0].1.x, pair[1].1.x));
    }
    let second = at(&periods, "Industry 2.0");
    let (a, b) = (at(&events, "Electricity"), at(&events, "Mass production"));
    assert!(near(a.y, second.y) && near(b.y, second.y));
    assert!(a.x > second.x + second.w && b.x >= a.x + a.w);
    let png = read_png(&scene.to_png(1.0, &limits).unwrap());
    assert!(png.width > 300 && png.height > 300);

    // The edges: nothing, a heading alone, a time alone, texts of nothing.
    for body in [
        "",
        r#""sections":[]"#,
        r#""sections":[{"label":"alone"}]"#,
        r#""sections":[{"label":"alone"},{"periods":[{"label":"p"}]}]"#,
        r#""sections":[{"periods":[{"label":"","events":["",""]}]}]"#,
        r#""direction":"TB","sections":[{"label":"alone"},{"label":"","periods":[{"label":"p","events":["e"]}]}]"#,
        r#""sections":[{"label":"a heading far wider than the one short time under it, by a lot","periods":[{"label":"p"}]}]"#,
    ] {
        let src = format!(r#"{{"iteru":1,"kind":"timeline",{body}}}"#).replace(",}", "}");
        let doc = iteru::read(&src, &limits).unwrap_or_else(|e| panic!("{e}: {src}"));
        let scene = iteru::render(&doc, &limits).unwrap();
        let svg = scene.to_svg();
        check_svg_is_harmless(&read_xml(&svg).unwrap()).unwrap();
        assert!(!svg.contains("NaN") && !svg.contains("inf"), "{src}");
        read_png(&scene.to_png(1.0, &limits).unwrap());
    }
}

#[test]
fn journey_shows_what_was_written() {
    let scene = scene_of(JOURNEY);
    let svg = scene.to_svg();
    let xml = read_xml(&svg).unwrap();
    for label in [
        "My working day",
        "Go to work",
        "Go home",
        "Make tea",
        "Go upstairs",
        "Do work",
        "Go downstairs",
        "Sit down",
        "Me",
        "Cat",
    ] {
        assert!(xml.text.contains(label), "the SVG lacks {label:?}");
    }
    let sections = boxes_of(&scene, Role::Cluster);
    let mut steps = Vec::new();
    groups(&scene.items, Role::Node, &mut steps);
    assert_eq!((sections.len(), steps.len()), (2, 5));
    // Of each step: its box, the dots of its people and its face.
    let parts = |name: &str| {
        let g = steps
            .iter()
            .find(|g| g.id.as_deref() == Some(name))
            .unwrap();
        let shapes: Vec<iteru::geom::Rect> = g
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Shape(s) => s.geom.bounds(),
                _ => None,
            })
            .collect();
        let dots = shapes
            .iter()
            .filter(|b| near(b.w, 14.0) && near(b.h, 14.0))
            .count();
        let face = *shapes
            .iter()
            .find(|b| near(b.w, 30.0) && near(b.h, 30.0))
            .unwrap();
        (shapes[0], dots, face)
    };
    let (tea, stairs, work) = (parts("Make tea"), parts("Go upstairs"), parts("Do work"));
    assert_eq!((tea.1, work.1), (1, 2), "one dot for each of the people");
    assert!(stairs.0.x > tea.0.x + tea.0.w && near(stairs.0.y, tea.0.y));
    // The better the score, the higher the face: 5, 3 and 1 are two steps
    // of 30 apart each.
    assert!(near(stairs.2.y - tea.2.y, 60.0) && near(work.2.y - stairs.2.y, 60.0));
    assert!(
        near(tea.2.x + 15.0, tea.0.x + tea.0.w / 2.0),
        "the face is under its step"
    );
    // A heading spans its steps.
    let home = sections.iter().find(|(n, _)| n == "Go home").unwrap().1;
    let (down, sit) = (parts("Go downstairs").0, parts("Sit down").0);
    assert!(near(home.x, down.x) && near(home.x + home.w, sit.x + sit.w));

    // The same picture comes from the JSON form.
    let limits = Limits::default();
    let doc = iteru::from_mermaid(JOURNEY, &limits).unwrap();
    let json = doc.to_json();
    assert!(json.contains("\"score\": 5.0") && json.contains("\"actors\""));
    let again = iteru::read(&json, &limits).unwrap();
    assert_eq!(doc, again);
    assert_eq!(iteru::render(&again, &limits).unwrap().to_svg(), svg);
    let png = read_png(&scene.to_png(1.0, &limits).unwrap());
    assert!(png.width > 800 && png.height > 300);

    // Colours that are asked for are used.
    let own = iteru::read(
        &json.replace(
            "\"kind\": \"journey\",",
            "\"kind\": \"journey\", \"config\": {\"journey\": {\"sectionFills\": [\"#123456\"], \"actorColours\": [\"#abcdef\"]}},",
        ),
        &limits,
    )
    .unwrap();
    let svg = iteru::render(&own, &limits).unwrap().to_svg();
    assert!(svg.contains("#123456") && svg.contains("#abcdef"), "{svg}");

    // The edges: nothing, a heading alone, nobody, every score.
    for body in [
        "",
        r#""sections":[{"label":"alone"}]"#,
        r#""sections":[{"tasks":[{"label":"","score":0}]}]"#,
        r#""sections":[{"label":"a heading far wider than the one short step under it, by a lot","tasks":[{"label":"a","score":2.5,"actors":["x","x","y"]}]}]"#,
        r#""sections":[{"tasks":[{"label":"a","score":0},{"label":"b","score":3},{"label":"c","score":5}]}]"#,
    ] {
        let src = format!(r#"{{"iteru":1,"kind":"journey",{body}}}"#).replace(",}", "}");
        let doc = iteru::read(&src, &limits).unwrap_or_else(|e| panic!("{e}: {src}"));
        let scene = iteru::render(&doc, &limits).unwrap();
        let svg = scene.to_svg();
        check_svg_is_harmless(&read_xml(&svg).unwrap()).unwrap();
        assert!(!svg.contains("NaN") && !svg.contains("inf"), "{src}");
        read_png(&scene.to_png(1.0, &limits).unwrap());
    }
}

#[test]
fn packet_shows_what_was_written() {
    let scene = scene_of(PACKET);
    let svg = scene.to_svg();
    let xml = read_xml(&svg).unwrap();
    for label in [
        "TCP Packet",
        "Source Port",
        "Destination Port",
        "URG",
        "FIN",
        "(Options and Padding)",
        "Data (variable length)",
        // The numbers of the first and last bit of a field.
        "0",
        "15",
        "16",
        "31",
        "106",
        "255",
    ] {
        assert!(xml.text.contains(label), "the SVG lacks {label:?}");
    }
    let mut fields = Vec::new();
    groups(&scene.items, Role::Node, &mut fields);
    assert_eq!(fields.len(), 17);
    let blocks = |name: &str| -> Vec<iteru::geom::Rect> {
        let g = fields
            .iter()
            .find(|g| g.id.as_deref() == Some(name))
            .unwrap();
        g.items
            .iter()
            .filter_map(|i| match i {
                Item::Shape(s) => s.geom.bounds(),
                _ => None,
            })
            .collect()
    };
    // 32 bits in a row, each 32 wide: 16 bits are half a row.
    let (source, dest, seq) = (
        blocks("Source Port"),
        blocks("Destination Port"),
        blocks("Sequence Number"),
    );
    assert!(near(source[0].w, 16.0 * 32.0 - 5.0) && near(dest[0].x - source[0].x, 512.0));
    assert!(near(source[0].y, dest[0].y) && seq[0].y > source[0].y + source[0].h);
    assert!(near(seq[0].w, 32.0 * 32.0 - 5.0));
    // One bit is one unit wide, and the flags stand side by side.
    let (urg, ack) = (blocks("URG"), blocks("ACK"));
    assert!(near(urg[0].w, 27.0) && near(ack[0].x - urg[0].x, 32.0));
    // 64 bits fill two rows.
    let data = blocks("Data (variable length)");
    assert_eq!(data.len(), 2);
    assert!(near(data[0].x, data[1].x) && data[1].y > data[0].y);

    // The same picture comes from the JSON form.
    let limits = Limits::default();
    let doc = iteru::from_mermaid(PACKET, &limits).unwrap();
    let json = doc.to_json();
    assert!(json.contains("\"bits\": 16"));
    let again = iteru::read(&json, &limits).unwrap();
    assert_eq!(doc, again);
    assert_eq!(iteru::render(&again, &limits).unwrap().to_svg(), svg);
    let png = read_png(&scene.to_png(1.0, &limits).unwrap());
    assert!(png.width > 1000 && png.height > 300);

    // Without the numbers, rows of 8, and a text that does not fit.
    let other = iteru::read(
        r#"{"iteru":1,"kind":"packet","config":{"packet":{"showBits":false,"bitsPerRow":8}},"fields":[{"label":"a","bits":3},{"label":"a text far longer than three bits","bits":3},{"label":"c","bits":20}]}"#,
        &limits,
    )
    .unwrap();
    let scene = iteru::render(&other, &limits).unwrap();
    let svg = scene.to_svg();
    assert!(
        !read_xml(&svg).unwrap().text.contains("25"),
        "no numbers of bits"
    );
    assert!(scene.width < 8.0 * 32.0 + 40.0, "{}", scene.width);
    let mut fields = Vec::new();
    groups(&scene.items, Role::Node, &mut fields);
    let shapes = |g: &iteru::scene::Group| {
        g.items
            .iter()
            .filter(|i| matches!(i, Item::Shape(_)))
            .count()
    };
    assert_eq!(shapes(&fields[2]), 4, "20 bits from bit 6 on, in rows of 8");
    // Nothing at all is a picture too.
    let empty = iteru::read(r#"{"iteru":1,"kind":"packet"}"#, &limits).unwrap();
    read_png(
        &iteru::render(&empty, &limits)
            .unwrap()
            .to_png(1.0, &limits)
            .unwrap(),
    );
}

#[test]
fn kanban_shows_what_was_written() {
    let scene = scene_of(KANBAN);
    let svg = scene.to_svg();
    let xml = read_xml(&svg).unwrap();
    for label in [
        "Todo",
        "In progress",
        "Ready for deploy",
        "Done",
        "Create Documentation",
        "Design grammar",
        "MC-2038",
        "K.Sveidqvist",
        "knsv",
        "last item",
        "Weird flickering in",
    ] {
        assert!(xml.text.contains(label), "the SVG lacks {label:?}");
    }
    let columns = boxes_of(&scene, Role::Cluster);
    let tasks = boxes_of(&scene, Role::Node);
    assert_eq!((columns.len(), tasks.len()), (6, 10));
    // The columns stand side by side and are all as tall as the tallest.
    for pair in columns.windows(2) {
        assert!(pair[1].1.x > pair[0].1.x + pair[0].1.w);
        assert!(near(pair[0].1.y, pair[1].1.y) && near(pair[0].1.h, pair[1].1.h));
    }
    // A task lies inside its column, the second under the first.
    let at = |name: &str| tasks.iter().find(|(n, _)| n == name).unwrap().1;
    let done = columns.iter().find(|(n, _)| n == "id11").unwrap().1;
    let (a, b, c) = (at("id5"), at("id2"), at("id3"));
    for t in [a, b, c] {
        assert!(
            t.x > done.x && t.x + t.w < done.x + done.w,
            "{t:?} in {done:?}"
        );
        assert!(t.y > done.y && t.y + t.h < done.y + done.h);
    }
    assert!(b.y > a.y + a.h && c.y > b.y + b.h);
    // The ticket becomes a link, as data; the priority a coloured bar.
    let json = scene.to_json();
    assert!(
        json.contains("https://example.org/browse/MC-2038"),
        "{json}"
    );
    assert_eq!(json.matches("\"link\"").count(), 3);
    assert!(svg.contains("#d32f2f") && svg.contains("#f57c00") && svg.contains("#90caf9"));

    // The same picture comes from the JSON form.
    let limits = Limits::default();
    let doc = iteru::from_mermaid(KANBAN, &limits).unwrap();
    let json = doc.to_json();
    assert!(json.contains("\"priority\": \"very_high\"") && json.contains("\"assigned\""));
    let again = iteru::read(&json, &limits).unwrap();
    assert_eq!(doc, again);
    assert_eq!(iteru::render(&again, &limits).unwrap().to_svg(), svg);
    let png = read_png(&scene.to_png(1.0, &limits).unwrap());
    assert!(png.width > 1000 && png.height > 200);

    // The edges: nothing, a column of nothing, texts that cannot be broken.
    for body in [
        "",
        r#""columns":[{"label":""}]"#,
        r#""columns":[{"label":"a"},{"label":"b","tasks":[{"label":""}]}]"#,
        r#""columns":[{"label":"Supercalifragilisticexpialidocious-and-more-and-more","tasks":[{"label":"Supercalifragilisticexpialidocious-and-more-and-more-and-more","ticket":"TICKET-123456789012345678901234567890","assigned":"somebody-with-a-very-long-name-indeed"}]}]"#,
    ] {
        let src = format!(r#"{{"iteru":1,"kind":"kanban",{body}}}"#).replace(",}", "}");
        let doc = iteru::read(&src, &limits).unwrap_or_else(|e| panic!("{e}: {src}"));
        let scene = iteru::render(&doc, &limits).unwrap();
        let svg = scene.to_svg();
        check_svg_is_harmless(&read_xml(&svg).unwrap()).unwrap();
        assert!(!svg.contains("NaN") && !svg.contains("inf"), "{src}");
        read_png(&scene.to_png(1.0, &limits).unwrap());
    }
}

#[test]
fn treemap_shows_what_was_written() {
    let scene = scene_of(TREEMAP);
    let svg = scene.to_svg();
    let xml = read_xml(&svg).unwrap();
    for label in [
        "Budget by department",
        "Products",
        "Electronics",
        "Phones",
        "Women's",
        "Training",
        "Research",
        // The sums of the groups stand in their headings.
        "180",
        "100",
        "70",
    ] {
        assert!(xml.text.contains(label), "the SVG lacks {label:?}");
    }
    let groups = boxes_of(&scene, Role::Cluster);
    let tiles = boxes_of(&scene, Role::Node);
    assert_eq!((groups.len(), tiles.len()), (4, 10));
    let tile = |name: &str| tiles.iter().find(|(n, _)| n == name).unwrap().1;
    let group = |name: &str| groups.iter().find(|(n, _)| n == name).unwrap().1;
    let area = |r: iteru::geom::Rect| r.w * r.h;
    // A tile lies inside its group, a group inside the group around it.
    let inside = |a: iteru::geom::Rect, b: iteru::geom::Rect| {
        a.x >= b.x - 0.01
            && a.y >= b.y - 0.01
            && a.x + a.w <= b.x + b.w + 0.01
            && a.y + a.h <= b.y + b.h + 0.01
    };
    assert!(inside(tile("Phones"), group("Electronics")));
    assert!(inside(group("Electronics"), group("Products")));
    assert!(inside(tile("Support"), group("Services")));
    assert!(!inside(tile("Other"), group("Services")));
    // Areas follow the values: among the tiles of one group exactly, and
    // the top parts share the whole picture by their sums.
    let ratio = area(tile("Phones")) / area(tile("Accessories"));
    assert!((ratio - 2.5).abs() < 0.05, "{ratio}");
    let ratio = area(tile("Men's")) / area(tile("Women's"));
    assert!((ratio - 1.0).abs() < 0.01, "{ratio}");
    let ratio = area(group("Products")) / area(group("Services"));
    assert!((ratio - 180.0 / 70.0).abs() < 0.05, "{ratio}");
    let ratio = area(tile("Other")) / area(tile("Research"));
    assert!((ratio - 1.5).abs() < 0.05, "{ratio}");
    // No two tiles overlap.
    for (i, a) in tiles.iter().enumerate() {
        for b in &tiles[i + 1..] {
            let (a, b) = (a.1, b.1);
            let apart = a.x + a.w <= b.x + 0.01
                || b.x + b.w <= a.x + 0.01
                || a.y + a.h <= b.y + 0.01
                || b.y + b.h <= a.y + 0.01;
            assert!(apart, "{a:?} and {b:?} overlap");
        }
    }
    // The class gives its tile the colours.
    assert!(svg.contains("#d32f2f") && svg.contains("#ffffff"));

    // The same picture comes from the JSON form.
    let limits = Limits::default();
    let doc = iteru::from_mermaid(TREEMAP, &limits).unwrap();
    let json = doc.to_json();
    assert!(json.contains("\"children\"") && json.contains("\"classes\""));
    let again = iteru::read(&json, &limits).unwrap();
    assert_eq!(doc, again);
    assert_eq!(iteru::render(&again, &limits).unwrap().to_svg(), svg);
    let png = read_png(&scene.to_png(1.0, &limits).unwrap());
    assert!(png.width > 900 && png.height > 500);

    // The edges: nothing, nothing with a size, one tile, names that do not
    // fit, sizes far apart.
    for body in [
        "",
        r#""nodes":[]"#,
        r#""nodes":[{"label":"a"},{"label":"b","value":0}]"#,
        r#""nodes":[{"label":"a","children":[{"label":"b","children":[{"label":"c","children":[]}]}]}]"#,
        r#""nodes":[{"label":"big","value":1e15},{"label":"small","value":1e-300},{"label":"Supercalifragilisticexpialidocious-and-more","value":1}]"#,
        r#""nodes":[{"label":"a","value":1,"classes":["none"]}],"config":{"treemap":{"width":100,"height":100,"padding":100,"labelFontSize":96}}"#,
    ] {
        let src = format!(r#"{{"iteru":1,"kind":"treemap",{body}}}"#).replace(",}", "}");
        let doc = iteru::read(&src, &limits).unwrap_or_else(|e| panic!("{e}: {src}"));
        let scene = iteru::render(&doc, &limits).unwrap();
        let svg = scene.to_svg();
        check_svg_is_harmless(&read_xml(&svg).unwrap()).unwrap();
        assert!(!svg.contains("NaN") && !svg.contains("inf"), "{src}");
        read_png(&scene.to_png(1.0, &limits).unwrap());
    }
}

#[test]
fn sankey_shows_what_was_written() {
    let scene = scene_of(SANKEY);
    let svg = scene.to_svg();
    let xml = read_xml(&svg).unwrap();
    for label in [
        "Where the money goes",
        "Wages 3000 EUR",
        "Side job, weekends 450.5 EUR",
        // What flows through: the larger of what comes in and what goes out.
        "Budget 4450.5 EUR",
        "Savings 700 EUR",
        "Cash 300 EUR",
    ] {
        assert!(xml.text.contains(label), "the SVG lacks {label:?}");
    }
    let bars = boxes_of(&scene, Role::Node);
    let mut flows = Vec::new();
    groups(&scene.items, Role::Edge, &mut flows);
    assert_eq!((bars.len(), flows.len()), (10, 9));
    let bar = |name: &str| bars.iter().find(|(n, _)| n == name).unwrap().1;
    // The columns: starts on the left, ends on the right, the rest between
    // in the order of the flows.
    let (wages, budget, savings, cash, rent) = (
        bar("Wages"),
        bar("Budget"),
        bar("Savings"),
        bar("Cash"),
        bar("Rent"),
    );
    assert!(near(wages.x, bar("Side job, weekends").x));
    assert!(wages.x < budget.x && budget.x < savings.x && savings.x < cash.x);
    assert!(near(cash.x, rent.x) && near(cash.x, bar("Shares").x));
    // Heights follow the amounts, on one scale for the whole picture.
    let per = budget.h / 4450.5;
    for (name, value) in [
        ("Wages", 3000.0),
        ("Rent", 1200.0),
        ("Savings", 700.0),
        ("Cash", 300.0),
    ] {
        let h = bar(name).h;
        assert!((h / value - per).abs() < per * 0.01, "{name}: {h}");
    }
    // The bars of one column do not overlap.
    for (i, a) in bars.iter().enumerate() {
        for b in &bars[i + 1..] {
            if near(a.1.x, b.1.x) {
                let apart = a.1.y + a.1.h <= b.1.y + 0.01 || b.1.y + b.1.h <= a.1.y + 0.01;
                assert!(apart, "{} and {} overlap", a.0, b.0);
            }
        }
    }
    // A flow says in the scene where it comes from and where it goes.
    assert!(
        flows
            .iter()
            .any(|g| g.from.as_deref() == Some("Savings") && g.to.as_deref() == Some("Cash"))
    );

    // The same picture comes from the JSON form.
    let limits = Limits::default();
    let doc = iteru::from_mermaid(SANKEY, &limits).unwrap();
    let json = doc.to_json();
    assert!(json.contains("\"source\": \"Side job, weekends\"") && json.contains("450.5"));
    let again = iteru::read(&json, &limits).unwrap();
    assert_eq!(doc, again);
    assert_eq!(iteru::render(&again, &limits).unwrap().to_svg(), svg);
    let png = read_png(&scene.to_png(1.0, &limits).unwrap());
    assert!(png.width > 700 && png.height > 500);

    // A wide band is as wide in the PNG as in the SVG: the middle of the
    // only flow is covered from top to bottom.
    let one = scene_of("sankey\na,b,5\n");
    let png = read_png(&one.to_png(1.0, &limits).unwrap());
    let x = png.width / 2;
    let white = (0..png.height)
        .filter(|&y| png.pixel(x, y)[..3] == [255, 255, 255])
        .count();
    assert!(
        (white as f64) < png.height as f64 * 0.1,
        "{white} of {} rows are empty",
        png.height
    );

    // The edges: nothing, flows of nothing, every alignment and colouring.
    for body in [
        "",
        r#""links":[]"#,
        r#""links":[{"source":"a","target":"b","value":0}]"#,
        r#""links":[{"source":"a","target":"b","value":1e15},{"source":"a","target":"c","value":1e-300}]"#,
        r#""links":[{"source":"a","target":"b","value":1},{"source":"a","target":"b","value":2},{"source":"b","target":"c","value":1}],"config":{"sankey":{"nodeAlignment":"left","linkColor":"source","showValues":false}}"#,
        r#""links":[{"source":"a","target":"b","value":1},{"source":"x","target":"b","value":2},{"source":"b","target":"c","value":1}],"config":{"sankey":{"nodeAlignment":"right","linkColor":"target","width":100,"height":100,"nodeWidth":200,"nodePadding":200}}"#,
        r#""links":[{"source":"a","target":"b","value":1},{"source":"x","target":"c","value":2},{"source":"b","target":"c","value":1}],"config":{"sankey":{"nodeAlignment":"center","linkColor":"red","prefix":"<b>","suffix":"&\""}}"#,
        r#""links":[{"source":"Supercalifragilisticexpialidocious-and-more-and-more-and-more-and-more-and-more-and-more","target":"b","value":1}]"#,
    ] {
        let src = format!(r#"{{"iteru":1,"kind":"sankey",{body}}}"#).replace(",}", "}");
        let doc = iteru::read(&src, &limits).unwrap_or_else(|e| panic!("{e}: {src}"));
        let scene = iteru::render(&doc, &limits).unwrap();
        let svg = scene.to_svg();
        check_svg_is_harmless(&read_xml(&svg).unwrap()).unwrap();
        assert!(!svg.contains("NaN") && !svg.contains("inf"), "{src}");
        read_png(&scene.to_png(1.0, &limits).unwrap());
    }
}

#[test]
fn mindmap_shows_what_was_written() {
    let scene = scene_of(MINDMAP);
    let svg = scene.to_svg();
    let xml = read_xml(&svg).unwrap();
    for label in [
        "Project plan",
        "Rounded box",
        "Circle",
        "Bang",
        "Cloud with a longer text",
        "Hexagon",
        "Bold",
        "on two lines",
        "Plain text",
        "Three",
        "Last",
    ] {
        assert!(xml.text.contains(label), "the SVG lacks {label:?}");
    }
    assert!(svg.contains("font-weight=\"bold\"") && svg.contains("font-style=\"italic\""));
    let nodes = boxes_of(&scene, Role::Node);
    let mut lines = Vec::new();
    groups(&scene.items, Role::Edge, &mut lines);
    // Every node but the root hangs on one line.
    assert_eq!((nodes.len(), lines.len()), (12, 11));
    let at = |name: &str| nodes.iter().find(|(n, _)| n == name).unwrap().1;
    let root = at("id");
    let mid = |r: iteru::geom::Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
    // The first branches stand to the right of the root, the rest to the
    // left, and what branches off them stands further out on their side.
    assert!(at("a").x > root.x + root.w && at("d").x > root.x + root.w);
    assert!(at("b").x > at("a").x + at("a").w && at("e").x > at("d").x + at("d").w);
    let (plain, last) = (at("Plain text"), at("Last"));
    assert!(plain.x + plain.w < root.x && last.x + last.w < root.x);
    assert!(at("One").x + at("One").w < plain.x);
    // Branches of one node stand under one another, in their order, and
    // their node stands at their middle.
    let (one, two, three) = (at("One"), at("Two"), at("Three"));
    assert!(one.y + one.h < two.y && two.y + two.h < three.y);
    assert!(near(mid(plain).1, mid(two).1));
    // No two nodes overlap.
    for (i, a) in nodes.iter().enumerate() {
        for b in &nodes[i + 1..] {
            let (p, q) = (a.1, b.1);
            let apart =
                p.x + p.w <= q.x || q.x + q.w <= p.x || p.y + p.h <= q.y || q.y + q.h <= p.y;
            assert!(apart, "{} and {} overlap", a.0, b.0);
        }
    }
    // A circle is as wide as it is tall; the class gives its node the fill.
    let circle = at("b");
    assert!(near(circle.w, circle.h));
    assert!(svg.contains("#d32f2f"));
    assert!(
        lines
            .iter()
            .any(|g| g.from.as_deref() == Some("d") && g.to.as_deref() == Some("e"))
    );

    // The same picture comes from the JSON form.
    let limits = Limits::default();
    let doc = iteru::from_mermaid(MINDMAP, &limits).unwrap();
    let json = doc.to_json();
    assert!(json.contains("\"shape\": \"bang\"") && json.contains("\"markdown\": true"));
    let again = iteru::read(&json, &limits).unwrap();
    assert_eq!(doc, again);
    assert_eq!(iteru::render(&again, &limits).unwrap().to_svg(), svg);
    let png = read_png(&scene.to_png(1.0, &limits).unwrap());
    assert!(png.width > 600 && png.height > 200);

    // The edges: nothing, a root alone, no text, one branch, settings at
    // their ends, a word that cannot be broken.
    for body in [
        "",
        r#""root":{"label":"alone"}"#,
        r#""root":{"label":"","shape":"cloud","children":[{"label":"","shape":"bang"},{"label":"","shape":"circle"},{"label":"","shape":"hexagon"}]}"#,
        r#""root":{"label":"a","children":[{"label":"b","classes":["none","c"]}]},"classes":{"c":{"fill":"transparent","stroke":{"paint":"red","thickness":100},"size":200}}"#,
        r#""root":{"label":"a","children":[{"label":"Supercalifragilisticexpialidocious-and-more-and-more","shape":"circle"}]},"config":{"mindmap":{"padding":100,"maxNodeWidth":20}}"#,
    ] {
        let src = format!(r#"{{"iteru":1,"kind":"mindmap",{body}}}"#).replace(",}", "}");
        let doc = iteru::read(&src, &limits).unwrap_or_else(|e| panic!("{e}: {src}"));
        let scene = iteru::render(&doc, &limits).unwrap();
        let svg = scene.to_svg();
        check_svg_is_harmless(&read_xml(&svg).unwrap()).unwrap();
        assert!(!svg.contains("NaN") && !svg.contains("inf"), "{src}");
        read_png(&scene.to_png(1.0, &limits).unwrap());
    }
}

#[test]
fn gitgraph_shows_what_was_written() {
    let scene = scene_of(GITGRAPH);
    let svg = scene.to_svg();
    let xml = read_xml(&svg).unwrap();
    for label in [
        "main",
        "hotfix",
        "develop",
        "featureA",
        "featureB",
        "release",
        "Alpha",
        "ash",
        "abc",
        "v2.0.0-rc",
        "cherry-pick:ash",
    ] {
        assert!(xml.text.contains(label), "the SVG lacks {label:?}");
    }
    let commits = boxes_of(&scene, Role::Node);
    let mut lanes = Vec::new();
    groups(&scene.items, Role::Cluster, &mut lanes);
    let mut lines = Vec::new();
    groups(&scene.items, Role::Edge, &mut lines);
    // 14 commits, 5 merges and a picked one; the first follows nothing and
    // a merge follows two.
    assert_eq!((commits.len(), lanes.len()), (20, 6));
    assert_eq!(lines.len(), 19 + 5);
    let mid = |r: iteru::geom::Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let at = |name: &str| mid(commits.iter().find(|(n, _)| n == name).unwrap().1);
    // Time runs to the right, and no two commits stand at one time.
    for pair in commits.windows(2) {
        assert!(mid(pair[1].1).0 > mid(pair[0].1).0);
    }
    // Commits of one branch stand on one line; later branches lie lower.
    let (alpha, ash) = (at("Alpha"), at("ash"));
    assert!(near(mid(commits[0].1).1, alpha.1) && ash.1 > alpha.1);
    assert!(near(mid(commits.last().unwrap().1).1, alpha.1));

    // Down and up: time runs down the page, or up.
    for (dir, sign) in [("TB", 1.0), ("BT", -1.0)] {
        let s = scene_of(&format!(
            "gitGraph {dir}:\ncommit id: \"a\"\nbranch b\ncommit id: \"c\"\n"
        ));
        let boxes = boxes_of(&s, Role::Node);
        let (a, c) = (mid(boxes[0].1), mid(boxes[1].1));
        assert!((c.1 - a.1) * sign > 0.0 && c.0 > a.0, "{dir}");
    }
    // The order of the lanes, and the name of the main branch.
    let s = scene_of(
        "---\nconfig:\n  gitGraph:\n    mainBranchName: trunk\n    mainBranchOrder: 2\n---\ngitGraph\ncommit id: \"t\"\nbranch b order: 3\ncommit id: \"b\"\ncheckout trunk\nbranch a order: 1\ncommit id: \"a\"\n",
    );
    let boxes = boxes_of(&s, Role::Node);
    let y = |n: &str| mid(boxes.iter().find(|(m, _)| m == n).unwrap().1).1;
    assert!(y("a") < y("t") && y("t") < y("b"));

    // The same picture comes from the JSON form.
    let limits = Limits::default();
    let doc = iteru::from_mermaid(GITGRAPH, &limits).unwrap();
    let json = doc.to_json();
    assert!(json.contains("\"action\": \"cherry_pick\"") && json.contains("\"type\": \"reverse\""));
    let again = iteru::read(&json, &limits).unwrap();
    assert_eq!(doc, again);
    assert_eq!(iteru::render(&again, &limits).unwrap().to_svg(), svg);
    let png = read_png(&scene.to_png(1.0, &limits).unwrap());
    assert!(png.width > 1000 && png.height > 400);

    // The edges: nothing, a branch without commits, every setting.
    for body in [
        "",
        r#""actions":[{"action":"branch","name":"a"}]"#,
        r#""actions":[{"action":"commit","id":"a","tag":""}],"config":{"gitGraph":{"showBranches":false,"showCommitLabel":false}}"#,
        r#""direction":"BT","actions":[{"action":"commit","tag":"Supercalifragilisticexpialidocious-and-more-and-more-and-more"},{"action":"branch","name":"b"},{"action":"commit"}],"config":{"gitGraph":{"parallelCommits":true,"rotateCommitLabel":false},"themeVariables":{"git0":"red","commitLabelFontSize":48,"tagLabelFontSize":"48px"}}"#,
    ] {
        let src = format!(r#"{{"iteru":1,"kind":"gitgraph",{body}}}"#).replace(",}", "}");
        let doc = iteru::read(&src, &limits).unwrap_or_else(|e| panic!("{e}: {src}"));
        let scene = iteru::render(&doc, &limits).unwrap();
        let svg = scene.to_svg();
        check_svg_is_harmless(&read_xml(&svg).unwrap()).unwrap();
        assert!(!svg.contains("NaN") && !svg.contains("inf"), "{src}");
        read_png(&scene.to_png(1.0, &limits).unwrap());
    }
}

#[test]
fn requirement_diagram_shows_what_was_written() {
    let scene = scene_of(REQUIREMENT);
    let svg = scene.to_svg();
    let xml = read_xml(&svg).unwrap();
    for label in [
        "<<Requirement>>",
        "<<Functional Requirement>>",
        "<<Design Constraint>>",
        "<<Element>>",
        "test_req6",
        "ID: 1.2.1",
        "Text: the fourth test text.",
        "Risk: High",
        "Verification: Demonstration",
        "Type: test suite",
        "Doc Ref: reqs/test_entity",
        "<<satisfies>>",
        "<<contains>>",
        "<<copies>>",
    ] {
        assert!(xml.text.contains(label), "the SVG lacks {label:?}");
    }
    let boxes = boxes_of(&scene, Role::Node);
    let mut lines = Vec::new();
    groups(&scene.items, Role::Edge, &mut lines);
    assert_eq!((boxes.len(), lines.len()), (9, 8));
    let at = |name: &str| boxes.iter().find(|(n, _)| n == name).unwrap().1;
    // The first of a relation stands above the second.
    assert!(at("test_req").y + at("test_req").h < at("test_req3").y);
    assert!(at("test_entity2").y + at("test_entity2").h < at("test_req").y);
    // `a <- copies - b` is a relation from b to a.
    assert!(
        lines
            .iter()
            .any(|g| g.from.as_deref() == Some("test_entity2")
                && g.to.as_deref() == Some("test_req"))
    );
    for (i, a) in boxes.iter().enumerate() {
        for b in &boxes[i + 1..] {
            let (p, q) = (a.1, b.1);
            let apart =
                p.x + p.w <= q.x || q.x + q.w <= p.x || p.y + p.h <= q.y || q.y + q.h <= p.y;
            assert!(apart, "{} and {} overlap", a.0, b.0);
        }
    }
    assert!(svg.contains("#ff9966"));

    // The same picture comes from the JSON form.
    let limits = Limits::default();
    let doc = iteru::from_mermaid(REQUIREMENT, &limits).unwrap();
    let json = doc.to_json();
    assert!(json.contains("\"verify_method\": \"test\"") && json.contains("\"doc_ref\""));
    let again = iteru::read(&json, &limits).unwrap();
    assert_eq!(doc, again);
    assert_eq!(iteru::render(&again, &limits).unwrap().to_svg(), svg);
    read_png(&scene.to_png(1.0, &limits).unwrap());

    // The edges: nothing, bare boxes, a relation to itself, all directions.
    for body in [
        "",
        r#""requirements":[{"id":"a"}],"elements":[{"id":"b"}]"#,
        r#""requirements":[{"id":"a"}],"relations":[{"from":"a","to":"a","type":"traces"},{"from":"a","to":"a","type":"contains"}]"#,
        r#""direction":"RL","elements":[{"id":"a","classes":["none"],"style":{"fill":"none","stroke":{"thickness":100}}},{"id":"b"}],"relations":[{"from":"a","to":"b","type":"contains"},{"from":"b","to":"a","type":"derives"}]"#,
    ] {
        let src = format!(r#"{{"iteru":1,"kind":"requirement",{body}}}"#).replace(",}", "}");
        let doc = iteru::read(&src, &limits).unwrap_or_else(|e| panic!("{e}: {src}"));
        let scene = iteru::render(&doc, &limits).unwrap();
        let svg = scene.to_svg();
        check_svg_is_harmless(&read_xml(&svg).unwrap()).unwrap();
        assert!(!svg.contains("NaN") && !svg.contains("inf"), "{src}");
        read_png(&scene.to_png(1.0, &limits).unwrap());
    }
}

#[test]
fn c4_diagram_shows_what_was_written() {
    let scene = scene_of(C4);
    let svg = scene.to_svg();
    let xml = read_xml(&svg).unwrap();
    for label in [
        "System Context diagram for Internet Banking System",
        "BankBoundary3",
        "[Enterprise]",
        "[boundary]",
        "<<person>>",
        "<<external person>>",
        "<<external system db>>",
        "<<external system queue>>",
        "Banking System F Queue",
        "The internal Microsoft Exchange",
        "Sends e-mails to",
        "[SMTP]",
    ] {
        assert!(xml.text.contains(label), "the SVG lacks {label:?}");
    }
    let boxes = boxes_of(&scene, Role::Node);
    let frames = boxes_of(&scene, Role::Cluster);
    let mut lines = Vec::new();
    groups(&scene.items, Role::Edge, &mut lines);
    assert_eq!((boxes.len(), frames.len(), lines.len()), (12, 4, 4));
    let at = |name: &str| boxes.iter().find(|(n, _)| n == name).unwrap().1;
    let frame = |name: &str| frames.iter().find(|(n, _)| n == name).unwrap().1;
    // Each thing lies in its boundaries and in no other.
    for (name, inside) in [
        ("customerA", &["b0"][..]),
        ("SystemE", &["b0", "b1"]),
        ("SystemA", &["b0", "b1", "b2"]),
        ("SystemF", &["b0", "b1", "b3"]),
    ] {
        let p = at(name);
        for f in ["b0", "b1", "b2", "b3"] {
            let q = frame(f);
            if inside.contains(&f) {
                assert!(
                    p.x > q.x && p.x + p.w < q.x + q.w && p.y > q.y && p.y + p.h < q.y + q.h,
                    "{name} is not in {f}"
                );
            } else {
                let apart =
                    p.x + p.w <= q.x || q.x + q.w <= p.x || p.y + p.h <= q.y || q.y + q.h <= p.y;
                assert!(apart, "{name} is in {f}");
            }
        }
    }
    for (i, a) in boxes.iter().enumerate() {
        for b in &boxes[i + 1..] {
            let (p, q) = (a.1, b.1);
            let apart =
                p.x + p.w <= q.x || q.x + q.w <= p.x || p.y + p.h <= q.y || q.y + q.h <= p.y;
            assert!(apart, "{} and {} overlap", a.0, b.0);
        }
    }
    // Two heads where a relation leads both ways: the line and the heads.
    assert_eq!(lines[0].items.len(), 3);
    assert_eq!(lines[2].items.len(), 2);

    // The same picture comes from the JSON form.
    let limits = Limits::default();
    let doc = iteru::from_mermaid(C4, &limits).unwrap();
    let json = doc.to_json();
    assert!(json.contains("\"both_ways\": true") && json.contains("\"external\": true"));
    let again = iteru::read(&json, &limits).unwrap();
    assert_eq!(doc, again);
    assert_eq!(iteru::render(&again, &limits).unwrap().to_svg(), svg);
    read_png(&scene.to_png(1.0, &limits).unwrap());

    // In a dynamic diagram the relations are numbered, and one that leads
    // back puts its end above its start.
    let scene = scene_of(
        "C4Dynamic\nSystem(a, \"A\")\nSystem(b, \"B\")\nSystem(c, \"C\")\nRel(a, b, \"asks\")\nRel_U(c, a, \"tells\")\n",
    );
    let xml = read_xml(&scene.to_svg()).unwrap();
    assert!(xml.text.contains("1: asks") && xml.text.contains("2: tells"));
    let boxes = boxes_of(&scene, Role::Node);
    let at = |name: &str| boxes.iter().find(|(n, _)| n == name).unwrap().1;
    assert!(at("c").y > at("a").y + at("a").h);

    // The edges: nothing, bare things, empty frames, all directions.
    for body in [
        "",
        r#""elements":[{"id":"a","type":"person"}],"boundaries":[{"id":"b"}]"#,
        r#""level":"dynamic","elements":[{"id":"a","type":"system"}],"relations":[{"from":"a","to":"a"}]"#,
        r#""level":"deployment","direction":"LR","elements":[{"id":"a","type":"component","shape":"queue","style":{"fill":"none","stroke":{"thickness":100}}}],"boundaries":[{"id":"n","deployment":true,"members":["a"]},{"id":"m","link":"javascript:alert(1)"}],"relations":[{"from":"n","to":"m","both_ways":true,"towards":"back"}]"#,
    ] {
        let src = format!(r#"{{"iteru":1,"kind":"c4",{body}}}"#).replace(",}", "}");
        let doc = iteru::read(&src, &limits).unwrap_or_else(|e| panic!("{e}: {src}"));
        let scene = iteru::render(&doc, &limits).unwrap();
        let svg = scene.to_svg();
        check_svg_is_harmless(&read_xml(&svg).unwrap()).unwrap();
        assert!(!svg.contains("NaN") && !svg.contains("inf"), "{src}");
        read_png(&scene.to_png(1.0, &limits).unwrap());
    }
}

#[test]
fn edges_move_and_bend_one_by_one() {
    let scene = sound(FLOWCHART_MOTION, &["Start", "End"]);
    let mut edges = Vec::new();
    groups(&scene.items, Role::Edge, &mut edges);
    let line = |name: &str| {
        let g = edges
            .iter()
            .find(|g| g.id.as_deref() == Some(name))
            .unwrap();
        let Item::Shape(s) = &g.items[0] else {
            panic!()
        };
        (g.motion, s)
    };
    use iteru::model::Motion;
    assert_eq!(line("e1").0, Some(Motion::Fast));
    assert_eq!(line("e2").0, Some(Motion::Slow));
    assert_eq!(line("e3").0, None);
    assert!(!line("e1").1.stroke.as_ref().unwrap().dash.is_empty());
    assert!(line("e3").1.stroke.as_ref().unwrap().dash.is_empty());
    // Steps are level and upright, a smooth curve is made of curves.
    let curved = |name: &str| format!("{:?}", line(name).1.geom).contains("Cubic");
    assert!(curved("e1") && !curved("e3") && !curved("e4"));
    assert_eq!(scene.to_svg().matches("<animate ").count(), 2);

    let one = |more: &str| scene_of(&format!("flowchart LR\nA e1@--> B\n{more}")).to_svg();
    assert!(!one("e1@{ animation: slow }\ne1@{ animate: false }").contains("<animate"));
    let used = scene_of("usecase\n actor A\n A go@--> B(\"B\")\n go@{ animation: slow }");
    assert!(used.to_svg().contains("<animate "));
    for (more, word) in [
        ("e1@{ animation: warp }", "slow or fast"),
        ("e1@{ animate: 7 }", "true or false"),
        ("e1@{ curve: zigzag }", "not a curve"),
    ] {
        let src = format!("flowchart LR\nA e1@--> B\n{more}");
        let e = iteru::read(&src, &Limits::default())
            .unwrap_err()
            .to_string();
        assert!(e.contains(word) && e.contains("line 3"), "{e}");
    }
}

#[test]
fn zenuml_participants_have_colours_widths_and_icons() {
    let scene = sound(ZENUML_LOOKS, &["Buyer", "Shop", "Other", "order()"]);
    let shop = box_of(&scene, Role::Node, "Shop");
    assert!((shop.w - 220.0).abs() < 0.1);
    let mut nodes = Vec::new();
    groups(&scene.items, Role::Node, &mut nodes);
    let parts = |name: &str| {
        let g = nodes
            .iter()
            .find(|g| g.id.as_deref() == Some(name))
            .unwrap();
        g.items.len()
    };
    assert!(parts("Shop") > parts("Other") && parts("Queue") > parts("Other"));
    let svg = scene.to_svg();
    assert!(svg.contains("#1168bd") && svg.contains("#ffcc00"));
    let bad = iteru::read("zenuml\n@Actor A #12\nA.x", &Limits::default()).unwrap_err();
    assert!(bad.to_string().contains("not a colour"), "{bad}");
}

#[test]
fn tree_views_take_the_styles_of_their_classes() {
    let svg = sound(TREEVIEW_CLASSES, &["main.rs", "legacy.rs", "lib.rs"]).to_svg();
    assert!(svg.contains("#d4f7d4") && svg.contains("#aa0000"), "{svg}");
    // A file may be called like the word that describes a class.
    sound("treeView\n classDef\n classDef old", &["classDef old"]);
}

#[test]
fn c4_elements_stand_where_the_diagram_says() {
    let scene = sound(C4_PLACES, &["Calls", "All day long", "[HTTPS]", "Web shop"]);
    let at = |name: &str| box_of(&scene, Role::Node, name);
    let level = |a: &str, b: &str| {
        let (a, b) = (at(a), at(b));
        assert!((a.center().y - b.center().y).abs() < 1.0);
        assert!(a.right() + 30.0 < b.x);
    };
    level("web", "api");
    level("api", "db");
    level("bank", "buyer");
    assert!(at("q").y > at("api").bottom());

    // Relations that lead in a circle, to a thing itself, to a frame and
    // into another frame: nothing overlaps.
    let odd = sound(
        "C4Context\nSystem(a)\nSystem(b)\nSystem(c)\nBoundary(f, \"F\") {\nSystem(d)\n}\nRel_R(a, b, \"1\")\nRel_R(b, c, \"2\")\nRel_R(c, a, \"3\")\nRel_L(a, a, \"4\")\nRel_R(a, f, \"5\")\nRel_L(a, d, \"6\")",
        &["1", "2", "3", "4", "5", "6"],
    );
    let boxes = boxes_of(&odd, Role::Node);
    for (i, a) in boxes.iter().enumerate() {
        assert!(boxes[..i].iter().all(|b| apart(a.1, b.1)), "{boxes:?}");
    }

    // Rows of a given length, the boundaries under the elements.
    let mut src =
        String::from("C4Context\nBoundary(f, \"F\") {\nSystem(in)\n}\nBoundary(g) {\n}\n");
    for i in 0..5 {
        src.push_str(&format!("System(s{i})\n"));
    }
    src.push_str(
        "Rel(s4, s0, \"x\")\nUpdateLayoutConfig($c4ShapeInRow=\"2\", $c4BoundaryInRow=\"1\")",
    );
    let rows = sound(&src, &["x"]);
    let at = |name: &str| box_of(&rows, Role::Node, name);
    assert!(apart(at("s0"), at("s1")) && (at("s0").y - at("s1").y).abs() < 1.0);
    assert!(at("s2").y > at("s0").bottom() && at("s4").y > at("s2").bottom());
    let frame = |name: &str| box_of(&rows, Role::Cluster, name);
    assert!(frame("f").y > at("s4").bottom() && frame("g").y > frame("f").bottom());
    let (f, inner) = (frame("f"), at("in"));
    assert!(f.x < inner.x && f.right() > inner.right() && f.bottom() > inner.bottom());

    // Texts move by what the offset says.
    let label = |more: &str| {
        let s = scene_of(&format!(
            "C4Context\nSystem(a)\nSystem(b)\nRel(a, b, \"text\")\n{more}"
        ));
        let (text, a) = (
            boxes_of(&s, Role::EdgeLabel)[0].1,
            box_of(&s, Role::Node, "a"),
        );
        (text.x - a.x, text.y - a.y)
    };
    let (plain, moved) = (
        label(""),
        label("UpdateRelStyle(a, b, $offsetX=\"-30\", $offsetY=\"12px\")"),
    );
    assert!((plain.0 - moved.0 - 30.0).abs() < 0.1 && (moved.1 - plain.1 - 12.0).abs() < 0.1);
}

#[test]
fn c4_tags_give_shadows_outlines_and_a_legend() {
    use iteru::scene::Geom;
    let words = [
        "Legend",
        "new in this release",
        "to be switched off",
        "protected zone",
        "asynchronous, later on",
        "[COBOL]",
    ];
    let scene = sound(C4_TAGS, &words);
    let mut nodes = Vec::new();
    groups(&scene.items, Role::Node, &mut nodes);
    // The shapes of an element before its first text.
    let shapes = |name: &str| -> Vec<Geom> {
        let g = nodes.iter().find(|g| g.id.as_deref() == Some(name));
        (g.unwrap().items.iter())
            .map_while(|i| match i {
                Item::Shape(s) => Some(s.geom.clone()),
                _ => None,
            })
            .collect()
    };
    let radius = |g: &Geom| match g {
        Geom::Rect { radius, .. } => *radius,
        _ => -1.0,
    };
    // The shadow lies under the outline and reaches out below it.
    let web = shapes("web");
    assert!(web.len() > 6 && web[..7].iter().all(|g| radius(g) > 10.0));
    assert!(web[0].bounds().unwrap().bottom() > web[6].bounds().unwrap().bottom() + 3.0);
    assert!(web[0].bounds().unwrap().x >= web[6].bounds().unwrap().x);
    assert_eq!(radius(&shapes("api")[0]), 0.0);
    assert_eq!(radius(&shapes("host")[0]), -1.0);
    // The legend is below everything else.
    let mut frames = Vec::new();
    groups(&scene.items, Role::Other, &mut frames);
    let legend = iteru::scene::bounds_of(&frames.last().unwrap().items).unwrap();
    for (name, b) in boxes_of(&scene, Role::Node) {
        assert!(b.bottom() < legend.y, "{name}");
    }
    let has = |src: &str, word: &str| {
        let mut all = Vec::new();
        texts(&scene_of(src).items, &mut all);
        all.iter().filter(|t| t.as_str() == word).count()
    };
    let shop = |more: &str| C4_TAGS.replacen("title Shop", more, 1);
    assert_eq!(has(C4_TAGS, "container"), 0);
    let all = shop("SHOW_LEGEND()");
    for word in ["person", "container", "external system", "boundary"] {
        assert_eq!(has(&all, word), 1, "{word}");
    }
    // What nothing uses is not explained, and nothing is when it is off.
    let unused = "C4Context\nAddSystemTag(\"x\", $legendText=\"ex\")\nSystem(a, \"A\")";
    assert_eq!(has(unused, "Legend"), 0);
    let json = |more: &str| {
        format!(
            r#"{{"iteru":1,"kind":"c4",{more}"classes":{{"x":{{"fill":"red","legend":"ex"}}}},"elements":[{{"id":"a","type":"system","classes":["x"]}},{{"id":"b","type":"system","legend":"own","shape":"octagon","shadow":true}}]}}"#
        )
    };
    assert_eq!(has(&json(""), "ex") + has(&json(""), "own"), 2);
    assert_eq!(has(&json(r#""legend":false,"#), "ex"), 0);
    let german = json(r#""legend":true,"legend_title":"Legende","#);
    assert_eq!(has(&german, "Legende") + has(&german, "system"), 2);

    // Every call puts its arguments where the notation has them.
    let doc = iteru::read(
        "C4Context\nAddPersonTag(\"p\", \"red\", \"white\", \"blue\", \"true\", \"RoundedBoxShape()\", \"user\", \"leg\", \"star\")\nAddRelTag(\"r\", \"red\", \"blue\", DottedLine(), \"globe\", \"TLS\", \"leg\", \"star\", \"4\")\nAddBoundaryTag(\"b\", \"red\", \"white\", \"blue\", \"false\", EightSidedShape(), \"kind\", \"leg\", DashedLine(), \"2\", \"cloud\", \"star\")\nPerson(u, \"U\")\nSystemDb(s, \"S\")\nUpdateElementStyle(u, $shape=EightSidedShape(), $shadowing=\"true\", $legendText=\"me\")\nUpdateElementStyle(s, $shape=EightSidedShape())",
        &Limits::default(),
    )
    .unwrap();
    let v: serde_json::Value = serde_json::from_str(&doc.to_json()).unwrap();
    let c = &v["classes"];
    assert_eq!(c["p"]["shadow"], true);
    assert_eq!(c["p"]["shape"], "rounded");
    assert_eq!(
        (&c["p"]["icon"], &c["p"]["legend"]),
        (&"user".into(), &"leg".into())
    );
    assert_eq!(c["r"]["technology"], "TLS");
    assert_eq!(c["r"]["stroke"]["thickness"], 4.0);
    assert_eq!(
        (&c["b"]["technology"], &c["b"]["legend"]),
        (&"kind".into(), &"leg".into())
    );
    assert_eq!(
        (&c["b"]["icon"], &c["b"]["shadow"]),
        (&"cloud".into(), &false.into())
    );
    for tag in ["p", "r", "b"] {
        assert_eq!(c[tag]["legend_icon"], "star", "{tag}");
    }
    let e = &v["elements"];
    assert_eq!(
        (&e[0]["shape"], &e[0]["legend"]),
        (&"octagon".into(), &"me".into())
    );
    assert_eq!(e[1]["shape"], "db");
}

/// Draws a diagram and checks what holds for every kind: the texts are
/// there, the JSON form gives the same picture, SVG and PNG are sound.
fn sound(src: &str, texts: &[&str]) -> Scene {
    let scene = scene_of(src);
    let svg = scene.to_svg();
    let xml = read_xml(&svg).unwrap();
    for label in texts {
        assert!(xml.text.contains(label), "the SVG lacks {label:?}");
    }
    check_svg_is_harmless(&xml).unwrap();
    assert!(!svg.contains("NaN") && !svg.contains("inf"), "{src}");
    let limits = Limits::default();
    let doc = iteru::read(src, &limits).unwrap();
    let again = iteru::read(&doc.to_json(), &limits).unwrap();
    assert_eq!(doc, again);
    assert_eq!(iteru::render(&again, &limits).unwrap().to_svg(), svg);
    read_png(&scene.to_png(1.0, &limits).unwrap());
    scene
}

fn apart(p: Rect, q: Rect) -> bool {
    p.x + p.w <= q.x || q.x + q.w <= p.x || p.y + p.h <= q.y || q.y + q.h <= p.y
}

/// The box of the thing with a name.
fn box_of(scene: &Scene, role: Role, name: &str) -> Rect {
    boxes_of(scene, role)
        .into_iter()
        .find(|(n, _)| n == name)
        .unwrap_or_else(|| panic!("nothing is named {name}"))
        .1
}

#[test]
fn block_diagram_shows_what_was_written() {
    let scene = sound(
        BLOCK,
        &[
            "Frontend",
            "Backend",
            "Database",
            "both ways",
            "x, down",
            "Stadium",
            "Why?",
            "Flag",
            "A group with a title",
            "asks",
            "answers",
        ],
    );
    let at = |name: &str| box_of(&scene, Role::Node, name);
    // In the order they are written, row by row, in columns of one width.
    let (f, b, d, db) = (at("Frontend"), at("Backend"), at("Disk"), at("Database"));
    assert!(f.x + f.w < b.x && f.y + f.h < d.y);
    assert!((f.w - b.w).abs() < 0.01 && (f.y - b.y).abs() < 0.01);
    assert!((f.x - d.x).abs() < 0.01 && (b.x - db.x).abs() < 0.01);
    // An entry over two columns is twice as wide and the gap between.
    assert!((at("e").w - 2.0 * at("a").w - 8.0).abs() < 0.01);
    let g = box_of(&scene, Role::Cluster, "g");
    for name in ["a", "b", "c", "d", "e", "f", "g2"] {
        let p = at(name);
        assert!(p.x > g.x && p.x + p.w < g.x + g.w && p.y > g.y && p.y + p.h < g.y + g.h);
    }
    let boxes = boxes_of(&scene, Role::Node);
    for (i, a) in boxes.iter().enumerate() {
        for b in &boxes[i + 1..] {
            assert!(apart(a.1, b.1), "{} and {} overlap", a.0, b.0);
        }
    }
    for body in [
        "",
        r#""columns":1000,"blocks":[{"id":"a","span":1000}]"#,
        r#""blocks":[{"type":"space"},{"type":"group"},{"type":"group","id":"g","columns":1,"blocks":[{"id":"a"}]}],"edges":[{"from":"g","to":"g"}]"#,
        r#""columns":2,"blocks":[{"id":"a","type":"arrow","arrows":["up","down","left","right"]},{"id":"b","shape":"fork"}],"edges":[{"from":"a","to":"b"},{"from":"b","to":"a"},{"from":"a","to":"b","line":"invisible"}]"#,
    ] {
        sound(
            &format!(r#"{{"iteru":1,"kind":"block",{body}}}"#).replace(",}", "}"),
            &[],
        );
    }
}

#[test]
fn architecture_diagram_shows_what_was_written() {
    let scene = sound(
        ARCHITECTURE,
        &[
            "Public and private",
            "Public API",
            "Private API",
            "Subnet",
            "Server",
            "Gateway of the",
            "aws api",
            "Monitor",
            "calls",
        ],
    );
    let at = |name: &str| box_of(&scene, Role::Node, name);
    let near = |a: f64, b: f64| (a - b).abs() < 0.01;
    // The sides of the edges say who stands where.
    let (one, two, three) = (at("db1"), at("db2"), at("db3"));
    assert!(near(one.x, two.x) && near(two.x, three.x));
    assert!(one.y + one.h < two.y && two.y + two.h < three.y);
    assert!(at("subnet").x + at("subnet").w < two.x && near(at("subnet").y, two.y));
    assert!(near(at("server").y, at("gateway").y));
    assert!(at("mon").y + at("mon").h < at("gateway").y);
    let (public, private) = (
        box_of(&scene, Role::Cluster, "public_api"),
        box_of(&scene, Role::Cluster, "private_api"),
    );
    let within =
        |p: Rect, q: Rect| p.x > q.x && p.x + p.w < q.x + q.w && p.y > q.y && p.y + p.h < q.y + q.h;
    assert!(within(private, public) && within(one, private) && within(at("server"), public));
    assert!(apart(at("server"), private) && apart(at("gateway"), public));
    let boxes = boxes_of(&scene, Role::Node);
    for (i, a) in boxes.iter().enumerate() {
        for b in &boxes[i + 1..] {
            assert!(apart(a.1, b.1), "{} and {} overlap", a.0, b.0);
        }
    }
    // Two edges that want the same place, rings and sides of all kinds.
    for body in [
        "",
        r#""groups":[{"id":"g"}],"services":[{"id":"a"},{"id":"b","icon":"disk","label":"B"}]"#,
        r#""services":[{"id":"a"},{"id":"b"},{"id":"c"}],"edges":[{"from":"a","to":"b"},{"from":"b","to":"c"},{"from":"c","to":"a"}]"#,
        r#""services":[{"id":"a"},{"id":"b"},{"id":"c"}],"junctions":[{"id":"j"}],"edges":[{"from":"a","to":"b","from_side":"top","to_side":"top"},{"from":"a","to":"c","from_side":"top","to_side":"left"},{"from":"a","to":"j","from_side":"bottom","to_side":"right","arrow_end":"circle"}],"align":[{"axis":"row","members":["c","b"]}]"#,
    ] {
        let scene = sound(
            &format!(r#"{{"iteru":1,"kind":"architecture",{body}}}"#).replace(",}", "}"),
            &[],
        );
        let boxes = boxes_of(&scene, Role::Node);
        for (i, a) in boxes.iter().enumerate() {
            for b in &boxes[i + 1..] {
                assert!(apart(a.1, b.1), "{} and {} overlap: {body}", a.0, b.0);
            }
        }
    }
}

/// Every line of text with its place.
fn words(scene: &Scene) -> Vec<(String, Rect)> {
    fn walk(items: &[Item], out: &mut Vec<(String, Rect)>) {
        for i in items {
            match i {
                Item::Text(t) => {
                    out.push((t.runs.iter().map(|r| r.text.as_str()).collect(), t.bounds()))
                }
                Item::Group(g) => walk(&g.items, out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(&scene.items, &mut out);
    out
}

/// The place of a line of text.
fn word(scene: &Scene, text: &str) -> Rect {
    let all = words(scene);
    let found = all.iter().find(|(t, _)| t == text);
    found.unwrap_or_else(|| panic!("no {text:?} in {all:?}")).1
}

/// No line of text lies on another.
fn words_apart(scene: &Scene) {
    let all = words(scene);
    for (i, a) in all.iter().enumerate() {
        for b in &all[i + 1..] {
            assert!(apart(a.1, b.1), "{:?} and {:?} overlap", a.0, b.0);
        }
    }
}

#[test]
fn tree_view_shows_what_was_written() {
    let names = [
        "my-project/",
        "src/",
        "index.js",
        "a file with spaces.txt",
        "lib/",
        "util.rs",
        "package.json",
        "README.md",
    ];
    let scene = sound(TREEVIEW, &names);
    words_apart(&scene);
    let at: Vec<Rect> = names.iter().map(|n| word(&scene, n)).collect();
    for pair in at.windows(2) {
        assert!(pair[0].y + pair[0].h <= pair[1].y + 0.01);
    }
    // What is below something stands further to the right.
    assert!(at[0].x < at[1].x && at[1].x < at[2].x && at[4].x < at[5].x);
    assert!((at[2].x - at[4].x).abs() < 0.01 && at[6].x < at[2].x);
    // Beside its line.
    let note = word(&scene, "all the code");
    assert!(note.x > at[1].x + at[1].w && (note.center().y - at[1].center().y).abs() < 3.0);
    // The same tree, drawn with lines.
    let drawn = "treeView\n\u{251c}\u{2500}\u{2500} a/\n\u{2502}   \u{2514}\u{2500}\u{2500} b\n\u{2514}\u{2500}\u{2500} c\n";
    let limits = Limits::default();
    let one = iteru::read(drawn, &limits).unwrap();
    let two = iteru::read("treeView\n  a/\n    b\n  c\n", &limits).unwrap();
    assert_eq!(one.diagram, two.diagram);
    sound(r#"{"iteru":1,"kind":"treeview"}"#, &[]);
    sound(
        r#"{"iteru":1,"kind":"treeview","nodes":[{"label":""}]}"#,
        &[],
    );
}

#[test]
fn ishikawa_diagram_shows_what_was_written() {
    let scene = sound(
        ISHIKAWA,
        &[
            "Website is slow",
            "People",
            "Too few developers",
            "Bought in 2012",
            "Fonts",
        ],
    );
    words_apart(&scene);
    // The head is at the right of everything.
    let head = word(&scene, "Website is slow");
    for (t, r) in words(&scene) {
        assert!(t == "Website is slow" || r.x + r.w < head.x, "{t}");
    }
    // The bones lie on both sides of the spine by turns.
    let y = |t: &str| word(&scene, t).center().y - head.center().y;
    assert!(y("People") < 0.0 && y("Machines") > 0.0 && y("Methods") < 0.0);
    assert!(y("Budget was cut") < 0.0 && y("Bought in 2012") > 0.0);
    sound(r#"{"iteru":1,"kind":"ishikawa"}"#, &[]);
    sound("ishikawa\nalone", &["alone"]);
}

#[test]
fn venn_diagram_shows_what_was_written() {
    let scene = sound(
        VENN,
        &[
            "Team overlap",
            "Frontend",
            "React",
            "Design Systems",
            "Backend",
            "API",
            "Operations",
            "Shared",
            "OpenAPI",
            "Innovation",
        ],
    );
    words_apart(&scene);
    let ring = |n: &str| box_of(&scene, Role::Node, n);
    let (a, b, c) = (ring("A"), ring("B"), ring("C"));
    // The areas are as the sizes say.
    let area = |r: Rect| r.w * r.h;
    assert!((area(a) / area(b) - 20.0 / 12.0).abs() < 0.01);
    assert!((area(a) / area(c) - 2.0).abs() < 0.01);
    let within = |r: Rect, text: &str| {
        let t = word(&scene, text);
        [
            (t.x, t.y),
            (t.x + t.w, t.y),
            (t.x, t.y + t.h),
            (t.x + t.w, t.y + t.h),
        ]
        .iter()
        .all(|(x, y)| (r.center().x - x).hypot(r.center().y - y) < r.w / 2.0)
    };
    for (text, inside) in [
        ("Frontend", [true, false, false]),
        ("Backend", [false, true, false]),
        ("Operations", [false, false, true]),
        ("Shared", [true, true, false]),
        ("Innovation", [true, true, true]),
    ] {
        assert_eq!(
            [within(a, text), within(b, text), within(c, text)],
            inside,
            "{text}"
        );
    }
    sound(r#"{"iteru":1,"kind":"venn"}"#, &[]);
    sound("venn\nset A", &["A"]);
    sound(
        "venn\nset A:0.000001\nset B:1000000000\nunion A,B[x]",
        &["x"],
    );
}

#[test]
fn cynefin_diagram_shows_what_was_written() {
    let scene = sound(
        CYNEFIN,
        &[
            "Incident Response",
            "Investigate root cause",
            "Analyze performance data",
            "Restart service",
            "Crisis management",
            "Unknown failure mode",
            "+1 more",
            "Pattern identified",
            "sorted",
        ],
    );
    words_apart(&scene);
    let mid = word(&scene, "Confusion").center().x;
    let side = |t: &str| word(&scene, t).center().x < mid;
    assert!(side("Investigate root cause") && side("Page on-call immediately"));
    assert!(!side("Expert review needed") && !side("Apply known fix"));
    let y = |t: &str| word(&scene, t).center().y;
    assert!(y("Market research") < y("Confusion") && y("Confusion") < y("Crisis management"));
    // Texts of arrows keep clear of the entries and of the middle.
    let entries = boxes_of(&scene, Role::Node);
    for t in [
        "Pattern identified",
        "Complacency",
        "Stabilized",
        "Best practice codified",
    ] {
        let r = word(&scene, t);
        for (_, b) in &entries {
            assert!(apart(r, *b), "{t}");
        }
        assert!(apart(r, box_of(&scene, Role::Cluster, "confusion")), "{t}");
    }
    sound(r#"{"iteru":1,"kind":"cynefin"}"#, &["Complex", "Clear"]);
    // The same picture every time, though the lines look drawn by hand.
    assert_eq!(scene_of(CYNEFIN).to_svg(), scene_of(CYNEFIN).to_svg());
}

#[test]
fn event_model_shows_what_was_written() {
    let scene = sound(
        EVENTMODELING,
        &[
            "Adding something to the cart",
            "CartUI",
            "AddItem",
            "avatar_john",
            "price: number",
            "count: number",
            "External",
            "InventoryProcessor",
            "UI / Automation",
            "Events",
        ],
    );
    words_apart(&scene);
    let boxes = boxes_of(&scene, Role::Node);
    assert_eq!(boxes.len(), 10);
    // Time runs to the right, and nothing lies on anything.
    for (i, a) in boxes.iter().enumerate() {
        for b in &boxes[i + 1..] {
            assert!(apart(a.1, b.1), "{} and {} overlap", a.0, b.0);
            assert!(a.1.center().x < b.1.center().x);
        }
    }
    let y = |n: &str| box_of(&scene, Role::Node, n).center().y;
    assert!((y("01") - y("07")).abs() < 0.01 && y("01") < y("02") && y("02") < y("03"));
    assert!(y("03") < y("06"), "namespaces have lanes of their own");
    let mut edges = Vec::new();
    groups(&scene.items, Role::Edge, &mut edges);
    let edges: Vec<&str> = edges.iter().filter_map(|g| g.id.as_deref()).collect();
    assert_eq!(
        edges,
        [
            "01-02", "02-03", "03-04", "04-05", "06-07", "07-08", "08-09", "03-10", "09-10"
        ]
    );
    sound(r#"{"iteru":1,"kind":"eventmodeling"}"#, &[]);
}

#[test]
fn wardley_map_shows_what_was_written() {
    let scene = sound(
        WARDLEY,
        &[
            "Software Platform Strategy",
            "Customer",
            "Mobile App",
            "Cloud Platform",
            "tokens",
            "keeps",
            "File System",
            "NoSQL",
            "Cloud Native",
            "Legacy Data",
            "User touchpoints",
            "Build mobile-first",
            "Genesis",
            "Accepted",
            "Evolution",
            "Value chain",
        ],
    );
    words_apart(&scene);
    // Places are as given: 1100 wide and 800 high.
    let mut found = Vec::new();
    groups(&scene.items, Role::Node, &mut found);
    let at = |n: &str| {
        let g = found.iter().find(|g| g.id.as_deref() == Some(n)).unwrap();
        let last = g.items.iter().rev().find_map(|i| match i {
            Item::Shape(s) => s.geom.bounds().filter(|r| (r.w - r.h).abs() < 0.01),
            _ => None,
        });
        last.unwrap().center()
    };
    let (web, cloud, sql) = (at("Web App"), at("Cloud Platform"), at("SQL DB"));
    assert!((cloud.x - web.x - 0.15 * 1100.0).abs() < 0.1);
    assert!((cloud.y - web.y - 0.45 * 800.0).abs() < 0.1);
    assert!((sql.x - at("Storage").x).abs() < 0.1 && sql.y > at("Storage").y);
    sound(r#"{"iteru":1,"kind":"wardley"}"#, &["Genesis", "Commodity"]);
    sound(
        "wardley\ncomponent A [0.5, 0.5]\ncomponent B [0.5, 0.5]\nA -> B\nevolve A 0.5\nA -.- (0.5, 0.5)",
        &["A", "B"],
    );
}

#[test]
fn railroad_diagram_shows_what_was_written() {
    let scene = sound(
        RAILROAD,
        &[
            "Numbers and lists",
            "sign",
            "identifier",
            "digit",
            "end of line",
            "but not",
            "3 times",
            "DISTINCT",
            "LIMIT",
            "condition",
        ],
    );
    words_apart(&scene);
    let boxes = boxes_of(&scene, Role::Node);
    for (i, a) in boxes.iter().enumerate() {
        for b in &boxes[i + 1..] {
            assert!(apart(a.1, b.1), "{:?} and {:?} overlap", a.1, b.1);
        }
    }
    // The long rule goes on in another row.
    assert!(word(&scene, "LIMIT").y > word(&scene, "SELECT").y + 50.0);
    assert!(scene.width < 1000.0);
    // Four ways to write the same.
    let limits = Limits::default();
    let one = iteru::read("railroad-ebnf\na = \"x\" ( b | c )* d? ;", &limits).unwrap();
    for other in [
        "railroad-abnf\na = \"x\" *( b / c ) [ d ] ;",
        "railroad-peg\na <- \"x\" ( b / c )* d? ;",
        "railroad\na = sequence(terminal(\"x\"), zeroOrMore(choice(nonterminal(\"b\"), nonterminal(\"c\"))), optional(nonterminal(\"d\"))) ;",
    ] {
        assert_eq!(
            iteru::read(other, &limits).unwrap().diagram,
            one.diagram,
            "{other}"
        );
    }
    sound(
        r#"{"iteru":1,"kind":"railroad","rules":[{"name":"a"}]}"#,
        &["a"],
    );
}

#[test]
fn swimlanes_lie_side_by_side() {
    for (src, level) in [
        (SWIMLANE.to_string(), false),
        (SWIMLANE.replace("\nswimlane\n", "\nswimlane LR\n"), true),
        (SWIMLANE.replace("\nswimlane\n", "\nswimlane BT\n"), false),
    ] {
        let scene = sound(
            &src,
            &[
                "An order on its way",
                "Sales team",
                "Nothing to do",
                "Packs",
            ],
        );
        let lane = |n: &str| box_of(&scene, Role::Cluster, n);
        let lanes = ["customer", "sales", "idle", "ware"].map(lane);
        // One after another without a gap, all of the same length.
        for pair in lanes.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if level {
                assert!((a.y + a.h - b.y).abs() < 0.01 && (a.x - b.x).abs() < 0.01);
                assert!((a.w - b.w).abs() < 0.01);
            } else {
                assert!((a.x + a.w - b.x).abs() < 0.01 && (a.y - b.y).abs() < 0.01);
                assert!((a.h - b.h).abs() < 0.01);
            }
        }
        let within = |p: Rect, q: Rect| {
            p.x > q.x && p.x + p.w < q.x + q.w && p.y > q.y && p.y + p.h < q.y + q.h
        };
        for (node, at) in [
            ("start", 0),
            ("pay", 0),
            ("done", 0),
            ("check", 1),
            ("pack", 3),
            ("ship", 3),
        ] {
            let r = box_of(&scene, Role::Node, node);
            for (i, l) in lanes.iter().enumerate() {
                assert_eq!(within(r, *l), i == at, "{node}");
            }
        }
        assert!(within(lane("inner"), lanes[3]));
    }
    // A node stays in the first lane that names it; a lane that loses all
    // its nodes this way goes, one that was empty stays.
    let limits = Limits::default();
    let doc = iteru::read(
        "swimlane\nsubgraph a\n x\nend\nsubgraph b\n x\nend\nsubgraph c\nend\nsubgraph d\n x\nend\ny --> d",
        &limits,
    )
    .unwrap();
    let iteru::model::Diagram::Swimlane(d) = &doc.diagram else {
        panic!("not a swimlane diagram");
    };
    let ids: Vec<&str> = d.subgraphs.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["a", "c", "d"]);
    sound("swimlane RL\nsubgraph a\nend", &["a"]);
    sound("swimlane\na --> b", &["a", "b"]);
}

#[test]
fn every_shape_holds_its_text_and_its_edges() {
    let silent = [
        "sm-circ",
        "fr-circ",
        "f-circ",
        "fork",
        "hourglass",
        "bolt",
        "cross-circ",
    ];
    for name in iteru::model::NodeShape::NAMES {
        for label in [
            "Hi",
            "A much longer text that goes on",
            "one<br/>two<br/>three",
        ] {
            let src = format!(
                "flowchart LR\n a[x] --> n@{{ shape: {name}, label: \"{label}\" }} --> b[x]\n c[x] --> n"
            );
            let scene = sound(&src, &[]);
            let node = {
                let mut all = Vec::new();
                groups(&scene.items, Role::Node, &mut all);
                all.into_iter()
                    .find(|g| g.id.as_deref() == Some("n"))
                    .unwrap()
            };
            let mut outline: Option<Rect> = None;
            let mut texts = Vec::new();
            for i in &node.items {
                match i {
                    Item::Text(t) => texts.push(t.bounds()),
                    Item::Shape(s) => {
                        let b = s.geom.bounds().unwrap();
                        outline = Some(outline.map_or(b, |o| o.union(&b)));
                    }
                    Item::Group(_) => {}
                }
            }
            assert_eq!(texts.is_empty(), silent.contains(name), "{name}");
            let Some(o) = outline else {
                assert_eq!(*name, "text");
                continue;
            };
            for t in texts {
                assert!(
                    t.y >= o.y && t.y + t.h <= o.y + o.h,
                    "{name}: {t:?} in {o:?}"
                );
                // A brace stands at one side only.
                if !name.starts_with("brace") {
                    assert!(
                        t.x >= o.x && t.x + t.w <= o.x + o.w,
                        "{name}: {t:?} in {o:?}"
                    );
                }
            }
            // Every edge has its line and its arrowhead.
            let mut edges = Vec::new();
            groups(&scene.items, Role::Edge, &mut edges);
            assert_eq!(edges.len(), 3, "{name}");
            for e in edges {
                let tip = iteru::scene::bounds_of(&e.items).unwrap();
                let into = e.to.as_deref() == Some("n");
                if into && !name.starts_with("brace") {
                    // The line ends near the outline, not inside of it.
                    assert!(tip.x + tip.w <= o.x + o.w * 0.5, "{name}: {tip:?} in {o:?}");
                }
            }
        }
    }
}

#[test]
fn agent_flow_shows_what_was_written() {
    let scene = sound(
        AGENTFLOW,
        &[
            "Answering a bug report",
            "Bug report",
            "Style guide",
            "Repair",
            "Checks",
            "GitHub API",
        ],
    );
    let within =
        |p: Rect, q: Rect| p.x > q.x && p.x + p.w < q.x + q.w && p.y > q.y && p.y + p.h < q.y + q.h;
    let part = |n: &str| box_of(&scene, Role::Cluster, n);
    let node = |n: &str| box_of(&scene, Role::Node, n);
    assert!(within(part("checks"), part("repair")) && within(node("lint"), part("checks")));
    // What is global is in no part, though one names it.
    assert!(apart(node("manual"), part("repair")));
    let mut nodes = Vec::new();
    groups(&scene.items, Role::Node, &mut nodes);
    let read = nodes
        .iter()
        .find(|g| g.id.as_deref() == Some("read"))
        .unwrap();
    assert_eq!(read.tooltip.as_deref(), Some("Finds the place"));
    // Folded, a part is one box, and the edges to what is in it end there.
    let src = AGENTFLOW.replace(
        "  connector",
        "  checks@{ view: \"collapsed\" }\n  research@{ view: collapsed }\n  connector",
    );
    let scene = sound(&src, &["Checks", "Research"]);
    let names = |role: Role| -> Vec<String> {
        boxes_of(&scene, role).into_iter().map(|(n, _)| n).collect()
    };
    let nodes = names(Role::Node);
    for gone in ["read", "search", "test", "lint"] {
        assert!(!nodes.iter().any(|n| n == gone), "{gone}");
    }
    assert!(nodes.iter().any(|n| n == "checks") && names(Role::Cluster) == ["repair"]);
    let mut edges = Vec::new();
    groups(&scene.items, Role::Edge, &mut edges);
    let has = |a: &str, b: &str| {
        edges
            .iter()
            .any(|e| e.from.as_deref() == Some(a) && e.to.as_deref() == Some(b))
    };
    assert!(has("report", "research") && has("research", "write"));
    assert!(has("write", "checks") && has("checks", "good") && has("research", "github"));
    assert_eq!(edges.len(), 9);
    // A folded part in a folded part.
    let src = "agentflow\nflow a\nflow b\nx --> y\nend\nend\nx --> z\na@{ view: collapsed }\nb@{ view: collapsed }";
    let scene = sound(src, &["a", "z"]);
    assert_eq!(boxes_of(&scene, Role::Node).len(), 2);
}

#[test]
fn zenuml_gives_a_sequence_diagram() {
    let scene = sound(
        ZENUML,
        &[
            "Ordering a book",
            "Customer",
            "Back office",
            "order: Order",
            "Is it there?",
            "[else]",
            "sold out",
        ],
    );
    // The frame of the choice holds the box that is made in it.
    let frames = boxes_of(&scene, Role::Cluster);
    let widest = frames.iter().map(|f| f.1.x + f.1.w).fold(0.0, f64::max);
    let made = box_of(&scene, Role::Node, "order");
    assert!(made.x + made.w < widest, "{made:?} {widest}");
    // The same as a sequence diagram gives the same picture.
    let limits = Limits::default();
    let a = scene_of("zenuml\nA->B.ask() { return 1 }\nB->A: later");
    let b = scene_of(
        "sequenceDiagram\nparticipant A\nparticipant B\nA->>+B: ask()\nB--)-A: 1\nB-)A: later",
    );
    assert_eq!(a.to_svg(), b.to_svg());
    assert!(a.to_png(1.0, &limits).is_ok());
}

#[test]
fn data_shows_what_was_written() {
    let scene = sound(
        DATA,
        &[
            "The settings of a shop",
            "database",
            "5432",
            "regions[0]",
            "25.5",
            "null",
            "{}",
            "[]",
            "\"\"",
        ],
    );
    let boxes = boxes_of(&scene, Role::Node);
    let names: Vec<&str> = boxes.iter().map(|(n, _)| n.as_str()).collect();
    // One card for each list and object, in the order of the text; what is
    // collapsed has none.
    assert_eq!(
        names,
        [
            "$",
            "database",
            "database.pool",
            "retry",
            "retry.waits",
            "regions",
            "regions[0]",
            "regions[0].zones"
        ]
    );
    for (i, (a, p)) in boxes.iter().enumerate() {
        for (b, q) in &boxes[i + 1..] {
            assert!(apart(*p, *q), "{a} {b}");
        }
    }
    let mut edges = Vec::new();
    groups(&scene.items, Role::Edge, &mut edges);
    assert_eq!(edges.len(), boxes.len() - 1);
    // The same data as YAML gives the same picture, but for the path.
    let yaml = "yaml\nb: {z: 1, a: [x, true]}\na:\n  - k: 1.5\n  - ~";
    let json = "json\n{\"b\":{\"z\":1,\"a\":[\"x\",true]},\"a\":[{\"k\":1.5},null]}";
    assert_eq!(scene_of(yaml).to_svg(), scene_of(json).to_svg());
    // All directions keep the cards apart and start at the data.
    for (dir, first) in [("LR", 0), ("RL", 1), ("TB", 2), ("BT", 3)] {
        let scene = scene_of(&DATA.replace("direction LR", &format!("direction {dir}")));
        let boxes = boxes_of(&scene, Role::Node);
        for (i, (a, p)) in boxes.iter().enumerate() {
            for (b, q) in &boxes[i + 1..] {
                assert!(apart(*p, *q), "{dir} {a} {b}");
            }
        }
        let (root, next) = (boxes[0].1, boxes[1].1);
        assert!(match first {
            0 => root.x + root.w < next.x,
            1 => next.x + next.w < root.x,
            2 => root.y + root.h < next.y,
            _ => next.y + next.h < root.y,
        });
    }
}

#[test]
fn data_folds_to_a_depth() {
    let names = |src: &str| -> Vec<String> {
        boxes_of(&scene_of(src), Role::Node)
            .into_iter()
            .map(|b| b.0)
            .collect()
    };
    let body = "{\"a\":{\"b\":{\"c\":{\"d\":1}}},\"e f\":[[2]]}";
    let deep = |config: &str, lines: &str| names(&format!("{config}json\n{lines}{body}"));
    assert_eq!(
        deep("", ""),
        ["$", "a", "a.b", "a.b.c", "[\"e f\"]", "[\"e f\"][0]"]
    );
    let two = "---\nconfig:\n  json:\n    collapseDepth: 2\n---\n";
    assert_eq!(deep(two, ""), ["$", "a", "[\"e f\"]"]);
    assert_eq!(
        deep(two, "a.b@{ view: expanded }\n"),
        ["$", "a", "a.b", "[\"e f\"]"]
    );
    assert_eq!(deep("", "$@{ view: collapsed }\n"), ["$"]);
    assert_eq!(names("json\n\"only\""), ["$"]);
    assert_eq!(names("yaml\n[]"), ["$"]);
}

#[test]
fn data_keeps_the_order_of_its_keys_in_json() {
    let text = r#"{"iteru":1,"kind":"data","data":{"z":1,"b":{"y":0,"a":2},"c":[]}}"#;
    let doc = iteru::from_json(text, &Limits::default()).unwrap();
    let out = doc.to_json();
    let at = |k: &str| out.find(k).unwrap();
    assert!(at("\"z\"") < at("\"b\"") && at("\"y\"") < at("\"a\"") && at("\"a\"") < at("\"c\""));
}

#[test]
fn use_cases_show_what_was_written() {
    let scene = sound(
        USECASE,
        &[
            "Admin",
            "Payment service",
            "Give money back",
            "Other system",
            "starts",
            "«include»",
            "address.city",
            "Ulm",
            "items[1].name",
        ],
    );
    let within =
        |p: Rect, q: Rect| p.x > q.x && p.x + p.w < q.x + q.w && p.y > q.y && p.y + p.h < q.y + q.h;
    let frame = box_of(&scene, Role::Cluster, "pay");
    for inner in ["Refund", "Check", "Log"] {
        assert!(within(box_of(&scene, Role::Node, inner), frame), "{inner}");
    }
    let nodes = boxes_of(&scene, Role::Node);
    assert_eq!(nodes.len(), 8);
    for (i, (a, p)) in nodes.iter().enumerate() {
        for (b, q) in &nodes[i + 1..] {
            assert!(apart(*p, *q), "{a} {b}");
        }
    }
    let mut edges = Vec::new();
    groups(&scene.items, Role::Edge, &mut edges);
    assert_eq!(edges.len(), 7);
    assert!(edges.iter().any(|e| e.id.as_deref() == Some("opens")));
    // Every way to draw an actor, and the palette for each thing.
    let src = "---\nconfig:\n  usecase:\n    colorScheme: rotate\n---\nusecase\nactor A\nactor B@{ type: hollow }\nactor C@{ type: awesome } <<Boss>>\nactor D@{ icon: \"cloud\" }\nU(\"X\")\nV[Y]\nnote for A \"A note\"\nB --|> A\nU --|> V";
    let scene = sound(src, &["«Boss»", "A note", "X", "Y"]);
    assert_eq!(boxes_of(&scene, Role::Node).len(), 6);
}

#[test]
fn frames_run_in_their_own_direction() {
    let scene = sound(
        "flowchart TB\n s --> g\n subgraph g [Pipe]\n direction LR\n a -->|on| b\n subgraph h\n direction BT\n p --> q\n end\n b --> h\n end\n g --> e",
        &["Pipe", "on"],
    );
    let node = |n| box_of(&scene, Role::Node, n);
    let (g, h) = (
        box_of(&scene, Role::Cluster, "g"),
        box_of(&scene, Role::Cluster, "h"),
    );
    assert!(node("a").x + node("a").w < node("b").x);
    assert!(node("b").x + node("b").w < h.x);
    assert!(node("q").y + node("q").h < node("p").y);
    assert!(node("s").y < g.y && g.y + g.h < node("e").y);
    assert!(h.x > g.x && h.x + h.w < g.x + g.w && h.y > g.y && h.y + h.h < g.y + g.h);

    // The same with an edge that leaves the frame: the diagram decides.
    let scene = scene_of("flowchart TB\n subgraph g\n direction LR\n a --> b\n end\n b --> e");
    let node = |n| box_of(&scene, Role::Node, n);
    assert!(node("a").y + node("a").h < node("b").y);

    let scene = sound(
        "stateDiagram-v2\n state A {\n direction LR\n x --> y\n x --> x : more\n note right of x : Told\n }\n A --> B\n note left of A : Frame",
        &["more", "Told", "Frame"],
    );
    let node = |n| box_of(&scene, Role::Node, n);
    assert!(node("x").x + node("x").w < node("y").x);
    assert!(node("B").y > node("y").y + node("y").h);
    let notes = boxes_of(&scene, Role::Note);
    assert_eq!(notes.len(), 2);
}

#[test]
fn half_heads_and_circles_on_lifelines() {
    let src = "sequenceDiagram\n link A: Board @ https://example.org/a\n links B: {\"One\": \"https://example.org/1\", \"Two\": \"https://example.org/2\"}\n A-|\\B: top\n A--|/B: bottom\n A/|-B: back\n A-\\\\B: stick\n A//--B: stick back\n A()->>+()B: round\n B-->>-()A: home\n C/->>A: slash";
    let scene = sound(src, &["top", "bottom", "round", "C/"]);
    let doc = iteru::read(src, &Limits::default()).unwrap().to_json();
    for part in [
        "\"half-top\"",
        "\"half-bottom\"",
        "\"stick-top\"",
        "\"from_center\": true",
        "\"to_center\": true",
        "\"reversed\": true",
        "\"label\": \"Two\"",
    ] {
        let found = doc
            .replace("\":", "\": ")
            .replace(":  ", ": ")
            .contains(part);
        assert!(found, "{part} {doc}");
    }
    // A menu of one entry is the link of the participant; one of two is not.
    let mut nodes = Vec::new();
    groups(&scene.items, Role::Node, &mut nodes);
    let link = |id: &str| {
        let n = nodes.iter().find(|g| g.id.as_deref() == Some(id)).unwrap();
        n.link.clone()
    };
    assert_eq!(link("A").as_deref(), Some("https://example.org/a"));
    assert_eq!(link("B"), None);
    let wrong = iteru::read("sequenceDiagram\n link A: no link", &Limits::default());
    assert!(
        wrong
            .unwrap_err()
            .to_string()
            .contains("cannot read this link")
    );
}

#[cfg(feature = "word-breaks")]
#[test]
fn thai_lines_end_where_a_word_ends() {
    let scene = scene_of(
        "flowchart LR\n a[การจัดการเอกสารภาษาไทยในระบบคอมพิวเตอร์ต้องตัดคำให้ถูกต้อง] --> b[ภาษาไทย]\n",
    );
    let mut found = Vec::new();
    texts(&scene.items, &mut found);
    assert!(found.len() > 2, "{found:?}");
    assert_eq!(found.last().unwrap(), "ภาษาไทย");
    let words = [
        "การ",
        "จัดการ",
        "เอกสาร",
        "ภาษา",
        "ไทย",
        "ใน",
        "ระบบ",
        "คอมพิวเตอร์",
        "ต้อง",
        "ตัด",
        "คำ",
        "ให้",
        "ถูก",
        "ถูกต้อง",
    ];
    for line in &found {
        assert!(words.iter().any(|w| line.starts_with(w)), "{line}");
        assert!(words.iter().any(|w| line.ends_with(w)), "{line}");
    }
}
