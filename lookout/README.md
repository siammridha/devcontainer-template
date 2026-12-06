# Lookout

The Lookout Mac app (milestones M1 · App shell and M2 · Terminals in `LOOKOUT_PLAN.md`). It runs only on macOS 27 or later. On Linux it builds and the tests run, but the program just prints a message and exits.

What it does:

- **Projects window.** 520×800 (no taller than the screen), and clicking the Dock icon always brings it up. Looks like the demo: the binoculars icon (also the Dock icon, drawn in code), then one row per project with a colored dot, the name and the folder (`~` for your home folder). The dot color comes from the folder name, so it stays the same. Open Project… adds a folder that has `.devcontainer/devcontainer.json`. The ⋯ button on a row has Remove, which drops it. Open (or double-click the row) opens the project window. ⌘0 brings it back, and so does clicking the Dock icon when no window is showing.
- **Project window.** One per project, titled `Lookout — <name>`, 660×780 like the demo, with a fixed 196 pt sidebar. Its width is fixed at 660; only the height can change. The sidebar button at the left of each view's bar swaps the sidebar for a 46 pt icon rail, as in the demo; the rail's top button shows the container dot and opens the sidebar again. Its title bar and sidebar are frosted glass (native `NSVisualEffectView`), as in the demo; the other windows have the demo's dark title bar. Icons are SF Symbols drawn at a set point size (16 pt in the sidebar, 18 pt in list rows), not scaled into a box, which drew them too small. The top of the sidebar shows the container status as in the demo: a dot (green running, red stopped or Kiri down, amber while a command runs), the project name, a Rebuild icon button and one icon button that is Start (play), Stop (square) or Start Kiri (play); hover shows which. Under it a gray line says `container <id>`, `container stopped`, `container not created`, `Kiri is not running`, or what is running (`starting…`, `stopping…`, `rebuilding…`). A paused or restarting container counts as running. Errors show the last lines of the command's output in a red strip at the top of the right pane (the demo uses a toast that fades out, which needs a timer). The sidebar lists Files, Changes, History, Sessions, Tasks and Ports, each with the demo's icon; Sessions is selected when the window opens. Sessions and Tasks work; the others show "Not built yet" and the milestone that builds them.
- **State reads.** Lookout asks `kiri engine status --json` first, because `docker ps` still answers after Kiri stops; then `docker ps` finds the project's container. Reads happen when a project window opens, when it comes to the front, and on ⌘R. A read within 5 seconds of the last one is skipped. There are no timers, so an idle Lookout uses no CPU.
- **Sessions view.** Lists the abduco sessions in the container: icon with a status dot (green running, red exited), name, a tag (open when its window is open, detached, exited), the command (`$SHELL -l` for a shell), Open or Show, and × to stop it. + New terminal opens a login shell in a new session named `shell-1`, `shell-2` and so on.
- **Tasks view.** Lists the tasks in `.devcontainer/tasks.toml`, in file order, each with its icon, a tag (running, exited, stopped) and its command. Start ▶ runs it in the background in a session named after the task; Open attaches a window while it runs. An exited task shows Start ▶ again, which stops the old session and starts a new one. Start is off while the container is stopped.
- **Terminal windows.** One per project and session, titled `<project>: <session> — abduco — <command>`, 640×430 (640×460 for Claude), each new one 34 pt right and 30 pt down from the last. Black body, SF Mono 13 pt with 1.5 line height. Opening it again brings it to the front. Closing it leaves the session running. When the session ends, the window closes.
- The app quits when its last window closes.

## Sessions and tasks

Sessions run in [abduco](https://github.com/martanne/abduco) inside the container, started with `TERM=xterm-256color` and `COLORTERM=truecolor` so programs draw color even when started in the background, so the container needs it (`RUN apk add abduco` on Alpine, `RUN apt-get install -y abduco` on Debian or Ubuntu). Without it, the Sessions and Tasks views say so. Every session command runs through `devcontainer exec --workspace-folder <project>`, so it runs as the `remoteUser`.

`tasks.toml` looks like this. `icon` is one of sparkle, server, cog, flask, check, database, globe or terminal (the default).

```toml
[tasks.server]
cmd  = "python3 -m http.server 8080"
icon = "server"
```

The terminal view is in `terminal/`, taken from cterm (MIT, see `terminal/LICENSE-cterm`). It redraws only when output arrives, so an open terminal on an idle shell uses no CPU.

## The project list

The list is `projects.json`, a JSON array of folder paths, in `~/Library/Application Support/Lookout` by default. Lookout > Change Project List Location… picks another folder. If that folder already has a `projects.json`, Lookout uses it. If not, Lookout copies the current list there. The chosen folder is kept in the app's defaults (`local.lookout.Lookout`, key `ProjectListFolder`). If the list can't be read at launch (a broken file, or the chosen folder is missing), Lookout says so and will not save over it until you fix it or change the location.

## PATH

An app opened from Finder gets a bare PATH, without Homebrew or `~/.kiri/bin`. At launch Lookout reads the PATH once from your login shell (`$SHELL -l`), puts `~/.kiri/bin` first, and uses that to run `devcontainer`, `docker` and `kiri`.

## Build and test

The Mac has no Rust, so the app is built on the Tart macOS VM `rtc-build` and run on the Mac, like the spikes (see `spikes/README.md`).

1. On the Mac, start the VM with the repo shared:
   `tart run rtc-build --no-graphics --dir=dev_container_image:/Volumes/HDD/Projects/dev_container_image`
2. In the dev container or on the Mac: `lookout/vm-build.sh`. It builds, makes `lookout/build/Lookout.app`, and signs it ad hoc.
3. On the Mac: `lookout/test-on-mac.sh`. It opens the app, asks you yes/no questions as you click through it, checks that sessions keep running after their window closes and end on Stop, checks idle CPU and wakeups with `top`, and checks that the app quits after its last window closes. It uses `gate-m0/fixture` and its `tasks.toml`. The M1 parts are one quick check each, since they passed. Results go to `lookout/build/results.txt`.

The Rust tests run in the dev container: `cargo nextest run` in `lookout/`.
