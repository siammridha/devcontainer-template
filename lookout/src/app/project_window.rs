use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::fs::OpenOptions;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use block2::RcBlock;
use dispatch2::MainThreadBound;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityRadioButtonRole, NSAlert, NSAlertFirstButtonReturn,
    NSBackingStoreType, NSButton, NSControl, NSControlSize, NSControlStateValueOn, NSEvent,
    NSEventModifierFlags, NSFloatingWindowLevel, NSFont, NSFontWeightBold, NSFontWeightSemibold,
    NSGlassEffectView, NSImageScaling, NSImageView, NSLayoutYAxisAnchor, NSMenu, NSMenuItem,
    NSModalResponse, NSModalResponseOK, NSNormalWindowLevel, NSOpenPanel, NSPasteboard,
    NSPasteboardTypeString, NSProgressIndicator, NSProgressIndicatorStyle, NSScreen,
    NSSharingServicePicker, NSTableView, NSTextField, NSTitlebarSeparatorStyle, NSView, NSWindow,
    NSWindowDelegate, NSWindowStyleMask, NSWindowTitleVisibility, NSWorkspace,
    NSWorkspaceOpenConfiguration,
};
use objc2_foundation::{
    NSArray, NSNotification, NSNumber, NSPoint, NSRect, NSSize, NSString, NSTimer, NSURL,
    NSUndoManager,
};
use objc2_uniform_type_identifiers::UTType;

use lookout::arrange::{self, Frame};
use lookout::config;
use lookout::container::{
    Cmd, Follow, Output, State, Toggle, add_stopped_ports, kiri_status_cmd, kiri_stopped,
    last_lines, listening_cmd, own_container, owner, parse_containers, parse_listening,
    parse_state, port_free, start_kiri_cmd, start_stopped, state_cmd, stop_cmd, up,
};
use lookout::file_nav::{self, Key};
use lookout::file_ops::{self, Done, Step, Transfer, Verb};
use lookout::git::{self, Repo};
use lookout::history;
use lookout::host;
use lookout::lists::{
    Body, Ports, Row, State as RowState, is_claude, open_command, port_counts, ports_body,
    shown_command, terminal_body,
};
use lookout::menus::{self, ChangeCtx, Ctx, Item as MenuItem, Place};
use lookout::ports::{self, Forwards, Listener, Refused};
use lookout::projects::Project;
use lookout::refresh::Throttle;
use lookout::sessions::{self, Listing, Session, Sessions, keep_order, next_shell_name};
use lookout::tasks::{self, Task};
use lookout::toolbar::Item;
use lookout::tree::{self, FileRow, Kind as TreeKind, change_rows, tree_rows};

use super::disk::MacDisk;
use super::file_actions::{self, UndoStep};
use super::file_list::{self, DropFolder, FileList};
use super::file_window::View;
use super::history_view::{self, HistoryView};
use super::list_view::Button;
use lookout::toast::commits;

use super::style::{
    ACC, AMBER, BADGE_DARK, BADGE_GRAY, BADGE_GREEN_INK, Badge, DIM, FlatButton, GRAY, GREEN, INK,
    Icon, Kind, Panel, RED, StatusDot, WIN, add, at_most, eq, fill, fill_width, glass, height_of,
    hex, icon_image, line, panel, pressed_row, shrinks, size, slide, status_dot, symbol_view, text,
};
use super::toast::{Log, Toaster, Tone};
use super::toolbar::{Bar, Look, TaskLook, TaskStatus};
use super::watch::Watcher;
use super::{
    file_windows_changed, in_background, list_view, open_file, open_terminal, terminal_open,
};

// Must stay longer than the watcher's latency, or one burst still runs git twice.
const QUIET: f64 = 0.5;
// Files that never stop changing, such as a log, would otherwise hold git status back forever.
const BURST_MAX: f64 = 2.0;
// Error toasts show at most this many lines of a command's output.
const ERROR_LINES: usize = 5;
const TASKS_FILE: &str = ".devcontainer/tasks.toml";
const TERMINAL_NOTE: &str = "Tasks and terminals keep running in the background. Open one to see it in a terminal window. Closing the window keeps it running.";
const PORTS_NOTE: &str = "When another open project already uses the same port, Lookout maps this one to the next free port on your Mac.";

const MAC_APP_TYPES: [&str; 3] = [
    "public.image",
    "public.audiovisual-content",
    "com.adobe.pdf",
];

const ROUTED: [MenuItem; 25] = [
    MenuItem::Open,
    MenuItem::OpenWith,
    MenuItem::OpenPreview,
    MenuItem::ShowInFinder,
    MenuItem::OpenInTerminal,
    MenuItem::Rename,
    MenuItem::Duplicate,
    MenuItem::MoveToTrash,
    MenuItem::Cut,
    MenuItem::Copy,
    MenuItem::Paste,
    MenuItem::CopyPath,
    MenuItem::CopyRelativePath,
    MenuItem::Share,
    MenuItem::NewFile,
    MenuItem::NewFolder,
    MenuItem::NewFolderWithSelection,
    MenuItem::ShowHiddenFiles,
    MenuItem::OpenChanges,
    MenuItem::OpenFile,
    MenuItem::OpenFileHead,
    MenuItem::Stage,
    MenuItem::Unstage,
    MenuItem::Discard,
    MenuItem::AddToGitignore,
];

const VIEWS: [(&str, &str, &str); 4] = [
    ("Files", "folder", "rail.files"),
    ("Changes", "arrow.triangle.branch", "rail.changes"),
    ("Terminal", "terminal.fill", "rail.terminal"),
    ("Ports", "globe", "rail.ports"),
];
const FILES: usize = 0;
const CHANGES: usize = 1;
const TERMINAL: usize = 2;
const PORTS: usize = 3;
pub const WIDTH: f64 = 500.0;
const RAIL_BUTTON: f64 = 45.0;
const RAIL_ICON: f64 = 25.0;
const RAIL_GAP: f64 = 8.0;
// Keep the order: `syncAction:` reads a button's index as Pull, Push.
const SYNC_BUTTONS: [(&str, &str, &str); 2] = [
    ("arrow.down", "0", "footer.pull"),
    ("arrow.up", "0", "footer.push"),
];

struct Footer {
    branch_icon: Retained<NSImageView>,
    branch: Retained<NSTextField>,
    sync: [Retained<FlatButton>; 2],
    spinner: Retained<NSProgressIndicator>,
}

struct RailItem {
    button: Retained<NSButton>,
    badge: Option<Badge>,
}

pub struct Ivars {
    pub(super) project: Project,
    window: Retained<NSWindow>,
    bar: Retained<Bar>,
    floating: Cell<bool>,
    status: Retained<StatusDot>,
    toaster: Retained<Toaster>,
    rail_mark: Retained<NSGlassEffectView>,
    rail_views: Vec<RailItem>,
    selected: Cell<usize>,
    detail_box: Retained<Panel>,
    footer: Footer,
    syncing: Cell<bool>,
    list: RefCell<Option<Retained<NSView>>>,
    rows: RefCell<Vec<Row>>,
    shown: RefCell<Option<(&'static str, Option<Button>, Body)>>,
    sessions: RefCell<Option<Sessions>>,
    /// Reports session changes while a window of this project is in front.
    session_watch: RefCell<Option<Follow>>,
    // A watch that was turned off can still report; its number no longer matches then.
    session_watch_number: Cell<u32>,
    /// Set when the watch ended by itself, so refreshes don't start it again and again.
    session_watch_ended: Cell<bool>,
    /// The watch reported during a state read, so that read's session list is older.
    sessions_newer: Cell<bool>,
    tasks: RefCell<Result<Vec<Task>, String>>,
    ports: RefCell<Option<Ports>>,
    /// The ports open on the Mac for servers in the container.
    forwards: RefCell<Forwards>,
    /// Reports the servers in the container while it runs and this window is open.
    port_watch: RefCell<Option<Follow>>,
    /// The container the port watch is for, set before the watch has started.
    port_watch_container: RefCell<Option<String>>,
    port_watch_number: Cell<u32>,
    state: RefCell<Option<State>>,
    doing: Cell<Option<&'static str>>,
    reading: Cell<bool>,
    reread: Cell<bool>,
    throttle: RefCell<Throttle>,
    pub(super) file_list: RefCell<Option<Retained<FileList>>>,
    history: RefCell<Option<Retained<HistoryView>>>,
    repo: RefCell<Option<Option<Repo>>>,
    pub(super) expanded: RefCell<HashSet<String>>,
    pub(super) sprung: RefCell<Vec<String>>,
    /// The selection when the selection box started, while it is held.
    pub(super) box_base: RefCell<Option<Vec<String>>>,
    /// The row last clicked, which New File and New Folder go next to.
    pub(super) selected_path: RefCell<Option<String>>,
    pub(super) selection: RefCell<Vec<String>>,
    /// Where a Shift-click range starts: the last row clicked without Shift.
    pub(super) anchor: RefCell<Option<String>>,
    /// Empty folders made here, which git does not list.
    pub(super) new_folders: RefCell<Vec<String>>,
    prune_selection: Cell<bool>,
    /// A just-made item whose name field opens once its row is shown.
    pub(super) to_rename: RefCell<Option<String>>,
    /// The letters typed to select a row, and when the last one came.
    pub(super) typed: RefCell<(String, Option<Instant>)>,
    /// Sessions whose window closed; the next session list tells detached from ended.
    closed_sessions: RefCell<Vec<String>>,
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
    pub(super) undo: Retained<NSUndoManager>,
    pub(super) transfer: RefCell<Option<Transfer>>,
    pub(super) drop_folder: RefCell<Option<DropFolder>>,
    /// The items the next Paste moves instead of copying.
    pub(super) cut: RefCell<Vec<PathBuf>>,
    /// The paths the open right-click menu acts on, and the kind of menu it is.
    menu_targets: RefCell<Vec<String>>,
    menu_place: Cell<Place>,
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
            self.apply_toolbar();
            super::front_window_changed(&self.ivars().project.path);
        }

        #[unsafe(method(windowDidResignKey:))]
        fn window_did_resign_key(&self, _note: &NSNotification) {
            self.apply_toolbar();
            super::front_window_changed(&self.ivars().project.path);
        }

        #[unsafe(method(windowWillBeginSheet:))]
        fn window_will_begin_sheet(&self, _note: &NSNotification) {
            self.ivars().bar.sheet_began();
        }

        #[unsafe(method(windowDidEndSheet:))]
        fn window_did_end_sheet(&self, _note: &NSNotification) {
            self.ivars().bar.sheet_ended();
        }

        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _note: &NSNotification) {
            let ivars = self.ivars();
            ivars.window.setDelegate(None);
            ivars.closed.set(true);
            unsafe { ivars.undo.removeAllActionsWithTarget(self) };
            ivars.watcher.take();
            ivars.session_watch.take();
            self.close_ports();
            // A scheduled timer keeps its target alive until it fires.
            if let Some(timer) = ivars.quiet.take() {
                timer.invalidate();
            }
            super::project_window_closed(&ivars.project.path);
        }

        #[unsafe(method_id(windowWillReturnUndoManager:))]
        fn window_will_return_undo_manager(
            &self,
            _window: &NSWindow,
        ) -> Option<Retained<NSUndoManager>> {
            Some(self.ivars().undo.clone())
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

        #[unsafe(method(copyURL:))]
        fn copy_url(&self, sender: Option<&NSControl>) {
            let Some(url) = sender.map(|s| port_url(s.tag())) else {
                return;
            };
            if copy_string(&url) {
                self.toast(Tone::Ok, "Copied", &url);
            } else {
                self.toast(Tone::Error, "Couldn't copy", &format!("The URL is {url}"));
            }
        }

        #[unsafe(method(openURL:))]
        fn open_url(&self, sender: Option<&NSControl>) {
            let Some(host) = sender.map(|s| s.tag()) else { return };
            let listening = match self.ports_body() {
                Body::Ports(rows) => rows.iter().any(|r| r.host as isize == host && r.listening),
                _ => false,
            };
            if !listening {
                return self.toast(
                    Tone::Error,
                    &format!("Nothing is listening on :{host}"),
                    "Start the task that serves it.",
                );
            }
            if let Some(url) = NSURL::URLWithString(&NSString::from_str(&port_url(host))) {
                NSWorkspace::sharedWorkspace().openURL(&url);
            }
        }

        #[unsafe(method(newTerminal:))]
        fn new_terminal_action(&self, _sender: Option<&AnyObject>) {
            self.new_terminal();
        }

        #[unsafe(method(openRow:))]
        fn open_row(&self, sender: Option<&NSControl>) {
            let Some(row) = self.row(sender) else { return };
            self.reattach(&row.name);
        }

        #[unsafe(method(startRow:))]
        fn start_row(&self, sender: Option<&NSControl>) {
            let Some(row) = self.row(sender) else { return };
            let path = &self.ivars().project.path;
            if row.host {
                return self.open_in_terminal(&row.name, &row.cmd);
            }
            let cmd = if row.state == RowState::Exited {
                sessions::restart_cmd(path, &row.name, &row.cmd)
            } else {
                sessions::start_cmd(path, &row.name, &row.cmd)
            };
            self.run_session_cmd(cmd, &row.name, Some(row.name.clone()));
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

        #[unsafe(method(clickCommitFile:))]
        fn click_commit_file(&self, sender: Option<&NSTableView>) {
            let file = sender.and_then(|table| {
                self.ivars().history.borrow().as_ref()?.file_at(pressed_row(table))
            });
            if let Some((path, view, status)) = file {
                self.open_file(&path, view, status);
            }
        }

        #[unsafe(method(clickFile:))]
        fn click_file(&self, sender: Option<&NSTableView>) {
            let ivars = self.ivars();
            let row = sender.and_then(|table| {
                ivars.file_list.borrow().as_ref()?.row(pressed_row(table))
            });
            let Some(row) = row else {
                if sender.is_some_and(|table| table.clickedRow() == -1) {
                    self.select_one(None);
                    self.show_selected_view();
                    self.quick_look_follow();
                }
                return;
            };
            let flags = NSEvent::modifierFlags_class();
            let how = if flags.contains(NSEventModifierFlags::Command) {
                tree::Pick::Toggle
            } else if flags.contains(NSEventModifierFlags::Shift) {
                tree::Pick::Range
            } else {
                tree::Pick::Only
            };
            if how != tree::Pick::Only {
                let order = ivars.file_list.borrow().as_ref().map(|list| list.paths());
                let picked = tree::pick(
                    &order.unwrap_or_default(),
                    &ivars.selection.borrow(),
                    ivars.anchor.borrow().as_deref(),
                    &row.path,
                    how,
                );
                ivars.selection.replace(picked);
                if how == tree::Pick::Toggle || ivars.anchor.borrow().is_none() {
                    ivars.anchor.replace(Some(row.path.clone()));
                }
                ivars.selected_path.replace(Some(row.path));
                self.show_selected_view();
                return self.quick_look_follow();
            }
            self.open_file_row(&row);
            self.select_one(Some(row.path));
            self.show_selected_view();
            self.quick_look_follow();
        }

        #[unsafe(method(newFile:))]
        fn new_file(&self, _sender: Option<&AnyObject>) {
            self.new_item(false, None);
        }

        #[unsafe(method(newFolder:))]
        fn new_folder(&self, _sender: Option<&AnyObject>) {
            self.new_item(true, None);
        }

        #[unsafe(method(collapseFolders:))]
        fn collapse_folders(&self, _sender: Option<&AnyObject>) {
            self.ivars().expanded.borrow_mut().clear();
            self.show_selected_view();
        }

        #[unsafe(method(fileRenamed:))]
        fn file_renamed(&self, list: &FileList) {
            if let Some(renamed) = list.take_renamed() {
                self.rename_item(renamed);
            }
        }

        #[unsafe(method(filesKey:))]
        fn files_key_pressed(&self, list: &FileList) {
            if let Some(key) = list.take_key() {
                self.files_key(key);
            }
        }

        #[unsafe(method(filesDragBegan:))]
        fn files_drag_began(&self, list: &FileList) {
            self.drag_began(list.dragged());
        }

        #[unsafe(method(filesDraggedToTrash:))]
        fn files_dragged_to_trash(&self, list: &FileList) {
            self.dragged_to_trash(list.take_dragged());
        }

        // Trashing has already read git.
        #[unsafe(method(filesDragEnded:))]
        fn files_drag_ended(&self, list: &FileList) {
            if !list.take_ended_in_trash() {
                self.drag_ended();
            }
        }

        #[unsafe(method(filesSpring:))]
        fn files_spring(&self, list: &FileList) {
            if let Some(folder) = list.take_spring() {
                self.spring_open(folder);
            }
        }

        // Sent with nothing stored when the mouse goes up.
        #[unsafe(method(filesBoxed:))]
        fn files_boxed(&self, list: &FileList) {
            match list.take_boxed() {
                Some((paths, toggle)) => self.boxed(paths, toggle),
                None => {
                    self.ivars().box_base.replace(None);
                }
            }
        }

        #[unsafe(method(filesDragFinished:))]
        fn files_drag_finished(&self, _list: &FileList) {
            self.close_sprung(None);
        }

        #[unsafe(method(filesDropped:))]
        fn files_dropped(&self, list: &FileList) {
            if let Some(drop) = list.take_drop() {
                self.dropped(drop);
            }
        }

        #[unsafe(method(undoFileStep:))]
        fn undo_file_step_action(&self, step: &UndoStep) {
            self.undo_file_step(step);
        }

        #[unsafe(method(selectAll:))]
        fn select_all_rows(&self, _sender: Option<&AnyObject>) {
            self.select_all();
        }

        #[unsafe(method(filesEscape:))]
        fn files_escape(&self, _list: &FileList) {
            self.mark_cut(Vec::new());
        }

        #[unsafe(method(cut:))]
        fn cut_rows(&self, _sender: Option<&AnyObject>) {
            let selection = self.ivars().selection.borrow().clone();
            self.cut_files(&selection);
        }

        #[unsafe(method(copy:))]
        fn copy_rows(&self, _sender: Option<&AnyObject>) {
            let selection = self.ivars().selection.borrow().clone();
            self.copy_files(&selection);
        }

        #[unsafe(method(paste:))]
        fn paste_rows(&self, _sender: Option<&AnyObject>) {
            self.paste_files(true, &self.selected_dir());
        }

        #[unsafe(method(moveItemHere:))]
        fn move_item_here(&self, _sender: Option<&AnyObject>) {
            self.paste_files(false, &self.selected_dir());
        }

        #[unsafe(method(duplicate:))]
        fn duplicate_rows(&self, _sender: Option<&AnyObject>) {
            let selection = self.ivars().selection.borrow().clone();
            self.duplicate_files(&selection);
        }

        #[unsafe(method_id(filesMenu:))]
        fn files_menu_for(&self, list: &FileList) -> Retained<NSMenu> {
            self.files_menu(list.take_menu_row())
        }

        #[unsafe(method_id(changesMenu:))]
        fn changes_menu_for(&self, list: &FileList) -> Option<Retained<NSMenu>> {
            list.take_menu_row().map(|row| self.changes_menu(row))
        }

        #[unsafe(method(menuItem:))]
        fn menu_item(&self, sender: &NSMenuItem) {
            self.menu_item_chosen(sender.tag());
        }

        #[unsafe(method(openWith:))]
        fn open_with_action(&self, sender: &NSMenuItem) {
            let app = sender.representedObject().and_then(|o| o.downcast::<NSURL>().ok());
            self.open_with(app);
        }

        #[unsafe(method(trashSelected:))]
        fn trash_selected(&self, _sender: Option<&AnyObject>) {
            if self.can_trash_selection() {
                let selection = self.ivars().selection.borrow().clone();
                self.trash_items(&tree::outermost(&selection));
            }
        }

        // A disabled item lets its key reach the text field or terminal that has focus.
        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            match item.action() {
                Some(action) if action == sel!(trashSelected:) => self.can_trash_selection(),
                Some(action) if action == sel!(selectAll:) => self.files_focused(),
                Some(action)
                    if action == sel!(cut:)
                        || action == sel!(copy:)
                        || action == sel!(duplicate:) =>
                {
                    self.files_focused() && !self.ivars().selection.borrow().is_empty()
                }
                Some(action) if action == sel!(paste:) || action == sel!(moveItemHere:) => {
                    self.files_focused() && file_actions::can_paste_files()
                }
                _ => true,
            }
        }

        #[unsafe(method(syncAction:))]
        fn sync_action(&self, sender: Option<&NSControl>) {
            let what = match sender.map(|s| s.tag()) {
                Some(0) => history::Sync::Pull,
                _ => history::Sync::Push,
            };
            self.sync(what);
        }

        #[unsafe(method(editTasks:))]
        fn edit_tasks(&self, _sender: Option<&AnyObject>) {
            self.open_file(TASKS_FILE, View::File, None);
        }

    }
);

impl ProjectWindow {
    pub fn new(mtm: MainThreadMarker, project: Project) -> Retained<Self> {
        let screen = NSScreen::mainScreen(mtm).map_or(f64::MAX, |s| s.visibleFrame().size.height);
        let frame = NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(WIDTH, 780.0_f64.min(screen - 28.0)),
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
        // Hidden, not removed: accessibility and the Window menu still name the window by it.
        window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
        window.setTitlebarAppearsTransparent(true);
        window.setTitlebarSeparatorStyle(NSTitlebarSeparatorStyle::None);
        let bar = Bar::new(mtm, &project.path.to_string_lossy());
        let tasks = tasks::load(&project.path);
        let pane = panel(mtm, Some(hex(WIN)), 0.0);
        window.setContentView(Some(&pane));
        // The pane runs under the see-through title bar; the guide is where the toolbar ends.
        let guide = window
            .contentLayoutGuide()
            .expect("a titled window has a content guide");
        let below_bar: Retained<NSLayoutYAxisAnchor> = unsafe { msg_send![&*guide, topAnchor] };

        let (rail, rail_content) = glass(mtm, 16.0);
        add(&pane, &rail);
        eq(&rail.leadingAnchor(), &pane.leadingAnchor(), 8.0);
        eq(&rail.topAnchor(), &below_bar, 8.0);
        eq(&pane.bottomAnchor(), &rail.bottomAnchor(), 8.0);
        rail.widthAnchor()
            .constraintEqualToConstant(RAIL_BUTTON + 2.0 * RAIL_GAP)
            .setActive(true);
        let (rail_mark, _) = glass(mtm, 8.0);
        rail_mark.setTranslatesAutoresizingMaskIntoConstraints(true);
        rail_content.addSubview(&rail_mark);
        let rail_views: Vec<RailItem> = VIEWS
            .iter()
            .enumerate()
            .map(|(i, &(title, symbol, id))| {
                let button = unsafe {
                    NSButton::buttonWithImage_target_action(
                        &icon_image(Icon::Symbol(symbol), None, RAIL_ICON),
                        None,
                        Some(sel!(selectView:)),
                        mtm,
                    )
                };
                button.setBordered(false);
                button.setImageScaling(NSImageScaling::ScaleNone);
                button.setTag(i as isize);
                button.setFrame(rail_frame(i));
                let title = NSString::from_str(title);
                button.setToolTip(Some(&title));
                button.setAccessibilityLabel(Some(&title));
                button.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
                button.setAccessibilityRole(Some(unsafe { NSAccessibilityRadioButtonRole }));
                rail_content.addSubview(&button);
                let badge = (i != FILES).then(|| {
                    let font = NSFont::monospacedSystemFontOfSize_weight(10.0, unsafe {
                        NSFontWeightBold
                    });
                    let badge = match i {
                        CHANGES => Badge::new(mtm, font, BADGE_DARK, AMBER, 4.0),
                        _ => Badge::new(mtm, font, INK, BADGE_GRAY, 4.0),
                    };
                    add(&rail_content, &badge.pill);
                    eq(&badge.pill.topAnchor(), &button.topAnchor(), 0.0);
                    eq(&badge.pill.trailingAnchor(), &button.trailingAnchor(), 2.0);
                    badge
                });
                RailItem { button, badge }
            })
            .collect();

        let content = panel(mtm, None, 0.0);
        add(&pane, &content);
        eq(&content.leadingAnchor(), &rail.trailingAnchor(), 8.0);
        eq(&content.trailingAnchor(), &pane.trailingAnchor(), 0.0);
        eq(&content.topAnchor(), &rail.topAnchor(), 0.0);
        eq(&content.bottomAnchor(), &pane.bottomAnchor(), 0.0);

        let head = panel(mtm, None, 0.0);
        add(&content, &head);
        eq(&head.leadingAnchor(), &content.leadingAnchor(), 12.0);
        eq(&content.trailingAnchor(), &head.trailingAnchor(), 12.0);
        eq(&head.topAnchor(), &content.topAnchor(), 0.0);
        let name = text(
            mtm,
            &project.name(),
            NSFont::boldSystemFontOfSize(16.0),
            INK,
        );
        shrinks(&name);
        add(&head, &name);
        eq(&name.leadingAnchor(), &head.leadingAnchor(), 0.0);
        eq(&name.topAnchor(), &head.topAnchor(), 0.0);
        height_of(&name, 20.0);
        at_most(&name.trailingAnchor(), &head.trailingAnchor(), 0.0);
        name.widthAnchor()
            .constraintLessThanOrEqualToConstant(292.0)
            .setActive(true);
        let head_line = line(mtm);
        head.addSubview(&head_line);
        fill_width(&head_line, &head);
        eq(&head_line.topAnchor(), &name.bottomAnchor(), 10.0);
        eq(&head_line.bottomAnchor(), &head.bottomAnchor(), 0.0);
        height_of(&head_line, 1.0);
        // The ring keeps the dot apart from the name's first letter.
        let ring = panel(mtm, Some(hex(WIN)), 6.0);
        add(&head, &ring);
        size(&ring, 12.0, 12.0);
        eq(&ring.leadingAnchor(), &name.leadingAnchor(), -12.0);
        eq(&ring.topAnchor(), &name.topAnchor(), -2.0);
        let status = status_dot(mtm, 8.0, GRAY, "reading", "window.containerStatus");
        add(&ring, &status);
        eq(&status.centerXAnchor(), &ring.centerXAnchor(), 0.0);
        eq(&status.centerYAnchor(), &ring.centerYAnchor(), 0.0);

        let foot = panel(mtm, None, 0.0);
        add(&content, &foot);
        fill_width(&foot, &content);
        eq(&foot.bottomAnchor(), &content.bottomAnchor(), 0.0);
        let foot_line = line(mtm);
        foot.addSubview(&foot_line);
        fill_width(&foot_line, &foot);
        eq(&foot_line.topAnchor(), &foot.topAnchor(), 0.0);
        height_of(&foot_line, 1.0);
        let branch_icon = symbol_view(mtm, "arrow.triangle.branch", DIM, 11.0, 14.0);
        add(&foot, &branch_icon);
        eq(&branch_icon.leadingAnchor(), &foot.leadingAnchor(), 12.0);
        let branch = text(
            mtm,
            "",
            NSFont::systemFontOfSize_weight(11.0, unsafe { NSFontWeightSemibold }),
            INK,
        );
        shrinks(&branch);
        add(&foot, &branch);
        eq(&branch.leadingAnchor(), &branch_icon.trailingAnchor(), 4.0);
        let sync = std::array::from_fn(|i| {
            let (symbol, count, id) = SYNC_BUTTONS[i];
            let button =
                FlatButton::new(mtm, Kind::Sync(symbol), count, sel!(syncAction:), i, None);
            button.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            add(&foot, &button);
            button
        });
        let [pull, push]: &[Retained<FlatButton>; 2] = &sync;
        eq(&pull.topAnchor(), &foot_line.bottomAnchor(), 6.0);
        eq(&foot.bottomAnchor(), &pull.bottomAnchor(), 6.0);
        eq(&pull.leadingAnchor(), &branch.trailingAnchor(), 8.0);
        eq(&push.leadingAnchor(), &pull.trailingAnchor(), 6.0);
        let spinner = NSProgressIndicator::new(mtm);
        spinner.setStyle(NSProgressIndicatorStyle::Spinning);
        spinner.setControlSize(NSControlSize::Small);
        spinner.setDisplayedWhenStopped(false);
        add(&foot, &spinner);
        eq(&spinner.leadingAnchor(), &push.trailingAnchor(), 8.0);
        at_most(&spinner.trailingAnchor(), &foot.trailingAnchor(), -12.0);
        let middle = pull.centerYAnchor();
        let views: [&NSView; 4] = [&branch_icon, &branch, push, &spinner];
        for view in views {
            eq(&view.centerYAnchor(), &middle, 0.0);
        }
        let footer = Footer {
            branch_icon,
            branch,
            sync,
            spinner,
        };

        let detail_box = panel(mtm, None, 0.0);
        add(&content, &detail_box);
        fill_width(&detail_box, &content);
        eq(&detail_box.bottomAnchor(), &foot.topAnchor(), 0.0);
        eq(&detail_box.topAnchor(), &head.bottomAnchor(), 0.0);
        let toaster = Toaster::new(mtm, &content, Some(&foot));

        let this = Self::alloc(mtm).set_ivars(Ivars {
            project,
            window,
            bar,
            floating: Cell::new(false),
            status,
            toaster,
            rail_mark,
            rail_views,
            selected: Cell::new(TERMINAL),
            detail_box,
            footer,
            syncing: Cell::new(false),
            list: RefCell::new(None),
            rows: RefCell::new(Vec::new()),
            shown: RefCell::new(None),
            sessions: RefCell::new(None),
            session_watch: RefCell::new(None),
            session_watch_number: Cell::new(0),
            session_watch_ended: Cell::new(false),
            sessions_newer: Cell::new(false),
            tasks: RefCell::new(tasks),
            ports: RefCell::new(None),
            forwards: RefCell::new(Forwards::default()),
            port_watch: RefCell::new(None),
            port_watch_container: RefCell::new(None),
            port_watch_number: Cell::new(0),
            state: RefCell::new(None),
            doing: Cell::new(None),
            reading: Cell::new(false),
            reread: Cell::new(false),
            throttle: RefCell::new(Throttle::default()),
            file_list: RefCell::new(None),
            history: RefCell::new(None),
            repo: RefCell::new(None),
            expanded: RefCell::new(HashSet::new()),
            sprung: RefCell::new(Vec::new()),
            box_base: RefCell::new(None),
            selected_path: RefCell::new(None),
            selection: RefCell::new(Vec::new()),
            anchor: RefCell::new(None),
            new_folders: RefCell::new(Vec::new()),
            prune_selection: Cell::new(false),
            to_rename: RefCell::new(None),
            typed: RefCell::new((String::new(), None)),
            closed_sessions: RefCell::new(Vec::new()),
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
            undo: NSUndoManager::new(mtm),
            transfer: RefCell::new(None),
            drop_folder: RefCell::new(None),
            cut: RefCell::new(Vec::new()),
            menu_targets: RefCell::new(Vec::new()),
            menu_place: Cell::new(Place::Empty),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        let ivars = this.ivars();
        let controls = ivars
            .rail_views
            .iter()
            .map(|r| -> &NSControl { &r.button })
            .chain(ivars.footer.sync.iter().map(|b| -> &NSControl { b }));
        for control in controls {
            unsafe { control.setTarget(Some(&this)) };
        }
        ivars
            .window
            .setDelegate(Some(ProtocolObject::from_ref(&*this)));
        ivars.bar.set_look(this.look());
        ivars.bar.attach(&this, &ivars.window);
        this.watch(None);
        this.select(TERMINAL);
        this.apply_state();
        this.apply_badges();
        this.apply_footer();
        ivars.window.setContentMinSize(NSSize::new(WIDTH, 360.0));
        ivars.window.setContentMaxSize(NSSize::new(WIDTH, f64::MAX));
        this
    }

    fn select(&self, index: usize) {
        let ivars = self.ivars();
        let animate = ivars.selected.replace(index) != index && !ivars.rail_mark.isHidden();
        for (i, item) in ivars.rail_views.iter().enumerate() {
            let on = i == index;
            item.button
                .setContentTintColor(Some(&hex(if on { ACC.into() } else { DIM })));
            unsafe {
                item.button
                    .setAccessibilityValue(Some(&NSNumber::new_i32(i32::from(on))))
            };
        }
        if animate {
            slide(&ivars.rail_mark, rail_frame(index));
        } else {
            ivars.rail_mark.setFrame(rail_frame(index));
        }
        self.show_selected_view();
        let repo_read = matches!(*ivars.repo.borrow(), Some(Some(_)));
        if index == CHANGES && repo_read && !ivars.counted.get() {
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
        ivars.sessions_newer.set(false);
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
                let was_down = *ivars.state.borrow() == Some(State::KiriDown);
                if state == State::KiriDown && !was_down && !stderr.trim().is_empty() {
                    this.toast(
                        Tone::Error,
                        "Couldn't reach Kiri",
                        &last_lines(&stderr, ERROR_LINES),
                    );
                }
                *ivars.state.borrow_mut() = Some(state);
                let newer = ivars.sessions_newer.take();
                if !(newer && matches!(sessions, Some(Sessions::List(_)))) {
                    *ivars.sessions.borrow_mut() = sessions;
                }
                this.report_closed();
                *ivars.tasks.borrow_mut() = tasks;
                let mut ports = ports;
                if ports.busy.is_none() {
                    ports.busy = ivars.ports.borrow().as_ref().and_then(|p| p.busy.clone());
                }
                *ivars.ports.borrow_mut() = Some(ports);
                this.watch_ports();
                this.apply_state();
                this.apply_badges();
                this.apply_footer();
                this.show_selected_view();
                this.watch_sessions();
            },
        );
    }

    pub fn front_window_changed(&self) {
        let ivars = self.ivars();
        if !super::project_in_front(&ivars.project.path) {
            ivars.session_watch.take();
            return;
        }
        ivars.session_watch_ended.set(false);
        self.refresh(false);
        if ivars.stale.get() {
            self.read_changes();
        }
        self.watch_sessions();
    }

    fn watch_sessions(&self) {
        let ivars = self.ivars();
        if !matches!(*ivars.state.borrow(), Some(State::Running { .. })) {
            ivars.session_watch.take();
            ivars.session_watch_ended.set(false);
            return;
        }
        if ivars.session_watch.borrow().is_some()
            || ivars.session_watch_ended.get()
            || ivars.closed.get()
            || !super::project_in_front(&ivars.project.path)
        {
            return;
        }
        let number = ivars.session_watch_number.get() + 1;
        ivars.session_watch_number.set(number);
        let window = Arc::new(MainThreadBound::new(Weak::from(self), self.mtm()));
        let ended = window.clone();
        let mut listing = Listing::default();
        let on_line = move |line: &str| {
            if let Some(list) = listing.add(line) {
                let window = window.clone();
                super::later(move || {
                    Self::if_watching(&window, number, |this| this.sessions_changed(list));
                });
            }
        };
        let on_end = move || {
            super::later(move || {
                Self::if_watching(&ended, number, |this| {
                    let ivars = this.ivars();
                    ivars.session_watch.take();
                    ivars.session_watch_ended.set(true);
                    // It also ends when the container stops.
                    this.refresh(true);
                });
            });
        };
        // Without a watch the sessions are still read on each refresh.
        let watch = sessions::watch_cmd(&ivars.project.path).follow(on_line, on_end);
        ivars.session_watch.replace(watch.ok());
    }

    fn if_watching(window: &MainThreadBound<Weak<Self>>, number: u32, f: impl FnOnce(&Self)) {
        let mtm = MainThreadMarker::new().expect("the main queue runs on the main thread");
        if let Some(this) = window.get(mtm).load() {
            let ivars = this.ivars();
            if ivars.session_watch.borrow().is_some() && ivars.session_watch_number.get() == number
            {
                f(&this);
            }
        }
    }

    fn sessions_changed(&self, list: Vec<Session>) {
        let ivars = self.ivars();
        ivars.sessions_newer.set(ivars.reading.get());
        let list = match &*ivars.sessions.borrow() {
            Some(Sessions::List(shown)) => keep_order(list, shown),
            _ => list,
        };
        let list = Some(Sessions::List(list));
        if *ivars.sessions.borrow() == list {
            return;
        }
        ivars.sessions.replace(list);
        self.apply_badges();
        self.apply_toolbar();
        self.show_selected_view();
    }

    fn watch_ports(&self) {
        let ivars = self.ivars();
        let id = match &*ivars.state.borrow() {
            Some(State::Running { id }) if !ivars.closed.get() => Some(id.clone()),
            _ => None,
        };
        if *ivars.port_watch_container.borrow() == id {
            return;
        }
        self.close_ports();
        let Some(id) = id else { return };
        ivars.port_watch_container.replace(Some(id.clone()));
        let number = ivars.port_watch_number.get();
        let window = Arc::new(MainThreadBound::new(Weak::from(self), self.mtm()));
        let ended = window.clone();
        let mut listing = ports::Listing::default();
        let on_line = move |line: &str| {
            if let Some(list) = listing.add(line) {
                let window = window.clone();
                super::later(move || {
                    Self::if_watching_ports(&window, number, |this| this.servers_changed(&list));
                });
            }
        };
        let on_end = move || {
            super::later(move || {
                Self::if_watching_ports(&ended, number, |this| {
                    let listed = this.ivars().forwards.borrow().listed();
                    this.close_ports();
                    this.apply_port_badges();
                    this.show_selected_view();
                    // A watch that never worked is not started again at once, or it would loop.
                    if listed {
                        this.refresh(true);
                    }
                });
            });
        };
        in_background(
            self,
            self.mtm(),
            move || {
                let user = ports::parse_user(&ports::user_cmd(&id).run().stdout);
                let watch = ports::watch_cmd(&id, &user).follow(on_line, on_end);
                (number, watch.ok())
            },
            |this, (number, watch)| {
                let ivars = this.ivars();
                if ivars.port_watch_number.get() == number {
                    ivars.port_watch.replace(watch);
                }
            },
        );
    }

    fn if_watching_ports(window: &MainThreadBound<Weak<Self>>, number: u32, f: impl FnOnce(&Self)) {
        let mtm = MainThreadMarker::new().expect("the main queue runs on the main thread");
        if let Some(this) = window.get(mtm).load()
            && this.ivars().port_watch_number.get() == number
        {
            f(&this);
        }
    }

    fn close_ports(&self) {
        let ivars = self.ivars();
        ivars
            .port_watch_number
            .set(ivars.port_watch_number.get() + 1);
        ivars.port_watch_container.take();
        ivars.port_watch.take();
        ivars.forwards.take();
    }

    fn servers_changed(&self, servers: &[Listener]) {
        let ivars = self.ivars();
        let Some(id) = ivars.port_watch_container.borrow().clone() else {
            return;
        };
        let path = &ivars.project.path;
        let refused = {
            let ports = ivars.ports.borrow();
            let containers = ports.as_ref().map_or(&[][..], |p| &p.containers);
            let published = own_container(containers, path).map_or(&[][..], |c| &c.ports);
            let servers: Vec<Listener> = servers
                .iter()
                .filter(|s| published.iter().all(|&(_, inside)| inside != s.port))
                .cloned()
                .collect();
            let tasks = ivars.tasks.borrow();
            let tasks = tasks.as_deref().unwrap_or_default();
            let rows = ivars.forwards.borrow().rows();
            ivars.forwards.borrow_mut().update(
                &servers,
                |name| tasks.iter().any(|t| t.name == name && !t.host),
                |port| {
                    if rows.iter().any(|r| r.host == port) {
                        return ivars.project.name();
                    }
                    super::port_opened_by(path, port)
                        .or_else(|| owner(containers, path, port))
                        .unwrap_or_else(|| "another app".to_string())
                },
                |server| ports::connect_cmd(&id, server),
            )
        };
        self.apply_port_badges();
        self.show_selected_view();
        for task in refused {
            self.stop_refused(task);
        }
    }

    fn stop_refused(&self, refused: Refused) {
        let Refused { task, port, by } = refused;
        let title = format!("Port {port} is already used by {by}");
        let stop = match sessions::stop_cmd(&self.ivars().project.path, &task) {
            Ok(stop) => stop,
            Err(e) => return self.toast(Tone::Error, &title, &e),
        };
        in_background(
            self,
            self.mtm(),
            move || (stop.run(), title, task),
            |this, (out, title, task)| {
                let detail = if out.ok {
                    format!("The task {task} was stopped.")
                } else {
                    let why = last_lines(&out.stderr, ERROR_LINES);
                    format!("Couldn't stop the task {task}. {why}")
                };
                this.toast(Tone::Error, &title, &detail);
                this.refresh(true);
            },
        );
    }

    /// This project's name, if it opened this port on the Mac.
    pub fn name_if_opened(&self, port: u16) -> Option<String> {
        let ivars = self.ivars();
        let rows = ivars.forwards.borrow().rows();
        rows.iter()
            .any(|r| r.host == port)
            .then(|| ivars.project.name())
    }

    fn ports_body(&self) -> Body {
        let ivars = self.ivars();
        let live = ivars.forwards.borrow().rows();
        ports_body(ivars.ports.borrow().as_ref(), live, &ivars.project.path)
    }

    fn read_changes(&self) {
        let ivars = self.ivars();
        ivars.stale.set(false);
        let tasks = tasks::load(&ivars.project.path);
        if *ivars.tasks.borrow() != tasks {
            *ivars.tasks.borrow_mut() = tasks;
            self.apply_toolbar();
            self.show_selected_view();
        }
        let not_repo = matches!(*ivars.repo.borrow(), Some(None));
        if !not_repo || ivars.project.path.join(".git").exists() {
            self.read_git();
        }
    }

    pub(super) fn read_git(&self) {
        let ivars = self.ivars();
        if ivars.git_reading.get() {
            ivars.git_again.set(true);
            return;
        }
        ivars.git_reading.set(true);
        ivars.stale.set(false);
        let path = ivars.project.path.clone();
        let with_counts = ivars.selected.get() == CHANGES;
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
                        ivars.git_error.take();
                    }
                    Err(e) => {
                        if ivars.git_error.borrow().as_ref() != Some(&e) {
                            this.toast(Tone::Error, "Couldn't read the repository", &e);
                        }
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

    pub(super) fn open_file(&self, path: &str, view: View, status: Option<git::Status>) {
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
        if super::project_in_front(&ivars.project.path) {
            self.read_changes();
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
        let counts = tree::badges(changes, ivars.sessions.borrow().as_ref());
        let above_zero = |n: usize| (n > 0).then_some(n);
        for (i, count) in [
            (CHANGES, above_zero(counts.changes)),
            (TERMINAL, above_zero(counts.running)),
        ] {
            set_badge(&ivars.rail_views[i], count);
        }
        self.apply_port_badges();
    }

    fn apply_port_badges(&self) {
        let ivars = self.ivars();
        let counts = port_counts(&self.ports_body()).filter(|&(_, total)| total > 0);
        let item = &ivars.rail_views[PORTS];
        if let Some(badge) = &item.badge {
            if counts.is_some_and(|(listening, _)| listening > 0) {
                badge.set_colors(BADGE_GREEN_INK, hex(GREEN));
            } else {
                badge.set_colors(INK, hex(BADGE_GRAY));
            }
        }
        set_badge(item, counts.map(|(listening, _)| listening));
        let label = match counts {
            Some((listening, total)) => format!("Ports: {listening} of {total} listening"),
            None => "Ports".to_string(),
        };
        let label = NSString::from_str(&label);
        item.button.setToolTip(Some(&label));
        item.button.setAccessibilityLabel(Some(&label));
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
        footer
            .branch
            .setStringValue(&NSString::from_str(label.map_or("", String::as_str)));
        footer.branch.setHidden(branch.is_none());
        footer.branch_icon.setHidden(branch.is_none());
        let syncing = ivars.syncing.get();
        let tracking = tracking(&repo);
        if let Some(branch) = branch {
            let [pull, push] = branch.tips();
            footer.sync[0].set_count(branch.behind, &pull);
            footer.sync[1].set_count(branch.ahead, &push);
        }
        for button in &footer.sync {
            button.setHidden(branch.is_none());
            button.set_enabled(!syncing && tracking);
        }
        if syncing {
            unsafe { footer.spinner.startAnimation(None) };
        } else {
            unsafe { footer.spinner.stopAnimation(None) };
        }
        drop(repo);
        self.apply_toolbar();
    }

    // The only place Lookout talks to a remote, and only after a click.
    fn sync(&self, what: history::Sync) {
        let ivars = self.ivars();
        if ivars.syncing.replace(true) {
            return;
        }
        self.apply_footer();
        let path = ivars.project.path.clone();
        let upstream = ivars
            .repo
            .borrow()
            .as_ref()
            .and_then(|r| r.as_ref())
            .and_then(|r| r.branch.upstream.clone())
            .unwrap_or_else(|| "the remote".to_string());
        in_background(
            self,
            self.mtm(),
            move || (what, history::sync(&path, what), upstream),
            |this, (what, result, upstream): (history::Sync, Result<u32, String>, String)| {
                let ivars = this.ivars();
                ivars.syncing.set(false);
                match (what, result) {
                    (history::Sync::Push, Ok(0)) => this.toast(
                        Tone::Ok,
                        "Everything up to date",
                        &format!("Nothing to push to {upstream}."),
                    ),
                    (history::Sync::Push, Ok(n)) => {
                        this.toast(Tone::Ok, &commits("Pushed", n), &format!("To {upstream}."))
                    }
                    (history::Sync::Pull, Ok(0)) => this.toast(
                        Tone::Ok,
                        "Already up to date",
                        &format!("Nothing to pull from {upstream}."),
                    ),
                    (history::Sync::Pull, Ok(n)) => this.toast(
                        Tone::Ok,
                        &commits("Pulled", n),
                        &format!("From {upstream}."),
                    ),
                    (history::Sync::Push, Err(e)) => this.toast(Tone::Error, "Push failed", &e),
                    (history::Sync::Pull, Err(e)) => this.toast(Tone::Error, "Pull failed", &e),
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
        // An open port would count as taken, and a rebuild would move the project off it.
        self.close_ports();
        self.apply_port_badges();
        self.show_selected_view();
        let key = ivars.toaster.working(action_words(doing).0);
        self.apply_state();
        let work = move || (work(), doing, key);
        in_background(
            self,
            self.mtm(),
            work,
            |this, (out, doing, key): (Output, &'static str, u64)| {
                super::action_finished();
                let (_, done, failed) = action_words(doing);
                let ivars = this.ivars();
                ivars.doing.set(None);
                ivars.session_watch_ended.set(false);
                if out.ok {
                    ivars.toaster.finish(key, Tone::Ok, done, "");
                } else {
                    let text = if out.stderr.trim().is_empty() {
                        &out.stdout
                    } else {
                        &out.stderr
                    };
                    let detail = last_lines(text, ERROR_LINES);
                    if matches!(doing, "starting…" | "restarting…") {
                        let full = if out.stderr.trim().is_empty() {
                            out.stdout
                        } else {
                            format!("{}\n{}", out.stdout, out.stderr)
                        };
                        let log = Log {
                            project: ivars.project.path.clone(),
                            name: ivars.project.name(),
                            text: full,
                        };
                        ivars.toaster.finish_with_log(key, failed, &detail, log);
                    } else {
                        ivars.toaster.finish(key, Tone::Error, failed, &detail);
                    }
                }
                this.refresh(true);
            },
        );
    }

    fn apply_state(&self) {
        let ivars = self.ivars();
        let (color, label) = match (ivars.doing.get(), ivars.state.borrow().as_ref()) {
            (Some(doing), _) => (AMBER, doing.trim_end_matches('…').to_string()),
            (None, Some(State::Running { .. })) => (GREEN, "running".to_string()),
            (None, Some(_)) => (RED, "stopped".to_string()),
            (None, None) => (GRAY, "reading".to_string()),
        };
        ivars.status.set(color, &label);
        self.apply_toolbar();
    }

    fn look(&self) -> Look {
        let ivars = self.ivars();
        let state = ivars.state.borrow();
        let running = matches!(*state, Some(State::Running { .. }));
        let sessions = ivars.sessions.borrow();
        let live: &[Session] = match &*sessions {
            Some(Sessions::List(list)) if running => list,
            _ => &[],
        };
        let tasks = ivars.tasks.borrow();
        let tasks = tasks.as_deref().unwrap_or_default();
        let (files, terminals) = super::shown_windows(&ivars.project.path);
        Look {
            toggle: state.as_ref().map(State::toggle),
            busy: ivars.doing.get().is_some(),
            running,
            can_restart: state.as_ref().is_some_and(State::can_rebuild),
            tasks: tasks
                .iter()
                .map(|t| TaskLook {
                    name: t.name.clone(),
                    symbol: tasks::symbol(&t.icon).to_string(),
                    claude: is_claude(&t.name, tasks),
                    host: t.host,
                    status: match live.iter().find(|s| s.name == t.name && !t.host) {
                        Some(s) if s.exited => TaskStatus::Exited,
                        Some(_) => TaskStatus::Running,
                        None => TaskStatus::Stopped,
                    },
                })
                .collect(),
            sync: !ivars.syncing.get() && tracking(&ivars.repo.borrow()),
            floating: ivars.floating.get(),
            active: ivars.window.isKeyWindow(),
            files: files.len(),
            terminals: terminals.len(),
        }
    }

    fn toggle_container(&self) {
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

    fn new_terminal(&self) {
        let path = &self.ivars().project.path;
        let name = match &*self.ivars().sessions.borrow() {
            Some(Sessions::List(list)) => next_shell_name(list, |n| terminal_open(path, n)),
            _ => return,
        };
        self.open_session(&name);
    }

    fn apply_toolbar(&self) {
        self.ivars().bar.set_look(self.look());
    }

    pub fn press(&self, item: &Item) {
        let ivars = self.ivars();
        match item {
            Item::Container => self.toggle_container(),
            Item::Restart => {
                let path = ivars.project.path.clone();
                self.run_action("restarting…", move || up(&path, true));
            }
            Item::Task(name) => self.press_task(name),
            Item::NewTerminal => self.new_terminal(),
            Item::Refresh => {
                self.refresh(true);
                self.toast(Tone::Ok, &format!("Refreshed {}", ivars.project.name()), "");
            }
            Item::Pull => self.sync(history::Sync::Pull),
            Item::Push => self.sync(history::Sync::Push),
            Item::Float => {
                let on = !ivars.floating.get();
                ivars.floating.set(on);
                ivars.window.setLevel(if on {
                    NSFloatingWindowLevel
                } else {
                    NSNormalWindowLevel
                });
                self.apply_toolbar();
            }
            Item::Arrange => self.arrange(),
        }
    }

    // Each frame is worked out from the windows as they are now and is not kept.
    fn arrange(&self) {
        let window = &self.ivars().window;
        let Some(screen) = window.screen() else {
            return;
        };
        let v = screen.visibleFrame();
        let screen = Frame {
            x: v.origin.x,
            y: v.origin.y,
            w: v.size.width,
            h: v.size.height,
        };
        let (files, terminals) = super::shown_windows(&self.ivars().project.path);
        let layout = arrange::layout(
            screen,
            window.frame().size.width,
            files.len(),
            terminals.len(),
        );
        let rect = |f: &Frame| NSRect::new(NSPoint::new(f.x, f.y), NSSize::new(f.w, f.h));
        window.setFrame_display(rect(&layout.project), true);
        for (w, f) in files
            .iter()
            .zip(&layout.files)
            .chain(terminals.iter().zip(&layout.terminals))
        {
            w.setFrame_display(rect(f), true);
            w.orderFront(None);
        }
        window.makeKeyAndOrderFront(None);
    }

    pub fn windows_changed(&self) {
        self.apply_toolbar();
    }

    // A stopped task starts and then opens; a running one opens or comes forward.
    fn press_task(&self, name: &str) {
        let ivars = self.ivars();
        let host = {
            let tasks = ivars.tasks.borrow();
            let tasks = tasks.as_deref().unwrap_or_default();
            tasks
                .iter()
                .find(|t| t.name == name && t.host)
                .map(|t| t.cmd.clone())
        };
        if let Some(cmd) = host {
            return self.open_in_terminal(name, &cmd);
        }
        let session = match &*ivars.sessions.borrow() {
            Some(Sessions::List(list)) => list.iter().find(|s| s.name == name).cloned(),
            _ => None,
        };
        if session.as_ref().is_some_and(|s| !s.exited) {
            return self.reattach(name);
        }
        let cmd = {
            let tasks = ivars.tasks.borrow();
            let Some(task) = tasks
                .as_deref()
                .unwrap_or_default()
                .iter()
                .find(|t| t.name == name)
            else {
                return;
            };
            let path = &ivars.project.path;
            match session {
                Some(_) => sessions::restart_cmd(path, name, &task.cmd),
                None => sessions::start_cmd(path, name, &task.cmd),
            }
        };
        self.run_session_cmd(cmd, name, Some(name.to_string()));
    }

    pub fn toast(&self, tone: Tone, title: &str, detail: &str) {
        self.ivars().toaster.show(tone, title, detail);
    }

    pub fn is_window(&self, window: &NSWindow) -> bool {
        *self.ivars().window == *window
    }

    pub fn terminals_changed(&self) {
        self.show_selected_view();
        self.refresh(true);
    }

    pub fn terminal_closed(&self, name: &str) {
        self.ivars()
            .closed_sessions
            .borrow_mut()
            .push(name.to_string());
    }

    fn report_closed(&self) {
        let ivars = self.ivars();
        let sessions = ivars.sessions.borrow();
        let Some(Sessions::List(list)) = &*sessions else {
            return;
        };
        for name in ivars.closed_sessions.take() {
            if list.iter().any(|s| s.name == name && !s.exited) {
                self.toast(
                    Tone::Notice,
                    &format!("Detached from {name}"),
                    "Still running in the container.",
                );
            } else {
                self.toast(Tone::Ok, &format!("Killed {name}"), "");
            }
        }
    }

    /// Opens a running session, saying so when its window was not already open.
    fn reattach(&self, name: &str) {
        let ivars = self.ivars();
        let running = matches!(&*ivars.sessions.borrow(), Some(Sessions::List(list))
            if list.iter().any(|s| s.name == name && !s.exited));
        if running && !terminal_open(&ivars.project.path, name) {
            self.toast(Tone::Ok, &format!("Reattached to {name}"), "");
        }
        self.open_session(name);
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
            Err(e) => self.toast(Tone::Error, "Couldn't open the terminal", &e),
        }
    }

    fn open_in_terminal(&self, name: &str, cmd: &str) {
        let open = host::open_cmd(&self.ivars().project.path, cmd);
        let failed = format!("Couldn't start {name}");
        let started = format!("Started {name} in Terminal");
        in_background(
            self,
            self.mtm(),
            move || (open.run(), failed, started),
            |this, (out, failed, started): (Output, String, String)| {
                if out.ok {
                    this.toast(Tone::Ok, &started, "");
                } else {
                    this.toast(Tone::Error, &failed, &last_lines(&out.stderr, ERROR_LINES));
                }
            },
        );
    }

    /// `open` names a session to open once the command succeeds.
    fn run_session_cmd(&self, cmd: Result<Cmd, String>, name: &str, open: Option<String>) {
        let failed = format!("Couldn't start {name}");
        let cmd = match cmd {
            Ok(cmd) => cmd,
            Err(e) => return self.toast(Tone::Error, &failed, &e),
        };
        let started = format!("Started {name}");
        in_background(
            self,
            self.mtm(),
            move || (cmd.run(), failed, started, open),
            |this, (out, failed, started, open): (Output, String, String, Option<String>)| {
                if !out.ok {
                    this.toast(Tone::Error, &failed, &last_lines(&out.stderr, ERROR_LINES));
                } else {
                    this.toast(Tone::Ok, &started, "");
                    if let Some(name) = &open {
                        this.open_session(name);
                    }
                }
                this.refresh(true);
            },
        );
    }

    pub(super) fn show_selected_view(&self) {
        let ivars = self.ivars();
        let index = ivars.selected.get();
        let running = matches!(*ivars.state.borrow(), Some(State::Running { .. }));
        let sessions = ivars.sessions.borrow();
        let tasks = ivars.tasks.borrow();
        let path = &ivars.project.path;
        match index {
            FILES => return self.show_files(),
            CHANGES => return self.show_changes_view(),
            PORTS => {
                return self.show_list("Ports", None, self.ports_body());
            }
            _ => {}
        }
        let button = Some((
            "New terminal",
            "plus",
            "New terminal",
            "terminal.newTerminal",
            sel!(newTerminal:),
            running,
        ));
        let body = terminal_body(running, sessions.as_ref(), &tasks, |name| {
            terminal_open(path, name)
        });
        self.show_list("Terminal", button, body);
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
            ("Terminal", Body::Terminal { .. }) => Some(TERMINAL_NOTE),
            ("Ports", Body::Ports(_)) => Some(PORTS_NOTE),
            _ => None,
        };
        let list = list_view::build(self.mtm(), name, button, &body, note, self);
        self.replace_list(list);
        *ivars.rows.borrow_mut() = match body {
            Body::Terminal { tasks, others } => tasks
                .unwrap_or_default()
                .into_iter()
                .chain(others)
                .collect(),
            Body::Ports(_) | Body::Empty(..) => Vec::new(),
        };
    }

    fn show_files(&self) {
        let ivars = self.ivars();
        let rows = match &*ivars.repo.borrow() {
            None if ivars.git_error.borrow().is_some() => {
                Err(("Couldn't read the repository", "Refresh to try again."))
            }
            None => Err(("Loading…", "")),
            Some(None) => Err((
                "Not a repository",
                "Lookout shows changes for folders that are repositories.",
            )),
            Some(Some(repo)) => {
                let root = &ivars.project.path;
                let read_dir = |path: &str| list_dir(&root.join(path));
                ivars
                    .new_folders
                    .borrow_mut()
                    .retain(|p| root.join(p).is_dir());
                let rows = tree_rows(
                    repo,
                    &ivars.expanded.borrow(),
                    &read_dir,
                    &ivars.new_folders.borrow(),
                    super::show_hidden(),
                );
                if ivars.prune_selection.take() {
                    self.keep_selected(&rows);
                }
                if rows.is_empty() {
                    Err(("No files", ""))
                } else {
                    Ok(rows)
                }
            }
        };
        let rows = match rows {
            Ok(rows) => rows,
            Err((title, detail)) => return self.show_empty("Files", title, detail),
        };
        let selected = ivars.selection.borrow().clone();
        let rename = ivars
            .to_rename
            .borrow()
            .clone()
            .filter(|path| rows.iter().any(|r| &r.path == path));
        let list = match &*ivars.file_list.borrow() {
            Some(list) if ivars.history.borrow().is_none() => {
                list.set(rows, selected);
                list.clone()
            }
            _ => {
                ivars.shown.replace(None);
                ivars.rows.borrow_mut().clear();
                ivars.history.take();
                let (view, list) =
                    file_list::build(self.mtm(), &ivars.project.path, rows, selected, self);
                self.replace_list(view);
                list
            }
        };
        ivars.file_list.replace(Some(list.clone()));
        let root = &ivars.project.path;
        let cut = ivars
            .cut
            .borrow()
            .iter()
            .filter_map(|p| p.strip_prefix(root).ok())
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        list.set_cut(cut);
        if let Some(path) = rename {
            ivars.to_rename.replace(None);
            list.start_rename(&path);
        }
    }

    pub(super) fn hidden_changed(&self) {
        self.ivars().prune_selection.set(!super::show_hidden());
        self.show_selected_view();
    }

    fn keep_selected(&self, rows: &[tree::FileRow]) {
        let ivars = self.ivars();
        let shown = |path: &str| rows.iter().any(|r| r.path == path);
        ivars.selection.borrow_mut().retain(|p| shown(p));
        for slot in [&ivars.selected_path, &ivars.anchor] {
            slot.borrow_mut().take_if(|p| !shown(p));
        }
    }

    /// Makes "untitled" or "untitled folder" in `dir` (`None`: the selected folder), then opens its name field.
    fn new_item(&self, folder: bool, dir: Option<&str>) {
        let ivars = self.ivars();
        // Rows wait while a name field is open, so the new row would never get its own field.
        self.end_rename();
        if !matches!(&*ivars.repo.borrow(), Some(Some(_))) {
            return;
        }
        let root = &ivars.project.path;
        let dir = dir.map_or_else(|| self.selected_dir(), str::to_string);
        let base = if folder {
            "untitled folder"
        } else {
            "untitled"
        };
        let name = tree::free_name(base, |n| root.join(&dir).join(n).exists());
        let path = if dir.is_empty() {
            name.clone()
        } else {
            format!("{dir}/{name}")
        };
        let made = if folder {
            std::fs::create_dir(root.join(&path))
        } else {
            std::fs::File::create_new(root.join(&path)).map(drop)
        };
        if let Err(e) = made {
            return self.toast(
                Tone::Error,
                &format!("Couldn't create {name}"),
                &e.to_string(),
            );
        }
        let verb = if folder {
            Verb::NewFolder
        } else {
            Verb::NewFile
        };
        self.record(Step {
            name: file_ops::action_name(verb, &[]),
            done: vec![Done::Made {
                path: root.join(&path),
            }],
        });
        if folder {
            ivars.new_folders.borrow_mut().push(path.clone());
        }
        self.open_to(&dir);
        self.select_one(Some(path.clone()));
        ivars.to_rename.replace(Some(path));
        self.show_selected_view();
        self.quick_look_follow();
        self.read_git();
    }

    fn rename_item(&self, renamed: file_list::Renamed) {
        let ivars = self.ivars();
        let Some(name) = renamed.name.map(|n| n.trim().to_string()) else {
            return;
        };
        let old = renamed.path;
        let (dir, old_name) = old.rsplit_once('/').unwrap_or(("", &old));
        if name.is_empty() || name == old_name {
            return;
        }
        if name.contains('/') {
            return self.toast(
                Tone::Error,
                &format!("Couldn't rename {old_name}"),
                "A name cannot contain /.",
            );
        }
        let new = if dir.is_empty() {
            name.clone()
        } else {
            format!("{dir}/{name}")
        };
        let root = &ivars.project.path;
        if root.join(&new).exists() {
            return self.toast(
                Tone::Error,
                &format!("Couldn't rename {old_name}"),
                &format!("{name} already exists."),
            );
        }
        if let Err(e) = std::fs::rename(root.join(&old), root.join(&new)) {
            return self.toast(
                Tone::Error,
                &format!("Couldn't rename {old_name}"),
                &e.to_string(),
            );
        }
        self.record(Step {
            name: file_ops::action_name(Verb::Rename, &[]),
            done: vec![Done::Moved {
                from: root.join(&old),
                to: root.join(&new),
            }],
        });
        self.paths_moved(&old, &new);
        self.show_selected_view();
        self.quick_look_follow();
        self.read_git();
    }

    pub(super) fn trash_items(&self, paths: &[String]) {
        let ivars = self.ivars();
        let mut trashed = Vec::new();
        let mut names = Vec::new();
        let mut done = Vec::new();
        for path in paths {
            let name = path.rsplit('/').next().unwrap_or(path);
            let from = ivars.project.path.join(path);
            match MacDisk.trash_item(&from) {
                Ok(to) => {
                    trashed.push(path.as_str());
                    if let Some(to) = to {
                        names.push(name.to_string());
                        done.push(Done::Moved { from, to });
                    }
                }
                Err(e) => self.toast(
                    Tone::Error,
                    &format!("Couldn't move {name} to the Trash"),
                    &e,
                ),
            }
        }
        if !done.is_empty() {
            self.record(Step {
                name: file_ops::action_name(Verb::Move, &names),
                done,
            });
        }
        match trashed.as_slice() {
            [] => return,
            [path] => {
                let name = path.rsplit('/').next().unwrap_or(path);
                self.toast(Tone::Ok, &format!("Moved {name} to the Trash"), "");
            }
            many => self.toast(
                Tone::Ok,
                &format!("Moved {} items to the Trash", many.len()),
                "",
            ),
        }
        let gone = |p: &String| trashed.iter().any(|t| tree::moved_path(p, t, "").is_some());
        ivars.selection.borrow_mut().retain(|p| !gone(p));
        for slot in [&ivars.selected_path, &ivars.anchor] {
            if slot.borrow().as_ref().is_some_and(gone) {
                slot.replace(None);
            }
        }
        self.show_selected_view();
        self.quick_look_follow();
        self.read_git();
    }

    /// The paths the open right-click menu acts on.
    pub(super) fn menu_targets(&self) -> Vec<String> {
        self.ivars().menu_targets.borrow().clone()
    }

    /// A right-click on empty space clears the selection, and on a row outside a selection of several selects that row alone.
    fn files_menu(&self, row: Option<FileRow>) -> Retained<NSMenu> {
        let ivars = self.ivars();
        self.end_rename();
        let selection = ivars.selection.borrow().clone();
        let (place, targets) = match row {
            None => {
                self.select_one(None);
                self.show_selected_view();
                self.quick_look_follow();
                (Place::Empty, Vec::new())
            }
            Some(row) if selection.len() > 1 && selection.contains(&row.path) => {
                (Place::Many, selection)
            }
            Some(row) => {
                self.select_one(Some(row.path.clone()));
                self.show_selected_view();
                self.quick_look_follow();
                let place = match row.kind {
                    TreeKind::Folder { .. } => Place::Folder,
                    TreeKind::File { .. } => Place::File,
                };
                (place, vec![row.path])
            }
        };
        let root = &ivars.project.path;
        let ctx = Ctx {
            place,
            text: matches!(place, Place::File | Place::Many)
                && targets.iter().all(|p| is_text(&root.join(p))),
            markdown: place == Place::File && targets.iter().all(|p| is_markdown(p)),
            can_paste: file_actions::can_paste_files(),
            same_folder: place == Place::Many
                && targets
                    .iter()
                    .all(|p| file_nav::parent(p) == file_nav::parent(&targets[0])),
            hidden_shown: super::show_hidden(),
            change: None,
        };
        let entries = menus::items(&ctx);
        ivars.menu_place.set(place);
        ivars.menu_targets.replace(targets);
        let mtm = self.mtm();
        let menu = file_list::build_menu(&entries, self, mtm);
        if ctx.hidden_shown
            && let Some(item) = menu.itemWithTag(MenuItem::ShowHiddenFiles as isize)
        {
            item.setState(NSControlStateValueOn);
        }
        let urls = target_urls(root, &self.menu_targets());
        if let Some(item) = menu.itemWithTag(MenuItem::OpenWith as isize) {
            let apps = open_with_apps(&urls);
            item.setSubmenu(Some(&file_list::open_with_menu(ctx.text, &apps, self, mtm)));
        }
        if let Some(item) = menu.itemWithTag(MenuItem::Share as isize) {
            let items: Vec<&AnyObject> = urls
                .iter()
                .map(|u| {
                    let url: &AnyObject = u;
                    url
                })
                .collect();
            let picker = unsafe {
                NSSharingServicePicker::initWithItems(
                    NSSharingServicePicker::alloc(),
                    &NSArray::from_slice(&items),
                )
            };
            let at = menu.indexOfItem(&item);
            menu.removeItemAtIndex(at);
            menu.insertItem_atIndex(&picker.standardShareMenuItem(mtm), at);
        }
        menu
    }

    fn menu_item_chosen(&self, tag: isize) {
        let Some(item) = ROUTED.into_iter().find(|&i| i as isize == tag) else {
            return;
        };
        let ivars = self.ivars();
        let place = ivars.menu_place.get();
        let targets = self.menu_targets();
        let root = &ivars.project.path;
        let dir = match targets.as_slice() {
            [path] if matches!(place, Place::File | Place::Folder) => {
                tree::new_item_dir(Some(path), place == Place::Folder).to_string()
            }
            _ => String::new(),
        };
        match item {
            MenuItem::Open => {
                let rows: Vec<FileRow> = match ivars.file_list.borrow().as_ref() {
                    Some(list) => (0..).map_while(|i| list.row(i)).collect(),
                    None => Vec::new(),
                };
                for row in rows.iter().filter(|r| targets.contains(&r.path)) {
                    self.open_file_row(row);
                }
                self.show_selected_view();
                self.quick_look_follow();
            }
            MenuItem::OpenPreview => {
                if let [path] = targets.as_slice() {
                    self.open_file(path, View::Preview, None);
                }
            }
            MenuItem::Rename => {
                if let [path] = targets.as_slice() {
                    ivars.to_rename.replace(Some(path.clone()));
                    self.show_selected_view();
                }
            }
            MenuItem::Duplicate => self.duplicate_files(&targets),
            MenuItem::MoveToTrash => self.trash_items(&tree::outermost(&targets)),
            MenuItem::Cut => self.cut_files(&targets),
            MenuItem::Copy => self.copy_files(&targets),
            MenuItem::Paste => self.paste_files(true, &dir),
            MenuItem::NewFile => self.new_item(false, Some(&dir)),
            MenuItem::NewFolder => self.new_item(true, Some(&dir)),
            MenuItem::NewFolderWithSelection => self.new_folder_with(&targets),
            MenuItem::ShowHiddenFiles => self.files_key(Key::ToggleHidden),
            MenuItem::CopyPath => {
                let paths: Vec<String> = targets
                    .iter()
                    .map(|p| root.join(p).to_string_lossy().into_owned())
                    .collect();
                self.copy_path(&paths.join("\n"));
            }
            MenuItem::CopyRelativePath => self.copy_path(&targets.join("\n")),
            MenuItem::ShowInFinder => self.show_in_finder(&targets),
            MenuItem::OpenInTerminal => self.terminal_in(&dir),
            MenuItem::OpenChanges => {
                if let [path] = targets.as_slice() {
                    let status = self.change_at(path).map(|c| c.status);
                    self.open_file(path, View::Diff, status);
                }
            }
            MenuItem::OpenFile => {
                if let [path] = targets.as_slice()
                    && !self.open_media(path)
                {
                    self.open_file(path, View::File, None);
                }
            }
            MenuItem::OpenFileHead => {
                if let [path] = targets.as_slice() {
                    self.open_file(path, View::Head, None);
                }
            }
            MenuItem::Stage => {
                if let [path] = targets.as_slice() {
                    let path = path.clone();
                    self.change_git(
                        "Couldn't stage the changes",
                        move |_| vec![git::stage_args(&path)],
                        None,
                    );
                }
            }
            MenuItem::Unstage => {
                if let [path] = targets.as_slice() {
                    let path = path.clone();
                    self.change_git(
                        "Couldn't unstage the changes",
                        move |root| vec![git::unstage_args(&path, git::has_head(root))],
                        None,
                    );
                }
            }
            MenuItem::Discard => {
                if let [path] = targets.as_slice() {
                    self.ask_discard(path);
                }
            }
            MenuItem::AddToGitignore => {
                if let [path] = targets.as_slice() {
                    self.add_to_gitignore(path);
                }
            }
            _ => {}
        }
    }

    fn changes_menu(&self, row: FileRow) -> Retained<NSMenu> {
        let ivars = self.ivars();
        self.select_one(Some(row.path.clone()));
        self.show_selected_view();
        self.quick_look_follow();
        let root = &ivars.project.path;
        let folder = row.path.ends_with('/');
        let change = match &row.kind {
            TreeKind::File {
                change: Some(change),
            } => ChangeCtx {
                folder,
                deleted: change.status == git::Status::Deleted,
                staged: change.stage.staged,
                unstaged: change.stage.unstaged,
                head_text: !folder
                    && git::in_head(root, &row.path)
                    && matches!(
                        git::blob_text(root, "HEAD", &row.path),
                        Ok(git::Text::Text(_))
                    ),
                tracked: change.status != git::Status::Untracked,
            },
            _ => ChangeCtx {
                folder,
                ..ChangeCtx::default()
            },
        };
        let ctx = Ctx {
            place: Place::Change,
            text: false,
            markdown: false,
            can_paste: false,
            same_folder: false,
            hidden_shown: false,
            change: Some(change),
        };
        ivars.menu_place.set(Place::Change);
        ivars.menu_targets.replace(vec![row.path]);
        file_list::build_menu(&menus::items(&ctx), self, self.mtm())
    }

    fn change_at(&self, path: &str) -> Option<git::Change> {
        match &*self.ivars().repo.borrow() {
            Some(Some(repo)) => repo.changes.iter().find(|c| c.path == path).cloned(),
            _ => None,
        }
    }

    fn change_git(
        &self,
        failure: &'static str,
        commands: impl FnOnce(&Path) -> Vec<Vec<String>> + Send + 'static,
        trash: Option<String>,
    ) {
        let root = self.ivars().project.path.clone();
        in_background(
            self,
            self.mtm(),
            move || {
                let result = commands(&root).iter().try_for_each(|args| {
                    let args: Vec<&str> = args.iter().map(String::as_str).collect();
                    let out = git::git(&root, &args).run();
                    if out.ok {
                        Ok(())
                    } else {
                        Err(git::failed(&out))
                    }
                });
                (failure, result, trash)
            },
            |this, (failure, result, trash)| match (result, trash) {
                (Ok(()), Some(path)) => this.trash_items(&[path]),
                (Ok(()), None) => this.read_git(),
                (Err(e), _) => {
                    this.toast(Tone::Error, failure, &e);
                    this.read_git();
                }
            },
        );
    }

    fn ask_discard(&self, path: &str) {
        let in_head = git::in_head(&self.ivars().project.path, path);
        let staged = self.change_at(path).is_some_and(|c| c.stage.staged);
        let name = path.rsplit('/').next().unwrap_or(path);
        let alert = NSAlert::new(self.mtm());
        alert.setMessageText(&NSString::from_str(&format!(
            "Discard changes to “{name}”?"
        )));
        alert.setInformativeText(&NSString::from_str(if in_head {
            "This can't be undone."
        } else {
            "This can't be undone. The file will be moved to the Trash."
        }));
        alert
            .addButtonWithTitle(&NSString::from_str("Discard"))
            .setKeyEquivalent(&NSString::from_str(""));
        alert
            .addButtonWithTitle(&NSString::from_str("Cancel"))
            .setKeyEquivalent(&NSString::from_str("\r"));
        let weak = Weak::new(self);
        let path = path.to_string();
        let answered = RcBlock::new(move |response: NSModalResponse| {
            let Some(this) = weak.load() else {
                return;
            };
            if response != NSAlertFirstButtonReturn {
                return;
            }
            let path = path.clone();
            if in_head {
                this.change_git(
                    "Couldn't discard the changes",
                    move |_| vec![git::discard_args(&path)],
                    None,
                );
            } else {
                let untrack = path.clone();
                this.change_git(
                    "Couldn't discard the changes",
                    move |_| {
                        if staged {
                            vec![git::untrack_args(&untrack)]
                        } else {
                            Vec::new()
                        }
                    },
                    Some(path),
                );
            }
        });
        alert.beginSheetModalForWindow_completionHandler(self.window(), Some(&answered));
    }

    fn add_to_gitignore(&self, path: &str) {
        let file = self.ivars().project.path.join(".gitignore");
        let existing = match std::fs::read_to_string(&file) {
            Ok(text) => Ok(text),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(String::new()),
            Err(e) => Err(e),
        };
        let written = existing.and_then(|existing| {
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(&file)?
                .write_all(git::gitignore_line(&existing, path).as_bytes())
        });
        match written {
            Ok(()) => self.read_git(),
            Err(e) => self.toast(Tone::Error, "Couldn't add to .gitignore", &e.to_string()),
        }
    }

    fn open_with(&self, app: Option<Retained<NSURL>>) {
        let urls = target_urls(&self.ivars().project.path, &self.menu_targets());
        let app = app.or_else(|| {
            let panel = NSOpenPanel::openPanel(self.mtm());
            panel.setDirectoryURL(Some(&NSURL::fileURLWithPath(&NSString::from_str(
                "/Applications",
            ))));
            if let Some(bundle) =
                UTType::typeWithIdentifier(&NSString::from_str("com.apple.application-bundle"))
            {
                panel.setAllowedContentTypes(&NSArray::from_retained_slice(&[bundle]));
            }
            (panel.runModal() == NSModalResponseOK)
                .then(|| panel.URL())
                .flatten()
        });
        if let Some(app) = app {
            NSWorkspace::sharedWorkspace()
                .openURLs_withApplicationAtURL_configuration_completionHandler(
                    &NSArray::from_retained_slice(&urls),
                    &app,
                    &NSWorkspaceOpenConfiguration::configuration(),
                    None,
                );
        }
    }

    fn terminal_in(&self, rel: &str) {
        let ivars = self.ivars();
        let path = &ivars.project.path;
        let name = match &*ivars.sessions.borrow() {
            Some(Sessions::List(list)) => next_shell_name(list, |n| terminal_open(path, n)),
            _ => return,
        };
        match sessions::attach_cmd(path, &name, &sessions::shell_in(rel)) {
            Ok(attach) => open_terminal(
                self.mtm(),
                &ivars.project,
                &name,
                shown_command(&name, &[]),
                false,
                attach,
            ),
            Err(e) => self.toast(Tone::Error, "Couldn't open the terminal", &e),
        }
    }

    pub(super) fn open_media(&self, path: &str) -> bool {
        let full = self.ivars().project.path.join(path);
        opens_in_mac_app(&full)
            && NSWorkspace::sharedWorkspace().openURL(&NSURL::fileURLWithPath(&NSString::from_str(
                &full.to_string_lossy(),
            )))
    }

    fn open_file_row(&self, row: &FileRow) {
        let ivars = self.ivars();
        match &row.kind {
            TreeKind::Folder { .. } => {
                let mut expanded = ivars.expanded.borrow_mut();
                if !expanded.remove(&row.path) {
                    expanded.insert(row.path.clone());
                }
            }
            TreeKind::File { change } => {
                if self.open_media(&row.path) {
                    return;
                }
                if ivars.selected.get() == CHANGES {
                    self.open_file(&row.path, View::Diff, change.as_ref().map(|c| c.status));
                } else {
                    self.open_file(&row.path, View::File, None);
                }
            }
        }
    }

    fn copy_path(&self, path: &str) {
        if !copy_string(path) {
            self.toast(Tone::Error, "Couldn't copy", &format!("The path is {path}"));
        }
    }

    /// With no paths, opens the project folder.
    fn show_in_finder(&self, paths: &[String]) {
        let root = &self.ivars().project.path;
        let workspace = NSWorkspace::sharedWorkspace();
        if paths.is_empty() {
            workspace.selectFile_inFileViewerRootedAtPath(
                None,
                &NSString::from_str(&root.to_string_lossy()),
            );
            return;
        }
        workspace.activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&target_urls(
            root, paths,
        )));
    }

    fn can_trash_selection(&self) -> bool {
        let ivars = self.ivars();
        !ivars.selection.borrow().is_empty()
            && ivars
                .file_list
                .borrow()
                .as_ref()
                .is_some_and(|list| list.has_focus())
    }

    fn files_focused(&self) -> bool {
        let ivars = self.ivars();
        ivars.selected.get() == FILES
            && ivars
                .file_list
                .borrow()
                .as_ref()
                .is_some_and(|list| list.has_focus())
    }

    /// Selects just this path, as a plain click does.
    pub(super) fn select_one(&self, path: Option<String>) {
        let ivars = self.ivars();
        ivars.selected_path.replace(path.clone());
        ivars.anchor.replace(path.clone());
        ivars.selection.replace(path.into_iter().collect());
    }

    /// The working tree's changes and the history together.
    fn show_changes_view(&self) {
        let ivars = self.ivars();
        let repo = ivars.repo.borrow();
        let repo = match &*repo {
            Some(Some(repo)) => repo,
            None if ivars.git_error.borrow().is_some() => {
                return self.show_empty(
                    "Changes",
                    "Couldn't read the repository",
                    "Refresh to try again.",
                );
            }
            None => return self.show_empty("Changes", "Loading…", ""),
            Some(None) => {
                return self.show_empty(
                    "Changes",
                    "Not a repository",
                    "Lookout shows changes for folders that are repositories.",
                );
            }
        };
        let rows = change_rows(&repo.changes);
        let clean = rows.is_empty();
        let selected = ivars.selection.borrow().clone();
        if let (Some(history), Some(list)) = (&*ivars.history.borrow(), &*ivars.file_list.borrow())
        {
            list.set(rows, selected);
            return history.set_clean(clean);
        }
        ivars.shown.replace(None);
        ivars.rows.borrow_mut().clear();
        let mtm = self.mtm();
        let (scroll, list) = file_list::table(mtm, &ivars.project.path, true, rows, selected, self);
        let (view, history) = history_view::build(
            mtm,
            &ivars.project.path,
            repo.git_dir.clone(),
            scroll,
            clean,
            self,
        );
        self.replace_list(view);
        ivars.file_list.replace(Some(list));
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

fn tracking(repo: &Option<Option<Repo>>) -> bool {
    matches!(repo, Some(Some(r)) if r.branch.name.is_some() && r.branch.upstream.is_some())
}

fn rail_frame(index: usize) -> NSRect {
    let top = RAIL_GAP + index as f64 * (RAIL_BUTTON + RAIL_GAP);
    NSRect::new(
        NSPoint::new(RAIL_GAP, top),
        NSSize::new(RAIL_BUTTON, RAIL_BUTTON),
    )
}

fn set_badge(item: &RailItem, count: Option<usize>) {
    if let Some(badge) = &item.badge {
        badge.set(count);
    }
    let text = NSString::from_str(&count.map_or(String::new(), |n| n.to_string()));
    item.button.setAccessibilityValueDescription(Some(&text));
}

fn port_url(port: isize) -> String {
    format!("http://localhost:{port}")
}

/// The progress, done and failed toast titles for a container action.
fn action_words(doing: &str) -> (&'static str, &'static str, &'static str) {
    match doing {
        "stopping…" => (
            "Container stopping…",
            "Container stopped",
            "Couldn't stop the container",
        ),
        "restarting…" => (
            "Container restarting…",
            "Container restarted",
            "Couldn't restart the container",
        ),
        "starting Kiri…" => ("Kiri starting…", "Kiri started", "Couldn't start Kiri"),
        _ => (
            "Container starting…",
            "Container started",
            "Couldn't start the container",
        ),
    }
}

pub(super) fn list_dir(dir: &std::path::Path) -> Vec<String> {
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

fn copy_string(text: &str) -> bool {
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    board.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString })
}

fn target_urls(root: &Path, paths: &[String]) -> Vec<Retained<NSURL>> {
    paths
        .iter()
        .map(|p| NSURL::fileURLWithPath(&NSString::from_str(&root.join(p).to_string_lossy())))
        .collect()
}

fn open_with_apps(urls: &[Retained<NSURL>]) -> Vec<(String, Retained<NSURL>)> {
    let workspace = NSWorkspace::sharedWorkspace();
    let lists: Vec<Vec<Retained<NSURL>>> = urls
        .iter()
        .map(|u| workspace.URLsForApplicationsToOpenURL(u).to_vec())
        .collect();
    let Some((first, rest)) = lists.split_first() else {
        return Vec::new();
    };
    let mut apps: Vec<Retained<NSURL>> = first
        .iter()
        .filter(|&app| rest.iter().all(|list| list.contains(app)))
        .cloned()
        .collect();
    let defaults: Vec<Option<Retained<NSURL>>> = urls
        .iter()
        .map(|u| workspace.URLForApplicationToOpenURL(u))
        .collect();
    let default = defaults[0]
        .clone()
        .filter(|d| defaults.iter().all(|o| o.as_ref() == Some(d)) && apps.contains(d));
    let name = |app: &NSURL| {
        app.path()
            .and_then(|p| {
                Path::new(&p.to_string())
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
            })
            .unwrap_or_default()
    };
    let mut titled = Vec::new();
    if let Some(default) = default {
        apps.retain(|a| *a != default);
        titled.push((format!("{} (default)", name(&default)), default));
    }
    titled.extend(apps.into_iter().map(|a| (name(&a), a)));
    titled
}

fn file_head(path: &Path) -> Option<Vec<u8>> {
    let mut head = Vec::new();
    (path.is_file()
        && std::fs::File::open(path)
            .and_then(|file| file.take(8000).read_to_end(&mut head))
            .is_ok())
    .then_some(head)
}

fn is_text(path: &Path) -> bool {
    file_head(path).is_some_and(|head| !git::is_binary(&head))
}

// The Mac types `.ts` as video and `.svg` as an image, so text must never reach the type check.
fn opens_in_mac_app(path: &Path) -> bool {
    file_head(path).is_some_and(|head| git::is_binary(&head))
        && path
            .extension()
            .and_then(|e| {
                UTType::typeWithFilenameExtension(&NSString::from_str(&e.to_string_lossy()))
            })
            .is_some_and(|kind| {
                MAC_APP_TYPES.iter().any(|id| {
                    UTType::typeWithIdentifier(&NSString::from_str(id))
                        .is_some_and(|media| kind.conformsToType(&media))
                })
            })
}

fn is_markdown(path: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"))
}
