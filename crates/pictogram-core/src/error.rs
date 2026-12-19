use std::{io, path::PathBuf};

use crate::IconId;

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{}: {source}", path.display())]
    Io { path: PathBuf, source: io::Error },
    #[error("{} is not an icon pack: no index.theme was found", .0.display())]
    NotAPack(PathBuf),
    #[error("index.theme has no [Icon Theme] section with a Directories key")]
    BadIndex,
    #[error("there is no icon called {0}")]
    NoSuchIcon(IconId),
    #[error("the pack already has an icon called “{}”", .0.name())]
    AlreadyExists(IconId),
    #[error("{0} is a drawing, not an extra name")]
    NotAnAlias(IconId),
    #[error("“{0}” can't be used as an icon name")]
    BadName(String),
    #[error("the pack has no accent called {0}")]
    NoSuchAccent(String),
    #[error("pictogram.toml can't be read: {0}")]
    BadSettings(String),
    #[error("this pack keeps no accent versions of {0}")]
    NoAccentLayer(IconId),
    #[error("not a usable SVG: {0}")]
    BadSvg(String),
    #[error("the pack has no background called {0}")]
    NoSuchTemplate(String),
    #[error("not a color: {0}")]
    BadColor(String),
    #[error("{0} isn't an SVG, so an SVG can't take its place")]
    NotAnSvgIcon(IconId),
    #[error("this pack has no place for separate dark icons in {0}")]
    NoDarkLayer(String),
    #[error("changed on disk since the edit, so nothing was saved: {}", list(.0))]
    Conflict(Vec<PathBuf>),
    #[error("{} is reached through a link, so it was not written", .0.display())]
    UnsafePath(PathBuf),
    #[error("{} is where the pack itself is, so nothing was written there", .0.display())]
    OverItself(PathBuf),
    #[error("the pack has no cursor called {0}")]
    NoSuchCursor(String),
    #[error("there is a cursor called {0} already")]
    CursorExists(String),
    #[error("“{0}” can't be used as a cursor name")]
    BadCursorName(String),
    #[error("{0} is the cursor's own name, not an extra one")]
    NotACursorAlias(String),
    #[error("not a usable cursor: {0}")]
    BadCursor(String),
    #[error("the archive can't be opened: {0}")]
    BadArchive(String),
    #[error("the archive is too large to be an icon pack")]
    ArchiveTooLarge,
    #[error("there is no icon pack in {}", .0.display())]
    NoPackInside(PathBuf),
    #[error("“{0}” can't be used as a pack name")]
    BadPackName(String),
    #[error("{} already exists and is not empty", .0.display())]
    DestinationNotEmpty(PathBuf),
}

fn list(paths: &[PathBuf]) -> String {
    let names: Vec<_> = paths.iter().map(|p| p.display().to_string()).collect();
    names.join(", ")
}

pub(crate) trait IoContext<T> {
    fn at(self, path: impl Into<PathBuf>) -> Result<T>;
}

impl<T> IoContext<T> for io::Result<T> {
    fn at(self, path: impl Into<PathBuf>) -> Result<T> {
        self.map_err(|source| Error::Io { path: path.into(), source })
    }
}
