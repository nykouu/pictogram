//! `pictogram.toml` in the pack's own folder: choices that can't be read back
//! from the icons themselves. Comments and order survive edits.

use toml_edit::{value, Array, DocumentMut, Item, Table};

use crate::{AccentRule, Error, HueRange, IconId, Result};

pub const SETTINGS_FILE: &str = "pictogram.toml";

#[derive(Clone, Debug, Default)]
pub struct Settings {
    doc: DocumentMut,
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
                let number = |item: Option<&toml_edit::Value>| item.and_then(|v| v.as_float().or(v.as_integer().map(|i| i as f64)));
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
        if self.doc.is_empty() && self.doc.trailing().as_str().is_none_or(str::is_empty) {
            self.doc.decor_mut().set_prefix("# Choices made in Pictogram for this icon pack.\n\n");
        }
        let accents = self.doc.entry("accents").or_insert_with(|| {
            let mut table = Table::new();
            table.set_implicit(true);
            Item::Table(table)
        });
        let Some(accents) = accents.as_table_like_mut() else { return };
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
        accents.insert(&key(id), Item::Table(table));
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
