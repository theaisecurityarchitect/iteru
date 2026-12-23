# Diagrams as JSON

Everything the Mermaid notation can say, Iteru also reads as JSON.
`iteru convert diagram.mmd` writes the JSON of a diagram, `iteru example pie`
prints the first example of a kind from this page (with `--mermaid` a short one
in the [Mermaid notation](MERMAID.md)), `iteru schema pie` the JSON
Schema of a kind, and `iteru check` says what is wrong with a file. A
file may have the fence of a Markdown code block around the diagram.

The rules are the same everywhere:

- A diagram is one object. `"iteru": 1` is the version of the format and
  `"kind"` says what follows: `flowchart`, `sequence`, `er`, `class`, `state`, `pie`, `gantt`,
  `xychart`, `quadrant`, `radar`, `timeline`, `journey`, `packet`,
  `kanban`, `treemap`, `sankey`, `mindmap`,
  `gitgraph`, `requirement`, `c4`, `block`, `architecture`, `treeview`, `ishikawa`, `venn`, `cynefin`, `eventmodeling`, `wardley`, `railroad`, `swimlane`, `agentflow`, `data` or `usecase`.
- Keys are in `snake_case`. An unknown key is an error that names the place
  (`/nodes/0/lable`) and the closest known key.
- A key is written once in an object. A key that is there twice is an error,
  so that no two readers of one file can see two different diagrams.
- Every name that is used must be declared: an edge can only join nodes that
  are in `nodes`.
- In a flowchart an edge may start or end at a subgraph, but not join a
  subgraph with something inside it.
- Whatever has a default can be left out.
- Labels are text. `<br>` breaks the line, and so do a line break and the
  two characters `\n`; `<b>`, `<i>`, `<u>` and `<s>` are
  understood, every other HTML tag is dropped, and `<script>` and `<style>`
  go with what they hold. Angle brackets around anything else, as in
  `List<String>`, stay as they are. With `"markdown": true` a label
  takes `**bold**`, `*italic*` and `~~struck~~` and is broken into lines to
  fit. An entity, a requirement, an element of a requirement diagram and a
  note in a sequence diagram take `markdown` for their texts too.
- Colours are CSS colours: `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `hsl()` or
  a name.

## For every kind

| Key | Meaning |
| --- | --- |
| `title` | Shown above the diagram. |
| `acc_title`, `acc_descr` | Title and description for people who cannot see the picture. They go into the scene and the SVG. |
| `config` | Settings with Mermaid's names: `theme` (`default`, `neutral`, `dark`, `forest`, `base`), `themeVariables`, `fontSize`, `look` (`handDrawn` draws every kind as if by hand, `handDrawnSeed` changes what is left to chance), and the groups `flowchart`, `sequence`, `er`, `class`, `pie`, `gantt`, `xyChart`, `quadrantChart`, `radar`, `timeline`, `journey`, `packet`, `kanban`, `treemap`, `sankey`, `mindmap`, `gitGraph`, `c4`, `block`, `architecture`, `treeView`, `ishikawa`, `venn`, `cynefin`, `eventmodeling`, `wardley`, `railroad`, `json` and `usecase`. Numbers are kept within sensible bounds, and a setting that is unknown or cannot be read is ignored. |
| `icons`, `pictures` | Drawings and picture files of the diagram's own, by name. See [Icons and pictures](#icons-and-pictures). |

A style, wherever one is allowed, has `fill`, `stroke` (`paint`, `thickness`,
`dash`), `color` (of the text), `size`, `weight`, `italic` and `opacity`.

### Formulas

Between `$$` and `$$` a label holds a formula in the notation of LaTeX, alone
or among words, as in Mermaid:

```json
{ "id": "a", "label": "Attention $$\\frac{QK^\\top}{\\sqrt{d_k}}$$" }
```

- It is drawn as outlines, the same in SVG, PNG and the scene. Words in
  `\text{…}` stay text, in the font of the labels (also in `\texttt`).
- It has the colour of the label; `\textcolor{red}{x}` changes a part.
- There are fractions, roots, limits, accents, brackets that grow, matrices,
  `cases`, `aligned` and the like, the alphabets and the usual signs. A
  command that is not known is an error with the place and a suggestion. There
  are no macros.
- A formula is not broken into lines. Where a box can grow it does, up to four
  times the width a text may have; else the formula is set smaller.
- `<br>` ends a formula that is not closed. For two dollar signs that are no
  formula write `#36;#36;`.
- These places show the source and not a formula: names, members and edge texts
  of class diagrams, git graphs, Sankey diagrams, tree views, railroad
  diagrams, event models and data.
- Widths in `pt`, `mm`, `cm` and `in` are those beside text of 16 pixels and
  follow the size of the text. One space is at most 100 times as wide as the
  text is high. Signs that negative spaces push out of the formula still count
  for its width.
- All formulas of a diagram have at most 20000 characters (bytes of UTF-8).

### Icons and pictures

`fa:fa-truck` in a label puts an icon there, as high as the text and in its
colour. A node of a flowchart can also show an icon or a picture instead of an
outline, with its label under or over it:

```json
{
  "iteru": 1,
  "kind": "flowchart",
  "icons": {
    "flag2": { "path": "M5 21V4h13l-3 4 3 5H5", "stroke": { "thickness": 2 } }
  },
  "nodes": [
    { "id": "a", "label": "fa:fa-truck On its way" },
    { "id": "b", "icon": "database", "icon_form": "circle", "label": "Orders" },
    { "id": "c", "icon": "flag2", "icon_size": 64, "label_position": "top", "label": "Goal" }
  ],
  "edges": [{ "from": "a", "to": "b" }, { "from": "b", "to": "c" }]
}
```

- Iteru brings 181 icons along, the same as Kheru, drawn for the two; no
  licence of others applies to them. Their names are at the end of this part.
  Common names of other collections, such as `fa:fa-envelope` or
  `mdi:account-outline`, lead to them too; what stands before the `:` does not
  matter then. No drawing of another collection is in Iteru.
- `icons` holds icons of the diagram's own: `path` in the notation of SVG paths
  and `view`, the width and height of the area it is drawn in (24 by 24). With
  neither `fill` nor `stroke` it is filled with the colour of the text; a
  `stroke` without `paint` has that colour. Several outlines go into `shapes`,
  each with `path`, `fill` and `stroke`, and with `opacity` (0 to 1) and `round`
  (`false` for lines with straight ends and sharp corners). Instead of outlines an
  icon may have a `picture`, a PNG or JPEG file as `data:image/png;base64,…`, that
  is stretched to the area and keeps its colours. These icons go before
  all others. An outline that reaches out of the area by more than a quarter of
  it is an error, and so are two names that differ only in capitals, spaces, `-`
  and `_`. All icons together may have a million pieces of outline, counted as
  often as they are drawn.
- `icon_form` is `none`, `square`, `rounded` or `circle`, `icon_size` the height
  (48). `label_position` is `bottom` or `top`. Without a `label` there is none.
- `picture` names one of `pictures`, whose values are whole PNG or JPEG files as
  `data:image/png;base64,…`; the file may also stand in `picture` itself. With
  one of `picture_width` and `picture_height` the other follows. With both the
  picture is stretched, or fitted if `keep_ratio` is true. Without both it has
  its own size, up to 300. A photo that its camera marked as turned stands
  upright, and its width and height are those of the upright photo. A file that
  is damaged further in, or breaks off, is an error when a PNG is made. What
  a file says besides its pixels is left out: where and with what a photo was
  taken, comments, previews.
- A field that would change nothing, such as `icon_size` without `icon`, is an
  error.
- **Nothing is ever loaded.** An address such as `https://…/photo.png` is only a
  name. The program that uses Iteru, or `--icons` and `--picture` on the command
  line, hand over what belongs to it: SVG files, packs in the JSON format of
  Iconify, PNG and JPEG files. `iteru convert --icons pack.json` writes the icons a
  diagram uses into its JSON, which then needs the pack no more.
- A drawing of plain outlines stays one: it is sharp at every size and takes the
  colour of the text where it has none of its own. Its texts become outlines of
  the fonts in use. A drawing that needs more, such as gradients, clips, masks,
  filters, blend modes, pictures or the even-odd rule with lines that cross, is
  painted with 512 pixels on its longer side and goes into the `picture` of the
  icon; `currentColor` is `#333333` there. Styles in a `<style>` are read.
  Refused with the reason are patterns, markers, text on a path, rarer filters,
  animations, scripts and everything in other files.
- An icon that does not exist is left out of a label. A node shows its name in a
  dashed frame. The command line names what was missing.
- In the notation: `A@{ icon: "fa:user", form: circle, label: "Me", pos: t, h: 60 }`
  and `B@{ img: "photo", label: "Us", w: 120, h: 80, constraint: "on" }`.
- Icons also stand in mind maps, architecture diagrams, tree views and on actors
  of use case diagrams. Labels show them where they show
  [formulas](#formulas).

The icons, with their other names in brackets:
`check` (done, yes), `check_circle` (success, approved), `close` (x, cross,
no), `close_circle` (error, rejected), `plus` (add), `minus` (remove), `info`
(information), `warning` (alert, risk), `question` (help, faq), `star`
(favorite, rating), `heart` (love, loyalty), `flag` (milestone), `bookmark`,
`bell` (notification), `search` (find, analysis), `settings` (gear,
configuration), `sliders` (controls, options), `lock` (security, private),
`unlock` (open_access), `key` (access), `shield` (protection), `shield_check`
(compliance, insurance), `eye` (view, visibility), `link` (chain), `home`
(house), `menu`, `dots` (more), `block` (forbidden, stop), `arrow_right`
(next), `arrow_left` (back), `arrow_up`, `arrow_down`, `arrow_up_right`,
`trend_up` (growth, increase), `trend_down` (decline, decrease), `refresh`
(update, cycle), `swap` (exchange, transfer), `split` (branch, alternatives),
`merge` (integration), `download` (import), `upload` (export), `external`
(open), `expand` (scale_up), `chart` (bar_chart, statistics, report),
`line_chart` (performance), `pie_chart` (share_of), `target` (goal, focus),
`gauge` (speed, kpi), `money` (cash, revenue), `euro`, `dollar`, `coins`
(savings, budget), `credit_card` (payment), `wallet`, `receipt` (invoice),
`calculator` (calculation), `percent` (discount), `scale` (balance, law,
justice), `briefcase` (business, job), `building` (company, office), `factory`
(production, industry), `store` (shop, retail), `bank` (government,
institution), `cart` (purchase, sales), `bag` (shopping), `tag` (price,
label), `gift` (reward), `package` (product, delivery), `truck` (logistics,
shipping), `contract` (agreement, signature), `award` (certificate, quality),
`trophy` (winner, achievement), `rocket` (launch, start), `idea` (lightbulb,
bulb, innovation), `puzzle` (solution, module), `presentation` (training,
pitch), `strategy` (plan, route), `process` (workflow), `organization`
(hierarchy, structure), `tools` (wrench, maintenance, service), `hammer`
(construction, build), `calendar` (date, schedule), `calendar_check`
(appointment), `clock` (time), `stopwatch` (timer, deadline), `hourglass`
(waiting), `history` (past), `pin` (location, place), `map`, `globe` (world,
international, web), `compass` (direction, vision), `plane` (travel, flight),
`car` (mobility), `train` (rail), `ship` (sea), `bicycle`, `user` (person,
customer), `users` (people, team, community), `user_plus` (hiring,
recruiting), `user_check` (onboarding), `smile` (satisfaction, happy), `frown`
(unhappy, complaint), `thumbs_up` (like, feedback), `handshake` (partnership,
cooperation), `education` (graduation, learning), `mail` (email, letter),
`phone` (call, contact), `message` (chat, comment), `messages` (discussion,
dialogue), `megaphone` (marketing, campaign, announcement), `send`, `share`,
`microphone` (speech, interview), `headphones` (support), `video` (film,
recording), `camera` (photo), `image` (picture), `volume` (sound), `music`,
`play`, `pause`, `laptop` (computer), `monitor` (screen, desktop),
`smartphone` (mobile, app), `server` (hosting, infrastructure), `database`
(data, storage), `cloud`, `chip` (cpu, processor), `code` (programming,
development), `terminal` (console), `bug` (defect), `network` (connection,
api), `plug` (energy_use, connector), `battery`, `wifi` (wireless), `printer`
(print), `robot` (automation, ai), `sparkle` (magic, new), `file`, `document`
(file_text, text), `folder` (project), `clipboard`, `checklist`
(clipboard_check, audit), `tasks` (todo, requirements), `list`, `book`
(manual, knowledge), `newspaper` (news, press), `pencil` (edit, writing),
`paperclip` (attachment), `scissors` (cut), `trash` (delete, waste), `save`,
`layers` (stack, levels), `grid` (dashboard, overview), `table`, `filter`
(funnel, selection), `archive` (box), `palette` (design, colors), `ruler`
(measure, size), `sun` (solar, day), `moon` (night), `leaf` (sustainability,
environment, green), `tree` (forest), `drop` (water), `flame` (fire, heat),
`bolt` (energy, power, electricity), `wind`, `mountain` (challenge),
`snowflake` (cold, winter), `umbrella` (cover), `recycle` (circular),
`activity` (pulse, health), `medical` (first_aid, hospital), `pill` (medicine,
pharma), `flask` (research, experiment, chemistry), `thermometer`
(temperature), `coffee` (break, cup), `restaurant` (food, meal), `anchor`
(stability), `crown` (leadership, premium), `infinity` (continuous)

### On a grid

With `"config": {"layout": "grid"}` a flowchart, agent flow, state, class,
entity relationship, requirement, use case or C4 diagram or a mind map is
placed in rows and columns instead of by the direction of its lines:

```json
{
  "diagram": "flowchart",
  "config": {
    "layout": "grid",
    "grid": {
      "placements": {
        "a": { "row": 1, "column": 1 },
        "b": { "row": 2, "column": 2, "horizontalAlign": "right" }
      }
    }
  },
  "nodes": [{ "id": "a" }, { "id": "b" }],
  "edges": [{ "from": "a", "to": "b" }]
}
```

- `row` and `column` are whole numbers, also 0 and negative ones; anything
  else is refused. They only say the order: empty rows and columns take no
  room. They count inside the group a node is in, and groups have places too.
- Without a `row` or a `column` the first free one from 1 on is taken,
  without both the next free cell, row by row with `columns` cells each.
- Nodes with the same `row` and `column` stand under one another in the cell.
  They need the same `verticalAlign` (`top`, `center`, `bottom`).
- In a mind map a name can be there more than once; a list of places is given
  to its nodes in turn.
- Settings in `grid`: `columns` (0: about as many as rows), `rowGap` and
  `columnGap` (50; without a number they grow where texts and lines need it), `cellGap` (20), `containerPadding` (20), `titleGap` (8),
  `horizontalAlign` and `verticalAlign` (`center`), `curve` (`rounded`),
  `edgeCornerRadius` (5), `lineHops` (`arc` where lines cross, `gap` for a gap in
  one of them, `false` for neither).
- In Mermaid's notation a flowchart can say it in the text, which wins over
  the settings: `a["Text"]@{ row: 1, column: 2 }`, also behind a subgraph.

## Flowchart

```json
{
  "iteru": 1,
  "kind": "flowchart",
  "direction": "LR",
  "nodes": [
    {"id": "A", "label": "Start", "shape": "stadium", "classes": ["hot"]},
    {"id": "B", "label": "Sure?", "shape": "diamond"},
    {"id": "C", "label": "Store", "shape": "cyl", "style": {"stroke": {"dash": [4, 2]}}}
  ],
  "edges": [
    {"from": "A", "to": "B", "label": "go"},
    {"from": "B", "to": "C", "label": "no", "arrow_end": "cross"}
  ],
  "subgraphs": [{"id": "S", "label": "Group", "members": ["C"]}],
  "classes": {"hot": {"fill": "#ffeeee", "stroke": {"paint": "#cc0000", "thickness": 2}}}
}
```

- `direction`: `TB` (default), `BT`, `LR`, `RL`.
- Node `shape`: `rect` (default), `rounded`, `stadium`, `fr-rect`, `cyl`,
  `circle`, `odd`, `diamond`, `hex`, `lean-r`, `lean-l`, `trap-b`, `trap-t`,
  `dbl-circ`, `ellipse`, `text`, `sm-circ`, `fr-circ`, `f-circ`, `fork`, `bang`, `cloud`,
  `notch-rect`, `hourglass`, `bolt`, `brace`, `brace-r`, `braces`, `delay`,
  `h-cyl`, `lin-cyl`, `curv-trap`, `div-rect`, `doc`, `lin-doc`, `tag-doc`,
  `docs`, `st-rect`, `tag-rect`, `lin-rect`, `win-pane`, `tri`, `flip-tri`,
  `notch-pent`, `sl-rect`, `flag`, `bow-rect`, `cross-circ`, `datastore`.
  Mermaid's other names for these shapes are read as well. The small marks
  `sm-circ`, `fr-circ`, `f-circ`, `fork`, `hourglass`, `bolt` and `cross-circ`
  show no text.
- A node also takes `markdown`, `style`, `link` and `tooltip`, and so does a
  subgraph. Links go into the SVG only when they are asked for (`--links`).
- Edge `line`: `solid` (default), `dotted`, `thick`, `invisible`.
  `arrow_start` and `arrow_end`: `none`, `arrow`, `circle`, `cross`; an edge
  ends in an arrow unless told otherwise. `length` asks for more ranks between
  the ends. An edge also takes `id`, `markdown` and `style`. Its `curve` is
  `basis`, `linear`, `rounded`, `step`, `stepBefore`, `stepAfter` or `natural`;
  on a grid it changes nothing. With `animation`, `slow` or `fast`, the line is
  dashed and in an SVG the dashes move to its end; a PNG and the scene stand
  still. From Mermaid text these are `e1@{ animate: true, curve: linear }` for
  an edge written `A e1@--> B`.
- A subgraph has `id`, `label`, `members` (nodes and other subgraphs),
  `classes` and `style`. Its `direction` is the way things run inside. It is
  followed as long as no edge leads from something in the subgraph to
  something outside. Edges of the subgraph itself are no hindrance.
- A node with a `diagram` shows that whole diagram, of any kind, under its
  `label`: `{"id": "login", "label": "Login", "diagram": {"iteru": 1,
  "kind": "sequence", ...}}`. Theme and fonts are those of the diagram
  around it; of the `config` inside only the settings of its own kind count.
  Diagrams stand in one another at most four deep. States take a `diagram`,
  too. From Mermaid text it is a block: `mermaid login["Login"] {`, the
  diagram, and a line with `}`.
- `classes` are named styles; `edge_style` is the style of all edges.

## Sequence diagram

```json
{
  "iteru": 1,
  "kind": "sequence",
  "participants": [
    {"id": "U", "label": "User", "kind": "actor"},
    {"id": "W", "label": "Shop"}
  ],
  "events": [
    {"type": "autonumber", "on": true},
    {"type": "message", "from": "U", "to": "W", "text": "Order", "activate": true},
    {"type": "note", "position": "right-of", "participants": ["W"], "text": "Checks"},
    {"type": "block", "kind": "alt", "sections": [
      {"label": "ok", "events": [
        {"type": "message", "from": "W", "to": "U", "text": "Done", "line": "dotted", "deactivate": true}
      ]},
      {"label": "bad", "events": [
        {"type": "message", "from": "W", "to": "U", "text": "Sorry", "line": "dotted", "head": "cross"}
      ]}
    ]}
  ]
}
```

- Participant `kind`: `participant` (default), `actor`, `boundary`,
  `control`, `entity`, `database`, `collections`, `queue`.
- A participant may have a `fill`, a `width` (its least) and, if it is a plain
  box, an [`icon`](#icons-and-pictures) above its text.
- A participant may have a `link` and a `menu` of further ones, each with
  `label` and `link`. Pictures open no menus, so they are kept as data; a
  menu of one entry is used as the `link`. From Mermaid text they come from
  `link A: Text @ https://...` and `links A: {"Text": "https://..."}`.
- `boxes` group participants that stand next to one another:
  `{"label": "Front", "fill": "lightblue", "participants": ["U", "W"]}`.
- The events, in the order they happen:
  - `message`: `from`, `to`, `text`, `line` (`solid`, `dotted`), `head`
    (`arrow`, `open`, `cross`, `none`, and the half heads `half-top`,
    `half-bottom`, `stick-top` and `stick-bottom`), `both_ways`, `reversed`
    (the head is at the sender), `from_center` and `to_center` (a small
    circle on the lifeline there), `activate` (the receiver), `deactivate`
    (the sender).
  - `note`: `position` (`left-of`, `right-of`, `over`), `participants` (one,
    or two for a note over both), `text`.
  - `activate`, `deactivate`, `create`, `destroy`: `participant`.
  - `block`: `kind` (`loop`, `alt`, `opt`, `par`, `critical`, `try`,
    `section`, `break`, `rect`), `sections` with a `label` and `events` each, and `fill` for
    `rect`.
  - `autonumber`: `on`, `start`, `step`.
- Text that starts with `zenuml` gives this kind too. Calls (`A.call(x) { }`)
  activate whom they reach, `x = A.call()` and `return` are answers, `new A()`
  creates, `A->B: text` does not wait. `if`, `while`, `for`, `opt`, `par`,
  `try` and `section` are blocks, `//` above a statement is a note. A
  participant may have a width and a colour behind its name, `A 200 #ffcc00`.
  An annotator that is no `kind` is the name of an icon (`@Cloud`); those of
  cloud services lead to what they do, such as `@Lambda` to `code`.

## Entity relationship diagram

```json
{
  "iteru": 1,
  "kind": "er",
  "entities": [
    {"id": "CUSTOMER", "attributes": [
      {"type": "int", "name": "id", "keys": ["PK"], "comment": "the key"},
      {"type": "string", "name": "name"}
    ]},
    {"id": "ORDER", "label": "Customer order"}
  ],
  "relationships": [
    {"from": "CUSTOMER", "to": "ORDER", "label": "places",
     "from_cardinality": "exactly-one", "to_cardinality": "zero-or-more",
     "identifying": true}
  ]
}
```

- Cardinalities: `zero-or-one`, `exactly-one`, `zero-or-more`, `one-or-more`.
- `identifying: false` draws the dashed line of a non-identifying
  relationship.
- Attribute `keys`: `PK`, `FK`, `UK`.
- `direction`, `classes`, and `classes` and `style` on entities work as in a
  flowchart. So do `subgraphs`, frames around entities and other frames;
  a relationship may end at a frame.

## Class diagram

```json
{
  "iteru": 1,
  "kind": "class",
  "classes": [
    {"id": "Animal", "annotations": ["abstract"], "members": [
      {"text": "name: String", "visibility": "public"},
      {"text": "count()", "returns": "int", "static": true},
      {"text": "mate()", "abstract": true}
    ]},
    {"id": "Herd", "generic": "T", "label": "A herd"}
  ],
  "relations": [
    {"from": "Animal", "to": "Herd", "to_end": "aggregation",
     "label": "lives in", "from_label": "0..*", "to_label": "1"}
  ],
  "notes": [{"text": "Counted every spring", "for": "Herd"}],
  "namespaces": [{"id": "Zoo", "members": ["Animal", "Herd"]}]
}
```

- A member is its `text` as it is shown. A text with parentheses is a method
  and stands in the lower part of the class; `returns` is shown after it.
  `visibility` is `public`, `private`, `protected` or `package`. `static`
  underlines the member, `abstract` sets it in italics.
- `annotations` are shown above the name in guillemets. `generic` is shown
  after the name in angle brackets.
- A relation runs from `from` to `to`, and `from` is placed first. `from_end`
  and `to_end` say what is drawn at each class: `none`, `inheritance` (a
  hollow triangle at the more general class), `composition`, `aggregation`,
  `arrow` or `lollipop`. `line` is `solid` or `dotted`. `from_label` and
  `to_label` stand at the ends, `label` in the middle.
- A note has a `text` that is not empty. With `for` it is tied to that
  class; without it the note stands alone.
- A namespace frames its `members`: classes and other namespaces. Classes and
  namespaces share their names. From Mermaid text, a namespace `A.B` is the
  namespace `A.B` with the label `B` inside the namespace `A`.
- The word "class" is taken in this kind, so what other kinds call `classes`
  is `css_classes` here: a map of named styles for the diagram, and a list of
  names on each class. `direction` and `style` work as in a flowchart.
- `link` and `tooltip` on a class are kept as data.
- The setting `class.hideEmptyMembersBox` draws a class without members as
  its name alone.

## State diagram

```json
{
  "iteru": 1,
  "kind": "state",
  "states": [
    {"id": "begin", "kind": "start"},
    {"id": "Idle", "label": "Waiting for work"},
    {"id": "Busy", "members": ["Reading", "Writing"]},
    {"id": "Reading"},
    {"id": "Writing"},
    {"id": "finish", "kind": "end"}
  ],
  "transitions": [
    {"from": "begin", "to": "Idle"},
    {"from": "Idle", "to": "Busy", "label": "a job arrives"},
    {"from": "Reading", "to": "Writing"},
    {"from": "Busy", "to": "finish"}
  ],
  "notes": [{"text": "Most of the day", "for": "Idle", "position": "left-of"}]
}
```

- The `kind` of a state is `state`, `start` (a dot), `end` (a dot in a ring),
  `choice` (a diamond), `fork` or `join` (a bar), or `region`.
- A state with `members` is a frame around those states, with its text in a
  band at the top. A state is a member of one other state at most.
- A `region` is one of the parts of a state that run side by side. It is a
  member of that state, holds at least one member of its own and is drawn
  with a dashed frame and no text. A state has 64 regions at most.
- A transition joins two states. It may start or end at a frame, but not join
  a frame with something inside it; it does not end at a `start` and does not
  begin at an `end`. A plain state may have a transition to itself.
- A note has its `text`, which is not empty, the state it is `for` and a
  `position`: `right-of` or `left-of`. The note of a state with states inside
  stands above or below it where the diagram runs up or down, except on a grid.
- `direction`, `classes`, and `classes` and `style` on states work as in a
  flowchart. `direction` on a state with states inside works as on a
  subgraph there.
- From Mermaid text, `[*]` becomes a state named `[start]` or `[end]`, and
  inside the state `X` one named `X[start]` or `X[end]`. The parts that `--`
  divides `X` into become the regions `X[region 1]`, `X[region 2]` and so on.

## Pie chart

```json
{
  "iteru": 1,
  "kind": "pie",
  "title": "Pets adopted by volunteers",
  "show_data": true,
  "slices": [
    {"label": "Dogs", "value": 386},
    {"label": "Cats", "value": 85},
    {"label": "Rats", "value": 15}
  ]
}
```

- The slices run clockwise from the top in the order they are written. The
  share of each is written on it as a whole percentage; a share that would
  read 0% is drawn but not written.
- A `value` is a number from 0 to 1e15. A slice of 0 has its row in the
  legend and no place in the pie.
- `show_data` adds the value to each row of the legend: `Dogs [386]`.
- A share that would be written over the share of a neighbour is left out;
  the legend still names every slice.
- The setting `pie.textPosition`, from 0 to 1, says how far from the centre
  the shares stand. The theme variables `pie1` to `pie12` colour the slices;
  `pieStrokeColor`, `pieStrokeWidth`, `pieOuterStrokeColor`,
  `pieOuterStrokeWidth`, `pieOpacity`, and `pieTitleTextSize`,
  `pieTitleTextColor`, `pieSectionTextSize`, `pieSectionTextColor`,
  `pieLegendTextSize` and `pieLegendTextColor` do what their names say.
- From Mermaid text, the `title` after `pie` is the `title` of the diagram.

## Gantt chart

```json
{
  "iteru": 1,
  "kind": "gantt",
  "title": "Opening the new shop",
  "excludes": ["weekends", "2024-03-20"],
  "tick_interval": "1week",
  "week_start": "monday",
  "sections": [
    {"label": "Design", "tasks": [
      {"label": "Research", "id": "des1", "start": "2024-03-01", "duration": "5d", "done": true},
      {"label": "Wireframes", "id": "des2", "after": ["des1"], "duration": "4d", "active": true},
      {"label": "Signed off", "after": ["des2"], "duration": "0d", "milestone": true}
    ]},
    {"label": "Build", "tasks": [
      {"label": "Backend", "id": "b1", "after": ["des2"], "duration": "10d", "crit": true},
      {"label": "Frontend", "after": ["des2"], "until": ["b3"]},
      {"label": "Integration", "id": "b3", "after": ["b1"], "end": "2024-04-03"}
    ]}
  ]
}
```

- A date is written `2024-03-01`, with a time `2024-03-01T14:30`, and down to
  `2024-03-01T14:30:15.250`. Dates have no time zone and run from the year 1
  to the year 9999; a task must end before the year 10000 begins.
- A task begins at its `start`, or when the last of the tasks named in
  `after` ends (up to 32 names), or, with neither, when the task written
  before it ends. The first task of a chart has nothing before it, so it
  needs a `start` (or an `after` that names a later task).
- A task ends at its `end`, or after its `duration`, or where the first of the
  tasks named in `until` begins. Exactly one of the three is given. A `duration` is a
  number and a unit: `ms`, `s`, `m`, `h`, `d`, `w`, `M` (months) or `y`, as in
  `36h` or `1.5d`. Whole months and years follow the calendar; a part of a
  month counts as a part of 30 days and a part of a year as a part of 365.
- `excludes` names days that do not count: `weekends`, a day of the week such
  as `friday`, or a date. A task with a `duration` grows by a day for each
  such day it runs over, up to 20000 days in all. If it then ends on days
  that do not count, the tasks after it start when those are over, and its
  bar stops before them. The days are shaded, in charts of up to 4000 days.
  `includes` names dates that count all the same. `weekend` says on which day
  the weekend starts, `friday` or `saturday` (the default).
- `inclusive_end_dates` moves every `end` that is a date one day on, so that
  a plain date means the end of that day.
- `done`, `active` and `crit` colour the bar. `milestone` draws a diamond on
  the middle of the task's time. `vert` draws a line down the whole chart at
  the task's start, with its text under the axis, and takes no row.
- A `link` is kept with the task in the scene if it starts with `http://`,
  `https://` or `mailto:` and has no spaces, quotes or angle brackets. Any
  other link is left out, without an error.
- `axis_format` says how the marks on the axis are written, with letters
  after a percent sign: `%Y` `%y` year, `%m` month, `%b` `%B` its name, `%d`
  `%e` day, `%a` `%A` day of the week, `%u` `%w` its number, `%j` day of the
  year, `%U` `%W` `%V` week of the year, `%G` `%g` year of that week, `%q`
  quarter, `%H` `%I` hour, `%p` AM or PM, `%M` minute, `%S` second, `%L`
  thousandth, `%f` millionth, `%s` `%Q` seconds and thousandths since 1970,
  `%x` the date as `3/1/2024`, `%X` the time as `2:30:00 PM`, `%c` both, and
  `%%` a percent sign. `%Z` writes nothing, as dates have no time zone.
  `%-d` leaves out the padding, `%_d` pads with spaces. Without
  `axis_format` the marks read `%Y-%m-%d`; a chart of less than two days
  shows the time instead (`%H:%M`, with the day before it if the chart runs
  past midnight), and a chart of less than two minutes the seconds.
- `tick_interval` says how far apart the marks stand: a number and
  `millisecond`, `second`, `minute`, `hour`, `day`, `week`, `month` or
  `year`. Days and weeks count from the day the chart starts, so a mark
  stands there; with `week_start`, weeks count from the first such day of
  the week instead. (Mermaid begins weeks on a Sunday when no day is named,
  and counts days anew in each month.) Every sixth hour counts from
  midnight, every third month from January.
  Without `tick_interval`, or when it gives no mark or more than 500, Iteru
  picks a distance that has room. A text that would run into the one before
  it is left out. `top_axis` writes the marks above the chart too.
- `compact` lets tasks of one section that do not meet share a row.
- `today` is a date at which a line is drawn, if it lies within the chart.
  Without it no line is drawn: Iteru does not ask the clock, so the same
  file always gives the same picture. `iteru render --today 2026-12-31` sets
  it for one drawing. `hide_today` (`todayMarker off` in Mermaid text) leaves
  the line out even then; a style behind `todayMarker` is ignored. Lines down
  the chart leave the texts free.
- The settings in the group `gantt` are `barHeight`, `barGap`, `leftPadding`,
  `fontSize`, `sectionFontSize`, `axisFormat`, `tickInterval`, `topAxis` and
  `displayMode` (`compact`). As with all settings, one that cannot be read
  is ignored. The theme variables are `sectionBkgColor`,
  `altSectionBkgColor`, `sectionBkgColor2`, `excludeBkgColor`,
  `taskBkgColor`, `taskBorderColor`, `taskTextColor`, `taskTextDarkColor`,
  `taskTextOutsideColor`, `activeTaskBkgColor`, `activeTaskBorderColor`,
  `doneTaskBkgColor`, `doneTaskBorderColor`, `critBkgColor`,
  `critBorderColor`, `gridColor`, `todayLineColor` and `vertLineColor`. The
  text on a bar takes the one of the two text colours that can be read on
  it.
- From Mermaid text, `dateFormat` says how the dates in the text are written:
  `YYYY` `YY` year, `MM` `M` `MMM` `MMMM` month, `DD` `D` `Do` day, `HH` `H`
  `hh` `h` hour, `A` `a` AM or PM, `mm` `m` minute, `ss` `s` second, `SSS`
  thousandth, `X` `x` seconds and thousandths since 1970. `dddd`, `ddd` and
  `dd` (the name of the day) and `Z` and `ZZ` (a time zone) are read over
  and not used. In the JSON, dates are always in the one form above. The
  words of the notation are read whatever their capitals. `excludes` and
  `includes` take their entries with commas or spaces between them.
  `click name href "address"` gives a task its link; a `click` that asks for
  a script to be called is ignored. The front matter may hold `displayMode:
  compact` beside `config`. The chart is always as wide as it needs to be
  for a time axis of 860 units; the tasks are not ordered or coloured by the
  date of today.

## XY chart

```json
{
  "iteru": 1,
  "kind": "xychart",
  "title": "Visitors and sales",
  "x_axis": {"title": "Month", "categories": ["Jan", "Feb", "Mar"]},
  "y_axis": {"title": "Thousands", "min": 0, "max": 80},
  "series": [
    {"type": "bar", "name": "Visitors", "values": [20, 35, 40]},
    {"type": "bar", "name": "Buyers", "values": [5, 10, 10]},
    {"type": "line", "name": "Plan", "values": [25, 30, 35]}
  ]
}
```

- A series is of the `type` `bar` or `line`. Its `values` stand at the places
  along the x-axis, the first value at the first place. A value is a number
  from -1e15 to 1e15.
- The x-axis has `categories`, a name for each place, or `min` and `max`: then
  the first place is `min`, the last is `max`, and round numbers are written
  between them. With neither, the places have no names; one of the two ends
  alone is refused. A series must not have more values than there are
  `categories`.
- The y-axis runs from `min` to `max`. An end that is left out comes from the
  values and is moved to a round number; a chart with bars then includes 0.
  An end that is given stays where it is, also beyond all values, and the
  other end gives way to it. A bar or a point beyond an end that is given
  is drawn at that end, with nothing to show that it goes on.
- An axis runs upwards: `min` is the smaller number, and the two must be
  far enough apart to tell them apart.
- A line may have `labels`, texts at its points in the order of the values;
  an empty one shows nothing. With bars they are kept and not drawn.
- The bars of several series stand side by side at each place. Lines are
  drawn over the bars, with a dot on each value where there is room.
- A series with a `name` gets an entry in a legend above the chart; the
  legend has at most 200 entries.
- `horizontal` lays the chart on its side: the x-axis runs down the left and
  the values run to the right.
- Names along the x-axis that would run into each other are left out in
  turn. A line with far more values than the chart is wide is drawn
  through the highest and lowest of them, and bars far thinner than can be
  seen are drawn as one for each unit of width.
- The settings in the group `xyChart` are `width` and `height` (700 and 500),
  `showDataLabel` (the value at the end of each bar; a value wider than its
  bar is left out), `chartOrientation`
  (`horizontal`), and for `xAxis` and `yAxis` each `showLabel`, `showTitle`,
  `showTick`, `showAxisLine`, `labelFontSize` and `titleFontSize`. The theme
  variables in the group `xyChart` are `plotColorPalette` (colours with
  commas between them, one for each series), and for each axis
  `xAxisLabelColor`, `xAxisTitleColor`, `xAxisTickColor` and `xAxisLineColor`
  (and the same with `yAxis`).
- No text is larger than an eighth of the chart, whatever the settings say.
- From Mermaid text, `xychart` and `xychart-beta` start the chart, and
  `horizontal` or `vertical` may follow on the same line. The words
  `x-axis`, `y-axis`, `bar`, `line` and `title` may be written in any case.
  A second line for the same axis adds to the first. A name in a list may
  hold an apostrophe; a name with a comma is put in quotes.

## Quadrant chart

```json
{
  "iteru": 1,
  "kind": "quadrant",
  "title": "What to do first",
  "x_axis": {"low": "Urgent", "high": "Not urgent"},
  "y_axis": {"low": "Not important", "high": "Important"},
  "top_left": "Do",
  "top_right": "Plan",
  "bottom_left": "Delegate",
  "bottom_right": "Delete",
  "classes": {"risk": {"radius": 9, "style": {"fill": "#c0392b"}}},
  "points": [
    {"label": "Release", "x": 0.2, "y": 0.9, "classes": ["risk"]},
    {"label": "Tidy the wiki", "x": 0.8, "y": 0.3}
  ]
}
```

- The chart is a square divided into four. `top_right`, `top_left`,
  `bottom_left` and `bottom_right` are the texts of the quarters; in Mermaid
  text they are `quadrant-1` to `quadrant-4` in this order.
- An axis has a text at its `low` end and one at its `high` end. With only
  one of them, the text stands in the middle of the axis.
- A point stands at `x` and `y`, each from 0 to 1: 0 is the low end of the
  axis, 1 the high end. Its `label` is written under it, or where there is
  room if another text or point is there: over it, beside it, or further
  down or up. The text stays on the chart.
- A point may have a `radius` (0 to 200) and a `style` with `fill`,
  `opacity` and a `stroke` (`paint`, `thickness`). It takes the look of the
  `classes` it names first, and what it says itself wins. A class that is
  not described under `classes` changes nothing. The other parts a style
  can have elsewhere (`color`, `size`, `weight`, `italic`, a dashed line)
  do nothing to a point.
- With points, the texts of the quarters stand at the top of their quarter;
  without, in the middle.
- The settings in the group `quadrantChart` are `chartWidth` and
  `chartHeight` (500 each), `quadrantPadding`, `pointRadius`,
  `quadrantLabelFontSize`, `xAxisLabelFontSize`, `yAxisLabelFontSize` and
  `pointLabelFontSize`. The theme variables are `quadrant1Fill` to
  `quadrant4Fill`, `quadrant1TextFill` to `quadrant4TextFill`,
  `quadrantPointFill`, `quadrantPointTextFill`, `quadrantXAxisTextFill`,
  `quadrantYAxisTextFill`, `quadrantInternalBorderStrokeFill` and
  `quadrantExternalBorderStrokeFill`.
- From Mermaid text, a point is `Name: [0.3, 0.6]`, with `:::class` after
  the name and `radius: 12, color: #ff3300, stroke-color: #000,
  stroke-width: 2px` after the place; `classDef name color: ..., radius: ...`
  describes a class. The words of the notation may be written in any
  case, and a text with brackets or a colon in it is put in quotes. The
  texts of the x-axis always stand under the chart. No text is larger than
  an eighth of the chart.

## Radar chart

```json
{
  "iteru": 1,
  "kind": "radar",
  "title": "Grades",
  "axes": ["Math", "Science", "English", "History", "Art"],
  "series": [
    {"name": "Alice", "values": [85, 90, 80, 70, 90]},
    {"name": "Bob", "values": [70, 75, 85, 80, 85]}
  ],
  "min": 0,
  "max": 100,
  "ticks": 5,
  "graticule": "polygon"
}
```

- The `axes` run outwards from the middle, the first one upwards and the
  others clockwise. There must be at least one.
- A series is a curve around the middle. It has one value for each axis, in
  the order of the axes; a value is a number from -1e15 to 1e15. Each
  series has a `name` and an entry in the legend at the top right, unless
  `show_legend` is `false`. The legend has at most 200 entries.
- The scale runs from `min` at the middle to `max` at the outer ring.
  Without `min` the middle is 0, or the lowest value if there are values
  below 0; without `max`, the largest value is the outer ring. A value
  outside the scale is drawn at its end. A `min` above every value, with
  no `max`, is refused: every curve would be a dot.
- `ticks` is the number of rings, a whole number (5 if left out, at most
  100). `graticule`
  is `circle`, for round rings and round curves, or `polygon`, for rings and
  curves with a corner on each axis.
- The settings in the group `radar` are `width` and `height` (600 each),
  `marginTop` and `curveTension`. The theme variables in the group `radar`
  are `axisColor`, `axisLabelFontSize`, `graticuleColor`, `curveOpacity`,
  `curveStrokeWidth`, `legendBoxSize` and `legendFontSize`.
- From Mermaid text, `radar-beta` or `radar` starts the chart. `axis
  m["Math"], s["Science"]` names axes, `curve a["Alice"]{85, 90}` gives a
  curve its values in the order of the axes, and `curve b{s: 75, m: 70}`
  gives them by the names of the axes, with or without the colon. The
  values of a curve may run over several lines, and several axes or curves
  may share a line. `max`, `min`, `ticks`, `graticule` and `showLegend`
  take their value after them, on a line each or with commas between
  them. A colon may follow `radar-beta`.

## Timeline

```json
{
  "iteru": 1,
  "kind": "timeline",
  "title": "Releases",
  "sections": [
    {
      "label": "2024",
      "periods": [
        {"label": "Spring", "events": ["First version", "Ten users"]},
        {"label": "Autumn", "events": ["Second version"]}
      ]
    },
    {"label": "2025", "periods": [{"label": "Spring"}]}
  ]
}
```

- A period is a time with a `label` and the `events` that happened in it.
  The periods stand side by side on a line of time, the events of each
  under it.
- A section puts periods under one heading, its `label`. A section without
  a `label` has no heading; one section without a label is how a timeline
  without sections is written.
- With headings, each section has a colour; without, each period has one.
- `direction` is `LR` (the default) or `TB`: then the periods stand one
  under the other and the events of each beside it.
- The setting `disableMulticolor` in the group `timeline` gives everything
  one colour. The theme variables `cScale0` to `cScale11` set the colours,
  and `cScaleLabel0` to `cScaleLabel11` the colours of the texts on them.
- From Mermaid text, `timeline` starts the diagram and `LR` or `TD` may
  follow on the same line. `2004 : Facebook : Google` is a period with two
  events; a line that starts with a colon adds events to the period before
  it. A colon separates only where a space or the end of the line follows
  it, so `12:30` stays whole.

## User journey

```json
{
  "iteru": 1,
  "kind": "journey",
  "title": "My working day",
  "sections": [
    {
      "label": "Go to work",
      "tasks": [
        {"label": "Make tea", "score": 5, "actors": ["Me"]},
        {"label": "Do work", "score": 1, "actors": ["Me", "Cat"]}
      ]
    }
  ]
}
```

- A task is a step with a `label`, a `score` from 0 (bad) to 5 (good) and
  the `actors` who take it, at most 32.
- The steps stand side by side. Under each is a face, the higher the better
  the score: it smiles above 3, is sad below 3 and plain at 3.
- Each of the people has a colour, a dot on every step they take (closer
  together where there are many), and an entry in the legend on the left, in
  the order of their names.
- A section puts steps under one heading, its `label`, and gives them a
  colour.
- The settings in the group `journey` are `sectionFills` and
  `actorColours`, each a list of colours that are used in turn.
- From Mermaid text, a step is `Make tea: 5: Me, Cat`: the name ends at the
  first colon and the score at the second.

## Packet diagram

```json
{
  "iteru": 1,
  "kind": "packet",
  "title": "UDP packet",
  "fields": [
    {"label": "Source port", "bits": 16},
    {"label": "Destination port", "bits": 16},
    {"label": "Length", "bits": 16},
    {"label": "Checksum", "bits": 16},
    {"label": "Data", "bits": 64}
  ]
}
```

- A field has a `label` and a number of `bits`, at least one. The fields
  follow one another from bit 0 on; a packet has at most 65536 bits, and
  no more than fit a picture of 32000 pixels.
- The bits are drawn in rows of 32. A field that runs over the end of a row
  goes on in the next, with its text in each part. Over each part stand the
  numbers of its first and last bit.
- A text that is too long for its field is broken into lines or written
  smaller.
- The settings in the group `packet` are `bitsPerRow` (32, at most 256),
  `bitWidth` and `rowHeight` (32 each), `showBits`, `paddingX` and
  `paddingY`. The theme variables in the group `packet` are
  `blockFillColor`, `blockStrokeColor`, `blockStrokeWidth`, `labelColor`,
  `labelFontSize`, `byteFontSize`, `startByteColor` and `endByteColor`.
- From Mermaid text, `packet` or `packet-beta` starts the diagram. A field
  is `0-15: "Source port"` with its first and last bit, `106: "URG"` for one
  bit, or `+16: "Source port"` for so many bits after the field before. A
  field must start where the one before ended.

## Kanban board

```json
{
  "iteru": 1,
  "kind": "kanban",
  "columns": [
    {"label": "To do", "tasks": [{"label": "Write the docs"}]},
    {
      "label": "In progress",
      "tasks": [
        {
          "label": "Draw the board",
          "ticket": "MC-2037",
          "assigned": "knsv",
          "priority": "high"
        }
      ]
    }
  ]
}
```

- A column has a `label` as its heading and `tasks` from the top down. The
  columns stand side by side and are all as tall as the tallest.
- A task has a `label` and may have a `ticket`, the person it is `assigned`
  to and a `priority`: `very_high`, `high`, `low` or `very_low`, shown as a
  coloured bar on the left edge of the task.
- Columns and tasks may have an `id`. It is not drawn; in the scene it names
  the group.
- The settings in the group `kanban` are `sectionWidth` (200) and
  `ticketBaseUrl`: an address in which `#TICKET#` stands for the ticket.
  With it, a task with a ticket carries a link in the scene. The ticket is
  written with `%` signs where it holds more than letters, digits and
  `-._~`, and it must stand behind the name of the machine. Links are
  data: only `http`, `https` and `mailto` links without odd characters are
  kept, and the SVG and PNG do not hold them.
- From Mermaid text, `kanban` starts the board. A column stands on a line
  of its own, its tasks under it and further in: `id[Text]`, `[Text]` or
  just the text. After a task, `@{ ticket: MC-2037, assigned: 'knsv',
  priority: 'High' }` gives what belongs to it; other keys are ignored.

## Treemap

```json
{
  "iteru": 1,
  "kind": "treemap",
  "title": "Budget",
  "nodes": [
    {
      "label": "Products",
      "children": [
        {"label": "Phones", "value": 50},
        {"label": "Computers", "value": 30, "classes": ["hot"]}
      ]
    },
    {"label": "Other", "value": 12}
  ],
  "classes": {"hot": {"fill": "#d32f2f", "color": "#ffffff"}}
}
```

- A part of `nodes` is a tile with a `label` and a `value`, or a group with
  a `label` and `children`, which are tiles and groups again. A group has no
  value of its own: its size is the sum of its parts.
- The area of a tile follows its value. A value is a number from 0 to 1e15.
  A tile with the value 0 and a group without anything of size are not
  drawn.
- A group is drawn as a frame with its name and its sum in the heading.
  Where many groups lie in one another, headings and frames get smaller. A
  tile shows its name and its value where they fit.
- Every top part has its own colour, and what lies in it keeps that colour.
  `classes` of the diagram are styles by name; `classes` of a part names the
  ones it takes. A name without a style changes nothing.
- The settings in the group `treemap` are `width` (960), `height` (500),
  `padding` (6), `borderWidth` (1), `showValues` (true), `labelFontSize`
  (14), `valueFontSize` (12) and `valueFormat`: `$` in front, `,` between
  thousands, `.2f` for so many decimals, `%` for a share of a hundred, as in
  `$,.2f` or `.0%`.
- From Mermaid text, `treemap` or `treemap-beta` starts the diagram. A group
  is `"Name"` on a line of its own, a tile under it and further in is
  `"Name": 10`, with a class `"Name": 10:::hot`. `classDef hot
  fill:#d32f2f,color:#ffffff` gives a class its style. How far in a line
  stands is counted in characters, a tab as one. A tile named `accTitle`,
  `accDescr`, `title` or `classDef` needs quotes.

## Sankey diagram

```json
{
  "iteru": 1,
  "kind": "sankey",
  "links": [
    {"source": "Wages", "target": "Budget", "value": 3000},
    {"source": "Budget", "target": "Rent", "value": 1200},
    {"source": "Budget", "target": "Food", "value": 600}
  ]
}
```

- A flow in `links` runs from its `source` to its `target` and is as wide
  as its `value`, a number from 0 to 1e15. The things are named by the
  flows; there is no list of them.
- A thing is a bar as tall as what flows through it: the larger of what
  comes in and what goes out. Its name and that amount stand beside it. A
  text that would run into another one loses its amount first and is left
  out if it still does not fit.
- The flows must run one way. A flow from a thing to itself and flows that
  lead back in a circle are refused.
- The settings in the group `sankey` are `width` (800), `height` (500),
  `nodeWidth` (12), `nodePadding` (22, or 10 without amounts; less where
  many things stand in one column), `showValues` (true), `prefix` and
  `suffix` for the amounts (up to 16 characters each), `nodeAlignment` (`justify`, `left`, `right` or
  `center`) and `linkColor` (`gradient`, `source`, `target` or a colour).
- From Mermaid text, `sankey` or `sankey-beta` starts the diagram. Every
  line after it is one flow: `Source,Target,10`. A name with a comma stands
  in `"quotes"`, and a quote inside such a name is written twice. A title
  comes from the front matter.

## Mind map

```json
{
  "iteru": 1,
  "kind": "mindmap",
  "root": {
    "label": "Project plan",
    "shape": "square",
    "children": [
      {"label": "Goals", "children": [{"label": "Faster"}, {"label": "Simpler"}]},
      {"label": "Risks", "shape": "cloud", "classes": ["hot"]}
    ]
  },
  "classes": {"hot": {"fill": "#d32f2f", "color": "#ffffff"}}
}
```

- The `root` stands in the middle. Its `children` branch off to both sides:
  the first ones to the right, the rest to the left, as even in height as
  they can be. Their children stand further out on the same side, under one
  another in their order. With `"layout": "radial"` in `config` (Mermaid's name
  `cose-bilkent` works too) the branches stand all around the root, clockwise
  from the top; that is done for up to 400 nodes, as long as the circle fits
  into a PNG with two pixels for each unit.
- A node has a `label` and may have a `shape`: `default` (a soft box with a
  line under it), `square`, `rounded`, `circle`, `bang`, `cloud` or
  `hexagon`. With `"markdown": true` the label reads `**bold**` and
  `*italic*`.
- Every branch of the root has its own colour, and what branches off it
  keeps that colour. The lines get thinner further out.
- `classes` of the diagram are styles by name; `classes` of a node names the
  ones it takes.
- A node may have an `id`, which names its group in the scene, and an
  `icon`, which stands in front of the text.
- The settings in the group `mindmap` are `padding` (10) and `maxNodeWidth`
  (200), the width at which a text breaks.
- From Mermaid text, `mindmap` starts the diagram. The first line is the
  root; a line further in branches off the nearest line above that stands
  less far in. A node is plain text, `id[Square]`, `id(Rounded)`,
  `id((Circle))`, `id))Bang((`, `id)Cloud(` or `id{{Hexagon}}`; the text may
  stand in quotes, and as ``"`Markdown`"`` it may run over several lines.
  `::icon(fa fa-book)` and `:::class other` on a line of their own belong to
  the node above. `classDef hot fill:#d32f2f` gives a class its style; this
  line is Iteru's own, Mermaid styles mind maps with CSS.

## Git graph

```json
{
  "iteru": 1,
  "kind": "gitgraph",
  "actions": [
    {"action": "commit", "id": "Start"},
    {"action": "branch", "name": "develop"},
    {"action": "commit", "id": "Work", "type": "highlight"},
    {"action": "checkout", "name": "main"},
    {"action": "commit", "id": "Fix"},
    {"action": "merge", "name": "develop", "tag": "v1.0"},
    {"action": "checkout", "name": "develop"},
    {"action": "cherry_pick", "commit": "Fix"}
  ]
}
```

- `actions` are the steps in the order they happen. They start on the main
  branch. `branch` makes a branch at the last commit of the current one and
  moves to it, `checkout` moves to another branch, `merge` merges the named
  branch into the current one, and `cherry_pick` repeats a `commit` of
  another branch on the current one.
- A commit may have an `id`, a `message` (kept, not drawn), a `tag` and a
  `type`: `normal` (a dot), `reverse` (a dot with a cross) or `highlight` (a
  square). Without an `id`, a commit gets a made-up name that is the same
  every time. A merge takes `id`, `tag` and `type` too.
- To pick a merge commit, `parent` names one of the two commits it merged.
  A picked commit gets the tag `cherry-pick:` with the name, or the `tag`
  given.
- A step that cannot be done is an error that names the step: a branch that
  does not exist, a branch made twice, a merge with nothing
  new. Commits may share a name; it then means the last of them.
- `direction` is `LR` (the default), `TB` or `BT`: the way time runs. A
  branch has a lane of its own. `order` of a branch says where the lane
  stands, smaller numbers first; the main branch has 0, and branches without
  a number stand right after it in the order they were made.
- The settings in the group `gitGraph` are `showBranches` (true),
  `showCommitLabel` (true), `rotateCommitLabel` (true), `parallelCommits`
  (false: every commit has its own place in time), `mainBranchName` (`main`)
  and `mainBranchOrder` (0). The theme variables `git0` to `git7` colour the
  lanes; `commitLabelFontSize` and `tagLabelFontSize` (10) size the names
  and tags.
- From Mermaid text, `gitGraph` starts the diagram, with a direction after
  it if wanted: `gitGraph TB:`. The steps are `commit id: "a" tag: "v1"
  type: REVERSE`, `branch name order: 2`, `checkout name` or `switch name`,
  `merge name id: "m"` and `cherry-pick id: "a" parent: "b"`.

## Requirement diagram

```json
{
  "iteru": 1,
  "kind": "requirement",
  "requirements": [
    {
      "id": "login",
      "type": "functional",
      "number": "1.1",
      "text": "People sign in with two factors.",
      "risk": "high",
      "verify_method": "test"
    }
  ],
  "elements": [{"id": "login page", "type": "module", "doc_ref": "docs/login"}],
  "relations": [{"from": "login page", "to": "login", "type": "satisfies"}]
}
```

- A requirement has an `id`, which relations use and which is its heading,
  and may have a `type` (`requirement`, `functional`, `interface`,
  `performance`, `physical` or `design-constraint`), a `number`, a `text`, a
  `risk` (`low`, `medium` or `high`) and a `verify_method` (`analysis`,
  `demonstration`, `inspection` or `test`).
- An element has an `id` and may have a `type` in free words and a
  `doc_ref`. No two requirements or elements have the same `id`.
- A relation runs `from` one `to` the other. Its `type` is `contains` (a
  solid line with a circled plus at the whole), `copies`, `derives`,
  `satisfies`, `verifies`, `refines` or `traces` (dashed arrows).
- `direction`, `classes` and `style` work as in the entity relationship
  diagram. The distances come from `nodeSpacing` and `rankSpacing` in the
  group `flowchart`.
- From Mermaid text, `requirementDiagram` starts the diagram. A box is
  `functionalRequirement name { id: 1.1 ... }` with one key on each line:
  `id`, `text`, `risk` and `verifymethod`, or `type` and `docref` for an
  `element`. A relation is `a - satisfies -> b` or `b <- satisfies - a`.
  `direction`, `classDef`, `class`, `style` and `name:::class` work too.

## C4 diagram

```json
{
  "iteru": 1,
  "kind": "c4",
  "level": "container",
  "title": "Shop",
  "elements": [
    {"id": "buyer", "type": "person", "label": "Buyer"},
    {
      "id": "web",
      "type": "container",
      "label": "Web shop",
      "technology": "Rust",
      "description": "Shows the goods and takes orders."
    },
    {"id": "db", "type": "container", "shape": "db", "label": "Orders"},
    {"id": "bank", "type": "system", "external": true, "label": "Bank"}
  ],
  "boundaries": [
    {"id": "shop", "label": "Shop", "type": "System", "members": ["web", "db"]}
  ],
  "relations": [
    {"from": "buyer", "to": "web", "label": "Orders", "technology": "HTTPS"},
    {"from": "web", "to": "db", "label": "Stores"},
    {"from": "web", "to": "bank", "label": "Collects the money"}
  ]
}
```

- `level` is `context`, `container`, `component`, `dynamic` or
  `deployment`. It changes only one thing: the relations of a `dynamic`
  diagram are numbered in their order. Any element may stand at any level.
- An element has an `id` and a `type`: `person`, `system`, `container` or
  `component`. Its `shape` is `box`, `db` (a cylinder), `queue` (a lying
  cylinder), `rounded` or `octagon` (a box with its corners cut off).
  `"shadow": true` gives it a shadow if it is filled. `external` says that it is not part of what the diagram is
  about and makes it grey. `label`, `technology` and `description` are its
  texts, `link` is kept as data, `style` is as in a flowchart.
  An `icon` stands above the texts; its name is one of the
  [icons](#icons-and-pictures). Boundaries and relations may have one too,
  before their text.
- `classes` holds styles by name. Elements, boundaries and relations name
  those they take in a `classes` of their own; their `style` wins. Besides
  the style a class may have a `shape` (for elements that are a `box`, and
  for boundaries), a `shadow`, and an `icon` and a `technology` for those that
  have none of their own.
- A `legend` text on a class explains the class below the diagram, as in
  `"classes": {"new": {"fill": "darkgreen", "legend": "new in this release"}}`.
  Elements, boundaries and relations may have a `legend` text too. Only what is
  used is shown. In front of the text stands the icon, or the one named by
  `legend_icon`. `"legend": true` on the diagram explains every kind of
  element and every class that is used, a class without a text by its name;
  `"legend": false` shows no legend. `legend_title` is its heading.
- A boundary is a dashed frame around its `members`, which are elements or
  other boundaries. Its `type` is any text and stands in brackets. With
  `"deployment": true` it is a node that things run on, with a solid frame.
  It may have a `shadow` and the `shape` `rounded` or `octagon`.
- Elements without relations, and parts that no relation joins, stand in
  several rows where there is room, so that the picture does not get wide.
- A relation runs `from` one thing `to` another, boundaries included, and may
  have a `label`, a `technology` and a `description`, which stand under one
  another, and a `link`, which is kept as data. `both_ways` gives it two heads.
  `"towards": "back"` places its end before its start, `"left"` and `"right"`
  beside it. Only elements of the same boundary can stand side by side like
  this; between others `left` and `right` change nothing. `offset` moves the
  texts, `[10, -20]` to the right and up. In its `style`, `color` is for the text and `stroke`
  for the line.
- `direction` is `TB` unless it says otherwise.
- With `columns` or `boundary_columns` everything stands in rows in the order
  it is written in: in each boundary first its elements, `columns` (4) in a
  row, then the boundaries in it, `boundary_columns` (2) in a row. The
  relations then place nothing. On a [grid](#on-a-grid) its places count, and
  neither these numbers nor `left` and `right`.
- The settings in the group `c4` are `width` (216, where texts are broken),
  `c4ShapeMargin` (50, between things side by side), `c4BoundaryMargin` (60,
  between rows) and the colours such as `person_bg_color`,
  `external_system_bg_color` and `container_border_color`.
- From Mermaid text, `C4Context`, `C4Container`, `C4Component`, `C4Dynamic`
  or `C4Deployment` starts the diagram. The calls are the known ones:
  `Person`, `System`, `Container` and `Component` with `Db`, `Queue` and
  `_Ext` behind them, the boundaries and `Deployment_Node` with `{ ... }`,
  `Rel`, `BiRel`, `Rel_Back`, `UpdateElementStyle`, `UpdateBoundaryStyle`
  and `UpdateRelStyle` with its offsets. `Rel_U` and `Rel_Back` put the end
  above the start, `Rel_L` and `Rel_R` beside it, and `Rel_D` is the same as
  `Rel`. `UpdateLayoutConfig` gives `columns` and `boundary_columns`. A
  `$sprite` is the name of an icon. `$tags="a+b"` names classes, which
  `AddElementTag`, `AddBoundaryTag` and `AddRelTag` describe with the same
  colours as the calls above and with `$borderStyle` or `$lineStyle`
  (`SolidLine()`, `DashedLine()`, `DottedLine()`, `BoldLine()`) and
  `$borderThickness` or `$lineThickness`. `$shadowing="true"`, `$shape`
  (`RoundedBoxShape()`, `EightSidedShape()`), `$sprite`, `$techn`,
  `$legendText` and `$legendSprite` are known to all of them, the two first
  not to relations. `SHOW_LEGEND()` and `LAYOUT_WITH_LEGEND()` are the same as
  `"legend": true`; what stands in their brackets changes nothing.

## Block diagram

```json
{
  "iteru": 1,
  "kind": "block",
  "columns": 3,
  "blocks": [
    {"id": "web", "label": "Web shop"},
    {"id": "to", "type": "arrow", "label": "orders", "arrows": ["right"]},
    {"id": "store", "label": "Store", "shape": "database"},
    {
      "id": "shared",
      "type": "group",
      "span": 3,
      "columns": 2,
      "blocks": [{"id": "log", "label": "Logs"}, {"id": "mail", "label": "Mail"}]
    }
  ],
  "edges": [{"from": "web", "to": "log", "label": "writes"}]
}
```

- The `blocks` fill the `columns` row by row, in their order. Without
  `columns` they stand in one row. All columns are equally wide, each row is
  as high as its highest block. There are 1 to 1000 columns.
- A block has an `id` and may have a `label`, a `shape` with the names of the
  flowchart, a `span` (how many columns it is wide), `classes` and a `style`.
- `"type": "space"` leaves a place empty. `"type": "arrow"` is a thick arrow
  that points to the sides in `arrows` (`right`, `left`, `up`, `down`).
  `"type": "group"` is a frame with `columns` and `blocks` of its own; it
  shows its `label` if it has one.
- `edges`, `classes` and `edge_style` work as in a flowchart. Edges are
  straight lines as long as none runs over another block. Else all of them run
  around the blocks with right angles, and the blocks stand further apart. No
  edge joins a group with a block in it.
- The setting `padding` (8) in the group `block` is the gap between blocks. If
  it is given and less than 28, there is no way between the blocks and edges
  stay straight.
- From Mermaid text, `block` or `block-beta` starts the diagram. Blocks are
  written as in a flowchart, several on one line; `a:2` is two columns wide,
  `columns 3`, `space:2`, `block:name:2 ... end` and
  `a<["Text"]>(right, down)` are the other forms. `x` stands for left and
  right, `y` for up and down.

## Architecture diagram

```json
{
  "iteru": 1,
  "kind": "architecture",
  "services": [
    {"id": "web", "icon": "server", "label": "Web shop"},
    {"id": "db", "icon": "database", "label": "Orders"},
    {"id": "files", "icon": "disk", "label": "Files"}
  ],
  "groups": [
    {"id": "shop", "icon": "cloud", "label": "Shop", "members": ["web", "db", "files"]}
  ],
  "edges": [
    {"from": "web", "to": "db", "label": "stores"},
    {"from": "web", "from_side": "bottom", "to": "files", "to_side": "top"}
  ]
}
```

- A service has an `id` and may have a `label` and an `icon`: `cloud`,
  `database`, `disk`, `internet` or `server`. Any other
  [icon](#icons-and-pictures) goes by its name; the name of one that does not
  exist, such as `logos:aws-lambda` without its pack, is written in the box.
- A junction has only an `id`: a point where edges meet.
- A group is a frame around its `members`: services, junctions and other
  groups. It may have a `label` and an `icon`.
- An edge runs `from` one service or junction `to` another. `from_side` (by
  default `right`) and `to_side` (by default `left`) name the sides, and they
  say where things stand: from the right side of one to the left side of
  another puts the other to the right, in the same row. `from_group` and
  `to_group` end the edge at the frame around the service instead.
  `arrow_start` and `arrow_end` are as in a flowchart. Edges run level and
  upright and go around what is in their way.
- `align` puts things in one line: `{"axis": "row", "members": ["a", "b"]}`
  side by side, `"column"` under one another. They are in the same group.
- The settings in the group `architecture` are `iconSize` (80), `padding`
  (40) and `fontSize`. Those of Mermaid that steer a search with chance
  have no meaning here: the same diagram always gives the same picture.
- From Mermaid text, `architecture` or `architecture-beta` starts the
  diagram, with `group id(icon)[Text] in parent`, `service`, `junction`,
  `a:R --> L:b`, `a{group}:B -[Text]- T:b` and `align row a b`.

## Tree view

```json
{
  "iteru": 1,
  "kind": "treeview",
  "nodes": [
    {
      "label": "src/",
      "description": "all the code",
      "children": [
        {"label": "main.rs", "classes": ["highlight"]},
        {"label": "lib.rs"}
      ]
    },
    {"label": "README.md"}
  ]
}
```

- `nodes` are the lines at the top, `children` what is below a line.
- `label` is shown as it is; one that ends in `/` is a folder and bold.
  `description` stands beside it in italics.
- `icon` is `file`, `folder` or `none`. With the setting `showIcons` lines
  without an `icon` get the one that fits them. Any other [icon](#icons-and-pictures) goes by its name.
  `filenameIcons`, `extensionIcons` and `defaultIconPack` say which icon goes
  with which file.
- `classes` holds styles by name: `fill` and `stroke` draw a box behind a
  line, `color`, `size`, `weight` and `italic` change its text. A line names
  those it takes in its own `classes`. `highlight` marks a line also without
  being described. In Mermaid text a class is described with
  `classDef name fill:#dfd` on a line of its own.
- The settings in the group `treeView` are `rowIndent`, `paddingX`,
  `paddingY`, `lineThickness` and `showIcons`.
- From Mermaid text, `treeView` or `treeView-beta` starts the tree, set in
  by spaces or drawn with the lines `├──`, `└──` and `│`, with `## text`,
  `:::class` and `icon(name)` after a name.

## Ishikawa diagram

```json
{
  "iteru": 1,
  "kind": "ishikawa",
  "problem": "Website is slow",
  "causes": [
    {"label": "People", "causes": [
      {"label": "No training"},
      {"label": "Too few", "causes": [{"label": "Budget was cut"}]}
    ]},
    {"label": "Machines", "causes": [{"label": "Old servers"}]}
  ]
}
```

- `problem` is written at the head of the fish. The outermost `causes` are
  its bones, above and below the spine by turns; each cause may have
  `causes` of its own.
- The settings in the group `ishikawa` are `fontSize` and `wrappingWidth`.
- From Mermaid text, `ishikawa` or `ishikawa-beta` starts the diagram. The
  first line is the problem, the others are causes, set in below what they
  cause.

## Venn diagram

```json
{
  "iteru": 1,
  "kind": "venn",
  "sets": [
    {"id": "front", "label": "Frontend", "size": 20, "texts": [{"id": "React"}]},
    {"id": "back", "label": "Backend", "size": 12}
  ],
  "unions": [
    {"sets": ["front", "back"], "label": "APIs", "size": 4}
  ]
}
```

- A set is a circle with an `id`, a `label`, a `size` (its area, by default
  10) and `texts` that belong to it alone. There may be at most 24.
- A union names the `sets` that have something in common. `size` is the area
  two of them share, by default a quarter of the smaller one. Circles cannot
  keep every set of sizes; then the picture comes as close as it can.
- A text has an `id` and may have a `label`.
- All of them may have a `style`.
- The settings in the group `venn` are `width` (800) and `height` (450).
- From Mermaid text, `venn` or `venn-beta` starts the diagram, with
  `set A["Text"]:20`, `union A,B["Text"]:4`, `text id["Text"]` below them and
  `style A,B fill:#fd5`.

## Cynefin diagram

```json
{
  "iteru": 1,
  "kind": "cynefin",
  "complex": ["Find the cause", "Run an experiment"],
  "complicated": ["Analyse the data"],
  "clear": ["Restart the service"],
  "chaotic": ["Call for help"],
  "confusion": ["Unknown failure"],
  "transitions": [
    {"from": "complex", "to": "complicated", "label": "Pattern found"}
  ]
}
```

- Each domain has a list of texts. In the middle only the first three are
  shown if there are more, and how many are missing.
- A transition is an arrow `from` one domain `to` another and may have a
  `label`.
- The settings in the group `cynefin` are `width` (800), `height` (600; more
  if the entries need it), `padding` (40), `showDomainDescriptions`,
  `boundaryAmplitude` (8, how wavy the lines are) and `seed` (another number
  gives other waves).
- From Mermaid text, `cynefin` or `cynefin-beta` starts the diagram, with the
  name of a domain, its texts in quotes below it, and
  `complex --> complicated : "Text"`.

## Event model

```json
{
  "iteru": 1,
  "kind": "eventmodeling",
  "frames": [
    {"id": "01", "type": "ui", "name": "Cart"},
    {"id": "02", "type": "command", "name": "Add item", "data": "id: 17\ncount: 2"},
    {"id": "03", "type": "event", "name": "Item added", "namespace": "Shop"},
    {"id": "04", "type": "readmodel", "name": "Items", "from": ["03"]}
  ]
}
```

- `frames` stand from left to right in the order of time. `type` is `ui`,
  `processor`, `command`, `readmodel` or `event`, and gives the lane and the
  colour. Each `namespace` has lanes of its own.
- `data` is shown below the name, line by line. `data_type` is kept and not
  drawn.
- `from` lists the frames a frame follows from. Without it, Iteru joins it to
  the last one before it that can be its cause: a command follows from a
  screen or a processor, an event from a command, a read model from an event,
  a screen from a read model, a processor from an event or a read model.
  `"reset": true` starts anew, so that nothing before it counts.
- The settings in the group `eventmodeling` are `fontSize` and
  `wrappingWidth`.
- From Mermaid text, `eventmodeling` starts the model, with
  `tf 01 ui Cart`, `rf` for a new start, `{ data }` or `[[Name]]` behind a
  frame, `->> 01` for `from`, and `data Name { … }`.

## Wardley map

```json
{
  "iteru": 1,
  "kind": "wardley",
  "components": [
    {"name": "Guest", "type": "anchor", "visibility": 0.95, "evolution": 0.6},
    {"name": "Cup of tea", "visibility": 0.8, "evolution": 0.6},
    {"name": "Kettle", "visibility": 0.4, "evolution": 0.35, "evolve_to": 0.6,
     "sourcing": "buy", "inertia": true}
  ],
  "links": [
    {"from": "Guest", "to": "Cup of tea"},
    {"from": "Cup of tea", "to": "Kettle", "label": "boils", "flow": "forward"}
  ],
  "notes": [{"text": "Soon standard", "visibility": 0.3, "evolution": 0.5}]
}
```

- Places are given as `visibility`, from 0 at the bottom to 1 at the top, and
  `evolution`, from 0 at the left to 1 at the right.
- A component has a `name` and may have `evolve_to` (a red arrow), `trend`
  (an arrow to any place), `sourcing` (`build`, `buy`, `outsource` or
  `market`), `inertia` and a `pipeline`: parts with a `name` and an
  `evolution` in a box below it. An `anchor` is a name alone. Names look for a
  free place unless `label_offset` gives one: `[right, down]`.
- A link joins two components or parts by name. `flow` is `forward`, `back`
  or `both`; `dashed` is true or false.
- `stages` are strips from left to right with a `name`, a second name in
  `note`, and where they end in `until`.
- `notes` are texts. `annotations` are numbers on the map, each with a
  `number`, a `text` and places in `at`; the texts stand in a list, at
  `annotations_at` if that is given. `forces` are thick arrows, of the type
  `accelerator` or `deaccelerator`.
- `width` (1100) and `height` (600) may also be set in the group `wardley`,
  with `fontSize`.
- From Mermaid text, `wardley` or `wardley-beta` starts the map.

## Railroad diagram

```json
{
  "iteru": 1,
  "kind": "railroad",
  "rules": [
    {"name": "number", "items": [
      {"type": "optional", "items": [{"type": "terminal", "text": "-"}]},
      {"type": "repeat", "items": [{"type": "nonterminal", "text": "digit"}]}
    ]}
  ]
}
```

- Each rule has a `name` and `items`, one after another. A long rule goes on
  in the next row.
- `terminal`, `nonterminal` and `special` have a `text`: characters as they
  are, the name of a rule, or something said in words.
- The others have `items`. In a `choice` each is a way of its own; in
  `sequence`, `optional`, `repeat` and `group` they follow one another. An
  empty `sequence` in a `choice` is a way past the others.
- A `repeat` runs at least once, or `min` and at most `max` times. With
  `"min": 0` there is a way past it.
- A `group` draws a frame with its `text` around its parts.
- The settings in the group `railroad` are `fontSize` and `maxWidth` (900).
- From Mermaid text, the first word names the notation: `railroad-ebnf`
  (W3C and ISO), `railroad-abnf`, `railroad-peg`, or `railroad` with calls
  such as `sequence(terminal("a"), nonterminal("b"))`. In ABNF a `;` ends a
  rule or starts a comment; what follows on the line is a comment unless it
  is a rule.

## Swimlanes

```json
{
  "iteru": 1,
  "kind": "swimlane",
  "nodes": [
    {"id": "order", "label": "Places the order"},
    {"id": "check", "label": "In stock?", "shape": "diamond"}
  ],
  "edges": [{"from": "order", "to": "check"}],
  "subgraphs": [
    {"id": "customer", "label": "Customer", "members": ["order"]},
    {"id": "sales", "label": "Sales team", "members": ["check"]}
  ]
}
```

- The words are those of a [flowchart](#flowchart). The outermost
  `subgraphs` are lanes: side by side in the order they are written, each as
  long as the whole diagram. Subgraphs in them are frames.
- With `direction` `TB` or `BT` the lanes stand beside one another, with `LR`
  or `RL` below one another.
- From Mermaid text, `swimlane` or `swimlane-beta` starts the diagram. A node
  named in two lanes stays in the first; a lane that loses all its nodes this
  way is left out.

## Agent flow

```json
{
  "iteru": 1,
  "kind": "agentflow",
  "nodes": [
    {"id": "ask", "type": "input", "label": "Question"},
    {"id": "think", "label": "Think", "data": {"model": "large"}},
    {"id": "find", "type": "tool", "label": "Search"}
  ],
  "edges": [
    {"from": "ask", "to": "think"},
    {"from": "think", "to": "find"}
  ],
  "flows": [{"id": "work", "label": "Work", "members": ["think", "find"]}]
}
```

- The `type` of a node gives its shape: `task` (default), `tool`, `input`,
  `decision`, `refdoc`, `action` or `connector`. `shape` names another one of
  the [flowchart](#flowchart).
- `data` holds whatever else there is to say about a node or a flow. It is
  kept and not drawn; a `description` becomes the text shown when pointing at
  the node.
- Edges are those of a flowchart. Usual are a plain arrow for what comes
  next, `"line": "dotted", "arrow_end": "none"` for a look at something, and
  `"arrow_end": "cross"` for the way of a failure.
- `flows` are frames around their `members`. With `"collapsed": true` a flow
  is one box, and edges to what is in it end there.
- `direction`, `classes` and `edge_style` are as in a flowchart.
- From Mermaid text, `agentflow` or `agentflow-beta` starts the diagram, with
  `id["Text"]@{ shape: tool }`, `flow id["Text"]` … `end`, `global` … `end`,
  `connector id["Text"]` and `id@{ view: "collapsed" }`.

## Data

```json
{
  "iteru": 1,
  "kind": "data",
  "data": {
    "name": "shop",
    "database": {"host": "db", "port": 5432},
    "regions": [{"id": "eu"}, {"id": "us"}]
  },
  "entries": [
    {"path": "database.port", "style": {"fill": "lightyellow"}},
    {"path": "regions[1]", "view": "collapsed"}
  ]
}
```

- `data` is any JSON value. Each list and object that holds something is a
  card, with a link from the line it belongs to. Keys keep their order.
- `entries` say how parts are shown. `path` names the keys from the outside
  in: `database.port`, `regions[0]`, `["a key with spaces"]`, or `$` for all.
  `view` is `collapsed` or `expanded`; `classes` and `style` colour a card or
  a line.
- `collapse_depth` collapses what lies deeper, unless an entry expands it.
- `direction` is `LR` (default), `RL`, `TB` or `BT`.
- From Mermaid text, `json` or `yaml` starts the diagram. Lines with
  `direction`, `classDef`, `class`, `style` and `path@{ view: collapsed }`
  come before the data. YAML tags (`!!str`) and keys that start with `?` are
  refused; anchors, aliases and `<<` are followed. `%%` starts a remark
  between the lines of YAML and is text inside a value. Whole numbers that do
  not fit into 64 bits are rounded in `json`; put them in quotes to keep them.

## Use case diagram

```json
{
  "iteru": 1,
  "kind": "usecase",
  "direction": "LR",
  "actors": [
    {"id": "customer", "label": "Customer"},
    {"id": "clerk", "label": "Clerk", "type": "hollow", "stereotype": "Employee"}
  ],
  "usecases": [
    {"id": "order", "label": "Place an order"},
    {"id": "pay", "label": "Pay"}
  ],
  "boundaries": [{"id": "shop", "label": "The shop", "members": ["order", "pay"]}],
  "notes": [{"for": "pay", "text": "By card only"}],
  "relations": [
    {"from": "customer", "to": "order", "arrow_end": "arrow", "label": "any time"},
    {"from": "order", "to": "pay", "type": "include"}
  ]
}
```

- An actor has the `type` `normal` (default), `hollow` or `awesome`, or an
  `icon`: one of the pictures of the [architecture diagram](#architecture-diagram).
  Other names give a box with the name.
- A use case has the `shape` `ellipse` (default) or `rect`.
- Both take `stereotype`, and `business: true` for the slash of a business
  model (not with an icon, `awesome` or `rect`).
- A boundary holds actors and use cases and has the `type` `rect` (default)
  or `package`.
- `tables` show data: `{"id": "order1", "data": {"id": 17}}`, with a line for
  each value and its path.
- A relation has the `type` `association` (default), `include`, `extend` or
  `generalization`. Only an association takes `label`, `arrow_start` and
  `arrow_end`; they are `none` unless given. `length` is as for edges of a
  flowchart.
- Actors, use cases, boundaries, tables and relations take `classes` and
  `style`.
- In Mermaid text a key written twice in a table is refused. A
  relation may have an `animation`, as an [edge](#flowchart) has.

## The scene

`iteru render --format scene` writes the finished picture as JSON: its
`width` and `height`, the `background`, the accessible `title` and
`description`, and `items`. An item is a `group` (with a `role` such as
`node`, `edge`, `cluster` or `note`, and the `id` of what it shows), a
`shape` (`rect`, `ellipse`, `line`, `polygon`, `polyline` or `path`, with
`fill` and `stroke`) or a line of `text` (position of the baseline, anchor,
size, measured width and runs of equal style). Lengths are CSS pixels, `y`
grows downwards. `iteru schema scene` prints the exact schema. Programs that
put a diagram into a document read this.
