mod file_list;
mod file_window;
mod history_view;
mod list_view;
mod project_window;
mod projects_window;
mod style;
mod terminal_window;
mod watch;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use dispatch2::{DispatchQueue, MainThreadBound};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAlert, NSAppearance, NSAppearanceNameDarkAqua, NSApplication, NSApplicationActivationPolicy,
    NSApplicationDelegate, NSMenu, NSMenuItem, NSModalResponseOK, NSOpenPanel,
};
use objc2_foundation::{NSNotification, NSPoint, NSSize, NSString, NSUserDefaults};

use lookout::container::Cmd;
use lookout::env::{child_path, login_shell_path};
use lookout::git::Status;
use lookout::projects::{self, Project};

use file_window::{FileWindow, View};
use project_window::ProjectWindow;
use projects_window::ProjectsWindow;
use terminal_window::{Key, TerminalWindow};

const LIST_FOLDER_KEY: &str = "ProjectListFolder";

#[derive(Default)]
struct State {
    list_folder: RefCell<PathBuf>,
    list_unreadable: Cell<bool>,
    projects: RefCell<Vec<Project>>,
    projects_window: RefCell<Option<Retained<ProjectsWindow>>>,
    project_windows: RefCell<HashMap<PathBuf, Retained<ProjectWindow>>>,
    terminal_windows: RefCell<HashMap<Key, Retained<TerminalWindow>>>,
    last_terminal_top_left: Cell<Option<NSPoint>>,
    file_windows: RefCell<HashMap<file_window::Key, Retained<FileWindow>>>,
    file_cascade: Cell<Option<(NSPoint, usize)>>,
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

    impl Delegate {
        #[unsafe(method(showProjects:))]
        fn show_projects_action(&self, _sender: Option<&AnyObject>) {
            show_projects(self.mtm());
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
                Err(e) => alert(mtm, "Could not use that folder for the project list", &e),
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
    if let Some(image) = style::dock_image(mtm) {
        unsafe { app.setApplicationIconImage(Some(&image)) };
    }

    load_project_list(mtm, &home);

    let delegate = Delegate::new(mtm);
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    let (bar, window_menu) = main_menu(mtm);
    app.setMainMenu(Some(&bar));
    app.setWindowsMenu(Some(&window_menu));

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
        alert(mtm, "Could not read the project list", e);
    }
    STATE.with(|s| {
        s.list_unreadable.set(loaded.is_err());
        *s.list_folder.borrow_mut() = folder;
        *s.projects.borrow_mut() = loaded.unwrap_or_default();
    });
}

pub fn project_list() -> Vec<Project> {
    STATE.with(|s| s.projects.borrow().clone())
}

pub fn update_project_list(mtm: MainThreadMarker, change: impl FnOnce(&mut Vec<Project>)) {
    if STATE.with(|s| s.list_unreadable.get()) {
        alert(
            mtm,
            "The project list could not be read at launch",
            "Lookout will not overwrite it. Fix the file and reopen Lookout, or choose Lookout > Change Project List Location….",
        );
        return;
    }
    let (folder, list) = STATE.with(|s| {
        change(&mut s.projects.borrow_mut());
        (s.list_folder.borrow().clone(), s.projects.borrow().clone())
    });
    if let Err(e) = projects::save(&folder, &list) {
        alert(mtm, "Could not save the project list", &e);
    }
    reload_projects_window();
}

fn reload_projects_window() {
    if let Some(w) = STATE.with(|s| s.projects_window.borrow().clone()) {
        w.reload();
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

pub fn open_project(mtm: MainThreadMarker, project: &Project) {
    let existing = STATE.with(|s| s.project_windows.borrow().get(&project.path).cloned());
    let window = existing.unwrap_or_else(|| {
        let w = ProjectWindow::new(mtm, project.clone());
        STATE.with(|s| {
            s.project_windows
                .borrow_mut()
                .insert(project.path.clone(), w.clone())
        });
        w
    });
    window.show();
}

pub fn project_window_closed(path: &Path) {
    let path = path.to_path_buf();
    later(move || {
        STATE.with(|s| s.project_windows.borrow_mut().remove(&path));
    });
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
    let title = format!("{}: {session} — abduco — {command}", project.name());
    let size = NSSize::new(640.0, if claude { 460.0 } else { 430.0 });
    match TerminalWindow::new(mtm, key.clone(), &title, size, attach) {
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
        Err(e) => alert(mtm, "Could not open the terminal", &e),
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
        terminals_changed(&key.0);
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
    let diff = view != View::File;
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
}

fn file_window_closed(mtm: MainThreadMarker, key: &file_window::Key) {
    let window = STATE.with(|s| s.file_windows.borrow_mut().remove(key));
    let window = MainThreadBound::new(window, mtm);
    later(move || drop(window));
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
    }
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

pub fn alert(mtm: MainThreadMarker, message: &str, info: &str) {
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(message));
    alert.setInformativeText(&NSString::from_str(info));
    alert.runModal();
}

pub fn choose_folder(mtm: MainThreadMarker, prompt: &str) -> Option<PathBuf> {
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseFiles(false);
    panel.setCanChooseDirectories(true);
    panel.setAllowsMultipleSelection(false);
    panel.setCanCreateDirectories(true);
    panel.setPrompt(Some(&NSString::from_str(prompt)));
    if panel.runModal() != NSModalResponseOK {
        return None;
    }
    let url = panel.URLs().firstObject()?;
    url.path().map(|p| PathBuf::from(p.to_string()))
}

fn main_menu(mtm: MainThreadMarker) -> (Retained<NSMenu>, Retained<NSMenu>) {
    let bar = NSMenu::new(mtm);
    let mut window_menu = None;
    for (title, items) in [
        (
            "Lookout",
            &[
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
            "Edit",
            &[
                ("Cut", "x", Some(sel!(cut:))),
                ("Copy", "c", Some(sel!(copy:))),
                ("Paste", "v", Some(sel!(paste:))),
                ("Select All", "a", Some(sel!(selectAll:))),
            ][..],
        ),
        (
            "View",
            &[
                ("Changes", "1", Some(sel!(showChanges:))),
                ("History", "2", Some(sel!(showHistory:))),
                ("Refresh", "r", Some(sel!(refresh:))),
            ][..],
        ),
        (
            "Window",
            &[
                ("Minimize", "m", Some(sel!(performMiniaturize:))),
                ("Close", "w", Some(sel!(performClose:))),
                ("", "", None),
                ("Projects", "0", Some(sel!(showProjects:))),
            ][..],
        ),
    ] {
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(title));
        for &(name, key, action) in items {
            let item = match action {
                None => NSMenuItem::separatorItem(mtm),
                Some(action) => unsafe {
                    NSMenuItem::initWithTitle_action_keyEquivalent(
                        NSMenuItem::alloc(mtm),
                        &NSString::from_str(name),
                        Some(action),
                        &NSString::from_str(key),
                    )
                },
            };
            menu.addItem(&item);
        }
        let holder = NSMenuItem::new(mtm);
        holder.setSubmenu(Some(&menu));
        bar.addItem(&holder);
        if title == "Window" {
            window_menu = Some(menu);
        }
    }
    (bar, window_menu.expect("the Window menu is in the list"))
}
