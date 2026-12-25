//! The pane beside the grid: the selected icon, large, with its names.

use pictogram_core::{tr, trf, trn};
use std::cell::{Cell, RefCell};

use adw::{prelude::*, subclass::prelude::*};
use gtk::{gdk, gio, glib, pango};
use pictogram_core::{IconId, Side, Source};

use crate::{
    catalog::{picture, DarkSide, IconItem, InstalledApps},
    editing,
    icon_image::IconImage,
};

const FEW_NAMES: usize = 6;

mod imp {
    use super::*;
    use std::sync::OnceLock;

    pub struct Details {
        pub pages: gtk::Stack,
        pub halves: gtk::Box,
        pub light: gtk::Overlay,
        pub dark: gtk::Overlay,
        pub light_image: IconImage,
        pub dark_image: IconImage,
        pub current: gtk::Image,
        pub no_dark: gtk::Label,
        pub title: gtk::Label,
        pub file: gtk::Label,
        pub replace_light: gtk::Button,
        pub replace_dark: gtk::Button,
        pub edit_light: gtk::Button,
        pub edit_dark: gtk::Button,
        pub dark_buttons: gtk::Box,
        pub editor: gtk::MenuButton,
        pub hint: gtk::Label,
        pub build: adw::ActionRow,
        pub roles: adw::ActionRow,
        pub accent: adw::ActionRow,
        pub accent_list: gtk::ListBox,
        pub names: adw::PreferencesGroup,
        pub name_list: gtk::ListBox,
        pub scheme: adw::PreferencesGroup,
        pub scheme_list: gtk::ListBox,
        pub count: gtk::Label,
        pub item: RefCell<Option<(IconItem, glib::SignalHandlerId)>>,
        pub apps: RefCell<InstalledApps>,
        pub expanded: Cell<bool>,
    }

    impl Default for Details {
        fn default() -> Self {
            let side = |class: &str| gtk::Overlay::builder().height_request(140).css_classes([class]).build();
            let wrapped = || gtk::Label::builder().wrap(true).justify(gtk::Justification::Center);
            Self {
                pages: gtk::Stack::new(),
                halves: gtk::Box::builder().homogeneous(true).css_classes(["preview"]).build(),
                light: side("light-side"),
                dark: side("dark-side"),
                light_image: IconImage::new(96),
                dark_image: IconImage::new(96),
                current: gtk::Image::builder().pixel_size(80).css_classes(["not-in-pack"]).build(),
                no_dark: gtk::Label::builder().label(tr("No dark version")).css_classes(["caption"]).build(),
                title: wrapped().wrap_mode(pango::WrapMode::WordChar).css_classes(["title-3"]).build(),
                file: wrapped().wrap_mode(pango::WrapMode::Char).selectable(true).css_classes(["caption", "monospace", "dim-label"]).build(),
                replace_light: gtk::Button::new(),
                replace_dark: gtk::Button::new(),
                edit_light: gtk::Button::new(),
                edit_dark: gtk::Button::new(),
                dark_buttons: gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build(),
                editor: gtk::MenuButton::builder().halign(gtk::Align::Center).css_classes(["flat", "caption-button"]).build(),
                hint: wrapped().css_classes(["caption", "dim-label"]).build(),
                build: adw::ActionRow::builder().title(tr("Build From a Logo")).activatable(true).action_name("win.build").build(),
                roles: adw::ActionRow::builder().title(tr("Color Roles")).activatable(true).action_name("win.color-roles").build(),
                accent: adw::ActionRow::builder().title(tr("Accent Color")).activatable(true).action_name("win.accent").build(),
                accent_list: gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build(),
                names: adw::PreferencesGroup::builder().title(tr("Names")).build(),
                scheme: adw::PreferencesGroup::builder().title(tr("Color Scheme")).build(),
                scheme_list: gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build(),
                name_list: gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build(),
                count: gtk::Label::builder().css_classes(["dim-label", "numeric"]).build(),
                item: RefCell::default(),
                apps: RefCell::default(),
                expanded: Cell::new(false),
            }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Details {
        const NAME: &'static str = "PictogramDetails";
        type Type = super::Details;
        type ParentType = adw::Bin;
    }

    impl ObjectImpl for Details {
        fn signals() -> &'static [glib::subclass::Signal] {
            static SIGNALS: OnceLock<Vec<glib::subclass::Signal>> = OnceLock::new();
            SIGNALS.get_or_init(|| {
                vec![
                    // Whether it is the dark side.
                    glib::subclass::Signal::builder("choose").param_types([bool::static_type()]).build(),
                    glib::subclass::Signal::builder("edit").param_types([bool::static_type()]).build(),
                    glib::subclass::Signal::builder("dropped").param_types([bool::static_type(), gio::File::static_type()]).build(),
                ]
            })
        }

        fn constructed(&self) {
            self.parent_constructed();
            self.obj().build();
        }
    }

    impl WidgetImpl for Details {}
    impl BinImpl for Details {}
}

glib::wrapper! {
    pub struct Details(ObjectSubclass<imp::Details>) @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Details {
    fn build(&self) {
        let imp = self.imp();
        imp.light.set_child(Some(&imp.light_image));
        imp.light.add_overlay(&imp.current);
        imp.dark.set_child(Some(&imp.dark_image));
        imp.dark.add_overlay(&imp.no_dark);
        imp.halves.append(&imp.light);
        imp.halves.append(&imp.dark);

        for (dark, widget) in [(false, &imp.light), (true, &imp.dark)] {
            let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
            let this = self.downgrade();
            drop.connect_drop(move |_, value, _, _| {
                let file = value.get::<gdk::FileList>().ok().and_then(|l| l.files().into_iter().next());
                match (this.upgrade(), file) {
                    (Some(this), Some(file)) => {
                        this.emit_by_name::<()>("dropped", &[&this.wants_dark(dark), &file]);
                        true
                    }
                    _ => false,
                }
            });
            widget.add_controller(drop);
        }
        for (signal, dark, button) in
            [("choose", false, &imp.replace_light), ("choose", true, &imp.replace_dark), ("edit", false, &imp.edit_light), ("edit", true, &imp.edit_dark)]
        {
            let this = self.downgrade();
            button.connect_clicked(move |_| {
                if let Some(this) = this.upgrade() {
                    this.emit_by_name::<()>(signal, &[&dark]);
                }
            });
        }

        let heading = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(3).build();
        heading.append(&imp.title);
        heading.append(&imp.file);
        let buttons = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
        // Each side's buttons stand under its half of the preview.
        let sides = gtk::Box::builder().homogeneous(true).spacing(6).build();
        let light_buttons = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
        light_buttons.append(&imp.replace_light);
        light_buttons.append(&imp.edit_light);
        imp.dark_buttons.append(&imp.replace_dark);
        imp.dark_buttons.append(&imp.edit_dark);
        sides.append(&light_buttons);
        sides.append(&imp.dark_buttons);
        buttons.append(&sides);
        buttons.append(&imp.editor);
        buttons.append(&imp.hint);
        self.update_editor();
        imp.build.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        imp.accent_list.append(&imp.build);
        imp.accent.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        imp.accent_list.append(&imp.accent);
        imp.roles.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        imp.accent_list.append(&imp.roles);
        imp.names.add(&imp.name_list);
        imp.scheme.add(&imp.scheme_list);
        let suffix = gtk::Box::builder().spacing(6).build();
        suffix.append(&imp.count);
        suffix.append(
            &gtk::Button::builder()
                .icon_name("list-add-symbolic")
                .tooltip_text(tr("Add Name"))
                .valign(gtk::Align::Center)
                .css_classes(["flat"])
                .action_name("win.add-name")
                .build(),
        );
        imp.names.set_header_suffix(Some(&suffix));
        let this = self.downgrade();
        imp.name_list.connect_row_activated(move |_, _| {
            // Only the “More” row can be activated.
            if let Some(this) = this.upgrade() {
                this.imp().expanded.set(true);
                this.update();
            }
        });

        let page =
            gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(18).margin_top(18).margin_bottom(18).margin_start(18).margin_end(18).build();
        page.append(&imp.halves);
        page.append(&heading);
        page.append(&buttons);
        page.append(&imp.accent_list);
        page.append(&imp.scheme);
        page.append(&imp.names);
        let scroller = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).child(&page).build();
        let nothing = gtk::Label::builder().label(tr("No Icon Selected")).css_classes(["dim-label"]).build();
        imp.pages.add_named(&nothing, Some("nothing"));
        imp.pages.add_named(&scroller, Some("icon"));
        self.set_child(Some(&imp.pages));
    }

    pub fn set_apps(&self, apps: InstalledApps) {
        self.imp().apps.replace(apps);
    }

    pub fn show(&self, item: Option<&IconItem>) {
        let imp = self.imp();
        if imp.item.borrow().as_ref().map(|(i, _)| i) == item {
            return;
        }
        if let Some((old, handler)) = imp.item.take() {
            old.disconnect(handler);
        }
        imp.expanded.set(false);
        if let Some(item) = item {
            let this = self.downgrade();
            let handler = item.connect_changed(move |_| {
                if let Some(this) = this.upgrade() {
                    this.update();
                }
            });
            imp.item.replace(Some((item.clone(), handler)));
        }
        self.update();
    }

    /// Icons without a dark side take a drop on either half as the one picture.
    fn wants_dark(&self, half: bool) -> bool {
        let item = self.imp().item.borrow();
        half && item.as_ref().is_some_and(|(i, _)| i.entry().dark != DarkSide::Shared)
    }

    /// Draws the icon again, as after the preview accent changed.
    pub fn refresh(&self) {
        self.update();
    }

    fn update(&self) {
        let imp = self.imp();
        let Some(item) = imp.item.borrow().as_ref().map(|(i, _)| i.clone()) else {
            imp.light_image.show(None);
            imp.dark_image.show(None);
            imp.pages.set_visible_child_name("nothing");
            return;
        };
        let entry = item.entry();
        imp.pages.set_visible_child_name("icon");
        imp.light_image.show(picture(&entry, false));
        imp.dark_image.show(picture(&entry, true));
        imp.current.set_visible(!entry.in_pack());
        imp.current.set_icon_name((!entry.in_pack()).then(|| entry.id.name()));
        imp.no_dark.set_visible(entry.in_pack() && entry.dark == DarkSide::Missing);
        imp.title.set_label(&entry.title);
        imp.file.set_label(&if entry.in_pack() { entry.id.path() } else { tr("Not in this pack").to_owned() });

        let app = entry.category == crate::catalog::Category::Apps && entry.id.file.ends_with(".svg");
        let two = entry.in_pack() && entry.dark != DarkSide::Shared;
        let drawn = |dark| picture(&entry, dark).is_some_and(|(source, _)| is_svg(&source));
        imp.replace_light.set_label(if entry.in_pack() { tr("Replace…") } else { tr("Add Icon…") });
        imp.replace_light.set_tooltip_text(Some(match (entry.in_pack(), two) {
            (false, _) => tr("Choose an SVG for this icon"),
            (true, true) => tr("Choose another SVG for the light version"),
            (true, false) => tr("Choose another SVG"),
        }));
        imp.edit_light.set_label(tr("Edit"));
        imp.edit_light.set_visible(entry.in_pack());
        imp.edit_light.set_sensitive(drawn(false));
        imp.dark_buttons.set_visible(two);
        let missing = entry.dark == DarkSide::Missing;
        imp.replace_dark.set_label(if missing { tr("Add…") } else { tr("Replace…") });
        imp.replace_dark.set_tooltip_text(Some(if missing { tr("Choose an SVG for the dark version") } else { tr("Choose another SVG for the dark version") }));
        imp.edit_dark.set_label(if missing { tr("Start From Light") } else { tr("Edit") });
        imp.edit_dark.set_tooltip_text(missing.then(|| tr("Edit a copy of the light version as the dark one")));
        imp.edit_dark.set_sensitive(drawn(!missing));
        imp.editor.set_visible(entry.in_pack());
        imp.hint.set_label(&match entry.other_sizes.len() {
            _ if !entry.in_pack() && app => tr("This app uses its own icon now. Add an SVG, or drop one above").to_owned(),
            _ if !entry.in_pack() => tr("This comes from another theme now. Add an SVG, or drop one above").to_owned(),
            0 => tr("Or drop an SVG above").to_owned(),
            n => trn(
                "This pack has {0} more size of this icon. Replacing changes only this one",
                "This pack has {0} more sizes of this icon. Replacing changes only this one",
                n as u64,
                &[&n],
            ),
        });

        let can_mark = entry.in_pack() && entry.category != crate::catalog::Category::Symbolic && entry.id.file.to_ascii_lowercase().ends_with(".svg");
        imp.roles.set_visible(can_mark);
        imp.roles.set_subtitle(match &entry.scheme {
            Some(p) if p.is_empty() => tr("Takes the desktop’s colors"),
            Some(p) if p.iter().any(|(_, p)| *p != pictogram_core::SchemeProblem::NotMarked) => tr("Marked, with things to fix"),
            _ => tr("Choose shapes that take the desktop’s colors"),
        });
        imp.accent_list.set_visible(entry.can_follow_accent || app || can_mark);
        imp.accent.set_visible(entry.can_follow_accent);
        imp.build.set_visible(app);
        imp.build.set_subtitle(match (entry.built, entry.in_pack()) {
            (true, _) => tr("Change its background, logo or size"),
            (false, true) => tr("Start over with a background and a logo"),
            (false, false) => tr("Put a logo on a background"),
        });
        imp.accent.set_subtitle(if entry.follows_accent { tr("Changes with the accent") } else { tr("Same in every accent") });
        imp.scheme.set_visible(entry.in_pack() && entry.scheme.is_some());
        imp.scheme_list.remove_all();
        let problems = entry.scheme.clone().unwrap_or_default();
        if problems.is_empty() {
            let row = adw::ActionRow::builder().title(tr("Takes the desktop’s colors")).build();
            row.add_prefix(&gtk::Image::from_icon_name("object-select-symbolic"));
            imp.scheme_list.append(&row);
        }
        for (dark, problem) in problems {
            let (title, subtitle) = match &problem {
                pictogram_core::SchemeProblem::NotMarked => (tr("Not Marked"), problem.text()),
                pictogram_core::SchemeProblem::NoSheet => (tr("No Color Sheet"), problem.text()),
                pictogram_core::SchemeProblem::ExtraRules => (tr("Other Rules in the Color Sheet"), problem.text()),
                pictogram_core::SchemeProblem::MissingColor(_) => (tr("Missing Color"), problem.text()),
                pictogram_core::SchemeProblem::FixedColors(_) => (tr("Fixed Colors"), problem.text()),
            };
            let title = if dark { trf("Dark Version: {0}", &[&title]) } else { title.to_owned() };
            let row = adw::ActionRow::builder().title(title).subtitle(glib::markup_escape_text(&subtitle)).subtitle_lines(0).build();
            row.add_prefix(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
            imp.scheme_list.append(&row);
        }
        imp.names.set_visible(entry.in_pack());
        imp.count.set_label(&entry.names().to_string());
        imp.name_list.remove_all();
        let apps = imp.apps.borrow();
        // Names of installed apps first, since those are the ones seen every day.
        let mut names: Vec<_> = std::iter::once(&entry.id).chain(&entry.aliases).collect();
        names.sort_by_key(|id| !apps.contains_key(id.name()));
        let all = imp.expanded.get() || names.len() <= FEW_NAMES + 1;
        for id in names.iter().take(if all { names.len() } else { FEW_NAMES }) {
            let row = adw::ActionRow::builder().title(glib::markup_escape_text(id.name())).title_selectable(true).title_lines(0).build();
            if id.dir != entry.id.dir {
                row.set_subtitle(&trf("In {0}", &[&glib::markup_escape_text(&id.dir)]));
            } else if let Some(app) = apps.get(id.name()).filter(|_| entry.installed) {
                row.set_subtitle(&trf("Used by {0}", &[&glib::markup_escape_text(app)]));
            }
            row.add_suffix(&self.name_menu(id, *id == &entry.id));
            imp.name_list.append(&row);
        }
        if !all {
            let row = adw::ActionRow::builder().title(trf("{0} More", &[&(names.len() - FEW_NAMES)])).activatable(true).build();
            row.add_suffix(&gtk::Image::from_icon_name("go-down-symbolic"));
            imp.name_list.append(&row);
        }
    }

    fn name_menu(&self, id: &IconId, is_file: bool) -> gtk::MenuButton {
        let menu = gio::Menu::new();
        let target = id.path().to_variant();
        let item = |label: &str, action: &str| {
            let item = gio::MenuItem::new(Some(label), None);
            item.set_action_and_target_value(Some(action), Some(&target));
            item
        };
        menu.append_item(&item(tr("_Copy Name"), "win.copy-name"));
        // The file's own name is the drawing, so it can't be taken away.
        if !is_file {
            menu.append_item(&item(tr("_Make Separate Icon"), "win.split-name"));
            menu.append_item(&item(tr("_Remove Name"), "win.remove-name"));
        }
        gtk::MenuButton::builder()
            .icon_name("view-more-symbolic")
            .menu_model(&menu)
            .valign(gtk::Align::Center)
            .tooltip_text(tr("Name Options"))
            .css_classes(["flat"])
            .build()
    }

    /// Shows which app Edit opens, with the others to pick from.
    pub fn update_editor(&self) {
        let button = &self.imp().editor;
        if crate::sandbox::is_flatpak() {
            let asks = editing::choice() == editing::ASK;
            button.set_label(if asks { tr("Asks Which App to Use") } else { tr("Edits in Your Default App") });
            let menu = gio::Menu::new();
            for (label, value) in [(tr("Default App"), ""), (tr("Ask Every Time"), editing::ASK)] {
                let item = gio::MenuItem::new(Some(label), None);
                item.set_action_and_target_value(Some("win.svg-editor"), Some(&value.to_variant()));
                menu.append_item(&item);
            }
            return button.set_menu_model(Some(&menu));
        }
        let current = editing::editor();
        button.set_label(&match &current {
            Some(app) => trf("Edits in {0}", &[&app.name()]),
            None => tr("No SVG Editor Installed").to_owned(),
        });
        button.set_sensitive(current.is_some());
        let menu = gio::Menu::new();
        for app in editing::editors() {
            let Some(id) = app.id() else { continue };
            let item = gio::MenuItem::new(Some(&app.name().replace('_', "__")), None);
            item.set_action_and_target_value(Some("win.svg-editor"), Some(&id.as_str().to_variant()));
            menu.append_item(&item);
        }
        button.set_menu_model(Some(&menu));
    }

    pub fn connect_edit(&self, f: impl Fn(Side) + 'static) {
        self.connect_local("edit", false, move |args| {
            f(side(args[1].get().expect("a bool")));
            None
        });
    }

    pub fn connect_choose(&self, f: impl Fn(Side) + 'static) {
        self.connect_local("choose", false, move |args| {
            f(side(args[1].get().expect("a bool")));
            None
        });
    }

    pub fn connect_dropped(&self, f: impl Fn(Side, gio::File) + 'static) {
        self.connect_local("dropped", false, move |args| {
            f(side(args[1].get().expect("a bool")), args[2].get().expect("a file"));
            None
        });
    }
}

fn is_svg(source: &Source) -> bool {
    match source {
        Source::Memory(_) => true,
        Source::Disk(path) => path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")),
    }
}

fn side(dark: bool) -> Side {
    if dark {
        Side::Dark
    } else {
        Side::Light
    }
}
