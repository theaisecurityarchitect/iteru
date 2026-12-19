//! Tests that lines, texts, nodes and notes keep to their places, with the
//! inputs a review found.

mod common;

use common::read_png;
use iteru::geom::{Point, Rect};
use iteru::picture::Picture;
use iteru::scene::{Geom, Item, Role, Seg};
use iteru::{Limits, Scene};

fn scene_of(src: &str) -> Scene {
    let limits = Limits::default();
    let doc = iteru::read(src, &limits).unwrap_or_else(|e| panic!("{e}\n{src}"));
    iteru::render(&doc, &limits).unwrap_or_else(|e| panic!("{e}\n{src}"))
}

/// The line of an edge as many short pieces.
fn line_of(item: &Item) -> Vec<Point> {
    let Item::Group(g) = item else {
        return Vec::new();
    };
    let Some(Item::Shape(s)) = g.items.first() else {
        return Vec::new();
    };
    let mut out: Vec<Point> = Vec::new();
    match &s.geom {
        Geom::Line { from, to } => out.extend([*from, *to]),
        Geom::Path { segments } => {
            for seg in segments {
                let from = out.last().copied().unwrap_or_default();
                match seg {
                    Seg::Move(p) | Seg::Line(p) => out.push(*p),
                    Seg::Quad(a, p) => out.extend((1..=16).map(|k| {
                        let t = f64::from(k) / 16.0;
                        from.lerp(*a, t).lerp(a.lerp(*p, t), t)
                    })),
                    Seg::Cubic(a, b, p) => out.extend((1..=16).map(|k| {
                        let t = f64::from(k) / 16.0;
                        let (u, v, w) = (from.lerp(*a, t), a.lerp(*b, t), b.lerp(*p, t));
                        u.lerp(v, t).lerp(v.lerp(w, t), t)
                    })),
                    Seg::Close => {}
                }
            }
        }
        _ => {}
    }
    out
}

struct Parts {
    /// Nodes and notes with their names.
    boxes: Vec<(String, Rect)>,
    notes: Vec<Rect>,
    /// Lines and texts on them, with the names of both ends.
    lines: Vec<([String; 2], Vec<Point>)>,
    texts: Vec<Rect>,
}

fn parts(scene: &Scene) -> Parts {
    let mut out = Parts {
        boxes: Vec::new(),
        notes: Vec::new(),
        lines: Vec::new(),
        texts: Vec::new(),
    };
    for item in &scene.items {
        let Item::Group(g) = item else { continue };
        let name = |n: &Option<String>| n.clone().unwrap_or_default();
        match g.role {
            Role::Node => out.boxes.push((name(&g.id), item.bounds().unwrap())),
            // The box is the second shape of a note, after its tie.
            Role::Note => {
                let shapes = g.items.iter().filter_map(|i| match i {
                    Item::Shape(s) if matches!(s.geom, Geom::Rect { .. }) => i.bounds(),
                    _ => None,
                });
                out.notes.extend(shapes);
            }
            Role::Edge => out
                .lines
                .push(([name(&g.from), name(&g.to)], line_of(item))),
            Role::EdgeLabel => out.texts.extend(g.items.iter().filter_map(|i| match i {
                Item::Text(_) => i.bounds(),
                _ => None,
            })),
            _ => {}
        }
    }
    out
}

fn through(line: &[Point], r: &Rect) -> bool {
    line.windows(2).any(|w| {
        (0..=60).any(|k| {
            let p = w[0].lerp(w[1], f64::from(k) / 60.0);
            p.x > r.x + 1.0 && p.x < r.right() - 1.0 && p.y > r.y + 1.0 && p.y < r.bottom() - 1.0
        })
    })
}

fn meet(a: &Rect, b: &Rect) -> bool {
    a.x + 0.5 < b.right()
        && b.x + 0.5 < a.right()
        && a.y + 0.5 < b.bottom()
        && b.y + 0.5 < a.bottom()
}

/// No line runs through a node or note that is not its own, and nothing lies
/// on anything else.
fn check(src: &str) -> Parts {
    let p = parts(&scene_of(src));
    for (ends, line) in &p.lines {
        for (name, r) in &p.boxes {
            let own = ends.contains(name);
            assert!(
                own || !through(line, r),
                "{ends:?} runs through {name}\n{src}"
            );
        }
        for r in &p.notes {
            assert!(!through(line, r), "{ends:?} runs through a note\n{src}");
        }
    }
    let all = p.boxes.iter().map(|b| b.1).chain(p.notes.iter().copied());
    let all: Vec<Rect> = all.chain(p.texts.iter().copied()).collect();
    for (i, a) in all.iter().enumerate() {
        for b in &all[i + 1..] {
            assert!(!meet(a, b), "{a:?} lies on {b:?}\n{src}");
        }
    }
    p
}

const GRID: &str = "---\nconfig: {\"layout\":\"grid\"}\n---\n";
const COLUMN: &str = "---\nconfig: {\"layout\":\"grid\",\"grid\":{\"columns\":1}}\n---\n";

#[test]
fn lines_on_a_grid_go_around_nodes_also_below_wide_titles() {
    check(&format!(
        "{COLUMN}flowchart TB\na\nb\nsubgraph G[longer title]\nc[yes]\nend\na --> c"
    ));
    check(&format!(
        "{GRID}classDiagram\nnamespace N0 {{\nclass C1\n}}\nnamespace N1 {{\nclass C5\n}}\nnamespace N2 {{\nclass C4\n}}\nC2 --> C0 : a\nC4 <|-- C1\nC1 *-- C1 : no\nC3 ..> C1"
    ));
}

#[test]
fn notes_of_states_with_parts_stand_beside_them_on_a_grid() {
    let p = check(&format!(
        "{GRID}stateDiagram-v2\ndirection LR\nstate F {{\nf1 --> f2\n}}\na --> b : go\nb --> b : again\na --> F\nnote left of F : left F\nnote right of f1 : right f1"
    ));
    let at = |name: &str| p.boxes.iter().find(|b| b.0 == name).unwrap().1;
    let (left, right) = (p.notes[0], p.notes[1]);
    let (left, right) = if left.x < right.x {
        (left, right)
    } else {
        (right, left)
    };
    assert!(left.right() < at("f1").x && left.center().y > at("f1").y - 60.0);
    assert!(right.x > at("f1").right() && right.right() < at("f2").x);
}

#[test]
fn several_texts_between_two_nodes_can_all_be_read() {
    check(&format!(
        "{GRID}flowchart LR\na -->|one label| b\na -->|two label| b"
    ));
    check(&format!(
        "{COLUMN}flowchart LR\na -->|one label| b\na -->|two label| b\nb -->|three label| a"
    ));
    check(&format!(
        "{COLUMN}classDiagram\nA \"1\" --> \"1\" B : a longer label"
    ));
}

#[test]
fn texts_and_loops_of_block_diagrams_leave_the_blocks_free() {
    let p = check("block\n  columns 2\n  a[\"A\"] b[\"B\"]\n  a -- \"a longer label here\" --> b");
    // The line is seen on both sides of its text.
    let (line, text) = (&p.lines[0].1, &p.texts[0]);
    assert!(line[0].x + 8.0 < text.x && text.right() + 8.0 < line[line.len() - 1].x);
    check("block\n  columns 2\n  a[\"A\"] b[\"B\"]\n  a --> a\n  a -- \"again\" --> a");
    check("block\ncolumns 4\nn0[\"no\"]:2\nn2[\"x\"]:2\nn1 --> n2\nn1 --> n2");
    // A padding nobody can read does not count as given.
    for padding in ["null", "{}", "\"wide\""] {
        check(&format!(
            "---\nconfig: {{\"block\": {{\"padding\": {padding}}}}}\n---\nblock\ncolumns 3\na b c\na --> c"
        ));
    }
}

#[test]
fn many_lines_from_a_block_to_itself_leave_the_next_block_free() {
    for loops in [1, 4, 5, 9, 20] {
        check(&format!(
            "block-beta\n columns 2\n a b\n{} a --> b\n",
            " a -- \"loop\" --> a\n".repeat(loops)
        ));
    }
}

#[test]
fn a_mind_map_all_around_fits_into_a_png() {
    for n in [10, 60, 100, 200, 390] {
        let mut src = String::from("---\nconfig:\n  layout: radial\n---\nmindmap\n  root\n");
        for i in 0..n {
            src.push_str(&format!("    Branch {i}\n"));
        }
        let scene = scene_of(&src);
        let pixels = (scene.width * 2.0).ceil() * (scene.height * 2.0).ceil();
        assert!(
            pixels <= Limits::default().max_pixels as f64,
            "{n} branches"
        );
    }
}

#[test]
fn elements_without_relations_do_not_make_a_c4_diagram_wide() {
    let mut src = String::from("C4Context\n Enterprise_Boundary(b, \"Bank\") {\n");
    for i in 0..12 {
        src.push_str(&format!("  Person(p{i}, \"Customer {i}\")\n"));
    }
    src.push_str("  System(s, \"Bank\")\n }\n Rel(p0, s, \"Uses\")\n");
    check(&src);
    let scene = scene_of(&src);
    let ratio = scene.width / scene.height;
    assert!((0.4..2.5).contains(&ratio), "{ratio}");
}

#[test]
fn curves_keep_clear_of_nodes() {
    check(
        "classDiagram\ndirection RL\nnamespace N0 {\nclass C1\nclass C4 {\n+int a\n}\n}\nnamespace N1 {\nclass C0 {\n+int a\n}\nclass C2\n}\nC1 o-- C2\nC1 \"1\" o-- \"many\" C3",
    );
}

#[test]
fn mind_maps_all_around_the_root_never_overlap() {
    let long = "a much longer node text to wrap around a bit more than usual";
    let src = format!(
        "---\nconfig: {{\"layout\": \"radial\"}}\n---\nmindmap\n  root((r))\n    a longer label here\n    retry after failure\n      {long}\n        {long}\n        {long}\n          {long}\n          x\n          a longer label here\n    short\n    {long}\n    {long}\n    {long}\n    {long}\n      {long}\n      retry after failure\n      {long}\n      word\n      x\n      {long}\n    word\n    word\n      retry after failure\n    {long}"
    );
    let p = parts(&scene_of(&src));
    for (i, (_, a)) in p.boxes.iter().enumerate() {
        assert!(p.boxes[i + 1..].iter().all(|(_, b)| !meet(a, b)), "{a:?}");
    }
}

#[test]
fn more_room_is_never_the_reason_for_no_picture() {
    // A circle for so many branches would be larger than a picture may be.
    let many: String = (0..399)
        .map(|i| format!("    item number {i} with a text of usual length\n"))
        .collect();
    let scene = scene_of(&format!(
        "---\nconfig: {{\"layout\": \"radial\"}}\n---\nmindmap\n  r\n{many}"
    ));
    assert!(scene.height > scene.width);
    // A long chain next to a tangle of texts, which would like more room.
    let mut src = String::from("flowchart TB\n");
    for i in 0..230 {
        src += &format!("c{i} --> c{}\n", i + 1);
    }
    for i in 0..22 {
        src += &format!("t{} -->|goes to| t{}\n", i * 7 % 9, i * 5 % 11);
    }
    let limits = Limits {
        max_dimension: scene_of(&format!(
            "---\nconfig: {{\"flowchart\": {{\"rankSpacing\": 50}}}}\n---\n{src}"
        ))
        .height
            + 300.0,
        ..Limits::default()
    };
    let doc = iteru::read(&src, &limits).unwrap();
    iteru::render(&doc, &limits).unwrap();
}

#[test]
fn a_shaking_hand_stays_in_the_picture() {
    for seed in 0..20 {
        let scene = scene_of(&format!(
            "---\nconfig: {{\"look\": \"handDrawn\", \"handDrawnSeed\": {seed}, \"flowchart\": {{\"diagramPadding\": 0}}}}\n---\nsequenceDiagram\na->>b: hi\nnote over a: x"
        ));
        let b = iteru::scene::bounds_of(&scene.items).unwrap();
        let inside = b.x >= -0.01
            && b.y >= -0.01
            && b.right() <= scene.width + 0.01
            && b.bottom() <= scene.height + 0.01;
        assert!(inside, "{b:?}");
    }
}

#[test]
fn what_can_be_drawn_can_go_through_json() {
    let deep = "loop x\n".repeat(31) + "a->>b: hi\n" + &"end\n".repeat(31);
    let limits = Limits::default();
    let doc = iteru::read(&format!("sequenceDiagram\n{deep}"), &limits).unwrap();
    let json = doc.to_json();
    assert_eq!(iteru::from_json(&json, &limits).unwrap().to_json(), json);
    // Far deeper is refused before anything climbs down into it, on a
    // thread with a small stack too.
    let worst = format!("{{\"a\":{}", "[".repeat(500_000));
    let almost = format!(
        "{{\"iteru\":1,\"kind\":\"flowchart\",\"config\":{{\"a\":{}1{}}},\"nodes\":[]}}",
        "[".repeat(140),
        "]".repeat(140)
    );
    let small = std::thread::Builder::new().stack_size(512 << 10);
    let job = move || {
        let limits = Limits::default();
        assert!(matches!(
            iteru::from_json(&worst, &limits),
            Err(iteru::Error::Limit(_))
        ));
        assert!(iteru::from_json(&almost, &limits).is_ok());
        let deep = iteru::from_json(&json, &limits).unwrap();
        assert!(iteru::render(&deep, &limits).is_ok());
        // Whoever allows more gets no more than a stack holds.
        let wide = Limits {
            max_depth: usize::MAX,
            max_embedded: usize::MAX,
            ..limits
        };
        assert!(matches!(
            iteru::from_json(&worst, &wide),
            Err(iteru::Error::Limit(_))
        ));
    };
    small.spawn(job).unwrap().join().unwrap();
}

#[test]
fn a_photo_that_breaks_off_is_an_error() {
    let limits = Limits::default();
    let png = |file: &[u8]| {
        let mut doc = iteru::read("flowchart LR\n  A@{ img: \"p\" }", &limits).unwrap();
        doc.meta
            .pictures
            .insert("p".into(), Picture::new(file).unwrap());
        iteru::render(&doc, &limits).unwrap().to_png(1.0, &limits)
    };
    for whole in [
        &include_bytes!("pictures/plain.jpg")[..],
        &include_bytes!("pictures/progressive.jpg")[..],
    ] {
        assert!(read_png(&png(whole).unwrap()).width > 20);
        assert!(png(&whole[..whole.len() * 9 / 10]).is_err());
        assert!(png(&whole[..whole.len() / 2]).is_err());
    }
    // Only the mark at the end is missing: nothing is lost.
    let whole = include_bytes!("pictures/plain.jpg");
    assert_eq!(png(&whole[..whole.len() - 2]).unwrap(), png(whole).unwrap());
}
