//! Translated text. English is the source; translations come from the `pictogram` gettext domain.

use std::{
    collections::HashMap,
    fmt::Display,
    sync::{LazyLock, Mutex},
};

pub const DOMAIN: &str = "pictogram";

static SEEN: LazyLock<Mutex<HashMap<&'static str, &'static str>>> = LazyLock::new(Mutex::default);

/// The translation of `text`. Each text is looked up once and kept, so it can stand where a
/// `&'static str` is needed.
pub fn tr(text: &'static str) -> &'static str {
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    seen.entry(text).or_insert_with(|| {
        let t = gettextrs::gettext(text);
        if t == text {
            text
        } else {
            Box::leak(t.into_boxed_str())
        }
    })
}

/// Marks `text` to be translated where it is shown, for text that has to be
/// fixed when the program is built, such as in a `const` table.
pub const fn n_(text: &'static str) -> &'static str {
    text
}

/// The translation of `text`, with `{0}`, `{1}` and so on replaced by `values`. Translations may
/// put them in another order.
pub fn trf(text: &'static str, values: &[&dyn Display]) -> String {
    fill(tr(text), values)
}

/// Picks the singular or plural form for `n`, then fills it like `trf`.
pub fn trn(one: &'static str, many: &'static str, n: u64, values: &[&dyn Display]) -> String {
    fill(&gettextrs::ngettext(one, many, n as u32), values)
}

/// `n` with its digits in groups of three, such as 2,469, the way the
/// language writes them.
pub fn group_digits(n: usize) -> String {
    // Translators: the mark between groups of three digits, as in 2,469 (a
    // comma in English). Use a no-break space if that is what you write.
    let separator = match tr("digit-group-separator") {
        "digit-group-separator" => ",",
        other => other,
    };
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push_str(separator);
        }
        out.push(c);
    }
    out
}

fn fill(text: &str, values: &[&dyn Display]) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('}').and_then(|end| Some((end, after[..end].parse::<usize>().ok()?))) {
            Some((end, n)) if n < values.len() => {
                out.push_str(&values[n].to_string());
                rest = &after[end + 1..];
            }
            _ => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filling() {
        assert_eq!(fill("{1} before {0}", &[&"a", &2]), "2 before a");
        assert_eq!(fill("{x} and {5} stay", &[&1]), "{x} and {5} stay");
        assert_eq!(tr("Untranslated"), "Untranslated");
    }
}
