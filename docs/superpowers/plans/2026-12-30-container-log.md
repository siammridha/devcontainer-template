# Container Log Window Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A failed container start or restart toast gets a "Show log" button that opens the full build log in a Lookout window.

**Architecture:** `devcontainer up` runs with stdout and stderr on one pipe, so Lookout holds one combined log in the real order. The failure toast keeps that log and its "Show log" button opens one log window per project.

**Tech Stack:** Rust 1.100, objc2 0.6 / objc2-app-kit 0.3 (Mac app in `lookout/src/app/`), `std::io::pipe`.

**Spec:** `docs/superpowers/specs/2026-12-30-container-log-design.md`

## Global Constraints

- Only "Couldn't start the container" and "Couldn't restart the container" get "Show log"; there it replaces "Show full error". All other toasts stay as they are.
- Window title: `Container log — <project name>`. Read-only, selectable SF Mono text, scrolled to the end on open.
- One log window per project; a newer failure replaces its text and brings it to the front.
- Accessibility: button label "Show log" (id `toast.log`); text view label "Container log", value = the log text.
- Linux check: `cd lookout && cargo nextest run && cargo clippy --all-targets && sh -n test-on-mac.sh`. Mac build: `VM_HOST=host.docker.internal VM_PORT=2222 lookout/vm-build.sh`.
- Comments only for gotchas, one line. Update README before each commit. No Co-Authored-By.

## Review Focus

- A child that writes a lot to both streams must not hang (read the pipe before waiting): test in Task 1.
- Non-UTF-8 bytes in the log show as replacement characters, not a failure: test in Task 1.
- The working toast was closed before the build failed: the new toast shown in its place still has "Show log" (Task 2).
- The project window closes while its log window is open: the log window stays and closes cleanly later (Task 2).
- A very long log (MBs) opens without freezing; no line limit in the window (Task 2, checked on Mac in Task 3).

## Open point for you

- The spec says the toast "still shows the last 5 lines". Today the toast keeps the last 5 lines but shows only 2 of them until "Show full error" is pressed. With that link gone, I plan to keep the 2-line limit, since the log window holds everything. Say if you want all 5 lines shown instead.

---

### Task 1: One combined log from the container commands

**Files:** Modify `lookout/src/container.rs`.

**Produces:** `Cmd::run_merged(&self) -> Output`: `stdout` holds stdout and stderr in the order written, `stderr` is empty, `ok` is the exit code's success. If the program can't be started: `ok: false`, `stderr: "<program>: <error>"`, as `run` does.

- [ ] Write failing tests in `container.rs` tests:
  - `merged_output_keeps_the_order_of_both_streams`: `sh -c 'echo one; echo two >&2; echo three'`, so `stdout == "one\ntwo\nthree\n"`, `ok`.
  - `merged_output_keeps_a_failing_exit_code`: `sh -c 'echo bad >&2; exit 3'`, so `!ok` and `stdout == "bad\n"`.
  - `merged_output_of_a_missing_program_names_it`: program `lookout-no-such-program`, so `!ok` and `stderr` starts with `lookout-no-such-program: `.
  - `merged_output_does_not_hang_on_big_output`: 200 000 bytes to each stream, so `stdout.len() == 400_000`.
  - `merged_output_reads_bad_utf8_lossily`: `printf '\377ok'`, so `stdout == "\u{FFFD}ok"`.
- [ ] Run `cargo nextest run merged_output`: FAIL (no `run_merged`).
- [ ] Implement `run_merged` with `std::io::pipe()`: the writer and its `try_clone` go to stdout and stderr, stdin is null. Drop the `Command` before reading to the end, then wait.
- [ ] Use `run_merged` for every `start_cmd`/`rebuild_cmd` run in `up` and `start_stopped`. Leave `up`'s override-file error path as it is.
- [ ] Run the Linux check: all pass, clippy clean.
- [ ] Commit `Container: one combined log from start and rebuild`.

### Task 2: Log window and "Show log" button

**Files:** Create `lookout/src/app/log_window.rs`. Modify `lookout/src/app/mod.rs`, `lookout/src/app/toast.rs`, `lookout/src/app/project_window.rs`, `lookout/README.md`.

**Consumes:** Task 1's combined `Output.stdout`.

**Produces:**
- `toast::Log { pub project: PathBuf, pub name: String, pub text: String }`.
- `Toaster::finish_with_log(&self, key: u64, title: &str, detail: &str, log: Log)`. It works like `finish` with `Tone::Error`. When the working toast is gone, it shows a new toast that also has the log.
- `app::open_container_log(mtm, project: &Path, name: &str, text: &str)`.
- `LogWindow::new(mtm, project: PathBuf, title: &str, text: &str) -> Retained<Self>`, `set_text(&self, text: &str)`, `show(&self)`.

Steps:
- [ ] **`log_window.rs`:**
  - An NSObject with NSWindowDelegate, built the way `TerminalWindow` is: titled, closable, miniaturizable and resizable, 720 × 460 pt, centered.
  - It uses `quiet_window` with the color `file_window.rs` uses for its window.
  - The content is an NSTextView in an NSScrollView: not editable, selectable, `monospacedSystemFontOfSize(12)`, INK text, no line limit, with the accessibility label "Container log".
  - `set_text` replaces the text and scrolls to the end.
  - `windowWillClose:` calls `log_window_closed`.
- [ ] **`mod.rs`:**
  - Add `log_windows: RefCell<HashMap<PathBuf, Retained<LogWindow>>>` to `State`.
  - `open_container_log` reuses the open window (`set_text`, then `show`) or makes one with the title `Container log — {name}`.
  - `log_window_closed` removes the window inside `later(..)`, like `terminal_window_closed`.
- [ ] **`toast.rs`:**
  - `Shown` gets `log: Option<Log>`. `build` takes `log: Option<&Log>`.
  - With a log, it adds a link button "Show log" (action `showLog:`, id `toast.log`, label "Show log") in the place of "Show full error". It shows no "Show full error" on that toast, and the body keeps its 2-line limit.
  - `showLog:` finds the toast and calls `super::open_container_log`.
- [ ] **`project_window.rs` `run_action`:** when `out.ok` is false and `doing` is `"starting…"` or `"restarting…"`, call `finish_with_log`. Its detail is `last_lines(&out.stdout, ERROR_LINES)` (fall back to `out.stderr` when stdout is empty), and its `Log` holds the project's path, name and full text. "stopping…" and "starting Kiri…" keep `finish`.
- [ ] **README:** describe "Show log" on the two failure toasts and the log window.
- [ ] Run the Linux check (the app is not compiled on Linux): pass, clippy clean.
- [ ] Commit `Toast: Show log opens the container log window`.

### Task 3: Mac test group `log`, then the Mac build

**Files:** Modify `lookout/test-on-mac.sh` and the `lookout/README.md` test section.

- [ ] Add a `make_badimg` fixture project like `make_portp`, whose devcontainer.json is `{ "image": "lookout-test-missing-image:none" }`.
- [ ] Add a `log` group, set up the way `menus` is, with these checks. Each later check is SKIP when the one before fails.
  - Start shows a toast labelled "Couldn't start the container".
  - That toast has `toast.log` and no `toast.more`.
  - Pressing `toast.log` opens the window `Container log — <badimg name>`.
  - The "Container log" text value contains `lookout-test-missing-image`.
  - A second Start failure, then "Show log", leaves one log window, which is in front.
  - Closing the log window removes it from the window list.
- [ ] Run `sh -n test-on-mac.sh`, then commit `Mac tests: container log group`.
- [ ] Run the Mac build: it ends with "Built lookout/build/Lookout.app" and Mac clippy is clean. Fix any errors first. Do not start a Mac test run; that is yours to start.
