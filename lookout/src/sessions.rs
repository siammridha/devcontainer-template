use std::path::Path;

use crate::certificate;
use crate::container::Cmd;
use crate::talk::session_cmd;

pub const SHELL: &str = r#"exec "${SHELL:-/bin/sh}" -l"#;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub name: String,
    pub exited: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sessions {
    List(Vec<Session>),
    NoAbduco,
    Failed(String),
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['.', '-'])
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

pub(crate) fn exec(workspace: &Path, args: &[&str]) -> Cmd {
    let mut all = vec!["exec", "--workspace-folder"];
    let folder = workspace.to_string_lossy();
    all.push(&folder);
    all.extend_from_slice(args);
    Cmd::new("devcontainer", &all)
}

// Background exec has no TTY, so without these a session's programs think they can't draw color.
fn in_terminal(workspace: &Path, args: &[&str]) -> Cmd {
    let node = certificate::node_env();
    let mut all = vec!["env", "TERM=xterm-256color", "COLORTERM=truecolor"];
    all.extend(node.as_deref());
    all.extend_from_slice(args);
    exec(workspace, &all)
}

fn checked(name: &str) -> Result<(), String> {
    if valid_name(name) {
        Ok(())
    } else {
        Err(format!(
            "bad session name {name:?}: use letters, digits, '.', '_' or '-'"
        ))
    }
}

pub fn list_cmd(workspace: &Path) -> Cmd {
    exec(workspace, &["abduco"])
}

pub fn start_cmd(workspace: &Path, name: &str, cmd: &str) -> Result<Cmd, String> {
    checked(name)?;
    Ok(in_terminal(
        workspace,
        &["abduco", "-n", name, "sh", "-c", &session_cmd(name, cmd)],
    ))
}

pub fn attach_cmd(workspace: &Path, name: &str, cmd: &str) -> Result<Cmd, String> {
    checked(name)?;
    Ok(in_terminal(
        workspace,
        &["abduco", "-A", name, "sh", "-c", &session_cmd(name, cmd)],
    ))
}

// Only reads the session files: abduco connects to each one, which changes the files and would start this again.
// The watch must end with its input, because killing devcontainer leaves it running in the container.
const WATCH: &str = r#"
command -v abduco >/dev/null && command -v inotifyd >/dev/null || exit
dir=$HOME/.abduco
mkdir -p -m 700 "$dir" && cd "$dir" || exit
list() { ls -ld -- *"@$(uname -n)" 2>/dev/null; echo; }
exec 3<&0
sh -c 'echo $$; exec inotifyd - .:nde' | {
	read -r pid
	{ cat <&3; kill "$pid"; } >/dev/null 2>&1 &
	list
	while read -r _; do list; done
}"#;

/// Prints the session files when it starts and each time one changes; `Listing` reads them.
pub fn watch_cmd(workspace: &Path) -> Cmd {
    exec(workspace, &["sh", "-c", WATCH])
}

/// Collects the lines of `watch_cmd` and hands out each full list.
#[derive(Default)]
pub struct Listing(Vec<Session>);

impl Listing {
    pub fn add(&mut self, line: &str) -> Option<Vec<Session>> {
        let line = line.trim();
        if line.is_empty() {
            return Some(std::mem::take(&mut self.0));
        }
        let (file, _) = line.rsplit_once('@')?;
        let name = file.rsplit(' ').next()?;
        if line.starts_with('s') && valid_name(name) {
            self.0.push(Session {
                name: name.to_string(),
                // abduco marks an ended session by making its file executable for the group.
                exited: line.as_bytes().get(6) == Some(&b'x'),
            });
        }
        None
    }
}

/// Sessions already shown keep their places; new ones come last.
pub fn keep_order(mut new: Vec<Session>, shown: &[Session]) -> Vec<Session> {
    new.sort_by_key(|s| {
        shown
            .iter()
            .position(|old| old.name == s.name)
            .unwrap_or(shown.len())
    });
    new
}

fn server_pattern(name: &str) -> String {
    format!("^abduco -[nA] {}( |$)", name.replace('.', r"\."))
}

macro_rules! stop {
    () => {
        r#"pkill -f "$1"; i=0; while pgrep -f "$1" >/dev/null && [ $i -lt 50 ]; do sleep 0.1; i=$((i+1)); done; pgrep -f "$1" >/dev/null && { pkill -9 -f "$1"; sleep 0.2; }; "#
    };
}
const STOP: &str = concat!(stop!(), r#"! pgrep -f "$1" >/dev/null"#);
const RESTART: &str = concat!(stop!(), r#"exec abduco -n "$2" sh -c "$3""#);

pub fn stop_cmd(workspace: &Path, name: &str) -> Result<Cmd, String> {
    checked(name)?;
    let pattern = server_pattern(name);
    Ok(exec(workspace, &["sh", "-c", STOP, "sh", &pattern]))
}

// An exited session's server keeps its name until it is stopped, so a new one can't start before then.
pub fn restart_cmd(workspace: &Path, name: &str, cmd: &str) -> Result<Cmd, String> {
    checked(name)?;
    let pattern = server_pattern(name);
    Ok(in_terminal(
        workspace,
        &[
            "sh",
            "-c",
            RESTART,
            "sh",
            &pattern,
            name,
            &session_cmd(name, cmd),
        ],
    ))
}

pub fn parse_list(ok: bool, stdout: &str, stderr: &str) -> Sessions {
    if !ok
        && stderr.contains("abduco")
        && (stderr.contains("not found") || stderr.contains("No such file"))
    {
        return Sessions::NoAbduco;
    }
    if !ok && stdout.trim().is_empty() {
        return Sessions::Failed(stderr.trim().to_string());
    }
    // Each line is "<status> <date>\t<name>"; the date has a tab in it too.
    let list = stdout
        .lines()
        .filter_map(|line| {
            let (_, name) = line.rsplit_once('\t')?;
            let name = name.trim();
            valid_name(name).then(|| Session {
                name: name.to_string(),
                exited: line.starts_with('+'),
            })
        })
        .collect();
    Sessions::List(list)
}

pub fn next_shell_name(sessions: &[Session], taken: impl Fn(&str) -> bool) -> String {
    (1..)
        .map(|n| format!("shell-{n}"))
        .find(|name| sessions.iter().all(|s| &s.name != name) && !taken(name))
        .expect("there is always a free number")
}

pub fn shell_in(rel: &str) -> String {
    if rel.is_empty() {
        return SHELL.to_string();
    }
    format!("cd -- '{}' && {SHELL}", rel.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ws() -> &'static Path {
        Path::new("/p/my app")
    }

    fn argv(cmd: &Cmd) -> Vec<&str> {
        std::iter::once(cmd.program.as_str())
            .chain(cmd.args.iter().map(String::as_str))
            .collect()
    }

    #[test]
    fn terminals_and_tasks_tell_node_about_the_certificate() {
        certificate::set(Some("/p/proxy.crt".into()));
        let node = "NODE_EXTRA_CA_CERTS=/usr/local/share/ca-certificates/lookout-proxy.crt";
        for cmd in [
            start_cmd(ws(), "a", "true"),
            attach_cmd(ws(), "a", "sh"),
            restart_cmd(ws(), "a", "true"),
        ] {
            let cmd = cmd.unwrap();
            let args = argv(&cmd);
            assert_eq!(args[4], "env");
            assert!(args[5..8].contains(&node), "{args:?}");
        }
    }

    fn session(name: &str, exited: bool) -> Session {
        Session {
            name: name.into(),
            exited,
        }
    }

    #[test]
    fn a_listing_ends_at_an_empty_line() {
        let mut listing = Listing::default();
        for line in [
            "srwx------ 1 dev dev 0 Dec 31 00:03 claude@62de40ef81ec\n",
            "srw---x--- 1 dev dev 0 Dec 31 00:44 shell-1@62de40ef81ec\n",
            "-rw---x--- 1 dev dev 0 Dec 31 00:44 notes@62de40ef81ec\n",
        ] {
            assert_eq!(listing.add(line), None);
        }
        let list = vec![session("claude", false), session("shell-1", true)];
        assert_eq!(listing.add("\n"), Some(list));
        assert_eq!(listing.add("\n"), Some(Vec::new()));
    }

    #[test]
    fn shown_sessions_keep_their_places() {
        let [a, b, c] = ["a", "b", "c"].map(|name| session(name, false));
        let ended = session("b", true);
        assert_eq!(
            keep_order(vec![a.clone(), c.clone(), ended.clone()], &[b, a.clone()]),
            [ended, a, c]
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_watch_follows_the_session_files_until_it_is_dropped() {
        use std::fs::{Permissions, create_dir, remove_file, set_permissions};
        use std::os::unix::{fs::PermissionsExt, net::UnixListener};
        use std::sync::mpsc::channel;
        use std::time::Duration;

        let wait = Duration::from_secs(10);
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(".abduco");
        create_dir(&dir).unwrap();
        let host = Cmd::new("uname", &["-n"]).run().stdout;
        let file = dir.join(format!("shell-1@{}", host.trim()));
        let env = format!("HOME={}", home.path().display());
        let (send_list, lists) = channel();
        let (send_end, ended) = channel();
        let mut listing = Listing::default();
        let follow = Cmd::new("env", &[&env, "sh", "-c", WATCH])
            .follow(
                move |line| {
                    if let Some(list) = listing.add(line) {
                        let _ = send_list.send(list);
                    }
                },
                move || {
                    let _ = send_end.send(());
                },
            )
            .unwrap();
        let until = |want: &[Session]| while lists.recv_timeout(wait).unwrap() != want {};
        until(&[]);
        // The first list can come just before the watch starts, so the file is made again until it is seen.
        let socket = loop {
            let socket = UnixListener::bind(&file).unwrap();
            if lists.recv_timeout(Duration::from_millis(500)).is_ok() {
                break socket;
            }
            remove_file(&file).unwrap();
        };
        set_permissions(&file, Permissions::from_mode(0o610)).unwrap();
        until(&[session("shell-1", true)]);
        drop(socket);
        remove_file(&file).unwrap();
        until(&[]);
        drop(follow);
        ended.recv_timeout(wait).unwrap();
    }

    #[test]
    fn every_command_runs_through_devcontainer_exec() {
        assert_eq!(
            argv(&list_cmd(ws())),
            [
                "devcontainer",
                "exec",
                "--workspace-folder",
                "/p/my app",
                "abduco"
            ]
        );
        assert_eq!(
            argv(&start_cmd(ws(), "ticker", "date; sleep 5").unwrap())[4..],
            [
                "env",
                "TERM=xterm-256color",
                "COLORTERM=truecolor",
                "abduco",
                "-n",
                "ticker",
                "sh",
                "-c",
                "date; sleep 5"
            ]
        );
        assert_eq!(
            argv(&attach_cmd(ws(), "claude", "claude").unwrap())[4..],
            [
                "env",
                "TERM=xterm-256color",
                "COLORTERM=truecolor",
                "abduco",
                "-A",
                "claude",
                "sh",
                "-c",
                &session_cmd("claude", "claude")
            ]
        );
        assert_eq!(
            argv(&restart_cmd(ws(), "check", "echo checked").unwrap())[4..],
            [
                "env",
                "TERM=xterm-256color",
                "COLORTERM=truecolor",
                "sh",
                "-c",
                RESTART,
                "sh",
                "^abduco -[nA] check( |$)",
                "check",
                "echo checked"
            ]
        );
        assert_eq!(
            argv(&stop_cmd(ws(), "check").unwrap())[4..],
            ["sh", "-c", STOP, "sh", "^abduco -[nA] check( |$)"]
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn stopping_a_session_ends_its_program() {
        use std::io::Read;
        use std::os::unix::net::UnixListener;
        use std::time::Duration;

        let home = tempfile::tempdir().unwrap();
        let env = format!("HOME={}", home.path().display());
        let name = format!("stop-test-{}", std::process::id());
        let path = home.path().join("alive");
        let alive = UnixListener::bind(&path).unwrap();
        let cmd = format!("exec nc local:{}", path.display());
        let started = Cmd::new("env", &[&env, "abduco", "-n", &name, "sh", "-c", &cmd]).run();
        assert!(started.ok, "{}", started.stderr);
        let (mut program, _) = alive.accept().unwrap();
        let stopped = Cmd::new("sh", &["-c", STOP, "sh", &server_pattern(&name)]).run();
        assert!(stopped.ok, "{}", stopped.stderr);
        program
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        assert_eq!(program.read(&mut [0]).unwrap(), 0);
    }

    #[test]
    fn rejects_bad_session_names() {
        for bad in ["", "-x", ".x", "a b", "a/b", "a;b", "a'b"] {
            assert!(start_cmd(ws(), bad, "true").is_err(), "{bad:?}");
            assert!(attach_cmd(ws(), bad, "true").is_err(), "{bad:?}");
            assert!(restart_cmd(ws(), bad, "true").is_err(), "{bad:?}");
            assert!(stop_cmd(ws(), bad).is_err(), "{bad:?}");
        }
        assert!(valid_name("task.server-2_b"));
    }

    #[test]
    fn parses_running_attached_and_exited_sessions() {
        let out = "Active sessions (on host 3f2a1b9c8d7e)\n  Sat\t 2026-12-06 10:00:00\tticker\n* Sat\t 2026-12-06 10:01:00\tclaude\n+ Sat\t 2026-12-06 10:02:00\tcheck\n";
        assert_eq!(
            parse_list(true, out, ""),
            Sessions::List(vec![
                session("ticker", false),
                session("claude", false),
                session("check", true),
            ])
        );
    }

    #[test]
    fn no_sessions_is_an_empty_list_even_when_abduco_exits_with_an_error() {
        let out = "Active sessions (on host 3f2a1b9c8d7e)\n";
        assert_eq!(parse_list(false, out, ""), Sessions::List(vec![]));
        assert_eq!(parse_list(true, "", ""), Sessions::List(vec![]));
    }

    #[test]
    fn reports_a_missing_abduco() {
        let err = "OCI runtime exec failed: exec: \"abduco\": executable file not found in $PATH";
        assert_eq!(parse_list(false, "", err), Sessions::NoAbduco);
    }

    #[test]
    fn reports_other_failures() {
        assert_eq!(
            parse_list(false, "", "Dev container not found.\n"),
            Sessions::Failed("Dev container not found.".into())
        );
        assert_eq!(
            parse_list(false, "", "could not connect\n"),
            Sessions::Failed("could not connect".into())
        );
    }

    #[test]
    fn new_shells_take_the_first_free_number() {
        assert_eq!(next_shell_name(&[], |_| false), "shell-1");
        let listed = [session("shell-1", false), session("shell-3", true)];
        assert_eq!(next_shell_name(&listed, |_| false), "shell-2");
        assert_eq!(next_shell_name(&listed, |n| n == "shell-2"), "shell-4");
    }

    #[test]
    fn shell_in_quotes_odd_names() {
        assert_eq!(
            shell_in("a b/it's"),
            r#"cd -- 'a b/it'\''s' && exec "${SHELL:-/bin/sh}" -l"#
        );
        assert_eq!(shell_in(""), SHELL);
    }
}
