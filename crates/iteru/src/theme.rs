//! Themes and settings.
//!
//! The names of themes, theme variables and settings are Mermaid's, because
//! that is what diagrams in the wild use. The default colours follow
//! Mermaid's themes (MIT licence, see `NOTICE`), so that a diagram looks
//! familiar.

use std::collections::HashMap;

use serde_json::{Map, Value};

use crate::geom::Color;
use crate::layout::{grid::Grid, layered};
use crate::limits::Deadline;

/// What only pie charts use. Sizes that are not set follow the font size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PieTheme {
    /// The lines between slices.
    pub stroke: Color,
    /// The width of the lines between slices.
    pub stroke_width: f64,
    /// The circle around the pie.
    pub outer_stroke: Color,
    /// The width of the circle around the pie.
    pub outer_stroke_width: f64,
    /// How solid the fill of a slice is, from 0 to 1.
    pub opacity: f64,
    /// The colour of the shares written on the slices.
    pub section_text: Option<Color>,
    /// The size of the shares written on the slices.
    pub section_size: Option<f64>,
    /// The colour of the legend.
    pub legend_text: Option<Color>,
    /// The size of the legend.
    pub legend_size: Option<f64>,
    /// The colour of the title.
    pub title_text: Option<Color>,
    /// The size of the title.
    pub title_size: Option<f64>,
}

impl Default for PieTheme {
    fn default() -> Self {
        Self {
            stroke: Color::BLACK,
            stroke_width: 2.0,
            outer_stroke: Color::BLACK,
            outer_stroke_width: 2.0,
            opacity: 0.7,
            section_text: None,
            section_size: None,
            legend_text: None,
            legend_size: None,
            title_text: None,
            title_size: None,
        }
    }
}

/// What only Gantt charts use.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GanttTheme {
    /// Behind the first, fifth, ... section.
    pub section: Color,
    /// Behind every second section.
    pub section_alt: Color,
    /// Behind the third, seventh, ... section.
    pub section2: Color,
    /// Days that do not count.
    pub exclude: Color,
    /// A task.
    pub task: Color,
    /// The border of a task.
    pub task_border: Color,
    /// Text on a task.
    pub task_text: Color,
    /// Text on a light task: one that is done or being worked on.
    pub task_text_dark: Color,
    /// Text beside a task.
    pub task_text_outside: Color,
    /// A task that is being worked on.
    pub active: Color,
    /// The border of a task that is being worked on.
    pub active_border: Color,
    /// A task that is done.
    pub done: Color,
    /// The border of a task that is done.
    pub done_border: Color,
    /// A critical task.
    pub crit: Color,
    /// The border of a critical task.
    pub crit_border: Color,
    /// The lines of the grid.
    pub grid: Color,
    /// The line that marks today.
    pub today: Color,
    /// A line down the chart.
    pub vert: Color,
}

impl Default for GanttTheme {
    fn default() -> Self {
        Self {
            section: Color::rgba(102, 102, 255, 125),
            section_alt: Color::WHITE,
            section2: c(0xfff400),
            exclude: c(0xeeeeee),
            task: c(0x8a90dd),
            task_border: c(0x534fbc),
            task_text: Color::WHITE,
            task_text_dark: Color::BLACK,
            task_text_outside: Color::BLACK,
            active: c(0xbfc7ff),
            active_border: c(0x534fbc),
            done: c(0xd3d3d3),
            done_border: c(0x808080),
            crit: c(0xff0000),
            crit_border: c(0xff8888),
            grid: c(0xd3d3d3),
            today: c(0xff0000),
            vert: c(0x000080),
        }
    }
}

/// The colours and the font size of a diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    /// Whether the theme is light on dark.
    pub dark: bool,
    /// Behind everything.
    pub background: Color,
    /// The font size of normal text.
    pub font_size: f64,
    /// Normal text outside boxes.
    pub text: Color,
    /// The fill of nodes.
    pub main_bkg: Color,
    /// The line around nodes.
    pub node_border: Color,
    /// Text in nodes.
    pub node_text: Color,
    /// Edges and arrowheads.
    pub line: Color,
    /// The fill of subgraphs.
    pub cluster_bkg: Color,
    /// The line around subgraphs.
    pub cluster_border: Color,
    /// The title of subgraphs and of the diagram.
    pub title: Color,
    /// Behind edge labels.
    pub edge_label_bkg: Color,
    /// A second fill, for parts that should stand apart.
    pub secondary: Color,
    /// A third fill.
    pub tertiary: Color,
    /// The fill of participants in sequence diagrams.
    pub actor_bkg: Color,
    /// The line around participants.
    pub actor_border: Color,
    /// Text in participants.
    pub actor_text: Color,
    /// Lifelines.
    pub actor_line: Color,
    /// Message arrows.
    pub signal: Color,
    /// Message text.
    pub signal_text: Color,
    /// The fill of the label of a loop or alternative.
    pub label_box_bkg: Color,
    /// The line around loops and alternatives.
    pub label_box_border: Color,
    /// Text in the label of a loop or alternative.
    pub label_text: Color,
    /// The condition text of loops and alternatives.
    pub loop_text: Color,
    /// The line around notes.
    pub note_border: Color,
    /// The fill of notes.
    pub note_bkg: Color,
    /// Text in notes.
    pub note_text: Color,
    /// The line around activations.
    pub activation_border: Color,
    /// The fill of activations.
    pub activation_bkg: Color,
    /// The number in a message number circle.
    pub sequence_number: Color,
    /// Rows of attributes in entities, odd.
    pub row_odd: Color,
    /// Rows of attributes in entities, even.
    pub row_even: Color,
    /// Fills for series, slices and sections, in turn.
    pub palette: Vec<Color>,
    /// What only pie charts use.
    pub pie: PieTheme,
    /// What only Gantt charts use.
    pub gantt: GanttTheme,
}

const fn c(v: u32) -> Color {
    Color::hex(v)
}

/// The names of the built-in themes.
pub const THEMES: &[&str] = &["default", "neutral", "dark", "forest", "base"];

impl Theme {
    /// The ground of texts on lines. The line must not show through, so it is
    /// mixed with the ground of the picture where it is not opaque.
    pub fn label_ground(&self) -> Color {
        let c = self.edge_label_bkg;
        if c.alpha() == 0.0 {
            return c;
        }
        self.background
            .with_alpha(1.0)
            .mix(c.with_alpha(1.0), c.alpha())
    }

    fn default_theme() -> Self {
        let border = Color::hsl(259.626, 0.598, 0.879);
        Self {
            dark: false,
            background: Color::WHITE,
            font_size: 16.0,
            text: c(0x333333),
            main_bkg: c(0xececff),
            node_border: c(0x9370db),
            node_text: c(0x333333),
            line: c(0x333333),
            cluster_bkg: c(0xffffde),
            cluster_border: c(0xaaaa33),
            title: c(0x333333),
            edge_label_bkg: Color::rgba(232, 232, 232, 204),
            secondary: c(0xffffde),
            tertiary: Color::hsl(80.0, 1.0, 0.965),
            actor_bkg: c(0xececff),
            actor_border: border,
            actor_text: Color::BLACK,
            actor_line: border,
            signal: c(0x333333),
            signal_text: c(0x333333),
            label_box_bkg: c(0xececff),
            label_box_border: border,
            label_text: Color::BLACK,
            loop_text: Color::BLACK,
            note_border: c(0xaaaa33),
            note_bkg: c(0xfff5ad),
            note_text: Color::BLACK,
            activation_border: c(0x666666),
            activation_bkg: c(0xf4f4f4),
            sequence_number: Color::WHITE,
            row_odd: Color::WHITE,
            row_even: c(0xf2f2f2),
            palette: palette_from(
                c(0xececff),
                c(0xffffde),
                Color::hsl(80.0, 1.0, 0.965),
                false,
            ),
            pie: PieTheme::default(),
            gantt: GanttTheme::default(),
        }
    }

    fn neutral() -> Self {
        let mut t = Self::default_theme();
        t.gantt = GanttTheme {
            section: c(0x999999),
            section2: c(0x666666),
            task: c(0x707070),
            task_border: c(0x333333),
            active: c(0xeeeeee),
            active_border: c(0x333333),
            crit: c(0x333333),
            crit_border: c(0x000000),
            today: c(0x333333),
            vert: c(0x333333),
            // Darker than the band of a section, which is grey here too.
            exclude: c(0xcccccc),
            ..GanttTheme::default()
        };
        t.main_bkg = c(0xeeeeee);
        t.node_border = c(0x999999);
        t.line = c(0x666666);
        t.cluster_bkg = c(0xf8f8f8);
        t.cluster_border = c(0x707070);
        t.edge_label_bkg = Color::WHITE;
        t.secondary = c(0xf4f4f4);
        t.tertiary = c(0xfafafa);
        t.actor_bkg = c(0xeeeeee);
        t.actor_border = c(0x999999);
        t.actor_text = c(0x333333);
        t.actor_line = c(0x666666);
        t.label_box_bkg = c(0xeeeeee);
        t.label_box_border = c(0x999999);
        t.label_text = c(0x333333);
        t.loop_text = c(0x333333);
        t.note_border = c(0x999999);
        t.note_bkg = c(0x666666);
        t.note_text = Color::WHITE;
        t.activation_border = c(0x666666);
        t.activation_bkg = c(0xf4f4f4);
        t.row_even = c(0xf4f4f4);
        t.palette = vec![
            c(0x555555),
            c(0xf4f4f4),
            c(0x555555),
            c(0xbbbbbb),
            c(0x777777),
            c(0x999999),
            c(0xdddddd),
            c(0xffffff),
            c(0xdddddd),
            c(0xbbbbbb),
            c(0x999999),
            c(0x777777),
        ];
        t
    }

    fn dark() -> Self {
        let mut t = Self::default_theme();
        t.dark = true;
        t.gantt = GanttTheme {
            section: Color::rgba(255, 255, 255, 77),
            section_alt: c(0x333333),
            section2: c(0xeae8d9),
            exclude: c(0x555555),
            task: c(0x5c6bc0),
            task_border: c(0xb0b8e8),
            task_text: Color::WHITE,
            task_text_dark: Color::BLACK,
            task_text_outside: c(0xcccccc),
            active: c(0x81b1db),
            active_border: c(0xffffff),
            done: c(0xd3d3d3),
            done_border: c(0x808080),
            crit: c(0xe83737),
            crit_border: c(0xff8888),
            grid: c(0x777777),
            today: c(0xdb5757),
            vert: c(0xcccccc),
        };
        t.background = c(0x333333);
        t.text = c(0xcccccc);
        t.main_bkg = c(0x1f2020);
        t.node_border = c(0xcccccc);
        t.node_text = c(0xcccccc);
        t.line = c(0xd3d3d3);
        t.cluster_bkg = c(0x1f2020).lighten(16.0);
        t.cluster_border = Color::rgba(255, 255, 255, 64);
        t.title = c(0xf9fffe);
        t.edge_label_bkg = c(0x585858);
        t.secondary = c(0x1f2020).lighten(16.0);
        t.tertiary = c(0x1f2020).adjust(-160.0, 0.0, 0.0);
        t.actor_bkg = c(0x1f2020);
        t.actor_border = c(0xcccccc);
        t.actor_text = c(0xd3d3d3);
        t.actor_line = c(0xcccccc);
        t.signal = c(0xd3d3d3);
        t.signal_text = c(0xd3d3d3);
        t.label_box_bkg = c(0x1f2020);
        t.label_box_border = c(0xcccccc);
        t.label_text = c(0xd3d3d3);
        t.loop_text = c(0xd3d3d3);
        t.note_border = c(0x1f2020).lighten(16.0);
        t.note_bkg = c(0xfff5ad);
        t.note_text = c(0x1f2020);
        t.activation_border = c(0xcccccc);
        t.activation_bkg = c(0x1f2020).lighten(16.0);
        t.sequence_number = Color::BLACK;
        t.row_odd = c(0x1f2020).lighten(4.0);
        t.row_even = c(0x1f2020).lighten(12.0);
        // Fills that can be told apart on a dark background and still
        // carry light text.
        t.palette = [
            0x3b5b92, 0x8a5a2b, 0x2e7d5b, 0x8e3b6e, 0x5e4b9a, 0x1f7a85, 0x857520, 0x56626b,
            0x9a3f3f, 0x3f7fae, 0x5f8030, 0xb0708f,
        ]
        .into_iter()
        .map(c)
        .collect();
        t
    }

    fn forest() -> Self {
        let mut t = Self::default_theme();
        t.gantt = GanttTheme {
            section: c(0x6eaa49),
            section2: c(0x6eaa49),
            task: c(0x487e3a),
            task_border: c(0x13540c),
            active: c(0xcde498),
            active_border: c(0x13540c),
            vert: c(0x13540c),
            ..GanttTheme::default()
        };
        t.main_bkg = c(0xcde498);
        t.node_border = c(0x13540c);
        t.line = Color::BLACK;
        t.cluster_bkg = c(0xcdffb2);
        t.cluster_border = c(0x6eaa49);
        t.edge_label_bkg = c(0xe8e8e8);
        t.secondary = c(0xcdffb2);
        t.tertiary = c(0xcde498).lighten(10.0);
        t.actor_bkg = c(0xcde498);
        t.actor_border = c(0xcde498).darken(20.0);
        t.actor_line = c(0xcde498).darken(20.0);
        t.label_box_bkg = c(0xcde498);
        t.label_box_border = c(0x326932);
        t.note_border = c(0x6eaa49);
        t.activation_bkg = c(0xf4f4f4);
        t.palette = palette_from(
            c(0xcde498),
            c(0xcdffb2),
            c(0xcde498).adjust(-40.0, 0.0, 5.0),
            false,
        );
        t
    }

    /// The theme Mermaid calls "base": everything follows from a few colours.
    fn base(vars: &Map<String, Value>) -> Self {
        let get = |name: &str| {
            vars.get(name)
                .and_then(Value::as_str)
                .and_then(Color::parse)
        };
        let dark = vars
            .get("darkMode")
            .is_some_and(|v| v.as_bool() == Some(true) || v.as_str() == Some("true"));
        let background = get("background").unwrap_or(if dark { c(0x333333) } else { c(0xf4f4f4) });
        let primary = get("primaryColor").unwrap_or(if dark { c(0x1f2020) } else { c(0xfff4dd) });
        let border_of = |col: Color| col.adjust(0.0, -40.0, if dark { 10.0 } else { -10.0 });
        let text_of = |col: Color| {
            if col.is_dark() {
                c(0xeeeeee)
            } else {
                c(0x333333)
            }
        };
        let primary_text = get("primaryTextColor").unwrap_or_else(|| text_of(primary));
        let primary_border = get("primaryBorderColor").unwrap_or_else(|| border_of(primary));
        let secondary = get("secondaryColor").unwrap_or_else(|| primary.adjust(-120.0, 0.0, 0.0));
        let tertiary = get("tertiaryColor").unwrap_or_else(|| primary.adjust(180.0, 0.0, 5.0));
        let tertiary_border = get("tertiaryBorderColor").unwrap_or_else(|| border_of(tertiary));
        let tertiary_text = get("tertiaryTextColor").unwrap_or_else(|| text_of(tertiary));
        let line = get("lineColor").unwrap_or_else(|| background.invert());
        let text = get("textColor").unwrap_or(primary_text);
        let note_bkg = get("noteBkgColor").unwrap_or(c(0xfff5ad));
        Self {
            dark,
            // The page behind the diagram: white unless the diagram is dark
            // or names a colour.
            background: if dark || vars.contains_key("background") {
                background
            } else {
                Color::WHITE
            },
            font_size: 16.0,
            text,
            main_bkg: primary,
            node_border: primary_border,
            node_text: primary_text,
            line,
            cluster_bkg: tertiary,
            cluster_border: tertiary_border,
            title: tertiary_text,
            edge_label_bkg: if dark {
                secondary.darken(30.0)
            } else {
                secondary
            },
            secondary,
            tertiary,
            actor_bkg: primary,
            actor_border: primary_border,
            actor_text: primary_text,
            actor_line: primary_border,
            signal: text,
            signal_text: text,
            label_box_bkg: primary,
            label_box_border: primary_border,
            label_text: primary_text,
            loop_text: primary_text,
            note_border: border_of(note_bkg),
            note_bkg,
            note_text: c(0x333333),
            activation_border: border_of(secondary),
            activation_bkg: secondary,
            sequence_number: text_of(line),
            row_odd: if dark {
                primary.lighten(4.0)
            } else {
                Color::WHITE
            },
            row_even: if dark {
                primary.lighten(10.0)
            } else {
                c(0xf2f2f2)
            },
            palette: palette_from(primary, secondary, tertiary, dark),
            pie: PieTheme::default(),
            gantt: GanttTheme {
                section: tertiary,
                section_alt: if dark { background } else { Color::WHITE },
                section2: secondary,
                exclude: if dark { c(0x555555) } else { c(0xeeeeee) },
                task: primary,
                task_border: primary_border,
                task_text: primary_text,
                task_text_dark: text_of(secondary),
                task_text_outside: text,
                active: secondary,
                active_border: primary_border,
                done: if dark { c(0x777777) } else { c(0xd3d3d3) },
                done_border: c(0x808080),
                crit: c(0xff0000),
                crit_border: c(0xff8888),
                grid: if dark { c(0x777777) } else { c(0xd3d3d3) },
                today: c(0xff0000),
                vert: line,
            },
        }
    }

    /// The colour of the series `i` of a chart: strong colours that can be
    /// told apart as thin lines too, lighter ones on a dark background.
    pub fn series_colour(&self, i: usize) -> Color {
        const LIGHT: [u32; 10] = [
            0x3b6fd4, 0xe8743b, 0x19a979, 0xd14b8f, 0x945ecf, 0x13a4b4, 0xd9a013, 0x6c8893,
            0xe05252, 0x2f4f8f,
        ];
        const DARK: [u32; 10] = [
            0x6ea8fe, 0xffa366, 0x4fd1a5, 0xf27fb5, 0xb794f4, 0x4fd1e0, 0xffd166, 0xa0b3bd,
            0xff8a8a, 0x8fb8de,
        ];
        c(if self.dark { DARK } else { LIGHT }[i % 10])
    }

    /// The theme with a name, changed by theme variables. An unknown name
    /// gives the default theme.
    pub fn resolve(name: &str, vars: &Map<String, Value>) -> Self {
        let mut t = match name {
            "neutral" => Self::neutral(),
            "dark" => Self::dark(),
            "forest" => Self::forest(),
            "base" => Self::base(vars),
            _ => Self::default_theme(),
        };
        // The few colours that others follow from come first, so that a
        // variable for one part wins over them whatever the order of names.
        const GENERAL: &[&str] = &[
            "background",
            "primaryColor",
            "primaryTextColor",
            "primaryBorderColor",
            "secondaryColor",
            "tertiaryColor",
            "lineColor",
            "textColor",
        ];
        for general in [true, false] {
            for (k, v) in vars {
                if GENERAL.contains(&k.as_str()) != general {
                    continue;
                }
                let text = match v {
                    Value::String(s) => s.clone(),
                    Value::Number(n) => n.to_string(),
                    _ => continue,
                };
                t.set(k, &text);
            }
        }
        t
    }

    /// Sets one theme variable by Mermaid's name for it. Unknown names and
    /// values that are not colours are ignored.
    pub fn set(&mut self, name: &str, value: &str) {
        if name == "fontSize" {
            if let Some(v) = parse_px(value) {
                self.font_size = v.clamp(4.0, 96.0);
            }
            return;
        }
        // Sizes and widths of a pie chart are numbers, not colours.
        let number = |min: f64, max: f64| parse_px(value).map(|v| v.clamp(min, max));
        match name {
            "pieStrokeWidth" => {
                if let Some(v) = number(0.0, 20.0) {
                    self.pie.stroke_width = v;
                }
                return;
            }
            "pieOuterStrokeWidth" => {
                if let Some(v) = number(0.0, 20.0) {
                    self.pie.outer_stroke_width = v;
                }
                return;
            }
            "pieOpacity" => {
                if let Some(v) = number(0.0, 1.0) {
                    self.pie.opacity = v;
                }
                return;
            }
            "pieSectionTextSize" => {
                self.pie.section_size = number(4.0, 96.0).or(self.pie.section_size);
                return;
            }
            "pieLegendTextSize" => {
                self.pie.legend_size = number(4.0, 96.0).or(self.pie.legend_size);
                return;
            }
            "pieTitleTextSize" => {
                self.pie.title_size = number(4.0, 96.0).or(self.pie.title_size);
                return;
            }
            _ => {}
        }
        let Some(col) = Color::parse(value) else {
            return;
        };
        match name {
            "sectionBkgColor" => self.gantt.section = col,
            "altSectionBkgColor" => self.gantt.section_alt = col,
            "sectionBkgColor2" => self.gantt.section2 = col,
            "excludeBkgColor" => self.gantt.exclude = col,
            "taskBkgColor" => self.gantt.task = col,
            "taskBorderColor" => self.gantt.task_border = col,
            "taskTextColor" | "taskTextLightColor" => self.gantt.task_text = col,
            "taskTextDarkColor" => self.gantt.task_text_dark = col,
            "taskTextOutsideColor" => self.gantt.task_text_outside = col,
            "activeTaskBkgColor" => self.gantt.active = col,
            "activeTaskBorderColor" => self.gantt.active_border = col,
            "doneTaskBkgColor" => self.gantt.done = col,
            "doneTaskBorderColor" => self.gantt.done_border = col,
            "critBkgColor" => self.gantt.crit = col,
            "critBorderColor" => self.gantt.crit_border = col,
            "gridColor" => self.gantt.grid = col,
            "todayLineColor" => self.gantt.today = col,
            "vertLineColor" => self.gantt.vert = col,
            "pieStrokeColor" => self.pie.stroke = col,
            "pieOuterStrokeColor" => self.pie.outer_stroke = col,
            "pieSectionTextColor" => self.pie.section_text = Some(col),
            "pieLegendTextColor" => self.pie.legend_text = Some(col),
            "pieTitleTextColor" => self.pie.title_text = Some(col),
            "background" => self.background = col,
            "textColor" => {
                self.text = col;
                self.signal_text = col;
            }
            "primaryColor" | "mainBkg" => {
                self.main_bkg = col;
                if name == "primaryColor" {
                    self.actor_bkg = col;
                    self.label_box_bkg = col;
                }
            }
            "primaryTextColor" | "nodeTextColor" => {
                self.node_text = col;
                if name == "primaryTextColor" {
                    self.actor_text = col;
                    self.label_text = col;
                    self.loop_text = col;
                }
            }
            "primaryBorderColor" | "nodeBorder" => {
                self.node_border = col;
                if name == "primaryBorderColor" {
                    self.actor_border = col;
                    self.label_box_border = col;
                }
            }
            "lineColor" => {
                self.line = col;
                self.signal = col;
            }
            "defaultLinkColor" => self.line = col,
            "secondaryColor" => self.secondary = col,
            "tertiaryColor" => self.tertiary = col,
            "clusterBkg" => self.cluster_bkg = col,
            "clusterBorder" => self.cluster_border = col,
            "titleColor" => self.title = col,
            "edgeLabelBackground" => self.edge_label_bkg = col,
            "actorBkg" => self.actor_bkg = col,
            "actorBorder" => self.actor_border = col,
            "actorTextColor" => self.actor_text = col,
            "actorLineColor" => self.actor_line = col,
            "signalColor" => self.signal = col,
            "signalTextColor" => self.signal_text = col,
            "labelBoxBkgColor" => self.label_box_bkg = col,
            "labelBoxBorderColor" => self.label_box_border = col,
            "labelTextColor" => self.label_text = col,
            "loopTextColor" => self.loop_text = col,
            "noteBorderColor" => self.note_border = col,
            "noteBkgColor" => self.note_bkg = col,
            "noteTextColor" => self.note_text = col,
            "activationBorderColor" => self.activation_border = col,
            "activationBkgColor" => self.activation_bkg = col,
            "sequenceNumberColor" => self.sequence_number = col,
            "attributeBackgroundColorOdd" => self.row_odd = col,
            "attributeBackgroundColorEven" => self.row_even = col,
            _ => {
                // pie1..pie12, cScale0..cScale11 and the like set the palette.
                for prefix in ["pie", "cScale", "git", "fillType"] {
                    if let Some(i) = name
                        .strip_prefix(prefix)
                        .and_then(|n| n.parse::<usize>().ok())
                    {
                        let i = if prefix == "pie" {
                            i.wrapping_sub(1)
                        } else {
                            i
                        };
                        if i < 32 {
                            while self.palette.len() <= i {
                                let next = self.palette[self.palette.len() % 12];
                                self.palette.push(next);
                            }
                            self.palette[i] = col;
                        }
                    }
                }
            }
        }
    }
}

/// Twelve fills made from three colours by turning the hue and stepping
/// the lightness, so that neighbours in a chart can be told apart.
fn palette_from(primary: Color, secondary: Color, tertiary: Color, dark: bool) -> Vec<Color> {
    let l = if dark { 10.0 } else { -10.0 };
    vec![
        primary,
        secondary,
        tertiary.adjust(0.0, 0.0, 4.0 * l),
        primary.adjust(0.0, 0.0, l),
        secondary.adjust(0.0, 0.0, 3.0 * l),
        tertiary.adjust(0.0, 0.0, 2.0 * l),
        primary.adjust(60.0, 0.0, 2.0 * l),
        primary.adjust(-60.0, 0.0, 4.0 * l),
        primary.adjust(120.0, 0.0, 4.0 * l),
        primary.adjust(60.0, 0.0, 4.0 * l),
        primary.adjust(-90.0, 0.0, 4.0 * l),
        primary.adjust(120.0, 0.0, 3.0 * l),
    ]
}

/// Reads a length such as `16`, `16px` or `"16"`.
pub fn parse_px(s: &str) -> Option<f64> {
    let t = s.trim().trim_end_matches("px").trim();
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// How the line of an edge is drawn through its points.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Curve {
    /// A smooth curve near the points.
    #[default]
    Basis,
    /// Straight pieces.
    Linear,
    /// Straight pieces with rounded corners.
    Rounded,
    /// Straight pieces with corners of this radius.
    Corners(u16),
    /// Right-angled steps, turning half-way.
    Step,
    /// Right-angled steps, turning at the start.
    StepBefore,
    /// Right-angled steps, turning at the end.
    StepAfter,
    /// A smooth curve through the points.
    Smooth,
}

impl Curve {
    /// Reads Mermaid's name of a curve.
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "basis" | "bumpX" | "bumpY" | "bundle" => Self::Basis,
            "linear" => Self::Linear,
            "rounded" => Self::Rounded,
            "step" => Self::Step,
            "stepBefore" => Self::StepBefore,
            "stepAfter" => Self::StepAfter,
            "cardinal" | "catmullRom" | "monotoneX" | "monotoneY" | "natural" => Self::Smooth,
            _ => return None,
        })
    }
}

impl Config {
    /// How the lines of kinds are drawn that have no setting for it.
    pub fn line_curve(&self) -> Curve {
        if self.grid.is_some() {
            self.curve
        } else {
            Curve::Basis
        }
    }

    /// Whether what was laid out with more room still fits into a picture,
    /// with a title and the room around it.
    pub(crate) fn fits(&self, p: &layered::Placed) -> bool {
        let around = 2.0 * self.padding + 10.0 * self.theme.font_size;
        p.width.max(p.height) + around <= self.max_dimension
    }

    /// Lays out a graph, on a grid or in layers. `names` says which nodes
    /// have which names.
    pub(crate) fn place(
        &self,
        g: &layered::Graph,
        names: &[&HashMap<&str, usize>],
        deadline: &Deadline,
    ) -> crate::error::Result<layered::Placed> {
        match &self.grid {
            Some(grid) if !g.lanes => {
                let mut ids = vec![""; g.nodes.len()];
                for (name, i) in names.iter().flat_map(|m| m.iter()) {
                    if let Some(slot) = ids.get_mut(*i) {
                        *slot = name;
                    }
                }
                grid.layout(g, &ids, &|p| self.fits(p), deadline)
            }
            _ => {
                use crate::render::draw::{clear_labels, keep_clear};
                let mut placed = layered::layout(g, deadline)?;
                let curve = self.line_curve();
                keep_clear(g, &mut placed, curve, deadline)?;
                let mut left = clear_labels(g, &mut placed, curve, deadline)?;
                // With more room between the ranks lines run steeper there
                // and leave the texts beside them alone.
                for more in [1.4, 1.9] {
                    if left == 0 || self.rank_spacing_given || g.nodes.len() > 300 {
                        break;
                    }
                    let wide = layered::Graph {
                        rank_sep: g.rank_sep * more,
                        ..g.clone()
                    };
                    let mut other = layered::layout(&wide, deadline)?;
                    keep_clear(&wide, &mut other, curve, deadline)?;
                    let still = clear_labels(&wide, &mut other, curve, deadline)?;
                    // Better a text that touches a line than no picture.
                    if still < left && self.fits(&other) {
                        (placed, left) = (other, still);
                    }
                }
                Ok(placed)
            }
        }
    }
}

/// Settings for a diagram, read from Mermaid's configuration names.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// Colours and font size.
    pub theme: Theme,
    /// Drawn as if by hand, with this seed for what is left to chance.
    pub hand_drawn: Option<u64>,
    /// Room around the diagram.
    pub padding: f64,
    /// Flowchart: room between nodes on a rank.
    pub node_spacing: f64,
    /// Flowchart: room between ranks.
    pub rank_spacing: f64,
    /// Whether a diagram says how much room there is between ranks.
    pub rank_spacing_given: bool,
    /// Flowchart: room between a node's text and its outline.
    pub node_padding: f64,
    /// Flowchart: the width at which labels break.
    pub wrapping_width: f64,
    /// Flowchart: how edges are drawn.
    pub curve: Curve,
    /// Sequence: participants repeated below the diagram.
    pub mirror_actors: bool,
    /// Sequence: messages are numbered.
    pub show_sequence_numbers: bool,
    /// Sequence: room between participants.
    pub actor_margin: f64,
    /// Sequence: least width of a participant.
    pub actor_width: f64,
    /// Sequence: least height of a participant.
    pub actor_height: f64,
    /// Sequence: room above a message.
    pub message_margin: f64,
    /// Sequence: room around the text of a note.
    pub note_margin: f64,
    /// Sequence: width of an activation.
    pub activation_width: f64,
    /// Sequence: message text is broken to fit.
    pub wrap: bool,
    /// Sequence: text of messages to the right is set at the right end.
    pub right_angles: bool,
    /// Entity relationship: least width of an entity.
    pub er_min_width: f64,
    /// Entity relationship: least height of an entity.
    pub er_min_height: f64,
    /// Entity relationship: room around text in an entity.
    pub er_padding: f64,
    /// The layout direction where the diagram does not say.
    pub er_direction: Option<String>,
    /// Class: a class without members is drawn as its name alone.
    pub class_hide_empty: bool,
    /// Pie chart: how far from the centre the shares stand, from 0 to 1.
    pub pie_text_position: f64,
    /// Gantt chart: the height of a bar.
    pub gantt_bar_height: f64,
    /// Gantt chart: the room between two bars.
    pub gantt_bar_gap: f64,
    /// Gantt chart: the least room for the headings of the sections.
    pub gantt_left_padding: f64,
    /// Gantt chart: the size of the text on tasks and on the axis.
    pub gantt_font_size: f64,
    /// Gantt chart: the size of the headings of the sections.
    pub gantt_section_font_size: f64,
    /// Gantt chart: how dates on the axis are written, unless the chart says.
    pub gantt_axis_format: Option<String>,
    /// Gantt chart: how far marks on the axis are apart, unless the chart
    /// says.
    pub gantt_tick_interval: Option<String>,
    /// Gantt chart: dates above the chart too.
    pub gantt_top_axis: bool,
    /// Gantt chart: tasks that do not overlap share a row.
    pub gantt_compact: bool,
    /// The grid things stand on, if one is asked for.
    pub grid: Option<Grid>,
    /// The largest width or height a picture may have.
    pub max_dimension: f64,
    /// The most pixels a picture may have.
    pub max_pixels: f64,
    /// All settings as they were given.
    pub all: Map<String, Value>,
}

impl Default for Config {
    fn default() -> Self {
        Self::from_map(&Map::new())
    }
}

pub(crate) fn num(
    map: Option<&Map<String, Value>>,
    key: &str,
    default: f64,
    min: f64,
    max: f64,
) -> f64 {
    map.and_then(|m| m.get(key))
        .and_then(|v| match v {
            Value::Number(n) => n.as_f64(),
            Value::String(s) => parse_px(s),
            _ => None,
        })
        .filter(|v| v.is_finite())
        .map_or(default, |v| v.clamp(min, max))
}

/// Whether a setting holds a number that can be read.
pub(crate) fn given(map: Option<&Map<String, Value>>, key: &str) -> bool {
    num(map, key, f64::NAN, f64::MIN, f64::MAX).is_finite()
}

/// A short text setting.
fn text_of(map: Option<&Map<String, Value>>, key: &str) -> Option<String> {
    map.and_then(|m| m.get(key))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && s.len() <= 100)
        .map(str::to_string)
}

pub(crate) fn flag(map: Option<&Map<String, Value>>, key: &str, default: bool) -> bool {
    map.and_then(|m| m.get(key))
        .and_then(|v| match v {
            Value::Bool(b) => Some(*b),
            Value::String(s) => match s.as_str() {
                "true" => Some(true),
                "false" => Some(false),
                _ => None,
            },
            _ => None,
        })
        .unwrap_or(default)
}

impl Config {
    /// Reads settings from a map with Mermaid's names, such as
    /// `{"theme": "forest", "flowchart": {"curve": "linear"}}`. Names Iteru
    /// does not know are ignored; numbers are kept within sane bounds.
    pub fn from_map(map: &Map<String, Value>) -> Self {
        let empty = Map::new();
        let vars = map
            .get("themeVariables")
            .and_then(Value::as_object)
            .unwrap_or(&empty);
        let name = map
            .get("theme")
            .and_then(Value::as_str)
            .unwrap_or("default");
        let mut theme = Theme::resolve(name, vars);
        if let Some(v) = map.get("fontSize") {
            let text = match v {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                _ => String::new(),
            };
            theme.set("fontSize", &text);
        }
        let flow = map.get("flowchart").and_then(Value::as_object);
        let seq = map.get("sequence").and_then(Value::as_object);
        let er = map.get("er").and_then(Value::as_object);
        let gantt = map.get("gantt").and_then(Value::as_object);
        let curve = flow
            .and_then(|m| m.get("curve"))
            .and_then(Value::as_str)
            .and_then(Curve::parse)
            .unwrap_or_default();
        let grid = Grid::from_map(map);
        let radius = num(
            map.get("grid").and_then(Value::as_object),
            "edgeCornerRadius",
            5.0,
            0.0,
            200.0,
        );
        let corners = Curve::Corners(radius as u16);
        // The lines on a grid are right-angled already.
        let curve = match &grid {
            None => curve,
            Some(_) => (map.get("grid").and_then(|g| g.get("curve")))
                .and_then(Value::as_str)
                .and_then(Curve::parse)
                .map_or(corners, |c| match c {
                    Curve::Step | Curve::StepBefore | Curve::StepAfter => Curve::Linear,
                    Curve::Rounded => corners,
                    c => c,
                }),
        };
        let grid = grid.map(|g| match curve {
            Curve::Linear | Curve::Corners(_) => g,
            _ => g.without_hops(),
        });
        let by_hand = map.get("look").and_then(Value::as_str) == Some("handDrawn");
        let seed = map.get("handDrawnSeed").and_then(Value::as_f64);
        Self {
            theme,
            hand_drawn: by_hand.then(|| seed.map_or(0, f64::to_bits)),
            padding: num(flow, "diagramPadding", 8.0, 0.0, 500.0),
            node_spacing: num(flow, "nodeSpacing", 50.0, 1.0, 1000.0),
            max_dimension: crate::limits::Limits::default().max_dimension,
            max_pixels: crate::limits::Limits::default().max_pixels as f64,
            rank_spacing_given: ["flowchart", "usecase", "c4"].iter().any(|k| {
                let group = map.get(*k).and_then(Value::as_object);
                group.is_some_and(|g| {
                    given(Some(g), "rankSpacing") || given(Some(g), "c4BoundaryMargin")
                })
            }),
            rank_spacing: num(flow, "rankSpacing", 50.0, 1.0, 1000.0),
            node_padding: num(flow, "padding", 15.0, 0.0, 200.0),
            wrapping_width: num(flow, "wrappingWidth", 200.0, 20.0, 4000.0),
            curve,
            mirror_actors: flag(seq, "mirrorActors", true),
            show_sequence_numbers: flag(seq, "showSequenceNumbers", false),
            actor_margin: num(seq, "actorMargin", 50.0, 0.0, 1000.0),
            actor_width: num(seq, "width", 150.0, 10.0, 2000.0),
            actor_height: num(seq, "height", 65.0, 10.0, 2000.0),
            message_margin: num(seq, "messageMargin", 35.0, 0.0, 1000.0),
            note_margin: num(seq, "noteMargin", 10.0, 0.0, 500.0),
            activation_width: num(seq, "activationWidth", 10.0, 2.0, 100.0),
            wrap: flag(seq, "wrap", false) || flag(Some(map), "wrap", false),
            right_angles: flag(seq, "rightAngles", false),
            er_min_width: num(er, "minEntityWidth", 100.0, 10.0, 2000.0),
            er_min_height: num(er, "minEntityHeight", 75.0, 10.0, 2000.0),
            er_padding: num(er, "entityPadding", 15.0, 0.0, 200.0),
            er_direction: er
                .and_then(|m| m.get("layoutDirection"))
                .and_then(Value::as_str)
                .map(str::to_string),
            class_hide_empty: flag(
                map.get("class").and_then(Value::as_object),
                "hideEmptyMembersBox",
                false,
            ),
            pie_text_position: num(
                map.get("pie").and_then(Value::as_object),
                "textPosition",
                0.75,
                0.0,
                1.0,
            ),
            gantt_bar_height: num(gantt, "barHeight", 20.0, 4.0, 200.0),
            gantt_bar_gap: num(gantt, "barGap", 4.0, 0.0, 100.0),
            gantt_left_padding: num(gantt, "leftPadding", 75.0, 0.0, 1000.0),
            gantt_font_size: num(gantt, "fontSize", 11.0, 4.0, 96.0),
            gantt_section_font_size: num(gantt, "sectionFontSize", 11.0, 4.0, 96.0),
            gantt_axis_format: text_of(gantt, "axisFormat"),
            gantt_tick_interval: text_of(gantt, "tickInterval"),
            gantt_top_axis: flag(gantt, "topAxis", false),
            grid,
            all: map.clone(),
            gantt_compact: gantt
                .and_then(|m| m.get("displayMode"))
                .and_then(Value::as_str)
                == Some("compact")
                || map.get("displayMode").and_then(Value::as_str) == Some("compact"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn theme_variables_change_colours() {
        let map = json!({"theme": "forest", "themeVariables": {"lineColor": "#ff0000", "fontSize": "20px", "bogus": 1}});
        let c = Config::from_map(map.as_object().unwrap());
        assert_eq!(c.theme.line, Color::rgb(255, 0, 0));
        assert_eq!(c.theme.font_size, 20.0);
        assert_eq!(c.theme.main_bkg, Color::hex(0xcde498));
    }

    #[test]
    fn base_theme_follows_the_primary_colour() {
        let map = json!({"theme": "base", "themeVariables": {"primaryColor": "#ff0000"}});
        let c = Config::from_map(map.as_object().unwrap());
        assert_eq!(c.theme.main_bkg, Color::rgb(255, 0, 0));
        assert_ne!(c.theme.node_border, Theme::default_theme().node_border);
    }

    #[test]
    fn numbers_are_kept_in_bounds() {
        let map = json!({"flowchart": {"nodeSpacing": 1e300, "rankSpacing": -5, "curve": "linear"}, "fontSize": 100000});
        let c = Config::from_map(map.as_object().unwrap());
        assert_eq!(c.node_spacing, 1000.0);
        assert_eq!(c.rank_spacing, 1.0);
        assert_eq!(c.curve, Curve::Linear);
        assert_eq!(c.theme.font_size, 96.0);
    }

    #[test]
    fn a_variable_for_one_part_wins_over_a_general_one() {
        let map = json!({"themeVariables": {
            "primaryColor": "#ff0000", "mainBkg": "#00ff00", "actorBkg": "#0000ff"
        }});
        let cfg = Config::from_map(map.as_object().unwrap());
        assert_eq!(cfg.theme.main_bkg, Color::rgb(0, 255, 0));
        assert_eq!(cfg.theme.actor_bkg, Color::rgb(0, 0, 255));
        assert_eq!(cfg.theme.label_box_bkg, Color::rgb(255, 0, 0));
        let dark = json!({"theme": "base", "themeVariables": {"darkMode": true}});
        assert!(
            Config::from_map(dark.as_object().unwrap())
                .theme
                .background
                .is_dark()
        );
    }
}
