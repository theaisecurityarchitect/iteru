//! Glyphs with colours of their own. The fonts are made here, so that every
//! colour in them is known.

mod common;

use common::{Picture, read_png};
use iteru::Limits;
use iteru::font::{FontFile, FontSet};
use iteru::scene::{Item, Scene, TextLine};

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
/// Inside of a box.
const PAPER: [u8; 4] = [236, 236, 255, 255];

#[derive(Default)]
struct Bytes(Vec<u8>);

impl Bytes {
    fn u8(mut self, v: u8) -> Self {
        self.0.push(v);
        self
    }
    fn u16(mut self, v: u16) -> Self {
        self.0.extend(v.to_be_bytes());
        self
    }
    fn all(self, v: &[i32]) -> Self {
        v.iter().fold(self, |b, v| b.u16(*v as u16))
    }
    fn u24(mut self, v: u32) -> Self {
        self.0.extend(&v.to_be_bytes()[1..]);
        self
    }
    fn u32(mut self, v: u32) -> Self {
        self.0.extend(v.to_be_bytes());
        self
    }
    /// A number of 2.14 bits.
    fn part(self, v: f32) -> Self {
        self.u16((v * 16384.0).round() as i16 as u16)
    }
    fn add(mut self, v: &[u8]) -> Self {
        self.0.extend(v);
        self
    }
}

fn b() -> Bytes {
    Bytes::default()
}

/// From red to blue.
fn line() -> Vec<u8> {
    let line = b().u8(0).u16(2).part(0.0).u16(0).part(1.0);
    line.part(1.0).u16(1).part(1.0).0
}

/// An outline filled with something.
fn inside(glyph: u16, fill: &[u8]) -> Vec<u8> {
    b().u8(10).u24(6).u16(glyph).add(fill).0
}

fn solid(color: u16, alpha: f32) -> Vec<u8> {
    b().u8(2).u16(color).part(alpha).0
}

fn composite(source: &[u8], mode: u8, below: &[u8]) -> Vec<u8> {
    let start = b().u8(32).u24(8).u8(mode).u24(8 + source.len() as u32);
    start.add(source).add(below).0
}

/// A font with a square from 0 to 1000 as glyph 1, its left half as glyph 2,
/// and empty glyphs for the characters from U+1F600 on, which the given
/// tables give colours to.
fn font(count: u16, more: Vec<(&[u8; 4], Vec<u8>)>) -> Vec<u8> {
    let glyphs = 3 + count;
    let square = |right: i32| {
        let g = b().all(&[1, 0, 0, right, 1000, 3, 0]).add(&[1, 1, 1, 1]);
        g.all(&[0, 0, right, 0, 0, 1000, 0, -1000]).add(&[0, 0]).0
    };
    let glyf = [square(1000), square(500)];
    let mut loca = b().u32(0).u32(0);
    let mut end = 0;
    for g in &glyf {
        end += g.len() as u32;
        loca = loca.u32(end);
    }
    for _ in 0..count {
        loca = loca.u32(end);
    }
    let cmap = b().all(&[0, 1, 3, 10]).u32(12).all(&[12, 0]);
    let cmap = cmap.u32(28).u32(0).u32(1);
    let cmap = cmap.u32(0x1f600).u32(0x1f600 + u32::from(count) - 1).u32(3);
    let head = b()
        .u32(0x10000)
        .u32(0)
        .u32(0)
        .u32(0x5f0f_3cf5)
        .all(&[0, 1000]);
    let head = head.add(&[0; 16]).all(&[0, 0, 1000, 1000, 0, 8, 2, 1, 0]);
    let hhea = b().u32(0x10000).all(&[800, -200, 0, 1000]).add(&[0; 22]);
    let maxp = b().u32(0x10000).u16(glyphs).all(&[4, 1]).add(&[0; 22]);
    let hmtx = (0..glyphs).fold(b(), |b, _| b.all(&[1000, 0]));
    let mut tables = vec![
        (b"cmap", cmap.0),
        (b"glyf", glyf.concat()),
        (b"head", head.0),
        (b"hhea", hhea.u16(glyphs).0),
        (b"hmtx", hmtx.0),
        (b"loca", loca.0),
        (b"maxp", maxp.0),
    ];
    tables.extend(more);
    tables.sort_by_key(|t| *t.0);
    let mut start = b().u32(0x10000).u16(tables.len() as u16).all(&[0, 0, 0]);
    let mut data = Vec::new();
    for (tag, table) in &tables {
        let at = 12 + 16 * tables.len() + data.len();
        start = start.add(*tag).u32(0).u32(at as u32);
        start = start.u32(table.len() as u32);
        data.extend(table);
        data.resize(data.len().next_multiple_of(4), 0);
    }
    start.add(&data).0
}

/// A font with one character for each way of painting.
fn painted(paints: &[Vec<u8>]) -> Vec<u8> {
    // The last character is of the older kind: red with a blue left half.
    let old = 34 + 4 * 2;
    let count = paints.len() as u16;
    let list = old + 6;
    let colr = b().all(&[1, 1]).u32(old).u32(34).u16(2).u32(list);
    let colr = colr.u32(0).u32(0).u32(0).u32(0);
    let colr = colr.all(&[1, 0, 2, 1]).u16(3 + count).all(&[0, 2]);
    let mut colr = colr.u32(u32::from(count));
    let mut at = 4 + 6 * paints.len();
    for (i, p) in paints.iter().enumerate() {
        colr = colr.u16(3 + i as u16).u32(at as u32);
        at += p.len();
    }
    let cpal = b().all(&[0, 2, 1, 2]).u32(14).u16(0);
    let cpal = cpal.add(&[0, 0, 255, 255]).add(&[255, 0, 0, 255]);
    let tables = vec![(b"COLR", colr.add(&paints.concat()).0), (b"CPAL", cpal.0)];
    font(count + 1, tables)
}

/// A font whose only character is a PNG file: red above, blue below.
fn pictured() -> Vec<u8> {
    let mut file = Vec::new();
    let mut e = png::Encoder::new(&mut file, 40, 40);
    e.set_color(png::ColorType::Rgba);
    let mut w = e.write_header().unwrap();
    let pixels = [[RED; 800], [BLUE; 800]].concat().concat();
    w.write_image_data(&pixels).unwrap();
    w.finish().unwrap();
    let glyph = b().all(&[0, 0]).add(b"png ").add(&file).0;
    let end = 4 + 4 * 5;
    let strike = b().all(&[40, 72]).u32(end).u32(end).u32(end).u32(end);
    let strike = strike.u32(end + glyph.len() as u32).add(&glyph);
    let sbix = b().all(&[1, 1]).u32(1).u32(12).add(&strike.0);
    font(1, vec![(b"sbix", sbix.0)])
}

fn line_of(items: &[Item]) -> Option<&TextLine> {
    items.iter().find_map(|i| match i {
        Item::Text(t) => Some(t),
        Item::Group(g) => line_of(&g.items),
        Item::Shape(_) => None,
    })
}

const SCALE: f64 = 20.0;

/// Draws text in one line and gives the colour of a glyph at a place in it,
/// counted in parts of its box from the lower left.
struct Drawn {
    picture: Picture,
    line: TextLine,
}

impl Drawn {
    fn new(font: Vec<u8>, text: &str) -> Self {
        let fonts = FontFile::read(font).unwrap();
        let limits = Limits::default();
        FontSet::new(&[], &fonts).with(|| {
            let doc = iteru::read(&format!("flowchart LR\n a[\"{text}\"]\n"), &limits).unwrap();
            let scene: Scene = iteru::render(&doc, &limits).unwrap();
            Self {
                picture: read_png(&scene.to_png(SCALE, &limits).unwrap()),
                line: line_of(&scene.items).unwrap().clone(),
            }
        })
    }

    fn at(&self, glyph: usize, x: f64, y: f64) -> [u8; 4] {
        let (l, k) = (&self.line, self.line.size * SCALE);
        let x = l.left() * SCALE + (glyph as f64 + x) * k;
        self.picture.pixel(x as u32, (l.y * SCALE - y * k) as u32)
    }
}

fn near(a: [u8; 4], b: [u8; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 12)
}

fn paints() -> Vec<Vec<u8>> {
    let linear = b()
        .u8(4)
        .u24(16)
        .all(&[0, 0, 1000, 0, 0, 1000])
        .add(&line());
    let radial = b().u8(6).u24(16).all(&[500, 500, 0, 500, 500, 500]);
    let radial = radial.add(&line());
    let sweep = b().u8(8).u24(12).all(&[500, 500]).part(-1.0).part(0.99999);
    let sweep = sweep.add(&line());
    let (all, half) = (inside(1, &solid(0, 1.0)), inside(2, &solid(1, 1.0)));
    vec![
        inside(1, &linear.0),
        inside(1, &radial.0),
        inside(1, &sweep.0),
        composite(&all, 7, &half), // red where no blue is
        composite(&all, 5, &half), // red where blue is
        inside(1, &solid(0xffff, 1.0)),
        composite(&half, 23, &all), // blue times red is black
    ]
}

#[test]
fn painted_glyphs_have_their_colours() {
    let text = "😀😁😂😃😄😅😆😇";
    let d = Drawn::new(painted(&paints()), text);
    let ink = [0x33, 0x33, 0x33, 255];
    let mixed = |t: f64| [(255.0 * (1.0 - t)) as u8, 0, (255.0 * t) as u8, 255];
    for (glyph, x, y, wanted) in [
        (0, 0.01, 0.5, RED),
        (0, 0.5, 0.2, mixed(0.5)),
        (0, 0.99, 0.5, BLUE),
        (1, 0.5, 0.5, RED),
        (1, 0.75, 0.5, mixed(0.5)),
        (1, 0.97, 0.97, BLUE),
        // Against the clock, from the right.
        (2, 0.9, 0.51, RED),
        (2, 0.5, 0.9, mixed(0.25)),
        (2, 0.1, 0.5, mixed(0.5)),
        (2, 0.9, 0.49, BLUE),
        (3, 0.25, 0.5, PAPER),
        (3, 0.75, 0.5, RED),
        (4, 0.25, 0.5, RED),
        (4, 0.75, 0.5, PAPER),
        (5, 0.5, 0.5, ink),
        (6, 0.25, 0.5, [0, 0, 0, 255]),
        (6, 0.75, 0.5, RED),
        (7, 0.25, 0.5, BLUE),
        (7, 0.75, 0.5, RED),
    ] {
        let got = d.at(glyph, x, y);
        assert!(
            near(got, wanted),
            "{glyph} {x} {y}: {got:?}, not {wanted:?}"
        );
    }
}

#[test]
fn glyphs_that_are_pictures_are_drawn() {
    let d = Drawn::new(pictured(), "😀");
    assert_eq!(d.at(0, 0.5, 0.75), RED);
    assert_eq!(d.at(0, 0.02, 0.98), RED);
    assert_eq!(d.at(0, 0.98, 0.25), BLUE);
    assert_eq!(d.at(0, 0.5, 1.05), PAPER);
    assert_eq!(d.at(0, 1.05, 0.5), PAPER);
    assert_eq!(d.at(0, 0.5, -0.05), PAPER);
}

#[test]
fn a_damaged_coloured_font_does_no_harm() {
    let limits = Limits {
        max_time: std::time::Duration::from_secs(5),
        ..Limits::default()
    };
    let doc = iteru::read("flowchart LR\n a[\"😀😁😂😃😄😅😆😇\"]\n", &limits).unwrap();
    let mut random = common::Rng(7);
    for whole in [painted(&paints()), pictured()] {
        for _ in 0..400 {
            let mut data = whole.clone();
            for _ in 0..1 + random.below(4) {
                let at = random.below(data.len());
                data[at] = [0, 1, 0x7f, 0x80, 0xff, random.next() as u8][random.below(6)];
            }
            let Ok(fonts) = FontFile::read(data) else {
                continue;
            };
            FontSet::new(&[], &fonts).with(|| {
                if let Ok(scene) = iteru::render(&doc, &limits) {
                    let _ = scene.to_png(1.0, &limits);
                }
            });
        }
    }
}

/// Writes the fonts as first inputs for the fuzzer.
#[test]
#[ignore = "writes files"]
fn write_seeds() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fuzz/seeds/font");
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(format!("{dir}/painted.ttf"), painted(&paints())).unwrap();
    std::fs::write(format!("{dir}/pictured.ttf"), pictured()).unwrap();
}

#[test]
fn a_very_large_glyph_is_whole() {
    let fonts = FontFile::read(painted(&paints())).unwrap();
    // A slow machine may take its time: how long it takes is not asked here.
    let limits = Limits {
        max_time: std::time::Duration::from_secs(600),
        ..Limits::default()
    };
    FontSet::new(&[], &fonts).with(|| {
        let text = "flowchart LR\n a[\"😇\"]:::x\n classDef x font-size:200px\n";
        let doc = iteru::read(text, &limits).unwrap();
        let scene = iteru::render(&doc, &limits).unwrap();
        let t = line_of(&scene.items).unwrap();
        // Once as it is, once larger than it is worked out with.
        for scale in [5.0, 10.0] {
            let picture = read_png(&scene.to_png(scale, &limits).unwrap());
            for (x, wanted) in [(0.01, BLUE), (0.49, BLUE), (0.51, RED), (0.99, RED)] {
                for y in [0.01, 0.3, 0.6, 0.99] {
                    let (px, py) = (t.left() + x * t.size, t.y - y * t.size);
                    let got = picture.pixel((px * scale) as u32, (py * scale) as u32);
                    assert!(near(got, wanted), "{scale} {x} {y}: {got:?}");
                }
            }
        }
    });
}
