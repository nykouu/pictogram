//! Checks against the real Adwair repo. Set `ADWAIR_DIR` to a clean copy:
//! `ADWAIR_DIR=~/Projects/Adwair cargo test --release --test adwair`

mod common;

use common::*;
use pictogram_core::*;

fn dir() -> Option<std::path::PathBuf> {
    let dir = std::env::var_os("ADWAIR_DIR").map(Into::into);
    if dir.is_none() {
        eprintln!("skipped: ADWAIR_DIR is not set");
    }
    dir
}

#[test]
fn opening_and_saving_changes_nothing() {
    let Some(dir) = dir() else { return };
    let before = snapshot(&dir);
    let mut pack = Pack::open(&dir).unwrap();
    assert!(pack.drawings().len() > 4000);
    pack.save().unwrap();
    assert!(changed(&before, &snapshot(&dir)).is_empty());
}

#[test]
fn every_drawing_would_be_accepted_back() {
    let Some(dir) = dir() else { return };
    let mut pack = Pack::open(&dir).unwrap();
    let mut refused = Vec::new();
    let mut remade = 0;
    for d in pack.drawings().iter().filter(|d| d.id.dir == "apps/scalable").step_by(10) {
        let bytes = pack.read_icon(&d.id, &pack.browse_variant()).unwrap();
        if let Err(e) = pack.replace(&d.id, Side::Light, &bytes) {
            refused.push(format!("{}: {e}", d.id));
        }
        // Some of Adwair's accent versions were made from another drawing than
        // the icon itself, so replacing remakes them.
        if pack.is_changed() {
            assert!(pack.follows_accent(&d.id), "{}: putting the same picture back is not a change", d.id);
            pack.undo().unwrap();
            remade += 1;
        }
    }
    assert!(refused.is_empty(), "{refused:#?}");
    assert!(remade < 5 && !pack.is_changed());
}

/// Compares with the files that Adwair's own generator made.
#[test]
fn recoloring_matches_adwairs_generator() {
    let Some(dir) = dir() else { return };
    let generator = dir.join("make/generator");
    let read = |p: std::path::PathBuf| std::fs::read_to_string(p).unwrap();
    let pack = Pack::open(&dir).unwrap();
    let (mut same, mut close, mut wrong) = (0, 0, Vec::new());
    let mut check = |got: String, want: String, what: String| {
        if got == want {
            same += 1;
        } else if colors(&got) == colors(&want) {
            close += 1; // Written out differently, but the same colors.
        } else {
            wrong.push(format!("{what}: {:?} instead of {:?}", colors(&got), colors(&want)));
        }
    };
    for accent in &ACCENTS {
        for file in std::fs::read_dir(generator.join("colors/blue")).unwrap() {
            let file = file.unwrap().file_name().into_string().unwrap();
            let blue = read(generator.join("colors/blue").join(&file));
            let got = recolor(&blue, AccentRule::Swap, accent, file.trim_end_matches(".svg"), false);
            check(got, read(generator.join("colors").join(accent.name).join(&file)), format!("{} {file}", accent.name));
        }
        for (from, to) in [("apps", "apps"), ("dark", "dark")] {
            for file in std::fs::read_dir(generator.join(to).join("blue")).unwrap() {
                let file = file.unwrap().file_name().into_string().unwrap();
                let id = IconId::new("apps/scalable", &file);
                let rule = pack.accent_rule(&id).expect("every one of these has a rule");
                let got = recolor(&read(generator.join(from).join(&file)), rule, accent, id.name(), true);
                check(got, read(generator.join(to).join(accent.name).join(&file)), format!("{to} {} {file}", accent.name));
            }
        }
    }
    println!("{same} identical, {close} with the same colors, {} different", wrong.len());
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert!(same > 900);
}
