#![allow(dead_code)]

use std::{collections::BTreeMap, fs, os::unix::fs::symlink, path::Path};

pub fn svg(tag: &str) -> Vec<u8> {
    format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 64 64\"><title>{tag}</title></svg>\n").into_bytes()
}

pub fn put(root: &Path, path: &str, data: impl AsRef<[u8]>) {
    let p = root.join(path);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, data).unwrap();
}

pub fn link(root: &Path, path: &str, target: &str) {
    let p = root.join(path);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    symlink(target, p).unwrap();
}

pub const INDEX: &str =
    "[Icon Theme]\nName=Mini\nInherits=hicolor\nDirectories=apps/scalable,places/scalable\n\n[apps/scalable]\nSize=64\n\n[places/scalable]\nSize=64\n";

/// A small pack laid out like Adwair's source repo.
pub fn source_pack(root: &Path) {
    put(root, "src/index.theme", INDEX);
    put(root, "src/apps/scalable/calc.svg", svg("calc"));
    put(root, "src/apps/scalable/maps.svg", svg("maps"));
    link(root, "links/apps/scalable/org.gnome.Calculator.svg", "calc.svg");
    link(root, "links/apps/scalable/kcalc.svg", "org.gnome.Calculator.svg");
    link(root, "links/apps/scalable/gone.svg", "nowhere.svg");
    link(root, "links/apps/scalable/a.svg", "b.svg");
    link(root, "links/apps/scalable/b.svg", "a.svg");
    link(root, "links/apps/scalable/out.svg", "../../../../../etc/passwd");
    link(root, "links/places/scalable/inode-directory.svg", "folder.svg");
    put(root, "make/generator/dark/calc.svg", svg("calc dark"));
    for c in ["blue", "teal"] {
        put(root, &format!("make/generator/colors/{c}/folder.svg"), svg(&format!("folder {c}")));
        put(root, &format!("make/generator/apps/{c}/calc.svg"), svg(&format!("calc {c}")));
        put(root, &format!("make/generator/dark/{c}/calc.svg"), svg(&format!("calc dark {c}")));
    }
}

/// Everything under `root`: contents, link targets and modification times.
pub fn snapshot(root: &Path) -> BTreeMap<String, String> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, String>) {
        for e in fs::read_dir(dir).unwrap().map(Result::unwrap) {
            let (p, t) = (e.path(), e.file_type().unwrap());
            let rel = p.strip_prefix(root).unwrap().display().to_string();
            if t.is_symlink() {
                out.insert(rel, format!("-> {}", fs::read_link(&p).unwrap().display()));
            } else if t.is_dir() {
                if rel != ".git" {
                    walk(root, &p, out);
                }
            } else {
                let m = e.metadata().unwrap().modified().unwrap();
                out.insert(rel, format!("{m:?} {:?}", fs::read(&p).unwrap()));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

pub fn changed(a: &BTreeMap<String, String>, b: &BTreeMap<String, String>) -> Vec<String> {
    let mut keys: Vec<_> = a.keys().chain(b.keys()).filter(|k| a.get(*k) != b.get(*k)).cloned().collect();
    keys.sort();
    keys.dedup();
    keys
}
