use std::cell::RefCell;
use std::collections::HashSet;
use std::path::Path;
use std::time::Instant;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_foundation::{NSString, NSUserDefaults};
use objc2_quick_look_ui::QLPreviewPanel;

use lookout::file_nav::{self, Key, Left, Sel};
use lookout::file_ops::{self, Done, Step};
use lookout::tree::{self, FileRow, Kind};

use super::disk::MacDisk;
use super::file_list;
use super::file_window::View;
use super::project_window::{ProjectWindow, list_dir};
use super::toast::Tone;

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutUndoStep"]
    #[ivars = RefCell<Option<Step>>]
    pub struct UndoStep;
);

impl UndoStep {
    fn new(mtm: MainThreadMarker, step: Step) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(RefCell::new(Some(step)));
        unsafe { msg_send![super(this), init] }
    }
}

impl ProjectWindow {
    pub(super) fn record(&self, step: Step) {
        let undo = &self.ivars().undo;
        let name = NSString::from_str(&step.name);
        let entry = UndoStep::new(self.mtm(), step);
        let object: &AnyObject = &entry;
        unsafe {
            undo.registerUndoWithTarget_selector_object(self, sel!(undoFileStep:), Some(object))
        };
        undo.setActionName(&name);
    }

    pub(super) fn undo_file_step(&self, entry: &UndoStep) {
        let Some(step) = entry.ivars().take() else {
            return;
        };
        match file_ops::reverse(&step, &MacDisk) {
            Ok(inverse) => {
                self.applied(&inverse);
                self.record(inverse);
            }
            Err(e) => {
                let what = if self.ivars().undo.isRedoing() {
                    "redo"
                } else {
                    "undo"
                };
                self.toast(Tone::Error, &format!("Couldn't {what} {}", step.name), &e);
            }
        }
    }

    pub(super) fn paths_moved(&self, old: &str, new: &str) {
        let ivars = self.ivars();
        let moved =
            |path: &str| tree::moved_path(path, old, new).unwrap_or_else(|| path.to_string());
        for folder in ivars.new_folders.borrow_mut().iter_mut() {
            *folder = moved(folder);
        }
        let expanded: HashSet<String> = ivars.expanded.borrow().iter().map(|p| moved(p)).collect();
        ivars.expanded.replace(expanded);
        let selected = ivars.selected_path.borrow().as_deref().map(moved);
        ivars.selected_path.replace(selected);
        let selection = ivars.selection.borrow().iter().map(|p| moved(p)).collect();
        ivars.selection.replace(selection);
        let anchor = ivars.anchor.borrow().as_deref().map(moved);
        ivars.anchor.replace(anchor);
    }

    pub(super) fn open_to(&self, dir: &str) {
        let mut expanded = self.ivars().expanded.borrow_mut();
        let mut open = dir;
        while !open.is_empty() {
            expanded.insert(open.to_string());
            open = open.rsplit_once('/').map_or("", |(parent, _)| parent);
        }
    }

    fn applied(&self, step: &Step) {
        let ivars = self.ivars();
        let root = &ivars.project.path;
        let inside = |path: &Path| {
            let rel = path.strip_prefix(root).ok()?.to_string_lossy().into_owned();
            (!rel.is_empty()).then_some(rel)
        };
        for done in &step.done {
            let arrived = match done {
                Done::Moved { from, to } => {
                    if let (Some(old), Some(new)) = (inside(from), inside(to)) {
                        self.paths_moved(&old, &new);
                    }
                    to
                }
                Done::Made { path } => path,
                Done::Unmade { .. } => continue,
            };
            if arrived.is_dir()
                && let Some(folder) = inside(arrived)
            {
                let mut folders = ivars.new_folders.borrow_mut();
                if !folders.contains(&folder) {
                    folders.push(folder);
                }
            }
        }
        let gone = |path: &String| std::fs::symlink_metadata(root.join(path)).is_err();
        ivars.selection.borrow_mut().retain(|p| !gone(p));
        for slot in [&ivars.selected_path, &ivars.anchor] {
            slot.borrow_mut().take_if(|p| gone(p));
        }
        self.show_selected_view();
        self.quick_look_follow();
        self.read_git();
    }

    pub(super) fn files_key(&self, key: Key) {
        let ivars = self.ivars();
        let Some(list) = ivars.file_list.borrow().clone() else {
            return;
        };
        let rows: Vec<FileRow> = (0..).map_while(|i| list.row(i)).collect();
        let selection = ivars.selection.borrow().clone();
        let cursor = ivars.selected_path.borrow().clone();
        let picked = |row: &&FileRow| selection.contains(&row.path);
        match key {
            Key::Up | Key::Down | Key::ExtendUp | Key::ExtendDown => {
                let sel = Sel {
                    selection: selection.clone(),
                    anchor: ivars.anchor.borrow().clone(),
                    cursor,
                };
                let down = matches!(key, Key::Down | Key::ExtendDown);
                let extend = matches!(key, Key::ExtendUp | Key::ExtendDown);
                let next = file_nav::step(&list.paths(), &sel, down, extend);
                ivars.selection.replace(next.selection);
                ivars.anchor.replace(next.anchor);
                ivars.selected_path.replace(next.cursor);
            }
            Key::Right => {
                let folders = file_nav::right(&rows, &selection);
                ivars.expanded.borrow_mut().extend(folders);
            }
            Key::Left => match file_nav::left(&rows, &selection, cursor.as_deref()) {
                Left::Close(folders) => {
                    let mut expanded = ivars.expanded.borrow_mut();
                    for folder in &folders {
                        expanded.remove(folder);
                    }
                }
                Left::Select(folder) => self.select_one(Some(folder)),
                Left::Nothing => {}
            },
            Key::OpenAll => {
                let root = &ivars.project.path;
                let read_dir = |path: &str| list_dir(&root.join(path));
                let folders: Vec<String> = rows
                    .iter()
                    .filter(picked)
                    .filter(|r| matches!(r.kind, Kind::Folder { .. }))
                    .flat_map(|r| {
                        file_nav::folders_inside(&r.path, &read_dir, super::show_hidden())
                    })
                    .collect();
                ivars.expanded.borrow_mut().extend(folders);
            }
            Key::Rename => {
                if let [only] = selection.as_slice() {
                    ivars.to_rename.replace(Some(only.clone()));
                }
            }
            Key::Open => {
                for row in rows.iter().filter(picked) {
                    match row.kind {
                        Kind::File { .. } => self.open_file(&row.path, View::File, None),
                        Kind::Folder { .. } => {
                            ivars.expanded.borrow_mut().insert(row.path.clone());
                        }
                    }
                }
            }
            Key::Parent => {
                if let Some(folder) = cursor.as_deref().and_then(file_nav::parent) {
                    self.select_one(Some(folder.to_string()));
                }
            }
            Key::Type(ch) => {
                let now = Instant::now();
                let typed = {
                    let (before, last) = &*ivars.typed.borrow();
                    file_nav::typed(before, *last, now, ch)
                };
                if let Some(path) = file_nav::type_select(&rows, &typed) {
                    self.select_one(Some(path));
                }
                ivars.typed.replace((typed, Some(now)));
            }
            Key::ToggleHidden => {
                NSUserDefaults::standardUserDefaults().setBool_forKey(
                    !super::show_hidden(),
                    &NSString::from_str(super::SHOW_HIDDEN_KEY),
                );
                super::hidden_changed();
            }
            Key::QuickLook => match file_list::quick_look_shown(self.mtm()) {
                Some(panel) => panel.orderOut(None),
                None if !selection.is_empty() => {
                    if let Some(panel) = unsafe { QLPreviewPanel::sharedPreviewPanel(self.mtm()) } {
                        panel.makeKeyAndOrderFront(None);
                    }
                }
                None => {}
            },
        }
        self.show_selected_view();
        self.quick_look_follow();
        let list = ivars.file_list.borrow().clone();
        let cursor = ivars.selected_path.borrow().clone();
        if let (Some(list), Some(cursor)) = (list, cursor) {
            list.reveal(&cursor);
        }
    }

    pub(super) fn select_all(&self) {
        let ivars = self.ivars();
        let Some(list) = ivars.file_list.borrow().clone() else {
            return;
        };
        let paths = list.paths();
        ivars.anchor.replace(paths.first().cloned());
        ivars.selected_path.replace(paths.last().cloned());
        ivars.selection.replace(paths);
        self.show_selected_view();
        self.quick_look_follow();
    }

    pub(super) fn quick_look_follow(&self) {
        let Some(panel) = file_list::quick_look_shown(self.mtm()) else {
            return;
        };
        if self.ivars().selection.borrow().is_empty() {
            panel.orderOut(None);
        } else {
            unsafe { panel.reloadData() };
        }
    }
}
