use std::path::Path;

use serde_json::{Value, json};

use crate::container::Cmd;
use crate::markdown::{self, Block, Run};
use crate::sessions;

pub const NOT_READY: &str = "not ready";

// Opening a pipe with `<>` never waits for a reader, so a dead one can't hold up Claude.
const HOOK: &str =
    r#"x=$(cat); for f in DIR/*; do [ -p "$f" ] && printf "%s\n" "$x" 1<> "$f"; done; true"#;

// Killing devcontainer on the Mac leaves the script running in the container, so it ends when its input closes.
// The empty lines end the first `cat` when nothing reads its output any more.
const FOLLOW: &str = r#"
[ -d "$1" ] || { echo "$2"; exit; }
for f in "$1"/*; do kill -0 "${f##*/}" 2>/dev/null || rm -f "$f"; done
f=$1/$$
mkfifo "$f" || exit
exec 3<&0 4<> "$f"
cat <&4 3<&- & t=$!
cat <&3 >/dev/null 2>&1 & c=$!
while kill -0 $t && kill -0 $c; do echo >&4; sleep 1; done 2>/dev/null
kill $t $c 2>/dev/null
rm -f "$f""#;

fn feed_dir(session: &str) -> String {
    format!("/tmp/lookout-talk/{session}")
}

fn settings(dir: &str) -> String {
    let hook = json!({ "type": "command", "command": HOOK.replace("DIR", dir) });
    json!({ "hooks": { "MessageDisplay": [{ "hooks": [hook] }] } }).to_string()
}

/// The session's command, with `claude` passing on its text while it writes.
pub fn session_cmd(session: &str, cmd: &str) -> String {
    if cmd.split_whitespace().next() != Some("claude") {
        return cmd.to_string();
    }
    let dir = feed_dir(session);
    let settings = settings(&dir);
    format!(r#"mkdir -p {dir}; claude() {{ command claude --settings '{settings}' "$@"; }}; {cmd}"#)
}

pub fn follow_cmd(workspace: &Path, session: &str) -> Cmd {
    let dir = feed_dir(session);
    sessions::exec(workspace, &["sh", "-c", FOLLOW, "sh", &dir, NOT_READY])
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

/// Collects the lines of the message being written and hands out its finished paragraphs.
#[derive(Default)]
pub struct Paragraphs {
    message: String,
    text: String,
}

impl Paragraphs {
    pub fn add(&mut self, line: &str) -> Option<String> {
        let entry: Value = serde_json::from_str(line).ok()?;
        let (id, delta) = (entry["message_id"].as_str()?, entry["delta"].as_str()?);
        if self.message != id {
            self.message = id.to_string();
            self.text.clear();
        }
        self.text.push_str(delta);
        let end = if entry["final"] == true {
            self.text.len()
        } else {
            finished(&self.text)
        };
        let done: String = self.text.drain(..end).collect();
        // Without the trim an indented paragraph of a list would count as a code block.
        Some(spoken(done.trim_start())).filter(|text| !text.is_empty())
    }
}

/// Where the last blank line outside a code block ends.
fn finished(text: &str) -> usize {
    let (mut end, mut at, mut fence) = (0, 0, None);
    for line in text.split_inclusive('\n') {
        at += line.len();
        let line = line.trim();
        match fence {
            Some(mark) => {
                if line.starts_with(mark) && line.trim_start_matches(['`', '~']).is_empty() {
                    fence = None;
                }
            }
            None if line.starts_with("```") || line.starts_with("~~~") => {
                let rest = line.trim_start_matches(['`', '~']);
                fence = Some(&line[..line.len() - rest.len()]);
            }
            None if line.is_empty() => end = at,
            None => {}
        }
    }
    end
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
    use std::os::unix::fs::PermissionsExt;
    use std::process::{Command, Stdio};
    use std::sync::mpsc::{Receiver, channel};
    use std::time::{Duration, Instant};

    use super::*;
    use crate::container::Follow;

    const WAIT: Duration = Duration::from_secs(10);

    fn batch(id: &str, delta: &str, last: bool) -> String {
        json!({ "message_id": id, "delta": delta, "final": last }).to_string()
    }

    struct Watch {
        dir: tempfile::TempDir,
        lines: Receiver<String>,
        ended: Receiver<()>,
        follow: Follow,
    }

    impl Watch {
        fn new(path: &str) -> Self {
            let dir = tempfile::tempdir().unwrap();
            // No process has this number, so the file is a leftover.
            fs::write(dir.path().join("99999999"), "old\n").unwrap();
            let path = dir.path().join(path);
            let (send_line, lines) = channel();
            let (send_end, ended) = channel();
            let args = ["-c", FOLLOW, "sh", path.to_str().unwrap(), NOT_READY];
            let follow = Cmd::new("sh", &args)
                .follow(
                    move |line| {
                        let _ = send_line.send(line.trim().to_string());
                    },
                    move || {
                        let _ = send_end.send(());
                    },
                )
                .unwrap();
            Watch {
                dir,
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

        fn files(&self) -> usize {
            fs::read_dir(self.dir.path()).unwrap().count()
        }
    }

    fn run_hook(dir: &Path, input: &str) {
        let settings: Value = serde_json::from_str(&settings(dir.to_str().unwrap())).unwrap();
        let hook = &settings["hooks"]["MessageDisplay"][0]["hooks"][0]["command"];
        let mut child = Command::new("sh")
            .args(["-c", hook.as_str().unwrap()])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        assert!(child.wait().unwrap().success());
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
    fn gives_each_paragraph_once_it_is_finished() {
        let mut talk = Paragraphs::default();
        assert_eq!(talk.add(&batch("a", "One **bold**\n", false)), None);
        assert_eq!(
            talk.add(&batch("a", "line.\n\nTwo", false)),
            Some("One bold line.".into())
        );
        assert_eq!(
            talk.add(&batch("a", " more.", true)),
            Some("Two more.".into())
        );
        assert_eq!(talk.add(&batch("b", "Next.\n", false)), None);
        assert_eq!(talk.add(&batch("b", "", true)), Some("Next.".into()));
    }

    #[test]
    fn a_blank_line_in_a_code_block_ends_nothing() {
        let mut talk = Paragraphs::default();
        let code = "````md\nfirst\n\n```\n\nsecond\n";
        assert_eq!(talk.add(&batch("a", code, false)), None);
        assert_eq!(talk.add(&batch("a", "````\n\n", false)), None);
        assert_eq!(
            talk.add(&batch("a", "After.\n\n", false)),
            Some("After.".into())
        );
    }

    #[test]
    fn speaks_an_indented_paragraph_of_a_list() {
        let mut talk = Paragraphs::default();
        assert_eq!(
            talk.add(&batch("a", "10. Ten\n\n", false)),
            Some("Ten".into())
        );
        assert_eq!(
            talk.add(&batch("a", "    More.\n\n", false)),
            Some("More.".into())
        );
    }

    #[test]
    fn drops_the_rest_of_a_message_that_was_stopped() {
        let mut talk = Paragraphs::default();
        assert_eq!(talk.add(&batch("a", "Cut\n", false)), None);
        assert_eq!(talk.add(&batch("b", "New.", true)), Some("New.".into()));
        assert_eq!(talk.add(""), None);
        assert_eq!(talk.add("not json"), None);
    }

    #[test]
    fn follows_what_the_hook_passes_on() {
        let watch = Watch::new("");
        assert_eq!(watch.lines.recv_timeout(WAIT).unwrap(), "");
        assert_eq!(watch.files(), 1);
        let odd = batch("a", "It's \"50%\" \\n $HOME `x`\n\n", false);
        run_hook(watch.dir.path(), &odd);
        run_hook(watch.dir.path(), &batch("a", "End.", true));
        assert_eq!(watch.next(), odd);
        assert_eq!(watch.next(), batch("a", "End.", true));
    }

    #[test]
    fn a_pipe_without_a_reader_does_not_hold_up_the_hook() {
        let dir = tempfile::tempdir().unwrap();
        let pipe = dir.path().join("1");
        assert!(
            Command::new("mkfifo")
                .arg(&pipe)
                .status()
                .unwrap()
                .success()
        );
        let start = Instant::now();
        run_hook(dir.path(), &batch("a", &"long ".repeat(200), true));
        assert!(start.elapsed() < WAIT);
        assert_eq!(fs::metadata(&pipe).unwrap().len(), 0);
    }

    #[test]
    fn the_hook_writes_nothing_while_no_one_follows() {
        let dir = tempfile::tempdir().unwrap();
        run_hook(dir.path(), &batch("a", "Hi.", true));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn dropping_follow_ends_the_command_and_removes_its_file() {
        let watch = Watch::new("");
        assert_eq!(watch.lines.recv_timeout(WAIT).unwrap(), "");
        let Watch {
            dir, ended, follow, ..
        } = watch;
        drop(follow);
        ended.recv_timeout(WAIT).unwrap();
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn says_when_the_session_has_no_hook() {
        let watch = Watch::new("missing");
        assert_eq!(watch.next(), NOT_READY);
        watch.ended.recv_timeout(WAIT).unwrap();
    }

    #[test]
    fn only_claude_gets_the_hook() {
        assert_eq!(session_cmd("web", "npm run dev"), "npm run dev");
        let dir = tempfile::tempdir().unwrap();
        let fake = dir.path().join("claude");
        fs::write(&fake, "#!/bin/sh\nprintf '%s\\n' \"$@\"\n").unwrap();
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
        let name = format!("test-{}", std::process::id());
        let out = Command::new("sh")
            .args(["-c", &session_cmd(&name, "claude --model 'a b'")])
            .env("PATH", format!("{}:/usr/bin:/bin", dir.path().display()))
            .output()
            .unwrap();
        fs::remove_dir(feed_dir(&name)).unwrap();
        assert_eq!(
            String::from_utf8(out.stdout).unwrap(),
            format!("--settings\n{}\n--model\na b\n", settings(&feed_dir(&name)))
        );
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
