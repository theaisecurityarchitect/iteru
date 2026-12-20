//! Reads C4 diagrams in the Mermaid notation.

use std::collections::HashMap;

use super::{Cursor, Marks, accessibility, excerpt, unquote};
use crate::error::{Result, suggest};
use crate::geom::Color;
use crate::limits::Limits;
use crate::model::{
    C4, C4Boundary, C4Class, C4Element, C4Level, C4Relation, C4Shape, C4Towards, C4Type, Diagram,
    Direction, Meta, StrokeParts, Style,
};

const HINT: &str =
    "write lines like: System(id, \"Label\", \"Description\") and Rel(from, to, \"Label\")";

/// The names of the calls, for "did you mean".
const CALLS: &[&str] = &[
    "Person",
    "Person_Ext",
    "System",
    "SystemDb",
    "SystemQueue",
    "System_Ext",
    "SystemDb_Ext",
    "SystemQueue_Ext",
    "Container",
    "ContainerDb",
    "ContainerQueue",
    "Container_Ext",
    "ContainerDb_Ext",
    "ContainerQueue_Ext",
    "Component",
    "ComponentDb",
    "ComponentQueue",
    "Component_Ext",
    "ComponentDb_Ext",
    "ComponentQueue_Ext",
    "Boundary",
    "Enterprise_Boundary",
    "System_Boundary",
    "Container_Boundary",
    "Deployment_Node",
    "Node",
    "Node_L",
    "Node_R",
    "Rel",
    "BiRel",
    "Rel_U",
    "Rel_Up",
    "Rel_D",
    "Rel_Down",
    "Rel_L",
    "Rel_Left",
    "Rel_R",
    "Rel_Right",
    "Rel_Back",
    "RelIndex",
    "UpdateElementStyle",
    "UpdateRelStyle",
    "UpdateBoundaryStyle",
    "UpdateLayoutConfig",
    "AddElementTag",
    "AddPersonTag",
    "AddSystemTag",
    "AddContainerTag",
    "AddComponentTag",
    "AddNodeTag",
    "AddBoundaryTag",
    "AddRelTag",
    "SHOW_LEGEND",
    "SHOW_FLOATING_LEGEND",
    "LAYOUT_WITH_LEGEND",
];

/// The arguments that can be given by name.
const NAMES: &[&str] = &[
    "label",
    "techn",
    "descr",
    "type",
    "link",
    "sprite",
    "tags",
    "index",
    "baseShape",
    "bgColor",
    "fontColor",
    "borderColor",
    "textColor",
    "lineColor",
    "offsetX",
    "offsetY",
    "shadowing",
    "shape",
    "borderStyle",
    "borderThickness",
    "lineStyle",
    "lineThickness",
    "legendText",
    "legendSprite",
    "c4ShapeInRow",
    "c4BoundaryInRow",
];

/// What stands between the brackets of a call.
struct Args<'a> {
    plain: Vec<&'a str>,
    /// `$name="value"`, without the `$`.
    named: Vec<(&'a str, &'a str)>,
}

impl Args<'_> {
    /// The argument with a name, or else the one at a place. Empty texts
    /// count as not given.
    fn get(&self, name: &str, place: usize) -> Option<String> {
        self.named
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| *v)
            .or_else(|| self.plain.get(place).copied())
            .filter(|v| !v.is_empty())
            .map(str::to_string)
    }
}

/// Cuts the inside of the brackets at its commas. `text` starts after the
/// bracket; returns the arguments and what follows the closing bracket.
fn arguments(text: &str) -> std::result::Result<(Args<'_>, &str), &'static str> {
    let mut args = Args {
        plain: Vec::new(),
        named: Vec::new(),
    };
    let mut start = 0;
    let mut quoted = false;
    // Values such as `DashedLine()` have brackets of their own.
    let mut inner = 0usize;
    for (i, ch) in text.char_indices() {
        match ch {
            '"' => quoted = !quoted,
            '(' if !quoted => inner += 1,
            ')' if !quoted && inner > 0 => inner -= 1,
            ',' | ')' if !quoted && inner == 0 => {
                let part = text[start..i].trim();
                start = i + 1;
                if args.plain.len() + args.named.len() >= 32 {
                    return Err("there are too many arguments");
                }
                match part.strip_prefix('$').and_then(|p| p.split_once('=')) {
                    Some((name, value)) => {
                        args.named.push((name.trim(), unquote(value.trim())));
                    }
                    None if ch == ')' && part.is_empty() && args.plain.is_empty() => {}
                    None => args.plain.push(unquote(part)),
                }
                if ch == ')' {
                    return Ok((args, &text[i + 1..]));
                }
            }
            _ => {}
        }
    }
    Err(if quoted {
        "a text is not closed with its quote"
    } else {
        "the brackets are not closed"
    })
}

/// The colours of things with an area, and of lines, in their order.
const AREA: [Option<&str>; 3] = [Some("bgColor"), Some("fontColor"), Some("borderColor")];
const LINE: [Option<&str>; 3] = [None, Some("textColor"), Some("lineColor")];

/// What the name of a call says about an element.
fn element_kind(call: &str) -> Option<(C4Type, C4Shape, bool)> {
    let (base, external) = match call.strip_suffix("_Ext") {
        Some(b) => (b, true),
        None => (call, false),
    };
    let (base, shape) = if let Some(b) = base.strip_suffix("Db") {
        (b, C4Shape::Db)
    } else if let Some(b) = base.strip_suffix("Queue") {
        (b, C4Shape::Queue)
    } else {
        (base, C4Shape::Box)
    };
    let ty = match base {
        "Person" if shape == C4Shape::Box => C4Type::Person,
        "System" => C4Type::System,
        "Container" => C4Type::Container,
        "Component" => C4Type::Component,
        _ => return None,
    };
    Some((ty, shape, external))
}

/// What a call says about colours and lines, as a style, or what is wrong
/// with it. `first` is the place of the first of the colours in `names`: of
/// the area, the text and the line. `behind` has the places of the kind of
/// line and its thickness.
fn style_of(
    args: &Args<'_>,
    names: [Option<&str>; 3],
    first: usize,
    line: &str,
    behind: [usize; 2],
) -> std::result::Result<Style, (String, &'static str)> {
    let mut place = first;
    let mut colour = |name: Option<&str>| {
        let Some(name) = name else { return Ok(None) };
        place += 1;
        match args.get(name, place - 1) {
            Some(c) => match Color::parse(&c) {
                Some(c) => Ok(Some(c)),
                None => Err((
                    format!("\"{}\" is not a colour", excerpt(&c)),
                    "write a name such as red, or #rrggbb",
                )),
            },
            None => Ok(None),
        }
    };
    let (fill, color, paint) = (colour(names[0])?, colour(names[1])?, colour(names[2])?);
    let mut thickness = None;
    if let Some(t) = args.get(&format!("{line}Thickness"), behind[1]) {
        let n = t.trim().trim_end_matches("px").parse::<f64>().ok();
        thickness = n.filter(|n| (0.0..=100.0).contains(n));
        if thickness.is_none() {
            return Err((
                format!("\"{}\" is not a thickness", excerpt(&t)),
                "write a number from 0 to 100",
            ));
        }
    }
    let mut dash = None;
    if let Some(t) = args.get(&format!("{line}Style"), behind[0]) {
        match t.trim().trim_end_matches("()").to_lowercase().as_str() {
            "dashedline" | "dashed" => dash = Some(vec![7.0, 5.0]),
            "dottedline" | "dotted" => dash = Some(vec![2.0, 4.0]),
            "solidline" | "solid" => dash = Some(Vec::new()),
            "boldline" | "bold" => thickness = thickness.or(Some(3.0)),
            _ => {
                return Err((
                    format!("\"{}\" is not a kind of line", excerpt(&t)),
                    "one of SolidLine(), DashedLine(), DottedLine(), BoldLine()",
                ));
            }
        }
    }
    let stroke =
        (paint.is_some() || thickness.is_some() || dash.is_some()).then_some(StrokeParts {
            paint,
            thickness,
            dash,
        });
    Ok(Style {
        fill,
        color,
        stroke,
        ..Style::default()
    })
}

/// No place: the argument can only be given by its name.
const NAMED: usize = usize::MAX;

/// Where the arguments of a call that describes how things look stand, those
/// behind the colours.
struct Places {
    shadow: usize,
    shape: usize,
    icon: usize,
    technology: usize,
    legend: usize,
    legend_icon: usize,
    line: [usize; 2],
}

/// The places for a call such as `AddElementTag` or `UpdateBoundaryStyle`.
fn places(call: &str) -> Places {
    // Shadow, shape, icon, technology (or type), legend and its icon, the
    // kind of line and its thickness.
    let p = match call {
        "AddPersonTag" | "AddSystemTag" => [4, 5, 6, 9, 7, 8, 10, 11],
        "AddBoundaryTag" | "UpdateBoundaryStyle" => [4, 5, 10, 6, 7, 11, 8, 9],
        "AddRelTag" => [NAMED, NAMED, 4, 5, 6, 7, 3, 8],
        "UpdateRelStyle" => [NAMED; 8],
        _ => [4, 5, 6, 7, 8, 9, 10, 11],
    };
    Places {
        shadow: p[0],
        shape: p[1],
        icon: p[2],
        technology: p[3],
        legend: p[4],
        legend_icon: p[5],
        line: [p[6], p[7]],
    }
}

/// Everything a call says about how things look.
fn class_of(
    args: &Args<'_>,
    call: &str,
) -> std::result::Result<(C4Class, Style), (String, &'static str)> {
    let at = places(call);
    let style = match call {
        "AddRelTag" => style_of(args, LINE, 1, "line", at.line)?,
        "UpdateRelStyle" => style_of(args, LINE, 2, "line", at.line)?,
        _ => style_of(args, AREA, 1, "border", at.line)?,
    };
    let shadow = match args.get("shadowing", at.shadow) {
        None => None,
        Some(t) => match t.trim().to_lowercase().as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => {
                return Err((
                    format!("\"{}\" does not say whether there is a shadow", excerpt(&t)),
                    "write true or false",
                ));
            }
        },
    };
    let shape = match args.get("shape", at.shape) {
        None => None,
        Some(t) => match t.trim().trim_end_matches("()").to_lowercase().as_str() {
            "roundedboxshape" | "rounded" => Some(C4Shape::Rounded),
            "eightsidedshape" | "octagon" => Some(C4Shape::Octagon),
            _ => {
                return Err((
                    format!("\"{}\" is not an outline", excerpt(&t)),
                    "one of RoundedBoxShape(), EightSidedShape()",
                ));
            }
        },
    };
    let class = C4Class {
        shape,
        shadow,
        icon: sprite(args.get("sprite", at.icon)),
        technology: (args.get("techn", at.technology)).or_else(|| args.get("type", NAMED)),
        legend: args.get("legendText", at.legend),
        legend_icon: sprite(args.get("legendSprite", at.legend_icon)),
        ..C4Class::default()
    };
    Ok((class, style))
}

/// Puts what is given in the place of what there was.
fn renew<T>(old: &mut Option<T>, new: Option<T>) {
    if new.is_some() {
        *old = new;
    }
}

/// The classes that tags, joined by `+`, name.
fn tags(text: Option<String>) -> Vec<String> {
    let text = text.unwrap_or_default();
    let list = text.split('+').map(str::trim).filter(|t| !t.is_empty());
    list.take(33).map(str::to_string).collect()
}

/// The name of the icon a sprite stands for, without its size and colour.
fn sprite(text: Option<String>) -> Option<String> {
    let text = text?;
    let name = text.split([',', '{']).next()?.trim();
    let name = name.trim_start_matches('&');
    (!name.is_empty()).then(|| name.to_string())
}

#[derive(Clone, Copy)]
enum At {
    Element(usize),
    Boundary(usize),
}

pub(super) fn parse(
    c: &mut Cursor<'_>,
    meta: &mut Meta,
    limits: &Limits,
    marks: &mut Marks,
) -> Result<Diagram> {
    let word = c.take_while(char::is_alphanumeric);
    let mut d = C4 {
        level: C4Level::parse(word).unwrap_or_default(),
        ..C4::default()
    };
    let mut known: HashMap<String, At> = HashMap::new();
    // The boundaries that are open, with where each was opened.
    let mut open: Vec<(usize, usize)> = Vec::new();
    // A boundary whose { is still to come, with where it was written.
    let mut waiting: Option<(usize, usize)> = None;
    // The ends of the relations as written, for the styles.
    let mut ends: Vec<(String, String)> = Vec::new();
    loop {
        c.skip_blank();
        if c.at_end() {
            break;
        }
        let at = c.pos();
        if let Some(b) = waiting.take() {
            if !c.eat("{") {
                return fail(c, b.1, "a { is missing after the boundary".into(), HINT);
            }
            Limits::check(
                "the nesting of boundaries",
                open.len() + 1,
                limits.max_depth,
            )?;
            open.push(b);
            continue;
        }
        if c.eat("}") {
            if open.pop().is_none() {
                return fail(c, at, "this } closes nothing".into(), HINT);
            }
            continue;
        }
        if accessibility(c, meta)? {
            continue;
        }
        let call = c.take_while(|ch| ch.is_alphanumeric() || ch == '_');
        if call == "title" {
            meta.title = Some(c.take_line().trim().to_string());
            continue;
        }
        if call == "direction" {
            let rest = c.take_line().trim();
            let Some(dir) = Direction::parse(rest) else {
                return fail(
                    c,
                    at,
                    format!("\"{}\" is not a direction", excerpt(rest)),
                    "one of TB, BT, LR, RL",
                );
            };
            d.direction = Some(dir);
            continue;
        }
        c.skip_space();
        if call.is_empty() || !c.eat("(") {
            let line = c.line_from(at);
            return fail(
                c,
                at,
                format!("cannot read \"{}\"", excerpt(line.trim())),
                HINT,
            );
        }
        let line = c.rest();
        let line = &line[..line.find('\n').unwrap_or(line.len())];
        let (args, tail) = match arguments(line) {
            Ok(a) => a,
            Err(m) => return fail(c, at, m.into(), HINT),
        };
        // What follows, such as a {, is read next.
        c.set_pos(c.pos() + line.len() - tail.len());
        if CALLS.contains(&call)
            && let Some((name, _)) = args.named.iter().find(|(n, _)| !NAMES.contains(n))
        {
            let hint = suggest(name, NAMES.iter().copied());
            return fail(
                c,
                at,
                format!("{call} has no argument named \"${}\"", excerpt(name)),
                hint.as_deref().unwrap_or(HINT),
            );
        }
        let need = |place: usize| args.plain.get(place).copied().filter(|a| !a.is_empty());

        if let Some((ty, shape, external)) = element_kind(call) {
            let Some(id) = need(0) else {
                return fail(c, at, format!("{call} needs a name"), HINT);
            };
            if known.contains_key(id) {
                return twice(c, at, id);
            }
            let made_with = matches!(ty, C4Type::Container | C4Type::Component);
            let count = d.elements.len() + d.boundaries.len() + 1;
            Limits::check(
                "the number of elements and boundaries",
                count,
                limits.max_nodes,
            )?;
            known.insert(id.to_string(), At::Element(d.elements.len()));
            if let Some((b, _)) = open.last() {
                d.boundaries[*b].members.push(id.to_string());
            }
            marks.at(format!("/elements/{}", d.elements.len()), at);
            d.elements.push(C4Element {
                id: id.to_string(),
                ty,
                shape,
                external,
                label: args.get("label", 1),
                technology: if made_with {
                    args.get("techn", 2)
                } else {
                    args.get("techn", usize::MAX)
                },
                description: args.get("descr", if made_with { 3 } else { 2 }),
                icon: sprite(args.get("sprite", if made_with { 4 } else { 3 })),
                link: args.get("link", if made_with { 6 } else { 5 }),
                classes: tags(args.get("tags", if made_with { 5 } else { 4 })),
                style: Style::default(),
                shadow: None,
                legend: None,
                legend_icon: None,
            });
            continue;
        }
        let deployment = matches!(call, "Deployment_Node" | "Node" | "Node_L" | "Node_R");
        if deployment || call == "Boundary" || call.ends_with("_Boundary") && CALLS.contains(&call)
        {
            let Some(id) = need(0) else {
                return fail(c, at, format!("{call} needs a name"), HINT);
            };
            if known.contains_key(id) {
                return twice(c, at, id);
            }
            let count = d.elements.len() + d.boundaries.len() + 1;
            Limits::check(
                "the number of elements and boundaries",
                count,
                limits.max_nodes,
            )?;
            let ty = match call.strip_suffix("_Boundary") {
                Some(kind) => Some(kind.to_string()),
                None => args.get("type", 2),
            };
            known.insert(id.to_string(), At::Boundary(d.boundaries.len()));
            if let Some((b, _)) = open.last() {
                d.boundaries[*b].members.push(id.to_string());
            }
            marks.at(format!("/boundaries/{}", d.boundaries.len()), at);
            // Where the link stands, behind the tags.
            let behind = match call {
                _ if deployment => 6,
                "Boundary" => 4,
                _ => 3,
            };
            waiting = Some((d.boundaries.len(), at));
            d.boundaries.push(C4Boundary {
                id: id.to_string(),
                label: args.get("label", 1),
                ty,
                deployment,
                description: args.get("descr", if deployment { 3 } else { usize::MAX }),
                icon: sprite(args.get("sprite", if deployment { 4 } else { usize::MAX })),
                link: args.get("link", behind),
                members: Vec::new(),
                classes: tags(args.get("tags", behind - 1)),
                ..Default::default()
            });
            continue;
        }
        if call == "RelIndex" || call == "BiRel" || call == "Rel" || call.starts_with("Rel_") {
            if !CALLS.contains(&call) {
                return unknown(c, at, call);
            }
            // RelIndex has its number in front; the relations are numbered
            // in their order.
            let skip = usize::from(call == "RelIndex");
            let (Some(from), Some(to)) = (need(skip), need(skip + 1)) else {
                return fail(c, at, format!("{call} needs two names"), HINT);
            };
            Limits::check(
                "the number of relations",
                d.relations.len() + 1,
                limits.max_edges,
            )?;
            marks.at(format!("/relations/{}", d.relations.len()), at);
            ends.push((from.to_string(), to.to_string()));
            let back = call == "Rel_Back";
            let (first, second) = if back { (to, from) } else { (from, to) };
            d.relations.push(C4Relation {
                from: first.to_string(),
                to: second.to_string(),
                label: args.get("label", skip + 2),
                technology: args.get("techn", skip + 3),
                description: args.get("descr", skip + 4),
                both_ways: call == "BiRel",
                icon: sprite(args.get("sprite", skip + 5)),
                link: args.get("link", skip + 7),
                towards: match call {
                    "Rel_Back" | "Rel_U" | "Rel_Up" => C4Towards::Back,
                    "Rel_L" | "Rel_Left" => C4Towards::Left,
                    "Rel_R" | "Rel_Right" => C4Towards::Right,
                    _ => C4Towards::Any,
                },
                offset: None,
                classes: tags(args.get("tags", skip + 6)),
                ..Default::default()
            });
            continue;
        }
        match call {
            "UpdateElementStyle" | "UpdateBoundaryStyle" => {
                let Some(id) = need(0) else {
                    return fail(c, at, format!("{call} needs a name"), HINT);
                };
                let (class, style) = match class_of(&args, call) {
                    Ok(s) => s,
                    Err((m, hint)) => return fail(c, at, m, hint),
                };
                match known.get(id) {
                    Some(At::Element(i)) => {
                        let e = &mut d.elements[*i];
                        e.style.apply(&style);
                        // A cylinder says what it is and stays one.
                        if let (Some(s), false) =
                            (class.shape, matches!(e.shape, C4Shape::Db | C4Shape::Queue))
                        {
                            e.shape = s;
                        }
                        renew(&mut e.shadow, class.shadow);
                        renew(&mut e.icon, class.icon);
                        renew(&mut e.technology, class.technology);
                        renew(&mut e.legend, class.legend);
                        renew(&mut e.legend_icon, class.legend_icon);
                    }
                    Some(At::Boundary(i)) => {
                        let b = &mut d.boundaries[*i];
                        b.style.apply(&style);
                        b.shape = class.shape.unwrap_or(b.shape);
                        renew(&mut b.shadow, class.shadow);
                        renew(&mut b.icon, class.icon);
                        renew(&mut b.ty, class.technology);
                        renew(&mut b.legend, class.legend);
                        renew(&mut b.legend_icon, class.legend_icon);
                    }
                    None => {
                        let hint = suggest(id, known.keys().map(String::as_str));
                        return fail(
                            c,
                            at,
                            format!("there is no element or boundary named \"{}\"", excerpt(id)),
                            hint.as_deref()
                                .unwrap_or("write the style after what it is for"),
                        );
                    }
                }
            }
            "UpdateRelStyle" => {
                let (Some(from), Some(to)) = (need(0), need(1)) else {
                    return fail(c, at, format!("{call} needs two names"), HINT);
                };
                let (class, style) = match class_of(&args, call) {
                    Ok(s) => s,
                    Err((m, hint)) => return fail(c, at, m, hint),
                };
                let mut offset = None;
                for (i, name) in ["offsetX", "offsetY"].into_iter().enumerate() {
                    let Some(t) = args.get(name, 4 + i) else {
                        continue;
                    };
                    let n = t.trim().trim_end_matches("px").parse::<f64>().ok();
                    let Some(n) = n.filter(|n| n.is_finite()) else {
                        let m = format!("\"{}\" is not a number", excerpt(&t));
                        return fail(c, at, m, "write it like $offsetX=\"-40\"");
                    };
                    offset.get_or_insert([0.0; 2])[i] = n;
                }
                let mut found = false;
                for (r, _) in d
                    .relations
                    .iter_mut()
                    .zip(&ends)
                    .filter(|(_, (a, b))| a == from && b == to)
                {
                    r.style.apply(&style);
                    renew(&mut r.icon, class.icon.clone());
                    renew(&mut r.technology, class.technology.clone());
                    renew(&mut r.legend, class.legend.clone());
                    renew(&mut r.legend_icon, class.legend_icon.clone());
                    r.offset = offset.or(r.offset);
                    found = true;
                }
                if !found {
                    return fail(
                        c,
                        at,
                        format!(
                            "there is no relation from \"{}\" to \"{}\"",
                            excerpt(from),
                            excerpt(to)
                        ),
                        "write the style after the relation it is for",
                    );
                }
            }
            "UpdateLayoutConfig" => {
                for (name, place, slot) in [
                    ("c4ShapeInRow", 0, &mut d.columns),
                    ("c4BoundaryInRow", 1, &mut d.boundary_columns),
                ] {
                    let Some(t) = args.get(name, place) else {
                        continue;
                    };
                    let n = t.trim().parse::<u32>().ok();
                    let Some(n) = n.filter(|n| (1..=1000).contains(n)) else {
                        let m = format!("\"{}\" is not a number from 1 to 1000", excerpt(&t));
                        return fail(c, at, m, "write it like $c4ShapeInRow=\"3\"");
                    };
                    *slot = Some(n);
                }
            }
            "SHOW_LEGEND" | "SHOW_FLOATING_LEGEND" | "LAYOUT_WITH_LEGEND" => {
                d.legend = Some(true);
            }
            _ if CALLS.contains(&call) => {
                // What is left are the calls that describe a tag.
                let Some(name) = need(0) else {
                    return fail(c, at, format!("{call} needs a name"), HINT);
                };
                let (new, style) = match class_of(&args, call) {
                    Ok(s) => s,
                    Err((m, hint)) => return fail(c, at, m, hint),
                };
                Limits::check("the number of classes", d.classes.len(), limits.max_nodes)?;
                let class = d.classes.entry(name.to_string()).or_default();
                class.apply(&style);
                renew(&mut class.shape, new.shape);
                renew(&mut class.shadow, new.shadow);
                renew(&mut class.icon, new.icon);
                renew(&mut class.technology, new.technology);
                renew(&mut class.legend, new.legend);
                renew(&mut class.legend_icon, new.legend_icon);
            }
            _ => return unknown(c, at, call),
        }
    }
    if let Some((_, at)) = waiting {
        return fail(c, at, "a { is missing after the boundary".into(), HINT);
    }
    if let Some((_, at)) = open.pop() {
        return fail(c, at, "the boundary is not closed".into(), "end it with }");
    }
    Ok(Diagram::C4(d))
}

fn twice<T>(c: &mut Cursor<'_>, at: usize, id: &str) -> Result<T> {
    fail(
        c,
        at,
        format!("the name \"{}\" is used twice", excerpt(id)),
        "give every element and boundary its own name",
    )
}

fn unknown<T>(c: &mut Cursor<'_>, at: usize, call: &str) -> Result<T> {
    let hint = suggest(call, CALLS.iter().copied());
    fail(
        c,
        at,
        format!("\"{}\" is not a word of a C4 diagram", excerpt(call)),
        hint.as_deref().unwrap_or(HINT),
    )
}

/// Refuses the text, pointing at the line that starts at `at`.
fn fail<T>(c: &mut Cursor<'_>, at: usize, message: String, hint: &str) -> Result<T> {
    c.set_pos(at);
    c.fail(message, Some(hint))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse as read;

    fn c4(src: &str) -> C4 {
        match read(src, &Limits::default()).unwrap().diagram {
            Diagram::C4(d) => d,
            other => panic!("not a C4 diagram: {other:?}"),
        }
    }

    #[test]
    fn reads_elements_boundaries_relations_and_styles() {
        let d = c4(
            "C4Container\n title My system\n Person_Ext(p, \"A person, outside\", $descr=\"Uses (it)\", $link=\"https://example.org\")\n System_Boundary(b, \"Inner\") {\n  ContainerDb(db, \"Data\", \"SQL\", \"Keeps it\")\n  Container_Boundary(x, \"X\")\n  {\n   ComponentQueue_Ext(q, \"Q\")\n  }\n }\n Deployment_Node(n, \"Server\", \"Linux\", \"In the cellar\") { System(s, \"S\", \"does\") }\n Rel(p, db, \"Reads\", \"HTTPS\")\n BiRel(q, db, \"\")\n Rel_Back(s, db, \"Tells\")\n Rel_U(s, p, \"Up\")\n UpdateElementStyle(p, $fontColor=\"red\", $bgColor=\"grey\", $borderColor=\"blue\")\n UpdateRelStyle(s, db, $lineColor=\"green\", $offsetX=\"-5\")\n UpdateLayoutConfig($c4ShapeInRow=\"3\", $c4BoundaryInRow=\"1\")\n",
        );
        assert_eq!(d.level, C4Level::Container);
        let p = &d.elements[0];
        assert_eq!((p.ty, p.external), (C4Type::Person, true));
        assert_eq!(p.label.as_deref(), Some("A person, outside"));
        assert_eq!(p.description.as_deref(), Some("Uses (it)"));
        assert_eq!(p.link.as_deref(), Some("https://example.org"));
        assert!(p.style.fill.is_some() && p.style.color.is_some());
        let db = &d.elements[1];
        assert_eq!(
            (db.shape, db.technology.as_deref()),
            (C4Shape::Db, Some("SQL"))
        );
        assert_eq!(d.elements[2].shape, C4Shape::Queue);
        assert!(d.elements[2].external);
        let members: Vec<_> = d.boundaries.iter().map(|b| b.members.join(",")).collect();
        assert_eq!(members, ["db,x", "q", "s"]);
        assert_eq!(d.boundaries[0].ty.as_deref(), Some("System"));
        assert!(d.boundaries[2].deployment);
        assert_eq!(d.boundaries[2].ty.as_deref(), Some("Linux"));
        assert_eq!(d.relations[0].technology.as_deref(), Some("HTTPS"));
        assert!(d.relations[1].both_ways && d.relations[1].label.is_none());
        let back = &d.relations[2];
        assert_eq!((back.from.as_str(), back.to.as_str()), ("db", "s"));
        assert_eq!(back.towards, C4Towards::Back);
        assert!(back.style.stroke.is_some());
        assert_eq!(d.relations[3].towards, C4Towards::Back);
    }

    #[test]
    fn says_what_is_wrong() {
        for (body, word, line) in [
            ("Sytem(a, \"A\")", "did you mean", "line 2"),
            ("System(a, \"A\"", "not closed", "line 2"),
            ("System(a, \"A)", "quote", "line 2"),
            ("System()", "needs a name", "line 2"),
            ("System(a)\nSystem(a)", "used twice", "line 3"),
            ("Boundary(b, \"B\")\nSystem(a)", "{ is missing", "line 2"),
            ("Boundary(b, \"B\")", "{ is missing", "line 2"),
            ("Boundary(b, \"B\") {\nSystem(a)", "not closed", "line 2"),
            ("}", "closes nothing", "line 2"),
            ("System(a)\nRel(a)", "two names", "line 3"),
            (
                "System(a)\nRel(a, b, \"x\")",
                "no element or boundary",
                "line 3",
            ),
            (
                "UpdateElementStyle(a, $bgColor=\"red\")",
                "no element",
                "line 2",
            ),
            ("System(a)\nUpdateRelStyle(a, a)", "no relation", "line 3"),
            ("hello there", "cannot read", "line 2"),
        ] {
            let src = format!("C4Context\n{body}");
            let e = read(&src, &Limits::default()).unwrap_err().to_string();
            assert!(e.contains(word) && e.contains(line), "{src}: {e}");
        }
    }
}
