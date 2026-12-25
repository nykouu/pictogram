//! Choosing which shapes of an icon take which of the desktop's colors.

use pictogram_core::{tr, trf};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

use adw::prelude::*;
use gtk::{gdk, gio, glib};
use pictogram_core::{
    scheme::{self, Picker},
    ColorRole, Palette, Scheme, SchemeShape, Shading, Side, ACCENTS,
};

const PREVIEW: i32 = 300;
const SMALL: i32 = 64;

type Load = Box<dyn Fn(Side) -> Result<Vec<u8>, String>>;
type Mark = Box<dyn Fn(Side, &[usize], Option<ColorRole>, Shading) -> Result<(), String>>;
/// Opens the dialog for marking the same shape in other icons: the side, the
/// drawing, the shape and what it is now, and whether gradients keep their
/// shading.
type Batch = Box<dyn Fn(Side, Vec<u8>, &SchemeShape, bool)>;

/// The icon to work on and how to reach the pack.
pub struct Subject {
    pub title: String,
    /// It has a dark drawing of its own, which is marked apart.
    pub has_dark: bool,
    pub accent: &'static str,
    pub load: Load,
    /// Makes the change in the pack. The window then asks for [`State::reload`].
    pub mark: Mark,
    pub batch: Batch,
}

pub struct State {
    subject: Subject,
    side: Cell<Side>,
    accent: Cell<&'static str>,
    bytes: RefCell<Vec<u8>>,
    scheme: RefCell<Scheme>,
    picker: RefCell<Option<Picker>>,
    selected: Cell<Option<usize>>,
    /// Set while the list is filled, so that isn't taken as a choice.
    filling: Cell<bool>,
    main: gtk::Overlay,
    preview: gtk::Image,
    area: gtk::DrawingArea,
    styles: Vec<(gtk::Image, gtk::Box)>,
    list: gtk::ListBox,
    rows: RefCell<Vec<gtk::ListBoxRow>>,
    status: gtk::Label,
    problems: gtk::Label,
    buttons: Vec<(ColorRole, gtk::Button)>,
    unmark: gtk::Button,
    more: gtk::MenuButton,
    others: gtk::Button,
    /// Shown when the chosen shape, or one in the chosen group, is filled
    /// with a gradient.
    shading_row: gtk::Box,
    shading: gtk::Switch,
    /// The switch's last setting for shapes not marked yet.
    keep_shading: Cell<bool>,
    /// Set while the switch is set to show the chosen shape.
    showing: Cell<bool>,
}

/// Shows the dialog. The window keeps the answer, to have it read the icon
/// again after an undo.
pub fn show(parent: &impl IsA<gtk::Widget>, subject: Subject) -> Weak<State> {
    let main = gtk::Overlay::builder().width_request(PREVIEW + 40).height_request(PREVIEW + 40).css_classes(["light-side", "roles-preview"]).build();
    let preview = gtk::Image::builder().pixel_size(PREVIEW).halign(gtk::Align::Center).valign(gtk::Align::Center).build();
    let area = gtk::DrawingArea::builder().width_request(PREVIEW).height_request(PREVIEW).halign(gtk::Align::Center).valign(gtk::Align::Center).build();
    area.set_cursor_from_name(Some("pointer"));
    main.set_child(Some(&preview));
    main.add_overlay(&area);

    let mut styles = Vec::new();
    let small_row = gtk::Box::builder().spacing(8).homogeneous(true).build();
    for title in [tr("Light Style"), tr("Dark Style"), tr("As Saved")] {
        let picture = gtk::Image::builder().pixel_size(SMALL).halign(gtk::Align::Center).margin_top(8).margin_bottom(8).build();
        let frame = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["roles-small"]).build();
        frame.append(&picture);
        let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).build();
        column.append(&frame);
        column.append(&gtk::Label::builder().label(title).css_classes(["caption", "dim-label"]).build());
        small_row.append(&column);
        styles.push((picture, frame));
    }
    let status = gtk::Label::builder().wrap(true).justify(gtk::Justification::Center).css_classes(["caption", "dim-label"]).max_width_chars(40).build();
    let left = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).margin_top(12).margin_bottom(18).margin_start(18).build();
    left.append(&main);
    left.append(&status);
    left.append(&small_row);

    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Single).css_classes(["boxed-list"]).build();
    let scroller = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).min_content_height(220).child(&list).build();
    let buttons: Vec<(ColorRole, gtk::Button)> = ColorRole::MAIN.into_iter().map(|r| (r, gtk::Button::with_label(r.title()))).collect();
    let more_menu = gio::Menu::new();
    for role in ColorRole::ALL.into_iter().filter(|r| !r.is_main()) {
        let item = gio::MenuItem::new(Some(role.title()), None);
        item.set_action_and_target_value(Some("roles.mark"), Some(&role.name().to_variant()));
        more_menu.append_item(&item);
    }
    let more = gtk::MenuButton::builder().icon_name("view-more-symbolic").tooltip_text(tr("More Colors")).menu_model(&more_menu).build();
    let unmark = gtk::Button::builder().label(tr("Unmark")).tooltip_text(tr("Keep its own color")).build();
    let role_row = gtk::Box::builder().spacing(6).build();
    let linked = gtk::Box::builder().css_classes(["linked"]).hexpand(true).homogeneous(true).build();
    for (_, button) in &buttons {
        linked.append(button);
    }
    role_row.append(&linked);
    role_row.append(&more);
    role_row.append(&unmark);
    let others = gtk::Button::builder()
        .label(tr("Same in Other Icons…"))
        .tooltip_text(tr("Give this shape, or its color, a role in many icons at once"))
        .halign(gtk::Align::Start)
        .build();
    let shading = gtk::Switch::builder().valign(gtk::Align::Center).build();
    let shading_text = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).hexpand(true).build();
    shading_text.append(&gtk::Label::builder().label(tr("Keep Gradient Shading")).xalign(0.0).mnemonic_widget(&shading).build());
    shading_text.append(
        &gtk::Label::builder()
            .label(tr("The new color keeps the gradient’s lighter and darker steps"))
            .xalign(0.0)
            .wrap(true)
            .css_classes(["caption", "dim-label"])
            .build(),
    );
    let shading_row = gtk::Box::builder().spacing(12).visible(false).build();
    shading_row.append(&shading_text);
    shading_row.append(&shading);
    let problems = gtk::Label::builder().wrap(true).xalign(0.0).css_classes(["caption"]).build();
    let right = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).margin_top(12).margin_bottom(18).margin_end(18).hexpand(true).build();
    right.append(&gtk::Label::builder().label(tr("Shapes")).xalign(0.0).css_classes(["heading"]).build());
    right.append(&scroller);
    right.append(&gtk::Label::builder().label(tr("Color for the Chosen Shape")).xalign(0.0).css_classes(["heading"]).build());
    right.append(&role_row);
    right.append(&shading_row);
    right.append(&others);
    right.append(&problems);

    let body = gtk::Box::builder().spacing(18).build();
    body.append(&left);
    body.append(&right);

    let header = adw::HeaderBar::new();
    let undo = gtk::Button::builder().icon_name("edit-undo-symbolic").tooltip_text(tr("Undo")).action_name("win.undo").build();
    header.pack_start(&undo);
    let sides = gtk::Box::builder().css_classes(["linked"]).visible(subject.has_dark).build();
    let light_button = gtk::ToggleButton::builder().label(tr("Light Drawing")).active(true).build();
    let dark_button = gtk::ToggleButton::builder().label(tr("Dark Drawing")).group(&light_button).build();
    sides.append(&light_button);
    sides.append(&dark_button);
    header.set_title_widget(Some(&sides));
    let names: Vec<String> = ACCENTS.iter().map(|a| capital(a.name)).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let accents = gtk::DropDown::from_strings(&names);
    accents.set_tooltip_text(Some(tr("Accent")));
    accents.set_selected(ACCENTS.iter().position(|a| a.main == subject.accent).unwrap_or(0) as u32);
    header.pack_end(&accents);
    let view = adw::ToolbarView::builder().content(&body).build();
    view.add_top_bar(&header);
    let dialog = adw::Dialog::builder().title(trf("Color Roles of {0}", &[&subject.title])).content_width(920).content_height(680).child(&view).build();

    let state = Rc::new(State {
        side: Cell::new(Side::Light),
        accent: Cell::new(subject.accent),
        subject,
        bytes: RefCell::default(),
        scheme: RefCell::default(),
        picker: RefCell::default(),
        selected: Cell::new(None),
        filling: Cell::new(false),
        main,
        preview,
        area: area.clone(),
        styles,
        list: list.clone(),
        rows: RefCell::default(),
        status,
        problems,
        buttons,
        unmark: unmark.clone(),
        more,
        others: others.clone(),
        shading_row,
        shading: shading.clone(),
        keep_shading: Cell::new(false),
        showing: Cell::new(false),
    });
    let s = Rc::downgrade(&state);
    shading.connect_active_notify(move |switch| {
        let Some(s) = s.upgrade().filter(|s| !s.showing.get()) else { return };
        let shape = s.selected.get().and_then(|i| s.scheme.borrow().shapes.get(i).cloned());
        match shape {
            // Turning it off for a shape that keeps its shading takes the
            // shading away. Turning it on again is an undo.
            Some(shape) if shape.shading && !switch.is_active() => {
                if let Err(error) = (s.subject.mark)(s.side.get(), &[shape.index], shape.role, Shading::Remove) {
                    s.status.set_label(&error);
                }
            }
            _ => s.keep_shading.set(switch.is_active()),
        }
    });
    let s = Rc::downgrade(&state);
    others.connect_clicked(move |_| {
        let Some(s) = s.upgrade() else { return };
        let Some(index) = s.selected.get() else { return };
        let Some(shape) = s.scheme.borrow().shapes.get(index).cloned() else { return };
        (s.subject.batch)(s.side.get(), s.bytes.borrow().clone(), &shape, s.shading.is_active());
    });

    let s = Rc::downgrade(&state);
    area.set_draw_func(move |_, cr, _, _| {
        if let Some(s) = s.upgrade() {
            s.draw_selection(cr);
        }
    });
    let click = gtk::GestureClick::new();
    let s = Rc::downgrade(&state);
    click.connect_released(move |_, _, x, y| {
        if let Some(s) = s.upgrade() {
            s.clicked(x, y);
        }
    });
    area.add_controller(click);
    let s = Rc::downgrade(&state);
    list.connect_row_selected(move |_, row| {
        let Some(s) = s.upgrade().filter(|s| !s.filling.get()) else { return };
        let index = row.and_then(|r| s.rows.borrow().iter().position(|x| x == r));
        s.select(index);
    });
    for (role, button) in &state.buttons {
        let (s, role) = (Rc::downgrade(&state), *role);
        button.connect_clicked(move |_| {
            if let Some(s) = s.upgrade() {
                s.apply(Some(role));
            }
        });
    }
    let s = Rc::downgrade(&state);
    unmark.connect_clicked(move |_| {
        if let Some(s) = s.upgrade() {
            s.apply(None);
        }
    });
    let actions = gio::SimpleActionGroup::new();
    let mark = gio::SimpleAction::new("mark", Some(glib::VariantTy::STRING));
    let s = Rc::downgrade(&state);
    mark.connect_activate(move |_, role| {
        let role = role.and_then(|r| r.str()).and_then(ColorRole::from_name);
        if let (Some(s), Some(role)) = (s.upgrade(), role) {
            s.apply(Some(role));
        }
    });
    actions.add_action(&mark);
    dialog.insert_action_group("roles", Some(&actions));
    let s = Rc::downgrade(&state);
    dark_button.connect_toggled(move |b| {
        if let Some(s) = s.upgrade() {
            s.side.set(if b.is_active() { Side::Dark } else { Side::Light });
            s.selected.set(None);
            s.reload();
        }
    });
    let s = Rc::downgrade(&state);
    accents.connect_selected_notify(move |d| {
        if let (Some(s), Some(accent)) = (s.upgrade(), ACCENTS.get(d.selected() as usize)) {
            s.accent.set(accent.main);
            s.draw();
        }
    });
    // The widgets hold the state weakly, so the dialog keeps it.
    let keep = RefCell::new(Some(state.clone()));
    dialog.connect_closed(move |_| drop(keep.take()));
    state.reload();
    dialog.present(Some(parent));
    Rc::downgrade(&state)
}

impl State {
    /// Reads the icon again, as after a change. The chosen shape stays chosen.
    pub fn reload(&self) {
        match (self.subject.load)(self.side.get()) {
            Ok(bytes) => {
                self.scheme.replace(scheme::read(&bytes).unwrap_or_default());
                self.picker.replace(Picker::new(&bytes).ok());
                self.bytes.replace(bytes);
            }
            Err(error) => self.status.set_label(&error),
        }
        self.fill_list();
        self.draw();
        let kept = self.selected.get().filter(|i| *i < self.scheme.borrow().shapes.len());
        self.select(kept);
    }

    fn fill_list(&self) {
        self.filling.set(true);
        self.list.remove_all();
        let scheme = self.scheme.borrow();
        let rows: Vec<gtk::ListBoxRow> = scheme.shapes.iter().map(|shape| shape_row(shape, &scheme)).collect();
        for row in &rows {
            self.list.append(row);
        }
        self.rows.replace(rows);
        self.filling.set(false);
    }

    fn palette(&self, dark: bool) -> Palette {
        if dark {
            Palette::dark(self.accent.get())
        } else {
            Palette::light(self.accent.get())
        }
    }

    fn draw(&self) {
        let bytes = self.bytes.borrow();
        let dark = self.side.get() == Side::Dark;
        let shown = |dark: bool| scheme::recolor(&bytes, &self.palette(dark)).unwrap_or_else(|| bytes.clone());
        let scale = self.main.scale_factor().max(1);
        self.preview.set_paintable(texture(&shown(dark), PREVIEW * scale).as_ref());
        for (class, on) in [("light-side", !dark), ("dark-side", dark)] {
            if on {
                self.main.add_css_class(class)
            } else {
                self.main.remove_css_class(class)
            }
        }
        let small = [(shown(false), false), (shown(true), true), (bytes.clone(), dark)];
        for ((picture, frame), (svg, dark)) in self.styles.iter().zip(small) {
            picture.set_paintable(texture(&svg, SMALL * scale).as_ref());
            frame.set_css_classes(&["roles-small", if dark { "dark-side" } else { "light-side" }]);
        }
        let problems = scheme::problems(&bytes).unwrap_or_default();
        self.problems.set_label(&problems.iter().map(|p| format!("• {}", p.text())).collect::<Vec<_>>().join("\n"));
        self.problems.set_visible(!problems.is_empty());
        self.area.queue_draw();
    }

    /// Drawing's pixels to the preview's, and where the drawing starts.
    fn layout(&self) -> Option<(f64, f64, f64)> {
        let picker = self.picker.borrow();
        let (w, h) = picker.as_ref()?.size;
        let size = f64::from(PREVIEW);
        let scale = size / w.max(h).max(1.0);
        Some((scale, (size - w * scale) / 2.0, (size - h * scale) / 2.0))
    }

    fn clicked(&self, x: f64, y: f64) {
        let Some((scale, ox, oy)) = self.layout() else { return };
        let stack = self.picker.borrow().as_ref().map(|p| p.at((x - ox) / scale, (y - oy) / scale, 3.0 / scale)).unwrap_or_default();
        // Clicking what is chosen already goes to its group, then to what is under it.
        let next = match self.selected.get().and_then(|s| stack.iter().position(|i| *i == s)) {
            Some(at) => stack.get(at + 1).or(stack.first()).copied(),
            None => stack.first().copied(),
        };
        self.select(next);
    }

    fn select(&self, index: Option<usize>) {
        self.selected.set(index);
        self.filling.set(true);
        let row = index.and_then(|i| self.rows.borrow().get(i).cloned());
        self.list.select_row(row.as_ref());
        if let Some(row) = &row {
            row.grab_focus();
        }
        self.filling.set(false);
        let scheme = self.scheme.borrow();
        let shape = index.and_then(|i| scheme.shapes.get(i));
        for (role, button) in &self.buttons {
            button.set_sensitive(shape.is_some());
            if shape.is_some_and(|s| s.role == Some(*role)) {
                button.add_css_class("suggested-action")
            } else {
                button.remove_css_class("suggested-action")
            }
        }
        self.more.set_sensitive(shape.is_some());
        self.others.set_sensitive(shape.is_some_and(|s| !s.is_group));
        let marked =
            shape.is_some_and(|s| s.role.is_some() || (s.is_group && scheme.shapes.iter().any(|o| o.index > s.index && o.depth > s.depth && o.role.is_some())));
        self.unmark.set_sensitive(marked);
        let gradient = shape.is_some_and(|s| {
            let gradient = |o: &SchemeShape| o.fill.as_deref().is_some_and(|f| f.trim_start().starts_with("url("));
            gradient(s) || (s.is_group && scheme.shapes.iter().skip_while(|o| o.index <= s.index).take_while(|o| o.depth > s.depth).any(gradient))
        });
        let kept = shape.is_some_and(|s| s.shading);
        self.shading_row.set_visible(gradient || kept);
        self.showing.set(true);
        self.shading.set_active(kept || (gradient && self.keep_shading.get()));
        self.showing.set(false);
        self.status.set_label(&match shape {
            None => tr("Click a shape, or choose one in the list. Click again for its group, and again for what is under it").to_owned(),
            Some(s) if s.is_group => trf("{0}: a color goes to every shape in it, apart from see-through shades", &[&describe(s)]),
            Some(s) => match s.role {
                Some(role) if s.shading => trf("{0} takes the {1} color, with its gradient’s shading", &[&describe(s), &role.title()]),
                Some(role) => trf("{0} takes the {1} color", &[&describe(s), &role.title()]),
                None => trf("{0} keeps its own color", &[&describe(s)]),
            },
        });
        self.area.queue_draw();
    }

    fn apply(&self, role: Option<ColorRole>) {
        let Some(index) = self.selected.get() else { return };
        let shading = if self.shading_row.is_visible() && self.shading.is_active() { Shading::Keep } else { Shading::Flat };
        // An unmarked shape's choice is the one to remember.
        if self.scheme.borrow().shapes.get(index).is_some_and(|s| s.role.is_none()) && self.shading_row.is_visible() {
            self.keep_shading.set(self.shading.is_active());
        }
        if let Err(error) = (self.subject.mark)(self.side.get(), &[index], role, shading) {
            self.status.set_label(&error);
        }
    }

    fn draw_selection(&self, cr: &cairo::Context) {
        let (Some(index), Some((scale, ox, oy))) = (self.selected.get(), self.layout()) else { return };
        let Some((x, y, w, h)) = self.picker.borrow().as_ref().and_then(|p| p.bounds(index)) else { return };
        let (x, y, w, h) = (ox + x * scale - 3.0, oy + y * scale - 3.0, w * scale + 6.0, h * scale + 6.0);
        cr.rectangle(x, y, w, h);
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.9);
        cr.set_line_width(3.0);
        let _ = cr.stroke_preserve();
        cr.set_source_rgb(0.21, 0.52, 0.89);
        cr.set_line_width(1.5);
        cr.set_dash(&[5.0, 3.0], 0.0);
        let _ = cr.stroke();
    }
}

fn describe(shape: &SchemeShape) -> String {
    let kind = match shape.tag.as_str() {
        "g" | "a" | "switch" | "svg" => tr("Group"),
        "rect" => tr("Rectangle"),
        "circle" => tr("Circle"),
        "ellipse" => tr("Ellipse"),
        "polygon" | "polyline" => tr("Polygon"),
        "line" => tr("Line"),
        "use" => tr("Copy"),
        "text" => tr("Text"),
        _ => tr("Path"),
    };
    match &shape.name {
        Some(name) if !name.starts_with("path") && !name.starts_with("rect") && !name.starts_with('g') => trf("{0} “{1}”", &[&kind, name]),
        _ => kind.to_owned(),
    }
}

/// The color to show beside a shape in the list.
fn swatch(shape: &SchemeShape, scheme: &Scheme) -> Option<gdk::RGBA> {
    let paint = shape.fill.as_ref().or(shape.stroke.as_ref())?;
    let color = if paint.eq_ignore_ascii_case("currentColor") { scheme.sheet.as_ref()?.get(&shape.role?)?.clone() } else { paint.clone() };
    gdk::RGBA::parse(color.as_str()).ok()
}

fn shape_row(shape: &SchemeShape, scheme: &Scheme) -> gtk::ListBoxRow {
    let line = gtk::Box::builder().spacing(10).margin_top(8).margin_bottom(8).margin_start(12 + 18 * shape.depth as i32).margin_end(12).build();
    let color = swatch(shape, scheme);
    let dot = gtk::DrawingArea::builder().content_width(16).content_height(16).valign(gtk::Align::Center).build();
    let is_group = shape.is_group;
    dot.set_draw_func(move |_, cr, w, h| {
        let (w, h) = (f64::from(w), f64::from(h));
        cr.arc(w / 2.0, h / 2.0, w.min(h) / 2.0 - 1.0, 0.0, std::f64::consts::TAU);
        match color {
            Some(c) => {
                cr.set_source_rgba(c.red().into(), c.green().into(), c.blue().into(), c.alpha().into());
                let _ = cr.fill_preserve();
                cr.set_source_rgba(0.5, 0.5, 0.5, 0.5);
                cr.set_line_width(1.0);
                let _ = cr.stroke();
            }
            None => {
                // A gradient, or a group: a ring.
                cr.set_source_rgba(0.5, 0.5, 0.5, if is_group { 0.4 } else { 0.8 });
                cr.set_line_width(1.5);
                if !is_group {
                    cr.set_dash(&[2.0, 2.0], 0.0);
                }
                let _ = cr.stroke();
            }
        }
    });
    line.append(&dot);
    let label = gtk::Label::builder().label(describe(shape)).xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).build();
    if is_group {
        label.add_css_class("heading");
    }
    line.append(&label);
    if let Some(role) = shape.role {
        line.append(&gtk::Label::builder().label(role.title()).css_classes(["role-pill"]).build());
    } else if !is_group && !shape.follows() {
        let paint = shape.fill.as_ref().or(shape.stroke.as_ref()).cloned().unwrap_or_default();
        line.append(&gtk::Label::builder().label(paint).css_classes(["caption", "dim-label", "monospace"]).build());
    }
    gtk::ListBoxRow::builder().child(&line).build()
}

/// An SVG drawn square, `pixels` wide.
pub(crate) fn texture(svg: &[u8], pixels: i32) -> Option<gdk::Texture> {
    let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, pixels, pixels).ok()?;
    {
        let cr = cairo::Context::new(&surface).ok()?;
        let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from(svg));
        // From memory and without a base address, so it can't pull in other files.
        let handle = rsvg::Loader::new().read_stream(&stream, None::<&gio::File>, None::<&gio::Cancellable>).ok()?;
        let area = cairo::Rectangle::new(0.0, 0.0, f64::from(pixels), f64::from(pixels));
        rsvg::CairoRenderer::new(&handle).render_document(&cr, &area).ok()?;
    }
    surface.flush();
    let stride = surface.stride() as usize;
    let data = surface.data().ok()?.to_vec();
    Some(gdk::MemoryTexture::new(pixels, pixels, gdk::MemoryFormat::B8g8r8a8Premultiplied, &glib::Bytes::from_owned(data), stride).upcast())
}

fn capital(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}
