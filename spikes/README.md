# M0 spikes

Three small Rust programs for milestone M0 in `LOOKOUT_PLAN.md`. They run only on macOS. On Linux they build, and the tests run, but the programs just print a message and exit.

- `terminal-attach`: opens a Terminal.app window attached to an abduco session inside a dev container. It finds and focuses that window again by its title.
- `outline-view`: one AppKit window with an `NSOutlineView` that shows a folder tree, written in Rust with objc2.
- `terminal-view`: a terminal inside the app's own window instead of Terminal.app, attached to the same kind of abduco session. The plan now uses this instead of `terminal-attach`.

## Build and test

The Mac has no Rust, so the programs are built on the Tart macOS VM `rtc-build` (it has Xcode and Rust) and run on the Mac. The VM shares the repo folder, so the built programs show up in `spikes/bin/`.

1. On the Mac, start the VM with the repo shared:
   `tart run rtc-build --no-graphics --dir=dev_container_image:/Volumes/HDD/Projects/dev_container_image`
2. In the dev container or on the Mac: `spikes/vm-build.sh`. It logs in to the VM over SSH (`admin`, address `192.168.64.8`, or set `VM_HOST`), builds, signs, and copies the programs to `spikes/bin/`.
3. On the Mac: `spikes/test-on-mac.sh`. It runs every terminal-attach and terminal-view step below and prints PASS or FAIL for each. When a window has to close, it asks you to close it. For terminal-view it also asks you yes/no questions. `spikes/test-on-mac.sh view` runs only the terminal-view steps. Results go to `spikes/results.txt`.

The Rust tests run in the dev container: `cargo nextest run`.

## terminal-attach

Commands:

| Command | What it does |
|---|---|
| `attach <workspace-folder> <session> [command...]` | Focuses the window for this session if it is open. If not, opens a new Terminal window that runs `devcontainer exec ... abduco -A <session> <command>`. The command defaults to `bash`. |
| `focus <workspace-folder> <session>` | Only focuses. Prints whether a window was found. |
| `sessions <workspace-folder>` | Lists the abduco sessions in the container. |
| `windows` | Lists every Terminal tab: window id, tty, busy, custom title. |

The tab's custom title is `Lookout — <folder name> — <session>`. Matching uses the custom title, because the Terminal profile can add the running command to the window title. The title must match exactly, including case. Only a tab that is still running something counts, so a tab left open after its command exited is skipped and a new window opens. Session names may use letters, digits, `.`, `_` and `-`, and may not start with `.` or `-`.

Known limits, left for M2:

- Two projects with the same folder name get the same title, so one can focus the other's window.
- `sessions` cannot tell "no sessions" apart from "the container is not running". Both exit with code 1, and both are reported as success.

The first run asks for permission to control Terminal. Allow it. If you said no, turn it on in System Settings → Privacy & Security → Automation.

### Test steps (the M0 done-when check)

Passed on Dec 6 2026 on macOS 27. Every step below passed, including the Claude Code title check.

`test-on-mac.sh` does these steps. To do them by hand, run from the repo root on the Mac with `T=spikes/bin/terminal-attach`.

1. Start the test project: `devcontainer up --workspace-folder gate-m0/fixture`.
2. `$T attach gate-m0/fixture ticker sh -c 'while true; do date; sleep 1; done'`. A Terminal window opens with the title `Lookout — fixture — ticker` and prints the time.
3. Run the same command again. It should print "focused the existing window" and bring that window to the front. No second window opens.
4. Close the Terminal window. Click Terminate if Terminal asks.
5. `$T sessions gate-m0/fixture`. The `ticker` session is still listed.
6. Run the attach command from step 2 again. A new window opens and the time keeps printing. The session was not restarted.
7. Repeat steps 2 to 6 with `$T attach gate-m0/fixture claude claude`. While Claude Code runs, run `$T windows` and `$T focus gate-m0/fixture claude`. This checks if Claude Code changes the tab title and breaks find-by-title.

Detach from abduco without closing the window: press `Ctrl-\`.

## outline-view

```sh
spikes/bin/outline-view gate-m0/fixture
```

Passed on Dec 6 2026: a window shows the folder tree. Folders open when you click the arrow. The `.git` folder is hidden. Closing the window quits the app. With no argument it shows the current folder.

## terminal-view

```sh
spikes/bin/terminal-view <workspace-folder> <session> [command...]
```

Opens one window with a terminal that runs `devcontainer exec --workspace-folder <folder> abduco -A <session> <command>`. The command defaults to `bash`. The window title is `Lookout — <folder name> — <session>` until the program sets its own. Closing the window quits the app and only detaches, so the session keeps running. Session names follow the same rules as terminal-attach.

The view code is copied from [cterm](https://github.com/KarpelesLab/cterm) (MIT, rev `d502d69`) and trimmed: `terminal_view.rs`, `cg_renderer.rs`, `keycode.rs` and `clipboard.rs`. The license is in `terminal-view/LICENSE-cterm`. The terminal engine comes from cterm's `cterm-core` and `cterm-ui` crates, pinned to the same rev.

- Kept: typing, IME input, colors, scrollback, text selection, copy and paste (bracketed paste), mouse reporting, links (Command-click), and inline images.
- Removed: cterm's daemon, file transfers, notification bar, templates, tab colors, signal and debug menus, image menus, file drag and drop, and its config file. The font is Menlo 13 and the theme is cterm's dark theme.

Passed on Dec 6 2026 on macOS 27. Every step below passed. Also checked by hand: Command-click links, mouse clicks inside vim (`set mouse=a`), and an inline image (iTerm2 `OSC 1337`). IME input is not tested.

Test steps (`test-on-mac.sh` does these):

1. `spikes/bin/terminal-view gate-m0/fixture claude claude`. A window opens with Claude Code in it.
2. Check typing, colors, scrolling, and select plus Command-C.
3. Close the window. The `claude` session still runs in the container.
4. `spikes/bin/terminal-view gate-m0/fixture claude`. The window shows the same session.
