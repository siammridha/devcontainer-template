# Host tasks: run a task on the Mac

## Why

Every task in `.devcontainer/tasks.toml` ran inside the dev container. Some commands need the Mac itself, such as `lookout/vm-build.sh`, `lookout/test-on-mac.sh` or `release-devbase.sh`. Host tasks let those start from the same toolbar buttons and Terminal view.

## Goals

- A task with `host = true` in `tasks.toml` runs on the Mac. Without it, the task runs in the container as before.
- A host task keeps running after Lookout quits.
- Host tasks work while the container is stopped.

## Non-goals

- No host version of "+ New terminal".
- No host ports in the Ports view.
- No change to how container tasks run.
- Lookout does not track a host task once it starts.

## Approaches

- **A. `screen`, built into macOS.** Tried first. Lookout held the sessions, so macOS ended them about 1 s after Lookout quit. A launchd job was tried next; launchd stopped it too. Dropped.
- **B. The macOS Terminal app. (Chosen by the user.)** Terminal runs the command, so it is not Lookout's and keeps running after Lookout quits. Lookout does not see whether it is still running.

## Decided

- `tasks.toml`: `host = true` on a task. It is optional and defaults to false. It must be a boolean ("task <name>: host must be true or false").
- Start sends `cd '<project>' && <cmd>` into a new Terminal window with `osascript` and Terminal's `do script`. No script file is written; the command runs from the project folder.
- The first Start asks macOS for permission to control Terminal. A new build may ask again.
- No quit dialog.

## Design

**Terminal view.**
- The Tasks list shows host and container tasks in file order.
- A host task's row has a gray "Host" pill (id `terminal.task.<name>.host`) and always shows Start.
- Start shows "Started <name> in Terminal", or "Couldn't start <name>" with the error.
- While the container is stopped, every task and terminal still shows. Container rows are grayed out and can't be pressed; "+ New terminal" is grayed out. Host rows still work. The "Container stopped" empty state is gone.

**Toolbar.** A host task's button works while the container is stopped. Container task buttons stay disabled then.

## Tests

- **Rust:** parsing `host` (default, true, wrong type); the Terminal command quotes the project path; host rows always show Start and stay enabled; a stopped container keeps rows and drops terminals.
- **Mac (`test-on-mac.sh host`):** the fixture's `hostping` task lists with Start and the Host pill; Start opens Terminal, which prints ping; the row still says Start and Lookout opens no window; Command-Q quits with no dialog; with Lookout closed, ping keeps printing; with the container stopped, hostping still starts. The script closes the Terminal windows it opened.
