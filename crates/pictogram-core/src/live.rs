//! Folders that follow Plasma's accent color by themselves.
//!
//! KDE's icon loader swaps the style sheet called `current-color-scheme` for
//! one with the user's colors. A shape filled with `currentColor` and given the
//! class `ColorScheme-Accent` then takes the accent. Other desktops use the
//! style sheet as it is in the file, so the same icon keeps its color there.
//!
//! Only one color is live. Lighter shades are drawn as that color with a
//! see-through layer of white on top.

use std::collections::HashMap;

use roxmltree::{Document, Node, ParsingOptions};

use crate::{
    build::{closing, split_outside_brackets, without_comments},
    recolor::{rgb, shades, whole_hex},
    Accent,
};

const SHEET: &str = "current-color-scheme";
const SHAPES: [&str; 8] = ["use", "path", "rect", "circle", "ellipse", "polygon", "polyline", "line"];
/// Things drawn elsewhere, or not at all.
const NOT_DRAWN: [&str; 10] = ["defs", "clipPath", "mask", "symbol", "pattern", "marker", "style", "metadata", "linearGradient", "radialGradient"];
/// What applies to a shape as a whole rather than to its fill.
const OUTER: [&str; 6] = ["transform", "opacity", "filter", "mask", "clip-path", "mix-blend-mode"];

type Styles = HashMap<String, Vec<(String, String)>>;

/// The folder, changed to follow the accent on KDE. `None` if nothing in it
/// has the accent's shades, or if it is drawn in a way this can't take apart.
pub(crate) fn make_live(svg: &str, accent: &Accent) -> Option<String> {
    let doc = Document::parse_with_options(svg, ParsingOptions { allow_dtd: true, ..Default::default() }).ok()?;
    if svg.contains(SHEET) {
        return None;
    }
    let mut live = Live { svg, accent, styles: class_styles(&doc)?, edits: Vec::new(), gradients: String::new(), count: 0, doc: &doc };
    live.visit(doc.root_element())?;
    if live.edits.is_empty() {
        return None;
    }
    let root = doc.root_element();
    let start = root.first_child()?.range().start;
    let head = format!("<defs><style type=\"text/css\" id=\"{SHEET}\">.ColorScheme-Accent {{ color:{}; }}</style>{}</defs>", accent.main, live.gradients);
    let mut out = String::with_capacity(svg.len() * 2);
    out.push_str(&svg[..start]);
    out.push_str(&head);
    let mut done = start;
    for (range, new) in &live.edits {
        out.push_str(&svg[done..range.start]);
        out.push_str(new);
        done = range.end;
    }
    out.push_str(&svg[done..]);
    Document::parse_with_options(&out, ParsingOptions { allow_dtd: true, ..Default::default() }).ok()?;
    Some(out)
}

/// The rules of the drawing's own style sheets. Only plain classes are
/// understood; anything else could say something about any shape.
fn class_styles(doc: &Document) -> Option<Styles> {
    let mut styles = Styles::new();
    for node in doc.descendants().filter(|n| n.has_tag_name(("http://www.w3.org/2000/svg", "style"))) {
        let text: String = node.children().filter_map(|c| c.text()).collect();
        let css = without_comments(&text);
        let mut rest = css.as_str();
        while let Some(open) = rest.find('{') {
            let after = &rest[open + 1..];
            let end = closing(after);
            for selector in rest[..open].split(',') {
                let class = selector.trim().strip_prefix('.')?;
                if !class.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_')) {
                    return None;
                }
                styles.entry(class.to_owned()).or_default().extend(declarations(&after[..end]));
            }
            rest = after.get(end + 1..).unwrap_or("");
        }
    }
    Some(styles)
}

pub(crate) fn declarations(text: &str) -> Vec<(String, String)> {
    let parts = split_outside_brackets(text, ';').into_iter().filter_map(|p| p.split_once(':'));
    parts.map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned())).collect()
}

enum Paint {
    /// How much white goes on top.
    Flat(f64),
    /// The gradient's id, and how much white at each of its stops.
    Gradient(String, Vec<f64>),
}

struct Live<'a> {
    svg: &'a str,
    doc: &'a Document<'a>,
    accent: &'a Accent,
    styles: Styles,
    edits: Vec<(std::ops::Range<usize>, String)>,
    gradients: String,
    count: usize,
}

impl Live<'_> {
    fn visit(&mut self, node: Node) -> Option<()> {
        let name = node.tag_name().name();
        if !node.is_element() || NOT_DRAWN.contains(&name) {
            return Some(());
        }
        let is_shape = SHAPES.contains(&name);
        if is_shape || name == "text" {
            let fill = self.paint(node, "fill")?;
            let stroke = self.paint(node, "stroke")?;
            if fill.is_some() || stroke.is_some() {
                // Others may draw this shape again by its id, which goes away.
                let is_drawn_again = node.attribute("id").is_some_and(|id| ["\"", "'", ")"].iter().any(|end| self.svg.contains(&format!("#{id}{end}"))));
                if !is_shape || is_drawn_again || (name == "use" && !self.is_plain_use(node)) {
                    return None;
                }
                let new = self.redraw(node, fill, stroke)?;
                self.edits.push((node.range(), new));
            }
            return Some(());
        }
        node.children().try_for_each(|child| self.visit(child))
    }

    /// An element's own value: `style` first, then classes, then attributes.
    fn own(&self, node: Node, name: &str) -> Option<String> {
        let last = |list: &[(String, String)]| list.iter().rev().find(|(k, _)| k == name).map(|(_, v)| v.clone());
        node.attribute("style")
            .and_then(|s| last(&declarations(s)))
            .or_else(|| node.attribute("class")?.split_whitespace().rev().find_map(|c| last(self.styles.get(c)?)))
            .or_else(|| node.attribute(name).map(str::to_owned))
    }

    fn inherited(&self, node: Node, name: &str) -> Option<String> {
        node.ancestors().filter(Node::is_element).find_map(|n| self.own(n, name).filter(|v| v != "inherit"))
    }

    fn number(&self, node: Node, name: &str) -> Option<f64> {
        self.inherited(node, name).map_or(Some(1.0), |v| v.parse().ok())
    }

    /// `Some(None)` is a paint that has nothing to do with the accent.
    #[allow(clippy::option_option)]
    fn paint(&self, node: Node, name: &str) -> Option<Option<Paint>> {
        let Some(value) = self.inherited(node, name) else { return Some(None) };
        if let Some(color) = whole_hex(&value) {
            return Some(self.white(&color).map(Paint::Flat));
        }
        let Some(id) = value.strip_prefix("url(#").and_then(|v| v.split_once(')')).map(|(id, _)| id) else { return Some(None) };
        let Some(gradient) = self.doc.descendants().find(|n| n.attribute("id") == Some(id)) else { return Some(None) };
        let stops: Vec<_> = gradient.children().filter(|c| c.tag_name().name() == "stop").collect();
        let white: Vec<_> = stops.iter().map(|s| self.own(*s, "stop-color").and_then(|c| self.white(&whole_hex(&c)?))).collect();
        if white.iter().all(Option::is_none) {
            return Some(None);
        }
        // A gradient from the accent to something else has no live form.
        let solid = stops.iter().all(|s| self.own(*s, "stop-opacity").is_none_or(|o| o == "1"));
        let white = white.into_iter().collect::<Option<Vec<_>>>().filter(|_| solid)?;
        Some(Some(Paint::Gradient(id.to_owned(), white)))
    }

    /// How much white turns the accent into this color, if it is one of its shades.
    fn white(&self, color: &str) -> Option<f64> {
        if !shades(self.accent.main, self.accent.light).iter().any(|s| s == color) {
            return None;
        }
        let (from, to) = (rgb(self.accent.main).map(f64::from), rgb(color).map(f64::from));
        let (mut a, mut b) = (0.0, 0.0);
        for (from, to) in from.into_iter().zip(to) {
            a += (to - from) * (255.0 - from);
            b += (255.0 - from).powi(2);
        }
        let share = if b > 0.0 { (a / b).clamp(0.0, 1.0) } else { 0.0 };
        Some((share * 1000.0).round() / 1000.0)
    }

    /// Whether what `use` shows leaves its paint open.
    fn is_plain_use(&self, node: Node) -> bool {
        let target = node.attributes().find(|a| a.name() == "href").and_then(|a| a.value().strip_prefix('#'));
        let Some(target) = target.and_then(|id| self.doc.descendants().find(|n| n.attribute("id") == Some(id))) else { return false };
        let paints = ["fill", "stroke", "fill-opacity", "stroke-opacity", "color"];
        target.tag_name().name() != "use" && SHAPES.contains(&target.tag_name().name()) && paints.iter().all(|p| self.own(target, p).is_none())
    }

    fn redraw(&mut self, node: Node, fill: Option<Paint>, stroke: Option<Paint>) -> Option<String> {
        if node.children().any(|c| c.is_element() && !matches!(c.tag_name().name(), "title" | "desc")) {
            return None;
        }
        let has = |live: &Self, name: &str, default: &str| live.inherited(node, name).unwrap_or_else(|| default.to_owned()) != "none";
        let (has_fill, has_stroke) = (has(self, "fill", "black"), has(self, "stroke", "none"));
        let (fill_opacity, stroke_opacity) = (self.number(node, "fill-opacity")?, self.number(node, "stroke-opacity")?);
        if has_fill && has_stroke && (fill_opacity < 1.0 || stroke_opacity < 1.0) {
            return None;
        }
        let mut opacity = self.own(node, "opacity").map_or(Some(1.0), |v| v.parse().ok())?;
        opacity *= if has_fill { fill_opacity } else { stroke_opacity };

        let tag = node.tag_name().name();
        let mut outer = String::from("<g");
        if opacity < 1.0 {
            outer.push_str(&format!(" opacity=\"{opacity}\""));
        }
        for name in OUTER.iter().filter(|n| **n != "opacity") {
            if let Some(value) = self.own(node, name) {
                outer.push_str(&match *name {
                    "mix-blend-mode" => format!(" style=\"mix-blend-mode:{}\"", escape(&value)),
                    name => format!(" {name}=\"{}\"", escape(&value)),
                });
            }
        }
        // What is left describes the shape itself.
        let gone = |name: &str| OUTER.contains(&name) || matches!(name, "class" | "style" | "fill" | "stroke" | "color" | "fill-opacity" | "stroke-opacity");
        let mut shape = String::new();
        for a in node.attributes().filter(|a| a.namespace().is_none() && a.name() != "id" && !gone(a.name())) {
            shape.push_str(&format!(" {}=\"{}\"", a.name(), escape(a.value())));
        }
        for a in node.attributes().filter(|a| a.namespace() == Some("http://www.w3.org/1999/xlink") && a.name() == "href") {
            // As written, since the prefix is up to the drawing.
            shape.push_str(&format!(" {}", &self.svg[a.range()]));
        }
        let mut style: Vec<(String, String)> = Vec::new();
        for class in node.attribute("class").unwrap_or("").split_whitespace() {
            style.extend(self.styles.get(class).into_iter().flatten().cloned());
        }
        style.extend(node.attribute("style").map(declarations).unwrap_or_default());
        let style: Vec<_> = style.into_iter().filter(|(k, _)| !gone(k)).map(|(k, v)| format!("{k}:{v}")).collect();
        if !style.is_empty() {
            shape.push_str(&format!(" style=\"{}\"", escape(&style.join(";"))));
        }

        let mut out = outer + ">";
        for (name, other, shown, paint) in [("fill", "stroke", has_fill, fill), ("stroke", "fill", has_stroke, stroke)] {
            if !shown {
                continue;
            }
            let Some(paint) = paint else {
                let value = self.inherited(node, name).unwrap_or_else(|| "#000000".to_owned());
                out.push_str(&format!("<{tag}{shape} {name}=\"{}\" {other}=\"none\"/>", escape(&value)));
                continue;
            };
            out.push_str(&format!("<{tag}{shape} class=\"ColorScheme-Accent\" color=\"{}\" {name}=\"currentColor\" {other}=\"none\"/>", self.accent.main));
            match paint {
                Paint::Flat(white) if white < 0.005 => {}
                Paint::Flat(white) => {
                    out.push_str(&format!("<{tag}{shape} {name}=\"#ffffff\" {name}-opacity=\"{white}\" {other}=\"none\"/>"));
                }
                Paint::Gradient(id, white) => {
                    let white_id = self.add_gradient(&id, &white)?;
                    out.push_str(&format!("<{tag}{shape} {name}=\"url(#{white_id})\" {other}=\"none\"/>"));
                }
            }
        }
        Some(out + "</g>")
    }

    /// A copy of a gradient that fades white in and out instead.
    fn add_gradient(&mut self, id: &str, white: &[f64]) -> Option<String> {
        self.count += 1;
        let new = format!("accent-light-{}", self.count);
        let node = self.doc.descendants().find(|n| n.attribute("id") == Some(id))?;
        let tag = node.tag_name().name();
        // Geometry that comes from yet another gradient would be lost.
        if node.attributes().any(|a| a.name() == "href") || self.svg.contains(&format!("\"{new}\"")) {
            return None;
        }
        let mut text = format!("<{tag} id=\"{new}\"");
        for a in node.attributes().filter(|a| a.namespace().is_none() && a.name() != "id") {
            text.push_str(&format!(" {}=\"{}\"", a.name(), escape(a.value())));
        }
        text.push('>');
        for (stop, white) in node.children().filter(|c| c.tag_name().name() == "stop").zip(white) {
            let offset = stop.attribute("offset").unwrap_or("0");
            text.push_str(&format!("<stop offset=\"{}\" stop-color=\"#ffffff\" stop-opacity=\"{white}\"/>", escape(offset)));
        }
        self.gradients.push_str(&format!("{text}</{tag}>"));
        Some(new)
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ACCENTS;

    fn live(body: &str) -> Option<String> {
        make_live(&format!("<svg xmlns=\"http://www.w3.org/2000/svg\">{body}</svg>"), &ACCENTS[0])
    }

    #[test]
    fn shades_become_the_accent_with_white_on_top() {
        let svg = live(r##"<style>.a { fill: #93C0EA; opacity: .5 }</style><g fill="#3a87e5"><path d="M0 0"/><path id="x" class="a" d="M1 1" transform="scale(2)"/></g><path fill="#f2f2f2" d="M2 2"/>"##).unwrap();
        for wanted in [
            "id=\"current-color-scheme\">.ColorScheme-Accent { color:#3a87e5; }",
            "<g><path d=\"M0 0\" class=\"ColorScheme-Accent\" color=\"#3a87e5\" fill=\"currentColor\" stroke=\"none\"/></g>",
            "<g opacity=\"0.5\" transform=\"scale(2)\"><path d=\"M1 1\" class",
            "<path d=\"M1 1\" fill=\"#ffffff\" fill-opacity=\"0.45",
            "<path fill=\"#f2f2f2\" d=\"M2 2\"/>",
        ] {
            assert!(svg.contains(wanted), "{wanted} is not in {svg}");
        }
    }

    #[test]
    fn what_cannot_be_taken_apart_is_left_alone() {
        assert!(live("<path fill=\"#123456\" d=\"M0 0\"/>").is_none(), "no accent in it");
        assert!(live("<style>g path { fill: #3a87e5 }</style><path d=\"M0 0\"/>").is_none());
        assert!(live(
            "<linearGradient id=\"g\"><stop stop-color=\"#3a87e5\"/><stop stop-color=\"#ff0000\"/></linearGradient><path fill=\"url(#g)\" d=\"M0 0\"/>"
        )
        .is_none());
        assert!(live("<use href=\"#a\" fill=\"#3a87e5\"/>").is_none(), "it shows nothing");
        assert!(live("<path id=\"a\" fill=\"#3a87e5\" d=\"M0 0\"/><use href=\"#a\"/>").is_none(), "the id is needed");
        assert!(live("<defs><path id=\"a\" d=\"M0 0\"/></defs><use href=\"#a\" fill=\"#3a87e5\"/>").unwrap().contains("<use href=\"#a\" class="));
    }
}
