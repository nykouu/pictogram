use std::{io, path::PathBuf};

use crate::{tr, trf, IconId};

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug)]
pub enum Error {
    Io { path: PathBuf, source: io::Error },
    NotAPack(PathBuf),
    BadIndex,
    NoSuchIcon(IconId),
    AlreadyExists(IconId),
    NotAnAlias(IconId),
    BadName(String),
    NoSuchAccent(String),
    BadSettings(String),
    NoAccentLayer(IconId),
    BadSvg(String),
    NoSuchTemplate(String),
    BadColor(String),
    NotAnSvgIcon(IconId),
    NoDarkLayer(String),
    Conflict(Vec<PathBuf>),
    UnsafePath(PathBuf),
    OverItself(PathBuf),
    NoSuchCursor(String),
    CursorExists(String),
    BadCursorName(String),
    NotACursorAlias(String),
    BadCursor(String),
    BadArchive(String),
    ArchiveTooLarge,
    NoPackInside(PathBuf),
    BadPackName(String),
    DestinationNotEmpty(PathBuf),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::Io { path, source } => format!("{}: {source}", path.display()),
            Self::NotAPack(p) => trf("{0} is not an icon pack: no index.theme was found", &[&p.display()]),
            Self::BadIndex => tr("index.theme has no [Icon Theme] section with a Directories key").into(),
            Self::NoSuchIcon(id) => trf("there is no icon called {0}", &[id]),
            Self::AlreadyExists(id) => trf("the pack already has an icon called “{0}”", &[&id.name()]),
            Self::NotAnAlias(id) => trf("{0} is a drawing, not an extra name", &[id]),
            Self::BadName(n) => trf("“{0}” can’t be used as an icon name", &[n]),
            Self::NoSuchAccent(n) => trf("the pack has no accent called {0}", &[n]),
            Self::BadSettings(e) => trf("pictogram.toml can’t be read: {0}", &[e]),
            Self::NoAccentLayer(id) => trf("this pack keeps no accent versions of {0}", &[id]),
            Self::BadSvg(e) => trf("not a usable SVG: {0}", &[e]),
            Self::NoSuchTemplate(n) => trf("the pack has no background called {0}", &[n]),
            Self::BadColor(c) => trf("not a color: {0}", &[c]),
            Self::NotAnSvgIcon(id) => trf("{0} isn’t an SVG, so an SVG can’t take its place", &[id]),
            Self::NoDarkLayer(c) => trf("this pack has no place for separate dark icons in {0}", &[c]),
            Self::Conflict(paths) => trf("changed on disk since the edit, so nothing was saved: {0}", &[&list(paths)]),
            Self::UnsafePath(p) => trf("{0} is reached through a link, so it was not written", &[&p.display()]),
            Self::OverItself(p) => trf("{0} is where the pack itself is, so nothing was written there", &[&p.display()]),
            Self::NoSuchCursor(n) => trf("the pack has no cursor called {0}", &[n]),
            Self::CursorExists(n) => trf("there is a cursor called {0} already", &[n]),
            Self::BadCursorName(n) => trf("“{0}” can’t be used as a cursor name", &[n]),
            Self::NotACursorAlias(n) => trf("{0} is the cursor’s own name, not an extra one", &[n]),
            Self::BadCursor(e) => trf("not a usable cursor: {0}", &[e]),
            Self::BadArchive(e) => trf("the archive can’t be opened: {0}", &[e]),
            Self::ArchiveTooLarge => tr("the archive is too large to be an icon pack").into(),
            Self::NoPackInside(p) => trf("there is no icon pack in {0}", &[&p.display()]),
            Self::BadPackName(n) => trf("“{0}” can’t be used as a pack name", &[n]),
            Self::DestinationNotEmpty(p) => trf("{0} already exists and is not empty", &[&p.display()]),
        };
        f.write_str(&text)
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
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
