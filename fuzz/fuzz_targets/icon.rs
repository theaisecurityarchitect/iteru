//! Icons: SVG files, and packs in JSON if the text starts with a brace.
#![no_main]

use iteru::icons::{self, IconPack};
use iteru_fuzz::{error, limits, written};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    let limits = limits();
    let mut doc = iteru::read("flowchart LR\n  A[x fa:fa-a]\n  B@{ icon: \"p:a\" }", &limits).unwrap();
    let mut packs = Vec::new();
    if text.trim_start().starts_with('{') {
        match IconPack::from_json(text) {
            Ok(pack) => packs.push(pack),
            Err(e) => return error(&e),
        }
    } else {
        match icons::from_svg("a", text) {
            Ok(icon) => doc.meta.icons.insert("a".into(), icon),
            Err(e) => return error(&e),
        };
    }
    if let Ok(drawn) = iteru::render_with(&doc, &packs, &limits) {
        written(&drawn.scene, &limits);
    }
});
