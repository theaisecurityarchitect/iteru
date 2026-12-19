//! Draws agent flows, with the help of the drawing of flowcharts.

use std::collections::{HashMap, HashSet};

use super::flowchart;
use crate::error::Result;
use crate::limits::{Deadline, Limits};
use crate::model::{AgentFlow, Edge, Flowchart, Node, NodeShape};
use crate::scene::Item;
use crate::theme::Config;

/// Folds the parts that are collapsed: each becomes a node, and edges to what
/// was in it end there.
fn folded(d: &AgentFlow) -> Flowchart {
    let mut chart = d.chart();
    if d.flows.iter().all(|f| !f.collapsed) {
        return chart;
    }
    let mut parent: HashMap<&str, usize> = HashMap::new();
    for (i, f) in d.flows.iter().enumerate() {
        for m in &f.members {
            parent.entry(m).or_insert(i);
        }
    }
    // The outermost collapsed part something is in. Parts are no rings: that
    // is checked before, and the steps are counted all the same.
    let into = |id: &str| -> Option<usize> {
        let mut found = None;
        let mut at = parent.get(id).copied();
        for _ in 0..=d.flows.len() {
            let Some(i) = at else { break };
            if d.flows[i].collapsed {
                found = Some(i);
            }
            at = parent.get(d.flows[i].id.as_str()).copied();
        }
        found
    };
    let mut gone: HashSet<String> = HashSet::new();
    chart.nodes.retain(|n| into(&n.id).is_none());
    for f in &d.flows {
        let inside = into(&f.id).is_some();
        if inside || f.collapsed {
            gone.insert(f.id.clone());
        }
        if f.collapsed && !inside {
            chart.nodes.push(Node {
                id: f.id.clone(),
                label: f.label.clone(),
                markdown: f.markdown,
                shape: NodeShape::StackedRect,
                classes: f.classes.clone(),
                style: f.style.clone(),
                ..Node::default()
            });
        }
    }
    chart.subgraphs.retain(|s| !gone.contains(&s.id));
    let mut seen: HashSet<(String, String, Option<String>)> = HashSet::new();
    let mut edges: Vec<Edge> = Vec::with_capacity(chart.edges.len());
    for mut e in std::mem::take(&mut chart.edges) {
        let ends = [into(&e.from), into(&e.to)];
        if ends == [None, None] {
            edges.push(e);
            continue;
        }
        if let Some(i) = ends[0] {
            e.from.clone_from(&d.flows[i].id);
        }
        if let Some(i) = ends[1] {
            e.to.clone_from(&d.flows[i].id);
        }
        // Edges inside are gone, and several that became the same are one.
        if e.from != e.to && seen.insert((e.from.clone(), e.to.clone(), e.label.clone())) {
            edges.push(e);
        }
    }
    chart.edges = edges;
    chart
}

pub(super) fn draw(
    d: &AgentFlow,
    cfg: &Config,
    limits: &Limits,
    deadline: &Deadline,
) -> Result<Vec<Item>> {
    flowchart::draw(&folded(d), cfg, limits, deadline)
}
