//! Formulas in a label.
#![no_main]

use iteru_fuzz::{draw, limits};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    let limits = limits();
    let label: String = text.chars().filter(|c| !"\"\n\r".contains(*c)).collect();
    if let Ok(doc) = iteru::read(&format!("flowchart LR\n  A[\"$${label}$$\"]"), &limits) {
        draw(&doc, &limits);
    }
});
