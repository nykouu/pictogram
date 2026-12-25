//! Opening packs that come as an archive.
//!
//! Archives come from strangers, so nothing in one is trusted: names that lead
//! out of the folder are left out, links are made only once every file is
//! written, and the size has a limit.

use std::{
    ffi::OsStr,
    fs,
    io::{self, Read, Seek},
    os::unix::fs::{symlink, PermissionsExt},
    path::{Component, Path, PathBuf},
};

use crate::{error::IoContext, export::Workplace, Error, IndexTheme, Result};

const MAX_BYTES: u64 = 4 << 30;
const MAX_ENTRIES: usize = 1_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unpacked {
    /// The new folder with everything in it.
    pub folder: PathBuf,
    /// Packs found inside by name. Archives often hold a light and a dark one.
    pub packs: Vec<(String, PathBuf)>,
    /// Entries left out because they lead out of the folder.
    pub skipped: usize,
}

/// Unpacks an archive into a new folder inside `dest`. Nothing that is there
/// already is touched, and nothing is left behind if it fails.
pub fn unpack(archive: impl AsRef<Path>, dest: impl AsRef<Path>) -> Result<Unpacked> {
    unpack_within(archive.as_ref(), dest.as_ref(), MAX_BYTES, MAX_ENTRIES)
}

fn unpack_within(archive: &Path, dest: &Path, max_bytes: u64, max_entries: usize) -> Result<Unpacked> {
    let work = Workplace::new(dest)?;
    let inside = work.0.join("unpacked");
    fs::create_dir(&inside).at(&inside)?;
    let mut out = Writer { root: &inside, left: max_bytes, entries: max_entries, hard: Vec::new(), soft: Vec::new(), skipped: 0 };
    read_archive(archive, &mut out)?;
    let skipped = out.finish()?;

    let mut top: Vec<_> = fs::read_dir(&inside).at(&inside)?.collect::<io::Result<_>>().at(&inside)?;
    let single = if top.len() == 1 { top.pop().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) } else { None };
    let (from, name) = match single {
        Some(dir) => (dir.path(), dir.file_name().to_string_lossy().into_owned()),
        None => (inside.clone(), stem(archive)),
    };
    let mut packs = Vec::new();
    find_packs(&from, &from, 0, &mut packs);
    if packs.is_empty() {
        return Err(Error::NoPackInside(archive.to_owned()));
    }
    // The main theme comes before its variants, such as Name-dark.
    packs.sort_by_key(|(name, _)| (name.chars().count(), name.to_lowercase()));
    let folder = free_name(dest, name.trim_start_matches('.'));
    fs::rename(&from, &folder).at(&folder)?;
    let packs = packs.into_iter().map(|(name, path)| (name, if path.as_os_str().is_empty() { folder.clone() } else { folder.join(path) })).collect();
    Ok(Unpacked { folder, packs, skipped })
}

fn read_archive(archive: &Path, out: &mut Writer) -> Result<()> {
    let mut file = fs::File::open(archive).at(archive)?;
    let mut start = Vec::new();
    file.by_ref().take(512).read_to_end(&mut start).at(archive)?;
    file.rewind().at(archive)?;
    let file = io::BufReader::new(file);
    let is_tar = start.get(257..262) == Some(b"ustar");
    match &start[..] {
        [0x1f, 0x8b, ..] => read_tar(flate2::bufread::MultiGzDecoder::new(file), out),
        [0xfd, b'7', b'z', b'X', b'Z', 0, ..] => read_tar(liblzma::bufread::XzDecoder::new_multi_decoder(file), out),
        [b'P', b'K', 3 | 5, ..] => read_zip(file, out),
        _ if is_tar => read_tar(file, out),
        _ => Err(Error::BadArchive(crate::tr("only .tar.gz, .tar.xz, .tar and .zip can be opened").into())),
    }
}

fn read_tar(data: impl Read, out: &mut Writer) -> Result<()> {
    let bad = |e: io::Error| Error::BadArchive(e.to_string());
    let mut tar = tar::Archive::new(data);
    for entry in tar.entries().map_err(bad)? {
        let mut entry = entry.map_err(bad)?;
        let path = entry.path().map_err(bad)?.into_owned();
        let kind = entry.header().entry_type();
        let link = entry.link_name().map_err(bad)?.map(|l| l.into_owned());
        let runs = entry.header().mode().is_ok_and(|m| m & 0o111 != 0);
        match (kind, link) {
            (tar::EntryType::Directory, _) => out.folder(&path)?,
            (tar::EntryType::Symlink, Some(to)) => out.link(&path, to)?,
            (tar::EntryType::Link, Some(to)) => out.copy_later(&path, to)?,
            _ if kind.is_file() => out.file(&path, &mut entry, runs)?,
            // Devices and the like have no place in an icon pack.
            _ => {}
        }
    }
    Ok(())
}

fn read_zip(data: impl Read + Seek, out: &mut Writer) -> Result<()> {
    let bad = |e: zip::result::ZipError| Error::BadArchive(e.to_string());
    let mut zip = zip::ZipArchive::new(data).map_err(bad)?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(bad)?;
        let path = PathBuf::from(entry.name().map_err(bad)?.replace('\\', "/"));
        let mode = entry.unix_mode().unwrap_or(0);
        if entry.is_dir() {
            out.folder(&path)?;
        } else if mode & 0o170_000 == 0o120_000 {
            let mut to = String::new();
            entry.by_ref().take(4096).read_to_string(&mut to).map_err(|e| Error::BadArchive(e.to_string()))?;
            out.link(&path, to.into())?;
        } else {
            out.file(&path, &mut entry, mode & 0o111 != 0)?;
        }
    }
    Ok(())
}

struct Writer<'a> {
    root: &'a Path,
    left: u64,
    entries: usize,
    hard: Vec<(PathBuf, PathBuf)>,
    soft: Vec<(PathBuf, PathBuf)>,
    skipped: usize,
}

impl Writer<'_> {
    /// The path below the root. `None` if it leads out, or is the root itself.
    fn place(&mut self, path: &Path) -> Result<Option<PathBuf>> {
        self.entries = self.entries.checked_sub(1).ok_or(Error::ArchiveTooLarge)?;
        let clean = clean(path);
        self.skipped += usize::from(clean.is_none());
        Ok(clean.filter(|p| !p.as_os_str().is_empty()))
    }

    fn folder(&mut self, path: &Path) -> Result<()> {
        let Some(path) = self.place(path)? else { return Ok(()) };
        let full = self.root.join(path);
        fs::create_dir_all(&full).at(full)
    }

    fn file(&mut self, path: &Path, data: &mut impl Read, runs: bool) -> Result<()> {
        let Some(path) = self.place(path)? else { return Ok(()) };
        let full = self.root.join(path);
        let dir = full.parent().expect("it is below the root");
        fs::create_dir_all(dir).at(dir)?;
        let mut file = fs::File::create(&full).at(&full)?;
        // What an archive says about its sizes isn't to be relied on.
        let written = io::copy(&mut data.take(self.left + 1), &mut file).map_err(|e| match e.kind() {
            io::ErrorKind::StorageFull => Error::Io { path: full.clone(), source: e },
            _ => Error::BadArchive(e.to_string()),
        })?;
        self.left = self.left.checked_sub(written).ok_or(Error::ArchiveTooLarge)?;
        if runs {
            fs::set_permissions(&full, fs::Permissions::from_mode(0o755)).at(&full)?;
        }
        Ok(())
    }

    fn link(&mut self, path: &Path, to: PathBuf) -> Result<()> {
        let Some(path) = self.place(path)? else { return Ok(()) };
        let dir = path.parent().unwrap_or(Path::new(""));
        if to.is_absolute() || clean(&dir.join(&to)).is_none() {
            self.skipped += 1;
        } else {
            self.soft.push((path, to));
        }
        Ok(())
    }

    fn copy_later(&mut self, path: &Path, from: PathBuf) -> Result<()> {
        let Some(path) = self.place(path)? else { return Ok(()) };
        match clean(&from) {
            Some(from) => self.hard.push((path, from)),
            None => self.skipped += 1,
        }
        Ok(())
    }

    fn finish(mut self) -> Result<usize> {
        // No link exists yet, so these can only reach files from the archive.
        for (path, from) in std::mem::take(&mut self.hard) {
            let (from, to) = (self.root.join(from), self.root.join(path));
            let Ok(size) = fs::symlink_metadata(&from).map(|m| if m.is_file() { m.len() } else { u64::MAX }) else {
                self.skipped += 1;
                continue;
            };
            if size == u64::MAX || from == to {
                continue;
            }
            self.left = self.left.checked_sub(size).ok_or(Error::ArchiveTooLarge)?;
            let dir = to.parent().expect("it is below the root");
            fs::create_dir_all(dir).at(dir)?;
            fs::copy(&from, &to).at(&to)?;
        }
        for (path, to) in std::mem::take(&mut self.soft) {
            let full = self.root.join(&path);
            // Never through another link, which could lead anywhere by now.
            if !self.real_folder(path.parent().unwrap_or(Path::new("")))? || fs::symlink_metadata(&full).is_ok() {
                self.skipped += 1;
                continue;
            }
            symlink(&to, &full).at(&full)?;
        }
        Ok(self.skipped)
    }

    /// Makes the folder if needed. `false` if a link or a file is in the way.
    fn real_folder(&self, path: &Path) -> Result<bool> {
        let mut full = self.root.to_owned();
        for part in path.components() {
            full.push(part);
            match fs::symlink_metadata(&full) {
                Ok(m) if m.is_dir() => {}
                Ok(_) => return Ok(false),
                Err(_) => fs::create_dir(&full).at(&full)?,
            }
        }
        Ok(true)
    }
}

/// Works out `.` and `..` from the text alone. `None` if it leads out.
fn clean(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::Normal(name) => out.push(name),
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    return None;
                }
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(out)
}

fn find_packs(root: &Path, dir: &Path, depth: usize, found: &mut Vec<(String, PathBuf)>) {
    let name_in = |file: &str| {
        let file = dir.join(file);
        // Not through a link, as for everything else in here.
        let is_file = fs::symlink_metadata(&file).is_ok_and(|m| m.is_file());
        let index = IndexTheme::parse(fs::read_to_string(file).ok().filter(|_| is_file)?).ok()?;
        Some(index.name().to_owned())
    };
    if let Some(name) = name_in("src/index.theme").or_else(|| name_in("index.theme")) {
        let path = dir.strip_prefix(root).unwrap_or(Path::new("")).to_owned();
        let folder = dir.file_name().unwrap_or(OsStr::new("")).to_string_lossy().into_owned();
        found.push((if name.is_empty() { folder } else { name }, path));
        return;
    }
    if depth < 3 {
        let folders = fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir()));
        folders.for_each(|e| find_packs(root, &e.path(), depth + 1, found));
    }
}

/// The archive's name without its endings.
fn stem(archive: &Path) -> String {
    let name = archive.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let lower = name.to_ascii_lowercase();
    let end = [".tar.gz", ".tar.xz", ".tgz", ".txz", ".tar", ".zip", ".gz", ".xz"].into_iter().find(|e| lower.ends_with(e));
    name[..name.len() - end.map_or(0, str::len)].to_owned()
}

fn free_name(dest: &Path, name: &str) -> PathBuf {
    let name = if name.is_empty() { "Icon Pack" } else { name };
    let names = std::iter::once(name.to_owned()).chain((2..).map(|n| format!("{name} {n}")));
    names.map(|n| dest.join(n)).find(|p| fs::symlink_metadata(p).is_err()).expect("there is always another number")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const INDEX: &str = "[Icon Theme]\nName=Mini\nDirectories=apps\n\n[apps]\nSize=64\n";

    enum E<'a> {
        File(&'a str, &'a str),
        Link(&'a str, &'a str),
        Hard(&'a str, &'a str),
    }

    /// Written by hand, since the library refuses to write names like `../x`.
    fn tar(entries: &[E]) -> Vec<u8> {
        let mut out = Vec::new();
        for e in entries {
            let (name, data, link, kind) = match e {
                E::File(n, d) => (n, *d, "", tar::EntryType::Regular),
                E::Link(n, to) => (n, "", *to, tar::EntryType::Symlink),
                E::Hard(n, to) => (n, "", *to, tar::EntryType::Link),
            };
            let mut h = tar::Header::new_gnu();
            h.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
            h.as_old_mut().linkname[..link.len()].copy_from_slice(link.as_bytes());
            h.set_entry_type(kind);
            h.set_mode(0o644);
            h.set_size(data.len() as u64);
            h.set_cksum();
            out.extend(h.as_bytes());
            out.extend(data.as_bytes());
            out.resize(out.len().next_multiple_of(512), 0);
        }
        out.resize(out.len() + 1024, 0);
        out
    }

    fn save(dir: &Path, name: &str, data: &[u8]) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, data).unwrap();
        path
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    #[test]
    fn every_kind_of_archive_opens() {
        let dir = tempfile::tempdir().unwrap();
        let plain = tar(&[
            E::File("Mini/index.theme", INDEX),
            E::File("Mini/apps/a.svg", "a"),
            E::Link("Mini/apps/b.svg", "a.svg"),
            E::Hard("Mini/apps/c.svg", "Mini/apps/a.svg"),
        ]);
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(&plain).unwrap();
        let mut xz = liblzma::write::XzEncoder::new(Vec::new(), 1);
        xz.write_all(&plain).unwrap();
        let mut zip = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        for (name, data) in [("Mini/index.theme", INDEX), ("Mini/apps/a.svg", "a"), ("Mini/apps/c.svg", "a")] {
            zip.start_file(name, options).unwrap();
            zip.write_all(data.as_bytes()).unwrap();
        }
        zip.add_symlink("Mini/apps/b.svg", "a.svg", options).unwrap();
        let zip = zip.finish().unwrap().into_inner();
        // Names don't matter, only what is inside.
        for (i, data) in [plain, gz.finish().unwrap(), xz.finish().unwrap(), zip].iter().enumerate() {
            let out = tempfile::tempdir().unwrap();
            let done = unpack(save(dir.path(), &format!("{i}.bin"), data), out.path()).unwrap();
            assert_eq!(done, Unpacked { folder: out.path().join("Mini"), packs: vec![("Mini".into(), out.path().join("Mini"))], skipped: 0 });
            assert_eq!(fs::read_link(done.folder.join("apps/b.svg")).unwrap(), Path::new("a.svg"));
            assert_eq!(fs::read(done.folder.join("apps/c.svg")).unwrap(), b"a");
            assert_eq!(names(out.path()), ["Mini"]);
        }
    }

    #[test]
    fn nothing_gets_out_of_the_folder() {
        let top = tempfile::tempdir().unwrap();
        let out = top.path().join("out");
        let file = save(
            top.path(),
            "x.tar",
            &tar(&[
                E::File("P/index.theme", INDEX),
                E::File("../evil", "x"),
                E::File("/tmp/pictogram-evil", "x"),
                E::File("P/../../evil", "x"),
                E::Link("P/abs", "/etc"),
                E::Link("P/up", "../.."),
                E::Hard("P/passwd", "../../../../../../etc/passwd"),
                // Each looks fine by itself, but the second leads out by way of the first.
                E::Link("P/d/one", ".."),
                E::Link("P/d/two", "one/../.."),
                E::Link("P/d/two/evil", "x"),
                // A file by way of a link that comes first.
                E::Link("P/s", "d"),
                E::File("P/s/inside", "x"),
            ]),
        );
        let done = unpack(&file, &out).unwrap();
        assert_eq!(done.skipped, 8);
        assert_eq!(names(top.path()), ["out", "x.tar"]);
        assert_eq!(names(&out), ["P"]);
        assert!(!Path::new("/tmp/pictogram-evil").exists());
        assert!(fs::symlink_metadata(done.folder.join("s")).unwrap().is_dir());
    }

    #[test]
    fn several_packs_are_all_found_and_names_stay_free() {
        let dir = tempfile::tempdir().unwrap();
        let dark = INDEX.replace("Mini", "Mini-dark");
        let cursors = "[Icon Theme]\nName=Cursors\n";
        let file =
            save(dir.path(), "My Pack.tar", &tar(&[E::File("b/index.theme", &dark), E::File("a/index.theme", INDEX), E::File("c/index.theme", cursors)]));
        let first = unpack(&file, dir.path()).unwrap();
        assert_eq!(first.packs.iter().map(|p| &*p.0).collect::<Vec<_>>(), ["Mini", "Mini-dark"]);
        assert_eq!(first.folder, dir.path().join("My Pack"));
        assert_eq!(unpack(&file, dir.path()).unwrap().folder, dir.path().join("My Pack 2"));
    }

    #[test]
    fn failures_leave_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let good = tar(&[E::File("index.theme", INDEX), E::File("big", &"x".repeat(5000))]);
        let file = save(dir.path(), "good.tar", &good);
        assert!(matches!(unpack_within(&file, out.path(), 4000, 10), Err(Error::ArchiveTooLarge)));
        assert!(matches!(unpack_within(&file, out.path(), 9000, 1), Err(Error::ArchiveTooLarge)));
        let cut = save(dir.path(), "cut.tar", &good[..2000]);
        assert!(matches!(unpack(cut, out.path()), Err(Error::BadArchive(_))));
        assert!(matches!(unpack(save(dir.path(), "text", b"hello"), out.path()), Err(Error::BadArchive(_))));
        assert!(matches!(unpack(save(dir.path(), "none.tar", &tar(&[E::File("a", "b")])), out.path()), Err(Error::NoPackInside(_))));
        assert!(names(out.path()).is_empty());
    }
}
