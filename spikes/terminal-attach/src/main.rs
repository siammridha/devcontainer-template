use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use terminal_attach::{
    attach_command, focus_script, list_windows_script, open_script, valid_session_name,
    window_title,
};

const USAGE: &str = "usage:
  terminal-attach attach <workspace-folder> <session> [command...]
  terminal-attach focus <workspace-folder> <session>
  terminal-attach sessions <workspace-folder>
  terminal-attach windows";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["attach", ws, session, command @ ..] => {
            let command: Vec<String> = command.iter().map(|s| s.to_string()).collect();
            attach(&workspace(ws), session, &command)
        }
        ["focus", ws, session] => focus(&workspace(ws), session).map(|found| {
            println!(
                "{}",
                if found {
                    "focused"
                } else {
                    "no window with that title"
                }
            );
        }),
        ["sessions", ws] => sessions(&workspace(ws)),
        ["windows"] => run_script(&list_windows_script()).map(|out| print!("{out}")),
        _ => Err(USAGE.to_string()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn workspace(arg: &str) -> PathBuf {
    std::fs::canonicalize(arg).unwrap_or_else(|_| PathBuf::from(arg))
}

fn attach(ws: &Path, session: &str, command: &[String]) -> Result<(), String> {
    if focus(ws, session)? {
        println!("focused the existing window");
        return Ok(());
    }
    let title = window_title(ws, session);
    run_script(&open_script(&title, &attach_command(ws, session, command)))?;
    println!("opened \"{title}\"");
    Ok(())
}

fn focus(ws: &Path, session: &str) -> Result<bool, String> {
    if !valid_session_name(session) {
        return Err(format!(
            "bad session name {session:?}: use letters, digits, '.', '_' or '-'"
        ));
    }
    Ok(run_script(&focus_script(&window_title(ws, session)))? == "found")
}

fn sessions(ws: &Path) -> Result<(), String> {
    let status = Command::new("devcontainer")
        .arg("exec")
        .arg("--workspace-folder")
        .arg(ws)
        .arg("abduco")
        .status()
        .map_err(|e| format!("could not run devcontainer: {e}"))?;
    // abduco exits 1 when it lists no sessions.
    if status.success() || status.code() == Some(1) {
        Ok(())
    } else {
        Err(format!("devcontainer exec abduco failed: {status}"))
    }
}

#[cfg(target_os = "macos")]
fn run_script(source: &str) -> Result<String, String> {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{AllocAnyThread, msg_send};
    use objc2_foundation::{NSAppleEventDescriptor, NSAppleScript, NSDictionary, NSString};

    let source = NSString::from_str(source);
    let script = NSAppleScript::initWithSource(NSAppleScript::alloc(), &source)
        .ok_or("could not create the AppleScript")?;
    let mut error: Option<Retained<NSDictionary<NSString, AnyObject>>> = None;
    // The generated binding panics when the script fails and returns nil, hiding the error.
    let result: Option<Retained<NSAppleEventDescriptor>> =
        unsafe { msg_send![&script, executeAndReturnError: Some(&mut error)] };
    match (result, error) {
        (_, Some(error)) => Err(format!("AppleScript failed: {}", error.description())),
        (None, None) => Err("AppleScript failed without an error message".to_string()),
        (Some(result), None) => Ok(result
            .stringValue()
            .map(|s| s.to_string())
            .unwrap_or_default()),
    }
}

#[cfg(not(target_os = "macos"))]
fn run_script(_source: &str) -> Result<String, String> {
    Err("terminal-attach drives Terminal.app and runs only on macOS".to_string())
}
