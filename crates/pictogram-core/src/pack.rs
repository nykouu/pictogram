use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::SystemTime,
};

use crate::{
    error::IoContext,
    find_accent,
    recolor::{self, AccentRule},
    scheme::{self, ColorRole, Scheme, SchemeProblem, Shading},
    settings::{Planned, Settings, SETTINGS_FILE},
    tree::Tree,
    Background, BuildSide, Composer, Error, IconId, IndexTheme, Layer, Layout, Node, Recipe, Resolution, Result, Role, Template, Variant, View,
};

/// Where backgrounds are looked for: one's own first, then Adwair's place.
const TEMPLATE_DIRS: [&str; 2] = ["pictogram/templates", "make/templates"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Light,
    Dark,
}

/// Where a picture can be read from, usable from any thread.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Disk(PathBuf),
    /// Edited but not saved yet.
    Memory(Arc<[u8]>),
}

/// One picture of the pack and every name that shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drawing {
    pub id: IconId,
    /// Extra names, not counting the drawing's own.
    pub aliases: Vec<IconId>,
    pub has_dark: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplaceReport {
    /// Every name that now shows the new picture, the drawing's own included.
    pub names: Vec<IconId>,
    /// Accent versions that still show the old picture, because their color
    /// isn't one that Pictogram knows.
    pub outdated_accents: Vec<String>,
    /// The icon should follow the accent, but nothing in the new picture does.
    pub accent_unmatched: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SaveReport {
    pub written: Vec<String>,
    pub removed: Vec<String>,
}

/// A file or link together with what it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Content {
    File(Arc<[u8]>),
    Link(String),
}

impl Content {
    fn node(&self) -> Node {
        match self {
            Self::File(_) => Node::File,
            Self::Link(target) => Node::Link(target.clone()),
        }
    }
}

/// What a file looked like when it was first edited, to notice changes that
/// another program makes before the pack is saved.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Fingerprint {
    Missing,
    File { len: u64, modified: Option<SystemTime> },
    Link(String),
    Other,
}

#[derive(Clone)]
struct Change {
    path: String,
    before: Option<Content>,
    after: Option<Content>,
}

#[derive(Clone)]
struct Step {
    label: String,
    changes: Vec<Change>,
}

#[derive(Clone)]
struct Pending {
    content: Option<Content>,
    on_disk: Fingerprint,
}

/// An icon pack opened for editing. A copy shares the files on disk, and can
/// be exported on another thread while editing goes on.
#[derive(Clone)]
pub struct Pack {
    root: PathBuf,
    tree: Tree,
    layout: Layout,
    index: IndexTheme,
    pending: BTreeMap<String, Pending>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// What each drawing lacks to follow the desktop's colors, by file. Shared
    /// by copies, since it is keyed by what the file holds.
    schemes: Arc<Mutex<SchemeCache>>,
}

type SchemeCache = HashMap<String, (Seen, Vec<SchemeProblem>)>;

/// What a file held when it was looked at.
#[derive(Clone)]
enum Seen {
    Memory(Arc<[u8]>),
    Disk(Fingerprint),
}

impl PartialEq for Seen {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Memory(a), Self::Memory(b)) => Arc::ptr_eq(a, b),
            (Self::Disk(a), Self::Disk(b)) => a == b,
            _ => false,
        }
    }
}

impl Pack {
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = fs::canonicalize(root.as_ref()).at(root.as_ref())?;
        let tree = Tree::scan(&root)?;
        let (layout, index) = Layout::detect(&root, &tree)?;
        Ok(Self { root, tree, layout, index, pending: BTreeMap::new(), undo: Vec::new(), redo: Vec::new(), schemes: Arc::default() })
    }

    /// Starts an empty pack in a new folder inside `dest`, with light and dark
    /// app icons and every accent color.
    pub fn create(dest: impl AsRef<Path>, name: &str) -> Result<Self> {
        crate::export::check_pack_name(name)?;
        let root = dest.as_ref().join(name);
        let is_empty = |dir: &Path| fs::read_dir(dir).is_ok_and(|mut d| d.next().is_none());
        if fs::symlink_metadata(&root).is_ok() && !is_empty(&root) {
            return Err(Error::DestinationNotEmpty(root));
        }
        let src = root.join("src");
        fs::create_dir_all(&src).at(&src)?;
        for (file, text) in [(src.join("index.theme"), IndexTheme::new_pack(name)), (root.join(SETTINGS_FILE), Planned::text())] {
            fs::write(&file, text).at(&file)?;
        }
        Self::open(root)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    pub fn index(&self) -> &IndexTheme {
        &self.index
    }

    /// Files that were skipped because their names aren't valid text.
    pub fn unreadable(&self) -> &[String] {
        &self.tree.unreadable
    }

    pub fn view(&self, variant: &Variant) -> Result<View> {
        View::build(&self.tree, &self.layout, &self.index, variant)
    }

    /// The light theme as browsed. Source repos can keep their folders only in
    /// color, so one accent is always chosen: blue, or else the first.
    pub fn browse_variant(&self) -> Variant {
        let accents = &self.layout.accents;
        let accent = accents.iter().find(|a| *a == "blue").or(accents.first()).cloned();
        Variant { dark: false, accent, accent_apps: false }
    }

    pub fn light_view(&self) -> View {
        self.view(&self.browse_variant()).expect("the accent comes from the pack itself")
    }

    pub fn dark_view(&self) -> View {
        self.view(&Variant { dark: true, ..self.browse_variant() }).expect("the accent comes from the pack itself")
    }

    pub fn drawings(&self) -> Vec<Drawing> {
        let (light, dark) = (self.light_view(), self.dark_view());
        let mut aliases: HashMap<IconId, Vec<IconId>> = HashMap::new();
        let mut own = Vec::new();
        for id in light.ids() {
            match light.resolve(id) {
                Resolution::Drawing(d) if d == *id => own.push(d),
                Resolution::Drawing(d) => aliases.entry(d).or_default().push(id.clone()),
                _ => {}
            }
        }
        own.into_iter()
            .map(|id| Drawing { aliases: aliases.remove(&id).unwrap_or_default(), has_dark: matches!(dark.resolve(&id), Resolution::Drawing(_)), id })
            .collect()
    }

    /// The drawing that `name` shows. `name` is either a whole id such as
    /// `apps/scalable/calc.svg` or a bare name, which is looked up among apps first.
    pub fn find(&self, name: &str) -> Option<(IconId, Drawing)> {
        let light = self.light_view();
        let id = match name.parse::<IconId>() {
            Ok(id) => light.contains(&id).then_some(id)?,
            Err(_) => light.ids().filter(|id| id.name() == name).min_by_key(|id| (id.dir.contains("symbolic"), !id.dir.contains("apps")))?.clone(),
        };
        let Resolution::Drawing(target) = light.resolve(&id) else { return None };
        let drawing = self.drawings().into_iter().find(|d| d.id == target)?;
        Some((id, drawing))
    }

    /// Where to read what `id` shows in `view`.
    pub fn source(&self, id: &IconId, view: &View) -> Option<Source> {
        let Resolution::Drawing(at) = view.resolve(id) else { return None };
        let path = view.path(&at)?;
        Some(match self.pending.get(path) {
            Some(Pending { content: Some(Content::File(bytes)), .. }) => Source::Memory(bytes.clone()),
            _ => Source::Disk(self.root.join(path)),
        })
    }

    /// Whether icons in this folder can have a separate dark version.
    pub fn can_be_dark(&self, dir: &str) -> bool {
        self.layout.layer(&Role::Dark).is_some_and(|l| l.path_for(dir, "").is_some())
    }

    /// Paths with edits that aren't saved yet.
    pub fn unsaved(&self) -> BTreeSet<String> {
        self.pending.iter().filter(|(path, p)| !self.same_on_disk(path, p.content.as_ref())).map(|(path, _)| path.clone()).collect()
    }

    /// The SVG or PNG that a theme shows for `id`.
    pub fn read_icon(&self, id: &IconId, variant: &Variant) -> Result<Arc<[u8]>> {
        let view = self.view(variant)?;
        let Resolution::Drawing(at) = view.resolve(id) else { return Err(Error::NoSuchIcon(id.clone())) };
        self.read(&view.entries[&at].path)
    }

    // ---- Editing. Each call is one step to undo, and nothing reaches the
    // disk until `save`.

    /// Gives a drawing a new picture. Every alias follows. On the dark side
    /// this also adds a dark version where there was none.
    pub fn replace(&mut self, id: &IconId, side: Side, svg: &[u8]) -> Result<ReplaceReport> {
        let mut edits = Vec::new();
        let report = self.replace_edits(id, side, svg, &mut edits)?;
        self.apply(crate::trf("Replace {0}", &[&report.names[0].name()]), edits)?;
        Ok(report)
    }

    fn replace_edits(&self, id: &IconId, side: Side, svg: &[u8], edits: &mut Vec<(String, Option<Content>)>) -> Result<ReplaceReport> {
        let views = (self.light_view(), self.dark_view());
        let (target, outdated_accents, accent_unmatched) = self.picture_edits(&views, id, side, svg, edits)?;
        let drawing = self.drawings().into_iter().find(|d| d.id == target).ok_or_else(|| Error::NoSuchIcon(id.clone()))?;
        let names = std::iter::once(drawing.id).chain(drawing.aliases).collect();
        Ok(ReplaceReport { names, outdated_accents, accent_unmatched })
    }

    /// The edits that give a drawing a new picture, with the light and dark
    /// views given, so that many drawings can share them. Says which drawing
    /// it was, its accent versions that are out of date, and whether the
    /// accent rule found nothing to change.
    fn picture_edits(
        &self,
        (light, dark): &(View, View),
        id: &IconId,
        side: Side,
        svg: &[u8],
        edits: &mut Vec<(String, Option<Content>)>,
    ) -> Result<(IconId, Vec<String>, bool)> {
        check_svg(svg)?;
        let Resolution::Drawing(target) = light.resolve(id) else { return Err(Error::NoSuchIcon(id.clone())) };
        if !target.file.to_ascii_lowercase().ends_with(".svg") {
            return Err(Error::NotAnSvgIcon(target));
        }

        let path = match side {
            // Where the picture already is, which may be an accent layer.
            Side::Light => light.entries[&target].path.clone(),
            Side::Dark => {
                // A dark icon can itself be a link, so write what it leads to.
                match dark.resolve(&target) {
                    Resolution::Drawing(at) => dark.entries[&at].path.clone(),
                    _ => self.dark_path(&target)?,
                }
            }
        };
        let written = match side {
            Side::Light => target.clone(),
            // The dark icon's own name, which the link above may have led to.
            Side::Dark => IconId::new(target.dir.clone(), path.rsplit('/').next().unwrap_or(&target.file)),
        };
        edits.push((path, Some(Content::File(svg.into()))));
        let mut outdated_accents = Vec::new();
        let mut accent_unmatched = false;
        if let Some(rule) = self.accent_rule(&target) {
            let text = std::str::from_utf8(svg).expect("checked above");
            outdated_accents = self.accent_edits(&written, side, rule, Some(text), edits);
            accent_unmatched = rule != AccentRule::Off && recolor::matching_colors(text, rule).is_empty();
            // Adwair's generator starts from a copy of its own. Keep it current
            // so that running it later doesn't bring the old picture back.
            if side == Side::Light {
                let own = self.generator_source(&target).filter(|p| self.tree.get(p).is_some());
                edits.extend(own.map(|p| (p, Some(Content::File(svg.into())))));
            }
        }
        Ok((target, outdated_accents, accent_unmatched))
    }

    // ---- Building from a background and a logo

    /// Everything needed to draw built icons: the pack's own backgrounds.
    pub fn composer(&self) -> Composer {
        let mut templates: Vec<Template> = Vec::new();
        for dir in TEMPLATE_DIRS {
            for (file, _) in self.tree.children(dir).filter(|(_, n)| matches!(n, Node::File)) {
                let Some(name) = file.strip_suffix(".svg").filter(|n| !templates.iter().any(|t| t.name == *n)) else { continue };
                let svg = self.read(&format!("{dir}/{file}")).ok().and_then(|b| String::from_utf8(b.to_vec()).ok());
                templates.extend(svg.and_then(|svg| Template::new(name, &svg)));
            }
        }
        Composer { templates }
    }

    /// Icons with a recipe.
    pub fn built(&self) -> BTreeSet<IconId> {
        self.settings().map(|s| s.built().collect()).unwrap_or_default()
    }

    /// How an icon was built, and its logo as it was given.
    pub fn recipe(&self, id: &IconId) -> Option<(Recipe, String)> {
        let Resolution::Drawing(id) = self.light_view().resolve(id) else { return None };
        let recipe = self.settings().ok()?.recipe(&id)?;
        match self.content(&logo_path(&id)).ok()?? {
            Content::File(logo) => Some((recipe, String::from_utf8(logo.to_vec()).ok()?)),
            Content::Link(_) => None,
        }
    }

    /// Whether a built icon has been replaced or edited since, so that
    /// building it again would lose something.
    pub fn changed_since_built(&self, id: &IconId) -> bool {
        let Some((recipe, logo)) = self.recipe(id) else { return false };
        let composer = self.composer();
        let same = |side: &BuildSide, view: View| {
            let Resolution::Drawing(at) = view.resolve(id) else { return false };
            let now = self.read(&view.entries[&at].path);
            matches!((now, composer.compose(side, &recipe, &logo)), (Ok(now), Ok(built)) if *now == *built.as_bytes())
        };
        !same(&recipe.light, self.light_view()) || recipe.dark.as_ref().is_some_and(|d| !same(d, self.dark_view()))
    }

    /// Builds an icon, new or in place of the one that is there. The logo is
    /// kept in the pack beside the recipe, so both can be changed later.
    pub fn build(&mut self, id: &IconId, recipe: &Recipe, logo: &str) -> Result<()> {
        self.build_with(id, recipe, logo, &[])
    }

    /// [`Pack::build`], also able to use backgrounds from outside the pack,
    /// such as the user's [`Library`](crate::Library). One that is used is
    /// copied into the pack, so it can be built again without them.
    pub fn build_with(&mut self, id: &IconId, recipe: &Recipe, logo: &str, more: &[Template]) -> Result<()> {
        let mut composer = self.composer();
        let mut edits = Vec::new();
        for side in std::iter::once(&recipe.light).chain(&recipe.dark) {
            let Background::Template(name) = &side.background else { continue };
            if composer.templates.iter().any(|t| t.name == *name) {
                continue;
            }
            if let Some(template) = more.iter().find(|t| t.name == *name) {
                edits.push((format!("{}/{name}.svg", TEMPLATE_DIRS[0]), Some(Content::File(template.svg.as_bytes().into()))));
                composer.templates.push(template.clone());
            }
        }
        let light = composer.compose(&recipe.light, recipe, logo)?;
        let dark = recipe.dark.as_ref().map(|side| composer.compose(side, recipe, logo)).transpose()?;
        let id = match self.light_view().resolve(id) {
            Resolution::Drawing(target) => {
                self.replace_edits(&target, Side::Light, light.as_bytes(), &mut edits)?;
                if let Some(dark) = &dark {
                    self.replace_edits(&target, Side::Dark, dark.as_bytes(), &mut edits)?;
                }
                target
            }
            _ => {
                let id = id.renamed(id.name())?;
                if !id.file.ends_with(".svg") {
                    return Err(Error::NotAnSvgIcon(id));
                }
                self.add_edits(&id, light.as_bytes(), dark.as_deref().map(str::as_bytes), &mut edits)?;
                id
            }
        };
        let mut settings = self.settings()?;
        settings.set_recipe(&id, recipe);
        edits.push((SETTINGS_FILE.to_owned(), Some(Content::File(settings.to_string().into_bytes().into()))));
        edits.push((logo_path(&id), Some(Content::File(logo.as_bytes().into()))));
        self.apply(crate::trf("Build {0}", &[&id.name()]), edits)
    }

    // ---- Accents

    /// Whether this kind of icon can have a version for each accent.
    pub fn can_follow_accent(&self, dir: &str) -> bool {
        self.layout.layers.iter().any(|l| matches!(&l.role, Role::Accent { dark: false, .. }) && l.path_for(dir, "").is_some())
    }

    /// Whether the pack holds accent versions of this drawing.
    pub fn follows_accent(&self, id: &IconId) -> bool {
        self.layout
            .layers
            .iter()
            .filter(|l| matches!(&l.role, Role::Accent { dark: false, .. }))
            .filter_map(|l| l.path_for(&id.dir, &id.file))
            .any(|p| self.tree.get(&p).is_some())
    }

    /// How a drawing follows the accent: as chosen in `pictogram.toml`, or else
    /// as Adwair does it. `None` when it never has.
    pub fn accent_rule(&self, id: &IconId) -> Option<AccentRule> {
        if let Some(rule) = self.settings().ok()?.accent_rule(id) {
            return Some(rule);
        }
        if !self.follows_accent(id) {
            return None;
        }
        // Folders are drawn in the accent's own shades.
        let is_app = self.dark_path(id).is_ok();
        Some(if is_app { recolor::adwair_rule(id.name()).unwrap_or(AccentRule::Swap) } else { AccentRule::Swap })
    }

    /// The drawing that accent versions are made from.
    pub fn accent_source(&self, id: &IconId, side: Side) -> Result<Option<String>> {
        let view = match side {
            Side::Light => self.light_view(),
            Side::Dark => self.dark_view(),
        };
        let generator = self.generator_source(id).filter(|p| side == Side::Light && self.tree.get(p).is_some());
        let path = match generator {
            Some(path) => path,
            None => match view.resolve(id) {
                Resolution::Drawing(at) => view.entries[&at].path.clone(),
                _ => return Ok(None),
            },
        };
        Ok(String::from_utf8(self.read(&path)?.to_vec()).ok())
    }

    /// Chooses how a drawing follows the accent and makes every version anew,
    /// light and dark.
    pub fn set_accent_rule(&mut self, id: &IconId, rule: AccentRule) -> Result<()> {
        let Resolution::Drawing(id) = self.light_view().resolve(id) else { return Err(Error::NoSuchIcon(id.clone())) };
        if !self.can_follow_accent(&id.dir) {
            return Err(Error::NoAccentLayer(id));
        }
        let mut edits = vec![self.settings_edit(&id, rule)?];
        for side in [Side::Light, Side::Dark] {
            if let Some(svg) = self.accent_source(&id, side)? {
                self.accent_edits(&id, side, rule, Some(&svg), &mut edits);
            }
        }
        self.apply(crate::trf("Change accent of {0}", &[&id.name()]), edits)
    }

    /// Adds the edits that bring the accent versions of one side in line with
    /// `svg`. Gives back the accents it couldn't do.
    fn accent_edits(&self, id: &IconId, side: Side, rule: AccentRule, svg: Option<&str>, edits: &mut Vec<(String, Option<Content>)>) -> Vec<String> {
        let mut unknown = Vec::new();
        let is_app = self.dark_path(id).is_ok();
        for layer in &self.layout.layers {
            let Role::Accent { color, dark } = &layer.role else { continue };
            if *dark != (side == Side::Dark) {
                continue;
            }
            let Some(path) = layer.path_for(&id.dir, &id.file) else { continue };
            if edits.iter().any(|(p, _)| *p == path) {
                continue; // The version being replaced by hand.
            }
            let exists = self.tree.get(&path).is_some();
            let Some(accent) = find_accent(color) else {
                if exists {
                    unknown.push(color.clone());
                }
                continue;
            };
            match svg {
                // Apps fall back to the plain icon. Folders exist only here, so
                // they get the same picture in every accent instead.
                _ if rule == AccentRule::Off && is_app => {
                    if exists {
                        edits.push((path, None));
                    }
                }
                Some(svg) => edits.push((path, Some(Content::File(recolor::recolor(svg, rule, accent, id.name(), is_app).into_bytes().into())))),
                None => {}
            }
        }
        unknown
    }

    // ---- Following the desktop's colors

    /// The file a side of an icon is drawn from.
    fn drawn_from(&self, id: &IconId, side: Side) -> Result<String> {
        let view = match side {
            Side::Light => self.light_view(),
            Side::Dark => self.dark_view(),
        };
        Self::drawn_in(&view, id)
    }

    fn drawn_in(view: &View, id: &IconId) -> Result<String> {
        match view.resolve(id) {
            Resolution::Drawing(at) => Ok(view.entries[&at].path.clone()),
            _ => Err(Error::NoSuchIcon(id.clone())),
        }
    }

    /// The drawing one side of an icon shows, as it is now.
    pub fn read_drawing(&self, id: &IconId, side: Side) -> Result<Arc<[u8]>> {
        self.read(&self.drawn_from(id, side)?)
    }

    /// The shapes of one side of an icon and the colors they take.
    pub fn color_scheme(&self, id: &IconId, side: Side) -> Result<Scheme> {
        scheme::read(&self.read(&self.drawn_from(id, side)?)?)
    }

    /// Gives shapes of one side of an icon a role, or takes it away with
    /// `None`. Accent versions are made again, as after a replace.
    pub fn mark_shapes(&mut self, id: &IconId, side: Side, shapes: &[usize], role: Option<ColorRole>, shading: Shading) -> Result<ReplaceReport> {
        let before = self.read(&self.drawn_from(id, side)?)?;
        let after = scheme::mark_with(&before, shapes, role, shading)?;
        let mut edits = Vec::new();
        let report = self.replace_edits(id, side, &after, &mut edits)?;
        let name = report.names[0].name();
        let label = match role {
            Some(role) => crate::trf("Mark {0} in {1}", &[&role.title(), &name]),
            None => crate::trf("Unmark shapes in {0}", &[&name]),
        };
        self.apply(label, edits)?;
        Ok(report)
    }

    /// The shapes of each icon that `matcher` finds, for the icons given. A
    /// side without a drawing of its own is left out; so are icons where
    /// nothing is found. `progress` hears how many icons are done.
    pub fn find_shapes(&self, ids: &[IconId], side: Side, matcher: &scheme::Matcher, mut progress: impl FnMut(usize)) -> Vec<(IconId, Vec<usize>)> {
        let (light, dark) = (self.light_view(), self.dark_view());
        let view = if side == Side::Light { &light } else { &dark };
        let mut found = Vec::new();
        for (done, id) in ids.iter().enumerate() {
            progress(done);
            let Ok(path) = Self::drawn_in(view, id) else { continue };
            // A dark side that is the light drawing isn't one of its own.
            if side == Side::Dark && Self::drawn_in(&light, id).ok().as_ref() == Some(&path) {
                continue;
            }
            let Ok(bytes) = self.read(&path) else { continue };
            match matcher.find(&bytes) {
                Ok(shapes) if !shapes.is_empty() => found.push((id.clone(), shapes)),
                _ => {}
            }
        }
        progress(ids.len());
        found
    }

    /// Marks shapes in many icons as one step to undo. Says how many icons
    /// changed.
    pub fn mark_many(&mut self, marks: &[(IconId, Side, Vec<usize>)], role: Option<ColorRole>, shading: Shading) -> Result<usize> {
        let views = (self.light_view(), self.dark_view());
        let mut edits = Vec::new();
        let mut changed = 0;
        for (id, side, shapes) in marks.iter().filter(|(_, _, s)| !s.is_empty()) {
            let view = if *side == Side::Light { &views.0 } else { &views.1 };
            let before = self.read(&Self::drawn_in(view, id)?)?;
            let after = scheme::mark_with(&before, shapes, role, shading)?;
            if *after != *before {
                self.picture_edits(&views, id, *side, &after, &mut edits)?;
                changed += 1;
            }
        }
        if changed > 0 {
            let label = match role {
                Some(role) => crate::trn("Mark {0} in {1} icon", "Mark {0} in {1} icons", changed as u64, &[&role.title(), &changed]),
                None => crate::trn("Unmark shapes in {0} icon", "Unmark shapes in {0} icons", changed as u64, &[&changed]),
            };
            self.apply(label, edits)?;
        }
        Ok(changed)
    }

    /// Gives every shape of this color a role. Says how many there were.
    pub fn color_to_role(&mut self, id: &IconId, side: Side, color: &str, role: ColorRole) -> Result<usize> {
        let bytes = self.read(&self.drawn_from(id, side)?)?;
        let shapes = scheme::shapes_with_color(&bytes, color)?;
        if !shapes.is_empty() {
            self.mark_shapes(id, side, &shapes, Some(role), Shading::Flat)?;
        }
        Ok(shapes.len())
    }

    /// What keeps the drawing a view shows for `id` from following the
    /// colors. `None` for one that isn't an SVG or can't be read.
    pub fn scheme_problems(&self, id: &IconId, view: &View) -> Option<Vec<SchemeProblem>> {
        let Resolution::Drawing(at) = view.resolve(id) else { return None };
        let path = view.path(&at)?;
        let lower = path.to_ascii_lowercase();
        if !lower.ends_with(".svg") && !lower.ends_with(".svgz") {
            return None;
        }
        let seen = match self.pending.get(path) {
            Some(Pending { content: Some(Content::File(bytes)), .. }) => Seen::Memory(bytes.clone()),
            _ => Seen::Disk(self.fingerprint(path)),
        };
        let mut cache = self.schemes.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((known, problems)) = cache.get(path) {
            if *known == seen {
                return Some(problems.clone());
            }
        }
        let problems = scheme::problems(&self.read(path).ok()?).ok()?;
        cache.insert(path.to_owned(), (seen, problems.clone()));
        Some(problems)
    }

    /// Whether `index.theme` tells KDE that the icons take the desktop's colors.
    pub fn follows_color_scheme(&self) -> bool {
        self.index.get("FollowsColorScheme").is_some_and(|v| v.eq_ignore_ascii_case("true"))
    }

    pub fn set_follows_color_scheme(&mut self, on: bool) -> Result<()> {
        if on == self.follows_color_scheme() {
            return Ok(());
        }
        let text = self.index.with_key("FollowsColorScheme", on.then_some("true"));
        let label = if on { crate::tr("Follow color scheme") } else { crate::tr("Stop following color scheme") };
        self.apply(label.to_owned(), vec![(self.layout.index_path.clone(), Some(Content::File(text.into_bytes().into())))])
    }

    /// The copy that Adwair's generator starts from, beside the accent folders.
    fn generator_source(&self, id: &IconId) -> Option<String> {
        self.dark_path(id).ok()?;
        let layer = self.layout.layers.iter().find(|l| matches!(&l.role, Role::Accent { dark: false, .. }) && l.path_for(&id.dir, "").is_some())?;
        let (parent, _) = layer.path.rsplit_once('/')?;
        Some(format!("{parent}/{}", id.file))
    }

    fn settings(&self) -> Result<Settings> {
        match self.content(SETTINGS_FILE)? {
            Some(Content::File(bytes)) => Settings::parse(&String::from_utf8_lossy(&bytes)),
            _ => Ok(Settings::default()),
        }
    }

    fn settings_edit(&self, id: &IconId, rule: AccentRule) -> Result<(String, Option<Content>)> {
        let mut settings = self.settings()?;
        settings.set_accent_rule(id, rule);
        Ok((SETTINGS_FILE.to_owned(), Some(Content::File(settings.to_string().into_bytes().into()))))
    }

    /// Adds a new drawing.
    pub fn add_icon(&mut self, id: &IconId, light: &[u8], dark: Option<&[u8]>) -> Result<()> {
        let id = id.renamed(id.name())?;
        let mut edits = Vec::new();
        self.add_edits(&id, light, dark, &mut edits)?;
        self.apply(crate::trf("Add {0}", &[&id.name()]), edits)
    }

    fn add_edits(&self, id: &IconId, light: &[u8], dark: Option<&[u8]>, edits: &mut Vec<(String, Option<Content>)>) -> Result<()> {
        if !self.index.directories().contains(&id.dir.as_str()) {
            return Err(Error::NoSuchIcon(id.clone()));
        }
        self.must_be_free(id)?;
        check_svg(light)?;
        edits.push((self.base_path(id), Some(Content::File(light.into()))));
        if let Some(dark) = dark {
            check_svg(dark)?;
            edits.push((self.dark_path(id)?, Some(Content::File(dark.into()))));
        }
        Ok(())
    }

    /// Makes `name` show the same drawing as `id`.
    pub fn add_name(&mut self, id: &IconId, name: &str) -> Result<IconId> {
        let Resolution::Drawing(target) = self.light_view().resolve(id) else { return Err(Error::NoSuchIcon(id.clone())) };
        let alias = target.renamed(name)?;
        self.must_be_free(&alias)?;
        let layer = self.layout.layer(&Role::Links).or(self.layout.layer(&Role::Base)).expect("every layout has a base");
        let path = layer.path_for(&alias.dir, &alias.file).expect("these layers hold every folder");
        self.apply(crate::trf("Add name {0}", &[&name]), vec![(path, Some(Content::Link(target.file)))])?;
        Ok(alias)
    }

    /// Takes a name away. The drawing and its other names stay, including
    /// names that were linked by way of this one.
    pub fn remove_name(&mut self, alias: &IconId) -> Result<()> {
        let (target, path) = self.alias_path(alias)?;
        let mut edits = vec![(path, None)];
        self.relink_followers(alias, &target, &mut edits);
        self.apply(crate::trf("Remove name {0}", &[&alias.name()]), edits)
    }

    /// Turns a name into a drawing of its own, a copy of what it shows now,
    /// so that it can be changed separately.
    pub fn split_off(&mut self, alias: &IconId) -> Result<()> {
        let (target, path) = self.alias_path(alias)?;
        let light = self.light_view();
        let picture = self.read(&light.entries[&target].path)?;
        let mut edits = vec![(path, None)];
        let new = self.base_path(alias);
        edits.retain(|(p, _)| *p != new);
        edits.push((new, Some(Content::File(picture.clone()))));

        let dark = self.dark_view();
        if let Resolution::Drawing(at) = dark.resolve(alias) {
            edits.push((self.dark_path(alias)?, Some(Content::File(self.read(&dark.entries[&at].path)?))));
        }
        // The new icon goes on following the accent, if the old one did.
        if alias.dir == target.dir && self.follows_accent(&target) {
            let rule = self.accent_rule(&target).expect("it follows one");
            for side in [Side::Light, Side::Dark] {
                if let Some(svg) = self.accent_source(&target, side)? {
                    self.accent_edits(alias, side, rule, Some(&svg), &mut edits);
                }
            }
            edits.push(self.settings_edit(alias, rule)?);
        }
        self.relink_followers(alias, &target, &mut edits);
        self.apply(crate::trf("Split off {0}", &[&alias.name()]), edits)
    }

    pub fn undo(&mut self) -> Result<Option<String>> {
        let Some(step) = self.undo.pop() else { return Ok(None) };
        for c in step.changes.iter().rev() {
            self.stage(&c.path, c.before.clone())?;
        }
        let label = step.label.clone();
        self.redo.push(step);
        Ok(Some(label))
    }

    pub fn redo(&mut self) -> Result<Option<String>> {
        let Some(step) = self.redo.pop() else { return Ok(None) };
        for c in &step.changes {
            self.stage(&c.path, c.after.clone())?;
        }
        let label = step.label.clone();
        self.undo.push(step);
        Ok(Some(label))
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.undo.last().map(|s| s.label.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|s| s.label.as_str())
    }

    /// Whether the pack in memory differs from the one on disk.
    pub fn is_changed(&self) -> bool {
        self.pending.iter().any(|(path, p)| !self.same_on_disk(path, p.content.as_ref()))
    }

    /// Writes the edited files and nothing else. If another program changed
    /// one of them in the meantime, nothing is written at all.
    pub fn save(&mut self) -> Result<SaveReport> {
        let conflicts: Vec<_> = self
            .pending
            .iter()
            .filter(|(path, p)| self.fingerprint(path) != p.on_disk && !self.same_on_disk(path, p.content.as_ref()))
            .map(|(path, _)| PathBuf::from(path))
            .collect();
        if !conflicts.is_empty() {
            return Err(Error::Conflict(conflicts));
        }
        for path in self.pending.keys() {
            self.check_parents(path)?;
        }
        let mut report = SaveReport::default();
        let paths: Vec<String> = self.pending.keys().cloned().collect();
        for path in paths {
            let content = self.pending[&path].content.clone();
            if !self.same_on_disk(&path, content.as_ref()) {
                let full = self.root.join(&path);
                match content {
                    Some(content) => {
                        write_atomic(&full, &content)?;
                        report.written.push(path.clone());
                    }
                    None => {
                        fs::remove_file(&full).at(&full)?;
                        report.removed.push(path.clone());
                    }
                }
            }
            // One at a time, so a failure half way leaves only the rest to save.
            self.pending.remove(&path);
        }
        Ok(report)
    }

    // ---- Helpers

    pub(crate) fn read(&self, path: &str) -> Result<Arc<[u8]>> {
        if let Some(Pending { content: Some(Content::File(bytes)), .. }) = self.pending.get(path) {
            return Ok(bytes.clone());
        }
        let full = self.root.join(path);
        Ok(fs::read(&full).at(&full)?.into())
    }

    pub(crate) fn tree_under(&self, dir: &str) -> Vec<(String, Node)> {
        self.tree.under(dir).map(|(p, n)| (p.to_owned(), n.clone())).collect()
    }

    /// The file on disk, if it isn't waiting to be changed.
    pub(crate) fn unedited(&self, path: &str) -> Option<PathBuf> {
        (!self.pending.contains_key(path)).then(|| self.root.join(path))
    }

    pub(crate) fn base(&self) -> &Layer {
        self.layout.layer(&Role::Base).expect("every layout has a base")
    }

    fn base_path(&self, id: &IconId) -> String {
        self.base().path_for(&id.dir, &id.file).expect("the base holds every folder")
    }

    fn dark_path(&self, id: &IconId) -> Result<String> {
        self.layout.layer(&Role::Dark).and_then(|l| l.path_for(&id.dir, &id.file)).ok_or_else(|| Error::NoDarkLayer(id.dir.clone()))
    }

    fn must_be_free(&self, id: &IconId) -> Result<()> {
        // Checked in every layer, so a name hidden by another is found too.
        let taken = self.layout.layers.iter().filter_map(|l| l.path_for(&id.dir, &id.file)).any(|p| self.tree.get(&p).is_some());
        if taken {
            Err(Error::AlreadyExists(id.clone()))
        } else {
            Ok(())
        }
    }

    fn alias_path(&self, alias: &IconId) -> Result<(IconId, String)> {
        let light = self.light_view();
        match light.resolve(alias) {
            Resolution::Drawing(target) if target != *alias => Ok((target, light.entries[alias].path.clone())),
            Resolution::Drawing(_) => Err(Error::NotAnAlias(alias.clone())),
            _ => Err(Error::NoSuchIcon(alias.clone())),
        }
    }

    /// Points links that go by way of `alias` straight at `target`.
    fn relink_followers(&self, alias: &IconId, target: &IconId, edits: &mut Vec<(String, Option<Content>)>) {
        let light = self.light_view();
        for (id, entry) in &light.entries {
            if let Node::Link(link) = &entry.node {
                if id != alias && crate::tree::join_link(&id.dir, link).as_deref() == Some(alias.path().as_str()) {
                    edits.push((entry.path.clone(), Some(Content::Link(relative(&id.dir, target)))));
                }
            }
        }
    }

    pub(crate) fn content(&self, path: &str) -> Result<Option<Content>> {
        if let Some(p) = self.pending.get(path) {
            return Ok(p.content.clone());
        }
        Ok(match self.tree.get(path) {
            None => None,
            Some(Node::Link(target)) => Some(Content::Link(target.clone())),
            Some(Node::File) => Some(Content::File(self.read(path)?)),
        })
    }

    pub(crate) fn apply(&mut self, label: String, edits: Vec<(String, Option<Content>)>) -> Result<()> {
        let mut changes = Vec::with_capacity(edits.len());
        for (path, after) in edits {
            let before = self.content(&path)?;
            changes.push(Change { path, before, after });
        }
        for c in &changes {
            self.stage(&c.path, c.after.clone())?;
        }
        self.undo.push(Step { label, changes });
        self.redo.clear();
        Ok(())
    }

    fn stage(&mut self, path: &str, content: Option<Content>) -> Result<()> {
        self.tree.set(path, content.as_ref().map(Content::node));
        // The pack reads its index once, so a change to it is read here.
        if path == self.layout.index_path {
            if let Some(Content::File(bytes)) = &content {
                if let Ok(index) = IndexTheme::parse(String::from_utf8_lossy(bytes).into_owned()) {
                    self.index = index;
                }
            }
        }
        match self.pending.get_mut(path) {
            Some(p) => p.content = content,
            None => {
                let on_disk = self.fingerprint(path);
                self.pending.insert(path.to_owned(), Pending { content, on_disk });
            }
        }
        Ok(())
    }

    fn fingerprint(&self, path: &str) -> Fingerprint {
        let full = self.root.join(path);
        match fs::symlink_metadata(&full) {
            Err(_) => Fingerprint::Missing,
            Ok(m) if m.file_type().is_symlink() => Fingerprint::Link(fs::read_link(&full).map(|t| t.to_string_lossy().into_owned()).unwrap_or_default()),
            Ok(m) if m.is_file() => Fingerprint::File { len: m.len(), modified: m.modified().ok() },
            Ok(_) => Fingerprint::Other,
        }
    }

    fn same_on_disk(&self, path: &str, content: Option<&Content>) -> bool {
        match (self.fingerprint(path), content) {
            (Fingerprint::Missing, None) => true,
            (Fingerprint::Link(a), Some(Content::Link(b))) => a == *b,
            (Fingerprint::File { len, .. }, Some(Content::File(bytes))) => {
                len == bytes.len() as u64 && fs::read(self.root.join(path)).is_ok_and(|disk| disk == **bytes)
            }
            _ => false,
        }
    }

    /// Refuses to write through a linked folder, which could lead out of the pack.
    fn check_parents(&self, path: &str) -> Result<()> {
        let mut dir = self.root.clone();
        let mut parts: Vec<_> = path.split('/').collect();
        parts.pop();
        for part in parts {
            dir.push(part);
            match fs::symlink_metadata(&dir) {
                Ok(m) if !m.is_dir() => return Err(Error::UnsafePath(dir)),
                _ => {}
            }
        }
        Ok(())
    }

    /// Folders of the finished theme that hold at least one icon.
    pub fn used_dirs(&self) -> BTreeSet<String> {
        self.light_view().ids().map(|id| id.dir.clone()).collect()
    }
}

fn logo_path(id: &IconId) -> String {
    format!("pictogram/logos/{}/{}.svg", id.dir, id.name())
}

fn relative(dir: &str, target: &IconId) -> String {
    if dir == target.dir {
        target.file.clone()
    } else {
        format!("{}{}", "../".repeat(dir.split('/').count()), target.path())
    }
}

fn check_svg(bytes: &[u8]) -> Result<()> {
    let text = std::str::from_utf8(bytes).map_err(|_| Error::BadSvg(crate::tr("it isn't UTF-8 text").into()))?;
    let options = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(text, options).map_err(|e| Error::BadSvg(e.to_string()))?;
    let root = doc.root_element().tag_name();
    if root.name() != "svg" || root.namespace() != Some("http://www.w3.org/2000/svg") {
        return Err(Error::BadSvg(crate::tr("its first element isn't <svg>").into()));
    }
    Ok(())
}

/// Writes beside the target and renames over it, so that a crash can't leave
/// half a file. A link at the target is replaced, not followed.
fn write_atomic(path: &Path, content: &Content) -> Result<()> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let dir = path.parent().expect("paths are inside the pack");
    fs::create_dir_all(dir).at(dir)?;
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp = dir.join(format!(".pictogram-{}-{n}.tmp", std::process::id()));
    let written = match content {
        Content::Link(target) => std::os::unix::fs::symlink(target, &temp),
        Content::File(bytes) => (|| {
            let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&temp)?;
            file.write_all(bytes)?;
            if let Ok(old) = fs::symlink_metadata(path) {
                if old.is_file() {
                    file.set_permissions(old.permissions())?;
                }
            }
            file.sync_all()
        })(),
    };
    let done = written.and_then(|()| fs::rename(&temp, path));
    if done.is_err() {
        let _ = fs::remove_file(&temp);
    }
    done.at(path)
}
