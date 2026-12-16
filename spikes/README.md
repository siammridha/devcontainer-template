# Spikes

Small Rust programs that test an idea before it goes into Lookout. The first three are for milestone M0 in `LOOKOUT_PLAN.md`; `liquid-glass` is for V2-M0 in `LOOKOUT_V2.md`. They run only on macOS. On Linux they build, and the tests run, but the programs just print a message and exit.

- `terminal-attach`: opens a Terminal.app window attached to an abduco session inside a dev container. It finds and focuses that window again by its title.
- `outline-view`: one AppKit window with an `NSOutlineView` that shows a folder tree, written in Rust with objc2.
- `terminal-view`: a terminal inside the app's own window instead of Terminal.app, attached to the same kind of abduco session. The plan now uses this instead of `terminal-attach`.
- `liquid-glass`: every Liquid Glass part from the V2 demo, built with the real macOS parts, plus SF Symbol choices for each demo icon. Needs macOS 26 or later.

## Build and test

The Mac has no Rust, so the programs are built on the Tart macOS VM `rtc-build` (it has Xcode and Rust) and run on the Mac. The VM shares the repo folder, so the built programs show up in `spikes/bin/`.

1. On the Mac, start the VM with the repo shared:
   `tart run rtc-build --no-graphics --dir=dev_container_image:/Volumes/HDD/Projects/dev_container_image`
2. In the dev container or on the Mac: `spikes/vm-build.sh`. It logs in to the VM over SSH (`admin`, address `192.168.64.8`, or set `VM_HOST`), builds, signs, and copies the programs to `spikes/bin/`.
3. On the Mac: `spikes/test-on-mac.sh`. It runs every terminal-attach and terminal-view step below and prints PASS or FAIL for each. When a window has to close, it asks you to close it. For terminal-view it also asks you yes/no questions. `spikes/test-on-mac.sh view` runs only the terminal-view steps. Results go to `spikes/results.txt`.
4. To iterate on liquid-glass with Claude, start `spikes/watch-on-mac.sh` on the Mac once. It does what Claude writes in `spikes/build/verdict`:
   - `build` builds liquid-glass in the VM, then runs the steps. A failed build is written as a FAIL to `spikes/build/results.txt`, and the loop waits for the next verdict.
   - `rerun` runs the steps again with the last build.
   - `stop` ends the loop and leaves the app open; `done` ends it and closes the app.

   A verdict written during a run stops that run first. Each run uses a fresh copy of `spikes/mac-steps.sh`, so its steps can change without restarting the loop. The steps open the app, wait for the drawn-size labels to fill in and read the toolbar sizes. Then they press Measure now 5 times and, after each press, read every label named "… drawn size": 39 icons (27 in #3, 4 in the rail, Measure now, New terminal, Start, Open window and the 4 plain toolbar items). The step passes when every icon's shorter side reads exactly 20 pt (30 pt for the 4 rail icons) in all 5 reads. Last, Finder takes the front and the steps save the inactive window (`spikes/build/window-inactive.png`). Each step writes its name to `spikes/build/status` and PASS, FAIL or SKIP to the results; no step may take over 30 s. A FAIL pauses the run until Claude writes `spikes/build/continue` or `spikes/build/retry` (the same step again, with the functions reloaded from `mac-steps.sh`). Claude follows it all by running `spikes/watch.sh` as a Monitor, which prints each status change and the results lines added since.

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

## liquid-glass

```sh
spikes/bin/liquid-glass
```

One window on the V2 window color `#161618`, with our toolbar at the top as real macOS toolbar items ([Stop | Restart] [claude] [Build] [Test], [New Terminal | Refresh], [Pull | Push] and [Float], each icon a bold SF Symbol; items with no space between them become one `NSSegmentedControl`, and the rest are plain toolbar items. Right-click the toolbar and choose Customize Toolbar… to open macOS's own panel: while it is open every item is separate, so a space can go between any two, and when it closes, the items that touch become segmented controls again; changes are not saved, so a new launch starts with the default toolbar. Stop is a red `stop.circle`; clicking it turns it into a green `play.fill` Start, and clicking Start turns it back; Build a `hammer.fill` (the demo has no Build icon, so #3 leaves it out), Test the test task's icon, and claude the Claude logo in `#D97757` (from Bootstrap Icons, MIT, in `liquid-glass/src/claude.svg`); every toolbar icon is drawn with its shorter side at 20 pt, and the plain items' drawn size, button size and symbol name show in a list above the page buttons), and three pages picked below it.

**Sizes:** every button and icon size on our page and in our toolbar comes from `liquid-glass/sizes.json` (a width, height or icon size per button; null means fit the content). **Edit sizes** at the top of the page opens a window with a field for each one, and a change there is saved to the file. The app checks the file every 0.5 s and rebuilds the page and toolbar when it changes, so a size can be tuned without a rebuild. A bad file shows a red note at the top of the page.

**Glass buttons:** the first section of our page. Every glass button on the page is the same shared button (Glass bezel, Capsule shape, image scaling off): Text button, Color text button, Icon text button and Color icon text button are 36 pt tall and as wide as their content, at the large size, with the icon before the text; Icon button and Custom icon button (the Claude logo) are 36 × 36 pt at the extra large size, icon only. The color buttons have a blue bezel with white text and icon; while the window is inactive the text and icon turn gray like the other buttons, and the blue stays. The toolbar does not use this button.

**Liquid Glass parts:** every glass view the spike draws itself uses the clear glass style, not the frosted regular one. The native glass buttons (#4 and the toolbar) keep the system look. Every icon on this page and in our toolbar is a bold SF Symbol, except claude, which is the real Claude logo. Only icons the demo has are used; the demo's Material file icons, app icon, menu bar icon and window buttons are left out. Each is drawn with its shorter side at exactly 20 pt and keeps its own shape, so a tall or wide symbol reads, for example, 20×h24 or 27×h20, and can be wider than its button. Icons take the text color as templates, except Stop (red), the toolbar Start (green) and the white icons on the blue buttons; all of them turn gray while the window is inactive. AppKit draws an SF Symbol at its own point size and ignores the image size it is given, so each symbol is built at the point size that makes its shorter side 20 pt and redrawn into a plain image of that size. Under every icon (beside it in the rail) the page shows the size macOS actually draws it at, under that the button's size, and under that the SF Symbol name (or "Claude logo"), which copies itself when clicked, read from the image view inside the button, or from the button cell if there is none, at start, after each #2 switch change and when you click Measure now. Above the page buttons, a list has one line per plain toolbar item (claude, Build, Test and Float; the segmented controls have no button to read): its name, drawn size, button size and SF Symbol name, which also copies itself when clicked. The SF Symbols page uses the bold weight; the Native macOS page keeps the default regular weight. The #2 switches, the #4 buttons, the Inline / Side by side buttons and the #8 Open window button are all 36 pt tall; the native ones use the extra large control size.

1. **Rail:** Files, Changes, Terminal and Ports with badges, each with its drawn size, button size and symbol name beside it, outside the 61 pt rail. The rail buttons are 45 pt and their icons have a 30 pt shorter side. Click an icon and a glass bubble slides there; the selected icon is blue.
2. **Toolbar capsules:** a switch between Icon Only and Icon and Text for the toolbar at the top of the window, and a switch for the claude item's status as in the demo: Stopped (no dot), Running (green), Working (orange), Idle (blue) or Exited (red), starting on Idle. The dot is the same 8 pt glass dot as the toast's tinted in the status color, centered on the logo's bottom-right corner, and the item's tooltip names the status. For the dot, the claude item is a custom view (a borderless button with the dot on top) in place of the native image item; the hidden measuring toolbar keeps the native item. Under the switches the page lists, for each item in the toolbar at the top, its icon size, its button size and the size of the glass capsule around it, read from the real toolbar at start, after each switch change, and when you click the Measure now button next to the switches. If the items can't be matched to their views it says so; if no glass view is found above an item it says "not found".
3. **Glass icon groups:** the first section on the page, so it sits under the toolbar for comparison. The first row groups the container buttons: the toolbar's Stop, Start and Restart. Under it are the other icons the demo has, as bold SF Symbols, in rows of 9: the rest of the toolbar's icons except New terminal, the 6 task icons (claude as the real Claude logo), the rail's 4 (Terminal is `terminal.fill`, which the toolbar's New terminal also uses, so #3 shows it once), the New terminal, Kill, Start task, Copy URL and Open in browser buttons, the footer Pull and Push, and the Files New file, New folder and Collapse buttons. Each is the shared glass button from the Glass buttons section, icon only, at the extra large size. Stop is red as in the demo; while the window is inactive it turns gray, as the toolbar's do. Each button sits above its drawn-size, button-size and symbol-name labels, laid out by an NSStackView. At start the app builds a real toolbar in a hidden window, reads the size macOS gives the claude item, and shows that size under the rows. Each button takes that size. If it can't read the size, the section shows a red note instead.
4. **Glass text buttons:** Open, Show, New terminal, Open Project… and the blue Start with a white icon and title (gray while the window is inactive), all the shared glass button, 36 pt tall. New terminal and Start use the New terminal and Start task symbols and show their drawn size, button size and symbol name under them; the others show their button size.
5. **Inline / Side by side:** a custom glass control whose selection slides with a small overshoot. Each button shows its size under the control.
6. **Toasts:** ok, notice and error. The color band runs down the left edge and follows the rounded corners, as in the demo. The title and text can be selected and copied, and the dot by the title is glass tinted in the toast's color, sitting on top of the toast's glass as its own piece; it fades in with the text. Under each toast, **Slide in** (the shared glass button) shows a copy of it at the bottom right of the window, 16 pt from the edges and on top of everything, as in the demo; its button size shows under it. A small glass dot slides in from the right and the toast buds out of it at the same time (0.7 s): both sit in one glass container, so macOS melts them together as the toast stretches out, and the dot shrinks back into it. After 4 s it slides back out to the right. On the error toast there, **Show full error** shows all five lines of the error, grows the toast upward and turns into **Show less**; the toast stays until you press Show less, which hides it. Reduce motion shows it at once.
7. **Status dots and glass pills:** the dots and colored pills are a solid color under clear glass, not tinted glass, because macOS turns tinted glass gray when the window is inactive. The toast dots and the claude item dot are made the same way.
8. **Window with a hidden title bar:** a `#0E0E10` window whose title shows only while the pointer is over its top 32 pt. The window buttons always show.

**Native macOS:** the macOS 26 controls as Apple ships them, with default sizes, styles and SF Symbols. Each section matches one section of our page:

1. **Rail and toolbar capsules:** a real window with a sidebar list (Files, Changes, Terminal, Ports) and a unified toolbar with every one of our toolbar items, an Inline / Side by side group and search. A switch on the page sets the toolbar to Icon Only or Icon and Text.
2. **Glass icon groups:** our icons as native glass buttons (A), and as native segmented controls, the macOS way to group buttons (B).
3. **Glass text buttons:** Open, Show, New terminal, Open Project… and Start in the native prominent style.
4. **Inline / Side by side:** the default segmented control, plus the rounded, separated and capsule styles.
5. **Toasts:** macOS has no toast, so the page shows the closest native parts: a popover and an alert sheet.
6. **Status dots and pills:** macOS has no such control, so there is no native example. The hidden title bar is already the native transparent title bar.
7. **More:** push buttons in four sizes with a context menu, fields and menus, and toggles and values.

**SF Symbols:** each demo icon with three SF Symbol choices. A name in red means macOS has no symbol by that name. Click a name to copy it; its copy icon turns into a check mark.

Animations run only after a click and stop when done. Reduce motion makes the selection move at once. Every control has an accessibility label.
