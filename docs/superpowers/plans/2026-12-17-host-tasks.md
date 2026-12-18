# Host Tasks Implementation Plan

**Goal:** A task with `host = true` in `tasks.toml` runs on the Mac in the Terminal app.

**Spec:** `docs/superpowers/specs/2026-12-17-host-tasks-design.md`

The first plan used `screen` and a quit dialog. macOS ended Lookout's sessions when Lookout quit, so the user changed the design to the Terminal app. This is what was built.

## Global Constraints

- Container tasks run exactly as before.
- Disabled means grayed out and can't be pressed, not hidden.
- Copy: pill "Host"; toasts "Started <name> in Terminal" and "Couldn't start <name>"; parse error "task <name>: host must be true or false".

### Task 1: `host` in tasks.toml (`src/tasks.rs`)

- Tests `host_defaults_to_false`, `host_true_parses`, `host_must_be_bool`.
- `Task.host: bool`.

### Task 2: the Terminal command (`src/host.rs`)

- `pub fn open_cmd(project: &Path, cmd: &str) -> Cmd`: `osascript` with Terminal's `do script`, passing `cd '<project>' && <cmd>` as one argument.
- Test `open_runs_the_command_in_the_project_folder` (a quote in the path).

### Task 3: rows (`src/lists.rs`)

- `Row` gains `host` and `enabled`. Host rows are always Stopped with Start; `enabled = running || host`.
- While the container is stopped, task rows stay and other terminals are dropped.
- Tests `host_rows_always_start_and_stay_enabled`, `stopped_container_keeps_rows_but_drops_terminals`, and the updated `terminal_empty_states`.

### Task 4: app (`src/app/`)

- `list_view.rs`: the Host pill, dimmed and disabled rows, "+ New terminal" always shown and disabled while stopped.
- `toolbar.rs`: a host task's button is enabled while stopped.
- `project_window.rs`: Start on a host task runs `host::open_cmd` in the background and shows the toast.

### Task 5: Mac tests (`test-on-mac.sh`, `test-ax.js`)

- Fixture task `hostping` (`while true; do echo ping; sleep 5; done`, `host = true`).
- `term_ax` reads and closes Terminal windows through accessibility.
- Checks as in the spec, with dependent checks SKIP.
