use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Instant;

use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSBackingStoreType, NSControl, NSControlSize, NSFont, NSFontWeightBold, NSFontWeightSemibold,
    NSImageView, NSLayoutConstraint, NSPasteboard, NSPasteboardTypeString, NSProgressIndicator,
    NSProgressIndicatorStyle, NSScreen, NSTableView, NSTextField, NSView, NSVisualEffectMaterial,
    NSVisualEffectView, NSWindow, NSWindowDelegate, NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{
    NSNotification, NSPoint, NSRect, NSSize, NSString, NSTimer, NSURL, ns_string,
};

use lookout::config;
use lookout::container::{
    Cmd, Output, State, Toggle, add_stopped_ports, kiri_status_cmd, kiri_stopped, last_lines,
    listening_cmd, parse_containers, parse_listening, parse_state, port_free, start_kiri_cmd,
    start_stopped, state_cmd, stop_cmd, up,
};
use lookout::git::{self, Repo};
use lookout::history;
use lookout::lists::{
    Body, Ports, Row, Tag, claude_running, is_claude, open_command, port_counts, ports_body,
    sessions_body, shown_command, tasks_body,
};
use lookout::projects::Project;
use lookout::refresh::Throttle;
use lookout::sessions::{self, Sessions, next_shell_name};
use lookout::tasks::{self, Task};
use lookout::tree::{self, Kind as TreeKind, change_rows, tree_rows};

use super::file_list::{self, FileList};
use super::file_window::View;
use super::history_view::{self, HistoryView};
use super::list_view::Button;
use super::style::{
    ACC, AMBER, BADGE_DARK, BADGE_GRAY, BUTTON_FILL, Badge, DIM, FlatButton, GREEN, INK, Kind,
    Panel, RED, Rgba, RowControl, TERM, WHITE, WIN, add, at_most, dot, eq, fill, fill_width,
    frosted, height_of, hex, line, panel, shrinks, size, symbol_view, text,
};
use super::watch::Watcher;
use super::{
    file_windows_changed, in_background, list_view, open_file, open_terminal, terminal_open,
};

// Sidebar items and rail buttons are this far apart, so the icons line up either way.
const NAV_PITCH: f64 = 40.0;
// Must stay longer than the watcher's latency, or one burst still runs git twice.
const QUIET: f64 = 0.5;
// Files that never stop changing, such as a log, would otherwise hold git status back forever.
const BURST_MAX: f64 = 2.0;
const TASKS_FILE: &str = ".devcontainer/tasks.toml";
const TASKS_NOTE: &str =
    "Started tasks run detached in abduco. Open one to attach a terminal window.";
const PORTS_NOTE: &str = "Ports come from appPort in devcontainer.json. When another open project already publishes the same port, Lookout maps this one to the next free port on your Mac. The dev container CLI publishes them; it doesn't auto-forward like VS Code.";

const VIEWS: [(&str, &str); 6] = [
    ("Files", "folder"),
    ("Changes", "arrow.triangle.branch"),
    ("History", "clock"),
    ("Sessions", "terminal"),
    ("Tasks", "play"),
    ("Ports", "globe"),
];
const FILES: usize = 0;
const CHANGES: usize = 1;
const HISTORY: usize = 2;
const SESSIONS: usize = 3;
const TASKS: usize = 4;
const PORTS: usize = 5;
const SIDEBAR_WIDTH: f64 = 196.0;
// Keep the order: `syncAction:` reads a button's index as Pull, Push, Fetch.
const SYNC_BUTTONS: [(&str, &str); 3] = [
    ("arrow.down", "0"),
    ("arrow.up", "0"),
    ("arrow.triangle.2.circlepath", ""),
];
const RAIL_WIDTH: f64 = 46.0;

struct NavItem {
    row: Retained<RowControl>,
    icon: Retained<NSImageView>,
    badge: Option<Badge>,
}

struct Footer {
    branch: Retained<NSTextField>,
    sync: [Retained<FlatButton>; 3],
    spinner: Retained<NSProgressIndicator>,
    claude_dot: Retained<Panel>,
    claude: Retained<NSTextField>,
}

struct RailItem {
    button: Retained<RowControl>,
    icon: Retained<NSImageView>,
    badge: Option<Badge>,
}

pub struct Ivars {
    project: Project,
    window: Retained<NSWindow>,
    dot: Retained<Panel>,
    line: Retained<NSTextField>,
    error_label: Retained<NSTextField>,
    error_strip: Retained<Panel>,
    error_shown: Retained<NSLayoutConstraint>,
    error_hidden: Retained<NSLayoutConstraint>,
    toggle: Retained<FlatButton>,
    rebuild: Retained<FlatButton>,
    nav: Vec<NavItem>,
    sidebar: Retained<NSVisualEffectView>,
    rail: Retained<NSVisualEffectView>,
    sidebar_shown: Retained<NSLayoutConstraint>,
    sidebar_hidden: Retained<NSLayoutConstraint>,
    rail_container: Retained<RowControl>,
    rail_dot: Retained<Panel>,
    rail_views: Vec<RailItem>,
    rail_new: Retained<RowControl>,
    rail_new_shown: Retained<NSLayoutConstraint>,
    rail_new_hidden: Retained<NSLayoutConstraint>,
    selected: Cell<usize>,
    detail_box: Retained<Panel>,
    footer: Footer,
    syncing: Cell<bool>,
    list: RefCell<Option<Retained<NSView>>>,
    rows: RefCell<Vec<Row>>,
    shown: RefCell<Option<(&'static str, Option<Button>, Body)>>,
    sessions: RefCell<Option<Sessions>>,
    tasks: RefCell<Result<Vec<Task>, String>>,
    ports: RefCell<Option<Ports>>,
    state: RefCell<Option<State>>,
    doing: Cell<Option<&'static str>>,
    reading: Cell<bool>,
    reread: Cell<bool>,
    throttle: RefCell<Throttle>,
    file_list: RefCell<Option<Retained<FileList>>>,
    history: RefCell<Option<Retained<HistoryView>>>,
    repo: RefCell<Option<Option<Repo>>>,
    expanded: RefCell<HashSet<String>>,
    selected_path: RefCell<Option<String>>,
    git_reading: Cell<bool>,
    git_again: Cell<bool>,
    stale: Cell<bool>,
    git_error: RefCell<Option<String>>,
    /// Line counts are only read while Changes is open.
    counted: Cell<bool>,
    closed: Cell<bool>,
    watcher: RefCell<Option<Watcher>>,
    /// Restarted by each file event, so a burst of edits runs one `git status` after it ends.
    quiet: RefCell<Option<Retained<NSTimer>>>,
    /// When the first file event of the current burst came.
    burst_start: Cell<Option<Instant>>,
    /// `None` while nothing is watched, so a failed start is tried again on the next read.
    watched_git_dir: RefCell<Option<Option<PathBuf>>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutProjectWindow"]
    #[ivars = Ivars]
    pub struct ProjectWindow;

    unsafe impl NSObjectProtocol for ProjectWindow {}

    unsafe impl NSWindowDelegate for ProjectWindow {
        #[unsafe(method(windowDidBecomeKey:))]
        fn window_did_become_key(&self, _note: &NSNotification) {
            self.refresh(false);
            let ivars = self.ivars();
            if ivars.stale.get() {
                self.read_git();
            }
        }

        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _note: &NSNotification) {
            let ivars = self.ivars();
            ivars.window.setDelegate(None);
            ivars.closed.set(true);
            ivars.watcher.take();
            // A scheduled timer keeps its target alive until it fires.
            if let Some(timer) = ivars.quiet.take() {
                timer.invalidate();
            }
            super::project_window_closed(&ivars.project.path);
        }
    }

    impl ProjectWindow {
        #[unsafe(method(filesQuiet:))]
        fn files_quiet(&self, _timer: &NSTimer) {
            self.ivars().quiet.take();
            self.ivars().burst_start.take();
            self.files_settled();
        }

        #[unsafe(method(refresh:))]
        fn refresh_action(&self, _sender: Option<&AnyObject>) {
            self.refresh(false);
        }

        #[unsafe(method(toggleContainer:))]
        fn toggle_container(&self, _sender: Option<&AnyObject>) {
            let Some(state) = self.ivars().state.borrow().clone() else {
                return;
            };
            match (state.toggle(), state) {
                (Toggle::Stop, State::Running { id }) => {
                    self.run_action("stopping…", move || stop_cmd(&id).run())
                }
                (Toggle::Start, State::Stopped { .. }) => {
                    let path = self.ivars().project.path.clone();
                    self.run_action("starting…", move || start_stopped(&path))
                }
                (Toggle::Start, _) => {
                    let path = self.ivars().project.path.clone();
                    self.run_action("starting…", move || up(&path, false))
                }
                (Toggle::StartKiri, _) => {
                    self.run_action("starting Kiri…", || start_kiri_cmd().run())
                }
                _ => {}
            }
        }

        #[unsafe(method(rebuildContainer:))]
        fn rebuild_container(&self, _sender: Option<&AnyObject>) {
            let path = self.ivars().project.path.clone();
            self.run_action("rebuilding…", move || up(&path, true));
        }

        #[unsafe(method(copyURL:))]
        fn copy_url(&self, sender: Option<&NSControl>) {
            let Some(url) = sender.map(|s| port_url(s.tag())) else {
                return;
            };
            let board = NSPasteboard::generalPasteboard();
            board.clearContents();
            board.setString_forType(&NSString::from_str(&url), unsafe { NSPasteboardTypeString });
        }

        #[unsafe(method(openURL:))]
        fn open_url(&self, sender: Option<&NSControl>) {
            let url = sender.and_then(|s| NSURL::URLWithString(&NSString::from_str(&port_url(s.tag()))));
            if let Some(url) = url {
                NSWorkspace::sharedWorkspace().openURL(&url);
            }
        }

        #[unsafe(method(newTerminal:))]
        fn new_terminal(&self, _sender: Option<&AnyObject>) {
            let path = &self.ivars().project.path;
            let name = match &*self.ivars().sessions.borrow() {
                Some(Sessions::List(list)) => next_shell_name(list, |n| terminal_open(path, n)),
                _ => return,
            };
            self.open_session(&name);
        }

        #[unsafe(method(openRow:))]
        fn open_row(&self, sender: Option<&NSControl>) {
            let Some(row) = self.row(sender) else { return };
            self.open_session(&row.name);
        }

        #[unsafe(method(startRow:))]
        fn start_row(&self, sender: Option<&NSControl>) {
            let Some(row) = self.row(sender) else { return };
            let path = &self.ivars().project.path;
            let cmd = if row.tag == Tag::Exited {
                sessions::restart_cmd(path, &row.name, &row.cmd)
            } else {
                sessions::start_cmd(path, &row.name, &row.cmd)
            };
            self.run_session_cmd(cmd, "Could not start the task.");
        }

        #[unsafe(method(selectView:))]
        fn select_view(&self, sender: Option<&NSControl>) {
            if let Some(index) = sender.and_then(|s| usize::try_from(s.tag()).ok()) {
                self.select(index);
            }
        }

        #[unsafe(method(showChanges:))]
        fn show_changes(&self, _sender: Option<&AnyObject>) {
            self.select(CHANGES);
        }

        #[unsafe(method(showHistory:))]
        fn show_history_action(&self, _sender: Option<&AnyObject>) {
            self.select(HISTORY);
        }

        #[unsafe(method(clickCommitFile:))]
        fn click_commit_file(&self, sender: Option<&NSTableView>) {
            let file = sender.and_then(|table| {
                self.ivars().history.borrow().as_ref()?.file_at(table.clickedRow())
            });
            if let Some((path, view, status)) = file {
                self.open_file(&path, view, status);
            }
        }

        #[unsafe(method(clickFile:))]
        fn click_file(&self, sender: Option<&NSTableView>) {
            let ivars = self.ivars();
            let row = sender.and_then(|table| {
                ivars.file_list.borrow().as_ref()?.row(table.clickedRow())
            });
            let Some(row) = row else { return };
            match row.kind {
                TreeKind::Folder { .. } => {
                    let mut expanded = ivars.expanded.borrow_mut();
                    if !expanded.remove(&row.path) {
                        expanded.insert(row.path);
                    }
                }
                TreeKind::File { change } => {
                    if ivars.selected.get() == CHANGES {
                        self.open_file(&row.path, View::Diff, change.map(|c| c.status));
                    } else {
                        self.open_file(&row.path, View::File, None);
                    }
                    ivars.selected_path.replace(Some(row.path));
                }
            }
            self.show_selected_view();
        }

        #[unsafe(method(syncAction:))]
        fn sync_action(&self, sender: Option<&NSControl>) {
            let what = match sender.map(|s| s.tag()) {
                Some(0) => history::Sync::Pull,
                Some(1) => history::Sync::Push,
                _ => history::Sync::Fetch,
            };
            self.sync(what);
        }

        #[unsafe(method(editTasks:))]
        fn edit_tasks(&self, _sender: Option<&AnyObject>) {
            self.open_file(TASKS_FILE, View::File, None);
        }

        #[unsafe(method(toggleSidebar:))]
        fn toggle_sidebar(&self, _sender: Option<&AnyObject>) {
            let ivars = self.ivars();
            let show = ivars.sidebar.isHidden();
            ivars.sidebar.setHidden(!show);
            ivars.rail.setHidden(show);
            swap(&ivars.sidebar_shown, &ivars.sidebar_hidden, show);
        }

        #[unsafe(method(stopRow:))]
        fn stop_row(&self, sender: Option<&NSControl>) {
            let Some(row) = self.row(sender) else { return };
            self.run_session_cmd(
                sessions::stop_cmd(&self.ivars().project.path, &row.name),
                "No abduco process matched this session, so nothing was stopped.",
            );
        }
    }
);

impl ProjectWindow {
    pub fn new(mtm: MainThreadMarker, project: Project) -> Retained<Self> {
        let screen = NSScreen::mainScreen(mtm).map_or(f64::MAX, |s| s.visibleFrame().size.height);
        let frame = NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(660.0, 780.0_f64.min(screen - 28.0)),
        );
        let style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable
            | NSWindowStyleMask::Resizable
            | NSWindowStyleMask::FullSizeContentView;
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                frame,
                style,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&NSString::from_str(&format!(
            "Lookout — {}",
            project.name()
        )));
        window.setTitlebarAppearsTransparent(true);
        let root = panel(mtm, None, 0.0);
        window.setContentView(Some(&root));
        let titlebar_height = root.bounds().size.height - window.contentLayoutRect().size.height;
        let titlebar = frosted(mtm, NSVisualEffectMaterial::Titlebar);
        add(&root, &titlebar);
        fill_width(&titlebar, &root);
        eq(&titlebar.topAnchor(), &root.topAnchor(), 0.0);
        height_of(&titlebar, titlebar_height);
        let titlebar_line = line(mtm);
        root.addSubview(&titlebar_line);
        fill_width(&titlebar_line, &root);
        eq(&titlebar_line.topAnchor(), &titlebar.bottomAnchor(), 0.0);
        height_of(&titlebar_line, 1.0);
        let body = panel(mtm, None, 0.0);
        add(&root, &body);
        fill_width(&body, &root);
        eq(&body.topAnchor(), &titlebar_line.bottomAnchor(), 0.0);
        eq(&body.bottomAnchor(), &root.bottomAnchor(), 0.0);

        let sidebar = frosted(mtm, NSVisualEffectMaterial::Sidebar);
        add(&body, &sidebar);
        eq(&sidebar.leadingAnchor(), &body.leadingAnchor(), 0.0);
        eq(&sidebar.topAnchor(), &body.topAnchor(), 0.0);
        eq(&sidebar.bottomAnchor(), &body.bottomAnchor(), 0.0);
        sidebar
            .widthAnchor()
            .constraintEqualToConstant(SIDEBAR_WIDTH)
            .setActive(true);
        let rail = frosted(mtm, NSVisualEffectMaterial::Sidebar);
        add(&body, &rail);
        eq(&rail.leadingAnchor(), &body.leadingAnchor(), 0.0);
        eq(&rail.topAnchor(), &body.topAnchor(), 0.0);
        eq(&rail.bottomAnchor(), &body.bottomAnchor(), 0.0);
        rail.widthAnchor()
            .constraintEqualToConstant(RAIL_WIDTH)
            .setActive(true);
        rail.setHidden(true);
        let divider = panel(mtm, Some(hex(Rgba(WHITE, 0.1))), 0.0);
        add(&body, &divider);
        let sidebar_shown = divider
            .leadingAnchor()
            .constraintEqualToAnchor(&sidebar.trailingAnchor());
        let sidebar_hidden = divider
            .leadingAnchor()
            .constraintEqualToAnchor(&rail.trailingAnchor());
        sidebar_shown.setActive(true);
        eq(&divider.topAnchor(), &body.topAnchor(), 0.0);
        eq(&divider.bottomAnchor(), &body.bottomAnchor(), 0.0);
        divider
            .widthAnchor()
            .constraintEqualToConstant(1.0)
            .setActive(true);
        let pane = panel(mtm, Some(hex(WIN)), 0.0);
        add(&body, &pane);
        eq(&pane.leadingAnchor(), &divider.trailingAnchor(), 0.0);
        eq(&pane.trailingAnchor(), &body.trailingAnchor(), 0.0);
        eq(&pane.topAnchor(), &body.topAnchor(), 0.0);
        eq(&pane.bottomAnchor(), &body.bottomAnchor(), 0.0);

        let status = dot(mtm, DIM, 8.0);
        add(&sidebar, &status);
        eq(&status.leadingAnchor(), &sidebar.leadingAnchor(), 14.0);
        let toggle = FlatButton::new(
            mtm,
            Kind::Icon(Toggle::Start.symbol()),
            Toggle::Start.tip(),
            sel!(toggleContainer:),
            0,
            None,
        );
        add(&sidebar, &toggle);
        eq(&sidebar.trailingAnchor(), &toggle.trailingAnchor(), 8.0);
        eq(&toggle.topAnchor(), &sidebar.topAnchor(), 12.0);
        let rebuild = FlatButton::new(
            mtm,
            Kind::Icon("arrow.triangle.2.circlepath"),
            "Rebuild container",
            sel!(rebuildContainer:),
            0,
            None,
        );
        add(&sidebar, &rebuild);
        eq(&toggle.leadingAnchor(), &rebuild.trailingAnchor(), 6.0);
        eq(&rebuild.centerYAnchor(), &toggle.centerYAnchor(), 0.0);
        eq(&status.centerYAnchor(), &toggle.centerYAnchor(), 0.0);
        let name = text(
            mtm,
            &project.name(),
            NSFont::boldSystemFontOfSize(14.0),
            INK,
        );
        shrinks(&name);
        add(&sidebar, &name);
        eq(&name.leadingAnchor(), &status.trailingAnchor(), 6.0);
        eq(&name.centerYAnchor(), &toggle.centerYAnchor(), 0.0);
        at_most(&name.trailingAnchor(), &rebuild.leadingAnchor(), -6.0);
        let state_line = text(
            mtm,
            "reading…",
            NSFont::monospacedSystemFontOfSize_weight(12.0, 0.0),
            DIM,
        );
        shrinks(&state_line);
        add(&sidebar, &state_line);
        eq(&state_line.leadingAnchor(), &status.leadingAnchor(), 0.0);
        eq(&state_line.topAnchor(), &toggle.bottomAnchor(), 1.0);
        at_most(
            &state_line.trailingAnchor(),
            &sidebar.trailingAnchor(),
            -8.0,
        );

        let nav_line = line(mtm);
        sidebar.addSubview(&nav_line);
        eq(&nav_line.topAnchor(), &state_line.bottomAnchor(), 10.0);
        eq(&nav_line.leadingAnchor(), &sidebar.leadingAnchor(), 6.0);
        eq(&sidebar.trailingAnchor(), &nav_line.trailingAnchor(), 6.0);
        height_of(&nav_line, 1.0);
        let mut top = nav_line.bottomAnchor();
        let mut gap = 8.0;
        let nav: Vec<NavItem> = VIEWS
            .iter()
            .enumerate()
            .map(|(i, (title, symbol))| {
                let row =
                    RowControl::new(mtm, 0.07, 6.0, Some(sel!(selectView:)), None, None, i, None);
                add(&sidebar, &row);
                eq(&row.topAnchor(), &top, gap);
                eq(&row.leadingAnchor(), &sidebar.leadingAnchor(), 6.0);
                eq(&sidebar.trailingAnchor(), &row.trailingAnchor(), 6.0);
                height_of(&row, 28.0);
                let icon = symbol_view(mtm, symbol, DIM, 18.0, 20.0);
                add(&row, &icon);
                eq(&icon.leadingAnchor(), &row.leadingAnchor(), 8.0);
                eq(&icon.centerYAnchor(), &row.centerYAnchor(), 0.0);
                let font = NSFont::boldSystemFontOfSize(13.0);
                let name = text(mtm, title, font, INK);
                shrinks(&name);
                add(&row, &name);
                eq(&name.leadingAnchor(), &icon.trailingAnchor(), 7.0);
                eq(&name.centerYAnchor(), &row.centerYAnchor(), 0.0);
                let badge = matches!(i, CHANGES | SESSIONS | TASKS | PORTS).then(|| {
                    let font = NSFont::monospacedSystemFontOfSize_weight(11.0, unsafe {
                        NSFontWeightSemibold
                    });
                    let color = if i == PORTS { DIM } else { INK.into() };
                    Badge::new(mtm, font, color, BUTTON_FILL, 6.0)
                });
                match &badge {
                    Some(badge) => {
                        add(&row, &badge.pill);
                        eq(&row.trailingAnchor(), &badge.pill.trailingAnchor(), 6.0);
                        eq(&badge.pill.centerYAnchor(), &row.centerYAnchor(), 0.0);
                        at_most(&name.trailingAnchor(), &badge.pill.leadingAnchor(), -7.0);
                    }
                    None if i == HISTORY => {
                        let hint = text(mtm, "⌘2", NSFont::systemFontOfSize(11.0), DIM);
                        add(&row, &hint);
                        eq(&row.trailingAnchor(), &hint.trailingAnchor(), 6.0);
                        eq(&hint.centerYAnchor(), &row.centerYAnchor(), 0.0);
                        at_most(&name.trailingAnchor(), &hint.leadingAnchor(), -7.0);
                    }
                    None => at_most(&name.trailingAnchor(), &row.trailingAnchor(), -6.0),
                }
                top = row.bottomAnchor();
                gap = NAV_PITCH - 28.0;
                NavItem { row, icon, badge }
            })
            .collect();

        let rail_button = |click: Sel, tag: usize, symbol: &str, tip: &str| {
            let button = RowControl::new(mtm, 0.08, 8.0, Some(click), None, None, tag, None);
            add(&rail, &button);
            size(&button, 34.0, 34.0);
            eq(&button.centerXAnchor(), &rail.centerXAnchor(), 0.0);
            button.setToolTip(Some(&NSString::from_str(tip)));
            let icon = symbol_view(mtm, symbol, DIM, 18.0, 34.0);
            add(&button, &icon);
            eq(&icon.centerXAnchor(), &button.centerXAnchor(), 0.0);
            eq(&icon.centerYAnchor(), &button.centerYAnchor(), 0.0);
            (button, icon)
        };
        let (rail_container, _) = rail_button(sel!(toggleSidebar:), 0, "shippingbox", "");
        eq(&rail_container.topAnchor(), &rail.topAnchor(), 6.0);
        let ring = panel(mtm, Some(hex(TERM)), 5.5);
        add(&rail_container, &ring);
        size(&ring, 11.0, 11.0);
        eq(
            &rail_container.trailingAnchor(),
            &ring.trailingAnchor(),
            3.0,
        );
        eq(&rail_container.bottomAnchor(), &ring.bottomAnchor(), 3.0);
        let rail_dot = dot(mtm, DIM, 7.0);
        add(&ring, &rail_dot);
        eq(&rail_dot.centerXAnchor(), &ring.centerXAnchor(), 0.0);
        eq(&rail_dot.centerYAnchor(), &ring.centerYAnchor(), 0.0);
        let rail_line = line(mtm);
        rail.addSubview(&rail_line);
        size(&rail_line, 22.0, 1.0);
        eq(&rail_line.centerXAnchor(), &rail.centerXAnchor(), 0.0);
        eq(&rail_line.topAnchor(), &rail_container.bottomAnchor(), 7.0);
        let (rail_new, _) = rail_button(sel!(newTerminal:), 0, "plus", "New terminal");
        rail_new.setHidden(true);
        let mut top = rail_line.bottomAnchor();
        let mut gap = 7.0;
        let rail_views: Vec<_> = VIEWS
            .iter()
            .enumerate()
            .map(|(i, (title, symbol))| {
                let (button, icon) = rail_button(sel!(selectView:), i, symbol, title);
                if i != TASKS {
                    eq(&button.topAnchor(), &top, gap);
                }
                top = button.bottomAnchor();
                gap = NAV_PITCH - 34.0;
                let badge = matches!(i, CHANGES | SESSIONS | TASKS | PORTS).then(|| {
                    let font = NSFont::monospacedSystemFontOfSize_weight(10.0, unsafe {
                        NSFontWeightBold
                    });
                    let badge = match i {
                        CHANGES => Badge::new(mtm, font, BADGE_DARK, AMBER, 3.0),
                        PORTS => Badge::new(mtm, font, WHITE, GREEN, 3.0),
                        _ => Badge::new(mtm, font, INK, BADGE_GRAY, 3.0),
                    };
                    add(&button, &badge.pill);
                    eq(&badge.pill.topAnchor(), &button.topAnchor(), 1.0);
                    eq(&button.trailingAnchor(), &badge.pill.trailingAnchor(), 0.0);
                    badge
                });
                RailItem {
                    button,
                    icon,
                    badge,
                }
            })
            .collect();
        let after_sessions = rail_views[SESSIONS].button.bottomAnchor();
        let tasks_top = rail_views[TASKS].button.topAnchor();
        eq(&rail_new.topAnchor(), &after_sessions, NAV_PITCH - 34.0);
        let rail_new_shown =
            tasks_top.constraintEqualToAnchor_constant(&rail_new.bottomAnchor(), NAV_PITCH - 34.0);
        let rail_new_hidden =
            tasks_top.constraintEqualToAnchor_constant(&after_sessions, NAV_PITCH - 34.0);
        rail_new_hidden.setActive(true);

        let error_strip = panel(mtm, Some(hex(WIN)), 0.0);
        add(&pane, &error_strip);
        fill_width(&error_strip, &pane);
        eq(&error_strip.topAnchor(), &pane.topAnchor(), 0.0);
        let error_label = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error_label.setFont(Some(&NSFont::systemFontOfSize(12.0)));
        error_label.setTextColor(Some(&hex(RED)));
        error_label.setSelectable(true);
        add(&error_strip, &error_label);
        eq(&error_label.topAnchor(), &error_strip.topAnchor(), 8.0);
        eq(
            &error_label.leadingAnchor(),
            &error_strip.leadingAnchor(),
            14.0,
        );
        eq(
            &error_strip.trailingAnchor(),
            &error_label.trailingAnchor(),
            14.0,
        );
        let error_line = line(mtm);
        error_strip.addSubview(&error_line);
        fill_width(&error_line, &error_strip);
        eq(&error_line.topAnchor(), &error_label.bottomAnchor(), 8.0);
        eq(&error_line.bottomAnchor(), &error_strip.bottomAnchor(), 0.0);
        height_of(&error_line, 1.0);
        error_strip.setHidden(true);

        let foot = panel(mtm, None, 0.0);
        add(&pane, &foot);
        fill_width(&foot, &pane);
        eq(&foot.bottomAnchor(), &pane.bottomAnchor(), 0.0);
        let foot_line = line(mtm);
        foot.addSubview(&foot_line);
        fill_width(&foot_line, &foot);
        eq(&foot_line.topAnchor(), &foot.topAnchor(), 0.0);
        height_of(&foot_line, 1.0);
        let branch = text(
            mtm,
            "",
            NSFont::systemFontOfSize_weight(12.0, unsafe { NSFontWeightSemibold }),
            INK,
        );
        add(&foot, &branch);
        eq(&branch.leadingAnchor(), &foot.leadingAnchor(), 10.0);
        let sync = std::array::from_fn(|i| {
            let (symbol, count) = SYNC_BUTTONS[i];
            let button =
                FlatButton::new(mtm, Kind::Sync(symbol), count, sel!(syncAction:), i, None);
            add(&foot, &button);
            button
        });
        let [pull, push, fetch]: &[Retained<FlatButton>; 3] = &sync;
        eq(&pull.topAnchor(), &foot_line.bottomAnchor(), 5.0);
        eq(&foot.bottomAnchor(), &pull.bottomAnchor(), 5.0);
        eq(&pull.leadingAnchor(), &branch.trailingAnchor(), 8.0);
        eq(&push.leadingAnchor(), &pull.trailingAnchor(), 2.0);
        eq(&fetch.leadingAnchor(), &push.trailingAnchor(), 2.0);
        let spinner = NSProgressIndicator::new(mtm);
        spinner.setStyle(NSProgressIndicatorStyle::Spinning);
        spinner.setControlSize(NSControlSize::Small);
        spinner.setDisplayedWhenStopped(false);
        add(&foot, &spinner);
        eq(&spinner.leadingAnchor(), &fetch.trailingAnchor(), 8.0);
        let claude = text(mtm, "", NSFont::systemFontOfSize(12.0), DIM);
        add(&foot, &claude);
        eq(&foot.trailingAnchor(), &claude.trailingAnchor(), 10.0);
        let claude_dot = dot(mtm, DIM, 8.0);
        add(&foot, &claude_dot);
        eq(&claude.leadingAnchor(), &claude_dot.trailingAnchor(), 5.0);
        let middle = pull.centerYAnchor();
        let views: [&NSView; 6] = [&branch, push, fetch, &spinner, &claude, &claude_dot];
        for view in views {
            eq(&view.centerYAnchor(), &middle, 0.0);
        }
        let footer = Footer {
            branch,
            sync,
            spinner,
            claude_dot,
            claude,
        };

        let detail_box = panel(mtm, None, 0.0);
        add(&pane, &detail_box);
        fill_width(&detail_box, &pane);
        eq(&detail_box.bottomAnchor(), &foot.topAnchor(), 0.0);
        let error_shown = detail_box
            .topAnchor()
            .constraintEqualToAnchor(&error_strip.bottomAnchor());
        let error_hidden = detail_box
            .topAnchor()
            .constraintEqualToAnchor(&pane.topAnchor());
        error_hidden.setActive(true);

        let this = Self::alloc(mtm).set_ivars(Ivars {
            project,
            window,
            dot: status,
            line: state_line,
            error_label,
            error_strip,
            error_shown,
            error_hidden,
            toggle,
            rebuild,
            nav,
            sidebar,
            rail,
            sidebar_shown,
            sidebar_hidden,
            rail_container,
            rail_dot,
            rail_views,
            rail_new,
            rail_new_shown,
            rail_new_hidden,
            selected: Cell::new(SESSIONS),
            detail_box,
            footer,
            syncing: Cell::new(false),
            list: RefCell::new(None),
            rows: RefCell::new(Vec::new()),
            shown: RefCell::new(None),
            sessions: RefCell::new(None),
            tasks: RefCell::new(Ok(Vec::new())),
            ports: RefCell::new(None),
            state: RefCell::new(None),
            doing: Cell::new(None),
            reading: Cell::new(false),
            reread: Cell::new(false),
            throttle: RefCell::new(Throttle::default()),
            file_list: RefCell::new(None),
            history: RefCell::new(None),
            repo: RefCell::new(None),
            expanded: RefCell::new(HashSet::new()),
            selected_path: RefCell::new(None),
            git_reading: Cell::new(false),
            git_again: Cell::new(false),
            stale: Cell::new(false),
            git_error: RefCell::new(None),
            counted: Cell::new(false),
            closed: Cell::new(false),
            watcher: RefCell::new(None),
            quiet: RefCell::new(None),
            burst_start: Cell::new(None),
            watched_git_dir: RefCell::new(None),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        let ivars = this.ivars();
        let controls = [&**ivars.toggle, &**ivars.rebuild]
            .into_iter()
            .chain(ivars.nav.iter().map(|item| -> &NSControl { &item.row }))
            .chain(ivars.rail_views.iter().map(|r| -> &NSControl { &r.button }))
            .chain([&**ivars.rail_container, &**ivars.rail_new])
            .chain(ivars.footer.sync.iter().map(|b| -> &NSControl { b }));
        for control in controls {
            unsafe { control.setTarget(Some(&this)) };
        }
        ivars
            .window
            .setDelegate(Some(ProtocolObject::from_ref(&*this)));
        this.watch(None);
        this.select(SESSIONS);
        this.apply_state();
        this.apply_badges();
        this.apply_footer();
        ivars.window.setContentMinSize(NSSize::new(660.0, 360.0));
        ivars.window.setContentMaxSize(NSSize::new(660.0, f64::MAX));
        this
    }

    fn select(&self, index: usize) {
        let ivars = self.ivars();
        ivars.selected.set(index);
        for (i, item) in ivars.nav.iter().enumerate() {
            let on = i == index;
            item.row.set_selected(on);
            let color = hex(if on { ACC.into() } else { DIM });
            item.icon.setContentTintColor(Some(&color));
        }
        for (i, item) in ivars.rail_views.iter().enumerate() {
            item.button.set_selected(i == index);
            item.icon
                .setContentTintColor(Some(&hex(if i == index { ACC.into() } else { DIM })));
        }
        self.show_selected_view();
        let repo_read = matches!(*ivars.repo.borrow(), Some(Some(_)));
        if matches!(index, CHANGES | HISTORY) && repo_read && !ivars.counted.get() {
            self.read_git();
        }
    }

    pub fn window(&self) -> &NSWindow {
        &self.ivars().window
    }

    pub fn show(&self) {
        self.ivars().window.makeKeyAndOrderFront(None);
    }

    fn refresh(&self, force: bool) {
        let ivars = self.ivars();
        if ivars.reading.get() && force {
            ivars.reread.set(true);
        }
        if ivars.doing.get().is_some() || ivars.reading.get() {
            return;
        }
        let mut throttle = ivars.throttle.borrow_mut();
        if force {
            throttle.reset();
        }
        if !throttle.should_run(Instant::now()) {
            return;
        }
        drop(throttle);
        self.read_git();
        ivars.reading.set(true);
        let path = ivars.project.path.clone();
        // Binding a port to test it can make a container starting on that port fail.
        let probe_ports = !super::actions_running();
        in_background(
            self,
            self.mtm(),
            move || {
                let tasks = tasks::load(&path);
                let app = config::read(&path).map(|c| config::app_ports(&c));
                let kiri = kiri_status_cmd().run();
                if kiri_stopped(kiri.ok, &kiri.stdout) {
                    let ports = Ports {
                        app,
                        containers: Vec::new(),
                        listening: Vec::new(),
                        busy: Some(Vec::new()),
                    };
                    return (State::KiriDown, kiri.stderr, None, tasks, ports);
                }
                let out = state_cmd().run();
                let mut containers = parse_containers(&out.stdout);
                let state = parse_state(out.ok, &containers, &path);
                let running = match &state {
                    State::Running { id } => Some(id.as_str()),
                    _ => None,
                };
                let sessions = running.map(|_| {
                    let list = sessions::list_cmd(&path).run();
                    sessions::parse_list(list.ok, &list.stdout, &list.stderr)
                });
                let app_hosts: Vec<u16> = app
                    .as_ref()
                    .map(|a| a.iter().map(|p| p.host).collect())
                    .unwrap_or_default();
                let listening = match running {
                    Some(id) if !app_hosts.is_empty() => {
                        parse_listening(&listening_cmd(id).run().stdout)
                    }
                    _ => Vec::new(),
                };
                if !app_hosts.is_empty() {
                    add_stopped_ports(&mut containers, &path);
                }
                let busy =
                    probe_ports.then(|| app_hosts.into_iter().filter(|&h| !port_free(h)).collect());
                let ports = Ports {
                    app,
                    containers,
                    listening,
                    busy,
                };
                (state, out.stderr, sessions, tasks, ports)
            },
            |this, (state, stderr, sessions, tasks, ports)| {
                let ivars = this.ivars();
                ivars.reading.set(false);
                // A read that started before an action finished shows the old state.
                if ivars.doing.get().is_some() || ivars.reread.replace(false) {
                    this.refresh(true);
                    return;
                }
                if state == State::KiriDown && !stderr.trim().is_empty() {
                    this.show_error(Some(&last_lines(&stderr, 5)));
                }
                *ivars.state.borrow_mut() = Some(state);
                *ivars.sessions.borrow_mut() = sessions;
                *ivars.tasks.borrow_mut() = tasks;
                let mut ports = ports;
                if ports.busy.is_none() {
                    ports.busy = ivars.ports.borrow().as_ref().and_then(|p| p.busy.clone());
                }
                *ivars.ports.borrow_mut() = Some(ports);
                this.apply_state();
                this.apply_badges();
                this.apply_footer();
                this.show_selected_view();
            },
        );
    }

    fn read_git(&self) {
        let ivars = self.ivars();
        if ivars.git_reading.get() {
            ivars.git_again.set(true);
            return;
        }
        ivars.git_reading.set(true);
        ivars.stale.set(false);
        let path = ivars.project.path.clone();
        let with_counts = matches!(ivars.selected.get(), CHANGES | HISTORY);
        in_background(
            self,
            self.mtm(),
            move || (with_counts, git::read(&path, with_counts)),
            |this, (with_counts, result)| {
                let ivars = this.ivars();
                ivars.git_reading.set(false);
                match result {
                    Ok(repo) => {
                        ivars.counted.set(with_counts);
                        let git_dir = repo.as_ref().map(|r| r.git_dir.clone());
                        if !ivars.closed.get()
                            && ivars.watched_git_dir.borrow().as_ref() != Some(&git_dir)
                        {
                            this.watch(git_dir);
                        }
                        ivars.repo.replace(Some(repo));
                        let failed = ivars.git_error.take();
                        // Another action may have put its own error in the strip since.
                        if failed.is_some_and(|e| ivars.error_label.stringValue().to_string() == e)
                        {
                            this.show_error(None);
                        }
                    }
                    Err(e) => {
                        this.show_error(Some(&e));
                        ivars.git_error.replace(Some(e));
                    }
                }
                this.apply_badges();
                this.apply_footer();
                this.show_selected_view();
                if let Some(history) = &*ivars.history.borrow() {
                    history.reread(false);
                }
                if ivars.git_again.replace(false) {
                    this.read_git();
                }
            },
        );
    }

    fn watch(&self, git_dir: Option<PathBuf>) {
        let ivars = self.ivars();
        let weak = Weak::new(self);
        ivars.watcher.take();
        *ivars.watcher.borrow_mut() =
            Watcher::start(&ivars.project.path, git_dir.as_deref(), move || {
                if let Some(this) = weak.load() {
                    this.files_changed();
                }
            });
        let watching = ivars.watcher.borrow().is_some();
        ivars.watched_git_dir.replace(watching.then_some(git_dir));
    }

    fn open_file(&self, path: &str, view: View, status: Option<git::Status>) {
        let ivars = self.ivars();
        let git_dir = match &*ivars.repo.borrow() {
            Some(Some(repo)) => Some(repo.git_dir.clone()),
            _ => None,
        };
        open_file(self.mtm(), &ivars.project.path, path, view, git_dir, status);
    }

    fn files_changed(&self) {
        let ivars = self.ivars();
        if let Some(timer) = ivars.quiet.take() {
            timer.invalidate();
        }
        let start = ivars.burst_start.get().unwrap_or_else(Instant::now);
        ivars.burst_start.set(Some(start));
        if start.elapsed().as_secs_f64() >= BURST_MAX {
            ivars.burst_start.take();
            self.files_settled();
            return;
        }
        let timer = unsafe {
            NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                QUIET,
                self,
                sel!(filesQuiet:),
                None,
                false,
            )
        };
        ivars.quiet.replace(Some(timer));
    }

    fn files_settled(&self) {
        let ivars = self.ivars();
        let git_dir = ivars.watched_git_dir.borrow().clone().flatten();
        file_windows_changed(&ivars.project.path, git_dir);
        let not_repo = matches!(*ivars.repo.borrow(), Some(None));
        if not_repo && !ivars.project.path.join(".git").exists() {
            return;
        }
        if ivars.window.isKeyWindow() {
            self.read_git();
        } else {
            ivars.stale.set(true);
        }
    }

    fn apply_badges(&self) {
        let ivars = self.ivars();
        let changes = match &*ivars.repo.borrow() {
            Some(Some(repo)) => repo.changes.len(),
            _ => 0,
        };
        let tasks = ivars.tasks.borrow();
        let counts = tree::badges(
            changes,
            ivars.sessions.borrow().as_ref(),
            tasks.as_deref().unwrap_or_default(),
        );
        let above_zero = |n: usize| (n > 0).then_some(n);
        let sidebar = [
            (CHANGES, above_zero(counts.changes)),
            (SESSIONS, above_zero(counts.sessions)),
            (TASKS, above_zero(counts.tasks)),
        ];
        let rail = [
            (CHANGES, above_zero(counts.changes)),
            (SESSIONS, above_zero(counts.sessions)),
            (TASKS, above_zero(counts.tasks_not_started)),
        ];
        for (i, count) in sidebar {
            if let Some(badge) = &ivars.nav[i].badge {
                badge.set(count);
            }
        }
        for (i, count) in rail {
            if let Some(badge) = &ivars.rail_views[i].badge {
                badge.set(count);
            }
        }
        let tip = format!("Sessions ({})", counts.sessions);
        ivars.rail_views[SESSIONS]
            .button
            .setToolTip(Some(&NSString::from_str(&tip)));
        self.apply_port_badges();
    }

    fn apply_port_badges(&self) {
        let ivars = self.ivars();
        let body = ports_body(ivars.ports.borrow().as_ref(), &ivars.project.path);
        let counts = port_counts(&body).filter(|&(_, total)| total > 0);
        let any = counts.is_some_and(|(listening, _)| listening > 0);
        if let Some(badge) = &ivars.nav[PORTS].badge {
            let (color, fill) = if any {
                (Rgba::from(GREEN), hex(Rgba(GREEN, 0.22)))
            } else {
                (DIM, hex(BUTTON_FILL))
            };
            badge.set_colors(color, fill);
            badge.set_text(counts.map(|(l, t)| format!("{l}/{t}")).as_deref());
        }
        if let Some(badge) = &ivars.rail_views[PORTS].badge {
            let (color, fill) = if any {
                (WHITE, hex(GREEN))
            } else {
                (INK, hex(BADGE_GRAY))
            };
            badge.set_colors(color, fill);
            badge.set(counts.map(|(listening, _)| listening));
        }
        let tip = match counts {
            Some((listening, total)) => format!("Ports: {listening} of {total} listening"),
            None => "Ports".to_string(),
        };
        ivars.rail_views[PORTS]
            .button
            .setToolTip(Some(&NSString::from_str(&tip)));
    }

    fn apply_footer(&self) {
        let ivars = self.ivars();
        let footer = &ivars.footer;
        let repo = ivars.repo.borrow();
        let branch = match &*repo {
            Some(Some(repo)) => Some(&repo.branch),
            _ => None,
        };
        let label = branch.and_then(|b| b.name.as_ref().or(b.head.as_ref()));
        let label = label.map_or(String::new(), |name| format!("⎇ {name}"));
        footer.branch.setStringValue(&NSString::from_str(&label));
        footer.branch.setHidden(branch.is_none());
        let syncing = ivars.syncing.get();
        let tracking = branch.is_some_and(|b| b.name.is_some() && b.upstream.is_some());
        if let Some(branch) = branch {
            let [pull, push, fetch] = branch.tips();
            footer.sync[0].set_count(branch.behind, &pull);
            footer.sync[1].set_count(branch.ahead, &push);
            footer.sync[2].set_count(0, &fetch);
        }
        for (i, button) in footer.sync.iter().enumerate() {
            button.setHidden(branch.is_none());
            button.set_enabled(!syncing && (i == 2 || tracking));
        }
        if syncing {
            unsafe { footer.spinner.startAnimation(None) };
        } else {
            unsafe { footer.spinner.stopAnimation(None) };
        }
        let tasks = ivars.tasks.borrow();
        let running = claude_running(
            ivars.sessions.borrow().as_ref(),
            tasks.as_deref().unwrap_or_default(),
        );
        footer
            .claude_dot
            .set_fill(if running { GREEN.into() } else { DIM });
        let word = if running {
            "claude running"
        } else {
            "claude not running"
        };
        footer.claude.setStringValue(&NSString::from_str(word));
    }

    // The only place Lookout talks to a remote, and only after a click.
    fn sync(&self, what: history::Sync) {
        let ivars = self.ivars();
        if ivars.syncing.replace(true) {
            return;
        }
        self.show_error(None);
        self.apply_footer();
        let path = ivars.project.path.clone();
        in_background(
            self,
            self.mtm(),
            move || history::sync(&path, what),
            |this, result: Result<(), String>| {
                let ivars = this.ivars();
                ivars.syncing.set(false);
                if let Err(e) = result {
                    this.show_error(Some(&e));
                }
                this.apply_footer();
                this.read_git();
                if let Some(history) = &*ivars.history.borrow() {
                    history.reread(true);
                }
            },
        );
    }

    fn run_action(&self, doing: &'static str, work: impl FnOnce() -> Output + Send + 'static) {
        let ivars = self.ivars();
        if ivars.doing.get().is_some() {
            return;
        }
        ivars.doing.set(Some(doing));
        super::action_started();
        self.show_error(None);
        self.apply_state();
        in_background(self, self.mtm(), work, |this, out: Output| {
            super::action_finished();
            this.ivars().doing.set(None);
            if !out.ok {
                let text = if out.stderr.trim().is_empty() {
                    &out.stdout
                } else {
                    &out.stderr
                };
                this.show_error(Some(&last_lines(text, 5)));
            }
            this.refresh(true);
        });
    }

    fn apply_state(&self) {
        let ivars = self.ivars();
        let state = ivars.state.borrow();
        let doing = ivars.doing.get();
        let (color, line) = match (doing, state.as_ref()) {
            (Some(doing), _) => (Rgba::from(AMBER), doing.to_string()),
            (None, Some(s @ State::Running { .. })) => (GREEN.into(), s.line()),
            (None, Some(s)) => (RED.into(), s.line()),
            (None, None) => (DIM, "reading…".to_string()),
        };
        ivars.dot.set_fill(color);
        ivars.rail_dot.set_fill(color);
        let up = matches!(state.as_ref(), Some(State::Running { .. }));
        let tip = if up {
            "Container running · open sidebar"
        } else {
            "Container stopped · open sidebar"
        };
        ivars
            .rail_container
            .setToolTip(Some(&NSString::from_str(tip)));
        ivars.line.setStringValue(&NSString::from_str(&line));
        let idle = doing.is_none();
        if let Some(state) = state.as_ref() {
            let toggle = state.toggle();
            ivars.toggle.set_symbol(toggle.symbol(), toggle.tip());
        }
        ivars.toggle.set_enabled(idle && state.is_some());
        ivars
            .rebuild
            .set_enabled(idle && state.as_ref().is_some_and(State::can_rebuild));
    }

    fn show_error(&self, text: Option<&str>) {
        let ivars = self.ivars();
        ivars
            .error_label
            .setStringValue(&NSString::from_str(text.unwrap_or("")));
        ivars.error_strip.setHidden(text.is_none());
        swap(&ivars.error_shown, &ivars.error_hidden, text.is_some());
    }

    pub fn terminals_changed(&self) {
        self.show_selected_view();
        self.refresh(true);
    }

    fn row(&self, sender: Option<&NSControl>) -> Option<Row> {
        let index = usize::try_from(sender?.tag()).ok()?;
        self.ivars().rows.borrow().get(index).cloned()
    }

    fn open_session(&self, name: &str) {
        let ivars = self.ivars();
        // Opening can show a modal alert, during which a refresh replaces the tasks.
        let (attach, shown, claude) = {
            let tasks = ivars.tasks.borrow();
            let tasks = tasks.as_deref().unwrap_or_default();
            (
                sessions::attach_cmd(&ivars.project.path, name, open_command(name, tasks)),
                shown_command(name, tasks).to_string(),
                is_claude(name, tasks),
            )
        };
        match attach {
            Ok(attach) => open_terminal(self.mtm(), &ivars.project, name, &shown, claude, attach),
            Err(e) => self.show_error(Some(&e)),
        }
    }

    fn run_session_cmd(&self, cmd: Result<Cmd, String>, failed: &'static str) {
        let cmd = match cmd {
            Ok(cmd) => cmd,
            Err(e) => return self.show_error(Some(&e)),
        };
        self.show_error(None);
        in_background(
            self,
            self.mtm(),
            move || (cmd.run(), failed),
            |this, (out, failed): (Output, &'static str)| {
                if !out.ok {
                    let text = match out.stderr.trim() {
                        "" => failed.to_string(),
                        _ => last_lines(&out.stderr, 5),
                    };
                    this.show_error(Some(&text));
                }
                this.refresh(true);
            },
        );
    }

    fn show_selected_view(&self) {
        let ivars = self.ivars();
        let index = ivars.selected.get();
        let (name, _) = VIEWS[index];
        let running = matches!(*ivars.state.borrow(), Some(State::Running { .. }));
        let sessions = ivars.sessions.borrow();
        let tasks = ivars.tasks.borrow();
        let path = &ivars.project.path;
        let new_terminal =
            name == "Sessions" && running && matches!(&*sessions, Some(Sessions::List(_)));
        if ivars.rail_new.isHidden() == new_terminal {
            ivars.rail_new.setHidden(!new_terminal);
            swap(&ivars.rail_new_shown, &ivars.rail_new_hidden, new_terminal);
        }
        if index == FILES || index == CHANGES {
            return self.show_files(index == CHANGES);
        }
        if index == HISTORY {
            return self.show_history();
        }
        let button = match name {
            "Sessions" if new_terminal => Some(("+ New terminal", sel!(newTerminal:))),
            "Tasks" if path.join(TASKS_FILE).is_file() => {
                Some(("Edit tasks.toml", sel!(editTasks:)))
            }
            _ => None,
        };
        let body = match name {
            "Sessions" => sessions_body(
                running,
                sessions.as_ref(),
                tasks.as_deref().unwrap_or_default(),
                |name| terminal_open(path, name),
            ),
            "Tasks" => tasks_body(running, sessions.as_ref(), &tasks),
            _ => ports_body(ivars.ports.borrow().as_ref(), path),
        };
        self.show_list(name, button, body);
    }

    fn show_list(&self, name: &'static str, button: Option<Button>, body: Body) {
        let ivars = self.ivars();
        let shown = (name, button, body);
        // Rebuilding an unchanged list would reset its scroll position on every refresh.
        if ivars.shown.borrow().as_ref() == Some(&shown) {
            return;
        }
        let (name, button, body) = shown.clone();
        ivars.shown.replace(Some(shown));
        ivars.file_list.take();
        ivars.history.take();
        let note = match (name, &body) {
            ("Tasks", Body::Rows(_)) => Some(TASKS_NOTE),
            ("Ports", Body::Ports(_)) => Some(PORTS_NOTE),
            _ => None,
        };
        let list = list_view::build(self.mtm(), name, button, &body, note, self);
        self.replace_list(list);
        *ivars.rows.borrow_mut() = match body {
            Body::Rows(rows) => rows,
            Body::Ports(_) | Body::Empty(..) => Vec::new(),
        };
    }

    fn show_files(&self, flat: bool) {
        let ivars = self.ivars();
        let name = if flat { "Changes" } else { "Files" };
        let git_error = ivars.git_error.borrow();
        let rows = match &*ivars.repo.borrow() {
            None if git_error.is_some() => Err(("Could not read git", "The error is shown above.")),
            None => Err(("Loading…", "")),
            Some(None) => Err((
                "Not a git repository",
                "Lookout shows changes for folders under git.",
            )),
            Some(Some(repo)) => {
                let rows = if flat {
                    change_rows(&repo.changes, file_list::theme())
                } else {
                    let read_dir = |path: &str| list_dir(&ivars.project.path.join(path));
                    tree_rows(
                        repo,
                        &ivars.expanded.borrow(),
                        file_list::theme(),
                        &read_dir,
                    )
                };
                match (rows.is_empty(), flat) {
                    (false, _) => Ok(rows),
                    (true, true) => Err(("No changes", "Working tree matches HEAD.")),
                    (true, false) => Err(("No files", "")),
                }
            }
        };
        let rows = match rows {
            Ok(rows) => rows,
            Err((title, detail)) => return self.show_empty(name, title, detail),
        };
        let selected = ivars.selected_path.borrow().clone();
        if let Some(list) = &*ivars.file_list.borrow()
            && list.flat() == flat
        {
            return list.set(rows, selected);
        }
        ivars.shown.replace(None);
        ivars.rows.borrow_mut().clear();
        ivars.history.take();
        let (view, list) = file_list::build(
            self.mtm(),
            name,
            &ivars.project.path,
            flat,
            rows,
            selected,
            self,
        );
        self.replace_list(view);
        ivars.file_list.replace(Some(list));
    }

    fn show_history(&self) {
        let ivars = self.ivars();
        let repo = ivars.repo.borrow();
        let repo = match &*repo {
            Some(Some(repo)) => repo,
            None if ivars.git_error.borrow().is_some() => {
                return self.show_empty(
                    "History",
                    "Could not read git",
                    "The error is shown above.",
                );
            }
            None => return self.show_empty("History", "Loading…", ""),
            Some(None) => {
                return self.show_empty(
                    "History",
                    "Not a git repository",
                    "Lookout shows history for folders under git.",
                );
            }
        };
        if let Some(history) = &*ivars.history.borrow() {
            return history.set_changes(repo.changes.clone());
        }
        ivars.shown.replace(None);
        ivars.rows.borrow_mut().clear();
        ivars.file_list.take();
        let (view, history) = history_view::build(
            self.mtm(),
            &ivars.project.path,
            repo.git_dir.clone(),
            repo.changes.clone(),
            self,
        );
        self.replace_list(view);
        ivars.history.replace(Some(history));
    }

    fn show_empty(&self, name: &'static str, title: &str, detail: &str) {
        self.show_list(
            name,
            None,
            Body::Empty(title.to_string(), detail.to_string()),
        );
    }

    fn replace_list(&self, list: Retained<NSView>) {
        let ivars = self.ivars();
        if let Some(old) = ivars.list.take() {
            old.removeFromSuperview();
        }
        add(&ivars.detail_box, &list);
        fill(&list, &ivars.detail_box);
        *ivars.list.borrow_mut() = Some(list);
    }
}

fn port_url(port: isize) -> String {
    format!("http://localhost:{port}")
}

fn swap(on: &NSLayoutConstraint, off: &NSLayoutConstraint, first: bool) {
    let (on, off) = if first { (on, off) } else { (off, on) };
    off.setActive(false);
    on.setActive(true);
}

fn list_dir(dir: &std::path::Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => format!("{name}/"),
                _ => name,
            }
        })
        .collect()
}
