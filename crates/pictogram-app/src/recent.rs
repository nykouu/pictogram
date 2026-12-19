//! The packs opened last, kept in a small text file, newest first.

use std::{
    fs,
    path::{Path, PathBuf},
};

use gtk::glib;

const KEEP: usize = 5;

fn file() -> PathBuf {
    glib::user_data_dir().join("pictogram").join("recent-packs")
}

pub fn list() -> Vec<PathBuf> {
    let text = fs::read_to_string(file()).unwrap_or_default();
    text.lines().filter(|l| !l.is_empty()).map(PathBuf::from).filter(|p| p.is_dir()).collect()
}

pub fn add(pack: &Path) {
    // One path a line, so a path with a line break can't be kept.
    let Some(path) = pack.to_str().filter(|p| !p.contains('\n')) else { return };
    let mut lines = vec![path.to_owned()];
    lines.extend(list().iter().filter_map(|p| p.to_str()).filter(|p| *p != path).map(str::to_owned));
    lines.truncate(KEEP);
    let file = file();
    if let Some(dir) = file.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if let Err(e) = fs::write(&file, lines.join("\n") + "\n") {
        glib::g_warning!("pictogram", "could not remember recent packs: {e}");
    }
}
