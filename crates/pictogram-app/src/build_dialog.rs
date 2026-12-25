//! Building an icon from a background and a logo, in light and dark at once.

use pictogram_core::{n_, tr, trf};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use adw::prelude::*;
use gtk::{cairo, gdk, gio, glib};
use pictogram_core::{logo_canvas, Background, BuildSide, Composer, Library, Recipe, Source, Template};

use crate::{icon_image::IconImage, render::Ink};

pub struct Subject {
    /// The icon's title, or `None` to ask for a name.
    pub title: Option<String>,
    pub composer: Composer,
    pub recipe: Option<(Recipe, String)>,
    /// Building again would lose edits made since the last time.
    pub edited_since: bool,
    pub can_be_dark: bool,
    /// Other icons of the pack to compare with, light and dark.
    pub others: Vec<(Source, Source)>,
    /// Backgrounds of the user's own, for every pack.
    pub library: Option<Library>,
}

pub struct Built {
    pub name: Option<String>,
    pub recipe: Recipe,
    pub logo: String,
    /// The user's own backgrounds, for one the recipe uses to be copied into the pack.
    pub library: Vec<Template>,
}

/// Gives back what is wrong, to be shown in the dialog.
type Apply = Box<dyn Fn(&Built) -> Result<(), String>>;

const LIGHT: &str = "app-template-white";
const DARK: &str = "app-template-black";
const SIZE: f64 = 0.7;

struct State {
    /// The pack's backgrounds, then the library's.
    composer: RefCell<Composer>,
    /// How many of them are the pack's.
    from_pack: usize,
    library: Option<Library>,
    /// What each side starts on, for when its background is taken away.
    defaults: [BuildSide; 2],
    recipe: RefCell<Recipe>,
    logo: RefCell<Option<String>>,
    /// Kept while the dark version is switched off.
    dark: RefCell<BuildSide>,
    /// The last own colors of each side, so that trying a template keeps them.
    own: RefCell<[(String, String); 2]>,
    on_dark: Cell<bool>,
    updating: Cell<bool>,
    asks_name: bool,

    images: [Vec<IconImage>; 2],
    dark_slots: Vec<gtk::Label>,
    hint: gtk::Label,
    problem: gtk::Label,
    name: adw::EntryRow,
    logo_row: adw::ActionRow,
    side_tabs: gtk::Box,
    backgrounds: gtk::FlowBox,
    own_image: IconImage,
    own_tile: gtk::Overlay,
    toasts: adw::ToastOverlay,
    top: gtk::ColorDialogButton,
    bottom: gtk::ColorDialogButton,
    own_row: gtk::Box,
    one_color: adw::SwitchRow,
    logo_color: gtk::ColorDialogButton,
    size: gtk::Scale,
    x: gtk::Scale,
    y: gtk::Scale,
    done: gtk::Button,
}

impl State {
    fn side(&self) -> BuildSide {
        if self.on_dark.get() {
            self.dark.borrow().clone()
        } else {
            self.recipe.borrow().light.clone()
        }
    }

    fn change_side(self: &Rc<Self>, change: impl FnOnce(&mut BuildSide)) {
        if self.on_dark.get() {
            change(&mut self.dark.borrow_mut());
            let mut recipe = self.recipe.borrow_mut();
            if recipe.dark.is_some() {
                recipe.dark = Some(self.dark.borrow().clone());
            }
        } else {
            change(&mut self.recipe.borrow_mut().light);
        }
        self.draw();
    }

    fn draw(&self) {
        let recipe = self.recipe.borrow();
        let logo = self.logo.borrow();
        let mut problem = None;
        let mut picture = |side: &BuildSide| {
            let made = match &*logo {
                Some(logo) => self.composer.borrow().compose(side, &recipe, logo),
                None => self.composer.borrow().background(&side.background),
            };
            match made {
                Ok(svg) => Some((Source::Memory(svg.into_bytes().into()), Ink::AsDrawn)),
                Err(error) => {
                    problem = Some(error.to_string());
                    None
                }
            }
        };
        let light = picture(&recipe.light);
        let dark = recipe.dark.as_ref().and_then(&mut picture);
        for (images, picture) in self.images.iter().zip([light, dark]) {
            images.iter().for_each(|image| image.show(picture.clone()));
        }
        self.dark_slots.iter().for_each(|s| s.set_visible(recipe.dark.is_none()));
        self.hint.set_visible(logo.is_none());
        let ready = logo.is_some() && problem.is_none() && (!self.asks_name || !icon_name(&self.name).is_empty());
        self.done.set_sensitive(ready);
        self.say(problem.as_deref().unwrap_or(""));
    }

    fn say(&self, problem: &str) {
        self.problem.set_label(problem);
        self.problem.set_visible(!problem.is_empty());
    }

    /// Puts the current side's choices into the controls.
    fn show_side(self: &Rc<Self>) {
        self.updating.set(true);
        let side = self.side();
        let at = match &side.background {
            Background::Template(name) => self.composer.borrow().templates.iter().position(|t| t.name == *name),
            Background::Colors { .. } => Some(self.composer.borrow().templates.len()),
        };
        match at.and_then(|i| self.backgrounds.child_at_index(i as i32)) {
            Some(child) => self.backgrounds.select_child(&child),
            None => self.backgrounds.unselect_all(),
        }
        let (top, bottom) = self.own.borrow()[usize::from(self.on_dark.get())].clone();
        self.top.set_rgba(&color(&top));
        self.bottom.set_rgba(&color(&bottom));
        self.own_row.set_visible(matches!(side.background, Background::Colors { .. }));
        self.draw_own();
        self.one_color.set_active(side.logo_color.is_some());
        self.logo_color.set_sensitive(side.logo_color.is_some());
        self.logo_color.set_rgba(&color(side.logo_color.as_deref().unwrap_or("#ffffff")));
        self.updating.set(false);
    }

    fn draw_own(&self) {
        let (top, bottom) = self.own.borrow()[usize::from(self.on_dark.get())].clone();
        let svg = self.composer.borrow().background(&Background::Colors { top, bottom }).ok();
        self.own_image.show(svg.map(|s| (Source::Memory(s.into_bytes().into()), Ink::AsDrawn)));
    }

    /// Puts the backgrounds into the grid: the pack's, the library's with a
    /// button to take each away, one's own colors, and a tile to add more.
    fn fill_backgrounds(self: &Rc<Self>) {
        self.updating.set(true);
        while let Some(child) = self.backgrounds.first_child() {
            self.backgrounds.remove(&child);
        }
        let choice = |title: &str, image: &gtk::Widget| {
            let child = gtk::FlowBoxChild::builder().child(image).tooltip_text(title).build();
            child.update_property(&[gtk::accessible::Property::Label(title)]);
            self.backgrounds.append(&child);
            child
        };
        let templates = self.composer.borrow().templates.clone();
        for (i, template) in templates.iter().enumerate() {
            let image = IconImage::new(48);
            image.show(Some((Source::Memory(template.svg.as_bytes().into()), Ink::AsDrawn)));
            if i < self.from_pack {
                choice(&template.title, image.upcast_ref());
                continue;
            }
            let tile = gtk::Overlay::builder().child(&image).build();
            let remove = gtk::Button::builder()
                .icon_name("window-close-symbolic")
                .halign(gtk::Align::End)
                .valign(gtk::Align::Start)
                .tooltip_text(tr("Remove From Your Shapes"))
                .css_classes(["circular", "osd", "remove-shape"])
                .build();
            remove.update_property(&[gtk::accessible::Property::Label(&trf("Remove {0}", &[&template.title]))]);
            tile.add_overlay(&remove);
            let child = choice(&template.title, tile.upcast_ref());
            child.add_css_class("library-shape");
            let (s, name) = (Rc::downgrade(self), template.name.clone());
            remove.connect_clicked(move |_| {
                if let Some(s) = s.upgrade() {
                    s.remove_shape(&name);
                }
            });
        }
        choice(tr("Your Own Colors"), self.own_tile.upcast_ref());
        if self.library.is_some() {
            let add = gtk::Button::builder().icon_name("list-add-symbolic").css_classes(["flat", "add-shape"]).tooltip_text(tr("Add Shapes…")).build();
            add.update_property(&[gtk::accessible::Property::Label(tr("Add shapes"))]);
            let s = Rc::downgrade(self);
            add.connect_clicked(move |button| {
                if let Some(s) = s.upgrade() {
                    s.choose_shapes(button.upcast_ref());
                }
            });
            choice(tr("Add Shapes…"), add.upcast_ref());
        }
        self.updating.set(false);
        self.show_side();
    }

    /// Asks for SVG files to keep as shapes.
    fn choose_shapes(self: &Rc<Self>, from: &gtk::Widget) {
        let (s, window) = (self.clone(), from.root().and_downcast::<gtk::Window>());
        glib::spawn_future_local(async move {
            let filter = gtk::FileFilter::new();
            filter.set_name(Some(tr("SVG Images")));
            filter.add_mime_type("image/svg+xml");
            let filters = gio::ListStore::new::<gtk::FileFilter>();
            filters.append(&filter);
            let dialog = gtk::FileDialog::builder().title(tr("Add Shapes")).accept_label(tr("Add")).modal(true).filters(&filters).build();
            if let Ok(files) = dialog.open_multiple_future(window.as_ref()).await {
                s.add_shapes(files.iter::<gio::File>().flatten().collect()).await;
            }
        });
    }

    /// Keeps the files as shapes for every pack, and puts the side being
    /// built on the last one.
    async fn add_shapes(self: &Rc<Self>, files: Vec<gio::File>) {
        let Some(library) = self.library.clone() else { return };
        let mut added = None;
        let mut problems = Vec::new();
        for file in files {
            let name = file.basename().map(|n| n.display().to_string()).unwrap_or_default();
            let kept = match file.load_contents_future().await {
                Ok((bytes, _)) => match std::str::from_utf8(&bytes) {
                    Ok(text) => {
                        let pack: Vec<String> = self.composer.borrow().templates[..self.from_pack].iter().map(|t| t.name.clone()).collect();
                        library.add(&name, text, &pack.iter().map(String::as_str).collect::<Vec<_>>()).map_err(|e| e.to_string())
                    }
                    Err(_) => Err(tr("it isn’t an SVG").to_owned()),
                },
                Err(error) => Err(error.message().to_owned()),
            };
            match kept {
                Ok(template) => added = Some(template.name),
                Err(error) => problems.push(trf("Couldn’t add “{0}”: {1}", &[&name, &error])),
            }
        }
        self.reload_library();
        if let Some(name) = added {
            self.change_side(|side| side.background = Background::Template(name));
            self.show_side();
        }
        self.say(&problems.join("\n"));
    }

    /// Takes a shape out of the library, into the trash where there is one.
    /// A side built on it goes back to where it started.
    fn remove_shape(self: &Rc<Self>, name: &str) {
        let Some(library) = self.library.clone() else { return };
        let Some(template) = self.composer.borrow().templates.iter().find(|t| t.name == name).cloned() else { return };
        let title = template.title.clone();
        let file = gio::File::for_path(library.path(name));
        let (s, name) = (self.clone(), name.to_owned());
        glib::spawn_future_local(async move {
            let gone = match file.trash_future(glib::Priority::DEFAULT).await {
                Ok(()) => Ok(()),
                Err(_) => library.remove(&name).map_err(|e| e.to_string()),
            };
            match gone {
                Ok(()) => {
                    let uses = |side: &BuildSide| side.background == Background::Template(name.clone());
                    let light = uses(&s.recipe.borrow().light);
                    if light {
                        s.recipe.borrow_mut().light = s.defaults[0].clone();
                    }
                    if uses(&s.dark.borrow()) {
                        s.dark.replace(s.defaults[1].clone());
                        let mut recipe = s.recipe.borrow_mut();
                        if recipe.dark.is_some() {
                            recipe.dark = Some(s.defaults[1].clone());
                        }
                    }
                    s.reload_library();
                    s.draw();
                    let toast = adw::Toast::builder().title(trf("“{0}” removed from your shapes", &[&title])).button_label(tr("Undo")).build();
                    let back = Rc::downgrade(&s);
                    toast.connect_button_clicked(move |_| {
                        let Some(s) = back.upgrade() else { return };
                        match library.add(&format!("{}.svg", template.name), &template.svg, &[]) {
                            Ok(_) => s.reload_library(),
                            Err(error) => s.say(&trf("Couldn’t put “{0}” back: {1}", &[&template.title, &error])),
                        }
                    });
                    s.toasts.add_toast(toast);
                }
                Err(error) => s.say(&trf("Couldn’t remove “{0}”: {1}", &[&title, &error])),
            }
        });
    }

    /// Reads the library again and shows it.
    fn reload_library(self: &Rc<Self>) {
        {
            let mut composer = self.composer.borrow_mut();
            composer.templates.truncate(self.from_pack);
            let pack: Vec<String> = composer.templates.iter().map(|t| t.name.clone()).collect();
            let more = self.library.as_ref().map(Library::templates).unwrap_or_default();
            composer.templates.extend(more.into_iter().filter(|t| !pack.contains(&t.name)));
        }
        self.fill_backgrounds();
    }

    fn take_logo(self: &Rc<Self>, name: &str, bytes: &[u8]) {
        let taken = std::str::from_utf8(bytes).map_err(|_| tr("it isn’t an SVG").to_owned()).and_then(|text| {
            logo_canvas(text).map_err(|e| e.to_string())?;
            // Find the drawn part first, so a logo off to one side of its canvas is still centered.
            let recipe = Recipe { crop: drawn_part(text), ..self.recipe.borrow().clone() };
            self.composer.borrow().compose(&recipe.light, &recipe, text).map_err(|e| e.to_string())?;
            Ok((recipe, text.to_owned()))
        });
        match taken {
            Ok((recipe, text)) => {
                self.recipe.replace(recipe);
                self.logo.replace(Some(text));
                self.logo_row.set_subtitle(&glib::markup_escape_text(name));
                self.draw();
            }
            Err(error) => self.say(&trf("Couldn’t use “{0}”: {1}", &[&name, &error])),
        }
    }

    fn load_logo(self: &Rc<Self>, file: gio::File) {
        let this = self.clone();
        glib::spawn_future_local(async move {
            let name = file.basename().map(|n| n.display().to_string()).unwrap_or_default();
            match file.load_contents_future().await {
                Ok((bytes, _)) => this.take_logo(&name, &bytes),
                Err(error) => this.say(&trf("Couldn’t read “{0}”: {1}", &[&name, &error.message()])),
            }
        });
    }
}

/// The smallest box around what can be seen, in the logo's own units.
fn drawn_part(svg: &str) -> Option<[f64; 4]> {
    let [x, y, w, h] = logo_canvas(svg).ok()?;
    let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from(svg.as_bytes()));
    let handle = rsvg::Loader::new().read_stream(&stream, None::<&gio::File>, None::<&gio::Cancellable>).ok()?;
    let (ink, _) = rsvg::CairoRenderer::new(&handle).geometry_for_layer(None, &cairo::Rectangle::new(0.0, 0.0, w, h)).ok()?;
    let (left, top) = (ink.x().max(0.0), ink.y().max(0.0));
    let (right, bottom) = ((ink.x() + ink.width()).min(w), (ink.y() + ink.height()).min(h));
    let short = |n: f64| (n * 1000.0).round() / 1000.0;
    (right > left && bottom > top).then(|| [short(x + left), short(y + top), short(right - left), short(bottom - top)])
}

fn icon_name(entry: &adw::EntryRow) -> String {
    let text = entry.text();
    text.trim().trim_end_matches(".svg").to_owned()
}

fn color(hex: &str) -> gdk::RGBA {
    gdk::RGBA::parse(hex).unwrap_or(gdk::RGBA::WHITE)
}

fn hex(color: gdk::RGBA) -> String {
    let part = |n: f32| (n * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", part(color.red()), part(color.green()), part(color.blue()))
}

pub fn show(parent: &impl IsA<gtk::Widget>, subject: Subject, apply: impl Fn(&Built) -> Result<(), String> + 'static) {
    let apply: Apply = Box::new(apply);
    let Subject { title, mut composer, recipe, edited_since, can_be_dark, others, library } = subject;
    let start = |name: &str, (top, bottom): (&str, &str)| {
        let has = composer.templates.iter().any(|t| t.name == name);
        let own = Background::Colors { top: top.into(), bottom: bottom.into() };
        BuildSide { background: if has { Background::Template(name.into()) } else { own }, logo_color: None }
    };
    let (recipe, logo) = match recipe {
        Some((recipe, logo)) => (recipe, Some(logo)),
        None => {
            let dark = can_be_dark.then(|| start(DARK, ("#525252", "#363636")));
            (Recipe { light: start(LIGHT, ("#fdfcfc", "#f1efeb")), dark, size: SIZE, x: 0.0, y: 0.0, crop: None }, None)
        }
    };
    let dark = recipe.dark.clone().unwrap_or_else(|| start(DARK, ("#525252", "#363636")));
    let own_of = |side: &BuildSide, default: (&str, &str)| match &side.background {
        Background::Colors { top, bottom } => (top.clone(), bottom.clone()),
        Background::Template(_) => (default.0.to_owned(), default.1.to_owned()),
    };
    let own = [own_of(&recipe.light, ("#62a0ea", "#1c71d8")), own_of(&dark, ("#525252", "#363636"))];
    let defaults = [start(LIGHT, ("#fdfcfc", "#f1efeb")), start(DARK, ("#525252", "#363636"))];
    let from_pack = composer.templates.len();
    let pack_names: Vec<String> = composer.templates.iter().map(|t| t.name.clone()).collect();
    let more = library.as_ref().map(Library::templates).unwrap_or_default();
    composer.templates.extend(more.into_iter().filter(|t| !pack_names.contains(&t.name)));

    // ---- Preview
    let sides: &[(&str, &str)] = if can_be_dark { &[("light-side", n_("Light")), ("dark-side", n_("Dark"))] } else { &[("light-side", n_("Preview"))] };
    let mut images = [Vec::new(), Vec::new()];
    let mut dark_slots = Vec::new();
    let halves = gtk::Box::builder().homogeneous(true).height_request(240).vexpand(true).css_classes(["preview"]).build();
    let strip = gtk::Box::builder().homogeneous(true).css_classes(["preview"]).build();
    if !can_be_dark {
        halves.add_css_class("one");
        strip.add_css_class("one");
    }
    for (i, (class, label)) in sides.iter().enumerate() {
        let big = IconImage::new(176);
        let overlay = gtk::Overlay::builder().css_classes([*class]).child(&big).build();
        overlay.add_overlay(
            &gtk::Label::builder()
                .label(tr(label))
                .halign(gtk::Align::Start)
                .valign(gtk::Align::Start)
                .margin_start(14)
                .margin_top(12)
                .css_classes(["caption-heading"])
                .build(),
        );
        halves.append(&overlay);

        let row = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .homogeneous(true)
            .min_children_per_line(3)
            .max_children_per_line(5)
            .row_spacing(6)
            .css_classes([*class, "beside"])
            .build();
        let small = IconImage::new(48);
        let middle = others.len().min(9) / 2;
        for at in 0..=others.len().min(9) {
            if at == middle {
                row.append(&small);
            }
            if let Some(other) = others.get(at).filter(|_| at < 9) {
                let image = IconImage::new(48);
                image.show(Some((if i == 1 { other.1.clone() } else { other.0.clone() }, Ink::AsDrawn)));
                row.append(&image);
            }
        }
        strip.append(&row);
        if i == 1 {
            let slot = gtk::Label::builder().label(tr("No dark version")).css_classes(["caption"]).build();
            overlay.add_overlay(&slot);
            dark_slots.push(slot);
        }
        images[i].extend([big, small]);
    }
    let hint = gtk::Label::builder()
        .label(tr("Drop a logo here, or choose one"))
        .halign(gtk::Align::Center)
        .valign(gtk::Align::End)
        .margin_bottom(14)
        .css_classes(["osd-hint"])
        .build();
    let stage = gtk::Overlay::builder().child(&halves).build();
    stage.add_overlay(&hint);
    let left = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .hexpand(true)
        .margin_top(6)
        .margin_bottom(18)
        .margin_start(18)
        .margin_end(18)
        .build();
    left.append(&stage);
    left.append(&gtk::Label::builder().label(tr("Beside Other Icons")).xalign(0.0).margin_top(6).css_classes(["heading"]).build());
    left.append(&strip);

    // ---- Controls
    let problem = gtk::Label::builder().wrap(true).xalign(0.0).visible(false).css_classes(["error"]).build();
    let name = adw::EntryRow::builder().title(tr("Icon Name")).build();
    let logo_row =
        adw::ActionRow::builder().title(tr("Logo")).subtitle(if logo.is_some() { tr("Kept from last time") } else { tr("None yet") }).subtitle_lines(1).build();
    let choose = gtk::Button::builder().label(tr("Choose…")).valign(gtk::Align::Center).build();
    logo_row.add_suffix(&choose);
    logo_row.set_activatable_widget(Some(&choose));
    let has_dark = adw::SwitchRow::builder().title(tr("Dark Version")).active(recipe.dark.is_some()).visible(can_be_dark).build();
    let main_group = adw::PreferencesGroup::new();
    if title.is_none() {
        main_group.add(&name);
    }
    main_group.add(&logo_row);
    main_group.add(&has_dark);

    let side_tabs = gtk::Box::builder().css_classes(["linked"]).visible(recipe.dark.is_some()).build();
    let light_tab = gtk::ToggleButton::builder().label(tr("Light")).active(true).build();
    let dark_tab = gtk::ToggleButton::builder().label(tr("Dark")).group(&light_tab).build();
    side_tabs.append(&light_tab);
    side_tabs.append(&dark_tab);
    let background_header = gtk::Box::builder().spacing(12).build();
    background_header.append(&gtk::Label::builder().label(tr("Background")).hexpand(true).xalign(0.0).css_classes(["heading"]).build());
    background_header.append(&side_tabs);

    let backgrounds = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::Single)
        .homogeneous(true)
        .min_children_per_line(4)
        .max_children_per_line(6)
        .column_spacing(2)
        .row_spacing(2)
        .css_classes(["background-grid"])
        .build();
    let own_image = IconImage::new(48);
    let own_tile = gtk::Overlay::builder().child(&own_image).build();
    own_tile.add_overlay(
        &gtk::Image::builder().icon_name("color-select-symbolic").halign(gtk::Align::Center).valign(gtk::Align::Center).css_classes(["own-colors"]).build(),
    );

    let picker = |label: &str| {
        let button = gtk::ColorDialogButton::new(Some(gtk::ColorDialog::builder().with_alpha(false).title(label).build()));
        button.set_valign(gtk::Align::Center);
        button.set_tooltip_text(Some(label));
        button
    };
    let (top, bottom) = (picker(tr("Top Color")), picker(tr("Bottom Color")));
    let own_row = gtk::Box::builder().spacing(9).build();
    for (label, button) in [(tr("Top"), &top), (tr("Bottom"), &bottom)] {
        own_row.append(&gtk::Label::new(Some(label)));
        button.set_margin_end(9);
        own_row.append(button);
    }
    let one_color = adw::SwitchRow::builder().title(tr("Logo in One Color")).build();
    let logo_color = picker(tr("Logo Color"));
    one_color.add_suffix(&logo_color);
    let side_group = adw::PreferencesGroup::new();
    side_group.add(&one_color);
    let background_box = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(9).build();
    background_box.append(&background_header);
    background_box.append(&backgrounds);
    background_box.append(&own_row);
    background_box.append(&side_group);

    let scale = |min: f64, max: f64, step: f64, value: f64, label: &str| {
        let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, min, max, step);
        scale.set_value(value);
        scale.set_hexpand(true);
        scale.set_draw_value(true);
        scale.set_digits(if step < 1.0 { 1 } else { 0 });
        scale.set_value_pos(gtk::PositionType::Right);
        scale.update_property(&[gtk::accessible::Property::Label(label)]);
        scale
    };
    let size = scale(10.0, 130.0, 1.0, recipe.size * 100.0, tr("Logo size"));
    size.set_format_value_func(|_, v| format!("{v:.0}%"));
    let x = scale(-24.0, 24.0, 0.5, recipe.x, tr("Horizontal position"));
    let y = scale(-24.0, 24.0, 0.5, recipe.y, tr("Vertical position"));
    for s in [&x, &y] {
        s.set_has_origin(false);
    }
    let rows = gtk::Grid::builder().column_spacing(6).margin_start(12).margin_end(6).margin_top(6).margin_bottom(6).build();
    for (i, (label, scale)) in [(tr("Size"), &size), (tr("Across"), &x), (tr("Down"), &y)].into_iter().enumerate() {
        rows.attach(&gtk::Label::builder().label(label).xalign(0.0).build(), 0, i as i32, 1, 1);
        rows.attach(scale, 1, i as i32, 1, 1);
    }
    let rows_card = gtk::Box::builder().css_classes(["card"]).build();
    rows_card.append(&rows);
    let place_header = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    place_header.append(&gtk::Label::builder().label(tr("Logo Size and Position")).hexpand(true).xalign(0.0).css_classes(["heading"]).build());
    let reset = gtk::Button::builder().label(tr("Reset")).css_classes(["flat"]).build();
    place_header.append(&reset);
    let place_box = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
    place_box.append(&place_header);
    place_box.append(&rows_card);

    let right = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(18).margin_top(6).margin_bottom(18).margin_start(18).margin_end(18).build();
    if edited_since {
        right.append(
            &gtk::Label::builder()
                .label(tr("This icon was replaced or edited after it was built. Applying here discards those edits"))
                .wrap(true)
                .xalign(0.0)
                .css_classes(["warning"])
                .build(),
        );
    }
    right.append(&problem);
    right.append(&main_group);
    right.append(&background_box);
    right.append(&place_box);
    let right = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).width_request(350).child(&right).build();

    let toasts = adw::ToastOverlay::new();
    let cancel = gtk::Button::with_label(tr("Cancel"));
    let done = gtk::Button::builder().label(if title.is_none() { tr("Add to Pack") } else { tr("Apply") }).css_classes(["suggested-action"]).build();

    let state = Rc::new(State {
        composer: RefCell::new(composer),
        from_pack,
        library,
        defaults,
        recipe: RefCell::new(recipe),
        logo: RefCell::new(logo),
        dark: RefCell::new(dark),
        own: RefCell::new(own),
        on_dark: Cell::new(false),
        updating: Cell::new(false),
        asks_name: title.is_none(),
        images,
        dark_slots,
        hint,
        problem,
        name: name.clone(),
        logo_row,
        side_tabs: side_tabs.clone(),
        backgrounds: backgrounds.clone(),
        own_image,
        own_tile,
        toasts: toasts.clone(),
        top: top.clone(),
        bottom: bottom.clone(),
        own_row,
        one_color: one_color.clone(),
        logo_color: logo_color.clone(),
        size: size.clone(),
        x: x.clone(),
        y: y.clone(),
        done: done.clone(),
    });

    // ---- Behavior
    let s = Rc::downgrade(&state);
    name.connect_changed(move |_| {
        if let Some(s) = s.upgrade() {
            s.draw();
        }
    });
    let s = Rc::downgrade(&state);
    choose.connect_clicked(move |button| {
        let Some(s) = s.upgrade() else { return };
        let window = button.root().and_downcast::<gtk::Window>();
        glib::spawn_future_local(async move {
            let filter = gtk::FileFilter::new();
            filter.set_name(Some(tr("SVG Images")));
            filter.add_mime_type("image/svg+xml");
            let filters = gio::ListStore::new::<gtk::FileFilter>();
            filters.append(&filter);
            let dialog = gtk::FileDialog::builder().title(tr("Choose Logo")).modal(true).filters(&filters).build();
            if let Ok(file) = dialog.open_future(window.as_ref()).await {
                s.load_logo(file);
            }
        });
    });
    let target = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    let s = Rc::downgrade(&state);
    target.connect_drop(move |_, value, _, _| {
        let file = value.get::<gdk::FileList>().ok().and_then(|l| l.files().into_iter().next());
        match (s.upgrade(), file) {
            (Some(s), Some(file)) => {
                s.load_logo(file);
                true
            }
            _ => false,
        }
    });
    stage.add_controller(target);
    let (s, tab) = (Rc::downgrade(&state), light_tab.clone());
    has_dark.connect_active_notify(move |row| {
        let Some(s) = s.upgrade() else { return };
        let dark = row.is_active().then(|| s.dark.borrow().clone());
        s.side_tabs.set_visible(dark.is_some());
        s.recipe.borrow_mut().dark = dark;
        if !row.is_active() {
            tab.set_active(true);
        }
        s.draw();
    });
    let s = Rc::downgrade(&state);
    dark_tab.connect_toggled(move |tab| {
        if let Some(s) = s.upgrade() {
            s.on_dark.set(tab.is_active());
            s.show_side();
        }
    });
    let s = Rc::downgrade(&state);
    backgrounds.connect_selected_children_changed(move |grid| {
        let Some(s) = s.upgrade().filter(|s| !s.updating.get()) else { return };
        let Some(child) = grid.selected_children().first().cloned() else { return };
        let (at, count) = (child.index() as usize, s.composer.borrow().templates.len());
        // The tile for adding shapes isn't a background to be on.
        if at > count {
            s.show_side();
            s.choose_shapes(grid.upcast_ref());
            return;
        }
        let template = s.composer.borrow().templates.get(at).cloned();
        let background = match template {
            Some(template) => Background::Template(template.name.clone()),
            None => {
                let (top, bottom) = s.own.borrow()[usize::from(s.on_dark.get())].clone();
                Background::Colors { top, bottom }
            }
        };
        s.own_row.set_visible(matches!(background, Background::Colors { .. }));
        s.change_side(|side| side.background = background);
    });
    // SVG files dropped on the backgrounds become shapes of one's own.
    let target = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    let s = Rc::downgrade(&state);
    target.connect_drop(move |_, value, _, _| {
        let files = value.get::<gdk::FileList>().map(|l| l.files()).unwrap_or_default();
        let Some(s) = s.upgrade().filter(|s| s.library.is_some() && !files.is_empty()) else { return false };
        glib::spawn_future_local(async move { s.add_shapes(files).await });
        true
    });
    backgrounds.add_controller(target);
    let keys = gtk::EventControllerKey::new();
    let s = Rc::downgrade(&state);
    keys.connect_key_pressed(move |_, key, _, _| {
        let Some(s) = s.upgrade() else { return glib::Propagation::Proceed };
        let at = s.backgrounds.selected_children().first().map(|c| c.index() as usize);
        let name = at.filter(|i| *i >= s.from_pack).and_then(|i| s.composer.borrow().templates.get(i).map(|t| t.name.clone()));
        match name {
            Some(name) if key == gdk::Key::Delete || key == gdk::Key::KP_Delete => {
                s.remove_shape(&name);
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        }
    });
    backgrounds.add_controller(keys);
    for button in [&top, &bottom] {
        let s = Rc::downgrade(&state);
        button.connect_rgba_notify(move |_| {
            let Some(s) = s.upgrade().filter(|s| !s.updating.get()) else { return };
            let (top, bottom) = (hex(s.top.rgba()), hex(s.bottom.rgba()));
            s.own.borrow_mut()[usize::from(s.on_dark.get())] = (top.clone(), bottom.clone());
            s.draw_own();
            s.change_side(|side| side.background = Background::Colors { top, bottom });
        });
    }
    let s = Rc::downgrade(&state);
    let recolor = move || {
        let Some(s) = s.upgrade().filter(|s| !s.updating.get()) else { return };
        let on = s.one_color.is_active();
        s.logo_color.set_sensitive(on);
        s.change_side(|side| side.logo_color = on.then(|| hex(s.logo_color.rgba())));
    };
    let again = recolor.clone();
    one_color.connect_active_notify(move |_| recolor());
    logo_color.connect_rgba_notify(move |_| again());
    for scale in [&size, &x, &y] {
        let s = Rc::downgrade(&state);
        scale.connect_value_changed(move |_| {
            let Some(s) = s.upgrade() else { return };
            let half = |v: f64| (v * 2.0).round() / 2.0;
            {
                let mut recipe = s.recipe.borrow_mut();
                recipe.size = s.size.value().round() / 100.0;
                (recipe.x, recipe.y) = (half(s.x.value()), half(s.y.value()));
            }
            s.draw();
        });
    }
    let s = Rc::downgrade(&state);
    reset.connect_clicked(move |_| {
        if let Some(s) = s.upgrade() {
            s.size.set_value(SIZE * 100.0);
            s.x.set_value(0.0);
            s.y.set_value(0.0);
        }
    });

    // ---- The dialog
    let body = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    body.append(&left);
    body.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    body.append(&right);
    let header = adw::HeaderBar::builder().show_end_title_buttons(false).show_start_title_buttons(false).build();
    let heading = if title.is_none() { tr("New Icon") } else { tr("Build Icon") };
    header.set_title_widget(Some(&adw::WindowTitle::new(heading, title.as_deref().unwrap_or(""))));
    header.pack_start(&cancel);
    header.pack_end(&done);
    let view = adw::ToolbarView::builder().content(&gtk::ScrolledWindow::builder().child(&body).build()).build();
    view.add_top_bar(&header);
    toasts.set_child(Some(&view));
    let dialog = adw::Dialog::builder().title(heading).content_width(1060).content_height(720).width_request(340).height_request(300).child(&toasts).build();
    let narrow = adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 860sp").expect("a fixed condition"));
    narrow.add_setter(&body, "orientation", Some(&gtk::Orientation::Vertical.to_value()));
    dialog.add_breakpoint(narrow);
    let d = dialog.downgrade();
    cancel.connect_clicked(move |_| {
        if let Some(d) = d.upgrade() {
            d.close();
        }
    });
    let (d, s) = (dialog.downgrade(), Rc::downgrade(&state));
    done.connect_clicked(move |_| {
        let Some(s) = s.upgrade() else { return };
        let Some(logo) = s.logo.borrow().clone() else { return };
        let name = s.asks_name.then(|| icon_name(&s.name));
        let library = s.composer.borrow().templates[s.from_pack..].to_vec();
        let built = Built { name, recipe: s.recipe.borrow().clone(), logo, library };
        match (apply(&built), d.upgrade()) {
            (Ok(()), Some(d)) => drop(d.close()),
            (Err(error), _) => s.say(&error),
            _ => {}
        }
    });
    // The widgets only hold the state weakly, so the dialog keeps it alive.
    let keep = RefCell::new(Some(state.clone()));
    dialog.connect_closed(move |_| drop(keep.take()));
    state.fill_backgrounds();
    state.draw();
    dialog.present(Some(parent));
}
