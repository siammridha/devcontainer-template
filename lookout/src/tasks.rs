use std::path::Path;

use crate::sessions::valid_name;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub name: String,
    pub cmd: String,
    pub icon: String,
    pub host: bool,
}

pub fn load(project: &Path) -> Result<Vec<Task>, String> {
    let path = project.join(".devcontainer/tasks.toml");
    match std::fs::read_to_string(&path) {
        Ok(text) => parse(&text).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

pub fn parse(text: &str) -> Result<Vec<Task>, String> {
    let doc: toml::Table = text
        .parse()
        .map_err(|e: toml::de::Error| e.message().to_string())?;
    let Some(tasks) = doc.get("tasks") else {
        return Ok(Vec::new());
    };
    let tasks = tasks.as_table().ok_or("tasks must be a table")?;
    tasks
        .iter()
        .map(|(name, task)| {
            if !valid_name(name) {
                return Err(format!(
                    "task name {name:?}: use letters, digits, '.', '_' or '-'"
                ));
            }
            let field = |key| task.get(key).and_then(toml::Value::as_str);
            let cmd = field("cmd").ok_or(format!("task {name} has no cmd"))?;
            let host = match task.get("host") {
                None => false,
                Some(value) => value
                    .as_bool()
                    .ok_or(format!("task {name}: host must be true or false"))?,
            };
            Ok(Task {
                name: name.clone(),
                cmd: cmd.to_string(),
                icon: field("icon").unwrap_or("terminal").to_string(),
                host,
            })
        })
        .collect()
}

pub fn symbol(icon: &str) -> &str {
    match icon {
        "sparkle" => "sparkles",
        "server" => "server.rack",
        "cog" => "gearshape",
        "check" => "checkmark.circle",
        "database" => "cylinder",
        name => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_tasks_in_file_order() {
        let text = r#"
[tasks.server]
cmd  = "python3 -m http.server 8080"
icon = "server"

[tasks.claude]
cmd  = "claude"
icon = "sparkle"

[tasks.plain]
cmd = "make"
"#;
        let tasks = parse(text).unwrap();
        let names: Vec<_> = tasks.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["server", "claude", "plain"]);
        assert_eq!(tasks[0].cmd, "python3 -m http.server 8080");
        assert_eq!(tasks[1].icon, "sparkle");
        assert_eq!(tasks[2].icon, "terminal");
    }

    #[test]
    fn no_file_or_no_tasks_table_means_no_tasks() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()), Ok(vec![]));
        assert_eq!(parse("# nothing\n"), Ok(vec![]));
    }

    #[test]
    fn loads_the_projects_tasks_file() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".devcontainer")).unwrap();
        std::fs::write(
            dir.path().join(".devcontainer/tasks.toml"),
            "[tasks.check]\ncmd = \"echo ok\"\n",
        )
        .unwrap();
        assert_eq!(load(dir.path()).unwrap()[0].name, "check");
    }

    #[test]
    fn broken_files_are_errors() {
        assert!(parse("[tasks.x\n").is_err());
        assert!(
            parse("[tasks.x]\nicon = \"cog\"\n")
                .unwrap_err()
                .contains("no cmd")
        );
        assert!(parse("[tasks.\"a b\"]\ncmd = \"x\"\n").is_err());
        assert!(parse("tasks = 3\n").is_err());
    }

    #[test]
    fn host_defaults_to_false() {
        assert!(!parse("[tasks.a]\ncmd = \"x\"\n").unwrap()[0].host);
    }

    #[test]
    fn host_true_parses() {
        assert!(parse("[tasks.a]\ncmd = \"x\"\nhost = true\n").unwrap()[0].host);
    }

    #[test]
    fn host_must_be_bool() {
        assert_eq!(
            parse("[tasks.a]\ncmd = \"x\"\nhost = \"yes\"\n"),
            Err("task a: host must be true or false".to_string())
        );
    }

    #[test]
    fn demo_icons_map_to_sf_symbols() {
        assert_eq!(symbol("sparkle"), "sparkles");
        assert_eq!(symbol("server"), "server.rack");
        assert_eq!(symbol("cog"), "gearshape");
        assert_eq!(symbol("flask"), "flask");
        assert_eq!(symbol("check"), "checkmark.circle");
        assert_eq!(symbol("database"), "cylinder");
        assert_eq!(symbol("globe"), "globe");
        assert_eq!(symbol("terminal"), "terminal");
    }

    #[test]
    fn other_icons_are_used_as_sf_symbol_names() {
        assert_eq!(symbol("play"), "play");
        assert_eq!(symbol("hammer"), "hammer");
        assert_eq!(symbol("play.fill"), "play.fill");
    }
}
