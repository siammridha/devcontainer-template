use std::time::Instant;

use objc2::{DefinedClass, MainThreadOnly};
use objc2_foundation::{NSString, NSUserDefaults};
use objc2_quick_look_ui::QLPreviewPanel;

use lookout::file_nav::{self, Key, Left, Sel};
use lookout::tree::{FileRow, Kind};

use super::file_list;
use super::file_window::View;
use super::project_window::{ProjectWindow, list_dir};

impl ProjectWindow {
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
