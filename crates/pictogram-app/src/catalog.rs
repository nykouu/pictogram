//! Turns a pack into the entries that the grid shows.

use pictogram_core::{n_, tr};
use std::collections::{BTreeMap, HashMap, HashSet};

use adw::subclass::prelude::*;
use gtk::{gio, glib, prelude::*};
use pictogram_core::{Drawing, IconId, Pack, SchemeProblem, Source};
use std::cell::RefCell;

use crate::sandbox;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Category {
    Apps,
    Folders,
    FileTypes,
    Devices,
    Other,
    Symbolic,
}

impl Category {
    pub const ALL: [Self; 6] = [Self::Apps, Self::Folders, Self::FileTypes, Self::Devices, Self::Other, Self::Symbolic];

    fn of(dir: &str, context: &str) -> Self {
        if dir.contains("symbolic") {
            return Self::Symbolic;
        }
        // The context is optional, so the folder's own name is the fallback.
        let has = |word: &str| dir.split('/').any(|part| part == word);
        match context {
            "Applications" => Self::Apps,
            "Places" | "FileSystems" => Self::Folders,
            "MimeTypes" => Self::FileTypes,
            "Devices" => Self::Devices,
            "" if has("apps") => Self::Apps,
            "" if has("places") => Self::Folders,
            "" if has("mimetypes") => Self::FileTypes,
            "" if has("devices") => Self::Devices,
            _ => Self::Other,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Apps => tr("Apps"),
            Self::Folders => tr("Folders"),
            Self::FileTypes => tr("File Types"),
            Self::Devices => tr("Devices"),
            Self::Other => tr("Other"),
            Self::Symbolic => tr("Symbolic"),
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Apps => "view-grid-symbolic",
            Self::Folders => "folder-symbolic",
            Self::FileTypes => "text-x-generic-symbolic",
            Self::Devices => "drive-harddisk-symbolic",
            Self::Other => "view-more-symbolic",
            Self::Symbolic => "emblem-system-symbolic",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DarkSide {
    /// The dark theme has a picture of its own.
    Own(Source),
    /// It could have one but doesn't.
    Missing,
    /// This kind of icon looks the same in both themes.
    Shared,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// For an app the pack doesn't cover, where its icon would go.
    pub id: IconId,
    pub title: String,
    pub category: Category,
    pub aliases: Vec<IconId>,
    /// `None` for an app that the pack doesn't cover.
    pub light: Option<Source>,
    pub dark: DarkSide,
    pub installed: bool,
    pub unsaved: bool,
    /// The pack can hold a version for each accent.
    pub can_follow_accent: bool,
    pub follows_accent: bool,
    /// Made in Pictogram from a background and a logo.
    pub built: bool,
    /// Other folders that hold the same icon at another size.
    pub other_sizes: Vec<IconId>,
    /// What keeps it from following the desktop's colors, when the pack says
    /// its icons do, each with whether it is in the dark version. `None` when
    /// that isn't looked at.
    pub scheme: Option<Vec<(bool, SchemeProblem)>>,
    search: String,
}

impl Entry {
    pub fn in_pack(&self) -> bool {
        self.light.is_some()
    }

    pub fn names(&self) -> usize {
        self.aliases.len() + 1
    }

    /// It needs work before it follows the desktop's colors.
    pub fn needs_scheme_work(&self) -> bool {
        self.in_pack() && self.scheme.as_ref().is_some_and(|p| !p.is_empty())
    }

    pub fn matches(&self, query: &str) -> bool {
        query.split_whitespace().all(|word| self.search.contains(word))
    }
}

/// Installed apps by icon name.
pub type InstalledApps = BTreeMap<String, String>;

pub fn installed_apps() -> InstalledApps {
    let found = if sandbox::is_flatpak() {
        sandbox::host_apps()
    } else {
        let shown = gio::AppInfo::all().into_iter().filter(|a| a.should_show());
        let with_icon = shown.filter_map(|app| {
            let icon = app.icon().and_downcast::<gio::ThemedIcon>()?;
            Some(sandbox::App { icon: icon.names().first()?.to_string(), name: app.name().to_string() })
        });
        with_icon.collect()
    };
    let mut apps = BTreeMap::new();
    for sandbox::App { icon: name, name: title } in found {
        // Some desktop files give a file name instead of an icon name.
        let name = name.trim_end_matches(".svg").trim_end_matches(".png").to_owned();
        if !name.is_empty() && !name.contains('/') {
            apps.entry(name).or_insert(title);
        }
    }
    apps
}

/// Folders and file types that every desktop shows, so a pack should have them.
const STANDARD: [(Category, &[(&str, &str)]); 2] = [
    (
        Category::Folders,
        &[
            ("folder", n_("Folder")),
            ("folder-open", n_("Open Folder")),
            ("folder-documents", n_("Documents")),
            ("folder-download", n_("Downloads")),
            ("folder-music", n_("Music")),
            ("folder-pictures", n_("Pictures")),
            ("folder-videos", n_("Videos")),
            ("folder-publicshare", n_("Public")),
            ("folder-templates", n_("Templates")),
            ("folder-remote", n_("Remote Folder")),
            ("user-home", n_("Home")),
            ("user-desktop", n_("Desktop")),
            ("user-bookmarks", n_("Bookmarks")),
            ("user-trash", n_("Empty Trash")),
            ("user-trash-full", n_("Full Trash")),
            ("network-server", n_("Server")),
            ("network-workgroup", n_("Network")),
        ],
    ),
    (
        Category::FileTypes,
        &[
            ("text-x-generic", n_("Text")),
            ("text-html", n_("Web Page")),
            ("text-x-script", n_("Script")),
            ("application-x-executable", n_("Program")),
            ("application-pdf", n_("PDF")),
            ("application-certificate", n_("Certificate")),
            ("image-x-generic", n_("Image")),
            ("audio-x-generic", n_("Audio")),
            ("video-x-generic", n_("Video")),
            ("font-x-generic", n_("Font")),
            ("package-x-generic", n_("Archive")),
            ("x-office-document", n_("Document")),
            ("x-office-spreadsheet", n_("Spreadsheet")),
            ("x-office-presentation", n_("Presentation")),
            ("x-office-drawing", n_("Drawing")),
            ("x-office-calendar", n_("Calendar")),
        ],
    ),
];

/// Where a new app icon goes: the best folder for apps.
pub fn home_for_apps(pack: &Pack) -> Option<String> {
    home_for(pack, Category::Apps)
}

fn home_for(pack: &Pack, category: Category) -> Option<String> {
    let index = pack.index();
    let dirs = index.directories().into_iter().map(|d| (d, index.dir_info(d)));
    dirs.filter(|(dir, info)| Category::of(dir, &info.context) == category)
        .max_by_key(|(dir, info)| (info.scalable, info.size, std::cmp::Reverse(dir.to_string())))
        .map(|(dir, _)| dir.to_owned())
}

pub fn build(pack: &Pack, apps: &InstalledApps) -> Vec<Entry> {
    let (light, dark) = (pack.light_view(), pack.dark_view());
    let checks = pack.follows_color_scheme();
    let unsaved = pack.unsaved();
    let built = pack.built();
    let is_unsaved = |view: &pictogram_core::View, id: &IconId| view.path(id).is_some_and(|p| unsaved.contains(p));
    let mut groups: HashMap<(Category, String), Vec<(u32, Drawing)>> = HashMap::new();
    let dirs: HashMap<String, _> = pack.index().directories().into_iter().map(|d| (d.to_owned(), pack.index().dir_info(d))).collect();
    let mut covered: HashSet<(Category, String)> = HashSet::new();
    for drawing in pack.drawings() {
        let info = &dirs[&drawing.id.dir];
        let category = Category::of(&drawing.id.dir, &info.context);
        for id in std::iter::once(&drawing.id).chain(&drawing.aliases) {
            // A name can show a drawing from another folder, such as a place for a file type.
            let shown_as = dirs.get(&id.dir).map_or(category, |info| Category::of(&id.dir, &info.context));
            covered.insert((shown_as, id.name().to_owned()));
        }
        // Packs with a folder per size repeat every icon. Scalable wins, then the largest.
        let rank = info.size * info.scale.max(1) + if info.scalable { 10_000 } else { 0 };
        groups.entry((category, drawing.id.name().to_owned())).or_default().push((rank, drawing));
    }

    let mut entries: Vec<Entry> = groups
        .into_iter()
        .map(|((category, name), mut sizes)| {
            sizes.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.id.cmp(&b.1.id)));
            let mut sizes = sizes.into_iter().map(|(_, d)| d);
            let drawing = sizes.next().expect("a group has at least one");
            let all = || std::iter::once(&drawing.id).chain(&drawing.aliases);
            let app = if category == Category::Apps { all().find_map(|id| apps.get(id.name())) } else { None };
            let title = app.cloned().unwrap_or_else(|| name.clone());
            let mut search = title.to_lowercase();
            for id in all() {
                search.push(' ');
                search.push_str(&id.name().to_lowercase());
            }
            let scheme = (checks && category != Category::Symbolic).then(|| {
                let mut all: Vec<_> = pack.scheme_problems(&drawing.id, &light)?.into_iter().map(|p| (false, p)).collect();
                // The dark version is a drawing of its own, when there is one.
                if pack.source(&drawing.id, &dark).is_some() && pack.source(&drawing.id, &dark) != pack.source(&drawing.id, &light) {
                    all.extend(pack.scheme_problems(&drawing.id, &dark).unwrap_or_default().into_iter().map(|p| (true, p)));
                }
                Some(all)
            });
            let scheme = scheme.flatten();
            Entry {
                scheme,
                light: pack.source(&drawing.id, &light),
                dark: match pack.source(&drawing.id, &dark) {
                    Some(source) => DarkSide::Own(source),
                    None if pack.can_be_dark(&drawing.id.dir) => DarkSide::Missing,
                    None => DarkSide::Shared,
                },
                unsaved: is_unsaved(&light, &drawing.id) || is_unsaved(&dark, &drawing.id),
                can_follow_accent: pack.can_follow_accent(&drawing.id.dir),
                follows_accent: pack.follows_accent(&drawing.id),
                built: built.contains(&drawing.id),
                other_sizes: sizes.map(|d| d.id).collect(),
                installed: app.is_some(),
                id: drawing.id,
                aliases: drawing.aliases,
                title,
                category,
                search,
            }
        })
        .collect();

    let wanted = std::iter::once((Category::Apps, apps.iter().map(|(icon, title)| (icon.as_str(), title.as_str())).collect::<Vec<_>>()))
        .chain(STANDARD.into_iter().map(|(category, names)| (category, names.iter().map(|(icon, title)| (*icon, tr(title))).collect())));
    for (category, names) in wanted {
        let Some(home) = home_for(pack, category) else { continue };
        let missing = names.into_iter().filter(|(icon, _)| !covered.contains(&(category, (*icon).to_owned())));
        entries.extend(missing.map(|(icon, title)| Entry {
            id: IconId::new(&*home, format!("{icon}.svg")),
            title: title.to_owned(),
            category,
            aliases: Vec::new(),
            light: None,
            dark: if pack.can_be_dark(&home) { DarkSide::Missing } else { DarkSide::Shared },
            installed: category == Category::Apps,
            unsaved: false,
            can_follow_accent: false,
            follows_accent: false,
            built: false,
            other_sizes: Vec::new(),
            scheme: None,
            search: format!("{} {}", title.to_lowercase(), icon.to_lowercase()),
        }));
    }
    entries.sort_by_cached_key(|e| (e.category, !e.installed, e.title.to_lowercase(), e.id.clone()));
    entries
}

mod imp {
    use super::*;
    use std::sync::OnceLock;

    #[derive(Default)]
    pub struct IconItem {
        pub entry: RefCell<Option<Entry>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for IconItem {
        const NAME: &'static str = "PictogramIconItem";
        type Type = super::IconItem;
    }

    impl ObjectImpl for IconItem {
        fn signals() -> &'static [glib::subclass::Signal] {
            static SIGNALS: OnceLock<Vec<glib::subclass::Signal>> = OnceLock::new();
            SIGNALS.get_or_init(|| vec![glib::subclass::Signal::builder("changed").build()])
        }
    }
}

glib::wrapper! {
    pub struct IconItem(ObjectSubclass<imp::IconItem>);
}

impl IconItem {
    pub fn new(entry: Entry) -> Self {
        let item: Self = glib::Object::new();
        item.imp().entry.replace(Some(entry));
        item
    }

    pub fn entry(&self) -> std::cell::Ref<'_, Entry> {
        std::cell::Ref::map(self.imp().entry.borrow(), |e| e.as_ref().expect("set when it was made"))
    }

    /// Tells the tiles only if something is different.
    pub fn update(&self, entry: Entry) {
        if *self.entry() != entry {
            self.imp().entry.replace(Some(entry));
            self.emit_by_name::<()>("changed", &[]);
        }
    }

    pub fn connect_changed(&self, f: impl Fn(&Self) + 'static) -> glib::SignalHandlerId {
        self.connect_local("changed", false, move |args| {
            f(&args[0].get().expect("the sender is the item"));
            None
        })
    }
}

thread_local! {
    static PREVIEW_ACCENT: std::cell::Cell<&'static str> = const { std::cell::Cell::new("#3584e4") };
}

/// The accent that icons following the desktop's colors are shown in.
pub fn preview_accent() -> &'static str {
    PREVIEW_ACCENT.with(std::cell::Cell::get)
}

pub fn set_preview_accent(color: &'static str) {
    PREVIEW_ACCENT.with(|a| a.set(color));
}

/// The picture for one side of an entry, ready to draw.
pub fn picture(entry: &Entry, dark: bool) -> Option<(Source, crate::render::Ink)> {
    use crate::render::Ink;
    let source = match (&entry.dark, dark) {
        (DarkSide::Own(source), true) => source.clone(),
        (DarkSide::Missing, true) => return None,
        _ => entry.light.clone()?,
    };
    let ink = match (entry.category, dark) {
        (Category::Symbolic, false) => Ink::Symbolic("#2e3436"),
        (Category::Symbolic, true) => Ink::Symbolic("#ffffff"),
        _ => Ink::Scheme { dark, accent: preview_accent() },
    };
    Some((source, ink))
}
