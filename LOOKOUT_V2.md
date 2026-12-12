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
  - Clicking a stopped task on the toolbar starts it and opens its terminal window right away. Clicking it again while it runs opens its terminal if closed, or brings the terminal window to the front if open.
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
  - Sidebar icons are 20 pt, in 36 pt buttons, with a 5 pt gap between items.
  - To decide: the selected item's look and movement (a round glass background that slides between items, as tried in prototype B). Decide after looking at Apple's example projects, such as "Landmarks: Building an app with Liquid Glass", running on macOS 26.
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
  - Terminal: "+ New terminal" is a glass capsule with text. Open and Start on task and terminal rows are glass capsules; Start is glass tinted blue so it still stands out. Edit tasks.toml is a round glass icon button (pencil) with the tooltip "Edit tasks.toml" (id `terminal.editTasks`).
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
  - Icon: a rounded square outline with filled rounded blocks inside, with gaps between them, like the macOS arrange icon. The blocks show the layout the click will make: a tall block on the left for the project window, and on the right one block per open file window (top) and terminal window (bottom). The icon updates when a window is opened, closed, minimized or restored. The icon is 22 pt, larger than the other toolbar icons (18 pt).
  - Accessibility: id `toolbar.arrange`, label "Arrange windows".
- **Toasts:**
  - Every error message is shown in a toast. Container progress is shown in a toast too: "Container starting…", "Container stopping…", "Container restarting…".
  - A toast appears at the bottom right of the project window, just above the footer, and slides in from the window's right edge, right to left. With no project window open, it appears at the bottom right of the screen.
  - Each toast has a bold title and, when there are details, a short description under it.
  - Every toast has a color: green when something is done (pushed, pulled, up to date, copied, started, killed, reattached, refreshed, container restarted), yellow for notices and progress (container starting, stopping and restarting, detached, About, Open Project), red for errors (push failed, couldn't copy, container is stopped, nothing listening on a port).
  - An error toast shows the first two lines of the error output (monospace), then a "Show full error" button when there is more. The button shows all of it and turns into "Show less"; while open, the toast stays until it is closed. For example, Push failed shows the error and hint lines from the push.
  - Error toasts stay 6 seconds, others about 3 seconds.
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
