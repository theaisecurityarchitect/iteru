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
5. **Mermaid is the yardstick** for the notation and for what a diagram means,
   not for every pixel. Mermaid is under the MIT licence: where a part is
   adapted, the notice is kept and `NOTICE` says so. It needs a browser, so it
   is never a dependency.
6. **Sizes from real font metrics.** Liberation Sans is bundled (about 0.8 MB
   for regular and bold). It is as wide as Arial letter for letter, so an SVG
   that a viewer shows in Arial or Helvetica still fits its boxes. In a PNG
   the text is drawn from the bundled font. Italic is the upright face
   slanted, to save two more font files.
   Formulas are set with New Computer Modern Math (1.3 MB) and the measures
   in its `MATH` table. They leave Iteru as outlines, so no reader needs that
   font. The feature `bundled-math-font` can be switched off; the program
   that uses Iteru then hands in a font with `formula::MathFont::provide`,
   and without one a formula is shown in plain words.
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
   (`harfrust`, and `read-fonts` that it is built on), filling and stroking
   paths for PNG (`zeno`), PNG files (`png`) and reading JPEG files
   (`zune-jpeg`). No C code. `cargo deny` checks licences and advisories.
