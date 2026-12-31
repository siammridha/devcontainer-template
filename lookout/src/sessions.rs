use std::path::Path;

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
    let mut all = vec!["env", "TERM=xterm-256color", "COLORTERM=truecolor"];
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

fn server_pattern(name: &str) -> String {
    format!("^abduco -[nA] {}( |$)", name.replace('.', r"\."))
}

const RESTART: &str = r#"pkill -f "$1"; i=0; while pgrep -f "$1" >/dev/null && [ $i -lt 50 ]; do sleep 0.1; i=$((i+1)); done; pgrep -f "$1" >/dev/null && { pkill -9 -f "$1"; sleep 0.2; }; exec abduco -n "$2" sh -c "$3""#;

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

    fn session(name: &str, exited: bool) -> Session {
        Session {
            name: name.into(),
            exited,
        }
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
    }

    #[test]
    fn rejects_bad_session_names() {
        for bad in ["", "-x", ".x", "a b", "a/b", "a;b", "a'b"] {
            assert!(start_cmd(ws(), bad, "true").is_err(), "{bad:?}");
            assert!(attach_cmd(ws(), bad, "true").is_err(), "{bad:?}");
            assert!(restart_cmd(ws(), bad, "true").is_err(), "{bad:?}");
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
