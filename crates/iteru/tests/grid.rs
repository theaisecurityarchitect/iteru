//! Tests of the layout on a grid: where things stand, how lines run, and what
//! is refused.

use std::collections::HashMap;

use iteru::geom::Rect;
use iteru::scene::{Geom, Group, Item, Role, Seg};
use iteru::{Error, Limits, Scene};

fn scene(src: &str) -> Scene {
    let limits = Limits::default();
    let doc = iteru::read(src, &limits).unwrap_or_else(|e| panic!("{e}\n{src}"));
    iteru::render(&doc, &limits).unwrap_or_else(|e| panic!("{e}\n{src}"))
}

fn error(src: &str) -> String {
    let limits = Limits::default();
    match iteru::read(src, &limits).and_then(|doc| iteru::render(&doc, &limits)) {
        Err(Error::Input(p)) => p[0].to_string(),
        Err(e) => panic!("not an input error: {e}\n{src}"),
        Ok(_) => panic!("this was drawn:\n{src}"),
    }
}

fn groups<'a>(items: &'a [Item], role: Role, out: &mut Vec<&'a Group>) {
    for item in items {
        if let Item::Group(g) = item {
            if g.role == role {
                out.push(g);
            }
            groups(&g.items, role, out);
        }
    }
}

/// The box of every node, by its name.
fn nodes(scene: &Scene) -> HashMap<String, Rect> {
    let mut found = Vec::new();
    groups(&scene.items, Role::Node, &mut found);
    found
        .iter()
        .filter_map(|g| Some((g.id.clone()?, Item::Group((*g).clone()).bounds()?)))
        .collect()
}

/// The end points of all pieces of the lines between two nodes.
fn line(scene: &Scene, from: &str, to: &str) -> Vec<(f64, f64)> {
    let mut found = Vec::new();
    groups(&scene.items, Role::Edge, &mut found);
    let edge = found
        .iter()
        .find(|g| g.from.as_deref() == Some(from) && g.to.as_deref() == Some(to))
        .unwrap_or_else(|| panic!("no line from {from} to {to}"));
    let Some(Item::Shape(shape)) = edge.items.first() else {
        panic!("no shape")
    };
    let Geom::Path { segments } = &shape.geom else {
        panic!("no path")
    };
    segments
        .iter()
        .filter_map(|s| match s {
            Seg::Move(p) | Seg::Line(p) | Seg::Quad(_, p) | Seg::Cubic(_, _, p) => Some((p.x, p.y)),
            Seg::Close => None,
        })
        .collect()
}

fn middle(r: &Rect) -> (f64, f64) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.6
}

const GRID: &str = "---\nconfig:\n  layout: grid\n";

#[test]
fn nodes_stand_in_their_rows_and_columns() {
    let s = scene(&format!(
        "{GRID}---\nflowchart TB\n a@{{ row: -7, column: 100 }} --> b@{{ row: -7, column: 3 }}\n c[\"Text\"]@{{ row: 40, column: 100.0 }}"
    ));
    let n = nodes(&s);
    let (a, b, c) = (&n["a"], &n["b"], &n["c"]);
    assert!(near(middle(a).1, middle(b).1) && near(middle(a).0, middle(c).0));
    assert!(b.x < a.x && a.y < c.y);
    // Empty rows and columns take no room: the gaps are the usual ones.
    assert!(
        c.y - (a.y + a.h) < 55.0 && c.y - (a.y + a.h) > 45.0,
        "{n:?}"
    );
}

#[test]
fn what_has_no_place_gets_the_next_free_one() {
    let s = scene(&format!(
        "{GRID}  grid:\n    columns: 3\n---\nflowchart TB\n a@{{ row: 1, column: 2 }}\n b\n c\n d\n e@{{ row: 2 }}\n f@{{ column: 1 }}"
    ));
    let n = nodes(&s);
    let at = |id: &str| middle(&n[id]);
    // b, then a, then c stand in the first row, f in the first column.
    assert!(at("b").0 < at("a").0 && at("a").0 < at("c").0);
    assert!(near(at("b").1, at("a").1) && near(at("a").1, at("c").1));
    assert!(near(at("e").0, at("b").0) || near(at("d").0, at("b").0));
    assert!(near(at("f").0, at("b").0) && at("f").1 > at("b").1);
    let mut all: Vec<_> = n.values().map(middle).map(|p| format!("{p:.1?}")).collect();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 6, "{n:?}");
}

#[test]
fn a_place_in_the_text_wins_over_the_settings() {
    let s = scene(&format!(
        "{GRID}  grid:\n    placements:\n      a: {{ row: 1, column: 1 }}\n      b: {{ row: 1, column: 2 }}\n---\nflowchart TB\n a\n b@{{ row: 2 }}"
    ));
    let n = nodes(&s);
    assert!(n["b"].y > n["a"].y + n["a"].h && n["b"].x > n["a"].x + n["a"].w);
}

#[test]
fn one_cell_holds_a_stack() {
    let s = scene(&format!(
        "{GRID}  grid:\n    cellGap: 25\n---\nflowchart TB\n a[\"A long text\"]@{{ row: 1, column: 1 }}\n b@{{ row: 1, column: 1, horizontalAlign: right }}"
    ));
    let n = nodes(&s);
    // The lines around both are in the boxes by half their width.
    let gap = n["b"].y - (n["a"].y + n["a"].h);
    assert!(near(gap, 24.0), "{n:?}");
    assert!(near(n["b"].x + n["b"].w, n["a"].x + n["a"].w));
    let e = error(&format!(
        "{GRID}---\nflowchart TB\n a@{{ row: 1, column: 1, verticalAlign: top }}\n b@{{ row: 1, column: 1, verticalAlign: bottom }}"
    ));
    assert!(
        e.contains("\"a\" and \"b\"") && e.contains("verticalAlign"),
        "{e}"
    );
}

#[test]
fn lines_are_level_or_upright_and_go_around_nodes() {
    let s = scene(&format!(
        "{GRID}  grid:\n    curve: linear\n    lineHops: false\n---\nflowchart TB\n a@{{ row: 1, column: 1 }} --> c@{{ row: 1, column: 3 }}\n b@{{ row: 1, column: 2 }}"
    ));
    let n = nodes(&s);
    let pts = line(&s, "a", "c");
    let b = &n["b"];
    for w in pts.windows(2) {
        let ((x1, y1), (x2, y2)) = (w[0], w[1]);
        assert!(near(x1, x2) || near(y1, y2), "{pts:?}");
        let apart = x1.max(x2) < b.x || x1.min(x2) > b.x + b.w;
        let over = y1.max(y2) < b.y || y1.min(y2) > b.y + b.h;
        assert!(apart || over, "{pts:?} runs through {b:?}");
    }
    assert!(pts.len() >= 4);
}

#[test]
fn crossings_get_an_arc() {
    let src = |hops: &str| {
        format!(
            "{GRID}  grid:\n    curve: linear\n{hops}---\nflowchart TB\n a@{{ row: 2, column: 1 }} --> b@{{ row: 2, column: 3 }}\n c@{{ row: 1, column: 2 }} --> d@{{ row: 3, column: 2 }}"
        )
    };
    assert_eq!(
        line(&scene(&src("    lineHops: false\n")), "a", "b").len(),
        2
    );
    assert!(line(&scene(&src("")), "a", "b").len() > 8);
}

#[test]
fn crossings_can_leave_a_gap() {
    let s = scene(&format!(
        "{GRID}  grid:\n    lineHops: gap\n---\nflowchart TB\n a@{{ row: 2, column: 1 }} --> b@{{ row: 2, column: 3 }}\n c@{{ row: 1, column: 2 }} --> d@{{ row: 3, column: 2 }}"
    ));
    let svg = s.to_svg();
    let line = |from: &str| {
        let at = svg.find(&format!("data-from=\"{from}\"")).unwrap();
        svg[at..].split('"').nth(5).unwrap().to_string()
    };
    assert_eq!(line("a").matches('M').count(), 2, "{}", line("a"));
    assert_eq!(line("c").matches('M').count(), 1);
}

#[test]
fn labels_keep_clear_of_other_lines() {
    let s = scene(&format!(
        "{GRID}---\nflowchart TB\n a@{{ row: 2, column: 1 }} -->|label| b@{{ row: 2, column: 3 }}\n c@{{ row: 1, column: 2 }} --> d@{{ row: 3, column: 2 }}"
    ));
    let mut labels = Vec::new();
    groups(&s.items, Role::EdgeLabel, &mut labels);
    let cross = line(&s, "c", "d")[0].0;
    let b = iteru::scene::bounds_of(&labels[0].items).unwrap();
    assert!(b.x > cross || b.right() < cross, "{b:?} {cross}");
}

#[test]
fn groups_have_a_grid_of_their_own() {
    let s = scene(&format!(
        "{GRID}---\nflowchart TB\n subgraph g[\"Group\"]@{{ row: 1, column: 2 }}\n  a@{{ row: 5, column: 5 }}\n  b@{{ row: 6, column: 5 }}\n end\n c@{{ row: 1, column: 1 }} --> a"
    ));
    let n = nodes(&s);
    let mut frames = Vec::new();
    groups(&s.items, Role::Cluster, &mut frames);
    let g = Item::Group(frames[0].clone()).bounds().unwrap();
    for id in ["a", "b"] {
        assert!(n[id].x > g.x && n[id].x + n[id].w < g.x + g.w);
        assert!(n[id].y > g.y && n[id].y + n[id].h < g.y + g.h);
    }
    assert!(n["c"].x + n["c"].w < g.x && n["b"].y > n["a"].y);
}

#[test]
fn every_kind_with_nodes_and_lines_can_stand_on_a_grid() {
    let grid = format!(
        "{GRID}  grid:\n    placements:\n      A: {{ row: 1, column: 2 }}\n      B: {{ row: 1, column: 1 }}\n---\n"
    );
    for body in [
        "flowchart TB\n A --> B",
        "agentflow\n A --> B",
        "stateDiagram-v2\n A --> B",
        "classDiagram\n A --> B",
        "erDiagram\n A ||--o{ B : has",
        "requirementDiagram\n element A {\n }\n element B {\n }\n A - traces -> B",
        "usecase\n actor A\n B(\"Text\")\n A --> B",
        "mindmap\n A\n  B",
        "C4Context\n System(A, \"One\")\n System(B, \"Two\")\n Rel(A, B, \"Uses\")",
    ] {
        let n = nodes(&scene(&format!("{grid}{body}")));
        assert!(n["B"].x + n["B"].w < n["A"].x, "{body}: {n:?}");
        let up = middle(&n["A"]).1 - middle(&n["B"]).1;
        assert!(up.abs() < 6.0, "{body}: {n:?}");
    }
}

#[test]
fn a_name_that_is_there_again_takes_the_next_place_of_its_list() {
    let s = scene(&format!(
        "{GRID}  grid:\n    placements:\n      s:\n        - {{ row: 1, column: 1 }}\n        - {{ row: 1, column: 2 }}\n---\nmindmap\n  r((Root))\n    s[One]\n    s[Two]\n    s[Three]"
    ));
    let mut found = Vec::new();
    groups(&s.items, Role::Node, &mut found);
    let at: Vec<(f64, f64)> = found
        .iter()
        .map(|g| middle(&Item::Group((*g).clone()).bounds().unwrap()))
        .collect();
    assert!(near(at[1].1, at[2].1) && at[1].0 < at[2].0, "{at:?}");
    assert!(at[3].1 > at[1].1 + 10.0);
}

#[test]
fn places_that_are_none_are_refused() {
    for bad in ["\"1\"", "1.5", "null", "9007199254740993", "true", "[1]"] {
        let e = error(&format!(
            "{GRID}---\nflowchart TB\n a@{{ row: {bad}, column: 1 }}"
        ));
        assert!(
            e.contains("whole number") && e.contains("line 6"),
            "{bad}: {e}"
        );
        let e = error(&format!(
            "{GRID}  grid:\n    placements:\n      a: {{ row: {bad} }}\n---\nclassDiagram\n class a"
        ));
        assert!(e.contains("\"grid.placements.a.row\""), "{bad}: {e}");
    }
    let e = error(&format!(
        "{GRID}---\nflowchart TB\n a@{{ horizontalAlign: top }}"
    ));
    assert!(e.contains("left, center, right"), "{e}");
    // Without the grid they are only words.
    scene("flowchart TB\n a@{ row: \"1\" }");
}

#[test]
fn a_crowded_grid_ends_in_time() {
    let mut src = format!("{GRID}---\nflowchart TB\n");
    for i in 0..600 {
        src.push_str(&format!("n{i} -->|x| n{}\n", (i * 7919 + 13) % 600));
        src.push_str(&format!("n{i} --> n{}\n", (i * 104_729 + 5) % 600));
    }
    let limits = Limits {
        max_time: std::time::Duration::from_secs(2),
        ..Limits::default()
    };
    let start = std::time::Instant::now();
    let doc = iteru::read(&src, &limits).unwrap();
    match iteru::render(&doc, &limits) {
        Ok(_) | Err(Error::Limit(_)) => {}
        Err(e) => panic!("{e}"),
    }
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
}

#[test]
fn places_far_out_and_groups_in_groups_stay_finite() {
    let most = (1i64 << 53) - 1;
    let mut src = format!("{GRID}---\nflowchart TB\n");
    for i in 0..20 {
        src.push_str(&format!(
            "subgraph g{i}@{{ row: -{most}, column: {most} }}\n"
        ));
    }
    src.push_str("a --> b\n");
    src.push_str(&"end\n".repeat(20));
    src.push_str("c --> g3\ng5 --> c\nc --> b\n");
    let s = scene(&src);
    assert!(s.width.is_finite() && s.width < 5000.0 && s.height < 5000.0);
}
