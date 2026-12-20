//! SVG drawings as icons: what they look like once they are painted.

mod common;

use common::{Picture, read_png};
use iteru::Limits;
use iteru::icons::{Icon, from_svg};

/// An icon with an area of 100 by 100.
fn icon(inner: &str) -> Icon {
    let text =
        format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 100 100'>{inner}</svg>");
    from_svg("x", &text).unwrap_or_else(|e| panic!("{inner}: {e}"))
}

fn painted(inner: &str) -> Picture {
    let icon = icon(inner);
    read_png(icon.picture.unwrap_or_else(|| panic!("{inner}")).data())
}

/// The colour at a place from 0 to 100.
fn at(p: &Picture, x: f64, y: f64) -> [u8; 4] {
    p.pixel((x * 5.12) as u32, (y * 5.12) as u32)
}

#[track_caller]
fn is(p: &Picture, x: f64, y: f64, wanted: [u8; 4]) {
    let got = at(p, x, y);
    // Where nothing is, no colour counts.
    let same = got.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) <= 4);
    assert!(
        same || got[3] == 0 && wanted[3] == 0,
        "{x} {y}: {got:?}, not {wanted:?}"
    );
}

const CLEAR: [u8; 4] = [0; 4];
const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const LIME: [u8; 4] = [0, 255, 0, 255];

const STOPS: &str = "<stop stop-color='red'/><stop offset='100%' stop-color='blue'/>";

#[test]
fn plain_drawings_stay_outlines() {
    for inner in [
        "<path d='M0 0h50v50z'/>",
        // Boxes around everything, as programs write them.
        "<clipPath id='c'><path d='M0 0h100v100H0z'/></clipPath><g clip-path='url(#c)'><path d='M0 0h50v50z'/></g>",
        "<symbol id='s' viewBox='0 0 10 10'><path d='M1 1h8v8z'/></symbol><use href='#s' width='50' height='50'/>",
        "<text y='50' font-size='20'>Ab</text>",
        "<style>.a{fill:none;stroke:red}</style><path class='a' d='M9 9h50'/>",
        "<defs><linearGradient id='a'/><filter id='f'/></defs><g opacity='.5'><circle r='9' cx='9' cy='9'/></g>",
    ] {
        let icon = icon(inner);
        assert!(icon.picture.is_none() && !icon.shapes.is_empty(), "{inner}");
    }
    let shapes = icon("<style>.a{fill:none;stroke:red} g .b{stroke:blue!important}</style><g><path class='a b' d='M9 9h50'/></g>").shapes;
    let line = shapes[0].stroke.as_ref().unwrap();
    assert_eq!(line.paint, Some(iteru::geom::Color::rgb(0, 0, 255)));
    assert_eq!(shapes[0].fill, None);
}

#[test]
fn gradients_are_painted() {
    let p = painted(&format!(
        "<linearGradient id='a'>{STOPS}</linearGradient><rect width='100' height='50' fill='url(#a)'/>"
    ));
    is(&p, 0.1, 25.0, RED);
    is(&p, 50.0, 25.0, [128, 0, 128, 255]);
    is(&p, 99.9, 25.0, BLUE);
    is(&p, 50.0, 60.0, CLEAR);
    // Measured by the drawing, turned, repeated, with stops of another.
    let p = painted(&format!(
        "<linearGradient id='a'>{STOPS}</linearGradient><linearGradient id='b' href='#a' gradientUnits='userSpaceOnUse' x1='0' x2='50' gradientTransform='rotate(90)' spreadMethod='repeat'/><rect x='20' width='40' height='100' fill='url(#b)'/>"
    ));
    is(&p, 30.0, 0.1, RED);
    is(&p, 50.0, 49.7, BLUE);
    is(&p, 50.0, 50.3, RED);
    is(&p, 30.0, 75.0, [128, 0, 128, 255]);
    let p = painted(&format!(
        "<radialGradient id='a'>{STOPS}</radialGradient><rect width='100' height='100' fill='url(#a)'/>"
    ));
    is(&p, 50.0, 50.0, RED);
    is(&p, 75.0, 50.0, [128, 0, 128, 255]);
    is(&p, 2.0, 2.0, BLUE);
    // On a line, and with half of the opacity.
    let p = painted(&format!(
        "<linearGradient id='a' x2='0' y2='1'>{STOPS}</linearGradient><path d='M50 10v80h1V10z' fill='none' stroke='url(#a)' stroke-width='20' stroke-opacity='.5'/>"
    ));
    let got = at(&p, 50.0, 50.0);
    assert!(got[3].abs_diff(128) < 3, "{got:?}");
}

#[test]
fn clips_masks_and_the_even_odd_rule_are_painted() {
    let p = painted(
        "<clipPath id='c'><circle cx='50' cy='50' r='30'/></clipPath><g clip-path='url(#c)'><path d='M-900 -900H50V900z' fill='red'/><rect x='50' width='900' height='100' fill='blue'/></g>",
    );
    is(&p, 45.0, 50.0, RED);
    is(&p, 55.0, 50.0, BLUE);
    is(&p, 15.0, 50.0, CLEAR);
    is(&p, 85.0, 50.0, CLEAR);
    // By the box of what is clipped.
    let p = painted(
        "<clipPath id='c' clipPathUnits='objectBoundingBox'><rect width='.5' height='1'/></clipPath><rect x='20' y='20' width='60' height='60' fill='red' clip-path='url(#c)'/>",
    );
    is(&p, 40.0, 50.0, RED);
    is(&p, 60.0, 50.0, CLEAR);
    let p = painted(
        "<mask id='m'><rect width='100' height='100' fill='white'/><rect width='50' height='100'/></mask><rect width='100' height='100' fill='lime' mask='url(#m)'/>",
    );
    is(&p, 25.0, 50.0, CLEAR);
    is(&p, 75.0, 50.0, LIME);
    // A star has a hole.
    let p = painted("<path fill-rule='evenodd' d='M50 5L79 95L3 39H97L21 95Z' fill='red'/>");
    is(&p, 50.0, 55.0, CLEAR);
    is(&p, 50.0, 20.0, RED);
}

#[test]
fn layers_blends_and_filters_are_painted() {
    // As one: the red one does not shine through.
    let p = painted(&format!(
        "<linearGradient id='a'>{STOPS}</linearGradient><path d='M0 0h1v1z' fill='url(#a)'/><g opacity='.5'><rect y='20' width='60' height='60' fill='red'/><rect x='40' y='20' width='60' height='60' fill='blue'/></g>"
    ));
    is(&p, 50.0, 50.0, [0, 0, 255, 128]);
    let p = painted(
        "<rect width='60' height='99' fill='red'/><rect x='40' width='60' height='99' fill='blue' style='mix-blend-mode: screen'/>",
    );
    is(&p, 50.0, 50.0, [255, 0, 255, 255]);
    is(&p, 80.0, 50.0, BLUE);
    let filter = |steps: &str| {
        painted(&format!(
            "<filter id='f' color-interpolation-filters='sRGB'>{steps}</filter><rect x='30' y='30' width='30' height='30' fill='red' filter='url(#f)'/>"
        ))
    };
    let p = filter("<feOffset dx='20' dy='10'/>");
    is(&p, 35.0, 35.0, CLEAR);
    is(&p, 75.0, 65.0, RED);
    let p = filter("<feGaussianBlur stdDeviation='5'/>");
    is(&p, 45.0, 45.0, [255, 0, 0, 253]);
    is(&p, 30.0, 45.0, [255, 0, 0, 128]);
    let p = filter("<feDropShadow dx='15' dy='0' stdDeviation='0' flood-color='blue'/>");
    is(&p, 50.0, 45.0, RED);
    is(&p, 70.0, 45.0, BLUE);
    let p = filter(
        "<feColorMatrix values='0 0 0 0 0  1 0 0 0 0  0 0 0 0 0  0 0 0 1 0' result='g'/><feOffset in='SourceGraphic' dx='10'/><feMerge><feMergeNode/><feMergeNode in='g'/></feMerge>",
    );
    is(&p, 55.0, 45.0, LIME);
    is(&p, 65.0, 45.0, RED);
    let p = filter(
        "<feFlood flood-color='blue' result='b'/><feComposite in='b' in2='SourceGraphic' operator='in'/>",
    );
    is(&p, 45.0, 45.0, BLUE);
    is(&p, 10.0, 10.0, CLEAR);
}

#[test]
fn a_painted_icon_goes_everywhere_a_drawing_goes() {
    let limits = Limits::default();
    let mut doc = iteru::read("flowchart LR\n a@{ icon: \"x\", h: 100 }", &limits).unwrap();
    let gradient = format!(
        "<linearGradient id='a'>{STOPS}</linearGradient><rect width='100' height='100' fill='url(#a)'/>"
    );
    doc.meta.icons.insert("x".into(), icon(&gradient));
    // It is in the JSON and comes back.
    let again = iteru::from_json(&doc.to_json(), &limits).unwrap();
    assert!(again == doc);
    let scene = iteru::render(&again, &limits).unwrap();
    assert!(scene.to_svg().contains("data:image/png;base64,"));
    let p = read_png(&scene.to_png(1.0, &limits).unwrap());
    let middle = p.pixel(p.width / 2, p.height / 2);
    assert!(middle[0].abs_diff(128) < 6 && middle[2].abs_diff(128) < 6);
    // Both at once are too much.
    let icon = doc.meta.icons.get_mut("x").unwrap();
    icon.path = Some("M0 0h1v1z".into());
    let e = iteru::from_json(&doc.to_json(), &limits).unwrap_err();
    assert!(
        e.to_string().contains("either outlines or a picture"),
        "{e}"
    );
}

#[test]
fn lines_have_the_ends_and_dashes_they_should() {
    let line = |more: &str| {
        format!("<path d='M20 50h60' fill='none' stroke='red' stroke-width='20' {more}/>")
    };
    // Dashes that begin somewhere else are painted.
    let p = painted(&line("stroke-dasharray='20' stroke-dashoffset='10'"));
    is(&p, 25.0, 50.0, RED);
    is(&p, 40.0, 50.0, CLEAR);
    is(&p, 60.0, 50.0, RED);
    let p = painted(&line("stroke-dasharray='10 30' stroke-linecap='square'"));
    is(&p, 12.0, 42.0, RED);
    is(&p, 38.0, 58.0, RED);
    is(&p, 45.0, 50.0, CLEAR);
    // Square ends alone are a longer line; a closed one has no ends.
    let shapes = icon(&line("stroke-linecap='square'")).shapes;
    assert!(shapes[0].path.starts_with("M10 50"), "{}", shapes[0].path);
    assert!(shapes[0].path.ends_with("90 50"), "{}", shapes[0].path);
    let ring = "<path d='M20 20h60v60z' fill='none' stroke='red' stroke-linecap='square'/>";
    assert!(icon(ring).shapes[0].path.starts_with("M20 20"));
}

#[test]
fn no_drawing_takes_long_or_does_harm() {
    use std::time::{Duration, Instant};
    let start = "<svg viewBox='0 0 100 100'>";
    // Uses of uses of uses.
    let mut deep = format!("{start}<g id='a0'><path d='M0 0h9v9z'/></g>");
    for i in 1..30 {
        let before = i - 1;
        deep += &format!("<g id='a{i}'><use href='#a{before}'/><use href='#a{before}'/></g>");
    }
    let masks: String = (0..60)
        .map(|i| format!("<mask id='m{i}'><rect width='99' height='99' fill='#fff' mask='url(#m{})'/></mask>", i + 1))
        .collect();
    let blurs = "<feGaussianBlur stdDeviation='50'/>".repeat(40);
    let filtered = "<path d='M0 0h9v9z' filter='url(#f)'/>".repeat(2000);
    let rules = ".a .b .c .d{fill:red}".repeat(2000) + &"g g g g path{fill:red}".repeat(2000);
    let zigzag: String = (0..200)
        .map(|i| format!("L{} {}", i % 2 * 100, i % 97))
        .collect();
    for text in [
        deep,
        format!(
            "{start}<linearGradient id='a'>{STOPS}</linearGradient><path id='d' d='M0 0{zigzag}' fill='none' stroke='url(#a)' stroke-width='30' stroke-linecap='round' stroke-dasharray='.2 .2'/>{}</svg>",
            "<use href='#d'/>".repeat(300)
        ),
        format!("{start}{masks}<g mask='url(#m0)'><path d='M0 0h9v9z'/></g></svg>"),
        format!("{start}<filter id='f'>{blurs}</filter>{filtered}</svg>"),
        format!(
            "{start}<style>{rules}</style>{}</svg>",
            "<g><path d='M0 0h9v9z'/></g>".repeat(4000)
        ),
        format!(
            "{start}<style>{}</style><path d='M0 0h9v9z'/></svg>",
            "/*".repeat(200_000)
        ),
        format!(
            "{start}<path d='M0 0L1e5 1e5L-1e5 9z' stroke='red' stroke-width='1e5' fill-rule='evenodd' stroke-dasharray='.0001' clip-path='url(#a)'/></svg>"
        ),
    ] {
        let started = Instant::now();
        let _ = from_svg("x", &text);
        let took = started.elapsed();
        let shown: String = text.chars().take(200).collect();
        assert!(took < Duration::from_secs(20), "{took:?}: {shown}");
    }
}
