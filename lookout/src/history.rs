use std::path::Path;

use crate::git::{self, Change, EMPTY_TREE, git};

/// Commits read at a time, as VS Code's `scm.graph.pageSize`.
pub const PAGE: usize = 50;
const FIELDS: usize = 6;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ref {
    /// `None` when HEAD is detached.
    Head(Option<String>),
    Local(String),
    Remote(String),
    Tag(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    pub hash: String,
    pub parents: Vec<String>,
    pub author: String,
    pub time: i64,
    pub refs: Vec<Ref>,
    pub subject: String,
}

impl Commit {
    pub fn short(&self) -> &str {
        short(&self.hash)
    }
}

pub fn short(hash: &str) -> &str {
    hash.get(..7).unwrap_or(hash)
}

/// Reads `%D` with `--decorate=full`: `HEAD -> refs/heads/main, refs/remotes/origin/main, tag: refs/tags/v1`.
/// HEAD comes first, as in the demo.
pub fn parse_refs(decorations: &str) -> Vec<Ref> {
    let mut refs: Vec<Ref> = Vec::new();
    for name in decorations.split(", ").filter(|n| !n.is_empty()) {
        let found = if let Some(head) = name.strip_prefix("HEAD -> ") {
            Ref::Head(Some(
                head.strip_prefix("refs/heads/").unwrap_or(head).to_string(),
            ))
        } else if name == "HEAD" {
            Ref::Head(None)
        } else if let Some(tag) = name.strip_prefix("tag: ") {
            Ref::Tag(tag.strip_prefix("refs/tags/").unwrap_or(tag).to_string())
        } else if name.ends_with("/HEAD") {
            continue;
        } else if let Some(remote) = name.strip_prefix("refs/remotes/") {
            Ref::Remote(remote.to_string())
        } else {
            Ref::Local(name.strip_prefix("refs/heads/").unwrap_or(name).to_string())
        };
        refs.push(found);
    }
    refs.sort_by_key(|r| !matches!(r, Ref::Head(_)));
    refs
}

pub fn parse_log(out: &str) -> Vec<Commit> {
    let fields: Vec<&str> = out.split('\0').collect();
    fields
        .as_chunks::<FIELDS>()
        .0
        .iter()
        .map(|f| Commit {
            hash: f[0].trim_start_matches('\n').to_string(),
            parents: f[1]
                .split(' ')
                .filter(|p| !p.is_empty())
                .map(String::from)
                .collect(),
            author: f[2].to_string(),
            time: f[3].parse().unwrap_or(0),
            refs: parse_refs(f[4]),
            subject: f[5].to_string(),
        })
        .collect()
}

/// The first `count` commits. Local only: reads branches, remote branches and HEAD, not stashes (as VS Code's graph).
pub fn log(project: &Path, count: usize) -> Result<Vec<Commit>, String> {
    let count = format!("-n{count}");
    let out = git(
        project,
        &[
            "log",
            "--branches",
            "--remotes",
            "HEAD",
            "--topo-order",
            "--decorate=full",
            "-z",
            "--format=%H%x00%P%x00%an%x00%at%x00%D%x00%s",
            &count,
            "--",
        ],
    )
    .run();
    if !out.ok {
        let empty = [
            "does not have any commits",
            "bad revision 'HEAD'",
            "unknown revision",
        ];
        if empty.iter().any(|m| out.stderr.contains(m)) {
            return Ok(Vec::new());
        }
        return Err(git::failed(&out));
    }
    Ok(parse_log(&out.stdout))
}

/// True when no remote branch has the commit.
pub fn unpushed(project: &Path, hash: &str) -> Result<bool, String> {
    let out = git(
        project,
        &["rev-list", "-n1", hash, "--not", "--remotes", "--"],
    )
    .run();
    if !out.ok {
        return Err(git::failed(&out));
    }
    Ok(!out.stdout.trim().is_empty())
}

/// The commit's files compared with its first parent (the empty tree for the root commit).
pub fn details(project: &Path, commit: &Commit) -> Result<Vec<Change>, String> {
    let parent = commit.parents.first().map_or(EMPTY_TREE, String::as_str);
    let diff = |what| {
        git(
            project,
            &[
                "diff",
                what,
                "-z",
                "--no-renames",
                "--relative",
                parent,
                &commit.hash,
            ],
        )
        .run()
    };
    let names = diff("--name-status");
    if !names.ok {
        return Err(git::failed(&names));
    }
    let numstat = diff("--numstat");
    if !numstat.ok {
        return Err(git::failed(&numstat));
    }
    let counts = git::parse_numstat(&numstat.stdout, "");
    let mut files: Vec<Change> = git::parse_name_status(&names.stdout)
        .into_iter()
        .map(|(path, status)| {
            let (added, removed) = counts.get(&path).copied().unwrap_or((None, None));
            Change {
                path,
                status,
                added,
                removed,
            }
        })
        .collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

/// `None` before the first commit.
pub fn head(project: &Path) -> Result<Option<String>, String> {
    let out = git(project, &["rev-parse", "--verify", "-q", "HEAD"]).run();
    match (out.ok, out.stdout.trim()) {
        (true, hash) => Ok(Some(hash.to_string())),
        (false, "") if out.stderr.trim().is_empty() => Ok(None),
        _ => Err(git::failed(&out)),
    }
}

/// `None` for the root commit.
pub fn first_parent(project: &Path, hash: &str) -> Result<Option<String>, String> {
    let out = git(
        project,
        &["rev-parse", "--verify", "-q", &format!("{hash}^")],
    )
    .run();
    match (out.ok, out.stdout.trim()) {
        (true, parent) => Ok(Some(parent.to_string())),
        (false, "") if out.stderr.trim().is_empty() => Ok(None),
        _ => Err(git::failed(&out)),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sync {
    Pull,
    Push,
    Fetch,
}

/// The only place Lookout contacts a remote, and only from a click.
pub fn sync(project: &Path, what: Sync) -> Result<(), String> {
    let command = match what {
        Sync::Pull => "pull",
        Sync::Push => "push",
        Sync::Fetch => "fetch",
    };
    let out = git(project, &[command]).run();
    if out.ok {
        Ok(())
    } else {
        Err(git::failed(&out))
    }
}

pub fn ago(now: i64, time: i64) -> String {
    let secs = (now - time).max(0);
    match secs {
        0..60 => "just now".to_string(),
        60..3600 => format!("{}m ago", secs / 60),
        3600..86400 => format!("{}h ago", secs / 3600),
        _ => format!("{}d ago", secs / 86400),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Top,
    Dot,
    Bottom,
}

/// A line in one row of the graph, from lane `from` to lane `to`, in the color of `color`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment {
    pub from: (usize, End),
    pub to: (usize, End),
    pub color: usize,
}

/// The hash a lane is waiting for; `None` is a free lane.
pub type Lane = Option<String>;

/// The lanes above the row (`before`) and below it (`after`); the dot sits in `col`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphRow {
    pub col: usize,
    pub before: Vec<Lane>,
    pub after: Vec<Lane>,
}

impl GraphRow {
    pub fn width(&self) -> usize {
        self.before.len().max(self.after.len()).max(self.col + 1)
    }

    /// `hash` is the row's commit (empty for the uncommitted row).
    pub fn segments(&self, hash: &str, parents: &[String]) -> Vec<Segment> {
        let mut out = Vec::new();
        for (i, lane) in self.before.iter().enumerate() {
            match lane.as_deref() {
                Some(h) if h == hash => out.push(Segment {
                    from: (i, End::Top),
                    to: (self.col, End::Dot),
                    color: i,
                }),
                Some(_) => out.push(Segment {
                    from: (i, End::Top),
                    to: (i, End::Bottom),
                    color: i,
                }),
                None => {}
            }
        }
        if self.after.get(self.col).is_some_and(Option::is_some) {
            out.push(Segment {
                from: (self.col, End::Dot),
                to: (self.col, End::Bottom),
                color: self.col,
            });
        }
        for parent in parents.iter().skip(1) {
            let lane = self.after.iter().enumerate().position(|(k, l)| {
                k != self.col && l.as_deref() == Some(parent) && self.before.get(k) != Some(l)
            });
            if let Some(k) = lane {
                out.push(Segment {
                    from: (self.col, End::Dot),
                    to: (k, End::Bottom),
                    color: k,
                });
            }
        }
        out
    }
}

fn free_lane(lanes: &mut Vec<Lane>) -> usize {
    lanes.iter().position(Option::is_none).unwrap_or_else(|| {
        lanes.push(None);
        lanes.len() - 1
    })
}

/// The demo's `lanesFor`. With `wip` (HEAD's hash), the first row is the uncommitted row, waiting for HEAD,
/// which may be further down than the commits read so far.
pub fn graph(commits: &[Commit], wip: Option<&str>) -> Vec<GraphRow> {
    let wip_row = wip.map(|head| ("", vec![head.to_string()]));
    let rows = wip_row
        .iter()
        .map(|(hash, parents)| (*hash, parents.as_slice()))
        .chain(
            commits
                .iter()
                .map(|c| (c.hash.as_str(), c.parents.as_slice())),
        );
    let mut lanes: Vec<Lane> = Vec::new();
    let mut out = Vec::new();
    for (hash, parents) in rows {
        let before = lanes.clone();
        let col = lanes
            .iter()
            .position(|l| !hash.is_empty() && l.as_deref() == Some(hash))
            .unwrap_or_else(|| free_lane(&mut lanes));
        for (i, lane) in lanes.iter_mut().enumerate() {
            if i != col && lane.as_deref() == Some(hash) {
                *lane = None;
            }
        }
        lanes[col] = parents.first().cloned();
        for parent in parents.iter().skip(1) {
            let k = free_lane(&mut lanes);
            lanes[k] = Some(parent.clone());
        }
        while lanes.last().is_some_and(Option::is_none) {
            lanes.pop();
        }
        out.push(GraphRow {
            col,
            before,
            after: lanes.clone(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn commit(hash: &str, parents: &[&str]) -> Commit {
        Commit {
            hash: hash.to_string(),
            parents: parents.iter().map(|p| p.to_string()).collect(),
            author: String::new(),
            time: 0,
            refs: Vec::new(),
            subject: String::new(),
        }
    }

    fn seg(from: (usize, End), to: (usize, End), color: usize) -> Segment {
        Segment { from, to, color }
    }

    #[test]
    fn refs_put_head_first_and_tell_kinds_apart() {
        assert_eq!(
            parse_refs(
                "refs/remotes/origin/main, HEAD -> refs/heads/main, tag: refs/tags/v1, refs/heads/feature/x, refs/remotes/origin/HEAD"
            ),
            vec![
                Ref::Head(Some("main".to_string())),
                Ref::Remote("origin/main".to_string()),
                Ref::Tag("v1".to_string()),
                Ref::Local("feature/x".to_string()),
            ]
        );
        assert_eq!(parse_refs("HEAD"), vec![Ref::Head(None)]);
        assert_eq!(parse_refs(""), vec![]);
    }

    #[test]
    fn log_output_becomes_commits() {
        let out = "aaaa\0bbbb cccc\0Ann\x001700000000\0HEAD -> refs/heads/main\0Merge dev\0\ndddd\0\0Bo\x001690000000\0\0first\0";
        let commits = parse_log(out);
        assert_eq!(commits.len(), 2);
        assert_eq!(commits[0].parents, ["bbbb", "cccc"]);
        assert_eq!(commits[0].refs, [Ref::Head(Some("main".to_string()))]);
        assert_eq!(commits[0].subject, "Merge dev");
        assert_eq!(commits[1].hash, "dddd");
        assert!(commits[1].parents.is_empty());
        assert_eq!(commits[1].time, 1690000000);
    }

    #[test]
    fn ago_reads_like_the_demo() {
        assert_eq!(ago(100, 41), "just now");
        assert_eq!(ago(1000, 0), "16m ago");
        assert_eq!(ago(7300, 0), "2h ago");
        assert_eq!(ago(3 * 86400 + 5, 0), "3d ago");
        assert_eq!(ago(0, 50), "just now");
    }

    fn segments(commits: &[Commit], wip: bool) -> Vec<Vec<Segment>> {
        let head = ("".to_string(), vec![commits[0].hash.clone()]);
        let rows = graph(commits, wip.then_some(commits[0].hash.as_str()));
        let pairs = wip
            .then_some(&head)
            .into_iter()
            .map(|(h, p)| (h.as_str(), p.as_slice()))
            .chain(
                commits
                    .iter()
                    .map(|c| (c.hash.as_str(), c.parents.as_slice())),
            );
        rows.iter()
            .zip(pairs)
            .map(|(r, (h, p))| r.segments(h, p))
            .collect()
    }

    fn lane(hash: &str) -> Lane {
        Some(hash.to_string())
    }

    #[test]
    fn a_straight_line_stays_in_lane_zero() {
        let commits = [commit("c", &["b"]), commit("b", &["a"]), commit("a", &[])];
        let rows = graph(&commits, None);
        assert!(rows.iter().all(|r| r.col == 0 && r.width() == 1));
        assert_eq!(
            (rows[1].before.clone(), rows[1].after.clone()),
            (vec![lane("b")], vec![lane("a")])
        );
        let segs = segments(&commits, false);
        assert_eq!(segs[0], [seg((0, End::Dot), (0, End::Bottom), 0)]);
        assert_eq!(
            segs[1],
            [
                seg((0, End::Top), (0, End::Dot), 0),
                seg((0, End::Dot), (0, End::Bottom), 0)
            ]
        );
        assert_eq!(segs[2], [seg((0, End::Top), (0, End::Dot), 0)]);
    }

    #[test]
    fn a_merge_splits_into_a_new_lane_and_joins_at_the_fork() {
        // m merges d (dev) into b; d and b both come from a.
        let commits = [
            commit("m", &["b", "d"]),
            commit("d", &["a"]),
            commit("b", &["a"]),
            commit("a", &[]),
        ];
        let rows = graph(&commits, None);
        assert_eq!(rows[0].after, [lane("b"), lane("d")]);
        assert_eq!((rows[1].col, rows[1].width()), (1, 2));
        assert_eq!(rows[2].col, 0);
        assert_eq!(rows[3].width(), 2);
        let segs = segments(&commits, false);
        assert_eq!(
            segs[0],
            [
                seg((0, End::Dot), (0, End::Bottom), 0),
                seg((0, End::Dot), (1, End::Bottom), 1)
            ]
        );
        assert_eq!(
            segs[3],
            [
                seg((0, End::Top), (0, End::Dot), 0),
                seg((1, End::Top), (0, End::Dot), 1)
            ]
        );
    }

    #[test]
    fn two_branch_tips_take_two_lanes() {
        let commits = [commit("x", &["a"]), commit("y", &["a"]), commit("a", &[])];
        let rows = graph(&commits, None);
        assert_eq!((rows[0].col, rows[1].col, rows[2].col), (0, 1, 0));
        assert_eq!(
            segments(&commits, false)[1],
            [
                seg((0, End::Top), (0, End::Bottom), 0),
                seg((1, End::Dot), (1, End::Bottom), 1)
            ]
        );
    }

    #[test]
    fn the_uncommitted_row_waits_for_head_in_lane_zero() {
        let commits = [commit("h", &["a"]), commit("a", &[])];
        let rows = graph(&commits, Some("h"));
        assert_eq!(rows.len(), 3);
        assert_eq!((rows[0].col, rows[0].after.clone()), (0, vec![lane("h")]));
        let segs = segments(&commits, true);
        assert_eq!(segs[0], [seg((0, End::Dot), (0, End::Bottom), 0)]);
        assert_eq!(segs[1][0], seg((0, End::Top), (0, End::Dot), 0));
        assert_eq!(graph(&commits, None).len(), 2);
    }

    #[test]
    fn the_uncommitted_row_shows_when_head_is_not_read_yet() {
        // Another branch's newer commits came first; HEAD (h) is past the loaded page.
        let commits = [commit("x", &["w"]), commit("w", &["v"])];
        let rows = graph(&commits, Some("h"));
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].after, [lane("h")]);
        assert_eq!(
            (rows[1].col, rows[2].after.clone()),
            (1, vec![lane("h"), lane("v")])
        );
    }

    #[test]
    fn a_lane_freed_by_a_merge_is_used_again() {
        let rows = graph(
            &[
                commit("m", &["b", "d"]),
                commit("d", &["a"]),
                commit("b", &["a"]),
                commit("t", &["a"]),
                commit("a", &[]),
            ],
            None,
        );
        // After d, lane 1 waits for a; t is a new tip and takes lane 2.
        assert_eq!(rows[3].col, 2);
        let rows = graph(
            &[
                commit("m", &["b", "d"]),
                commit("e", &["f"]),
                commit("d", &["b"]),
                commit("b", &["g"]),
                commit("t", &["g"]),
            ],
            None,
        );
        // b frees lane 1 (it waited for b too) while e's lane 2 stays, so t takes lane 1.
        assert_eq!(rows[3].after, [lane("g"), None, lane("f")]);
        assert_eq!(rows[4].col, 1);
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

    fn commit_file(dir: &Path, name: &str, text: &str, message: &str) {
        fs::write(dir.join(name), text).unwrap();
        run(dir, &["add", "."]);
        run(dir, &["commit", "-qm", message]);
    }

    #[test]
    fn log_unpushed_and_details_read_a_real_repo() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("mine");
        fs::create_dir(&dir).unwrap();
        run(&dir, &["init", "-q", "-b", "trunk"]);
        assert_eq!(log(&dir, PAGE).unwrap(), vec![]);
        assert_eq!(head(&dir), Ok(None));
        commit_file(&dir, "a", "1\n2\n", "first");
        run(&dir, &["switch", "-q", "-c", "dev"]);
        commit_file(&dir, "b", "x\n", "on dev");
        run(&dir, &["switch", "-q", "trunk"]);
        commit_file(&dir, "a", "1\n3\n4\n", "change a");
        run(&dir, &["merge", "-q", "--no-ff", "-m", "merge dev", "dev"]);
        run(&dir, &["branch", "feature/x", "dev"]);

        let commits = log(&dir, PAGE).unwrap();
        let subjects: Vec<&str> = commits.iter().map(|c| c.subject.as_str()).collect();
        assert_eq!(subjects[0], "merge dev");
        assert_eq!(subjects.len(), 4);
        assert_eq!(commits[0].refs, [Ref::Head(Some("trunk".to_string()))]);
        assert_eq!(commits[0].parents.len(), 2);
        assert_eq!(head(&dir), Ok(Some(commits[0].hash.clone())));
        let on_dev = commits.iter().find(|c| c.subject == "on dev").unwrap();
        assert_eq!(
            on_dev.refs,
            [
                Ref::Local("feature/x".to_string()),
                Ref::Local("dev".to_string())
            ]
        );
        assert_eq!(log(&dir, 3).unwrap().len(), 3);
        assert_eq!(unpushed(&dir, &commits[0].hash), Ok(true));

        let merge = details(&dir, &commits[0]).unwrap();
        assert_eq!(
            merge,
            vec![Change {
                path: "b".to_string(),
                status: git::Status::Added,
                added: Some(1),
                removed: Some(0),
            }]
        );
        let change_a = commits.iter().find(|c| c.subject == "change a").unwrap();
        let files = details(&dir, change_a).unwrap();
        assert_eq!(
            (files[0].status, files[0].added, files[0].removed),
            (git::Status::Modified, Some(2), Some(1))
        );
        let root_commit = commits.iter().find(|c| c.parents.is_empty()).unwrap();
        assert_eq!(
            details(&dir, root_commit).unwrap()[0].status,
            git::Status::Added
        );
        assert_eq!(first_parent(&dir, &root_commit.hash), Ok(None));
        assert_eq!(
            first_parent(&dir, &commits[0].hash),
            Ok(Some(commits[0].parents[0].clone()))
        );
    }

    #[test]
    fn sync_pulls_pushes_and_fetches_with_a_local_origin() {
        let root = tempfile::tempdir().unwrap();
        let (mine, theirs) = (root.path().join("mine"), root.path().join("theirs"));
        let origin = root.path().join("origin.git");
        run(
            root.path(),
            &["init", "-q", "--bare", "-b", "trunk", "origin.git"],
        );
        run(
            root.path(),
            &["clone", "-q", origin.to_str().unwrap(), "mine"],
        );
        commit_file(&mine, "a", "1\n", "one");
        run(&mine, &["push", "-q", "-u", "origin", "trunk"]);
        run(
            root.path(),
            &["clone", "-q", origin.to_str().unwrap(), "theirs"],
        );
        commit_file(&theirs, "b", "1\n", "two");
        run(&theirs, &["push", "-q"]);

        let branch = |dir: &Path| git::read(dir, false).unwrap().unwrap().branch;
        assert_eq!(branch(&mine).behind, 0);
        sync(&mine, Sync::Fetch).unwrap();
        assert_eq!(branch(&mine).behind, 1);
        sync(&mine, Sync::Pull).unwrap();
        assert_eq!(branch(&mine).behind, 0);
        let tip = || head(&mine).unwrap().unwrap();
        assert_eq!(unpushed(&mine, &tip()), Ok(false));

        commit_file(&mine, "c", "1\n", "three");
        assert_eq!(unpushed(&mine, &tip()), Ok(true));
        sync(&mine, Sync::Push).unwrap();
        assert_eq!(branch(&mine).ahead, 0);

        commit_file(&theirs, "d", "1\n", "four");
        let rejected = sync(&theirs, Sync::Push).unwrap_err();
        assert!(rejected.contains("rejected"), "{rejected}");
    }
}
