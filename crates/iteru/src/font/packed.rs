//! The bundled fonts, which stand in the program packed (see `build.rs`).

use std::io::Read;
use std::sync::OnceLock;

use flate2::read::DeflateDecoder;

/// A font file that is unpacked when it is first asked for, once.
pub(crate) struct Packed {
    packed: &'static [u8],
    data: OnceLock<Vec<u8>>,
}

impl Packed {
    /// Takes what `build.rs` wrote: the length in four bytes, then the font.
    pub(crate) const fn new(packed: &'static [u8]) -> Self {
        Self {
            packed,
            data: OnceLock::new(),
        }
    }

    pub(crate) fn get(&'static self) -> &'static [u8] {
        self.data.get_or_init(|| {
            let (len, rest) = self.packed.split_first_chunk().expect("a length");
            let len = u32::from_le_bytes(*len);
            let mut data = Vec::with_capacity(len as usize);
            DeflateDecoder::new(rest)
                .take(u64::from(len))
                .read_to_end(&mut data)
                .expect("the bundled fonts are packed well");
            assert_eq!(data.len(), len as usize, "a bundled font is whole");
            data
        })
    }
}

/// A bundled font by the name of its file.
macro_rules! packed {
    ($name:literal) => {
        $crate::font::packed::Packed::new(include_bytes!(concat!(
            env!("OUT_DIR"),
            "/",
            $name,
            ".deflate"
        )))
    };
}
pub(crate) use packed;
