mod common;

use common::*;
use pictogram_core::*;

fn id(s: &str) -> IconId {
    s.parse().unwrap()
}

const ICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64">
  <rect width="64" height="64" rx="14" fill="#fafafb"/>
  <path d="M20 20h24v24z" fill="#3a87e5"/>
</svg>
"##;

fn variant(accent: &str, dark: bool) -> Variant {
    Variant { dark, accent: Some(accent.into()), accent_apps: true }
}

#[test]
fn marks_are_undone_and_accent_versions_take_the_accent() {
    let dir = tempfile::tempdir().unwrap();
    let mut pack = Pack::create(dir.path(), "P").unwrap();
    let app = id("apps/scalable/thing.svg");
    pack.add_icon(&app, ICON.as_bytes(), Some(ICON.as_bytes())).unwrap();
    pack.set_accent_rule(&app, AccentRule::Swap).unwrap();
    pack.save().unwrap();
    let before = snapshot(pack.root());

    let report = pack.mark_shapes(&app, Side::Light, &[0], Some(ColorRole::Background), Shading::Flat).unwrap();
    assert_eq!(report.names.len(), 1);
    pack.mark_shapes(&app, Side::Light, &[1], Some(ColorRole::Accent), Shading::Flat).unwrap();
    assert_eq!(pack.undo_label(), Some("Mark Accent in thing"));
    let scheme = pack.color_scheme(&app, Side::Light).unwrap();
    assert_eq!(scheme.roles(), [ColorRole::Background, ColorRole::Accent].into());
    assert!(!pack.color_scheme(&app, Side::Dark).unwrap().is_marked(), "the dark side is its own drawing");

    // Each accent version shows its own accent where nothing recolors it.
    let red = String::from_utf8(pack.read_icon(&app, &variant("red", false)).unwrap().to_vec()).unwrap();
    assert!(red.contains(".ColorScheme-Accent { color:#e62d42; }") && red.contains(".ColorScheme-Background { color:#fafafb; }"), "{red}");

    pack.undo().unwrap();
    pack.undo().unwrap();
    pack.save().unwrap();
    assert_eq!(std::fs::read_to_string(pack.root().join("src/apps/scalable/thing.svg")).unwrap(), ICON);
    let _ = before;
}

#[test]
fn a_color_becomes_a_role_and_problems_are_seen() {
    let dir = tempfile::tempdir().unwrap();
    let mut pack = Pack::create(dir.path(), "P").unwrap();
    let app = id("apps/scalable/thing.svg");
    pack.add_icon(&app, ICON.as_bytes(), None).unwrap();
    let view = pack.light_view();
    assert_eq!(pack.scheme_problems(&app, &view), Some(vec![SchemeProblem::NotMarked]));
    assert_eq!(pack.color_to_role(&app, Side::Light, "#3A87E5", ColorRole::Accent).unwrap(), 1);
    assert_eq!(pack.color_to_role(&app, Side::Light, "#123456", ColorRole::Accent).unwrap(), 0);
    let view = pack.light_view();
    // The cache sees the new drawing.
    assert_eq!(pack.scheme_problems(&app, &view), Some(vec![SchemeProblem::FixedColors(vec!["#fafafb".into()])]));
    assert!(matches!(pack.mark_shapes(&app, Side::Light, &[7], Some(ColorRole::Text), Shading::Flat), Err(Error::BadSvg(_))));
}

#[test]
fn the_pack_says_whether_it_follows_the_color_scheme() {
    let dir = tempfile::tempdir().unwrap();
    let mut pack = Pack::create(dir.path(), "P").unwrap();
    assert!(pack.follows_color_scheme(), "new packs do");
    pack.set_follows_color_scheme(false).unwrap();
    assert!(!pack.follows_color_scheme());
    pack.save().unwrap();
    let text = std::fs::read_to_string(pack.root().join("src/index.theme")).unwrap();
    assert!(!text.contains("FollowsColorScheme") && text.contains("Name=P"), "{text}");
    let mut pack = Pack::open(pack.root()).unwrap();
    assert!(!pack.follows_color_scheme());
    pack.set_follows_color_scheme(true).unwrap();
    pack.undo().unwrap();
    assert!(!pack.follows_color_scheme(), "undo reads the index again");
    pack.redo().unwrap();
    assert!(pack.follows_color_scheme());
}

/// Every icon of KDE's Breeze, which uses this convention throughout, reads,
/// recolors and takes a mark and its removal. Runs with `BREEZE_DIR` set.
#[test]
fn breeze_icons_read_and_recolor() {
    let Some(root) = std::env::var_os("BREEZE_DIR") else { return };
    let (mut files, mut with_sheet, mut marked, mut kinds) = (0, 0, 0, std::collections::BTreeMap::<String, usize>::new());
    let mut stack = vec![std::path::PathBuf::from(root)];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                stack.push(path);
                continue;
            }
            if path.extension().is_none_or(|e| e != "svg") || entry.file_type().unwrap().is_symlink() {
                continue;
            }
            let bytes = std::fs::read(&path).unwrap();
            let Ok(found) = scheme::read(&bytes) else { continue };
            files += 1;
            let name = path.display();
            if found.sheet.is_some() {
                with_sheet += 1;
                let dark = scheme::recolor(&bytes, &Palette::dark("#e62d42")).unwrap_or_else(|| panic!("{name}"));
                assert!(scheme::read(&dark).is_ok(), "{name}");
            }
            if found.is_marked() {
                marked += 1;
            }
            let picker = scheme::Picker::new(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
            let (w, h) = picker.size;
            let _ = picker.at(w / 2.0, h / 2.0, 0.5);
            for p in scheme::problems(&bytes).unwrap() {
                let kind = format!("{p:?}").split('(').next().unwrap().to_owned();
                *kinds.entry(kind).or_default() += 1;
            }
            // Marking the first shape and taking the mark away again leaves a drawing.
            if let Some(first) = found.shapes.iter().find(|s| !s.is_group) {
                let once = scheme::mark(&bytes, &[first.index], Some(ColorRole::Accent)).unwrap_or_else(|e| panic!("{name}: {e}"));
                assert_eq!(
                    scheme::read(&once).unwrap().shapes[first.index].role,
                    first.fill.as_ref().or(first.stroke.as_ref()).map(|_| ColorRole::Accent).or(first.role),
                    "{name}"
                );
                scheme::mark(&once, &[first.index], None).unwrap_or_else(|e| panic!("{name}: {e}"));
            }
        }
    }
    eprintln!("{files} drawings, {with_sheet} with a sheet, {marked} marked, problems {kinds:?}");
    assert!(files > 1000 && with_sheet > 1000);
}

/// Every app icon of Adwair has its backdrop found and marked in one step.
/// Runs with `ADWAIR_DIR` set.
#[test]
fn adwairs_backdrops_are_marked_in_one_step() {
    let Some(root) = std::env::var_os("ADWAIR_DIR") else { return };
    let dir = tempfile::tempdir().unwrap();
    copy_tree(std::path::Path::new(&root), dir.path());
    let mut pack = Pack::open(dir.path()).unwrap();
    let apps: Vec<IconId> = pack.drawings().into_iter().map(|d| d.id).filter(|id| id.dir.starts_with("apps") && id.file.ends_with(".svg")).collect();
    let game = apps.iter().find(|id| id.file == "2048.svg").unwrap().clone();
    let bytes = pack.read_drawing(&game, Side::Light).unwrap();
    let started = std::time::Instant::now();
    let shape = scheme::Matcher::same_shape(&bytes, 0).unwrap().unwrap();
    let by_shape = pack.find_shapes(&apps, Side::Light, &shape, |_| {});
    let shape_time = started.elapsed();
    let started = std::time::Instant::now();
    let place = scheme::Matcher::same_place(&bytes, 0).unwrap().unwrap();
    let by_place = pack.find_shapes(&apps, Side::Light, &place, |_| {});
    let place_time = started.elapsed();
    let started = std::time::Instant::now();
    let marks: Vec<_> = by_place.iter().map(|(id, shapes)| (id.clone(), Side::Light, shapes.clone())).collect();
    let changed = pack.mark_many(&marks, Some(ColorRole::Background), Shading::Flat).unwrap();
    let mark_time = started.elapsed();
    eprintln!(
        "{} apps: same shape in {} ({shape_time:?}), same place in {} ({place_time:?}); marked {changed} ({mark_time:?})",
        apps.len(),
        by_shape.len(),
        by_place.len()
    );
    assert!(by_place.len() > apps.len() / 2, "most of Adwair's icons share the backdrop");
    assert_eq!(changed, by_place.len());
    assert_eq!(pack.undo_label().map(str::to_owned), Some(format!("Mark Backdrop in {changed} icons")));
    assert!(pack.color_scheme(&game, Side::Light).unwrap().shapes[0].role == Some(ColorRole::Background));
    pack.undo().unwrap();
    assert!(!pack.is_changed());
}

fn copy_tree(from: &std::path::Path, to: &std::path::Path) {
    let status = std::process::Command::new("cp").arg("-a").arg(format!("{}/.", from.display())).arg(to).status().unwrap();
    assert!(status.success());
}

/// Every shape of Adwair filled with a gradient keeps its shading when
/// marked, looks nearer to how it did than with a flat color, and comes back
/// exactly when unmarked. Runs with `ADWAIR_DIR` set.
#[test]
fn adwairs_gradients_keep_their_shading() {
    let Some(root) = std::env::var_os("ADWAIR_DIR") else { return };
    let mut files = Vec::new();
    let mut dirs = vec![std::path::PathBuf::from(&root).join("src")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == "svg") && !path.to_string_lossy().contains("symbolic") {
                files.push(path);
            }
        }
    }
    files.sort();
    let (mut shapes, mut kept, mut worst) = (0, 0, 0.0f64);
    let mut wrong = Vec::new();
    let (mut total, mut kept_total, mut flat_total) = (0.0, 0.0, 0.0);
    for path in &files {
        let bytes = std::fs::read(path).unwrap();
        let Ok(scheme) = scheme::read(&bytes) else { continue };
        let gradients: Vec<usize> =
            scheme.shapes.iter().filter(|s| !s.is_group && s.fill.as_deref().is_some_and(|f| f.starts_with("url("))).map(|s| s.index).collect();
        if gradients.is_empty() {
            continue;
        }
        let name = path.display();
        // Each shape alone, as one role has one color.
        for &index in &gradients {
            let marked = scheme::mark_with(&bytes, &[index], Some(ColorRole::Accent), Shading::Keep).unwrap_or_else(|e| panic!("{name}: {e}"));
            let after = scheme::read(&marked).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(after.shapes.len(), scheme.shapes.len(), "{name}");
            shapes += 1;
            let copies = String::from_utf8_lossy(&marked).matches("data-pictogram-shading").count();
            kept += copies;
            let off = difference(&bytes, &marked);
            worst = worst.max(off);
            total += off;
            if copies > 0 {
                flat_total += difference(&bytes, &scheme::mark(&bytes, &[index], Some(ColorRole::Accent)).unwrap());
                kept_total += off;
            }
            let back = scheme::mark(&marked, &[index], None).unwrap_or_else(|e| panic!("{name}: {e}"));
            let back_text = String::from_utf8_lossy(&back);
            if back_text.contains("data-pictogram") || back_text.contains("-shading\"") {
                wrong.push(format!("{name} shape {index}: left behind"));
            }
            // A shape that couldn't keep its shading, such as one filled with
            // a pattern, was marked flat and gets a plain color back.
            let off = difference(&bytes, &back);
            if copies > 0 && off >= 0.01 {
                wrong.push(format!("{name} shape {index}: {off:.3} off when unmarked"));
            }
        }
    }
    eprintln!(
        "{} drawings: {shapes} gradient shapes, {kept} kept their shading; at most {worst:.2} off, {:.4} on average; {:.4} kept and {:.4} flat",
        files.len(),
        total / shapes as f64,
        kept_total / kept as f64,
        flat_total / kept as f64
    );
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
    assert!(kept * 10 > shapes * 9, "nearly every gradient shape keeps its shading");
    // Gradients that change hue keep only their light and dark steps, so
    // those look different, but on the whole the drawings are much closer.
    assert!(kept_total < flat_total * 0.7, "kept shading looks closer to the drawing than a flat color");
}

/// How far apart two drawings look, on average over their pixels, out of 255.
fn difference(a: &[u8], b: &[u8]) -> f64 {
    let draw = |svg: &[u8]| {
        let tree = resvg::usvg::Tree::from_data(svg, &Default::default(), &Default::default()).unwrap();
        let mut pixmap = resvg::tiny_skia::Pixmap::new(48, 48).unwrap();
        let size = tree.size();
        let transform = resvg::tiny_skia::Transform::from_scale(48.0 / size.width(), 48.0 / size.height());
        resvg::render(&tree, transform, &mut pixmap.as_mut());
        pixmap.take()
    };
    let (a, b) = (draw(a), draw(b));
    a.iter().zip(&b).map(|(x, y)| f64::from(x.abs_diff(*y))).sum::<f64>() / a.len() as f64
}
