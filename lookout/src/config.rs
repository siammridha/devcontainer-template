use std::collections::HashSet;
use std::path::Path;

use serde_json::Value;

pub const CONFIG_FILE: &str = ".devcontainer/devcontainer.json";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppPort {
    pub host: u16,
    pub container: u16,
    pub text: String,
}

impl AppPort {
    fn with_host(&self, host: u16) -> String {
        let parts: Vec<&str> = self.text.split(':').collect();
        match parts.as_slice() {
            [ip, _, _] => format!("{ip}:{host}:{}", self.container),
            _ => format!("{host}:{}", self.container),
        }
    }
}

pub fn read(project: &Path) -> Result<Value, String> {
    let path = project.join(CONFIG_FILE);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{CONFIG_FILE}: {e}"))?;
    parse(&text)
}

pub fn parse(text: &str) -> Result<Value, String> {
    serde_json::from_str(&strip_jsonc(text)).map_err(|e| format!("{CONFIG_FILE}: {e}"))
}

fn strip_jsonc(text: &str) -> String {
    let without_comments = strip_comments(text);
    strip_trailing_commas(&without_comments)
}

fn strip_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            match c {
                '\\' => out.extend(chars.next()),
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                in_string = true;
                out.push(c);
            }
            ('/', Some('/')) => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            ('/', Some('*')) => {
                chars.next();
                let mut last = ' ';
                for c in chars.by_ref() {
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
                out.push(' ');
            }
            _ => out.push(c),
        }
    }
    out
}

fn strip_trailing_commas(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut in_string = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if in_string {
            out.push(c);
            match c {
                '\\' => {
                    i += 1;
                    out.extend(chars.get(i));
                }
                '"' => in_string = false,
                _ => {}
            }
        } else if c == '"' {
            in_string = true;
            out.push(c);
        } else if c == ',' {
            let next = chars[i + 1..].iter().find(|c| !c.is_whitespace());
            if !matches!(next, Some('}' | ']')) {
                out.push(c);
            }
        } else {
            out.push(c);
        }
        i += 1;
    }
    out
}

fn entries(config: &Value) -> Vec<&Value> {
    match config.get("appPort") {
        Some(Value::Array(list)) => list.iter().collect(),
        Some(one) => vec![one],
        None => Vec::new(),
    }
}

pub fn app_ports(config: &Value) -> Vec<AppPort> {
    entries(config).into_iter().filter_map(app_port).collect()
}

fn app_port(entry: &Value) -> Option<AppPort> {
    let text = match entry {
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        _ => return None,
    };
    let numbers: Vec<&str> = text.split(':').collect();
    let (host, container) = match numbers.as_slice() {
        [port] => (*port, *port),
        [host, container] | [_, host, container] => (*host, *container),
        _ => return None,
    };
    Some(AppPort {
        host: host.parse().ok()?,
        container: container.parse().ok()?,
        text,
    })
}

pub fn remap(ports: &[AppPort], taken: impl Fn(u16) -> bool) -> Vec<u16> {
    let mut used: HashSet<u16> = ports.iter().map(|p| p.host).collect();
    let mut chosen: HashSet<u16> = HashSet::new();
    ports
        .iter()
        .map(|port| {
            let mut host = port.host;
            if taken(host) || chosen.contains(&host) {
                host = (host.saturating_add(1)..=u16::MAX)
                    .find(|&p| !taken(p) && !used.contains(&p))
                    .unwrap_or(port.host);
            }
            chosen.insert(host);
            used.insert(host);
            host
        })
        .collect()
}

pub fn with_hosts(config: &Value, hosts: &[u16]) -> String {
    let mut hosts = hosts.iter();
    let list = entries(config)
        .into_iter()
        .map(|entry| match app_port(entry) {
            Some(port) => hosts.next().map_or_else(
                || entry.clone(),
                |&host| Value::String(port.with_host(host)),
            ),
            None => entry.clone(),
        })
        .collect();
    let mut config = config.clone();
    if let Value::Object(map) = &mut config {
        map.insert("appPort".to_string(), Value::Array(list));
    }
    serde_json::to_string_pretty(&config).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ports(text: &str) -> Vec<AppPort> {
        app_ports(&parse(text).unwrap())
    }

    fn port(host: u16, container: u16, text: &str) -> AppPort {
        AppPort {
            host,
            container,
            text: text.to_string(),
        }
    }

    #[test]
    fn app_port_forms() {
        assert_eq!(ports(r#"{"appPort": 3000}"#), [port(3000, 3000, "3000")]);
        assert_eq!(
            ports(r#"{"appPort": "18080:8080"}"#),
            [port(18080, 8080, "18080:8080")]
        );
        assert_eq!(
            ports(r#"{"appPort": "127.0.0.1:18080:8080"}"#),
            [port(18080, 8080, "127.0.0.1:18080:8080")]
        );
        assert_eq!(
            ports(r#"{"appPort": [3000, "4000", "18080:8080", "x:y", true]}"#),
            [
                port(3000, 3000, "3000"),
                port(4000, 4000, "4000"),
                port(18080, 8080, "18080:8080")
            ]
        );
    }

    #[test]
    fn no_app_port_is_no_ports() {
        assert_eq!(ports(r#"{"image": "alpine"}"#), []);
    }

    #[test]
    fn comments_are_skipped_but_not_inside_strings() {
        let text = r#"// top
        {
            /* block
               comment */ "image": "http://example.com/a", // after
            "appPort": ["18080:8080"] /* end */
        }"#;
        let config = parse(text).unwrap();
        assert_eq!(config["image"], "http://example.com/a");
        assert_eq!(app_ports(&config), [port(18080, 8080, "18080:8080")]);
    }

    #[test]
    fn trailing_commas_are_allowed() {
        let text = "{\"appPort\": [3000, 4000,\n],\n \"name\": \"a, ]\",\n}";
        let config = parse(text).unwrap();
        assert_eq!(config["name"], "a, ]");
        assert_eq!(app_ports(&config).len(), 2);
    }

    #[test]
    fn escaped_quotes_stay_in_strings() {
        let config = parse(r#"{"name": "say \"hi\" // not a comment"}"#).unwrap();
        assert_eq!(config["name"], r#"say "hi" // not a comment"#);
    }

    #[test]
    fn a_broken_file_is_an_error() {
        let err = parse("{\"appPort\": }").unwrap_err();
        assert!(err.starts_with(CONFIG_FILE), "{err}");
    }

    #[test]
    fn read_finds_the_config_in_the_project() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read(dir.path()).is_err());
        std::fs::create_dir(dir.path().join(".devcontainer")).unwrap();
        std::fs::write(dir.path().join(CONFIG_FILE), "{\"appPort\": 1} // x").unwrap();
        assert_eq!(app_ports(&read(dir.path()).unwrap()), [port(1, 1, "1")]);
    }

    #[test]
    fn remap_keeps_free_ports() {
        let list = [port(18080, 8080, "18080:8080")];
        assert_eq!(remap(&list, |_| false), [18080]);
    }

    #[test]
    fn remap_moves_a_taken_port_to_the_next_free_one() {
        let list = [port(18080, 8080, "18080:8080")];
        assert_eq!(remap(&list, |p| p == 18080), [18081]);
        assert_eq!(remap(&list, |p| p == 18080 || p == 18081), [18082]);
    }

    #[test]
    fn remap_skips_ports_this_config_uses_or_already_picked() {
        let list = [port(3000, 3000, "3000"), port(3001, 3001, "3001")];
        assert_eq!(remap(&list, |p| p == 3000), [3002, 3001]);
        let same = [port(3000, 1, "3000:1"), port(3000, 2, "3000:2")];
        assert_eq!(remap(&same, |_| false), [3000, 3001]);
    }

    #[test]
    fn the_override_keeps_other_keys_and_the_ip() {
        let config =
            parse(r#"{"image": "alpine", "appPort": [3000, "127.0.0.1:18080:8080"]}"#).unwrap();
        let json: Value = serde_json::from_str(&with_hosts(&config, &[3001, 18081])).unwrap();
        assert_eq!(json["image"], "alpine");
        assert_eq!(
            json["appPort"],
            serde_json::json!(["3001:3000", "127.0.0.1:18081:8080"])
        );
    }

    #[test]
    fn the_override_keeps_entries_it_cannot_read() {
        let config =
            parse(r#"{"appPort": ["5000-5002:5000-5002", "18080:8080", "[::1]:3000:3000"]}"#)
                .unwrap();
        let json: Value = serde_json::from_str(&with_hosts(&config, &[18081])).unwrap();
        assert_eq!(
            json["appPort"],
            serde_json::json!(["5000-5002:5000-5002", "18081:8080", "[::1]:3000:3000"])
        );
    }
}
