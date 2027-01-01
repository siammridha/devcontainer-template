use std::path::Path;

use crate::config::AppPort;
use crate::container::{Container, own_container, owner};
use crate::sessions::{SHELL, Session, Sessions};
use crate::tasks::{Task, symbol};

pub const NO_ABDUCO: (&str, &str) = (
    "The container is missing a tool Lookout needs",
    "Add this line to the Dockerfile: RUN apk add abduco (Alpine) or RUN apt-get install -y abduco (Debian, Ubuntu).",
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Stopped,
    Attached,
    Detached,
    Exited,
}

impl State {
    pub fn text(self) -> &'static str {
        match self {
            State::Stopped => "stopped",
            State::Attached => "attached",
            State::Detached => "detached",
            State::Exited => "exited",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Primary {
    Open,
    Show,
    Start,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub task: bool,
    pub symbol: String,
    pub state: State,
    pub cmd: String,
    pub primary: Primary,
    pub host: bool,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortRow {
    pub host: u16,
    pub container: u16,
    pub remapped: bool,
    pub listening: bool,
    pub line: String,
}

/// The task rows, or the empty state shown in their place.
pub type TaskRows = Result<Vec<Row>, (String, String)>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    Terminal { tasks: TaskRows, others: Vec<Row> },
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

pub fn is_claude(name: &str, tasks: &[Task]) -> bool {
    name == "claude" || shown_command(name, tasks).split_whitespace().next() == Some("claude")
}

fn session_symbol<'a>(name: &str, tasks: &'a [Task]) -> &'a str {
    match task(name, tasks) {
        Some(t) => symbol(&t.icon),
        None if name == "claude" => "sparkles",
        None => "terminal",
    }
}

fn running_state(open: bool) -> State {
    if open {
        State::Attached
    } else {
        State::Detached
    }
}

pub fn terminal_body(
    running: bool,
    sessions: Option<&Sessions>,
    tasks: &Result<Vec<Task>, String>,
    open: impl Fn(&str) -> bool,
) -> Body {
    let list: &[Session] = match sessions {
        _ if !running => &[],
        None => return empty("Loading…", ""),
        Some(Sessions::NoAbduco) => return empty(NO_ABDUCO.0, NO_ABDUCO.1),
        Some(Sessions::Failed(e)) => return empty("Could not read the terminals", e),
        Some(Sessions::List(list)) => list,
    };
    let known = tasks.as_deref().unwrap_or_default();
    let task_rows = match tasks {
        Err(e) => Err(("Could not read tasks.toml".to_string(), e.clone())),
        Ok(tasks) if tasks.is_empty() => Err((
            "No tasks".to_string(),
            "Add some to tasks.toml.".to_string(),
        )),
        Ok(tasks) => Ok(tasks
            .iter()
            .map(|t| {
                let session = list.iter().find(|s| s.name == t.name).filter(|_| !t.host);
                let is_open = open(&t.name);
                let state = match session {
                    None => State::Stopped,
                    Some(s) if s.exited => State::Exited,
                    Some(_) => running_state(is_open),
                };
                let primary = match state {
                    State::Stopped | State::Exited => Primary::Start,
                    _ if is_open => Primary::Show,
                    _ => Primary::Open,
                };
                Row {
                    name: t.name.clone(),
                    task: true,
                    symbol: symbol(&t.icon).to_string(),
                    state,
                    cmd: t.cmd.clone(),
                    primary,
                    host: t.host,
                    enabled: running || t.host,
                }
            })
            .collect()),
    };
    let others = list
        .iter()
        .filter(|s| task(&s.name, known).is_none())
        .map(|s| {
            let is_open = open(&s.name);
            Row {
                name: s.name.clone(),
                task: false,
                symbol: session_symbol(&s.name, known).to_string(),
                state: if s.exited {
                    State::Exited
                } else {
                    running_state(is_open)
                },
                cmd: shown_command(&s.name, known).to_string(),
                primary: if is_open {
                    Primary::Show
                } else {
                    Primary::Open
                },
                host: false,
                enabled: true,
            }
        })
        .collect();
    Body::Terminal {
        tasks: task_rows,
        others,
    }
}

/// `live` has the servers Lookout opened a port for by itself.
pub fn ports_body(ports: Option<&Ports>, live: Vec<PortRow>, workspace: &Path) -> Body {
    let app = ports.map(|p| p.app.as_deref());
    let (Some(ports), Some(Ok(app))) = (ports, app) else {
        return match app {
            _ if !live.is_empty() => Body::Ports(live),
            Some(Err(e)) => empty("Could not read devcontainer.json", e),
            _ => empty("Reading ports…", ""),
        };
    };
    if app.is_empty() && live.is_empty() {
        return empty(
            "No ports",
            "Start a server in the container to see its port here.",
        );
    }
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
        .filter(|port| live.iter().all(|l| l.container != port.container))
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
        .collect::<Vec<_>>();
    Body::Ports(rows.into_iter().chain(live).collect())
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
            host: false,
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
                .map(|&(name, exited)| crate::sessions::Session {
                    name: name.into(),
                    exited,
                })
                .collect(),
        )
    }

    fn title(body: Body) -> String {
        match body {
            Body::Empty(title, _) => title,
            Body::Terminal { .. } | Body::Ports(_) => panic!("expected an empty state"),
        }
    }

    fn terminal(
        sessions: &Sessions,
        tasks: &Result<Vec<Task>, String>,
        open: &[&str],
    ) -> (TaskRows, Vec<Row>) {
        let body = terminal_body(true, Some(sessions), tasks, |n| open.contains(&n));
        match body {
            Body::Terminal { tasks, others } => (tasks, others),
            _ => panic!("expected the terminal section"),
        }
    }

    #[test]
    fn tasks_show_stopped_attached_detached_and_exited() {
        let sessions = live(&[("claude", false), ("server", false), ("check", true)]);
        let (tasks, others) = terminal(&sessions, &Ok(tasks()), &["claude"]);
        let tasks = tasks.unwrap();
        assert!(others.is_empty());
        assert_eq!(tasks[0].state, State::Attached);
        assert_eq!(tasks[0].primary, Primary::Show);
        assert_eq!(tasks[1].state, State::Detached);
        assert_eq!(tasks[1].primary, Primary::Open);
        assert_eq!(tasks[1].cmd, "python3 -m http.server 8080");
        assert_eq!(tasks[2].state, State::Exited);
        assert_eq!(tasks[2].primary, Primary::Start);
        assert!(tasks.iter().all(|r| r.task));

        let (stopped, _) = terminal(&live(&[]), &Ok(super::tests::tasks()), &[]);
        let stopped = stopped.unwrap();
        assert!(stopped.iter().all(|r| r.state == State::Stopped));
        assert!(stopped.iter().all(|r| r.primary == Primary::Start));
        assert_eq!(State::Stopped.text(), "stopped");
    }

    #[test]
    fn other_terminals_are_the_sessions_that_are_not_tasks() {
        let sessions = live(&[("server", false), ("shell-1", false), ("shell-2", true)]);
        let (_, others) = terminal(&sessions, &Ok(tasks()), &["shell-1"]);
        let names: Vec<_> = others.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["shell-1", "shell-2"]);
        assert_eq!(others[0].state, State::Attached);
        assert_eq!(others[0].primary, Primary::Show);
        assert_eq!(others[0].symbol, "terminal");
        assert_eq!(others[0].cmd, "$SHELL -l");
        assert_eq!(others[1].state, State::Exited);
        assert_eq!(others[1].primary, Primary::Open);
        assert!(others.iter().all(|r| !r.task));
    }

    fn host_task(name: &str) -> Task {
        Task {
            host: true,
            ..task(name, "ping", "terminal")
        }
    }

    #[test]
    fn host_rows_always_start_and_stay_enabled() {
        let mut list = tasks();
        list.push(host_task("ping"));
        for running in [true, false] {
            let body = terminal_body(
                running,
                Some(&live(&[
                    ("claude", false),
                    ("ping", false),
                    ("shell-1", false),
                ])),
                &Ok(list.clone()),
                |_| true,
            );
            let Body::Terminal { tasks, .. } = body else {
                panic!("expected the terminal section")
            };
            let tasks = tasks.unwrap();
            let ping = tasks.iter().find(|r| r.name == "ping").unwrap();
            assert!(ping.host && ping.enabled);
            assert_eq!((ping.state, ping.primary), (State::Stopped, Primary::Start));
            assert!(
                tasks
                    .iter()
                    .filter(|r| !r.host)
                    .all(|r| r.enabled == running)
            );
        }
    }

    #[test]
    fn stopped_container_keeps_rows_but_drops_terminals() {
        let body = terminal_body(
            false,
            Some(&live(&[("claude", false), ("shell-1", false)])),
            &Ok(tasks()),
            |_| false,
        );
        let Body::Terminal { tasks, others } = body else {
            panic!("expected the terminal section")
        };
        assert!(
            tasks
                .unwrap()
                .iter()
                .all(|r| !r.enabled && r.state == State::Stopped && r.primary == Primary::Start)
        );
        assert!(others.is_empty());
    }

    #[test]
    fn terminal_empty_states() {
        let none = |_: &str| false;
        assert!(matches!(
            terminal_body(false, None, &Ok(tasks()), none),
            Body::Terminal { .. }
        ));
        assert_eq!(
            title(terminal_body(true, None, &Ok(tasks()), none)),
            "Loading…"
        );
        assert_eq!(
            title(terminal_body(
                true,
                Some(&Sessions::NoAbduco),
                &Ok(tasks()),
                none
            )),
            NO_ABDUCO.0
        );
        assert_eq!(
            terminal_body(
                true,
                Some(&Sessions::Failed("boom".into())),
                &Ok(tasks()),
                none
            ),
            Body::Empty("Could not read the terminals".into(), "boom".into())
        );
        let (tasks, others) = terminal(&live(&[]), &Ok(vec![]), &[]);
        assert_eq!(
            tasks,
            Err(("No tasks".into(), "Add some to tasks.toml.".into()))
        );
        assert!(others.is_empty());
        let (tasks, _) = terminal(&live(&[]), &Err("bad file".into()), &[]);
        assert_eq!(
            tasks,
            Err(("Could not read tasks.toml".into(), "bad file".into()))
        );
    }

    #[test]
    fn claude_is_a_session_named_claude_or_started_by_a_claude_task() {
        assert!(is_claude("claude", &[]));
        assert!(!is_claude("shell-1", &[]));
        let ai = [task("ai", "claude --resume", "sparkle")];
        assert!(is_claude("ai", &ai));
    }

    #[test]
    fn a_claude_session_without_a_task_gets_the_sparkle_icon() {
        let (_, others) = terminal(&live(&[("claude", false)]), &Ok(vec![]), &[]);
        assert_eq!(others[0].symbol, "sparkles");
        assert_eq!(session_symbol("claude", &[]), "sparkles");
        assert_eq!(session_symbol("shell-1", &[]), "terminal");
        assert_eq!(session_symbol("server", &tasks()), "server.rack");
    }

    #[test]
    fn a_task_row_keeps_the_sf_symbol_its_task_names() {
        let list = vec![task("build", "make", "hammer")];
        let (rows, _) = terminal(&live(&[]), &Ok(list), &[]);
        assert_eq!(rows.unwrap()[0].symbol, "hammer");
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
        ports_body(Some(&data), Vec::new(), Path::new("/p/app"))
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
            ports_body(None, Vec::new(), Path::new("/p/app")),
            empty("Reading ports…", "")
        );
        assert_eq!(
            ports(Ok(vec![]), "", &[]),
            empty(
                "No ports",
                "Start a server in the container to see its port here."
            )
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
            ports_body(Some(&data), Vec::new(), Path::new("/p/app")),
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
    fn servers_without_an_app_port_are_listed_after_the_app_ports() {
        let live = || vec![port_row(3000, 3000, false, true, "Started by web")];
        let show = |app, docker| {
            let data = Ports {
                app,
                containers: crate::container::parse_containers(docker),
                listening: vec![3000],
                busy: None,
            };
            ports_body(Some(&data), live(), Path::new("/p/app"))
        };
        let running = "a\trunning\t/p/app\t0.0.0.0:18080->8080/tcp\n";
        let app_row = port_row(18080, 8080, false, false, "appPort 18080:8080");
        let mut both = vec![app_row];
        both.extend(live());
        assert_eq!(
            show(Ok(vec![app_port(18080, 8080)]), running),
            Body::Ports(both.clone())
        );
        // An appPort added after the container was made isn't published yet.
        assert_eq!(
            show(
                Ok(vec![app_port(18080, 8080), app_port(3000, 3000)]),
                running
            ),
            Body::Ports(both)
        );
        assert_eq!(show(Ok(vec![]), running), Body::Ports(live()));
        assert_eq!(show(Err("bad".into()), running), Body::Ports(live()));
        assert_eq!(
            ports_body(None, live(), Path::new("/p/app")),
            Body::Ports(live())
        );
    }

    #[test]
    fn only_port_bodies_have_counts() {
        assert_eq!(port_counts(&empty("No ports", "")), None);
    }
}
