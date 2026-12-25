//! Turning the pack into themes that a desktop can use.

use pictogram_core::{n_, tr, trf, trn};
use std::{
    path::{Path, PathBuf},
    rc::Rc,
};

use crate::sandbox::{self, short_path};
use adw::prelude::*;
use gtk::{gio, glib};
use pictogram_core::{find_accent, installed_at, ExportOptions, ExportReport, Pack};

const PLACES: [(&str, &str); 3] = [
    (n_("Install for Me"), n_("Adds it to the icon themes in your home folder")),
    (n_("Theme Folders"), n_("Writes the themes into a folder you choose")),
    (n_("Archive"), n_("Packs the themes into one .tar.gz file to share")),
];

struct State {
    pack: Pack,
    accents: Vec<String>,
    name: adw::EntryRow,
    color: adw::ComboRow,
    apps: adw::SwitchRow,
    live: adw::SwitchRow,
    cursors: adw::SwitchRow,
    has_cursors: bool,
    place: adw::ComboRow,
    note: gtk::Label,
    problem: gtk::Label,
    start: gtk::Button,
    pages: gtk::Stack,
    dialog: glib::WeakRef<adw::Dialog>,
}

impl State {
    fn name(&self) -> String {
        self.name.text().trim().to_owned()
    }

    fn every_color(&self) -> bool {
        self.accents.len() > 1 && self.color.selected() as usize == self.accents.len()
    }

    /// One set of options for each color that was asked for.
    fn options(&self) -> Vec<ExportOptions> {
        let with = |name: String, accent: Option<String>| ExportOptions {
            name,
            accent,
            accent_apps: self.apps.is_active() && !self.accents.is_empty(),
            live_accent: self.live.is_active() && !self.accents.is_empty(),
            replace: true,
            cursor_theme: false,
        };
        let mut all = if self.every_color() {
            self.accents.iter().map(|a| with(format!("{}-{a}", self.name()), Some(a.clone()))).collect()
        } else {
            vec![with(self.name(), self.accents.get(self.color.selected() as usize).cloned())]
        };
        // The cursors look the same in every color, so one cursor theme is enough.
        if let Some(first) = all.first_mut() {
            first.cursor_theme = self.has_cursors && self.cursors.is_active();
        }
        all
    }

    fn update(&self) {
        let place = (self.place.selected() as usize).min(2);
        self.place.set_subtitle(tr(PLACES[place].1));
        self.start.set_label(match place {
            0 => tr("Install"),
            2 => tr("Save Archive…"),
            _ => tr("Choose Folder…"),
        });
        let name = self.name();
        self.start.set_sensitive(!name.is_empty());
        self.problem.set_visible(false);
        let dark = self.pack.layout().layers.iter().any(|l| l.role == pictogram_core::Role::Dark);
        self.note.set_visible(!name.is_empty());
        let mut note = match (self.every_color(), dark) {
            (true, true) => {
                trf("Makes {0} themes, from {1} on, each with a -dark version", &[&(self.accents.len() * 2), &format!("{name}-{}", self.accents[0])])
            }
            (true, false) => trf("Makes {0} themes, from {1} on", &[&self.accents.len(), &format!("{name}-{}", self.accents[0])]),
            (false, true) => trf("Makes two themes, {0} and {1}. Choose the one that suits your desktop’s style", &[&name, &format!("{name}-dark")]),
            (false, false) => trf("Makes one theme, {0}", &[&name]),
        };
        if self.has_cursors && self.cursors.is_active() {
            let first = if self.every_color() { format!("{name}-{}", self.accents[0]) } else { name.clone() };
            note.push_str(". ");
            note.push_str(&trf("The cursors also go in {0}, to pick on their own", &[&format!("{first}-cursors")]));
        } else if self.has_cursors {
            note.push_str(". ");
            note.push_str(tr("The cursors come with the icons"));
        }
        self.note.set_label(&note);
    }

    fn say(&self, problem: &str) {
        self.pages.set_visible_child_name("choices");
        self.problem.set_label(problem);
        self.problem.set_visible(true);
        self.start.set_sensitive(true);
        if let Some(dialog) = self.dialog.upgrade() {
            dialog.set_can_close(true);
        }
    }

    /// Where to export to, or `None` if the user changed their mind.
    async fn destination(&self, parent: &gtk::Window) -> Option<PathBuf> {
        match self.place.selected() {
            0 => Some(theme_folder()),
            1 => {
                let dialog = gtk::FileDialog::builder().title(tr("Export Into Folder")).modal(true).build();
                dialog.select_folder_future(Some(parent)).await.ok()?.path()
            }
            _ => {
                let name = format!("{}.tar.gz", self.name());
                let dialog = gtk::FileDialog::builder().title(tr("Save Archive")).initial_name(name).modal(true).build();
                let path = dialog.save_future(Some(parent)).await.ok()?.path()?;
                // Only the very file that was picked can be written from a sandbox.
                if sandbox::is_shared(&path) {
                    return Some(path);
                }
                // The ending tells other programs how to open it.
                let text = path.to_string_lossy();
                Some(if text.ends_with(".tar.gz") || text.ends_with(".tgz") { path } else { PathBuf::from(format!("{text}.tar.gz")) })
            }
        }
    }

    async fn may_replace(&self, dest: &Path, names: &[String]) -> bool {
        let there = installed_at(dest, names);
        let Some(first) = there.first() else { return true };
        // The sandbox can show one folder under two paths. Without the real
        // ones, nothing tells a theme from the pack that is being exported.
        let real = |path: &Path| sandbox::real_path(path);
        let own = real(self.pack.root());
        let over_itself = there.iter().any(|t| match (&own, real(t)) {
            (Some(own), Some(there)) => own.starts_with(there),
            _ => true,
        });
        if over_itself {
            self.say(tr("That would write over the pack you have open. Choose another folder or name"));
            return false;
        }
        let heading = match there.len() {
            1 => trf("Replace “{0}”?", &[&file_name(first)]),
            n => trn("Replace {0} Theme?", "Replace {0} Themes?", n as u64, &[&n]),
        };
        let list: Vec<_> = there.iter().take(6).map(|p| file_name(p)).collect();
        let names = if there.len() > 6 {
            trn("{0} and {1} more", "{0} and {1} more", (there.len() - 6) as u64, &[&list.join(", "), &(there.len() - 6)])
        } else {
            list.join(", ")
        };
        let body = trf("{0} in {1} will be deleted and written anew", &[&names, &short_path(dest)]);
        let dialog = adw::AlertDialog::new(Some(&heading), Some(&body));
        dialog.add_responses(&[("cancel", tr("Cancel")), ("replace", tr("Replace"))]);
        dialog.set_response_appearance("replace", adw::ResponseAppearance::Destructive);
        dialog.set_close_response("cancel");
        dialog.choose_future(self.dialog.upgrade().as_ref()).await == "replace"
    }

    async fn run(self: Rc<Self>, done: Rc<dyn Fn(&str)>) {
        let Some(window) = self.start.root().and_downcast::<gtk::Window>() else { return };
        let Some(dest) = self.destination(&window).await else { return };
        let options = self.options();
        let (is_archive, installs) = (self.place.selected() == 2, self.place.selected() == 0);
        let names: Vec<String> = options.iter().map(|o| o.name.clone()).collect();
        if !is_archive && !self.may_replace(&dest, &names).await {
            return;
        }
        self.start.set_sensitive(false);
        self.pages.set_visible_child_name("working");
        if let Some(dialog) = self.dialog.upgrade() {
            dialog.set_can_close(false);
        }
        let (pack, to) = (self.pack.clone(), dest.clone());
        let result = gio::spawn_blocking(move || {
            if is_archive {
                return pack.export_archive(&to, &options);
            }
            let mut all = ExportReport::default();
            for options in &options {
                let report = pack.export(&to, options)?;
                if installs {
                    report.themes.iter().for_each(|t| update_cache(t));
                }
                all.themes.extend(report.themes);
                all.live += report.live;
                all.not_live.extend(report.not_live);
            }
            Ok(all)
        })
        .await;
        match result {
            Ok(Ok(report)) => {
                let what = if installs { trf("{0} installed", &[&names_of(&names)]) } else { trf("Exported to {0}", &[&short_path(&dest)]) };
                let missed = match report.not_live.len() {
                    0 => String::new(),
                    1 => format!(". {}", trf("{0} keeps its color on KDE", &[&report.not_live[0].name()])),
                    n => format!(". {}", trn("{0} folder keeps its color on KDE", "{0} folders keep their color on KDE", n as u64, &[&n])),
                };
                if let Some(dialog) = self.dialog.upgrade() {
                    dialog.force_close();
                }
                done(&format!("{what}{missed}"));
            }
            Ok(Err(error)) => self.say(&trf("Couldn’t export: {0}", &[&error])),
            Err(_) => self.say(tr("Something went wrong while exporting")),
        }
    }
}

fn names_of(names: &[String]) -> String {
    match names {
        [one] => one.clone(),
        _ => trn("{0} color", "{0} colors", names.len() as u64, &[&names.len()]),
    }
}

/// Where both GNOME and Plasma look for a user's own themes.
fn theme_folder() -> PathBuf {
    sandbox::user_data().join("icons")
}

/// Makes the first use of a large theme faster. Without the tool, GTK reads
/// the folders instead.
fn update_cache(theme: &Path) {
    for tool in ["gtk-update-icon-cache", "gtk4-update-icon-cache"] {
        let done = std::process::Command::new(tool).args(["-f", "-t", "-q"]).arg(theme).stderr(std::process::Stdio::null()).status();
        if done.is_ok_and(|s| s.success()) {
            return;
        }
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn capital(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

/// Shows the dialog. `done` gets a message once the themes are written.
pub fn show(parent: &impl IsA<gtk::Widget>, pack: Pack, done: impl Fn(&str) + 'static) {
    let accents = pack.layout().accents.clone();
    let mut colors: Vec<String> = accents.iter().map(|a| capital(a)).collect();
    if colors.len() > 1 {
        colors.push(tr("Every Color").to_owned());
    }
    let colors: Vec<&str> = colors.iter().map(String::as_str).collect();
    let usual = pack.browse_variant().accent.and_then(|a| accents.iter().position(|b| *b == a)).unwrap_or(0);

    let name = adw::EntryRow::builder().title(tr("Theme Name")).text(pack.index().name()).build();
    let name_group = adw::PreferencesGroup::new();
    name_group.add(&name);
    let color = adw::ComboRow::builder().title(tr("Folder Color")).model(&gtk::StringList::new(&colors)).selected(usual as u32).build();
    let apps = adw::SwitchRow::builder().title(tr("Color App Icons Too")).subtitle(tr("For the app icons that have a version in each color")).build();
    let on_plasma = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.split(':').any(|d| d.eq_ignore_ascii_case("KDE")));
    let live = adw::SwitchRow::builder()
        .title(tr("Follow Plasma’s Accent Color"))
        .subtitle(tr("Folders change with the accent on KDE. Elsewhere they keep the color above, but lighter shades can look paler"))
        .active(on_plasma)
        .build();
    let color_group = adw::PreferencesGroup::builder().title(tr("Color")).visible(!accents.is_empty()).build();
    color_group.add(&color);
    color_group.add(&apps);
    color_group.add(&live);
    live.set_visible(accents.iter().any(|a| find_accent(a).is_some()));
    let has_cursors = !pack.cursors().is_empty();
    let cursors = adw::SwitchRow::builder()
        .title(tr("Also as a Cursor Theme"))
        .subtitle(tr("A theme of only the cursors, for choosing them apart from the icons"))
        .build();
    let cursor_group = adw::PreferencesGroup::builder().title(tr("Cursors")).visible(has_cursors).build();
    cursor_group.add(&cursors);
    let place = adw::ComboRow::builder().title(tr("Export As")).model(&gtk::StringList::new(&PLACES.map(|(t, _)| tr(t)))).build();
    let place_group = adw::PreferencesGroup::new();
    place_group.add(&place);
    let note = gtk::Label::builder().wrap(true).xalign(0.0).css_classes(["dim-label", "caption"]).build();
    let problem = gtk::Label::builder().wrap(true).xalign(0.0).visible(false).css_classes(["error"]).build();

    let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(18).margin_top(6).margin_bottom(24).margin_start(18).margin_end(18).build();
    page.append(&problem);
    page.append(&name_group);
    page.append(&color_group);
    page.append(&cursor_group);
    page.append(&place_group);
    if pack.is_changed() {
        let unsaved = tr("Changes that aren’t saved yet are included");
        page.append(&gtk::Label::builder().label(unsaved).wrap(true).xalign(0.0).css_classes(["caption"]).build());
    }
    page.append(&note);
    let choices = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).propagate_natural_height(true).child(&page).build();
    let working = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(18).valign(gtk::Align::Center).build();
    working.append(&gtk::Spinner::builder().spinning(true).width_request(48).height_request(48).halign(gtk::Align::Center).build());
    working.append(&gtk::Label::builder().label(tr("Exporting…")).css_classes(["title-4"]).build());
    let pages = gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).build();
    pages.add_named(&choices, Some("choices"));
    pages.add_named(&working, Some("working"));

    let cancel = gtk::Button::with_label(tr("Cancel"));
    let start = gtk::Button::builder().css_classes(["suggested-action"]).build();
    let header = adw::HeaderBar::builder().show_end_title_buttons(false).show_start_title_buttons(false).build();
    header.pack_start(&cancel);
    header.pack_end(&start);
    let view = adw::ToolbarView::builder().content(&pages).build();
    view.add_top_bar(&header);
    let dialog = adw::Dialog::builder().title(tr("Export Pack")).content_width(480).child(&view).build();

    let state = Rc::new(State {
        pack,
        accents,
        name: name.clone(),
        color: color.clone(),
        apps,
        live,
        cursors: cursors.clone(),
        has_cursors,
        place: place.clone(),
        note,
        problem,
        start: start.clone(),
        pages: pages.clone(),
        dialog: dialog.downgrade(),
    });
    pages.connect_visible_child_name_notify({
        let cancel = cancel.clone();
        move |pages| cancel.set_sensitive(pages.visible_child_name().as_deref() != Some("working"))
    });
    let s = Rc::downgrade(&state);
    name.connect_changed(move |_| {
        if let Some(s) = s.upgrade() {
            s.update();
        }
    });
    let s = Rc::downgrade(&state);
    cursors.connect_active_notify(move |_| {
        if let Some(s) = s.upgrade() {
            s.update();
        }
    });
    for row in [&color, &place] {
        let s = Rc::downgrade(&state);
        row.connect_selected_notify(move |_| {
            if let Some(s) = s.upgrade() {
                s.update();
            }
        });
    }
    let d = dialog.downgrade();
    cancel.connect_clicked(move |_| {
        if let Some(d) = d.upgrade() {
            d.close();
        }
    });
    let done: Rc<dyn Fn(&str)> = Rc::new(done);
    let s = Rc::downgrade(&state);
    start.connect_clicked(move |_| {
        if let Some(s) = s.upgrade() {
            glib::spawn_future_local(s.run(done.clone()));
        }
    });
    // The widgets only hold the state weakly, so the dialog keeps it alive.
    let keep = std::cell::RefCell::new(Some(state.clone()));
    dialog.connect_closed(move |_| drop(keep.take()));
    state.update();
    dialog.present(Some(parent));
}
