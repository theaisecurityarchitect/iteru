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
mod embed;
mod er;
mod eventmodeling;
mod figure;
mod flowchart;
mod gantt;
mod gaps;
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
mod sketch;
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
    render_until(doc, limits, &Deadline::start(limits.max_time))
}

/// Draws a diagram as part of a step whose clock is running.
pub(crate) fn render_until(doc: &Document, limits: &Limits, deadline: &Deadline) -> Result<Scene> {
    let mut cfg = Config::from_map(&doc.meta.config);
    cfg.max_dimension = limits.max_dimension;
    cfg.max_pixels = limits.max_pixels as f64;
    let items = items_of(doc, &cfg, limits, deadline)?;
    let mut scene = Scene::fit(items, cfg.padding);
    if cfg.grid.as_ref().is_some_and(|g| g.leaves_gaps()) {
        gaps::cut(&mut scene.items, deadline)?;
    }
    if let Some(seed) = cfg.hand_drawn {
        sketch::sketch(&mut scene.items, seed, cfg.theme.background, deadline)?;
        // A hand shakes: with little room around, a line may reach out.
        let b = bounds_of(&scene.items).unwrap_or_default();
        if b.x < 0.0 || b.y < 0.0 || b.right() > scene.width || b.bottom() > scene.height {
            scene = Scene::fit(scene.items, cfg.padding);
        }
    }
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
    Limits::check(
        "the size of all pictures in bytes",
        picture_bytes(&scene.items),
        limits.max_picture_bytes,
    )?;
    check_pixels(&scene.items, limits.max_pixels)?;
    // Written so that a size that is not a number is refused too.
    if !(scene.width <= limits.max_dimension && scene.height <= limits.max_dimension) {
        return Err(Error::limit(
            "the width and height of the picture (the diagram is too large for one picture)",
            limits.max_dimension,
        ));
    }
    Ok(scene)
}

/// A small file can hold a picture that takes whoever opens the result a lot
/// of memory, in an SVG as well.
fn check_pixels(items: &[Item], most: u64) -> Result<()> {
    items.iter().try_for_each(|i| match i {
        Item::Group(g) => check_pixels(&g.items, most),
        Item::Shape(s) => {
            (s.picture.as_ref()).map_or(Ok(()), |p| crate::png::check_pixels(p, most))
        }
        Item::Text(_) => Ok(()),
    })
}

fn picture_bytes(items: &[Item]) -> usize {
    items
        .iter()
        .map(|i| match i {
            Item::Group(g) => picture_bytes(&g.items),
            Item::Shape(s) => s.picture.as_ref().map_or(0, |p| p.data().len()),
            Item::Text(_) => 0,
        })
        .sum()
}

/// Draws a diagram with its title as items anywhere on the plane.
fn items_of(
    doc: &Document,
    cfg: &Config,
    limits: &Limits,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    let icons = crate::icons::Open::new(&doc.meta, limits);
    let mut items = match &doc.diagram {
        Diagram::Flowchart(f) => flowchart::draw(f, cfg, limits, deadline)?,
        Diagram::Sequence(s) => sequence::draw(s, cfg, deadline)?,
        Diagram::Er(e) => er::draw(e, cfg, limits, deadline)?,
        Diagram::Class(c) => class::draw(c, cfg, limits, deadline)?,
        Diagram::State(s) => state::draw(s, cfg, limits, deadline)?,
        Diagram::Pie(p) => pie::draw(p, cfg, deadline)?,
        Diagram::Gantt(g) => gantt::draw(g, cfg, limits, deadline)?,
        Diagram::XyChart(x) => xychart::draw(x, cfg, &cfg.all, deadline)?,
        Diagram::Quadrant(q) => quadrant::draw(q, cfg, &cfg.all, deadline)?,
        Diagram::Radar(r) => radar::draw(r, cfg, &cfg.all, deadline)?,
        Diagram::Timeline(t) => timeline::draw(t, cfg, &cfg.all, deadline)?,
        Diagram::Journey(j) => journey::draw(j, cfg, &cfg.all, deadline)?,
        Diagram::Packet(p) => packet::draw(p, cfg, &cfg.all, deadline)?,
        Diagram::Kanban(k) => kanban::draw(k, cfg, &cfg.all, deadline)?,
        Diagram::Treemap(t) => treemap::draw(t, cfg, &cfg.all, deadline)?,
        Diagram::Sankey(s) => sankey::draw(s, cfg, &cfg.all, deadline)?,
        Diagram::Mindmap(m) => mindmap::draw(m, cfg, &cfg.all, deadline)?,
        Diagram::Blocks(d) => block::draw(d, cfg, &cfg.all, deadline)?,
        Diagram::Architecture(d) => architecture::draw(d, cfg, &cfg.all, deadline)?,
        Diagram::TreeView(d) => treeview::draw(d, cfg, &cfg.all, deadline)?,
        Diagram::Ishikawa(d) => ishikawa::draw(d, cfg, &cfg.all, deadline)?,
        Diagram::Venn(d) => venn::draw(d, cfg, &cfg.all, deadline)?,
        Diagram::Cynefin(d) => cynefin::draw(d, cfg, &cfg.all, deadline)?,
        Diagram::EventModel(d) => eventmodeling::draw(d, cfg, &cfg.all, deadline)?,
        Diagram::Wardley(d) => wardley::draw(d, cfg, &cfg.all, deadline)?,
        Diagram::Railroad(d) => railroad::draw(d, cfg, &cfg.all, deadline)?,
        Diagram::Swimlane(d) => flowchart::draw_lanes(d, cfg, limits, deadline)?,
        Diagram::AgentFlow(d) => agentflow::draw(d, cfg, limits, deadline)?,
        Diagram::Data(d) => data::draw(d, cfg, &cfg.all, limits, deadline)?,
        Diagram::UseCase(d) => usecase::draw(d, cfg, &cfg.all, limits, deadline)?,
        Diagram::C4(d) => c4::draw(d, cfg, &cfg.all, limits, deadline)?,
        Diagram::Requirement(r) => requirement::draw(r, cfg, limits, deadline)?,
        Diagram::GitGraph(g) => gitgraph::draw(g, cfg, &cfg.all, deadline)?,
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
    icons.check()?;
    Ok(items)
}
