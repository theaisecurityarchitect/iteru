# Iteru

Draw Mermaid diagrams without a browser.

*Iteru*, the great river, is what the Egyptians called the Nile. Everything
flowed along it.

Iteru reads diagrams in the Mermaid notation, which AI agents and people
already know, and draws them: as SVG, as PNG, and as a scene of shapes that
other programs place in their documents. It also takes the same diagrams as
JSON.

- **Rust only.** A library and a small command line program. No browser, no
  JavaScript, no external program.
- **Few dependencies.**
- **Safe with hostile input.** Nothing in the input is executed. No network, no
  files beyond those handed over, and limits everywhere.

Iteru draws flowcharts, sequence diagrams, entity relationship diagrams,
class diagrams, state diagrams, pie charts, Gantt charts, XY charts,
quadrant charts, radar charts, timelines, user journeys, packet diagrams,
kanban boards, treemaps, sankey diagrams, mind maps, git graphs,
requirement diagrams, C4 diagrams, block diagrams, architecture diagrams,
tree views, Ishikawa diagrams, Venn diagrams, Cynefin diagrams, event models,
Wardley maps, railroad diagrams, swimlanes, agent flows, data from JSON or
YAML and use cases. Sequence diagrams may also be written as ZenUML. These are
all the kinds of Mermaid 13.0, in its usual look or as if drawn by hand. What
works in detail is ticked in the [roadmap](docs/ROADMAP.md).

## Use

```sh
iteru render order.mmd -o order.svg
iteru render order.mmd --font NotoSansArabic.ttf -o order.png
iteru render order.mmd -o order.png --scale 2
iteru render order.json --format scene        # the shapes, as JSON
iteru render order.mmd --icons logos.json --picture photo=team.jpg -o order.svg
iteru check order.mmd                         # what is wrong, and where
iteru convert order.mmd                       # the diagram as JSON
iteru example gantt                           # a diagram of a kind in JSON, to begin with
iteru example gantt --mermaid                 # a shorter one in the Mermaid notation
iteru schema gantt                            # the JSON Schema of one kind
iteru schema                                  # that of all kinds, which is long
```

The input is a file or `-` for standard input, in the Mermaid notation or in
[JSON](docs/JSON.md); Iteru tells them apart by itself.

```mermaid
flowchart LR
    A([Start]) --> B{In stock?}
    B -- yes --> C[Pack]
    B -- no --> D[Order from supplier] --> C
```

In Rust:

```rust
let limits = iteru::Limits::default();
let diagram = iteru::read("flowchart LR\n  A --> B", &limits)?;
let scene = iteru::render(&diagram, &limits)?;
let svg = scene.to_svg();
let png = scene.to_png(2.0, &limits)?;
```

A program that has Iteru built in, such as an agent, does everything the
command line program does with one call. Icons, pictures and fonts come in as
text or bytes, never as paths:

```rust
let mut job = iteru::Job::new(text);          // Mermaid or JSON
job.format = iteru::Format::Png;              // Svg, Png, Scene or Diagram
job.pictures.push(("logo".into(), iteru::File::new("logo.png", png_bytes)));
let made = iteru::make(job.clone(), &limits)?; // made.bytes, made.kind, made.notes
let checked = iteru::check(job, &limits);     // the same without bytes
// On failure, error.to_json() gives each problem with line and column
// (Mermaid) or JSON Pointer (JSON), message and hint.
let start = iteru::example("flowchart");      // and mermaid_example, schema_of, kinds
```

The library reads no file, opens no connection, starts no thread and reads no
variable of the environment; it reads the clock for `Limits::max_time`. The
fonts that are handed over hold for that call only. `Limits` bounds what the
input can make large: the bytes of the diagram, of each picture, of each file
of icons and of all fonts together, the number of files handed over, nodes,
edges, depth, characters, points of the layout, items of the scene, pixels and
time. Memory follows from these; there is no limit of its own for it.

## Good to know

- Text is measured and, in a PNG, drawn with the bundled Liberation Sans. It
  is as wide as Arial, so an SVG also fits where only Arial or Helvetica is
  installed. Characters the font lacks get the room they will most likely
  need, and the viewer of an SVG picks a font for them; in a PNG they are
  missing, and the program says which. `--font <file>` hands over fonts for
  them, `--main-font <file>` a font for all text (in Rust: `font::FontSet`).
  Installed fonts are never used by themselves. Fonts for colourful emoji work
  too, whether they are painted (`COLR`) or hold pictures (`sbix`, `CBDT`), so
  `--font NotoColorEmoji.ttf` shows 🚀 in a PNG. An SVG names the font, and its
  viewer draws the colours.
- Text from right to left, also mixed with text from left to right, is set in
  the right order, and Chinese and Japanese text is broken between its signs.
  Thai, Lao, Khmer and Burmese, which have no spaces between words, are broken
  where a word ends. The feature `word-breaks` (0.4 MB) holds the data for it.
- Formulas between `$$` and `$$` are drawn as outlines with New Computer Modern
  Math (GUST Font License, 0.9 MB packed). `default-features = false` leaves the font
  out; see [the design](docs/DESIGN.md).
- 181 icons are built in (`fa:fa-truck` in a label, or on a node). Others, and
  pictures, are handed over by the caller; nothing is loaded from an address.
- Links in a diagram are kept as data. They are written into the SVG only with
  `--links` (`Scene::to_svg_with`), and only `http`, `https` and `mailto`.
- [Limits](crates/iteru/src/limits.rs) bound the size of the input, the
  number of parts, the nesting, the points the layout places, the size of
  the picture and the time. They can be changed by the caller. The time limit
  holds for each step on its own: drawing a diagram is one step, writing a PNG
  is another. The one call for programs (`make`, `check`) is one step with one
  clock for all of it. Reading a diagram is not stopped by the clock, as the
  size of the input bounds it. A picture is at most 32000 units wide and high,
  and a PNG at most 32000 pixels, so a chain of several hundred nodes ends in
  that limit and not in a picture.
- A comment is a whole line that starts with `%%`, as in Mermaid. After
  other text on a line the two signs are text.

Design decisions are in [docs/DESIGN.md](docs/DESIGN.md), licences of
included material in [NOTICE](NOTICE).
