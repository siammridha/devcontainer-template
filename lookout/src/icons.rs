/// A glyph in one of the theme's fonts; `size` is a percent of the base size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Icon {
    pub id: &'static str,
    pub font: &'static str,
    pub glyph: char,
    pub color: Option<u32>,
    pub size: u32,
}

struct Def {
    id: (u32, u16),
    font: usize,
    glyph: char,
    color: Option<u32>,
    size: u32,
}

/// A lowercased name and its icon in `ICONS`; `None` when the theme names an icon it does not define.
struct Key {
    name: (u32, u16),
    icon: Option<u16>,
}

// build.rs makes these from `icons/file-icons-icon-theme.json`; the key tables are sorted by name.
include!(concat!(env!("OUT_DIR"), "/icon_theme.rs"));

fn text((at, len): (u32, u16)) -> &'static str {
    &NAMES[at as usize..at as usize + len as usize]
}

fn find(table: &[Key], name: &str) -> Option<Option<u16>> {
    table
        .binary_search_by(|key| text(key.name).cmp(name))
        .ok()
        .map(|i| table[i].icon)
}

fn icon(index: u16) -> Icon {
    let def = &ICONS[index as usize];
    Icon {
        id: text(def.id),
        font: FONTS[def.font],
        glyph: def.glyph,
        color: def.color,
        size: def.size,
    }
}

/// The file-icons theme's icon for a file, matched as VS Code does.
pub fn file_icon(name: &str) -> Option<Icon> {
    let name = name.to_lowercase();
    let by_extension = || {
        name.match_indices('.')
            .find_map(|(i, _)| find(&EXTENSIONS, &name[i + 1..]))
    };
    let index = find(&FILE_NAMES, &name)
        .or_else(by_extension)
        .or_else(|| find(&FILE_NAMES, ""))??;
    Some(icon(index))
}

pub fn folder_icon(name: &str) -> Option<Icon> {
    let index = find(&FOLDERS, &name.to_lowercase()).or_else(|| find(&FOLDERS, ""))??;
    Some(icon(index))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(icon: Option<Icon>) -> &'static str {
        icon.unwrap().id
    }

    #[test]
    fn file_names_win_over_extensions() {
        assert_eq!(id(file_icon("package.json")), "_npm_medium-red");
        assert_eq!(id(file_icon("index.json")), "_json_medium-cyan");
    }

    #[test]
    fn the_longest_extension_wins() {
        assert_eq!(id(file_icon("main.rs")), "_rust_medium-maroon");
        assert_eq!(id(file_icon("App.TS")), "_ts_medium-blue");
        assert_eq!(id(file_icon("home.blade.php")), "_laravel_medium-orange");
        assert_ne!(id(file_icon("home.php")), "_laravel_medium-orange");
    }

    #[test]
    fn unknown_files_and_folders_get_the_plain_icons() {
        assert_eq!(id(file_icon("marker")), "_file");
        assert_eq!(id(folder_icon("src")), "_folder");
        assert_ne!(id(folder_icon(".github")), "_folder");
    }

    #[test]
    fn icons_carry_font_glyph_color_and_size() {
        let rust = file_icon("main.rs").unwrap();
        assert_eq!(rust.font, "devopicons.woff2");
        assert_eq!(rust.glyph, '\u{e6a8}');
        assert_eq!(rust.color, Some(0x8f5536));
        assert_eq!(rust.size, 114);
        let ts = file_icon("a.ts").unwrap();
        assert_eq!((ts.font, ts.size), ("file-icons.woff2", 100));
        assert_eq!(folder_icon("x").unwrap().color, None);
    }

    fn json() -> serde_json::Value {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/icons/file-icons-icon-theme.json"
        );
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn icons_written_as_a_plain_character_load() {
        let yaml = file_icon("ci.yml").unwrap();
        assert_eq!((yaml.id, yaml.glyph), ("_yaml_medium-red", 'y'));
        let defined = json()["iconDefinitions"].as_object().unwrap().len();
        assert_eq!(ICONS.len(), defined);
    }

    #[test]
    fn every_name_in_the_theme_finds_its_icon() {
        let theme = json();
        for (name, want) in theme["fileNames"].as_object().unwrap() {
            assert_eq!(id(file_icon(name)), want, "{name}");
        }
        for (ext, want) in theme["fileExtensions"].as_object().unwrap() {
            assert_eq!(id(file_icon(&format!("x.{ext}"))), want, "{ext}");
        }
        for (name, want) in theme["folderNames"].as_object().unwrap() {
            assert_eq!(id(folder_icon(name)), want, "{name}");
        }
    }

    #[test]
    fn every_font_the_theme_names_is_bundled() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/icons");
        for font in FONTS {
            assert!(std::path::Path::new(dir).join(font).exists(), "{font}");
        }
    }
}
