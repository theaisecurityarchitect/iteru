//! Reads agent flows: flowcharts whose nodes have a type and data.

use serde_json::Value;

use super::flowchart::{Agent, body};
use super::{Cursor, Marks};
use crate::error::Result;
use crate::limits::Limits;
use crate::model::{AgentFlow, AgentNode, AgentNodeType, AgentPart, Diagram, Meta, NodeShape};

/// Takes away keys that would reach into the objects of a program that reads
/// the JSON form in JavaScript, as Mermaid does.
fn without_traps(data: &mut serde_json::Map<String, Value>) {
    for key in ["__proto__", "constructor", "prototype"] {
        data.remove(key);
    }
    for v in data.values_mut() {
        tame(v);
    }
}

fn tame(v: &mut Value) {
    match v {
        Value::Object(o) => without_traps(o),
        Value::Array(a) => a.iter_mut().for_each(tame),
        _ => {}
    }
}

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    _marks: &mut Marks,
) -> Result<Diagram> {
    let _ = c.eat_word("agentflow-beta") || c.eat_word("agentflow");
    let mut p = body(c, meta, limits, Some(Agent::default()))?;
    let mut agent = p.agent.take().unwrap_or_default();
    let chart = p.finish()?;
    agent.data.values_mut().for_each(without_traps);
    let mut d = AgentFlow {
        direction: chart.direction,
        edges: chart.edges,
        classes: chart.classes,
        edge_style: chart.edge_style,
        ..AgentFlow::default()
    };
    for n in chart.nodes {
        let mut data = agent.data.remove(&n.id).unwrap_or_default();
        let named = data
            .remove("shape")
            .and_then(|v| v.as_str().and_then(AgentNodeType::parse));
        for key in ["label", "labelType"] {
            data.remove(key);
        }
        let kind = if agent.connectors.contains(&n.id) {
            AgentNodeType::Connector
        } else {
            named.unwrap_or_else(|| {
                // Brackets may say what the step is, too.
                [
                    (NodeShape::Subroutine, AgentNodeType::Tool),
                    (NodeShape::LeanRight, AgentNodeType::Input),
                    (NodeShape::Diamond, AgentNodeType::Decision),
                    (NodeShape::LinedDocument, AgentNodeType::Refdoc),
                    (NodeShape::Hexagon, AgentNodeType::Action),
                ]
                .iter()
                .find(|(shape, _)| *shape == n.shape)
                .map_or(AgentNodeType::Task, |(_, kind)| *kind)
            })
        };
        // A shape is only worth a word if the type does not give it.
        let plain = named.is_some() || kind != AgentNodeType::Task || n.shape == NodeShape::Rect;
        d.nodes.push(AgentNode {
            id: n.id,
            kind,
            label: n.label,
            markdown: n.markdown,
            shape: (!plain && n.shape != NodeShape::Rounded).then_some(n.shape),
            data,
            classes: n.classes,
            style: n.style,
        });
    }
    for s in chart.subgraphs {
        let mut data = agent.data.remove(&s.id).unwrap_or_default();
        let collapsed = data.remove("view").as_ref().and_then(Value::as_str) == Some("collapsed");
        let label = match data.remove("label") {
            Some(Value::String(l)) => Some(l),
            _ => s.label,
        };
        d.flows.push(AgentPart {
            id: s.id,
            label,
            markdown: s.markdown,
            members: s
                .members
                .into_iter()
                .filter(|m| !agent.globals.contains(m))
                .collect(),
            collapsed,
            data,
            classes: s.classes,
            style: s.style,
        });
    }
    Ok(Diagram::AgentFlow(d))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse as read;

    #[test]
    fn reads_steps_parts_and_data() {
        let src = "agentflow LR\nglobal\n docs[\"Manual\"]@{ shape: refdoc }\nend\nask[\"Question\"]@{ shape: input }\nflow work[\"Work\"]\n think[\"Think\"]\n think@{\n  model: \"large\",\n  instruction: \"Be brief: yes\"\n }\n find[[Search]]\n think --> find -.- docs\nend\nwork@{ view: \"collapsed\", algorithm: \"x\" }\nconnector github[\"GitHub API\"]\ngithub@{ protocol: \"http\" }\nask --> think --x fail{{Tell}}\nodd(((O)))\n";
        let doc = read(src, &Limits::default()).unwrap();
        let Diagram::AgentFlow(d) = doc.diagram else {
            panic!("not an agent flow");
        };
        let kinds: Vec<(&str, AgentNodeType)> =
            d.nodes.iter().map(|n| (n.id.as_str(), n.kind)).collect();
        assert_eq!(
            kinds,
            [
                ("docs", AgentNodeType::Refdoc),
                ("ask", AgentNodeType::Input),
                ("think", AgentNodeType::Task),
                ("find", AgentNodeType::Tool),
                ("github", AgentNodeType::Connector),
                ("fail", AgentNodeType::Action),
                ("odd", AgentNodeType::Task),
            ]
        );
        assert_eq!(d.nodes[2].data["instruction"], "Be brief: yes");
        assert_eq!(d.nodes[2].label.as_deref(), Some("Think"));
        assert_eq!(d.nodes[6].shape, Some(NodeShape::DoubleCircle));
        assert_eq!(d.flows.len(), 1);
        assert!(d.flows[0].collapsed);
        assert_eq!(d.flows[0].members, ["think", "find"]);
        assert_eq!(d.flows[0].data["algorithm"], "x");
        for (body, word, line) in [
            ("flow a", "not closed", "line 2"),
            ("global\nx", "not closed", "line 2"),
            ("a@{ shape: tsk }", "not a shape", "line 2"),
            ("end", "closes nothing", "line 2"),
        ] {
            let e = read(&format!("agentflow\n{body}"), &Limits::default())
                .unwrap_err()
                .to_string();
            assert!(e.contains(word) && e.contains(line), "{body}: {e}");
        }
    }
}
