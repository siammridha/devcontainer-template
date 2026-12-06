use std::path::Path;

use terminal_attach::valid_session_name;
pub use terminal_attach::window_title;

#[cfg(target_os = "macos")]
mod cg_renderer;
#[cfg(target_os = "macos")]
mod clipboard;
#[cfg(target_os = "macos")]
mod keycode;
#[cfg(target_os = "macos")]
pub mod terminal_view;

pub fn pty_program(
    workspace: &Path,
    session: &str,
    command: &[String],
) -> Result<(String, Vec<String>), String> {
    if !valid_session_name(session) {
        return Err(format!(
            "bad session name {session:?}: use letters, digits, '.', '_' or '-'"
        ));
    }
    let mut argv = vec![
        "exec".to_string(),
        "--workspace-folder".to_string(),
        workspace.to_string_lossy().into_owned(),
        "abduco".to_string(),
        "-A".to_string(),
        session.to_string(),
    ];
    if command.is_empty() {
        argv.push("bash".to_string());
    } else {
        argv.extend_from_slice(command);
    }
    Ok(("devcontainer".to_string(), argv))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn runs_the_command_in_abduco_inside_the_container() {
        let (program, argv) = pty_program(
            Path::new("/p/my app"),
            "ticker",
            &args(&["sh", "-c", "date; sleep 1"]),
        )
        .unwrap();
        assert_eq!(program, "devcontainer");
        assert_eq!(
            argv,
            args(&[
                "exec",
                "--workspace-folder",
                "/p/my app",
                "abduco",
                "-A",
                "ticker",
                "sh",
                "-c",
                "date; sleep 1",
            ])
        );
    }

    #[test]
    fn the_command_defaults_to_bash() {
        let (_, argv) = pty_program(Path::new("/p"), "s1", &[]).unwrap();
        assert_eq!(argv.last().map(String::as_str), Some("bash"));
        assert_eq!(argv.len(), 7);
    }

    #[test]
    fn rejects_bad_session_names() {
        for bad in ["", "-x", ".x", "a b", "a/b", "a;b"] {
            assert!(pty_program(Path::new("/p"), bad, &[]).is_err(), "{bad:?}");
        }
    }
}
