//! What all fuzz targets check.

use std::time::Duration;

use iteru::{Document, Limits, Scene};

/// Limits that keep one run short. They are low enough to be reached.
pub fn limits() -> Limits {
    Limits {
        max_input_bytes: 1 << 16,
        max_nodes: 200,
        max_edges: 400,
        max_text_chars: 20_000,
        max_formula_chars: 2_000,
        max_layout_points: 5_000,
        max_scene_items: 20_000,
        max_icon_pieces: 50_000,
        max_dimension: 20_000.0,
        max_pixels: 1_000_000,
        max_time: Duration::from_secs(5),
        ..Limits::default()
    }
}

/// Draws a diagram and checks what must hold for every one.
pub fn draw(doc: &Document, limits: &Limits) {
    let Ok(scene) = iteru::render(doc, limits) else {
        return;
    };
    let svg = written(&scene, limits);
    // The same input gives the same picture.
    if let Ok(again) = iteru::render(doc, limits) {
        assert!(again.to_svg() == svg, "two drawings of one diagram differ");
    }
}

/// Writes a scene in every form and checks what comes out.
pub fn written(scene: &Scene, limits: &Limits) -> String {
    let svg = scene.to_svg();
    let low = svg.to_ascii_lowercase();
    for bad in ["<script", "<foreignobject", "<style", "<a ", "<use"] {
        assert!(!low.contains(bad), "{bad} in the SVG");
    }
    for part in low.split("href=\"").skip(1) {
        assert!(part.starts_with("data:image/"), "an address in the SVG");
    }
    assert!(
        !svg.chars().any(|c| c.is_control() && c != '\n'),
        "a control character in the SVG"
    );
    let _ = scene.to_svg_with(iteru::svg::SvgOptions { links: true });
    let _ = scene.to_json();
    let _ = scene.to_png(0.5, limits);
    svg
}

/// Errors are short, in one line for each problem, and cannot steer a terminal.
pub fn error(e: &iteru::Error) {
    let text = e.to_string();
    assert!(!text.chars().any(|c| c.is_control() && c != '\n'));
    for line in text.lines() {
        assert!(line.len() < 10_000, "a message of {} bytes", line.len());
    }
}
