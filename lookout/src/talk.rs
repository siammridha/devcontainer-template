use std::path::Path;

use serde_json::Value;

use crate::container::Cmd;
use crate::markdown::{self, Block, Run};
use crate::sessions;

// Only assistant lines: the other lines carry whole tool results and can be megabytes.
const LAST_REPLY: &str = r#"f=$(ls -t "${CLAUDE_CONFIG_DIR:-$HOME/.claude}"/projects/*/*.jsonl 2>/dev/null | head -n 1); [ -n "$f" ] && grep '"type":"assistant"' "$f" | tail -n 20"#;

// Claude Code shows a spinner at the start of the title while it works and ✳ once it waits for you.
pub fn turn_ended(before: &str, after: &str) -> bool {
    let idle = |title: &str| title.starts_with('✳');
    !before.is_empty() && !idle(before) && idle(after)
}

pub fn last_reply_cmd(workspace: &Path) -> Cmd {
    sessions::exec(workspace, &["sh", "-c", LAST_REPLY])
}

#[derive(Debug, PartialEq, Eq)]
pub struct Reply {
    pub id: String,
    pub text: String,
}

pub fn last_reply(stdout: &str) -> Option<Reply> {
    let entries: Vec<Value> = stdout
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .filter(|e: &Value| e["type"] == "assistant" && e["isSidechain"] != true)
        .collect();
    let id = entries
        .iter()
        .rev()
        .find(|e| !texts(e).is_empty())
        .and_then(|e| e["message"]["id"].as_str())?;
    let text = entries
        .iter()
        .filter(|e| e["message"]["id"] == id)
        .flat_map(texts)
        .collect::<Vec<_>>()
        .join("\n\n");
    Some(Reply {
        id: id.to_string(),
        text,
    })
}

fn texts(entry: &Value) -> Vec<&str> {
    entry["message"]["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|part| part["type"] == "text")
        .filter_map(|part| part["text"].as_str())
        .collect()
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
    use super::*;

    fn entry(id: &str, content: &str, sidechain: bool) -> String {
        format!(
            r#"{{"type":"assistant","isSidechain":{sidechain},"message":{{"id":"{id}","role":"assistant","content":{content}}}}}"#
        )
    }

    #[test]
    fn a_turn_ends_when_the_spinner_becomes_the_star() {
        assert!(turn_ended("⠂ Fix the bug", "✳ Fix the bug"));
        assert!(!turn_ended("", "✳ Claude Code"));
        assert!(!turn_ended("✳ Claude Code", "✳ Fix the bug"));
        assert!(!turn_ended("✳ Fix the bug", "⠐ Fix the bug"));
        assert!(!turn_ended("⠂ Fix the bug", "⠐ Fix the bug"));
    }

    #[test]
    fn takes_the_text_of_the_last_reply() {
        let out = [
            entry("m1", r#"[{"type":"text","text":"Let me check."}]"#, false),
            entry("m1", r#"[{"type":"tool_use","name":"Bash"}]"#, false),
            entry("m2", r#"[{"type":"thinking","thinking":"hmm"}]"#, false),
            entry("m2", r#"[{"type":"text","text":"Done."}]"#, false),
        ]
        .join("\n");
        assert_eq!(
            last_reply(&out),
            Some(Reply {
                id: "m2".into(),
                text: "Done.".into()
            })
        );
    }

    #[test]
    fn skips_subagents_and_replies_without_text() {
        let out = [
            entry("m1", r#"[{"type":"text","text":"Main."}]"#, false),
            entry("m2", r#"[{"type":"text","text":"Agent."}]"#, true),
            entry("m3", r#"[{"type":"tool_use","name":"Read"}]"#, false),
        ]
        .join("\n");
        assert_eq!(last_reply(&out).map(|r| r.text), Some("Main.".into()));
    }

    #[test]
    fn joins_text_parts_of_one_reply() {
        let out = entry(
            "m1",
            r#"[{"type":"text","text":"One."},{"type":"text","text":"Two."}]"#,
            false,
        );
        assert_eq!(
            last_reply(&out).map(|r| r.text),
            Some("One.\n\nTwo.".into())
        );
    }

    #[test]
    fn nothing_without_a_reply() {
        assert_eq!(last_reply(""), None);
        assert_eq!(last_reply("not json\n"), None);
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
