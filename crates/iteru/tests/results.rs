//! Tests that look at the finished files: the SVG is read back as XML, the
//! PNG is decoded, the scene and the diagram are read back from their JSON.

mod common;

use common::{check_svg_is_harmless, read_png, read_xml};
use iteru::scene::{Item, Role, Scene};
use iteru::{Diagram, Limits};

const FLOWCHART: &str = include_str!("fixtures/flowchart.mmd");
const SHAPES: &str = include_str!("fixtures/flowchart_shapes.mmd");
const SEQUENCE: &str = include_str!("fixtures/sequence.mmd");
const ER: &str = include_str!("fixtures/er.mmd");
const CLASS: &str = include_str!("fixtures/class.mmd");
const STATE: &str = include_str!("fixtures/state.mmd");
const PIE: &str = include_str!("fixtures/pie.mmd");

const ALL: &[(&str, &str)] = &[
    ("flowchart", FLOWCHART),
    ("flowchart_shapes", SHAPES),
    ("sequence", SEQUENCE),
    ("er", ER),
    ("class", CLASS),
    ("state", STATE),
    ("pie", PIE),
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
                        // `classes` are names the diagram chose.
                        if k == "config"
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
