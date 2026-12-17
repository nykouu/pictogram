use std::collections::{BTreeMap, HashSet};

use crate::{
    tree::{join_link, Tree},
    Error, IconId, IndexTheme, Layout, Node, Result, Role,
};

/// Which finished theme to look at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Variant {
    pub dark: bool,
    /// Colored folders, as the installer's `--color`.
    pub accent: Option<String>,
    /// Colored app icons too, as the installer's `--apps`.
    pub accent_apps: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolution {
    /// The drawing that the name shows.
    Drawing(IconId),
    /// A link to something that isn't there.
    Broken,
    /// Links that lead back to themselves.
    Loop,
    /// A link that leaves the theme.
    Outside,
    Missing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub icon: IconId,
    pub resolution: Resolution,
}

#[derive(Clone, Debug)]
pub(crate) struct Entry {
    /// Path in the pack.
    pub path: String,
    pub node: Node,
}

/// A finished theme as the pack's layers make it, without writing anything.
#[derive(Clone, Debug)]
pub struct View {
    pub(crate) entries: BTreeMap<IconId, Entry>,
}

impl View {
    pub(crate) fn build(tree: &Tree, layout: &Layout, index: &IndexTheme, variant: &Variant) -> Result<Self> {
        if let Some(accent) = &variant.accent {
            if !layout.accents.contains(accent) {
                return Err(Error::NoSuchAccent(accent.clone()));
            }
        }
        let wanted = |role: &Role, target: Option<&str>| match role {
            Role::Base => !variant.dark,
            Role::Links => true,
            Role::Dark => variant.dark,
            Role::Accent { color, dark } => {
                Some(color) == variant.accent.as_ref()
                    && *dark == variant.dark
                    && (target == Some("places/scalable") || variant.accent_apps)
            }
        };
        let dark_dirs: Vec<&str> =
            layout.layers.iter().filter(|l| l.role == Role::Dark).filter_map(|l| l.target.as_deref()).collect();
        let dirs = index.directories();
        let mut entries = BTreeMap::new();
        // Later layers win, as they do when an installer copies them in turn.
        for layer in layout.layers.iter().filter(|l| wanted(&l.role, l.target.as_deref())) {
            for dir in &dirs {
                if variant.dark && !dark_dirs.contains(dir) {
                    continue;
                }
                let Some(folder) = layer.folder_for(dir) else { continue };
                for (file, node) in tree.children(&folder) {
                    let entry = Entry { path: format!("{folder}/{file}"), node: node.clone() };
                    entries.insert(IconId::new(*dir, file), entry);
                }
            }
        }
        Ok(Self { entries })
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn contains(&self, id: &IconId) -> bool {
        self.entries.contains_key(id)
    }

    pub fn ids(&self) -> impl Iterator<Item = &IconId> {
        self.entries.keys()
    }

    /// Where in the pack the entry for `id` is kept.
    pub fn path(&self, id: &IconId) -> Option<&str> {
        self.entries.get(id).map(|e| e.path.as_str())
    }

    pub fn resolve(&self, id: &IconId) -> Resolution {
        let Some(mut entry) = self.entries.get(id) else { return Resolution::Missing };
        let mut at = id.clone();
        let mut seen = HashSet::new();
        while let Node::Link(target) = &entry.node {
            if !seen.insert(at.clone()) {
                return Resolution::Loop;
            }
            let Some(path) = join_link(&at.dir, target) else { return Resolution::Outside };
            let Some((dir, file)) = path.rsplit_once('/') else { return Resolution::Broken };
            at = IconId::new(dir, file);
            match self.entries.get(&at) {
                Some(next) => entry = next,
                None => return Resolution::Broken,
            }
        }
        Resolution::Drawing(at)
    }

    /// Names that show nothing.
    pub fn problems(&self) -> Vec<Problem> {
        self.entries
            .iter()
            .filter(|(_, e)| matches!(e.node, Node::Link(_)))
            .map(|(id, _)| Problem { icon: id.clone(), resolution: self.resolve(id) })
            .filter(|p| !matches!(p.resolution, Resolution::Drawing(_)))
            .collect()
    }
}
