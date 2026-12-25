//! Putting an icon together from a background and a logo.
//!
//! The result is one plain SVG. The logo is placed in a group rather than
//! nested or embedded, because KDE's renderer handles little more than that.
//! Its ids and classes get a prefix so they can't clash with the background's.

use std::{collections::HashMap, ops::Range, sync::Arc};

use roxmltree::{Document, Node, ParsingOptions};

use crate::{
    recolor::{colors, luminance, replace_colors, spell_as_hex, whole_hex},
    Error, Result,
};

const SVG: &str = "http://www.w3.org/2000/svg";
const XLINK: &str = "http://www.w3.org/1999/xlink";
const PREFIX: &str = "logo-";
const GROUP: &str = "pictogram-logo";
/// Icons are drawn on a grid of 64, with a tile of 56 in the middle.
const GRID: f64 = 64.0;
const TILE: f64 = 56.0;

/// For packs without templates of their own. Same shape as Adwair's.
const PLAIN: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64">
  <defs>
    <linearGradient id="background" x1="32" x2="32" y1="57" y2="7" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="#1c71d8"/>
      <stop offset="1" stop-color="#62a0ea"/>
    </linearGradient>
    <filter id="shadow" x="0" y="0" width="64" height="64" filterUnits="userSpaceOnUse" color-interpolation-filters="sRGB">
      <feGaussianBlur stdDeviation="1.4"/>
    </filter>
  </defs>
  <rect x="4.7" y="5.7" width="54.6" height="54.6" rx="12.3" ry="12.3" opacity=".25" filter="url(#shadow)"/>
  <rect x="4" y="4" width="56" height="56" rx="13" ry="13" fill="url(#background)"/>
</svg>
"##;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Background {
    /// One of the pack's templates, by name.
    Template(String),
    /// The pack's plain tile in two colors of one's own, as `#rrggbb`.
    Colors { top: String, bottom: String },
}

/// What is different between the light and the dark version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildSide {
    pub background: Background,
    /// Draws the whole logo in this one color.
    pub logo_color: Option<String>,
}

/// How an icon was built. Kept in `pictogram.toml`, so it can be changed later.
#[derive(Clone, Debug, PartialEq)]
pub struct Recipe {
    pub light: BuildSide,
    pub dark: Option<BuildSide>,
    /// The logo's longer side as a share of the background tile.
    pub size: f64,
    /// Distance from the middle, on a grid of 64.
    pub x: f64,
    pub y: f64,
    /// The part of the logo that has something in it: x, y, width and height
    /// in its own units. Without it the whole canvas counts.
    pub crop: Option<[f64; 4]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Template {
    pub name: String,
    pub title: String,
    pub svg: Arc<str>,
}

impl Template {
    /// `None` for files that aren't backgrounds for app icons.
    pub(crate) fn new(name: &str, svg: &str) -> Option<Self> {
        let words: Vec<_> = name.split(['-', '_', ' ']).filter(|w| !w.is_empty()).collect();
        // Adwair keeps its drawing guides and folder shapes in the same place.
        let other = words.first().is_some_and(|w| *w == "folder" || w.starts_with("mim")) || words.contains(&"grid");
        if other || parse(svg).ok().and_then(|d| canvas(d.root_element())).is_none() {
            return None;
        }
        let title: Vec<_> = words.iter().filter(|w| !matches!(**w, "app" | "template")).map(|w| capital(w)).collect();
        let title = if title.is_empty() { name.to_owned() } else { title.join(" ") };
        Some(Self { name: name.to_owned(), title, svg: svg.into() })
    }
}

fn capital(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

/// Builds icons without needing the pack, so previews can run on their own.
#[derive(Clone, Debug, Default)]
pub struct Composer {
    pub templates: Vec<Template>,
}

impl Composer {
    pub fn background(&self, background: &Background) -> Result<String> {
        match background {
            Background::Template(name) => {
                let found = self.templates.iter().find(|t| t.name == *name);
                found.map(|t| t.svg.to_string()).ok_or_else(|| Error::NoSuchTemplate(name.clone()))
            }
            Background::Colors { top, bottom } => {
                let (Some(top), Some(bottom)) = (whole_hex(top), whole_hex(bottom)) else {
                    return Err(Error::BadColor(format!("{top}, {bottom}")));
                };
                // A template that is only a tile brings the pack's own shadow.
                let plain = self.templates.iter().map(|t| &*t.svg).find(|svg| is_plain(svg)).unwrap_or(PLAIN);
                let mut old = colors(plain);
                old.sort_by(|a, b| luminance(a).total_cmp(&luminance(b)));
                let map: HashMap<_, _> = old.into_iter().zip([bottom, top]).collect();
                Ok(replace_colors(&spell_as_hex(plain), &map))
            }
        }
    }

    /// One finished icon.
    pub fn compose(&self, side: &BuildSide, recipe: &Recipe, logo: &str) -> Result<String> {
        let background = self.background(&side.background)?;
        let doc = parse(&background)?;
        let root = doc.root_element();
        let [x, y, w, h] = canvas(root).ok_or_else(|| Error::BadSvg(crate::tr("the background has no size").into()))?;
        let unit = w.min(h) / GRID;
        let place = Place { center: (x + w / 2.0 + recipe.x * unit, y + h / 2.0 + recipe.y * unit), size: recipe.size * TILE * unit, crop: recipe.crop };
        let color = match &side.logo_color {
            Some(c) => Some(whole_hex(c).ok_or_else(|| Error::BadColor(c.clone()))?),
            None => None,
        };
        let group = logo_group(logo, &place, color.as_deref(), root.default_namespace() == Some(SVG))?;
        let end = root.last_child().ok_or_else(|| Error::BadSvg(crate::tr("the background is empty").into()))?.range().end;
        let gap = if background[..end].ends_with('\n') { "" } else { "\n" };
        let icon = format!("{}{gap}  {group}\n{}", &background[..end], &background[end..]);
        parse(&icon)?;
        Ok(icon)
    }
}

fn is_plain(svg: &str) -> bool {
    colors(svg).len() == 2
        && svg.matches("<linearGradient").count() == 1
        && svg.matches("<stop").count() == 2
        && svg.matches("<rect").count() + svg.matches("<path").count() == 1
}

/// The canvas of a logo: x, y, width and height.
pub fn logo_canvas(svg: &str) -> Result<[f64; 4]> {
    let text = expand_entities(svg);
    let doc = parse(&text)?;
    canvas(doc.root_element()).ok_or_else(|| Error::BadSvg(crate::tr("it has no size").into()))
}

struct Place {
    center: (f64, f64),
    size: f64,
    crop: Option<[f64; 4]>,
}

fn parse(text: &str) -> Result<Document<'_>> {
    let options = ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = Document::parse_with_options(text, options).map_err(|e| Error::BadSvg(e.to_string()))?;
    let name = doc.root_element().tag_name();
    if name.name() != "svg" || name.namespace() != Some(SVG) {
        return Err(Error::BadSvg(crate::tr("its first element isn't <svg>").into()));
    }
    Ok(doc)
}

fn canvas(root: Node) -> Option<[f64; 4]> {
    let good = |b: &[f64; 4]| b.iter().all(|n| n.is_finite()) && b[2] > 0.0 && b[3] > 0.0;
    let view = root.attribute("viewBox").and_then(|v| {
        let n: Vec<f64> = v.split([' ', ',', '\n', '\t']).filter(|s| !s.is_empty()).map_while(|s| s.parse().ok()).collect();
        <[f64; 4]>::try_from(n).ok()
    });
    view.filter(good).or_else(|| {
        // Without a view box, the drawing is in pixels.
        let size = |name| root.attribute(name).and_then(length);
        Some([0.0, 0.0, size("width")?, size("height")?]).filter(good)
    })
}

fn length(text: &str) -> Option<f64> {
    let text = text.trim();
    let digits = text.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let factor = match &text[digits.len()..] {
        "" | "px" => 1.0,
        "pt" => 96.0 / 72.0,
        "pc" => 16.0,
        "mm" => 96.0 / 25.4,
        "cm" => 96.0 / 2.54,
        "in" => 96.0,
        _ => return None,
    };
    Some(digits.parse::<f64>().ok()? * factor)
}

/// Illustrator declares its namespaces as entities, which would be left
/// behind with the document's head.
fn expand_entities(text: &str) -> String {
    let mut out = text.trim_start_matches('\u{feff}').to_owned();
    let known: Vec<(String, String)> = out
        .split("<!ENTITY")
        .skip(1)
        .filter_map(|part| {
            let (name, rest) = part.trim_start().split_once(char::is_whitespace)?;
            let rest = rest.trim_start();
            let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            let value = rest[1..].split_once(quote)?.0;
            // Plain text only. One that holds another could grow without end.
            (!value.contains(['&', '<'])).then(|| (format!("&{name};"), value.to_owned()))
        })
        .collect();
    for (name, value) in known {
        out = out.replace(&name, &value);
    }
    out
}

fn logo_group(svg: &str, place: &Place, color: Option<&str>, svg_is_default: bool) -> Result<String> {
    let text = expand_entities(svg);
    let doc = parse(&text)?;
    let root = doc.root_element();
    let own = canvas(root);
    let [x, y, w, h] = match place.crop.filter(|c| c[2] > 0.0 && c[3] > 0.0) {
        Some(crop) => crop,
        None => own.ok_or_else(|| Error::BadSvg(crate::tr("it has no size").into()))?,
    };
    let (Some(first), Some(last)) = (root.first_child(), root.last_child()) else {
        return Err(Error::BadSvg(crate::tr("it is empty").into()));
    };
    let inner = first.range().start..last.range().end;
    let mut edits = Vec::new();
    for child in root.children() {
        tidy(child, &text, color, own, &mut edits);
    }

    let scale = place.size / w.max(h);
    let (tx, ty) = (place.center.0 - (x + w / 2.0) * scale, place.center.1 - (y + h / 2.0) * scale);
    let mut tag = format!("<g id=\"{GROUP}\" transform=\"translate({} {}) scale({})\"", number(tx), number(ty), number(scale));
    if !svg_is_default {
        tag.push_str(&format!(" xmlns=\"{SVG}\""));
    }
    for ns in root.namespaces() {
        if let Some(name) = ns.name().filter(|n| *n != "xml") {
            tag.push_str(&format!(" xmlns:{name}=\"{}\"", escape(ns.uri())));
        }
    }
    if let Some(color) = color {
        tag.push_str(&format!(" color=\"{color}\""));
        if root.attribute("fill").is_none() {
            tag.push_str(&format!(" fill=\"{color}\""));
        }
    }
    const KEPT: [&str; 13] =
        ["fill", "stroke", "style", "class", "color", "opacity", "clip-rule", "font", "text-", "shape-", "paint-order", "letter-", "display"];
    for a in root.attributes() {
        let kept = a.namespace().is_none() && KEPT.iter().any(|k| a.name().starts_with(k)) && !(color.is_some() && a.name() == "color");
        if kept {
            let value = &text[a.range_value()];
            let value = clean_attribute(a.name(), value, color).unwrap_or_else(|| value.to_owned());
            // Keep the quotes it came with, since the value is copied as written.
            let quote = &text[a.range().end - 1..a.range().end];
            tag.push_str(&format!(" {}={quote}{value}{quote}", a.name()));
        }
    }
    tag.push('>');
    let body = replace_ranges(&text, inner, edits);
    Ok(format!("{tag}{}</g>", body.trim()))
}

/// Collects what has to change in one element of the logo and those inside it.
fn tidy(node: Node, text: &str, color: Option<&str>, canvas: Option<[f64; 4]>, edits: &mut Vec<(Range<usize>, String)>) {
    if !node.is_element() {
        return;
    }
    let name = node.tag_name();
    if name.namespace() != Some(SVG) || matches!(name.name(), "metadata" | "script") {
        edits.push((node.range(), String::new()));
        return;
    }
    // Percentages count from the nearest canvas, which is about to be another.
    let canvas = canvas.filter(|_| name.name() != "svg");
    if let Some(canvas) = canvas {
        fix_percentages(node, text, canvas, edits);
    }
    for a in node.attributes() {
        if !matches!(a.namespace(), None | Some(XLINK)) {
            continue;
        }
        if let Some(new) = clean_attribute(a.name(), &text[a.range_value()], color) {
            edits.push((a.range_value(), new));
        }
    }
    if name.name() == "style" {
        if let (Some(first), Some(last)) = (node.first_child(), node.last_child()) {
            let range = first.range().start..last.range().end;
            let css = text[range.clone()].replace("<![CDATA[", "").replace("]]>", "");
            edits.push((range, format!("<![CDATA[{}]]>", clean_css(&css, color))));
        }
        return;
    }
    for child in node.children() {
        tidy(child, text, color, canvas, edits);
    }
}

/// Turns percentages of the logo's canvas into numbers, those that apply
/// when an attribute is left out included.
fn fix_percentages(node: Node, text: &str, [_, _, w, h]: [f64; 4], edits: &mut Vec<(Range<usize>, String)>) {
    let in_user_space = |units: &str| node.attribute(units) == Some("userSpaceOnUse");
    let names: &[(&str, Option<f64>)] = match node.tag_name().name() {
        "rect" | "use" | "image" => &[("x", None), ("y", None), ("width", None), ("height", None), ("rx", None), ("ry", None)],
        "circle" | "ellipse" => &[("cx", None), ("cy", None), ("r", None), ("rx", None), ("ry", None)],
        "line" => &[("x1", None), ("y1", None), ("x2", None), ("y2", None)],
        "mask" if in_user_space("maskUnits") => &[("x", Some(-10.0)), ("y", Some(-10.0)), ("width", Some(120.0)), ("height", Some(120.0))],
        "filter" if in_user_space("filterUnits") => &[("x", Some(-10.0)), ("y", Some(-10.0)), ("width", Some(120.0)), ("height", Some(120.0))],
        "pattern" if in_user_space("patternUnits") => &[("x", None), ("y", None), ("width", None), ("height", None)],
        // What a gradient leaves out can come from the one it refers to.
        "linearGradient" if in_user_space("gradientUnits") => &[("x1", None), ("y1", None), ("x2", None), ("y2", None)],
        "radialGradient" if in_user_space("gradientUnits") => &[("cx", None), ("cy", None), ("r", None), ("fx", None), ("fy", None)],
        _ => return,
    };
    let of_canvas = |name: &str, percent: f64| {
        let whole = match name {
            "r" => ((w * w + h * h) / 2.0).sqrt(),
            _ if name.contains('y') || name == "height" => h,
            _ => w,
        };
        number(whole * percent / 100.0)
    };
    let mut added = String::new();
    for (name, default) in names {
        match node.attributes().find(|a| a.name() == *name && a.namespace().is_none()) {
            Some(a) => {
                if let Some(percent) = a.value().trim().strip_suffix('%').and_then(|p| p.trim().parse().ok()) {
                    edits.push((a.range_value(), of_canvas(name, percent)));
                }
            }
            None => added.extend(default.map(|percent| format!(" {name}=\"{}\"", of_canvas(name, percent)))),
        }
    }
    if !added.is_empty() {
        let start = node.range().start;
        let end = text[start..].find(|c: char| c.is_whitespace() || matches!(c, '>' | '/')).map_or(start, |n| start + n);
        edits.push((end..end, added));
    }
}

/// The new value, if there is one.
fn clean_attribute(name: &str, value: &str, color: Option<&str>) -> Option<String> {
    let new = match name {
        "id" => format!("{PREFIX}{value}"),
        "href" => format!("#{PREFIX}{}", value.strip_prefix('#')?),
        "class" => value.split_whitespace().map(|c| format!("{PREFIX}{c}")).collect::<Vec<_>>().join(" "),
        "style" => clean_declarations(value, color),
        _ => clean_value(name, value, color),
    };
    (new != value).then_some(new)
}

fn clean_declarations(text: &str, color: Option<&str>) -> String {
    let parts = split_outside_brackets(text, ';').into_iter().map(|part| match part.split_once(':') {
        Some((name, value)) => format!("{name}:{}", clean_value(name.trim(), value, color)),
        None => part.to_owned(),
    });
    parts.collect::<Vec<_>>().join(";")
}

fn clean_value(name: &str, value: &str, color: Option<&str>) -> String {
    if let Some(color) = color {
        let is_paint = matches!(name, "fill" | "stroke" | "stop-color" | "color" | "flood-color" | "lighting-color");
        let word = value.trim();
        let stays = word.is_empty()
            || word.starts_with("url(")
            || matches!(word, "none" | "inherit" | "transparent" | "currentColor" | "context-fill" | "context-stroke");
        if is_paint && !stays {
            return color.to_owned();
        }
    }
    let mut out = value.to_owned();
    for quote in ["", "'", "\"", "&quot;", "&apos;"] {
        out = out.replace(&format!("url({quote}#"), &format!("url({quote}#{PREFIX}"));
    }
    out
}

/// Renames ids and classes in a style sheet, and keeps rules for whole
/// elements, such as `path { … }`, from reaching the background.
fn clean_css(css: &str, color: Option<&str>) -> String {
    let css = without_comments(css);
    let mut out = String::new();
    let mut rest = css.as_str();
    while let Some(open) = rest.find('{') {
        let (selector, after) = (rest[..open].trim(), &rest[open + 1..]);
        let end = closing(after);
        let body = &after[..end];
        rest = after.get(end + 1..).unwrap_or("");
        // Anything before a `;` is a whole statement, such as @import or @charset.
        let selector = selector.rsplit(';').next().unwrap_or("").trim();
        if selector.starts_with("@media") || selector.starts_with("@supports") {
            out.push_str(&format!("{selector} {{ {} }}\n", clean_css(body, color).trim()));
        } else if selector.starts_with('@') {
            out.push_str(&format!("{selector} {{{body}}}\n"));
        } else {
            let selectors: Vec<_> = selector.split(',').map(clean_selector).collect();
            out.push_str(&format!("{} {{{}}}\n", selectors.join(", "), clean_declarations(body, color)));
        }
    }
    out
}

fn clean_selector(selector: &str) -> String {
    let selector = selector.trim();
    let mut out = String::new();
    let mut chars = selector.chars().peekable();
    let mut named = false;
    while let Some(c) = chars.next() {
        out.push(c);
        if matches!(c, '.' | '#') && chars.peek().is_some_and(|n| n.is_alphabetic() || matches!(n, '_' | '-' | '\\')) {
            out.push_str(PREFIX);
            named = true;
        }
    }
    if named {
        out
    } else {
        format!("#{GROUP} {out}")
    }
}

pub(crate) fn without_comments(css: &str) -> String {
    let mut out = String::new();
    let mut rest = css;
    while let Some(at) = rest.find("/*") {
        out.push_str(&rest[..at]);
        rest = rest[at + 2..].split_once("*/").map_or("", |(_, after)| after);
    }
    // Old files hide their styles from browsers that predate them.
    (out + rest).replace("<!--", "").replace("-->", "")
}

/// Where the block that has just been opened ends.
pub(crate) fn closing(text: &str) -> usize {
    let mut depth = 0;
    for (at, c) in text.char_indices() {
        match c {
            '{' => depth += 1,
            '}' if depth == 0 => return at,
            '}' => depth -= 1,
            _ => {}
        }
    }
    text.len()
}

/// Splits at `on`, but not inside `url(data:…;base64,…)` or `&quot;`.
pub(crate) fn split_outside_brackets(text: &str, on: char) -> Vec<&str> {
    let (mut parts, mut depth, mut start, mut entity) = (Vec::new(), 0, 0, false);
    for (at, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            '&' => entity = true,
            ';' if entity => {
                entity = false;
                continue;
            }
            c if entity && !c.is_alphanumeric() && c != '#' => entity = false,
            _ => {}
        }
        if c == on && depth <= 0 {
            parts.push(&text[start..at]);
            start = at + c.len_utf8();
        }
    }
    parts.push(&text[start..]);
    parts
}

fn replace_ranges(text: &str, within: Range<usize>, mut edits: Vec<(Range<usize>, String)>) -> String {
    edits.sort_by_key(|(r, _)| r.start);
    let mut out = String::with_capacity(within.len());
    let mut done = within.start;
    for (range, new) in edits {
        out.push_str(&text[done..range.start]);
        out.push_str(&new);
        done = range.end;
    }
    out.push_str(&text[done..within.end]);
    out
}

fn number(n: f64) -> String {
    // Six digits that count: a logo's own units can be tiny or huge.
    let digits = if n == 0.0 { 0 } else { (5 - n.abs().log10().floor() as i32).clamp(0, 12) };
    let text = format!("{n:.*}", digits as usize);
    let text = if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.') } else { &text };
    if text == "-0" {
        "0".into()
    } else {
        text.to_owned()
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOGO: &str = r##"<?xml version="1.0"?>
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "x.dtd" [ <!ENTITY ns_x "http://example.com/x"> ]>
<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:x="&ns_x;" viewBox="0 0 100 50" stroke="white">
 <metadata>private</metadata><script>alert(1)</script><x:view/>
 <style>/* a { } */ .s0{fill:url(#g1)} path, #p > .b { stroke: RED }</style>
 <defs><linearGradient id="g1"><stop stop-color="#abc"/></linearGradient></defs>
 <path id="p" class="s0 b" x:label="y" style="fill:none;filter:url(&quot;#f&quot;);stroke:#123456" d="M0 0"/>
 <use xlink:href="#p" fill="currentColor"/>
</svg>"##;

    fn side(color: Option<&str>) -> BuildSide {
        BuildSide { background: Background::Colors { top: "#ffffff".into(), bottom: "#000000".into() }, logo_color: color.map(str::to_owned) }
    }

    fn recipe() -> Recipe {
        Recipe { light: side(None), dark: None, size: 0.5, x: 2.0, y: -1.0, crop: None }
    }

    #[test]
    fn names_in_the_logo_cannot_reach_the_background() {
        let icon = Composer::default().compose(&side(None), &recipe(), LOGO).unwrap();
        for wanted in [
            "id=\"logo-g1\"",
            "class=\"logo-s0 logo-b\"",
            ".logo-s0 {fill:url(#logo-g1)}",
            "#pictogram-logo path, #logo-p > .logo-b {",
            "xlink:href=\"#logo-p\"",
            "url(&quot;#logo-f&quot;)",
            "xmlns:x=\"http://example.com/x\"",
            "stroke=\"white\"",
            // 28 wide from a logo of 100, with its middle at 34, 31.
            "translate(20 24) scale(0.28)",
        ] {
            assert!(icon.contains(wanted), "{wanted} is not in {icon}");
        }
        for gone in ["private", "alert", "x:view", "DOCTYPE"] {
            assert!(!icon.contains(gone), "{gone} is in {icon}");
        }
    }

    #[test]
    fn one_color_replaces_every_paint() {
        let icon = Composer::default().compose(&side(Some("#0f0")), &recipe(), LOGO).unwrap();
        let logo = &icon[icon.find("<g id=").unwrap()..];
        for gone in ["white", "#abc", "RED", "#123456"] {
            assert!(!logo.contains(gone), "{gone} is in {logo}");
        }
        assert!(logo.contains("fill:none") && logo.contains("stop-color=\"#00ff00\"") && logo.contains("fill=\"#00ff00\""), "{logo}");
    }

    #[test]
    fn percentages_still_mean_the_logo() {
        let logo = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100"><mask id="m" maskUnits="userSpaceOnUse" x="0"/>
            <rect width="100%" height="50%"/><linearGradient id="g" x2="100%"/><svg><rect width="100%"/></svg></svg>"##;
        let icon = Composer::default().compose(&side(None), &recipe(), logo).unwrap();
        for wanted in
            ["<mask y=\"-10\" width=\"240\" height=\"120\" id=\"logo-m\"", "<rect width=\"200\" height=\"50\"/>", "x2=\"100%\"/><svg><rect width=\"100%\"/>"]
        {
            assert!(icon.contains(wanted), "{wanted} is not in {icon}");
        }
    }

    #[test]
    fn own_colors_go_the_right_way_up() {
        let svg = Composer::default().background(&side(None).background).unwrap();
        assert!(svg.find("#000000").unwrap() < svg.find("#ffffff").unwrap(), "the first stop is the bottom");
        let bad = Background::Colors { top: "red\"/>".into(), bottom: "#000".into() };
        assert!(matches!(Composer::default().background(&bad), Err(Error::BadColor(_))));
    }

    #[test]
    fn sizes_are_read_with_and_without_a_view_box() {
        let canvas = |attributes: &str| logo_canvas(&format!("<svg xmlns=\"{SVG}\" {attributes}/>"));
        assert_eq!(canvas("viewBox='1,2 3 4' width='9'").unwrap(), [1.0, 2.0, 3.0, 4.0]);
        assert_eq!(canvas("width='1in' height='48px'").unwrap(), [0.0, 0.0, 96.0, 48.0]);
        assert!(canvas("width='100%' height='100%'").is_err() && canvas("viewBox='0 0 0 5'").is_err());
        assert_eq!((number(0.00012345678), number(-0.0), number(120.0)), ("0.000123457".into(), "0".into(), "120".into()));
    }

    #[test]
    fn templates_get_readable_titles() {
        let title = |name| Template::new(name, PLAIN).map(|t| t.title);
        assert_eq!(title("app-template-book-2").as_deref(), Some("Book 2"));
        assert_eq!(title("app-alt-template-black").as_deref(), Some("Alt Black"));
        assert_eq!((title("folder-template"), title("mimtype-template"), title("app-template-grid")), (None, None, None));
    }
}
