# Roadmap

The goal: every kind of diagram Mermaid has, read from its notation and drawn
at least as well, without a browser or JavaScript.
An item is ticked when it works, is tested and is documented. A ticked item
that names kinds of diagram holds for the kinds that are ticked in part 3.

## 1. Foundation
- [x] Parser for the notation with errors that name line, column, reason and a suggestion
- [x] The same diagrams as JSON, with a version and a JSON Schema generated from the Rust types ([format](JSON.md))
- [x] Library API and command line program: `render`, `check`, `convert`, `schema`
- [x] Scene of shapes, lines and text, independent of the output; SVG, PNG, scene as JSON
- [x] Text measured with a real font and shaped (kerning, ligatures, marks); line breaks; Markdown in labels
- [x] Text in scripts the bundled font lacks: fallback fonts, fonts supplied by the caller, right-to-left text mixed with left-to-right
- [x] Formulas in labels (`$$…$$`), drawn as outlines, with a bundled font that can be left out
- [x] Icons in labels and nodes: 181 of our own, those a diagram has with it, SVG files and packs in the format of Iconify handed over by the caller
- [x] Pictures (PNG, JPEG) in nodes of flowcharts, from the diagram or the caller, in SVG, PNG and the scene
- [x] Themes (`default`, `neutral`, `dark`, `forest`, `base`) and theme variables, `classDef`, `style`, `linkStyle`, front matter and `init` settings
- [x] The hand-drawn look (`look: handDrawn`), for every kind
- [x] Limits for input size, depth, counts, pictures and time, each with a test that reaches it; tests with hostile and mutated input
- [x] Fuzzing with coverage feedback: six targets for all that is read ([how](../CONTRIBUTING.md))
- [x] Fuzzing that runs by itself, once a week
- [x] [Threat model](THREAT-MODEL.md) for the whole of Iteru, each threat with its control, its test and what stays open
- [x] Photos and other pictures lose what they say besides their pixels, such as where they were taken
- [x] The same input gives the same bytes
- [x] Links and scripts in diagrams are data: nothing is loaded, no script reaches the SVG
- [x] Links as an option of the SVG output, for callers that want them (only `http`, `https`, `mailto`)
- [x] Comparison with published example diagrams of every kind: all 522 examples of Mermaid's public manual (version 13) are drawn, and each picture was looked at; brand icons in them are left out unless a pack is handed over
- [x] Embedded diagrams: a whole diagram of any kind inside a node of a flowchart or a state, up to four deep

## 2. Layout
- [x] Layered layout with few crossings, in all four directions, with nested subgraphs, cycles and self-loops
- [x] Subgraphs with their own direction; a subgraph that edges end at is laid out as one piece
- [x] Titles of subgraphs, namespaces, states and boundaries that keep clear of the edges, or cover them where there is no room
- [x] Edges that leave a rank straight, each at a place of its own on the side of its node, so that they do not run through neighbours or the frames beside them; in tangles one may still cut a corner
- [x] Several edges from a node to itself, each with a loop and a label of its own
- [x] Curved edges (`basis`) and labels on edges with room of their own
- [x] The other curve styles checked by eye and tested: straight, rounded, right-angled, smooth
- [x] Labels in dense diagrams move along their line, and ranks or grid gaps grow, until they cover nothing; only in tangles a few still touch a line
- [x] Ranking for very large graphs: 2000 nodes with 4000 edges, the most the limits allow, take less than a second
- [x] Grid layout (`layout: grid`): rows and columns by hand or found, groups with a grid of their own, alignment, stacks in a cell, right-angled lines around the nodes with arcs where they cross
- [x] Grid layout: `lineHops: gap` leaves a gap, and labels keep clear of other lines where there is room
- [x] Mind maps: branches to both sides, or all around the root with `layout: radial`. No other kind needs a tree, radial or force-directed layout of its own

## 3. Kinds of diagram
- [x] Flowchart: the fifteen bracket shapes, all kinds of edges and arrowheads, edge labels, chains and `&`, subgraphs, classes and styles
- [x] Flowchart: the further shapes of `@{ shape: ... }`, 49 in all
- [x] Flowchart: icons and images
- [x] Sequence diagram: participants of all eight kinds, messages, activation, loops, alternatives, parallel and critical parts, breaks, coloured regions, notes, boxes, numbering, creating and destroying
- [x] Sequence diagram: the newer arrows (half heads, central connections), menus on participants as data
- [x] Entity relationship diagram: entities with attributes, keys and comments, relationships with all cardinalities, aliases, direction, classes and styles; subgraphs, also nested, with relationships to them
- [x] Class diagram: classes with attributes, methods, visibility, static and abstract members, type parameters and annotations; all relations with labels and cardinalities, lollipop interfaces; notes; namespaces, also nested; direction, styles and style classes
- [x] Class diagram: a layout that keeps diagrams with namespaces compact
- [x] State diagram: states with texts, start and end, choices, forks and joins, states inside states, regions that run side by side, transitions with labels and to the state itself, notes, direction, styles and classes
- [x] State diagram: a direction of its own inside a state
- [x] State diagram: notes to the left and right in diagrams that run sideways; notes and loops on one side take no room on the other
- [x] Class diagram: texts at the ends of many relations that meet on one side of a class keep clear of one another
- [x] Gantt chart: sections, tasks with a start, an end, a length, "after" and "until", done, active, critical, milestones and lines down the chart; days that do not count; date and axis formats, distance between marks, the start of the week, an axis on top, the compact form, links, and the Gantt theme variables
- [x] Gantt chart: lines down the chart leave the texts of the tasks free
- [x] Gantt chart: a line for today, from a date in the JSON or with `--today`; `todayMarker off`. Iteru does not ask the clock, and a `click` with a callback is never executed
- [x] Pie chart: slices with shares, legend, values in the legend, title, text position and the pie theme variables
- [x] XY chart: bars and lines over names or numbers, several series side by side, texts at the points of lines, a legend, both directions, values on the bars, axis settings and colours
- [x] Quadrant chart: the four quarters with their texts, texts at both ends of both axes, points with a radius, colours and classes, sizes and colours from the settings
- [x] Radar chart: axes, curves by position and by name, a scale with rings, round or with corners, a legend, sizes and colours from the settings
- [x] Mind map: the root in the middle with branches to both sides, six outlines, Markdown texts, classes, icons
- [x] Timeline: periods with their events, sections, both directions, one colour for each section or period
- [x] User journey: steps with scores as faces, the people of each step with a legend, sections
- [x] Git graph: commits, branches with their order, merges, picked commits, tags and the three kinds of commit; left to right, down and up; steps that cannot be done are refused
- [x] Requirement diagram: the six types of requirement, elements, the seven relations, directions, classes and styles
- [x] C4 diagrams: the five levels, people, systems, containers and components as boxes, databases and queues, nested boundaries, deployment nodes, relations with technology, numbered relations in dynamic diagrams, styles
- [x] C4 diagrams: elements beside one another where a relation says so, rows of a given length, texts moved by hand, icons, tags as classes
- [x] Sankey diagram: flows as bands as wide as their amounts, things in columns by the order of the flows, four ways to align them, names with amounts that keep clear of each other
- [x] Block diagram: columns, blocks over several columns, spaces, block arrows to all sides, groups in groups, all shapes of the flowchart, edges with texts, classes and styles
- [x] Block diagram: edges that run around the blocks in their way
- [x] Packet diagram: fields by their bits or by their length, rows of bits with their numbers, texts fitted to their field, sizes and colours from the settings
- [x] Architecture diagram: services with five pictures of our own, junctions, groups in groups, edges by their sides and at frames, texts on edges, alignments
- [x] Architecture diagram: pictures handed over by the caller
- [x] Kanban board: columns with tasks, ticket, person and priority of a task, links to tickets as data
- [x] Treemap: tiles with areas by their values, groups in groups with their sums, classes, sizes from the settings
- [x] ZenUML, read as a sequence diagram: calls in calls, answers, creation, messages that do not wait, choices, loops, parallel parts, try and catch, groups, remarks
- [x] Agent flow: types of steps, data on them, flows in flows, folded flows, connectors, global steps
- [x] Cynefin: the five domains with their entries, transitions with texts
- [x] Event modeling: frames in lanes, namespaces, data in frames and in blocks, edges as written or by what can be the cause
- [x] Ishikawa (fishbone): causes of causes to any depth, bones above and below the spine
- [x] Data from JSON and YAML as linked cards: paths, folding, styles, four directions
- [x] Railroad diagram: EBNF (W3C and ISO), ABNF, PEG and calls, long rules in several rows
- [x] Swimlanes: a flowchart in lanes, level or upright, with frames in lanes
- [x] Tree view: set in or drawn with lines, descriptions, highlights, icons for files and folders
- [x] Use case diagram: three kinds of actors and pictures, business marks, stereotypes, boundaries, includes, extends and generalizations, notes, tables of data
- [x] Venn diagram: sets and overlaps of given sizes, texts in each part, styles
- [x] Wardley map: components, anchors, links with flows, evolution, pipelines, stages, notes, annotations, forces; names look for a free place
- [ ] Any kind added to Mermaid since this list was checked (last check: Mermaid 13.0, December 2026)

## 4. Use in documents
- [x] Scene as editable shapes in PowerPoint, done by Kheru
- [x] SVG with a PNG for older programs in Word files: Hieratic takes the pictures of all kinds
- [x] Scene as editable shapes in Word files, done by Hieratic
- [x] Scene in PDFs, done by Medu
- [x] Accessible title and description, in the scene and in the SVG

## 5. What is read and not yet used, or refused
- [ ] Icons from SVG files with gradients, texts, clipping and the even-odd rule
- [ ] Fonts with coloured pictures, such as those for emoji
- [x] Line breaks between the words of Thai, Lao, Khmer and Burmese
- [x] ZenUML: colours and widths of participants, icons for further annotators
- [x] Tree view: classes with styles of their own
- [x] Edges that move, in the SVG, and a curve for a single edge, in flowcharts
- [ ] C4 diagrams: shadows, other outlines, a legend of the tags
