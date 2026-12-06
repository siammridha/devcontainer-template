# Lookout

The Lookout Mac app (milestone M1 · App shell in `LOOKOUT_PLAN.md`). It runs only on macOS 27 or later. On Linux it builds and the tests run, but the program just prints a message and exits.

What M1 does:

- **Projects window.** Lists your projects by name and folder. Open Project… adds a folder that has `.devcontainer/devcontainer.json`. Remove drops one. Open (or double-click) opens the project window. ⌘0 brings it back, and so does clicking the Dock icon when no window is showing.
- **Project window.** One per project, titled `Lookout — <name>`. The bar shows the container state (Running, Stopped, Not created, or Kiri is not running; a paused or restarting container counts as Running) and the Start, Stop, Rebuild and Start Kiri buttons that make sense for it. Errors show the last lines of the command's output. The sidebar lists Changes, Files, History, Sessions, Tasks and Ports; each says which milestone builds it.
- **State reads.** When a project window opens, when it comes to the front, and on ⌘R. A read within 5 seconds of the last one is skipped. There are no timers, so an idle Lookout uses no CPU.
- The app quits when its last window closes.

## The project list

The list is `projects.json`, a JSON array of folder paths, in `~/Library/Application Support/Lookout` by default. Lookout > Change Project List Location… picks another folder. If that folder already has a `projects.json`, Lookout uses it. If not, Lookout copies the current list there. The chosen folder is kept in the app's defaults (`local.lookout.Lookout`, key `ProjectListFolder`). If the list can't be read at launch (a broken file, or the chosen folder is missing), Lookout says so and will not save over it until you fix it or change the location.

## PATH

An app opened from Finder gets a bare PATH, without Homebrew or `~/.kiri/bin`. At launch Lookout reads the PATH once from your login shell (`$SHELL -l`), puts `~/.kiri/bin` first, and uses that to run `devcontainer`, `docker` and `kiri`.

## Build and test

The Mac has no Rust, so the app is built on the Tart macOS VM `rtc-build` and run on the Mac, like the spikes (see `spikes/README.md`).

1. On the Mac, start the VM with the repo shared:
   `tart run rtc-build --no-graphics --dir=dev_container_image:/Volumes/HDD/Projects/dev_container_image`
2. In the dev container or on the Mac: `lookout/vm-build.sh`. It builds, makes `lookout/build/Lookout.app`, and signs it ad hoc.
3. On the Mac: `lookout/test-on-mac.sh`. It opens the app, asks you yes/no questions as you click through it, checks idle CPU and wakeups with `top`, and checks that the app quits after its last window closes. It uses `gate-m0/fixture` and `gate-m0/fixture-b`. Results go to `lookout/build/results.txt`.

The Rust tests run in the dev container: `cargo nextest run` in `lookout/`.
