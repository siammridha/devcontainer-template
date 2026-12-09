use std::path::Path;

use crate::config::AppPort;
use crate::container::{Container, own_container, owner};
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
pub struct PortRow {
    pub host: u16,
    pub container: u16,
    pub remapped: bool,
    pub listening: bool,
    pub line: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    Rows(Vec<Row>),
    Ports(Vec<PortRow>),
    Empty(String, String),
}

pub struct Ports {
    pub app: Result<Vec<AppPort>, String>,
    pub containers: Vec<Container>,
    pub listening: Vec<u16>,
    /// Host ports another app holds; `None` when they weren't tested this time.
    pub busy: Option<Vec<u16>>,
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

pub fn ports_body(ports: Option<&Ports>, workspace: &Path) -> Body {
    let Some(ports) = ports else {
        return empty("Reading ports…", "");
    };
    let app = match &ports.app {
        Err(e) => return empty("Could not read devcontainer.json", e),
        Ok(app) if app.is_empty() => return empty("No ports", "Add appPort to devcontainer.json."),
        Ok(app) => app,
    };
    let ours = own_container(&ports.containers, workspace);
    let running = ours.is_some_and(Container::live);
    let bound = ours.map(|c| c.ports.as_slice()).unwrap_or_default();
    let mut spare: Vec<(u16, u16)> = bound
        .iter()
        .filter(|&&(h, c)| !app.iter().any(|p| p.host == h && p.container == c))
        .copied()
        .collect();
    let rows = app
        .iter()
        .map(|port| {
            let host = if bound.contains(&(port.host, port.container)) {
                port.host
            } else {
                spare
                    .iter()
                    .position(|&(_, inside)| inside == port.container)
                    .map_or(port.host, |i| spare.remove(i).0)
            };
            let remapped = host != port.host;
            let by = owner(&ports.containers, workspace, port.host).or_else(|| {
                ports
                    .busy
                    .as_ref()
                    .is_some_and(|b| b.contains(&port.host))
                    .then(|| "another app".to_string())
            });
            let line = match by {
                Some(by) if remapped => format!("{} is taken by {by}", port.host),
                None if remapped => format!("{} is free now · Rebuild to use it", port.host),
                _ => format!("appPort {}", port.text),
            };
            PortRow {
                host,
                container: port.container,
                remapped,
                listening: running && ports.listening.contains(&port.container),
                line,
            }
        })
        .collect();
    Body::Ports(rows)
}

pub fn port_counts(body: &Body) -> Option<(usize, usize)> {
    match body {
        Body::Ports(rows) => Some((rows.iter().filter(|r| r.listening).count(), rows.len())),
        _ => None,
    }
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
            Body::Ports(_) => panic!("expected rows, got ports"),
        }
    }

    fn title(body: Body) -> String {
        match body {
            Body::Empty(title, _) => title,
            Body::Rows(_) | Body::Ports(_) => panic!("expected an empty state"),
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

    fn ports(app: Result<Vec<AppPort>, String>, docker: &str, listening: &[u16]) -> Body {
        ports_busy(app, docker, listening, &[])
    }

    fn ports_busy(
        app: Result<Vec<AppPort>, String>,
        docker: &str,
        listening: &[u16],
        busy: &[u16],
    ) -> Body {
        let data = Ports {
            app,
            containers: crate::container::parse_containers(docker),
            listening: listening.to_vec(),
            busy: Some(busy.to_vec()),
        };
        ports_body(Some(&data), Path::new("/p/app"))
    }

    fn app_port(host: u16, container: u16) -> AppPort {
        AppPort {
            host,
            container,
            text: format!("{host}:{container}"),
        }
    }

    fn port_row(host: u16, container: u16, remapped: bool, listening: bool, line: &str) -> PortRow {
        PortRow {
            host,
            container,
            remapped,
            listening,
            line: line.into(),
        }
    }

    #[test]
    fn ports_empty_states() {
        assert_eq!(
            ports_body(None, Path::new("/p/app")),
            empty("Reading ports…", "")
        );
        assert_eq!(
            ports(Ok(vec![]), "", &[]),
            empty("No ports", "Add appPort to devcontainer.json.")
        );
        assert_eq!(
            ports(Err("bad".into()), "", &[]),
            empty("Could not read devcontainer.json", "bad")
        );
    }

    #[test]
    fn a_stopped_container_shows_its_app_ports_not_listening() {
        let body = ports(
            Ok(vec![app_port(18080, 8080)]),
            "a\texited\t/p/app\t\n",
            &[8080],
        );
        assert_eq!(
            body,
            Body::Ports(vec![port_row(
                18080,
                8080,
                false,
                false,
                "appPort 18080:8080"
            )])
        );
        assert_eq!(port_counts(&body), Some((0, 1)));
    }

    #[test]
    fn a_running_container_shows_listening_ports() {
        let body = ports(
            Ok(vec![app_port(18080, 8080), app_port(3000, 3000)]),
            "a\trunning\t/p/app\t0.0.0.0:18080->8080/tcp, 0.0.0.0:3000->3000/tcp\n",
            &[8080, 22],
        );
        assert_eq!(
            body,
            Body::Ports(vec![
                port_row(18080, 8080, false, true, "appPort 18080:8080"),
                port_row(3000, 3000, false, false, "appPort 3000:3000"),
            ])
        );
        assert_eq!(port_counts(&body), Some((1, 2)));
    }

    #[test]
    fn a_remapped_port_names_who_has_the_wanted_one() {
        let docker = "a\trunning\t/p/app\t0.0.0.0:18081->8080/tcp\n\
                      b\trunning\t/p/fixture\t0.0.0.0:18080->8080/tcp\n";
        assert_eq!(
            ports(Ok(vec![app_port(18080, 8080)]), docker, &[]),
            Body::Ports(vec![port_row(
                18081,
                8080,
                true,
                false,
                "18080 is taken by fixture"
            )])
        );
        let alone = "a\trunning\t/p/app\t0.0.0.0:18081->8080/tcp\n";
        assert_eq!(
            ports_busy(Ok(vec![app_port(18080, 8080)]), alone, &[], &[18080]),
            Body::Ports(vec![port_row(
                18081,
                8080,
                true,
                false,
                "18080 is taken by another app"
            )])
        );
    }

    #[test]
    fn a_free_wanted_port_asks_for_a_rebuild() {
        let docker = "a\trunning\t/p/app\t0.0.0.0:18081->8080/tcp\n";
        assert_eq!(
            ports(Ok(vec![app_port(18080, 8080)]), docker, &[]),
            Body::Ports(vec![port_row(
                18081,
                8080,
                true,
                false,
                "18080 is free now · Rebuild to use it"
            )])
        );
    }

    #[test]
    fn ports_not_probed_this_time_count_as_free() {
        let data = Ports {
            app: Ok(vec![app_port(18080, 8080)]),
            containers: Vec::new(),
            listening: Vec::new(),
            busy: None,
        };
        assert_eq!(
            ports_body(Some(&data), Path::new("/p/app")),
            Body::Ports(vec![port_row(
                18080,
                8080,
                false,
                false,
                "appPort 18080:8080"
            )])
        );
    }

    #[test]
    fn a_stopped_remapped_container_shows_its_real_port() {
        let docker = "a\texited\t/p/app\t18081->8080/tcp,\n";
        assert_eq!(
            ports_busy(Ok(vec![app_port(18080, 8080)]), docker, &[8080], &[18080]),
            Body::Ports(vec![port_row(
                18081,
                8080,
                true,
                false,
                "18080 is taken by another app"
            )])
        );
    }

    #[test]
    fn two_app_ports_to_one_container_port_keep_their_own_hosts() {
        let docker = "a\trunning\t/p/app\t0.0.0.0:3001->80/tcp, 0.0.0.0:3000->80/tcp\n";
        assert_eq!(
            ports(
                Ok(vec![app_port(3000, 80), app_port(3001, 80)]),
                docker,
                &[]
            ),
            Body::Ports(vec![
                port_row(3000, 80, false, false, "appPort 3000:80"),
                port_row(3001, 80, false, false, "appPort 3001:80"),
            ])
        );
    }

    #[test]
    fn only_port_bodies_have_counts() {
        assert_eq!(port_counts(&empty("No ports", "")), None);
    }
}
