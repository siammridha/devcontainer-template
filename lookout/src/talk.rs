use std::path::Path;

use serde_json::Value;

use crate::container::Cmd;
use crate::markdown::{self, Block, Run};
use crate::sessions;

// Prints each new assistant line of the newest session file; the other lines carry whole tool results.
// Killing devcontainer on the Mac leaves the script running in the container, so it ends when its input closes.
const FOLLOW: &str = r#"
exec 3<&0
{ cat <&3; kill $$; } >/dev/null 2>&1 &
d="${CLAUDE_CONFIG_DIR:-$HOME/.claude}/projects"
known=$(ls "$d"/*/*.jsonl 2>/dev/null); f=; n=0
while :; do
  g=$(ls -t "$d"/*/*.jsonl 2>/dev/null | head -n 1)
  if [ -n "$g" ]; then
    s=$(wc -c < "$g")
    if [ "$g" != "$f" ]; then
      f=$g
      case "$known" in *"$g"*) n=$s ;; *) n=0; known="$known $g" ;; esac
    fi
    if [ "$s" -gt "$n" ] && [ -z "$(tail -c +$((n + 1)) "$f" | head -c $((s - n)) | tail -c 1)" ]; then
      tail -c +$((n + 1)) "$f" | head -c $((s - n)) | grep '"type":"assistant"'
      n=$s
    fi
  fi
  echo || exit
  sleep 1
done"#;

pub fn follow_cmd(workspace: &Path) -> Cmd {
    sessions::exec(workspace, &["sh", "-c", FOLLOW])
}

/// The row where Claude Code's prompt box starts: the line drawn above the last ❯.
pub fn prompt_top(screen: &str) -> Option<usize> {
    let prompt = screen
        .lines()
        .enumerate()
        .filter(|(_, line)| line.starts_with('❯'))
        .last()?;
    Some(prompt.0.saturating_sub(1))
}

pub fn message(line: &str) -> Option<String> {
    let entry: Value = serde_json::from_str(line).ok()?;
    if entry["type"] != "assistant" || entry["isSidechain"] == true {
        return None;
    }
    let text = entry["message"]["content"]
        .as_array()?
        .iter()
        .filter(|part| part["type"] == "text")
        .filter_map(|part| part["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    Some(spoken(&text)).filter(|text| !text.is_empty())
}

pub fn spoken(reply: &str) -> String {
    markdown::blocks(reply)
        .iter()
        .filter_map(|block| match block {
            Block::Heading { runs, .. }
            | Block::Paragraph { runs, .. }
            | Block::Item { runs, .. } => Some(plain(runs)),
            Block::Table { header, rows } => Some(
                std::iter::once(header)
                    .chain(rows)
                    .map(|row| row.iter().map(|c| plain(c)).collect::<Vec<_>>().join(", "))
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
            Block::Code { .. } | Block::Rule | Block::Html(_) => None,
        })
        .filter(|text| !text.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn plain(runs: &[Run]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Write;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Duration;

    use super::*;
    use crate::container::Follow;

    const WAIT: Duration = Duration::from_secs(10);

    fn entry(content: &str, sidechain: bool) -> String {
        format!(
            r#"{{"type":"assistant","isSidechain":{sidechain},"message":{{"role":"assistant","content":{content}}}}}"#
        )
    }

    fn says(text: &str) -> String {
        entry(&format!(r#"[{{"type":"text","text":"{text}"}}]"#), false)
    }

    struct Watch {
        _dir: tempfile::TempDir,
        project: std::path::PathBuf,
        lines: Receiver<String>,
        ended: Receiver<()>,
        follow: Follow,
    }

    impl Watch {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let project = dir.path().join("projects/p");
            fs::create_dir_all(&project).unwrap();
            fs::write(project.join("old.jsonl"), says("Old.") + "\n").unwrap();
            let config = format!("CLAUDE_CONFIG_DIR={}", dir.path().display());
            let (send_line, lines) = channel();
            let (send_end, ended) = channel();
            let follow = Cmd::new("env", &[&config, "sh", "-c", FOLLOW])
                .follow(
                    move |line| {
                        let _ = send_line.send(line.trim().to_string());
                    },
                    move || {
                        let _ = send_end.send(());
                    },
                )
                .unwrap();
            assert_eq!(lines.recv_timeout(WAIT).unwrap(), "");
            Watch {
                _dir: dir,
                project,
                lines,
                ended,
                follow,
            }
        }

        fn next(&self) -> String {
            loop {
                let line = self.lines.recv_timeout(WAIT).unwrap();
                if !line.is_empty() {
                    return line;
                }
            }
        }
    }

    #[test]
    fn the_prompt_box_starts_above_the_last_arrow() {
        let screen = "❯ Hi\n\n● Hello\n\n────\n❯\u{a0}Try this\n  more\n────\n  ⏸ manual";
        assert_eq!(prompt_top(screen), Some(4));
        assert_eq!(prompt_top("❯"), Some(0));
        assert_eq!(prompt_top("  ❯ 1. Yes\n  2. No"), None);
        assert_eq!(prompt_top(""), None);
    }

    #[test]
    fn takes_the_text_of_a_message() {
        assert_eq!(
            message(&says("Let me **check**.")),
            Some("Let me check.".into())
        );
        let two = r#"[{"type":"text","text":"One."},{"type":"text","text":"Two."}]"#;
        assert_eq!(message(&entry(two, false)), Some("One.\nTwo.".into()));
    }

    #[test]
    fn skips_a_message_with_nothing_to_say() {
        let quiet = [
            entry(r#"[{"type":"thinking","thinking":"hmm"}]"#, false),
            entry(r#"[{"type":"tool_use","name":"Bash"}]"#, false),
            entry(r#"[{"type":"text","text":"```\nls\n```"}]"#, false),
            entry(r#"[{"type":"text","text":"Agent."}]"#, true),
            r#"{"type":"user","message":{"content":"Hi"}}"#.to_string(),
            "not json".to_string(),
            String::new(),
        ];
        for line in quiet {
            assert_eq!(message(&line), None, "{line}");
        }
    }

    #[test]
    fn follows_only_new_messages() {
        let watch = Watch::new();
        let mut file = fs::OpenOptions::new()
            .append(true)
            .open(watch.project.join("old.jsonl"))
            .unwrap();
        writeln!(file, r#"{{"type":"user"}}"#).unwrap();
        writeln!(file, "{}", says("First.")).unwrap();
        writeln!(file, "{}", says("Second.")).unwrap();
        assert_eq!(watch.next(), says("First."));
        assert_eq!(watch.next(), says("Second."));
    }

    #[test]
    fn follows_a_new_session_file() {
        let watch = Watch::new();
        fs::write(watch.project.join("new.jsonl"), says("New.") + "\n").unwrap();
        assert_eq!(watch.next(), says("New."));
    }

    #[test]
    fn dropping_follow_ends_the_command() {
        let watch = Watch::new();
        drop(watch.follow);
        watch.ended.recv_timeout(WAIT).unwrap();
    }

    #[test]
    fn speaks_without_markdown_marks_or_code() {
        let reply = "# Title\n\nSome **bold** and `code` here.\n\n- one\n- two\n\n```rust\nfn main() {}\n```\n\n---\n\n| a | b |\n|---|---|\n| 1 | 2 |\n";
        assert_eq!(
            spoken(reply),
            "Title\nSome bold and code here.\none\ntwo\na, b\n1, 2"
        );
    }
}
