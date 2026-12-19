//! Pictures made of pixels: PNG and JPEG files that a diagram has with it or
//! that a program hands over. Nothing is ever loaded from an address.

use std::sync::Arc;

use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::{Error, Problem, Result};

/// The kind of file a picture is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// PNG.
    Png,
    /// JPEG.
    Jpeg,
}

/// A picture file. In JSON it is written as an address that holds the whole
/// file: `data:image/png;base64,…`.
#[derive(Clone, PartialEq)]
pub struct Picture {
    format: Format,
    width: u32,
    height: u32,
    data: Arc<[u8]>,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self {
            format,
            width,
            height,
            data,
        } = self;
        write!(f, "{format:?} {width}x{height}, {} bytes", data.len())
    }
}

/// The most pixels along one side.
const MAX_SIDE: u32 = 16_384;

impl Picture {
    /// Takes a PNG or JPEG file. Its beginning has to say how large it is;
    /// whether the rest can be read shows when it is drawn.
    pub fn new(data: &[u8]) -> Result<Self> {
        let wrong = |why: &str| Err(Error::input(Problem::at_path("", why.to_string())));
        let (format, size) = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
            (Format::Png, png_size(data))
        } else if data.starts_with(&[0xff, 0xd8]) {
            (Format::Jpeg, jpeg_size(data))
        } else {
            return wrong("a picture is a PNG or a JPEG file");
        };
        let Some((width, height)) = size else {
            return wrong("the picture file is damaged: it does not say how large it is");
        };
        if !(1..=MAX_SIDE).contains(&width) || !(1..=MAX_SIDE).contains(&height) {
            return wrong("a picture is at most 16384 pixels wide and high");
        }
        Ok(Self {
            format,
            width,
            height,
            data: data.into(),
        })
    }

    /// Reads `data:image/png;base64,…`.
    pub fn from_uri(uri: &str) -> Result<Self> {
        let wrong = |why: &str| {
            Error::input(Problem::at_path("", why.to_string()).hint(
                "write the whole file as data:image/png;base64,… or data:image/jpeg;base64,…",
            ))
        };
        let rest = uri
            .trim()
            .strip_prefix("data:")
            .ok_or_else(|| wrong("a picture is written as a data address; nothing is loaded"))?;
        let (kind, text) = rest
            .split_once(',')
            .ok_or_else(|| wrong("the data of the picture is missing"))?;
        if !kind.to_ascii_lowercase().ends_with(";base64") {
            return Err(wrong("the data of a picture is written in base64"));
        }
        let data = decode(text).ok_or_else(|| wrong("the base64 of the picture is damaged"))?;
        Self::new(&data)
    }

    /// The picture as an address that holds the whole file.
    pub fn to_uri(&self) -> String {
        let mut out = format!("data:{};base64,", self.mime());
        encode(&self.data, &mut out);
        out
    }

    /// The name of the kind of file, such as `image/png`.
    pub fn mime(&self) -> &'static str {
        match self.format {
            Format::Png => "image/png",
            Format::Jpeg => "image/jpeg",
        }
    }

    /// The kind of file.
    pub fn format(&self) -> Format {
        self.format
    }

    /// The bytes of the file.
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// The width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// The height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Reads the pixels: RGBA, row by row. Nothing if the file is damaged.
    pub(crate) fn pixels(&self, max_pixels: u64) -> Option<Vec<u8>> {
        let count = u64::from(self.width) * u64::from(self.height);
        if count > max_pixels {
            return None;
        }
        match self.format {
            Format::Png => self.png_pixels(count as usize),
            Format::Jpeg => self.jpeg_pixels(count as usize),
        }
    }

    fn png_pixels(&self, count: usize) -> Option<Vec<u8>> {
        let mut decoder = png::Decoder::new_with_limits(
            std::io::Cursor::new(&self.data[..]),
            png::Limits {
                bytes: count.checked_mul(8)?.saturating_add(1 << 20),
            },
        );
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().ok()?;
        let mut buffer = vec![0; reader.output_buffer_size()?];
        let frame = reader.next_frame(&mut buffer).ok()?;
        if (frame.width, frame.height) != (self.width, self.height) {
            return None;
        }
        let samples = frame.color_type.samples();
        let mut out = Vec::with_capacity(count * 4);
        for row in buffer
            .chunks_exact(frame.line_size)
            .take(self.height as usize)
        {
            for px in row.chunks_exact(samples).take(self.width as usize) {
                out.extend_from_slice(&match *px {
                    [g] => [g, g, g, 255],
                    [g, a] => [g, g, g, a],
                    [r, g, b] => [r, g, b, 255],
                    [r, g, b, a] => [r, g, b, a],
                    _ => return None,
                });
            }
        }
        (out.len() == count * 4).then_some(out)
    }

    fn jpeg_pixels(&self, count: usize) -> Option<Vec<u8>> {
        use zune_jpeg::JpegDecoder;
        use zune_jpeg::zune_core::bytestream::ZCursor;
        use zune_jpeg::zune_core::colorspace::ColorSpace;
        use zune_jpeg::zune_core::options::DecoderOptions;
        let options = DecoderOptions::default()
            .set_max_width(MAX_SIDE as usize)
            .set_max_height(MAX_SIDE as usize)
            .jpeg_set_out_colorspace(ColorSpace::RGB);
        let mut decoder = JpegDecoder::new_with_options(ZCursor::new(&self.data[..]), options);
        let data = decoder.decode().ok()?;
        if data.len() != count * 3 {
            return None;
        }
        let mut out = Vec::with_capacity(count * 4);
        for px in data.as_chunks::<3>().0 {
            out.extend_from_slice(&[px[0], px[1], px[2], 255]);
        }
        Some(out)
    }
}

fn png_size(data: &[u8]) -> Option<(u32, u32)> {
    if data.get(12..16)? != b"IHDR" {
        return None;
    }
    let at = |i: usize| Some(u32::from_be_bytes(data.get(i..i + 4)?.try_into().ok()?));
    Some((at(16)?, at(20)?))
}

fn jpeg_size(data: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2;
    loop {
        // Any number of 0xff may stand in front of a mark.
        while data.get(i) == Some(&0xff) && data.get(i + 1) == Some(&0xff) {
            i += 1;
        }
        if *data.get(i)? != 0xff {
            return None;
        }
        let mark = *data.get(i + 1)?;
        let two = |at: usize| {
            Some(u32::from(u16::from_be_bytes(
                data.get(at..at + 2)?.try_into().ok()?,
            )))
        };
        match mark {
            // The frames: all of 0xc0 to 0xcf but tables and arithmetic ones.
            0xc0..=0xcf if !matches!(mark, 0xc4 | 0xc8 | 0xcc) => {
                return Some((two(i + 7)?, two(i + 5)?));
            }
            0x01 | 0xd0..=0xd8 => i += 2,
            0xd9 | 0xda => return None,
            _ => i += 2 + (two(i + 2)? as usize).max(2),
        }
    }
}

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn encode(data: &[u8], out: &mut String) {
    out.reserve(data.len().div_ceil(3) * 4);
    for part in data.chunks(3) {
        let b = [
            part[0],
            *part.get(1).unwrap_or(&0),
            *part.get(2).unwrap_or(&0),
        ];
        let v = u32::from_be_bytes([0, b[0], b[1], b[2]]);
        for i in 0..4 {
            out.push(if i <= part.len() {
                char::from(LETTERS[(v >> (18 - 6 * i)) as usize & 63])
            } else {
                '='
            });
        }
    }
}

fn decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut held) = (0u32, 0);
    let mut ended = false;
    for b in text.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => {
                ended = true;
                continue;
            }
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        };
        if ended {
            return None;
        }
        bits = bits << 6 | u32::from(v);
        held += 6;
        if held >= 8 {
            held -= 8;
            out.push((bits >> held) as u8);
        }
    }
    Some(out)
}

impl Serialize for Picture {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_uri())
    }
}

impl<'de> Deserialize<'de> for Picture {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let uri = String::deserialize(d)?;
        Self::from_uri(&uri).map_err(|e| {
            let why = match e {
                Error::Input(p) => p.first().map(|p| p.message.clone()).unwrap_or_default(),
                other => other.to_string(),
            };
            serde::de::Error::custom(why)
        })
    }
}

impl JsonSchema for Picture {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Picture".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "description": "A whole PNG or JPEG file as data:image/png;base64,… or data:image/jpeg;base64,…",
            "pattern": "^data:"
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_goes_both_ways() {
        for n in 0..9usize {
            let data: Vec<u8> = (0..n).map(|i| (i * 97 + 200) as u8).collect();
            let mut text = String::new();
            encode(&data, &mut text);
            assert_eq!(text.len() % 4, 0);
            assert_eq!(decode(&text).unwrap(), data);
        }
        assert!(decode("ab*c").is_none());
        assert!(decode("ab=c").is_none());
    }

    #[test]
    fn damaged_files_are_refused_or_not_drawn() {
        assert!(Picture::new(b"GIF89a").is_err());
        assert!(Picture::new(b"\x89PNG\r\n\x1a\n").is_err());
        assert!(Picture::new(&[0xff, 0xd8, 0xff, 0xc0, 0, 17]).is_err());
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend([0, 0, 0, 9, 0, 0, 0, 9, 8, 6, 0, 0, 0]);
        let p = Picture::new(&png).unwrap();
        assert_eq!((p.width(), p.height()), (9, 9));
        assert!(p.pixels(1000).is_none());
        let jpeg = [
            0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xc0, 0, 17, 8, 0, 5, 0, 7,
        ];
        let p = Picture::new(&jpeg).unwrap();
        assert_eq!((p.width(), p.height()), (7, 5));
        assert!(p.pixels(1000).is_none());
    }
}
