use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};

use crate::git::{Change, Repo, Status};
use crate::icons::{self, Icon};
use crate::sessions::Sessions;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Folder { open: bool, status: Option<Status> },
    File { change: Option<Change> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRow {
    pub path: String,
    pub name: String,
    pub folder: String,
    pub depth: usize,
    pub icon: Option<Icon>,
    pub kind: Kind,
    pub ignored: bool,
}

fn split(path: &str) -> (&str, &str) {
    match path.rsplit_once('/') {
        Some((folder, name)) => (folder, name),
        None => ("", path),
    }
}

pub fn change_rows(changes: &[Change]) -> Vec<FileRow> {
    let mut rows = changes
        .iter()
        .map(|c| {
            let nested_repo = c.path.ends_with('/');
            let (folder, name) = split(c.path.trim_end_matches('/'));
            FileRow {
                path: c.path.clone(),
                name: name.to_string(),
                folder: folder.to_string(),
                depth: 0,
                icon: if nested_repo {
                    icons::folder_icon(name)
                } else {
                    icons::file_icon(name)
                },
                kind: Kind::File {
                    change: Some(c.clone()),
                },
                ignored: false,
            }
        })
        .collect::<Vec<_>>();
    rows.sort_by(|a, b| a.path.cmp(&b.path));
    rows
}

// VS Code's default `files.exclude`.
pub const HIDDEN: [&str; 6] = [".git", ".svn", ".hg", "CVS", ".DS_Store", "Thumbs.db"];

pub const WITH_ITEMS: &str = "New Folder With Items";

#[derive(Default)]
struct Dir {
    dirs: BTreeMap<String, Dir>,
    files: Vec<(String, bool)>,
    ignored: bool,
    on_disk: bool,
}

impl Dir {
    fn insert(&mut self, path: &str, ignored: bool, hidden: bool) {
        let (name, rest) = path.split_once('/').unwrap_or((path, ""));
        if !hidden && HIDDEN.contains(&name) {
            return;
        }
        if !path.contains('/') {
            self.files.push((name.to_string(), ignored));
            return;
        }
        let dir = self.dirs.entry(name.to_string()).or_default();
        if rest.is_empty() {
            dir.on_disk = true;
            dir.ignored = ignored;
        } else {
            dir.insert(rest, ignored, hidden);
        }
    }
}

impl Dir {
    fn has_dir(&self, path: &str) -> bool {
        match path.split_once('/') {
            Some((name, rest)) => self
                .dirs
                .get(name)
                .is_some_and(|d| d.on_disk || d.has_dir(rest)),
            None => self.dirs.contains_key(path),
        }
    }

    fn has_unlisted_hidden(&self, path: &str) -> bool {
        let (name, rest) = path.split_once('/').unwrap_or((path, ""));
        match self.dirs.get(name) {
            Some(dir) => !rest.is_empty() && dir.has_unlisted_hidden(rest),
            None => path.split('/').any(|n| HIDDEN.contains(&n)),
        }
    }
}

fn by_name(a: &str, b: &str) -> Ordering {
    a.to_lowercase().cmp(&b.to_lowercase()).then(a.cmp(b))
}

/// `read_dir` lists a folder git does not look into; its subfolders end in `/`.
/// `new_folders` are folders made here that git cannot list, since they are empty.
pub fn tree_rows(
    repo: &Repo,
    expanded: &HashSet<String>,
    read_dir: &dyn Fn(&str) -> Vec<String>,
    new_folders: &[String],
    show_hidden: bool,
) -> Vec<FileRow> {
    let deleted: HashSet<&str> = repo
        .changes
        .iter()
        .filter(|c| c.status == Status::Deleted)
        .map(|c| c.path.as_str())
        .collect();
    let mut root = Dir::default();
    for path in repo.files.iter().filter(|p| !deleted.contains(p.as_str())) {
        root.insert(path, false, show_hidden);
    }
    for path in &repo.ignored {
        root.insert(path, true, show_hidden);
    }
    for path in new_folders {
        // Inserting it would count the hidden folder as listed; reading that folder from disk finds it.
        if !root.has_dir(path) && !root.has_unlisted_hidden(path) {
            root.insert(&format!("{path}/"), false, show_hidden);
        }
    }
    let changed: BTreeMap<&str, &Change> =
        repo.changes.iter().map(|c| (c.path.as_str(), c)).collect();
    let mut rows = Vec::new();
    let walk_with = Walk {
        changed: &changed,
        expanded,
        read_dir,
        show_hidden,
    };
    walk_with.add_hidden(&mut root, "");
    walk_with.walk(&mut root, "", 0, &mut rows);
    rows
}

struct Walk<'a> {
    changed: &'a BTreeMap<&'a str, &'a Change>,
    expanded: &'a HashSet<String>,
    read_dir: &'a dyn Fn(&str) -> Vec<String>,
    show_hidden: bool,
}

impl Walk<'_> {
    fn add_hidden(&self, dir: &mut Dir, path: &str) {
        if !self.show_hidden {
            return;
        }
        for entry in (self.read_dir)(path) {
            let name = entry.trim_end_matches('/');
            let listed = dir.dirs.contains_key(name) || dir.files.iter().any(|(f, _)| f == name);
            if HIDDEN.contains(&name) && !listed {
                dir.insert(&entry, true, true);
            }
        }
    }

    fn walk(&self, dir: &mut Dir, prefix: &str, depth: usize, rows: &mut Vec<FileRow>) {
        let mut dirs: Vec<_> = dir.dirs.iter_mut().collect();
        dirs.sort_by(|a, b| by_name(a.0, b.0));
        for (name, sub) in dirs {
            let path = format!("{prefix}{name}");
            let open = self.expanded.contains(&path);
            let inside = format!("{path}/");
            // As in VS Code: the first change inside colors the folder, and deletes do not.
            let status = self
                .changed
                .range(inside.as_str()..)
                .take_while(|(p, _)| p.starts_with(&inside))
                .map(|(_, c)| c.status)
                .find(|&s| s != Status::Deleted);
            rows.push(FileRow {
                name: name.to_string(),
                folder: prefix.trim_end_matches('/').to_string(),
                depth,
                icon: icons::folder_icon(name),
                kind: Kind::Folder { open, status },
                ignored: sub.ignored,
                path: path.clone(),
            });
            if !open {
                continue;
            }
            if sub.on_disk {
                let mut loaded = Dir::default();
                for entry in (self.read_dir)(&path) {
                    let hidden = HIDDEN.contains(&entry.trim_end_matches('/'));
                    loaded.insert(&entry, sub.ignored || hidden, self.show_hidden);
                }
                self.walk(&mut loaded, &inside, depth + 1, rows);
            } else {
                self.add_hidden(sub, &path);
                self.walk(sub, &inside, depth + 1, rows);
            }
        }
        let mut files = dir.files.clone();
        files.sort_by(|a, b| by_name(&a.0, &b.0));
        for (name, ignored) in files {
            let path = format!("{prefix}{name}");
            rows.push(FileRow {
                folder: prefix.trim_end_matches('/').to_string(),
                depth,
                icon: icons::file_icon(&name),
                kind: Kind::File {
                    change: self.changed.get(path.as_str()).map(|c| (*c).clone()),
                },
                ignored,
                name,
                path,
            });
        }
    }
}

/// `base`, or `base 2`, `base 3`… when that name is taken.
pub fn free_name(base: &str, taken: impl Fn(&str) -> bool) -> String {
    (1..)
        .map(|n| match n {
            1 => base.to_string(),
            n => format!("{base} {n}"),
        })
        .find(|name| !taken(name))
        .unwrap_or_default()
}

/// The folder a new file or folder goes in: the selected folder, the folder of the selected file, or the root ("").
pub fn new_item_dir(selected: Option<&str>, is_folder: bool) -> &str {
    match selected {
        Some(path) if is_folder => path,
        Some(path) => split(path).0,
        None => "",
    }
}

/// Where `path` is after `old` moved to `new`: itself or something inside it; `None` when neither.
pub fn moved_path(path: &str, old: &str, new: &str) -> Option<String> {
    let rest = path.strip_prefix(old)?;
    (rest.is_empty() || rest.starts_with('/')).then(|| format!("{new}{rest}"))
}

/// How a click changes the selection: a plain click, Command-click or Shift-click.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Only,
    Toggle,
    Range,
}

/// The selection after a click on `clicked`, with `order` the rows from top to bottom.
pub fn pick(
    order: &[String],
    selection: &[String],
    anchor: Option<&str>,
    clicked: &str,
    how: Pick,
) -> Vec<String> {
    match how {
        Pick::Only => vec![clicked.to_string()],
        Pick::Toggle if selection.iter().any(|p| p == clicked) => selection
            .iter()
            .filter(|p| *p != clicked)
            .cloned()
            .collect(),
        Pick::Toggle => {
            let mut picked = selection.to_vec();
            picked.push(clicked.to_string());
            picked
        }
        Pick::Range => {
            let at = |path: &str| order.iter().position(|p| p == path);
            match (anchor.and_then(at), at(clicked)) {
                (Some(a), Some(c)) => order[a.min(c)..=a.max(c)].to_vec(),
                _ => vec![clicked.to_string()],
            }
        }
    }
}

/// The paths left once those inside another of them are dropped, since trashing a folder takes them along.
pub fn outermost(paths: &[String]) -> Vec<String> {
    paths
        .iter()
        .filter(|p| {
            !paths
                .iter()
                .any(|q| q != *p && moved_path(p, q, "").is_some())
        })
        .cloned()
        .collect()
}

/// Whether a picked row above `index` is a folder holding it, so dragging that folder already takes it.
pub fn in_picked_folder(rows: &[FileRow], index: usize, picked: impl Fn(usize) -> bool) -> bool {
    let Some(row) = rows.get(index) else {
        return false;
    };
    rows[..index]
        .iter()
        .enumerate()
        .any(|(i, r)| moved_path(&row.path, &r.path, "").is_some() && picked(i))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Badges {
    pub changes: usize,
    pub running: usize,
}

pub fn badges(changes: usize, sessions: Option<&Sessions>) -> Badges {
    let running = match sessions {
        Some(Sessions::List(list)) => list.iter().filter(|s| !s.exited).count(),
        _ => 0,
    };
    Badges { changes, running }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::Status;
    use crate::sessions::Session;

    #[test]
    fn moved_path_follows_a_rename() {
        assert_eq!(moved_path("src", "src", "lib").as_deref(), Some("lib"));
        assert_eq!(
            moved_path("src/a/b.rs", "src", "lib").as_deref(),
            Some("lib/a/b.rs")
        );
        assert_eq!(moved_path("srcs/x", "src", "lib"), None);
        assert_eq!(moved_path("other", "src", "lib"), None);
        assert_eq!(
            moved_path("a/untitled", "a/untitled", "a/new.txt").as_deref(),
            Some("a/new.txt")
        );
    }

    fn change(path: &str, status: Status) -> Change {
        Change {
            path: path.to_string(),
            status,
            added: Some(1),
            removed: Some(0),
            stage: Default::default(),
        }
    }

    fn repo() -> Repo {
        Repo {
            changes: vec![
                change("src/routes/users.ts", Status::Modified),
                change("README.md", Status::Added),
            ],
            files: [
                "src/routes/users.ts",
                "src/server.ts",
                "README.md",
                "package.json",
                "Zeta/a.ts",
                ".devcontainer/devcontainer.json",
            ]
            .map(String::from)
            .to_vec(),
            ..Repo::default()
        }
    }

    fn no_disk(_: &str) -> Vec<String> {
        Vec::new()
    }

    fn ignored(rows: &[FileRow]) -> Vec<&str> {
        rows.iter()
            .filter(|r| r.ignored)
            .map(|r| r.path.as_str())
            .collect()
    }

    fn names(rows: &[FileRow]) -> Vec<String> {
        rows.iter()
            .map(|r| format!("{}{}", "  ".repeat(r.depth), r.name))
            .collect()
    }

    fn all_open() -> HashSet<String> {
        [".devcontainer", "src", "src/routes", "Zeta"]
            .map(String::from)
            .into()
    }

    #[test]
    fn folders_start_closed() {
        let rows = tree_rows(&repo(), &HashSet::new(), &no_disk, &[], false);
        assert_eq!(
            names(&rows),
            [".devcontainer", "src", "Zeta", "package.json", "README.md"]
        );
    }

    #[test]
    fn opening_a_folder_shows_one_level() {
        let rows = tree_rows(
            &repo(),
            &HashSet::from(["src".to_string()]),
            &no_disk,
            &[],
            false,
        );
        assert_eq!(
            names(&rows),
            [
                ".devcontainer",
                "src",
                "  routes",
                "  server.ts",
                "Zeta",
                "package.json",
                "README.md",
            ]
        );
    }

    #[test]
    fn folders_come_before_files_then_by_name() {
        let rows = tree_rows(&repo(), &all_open(), &no_disk, &[], false);
        assert_eq!(
            names(&rows),
            [
                ".devcontainer",
                "  devcontainer.json",
                "src",
                "  routes",
                "    users.ts",
                "  server.ts",
                "Zeta",
                "  a.ts",
                "package.json",
                "README.md",
            ]
        );
    }

    #[test]
    fn a_closed_folder_hides_its_rows_and_shows_the_closed_icon() {
        let rows = tree_rows(&repo(), &HashSet::new(), &no_disk, &[], false);
        let src = rows.iter().find(|r| r.path == "src").unwrap();
        assert_eq!(
            src.kind,
            Kind::Folder {
                open: false,
                status: Some(Status::Modified)
            }
        );
        assert_eq!(src.icon.as_ref().unwrap().id, "_folder");
        assert!(!rows.iter().any(|r| r.path == "src/server.ts"));
    }

    #[test]
    fn folders_take_the_status_of_the_first_change_inside_but_not_deletes() {
        let mut repo = repo();
        repo.files
            .extend(["src/a.ts", "Zeta/gone.ts", "Zeta/kept.ts"].map(String::from));
        repo.changes.push(change("src/a.ts", Status::Untracked));
        repo.changes.push(change("Zeta/gone.ts", Status::Deleted));
        let rows = tree_rows(&repo, &all_open(), &no_disk, &[], false);
        let status = |path: &str| match &rows.iter().find(|r| r.path == path).unwrap().kind {
            Kind::Folder { status, .. } => *status,
            Kind::File { .. } => panic!("not a folder"),
        };
        assert_eq!(status("src"), Some(Status::Untracked));
        assert_eq!(status("src/routes"), Some(Status::Modified));
        assert_eq!(status("Zeta"), None);
        assert_eq!(status(".devcontainer"), None);
    }

    #[test]
    fn deleted_files_are_left_out_as_vscode_does() {
        let mut repo = repo();
        repo.files
            .extend(["Gone/a.ts", "src/gone.ts"].map(String::from));
        repo.changes.push(change("Gone/a.ts", Status::Deleted));
        repo.changes.push(change("src/gone.ts", Status::Deleted));
        let rows = tree_rows(&repo, &all_open(), &no_disk, &[], false);
        assert!(!rows.iter().any(|r| r.path.starts_with("Gone")));
        assert!(!rows.iter().any(|r| r.path == "src/gone.ts"));
        assert!(rows.iter().any(|r| r.path == "src/server.ts"));
    }

    #[test]
    fn changed_files_carry_their_change() {
        let rows = tree_rows(&repo(), &all_open(), &no_disk, &[], false);
        let file = rows.iter().find(|r| r.path == "README.md").unwrap();
        assert_eq!(
            file.kind,
            Kind::File {
                change: Some(change("README.md", Status::Added))
            }
        );
        assert_eq!(file.icon, icons::file_icon("README.md"));
    }

    #[test]
    fn change_rows_split_name_and_folder() {
        let rows = change_rows(&repo().changes);
        assert_eq!(rows[1].name, "users.ts");
        assert_eq!(rows[1].folder, "src/routes");
        assert_eq!(rows[0].folder, "");
    }

    #[test]
    fn change_rows_are_sorted_by_path() {
        let mut repo = repo();
        repo.changes.push(change("a/zeta.ts", Status::Modified));
        repo.changes.push(change("z/alpha.ts", Status::Added));
        let names: Vec<_> = change_rows(&repo.changes)
            .into_iter()
            .map(|r| r.name)
            .collect();
        assert_eq!(names, ["README.md", "zeta.ts", "users.ts", "alpha.ts"]);
    }

    #[test]
    fn ignored_files_and_folders_show_as_ignored() {
        let mut repo = repo();
        repo.ignored = ["build/", "debug.log", "src/cache.tmp"]
            .map(String::from)
            .to_vec();
        let rows = tree_rows(&repo, &all_open(), &no_disk, &[], false);
        assert_eq!(
            names(&rows),
            [
                ".devcontainer",
                "  devcontainer.json",
                "build",
                "src",
                "  routes",
                "    users.ts",
                "  cache.tmp",
                "  server.ts",
                "Zeta",
                "  a.ts",
                "debug.log",
                "package.json",
                "README.md",
            ]
        );
        assert_eq!(ignored(&rows), ["build", "src/cache.tmp", "debug.log"]);
    }

    #[test]
    fn an_open_ignored_folder_is_read_from_disk_one_level() {
        let mut repo = repo();
        repo.ignored = vec!["build/".to_string()];
        let read_dir = |path: &str| match path {
            "build" => ["out.bin", "cache/"].map(String::from).to_vec(),
            "build/cache" => vec!["deep.bin".to_string()],
            _ => panic!("read {path}"),
        };
        let expanded = HashSet::from(["build".to_string()]);
        let rows = tree_rows(&repo, &expanded, &read_dir, &[], false);
        let build: Vec<_> = rows
            .iter()
            .filter(|r| r.path.starts_with("build"))
            .map(|r| {
                (
                    r.path.as_str(),
                    r.ignored,
                    matches!(r.kind, Kind::Folder { .. }),
                )
            })
            .collect();
        assert_eq!(
            build,
            [
                ("build", true, true),
                ("build/cache", true, true),
                ("build/out.bin", true, false),
            ]
        );
        let expanded = HashSet::from(["build".to_string(), "build/cache".to_string()]);
        let rows = tree_rows(&repo, &expanded, &read_dir, &[], false);
        assert!(
            rows.iter()
                .any(|r| r.path == "build/cache/deep.bin" && r.ignored)
        );
    }

    #[test]
    fn an_untracked_nested_repo_is_a_folder_read_from_disk() {
        let mut repo = repo();
        repo.files.push("nested/".to_string());
        let read_dir = |_: &str| vec!["main.rs".to_string()];
        let expanded = HashSet::from(["nested".to_string()]);
        let rows = tree_rows(&repo, &expanded, &read_dir, &[], false);
        let nested: Vec<_> = rows
            .iter()
            .filter(|r| r.path.starts_with("nested"))
            .map(|r| (r.path.as_str(), r.ignored))
            .collect();
        assert_eq!(nested, [("nested", false), ("nested/main.rs", false)]);
    }

    #[test]
    fn an_untracked_nested_repo_shows_in_changes_by_its_folder_name() {
        let mut repo = repo();
        repo.changes = vec![change("lib/nested/", Status::Untracked)];
        let rows = change_rows(&repo.changes);
        assert_eq!(
            (rows[0].name.as_str(), rows[0].folder.as_str()),
            ("nested", "lib")
        );
        assert_eq!(rows[0].icon, icons::folder_icon("nested"));
    }

    #[test]
    fn vscode_excluded_names_are_hidden() {
        let mut repo = repo();
        repo.ignored = [".DS_Store", "build/"].map(String::from).to_vec();
        let read_dir = |_: &str| [".git/", "Thumbs.db", "a.o"].map(String::from).to_vec();
        let expanded = HashSet::from(["build".to_string()]);
        let rows = tree_rows(&repo, &expanded, &read_dir, &[], false);
        let paths: Vec<_> = rows.iter().map(|r| r.path.as_str()).collect();
        assert!(paths.contains(&"build/a.o"));
        for hidden in [".DS_Store", "build/.git", "build/Thumbs.db"] {
            assert!(!paths.contains(&hidden), "{hidden}");
        }
    }

    #[test]
    fn a_new_empty_folder_shows_and_is_read_from_disk_when_open() {
        let expanded: HashSet<String> = ["src", "src/untitled folder"].map(String::from).into();
        let read_dir = |path: &str| match path {
            "src/untitled folder" => vec!["a.txt".to_string()],
            _ => Vec::new(),
        };
        let new = ["src/untitled folder".to_string(), "src/routes".to_string()];
        let rows = tree_rows(&repo(), &expanded, &read_dir, &new, false);
        let names: Vec<_> = rows.iter().map(|r| r.path.as_str()).collect();
        assert_eq!(
            names,
            [
                ".devcontainer",
                "src",
                "src/routes",
                "src/untitled folder",
                "src/untitled folder/a.txt",
                "src/server.ts",
                "Zeta",
                "package.json",
                "README.md",
            ]
        );
    }

    fn hidden_rows(files: &[&str], on_disk: &[&str], show_hidden: bool) -> Vec<FileRow> {
        let repo = Repo {
            files: files.iter().map(|f| f.to_string()).collect(),
            ..Repo::default()
        };
        let read_dir = |_: &str| on_disk.iter().map(|e| e.to_string()).collect();
        tree_rows(&repo, &HashSet::new(), &read_dir, &[], show_hidden)
    }

    #[test]
    fn hidden_names_stay_out_by_default() {
        let rows = hidden_rows(&["a.txt", ".DS_Store"], &[".git/", "a.txt"], false);
        assert_eq!(names(&rows), ["a.txt"]);
    }

    #[test]
    fn show_hidden_adds_git_as_an_ignored_folder_and_keeps_ds_store() {
        let rows = hidden_rows(&["a.txt", ".DS_Store"], &[".git/", "a.txt"], true);
        assert_eq!(names(&rows), [".git", ".DS_Store", "a.txt"]);
        assert!(matches!(rows[0].kind, Kind::Folder { .. }));
        assert_eq!(ignored(&rows), [".git"]);
    }

    #[test]
    fn show_hidden_adds_a_git_file() {
        let rows = hidden_rows(&[], &[".git"], true);
        assert_eq!(names(&rows), [".git"]);
        assert!(matches!(rows[0].kind, Kind::File { .. }));
        assert_eq!(ignored(&rows), [".git"]);
    }

    #[test]
    fn show_hidden_does_not_list_a_name_twice() {
        let rows = hidden_rows(&[".DS_Store", "CVS/Root"], &[".DS_Store", "CVS/"], true);
        assert_eq!(names(&rows), ["CVS", ".DS_Store"]);
        assert!(ignored(&rows).is_empty());
    }

    #[test]
    fn show_hidden_reaches_open_folders_and_folders_read_from_disk() {
        let repo = Repo {
            files: ["src/a.rs", "nested/"].map(String::from).to_vec(),
            ..Repo::default()
        };
        let read_dir = |path: &str| match path {
            "src" => vec![".svn/".to_string(), "a.rs".to_string()],
            "nested" => vec![".git/".to_string(), "b.rs".to_string()],
            _ => Vec::new(),
        };
        let expanded: HashSet<String> = ["src", "nested"].map(String::from).into();
        let rows = tree_rows(&repo, &expanded, &read_dir, &[], true);
        assert_eq!(
            names(&rows),
            ["nested", "  .git", "  b.rs", "src", "  .svn", "  a.rs"]
        );
        assert_eq!(ignored(&rows), ["nested/.git", "src/.svn"]);
    }

    #[test]
    fn show_hidden_keeps_git_gray_with_a_new_folder_inside() {
        let repo = Repo::default();
        let read_dir = |path: &str| match path {
            "" => vec![".git/".to_string()],
            ".git" => ["hooks/", "untitled folder/", "HEAD"]
                .map(String::from)
                .to_vec(),
            _ => Vec::new(),
        };
        let expanded = HashSet::from([".git".to_string()]);
        let new = [".git/untitled folder".to_string()];
        let rows = tree_rows(&repo, &expanded, &read_dir, &new, true);
        assert_eq!(
            names(&rows),
            [".git", "  hooks", "  untitled folder", "  HEAD"]
        );
        assert_eq!(ignored(&rows).len(), 4);
    }

    #[test]
    fn a_new_name_gets_the_first_free_number() {
        let taken = ["untitled", "untitled 2", "untitled 4"];
        assert_eq!(free_name("untitled", |n| taken.contains(&n)), "untitled 3");
        assert_eq!(
            free_name("untitled folder", |n| taken.contains(&n)),
            "untitled folder"
        );
    }

    #[test]
    fn with_items_name_is_numbered() {
        assert_eq!(
            free_name(WITH_ITEMS, |n| n == WITH_ITEMS),
            "New Folder With Items 2"
        );
    }

    #[test]
    fn new_items_go_in_the_selected_folder_or_the_folder_of_the_selected_file() {
        assert_eq!(new_item_dir(None, false), "");
        assert_eq!(new_item_dir(Some("src/routes"), true), "src/routes");
        assert_eq!(
            new_item_dir(Some("src/routes/users.ts"), false),
            "src/routes"
        );
        assert_eq!(new_item_dir(Some("README.md"), false), "");
    }

    #[test]
    fn a_plain_click_selects_only_the_clicked_row() {
        let order = strings(&["a", "b", "c"]);
        let picked = pick(&order, &strings(&["a", "b"]), Some("a"), "c", Pick::Only);
        assert_eq!(picked, strings(&["c"]));
    }

    #[test]
    fn command_click_adds_or_removes_the_clicked_row() {
        let order = strings(&["a", "b", "c"]);
        let added = pick(&order, &strings(&["a"]), Some("a"), "c", Pick::Toggle);
        assert_eq!(added, strings(&["a", "c"]));
        let removed = pick(&order, &added, Some("c"), "a", Pick::Toggle);
        assert_eq!(removed, strings(&["c"]));
    }

    #[test]
    fn shift_click_selects_the_rows_from_the_anchor_in_either_direction() {
        let order = strings(&["a", "b", "c", "d"]);
        let down = pick(&order, &strings(&["b"]), Some("b"), "d", Pick::Range);
        assert_eq!(down, strings(&["b", "c", "d"]));
        let up = pick(&order, &down, Some("b"), "a", Pick::Range);
        assert_eq!(up, strings(&["a", "b"]));
    }

    #[test]
    fn shift_click_with_no_anchor_selects_only_the_clicked_row() {
        let order = strings(&["a", "b"]);
        assert_eq!(pick(&order, &[], None, "b", Pick::Range), strings(&["b"]));
        let gone = pick(&order, &[], Some("x"), "b", Pick::Range);
        assert_eq!(gone, strings(&["b"]));
    }

    #[test]
    fn outermost_drops_paths_inside_another_selected_folder() {
        let paths = strings(&["src", "src/main.rs", "srcs.txt", "README.md"]);
        assert_eq!(
            outermost(&paths),
            strings(&["src", "srcs.txt", "README.md"])
        );
    }

    #[test]
    fn a_row_in_a_picked_folder_is_left_out_of_the_drag() {
        let rows = tree_rows(&repo(), &all_open(), &no_disk, &[], false);
        let at = |path: &str| rows.iter().position(|r| r.path == path).unwrap();
        let picked = [at("src/routes"), at("src/routes/users.ts"), at("Zeta/a.ts")];
        let carried = |path: &str| !in_picked_folder(&rows, at(path), |i| picked.contains(&i));
        assert!(carried("src/routes"));
        assert!(!carried("src/routes/users.ts"));
        assert!(carried("Zeta/a.ts"));
        let all = |_: usize| true;
        assert!(in_picked_folder(&rows, at("src/routes/users.ts"), all));
        assert!(!in_picked_folder(&rows, at("src"), all));
        assert!(!in_picked_folder(&rows, at("package.json"), all));
    }

    fn strings(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|p| p.to_string()).collect()
    }

    #[test]
    fn badges_count_changes_and_running_terminals() {
        let session = |name: &str, exited| Session {
            name: name.to_string(),
            exited,
        };
        let sessions = Sessions::List(vec![session("claude", false), session("old", true)]);
        assert_eq!(
            badges(2, Some(&sessions)),
            Badges {
                changes: 2,
                running: 1
            }
        );
        assert_eq!(badges(0, None), Badges::default());
    }
}
