//! Accent colors: finding the colors of a drawing that follow the accent, and
//! drawing it in another one.
//!
//! The color math follows Adwair's `make/generator/colors.py` (GPL-3.0, by
//! kusaida), so that both give the same files.

use std::collections::HashMap;

use base64::{engine::general_purpose::STANDARD, Engine};

/// How an icon follows the accent color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AccentRule {
    /// The same in every accent.
    Off,
    /// Every color in a range of hues shifts; the rest stays.
    Hue(HueRange),
    /// The accent's own shades are exchanged one for one, as in folders.
    Swap,
}

/// Hues in degrees. A range may pass through 0, such as 340 to 12 for reds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HueRange {
    pub from: f64,
    pub to: f64,
    /// Least saturation, from 0 to 1, so that greys stay grey.
    pub saturation: f64,
}

impl HueRange {
    pub fn contains(&self, color: &str) -> bool {
        let (hue, saturation) = hue_and_saturation(color);
        let hue_fits = if self.from <= self.to { (self.from..=self.to).contains(&hue) } else { hue >= self.from || hue <= self.to };
        hue_fits && saturation >= self.saturation
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Accent {
    pub name: &'static str,
    /// Folders use these two and tints of them.
    pub main: &'static str,
    pub light: &'static str,
    app_main: &'static str,
    app_light: &'static str,
    spread: f64,
    chroma: f64,
}

const fn accent(name: &'static str, main: &'static str, light: &'static str) -> Accent {
    Accent { name, main, light, app_main: main, app_light: light, spread: 1.0, chroma: 1.0 }
}

pub const ACCENTS: [Accent; 9] = [
    accent("blue", "#3a87e5", "#93c0ea"),
    accent("teal", "#2190a4", "#53c6d0"),
    accent("green", "#3a944a", "#72ba79"),
    Accent { app_main: "#f5a831", app_light: "#f9c46a", ..accent("yellow", "#c88800", "#f5a831") },
    accent("orange", "#ed5b00", "#f78754"),
    accent("red", "#e62d42", "#e9879a"),
    accent("pink", "#d56199", "#e4b0cd"),
    accent("purple", "#9141ac", "#b185c6"),
    Accent { spread: 1.5, chroma: 1.7, ..accent("slate", "#6f8396", "#acb2b6") },
];

pub fn find_accent(name: &str) -> Option<&'static Accent> {
    ACCENTS.iter().find(|a| a.name == name)
}

/// The rules Adwair's generator has for its own icons.
pub(crate) fn adwair_rule(name: &str) -> Option<AccentRule> {
    let hue = |from, to, saturation| Some(AccentRule::Hue(HueRange { from, to, saturation }));
    match name {
        "file-manager" => Some(AccentRule::Swap),
        "calc" => hue(195.0, 240.0, 0.4),
        "gnome-tweak-tool" => hue(195.0, 235.0, 0.45),
        "internet-mail" | "page.tesk.Refine" | "softwarecenter" | "software-properties" => hue(195.0, 235.0, 0.5),
        "system-file-manager" => hue(195.0, 235.0, 0.25),
        "calendar" | "preferences-system-time" => hue(340.0, 12.0, 0.5),
        "cheese" => hue(175.0, 200.0, 0.8),
        "extensions" => hue(125.0, 150.0, 0.5),
        "gnome-books" => hue(265.0, 295.0, 0.3),
        "gnome-music" => hue(335.0, 350.0, 0.8),
        "gnome-sound-recorder" => hue(350.0, 10.0, 0.9),
        _ => None,
    }
}

/// One exception the generator makes: this accent's lightest shade.
fn adwair_lightest(name: &str, accent: &str) -> Option<&'static str> {
    (matches!(name, "softwarecenter" | "software-properties") && accent == "red").then_some("#e94c5e")
}

/// Draws `svg` in an accent. `name` is the icon's own name; `app` says whether
/// it is an app icon, which some accents treat differently from folders.
pub fn recolor(svg: &str, rule: AccentRule, accent: &Accent, name: &str, app: bool) -> String {
    let main = if app { accent.app_main } else { accent.main };
    let drawn = match rule {
        AccentRule::Off => return svg.to_owned(),
        AccentRule::Hue(range) => shift_hues(svg, range, accent, name),
        AccentRule::Swap => {
            let light = if app { accent.app_light } else { accent.light };
            swap(svg, main, light)
        }
    };
    // Shapes marked as the accent show this one where nothing recolors them.
    crate::scheme::with_accent(&drawn, main).unwrap_or(drawn)
}

/// The colors of a drawing in order of appearance, as `#rrggbb`.
pub fn colors(svg: &str) -> Vec<String> {
    let mut found = Vec::new();
    let text = spell_as_hex(svg);
    visit_colors(&text, |_, color| {
        if !found.contains(&color) {
            found.push(color);
        }
    });
    found
}

/// The colors that `rule` would change.
pub fn matching_colors(svg: &str, rule: AccentRule) -> Vec<String> {
    let all = colors(svg);
    match rule {
        AccentRule::Off => Vec::new(),
        AccentRule::Hue(range) => all.into_iter().filter(|c| range.contains(c)).collect(),
        AccentRule::Swap => {
            let known = swap_map(ACCENTS[0].main, ACCENTS[0].light);
            all.into_iter().filter(|c| known.contains_key(c)).collect()
        }
    }
}

// ---- Exchanging known shades

/// The shades a folder is drawn in. The first two are the accent itself; the
/// rest are one of those, mixed with white.
pub(crate) fn shades(main: &str, light: &str) -> [String; 6] {
    [
        main.to_owned(),
        light.to_owned(),
        with_white(main, 0.165),
        with_white(light, 0.15),
        with_white(light, 0.20),
        with_white(light, 0.23),
    ]
}

/// The blues of the original Adwaita folder, in the order of `shades`.
const ADWAITA: [&str; 6] = ["#438de6", "#a4caee", "#62a0ea", "#afd4ff", "#c0d5ea", "#b9d6f2"];

/// From every shade of every accent, and Adwaita's own, to the ones wanted.
fn swap_map(main: &str, light: &str) -> HashMap<String, String> {
    let to = shades(main, light);
    let mut map = HashMap::new();
    for accent in &ACCENTS {
        for (main, light) in [(accent.main, accent.light), (accent.app_main, accent.app_light)] {
            for (from, to) in shades(main, light).into_iter().zip(&to) {
                map.entry(from).or_insert_with(|| to.clone());
            }
        }
    }
    map.extend(ADWAITA.iter().map(|c| (*c).to_owned()).zip(to));
    map
}

fn swap(svg: &str, main: &str, light: &str) -> String {
    let map = swap_map(main, light);
    let text = replace_colors(svg, &map);
    tint_pictures(&text, rgb(&map[ADWAITA[2]]))
}

/// Soft glows are often embedded as small pictures. Colorful ones take the
/// accent too; grey ones are shadows and stay.
fn tint_pictures(svg: &str, tint: [u8; 3]) -> String {
    const START: &str = "data:image/png;base64,";
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(at) = rest.find(START) {
        let (before, data) = rest.split_at(at + START.len());
        out.push_str(before);
        let end = data.find(['"', '\'', ')']).unwrap_or(data.len());
        let (data, after) = data.split_at(end);
        match tint_png(data, tint) {
            Some(tinted) => out.push_str(&tinted),
            None => out.push_str(data),
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

fn tint_png(data: &str, tint: [u8; 3]) -> Option<String> {
    let compact: String = data.replace("&#10;", "").replace("&#xA;", "").split_whitespace().collect();
    let bytes = STANDARD.decode(compact).ok()?;
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut pixels).ok()?;
    if info.color_type != png::ColorType::Rgba {
        return None; // Grey, so a shadow.
    }
    pixels.truncate(info.buffer_size());
    let (mut total, mut weighted) = (0u64, 0u64);
    for p in pixels.chunks_exact(4) {
        let (max, min) = (p[0].max(p[1]).max(p[2]), p[0].min(p[1]).min(p[2]));
        let saturation = if max == 0 { 0 } else { u64::from(max - min) * 255 / u64::from(max) };
        total += u64::from(p[3]);
        weighted += saturation * u64::from(p[3]);
    }
    if total == 0 || weighted as f64 / total as f64 / 255.0 <= 0.25 {
        return None;
    }
    for p in pixels.chunks_exact_mut(4) {
        p[..3].copy_from_slice(&tint);
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, info.width, info.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_compression(png::Compression::High);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(&pixels).ok()?;
    writer.finish().ok()?;
    Some(STANDARD.encode(out))
}

// ---- Shifting a range of hues

/// Shades lighter than this are highlights and keep their lightness.
const HIGHLIGHT: f64 = 0.85;

fn shift_hues(svg: &str, range: HueRange, accent: &Accent, name: &str) -> String {
    let text = spell_as_hex(&without_metadata(svg));
    let found: Vec<String> = colors(&text).into_iter().filter(|c| range.contains(c)).collect();
    if found.is_empty() {
        return text;
    }
    let seen = visibility(&text);
    let visible = |c: &String| seen.get(c).copied().unwrap_or(1.0) >= 0.6;
    let labs: Vec<[f64; 3]> = found.iter().map(|c| oklab(c)).collect();
    let between = |low: f64, high: f64, needs_visible: bool| -> Vec<usize> {
        (0..found.len()).filter(|&i| (low..=high).contains(&labs[i][0]) && (!needs_visible || visible(&found[i]))).collect()
    };

    // The body is what the eye takes as the icon's color. Its average lands on
    // the accent, and the other shades keep their distance from it.
    let body = [between(0.4, 0.82, true), between(0.25, 0.92, true), between(0.4, 0.82, false), (0..found.len()).collect()]
        .into_iter()
        .find(|b| !b.is_empty())
        .expect("the last one holds everything");
    let mean = |f: &dyn Fn(&[f64; 3]) -> f64| body.iter().map(|&i| f(&labs[i])).sum::<f64>() / body.len() as f64;
    let lightness = mean(&|lab| lab[0]);
    let chroma = match mean(&|lab| lab[1].hypot(lab[2])) {
        0.0 => 1.0,
        c => c,
    };

    let target = oklab(accent.app_main);
    let (target_chroma, target_hue) = (target[1].hypot(target[2]), target[2].atan2(target[1]));
    let mut map: HashMap<String, String> = found
        .iter()
        .zip(&labs)
        .map(|(color, lab)| {
            let l = if lab[0] > HIGHLIGHT { lab[0] } else { target[0] + (lab[0] - lightness) * accent.spread };
            let c = target_chroma * accent.chroma * (lab[1].hypot(lab[2]) / chroma).clamp(0.1, 1.0);
            (color.clone(), hex_from_oklab(l, c * target_hue.cos(), c * target_hue.sin()))
        })
        .collect();

    if let Some(lightest) = adwair_lightest(name, accent.name) {
        let mut candidates: Vec<usize> = (0..found.len()).filter(|&i| labs[i][0] <= HIGHLIGHT && visible(&found[i])).collect();
        if candidates.is_empty() {
            candidates = (0..found.len()).collect();
        }
        // The first of equals, as Python's max() picks.
        let top = candidates.into_iter().reduce(|a, b| if labs[b][0] > labs[a][0] { b } else { a }).expect("found isn't empty");
        map.insert(found[top].clone(), lightest.to_owned());
    }
    replace_colors(&text, &map)
}

/// How strongly each color shows, from 0 to 1, so that a faint shadow doesn't
/// count as the icon's color.
fn visibility(svg: &str) -> HashMap<String, f64> {
    let options = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let Ok(doc) = roxmltree::Document::parse_with_options(svg, options) else { return HashMap::new() };
    let mut gradients: HashMap<&str, (Vec<String>, &str)> = HashMap::new();
    for g in doc.descendants().filter(|n| matches!(n.tag_name().name(), "linearGradient" | "radialGradient")) {
        let stops = g
            .children()
            .filter(|n| n.tag_name().name() == "stop")
            .filter_map(|n| property(n, "stop-color"))
            .filter_map(|c| whole_hex(c.trim()))
            .collect();
        let parent = g.attribute(("http://www.w3.org/1999/xlink", "href")).unwrap_or("").trim_start_matches('#');
        gradients.insert(g.attribute("id").unwrap_or(""), (stops, parent));
    }
    let mut seen = HashMap::new();
    look(doc.root_element(), 1.0, &gradients, &mut seen);
    seen
}

fn look(node: roxmltree::Node, inherited: f64, gradients: &HashMap<&str, (Vec<String>, &str)>, seen: &mut HashMap<String, f64>) {
    if !node.is_element()
        || matches!(node.tag_name().name(), "defs" | "style" | "metadata" | "title" | "desc" | "linearGradient" | "radialGradient")
    {
        return;
    }
    let number = |name: &str| property(node, name).and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(1.0).min(1.0);
    let mut weight = inherited * number("opacity");
    if node.attribute("filter").is_some_and(|f| !f.is_empty()) || node.attribute("style").is_some_and(|s| s.contains("filter")) {
        weight *= 0.4;
    }
    if matches!(node.tag_name().name(), "path" | "rect" | "circle" | "ellipse" | "polygon" | "polyline" | "line" | "text" | "use") {
        for (paint, share) in [("fill", 1.0), ("stroke", 0.6)] {
            let Some(value) = property(node, paint).map(str::trim).filter(|v| !v.is_empty() && *v != "none") else { continue };
            let strength = weight * share * number(&format!("{paint}-opacity"));
            let colors = match value.strip_prefix("url(#").and_then(|v| v.strip_suffix(')')) {
                Some(id) => stops(id, gradients),
                None => whole_hex(value).into_iter().collect(),
            };
            for color in colors {
                let best = seen.entry(color).or_insert(0.0);
                *best = best.max(strength);
            }
        }
    }
    for child in node.children() {
        look(child, weight, gradients, seen);
    }
}

fn stops(id: &str, gradients: &HashMap<&str, (Vec<String>, &str)>) -> Vec<String> {
    let mut id = id;
    for _ in 0..6 {
        match gradients.get(id) {
            Some((stops, parent)) if stops.is_empty() && !parent.is_empty() => id = parent,
            Some((stops, _)) => return stops.clone(),
            None => break,
        }
    }
    Vec::new()
}

/// A property from the element's `style`, or else from its attribute.
fn property<'a>(node: roxmltree::Node<'a, '_>, name: &str) -> Option<&'a str> {
    let in_style = node.attribute("style").and_then(|style| {
        style.split(';').find_map(|part| {
            let (key, value) = part.split_once(':')?;
            (key.trim() == name).then_some(value.trim())
        })
    });
    in_style.or_else(|| node.attribute(name))
}

// ---- Text

pub(crate) fn whole_hex(value: &str) -> Option<String> {
    let digits = value.strip_prefix('#')?;
    (matches!(digits.len(), 3 | 6) && digits.bytes().all(|b| b.is_ascii_hexdigit())).then(|| long_hex(digits))
}

fn long_hex(digits: &str) -> String {
    let digits = digits.to_ascii_lowercase();
    if digits.len() == 3 {
        digits.chars().fold("#".to_owned(), |s, c| s + &c.to_string().repeat(2))
    } else {
        format!("#{digits}")
    }
}

/// Calls `f` with the place and value of every color written as `#rgb` or
/// `#rrggbb`. References such as `url(#add)` look alike and are left out.
fn visit_colors(text: &str, mut f: impl FnMut(std::ops::Range<usize>, String)) {
    for (at, _) in text.match_indices('#') {
        let digits = text[at + 1..].bytes().take_while(u8::is_ascii_hexdigit).count();
        let before = &text[..at];
        if matches!(digits, 3 | 6) && !before.ends_with("url(") && !before.ends_with("href=\"") && !before.ends_with("href='") && !before.ends_with('&') {
            f(at..at + 1 + digits, long_hex(&text[at + 1..at + 1 + digits]));
        }
    }
}

pub(crate) fn replace_colors(text: &str, map: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    visit_colors(text, |place, color| {
        if let Some(new) = map.get(&color) {
            out.push_str(&text[done..place.start]);
            out.push_str(new);
            done = place.end;
        }
    });
    out.push_str(&text[done..]);
    out
}

/// Writes `rgb(1, 2, 3)` as `#010203`.
pub(crate) fn spell_as_hex(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.as_bytes().windows(4).position(|w| w.eq_ignore_ascii_case(b"rgb(")) {
        out.push_str(&rest[..at]);
        let inner = &rest[at + 4..];
        let parsed = inner.find(')').and_then(|end| {
            let parts: Vec<_> = inner[..end].split(',').map(str::trim).collect();
            let fits = parts.len() == 3 && parts.iter().all(|p| (1..=3).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()));
            fits.then(|| (end, parts.iter().map(|p| p.parse::<u16>().unwrap_or(255).min(255)).collect::<Vec<_>>()))
        });
        match parsed {
            Some((end, c)) => {
                out.push_str(&format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]));
                rest = &inner[end + 1..];
            }
            None => {
                out.push_str(&rest[at..at + 4]);
                rest = inner;
            }
        }
    }
    out.push_str(rest);
    out
}

fn without_metadata(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("<metadata") {
        let Some(end) = rest[at..].find("</metadata>") else { break };
        out.push_str(&rest[..at]);
        rest = &rest[at + end + "</metadata>".len()..];
    }
    out.push_str(rest);
    out
}

// ---- Color

pub(crate) fn rgb(hex: &str) -> [u8; 3] {
    let n = u32::from_str_radix(&hex[1..], 16).unwrap_or(0);
    [(n >> 16) as u8, (n >> 8) as u8, n as u8]
}

fn with_white(hex: &str, amount: f64) -> String {
    let [r, g, b] = rgb(hex).map(|c| (f64::from(c) + (255.0 - f64::from(c)) * amount).round_ties_even() as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// How light a color looks, 0 to 1.
pub(crate) fn luminance(hex: &str) -> f64 {
    oklab(hex)[0]
}

/// Degrees, and 0 to 1.
pub fn hue_and_saturation(hex: &str) -> (f64, f64) {
    let [r, g, b] = rgb(hex).map(|c| f64::from(c) / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    if max == min {
        return (0.0, 0.0);
    }
    let (sum, span) = (max + min, max - min);
    let saturation = if sum / 2.0 <= 0.5 { span / sum } else { span / (2.0 - sum) };
    let (rc, gc, bc) = ((max - r) / span, (max - g) / span, (max - b) / span);
    let sixth = if r == max { bc - gc } else if g == max { 2.0 + rc - bc } else { 4.0 + gc - rc };
    ((sixth / 6.0).rem_euclid(1.0) * 360.0, saturation)
}

fn oklab(hex: &str) -> [f64; 3] {
    let [r, g, b] = rgb(hex).map(|c| {
        let c = f64::from(c) / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    });
    let third = 1.0 / 3.0;
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).powf(third);
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).powf(third);
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).powf(third);
    [
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    ]
}

/// Colors that a screen can't show are dulled until it can.
fn hex_from_oklab(lightness: f64, a: f64, b: f64) -> String {
    let lightness = lightness.clamp(0.0, 1.0);
    let mut keep = 1.0;
    let mut out = [0.0; 3];
    for _ in 0..24 {
        let (a, b) = (a * keep, b * keep);
        let l = (lightness + 0.3963377774 * a + 0.2158037573 * b).powi(3);
        let m = (lightness - 0.1055613458 * a - 0.0638541728 * b).powi(3);
        let s = (lightness - 0.0894841775 * a - 1.2914855480 * b).powi(3);
        out = [
            4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
            -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
            -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
        ];
        if out.iter().all(|c| (-0.002..=1.002).contains(c)) {
            break;
        }
        keep *= 0.92;
    }
    let [r, g, b] = out.map(|c| {
        let c = c.clamp(0.0, 1.0);
        let c = if c <= 0.0031308 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
        (c * 255.0).round_ties_even() as u8
    });
    format!("#{r:02x}{g:02x}{b:02x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_found_and_references_are_not() {
        let svg = r##"<a fill="#ABC" b="url(#add)" xlink:href="#bad" c="#12345678" d="rgb(1, 2,3)" e="&#169;" f="#abcdef"/>"##;
        assert_eq!(colors(svg), ["#aabbcc", "#010203", "#abcdef"]);
    }

    #[test]
    fn a_range_can_pass_through_red() {
        let reds = HueRange { from: 340.0, to: 12.0, saturation: 0.5 };
        assert!(reds.contains("#ff0000") && reds.contains("#e01b4c") && !reds.contains("#00ff00") && !reds.contains("#887777"));
    }

    #[test]
    fn only_the_range_changes() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg"><path fill="#3584e4"/><path fill="#e01b24"/><path fill="#fff"/></svg>"##;
        let rule = AccentRule::Hue(HueRange { from: 195.0, to: 240.0, saturation: 0.4 });
        let out = recolor(svg, rule, find_accent("green").unwrap(), "x", true);
        assert!(out.contains("#e01b24") && out.contains("#fff\"") && !out.contains("#3584e4"));
        // The icon's one blue lands on the accent itself.
        assert_eq!(colors(&out)[0], "#3a944a");
        assert_eq!(recolor(svg, AccentRule::Off, find_accent("red").unwrap(), "x", true), svg);
    }

    #[test]
    fn swapping_there_and_back_changes_nothing() {
        let blue = r##"<svg xmlns="http://www.w3.org/2000/svg"><path fill="#3a87e5"/><path fill="#5b9be9"/><path fill="#93c0ea"/></svg>"##;
        let teal = recolor(blue, AccentRule::Swap, find_accent("teal").unwrap(), "folder", false);
        assert_eq!(colors(&teal), ["#2190a4", "#46a2b3", "#53c6d0"]);
        assert_eq!(recolor(&teal, AccentRule::Swap, find_accent("blue").unwrap(), "folder", false), blue);
    }
}
