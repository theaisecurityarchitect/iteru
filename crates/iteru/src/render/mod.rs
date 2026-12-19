//! Turns a diagram into a scene.

use crate::error::{Error, Result};
use crate::geom::Point;
use crate::limits::{Deadline, Limits};
use crate::model::{Diagram, Document};
use crate::scene::{Group, Item, Role, Scene, bounds_of};
use crate::text::{TextBlock, TextStyle};
use crate::theme::Config;

mod agentflow;
mod architecture;
mod block;
mod c4;
mod class;
mod cynefin;
mod data;
pub mod draw;
mod er;
mod eventmodeling;
mod flowchart;
mod gantt;
mod gitgraph;
mod ishikawa;
mod journey;
mod kanban;
mod mindmap;
mod packet;
mod pie;
mod quadrant;
mod radar;
mod railroad;
mod requirement;
mod sankey;
mod sequence;
mod shapes;
mod state;
mod timeline;
mod treemap;
mod treeview;
mod usecase;
mod venn;
mod wardley;
mod xychart;

/// Draws a diagram.
pub fn render(doc: &Document, limits: &Limits) -> Result<Scene> {
    let cfg = Config::from_map(&doc.meta.config);
    let deadline = Deadline::start(limits.max_time);
    let mut items = match &doc.diagram {
        Diagram::Flowchart(f) => flowchart::draw(f, &cfg, limits, &deadline)?,
        Diagram::Sequence(s) => sequence::draw(s, &cfg, &deadline)?,
        Diagram::Er(e) => er::draw(e, &cfg, limits, &deadline)?,
        Diagram::Class(c) => class::draw(c, &cfg, limits, &deadline)?,
        Diagram::State(s) => state::draw(s, &cfg, limits, &deadline)?,
        Diagram::Pie(p) => pie::draw(p, &cfg, &deadline)?,
        Diagram::Gantt(g) => gantt::draw(g, &cfg, limits, &deadline)?,
        Diagram::XyChart(x) => xychart::draw(x, &cfg, &doc.meta.config, &deadline)?,
        Diagram::Quadrant(q) => quadrant::draw(q, &cfg, &doc.meta.config, &deadline)?,
        Diagram::Radar(r) => radar::draw(r, &cfg, &doc.meta.config, &deadline)?,
        Diagram::Timeline(t) => timeline::draw(t, &cfg, &doc.meta.config, &deadline)?,
        Diagram::Journey(j) => journey::draw(j, &cfg, &doc.meta.config, &deadline)?,
        Diagram::Packet(p) => packet::draw(p, &cfg, &doc.meta.config, &deadline)?,
        Diagram::Kanban(k) => kanban::draw(k, &cfg, &doc.meta.config, &deadline)?,
        Diagram::Treemap(t) => treemap::draw(t, &cfg, &doc.meta.config, &deadline)?,
        Diagram::Sankey(s) => sankey::draw(s, &cfg, &doc.meta.config, &deadline)?,
        Diagram::Mindmap(m) => mindmap::draw(m, &cfg, &doc.meta.config, &deadline)?,
        Diagram::Blocks(d) => block::draw(d, &cfg, &doc.meta.config, &deadline)?,
        Diagram::Architecture(d) => architecture::draw(d, &cfg, &doc.meta.config, &deadline)?,
        Diagram::TreeView(d) => treeview::draw(d, &cfg, &doc.meta.config, &deadline)?,
        Diagram::Ishikawa(d) => ishikawa::draw(d, &cfg, &doc.meta.config, &deadline)?,
        Diagram::Venn(d) => venn::draw(d, &cfg, &doc.meta.config, &deadline)?,
        Diagram::Cynefin(d) => cynefin::draw(d, &cfg, &doc.meta.config, &deadline)?,
        Diagram::EventModel(d) => eventmodeling::draw(d, &cfg, &doc.meta.config, &deadline)?,
        Diagram::Wardley(d) => wardley::draw(d, &cfg, &doc.meta.config, &deadline)?,
        Diagram::Railroad(d) => railroad::draw(d, &cfg, &doc.meta.config, &deadline)?,
        Diagram::Swimlane(d) => flowchart::draw_lanes(d, &cfg, limits, &deadline)?,
        Diagram::AgentFlow(d) => agentflow::draw(d, &cfg, limits, &deadline)?,
        Diagram::Data(d) => data::draw(d, &cfg, &doc.meta.config, limits, &deadline)?,
        Diagram::UseCase(d) => usecase::draw(d, &cfg, &doc.meta.config, limits, &deadline)?,
        Diagram::C4(d) => c4::draw(d, &cfg, &doc.meta.config, limits, &deadline)?,
        Diagram::Requirement(r) => requirement::draw(r, &cfg, limits, &deadline)?,
        Diagram::GitGraph(g) => gitgraph::draw(g, &cfg, &doc.meta.config, &deadline)?,
    };
    // The title stands above the diagram, centred.
    if let Some(title) = doc.meta.title.as_deref().filter(|t| !t.trim().is_empty()) {
        let style = match &doc.diagram {
            Diagram::Pie(_) => TextStyle::new(
                cfg.theme
                    .pie
                    .title_size
                    .unwrap_or(cfg.theme.font_size * 1.5),
                cfg.theme.pie.title_text.unwrap_or(cfg.theme.title),
            ),
            _ => TextStyle::new(cfg.theme.font_size * 1.125, cfg.theme.title),
        };
        // Read like every label: tags are dropped, <br> breaks the line.
        let block = TextBlock::layout(&crate::text::RichText::parse(title, false), &style, None);
        let b = bounds_of(&items).unwrap_or_default();
        let mut title_items = Vec::new();
        block.draw_centered(
            &mut title_items,
            Point::new(b.x + b.w / 2.0, b.y - 12.0 - block.height / 2.0),
        );
        items.insert(
            0,
            Item::Group(Group {
                role: Role::Title,
                items: title_items,
                ..Group::default()
            }),
        );
    }
    let mut scene = Scene::fit(items, cfg.padding);
    scene.background = Some(cfg.theme.background);
    scene.kind = doc.diagram.kind().to_string();
    scene.title = doc
        .meta
        .acc_title
        .clone()
        // The title as it is shown: without its tags, on one line.
        .or_else(|| {
            doc.meta.title.as_deref().map(|t| {
                crate::text::RichText::parse(t, false)
                    .to_plain()
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
            })
        });
    scene.description = doc.meta.acc_descr.clone();
    Limits::check(
        "the number of shapes in the picture",
        scene.count(),
        limits.max_scene_items,
    )?;
    // Written so that a size that is not a number is refused too.
    if !(scene.width <= limits.max_dimension && scene.height <= limits.max_dimension) {
        return Err(Error::limit(
            "the width and height of the picture (the diagram is too large for one picture)",
            limits.max_dimension,
        ));
    }
    Ok(scene)
}
