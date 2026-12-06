use std::path::Path;
use std::process::{Command, Stdio};

pub fn login_shell_path() -> Option<String> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_string());
    let out = Command::new(shell)
        .args(["-l", "-c", "printenv PATH"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn child_path(login_path: Option<&str>, fallback: &str, home: &Path) -> String {
    // Login profiles can print to stdout; PATH is the last line.
    let base = login_path
        .and_then(|out| out.lines().map(str::trim).rfind(|l| !l.is_empty()))
        .filter(|p| !p.is_empty())
        .unwrap_or(fallback);
    let kiri = home.join(".kiri/bin").to_string_lossy().into_owned();
    if base.split(':').any(|dir| dir == kiri) {
        base.to_string()
    } else {
        format!("{kiri}:{base}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: &str = "/Users/me";

    #[test]
    fn uses_the_login_shell_path_with_kiri_first() {
        assert_eq!(
            child_path(
                Some("/opt/homebrew/bin:/usr/bin\n"),
                "/usr/bin",
                Path::new(HOME)
            ),
            "/Users/me/.kiri/bin:/opt/homebrew/bin:/usr/bin"
        );
    }

    #[test]
    fn falls_back_when_the_login_shell_gave_nothing() {
        assert_eq!(
            child_path(None, "/usr/bin:/bin", Path::new(HOME)),
            "/Users/me/.kiri/bin:/usr/bin:/bin"
        );
        assert_eq!(
            child_path(Some("  "), "/usr/bin", Path::new(HOME)),
            "/Users/me/.kiri/bin:/usr/bin"
        );
    }

    #[test]
    fn ignores_profile_output_before_the_path() {
        assert_eq!(
            child_path(Some("Welcome!\n/usr/bin:/bin\n"), "", Path::new(HOME)),
            "/Users/me/.kiri/bin:/usr/bin:/bin"
        );
    }

    #[test]
    fn does_not_add_kiri_twice() {
        assert_eq!(
            child_path(Some("/usr/bin:/Users/me/.kiri/bin"), "", Path::new(HOME)),
            "/usr/bin:/Users/me/.kiri/bin"
        );
    }
}
