# Lookout v1 — Project Plan

Dec 5, 2026

Lookout v1 is a native macOS app (Rust + AppKit) that lets you inspect a dev-container project while Claude Code does the coding, and that sits completely idle whenever you are not looking at it.

## Objective and outcome

**Objective:** give one place to check what Claude changed, what Git says and what is running in a project's dev container, without the weight of a full IDE.

**Intended outcome for v1:**

- Open a project, see its file changes, Git history and running terminals in seconds.
- Launch Claude Code and project tasks in terminal windows inside Lookout, attached to the container.
- Read any file or diff in its own window.
- Use zero CPU and no background processes when nothing is open; only the container and the sessions inside it keep running.

Every decision below is judged against one question: does it serve this outcome without adding resource use or UI the user did not ask for?

## Design principles

These five rules bind every design and code decision; a feature that breaks one is cut or redesigned, not shipped.

| Principle | Rule in practice | How we check it |
| --- | --- | --- |
| Resource efficiency | No timers, polling, auto-updates or background fetches in Lookout. File events are received only while a project window is open, and work runs only when a file changes or you act. | Idle CPU 0.0% and 0 timer wakeups with a project window open but unfocused (Instruments, `powermetrics`). |
| Minimal UI | Every element answers a question the user asks: what changed, what is running, what does this file say. No animations or notifications; the only badges are the counts on the sidebar views. | Each UI element in the review list names the question it answers; any without one is removed. |
| Process lifecycle | A window owns only Lookout's own work: closing it ends its reads and frees its memory. Commands you start in the container (Claude, tasks, shells) run in abduco sessions and keep running until you stop them or stop the container. | After closing a window, `ps` on the host shows no Lookout child process, and `abduco` in the container still lists every session. |
| On-demand monitoring | Local file changes arrive through macOS file events while the project window is open. Remote state, sessions and ports are read when a window opens, regains focus, or on Refresh (⌘R). | No `git` or `docker` process runs unless a file changed or you acted (process log during a 10-minute idle test with no edits). |
| Idle by default | With no Lookout windows open the app quits; nothing of Lookout remains in memory. The container and its sessions are the only things left running. | Activity Monitor shows no Lookout process after the last window closes. |

## Changes from the v1 demo

The principles change six behaviours of the clickable demo; the build follows this table, not the demo.

The demo is in [`LOOKOUT_DEMO.html`](LOOKOUT_DEMO.html). Open it in a browser.

| Area | Demo behaviour | v1 build behaviour | Principle |
| --- | --- | --- | --- |
| File changes | Changes and diffs update live as Claude edits | File events while the project window is open; one git status about 0.5 s after a burst of edits, nothing when files don't change | On-demand monitoring |
| Last turn | Changes can be compared with Claude's last turn | Removed: changes are compared with HEAD only. Claude Code's `/rewind` undoes a turn | Minimal UI |
| Git remote | Teammate pushes appear on their own | Ahead/behind uses the last fetched refs; a Fetch button contacts the remote only when clicked | Resource efficiency |
| Session previews | Last two lines of each session stream in live | Removed for v1: abduco keeps no output history. Previews return with `lk` in v1.1 | On-demand monitoring |
| Messages | A toast fades out after 3 seconds | Errors stay in a red strip at the top of the right pane until the next action; other toasts are dropped | Idle by default |
| App when idle | Stays running with no windows | Quits after its last window closes; sessions keep running in the container | Idle by default |

Kept from the demo: sessions that outlive their terminal windows, tasks started in the background, the Projects window and Dock entry, one window per project, the sidebar views, per-file diff windows, the History graph, port remapping, and the dark, minimal look.

## Scope

v1 covers the six jobs from the original brief, plus project switching; everything else waits.

**In v1**

1. **Projects window**: opened from the Dock icon or Window → Projects; lists projects and opens one per window.
2. **Container**: show running or stopped; Start, Stop and Rebuild only when clicked. Opening a project never starts its container on its own.
3. **Terminals**: Claude Code, tasks from `.devcontainer/tasks.toml` and shells run in abduco sessions in the container; a terminal window inside Lookout attaches to a session, and closing it only detaches.
4. **Sessions and Tasks views**: list the container's abduco sessions (read on refresh); open a terminal window on one, start a task in the background, or stop a session.
5. **Files and Changes views**: file tree with change markers; changed files compared with HEAD.
6. **File and diff windows**: one window per file; syntax highlighting; inline or side-by-side diff.
7. **History view**: commit graph across branches; commit details; Pull, Push and Fetch on click.
8. **Ports view**: ports from `appPort`, remapped when another open project already uses one; listening state checked on refresh.

**Not in v1**

- Editing files, search across files, extensions, debugging, IntelliSense.
- Background anything: file events with no project window open, auto-fetch, update checks, notifications, menu bar item.
- Status line display (Claude Code's own `statusLine` config handles it).
- A "last turn" comparison and its Claude Code hook; Claude Code's `/rewind` covers undoing a turn.
- Remote Docker hosts; Linux and Windows. The custom `lk` session tool comes in v1.1.
- Node.js or Chromium in Lookout itself. The only Node.js on the Mac is the one the official Dev Containers CLI needs.

**Platform decisions**

| Decision | Choice | What it means for the build |
| --- | --- | --- |
| Terminal | Built into Lookout: cterm's terminal view (MIT), copied and trimmed | No Terminal.app, AppleScript or Automation permission; Lookout owns the terminal code, including input, drawing, and copy and paste |
| Minimum macOS | macOS 27 Golden Gate | Apple silicon only, so arm64 builds only; newest AppKit APIs with no fallbacks for older systems |
| Where Git runs | On the Mac | Fetch, pull and push use your Mac's SSH keys and Git config; Git works with the container stopped |
| Distribution | Personal build | No Apple Developer ID; an ad-hoc signed app |
| Task list | `.devcontainer/tasks.toml`, committed in each repo | Teammates see the same tasks; Lookout reads the file on refresh |

## Architecture and process model

Lookout is a single native app that holds no long-lived helpers: it starts short command-line tools when you act, while the commands you run live in abduco sessions inside the container.

```mermaid
flowchart TB
    subgraph Mac["Your Mac"]
        subgraph App["Lookout app"]
            PW["Projects window"]
            PJ["Project window and sidebar views"]
            FW["File and diff windows"]
            TW["Terminal windows<br/>closing one only detaches"]
        end
        CLI["Command-line tools<br/>git: status, diff, log, fetch, pull, push<br/>the devcontainer CLI and Kiri's docker: start, stop<br/>each runs on a click, then exits"]
    end
    subgraph Box["Dev container on Kiri, with its sessions (keeps running)"]
        CC["Claude Code"]
        TS["Tasks such as npm run dev"]
        SH["Shells"]
    end
    REPO[("Workspace repo (bind-mounted)<br/>Claude edits it inside the container;<br/>Lookout reads it with git")]

    App -- "file events, focus, ⌘R" --> CLI
    TW -- "devcontainer exec, abduco attach" --> Box
    CLI -- "git reads" --> REPO
    Box -. "bind mount" .-> REPO
```

Only the dev container and its sessions keep running between your actions; every arrow from Lookout fires on a click, a window opening or regaining focus, ⌘R, or a file change while the project window is open.

**Stack:** Rust with `objc2` AppKit bindings (native windows, outline and table views, text views); `git`, the official [Dev Containers CLI](https://github.com/devcontainers/cli) (`devcontainer`, which runs on Node.js) and the `docker` CLI that ships inside [Kiri](https://github.com/libracoder/kiri), all called as processes. Containers run on Kiri, a lightweight Rust container runtime: its bundled `docker` (linked at `~/.kiri/bin/docker`) reaches Kiri through `~/.kiri/run/docker.sock`, and `kiri engine status --json` reports whether Kiri itself is running. Node.js is installed only for the Dev Containers CLI; nothing else is installed. `syntect` for highlighting, loaded per language on first use; `similar` for line diffs; `cterm-core` and `cterm-ui` (MIT) for the terminal engine, with cterm's AppKit terminal view copied and trimmed, as proved in `spikes/terminal-view`.

**Lifecycle rules**

| Event | What starts | What stops |
| --- | --- | --- |
| Open the Projects window | nothing | nothing |
| Open a project window | one read: `git status`, container state, the `abduco` session list, ports; file events for the project folder | nothing |
| A file changes while a project window is open | one `git status` about 0.5 s after the burst of edits ends; a hidden window only marks itself out of date | nothing |
| Focus a window or press ⌘R | the same reads, once (skipped if the last ran under 5 s ago) | nothing |
| Open a file or diff window | one `git show` or `git diff` read | nothing |
| Open Claude, a task or a shell | an abduco session in the container if none exists, and a terminal window attached to it, or its open window brought to the front | nothing |
| Start a task in the background | an abduco session running the task, with no window | nothing |
| Close a terminal window | nothing | nothing in the container: the window detaches and the command keeps running |
| Close a file, diff or project window | nothing | any read still running; the window's file events and memory. The container keeps running |
| Close the last Lookout window | nothing | the Lookout app (it quits); sessions keep running |
| Click Stop on a session | `pkill` on that session's process | that session and its processes |
| Click Stop or Rebuild on the container | one `devcontainer` or `docker` command | the container and every session inside it |

## Session backend

Lookout talks to sessions through one small interface, so v1 ships on abduco and a purpose-built Rust tool, `lk`, can replace it later without touching the UI.

| Operation | Used by | abduco (v1) | lk (v1.1) |
| --- | --- | --- | --- |
| `start(name, cmd)` | Task ▶, New terminal | `abduco -n <name> sh -c <cmd>` | `lk new <name> -- <cmd>` |
| `attach(name)` | The command a terminal window runs | `abduco -A <name> sh -c <cmd>` | `lk attach <name>` |
| `list()` | Sessions and Tasks views | `abduco` (lists sessions and whether they exited) | `lk ls --json` |
| `tail(name, n)` | Last-lines preview | not available: abduco keeps no output | `lk tail <name> -n <n>` |
| `stop(name)` | Stop button | `pkill -f '^abduco -[nA] <name>( \|$)'` | `lk kill <name>` |

Every operation runs through `devcontainer exec --workspace-folder <project>`, so it runs as the `remoteUser` with the environment from `devcontainer.json`, and Lookout does not have to look up the user itself. Start, list and stop are one short command each, run only on a user action or a refresh. Attach runs in the terminal window's pseudo-terminal. Session names may use only letters, digits, `.`, `_` and `-`, and may not start with `.` or `-`. If abduco is missing from the container, the Sessions and Tasks views say so and show the line to add to the Dockerfile.

### lk, planned for v1.1

`lk` is a single static Rust binary in the container that only detaches and reattaches, plus the two things Lookout needs: a session list and recent output.

- **Design:** one background process per session owns a pseudo-terminal, runs the command and listens on `/tmp/lk/<name>.sock`. Closing the terminal window drops the connection; the command keeps running.
- **Recent output:** a 64 KB ring buffer per session feeds `lk tail` and is replayed on reattach, so output printed while detached is kept.
- **Full-screen apps:** for programs on the terminal's alternate screen, such as Claude Code, reattach asks for a redraw instead of replaying the buffer.
- **Scrolling:** the terminal view's scrollback; no panes, windows or status bar.
- **Delivery:** Linux builds for arm64 and x86_64 ship inside Lookout and are copied into the container on first use.

**Estimate:** about 600 to 1,000 lines of Rust with the `rustix` crate, 1 to 2 weeks, about 1 to 2 MB of memory per session.

**Hard parts:** detaching safely from the terminal window that started it, restoring the keyboard mode if a client crashes, replay versus redraw, stale sockets, two clients on one session, and UTF-8 characters split at buffer edges.

**Before building:** evaluate shpool, an existing Rust tool built around the same detach-only idea.

**Done when:** `lk` passes the same Sessions and Tasks tests as abduco, adds the last-lines preview, and every row of the resource budget still passes.

## Milestones

v1 is built in seven milestones, in order; each closes only when its gate on the right is measured and passes.

**Gate before M0: Dev Containers CLI and Kiri evaluation.** No project work starts until the official Dev Containers CLI, running on Kiri, passes these checks on a Mac with no Docker Desktop installed. `gate-m0/run-gate.sh` runs these checks; see [`gate-m0/README.md`](gate-m0/README.md). Results so far are in [`gate-m0/FINDINGS.md`](gate-m0/FINDINGS.md). The first runs used devcontainer-rs 0.0.66; it ignores the image's `devcontainer.metadata` label and `appPort`, so v1 switched to the official CLI. **Passed on Dec 6 2026** with the official CLI 0.92.0 and Kiri 0.3.0.

- [x] Install Node.js and the official Dev Containers CLI (`@devcontainers/cli`); `devcontainer --version` runs.
- [x] The CLI finds Kiri's bundled `docker` (on the PATH through `~/.kiri/bin`), with no other Docker tools installed.
- [x] `kiri engine status --json` reports whether Kiri is running, so Lookout can show it and offer `kiri start`.
- [x] `read-configuration` returns the merged config for every project.
- [x] `up` builds and starts each kind of config you use: image, Dockerfile, and Docker Compose if any project uses it.
- [x] Features from ghcr.io install. No project lists any Feature, so Features with dependencies need no test.
- [x] Lifecycle hooks run in order: `onCreateCommand`, `postCreateCommand`, `postStartCommand`.
- [x] Mounts, `containerEnv`, `remoteEnv`, `remoteUser` and `updateRemoteUserUID` behave as they do in VS Code, including settings from the devbase image label; files Claude creates are owned by your Mac user. The container user keeps UID 1000 instead of your Mac's 501: the official CLI applies `updateRemoteUserUID` only on Linux hosts, as VS Code does. This is expected; files the container writes are still owned by your Mac user (501).
- [x] `up --override-config` applies a port remap from `appPort`; `up --remove-existing-container` rebuilds cleanly.
- [x] `exec` runs abduco as `remoteUser` with the right environment.
- [x] Containers carry the `devcontainer.local_folder` label Lookout uses to find them.
- [x] Kiri's idle sleep never pauses running work: an abduco session with Claude Code waiting for input, and a dev server with no traffic, still respond after 10 minutes.
- [x] Edits made inside the container reach macOS file events within about a second through Kiri's bind mounts.
- [x] Your busiest dev server stays usable through Kiri's published ports.
- [x] ~~Try Kiri's `*.kiri.local` domains per project.~~ Dropped: not needed. Lookout uses port remapping.

All pass: start M0. Any gap: decide case by case to report it upstream (Dev Containers CLI or Kiri) or stop using that feature in the project. Kiri ships the Docker CLI, Compose and buildx, so the only extra install is Node.js for the CLI.

**Roadmap: each milestone closes on a measurable gate; v1 ships when the budget passes.**

| Milestone | Work | Done when |
| --- | --- | --- |
| M0 · Spikes | Prove abduco attach from Terminal and focus by window title. Check file events through the mount (already passed in the gate, check 13); build one objc2 outline view; try a terminal view built into the app | After Terminal closes, the session still runs and reattaches |
| M1 · App shell | Projects window, Dock reopen, project window and sidebar. Container state with Start, Stop and Rebuild | Idle CPU 0.0%; app quits after its last window closes |
| M2 · Terminals | Session backend over abduco; launch Claude, tasks, shells in built-in terminal windows. Sessions and Tasks views: open, start in background, stop | Closing any window leaves its session running; Stop ends it |
| M3 · Changes and Files | File events trigger `git status`; tree and change list. Diffs against HEAD with line counts per file. Count badges on the sidebar views and rail: Changes, plus Sessions and Tasks, which M2 left out | `git` runs only when files change or you act |
| M4 · File and diff windows | One window per file; inline and side-by-side diff. Syntax definitions loaded per language on first use. Edit tasks.toml in the Tasks bar opens `.devcontainer/tasks.toml` in a file window | Three file windows open: Lookout under 70 MB |
| M5 · History and sync | Commit graph across branches; commit details. Fetch, Pull and Push run only when clicked | No network call without a click |
| M6 · Ports and release | `appPort` remap before Start; listening check on refresh; the Ports count badge. A last look check of every window against the demo, then the resource budget audit | **Every resource budget row passes, then v1 ships** |

From M0 on, every milestone is built and tested against the two test projects in `gate-m0/fixture` and `gate-m0/fixture-b` (see [`gate-m0/README.md`](gate-m0/README.md)). They use this repo's git and the same host port, so the port remap can be tested.

Each milestone also builds the look of what it adds, matching the demo: layout, icons, colors and the dark theme. A milestone is done only when its windows match [`LOOKOUT_DEMO.html`](LOOKOUT_DEMO.html), apart from the behaviours in Changes from the v1 demo. Animations that keep running while idle, such as the demo's pulsing dot, are left out because of the idle CPU budget.

M0 comes first because two things must work before any UI is built: attaching a Terminal.app window to an abduco session inside the container, and finding and focusing that window again by its title. The Dev Containers CLI evaluation above runs before M0. The M0 code is in [`spikes/`](spikes/README.md); its README has the steps to run it on the Mac. **Passed on Dec 6 2026** on macOS 27: the session survives closing the window and reattaches to the same process, a second attach focuses the open window, and Claude Code does not change the custom title, so find-by-title works while it runs. Found along the way: match on the tab's custom title, not the window title, because the Terminal profile can add the running command to the window title; skip Terminal windows with no tabs, such as Settings. A second spike, `spikes/terminal-view`, tries a terminal view inside the app instead of Terminal.app, using cterm's MIT-licensed terminal engine and AppKit view. **Passed on Dec 6 2026** on macOS 27: Claude Code runs in it with typing, colors, scrolling and copy working, and closing the window leaves the session running so it reattaches to the same process. Decided on Dec 6 2026: v1 uses this built-in terminal view instead of Terminal.app. M2 puts abduco behind the session backend interface, so a v1.1 milestone can swap in `lk` without UI changes.

M1 is in [`lookout/`](lookout/README.md). The project list is `projects.json`, a JSON array of folder paths, in `~/Library/Application Support/Lookout` by default. Lookout > Change Project List Location… moves it to another folder, for example a synced one: if that folder already has a list, Lookout uses it; if not, Lookout copies the current list there. Gotcha: an app opened from Finder gets a bare PATH without Homebrew or `~/.kiri/bin`, so at launch Lookout reads the PATH once from the login shell and puts `~/.kiri/bin` first. The container status sits at the top of the sidebar as in the demo (dot, name, Rebuild, one Start/Stop/Start Kiri button, and a gray `container <id>` line); the buttons and sidebar views use SF Symbols matching the demo's icons. Lookout reads `kiri engine status --json` before `docker ps`, because `docker ps` still answers after Kiri stops. M1 results on the Mac: passed. Idle CPU was 0.0% with no wakeups and no child processes, and the app quit after its last window closed. Projects window, project window, Stop/Start/Rebuild, Dock reopen, ⌘0, the list location and the demo-style status and icons all passed. The Kiri stop test was skipped. Later the M1 windows were made to match the demo exactly, the same way as M2: the Projects window has the drawn binoculars icon (also the Dock icon), custom rows with a color dot picked from the folder name, and a ⋯ menu with Remove (not in the demo); the Projects window is 520×800 and the Dock icon always brings it up; the project window is 660×780, fixed at 660 wide, with a fixed 196 pt sidebar, custom sidebar items, Sessions selected at open, and the demo's dark title bars; the project window's title bar and sidebar are frosted glass through the native `NSVisualEffectView`, as the demo's are. Gotcha: macOS 27 hides menu item images unless `preferredImageVisibility` is set to visible, so the Remove item sets it. Gotcha: an SF Symbol scaled into a fixed box draws smaller than its point size, so icons are drawn at a set point size instead. Terminals keep the default text color, so programs such as Claude Code are not tinted. Errors stay as a red strip at the top of the right pane instead of the demo's fading toast, since that needs a timer. The sidebar toggle button at the left of each view's bar hides the sidebar and shows the demo's 46 pt icon rail: the container button with its status dot (it opens the sidebar again), the six views, and + New terminal under Sessions while the container runs. The rail leaves out the demo guide and, until their milestones, the count badges.

M2 is in [`lookout/`](lookout/README.md) too. The terminal view from `spikes/terminal-view` is now the crate `lookout/terminal`, trimmed to what Lookout uses. Gotcha: the spike redrew by polling every 16 ms on a background thread, which breaks the zero-wakeup idle budget, so the reader thread now asks the main thread to redraw only when output arrives. Closing a terminal window removes its view, which hangs up the local `devcontainer exec` and reaps it, so no finished process is left behind. Tasks come from `.devcontainer/tasks.toml` (`[tasks.<name>]` with `cmd` and `icon`), in file order; a task's session has the task's name, and new terminals are `shell-1`, `shell-2` and so on. The session list is read with the container state (window open, focus, ⌘R, at most once per 5 seconds) and only while the container runs; Start, Stop and New terminal read it again when done. Gotcha: Start runs `devcontainer exec` with no TTY, so the session got no `TERM` and Claude Code drew plain white text; Lookout now starts and attaches every session with `TERM=xterm-256color` and `COLORTERM=truecolor`. An exited task's abduco server keeps its name until it is stopped, so Start on an exited task stops it first, then starts it. The Sessions and Tasks views copy the demo's sizes and colors exactly; they are laid out with fixed edge constraints, because a stack view put the bar at the bottom. M2 results on the Mac (Dec 6 2026): passed. Idle CPU was 0.0% with no wakeups while a terminal was open, sessions kept running after their windows closed, × ended them with no child processes left, and Claude Code ran in full color. Copying in Claude Code needs Shift-drag to select, because Claude Code takes the mouse. Left out on purpose: the demo's last-lines previews (v1.1) and the pulsing working dot (idle budget). The Sessions and Tasks count badges move to M3, Edit tasks.toml to M4, and the sidebar toggle was added with the M1 look.

## Resource budget

The release gate is a measured budget: v1 ships only when every row passes on an Apple Silicon Mac with two projects open.

| State | CPU | Memory (Lookout) | Child processes | Wakeups |
| --- | --- | --- | --- | --- |
| No Lookout windows open | none (app has quit) | 0 MB | 0 | 0 |
| One project window, no files changing | 0.0% | under 40 MB | 0 | 0 per second |
| Claude editing files, project window open | one short burst per batch of edits | no lasting growth | one `git status`, then it exits | only on file events |
| Two project windows + 3 file windows | 0.0% when idle | under 70 MB | 0 | 0 per second |
| Refresh (⌘R) on a 5,000-file repo | one burst | no lasting growth | `git` runs, then exits | none after |

**How to measure:** Activity Monitor (CPU, memory, Energy tab); `powermetrics --samplers tasks` for wakeups; `ps -ax -o ppid,pid,command` for child processes; `docker exec <container> ps -ef` to confirm a stopped session left nothing behind; Instruments Allocations for memory growth after 50 refreshes.

**What keeps it small:** shelling out to `git`, `docker` and `devcontainer` only on demand instead of holding long-lived clients; loading syntax definitions lazily per language; rendering only visible rows in trees and lists; no web view anywhere.

## Risks and open questions

The main risk is sessions you forget: they keep using CPU and memory in the container until stopped, so the Sessions view makes them visible and easy to stop.

| Risk | Impact | Mitigation |
| --- | --- | --- |
| Forgotten sessions keep running in the container | CPU, memory and ports stay in use | Sessions view lists every session with a Stop button; stopping the container ends them all |
| abduco missing from the container image | Terminals cannot persist | Check for abduco when a project opens; show how to add it to the Dockerfile or `postCreateCommand` |
| Output printed while a session is detached is not kept | Server logs from while you were away are gone | Claude Code redraws its screen on reattach; `lk` in v1.1 adds an output buffer for everything else |
| File events from the container mount arrive late or not at all | The Changes list lags behind Claude | Test it in the gate before M0; focus and ⌘R still refresh as a fallback |
| Kiri's idle sleep pauses a running container | Claude Code or a dev server stops responding until woken | Tested in the gate before M0. If Kiri doesn't work out, another runtime such as OrbStack can replace it, and Lookout keeps working because it uses only standard `docker` commands |
| The Dev Containers CLI needs Node.js and starts slower than a native tool | Each `up`, `exec` and `read-configuration` takes a moment to start | Use only `up` (with `--override-config` and `--remove-existing-container`), `exec` and `read-configuration`. Status and stop come from Kiri's bundled `docker`. A native tool such as devcontainer-rs can replace the CLI later if it gains image label and `appPort` support |
| Published ports are fixed when a container is created | A port clash found later needs a container recreate | Check host ports before Start and Rebuild; pass the remap as a config override to `devcontainer up` |
| AppKit from Rust is verbose | Slower UI work, mainly the diff view | Keep views read-only and simple; fall back to a thin Swift view for the diff only if objc2 blocks progress |
| The terminal view is copied code that Lookout maintains | Input, drawing and IME bugs are Lookout's to fix; cterm fixes don't arrive on their own | Keep the copy small and pinned to one cterm rev; review cterm's changes when moving to a new rev |

**Open questions**

- [ ] Decided: closing a terminal, task or project window never stops its command; it keeps running in an abduco session until stopped from Sessions or by stopping the container.
- [ ] Decided: local file changes arrive through file events while the project window is open; focus and ⌘R also refresh, at most once every 5 seconds.
- [ ] Decided: closing a project window leaves its container running; the container stops only when you click Stop or Rebuild.
