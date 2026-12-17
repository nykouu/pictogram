use std::cell::{Cell, RefCell};

use adw::subclass::prelude::*;
use gtk::{gdk, glib, graphene, prelude::*};
use pictogram_core::Source;

use crate::render::{Ink, Renderer, Request};

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct IconImage {
        pub size: Cell<i32>,
        pub wanted: RefCell<Option<(Source, Ink)>>,
        pub request: RefCell<Option<Request>>,
        pub texture: RefCell<Option<gdk::Texture>>,
        pub failed: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for IconImage {
        const NAME: &'static str = "PictogramIconImage";
        type Type = super::IconImage;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for IconImage {
        fn constructed(&self) {
            self.parent_constructed();
            // Sharp again when the window moves to a screen with another scale.
            self.obj().connect_scale_factor_notify(|image| image.refresh());
        }

        fn dispose(&self) {
            if let Some(request) = self.request.take() {
                Renderer::shared().cancel(&request, &self.obj());
            }
        }
    }

    impl WidgetImpl for IconImage {
        fn measure(&self, _: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            (self.size.get(), self.size.get(), -1, -1)
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let obj = self.obj();
            let size = self.size.get() as f32;
            let (x, y) = ((obj.width() as f32 - size) / 2.0, (obj.height() as f32 - size) / 2.0);
            if let Some(texture) = &*self.texture.borrow() {
                snapshot.append_texture(texture, &graphene::Rect::new(x, y, size, size));
            } else if self.failed.get() {
                let icon = gtk::IconTheme::for_display(&obj.display()).lookup_icon(
                    "image-missing-symbolic",
                    &[],
                    16,
                    obj.scale_factor(),
                    obj.direction(),
                    gtk::IconLookupFlags::empty(),
                );
                snapshot.translate(&graphene::Point::new(x + size / 2.0 - 8.0, y + size / 2.0 - 8.0));
                icon.snapshot_symbolic(snapshot, 16.0, 16.0, &[obj.color()]);
            }
        }
    }
}

glib::wrapper! {
    /// Shows one icon of a pack at a fixed size.
    pub struct IconImage(ObjectSubclass<imp::IconImage>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl IconImage {
    pub fn new(size: i32) -> Self {
        let image: Self = glib::Object::builder()
            .property("halign", gtk::Align::Center)
            .property("valign", gtk::Align::Center)
            .property("accessible-role", gtk::AccessibleRole::Presentation)
            .build();
        image.imp().size.set(size);
        image
    }

    pub fn show(&self, icon: Option<(Source, Ink)>) {
        if *self.imp().wanted.borrow() != icon {
            self.imp().wanted.replace(icon);
            self.refresh();
        }
    }

    /// Draws again even if nothing seems different.
    pub fn refresh(&self) {
        let imp = self.imp();
        let renderer = Renderer::shared();
        if let Some(old) = imp.request.take() {
            renderer.cancel(&old, self);
        }
        imp.texture.replace(None);
        imp.failed.set(false);
        if let Some((source, ink)) = imp.wanted.borrow().clone() {
            let request = Request { source, ink, pixels: imp.size.get() * self.scale_factor() };
            match renderer.request(&request, self) {
                Some(texture) => {
                    imp.failed.set(texture.is_none());
                    imp.texture.replace(texture);
                }
                None => drop(imp.request.replace(Some(request))),
            }
        }
        self.queue_draw();
    }

    pub(crate) fn drawn(&self, request: &Request, texture: Option<&gdk::Texture>) {
        let imp = self.imp();
        if imp.request.borrow().as_ref() == Some(request) {
            imp.request.replace(None);
            imp.failed.set(texture.is_none());
            imp.texture.replace(texture.cloned());
            self.queue_draw();
        }
    }
}
