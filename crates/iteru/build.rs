//! Packs the bundled fonts, so that a program with Iteru in it is smaller.
//! The font files themselves stay in the repository as they were published.
//! Nothing else is read, and nothing is written outside the folder Cargo
//! names for it.

use std::io::Write;
use std::path::Path;
use std::{env, fs};

use flate2::{Compression, write::DeflateEncoder};

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let out = env::var_os("OUT_DIR").expect("Cargo names the folder");
    let mut fonts = vec!["LiberationSans-Regular.ttf", "LiberationSans-Bold.ttf"];
    if env::var_os("CARGO_FEATURE_BUNDLED_MATH_FONT").is_some() {
        fonts.push("NewCMMath-Regular.otf");
    }
    for name in fonts {
        let path = Path::new("fonts").join(name);
        println!("cargo::rerun-if-changed={}", path.display());
        let data = fs::read(&path).expect("the font is there");
        // How long the font is stands in front, in four bytes.
        let mut packed = u32::try_from(data.len())
            .expect("a font is far smaller")
            .to_le_bytes()
            .to_vec();
        let mut encoder = DeflateEncoder::new(&mut packed, Compression::best());
        encoder.write_all(&data).expect("memory takes it");
        encoder.finish().expect("memory takes it");
        let to = Path::new(&out).join(format!("{name}.deflate"));
        fs::write(to, packed).expect("the folder can be written to");
    }
}
