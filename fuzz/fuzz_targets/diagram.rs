//! Text in the Mermaid notation, or JSON if it starts with a brace.
#![no_main]

use iteru_fuzz::{draw, error, limits};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    let limits = limits();
    match iteru::read(text, &limits) {
        Err(e) => error(&e),
        Ok(doc) => {
            // What was read can be written as JSON and read again.
            let json = doc.to_json();
            if json.len() <= limits.max_input_bytes {
                let again = iteru::from_json(&json, &limits);
                let again = again.unwrap_or_else(|e| panic!("{e}\n{json}"));
                assert!(again.to_json() == json, "JSON changes on its way");
            }
            draw(&doc, &limits);
        }
    }
});
