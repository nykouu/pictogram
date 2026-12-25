//! Giving the same shape, or the same color, a role in many icons at once.

use pictogram_core::{tr, trf, trn};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    rc::Rc,
};

use adw::prelude::*;
use gtk::{gio, glib};
use pictogram_core::{
    scheme::{self, Matcher},
    ColorRole, IconId, Pack, Palette, Shading, Side,
};

/// How many icons each page of pictures shows.
const PAGE: usize = 60;
const PICTURE: i32 = 40;

type Marks = Vec<(IconId, Side, Vec<usize>)>;
/// Makes the marks as one step. Says how many icons changed.
type Mark = Box<dyn Fn(Marks, Option<ColorRole>, Shading) -> Result<usize, String>>;

/// Where the shape comes from and how to reach the pack.
pub struct Subject {
    /// The icon's title, for the dialog's text.
    pub title: String,
    pub side: Side,
    /// The chosen shape: by its geometry, its place, and its color if it has
    /// a plain one.
    pub shape: Option<Matcher>,
    pub place: Option<Matcher>,
    pub color: Option<String>,
    /// The role to start with.
    pub role: Option<ColorRole>,
    /// Whether gradients keep their shading, when the chosen shape has one.
    /// `None` hides the choice.
    pub shading: Option<bool>,
    /// The accent the pictures show.
    pub accent: &'static str,
    /// Groups of icons to look in, each with a name.
    pub scopes: Vec<(String, Vec<IconId>)>,
    /// A copy of the pack, for looking through it away from the window.
    pub pack: Box<dyn Fn() -> Option<Pack>>,
    pub mark: Mark,
}

struct State {
    subject: Subject,
    matchers: Vec<(String, Matcher)>,
    found: RefCell<Marks>,
    /// The drawings of the icons shown so far, by their place in `found`.
    drawings: RefCell<Vec<Vec<u8>>>,
    /// Icons left out by clicking them, by their place in `found`.
    left_out: RefCell<BTreeSet<usize>>,
    /// Counts searches, so that an old one finishing late is ignored.
    search: Cell<u64>,
    /// A pack to read more pictures from, kept from the search.
    pack: RefCell<Option<Pack>>,
    how: adw::ComboRow,
    role: adw::ComboRow,
    scope: adw::ComboRow,
    shading: adw::SwitchRow,
    summary: gtk::Label,
    spinner: gtk::Spinner,
    pictures: gtk::FlowBox,
    more: gtk::Button,
    apply: gtk::Button,
}

/// The roles in the order the list shows them, then "none".
fn role_at(index: u32) -> Option<ColorRole> {
    ColorRole::ALL.get(index as usize).copied()
}

pub fn show(parent: &impl IsA<gtk::Widget>, subject: Subject) {
    let mut matchers = Vec::new();
    if let Some(m) = subject.place.clone() {
        matchers.push((tr("In the same place and size").to_owned(), m));
    }
    if let Some(m) = subject.shape.clone() {
        matchers.push((tr("Exactly the same shape").to_owned(), m));
    }
    if let Some(color) = subject.color.clone() {
        matchers.push((trf("Every shape colored {0}", &[&color]), Matcher::Color(color)));
    }
    let names: Vec<&str> = matchers.iter().map(|(n, _)| n.as_str()).collect();
    let how = adw::ComboRow::builder().title(tr("Shapes")).model(&gtk::StringList::new(&names)).build();
    let mut role_names: Vec<&str> = ColorRole::ALL.iter().map(|r| r.title()).collect();
    role_names.push(tr("Own Color (Unmark)"));
    let role = adw::ComboRow::builder().title(tr("Color")).model(&gtk::StringList::new(&role_names)).build();
    role.set_selected(subject.role.and_then(|r| ColorRole::ALL.iter().position(|x| *x == r)).unwrap_or(0) as u32);
    let scope_names: Vec<String> = subject.scopes.iter().map(|(n, ids)| format!("{n} ({})", ids.len())).collect();
    let scope_names: Vec<&str> = scope_names.iter().map(String::as_str).collect();
    let scope = adw::ComboRow::builder().title(tr("Icons")).model(&gtk::StringList::new(&scope_names)).build();
    let group = adw::PreferencesGroup::builder()
        .description(if subject.side == Side::Dark {
            trf("Finds the shape chosen in {0} in other icons’ dark drawings and gives them all one color, as one step to undo", &[&subject.title])
        } else {
            trf("Finds the shape chosen in {0} in other icons’ light drawings and gives them all one color, as one step to undo", &[&subject.title])
        })
        .build();
    group.add(&how);
    group.add(&scope);
    group.add(&role);
    let shading = adw::SwitchRow::builder()
        .title(tr("Keep Gradient Shading"))
        .subtitle(tr("The new color keeps the gradient’s lighter and darker steps"))
        .active(subject.shading.unwrap_or(false))
        .visible(subject.shading.is_some())
        .build();
    group.add(&shading);

    let spinner = gtk::Spinner::builder().spinning(true).visible(false).build();
    let summary = gtk::Label::builder().xalign(0.0).wrap(true).hexpand(true).build();
    let status = gtk::Box::builder().spacing(8).build();
    status.append(&spinner);
    status.append(&summary);
    let pictures = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .max_children_per_line(12)
        .min_children_per_line(4)
        .row_spacing(6)
        .column_spacing(6)
        .build();
    let more = gtk::Button::builder().label(tr("Show More")).halign(gtk::Align::Center).visible(false).build();
    let hint = gtk::Label::builder()
        .label(tr("Each picture shows the icon as it will look in a dark style. Click one to leave it out"))
        .wrap(true)
        .xalign(0.0)
        .css_classes(["caption", "dim-label"])
        .build();
    let apply = gtk::Button::builder().label(tr("Mark")).css_classes(["suggested-action", "pill"]).halign(gtk::Align::Center).sensitive(false).build();

    let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(18).margin_top(12).margin_bottom(24).margin_start(24).margin_end(24).build();
    page.append(&group);
    page.append(&status);
    page.append(&hint);
    page.append(&pictures);
    page.append(&more);
    page.append(&apply);
    let scroller = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).propagate_natural_height(true).child(&page).build();
    let view = adw::ToolbarView::builder().content(&scroller).build();
    view.add_top_bar(&adw::HeaderBar::new());
    let dialog = adw::Dialog::builder().title(tr("Mark in Other Icons")).content_width(620).content_height(640).child(&view).build();

    let state = Rc::new(State {
        subject,
        matchers,
        found: RefCell::default(),
        drawings: RefCell::default(),
        left_out: RefCell::default(),
        search: Default::default(),
        pack: RefCell::default(),
        how: how.clone(),
        role: role.clone(),
        scope: scope.clone(),
        shading: shading.clone(),
        summary,
        spinner,
        pictures,
        more: more.clone(),
        apply: apply.clone(),
    });
    let s = Rc::downgrade(&state);
    more.connect_clicked(move |_| {
        if let Some(s) = s.upgrade() {
            s.load_page();
        }
    });
    for row in [&how, &scope] {
        let s = Rc::downgrade(&state);
        row.connect_selected_notify(move |_| {
            if let Some(s) = s.upgrade() {
                s.search();
            }
        });
    }
    let s = Rc::downgrade(&state);
    role.connect_selected_notify(move |_| {
        if let Some(s) = s.upgrade() {
            s.redraw();
            s.update_button();
        }
    });
    let s = Rc::downgrade(&state);
    shading.connect_active_notify(move |_| {
        if let Some(s) = s.upgrade() {
            s.redraw();
        }
    });
    let (s, d) = (Rc::downgrade(&state), dialog.downgrade());
    apply.connect_clicked(move |_| {
        let (Some(s), Some(d)) = (s.upgrade(), d.upgrade()) else { return };
        let left_out = s.left_out.borrow();
        let marks: Marks = s.found.borrow().iter().enumerate().filter(|(i, _)| !left_out.contains(i)).map(|(_, m)| m.clone()).collect();
        match (s.subject.mark)(marks, role_at(s.role.selected()), s.shading()) {
            Ok(_) => {
                d.close();
            }
            Err(error) => s.summary.set_label(&error),
        }
    });
    let keep = RefCell::new(Some(state.clone()));
    dialog.connect_closed(move |_| drop(keep.take()));
    state.search();
    dialog.present(Some(parent));
}

impl State {
    fn shading(&self) -> Shading {
        if self.shading.is_visible() && self.shading.is_active() {
            Shading::Keep
        } else {
            Shading::Flat
        }
    }

    fn search(self: &Rc<Self>) {
        let (Some((_, matcher)), Some((_, ids))) = (self.matchers.get(self.how.selected() as usize), self.subject.scopes.get(self.scope.selected() as usize))
        else {
            return;
        };
        let Some(pack) = (self.subject.pack)() else { return };
        let (matcher, ids, side) = (matcher.clone(), ids.clone(), self.subject.side);
        let number = self.search.get() + 1;
        self.search.set(number);
        self.found.borrow_mut().clear();
        self.drawings.borrow_mut().clear();
        self.left_out.borrow_mut().clear();
        self.spinner.set_visible(true);
        self.more.set_visible(false);
        self.summary.set_label(&trn("Looking through {0} icon…", "Looking through {0} icons…", ids.len() as u64, &[&pictogram_core::group_digits(ids.len())]));
        self.apply.set_sensitive(false);
        self.pictures.remove_all();
        let this = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || {
                let found = pack.find_shapes(&ids, side, &matcher, |_| {});
                (found, pack)
            })
            .await;
            let Some(this) = this.upgrade().filter(|t| t.search.get() == number) else { return };
            this.spinner.set_visible(false);
            let Ok((found, pack)) = result else {
                this.summary.set_label(tr("Looking through the icons failed"));
                return;
            };
            this.found.replace(found.into_iter().map(|(id, shapes)| (id, side, shapes)).collect());
            this.pack.replace(Some(pack));
            this.load_page();
            this.update_button();
        });
    }

    /// Shows the next page of pictures.
    fn load_page(self: &Rc<Self>) {
        let pack = self.pack.borrow();
        let Some(pack) = pack.as_ref() else { return };
        let start = self.drawings.borrow().len();
        let found = self.found.borrow();
        for (id, side, _) in found.iter().skip(start).take(PAGE) {
            let bytes = pack.read_drawing(id, *side).map(|b| b.to_vec()).unwrap_or_default();
            self.drawings.borrow_mut().push(bytes);
        }
        drop(found);
        self.redraw();
    }

    /// Draws every picture shown, as the icon will look with the role chosen.
    fn redraw(self: &Rc<Self>) {
        let found = self.found.borrow();
        let drawings = self.drawings.borrow();
        let left_out = self.left_out.borrow();
        let role = role_at(self.role.selected());
        let shading = self.shading();
        let scale = self.pictures.scale_factor().max(1);
        self.pictures.remove_all();
        for (index, ((id, _, shapes), bytes)) in found.iter().zip(drawings.iter()).enumerate() {
            let marked = scheme::mark_with(bytes, shapes, role, shading).unwrap_or_else(|_| bytes.clone());
            let shown = scheme::recolor(&marked, &Palette::dark(self.subject.accent)).unwrap_or(marked);
            let image = gtk::Image::builder().pixel_size(PICTURE).build();
            image.set_paintable(crate::roles_dialog::texture(&shown, PICTURE * scale).as_ref());
            let button = gtk::Button::builder().child(&image).tooltip_text(id.name()).css_classes(["flat", "batch-picture", "dark-side"]).build();
            if left_out.contains(&index) {
                button.add_css_class("left-out");
            }
            let state = Rc::downgrade(self);
            button.connect_clicked(move |button| {
                if let Some(state) = state.upgrade() {
                    state.toggle(index, button);
                }
            });
            self.pictures.append(&button);
        }
        self.more.set_visible(drawings.len() < found.len());
        self.more.set_label(&trf("Show More ({0} left)", &[&pictogram_core::group_digits(found.len() - drawings.len())]));
    }

    fn toggle(&self, index: usize, button: &gtk::Button) {
        let left = {
            let mut left_out = self.left_out.borrow_mut();
            if !left_out.remove(&index) {
                left_out.insert(index);
                true
            } else {
                false
            }
        };
        if left {
            button.add_css_class("left-out")
        } else {
            button.remove_css_class("left-out")
        }
        self.update_button();
    }

    fn update_button(&self) {
        let found = self.found.borrow();
        let left_out = self.left_out.borrow();
        let kept = found.iter().enumerate().filter(|(i, _)| !left_out.contains(i));
        let shapes: usize = kept.map(|(_, (_, _, s))| s.len()).sum();
        let icons = found.len();
        let mut text = match (icons, found.iter().map(|(_, _, s)| s.len()).sum::<usize>()) {
            (0, _) => tr("No icon has this shape").to_owned(),
            (i, s) if i == s => trn("Found in {0} icon", "Found in {0} icons", i as u64, &[&pictogram_core::group_digits(i)]),
            (i, s) => trn(
                "Found in {0} icon, {1} shapes in all",
                "Found in {0} icons, {1} shapes in all",
                i as u64,
                &[&pictogram_core::group_digits(i), &pictogram_core::group_digits(s)],
            ),
        };
        if !left_out.is_empty() {
            text.push_str(&format!(". {} left out", pictogram_core::group_digits(left_out.len())));
        }
        if !self.spinner.is_visible() {
            self.summary.set_label(&text);
        }
        let role = role_at(self.role.selected());
        self.apply.set_label(&match role {
            Some(role) => trn("Mark {0} Shape as {1}", "Mark {0} Shapes as {1}", shapes as u64, &[&pictogram_core::group_digits(shapes), &role.title()]),
            None => trn("Unmark {0} Shape", "Unmark {0} Shapes", shapes as u64, &[&pictogram_core::group_digits(shapes)]),
        });
        self.apply.set_sensitive(shapes > 0 && !self.spinner.is_visible());
    }
}
