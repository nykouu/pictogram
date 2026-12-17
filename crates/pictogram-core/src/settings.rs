//! `pictogram.toml` in the pack's own folder: choices that can't be read back
//! from the icons themselves. Comments and order survive edits.

use toml_edit::{value, Array, DocumentMut, InlineTable, Item, Table};

use crate::{AccentRule, Background, BuildSide, Recipe, Error, HueRange, IconId, Result};

pub const SETTINGS_FILE: &str = "pictogram.toml";

#[derive(Clone, Debug, Default)]
pub struct Settings {
    doc: DocumentMut,
}

/// The part of the settings that a new pack starts with.
#[derive(Default)]
pub(crate) struct Planned {
    pub dark: bool,
    pub accents: Vec<String>,
}

impl Planned {
    pub fn read(root: &std::path::Path) -> Self {
        let text = std::fs::read_to_string(root.join(SETTINGS_FILE)).unwrap_or_default();
        // A file that can't be read is reported once something needs it.
        let Ok(doc) = text.parse::<DocumentMut>() else { return Self::default() };
        let Some(pack) = doc.get("pack") else { return Self::default() };
        let accents = pack.get("accents").and_then(Item::as_array).into_iter().flatten().filter_map(|a| a.as_str());
        Self {
            dark: pack.get("dark").and_then(Item::as_bool).unwrap_or(false),
            accents: accents.filter(|a| crate::find_accent(a).is_some()).map(str::to_owned).collect(),
        }
    }

    pub fn text() -> String {
        let accents: Vec<_> = crate::ACCENTS.iter().map(|a| format!("\"{}\"", a.name)).collect();
        format!("# Choices made in Pictogram for this icon pack.\n\n[pack]\ndark = true\naccents = [{}]\n", accents.join(", "))
    }
}

fn numeric(value: &toml_edit::Value) -> Option<f64> {
    value.as_float().or(value.as_integer().map(|i| i as f64)).filter(|n| n.is_finite())
}

fn build_side(item: &Item) -> Option<BuildSide> {
    let background = item.get("background")?;
    let background = match background.as_str() {
        Some(name) => Background::Template(name.to_owned()),
        None => {
            let colors = background.as_array()?;
            let color = |i| colors.get(i).and_then(|c| c.as_str()).map(str::to_owned);
            Background::Colors { top: color(0)?, bottom: color(1)? }
        }
    };
    Some(BuildSide { background, logo_color: item.get("logo").and_then(Item::as_str).map(str::to_owned) })
}

fn key(id: &IconId) -> String {
    format!("{}/{}", id.dir, id.name())
}

impl Settings {
    pub fn parse(text: &str) -> Result<Self> {
        Ok(Self { doc: text.parse().map_err(|e: toml_edit::TomlError| Error::BadSettings(e.message().to_owned()))? })
    }

    pub fn accent_rule(&self, id: &IconId) -> Option<AccentRule> {
        let table = self.doc.get("accents")?.get(key(id))?;
        match table.get("method")?.as_str()? {
            "off" => Some(AccentRule::Off),
            "swap" => Some(AccentRule::Swap),
            "hue" => {
                let hues = table.get("hues")?.as_array()?;
                let number = |item: Option<&toml_edit::Value>| item.and_then(numeric);
                Some(AccentRule::Hue(HueRange {
                    from: number(hues.get(0))?.clamp(0.0, 360.0),
                    to: number(hues.get(1))?.clamp(0.0, 360.0),
                    saturation: number(table.get("saturation").and_then(Item::as_value))?.clamp(0.0, 1.0),
                }))
            }
            _ => None,
        }
    }

    pub fn set_accent_rule(&mut self, id: &IconId, rule: AccentRule) {
        let mut table = Table::new();
        match rule {
            AccentRule::Off => table["method"] = value("off"),
            AccentRule::Swap => table["method"] = value("swap"),
            AccentRule::Hue(range) => {
                table["method"] = value("hue");
                let mut hues = Array::new();
                hues.push(range.from.round() as i64);
                hues.push(range.to.round() as i64);
                table["hues"] = value(hues);
                table["saturation"] = value((range.saturation * 100.0).round() / 100.0);
            }
        }
        self.insert("accents", id, table);
    }

    fn insert(&mut self, section: &str, id: &IconId, table: Table) {
        if self.doc.is_empty() && self.doc.trailing().as_str().is_none_or(str::is_empty) {
            self.doc.decor_mut().set_prefix("# Choices made in Pictogram for this icon pack.\n\n");
        }
        let items = self.doc.entry(section).or_insert_with(|| {
            let mut table = Table::new();
            table.set_implicit(true);
            Item::Table(table)
        });
        if let Some(items) = items.as_table_like_mut() {
            items.insert(&key(id), Item::Table(table));
        }
    }

    /// How an icon was built from a background and a logo.
    pub fn recipe(&self, id: &IconId) -> Option<Recipe> {
        let table = self.doc.get("built")?.get(key(id))?;
        let number = |name: &str| numeric(table.get(name)?.as_value()?);
        let crop = table.get("crop").and_then(Item::as_array).map(|a| a.iter().filter_map(numeric).collect::<Vec<_>>());
        Some(Recipe {
            light: build_side(table.get("light")?)?,
            dark: table.get("dark").and_then(build_side),
            size: number("size")?.clamp(0.05, 2.0),
            x: number("x").unwrap_or(0.0).clamp(-64.0, 64.0),
            y: number("y").unwrap_or(0.0).clamp(-64.0, 64.0),
            crop: crop.and_then(|c| <[f64; 4]>::try_from(c).ok()),
        })
    }

    pub fn built(&self) -> impl Iterator<Item = IconId> + '_ {
        let keys = self.doc.get("built").and_then(Item::as_table_like).into_iter().flat_map(|t| t.iter());
        keys.filter_map(|(key, _)| format!("{key}.svg").parse().ok())
    }

    pub fn set_recipe(&mut self, id: &IconId, recipe: &Recipe) {
        let side = |side: &BuildSide| {
            let mut table = InlineTable::new();
            match &side.background {
                Background::Template(name) => drop(table.insert("background", name.as_str().into())),
                Background::Colors { top, bottom } => {
                    table.insert("background", Array::from_iter([top.as_str(), bottom.as_str()]).into());
                }
            }
            if let Some(color) = &side.logo_color {
                table.insert("logo", color.as_str().into());
            }
            value(table)
        };
        let short = |n: f64| (n * 1000.0).round() / 1000.0;
        let mut table = Table::new();
        table["light"] = side(&recipe.light);
        if let Some(dark) = &recipe.dark {
            table["dark"] = side(dark);
        }
        table["size"] = value(short(recipe.size));
        table["x"] = value(short(recipe.x));
        table["y"] = value(short(recipe.y));
        if let Some(crop) = recipe.crop {
            table["crop"] = value(Array::from_iter(crop));
        }
        self.insert("built", id, table);
    }
}

impl std::fmt::Display for Settings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.doc.fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_survive_a_round_trip_and_comments_stay() {
        let (a, b) = (IconId::new("apps/scalable", "org.x.App.svg"), IconId::new("apps/scalable", "b.svg"));
        let hue = AccentRule::Hue(HueRange { from: 340.0, to: 12.0, saturation: 0.45 });
        let mut s = Settings::parse("# mine\n[other]\nkeep = 1 # yes\n").unwrap();
        s.set_accent_rule(&a, hue);
        s.set_accent_rule(&b, AccentRule::Off);
        let text = s.to_string();
        assert!(text.contains("# mine") && text.contains("keep = 1 # yes"), "{text}");
        let again = Settings::parse(&text).unwrap();
        assert_eq!(again.accent_rule(&a), Some(hue));
        assert_eq!(again.accent_rule(&b), Some(AccentRule::Off));
        assert_eq!(again.accent_rule(&IconId::new("x", "y.svg")), None);
        assert!(Settings::parse("not toml at all").is_err());
    }
}
