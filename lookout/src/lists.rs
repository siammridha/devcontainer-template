use crate::sessions::{SHELL, Session, Sessions};
use crate::tasks::{Task, symbol};

pub const NO_ABDUCO: (&str, &str) = (
    "abduco is not in the container",
    "Lookout runs sessions in abduco. Add it to the Dockerfile: RUN apk add abduco (Alpine) or RUN apt-get install -y abduco (Debian, Ubuntu).",
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tag {
    Open,
    Detached,
    Running,
    Exited,
    Stopped,
}

impl Tag {
    pub fn text(self) -> &'static str {
        match self {
            Tag::Open => "open",
            Tag::Detached => "detached",
            Tag::Running => "running",
            Tag::Exited => "exited",
            Tag::Stopped => "stopped",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Primary {
    Open,
    Show,
    Start { enabled: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub symbol: &'static str,
    pub tag: Tag,
    pub cmd: String,
    pub primary: Primary,
    pub stop: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    Rows(Vec<Row>),
    Empty(String, String),
}

fn empty(title: &str, detail: &str) -> Body {
    Body::Empty(title.to_string(), detail.to_string())
}

fn task<'a>(name: &str, tasks: &'a [Task]) -> Option<&'a Task> {
    tasks.iter().find(|t| t.name == name)
}

pub fn open_command<'a>(name: &str, tasks: &'a [Task]) -> &'a str {
    task(name, tasks).map_or(SHELL, |t| t.cmd.as_str())
}

pub fn shown_command<'a>(name: &str, tasks: &'a [Task]) -> &'a str {
    task(name, tasks).map_or("$SHELL -l", |t| t.cmd.as_str())
}

pub fn claude_running(sessions: Option<&Sessions>, tasks: &[Task]) -> bool {
    let Some(Sessions::List(list)) = sessions else {
        return false;
    };
    list.iter().any(|s| !s.exited && is_claude(&s.name, tasks))
}

pub fn is_claude(name: &str, tasks: &[Task]) -> bool {
    name == "claude" || shown_command(name, tasks).split_whitespace().next() == Some("claude")
}

fn session_symbol(name: &str, tasks: &[Task]) -> &'static str {
    match task(name, tasks) {
        Some(t) => symbol(&t.icon),
        None if name == "claude" => "sparkles",
        None => "terminal",
    }
}

pub fn sessions_body(
    running: bool,
    sessions: Option<&Sessions>,
    tasks: &[Task],
    open: impl Fn(&str) -> bool,
) -> Body {
    if !running {
        return empty("Container stopped", "Start it to run sessions.");
    }
    let list = match sessions {
        None => return empty("Reading sessions…", ""),
        Some(Sessions::NoAbduco) => return empty(NO_ABDUCO.0, NO_ABDUCO.1),
        Some(Sessions::Failed(e)) => return empty("Could not read the sessions", e),
        Some(Sessions::List(list)) if list.is_empty() => {
            return empty("No sessions", "Start a task or open a new terminal.");
        }
        Some(Sessions::List(list)) => list,
    };
    let rows = list
        .iter()
        .map(|s| {
            let is_open = open(&s.name);
            Row {
                name: s.name.clone(),
                symbol: session_symbol(&s.name, tasks),
                tag: if s.exited {
                    Tag::Exited
                } else if is_open {
                    Tag::Open
                } else {
                    Tag::Detached
                },
                cmd: shown_command(&s.name, tasks).to_string(),
                primary: if is_open {
                    Primary::Show
                } else {
                    Primary::Open
                },
                stop: true,
            }
        })
        .collect();
    Body::Rows(rows)
}

pub fn tasks_body(
    running: bool,
    sessions: Option<&Sessions>,
    tasks: &Result<Vec<Task>, String>,
) -> Body {
    let tasks = match tasks {
        Err(e) => return empty("Could not read tasks.toml", e),
        Ok(tasks) if tasks.is_empty() => {
            return empty("No tasks", "Add some to .devcontainer/tasks.toml.");
        }
        Ok(tasks) => tasks,
    };
    let live: &[Session] = match sessions {
        Some(Sessions::NoAbduco) if running => return empty(NO_ABDUCO.0, NO_ABDUCO.1),
        Some(Sessions::Failed(e)) if running => {
            return empty("Could not read the sessions", e);
        }
        Some(Sessions::List(list)) if running => list,
        _ => &[],
    };
    let rows = tasks
        .iter()
        .map(|t| {
            let session = live.iter().find(|s| s.name == t.name);
            Row {
                name: t.name.clone(),
                symbol: symbol(&t.icon),
                tag: match session {
                    Some(s) if s.exited => Tag::Exited,
                    Some(_) => Tag::Running,
                    None => Tag::Stopped,
                },
                cmd: t.cmd.clone(),
                primary: match session {
                    Some(s) if !s.exited => Primary::Open,
                    _ => Primary::Start { enabled: running },
                },
                stop: false,
            }
        })
        .collect();
    Body::Rows(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(name: &str, cmd: &str, icon: &str) -> Task {
        Task {
            name: name.into(),
            cmd: cmd.into(),
            icon: icon.into(),
        }
    }

    fn tasks() -> Vec<Task> {
        vec![
            task("claude", "claude", "sparkle"),
            task("server", "python3 -m http.server 8080", "server"),
            task("check", "echo checked", "check"),
        ]
    }

    fn live(list: &[(&str, bool)]) -> Sessions {
        Sessions::List(
            list.iter()
                .map(|&(name, exited)| Session {
                    name: name.into(),
                    exited,
                })
                .collect(),
        )
    }

    fn rows(body: Body) -> Vec<Row> {
        match body {
            Body::Rows(rows) => rows,
            Body::Empty(title, _) => panic!("expected rows, got empty state {title:?}"),
        }
    }

    fn title(body: Body) -> String {
        match body {
            Body::Empty(title, _) => title,
            Body::Rows(_) => panic!("expected an empty state"),
        }
    }

    #[test]
    fn sessions_show_open_detached_and_exited() {
        let sessions = live(&[("claude", false), ("shell-1", false), ("check", true)]);
        let rows = rows(sessions_body(true, Some(&sessions), &tasks(), |n| {
            n == "claude"
        }));
        assert_eq!(rows[0].tag, Tag::Open);
        assert_eq!(rows[0].primary, Primary::Show);
        assert_eq!(rows[0].symbol, "sparkles");
        assert_eq!(rows[0].cmd, "claude");
        assert_eq!(rows[1].tag, Tag::Detached);
        assert_eq!(rows[1].primary, Primary::Open);
        assert_eq!(rows[1].symbol, "terminal");
        assert_eq!(rows[1].cmd, "$SHELL -l");
        assert_eq!(rows[2].tag, Tag::Exited);
        assert!(rows.iter().all(|r| r.stop));
    }

    #[test]
    fn sessions_empty_states() {
        let none = |_: &str| false;
        assert_eq!(
            title(sessions_body(
                false,
                Some(&live(&[("a", false)])),
                &[],
                none
            )),
            "Container stopped"
        );
        assert_eq!(
            title(sessions_body(true, None, &[], none)),
            "Reading sessions…"
        );
        assert_eq!(
            title(sessions_body(true, Some(&live(&[])), &[], none)),
            "No sessions"
        );
        assert_eq!(
            title(sessions_body(true, Some(&Sessions::NoAbduco), &[], none)),
            NO_ABDUCO.0
        );
        assert_eq!(
            sessions_body(true, Some(&Sessions::Failed("boom".into())), &[], none),
            Body::Empty("Could not read the sessions".into(), "boom".into())
        );
    }

    #[test]
    fn tasks_show_running_exited_and_stopped() {
        let sessions = live(&[("server", false), ("check", true)]);
        let rows = rows(tasks_body(true, Some(&sessions), &Ok(tasks())));
        assert_eq!(rows[0].tag, Tag::Stopped);
        assert_eq!(rows[0].primary, Primary::Start { enabled: true });
        assert_eq!(rows[1].tag, Tag::Running);
        assert_eq!(rows[1].primary, Primary::Open);
        assert_eq!(rows[1].cmd, "python3 -m http.server 8080");
        assert_eq!(rows[2].tag, Tag::Exited);
        assert_eq!(rows[2].primary, Primary::Start { enabled: true });
        assert!(rows.iter().all(|r| !r.stop));
    }

    #[test]
    fn tasks_cannot_start_while_the_container_is_stopped() {
        let sessions = live(&[("server", false)]);
        let rows = rows(tasks_body(false, Some(&sessions), &Ok(tasks())));
        assert!(rows.iter().all(|r| r.tag == Tag::Stopped));
        assert!(
            rows.iter()
                .all(|r| r.primary == Primary::Start { enabled: false })
        );
    }

    #[test]
    fn tasks_empty_states() {
        assert_eq!(title(tasks_body(true, None, &Ok(vec![]))), "No tasks");
        assert_eq!(
            tasks_body(true, None, &Err("bad file".into())),
            Body::Empty("Could not read tasks.toml".into(), "bad file".into())
        );
        assert_eq!(
            title(tasks_body(true, Some(&Sessions::NoAbduco), &Ok(tasks()))),
            NO_ABDUCO.0
        );
        assert_eq!(
            title(tasks_body(
                true,
                Some(&Sessions::Failed("boom".into())),
                &Ok(tasks())
            )),
            "Could not read the sessions"
        );
    }

    #[test]
    fn claude_runs_in_a_live_session_named_claude_or_started_by_a_claude_task() {
        assert!(claude_running(Some(&live(&[("claude", false)])), &[]));
        assert!(!claude_running(Some(&live(&[("claude", true)])), &[]));
        assert!(!claude_running(Some(&live(&[("shell-1", false)])), &[]));
        let ai = [task("ai", "claude --resume", "sparkle")];
        assert!(claude_running(Some(&live(&[("ai", false)])), &ai));
        assert!(!claude_running(Some(&Sessions::NoAbduco), &ai));
        assert!(!claude_running(None, &ai));
    }

    #[test]
    fn a_claude_session_without_a_task_gets_the_sparkle_icon() {
        let sessions = live(&[("claude", false)]);
        let rows = rows(sessions_body(true, Some(&sessions), &[], |_| false));
        assert_eq!(rows[0].symbol, "sparkles");
        assert_eq!(session_symbol("claude", &[]), "sparkles");
        assert_eq!(session_symbol("shell-1", &[]), "terminal");
        assert_eq!(session_symbol("server", &tasks()), "server.rack");
    }

    #[test]
    fn the_shown_command_is_the_tasks_or_the_shell() {
        assert_eq!(shown_command("check", &tasks()), "echo checked");
        assert_eq!(shown_command("shell-1", &tasks()), "$SHELL -l");
    }

    #[test]
    fn opening_runs_the_tasks_command_or_a_shell() {
        assert_eq!(
            open_command("server", &tasks()),
            "python3 -m http.server 8080"
        );
        assert_eq!(open_command("shell-1", &tasks()), SHELL);
    }
}
