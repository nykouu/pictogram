//! Icons that take the desktop's colors, as KDE's icon loader draws them.
//!
//! Shapes name their color by class, such as `ColorScheme-Accent`, and are
//! filled with `currentColor`. A style sheet with the id
//! `current-color-scheme` gives each class a color. KDE swaps that sheet for
//! one with the desktop's colors, and so can any other desktop; everywhere
//! else the colors written in the file show.
//!
//! Marking changes only the shapes marked and the sheet. The rest of the file
//! stays as it was, byte for byte.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    io::{Read, Write},
    ops::Range,
};

use roxmltree::{Document, Node, ParsingOptions};

use crate::{
    build::{closing, without_comments},
    live::declarations,
    recolor::whole_hex,
    Error, Result,
};

/// The id of the style sheet that a desktop swaps.
pub const SHEET: &str = "current-color-scheme";
const SVG_NS: &str = "http://www.w3.org/2000/svg";
const SHAPES: [&str; 9] = ["path", "rect", "circle", "ellipse", "polygon", "polyline", "line", "use", "text"];
const GROUPS: [&str; 4] = ["g", "a", "switch", "svg"];
const PREFIX: &str = "ColorScheme-";

/// A color that a desktop can give a shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ColorRole {
    /// The window's background, for an icon's backdrop.
    Background,
    Text,
    Accent,
    /// KDE's older name for the accent.
    Highlight,
    /// Text drawn on the accent.
    HighlightedText,
    PositiveText,
    NeutralText,
    NegativeText,
    /// Links and other active text.
    ActiveText,
    /// The opposite of the background, as for a dark panel in a light style.
    Complement,
    Contrast,
    ButtonText,
    ButtonBackground,
    ViewText,
    ViewBackground,
}

impl ColorRole {
    pub const ALL: [Self; 15] = [
        Self::Background,
        Self::Accent,
        Self::Text,
        Self::Highlight,
        Self::HighlightedText,
        Self::PositiveText,
        Self::NeutralText,
        Self::NegativeText,
        Self::ActiveText,
        Self::Complement,
        Self::Contrast,
        Self::ButtonText,
        Self::ButtonBackground,
        Self::ViewText,
        Self::ViewBackground,
    ];
    /// The ones most icons need.
    pub const MAIN: [Self; 3] = [Self::Background, Self::Accent, Self::Text];

    pub fn class(self) -> &'static str {
        match self {
            Self::Background => "ColorScheme-Background",
            Self::Text => "ColorScheme-Text",
            Self::Accent => "ColorScheme-Accent",
            Self::Highlight => "ColorScheme-Highlight",
            Self::HighlightedText => "ColorScheme-HighlightedText",
            Self::PositiveText => "ColorScheme-PositiveText",
            Self::NeutralText => "ColorScheme-NeutralText",
            Self::NegativeText => "ColorScheme-NegativeText",
            Self::ActiveText => "ColorScheme-ActiveText",
            Self::Complement => "ColorScheme-Complement",
            Self::Contrast => "ColorScheme-Contrast",
            Self::ButtonText => "ColorScheme-ButtonText",
            Self::ButtonBackground => "ColorScheme-ButtonBackground",
            Self::ViewText => "ColorScheme-ViewText",
            Self::ViewBackground => "ColorScheme-ViewBackground",
        }
    }

    pub fn title(self) -> &'static str {
        crate::tr(match self {
            Self::Background => crate::n_("Backdrop"),
            Self::Text => crate::n_("Text"),
            Self::Accent => crate::n_("Accent"),
            Self::Highlight => crate::n_("Highlight"),
            Self::HighlightedText => crate::n_("Text on Accent"),
            Self::PositiveText => crate::n_("Positive"),
            Self::NeutralText => crate::n_("Neutral"),
            Self::NegativeText => crate::n_("Negative"),
            Self::ActiveText => crate::n_("Active Text"),
            Self::Complement => crate::n_("Complement"),
            Self::Contrast => crate::n_("Contrast"),
            Self::ButtonText => crate::n_("Button Text"),
            Self::ButtonBackground => crate::n_("Button Background"),
            Self::ViewText => crate::n_("View Text"),
            Self::ViewBackground => crate::n_("View Background"),
        })
    }

    /// A short name for the command line.
    pub fn name(self) -> &'static str {
        match self {
            Self::Background => "backdrop",
            Self::Text => "text",
            Self::Accent => "accent",
            Self::Highlight => "highlight",
            Self::HighlightedText => "text-on-accent",
            Self::PositiveText => "positive",
            Self::NeutralText => "neutral",
            Self::NegativeText => "negative",
            Self::ActiveText => "active-text",
            Self::Complement => "complement",
            Self::Contrast => "contrast",
            Self::ButtonText => "button-text",
            Self::ButtonBackground => "button-background",
            Self::ViewText => "view-text",
            Self::ViewBackground => "view-background",
        }
    }

    pub fn from_class(class: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.class() == class)
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        Self::ALL.into_iter().find(|r| r.name() == name || r.class().eq_ignore_ascii_case(&name) || (name == "background" && *r == Self::Background))
    }

    fn follows_accent(self) -> bool {
        matches!(self, Self::Accent | Self::Highlight)
    }

    /// One of the few most icons need, rather than one for the advanced list.
    pub fn is_main(self) -> bool {
        Self::MAIN.contains(&self)
    }
}

/// The colors a desktop gives each role.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Palette {
    pub background: String,
    pub text: String,
    pub accent: String,
    pub highlighted_text: String,
    pub positive: String,
    pub neutral: String,
    pub negative: String,
    pub complement: String,
    pub contrast: String,
}

impl Palette {
    /// A light style with this accent, in GNOME's colors.
    pub fn light(accent: &str) -> Self {
        Self {
            background: "#fafafb".into(),
            text: "#2e2e32".into(),
            accent: accent.into(),
            highlighted_text: "#ffffff".into(),
            positive: "#26a269".into(),
            neutral: "#c88800".into(),
            negative: "#e01b24".into(),
            complement: "#222226".into(),
            contrast: "#000000".into(),
        }
    }

    pub fn dark(accent: &str) -> Self {
        Self {
            background: "#222226".into(),
            text: "#ffffff".into(),
            positive: "#2ec27e".into(),
            neutral: "#e5a50a".into(),
            negative: "#ff7b63".into(),
            complement: "#fafafb".into(),
            contrast: "#ffffff".into(),
            ..Self::light(accent)
        }
    }

    pub fn color(&self, role: ColorRole) -> &str {
        match role {
            ColorRole::Background | ColorRole::ButtonBackground | ColorRole::ViewBackground => &self.background,
            ColorRole::Text | ColorRole::ButtonText | ColorRole::ViewText => &self.text,
            ColorRole::Accent | ColorRole::Highlight | ColorRole::ActiveText => &self.accent,
            ColorRole::HighlightedText => &self.highlighted_text,
            ColorRole::Complement => &self.complement,
            ColorRole::Contrast => &self.contrast,
            ColorRole::PositiveText => &self.positive,
            ColorRole::NeutralText => &self.neutral,
            ColorRole::NegativeText => &self.negative,
        }
    }
}

/// What becomes of a gradient when its shape is marked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shading {
    /// The shape takes the role's color, flat.
    #[default]
    Flat,
    /// The shape takes the role's color, and a see-through white and black
    /// copy of it on top keeps the gradient's light and dark steps, so the
    /// ramp follows whatever color the desktop gives. Unmarking takes the
    /// copy away and gives the gradient back.
    Keep,
    /// Shading kept before is taken away, and the shape stays its role's
    /// color, flat.
    Remove,
}

/// Marks the copy that keeps a gradient's shading, which isn't a shape of
/// its own to mark or match.
const SHADING: &str = "data-pictogram-shading";
/// The paints a shape had before its shading was kept, to give back.
const WAS: &str = "data-pictogram-fill";
const WAS_STROKE: &str = "data-pictogram-stroke";

/// The accent a new mark falls back to when nothing else says.
const USUAL_ACCENT: &str = "#3584e4";

/// A shape or group that can be marked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchemeShape {
    /// Its place among the drawing's shapes and groups, in file order.
    pub index: usize,
    pub tag: String,
    /// How many groups it is in.
    pub depth: usize,
    /// Its label from Inkscape, or its id.
    pub name: Option<String>,
    pub role: Option<ColorRole>,
    /// The paint that shows, such as `#3584e4`, `currentColor` or `url(#a)`.
    /// `None` when there is none.
    pub fill: Option<String>,
    pub stroke: Option<String>,
    pub is_group: bool,
    /// It takes its role's color with its gradient's shading kept.
    pub shading: bool,
}

impl SchemeShape {
    /// Its fill or stroke takes the color of its role.
    pub fn follows(&self) -> bool {
        [&self.fill, &self.stroke].into_iter().flatten().any(|p| p.eq_ignore_ascii_case("currentColor"))
    }
}

/// What a drawing says about the desktop's colors.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scheme {
    pub shapes: Vec<SchemeShape>,
    /// The colors of the sheet, which show where nothing changes them. `None`
    /// without a sheet.
    pub sheet: Option<BTreeMap<ColorRole, String>>,
    /// The sheet has rules that aren't for roles. A desktop throws them away.
    pub extra_rules: bool,
}

impl Scheme {
    pub fn is_marked(&self) -> bool {
        self.shapes.iter().any(|s| s.role.is_some())
    }

    pub fn roles(&self) -> BTreeSet<ColorRole> {
        self.shapes.iter().filter_map(|s| s.role).collect()
    }
}

/// Something about a drawing that keeps it from following the colors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SchemeProblem {
    NotMarked,
    /// Shapes are marked, but there is no sheet to give them colors.
    NoSheet,
    ExtraRules,
    /// A role is used that the sheet has no color for.
    MissingColor(ColorRole),
    /// Colors written into a marked drawing, which stay as they are.
    FixedColors(Vec<String>),
}

impl SchemeProblem {
    pub fn text(&self) -> String {
        match self {
            Self::NotMarked => crate::tr("No shape is marked, so it keeps its own colors").to_owned(),
            Self::NoSheet => crate::tr("Shapes are marked, but the style sheet that gives them their colors is missing").to_owned(),
            Self::ExtraRules => crate::tr("The color sheet holds other rules, which a desktop throws away when it recolors").to_owned(),
            Self::MissingColor(role) => crate::trf("{0} is used but the color sheet has no color for it", &[&role.title()]),
            Self::FixedColors(colors) => crate::trf("Colors that won’t change: {0}", &[&colors.join(", ")]),
        }
    }
}

// ---- Reading

/// The text of an SVG, unpacked if it is an `.svgz`, and whether it was.
pub fn decode(bytes: &[u8]) -> Result<(String, bool)> {
    if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut text = String::new();
        flate2::read::GzDecoder::new(bytes).take(64 << 20).read_to_string(&mut text).map_err(|e| Error::BadSvg(e.to_string()))?;
        return Ok((text, true));
    }
    String::from_utf8(bytes.to_vec()).map(|t| (t, false)).map_err(|_| Error::BadSvg(crate::tr("it isn’t text").into()))
}

fn encode(text: String, compressed: bool) -> Vec<u8> {
    if !compressed {
        return text.into_bytes();
    }
    let mut out = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    out.write_all(text.as_bytes()).expect("writing to memory");
    out.finish().expect("writing to memory")
}

fn parse(text: &str) -> Result<Document<'_>> {
    Document::parse_with_options(text, ParsingOptions { allow_dtd: true, ..Default::default() }).map_err(|e| Error::BadSvg(e.to_string()))
}

type Rules = HashMap<String, Vec<(String, String)>>;

/// A drawing, taken apart.
struct Drawing<'a, 'i> {
    text: &'i str,
    doc: &'a Document<'i>,
    /// Shapes and groups in file order, each with its depth.
    shapes: Vec<(Node<'a, 'i>, usize)>,
    /// Declarations of each plain class, from every style sheet.
    rules: Rules,
    sheet: Option<Node<'a, 'i>>,
    colors: BTreeMap<ColorRole, String>,
    /// The sheet's rules that aren't for roles, as written.
    extra: String,
}

impl<'a, 'i> Drawing<'a, 'i> {
    fn new(text: &'i str, doc: &'a Document<'i>) -> Self {
        let mut shapes = Vec::new();
        collect(doc.root_element(), 0, &mut shapes);
        let mut rules = Rules::new();
        let (mut sheet, mut colors, mut extra) = (None, BTreeMap::new(), String::new());
        for node in doc.descendants().filter(|n| n.has_tag_name((SVG_NS, "style"))) {
            let css: String = node.children().filter_map(|c| c.text()).collect();
            let is_sheet = sheet.is_none() && node.attribute("id") == Some(SHEET);
            if is_sheet {
                sheet = Some(node);
            }
            for (selectors, body) in css_rules(&css) {
                let decls = declarations(&body);
                let classes: Vec<&str> = selectors.split(',').map(str::trim).collect();
                let plain = classes.iter().all(|s| s.strip_prefix('.').is_some_and(|c| c.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))));
                if plain {
                    for class in &classes {
                        rules.entry(class[1..].to_owned()).or_default().extend(decls.iter().cloned());
                    }
                }
                if !is_sheet {
                    continue;
                }
                let roles: Option<Vec<ColorRole>> = classes.iter().map(|s| s.strip_prefix('.').and_then(ColorRole::from_class)).collect();
                let color = decls.iter().rev().find(|(k, _)| k == "color").map(|(_, v)| v.clone());
                match (roles, color) {
                    (Some(roles), Some(color)) if decls.iter().all(|(k, _)| k == "color") => {
                        roles.into_iter().for_each(|r| drop(colors.insert(r, color.clone())));
                    }
                    _ => extra.push_str(&format!("{} {{{}}}\n", selectors.trim(), body)),
                }
            }
        }
        Self { text, doc, shapes, rules, sheet, colors, extra }
    }

    /// An element's own value of a property: `style` first, then classes, then
    /// the attribute.
    fn own(&self, node: Node, name: &str) -> Option<String> {
        let last = |list: &[(String, String)]| list.iter().rev().find(|(k, _)| k == name).map(|(_, v)| v.clone());
        node.attribute("style")
            .and_then(|s| last(&declarations(s)))
            .or_else(|| node.attribute("class")?.split_whitespace().rev().find_map(|c| last(self.rules.get(c)?)))
            .or_else(|| node.attribute(name).map(str::to_owned))
    }

    fn inherited(&self, node: Node, name: &str) -> Option<String> {
        node.ancestors().filter(Node::is_element).find_map(|n| self.own(n, name).filter(|v| v != "inherit"))
    }

    /// The fill or stroke that shows. `None` for none.
    fn paint(&self, node: Node, name: &str) -> Option<String> {
        let value = self.inherited(node, name).unwrap_or_else(|| if name == "fill" { "black" } else { "none" }.to_owned());
        (!value.eq_ignore_ascii_case("none") && !value.eq_ignore_ascii_case("transparent")).then_some(value)
    }

    /// The color a paint shows as, with `currentColor` looked up. A gradient
    /// shows as the color in its middle, which is what a mark keeps.
    fn shown(&self, node: Node, paint: &str) -> Option<String> {
        let color = if paint.eq_ignore_ascii_case("currentColor") { self.inherited(node, "color")? } else { paint.to_owned() };
        let color = match gradient_id(&color).map(str::to_owned) {
            Some(id) => self.gradient_color(&id, 0)?,
            None => color,
        };
        Some(whole_hex(&color).unwrap_or(color))
    }

    fn gradient_color(&self, id: &str, depth: usize) -> Option<String> {
        let gradient = self.doc.descendants().find(|n| n.attribute("id") == Some(id))?;
        let stops: Vec<Node> = gradient.children().filter(|n| n.tag_name().name() == "stop").collect();
        if stops.is_empty() {
            // Its stops can come from another gradient.
            let next = gradient.attributes().find(|a| a.name() == "href")?.value().strip_prefix('#')?;
            return (depth < 8).then(|| self.gradient_color(next, depth + 1)).flatten();
        }
        let stop = stops[stops.len() / 2];
        let color = self.own(stop, "stop-color").unwrap_or_else(|| "black".to_owned());
        (!color.eq_ignore_ascii_case("currentColor")).then_some(color)
    }

    fn role(node: Node) -> Option<ColorRole> {
        node.attribute("class")?.split_whitespace().find_map(ColorRole::from_class)
    }

    /// How see-through a node's paint is, all the way up.
    fn opacity(&self, node: Node, paint: &str) -> f64 {
        let number = |v: Option<String>| v.and_then(|v| v.trim_end_matches('%').parse::<f64>().ok().map(|n| if v.ends_with('%') { n / 100.0 } else { n }));
        let own = node.ancestors().filter(Node::is_element).map(|n| number(self.own(n, "opacity")).unwrap_or(1.0)).product::<f64>();
        own * number(self.inherited(node, &format!("{paint}-opacity"))).unwrap_or(1.0)
    }

    /// A see-through white or black shape: a shade that follows what is under it.
    fn is_shade(&self, node: Node) -> bool {
        ["fill", "stroke"].iter().any(|paint| {
            let shown = self.paint(node, paint).and_then(|p| self.shown(node, &p));
            matches!(shown.as_deref(), Some("#ffffff" | "#000000" | "white" | "black")) && self.opacity(node, paint) < 1.0
        })
    }

    fn describe(&self) -> Scheme {
        let shapes = self
            .shapes
            .iter()
            .enumerate()
            .map(|(index, (node, depth))| {
                let is_group = GROUPS.contains(&node.tag_name().name());
                let label = node.attributes().find(|a| a.name() == "label").or_else(|| node.attributes().find(|a| a.name() == "id"));
                SchemeShape {
                    index,
                    tag: node.tag_name().name().to_owned(),
                    depth: *depth,
                    name: label.map(|a| a.value().to_owned()),
                    role: Self::role(*node),
                    fill: if is_group { self.own(*node, "fill") } else { self.paint(*node, "fill") },
                    stroke: if is_group { self.own(*node, "stroke") } else { self.paint(*node, "stroke") },
                    is_group,
                    shading: node.attribute(WAS).or(node.attribute(WAS_STROKE)).is_some(),
                }
            })
            .collect();
        Scheme { shapes, sheet: self.sheet.map(|_| self.colors.clone()), extra_rules: !self.extra.trim().is_empty() }
    }

    fn index_of(&self, node: Node) -> Option<usize> {
        self.shapes.iter().position(|(n, _)| *n == node)
    }

    /// The shapes `index` stands for: itself, or what is in a group.
    fn targets(&self, index: usize) -> Vec<usize> {
        let (node, _) = self.shapes[index];
        if !GROUPS.contains(&node.tag_name().name()) {
            return vec![index];
        }
        let inside = node.descendants().filter(|n| SHAPES.contains(&n.tag_name().name()));
        inside.filter_map(|n| self.index_of(n)).collect()
    }
}

/// Shapes and groups that are drawn, in file order. Definitions, masks and
/// things from other programs are left out.
fn collect<'a, 'i>(node: Node<'a, 'i>, depth: usize, out: &mut Vec<(Node<'a, 'i>, usize)>) {
    for child in node.children().filter(Node::is_element) {
        let name = child.tag_name().name();
        if child.tag_name().namespace() != Some(SVG_NS) || child.attribute(SHADING).is_some() {
            continue;
        }
        if SHAPES.contains(&name) {
            out.push((child, depth));
        } else if GROUPS.contains(&name) {
            out.push((child, depth));
            collect(child, depth + 1, out);
        }
    }
}

/// Each rule of a style sheet as its selectors and its body.
fn css_rules(css: &str) -> Vec<(String, String)> {
    let css = without_comments(css);
    let mut out = Vec::new();
    let mut rest = css.as_str();
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let end = closing(after);
        out.push((rest[..open].to_owned(), after[..end.min(after.len())].to_owned()));
        rest = after.get(end + 1..).unwrap_or("");
    }
    out
}

/// What a drawing says about colors.
pub fn read(bytes: &[u8]) -> Result<Scheme> {
    let (text, _) = decode(bytes)?;
    let doc = parse(&text)?;
    Ok(Drawing::new(&text, &doc).describe())
}

/// What keeps a drawing from following the colors. Nothing for one that does.
pub fn problems(bytes: &[u8]) -> Result<Vec<SchemeProblem>> {
    let (text, _) = decode(bytes)?;
    let doc = parse(&text)?;
    let d = Drawing::new(&text, &doc);
    let marked: BTreeSet<ColorRole> = d.shapes.iter().filter_map(|(n, _)| Drawing::role(*n)).collect();
    if marked.is_empty() {
        return Ok(vec![SchemeProblem::NotMarked]);
    }
    let mut problems = Vec::new();
    if d.sheet.is_none() {
        problems.push(SchemeProblem::NoSheet);
    } else {
        problems.extend(marked.iter().filter(|r| !d.colors.contains_key(r)).map(|r| SchemeProblem::MissingColor(*r)));
    }
    if !d.extra.trim().is_empty() {
        problems.push(SchemeProblem::ExtraRules);
    }
    let mut fixed = BTreeSet::new();
    for (node, _) in d.shapes.iter().filter(|(n, _)| SHAPES.contains(&n.tag_name().name())) {
        for paint in ["fill", "stroke"] {
            let Some(value) = d.paint(*node, paint) else { continue };
            if value.eq_ignore_ascii_case("currentColor") {
                continue;
            }
            if let Some(id) = gradient_id(&value) {
                // A gradient keeps its colors, unless its stops take the current one.
                let Some(gradient) = doc.descendants().find(|n| n.attribute("id") == Some(id)) else { continue };
                for stop in gradient.descendants().filter(|n| n.tag_name().name() == "stop") {
                    let color = d.own(stop, "stop-color").unwrap_or_else(|| "black".to_owned());
                    if !color.eq_ignore_ascii_case("currentColor") {
                        fixed.insert(whole_hex(&color).unwrap_or(color));
                    }
                }
                continue;
            }
            let color = whole_hex(&value).unwrap_or_else(|| value.to_ascii_lowercase());
            // A see-through white or black layer is a shade that follows what is under it.
            let plain = matches!(color.as_str(), "#ffffff" | "#000000" | "white" | "black");
            if plain && d.opacity(*node, paint) < 1.0 {
                continue;
            }
            fixed.insert(color);
        }
    }
    if !fixed.is_empty() {
        problems.push(SchemeProblem::FixedColors(fixed.into_iter().collect()));
    }
    Ok(problems)
}

/// The shapes whose fill or stroke is this color.
pub fn shapes_with_color(bytes: &[u8], color: &str) -> Result<Vec<usize>> {
    let (text, _) = decode(bytes)?;
    let doc = parse(&text)?;
    let d = Drawing::new(&text, &doc);
    let wanted = whole_hex(color).unwrap_or_else(|| color.to_ascii_lowercase());
    let has = |node: Node| {
        ["fill", "stroke"].iter().any(|p| {
            d.paint(node, p)
                .filter(|v| !v.eq_ignore_ascii_case("currentColor"))
                .is_some_and(|v| whole_hex(&v).unwrap_or_else(|| v.to_ascii_lowercase()) == wanted)
        })
    };
    Ok(d.shapes.iter().enumerate().filter(|(_, (n, _))| SHAPES.contains(&n.tag_name().name()) && has(*n)).map(|(i, _)| i).collect())
}

// ---- The same shape in other icons

/// What a shape in another icon must have to count as the same one.
#[derive(Clone, Debug, PartialEq)]
pub enum Matcher {
    /// The same kind of shape at the same coordinates, with the same
    /// transforms, to a hundredth of a pixel. Shades are left out, as for
    /// `Place`.
    Shape(String),
    /// Drawn in the same place and at the same size, as shares of the canvas.
    /// See-through white and black shades are left out.
    Place { x: f64, y: f64, width: f64, height: f64 },
    /// Filled or outlined with this color.
    Color(String),
}

/// How far a shape may be from the place, as a share of the canvas.
const PLACE_REACH: f64 = 0.015;

/// Attributes that give a shape its geometry.
const GEOMETRY: [&str; 16] = ["d", "x", "y", "width", "height", "rx", "ry", "cx", "cy", "r", "x1", "y1", "x2", "y2", "points", "href"];

impl Matcher {
    /// Shapes like shape `index` of this drawing: `None` for a group.
    pub fn same_shape(bytes: &[u8], index: usize) -> Result<Option<Self>> {
        let (text, _) = decode(bytes)?;
        let doc = parse(&text)?;
        let d = Drawing::new(&text, &doc);
        let (node, _) = *d.shapes.get(index).ok_or_else(|| Error::BadSvg(crate::trf("it has no shape {0}", &[&index])))?;
        Ok((!GROUPS.contains(&node.tag_name().name())).then(|| Self::Shape(geometry(node))))
    }

    /// Shapes in the same place and at the same size as shape `index`.
    pub fn same_place(bytes: &[u8], index: usize) -> Result<Option<Self>> {
        let picker = Picker::new(bytes)?;
        let (w, h) = picker.size;
        Ok(picker.bounds(index).map(|(x, y, bw, bh)| Self::Place { x: x / w, y: y / h, width: bw / w, height: bh / h }))
    }

    /// The shapes of a drawing that match, in file order.
    pub fn find(&self, bytes: &[u8]) -> Result<Vec<usize>> {
        match self {
            Self::Color(color) => shapes_with_color(bytes, color),
            Self::Shape(wanted) => {
                let (text, _) = decode(bytes)?;
                let doc = parse(&text)?;
                let d = Drawing::new(&text, &doc);
                let shapes = d.shapes.iter().enumerate().filter(|(_, (n, _))| SHAPES.contains(&n.tag_name().name()) && !d.is_shade(*n));
                Ok(shapes.filter(|(_, (n, _))| geometry(*n) == *wanted).map(|(i, _)| i).collect())
            }
            Self::Place { x, y, width, height } => {
                let picker = Picker::new(bytes)?;
                let (text, _) = decode(bytes)?;
                let doc = parse(&text)?;
                let d = Drawing::new(&text, &doc);
                let (w, h) = picker.size;
                let near = |a: f64, b: f64| (a - b).abs() <= PLACE_REACH;
                let mut found = Vec::new();
                for (index, (node, _)) in d.shapes.iter().enumerate() {
                    if !SHAPES.contains(&node.tag_name().name()) || d.is_shade(*node) {
                        continue;
                    }
                    let Some((bx, by, bw, bh)) = picker.bounds(index) else { continue };
                    if near(bx / w, *x) && near(by / h, *y) && near(bw / w, *width) && near(bh / h, *height) {
                        found.push(index);
                    }
                }
                Ok(found)
            }
        }
    }
}

/// A shape's kind, geometry and the transforms over it, with numbers
/// rounded so that the same shape written twice reads the same.
fn geometry(node: Node) -> String {
    let mut out = node.tag_name().name().to_owned();
    for name in GEOMETRY {
        if let Some(value) = node.attributes().find(|a| a.name() == name).map(|a| a.value()) {
            out.push_str(&format!(" {name}={}", rounded(value)));
        }
    }
    for transform in node.ancestors().filter_map(|n| n.attribute("transform")) {
        out.push_str(&format!(" transform={}", rounded(transform)));
    }
    out
}

/// Numbers to two decimals; everything else as it is, with spacing evened.
fn rounded(text: &str) -> String {
    let mut out = String::new();
    let mut number = String::new();
    let flush = |number: &mut String, out: &mut String| {
        if number.is_empty() {
            return;
        }
        match number.parse::<f64>() {
            Ok(n) => {
                let n = (n * 100.0).round() / 100.0;
                out.push_str(&format!(" {}", if n == 0.0 { 0.0 } else { n }));
            }
            Err(_) => out.push_str(number),
        }
        number.clear();
    };
    for c in text.chars() {
        let starts_new = (c == '-' || c == '+') && !number.is_empty() && !number.ends_with(['e', 'E']);
        let second_dot = c == '.' && number.contains('.') && !number.contains(['e', 'E']);
        if starts_new || second_dot {
            flush(&mut number, &mut out);
        }
        if c.is_ascii_digit()
            || c == '.'
            || ((c == '-' || c == '+') && (number.is_empty() || number.ends_with(['e', 'E'])))
            || ((c == 'e' || c == 'E') && !number.is_empty())
        {
            number.push(c);
        } else {
            flush(&mut number, &mut out);
            if !c.is_whitespace() && c != ',' {
                out.push(' ');
                out.push(c);
            }
        }
    }
    flush(&mut number, &mut out);
    out.trim().to_owned()
}

// ---- Pointing at shapes

/// One drawn path, and the shapes and groups it belongs to, outermost first.
struct Hit {
    path: resvg::tiny_skia::Path,
    transform: resvg::tiny_skia::Transform,
    fill: Option<resvg::tiny_skia::FillRule>,
    stroke: Option<f32>,
    owners: Vec<usize>,
}

/// Where a drawing's shapes are, for choosing one with the pointer.
pub struct Picker {
    /// The canvas, in the drawing's own pixels.
    pub size: (f64, f64),
    bounds: HashMap<usize, (f64, f64, f64, f64)>,
    hits: Vec<Hit>,
}

impl Picker {
    pub fn new(bytes: &[u8]) -> Result<Self> {
        use resvg::usvg;
        let (text, _) = decode(bytes)?;
        let doc = parse(&text)?;
        let d = Drawing::new(&text, &doc);
        // Each shape gets an id to be found by in the drawn tree. Ones that have
        // one keep it.
        let mut by_id: HashMap<String, usize> = HashMap::new();
        let mut edits = Vec::new();
        for (index, (node, _)) in d.shapes.iter().enumerate() {
            match node.attribute("id") {
                Some(id) => drop(by_id.entry(id.to_owned()).or_insert(index)),
                None => {
                    let id = format!("pictogram-shape-{index}");
                    let start = node.range().start + 1;
                    let at = text[start..].find(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>').map_or(start, |n| start + n);
                    edits.push((at..at, format!(" id=\"{id}\"")));
                    by_id.insert(id, index);
                }
            }
        }
        // The copies that keep a gradient's shading lie over their shapes, so
        // they are left out of what can be pointed at.
        for (n, node) in doc.descendants().filter(|n| n.attribute(SHADING).is_some() && n.attribute("id").is_none()).enumerate() {
            let start = node.range().start + 1;
            let at = text[start..].find(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>').map_or(start, |n| start + n);
            edits.push((at..at, format!(" id=\"pictogram-shading-{n}\"")));
        }
        let tagged = String::from_utf8(finish(&text, edits, false)?).expect("it was text");
        let image_href = usvg::ImageHrefResolver { resolve_string: Box::new(|_, _, _| None), ..Default::default() };
        let resolvers = usvg::Resolvers { image_href };
        let tree = usvg::Tree::from_data(tagged.as_bytes(), &usvg::Options::default(), &resolvers).map_err(|e| Error::BadSvg(e.to_string()))?;
        let mut picker = Self { size: (f64::from(tree.size().width()), f64::from(tree.size().height())), bounds: HashMap::new(), hits: Vec::new() };
        picker.walk(tree.root(), &by_id, &mut Vec::new());
        Ok(picker)
    }

    fn walk(&mut self, group: &resvg::usvg::Group, by_id: &HashMap<String, usize>, owners: &mut Vec<usize>) {
        use resvg::{tiny_skia, usvg::Node};
        for node in group.children() {
            if node.id().starts_with("pictogram-shading-") {
                continue;
            }
            let own = by_id.get(node.id()).copied().filter(|i| owners.last() != Some(i));
            owners.extend(own);
            match node {
                Node::Group(g) => self.walk(g, by_id, owners),
                Node::Path(p) if p.is_visible() => {
                    if let Some(b) = p.abs_stroke_bounding_box().or_else(|| p.abs_bounding_box()) {
                        let rect = (f64::from(b.x()), f64::from(b.y()), f64::from(b.width()), f64::from(b.height()));
                        for owner in owners.iter() {
                            let joined = match self.bounds.get(owner) {
                                Some(&(x, y, w, h)) => {
                                    let (x2, y2) = ((x + w).max(rect.0 + rect.2), (y + h).max(rect.1 + rect.3));
                                    let (x1, y1) = (x.min(rect.0), y.min(rect.1));
                                    (x1, y1, x2 - x1, y2 - y1)
                                }
                                None => rect,
                            };
                            self.bounds.insert(*owner, joined);
                        }
                    }
                    let fill = p.fill().map(|f| match f.rule() {
                        resvg::usvg::FillRule::NonZero => tiny_skia::FillRule::Winding,
                        resvg::usvg::FillRule::EvenOdd => tiny_skia::FillRule::EvenOdd,
                    });
                    let stroke = p.stroke().map(|s| s.width().get());
                    if !owners.is_empty() {
                        self.hits.push(Hit { path: p.data().clone(), transform: p.abs_transform(), fill, stroke, owners: owners.clone() });
                    }
                }
                _ => {}
            }
            if own.is_some() {
                owners.pop();
            }
        }
    }

    /// Where a shape or group is drawn: x, y, width and height on the canvas.
    pub fn bounds(&self, index: usize) -> Option<(f64, f64, f64, f64)> {
        self.bounds.get(&index).copied()
    }

    /// Every shape drawn at a point of the canvas, from the top down, each
    /// followed by the groups it is in. `reach` is how far off a point may be.
    pub fn at(&self, x: f64, y: f64, reach: f64) -> Vec<usize> {
        use resvg::tiny_skia::{Paint, Pixmap, Stroke, Transform};
        let reach = reach.max(0.01) as f32;
        // Three pixels, each `reach` wide, around the point.
        let to_pixels = Transform::from_translate(-x as f32, -y as f32).post_scale(1.0 / reach, 1.0 / reach).post_translate(1.5, 1.5);
        let Some(mut pixmap) = Pixmap::new(3, 3) else { return Vec::new() };
        let paint = Paint { anti_alias: false, ..Paint::default() };
        let mut found = Vec::new();
        for hit in self.hits.iter().rev() {
            pixmap.fill(resvg::tiny_skia::Color::TRANSPARENT);
            let transform = hit.transform.post_concat(to_pixels);
            if let Some(rule) = hit.fill {
                pixmap.fill_path(&hit.path, &paint, rule, transform, None);
            }
            if let Some(width) = hit.stroke {
                pixmap.stroke_path(&hit.path, &paint, &Stroke { width, ..Stroke::default() }, transform, None);
            }
            if pixmap.pixels().iter().any(|p| p.alpha() > 0) {
                for owner in hit.owners.iter().rev() {
                    if !found.contains(owner) {
                        found.push(*owner);
                    }
                }
            }
        }
        found
    }
}

// ---- Changing

/// Text to put in place of a range of the file.
type Edit = (Range<usize>, String);

/// Gives shapes a role, or takes it away with `None`. A group stands for the
/// shapes in it. A shape keeps how it looks: the color it showed becomes the
/// role's color in the file, unless the role has one already.
pub fn mark(bytes: &[u8], shapes: &[usize], role: Option<ColorRole>) -> Result<Vec<u8>> {
    mark_with(bytes, shapes, role, Shading::Flat)
}

/// [`mark`], saying what becomes of gradients.
pub fn mark_with(bytes: &[u8], shapes: &[usize], role: Option<ColorRole>, shading: Shading) -> Result<Vec<u8>> {
    let (text, compressed) = decode(bytes)?;
    let doc = parse(&text)?;
    let d = Drawing::new(&text, &doc);
    if let Some(bad) = shapes.iter().find(|i| **i >= d.shapes.len()) {
        return Err(Error::BadSvg(crate::trf("it has no shape {0}", &[&bad])));
    }
    let mut edits: Vec<Edit> = Vec::new();
    let mut new_classes: HashMap<usize, Option<ColorRole>> = HashMap::new();
    let mut seen_colors: BTreeMap<ColorRole, String> = BTreeMap::new();
    // Gradients given a shading copy already, by id, with the copy's id.
    let mut shaded: HashMap<String, String> = HashMap::new();
    // Shading gradients whose copies are taken away, with how many.
    let mut unshaded: HashMap<String, usize> = HashMap::new();
    let mut targets: BTreeSet<usize> = shapes.iter().flat_map(|i| d.targets(*i)).collect();
    // Shapes chosen one by one, rather than with their group.
    let chosen: BTreeSet<usize> = shapes.iter().copied().filter(|i| !GROUPS.contains(&d.shapes[*i].0.tag_name().name())).collect();
    if role.is_none() {
        // Taking marks away also takes them from the groups themselves.
        targets.extend(shapes.iter().filter(|i| d.shapes[**i].0.tag_name().name() != "use").flat_map(|i| {
            let (node, _) = d.shapes[*i];
            node.descendants().filter_map(|n| d.index_of(n)).collect::<Vec<_>>()
        }));
    }
    for index in targets {
        let (node, _) = d.shapes[index];
        let old = Drawing::role(node);
        match role {
            Some(role) => {
                let is_group = GROUPS.contains(&node.tag_name().name());
                let (fill, stroke) = (d.paint(node, "fill"), d.paint(node, "stroke"));
                let mut paints = Vec::new();
                if fill.is_some() {
                    paints.push("fill");
                }
                let same = |a: &Option<String>, b: &Option<String>| match (a, b) {
                    (Some(a), Some(b)) => d.shown(node, a) == d.shown(node, b),
                    _ => false,
                };
                if stroke.is_some() && (fill.is_none() || same(&fill, &stroke)) {
                    paints.push("stroke");
                }
                if is_group || paints.is_empty() {
                    continue;
                }
                let first = if paints[0] == "fill" { &fill } else { &stroke };
                let shown = first.as_deref().and_then(|p| d.shown(node, p));
                // A see-through white or black shape in a group is a shade, and
                // follows what is under it already.
                let is_shade = matches!(shown.as_deref(), Some("#ffffff" | "#000000" | "white" | "black")) && d.opacity(node, paints[0]) < 1.0;
                if is_shade && !chosen.contains(&index) {
                    continue;
                }
                if let Some(color) = &shown {
                    seen_colors.entry(role).or_insert(color.clone());
                }
                let set: Vec<(&str, &str)> = paints.iter().map(|p| (*p, "currentColor")).collect();
                let mut extra = Vec::new();
                if let (Shading::Keep, Some(reference)) = (shading, shown.as_deref()) {
                    let gradients: Vec<(&str, &str)> = paints
                        .iter()
                        .filter_map(|p| {
                            let paint = if *p == "fill" { fill.as_deref() } else { stroke.as_deref() };
                            Some((*p, paint.and_then(gradient_id)?))
                        })
                        .collect();
                    if let Some((copy, kept)) = shading_edits(&d, node, &gradients, reference, &mut shaded) {
                        for paint in kept {
                            extra.push(if paint == "fill" { (WAS, fill.clone()) } else { (WAS_STROKE, stroke.clone()) });
                        }
                        edits.extend(copy);
                    }
                }
                if shading == Shading::Remove {
                    extra.extend([WAS, WAS_STROKE].into_iter().filter(|a| node.attribute(*a).is_some()).map(|a| (a, None)));
                    if !extra.is_empty() {
                        if let Some((edit, gradients)) = unshade_edit(&d, node) {
                            edits.push(edit);
                            for gradient in gradients {
                                *unshaded.entry(gradient).or_default() += 1;
                            }
                        }
                    }
                }
                edits.extend(tag_edits(&text, node, Some(Some(role)), &set, &extra));
                new_classes.insert(index, Some(role));
            }
            None => {
                let Some(old) = old else { continue };
                let color = d.colors.get(&old).cloned().unwrap_or_else(|| Palette::light(USUAL_ACCENT).color(old).to_owned());
                let own: Vec<&str> =
                    ["fill", "stroke"].into_iter().filter(|p| d.own(node, p).is_some_and(|v| v.eq_ignore_ascii_case("currentColor"))).collect();
                // A gradient kept under a shading copy comes back.
                let (was, was_stroke) = (node.attribute(WAS), node.attribute(WAS_STROKE));
                let set: Vec<(&str, &str)> = own.iter().map(|p| (*p, if *p == "fill" { was } else { was_stroke }.unwrap_or(&color))).collect();
                let extra: Vec<(&str, Option<String>)> =
                    [(WAS, was), (WAS_STROKE, was_stroke)].into_iter().filter(|(_, v)| v.is_some()).map(|(k, _)| (k, None)).collect();
                edits.extend(tag_edits(&text, node, Some(None), &set, &extra));
                if !extra.is_empty() {
                    if let Some((edit, gradients)) = unshade_edit(&d, node) {
                        edits.push(edit);
                        for gradient in gradients {
                            *unshaded.entry(gradient).or_default() += 1;
                        }
                    }
                }
                new_classes.insert(index, None);
            }
        }
    }
    // A shading gradient nothing uses any more goes too.
    for (id, removed) in unshaded {
        let used = d.text.matches(&format!("url(#{id})")).count();
        if let Some(gradient) = d.doc.descendants().find(|n| n.attribute("id") == Some(id.as_str())).filter(|_| used <= removed) {
            edits.push((with_line(d.text, gradient.range()), String::new()));
        }
    }
    if edits.is_empty() {
        return Ok(bytes.to_vec());
    }

    // The roles still in use once the edits are made.
    let mut used = BTreeSet::new();
    for node in doc.descendants().filter(Node::is_element) {
        let role = match d.index_of(node).and_then(|i| new_classes.get(&i)) {
            Some(changed) => *changed,
            None => Drawing::role(node),
        };
        used.extend(role);
    }
    let colors: BTreeMap<ColorRole, String> = used
        .into_iter()
        .map(|r| {
            let color = d.colors.get(&r).or_else(|| seen_colors.get(&r)).cloned();
            (r, color.unwrap_or_else(|| Palette::light(USUAL_ACCENT).color(r).to_owned()))
        })
        .collect();
    edits.extend(sheet_edits(&d, &colors));
    finish(&text, edits, compressed)
}

/// Gives the roles new colors in the file, such as the accent of one accent
/// version. Roles that `color` gives `None` for keep theirs. A drawing
/// without a sheet stays as it is.
fn with_colors(text: &str, color: impl Fn(ColorRole) -> Option<String>) -> Option<String> {
    if !text.contains(SHEET) {
        return None;
    }
    let doc = parse(text).ok()?;
    let d = Drawing::new(text, &doc);
    d.sheet?;
    let mut colors = d.colors.clone();
    let mut changed = false;
    for (role, old) in &mut colors {
        if let Some(new) = color(*role).filter(|n| n != old) {
            *old = new;
            changed = true;
        }
    }
    if !changed {
        return None;
    }
    let out = finish(text, sheet_edits(&d, &colors), false).ok()?;
    String::from_utf8(out).ok()
}

/// The drawing as a desktop with these colors shows it, as KDE does: the
/// whole sheet is swapped for one with every role. `None` without a sheet.
pub fn recolor(bytes: &[u8], palette: &Palette) -> Option<Vec<u8>> {
    // Most drawings have no sheet, and this is how to tell quickly.
    let is_packed = bytes.starts_with(&[0x1f, 0x8b]);
    if !is_packed && !bytes.windows(SHEET.len()).any(|w| w == SHEET.as_bytes()) {
        return None;
    }
    let (text, _) = decode(bytes).ok()?;
    let doc = parse(&text).ok()?;
    let d = Drawing::new(&text, &doc);
    let sheet = d.sheet?;
    let rules: String = ColorRole::ALL.iter().map(|r| format!(".{} {{ color:{}; }}\n", r.class(), palette.color(*r))).collect();
    let tag = format!("<style type=\"text/css\" id=\"{SHEET}\">{rules}</style>");
    let mut out = text[..sheet.range().start].to_owned();
    out.push_str(&tag);
    out.push_str(&text[sheet.range().end..]);
    Some(out.into_bytes())
}

/// For an accent version: the accent roles take its color.
pub(crate) fn with_accent(svg: &str, accent: &str) -> Option<String> {
    with_colors(svg, |role| role.follows_accent().then(|| accent.to_owned()))
}

/// Applies the edits, checks the result and packs it again if it was packed.
fn finish(text: &str, mut edits: Vec<Edit>, compressed: bool) -> Result<Vec<u8>> {
    edits.sort_by_key(|(r, _)| (r.start, r.end));
    let mut out = String::with_capacity(text.len() + 256);
    let mut done = 0;
    for (range, new) in edits {
        if range.start < done {
            continue; // Inside something already replaced.
        }
        out.push_str(&text[done..range.start]);
        out.push_str(&new);
        done = range.end;
    }
    out.push_str(&text[done..]);
    parse(&out)?;
    Ok(encode(out, compressed))
}

/// The edits that set an element's class and paints. `class` is `None` to
/// leave the class alone, `Some(None)` to take the role away and `Some(role)`
/// to give one. Each paint in `set` goes in its `style`; an attribute of the
/// same name goes away, since it would be in the way.
fn tag_edits(text: &str, node: Node, class: Option<Option<ColorRole>>, set: &[(&str, &str)], extra: &[(&str, Option<String>)]) -> Vec<Edit> {
    let mut edits = Vec::new();
    let mut added = String::new();
    let mut attribute =
        |name: &str, value: Option<String>, added: &mut String| match (node.attributes().find(|a| a.name() == name && a.namespace().is_none()), value) {
            (Some(a), Some(v)) => edits.push((a.range_value(), escape(&v))),
            (Some(a), None) => {
                let mut start = a.range().start;
                while start > 0 && text.as_bytes()[start - 1].is_ascii_whitespace() {
                    start -= 1;
                }
                edits.push((start..a.range().end, String::new()));
            }
            (None, Some(v)) => added.push_str(&format!(" {name}=\"{}\"", escape(&v))),
            (None, None) => {}
        };
    if let Some(role) = class {
        let mut classes: Vec<&str> = node.attribute("class").unwrap_or("").split_whitespace().filter(|c| !c.starts_with(PREFIX)).collect();
        if let Some(role) = role {
            classes.push(role.class());
        }
        attribute("class", (!classes.is_empty()).then(|| classes.join(" ")), &mut added);
    }
    if !set.is_empty() {
        let mut style: Vec<(String, String)> = node.attribute("style").map(declarations).unwrap_or_default();
        style.retain(|(k, _)| !set.iter().any(|(p, _)| p == k));
        style.extend(set.iter().map(|(p, v)| ((*p).to_owned(), (*v).to_owned())));
        let style = style.iter().map(|(k, v)| format!("{k}:{v}")).collect::<Vec<_>>().join(";");
        attribute("style", Some(style), &mut added);
        for (paint, _) in set {
            attribute(paint, None, &mut added);
        }
    }
    for (name, value) in extra {
        attribute(name, value.clone(), &mut added);
    }
    if !added.is_empty() {
        let start = node.range().start + 1;
        let name_end = text[start..].find(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>').map_or(start, |n| start + n);
        edits.push((name_end..name_end, added));
    }
    edits
}

/// The id in a paint such as `url(#a)`.
fn gradient_id(paint: &str) -> Option<&str> {
    let inside = paint.trim().strip_prefix("url(")?.split(')').next()?;
    inside.trim().trim_matches(['"', '\'']).strip_prefix('#')
}

/// How light a color is, as compositing sees it: 0 black, 1 white. Any CSS
/// color will do, such as `#3584e4`, `rgb(255, 247, 208)` or `white`.
fn lightness(color: &str) -> Option<f64> {
    let c: svgtypes::Color = color.trim().parse().ok()?;
    Some((0.2126 * f64::from(c.red) + 0.7152 * f64::from(c.green) + 0.0722 * f64::from(c.blue)) / 255.0)
}

/// Attributes of a gradient that give its geometry.
const GRADIENT: [&str; 13] = ["x1", "y1", "x2", "y2", "cx", "cy", "r", "fx", "fy", "fr", "gradientUnits", "gradientTransform", "spreadMethod"];

/// The edits that keep a shape's gradients as shading: for each gradient
/// paint, a copy of the gradient whose stops are white or black, as
/// see-through as needed to lighten or darken `reference` to each stop's
/// color, and a copy of the shape painted with them, laid over the shape.
/// Also says which paints keep their shading. `None` when none can, as for a
/// shape with things inside it.
fn shading_edits(
    d: &Drawing,
    node: Node,
    gradients: &[(&'static str, &str)],
    reference: &str,
    shaded: &mut HashMap<String, String>,
) -> Option<(Vec<Edit>, Vec<&'static str>)> {
    if node.children().any(|c| c.is_element()) || matches!(node.tag_name().name(), "use" | "text") {
        return None;
    }
    let base = lightness(reference)?;
    let mut edits = Vec::new();
    let mut copies: Vec<(&'static str, String)> = Vec::new();
    for (paint, id) in gradients {
        let copy = match shaded.get(*id) {
            Some(copy) => Some(copy.clone()),
            None => shading_gradient(d, id, base).map(|(copy, edit)| {
                edits.push(edit);
                shaded.insert((*id).to_owned(), copy.clone());
                copy
            }),
        };
        copies.extend(copy.map(|c| (*paint, c)));
    }
    if copies.is_empty() {
        return None;
    }
    let copy_of = |paint: &str| copies.iter().find(|(p, _)| *p == paint).map(|(_, c)| c.as_str());
    let (fill, stroke) = (copy_of("fill"), copy_of("stroke"));
    // The shape again, filled with the shading and drawn nothing else.
    let tag = qualified_name(d.text, node);
    let mut out = format!("<{tag}");
    // A stroke's look stays only when it keeps its shading.
    let other_stroke = |name: &str| name.starts_with("stroke-") && stroke.is_none();
    for a in node.attributes() {
        let name = a.name();
        let skip = a.namespace().is_some()
            || matches!(name, "id" | "class" | "style" | "fill" | "stroke" | "filter" | "mask")
            || other_stroke(name)
            || name.starts_with("data-pictogram");
        if !skip {
            out.push_str(&format!(" {name}=\"{}\"", escape(a.value())));
        }
    }
    let style: Vec<String> = node
        .attribute("style")
        .map(declarations)
        .unwrap_or_default()
        .into_iter()
        .filter(|(k, _)| !(k == "fill" || k == "stroke" || other_stroke(k) || k == "filter" || k == "mask"))
        .map(|(k, v)| format!("{k}:{v}"))
        .collect();
    if !style.is_empty() {
        out.push_str(&format!(" style=\"{}\"", escape(&style.join(";"))));
    }
    let paint = |copy: Option<&str>| copy.map_or("none".to_owned(), |c| format!("url(#{c})"));
    out.push_str(&format!(" fill=\"{}\" stroke=\"{}\" {SHADING}=\"\"/>", paint(fill), paint(stroke)));
    let indent = indent_before(node);
    edits.push((node.range().end..node.range().end, format!("\n{indent}{out}")));
    Some((edits, copies.into_iter().map(|(p, _)| p).collect()))
}

/// A copy of gradient `id` as white and black stops that lighten or darken a
/// color as light as `base` to each stop's color, with the edit that adds it
/// after the gradient.
fn shading_gradient(d: &Drawing, id: &str, base: f64) -> Option<(String, Edit)> {
    // The gradient and the ones it takes things from.
    let mut chain = Vec::new();
    let mut next = Some(id.to_owned());
    while let Some(at) = next.take().filter(|_| chain.len() < 8) {
        // A link to nothing ends the chain, as it does for renderers.
        let Some(found) = d.doc.descendants().find(|n| n.attribute("id") == Some(at.as_str()) && n.tag_name().name().ends_with("Gradient")) else {
            break;
        };
        next = found.attributes().find(|a| a.name() == "href").and_then(|a| a.value().strip_prefix('#')).map(str::to_owned);
        chain.push(found);
    }
    let first = *chain.first()?;
    let stops: Vec<Node> = chain.iter().find_map(|g| {
        let stops: Vec<Node> = g.children().filter(|n| n.tag_name().name() == "stop").collect();
        (!stops.is_empty()).then_some(stops)
    })?;
    let mut copy_id = format!("{id}-shading");
    while d.doc.descendants().any(|n| n.attribute("id") == Some(copy_id.as_str())) {
        copy_id.push('-');
    }
    let tag = qualified_name(d.text, first);
    let mut out = format!("<{tag} id=\"{copy_id}\"");
    for name in GRADIENT {
        if let Some(value) = chain.iter().find_map(|g| g.attributes().find(|a| a.name() == name && a.namespace().is_none()).map(|a| a.value())) {
            out.push_str(&format!(" {name}=\"{}\"", escape(value)));
        }
    }
    out.push('>');
    let offset = |stop: Node| {
        let text = d.own(stop, "offset").unwrap_or_else(|| "0".to_owned());
        let n = text.trim_end_matches('%').trim().parse::<f64>().unwrap_or(0.0);
        (if text.ends_with('%') { n / 100.0 } else { n }).clamp(0.0, 1.0)
    };
    // How much white (above 0) or black (below) each stop needs.
    let shade = |stop: Node| {
        let color = d.own(stop, "stop-color").unwrap_or_else(|| "black".to_owned());
        let light = lightness(&color).unwrap_or(base);
        if light >= base {
            if base >= 0.999 {
                0.0
            } else {
                (light - base) / (1.0 - base)
            }
        } else if base <= 0.001 {
            0.0
        } else {
            -(base - light) / base
        }
    };
    // White stops lighten and black ones darken. A stop that changes
    // nothing is see-through, but its color still blends with its
    // neighbors', so it takes theirs: two stops in one place where
    // lightening turns to darkening.
    let stop = |at: f64, white: bool, amount: f64| {
        let color = if white { "#ffffff" } else { "#000000" };
        format!("<stop offset=\"{}\" style=\"stop-color:{color};stop-opacity:{}\"/>", round(at), round(amount.abs().min(1.0)))
    };
    let mut points: Vec<(f64, f64)> = Vec::new();
    for s in stops {
        let (at, amount) = (offset(s), shade(s));
        // Where lighter turns to darker between two stops, the
        // shading passes through nothing.
        if let Some(&(was_at, was)) = points.last() {
            if was * amount < 0.0 {
                points.push((was_at + (at - was_at) * (was / (was - amount)), 0.0));
            }
        }
        points.push((at.max(points.last().map_or(0.0, |p| p.0)), amount));
    }
    let sign = |i: usize, step: isize| {
        let mut i = i as isize + step;
        while i >= 0 && (i as usize) < points.len() {
            let a = points[i as usize].1;
            if a.abs() > 1e-9 {
                return Some(a > 0.0);
            }
            i += step;
        }
        None
    };
    for (i, &(at, amount)) in points.iter().enumerate() {
        if amount.abs() > 1e-9 {
            out.push_str(&stop(at, amount > 0.0, amount));
            continue;
        }
        let (before, after) = (sign(i, -1), sign(i, 1));
        let before = before.or(after).unwrap_or(true);
        out.push_str(&stop(at, before, 0.0));
        if let Some(after) = after.filter(|a| *a != before) {
            out.push_str(&stop(at, after, 0.0));
        }
    }
    out.push_str(&format!("</{tag}>"));
    let indent = indent_before(first);
    Some((copy_id, (first.range().end..first.range().end, format!("\n{indent}{out}"))))
}

/// The edit that takes away a shape's shading copy, with the ids of the
/// gradients the copy is painted with.
fn unshade_edit(d: &Drawing, node: Node) -> Option<(Edit, Vec<String>)> {
    let copy = node.next_siblings().skip(1).find(|n| n.is_element()).filter(|n| n.attribute(SHADING).is_some())?;
    let gradients = ["fill", "stroke"].into_iter().filter_map(|p| copy.attribute(p).and_then(gradient_id)).map(str::to_owned).collect();
    Some(((with_line(d.text, copy.range()), String::new()), gradients))
}

/// A range, with the spaces and line break before it.
fn with_line(text: &str, range: Range<usize>) -> Range<usize> {
    let mut start = range.start;
    while start > 0 && matches!(text.as_bytes()[start - 1], b' ' | b'\t') {
        start -= 1;
    }
    if start > 0 && text.as_bytes()[start - 1] == b'\n' {
        start -= 1;
    }
    start..range.end
}

/// An element's name as the file writes it, with any prefix.
fn qualified_name(text: &str, node: Node) -> String {
    let start = node.range().start + 1;
    let end = text[start..].find(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>').map_or(text.len(), |n| start + n);
    text[start..end].to_owned()
}

fn round(n: f64) -> String {
    let n = (n * 1000.0).round() / 1000.0;
    format!("{}", if n == 0.0 { 0.0 } else { n })
}

fn escape(value: &str) -> String {
    value.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;")
}

/// The whitespace a node's line starts with, from the text before it.
fn indent_before(node: Node) -> String {
    let before = node.prev_sibling().and_then(|n| n.text()).unwrap_or("");
    if before.trim().is_empty() {
        before.rsplit('\n').next().unwrap_or("").to_owned()
    } else {
        String::new()
    }
}

/// The edits that make the sheet hold `colors` and only those. No colors
/// takes the sheet away. Other rules it had move to a sheet of their own.
fn sheet_edits(d: &Drawing, colors: &BTreeMap<ColorRole, String>) -> Vec<Edit> {
    let root = d.doc.root_element();
    let (at, indent, inside) = match d.sheet {
        Some(sheet) => {
            let mut start = sheet.range().start;
            // Taking it away takes its line too.
            if colors.is_empty() && d.extra.trim().is_empty() {
                while start > 0 && matches!(d.text.as_bytes()[start - 1], b' ' | b'\t') {
                    start -= 1;
                }
                if start > 0 && d.text.as_bytes()[start - 1] == b'\n' {
                    start -= 1;
                }
            }
            (start..sheet.range().end, indent_before(sheet), false)
        }
        None => match root.first_child() {
            Some(first) => (first.range().start..first.range().start, indent_of_children(root), true),
            None => return Vec::new(),
        },
    };
    let mut new = String::new();
    let nl = |indent: &str| format!("\n{indent}");
    if !colors.is_empty() {
        if inside {
            new.push_str(&nl(&indent));
        }
        new.push_str(&format!("<style type=\"text/css\" id=\"{SHEET}\">"));
        for (role, color) in colors {
            new.push_str(&format!("{}  .{} {{ color:{}; }}", nl(&indent), role.class(), color));
        }
        new.push_str(&format!("{}</style>", nl(&indent)));
    }
    if !d.extra.trim().is_empty() {
        if !new.is_empty() || inside {
            new.push_str(&nl(&indent));
        }
        new.push_str(&format!("<style type=\"text/css\">{}</style>", escape_text(d.extra.trim())));
    }
    vec![(at, new)]
}

/// The whitespace the root's children start their lines with.
fn indent_of_children(root: Node) -> String {
    let first = root.first_child().and_then(|n| n.text()).unwrap_or("");
    if first.trim().is_empty() && first.contains('\n') {
        first.rsplit('\n').next().unwrap_or("").to_owned()
    } else {
        "  ".to_owned()
    }
}

fn escape_text(css: &str) -> String {
    css.replace('&', "&amp;").replace('<', "&lt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64">
  <rect x="4" y="4" width="56" height="56" rx="14" fill="#fafafb"/>
  <g id="logo">
    <path d="M20 20h24v24z" style="fill:#3584e4;opacity:1"/>
    <circle cx="32" cy="32" r="4" fill="#ffffff" fill-opacity=".3"/>
  </g>
</svg>
"##;

    fn text(bytes: Vec<u8>) -> String {
        String::from_utf8(bytes).unwrap()
    }

    #[test]
    fn lists_shapes_and_groups() {
        let s = read(PLAIN.as_bytes()).unwrap();
        let tags: Vec<_> = s.shapes.iter().map(|s| (s.tag.as_str(), s.depth, s.fill.as_deref())).collect();
        assert_eq!(tags, [("rect", 0, Some("#fafafb")), ("g", 0, None), ("path", 1, Some("#3584e4")), ("circle", 1, Some("#ffffff"))]);
        assert_eq!(s.shapes[1].name.as_deref(), Some("logo"));
        assert!(!s.is_marked() && s.sheet.is_none());
        assert_eq!(problems(PLAIN.as_bytes()).unwrap(), [SchemeProblem::NotMarked]);
    }

    #[test]
    fn marking_changes_only_the_shapes_and_the_sheet() {
        let once = text(mark(PLAIN.as_bytes(), &[0], Some(ColorRole::Background)).unwrap());
        let twice = text(mark(once.as_bytes(), &[1], Some(ColorRole::Accent)).unwrap());
        assert_eq!(
            twice,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64">
  <style type="text/css" id="current-color-scheme">
    .ColorScheme-Background { color:#fafafb; }
    .ColorScheme-Accent { color:#3584e4; }
  </style>
  <rect class="ColorScheme-Background" style="fill:currentColor" x="4" y="4" width="56" height="56" rx="14"/>
  <g id="logo">
    <path class="ColorScheme-Accent" d="M20 20h24v24z" style="opacity:1;fill:currentColor"/>
    <circle cx="32" cy="32" r="4" fill="#ffffff" fill-opacity=".3"/>
  </g>
</svg>
"##
        );
        let s = read(twice.as_bytes()).unwrap();
        assert_eq!(s.roles(), [ColorRole::Background, ColorRole::Accent].into());
        assert!(s.shapes[0].follows() && s.shapes[2].follows() && !s.shapes[3].follows());
        // The first color seen for a role stays its color in the file.
        assert_eq!(s.sheet.unwrap()[&ColorRole::Accent], "#3584e4");
        assert_eq!(problems(twice.as_bytes()).unwrap(), []);
    }

    #[test]
    fn taking_marks_away_brings_the_colors_back_and_the_sheet_goes() {
        let marked = text(mark(PLAIN.as_bytes(), &[0], Some(ColorRole::Background)).unwrap());
        let plain = text(mark(marked.as_bytes(), &[0], None).unwrap());
        assert!(!plain.contains(SHEET) && !plain.contains("ColorScheme"), "{plain}");
        assert!(plain.contains(r#"<rect style="fill:#fafafb" x="4""#), "{plain}");
        assert_eq!(read(plain.as_bytes()).unwrap().shapes[0].fill.as_deref(), Some("#fafafb"));
        // A role that is still used keeps its color.
        let two = text(mark(PLAIN.as_bytes(), &[0, 2], Some(ColorRole::Accent)).unwrap());
        let one = text(mark(two.as_bytes(), &[2], None).unwrap());
        assert!(one.contains(".ColorScheme-Accent { color:#fafafb; }") && one.contains("fill:#fafafb"), "{one}");
    }

    #[test]
    fn strokes_and_other_rules() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg"><style id="current-color-scheme">.ColorScheme-Text{color:#232629}.x{fill:red}</style><path class="x" d="M0 0h4"/><path d="M0 0h8" fill="none" stroke="#232629"/></svg>"##;
        let s = read(svg.as_bytes()).unwrap();
        assert!(s.extra_rules);
        assert_eq!(s.shapes[0].fill.as_deref(), Some("red"));
        let marked = text(mark(svg.as_bytes(), &[1], Some(ColorRole::Text)).unwrap());
        assert!(marked.contains(r#"<path class="ColorScheme-Text" style="stroke:currentColor" d="M0 0h8" fill="none"/>"#), "{marked}");
        // The other rule still styles its shape, from a sheet of its own.
        assert!(marked.contains(r#"<style type="text/css">.x {fill:red}</style>"#), "{marked}");
        assert_eq!(read(marked.as_bytes()).unwrap().shapes[0].fill.as_deref(), Some("red"));
        assert!(!read(marked.as_bytes()).unwrap().extra_rules);
        assert_eq!(problems(marked.as_bytes()).unwrap(), [SchemeProblem::FixedColors(vec!["red".into()])]);
    }

    #[test]
    fn problems_are_found() {
        let no_sheet = r##"<svg xmlns="http://www.w3.org/2000/svg"><path class="ColorScheme-Accent" style="fill:currentColor" d="M0 0h4"/><path fill="#123456" d="M0 0h4"/><path fill="#000" opacity=".2" d="M0 0h4"/></svg>"##;
        assert_eq!(problems(no_sheet.as_bytes()).unwrap(), [SchemeProblem::NoSheet, SchemeProblem::FixedColors(vec!["#123456".into()])]);
        let missing = no_sheet.replace("<path class", r#"<style id="current-color-scheme">.ColorScheme-Text{color:#000}</style><path class"#);
        assert_eq!(problems(missing.as_bytes()).unwrap()[0], SchemeProblem::MissingColor(ColorRole::Accent));
    }

    #[test]
    fn recoloring_swaps_the_sheet() {
        let marked = mark(PLAIN.as_bytes(), &[0, 2], Some(ColorRole::Accent)).unwrap();
        let dark = text(recolor(&marked, &Palette::dark("#e62d42")).unwrap());
        assert!(dark.contains(".ColorScheme-Accent { color:#e62d42; }") && dark.contains(".ColorScheme-Background { color:#222226; }"));
        assert!(recolor(PLAIN.as_bytes(), &Palette::dark("#e62d42")).is_none());
        let red = with_accent(&text(marked), "#e62d42").unwrap();
        assert!(red.contains(".ColorScheme-Accent { color:#e62d42; }"), "{red}");
    }

    #[test]
    fn a_gradient_keeps_its_middle_color() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"><defs><linearGradient id="a"><stop stop-color="#111"/><stop offset="1" style="stop-color:#2a2a2e"/></linearGradient><linearGradient id="b" xlink:href="#a"/></defs><rect fill="url(#b)" width="4" height="4"/></svg>"##;
        let marked = text(mark(svg.as_bytes(), &[0], Some(ColorRole::Background)).unwrap());
        assert!(marked.contains(".ColorScheme-Background { color:#2a2a2e; }"), "{marked}");
    }

    const RAMP: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="16" height="16">
  <defs>
    <linearGradient id="g"><stop offset="0" stop-color="#99c1f1"/><stop offset=".5" stop-color="#3584e4"/><stop offset="1" stop-color="#1a5fb4"/></linearGradient>
    <linearGradient id="r" xlink:href="#g" x1="0" y1="0" x2="0" y2="16" gradientUnits="userSpaceOnUse"/>
  </defs>
  <rect width="16" height="16" fill="#ffffff"/>
  <rect x="2" y="2" width="12" height="12" style="fill:url(#r)"/>
</svg>
"##;

    /// Each row's color down the middle of a drawing, as resvg draws it.
    fn column(svg: &[u8]) -> Vec<[u8; 4]> {
        let tree = resvg::usvg::Tree::from_data(svg, &Default::default(), &Default::default()).unwrap();
        let mut pixmap = resvg::tiny_skia::Pixmap::new(16, 16).unwrap();
        resvg::render(&tree, Default::default(), &mut pixmap.as_mut());
        (0..16).map(|y| pixmap.pixel(8, y).unwrap().demultiply()).map(|c| [c.red(), c.green(), c.blue(), c.alpha()]).collect()
    }

    #[test]
    fn a_gradient_can_keep_its_shading() {
        let marked = mark_with(RAMP.as_bytes(), &[1], Some(ColorRole::Accent), Shading::Keep).unwrap();
        let saved = text(marked.clone());
        assert!(saved.contains(".ColorScheme-Accent { color:#3584e4; }"), "{saved}");
        assert!(saved.contains(r#"id="r-shading""#) && saved.contains(SHADING), "{saved}");
        // The copy isn't a shape to mark, and nothing is wrong with the file.
        assert_eq!(read(&marked).unwrap().shapes.len(), 2);
        let flat = mark(RAMP.as_bytes(), &[1], Some(ColorRole::Accent)).unwrap();
        assert_eq!(problems(&marked).unwrap(), problems(&flat).unwrap(), "the white backdrop is left as it is");
        assert_eq!(Picker::new(&marked).unwrap().at(8.0, 8.0, 0.5), [1, 0]);
        // Drawn as saved, it is as light and dark as it was. Black darkens
        // every channel alike, and the dark blue is a little bluer than that,
        // so the colors are only close.
        let luma = |c: &[u8; 4]| 0.2126 * f64::from(c[0]) + 0.7152 * f64::from(c[1]) + 0.0722 * f64::from(c[2]);
        for (y, (a, b)) in column(RAMP.as_bytes()).iter().zip(column(&marked)).enumerate() {
            assert!((luma(a) - luma(&b)).abs() <= 2.5, "row {y}: {a:?} and {b:?}");
            assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 16), "row {y}: {a:?} and {b:?}");
        }
        // With another accent, the top is lighter than the middle and the
        // bottom darker, and the middle is the accent.
        let red = recolor(&marked, &Palette::light("#e01b24")).unwrap();
        let rows = column(&red);
        let light = |c: [u8; 4]| u32::from(c[0]) + u32::from(c[1]) + u32::from(c[2]);
        assert!(light(rows[3]) > light(rows[8]) && light(rows[8]) > light(rows[13]), "{rows:?}");
        assert!(rows[8][0] > 180 && rows[8][1] < 80, "{:?}", rows[8]);
        // A flat mark has no ramp.
        let flat = recolor(&flat, &Palette::light("#e01b24")).unwrap();
        assert_eq!(column(&flat)[3], column(&flat)[13]);
        // Marking again with another role keeps one copy.
        let again = text(mark_with(&marked, &[1], Some(ColorRole::Highlight), Shading::Keep).unwrap());
        assert_eq!(again.matches(SHADING).count(), 1, "{again}");
        assert!(read(&marked).unwrap().shapes[1].shading);
        // Taking only the shading away leaves the role's flat color.
        let removed = mark_with(&marked, &[1], Some(ColorRole::Accent), Shading::Remove).unwrap();
        let removed_text = text(removed.clone());
        assert!(!removed_text.contains("shading") && !removed_text.contains(WAS) && removed_text.contains("fill:currentColor"), "{removed_text}");
        assert!(!read(&removed).unwrap().shapes[1].shading);
        // Taking the mark away gives the gradient back and takes the copy away.
        let back = text(mark(&marked, &[1], None).unwrap());
        assert!(back.contains("url(#r)") && !back.contains("shading") && !back.contains(WAS) && !back.contains(SHEET), "{back}");
        assert_eq!(column(back.as_bytes()), column(RAMP.as_bytes()));
    }

    #[test]
    fn a_stroke_with_the_same_gradient_keeps_its_shading_too() {
        let svg = RAMP.replace(r#"style="fill:url(#r)""#, r#"fill="url(#r)" stroke="url(#r)" stroke-width="2""#);
        let marked = mark_with(svg.as_bytes(), &[1], Some(ColorRole::Accent), Shading::Keep).unwrap();
        let saved = text(marked.clone());
        assert!(saved.contains(r#"fill="url(#r-shading)" stroke="url(#r-shading)""#) && saved.contains(r#"stroke-width="2""#), "{saved}");
        let back = text(mark(&marked, &[1], None).unwrap());
        assert!(back.contains(r#"fill:url(#r);stroke:url(#r)"#) && !back.contains("shading"), "{back}");
    }

    #[test]
    fn shapes_are_found_under_the_pointer() {
        let picker = Picker::new(PLAIN.as_bytes()).unwrap();
        assert_eq!(picker.size, (64.0, 64.0));
        assert_eq!(picker.at(40.0, 30.0, 0.5), [2, 1, 0], "the logo's path, its group, the backdrop under them");
        assert_eq!(picker.at(30.0, 40.0, 0.5), [0], "beside the triangle, the backdrop");
        assert_eq!(picker.at(32.0, 32.0, 0.5), [3, 1, 2, 0], "the dot on top, then what is under it");
        assert!(picker.at(1.0, 1.0, 0.5).is_empty(), "outside the rounded corner");
        assert_eq!(picker.bounds(1), Some((20.0, 20.0, 24.0, 24.0)));
    }

    #[test]
    fn the_same_shape_is_found_in_other_drawings() {
        let other = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64">
  <rect rx="14.0001" height="56" width="56" y="4" x="4" style="fill:#123456"/>
  <path d="m 20,20 h 24 v 24 z" fill="#000"/>
  <rect x="4" y="4" width="56" height="56" rx="14" fill="#fff" opacity=".2"/>
</svg>"##;
        let shape = Matcher::same_shape(PLAIN.as_bytes(), 0).unwrap().unwrap();
        assert_eq!(shape.find(other.as_bytes()).unwrap(), [0], "the same rectangle written another way, not the shade over it");
        assert!(Matcher::same_shape(PLAIN.as_bytes(), 1).unwrap().is_none(), "a group isn't a shape");
        // The path is written differently, but it is in the same place.
        let place = Matcher::same_place(PLAIN.as_bytes(), 2).unwrap().unwrap();
        assert_eq!(place.find(other.as_bytes()).unwrap(), [1]);
        // The backdrop's place leaves out the see-through shade over it.
        let backdrop = Matcher::same_place(PLAIN.as_bytes(), 0).unwrap().unwrap();
        assert_eq!(backdrop.find(other.as_bytes()).unwrap(), [0]);
        assert_eq!(Matcher::Color("#123456".into()).find(other.as_bytes()).unwrap(), [0]);
        assert_eq!(rounded("M20.004,1e1-3.5.5"), "M 20 10 -3.5 0.5");
    }

    #[test]
    fn packed_drawings_stay_packed() {
        let packed = encode(PLAIN.to_owned(), true);
        let marked = mark(&packed, &[0], Some(ColorRole::Background)).unwrap();
        assert!(marked.starts_with(&[0x1f, 0x8b]));
        assert!(decode(&marked).unwrap().0.contains(SHEET));
        assert_eq!(shapes_with_color(&packed, "#3584E4").unwrap(), [2]);
    }
}
