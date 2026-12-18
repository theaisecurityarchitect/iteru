# Roadmap

The goal: every kind of diagram Mermaid has, read from its notation and drawn
at least as well, without a browser or JavaScript.
An item is ticked when it works, is tested and is documented.

## 1. Foundation
- [ ] Parser for the notation with errors that name line, column, reason and a suggestion
- [ ] The same diagrams as JSON, with a version and a JSON Schema generated from the Rust types
- [ ] Library API and command line program: `render`, `check`, `schema`
- [ ] Scene of shapes, lines and text, independent of the output; SVG, PNG
- [ ] Text measured with real fonts; line breaks, Markdown in labels, formulas, icons
- [ ] Themes and theme variables, `classDef`, `style`, `linkStyle`, front matter and `init` settings
- [ ] Limits for input size, depth, counts, pictures and time; hostile input tests and fuzzing
- [ ] The same input gives the same bytes
- [ ] Links and scripts in diagrams are data: nothing is loaded, no script reaches the SVG
- [ ] Comparison with published example diagrams of every kind

## 2. Layout
- [ ] Layered layout with few crossings, all directions, subgraphs with their own direction
- [ ] Routing of edges: curved, straight, right-angled; labels that cover nothing
- [ ] Tree, radial, force-directed and grid layouts where a kind needs them

## 3. Kinds of diagram
- [ ] Flowchart with all shapes, edges and subgraphs
- [ ] Sequence diagram: participants, messages, activation, loops, alternatives, parallel parts, notes, boxes, numbering
- [ ] Class diagram
- [ ] State diagram
- [ ] Entity relationship diagram
- [ ] Gantt chart
- [ ] Pie chart
- [ ] XY chart
- [ ] Quadrant chart
- [ ] Radar chart
- [ ] Mind map
- [ ] Timeline
- [ ] User journey
- [ ] Git graph
- [ ] Requirement diagram
- [ ] C4 diagrams
- [ ] Sankey diagram
- [ ] Block diagram
- [ ] Packet diagram
- [ ] Architecture diagram
- [ ] Kanban board
- [ ] Treemap
- [ ] ZenUML
- [ ] Any kind added to Mermaid since this list was written

## 4. Use in documents
- [ ] Scene as vectors in Medu's PDFs
- [ ] Scene as editable shapes for Kheru and Hieratic
- [ ] Accessible title and description
