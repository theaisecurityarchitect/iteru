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
    /// How the stored rows have to be turned to stand upright, in the numbers
    /// of Exif: 1 is as they are.
    turn: u8,
    /// Where in the file that number is, and whether its low byte is first.
    turn_at: Option<(usize, bool)>,
    data: Arc<[u8]>,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self {
            format,
            width,
            height,
            data,
            ..
        } = self;
        write!(f, "{format:?} {width}x{height}, {} bytes", data.len())
    }
}

/// The most pixels along one side.
const MAX_SIDE: u32 = 16_384;

impl Picture {
    /// Takes a PNG or JPEG file. Its beginning has to say how large it is;
    /// whether the rest can be read shows when it is drawn.
    ///
    /// What the file says besides its pixels, such as where a photo was taken
    /// and with what, a small copy of it or data behind its end, is left out.
    /// Only its colours and how it is turned are kept.
    pub fn new(data: &[u8]) -> Result<Self> {
        let wrong = |why: &str| Err(Error::input(Problem::at_path("", why.to_string())));
        let (format, size, turn_at) = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
            (Format::Png, png_size(data), None)
        } else if data.starts_with(&[0xff, 0xd8]) {
            let (size, turn_at) = jpeg_size(data);
            (Format::Jpeg, size, turn_at)
        } else {
            return wrong("a picture is a PNG or a JPEG file");
        };
        let Some((mut width, mut height)) = size else {
            return wrong("the picture file is damaged: it does not say how large it is");
        };
        if !(1..=MAX_SIDE).contains(&width) || !(1..=MAX_SIDE).contains(&height) {
            return wrong("a picture is at most 16384 pixels wide and high");
        }
        let turn_in = |data: &[u8], turn_at: Option<(usize, bool)>| {
            let turn = turn_at.map_or(1, |(at, low_first)| data[at + usize::from(!low_first)]);
            if (1..=8).contains(&turn) { turn } else { 1 }
        };
        let turn = turn_in(data, turn_at);
        let (data, turn_at) = match format {
            Format::Png => (bare_png(data), None),
            Format::Jpeg => {
                let bare = bare_jpeg(data, turn);
                // A file whose parts are in such disorder that what is left
                // reads differently would be shown differently by others.
                let (again, turn_at) = jpeg_size(&bare);
                if again != size
                    || turn_in(&bare, turn_at) != turn
                    || bare_jpeg(&bare, turn) != bare
                {
                    return wrong(
                        "the picture file is damaged: its parts are in disorder or not whole",
                    );
                }
                (bare, turn_at)
            }
        };
        if turn > 4 {
            std::mem::swap(&mut width, &mut height);
        }
        Ok(Self {
            format,
            width,
            height,
            turn,
            turn_at,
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

    /// The file with its rows said to be upright as they are stored. Who shows
    /// it has to turn it as [`Picture::turn`] says; some viewers would do so
    /// by themselves and others not.
    pub(crate) fn plain_uri(&self) -> String {
        match self.turn_at.filter(|_| self.turn != 1) {
            None => self.to_uri(),
            Some((at, low_first)) => {
                let mut data = self.data.to_vec();
                data[at..at + 2].copy_from_slice(if low_first { &[1, 0] } else { &[0, 1] });
                let mut out = format!("data:{};base64,", self.mime());
                encode(&data, &mut out);
                out
            }
        }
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

    /// How the stored rows have to be turned to stand upright, in the numbers
    /// that Exif uses in photos: 1 not at all, 3 half around, 6 a quarter with
    /// the clock, 8 a quarter against it, and 2, 4, 5 and 7 mirrored. The width
    /// and the height are those of the upright picture.
    pub fn turn(&self) -> u8 {
        self.turn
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
            Format::Jpeg => Some(self.upright(self.jpeg_pixels(count as usize)?)),
        }
    }

    /// Turns stored rows as the file says.
    fn upright(&self, stored: Vec<u8>) -> Vec<u8> {
        if self.turn == 1 {
            return stored;
        }
        let (w, h) = (self.width as usize, self.height as usize);
        // The length of a stored row and the number of rows.
        let (sw, sh) = if self.turn > 4 { (h, w) } else { (w, h) };
        let pixels = stored.as_chunks::<4>().0;
        let mut out = Vec::with_capacity(stored.len());
        for y in 0..h {
            for x in 0..w {
                let (sx, sy) = match self.turn {
                    2 => (sw - 1 - x, y),
                    3 => (sw - 1 - x, sh - 1 - y),
                    4 => (x, sh - 1 - y),
                    5 => (y, x),
                    6 => (y, sh - 1 - x),
                    7 => (sw - 1 - y, sh - 1 - x),
                    _ => (sw - 1 - y, x),
                };
                out.extend_from_slice(&pixels[sy * sw + sx]);
            }
        }
        out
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
        // A file that breaks off would be shown with a grey rest. Without its
        // end mark every gap counts; one that only lacks the mark is fine,
        // unless nobody can tell how much more there should be.
        let ends = self.data.ends_with(&[0xff, 0xd9]);
        let grows = jpeg_marks(&self.data, &mut None).is_some_and(|f| f.0 == PROGRESSIVE);
        let mut file = std::borrow::Cow::from(&self.data[..]);
        if !ends && !grows {
            file.to_mut().extend([0xff, 0xd9]);
        }
        let options = DecoderOptions::default()
            .set_strict_mode(!ends)
            .set_max_width(MAX_SIDE as usize)
            .set_max_height(MAX_SIDE as usize)
            .jpeg_set_out_colorspace(ColorSpace::RGB);
        let mut decoder = JpegDecoder::new_with_options(ZCursor::new(&file[..]), options);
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
    // The part with the size has to be there whole, with its checksum.
    if !data.get(8..33)?.starts_with(b"\0\0\0\x0dIHDR") {
        return None;
    }
    let at = |i: usize| Some(u32::from_be_bytes(data.get(i..i + 4)?.try_into().ok()?));
    Some((at(16)?, at(20)?))
}

/// The stored width and height, and where the file says how it is turned.
type Head = (Option<(u32, u32)>, Option<(usize, bool)>);

/// The mark of a picture that gets finer with each part of the file.
const PROGRESSIVE: u8 = 0xc2;

fn jpeg_size(data: &[u8]) -> Head {
    let mut turn_at = None;
    let frame = jpeg_marks(data, &mut turn_at);
    (frame.map(|(_, w, h)| (w, h)), turn_at)
}

/// Where a part with Exif data holds the number for the turn.
fn exif_turn(data: &[u8], from: usize, to: usize) -> Option<(usize, bool)> {
    let part = data.get(from..to)?;
    let tiff = part.strip_prefix(b"Exif\0\0")?;
    let low_first = match tiff.get(..4)? {
        b"II*\0" => true,
        b"MM\0*" => false,
        _ => return None,
    };
    let two = |at: usize| {
        let b: [u8; 2] = tiff.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if low_first {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        })
    };
    let b: [u8; 4] = tiff.get(4..8)?.try_into().ok()?;
    let list = if low_first {
        u32::from_le_bytes(b)
    } else {
        u32::from_be_bytes(b)
    } as usize;
    // The list may claim more entries than the part has room for.
    let room = tiff.len().saturating_sub(list.saturating_add(2)) / 12;
    (0..usize::from(two(list)?).min(room)).find_map(|i| {
        let entry = list + 2 + 12 * i;
        // The turn is one short number.
        (two(entry)? == 0x0112 && two(entry + 2)? == 3 && two(entry + 8).is_some())
            .then_some((from + 6 + entry + 8, low_first))
    })
}

/// The kind of the picture, its width and its height.
fn jpeg_marks(data: &[u8], turn_at: &mut Option<(usize, bool)>) -> Option<(u8, u32, u32)> {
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
                // A shorter part would take its numbers from the next one.
                if two(i + 2)? < 11 {
                    return None;
                }
                return Some((mark, two(i + 7)?, two(i + 5)?));
            }
            0x01 | 0xd0..=0xd8 => i += 2,
            0xd9 | 0xda => return None,
            0xe1 if turn_at.is_none() => {
                let long = (two(i + 2)? as usize).max(2);
                *turn_at = exif_turn(data, i + 4, i + 2 + long);
                i += 2 + long;
            }
            _ => i += 2 + (two(i + 2)? as usize).max(2),
        }
    }
}

/// The PNG with only the parts that say how its pixels look. A part that is
/// not there whole ends it, since nobody can tell what its bytes are: the
/// picture is damaged then, and that shows when it is drawn.
fn bare_png(data: &[u8]) -> Vec<u8> {
    const KEPT: [&[u8]; 12] = [
        b"IHDR", b"PLTE", b"IDAT", b"IEND", b"tRNS", b"gAMA", b"cHRM", b"sRGB", b"iCCP", b"cICP",
        b"sBIT", b"pHYs",
    ];
    let (mut out, mut rest) = (data[..8].to_vec(), &data[8..]);
    while let Some(long) = rest.first_chunk::<4>() {
        let whole = (u32::from_be_bytes(*long) as usize).saturating_add(12);
        let Some(part) = rest.get(..whole) else {
            break;
        };
        let name = &part[4..8];
        if KEPT.contains(&name) {
            out.extend_from_slice(part);
        }
        if name == b"IEND" {
            break;
        }
        rest = &rest[whole..];
    }
    out
}

/// The JPEG with only the parts that say how its pixels look, and with Exif
/// data that says nothing but how it is turned, if it is.
fn bare_jpeg(data: &[u8], turn: u8) -> Vec<u8> {
    let mut out = vec![0xff, 0xd8];
    let exif = (2..=8).contains(&turn).then(|| {
        let mut part =
            b"\xff\xe1\0\x22Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0".to_vec();
        part.extend([turn, 0, 0, 0, 0, 0, 0]);
        part
    });
    let mut exif = exif.unwrap_or_default();
    let mut i = 2;
    // Pixels follow the part that announces them. Anything else between two
    // parts is not of the picture.
    let mut pixels = false;
    while i < data.len() {
        let start = i;
        while i < data.len()
            && !(data[i] == 0xff
                && data
                    .get(i + 1)
                    .is_some_and(|m| !matches!(m, 0 | 1 | 0xd0..=0xd8 | 0xff)))
        {
            i += 1;
        }
        if pixels {
            let end = data[start..i].iter().rposition(|b| *b != 0xff);
            out.extend_from_slice(&data[start..end.map_or(start, |k| start + k + 1)]);
        }
        let Some(&mark) = data.get(i + 1) else {
            break;
        };
        pixels = mark == 0xda;
        if mark == 0xd9 {
            out.extend([0xff, 0xd9]);
            break;
        }
        let long = data
            .get(i + 2..i + 4)
            .map_or(0, |b| usize::from(u16::from_be_bytes([b[0], b[1]])));
        let end = i + 2 + long.max(2);
        // A part that breaks off ends the picture, as in a PNG.
        let Some(part) = data.get(i..end) else {
            break;
        };
        let holds = part.get(4..).unwrap_or_default();
        match mark {
            // JFIF without its small copy of the picture.
            0xe0 if holds.starts_with(b"JFIF\0") && holds.len() >= 14 => {
                out.extend_from_slice(&[0xff, 0xe0, 0, 16]);
                out.extend_from_slice(&holds[..12]);
                out.extend([0, 0]);
            }
            // How the colours are mixed: twelve bytes, whatever follows.
            0xee if holds.starts_with(b"Adobe") && holds.len() >= 12 => {
                out.append(&mut exif);
                out.extend_from_slice(&[0xff, 0xee, 0, 14]);
                out.extend_from_slice(&holds[..12]);
            }
            // Frames, tables, pixels and the profile of the colours.
            0xc0..=0xcf | 0xda..=0xdd | 0xe2
                if mark != 0xc8 && (mark != 0xe2 || holds.starts_with(b"ICC_PROFILE\0")) =>
            {
                // What says how the picture is turned stands before the rest.
                out.append(&mut exif);
                out.extend_from_slice(part);
            }
            // Everything else is not about the pixels, or nobody knows what
            // it is about.
            _ => {}
        }
        i = end;
    }
    out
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
        // Without its checksum the first part is not whole.
        assert!(Picture::new(&png).is_err());
        png.extend([0; 4]);
        let p = Picture::new(&png).unwrap();
        assert_eq!((p.width(), p.height()), (9, 9));
        assert!(p.pixels(1000).is_none());
        let jpeg = [
            0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xc0, 0, 17, 8, 0, 5, 0, 7,
        ];
        // The part with the size breaks off.
        assert!(Picture::new(&jpeg).is_err());
        let jpeg = [&jpeg[..], &[3, 1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0]].concat();
        let p = Picture::new(&jpeg).unwrap();
        assert_eq!((p.width(), p.height()), (7, 5));
        assert!(p.pixels(1000).is_none());
    }
}
