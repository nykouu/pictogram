//! The pane beside the grid for the selected cursor.

use pictogram_core::{tr, trf, trn};
use std::cell::{Cell, RefCell};

use adw::{prelude::*, subclass::prelude::*};
use gtk::{gdk, gio, glib, pango};

use crate::cursors::{CursorItem, CursorView};

/// How long a number has to stay put before the cursor is drawn anew with it.
const SETTLE_MS: u64 = 600;

mod imp {
    use super::*;
    use std::sync::OnceLock;

    pub struct CursorDetails {
        pub pages: gtk::Stack,
        pub halves: gtk::Box,
        pub light_view: CursorView,
        pub dark_view: CursorView,
        pub empty: gtk::Image,
        pub title: gtk::Label,
        pub file: gtk::Label,
        pub replace: gtk::Button,
        pub edit: gtk::Button,
        pub hint: gtk::Label,
        pub drawing: adw::PreferencesGroup,
        pub hotspot: adw::ActionRow,
        pub nominal: adw::SpinRow,
        pub delay: adw::SpinRow,
        pub frames: adw::ActionRow,
        pub sizes: adw::ActionRow,
        pub names: adw::PreferencesGroup,
        pub name_list: gtk::ListBox,
        pub count: gtk::Label,
        pub item: RefCell<Option<(CursorItem, glib::SignalHandlerId)>>,
        pub pack_sizes: RefCell<Vec<u32>>,
        /// Set while the numbers are filled in, so that isn't taken as a change.
        pub filling: Cell<bool>,
        pub timer: RefCell<Option<glib::SourceId>>,
    }

    impl Default for CursorDetails {
        fn default() -> Self {
            let side = |class: &str| gtk::Overlay::builder().height_request(160).css_classes([class]).build();
            let wrapped = || gtk::Label::builder().wrap(true).justify(gtk::Justification::Center);
            let halves = gtk::Box::builder().homogeneous(true).css_classes(["preview"]).build();
            halves.append(&side("light-side"));
            halves.append(&side("dark-side"));
            Self {
                pages: gtk::Stack::new(),
                halves,
                light_view: CursorView::new(120, true, true),
                dark_view: CursorView::new(120, true, true),
                empty: gtk::Image::builder()
                    .icon_name("list-add-symbolic")
                    .halign(gtk::Align::Center)
                    .valign(gtk::Align::Center)
                    .css_classes(["empty-slot"])
                    .build(),
                title: wrapped().wrap_mode(pango::WrapMode::WordChar).css_classes(["title-3"]).build(),
                file: wrapped().wrap_mode(pango::WrapMode::Char).selectable(true).css_classes(["caption", "monospace", "dim-label"]).build(),
                replace: gtk::Button::new(),
                edit: gtk::Button::with_label(tr("Edit")),
                hint: wrapped().css_classes(["caption", "dim-label"]).build(),
                drawing: adw::PreferencesGroup::builder().title(tr("Drawing")).build(),
                hotspot: adw::ActionRow::builder().title(tr("Hotspot")).subtitle_selectable(true).build(),
                nominal: adw::SpinRow::builder()
                    .title(tr("Drawn for Size"))
                    .subtitle(tr("Cursor size the pictures are made for, in pixels"))
                    .adjustment(&gtk::Adjustment::new(24.0, 1.0, 1024.0, 1.0, 8.0, 0.0))
                    .build(),
                delay: adw::SpinRow::builder()
                    .title(tr("Frame Time"))
                    .subtitle(tr("Milliseconds each frame shows"))
                    .adjustment(&gtk::Adjustment::new(50.0, 10.0, 60_000.0, 10.0, 100.0, 0.0))
                    .build(),
                frames: adw::ActionRow::builder().title(tr("Frames")).build(),
                sizes: adw::ActionRow::builder().title(tr("Sizes")).subtitle_selectable(true).build(),
                names: adw::PreferencesGroup::builder().title(tr("Names")).build(),
                name_list: gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build(),
                count: gtk::Label::builder().css_classes(["dim-label", "numeric"]).build(),
                item: RefCell::default(),
                pack_sizes: RefCell::default(),
                filling: Cell::new(false),
                timer: RefCell::default(),
            }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for CursorDetails {
        const NAME: &'static str = "PictogramCursorDetails";
        type Type = super::CursorDetails;
        type ParentType = adw::Bin;
    }

    impl ObjectImpl for CursorDetails {
        fn signals() -> &'static [glib::subclass::Signal] {
            static SIGNALS: OnceLock<Vec<glib::subclass::Signal>> = OnceLock::new();
            SIGNALS.get_or_init(|| {
                vec![
                    glib::subclass::Signal::builder("choose").build(),
                    glib::subclass::Signal::builder("edit").build(),
                    glib::subclass::Signal::builder("dropped").param_types([gdk::FileList::static_type()]).build(),
                    glib::subclass::Signal::builder("hotspot").param_types([f64::static_type(), f64::static_type()]).build(),
                    // The size the pictures are drawn for, and the time of each frame.
                    glib::subclass::Signal::builder("timing").param_types([f64::static_type(), u32::static_type()]).build(),
                ]
            })
        }

        fn constructed(&self) {
            self.parent_constructed();
            self.obj().build();
        }
    }

    impl WidgetImpl for CursorDetails {}
    impl BinImpl for CursorDetails {}
}

glib::wrapper! {
    pub struct CursorDetails(ObjectSubclass<imp::CursorDetails>) @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl CursorDetails {
    fn build(&self) {
        let imp = self.imp();
        let sides: Vec<gtk::Overlay> = [imp.halves.first_child(), imp.halves.last_child()].into_iter().flatten().filter_map(|w| w.downcast().ok()).collect();
        sides[0].set_child(Some(&imp.light_view));
        sides[0].add_overlay(&imp.empty);
        sides[1].set_child(Some(&imp.dark_view));
        for view in [&imp.light_view, &imp.dark_view] {
            let this = self.downgrade();
            view.connect_picked(move |x, y| {
                if let Some(this) = this.upgrade() {
                    this.emit_by_name::<()>("hotspot", &[&x, &y]);
                }
            });
        }
        let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        let this = self.downgrade();
        drop.connect_drop(move |_, value, _, _| match (this.upgrade(), value.get::<gdk::FileList>()) {
            (Some(this), Ok(files)) if !files.files().is_empty() => {
                this.emit_by_name::<()>("dropped", &[&files]);
                true
            }
            _ => false,
        });
        imp.halves.add_controller(drop);
        for (signal, button) in [("choose", &imp.replace), ("edit", &imp.edit)] {
            let this = self.downgrade();
            button.connect_clicked(move |_| {
                if let Some(this) = this.upgrade() {
                    this.emit_by_name::<()>(signal, &[]);
                }
            });
        }
        for row in [&imp.nominal, &imp.delay] {
            let this = self.downgrade();
            row.connect_value_notify(move |_| {
                if let Some(this) = this.upgrade() {
                    this.number_changed();
                }
            });
        }

        let heading = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(3).build();
        heading.append(&imp.title);
        heading.append(&imp.file);
        let buttons = gtk::Box::builder().homogeneous(true).spacing(6).build();
        buttons.append(&imp.replace);
        buttons.append(&imp.edit);
        let controls = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
        controls.append(&buttons);
        controls.append(&imp.hint);
        for row in [imp.hotspot.upcast_ref::<gtk::Widget>(), imp.nominal.upcast_ref(), imp.delay.upcast_ref(), imp.frames.upcast_ref(), imp.sizes.upcast_ref()]
        {
            imp.drawing.add(row);
        }
        imp.names.add(&imp.name_list);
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

        let page =
            gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(18).margin_top(18).margin_bottom(18).margin_start(18).margin_end(18).build();
        page.append(&imp.halves);
        page.append(&heading);
        page.append(&controls);
        page.append(&imp.drawing);
        page.append(&imp.names);
        let scroller = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).child(&page).build();
        let nothing = gtk::Label::builder().label(tr("No Cursor Selected")).css_classes(["dim-label"]).build();
        imp.pages.add_named(&nothing, Some("nothing"));
        imp.pages.add_named(&scroller, Some("cursor"));
        self.set_child(Some(&imp.pages));
    }

    /// The sizes the pack's cursors come in.
    pub fn set_sizes(&self, sizes: Vec<u32>) {
        self.imp().pack_sizes.replace(sizes);
        self.update();
    }

    pub fn show(&self, item: Option<&CursorItem>) {
        let imp = self.imp();
        if imp.item.borrow().as_ref().map(|(i, _)| i) == item {
            return;
        }
        self.flush();
        if let Some((old, handler)) = imp.item.take() {
            old.disconnect(handler);
        }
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

    pub fn item(&self) -> Option<CursorItem> {
        self.imp().item.borrow().as_ref().map(|(i, _)| i.clone())
    }

    fn update(&self) {
        let imp = self.imp();
        let Some(item) = self.item() else {
            imp.light_view.show(None);
            imp.dark_view.show(None);
            imp.pages.set_visible_child_name("nothing");
            return;
        };
        let entry = item.entry();
        imp.pages.set_visible_child_name("cursor");
        imp.light_view.show(entry.drawing.clone());
        imp.dark_view.show(entry.drawing.clone());
        imp.empty.set_visible(!entry.in_pack);
        imp.title.set_label(&entry.title);
        imp.file.set_label(&if entry.in_pack { entry.name.clone() } else { trf("{0} · Not in this pack", &[&entry.name]) });

        let frames = entry.drawing.as_ref().map_or(0, |d| d.frames.len());
        imp.replace.set_label(if entry.in_pack { tr("Replace…") } else { tr("Add Cursor…") });
        imp.replace.set_tooltip_text(Some(tr("Choose an SVG, or one for each frame")));
        imp.edit.set_visible(entry.in_pack);
        imp.edit.set_sensitive(entry.has_svg && frames == 1);
        imp.edit.set_tooltip_text(Some(match (entry.has_svg, frames) {
            (false, _) => tr("Only SVG cursors can be edited"),
            (true, 1) => tr("Edit in your SVG editor"),
            _ => tr("Moving cursors are replaced with all their frames at once"),
        }));
        imp.hint.set_label(&match (&entry.problem, entry.in_pack, entry.has_svg) {
            (Some(problem), _, _) => trf("This cursor can’t be read: {0}", &[problem]),
            (None, false, _) => tr("Add an SVG, or drop one or more above. Several make a moving cursor, in the order of their names").to_owned(),
            (None, true, false) => {
                tr("Only pictures are there, no SVGs. Click the preview to move the hotspot, or replace it with SVGs to change the rest").to_owned()
            }
            (None, true, true) => tr("Click the preview to move the hotspot, or drop SVGs on it").to_owned(),
        });

        imp.drawing.set_visible(entry.in_pack && entry.drawing.is_some());
        if let Some(drawing) = &entry.drawing {
            imp.filling.set(true);
            imp.hotspot.set_subtitle(&format!("{}, {}", number(drawing.hotspot.0), number(drawing.hotspot.1)));
            imp.nominal.set_value(drawing.nominal);
            let delay = drawing.frames.iter().map(|(_, d)| *d).find(|d| *d > 0).unwrap_or(50);
            imp.delay.set_value(f64::from(delay));
            imp.filling.set(false);
            imp.nominal.set_sensitive(entry.has_svg);
            imp.delay.set_visible(frames > 1);
            imp.delay.set_sensitive(entry.has_svg);
            let (w, h) = drawing.canvas();
            imp.frames.set_subtitle(&trn(
                "{0} picture, {1} by {2} pixels",
                "{0} pictures, {1} by {2} pixels",
                frames as u64,
                &[&frames, &number(w), &number(h)],
            ));
            let sizes = imp.pack_sizes.borrow().iter().map(u32::to_string).collect::<Vec<_>>().join(", ");
            imp.sizes.set_subtitle(&if entry.has_svg { trf("Made at {0}", &[&sizes]) } else { tr("As in its Xcursor file").to_owned() });
        }

        imp.names.set_visible(entry.in_pack);
        imp.count.set_label(&entry.names().to_string());
        imp.name_list.remove_all();
        for name in std::iter::once(&entry.name).chain(&entry.aliases) {
            let row = adw::ActionRow::builder().title(glib::markup_escape_text(name)).title_selectable(true).build();
            row.add_suffix(&name_menu(name, *name == entry.name));
            imp.name_list.append(&row);
        }
    }

    /// Waits for the numbers to stop moving before asking for a new drawing.
    fn number_changed(&self) {
        let imp = self.imp();
        if imp.filling.get() {
            return;
        }
        if let Some(old) = imp.timer.take() {
            old.remove();
        }
        let this = self.downgrade();
        let id = glib::timeout_add_local_once(std::time::Duration::from_millis(SETTLE_MS), move || {
            if let Some(this) = this.upgrade() {
                this.imp().timer.take();
                this.send_timing();
            }
        });
        imp.timer.replace(Some(id));
    }

    /// Sends a change still waiting, as before another cursor is shown.
    fn flush(&self) {
        if let Some(timer) = self.imp().timer.take() {
            timer.remove();
            self.send_timing();
        }
    }

    fn send_timing(&self) {
        let imp = self.imp();
        let Some(item) = self.item() else { return };
        let Some(drawing) = item.entry().drawing.clone() else { return };
        let (nominal, delay) = (imp.nominal.value(), imp.delay.value().round() as u32);
        let old_delay = drawing.frames.iter().map(|(_, d)| *d).find(|d| *d > 0).unwrap_or(50);
        let delay_changed = drawing.frames.len() > 1 && delay != old_delay;
        // The box shows whole pixels, so a size between them stays as it is.
        if (nominal - drawing.nominal).abs() >= 0.5 || delay_changed {
            self.emit_by_name::<()>("timing", &[&nominal, &delay]);
        }
    }

    pub fn connect_choose(&self, f: impl Fn() + 'static) {
        self.connect_local("choose", false, move |_| {
            f();
            None
        });
    }

    pub fn connect_edit(&self, f: impl Fn() + 'static) {
        self.connect_local("edit", false, move |_| {
            f();
            None
        });
    }

    pub fn connect_dropped(&self, f: impl Fn(Vec<gio::File>) + 'static) {
        self.connect_local("dropped", false, move |args| {
            f(args[1].get::<gdk::FileList>().expect("files").files());
            None
        });
    }

    pub fn connect_hotspot(&self, f: impl Fn(f64, f64) + 'static) {
        self.connect_local("hotspot", false, move |args| {
            f(args[1].get().expect("a number"), args[2].get().expect("a number"));
            None
        });
    }

    pub fn connect_timing(&self, f: impl Fn(f64, u32) + 'static) {
        self.connect_local("timing", false, move |args| {
            f(args[1].get().expect("a number"), args[2].get().expect("a number"));
            None
        });
    }
}

fn name_menu(name: &str, is_own: bool) -> gtk::MenuButton {
    let menu = gio::Menu::new();
    let target = name.to_variant();
    let item = |label: &str, action: &str| {
        let item = gio::MenuItem::new(Some(label), None);
        item.set_action_and_target_value(Some(action), Some(&target));
        item
    };
    menu.append_item(&item(tr("_Copy Name"), "win.copy-cursor-name"));
    // The cursor's own name holds its pictures, so it can't be taken away.
    if !is_own {
        menu.append_item(&item(tr("_Remove Name"), "win.remove-cursor-name"));
    }
    gtk::MenuButton::builder()
        .icon_name("view-more-symbolic")
        .menu_model(&menu)
        .valign(gtk::Align::Center)
        .tooltip_text(tr("Name Options"))
        .css_classes(["flat"])
        .build()
}

/// A number without “.0” when it is whole.
fn number(n: f64) -> String {
    if n.fract().abs() < 1e-9 {
        format!("{}", n as i64)
    } else {
        format!("{n:.1}")
    }
}
