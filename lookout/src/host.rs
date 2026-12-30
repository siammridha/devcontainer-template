use std::path::Path;

use crate::container::Cmd;

fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

// Terminal runs the command, so it is not Lookout's and keeps running after Lookout quits.
pub fn open_cmd(project: &Path, cmd: &str) -> Cmd {
    let line = format!("cd {} && {cmd}", quoted(&project.to_string_lossy()));
    Cmd::new(
        "osascript",
        &[
            "-e",
            "on run argv",
            "-e",
            "tell application \"Terminal\"",
            "-e",
            "activate",
            "-e",
            "do script (item 1 of argv)",
            "-e",
            "end tell",
            "-e",
            "end run",
            &line,
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_runs_the_command_in_the_project_folder() {
        let cmd = open_cmd(Path::new("/p/it's"), "./run.sh 'a b'");
        assert_eq!(cmd.program, "osascript");
        assert_eq!(
            cmd.args.last().unwrap(),
            "cd '/p/it'\\''s' && ./run.sh 'a b'"
        );
        assert!(cmd.args.contains(&"do script (item 1 of argv)".to_string()));
    }
}
