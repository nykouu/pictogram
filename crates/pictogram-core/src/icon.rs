use std::{fmt, str::FromStr};

use crate::Error;

/// An icon's place in a finished theme: a folder such as `apps/scalable` and a
/// file name such as `calc.svg`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IconId {
    pub dir: String,
    pub file: String,
}

impl IconId {
    pub fn new(dir: impl Into<String>, file: impl Into<String>) -> Self {
        Self { dir: dir.into(), file: file.into() }
    }

    /// The name apps ask for: the file name without its extension.
    pub fn name(&self) -> &str {
        self.file.rsplit_once('.').map_or(&self.file, |(stem, _)| stem)
    }

    /// The same folder and extension with another name.
    pub fn renamed(&self, name: &str) -> Result<Self, Error> {
        let bad = name.is_empty()
            || name.starts_with('.')
            || name.contains(['/', '\\'])
            || name.chars().any(char::is_control);
        if bad {
            return Err(Error::BadName(name.to_owned()));
        }
        let ext = self.file.rsplit_once('.').map_or("svg", |(_, ext)| ext);
        Ok(Self::new(self.dir.clone(), format!("{name}.{ext}")))
    }

    pub fn path(&self) -> String {
        format!("{}/{}", self.dir, self.file)
    }
}

impl fmt::Display for IconId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.dir, self.file)
    }
}

impl FromStr for IconId {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self, Error> {
        match s.rsplit_once('/') {
            Some((dir, file)) if !dir.is_empty() && !file.is_empty() => Ok(Self::new(dir, file)),
            _ => Err(Error::BadName(s.to_owned())),
        }
    }
}
