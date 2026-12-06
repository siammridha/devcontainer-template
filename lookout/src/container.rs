use std::path::Path;
use std::process::{Command, Stdio};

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
    fn new(program: &str, args: &[&str]) -> Self {
        Cmd {
            program: program.to_string(),
            args: args.iter().map(|a| a.to_string()).collect(),
        }
    }

    pub fn run(&self) -> Output {
        match Command::new(&self.program)
            .args(&self.args)
            .stdin(Stdio::null())
            .output()
        {
            Ok(out) => Output {
                ok: out.status.success(),
                stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            },
            Err(e) => Output {
                ok: false,
                stdout: String::new(),
                stderr: format!("{}: {e}", self.program),
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Running { id: String },
    Stopped { id: String },
    NotCreated,
    KiriDown,
}

impl State {
    pub fn label(&self) -> &'static str {
        match self {
            State::Running { .. } => "Running",
            State::Stopped { .. } => "Stopped",
            State::NotCreated => "Not created",
            State::KiriDown => "Kiri is not running",
        }
    }

    pub fn actions(&self) -> Actions {
        Actions {
            start: matches!(self, State::Stopped { .. } | State::NotCreated),
            stop: matches!(self, State::Running { .. }),
            rebuild: matches!(self, State::Running { .. } | State::Stopped { .. }),
            start_kiri: matches!(self, State::KiriDown),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Actions {
    pub start: bool,
    pub stop: bool,
    pub rebuild: bool,
    pub start_kiri: bool,
}

pub fn state_cmd(workspace: &Path) -> Cmd {
    let filter = format!("label=devcontainer.local_folder={}", workspace.display());
    Cmd::new(
        "docker",
        &[
            "ps",
            "-a",
            "--filter",
            &filter,
            "--format",
            "{{.ID}} {{.State}}",
        ],
    )
}

pub fn parse_state(docker_ok: bool, stdout: &str) -> State {
    if !docker_ok {
        return State::KiriDown;
    }
    let containers: Vec<(&str, &str)> = stdout
        .lines()
        .filter_map(|line| line.trim().split_once(' '))
        .collect();
    let live = |state: &str| matches!(state, "running" | "paused" | "restarting");
    if let Some((id, _)) = containers.iter().find(|(_, state)| live(state)) {
        return State::Running { id: id.to_string() };
    }
    match containers.first() {
        Some((id, _)) => State::Stopped { id: id.to_string() },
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_is_read_by_the_devcontainer_label() {
        let cmd = state_cmd(Path::new("/p/my app"));
        assert_eq!(cmd.program, "docker");
        assert_eq!(
            cmd.args,
            [
                "ps",
                "-a",
                "--filter",
                "label=devcontainer.local_folder=/p/my app",
                "--format",
                "{{.ID}} {{.State}}"
            ]
        );
    }

    #[test]
    fn a_running_container_wins_over_stopped_ones() {
        let out = "aaa exited\nbbb running\n";
        assert_eq!(parse_state(true, out), State::Running { id: "bbb".into() });
    }

    #[test]
    fn paused_and_restarting_count_as_running_so_stop_works() {
        assert_eq!(
            parse_state(true, "aaa paused\n"),
            State::Running { id: "aaa".into() }
        );
        assert_eq!(
            parse_state(true, "bbb restarting\n"),
            State::Running { id: "bbb".into() }
        );
    }

    #[test]
    fn a_container_that_is_not_running_is_stopped() {
        assert_eq!(
            parse_state(true, "aaa exited\n"),
            State::Stopped { id: "aaa".into() }
        );
        assert_eq!(
            parse_state(true, "ccc created\n"),
            State::Stopped { id: "ccc".into() }
        );
    }

    #[test]
    fn no_container_is_not_created() {
        assert_eq!(parse_state(true, ""), State::NotCreated);
        assert_eq!(parse_state(true, "\n"), State::NotCreated);
    }

    #[test]
    fn docker_failing_means_kiri_is_down() {
        assert_eq!(parse_state(false, "aaa running"), State::KiriDown);
    }

    #[test]
    fn each_state_offers_only_the_actions_that_make_sense() {
        let id = || "x".to_string();
        let a = State::Running { id: id() }.actions();
        assert_eq!(
            a,
            Actions {
                stop: true,
                rebuild: true,
                ..Actions::default()
            }
        );
        let a = State::Stopped { id: id() }.actions();
        assert_eq!(
            a,
            Actions {
                start: true,
                rebuild: true,
                ..Actions::default()
            }
        );
        assert_eq!(
            State::NotCreated.actions(),
            Actions {
                start: true,
                ..Actions::default()
            }
        );
        assert_eq!(
            State::KiriDown.actions(),
            Actions {
                start_kiri: true,
                ..Actions::default()
            }
        );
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
    fn last_lines_skips_blank_lines() {
        assert_eq!(last_lines("a\nb\n\nc\n\n", 2), "b\nc");
        assert_eq!(last_lines("only", 5), "only");
    }
}
