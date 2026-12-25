//! Backgrounds of one's own, kept for every pack rather than in one.
//!
//! They are plain SVG files in a folder of the user's data, by default
//! `~/.local/share/pictogram/backgrounds`. An icon built on one takes a copy
//! into its pack, so the pack keeps working without the library.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::{build::Template, Error, Result};

#[derive(Clone, Debug)]
pub struct Library {
    dir: PathBuf,
}

impl Library {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// The user's library, where `XDG_DATA_HOME` says, or under the home
    /// folder. `None` when neither is known.
    pub fn user() -> Option<Self> {
        let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
        let data = data.or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))?;
        Some(Self::new(data.join("pictogram/backgrounds")))
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The backgrounds kept, by name. A folder that isn't there yet holds none.
    pub fn templates(&self) -> Vec<Template> {
        let Ok(entries) = fs::read_dir(&self.dir) else { return Vec::new() };
        let mut found: Vec<Template> = entries
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                let name = path.file_name()?.to_str()?.strip_suffix(".svg")?.to_owned();
                let svg = fs::read_to_string(&path).ok()?;
                Template::new(&name, &svg)
            })
            .collect();
        found.sort_by(|a, b| a.name.cmp(&b.name));
        found
    }

    /// Keeps a background, named after `file_name`, and gives it back as it
    /// will be listed. A name already in use, in the library or in `taken`,
    /// gets a number. The same drawing kept twice is only kept once.
    pub fn add(&self, file_name: &str, svg: &str, taken: &[&str]) -> Result<Template> {
        let stem = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
        let stem = stem.strip_suffix(".svgz").or_else(|| stem.strip_suffix(".svg")).unwrap_or(stem);
        let mut base: String = stem
            .chars()
            .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c.to_ascii_lowercase() } else { '-' })
            .collect::<String>()
            .split('-')
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join("-");
        if base.is_empty() {
            base = "background".into();
        }
        // Names that packs use for other drawings, such as folder shapes and
        // drawing guides, would be left out when the pack lists its backgrounds.
        if Template::new(&base, svg).is_none() {
            let renamed = format!("shape-{base}");
            if Template::new(&renamed, svg).is_none() {
                return Err(Error::BadSvg(crate::tr("it has no size, or isn’t an SVG").into()));
            }
            base = renamed;
        }
        let kept = self.templates();
        if let Some(same) = kept.iter().find(|t| t.svg.trim() == svg.trim()) {
            return Ok(same.clone());
        }
        let used = |name: &str| taken.contains(&name) || kept.iter().any(|t| t.name == name);
        let name = std::iter::once(base.clone()).chain((2..).map(|n| format!("{base}-{n}"))).find(|n| !used(n)).expect("names run on");
        let io = |source: io::Error, path: &Path| Error::Io { path: path.to_owned(), source };
        fs::create_dir_all(&self.dir).map_err(|e| io(e, &self.dir))?;
        let path = self.path(&name);
        fs::write(&path, svg).map_err(|e| io(e, &path))?;
        Template::new(&name, svg).ok_or_else(|| Error::BadSvg(crate::tr("it can’t be read back").into()))
    }

    /// Where a background is kept.
    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{name}.svg"))
    }

    /// Stops keeping a background. Icons built on it keep their own copy.
    pub fn remove(&self, name: &str) -> Result<()> {
        let path = self.path(name);
        fs::remove_file(&path).map_err(|source| Error::Io { path, source })
    }
}
