use std::path::Path;

use crate::{error::IoContext, settings::Planned, tree::Tree, Error, IndexTheme, Node, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutKind {
    /// A finished theme: `index.theme` at the top, icons and links together.
    Theme,
    /// A source repo like Adwair's: `src`, `links`, and generated colors and
    /// dark icons under `make/generator`.
    Source,
}

/// What a layer adds to the finished theme.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Role {
    Base,
    Links,
    Dark,
    Accent { color: String, dark: bool },
}

/// A folder of the pack that contributes icons.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layer {
    /// Folder inside the pack; empty for the pack's own root.
    pub path: String,
    /// Theme folder the files land in. `None` when the layer has the theme's
    /// own folder structure inside it.
    pub target: Option<String>,
    pub role: Role,
}

#[derive(Clone, Debug)]
pub struct Layout {
    pub kind: LayoutKind,
    pub index_path: String,
    pub layers: Vec<Layer>,
    pub accents: Vec<String>,
}

const APPS: &str = "apps/scalable";
const PLACES: &str = "places/scalable";
const GENERATOR: &str = "make/generator";

impl Layout {
    pub(crate) fn detect(root: &Path, tree: &Tree) -> Result<(Self, IndexTheme)> {
        let is_file = |p: &str| matches!(tree.get(p), Some(Node::File));
        let (kind, index_path) = if is_file("index.theme") && !is_file("src/index.theme") {
            (LayoutKind::Theme, "index.theme")
        } else if is_file("src/index.theme") {
            (LayoutKind::Source, if is_file("index.theme") { "index.theme" } else { "src/index.theme" })
        } else {
            return Err(Error::NotAPack(root.to_owned()));
        };
        let file = root.join(index_path);
        let index = IndexTheme::parse(std::fs::read_to_string(&file).at(&file)?)?;

        let layer = |path: &str, target: Option<&str>, role| Layer {
            path: path.to_owned(),
            target: target.map(str::to_owned),
            role,
        };
        let mut layers = Vec::new();
        let mut accents = Vec::new();
        // Folders exist only once something is in them, so a new pack says
        // in its settings what it is going to have.
        let planned = Planned::read(root);
        match kind {
            LayoutKind::Theme => layers.push(layer("", None, Role::Base)),
            LayoutKind::Source => {
                layers.push(layer("src", None, Role::Base));
                // Names kept apart from the icons reach the dark theme as well.
                if planned.dark || tree.has_dir("links") {
                    layers.push(layer("links", None, Role::Links));
                }
                let dark = format!("{GENERATOR}/dark");
                if planned.dark || tree.has_dir(&dark) {
                    layers.push(layer(&dark, Some(APPS), Role::Dark));
                }
                for (folder, target, is_dark) in [("colors", PLACES, false), ("apps", APPS, false), ("dark", APPS, true)] {
                    let parent = format!("{GENERATOR}/{folder}");
                    let mut colors = tree.subdirs(&parent);
                    if !is_dark || planned.dark {
                        colors.extend(planned.accents.iter().cloned());
                    }
                    colors.sort();
                    colors.dedup();
                    for color in colors {
                        let role = Role::Accent { color: color.clone(), dark: is_dark };
                        layers.push(layer(&format!("{parent}/{color}"), Some(target), role));
                        if !accents.contains(&color) {
                            accents.push(color);
                        }
                    }
                }
                accents.sort();
            }
        }
        Ok((Self { kind, index_path: index_path.to_owned(), layers, accents }, index))
    }

    pub(crate) fn layer(&self, role: &Role) -> Option<&Layer> {
        self.layers.iter().find(|l| &l.role == role)
    }
}

impl Layer {
    /// Where an icon of the finished theme would live in this layer.
    pub(crate) fn path_for(&self, dir: &str, file: &str) -> Option<String> {
        let inner = match &self.target {
            Some(target) if target == dir => file.to_owned(),
            Some(_) => return None,
            None => format!("{dir}/{file}"),
        };
        Some(if self.path.is_empty() { inner } else { format!("{}/{inner}", self.path) })
    }

    /// The layer's folder that feeds the theme folder `dir`.
    pub(crate) fn folder_for(&self, dir: &str) -> Option<String> {
        self.path_for(dir, "").map(|p| p.trim_end_matches('/').to_owned())
    }
}
