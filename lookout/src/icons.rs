use std::collections::HashMap;

use serde_json::Value;

/// A glyph in one of the theme's fonts; `size` is a percent of the base size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Icon {
    pub id: String,
    pub font: String,
    pub glyph: char,
    pub color: Option<u32>,
    pub size: u32,
}

/// The file-icons theme (`file-icons-icon-theme.json`), matched as VS Code does.
#[derive(Debug, Default)]
pub struct Theme {
    icons: HashMap<String, Icon>,
    file_names: HashMap<String, String>,
    extensions: HashMap<String, String>,
    folders: HashMap<String, String>,
}

fn lowered(value: &Value) -> HashMap<String, String> {
    value
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((k.to_lowercase(), v.as_str()?.to_string())))
        .collect()
}

fn icon(id: &str, def: &Value, fonts: &HashMap<String, String>) -> Option<Icon> {
    let glyph = match def["fontCharacter"].as_str()? {
        code if code.starts_with('\\') => {
            char::from_u32(u32::from_str_radix(&code[1..], 16).ok()?)?
        }
        plain => plain.chars().next()?,
    };
    let size = match def["fontSize"].as_str() {
        Some(size) => size.trim_end_matches('%').parse().ok()?,
        None => 100,
    };
    let color = match def["fontColor"].as_str() {
        Some(color) => Some(u32::from_str_radix(color.trim_start_matches('#'), 16).ok()?),
        None => None,
    };
    Some(Icon {
        id: id.to_string(),
        font: fonts.get(def["fontId"].as_str()?)?.clone(),
        glyph,
        color,
        size,
    })
}

impl Theme {
    pub fn parse(json: &str) -> Result<Self, String> {
        let theme: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
        let fonts: HashMap<String, String> = theme["fonts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|font| {
                let path = font["src"][0]["path"].as_str()?;
                Some((
                    font["id"].as_str()?.to_string(),
                    path.trim_start_matches("./").to_string(),
                ))
            })
            .collect();
        let icons = theme["iconDefinitions"]
            .as_object()
            .ok_or("the icon theme has no iconDefinitions")?
            .iter()
            .filter_map(|(id, def)| Some((id.clone(), icon(id, def, &fonts)?)))
            .collect();
        let mut file_names = lowered(&theme["fileNames"]);
        let mut folders = lowered(&theme["folderNames"]);
        if let Some(file) = theme["file"].as_str() {
            file_names.insert(String::new(), file.to_string());
        }
        if let Some(folder) = theme["folder"].as_str() {
            folders.insert(String::new(), folder.to_string());
        }
        Ok(Theme {
            icons,
            file_names,
            extensions: lowered(&theme["fileExtensions"]),
            folders,
        })
    }

    pub fn file_icon(&self, name: &str) -> Option<Icon> {
        let name = name.to_lowercase();
        let by_extension = || {
            name.match_indices('.')
                .find_map(|(i, _)| self.extensions.get(&name[i + 1..]))
        };
        let id = self
            .file_names
            .get(&name)
            .or_else(by_extension)
            .or_else(|| self.file_names.get(""))?;
        self.icons.get(id).cloned()
    }

    pub fn folder_icon(&self, name: &str) -> Option<Icon> {
        let folders = &self.folders;
        let id = folders
            .get(&name.to_lowercase())
            .or_else(|| folders.get(""))?;
        self.icons.get(id).cloned()
    }
}

#[cfg(test)]
pub fn bundled() -> Theme {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/icons/file-icons-icon-theme.json"
    );
    Theme::parse(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(icon: Option<Icon>) -> String {
        icon.unwrap().id
    }

    #[test]
    fn file_names_win_over_extensions() {
        let theme = bundled();
        assert_eq!(id(theme.file_icon("package.json")), "_npm_medium-red");
        assert_eq!(id(theme.file_icon("index.json")), "_json_medium-cyan");
    }

    #[test]
    fn the_longest_extension_wins() {
        let theme = bundled();
        assert_eq!(id(theme.file_icon("main.rs")), "_rust_medium-maroon");
        assert_eq!(id(theme.file_icon("App.TS")), "_ts_medium-blue");
        assert_eq!(
            id(theme.file_icon("home.blade.php")),
            "_laravel_medium-orange"
        );
        assert_ne!(id(theme.file_icon("home.php")), "_laravel_medium-orange");
    }

    #[test]
    fn unknown_files_and_folders_get_the_plain_icons() {
        let theme = bundled();
        assert_eq!(id(theme.file_icon("marker")), "_file");
        assert_eq!(id(theme.folder_icon("src")), "_folder");
        assert_ne!(id(theme.folder_icon(".github")), "_folder");
    }

    #[test]
    fn icons_carry_font_glyph_color_and_size() {
        let theme = bundled();
        let rust = theme.file_icon("main.rs").unwrap();
        assert_eq!(rust.font, "devopicons.woff2");
        assert_eq!(rust.glyph, '\u{e6a8}');
        assert_eq!(rust.color, Some(0x8f5536));
        assert_eq!(rust.size, 114);
        let ts = theme.file_icon("a.ts").unwrap();
        assert_eq!((ts.font.as_str(), ts.size), ("file-icons.woff2", 100));
        assert_eq!(theme.folder_icon("x").unwrap().color, None);
    }

    #[test]
    fn icons_written_as_a_plain_character_load() {
        let theme = bundled();
        let yaml = theme.file_icon("ci.yml").unwrap();
        assert_eq!((yaml.id.as_str(), yaml.glyph), ("_yaml_medium-red", 'y'));
        let defined = serde_json::from_str::<Value>(
            &std::fs::read_to_string(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/icons/file-icons-icon-theme.json"
            ))
            .unwrap(),
        )
        .unwrap()["iconDefinitions"]
            .as_object()
            .unwrap()
            .len();
        assert_eq!(theme.icons.len(), defined);
    }

    #[test]
    fn every_font_the_theme_names_is_bundled() {
        let theme = bundled();
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/icons");
        for icon in theme.icons.values() {
            assert!(
                std::path::Path::new(dir).join(&icon.font).exists(),
                "{}",
                icon.font
            );
        }
        assert!(Theme::default().file_icon("a.rs").is_none());
    }
}
