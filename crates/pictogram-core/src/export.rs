use std::{fs, os::unix::fs::symlink, path::{Path, PathBuf}};

use crate::{error::IoContext, settings::SETTINGS_FILE, Error, Node, Pack, Resolution, Result, Role, Variant};

#[derive(Clone, Debug, Default)]
pub struct ExportOptions {
    /// Theme name, also used for the folder. The dark theme adds `-dark`.
    pub name: String,
    /// Folder color. Without one, the pack's usual color is used.
    pub accent: Option<String>,
    pub accent_apps: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExportReport {
    pub themes: Vec<PathBuf>,
    pub files: usize,
    pub links: usize,
    /// Names left out because they lead nowhere.
    pub broken: usize,
    /// Names the dark theme leaves to the light one, having no dark version.
    pub light_only: usize,
}

impl Pack {
    /// Writes finished themes into `dest`, as the pack's own installer would.
    /// Unsaved edits are included. Existing themes are never written over.
    pub fn export(&self, dest: impl AsRef<Path>, options: &ExportOptions) -> Result<ExportReport> {
        let name = &options.name;
        if name.is_empty() || name.starts_with('.') || name.contains('/') || name.chars().any(char::is_control) {
            return Err(Error::BadName(name.clone()));
        }
        let light = Variant { dark: false, accent: options.accent.clone().or(self.browse_variant().accent), accent_apps: options.accent_apps };
        let mut themes = vec![(dest.as_ref().join(name), light.clone(), self.index().with_name(name))];
        if let Some(dark) = self.layout().layer(&Role::Dark) {
            let dir = dark.target.as_deref().unwrap_or_default();
            let variant = Variant { dark: true, ..light };
            themes.push((dest.as_ref().join(format!("{name}-dark")), variant, dark_index(name, dir)));
        }
        for (path, variant, _) in &themes {
            self.view(variant)?;
            if fs::read_dir(path).is_ok_and(|mut d| d.next().is_some()) {
                return Err(Error::DestinationNotEmpty(path.clone()));
            }
        }
        let mut report = ExportReport::default();
        for (path, variant, index) in themes {
            fs::create_dir_all(&path).at(&path)?;
            self.write_theme(&path, &variant, &mut report)?;
            let file = path.join("index.theme");
            fs::write(&file, index).at(&file)?;
            report.themes.push(path);
        }
        Ok(report)
    }

    fn write_theme(&self, root: &Path, variant: &Variant, report: &mut ExportReport) -> Result<()> {
        let view = self.view(variant)?;
        for (id, entry) in &view.entries {
            if !matches!(view.resolve(id), Resolution::Drawing(_)) {
                *(if variant.dark { &mut report.light_only } else { &mut report.broken }) += 1;
                continue;
            }
            let dir = root.join(&id.dir);
            fs::create_dir_all(&dir).at(&dir)?;
            let to = dir.join(&id.file);
            match &entry.node {
                Node::Link(target) => {
                    symlink(target, &to).at(&to)?;
                    report.links += 1;
                }
                Node::File => {
                    self.copy_out(&entry.path, &to)?;
                    report.files += 1;
                }
            }
        }
        if !variant.dark {
            self.copy_extras(root)?;
        }
        Ok(())
    }

    /// Carries along what isn't edited: cursors, licenses, linked folders.
    fn copy_extras(&self, root: &Path) -> Result<()> {
        let base = &self.layout().layer(&Role::Base).expect("every layout has a base").path;
        let icon_dirs = self.index().directories();
        for (rel, node) in self.tree_under(base) {
            let is_icon = rel.rsplit_once('/').is_some_and(|(dir, _)| icon_dirs.contains(&dir));
            if is_icon || rel == SETTINGS_FILE || rel.starts_with("pictogram/") || rel.starts_with('.') || rel == "index.theme" || rel == "icon-theme.cache" {
                continue;
            }
            let to = root.join(&rel);
            let dir = to.parent().expect("it is inside the theme");
            fs::create_dir_all(dir).at(dir)?;
            match node {
                Node::Link(target) => symlink(target, &to).at(&to)?,
                Node::File => {
                    let from = if base.is_empty() { rel } else { format!("{base}/{rel}") };
                    self.copy_out(&from, &to)?;
                }
            }
        }
        Ok(())
    }

    fn copy_out(&self, path: &str, to: &Path) -> Result<()> {
        match self.unedited(path) {
            Some(from) => drop(fs::copy(&from, to).at(&from)?),
            None => fs::write(to, self.read(path)?).at(to)?,
        }
        Ok(())
    }
}

fn dark_index(name: &str, dir: &str) -> String {
    format!(
        "[Icon Theme]\nName={name}-dark\nComment=Dark app icons for {name}. Inherits the base theme.\n\
         Inherits={name}\nExample=folder\nFollowsColorScheme=true\nKDE-Extensions=.svg\n\n\
         Directories={dir}\n\n[{dir}]\nSize=64\nContext=Applications\nType=Scalable\nMinSize=16\nMaxSize=512\n"
    )
}
