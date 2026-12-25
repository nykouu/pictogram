use pictogram_core::{n_, tr, trf, trn};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
};

use adw::{prelude::*, subclass::prelude::*};
use gtk::{gdk, gio, glib, CompositeTemplate};
use pictogram_core::{AccentRule, IconId, Pack, ReplaceReport, Side};

use crate::{
    build_dialog,
    catalog::{self, Category, DarkSide, Entry, IconItem, InstalledApps},
    cursor_details::CursorDetails,
    cursors::{self, CursorEntry, CursorItem, CursorTile},
    details::Details,
    editing::{self, Editing},
    export_dialog, recent,
    recolor_dialog::{self, Subject},
    render::Renderer,
    sandbox,
    tile::{Sides, Tile},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    Category(Category),
    Cursors,
    NoDark,
    ColorScheme,
    NotCovered,
    MissingCursors,
    Unsaved,
}

impl Section {
    fn title(self) -> &'static str {
        match self {
            Self::Category(c) => c.title(),
            Self::NoDark => tr("No Dark Version"),
            Self::ColorScheme => tr("Color Scheme"),
            Self::NotCovered => tr("Missing Icons"),
            Self::Cursors => tr("Cursors"),
            Self::MissingCursors => tr("Missing Cursors"),
            Self::Unsaved => tr("Unsaved Changes"),
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Category(c) => c.icon(),
            Self::NoDark => "weather-clear-night-symbolic",
            Self::ColorScheme => "preferences-color-symbolic",
            Self::NotCovered => "dialog-question-symbolic",
            Self::Cursors => "input-mouse-symbolic",
            Self::MissingCursors => "input-mouse-symbolic",
            Self::Unsaved => "document-edit-symbolic",
        }
    }

    fn holds(self, entry: &Entry) -> bool {
        match self {
            Self::Category(c) => entry.category == c && entry.in_pack(),
            Self::NoDark => entry.dark == DarkSide::Missing && entry.in_pack(),
            Self::ColorScheme => entry.needs_scheme_work(),
            Self::NotCovered => !entry.in_pack(),
            Self::Unsaved => entry.unsaved,
            Self::Cursors | Self::MissingCursors => false,
        }
    }

    fn is_cursors(self) -> bool {
        matches!(self, Self::Cursors | Self::MissingCursors)
    }

    /// `has_cursors` is whether the pack has any: without, the usual ones
    /// are shown under Cursors, ready to be added, and not as to-dos.
    fn holds_cursor(self, entry: &CursorEntry, has_cursors: bool) -> bool {
        match self {
            Self::Cursors => entry.in_pack || !has_cursors,
            Self::MissingCursors => !entry.in_pack && has_cursors,
            _ => false,
        }
    }
}

struct SectionRow {
    section: Section,
    row: gtk::ListBoxRow,
    count: gtk::Label,
}

mod imp {
    use super::*;

    #[derive(CompositeTemplate, Default)]
    #[template(file = "window.ui")]
    pub struct Window {
        #[template_child]
        pub toasts: TemplateChild<adw::ToastOverlay>,
        #[template_child]
        pub pages: TemplateChild<gtk::Stack>,
        #[template_child]
        pub logo: TemplateChild<gtk::Image>,
        #[template_child]
        pub recent_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub sidebar_split: TemplateChild<adw::NavigationSplitView>,
        #[template_child]
        pub sidebar_page: TemplateChild<adw::NavigationPage>,
        #[template_child]
        pub content_page: TemplateChild<adw::NavigationPage>,
        #[template_child]
        pub sections: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub heading: TemplateChild<adw::WindowTitle>,
        #[template_child]
        pub undo_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub redo_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub details_split: TemplateChild<adw::OverlaySplitView>,
        #[template_child]
        pub details: TemplateChild<Details>,
        #[template_child]
        pub side_pages: TemplateChild<gtk::Stack>,
        #[template_child]
        pub cursor_details: TemplateChild<CursorDetails>,
        #[template_child]
        pub cursor_grid: TemplateChild<gtk::GridView>,
        #[template_child]
        pub search: TemplateChild<gtk::SearchEntry>,
        #[template_child]
        pub show_both: TemplateChild<gtk::ToggleButton>,
        #[template_child]
        pub show_light: TemplateChild<gtk::ToggleButton>,
        #[template_child]
        pub show_dark: TemplateChild<gtk::ToggleButton>,
        #[template_child]
        pub grid_pages: TemplateChild<gtk::Stack>,
        #[template_child]
        pub accent_button: TemplateChild<gtk::MenuButton>,
        #[template_child]
        pub scroller: TemplateChild<gtk::ScrolledWindow>,
        #[template_child]
        pub grid: TemplateChild<gtk::GridView>,
        #[template_child]
        pub empty: TemplateChild<adw::StatusPage>,

        pub pack: RefCell<Option<Pack>>,
        pub apps: RefCell<InstalledApps>,
        pub store: RefCell<Option<gio::ListStore>>,
        pub filter: RefCell<Option<gtk::CustomFilter>>,
        pub selection: RefCell<Option<gtk::SingleSelection>>,
        pub(super) section_rows: RefCell<Vec<SectionRow>>,
        pub(super) section: Rc<Cell<Option<Section>>>,
        pub query: Rc<RefCell<String>>,
        pub tiles: RefCell<Vec<glib::WeakRef<Tile>>>,
        pub sides: Cell<Sides>,
        pub recent_rows: RefCell<Vec<adw::ActionRow>>,
        pub toast: RefCell<Option<adw::Toast>>,
        pub close_anyway: Cell<bool>,
        pub editing: Editing,
        pub cursor_store: RefCell<Option<gio::ListStore>>,
        pub cursor_filter: RefCell<Option<gtk::CustomFilter>>,
        pub cursor_selection: RefCell<Option<gtk::SingleSelection>>,
        pub cursor_tiles: RefCell<Vec<glib::WeakRef<CursorTile>>>,
        pub has_cursors: Rc<Cell<bool>>,
        pub roles: RefCell<Option<std::rc::Weak<crate::roles_dialog::State>>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Window {
        const NAME: &'static str = "PictogramWindow";
        type Type = super::Window;
        type ParentType = adw::ApplicationWindow;

        fn class_init(klass: &mut Self::Class) {
            Details::ensure_type();
            CursorDetails::ensure_type();
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for Window {
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            obj.set_up_actions();
            obj.set_up_grid();
            obj.set_up_cursor_grid();
            obj.set_up_rest();
            obj.update_recent();
            obj.update_actions();
        }
    }

    impl WidgetImpl for Window {}

    impl WindowImpl for Window {
        fn close_request(&self) -> glib::Propagation {
            let changed = self.pack.borrow().as_ref().is_some_and(Pack::is_changed);
            if changed && !self.close_anyway.get() {
                let obj = self.obj().clone();
                glib::spawn_future_local(async move {
                    if obj.settle_changes().await {
                        obj.imp().close_anyway.set(true);
                        obj.close();
                    }
                });
                return glib::Propagation::Stop;
            }
            self.parent_close_request()
        }
    }

    impl ApplicationWindowImpl for Window {}
    impl AdwApplicationWindowImpl for Window {}
}

glib::wrapper! {
    pub struct Window(ObjectSubclass<imp::Window>)
        @extends adw::ApplicationWindow, gtk::ApplicationWindow, gtk::Window, gtk::Widget,
        @implements gio::ActionGroup, gio::ActionMap, gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget,
            gtk::Native, gtk::Root, gtk::ShortcutManager;
}

impl Window {
    pub fn new(app: &adw::Application) -> Self {
        glib::Object::builder().property("application", app).build()
    }

    // ---- Setting up

    fn set_up_actions(&self) {
        let entry = |name: &str, run: fn(&Self)| gio::ActionEntry::builder(name).activate(move |window: &Self, _, _| run(window)).build();
        self.add_action_entries([
            entry("open", |w| w.choose_folder()),
            entry("save", |w| {
                w.save();
            }),
            entry("open-archive", |w| w.choose_archive()),
            entry("new-pack", |w| w.new_pack()),
            entry("reload", |w| w.leave_pack(|w, path| w.open_now(path))),
            entry("close-pack", |w| w.leave_pack(|w, _| w.show_start())),
            entry("undo", |w| w.step(Pack::undo, n_("Undid “{0}”"))),
            entry("redo", |w| w.step(Pack::redo, n_("Redid “{0}”"))),
            entry("search", |w| {
                w.imp().search.grab_focus();
            }),
            entry("replace", |w| if w.in_cursors() { w.choose_cursor_pictures() } else { w.choose_picture(Side::Light) }),
            entry("edit", |w| if w.in_cursors() { w.edit_cursor() } else { w.edit(Side::Light) }),
            entry("add-name", |w| if w.in_cursors() { w.ask_for_cursor_name() } else { w.ask_for_name() }),
            entry("accent", |w| w.choose_accent()),
            entry("export", |w| w.export()),
            entry("new-icon", |w| w.build(None)),
            entry("build", |w| w.build(w.selected())),
            entry("color-roles", |w| w.color_roles()),
        ]);
        let named = |name: &str, run: fn(&Self, IconId)| {
            gio::ActionEntry::builder(name)
                .parameter_type(Some(glib::VariantTy::STRING))
                .activate(move |window: &Self, _, id| {
                    if let Some(id) = id.and_then(|v| v.str()).and_then(|s| s.parse().ok()) {
                        run(window, id);
                    }
                })
                .build()
        };
        self.add_action_entries([
            named("copy-name", |w, id| {
                w.clipboard().set_text(id.name());
                w.say(tr("Name copied"));
            }),
            named("split-name", |w, id| {
                let name = id.name().to_owned();
                w.change(|pack| pack.split_off(&id), &trf("{0} is a separate icon now", &[&name]), Some(id.clone()));
            }),
            named("remove-name", |w, id| {
                let name = id.name().to_owned();
                w.change(|pack| pack.remove_name(&id), &trf("{0} removed", &[&name]), None);
            }),
            gio::ActionEntry::builder("copy-cursor-name")
                .parameter_type(Some(glib::VariantTy::STRING))
                .activate(|w: &Self, _, name| {
                    if let Some(name) = name.and_then(|v| v.str()) {
                        w.clipboard().set_text(name);
                        w.say(tr("Name copied"));
                    }
                })
                .build(),
            gio::ActionEntry::builder("remove-cursor-name")
                .parameter_type(Some(glib::VariantTy::STRING))
                .activate(|w: &Self, _, name| {
                    if let Some(name) = name.and_then(|v| v.str()).map(str::to_owned) {
                        w.change(|pack| pack.remove_cursor_name(&name), &trf("{0} removed", &[&name]), None);
                    }
                })
                .build(),
            gio::ActionEntry::builder("follows-color-scheme")
                .state(false.to_variant())
                .activate(|w: &Self, action, _| {
                    let on = !action.state().and_then(|s| s.get::<bool>()).unwrap_or(false);
                    let done = if on { tr("Icons follow the color scheme") } else { tr("Icons keep their own colors") };
                    w.change(|pack| pack.set_follows_color_scheme(on), done, None);
                })
                .build(),
            gio::ActionEntry::builder("preview-accent")
                .parameter_type(Some(glib::VariantTy::STRING))
                .state("#3584e4".to_variant())
                .activate(|w: &Self, action, color| {
                    let Some(color) = color.and_then(|c| c.str()).map(str::to_owned) else { return };
                    let Some(accent) = pictogram_core::ACCENTS.iter().find(|a| a.main == color) else { return };
                    action.set_state(&color.to_variant());
                    catalog::set_preview_accent(accent.main);
                    w.redraw_tiles();
                })
                .build(),
            gio::ActionEntry::builder("svg-editor")
                .parameter_type(Some(glib::VariantTy::STRING))
                .state(editing::choice().to_variant())
                .activate(|w: &Self, action, id| {
                    if let Some(id) = id {
                        editing::choose_editor(id.str().unwrap_or_default());
                        action.set_state(id);
                        w.imp().details.update_editor();
                    }
                })
                .build(),
        ]);
        let accents = gio::Menu::new();
        for accent in pictogram_core::ACCENTS {
            let mut chars = accent.name.chars();
            let label: String = chars.next().into_iter().flat_map(char::to_uppercase).chain(chars).collect();
            let item = gio::MenuItem::new(Some(&label), None);
            item.set_action_and_target_value(Some("win.preview-accent"), Some(&accent.main.to_variant()));
            accents.append_item(&item);
        }
        self.imp().accent_button.set_menu_model(Some(&accents));
        let shortcuts = gtk::Builder::from_string(include_str!("shortcuts.ui"));
        self.set_help_overlay(shortcuts.object::<gtk::ShortcutsWindow>("help_overlay").as_ref());
    }

    fn set_up_grid(&self) {
        let imp = self.imp();
        let store = gio::ListStore::new::<IconItem>();
        let (section, query) = (imp.section.clone(), imp.query.clone());
        let filter = gtk::CustomFilter::new(move |object| {
            let item = object.downcast_ref::<IconItem>().expect("the store holds icons");
            let entry = item.entry();
            section.get().is_some_and(|s| s.holds(&entry)) && entry.matches(&query.borrow())
        });
        let filtered = gtk::FilterListModel::new(Some(store.clone()), Some(filter.clone()));
        let selection = gtk::SingleSelection::builder().model(&filtered).autoselect(false).can_unselect(true).build();

        let factory = gtk::SignalListItemFactory::new();
        let this = self.downgrade();
        factory.connect_setup(move |_, object| {
            let Some(this) = this.upgrade() else { return };
            let tile = Tile::new();
            this.imp().tiles.borrow_mut().push(tile.downgrade());
            object.downcast_ref::<gtk::ListItem>().expect("a grid cell").set_child(Some(&tile));
        });
        let this = self.downgrade();
        factory.connect_bind(move |_, object| {
            let Some(this) = this.upgrade() else { return };
            let cell = object.downcast_ref::<gtk::ListItem>().expect("a grid cell");
            let (Some(tile), Some(item)) = (cell.child().and_downcast::<Tile>(), cell.item().and_downcast::<IconItem>()) else { return };
            cell.set_accessible_label(&item.entry().title);
            tile.bind(&item, this.imp().sides.get());
        });
        factory.connect_unbind(|_, object| {
            let cell = object.downcast_ref::<gtk::ListItem>().expect("a grid cell");
            if let Some(tile) = cell.child().and_downcast::<Tile>() {
                tile.unbind();
            }
        });
        imp.grid.set_factory(Some(&factory));
        imp.grid.set_model(Some(&selection));

        let this = self.downgrade();
        selection.connect_selected_item_notify(move |selection| {
            if let Some(this) = this.upgrade() {
                let item = selection.selected_item().and_downcast::<IconItem>();
                this.imp().details.show(item.as_ref());
                this.update_actions();
            }
        });
        // On a narrow window the pane covers the grid, so a click has to ask for it.
        let this = self.downgrade();
        imp.grid.connect_activate(move |_, _| {
            if let Some(this) = this.upgrade() {
                this.imp().details_split.set_show_sidebar(true);
            }
        });
        let this = self.downgrade();
        filtered.connect_items_changed(move |_, _, _, _| {
            if let Some(this) = this.upgrade() {
                this.update_heading();
            }
        });
        imp.store.replace(Some(store));
        imp.filter.replace(Some(filter));
        imp.selection.replace(Some(selection));
    }

    fn set_up_cursor_grid(&self) {
        let imp = self.imp();
        let store = gio::ListStore::new::<CursorItem>();
        let (section, query, has_cursors) = (imp.section.clone(), imp.query.clone(), imp.has_cursors.clone());
        let filter = gtk::CustomFilter::new(move |object| {
            let entry = object.downcast_ref::<CursorItem>().expect("the store holds cursors").entry();
            section.get().is_some_and(|s| s.holds_cursor(&entry, has_cursors.get())) && entry.matches(&query.borrow())
        });
        let filtered = gtk::FilterListModel::new(Some(store.clone()), Some(filter.clone()));
        let selection = gtk::SingleSelection::builder().model(&filtered).autoselect(false).can_unselect(true).build();
        let factory = gtk::SignalListItemFactory::new();
        let this = self.downgrade();
        factory.connect_setup(move |_, object| {
            let Some(this) = this.upgrade() else { return };
            let tile = CursorTile::default();
            this.imp().cursor_tiles.borrow_mut().push(tile.downgrade());
            object.downcast_ref::<gtk::ListItem>().expect("a grid cell").set_child(Some(&tile));
        });
        let this = self.downgrade();
        factory.connect_bind(move |_, object| {
            let Some(this) = this.upgrade() else { return };
            let cell = object.downcast_ref::<gtk::ListItem>().expect("a grid cell");
            let (Some(tile), Some(item)) = (cell.child().and_downcast::<CursorTile>(), cell.item().and_downcast::<CursorItem>()) else { return };
            cell.set_accessible_label(&item.entry().title);
            tile.bind(&item, this.imp().sides.get());
        });
        factory.connect_unbind(|_, object| {
            if let Some(tile) = object.downcast_ref::<gtk::ListItem>().and_then(|c| c.child()).and_downcast::<CursorTile>() {
                tile.unbind();
            }
        });
        imp.cursor_grid.set_factory(Some(&factory));
        imp.cursor_grid.set_model(Some(&selection));
        let this = self.downgrade();
        selection.connect_selected_item_notify(move |selection| {
            if let Some(this) = this.upgrade() {
                this.imp().cursor_details.show(selection.selected_item().and_downcast::<CursorItem>().as_ref());
                this.update_actions();
            }
        });
        let this = self.downgrade();
        imp.cursor_grid.connect_activate(move |_, _| {
            if let Some(this) = this.upgrade() {
                this.imp().details_split.set_show_sidebar(true);
            }
        });
        let this = self.downgrade();
        filtered.connect_items_changed(move |_, _, _, _| {
            if let Some(this) = this.upgrade() {
                this.update_heading();
            }
        });
        imp.cursor_store.replace(Some(store));
        imp.cursor_filter.replace(Some(filter));
        imp.cursor_selection.replace(Some(selection));
    }

    fn set_up_rest(&self) {
        let imp = self.imp();
        let logo = glib::Bytes::from_static(include_bytes!("../../../data/icons/io.github.nykouu.Pictogram.svg"));
        if let Ok(texture) = gdk::Texture::from_bytes(&logo) {
            imp.logo.set_paintable(Some(&texture));
        }

        let this = self.downgrade();
        imp.search.connect_search_changed(move |entry| {
            if let Some(this) = this.upgrade() {
                this.imp().query.replace(entry.text().trim().to_lowercase());
                this.refilter();
            }
        });
        imp.search.set_key_capture_widget(Some(&*imp.grid));

        let this = self.downgrade();
        imp.sections.connect_row_selected(move |_, row| {
            let (Some(this), Some(row)) = (this.upgrade(), row) else { return };
            let section = this.imp().section_rows.borrow().iter().find(|s| s.row == *row).map(|s| s.section);
            this.imp().section.set(section);
            let cursors = section.is_some_and(Section::is_cursors);
            this.imp().side_pages.set_visible_child_name(if cursors { "cursor" } else { "icon" });
            this.imp().search.set_placeholder_text(Some(if cursors { tr("Search cursor names") } else { tr("Search apps and icon names") }));
            this.refilter();
            this.update_actions();
        });
        let this = self.downgrade();
        imp.sections.connect_row_activated(move |_, _| {
            if let Some(this) = this.upgrade() {
                this.imp().sidebar_split.set_show_content(true);
            }
        });

        for (button, sides) in [(&imp.show_both, Sides::Both), (&imp.show_light, Sides::Light), (&imp.show_dark, Sides::Dark)] {
            let this = self.downgrade();
            button.connect_toggled(move |button| {
                let Some(this) = this.upgrade().filter(|_| button.is_active()) else { return };
                this.imp().sides.set(sides);
                this.imp().cursor_tiles.borrow_mut().retain(|t| t.upgrade().inspect(|tile| tile.set_sides(sides)).is_some());
                this.imp().tiles.borrow_mut().retain(|t| match t.upgrade() {
                    Some(tile) => {
                        tile.set_sides(sides);
                        true
                    }
                    None => false,
                });
            });
        }

        let this = self.downgrade();
        imp.details.connect_choose(move |side| {
            if let Some(this) = this.upgrade() {
                this.choose_picture(side);
            }
        });
        let this = self.downgrade();
        imp.details.connect_edit(move |side| {
            if let Some(this) = this.upgrade() {
                this.edit(side);
            }
        });
        let this = self.downgrade();
        imp.details.connect_dropped(move |side, file| {
            if let Some(this) = this.upgrade() {
                this.use_picture(side, file);
            }
        });
        let this = self.downgrade();
        imp.cursor_details.connect_choose(move || {
            if let Some(this) = this.upgrade() {
                this.choose_cursor_pictures();
            }
        });
        let this = self.downgrade();
        imp.cursor_details.connect_edit(move || {
            if let Some(this) = this.upgrade() {
                this.edit_cursor();
            }
        });
        let this = self.downgrade();
        imp.cursor_details.connect_dropped(move |files| {
            if let Some(this) = this.upgrade() {
                this.use_cursor_files(files);
            }
        });
        let this = self.downgrade();
        imp.cursor_details.connect_hotspot(move |x, y| {
            let Some(this) = this.upgrade() else { return };
            let Some((name, title)) = this.selected_cursor().map(|i| (i.entry().name.clone(), i.entry().title.clone())) else { return };
            this.change(|pack| pack.set_cursor_hotspot(&name, (x, y)), &trf("Hotspot of {0} moved", &[&title]), None);
        });
        let this = self.downgrade();
        imp.cursor_details.connect_timing(move |nominal, delay| {
            let Some(this) = this.upgrade() else { return };
            let Some(item) = this.selected_cursor() else { return };
            let (name, title, drawing) = (item.entry().name.clone(), item.entry().title.clone(), item.entry().drawing.clone());
            let Some(mut drawing) = drawing.map(|d| (*d).clone()) else { return };
            drawing.nominal = nominal;
            if drawing.frames.len() > 1 {
                drawing.frames.iter_mut().for_each(|(_, d)| *d = delay);
            }
            this.change(|pack| pack.set_cursor(&name, &drawing), &trf("{0} changed", &[&title]), None);
        });
        // Start with the pane open only where it doesn't cover anything.
        imp.details_split.connect_collapsed_notify(|split| split.set_show_sidebar(!split.is_collapsed()));
    }

    // ---- Opening

    fn choose_folder(&self) {
        let this = self.clone();
        glib::spawn_future_local(async move {
            let dialog = gtk::FileDialog::builder().title(tr("Open Icon Pack")).modal(true).build();
            if let Ok(folder) = dialog.select_folder_future(Some(&this)).await {
                match folder.path() {
                    Some(path) => this.open(path),
                    None => this.say(tr("Only folders on this computer can be opened")),
                }
            }
        });
    }

    /// Opens a pack, after asking about unsaved changes to the one before.
    pub fn open(&self, path: PathBuf) {
        let this = self.clone();
        glib::spawn_future_local(async move {
            if this.settle_changes().await {
                if path.is_file() {
                    this.unpack(path).await;
                } else {
                    this.open_now(path);
                }
            }
        });
    }

    fn choose_archive(&self) {
        let this = self.clone();
        glib::spawn_future_local(async move {
            let filter = gtk::FileFilter::new();
            filter.set_name(Some(tr("Archives")));
            for ending in ["tar.gz", "tgz", "tar.xz", "txz", "tar", "zip"] {
                filter.add_suffix(ending);
            }
            let filters = gio::ListStore::new::<gtk::FileFilter>();
            filters.append(&filter);
            let dialog = gtk::FileDialog::builder().title(tr("Open Archive")).modal(true).filters(&filters).build();
            if let Some(path) = dialog.open_future(Some(&this)).await.ok().and_then(|f| f.path()) {
                this.open(path);
            }
        });
    }

    /// Unpacks an archive into a folder that the user picks, and opens it.
    async fn unpack(&self, archive: PathBuf) {
        let dialog = gtk::FileDialog::builder().title(tr("Choose Where to Unpack")).accept_label(tr("Unpack Here")).modal(true).build();
        let Some(dest) = dialog.select_folder_future(Some(self)).await.ok().and_then(|f| f.path()) else { return };
        let imp = self.imp();
        let before = imp.pages.visible_child_name();
        imp.pages.set_visible_child_name("loading");
        let name = file_name(&archive);
        let unpacked = gio::spawn_blocking(move || pictogram_core::unpack(archive, dest)).await;
        let back = || imp.pages.set_visible_child_name(before.as_deref().unwrap_or("start"));
        let done = match unpacked {
            Ok(Ok(done)) => done,
            Ok(Err(error)) => {
                back();
                return self.explain(&trf("Couldn’t Open “{0}”", &[&name]), &sentence(&error)).await;
            }
            Err(_) => {
                back();
                return self.explain(&trf("Couldn’t Open “{0}”", &[&name]), tr("Something went wrong while unpacking it")).await;
            }
        };
        let pack = if done.packs.len() == 1 { Some(done.packs[0].1.clone()) } else { self.pick_pack(&done.packs).await };
        let Some(pack) = pack else {
            back();
            return self.say(&trf("Unpacked to {0}", &[&sandbox::short_path(&done.folder)]));
        };
        self.open_now(pack);
        let mut text = trf("Unpacked to {0}", &[&sandbox::short_path(&done.folder)]);
        if done.skipped > 0 {
            text.push_str(". ");
            text.push_str(&trn("{0} unsafe entry was left out", "{0} unsafe entries were left out", done.skipped as u64, &[&done.skipped]));
        }
        self.say(&text);
    }

    async fn pick_pack(&self, packs: &[(String, PathBuf)]) -> Option<PathBuf> {
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
        let mut checks: Vec<gtk::CheckButton> = Vec::new();
        for (name, path) in packs {
            let check = gtk::CheckButton::builder().valign(gtk::Align::Center).active(checks.is_empty()).build();
            check.set_group(checks.first());
            let row = adw::ActionRow::builder().title(glib::markup_escape_text(name)).activatable_widget(&check).build();
            if *name != file_name(path) {
                row.set_subtitle(&glib::markup_escape_text(&file_name(path)));
            }
            row.add_prefix(&check);
            list.append(&row);
            checks.push(check);
        }
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(320)
            .child(&list)
            .build();
        let body = trf("The archive holds {0} packs. The others stay beside it and can be opened later", &[&packs.len()]);
        let dialog = adw::AlertDialog::new(Some(tr("Choose a Pack")), Some(&body));
        dialog.set_extra_child(Some(&scroll));
        dialog.add_responses(&[("cancel", tr("Cancel")), ("open", tr("Open"))]);
        dialog.set_response_appearance("open", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("open"));
        dialog.set_close_response("cancel");
        if dialog.choose_future(Some(self)).await != "open" {
            return None;
        }
        checks.iter().position(CheckButtonExt::is_active).map(|i| packs[i].1.clone())
    }

    fn new_pack(&self) {
        let this = self.clone();
        glib::spawn_future_local(async move {
            if !this.settle_changes().await {
                return;
            }
            let entry = adw::EntryRow::builder().title(tr("Pack Name")).activates_default(true).build();
            let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
            list.append(&entry);
            let dialog = adw::AlertDialog::new(Some(tr("New Pack")), Some(tr("A folder with this name is made where you choose")));
            dialog.set_extra_child(Some(&list));
            dialog.add_responses(&[("cancel", tr("Cancel")), ("choose", tr("Choose Folder…"))]);
            dialog.set_response_appearance("choose", adw::ResponseAppearance::Suggested);
            dialog.set_response_enabled("choose", false);
            dialog.set_default_response(Some("choose"));
            dialog.set_close_response("cancel");
            let d = dialog.downgrade();
            entry.connect_changed(move |entry| {
                if let Some(d) = d.upgrade() {
                    d.set_response_enabled("choose", !entry.text().trim().is_empty());
                }
            });
            dialog.set_focus(Some(&entry));
            if dialog.choose_future(Some(&this)).await != "choose" {
                return;
            }
            let name = entry.text().trim().to_owned();
            let picker = gtk::FileDialog::builder().title(trf("Choose Where to Put “{0}”", &[&name])).accept_label(tr("Create Here")).modal(true).build();
            let Some(dest) = picker.select_folder_future(Some(&this)).await.ok().and_then(|f| f.path()) else { return };
            match Pack::create(dest, &name) {
                Ok(pack) => this.open_now(pack.root().to_owned()),
                Err(error) => this.explain(tr("Couldn’t Make Pack"), &sentence(&error)).await,
            }
        });
    }

    fn open_now(&self, path: PathBuf) {
        let this = self.clone();
        glib::spawn_future_local(async move {
            let imp = this.imp();
            let before = imp.pages.visible_child_name();
            let same = imp.pack.borrow().as_ref().is_some_and(|p| p.root() == path);
            if !same {
                imp.pages.set_visible_child_name("loading");
            }
            let folder = path.clone();
            let opened = gio::spawn_blocking(move || {
                let pack = Pack::open(&folder)?;
                let apps = catalog::installed_apps();
                let entries = catalog::build(&pack, &apps);
                Ok::<_, pictogram_core::Error>((pack, apps, entries))
            })
            .await;
            match opened {
                Ok(Ok((pack, apps, entries))) => this.show_pack(pack, apps, entries, same),
                Ok(Err(error)) => {
                    imp.pages.set_visible_child_name(before.as_deref().unwrap_or("start"));
                    this.explain(&trf("Couldn’t Open “{0}”", &[&file_name(&path)]), &sentence(&error)).await;
                }
                Err(_) => {
                    imp.pages.set_visible_child_name("start");
                    this.explain(tr("Couldn’t Open Pack"), tr("Something went wrong while reading it")).await;
                }
            }
        });
    }

    fn show_pack(&self, pack: Pack, apps: InstalledApps, entries: Vec<Entry>, reload: bool) {
        let imp = self.imp();
        Renderer::shared().clear();
        recent::add(pack.root());
        self.update_recent();
        let name = match pack.index().name() {
            "" => file_name(pack.root()),
            name => name.to_owned(),
        };
        imp.sidebar_page.set_title(&name);
        // Icons that follow the color scheme first show in the pack's own accent.
        if !reload {
            let own = pack.browse_variant().accent.and_then(|a| pictogram_core::find_accent(&a)).unwrap_or(&pictogram_core::ACCENTS[0]);
            catalog::set_preview_accent(own.main);
            if let Some(action) = self.lookup_action("preview-accent").and_downcast::<gio::SimpleAction>() {
                action.set_state(&own.main.to_variant());
            }
        }
        self.set_title(Some(&format!("{name} – Pictogram")));
        imp.details.set_apps(apps.clone());
        imp.apps.replace(apps);
        imp.pack.replace(Some(pack));
        if reload {
            self.update_entries(entries);
            self.fill_cursors();
        } else {
            imp.editing.stop();
            imp.search.set_text("");
            imp.query.replace(String::new());
            self.fill(entries);
            self.fill_cursors();
            self.build_sections();
            imp.details_split.set_show_sidebar(!imp.details_split.is_collapsed());
        }
        self.update_counts();
        self.update_actions();
        imp.pages.set_visible_child_name("pack");
        imp.grid.grab_focus();
    }

    fn show_start(&self) {
        let imp = self.imp();
        imp.pack.replace(None);
        imp.editing.stop();
        self.fill(Vec::new());
        self.fill_cursors();
        self.set_title(Some("Pictogram"));
        self.update_actions();
        imp.pages.set_visible_child_name("start");
    }

    /// Asks about unsaved changes, then does `then` with the pack's folder.
    fn leave_pack(&self, then: fn(&Self, PathBuf)) {
        let Some(root) = self.imp().pack.borrow().as_ref().map(|p| p.root().to_owned()) else { return };
        let this = self.clone();
        glib::spawn_future_local(async move {
            if this.settle_changes().await {
                then(&this, root);
            }
        });
    }

    fn update_recent(&self) {
        let imp = self.imp();
        for row in imp.recent_rows.take() {
            imp.recent_group.remove(&row);
        }
        for path in recent::list() {
            let row = adw::ActionRow::builder()
                .title(glib::markup_escape_text(&file_name(&path)))
                .subtitle(glib::markup_escape_text(&sandbox::short_path(&path)))
                .activatable(true)
                .build();
            row.add_prefix(&gtk::Image::from_icon_name("folder-symbolic"));
            row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
            let this = self.downgrade();
            row.connect_activated(move |_| {
                if let Some(this) = this.upgrade() {
                    this.open(path.clone());
                }
            });
            imp.recent_group.add(&row);
            imp.recent_rows.borrow_mut().push(row);
        }
        imp.recent_group.set_visible(!imp.recent_rows.borrow().is_empty());
    }

    // ---- The grid and the sidebar

    fn store(&self) -> gio::ListStore {
        self.imp().store.borrow().clone().expect("set up with the window")
    }

    fn items(&self) -> impl Iterator<Item = IconItem> {
        let store = self.store();
        (0..store.n_items()).filter_map(move |i| store.item(i).and_downcast())
    }

    fn fill(&self, entries: Vec<Entry>) {
        let items: Vec<_> = entries.into_iter().map(IconItem::new).collect();
        let store = self.store();
        store.splice(0, store.n_items(), &items);
    }

    /// Takes in an edited pack. Items are kept where possible, so the grid
    /// stays where it is.
    fn update_entries(&self, entries: Vec<Entry>) {
        let imp = self.imp();
        let selection = imp.selection.borrow().clone().expect("set up with the window");
        let selected = selection.selected_item().and_downcast::<IconItem>();
        let old: Vec<_> = self.items().collect();
        let same = old.len() == entries.len() && old.iter().zip(&entries).all(|(item, entry)| item.entry().id == entry.id);
        if same {
            old.iter().zip(entries).for_each(|(item, entry)| item.update(entry));
        } else {
            let mut known: HashMap<_, _> = old.into_iter().map(|item| (item.entry().id.clone(), item.clone())).collect();
            let items: Vec<_> = entries
                .into_iter()
                .map(|entry| match known.remove(&entry.id) {
                    Some(item) => {
                        item.update(entry);
                        item
                    }
                    None => IconItem::new(entry),
                })
                .collect();
            let store = self.store();
            store.splice(0, store.n_items(), &items);
        }
        self.update_counts();
        self.refilter();
        if let Some(selected) = selected {
            let at = (0..selection.n_items()).find(|i| selection.item(*i).and_downcast::<IconItem>().as_ref() == Some(&selected));
            selection.set_selected(at.unwrap_or(gtk::INVALID_LIST_POSITION));
        }
        self.update_actions();
    }

    fn rebuild(&self) {
        let entries = {
            let pack = self.imp().pack.borrow();
            let Some(pack) = &*pack else { return };
            catalog::build(pack, &self.imp().apps.borrow())
        };
        self.update_entries(entries);
        self.fill_cursors();
        self.add_new_sections();
        self.update_counts();
        // An open Color Roles dialog shows the icon as it is now.
        let roles = self.imp().roles.borrow().as_ref().and_then(std::rc::Weak::upgrade);
        if let Some(roles) = roles {
            roles.reload();
        }
    }

    fn sections_with_icons(&self) -> Vec<Section> {
        let has_cursors = self.imp().has_cursors.get();
        let has = |section: &Section| match section {
            Section::Unsaved | Section::Cursors => true,
            Section::MissingCursors => self.cursor_items().any(|i| section.holds_cursor(&i.entry(), has_cursors)),
            _ => self.items().any(|i| section.holds(&i.entry())),
        };
        let all = Category::ALL.into_iter().map(Section::Category).chain([
            Section::Cursors,
            Section::NoDark,
            Section::ColorScheme,
            Section::NotCovered,
            Section::MissingCursors,
            Section::Unsaved,
        ]);
        all.filter(has).collect()
    }

    /// Adds sections that got their first icon. Ones that are empty now stay,
    /// so that the list doesn't move while working through it.
    fn add_new_sections(&self) {
        let known: Vec<_> = self.imp().section_rows.borrow().iter().map(|s| s.section).collect();
        if self.sections_with_icons().iter().all(|s| known.contains(s)) {
            return;
        }
        let (current, selected) = (self.imp().section.get(), self.selected().map(|i| i.entry().id.clone()));
        self.build_sections();
        let row = self.imp().section_rows.borrow().iter().find(|s| Some(s.section) == current).map(|s| s.row.clone());
        if let Some(row) = row {
            self.imp().sections.select_row(Some(&row));
        }
        if let Some(id) = selected {
            self.select(&id);
        }
    }

    fn build_sections(&self) {
        let imp = self.imp();
        imp.section_rows.take();
        imp.sections.remove_all();
        let sections = self.sections_with_icons();
        let to_do = sections.iter().filter(|s| matches!(s, Section::Category(_) | Section::Cursors)).count();
        for (i, section) in sections.into_iter().enumerate() {
            if i == to_do {
                let label = gtk::Label::builder().label(tr("To Do")).halign(gtk::Align::Start).margin_top(12).css_classes(["heading", "dim-label"]).build();
                let row = gtk::ListBoxRow::builder().child(&label).selectable(false).activatable(false).can_focus(false).build();
                imp.sections.append(&row);
            }
            let line = gtk::Box::builder().spacing(12).build();
            line.append(&gtk::Image::from_icon_name(section.icon()));
            line.append(&gtk::Label::builder().label(section.title()).hexpand(true).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build());
            let count = gtk::Label::builder().css_classes(["dim-label", "numeric"]).build();
            line.append(&count);
            let row = gtk::ListBoxRow::builder().child(&line).build();
            imp.sections.append(&row);
            imp.section_rows.borrow_mut().push(SectionRow { section, row, count });
        }
        let first = imp.section_rows.borrow().first().map(|s| s.row.clone());
        imp.sections.select_row(first.as_ref());
    }

    fn update_counts(&self) {
        let has_cursors = self.imp().has_cursors.get();
        for s in self.imp().section_rows.borrow().iter() {
            let cursors = self.cursor_items().filter(|i| s.section.holds_cursor(&i.entry(), has_cursors)).count();
            let n = self.items().filter(|i| s.section.holds(&i.entry())).count() + cursors;
            s.count.set_label(&pictogram_core::group_digits(n));
            s.count.set_visible(n > 0);
        }
    }

    fn refilter(&self) {
        if let Some(filter) = &*self.imp().filter.borrow() {
            filter.changed(gtk::FilterChange::Different);
        }
        if let Some(filter) = &*self.imp().cursor_filter.borrow() {
            filter.changed(gtk::FilterChange::Different);
        }
        self.update_heading();
    }

    fn update_heading(&self) {
        let imp = self.imp();
        let Some(section) = imp.section.get() else { return };
        let cursors = section.is_cursors();
        let shown = if cursors { &imp.cursor_selection } else { &imp.selection }.borrow().as_ref().map_or(0, |s| s.n_items()) as usize;
        imp.heading.set_title(section.title());
        let count = pictogram_core::group_digits(shown);
        imp.heading.set_subtitle(&if cursors {
            trn("{0} cursor", "{0} cursors", shown as u64, &[&count])
        } else {
            trn("{0} icon", "{0} icons", shown as u64, &[&count])
        });
        imp.content_page.set_title(section.title());
        if shown > 0 {
            imp.grid_pages.set_visible_child_name(if cursors { "cursors" } else { "grid" });
            return;
        }
        let (icon, title, text) = match section {
            _ if !imp.query.borrow().is_empty() => ("edit-find-symbolic", tr("No Results Found"), tr("Try a different search or section")),
            Section::Unsaved if self.cursor_items().any(|i| i.entry().unsaved) => {
                ("object-select-symbolic", tr("No Unsaved Icons"), tr("Changed cursors are marked with a dot under Cursors until they are saved"))
            }
            Section::Unsaved => ("object-select-symbolic", tr("No Unsaved Changes"), tr("Edited icons appear here until they are saved")),
            Section::NoDark => ("object-select-symbolic", tr("All Done"), tr("Every app icon has a dark version")),
            Section::ColorScheme => ("object-select-symbolic", tr("All Done"), tr("Every icon takes the desktop’s colors")),
            Section::NotCovered => ("object-select-symbolic", tr("All Done"), tr("Every installed app and common folder has an icon in this pack")),
            Section::MissingCursors => ("object-select-symbolic", tr("All Done"), tr("The pack has every usual cursor")),
            Section::Cursors => ("input-mouse-symbolic", tr("No Cursors"), ""),
            Section::Category(_) => ("image-x-generic-symbolic", tr("No Icons"), ""),
        };
        imp.empty.set_icon_name(Some(icon));
        imp.empty.set_title(title);
        imp.empty.set_description(Some(text).filter(|t| !t.is_empty()));
        imp.grid_pages.set_visible_child_name("empty");
    }

    /// Draws every icon again, as after the preview accent changed.
    fn redraw_tiles(&self) {
        self.imp().tiles.borrow_mut().retain(|t| t.upgrade().inspect(Tile::refresh).is_some());
        self.imp().details.refresh();
    }

    // ---- Cursors

    fn cursor_items(&self) -> impl Iterator<Item = CursorItem> {
        let store = self.imp().cursor_store.borrow().clone().expect("set up with the window");
        (0..store.n_items()).filter_map(move |i| store.item(i).and_downcast())
    }

    /// Reads the pack's cursors again, keeping the pictures of ones that are the same.
    fn fill_cursors(&self) {
        let imp = self.imp();
        let store = imp.cursor_store.borrow().clone().expect("set up with the window");
        let selection = imp.cursor_selection.borrow().clone().expect("set up with the window");
        let selected = selection.selected_item().and_downcast::<CursorItem>();
        let (entries, sizes) = {
            let pack = imp.pack.borrow();
            match &*pack {
                Some(pack) => {
                    let old: Vec<CursorEntry> = self.cursor_items().map(|i| i.entry().clone()).collect();
                    (cursors::build(pack, &old), pack.cursor_sizes())
                }
                None => (Vec::new(), Vec::new()),
            }
        };
        imp.has_cursors.set(entries.iter().any(|e| e.in_pack));
        cursors::update_store(&store, entries);
        imp.cursor_details.set_sizes(sizes);
        if let Some(filter) = &*imp.cursor_filter.borrow() {
            filter.changed(gtk::FilterChange::Different);
        }
        if let Some(selected) = selected {
            let at = (0..selection.n_items()).find(|i| selection.item(*i).and_downcast::<CursorItem>().as_ref() == Some(&selected));
            selection.set_selected(at.unwrap_or(gtk::INVALID_LIST_POSITION));
        }
    }

    fn in_cursors(&self) -> bool {
        self.imp().section.get().is_some_and(Section::is_cursors)
    }

    fn selected_cursor(&self) -> Option<CursorItem> {
        self.imp().cursor_selection.borrow().as_ref()?.selected_item().and_downcast()
    }

    fn choose_cursor_pictures(&self) {
        if self.selected_cursor().is_none() {
            return;
        }
        let this = self.clone();
        glib::spawn_future_local(async move {
            let filter = gtk::FileFilter::new();
            filter.set_name(Some(tr("SVG Images")));
            filter.add_mime_type("image/svg+xml");
            let filters = gio::ListStore::new::<gtk::FileFilter>();
            filters.append(&filter);
            let dialog = gtk::FileDialog::builder().title(tr("Choose Cursor Pictures")).modal(true).filters(&filters).build();
            if let Ok(files) = dialog.open_multiple_future(Some(&this)).await {
                let files: Vec<gio::File> = (0..files.n_items()).filter_map(|i| files.item(i).and_downcast()).collect();
                this.use_cursor_files(files);
            }
        });
    }

    /// One SVG makes a still cursor; several, or a folder of them, a moving one,
    /// frames in the order of their names.
    fn use_cursor_files(&self, files: Vec<gio::File>) {
        let Some(item) = self.selected_cursor() else { return };
        let this = self.clone();
        glib::spawn_future_local(async move {
            let mut pictures = Vec::new();
            for file in files {
                let is_folder = file.query_file_type(gio::FileQueryInfoFlags::NONE, gio::Cancellable::NONE) == gio::FileType::Directory;
                if !is_folder {
                    pictures.push(file);
                    continue;
                }
                let Ok(list) = file.enumerate_children_future("standard::name", gio::FileQueryInfoFlags::NONE, glib::Priority::DEFAULT).await else { continue };
                let mut inside = Vec::new();
                while let Ok(infos) = list.next_files_future(64, glib::Priority::DEFAULT).await {
                    if infos.is_empty() {
                        break;
                    }
                    inside.extend(infos.into_iter().map(|i| i.name()).filter(|n| n.extension().is_some_and(|x| x.eq_ignore_ascii_case("svg"))));
                }
                inside.sort();
                pictures.extend(inside.into_iter().map(|n| file.child(n)));
            }
            pictures.sort_by_key(|f| f.basename());
            if pictures.is_empty() {
                return this.explain(tr("No Pictures Found"), tr("Choose SVG files, or a folder that holds them")).await;
            }
            let mut svgs = Vec::new();
            for file in &pictures {
                match file.load_contents_future().await {
                    Ok((bytes, _)) => svgs.push(bytes.to_vec()),
                    Err(error) => {
                        let name = file.basename().map(|n| n.display().to_string()).unwrap_or_default();
                        return this.explain(&trf("Couldn’t Read “{0}”", &[&name]), error.message()).await;
                    }
                }
            }
            let (name, title, in_pack, usual) = {
                let e = item.entry();
                (e.name.clone(), e.title.clone(), e.in_pack, e.usual_aliases.clone())
            };
            let frames = svgs.len();
            let result = {
                let mut pack = this.imp().pack.borrow_mut();
                let Some(pack) = &mut *pack else { return };
                pack.cursor_from_svgs(&name, svgs, None).and_then(|drawing| pack.set_cursor(&name, &drawing)).and_then(|()| {
                    // A new usual cursor gets the other names apps ask for it by.
                    usual.iter().filter(|_| !in_pack).try_for_each(|other| pack.add_cursor_name(&name, other))
                })
            };
            match result {
                Ok(()) => {
                    this.rebuild();
                    if !in_pack {
                        this.reveal_cursor(&name);
                    }
                    this.say_with_undo(&match (in_pack, frames) {
                        (true, 1) => trf("{0} replaced", &[&title]),
                        (false, 1) => trf("{0} added", &[&title]),
                        (true, n) => trn("{0} replaced with {1} frame", "{0} replaced with {1} frames", n as u64, &[&title, &n]),
                        (false, n) => trn("{0} added with {1} frame", "{0} added with {1} frames", n as u64, &[&title, &n]),
                    });
                }
                Err(error) => this.explain(tr("Couldn’t Use the Pictures"), &sentence(&error)).await,
            }
        });
    }

    /// Goes to the pack's cursors and selects one.
    fn reveal_cursor(&self, name: &str) {
        let imp = self.imp();
        let wanted = Section::Cursors;
        if imp.section.get() != Some(wanted) {
            let row = imp.section_rows.borrow().iter().find(|s| s.section == wanted).map(|s| s.row.clone());
            imp.sections.select_row(row.as_ref());
        }
        let Some(selection) = imp.cursor_selection.borrow().clone() else { return };
        let at =
            (0..selection.n_items()).find(|i| selection.item(*i).and_downcast::<CursorItem>().is_some_and(|c| c.entry().name == name && c.entry().in_pack));
        if let Some(at) = at {
            imp.cursor_grid.scroll_to(at, gtk::ListScrollFlags::SELECT | gtk::ListScrollFlags::FOCUS, None);
        }
    }

    fn edit_cursor(&self) {
        let Some(item) = self.selected_cursor() else { return };
        let (name, title, drawing) = (item.entry().name.clone(), item.entry().title.clone(), item.entry().drawing.clone());
        let Some(svg) = drawing.and_then(|d| match d.frames.as_slice() {
            [(pictogram_core::CursorPicture::Svg(svg), _)] => Some(svg.to_vec()),
            _ => None,
        }) else {
            return;
        };
        let this = self.clone();
        glib::spawn_future_local(async move {
            let Some(editor) = editing::opener() else {
                return this.explain(tr("No SVG Editor Found"), tr("Install an app that edits SVG files, such as Inkscape")).await;
            };
            // The working copies of cursors go in a folder of their own.
            let id = IconId::new("cursors", format!("{name}.svg"));
            let window = this.downgrade();
            let (taken, shown) = (name.clone(), title.clone());
            let started = this.imp().editing.start(&id, Side::Light, &svg, move |svg| {
                if let Some(window) = window.upgrade() {
                    window.take_cursor_edit(&taken, &shown, svg);
                }
            });
            let opened = match started {
                Ok(file) => editor.open(&file, &this).await,
                Err(error) => Err(error),
            };
            match opened {
                Ok(()) => this.say(&trf("Changes to {0} appear here when they are saved in {1}", &[&title, &editor.name()])),
                Err(error) => this.explain(&trf("Couldn’t Open {0}", &[&editor.name()]), error.message()).await,
            }
        });
    }

    fn take_cursor_edit(&self, name: &str, title: &str, svg: Vec<u8>) {
        let result = match &mut *self.imp().pack.borrow_mut() {
            Some(pack) => pack.cursor_drawing(name).and_then(|mut drawing| {
                // The same hotspot and size, unless the canvas changed.
                let fresh = pack.cursor_from_svgs(name, vec![svg], None)?;
                if fresh.canvas() != drawing.canvas() {
                    drawing = fresh;
                } else {
                    drawing.frames = fresh.frames;
                }
                pack.set_cursor(name, &drawing)
            }),
            None => return,
        };
        match result {
            Ok(()) => {
                self.rebuild();
                self.say_with_undo(&trf("{0} updated", &[&title]));
            }
            Err(error) => self.say(&trf("{0} wasn’t updated: {1}", &[&title, &error])),
        }
    }

    fn ask_for_cursor_name(&self) {
        let Some(item) = self.selected_cursor().filter(|i| i.entry().in_pack) else { return };
        let (name, title) = (item.entry().name.clone(), item.entry().title.clone());
        let dialog = adw::AlertDialog::new(Some(tr("Add Name")), Some(&trf("Apps that ask for this cursor name will show {0}", &[&title])));
        dialog.add_responses(&[("cancel", tr("Cancel")), ("add", tr("Add"))]);
        dialog.set_response_appearance("add", adw::ResponseAppearance::Suggested);
        dialog.set_response_enabled("add", false);
        dialog.set_default_response(Some("add"));
        dialog.set_close_response("cancel");
        let entry = adw::EntryRow::builder().title(tr("Cursor name")).activates_default(true).build();
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
        list.append(&entry);
        dialog.set_extra_child(Some(&list));
        let answers = dialog.downgrade();
        entry.connect_changed(move |entry| {
            if let Some(dialog) = answers.upgrade() {
                dialog.set_response_enabled("add", !entry.text().trim().is_empty());
            }
        });
        let this = self.clone();
        glib::spawn_future_local(async move {
            if dialog.choose_future(Some(&this)).await == "add" {
                let new = entry.text().trim().to_owned();
                this.change(|pack| pack.add_cursor_name(&name, &new), &trf("{0} shows {1} now", &[&new, &title]), None);
            }
        });
    }

    // ---- Editing

    fn selected(&self) -> Option<IconItem> {
        self.imp().selection.borrow().as_ref()?.selected_item().and_downcast()
    }

    fn choose_picture(&self, side: Side) {
        if self.selected().is_none() {
            return;
        }
        let this = self.clone();
        glib::spawn_future_local(async move {
            let filter = gtk::FileFilter::new();
            filter.set_name(Some(tr("SVG Images")));
            filter.add_mime_type("image/svg+xml");
            let filters = gio::ListStore::new::<gtk::FileFilter>();
            filters.append(&filter);
            let title = if side == Side::Dark { tr("Choose Dark Icon") } else { tr("Choose Icon") };
            let dialog = gtk::FileDialog::builder().title(title).modal(true).filters(&filters).build();
            if let Ok(file) = dialog.open_future(Some(&this)).await {
                this.use_picture(side, file);
            }
        });
    }

    fn use_picture(&self, side: Side, file: gio::File) {
        let Some(item) = self.selected() else { return };
        let this = self.clone();
        glib::spawn_future_local(async move {
            let name = file.basename().map(|n| n.display().to_string()).unwrap_or_default();
            let bytes = match file.load_contents_future().await {
                Ok((bytes, _)) => bytes,
                Err(error) => return this.explain(&trf("Couldn’t Read “{0}”", &[&name]), error.message()).await,
            };
            let (id, title, in_pack) = {
                let entry = item.entry();
                (entry.id.clone(), entry.title.clone(), entry.in_pack())
            };
            let result = {
                let mut pack = this.imp().pack.borrow_mut();
                let Some(pack) = &mut *pack else { return };
                if in_pack {
                    pack.replace(&id, side, &bytes).map(|report| {
                        let mut text = match report.names.len() {
                            1 => trf("{0} replaced", &[&title]),
                            n => trn("{0} replaced for {1} name", "{0} replaced for {1} names", n as u64, &[&title, &n]),
                        };
                        text.push_str(accent_note(&report));
                        text
                    })
                } else {
                    pack.add_icon(&id, &bytes, None).map(|()| trf("{0} added", &[&title]))
                }
            };
            match result {
                Ok(text) => {
                    this.rebuild();
                    this.say_with_undo(&text);
                }
                Err(error) => this.explain(&trf("Couldn’t Use “{0}”", &[&name]), &sentence(&error)).await,
            }
        });
    }

    /// Opens a working copy in the SVG editor and takes in what it saves.
    fn edit(&self, side: Side) {
        let Some(item) = self.selected() else { return };
        let this = self.clone();
        glib::spawn_future_local(async move {
            let (id, title, missing) = {
                let entry = item.entry();
                (entry.id.clone(), entry.title.clone(), entry.dark == DarkSide::Missing)
            };
            let Some(editor) = editing::opener() else {
                return this.explain(tr("No SVG Editor Found"), tr("Install an app that edits SVG files, such as Inkscape")).await;
            };
            let picture = {
                let pack = this.imp().pack.borrow();
                let Some(pack) = &*pack else { return };
                // A missing dark version starts as a copy of the light one.
                let from_dark = side == Side::Dark && !missing;
                let view = if from_dark { pack.dark_view() } else { pack.light_view() };
                pack.source(&id, &view).map(|source| match source {
                    pictogram_core::Source::Memory(bytes) => Ok(bytes.to_vec()),
                    pictogram_core::Source::Disk(path) => std::fs::read(path),
                })
            };
            let picture = match picture {
                Some(Ok(picture)) => picture,
                Some(Err(error)) => return this.explain(&trf("Couldn’t Read “{0}”", &[&title]), &error.to_string()).await,
                None => return,
            };
            let window = this.downgrade();
            let (taken, name) = (id.clone(), title.clone());
            let started = this.imp().editing.start(&id, side, &picture, move |svg| {
                if let Some(window) = window.upgrade() {
                    window.take_edit(&taken, &name, side, &svg);
                }
            });
            let opened = match started {
                Ok(file) => editor.open(&file, &this).await,
                Err(error) => Err(error),
            };
            match opened {
                Ok(()) => this.say(&trf("Changes to {0} appear here when they are saved in {1}", &[&title, &editor.name()])),
                Err(error) => this.explain(&trf("Couldn’t Open {0}", &[&editor.name()]), error.message()).await,
            }
        });
    }

    fn take_edit(&self, id: &IconId, title: &str, side: Side, svg: &[u8]) {
        let result = match &mut *self.imp().pack.borrow_mut() {
            Some(pack) => pack.replace(id, side, svg),
            None => return,
        };
        match result {
            Ok(report) => {
                self.rebuild();
                let mut text = if side == Side::Dark { trf("{0} dark version updated", &[&title]) } else { trf("{0} updated", &[&title]) };
                text.push_str(accent_note(&report));
                self.say_with_undo(&text);
            }
            // The editor is in front, so a dialog here would only be in the way.
            Err(error) => self.say(&trf("{0} wasn’t updated: {1}", &[&title, &error])),
        }
    }

    /// Makes one change to the pack, then selects `show` if given.
    fn change(&self, run: impl FnOnce(&mut Pack) -> pictogram_core::Result<()>, done: &str, show: Option<IconId>) {
        let result = match &mut *self.imp().pack.borrow_mut() {
            Some(pack) => run(pack),
            None => return,
        };
        match result {
            Ok(()) => {
                self.rebuild();
                if let Some(id) = show {
                    self.select(&id);
                }
                self.say_with_undo(done);
            }
            Err(error) => {
                let (this, text) = (self.clone(), sentence(&error));
                glib::spawn_future_local(async move { this.explain(tr("Couldn’t Make Change"), &text).await });
            }
        }
    }

    fn select(&self, id: &IconId) {
        let imp = self.imp();
        let Some(selection) = imp.selection.borrow().clone() else { return };
        let at = (0..selection.n_items()).find(|i| selection.item(*i).and_downcast::<IconItem>().is_some_and(|item| item.entry().id == *id));
        if let Some(at) = at {
            imp.grid.scroll_to(at, gtk::ListScrollFlags::SELECT | gtk::ListScrollFlags::FOCUS, None);
        }
    }

    fn choose_accent(&self) {
        let Some(item) = self.selected().filter(|i| i.entry().can_follow_accent) else { return };
        let (id, title, category) = (item.entry().id.clone(), item.entry().title.clone(), item.entry().category);
        let subject = {
            let pack = self.imp().pack.borrow();
            let Some(pack) = &*pack else { return };
            let is_app = category == Category::Apps;
            let sources = pack
                .accent_source(&id, Side::Light)
                .and_then(|light| Ok((light, if pack.can_be_dark(&id.dir) { pack.accent_source(&id, Side::Dark)? } else { None })));
            sources.map(|(light, dark)| {
                light.map(|light| Subject {
                    name: id.name().to_owned(),
                    title: title.clone(),
                    is_app,
                    can_be_off: is_app,
                    // Folders are the same in both themes.
                    dark: if is_app { dark } else { Some(light.clone()) },
                    light,
                    accents: pack.layout().accents.clone(),
                    rule: pack.accent_rule(&id).unwrap_or(AccentRule::Off),
                })
            })
        };
        let this = self.clone();
        match subject {
            Ok(Some(subject)) => recolor_dialog::show(self, subject, move |rule| {
                this.change(|pack| pack.set_accent_rule(&id, rule), &trf("Accent of {0} changed", &[&title]), None);
            }),
            Ok(None) => self.say(tr("Only SVG icons can follow the accent")),
            Err(error) => {
                let text = sentence(&error);
                glib::spawn_future_local(async move { this.explain(tr("Couldn’t Read Icon"), &text).await });
            }
        }
    }

    fn export(&self) {
        // A copy, so that the pack stays free while the export runs.
        let Some(pack) = self.imp().pack.borrow().clone() else { return };
        let this = self.downgrade();
        export_dialog::show(self, pack, move |text| {
            if let Some(this) = this.upgrade() {
                this.say(text);
            }
        });
    }

    /// Builds an icon from a background and a logo: `item`, or a new one.
    fn build(&self, item: Option<IconItem>) {
        let known = item.map(|i| (i.entry().id.clone(), i.entry().title.clone()));
        let subject = {
            let pack = self.imp().pack.borrow();
            let Some(pack) = &*pack else { return };
            let Some(home) = catalog::home_for_apps(pack) else { return self.say(tr("This pack has no folder for app icons")) };
            let dir = known.as_ref().map_or(home.as_str(), |(id, _)| id.dir.as_str());
            let recipe = known.as_ref().and_then(|(id, _)| pack.recipe(id));
            // Installed apps come first, so these are icons the user knows.
            let others = self.items().filter_map(|i| {
                let e = i.entry();
                let same = known.as_ref().is_some_and(|(id, _)| *id == e.id);
                let light = e.light.clone().filter(|_| e.category == Category::Apps && !same)?;
                match &e.dark {
                    DarkSide::Own(dark) => Some((light, dark.clone())),
                    DarkSide::Shared => Some((light.clone(), light)),
                    DarkSide::Missing => None,
                }
            });
            build_dialog::Subject {
                title: known.as_ref().map(|(_, title)| title.clone()),
                edited_since: known.as_ref().is_some_and(|(id, _)| pack.changed_since_built(id)),
                composer: pack.composer(),
                can_be_dark: pack.can_be_dark(dir),
                others: others.take(9).collect(),
                recipe,
                library: Some(pictogram_core::Library::new(glib::user_data_dir().join("pictogram/backgrounds"))),
            }
        };
        let this = self.clone();
        build_dialog::show(self, subject, move |built| {
            let result = {
                let mut pack = this.imp().pack.borrow_mut();
                let Some(pack) = &mut *pack else { return Ok(()) };
                let id = match (&known, &built.name) {
                    (Some((id, _)), _) => id.clone(),
                    (None, name) => {
                        let home = catalog::home_for_apps(pack).unwrap_or_default();
                        let id = IconId::new(home, format!("{}.svg", name.as_deref().unwrap_or_default()));
                        // Only the side pane builds over an icon, where it can be seen.
                        if pack.light_view().contains(&id) {
                            return Err(sentence(&pictogram_core::Error::AlreadyExists(id)));
                        }
                        id
                    }
                };
                pack.build_with(&id, &built.recipe, &built.logo, &built.library).map(|()| id)
            };
            let id = result.map_err(|e| sentence(&e))?;
            this.rebuild();
            this.reveal(&id);
            let title = known.as_ref().map_or_else(|| id.name().to_owned(), |(_, title)| title.clone());
            this.say_with_undo(&trf("{0} built", &[&title]));
            Ok(())
        });
    }

    /// Opens the dialog for choosing which shapes take the desktop's colors.
    fn color_roles(&self) {
        let Some(item) = self.selected().filter(|i| can_have_roles(&i.entry())) else { return };
        let (id, title, has_dark) = {
            let e = item.entry();
            (e.id.clone(), e.title.clone(), matches!(e.dark, DarkSide::Own(_)))
        };
        let window = self.downgrade();
        let read = id.clone();
        let load = Box::new(move |side| {
            let window = window.upgrade().ok_or_else(String::new)?;
            let pack = window.imp().pack.borrow();
            let pack = pack.as_ref().ok_or_else(String::new)?;
            pack.read_drawing(&read, side).map(|b| b.to_vec()).map_err(|e| sentence(&e))
        });
        let window = self.downgrade();
        let shown = title.clone();
        let mark = Box::new(move |side, shapes: &[usize], role: Option<pictogram_core::ColorRole>, shading| {
            let Some(window) = window.upgrade() else { return Ok(()) };
            let result = window.imp().pack.borrow_mut().as_mut().map(|p| p.mark_shapes(&id, side, shapes, role, shading));
            match result {
                Some(Ok(_)) => {
                    window.rebuild();
                    window.say_with_undo(&match role {
                        Some(r) => trf("A shape of {0} takes the {1} color", &[&shown, &r.title()]),
                        None => trf("A shape of {0} takes its own color", &[&shown]),
                    });
                    Ok(())
                }
                Some(Err(error)) => Err(sentence(&error)),
                None => Ok(()),
            }
        });
        let window = self.downgrade();
        let from = title.clone();
        let batch = Box::new(move |side, bytes: Vec<u8>, shape: &pictogram_core::SchemeShape, keep: bool| {
            if let Some(window) = window.upgrade() {
                window.mark_in_others(&from, side, &bytes, shape, keep);
            }
        });
        let subject = crate::roles_dialog::Subject { title, has_dark, accent: catalog::preview_accent(), load, mark, batch };
        let state = crate::roles_dialog::show(self, subject);
        self.imp().roles.replace(Some(state));
    }

    /// Opens the dialog that gives the same shape, or its color, a role in
    /// many icons.
    fn mark_in_others(&self, title: &str, side: Side, bytes: &[u8], shape: &pictogram_core::SchemeShape, keep_shading: bool) {
        use pictogram_core::scheme::Matcher;
        let imp = self.imp();
        let markable: Vec<Entry> = self.items().map(|i| i.entry().clone()).filter(can_have_roles).collect();
        let ids = |keep: &dyn Fn(&Entry) -> bool| markable.iter().filter(|e| keep(e)).map(|e| e.id.clone()).collect::<Vec<_>>();
        let mut scopes: Vec<(String, Vec<IconId>)> = Vec::new();
        if let Some(section) = imp.section.get().filter(|s| !s.is_cursors()) {
            scopes.push((trf("Icons in {0}", &[&section.title()]), ids(&|e| section.holds(e))));
        }
        scopes.push((tr("App icons").to_owned(), ids(&|e| e.category == Category::Apps)));
        scopes.push((tr("Every icon").to_owned(), ids(&|_| true)));
        // The same icons twice under two names helps nobody.
        let mut seen = Vec::new();
        scopes.retain(|(_, ids)| !ids.is_empty() && !seen.contains(ids) && (seen.push(ids.clone()), true).1);
        let plain = [&shape.fill, &shape.stroke].into_iter().flatten().find(|p| !p.eq_ignore_ascii_case("currentColor") && !p.starts_with("url("));
        let window = self.downgrade();
        let pack = Box::new(move || window.upgrade().and_then(|w| w.imp().pack.borrow().clone()));
        let window = self.downgrade();
        let mark = Box::new(move |marks: Vec<(IconId, Side, Vec<usize>)>, role: Option<pictogram_core::ColorRole>, shading| {
            let Some(window) = window.upgrade() else { return Ok(0) };
            let result = window.imp().pack.borrow_mut().as_mut().map(|p| p.mark_many(&marks, role, shading));
            match result {
                Some(Ok(icons)) => {
                    window.rebuild();
                    window.say_with_undo(&match role {
                        Some(r) => trn(
                            "Shapes in {0} icon take the {1} color",
                            "Shapes in {0} icons take the {1} color",
                            icons as u64,
                            &[&pictogram_core::group_digits(icons), &r.title()],
                        ),
                        None => trn(
                            "Shapes in {0} icon take their own color",
                            "Shapes in {0} icons take their own color",
                            icons as u64,
                            &[&pictogram_core::group_digits(icons)],
                        ),
                    });
                    Ok(icons)
                }
                Some(Err(error)) => Err(sentence(&error)),
                None => Ok(0),
            }
        });
        let subject = crate::batch_dialog::Subject {
            title: title.to_owned(),
            side,
            shape: Matcher::same_shape(bytes, shape.index).ok().flatten(),
            place: Matcher::same_place(bytes, shape.index).ok().flatten(),
            color: plain.cloned(),
            role: shape.role,
            shading: shape.fill.as_deref().is_some_and(|f| f.trim_start().starts_with("url(")).then_some(keep_shading),
            accent: catalog::preview_accent(),
            scopes,
            pack,
            mark,
        };
        crate::batch_dialog::show(self, subject);
    }

    /// Selects an icon, going to its section if the current one doesn't show it.
    fn reveal(&self, id: &IconId) {
        let imp = self.imp();
        let Some(item) = self.items().find(|i| i.entry().id == *id) else { return };
        let shown = imp.section.get().is_some_and(|s| s.holds(&item.entry())) && item.entry().matches(&imp.query.borrow());
        if !shown {
            imp.search.set_text("");
            imp.query.replace(String::new());
            let wanted = Section::Category(item.entry().category);
            let row = imp.section_rows.borrow().iter().find(|s| s.section == wanted).map(|s| s.row.clone());
            imp.sections.select_row(row.as_ref());
            self.refilter();
        }
        self.select(id);
    }

    fn ask_for_name(&self) {
        let Some(item) = self.selected().filter(|i| i.entry().in_pack()) else { return };
        let (id, title) = (item.entry().id.clone(), item.entry().title.clone());
        let dialog = adw::AlertDialog::new(Some(tr("Add Name")), Some(&trf("Apps that ask for this name will show the {0} icon", &[&title])));
        dialog.add_responses(&[("cancel", tr("Cancel")), ("add", tr("Add"))]);
        dialog.set_response_appearance("add", adw::ResponseAppearance::Suggested);
        dialog.set_response_enabled("add", false);
        dialog.set_default_response(Some("add"));
        dialog.set_close_response("cancel");

        let entry = adw::EntryRow::builder().title(tr("Icon name")).activates_default(true).build();
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
        list.append(&entry);
        let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(18).build();
        content.append(&list);

        // Apps the pack doesn't cover are the likeliest reason to be here.
        let missing: Vec<_> = if item.entry().category == Category::Apps {
            self.items().filter(|i| !i.entry().in_pack()).map(|i| (i.entry().title.clone(), i.entry().id.name().to_owned())).collect()
        } else {
            Vec::new()
        };
        if !missing.is_empty() {
            let apps = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
            for (app, name) in missing {
                let row = adw::ActionRow::builder().title(glib::markup_escape_text(&app)).subtitle(glib::markup_escape_text(&name)).activatable(true).build();
                let entry = entry.clone();
                row.connect_activated(move |_| {
                    entry.set_text(&name);
                    entry.grab_focus();
                });
                apps.append(&row);
            }
            let group = adw::PreferencesGroup::builder().title(tr("Apps Without Icons")).build();
            group.add(&apps);
            let scroller = gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::Never)
                .propagate_natural_height(true)
                .max_content_height(240)
                .child(&group)
                .build();
            content.append(&scroller);
        }
        dialog.set_extra_child(Some(&content));
        let answers = dialog.downgrade();
        entry.connect_changed(move |entry| {
            if let Some(dialog) = answers.upgrade() {
                dialog.set_response_enabled("add", !entry.text().trim().is_empty());
            }
        });

        let this = self.clone();
        glib::spawn_future_local(async move {
            if dialog.choose_future(Some(&this)).await == "add" {
                let text = entry.text();
                // People paste file names too.
                let name = text.trim().trim_end_matches(".svg").to_owned();
                this.change(|pack| pack.add_name(&id, &name).map(drop), &trf("{0} shows {1} now", &[&name, &title]), None);
            }
        });
    }

    fn step(&self, run: fn(&mut Pack) -> pictogram_core::Result<Option<String>>, done: &'static str) {
        let result = self.imp().pack.borrow_mut().as_mut().map(run);
        match result {
            Some(Ok(Some(label))) => {
                self.rebuild();
                self.say(&trf(done, &[&label]));
            }
            Some(Err(error)) => {
                let (this, text) = (self.clone(), sentence(&error));
                glib::spawn_future_local(async move { this.explain(tr("Couldn’t Make Change"), &text).await });
            }
            _ => {}
        }
    }

    /// Whether everything is on disk now.
    fn save(&self) -> bool {
        let result = match &mut *self.imp().pack.borrow_mut() {
            Some(pack) => pack.save(),
            None => return true,
        };
        // Files changed under names that were drawn before.
        Renderer::shared().clear();
        self.rebuild();
        match result {
            Ok(report) => {
                match report.written.len() + report.removed.len() {
                    0 => {}
                    n => self.say(&trn("{0} file saved", "{0} files saved", n as u64, &[&n])),
                }
                true
            }
            Err(error) => {
                let (this, text) = (self.clone(), sentence(&error));
                glib::spawn_future_local(async move { this.explain(tr("Couldn’t Save Changes"), &text).await });
                false
            }
        }
    }

    /// Offers to save unsaved changes. `false` means to stay.
    async fn settle_changes(&self) -> bool {
        if !self.imp().pack.borrow().as_ref().is_some_and(Pack::is_changed) {
            return true;
        }
        let dialog = adw::AlertDialog::new(Some(tr("Save Changes?")), Some(tr("Unsaved changes to the pack will be permanently lost")));
        dialog.add_responses(&[("cancel", tr("Cancel")), ("discard", tr("Discard")), ("save", tr("Save"))]);
        dialog.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
        dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("save"));
        dialog.set_close_response("cancel");
        match dialog.choose_future(Some(self)).await.as_str() {
            "save" => self.save(),
            "discard" => true,
            _ => false,
        }
    }

    fn update_actions(&self) {
        let imp = self.imp();
        let pack = imp.pack.borrow();
        let set = |name: &str, on: bool| {
            if let Some(action) = self.lookup_action(name).and_downcast::<gio::SimpleAction>() {
                action.set_enabled(on);
            }
        };
        let (undo, redo) = (pack.as_ref().and_then(|p| p.undo_label()), pack.as_ref().and_then(|p| p.redo_label()));
        set("undo", undo.is_some());
        set("redo", redo.is_some());
        imp.undo_button.set_tooltip_text(Some(&undo.map_or(tr("Undo").to_owned(), |l| trf("Undo “{0}”", &[&l]))));
        imp.redo_button.set_tooltip_text(Some(&redo.map_or(tr("Redo").to_owned(), |l| trf("Redo “{0}”", &[&l]))));
        set("save", pack.as_ref().is_some_and(Pack::is_changed));
        let follows = pack.as_ref().is_some_and(Pack::follows_color_scheme);
        set("follows-color-scheme", pack.is_some());
        if let Some(action) = self.lookup_action("follows-color-scheme").and_downcast::<gio::SimpleAction>() {
            action.set_state(&follows.to_variant());
        }
        imp.accent_button.set_visible(follows && !self.in_cursors());
        for name in ["reload", "close-pack", "search", "new-icon", "export"] {
            set(name, pack.is_some());
        }
        if self.in_cursors() {
            let cursor = self.selected_cursor();
            set("replace", pack.is_some() && cursor.is_some());
            let in_pack = cursor.as_ref().is_some_and(|i| i.entry().in_pack);
            let editable = cursor.as_ref().is_some_and(|i| i.entry().has_svg && !i.entry().animated());
            set("edit", pack.is_some() && editable);
            set("add-name", pack.is_some() && in_pack);
            set("accent", false);
            set("build", false);
            return;
        }
        let selected = self.selected();
        set("replace", pack.is_some() && selected.is_some());
        set("accent", selected.as_ref().is_some_and(|i| i.entry().can_follow_accent));
        set("build", pack.is_some() && selected.as_ref().is_some_and(|i| i.entry().category == Category::Apps && i.entry().id.file.ends_with(".svg")));
        let in_pack = selected.is_some_and(|i| i.entry().in_pack());
        set("edit", pack.is_some() && in_pack);
        set("add-name", pack.is_some() && in_pack);
        set("color-roles", pack.is_some() && self.selected().is_some_and(|i| can_have_roles(&i.entry())));
    }

    // ---- Telling

    fn say(&self, text: &str) {
        self.toast(adw::Toast::new(&glib::markup_escape_text(text)));
    }

    fn say_with_undo(&self, text: &str) {
        let toast = adw::Toast::new(&glib::markup_escape_text(text));
        toast.set_button_label(Some(tr("_Undo")));
        toast.set_action_name(Some("win.undo"));
        self.toast(toast);
    }

    /// Only the newest message stays, so an old Undo button never undoes
    /// something else.
    fn toast(&self, toast: adw::Toast) {
        if let Some(old) = self.imp().toast.replace(Some(toast.clone())) {
            old.dismiss();
        }
        self.imp().toasts.add_toast(toast);
    }

    async fn explain(&self, heading: &str, body: &str) {
        let dialog = adw::AlertDialog::new(Some(heading), Some(body));
        dialog.add_response("close", tr("Close"));
        dialog.choose_future(Some(self)).await;
    }
}

/// Only SVG drawings in the pack can be marked; symbolic icons are recolored
/// their own way.
fn can_have_roles(entry: &Entry) -> bool {
    entry.in_pack() && entry.category != Category::Symbolic && entry.id.file.to_ascii_lowercase().ends_with(".svg")
}

/// What to add when an icon's accent versions need a look.
fn accent_note(report: &ReplaceReport) -> &'static str {
    if report.accent_unmatched {
        tr(". None of its colors follow the accent")
    } else if !report.outdated_accents.is_empty() {
        tr(". Some accent versions still show the old icon")
    } else {
        ""
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// Error messages start in lower case; dialogs don't.
fn sentence(error: &pictogram_core::Error) -> String {
    let text = error.to_string();
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().collect::<String>() + chars.as_str())
}
