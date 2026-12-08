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

**Stack:** Rust with `objc2` AppKit bindings (native windows, outline and table views, text views); `git`, the official [Dev Containers CLI](https://github.com/devcontainers/cli) (`devcontainer`, which runs on Node.js) and the `docker` CLI that ships inside [Kiri](https://github.com/libracoder/kiri), all called as processes. Containers run on Kiri, a lightweight Rust container runtime: its bundled `docker` (linked at `~/.kiri/bin/docker`) reaches Kiri through `~/.kiri/run/docker.sock`, and `kiri engine status --json` reports whether Kiri itself is running. Node.js is installed only for the Dev Containers CLI; nothing else is installed. tree-sitter grammars and queries from `arborium` for highlighting, built per file and dropped after (first `syntect`, changed in M4 for memory); `similar` for line diffs; `cterm-core` and `cterm-ui` (MIT) for the terminal engine, with cterm's AppKit terminal view copied and trimmed, as proved in `spikes/terminal-view`.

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

From M0 on, every milestone is built and tested against the two test projects in `gate-m0/fixture` and `gate-m0/fixture-b` (see [`gate-m0/README.md`](gate-m0/README.md)). They use the same host port, so the port remap can be tested. `gate-m0/fixture` is its own private repo, `lookout-fixture`, held as a git submodule (since M5, so test commits stay out of this repo); `fixture-b` uses this repo's git.

Each milestone also builds the look of what it adds, matching the demo: layout, icons, colors and the dark theme. A milestone is done only when its windows match [`LOOKOUT_DEMO.html`](LOOKOUT_DEMO.html), apart from the behaviours in Changes from the v1 demo. Animations that keep running while idle, such as the demo's pulsing dot, are left out because of the idle CPU budget.

M0 comes first because two things must work before any UI is built: attaching a Terminal.app window to an abduco session inside the container, and finding and focusing that window again by its title. The Dev Containers CLI evaluation above runs before M0. The M0 code is in [`spikes/`](spikes/README.md); its README has the steps to run it on the Mac. **Passed on Dec 6 2026** on macOS 27: the session survives closing the window and reattaches to the same process, a second attach focuses the open window, and Claude Code does not change the custom title, so find-by-title works while it runs. Found along the way: match on the tab's custom title, not the window title, because the Terminal profile can add the running command to the window title; skip Terminal windows with no tabs, such as Settings. A second spike, `spikes/terminal-view`, tries a terminal view inside the app instead of Terminal.app, using cterm's MIT-licensed terminal engine and AppKit view. **Passed on Dec 6 2026** on macOS 27: Claude Code runs in it with typing, colors, scrolling and copy working, and closing the window leaves the session running so it reattaches to the same process. Decided on Dec 6 2026: v1 uses this built-in terminal view instead of Terminal.app. M2 puts abduco behind the session backend interface, so a v1.1 milestone can swap in `lk` without UI changes.

M1 is in [`lookout/`](lookout/README.md). The project list is `projects.json`, a JSON array of folder paths, in `~/Library/Application Support/Lookout` by default. Lookout > Change Project List Location… moves it to another folder, for example a synced one: if that folder already has a list, Lookout uses it; if not, Lookout copies the current list there. Gotcha: an app opened from Finder gets a bare PATH without Homebrew or `~/.kiri/bin`, so at launch Lookout reads the PATH once from the login shell and puts `~/.kiri/bin` first. The container status sits at the top of the sidebar as in the demo (dot, name, Rebuild, one Start/Stop/Start Kiri button, and a gray `container <id>` line); the buttons and sidebar views use SF Symbols matching the demo's icons. Lookout reads `kiri engine status --json` before `docker ps`, because `docker ps` still answers after Kiri stops. M1 results on the Mac: passed. Idle CPU was 0.0% with no wakeups and no child processes, and the app quit after its last window closed. Projects window, project window, Stop/Start/Rebuild, Dock reopen, ⌘0, the list location and the demo-style status and icons all passed. The Kiri stop test was skipped. Later the M1 windows were made to match the demo exactly, the same way as M2: the Projects window has the drawn binoculars icon (also the Dock icon), custom rows with a color dot picked from the folder name, and a ⋯ menu with Remove (not in the demo); the Projects window is 520×800 and the Dock icon always brings it up; the project window is 660×780, fixed at 660 wide, with a fixed 196 pt sidebar, custom sidebar items, Sessions selected at open, and the demo's dark title bars; the project window's title bar and sidebar are frosted glass through the native `NSVisualEffectView`, as the demo's are. Gotcha: macOS 27 hides menu item images unless `preferredImageVisibility` is set to visible, so the Remove item sets it. Gotcha: an SF Symbol scaled into a fixed box draws smaller than its point size, so icons are drawn at a set point size instead. Terminals keep the default text color, so programs such as Claude Code are not tinted. Errors stay as a red strip at the top of the right pane instead of the demo's fading toast, since that needs a timer. The sidebar toggle button at the left of each view's bar hides the sidebar and shows the demo's 46 pt icon rail: the container button with its status dot (it opens the sidebar again), the six views, and + New terminal under Sessions while the container runs. The rail leaves out the demo guide and, until their milestones, the count badges.

M2 is in [`lookout/`](lookout/README.md) too. The terminal view from `spikes/terminal-view` is now the crate `lookout/terminal`, trimmed to what Lookout uses. Gotcha: the spike redrew by polling every 16 ms on a background thread, which breaks the zero-wakeup idle budget, so the reader thread now asks the main thread to redraw only when output arrives. Closing a terminal window removes its view, which hangs up the local `devcontainer exec` and reaps it, so no finished process is left behind. Tasks come from `.devcontainer/tasks.toml` (`[tasks.<name>]` with `cmd` and `icon`), in file order; a task's session has the task's name, and new terminals are `shell-1`, `shell-2` and so on. The session list is read with the container state (window open, focus, ⌘R, at most once per 5 seconds) and only while the container runs; Start, Stop and New terminal read it again when done. Gotcha: Start runs `devcontainer exec` with no TTY, so the session got no `TERM` and Claude Code drew plain white text; Lookout now starts and attaches every session with `TERM=xterm-256color` and `COLORTERM=truecolor`. An exited task's abduco server keeps its name until it is stopped, so Start on an exited task stops it first, then starts it. The Sessions and Tasks views copy the demo's sizes and colors exactly; they are laid out with fixed edge constraints, because a stack view put the bar at the bottom. M2 results on the Mac (Dec 6 2026): passed. Idle CPU was 0.0% with no wakeups while a terminal was open, sessions kept running after their windows closed, × ended them with no child processes left, and Claude Code ran in full color. Copying in Claude Code needs Shift-drag to select, because Claude Code takes the mouse. Left out on purpose: the demo's last-lines previews (v1.1) and the pulsing working dot (idle budget). The Sessions and Tasks count badges move to M3, Edit tasks.toml to M4, and the sidebar toggle was added with the M1 look.

M3 is in [`lookout/`](lookout/README.md) too. One git read is `LC_ALL=C git --no-optional-locks -C <project>` (English messages, so "not a git repository" matches on any Mac language) running `rev-parse --show-prefix`, `status --porcelain -z --untracked-files=all --no-renames -- .`, `diff --numstat -z --no-renames HEAD -- .` (the empty tree before the first commit) `ls-files -z --cached --others --exclude-standard` and `ls-files -z --others --ignored --exclude-standard --directory` (ignored folders as one entry each), in the background. Gotcha: plain `git status` rewrites `.git/index`, which fires a file event and loops, hence `--no-optional-locks`. Gotcha: the test projects live inside this repo, and git's paths are relative to the repo root, so the prefix is stripped and paths outside the project are dropped. New files count their lines from the file, binary files get no counts. Reads happen with the state reads (window open, focus, ⌘R, same 5 s throttle) and on file events, following VS Code: FSEvents on the project folder and on the repo's git folder (from `rev-parse --absolute-git-dir`, watched too when it is outside the project, as with the fixtures, so commits show), on the main dispatch queue with 1 s latency to batch changes, so no thread or timer is added. Skipped, as in VS Code's default `files.watcherExclude`: `.git/objects`, `.git/subtree-cache` and files inside `node_modules/<package>/`; also git's `.lock` files. Git runs only while the window is in front (key), as VS Code's Git extension waits for focus; otherwise the change is noted and read when the window comes to the front. Line counts are read only while Changes is open (`diff --numstat`), and opening Changes reads them if the last read had none. Git does not count lines in new files, so Changes reads them from disk, one file at a time in the background and only for rows on screen (also as they scroll into view); a file is read again only when its size or modification time changes, and files over 8 MB get no count. The Files view shows no counts, a change from the plan made on request. An untracked nested repo comes from git as `dir/` and shows in Changes by its folder name with a folder icon. If a git read fails, the error stays in the red strip only until a read works, and Files and Changes say "Could not read git" instead of "Loading…". A change during a read gives one more read after it. In a folder that is not a repo, file events run no git; they only check whether `.git` has appeared in the folder, and then reads start as usual. A `git init` in a parent folder shows on focus or ⌘R. Gotcha: FSEvents reports real paths (`/private/var` for `/var`), so the watched folders are resolved first. Changes is sorted by path. Files follows VS Code's Explorer: every file shows, ignored ones with gray names, and an ignored folder (or an untracked nested repo, which git also lists as one folder) is read from disk only when opened; VS Code's default `files.exclude` names stay hidden. Status letters and colors are VS Code's: M, U (untracked), A (added to the index), D, ! (conflict), and a folder takes the color of the first change inside it, deletes not counted, with a dot on the right. In Files every folder starts closed, and opening one shows one level; its subfolders stay closed. Files and Changes are view-based `NSTableView`s, so only rows on screen are built; the bar is shared with the other views. File and folder icons come from file-icons/vscode (MIT): its five WOFF2 icon fonts and theme JSON, shipped in the app bundle's `Resources/icons` and read at runtime; each icon is a glyph drawn in its theme color, 14 pt times the theme's size. Files match by full name, then the longest extension, as VS Code does. Badges and ⌘1 are as listed below, except that the sidebar Tasks badge is hidden at 0. Files and Changes say "Loading…" until the first git read is done. Differences from the plan: after review, file events follow VS Code (skip list, git folder watched, 1 s batching, git only while in front) instead of the planned skip list (`.git/objects`, `.git/logs`, any `.lock`), 0.5 s and "visible"; git errors show in the red strip instead of being kept with the repo; badge pills use radius 7.5, half their 15 pt height, which is what the demo's radius 8 draws as; the file icons are the full file-icons/vscode set instead of the demo's 31 Material SVGs, so folders use one plain gray folder glyph, the same open or closed, except for the theme's 45 named folders; Files lists ignored files too, and status letters and colors are VS Code's (adds U and !) instead of the demo's M amber, A green, D red, with the folder dot on the right instead of after the name; the folder chevrons are VS Code's codicons (16 pt slot instead of the demo's 10 pt ▼ in 12 pt), file names and uncolored icons use VS Code's `#cccccc` instead of ink, and file and folder names are both bold on request instead of regular files and semibold folders. The sidebar was also changed on request: view icons are 18 pt in the sidebar and the rail, items and rail buttons sit 40 pt apart so the icons line up when the sidebar hides, and item names are always bold ink (the selected item no longer turns blue or semibold; its icon still turns blue).

M4 is in [`lookout/`](lookout/README.md) too. Clicking a file in Changes opens its diff window; in Files a file opens its file window, changed or not, as VS Code's Explorer does (built first as a diff for changed files, changed after testing), and the click still selects the row. A diff compares the working tree with `git show --textconv HEAD:./<path>`, the command VS Code uses (nothing on the old side before the first commit or for a new file), using the `similar` crate, and shows the whole file, as VS Code does. Like VS Code, it skips eol and smudge filters, so a Git LFS file shows its pointer. The HEAD side is sized first with `cat-file -s` (VS Code runs it too), and over 8 MB it is not read; VS Code has no such limit, but Lookout's memory gate needs one. Line endings are made the same (`\r\n` and a lone `\r` become `\n`) before diffing and coloring, as VS Code's editor does, so the diff, the colors and the change bars split lines at the same places; a change of line endings alone shows no changed lines. Syntax colors come from tree-sitter, through `arborium` (MIT or Apache-2.0), which bundles grammars and their highlight queries, with only 13 languages turned on: Rust, TOML, JSON, Markdown, HTML, CSS, JavaScript, TypeScript, TSX, Bash, YAML, Python and Dockerfile; other files are plain (changed after testing: built first with `syntect` and the `two-face` syntax set, see below). As in Zed, each capture name (`function.method`) takes the color of the longest dot-prefix in one `const` table (`function`); wider captures are painted first so nested ones win, and on the same range the earlier query pattern wins, as in tree-sitter-highlight. The queries that come with the plain grammar crates left colors out (Markdown bold, italic, code and links not colored at all, quotes plain, the TOML ` = ` colored with the key); Helix and Zed ship their own queries for this reason. arborium fixes TOML, but its Markdown has no inline part, so Lookout has its own Markdown queries in `lookout/queries/` and the inline grammar from `tree-sitter-md`; any other language with a problem gets a file there the same way. Zed's queries are GPL and are not used. The grammars are C, so clippy for macOS runs in `vm-build.sh` on the VM; Linux clippy runs in the container. The colors follow the syntax table above, plus, to match VS Code, Markdown bold and italic, inline code and code blocks in the string color, link text and URLs in the function color, list bullets in the keyword color, quotes in the comment color, and HTML attribute names in the type color. The language is picked by full file name, then extension, then the first line (`#!/bin/bash`); unknown files are plain. Each time a file is colored, the grammars it needs are compiled into a local `GrammarStore` and dropped when coloring ends; measured on Linux with the `samples/` files, coloring peaks at 7.8 MB for the HTML file (with JavaScript and CSS inside), 1.6 MB for Markdown and 6.3 MB for Rust, in 11–47 ms. With `syntect`, a syntax set kept for the whole run held about 13 MB for Rust, 20 MB for Markdown and 47 MB for HTML once used; loading it per file and dropping it after still left 77–93 MB on the Mac, because syntect builds 17–51 MB of compiled rules per language while coloring and macOS keeps that freed memory (`heap` showed 29 MB live). Files over 2 MB are shown without colors. A line over 20,000 characters is shown without colors and the rest of the file keeps them, as VS Code does (`editor.maxTokenizationLineLength`). Reading the file, its HEAD text, the diff and the colors all happen in the background. The code is a view-based `NSTableView` whose rows each draw themselves in one view, so only rows on screen exist. Tabs are drawn as spaces to the next stop of 4, so line widths can be measured for Inline's sideways scrolling. Updates use no timer: when the project window's file watcher fires, each open file or diff window of that project checks the file's size and change time and every entry at the top of the git folder except `index.lock`, as VS Code's git watcher does (a commit, reset or checkout changes `HEAD`, `index` or `ORIG_HEAD` there), in the background, and reads again only if one changed; a window that is not in front checks when it comes to the front. File windows stay open when their project window closes and check when they come to the front. Closing a window frees its rows and text. In a folder that is not under git, or when git fails, a file window shows no change bars. If a new window would go off screen, it is centered and the cascade starts again from there. Code can be selected as in VS Code: drag (the mouse is tracked in a loop with periodic events, so holding it past the top or bottom keeps scrolling and selecting; the loop also takes scroll-wheel events, so the wheel scrolls and extends the selection while the button is down), Shift-click to extend, double-click for a word, triple-click for a line, Cmd+A, and Cmd+C (with nothing selected it copies the whole line); in Side by side a selection stays in the half it started in. Like VS Code (`editor.scrollBeyondLastLine`), the code scrolls on past the last line until that line is at the top: the table makes itself taller than its rows (a bottom content inset on the scroll view made only the top row take clicks). The table is a subclass that takes the mouse itself, so the table's own row selection is never used. Columns count tabs to the next stop of 4, as the drawing does. Differences from the plan: two new empty states, "Binary file" / "Lookout shows text files only." (a NUL byte in the first 8 KB, git's rule) and "File too large" / "Lookout shows files up to 8 MB."; in Side by side long lines are cut off at the edge of each half instead of each half scrolling sideways on its own, so both halves scroll together in one table; Edit tasks.toml shows only when `.devcontainer/tasks.toml` exists; the status letter in the title bar is shown on diff windows only; in Files a changed file opens its file window, not its diff, as in VS Code's Explorer; deleted files are left out of Files (M3 showed them struck through); added after the plan, as asked: text selection and copy, scrolling past the last line, and syntax colors for Markdown and HTML markup. M4 results on the Mac: checked by hand so far: clicking any line, dragging, holding past the edge, the wheel while dragging, Cmd+C, Files opening file windows and Changes opening diffs all work. In the first `test-on-mac.sh m4` run everything else passed, but Lookout used 104 MB against the 70 MB gate, idle CPU read 0.6% (with no wakeups), Cmd+A did nothing (NSTableView turns off Select All unless several rows may be selected; fixed by allowing that), and the deleted-file message was skipped. In the retest Cmd+A, the open diff updating and the deleted-file message passed; the memory and idle checks got no reading. In a second retest (`test-on-mac.sh m4-retest`, now only the memory and idle checks) with a JSON file, a TOML file and a plain-text diff open, Lookout used 57 MB, idle CPU was 0.0% with no wakeups, and no git process was left. The 104 MB in the first run (since fixed by dropping the syntax set after each file) came after Rust, Markdown and HTML files had been opened: each language's compiled rules stay in memory (about 13 MB for Rust, 20 MB for Markdown, 47 MB for HTML, which also loads JavaScript and CSS, measured on Linux). With that fix, a run with `LOOKOUT_DEMO.html` open still measured 77 MB, and a later one 77–93 MB, which led to the switch to tree-sitter; the fixture now has `samples/` (an HTML, a Markdown and a Rust file) for the retest, which also records `heap` and `vmmap` summaries to show where the memory goes. After the switch, `test-on-mac.sh m4-retest` passed: 58 MB with the three samples open, idle CPU 0.0% with no wakeups, and the colors right. Left for later: the script saw 85 MB right after launch, and macOS reported a 110 MB peak between checks; neither is looked into yet.

M5 is in [`lookout/`](lookout/README.md) too. History reads the first 50 commits with `git log --branches --remotes HEAD --topo-order --decorate=full -z -n50` (VS Code's `scm.graph.pageSize`); a Load more row at the end reads the log again with 50 more in one command, so commits made since the last read can't shift a page and show twice. `--decorate=full` keeps a local branch named like `feature/x` from being read as a remote branch. `--all` is not used, because it would show stashes; VS Code's graph leaves them out too. Whether a commit is on a remote is read with its files, when it is selected (`git rev-list -n1 <hash> --not --remotes`), and shows "not pushed"; the first build kept a set of every unpushed commit's hash, which could grow without limit. HEAD's hash is read with the log (`rev-parse --verify -q HEAD`), so the uncommitted row still shows when HEAD is further down than the commits read. The graph lanes follow the demo's `lanesFor`, and each row draws its own slice of the graph, so only rows on screen exist. A commit's files are read when it is selected (`git diff --name-status` and `--numstat`, against the first parent, or the empty tree for the root commit) and dropped when another is selected. The commits, the graph and the details belong to the History view and are dropped when you leave it; away from History nothing reads the log. The log is read again after a git read only if an entry at the top of the git folder or a file under `refs/` changed (the M4 rule plus `refs/`, because a fetch or push changes only files under `refs/remotes`; for a worktree, the main git folder from `commondir` is checked too), and the selection is kept by hash. Branch, upstream and ahead/behind come from adding `--branch` to the `git status` M3 already runs, so they use the last fetched refs and no extra process runs. The footer shows on every view. Pull, Push and Fetch run plain `git pull`, `git push` and `git fetch` with your own Git config and keys, and only from a click; this is the only code that runs them. Every git call now sets `GIT_TERMINAL_PROMPT=0` and gets no input, so a missing password fails with git's message instead of hanging. Errors go to the red strip with git's last lines; success shows nothing. Gotcha: `gate-m0/fixture` was a folder in this repo, so test commits and Push would have gone into this repo and to GitHub; the fixture is now its own private repo, [`lookout-fixture`](https://github.com/siammridha/lookout-fixture), held here as a git submodule, and the M5 test points its `origin` at a local bare repo, works on a branch `m5-test`, and puts everything back at the end. Differences from the plan: with no upstream or a detached HEAD, Pull and Push are dimmed and say "No upstream branch", and a detached HEAD shows its short hash (a `head` field was added to `Branch` for it); outside git the footer shows only the claude part; the claude part has two states, running and not running, because working and idle need the session output; a commit's files come from a small new `parse_name_status` parser (the letters from `git diff --name-status` differ from `git status`) and are returned as the existing `Change` type instead of a new `CommitFile`; a root commit's diff bar reads `empty → <hash>`; line counts are read while History is open too, for the uncommitted row; titles in the details are one line, cut short with "…"; the hash chips and the sync buttons are two new kinds of the flat button; after the Mac test you asked for History to show only the list at first, with the details opening under it on a click (nothing is selected first, and a second click on the selected row closes them) and a line you drag to set their height, so the fixed 1.25 : 1 split became an `NSSplitView` that saves the height (`autosaveName`) and starts at 1.25 : 1. M5 results on the Mac: all passed (the marker showed +2 because it had two added lines, which is right).

### Look still to build, per milestone

A review of [`LOOKOUT_DEMO.html`](LOOKOUT_DEMO.html) on Dec 6 2026 found these parts not built yet. Each milestone builds its parts with the demo's exact sizes and colors, the same way M1 and M2 were done. All values are the demo's dark theme; 1 CSS px = 1 pt.

**Colors still to add** (next to the ones in `style.rs`)

| Name | Value | Used for |
| --- | --- | --- |
| M (amber) | `#f0b429` | M status letter and name, folder change dot, Changes rail badge, `→ :3000` remap note, "not pushed", the uncommitted row in History |
| sel | `#13304f` | selected row in Files, Changes and History |
| badge gray | `#4a4a4e` | Sessions and Tasks rail badges, Ports rail badge with nothing listening |
| code bg | `#050506` | file and diff window code |
| addbg / delbg | `#0f2617` / `#2c1214` | added / removed diff lines |
| hatch | `#141416` on `#050506` | empty side of a side-by-side diff, 4 pt diagonal stripes |
| line number | `#7a7a82` | line numbers in file and diff windows |
| syntax | keyword `#d38cf0`, string `#a5d68a`, number `#f5a35a`, function and key `#7cb4ff`, type `#e8c46a`, comment `#7a7a82` italic, heading `#7cb4ff` bold | file and diff windows |
| segment | track `#3a3a3e`, selected `#636366` | Inline / Side by side switch |
| hash chip | `#22324a` with acc text | parent hashes in History details |
| lanes | `#0a7cff`, `#e8590c`, `#2b9a4a`, `#ae3ec9`, `#d6336c`, `#1098ad` | History graph lanes, in this order |

**M3 · Changes and Files** (built)

- **Changes view** (`.row.flat`): flat list, no tree. Rows 26 pt high, 12 pt left padding, 6 pt gaps; hover white at 6%, selected sel. Per row: the file icon 16×16; the file name 13 pt bold in its status color (VS Code's status letters and dark theme colors: M modified `#e2c08d`, U untracked `#73c991`, A added `#81b88b`, D deleted `#c74e39` and struck through, ! conflict `#e4676b`), at most 55% of the width; the folder 12 pt dim, truncated; `+n` green and `−n` red in 12 pt SF Mono; the status letter 14 pt wide, bold SF Mono, in its status color. Click opens the diff window (M4; until then nothing). Empty state "No changes" / "Working tree matches HEAD." No Since HEAD / Last turn switch (last turn is removed).
- **Files view** (`.tree`): the tree on win, 4 pt top and bottom padding, rows as above with 10 + 14 pt per level indent. Folders: VS Code's codicon chevron-down, 16 pt in a 16 pt slot, `#cccccc` (chevron-right when closed), the folder icon (open or closed), the name 13 pt bold like files, in the color of the first change inside (deletes not counted), and a 6 pt dot in that color on the right. Ignored files and folders have gray names `#8c8c8c` and no letter. Other names use VS Code's foreground `#cccccc`. As in VS Code, an icon with no theme color (such as the plain folder) takes its name's color, so it is tan, green or red with a change, gray when ignored. Changed files show the letter only; line counts are only in Changes. Click on a folder opens or closes it, and the open or closed folders stay that way while the window is open. Click on a file opens its file window, as in VS Code (M4). Deleted files are left out, as in VS Code's Explorer (changed in M4; M3 showed them struck through).
- **File icons**: the file-icons/vscode set (MIT): colored glyphs from its icon fonts, picked by `file-icons-icon-theme.json` (full file name, then the longest extension, else the plain file glyph). Folders use the plain gray folder glyph, the same open or closed, except the theme's named folders.
- **Count badges on the sidebar** (`.cnt`): 11 pt semibold SF Mono, padding 1×6 pt, radius 8, fill `#3a3a3e`, ink text, at the right of the item. Changes shows the changed-file count when above 0; Sessions the session count when above 0; Tasks the task count, always.
- **Count badges on the rail** (`.rbb`): at the top right of the button (1 pt from the top, 0 from the right), at least 15×15 pt, radius 8, 10 pt bold SF Mono. Changes: amber fill with `#1d1d1f` text. Sessions: badge gray with ink text. Tasks: the number of tasks not started, badge gray. The Sessions rail tooltip becomes "Sessions (n)".
- **⌘1** shows the Changes view of the front project window.
- Left out: the row's amber flash when a file changes (an animation).

**M4 · File and diff windows** (built)

- **Window**: 660×440 pt, each new one 30 pt right and down from the last, up to 6 steps. Title `<file> — <project> · working tree` (or `· viewer` for a file, `· <hash>` for a commit). The status letter (12 pt bold SF Mono, status color) sits at the right of the title bar in a title bar accessory.
- **Bar**: the path 12 pt SF Mono, then `HEAD → working tree` (or `<parent> → <hash>`) 12 pt dim; on the right the Inline / Side by side switch and, for a changed file that still exists, **Open file** (small button).
- **Switch** (`.seg`): track `#3a3a3e`, radius 7, 2 pt padding and gap; each part 12 pt, padding 2×10 pt, at least 22 pt high, radius 5; the selected part `#636366`, semibold, with a 1 pt shadow.
- **Code** (`.code`): code bg, 12.5 pt SF Mono, line height 1.6. Inline diff columns: old line number 3.4 em, new line number 3.4 em, sign 1.6 em, then the code; numbers right-aligned in line-number gray with 8 pt right padding; added lines addbg with a green `+`, removed delbg with a red `−`. Side by side: two such columns with a 1 pt line between, old on the left, new on the right; the missing side of a change is hatched.
- **File window**: a 4 pt bar at the left of each line (green for an added line, acc for a changed one, compared with HEAD), the line number 3.6 em, then the code. Syntax colors from the table above.
- **Empty states**: "File no longer exists" / "It was deleted from the working tree."; "Nothing to compare".
- **Edit tasks.toml** small button in the Tasks bar, opening `.devcontainer/tasks.toml` in a file window.
- **One window each**: a working-tree diff, a commit diff and a file view of the same file are separate windows; asking for one already open brings it to the front. **Open file** opens the file window.

**M5 · History and sync** (built)

- **History view**: only the list at first; clicking a row opens its details under the list, with a 1 pt line between that you drag to change the details' height (kept across views and launches). Clicking the selected row again closes the details. Both on win.
- **Commit rows** (`.hc`): 50 pt high, 4 pt left and 10 pt right padding; hover white at 5%, selected sel. The graph column is 12 + 16 pt per lane wide plus 2 pt: lanes 2 pt wide in the lane colors, curved where they join or split; each commit a 5 pt radius dot with a 2.5 pt ring in its lane color, hollow (side fill) for a merge. Text: the message 13 pt semibold, truncated, after the ref pills; under it 12 pt dim `<hash> · <author> · 2h ago`, the hash in acc SF Mono.
- **Ref pills** (`.ref`): 11 pt semibold SF Mono, padding 3×6 pt, radius 4, the lane color at 18% with a 1 pt border at 45% and lane-colored text. The current branch reads `HEAD → main` on a solid lane color with white text; remote branches have a dashed border and no fill.
- **Uncommitted row** at the top: "Uncommitted changes" / "n files · working tree", with a dashed amber lane and a dashed amber hollow dot.
- **Details** (`.hd`): 12 pt top and bottom padding. The message 15 pt semibold; `<hash> · <author> · <date, medium date and short time>` 12 pt dim; then "Parent" or "Merge of" with hash chips (12 pt SF Mono, padding 2×6 pt, radius 4) that select that commit, "Root commit" for the first, and "not pushed" in amber semibold. Merges add "Changes brought in, compared with first parent". Then one row per file: status letter, icon, path in its status color, `+n −n`; click opens the commit diff, compared with the first parent (`empty` for the root commit). For the uncommitted row: "Compared with HEAD (<hash>)" and the changed files, or "Working tree clean."
- **Footer on every view** (`.foot`): a 1 pt line on top, padding 5×10 pt, 12 pt dim, 8 pt gaps. Left: `⎇ <branch>` in ink semibold, then the Pull and Push buttons (`.sy`, tooltips "Pull n commits from origin/main" and "Push n commits to origin/main"): 22 pt high, padding 0×4 pt, radius 5, 12 pt semibold SF Mono dim with a 12 pt down or up arrow and the count; acc when the count is above 0; hover shows a 1 pt line border and `#3a3a3e` fill. Then the Fetch button in the same style. A small native spinner shows only while a sync runs. Right: an 8 pt dot (green, or dim) and `claude running` or `claude not running`, read from the session list.
- **⌘2** shows History, and the History item gets its dim `⌘2` hint.
- Errors from Pull or Push go to the red strip; the demo's success toasts are dropped.

**M6 · Ports and release**

- **Ports view** rows (`.sr`, the M2 row): the globe tile with a green dot while listening; `localhost:<port>` 14 pt bold; when remapped, `→ :<port> in container` 11 pt SF Mono amber; the tag `listening` (green) or `not listening` (gray); under it 12 pt SF Mono dim `appPort <port>` or `<port> is taken by <project>`. Right: **Copy URL** and **Open in browser** buttons in the Stop button style with the `doc.on.doc` and `arrow.up.right.square` symbols. Under the list the dim note: "Ports come from `appPort` in devcontainer.json. When another open project already publishes the same port, Lookout maps this one to the next free port on your Mac." Empty state "No ports" / "Add appPort to devcontainer.json."
- **Ports badge**: in the sidebar (`.pc`) `<listening>/<total>` in 11 pt semibold SF Mono, padding 1×6 pt, radius 8, `#3a3a3e` with dim text, or green at 22% with green text when any port listens. On the rail the listening count, green with white text, or badge gray at 0. Rail tooltip "Ports: x of y listening".
- **Menu bar** as in the demo: the Lookout menu gets About Lookout and Projects… (⇧⌘0); a File menu with Open Project… (⌘O) and Projects… (⇧⌘0); the Window menu keeps Projects (⇧⌘0, today ⌘0) and lists each open window with its project's color dot.
- **Ports buttons**: Open in browser opens `http://localhost:<port>` in the default browser; Copy URL puts it on the clipboard.
- **Window places**: each further project window opens 48 pt left and 36 pt down from the last, as the demo staggers them.
- **Container Stop and Rebuild** close that project's terminal windows, since their sessions end, as in the demo. Check what Lookout does today and match it.
- Then the last look check of every window against the demo.

Still left out on purpose: the float-on-top button, the demo guide (window, sidebar item, "Views" header and rail button), toasts and notifications, last-lines previews (v1.1), the Last turn switch, Claude's working and idle states (dot, tag and footer text; they need the session output), the pulsing dot, the row flash and the window flash when an open window is brought forward (animations), and the project dot in window titles (a native title can't show it). Drawn by macOS, not Lookout: the desktop, menu bar clock, Dock, traffic lights, resize edges and narrow-screen stacking. Drawn by the real program in the terminal: the demo's fake terminal (prompt, input box, chips, status line).

**Coverage of every demo part**

`LOOKOUT_DEMO.html` marks each part with a colored outline and a label for its milestone (green M1–M2 built, blue M3, purple M4, orange M5, pink M6, dashed gray v1.1, dashed red left out). **Milestones** in its menu bar turns the marks off.

| Demo part (CSS) | Where |
| --- | --- |
| Projects window (`.pw*`), app icon, ⋯ Remove | M1, built |
| Title bars (`.tb`, `.tt`), frosted sidebar and rail (`.changesw`) | M1, built |
| Sidebar, container block, views (`.sb`, `.pj*`, `.nav`, `.si2`), rail (`.rail`, `.rb`, `.rst`), sidebar toggle (`.sbt`) | M1, built |
| Error strip (instead of `.toast`) | M1, built |
| Bar, buttons, rows, tags, empty states (`.bar`, `.sbtn`, `.pb`, `.sr`, `.tico`, `.tg2`, `.lnote`, `.empty`) | M2, built |
| Terminal window (`.tm`) | M2, built (real terminal) |
| Changes and Files (`.tree`, `.row`, `.fic`, `.st`, `.nums`, `.fdot`), badges (`.cnt`, `.rbb`), ⌘1 | M3 |
| File and diff windows (`.dhead`, `.seg`, `.code`, `.split`, `.gm`, syntax), Edit tasks.toml | M4, built |
| History (`.hist`, `.hc`, `.ref`, `.hd`, `.par`, `.hash`, `.ahead`), footer (`.foot`, `.sy`, `.spinr`), ⌘2 and its hint | M5, built |
| Ports (`.remap`, Ports `.sr`), Ports badge (`.pc`, `.rbb.g`), menu bar items (`.menu`, `.mi`, `.pdot`) | M6 |
| `.guide`, `.toast`, `.notes`, `.pv`, `.ib` float, `.pulse`, `.flash`, Last turn `.seg` | left out (see above) |
| `.mb`, `.clock`, `.desk`, `.wall`, `.dock`, `.lights`, `.rz`, `.narrow`, `.tin`, `.chip`, `.tsl`, `.slrow` | macOS or the terminal program |
| `.tabs`, `.tab`, `.ic`, `.si`, `.badge`, `.slm`, `.mnote`, `.tag`, `.sbn`, `.nsep`, `.si2.add`, `.si2.tk`, `.prow`, `--addhi`, `--delhi` | defined in the demo's CSS but never shown |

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

**Rust ownership rule:** data is owned by the code that uses it and is dropped as soon as that code is done. Nothing large is kept in a `static`, `OnceLock` or cache unless it is small and truly reused. Example from M4: the syntax set was kept in a `static OnceLock<SyntaxSet>`, so the unpacked rules of every language opened stayed in memory (about 13 MB for Rust, 20 MB for Markdown, 47 MB for HTML) and Lookout used 104 MB. The fix made the set a local in `highlight` (`let set = &two_face::syntax::extra_newlines();`), so Rust freed it when `highlight` returned; the tree-sitter version keeps the same rule with a local `GrammarStore`.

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
