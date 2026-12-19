//! PNG and JPEG files.
#![no_main]

use iteru::picture::Picture;
use iteru_fuzz::{draw, limits};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(picture) = Picture::new(data) else {
        return;
    };
    // What was cleaned once stays as it is.
    let again = Picture::new(picture.data()).expect("a cleaned picture can be read");
    assert!(again == picture, "a picture changes when it is read again");
    assert!(Picture::from_uri(&picture.to_uri()).is_ok_and(|p| p == picture));
    let limits = limits();
    let mut doc = iteru::read("flowchart LR\n  A@{ img: \"p\", w: 40, h: 40 }", &limits).unwrap();
    doc.meta.pictures.insert("p".into(), picture);
    draw(&doc, &limits);
});
