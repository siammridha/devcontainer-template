use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::container::Cmd;

pub(crate) const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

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

    pub fn word(self) -> &'static str {
        match self {
            Status::Modified => "modified",
            Status::Untracked => "untracked",
            Status::Added => "added",
            Status::Deleted => "deleted",
            Status::Conflict => "conflict",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stage {
    pub staged: bool,
    pub unstaged: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    pub status: Status,
    pub added: Option<u32>,
    pub removed: Option<u32>,
    pub stage: Stage,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Repo {
    pub changes: Vec<Change>,
    pub files: Vec<String>,
    /// Ignored folders end in `/`; git does not list what is inside them.
    pub ignored: Vec<String>,
    pub git_dir: PathBuf,
    pub branch: Branch,
}

/// From the last fetched refs; reading it never contacts the remote.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Branch {
    /// `None` when HEAD is detached.
    pub name: Option<String>,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    /// Short hash of HEAD, read only when HEAD is detached.
    pub head: Option<String>,
}

/// Reads the `## ...` entry that `git status --branch` puts first.
pub fn parse_branch(out: &str) -> Branch {
    let Some(line) = out.split('\0').next().and_then(|l| l.strip_prefix("## ")) else {
        return Branch::default();
    };
    if line.starts_with("HEAD (no branch)") {
        return Branch::default();
    }
    if let Some(name) = line.strip_prefix("No commits yet on ") {
        return Branch {
            name: Some(name.to_string()),
            ..Branch::default()
        };
    }
    let (names, track) = match line.split_once(" [") {
        Some((names, track)) => (names, track.trim_end_matches(']')),
        None => (line, ""),
    };
    let (name, upstream) = match names.split_once("...") {
        Some((name, upstream)) => (name, Some(upstream.to_string())),
        None => (names, None),
    };
    let count = |word: &str| {
        track
            .split(", ")
            .find_map(|part| part.strip_prefix(word)?.parse().ok())
            .unwrap_or(0)
    };
    Branch {
        name: Some(name.to_string()),
        upstream,
        ahead: count("ahead "),
        behind: count("behind "),
        head: None,
    }
}

impl Branch {
    /// Tooltips for Pull and Push, in that order.
    pub fn tips(&self) -> [String; 2] {
        let plural = |n: u32| if n == 1 { "commit" } else { "commits" };
        match (&self.name, &self.upstream) {
            (Some(_), Some(up)) => [
                format!("Pull {} {} from {up}", self.behind, plural(self.behind)),
                format!("Push {} {} to {up}", self.ahead, plural(self.ahead)),
            ],
            _ => [
                "No upstream branch".to_string(),
                "No upstream branch".to_string(),
            ],
        }
    }
}

pub(crate) fn git(project: &Path, args: &[&str]) -> Cmd {
    let folder = project.to_string_lossy();
    // English messages, so "not a git repository" can be matched; no prompt, since there is no terminal.
    let mut all = vec![
        "LC_ALL=C",
        "GIT_TERMINAL_PROMPT=0",
        "git",
        "--no-optional-locks",
        "-C",
        &folder,
    ];
    all.extend_from_slice(args);
    Cmd::new("env", &all)
}

pub fn gitignore_line(existing: &str, rel: &str) -> String {
    let newline = if existing.is_empty() || existing.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    let trimmed = rel.trim_end_matches(' ');
    let spaces = "\\ ".repeat(rel.len() - trimmed.len());
    let mut name = String::new();
    for c in trimmed.chars() {
        if matches!(c, '*' | '?' | '[' | '\\') {
            name.push('\\');
        }
        name.push(c);
    }
    format!("{newline}/{name}{spaces}\n")
}

fn owned(args: &[&str]) -> Vec<String> {
    args.iter().map(|a| a.to_string()).collect()
}

pub fn stage_args(path: &str) -> Vec<String> {
    owned(&["--literal-pathspecs", "add", "--", path])
}

pub fn unstage_args(path: &str, has_head: bool) -> Vec<String> {
    if !has_head {
        return untrack_args(path);
    }
    owned(&["--literal-pathspecs", "restore", "--staged", "--", path])
}

pub fn discard_args(path: &str) -> Vec<String> {
    owned(&[
        "--literal-pathspecs",
        "restore",
        "--source=HEAD",
        "--staged",
        "--worktree",
        "--",
        path,
    ])
}

pub fn untrack_args(path: &str) -> Vec<String> {
    owned(&[
        "--literal-pathspecs",
        "rm",
        "--cached",
        "-f",
        "--quiet",
        "--",
        path,
    ])
}

pub fn has_head(project: &Path) -> bool {
    git(project, &["rev-parse", "--verify", "--quiet", "HEAD"])
        .run()
        .ok
}

pub fn in_head(project: &Path, path: &str) -> bool {
    git(project, &["cat-file", "-e", &format!("HEAD:./{path}")])
        .run()
        .ok
}

pub fn strip_prefix<'a>(path: &'a str, prefix: &str) -> Option<&'a str> {
    path.strip_prefix(prefix).filter(|p| !p.is_empty())
}

pub fn parse_status(out: &str, prefix: &str) -> Vec<(String, Status, Stage)> {
    out.split('\0')
        .filter_map(|entry| {
            let (xy, path) = (entry.get(..2)?, entry.get(3..)?);
            let status = if xy == "##" {
                return None;
            } else if xy == "??" {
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
            let stage = Stage {
                staged: !xy.starts_with([' ', '?']),
                unstaged: !xy.ends_with(' '),
            };
            Some((strip_prefix(path, prefix)?.to_string(), status, stage))
        })
        .collect()
}

/// Reads `git diff --name-status -z --no-renames`: a letter, then the path.
pub fn parse_name_status(out: &str) -> Vec<(String, Status)> {
    let mut parts = out.split('\0').filter(|p| !p.is_empty());
    let mut found = Vec::new();
    while let (Some(letter), Some(path)) = (parts.next(), parts.next()) {
        let status = match letter.chars().next() {
            Some('A') => Status::Added,
            Some('D') => Status::Deleted,
            Some('U') => Status::Conflict,
            _ => Status::Modified,
        };
        found.push((path.to_string(), status));
    }
    found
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

/// `Missing` when the file is not in `rev`, there is no commit yet, or the folder is not in git.
pub fn blob_text(project: &Path, rev: &str, path: &str) -> Result<Text, String> {
    let object = format!("{rev}:./{path}");
    let size = git(project, &["cat-file", "-s", &object]).run();
    if !size.ok {
        let absent = [
            "does not exist",
            "not in '",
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
    let out = git(project, &["show", "--textconv", &object]).run();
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

pub(crate) fn failed(out: &crate::container::Output) -> String {
    match out.stderr.trim() {
        "" => "The command failed".to_string(),
        e => e.to_string(),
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
            "--branch",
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
        .map(|(path, status, stage)| {
            let (added, removed) = match counts.as_ref().and_then(|c| c.get(&path)) {
                Some(&c) => c,
                None => (None, None),
            };
            Change {
                path,
                status,
                added,
                removed,
                stage,
            }
        })
        .collect();
    changes.sort_by(|a, b| a.path.cmp(&b.path));
    let mut branch = parse_branch(&status.stdout);
    if branch.name.is_none() {
        let head = git(project, &["rev-parse", "--short", "HEAD"]).run();
        branch.head = head.ok.then(|| head.stdout.trim().to_string());
    }
    let mut files = parse_files(&files.stdout);
    files.extend(changes.iter().map(|c| c.path.clone()));
    files.sort();
    files.dedup();
    Ok(Some(Repo {
        changes,
        files,
        ignored: parse_files(&ignored.stdout),
        git_dir,
        branch,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn statuses(out: &str, prefix: &str) -> Vec<(String, Status)> {
        parse_status(out, prefix)
            .into_iter()
            .map(|(path, status, _)| (path, status))
            .collect()
    }

    #[test]
    fn stage_from_xy() {
        let stage = |staged, unstaged| Stage { staged, unstaged };
        let out = "M  a\0 M b\0MM c\0?? d\0A  e\0UU f\0DD g\0AU h\0D  i\0 D j\0";
        let got: Vec<_> = parse_status(out, "").into_iter().map(|e| e.2).collect();
        assert_eq!(
            got,
            [
                stage(true, false),
                stage(false, true),
                stage(true, true),
                stage(false, true),
                stage(true, false),
                stage(true, true),
                stage(true, true),
                stage(true, true),
                stage(true, false),
                stage(false, true),
            ]
        );
    }

    #[test]
    fn gitignore_adds_newline_first() {
        assert_eq!(gitignore_line("target", "a.log"), "\n/a.log\n");
        assert_eq!(gitignore_line("", "a.log"), "/a.log\n");
        assert_eq!(gitignore_line("x\n", "a.log"), "/a.log\n");
    }

    #[test]
    fn gitignore_escapes_specials() {
        let cases = [
            ("#n.md", "/#n.md\n"),
            ("!x", "/!x\n"),
            ("a b ", "/a b\\ \n"),
            ("a  ", "/a\\ \\ \n"),
            ("src/a.log", "/src/a.log\n"),
            ("build/", "/build/\n"),
            ("web/build/", "/web/build/\n"),
        ];
        for (rel, want) in cases {
            assert_eq!(gitignore_line("", rel), want, "{rel:?}");
        }
    }

    #[test]
    fn gitignore_escapes_globs() {
        assert_eq!(gitignore_line("", "a[1].txt"), "/a\\[1].txt\n");
        assert_eq!(gitignore_line("", "x*?"), "/x\\*\\?\n");
        assert_eq!(gitignore_line("", "b\\c"), "/b\\\\c\n");
    }

    #[test]
    fn discard_args_cover_index_and_tree() {
        assert_eq!(
            discard_args("a"),
            [
                "--literal-pathspecs",
                "restore",
                "--source=HEAD",
                "--staged",
                "--worktree",
                "--",
                "a"
            ]
        );
        assert_eq!(stage_args("a"), ["--literal-pathspecs", "add", "--", "a"]);
        assert_eq!(
            unstage_args("a", true),
            ["--literal-pathspecs", "restore", "--staged", "--", "a"]
        );
        let remove = [
            "--literal-pathspecs",
            "rm",
            "--cached",
            "-f",
            "--quiet",
            "--",
            "a",
        ];
        assert_eq!(unstage_args("a", false), remove);
        assert_eq!(untrack_args("a"), remove);
    }

    fn run_args(dir: &Path, args: Vec<String>) {
        run(dir, &args.iter().map(String::as_str).collect::<Vec<_>>());
    }

    fn stages(dir: &Path) -> Vec<(String, Stage)> {
        let changes = read(dir, false).unwrap().unwrap().changes;
        changes.into_iter().map(|c| (c.path, c.stage)).collect()
    }

    #[test]
    fn stage_and_discard_take_the_path_literally() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        run(dir, &["init", "-q"]);
        fs::write(dir.join("a1"), "old\n").unwrap();
        fs::write(dir.join("a[1]"), "old\n").unwrap();
        run(dir, &["add", "."]);
        run(dir, &["commit", "-qm", "first"]);
        fs::write(dir.join("a1"), "new\n").unwrap();
        fs::write(dir.join("a[1]"), "new\n").unwrap();

        run_args(dir, stage_args("a[1]"));
        let stage = |staged, unstaged| Stage { staged, unstaged };
        assert_eq!(
            stages(dir),
            [
                ("a1".to_string(), stage(false, true)),
                ("a[1]".to_string(), stage(true, false)),
            ]
        );
        run_args(dir, discard_args("a[1]"));
        assert_eq!(fs::read_to_string(dir.join("a[1]")).unwrap(), "old\n");
        assert_eq!(fs::read_to_string(dir.join("a1")).unwrap(), "new\n");
    }

    #[test]
    fn untrack_removes_an_edited_added_file_from_the_index_only() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        run(dir, &["init", "-q"]);
        run(dir, &["commit", "-qm", "first", "--allow-empty"]);
        fs::write(dir.join("a"), "one\n").unwrap();
        run(dir, &["add", "a"]);
        fs::write(dir.join("a"), "two\n").unwrap();
        run_args(dir, untrack_args("a"));
        let repo = read(dir, false).unwrap().unwrap();
        assert_eq!(repo.changes[0].status, Status::Untracked);
        assert_eq!(fs::read_to_string(dir.join("a")).unwrap(), "two\n");
    }

    #[test]
    fn unstage_works_before_the_first_commit() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        run(dir, &["init", "-q"]);
        fs::write(dir.join("a"), "x\n").unwrap();
        run(dir, &["add", "a"]);
        assert!(!has_head(dir));
        run_args(dir, unstage_args("a", has_head(dir)));
        let repo = read(dir, false).unwrap().unwrap();
        assert_eq!(repo.changes[0].status, Status::Untracked);
        assert_eq!(fs::read_to_string(dir.join("a")).unwrap(), "x\n");
        run(dir, &["commit", "-qm", "first", "--allow-empty"]);
        assert!(has_head(dir));
    }

    #[test]
    fn in_head_is_true_only_for_committed_files() {
        let root = tempfile::tempdir().unwrap();
        run(root.path(), &["init", "-q"]);
        fs::write(root.path().join("a"), "x\n").unwrap();
        run(root.path(), &["add", "a"]);
        assert!(!in_head(root.path(), "a"));
        run(root.path(), &["commit", "-qm", "first"]);
        assert!(in_head(root.path(), "a"));
        assert!(!in_head(root.path(), "b"));
    }

    #[test]
    fn in_head_reads_paths_from_a_project_inside_a_bigger_repo() {
        let root = tempfile::tempdir().unwrap();
        let project = root.path().join("sub");
        fs::create_dir(&project).unwrap();
        fs::write(project.join("a"), "x\n").unwrap();
        run(root.path(), &["init", "-q"]);
        run(root.path(), &["add", "."]);
        run(root.path(), &["commit", "-qm", "first"]);
        assert!(in_head(&project, "a"));
        assert!(!in_head(&project, "b"));
    }

    #[test]
    fn branch_line_gives_name_upstream_and_counts() {
        let branch = |name: Option<&str>, upstream: Option<&str>, ahead, behind| Branch {
            name: name.map(String::from),
            upstream: upstream.map(String::from),
            ahead,
            behind,
            head: None,
        };
        let cases = [
            (
                "## main...origin/main [ahead 1, behind 2]\0 M a.ts\0",
                branch(Some("main"), Some("origin/main"), 1, 2),
            ),
            (
                "## dev...origin/dev [behind 3]\0",
                branch(Some("dev"), Some("origin/dev"), 0, 3),
            ),
            (
                "## main...origin/main\0",
                branch(Some("main"), Some("origin/main"), 0, 0),
            ),
            (
                "## main...origin/main [gone]\0",
                branch(Some("main"), Some("origin/main"), 0, 0),
            ),
            ("## topic\0", branch(Some("topic"), None, 0, 0)),
            ("## HEAD (no branch)\0", branch(None, None, 0, 0)),
            (
                "## No commits yet on main\0",
                branch(Some("main"), None, 0, 0),
            ),
        ];
        for (out, want) in cases {
            assert_eq!(parse_branch(out), want, "{out:?}");
        }
        assert_eq!(
            statuses("## main\0 M a.ts\0", ""),
            vec![("a.ts".to_string(), Status::Modified)]
        );
    }

    #[test]
    fn status_letters_follow_vscode() {
        let out = " M a.ts\0?? new.ts\0D  gone.ts\0 D lost.ts\0A  staged.ts\0MM both.ts\0UU x.ts\0AA y.ts\0DU z.ts\0";
        assert_eq!(
            statuses(out, ""),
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
            statuses("?? new.ts\0", ""),
            vec![("new.ts".to_string(), Status::Untracked)]
        );
    }

    #[test]
    fn paths_outside_the_project_prefix_are_dropped() {
        let out = " M fixture/src/a.ts\0 M other/b.ts\0";
        assert_eq!(
            statuses(out, "fixture/"),
            vec![("src/a.ts".to_string(), Status::Modified)]
        );
    }

    #[test]
    fn name_status_reads_letters_and_paths() {
        assert_eq!(
            parse_name_status("M\0src/a.ts\0A\0new.ts\0D\0gone.ts\0T\0link\0"),
            vec![
                ("src/a.ts".to_string(), Status::Modified),
                ("new.ts".to_string(), Status::Added),
                ("gone.ts".to_string(), Status::Deleted),
                ("link".to_string(), Status::Modified),
            ]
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
            stage: Stage {
                staged: false,
                unstaged: true,
            },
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
    fn read_counts_commits_ahead_and_behind_the_fetched_upstream() {
        let root = tempfile::tempdir().unwrap();
        let (origin, mine, theirs) = (
            root.path().join("origin.git"),
            root.path().join("mine"),
            root.path().join("theirs"),
        );
        run(
            root.path(),
            &["init", "-q", "--bare", "-b", "trunk", "origin.git"],
        );
        run(
            root.path(),
            &["clone", "-q", origin.to_str().unwrap(), "mine"],
        );
        fs::write(mine.join("a"), "1\n").unwrap();
        run(&mine, &["add", "."]);
        run(&mine, &["commit", "-qm", "one"]);
        run(&mine, &["push", "-q", "-u", "origin", "trunk"]);
        run(
            root.path(),
            &["clone", "-q", origin.to_str().unwrap(), "theirs"],
        );
        fs::write(theirs.join("b"), "1\n").unwrap();
        run(&theirs, &["add", "."]);
        run(&theirs, &["commit", "-qm", "two"]);
        run(&theirs, &["push", "-q"]);
        fs::write(mine.join("c"), "1\n").unwrap();
        run(&mine, &["add", "."]);
        run(&mine, &["commit", "-qm", "three"]);
        let before = read(&mine, false).unwrap().unwrap().branch;
        assert_eq!((before.ahead, before.behind), (1, 0));
        run(&mine, &["fetch", "-q"]);
        let after = read(&mine, false).unwrap().unwrap().branch;
        assert_eq!(after.name.as_deref(), Some("trunk"));
        assert_eq!(after.upstream.as_deref(), Some("origin/trunk"));
        assert_eq!((after.ahead, after.behind), (1, 1));
        run(&mine, &["switch", "-q", "-c", "topic"]);
        let topic = read(&mine, false).unwrap().unwrap().branch;
        assert_eq!(
            (topic.name.as_deref(), topic.upstream),
            (Some("topic"), None)
        );
        assert_eq!(topic.head, None);
        run(&mine, &["switch", "-q", "--detach", "HEAD~1"]);
        let detached = read(&mine, false).unwrap().unwrap().branch;
        let short = std::process::Command::new("git")
            .args(["rev-parse", "--short", "HEAD"])
            .current_dir(&mine)
            .output()
            .unwrap()
            .stdout;
        assert_eq!(detached.name, None);
        assert_eq!(
            detached.head.as_deref(),
            Some(String::from_utf8(short).unwrap().trim())
        );
    }

    #[test]
    fn sync_tooltips_name_the_upstream_and_counts() {
        let tracking = Branch {
            name: Some("main".into()),
            upstream: Some("origin/main".into()),
            ahead: 1,
            behind: 3,
            head: None,
        };
        assert_eq!(
            tracking.tips(),
            [
                "Pull 3 commits from origin/main".to_string(),
                "Push 1 commit to origin/main".to_string(),
            ]
        );
        let alone = Branch {
            name: Some("topic".into()),
            ..Branch::default()
        };
        assert_eq!(
            alone.tips(),
            [
                "No upstream branch".to_string(),
                "No upstream branch".to_string(),
            ]
        );
        let detached = Branch {
            upstream: Some("upstream/main".into()),
            ..Branch::default()
        };
        assert_eq!(detached.tips()[0], "No upstream branch");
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
    fn blob_text_reads_the_committed_file_relative_to_the_project() {
        let root = tempfile::tempdir().unwrap();
        let project = root.path().join("fixture");
        fs::create_dir_all(project.join("src")).unwrap();
        assert_eq!(blob_text(&project, "HEAD", "src/a.ts"), Ok(Text::Missing));
        run(root.path(), &["init", "-q"]);
        fs::write(project.join("src/a.ts"), "one\n").unwrap();
        assert_eq!(blob_text(&project, "HEAD", "src/a.ts"), Ok(Text::Missing));
        run(root.path(), &["add", "."]);
        run(root.path(), &["commit", "-qm", "first"]);
        fs::write(project.join("src/a.ts"), "two\n").unwrap();
        fs::write(project.join("new.ts"), "x\n").unwrap();
        assert_eq!(
            blob_text(&project, "HEAD", "src/a.ts"),
            Ok(Text::Text("one\n".into()))
        );
        assert_eq!(blob_text(&project, "HEAD", "new.ts"), Ok(Text::Missing));
        assert_eq!(blob_text(&project, "HEAD", "never.ts"), Ok(Text::Missing));
        run(root.path(), &["commit", "-qam", "second"]);
        assert_eq!(
            blob_text(&project, "HEAD~1", "src/a.ts"),
            Ok(Text::Text("one\n".into()))
        );
        assert_eq!(blob_text(&project, "HEAD~1", "new.ts"), Ok(Text::Missing));
    }

    #[test]
    fn blob_text_reads_the_stored_text_and_tells_binary_and_too_big_apart() {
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
            blob_text(root.path(), "HEAD", "a.txt"),
            Ok(Text::Text("one\n".into()))
        );
        assert_eq!(blob_text(root.path(), "HEAD", "b.bin"), Ok(Text::Binary));
        assert_eq!(blob_text(root.path(), "HEAD", "big.md"), Ok(Text::TooBig));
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
    fn git_runs_with_english_messages_and_never_prompts() {
        let cmd = git(Path::new("/p"), &["status"]);
        assert_eq!(cmd.program, "env");
        assert_eq!(cmd.args[..3], ["LC_ALL=C", "GIT_TERMINAL_PROMPT=0", "git"]);
    }
}
