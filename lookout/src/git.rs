use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::container::Cmd;

const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Modified,
    Untracked,
    Added,
    Deleted,
    Conflict,
}

impl Status {
    pub fn letter(self) -> &'static str {
        match self {
            Status::Modified => "M",
            Status::Untracked => "U",
            Status::Added => "A",
            Status::Deleted => "D",
            Status::Conflict => "!",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    pub status: Status,
    pub added: Option<u32>,
    pub removed: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Repo {
    pub changes: Vec<Change>,
    pub files: Vec<String>,
    /// Ignored folders end in `/`; git does not list what is inside them.
    pub ignored: Vec<String>,
    pub git_dir: PathBuf,
}

fn git(project: &Path, args: &[&str]) -> Cmd {
    let folder = project.to_string_lossy();
    // English messages, so "not a git repository" can be matched.
    let mut all = vec!["LC_ALL=C", "git", "--no-optional-locks", "-C", &folder];
    all.extend_from_slice(args);
    Cmd::new("env", &all)
}

pub fn strip_prefix<'a>(path: &'a str, prefix: &str) -> Option<&'a str> {
    path.strip_prefix(prefix).filter(|p| !p.is_empty())
}

pub fn parse_status(out: &str, prefix: &str) -> Vec<(String, Status)> {
    out.split('\0')
        .filter_map(|entry| {
            let (xy, path) = (entry.get(..2)?, entry.get(3..)?);
            let status = if xy == "??" {
                Status::Untracked
            } else if xy.contains('U') || xy == "AA" || xy == "DD" {
                Status::Conflict
            } else if xy.contains('D') {
                Status::Deleted
            } else if xy.contains('A') {
                Status::Added
            } else {
                Status::Modified
            };
            Some((strip_prefix(path, prefix)?.to_string(), status))
        })
        .collect()
}

pub fn parse_numstat(out: &str, prefix: &str) -> HashMap<String, (Option<u32>, Option<u32>)> {
    out.split('\0')
        .filter_map(|entry| {
            let mut parts = entry.splitn(3, '\t');
            let added = parts.next()?.parse().ok();
            let removed = parts.next()?.parse().ok();
            let path = strip_prefix(parts.next()?, prefix)?;
            Some((path.to_string(), (added, removed)))
        })
        .collect()
}

pub fn parse_files(out: &str) -> Vec<String> {
    out.split('\0')
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect()
}

/// Git's rule: a NUL byte near the start means binary.
pub fn is_binary(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(8000)].contains(&0)
}

pub fn line_count(bytes: &[u8]) -> Option<u32> {
    if is_binary(bytes) {
        return None;
    }
    let newlines = bytes.iter().filter(|&&b| b == b'\n').count();
    let last = usize::from(bytes.last().is_some_and(|&b| b != b'\n'));
    u32::try_from(newlines + last).ok()
}

// Reading a huge new file on every refresh would be slow; past this it gets no counts.
const COUNT_LIMIT: u64 = 8 << 20;

/// Git does not count lines in new files, so they are read from disk.
pub fn new_file_lines(path: &Path) -> Option<u32> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > COUNT_LIMIT {
        return None;
    }
    line_count(&std::fs::read(path).ok()?)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Text {
    Missing,
    Binary,
    TooBig,
    Text(String),
}

pub fn read_text(path: &Path) -> Text {
    let Ok(meta) = std::fs::metadata(path) else {
        return Text::Missing;
    };
    if !meta.is_file() {
        return Text::Missing;
    }
    if meta.len() > COUNT_LIMIT {
        return Text::TooBig;
    }
    match std::fs::read(path) {
        Err(_) => Text::Missing,
        Ok(bytes) if is_binary(&bytes) => Text::Binary,
        Ok(bytes) => Text::Text(String::from_utf8_lossy(&bytes).into_owned()),
    }
}

/// `Missing` when the file is not in HEAD, there is no commit yet, or the folder is not in git.
pub fn head_text(project: &Path, path: &str) -> Result<Text, String> {
    let object = format!("HEAD:./{path}");
    let size = git(project, &["cat-file", "-s", &object]).run();
    if !size.ok {
        let absent = [
            "does not exist",
            "not in 'HEAD'",
            "invalid object name",
            "not a git repository",
        ];
        if absent.iter().any(|m| size.stderr.contains(m)) {
            return Ok(Text::Missing);
        }
        return Err(failed(&size));
    }
    if size
        .stdout
        .trim()
        .parse::<u64>()
        .is_ok_and(|n| n > COUNT_LIMIT)
    {
        return Ok(Text::TooBig);
    }
    // --filters applies eol and smudge settings, so the text matches the working tree's form.
    let out = git(project, &["cat-file", "--filters", &object]).run();
    if !out.ok {
        return Err(failed(&out));
    }
    Ok(if is_binary(out.stdout.as_bytes()) {
        Text::Binary
    } else {
        Text::Text(out.stdout)
    })
}

/// Paths in the git folder come as `.git/...`, even when it is outside the project.
pub fn ignored_event(rel: &str) -> bool {
    if let Some(inside) = rel.strip_prefix(".git/") {
        return inside.ends_with(".lock")
            || ["objects", "subtree-cache"]
                .iter()
                .any(|dir| inside == *dir || inside.starts_with(&format!("{dir}/")));
    }
    let parts: Vec<&str> = rel.split('/').collect();
    parts
        .iter()
        .position(|p| *p == "node_modules")
        .is_some_and(|i| parts.len() > i + 2)
}

fn failed(out: &crate::container::Output) -> String {
    match out.stderr.trim() {
        "" => "git failed".to_string(),
        e => crate::container::last_lines(e, 5),
    }
}

/// `Ok(None)` when the folder is not in a git repo. Without `with_counts` no change has line counts;
/// new files never do (see [`new_file_lines`]).
pub fn read(project: &Path, with_counts: bool) -> Result<Option<Repo>, String> {
    let rev_parse = git(
        project,
        &["rev-parse", "--absolute-git-dir", "--show-prefix"],
    )
    .run();
    if !rev_parse.ok {
        if rev_parse.stderr.contains("not a git repository") {
            return Ok(None);
        }
        return Err(failed(&rev_parse));
    }
    let mut lines = rev_parse.stdout.lines();
    let git_dir = PathBuf::from(lines.next().unwrap_or_default());
    let prefix = lines.next().unwrap_or_default();

    let status = git(
        project,
        &[
            "status",
            "--porcelain",
            "-z",
            "--untracked-files=all",
            "--no-renames",
            "--",
            ".",
        ],
    )
    .run();
    if !status.ok {
        return Err(failed(&status));
    }
    let counts = if with_counts {
        let numstat_args = |base| ["diff", "--numstat", "-z", "--no-renames", base, "--", "."];
        let mut numstat = git(project, &numstat_args("HEAD")).run();
        if !numstat.ok {
            numstat = git(project, &numstat_args(EMPTY_TREE)).run();
        }
        if !numstat.ok {
            return Err(failed(&numstat));
        }
        Some(parse_numstat(&numstat.stdout, prefix))
    } else {
        None
    };
    let files = git(
        project,
        &[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ],
    )
    .run();
    if !files.ok {
        return Err(failed(&files));
    }
    let ignored = git(
        project,
        &[
            "ls-files",
            "-z",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--directory",
        ],
    )
    .run();
    if !ignored.ok {
        return Err(failed(&ignored));
    }

    let mut changes: Vec<Change> = parse_status(&status.stdout, prefix)
        .into_iter()
        .map(|(path, status)| {
            let (added, removed) = match counts.as_ref().and_then(|c| c.get(&path)) {
                Some(&c) => c,
                None => (None, None),
            };
            Change {
                path,
                status,
                added,
                removed,
            }
        })
        .collect();
    changes.sort_by(|a, b| a.path.cmp(&b.path));
    let mut files = parse_files(&files.stdout);
    files.extend(changes.iter().map(|c| c.path.clone()));
    files.sort();
    files.dedup();
    Ok(Some(Repo {
        changes,
        files,
        ignored: parse_files(&ignored.stdout),
        git_dir,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn status_letters_follow_vscode() {
        let out = " M a.ts\0?? new.ts\0D  gone.ts\0 D lost.ts\0A  staged.ts\0MM both.ts\0UU x.ts\0AA y.ts\0DU z.ts\0";
        assert_eq!(
            parse_status(out, ""),
            vec![
                ("a.ts".to_string(), Status::Modified),
                ("new.ts".to_string(), Status::Untracked),
                ("gone.ts".to_string(), Status::Deleted),
                ("lost.ts".to_string(), Status::Deleted),
                ("staged.ts".to_string(), Status::Added),
                ("both.ts".to_string(), Status::Modified),
                ("x.ts".to_string(), Status::Conflict),
                ("y.ts".to_string(), Status::Conflict),
                ("z.ts".to_string(), Status::Conflict),
            ]
        );
        let letters: Vec<_> = [
            Status::Modified,
            Status::Untracked,
            Status::Added,
            Status::Deleted,
            Status::Conflict,
        ]
        .map(Status::letter)
        .to_vec();
        assert_eq!(letters, ["M", "U", "A", "D", "!"]);
        assert_eq!(
            parse_status("?? new.ts\0", ""),
            vec![("new.ts".to_string(), Status::Untracked)]
        );
    }

    #[test]
    fn paths_outside_the_project_prefix_are_dropped() {
        let out = " M fixture/src/a.ts\0 M other/b.ts\0";
        assert_eq!(
            parse_status(out, "fixture/"),
            vec![("src/a.ts".to_string(), Status::Modified)]
        );
    }

    #[test]
    fn numstat_reads_counts_and_binary_files() {
        let counts = parse_numstat("3\t1\tp/a.ts\0-\t-\tp/img.png\0", "p/");
        assert_eq!(counts["a.ts"], (Some(3), Some(1)));
        assert_eq!(counts["img.png"], (None, None));
    }

    #[test]
    fn line_count_counts_a_last_line_without_newline_and_skips_binary() {
        assert_eq!(line_count(b""), Some(0));
        assert_eq!(line_count(b"a\nb\n"), Some(2));
        assert_eq!(line_count(b"a\nb"), Some(2));
        assert_eq!(line_count(b"a\0b"), None);
    }

    #[test]
    fn new_files_over_the_size_limit_get_no_line_count() {
        let dir = tempfile::tempdir().unwrap();
        let small = dir.path().join("small.txt");
        fs::write(&small, "a\nb\n").unwrap();
        assert_eq!(new_file_lines(&small), Some(2));
        let big = dir.path().join("big.txt");
        fs::write(&big, "a\n".repeat(COUNT_LIMIT as usize / 2 + 1)).unwrap();
        assert_eq!(new_file_lines(&big), None);
        assert_eq!(new_file_lines(dir.path()), None);
    }

    #[test]
    fn events_vscode_skips_are_ignored() {
        assert!(ignored_event(".git/objects/ab/cdef"));
        assert!(ignored_event(".git/subtree-cache/x"));
        assert!(ignored_event(".git/index.lock"));
        assert!(ignored_event(".git/refs/heads/main.lock"));
        assert!(ignored_event("node_modules/react/index.js"));
        assert!(ignored_event("web/node_modules/react/lib/a.js"));
        assert!(!ignored_event("node_modules/react"));
        assert!(!ignored_event(".git/HEAD"));
        assert!(!ignored_event(".git/index"));
        assert!(!ignored_event(".git/logs/HEAD"));
        assert!(!ignored_event("Cargo.lock"));
        assert!(!ignored_event("src/objects.ts"));
    }

    fn run(dir: &Path, args: &[&str]) {
        let ok = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?}");
    }

    #[test]
    fn read_finds_changes_in_a_project_inside_a_bigger_repo() {
        let root = tempfile::tempdir().unwrap();
        let project = root.path().join("fixture");
        fs::create_dir_all(project.join("src")).unwrap();
        fs::write(project.join("src/a.ts"), "one\ntwo\n").unwrap();
        fs::write(project.join("gone.ts"), "x\n").unwrap();
        fs::write(root.path().join("outside.ts"), "x\n").unwrap();
        run(root.path(), &["init", "-q"]);
        run(root.path(), &["add", "."]);
        run(root.path(), &["commit", "-qm", "first"]);
        fs::write(project.join("src/a.ts"), "one\n2\nthree\n").unwrap();
        fs::write(project.join("new.ts"), "a\nb\nc").unwrap();
        fs::remove_file(project.join("gone.ts")).unwrap();
        fs::write(root.path().join("outside.ts"), "y\n").unwrap();

        let repo = read(&project, true).unwrap().unwrap();
        let change = |path: &str, status, counts: Option<(u32, u32)>| Change {
            path: path.to_string(),
            status,
            added: counts.map(|c| c.0),
            removed: counts.map(|c| c.1),
        };
        assert_eq!(
            repo.changes,
            vec![
                change("gone.ts", Status::Deleted, Some((0, 1))),
                change("new.ts", Status::Untracked, None),
                change("src/a.ts", Status::Modified, Some((2, 1))),
            ]
        );
        assert_eq!(new_file_lines(&project.join("new.ts")), Some(3));
        assert_eq!(repo.files, vec!["gone.ts", "new.ts", "src/a.ts"]);
        let uncounted = read(&project, false).unwrap().unwrap();
        let counts: Vec<_> = uncounted
            .changes
            .iter()
            .map(|c| (c.added, c.removed))
            .collect();
        assert_eq!(counts, [(None, None); 3]);
        assert_eq!(
            repo.git_dir,
            fs::canonicalize(root.path().join(".git")).unwrap()
        );
    }

    #[test]
    fn read_lists_ignored_files_and_folders() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join("build/deep")).unwrap();
        fs::write(root.path().join("build/deep/out.bin"), "x").unwrap();
        fs::write(root.path().join(".gitignore"), "build/\n*.log\n").unwrap();
        fs::write(root.path().join("debug.log"), "x").unwrap();
        fs::write(root.path().join("a.ts"), "x\n").unwrap();
        run(root.path(), &["init", "-q"]);
        let repo = read(root.path(), false).unwrap().unwrap();
        assert_eq!(repo.ignored, vec!["build/", "debug.log"]);
        assert_eq!(repo.files, vec![".gitignore", "a.ts"]);
    }

    #[test]
    fn read_works_before_the_first_commit() {
        let root = tempfile::tempdir().unwrap();
        run(root.path(), &["init", "-q"]);
        fs::write(root.path().join("a.ts"), "x\n").unwrap();
        run(root.path(), &["add", "a.ts"]);
        let repo = read(root.path(), true).unwrap().unwrap();
        assert_eq!(repo.changes[0].status, Status::Added);
        assert_eq!(repo.changes[0].added, Some(1));
    }

    #[test]
    fn a_folder_outside_git_is_not_a_repo() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read(dir.path(), true), Ok(None));
    }

    #[test]
    fn head_text_reads_the_committed_file_relative_to_the_project() {
        let root = tempfile::tempdir().unwrap();
        let project = root.path().join("fixture");
        fs::create_dir_all(project.join("src")).unwrap();
        assert_eq!(head_text(&project, "src/a.ts"), Ok(Text::Missing));
        run(root.path(), &["init", "-q"]);
        fs::write(project.join("src/a.ts"), "one\n").unwrap();
        assert_eq!(head_text(&project, "src/a.ts"), Ok(Text::Missing));
        run(root.path(), &["add", "."]);
        run(root.path(), &["commit", "-qm", "first"]);
        fs::write(project.join("src/a.ts"), "two\n").unwrap();
        fs::write(project.join("new.ts"), "x\n").unwrap();
        assert_eq!(
            head_text(&project, "src/a.ts"),
            Ok(Text::Text("one\n".into()))
        );
        assert_eq!(head_text(&project, "new.ts"), Ok(Text::Missing));
        assert_eq!(head_text(&project, "never.ts"), Ok(Text::Missing));
    }

    #[test]
    fn head_text_applies_eol_attributes_and_tells_binary_and_too_big_apart() {
        let root = tempfile::tempdir().unwrap();
        run(root.path(), &["init", "-q"]);
        fs::write(root.path().join(".gitattributes"), "*.txt eol=crlf\n").unwrap();
        fs::write(root.path().join("a.txt"), "one\r\n").unwrap();
        fs::write(root.path().join("b.bin"), b"PK\0\x03").unwrap();
        fs::write(
            root.path().join("big.md"),
            "a\n".repeat(COUNT_LIMIT as usize / 2 + 1),
        )
        .unwrap();
        run(root.path(), &["add", "."]);
        run(root.path(), &["commit", "-qm", "first"]);
        assert_eq!(
            head_text(root.path(), "a.txt"),
            Ok(Text::Text("one\r\n".into()))
        );
        assert_eq!(head_text(root.path(), "b.bin"), Ok(Text::Binary));
        assert_eq!(head_text(root.path(), "big.md"), Ok(Text::TooBig));
    }

    #[test]
    fn read_text_tells_missing_binary_and_too_big_files_apart() {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name);
        fs::write(path("a.txt"), "hi\n").unwrap();
        fs::write(path("b.bin"), b"PK\0\x03").unwrap();
        fs::write(path("big.txt"), "a\n".repeat(COUNT_LIMIT as usize / 2 + 1)).unwrap();
        assert_eq!(read_text(&path("a.txt")), Text::Text("hi\n".into()));
        assert_eq!(read_text(&path("b.bin")), Text::Binary);
        assert_eq!(read_text(&path("big.txt")), Text::TooBig);
        assert_eq!(read_text(&path("none")), Text::Missing);
        assert_eq!(read_text(dir.path()), Text::Missing);
    }

    #[test]
    fn git_runs_with_english_messages() {
        let cmd = git(Path::new("/p"), &["status"]);
        assert_eq!(cmd.program, "env");
        assert_eq!(cmd.args[..2], ["LC_ALL=C", "git"]);
    }
}
