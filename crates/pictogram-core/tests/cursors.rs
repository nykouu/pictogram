mod common;

use std::{fs, sync::Arc};

use common::*;
use pictogram_core::*;

/// A 32 by 32 arrow-ish drawing, with a mark that tells frames apart.
fn arrow(mark: u8) -> CursorPicture {
    let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"32\" height=\"32\"><path d=\"M4 4v20l6-6h10z\" fill=\"#{mark:02x}0000\"/></svg>");
    CursorPicture::Svg(svg.into_bytes().into())
}

fn drawing(frames: &[u8]) -> CursorDrawing {
    CursorDrawing { frames: frames.iter().map(|m| (arrow(*m), if frames.len() > 1 { 50 } else { 0 })).collect(), nominal: 32.0, hotspot: (4.0, 4.0) }
}

fn files(root: &std::path::Path) -> Vec<String> {
    snapshot(root).into_iter().map(|(k, v)| if v.starts_with("->") { format!("{k} {v}") } else { k }).collect()
}

/// Every file with what it holds, without the times `snapshot` keeps.
fn contents(root: &std::path::Path) -> Vec<(String, Vec<u8>)> {
    snapshot(root)
        .into_keys()
        .map(|k| {
            let p = root.join(&k);
            let v = fs::read_link(&p).map(|l| l.into_os_string().into_encoded_bytes()).unwrap_or_else(|_| fs::read(&p).unwrap());
            (k, v)
        })
        .collect()
}

#[test]
fn a_new_cursor_is_written_in_both_forms() {
    let dir = tempfile::tempdir().unwrap();
    let mut pack = Pack::create(dir.path(), "P").unwrap();
    assert!(pack.cursors().is_empty());
    pack.set_cursor("default", &drawing(&[1])).unwrap();
    pack.add_cursor_name("default", "left_ptr").unwrap();
    pack.set_cursor("wait", &drawing(&[1, 2, 3])).unwrap();
    pack.save().unwrap();
    let root = pack.root().to_owned();
    assert_eq!(
        files(&root),
        [
            "pictogram.toml",
            "src/cursors/default",
            "src/cursors/left_ptr -> default",
            "src/cursors/wait",
            "src/cursors_scalable/default/default.svg",
            "src/cursors_scalable/default/metadata.json",
            "src/cursors_scalable/left_ptr -> default",
            "src/cursors_scalable/wait/metadata.json",
            "src/cursors_scalable/wait/wait_000.svg",
            "src/cursors_scalable/wait/wait_001.svg",
            "src/cursors_scalable/wait/wait_002.svg",
            "src/index.theme",
        ]
    );
    assert_eq!(
        fs::read_to_string(root.join("src/cursors_scalable/default/metadata.json")).unwrap(),
        "[\n  {\"filename\": \"default.svg\", \"hotspot_x\": 4, \"hotspot_y\": 4, \"nominal_size\": 32}\n]\n"
    );
    let pack = Pack::open(&root).unwrap();
    let names: Vec<_> = pack.cursors().into_iter().map(|c| (c.name, c.aliases, c.has_svg, c.has_xcursor)).collect();
    assert_eq!(names, [("default".into(), vec!["left_ptr".to_owned()], true, true), ("wait".into(), vec![], true, true)]);
    let wait = pack.cursor_drawing("wait").unwrap();
    assert_eq!((wait.frames.len(), wait.frames[0].1, wait.nominal, wait.hotspot), (3, 50, 32.0, (4.0, 4.0)));
    assert_eq!(pack.cursor_sizes(), [24, 30, 36, 48, 60, 72, 96]);
}

#[test]
fn replacing_by_any_name_changes_the_cursor_and_can_be_undone() {
    let dir = tempfile::tempdir().unwrap();
    let mut pack = Pack::create(dir.path(), "P").unwrap();
    pack.set_cursor("wait", &drawing(&[1, 2, 3])).unwrap();
    pack.add_cursor_name("wait", "watch").unwrap();
    pack.save().unwrap();
    let before = contents(pack.root());
    // Fewer frames: the ones left over go.
    pack.set_cursor("watch", &drawing(&[9])).unwrap();
    assert_eq!(pack.undo_label(), Some("Replace cursor watch"));
    pack.save().unwrap();
    let now = files(pack.root());
    assert!(now.contains(&"src/cursors_scalable/wait/wait.svg".to_owned()) && !now.iter().any(|f| f.contains("wait_00")));
    assert_eq!(pack.cursor_drawing("watch").unwrap().frames.len(), 1);
    pack.undo().unwrap();
    pack.save().unwrap();
    let after = contents(pack.root());
    assert!(before == after, "undo did not put the files back");
}

#[test]
fn a_hotspot_moves_in_every_size() {
    let dir = tempfile::tempdir().unwrap();
    let mut pack = Pack::create(dir.path(), "P").unwrap();
    pack.set_cursor("default", &drawing(&[1])).unwrap();
    pack.set_cursor_hotspot("default", (16.0, 8.5)).unwrap();
    pack.set_cursor_hotspot("default", (100.0, -3.0)).unwrap();
    let d = pack.cursor_drawing("default").unwrap();
    assert_eq!(d.hotspot, (32.0, 0.0), "kept on the picture");
    pack.undo().unwrap();
    assert_eq!(pack.cursor_drawing("default").unwrap().hotspot, (16.0, 8.5));
    pack.save().unwrap();

    // A theme with only Xcursor files, as most downloaded ones are.
    let other = tempfile::tempdir().unwrap();
    put(other.path(), "index.theme", "[Icon Theme]\nName=X\nDirectories=\n");
    put(other.path(), "cursors/default", fs::read(pack.root().join("src/cursors/default")).unwrap());
    let mut x = Pack::open(other.path()).unwrap();
    let only = x.find_cursor("default").unwrap();
    assert!(only.has_xcursor && !only.has_svg);
    let d = x.cursor_drawing("default").unwrap();
    assert!(matches!(d.frames[0].0, CursorPicture::Pixels { width: 96, height: 96, .. }));
    assert_eq!((d.nominal, d.hotspot), (96.0, (48.0, 25.0)));
    x.set_cursor_hotspot("default", (12.0, 12.0)).unwrap();
    x.save().unwrap();
    let mut x = Pack::open(other.path()).unwrap();
    assert_eq!(x.cursor_drawing("default").unwrap().hotspot, (12.0, 12.0));
    assert_eq!(x.cursor_sizes(), [24, 30, 36, 48, 60, 72, 96], "every size is still there");
    assert!(x
        .set_cursor(
            "default",
            &CursorDrawing { frames: vec![(CursorPicture::Pixels { width: 1, height: 1, rgba: Arc::from(&[0u8; 4][..]) }, 0)], ..drawing(&[1]) }
        )
        .is_err());
}

#[test]
fn names_are_shared_between_both_forms() {
    let dir = tempfile::tempdir().unwrap();
    let mut pack = Pack::create(dir.path(), "P").unwrap();
    pack.set_cursor("pointer", &drawing(&[1])).unwrap();
    pack.add_cursor_name("pointer", "hand2").unwrap();
    pack.add_cursor_name("hand2", "hand1").unwrap();
    assert!(matches!(pack.add_cursor_name("pointer", "hand1"), Err(Error::CursorExists(_))));
    assert!(matches!(pack.add_cursor_name("pointer", "../x"), Err(Error::BadCursorName(_))));
    assert!(matches!(pack.remove_cursor_name("pointer"), Err(Error::NotACursorAlias(_))));
    assert_eq!(pack.find_cursor("hand1").unwrap().aliases, ["hand1", "hand2"]);
    pack.remove_cursor_name("hand2").unwrap();
    assert_eq!(pack.find_cursor("pointer").unwrap().aliases, ["hand1"]);
    pack.save().unwrap();

    // A name only one form has is given to the other when the cursor is redrawn.
    link(pack.root(), "src/cursors/pointing_hand", "pointer");
    let mut pack = Pack::open(pack.root()).unwrap();
    pack.set_cursor("pointing_hand", &drawing(&[2])).unwrap();
    pack.save().unwrap();
    assert_eq!(fs::read_link(pack.root().join("src/cursors_scalable/pointing_hand")).unwrap().to_str(), Some("pointer"));
}

#[test]
fn bad_cursors_are_refused_and_change_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut pack = Pack::create(dir.path(), "P").unwrap();
    let bad = CursorDrawing { frames: vec![(CursorPicture::Svg(b"not svg".to_vec().into()), 0)], ..drawing(&[1]) };
    assert!(pack.set_cursor("default", &bad).is_err());
    assert!(pack.set_cursor("default", &CursorDrawing { nominal: 0.0, ..drawing(&[1]) }).is_err());
    assert!(pack.set_cursor("default", &CursorDrawing { frames: vec![], ..drawing(&[1]) }).is_err());
    assert!(matches!(pack.cursor_drawing("nothing"), Err(Error::NoSuchCursor(_))));
    assert!(!pack.is_changed());

    // Metadata that points outside the cursor's folder is not followed.
    put(pack.root(), "src/cursors_scalable/x/metadata.json", "[{\"filename\": \"../../index.theme\", \"nominal_size\": 24}]");
    let pack = Pack::open(pack.root()).unwrap();
    assert!(matches!(pack.cursor_drawing("x"), Err(Error::BadCursor(_))));
}

#[test]
fn cursors_are_exported_with_the_pack_and_on_their_own() {
    let dir = tempfile::tempdir().unwrap();
    let mut pack = Pack::create(dir.path(), "P").unwrap();
    pack.set_cursor("default", &drawing(&[1])).unwrap();
    pack.add_cursor_name("default", "left_ptr").unwrap();
    let out = tempfile::tempdir().unwrap();
    let options = ExportOptions { name: "P".into(), cursor_theme: true, ..Default::default() };
    pack.export(out.path(), &options).unwrap();
    let all = files(out.path());
    for wanted in
        ["P/cursors/default", "P/cursors/left_ptr -> default", "P/cursors_scalable/default/metadata.json", "P-cursors/cursors/default", "P-cursors/index.theme"]
    {
        assert!(all.iter().any(|f| f == wanted), "{wanted} is not in {all:?}");
    }
    assert!(!all.iter().any(|f| f.starts_with("P-cursors/apps") || f.starts_with("P-dark/cursors")));
    let index = fs::read_to_string(out.path().join("P-cursors/index.theme")).unwrap();
    assert!(index.contains("Name=P Cursors") && index.contains("Inherits=Adwaita,breeze,hicolor"), "{index}");
    // Nothing to put in a cursor theme, so none is made.
    let empty = Pack::create(dir.path(), "Q").unwrap();
    empty.export(out.path(), &ExportOptions { name: "Q".into(), cursor_theme: true, ..Default::default() }).unwrap();
    assert!(!out.path().join("Q-cursors").exists());
}

/// Every cursor of Adwair reads, and redrawing one changes only its own files.
#[test]
fn adwairs_cursors_open_and_redraw() {
    let Some(root) = std::env::var_os("ADWAIR_DIR") else { return };
    let mut pack = Pack::open(&root).unwrap();
    let cursors = pack.cursors();
    let names: usize = cursors.iter().map(|c| 1 + c.aliases.len()).sum();
    assert!(cursors.len() > 30 && names > 80, "{} cursors, {names} names", cursors.len());
    for c in &cursors {
        pack.cursor_drawing(&c.name).unwrap_or_else(|e| panic!("{}: {e}", c.name));
    }
    let wait = pack.cursor_drawing("watch").unwrap();
    pack.set_cursor("watch", &wait).unwrap();
    let mut changed: Vec<_> = pack.unsaved().into_iter().collect();
    changed.sort();
    // The same drawings again: only the files built from them are written.
    assert_eq!(changed, ["src/cursors/wait", "src/cursors_scalable/wait/metadata.json"]);
    pack.undo().unwrap();
    assert!(!pack.is_changed());
}

#[test]
fn new_pictures_keep_the_hotspot_in_proportion() {
    let dir = tempfile::tempdir().unwrap();
    let mut pack = Pack::create(dir.path(), "P").unwrap();
    let big =
        |w: u32| format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{w}\"><rect width=\"{w}\" height=\"{w}\"/></svg>").into_bytes();
    let fresh = pack.cursor_from_svgs("text", vec![big(24)], None).unwrap();
    assert_eq!((fresh.nominal, fresh.hotspot, fresh.frames[0].1), (24.0, (0.0, 0.0), 0));
    pack.set_cursor("text", &CursorDrawing { hotspot: (12.0, 6.0), ..fresh }).unwrap();
    let again = pack.cursor_from_svgs("text", vec![big(48), big(48)], None).unwrap();
    assert_eq!((again.nominal, again.hotspot, again.frames[1].1), (48.0, (24.0, 12.0), 50));
    assert_eq!(pack.cursor_from_svgs("text", vec![big(48), big(48)], Some(80)).unwrap().frames[0].1, 80);
    assert!(pack.cursor_from_svgs("text", vec![], None).is_err());
}
