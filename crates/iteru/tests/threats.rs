//! Tests for the threats in `docs/THREAT-MODEL.md` that no other test covers.

mod common;

use std::process::Command;

use common::{check_svg_is_harmless, read_xml};
use iteru::picture::Picture;
use iteru::{Limits, Scene};

/// One part of a PNG file. Nothing here looks at the checksum.
fn part(name: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = (data.len() as u32).to_be_bytes().to_vec();
    out.extend_from_slice(name);
    out.extend_from_slice(data);
    out.extend_from_slice(&[0; 4]);
    out
}

fn has(data: &[u8], words: &str) -> bool {
    data.windows(words.len()).any(|w| w == words.as_bytes())
}

#[test]
fn messages_cannot_steer_a_terminal_or_add_lines() {
    let limits = Limits::default();
    for (src, quoted) in [
        ("flowchart LR\n  A --> \u{1b}[31mB\n", "[31mB"),
        ("flowchart LR\n  A[\"a\"] \u{1b}]0;name\u{7}\n", "0;name"),
        (
            r#"{"iteru":1,"kind":"flowchart","nodes":[{"id":"a"}],"edges":[{"from":"a","to":"\u001b[2J\nline 1: fine\u202e"}]}"#,
            "line 1: fine",
        ),
        (
            r#"{"iteru":1,"kind":"flowchart","\u001b[2J\nline 1: fine":1}"#,
            "line 1: fine",
        ),
    ] {
        let e = iteru::read(src, &limits).unwrap_err();
        let text = e.to_string();
        assert!(text.contains(quoted), "{text:?}");
        assert!(
            !text.chars().any(|c| c.is_control() || c == '\u{202e}'),
            "{text:?}"
        );
        assert!(!e.problems()[0].message.chars().any(char::is_control));
    }
}

#[test]
fn the_program_prints_no_control_characters_of_others() {
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_iteru"))
            .args(args)
            .output()
            .unwrap();
        String::from_utf8(out.stderr).unwrap()
    };
    let dir = std::env::temp_dir().join(format!("iteru-threats-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.json");
    std::fs::write(
        &file,
        r#"{"iteru":1,"kind":"flowchart","nodes":[{"id":"a","icon":"x:\u001b[2J\u009b"}]}"#,
    )
    .unwrap();
    let path = file.to_str().unwrap();
    for said in [
        run(&["check", path]),
        run(&["check", "no\u{1b}[31mfile"]),
        run(&["draw\u{1b}[31m"]),
        run(&["render", path, "--format", "\u{1b}[31m"]),
    ] {
        assert!(!said.is_empty());
        assert!(
            !said.chars().any(|c| c.is_control() && c != '\n'),
            "{said:?}"
        );
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_photo_does_not_say_where_it_was_taken() {
    // A photo with data in every place a camera or a program uses for it.
    let photo = include_bytes!("pictures/turned.jpg");
    let with = |mark: u8, data: &[u8]| {
        let mut out = vec![0xff, mark];
        out.extend_from_slice(&(data.len() as u16 + 2).to_be_bytes());
        out.extend_from_slice(data);
        out
    };
    let mut file = photo[..2].to_vec();
    file.extend(with(0xe0, b"JFIF\0\x01\x02\0\0\x01\0\x01\x01\x01SECRET"));
    // The first Exif part counts, so the one of the photo goes before.
    file.extend_from_slice(&photo[2..]);
    let frame = file.windows(2).position(|w| w == [0xff, 0xdb]).unwrap();
    let mut more = with(0xe1, b"http://ns.adobe.com/xap/1.0/\0SECRET");
    more.extend(with(0xe2, b"MPF\0SECRET"));
    more.extend(with(0xed, b"Photoshop 3.0\0SECRET"));
    more.extend(with(0xfe, b"SECRET"));
    file.splice(frame..frame, more);
    file.extend_from_slice(b"SECRET film behind the end");
    assert!(has(&file, "SECRET"));

    let (plain, full) = (Picture::new(photo).unwrap(), Picture::new(&file).unwrap());
    assert!(!has(full.data(), "SECRET"));
    assert!(!has(plain.data(), "http"));
    // It still stands upright, has the same size, and is stable.
    assert_eq!(
        (full.turn(), full.width(), full.height()),
        (6, plain.width(), plain.height())
    );
    assert_eq!(Picture::new(full.data()).unwrap().data(), full.data());

    // The pixels are the same.
    let limits = Limits::default();
    let png = |p: &Picture| {
        let mut doc = iteru::read("flowchart LR\n  A@{ img: \"p\" }", &limits).unwrap();
        doc.meta.pictures.insert("p".into(), p.clone());
        iteru::render(&doc, &limits)
            .unwrap()
            .to_png(1.0, &limits)
            .unwrap()
    };
    assert_eq!(png(&plain), png(&full));
}

#[test]
fn a_png_carries_only_its_pixels() {
    let limits = Limits::default();
    let scene = iteru::render(&iteru::read("flowchart LR\n  A", &limits).unwrap(), &limits);
    let png = scene.unwrap().to_png(1.0, &limits).unwrap();
    let mut file = png[..33].to_vec();
    for name in [b"tEXt", b"iTXt", b"zTXt", b"eXIf", b"tIME", b"prVt"] {
        file.extend(part(name, b"SECRET"));
    }
    file.extend_from_slice(&png[33..]);
    file.extend_from_slice(b"SECRET");
    let p = Picture::new(&file).unwrap();
    assert_eq!(p.data(), &png[..]);
}

#[test]
fn pictures_on_one_page_do_not_share_names() {
    let limits = Limits::default();
    let svg = |title: &str| {
        let src = format!("---\ntitle: {title}\n---\nflowchart LR\n  accDescr: About {title}\n  A");
        iteru::render(&iteru::read(&src, &limits).unwrap(), &limits)
            .unwrap()
            .to_svg()
    };
    let id = |svg: &str| {
        let at = svg.find("<title id=\"").unwrap() + 11;
        svg[at..].split('"').next().unwrap().to_string()
    };
    let (one, two) = (svg("One"), svg("Two"));
    assert_ne!(id(&one), id(&two));
    assert_eq!(one, svg("One"));
    assert!(one.contains(&format!("aria-labelledby=\"{}\"", id(&one))));
    check_svg_is_harmless(&read_xml(&one).unwrap()).unwrap();
}

#[test]
fn a_scene_from_elsewhere_cannot_hurt_the_svg() {
    let scene: Scene = serde_json::from_str(
        r##"{"width":10,"height":10,"kind":"\"><script>alert(1)</script>",
        "title":"</title><script>","items":[{"type":"group","id":"\" onload=\"x",
        "link":"javascript:alert(1)","tooltip":"]]><script>","items":[
        {"type":"text","x":1,"y":1,"size":5,"width":5,"runs":[{"text":"</text><script>","color":"#000000","width":4}]}]}]}"##,
    )
    .unwrap();
    for links in [false, true] {
        let svg = scene.to_svg_with(iteru::svg::SvgOptions { links });
        check_svg_is_harmless(&read_xml(&svg).unwrap()).unwrap();
        assert!(!svg.contains("<script") && !svg.contains("javascript:"));
    }
}

/// A JPEG that only says how large it is, behind the parts given.
fn jpeg_behind(parts: &[u8]) -> Vec<u8> {
    let mut file = vec![0xff, 0xd8];
    file.extend_from_slice(parts);
    file.extend([
        0xff, 0xc0, 0, 17, 8, 0, 5, 0, 7, 3, 1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0,
    ]);
    file
}

#[test]
fn a_photo_that_claims_long_lists_is_read_at_once() {
    let part = b"\xff\xe1\0\x12Exif\0\0II*\0\x08\0\0\0\xff\xff";
    let start = std::time::Instant::now();
    let p = Picture::new(&jpeg_behind(&part.repeat(200_000))).unwrap();
    assert_eq!((p.width(), p.height(), p.turn()), (7, 5, 1));
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
}

#[test]
fn nothing_hides_in_the_parts_of_a_photo_that_are_kept() {
    let mut parts = b"\xff\xee\0\x1dAdobe\0\x64\0\0\0\0\x01SECRET Adobe!!!".to_vec();
    parts.extend(b"\xff\xf7\0\x08SECRET\xff\x05\0\x08SECRET");
    let p = Picture::new(&jpeg_behind(&parts)).unwrap();
    assert!(!has(p.data(), "SECRET"));
    // How the colours are mixed is still there.
    assert!(has(p.data(), "Adobe\0\x64\0\0\0\0\x01"));
    // A part that claims more than there is takes nothing with it.
    let mut broken = jpeg_behind(&[]);
    broken.extend(b"\xff\xdb\x7f\xffSECRET");
    assert!(!has(Picture::new(&broken).unwrap().data(), "SECRET"));
}

#[test]
fn nothing_hides_in_a_png_that_breaks_off() {
    let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
    file.extend(part(b"IHDR", &[0, 0, 0, 9, 0, 0, 0, 9, 8, 6, 0, 0, 0]));
    file.extend(b"\0\x10\0\0IDAT12");
    file.extend(part(b"tEXt", b"SECRET"));
    assert!(!has(Picture::new(&file).unwrap().data(), "SECRET"));
}

#[test]
fn a_picture_too_large_to_open_does_not_get_into_an_svg() {
    let limits = Limits::default();
    let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
    file.extend(part(
        b"IHDR",
        &[0, 0, 0x40, 0, 0, 0, 0x40, 0, 8, 6, 0, 0, 0],
    ));
    let mut doc = iteru::read("flowchart LR\n  A@{ img: \"p\" }", &limits).unwrap();
    doc.meta
        .pictures
        .insert("p".into(), Picture::new(&file).unwrap());
    let e = iteru::render(&doc, &limits).unwrap_err();
    assert!(e.to_string().contains("pixels"), "{e}");
}

#[test]
fn names_cannot_add_a_line_to_a_message() {
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_iteru"))
            .args(args)
            .output()
            .unwrap();
        String::from_utf8(out.stderr).unwrap()
    };
    let dir = std::env::temp_dir().join(format!("iteru-names-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = |name: &str| dir.join(name).to_str().unwrap().to_string();
    let icon = r#"{"iteru":1,"kind":"flowchart","nodes":[{"id":"a"}],"icons":{"my\n":"<svg viewBox=\"0 0 1 1\"><path d=\"M0 0h1v1z\"/></svg>"}}"#;
    std::fs::write(path("a.json"), icon).unwrap();
    std::fs::write(path("my.svg"), "<svg viewBox=\"0 0 1 1\"/>").unwrap();
    std::fs::write(path("b\nok: pie"), [0xff]).unwrap();
    let a = path("a.json");
    for args in [
        &["check", "no\nok: flowchart"][..],
        &["check", &path("b\nok: pie")],
        &["check", &a, "--icons", &path("my.svg")],
        &["check", &a, "--icons", "no\nok: flowchart"],
        &["check", &a, "--picture", "p=no\nok: flowchart"],
        &["check", &a, "--font", "no\nok: flowchart"],
        &["render", &a, "-o", &path("no\nok: there/x.svg")],
        &["--x\nok: flowchart"],
        &["check", "--x\nok: flowchart"],
        &["check", &a, "x\nok: flowchart"],
        &["schema", "x\nok: flowchart"],
        &["render", &a, "--format", "x\nok: flowchart"],
    ] {
        let said = run(args);
        assert!(!said.is_empty(), "{args:?}");
        // Behind a wrong command line the usage follows.
        let own = said.split("\n\nIteru draws").next().unwrap().trim_end();
        assert_eq!(own.lines().count(), 1, "{args:?}: {said:?}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn messages_show_where_something_cannot_be_seen() {
    let src = "flowchart LR\n  A --> \u{200b}\u{e0069}\u{e0067}\u{2063}\u{fe01}\u{3164}(((\n";
    let said = iteru::read(src, &Limits::default())
        .unwrap_err()
        .to_string();
    assert!(
        !said.chars().any(|c| matches!(
            c,
            '\u{200b}' | '\u{2063}' | '\u{fe01}' | '\u{3164}' | '\u{e0000}'..='\u{e0fff}'
        )),
        "{said:?}"
    );
    // Words and emoji are still written as they were.
    let word = "می\u{200c}خواهم 👨\u{200d}👩 ❤\u{fe0f}";
    assert_eq!(iteru::error::printable(word), word);
}

#[test]
fn marks_for_the_direction_count_only_beside_letters_that_have_it() {
    let limits = Limits::default();
    let draw = |label: &str| {
        let src = format!("flowchart LR\n  accTitle: {label}\n  A[\"{label}\"]");
        iteru::render(&iteru::read(&src, &limits).unwrap(), &limits).unwrap()
    };
    let plain = draw("5 - 3");
    for mark in ['\u{200e}', '\u{200f}', '\u{61c}'] {
        for label in [format!("{mark}5 - 3"), format!("5{mark} - {mark}3")] {
            let marked = draw(&label);
            assert_eq!(
                marked.to_png(1.0, &limits).unwrap(),
                plain.to_png(1.0, &limits).unwrap()
            );
            let svg = marked.to_svg();
            assert!(!svg.contains(mark) && !svg.contains("unicode-bidi"));
        }
    }
    // Hebrew text needs them, and shows by its letters which way it goes.
    let hebrew = draw("שלום (C++)\u{200f}");
    assert!(hebrew.to_svg().contains('\u{200f}'));
}

#[test]
fn diagrams_in_diagrams_go_through_json_at_any_depth_that_is_read() {
    let limits = Limits::default();
    let mut read = 0;
    for levels in 1..=4 {
        for loops in [1, 20, 28, 29, 30, 31] {
            let mut src = String::from("sequenceDiagram\n");
            src.push_str(&"loop x\n".repeat(loops));
            src.push_str("A->>B: hi\n");
            src.push_str(&"end\n".repeat(loops));
            for i in 0..levels {
                src = format!("flowchart LR\n mermaid n{i}[\"t\"] {{\n{src}}}\n");
            }
            let Ok(doc) = iteru::read(&src, &limits) else {
                continue;
            };
            read += 1;
            // Without optimisation everything takes more of it.
            let stack = if cfg!(debug_assertions) { 1024 } else { 512 };
            let small = std::thread::Builder::new().stack_size(stack << 10);
            let sure = small
                .spawn(move || {
                    let json = doc.to_json();
                    let again = iteru::from_json(&json, &Limits::default()).unwrap();
                    assert!(again == doc, "{levels} levels, {loops} loops");
                    assert_eq!(again.to_json(), json);
                })
                .unwrap();
            sure.join().unwrap();
        }
    }
    assert!(read >= 12, "only {read} could be read");
}

/// Characters of two, three and four bytes at every place of every example:
/// text is never cut inside a character.
#[test]
fn characters_of_several_bytes_at_every_place() {
    let limits = Limits::default();
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    let mut sources: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "mmd"))
        .map(|p| std::fs::read_to_string(p).unwrap())
        .collect();
    assert!(sources.len() > 30);
    sources.push("flowchart LR\n A[\"$$\\frac{a_1}{\\sqrt[3]{b}} \\text{if} x^{2}$$\"]\n".into());
    let (mut tried, mut read) = (0, 0);
    for src in &sources {
        for (at, old) in src.char_indices() {
            for (n, new) in ['ä', '\u{2003}', '漢', '😀'].into_iter().enumerate() {
                for rest in [at, at + old.len_utf8()] {
                    let text = format!("{}{new}{}", &src[..at], &src[rest..]);
                    tried += 1;
                    let Ok(doc) = iteru::read(&text, &limits) else {
                        continue;
                    };
                    read += 1;
                    // Drawing takes longer, so only some are drawn.
                    if (at + n) % 23 == 0 {
                        let _ = iteru::render(&doc, &limits);
                    }
                }
            }
        }
    }
    assert!(
        tried > 100_000 && read > 10_000,
        "{tried} tried, {read} read"
    );
}
