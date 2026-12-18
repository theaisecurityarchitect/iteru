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

Iteru is at its very beginning. What works is ticked in the
[roadmap](docs/ROADMAP.md).
