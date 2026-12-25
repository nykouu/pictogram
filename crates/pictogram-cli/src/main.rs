use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use pictogram_core::scheme::{Matcher, Shading};

use pictogram_core::{
    AccentRule, Background, BuildSide, ColorRole, Drawing, ExportOptions, HueRange, IconId, LayoutKind, Library, Pack, Recipe, Side, View, STANDARD_CURSORS,
};

/// Inspect, edit and export Linux icon packs
#[derive(Parser)]
#[command(name = "pictogram", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show what a pack contains
    Info { pack: PathBuf },
    /// List drawings
    List {
        pack: PathBuf,
        /// Only names containing this text
        #[arg(long)]
        search: Option<String>,
        /// Only app icons without a dark version
        #[arg(long)]
        no_dark: bool,
    },
    /// Show one icon and all of its names
    Show { pack: PathBuf, icon: String },
    /// Give an icon a new SVG, for every name it has
    Replace {
        pack: PathBuf,
        icon: String,
        svg: PathBuf,
        /// Replace or add the dark version
        #[arg(long)]
        dark: bool,
    },
    /// List the backgrounds that icons can be built on: the pack's, then your library's
    Backgrounds { pack: PathBuf },
    /// Keep an SVG as a background for every pack, in your own library
    AddBackground { file: PathBuf },
    /// Stop keeping a background of your library. Icons built on it keep their copy
    RemoveBackground { name: String },
    /// Build an icon from a background and a logo, new or in place of another
    Build {
        pack: PathBuf,
        icon: String,
        logo: PathBuf,
        /// A background's name, or two colors from top to bottom such as #62a0ea,#1c71d8
        #[arg(long, value_parser = background)]
        background: Background,
        /// Background of the dark version. Without it, only the light one is built
        #[arg(long, value_parser = background)]
        dark_background: Option<Background>,
        /// Draw the logo in one color, such as #ffffff
        #[arg(long)]
        logo_color: Option<String>,
        #[arg(long, requires = "dark_background")]
        dark_logo_color: Option<String>,
        /// Size of the logo in percent of the background
        #[arg(long, default_value_t = 70.0)]
        size: f64,
    },
    /// Start an empty pack in a new folder
    New { folder: PathBuf, name: String },
    /// Unpack an archive into a folder and list the packs in it
    Unpack { archive: PathBuf, folder: PathBuf },
    /// Make another name show the same icon
    AddName { pack: PathBuf, icon: String, name: String },
    /// Remove an extra name
    RemoveName { pack: PathBuf, name: String },
    /// Turn an extra name into its own icon
    Split { pack: PathBuf, name: String },
    /// Choose how an icon follows the accent color
    Accent {
        pack: PathBuf,
        icon: String,
        method: Method,
        /// First and last hue in degrees, such as 195-240, or 340-12 for reds
        #[arg(long, value_parser = hues, default_value = "195-240")]
        hues: (f64, f64),
        /// Least saturation of the colors that change, in percent
        #[arg(long, default_value_t = 40.0)]
        saturation: f64,
    },
    /// List an icon's shapes and the desktop colors they take
    Shapes {
        pack: PathBuf,
        icon: String,
        #[arg(long)]
        dark: bool,
    },
    /// Give shapes a desktop color, such as accent or backdrop, or none to take it away
    Mark {
        pack: PathBuf,
        icon: String,
        #[arg(value_parser = role)]
        role: RoleArg,
        /// Numbers from `shapes`. A group stands for the shapes in it
        #[arg(required = true)]
        shapes: Vec<usize>,
        #[arg(long)]
        dark: bool,
        /// Shapes filled with a gradient keep its light and dark steps, as a
        /// see-through white and black copy on top
        #[arg(long)]
        keep_shading: bool,
    },
    /// Give every shape of one color a desktop color, in one icon or with --everywhere in all
    ColorRole {
        pack: PathBuf,
        /// The icon, or anything with --everywhere
        icon: String,
        color: String,
        #[arg(value_parser = role)]
        role: RoleArg,
        #[arg(long)]
        dark: bool,
        /// Every icon in the pack, apart from symbolic ones
        #[arg(long)]
        everywhere: bool,
    },
    /// Give a role to the same shape in every icon, matched by one icon's shape
    MarkMatching {
        pack: PathBuf,
        /// The icon to take the shape from
        icon: String,
        /// Its number, from `shapes`
        shape: usize,
        #[arg(value_parser = role)]
        role: RoleArg,
        /// Match shapes drawn in the same place and size, not only the same geometry
        #[arg(long)]
        place: bool,
        /// Only icons in folders whose path starts with this, such as apps
        #[arg(long, default_value = "")]
        within: String,
        /// Shapes filled with a gradient keep its light and dark steps, as a
        /// see-through white and black copy on top
        #[arg(long)]
        keep_shading: bool,
        #[arg(long)]
        dark: bool,
        /// Show what would be marked, without changing anything
        #[arg(long)]
        dry_run: bool,
    },
    /// List icons that don't follow the desktop's colors yet, and why
    SchemeCheck {
        pack: PathBuf,
        /// Leave out icons that only have no marks yet
        #[arg(long)]
        marked_only: bool,
    },
    /// Say in index.theme whether the icons take the desktop's colors
    FollowsColorScheme {
        pack: PathBuf,
        #[arg(value_parser = clap::builder::BoolishValueParser::new())]
        on: bool,
    },
    /// List the cursors and their names
    Cursors {
        pack: PathBuf,
        /// List the usual cursors the pack doesn't have
        #[arg(long)]
        missing: bool,
    },
    /// Give a cursor new SVG pictures, one for each frame, or add a new cursor
    ReplaceCursor {
        pack: PathBuf,
        cursor: String,
        /// SVG files, or one folder of them taken in name order
        #[arg(required = true)]
        svgs: Vec<PathBuf>,
        /// Time between frames in milliseconds
        #[arg(long)]
        delay: Option<u32>,
        /// Point that clicks, in the picture's pixels, such as 4,4
        #[arg(long, value_parser = point)]
        hotspot: Option<(f64, f64)>,
        /// Size the pictures are drawn for, in pixels
        #[arg(long)]
        nominal: Option<f64>,
    },
    /// Move the point of a cursor that clicks, in the picture's pixels
    Hotspot {
        pack: PathBuf,
        cursor: String,
        #[arg(value_parser = point)]
        at: (f64, f64),
    },
    /// Give a cursor another name
    AddCursorName { pack: PathBuf, cursor: String, name: String },
    /// Remove an extra name of a cursor
    RemoveCursorName { pack: PathBuf, name: String },
    /// Write installable themes into a folder, or into a file that ends in .tar.gz
    Export {
        pack: PathBuf,
        folder: PathBuf,
        #[arg(long)]
        name: Option<String>,
        /// Folder color, such as blue or teal
        #[arg(long)]
        accent: Option<String>,
        /// Color the app icons too
        #[arg(long, requires = "accent")]
        apps: bool,
        /// Let folders follow Plasma's accent color
        #[arg(long)]
        live: bool,
        /// Take the place of themes that are there already
        #[arg(long)]
        replace: bool,
        /// Also write the cursors as a theme of their own
        #[arg(long)]
        cursor_theme: bool,
    },
}

/// A desktop color, or none.
#[derive(Clone)]
struct RoleArg(Option<ColorRole>);

fn role(text: &str) -> Result<RoleArg, String> {
    if text.eq_ignore_ascii_case("none") {
        return Ok(RoleArg(None));
    }
    let names: Vec<_> = ColorRole::ALL.iter().map(|r| r.name()).collect();
    ColorRole::from_name(text).map(|r| RoleArg(Some(r))).ok_or_else(|| format!("use none or one of {}", names.join(", ")))
}

fn point(text: &str) -> Result<(f64, f64), String> {
    let parts = text.split_once(',').and_then(|(a, b)| Some((a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?)));
    parts.filter(|(x, y)| x.is_finite() && y.is_finite()).ok_or("give two numbers, such as 4,4".into())
}

#[derive(Clone, Copy, ValueEnum)]
enum Method {
    /// Looks the same in every accent
    Off,
    /// Shifts a range of hues
    Hue,
    /// Exchanges the accent's own shades, as folders do
    Swap,
}

fn hues(text: &str) -> Result<(f64, f64), String> {
    let parts = text.split_once('-').and_then(|(a, b)| Some((a.trim().parse().ok()?, b.trim().parse().ok()?)));
    parts.filter(|(a, b)| (0.0..=360.0).contains(a) && (0.0..=360.0).contains(b)).ok_or("give two hues from 0 to 360, such as 195-240".into())
}

fn background(text: &str) -> Result<Background, String> {
    Ok(match text.split_once(',') {
        Some((top, bottom)) => Background::Colors { top: top.trim().to_owned(), bottom: bottom.trim().to_owned() },
        None => Background::Template(text.to_owned()),
    })
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Info { pack } => info(&Pack::open(pack)?),
        Command::List { pack, search, no_dark } => {
            let pack = Pack::open(pack)?;
            let q = search.unwrap_or_default().to_lowercase();
            let hit = |d: &Drawing| std::iter::once(&d.id).chain(&d.aliases).any(|i| i.name().to_lowercase().contains(&q));
            for d in pack.drawings().iter().filter(|d| hit(d) && !(no_dark && (d.has_dark || d.id.dir != "apps/scalable"))) {
                println!("{}\t{} names{}", d.id, d.aliases.len() + 1, if d.has_dark { "\tdark" } else { "" });
            }
        }
        Command::Show { pack, icon } => {
            let pack = Pack::open(pack)?;
            let (_, d) = find(&pack, &icon)?;
            println!("{}\ndark version: {}", d.id, if d.has_dark { "yes" } else { "no" });
            println!("names ({}):", d.aliases.len() + 1);
            std::iter::once(&d.id).chain(&d.aliases).for_each(|id| println!("  {}", id.name()));
        }
        Command::Replace { pack, icon, svg, dark } => {
            let mut pack = Pack::open(pack)?;
            let bytes = std::fs::read(&svg).with_context(|| svg.display().to_string())?;
            let (id, _) = find(&pack, &icon)?;
            let report = pack.replace(&id, if dark { Side::Dark } else { Side::Light }, &bytes)?;
            save(&mut pack)?;
            println!("{} names now show it", report.names.len());
            if report.accent_unmatched {
                println!("nothing in it matches the accent colors, so it looks the same in all of them");
            }
            if !report.outdated_accents.is_empty() {
                println!("still the old picture in: {}", report.outdated_accents.join(", "));
            }
        }
        Command::Backgrounds { pack } => {
            let composer = Pack::open(pack)?.composer();
            composer.templates.iter().for_each(|t| println!("{}\t{}", t.name, t.title));
            for t in library()?.templates().iter().filter(|t| !composer.templates.iter().any(|p| p.name == t.name)) {
                println!("{}\t{}\t(your library)", t.name, t.title);
            }
        }
        Command::AddBackground { file } => {
            let text = std::fs::read_to_string(&file).with_context(|| file.display().to_string())?;
            let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let library = library()?;
            let template = library.add(&name, &text, &[])?;
            println!("{}\t{}", template.name, library.path(&template.name).display());
        }
        Command::RemoveBackground { name } => library()?.remove(&name)?,
        Command::Build { pack, icon, logo, background, dark_background, logo_color, dark_logo_color, size } => {
            let mut pack = Pack::open(pack)?;
            let text = std::fs::read_to_string(&logo).with_context(|| logo.display().to_string())?;
            let id = pack.find(&icon).map_or_else(|| IconId::new("apps/scalable", format!("{icon}.svg")), |(id, _)| id);
            let recipe = Recipe {
                light: BuildSide { background, logo_color },
                dark: dark_background.map(|background| BuildSide { background, logo_color: dark_logo_color }),
                size: (size / 100.0).clamp(0.05, 2.0),
                x: 0.0,
                y: 0.0,
                crop: None,
            };
            let more = Library::user().map(|l| l.templates()).unwrap_or_default();
            pack.build_with(&id, &recipe, &text, &more)?;
            save(&mut pack)?;
        }
        Command::New { folder, name } => println!("{}", Pack::create(folder, &name)?.root().display()),
        Command::Unpack { archive, folder } => {
            let done = pictogram_core::unpack(archive, folder)?;
            done.packs.iter().for_each(|(name, path)| println!("{name}\t{}", path.display()));
            if done.skipped > 0 {
                println!("{} unsafe entries were left out", done.skipped);
            }
        }
        Command::AddName { pack, icon, name } => {
            let mut pack = Pack::open(pack)?;
            let (id, _) = find(&pack, &icon)?;
            pack.add_name(&id, &name)?;
            save(&mut pack)?;
        }
        Command::RemoveName { pack, name } => {
            let mut pack = Pack::open(pack)?;
            let (id, _) = find(&pack, &name)?;
            pack.remove_name(&id)?;
            save(&mut pack)?;
        }
        Command::Split { pack, name } => {
            let mut pack = Pack::open(pack)?;
            let (id, _) = find(&pack, &name)?;
            pack.split_off(&id)?;
            save(&mut pack)?;
        }
        Command::Accent { pack, icon, method, hues: (from, to), saturation } => {
            let mut pack = Pack::open(pack)?;
            let (id, _) = find(&pack, &icon)?;
            let rule = match method {
                Method::Off => AccentRule::Off,
                Method::Swap => AccentRule::Swap,
                Method::Hue => AccentRule::Hue(HueRange { from, to, saturation: (saturation / 100.0).clamp(0.0, 1.0) }),
            };
            pack.set_accent_rule(&id, rule)?;
            save(&mut pack)?;
        }
        Command::Shapes { pack, icon, dark } => {
            let pack = Pack::open(pack)?;
            let (id, _) = find(&pack, &icon)?;
            let scheme = pack.color_scheme(&id, side(dark))?;
            for shape in &scheme.shapes {
                let paints: Vec<String> =
                    [("fill", &shape.fill), ("stroke", &shape.stroke)].iter().filter_map(|(k, v)| Some(format!("{k} {}", v.as_ref()?))).collect();
                let role = shape.role.map_or(String::new(), |r| format!("[{}] ", r.name()));
                let name = shape.name.as_deref().map_or(String::new(), |n| format!(" {n}"));
                println!("{:>3}  {}{}{name}  {role}{}", shape.index, "  ".repeat(shape.depth), shape.tag, paints.join(", "));
            }
            match &scheme.sheet {
                Some(colors) => println!("colors: {}", colors.iter().map(|(r, c)| format!("{} {c}", r.name())).collect::<Vec<_>>().join(", ")),
                None => println!("no color sheet"),
            }
        }
        Command::Mark { pack, icon, role: RoleArg(role), shapes, dark, keep_shading } => {
            let mut pack = Pack::open(pack)?;
            let (id, _) = find(&pack, &icon)?;
            pack.mark_shapes(&id, side(dark), &shapes, role, shading(keep_shading))?;
            save(&mut pack)?;
        }
        Command::ColorRole { pack, icon, color, role: RoleArg(role), dark, everywhere } => {
            let mut pack = Pack::open(pack)?;
            let Some(role) = role else { anyhow::bail!("give a role; to take marks away, use mark with none") };
            if everywhere {
                let ids = markable(&pack, "");
                let found = pack.find_shapes(&ids, side(dark), &Matcher::Color(color), |_| {});
                let shapes: usize = found.iter().map(|(_, s)| s.len()).sum();
                let marks: Vec<_> = found.into_iter().map(|(id, s)| (id, side(dark), s)).collect();
                let icons = pack.mark_many(&marks, Some(role), Shading::Flat)?;
                save(&mut pack)?;
                println!("{shapes} shapes in {icons} icons are {} now", role.name());
            } else {
                let (id, _) = find(&pack, &icon)?;
                let n = pack.color_to_role(&id, side(dark), &color, role)?;
                save(&mut pack)?;
                println!("{n} shapes are {} now", role.name());
            }
        }
        Command::MarkMatching { pack, icon, shape, role: RoleArg(role), place, within, dark, dry_run, keep_shading } => {
            let mut pack = Pack::open(pack)?;
            let (id, _) = find(&pack, &icon)?;
            let bytes = pack.read_drawing(&id, side(dark))?;
            let matcher = if place { Matcher::same_place(&bytes, shape)? } else { Matcher::same_shape(&bytes, shape)? };
            let Some(matcher) = matcher else { anyhow::bail!("shape {shape} is a group or isn't drawn; choose one of its shapes") };
            let ids = markable(&pack, &within);
            let found = pack.find_shapes(&ids, side(dark), &matcher, |_| {});
            let shapes: usize = found.iter().map(|(_, s)| s.len()).sum();
            if dry_run {
                for (id, s) in &found {
                    println!("{id}\t{}", s.iter().map(usize::to_string).collect::<Vec<_>>().join(" "));
                }
                println!("{shapes} shapes in {} icons would be marked", found.len());
                return Ok(());
            }
            let marks: Vec<_> = found.into_iter().map(|(id, s)| (id, side(dark), s)).collect();
            let icons = pack.mark_many(&marks, role, shading(keep_shading))?;
            save(&mut pack)?;
            println!("{shapes} shapes in {icons} icons changed");
        }
        Command::SchemeCheck { pack, marked_only } => {
            let pack = Pack::open(pack)?;
            let view = pack.light_view();
            let mut ok = 0;
            for d in pack.drawings().iter().filter(|d| !d.id.dir.contains("symbolic")) {
                let Some(problems) = pack.scheme_problems(&d.id, &view) else { continue };
                let problems: Vec<_> = problems.iter().filter(|p| !(marked_only && **p == pictogram_core::SchemeProblem::NotMarked)).collect();
                if problems.is_empty() {
                    ok += 1;
                }
                for p in problems {
                    println!("{}\t{}", d.id, p.text());
                }
            }
            println!("{ok} icons follow the desktop's colors");
        }
        Command::FollowsColorScheme { pack, on } => {
            let mut pack = Pack::open(pack)?;
            pack.set_follows_color_scheme(on)?;
            save(&mut pack)?;
        }
        Command::Cursors { pack, missing } => {
            let pack = Pack::open(pack)?;
            if missing {
                let has = |n: &str| pack.find_cursor(n).is_some();
                for (name, title, others) in STANDARD_CURSORS {
                    if !has(name) && !others.iter().any(|o| has(o)) {
                        println!("{name}\t{title}");
                    }
                }
            } else {
                for c in pack.cursors() {
                    let kinds = match (c.has_svg, c.has_xcursor) {
                        (true, true) => "svg+xcursor",
                        (true, false) => "svg",
                        _ => "xcursor",
                    };
                    println!("{}\t{kinds}\t{}", c.name, c.aliases.join(" "));
                }
            }
        }
        Command::ReplaceCursor { pack, cursor, svgs, delay, hotspot, nominal } => {
            let mut pack = Pack::open(pack)?;
            let mut files = Vec::new();
            for path in svgs {
                if path.is_dir() {
                    let mut inside: Vec<_> =
                        std::fs::read_dir(&path)?.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "svg")).collect();
                    inside.sort();
                    files.extend(inside);
                } else {
                    files.push(path);
                }
            }
            let svgs = files.iter().map(|f| std::fs::read(f).with_context(|| f.display().to_string())).collect::<Result<Vec<_>>>()?;
            let mut drawing = pack.cursor_from_svgs(&cursor, svgs, delay)?;
            drawing.hotspot = hotspot.unwrap_or(drawing.hotspot);
            drawing.nominal = nominal.unwrap_or(drawing.nominal);
            let is_new = pack.find_cursor(&cursor).is_none();
            pack.set_cursor(&cursor, &drawing)?;
            // A new usual cursor also gets the other names apps ask for it by.
            if let Some((_, _, others)) = STANDARD_CURSORS.iter().find(|(name, _, _)| *name == cursor).filter(|_| is_new) {
                let free: Vec<_> = others.iter().filter(|o| pack.find_cursor(o).is_none()).collect();
                for other in free {
                    pack.add_cursor_name(&cursor, other)?;
                }
            }
            save(&mut pack)?;
        }
        Command::Hotspot { pack, cursor, at } => {
            let mut pack = Pack::open(pack)?;
            pack.set_cursor_hotspot(&cursor, at)?;
            save(&mut pack)?;
        }
        Command::AddCursorName { pack, cursor, name } => {
            let mut pack = Pack::open(pack)?;
            pack.add_cursor_name(&cursor, &name)?;
            save(&mut pack)?;
        }
        Command::RemoveCursorName { pack, name } => {
            let mut pack = Pack::open(pack)?;
            pack.remove_cursor_name(&name)?;
            save(&mut pack)?;
        }
        Command::Export { pack, folder, name, accent, apps, live, replace, cursor_theme } => {
            let pack = Pack::open(pack)?;
            let name = name.unwrap_or_else(|| pack.index().name().to_owned());
            let options = ExportOptions { name, accent, accent_apps: apps, live_accent: live, replace, cursor_theme };
            let is_archive = folder.to_string_lossy().ends_with(".tar.gz");
            let report = if is_archive { pack.export_archive(folder, &[options])? } else { pack.export(folder, &options)? };
            report.themes.iter().for_each(|t| println!("{}", t.display()));
            println!("{} drawings, {} extra names", report.files, report.links);
            if live {
                println!("{} folders follow Plasma's accent", report.live);
                report.not_live.iter().for_each(|id| println!("keeps its color: {id}"));
            }
            if report.light_only > 0 {
                println!("{} names have no dark version and use the light one", report.light_only);
            }
            if report.broken > 0 {
                println!("{} names lead nowhere and were left out", report.broken);
            }
        }
    }
    Ok(())
}

/// SVG icons that can be marked, in folders starting with `within`.
fn markable(pack: &Pack, within: &str) -> Vec<IconId> {
    let ids = pack.drawings().into_iter().map(|d| d.id);
    ids.filter(|id| !id.dir.contains("symbolic") && id.dir.starts_with(within) && id.file.to_ascii_lowercase().ends_with(".svg")).collect()
}

fn side(dark: bool) -> Side {
    if dark {
        Side::Dark
    } else {
        Side::Light
    }
}

fn find(pack: &Pack, name: &str) -> Result<(IconId, Drawing)> {
    pack.find(name).with_context(|| format!("there is no icon called {name}"))
}

fn save(pack: &mut Pack) -> Result<()> {
    let report = pack.save()?;
    report.written.iter().for_each(|p| println!("wrote {p}"));
    report.removed.iter().for_each(|p| println!("removed {p}"));
    Ok(())
}

fn info(pack: &Pack) {
    println!("{}", pack.index().name());
    println!(
        "{}",
        match pack.layout().kind {
            LayoutKind::Theme => "finished theme",
            LayoutKind::Source => "source repo",
        }
    );
    let drawings = pack.drawings();
    println!("\n{:<24}{:>9}{:>9}{:>9}", "folder", "drawings", "names", "dark");
    for dir in pack.used_dirs() {
        let here: Vec<_> = drawings.iter().filter(|d| d.id.dir == dir).collect();
        let names: usize = here.iter().map(|d| d.aliases.len() + 1).sum();
        println!("{dir:<24}{:>9}{names:>9}{:>9}", here.len(), here.iter().filter(|d| d.has_dark).count());
    }
    let cursors = pack.cursors();
    if !cursors.is_empty() {
        let names: usize = cursors.iter().map(|c| 1 + c.aliases.len()).sum();
        println!("\ncursors: {} with {names} names", cursors.len());
    }
    if !pack.layout().accents.is_empty() {
        println!("\naccents: {}", pack.layout().accents.join(", "));
    }
    let report = |label: &str, view: View| {
        for p in view.problems() {
            println!("{label}: {} ({:?})", p.icon, p.resolution);
        }
    };
    report("leads nowhere", pack.light_view());
    for path in pack.unreadable() {
        println!("skipped, name isn't valid text: {path}");
    }
}

fn shading(keep: bool) -> Shading {
    if keep {
        Shading::Keep
    } else {
        Shading::Flat
    }
}

/// The user's own backgrounds, kept for every pack.
fn library() -> Result<Library> {
    Library::user().context("no home folder is known, so there is no library of backgrounds")
}
