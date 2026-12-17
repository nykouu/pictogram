//! Editing a picture in another app.
//!
//! The app gets a working copy. Every time it saves, the result is handed back
//! to be taken into the pack as an ordinary change, so it can be undone and
//! nothing reaches the pack's folder before the user saves.

use std::{
    cell::RefCell,
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, SystemTime},
};

use gtk::{gio, glib, prelude::*};
use pictogram_core::{IconId, Side};

use crate::sandbox;

const SVG: &str = "image/svg+xml";
/// Some programs write a file in several goes, so wait for them to finish.
const SETTLE: Duration = Duration::from_millis(250);
const KEEP: Duration = Duration::from_secs(7 * 24 * 60 * 60);

struct Session {
    path: PathBuf,
    /// What was last given to, or taken from, the other app.
    known: Rc<RefCell<Vec<u8>>>,
    _monitor: gio::FileMonitor,
}

#[derive(Default)]
pub struct Editing {
    sessions: RefCell<HashMap<(IconId, bool), Session>>,
    folder: RefCell<Option<PathBuf>>,
}

impl Editing {
    /// Writes a working copy and watches it. `changed` gets each new version.
    pub fn start(
        &self,
        id: &IconId,
        side: Side,
        picture: &[u8],
        changed: impl Fn(Vec<u8>) + 'static,
    ) -> Result<gio::File, glib::Error> {
        let failed = |e: io::Error| glib::Error::new(gio::IOErrorEnum::Failed, &e.to_string());
        let key = (id.clone(), side == Side::Dark);
        if let Some(session) = self.sessions.borrow().get(&key) {
            // Open already: bring the copy up to date, after an undo for example.
            session.known.replace(picture.to_vec());
            fs::write(&session.path, picture).map_err(failed)?;
            return Ok(gio::File::for_path(&session.path));
        }

        // A folder for each kind, since a pack can use one name in several.
        let side_name = if side == Side::Dark { "dark" } else { "light" };
        let folder = self.folder().map_err(failed)?.join(id.dir.replace('/', "-")).join(side_name);
        fs::create_dir_all(&folder).map_err(failed)?;
        let path = folder.join(&id.file);
        fs::write(&path, picture).map_err(failed)?;

        let file = gio::File::for_path(&path);
        let known = Rc::new(RefCell::new(picture.to_vec()));
        let monitor = file.monitor_file(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE)?;
        monitor.set_rate_limit(100);
        let timer: Rc<RefCell<Option<glib::SourceId>>> = Rc::default();
        let changed = Rc::new(changed);
        let (watched, last) = (path.clone(), known.clone());
        monitor.connect_changed(move |_, _, _, _| {
            if let Some(old) = timer.take() {
                old.remove();
            }
            let (path, known, changed, done) = (watched.clone(), last.clone(), changed.clone(), timer.clone());
            let source = glib::timeout_add_local_once(SETTLE, move || {
                done.take();
                // Gone or empty for a moment while it is being replaced.
                let Ok(now) = fs::read(&path) else { return };
                if now.is_empty() || now == *known.borrow() {
                    return;
                }
                known.replace(now.clone());
                changed(now);
            });
            timer.replace(Some(source));
        });
        self.sessions.borrow_mut().insert(key, Session { path, known, _monitor: monitor });
        Ok(file)
    }

    /// Stops listening. The copies stay for a while, as they may still be open.
    pub fn stop(&self) {
        self.sessions.take();
        self.folder.take();
    }

    fn folder(&self) -> io::Result<PathBuf> {
        if let Some(folder) = &*self.folder.borrow() {
            return Ok(folder.clone());
        }
        let all = glib::user_cache_dir().join("pictogram").join("editing");
        fs::create_dir_all(&all)?;
        clean_up(&all);
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        let folder = all.join(format!("{}-{}", now.as_millis(), std::process::id()));
        fs::create_dir(&folder)?;
        self.folder.replace(Some(folder.clone()));
        Ok(folder)
    }
}

/// Removes working copies from a week ago or more.
fn clean_up(all: &Path) {
    for entry in fs::read_dir(all).into_iter().flatten().flatten() {
        // The folder's name says when it was made.
        let name = entry.file_name();
        let Some(made) = name.to_str().and_then(|n| n.split_once('-')).and_then(|(ms, _)| ms.parse::<u64>().ok()) else { continue };
        let age = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH + Duration::from_millis(made)).unwrap_or_default();
        if age > KEEP && entry.file_type().is_ok_and(|t| t.is_dir()) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

fn choice_file() -> PathBuf {
    glib::user_data_dir().join("pictogram").join("svg-editor")
}

/// Asks every time which app to use. Not a possible id of one.
pub const ASK: &str = "ask";

/// What Edit opens pictures with.
pub enum Opener {
    App(gio::AppInfo),
    /// Inside a Flatpak only the desktop knows the apps, and opens them.
    Desktop { ask: bool },
}

impl Opener {
    pub fn name(&self) -> String {
        match self {
            Self::App(app) => app.name().to_string(),
            Self::Desktop { .. } => "your SVG editor".to_owned(),
        }
    }

    pub async fn open(&self, file: &gio::File, window: &impl IsA<gtk::Window>) -> Result<(), glib::Error> {
        match self {
            Self::App(app) => {
                let context = gtk::prelude::WidgetExt::display(window.as_ref()).app_launch_context();
                app.launch_uris_future(&[&file.uri()], Some(&context)).await
            }
            Self::Desktop { ask } => {
                let launcher = gtk::FileLauncher::new(Some(file));
                launcher.set_always_ask(*ask);
                launcher.set_writable(true);
                match launcher.launch_future(Some(window)).await {
                    // Closing the list of apps is an answer, not a problem.
                    Err(e) if e.matches(gtk::DialogError::Dismissed) || e.matches(gtk::DialogError::Cancelled) => Ok(()),
                    result => result,
                }
            }
        }
    }
}

pub fn opener() -> Option<Opener> {
    if sandbox::is_flatpak() {
        return Some(Opener::Desktop { ask: choice() == ASK });
    }
    editor().map(Opener::App)
}

/// What is ticked in the menu: an app's id, or inside a Flatpak whether to ask.
pub fn choice() -> String {
    if sandbox::is_flatpak() {
        return fs::read_to_string(choice_file()).unwrap_or_default().trim().to_owned();
    }
    editor().and_then(|a| a.id()).unwrap_or_default().into()
}

/// Every app that opens SVG files, by name.
pub fn editors() -> Vec<gio::AppInfo> {
    let own = format!("{}.desktop", crate::APP_ID);
    let mut apps: Vec<_> = gio::AppInfo::all_for_type(SVG).into_iter().filter(|a| a.id().is_some_and(|id| id != own)).collect();
    apps.sort_by_key(|a| a.name().to_lowercase());
    apps.dedup_by_key(|a| a.id());
    apps
}

/// The app chosen here, or else the desktop's default for SVG files.
pub fn editor() -> Option<gio::AppInfo> {
    let apps = editors();
    let chosen = fs::read_to_string(choice_file()).unwrap_or_default();
    let find = |id: &str| apps.iter().find(|a| a.id().is_some_and(|i| i == id)).cloned();
    find(chosen.trim())
        .or_else(|| gio::AppInfo::default_for_type(SVG, false).and_then(|a| a.id()).and_then(|id| find(&id)))
        .or_else(|| apps.first().cloned())
}

pub fn choose_editor(id: &str) {
    let file = choice_file();
    if let Some(dir) = file.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if let Err(e) = fs::write(&file, id) {
        glib::g_warning!("pictogram", "could not remember the SVG editor: {e}");
    }
}
