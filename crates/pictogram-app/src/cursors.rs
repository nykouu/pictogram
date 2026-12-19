//! Cursors: what the grid shows of them, and the widget that draws one.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    sync::Arc,
};

use adw::subclass::prelude::*;
use gtk::{gdk, gio, glib, graphene, gsk, pango, prelude::*};
use pictogram_core::{CursorDrawing, CursorPicture, Pack, STANDARD_CURSORS};

use crate::tile::Sides;

#[derive(Clone, Debug, PartialEq)]
pub struct CursorEntry {
    /// The cursor's own name, or for one the pack lacks, the usual name.
    pub name: String,
    pub title: String,
    pub aliases: Vec<String>,
    pub in_pack: bool,
    /// Its SVG drawings are there, so it can be drawn anew at any size.
    pub has_svg: bool,
    pub unsaved: bool,
    pub drawing: Option<Arc<CursorDrawing>>,
    /// Why it couldn't be read, if it couldn't.
    pub problem: Option<String>,
    /// Other usual names, for one the pack lacks.
    pub usual_aliases: Vec<String>,
    search: String,
}

impl CursorEntry {
    pub fn names(&self) -> usize {
        self.aliases.len() + 1
    }

    pub fn matches(&self, query: &str) -> bool {
        query.split_whitespace().all(|word| self.search.contains(word))
    }

    pub fn animated(&self) -> bool {
        self.drawing.as_ref().is_some_and(|d| d.frames.len() > 1)
    }
}

/// The usual cursor that one of these names is, with its title.
/// The cursor's own name counts first, since packs link the other names differently.
fn standard(names: &[&str]) -> Option<(&'static str, &'static str, &'static [&'static str])> {
    names.iter().find_map(|n| STANDARD_CURSORS.into_iter().find(|(name, _, others)| name == n || others.contains(n)))
}

/// The pack's cursors, then the usual ones it doesn't have.
pub fn build(pack: &Pack, old: &[CursorEntry]) -> Vec<CursorEntry> {
    let unsaved = pack.unsaved_cursors();
    // Reading a cursor can mean unpacking a large file, so pictures of ones
    // that haven't changed are kept.
    let known: HashMap<&str, &CursorEntry> = old.iter().filter(|e| e.in_pack && !e.unsaved).map(|e| (e.name.as_str(), e)).collect();
    let cursors = pack.cursors();
    let mut entries = Vec::new();
    for cursor in &cursors {
        let all: Vec<&str> = std::iter::once(cursor.name.as_str()).chain(cursor.aliases.iter().map(String::as_str)).collect();
        let is_unsaved = all.iter().any(|n| unsaved.contains(*n));
        let kept = known.get(cursor.name.as_str()).filter(|e| !is_unsaved && e.aliases == cursor.aliases && e.has_svg == cursor.has_svg);
        let (drawing, problem) = match kept {
            Some(e) => (e.drawing.clone(), e.problem.clone()),
            None => match pack.cursor_drawing(&cursor.name) {
                Ok(d) => (Some(Arc::new(d)), None),
                Err(e) => (None, Some(e.to_string())),
            },
        };
        let title = standard(&all).map_or_else(|| cursor.name.clone(), |(_, title, _)| title.to_owned());
        entries.push(CursorEntry {
            search: format!("{} {}", title.to_lowercase(), all.join(" ").to_lowercase()),
            name: cursor.name.clone(),
            title,
            aliases: cursor.aliases.clone(),
            in_pack: true,
            has_svg: cursor.has_svg,
            unsaved: is_unsaved,
            drawing,
            problem,
            usual_aliases: Vec::new(),
        });
    }
    let has = |n: &str| cursors.iter().any(|c| c.name == n || c.aliases.iter().any(|a| a == n));
    for (name, title, others) in STANDARD_CURSORS {
        if has(name) || others.iter().any(|o| has(o)) {
            continue;
        }
        entries.push(CursorEntry {
            search: format!("{} {name} {}", title.to_lowercase(), others.join(" ")),
            name: name.to_owned(),
            title: title.to_owned(),
            aliases: Vec::new(),
            in_pack: false,
            has_svg: false,
            unsaved: false,
            drawing: None,
            problem: None,
            usual_aliases: others.iter().map(|o| (*o).to_owned()).collect(),
        });
    }
    // The usual ones in their usual order, as people know them.
    let rank = |e: &CursorEntry| STANDARD_CURSORS.iter().position(|(n, _, _)| *n == e.name).unwrap_or(usize::MAX);
    entries.sort_by_cached_key(|e| (!e.in_pack, rank(e), e.name.clone()));
    entries
}

// ---- The item the grid holds

mod item {
    use super::*;
    use std::sync::OnceLock;

    #[derive(Default)]
    pub struct CursorItem {
        pub entry: RefCell<Option<CursorEntry>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for CursorItem {
        const NAME: &'static str = "PictogramCursorItem";
        type Type = super::CursorItem;
    }

    impl ObjectImpl for CursorItem {
        fn signals() -> &'static [glib::subclass::Signal] {
            static SIGNALS: OnceLock<Vec<glib::subclass::Signal>> = OnceLock::new();
            SIGNALS.get_or_init(|| vec![glib::subclass::Signal::builder("changed").build()])
        }
    }
}

glib::wrapper! {
    pub struct CursorItem(ObjectSubclass<item::CursorItem>);
}

impl CursorItem {
    pub fn new(entry: CursorEntry) -> Self {
        let item: Self = glib::Object::new();
        item.imp().entry.replace(Some(entry));
        item
    }

    pub fn entry(&self) -> std::cell::Ref<'_, CursorEntry> {
        std::cell::Ref::map(self.imp().entry.borrow(), |e| e.as_ref().expect("set when it was made"))
    }

    pub fn update(&self, entry: CursorEntry) {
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

/// Puts `entries` in `store`, keeping items that are there, so the grid and
/// the selection stay where they are.
pub fn update_store(store: &gio::ListStore, entries: Vec<CursorEntry>) {
    let old: Vec<CursorItem> = (0..store.n_items()).filter_map(|i| store.item(i).and_downcast()).collect();
    let same = old.len() == entries.len() && old.iter().zip(&entries).all(|(i, e)| i.entry().name == e.name && i.entry().in_pack == e.in_pack);
    if same {
        old.iter().zip(entries).for_each(|(item, entry)| item.update(entry));
        return;
    }
    let mut known: HashMap<(String, bool), CursorItem> = old.into_iter().map(|i| ((i.entry().name.clone(), i.entry().in_pack), i.clone())).collect();
    let items: Vec<CursorItem> = entries
        .into_iter()
        .map(|e| match known.remove(&(e.name.clone(), e.in_pack)) {
            Some(item) => {
                item.update(e);
                item
            }
            None => CursorItem::new(e),
        })
        .collect();
    store.splice(0, store.n_items(), &items);
}

// ---- Drawing a cursor

/// One frame, drawn for `scale` screen pixels to each pixel of the picture.
fn texture(picture: &CursorPicture, canvas: (f64, f64), scale: f64) -> Option<gdk::Texture> {
    match picture {
        CursorPicture::Pixels { width, height, rgba } => {
            let bytes = glib::Bytes::from(&rgba[..]);
            let texture = gdk::MemoryTexture::new(*width as i32, *height as i32, gdk::MemoryFormat::R8g8b8a8, &bytes, *width as usize * 4);
            Some(texture.upcast())
        }
        CursorPicture::Svg(svg) => {
            let (w, h) = (((canvas.0 * scale).ceil() as i32).clamp(1, 4096), ((canvas.1 * scale).ceil() as i32).clamp(1, 4096));
            let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h).ok()?;
            {
                let cr = cairo::Context::new(&surface).ok()?;
                // Read from memory and without a base address, so it can't pull in other files.
                let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from(&svg[..]));
                let handle = rsvg::Loader::new().read_stream(&stream, None::<&gio::File>, None::<&gio::Cancellable>).ok()?;
                let area = cairo::Rectangle::new(0.0, 0.0, f64::from(w), f64::from(h));
                rsvg::CairoRenderer::new(&handle).render_document(&cr, &area).ok()?;
            }
            surface.flush();
            let stride = surface.stride() as usize;
            let data = surface.data().ok()?.to_vec();
            let bytes = glib::Bytes::from_owned(data);
            Some(gdk::MemoryTexture::new(w, h, gdk::MemoryFormat::B8g8r8a8Premultiplied, &bytes, stride).upcast())
        }
    }
}

mod view {
    use super::*;
    use std::sync::OnceLock;

    #[derive(Default)]
    pub struct CursorView {
        pub size: Cell<i32>,
        pub drawing: RefCell<Option<Arc<CursorDrawing>>>,
        pub canvas: Cell<(f64, f64)>,
        pub frames: RefCell<HashMap<usize, Option<gdk::Texture>>>,
        /// Screen pixels per picture pixel the frames were drawn for.
        pub drawn_for: Cell<f64>,
        pub frame: Cell<usize>,
        pub animate: Cell<bool>,
        pub show_hotspot: Cell<bool>,
        pub started: Cell<Option<i64>>,
        pub tick: RefCell<Option<gtk::TickCallbackId>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for CursorView {
        const NAME: &'static str = "PictogramCursorView";
        type Type = super::CursorView;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for CursorView {
        fn signals() -> &'static [glib::subclass::Signal] {
            static SIGNALS: OnceLock<Vec<glib::subclass::Signal>> = OnceLock::new();
            SIGNALS.get_or_init(|| {
                vec![glib::subclass::Signal::builder("picked").param_types([f64::static_type(), f64::static_type()]).build()]
            })
        }

        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            obj.connect_scale_factor_notify(|view| view.imp().frames.borrow_mut().clear());
            obj.connect_map(|view| view.update_ticking());
            obj.connect_unmap(|view| view.stop_ticking());
            let click = gtk::GestureClick::new();
            let view = obj.downgrade();
            click.connect_released(move |_, _, x, y| {
                if let Some(view) = view.upgrade() {
                    view.pick(x, y);
                }
            });
            obj.add_controller(click);
        }

        fn dispose(&self) {
            if let Some(tick) = self.tick.take() {
                tick.remove();
            }
        }
    }

    impl WidgetImpl for CursorView {
        fn measure(&self, _: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            (self.size.get(), self.size.get(), -1, -1)
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            self.obj().draw(snapshot);
        }
    }
}

glib::wrapper! {
    /// A cursor, large enough to see. It can play its frames, show where it
    /// clicks and take a click as the new place for that.
    pub struct CursorView(ObjectSubclass<view::CursorView>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl CursorView {
    pub fn new(size: i32, animate: bool, show_hotspot: bool) -> Self {
        let view: Self = glib::Object::builder()
            .property("halign", gtk::Align::Center)
            .property("valign", gtk::Align::Center)
            .property("accessible-role", gtk::AccessibleRole::Presentation)
            .build();
        let imp = view.imp();
        imp.size.set(size);
        imp.animate.set(animate);
        imp.show_hotspot.set(show_hotspot);
        if show_hotspot {
            view.set_cursor_from_name(Some("crosshair"));
        }
        view
    }

    pub fn show(&self, drawing: Option<Arc<CursorDrawing>>) {
        let imp = self.imp();
        let same = match (&*imp.drawing.borrow(), &drawing) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || **a == **b,
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        imp.canvas.set(drawing.as_ref().map_or((1.0, 1.0), |d| d.canvas()));
        imp.drawing.replace(drawing);
        imp.frames.borrow_mut().clear();
        imp.frame.set(0);
        imp.started.set(None);
        self.update_ticking();
        self.queue_draw();
    }

    pub fn connect_picked(&self, f: impl Fn(f64, f64) + 'static) {
        self.connect_local("picked", false, move |args| {
            f(args[1].get().expect("a number"), args[2].get().expect("a number"));
            None
        });
    }

    /// Picture pixels to screen pixels, and where the picture starts.
    fn layout(&self) -> (f64, f64, f64) {
        let size = f64::from(self.imp().size.get());
        let (w, h) = self.imp().canvas.get();
        let scale = size / w.max(h).max(1.0);
        let (x, y) = ((f64::from(self.width()) - w * scale) / 2.0, (f64::from(self.height()) - h * scale) / 2.0);
        (scale, x, y)
    }

    fn pick(&self, x: f64, y: f64) {
        let imp = self.imp();
        if !imp.show_hotspot.get() || imp.drawing.borrow().is_none() {
            return;
        }
        let (scale, ox, oy) = self.layout();
        let (w, h) = imp.canvas.get();
        let (px, py) = (((x - ox) / scale).clamp(0.0, w), ((y - oy) / scale).clamp(0.0, h));
        // Whole picture pixels: a hotspot between them helps nobody.
        self.emit_by_name::<()>("picked", &[&px.floor(), &py.floor()]);
    }

    fn update_ticking(&self) {
        let imp = self.imp();
        let moves = imp.animate.get() && imp.drawing.borrow().as_ref().is_some_and(|d| d.frames.len() > 1);
        if !moves || !self.is_mapped() {
            return self.stop_ticking();
        }
        if imp.tick.borrow().is_some() {
            return;
        }
        let id = self.add_tick_callback(|view, clock| {
            view.advance(clock.frame_time());
            glib::ControlFlow::Continue
        });
        imp.tick.replace(Some(id));
    }

    fn stop_ticking(&self) {
        if let Some(tick) = self.imp().tick.take() {
            tick.remove();
        }
    }

    fn advance(&self, now: i64) {
        let imp = self.imp();
        let Some(drawing) = imp.drawing.borrow().clone() else { return };
        let start = *imp.started.get().get_or_insert(now);
        imp.started.set(Some(start));
        let total: u64 = drawing.frames.iter().map(|(_, d)| u64::from((*d).max(10))).sum();
        let mut at = ((now - start) / 1000).max(0) as u64 % total.max(1);
        let mut frame = 0;
        for (i, (_, delay)) in drawing.frames.iter().enumerate() {
            let d = u64::from((*delay).max(10));
            if at < d {
                frame = i;
                break;
            }
            at -= d;
        }
        if frame != imp.frame.get() {
            imp.frame.set(frame);
            self.queue_draw();
        }
    }

    fn draw(&self, snapshot: &gtk::Snapshot) {
        let imp = self.imp();
        let Some(drawing) = imp.drawing.borrow().clone() else { return };
        let (scale, x, y) = self.layout();
        let device = scale * f64::from(self.scale_factor());
        if (imp.drawn_for.get() - device).abs() > 1e-6 {
            imp.frames.borrow_mut().clear();
            imp.drawn_for.set(device);
        }
        let frame = imp.frame.get().min(drawing.frames.len().saturating_sub(1));
        let canvas = imp.canvas.get();
        let texture = imp
            .frames
            .borrow_mut()
            .entry(frame)
            .or_insert_with(|| drawing.frames.get(frame).and_then(|(p, _)| texture(p, canvas, device)))
            .clone();
        let (w, h) = (canvas.0 * scale, canvas.1 * scale);
        let rect = graphene::Rect::new(x as f32, y as f32, w as f32, h as f32);
        if let Some(texture) = texture {
            // Pixels stay sharp when a small Xcursor picture is shown large.
            let pixels = matches!(drawing.frames[frame].0, CursorPicture::Pixels { .. }) && scale >= 2.0;
            let filter = if pixels { gsk::ScalingFilter::Nearest } else { gsk::ScalingFilter::Linear };
            snapshot.append_scaled_texture(&texture, filter, &rect);
        }
        if imp.show_hotspot.get() {
            let (hx, hy) = ((x + drawing.hotspot.0 * scale) as f32, (y + drawing.hotspot.1 * scale) as f32);
            let accent = gdk::RGBA::new(0.21, 0.52, 0.89, 1.0);
            let line = |sx: f32, sy: f32, w: f32, h: f32, color: &gdk::RGBA| snapshot.append_color(color, &graphene::Rect::new(sx, sy, w, h));
            let white = gdk::RGBA::WHITE;
            // White behind the blue, so it shows on any color.
            for (c, t) in [(&white, 3.0f32), (&accent, 1.0)] {
                line(hx - 9.0, hy - t / 2.0, 6.0, t, c);
                line(hx + 3.0, hy - t / 2.0, 6.0, t, c);
                line(hx - t / 2.0, hy - 9.0, t, 6.0, c);
                line(hx - t / 2.0, hy + 3.0, t, 6.0, c);
            }
            let dot = gsk::RoundedRect::from_rect(graphene::Rect::new(hx - 2.0, hy - 2.0, 4.0, 4.0), 2.0);
            snapshot.push_rounded_clip(&dot);
            snapshot.append_color(&accent, &graphene::Rect::new(hx - 2.0, hy - 2.0, 4.0, 4.0));
            snapshot.pop();
        }
    }
}

// ---- A cursor in the grid

mod tile {
    use super::*;

    pub struct CursorTile {
        pub halves: gtk::Box,
        pub light: gtk::Overlay,
        pub dark: gtk::Overlay,
        pub light_view: CursorView,
        pub dark_view: CursorView,
        pub empty: gtk::Image,
        pub dark_empty: gtk::Image,
        pub dot: gtk::Box,
        pub title: gtk::Label,
        pub subtitle: gtk::Label,
        pub item: RefCell<Option<(CursorItem, glib::SignalHandlerId)>>,
        pub sides: Cell<Sides>,
    }

    impl Default for CursorTile {
        fn default() -> Self {
            let label = |class: &str| {
                gtk::Label::builder().ellipsize(pango::EllipsizeMode::End).css_classes([class]).max_width_chars(1).hexpand(true).build()
            };
            let empty = || {
                gtk::Image::builder()
                    .icon_name("list-add-symbolic")
                    .halign(gtk::Align::Center)
                    .valign(gtk::Align::Center)
                    .css_classes(["empty-slot"])
                    .build()
            };
            Self {
                halves: gtk::Box::builder().homogeneous(true).css_classes(["halves"]).build(),
                light: gtk::Overlay::builder().css_classes(["light-side"]).build(),
                dark: gtk::Overlay::builder().css_classes(["dark-side"]).build(),
                light_view: CursorView::new(48, false, false),
                dark_view: CursorView::new(48, false, false),
                empty: empty(),
                dark_empty: empty(),
                sides: Cell::default(),
                dot: gtk::Box::builder().halign(gtk::Align::Start).valign(gtk::Align::Start).css_classes(["unsaved-dot"]).build(),
                title: label("heading"),
                subtitle: label("caption"),
                item: RefCell::default(),
            }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for CursorTile {
        const NAME: &'static str = "PictogramCursorTile";
        type Type = super::CursorTile;
        type ParentType = gtk::Box;
    }

    impl ObjectImpl for CursorTile {
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            obj.set_orientation(gtk::Orientation::Vertical);
            obj.set_css_classes(&["card", "tile"]);
            for (side, view) in [(&self.light, &self.light_view), (&self.dark, &self.dark_view)] {
                side.set_height_request(88);
                side.set_child(Some(view));
                self.halves.append(side);
            }
            self.light.add_overlay(&self.empty);
            self.dark.add_overlay(&self.dark_empty);
            self.light.add_overlay(&self.dot);
            let text = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(2)
                .margin_top(9)
                .margin_bottom(10)
                .margin_start(8)
                .margin_end(8)
                .build();
            self.subtitle.add_css_class("dim-label");
            self.subtitle.add_css_class("numeric");
            text.append(&self.title);
            text.append(&self.subtitle);
            obj.append(&self.halves);
            obj.append(&text);
        }
    }

    impl WidgetImpl for CursorTile {}
    impl BoxImpl for CursorTile {}
}

glib::wrapper! {
    pub struct CursorTile(ObjectSubclass<tile::CursorTile>) @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

impl Default for CursorTile {
    fn default() -> Self {
        glib::Object::builder().property("width-request", 156).build()
    }
}

impl CursorTile {
    pub fn bind(&self, item: &CursorItem, sides: Sides) {
        self.unbind();
        let tile = self.downgrade();
        let handler = item.connect_changed(move |_| {
            if let Some(tile) = tile.upgrade() {
                tile.update();
            }
        });
        self.imp().item.replace(Some((item.clone(), handler)));
        self.set_sides(sides);
        self.update();
    }

    pub fn unbind(&self) {
        if let Some((item, handler)) = self.imp().item.take() {
            item.disconnect(handler);
        }
        self.imp().light_view.show(None);
        self.imp().dark_view.show(None);
    }

    pub fn set_sides(&self, sides: Sides) {
        let imp = self.imp();
        imp.sides.set(sides);
        imp.light.set_visible(sides != Sides::Dark);
        imp.dark.set_visible(sides != Sides::Light);
        if sides == Sides::Both {
            imp.halves.remove_css_class("one");
        } else {
            imp.halves.add_css_class("one");
        }
        self.update();
    }

    fn update(&self) {
        let imp = self.imp();
        let Some(item) = imp.item.borrow().as_ref().map(|(item, _)| item.clone()) else { return };
        let entry = item.entry();
        imp.light_view.show(entry.drawing.clone());
        imp.dark_view.show(entry.drawing.clone());
        imp.empty.set_visible(!entry.in_pack);
        // The light half holds the mark, so it moves over when only the dark one shows.
        imp.dark_empty.set_visible(!entry.in_pack && imp.sides.get() == Sides::Dark);
        imp.dot.set_visible(entry.unsaved);
        imp.title.set_label(&entry.title);
        imp.title.set_tooltip_text(Some(&entry.title));
        imp.subtitle.set_label(&match (entry.in_pack, entry.problem.is_some(), entry.drawing.as_ref().map_or(0, |d| d.frames.len())) {
            (false, _, _) => "Not in pack".to_owned(),
            (_, true, _) => "Can’t be read".to_owned(),
            (_, _, n) if n > 1 => format!("{} · {n} frames", names(entry.names())),
            _ => names(entry.names()),
        });
    }
}

fn names(n: usize) -> String {
    if n == 1 { "1 name".to_owned() } else { format!("{n} names") }
}
