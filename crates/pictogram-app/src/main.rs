mod batch_dialog;
mod build_dialog;
mod catalog;
mod cursor_details;
mod cursors;
mod details;
mod editing;
mod export_dialog;
mod icon_image;
mod recent;
mod recolor_dialog;
mod render;
mod roles_dialog;
mod sandbox;
mod tile;
mod window;

use adw::prelude::*;
use gtk::{gdk, gio, glib};

use window::Window;

const APP_ID: &str = "io.github.nykouu.Pictogram";

fn main() -> glib::ExitCode {
    // Answered before GTK starts, so it works without a display (packages are
    // checked this way).
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("pictogram-gtk {}", env!("CARGO_PKG_VERSION"));
        return glib::ExitCode::SUCCESS;
    }
    let app = adw::Application::builder().application_id(APP_ID).flags(gio::ApplicationFlags::HANDLES_OPEN).build();
    app.connect_startup(|app| {
        let css = gtk::CssProvider::new();
        css.load_from_string(include_str!("style.css"));
        if let Some(display) = gdk::Display::default() {
            gtk::style_context_add_provider_for_display(&display, &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        }
        gtk::Window::set_default_icon_name(APP_ID);
        app.add_action_entries([
            gio::ActionEntry::builder("quit")
                .activate(|app: &adw::Application, _, _| {
                    // Closing asks about unsaved changes; quitting directly wouldn't.
                    app.windows().iter().for_each(|w| w.close());
                })
                .build(),
            gio::ActionEntry::builder("about").activate(|app: &adw::Application, _, _| about(app)).build(),
        ]);
        for (action, keys) in [
            ("app.quit", "<Control>q"),
            ("win.open", "<Control>o"),
            ("win.open-archive", "<Control><Shift>o"),
            ("win.new-pack", "<Control><Shift>n"),
            ("win.save", "<Control>s"),
            ("win.reload", "F5"),
            ("win.undo", "<Control>z"),
            ("win.redo", "<Control><Shift>z"),
            ("win.search", "<Control>f"),
            ("win.replace", "<Control>r"),
            ("win.edit", "<Control>e"),
            ("win.new-icon", "<Control>n"),
            ("win.build", "<Control>b"),
            ("win.export", "<Control><Shift>e"),
            ("window.close", "<Control>w"),
        ] {
            app.set_accels_for_action(action, &[keys]);
        }
    });
    app.connect_activate(|app| window(app).present());
    app.connect_open(|app, files, _| {
        let window = window(app);
        window.present();
        if let Some(path) = files.first().and_then(|f| f.path()) {
            window.open(path);
        }
    });
    app.run()
}

fn window(app: &adw::Application) -> Window {
    app.active_window().and_downcast().unwrap_or_else(|| Window::new(app))
}

fn about(app: &adw::Application) {
    let dialog = adw::AboutDialog::builder()
        .application_name("Pictogram")
        .application_icon(APP_ID)
        .version(env!("CARGO_PKG_VERSION"))
        .comments("Edit Linux icon packs")
        .license_type(gtk::License::Gpl30)
        .build();
    dialog.present(app.active_window().as_ref());
}
