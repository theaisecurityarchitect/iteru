//! What a diagram says, apart from how it is written.
//!
//! The Mermaid notation and the JSON format are two ways to write the same
//! values. The types here are those values; the JSON Schema is generated
//! from them.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::data::Data;
use crate::error::suggest;
use crate::geom::Color;
use crate::icons::Icon;
use crate::picture::Picture;

/// The version of the JSON format this build reads and writes.
pub const FORMAT_VERSION: u32 = 1;

/// Declares an enum that is written as a string, with other spellings that
/// are read as well, and an error that suggests the closest name.
macro_rules! string_enum {
    ($(#[$m:meta])* $vis:vis enum $name:ident {
        $( $(#[$vm:meta])* $var:ident = $s:literal $(| $alias:literal)* ),+ $(,)?
    }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        $vis enum $name { $( $(#[$vm])* $var ),+ }

        impl $name {
            /// The names as written in JSON.
            pub const NAMES: &'static [&'static str] = &[$($s),+];

            /// The name as written in JSON.
            pub fn as_str(self) -> &'static str {
                match self { $(Self::$var => $s),+ }
            }

            /// Reads a name or one of its other spellings.
            pub fn parse(s: &str) -> Option<Self> {
                match s { $( $s $(| $alias)* => Some(Self::$var), )+ _ => None }
            }
        }

        impl Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str(self.as_str())
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let s = String::deserialize(d)?;
                Self::parse(&s).ok_or_else(|| {
                    let shown: String = s.chars().take(40).collect();
                    let hint = suggest(&s, Self::NAMES.iter().copied())
                        .map(|h| format!(" ({h})"))
                        .unwrap_or_default();
                    serde::de::Error::custom(format!(
                        "\"{shown}\" is not one of {}{hint}",
                        Self::NAMES.join(", ")
                    ))
                })
            }
        }

        impl JsonSchema for $name {
            fn schema_name() -> std::borrow::Cow<'static, str> {
                stringify!($name).into()
            }
            fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
                schemars::json_schema!({ "type": "string", "enum": Self::NAMES })
            }
        }
    };
}

string_enum! {
    /// How fast dashes move along a line.
    pub enum Motion {
        /// Slowly.
        Slow = "slow",
        /// Fast.
        Fast = "fast",
    }
}

string_enum! {
    /// How a line bends.
    pub enum LineCurve {
        /// A smooth curve near its points.
        Basis = "basis" | "bumpX" | "bumpY" | "bundle",
        /// Straight pieces.
        Linear = "linear",
        /// Straight pieces with rounded corners.
        Rounded = "rounded",
        /// Right-angled steps, turning half-way.
        Step = "step",
        /// Right-angled steps, turning at the start.
        StepBefore = "stepBefore",
        /// Right-angled steps, turning at the end.
        StepAfter = "stepAfter",
        /// A smooth curve through its points.
        Natural = "natural" | "cardinal" | "catmullRom" | "monotoneX" | "monotoneY",
    }
}

string_enum! {
    /// The direction a diagram flows in.
    #[derive(Default)]
    pub enum Direction {
        /// Top to bottom.
        #[default]
        Tb = "TB" | "TD" | "tb" | "td",
        /// Bottom to top.
        Bt = "BT" | "bt",
        /// Left to right.
        Lr = "LR" | "lr",
        /// Right to left.
        Rl = "RL" | "rl",
    }
}

/// A line style as written in JSON: a colour, or its parts.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StrokeParts {
    /// The colour of the line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paint: Option<Color>,
    /// The width of the line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness: Option<f64>,
    /// Lengths of dashes and gaps in turn; empty for a solid line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dash: Option<Vec<f64>>,
}

/// How something looks where it differs from the theme. The words are the
/// ones Medu uses for the same things.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Style {
    /// The colour inside.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Color>,
    /// The line around.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<StrokeParts>,
    /// The text colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    /// The font size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    /// The font weight from 100 to 900; 600 and more is drawn bold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<u16>,
    /// Whether the text is italic.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    /// The opacity of fill and line, from 0 to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f64>,
}

impl Style {
    /// Whether nothing is set.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Lays `over` on top: what it sets wins.
    pub fn apply(&mut self, over: &Self) {
        if over.fill.is_some() {
            self.fill = over.fill;
        }
        if let Some(s) = &over.stroke {
            let mine = self.stroke.get_or_insert_with(StrokeParts::default);
            if s.paint.is_some() {
                mine.paint = s.paint;
            }
            if s.thickness.is_some() {
                mine.thickness = s.thickness;
            }
            if s.dash.is_some() {
                mine.dash.clone_from(&s.dash);
            }
        }
        if over.color.is_some() {
            self.color = over.color;
        }
        if over.size.is_some() {
            self.size = over.size;
        }
        if over.weight.is_some() {
            self.weight = over.weight;
        }
        if over.italic.is_some() {
            self.italic = over.italic;
        }
        if over.opacity.is_some() {
            self.opacity = over.opacity;
        }
    }

    /// Reads style as Mermaid writes it: CSS properties separated by commas
    /// or semicolons, such as `fill:#f9f,stroke:#333,stroke-width:4px`.
    /// Properties Iteru does not draw are skipped.
    pub fn from_css(css: &str) -> Self {
        let mut st = Self::default();
        let mut depth = 0u32;
        let mut start = 0;
        let mut parts = Vec::new();
        let mut escaped = false;
        for (i, ch) in css.char_indices() {
            if escaped || ch == '\\' {
                // Mermaid writes \, for a comma inside a value.
                escaped = !escaped;
                continue;
            }
            match ch {
                '(' => depth += 1,
                ')' => depth = depth.saturating_sub(1),
                ',' | ';' if depth == 0 => {
                    parts.push(&css[start..i]);
                    start = i + 1;
                }
                _ => {}
            }
        }
        parts.push(&css[start..]);
        for part in parts.into_iter().take(64) {
            let Some((name, value)) = part.split_once(':') else {
                continue;
            };
            let name = name.trim().to_ascii_lowercase();
            let value = value.trim().trim_end_matches("!important").trim();
            let px = || crate::theme::parse_px(value).filter(|v| *v >= 0.0 && *v <= 1000.0);
            match name.as_str() {
                "fill" | "background" | "background-color" => {
                    st.fill = Color::parse(value).or(st.fill)
                }
                "stroke" | "border-color" => {
                    if let Some(c) = Color::parse(value) {
                        st.stroke.get_or_insert_with(StrokeParts::default).paint = Some(c);
                    }
                }
                "stroke-width" => {
                    if let Some(w) = px() {
                        st.stroke.get_or_insert_with(StrokeParts::default).thickness = Some(w);
                    }
                }
                "stroke-dasharray" => {
                    let dash: Vec<f64> = value
                        .split([' ', ',', '\\'])
                        .filter_map(crate::theme::parse_px)
                        .filter(|v| *v >= 0.0 && *v <= 1000.0)
                        .take(16)
                        .collect();
                    if !dash.is_empty() || value == "none" {
                        st.stroke.get_or_insert_with(StrokeParts::default).dash = Some(dash);
                    }
                }
                "color" => st.color = Color::parse(value).or(st.color),
                "font-size" => st.size = px().filter(|v| *v >= 1.0).or(st.size),
                "font-weight" => {
                    st.weight = match value {
                        "bold" | "bolder" => Some(700),
                        "normal" | "lighter" => Some(400),
                        v => v.parse::<u16>().ok().filter(|w| (1..=1000).contains(w)),
                    }
                    .or(st.weight);
                }
                "font-style" => st.italic = Some(matches!(value, "italic" | "oblique")),
                "opacity" => {
                    st.opacity = value
                        .parse::<f64>()
                        .ok()
                        .filter(|v| (0.0..=1.0).contains(v))
                        .or(st.opacity)
                }
                _ => {}
            }
        }
        st
    }
}

/// What every diagram may carry besides its content.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Meta {
    /// A title shown above the diagram.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// A title for people who cannot see the picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acc_title: Option<String>,
    /// A description for people who cannot see the picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acc_descr: Option<String>,
    /// Settings under Mermaid's names, such as `{"theme": "forest",
    /// "themeVariables": {"lineColor": "#f00"}, "flowchart": {"curve":
    /// "linear"}}`. Names Iteru does not know are ignored.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub config: Map<String, Value>,
    /// Icons of the diagram's own by their names. Labels and nodes use them
    /// like the ones Iteru brings along.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub icons: BTreeMap<String, Icon>,
    /// Pictures of the diagram by their names, each a whole PNG or JPEG file.
    /// Nodes of flowcharts show them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pictures: BTreeMap<String, Picture>,
}

// ---------------------------------------------------------------------------
// Flowchart
// ---------------------------------------------------------------------------

string_enum! {
    /// The outline of a flowchart node. The names are Mermaid's.
    #[derive(Default)]
    pub enum NodeShape {
        /// A box.
        #[default]
        Rect = "rect" | "rectangle" | "proc" | "process" | "square",
        /// A box with rounded corners.
        Rounded = "rounded" | "event",
        /// A box with half-circle ends.
        Stadium = "stadium" | "pill" | "terminal",
        /// A box with a second line inside each side.
        Subroutine = "fr-rect" | "subroutine" | "subprocess" | "subproc" | "framed-rectangle",
        /// A standing cylinder.
        Cylinder = "cyl" | "cylinder" | "db" | "database",
        /// A circle.
        Circle = "circle" | "circ",
        /// A box with a notch cut into its left side.
        Odd = "odd" | "asymmetric",
        /// A diamond.
        Diamond = "diamond" | "diam" | "decision" | "question" | "rhombus",
        /// A hexagon.
        Hexagon = "hex" | "hexagon" | "prepare",
        /// A box leaning to the right.
        LeanRight = "lean-r" | "lean-right" | "in-out" | "parallelogram",
        /// A box leaning to the left.
        LeanLeft = "lean-l" | "lean-left" | "out-in" | "parallelogram-alt",
        /// A trapezoid, wider at the bottom.
        Trapezoid = "trap-b" | "trapezoid" | "trapezoid-bottom" | "priority",
        /// A trapezoid, wider at the top.
        InvTrapezoid = "trap-t" | "inv-trapezoid" | "trapezoid-top" | "manual" | "trapezoid-alt",
        /// A circle with a second circle around it.
        DoubleCircle = "dbl-circ" | "double-circle",
        /// Text without an outline.
        Text = "text",
        /// A small filled circle.
        SmallCircle = "sm-circ" | "small-circle" | "start",
        /// A filled circle with a ring around it.
        FramedCircle = "fr-circ" | "framed-circle" | "stop",
        /// A filled circle.
        FilledCircle = "f-circ" | "filled-circle" | "junction",
        /// An ellipse.
        Ellipse = "ellipse",
        /// A thick bar.
        Fork = "fork" | "join",
        /// A spiky outline.
        Bang = "bang",
        /// A cloud.
        Cloud = "cloud",
        /// A card with a corner cut off.
        Card = "notch-rect" | "card" | "notched-rectangle",
        /// An hourglass, without text.
        Hourglass = "hourglass" | "collate",
        /// A lightning bolt, without text.
        Bolt = "bolt" | "com-link" | "lightning-bolt",
        /// A curly brace at the left of the text.
        Brace = "brace" | "brace-l" | "comment",
        /// A curly brace at the right of the text.
        BraceRight = "brace-r",
        /// Curly braces on both sides.
        Braces = "braces",
        /// A box with a round right side.
        Delay = "delay" | "half-rounded-rectangle",
        /// A lying cylinder.
        LyingCylinder = "h-cyl" | "das" | "horizontal-cylinder",
        /// A cylinder with a second line below its lid.
        LinedCylinder = "lin-cyl" | "disk" | "lined-cylinder",
        /// A screen: a point to the left, round to the right.
        CurvedTrapezoid = "curv-trap" | "curved-trapezoid" | "display",
        /// A box with a line below its upper edge.
        DividedRect = "div-rect" | "div-proc" | "divided-process" | "divided-rectangle",
        /// A sheet of paper.
        Document = "doc" | "document",
        /// A sheet of paper with a line at its left side.
        LinedDocument = "lin-doc" | "lined-document",
        /// A sheet of paper with a tag at a corner.
        TaggedDocument = "tag-doc" | "tagged-document",
        /// Several sheets of paper.
        Documents = "docs" | "documents" | "st-doc" | "stacked-document",
        /// Several boxes on one another.
        StackedRect = "st-rect" | "processes" | "procs" | "stacked-rectangle",
        /// A box with a tag at a corner.
        TaggedRect = "tag-rect" | "tag-proc" | "tagged-process" | "tagged-rectangle",
        /// A box with a line at its left side.
        LinedRect = "lin-rect" | "lin-proc" | "lined-process" | "lined-rectangle" | "shaded-process",
        /// A box with a line at its left side and one at the top.
        WindowPane = "win-pane" | "internal-storage" | "window-pane",
        /// A triangle.
        Triangle = "tri" | "extract" | "triangle",
        /// A triangle that stands on its tip.
        FlippedTriangle = "flip-tri" | "flipped-triangle" | "manual-file",
        /// A box with both upper corners cut off.
        NotchedPentagon = "notch-pent" | "loop-limit" | "notched-pentagon",
        /// A box with a sloping upper edge.
        SlopedRect = "sl-rect" | "manual-input" | "sloped-rectangle",
        /// A strip of paper with waves at the top and at the bottom.
        PaperTape = "flag" | "paper-tape",
        /// A box whose sides both bend to the left.
        BowRect = "bow-rect" | "bow-tie-rectangle" | "stored-data",
        /// A circle with a cross in it, without text.
        CrossedCircle = "cross-circ" | "crossed-circle" | "summary",
        /// A box with a line at the top and at the bottom only.
        Datastore = "datastore" | "data-store",
    }
}

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

fn is_false(v: &bool) -> bool {
    !*v
}

/// A flowchart node.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Node {
    /// The name edges and subgraphs use for the node.
    pub id: String,
    /// The text in the node. Without one the name is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Whether the label is Markdown.
    #[serde(default, skip_serializing_if = "is_false")]
    pub markdown: bool,
    /// The outline.
    #[serde(default, skip_serializing_if = "is_default")]
    pub shape: NodeShape,
    /// Names of classes whose style the node takes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    /// Style of this node alone.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
    /// A link attached to the node. It is data and is never opened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// A short text shown when pointing at the node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    /// A whole diagram that is drawn in the node, of any kind. The label is
    /// its heading; without one it has none. The shape does not count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagram: Option<Box<Embedded>>,
    /// The name of an icon that is shown with the label under it. The shape
    /// does not count then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// What stands around the icon.
    #[serde(default, skip_serializing_if = "is_default")]
    pub icon_form: IconForm,
    /// The height of the icon, 48 unless given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_size: Option<f64>,
    /// The name of a picture among `pictures`, shown like an icon. It may
    /// also be the whole file as `data:image/png;base64,…`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    /// The width of the picture. With one of width and height the other
    /// follows; without both it has its own size, up to 300.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture_width: Option<f64>,
    /// The height of the picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture_height: Option<f64>,
    /// With both a width and a height: whether the picture keeps its shape
    /// and is made to fit, and is not stretched.
    #[serde(default, skip_serializing_if = "is_false")]
    pub keep_ratio: bool,
    /// Where the label of a node with an icon or a picture stands.
    #[serde(default, skip_serializing_if = "is_default")]
    pub label_position: LabelPosition,
}

string_enum! {
    /// What stands around the icon of a node.
    #[derive(Default)]
    pub enum IconForm {
        /// Nothing.
        #[default]
        None = "none",
        /// A square.
        Square = "square",
        /// A square with rounded corners.
        Rounded = "rounded",
        /// A circle.
        Circle = "circle",
    }
}

string_enum! {
    /// Where the label of a node with an icon or a picture stands.
    #[derive(Default)]
    pub enum LabelPosition {
        /// Under it.
        #[default]
        Bottom = "bottom" | "b",
        /// Over it.
        Top = "top" | "t",
    }
}

string_enum! {
    /// How the line of an edge is drawn.
    #[derive(Default)]
    pub enum EdgeLine {
        /// A normal line.
        #[default]
        Solid = "solid" | "normal",
        /// A dotted line.
        Dotted = "dotted" | "dashed",
        /// A thick line.
        Thick = "thick",
        /// No line: the edge only shapes the layout.
        Invisible = "invisible",
    }
}

string_enum! {
    /// What is drawn at an end of an edge.
    pub enum ArrowHead {
        /// Nothing.
        None = "none",
        /// An arrowhead.
        Arrow = "arrow" | "point",
        /// A circle.
        Circle = "circle",
        /// A cross.
        Cross = "cross",
    }
}

fn arrow_default() -> ArrowHead {
    ArrowHead::Arrow
}

fn arrow_none() -> ArrowHead {
    ArrowHead::None
}

fn is_arrow(a: &ArrowHead) -> bool {
    *a == ArrowHead::Arrow
}

fn is_no_arrow(a: &ArrowHead) -> bool {
    *a == ArrowHead::None
}

fn one() -> u32 {
    1
}

fn is_one(v: &u32) -> bool {
    *v == 1
}

/// A connection between two flowchart nodes or subgraphs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Edge {
    /// A name for the edge, if it needs one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The node or subgraph the edge starts at.
    pub from: String,
    /// The node or subgraph the edge ends at.
    pub to: String,
    /// The text on the edge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Whether the label is Markdown.
    #[serde(default, skip_serializing_if = "is_false")]
    pub markdown: bool,
    /// How the line is drawn.
    #[serde(default, skip_serializing_if = "is_default")]
    pub line: EdgeLine,
    /// What is drawn at the start. Nothing by default.
    #[serde(default = "arrow_none", skip_serializing_if = "is_no_arrow")]
    pub arrow_start: ArrowHead,
    /// What is drawn at the end. An arrowhead by default.
    #[serde(default = "arrow_default", skip_serializing_if = "is_arrow")]
    pub arrow_end: ArrowHead,
    /// The least number of ranks the edge spans, from 1.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub length: u32,
    /// How this line bends. Without it the setting `curve` counts. Lines of
    /// block diagrams and on a grid keep their right angles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curve: Option<LineCurve>,
    /// Whether dashes move along the line, and how fast. Only an SVG moves;
    /// elsewhere the line is dashed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animation: Option<Motion>,
    /// Style of this edge alone.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
}

impl Edge {
    /// A plain arrow from one node to another.
    pub fn new(from: impl Into<String>, to: impl Into<String>) -> Self {
        Self {
            id: None,
            from: from.into(),
            to: to.into(),
            label: None,
            markdown: false,
            line: EdgeLine::Solid,
            arrow_start: ArrowHead::None,
            arrow_end: ArrowHead::Arrow,
            length: 1,
            curve: None,
            animation: None,
            style: Style::default(),
        }
    }
}

/// A frame around nodes and other subgraphs.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Subgraph {
    /// The name edges and other subgraphs use for it.
    pub id: String,
    /// The title. Without one the name is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Whether the title is Markdown.
    #[serde(default, skip_serializing_if = "is_false")]
    pub markdown: bool,
    /// The direction inside. It is followed if no edge leads from something
    /// in the subgraph to something outside; edges of the subgraph itself are
    /// no hindrance. Without one the direction around it goes on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<Direction>,
    /// The names of the nodes and subgraphs in it.
    #[serde(default)]
    pub members: Vec<String>,
    /// Names of classes whose style the subgraph takes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    /// Style of this subgraph alone.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
    /// A link (`http`, `https` or `mailto`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// A short text shown when pointing at the subgraph.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
}

/// A flowchart.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Flowchart {
    /// The direction of flow.
    #[serde(default, skip_serializing_if = "is_default")]
    pub direction: Direction,
    /// The nodes.
    #[serde(default)]
    pub nodes: Vec<Node>,
    /// The edges.
    #[serde(default)]
    pub edges: Vec<Edge>,
    /// The subgraphs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subgraphs: Vec<Subgraph>,
    /// Styles by class name. The class "default" applies to every node.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub classes: BTreeMap<String, Style>,
    /// Style of every edge.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub edge_style: Style,
}

// ---------------------------------------------------------------------------
// Sequence diagram
// ---------------------------------------------------------------------------

string_enum! {
    /// How a participant of a sequence diagram is drawn.
    #[derive(Default)]
    pub enum ParticipantKind {
        /// A box.
        #[default]
        Participant = "participant",
        /// A stick figure.
        Actor = "actor",
        /// A boundary symbol.
        Boundary = "boundary",
        /// A control symbol.
        Control = "control",
        /// An entity symbol.
        Entity = "entity",
        /// A database symbol.
        Database = "database",
        /// A stack of boxes.
        Collections = "collections" | "collection",
        /// A queue symbol.
        Queue = "queue",
    }
}

/// Someone or something that sends and receives messages.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Participant {
    /// The name messages use.
    pub id: String,
    /// The text shown. Without one the name is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// How it is drawn.
    #[serde(default, skip_serializing_if = "is_default")]
    pub kind: ParticipantKind,
    /// The name of an icon, which stands above the text in its box. Only a
    /// participant of the kind `participant` shows one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// The colour of its box or symbol.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Color>,
    /// The least width of its box.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    /// A link attached to it. It is data and is never opened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// Further links, each with its text. A picture cannot open a menu, so
    /// they are kept and not shown; a single one becomes the link of the
    /// participant if it has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub menu: Vec<MenuEntry>,
}

/// An entry of the menu of a participant.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MenuEntry {
    /// The text.
    pub label: String,
    /// Where it leads.
    pub link: String,
}

/// A frame around participants that belong together.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ParticipantBox {
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The fill.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Color>,
    /// The names of the participants in it. They must follow one another.
    pub participants: Vec<String>,
}

string_enum! {
    /// The line of a message.
    #[derive(Default)]
    pub enum MessageLine {
        /// A solid line.
        #[default]
        Solid = "solid",
        /// A dotted line, as for replies.
        Dotted = "dotted" | "dashed",
    }
}

string_enum! {
    /// The end of a message.
    #[derive(Default)]
    pub enum MessageHead {
        /// No arrowhead.
        None = "none",
        /// A filled arrowhead.
        #[default]
        Arrow = "arrow",
        /// An open arrowhead, as for messages that do not wait.
        Open = "open" | "async",
        /// A cross, as for messages that are lost.
        Cross = "cross",
        /// The upper half of a filled arrowhead.
        HalfTop = "half-top",
        /// The lower half of a filled arrowhead.
        HalfBottom = "half-bottom",
        /// The upper half of an open arrowhead.
        StickTop = "stick-top",
        /// The lower half of an open arrowhead.
        StickBottom = "stick-bottom",
    }
}

string_enum! {
    /// Where a note stands.
    pub enum NotePosition {
        /// Left of a participant.
        LeftOf = "left-of",
        /// Right of a participant.
        RightOf = "right-of",
        /// Over one participant or from one to another.
        Over = "over",
    }
}

string_enum! {
    /// The kinds of frames around messages.
    pub enum BlockKind {
        /// Messages that repeat.
        Loop = "loop",
        /// One of several courses; further sections are "else".
        Alt = "alt",
        /// Messages that may happen.
        Opt = "opt",
        /// Courses at the same time; further sections are "and".
        Par = "par",
        /// Messages that must not be interrupted; further sections are "option".
        Critical = "critical",
        /// Messages that may fail; further sections are what happens then.
        Try = "try",
        /// Messages that belong together.
        Section = "section",
        /// Messages that end the surrounding course.
        Break = "break",
        /// A coloured background.
        Rect = "rect",
    }
}

/// One part of a frame: a condition and what happens under it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Section {
    /// The condition or description.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    /// What happens.
    #[serde(default)]
    pub events: Vec<SeqEvent>,
}

/// Something that happens in a sequence diagram, from top to bottom.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum SeqEvent {
    /// A message from one participant to another, or to itself.
    Message {
        /// The sender.
        from: String,
        /// The receiver.
        to: String,
        /// The text.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        text: String,
        /// The line.
        #[serde(default, skip_serializing_if = "is_default")]
        line: MessageLine,
        /// The end at the receiver.
        #[serde(default, skip_serializing_if = "is_default")]
        head: MessageHead,
        /// Whether there is the same end at the sender too.
        #[serde(default, skip_serializing_if = "is_false")]
        both_ways: bool,
        /// Whether the end is drawn at the sender instead of the receiver.
        #[serde(default, skip_serializing_if = "is_false")]
        reversed: bool,
        /// Whether the message starts at a small circle on the lifeline.
        #[serde(default, skip_serializing_if = "is_false")]
        from_center: bool,
        /// Whether the message ends at a small circle on the lifeline.
        #[serde(default, skip_serializing_if = "is_false")]
        to_center: bool,
        /// Whether the receiver becomes active.
        #[serde(default, skip_serializing_if = "is_false")]
        activate: bool,
        /// Whether the sender stops being active.
        #[serde(default, skip_serializing_if = "is_false")]
        deactivate: bool,
    },
    /// A note.
    Note {
        /// Where it stands.
        position: NotePosition,
        /// One participant, or two for a note that spans from one to another.
        participants: Vec<String>,
        /// The text.
        text: String,
        /// Whether the text uses Markdown for bold and italic words.
        #[serde(default, skip_serializing_if = "is_default")]
        markdown: bool,
    },
    /// A participant becomes active.
    Activate {
        /// Who.
        participant: String,
    },
    /// A participant stops being active.
    Deactivate {
        /// Who.
        participant: String,
    },
    /// A participant comes into being with the next message to it.
    Create {
        /// Who.
        participant: String,
    },
    /// A participant ends with the next message to or from it.
    Destroy {
        /// Who.
        participant: String,
    },
    /// A frame around messages.
    Block {
        /// The kind of frame.
        kind: BlockKind,
        /// Its parts. Only "alt", "par", "critical" and "try" have more than one.
        sections: Vec<Section>,
        /// For "rect": the fill.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fill: Option<Color>,
    },
    /// Switches the numbering of messages on or off.
    Autonumber {
        /// Whether messages are numbered from here.
        #[serde(default = "yes")]
        on: bool,
        /// The number of the next message.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        start: Option<i64>,
        /// The difference from one number to the next.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<i64>,
    },
}

fn yes() -> bool {
    true
}

/// A sequence diagram.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sequence {
    /// The participants from left to right. Every participant an event names
    /// must be in this list; the Mermaid reader adds them as it meets them.
    #[serde(default)]
    pub participants: Vec<Participant>,
    /// Frames around participants.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub boxes: Vec<ParticipantBox>,
    /// What happens, from top to bottom.
    #[serde(default)]
    pub events: Vec<SeqEvent>,
}

// ---------------------------------------------------------------------------
// Entity relationship diagram
// ---------------------------------------------------------------------------

string_enum! {
    /// A key role of an attribute.
    pub enum AttributeKey {
        /// Primary key.
        Pk = "PK" | "pk",
        /// Foreign key.
        Fk = "FK" | "fk",
        /// Unique key.
        Uk = "UK" | "uk",
    }
}

/// A row of an entity.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Attribute {
    /// The data type.
    #[serde(rename = "type")]
    pub ty: String,
    /// The name.
    pub name: String,
    /// Key roles.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<AttributeKey>,
    /// A remark.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

/// A thing data is kept about.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Entity {
    /// The name relationships use.
    pub id: String,
    /// The text shown. Without one the name is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Whether the text uses Markdown for bold and italic words.
    #[serde(default, skip_serializing_if = "is_default")]
    pub markdown: bool,
    /// The rows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attributes: Vec<Attribute>,
    /// Names of classes whose style the entity takes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    /// Style of this entity alone.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
}

string_enum! {
    /// How many of one entity belong to one of the other.
    pub enum Cardinality {
        /// None or one.
        ZeroOrOne = "zero-or-one" | "one-or-zero",
        /// Exactly one.
        ExactlyOne = "exactly-one" | "only-one" | "one",
        /// Any number.
        ZeroOrMore = "zero-or-more" | "zero-or-many" | "many",
        /// At least one.
        OneOrMore = "one-or-more" | "one-or-many",
    }
}

/// A relationship between two entities.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Relationship {
    /// The first entity.
    pub from: String,
    /// The second entity.
    pub to: String,
    /// How many of the first entity belong to one of the second.
    pub from_cardinality: Cardinality,
    /// How many of the second entity belong to one of the first.
    pub to_cardinality: Cardinality,
    /// Whether the second cannot exist without the first (a solid line).
    #[serde(default = "yes")]
    pub identifying: bool,
    /// The text on the line.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
}

/// An entity relationship diagram.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Er {
    /// The direction of layout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<Direction>,
    /// The entities.
    #[serde(default)]
    pub entities: Vec<Entity>,
    /// The relationships.
    #[serde(default)]
    pub relationships: Vec<Relationship>,
    /// Frames around entities. Relationships may end at them, too.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subgraphs: Vec<Subgraph>,
    /// Styles by class name. The class "default" applies to every entity.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub classes: BTreeMap<String, Style>,
}

// ---------------------------------------------------------------------------
// Class diagram
// ---------------------------------------------------------------------------

string_enum! {
    /// Who may see a member of a class.
    pub enum Visibility {
        /// Everyone: `+`.
        Public = "public" | "+",
        /// The class alone: `-`.
        Private = "private" | "-",
        /// The class and those that inherit from it: `#`.
        Protected = "protected" | "#",
        /// The package: `~`.
        Package = "package" | "internal" | "~",
    }
}

impl Visibility {
    /// The sign written in front of a member.
    pub fn sign(self) -> char {
        match self {
            Self::Public => '+',
            Self::Private => '-',
            Self::Protected => '#',
            Self::Package => '~',
        }
    }

    /// Reads the sign.
    pub fn from_sign(c: char) -> Option<Self> {
        match c {
            '+' => Some(Self::Public),
            '-' => Some(Self::Private),
            '#' => Some(Self::Protected),
            '~' => Some(Self::Package),
            _ => None,
        }
    }
}

/// An attribute or a method of a class.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Member {
    /// The member as it is shown, without the sign for who may see it:
    /// `owner: String` or `deposit(amount: int)`. A text with parentheses is
    /// a method and stands in the lower part of the class.
    pub text: String,
    /// For a method: the type it gives back, shown after the parentheses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub returns: Option<String>,
    /// Who may see the member.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<Visibility>,
    /// Whether the member belongs to the class and not to its objects. It is
    /// shown underlined.
    #[serde(default, rename = "static", skip_serializing_if = "is_false")]
    pub is_static: bool,
    /// Whether the member has no body here. It is shown in italics.
    #[serde(default, rename = "abstract", skip_serializing_if = "is_false")]
    pub is_abstract: bool,
}

impl Member {
    /// Whether the member is a method.
    pub fn is_method(&self) -> bool {
        self.text.contains('(') && self.text.contains(')')
    }
}

/// A class, interface or other type.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Class {
    /// The name relations use.
    pub id: String,
    /// The text shown. Without one the name is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Type parameters, shown after the name in angle brackets: `T` gives
    /// `List<T>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generic: Option<String>,
    /// Words shown above the name in guillemets, such as `interface`,
    /// `abstract` or `enumeration`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub annotations: Vec<String>,
    /// Attributes and methods, in the order they are shown in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<Member>,
    /// Names of style classes whose style the class takes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub css_classes: Vec<String>,
    /// Style of this class alone.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
    /// A link. It is kept as data and is not written into pictures.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// A short text shown when pointing at the class.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
}

string_enum! {
    /// What is drawn where a relation meets a class.
    #[derive(Default)]
    pub enum RelationEnd {
        /// Nothing.
        #[default]
        None = "none",
        /// A hollow triangle: the class at this end is the more general one.
        Inheritance = "inheritance" | "extension" | "triangle",
        /// A filled diamond: the class at this end is made of the other.
        Composition = "composition",
        /// A hollow diamond: the class at this end holds the other.
        Aggregation = "aggregation",
        /// An open arrowhead: the class at this end is used or known.
        Arrow = "arrow" | "association" | "dependency",
        /// A circle: the class at this end offers an interface.
        Lollipop = "lollipop",
    }
}

string_enum! {
    /// How the line of a relation is drawn.
    #[derive(Default)]
    pub enum RelationLine {
        /// A full line.
        #[default]
        Solid = "solid",
        /// A dotted line, as for a dependency or a realization.
        Dotted = "dotted" | "dashed",
    }
}

/// A relation between two classes.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClassRelation {
    /// The first class. It is placed before the second.
    pub from: String,
    /// The second class.
    pub to: String,
    /// What is drawn at the first class.
    #[serde(default, skip_serializing_if = "is_default")]
    pub from_end: RelationEnd,
    /// What is drawn at the second class.
    #[serde(default, skip_serializing_if = "is_default")]
    pub to_end: RelationEnd,
    /// How the line is drawn.
    #[serde(default, skip_serializing_if = "is_default")]
    pub line: RelationLine,
    /// The text on the line.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    /// The text at the first class, such as how many: `1`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub from_label: String,
    /// The text at the second class, such as how many: `0..*`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub to_label: String,
}

/// A remark in a class diagram.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClassNote {
    /// The text.
    pub text: String,
    /// The class the note belongs to. Without one it stands alone.
    #[serde(default, rename = "for", skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

/// A frame around classes that belong together.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Namespace {
    /// The name.
    pub id: String,
    /// The text shown. Without one the name is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Names of the classes and namespaces inside.
    #[serde(default)]
    pub members: Vec<String>,
}

/// A class diagram.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClassDiagram {
    /// The direction of layout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<Direction>,
    /// The classes.
    #[serde(default)]
    pub classes: Vec<Class>,
    /// The relations.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relations: Vec<ClassRelation>,
    /// The notes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<ClassNote>,
    /// Frames around classes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub namespaces: Vec<Namespace>,
    /// Styles by name. In this kind of diagram the word "class" is taken, so
    /// what other kinds call `classes` is `css_classes` here. The name
    /// "default" applies to every class.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub css_classes: BTreeMap<String, Style>,
}

// ---------------------------------------------------------------------------
// State diagram
// ---------------------------------------------------------------------------

string_enum! {
    /// What a state is.
    #[derive(Default)]
    pub enum StateKind {
        /// A state with a name.
        #[default]
        State = "state",
        /// Where things begin: a filled dot.
        Start = "start",
        /// Where things end: a dot in a ring.
        End = "end",
        /// A decision between ways on: a diamond.
        Choice = "choice",
        /// One way in, several ways on at once: a bar.
        Fork = "fork",
        /// Several ways in, one way on: a bar.
        Join = "join",
        /// One of several parts of a state that run side by side.
        Region = "region",
    }
}

/// A state. With `members` it is a frame around other states.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct State {
    /// The name transitions use.
    pub id: String,
    /// The text shown. Without one the name is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// What the state is.
    #[serde(default, skip_serializing_if = "is_default")]
    pub kind: StateKind,
    /// Names of the states inside this one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<String>,
    /// The direction inside this state. It is followed if no transition leads
    /// from a state in it to one outside; transitions of the state itself are
    /// no hindrance. Without one the direction around it goes on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<Direction>,
    /// Names of classes whose style the state takes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    /// Style of this state alone.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
    /// A whole diagram that is drawn in the state, of any kind. The label is
    /// its heading; without one it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagram: Option<Box<Embedded>>,
}

/// A way from one state to another.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Transition {
    /// The state the transition leaves.
    pub from: String,
    /// The state the transition enters.
    pub to: String,
    /// The text on the arrow.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
}

string_enum! {
    /// The side of a state a note stands on.
    #[derive(Default)]
    pub enum NoteSide {
        /// Right of the state.
        #[default]
        RightOf = "right-of" | "right",
        /// Left of the state.
        LeftOf = "left-of" | "left",
    }
}

/// A remark beside a state.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StateNote {
    /// The text.
    pub text: String,
    /// The state the note belongs to.
    #[serde(rename = "for")]
    pub target: String,
    /// The side of the state the note stands on.
    #[serde(default, skip_serializing_if = "is_default")]
    pub position: NoteSide,
}

/// A state diagram.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StateDiagram {
    /// The direction of layout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<Direction>,
    /// The states.
    #[serde(default)]
    pub states: Vec<State>,
    /// The transitions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transitions: Vec<Transition>,
    /// The notes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<StateNote>,
    /// Styles by class name. The class "default" applies to every state.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub classes: BTreeMap<String, Style>,
}

// ---------------------------------------------------------------------------
// All kinds
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Pie chart
// ---------------------------------------------------------------------------

/// One slice of a pie chart.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Slice {
    /// The text in the legend.
    pub label: String,
    /// How much the slice stands for. Not negative.
    pub value: f64,
}

/// A pie chart.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Pie {
    /// Whether the legend shows the value of each slice after its text.
    #[serde(default, skip_serializing_if = "is_default")]
    pub show_data: bool,
    /// The slices, clockwise from the top.
    #[serde(default)]
    pub slices: Vec<Slice>,
}

// ---------------------------------------------------------------------------
// XY chart
// ---------------------------------------------------------------------------

string_enum! {
    /// How a series of values is drawn.
    pub enum SeriesType {
        /// A bar for each value.
        Bar = "bar",
        /// A line through the values.
        Line = "line",
    }
}

/// An axis of an XY chart.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct XyAxis {
    /// The text along the axis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The names of the places along the x-axis, one for each value of a
    /// series. Not for the y-axis.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<String>,
    /// Where the axis starts. Without it, the values decide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    /// Where the axis ends. Without it, the values decide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
}

/// A series of values in an XY chart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct XySeries {
    /// Bars or a line.
    #[serde(rename = "type")]
    pub kind: SeriesType,
    /// The name in the legend.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The values, one for each place along the x-axis.
    #[serde(default)]
    pub values: Vec<f64>,
    /// Texts at the points of a line, in the order of the values. An empty
    /// text shows nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
}

/// An XY chart: bars and lines over two axes.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct XyChart {
    /// Whether the bars lie: the x-axis runs down the left side and the
    /// values run to the right.
    #[serde(default, skip_serializing_if = "is_default")]
    pub horizontal: bool,
    /// The axis the series run along.
    #[serde(default, skip_serializing_if = "is_default")]
    pub x_axis: XyAxis,
    /// The axis of the values.
    #[serde(default, skip_serializing_if = "is_default")]
    pub y_axis: XyAxis,
    /// The series, drawn in this order.
    #[serde(default)]
    pub series: Vec<XySeries>,
}

// ---------------------------------------------------------------------------
// Quadrant chart
// ---------------------------------------------------------------------------

/// The texts at the two ends of an axis of a quadrant chart.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QuadrantAxis {
    /// The text at the low end: left for the x-axis, bottom for the y-axis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub low: Option<String>,
    /// The text at the high end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub high: Option<String>,
}

/// How the points of a class look.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PointClass {
    /// The radius of the point.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    /// Fill and line of the point.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
}

/// A point of a quadrant chart.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QuadrantPoint {
    /// The text under the point.
    pub label: String,
    /// How far to the right, from 0 to 1.
    pub x: f64,
    /// How far up, from 0 to 1.
    pub y: f64,
    /// The radius of the point.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    /// Fill and line of the point.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
    /// Names of classes whose look the point takes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
}

/// A quadrant chart: points on a square divided into four.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Quadrant {
    /// The texts along the bottom.
    #[serde(default, skip_serializing_if = "is_default")]
    pub x_axis: QuadrantAxis,
    /// The texts along the left side.
    #[serde(default, skip_serializing_if = "is_default")]
    pub y_axis: QuadrantAxis,
    /// The text of the quarter at the top right.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_right: Option<String>,
    /// The text of the quarter at the top left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_left: Option<String>,
    /// The text of the quarter at the bottom left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bottom_left: Option<String>,
    /// The text of the quarter at the bottom right.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bottom_right: Option<String>,
    /// The points.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<QuadrantPoint>,
    /// Looks that points take by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub classes: BTreeMap<String, PointClass>,
}

// ---------------------------------------------------------------------------
// Radar chart
// ---------------------------------------------------------------------------

string_enum! {
    /// The web behind a radar chart.
    #[derive(Default)]
    pub enum Graticule {
        /// Rings.
        #[default]
        Circle = "circle",
        /// Rings with a corner on each axis.
        Polygon = "polygon",
    }
}

/// One curve of a radar chart.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RadarSeries {
    /// The name in the legend.
    pub name: String,
    /// A value for each axis, in the order of the axes.
    pub values: Vec<f64>,
}

fn is_yes(b: &bool) -> bool {
    *b
}

/// A radar chart: curves around a centre, over axes that run outwards.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Radar {
    /// The names of the axes, clockwise from the top.
    #[serde(default)]
    pub axes: Vec<String>,
    /// The curves.
    #[serde(default)]
    pub series: Vec<RadarSeries>,
    /// The value at the centre. 0 if left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    /// The value at the rim. The largest value if left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    /// How many rings the web has. 5 if left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticks: Option<f64>,
    /// The form of the rings.
    #[serde(default, skip_serializing_if = "is_default")]
    pub graticule: Graticule,
    /// Whether the names of the curves are listed beside the chart.
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub show_legend: bool,
}

impl Radar {
    /// The value at the middle of the chart: `min` if it is given, else 0,
    /// or the lowest value if there are values below 0.
    pub fn floor(&self) -> f64 {
        self.min.unwrap_or_else(|| {
            self.series
                .iter()
                .flat_map(|s| &s.values)
                .copied()
                .filter(|v| v.is_finite())
                .fold(0.0, f64::min)
        })
    }

    /// The highest value of all curves, if there is one.
    pub fn highest(&self) -> Option<f64> {
        self.series
            .iter()
            .flat_map(|s| &s.values)
            .copied()
            .filter(|v| v.is_finite())
            .reduce(f64::max)
    }
}

impl Default for Radar {
    fn default() -> Self {
        Self {
            axes: Vec::new(),
            series: Vec::new(),
            min: None,
            max: None,
            ticks: None,
            graticule: Graticule::default(),
            show_legend: true,
        }
    }
}

// ---------------------------------------------------------------------------
// Packet diagram
// ---------------------------------------------------------------------------

/// A field of a packet: some bits with a name.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PacketField {
    /// What the bits hold.
    pub label: String,
    /// How many bits the field has. The fields follow one another.
    pub bits: u32,
}

/// A packet diagram: the fields of a packet, bit by bit.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Packet {
    /// The fields, from the first bit on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<PacketField>,
}

// ---------------------------------------------------------------------------
// Kanban board
// ---------------------------------------------------------------------------

string_enum! {
    /// How urgent a task of a kanban board is.
    pub enum Priority {
        /// Most urgent.
        VeryHigh = "very_high" | "Very High" | "very high",
        /// Urgent.
        High = "high" | "High",
        /// Not urgent.
        Low = "low" | "Low",
        /// Least urgent.
        VeryLow = "very_low" | "Very Low" | "very low",
    }
}

/// A task on a kanban board.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KanbanTask {
    /// A name for the task. It is not shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The text of the task.
    pub label: String,
    /// The number of the ticket.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticket: Option<String>,
    /// Who works on it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assigned: Option<String>,
    /// How urgent it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<Priority>,
}

/// A column of a kanban board.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KanbanColumn {
    /// A name for the column. It is not shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The heading of the column.
    pub label: String,
    /// The tasks, from the top down.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tasks: Vec<KanbanTask>,
}

/// A kanban board: columns of tasks.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Kanban {
    /// The columns, from left to right.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<KanbanColumn>,
}

// ---------------------------------------------------------------------------
// Treemap
// ---------------------------------------------------------------------------

/// A part of a treemap: a tile with a value, or a group of parts.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TreemapNode {
    /// The text of the part.
    pub label: String,
    /// The size of a tile. A group has none: its size is the sum of its parts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    /// The parts of a group.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<TreemapNode>,
    /// Names of classes whose look the part takes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
}

/// A treemap: tiles whose areas show their values, grouped inside one another.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Treemap {
    /// The parts at the top.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nodes: Vec<TreemapNode>,
    /// Looks that parts take by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub classes: BTreeMap<String, Style>,
}

// ---------------------------------------------------------------------------
// Mind map
// ---------------------------------------------------------------------------

string_enum! {
    /// The outline of a node of a mind map.
    #[derive(Default)]
    pub enum MindShape {
        /// A soft box with a line under it.
        #[default]
        Default = "default",
        /// A box.
        Square = "square" | "rect",
        /// A box with rounded corners.
        Rounded = "rounded",
        /// A circle.
        Circle = "circle",
        /// A burst with spikes.
        Bang = "bang",
        /// A cloud.
        Cloud = "cloud",
        /// A box with pointed ends.
        Hexagon = "hexagon",
    }
}

fn is_default_shape(s: &MindShape) -> bool {
    *s == MindShape::Default
}

/// A node of a mind map, with the nodes that branch off it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MindNode {
    /// A name for the node. It is not drawn; in the scene it names the group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The text of the node.
    pub label: String,
    /// The text is Markdown: `**bold**` and `*italic*`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub markdown: bool,
    /// The outline.
    #[serde(default, skip_serializing_if = "is_default_shape")]
    pub shape: MindShape,
    /// The name of an icon. It is kept but not drawn: Iteru has no icon fonts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Names of classes whose look the node takes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    /// The nodes that branch off this one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<MindNode>,
}

/// A mind map: one root with branches that branch again.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Mindmap {
    /// The node in the middle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<MindNode>,
    /// Looks that nodes take by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub classes: BTreeMap<String, Style>,
}

// ---------------------------------------------------------------------------
// Git graph
// ---------------------------------------------------------------------------

string_enum! {
    /// How a commit of a git graph is drawn.
    #[derive(Default)]
    pub enum CommitType {
        /// A dot.
        #[default]
        Normal = "normal" | "NORMAL",
        /// A dot with a cross: a commit that takes another one back.
        Reverse = "reverse" | "REVERSE",
        /// A square: a commit that stands out.
        Highlight = "highlight" | "HIGHLIGHT",
    }
}

/// One step in the history of a git graph, in the order they happen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum GitAction {
    /// A commit on the current branch.
    Commit {
        /// The name of the commit, shown under it. Iteru makes one up if
        /// there is none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        /// The message. It is kept but not drawn.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
        /// A tag, shown at the commit.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tag: Option<String>,
        /// How the commit is drawn.
        #[serde(default, rename = "type", skip_serializing_if = "is_default")]
        kind: CommitType,
    },
    /// A new branch that starts at the last commit of the current one, and
    /// becomes the current branch.
    Branch {
        /// The name of the branch.
        name: String,
        /// Where the branch stands among the others: smaller numbers first.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        order: Option<f64>,
    },
    /// Another branch becomes the current one.
    Checkout {
        /// The name of the branch.
        name: String,
    },
    /// The named branch is merged into the current one.
    Merge {
        /// The name of the branch that is merged in.
        name: String,
        /// The name of the merge commit.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        /// A tag, shown at the merge commit.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tag: Option<String>,
        /// How the merge commit is drawn.
        #[serde(default, rename = "type", skip_serializing_if = "is_default")]
        kind: CommitType,
    },
    /// A commit of another branch is repeated on the current one.
    CherryPick {
        /// The name of the commit that is repeated.
        commit: String,
        /// For a merge commit: which of its parents the change is taken
        /// against.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<String>,
        /// A tag in place of the one that names the repeated commit.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tag: Option<String>,
    },
}

/// A git graph: commits on branches, in the order they were made.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GitGraph {
    /// The way time runs: `LR` (the default), `TB` or `BT`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<Direction>,
    /// The steps.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<GitAction>,
}

// ---------------------------------------------------------------------------
// Requirement diagram
// ---------------------------------------------------------------------------

string_enum! {
    /// What a requirement is about.
    #[derive(Default)]
    pub enum RequirementType {
        /// A requirement of no special type.
        #[default]
        Requirement = "requirement",
        /// What the thing must do.
        Functional = "functional" | "functionalRequirement",
        /// How it meets something else.
        Interface = "interface" | "interfaceRequirement",
        /// How well it must do it.
        Performance = "performance" | "performanceRequirement",
        /// How it must be made.
        Physical = "physical" | "physicalRequirement",
        /// What limits the design.
        Design = "design-constraint" | "designConstraint",
    }
}

string_enum! {
    /// How bad it is if a requirement is not met.
    pub enum Risk {
        /// Not bad.
        Low = "low" | "Low",
        /// In between.
        Medium = "medium" | "Medium",
        /// Very bad.
        High = "high" | "High",
    }
}

string_enum! {
    /// How it is found out whether a requirement is met.
    pub enum VerifyMethod {
        /// By calculating or modelling.
        Analysis = "analysis" | "Analysis",
        /// By showing it at work.
        Demonstration = "demonstration" | "Demonstration",
        /// By looking at it.
        Inspection = "inspection" | "Inspection",
        /// By a test.
        Test = "test" | "Test",
    }
}

string_enum! {
    /// What one part of a requirement diagram is to another.
    pub enum RequirementLink {
        /// The first is made of the second, among others.
        Contains = "contains",
        /// The first repeats the second.
        Copies = "copies",
        /// The first follows from the second.
        Derives = "derives",
        /// The first does what the second asks for.
        Satisfies = "satisfies",
        /// The first shows that the second is met.
        Verifies = "verifies",
        /// The first says the second in more detail.
        Refines = "refines",
        /// The first is the reason for the second, or the other way round.
        Traces = "traces",
    }
}

/// A requirement.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Requirement {
    /// The name relations use; it is shown as the heading.
    pub id: String,
    /// What it is about.
    #[serde(default, rename = "type", skip_serializing_if = "is_default")]
    pub ty: RequirementType,
    /// Its number in a list of requirements, such as `1.2`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    /// What is required.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Whether the text and the name uses Markdown for bold and italic words.
    #[serde(default, skip_serializing_if = "is_default")]
    pub markdown: bool,
    /// How bad it is if it is not met.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk: Option<Risk>,
    /// How it is found out whether it is met.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verify_method: Option<VerifyMethod>,
    /// Names of classes whose style it takes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    /// Its own style.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
}

/// Something that requirements are about: a part, a document, a test.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RequirementElement {
    /// The name relations use; it is shown as the heading.
    pub id: String,
    /// Whether the text of its name and rows uses Markdown for bold and italic words.
    #[serde(default, skip_serializing_if = "is_default")]
    pub markdown: bool,
    /// What it is, in free words.
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub ty: Option<String>,
    /// Where it is described.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doc_ref: Option<String>,
    /// Names of classes whose style it takes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    /// Its own style.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
}

/// A relation between two requirements or elements.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RequirementRelation {
    /// The first.
    pub from: String,
    /// The second.
    pub to: String,
    /// What the first is to the second.
    #[serde(rename = "type")]
    pub ty: RequirementLink,
}

/// A requirement diagram.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Requirements {
    /// The direction of layout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<Direction>,
    /// The requirements.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requirements: Vec<Requirement>,
    /// The elements.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub elements: Vec<RequirementElement>,
    /// The relations.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relations: Vec<RequirementRelation>,
    /// Styles by class name. The class "default" applies to every box.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub classes: BTreeMap<String, Style>,
}

// ---------------------------------------------------------------------------
// C4 diagram
// ---------------------------------------------------------------------------

string_enum! {
    /// How near a C4 diagram looks.
    #[derive(Default)]
    pub enum C4Level {
        /// Systems and the people who use them.
        #[default]
        Context = "context" | "C4Context",
        /// The containers a system is made of.
        Container = "container" | "C4Container",
        /// The components a container is made of.
        Component = "component" | "C4Component",
        /// Steps in their order: the relations are numbered.
        Dynamic = "dynamic" | "C4Dynamic",
        /// What runs where.
        Deployment = "deployment" | "C4Deployment",
    }
}

string_enum! {
    /// What an element of a C4 diagram is.
    pub enum C4Type {
        /// A person.
        Person = "person",
        /// A software system.
        System = "system",
        /// Something that runs: an application, a store of data.
        Container = "container",
        /// A part of a container.
        Component = "component",
    }
}

string_enum! {
    /// The outline of an element of a C4 diagram.
    #[derive(Default)]
    pub enum C4Shape {
        /// A box.
        #[default]
        Box = "box",
        /// A cylinder: a store of data.
        Db = "db" | "database",
        /// A lying cylinder: a queue of messages.
        Queue = "queue",
        /// A box with round corners.
        Rounded = "rounded",
        /// A box with its corners cut off.
        Octagon = "octagon" | "eight-sided",
    }
}

string_enum! {
    /// Where the second end of a relation should stand.
    #[derive(Default)]
    pub enum C4Towards {
        /// Where the layout puts it, which is further on.
        #[default]
        Any = "any",
        /// Before the first one: above it where the diagram runs down.
        Back = "back" | "up",
        /// On the left of the first one.
        Left = "left",
        /// On the right of the first one.
        Right = "right",
    }
}

/// An element of a C4 diagram.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct C4Element {
    /// The name relations use.
    pub id: String,
    /// What it is.
    #[serde(rename = "type")]
    pub ty: C4Type,
    /// The outline.
    #[serde(default, skip_serializing_if = "is_default")]
    pub shape: C4Shape,
    /// Whether it lies outside of what the diagram is about.
    #[serde(default, skip_serializing_if = "is_false")]
    pub external: bool,
    /// The heading. Without one the name is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// What it is made with, shown in brackets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub technology: Option<String>,
    /// What it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The name of an icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// A link. It is data: Iteru never opens it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// Names of classes whose style it takes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    /// Its own style.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
    /// Whether it throws a shadow.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<bool>,
    /// What the legend says about it. With it the diagram has a legend.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legend: Option<String>,
    /// The name of the icon the legend shows, if it is another one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legend_icon: Option<String>,
}

/// A frame around elements and other frames: a boundary, or a node things
/// are deployed on.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct C4Boundary {
    /// The name relations and other boundaries use.
    pub id: String,
    /// The heading. Without one the name is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// What it is, shown in brackets, such as `System`.
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub ty: Option<String>,
    /// Whether it is a node that things are deployed on.
    #[serde(default, skip_serializing_if = "is_false")]
    pub deployment: bool,
    /// What it is for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The name of an icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// A link. It is data: Iteru never opens it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// The names of the elements and boundaries in it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<String>,
    /// Names of classes whose style it takes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    /// Its own style.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
    /// The outline: `box`, `rounded` or `octagon`.
    #[serde(default, skip_serializing_if = "is_default")]
    pub shape: C4Shape,
    /// Whether it throws a shadow.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<bool>,
    /// What the legend says about it. With it the diagram has a legend.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legend: Option<String>,
    /// The name of the icon the legend shows, if it is another one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legend_icon: Option<String>,
}

/// A relation between two elements or boundaries.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct C4Relation {
    /// Where it starts.
    pub from: String,
    /// Where it leads.
    pub to: String,
    /// What it is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// What it is made with, shown in brackets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub technology: Option<String>,
    /// More about it, in small letters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The name of an icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// A link. It is data: Iteru never opens it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// Whether it leads both ways.
    #[serde(default, skip_serializing_if = "is_false")]
    pub both_ways: bool,
    /// Where the second end should stand.
    #[serde(default, skip_serializing_if = "is_default")]
    pub towards: C4Towards,
    /// How far its texts are moved from their place: to the right and down.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<[f64; 2]>,
    /// Names of classes whose style it takes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    /// Its own style: `color` for the text, `stroke` for the line.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
    /// What the legend says about it. With it the diagram has a legend.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legend: Option<String>,
    /// The name of the icon the legend shows, if it is another one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legend_icon: Option<String>,
}

/// What the things of a C4 diagram that name a class have in common: a style,
/// and what else a tag can say.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct C4Class {
    /// The colour inside.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Color>,
    /// The line around.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<StrokeParts>,
    /// The text colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    /// The font size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    /// The font weight from 100 to 900; 600 and more is drawn bold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<u16>,
    /// Whether the text is italic.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    /// The opacity of fill and line, from 0 to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f64>,
    /// The outline of elements that are a `box` and of boundaries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<C4Shape>,
    /// Whether they throw a shadow.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<bool>,
    /// The name of the icon of those that have none of their own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// The technology of those that have none of their own; for a boundary,
    /// its type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub technology: Option<String>,
    /// What the legend says about them. With it the diagram has a legend.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legend: Option<String>,
    /// The name of the icon the legend shows, if it is another one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legend_icon: Option<String>,
}

impl C4Class {
    /// The part of it every kind of diagram knows.
    pub fn style(&self) -> Style {
        Style {
            fill: self.fill,
            stroke: self.stroke.clone(),
            color: self.color,
            size: self.size,
            weight: self.weight,
            italic: self.italic,
            opacity: self.opacity,
        }
    }

    /// Lays a style on top: what it sets wins.
    pub fn apply(&mut self, over: &Style) {
        let mut style = self.style();
        style.apply(over);
        let Style {
            fill,
            stroke,
            color,
            size,
            weight,
            italic,
            opacity,
        } = style;
        (self.fill, self.stroke, self.color) = (fill, stroke, color);
        (self.size, self.weight) = (size, weight);
        (self.italic, self.opacity) = (italic, opacity);
    }
}

/// A C4 diagram: software systems and what they are made of.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct C4 {
    /// How near the diagram looks.
    #[serde(default, skip_serializing_if = "is_default")]
    pub level: C4Level,
    /// The direction of layout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<Direction>,
    /// How many elements stand side by side in a row. With this number or
    /// the next one all things stand in rows in their order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<u32>,
    /// How many boundaries stand side by side in a row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boundary_columns: Option<u32>,
    /// The elements.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub elements: Vec<C4Element>,
    /// The boundaries.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub boundaries: Vec<C4Boundary>,
    /// The relations.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relations: Vec<C4Relation>,
    /// What things have in common, by class name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub classes: BTreeMap<String, C4Class>,
    /// Whether there is a legend. `true` explains every kind of element and
    /// every class that is used, `false` nothing. Without it the legend has
    /// what has a `legend` text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legend: Option<bool>,
    /// The heading of the legend, if it is another than `Legend`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legend_title: Option<String>,
}

// ---------------------------------------------------------------------------
// Block diagram
// ---------------------------------------------------------------------------

string_enum! {
    /// What an entry of a block diagram is.
    #[derive(Default)]
    pub enum BlockType {
        /// A block with a text.
        #[default]
        Block = "block",
        /// An empty place.
        Space = "space",
        /// A thick arrow with a text.
        Arrow = "arrow",
        /// A frame with blocks of its own.
        Group = "group",
    }
}

string_enum! {
    /// Where a block arrow points.
    pub enum BlockSide {
        /// To the right.
        Right = "right",
        /// To the left.
        Left = "left",
        /// Up.
        Up = "up",
        /// Down.
        Down = "down",
    }
}

/// An entry of a block diagram. The entries fill the columns row by row.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Block {
    /// The name edges use. Every block and arrow has one; a space has none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    /// What it is.
    #[serde(default, rename = "type", skip_serializing_if = "is_default")]
    pub ty: BlockType,
    /// The text. A block without one shows its name, a group shows nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Whether the label is Markdown.
    #[serde(default, skip_serializing_if = "is_false")]
    pub markdown: bool,
    /// The outline of a block.
    #[serde(default, skip_serializing_if = "is_default")]
    pub shape: NodeShape,
    /// How many columns it is wide. 1 by default.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub span: u32,
    /// Where an arrow points: one side or more.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arrows: Vec<BlockSide>,
    /// For a group: in how many columns its blocks stand. Without a number
    /// they stand in one row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<u32>,
    /// For a group: the blocks in it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<Block>,
    /// Names of classes whose style it takes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    /// Its own style.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
}

/// A block diagram: blocks in columns, where the author puts them.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Blocks {
    /// In how many columns the blocks stand. Without a number they stand in
    /// one row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<u32>,
    /// The blocks in their order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<Block>,
    /// The edges. Their length counts for nothing here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edges: Vec<Edge>,
    /// Styles by class name. The class "default" applies to every block.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub classes: BTreeMap<String, Style>,
    /// Style of every edge.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub edge_style: Style,
}

// ---------------------------------------------------------------------------
// Architecture diagram
// ---------------------------------------------------------------------------

string_enum! {
    /// A side of a service that an edge leaves from.
    pub enum ArchSide {
        /// The top.
        Top = "top" | "T",
        /// The bottom.
        Bottom = "bottom" | "B",
        /// The left side.
        Left = "left" | "L",
        /// The right side.
        Right = "right" | "R",
    }
}

string_enum! {
    /// What an alignment lines up.
    pub enum ArchAxis {
        /// Things side by side, from left to right.
        Row = "row",
        /// Things under one another, from top to bottom.
        Column = "column",
    }
}

/// A service of an architecture diagram: a picture with a text below.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ArchService {
    /// The name edges and groups use.
    pub id: String,
    /// The text below the picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The picture: `cloud`, `database`, `disk`, `internet` or `server`.
    /// Any other name is written in the box instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// A point of an architecture diagram where edges meet.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ArchJunction {
    /// The name edges and groups use.
    pub id: String,
}

/// A frame around services, junctions and other groups.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ArchGroup {
    /// The name other groups use.
    pub id: String,
    /// The text at the top.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The small picture beside the text, with the names of the services.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// The names of what is in it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<String>,
}

fn side_right() -> ArchSide {
    ArchSide::Right
}
fn side_left() -> ArchSide {
    ArchSide::Left
}

/// An edge of an architecture diagram. Its sides say where the things
/// stand: an edge from the right side of one to the left side of another
/// puts the other to the right.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ArchEdge {
    /// The service or junction it starts at.
    pub from: String,
    /// The service or junction it ends at.
    pub to: String,
    /// The side it leaves from. The right side by default.
    #[serde(default = "side_right")]
    pub from_side: ArchSide,
    /// The side it comes in at. The left side by default.
    #[serde(default = "side_left")]
    pub to_side: ArchSide,
    /// Whether it starts at the frame around `from` instead.
    #[serde(default, skip_serializing_if = "is_false")]
    pub from_group: bool,
    /// Whether it ends at the frame around `to` instead.
    #[serde(default, skip_serializing_if = "is_false")]
    pub to_group: bool,
    /// The text on it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// What is drawn at the start. Nothing by default.
    #[serde(default = "arrow_none", skip_serializing_if = "is_no_arrow")]
    pub arrow_start: ArrowHead,
    /// What is drawn at the end. An arrowhead by default.
    #[serde(default = "arrow_default", skip_serializing_if = "is_arrow")]
    pub arrow_end: ArrowHead,
}

/// Things that stand in one line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ArchAlign {
    /// Side by side or under one another.
    pub axis: ArchAxis,
    /// The names of the services, junctions and groups, in their order. All
    /// of them are in the same group.
    pub members: Vec<String>,
}

/// An architecture diagram: services with the ways between them.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Architecture {
    /// The services.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub services: Vec<ArchService>,
    /// The junctions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub junctions: Vec<ArchJunction>,
    /// The groups.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<ArchGroup>,
    /// The edges.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edges: Vec<ArchEdge>,
    /// What stands in one line.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub align: Vec<ArchAlign>,
}

// ---------------------------------------------------------------------------
// Tree view
// ---------------------------------------------------------------------------

/// A line of a tree view with what is below it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TreeEntry {
    /// The text, shown as it is. One that ends in `/` is a folder and bold.
    pub label: String,
    /// More about it, shown beside it in italics.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The small picture in front: `file`, `folder` or `none`. Other names
    /// are kept but not drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Names of classes whose style the line takes. `highlight` marks it
    /// also if it is not described.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    /// What is below it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<TreeEntry>,
}

/// A tree view: names below one another, joined by lines, as in a list of
/// files.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TreeView {
    /// The lines at the top, each with what is below it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nodes: Vec<TreeEntry>,
    /// Styles by class name. `fill` and `stroke` draw a box behind the line.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub classes: BTreeMap<String, Style>,
}

// ---------------------------------------------------------------------------
// Ishikawa diagram
// ---------------------------------------------------------------------------

/// A cause in an Ishikawa diagram with its own causes.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Cause {
    /// The text.
    pub label: String,
    /// What causes it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub causes: Vec<Cause>,
}

/// An Ishikawa diagram: a problem with its causes, as the bones of a fish.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Ishikawa {
    /// The problem, at the head.
    #[serde(default)]
    pub problem: String,
    /// The causes. The outermost are the bones.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub causes: Vec<Cause>,
}

// ---------------------------------------------------------------------------
// Venn diagram
// ---------------------------------------------------------------------------

/// A text in a set or in an overlap.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VennText {
    /// A name for it.
    pub id: String,
    /// The text. Without one the name is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Its own style.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
}

/// A set of a Venn diagram, drawn as a circle.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VennSet {
    /// The name unions use.
    pub id: String,
    /// The text. Without one the name is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// How large it is: the area of the circle. 10 by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    /// Texts in the part that belongs to this set alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub texts: Vec<VennText>,
    /// Its own style.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
}

/// What several sets have in common.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VennUnion {
    /// The names of the sets, at least two.
    pub sets: Vec<String>,
    /// The text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// How large the overlap of two sets is. A quarter of the smaller one by
    /// default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    /// More texts in it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub texts: Vec<VennText>,
    /// Its own style.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
}

/// A Venn diagram: sets as circles that overlap where they have something in
/// common.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Venn {
    /// The sets.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sets: Vec<VennSet>,
    /// What they have in common.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unions: Vec<VennUnion>,
}

// ---------------------------------------------------------------------------
// Cynefin diagram
// ---------------------------------------------------------------------------

string_enum! {
    /// A domain of the Cynefin framework.
    pub enum CynefinDomain {
        /// Cause and effect are only clear afterwards.
        Complex = "complex",
        /// Cause and effect can be found by analysis.
        Complicated = "complicated",
        /// Cause and effect are plain.
        Clear = "clear" | "simple" | "obvious",
        /// Cause and effect cannot be told.
        Chaotic = "chaotic",
        /// It is not known which of the others it is.
        Confusion = "confusion" | "disorder",
    }
}

/// A move from one domain to another.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CynefinMove {
    /// Where it starts.
    pub from: CynefinDomain,
    /// Where it leads.
    pub to: CynefinDomain,
    /// The text on it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// A Cynefin diagram: what is at hand, sorted by how well cause and effect
/// are known.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Cynefin {
    /// What is complex, at the top left.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub complex: Vec<String>,
    /// What is complicated, at the top right.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub complicated: Vec<String>,
    /// What is clear, at the bottom right.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clear: Vec<String>,
    /// What is chaotic, at the bottom left.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chaotic: Vec<String>,
    /// What is not sorted yet, in the middle.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub confusion: Vec<String>,
    /// Moves between the domains.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transitions: Vec<CynefinMove>,
}

// ---------------------------------------------------------------------------
// Event model
// ---------------------------------------------------------------------------

string_enum! {
    /// What a frame of an event model shows.
    pub enum FrameKind {
        /// A screen someone works with.
        Ui = "ui",
        /// Something that works on its own.
        Processor = "processor" | "pcr",
        /// A wish to change something.
        Command = "command" | "cmd",
        /// What can be looked up.
        ReadModel = "readmodel" | "rmo",
        /// Something that has happened.
        Event = "event" | "evt",
    }
}

/// A frame of an event model: one thing at one time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EventFrame {
    /// The number or name others refer to, for example `01`.
    pub id: String,
    /// What it is.
    #[serde(rename = "type")]
    pub kind: FrameKind,
    /// The text in the box.
    pub name: String,
    /// The part of the system it belongs to. Each has lanes of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
    /// Its data, shown below the name line by line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
    /// What the data is written in, for example `json`. Kept, not drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_type: Option<String>,
    /// The frames it follows from. Without any it follows from the last one
    /// before it that can be its cause.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub from: Vec<String>,
    /// Starts anew: this frame and later ones do not follow from earlier
    /// ones unless `from` says so.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reset: bool,
}

/// An event model: what happens in a system, from left to right in time.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EventModel {
    /// The frames in the order of time.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub frames: Vec<EventFrame>,
}

// ---------------------------------------------------------------------------
// Wardley map
// ---------------------------------------------------------------------------

string_enum! {
    /// What a thing on a Wardley map is.
    pub enum WardleyType {
        /// Something that is needed.
        Component = "component",
        /// Who the map is for, at the top.
        Anchor = "anchor",
    }
}

string_enum! {
    /// Where a component comes from.
    pub enum Sourcing {
        /// Made by oneself.
        Build = "build",
        /// Bought ready-made.
        Buy = "buy",
        /// Done by others.
        Outsource = "outsource",
        /// Taken from the market.
        Market = "market",
    }
}

string_enum! {
    /// What flows along a link.
    pub enum Flow {
        /// Nothing is said.
        None = "none",
        /// Towards the end.
        Forward = "forward",
        /// Towards the start.
        Back = "back",
        /// Both ways.
        Both = "both",
    }
}

impl Flow {
    /// Whether nothing is said.
    pub fn is_none(&self) -> bool {
        *self == Self::None
    }
}

string_enum! {
    /// What a force does to evolution.
    pub enum ForceType {
        /// Speeds it up.
        Accelerator = "accelerator",
        /// Slows it down.
        Deaccelerator = "deaccelerator" | "decelerator",
    }
}

/// A stage of evolution: a strip of the map from the one before it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WardleyStage {
    /// Its name, below the map.
    pub name: String,
    /// A second name under the first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Where it ends, from 0 to 1. Stages without one share the room evenly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<f64>,
}

/// A part of a pipeline. It stands at the height of its component.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PipelinePart {
    /// Its name.
    pub name: String,
    /// How far it has evolved, from 0 to 1.
    pub evolution: f64,
}

/// A point on the map.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WardleyPoint {
    /// How visible it is to the user, from 0 (bottom) to 1 (top).
    pub visibility: f64,
    /// How far it has evolved, from 0 (new, left) to 1 (a utility, right).
    pub evolution: f64,
}

/// A thing on a Wardley map.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WardleyComponent {
    /// Its name, also for links.
    pub name: String,
    /// What it is.
    #[serde(rename = "type", default = "WardleyComponent::plain")]
    pub kind: WardleyType,
    /// How visible it is to the user, from 0 (bottom) to 1 (top).
    pub visibility: f64,
    /// How far it has evolved, from 0 (new, left) to 1 (a utility, right).
    pub evolution: f64,
    /// Where the name stands, right and down from the point. Without one a
    /// free place is looked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_offset: Option<[f64; 2]>,
    /// Where it comes from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sourcing: Option<Sourcing>,
    /// Whether it resists change.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inertia: bool,
    /// How far it will evolve.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evolve_to: Option<f64>,
    /// Where it is heading, also up or down.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trend: Option<WardleyPoint>,
    /// The kinds of it there are side by side, in a box around them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pipeline: Vec<PipelinePart>,
}

impl WardleyComponent {
    fn plain() -> WardleyType {
        WardleyType::Component
    }
}

/// A link: one thing needs another.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WardleyLink {
    /// Who needs.
    pub from: String,
    /// What is needed.
    pub to: String,
    /// The text on it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// What flows along it.
    #[serde(default = "WardleyLink::still", skip_serializing_if = "Flow::is_none")]
    pub flow: Flow,
    /// Whether the line is dashed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dashed: bool,
}

impl WardleyLink {
    fn still() -> Flow {
        Flow::None
    }
}

/// A text on the map.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WardleyNote {
    /// The text.
    pub text: String,
    /// How visible it is to the user, from 0 (bottom) to 1 (top).
    pub visibility: f64,
    /// How far it has evolved, from 0 (new, left) to 1 (a utility, right).
    pub evolution: f64,
}

/// A numbered remark: the number stands on the map, the text in a list.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WardleyAnnotation {
    /// The number.
    pub number: u32,
    /// The text in the list.
    pub text: String,
    /// Where the number stands.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub at: Vec<WardleyPoint>,
}

/// Something that speeds evolution up or slows it down.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WardleyForce {
    /// What it does.
    #[serde(rename = "type")]
    pub kind: ForceType,
    /// The text.
    pub text: String,
    /// How visible it is to the user, from 0 (bottom) to 1 (top).
    pub visibility: f64,
    /// How far it has evolved, from 0 (new, left) to 1 (a utility, right).
    pub evolution: f64,
}

/// A Wardley map: what users need, by how visible it is to them and how far
/// it has evolved.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Wardley {
    /// The width of the map.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    /// The height of the map.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    /// The stages of evolution from left to right. Without any they are
    /// Genesis, Custom built, Product and Commodity.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stages: Vec<WardleyStage>,
    /// The things on the map.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<WardleyComponent>,
    /// What needs what.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<WardleyLink>,
    /// Texts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<WardleyNote>,
    /// Numbered remarks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub annotations: Vec<WardleyAnnotation>,
    /// Where the list of the remarks stands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotations_at: Option<WardleyPoint>,
    /// What drives or slows evolution.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forces: Vec<WardleyForce>,
}

// ---------------------------------------------------------------------------
// Railroad diagram
// ---------------------------------------------------------------------------

string_enum! {
    /// What a part of a railroad diagram is.
    pub enum TrackType {
        /// Characters that are written as they are.
        Terminal = "terminal",
        /// The name of a rule.
        Nonterminal = "nonterminal",
        /// Something said in words.
        Special = "special",
        /// One part after another.
        Sequence = "sequence",
        /// One of the parts.
        Choice = "choice",
        /// The parts or nothing.
        Optional = "optional",
        /// The parts several times.
        Repeat = "repeat",
        /// The parts in a frame with a text on it, such as `but not`.
        Group = "group",
    }
}

/// A part of a rule.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Track {
    /// What it is.
    #[serde(rename = "type")]
    pub kind: TrackType,
    /// The text of a terminal, a nonterminal, a special part or a group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The parts of the others. Where one is meant, several are a sequence.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<Track>,
    /// How often a repeat runs at least. 1 by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<u32>,
    /// How often a repeat runs at most. Any number by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<u32>,
}

/// A rule of a grammar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RailRule {
    /// Its name.
    pub name: String,
    /// What it stands for. Several parts are a sequence.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<Track>,
}

/// A railroad diagram: the rules of a grammar as tracks. Every way along
/// the track is something the rule allows.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Railroad {
    /// The rules, drawn below one another.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<RailRule>,
}

// ---------------------------------------------------------------------------
// Agent flow
// ---------------------------------------------------------------------------

string_enum! {
    /// What a step of an agent flow is.
    #[derive(Default)]
    pub enum AgentNodeType {
        /// Work a model does.
        #[default]
        Task = "task",
        /// Something that is called.
        Tool = "tool",
        /// What comes in from outside.
        Input = "input",
        /// A fork in the way.
        Decision = "decision",
        /// Something to look things up in.
        Refdoc = "refdoc",
        /// Something that changes the world.
        Action = "action",
        /// A service tools and actions use.
        Connector = "connector",
    }
}

/// A step of an agent flow.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AgentNode {
    /// The name edges and flows use for it.
    pub id: String,
    /// What it is. Each type has a shape of its own.
    #[serde(rename = "type", default, skip_serializing_if = "is_default")]
    pub kind: AgentNodeType,
    /// The text. Without one the name is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Whether the label is Markdown.
    #[serde(default, skip_serializing_if = "is_false")]
    pub markdown: bool,
    /// Another shape than the one of the type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<NodeShape>,
    /// What else there is to say about it, such as `model`, `instruction` or
    /// `params`. It is kept and not drawn; `description` is shown when
    /// pointing at the step.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub data: Map<String, Value>,
    /// Names of classes whose style it takes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    /// Its own style.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
}

/// A part of an agent flow: a frame around steps and other parts.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AgentPart {
    /// The name edges and other parts use for it.
    pub id: String,
    /// The title. Without one the name is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Whether the title is Markdown.
    #[serde(default, skip_serializing_if = "is_false")]
    pub markdown: bool,
    /// The names of the steps and parts in it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<String>,
    /// Draws the part as one box, without what is in it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub collapsed: bool,
    /// What else there is to say about it. It is kept and not drawn.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub data: Map<String, Value>,
    /// Names of classes whose style it takes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    /// Its own style.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
}

/// An agent flow: the steps of work that models and tools do.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AgentFlow {
    /// The direction of flow.
    #[serde(default, skip_serializing_if = "is_default")]
    pub direction: Direction,
    /// The steps.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nodes: Vec<AgentNode>,
    /// What follows what. A dotted line without an arrowhead is a look at
    /// something, a line that ends in a cross the way of a failure.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edges: Vec<Edge>,
    /// Parts of the flow in frames.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flows: Vec<AgentPart>,
    /// Styles by class name. The class "default" applies to every step.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub classes: BTreeMap<String, Style>,
    /// Style of every edge.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub edge_style: Style,
}

impl AgentFlow {
    /// The flow as a flowchart, with nothing folded.
    pub(crate) fn chart(&self) -> Flowchart {
        Flowchart {
            direction: self.direction,
            nodes: self
                .nodes
                .iter()
                .map(|n| Node {
                    id: n.id.clone(),
                    label: n.label.clone(),
                    markdown: n.markdown,
                    shape: n.shape.unwrap_or(match n.kind {
                        AgentNodeType::Task => NodeShape::Rounded,
                        AgentNodeType::Tool => NodeShape::Subroutine,
                        AgentNodeType::Input => NodeShape::LeanRight,
                        AgentNodeType::Decision => NodeShape::Diamond,
                        AgentNodeType::Refdoc => NodeShape::LinedDocument,
                        AgentNodeType::Action => NodeShape::Hexagon,
                        AgentNodeType::Connector => NodeShape::Stadium,
                    }),
                    classes: n.classes.clone(),
                    style: n.style.clone(),
                    link: None,
                    diagram: None,
                    tooltip: n
                        .data
                        .get("description")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    ..Node::default()
                })
                .collect(),
            edges: self.edges.clone(),
            subgraphs: self
                .flows
                .iter()
                .map(|f| Subgraph {
                    id: f.id.clone(),
                    label: f.label.clone(),
                    markdown: f.markdown,
                    members: f.members.clone(),
                    classes: f.classes.clone(),
                    style: f.style.clone(),
                    ..Subgraph::default()
                })
                .collect(),
            classes: self.classes.clone(),
            edge_style: self.edge_style.clone(),
        }
    }
}

// ---------------------------------------------------------------------------
// Data as a diagram
// ---------------------------------------------------------------------------

string_enum! {
    /// Whether what is in a part of the data is shown.
    pub enum DataView {
        /// Only how much is in it.
        Collapsed = "collapsed",
        /// Everything in it.
        Expanded = "expanded",
    }
}

/// How one part of the data is shown.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DataEntry {
    /// Which part: `jobs.build`, `regions[0]`, `["a key"]`, or `$` for all.
    pub path: String,
    /// Whether what is in it is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<DataView>,
    /// Names of classes whose style it takes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    /// Its own style, on top of its classes.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
}

/// Data drawn as cards: one for each list and object.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DataTree {
    /// The way from the outside in. Left to right unless given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<Direction>,
    /// The data itself.
    pub data: Data,
    /// How deep lists and objects are shown; deeper ones are collapsed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collapse_depth: Option<usize>,
    /// Views and styles of parts of the data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<DataEntry>,
    /// Styles by class name. The class "default" applies to every card.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub classes: BTreeMap<String, Style>,
}

// ---------------------------------------------------------------------------
// Use case diagram
// ---------------------------------------------------------------------------

string_enum! {
    /// How an actor is drawn.
    #[derive(Default)]
    pub enum ActorType {
        /// A stick figure.
        #[default]
        Normal = "normal",
        /// The outline of a figure.
        Hollow = "hollow",
        /// Head and shoulders.
        Awesome = "awesome",
    }
}

/// Who uses the system.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UseActor {
    /// The name relations use for it.
    pub id: String,
    /// The text. Without one the name is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Whether the label is Markdown.
    #[serde(default, skip_serializing_if = "is_false")]
    pub markdown: bool,
    /// How it is drawn.
    #[serde(rename = "type", default, skip_serializing_if = "is_default")]
    pub kind: ActorType,
    /// The name of a picture to draw instead of a figure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Whether it belongs to the business: a figure with a slash.
    #[serde(default, skip_serializing_if = "is_false")]
    pub business: bool,
    /// A word shown above the label between « and ».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stereotype: Option<String>,
    /// Names of classes whose style it takes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    /// Its own style, on top of its classes.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
}

string_enum! {
    /// The outline of a use case.
    #[derive(Default)]
    pub enum UseCaseShape {
        /// An ellipse.
        #[default]
        Ellipse = "ellipse",
        /// A box.
        Rect = "rect",
    }
}

/// What the system does for someone.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UseCaseItem {
    /// The name relations use for it.
    pub id: String,
    /// The text. Without one the name is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Whether the label is Markdown.
    #[serde(default, skip_serializing_if = "is_false")]
    pub markdown: bool,
    /// Its outline.
    #[serde(default, skip_serializing_if = "is_default")]
    pub shape: UseCaseShape,
    /// Whether it belongs to the business: an ellipse with a slash.
    #[serde(default, skip_serializing_if = "is_false")]
    pub business: bool,
    /// A word shown above the label between « and ».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stereotype: Option<String>,
    /// Names of classes whose style it takes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    /// Its own style, on top of its classes.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
}

string_enum! {
    /// How a boundary is drawn.
    #[derive(Default)]
    pub enum BoundaryType {
        /// A frame.
        #[default]
        Rect = "rect",
        /// A frame with a tab.
        Package = "package",
    }
}

/// A frame around a system.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Boundary {
    /// Its name.
    pub id: String,
    /// The text. Without one the name is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Whether the label is Markdown.
    #[serde(default, skip_serializing_if = "is_false")]
    pub markdown: bool,
    /// How it is drawn.
    #[serde(rename = "type", default, skip_serializing_if = "is_default")]
    pub kind: BoundaryType,
    /// The actors and use cases in it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<String>,
    /// Names of classes whose style it takes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    /// Its own style, on top of its classes.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
}

/// Data drawn as a table of paths and values.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UseCaseTable {
    /// The name relations use for it.
    pub id: String,
    /// The data: an object.
    pub data: Data,
    /// Names of classes whose style it takes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    /// Its own style, on top of its classes.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
}

/// A note that hangs on an actor or a use case.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UseCaseNote {
    /// What it hangs on.
    #[serde(rename = "for")]
    pub target: String,
    /// Its text.
    pub text: String,
    /// Whether the text is Markdown.
    #[serde(default, skip_serializing_if = "is_false")]
    pub markdown: bool,
}

string_enum! {
    /// The kinds of relations in a use case diagram.
    #[derive(Default)]
    pub enum UseRelationType {
        /// Someone takes part in something.
        #[default]
        Association = "association",
        /// The first use case always does the second too.
        Include = "include",
        /// The first use case may add to the second.
        Extend = "extend",
        /// The first is a special case of the second.
        Generalization = "generalization",
    }
}

/// A relation between two things.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UseRelation {
    /// A name for the relation, if it needs one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Where it starts.
    pub from: String,
    /// Where it ends.
    pub to: String,
    /// What it says.
    #[serde(rename = "type", default, skip_serializing_if = "is_default")]
    pub kind: UseRelationType,
    /// The text on an association.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Whether the label is Markdown.
    #[serde(default, skip_serializing_if = "is_false")]
    pub markdown: bool,
    /// What an association has at its start. Nothing by default.
    #[serde(default = "arrow_none", skip_serializing_if = "is_no_arrow")]
    pub arrow_start: ArrowHead,
    /// What an association has at its end. Nothing by default.
    #[serde(default = "arrow_none", skip_serializing_if = "is_no_arrow")]
    pub arrow_end: ArrowHead,
    /// The least number of ranks it spans, from 1.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub length: u32,
    /// Whether dashes move along the line, and how fast. Only an SVG moves;
    /// elsewhere the line is dashed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animation: Option<Motion>,
    /// Names of classes whose style it takes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    /// Its own style, on top of its classes.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
}

impl Default for UseRelation {
    fn default() -> Self {
        Self {
            animation: None,
            id: None,
            from: String::new(),
            to: String::new(),
            kind: UseRelationType::Association,
            label: None,
            markdown: false,
            arrow_start: ArrowHead::None,
            arrow_end: ArrowHead::None,
            length: 1,
            classes: Vec::new(),
            style: Style::default(),
        }
    }
}

/// A use case diagram.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UseCases {
    /// The direction of layout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<Direction>,
    /// Who uses the system.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actors: Vec<UseActor>,
    /// What it does for them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub usecases: Vec<UseCaseItem>,
    /// Frames around systems.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub boundaries: Vec<Boundary>,
    /// Data that belongs to it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tables: Vec<UseCaseTable>,
    /// The notes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<UseCaseNote>,
    /// The relations.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relations: Vec<UseRelation>,
    /// Styles by class name. The class "default" applies to everything.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub classes: BTreeMap<String, Style>,
}

// ---------------------------------------------------------------------------
// Sankey diagram
// ---------------------------------------------------------------------------

/// A flow of a sankey diagram.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SankeyLink {
    /// Where the flow comes from.
    pub source: String,
    /// Where it goes.
    pub target: String,
    /// How much flows.
    pub value: f64,
}

/// A sankey diagram: flows between things, as wide as they are large.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sankey {
    /// The flows. The things they join are drawn in the order they are
    /// first named.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<SankeyLink>,
}

// ---------------------------------------------------------------------------
// Timeline
// ---------------------------------------------------------------------------

/// A time of a timeline with what happened in it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TimelinePeriod {
    /// The name of the time, such as a year.
    pub label: String,
    /// What happened, one text for each event.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<String>,
}

/// Times of a timeline that belong together.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TimelineSection {
    /// The heading over the times. Without one, the times stand alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The times, in their order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub periods: Vec<TimelinePeriod>,
}

/// A timeline: times in a row, each with its events.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Timeline {
    /// `LR` puts the times side by side, `TB` one under the other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<Direction>,
    /// The sections, in their order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<TimelineSection>,
}

// ---------------------------------------------------------------------------
// User journey
// ---------------------------------------------------------------------------

/// A step of a user journey.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JourneyTask {
    /// What is done.
    pub label: String,
    /// How it feels, from 0 (bad) to 5 (good).
    pub score: f64,
    /// Who does it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actors: Vec<String>,
}

/// Steps of a user journey that belong together.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JourneySection {
    /// The heading over the steps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The steps, in their order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tasks: Vec<JourneyTask>,
}

/// A user journey: steps in a row, each with a score and the people who
/// take it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Journey {
    /// The sections, in their order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<JourneySection>,
}

// ---------------------------------------------------------------------------
// Gantt chart
// ---------------------------------------------------------------------------

string_enum! {
    /// A day of the week.
    pub enum Weekday {
        /// Sunday.
        Sunday = "sunday",
        /// Monday.
        Monday = "monday",
        /// Tuesday.
        Tuesday = "tuesday",
        /// Wednesday.
        Wednesday = "wednesday",
        /// Thursday.
        Thursday = "thursday",
        /// Friday.
        Friday = "friday",
        /// Saturday.
        Saturday = "saturday",
    }
}

impl Weekday {
    /// The number of the day, with 0 for Sunday.
    pub fn number(self) -> usize {
        match self {
            Self::Sunday => 0,
            Self::Monday => 1,
            Self::Tuesday => 2,
            Self::Wednesday => 3,
            Self::Thursday => 4,
            Self::Friday => 5,
            Self::Saturday => 6,
        }
    }
}

/// One task of a Gantt chart. It starts at `start`, or after the tasks named
/// in `after`, or where the task before it ends. It ends at `end`, or after
/// `duration`, or where the first of the tasks named in `until`
/// starts.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GanttTask {
    /// The text on the bar.
    pub label: String,
    /// The name other tasks use for this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// When the task starts: `2024-03-01` or `2024-03-01T14:30`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    /// Names of tasks this one starts after: when the last of them ends.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub after: Vec<String>,
    /// When the task ends, written like `start`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<String>,
    /// How long the task takes: a number and `ms`, `s`, `m`, `h`, `d`, `w`,
    /// `M` (months) or `y`, such as `3d`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<String>,
    /// Names of tasks this one ends before: when the first of them starts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub until: Vec<String>,
    /// The task is finished.
    #[serde(default, skip_serializing_if = "is_false")]
    pub done: bool,
    /// The task is being worked on.
    #[serde(default, skip_serializing_if = "is_false")]
    pub active: bool,
    /// The task is critical.
    #[serde(default, skip_serializing_if = "is_false")]
    pub crit: bool,
    /// The task is a point in time, drawn as a diamond.
    #[serde(default, skip_serializing_if = "is_false")]
    pub milestone: bool,
    /// The task is a line down the whole chart at its start, and takes no
    /// row.
    #[serde(default, skip_serializing_if = "is_false")]
    pub vert: bool,
    /// A link. It is kept as data; nothing follows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

/// A group of tasks under one heading.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GanttSection {
    /// The heading. Empty for tasks that stand before the first heading.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    /// The tasks.
    #[serde(default)]
    pub tasks: Vec<GanttTask>,
}

/// A Gantt chart.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Gantt {
    /// How the dates on the axis are written, in `%` letters such as
    /// `%Y-%m-%d`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis_format: Option<String>,
    /// How far the marks on the axis are apart: a number and `millisecond`,
    /// `second`, `minute`, `hour`, `day`, `week`, `month` or `year`, such as
    /// `1week`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tick_interval: Option<String>,
    /// The day that marks of whole weeks fall on. Without it they count
    /// from the day the chart starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub week_start: Option<Weekday>,
    /// The first of the two days of the weekend: `friday` or `saturday`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weekend: Option<Weekday>,
    /// Days that do not count towards a duration: `weekends`, days of the
    /// week and dates.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excludes: Vec<String>,
    /// Dates that count although `excludes` covers them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub includes: Vec<String>,
    /// Whether an end written as a date means the end of that day.
    #[serde(default, skip_serializing_if = "is_false")]
    pub inclusive_end_dates: bool,
    /// Whether the dates are written above the chart as well as below.
    #[serde(default, skip_serializing_if = "is_false")]
    pub top_axis: bool,
    /// Whether tasks of a section that do not overlap share a row.
    #[serde(default, skip_serializing_if = "is_false")]
    pub compact: bool,
    /// The day or moment to mark as today. Without it nothing is marked:
    /// Iteru does not ask the computer for the date.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub today: Option<String>,
    /// Whether the chart does not want a mark for today, as `todayMarker off`
    /// says in Mermaid. A program that knows the date then leaves `today` out.
    #[serde(default, skip_serializing_if = "is_false")]
    pub hide_today: bool,
    /// The sections with their tasks.
    #[serde(default)]
    pub sections: Vec<GanttSection>,
}

/// The content of a diagram, by kind.
#[derive(Debug, Clone, PartialEq)]
pub enum Diagram {
    /// A flowchart.
    Flowchart(Flowchart),
    /// A sequence diagram.
    Sequence(Sequence),
    /// An entity relationship diagram.
    Er(Er),
    /// A class diagram.
    Class(ClassDiagram),
    /// A state diagram.
    State(StateDiagram),
    /// A pie chart.
    Pie(Pie),
    /// A Gantt chart.
    Gantt(Gantt),
    /// An XY chart.
    XyChart(XyChart),
    /// A quadrant chart.
    Quadrant(Quadrant),
    /// A radar chart.
    Radar(Radar),
    /// A timeline.
    Timeline(Timeline),
    /// A user journey.
    Journey(Journey),
    /// A packet diagram.
    Packet(Packet),
    /// A kanban board.
    Kanban(Kanban),
    /// A treemap.
    Treemap(Treemap),
    /// A sankey diagram.
    Sankey(Sankey),
    /// A mind map.
    Mindmap(Mindmap),
    /// A git graph.
    GitGraph(GitGraph),
    /// A requirement diagram.
    Requirement(Requirements),
    /// A C4 diagram.
    C4(C4),
    /// A use case diagram.
    UseCase(UseCases),
    /// Data, from JSON or YAML, as cards.
    Data(DataTree),
    /// An agent flow.
    AgentFlow(AgentFlow),
    /// A flowchart in lanes: the outermost subgraphs lie side by side.
    Swimlane(Flowchart),
    /// A railroad diagram.
    Railroad(Railroad),
    /// A Wardley map.
    Wardley(Wardley),
    /// An event model.
    EventModel(EventModel),
    /// A Cynefin diagram.
    Cynefin(Cynefin),
    /// A Venn diagram.
    Venn(Venn),
    /// An Ishikawa diagram.
    Ishikawa(Ishikawa),
    /// A tree view.
    TreeView(TreeView),
    /// An architecture diagram.
    Architecture(Architecture),
    /// A block diagram.
    Blocks(Blocks),
}

/// The kinds of diagram as named in JSON.
pub const KINDS: &[&str] = &[
    "flowchart",
    "sequence",
    "er",
    "class",
    "state",
    "pie",
    "gantt",
    "xychart",
    "quadrant",
    "radar",
    "timeline",
    "journey",
    "packet",
    "kanban",
    "treemap",
    "sankey",
    "mindmap",
    "gitgraph",
    "requirement",
    "c4",
    "usecase",
    "data",
    "agentflow",
    "swimlane",
    "railroad",
    "wardley",
    "eventmodeling",
    "cynefin",
    "venn",
    "ishikawa",
    "treeview",
    "architecture",
    "block",
];

impl Diagram {
    /// The kind as named in JSON.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Flowchart(_) => "flowchart",
            Self::Sequence(_) => "sequence",
            Self::Er(_) => "er",
            Self::Class(_) => "class",
            Self::State(_) => "state",
            Self::Pie(_) => "pie",
            Self::Gantt(_) => "gantt",
            Self::XyChart(_) => "xychart",
            Self::Quadrant(_) => "quadrant",
            Self::Radar(_) => "radar",
            Self::Timeline(_) => "timeline",
            Self::Journey(_) => "journey",
            Self::Packet(_) => "packet",
            Self::Kanban(_) => "kanban",
            Self::Treemap(_) => "treemap",
            Self::Sankey(_) => "sankey",
            Self::Mindmap(_) => "mindmap",
            Self::GitGraph(_) => "gitgraph",
            Self::Requirement(_) => "requirement",
            Self::C4(_) => "c4",
            Self::UseCase(_) => "usecase",
            Self::Data(_) => "data",
            Self::AgentFlow(_) => "agentflow",
            Self::Swimlane(_) => "swimlane",
            Self::Railroad(_) => "railroad",
            Self::Wardley(_) => "wardley",
            Self::EventModel(_) => "eventmodeling",
            Self::Cynefin(_) => "cynefin",
            Self::Venn(_) => "venn",
            Self::Ishikawa(_) => "ishikawa",
            Self::TreeView(_) => "treeview",
            Self::Architecture(_) => "architecture",
            Self::Blocks(_) => "block",
        }
    }
}

/// A diagram with everything that belongs to it.
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    /// Title, description and settings.
    pub meta: Meta,
    /// The content.
    pub diagram: Diagram,
}

/// A diagram inside a node of another. In JSON it is written like a diagram
/// of its own.
#[derive(Debug, Clone, PartialEq)]
pub struct Embedded(pub Document);

impl Serialize for Embedded {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let wrong = serde::ser::Error::custom::<serde_json::Error>;
        let text = crate::json::written(&self.0).map_err(wrong)?;
        // Iteru wrote this text itself: it is as deep as the diagram, whose
        // depth is limited, and it may be deeper than the reader likes.
        let mut reader = serde_json::Deserializer::from_str(&text);
        reader.disable_recursion_limit();
        let data = crate::data::Data::deserialize(&mut reader).map_err(wrong)?;
        data.serialize(s)
    }
}

impl<'de> Deserialize<'de> for Embedded {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let data = crate::data::Data::deserialize(d)?;
        crate::json::document(data).map(Self).map_err(|e| {
            let said = match &e {
                crate::error::Error::Input(list) => list.first().map(|p| {
                    let at = if p.path.is_empty() {
                        String::new()
                    } else {
                        format!(" at {}", p.path)
                    };
                    let hint = p.hint.as_ref().map_or(String::new(), |h| format!("; {h}"));
                    format!("{}{at}{hint}", p.message)
                }),
                _ => None,
            };
            serde::de::Error::custom(format!(
                "in the diagram here: {}",
                said.unwrap_or_else(|| e.to_string())
            ))
        })
    }
}

impl JsonSchema for Embedded {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Embedded".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "description": "A diagram inside a node of another, written like a diagram of its own.",
            "$ref": "#",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_css_style() {
        let s = Style::from_css(
            "fill:#f9f,stroke:rgb(1, 2, 3),stroke-width:4px;color:white,stroke-dasharray: 5 5,font-weight:bold, bogus:1, behavior:url(x)",
        );
        assert_eq!(s.fill, Some(Color::rgb(255, 153, 255)));
        let st = s.stroke.unwrap();
        assert_eq!(st.paint, Some(Color::rgb(1, 2, 3)));
        assert_eq!(st.thickness, Some(4.0));
        assert_eq!(st.dash, Some(vec![5.0, 5.0]));
        assert_eq!(s.color, Some(Color::WHITE));
        assert_eq!(s.weight, Some(700));
    }

    #[test]
    fn enums_suggest() {
        let e = serde_json::from_str::<NodeShape>("\"diamnd\"")
            .unwrap_err()
            .to_string();
        assert!(e.contains("did you mean \"diamond\""), "{e}");
        assert_eq!(
            serde_json::from_str::<NodeShape>("\"decision\"").unwrap(),
            NodeShape::Diamond
        );
        assert_eq!(
            serde_json::to_string(&NodeShape::Diamond).unwrap(),
            "\"diamond\""
        );
    }
}
