//! Diagrams as JSON: reading, writing and the JSON Schema.
//!
//! A diagram is one object: `"iteru"` with the format version, `"kind"`,
//! optional `"title"`, `"acc_title"`, `"acc_descr"`, `"config"`, `"icons"` and `"pictures"`,
//! and the
//! fields of its kind.

use schemars::JsonSchema;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use crate::data::{Data, TWICE};
use crate::error::{Error, Problem, Result, suggest};
use crate::limits::Limits;
use crate::model::{
    AgentFlow, Architecture, Blocks, C4, ClassDiagram, Cynefin, DataTree, Diagram, Document, Er,
    EventModel, FORMAT_VERSION, Flowchart, Gantt, GitGraph, Ishikawa, Journey, KINDS, Kanban, Meta,
    Mindmap, Packet, Pie, Quadrant, Radar, Railroad, Requirements, Sankey, Sequence, StateDiagram,
    Timeline, TreeView, Treemap, UseCases, Venn, Wardley, XyChart,
};
use crate::validate;

const ENVELOPE: &[&str] = &[
    "iteru",
    "kind",
    "title",
    "acc_title",
    "acc_descr",
    "config",
    "icons",
    "pictures",
];

/// Shortens a text from the input for an error message.
fn shown(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max).collect();
    out.push('…');
    out
}

/// The names serde lists after "expected": every second piece between
/// backticks.
fn listed(tail: &str) -> Vec<&str> {
    tail.split('`').skip(1).step_by(2).collect()
}

/// Splits serde's "unknown field `x`, expected ..." into the name and the
/// rest. The name is from the input and may hold backticks itself, so the
/// end is looked for from the back.
fn unknown_name<'a>(message: &'a str, prefix: &str) -> Option<(&'a str, &'a str)> {
    let rest = message.strip_prefix(prefix)?;
    let end = ["`, expected ", "`, there are no "]
        .iter()
        .filter_map(|mark| rest.rfind(mark))
        .max()?;
    Some((&rest[..end], &rest[end + 1..]))
}

/// Turns serde's wording into a problem with a hint. Whatever comes from the
/// input is shortened: an error is never as long as the input.
fn problem_from(path: &str, message: &str) -> Problem {
    let mut p = Problem::at_path(shown(path, 200), shown(message, 300));
    if let Some((name, tail)) = unknown_name(message, "unknown field `") {
        let mut names = listed(tail);
        // At the top the fields every kind has are known too.
        if path.matches('/').count() <= 1 {
            names.extend(ENVELOPE);
        }
        p.message = format!("unknown field \"{}\"", shown(name, 40));
        p.hint = suggest(name, names.iter().copied()).or_else(|| {
            (!names.is_empty()).then(|| format!("the fields here are: {}", names.join(", ")))
        });
    } else if let Some((name, tail)) = unknown_name(message, "unknown variant `") {
        let names = listed(tail);
        p.message = format!("\"{}\" is not known here", shown(name, 40));
        p.hint = suggest(name, names.iter().copied())
            .or_else(|| (!names.is_empty()).then(|| format!("one of: {}", names.join(", "))));
    } else if let Some((head, hint)) = message.rsplit_once(" (did you mean ") {
        p.message = shown(head, 300);
        p.hint = Some(
            format!("did you mean {hint}")
                .trim_end_matches(')')
                .to_string(),
        );
    } else if let Some(rest) = message.strip_prefix("missing field `") {
        let name = rest.trim_end_matches('`');
        p.message = format!("the field \"{name}\" is missing");
    } else if let Some((head, kind)) = message.rsplit_once(", expected ") {
        // Say what is wanted in words, not as the name of a type.
        let wanted = match kind {
            "f64" | "f32" => "a number",
            "u8" | "u16" | "u32" | "u64" | "usize" => "a whole number that is not negative",
            "i8" | "i16" | "i32" | "i64" | "isize" => "a whole number",
            "a boolean" | "bool" => "true or false",
            // The names of types in the code say nothing to anybody else.
            k if k.starts_with("struct ") || k.starts_with("internally tagged ") => {
                "an object in braces"
            }
            "a sequence" => "a list in square brackets",
            other => other,
        };
        p.message = shown(&format!("{head}, expected {wanted}"), 300);
    }
    if p.hint.is_none() && p.message.ends_with("is not a colour") {
        p.hint = Some("write it as \"#336699\" or by its CSS name".into());
    }
    Problem::at_path(p.path, p.message).hint_opt(p.hint)
}

fn pointer(path: &serde_path_to_error::Path) -> String {
    use serde_path_to_error::Segment;
    let mut out = String::new();
    for seg in path {
        match seg {
            Segment::Seq { index } => {
                out.push('/');
                out.push_str(&index.to_string());
            }
            Segment::Map { key } => {
                out.push('/');
                out.push_str(&key.replace('~', "~0").replace('/', "~1"));
            }
            Segment::Enum { variant } => {
                out.push('/');
                out.push_str(variant);
            }
            Segment::Unknown => {}
        }
    }
    out
}

fn decode<T: DeserializeOwned>(value: Data) -> Result<T> {
    serde_path_to_error::deserialize::<_, T>(value).map_err(|e| {
        let path = pointer(e.path());
        Error::input(problem_from(&path, &e.inner().to_string()))
    })
}

/// How deep JSON may nest: a block in a sequence diagram takes four levels for
/// one of the diagram.
fn most_nesting(limits: &Limits) -> usize {
    let wanted = limits.max_depth.saturating_mul(4).saturating_add(16);
    wanted.min(MOST_NESTING)
}

/// What the stack of a thread with 512 KiB holds, whatever the limits say. A
/// build without optimisation needs 1 MiB when diagrams stand in diagrams.
const MOST_NESTING: usize = 150;

/// How deep brackets stand in brackets, outside of texts.
fn nesting(text: &str) -> usize {
    let (mut depth, mut most) = (0usize, 0);
    let mut bytes = text.bytes();
    while let Some(b) = bytes.next() {
        match b {
            b'{' | b'[' => {
                depth += 1;
                most = most.max(depth);
            }
            b'}' | b']' => depth = depth.saturating_sub(1),
            b'"' => {
                while let Some(b) = bytes.next() {
                    match b {
                        b'"' => break,
                        b'\\' => {
                            bytes.next();
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    most
}

/// Reads a diagram from JSON and checks it.
pub fn from_json(text: &str, limits: &Limits) -> Result<Document> {
    Limits::check(
        "the size of the input in bytes",
        text.len(),
        limits.max_input_bytes,
    )?;
    // A byte order mark in front of the text is not part of it.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    Limits::check(
        "the nesting of the input",
        nesting(text),
        most_nesting(limits),
    )?;
    // How deep it goes is known, so the reader does not have to ask.
    let mut reader = serde_json::Deserializer::from_str(text);
    reader.disable_recursion_limit();
    let read = Data::deserialize(&mut reader).and_then(|value| reader.end().map(|()| value));
    let value = read.map_err(|e| {
        let said = e.to_string();
        // The reader ends its message with the place, which is given
        // apart here. Exactly that ending is cut, nothing that only
        // looks like it.
        let place = format!(" at line {} column {}", e.line(), e.column());
        let said = shown(said.strip_suffix(place.as_str()).unwrap_or(&said), 300);
        let said = said.as_str();
        let message = if said.starts_with(TWICE) {
            said.to_string()
        } else {
            format!("this is not valid JSON: {said}")
        };
        let mut p = Problem::at(e.line(), e.column(), message);
        if said.starts_with(TWICE) {
            p = p.hint("write every key of an object once");
        }
        Error::input(p)
    })?;
    let doc = document(value)?;
    validate::check(&doc, limits)?;
    Ok(doc)
}

/// Turns JSON that was read into a diagram, without checking it.
pub(crate) fn document(value: Data) -> Result<Document> {
    let Data::Object(mut map) = value else {
        return Err(Error::input(
            Problem::at_path("", "a diagram is a JSON object")
                .hint("start with {\"iteru\": 1, \"kind\": \"flowchart\", ...}"),
        ));
    };
    let mut take = |key: &str| {
        let at = map.iter().position(|(k, _)| k == key)?;
        Some(map.remove(at).1)
    };
    match take("iteru") {
        Some(Data::Number(n)) if n.as_u64() == Some(u64::from(FORMAT_VERSION)) => {}
        Some(other) => {
            return Err(Error::input(
                Problem::at_path(
                    "/iteru",
                    format!(
                        "this build reads format version {FORMAT_VERSION}, not {}",
                        shown(&Value::from(other).to_string(), 40)
                    ),
                )
                .hint(format!("write \"iteru\": {FORMAT_VERSION}")),
            ));
        }
        None => {
            return Err(Error::input(
                Problem::at_path("", "the field \"iteru\" with the format version is missing")
                    .hint(format!("add \"iteru\": {FORMAT_VERSION}")),
            ));
        }
    }
    let kind = match take("kind") {
        Some(Data::Text(s)) => s,
        Some(_) => {
            return Err(Error::input(Problem::at_path(
                "/kind",
                "the kind of diagram is a string",
            )));
        }
        None => {
            return Err(Error::input(
                Problem::at_path("", "the field \"kind\" is missing")
                    .hint(format!("one of: {}", KINDS.join(", "))),
            ));
        }
    };
    let mut about = Vec::new();
    for key in &ENVELOPE[2..] {
        if let Some(v) = take(key) {
            about.push(((*key).to_string(), v));
        }
    }
    let meta: Meta = decode(Data::Object(about))?;
    let rest = Data::Object(map);
    let diagram = match kind.as_str() {
        "flowchart" => Diagram::Flowchart(decode::<Flowchart>(rest)?),
        "sequence" => Diagram::Sequence(decode::<Sequence>(rest)?),
        "er" => Diagram::Er(decode::<Er>(rest)?),
        "class" => Diagram::Class(decode::<ClassDiagram>(rest)?),
        "state" => Diagram::State(decode::<StateDiagram>(rest)?),
        "pie" => Diagram::Pie(decode::<Pie>(rest)?),
        "gantt" => Diagram::Gantt(decode::<Gantt>(rest)?),
        "xychart" => Diagram::XyChart(decode::<XyChart>(rest)?),
        "quadrant" => Diagram::Quadrant(decode::<Quadrant>(rest)?),
        "radar" => Diagram::Radar(decode::<Radar>(rest)?),
        "timeline" => Diagram::Timeline(decode::<Timeline>(rest)?),
        "journey" => Diagram::Journey(decode::<Journey>(rest)?),
        "packet" => Diagram::Packet(decode::<Packet>(rest)?),
        "kanban" => Diagram::Kanban(decode::<Kanban>(rest)?),
        "treemap" => Diagram::Treemap(decode::<Treemap>(rest)?),
        "sankey" => Diagram::Sankey(decode::<Sankey>(rest)?),
        "mindmap" => Diagram::Mindmap(decode::<Mindmap>(rest)?),
        "gitgraph" => Diagram::GitGraph(decode::<GitGraph>(rest)?),
        "requirement" => Diagram::Requirement(decode::<Requirements>(rest)?),
        "c4" => Diagram::C4(decode::<C4>(rest)?),
        "usecase" => Diagram::UseCase(decode::<UseCases>(rest)?),
        "data" => Diagram::Data(decode::<DataTree>(rest)?),
        "agentflow" => Diagram::AgentFlow(decode::<AgentFlow>(rest)?),
        "swimlane" => Diagram::Swimlane(decode::<Flowchart>(rest)?),
        "railroad" => Diagram::Railroad(decode::<Railroad>(rest)?),
        "wardley" => Diagram::Wardley(decode::<Wardley>(rest)?),
        "eventmodeling" => Diagram::EventModel(decode::<EventModel>(rest)?),
        "cynefin" => Diagram::Cynefin(decode::<Cynefin>(rest)?),
        "venn" => Diagram::Venn(decode::<Venn>(rest)?),
        "ishikawa" => Diagram::Ishikawa(decode::<Ishikawa>(rest)?),
        "treeview" => Diagram::TreeView(decode::<TreeView>(rest)?),
        "architecture" => Diagram::Architecture(decode::<Architecture>(rest)?),
        "block" => Diagram::Blocks(decode::<Blocks>(rest)?),
        other => {
            let shown: String = other.chars().take(40).collect();
            return Err(Error::input(
                Problem::at_path(
                    "/kind",
                    format!("\"{shown}\" is not a kind of diagram this build draws"),
                )
                .hint_opt(
                    suggest(other, KINDS.iter().copied())
                        .or_else(|| Some(format!("one of: {}", KINDS.join(", ")))),
                ),
            ));
        }
    };
    Ok(Document { meta, diagram })
}

/// Writes a diagram as JSON: the version and the kind first, then the keys in
/// the order of the model.
pub fn to_json(doc: &Document) -> String {
    // Nothing in a diagram can fail to be written: its keys are texts and its
    // depth is limited.
    written(doc).expect("a diagram can be written as JSON")
}

/// The same for a diagram inside another one.
pub(crate) fn written(doc: &Document) -> serde_json::Result<String> {
    #[derive(serde::Serialize)]
    struct Out<'a, T: serde::Serialize> {
        iteru: u32,
        kind: &'a str,
        #[serde(flatten)]
        meta: &'a Meta,
        #[serde(flatten)]
        diagram: &'a T,
    }
    fn write<T: serde::Serialize>(doc: &Document, diagram: &T) -> serde_json::Result<String> {
        let out = Out {
            iteru: FORMAT_VERSION,
            kind: doc.diagram.kind(),
            meta: &doc.meta,
            diagram,
        };
        serde_json::to_string_pretty(&out)
    }
    match &doc.diagram {
        Diagram::Flowchart(d) => write(doc, d),
        Diagram::Sequence(d) => write(doc, d),
        Diagram::Er(d) => write(doc, d),
        Diagram::Class(d) => write(doc, d),
        Diagram::State(d) => write(doc, d),
        Diagram::Pie(d) => write(doc, d),
        Diagram::Gantt(d) => write(doc, d),
        Diagram::XyChart(d) => write(doc, d),
        Diagram::Quadrant(d) => write(doc, d),
        Diagram::Radar(d) => write(doc, d),
        Diagram::Timeline(d) => write(doc, d),
        Diagram::Journey(d) => write(doc, d),
        Diagram::Packet(d) => write(doc, d),
        Diagram::Kanban(d) => write(doc, d),
        Diagram::Treemap(d) => write(doc, d),
        Diagram::Sankey(d) => write(doc, d),
        Diagram::Mindmap(d) => write(doc, d),
        Diagram::GitGraph(d) => write(doc, d),
        Diagram::Requirement(d) => write(doc, d),
        Diagram::C4(d) => write(doc, d),
        Diagram::UseCase(d) => write(doc, d),
        Diagram::Data(d) => write(doc, d),
        Diagram::AgentFlow(d) => write(doc, d),
        Diagram::Swimlane(d) => write(doc, d),
        Diagram::Railroad(d) => write(doc, d),
        Diagram::Wardley(d) => write(doc, d),
        Diagram::EventModel(d) => write(doc, d),
        Diagram::Cynefin(d) => write(doc, d),
        Diagram::Venn(d) => write(doc, d),
        Diagram::Ishikawa(d) => write(doc, d),
        Diagram::TreeView(d) => write(doc, d),
        Diagram::Architecture(d) => write(doc, d),
        Diagram::Blocks(d) => write(doc, d),
    }
}

fn kind_schema<T: JsonSchema>(kind: &str, defs: &mut Map<String, Value>) -> Value {
    let root = schemars::schema_for!(T);
    let mut v = root.to_value();
    let meta = schemars::schema_for!(Meta).to_value();
    if let Some(obj) = v.as_object_mut() {
        obj.remove("$schema");
        obj.remove("title");
        if let Some(Value::Object(d)) = obj.remove("$defs") {
            defs.extend(d);
        }
        let props = obj
            .entry("properties")
            .or_insert_with(|| Value::Object(Map::new()));
        if let Some(props) = props.as_object_mut() {
            props.insert(
                "iteru".into(),
                json!({"const": FORMAT_VERSION, "description": "The version of the format."}),
            );
            props.insert(
                "kind".into(),
                json!({"const": kind, "description": "The kind of diagram."}),
            );
            if let Some(mp) = meta.get("properties").and_then(Value::as_object) {
                for (k, s) in mp {
                    props.insert(k.clone(), s.clone());
                }
            }
        }
        let mut required = vec![json!("iteru"), json!("kind")];
        if let Some(Value::Array(r)) = obj.get("required") {
            required.extend(r.iter().cloned());
        }
        obj.insert("required".into(), Value::Array(required));
    }
    if let Some(Value::Object(d)) = meta.get("$defs") {
        defs.extend(d.clone());
    }
    v
}

/// The JSON Schema of the diagram format, generated from the model types.
pub fn schema() -> String {
    serde_json::to_string_pretty(&whole_schema()).unwrap_or_default()
}

/// The names of all kinds of diagrams in JSON.
pub fn kinds() -> Vec<String> {
    let whole = whole_schema();
    let all = whole["oneOf"].as_array().into_iter().flatten();
    all.filter_map(|k| kind_of(k).map(String::from)).collect()
}

/// The JSON Schema of one kind of diagram, with nothing in it that belongs
/// only to others. The whole one is too long to be read at once by many who
/// write diagrams.
pub fn schema_of(kind: &str) -> Option<String> {
    let mut whole = whole_schema();
    let all = whole["oneOf"].as_array_mut()?;
    let at = all.iter().position(|k| kind_of(k) == Some(kind))?;
    let mut one = all.swap_remove(at);
    let Value::Object(mut defs) = whole["$defs"].take() else {
        return None;
    };
    // What it names, and what that names in turn.
    let mut needed = std::collections::BTreeSet::new();
    let mut look = vec![one.clone()];
    while let Some(v) = look.pop() {
        match v {
            Value::Object(map) => {
                let named = map.get("$ref").and_then(Value::as_str);
                if let Some(name) = named.and_then(|r| r.strip_prefix("#/$defs/"))
                    && needed.insert(name.to_string())
                {
                    look.extend(defs.get(name).cloned());
                }
                look.extend(map.into_iter().map(|(_, v)| v));
            }
            Value::Array(list) => look.extend(list),
            _ => {}
        }
    }
    defs.retain(|name, _| needed.contains(name));
    one["$schema"] = whole["$schema"].take();
    one["$defs"] = Value::Object(defs);
    serde_json::to_string(&one).ok()
}

/// The kind a part of the schema is for.
fn kind_of(part: &Value) -> Option<&str> {
    part["properties"]["kind"]["const"].as_str()
}

fn whole_schema() -> Value {
    let mut defs = Map::new();
    let kinds = vec![
        kind_schema::<Flowchart>("flowchart", &mut defs),
        kind_schema::<Sequence>("sequence", &mut defs),
        kind_schema::<Er>("er", &mut defs),
        kind_schema::<ClassDiagram>("class", &mut defs),
        kind_schema::<StateDiagram>("state", &mut defs),
        kind_schema::<Pie>("pie", &mut defs),
        kind_schema::<Gantt>("gantt", &mut defs),
        kind_schema::<XyChart>("xychart", &mut defs),
        kind_schema::<Quadrant>("quadrant", &mut defs),
        kind_schema::<Radar>("radar", &mut defs),
        kind_schema::<Timeline>("timeline", &mut defs),
        kind_schema::<Journey>("journey", &mut defs),
        kind_schema::<Packet>("packet", &mut defs),
        kind_schema::<Kanban>("kanban", &mut defs),
        kind_schema::<Treemap>("treemap", &mut defs),
        kind_schema::<Sankey>("sankey", &mut defs),
        kind_schema::<Mindmap>("mindmap", &mut defs),
        kind_schema::<GitGraph>("gitgraph", &mut defs),
        kind_schema::<Requirements>("requirement", &mut defs),
        kind_schema::<C4>("c4", &mut defs),
        kind_schema::<UseCases>("usecase", &mut defs),
        kind_schema::<DataTree>("data", &mut defs),
        kind_schema::<AgentFlow>("agentflow", &mut defs),
        kind_schema::<Flowchart>("swimlane", &mut defs),
        kind_schema::<Railroad>("railroad", &mut defs),
        kind_schema::<Wardley>("wardley", &mut defs),
        kind_schema::<EventModel>("eventmodeling", &mut defs),
        kind_schema::<Cynefin>("cynefin", &mut defs),
        kind_schema::<Venn>("venn", &mut defs),
        kind_schema::<Ishikawa>("ishikawa", &mut defs),
        kind_schema::<TreeView>("treeview", &mut defs),
        kind_schema::<Architecture>("architecture", &mut defs),
        kind_schema::<Blocks>("block", &mut defs),
    ];
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "Iteru diagram",
        "description": "A diagram for Iteru to draw. The kind decides which other fields there are.",
        "oneOf": kinds,
        "$defs": defs,
    })
}

/// The JSON Schema of a scene.
pub fn scene_schema() -> String {
    serde_json::to_string_pretty(&schemars::schema_for!(crate::scene::Scene)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn err(text: &str) -> Problem {
        match from_json(text, &Limits::default()) {
            Err(Error::Input(p)) => p[0].clone(),
            other => panic!("expected an input error, got {other:?}"),
        }
    }

    #[test]
    fn reads_and_writes_the_same() {
        let text = r##"{"iteru":1,"kind":"flowchart","title":"T","config":{"theme":"forest"},
            "direction":"LR","nodes":[{"id":"A","label":"Start","shape":"decision"},{"id":"B"}],
            "edges":[{"from":"A","to":"B","label":"go","line":"dotted","style":{"stroke":{"paint":"#f00"}}}],
            "subgraphs":[{"id":"S","members":["B"]}]}"##;
        let doc = from_json(text, &Limits::default()).unwrap();
        let out = to_json(&doc);
        let again = from_json(&out, &Limits::default()).unwrap();
        assert_eq!(doc, again);
        assert!(out.contains("\"shape\": \"diamond\""));
    }

    #[test]
    fn errors_name_the_place_and_suggest() {
        let p = err(r#"{"iteru":1,"kind":"flowchart","nodes":[{"id":"A","lable":"x"}]}"#);
        assert_eq!(p.path, "/nodes/0/lable");
        assert_eq!(p.message, "unknown field \"lable\"");
        assert_eq!(p.hint.as_deref(), Some("did you mean \"label\"?"));

        let p = err(r#"{"iteru":1,"kind":"flowchart","nodes":[{"id":"A","shape":"diamnd"}]}"#);
        assert_eq!(p.path, "/nodes/0/shape");
        assert_eq!(p.hint.as_deref(), Some("did you mean \"diamond\"?"));

        let p = err(r#"{"iteru":1,"kind":"flowchrat"}"#);
        assert_eq!(p.hint.as_deref(), Some("did you mean \"flowchart\"?"));

        let p = err(r#"{"kind":"flowchart"}"#);
        assert!(p.message.contains("\"iteru\""));

        let p = err("{\n  \"iteru\": 1,\n  oops\n}");
        assert_eq!(p.line, 3);

        let p = err(
            r#"{"iteru":1,"kind":"flowchart","nodes":[{"id":"A"}],"edges":[{"from":"A","to":"C"}]}"#,
        );
        assert_eq!(p.path, "/edges/0/to");
    }

    #[test]
    fn schema_is_valid_json_with_all_kinds() {
        let s: Value = serde_json::from_str(&schema()).unwrap();
        assert_eq!(s["oneOf"].as_array().unwrap().len(), KINDS.len());
        assert!(s["$defs"]["NodeShape"]["enum"].as_array().unwrap().len() > 10);
        assert_eq!(s["oneOf"][0]["properties"]["kind"]["const"], "flowchart");
        let scene: Value = serde_json::from_str(&scene_schema()).unwrap();
        assert!(scene["properties"]["items"].is_object());
    }

    #[test]
    fn deep_nesting_is_refused() {
        let mut text = String::from(r#"{"iteru":1,"kind":"flowchart","config":"#);
        text.push_str(&"[".repeat(200));
        text.push_str(&"]".repeat(200));
        text.push('}');
        assert!(matches!(
            from_json(&text, &Limits::default()),
            Err(Error::Limit(_))
        ));
        let deeper = format!("{}{}", "[".repeat(5000), "]".repeat(5000));
        assert!(matches!(
            from_json(&deeper, &Limits::default()),
            Err(Error::Limit(_))
        ));
    }
}
