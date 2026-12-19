use crate::{Error, Result};

/// What `index.theme` says about one icon folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirInfo {
    /// Such as `Applications` or `Places`; empty when the theme doesn't say.
    pub context: String,
    pub size: u32,
    pub scale: u32,
    pub scalable: bool,
}

/// `index.theme`, kept as text so that comments, order and spacing survive.
#[derive(Clone, Debug)]
pub struct IndexTheme {
    text: String,
}

impl IndexTheme {
    pub fn parse(text: impl Into<String>) -> Result<Self> {
        let index = Self { text: text.into() };
        if index.get("Directories").is_none() {
            return Err(Error::BadIndex);
        }
        Ok(index)
    }

    /// A key of the `[Icon Theme]` section.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.section("Icon Theme").find_map(|line| {
            let (k, v) = line.split_once('=')?;
            (k.trim() == key).then_some(v.trim())
        })
    }

    fn section<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> {
        self.text
            .lines()
            .skip_while(move |l| l.trim().strip_prefix('[').and_then(|l| l.strip_suffix(']')) != Some(name))
            .skip(1)
            .take_while(|l| !l.trim_start().starts_with('['))
            .filter(|l| !l.trim_start().starts_with('#'))
    }

    pub fn dir_info(&self, dir: &str) -> DirInfo {
        let mut info = DirInfo { scale: 1, ..Default::default() };
        for (key, value) in self.section(dir).filter_map(|l| l.split_once('=')) {
            let value = value.trim();
            match key.trim() {
                "Context" => info.context = value.to_owned(),
                "Size" => info.size = value.parse().unwrap_or(0),
                "Scale" => info.scale = value.parse().unwrap_or(1),
                "Type" => info.scalable = value.eq_ignore_ascii_case("scalable"),
                _ => {}
            }
        }
        info
    }

    pub fn name(&self) -> &str {
        self.get("Name").unwrap_or("")
    }

    /// Every icon folder the theme declares, including the scaled ones.
    pub fn directories(&self) -> Vec<&str> {
        ["Directories", "ScaledDirectories"]
            .iter()
            .filter_map(|k| self.get(k))
            .flat_map(|v| v.split(','))
            .map(|d| d.trim().trim_end_matches('/'))
            .filter(|d| !d.is_empty())
            .collect()
    }

    /// For a pack that starts from nothing. What it doesn't have yet comes from
    /// the icons of GNOME and KDE.
    pub(crate) fn new_pack(name: &str) -> String {
        const KINDS: [(&str, &str); 7] = [
            ("apps", "Applications"),
            ("places", "Places"),
            ("mimetypes", "MimeTypes"),
            ("devices", "Devices"),
            ("categories", "Categories"),
            ("actions", "Actions"),
            ("status", "Status"),
        ];
        let dirs = || KINDS.into_iter().flat_map(|(dir, context)| [(format!("{dir}/scalable"), context, 64), (format!("{dir}/symbolic"), context, 16)]);
        let list: Vec<_> = dirs().map(|(dir, ..)| dir).collect();
        let mut text = format!(
            "[Icon Theme]\nName={name}\nComment=Made with Pictogram\nInherits=Adwaita,breeze,hicolor\nExample=folder\n\
             FollowsColorScheme=true\nKDE-Extensions=.svg\n\nDirectories={}\n",
            list.join(",")
        );
        for (dir, context, size) in dirs() {
            text.push_str(&format!("\n[{dir}]\nSize={size}\nContext={context}\nType=Scalable\nMinSize=16\nMaxSize=512\n"));
        }
        text
    }

    /// Tells KDE that the icons take the desktop's colors.
    pub(crate) fn following_colors(&self) -> Self {
        if self.get("FollowsColorScheme").is_some_and(|v| v.eq_ignore_ascii_case("true")) {
            return self.clone();
        }
        Self { text: self.with_key("FollowsColorScheme", Some("true")) }
    }

    /// The same file with a key of `[Icon Theme]` set, or taken away with
    /// `None`. Nothing else changes.
    pub(crate) fn with_key(&self, key: &str, value: Option<&str>) -> String {
        let mut text = String::new();
        let mut in_theme = false;
        for line in self.text.split_inclusive('\n') {
            let t = line.trim();
            if in_theme && t.split_once('=').is_some_and(|(k, _)| k.trim() == key) {
                continue;
            }
            text.push_str(line);
            if t.starts_with('[') {
                in_theme = t == "[Icon Theme]";
                if let Some(value) = value.filter(|_| in_theme) {
                    text.push_str(if line.ends_with('\n') { "" } else { "\n" });
                    text.push_str(&format!("{key}={value}\n"));
                }
            }
        }
        text
    }

    /// The same file with another theme name. Nothing else changes.
    pub fn with_name(&self, name: &str) -> String {
        let mut in_theme = false;
        self.text
            .split_inclusive('\n')
            .map(|line| {
                let t = line.trim();
                if t.starts_with('[') {
                    in_theme = t == "[Icon Theme]";
                }
                if in_theme && t.split_once('=').is_some_and(|(k, _)| k.trim() == "Name") {
                    let end = if line.ends_with('\n') { "\n" } else { "" };
                    format!("Name={name}{end}")
                } else {
                    line.to_owned()
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "# hi\n[Icon Theme]\nName=Old\nName[de]=Alt\nDirectories=a/b, c/d,\n\n[a/b]\nName=keep\nSize=16\n";

    #[test]
    fn reads_keys_and_directories() {
        let i = IndexTheme::parse(TEXT).unwrap();
        assert_eq!(i.name(), "Old");
        assert_eq!(i.directories(), ["a/b", "c/d"]);
        assert_eq!(i.get("Size"), None);
    }

    #[test]
    fn reads_folder_sections() {
        let text = format!("{TEXT}Context=Applications\nType=Scalable\n");
        let info = IndexTheme::parse(text).unwrap().dir_info("a/b");
        assert_eq!(info, DirInfo { context: "Applications".into(), size: 16, scale: 1, scalable: true });
    }

    #[test]
    fn renaming_touches_one_line() {
        let i = IndexTheme::parse(TEXT).unwrap();
        assert_eq!(i.with_name("New"), TEXT.replace("Name=Old", "Name=New"));
    }

    #[test]
    fn colors_are_followed_once() {
        let with = |line: &str| IndexTheme::parse(TEXT.replace("Name=Old\n", &format!("Name=Old\n{line}"))).unwrap().following_colors();
        for index in [with(""), with("FollowsColorScheme=false\n"), with("FollowsColorScheme=true\n")] {
            assert_eq!(index.get("FollowsColorScheme"), Some("true"));
            assert_eq!(index.text.matches("FollowsColorScheme").count(), 1);
            assert_eq!(index.name(), "Old");
        }
    }

    #[test]
    fn rejects_other_files() {
        assert!(IndexTheme::parse("[Desktop Entry]\nName=x\n").is_err());
    }
}
