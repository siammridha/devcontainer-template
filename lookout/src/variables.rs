use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::{PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

const SECURITY: &str = "/usr/bin/security";
const SERVICE: &str = "Lookout environment";
// `security -i` cuts a longer line in two and runs the rest as another command.
const LONGEST_LINE: usize = 4095;
const NOT_FOUND: i32 = 44;

#[derive(Clone, PartialEq, Eq)]
pub struct Variable {
    pub name: String,
    pub value: Value,
}

#[derive(Clone, PartialEq, Eq)]
pub enum Value {
    Plain(String),
    /// None when the Keychain did not give it.
    Secret(Option<String>),
}

static VARIABLES: RwLock<Vec<Variable>> = RwLock::new(Vec::new());

pub fn list() -> Vec<Variable> {
    read().clone()
}

/// What the caller keeps between launches: NAME=value, or only NAME for a secret.
pub fn entries() -> Vec<String> {
    let entry = |v: &Variable| match &v.value {
        Value::Plain(value) => format!("{}={value}", v.name),
        Value::Secret(_) => v.name.clone(),
    };
    read().iter().map(entry).collect()
}

pub fn load(entries: impl IntoIterator<Item = String>) {
    let mut loaded = Vec::new();
    for entry in entries {
        match entry.split_once('=') {
            Some((name, value)) => put(&mut loaded, name, Value::Plain(value.to_string())),
            None => put(&mut loaded, &entry, Value::Secret(from_keychain(&entry))),
        }
    }
    *write() = loaded;
}

pub fn save(name: &str, value: &str, secret: bool) -> Result<(), String> {
    checked(name, value)?;
    let value = value.to_string();
    let value = if secret {
        add_to_keychain(name, &value)?;
        Value::Secret(Some(value))
    } else {
        if is_secret(name) {
            delete_from_keychain(name)?;
        }
        Value::Plain(value)
    };
    put(&mut write(), name, value);
    Ok(())
}

pub fn remove(name: &str) -> Result<(), String> {
    if is_secret(name) {
        delete_from_keychain(name)?;
    }
    write().retain(|v| v.name != name);
    Ok(())
}

fn is_secret(name: &str) -> bool {
    read()
        .iter()
        .any(|v| v.name == name && matches!(v.value, Value::Secret(_)))
}

fn from_keychain(name: &str) -> Option<String> {
    let out = Command::new(SECURITY)
        .args(["find-generic-password", "-s", SERVICE, "-a", name, "-w"])
        .stdin(Stdio::null())
        .output()
        .ok()
        .filter(|out| out.status.success())?;
    stored_value(&String::from_utf8_lossy(&out.stdout))
}

fn add_to_keychain(name: &str, value: &str) -> Result<(), String> {
    let line = add_line(name, value)?;
    // Through stdin, because every process on the Mac can read another's arguments.
    let mut child = Command::new(SECURITY)
        .arg("-i")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{SECURITY}: {e}"))?;
    let mut input = child.stdin.take().expect("stdin is piped");
    let sent = input.write_all(line.as_bytes());
    drop(input);
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(refused(&out.stderr));
    }
    sent.map_err(|e| e.to_string())
}

fn delete_from_keychain(name: &str) -> Result<(), String> {
    let out = Command::new(SECURITY)
        .args(["delete-generic-password", "-s", SERVICE, "-a", name])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{SECURITY}: {e}"))?;
    if !out.status.success() && out.status.code() != Some(NOT_FOUND) {
        return Err(refused(&out.stderr));
    }
    Ok(())
}

pub fn passed_to(program: &str) -> Vec<(String, String)> {
    if program != "devcontainer" {
        return Vec::new();
    }
    let with_value = |v: &Variable| match &v.value {
        Value::Plain(value) | Value::Secret(Some(value)) => Some((v.name.clone(), value.clone())),
        Value::Secret(None) => None,
    };
    read().iter().filter_map(with_value).collect()
}

fn read() -> RwLockReadGuard<'static, Vec<Variable>> {
    VARIABLES.read().unwrap_or_else(PoisonError::into_inner)
}

fn write() -> RwLockWriteGuard<'static, Vec<Variable>> {
    VARIABLES.write().unwrap_or_else(PoisonError::into_inner)
}

fn refused(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    format!("Keychain: {}", text.lines().next().unwrap_or("no reason"))
}

fn checked(name: &str, value: &str) -> Result<(), String> {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '_';
    if name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit()) || !name.chars().all(plain)
    {
        return Err(
            "A name uses only letters, digits and _, and does not start with a digit.".to_string(),
        );
    }
    if name == "PATH" {
        return Err("Lookout sets PATH itself.".to_string());
    }
    if value.is_empty() {
        return Err("Type a value.".to_string());
    }
    if value.contains('\0') {
        return Err("The value has a character a variable can't hold.".to_string());
    }
    Ok(())
}

fn put(list: &mut Vec<Variable>, name: &str, value: Value) {
    list.retain(|v| v.name != name);
    let at = list.partition_point(|v| v.name.as_str() < name);
    let name = name.to_string();
    list.insert(at, Variable { name, value });
}

// JSON with only printable ASCII, because `security` prints any other value as hex.
fn add_line(name: &str, value: &str) -> Result<String, String> {
    let json = serde_json::to_string(value).map_err(|e| e.to_string())?;
    let mut quoted = String::new();
    for c in json.chars() {
        match c {
            '"' | '\\' => quoted.extend(['\\', c]),
            ' '..='~' => quoted.push(c),
            _ => {
                for unit in c.encode_utf16(&mut [0; 2]) {
                    quoted.push_str(&format!("\\\\u{unit:04x}"));
                }
            }
        }
    }
    let line = format!("add-generic-password -U -s \"{SERVICE}\" -a {name} -w \"{quoted}\"\n");
    if line.len() > LONGEST_LINE {
        return Err(
            "The value is too long. The limit for a secret is about 4000 characters.".to_string(),
        );
    }
    Ok(line)
}

fn stored_value(printed: &str) -> Option<String> {
    serde_json::from_str(printed).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::container::Cmd;

    fn plain(name: &str, value: &str) -> Variable {
        Variable {
            name: name.to_string(),
            value: Value::Plain(value.to_string()),
        }
    }

    fn secret(name: &str, value: Option<&str>) -> Variable {
        Variable {
            name: name.to_string(),
            value: Value::Secret(value.map(str::to_string)),
        }
    }

    // The container has no /usr/bin/security, so any use of the Keychain fails here.
    #[cfg(target_os = "linux")]
    #[test]
    fn only_a_secret_uses_the_keychain() {
        assert_eq!(save("PLAIN", "1", false), Ok(()));
        assert!(save("TOKEN", "1", true).is_err());
        assert!(list() == [plain("PLAIN", "1")]);
        assert_eq!(remove("PLAIN"), Ok(()));
        assert!(list().is_empty());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_secret_stays_when_the_keychain_cannot_delete_it() {
        *write() = vec![secret("TOKEN", Some("1"))];
        assert!(save("TOKEN", "2", false).is_err());
        assert!(remove("TOKEN").is_err());
        assert!(list() == [secret("TOKEN", Some("1"))]);
    }

    #[test]
    fn a_secret_is_kept_by_name_only_and_a_plain_value_reads_back() {
        *write() = vec![plain("A", "x=1 \n é"), secret("TOKEN", Some("hidden"))];
        let kept = entries();
        assert_eq!(kept, ["A=x=1 \n é", "TOKEN"]);
        load(kept.into_iter().take(1));
        assert!(list() == [plain("A", "x=1 \n é")]);
    }

    #[test]
    fn only_devcontainer_gets_the_variables_that_have_a_value() {
        *VARIABLES.write().unwrap() = vec![
            plain("MODE", "dev"),
            secret("TOKEN", Some("a b")),
            secret("LOST", None),
        ];
        let envs = |program| {
            let cmd = Cmd::new(program, &[]).command();
            cmd.get_envs()
                .map(|(k, v)| (k.to_owned(), v.unwrap().to_owned()))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            envs("devcontainer"),
            [
                ("MODE".into(), "dev".into()),
                ("TOKEN".into(), "a b".into())
            ]
        );
        assert_eq!(envs("docker"), []);
    }

    #[test]
    fn names_must_work_in_a_shell_and_path_is_lookouts_own() {
        for name in ["TOKEN", "_a1", "gh_token"] {
            assert_eq!(checked(name, "x"), Ok(()), "{name}");
        }
        for name in ["", "1A", "A-B", "A B", "A\"", "É", "PATH"] {
            assert!(checked(name, "x").is_err(), "{name}");
        }
        assert!(checked("TOKEN", "").is_err());
        assert!(checked("TOKEN", "a\0b").is_err());
    }

    #[test]
    fn the_same_name_replaces_the_value_and_the_list_is_sorted() {
        let mut list = vec![];
        for (name, value) in [("B", "1"), ("A", "2"), ("B", "3")] {
            put(&mut list, name, Value::Plain(value.to_string()));
        }
        assert!(list == [plain("A", "2"), plain("B", "3")]);
    }

    #[test]
    fn the_line_quotes_the_value_for_security() {
        assert_eq!(
            add_line("TOKEN", r#"a "b" \ é"#).unwrap(),
            concat!(
                r#"add-generic-password -U -s "Lookout environment" -a TOKEN -w "#,
                r#""\"a \\\"b\\\" \\\\ \\u00e9\"""#,
                "\n"
            )
        );
    }

    #[test]
    fn a_value_that_makes_the_line_too_long_is_refused() {
        let fixed = add_line("TOKEN", "").unwrap().len();
        let longest = "a".repeat(LONGEST_LINE - fixed);
        assert_eq!(add_line("TOKEN", &longest).unwrap().len(), LONGEST_LINE);
        assert!(add_line("TOKEN", &format!("{longest}a")).is_err());
    }

    #[test]
    fn a_stored_value_reads_back_as_it_was() {
        for value in ["plain", "a \"b\" \\ $x 'q' #", "é 🙂\n\t\u{7f}"] {
            let line = add_line("T", value).unwrap();
            assert!(line.trim_end().bytes().all(|b| (b' '..=b'~').contains(&b)));
            let quoted = line.split_once("-w ").unwrap().1.trim_end();
            // `security` takes the outer quotes off and one backslash from each pair.
            let printed: String = serde_json::from_str(quoted).unwrap();
            assert_eq!(
                stored_value(&format!("{printed}\n")).as_deref(),
                Some(value)
            );
        }
        assert_eq!(stored_value("not json"), None);
    }
}
