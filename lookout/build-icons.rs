use std::collections::BTreeMap;
use std::fmt::Write;

use serde_json::Value;

const THEME: &str = "icons/file-icons-icon-theme.json";

#[derive(Default)]
struct Names(String);

impl Names {
    fn add(&mut self, s: &str) -> String {
        let at = self.0.len();
        self.0.push_str(s);
        format!("({at}, {})", s.len())
    }
}

fn icon(def: &Value, fonts: &[(String, String)]) -> Option<(usize, char, Option<u32>, u32)> {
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
    let font = fonts
        .iter()
        .position(|(id, _)| Some(id.as_str()) == def["fontId"].as_str())?;
    Some((font, glyph, color, size))
}

fn keys(
    out: &mut String,
    names: &mut Names,
    table: &str,
    map: BTreeMap<String, String>,
    index: &BTreeMap<&str, usize>,
) {
    writeln!(out, "static {table}: [Key; {}] = [", map.len()).unwrap();
    for (name, id) in map {
        let icon = index.get(id.as_str()).map(|&i| i as u16);
        writeln!(
            out,
            "    Key {{ name: {}, icon: {icon:?} }},",
            names.add(&name)
        )
        .unwrap();
    }
    out.push_str("];\n");
}

fn lowered(value: &Value) -> BTreeMap<String, String> {
    value
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((k.to_lowercase(), v.as_str()?.to_string())))
        .collect()
}

fn main() {
    println!("cargo:rerun-if-changed={THEME}");
    let theme: Value = serde_json::from_str(&std::fs::read_to_string(THEME).unwrap()).unwrap();
    let fonts: Vec<(String, String)> = theme["fonts"]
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
    let defs: Vec<(&String, _)> = theme["iconDefinitions"]
        .as_object()
        .expect("the icon theme has no iconDefinitions")
        .iter()
        .filter_map(|(id, def)| Some((id, icon(def, &fonts)?)))
        .collect();
    let index: BTreeMap<&str, usize> = defs
        .iter()
        .enumerate()
        .map(|(i, (id, _))| (id.as_str(), i))
        .collect();

    let mut names = Names::default();
    let mut out = String::new();
    writeln!(
        out,
        "static FONTS: [&str; {}] = {:?};",
        fonts.len(),
        fonts.iter().map(|f| &f.1).collect::<Vec<_>>()
    )
    .unwrap();
    writeln!(out, "static ICONS: [Def; {}] = [", defs.len()).unwrap();
    for (id, (font, glyph, color, size)) in &defs {
        let id = names.add(id);
        writeln!(out, "    Def {{ id: {id}, font: {font}, glyph: {glyph:?}, color: {color:?}, size: {size} }},").unwrap();
    }
    out.push_str("];\n");
    let mut file_names = lowered(&theme["fileNames"]);
    let mut folders = lowered(&theme["folderNames"]);
    if let Some(file) = theme["file"].as_str() {
        file_names.insert(String::new(), file.to_string());
    }
    if let Some(folder) = theme["folder"].as_str() {
        folders.insert(String::new(), folder.to_string());
    }
    keys(&mut out, &mut names, "FILE_NAMES", file_names, &index);
    keys(
        &mut out,
        &mut names,
        "EXTENSIONS",
        lowered(&theme["fileExtensions"]),
        &index,
    );
    keys(&mut out, &mut names, "FOLDERS", folders, &index);
    writeln!(out, "static NAMES: &str = {:?};", names.0).unwrap();
    let path = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("icon_theme.rs");
    std::fs::write(path, out).unwrap();
}
