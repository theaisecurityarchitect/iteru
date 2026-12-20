//! Helpers that look at finished files: a strict little XML reader and a PNG
//! reader.

#![allow(dead_code)]

/// One element of an XML document as the reader saw it.
#[derive(Debug, Clone)]
pub struct Element {
    pub name: String,
    pub attributes: Vec<(String, String)>,
    pub depth: usize,
}

/// What the reader found in a document.
#[derive(Debug, Default)]
pub struct Xml {
    pub elements: Vec<Element>,
    pub text: String,
}

impl Xml {
    pub fn count(&self, name: &str) -> usize {
        self.elements.iter().filter(|e| e.name == name).count()
    }

    pub fn attribute(&self, element: &str, name: &str) -> Vec<&str> {
        self.elements
            .iter()
            .filter(|e| e.name == element)
            .flat_map(|e| e.attributes.iter())
            .filter(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
            .collect()
    }
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.')
}

fn check_text(s: &str, what: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        let end = tail
            .find(';')
            .ok_or_else(|| format!("an & without ; in {what}"))?;
        let name = &tail[..end];
        let ch = match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let code = if let Some(hex) = name.strip_prefix("#x") {
                    u32::from_str_radix(hex, 16).ok()
                } else if let Some(dec) = name.strip_prefix('#') {
                    dec.parse().ok()
                } else {
                    None
                };
                code.and_then(char::from_u32)
                    .ok_or_else(|| format!("unknown entity &{name}; in {what}"))?
            }
        };
        out.push(ch);
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    for c in s.chars() {
        let ok =
            matches!(c, '\t' | '\n' | '\r') || (c >= ' ' && c != '\u{fffe}' && c != '\u{ffff}');
        if !ok {
            return Err(format!("the character U+{:04X} in {what}", c as u32));
        }
    }
    Ok(out)
}

/// Reads an XML document and fails on anything that is not well formed.
/// It knows as much XML as Iteru writes: elements, attributes in double
/// quotes, text, the five named entities and numeric ones.
pub fn read_xml(src: &str) -> Result<Xml, String> {
    let mut xml = Xml::default();
    let mut stack: Vec<String> = Vec::new();
    let mut rest = src;
    let mut roots = 0;
    if let Some(r) = rest.strip_prefix("<?xml") {
        let end = r.find("?>").ok_or("the XML declaration does not end")?;
        rest = &r[end + 2..];
    }
    loop {
        let Some(lt) = rest.find('<') else {
            if !rest.trim().is_empty() {
                return Err("text after the root element".into());
            }
            break;
        };
        let text = &rest[..lt];
        if text.contains('>') && text.contains("]]>") {
            return Err("]]> in text".into());
        }
        if stack.is_empty() {
            if !text.trim().is_empty() {
                return Err("text outside the root element".into());
            }
        } else {
            xml.text.push_str(&check_text(text, "text")?);
            xml.text.push('\n');
        }
        rest = &rest[lt + 1..];
        if rest.starts_with('!') || rest.starts_with('?') {
            return Err("a comment, doctype or instruction: Iteru writes none".into());
        }
        let gt = rest.find('>').ok_or("a tag that does not end")?;
        let tag = &rest[..gt];
        rest = &rest[gt + 1..];
        if let Some(name) = tag.strip_prefix('/') {
            let open = stack.pop().ok_or("a closing tag without an opening one")?;
            if open != name {
                return Err(format!("<{open}> closed by </{name}>"));
            }
            continue;
        }
        let (tag, empty) = match tag.strip_suffix('/') {
            Some(t) => (t, true),
            None => (tag, false),
        };
        let name_end = tag.find(|c: char| !is_name_char(c)).unwrap_or(tag.len());
        let name = &tag[..name_end];
        if name.is_empty() {
            return Err("a tag without a name".into());
        }
        let mut attributes: Vec<(String, String)> = Vec::new();
        let mut a = &tag[name_end..];
        loop {
            let trimmed = a.trim_start();
            if trimmed.is_empty() {
                break;
            }
            if trimmed.len() == a.len() {
                return Err(format!("no space before an attribute of <{name}>"));
            }
            a = trimmed;
            let eq = a
                .find('=')
                .ok_or_else(|| format!("an attribute of <{name}> without a value"))?;
            let key = &a[..eq];
            if key.is_empty() || !key.chars().all(is_name_char) {
                return Err(format!("the attribute name {key:?} of <{name}>"));
            }
            a = a[eq + 1..]
                .strip_prefix('"')
                .ok_or_else(|| format!("the value of {key} is not in double quotes"))?;
            let close = a
                .find('"')
                .ok_or_else(|| format!("the value of {key} does not end"))?;
            let value = &a[..close];
            if value.contains('<') {
                return Err(format!("a < in the value of {key}"));
            }
            if attributes.iter().any(|(k, _)| k == key) {
                return Err(format!("the attribute {key} of <{name}> twice"));
            }
            attributes.push((key.to_string(), check_text(value, key)?));
            a = &a[close + 1..];
        }
        if stack.is_empty() {
            roots += 1;
            if roots > 1 {
                return Err("more than one root element".into());
            }
        }
        xml.elements.push(Element {
            name: name.to_string(),
            attributes,
            depth: stack.len(),
        });
        if !empty {
            stack.push(name.to_string());
        }
    }
    if let Some(open) = stack.pop() {
        return Err(format!("<{open}> is never closed"));
    }
    if roots != 1 {
        return Err("no root element".into());
    }
    Ok(xml)
}

/// The elements and attributes an Iteru SVG may contain. Anything else, and
/// above all anything that runs code or loads something, fails.
pub fn check_svg_is_harmless(xml: &Xml) -> Result<(), String> {
    const ELEMENTS: &[&str] = &[
        "svg", "title", "desc", "g", "rect", "ellipse", "line", "polygon", "polyline", "path",
        "text", "tspan", "image", "animate",
    ];
    const ATTRIBUTES: &[&str] = &[
        "xmlns",
        "width",
        "height",
        "viewBox",
        "role",
        "aria-label",
        "aria-roledescription",
        "aria-labelledby",
        "aria-describedby",
        "id",
        "class",
        "data-id",
        "data-from",
        "data-to",
        "x",
        "y",
        "x1",
        "y1",
        "x2",
        "y2",
        "cx",
        "cy",
        "rx",
        "ry",
        "points",
        "d",
        "fill",
        "fill-opacity",
        "stroke",
        "stroke-opacity",
        "stroke-width",
        "stroke-dasharray",
        "stroke-linecap",
        "stroke-linejoin",
        "font-family",
        "font-size",
        "font-weight",
        "font-style",
        "text-decoration",
        "text-anchor",
        "unicode-bidi",
        "textLength",
        "lengthAdjust",
        "transform",
        "xml:space",
        "href",
        "preserveAspectRatio",
    ];
    for e in &xml.elements {
        if !ELEMENTS.contains(&e.name.as_str()) {
            return Err(format!("the element <{}>", e.name));
        }
        if e.name == "animate" {
            // Only dashes may move. Other values could change an address.
            let seconds = |v: &str| {
                v.strip_suffix('s')
                    .is_some_and(|n| n.parse::<f64>().is_ok())
            };
            for (k, v) in &e.attributes {
                let fine = match k.as_str() {
                    "attributeName" => v == "stroke-dashoffset",
                    "from" | "to" => v.parse::<f64>().is_ok_and(f64::is_finite),
                    "dur" => seconds(v),
                    "repeatCount" => v == "indefinite",
                    _ => false,
                };
                if !fine {
                    return Err(format!("{k}={v:?} of <animate>"));
                }
            }
            if !e.attributes.iter().any(|(k, _)| k == "attributeName") {
                return Err("an <animate> that does not say what".into());
            }
            continue;
        }
        for (k, v) in &e.attributes {
            if !ATTRIBUTES.contains(&k.as_str()) {
                return Err(format!("the attribute {k} of <{}>", e.name));
            }
            // Only a whole picture file may stand in an address.
            if k == "href"
                && !(e.name == "image"
                    && ["data:image/png;base64,", "data:image/jpeg;base64,"]
                        .iter()
                        .any(|start| v.starts_with(start)))
            {
                return Err(format!("the address {v:?} of <{}>", e.name));
            }
            let low = v.to_ascii_lowercase();
            if matches!(
                k.as_str(),
                "fill" | "stroke" | "transform" | "font-family" | "d" | "points"
            ) && (low.contains("url(") || low.contains("javascript:") || low.contains("data:"))
            {
                return Err(format!("the value {v:?} of {k}"));
            }
        }
    }
    Ok(())
}

/// A PNG that was read back.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// RGBA, row by row.
    pub data: Vec<u8>,
}

impl Picture {
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.width + x) * 4) as usize;
        [
            self.data[i],
            self.data[i + 1],
            self.data[i + 2],
            self.data[i + 3],
        ]
    }

    /// How many pixels differ clearly from `color`.
    pub fn count_unlike(&self, color: [u8; 4]) -> usize {
        self.data
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| {
                p.iter()
                    .zip(color)
                    .any(|(a, b)| (i32::from(*a) - i32::from(b)).abs() > 24)
            })
            .count()
    }
}

/// Reads a PNG file back with the `png` decoder.
pub fn read_png(bytes: &[u8]) -> Picture {
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "not a PNG file");
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().expect("a PNG header");
    let size = reader.output_buffer_size().expect("a size");
    let mut data = vec![0; size];
    let info = reader.next_frame(&mut data).expect("PNG pixels");
    assert_eq!(info.color_type, png::ColorType::Rgba);
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    data.truncate(info.buffer_size());
    Picture {
        width: info.width,
        height: info.height,
        data,
    }
}

/// A small repeatable random number source for the hostile input tests.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}
