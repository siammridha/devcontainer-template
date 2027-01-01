mod disk;
mod file_actions;
mod file_list;
mod file_window;
mod files_table;
mod history_view;
mod list_view;
mod live_text;
mod log_window;
mod preview;
mod project_window;
mod projects_window;
mod settings_window;
mod splitter;
mod style;
mod terminal_window;
mod toast;
mod toolbar;
mod watch;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use dispatch2::{DispatchQueue, MainThreadBound};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAppearance, NSAppearanceNameDarkAqua, NSApplication, NSApplicationActivationPolicy,
    NSApplicationDelegate, NSEventModifierFlags, NSMenu, NSMenuDelegate, NSMenuItem,
    NSModalResponseOK, NSOpenPanel, NSWindow,
};
use objc2_foundation::{NSArray, NSNotification, NSPoint, NSSize, NSString, NSUserDefaults};

use lookout::certificate;
use lookout::container::Cmd;
use lookout::env::{child_path, login_shell_path};
use lookout::git::Status;
use lookout::projects::{self, PROJECT_COLORS, Project};
use lookout::variables;

use file_window::{FileWindow, View};
use log_window::LogWindow;
use project_window::ProjectWindow;
use projects_window::ProjectsWindow;
use settings_window::SettingsWindow;
use terminal_window::{Key, TerminalWindow};
use toast::{Toaster, Tone};

const LIST_FOLDER_KEY: &str = "ProjectListFolder";
const VARIABLES_KEY: &str = "EnvironmentVariables";
const CERTIFICATE_KEY: &str = "ProxyCertificate";
const SHOW_HIDDEN_KEY: &str = "show hidden items";
// Tags the Window menu's separator that the window list follows.
const WINDOW_LIST: isize = 1;

#[derive(Default)]
struct State {
    list_folder: RefCell<PathBuf>,
    list_unreadable: Cell<bool>,
    projects: RefCell<Vec<Project>>,
    projects_window: RefCell<Option<Retained<ProjectsWindow>>>,
    settings_window: RefCell<Option<Retained<SettingsWindow>>>,
    project_windows: RefCell<HashMap<PathBuf, Retained<ProjectWindow>>>,
    last_project_top_left: Cell<Option<NSPoint>>,
    terminal_windows: RefCell<HashMap<Key, Retained<TerminalWindow>>>,
    last_terminal_top_left: Cell<Option<NSPoint>>,
    file_windows: RefCell<HashMap<file_window::Key, Retained<FileWindow>>>,
    file_cascade: Cell<Option<(NSPoint, usize)>>,
    log_windows: RefCell<HashMap<PathBuf, Retained<LogWindow>>>,
    /// Starts, stops and rebuilds running in any project window.
    actions: Cell<usize>,
    /// Shows errors while no project window is open; kept so its window is reused.
    screen_toast: RefCell<Option<Retained<Toaster>>>,
}

const CASCADE_STEP: f64 = 30.0;
const CASCADE_STEPS: usize = 6;

thread_local! {
    static STATE: State = State::default();
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutAppDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl NSApplicationDelegate for Delegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _note: &NSNotification) {
            show_projects(self.mtm());
        }

        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn should_terminate_after_last_window_closed(&self, _app: &NSApplication) -> bool {
            true
        }

        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn should_handle_reopen(&self, _app: &NSApplication, _has_visible_windows: bool) -> bool {
            show_projects(self.mtm());
            false
        }
    }

    unsafe impl NSMenuDelegate for Delegate {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            list_windows(self.mtm(), menu);
        }
    }

    impl Delegate {
        #[unsafe(method(showProjects:))]
        fn show_projects_action(&self, _sender: Option<&AnyObject>) {
            show_projects(self.mtm());
        }

        #[unsafe(method(showSettings:))]
        fn show_settings_action(&self, _sender: Option<&AnyObject>) {
            show_settings(self.mtm());
        }

        #[unsafe(method(openProjectFolder:))]
        fn open_project_folder(&self, _sender: Option<&AnyObject>) {
            let mtm = self.mtm();
            if let Some(project) = add_project(mtm) {
                open_project(mtm, &project);
            }
        }

        #[unsafe(method(changeListLocation:))]
        fn change_list_location(&self, _sender: Option<&AnyObject>) {
            let mtm = self.mtm();
            let Some(folder) = choose_folder(mtm, "Use This Folder") else {
                return;
            };
            match projects::move_to(&folder, &project_list()) {
                Ok(list) => {
                    let defaults = NSUserDefaults::standardUserDefaults();
                    let value = NSString::from_str(&folder.to_string_lossy());
                    unsafe {
                        defaults.setObject_forKey(
                            Some(value.as_ref()),
                            &NSString::from_str(LIST_FOLDER_KEY),
                        )
                    };
                    STATE.with(|s| {
                        *s.list_folder.borrow_mut() = folder;
                        *s.projects.borrow_mut() = list;
                        s.list_unreadable.set(false);
                    });
                    reload_projects_window();
                }
                Err(e) => error_toast(mtm, "Couldn't use that folder for the project list", &e),
            }
        }
    }
);

impl Delegate {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        unsafe { msg_send![Self::alloc(mtm), init] }
    }
}

pub fn run() {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let fallback = std::env::var("PATH").unwrap_or_default();
    let path = child_path(login_shell_path().as_deref(), &fallback, &home);
    // Apps opened from Finder get a bare PATH; set before any thread starts.
    unsafe { std::env::set_var("PATH", path) };

    let mtm = MainThreadMarker::new().expect("must run on the main thread");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    let dark = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua });
    app.setAppearance(dark.as_deref());
    unsafe { app.setApplicationIconImage(Some(&style::dock_image())) };

    load_project_list(mtm, &home);
    load_variables();
    load_certificate();

    let delegate = Delegate::new(mtm);
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    let (bar, window_menu) = main_menu(mtm);
    window_menu.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    app.setMainMenu(Some(&bar));

    app.activate();
    app.run();
}

fn load_project_list(mtm: MainThreadMarker, home: &Path) {
    let saved = NSUserDefaults::standardUserDefaults()
        .stringForKey(&NSString::from_str(LIST_FOLDER_KEY))
        .map(|s| PathBuf::from(s.to_string()));
    let folder = saved
        .clone()
        .unwrap_or_else(|| projects::default_folder(home));
    let loaded = if saved.is_some() && !folder.is_dir() {
        Err(format!("{} is not there", folder.display()))
    } else {
        projects::load(&folder)
    };
    if let Err(e) = &loaded {
        error_toast(mtm, "Couldn't read the project list", e);
    }
    STATE.with(|s| {
        s.list_unreadable.set(loaded.is_err());
        *s.list_folder.borrow_mut() = folder;
        *s.projects.borrow_mut() = loaded.unwrap_or_default();
    });
}

fn load_variables() {
    let entries = NSUserDefaults::standardUserDefaults()
        .stringArrayForKey(&NSString::from_str(VARIABLES_KEY));
    variables::load(entries.iter().flatten().map(|entry| entry.to_string()));
}

fn save_variables() {
    let entries: Vec<_> = variables::entries()
        .iter()
        .map(|entry| NSString::from_str(entry))
        .collect();
    let entries = NSArray::from_retained_slice(&entries);
    unsafe {
        NSUserDefaults::standardUserDefaults()
            .setObject_forKey(Some(entries.as_ref()), &NSString::from_str(VARIABLES_KEY))
    };
}

fn load_certificate() {
    let file =
        NSUserDefaults::standardUserDefaults().stringForKey(&NSString::from_str(CERTIFICATE_KEY));
    certificate::set(file.map(|f| PathBuf::from(f.to_string())));
}

fn save_certificate() {
    let file = certificate::file().map(|f| NSString::from_str(&f.to_string_lossy()));
    unsafe {
        NSUserDefaults::standardUserDefaults().setObject_forKey(
            file.as_deref().map(|f| f.as_ref()),
            &NSString::from_str(CERTIFICATE_KEY),
        )
    };
}

pub fn project_list() -> Vec<Project> {
    STATE.with(|s| s.projects.borrow().clone())
}

pub fn update_project_list(mtm: MainThreadMarker, change: impl FnOnce(&mut Vec<Project>)) {
    if STATE.with(|s| s.list_unreadable.get()) {
        error_toast(
            mtm,
            "Couldn't read the project list at launch",
            "Lookout will not overwrite it. Fix the file and reopen Lookout, or choose Lookout > Change Project List Location….",
        );
        return;
    }
    let (folder, list) = STATE.with(|s| {
        change(&mut s.projects.borrow_mut());
        (s.list_folder.borrow().clone(), s.projects.borrow().clone())
    });
    if let Err(e) = projects::save(&folder, &list) {
        error_toast(mtm, "Couldn't save the project list", &e);
    }
    reload_projects_window();
}

fn reload_projects_window() {
    if let Some(w) = STATE.with(|s| s.projects_window.borrow().clone()) {
        w.reload();
    }
}

pub fn add_project(mtm: MainThreadMarker) -> Option<Project> {
    let folder = choose_folder(mtm, "Add")?;
    let mut added = None;
    update_project_list(mtm, |list| added = Some(projects::add(list, &folder)));
    match added? {
        Ok(project) => Some(project),
        Err(e) => {
            error_toast(mtm, "Couldn't add the project", &e);
            None
        }
    }
}

pub fn show_projects(mtm: MainThreadMarker) {
    let existing = STATE.with(|s| s.projects_window.borrow().clone());
    let window = existing.unwrap_or_else(|| {
        let w = ProjectsWindow::new(mtm);
        STATE.with(|s| *s.projects_window.borrow_mut() = Some(w.clone()));
        w
    });
    window.show();
}

pub fn projects_window_closed() {
    later(|| {
        STATE.with(|s| s.projects_window.borrow_mut().take());
    });
}

fn show_settings(mtm: MainThreadMarker) {
    let existing = STATE.with(|s| s.settings_window.borrow().clone());
    let window = existing.unwrap_or_else(|| {
        let w = SettingsWindow::new(mtm);
        STATE.with(|s| *s.settings_window.borrow_mut() = Some(w.clone()));
        w
    });
    window.show();
}

fn settings_changed(result: Result<(), String>) {
    if let Some(w) = STATE.with(|s| s.settings_window.borrow().clone()) {
        w.changed(result);
    }
}

fn settings_window_closed() {
    later(|| {
        STATE.with(|s| s.settings_window.borrow_mut().take());
    });
}

pub fn open_project(mtm: MainThreadMarker, project: &Project) {
    let existing = STATE.with(|s| s.project_windows.borrow().get(&project.path).cloned());
    let window = existing.unwrap_or_else(|| {
        let w = ProjectWindow::new(mtm, project.clone());
        STATE.with(|s| {
            let mut windows = s.project_windows.borrow_mut();
            let after = s
                .last_project_top_left
                .get()
                .filter(|_| !windows.is_empty())
                .map(|p| NSPoint::new(p.x - 48.0, p.y - 36.0));
            s.last_project_top_left
                .set(Some(style::place_window(w.window(), after)));
            windows.insert(project.path.clone(), w.clone());
        });
        w
    });
    window.show();
}

pub fn action_started() {
    STATE.with(|s| s.actions.set(s.actions.get() + 1));
}

pub fn action_finished() {
    STATE.with(|s| s.actions.set(s.actions.get().saturating_sub(1)));
}

pub fn actions_running() -> bool {
    STATE.with(|s| s.actions.get() > 0)
}

pub fn project_window_closed(path: &Path) {
    let path = path.to_path_buf();
    later(move || {
        STATE.with(|s| s.project_windows.borrow_mut().remove(&path));
    });
}

/// The other project that opened this port on the Mac for a server in its container.
pub fn port_opened_by(path: &Path, port: u16) -> Option<String> {
    STATE.with(|s| {
        let windows = s.project_windows.borrow();
        let mut others = windows.iter().filter(|(other, _)| *other != path);
        others.find_map(|(_, w)| w.name_if_opened(port))
    })
}

pub fn open_terminal(
    mtm: MainThreadMarker,
    project: &Project,
    session: &str,
    command: &str,
    claude: bool,
    attach: Cmd,
) {
    let key = (project.path.clone(), session.to_string());
    if let Some(w) = STATE.with(|s| s.terminal_windows.borrow().get(&key).cloned()) {
        w.show();
        return;
    }
    let title = format!("{}: {session} — {command}", project.name());
    let size = NSSize::new(640.0, if claude { 460.0 } else { 430.0 });
    match TerminalWindow::new(mtm, key.clone(), &title, size, claude, attach) {
        Ok(w) => {
            STATE.with(|s| {
                let mut windows = s.terminal_windows.borrow_mut();
                let after = s
                    .last_terminal_top_left
                    .get()
                    .filter(|_| !windows.is_empty());
                s.last_terminal_top_left.set(Some(w.place(after)));
                windows.insert(key, w.clone());
            });
            w.show();
            // The clicked button lives in the list this rebuilds, so it must not be freed mid-action.
            let path = project.path.clone();
            later(move || terminals_changed(&path));
        }
        Err(e) => error_toast(mtm, "Couldn't open the terminal", &e),
    }
}

pub fn terminal_open(path: &Path, session: &str) -> bool {
    let key = (path.to_path_buf(), session.to_string());
    STATE.with(|s| s.terminal_windows.borrow().contains_key(&key))
}

fn terminal_window_closed(mtm: MainThreadMarker, key: &Key) {
    let window = STATE.with(|s| s.terminal_windows.borrow_mut().remove(key));
    let window = MainThreadBound::new(window, mtm);
    let key = key.clone();
    later(move || {
        drop(window);
        if let Some(w) = STATE.with(|s| s.project_windows.borrow().get(&key.0).cloned()) {
            w.terminal_closed(&key.1);
        }
        terminals_changed(&key.0);
        front_window_changed(&key.0);
    });
}

pub fn open_container_log(mtm: MainThreadMarker, project: &Path, name: &str, text: &str) {
    if let Some(w) = STATE.with(|s| s.log_windows.borrow().get(project).cloned()) {
        w.set_text(text);
        w.show();
        return;
    }
    let title = format!("Container log — {name}");
    let w = LogWindow::new(mtm, project.to_path_buf(), &title, text);
    STATE.with(|s| {
        s.log_windows
            .borrow_mut()
            .insert(project.to_path_buf(), w.clone())
    });
    w.show();
}

fn log_window_closed(mtm: MainThreadMarker, project: &Path) {
    let window = STATE.with(|s| s.log_windows.borrow_mut().remove(project));
    let window = MainThreadBound::new(window, mtm);
    let path = project.to_path_buf();
    later(move || {
        drop(window);
        front_window_changed(&path);
    });
}

pub fn open_file(
    mtm: MainThreadMarker,
    project: &Path,
    path: &str,
    view: View,
    git_dir: Option<PathBuf>,
    status: Option<Status>,
) {
    let diff = matches!(view, View::Diff | View::Commit(_));
    let key = (project.to_path_buf(), path.to_string(), view);
    if let Some(w) = STATE.with(|s| s.file_windows.borrow().get(&key).cloned()) {
        if diff {
            w.set_status(status);
        }
        w.show();
        return;
    }
    let name = Project {
        path: project.to_path_buf(),
    }
    .name();
    let w = FileWindow::new(mtm, key.clone(), &name, git_dir);
    if diff {
        w.set_status(status);
    }
    STATE.with(|s| {
        let mut windows = s.file_windows.borrow_mut();
        let cascade = s.file_cascade.get().filter(|_| !windows.is_empty());
        let next = match cascade {
            Some((first, step)) if step < CASCADE_STEPS => {
                let offset = CASCADE_STEP * (step + 1) as f64;
                let wanted = NSPoint::new(first.x + offset, first.y - offset);
                let placed = w.place(Some(wanted));
                // An off-screen window is centered instead; the cascade starts again from there.
                if placed == wanted {
                    (first, step + 1)
                } else {
                    (placed, 0)
                }
            }
            Some((first, _)) => (w.place(Some(first)), 0),
            None => (w.place(None), 0),
        };
        s.file_cascade.set(Some(next));
        windows.insert(key, w.clone());
    });
    w.show();
    windows_changed(project);
}

fn file_window_closed(mtm: MainThreadMarker, key: &file_window::Key) {
    let window = STATE.with(|s| s.file_windows.borrow_mut().remove(key));
    let window = MainThreadBound::new(window, mtm);
    let path = key.0.clone();
    later(move || {
        drop(window);
        windows_changed(&path);
        front_window_changed(&path);
    });
}

fn file_windows_changed(project: &Path, git_dir: Option<PathBuf>) {
    let windows: Vec<_> = STATE.with(|s| {
        s.file_windows
            .borrow()
            .iter()
            .filter(|(key, _)| key.0 == project)
            .map(|(_, w)| w.clone())
            .collect()
    });
    for w in windows {
        w.files_changed(git_dir.clone());
    }
}

fn terminals_changed(path: &Path) {
    if let Some(w) = STATE.with(|s| s.project_windows.borrow().get(path).cloned()) {
        w.terminals_changed();
        w.windows_changed();
    }
}

fn show_hidden() -> bool {
    NSUserDefaults::standardUserDefaults().boolForKey(&NSString::from_str(SHOW_HIDDEN_KEY))
}

pub fn hidden_changed() {
    let windows: Vec<_> = STATE.with(|s| s.project_windows.borrow().values().cloned().collect());
    for window in windows {
        window.hidden_changed();
    }
}

/// A file or terminal window of this project opened, closed, minimized or came back.
pub fn windows_changed(path: &Path) {
    if let Some(w) = STATE.with(|s| s.project_windows.borrow().get(path).cloned()) {
        w.windows_changed();
    }
}

/// Whether the window in front is this project's own or one of its file, terminal or log windows.
pub fn project_in_front(path: &Path) -> bool {
    STATE.with(|s| {
        let key = |w: &NSWindow| w.isKeyWindow();
        s.project_windows
            .borrow()
            .get(path)
            .is_some_and(|w| key(w.window()))
            || s.log_windows
                .borrow()
                .get(path)
                .is_some_and(|w| key(w.window()))
            || s.file_windows
                .borrow()
                .iter()
                .any(|(k, w)| k.0 == path && key(w.window()))
            || s.terminal_windows
                .borrow()
                .iter()
                .any(|(k, w)| k.0 == path && key(w.window()))
    })
}

/// A window of this project came to the front or left it.
pub fn front_window_changed(path: &Path) {
    let path = path.to_path_buf();
    // Between two windows of one project there is a moment when neither is in front.
    later(move || {
        if let Some(w) = STATE.with(|s| s.project_windows.borrow().get(&path).cloned()) {
            w.front_window_changed();
        }
    });
}

/// This project's file and terminal windows that are not minimized, in a steady order.
pub fn shown_windows(path: &Path) -> (Vec<Retained<NSWindow>>, Vec<Retained<NSWindow>>) {
    STATE.with(|s| {
        let mut files: Vec<_> = s
            .file_windows
            .borrow()
            .iter()
            .filter(|(key, w)| key.0 == path && !w.window().isMiniaturized())
            .map(|(key, w)| (key.1.clone(), w.window().retain()))
            .collect();
        let mut terminals: Vec<_> = s
            .terminal_windows
            .borrow()
            .iter()
            .filter(|(key, w)| key.0 == path && !w.window().isMiniaturized())
            .map(|(key, w)| (key.1.clone(), w.window().retain()))
            .collect();
        files.sort_by(|a, b| a.0.cmp(&b.0));
        terminals.sort_by(|a, b| a.0.cmp(&b.0));
        let windows =
            |list: Vec<(String, Retained<NSWindow>)>| list.into_iter().map(|(_, w)| w).collect();
        (windows(files), windows(terminals))
    })
}

// A closing window can still message its controller, so free it on a later turn of the run loop.
fn later(f: impl FnOnce() + Send + 'static) {
    DispatchQueue::main().exec_async(f);
}

pub fn in_background<T, R>(
    obj: &T,
    mtm: MainThreadMarker,
    work: impl FnOnce() -> R + Send + 'static,
    done: fn(&T, R),
) where
    T: Message + 'static,
    R: Send + 'static,
{
    let obj = MainThreadBound::new(obj.retain(), mtm);
    std::thread::spawn(move || {
        let result = work();
        DispatchQueue::main().exec_async(move || {
            let mtm = MainThreadMarker::new().expect("the main queue runs on the main thread");
            done(&obj.into_inner(mtm), result);
        });
    });
}

/// In the frontmost project window, or at the bottom right of the screen when none is open.
pub fn error_toast(mtm: MainThreadMarker, title: &str, detail: &str) {
    let main = NSApplication::sharedApplication(mtm).mainWindow();
    let windows: Vec<_> = STATE.with(|s| s.project_windows.borrow().values().cloned().collect());
    let window = main
        .and_then(|m| windows.iter().find(|w| w.is_window(&m)).cloned())
        .or_else(|| windows.into_iter().next());
    if let Some(window) = window {
        return window.toast(Tone::Error, title, detail);
    }
    let toaster = STATE.with(|s| {
        s.screen_toast
            .borrow_mut()
            .get_or_insert_with(|| Toaster::on_screen(mtm))
            .clone()
    });
    toaster.show(Tone::Error, title, detail);
}

pub fn choose_folder(mtm: MainThreadMarker, prompt: &str) -> Option<PathBuf> {
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseFiles(false);
    panel.setCanChooseDirectories(true);
    panel.setCanCreateDirectories(true);
    chosen(&panel, prompt)
}

fn choose_file(mtm: MainThreadMarker, prompt: &str) -> Option<PathBuf> {
    chosen(&NSOpenPanel::openPanel(mtm), prompt)
}

fn chosen(panel: &NSOpenPanel, prompt: &str) -> Option<PathBuf> {
    panel.setAllowsMultipleSelection(false);
    panel.setPrompt(Some(&NSString::from_str(prompt)));
    if panel.runModal() != NSModalResponseOK {
        return None;
    }
    let url = panel.URLs().firstObject()?;
    url.path().map(|p| PathBuf::from(p.to_string()))
}

fn list_windows(mtm: MainThreadMarker, menu: &NSMenu) {
    // AppKit adds a hidden "Close All" item, so the list's start can't be a fixed count.
    let Some(anchor) = menu.itemWithTag(WINDOW_LIST) else {
        return;
    };
    let list_start = menu.indexOfItem(&anchor) + 1;
    while menu.numberOfItems() > list_start {
        menu.removeItemAtIndex(list_start);
    }
    let mut windows: Vec<(PathBuf, Retained<NSWindow>)> = STATE.with(|s| {
        let projects = s.project_windows.borrow();
        let terminals = s.terminal_windows.borrow();
        let files = s.file_windows.borrow();
        projects
            .iter()
            .map(|(path, w)| (path.clone(), w.window().retain()))
            .chain(
                terminals
                    .iter()
                    .map(|(key, w)| (key.0.clone(), w.window().retain())),
            )
            .chain(
                files
                    .iter()
                    .map(|(key, w)| (key.0.clone(), w.window().retain())),
            )
            .collect()
    });
    anchor.setHidden(windows.is_empty());
    windows.sort_by_key(|(_, w)| w.title().to_string());
    for (path, window) in windows {
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &window.title(),
                Some(sel!(makeKeyAndOrderFront:)),
                &NSString::new(),
            )
        };
        unsafe { item.setTarget(Some(&window)) };
        let color = PROJECT_COLORS[Project { path }.color_index()];
        if let Some(image) = style::dot_image(mtm, color, 8.0) {
            item.setImage(Some(&image));
            style::show_menu_image(&item);
        }
        menu.addItem(&item);
    }
}

fn main_menu(mtm: MainThreadMarker) -> (Retained<NSMenu>, Retained<NSMenu>) {
    let bar = NSMenu::new(mtm);
    let mut window_menu = None;
    for (title, items) in [
        (
            "Lookout",
            &[
                (
                    "About Lookout",
                    "",
                    Some(sel!(orderFrontStandardAboutPanel:)),
                ),
                ("", "", None),
                ("Settings…", ",", Some(sel!(showSettings:))),
                (
                    "Change Project List Location…",
                    "",
                    Some(sel!(changeListLocation:)),
                ),
                ("", "", None),
                ("Quit Lookout", "q", Some(sel!(terminate:))),
            ][..],
        ),
        (
            "File",
            &[
                ("Open Project…", "o", Some(sel!(openProjectFolder:))),
                ("Projects…", "⇧0", Some(sel!(showProjects:))),
                ("", "", None),
                ("Duplicate", "d", Some(sel!(duplicate:))),
                ("Move to Trash", "\u{8}", Some(sel!(trashSelected:))),
            ][..],
        ),
        (
            "Edit",
            &[
                ("Undo", "z", Some(sel!(undo:))),
                ("Redo", "⇧z", Some(sel!(redo:))),
                ("", "", None),
                ("Cut", "x", Some(sel!(cut:))),
                ("Copy", "c", Some(sel!(copy:))),
                ("Paste", "v", Some(sel!(paste:))),
                ("Move Item Here", "⌥v", Some(sel!(moveItemHere:))),
                ("Select All", "a", Some(sel!(selectAll:))),
            ][..],
        ),
        (
            "View",
            &[
                ("Changes", "1", Some(sel!(showChanges:))),
                ("Refresh", "r", Some(sel!(refresh:))),
                ("", "", None),
                ("Bigger", "+", Some(sel!(makeTextLarger:))),
                ("Smaller", "-", Some(sel!(makeTextSmaller:))),
                ("Actual Size", "0", Some(sel!(makeTextStandardSize:))),
                ("", "", None),
                ("Auto Talk", "", Some(sel!(toggleAutoTalk:))),
                ("", "", None),
                (
                    "Customize Toolbar…",
                    "",
                    Some(sel!(runToolbarCustomizationPalette:)),
                ),
            ][..],
        ),
        (
            "Window",
            &[
                ("Minimize", "m", Some(sel!(performMiniaturize:))),
                ("Close", "w", Some(sel!(performClose:))),
                ("", "", None),
            ][..],
        ),
    ] {
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(title));
        for &(name, key, action) in items {
            let item = match action {
                None => NSMenuItem::separatorItem(mtm),
                Some(action) => {
                    let shift = key.strip_prefix('⇧');
                    let option = key.strip_prefix('⌥');
                    let item = unsafe {
                        NSMenuItem::initWithTitle_action_keyEquivalent(
                            NSMenuItem::alloc(mtm),
                            &NSString::from_str(name),
                            Some(action),
                            &NSString::from_str(shift.or(option).unwrap_or(key)),
                        )
                    };
                    if shift.is_some() {
                        item.setKeyEquivalentModifierMask(
                            NSEventModifierFlags::Command | NSEventModifierFlags::Shift,
                        );
                    }
                    // An ⌥ item shows in place of the one before it while ⌥ is held.
                    if option.is_some() {
                        item.setKeyEquivalentModifierMask(
                            NSEventModifierFlags::Command | NSEventModifierFlags::Option,
                        );
                        item.setAlternate(true);
                    }
                    item
                }
            };
            menu.addItem(&item);
        }
        let holder = NSMenuItem::new(mtm);
        holder.setSubmenu(Some(&menu));
        bar.addItem(&holder);
        if title == "Window" {
            if let Some(last) = menu.itemArray().lastObject() {
                last.setTag(WINDOW_LIST);
            }
            window_menu = Some(menu);
        }
    }
    (bar, window_menu.expect("the Window menu is in the list"))
}
