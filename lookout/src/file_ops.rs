use std::collections::HashMap;
use std::mem;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::tree::{self, FileRow, Kind};

pub trait Disk {
    fn move_item(&self, from: &Path, to: &Path) -> Result<(), String>;
    fn copy_item(&self, from: &Path, to: &Path) -> Result<(), String>;
    fn trash(&self, path: &Path) -> Result<PathBuf, String>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Done {
    Moved { from: PathBuf, to: PathBuf },
    Made { path: PathBuf },
    Unmade { path: PathBuf, trash: PathBuf },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub name: String,
    pub done: Vec<Done>,
}

fn exists(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub fn reverse(step: &Step, disk: &dyn Disk) -> Result<Step, String> {
    // Later entries can free or fill a path an earlier one checks, so checks see the undo so far.
    let mut after: HashMap<&Path, bool> = HashMap::new();
    for entry in step.done.iter().rev() {
        let is = |p: &Path| after.get(p).copied().unwrap_or_else(|| exists(p));
        let (ok, name, leaves, arrives) = match entry {
            Done::Moved { from, to } => (is(to) && !is(from), to, to, Some(from)),
            Done::Made { path } => (is(path), path, path, None),
            Done::Unmade { path, trash } => (is(trash) && !is(path), path, trash, Some(path)),
        };
        if !ok {
            return Err(format!("“{}” changed since.", file_name(name)));
        }
        after.insert(leaves, false);
        if let Some(path) = arrives {
            after.insert(path, true);
        }
    }
    let mut done = Vec::new();
    let mut back = Vec::new();
    for entry in step.done.iter().rev() {
        let result = match entry {
            Done::Moved { from, to } => disk.move_item(to, from).map(|()| {
                let undone = Done::Moved {
                    from: to.clone(),
                    to: from.clone(),
                };
                (undone, (from.clone(), to.clone()))
            }),
            Done::Made { path } => disk.trash(path).map(|trash| {
                let undone = Done::Unmade {
                    path: path.clone(),
                    trash: trash.clone(),
                };
                (undone, (trash, path.clone()))
            }),
            Done::Unmade { path, trash } => disk.move_item(trash, path).map(|()| {
                (
                    Done::Made { path: path.clone() },
                    (path.clone(), trash.clone()),
                )
            }),
        };
        match result {
            Ok((undone, put_back)) => {
                done.push(undone);
                back.push(put_back);
            }
            Err(e) => {
                for (from, to) in back.iter().rev() {
                    let _ = disk.move_item(from, to);
                }
                return Err(e);
            }
        }
    }
    Ok(Step {
        name: step.name.clone(),
        done,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    Move,
    Copy,
    Duplicate,
    Rename,
    NewFile,
    NewFolder,
    NewFolderWithItems,
}

pub fn action_name(verb: Verb, names: &[String]) -> String {
    let what = match verb {
        Verb::Move => "Move",
        Verb::Copy => "Copy",
        Verb::Duplicate => "Duplicate",
        Verb::Rename => return "Rename".into(),
        Verb::NewFile => return "New File".into(),
        Verb::NewFolder => return "New Folder".into(),
        Verb::NewFolderWithItems => return "New Folder with Selection".into(),
    };
    match names {
        [one] => format!("{what} of “{one}”"),
        many => format!("{what} of {} Items", many.len()),
    }
}

fn split_ext(name: &str, is_folder: bool) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 && !is_folder => name.split_at(dot),
        _ => (name, ""),
    }
}

pub fn copy_name(name: &str, is_folder: bool, taken: impl Fn(&str) -> bool) -> String {
    let (stem, ext) = split_ext(name, is_folder);
    let base = tree::free_name(&format!("{stem} copy"), |b| taken(&format!("{b}{ext}")));
    format!("{base}{ext}")
}

pub fn keep_both_name(name: &str, is_folder: bool, taken: impl Fn(&str) -> bool) -> String {
    let (stem, ext) = split_ext(name, is_folder);
    let base = tree::free_name(stem, |b| b == stem || taken(&format!("{b}{ext}")));
    format!("{base}{ext}")
}

pub fn drop_dir(rows: &[FileRow], row: Option<usize>) -> String {
    match row.and_then(|i| rows.get(i)) {
        Some(r) if matches!(r.kind, Kind::Folder { .. }) => r.path.clone(),
        Some(r) => r.folder.clone(),
        None => String::new(),
    }
}

pub fn drop_copies(same_disk: bool, option: bool) -> bool {
    option || !same_disk
}

pub fn can_drop(items: &[PathBuf], into: &Path, copy: bool) -> bool {
    !items.is_empty()
        && !items.iter().any(|item| into.starts_with(item))
        && (copy || items.iter().any(|item| item.parent() != Some(into)))
}

pub fn same_disk(a: &Path, b: &Path) -> bool {
    match (a.metadata(), b.metadata()) {
        (Ok(a), Ok(b)) => a.dev() == b.dev(),
        _ => false,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clash {
    KeepBoth,
    Stop,
    Replace,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    Clash {
        name: String,
        copy: bool,
        many: bool,
    },
    Done {
        step: Option<Step>,
        placed: Vec<PathBuf>,
        errors: Vec<(String, String)>,
    },
}

enum Plan {
    Skip,
    Inside,
    Place(PathBuf),
    Clash(PathBuf),
}

fn plan(src: &Path, dir: &Path, copy: bool) -> Plan {
    let name = file_name(src);
    if dir.starts_with(src) {
        Plan::Inside
    } else if src.parent() == Some(dir) {
        match copy {
            true => Plan::Place(dir.join(copy_name(&name, src.is_dir(), |n| exists(&dir.join(n))))),
            false => Plan::Skip,
        }
    } else {
        let to = dir.join(name);
        match exists(&to) {
            true => Plan::Clash(to),
            false => Plan::Place(to),
        }
    }
}

pub struct Transfer {
    items: Vec<(PathBuf, PathBuf)>,
    copy: bool,
    verb: Verb,
    next: usize,
    answer: Option<Clash>,
    all: Option<Clash>,
    done: Vec<Done>,
    names: Vec<String>,
    placed: Vec<PathBuf>,
    errors: Vec<(String, String)>,
}

impl Transfer {
    pub fn new(items: Vec<(PathBuf, PathBuf)>, copy: bool, verb: Verb) -> Self {
        Self {
            items,
            copy,
            verb,
            next: 0,
            answer: None,
            all: None,
            done: Vec::new(),
            names: Vec::new(),
            placed: Vec::new(),
            errors: Vec::new(),
        }
    }

    pub fn copies(&self) -> bool {
        self.copy
    }

    pub fn answer(&mut self, clash: Clash, all: bool) {
        self.answer = Some(clash);
        if all {
            self.all = Some(clash);
        }
    }

    pub fn run(&mut self, disk: &dyn Disk) -> Next {
        while let Some((src, dir)) = self.items.get(self.next).cloned() {
            let name = file_name(&src);
            let to = match plan(&src, &dir, self.copy) {
                Plan::Skip => None,
                Plan::Inside => {
                    self.errors
                        .push((name.clone(), "A folder can't go inside itself.".into()));
                    None
                }
                Plan::Place(to) => Some((to, None)),
                Plan::Clash(to) => match self.answer.take().or(self.all) {
                    None => {
                        let many = self.items[self.next..]
                            .iter()
                            .filter(|(s, d)| matches!(plan(s, d, self.copy), Plan::Clash(_)))
                            .count()
                            > 1;
                        return Next::Clash {
                            name,
                            copy: self.copy,
                            many,
                        };
                    }
                    Some(Clash::Stop) => break,
                    Some(Clash::KeepBoth) => {
                        let to = dir.join(keep_both_name(&name, src.is_dir(), |n| {
                            exists(&dir.join(n))
                        }));
                        Some((to, None))
                    }
                    Some(Clash::Replace) if src.starts_with(&to) => {
                        self.errors.push((
                            name.clone(),
                            "It is inside the item it would replace.".into(),
                        ));
                        None
                    }
                    Some(Clash::Replace) => match disk.trash(&to) {
                        Ok(trash) => Some((to, Some(trash))),
                        Err(e) => {
                            self.errors.push((name.clone(), e));
                            None
                        }
                    },
                },
            };
            self.next += 1;
            if let Some((to, old)) = to {
                self.place(disk, &src, to, old, name);
            }
        }
        self.next = self.items.len();
        let done = mem::take(&mut self.done);
        Next::Done {
            step: (!done.is_empty()).then(|| Step {
                name: action_name(self.verb, &self.names),
                done,
            }),
            placed: mem::take(&mut self.placed),
            errors: mem::take(&mut self.errors),
        }
    }

    fn place(
        &mut self,
        disk: &dyn Disk,
        src: &Path,
        to: PathBuf,
        old: Option<PathBuf>,
        name: String,
    ) {
        let result = match self.copy {
            true => disk
                .copy_item(src, &to)
                .map(|()| Done::Made { path: to.clone() }),
            false => disk.move_item(src, &to).map(|()| Done::Moved {
                from: src.to_path_buf(),
                to: to.clone(),
            }),
        };
        match result {
            Ok(done) => {
                if let Some(trash) = old {
                    self.done.push(Done::Moved {
                        from: to.clone(),
                        to: trash,
                    });
                }
                self.done.push(done);
                self.names.push(name);
                self.placed.push(to);
            }
            Err(e) => {
                if let Some(trash) = old {
                    let _ = disk.move_item(&trash, &to);
                }
                self.errors.push((name, e));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::fs;

    struct TestDisk {
        root: PathBuf,
        trashed: Cell<usize>,
        calls: Cell<usize>,
        fail_at: Cell<usize>,
    }

    impl TestDisk {
        fn new(root: &Path) -> Self {
            Self {
                root: root.to_path_buf(),
                trashed: Cell::new(0),
                calls: Cell::new(0),
                fail_at: Cell::new(0),
            }
        }

        fn fail_on_call(&self, n: usize) {
            self.calls.set(0);
            self.fail_at.set(n);
        }

        fn call(&self) -> Result<(), String> {
            let n = self.calls.get() + 1;
            self.calls.set(n);
            match n == self.fail_at.get() {
                true => Err("disk failed".into()),
                false => Ok(()),
            }
        }
    }

    fn copy_all(from: &Path, to: &Path) -> std::io::Result<()> {
        if from.is_dir() {
            fs::create_dir(to)?;
            for entry in fs::read_dir(from)? {
                let entry = entry?;
                copy_all(&entry.path(), &to.join(entry.file_name()))?;
            }
            Ok(())
        } else {
            fs::copy(from, to).map(|_| ())
        }
    }

    impl Disk for TestDisk {
        fn move_item(&self, from: &Path, to: &Path) -> Result<(), String> {
            self.call()?;
            fs::rename(from, to).map_err(|e| e.to_string())
        }

        fn copy_item(&self, from: &Path, to: &Path) -> Result<(), String> {
            self.call()?;
            copy_all(from, to).map_err(|e| e.to_string())
        }

        fn trash(&self, path: &Path) -> Result<PathBuf, String> {
            self.call()?;
            let n = self.trashed.get() + 1;
            self.trashed.set(n);
            let bin = self.root.join(".trash");
            fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
            let to = bin.join(n.to_string());
            fs::rename(path, &to).map_err(|e| e.to_string())?;
            Ok(to)
        }
    }

    fn file(path: &Path) {
        fs::write(path, path.to_string_lossy().as_bytes()).unwrap();
    }

    fn files(root: &Path) -> Vec<String> {
        fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path == root.join(".trash") {
                    continue;
                }
                let rel = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                if path.is_dir() {
                    out.push(format!("{rel}/"));
                    walk(root, &path, out);
                } else {
                    out.push(format!("{rel}={}", fs::read_to_string(&path).unwrap()));
                }
            }
        }
        let mut out = Vec::new();
        walk(root, root, &mut out);
        out.sort();
        out
    }

    fn done(next: Next) -> (Option<Step>, Vec<PathBuf>, Vec<(String, String)>) {
        match next {
            Next::Done {
                step,
                placed,
                errors,
            } => (step, placed, errors),
            other => panic!("expected Done, got {other:?}"),
        }
    }

    fn row(path: &str, folder: bool) -> FileRow {
        let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
        FileRow {
            path: path.into(),
            name: name.into(),
            folder: dir.into(),
            depth: path.matches('/').count(),
            icon: None,
            kind: if folder {
                Kind::Folder {
                    open: false,
                    status: None,
                }
            } else {
                Kind::File { change: None }
            },
            ignored: false,
        }
    }

    #[test]
    fn copy_names_follow_finder() {
        let none = |_: &str| false;
        assert_eq!(copy_name("a.txt", false, none), "a copy.txt");
        assert_eq!(
            copy_name("a.txt", false, |n| n == "a copy.txt"),
            "a copy 2.txt"
        );
        assert_eq!(copy_name("src", true, none), "src copy");
        assert_eq!(copy_name("v1.2", true, none), "v1.2 copy");
        assert_eq!(copy_name(".env", false, none), ".env copy");
        assert_eq!(copy_name("a b.tar.gz", false, none), "a b.tar copy.gz");
    }

    #[test]
    fn keep_both_names_count_from_two() {
        assert_eq!(keep_both_name("a.txt", false, |_| false), "a 2.txt");
        assert_eq!(
            keep_both_name("a.txt", false, |n| n == "a 2.txt"),
            "a 3.txt"
        );
        assert_eq!(keep_both_name("ünï.txt", false, |_| false), "ünï 2.txt");
        assert_eq!(keep_both_name("src", true, |_| false), "src 2");
    }

    #[test]
    fn action_names_read_like_finder() {
        assert_eq!(
            action_name(Verb::Move, &["a.txt".into()]),
            "Move of “a.txt”"
        );
        assert_eq!(
            action_name(Verb::Copy, &["a".into(), "b".into(), "c".into()]),
            "Copy of 3 Items"
        );
        assert_eq!(
            action_name(Verb::Duplicate, &["a.txt".into()]),
            "Duplicate of “a.txt”"
        );
        assert_eq!(action_name(Verb::Rename, &["a.txt".into()]), "Rename");
        assert_eq!(action_name(Verb::NewFile, &["untitled".into()]), "New File");
        assert_eq!(
            action_name(Verb::NewFolder, &["untitled folder".into()]),
            "New Folder"
        );
    }

    #[test]
    fn new_folder_with_items_undo_name() {
        assert_eq!(
            action_name(Verb::NewFolderWithItems, &["a.txt".into(), "b".into()]),
            "New Folder with Selection"
        );
    }

    #[test]
    fn drop_copies_only_with_option_or_from_another_disk() {
        assert!(!drop_copies(true, false));
        assert!(drop_copies(true, true));
        assert!(drop_copies(false, false));
    }

    #[test]
    fn drop_dir_is_the_folder_row_the_file_rows_folder_or_the_top() {
        let rows = [
            row("src", true),
            row("src/lib.rs", false),
            row("a.txt", false),
        ];
        assert_eq!(drop_dir(&rows, Some(0)), "src");
        assert_eq!(drop_dir(&rows, Some(1)), "src");
        assert_eq!(drop_dir(&rows, Some(2)), "");
        assert_eq!(drop_dir(&rows, Some(3)), "");
        assert_eq!(drop_dir(&rows, None), "");
    }

    #[test]
    fn can_drop_refuses_a_folder_into_itself_or_below() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        fs::create_dir_all(src.join("lib")).unwrap();
        for copy in [false, true] {
            assert!(!can_drop(std::slice::from_ref(&src), &src, copy));
            assert!(!can_drop(
                std::slice::from_ref(&src),
                &src.join("lib"),
                copy
            ));
        }
        assert!(can_drop(&[src], &tmp.path().join("box"), false));
    }

    #[test]
    fn can_drop_refuses_a_move_into_the_same_folder_but_allows_a_copy() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::create_dir(root.join("x")).unwrap();
        file(&root.join("a.txt"));
        file(&root.join("x/b.txt"));
        let a = root.join("a.txt");
        assert!(!can_drop(std::slice::from_ref(&a), root, false));
        assert!(can_drop(std::slice::from_ref(&a), root, true));
        assert!(can_drop(&[a, root.join("x/b.txt")], root, false));
    }

    #[test]
    fn same_disk_is_true_inside_one_folder() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("box")).unwrap();
        file(&tmp.path().join("a.txt"));
        assert!(same_disk(
            &tmp.path().join("a.txt"),
            &tmp.path().join("box")
        ));
        assert!(!same_disk(
            &tmp.path().join("missing"),
            &tmp.path().join("box")
        ));
    }

    #[test]
    fn transfer_moves_and_records_the_move() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let disk = TestDisk::new(root);
        fs::create_dir(root.join("box")).unwrap();
        file(&root.join("a.txt"));
        let mut t = Transfer::new(
            vec![(root.join("a.txt"), root.join("box"))],
            false,
            Verb::Move,
        );
        let (step, placed, errors) = done(t.run(&disk));
        assert_eq!(placed, [root.join("box/a.txt")]);
        assert!(errors.is_empty());
        assert_eq!(
            step,
            Some(Step {
                name: "Move of “a.txt”".into(),
                done: vec![Done::Moved {
                    from: root.join("a.txt"),
                    to: root.join("box/a.txt"),
                }],
            })
        );
        assert!(!root.join("a.txt").exists());
        assert!(root.join("box/a.txt").exists());
    }

    #[test]
    fn transfer_copy_into_its_own_folder_makes_a_copy() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let disk = TestDisk::new(root);
        file(&root.join("a.txt"));
        let mut t = Transfer::new(
            vec![(root.join("a.txt"), root.to_path_buf())],
            true,
            Verb::Duplicate,
        );
        let (step, placed, _) = done(t.run(&disk));
        assert_eq!(placed, [root.join("a copy.txt")]);
        assert_eq!(
            step.unwrap().done,
            [Done::Made {
                path: root.join("a copy.txt")
            }]
        );
        assert!(root.join("a.txt").exists());
    }

    #[test]
    fn transfer_asks_on_a_clash_then_keeps_both() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let disk = TestDisk::new(root);
        fs::create_dir(root.join("box")).unwrap();
        file(&root.join("a.txt"));
        file(&root.join("box/a.txt"));
        let mut t = Transfer::new(
            vec![(root.join("a.txt"), root.join("box"))],
            false,
            Verb::Move,
        );
        assert_eq!(
            t.run(&disk),
            Next::Clash {
                name: "a.txt".into(),
                copy: false,
                many: false,
            }
        );
        t.answer(Clash::KeepBoth, false);
        let (_, placed, _) = done(t.run(&disk));
        assert_eq!(placed, [root.join("box/a 2.txt")]);
        assert!(root.join("box/a.txt").exists());
        assert!(!root.join("a.txt").exists());
    }

    #[test]
    fn transfer_replace_trashes_the_old_item_first() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let disk = TestDisk::new(root);
        fs::create_dir(root.join("box")).unwrap();
        file(&root.join("a.txt"));
        file(&root.join("box/a.txt"));
        let mut t = Transfer::new(
            vec![(root.join("a.txt"), root.join("box"))],
            false,
            Verb::Move,
        );
        assert!(matches!(t.run(&disk), Next::Clash { .. }));
        t.answer(Clash::Replace, false);
        let (step, placed, _) = done(t.run(&disk));
        assert_eq!(placed, [root.join("box/a.txt")]);
        assert_eq!(
            step.unwrap().done,
            [
                Done::Moved {
                    from: root.join("box/a.txt"),
                    to: root.join(".trash/1"),
                },
                Done::Moved {
                    from: root.join("a.txt"),
                    to: root.join("box/a.txt"),
                },
            ]
        );
        assert_eq!(
            fs::read_to_string(root.join("box/a.txt")).unwrap(),
            root.join("a.txt").to_string_lossy()
        );
    }

    #[test]
    fn transfer_stop_keeps_what_was_done() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let disk = TestDisk::new(root);
        fs::create_dir(root.join("box")).unwrap();
        for name in ["a.txt", "b.txt", "c.txt", "box/b.txt"] {
            file(&root.join(name));
        }
        let items = ["a.txt", "b.txt", "c.txt"]
            .map(|n| (root.join(n), root.join("box")))
            .to_vec();
        let mut t = Transfer::new(items, false, Verb::Move);
        assert!(matches!(t.run(&disk), Next::Clash { .. }));
        t.answer(Clash::Stop, false);
        let (step, placed, _) = done(t.run(&disk));
        assert_eq!(placed, [root.join("box/a.txt")]);
        assert_eq!(step.unwrap().name, "Move of “a.txt”");
        assert!(root.join("box/a.txt").exists());
        assert!(root.join("b.txt").exists());
        assert!(root.join("c.txt").exists());
        assert!(!root.join("box/c.txt").exists());
    }

    #[test]
    fn transfer_apply_to_all_answers_the_rest() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let disk = TestDisk::new(root);
        fs::create_dir(root.join("box")).unwrap();
        for name in ["a.txt", "b.txt", "box/a.txt", "box/b.txt"] {
            file(&root.join(name));
        }
        let items = ["a.txt", "b.txt"]
            .map(|n| (root.join(n), root.join("box")))
            .to_vec();
        let mut t = Transfer::new(items, true, Verb::Copy);
        assert_eq!(
            t.run(&disk),
            Next::Clash {
                name: "a.txt".into(),
                copy: true,
                many: true,
            }
        );
        t.answer(Clash::KeepBoth, true);
        let (step, placed, _) = done(t.run(&disk));
        assert_eq!(placed, [root.join("box/a 2.txt"), root.join("box/b 2.txt")]);
        assert_eq!(step.unwrap().name, "Copy of 2 Items");
    }

    #[test]
    fn transfer_refuses_folder_into_itself() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let disk = TestDisk::new(root);
        fs::create_dir_all(root.join("src/lib")).unwrap();
        let mut t = Transfer::new(
            vec![(root.join("src"), root.join("src/lib"))],
            true,
            Verb::Copy,
        );
        let (step, placed, errors) = done(t.run(&disk));
        assert_eq!(
            errors,
            [("src".into(), "A folder can't go inside itself.".into())]
        );
        assert_eq!(step, None);
        assert!(placed.is_empty());
        assert_eq!(files(root), ["src/", "src/lib/"]);
    }

    #[test]
    fn reverse_undoes_moves_copies_and_trash_then_redoes_them() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let disk = TestDisk::new(root);
        fs::create_dir(root.join("box")).unwrap();
        for name in ["a.txt", "b.txt", "c.txt", "box/a.txt"] {
            file(&root.join(name));
        }
        let before = files(root);
        let mut t = Transfer::new(
            vec![(root.join("a.txt"), root.join("box"))],
            false,
            Verb::Move,
        );
        assert!(matches!(t.run(&disk), Next::Clash { .. }));
        t.answer(Clash::Replace, false);
        let (step, _, _) = done(t.run(&disk));
        let mut step = step.unwrap();
        let mut t = Transfer::new(
            vec![(root.join("b.txt"), root.to_path_buf())],
            true,
            Verb::Duplicate,
        );
        let (copy, _, _) = done(t.run(&disk));
        step.done.extend(copy.unwrap().done);
        let trash = disk.trash(&root.join("c.txt")).unwrap();
        step.done.push(Done::Unmade {
            path: root.join("c.txt"),
            trash,
        });
        let after = files(root);
        assert_ne!(before, after);

        let undo = reverse(&step, &disk).unwrap();
        assert_eq!(undo.name, step.name);
        assert_eq!(files(root), before);
        let redo = reverse(&undo, &disk).unwrap();
        assert_eq!(redo.name, step.name);
        assert_eq!(files(root), after);
    }

    #[test]
    fn reverse_checks_everything_before_acting() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let disk = TestDisk::new(root);
        fs::create_dir(root.join("box")).unwrap();
        file(&root.join("a.txt"));
        file(&root.join("b.txt"));
        let items = ["a.txt", "b.txt"]
            .map(|n| (root.join(n), root.join("box")))
            .to_vec();
        let mut t = Transfer::new(items, false, Verb::Move);
        let (step, _, _) = done(t.run(&disk));
        let step = step.unwrap();
        assert_eq!(step.done.len(), 2);
        fs::remove_file(root.join("box/b.txt")).unwrap();
        assert_eq!(reverse(&step, &disk), Err("“b.txt” changed since.".into()));
        assert!(root.join("box/a.txt").exists());
        assert!(!root.join("a.txt").exists());
    }

    #[test]
    fn reverse_puts_everything_back_when_the_disk_fails_partway() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let disk = TestDisk::new(root);
        fs::create_dir(root.join("box")).unwrap();
        for name in ["a.txt", "b.txt", "c.txt"] {
            file(&root.join(name));
        }
        let mut t = Transfer::new(
            vec![(root.join("a.txt"), root.join("box"))],
            false,
            Verb::Move,
        );
        let (step, _, _) = done(t.run(&disk));
        let mut step = step.unwrap();
        let mut t = Transfer::new(
            vec![(root.join("b.txt"), root.to_path_buf())],
            true,
            Verb::Duplicate,
        );
        let (copy, _, _) = done(t.run(&disk));
        step.done.extend(copy.unwrap().done);
        let mut t = Transfer::new(
            vec![(root.join("c.txt"), root.join("box"))],
            false,
            Verb::Move,
        );
        let (moved, _, _) = done(t.run(&disk));
        step.done.extend(moved.unwrap().done);
        let after = files(root);

        disk.fail_on_call(3);
        assert_eq!(reverse(&step, &disk), Err("disk failed".into()));
        assert_eq!(files(root), after);
        let undo = reverse(&step, &disk).unwrap();
        assert_eq!(undo.done.len(), 3);
        assert!(root.join("a.txt").exists());
        assert!(!root.join("b copy.txt").exists());
    }

    #[test]
    fn transfer_refuses_to_replace_the_folder_the_item_is_in() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let disk = TestDisk::new(root);
        fs::create_dir_all(root.join("box/a")).unwrap();
        file(&root.join("box/a/a"));
        let before = files(root);
        let mut t = Transfer::new(
            vec![(root.join("box/a/a"), root.join("box"))],
            false,
            Verb::Move,
        );
        assert!(matches!(t.run(&disk), Next::Clash { .. }));
        t.answer(Clash::Replace, false);
        let (step, placed, errors) = done(t.run(&disk));
        assert_eq!(
            errors,
            [("a".into(), "It is inside the item it would replace.".into())]
        );
        assert_eq!(step, None);
        assert!(placed.is_empty());
        assert_eq!(files(root), before);
        assert!(!root.join(".trash").exists());
    }

    #[test]
    fn transfer_replace_puts_the_old_item_back_when_the_move_fails() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let disk = TestDisk::new(root);
        fs::create_dir(root.join("box")).unwrap();
        file(&root.join("a.txt"));
        file(&root.join("box/a.txt"));
        let before = files(root);
        let mut t = Transfer::new(
            vec![(root.join("a.txt"), root.join("box"))],
            false,
            Verb::Move,
        );
        assert!(matches!(t.run(&disk), Next::Clash { .. }));
        t.answer(Clash::Replace, false);
        disk.fail_on_call(2);
        let (step, placed, errors) = done(t.run(&disk));
        assert_eq!(errors, [("a.txt".into(), "disk failed".into())]);
        assert_eq!(step, None);
        assert!(placed.is_empty());
        assert_eq!(files(root), before);
    }
}
