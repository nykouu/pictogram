//! Living inside a Flatpak.
//!
//! The sandbox has its own `/usr` and its own list of apps, so GLib's app list
//! holds only Pictogram there. The manifest lets the app read the places where
//! the system keeps its desktop files, and this reads them from there.

use std::{collections::HashSet, fs, path::{Path, PathBuf}, sync::OnceLock};

use gtk::{gio, glib, prelude::*};

pub fn is_flatpak() -> bool {
    static INSIDE: OnceLock<bool> = OnceLock::new();
    *INSIDE.get_or_init(|| Path::new("/.flatpak-info").exists())
}

/// Where the user's own data is, as other programs see it.
pub fn user_data() -> PathBuf {
    if !is_flatpak() {
        return glib::user_data_dir();
    }
    // The usual variable names the app's private folder here.
    std::env::var_os("HOST_XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| glib::home_dir().join(".local/share"))
}

/// An installed app: the name of its icon, and its own.
#[derive(Debug, PartialEq, Eq)]
pub struct App {
    pub icon: String,
    pub name: String,
}

/// The apps of the system around the sandbox.
pub fn host_apps() -> Vec<App> {
    let user = user_data();
    let dirs = [
        user.join("applications"),
        user.join("flatpak/exports/share/applications"),
        "/var/lib/flatpak/exports/share/applications".into(),
        "/run/host/usr/local/share/applications".into(),
        "/run/host/usr/share/applications".into(),
        "/var/lib/snapd/desktop/applications".into(),
    ];
    let desktops = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    apps_in(&dirs, &desktops.split(':').filter(|d| !d.is_empty()).collect::<Vec<_>>())
}

fn apps_in(dirs: &[PathBuf], desktops: &[&str]) -> Vec<App> {
    let mut seen = HashSet::new();
    let mut apps = Vec::new();
    for dir in dirs {
        let mut files = Vec::new();
        desktop_files(dir, "", 0, &mut files);
        files.sort();
        for (id, path) in files {
            // An earlier folder's file stands in for later ones, even to hide an app.
            if seen.insert(id) {
                apps.extend(read_app(&path, desktops));
            }
        }
    }
    apps
}

/// Desktop files with their ids, in which folders are joined with dashes.
fn desktop_files(dir: &Path, prefix: &str, depth: usize, found: &mut Vec<(String, PathBuf)>) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let (path, name) = (entry.path(), entry.file_name());
        let Some(name) = name.to_str() else { continue };
        if name.ends_with(".desktop") {
            found.push((format!("{prefix}{name}"), path));
        } else if depth < 3 && path.is_dir() {
            desktop_files(&path, &format!("{prefix}{name}-"), depth + 1, found);
        }
    }
}

/// `None` for anything an app list wouldn't show.
fn read_app(path: &Path, desktops: &[&str]) -> Option<App> {
    const GROUP: &str = "Desktop Entry";
    let file = glib::KeyFile::new();
    file.load_from_file(path, glib::KeyFileFlags::NONE).ok()?;
    let is_set = |key| file.boolean(GROUP, key).unwrap_or(false);
    if file.string(GROUP, "Type").ok()? != "Application" || is_set("NoDisplay") || is_set("Hidden") {
        return None;
    }
    let names_this = |key| {
        let list = file.string(GROUP, key).ok()?;
        Some(list.split(';').any(|d| desktops.contains(&d)))
    };
    if names_this("OnlyShowIn") == Some(false) || names_this("NotShowIn") == Some(true) {
        return None;
    }
    let name = file.locale_string(GROUP, "Name", None).ok()?;
    let icon = file.string(GROUP, "Icon").ok()?;
    Some(App { icon: icon.into(), name: name.into() })
}

/// A path as the user knows it. Folders picked from inside the sandbox are
/// shown to it under another path, which says nothing to anyone.
pub fn real_path(path: &Path) -> Option<PathBuf> {
    if !is_shared(path) {
        return Some(path.to_owned());
    }
    const REAL: &str = "xattr::document-portal.host-path";
    let info = gio::File::for_path(path).query_info(REAL, gio::FileQueryInfoFlags::NONE, gio::Cancellable::NONE).ok()?;
    let real = info.attribute_as_string(REAL)?;
    Some(PathBuf::from(real.trim_end_matches("\\x00")))
}

/// Whether the desktop lent this file or folder to the app.
pub fn is_shared(path: &Path) -> bool {
    is_flatpak() && path.starts_with(glib::user_runtime_dir().join("doc"))
}

/// For showing: `~/Projects/Adwair`.
pub fn short_path(path: &Path) -> String {
    let Some(path) = real_path(path) else {
        return path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    };
    match path.strip_prefix(glib::home_dir()) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apps_are_read_as_a_desktop_would() {
        let root = std::env::temp_dir().join(format!("pictogram-apps-{}", std::process::id()));
        let (first, second) = (root.join("a"), root.join("b"));
        let put = |path: PathBuf, text: &str| {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, format!("[Desktop Entry]\nType=Application\n{text}")).unwrap();
        };
        put(first.join("x.desktop"), "Name=Mine\nIcon=x\n");
        put(first.join("gone.desktop"), "Name=Gone\nIcon=gone\nHidden=true\n");
        put(second.join("x.desktop"), "Name=Theirs\nIcon=x\n");
        put(second.join("gone.desktop"), "Name=Gone\nIcon=gone\n");
        put(second.join("kde/y.desktop"), "Name=Y\nIcon=y\nOnlyShowIn=KDE;\n");
        put(second.join("z.desktop"), "Name=Z\nIcon=z\nNotShowIn=GNOME;KDE;\n");
        put(second.join("link.desktop"), "Name=Broken");
        let names = |desktops: &[&str]| apps_in(&[first.clone(), second.clone(), root.join("none")], desktops).into_iter().map(|a| a.name).collect::<Vec<_>>();
        assert_eq!(names(&["KDE"]), ["Mine", "Y"]);
        assert_eq!(names(&["Other"]), ["Mine", "Z"]);
        fs::remove_dir_all(&root).unwrap();
    }
}
