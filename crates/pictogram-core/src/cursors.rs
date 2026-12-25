//! Cursors: Xcursor files that every desktop reads, in `cursors`, and the SVG
//! drawings they are made from, in `cursors_scalable`, which Plasma also reads.
//!
//! A cursor has one folder or file of its own, and its other names are links to
//! it, as with icons. When a cursor is changed, both forms are written, so that
//! they never tell different stories.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use crate::{cursor_render::Svg, pack::Content, tree::Node, xcursor, Error, Pack, Result};

const XCURSORS: &str = "cursors";
const SCALABLE: &str = "cursors_scalable";
const METADATA: &str = "metadata.json";
/// For packs that have no cursor yet to copy the sizes from.
const SIZES: [u32; 7] = [24, 30, 36, 48, 60, 72, 96];

/// The names every desktop asks for, after the CSS cursor names, with what
/// people see them as. Older programs use other names, which become aliases.
pub const STANDARD_CURSORS: [(&str, &str, &[&str]); 35] = [
    ("default", crate::n_("Pointer"), &["left_ptr", "arrow", "top_left_arrow"]),
    ("pointer", crate::n_("Link"), &["hand", "hand2", "pointing_hand"]),
    ("text", crate::n_("Text"), &["xterm", "ibeam"]),
    ("vertical-text", crate::n_("Vertical Text"), &[]),
    ("wait", crate::n_("Busy"), &["watch"]),
    ("progress", crate::n_("Working in Background"), &["left_ptr_watch", "half-busy"]),
    ("help", crate::n_("Help"), &["question_arrow", "whats_this", "left_ptr_help"]),
    ("context-menu", crate::n_("Menu"), &[]),
    ("crosshair", crate::n_("Crosshair"), &["cross", "tcross"]),
    ("cell", crate::n_("Cell"), &["plus"]),
    ("move", crate::n_("Move"), &["fleur", "size_all"]),
    ("all-scroll", crate::n_("Scroll"), &[]),
    ("grab", crate::n_("Open Hand"), &["openhand"]),
    ("grabbing", crate::n_("Closed Hand"), &["closedhand", "dnd-move"]),
    ("copy", crate::n_("Copy"), &["dnd-copy"]),
    ("alias", crate::n_("Make Link"), &["dnd-link", "link"]),
    ("no-drop", crate::n_("No Drop"), &["dnd-no-drop"]),
    ("not-allowed", crate::n_("Not Allowed"), &["crossed_circle", "forbidden"]),
    ("zoom-in", crate::n_("Zoom In"), &[]),
    ("zoom-out", crate::n_("Zoom Out"), &[]),
    ("col-resize", crate::n_("Column Resize"), &["split_h", "sb_h_double_arrow"]),
    ("row-resize", crate::n_("Row Resize"), &["split_v", "sb_v_double_arrow"]),
    ("n-resize", crate::n_("Resize Up"), &["top_side"]),
    ("s-resize", crate::n_("Resize Down"), &["bottom_side"]),
    ("e-resize", crate::n_("Resize Right"), &["right_side"]),
    ("w-resize", crate::n_("Resize Left"), &["left_side"]),
    ("ne-resize", crate::n_("Resize Top Right"), &["top_right_corner"]),
    ("nw-resize", crate::n_("Resize Top Left"), &["top_left_corner"]),
    ("se-resize", crate::n_("Resize Bottom Right"), &["bottom_right_corner"]),
    ("sw-resize", crate::n_("Resize Bottom Left"), &["bottom_left_corner"]),
    ("ew-resize", crate::n_("Resize Sideways"), &["size_hor", "h_double_arrow"]),
    ("ns-resize", crate::n_("Resize Up and Down"), &["size_ver", "v_double_arrow"]),
    ("nesw-resize", crate::n_("Resize Diagonally"), &["size_bdiag", "fd_double_arrow"]),
    ("nwse-resize", crate::n_("Resize Diagonally Back"), &["size_fdiag", "bd_double_arrow"]),
    ("pencil", crate::n_("Pencil"), &["draft"]),
];

/// A cursor and every name that shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub name: String,
    /// Extra names, not counting the cursor's own.
    pub aliases: Vec<String>,
    /// It has SVG drawings, which can be changed. Without, only its Xcursor
    /// file is there, as in most downloaded themes.
    pub has_svg: bool,
    pub has_xcursor: bool,
}

/// One picture of a cursor, to be shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CursorPicture {
    Svg(Arc<[u8]>),
    /// Straight RGBA, as an Xcursor file has it.
    Pixels {
        width: u32,
        height: u32,
        rgba: Arc<[u8]>,
    },
}

/// Everything about how a cursor looks.
#[derive(Clone, Debug, PartialEq)]
pub struct CursorDrawing {
    /// Each frame and how long it shows, in milliseconds. One frame for a
    /// cursor that doesn't move.
    pub frames: Vec<(CursorPicture, u32)>,
    /// The cursor size the pictures are drawn for. The SVG canvas may be
    /// larger, as for a pointer with a badge beside it.
    pub nominal: f64,
    /// The point that clicks, in the pictures' own pixels.
    pub hotspot: (f64, f64),
}

impl CursorDrawing {
    /// The canvas of the first frame.
    pub fn canvas(&self) -> (f64, f64) {
        match self.frames.first().map(|(p, _)| p) {
            Some(CursorPicture::Svg(svg)) => Svg::parse(svg).map(|s| s.size()).unwrap_or((self.nominal, self.nominal)),
            Some(CursorPicture::Pixels { width, height, .. }) => (f64::from(*width), f64::from(*height)),
            None => (self.nominal, self.nominal),
        }
    }
}

impl Pack {
    fn cursor_dir(&self, kind: &str) -> String {
        let base = &self.base().path;
        if base.is_empty() {
            kind.to_owned()
        } else {
            format!("{base}/{kind}")
        }
    }

    /// The names in one of the two folders, each with the name it leads to.
    /// Names whose links lead outside the folder are left out.
    fn cursor_names(&self, kind: &str) -> BTreeMap<String, String> {
        let dir = self.cursor_dir(kind);
        let mut own: Vec<String> = Vec::new();
        let mut links = BTreeMap::new();
        for (name, node) in self.tree_under(&dir) {
            match (name.split_once('/'), node) {
                (Some((folder, _)), _) if kind == SCALABLE => own.push(folder.to_owned()),
                (Some(_), _) => {}
                (None, Node::Link(target)) => drop(links.insert(name, target)),
                (None, Node::File) if kind == XCURSORS => own.push(name),
                (None, Node::File) => {}
            }
        }
        let mut names: BTreeMap<String, String> = own.into_iter().map(|n| (n.clone(), n)).collect();
        for (name, target) in &links {
            let mut at = target.trim_end_matches('/').to_owned();
            // Links lead to a neighbour, by name or by way of the folder itself.
            for _ in 0..16 {
                at = at.strip_prefix(&format!("../{kind}/")).unwrap_or(&at).to_owned();
                match links.get(&at) {
                    Some(next) => at = next.trim_end_matches('/').to_owned(),
                    None => break,
                }
            }
            if names.contains_key(&at) && !at.contains('/') {
                names.insert(name.clone(), at);
            }
        }
        names
    }

    /// Every cursor in the pack, by name.
    pub fn cursors(&self) -> Vec<Cursor> {
        let (svg, x) = (self.cursor_names(SCALABLE), self.cursor_names(XCURSORS));
        let mut cursors: BTreeMap<String, Cursor> = BTreeMap::new();
        for (names, is_svg) in [(&svg, true), (&x, false)] {
            for (name, target) in names {
                let cursor =
                    cursors.entry(target.clone()).or_insert_with(|| Cursor { name: target.clone(), aliases: Vec::new(), has_svg: false, has_xcursor: false });
                if name == target {
                    if is_svg {
                        cursor.has_svg = true
                    } else {
                        cursor.has_xcursor = true
                    }
                } else if !cursor.aliases.contains(name) {
                    cursor.aliases.push(name.clone());
                }
            }
        }
        let mut list: Vec<_> = cursors.into_values().collect();
        list.iter_mut().for_each(|c| c.aliases.sort());
        list
    }

    /// Names in the cursor folders whose files have changes not yet saved.
    /// A cursor counts as changed if its name or one of its other names is here.
    pub fn unsaved_cursors(&self) -> BTreeSet<String> {
        let dirs = [SCALABLE, XCURSORS].map(|k| format!("{}/", self.cursor_dir(k)));
        let unsaved = self.unsaved();
        let names = unsaved.iter().filter_map(|p| dirs.iter().find_map(|d| p.strip_prefix(d.as_str())));
        names.map(|rest| rest.split('/').next().unwrap_or(rest).to_owned()).collect()
    }

    /// The cursor that a name shows.
    pub fn find_cursor(&self, name: &str) -> Option<Cursor> {
        self.cursors().into_iter().find(|c| c.name == name || c.aliases.iter().any(|a| a == name))
    }

    /// The SVG drawings if there are any, or else the largest size of the
    /// Xcursor file.
    pub fn cursor_drawing(&self, name: &str) -> Result<CursorDrawing> {
        let cursor = self.find_cursor(name).ok_or_else(|| Error::NoSuchCursor(name.to_owned()))?;
        if cursor.has_svg {
            let folder = format!("{}/{}", self.cursor_dir(SCALABLE), cursor.name);
            let (frames, nominal, hotspot) = self.read_metadata(&folder)?;
            let frames = frames.into_iter().map(|(file, delay)| Ok((CursorPicture::Svg(self.read(&format!("{folder}/{file}"))?), delay)));
            return Ok(CursorDrawing { frames: frames.collect::<Result<_>>()?, nominal, hotspot });
        }
        let images = xcursor::read(&self.read(&format!("{}/{}", self.cursor_dir(XCURSORS), cursor.name))?)?;
        let (size, largest) = xcursor::by_size(images).pop_last().expect("there is always one");
        let hotspot = largest[0].hotspot;
        let frames = largest.into_iter().map(|i| (CursorPicture::Pixels { width: i.width, height: i.height, rgba: i.rgba.into() }, i.delay));
        Ok(CursorDrawing { frames: frames.collect(), nominal: f64::from(size), hotspot: (f64::from(hotspot.0), f64::from(hotspot.1)) })
    }

    /// The frames, each with its delay, and the nominal size and the hotspot.
    #[allow(clippy::type_complexity)]
    fn read_metadata(&self, folder: &str) -> Result<(Vec<(String, u32)>, f64, (f64, f64))> {
        let bad = |what: &str| Error::BadCursor(format!("{folder}/{METADATA} {what}"));
        let value: serde_json::Value =
            serde_json::from_slice(&self.read(&format!("{folder}/{METADATA}"))?).map_err(|e| bad(&crate::trf("can’t be read: {0}", &[&e])))?;
        let list = value.as_array().filter(|l| !l.is_empty()).ok_or_else(|| bad(crate::tr("lists no pictures")))?;
        let number = |f: &serde_json::Value, key| f.get(key).and_then(serde_json::Value::as_f64).filter(|n| n.is_finite());
        let mut frames = Vec::new();
        for f in list {
            let file = f.get("filename").and_then(|v| v.as_str()).filter(|n| !n.is_empty() && !n.contains('/') && !n.starts_with('.'));
            let file = file.ok_or_else(|| bad(crate::tr("names a picture outside its folder")))?;
            frames.push((file.to_owned(), number(f, "delay").unwrap_or(0.0).clamp(0.0, 60_000.0) as u32));
        }
        // Every frame of the cursors seen so far shares these, so the first one's count.
        let first = &list[0];
        let nominal = number(first, "nominal_size").filter(|n| *n > 0.0).ok_or_else(|| bad(crate::tr("has no size")))?;
        let hotspot = (number(first, "hotspot_x").unwrap_or(0.0), number(first, "hotspot_y").unwrap_or(0.0));
        Ok((frames, nominal, hotspot))
    }

    /// A drawing made of new SVG frames for `name`, ready for [`Pack::set_cursor`].
    /// A cursor that is there already keeps its hotspot, its size against
    /// the picture and its timing; a new one is as big as its canvas and
    /// clicks at the top left. `delay` sets the time between frames.
    pub fn cursor_from_svgs(&self, name: &str, svgs: Vec<Vec<u8>>, delay: Option<u32>) -> Result<CursorDrawing> {
        let first = svgs.first().ok_or_else(|| Error::BadCursor(crate::tr("it needs at least one picture").into()))?;
        let (w, h) = Svg::parse(first)?.size();
        let old = self.find_cursor(name).and_then(|_| self.cursor_drawing(name).ok());
        let (nominal, hotspot, old_delay) = match &old {
            Some(old) => {
                let (ow, oh) = old.canvas();
                let delay = old.frames.iter().map(|(_, d)| *d).find(|d| *d > 0);
                (old.nominal * w / ow, (old.hotspot.0 * w / ow, old.hotspot.1 * h / oh), delay)
            }
            None => (w.max(h), (0.0, 0.0), None),
        };
        let delay = if svgs.len() > 1 { delay.or(old_delay).unwrap_or(50) } else { 0 };
        let frames = svgs.into_iter().map(|s| (CursorPicture::Svg(s.into()), delay)).collect();
        Ok(CursorDrawing { frames, nominal, hotspot })
    }

    /// The sizes the pack's Xcursor files are made in.
    pub fn cursor_sizes(&self) -> Vec<u32> {
        let dir = self.cursor_dir(XCURSORS);
        let names = self.cursor_names(XCURSORS);
        let first = ["default", "left_ptr"].into_iter().filter_map(|n| names.get(n)).chain(names.values()).next();
        let sizes = first.and_then(|n| self.read(&format!("{dir}/{n}")).ok()).and_then(|d| xcursor::read(&d).ok());
        match sizes.map(|i| xcursor::by_size(i).into_keys().collect::<Vec<_>>()) {
            Some(sizes) if !sizes.is_empty() => sizes,
            _ => SIZES.to_vec(),
        }
    }

    /// Draws a cursor anew, or adds one. All of its names show the new one, and
    /// both its SVG drawings and its Xcursor file are written.
    pub fn set_cursor(&mut self, name: &str, drawing: &CursorDrawing) -> Result<()> {
        check_cursor_name(name)?;
        let existing = self.find_cursor(name);
        let target = existing.as_ref().map_or_else(|| name.to_owned(), |c| c.name.clone());
        let mut edits = Vec::new();
        self.cursor_edits(&target, drawing, &mut edits)?;
        if let Some(cursor) = &existing {
            // Names that only one of the two folders had now go in both.
            let (svg, x) = (self.cursor_names(SCALABLE), self.cursor_names(XCURSORS));
            for alias in &cursor.aliases {
                for (kind, names) in [(SCALABLE, &svg), (XCURSORS, &x)] {
                    if !names.contains_key(alias) {
                        edits.push((format!("{}/{alias}", self.cursor_dir(kind)), Some(Content::Link(target.clone()))));
                    }
                }
            }
        }
        self.apply(if existing.is_some() { crate::trf("Replace cursor {0}", &[&name]) } else { crate::trf("Add cursor {0}", &[&name]) }, edits)
    }

    fn cursor_edits(&self, target: &str, drawing: &CursorDrawing, edits: &mut Vec<(String, Option<Content>)>) -> Result<()> {
        let bad = |what: &str| Error::BadCursor(what.to_owned());
        if drawing.frames.is_empty() || drawing.frames.len() > 1000 {
            return Err(bad(crate::tr("it needs between 1 and 1,000 frames")));
        }
        if !(drawing.nominal > 0.0 && drawing.nominal <= 1024.0) || !drawing.hotspot.0.is_finite() || !drawing.hotspot.1.is_finite() {
            return Err(bad(crate::tr("its size or hotspot is impossible")));
        }
        let svgs = drawing.frames.iter().map(|(picture, _)| match picture {
            CursorPicture::Svg(data) => Ok(data.clone()),
            CursorPicture::Pixels { .. } => Err(bad(crate::tr("its pictures have to be SVGs"))),
        });
        let svgs: Vec<Arc<[u8]>> = svgs.collect::<Result<_>>()?;
        let parsed: Vec<Svg> = svgs.iter().map(|s| Svg::parse(s)).collect::<Result<_>>()?;

        let folder = format!("{}/{target}", self.cursor_dir(SCALABLE));
        let files: Vec<String> = match svgs.len() {
            1 => vec![format!("{target}.svg")],
            n => (0..n).map(|i| format!("{target}_{i:03}.svg")).collect(),
        };
        let mut images = Vec::new();
        for size in self.sizes_for(target) {
            for (svg, (_, delay)) in parsed.iter().zip(&drawing.frames) {
                images.push(svg.render(size, drawing.nominal, drawing.hotspot, *delay)?);
            }
        }
        // Pictures of the old drawing that the new one doesn't use.
        for (file, _) in self.tree_under(&folder) {
            if !files.contains(&file) && file != METADATA {
                edits.push((format!("{folder}/{file}"), None));
            }
        }
        for (file, svg) in files.iter().zip(svgs) {
            edits.push((format!("{folder}/{file}"), Some(Content::File(svg))));
        }
        edits.push((format!("{folder}/{METADATA}"), Some(Content::File(metadata(&files, drawing).into_bytes().into()))));
        edits.push((format!("{}/{target}", self.cursor_dir(XCURSORS)), Some(Content::File(xcursor::write(&images).into()))));
        Ok(())
    }

    /// The sizes this cursor has now, or else those of the pack.
    fn sizes_for(&self, target: &str) -> Vec<u32> {
        let own = self.read(&format!("{}/{target}", self.cursor_dir(XCURSORS))).ok().and_then(|d| xcursor::read(&d).ok());
        match own.map(|i| xcursor::by_size(i).into_keys().collect::<Vec<_>>()) {
            Some(sizes) if !sizes.is_empty() => sizes,
            _ => self.cursor_sizes(),
        }
    }

    /// Moves the point that clicks, given in the pictures' own pixels.
    pub fn set_cursor_hotspot(&mut self, name: &str, hotspot: (f64, f64)) -> Result<()> {
        let cursor = self.find_cursor(name).ok_or_else(|| Error::NoSuchCursor(name.to_owned()))?;
        let mut drawing = self.cursor_drawing(name)?;
        let (w, h) = drawing.canvas();
        let hotspot = (hotspot.0.clamp(0.0, w), hotspot.1.clamp(0.0, h));
        let mut edits = Vec::new();
        if cursor.has_svg {
            drawing.hotspot = hotspot;
            self.cursor_edits(&cursor.name, &drawing, &mut edits)?;
            // Pictures that didn't change are left out, so undo doesn't hold them twice.
            edits.retain(|(path, _)| path.ends_with(METADATA) || !path.ends_with(".svg"));
        } else {
            // Without drawings, each picture's own hotspot is moved by as much.
            let path = format!("{}/{}", self.cursor_dir(XCURSORS), cursor.name);
            let mut images = xcursor::read(&self.read(&path)?)?;
            for image in &mut images {
                let scale = f64::from(image.size) / drawing.nominal;
                let at = |n: f64, end: u32| ((n * scale).floor().max(0.0) as u32).min(end - 1);
                image.hotspot = (at(hotspot.0, image.width), at(hotspot.1, image.height));
            }
            edits.push((path, Some(Content::File(xcursor::write(&images).into()))));
        }
        self.apply(crate::trf("Move hotspot of {0}", &[&cursor.name]), edits)
    }

    /// Makes another name show the cursor.
    pub fn add_cursor_name(&mut self, name: &str, new: &str) -> Result<()> {
        check_cursor_name(new)?;
        let cursor = self.find_cursor(name).ok_or_else(|| Error::NoSuchCursor(name.to_owned()))?;
        if self.find_cursor(new).is_some() {
            return Err(Error::CursorExists(new.to_owned()));
        }
        let mut edits = Vec::new();
        for (kind, has) in [(SCALABLE, cursor.has_svg), (XCURSORS, cursor.has_xcursor)] {
            if has {
                edits.push((format!("{}/{new}", self.cursor_dir(kind)), Some(Content::Link(cursor.name.clone()))));
            }
        }
        self.apply(crate::trf("Add cursor name {0}", &[&new]), edits)
    }

    /// Takes away one of a cursor's extra names.
    pub fn remove_cursor_name(&mut self, alias: &str) -> Result<()> {
        let cursor = self.find_cursor(alias).ok_or_else(|| Error::NoSuchCursor(alias.to_owned()))?;
        if cursor.name == alias {
            return Err(Error::NotACursorAlias(alias.to_owned()));
        }
        let mut edits = Vec::new();
        for kind in [SCALABLE, XCURSORS] {
            let dir = self.cursor_dir(kind);
            for (name, node) in self.tree_under(&dir) {
                match node {
                    Node::Link(_) if name == alias => edits.push((format!("{dir}/{name}"), None)),
                    // Others that lead to it by way of this name go straight to the cursor.
                    Node::Link(to) if to.trim_end_matches('/') == alias => {
                        edits.push((format!("{dir}/{name}"), Some(Content::Link(cursor.name.clone()))));
                    }
                    _ => {}
                }
            }
        }
        self.apply(crate::trf("Remove cursor name {0}", &[&alias]), edits)
    }
}

fn check_cursor_name(name: &str) -> Result<()> {
    let bad = name.is_empty() || name.starts_with('.') || name.contains(['/', '\\']) || name.chars().any(|c| c.is_control() || c.is_whitespace());
    if bad {
        Err(Error::BadCursorName(name.to_owned()))
    } else {
        Ok(())
    }
}

/// Written the way Adwair and Breeze write it: one frame on each line.
fn metadata(files: &[String], drawing: &CursorDrawing) -> String {
    let number = |n: f64| {
        let n = (n * 1000.0).round() / 1000.0;
        if n.fract() == 0.0 {
            format!("{}", n as i64)
        } else {
            format!("{n}")
        }
    };
    let animated = files.len() > 1;
    let lines: Vec<String> = files
        .iter()
        .zip(&drawing.frames)
        .map(|(file, (_, delay))| {
            let delay = if animated { format!("\"delay\": {delay}, ") } else { String::new() };
            let file = serde_json::Value::String(file.clone());
            let (x, y, size) = (number(drawing.hotspot.0), number(drawing.hotspot.1), number(drawing.nominal));
            format!("  {{{delay}\"filename\": {file}, \"hotspot_x\": {x}, \"hotspot_y\": {y}, \"nominal_size\": {size}}}")
        })
        .collect();
    format!("[\n{}\n]\n", lines.join(",\n"))
}
