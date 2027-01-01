# Lookout – V2 Design & UX Improvements

We have completed all milestones for the Lookout plan. Now, I'd like to move forward with a V2 design and UX improvement phase focused on modernizing the interface, improving usability, and making the overall experience more polished.

Use the latest macOS design language, particularly Apple's Liquid Glass aesthetic, as inspiration. The goal is to create a clean, modern interface that feels native to macOS while preserving Lookout's existing functionality.

## 1. UI/UX Improvements

- **Combine Changes and History:** Merge Changes and History into one unified experience. Remove unchanged from History, and make Changes the default view.
  - One view, split in two: the top part shows details, the bottom part shows the history graph. No Changes / History switch.
  - The line between the two parts can be dragged up or down to resize them.
  - By default the top part shows the current changed files. Clicking a commit in the graph shows that commit's details in the top part. Clicking the selected commit again clears it, and the top part shows the current changes again.
  - Drop "Last turn": remove the Since HEAD / Last turn buttons. Changes are always compared with HEAD.
- **Combine Tasks and Sessions:** Bring Tasks and Sessions together into one cohesive interface. Rename the combined interface to Terminal.
- **Pin Terminal Tasks to the Top Toolbar:** Make Terminal tasks directly accessible from the top toolbar. Allow pre-configured Terminal tasks to be pinned to the toolbar for quick access and execution.
  - Toolbar items show an icon with its name underneath, the same as in the Customize Toolbar panel. The name can be hidden (Icon Only).
  - Add container buttons to the toolbar: Start/Stop container (one button that switches) and Restart container, placed on the left.
  - Default toolbar, left to right: Stop and Restart in one capsule with a Separator between them, a Space, the claude task, then a Flexible space. The toolbar starts in Icon Only mode.
  - Space is narrow: the gap between two capsules split by a Space is 10 pt.
  - Short names on the toolbar: "Stop" / "Start" and "Restart". The Stop icon is red.
  - New terminal stays available as a toolbar item, but it is not in the default set.
  - Clicking a stopped task on the toolbar, or its Start button in the Terminal view, starts it and opens its terminal window right away. Clicking it again while it runs opens its terminal if closed, or brings the terminal window to the front if open.
  - Grouping: toolbar items with no Space or Flexible space between them share one glass capsule, in both Icon and Text and Icon Only modes. The user decides what is grouped by placing spaces.
  - Separator: a thin vertical line that can be placed inside a capsule. It does not split the capsule. It can only go between two items in the same capsule. If an item next to it is removed, the Separator is removed too.
  - Customize Toolbar panel:
    - Two sections: "Tasks" (from `tasks.toml`) and "Default" (all other items). Stop and Restart come first in Default, then New terminal, Refresh, Pull, Push, Float on top, Space, Flexible space and Separator.
    - Every item in the panel is shown on its own, never grouped.
    - Items already on the toolbar are not shown in the panel. Dragging one off the toolbar brings it back. Space, Flexible space and Separator always show, since more than one can be added.
    - No "drag the default set" row.
    - Items are dragged by following the mouse directly (not the system drag-and-drop): a copy follows the pointer and a blue line shows where it will land. Dragging an item off the toolbar removes it.
    - While the panel is open, spaces and separators on the toolbar have names and ids so tests can find them.
- **Redesign the Sidebar:**
  - Remove all text labels and display icons only.
  - Keep the sidebar permanently hidden.
  - Remove the sidebar toggle button entirely.
  - Sidebar items: Files, Changes, Terminal and Ports. The container button is removed, since Start/Stop and Restart are on the toolbar. Rebuild container is removed with it.
  - Sidebar icons are 20 pt, in 45 × 45 pt buttons, with a 5 pt gap between items.
  - The selected item looks and moves exactly as in the spike: a glass bubble slides to the clicked item, and the selected icon is blue (decided in V2-M0).
- **Project window title:**
  - The project name sits at the top of the content area, above the current section, not in the title bar (the title bar holds the toolbar). Name only (no "Lookout", no project color dot), 16 pt bold, on one line, cut off with "…" when too long. A thin line separates it from the section below.
  - An 8 pt status dot sits at the top left corner of the name: green running, orange restarting, red stopped. The status text is not shown, but it stays readable by accessibility (id `window.containerStatus`).
- **Window title bars:** all title bars are transparent with no bottom border.
  - Terminal and file windows: the title is hidden. It shows, with the title bar background and line, when the mouse is over the title bar or something in it has focus. The close, minimize and zoom buttons are always visible. The title is hidden with opacity, so it stays readable by accessibility.
  - The project window is not affected, since its toolbar is in the title bar.
  - Terminal windows use the terminal's background color (#0E0E10) for the whole window, so there is no lighter strip at the top.
  - No project color dot in terminal or file window titles. The file window title is `<file> — <project>`, plus ` · <commit>` when showing a commit. No "working tree" or "viewer".
- **Glass buttons in sections:** buttons inside the project window's sections use the glass style, the same as the toolbar.
  - Files: New file, New folder and Collapse folders as icon buttons in one glass capsule at the top right of the Files section. New file and New folder are created in the selected folder (or in the selected file's folder, or the project root when nothing is selected), with names "untitled" / "untitled folder" (a number is added if taken). Its parent folders open, and the name is ready to rename right away: Enter or clicking away keeps it, Escape keeps the original name. Collapse folders closes all folders. Ids: `files.newFile`, `files.newFolder`, `files.collapse`.
  - Terminal: "+ New terminal" is a glass capsule with a 20 pt `plus` icon and the text "New terminal". Every button in the Terminal view is 30 pt tall. Open and Start on task and terminal rows are glass capsules; Start is glass tinted blue so it still stands out. Edit tasks.toml is a round 30 × 30 pt glass icon button (pencil) with the tooltip "Edit tasks.toml" (id `terminal.editTasks`).
  - Ports: Copy URL and Open in browser are glass icon buttons in one capsule on each port row.
  - Diff window: Open file is a round glass icon button (id `diff.openFile`). The Inline / Side by side control is a glass capsule. Its selected background slides to the clicked option and changes width to fit it (about 0.4 s, with a small overshoot). With Reduce motion on, it moves without sliding.
- **Icons:** the native app uses SF Symbols. The HTML prototype draws its own icons, since SF Symbols may not be used outside Apple platforms.
- **Project window size:** the width is fixed at 500 pt. Only the height can be resized; zoom makes it full height and keeps the width.
- **Arrange windows button:** a button at the top right of the project window's toolbar, in its own glass capsule. It is not a menu: one click arranges that project's windows.
  - The project window moves to the left edge and takes the full screen height. Its width does not change.
  - File windows and terminal windows both open: file windows fill the top half of the space to the right, terminal windows fill the bottom half. The two halves are the same height.
  - Only terminal windows, or only file windows: they fill all of the space to the right.
  - Two or more windows of the same kind sit side by side in their part, all the same width.
  - Only this project's windows move. Minimized windows stay where they are.
  - Icon: a rounded square outline with filled rounded blocks inside, with gaps between them, like the macOS arrange icon. The blocks show the layout the click will make: a tall block on the left for the project window, and on the right one block per open file window (top) and terminal window (bottom). The icon updates when a window is opened, closed, minimized or restored. The icon is 22 pt, larger than the other toolbar icons (20 pt).
  - Accessibility: id `toolbar.arrange`, label "Arrange windows".
- **Toasts:**
  - Every error message is shown in a toast. Container progress is shown in a toast too: "Container starting…", "Container stopping…", "Container restarting…".
  - A toast appears at the bottom right of the project window, just above the footer, and slides in from the window's right edge, right to left. With no project window open, it appears at the bottom right of the screen.
  - Each toast has a bold title and, when there are details, a short description under it.
  - Every toast has a color: green when something is done (pushed, pulled, up to date, copied, started, killed, reattached, refreshed, container restarted), yellow for notices and progress (container starting, stopping and restarting, detached, About, Open Project), red for errors (push failed, couldn't copy, container is stopped, nothing listening on a port).
  - An error toast shows the first two lines of the error output (monospace), then a "Show full error" button when there is more. The button shows all of it and turns into "Show less"; while open, the toast stays until it is closed. For example, Push failed shows the error and hint lines from the push.
  - Error toasts stay 6 seconds, others about 3 seconds. The time stops while the pointer is over a toast and starts again in full when it leaves.
  - Up to 3 toasts stack, the newest at the bottom; a new one pushes out the oldest that is not progress. A progress toast ("Container starting…") has no timer and is replaced in its place by the result ("Container started" or an error).
- **Terminal section rows:**
  - A running task's pill says "attached" (green) when its terminal window is open, and "detached" (gray) when it is not. Stopped tasks show no pill; the row's accessibility label still says "stopped".
  - The Open button says "Show" when the terminal window is already open, and "Open" when it is not. Its label changes the same way ("Show server" / "Open server"); its id stays `….open`.
  - There is no Kill (×) button on task or terminal rows. A task or terminal is stopped by typing `exit` in its terminal window.
- **Footer:** shows only the branch with Pull and Push. The claude status is removed. Pull and Push sit closer together (6 pt apart).
- **Terminal windows:** Lookout's own built-in terminal (as in v1), not the Mac's Terminal app. The menu bar shows "Lookout" when a terminal window has focus, and there is no Terminal app in the Dock. Sessions run in abduco (as in v1), and the title is `<project>: <session> — <command>`, without "abduco".
- **Wording:** Lookout's own text (notes, toasts, empty states) never names the tools behind it: no "abduco", "git" or "devcontainer". The word "container" is fine.
  - Examples: "Start the container first." (not "dev container"), "Push failed" (not "git push failed"), "Tasks and terminals keep running in the background. Open one to see it in a terminal window." The Started and Killed toasts show no command line. The Ports note only says that when another open project already uses the same port, Lookout maps this one to the next free port on your Mac.
  - Not changed: file names (such as `.devcontainer/tasks.toml`), what runs inside terminals, and the error output shown inside an error toast.
- **Menus:** Projects is removed from the Lookout menu and the Window menu. It stays in the File menu (⇧⌘0).
- **Demo only:** the demo guide ("Try it" window and its sidebar button) and the "Try:" suggestion buttons under the claude prompt are removed. In the demo, typing a prompt that has no script lists the prompts that work.

## 2. Modern macOS Design Language

Apply a consistent visual refresh inspired by the latest macOS Liquid Glass design language.

Define and implement:

- Color palette and semantic color usage.
- Typography, font sizes, weights, and hierarchy.
- Glass effects, translucency, materials, and layering.
- Backgrounds, surfaces, borders, and separators.
- Corner radii, shadows, and depth.
- Button, toolbar, icon, and navigation styles.
- Hover, focus, active, selected, and disabled states.
- Animations and transitions.
- Consistent spacing, padding, and layout rules.

The design should feel cohesive across every screen and component.

## 3. UI Automation and Testing Accessibility

Accessibility is required specifically to support automated UI testing. This is not a request to implement full accessibility features or VoiceOver support.

Ensure every relevant UI element can be reliably identified, read, and interacted with by automated testing tools.

Requirements:

- Add stable accessibility identifiers to all relevant UI elements.
- Provide meaningful accessibility labels for buttons, icons, text, and controls.
- Ensure interactive elements expose the correct roles and values.
- Make buttons and controls reliably clickable through UI automation.
- Ensure text and labels can be queried and read by testing tools.
- Avoid ambiguous or duplicated identifiers where they could cause test failures.
- Ensure dynamic elements and state changes can be detected by automated tests.

The objective is to make the entire application easy to inspect, query, and interact with through automated UI testing.

## 4. V2 Milestones and Planning Requirements

Break the V2 work into clear, logical milestones.

Every milestone must include its own complete planning and implementation specifications. Do not put all design decisions or implementation details in a separate general planning section.

For each milestone, explicitly document:

- **Objective:** What the milestone accomplishes and why.
- **UI/UX Decisions:** Every layout, navigation, and interaction change, including the reasoning behind it.
- **Visual Specifications:** Exact colors, typography, spacing, dimensions, materials, borders, shadows, and component styling.
- **Component Changes:** Which existing components need modification, merging, removal, or replacement, and which new components are required.
- **Interaction Behavior:** Detailed behavior for buttons, toolbars, navigation, hover, focus, selected, disabled, and loading states.
- **Automation Accessibility:** Required accessibility identifiers, labels, roles, and testing interactions for the affected components.
- **Implementation Tasks:** A concrete, ordered breakdown of the development work.
- **Acceptance Criteria:** Clear, verifiable conditions that define when the milestone is complete.
- **Dependencies:** Any dependencies on other milestones or existing functionality.

Each milestone should contain enough detail for a developer to implement it without having to guess design decisions or fill in missing UI/UX specifications.

## 5. Important Expectations

- Treat V2 as a complete design evolution, not a collection of isolated visual tweaks.
- Preserve existing functionality unless a change is explicitly required.
- Maintain a consistent design language throughout the application.
- Make deliberate design decisions and document them explicitly.
- Include precise visual specifications rather than vague descriptions.
- Include UI automation accessibility requirements wherever relevant.
- Avoid unnecessary changes to functionality that are outside the V2 scope.

Start by reviewing the existing Lookout implementation and creating the complete V2 milestone plan. Every milestone must include its own UI/UX decisions, visual specifications, accessibility requirements, implementation tasks, and acceptance criteria. Do not begin implementation until the complete plan is defined and reviewed.

## 6. V2 Milestones

V2 is built in the milestones below, in order. Testing is done once, in V2-M10, after every other milestone is built.

**The demo and the spike.** "The demo" means [`LOOKOUT_DEMO_V2_PROTOTYPE.html`](LOOKOUT_DEMO_V2_PROTOTYPE.html) with the **Now** design, the dark theme and **Long name** off. "The spike" means `spikes/liquid-glass` (see `spikes/README.md`). The demo decides where each item goes and the overall design: what each window and section holds, and in what order. The spike decides each item's exact style: size, color, font, glass effect, radius and motion. When the two differ on style, the spike wins; when they differ on placement, the demo wins, and the plan is fixed. The demo's own frame is not built: the desktop, menu bar, Dock, the variant switcher at the bottom and the fake terminal text are drawn by macOS or the real program.

**Rules for every milestone.**

- **Ownership and borrowing.** Data is owned by the code that uses it and dropped as soon as that code is done. No large data in a `static`, `OnceLock`, global or cache unless it is small and truly reused. Each view owns its own state (rows, selection, drag state, timers) and drops it when the view is left or the window closes. Pass borrows (`&T`, `&mut T`) down instead of cloning, and clone only small values (names, ids). Each milestone lists what it must own and drop.
- **Idle budget.** The v1 resource budget still holds: 0.0% idle CPU, no wakeups, no timers while idle on the Mac; the watch for servers runs in the container. Animations run only after a click or key press and stop when done. A toast's timer exists only while the toast is shown.
- **Accessibility.** Every control has a role, a label, a stable id (the demo's `data-ax-id`) and a press action, so System Events can find and press it by name. Hidden-but-present things (the hidden window title, the container status text) stay readable.
- **Tests.** All tests are written and run in V2-M10. Each check there is a step in `lookout/test-on-mac.sh`, run with AppleScript and real state, with no blind waits. Look checks use `test-look.py` pixels where they can; anything a script can't judge is listed for you to check against the demo and the spike.
- **Builds.** `cargo nextest run` for the Rust tests, `vm-build.sh` for the Mac build. Builds use every CPU.
- **Docs.** `lookout/README.md` and this plan are updated before each commit. Each milestone is its own branch and PR.

**Kept from v1 on purpose** (your earlier choices, not in the demo): the file-icons/vscode file icons, VS Code's git status letters and colors in Files and Changes, and syntax colors from tree-sitter. The demo's `ts`/`json` icon boxes and its M/A/D colors for file names are not used.

### Shared styles (used by every milestone)

Every color, font, size, radius, glass effect and motion comes from the spike, and replaces the v1 values in `lookout/src/app/style.rs`; v1 constants no longer used are deleted. Glass is the native Liquid Glass view (`NSGlassEffectView`, macOS 26+). Behind glass is always a solid window, never the desktop. Nothing moves on its own. With Reduce motion on, things move at once. Icons are SF Symbols, listed per milestone.

**Built from the spike.** The spike (`spikes/liquid-glass`) decides the exact size, style, color and glass of every button, toolbar item, rail, control, status dot and toast, and each is built from the spike's shared code. The V2 demo decides the general design: what is there and where it goes. Nothing in the demo is dropped: a piece the spike does not have is built new in the spike's style.

- **Sizes.** Every size comes from `spikes/liquid-glass/sizes.json`, the values tuned in the spike. Each icon size will be set one by one later.
- **Glass buttons.** One shared glass button, used for every glass button: Glass bezel, Capsule shape, no icon scaling. Text buttons are 36 pt tall (30 pt in the Terminal view) and as wide as their content, at Large control size, with the icon before the text. Icon buttons are 36 × 36 pt (Edit tasks.toml is 30 × 30 pt) at Extra Large control size, icon only.
- **Color buttons** (such as Start): the bezel is tinted blue, and the text and icon are white. In an inactive window the text and icon turn gray like the other buttons; the blue stays.
- **Inactive window.** Colored icons (such as red Stop, green Start and the Claude logo) turn gray when the window is not active, and come back when it is.
- **Toolbar.** Items, their icons and sizes, Icon Only / Icon and Text, Stop that switches to Start, and the claude item with its status dot are as in the spike. Items with no space between them become one segmented control with a line between the parts. While Customize Toolbar is open, every item is shown on its own.
- **Rail.** As in the spike: 45 × 45 pt buttons with 20 pt icons, and a glass bubble that slides to the clicked item.
- **Segmented controls** (such as Inline / Side by side): 36 pt tall, with a selection that slides, as in the spike.

### V2-M0 · Liquid Glass spike (done)

**Objective.** Prove the native pieces before any UI work: Liquid Glass views from Rust, a sliding selection, and title bars that hide.

**Tasks.**

1. Check that `objc2-app-kit` exposes `NSGlassEffectView` and `NSGlassEffectContainerView`. If it does not, call them with `msg_send!` behind a small wrapper in `style.rs`.
2. A spike window in `spikes/` with: a glass icon group, a glass text button, a glass segmented control whose selection slides (Core Animation, no timer), and a vertical rail of four buttons.
3. Decide the rail's selected-item look and movement (the open item in section 1).
4. A window with a transparent title bar that shows its title only on hover, with the window buttons always shown (`titlebarAppearsTransparent`, a tracking area on the title bar, `titleVisibility`).

**Rail decision.** The rail looks and moves exactly as in the spike: clicking an item slides a glass bubble to it, and the selected icon is blue.

**Ownership.** Each spike view owns its layers; nothing is kept in a static.

**Dependencies.** None.

### V2-M1 · Colors and shared components (done)

**Objective.** One set of styles that every later milestone uses, so the whole app looks the same.

**Spike and demo.** Every button, toolbar item, control, status dot and toast uses the spike's shared code ("Built from the spike"), so the spike decides its exact size, style, color and glass. The V2 demo decides where it goes and the general design.

**Component changes** (`lookout/src/app/style.rs`):

- The spike's colors replace the v1 colors; v1 constants that are no longer used are deleted.
- New components, each built from the spike's code (see "Built from the spike"): `GlassTextButton` (plain and primary), `GlassIconGroup` with `GlassIconButton`, `GlassSegment` (sliding), `StatusDot`, `Pill` (attached, working, exited and plain).
- Each component reports a role, label, value and press action for accessibility.
- The Projects window (`.pw`) gets the new style: a header with the icon and title, rows with a color dot, and a footer with the Open Project… glass text button.

**Decisions.**

1. Colors the spike lacks take the demo's value. The few with neither keep their old value until the milestone that rebuilds that view (M2, M5, M6, M8).
2. `GlassIconGroup` is one clear glass capsule with borderless 36 × 36 icon buttons inside. `GlassIconButton` is the spike's round glass icon button (later Edit tasks.toml and Open file).
3. A Projects row is one button (id `projects.open.<name>`, label `Open <name>`); a single click opens the project. Remove is in the row's right-click menu and, as in v1, behind a flat "…" button at the row's right end (id `projects.more.<name>`, label "More").
4. The Projects window title bar is transparent with no line under it.
5. Icon sizes are passed per use. Defaults: text-button icons 16, icon buttons 20.
6. The `test-on-mac.sh` Projects checks that use "More" fail after this milestone; V2-M10 rewrites them.

Parts with no user yet carry `#[allow(dead_code)]` naming the milestone that first uses them (StatusDot M2, icon button and Pill M6, icon group M7, segment M8).

**Ownership.** Components own only their own layers and text. A color is made when it is needed (`hex(...)`), not kept in a static table of `NSColor`s.

**Dependencies.** V2-M0.

### V2-M2 · Project window shell (done)

**Objective.** The new project window frame: no sidebar, a glass rail, the name and status in the content area, a fixed width and a short footer.

**Spike and demo.** Every button, toolbar item, control, status dot and toast uses the spike's shared code ("Built from the spike"), so the spike decides its exact size, style, color and glass. The V2 demo decides where it goes and the general design.

**UI/UX decisions** (section 1): the sidebar, its toggle, the container block, Rebuild and the sidebar labels are removed. Views are Files, Changes, Terminal and Ports, on the rail only. Width is fixed at 500 pt; only the height changes.

**Layout.**

- **Window.** Each further project window opens left of and below the last.
- **Title bar.** Holds the window buttons and the toolbar (V2-M3). It never hides.
- **Rail** (`.rail.gl`). Glass, on the left of the content area, from its top to near the bottom. Buttons from the top: Files `folder`, Changes `arrow.triangle.branch`, Terminal `apple.terminal`, Ports `globe`. The selected look and movement are the V2-M0 rail decision.
- **Rail badges** (`.rbb`). At each button's top right. Changes: changed-file count. Terminal: running count. Ports: listening count. No badge at 0, except Ports.
- **Content area.** To the right of the rail.
- **Name block** (`.pv-head`). At the top of the content area, with a line under it. The name is on one line, cut off with "…". Its top lines up with the rail's top. The status dot sits at the name's top left: green running, amber working (starting, stopping, restarting), red stopped. The status text is hidden but readable by accessibility.
- **Section bar** (`.bar`). The section title on the left, its buttons on the right.
- **Footer** (`.foot`). A line on top. Left: the branch icon and name, then Pull and Push, each with an arrow and its count. A spinner shows only while a sync runs. No claude status.
- **Menus.** Projects is removed from the Lookout menu and the Window menu; it stays in File (⇧⌘0).

**Component changes.** `project_window.rs`: remove the sidebar, its toggle, the container block and Rebuild; the rail becomes a glass view; add the name block; change the footer. Remove the dead v1 code these leave behind.

**Interaction.** Click a rail button to show its section. ⌘1 opens Changes.

**Accessibility.** `rail.files`, `rail.changes`, `rail.terminal`, `rail.ports` (radio buttons, value 1 when selected; the badge count as their value text), `window.containerStatus` (static text: running, restarting or stopped), `footer.pull`, `footer.push`.

**Ownership.** The project window owns the rail and its badge counts; the selected section's view is owned by the window and dropped when another is picked.

**Dependencies.** V2-M1.

**Built.** The Terminal icon is the spike's `terminal.fill`. History has no rail button; View > History (⌘2) shows it until V2-M5. Until V2-M6 the Terminal section lists the tasks, then the other sessions. Fetch is gone from the footer and from `history.rs`. The Ports badge hides only when there is no `appPort`.

### V2-M3 · Toolbar and Customize Toolbar

**Objective.** Container controls and tasks in the title bar, one click away, arranged by the user.

**Spike and demo.** Every button, toolbar item, control, status dot and toast uses the spike's shared code ("Built from the spike"), so the spike decides its exact size, style, color and glass. The V2 demo decides where it goes and the general design.

**UI/UX decisions** (section 1, "Pin Terminal Tasks to the Top Toolbar"): the default set, grouping by spaces, separators, short names, icon-only mode, and the Customize panel with its own drag.

**Layout.**

- **Capsule** (`.tgp.gl`). Glass, around each group of items with no space between them.
- **Item** (`.tbi`). Icon Only shows the icon; Icon and Text shows the name under it, with the capsule only behind the icons. Float on top shows the selected look while on. Disabled items are dimmed.
- **Space** splits two capsules. **Flexible space** takes the free width. **Separator**: a short vertical line inside a capsule.
- **Stop** is red. A running task shows a status dot at its icon's bottom right.
- **Arrange windows** sits at the top right in its own capsule (V2-M4).
- **Customize panel** (`.sheet`). Glass, drops from under the top of the window. A title, then the sections "Tasks" and "Default", each with a line under its header. Items in a grid, each with its name under a preview capsule. Space and Flexible space previews are dashed stripes. Bottom: "Show" with Icon and Text / Icon Only, then Done.
- **While customizing.** Capsules get a dashed outline; spaces show dashed stripes; a blue line shows the drop place. The dragged copy follows the pointer.

**Component changes.** A new `toolbar.rs`: the item list, the layout, the capsules and the panel. Tasks come from `tasks.toml`. Remove v1 code for anything this replaces.

**Interaction.** As in section 1. Container Stop/Start is one button that switches; Restart is disabled while stopped. Clicking a stopped task starts it and opens its terminal window; clicking a running one opens or brings forward its window. Right-click the bar, or View > Customize Toolbar…, opens the panel.

**Accessibility.** Each item has an id `toolbar.<item>` (`toolbar.container`, `toolbar.restartContainer`, `toolbar.task.<name>`, `toolbar.newTerminal`, `toolbar.refresh`, `toolbar.pull`, `toolbar.push`, `toolbar.float`), its label, and its state as value (running/stopped, on/off). While the panel is open, spaces and separators have names and ids too. Panel items: `customize.item.<item>`, `customize.show`, `customize.done`.

**Ownership.** The project window owns its toolbar layout. The drag state (the copy and the drop place) exists only during a drag and is dropped on mouse-up. The panel and its views are dropped when it closes.

**Dependencies.** V2-M2.

**Built.** By the user's choice, the toolbar is the spike's native `NSToolbar` with macOS's own Customize Toolbar panel, in a see-through title bar. So the custom glass panel, its Tasks and Default sections, its own drag, the dashed outlines, the Separator item and the `customize.*` ids are not built. Layout and Show mode are saved per project in user defaults when the panel closes. Restart runs v1's Rebuild: `devcontainer up --remove-existing-container`, so it works with `--rm` and is enabled whenever a container exists. Plain items have no accessibility id or value (AppKit draws them); task items have `toolbar.task.<name>` and their state, and a capsule's parts are named by their icons. A task in a capsule loses its status dot, since a segment can't hold one.

### V2-M4 · Arrange windows

**Objective.** One click puts a project's windows in a set layout.

**Spike and demo.** Every button, toolbar item, control, status dot and toast uses the spike's shared code ("Built from the spike"), so the spike decides its exact size, style, color and glass. The V2 demo decides where it goes and the general design.

**UI/UX decisions.** Section 1, "Arrange windows button": the layout, the icon, and the icon updating as windows open and close.

**Component changes.** A new `arrange.rs`: the layout math (pure Rust) and the icon drawing.

**Interaction.** One click arranges. Minimized windows and other projects' windows don't move.

**Accessibility.** `toolbar.arrange`, label "Arrange windows", value the layout it will make (for example "project, 1 file, 2 terminals").

**Ownership.** The layout is worked out from a borrowed list of window frames each click and not kept. The icon is drawn when the window list changes.

**Dependencies.** V2-M3.

**Built.** The icon is drawn (`arrange_icon` in `style.rs`), by the user's choice, because no public SF Symbol has these layouts: it shows the demo's layout in the look of the Mac's window tiling symbols (`image.png`): a frame at half strength, the project's tile on the left half at full strength, and the file and terminal tiles on the right at a quarter. It is 20 pt wide, white while the window is active, and gray (a template image) when it is not. It was first the SF Symbol `rectangle.split.3x1`. `arrange.rs` holds the layout math and the accessibility value. The value updates when a file or terminal window opens, closes, minimizes or comes back. Arrange is a toolbar item (`arrange`) after the flexible space in the first layout, so it can be moved or removed in Customize Toolbar like the others. The gap between windows is 8 pt, as in the demo; the space is the screen's visible frame (no menu bar or Dock).

### V2-M5 · Changes and History together

**Objective.** One view for current changes and history.

**Spike and demo.** Every button, toolbar item, control, status dot and toast uses the spike's shared code ("Built from the spike"), so the spike decides its exact size, style, color and glass. The V2 demo decides where it goes and the general design.

**UI/UX decisions** (section 1): top part details, bottom part graph, a drag line between; changes are always against HEAD; clicking a commit shows it, clicking it again goes back to the changes.

**Layout.**

- **Split.** The top part starts at 55% and can be dragged between 15% and 85%; the height is kept across views and launches. The line has a handle, highlighted on hover and while dragging. The pointer is the up-down arrow.
- **Changes rows** (`.row.flat`). File icon, name (VS Code colors), folder, `+n` / `−n`, status letter.
- **Commit rows** (`.hc`). Graph lanes and dots as v1. The message; under it `<hash> · <author> · <age>`. Ref pills as v1.
- **Commit details** (`.hd`). The message, the meta line, the parents as hash chips, and "not pushed" when it is not pushed.
- **Empty.** "No changes" / "Working tree matches HEAD.", centered.

**Component changes.** `history_view.rs` and `file_list.rs` merge into the Changes section. Remove the History rail item, the Since HEAD / Last turn switch and the code behind Last turn.

**Accessibility.** `changes.splitter` (role splitter, value the top part's percent), `changes.file.<path>`, `history.commit.<hash>` (radio buttons, value 1 when selected).

**Ownership.** The commit list, graph and selected commit's files are owned by the Changes view and dropped when you leave it, as in v1. Only one commit's files are held at a time.

**Dependencies.** V2-M2.

**Built.** As in the demo, the graph has no Uncommitted changes row; the changes are the top part when no commit is selected, so `history::head` and the graph's uncommitted lane are gone. The drag line is a custom view (`splitter.rs`), not an `NSSplitView`: 7 pt tall, a 0.5 pt line and a 36×5 handle, saved in the `changes split` default. The commit id uses the short hash, as shown in the row. Files view rows also report `files.file.<path>` and `files.folder.<path>` (the demo's ids), since the row view is shared. An accessibility press on any of these rows runs the same action as a click. View > History (⌘2) is gone.

### V2-M6 · Terminal section

**Objective.** Tasks and other terminals in one section, with clear states.

**Spike and demo.** Every button, toolbar item, control, status dot and toast uses the spike's shared code ("Built from the spike"), so the spike decides its exact size, style, color and glass. The V2 demo decides where it goes and the general design.

**UI/UX decisions.** Section 1, "Combine Tasks and Sessions" and "Terminal section rows".

**Layout.**

- **Bar.** Title "Terminal"; on the right "+ New terminal" (glass text button), shown only while the container runs.
- **Lists** (`.lst`). Headers "Tasks" and "Other terminals". "Tasks" has the Edit tasks.toml glass icon button (pencil) on the right.
- **Row** (`.sr`). An icon tile with a status dot at its bottom right, only while running. The name and its pill (attached / detached / working / exited; none when stopped); under them the command. Rows are split by a line.
- **Buttons.** Show / Open as glass text buttons; Start as the primary glass button with a play icon. No Kill button.
- **Last lines** (`.pv`). Under a running row: its last two lines, cut off with "…".
- **Note** at the end: "Tasks and terminals keep running in the background. Open one to see it in a terminal window. Closing the window keeps it running."
- **Empty states.** "No tasks" / "Add some to tasks.toml."; "No other terminals. Use + New terminal to open one."

**Component changes.** The v1 Sessions and Tasks views become one Terminal section in `list_view.rs`. Remove the old views, the Kill buttons and their handlers.

**Interaction.** Open attaches and opens the window; Show brings it forward. The pill and button change as soon as a window opens or closes.

**Accessibility.** Row `terminal.task.<name>` / `terminal.session.<name>`, label "<name>, <state>"; buttons `….open` (label "Show <name>" or "Open <name>"), `….start`; `terminal.newTerminal`; `terminal.editTasks`.

**Ownership.** The last-lines text is read only while the Terminal section is shown, kept as two short strings per row, and dropped when you leave the section. No session output is stored anywhere else. (Open question 2.)

**Dependencies.** V2-M2.

**Built.** As decided while building: V2 changes only the UI and its organization, with no new features. So the last lines under a running row and the "working" pill are left out (abduco keeps no output, and reading it would be a new feature). The Tasks and Other terminals lists are one section; the Kill buttons, `stopRow:` and `sessions::stop_cmd` are gone. The container-stopped empty state is the demo's: "Start it with the Start button on the toolbar to run tasks and terminals." The Edit tasks.toml button is always shown, as in the demo.

**Host tasks (added after V2-M6).** A task with `host = true` in `tasks.toml` runs on the Mac, not in the container. Start sends `cd '<project>' && <cmd>` into a new window of the macOS Terminal app (`osascript`, Terminal's `do script`), so it keeps running after Lookout quits and Lookout does not track it: its row always shows Start, with a gray "Host" pill (id `terminal.task.<name>.host`). The first Start asks for permission to control Terminal. While the container is stopped, every task and terminal still shows; container rows and "+ New terminal" are grayed out and can't be pressed, and host rows and their toolbar buttons still work. This replaces the "Container stopped" empty state.

### V2-M7 · Files and Ports sections

**Objective.** Glass controls in Files and Ports, and creating files and folders in place.

**Spike and demo.** Every button, toolbar item, control, status dot and toast uses the spike's shared code ("Built from the spike"), so the spike decides its exact size, style, color and glass. The V2 demo decides where it goes and the general design.

**Layout.**

- **Files bar.** Title "Files"; on the right a glass icon group: New file (`doc.badge.plus`), New folder (`folder.badge.plus`), Collapse folders (`minus.square`).
- **Tree** (`.tree`). File and folder rows; a new item's name is a rename field in its row.
- **Ports rows.** The `.sr` row from V2-M6 with the globe tile and a green dot while listening; `localhost:<port>`; the remap note `→ :<port> in container`; the pill "listening" or "not listening"; Copy URL and Open in browser as one glass icon group (`doc.on.doc`, `arrow.up.right.square`). The note: "When another open project already uses the same port, Lookout maps this one to the next free port on your Mac." Servers without an `appPort` get the same row.

**Interaction.** New file and New folder: as in section 1 (selected folder, "untitled" names, rename at once; Enter or click away keeps it, Escape keeps the first name). Collapse folders closes all folders.

**Accessibility.** `files.newFile`, `files.newFolder`, `files.collapse`, `files.rename` (text field), `ports.<port>.copy`, `ports.<port>.open`.

**Ownership.** The rename state lives in the Files view only while renaming. Open folders are kept as a set of paths owned by the view.

**Dependencies.** V2-M2.

**Built.** The Files bar has New File, New Folder and Collapse Folders as three separate glass icon buttons (first built as one glass icon group; changed so each shows the glass click effect). A new item goes in the selected folder, the selected file's folder, or the top folder, named "untitled" or "untitled folder" with " 2", " 3" when taken. Its folders open and its name field (`files.rename`) opens with the name selected; Enter or clicking away renames it, Escape keeps the first name; pressing New File or New Folder while a name field is open renames that item the same way, then makes the next one. A name with "/" or one already taken shows an error toast. An empty new folder shows in the tree until it is renamed away or deleted. Ports rows use the same row builder as Terminal rows, with Copy URL and Open in browser as two separate glass icon buttons (first one glass icon group). The note is the plan's text. Added in V2-M10: right-clicking a file or folder shows Rename and Delete; Delete shows "Moved <name> to the Trash". Selecting works as in VS Code: a plain click selects one row, Command-click adds or removes a row, Shift-click selects every row from the last row clicked without Shift, and Command- or Shift-click only selects (it opens nothing). Clicking the empty part of the list, below the rows, clears the selection. With the list focused, Cmd-Delete (also File > Move to Trash) moves every selected file and folder to the Trash, and the right-click Delete does the same when the right-clicked row is one of several selected; a selected folder takes the items inside it along, and several items show "Moved <n> items to the Trash".

### V2-M8 · Terminal, file and diff windows

**Objective.** Quiet windows: no title bar until you need it, glass controls in the diff bar.

**Spike and demo.** Every button, toolbar item, control, status dot and toast uses the spike's shared code ("Built from the spike"), so the spike decides its exact size, style, color and glass. The V2 demo decides where it goes and the general design.

**Layout.**

- **All three.** A transparent title bar with no line; the window buttons always show. On hover, or when something in it has focus, the title fades in with a background and a line under it.
- **Terminal window.** The whole window is the terminal background, with no lighter strip at the top. Title `<project>: <session> — <command>`.
- **File window.** Title `<file> — <project>`, with ` · <commit>` for a commit. A change bar beside changed lines (green added, blue changed), then line numbers.
- **Diff window.** Bar: the path and `HEAD → working tree`; on the right the Inline / Side by side glass segmented control (sliding), then Open file as a one-button glass icon group. Side by side has a line between the halves. Added and deleted lines have their own backgrounds; the empty side is hatched.
- No project color dot in any window title.

**Accessibility.** `diff.layout` (group) with `diff.inline` and `diff.split` (radio buttons), `diff.openFile`. The hidden title stays readable.

**Ownership.** Unchanged from v1: rows and text are owned by the window and freed when it closes. The slide animation holds nothing after it ends.

**Dependencies.** V2-M1.

**Built.** One shared quiet title bar for all three windows: a full-size content view, a transparent title bar with no separator, and the native title hidden but still set for accessibility; a cover with the title bar color, a 0.5 pt line and the title fades in over 0.18 s on hover. Nothing in the bar takes focus, so only hover shows it. The diff bar uses the spike's glass segment and a one-button glass icon group (`doc.text`), and grows to 52 pt to fit them. The old segment, the plain flat button and the segment colors are removed. Diff and file windows of the same file now share one title, as the plan says. Added in V2-M10: the title is centered in the bar, with the same room on both sides.

### V2-M9 · Toasts and wording

**Objective.** Every message in one place, in plain words that don't name the tools behind Lookout.

**Spike and demo.** Every button, toolbar item, control, status dot and toast uses the spike's shared code ("Built from the spike"), so the spike decides its exact size, style, color and glass. The V2 demo decides where it goes and the general design.

**Layout** (`.toast`). Glass, with a bar on the inside left and a dot in the toast's color: green ok, yellow notice, red error. The title; under it the description. An error's description is monospace, two lines, then "Show full error" / "Show less". Placed at the bottom right of the project window, above the footer; with no project window, at the screen's bottom right. Slides in from the right edge.

**Interaction.** Section 1, "Toasts". Ok and notice toasts stay 3 s, errors 6 s; an opened error stays until closed. The v1 red strip is removed.

**Wording.** Section 1, "Wording": go through every string in the app and remove "abduco", "git" and "devcontainer" from Lookout's own text.

**Accessibility.** `toast` (group, label the title, value the description), `toast.more`, `toast.close`.

**Ownership.** The project window owns at most 3 toasts; each timer is made when its toast shows and dropped when it hides. Nothing is kept after a toast hides.

**Dependencies.** V2-M2.

**Built.** One toast per project window replaces the red strip; with no project window, a clear borderless window at the screen's bottom right holds it, and that window is kept for reuse. The "Show full error" button shows only when the error is longer than two lines. Kiri's error toasts once when it goes down, not on every poll, and a repository read error toasts once until it changes. The missing-session-tool message now reads "The container is missing a tool Lookout needs"; its Dockerfile line still names the package, since that is a command to copy. Open on a running session whose window is not open shows "Reattached to <name>" (not after Start). Closing a terminal window shows "Detached from <name>" in yellow ("Still running in the container.") when the session still runs, or "Killed <name>" when it ended. Open in browser on a port that is not listening shows "Nothing is listening on :<port>" in red ("Start the task that serves it."). About and Open Project keep their real panels, with no toast.

### V2-M10 · Tests, budget and final check

**Objective.** Test the whole app once, after every other milestone is built. V2 ships when every check passes and the v1 budget still passes.

**Spike and demo.** Every button, toolbar item, control, status dot and toast uses the spike's shared code ("Built from the spike"), so the spike decides its exact size, style, color and glass. The V2 demo decides where it goes and the general design.

**Tasks.**

1. Write a `test-on-mac.sh` step for each check below, and `cargo nextest` tests for the Arrange layout math (one per layout case in section 1) and for the UI text scan.
2. Run `cargo nextest run` and a full `test-on-mac.sh` run.
3. Run the v1 resource budget (`m6-budget`) again.
4. You check every window: placement against the demo, style against the spike.

**Checks.**

- **Shared components (V2-M1).** A test window built from each component matches the spike's sizes (checked with `test-look.py`). Each control is found and pressed by its label from AppleScript.
- **Project window (V2-M2).** The window is 500 pt wide and can't be made wider or narrower; zoom fills the height only. The four rail buttons switch sections. The status dot changes color with Start and Stop. Badges match the counts.
- **Toolbar (V2-M3).** The default set and Icon Only mode on first launch. Dragging adds, moves and removes items, and grouping follows spaces. Separator rules hold. Clicking a task starts and opens it. The layout is the same after a relaunch.
- **Arrange windows (V2-M4).** Each layout case in section 1 puts the windows at the right frames (read through System Events). The icon's value follows windows opening, closing, minimizing and restoring.
- **Changes (V2-M5).** Default shows changes; clicking a commit shows its files; clicking it again shows changes; the split height is kept after a relaunch. No git log read while the view is closed.
- **Terminal section (V2-M6).** Pills and buttons follow window state. Start opens nothing but starts the task (unless clicked from the toolbar). Typing `exit` ends a task and its row shows Start. Idle CPU stays 0.0% with the section open.
- **Files and Ports (V2-M7).** New items appear in the right folder with a free name and are renamed by typing. Collapse closes every folder. Copy and Open work as in v1.
- **Windows (V2-M8).** The title shows only on hover and focus. The window buttons are always visible. The terminal window has no lighter strip at the top. The diff control slides and switches the layout. Memory with three file windows open is still under 70 MB.
- **Toasts and wording (V2-M9).** Each toast in section 1 shows with the right color and time. No string in the app names abduco, git or devcontainer. Idle CPU is 0.0% once the toast is gone.

**Built.** Toasts stack (at most 3, newest at the bottom), progress toasts stay until their result replaces them, and hovering a toast pauses its timer. The Files view has a right-click menu with Rename and Delete (⌘⌫); Delete moves the item to the Trash. Right-click menus have no icons, and an item shows a shortcut only when it has one. The Projects row lost its Open button and got v1's flat "…" button back. Quiet title bars center the title. Restart runs v1's Rebuild, and a Mac step checks that the container runs again with "Container restarted".

**Acceptance.** Two full runs in a row pass with no failures. Every budget row passes. You sign off the look.

**Dependencies.** All other milestones.

### Open questions (for you to decide before V2-M1)

1. **Colors in Files and Changes.** Keep v1's VS Code status colors and file icons (as written above), or switch to the demo's amber/green/red and its icon boxes?
2. **Last lines under running tasks.** The demo shows the last two lines of each running task. v1 left this out because it needs to read session output. Build it in V2-M6, or leave it out again?
3. **Stopping a task.** With the Kill button gone, the only way to stop a task is `exit` in its window. Is that enough, or should there be another way (a menu item or right-click)?
4. **Toolbar layout.** Is the toolbar the same for all projects (saved once for the app), or saved per project?
