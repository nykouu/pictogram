use std::cell::{Cell, RefCell};

use adw::subclass::prelude::*;
use gtk::{glib, pango, prelude::*};

use crate::{
    catalog::{picture, DarkSide, IconItem},
    icon_image::IconImage,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sides {
    #[default]
    Both,
    Light,
    Dark,
}

mod imp {
    use super::*;

    pub struct Tile {
        pub halves: gtk::Box,
        pub light: gtk::Overlay,
        pub dark: gtk::Overlay,
        pub light_image: IconImage,
        pub dark_image: IconImage,
        /// Shows what the desktop uses now for an app that isn't in the pack.
        pub current: gtk::Image,
        pub empty: gtk::Image,
        pub dot: gtk::Box,
        pub title: gtk::Label,
        pub subtitle: gtk::Label,
        pub sides: Cell<Sides>,
        pub item: RefCell<Option<(IconItem, glib::SignalHandlerId)>>,
    }

    impl Default for Tile {
        fn default() -> Self {
            let label = |class: &str| {
                gtk::Label::builder().ellipsize(pango::EllipsizeMode::End).css_classes([class]).max_width_chars(1).hexpand(true).build()
            };
            Self {
                halves: gtk::Box::builder().homogeneous(true).css_classes(["halves"]).build(),
                light: gtk::Overlay::builder().css_classes(["light-side"]).build(),
                dark: gtk::Overlay::builder().css_classes(["dark-side"]).build(),
                light_image: IconImage::new(56),
                dark_image: IconImage::new(56),
                current: gtk::Image::builder().pixel_size(48).css_classes(["not-in-pack"]).build(),
                empty: gtk::Image::builder()
                    .icon_name("list-add-symbolic")
                    .halign(gtk::Align::Center)
                    .valign(gtk::Align::Center)
                    .css_classes(["empty-slot"])
                    .build(),
                dot: gtk::Box::builder().halign(gtk::Align::Start).valign(gtk::Align::Start).css_classes(["unsaved-dot"]).build(),
                title: label("heading"),
                subtitle: label("caption"),
                sides: Cell::default(),
                item: RefCell::default(),
            }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Tile {
        const NAME: &'static str = "PictogramTile";
        type Type = super::Tile;
        type ParentType = gtk::Box;
    }

    impl ObjectImpl for Tile {
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            obj.set_orientation(gtk::Orientation::Vertical);
            obj.set_css_classes(&["card", "tile"]);
            for (side, image) in [(&self.light, &self.light_image), (&self.dark, &self.dark_image)] {
                side.set_height_request(88);
                side.set_child(Some(image));
                self.halves.append(side);
            }
            self.light.add_overlay(&self.current);
            self.dark.add_overlay(&self.empty);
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

    impl WidgetImpl for Tile {}
    impl BoxImpl for Tile {}
}

glib::wrapper! {
    /// One icon in the grid, light and dark side by side.
    pub struct Tile(ObjectSubclass<imp::Tile>) @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

impl Tile {
    pub fn new() -> Self {
        glib::Object::builder().property("width-request", 156).build()
    }

    pub fn bind(&self, item: &IconItem, sides: Sides) {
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
        self.imp().light_image.show(None);
        self.imp().dark_image.show(None);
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
    }

    /// Draws again, as after the preview accent changed.
    pub fn refresh(&self) {
        self.update();
    }

    fn update(&self) {
        let imp = self.imp();
        let Some(item) = imp.item.borrow().as_ref().map(|(item, _)| item.clone()) else { return };
        let entry = item.entry();
        imp.light_image.show(picture(&entry, false));
        imp.dark_image.show(picture(&entry, true));
        imp.current.set_visible(!entry.in_pack());
        imp.current.set_icon_name((!entry.in_pack()).then(|| entry.id.name()));
        imp.empty.set_visible(entry.dark == DarkSide::Missing || !entry.in_pack());
        imp.dot.set_visible(entry.unsaved);
        imp.title.set_label(&entry.title);
        imp.title.set_tooltip_text(Some(&entry.title));
        imp.subtitle.set_label(&match entry.names() {
            _ if !entry.in_pack() => "Not in pack".to_owned(),
            1 => "1 name".to_owned(),
            n => format!("{n} names"),
        });
    }
}
