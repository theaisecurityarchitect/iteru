# Design

Decisions that hold until there is a good reason to change them.

1. **The input is data.** No general programming language. Repetition and
   conditions over supplied data are bounded.
2. **Simple by default, complete on demand.** A few words give a good-looking
   result. Everything can be adjusted.
3. **Scene first.** Every diagram becomes positioned shapes, lines and text.
   SVG, PNG, PDF and Office shapes are made from that.
4. **The layout is ours.** Established algorithms from the literature:
   layers after Sugiyama, ranks and places within a rank by network simplex
   after Gansner and others. One method for both keeps subgraphs exact: the
   left and right side of a subgraph are variables of the same problem.
   On a grid, and between blocks, lines are led around what is in their way,
   each on a track of its own. Texts on lines are placed last: they move along
   their line until they cover nothing, and if that fails the diagram is laid
   out again with more room, a few times at most.
5. **Mermaid is the yardstick** for the notation and for what a diagram means,
   not for every pixel. Mermaid is under the MIT licence: where a part is
   adapted, the notice is kept and `NOTICE` says so. It needs a browser, so it
   is never a dependency.
6. **Sizes from real font metrics.** Liberation Sans is bundled (0.4 MB for
   regular and bold, packed). It is as wide as Arial letter for letter, so an SVG
   that a viewer shows in Arial or Helvetica still fits its boxes. In a PNG
   the text is drawn from the bundled font. Italic is the upright face
   slanted, to save two more font files.
   A caller can hand over more fonts as a `font::FontSet`. Each character is
   taken from the first font that has it: the caller's main fonts, Liberation
   Sans, the caller's other fonts. The set holds for everything done inside
   `FontSet::with`, so a layout, its SVG and its PNG use the same one. Fonts
   installed on the machine are not searched: the same input has to give the
   same picture everywhere. An SVG names the families but does not hold the
   fonts, because that would need a style sheet; a viewer without them picks
   its own. A family without a bold font shows bold text in its normal one.
   A line with text from right to left is cut by the Unicode rules for both
   directions and put in the order it is seen in. A label goes the way its
   first letter says. Where a line it is broken into would turn the other way,
   a mark without width (U+200F or U+200E) stands in front of that line, so
   that every reader of the scene sets it alike. Signs that override the
   direction are dropped, as they can make a text read as something else.
   Words of Thai, Lao, Khmer and Burmese are found with the segmenter and the
   data of the Unicode project (feature `word-breaks`, 0.4 MB), and only when
   a text is too wide for its box, as the search takes time.
   Formulas are set with New Computer Modern Math (0.9 MB packed) and the measures
   in its `MATH` table. They leave Iteru as outlines, so no reader needs that
   font. The feature `bundled-math-font` can be switched off; the program
   that uses Iteru then hands in a font with `formula::MathFont::provide`,
   and without one a formula is shown in plain words.
   The fonts stand in the repository as they were published. `build.rs` packs
   them with deflate, and each is unpacked in memory when it is first needed,
   once. This makes the program 0.74 MB smaller; a run takes about 3 ms
   longer, and about 6 ms with a formula.
7. **The JSON is strict, the notation is forgiving.** In JSON every name that
   is used must be declared, unknown keys are errors, and an error names the
   place by its path. The notation declares names by using them, as Mermaid
   does. JSON keys are in `snake_case`, values that are words in `kebab-case`,
   and styling uses the words of Medu (`fill`, `stroke` with `paint`,
   `thickness` and `dash`, `color`, `size`, `weight`, `italic`).
8. **The model is plain Rust types** with `serde`, and the JSON Schema is
   generated from them with `schemars`, so the schema cannot drift from the
   reader.
9. **Dependencies are few and in Rust:** JSON (`serde`, `serde_json`,
   `serde_path_to_error`, `schemars`), text shaping and font reading
   (`harfrust`, and `read-fonts` that it is built on), the order of text in
   two directions (`unicode-bidi`), the words of scripts without spaces
   (`icu_segmenter`, optional), packing the bundled fonts (`flate2`), filling and stroking
   paths for PNG (`zeno`), PNG files (`png`) and reading JPEG files
   (`zune-jpeg`). No C code. `cargo deny` checks licences and advisories.
