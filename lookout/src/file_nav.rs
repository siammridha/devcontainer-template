use std::time::{Duration, Instant};

use crate::tree::{self, FileRow, Kind, Pick};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub option: bool,
    pub command: bool,
    pub control: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    ExtendUp,
    ExtendDown,
    Right,
    Left,
    OpenAll,
    Rename,
    Open,
    Parent,
    QuickLook,
    ToggleHidden,
    Type(char),
}

pub fn key_for(code: u16, chars: &str, mods: Mods) -> Option<Key> {
    let Mods {
        shift,
        option,
        command,
        control,
    } = mods;
    let plain = !(shift || option || command || control);
    match code {
        126 if command && !(shift || option || control) => Some(Key::Parent),
        125 if command && !(shift || option || control) => Some(Key::Open),
        126 | 125 if !(option || command || control) => Some(match (code, shift) {
            (126, false) => Key::Up,
            (126, true) => Key::ExtendUp,
            (_, false) => Key::Down,
            (_, true) => Key::ExtendDown,
        }),
        124 if option && !(shift || command || control) => Some(Key::OpenAll),
        124 if plain => Some(Key::Right),
        123 if plain => Some(Key::Left),
        36 | 76 if plain => Some(Key::Rename),
        49 if plain => Some(Key::QuickLook),
        47 if command && shift && !(option || control) => Some(Key::ToggleHidden),
        126 | 125 | 124 | 123 | 36 | 76 | 49 | 47 => None,
        _ => {
            let mut chars = chars.chars();
            let ch = chars.next().filter(|_| chars.next().is_none())?;
            // Arrow and function keys report private-use characters.
            let printable = !ch.is_control() && !('\u{f700}'..='\u{f8ff}').contains(&ch);
            (printable && !command && !control).then_some(Key::Type(ch))
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Sel {
    pub selection: Vec<String>,
    pub anchor: Option<String>,
    pub cursor: Option<String>,
}

pub fn step(order: &[String], sel: &Sel, down: bool, extend: bool) -> Sel {
    let at = sel
        .cursor
        .as_deref()
        .and_then(|c| order.iter().position(|p| p == c));
    let next = match at {
        None if down => 0,
        None => order.len().wrapping_sub(1),
        Some(i) if down => (i + 1).min(order.len() - 1),
        Some(i) => i.saturating_sub(1),
    };
    let Some(target) = order.get(next) else {
        return Sel::default();
    };
    if !extend {
        return Sel {
            selection: vec![target.clone()],
            anchor: Some(target.clone()),
            cursor: Some(target.clone()),
        };
    }
    let anchor = match at {
        Some(_) => sel.anchor.clone().or_else(|| sel.cursor.clone()),
        None => Some(target.clone()),
    };
    Sel {
        selection: tree::pick(order, &[], anchor.as_deref(), target, Pick::Range),
        anchor,
        cursor: Some(target.clone()),
    }
}

fn selected<'a>(rows: &'a [FileRow], selection: &'a [String]) -> impl Iterator<Item = &'a FileRow> {
    rows.iter().filter(|r| selection.contains(&r.path))
}

pub fn right(rows: &[FileRow], selection: &[String]) -> Vec<String> {
    selected(rows, selection)
        .filter(|r| matches!(r.kind, Kind::Folder { open: false, .. }))
        .map(|r| r.path.clone())
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Left {
    Close(Vec<String>),
    Select(String),
    Nothing,
}

pub fn left(rows: &[FileRow], selection: &[String], cursor: Option<&str>) -> Left {
    let open: Vec<String> = selected(rows, selection)
        .filter(|r| matches!(r.kind, Kind::Folder { open: true, .. }))
        .map(|r| r.path.clone())
        .collect();
    if !open.is_empty() {
        return Left::Close(open);
    }
    match cursor.and_then(parent) {
        Some(p) => Left::Select(p.to_string()),
        None => Left::Nothing,
    }
}

pub fn parent(path: &str) -> Option<&str> {
    path.rsplit_once('/').map(|(folder, _)| folder)
}

pub fn folders_inside(
    path: &str,
    read_dir: &dyn Fn(&str) -> Vec<String>,
    show_hidden: bool,
) -> Vec<String> {
    let mut found = vec![path.to_string()];
    for entry in read_dir(path) {
        let Some(name) = entry.strip_suffix('/') else {
            continue;
        };
        if !show_hidden && tree::HIDDEN.contains(&name) {
            continue;
        }
        let sub = if path.is_empty() {
            name.to_string()
        } else {
            format!("{path}/{name}")
        };
        found.extend(folders_inside(&sub, read_dir, show_hidden));
    }
    found
}

pub const PAUSE: Duration = Duration::from_secs(1);

pub fn typed(before: &str, last: Option<Instant>, now: Instant, ch: char) -> String {
    match last {
        Some(t) if now.saturating_duration_since(t) <= PAUSE => format!("{before}{ch}"),
        _ => ch.to_string(),
    }
}

pub fn type_select(rows: &[FileRow], typed: &str) -> Option<String> {
    let typed = typed.to_lowercase();
    rows.iter()
        .find(|r| r.name.to_lowercase().starts_with(&typed))
        .map(|r| r.path.clone())
}

pub fn box_pick(before: &[String], boxed: &[String], toggle: bool) -> Vec<String> {
    if !toggle {
        return boxed.to_vec();
    }
    before
        .iter()
        .filter(|p| !boxed.contains(p))
        .chain(boxed.iter().filter(|p| !before.contains(p)))
        .cloned()
        .collect()
}

pub fn spring_close(opened: &[String], drop_dir: Option<&str>) -> Vec<String> {
    let keeps = |folder: &str| {
        drop_dir.is_some_and(|d| {
            d.strip_prefix(folder)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
    };
    opened.iter().filter(|f| !keeps(f)).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::{FileRow, Kind};
    use std::time::{Duration, Instant};

    fn order() -> Vec<String> {
        ["a", "b", "c"].map(String::from).to_vec()
    }

    fn one(p: &str) -> Sel {
        Sel {
            selection: vec![p.into()],
            anchor: Some(p.into()),
            cursor: Some(p.into()),
        }
    }

    fn row(path: &str, kind: Kind) -> FileRow {
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
        FileRow {
            path: path.into(),
            name: name.into(),
            folder: folder.into(),
            depth: 0,
            icon: None,
            kind,
            ignored: false,
        }
    }

    fn folder(path: &str, open: bool) -> FileRow {
        row(path, Kind::Folder { open, status: None })
    }

    fn file(path: &str) -> FileRow {
        row(path, Kind::File { change: None })
    }

    fn strings(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|p| p.to_string()).collect()
    }

    #[test]
    fn down_with_nothing_selected_picks_the_first_row() {
        assert_eq!(step(&order(), &Sel::default(), true, false), one("a"));
    }

    #[test]
    fn up_with_nothing_selected_picks_the_last_row() {
        assert_eq!(step(&order(), &Sel::default(), false, false), one("c"));
    }

    #[test]
    fn down_moves_and_stops_at_the_end() {
        assert_eq!(step(&order(), &one("b"), true, false), one("c"));
        assert_eq!(step(&order(), &one("c"), true, false), one("c"));
    }

    #[test]
    fn shift_down_grows_and_shift_up_shrinks_from_the_anchor() {
        let grown = step(&order(), &one("a"), true, true);
        assert_eq!(
            grown,
            Sel {
                selection: vec!["a".into(), "b".into()],
                anchor: Some("a".into()),
                cursor: Some("b".into())
            }
        );
        assert_eq!(
            step(&order(), &grown, false, true).selection,
            vec!["a".to_string()]
        );
    }

    #[test]
    fn a_cursor_that_left_the_list_counts_as_nothing() {
        assert_eq!(step(&order(), &one("gone"), true, false), one("a"));
    }

    #[test]
    fn keys_map_as_in_finder() {
        let none = Mods {
            shift: false,
            option: false,
            command: false,
            control: false,
        };
        assert_eq!(key_for(126, "", none), Some(Key::Up));
        assert_eq!(
            key_for(
                125,
                "",
                Mods {
                    shift: true,
                    ..none
                }
            ),
            Some(Key::ExtendDown)
        );
        assert_eq!(key_for(124, "", none), Some(Key::Right));
        assert_eq!(
            key_for(
                124,
                "",
                Mods {
                    option: true,
                    ..none
                }
            ),
            Some(Key::OpenAll)
        );
        assert_eq!(key_for(123, "", none), Some(Key::Left));
        assert_eq!(key_for(36, "\r", none), Some(Key::Rename));
        assert_eq!(key_for(76, "\u{3}", none), Some(Key::Rename));
        assert_eq!(
            key_for(
                125,
                "",
                Mods {
                    command: true,
                    ..none
                }
            ),
            Some(Key::Open)
        );
        assert_eq!(
            key_for(
                126,
                "",
                Mods {
                    command: true,
                    ..none
                }
            ),
            Some(Key::Parent)
        );
        assert_eq!(key_for(49, " ", none), Some(Key::QuickLook));
        assert_eq!(
            key_for(
                47,
                ">",
                Mods {
                    command: true,
                    shift: true,
                    ..none
                }
            ),
            Some(Key::ToggleHidden)
        );
        assert_eq!(key_for(0, "a", none), Some(Key::Type('a')));
        assert_eq!(
            key_for(
                0,
                "a",
                Mods {
                    command: true,
                    ..none
                }
            ),
            None
        );
        assert_eq!(key_for(53, "\u{1b}", none), None);
    }

    #[test]
    fn right_opens_selected_closed_folders_only() {
        let rows = [folder("src", false), folder("docs", true), file("a.txt")];
        let selection = strings(&["src", "docs", "a.txt"]);
        assert_eq!(right(&rows, &selection), strings(&["src"]));
    }

    #[test]
    fn left_closes_open_folders_else_selects_the_parent() {
        let rows = [folder("src", true), folder("src/lib", false), file("a.txt")];
        assert_eq!(
            left(&rows, &strings(&["src"]), Some("src")),
            Left::Close(strings(&["src"]))
        );
        assert_eq!(
            left(&rows, &strings(&["src/lib"]), Some("src/lib")),
            Left::Select("src".into())
        );
        assert_eq!(
            left(&rows, &strings(&["a.txt"]), Some("a.txt")),
            Left::Nothing
        );
    }

    #[test]
    fn parent_of_nested_and_top() {
        assert_eq!(parent("src/lib/a.rs"), Some("src/lib"));
        assert_eq!(parent("a"), None);
    }

    #[test]
    fn folders_inside_walks_every_level_and_skips_hidden() {
        let read_dir = |path: &str| match path {
            "src" => strings(&["a/", "c/", "x.rs", ".git/"]),
            "src/a" => strings(&["b/"]),
            _ => Vec::new(),
        };
        assert_eq!(
            folders_inside("src", &read_dir, false),
            strings(&["src", "src/a", "src/a/b", "src/c"])
        );
        assert_eq!(
            folders_inside("src", &read_dir, true),
            strings(&["src", "src/a", "src/a/b", "src/c", "src/.git"])
        );
    }

    #[test]
    fn typing_joins_letters_until_a_pause() {
        let t = Instant::now() + Duration::from_secs(10);
        assert_eq!(typed("", None, t, 'r'), "r");
        assert_eq!(
            typed("r", Some(t - Duration::from_millis(300)), t, 'e'),
            "re"
        );
        assert_eq!(
            typed("re", Some(t - Duration::from_millis(1200)), t, 'm'),
            "m"
        );
    }

    #[test]
    fn type_select_takes_the_first_row_starting_with_the_letters_ignoring_case() {
        let rows = [file("Cargo.toml"), file("README.md"), file("readme-old.md")];
        assert_eq!(type_select(&rows, "rE").as_deref(), Some("README.md"));
        assert_eq!(type_select(&rows, "zz"), None);
    }

    #[test]
    fn box_pick_replaces_or_toggles() {
        assert_eq!(
            box_pick(&strings(&["a"]), &strings(&["b", "c"]), false),
            strings(&["b", "c"])
        );
        assert_eq!(
            box_pick(&strings(&["a"]), &strings(&["b", "c"]), true),
            strings(&["a", "b", "c"])
        );
        assert_eq!(
            box_pick(&strings(&["a", "b"]), &strings(&["b", "c"]), true),
            strings(&["a", "c"])
        );
    }

    #[test]
    fn spring_close_keeps_the_drop_folder_and_its_parents() {
        let opened = strings(&["x", "x/y", "z"]);
        assert_eq!(spring_close(&opened, Some("x/y")), strings(&["z"]));
        assert_eq!(spring_close(&opened, None), opened);
        assert_eq!(
            spring_close(&strings(&["xy"]), Some("x/y")),
            strings(&["xy"])
        );
    }
}
