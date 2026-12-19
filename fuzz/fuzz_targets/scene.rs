//! A scene that did not come from Iteru.
#![no_main]

use iteru_fuzz::{limits, written};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    if let Ok(scene) = serde_json::from_str::<iteru::Scene>(text) {
        written(&scene, &limits());
    }
});
