//! Core library for Pictogram.
//!
//! A [`Pack`] is opened from a folder, edited in memory, and saved back.
//! Saving writes only the files that were changed, so an untouched pack stays
//! byte for byte the same. No part of this crate depends on a user interface.

mod archive;
mod build;
mod cursor_render;
mod cursors;
mod error;
mod export;
mod i18n;
mod icon;
mod index_theme;
mod layout;
pub mod library;
mod live;
mod pack;
mod recolor;
pub mod scheme;
mod settings;
mod tree;
mod view;
mod xcursor;

pub use archive::{unpack, Unpacked};
pub use build::{logo_canvas, Background, BuildSide, Composer, Recipe, Template};
pub use cursors::{Cursor, CursorDrawing, CursorPicture, STANDARD_CURSORS};
pub use error::{Error, Result};
pub use export::{installed_at, ExportOptions, ExportReport};
pub use i18n::{group_digits, n_, tr, trf, trn, DOMAIN};
pub use icon::IconId;
pub use index_theme::{DirInfo, IndexTheme};
pub use layout::{Layer, Layout, LayoutKind, Role};
pub use library::Library;
pub use pack::{Drawing, Pack, ReplaceReport, SaveReport, Side, Source};
pub use recolor::{colors, find_accent, hue_and_saturation, matching_colors, recolor, Accent, AccentRule, HueRange, ACCENTS};
pub use scheme::{ColorRole, Palette, Scheme, SchemeProblem, SchemeShape, Shading};
pub use settings::SETTINGS_FILE;
pub use tree::Node;
pub use view::{Problem, Resolution, Variant, View};

// The app looks through a copy of a pack on another thread, so it must stay
// possible to send one there.
#[cfg(test)]
const _: () = {
    const fn sendable<T: Send>() {}
    sendable::<Pack>();
};
