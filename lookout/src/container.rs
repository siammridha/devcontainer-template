use std::io::{self, BufRead, BufReader, Read};
use std::path::Path;
use std::process::{ChildStdin, Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::variables::passed_to;
use crate::{certificate, config};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cmd {
    pub program: String,
    pub args: Vec<String>,
}

pub struct Output {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
}

impl Cmd {
    pub(crate) fn new(program: &str, args: &[&str]) -> Self {
        Cmd {
            program: program.to_string(),
            args: args.iter().map(|a| a.to_string()).collect(),
        }
    }

    pub(crate) fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command.args(&self.args).envs(passed_to(&self.program));
        command
    }

    pub fn run(&self) -> Output {
        match self.command().stdin(Stdio::null()).output() {
            Ok(out) => Output {
                ok: out.status.success(),
                stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            },
            Err(e) => self.not_run(e),
        }
    }

    pub fn run_merged(&self) -> Output {
        self.merged().unwrap_or_else(|e| self.not_run(e))
    }

    fn merged(&self) -> io::Result<Output> {
        let (mut reader, writer) = io::pipe()?;
        // The Command must be a temporary: while it lives it holds the writers and the read never ends.
        let mut child = self
            .command()
            .stdin(Stdio::null())
            .stdout(writer.try_clone()?)
            .stderr(writer)
            .spawn()?;
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes)?;
        Ok(Output {
            ok: child.wait()?.success(),
            stdout: String::from_utf8_lossy(&bytes).into_owned(),
            stderr: String::new(),
        })
    }

    pub fn follow(
        &self,
        mut on_line: impl FnMut(&str) + Send + 'static,
        on_end: impl FnOnce() + Send + 'static,
    ) -> io::Result<Follow> {
        let mut child = self
            .command()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let input = child.stdin.take().expect("stdin is piped");
        let mut output = BufReader::new(child.stdout.take().expect("stdout is piped"));
        std::thread::spawn(move || {
            let mut line = Vec::new();
            while output.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
                on_line(&String::from_utf8_lossy(&line));
                line.clear();
            }
            let _ = child.wait();
            on_end();
        });
        Ok(Follow { _input: input })
    }

    fn not_run(&self, e: io::Error) -> Output {
        Output {
            ok: false,
            stdout: String::new(),
            stderr: format!("{}: {e}", self.program),
        }
    }
}

/// Dropping it closes the command's input; a followed command ends itself then.
pub struct Follow {
    _input: ChildStdin,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Running { id: String },
    Stopped { id: String },
    NotCreated,
    KiriDown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toggle {
    Start,
    Stop,
    StartKiri,
}

impl Toggle {
    pub fn tip(self) -> &'static str {
        match self {
            Toggle::Start => "Start container",
            Toggle::Stop => "Stop container",
            Toggle::StartKiri => "Start Kiri",
        }
    }

    pub fn symbol(self) -> &'static str {
        match self {
            Toggle::Start | Toggle::StartKiri => "play.fill",
            Toggle::Stop => "stop.circle",
        }
    }
}

impl State {
    pub fn line(&self) -> String {
        match self {
            State::Running { id } => format!("container {}", &id[..id.len().min(7)]),
            State::Stopped { .. } => "container stopped".to_string(),
            State::NotCreated => "container not created".to_string(),
            State::KiriDown => "Kiri is not running".to_string(),
        }
    }

    pub fn toggle(&self) -> Toggle {
        match self {
            State::Running { .. } => Toggle::Stop,
            State::Stopped { .. } | State::NotCreated => Toggle::Start,
            State::KiriDown => Toggle::StartKiri,
        }
    }

    pub fn can_rebuild(&self) -> bool {
        matches!(self, State::Running { .. } | State::Stopped { .. })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Container {
    pub id: String,
    pub state: String,
    pub folder: String,
    pub ports: Vec<(u16, u16)>,
}

impl Container {
    pub fn live(&self) -> bool {
        matches!(self.state.as_str(), "running" | "paused" | "restarting")
    }

    fn is_for(&self, workspace: &Path) -> bool {
        Path::new(&self.folder) == workspace
    }

    fn name(&self) -> Option<String> {
        let name = Path::new(&self.folder).file_name()?;
        Some(name.to_string_lossy().into_owned())
    }
}

pub fn state_cmd() -> Cmd {
    Cmd::new(
        "docker",
        &[
            "ps",
            "-a",
            "--format",
            "{{.ID}}\t{{.State}}\t{{.Label \"devcontainer.local_folder\"}}\t{{.Ports}}",
        ],
    )
}

pub fn parse_containers(stdout: &str) -> Vec<Container> {
    stdout
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            let id = fields.next()?.trim();
            let state = fields.next()?.trim();
            if id.is_empty() {
                return None;
            }
            Some(Container {
                id: id.to_string(),
                state: state.to_string(),
                folder: fields.next().unwrap_or("").to_string(),
                ports: parse_ports(fields.next().unwrap_or("")),
            })
        })
        .collect()
}

pub fn parse_ports(text: &str) -> Vec<(u16, u16)> {
    let mut pairs = Vec::new();
    for entry in text.split(',') {
        let Some((host, container)) = entry.trim().split_once("->") else {
            continue;
        };
        let host = host.rsplit(':').next().unwrap_or("");
        let (container, protocol) = container.split_once('/').unwrap_or((container, "tcp"));
        if protocol != "tcp" {
            continue;
        }
        let range = |text: &str| -> Option<(u16, u16)> {
            match text.split_once('-') {
                Some((a, b)) => Some((a.parse().ok()?, b.parse().ok()?)),
                None => text.parse().ok().map(|p| (p, p)),
            }
        };
        let (Some((h0, h1)), Some((c0, _))) = (range(host), range(container)) else {
            continue;
        };
        for (i, h) in (h0..=h1).enumerate() {
            let pair = (h, c0.saturating_add(i as u16));
            if !pairs.contains(&pair) {
                pairs.push(pair);
            }
        }
    }
    pairs
}

pub fn own_container<'a>(containers: &'a [Container], workspace: &Path) -> Option<&'a Container> {
    let mine = || containers.iter().filter(|c| c.is_for(workspace));
    mine().find(|c| c.live()).or_else(|| mine().next())
}

pub fn published_by_others(containers: &[Container], workspace: &Path) -> Vec<u16> {
    containers
        .iter()
        .filter(|c| c.live() && !c.is_for(workspace))
        .flat_map(|c| c.ports.iter().map(|&(host, _)| host))
        .collect()
}

pub fn owner(containers: &[Container], workspace: &Path, host: u16) -> Option<String> {
    containers
        .iter()
        .filter(|c| c.live() && !c.is_for(workspace))
        .find(|c| c.ports.iter().any(|&(h, _)| h == host))?
        .name()
}

pub fn bindings_cmd(id: &str) -> Cmd {
    Cmd::new(
        "docker",
        &[
            "inspect",
            "--format",
            "{{range $p, $b := .HostConfig.PortBindings}}{{range $b}}{{.HostPort}}->{{$p}},{{end}}{{end}}",
            id,
        ],
    )
}

// docker ps shows no ports for a stopped container, so its bindings come from inspect.
pub fn add_stopped_ports(containers: &mut [Container], workspace: &Path) {
    if containers.iter().any(|c| c.is_for(workspace) && c.live()) {
        return;
    }
    if let Some(c) = containers.iter_mut().find(|c| c.is_for(workspace)) {
        c.ports = parse_ports(&bindings_cmd(&c.id).run().stdout);
    }
}

pub fn listening_cmd(id: &str) -> Cmd {
    Cmd::new(
        "docker",
        &[
            "exec",
            id,
            "sh",
            "-c",
            "cat /proc/net/tcp /proc/net/tcp6 2>/dev/null",
        ],
    )
}

pub fn parse_listening(stdout: &str) -> Vec<u16> {
    let mut ports: Vec<u16> = stdout
        .lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let (local, state) = (fields.get(1)?, fields.get(3)?);
            let (ip, port) = local.split_once(':')?;
            if *state != "0A" || loopback(ip) {
                return None;
            }
            u16::from_str_radix(port, 16).ok()
        })
        .collect();
    ports.sort_unstable();
    ports.dedup();
    ports
}

// Published ports can't reach a server bound to loopback inside the container.
fn loopback(ip: &str) -> bool {
    let v4 = |hex: &str| hex.len() == 8 && hex.ends_with("7F");
    v4(ip)
        || ip == "00000000000000000000000001000000"
        || (ip.starts_with("0000000000000000FFFF0000") && v4(&ip[24..]))
}

pub fn kiri_status_cmd() -> Cmd {
    Cmd::new("kiri", &["engine", "status", "--json"])
}

pub fn kiri_stopped(status_ok: bool, stdout: &str) -> bool {
    let status: Option<serde_json::Value> = serde_json::from_str(stdout).ok();
    !status_ok
        || status
            .and_then(|s| s.get("stopped")?.as_bool())
            .unwrap_or(true)
}

pub fn parse_state(docker_ok: bool, containers: &[Container], workspace: &Path) -> State {
    if !docker_ok {
        return State::KiriDown;
    }
    match own_container(containers, workspace) {
        Some(c) if c.live() => State::Running { id: c.id.clone() },
        Some(c) => State::Stopped { id: c.id.clone() },
        None => State::NotCreated,
    }
}

pub fn start_cmd(workspace: &Path) -> Cmd {
    Cmd::new(
        "devcontainer",
        &["up", "--workspace-folder", &workspace.to_string_lossy()],
    )
}

pub fn rebuild_cmd(workspace: &Path) -> Cmd {
    Cmd::new(
        "devcontainer",
        &[
            "up",
            "--workspace-folder",
            &workspace.to_string_lossy(),
            "--remove-existing-container",
        ],
    )
}

fn without_project_commands(up: &Cmd) -> Cmd {
    let mut cmd = up.clone();
    cmd.args.push("--skip-post-create".to_string());
    cmd
}

fn project_commands(up: &Cmd) -> Cmd {
    let mut cmd = up.clone();
    cmd.args.retain(|arg| arg != "--remove-existing-container");
    if let Some(node) = certificate::node_env() {
        cmd.args.extend(["--remote-env".to_string(), node]);
    }
    cmd
}

fn run_up(workspace: &Path, up: &Cmd) -> Output {
    let Some(file) = certificate::file() else {
        return up.run_merged();
    };
    let failed = |stdout, e: &str| Output {
        ok: false,
        stdout,
        stderr: format!("The proxy certificate was not installed.\n{e}"),
    };
    let certificate = match certificate::read(&file) {
        Ok(certificate) => certificate,
        Err(e) => return failed(String::new(), &e),
    };
    // The project's own commands may download through the proxy, so they run after the install.
    let started = without_project_commands(up).run_merged();
    if !started.ok {
        return started;
    }
    let listed = state_cmd().run();
    let containers = parse_containers(&listed.stdout);
    let Some(container) = own_container(&containers, workspace) else {
        return failed(started.stdout, "The container was not found.");
    };
    let installed = certificate::install_cmd(&container.id, &certificate).run();
    if !installed.ok {
        return failed(started.stdout, &installed.stderr);
    }
    project_commands(up).run_merged()
}

pub fn up(workspace: &Path, rebuild: bool) -> Output {
    let mut cmd = if rebuild {
        rebuild_cmd(workspace)
    } else {
        start_cmd(workspace)
    };
    let Some(json) = remapped_config(workspace) else {
        return run_up(workspace, &cmd);
    };
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let file = std::env::temp_dir().join(format!(
        "lookout-override-{}-{nanos}.json",
        std::process::id()
    ));
    if let Err(e) = std::fs::write(&file, json) {
        return Output {
            ok: false,
            stdout: String::new(),
            stderr: format!("{}: {e}", file.display()),
        };
    }
    cmd.args.extend([
        "--override-config".to_string(),
        file.to_string_lossy().into_owned(),
    ]);
    let out = run_up(workspace, &cmd);
    let _ = std::fs::remove_file(&file);
    out
}

fn remapped_config(workspace: &Path) -> Option<String> {
    let config = config::read(workspace).ok()?;
    let ports = config::app_ports(&config);
    if ports.is_empty() {
        return None;
    }
    let out = state_cmd().run();
    if !out.ok {
        return None;
    }
    let containers = parse_containers(&out.stdout);
    let hosts = config::remap(&ports, taken(&containers, workspace, port_free));
    let moved = hosts.iter().zip(&ports).any(|(&h, p)| h != p.host);
    moved.then(|| config::with_hosts(&config, &hosts))
}

pub fn start_stopped(workspace: &Path) -> Output {
    let mut out = run_up(workspace, &start_cmd(workspace));
    if out.ok {
        return out;
    }
    let listed = state_cmd().run();
    let mut containers = parse_containers(&listed.stdout);
    add_stopped_ports(&mut containers, workspace);
    let mut hosts: Vec<u16> = own_container(&containers, workspace)
        .map(|c| c.ports.iter().map(|&(host, _)| host).collect())
        .unwrap_or_default();
    if hosts.is_empty() {
        hosts = config::read(workspace)
            .map(|c| config::app_ports(&c).iter().map(|p| p.host).collect())
            .unwrap_or_default();
    }
    let taken = taken(&containers, workspace, port_free);
    if let Some(clash) = clash_message(&hosts, &containers, workspace, taken) {
        let text = if out.stderr.trim().is_empty() {
            &out.stdout
        } else {
            &out.stderr
        };
        out.stderr = format!("{}\n{clash}", last_lines(text, 4));
    }
    out
}

// std sets SO_REUSEADDR, so on macOS a wildcard bind succeeds over a loopback-only listener.
pub fn port_free(port: u16) -> bool {
    ["0.0.0.0", "127.0.0.1", "::", "::1"].iter().all(|ip| {
        std::net::TcpListener::bind((*ip, port))
            .map_or_else(|e| e.kind() != std::io::ErrorKind::AddrInUse, |_| true)
    })
}

fn taken(
    containers: &[Container],
    workspace: &Path,
    bindable: impl Fn(u16) -> bool,
) -> impl Fn(u16) -> bool {
    let others = published_by_others(containers, workspace);
    let ours: Vec<u16> = own_container(containers, workspace)
        .filter(|c| c.live())
        .map(|c| c.ports.iter().map(|&(host, _)| host).collect())
        .unwrap_or_default();
    move |port| others.contains(&port) || (!ours.contains(&port) && !bindable(port))
}

fn clash_message(
    hosts: &[u16],
    containers: &[Container],
    workspace: &Path,
    taken: impl Fn(u16) -> bool,
) -> Option<String> {
    let port = *hosts.iter().find(|&&h| taken(h))?;
    let by = owner(containers, workspace, port).unwrap_or_else(|| "another app".to_string());
    Some(format!(
        "Port {port} is taken by {by}. Rebuild to move this project to a free port."
    ))
}

pub fn stop_cmd(id: &str) -> Cmd {
    Cmd::new("docker", &["stop", id])
}

pub fn start_kiri_cmd() -> Cmd {
    Cmd::new("kiri", &["start"])
}

pub fn last_lines(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

/// Error lines of a log, as UTF-16 ranges so they index the `NSString` of the same text.
pub fn error_lines(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut found = Vec::new();
    let mut start = 0;
    for piece in text.split_inclusive('\n') {
        let line = piece.trim_end_matches(['\n', '\r']);
        if is_error_line(line) {
            found.push(start..start + line.encode_utf16().count());
        }
        start += piece.encode_utf16().count();
    }
    found
}

fn is_error_line(line: &str) -> bool {
    line.starts_with("E: ")
        || line
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .any(|word| {
                ["error", "failed", "fatal"]
                    .iter()
                    .any(|w| word.eq_ignore_ascii_case(w))
            })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(text: &str) -> Vec<Container> {
        parse_containers(text)
    }

    fn state(text: &str) -> State {
        parse_state(true, &list(text), Path::new("/p/app"))
    }

    #[test]
    fn state_lists_every_container_with_its_folder_and_ports() {
        let cmd = state_cmd();
        assert_eq!(cmd.program, "docker");
        assert_eq!(
            cmd.args,
            [
                "ps",
                "-a",
                "--format",
                "{{.ID}}\t{{.State}}\t{{.Label \"devcontainer.local_folder\"}}\t{{.Ports}}"
            ]
        );
    }

    #[test]
    fn containers_are_read_from_tab_separated_lines() {
        let out = "aaa\trunning\t/p/my app\t0.0.0.0:18080->8080/tcp\nbbb\texited\t\t\n\n";
        assert_eq!(
            list(out),
            [
                Container {
                    id: "aaa".into(),
                    state: "running".into(),
                    folder: "/p/my app".into(),
                    ports: vec![(18080, 8080)],
                },
                Container {
                    id: "bbb".into(),
                    state: "exited".into(),
                    folder: String::new(),
                    ports: vec![],
                },
            ]
        );
    }

    #[test]
    fn only_this_projects_containers_count_for_its_state() {
        let out = "zzz\trunning\t/p/other\t\naaa\texited\t/p/app\t\n";
        assert_eq!(state(out), State::Stopped { id: "aaa".into() });
        assert_eq!(state("zzz\trunning\t/p/other\t\n"), State::NotCreated);
        assert_eq!(state("zzz\trunning\t/p/app2\t\n"), State::NotCreated);
    }

    #[test]
    fn a_running_container_wins_over_stopped_ones() {
        let out = "aaa\texited\t/p/app\t\nbbb\trunning\t/p/app\t\n";
        assert_eq!(state(out), State::Running { id: "bbb".into() });
    }

    #[test]
    fn paused_and_restarting_count_as_running_so_stop_works() {
        assert_eq!(
            state("aaa\tpaused\t/p/app\t"),
            State::Running { id: "aaa".into() }
        );
        assert_eq!(
            state("bbb\trestarting\t/p/app\t"),
            State::Running { id: "bbb".into() }
        );
    }

    #[test]
    fn a_container_that_is_not_running_is_stopped() {
        assert_eq!(
            state("aaa\texited\t/p/app\t"),
            State::Stopped { id: "aaa".into() }
        );
        assert_eq!(
            state("ccc\tcreated\t/p/app\t"),
            State::Stopped { id: "ccc".into() }
        );
    }

    #[test]
    fn no_container_is_not_created() {
        assert_eq!(state(""), State::NotCreated);
        assert_eq!(state("\n"), State::NotCreated);
    }

    #[test]
    fn ports_text_is_read_once_per_mapping() {
        assert_eq!(
            parse_ports("0.0.0.0:18081->8080/tcp, :::18081->8080/tcp"),
            [(18081, 8080)]
        );
        assert_eq!(
            parse_ports("0.0.0.0:3000->3000/tcp, [::]:3000->3000/tcp, 0.0.0.0:4000->5000/tcp"),
            [(3000, 3000), (4000, 5000)]
        );
        assert_eq!(
            parse_ports("0.0.0.0:3000-3001->4000-4001/tcp"),
            [(3000, 4000), (3001, 4001)]
        );
        assert_eq!(parse_ports("8080/tcp"), []);
        assert_eq!(parse_ports(""), []);
    }

    #[test]
    fn udp_ports_are_left_out() {
        assert_eq!(
            parse_ports("0.0.0.0:5353->5353/udp, 0.0.0.0:3000->3000/tcp"),
            [(3000, 3000)]
        );
    }

    #[test]
    fn other_running_projects_own_their_published_ports() {
        let out = "a\trunning\t/p/app\t0.0.0.0:18080->8080/tcp\n\
                   b\trunning\t/p/fixture-b\t0.0.0.0:18081->8080/tcp\n\
                   c\texited\t/p/old\t\n\
                   d\trunning\t\t0.0.0.0:5432->5432/tcp\n";
        let all = list(out);
        let ws = Path::new("/p/app");
        assert_eq!(published_by_others(&all, ws), [18081, 5432]);
        assert_eq!(owner(&all, ws, 18081).as_deref(), Some("fixture-b"));
        assert_eq!(owner(&all, ws, 18080), None);
        assert_eq!(owner(&all, ws, 5432), None);
        assert_eq!(own_container(&all, ws).map(|c| c.id.as_str()), Some("a"));
    }

    #[test]
    fn taken_ports_skip_this_projects_own_container() {
        let out = "a\trunning\t/p/app\t0.0.0.0:18080->8080/tcp\n\
                   b\trunning\t/p/b\t0.0.0.0:18081->8080/tcp\n";
        let all = list(out);
        let taken = taken(&all, Path::new("/p/app"), |p| p != 18080 && p != 9000);
        assert!(!taken(18080));
        assert!(taken(18081));
        assert!(taken(9000));
        assert!(!taken(3000));
    }

    #[test]
    fn a_stopped_containers_ports_still_count_as_taken() {
        let mut all = list("a\texited\t/p/app\t\n");
        all[0].ports = parse_ports("18081->8080/tcp,");
        let taken = taken(&all, Path::new("/p/app"), |p| p != 18081);
        assert!(taken(18081));
    }

    #[test]
    fn stopped_bindings_come_from_inspect() {
        assert_eq!(bindings_cmd("abc").args[0], "inspect");
        assert_eq!(bindings_cmd("abc").args[3], "abc");
        assert_eq!(
            parse_ports("18081->8080/tcp,3000->3000/tcp,"),
            [(18081, 8080), (3000, 3000)]
        );
        assert!(parse_ports("->8080/tcp,").is_empty());
    }

    #[test]
    fn a_loopback_listener_makes_a_port_busy() {
        let held = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        assert!(!port_free(held.local_addr().unwrap().port()));
    }

    #[test]
    fn a_clash_names_the_project_or_another_app() {
        let all = list("b\trunning\t/p/fixture-b\t0.0.0.0:18080->8080/tcp\n");
        let ws = Path::new("/p/app");
        let ports = [18080];
        assert_eq!(
            clash_message(&ports, &all, ws, |p| p == 18080).as_deref(),
            Some("Port 18080 is taken by fixture-b. Rebuild to move this project to a free port.")
        );
        assert_eq!(
            clash_message(&ports, &[], ws, |p| p == 18080).as_deref(),
            Some(
                "Port 18080 is taken by another app. Rebuild to move this project to a free port."
            )
        );
        assert_eq!(clash_message(&ports, &all, ws, |_| false), None);
    }

    #[test]
    fn listening_ports_come_from_proc_net_tcp() {
        assert_eq!(
            listening_cmd("abc"),
            Cmd::new(
                "docker",
                &[
                    "exec",
                    "abc",
                    "sh",
                    "-c",
                    "cat /proc/net/tcp /proc/net/tcp6 2>/dev/null"
                ]
            )
        );
        let out = "  sl  local_address rem_address   st tx_queue rx_queue\n\
   0: 00000000:1F90 00000000:0000 0A 00000000:00000000 00:00000000\n\
   1: 0100007F:0BB8 0100007F:D2F0 01 00000000:00000000 00:00000000\n\
   2: 00000000000000000000000000000000:1F90 00000000000000000000000000000000:0000 0A\n\
   3: 0100007F:0FA0 00000000:0000 0A 00000000:00000000 00:00000000\n\
   4: 00000000000000000000000001000000:0BB8 00000000000000000000000000000000:0000 0A\n\
   5: 0000000000000000FFFF00000100007F:0BB9 00000000000000000000000000000000:0000 0A\n\
   6: 020011AC:1388 00000000:0000 0A 00000000:00000000 00:00000000\n";
        assert_eq!(parse_listening(out), [5000, 8080]);
        assert!(parse_listening("").is_empty());
    }

    #[test]
    fn docker_failing_means_kiri_is_down() {
        let all = list("aaa\trunning\t/p/app\t");
        assert_eq!(
            parse_state(false, &all, Path::new("/p/app")),
            State::KiriDown
        );
    }

    #[test]
    fn kiri_status_reads_the_stopped_field() {
        assert_eq!(
            kiri_status_cmd(),
            Cmd::new("kiri", &["engine", "status", "--json"])
        );
        let running = r#"{"state":"running","awake":false,"stopped":false}"#;
        assert!(!kiri_stopped(true, running));
        assert!(kiri_stopped(true, r#"{"state":"stopped","stopped":true}"#));
    }

    #[test]
    fn kiri_counts_as_stopped_when_its_status_cannot_be_read() {
        assert!(kiri_stopped(false, ""));
        assert!(kiri_stopped(true, "not json"));
        assert!(kiri_stopped(true, "{}"));
    }

    #[test]
    fn each_state_has_one_toggle_and_rebuild_only_with_a_container() {
        let id = || "x".to_string();
        assert_eq!(State::Running { id: id() }.toggle(), Toggle::Stop);
        assert_eq!(State::Stopped { id: id() }.toggle(), Toggle::Start);
        assert_eq!(State::NotCreated.toggle(), Toggle::Start);
        assert_eq!(State::KiriDown.toggle(), Toggle::StartKiri);
        assert!(State::Running { id: id() }.can_rebuild());
        assert!(State::Stopped { id: id() }.can_rebuild());
        assert!(!State::NotCreated.can_rebuild());
        assert!(!State::KiriDown.can_rebuild());
    }

    #[test]
    fn the_status_line_shows_a_short_container_id() {
        let running = State::Running {
            id: "3f2a1b9c8d7e".into(),
        };
        assert_eq!(running.line(), "container 3f2a1b9");
        assert_eq!(State::Running { id: "abc".into() }.line(), "container abc");
        assert_eq!(
            State::Stopped { id: "x".into() }.line(),
            "container stopped"
        );
        assert_eq!(State::NotCreated.line(), "container not created");
        assert_eq!(State::KiriDown.line(), "Kiri is not running");
    }

    #[test]
    fn container_commands() {
        let ws = Path::new("/p/app");
        assert_eq!(start_cmd(ws).args, ["up", "--workspace-folder", "/p/app"]);
        assert_eq!(
            rebuild_cmd(ws).args,
            [
                "up",
                "--workspace-folder",
                "/p/app",
                "--remove-existing-container"
            ]
        );
        assert_eq!(start_cmd(ws).program, "devcontainer");
        assert_eq!(stop_cmd("abc"), Cmd::new("docker", &["stop", "abc"]));
        assert_eq!(start_kiri_cmd(), Cmd::new("kiri", &["start"]));
    }

    #[test]
    fn the_certificate_goes_in_before_the_projects_own_commands() {
        certificate::set(Some("/p/proxy.crt".into()));
        let rebuild = rebuild_cmd(Path::new("/p/app"));
        let up = ["up", "--workspace-folder", "/p/app"];
        assert_eq!(
            without_project_commands(&rebuild).args,
            [
                &up[..],
                &["--remove-existing-container", "--skip-post-create"]
            ]
            .concat()
        );
        let node = "NODE_EXTRA_CA_CERTS=/usr/local/share/ca-certificates/lookout-proxy.crt";
        assert_eq!(
            project_commands(&rebuild).args,
            [&up[..], &["--remote-env", node]].concat()
        );
    }

    #[test]
    fn the_certificate_is_installed_as_root() {
        let cmd = certificate::install_cmd("abc", "PEM");
        assert_eq!(cmd.program, "docker");
        assert_eq!(cmd.args[..6], ["exec", "-u", "root", "abc", "sh", "-c"]);
        assert_eq!(
            cmd.args[7..],
            [
                "sh",
                "/usr/local/share/ca-certificates/lookout-proxy.crt",
                "PEM"
            ]
        );
    }

    #[test]
    fn an_unreadable_certificate_stops_the_start() {
        certificate::set(Some("/no/proxy.crt".into()));
        let out = up(Path::new("/p/app"), true);
        assert!(!out.ok);
        assert!(out.stderr.contains("/no/proxy.crt"), "{}", out.stderr);
    }

    fn merged(script: &str) -> Output {
        Cmd::new("sh", &["-c", script]).run_merged()
    }

    #[test]
    fn merged_output_keeps_the_order_of_both_streams() {
        let out = merged("echo one; echo two >&2; echo three");
        assert!(out.ok);
        assert_eq!(out.stdout, "one\ntwo\nthree\n");
        assert_eq!(out.stderr, "");
    }

    #[test]
    fn merged_output_keeps_a_failing_exit_code() {
        let out = merged("echo bad >&2; exit 3");
        assert!(!out.ok);
        assert_eq!(out.stdout, "bad\n");
    }

    #[test]
    fn merged_output_of_a_missing_program_names_it() {
        let out = Cmd::new("lookout-no-such-program", &[]).run_merged();
        assert!(!out.ok);
        assert!(out.stderr.starts_with("lookout-no-such-program: "));
    }

    #[test]
    fn merged_output_does_not_hang_on_big_output() {
        let out = merged("head -c 200000 /dev/zero; head -c 200000 /dev/zero >&2");
        assert_eq!(out.stdout.len(), 400_000);
    }

    #[test]
    fn merged_output_reads_bad_utf8_lossily() {
        assert_eq!(merged("printf '\\377ok'").stdout, "\u{FFFD}ok");
    }

    fn error_text(text: &str) -> Vec<String> {
        let units: Vec<u16> = text.encode_utf16().collect();
        error_lines(text)
            .into_iter()
            .map(|r| String::from_utf16(&units[r]).unwrap())
            .collect()
    }

    #[test]
    fn error_lines_finds_docker_and_devcontainer_failures() {
        let log = "\
[2 ms] Start: Run: docker buildx build
#5 ERROR: process \"/bin/sh -c apt-get install foo\" did not complete successfully: exit code: 100
0.512 E: Unable to locate package foo
ERROR: failed to solve: exit code: 100
[90 ms] Error: Command failed: docker buildx build
fatal: not a git repository
{\"outcome\":\"error\",\"message\":\"Command failed\"}
";
        assert_eq!(
            error_text(log),
            [
                "#5 ERROR: process \"/bin/sh -c apt-get install foo\" did not complete successfully: exit code: 100",
                "ERROR: failed to solve: exit code: 100",
                "[90 ms] Error: Command failed: docker buildx build",
                "fatal: not a git repository",
                "{\"outcome\":\"error\",\"message\":\"Command failed\"}",
            ]
        );
    }

    #[test]
    fn error_lines_finds_apt_errors_at_the_start_of_a_line() {
        assert_eq!(
            error_text("E: Unable to locate package foo\n"),
            ["E: Unable to locate package foo"]
        );
    }

    #[test]
    fn error_lines_skips_words_that_only_contain_an_error_word() {
        assert!(
            error_lines("0 errors, 2 warnings\nstderr redirected\nerror_count=0\nunfailed\n")
                .is_empty()
        );
    }

    #[test]
    fn error_lines_counts_utf16_units_for_ns_string() {
        assert_eq!(
            error_lines("ü 🐳 ok\nError ✗\n"),
            [std::ops::Range { start: 8, end: 15 }]
        );
        assert_eq!(error_text("ü 🐳 ok\nError ✗\n"), ["Error ✗"]);
    }

    #[test]
    fn error_lines_leaves_out_the_carriage_return_and_finds_a_last_line_without_newline() {
        assert_eq!(
            error_text("ok\r\nError one\r\nfailed"),
            ["Error one", "failed"]
        );
    }

    #[test]
    fn last_lines_skips_blank_lines() {
        assert_eq!(last_lines("a\nb\n\nc\n\n", 2), "b\nc");
        assert_eq!(last_lines("only", 5), "only");
    }
}
