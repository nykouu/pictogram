use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use pictogram_core::{AccentRule, Background, BuildSide, Drawing, HueRange, ExportOptions, IconId, LayoutKind, Pack, Recipe, Side, View};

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
    /// List the backgrounds that icons can be built on
    Backgrounds { pack: PathBuf },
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
    },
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
        Command::Backgrounds { pack } => Pack::open(pack)?.composer().templates.iter().for_each(|t| println!("{}\t{}", t.name, t.title)),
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
            pack.build(&id, &recipe, &text)?;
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
        Command::Export { pack, folder, name, accent, apps, live, replace } => {
            let pack = Pack::open(pack)?;
            let name = name.unwrap_or_else(|| pack.index().name().to_owned());
            let options = ExportOptions { name, accent, accent_apps: apps, live_accent: live, replace };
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
    println!("{}", match pack.layout().kind { LayoutKind::Theme => "finished theme", LayoutKind::Source => "source repo" });
    let drawings = pack.drawings();
    println!("\n{:<24}{:>9}{:>9}{:>9}", "folder", "drawings", "names", "dark");
    for dir in pack.used_dirs() {
        let here: Vec<_> = drawings.iter().filter(|d| d.id.dir == dir).collect();
        let names: usize = here.iter().map(|d| d.aliases.len() + 1).sum();
        println!("{dir:<24}{:>9}{names:>9}{:>9}", here.len(), here.iter().filter(|d| d.has_dark).count());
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
