use std::path::Path;

pub fn valid_session_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['.', '-'])
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

pub fn applescript_string(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', r"\\").replace('"', "\\\""))
}

pub fn window_title(workspace: &Path, session: &str) -> String {
    let project = workspace
        .file_name()
        .map(|n| n.to_string_lossy())
        .unwrap_or_default();
    format!("Lookout — {project} — {session}")
}

pub fn attach_command(workspace: &Path, session: &str, command: &[String]) -> String {
    let program: Vec<String> = if command.is_empty() {
        vec![shell_quote("bash")]
    } else {
        command.iter().map(|a| shell_quote(a)).collect()
    };
    format!(
        "exec devcontainer exec --workspace-folder {} abduco -A {} {}",
        shell_quote(&workspace.to_string_lossy()),
        shell_quote(session),
        program.join(" ")
    )
}

const TABS_OF: &str = r#"on tabsOf(w)
    -- Terminal also lists windows that have no tabs, such as Settings.
    try
        tell application "Terminal" to return tabs of w
    on error
        return {}
    end try
end tabsOf"#;

pub fn focus_script(title: &str) -> String {
    format!(
        r#"tell application "Terminal"
    repeat with w in (get windows)
        repeat with t in my tabsOf(w)
            considering case
                set matched to custom title of t is {title}
            end considering
            -- A tab whose attach command exited keeps its title but is no longer busy.
            if matched and busy of t then
                set selected of t to true
                set miniaturized of w to false
                set index of w to 1
                activate
                return "found"
            end if
        end repeat
    end repeat
    return "missing"
end tell
{TABS_OF}"#,
        title = applescript_string(title)
    )
}

pub fn open_script(title: &str, command: &str) -> String {
    format!(
        r#"tell application "Terminal"
    activate
    set t to do script {command}
    set custom title of t to {title}
    set title displays custom title of t to true
    set title displays device name of t to false
    set title displays shell path of t to false
    set title displays window size of t to false
    set title displays file name of t to false
    return "opened"
end tell"#,
        command = applescript_string(command),
        title = applescript_string(title)
    )
}

pub fn list_windows_script() -> String {
    format!(
        r#"tell application "Terminal"
    set out to ""
    -- Inside this tell block `tab` names Terminal's tab class, not the character.
    set sep to character id 9
    repeat with w in (get windows)
        repeat with t in my tabsOf(w)
            set out to out & (id of w as text) & sep & (tty of t) & sep & (busy of t as text) & sep & (custom title of t) & linefeed
        end repeat
    end repeat
    return out
end tell
{TABS_OF}"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ws() -> &'static Path {
        Path::new("/Volumes/HDD/Projects/dev_container_image/gate-m0/fixture")
    }

    #[test]
    fn session_names_are_limited_to_safe_characters() {
        assert!(valid_session_name("claude"));
        assert!(valid_session_name("task.server-2_b"));
        assert!(!valid_session_name(""));
        assert!(!valid_session_name("a b"));
        assert!(!valid_session_name("../x"));
        assert!(!valid_session_name("a'b"));
        assert!(!valid_session_name("-e"));
    }

    #[test]
    fn shell_quote_wraps_and_escapes_single_quotes() {
        assert_eq!(shell_quote("plain"), "'plain'");
        assert_eq!(shell_quote("it's"), r#"'it'\''s'"#);
        assert_eq!(shell_quote("a b $HOME"), "'a b $HOME'");
    }

    #[test]
    fn applescript_string_escapes_quotes_and_backslashes() {
        assert_eq!(applescript_string("plain"), r#""plain""#);
        assert_eq!(applescript_string(r#"say "hi""#), r#""say \"hi\"""#);
        assert_eq!(applescript_string(r"a\b"), r#""a\\b""#);
    }

    #[test]
    fn window_title_names_project_and_session() {
        assert_eq!(window_title(ws(), "claude"), "Lookout — fixture — claude");
    }

    #[test]
    fn attach_command_runs_abduco_through_devcontainer_exec() {
        let cmd = attach_command(ws(), "claude", &["claude".to_string()]);
        assert_eq!(
            cmd,
            "exec devcontainer exec --workspace-folder \
             '/Volumes/HDD/Projects/dev_container_image/gate-m0/fixture' \
             abduco -A 'claude' 'claude'"
        );
    }

    #[test]
    fn attach_command_defaults_to_bash() {
        let cmd = attach_command(ws(), "shell", &[]);
        assert!(cmd.ends_with("abduco -A 'shell' 'bash'"), "{cmd}");
    }

    #[test]
    fn attach_command_quotes_each_argument() {
        let args = [
            "sh".to_string(),
            "-c".to_string(),
            "echo 'hi'; sleep 9".to_string(),
        ];
        let cmd = attach_command(ws(), "t", &args);
        assert!(
            cmd.ends_with(r#"'sh' '-c' 'echo '\''hi'\''; sleep 9'"#),
            "{cmd}"
        );
    }

    #[test]
    fn focus_script_matches_the_custom_title() {
        let s = focus_script("Lookout — fixture — claude");
        assert!(
            s.contains(r#"custom title of t is "Lookout — fixture — claude""#),
            "{s}"
        );
        assert!(s.contains("return \"found\""));
        assert!(s.contains("return \"missing\""));
        assert!(s.contains("considering case"), "{s}");
        assert!(s.contains("busy of t"), "{s}");
        assert!(s.contains("set miniaturized of w to false"), "{s}");
    }

    #[test]
    fn open_script_escapes_the_command_and_sets_the_title() {
        let s = open_script("T", r#"echo "x""#);
        assert!(s.contains(r#"do script "echo \"x\"""#), "{s}");
        assert!(s.contains(r#"set custom title of t to "T""#), "{s}");
        assert!(
            s.contains("set title displays custom title of t to true"),
            "{s}"
        );
    }

    #[test]
    fn list_windows_script_reports_titles_and_ttys() {
        let s = list_windows_script();
        assert!(s.contains("custom title of t"));
        assert!(s.contains("tty of t"));
    }

    #[test]
    fn both_window_loops_skip_windows_without_tabs() {
        for s in [focus_script("x"), list_windows_script()] {
            assert!(s.contains("repeat with w in (get windows)"));
            assert!(s.contains("repeat with t in my tabsOf(w)"));
            assert!(s.contains("on tabsOf(w)"));
        }
    }
}
