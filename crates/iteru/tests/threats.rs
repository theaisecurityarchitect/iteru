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
