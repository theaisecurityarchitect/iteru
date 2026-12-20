//! Fonts handed over by the caller, for all text and for missing characters.
#![no_main]

use iteru::font::{FontFile, FontSet};
use iteru_fuzz::{draw, limits};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(fonts) = FontFile::read(data.to_vec()) else {
        return;
    };
    let limits = limits();
    let text = "flowchart LR\n  A[\"Waffle fi 12 سلام שלום ไทย 漢字 😀😁😂😃😄😅😆😇 ❤\u{fe0f} e\u{301}\"] -- \"**bold**\" --> B[\"$$x^2$$\"]";
    let doc = iteru::read(text, &limits).unwrap();
    FontSet::new(&fonts, &[]).with(|| draw(&doc, &limits));
    FontSet::new(&[], &fonts).with(|| draw(&doc, &limits));
});
