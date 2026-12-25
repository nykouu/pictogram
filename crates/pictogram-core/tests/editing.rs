mod common;

use std::{
    fs,
    os::unix::fs::{symlink, PermissionsExt},
};

use common::*;
use pictogram_core::*;

fn id(s: &str) -> IconId {
    s.parse().unwrap()
}

fn open() -> (tempfile::TempDir, Pack) {
    let dir = tempfile::tempdir().unwrap();
    source_pack(dir.path());
    let pack = Pack::open(dir.path()).unwrap();
    (dir, pack)
}

const CALC: &str = "apps/scalable/calc.svg";
const GNOME: &str = "apps/scalable/org.gnome.Calculator.svg";
const KCALC: &str = "apps/scalable/kcalc.svg";

#[test]
fn layers_become_drawings_with_names() {
    let (_d, pack) = open();
    assert_eq!(pack.layout().kind, LayoutKind::Source);
    assert_eq!(pack.layout().accents, ["blue", "teal"]);
    let all = pack.drawings();
    assert_eq!(all.len(), 3);
    let calc = all.iter().find(|d| d.id == id(CALC)).unwrap();
    assert_eq!(calc.aliases, [id(KCALC), id(GNOME)]);
    assert!(calc.has_dark);
    assert!(!all.iter().find(|d| d.id.name() == "maps").unwrap().has_dark);
    // Folders exist only as accents, and are still found.
    assert_eq!(all.iter().find(|d| d.id.name() == "folder").unwrap().aliases.len(), 1);
}

#[test]
fn bad_links_are_named_and_never_followed() {
    let (_d, pack) = open();
    let got: Vec<_> = pack.light_view().problems().into_iter().map(|p| (p.icon.name().to_owned(), p.resolution)).collect();
    let want = [("a", Resolution::Loop), ("b", Resolution::Loop), ("gone", Resolution::Broken), ("out", Resolution::Outside)];
    assert_eq!(got, want.map(|(n, r)| (n.to_owned(), r)));
}

#[test]
fn saving_without_edits_touches_nothing() {
    let (d, mut pack) = open();
    let before = snapshot(d.path());
    assert_eq!(pack.save().unwrap(), SaveReport::default());
    assert_eq!(snapshot(d.path()), before);
}

#[test]
fn replacing_by_any_name_changes_one_file() {
    let (d, mut pack) = open();
    let before = snapshot(d.path());
    let r = pack.replace(&id(KCALC), Side::Light, &svg("new")).unwrap();
    assert_eq!(r.names.len(), 3);
    assert!(r.outdated_accents.is_empty() && r.accent_unmatched, "the new picture has no blue in it");
    assert_eq!(snapshot(d.path()), before, "nothing is written before saving");
    for name in [CALC, GNOME, KCALC] {
        assert_eq!(*pack.read_icon(&id(name), &Variant::default()).unwrap(), *svg("new"));
    }
    pack.save().unwrap();
    let accents = ["blue", "teal"].map(|c| format!("make/generator/apps/{c}/calc.svg"));
    assert_eq!(changed(&before, &snapshot(d.path())), [&accents[0], &accents[1], "src/apps/scalable/calc.svg"]);
    assert!(!pack.is_changed());
}

#[test]
fn a_missing_dark_version_can_be_added() {
    let (d, mut pack) = open();
    pack.replace(&id("apps/scalable/maps.svg"), Side::Dark, &svg("maps dark")).unwrap();
    pack.save().unwrap();
    assert_eq!(fs::read(d.path().join("make/generator/dark/maps.svg")).unwrap(), svg("maps dark"));
    assert!(pack.drawings().iter().find(|d| d.id.name() == "maps").unwrap().has_dark);
    let err = pack.replace(&id("places/scalable/folder.svg"), Side::Dark, &svg("x")).unwrap_err();
    assert!(matches!(err, Error::NoDarkLayer(_)));
}

#[test]
fn splitting_off_keeps_both_sides_and_the_names_behind_it() {
    let (d, mut pack) = open();
    pack.split_off(&id(GNOME)).unwrap();
    pack.replace(&id(GNOME), Side::Light, &svg("own")).unwrap();
    pack.save().unwrap();
    let read = |n, dark| pack.read_icon(&id(n), &Variant { dark, ..Default::default() }).unwrap().to_vec();
    assert_eq!(read(GNOME, false), svg("own"));
    assert_eq!(read(GNOME, true), svg("calc dark"));
    assert_eq!(read(KCALC, false), svg("calc"), "kcalc went by way of the split name");
    assert_eq!(read(KCALC, true), svg("calc dark"));
    assert!(fs::symlink_metadata(d.path().join("links/apps/scalable/org.gnome.Calculator.svg")).is_err());
    // What was saved is what a fresh look finds.
    assert_eq!(Pack::open(d.path()).unwrap().drawings(), pack.drawings());
}

#[test]
fn names_can_be_added_and_removed() {
    let (d, mut pack) = open();
    pack.add_name(&id(KCALC), "speedcrunch").unwrap();
    assert!(matches!(pack.add_name(&id(CALC), "maps"), Err(Error::AlreadyExists(_))));
    for bad in ["", "../x", ".hidden", "a\nb"] {
        assert!(matches!(pack.add_name(&id(CALC), bad), Err(Error::BadName(_))), "{bad:?}");
    }
    pack.remove_name(&id(GNOME)).unwrap();
    assert!(matches!(pack.remove_name(&id(CALC)), Err(Error::NotAnAlias(_))));
    pack.save().unwrap();
    let links = d.path().join("links/apps/scalable");
    assert_eq!(fs::read_link(links.join("speedcrunch.svg")).unwrap().to_str(), Some("calc.svg"));
    assert_eq!(fs::read_link(links.join("kcalc.svg")).unwrap().to_str(), Some("calc.svg"));
}

#[test]
fn undo_restores_every_byte_even_after_saving() {
    let (d, mut pack) = open();
    let strip = |m: std::collections::BTreeMap<String, String>| -> Vec<_> {
        m.into_iter().map(|(k, v)| (k, v.split_once("} ").map_or(v.clone(), |x| x.1.to_owned()))).collect()
    };
    let before = strip(snapshot(d.path()));
    pack.replace(&id(CALC), Side::Light, &svg("1")).unwrap();
    pack.split_off(&id(GNOME)).unwrap();
    pack.save().unwrap();
    let after = strip(snapshot(d.path()));
    pack.add_icon(&id("apps/scalable/new.svg"), &svg("n"), Some(&svg("nd"))).unwrap();
    assert_eq!(pack.undo_label(), Some("Add new"));
    while pack.undo().unwrap().is_some() {}
    pack.save().unwrap();
    assert_eq!(strip(snapshot(d.path())), before);
    pack.redo().unwrap();
    pack.redo().unwrap();
    pack.save().unwrap();
    assert_eq!(strip(snapshot(d.path())), after);
}

#[test]
fn an_undone_edit_is_not_a_change() {
    let (_d, mut pack) = open();
    pack.replace(&id(CALC), Side::Light, &svg("1")).unwrap();
    assert!(pack.is_changed());
    pack.undo().unwrap();
    assert!(!pack.is_changed());
    assert_eq!(pack.save().unwrap(), SaveReport::default());
}

#[test]
fn a_change_made_elsewhere_is_not_overwritten() {
    let (d, mut pack) = open();
    pack.replace(&id(CALC), Side::Light, &svg("mine")).unwrap();
    pack.replace(&id("apps/scalable/maps.svg"), Side::Light, &svg("mine too")).unwrap();
    put(d.path(), "src/apps/scalable/calc.svg", svg("from another program"));
    let before = snapshot(d.path());
    assert!(matches!(pack.save(), Err(Error::Conflict(p)) if p.len() == 1));
    assert_eq!(snapshot(d.path()), before, "nothing at all is written");
}

#[test]
fn only_svgs_are_accepted() {
    let (_d, mut pack) = open();
    for bad in [&b"\x89PNG"[..], b"", b"<svg>", b"<html xmlns='http://www.w3.org/1999/xhtml'/>", b"\xff\xfe"] {
        assert!(matches!(pack.replace(&id(CALC), Side::Light, bad), Err(Error::BadSvg(_))));
    }
    assert!(!pack.is_changed());
}

#[test]
fn saving_keeps_permissions_and_stays_inside_the_pack() {
    let (d, mut pack) = open();
    let calc = d.path().join("src/apps/scalable/calc.svg");
    fs::set_permissions(&calc, fs::Permissions::from_mode(0o755)).unwrap();
    pack.replace(&id(CALC), Side::Light, &svg("x")).unwrap();
    pack.save().unwrap();
    assert_eq!(fs::metadata(&calc).unwrap().permissions().mode() & 0o777, 0o755);

    let outside = tempfile::tempdir().unwrap();
    let apps = d.path().join("make/generator/dark");
    fs::remove_dir_all(&apps).unwrap();
    symlink(outside.path(), &apps).unwrap();
    pack.replace(&id("apps/scalable/maps.svg"), Side::Dark, &svg("x")).unwrap();
    assert!(matches!(pack.save(), Err(Error::UnsafePath(_))));
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
}

#[test]
fn a_finished_theme_opens_and_edits_too() {
    let (d, pack) = open();
    let out = d.path().join("out");
    let options = ExportOptions { name: "Mine".into(), accent: Some("teal".into()), accent_apps: true, ..Default::default() };
    let report = pack.export(&out, &options).unwrap();
    assert_eq!(report.themes.len(), 2);
    assert!(matches!(pack.export(&out, &options), Err(Error::DestinationNotEmpty(_))));
    assert!(matches!(pack.export(&out, &ExportOptions { accent: Some("mauve".into()), name: "Z".into(), ..Default::default() }), Err(Error::NoSuchAccent(_))));

    let mut theme = Pack::open(out.join("Mine")).unwrap();
    assert_eq!((theme.layout().kind, theme.index().name()), (LayoutKind::Theme, "Mine"));
    assert!(theme.light_view().problems().is_empty());
    assert_eq!(*theme.read_icon(&id(KCALC), &Variant::default()).unwrap(), *svg("calc teal"));
    theme.split_off(&id(GNOME)).unwrap();
    theme.save().unwrap();
    assert!(fs::symlink_metadata(out.join("Mine").join(GNOME)).unwrap().is_file());
}

#[test]
fn other_folders_are_refused() {
    let d = tempfile::tempdir().unwrap();
    assert!(matches!(Pack::open(d.path()), Err(Error::NotAPack(_))));
}

#[test]
fn sources_follow_unsaved_edits() {
    let (d, mut pack) = open();
    let source = |pack: &Pack, n, dark| pack.source(&id(n), &if dark { pack.dark_view() } else { pack.light_view() });
    assert_eq!(source(&pack, KCALC, false), Some(Source::Disk(pack.root().join("src").join(CALC))));
    assert_eq!(source(&pack, "apps/scalable/maps.svg", true), None);
    assert!(pack.can_be_dark("apps/scalable") && !pack.can_be_dark("places/scalable"));
    pack.replace(&id("apps/scalable/maps.svg"), Side::Light, &svg("new")).unwrap();
    assert_eq!(source(&pack, "apps/scalable/maps.svg", false), Some(Source::Memory(svg("new").into())));
    assert_eq!(pack.unsaved().into_iter().collect::<Vec<_>>(), ["src/apps/scalable/maps.svg"]);
    pack.save().unwrap();
    assert!(pack.unsaved().is_empty() && d.path().exists());
}

fn blue_svg() -> Vec<u8> {
    br##"<svg xmlns="http://www.w3.org/2000/svg"><path fill="#3584e4"/><path fill="#e01b24"/></svg>"##.to_vec()
}

fn text(pack: &Pack, n: &str, accent: &str, dark: bool) -> String {
    let variant = Variant { dark, accent: Some(accent.into()), accent_apps: true };
    String::from_utf8(pack.read_icon(&id(n), &variant).unwrap().to_vec()).unwrap()
}

#[test]
fn accent_versions_follow_a_replacement_in_one_step() {
    let (d, mut pack) = open();
    let before = snapshot(d.path());
    let r = pack.replace(&id(CALC), Side::Light, &blue_svg()).unwrap();
    assert!(!r.accent_unmatched);
    let teal = text(&pack, KCALC, "teal", false);
    assert!(teal.contains("#2190a4") && teal.contains("#e01b24"), "{teal}");
    assert!(text(&pack, CALC, "teal", true).contains("calc dark teal"), "the dark side was left alone");
    pack.undo().unwrap();
    pack.save().unwrap();
    assert_eq!(snapshot(d.path()), before);
}

#[test]
fn a_new_icon_can_be_made_to_follow_the_accent_and_stop_again() {
    let (d, mut pack) = open();
    let maps = id("apps/scalable/maps.svg");
    pack.replace(&maps, Side::Light, &blue_svg()).unwrap();
    pack.replace(&maps, Side::Dark, &blue_svg()).unwrap();
    assert_eq!(pack.accent_rule(&maps), None);
    let rule = AccentRule::Hue(HueRange { from: 195.0, to: 240.0, saturation: 0.4 });
    pack.set_accent_rule(&maps, rule).unwrap();
    pack.save().unwrap();

    let mut pack = Pack::open(d.path()).unwrap();
    assert_eq!(pack.accent_rule(&maps), Some(rule), "the choice is in the pack");
    for dark in [false, true] {
        assert!(text(&pack, "apps/scalable/maps.svg", "teal", dark).contains("#2190a4"));
    }
    // A name split off goes on following.
    pack.add_name(&maps, "marble").unwrap();
    pack.split_off(&id("apps/scalable/marble.svg")).unwrap();
    assert!(text(&pack, "apps/scalable/marble.svg", "teal", true).contains("#2190a4"));

    pack.set_accent_rule(&maps, AccentRule::Off).unwrap();
    assert!(!pack.follows_accent(&maps));
    assert!(text(&pack, "apps/scalable/maps.svg", "teal", false).contains("#3584e4"));
}

#[test]
fn a_folder_changed_in_one_accent_changes_in_all() {
    let (_d, mut pack) = open();
    let folder = id("places/scalable/folder.svg");
    let new = br##"<svg xmlns="http://www.w3.org/2000/svg"><path fill="#3a87e5"/></svg>"##;
    pack.replace(&folder, Side::Light, new).unwrap();
    assert!(text(&pack, "places/scalable/folder.svg", "teal", false).contains("#2190a4"));
    assert_eq!(text(&pack, "places/scalable/folder.svg", "blue", false).as_bytes(), new);
}

#[test]
fn unreadable_settings_are_not_overwritten() {
    let (d, _) = open();
    put(d.path(), SETTINGS_FILE, "oops [");
    let mut pack = Pack::open(d.path()).unwrap();
    assert!(matches!(pack.set_accent_rule(&id(CALC), AccentRule::Off), Err(Error::BadSettings(_))));
    assert!(!pack.is_changed());
}

const LOGO: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\"><path id=\"a\" fill=\"#f00\" d=\"M0 0h10v10z\"/></svg>";

fn recipe(dark: bool) -> Recipe {
    let side = |background| BuildSide { background, logo_color: None };
    Recipe {
        light: side(Background::Template("app-template-white".into())),
        dark: dark.then(|| BuildSide { logo_color: Some("#ffffff".into()), ..side(Background::Colors { top: "#525252".into(), bottom: "#363636".into() }) }),
        size: 0.7,
        x: 1.5,
        y: 0.0,
        crop: Some([0.0, 1.0, 10.0, 8.0]),
    }
}

fn open_with_template() -> (tempfile::TempDir, Pack) {
    let dir = tempfile::tempdir().unwrap();
    source_pack(dir.path());
    put(dir.path(), "make/templates/app-template-white.svg", svg("white tile"));
    let pack = Pack::open(dir.path()).unwrap();
    (dir, pack)
}

#[test]
fn a_built_icon_is_saved_with_what_it_was_built_from() {
    let (d, mut pack) = open_with_template();
    let new = id("apps/scalable/new.svg");
    let before = snapshot(d.path());
    pack.build(&new, &recipe(true), LOGO).unwrap();
    pack.save().unwrap();
    assert_eq!(
        changed(&before, &snapshot(d.path())),
        ["make/generator/dark/new.svg", "pictogram.toml", "pictogram/logos/apps/scalable/new.svg", "src/apps/scalable/new.svg"]
    );
    let mut pack = Pack::open(d.path()).unwrap();
    assert_eq!(pack.recipe(&new).unwrap(), (recipe(true), LOGO.to_owned()));
    assert!(!pack.changed_since_built(&new));
    // Changing the recipe and nothing else is one step.
    pack.build(&new, &Recipe { size: 0.5, ..recipe(true) }, LOGO).unwrap();
    assert!(!pack.changed_since_built(&new));
    pack.undo().unwrap();
    assert!(!pack.is_changed());
    pack.replace(&new, Side::Dark, &svg("by hand")).unwrap();
    assert!(pack.changed_since_built(&new));
}

#[test]
fn building_over_an_icon_keeps_its_names_and_accents() {
    let (d, mut pack) = open_with_template();
    pack.build(&id(KCALC), &recipe(false), LOGO).unwrap();
    assert!(pack.recipe(&id(CALC)).is_some(), "the recipe belongs to the drawing, not the name");
    pack.save().unwrap();
    let read = |p: &str| fs::read_to_string(d.path().join(p)).unwrap();
    assert!(read("src/apps/scalable/calc.svg").contains("pictogram-logo"));
    assert!(read("make/generator/apps/teal/calc.svg").contains("pictogram-logo"));
    assert!(!read("make/generator/dark/calc.svg").contains("pictogram-logo"), "no dark side was asked for");
}

#[test]
fn shapes_of_ones_own_are_kept_for_every_pack() {
    let home = tempfile::tempdir().unwrap();
    let library = Library::new(home.path().join("backgrounds"));
    assert!(library.templates().is_empty(), "a library not made yet holds nothing");
    let tile = String::from_utf8(svg("round tile")).unwrap();
    let added = library.add("My Round Tile.svg", &tile, &[]).unwrap();
    assert_eq!((added.name.as_str(), added.title.as_str()), ("my-round-tile", "My Round Tile"));
    assert_eq!(library.add("again.svg", &tile, &[]).unwrap().name, "my-round-tile", "the same drawing is kept once");
    let other = String::from_utf8(svg("square tile")).unwrap();
    assert_eq!(library.add("my round tile.svg", &other, &[]).unwrap().name, "my-round-tile-2");
    assert_eq!(library.add("app-template-white.svg", &String::from_utf8(svg("3")).unwrap(), &["app-template-white"]).unwrap().name, "app-template-white-2");
    // Names packs keep for other drawings still list.
    assert_eq!(library.add("folder.svg", &String::from_utf8(svg("4")).unwrap(), &[]).unwrap().name, "shape-folder");
    assert!(library.add("broken.svg", "<svg", &[]).is_err());
    assert_eq!(library.templates().len(), 4);
    library.remove("my-round-tile-2").unwrap();
    assert_eq!(library.templates().iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["app-template-white-2", "my-round-tile", "shape-folder"]);
}

#[test]
fn an_icon_built_on_a_shape_of_ones_own_takes_a_copy_into_the_pack() {
    let (d, mut pack) = open_with_template();
    let home = tempfile::tempdir().unwrap();
    let library = Library::new(home.path());
    let shape = library.add("round.svg", &String::from_utf8(svg("round tile")).unwrap(), &[]).unwrap();
    let mine = Recipe { light: BuildSide { background: Background::Template(shape.name.clone()), logo_color: None }, ..recipe(false) };
    let new = id("apps/scalable/new.svg");
    assert!(matches!(pack.build(&new, &mine, LOGO), Err(Error::NoSuchTemplate(_))), "without the library, it isn't known");
    let before = snapshot(d.path());
    pack.build_with(&new, &mine, LOGO, &library.templates()).unwrap();
    pack.save().unwrap();
    assert!(changed(&before, &snapshot(d.path())).contains(&"pictogram/templates/round.svg".to_owned()));
    // With the shape gone from the library, the pack still builds it.
    library.remove("round").unwrap();
    let mut pack = Pack::open(d.path()).unwrap();
    assert!(pack.composer().templates.iter().any(|t| t.name == "round"));
    pack.build(&new, &Recipe { size: 0.5, ..mine }, LOGO).unwrap();
}

#[test]
fn a_recipe_that_cannot_work_changes_nothing() {
    let (_d, mut pack) = open();
    let new = id("apps/scalable/new.svg");
    assert!(matches!(pack.build(&new, &recipe(true), LOGO), Err(Error::NoSuchTemplate(_))));
    assert!(matches!(pack.build(&id("nowhere/x.svg"), &Recipe { light: recipe(true).dark.unwrap(), ..recipe(false) }, LOGO), Err(Error::NoSuchIcon(_))));
    assert!(!pack.is_changed() && pack.undo_label().is_none());
}

#[test]
fn exports_leave_out_what_only_pictogram_needs() {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), "index.theme", INDEX);
    put(dir.path(), "apps/scalable/a.svg", svg("a"));
    put(dir.path(), "apps/scalable/b.png", "\u{89}PNG");
    let mut pack = Pack::open(dir.path()).unwrap();
    assert!(matches!(pack.replace(&id("apps/scalable/b.png"), Side::Light, &svg("x")), Err(Error::NotAnSvgIcon(_))));
    let plain = Recipe { light: recipe(true).dark.unwrap(), ..recipe(false) };
    pack.build(&id("apps/scalable/new.svg"), &plain, LOGO).unwrap();
    let out = tempfile::tempdir().unwrap();
    pack.export(out.path(), &ExportOptions { name: "X".into(), ..Default::default() }).unwrap();
    let files: Vec<_> = snapshot(out.path()).into_keys().collect();
    assert_eq!(files, ["X/apps/scalable/a.svg", "X/apps/scalable/b.png", "X/apps/scalable/new.svg", "X/index.theme"]);
}

fn named(name: &str) -> ExportOptions {
    ExportOptions { name: name.into(), ..Default::default() }
}

#[test]
fn replacing_an_installed_theme_leaves_nothing_behind() {
    let (d, mut pack) = open();
    put(d.path(), "LICENSE", "free");
    put(d.path(), "README.md", "not for themes");
    let mut pack2 = Pack::open(d.path()).unwrap();
    let out = tempfile::tempdir().unwrap();
    pack2.export(out.path(), &named("X")).unwrap();
    assert!(out.path().join("X/LICENSE").exists() && out.path().join("X-dark/LICENSE").exists() && !out.path().join("X/README.md").exists());
    put(out.path(), "X/apps/scalable/old.svg", "old");
    put(out.path(), "Other/file", "mine");
    let before = snapshot(out.path());
    assert_eq!(installed_at(out.path(), &["X".into(), "Y".into()]).len(), 2);
    assert!(matches!(pack2.export(out.path(), &named("X")), Err(Error::DestinationNotEmpty(_))));
    // One that can't be finished keeps the old theme as it was.
    fs::remove_file(d.path().join("src/apps/scalable/maps.svg")).unwrap();
    assert!(pack2.export(out.path(), &ExportOptions { replace: true, ..named("X") }).is_err());
    assert_eq!(snapshot(out.path()), before);

    put(d.path(), "src/apps/scalable/maps.svg", svg("maps"));
    pack.replace(&id("apps/scalable/maps.svg"), Side::Light, &svg("unsaved")).unwrap();
    pack2 = pack.clone();
    pack2.export(out.path(), &ExportOptions { replace: true, ..named("X") }).unwrap();
    assert!(!out.path().join("X/apps/scalable/old.svg").exists());
    assert_eq!(fs::read(out.path().join("X/apps/scalable/maps.svg")).unwrap(), svg("unsaved"));
    let mut left: Vec<_> = fs::read_dir(out.path()).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    left.sort();
    assert_eq!(left, ["Other", "X", "X-dark"]);
}

#[test]
fn a_pack_is_never_exported_over_itself() {
    let (d, pack) = open();
    let out = d.path().join("icons");
    pack.export(&out, &named("X")).unwrap();
    let theme = Pack::open(out.join("X")).unwrap();
    let before = snapshot(&out);
    assert!(matches!(theme.export(&out, &ExportOptions { replace: true, ..named("X") }), Err(Error::OverItself(_))));
    // By way of a link, too.
    symlink(&out, d.path().join("link")).unwrap();
    assert!(matches!(theme.export(d.path().join("link"), &ExportOptions { replace: true, ..named("X") }), Err(Error::OverItself(_))));
    // A linked theme is unlinked, not emptied.
    let other = tempfile::tempdir().unwrap();
    symlink(out.join("X"), other.path().join("Y")).unwrap();
    pack.export(other.path(), &ExportOptions { replace: true, ..named("Y") }).unwrap();
    assert_eq!(snapshot(&out), before);
}

#[test]
fn archives_hold_the_same_as_folders() {
    let (_d, pack) = open();
    let out = tempfile::tempdir().unwrap();
    let file = out.path().join("x.tar.gz");
    let teal = ExportOptions { accent: Some("teal".into()), ..named("X-teal") };
    pack.export_archive(&file, &[named("X"), teal]).unwrap();
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 1);
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    tar::Archive::new(flate2::read::GzDecoder::new(fs::File::open(&file).unwrap())).unpack(a.path()).unwrap();
    pack.export(b.path(), &named("X")).unwrap();
    let names = |d: &std::path::Path| {
        snapshot(d).into_iter().map(|(k, v)| (k, v.split_once('{').map_or(v.clone(), |(_, r)| r.split_once('}').unwrap().1.to_owned()))).collect::<Vec<_>>()
    };
    assert_eq!(names(&a.path().join("X")), names(&b.path().join("X")));
    assert!(a.path().join("X-teal-dark/index.theme").exists());
}

#[test]
fn a_pack_can_start_from_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut pack = Pack::create(dir.path(), "My Pack").unwrap();
    assert_eq!((pack.index().name(), pack.drawings().len(), pack.layout().accents.len()), ("My Pack", 0, 9));
    assert!(pack.can_be_dark("apps/scalable") && pack.can_follow_accent("places/scalable"));
    assert!(matches!(Pack::create(dir.path(), "My Pack"), Err(Error::DestinationNotEmpty(_))));
    assert!(matches!(Pack::create(dir.path(), "../x"), Err(Error::BadPackName(_))));

    // The first icons, each in a folder that doesn't exist yet.
    let (app, folder) = (id("apps/scalable/new.svg"), id("places/scalable/folder.svg"));
    pack.add_icon(&app, &svg("light"), Some(&svg("dark"))).unwrap();
    pack.add_name(&app, "other").unwrap();
    let blue = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 64 64\"><path fill=\"#438de6\" d=\"M0 0\"/></svg>";
    pack.add_icon(&folder, blue.as_bytes(), None).unwrap();
    pack.set_accent_rule(&folder, AccentRule::Swap).unwrap();
    pack.build(&id("apps/scalable/built.svg"), &Recipe { light: recipe(true).dark.unwrap(), ..recipe(true) }, LOGO).unwrap();
    pack.save().unwrap();
    let pack = Pack::open(pack.root()).unwrap();
    assert_eq!((pack.drawings().len(), pack.layout().accents.len()), (3, 9));
    assert!(pack.light_view().problems().is_empty());

    let out = tempfile::tempdir().unwrap();
    let report = pack.export(out.path(), &ExportOptions { accent: Some("red".into()), live_accent: true, ..named("Mine") }).unwrap();
    assert_eq!(report.live, 1);
    let files: Vec<_> = snapshot(out.path()).into_keys().collect();
    assert_eq!(
        files,
        [
            "Mine-dark/apps/scalable/built.svg",
            "Mine-dark/apps/scalable/new.svg",
            "Mine-dark/apps/scalable/other.svg",
            "Mine-dark/index.theme",
            "Mine/apps/scalable/built.svg",
            "Mine/apps/scalable/new.svg",
            "Mine/apps/scalable/other.svg",
            "Mine/index.theme",
            "Mine/places/scalable/folder.svg",
        ]
    );
}
