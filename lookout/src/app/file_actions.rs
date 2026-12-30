use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

use block2::RcBlock;
use dispatch2::{DispatchQueue, MainThreadBound};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyClass, AnyObject, NSObject, ProtocolObject};
use objc2::{
    ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertThirdButtonReturn, NSBeep, NSControlStateValueOn,
    NSModalResponse, NSPasteboard, NSPasteboardURLReadingFileURLsOnlyKey, NSPasteboardWriting,
};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString, NSURL, NSUserDefaults};
use objc2_quick_look_ui::QLPreviewPanel;

use lookout::file_nav::{self, Key, Left, Sel};
use lookout::file_ops::{self, Clash, Disk, Done, Next, Step, Transfer, Verb};
use lookout::tree::{self, FileRow, Kind};

use super::disk::MacDisk;
use super::file_list::{self, PendingDrop};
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

    /// Ends an open name field, keeping its rename a separate undo step from the action that follows.
    pub(super) fn end_rename(&self) {
        let ivars = self.ivars();
        let list = ivars.file_list.borrow().clone();
        if let Some(list) = list {
            list.end_rename();
        }
        let undo = &ivars.undo;
        // NSUndoManager makes one undo step of everything recorded in one event.
        if undo.groupingLevel() == 1 {
            undo.endUndoGrouping();
            undo.beginUndoGrouping();
        }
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
                        Kind::File { .. } => {
                            if !self.open_media(&row.path) {
                                self.open_file(&row.path, View::File, None);
                            }
                        }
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

    pub(super) fn boxed(&self, paths: Vec<String>, toggle: bool) {
        let ivars = self.ivars();
        let selection = {
            let mut base = ivars.box_base.borrow_mut();
            let before = base.get_or_insert_with(|| ivars.selection.borrow().clone());
            file_nav::box_pick(before, &paths, toggle)
        };
        ivars.anchor.replace(selection.first().cloned());
        ivars.selected_path.replace(selection.last().cloned());
        ivars.selection.replace(selection);
        self.show_selected_view();
        self.quick_look_follow();
    }

    pub(super) fn drag_began(&self, paths: Vec<String>) {
        let ivars = self.ivars();
        let dragged: HashSet<&String> = paths.iter().collect();
        let carried = tree::outermost(&ivars.selection.borrow());
        if dragged == carried.iter().collect::<HashSet<_>>() {
            return;
        }
        ivars.anchor.replace(paths.first().cloned());
        ivars.selected_path.replace(paths.last().cloned());
        ivars.selection.replace(paths);
        self.show_selected_view();
        self.quick_look_follow();
    }

    pub(super) fn dragged_to_trash(&self, dragged: Vec<String>) {
        self.close_sprung(None);
        self.trash_items(&dragged);
    }

    pub(super) fn drag_ended(&self) {
        self.close_sprung(None);
        self.read_git();
    }

    pub(super) fn spring_open(&self, folder: String) {
        let ivars = self.ivars();
        ivars.expanded.borrow_mut().insert(folder.clone());
        ivars.sprung.borrow_mut().push(folder);
        let list = ivars.file_list.borrow().clone();
        if let Some(list) = list {
            list.spring(|| self.show_selected_view());
        }
    }

    pub(super) fn close_sprung(&self, drop_dir: Option<&str>) {
        let ivars = self.ivars();
        let sprung = ivars.sprung.take();
        if sprung.is_empty() {
            return;
        }
        {
            let mut expanded = ivars.expanded.borrow_mut();
            for folder in file_nav::spring_close(&sprung, drop_dir) {
                expanded.remove(&folder);
            }
        }
        self.show_selected_view();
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

    /// Empty ends the cut.
    pub(super) fn mark_cut(&self, paths: Vec<PathBuf>) {
        let cut = &self.ivars().cut;
        if *cut.borrow() != paths {
            cut.replace(paths);
            self.show_selected_view();
        }
    }

    pub(super) fn cut_files(&self, paths: &[String]) {
        self.copy_files(paths);
        let root = &self.ivars().project.path;
        self.mark_cut(
            tree::outermost(paths)
                .iter()
                .map(|p| root.join(p))
                .collect(),
        );
    }

    pub(super) fn copy_files(&self, paths: &[String]) {
        self.mark_cut(Vec::new());
        let root = &self.ivars().project.path;
        let urls: Vec<Retained<NSURL>> = tree::outermost(paths)
            .iter()
            .map(|p| NSURL::fileURLWithPath(&NSString::from_str(&root.join(p).to_string_lossy())))
            .collect();
        let objects: Vec<&ProtocolObject<dyn NSPasteboardWriting>> = urls
            .iter()
            .map(|u| ProtocolObject::from_ref(&**u))
            .collect();
        let board = NSPasteboard::generalPasteboard();
        board.clearContents();
        board.writeObjects(&NSArray::from_slice(&objects));
    }

    /// The selected folder, the selected file's folder, or the top folder ("").
    pub(super) fn selected_dir(&self) -> String {
        let ivars = self.ivars();
        let selected = ivars.selected_path.borrow();
        let is_folder = selected
            .as_ref()
            .is_some_and(|p| ivars.project.path.join(p).is_dir());
        tree::new_item_dir(selected.as_deref(), is_folder).to_string()
    }

    pub(super) fn paste_files(&self, copy: bool, dir: &str) {
        let ivars = self.ivars();
        let into = ivars.project.path.join(dir);
        let cut = ivars.cut.borrow().clone();
        if !cut.is_empty() {
            return self.paste_cut(cut, into);
        }
        let items = pasted_files()
            .into_iter()
            .map(|src| (src, into.clone()))
            .collect();
        let verb = if copy { Verb::Copy } else { Verb::Move };
        self.start_transfer(Transfer::new(items, copy, verb));
    }

    fn paste_cut(&self, cut: Vec<PathBuf>, into: PathBuf) {
        // A busy transfer would drop these items while the cut still ended.
        if self.ivars().transfer.borrow().is_some() {
            return NSBeep();
        }
        self.mark_cut(Vec::new());
        let (items, missing): (Vec<PathBuf>, Vec<PathBuf>) =
            cut.into_iter().partition(|p| p.symlink_metadata().is_ok());
        if !missing.is_empty() {
            let names: Vec<String> = missing
                .iter()
                .map(|p| {
                    p.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                })
                .collect();
            let why = if names.len() == 1 {
                "It was renamed or deleted after Cut."
            } else {
                "They were renamed or deleted after Cut."
            };
            self.toast(
                Tone::Error,
                &format!("Couldn't move {}", names.join(", ")),
                why,
            );
        }
        let items = items.into_iter().map(|src| (src, into.clone())).collect();
        self.start_transfer(Transfer::new(items, false, Verb::Move));
    }

    pub(super) fn new_folder_with(&self, paths: &[String]) {
        let ivars = self.ivars();
        self.end_rename();
        let paths = tree::outermost(paths);
        let Some(first) = paths.first() else {
            return;
        };
        let root = &ivars.project.path;
        let parent = file_nav::parent(first).unwrap_or("");
        let name = tree::free_name(tree::WITH_ITEMS, |n| root.join(parent).join(n).exists());
        let made = if parent.is_empty() {
            name.clone()
        } else {
            format!("{parent}/{name}")
        };
        let folder = root.join(&made);
        if let Err(e) = std::fs::create_dir(&folder) {
            return self.toast(
                Tone::Error,
                &format!("Couldn't create {name}"),
                &e.to_string(),
            );
        }
        let mut done = vec![Done::Made {
            path: folder.clone(),
        }];
        for path in &paths {
            let item = path.rsplit('/').next().unwrap_or(path);
            let (from, to) = (root.join(path), folder.join(item));
            match MacDisk.move_item(&from, &to) {
                Ok(()) => done.push(Done::Moved { from, to }),
                Err(e) => self.toast(Tone::Error, &format!("Couldn't move {item}"), &e),
            }
        }
        let step = Step {
            name: file_ops::action_name(Verb::NewFolderWithItems, &[]),
            done,
        };
        self.select_one(Some(made.clone()));
        ivars.to_rename.replace(Some(made));
        self.applied(&step);
        self.record(step);
    }

    pub(super) fn duplicate_files(&self, paths: &[String]) {
        let root = &self.ivars().project.path;
        let items = tree::outermost(paths)
            .iter()
            .map(|p| (root.join(p), root.join(file_nav::parent(p).unwrap_or(""))))
            .collect();
        self.start_transfer(Transfer::new(items, true, Verb::Duplicate));
    }

    pub(super) fn dropped(&self, drop: PendingDrop) {
        let ivars = self.ivars();
        self.end_rename();
        self.close_sprung(Some(&drop.into));
        for (name, e) in &drop.errors {
            self.toast(Tone::Error, &format!("Couldn't receive {name}"), e);
        }
        if drop.items.is_empty() {
            return;
        }
        let into = ivars.project.path.join(&drop.into);
        let paths: Vec<String> = drop
            .items
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        let items = tree::outermost(&paths)
            .into_iter()
            .map(|src| (PathBuf::from(src), into.clone()))
            .collect();
        if ivars.transfer.borrow().is_none() {
            ivars.drop_folder.replace(drop.folder);
        }
        let verb = if drop.copy { Verb::Copy } else { Verb::Move };
        self.start_transfer(Transfer::new(items, drop.copy, verb));
    }

    pub(super) fn start_transfer(&self, t: Transfer) {
        let slot = &self.ivars().transfer;
        if slot.borrow().is_some() {
            return NSBeep();
        }
        slot.replace(Some(t));
        self.go_on();
    }

    fn go_on(&self) {
        let ivars = self.ivars();
        let Some(mut t) = ivars.transfer.take() else {
            return;
        };
        match t.run(&MacDisk) {
            Next::Clash { name, copy, many } => {
                ivars.transfer.replace(Some(t));
                self.ask(&name, copy, many);
            }
            Next::Done {
                step,
                placed,
                errors,
            } => {
                drop(ivars.drop_folder.take());
                if let Some(step) = step {
                    let root = &ivars.project.path;
                    let picked: Vec<String> = placed
                        .iter()
                        .filter_map(|p| p.strip_prefix(root).ok())
                        .map(|p| p.to_string_lossy().into_owned())
                        .filter(|p| !p.is_empty())
                        .collect();
                    for path in &picked {
                        self.open_to(file_nav::parent(path).unwrap_or(""));
                    }
                    if !picked.is_empty() {
                        ivars.anchor.replace(picked.first().cloned());
                        ivars.selected_path.replace(picked.last().cloned());
                        ivars.selection.replace(picked);
                    }
                    self.applied(&step);
                    self.record(step);
                }
                let what = if t.copies() { "copy" } else { "move" };
                for (name, e) in errors {
                    self.toast(Tone::Error, &format!("Couldn't {what} {name}"), &e);
                }
            }
        }
    }

    fn ask(&self, name: &str, copy: bool, many: bool) {
        let alert = NSAlert::new(self.mtm());
        let verb = if copy { "copying" } else { "moving" };
        alert.setMessageText(&NSString::from_str(&format!(
            "An item named “{name}” already exists in this location. Do you want to replace it with the one you're {verb}?"
        )));
        for title in ["Replace", "Stop", "Keep Both"] {
            alert.addButtonWithTitle(&NSString::from_str(title));
        }
        alert.setShowsSuppressionButton(many);
        let check = alert.suppressionButton();
        if let Some(check) = &check {
            check.setTitle(&NSString::from_str("Apply to all"));
        }
        let weak = Weak::new(self);
        let answered = RcBlock::new(move |response: NSModalResponse| {
            let Some(this) = weak.load() else {
                return;
            };
            let clash = match response {
                r if r == NSAlertFirstButtonReturn => Clash::Replace,
                r if r == NSAlertThirdButtonReturn => Clash::KeepBoth,
                _ => Clash::Stop,
            };
            let all = check
                .as_ref()
                .is_some_and(|c| c.state() == NSControlStateValueOn);
            if let Some(t) = this.ivars().transfer.borrow_mut().as_mut() {
                t.answer(clash, all);
            }
            // The next sheet can only begin once this one has fully ended.
            let window = MainThreadBound::new(Weak::new(&*this), this.mtm());
            DispatchQueue::main().exec_async(move || {
                let mtm = MainThreadMarker::new().expect("the main queue runs on the main thread");
                if let Some(this) = window.into_inner(mtm).load() {
                    this.go_on();
                }
            });
        });
        alert.beginSheetModalForWindow_completionHandler(self.window(), Some(&answered));
    }
}

pub(super) fn can_paste_files() -> bool {
    let (classes, options) = file_url_reading();
    unsafe {
        NSPasteboard::generalPasteboard().canReadObjectForClasses_options(&classes, Some(&options))
    }
}

fn pasted_files() -> Vec<PathBuf> {
    file_urls(&NSPasteboard::generalPasteboard())
}

pub(super) fn file_urls(board: &NSPasteboard) -> Vec<PathBuf> {
    let (classes, options) = file_url_reading();
    let read = unsafe { board.readObjectsForClasses_options(&classes, Some(&options)) };
    read.map(|objects| {
        objects
            .iter()
            .filter_map(|o| o.downcast::<NSURL>().ok()?.path())
            .map(|p| PathBuf::from(p.to_string()))
            .collect()
    })
    .unwrap_or_default()
}

fn file_url_reading() -> (
    Retained<NSArray<AnyClass>>,
    Retained<NSDictionary<NSString, AnyObject>>,
) {
    let classes = NSArray::from_slice(&[NSURL::class()]);
    let yes = NSNumber::new_bool(true);
    let keys = [unsafe { NSPasteboardURLReadingFileURLsOnlyKey }];
    let values: [&AnyObject; 1] = [yes.as_ref()];
    (classes, NSDictionary::from_slices(&keys, &values))
}
