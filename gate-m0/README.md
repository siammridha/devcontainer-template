# Gate before M0: Dev Containers CLI and Kiri

These files run the gate checks from `LOOKOUT_PLAN.md`, section "Milestones".
Run them on your Mac, not in a dev container.

- `run-gate.sh` runs checks 1 to 13 and writes the results to a file.
- `fixture/` is a small test project built on `ghcr.io/siammridha/devbase`,
  with abduco and python3 added. It gets your shared settings from the devbase
  label, and adds one Feature, the lifecycle hooks, env vars, a bind mount
  (`fixture/mount/`) and a port. The script runs it in place. It is its own
  private repo, `siammridha/lookout-fixture`, held here as a git submodule, so
  Lookout's History tests can commit and push there without touching this repo.
  After a fresh clone, run `git submodule update --init`.
- `fixture-b/` is a second, smaller test project. It uses the same Dockerfile
  and asks for the same host port (18080), so opening both tests Lookout's
  port remap. The gate script doesn't use it.
- `badimg/` asks for an image that doesn't exist, so it always fails to start.
  Open it in Lookout to see a failed start and its red error lines in the
  container log. The gate script doesn't use it.

## Test projects for Lookout

From M0 on, Lookout is built and tested against `fixture/` and `fixture-b/`.
They cover what Lookout uses in a project:

- Claude Code, git, gh and the shared settings, from devbase.
- abduco for sessions, and `pkill` (busybox) to stop them.
- `.devcontainer/tasks.toml` with tasks that keep running (`server`,
  `ticker`), one that exits (`check`), and `claude`.
- `appPort` 18080 with a dev server (`python3 -m http.server 8080`).
- `runArgs: ["--rm"]`, like your real projects, so a stopped container is
  deleted.
- Git: both folders are inside this repo, so Lookout shows this repo's status
  and history. Because of that, the CLI mounts the whole repo into the
  container, and the project is at
  `/workspaces/dev_container_image/gate-m0/fixture`, not `/workspaces/fixture`.

Keep `fixture-b` stopped while running the gate script, since both use port
18080.
- `FINDINGS.md` has the results of the runs so far and the gaps found.
- `fsevents-watch.swift` measures how long a file edit made in the container
  takes to reach macOS file events (check 13).

## Before you run it

1. No Docker Desktop installed.
2. Kiri installed and running, with `~/.kiri/bin` on your PATH.
3. The official Dev Containers CLI as the `devcontainer` command. devcontainer-rs
   uses the same command name, so uninstall it first (`brew list | grep
   devcontainer` shows its name), then run `brew install node` and
   `npm install -g @devcontainers/cli`.
4. Xcode Command Line Tools installed, for `swift` (check 13).
5. Ports 18080 and 18081 free on the Mac.

## Run it

```sh
./gate-m0/run-gate.sh ~/code/project_a ~/code/project_b
```

Pass the folders of the real projects you want to test. The script:

- runs `read-configuration` and `up` on each of them, then prints the user,
  `CARGO_TARGET_DIR`, whether `~/.gitconfig` is mounted, and whether abduco
  is in the container. The first three come from the devbase image label, so
  they show whether the CLI merges the label.
- runs the other checks on `fixture/`.
- waits 10 minutes with the container idle for check 12. Add `--skip-idle`
  to skip that wait on a quick first run.

It takes about 15 minutes, plus the time to build each container. Your
project containers are stopped at the end. The fixture container is removed.

Results go to `gate-m0/results.txt` and logs to `gate-m0/gate-logs/`. A new
run replaces both. The script writes nothing outside this repo, and git
ignores the files it creates.

## What it checks

| # | Check | How |
| --- | --- | --- |
| 1 | The official CLI runs | `devcontainer --version`; the command is the Node.js CLI, not devcontainer-rs |
| 2 | It uses Kiri's `docker` | `docker` is `~/.kiri/bin/docker`; no Docker Desktop; `docker info` works |
| 3 | Kiri reports its state | `kiri engine status --json` returns JSON |
| 4 | Merged config for every project | `read-configuration` on each project and the fixture |
| 5 | `up` works for each config kind | `up` on each project (kind shown) and on the fixture (Dockerfile + Feature) |
| 6 | Features from ghcr.io install | the common-utils Feature creates user `gatefeature` (UID 1500) in the fixture |
| 7 | Hooks run in order | the fixture's hooks write `onCreate`, `postCreate`, `postStart` to a file |
| 8 | Env, user, mount, UID, file owner | the devbase label's `remoteUser`, `CARGO_TARGET_DIR` and `~/.gitconfig` mount, `containerEnv`, `remoteEnv`, the bind mount, and the owner of a file the container wrote (must be your Mac user). The container UID is shown but not checked: on macOS the CLI leaves it at 1000, as VS Code does. For each real project: reads the image's `devcontainer.metadata` label with `docker image inspect` and checks the container runs as the label's `remoteUser`. Both labels are saved to `gate-logs/` |
| 9 | Port remap and clean rebuild | `up --override-config --remove-existing-container`; port 8080 moves to 18081 and the container is new |
| 10 | `exec` runs abduco as `remoteUser` | two abduco sessions write their user and `remoteEnv` |
| 11 | Container label | `docker ps --filter label=devcontainer.local_folder=...` finds it |
| 12 | Idle sleep pauses nothing | after 10 idle minutes a session waiting for input and a dev server still respond. Both are checked from inside the container |
| 13 | File events | `touch` in the container; time until macOS reports it, 2 s or less passes |
| 14 | Busiest dev server | by hand, below |

## Checks to do by hand

**Check 12, Claude Code.** In a real project. The script stops project
containers at the end, so start it again first:

```sh
devcontainer up --workspace-folder ~/code/project_a
devcontainer exec --workspace-folder ~/code/project_a abduco -c gate-claude claude
```

Detach with `Ctrl+\`. Wait 10 minutes without touching it. Reattach with
`devcontainer exec --workspace-folder ~/code/project_a abduco -a gate-claude`,
type a message, and check that Claude answers. Stop it with `/exit`.

**Check 14.** Start your busiest dev server in a real project. Use it from the
Mac browser through its published port for a few minutes. Write down if it feels
slower than before.

## Notes

- The script has run on a Mac with devcontainer-rs, not yet with the official
  CLI. If a check fails because of the script itself, paste the error and the
  matching log.
- Check 13's time includes starting `docker exec`, so the real delay is a bit
  shorter than shown.
