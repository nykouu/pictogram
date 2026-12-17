use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

use crate::{error::IoContext, Result};

/// What stands at a path, without following links.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    File,
    Link(String),
}

/// Every file and link of a pack, by path relative to its root.
#[derive(Clone, Debug, Default)]
pub(crate) struct Tree {
    nodes: BTreeMap<String, Node>,
    pub unreadable: Vec<String>,
}

impl Tree {
    pub fn scan(root: &Path) -> Result<Self> {
        let mut tree = Self::default();
        tree.walk(root, "")?;
        Ok(tree)
    }

    fn walk(&mut self, dir: &Path, prefix: &str) -> Result<()> {
        for entry in fs::read_dir(dir).at(dir)? {
            let entry = entry.at(dir)?;
            let Ok(name) = entry.file_name().into_string() else {
                self.unreadable.push(entry.path().display().to_string());
                continue;
            };
            if prefix.is_empty() && name == ".git" {
                continue;
            }
            let path = entry.path();
            let rel = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
            let kind = entry.file_type().at(&path)?;
            if kind.is_symlink() {
                match fs::read_link(&path).at(&path)?.into_os_string().into_string() {
                    Ok(target) => drop(self.nodes.insert(rel, Node::Link(target))),
                    Err(_) => self.unreadable.push(rel),
                }
            } else if kind.is_dir() {
                self.walk(&path, &rel)?;
            } else if kind.is_file() {
                self.nodes.insert(rel, Node::File);
            }
        }
        Ok(())
    }

    pub fn get(&self, path: &str) -> Option<&Node> {
        self.nodes.get(path)
    }

    pub fn set(&mut self, path: &str, node: Option<Node>) {
        match node {
            Some(node) => drop(self.nodes.insert(path.to_owned(), node)),
            None => drop(self.nodes.remove(path)),
        }
    }

    pub fn under<'a>(&'a self, dir: &str) -> impl Iterator<Item = (&'a str, &'a Node)> + 'a {
        let prefix = if dir.is_empty() { String::new() } else { format!("{dir}/") };
        let start = prefix.clone();
        let len = prefix.len();
        self.nodes
            .range(start..)
            .take_while(move |(path, _)| path.starts_with(&prefix))
            .map(move |(path, node)| (&path[len..], node))
    }

    /// Files and links directly inside `dir`.
    pub fn children<'a>(&'a self, dir: &str) -> impl Iterator<Item = (&'a str, &'a Node)> + 'a {
        self.under(dir).filter(|(path, _)| !path.contains('/'))
    }

    pub fn has_dir(&self, dir: &str) -> bool {
        self.under(dir).next().is_some()
    }

    pub fn subdirs(&self, dir: &str) -> Vec<String> {
        let names: BTreeSet<_> = self.under(dir).filter_map(|(path, _)| path.split_once('/')).map(|(d, _)| d.to_owned()).collect();
        names.into_iter().collect()
    }
}

/// Where a link in `dir` points, worked out from the text alone. `None` when
/// it leaves the tree.
pub(crate) fn join_link(dir: &str, target: &str) -> Option<String> {
    if target.starts_with('/') {
        return None;
    }
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()?),
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::join_link;

    #[test]
    fn links_are_joined_and_kept_inside() {
        assert_eq!(join_link("a/b", "c.svg").as_deref(), Some("a/b/c.svg"));
        assert_eq!(join_link("a/b", "../../x/./y.svg").as_deref(), Some("x/y.svg"));
        assert_eq!(join_link("a", "../../x"), None);
        assert_eq!(join_link("a", "/etc/passwd"), None);
    }
}
