use std::{
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use crate::{error::IoContext, find_accent, live::make_live, settings::SETTINGS_FILE, Accent, Error, IconId, Node, Pack, Resolution, Result, Role, Variant};

#[derive(Clone, Debug, Default)]
pub struct ExportOptions {
    /// Theme name, also used for the folder. The dark theme adds `-dark`.
    pub name: String,
    /// Folder color. Without one, the pack's usual color is used.
    pub accent: Option<String>,
    pub accent_apps: bool,
    /// Lets folders take Plasma's accent color. Elsewhere they keep `accent`.
    pub live_accent: bool,
    /// Takes the place of themes that are there already.
    pub replace: bool,
    /// Also writes the cursors as a theme of their own, `name-cursors`, for
    /// people who only want those.
    pub cursor_theme: bool,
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
    /// Folders that follow Plasma's accent color.
    pub live: usize,
    /// Folders that should, but are drawn in colors or ways that can't.
    pub not_live: Vec<IconId>,
}

struct Theme {
    name: String,
    variant: Variant,
    index: String,
    cursors_only: bool,
}

/// Which of the themes an export would write are in `dest` already.
pub fn installed_at(dest: &Path, names: &[String]) -> Vec<PathBuf> {
    let paths = names.iter().flat_map(|n| [dest.join(n), dest.join(format!("{n}-dark")), dest.join(format!("{n}-cursors"))]);
    paths.filter(|p| is_taken(p)).collect()
}

fn is_taken(path: &Path) -> bool {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => fs::read_dir(path).map_or(true, |mut d| d.next().is_some()),
        found => found.is_ok(),
    }
}

impl Pack {
    /// Writes finished themes into `dest`, as the pack's own installer would.
    /// Unsaved edits are included. Existing themes are written over only if
    /// the options say so, and then only once the new ones are complete.
    pub fn export(&self, dest: impl AsRef<Path>, options: &ExportOptions) -> Result<ExportReport> {
        let dest = dest.as_ref();
        let themes = self.themes(options)?;
        fs::create_dir_all(dest).at(dest)?;
        for theme in &themes {
            let path = dest.join(&theme.name);
            if fs::canonicalize(&path).is_ok_and(|p| self.root().starts_with(p)) {
                return Err(Error::OverItself(path));
            }
            if is_taken(&path) && !options.replace {
                return Err(Error::DestinationNotEmpty(path));
            }
        }
        let mut report = ExportReport::default();
        // Built to one side, so a failure leaves the old themes in place.
        let work = Workplace::new(dest)?;
        for theme in &themes {
            self.write_whole(&work.0.join(&theme.name), theme, options, &mut report)?;
        }
        for theme in &themes {
            let (new, path, old) = (work.0.join(&theme.name), dest.join(&theme.name), work.0.join(format!(".old-{}", theme.name)));
            if fs::symlink_metadata(&path).is_ok() {
                fs::rename(&path, &old).at(&path)?;
            }
            if let Err(error) = fs::rename(&new, &path) {
                let _ = fs::rename(&old, &path);
                return Err(error).at(&path);
            }
            report.themes.push(path);
        }
        Ok(report)
    }

    /// Writes the same themes into one `.tar.gz` file, for each set of options.
    pub fn export_archive(&self, file: impl AsRef<Path>, all: &[ExportOptions]) -> Result<ExportReport> {
        let file = file.as_ref();
        let dir = file.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        // A sandbox may allow this one file and nothing beside it.
        let work = Workplace::new(dir).or_else(|_| Workplace::new(&std::env::temp_dir()))?;
        let mut report = ExportReport::default();
        let packed = work.0.join(".archive");
        let out = fs::File::create(&packed).at(&packed)?;
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(out, flate2::Compression::best()));
        tar.follow_symlinks(false);
        for options in all {
            for theme in self.themes(options)? {
                let path = work.0.join(&theme.name);
                self.write_whole(&path, &theme, options, &mut report)?;
                tar.append_dir_all(&theme.name, &path).at(file)?;
                fs::remove_dir_all(&path).at(&path)?;
            }
        }
        tar.into_inner().and_then(|gz| gz.finish()).and_then(|f| f.sync_all()).at(file)?;
        if fs::rename(&packed, file).is_err() {
            fs::copy(&packed, file).at(file)?;
        }
        report.themes.push(file.to_owned());
        Ok(report)
    }

    fn themes(&self, options: &ExportOptions) -> Result<Vec<Theme>> {
        let name = &options.name;
        check_pack_name(name)?;
        let light = Variant { dark: false, accent: options.accent.clone().or(self.browse_variant().accent), accent_apps: options.accent_apps };
        let index = if options.live_accent { self.index().following_colors() } else { self.index().clone() };
        let mut themes = vec![Theme { name: name.clone(), variant: light.clone(), index: index.with_name(name), cursors_only: false }];
        if let Some(dark) = self.layout().layer(&Role::Dark) {
            let dir = dark.target.as_deref().unwrap_or_default();
            themes.push(Theme {
                name: format!("{name}-dark"),
                variant: Variant { dark: true, ..light.clone() },
                index: dark_index(name, dir),
                cursors_only: false,
            });
        }
        if options.cursor_theme && !self.cursors().is_empty() {
            let inherits = self.index().get("Inherits").map(|i| format!("Inherits={i}\n")).unwrap_or_default();
            let index = format!("[Icon Theme]\nName={name} Cursors\nComment=The cursors of {name}\n{inherits}");
            themes.push(Theme { name: format!("{name}-cursors"), variant: light, index, cursors_only: true });
        }
        for theme in &themes {
            self.view(&theme.variant)?;
        }
        Ok(themes)
    }

    fn write_whole(&self, path: &Path, theme: &Theme, options: &ExportOptions, report: &mut ExportReport) -> Result<()> {
        fs::create_dir_all(path).at(path)?;
        if theme.cursors_only {
            self.copy_base(path, |rel| rel.starts_with("cursors/") || rel.starts_with("cursors_scalable/"))?;
        } else {
            let live = if options.live_accent { theme.variant.accent.as_deref().and_then(find_accent) } else { None };
            self.write_theme(path, &theme.variant, live, report)?;
        }
        self.copy_credits(path)?;
        let file = path.join("index.theme");
        fs::write(&file, &theme.index).at(&file)
    }

    fn write_theme(&self, root: &Path, variant: &Variant, live: Option<&Accent>, report: &mut ExportReport) -> Result<()> {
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
                    report.files += 1;
                    if let Some(accent) = live.filter(|_| self.is_colored_folder(&entry.path)) {
                        let picture = self.read(&entry.path)?;
                        if let Some(svg) = std::str::from_utf8(&picture).ok().and_then(|svg| make_live(svg, accent)) {
                            fs::write(&to, svg).at(&to)?;
                            report.live += 1;
                            continue;
                        }
                        report.not_live.push(id.clone());
                    }
                    self.copy_out(&entry.path, &to)?;
                }
            }
        }
        if !variant.dark {
            self.copy_extras(root)?;
        }
        Ok(())
    }

    /// Folders come from the light accent layers that apps have no part in.
    fn is_colored_folder(&self, path: &str) -> bool {
        self.layout().layers.iter().any(|l| {
            matches!(l.role, Role::Accent { dark: false, .. })
                && l.target.as_deref().is_some_and(|dir| !self.can_be_dark(dir))
                && path.strip_prefix(&l.path).is_some_and(|rest| rest.starts_with('/'))
        })
    }

    /// Licenses and credits of a source repo, which a copy has to bring along.
    fn copy_credits(&self, root: &Path) -> Result<()> {
        for (file, node) in self.tree_under("") {
            let name = file.to_ascii_uppercase();
            let wanted = ["LICENSE", "LICENCE", "COPYING", "AUTHORS", "CREDITS"].iter().any(|w| name.starts_with(w));
            let to = root.join(&file);
            if wanted && !file.contains('/') && node == Node::File && !to.exists() {
                self.copy_out(&file, &to)?;
            }
        }
        Ok(())
    }

    /// Carries along what isn't edited: cursors, licenses, linked folders.
    fn copy_extras(&self, root: &Path) -> Result<()> {
        let icon_dirs = self.index().directories();
        self.copy_base(root, |rel| {
            let is_icon = rel.rsplit_once('/').is_some_and(|(dir, _)| icon_dirs.contains(&dir));
            !(is_icon || rel == SETTINGS_FILE || rel.starts_with("pictogram/") || rel.starts_with('.') || rel == "index.theme" || rel == "icon-theme.cache")
        })
    }

    /// Copies what the base layer has outside the icon folders, as it is.
    fn copy_base(&self, root: &Path, wanted: impl Fn(&str) -> bool) -> Result<()> {
        let base = &self.layout().layer(&Role::Base).expect("every layout has a base").path;
        for (rel, node) in self.tree_under(base) {
            if !wanted(&rel) {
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

/// Whether a pack's name can also be its folder's.
pub(crate) fn check_pack_name(name: &str) -> Result<()> {
    let bad = name.is_empty() || name.starts_with('.') || name.contains('/') || name.chars().any(char::is_control);
    if bad {
        Err(Error::BadPackName(name.to_owned()))
    } else {
        Ok(())
    }
}

/// A hidden folder beside the result, gone when the export is over.
pub(crate) struct Workplace(pub PathBuf);

impl Workplace {
    pub fn new(dest: &Path) -> Result<Self> {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = dest.join(format!(".pictogram-export-{}-{n}", std::process::id()));
        fs::create_dir_all(dest).at(dest)?;
        fs::create_dir(&path).at(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Workplace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn dark_index(name: &str, dir: &str) -> String {
    format!(
        "[Icon Theme]\nName={name}-dark\nComment=Dark app icons for {name}. Inherits the base theme.\n\
         Inherits={name}\nExample=folder\nFollowsColorScheme=true\nKDE-Extensions=.svg\n\n\
         Directories={dir}\n\n[{dir}]\nSize=64\nContext=Applications\nType=Scalable\nMinSize=16\nMaxSize=512\n"
    )
}
