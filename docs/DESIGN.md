# Design

Decisions that hold until there is a good reason to change them.

1. **The input is data.** No general programming language. Repetition and
   conditions over supplied data are bounded.
2. **Simple by default, complete on demand.** A few words give a good-looking
   result. Everything can be adjusted.
3. **Scene first.** Every diagram becomes positioned shapes, lines and text.
   SVG, PNG, PDF and Office shapes are made from that.
4. **The layout is ours.** Established algorithms from the literature
   (layered layout after Sugiyama, network simplex, Brandes and Koepf).
5. **Mermaid is the yardstick** for the notation and for what a diagram means,
   not for every pixel. Mermaid is under the MIT licence: where a part is
   adapted, the notice is kept and `NOTICE` says so. It needs a browser, so it
   is never a dependency.
6. **Sizes from real font metrics**, with a small bundled font as a fallback.
