//! Choosing which colors of an icon follow the accent, with every accent shown.

use pictogram_core::{n_, tr, trf};
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    rc::Rc,
};

use adw::prelude::*;
use gtk::{cairo, glib};
use pictogram_core::{colors, hue_and_saturation, matching_colors, recolor, Accent, AccentRule, HueRange, Source, ACCENTS};

use crate::{icon_image::IconImage, render::Ink};

pub struct Subject {
    pub title: String,
    /// The icon's file name without its extension.
    pub name: String,
    pub is_app: bool,
    /// Folders exist only as accent versions, so theirs can't be turned off.
    pub can_be_off: bool,
    pub light: String,
    pub dark: Option<String>,
    /// Accents this pack has.
    pub accents: Vec<String>,
    pub rule: AccentRule,
}

const DEFAULT: HueRange = HueRange { from: 195.0, to: 240.0, saturation: 0.4 };
const METHODS: [&str; 3] = [n_("Hue Range"), n_("Color Swap"), n_("Off")];

struct State {
    subject: Subject,
    method: Cell<u32>,
    range: Cell<HueRange>,
    shown: Cell<usize>,
    updating: Cell<bool>,
    big: [IconImage; 2],
    small: Vec<(&'static Accent, IconImage, IconImage)>,
    swatches: gtk::FlowBox,
    bar: gtk::DrawingArea,
    from: gtk::Scale,
    to: gtk::Scale,
    saturation: gtk::Scale,
    range_box: gtk::Widget,
    note: gtk::Label,
    count: gtk::Label,
    shown_label: gtk::Label,
    all_colors: Vec<String>,
    timer: RefCell<Option<glib::SourceId>>,
}

impl State {
    fn rule(&self) -> AccentRule {
        match self.method.get() {
            0 => AccentRule::Hue(self.range.get()),
            1 => AccentRule::Swap,
            _ => AccentRule::Off,
        }
    }

    fn picture(&self, svg: &str, accent: &Accent) -> Option<(Source, Ink)> {
        let text = recolor(svg, self.rule(), accent, &self.subject.name, self.subject.is_app);
        Some((Source::Memory(text.into_bytes().into()), Ink::AsDrawn))
    }

    fn show_big(&self) {
        let Some((accent, ..)) = self.small.get(self.shown.get()) else { return };
        self.big[0].show(self.picture(&self.subject.light, accent));
        self.big[1].show(self.subject.dark.as_ref().and_then(|svg| self.picture(svg, accent)));
        self.shown_label.set_label(&trf("{0} shown above", &[&capital(accent.name)]));
    }

    fn show_all(&self) {
        for (accent, light, dark) in &self.small {
            light.show(self.picture(&self.subject.light, accent));
            dark.show(self.subject.dark.as_ref().and_then(|svg| self.picture(svg, accent)));
        }
    }

    /// Puts the choices on screen: at once what is cheap, and the nine small
    /// versions a moment later, so that dragging a slider stays smooth.
    fn update(self: &Rc<Self>) {
        let rule = self.rule();
        self.range_box.set_visible(self.method.get() == 0);
        self.bar.queue_draw();
        let mut changing: HashSet<String> = matching_colors(&self.subject.light, rule).into_iter().collect();
        if let Some(dark) = &self.subject.dark {
            changing.extend(matching_colors(dark, rule));
        }
        let mut i = 0;
        while let Some(child) = self.swatches.child_at_index(i) {
            let on = self.all_colors.get(i as usize).is_some_and(|c| changing.contains(c));
            child.set_opacity(if on { 1.0 } else { 0.35 });
            if on {
                child.add_css_class("following");
            } else {
                child.remove_css_class("following");
            }
            i += 1;
        }
        self.count.set_label(&trf("{0} of {1}", &[&changing.len(), &self.all_colors.len()]));
        self.note.set_label(match rule {
            AccentRule::Hue(_) if changing.is_empty() => tr("No color is in this range. Click one below to use it"),
            AccentRule::Hue(_) => tr("Every color in this range shifts to the accent. The rest stays as drawn"),
            AccentRule::Swap if changing.is_empty() => tr("This icon has none of the accent shades. Try a hue range"),
            AccentRule::Swap => tr("Only the accent’s own shades are exchanged. Best for folders"),
            AccentRule::Off => tr("This icon looks the same with every accent. Click a color below to let it follow"),
        });
        self.show_big();
        if let Some(old) = self.timer.take() {
            old.remove();
        }
        let this = Rc::downgrade(self);
        let source = glib::timeout_add_local_once(std::time::Duration::from_millis(120), move || {
            if let Some(this) = this.upgrade() {
                this.timer.take();
                this.show_all();
            }
        });
        self.timer.replace(Some(source));
    }

    fn set_range(self: &Rc<Self>, range: HueRange) {
        self.updating.set(true);
        self.range.set(range);
        self.from.set_value(range.from);
        self.to.set_value(range.to);
        self.saturation.set_value(range.saturation * 100.0);
        self.updating.set(false);
        self.update();
    }
}

/// Shows the dialog. `apply` gets the rule when it is accepted.
pub fn show(parent: &impl IsA<gtk::Widget>, subject: Subject, apply: impl Fn(AccentRule) + 'static) {
    let (method, range) = match subject.rule {
        AccentRule::Hue(range) => (0, range),
        AccentRule::Swap => (1, DEFAULT),
        AccentRule::Off => (2, DEFAULT),
    };
    let mut all_colors = colors(&subject.light);
    if let Some(dark) = &subject.dark {
        all_colors.extend(colors(dark));
    }
    // Greys can't follow an accent, so they would only be clutter.
    let mut known = HashSet::new();
    all_colors.retain(|c| hue_and_saturation(c).1 > 0.12 && known.insert(c.clone()));
    all_colors.sort_by(|a, b| hue_and_saturation(a).0.total_cmp(&hue_and_saturation(b).0));

    // ---- Preview
    let big = [IconImage::new(160), IconImage::new(160)];
    let halves = gtk::Box::builder().homogeneous(true).height_request(230).vexpand(true).css_classes(["preview"]).build();
    for (image, class, label) in [(&big[0], "light-side", tr("Light")), (&big[1], "dark-side", tr("Dark"))] {
        let side = gtk::Overlay::builder().css_classes([class]).child(image).build();
        let label = gtk::Label::builder()
            .label(label)
            .halign(gtk::Align::Start)
            .valign(gtk::Align::Start)
            .margin_start(14)
            .margin_top(12)
            .css_classes(["caption-heading"])
            .build();
        side.add_overlay(&label);
        if class == "dark-side" && subject.dark.is_none() {
            side.add_overlay(&gtk::Label::builder().label(tr("No dark version")).css_classes(["caption"]).build());
        }
        halves.append(&side);
    }

    let grid = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::Single)
        .min_children_per_line(3)
        .max_children_per_line(9)
        .column_spacing(2)
        .row_spacing(2)
        .homogeneous(true)
        .css_classes(["accent-grid"])
        .build();
    let mut small = Vec::new();
    for accent in ACCENTS.iter().filter(|a| subject.accents.iter().any(|n| n == a.name)) {
        let (light, dark) = (IconImage::new(44), IconImage::new(44));
        let tile = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["card", "tile"]).width_request(64).build();
        let sides = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["stacked-sides"]).build();
        for (image, class) in [(&light, "light-side"), (&dark, "dark-side")] {
            let side = gtk::Box::builder().height_request(60).css_classes([class]).build();
            image.set_hexpand(true);
            side.append(image);
            sides.append(&side);
        }
        tile.append(&sides);
        tile.append(&gtk::Label::builder().label(capital(accent.name)).css_classes(["caption"]).margin_top(6).margin_bottom(7).build());
        grid.append(&tile);
        small.push((accent, light, dark));
    }
    let shown_label = gtk::Label::builder().css_classes(["dim-label"]).build();
    let accents_header = gtk::Box::builder().spacing(12).build();
    accents_header.append(&gtk::Label::builder().label(tr("All Accents")).hexpand(true).xalign(0.0).css_classes(["heading"]).build());
    accents_header.append(&shown_label);

    let left = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .hexpand(true)
        .margin_top(6)
        .margin_bottom(18)
        .margin_start(18)
        .margin_end(18)
        .build();
    left.append(&halves);
    left.append(&accents_header);
    left.append(&grid);

    // ---- Controls
    let names: Vec<&str> = METHODS[..if subject.can_be_off { 3 } else { 2 }].iter().map(|m| tr(m)).collect();
    let methods = adw::ComboRow::builder().title(tr("Follow Accent")).model(&gtk::StringList::new(&names)).selected(method).build();
    let method_group = adw::PreferencesGroup::new();
    method_group.add(&methods);
    let note = gtk::Label::builder().wrap(true).xalign(0.0).css_classes(["dim-label", "caption"]).margin_start(3).margin_end(3).build();

    let scale = |max: f64, value: f64, label: &str| {
        let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, max, 1.0);
        scale.set_value(value);
        scale.set_hexpand(true);
        scale.set_draw_value(true);
        scale.set_value_pos(gtk::PositionType::Right);
        scale.update_property(&[gtk::accessible::Property::Label(label)]);
        scale
    };
    let from = scale(360.0, range.from, tr("First hue"));
    let to = scale(360.0, range.to, tr("Last hue"));
    let saturation = scale(100.0, range.saturation * 100.0, tr("Least saturation"));
    from.set_format_value_func(|_, v| format!("{v:.0}°"));
    to.set_format_value_func(|_, v| format!("{v:.0}°"));
    saturation.set_format_value_func(|_, v| format!("{v:.0}%"));
    let bar = gtk::DrawingArea::builder().content_height(34).margin_start(12).margin_end(12).margin_top(12).build();
    let rows = gtk::Grid::builder().column_spacing(6).margin_start(12).margin_end(6).margin_top(6).margin_bottom(6).build();
    for (i, (label, scale)) in [(tr("From"), &from), (tr("To"), &to), (tr("Saturation"), &saturation)].into_iter().enumerate() {
        rows.attach(&gtk::Label::builder().label(label).xalign(0.0).build(), 0, i as i32, 1, 1);
        rows.attach(scale, 1, i as i32, 1, 1);
    }
    let range_box = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["card"]).build();
    range_box.append(&bar);
    range_box.append(&rows);

    let swatches = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .max_children_per_line(6)
        .min_children_per_line(4)
        .column_spacing(4)
        .row_spacing(4)
        .homogeneous(true)
        .build();
    for color in &all_colors {
        let css = color.clone();
        let chip = gtk::DrawingArea::builder().content_height(32).content_width(36).tooltip_text(color).build();
        chip.set_draw_func(move |_, cr, w, h| {
            rounded(cr, 0.0, 0.0, f64::from(w), f64::from(h), 7.0);
            paint(cr, &css);
            let _ = cr.fill();
        });
        swatches.append(&chip);
    }
    let count = gtk::Label::builder().css_classes(["dim-label", "numeric"]).build();
    let colors_group = adw::PreferencesGroup::builder().title(tr("Colors That Change")).build();
    colors_group.set_header_suffix(Some(&count));
    if all_colors.is_empty() {
        colors_group.add(&gtk::Label::builder().label(tr("This icon has only greys")).xalign(0.0).css_classes(["dim-label"]).build());
    } else {
        colors_group.add(&swatches);
    }

    let right = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(18).margin_top(6).margin_bottom(18).margin_start(18).margin_end(18).build();
    right.append(&method_group);
    right.append(&note);
    right.append(&range_box);
    right.append(&colors_group);
    let right = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).width_request(330).child(&right).build();

    let state = Rc::new(State {
        method: Cell::new(method.min(names.len() as u32 - 1)),
        range: Cell::new(range),
        shown: Cell::new(0),
        updating: Cell::new(false),
        big,
        small,
        swatches: swatches.clone(),
        bar: bar.clone(),
        from: from.clone(),
        to: to.clone(),
        saturation: saturation.clone(),
        range_box: range_box.upcast(),
        note,
        count,
        shown_label,
        all_colors,
        timer: RefCell::default(),
        subject,
    });

    // ---- Behavior
    let s = Rc::downgrade(&state);
    bar.set_draw_func(move |_, cr, w, h| {
        let Some(s) = s.upgrade() else { return };
        let (w, h, range) = (f64::from(w), f64::from(h), s.range.get());
        rounded(cr, 0.0, 5.0, w, h - 10.0, 8.0);
        let rainbow = cairo::LinearGradient::new(0.0, 0.0, w, 0.0);
        for i in 0..=12 {
            let t = f64::from(i) / 12.0;
            let (r, g, b) = gtk::hsv_to_rgb(t as f32, 0.7, 0.87);
            rainbow.add_color_stop_rgb(t, r.into(), g.into(), b.into());
        }
        let _ = cr.set_source(&rainbow);
        let _ = cr.fill();
        // A range through 0 is drawn as its two ends.
        let spans = if range.from <= range.to { vec![(range.from, range.to)] } else { vec![(range.from, 360.0), (0.0, range.to)] };
        for (a, b) in spans {
            let (x, width) = (a / 360.0 * w, ((b - a) / 360.0 * w).max(8.0));
            for (line, rgba) in [(6.0, (0.0, 0.0, 0.0, 0.55)), (3.0, (1.0, 1.0, 1.0, 1.0))] {
                rounded(cr, x + 3.0, 3.0, width - 6.0, h - 6.0, 6.0);
                cr.set_line_width(line);
                cr.set_source_rgba(rgba.0, rgba.1, rgba.2, rgba.3);
                let _ = cr.stroke();
            }
        }
    });
    let s = Rc::downgrade(&state);
    methods.connect_selected_notify(move |row| {
        if let Some(s) = s.upgrade() {
            s.method.set(row.selected());
            s.update();
        }
    });
    for scale in [&from, &to, &saturation] {
        let s = Rc::downgrade(&state);
        scale.connect_value_changed(move |_| {
            let Some(s) = s.upgrade().filter(|s| !s.updating.get()) else { return };
            s.range.set(HueRange { from: s.from.value(), to: s.to.value(), saturation: s.saturation.value() / 100.0 });
            s.update();
        });
    }
    let (s, row) = (Rc::downgrade(&state), methods.clone());
    swatches.connect_child_activated(move |_, child| {
        let Some(s) = s.upgrade() else { return };
        let Some(color) = s.all_colors.get(child.index() as usize) else { return };
        let (hue, strength) = hue_and_saturation(color);
        let range = s.range.get();
        let wanted = if range.contains(color) && s.method.get() == 0 {
            // Already in: start over with only this color's neighborhood.
            around(hue, strength)
        } else if s.method.get() == 0 && !matching_colors(&s.subject.light, s.rule()).is_empty() {
            stretch(range, hue, strength)
        } else {
            around(hue, strength)
        };
        row.set_selected(0);
        s.set_range(wanted);
    });
    let s = Rc::downgrade(&state);
    grid.connect_selected_children_changed(move |grid| {
        if let (Some(s), Some(child)) = (s.upgrade(), grid.selected_children().first()) {
            s.shown.set(child.index() as usize);
            s.show_big();
        }
    });
    if let Some(first) = grid.child_at_index(0) {
        grid.select_child(&first);
    }

    // ---- The dialog
    let body = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    body.append(&left);
    body.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    body.append(&right);
    let cancel = gtk::Button::with_label(tr("Cancel"));
    let done = gtk::Button::builder().label(tr("Apply")).css_classes(["suggested-action"]).build();
    let header = adw::HeaderBar::builder().show_end_title_buttons(false).show_start_title_buttons(false).build();
    header.set_title_widget(Some(&adw::WindowTitle::new(tr("Accent Color"), &state.subject.title)));
    header.pack_start(&cancel);
    header.pack_end(&done);
    let view = adw::ToolbarView::builder().content(&gtk::ScrolledWindow::builder().child(&body).build()).build();
    view.add_top_bar(&header);
    let dialog =
        adw::Dialog::builder().title(tr("Accent Color")).content_width(1040).content_height(640).width_request(340).height_request(300).child(&view).build();
    let narrow = adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 860sp").expect("a fixed condition"));
    narrow.add_setter(&body, "orientation", Some(&gtk::Orientation::Vertical.to_value()));
    dialog.add_breakpoint(narrow);

    let d = dialog.downgrade();
    cancel.connect_clicked(move |_| {
        if let Some(d) = d.upgrade() {
            d.close();
        }
    });
    let d = dialog.downgrade();
    let s = state.clone();
    done.connect_clicked(move |_| {
        if s.rule() != s.subject.rule {
            apply(s.rule());
        }
        if let Some(d) = d.upgrade() {
            d.close();
        }
    });
    // The widgets only hold the state weakly, so the dialog keeps it alive.
    let keep = RefCell::new(Some(state.clone()));
    dialog.connect_closed(move |_| {
        if let Some(s) = keep.take() {
            if let Some(timer) = s.timer.take() {
                timer.remove();
            }
        }
    });
    state.update();
    state.show_all();
    dialog.present(Some(parent));
}

/// A range that takes in a color and what is close to it.
fn around(hue: f64, saturation: f64) -> HueRange {
    HueRange { from: (hue - 20.0).rem_euclid(360.0).round(), to: (hue + 20.0).rem_euclid(360.0).round(), saturation: (saturation * 0.7).clamp(0.1, 0.5) }
}

/// The range, widened on its nearer side until it takes in the color.
fn stretch(range: HueRange, hue: f64, saturation: f64) -> HueRange {
    let (below, above) = ((range.from - hue).rem_euclid(360.0), (hue - range.to).rem_euclid(360.0));
    let mut new = HueRange { saturation: range.saturation.min((saturation * 0.95 * 100.0).floor() / 100.0), ..range };
    let inside = if range.from <= range.to { (range.from..=range.to).contains(&hue) } else { hue >= range.from || hue <= range.to };
    if !inside {
        if below < above {
            new.from = (hue - 3.0).rem_euclid(360.0).floor();
        } else {
            new.to = (hue + 3.0).rem_euclid(360.0).ceil();
        }
    }
    new
}

fn rounded(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    use std::f64::consts::{FRAC_PI_2, PI};
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -FRAC_PI_2, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, FRAC_PI_2);
    cr.arc(x + r, y + h - r, r, FRAC_PI_2, PI);
    cr.arc(x + r, y + r, r, PI, PI + FRAC_PI_2);
    cr.close_path();
}

fn paint(cr: &cairo::Context, hex: &str) {
    let part = |i: usize| f64::from(u8::from_str_radix(hex.get(i..i + 2).unwrap_or("0"), 16).unwrap_or(0)) / 255.0;
    cr.set_source_rgb(part(1), part(3), part(5));
}

fn capital(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().collect::<String>() + chars.as_str())
}
