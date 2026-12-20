//! Writes a scene as SVG.
//!
//! The SVG holds shapes, text and whole pictures only: no script, no style
//! sheet, and no outside reference unless links are asked for. Every piece of text from the diagram is escaped.

use std::fmt::Write as _;

use crate::font::{Fonts, honest, turns};
use crate::geom::Color;
use crate::model::Motion;
use crate::scene::{Anchor, Geom, Group, Item, Role, Scene, Seg, Shape, Stroke, TextLine};

/// Writes a number briefly and the same on every machine.
fn num(out: &mut String, v: f64) {
    if !v.is_finite() {
        out.push('0');
        return;
    }
    // Nothing in a picture is this far out; beyond it the digits would only
    // fill the file.
    let v = v.clamp(-1.0e12, 1.0e12);
    let r = (v * 1000.0).round() / 1000.0;
    if r == r.trunc() && r.abs() < 1e15 {
        let _ = write!(out, "{}", r as i64);
    } else {
        let s = format!("{r:.3}");
        out.push_str(s.trim_end_matches('0').trim_end_matches('.'));
    }
}

/// Escapes text for element content and attribute values, and drops
/// characters XML does not allow.
pub fn escape(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '\t' | '\n' | '\r' | '\u{2028}' | '\u{2029}' => out.push(' '),
            c if (c as u32) < 0x20 || c == '\u{fffe}' || c == '\u{ffff}' => {}
            // Control characters, and the characters that turn the
            // direction of the text that follows them around: they could
            // make a text read as something it is not.
            '\u{7f}'..='\u{9f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => {}
            c => out.push(c),
        }
    }
}

fn attr(out: &mut String, name: &str, v: f64) {
    out.push(' ');
    out.push_str(name);
    out.push_str("=\"");
    num(out, v);
    out.push('"');
}

fn color_attr(out: &mut String, name: &str, c: Color) {
    let _ = write!(out, " {name}=\"{}\"", c.to_hex());
    if c.a != 255 {
        out.push(' ');
        out.push_str(name);
        out.push_str("-opacity=\"");
        // To two places: a colour has 256 steps of opacity, and 0.5 that
        // was asked for should not come out as 0.502.
        num(out, (c.alpha() * 100.0).round() / 100.0);
        out.push('"');
    }
}

fn paint(out: &mut String, fill: Option<Color>, stroke: Option<&Stroke>) {
    match fill {
        Some(c) => color_attr(out, "fill", c),
        None => out.push_str(" fill=\"none\""),
    }
    if let Some(s) = stroke {
        color_attr(out, "stroke", s.paint);
        attr(out, "stroke-width", s.thickness);
        let pattern = s.pattern();
        if !pattern.is_empty() {
            out.push_str(" stroke-dasharray=\"");
            for (i, d) in pattern.iter().enumerate() {
                if i > 0 {
                    out.push(' ');
                }
                num(out, *d);
            }
            out.push('"');
        }
        if s.round {
            out.push_str(" stroke-linecap=\"round\" stroke-linejoin=\"round\"");
        }
    }
}

fn points(out: &mut String, pts: &[crate::geom::Point]) {
    out.push_str(" points=\"");
    for (i, p) in pts.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        num(out, p.x);
        out.push(',');
        num(out, p.y);
    }
    out.push('"');
}

/// A picture, stretched to its box, with the whole file in it.
fn picture(out: &mut String, s: &Shape, p: &crate::picture::Picture) {
    let Some(r) = s.geom.bounds() else {
        return;
    };
    out.push_str("<image");
    if p.turn() == 1 {
        attr(out, "x", r.x);
        attr(out, "y", r.y);
        attr(out, "width", r.w);
        attr(out, "height", r.h);
    } else {
        // The stored picture is one wide and one high, and is turned into its
        // place: x = a·u + c·v + e, y = b·u + d·v + f.
        let m: [f64; 6] = match p.turn() {
            2 => [-1.0, 0.0, 0.0, 1.0, 1.0, 0.0],
            3 => [-1.0, 0.0, 0.0, -1.0, 1.0, 1.0],
            4 => [1.0, 0.0, 0.0, -1.0, 0.0, 1.0],
            5 => [0.0, 1.0, 1.0, 0.0, 0.0, 0.0],
            6 => [0.0, 1.0, -1.0, 0.0, 1.0, 0.0],
            7 => [0.0, -1.0, -1.0, 0.0, 1.0, 1.0],
            _ => [0.0, -1.0, 1.0, 0.0, 0.0, 1.0],
        };
        attr(out, "width", 1.0);
        attr(out, "height", 1.0);
        out.push_str(" transform=\"matrix(");
        for (i, v) in m.into_iter().enumerate() {
            let (long, from) = if i % 2 == 0 { (r.w, r.x) } else { (r.h, r.y) };
            if i > 0 {
                out.push(' ');
            }
            num(out, v * long + if i > 3 { from } else { 0.0 });
        }
        out.push_str(")\"");
    }
    out.push_str(" preserveAspectRatio=\"none\" href=\"");
    out.push_str(&p.plain_uri());
    out.push_str("\"/>");
}

fn shape(out: &mut String, s: &Shape) {
    match &s.geom {
        Geom::Rect {
            x,
            y,
            width,
            height,
            radius,
        } => {
            out.push_str("<rect");
            attr(out, "x", *x);
            attr(out, "y", *y);
            attr(out, "width", *width);
            attr(out, "height", *height);
            if *radius > 0.0 {
                attr(out, "rx", *radius);
                attr(out, "ry", *radius);
            }
        }
        Geom::Ellipse { center, rx, ry } => {
            out.push_str("<ellipse");
            attr(out, "cx", center.x);
            attr(out, "cy", center.y);
            attr(out, "rx", *rx);
            attr(out, "ry", *ry);
        }
        Geom::Line { from, to } => {
            out.push_str("<line");
            attr(out, "x1", from.x);
            attr(out, "y1", from.y);
            attr(out, "x2", to.x);
            attr(out, "y2", to.y);
        }
        Geom::Polygon { points: pts } => {
            out.push_str("<polygon");
            points(out, pts);
        }
        Geom::Polyline { points: pts } => {
            out.push_str("<polyline");
            points(out, pts);
        }
        Geom::Path { segments } => {
            out.push_str("<path d=\"");
            for seg in segments {
                let pt = |out: &mut String, p: &crate::geom::Point| {
                    num(out, p.x);
                    out.push(',');
                    num(out, p.y);
                };
                match seg {
                    Seg::Move(p) => {
                        out.push('M');
                        pt(out, p);
                    }
                    Seg::Line(p) => {
                        out.push('L');
                        pt(out, p);
                    }
                    Seg::Quad(a, p) => {
                        out.push('Q');
                        pt(out, a);
                        out.push(' ');
                        pt(out, p);
                    }
                    Seg::Cubic(a, b, p) => {
                        out.push('C');
                        pt(out, a);
                        out.push(' ');
                        pt(out, b);
                        out.push(' ');
                        pt(out, p);
                    }
                    Seg::Close => out.push('Z'),
                }
            }
            out.push('"');
        }
    }
    paint(out, s.fill, s.stroke.as_ref());
    out.push_str("/>");
}

fn text(out: &mut String, t: &TextLine) {
    out.push_str("<text xml:space=\"preserve\"");
    attr(out, "x", t.x);
    attr(out, "y", t.y);
    attr(out, "font-size", t.size);
    match t.anchor {
        Anchor::Start => {}
        Anchor::Middle => out.push_str(" text-anchor=\"middle\""),
        Anchor::End => out.push_str(" text-anchor=\"end\""),
    }
    if t.runs.iter().any(|r| turns(&r.text)) {
        // The first letter says which way the line goes, as Iteru sets it.
        out.push_str(" unicode-bidi=\"plaintext\"");
    }
    if t.rotate != 0.0 {
        out.push_str(" transform=\"rotate(");
        num(out, t.rotate);
        out.push(' ');
        num(out, t.x);
        out.push(' ');
        num(out, t.y);
        out.push_str(")\"");
    }
    // One look for the whole line goes on the element itself.
    let uniform = t.runs.len() == 1;
    let fonts = Fonts::get();
    let look = |out: &mut String, r: &crate::scene::TextRun| {
        color_attr(out, "fill", r.color);
        if r.bold {
            out.push_str(" font-weight=\"bold\"");
        }
        if r.italic {
            out.push_str(" font-style=\"italic\"");
        }
        match (r.underline, r.strike) {
            (true, true) => out.push_str(" text-decoration=\"underline line-through\""),
            (true, false) => out.push_str(" text-decoration=\"underline\""),
            (false, true) => out.push_str(" text-decoration=\"line-through\""),
            (false, false) => {}
        }
    };
    let words = |out: &mut String, r: &crate::scene::TextRun| {
        for (part, family) in fonts.named_parts(&r.text, r.bold) {
            match family {
                None => escape(out, part),
                Some(name) => {
                    let _ = write!(
                        out,
                        "<tspan font-family=\"'{name}', {}\">",
                        fonts.svg_family()
                    );
                    escape(out, part);
                    out.push_str("</tspan>");
                }
            }
        }
    };
    if uniform {
        look(out, &t.runs[0]);
        out.push('>');
        words(out, &t.runs[0]);
    } else {
        out.push('>');
        for r in &t.runs {
            out.push_str("<tspan");
            look(out, r);
            out.push('>');
            words(out, r);
            out.push_str("</tspan>");
        }
    }
    out.push_str("</text>");
}

fn role_class(r: Role) -> &'static str {
    match r {
        Role::Node => "node",
        Role::Edge => "edge",
        Role::EdgeLabel => "edge-label",
        Role::Cluster => "cluster",
        Role::Note => "note",
        Role::Title => "title",
        Role::Other => "",
    }
}

/// What an SVG may hold besides the drawing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SvgOptions {
    /// Links of nodes and the like can be followed. Only `http`, `https` and
    /// `mailto` addresses are written, and they open in a new window that
    /// learns nothing of the page the picture is on. Switch this on only
    /// where whoever looks at the picture may be sent to where its author
    /// wants.
    pub links: bool,
}

fn group(out: &mut String, g: &Group, depth: usize, links: bool) {
    // A link does not stand in a link. A scene may come from elsewhere, so
    // the address is looked at again.
    let link = g.link.as_ref().filter(|_| links);
    let link = crate::render::draw::safe_link(link);
    if let Some(link) = &link {
        out.push_str("<a href=\"");
        escape(out, link);
        out.push_str("\" target=\"_blank\" rel=\"noopener noreferrer\">");
    }
    out.push_str("<g");
    let class = role_class(g.role);
    if !class.is_empty() {
        let _ = write!(out, " class=\"{class}\"");
    }
    if let Some(id) = &g.id {
        out.push_str(" data-id=\"");
        escape(out, id);
        out.push('"');
    }
    if let Some(from) = &g.from {
        out.push_str(" data-from=\"");
        escape(out, from);
        out.push('"');
    }
    if let Some(to) = &g.to {
        out.push_str(" data-to=\"");
        escape(out, to);
        out.push('"');
    }
    out.push('>');
    if let Some(tip) = &g.tooltip {
        out.push_str("<title>");
        escape(out, &honest(tip));
        out.push_str("</title>");
    }
    if let Some(motion) = g.motion {
        moving(out, &g.items, motion);
    }
    items(out, &g.items, depth + 1, links && link.is_none());
    out.push_str("</g>");
    if link.is_some() {
        out.push_str("</a>");
    }
}

/// Lets the dashes of the lines in a group move towards their ends, again
/// and again by one dash and one gap.
fn moving(out: &mut String, list: &[Item], motion: Motion) {
    let period = list.iter().find_map(|i| match i {
        Item::Shape(s) => {
            let dash = &s.stroke.as_ref()?.dash;
            let all: f64 = dash.iter().sum();
            // An odd list is gone through twice before it starts again.
            let all = if dash.len() % 2 == 1 { 2.0 * all } else { all };
            (all.is_finite() && all > 0.0).then_some(all)
        }
        _ => None,
    });
    let Some(period) = period else { return };
    let speed = match motion {
        Motion::Slow => 18.0,
        Motion::Fast => 45.0,
    };
    out.push_str("<animate attributeName=\"stroke-dashoffset\" from=\"");
    num(out, period);
    out.push_str("\" to=\"0\" dur=\"");
    num(out, (period / speed).clamp(0.05, 100.0));
    out.push_str("s\" repeatCount=\"indefinite\"/>");
}

fn items(out: &mut String, list: &[Item], depth: usize, links: bool) {
    // Scenes built by Iteru are shallow; a hand-made one is cut off rather
    // than allowed to exhaust the stack.
    if depth > 64 {
        return;
    }
    for item in list {
        match item {
            Item::Group(g) => group(out, g, depth, links),
            Item::Shape(s) => {
                let Some(p) = &s.picture else {
                    shape(out, s);
                    continue;
                };
                if s.fill.is_some() || s.stroke.is_some() {
                    shape(out, s);
                }
                picture(out, s, p);
            }
            Item::Text(t) => {
                if !t.runs.is_empty() {
                    text(out, t);
                }
            }
        }
    }
}

/// Letters that belong to a title and a description, so that the names they
/// get are not used twice when several pictures stand in one page.
fn mark_of(scene: &Scene) -> String {
    let texts = [&scene.title, &scene.description];
    let all = texts
        .into_iter()
        .flat_map(|t| t.iter().flat_map(|t| t.bytes()).chain([0]));
    // FNV-1a: short, and the same on every machine.
    let hash = all.fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

/// The scene as an SVG document.
pub fn to_svg(scene: &Scene, options: SvgOptions) -> String {
    let mut out = String::with_capacity(4096);
    out.push_str("<svg xmlns=\"http://www.w3.org/2000/svg\"");
    attr(&mut out, "width", scene.width);
    attr(&mut out, "height", scene.height);
    out.push_str(" viewBox=\"0 0 ");
    num(&mut out, scene.width);
    out.push(' ');
    num(&mut out, scene.height);
    out.push('"');
    let _ = write!(out, " font-family=\"{}\"", Fonts::get().svg_family());
    // What is one picture to a reader has nothing in it that can be reached.
    if !options.links {
        out.push_str(" role=\"img\"");
    }
    if !scene.kind.is_empty() {
        out.push_str(" aria-roledescription=\"");
        escape(&mut out, &scene.kind);
        out.push('"');
    }
    let mark = mark_of(scene);
    if scene.title.is_some() {
        let _ = write!(out, " aria-labelledby=\"iteru-title-{mark}\"");
    }
    if scene.description.is_some() {
        let _ = write!(out, " aria-describedby=\"iteru-desc-{mark}\"");
    }

    out.push('>');
    if let Some(t) = &scene.title {
        let _ = write!(out, "<title id=\"iteru-title-{mark}\">");
        escape(&mut out, &honest(t));
        out.push_str("</title>");
    }
    if let Some(d) = &scene.description {
        let _ = write!(out, "<desc id=\"iteru-desc-{mark}\">");
        escape(&mut out, &honest(d));
        out.push_str("</desc>");
    }
    if let Some(bg) = scene.background {
        out.push_str("<rect width=\"100%\" height=\"100%\"");
        color_attr(&mut out, "fill", bg);
        out.push_str("/>");
    }
    items(&mut out, &scene.items, 0, options.links);
    out.push_str("</svg>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_short() {
        let mut s = String::new();
        for v in [1.0, 0.5, -0.0004, 12.3456, f64::NAN, 100.10] {
            num(&mut s, v);
            s.push(' ');
        }
        assert_eq!(s, "1 0.5 0 12.346 0 100.1 ");
    }

    #[test]
    fn text_is_escaped() {
        let mut s = String::new();
        escape(&mut s, "<script>&\"'\u{0}\u{1b}</script>");
        assert_eq!(s, "&lt;script&gt;&amp;&quot;&#39;&lt;/script&gt;");
    }
}
