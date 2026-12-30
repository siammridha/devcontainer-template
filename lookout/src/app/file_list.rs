use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::rc::Rc;
use std::time::SystemTime;

use block2::RcBlock;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{
    AnyThread, ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    sel,
};
use objc2_app_kit::{
    NSAccessibility, NSColor, NSControl, NSControlTextEditingDelegate, NSDragOperation,
    NSDraggingInfo, NSDraggingSession, NSEvent, NSEventModifierFlags, NSEventType,
    NSFilePromiseReceiver, NSFocusRingType, NSFont, NSFontAttributeName, NSFontDescriptor,
    NSFontWeightBold, NSForegroundColorAttributeName, NSLayoutConstraintOrientation, NSMenu,
    NSMenuItem, NSPasteboardTypeFileURL, NSPasteboardWriting, NSRectFill, NSResponder,
    NSScrollView, NSStrikethroughStyleAttributeName, NSTableColumn, NSTableColumnResizingOptions,
    NSTableView, NSTableViewDataSource, NSTableViewDelegate,
    NSTableViewDraggingDestinationFeedbackStyle, NSTableViewDropOperation,
    NSTableViewGridLineStyle, NSTableViewSelectionHighlightStyle, NSTableViewStyle,
    NSTextAlignment, NSTextField, NSTextFieldDelegate, NSTextView, NSView,
    NSViewBoundsDidChangeNotification, NSWindowDelegate,
};
use objc2_foundation::{
    NSArray, NSAttributedString, NSAttributedStringKey, NSBundle, NSData, NSDictionary,
    NSEdgeInsets, NSError, NSIndexSet, NSMutableIndexSet, NSNotification, NSNotificationCenter,
    NSNumber, NSOperationQueue, NSPoint, NSRect, NSSize, NSString, NSURL, ns_string,
};
use objc2_quick_look_ui::{
    QLPreviewItem, QLPreviewPanel, QLPreviewPanelDataSource, QLPreviewPanelDelegate,
};

use lookout::file_nav::Key;
use lookout::file_ops;
use lookout::git::{self, Status};
use lookout::icons::Icon;
use lookout::menus::{Entry, Item};
use lookout::tree::{self, FileRow, Kind};

use super::file_actions::file_urls;
use super::files_table::FilesTable;
use super::style::{
    ButtonStyle, DIM, GIT_ADDED, GIT_CONFLICT, GIT_DELETED, GIT_IGNORED, GIT_MODIFIED,
    GIT_UNTRACKED, GREEN, GlassButtonSpec, Icon as StyleIcon, RED, Rgba, SEL, VS_FOREGROUND, WHITE,
    add, at_most, dot, eq, fill_width, glass_icon_button, hex, panel, press_row, shrinks, size,
    text, track_hover,
};
use super::{in_background, list_view};

const ROW_HEIGHT: f64 = 26.0;
const GAP: f64 = 6.0;
// The width of a space in 12 pt SF Mono, between `+n` and `−n`.
const SPACE: f64 = 7.2;
const ICON_POINT: f64 = 14.0;
const CODICONS: &str = "codicon.ttf";
const CHEVRON_RIGHT: &str = "\u{eab6}";
const CHEVRON_DOWN: &str = "\u{eab4}";

#[link(name = "CoreText", kind = "framework")]
unsafe extern "C" {
    fn CTFontManagerCreateFontDescriptorsFromData(data: *const NSData) -> *mut NSArray;
}

fn icons_dir() -> Option<PathBuf> {
    let resources = NSBundle::mainBundle().resourcePath()?;
    Some(PathBuf::from(resources.to_string()).join("icons"))
}

thread_local! {
    static FONTS: RefCell<HashMap<String, Option<Retained<NSFontDescriptor>>>> = RefCell::default();
}

fn bundled_font(file: &str, point: f64) -> Option<Retained<NSFont>> {
    let descriptor = FONTS.with(|cache| {
        cache
            .borrow_mut()
            .entry(file.to_string())
            .or_insert_with(|| {
                let bytes = std::fs::read(icons_dir()?.join(file)).ok()?;
                let data = NSData::with_bytes(&bytes);
                let list = unsafe { CTFontManagerCreateFontDescriptorsFromData(&*data) };
                let list: Retained<NSArray<NSFontDescriptor>> =
                    unsafe { Retained::from_raw(list.cast())? };
                list.firstObject()
            })
            .clone()
    })?;
    NSFont::fontWithDescriptor_size(&descriptor, point)
}

fn icon_font(icon: &Icon) -> Option<Retained<NSFont>> {
    bundled_font(icon.font, ICON_POINT * icon.size as f64 / 100.0)
}

pub fn status_color(status: Status) -> u32 {
    match status {
        Status::Modified => GIT_MODIFIED,
        Status::Untracked => GIT_UNTRACKED,
        Status::Added => GIT_ADDED,
        Status::Deleted => GIT_DELETED,
        Status::Conflict => GIT_CONFLICT,
    }
}

pub struct CellIvars {
    hover: Cell<bool>,
    selected: bool,
    label: String,
    renaming: bool,
    /// Off for a commit's files and for the row being renamed.
    menu: bool,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutFileCell"]
    #[ivars = CellIvars]
    pub struct FileCell;

    impl FileCell {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let fill = if self.ivars().selected {
                hex(SEL)
            } else if self.ivars().hover.get() {
                hex(Rgba(WHITE, 0.06))
            } else {
                return;
            };
            fill.setFill();
            NSRectFill(self.bounds());
        }

        // Clicks must reach the table, which reports the clicked row to its action.
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> *mut NSView {
            let f = self.frame();
            let inside = point.x >= f.origin.x
                && point.x < f.origin.x + f.size.width
                && point.y >= f.origin.y
                && point.y < f.origin.y + f.size.height;
            if inside && self.ivars().renaming {
                let hit: *mut NSView = unsafe { msg_send![super(self), hitTest: point] };
                hit
            } else if inside {
                let view: &NSView = self;
                view as *const NSView as *mut NSView
            } else {
                std::ptr::null_mut()
            }
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            self.ivars().hover.set(true);
            self.setNeedsDisplay(true);
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.ivars().hover.set(false);
            self.setNeedsDisplay(true);
        }

        #[unsafe(method(isAccessibilityElement))]
        fn is_accessibility_element(&self) -> bool {
            true
        }

        #[unsafe(method_id(accessibilityRole))]
        fn accessibility_role(&self) -> Option<Retained<NSString>> {
            Some(NSString::from_str("AXButton"))
        }

        #[unsafe(method_id(accessibilityLabel))]
        fn accessibility_label(&self) -> Option<Retained<NSString>> {
            Some(NSString::from_str(&self.ivars().label))
        }

        #[unsafe(method_id(accessibilityValue))]
        fn accessibility_value(&self) -> Option<Retained<NSString>> {
            self.ivars().selected.then(|| NSString::from_str("selected"))
        }

        // The press reloads the table, which would remove this cell during its own call.
        #[unsafe(method(accessibilityPerformPress))]
        fn accessibility_perform_press(&self) -> bool {
            let _: () = unsafe {
                msg_send![self, performSelector: sel!(lookoutPress), withObject: None::<&AnyObject>, afterDelay: 0.0f64]
            };
            true
        }

        #[unsafe(method(lookoutPress))]
        fn lookout_press(&self) {
            press_row(self, self.mtm());
        }

        // The table's menu selects the clicked row, and the reload must not pop the menu from a removed cell.
        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, event: &NSEvent) {
            match self.table() {
                Some(table) => table.rightMouseDown(event),
                None => {
                    let _: () = unsafe { msg_send![super(self), rightMouseDown: event] };
                }
            }
        }

        // The menu tracks until it closes, so the accessibility call must return first.
        #[unsafe(method(accessibilityPerformShowMenu))]
        fn accessibility_perform_show_menu(&self) -> bool {
            let _: () = unsafe {
                msg_send![self, performSelector: sel!(lookoutMenu), withObject: None::<&AnyObject>, afterDelay: 0.0f64]
            };
            self.ivars().menu
        }

        #[unsafe(method(lookoutMenu))]
        fn lookout_menu(&self) {
            // -1 means the cell left the table before this delayed call ran.
            if let Some(table) = self.table()
                && let row = table.rowForView(self)
                && row >= 0
            {
                match table.downcast::<FilesTable>() {
                    Ok(files) => files.show_menu(row),
                    Err(table) => {
                        if let Ok(changes) = table.downcast::<ChangesTable>() {
                            changes.show_menu(row);
                        }
                    }
                }
            }
        }
    }
);

impl FileCell {
    fn table(&self) -> Option<Retained<NSTableView>> {
        if !self.ivars().menu {
            return None;
        }
        self.enclosingScrollView()?
            .documentView()?
            .downcast::<NSTableView>()
            .ok()
    }
}

define_class!(
    #[unsafe(super(NSTableView, NSControl, NSView, NSResponder))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutChangesTable"]
    pub struct ChangesTable;

    impl ChangesTable {
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            if event.modifierFlags().contains(NSEventModifierFlags::Control) {
                self.rightMouseDown(event);
            } else {
                let _: () = unsafe { msg_send![super(self), mouseDown: event] };
            }
        }

        #[unsafe(method_id(menuForEvent:))]
        fn menu_for_event(&self, event: &NSEvent) -> Option<Retained<NSMenu>> {
            let point = self.convertPoint_fromView(event.locationInWindow(), None);
            self.menu_at(self.rowAtPoint(point))
        }
    }
);

impl ChangesTable {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        unsafe { msg_send![Self::alloc(mtm), initWithFrame: NSRect::ZERO] }
    }

    fn menu_at(&self, row: isize) -> Option<Retained<NSMenu>> {
        let delegate = unsafe { self.delegate() }?;
        let object: &AnyObject = delegate.as_ref();
        let list = object.downcast_ref::<FileList>()?;
        let target = self.target()?;
        list.set_menu_row(Some(list.row(row)?));
        unsafe { msg_send![&*target, changesMenu: list] }
    }

    pub fn show_menu(&self, row: isize) {
        if let Some(menu) = self.menu_at(row) {
            let rect = self.rectOfRow(row);
            let at = NSPoint::new(rect.origin.x, rect.origin.y + rect.size.height);
            menu.popUpMenuPositioningItem_atLocation_inView(None, at, Some(self));
        }
    }
}

/// Each item sends `menuItem:` to `target`, with its `Item` as the tag.
pub fn build_menu(
    entries: &[Entry],
    target: &AnyObject,
    mtm: MainThreadMarker,
) -> Retained<NSMenu> {
    let menu = NSMenu::new(mtm);
    // Autoenabling asks the target's validateMenuItem:, which would turn greyed items back on.
    menu.setAutoenablesItems(false);
    for entry in entries {
        if entry.item == Item::Separator {
            menu.addItem(&NSMenuItem::separatorItem(mtm));
            continue;
        }
        let item = menu_item(entry.item.title(), sel!(menuItem:), target, mtm);
        item.setTag(entry.item as isize);
        item.setEnabled(entry.enabled);
        menu.addItem(&item);
    }
    menu
}

pub fn open_with_menu(
    lookout: bool,
    apps: &[(String, Retained<NSURL>)],
    target: &AnyObject,
    mtm: MainThreadMarker,
) -> Retained<NSMenu> {
    let menu = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);
    if lookout {
        let item = menu_item("Lookout", sel!(menuItem:), target, mtm);
        item.setTag(Item::Open as isize);
        menu.addItem(&item);
    }
    for (title, app) in apps {
        let item = menu_item(title, sel!(openWith:), target, mtm);
        let app: &AnyObject = app;
        unsafe { item.setRepresentedObject(Some(app)) };
        menu.addItem(&item);
    }
    if menu.numberOfItems() > 0 {
        menu.addItem(&NSMenuItem::separatorItem(mtm));
    }
    menu.addItem(&menu_item("Other…", sel!(openWith:), target, mtm));
    menu
}

fn menu_item(
    title: &str,
    action: Sel,
    target: &AnyObject,
    mtm: MainThreadMarker,
) -> Retained<NSMenuItem> {
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(title),
            Some(action),
            ns_string!(""),
        )
    };
    unsafe { item.setTarget(Some(target)) };
    item
}

fn struck(value: &str, font: &NSFont, color: &NSColor) -> Retained<NSAttributedString> {
    let one = NSNumber::new_isize(1);
    let keys: [&NSAttributedStringKey; 3] = unsafe {
        [
            NSFontAttributeName,
            NSForegroundColorAttributeName,
            NSStrikethroughStyleAttributeName,
        ]
    };
    let values: [&AnyObject; 3] = [font.as_ref(), color.as_ref(), one.as_ref()];
    let attributes = NSDictionary::from_slices(&keys, &values);
    unsafe {
        NSAttributedString::initWithString_attributes(
            NSAttributedString::alloc(),
            &NSString::from_str(value),
            Some(&attributes),
        )
    }
}

fn mono(point: f64, weight: f64) -> Retained<NSFont> {
    NSFont::monospacedSystemFontOfSize_weight(point, weight)
}

/// `area` starts the accessibility id: `<area>.file.<path>` or `<area>.folder.<path>`.
pub fn cell(
    mtm: MainThreadMarker,
    row: &FileRow,
    area: &str,
    flat: bool,
    selected: bool,
    rename: Option<&FileList>,
) -> Retained<FileCell> {
    let path = &row.path;
    let (label, id) = match &row.kind {
        Kind::Folder { .. } => (format!("Folder {path}"), format!("{area}.folder.{path}")),
        Kind::File { change } => (
            match change {
                Some(c) => format!("{path}, {}", c.status.word()),
                None => path.clone(),
            },
            format!("{area}.file.{path}"),
        ),
    };
    let this = FileCell::alloc(mtm).set_ivars(CellIvars {
        hover: Cell::new(false),
        selected,
        label,
        renaming: rename.is_some(),
        menu: area != "history" && rename.is_none(),
    });
    let view: Retained<FileCell> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
    view.setAccessibilityIdentifier(Some(&NSString::from_str(&id)));
    track_hover(&view);
    let middle = |v: &NSView| eq(&v.centerYAnchor(), &view.centerYAnchor(), 0.0);

    let mut left = view.leadingAnchor();
    let mut left_gap = if flat {
        12.0
    } else {
        10.0 + 14.0 * row.depth as f64
    };
    if !flat {
        let glyph = match row.kind {
            Kind::Folder { open: true, .. } => CHEVRON_DOWN,
            Kind::Folder { open: false, .. } => CHEVRON_RIGHT,
            Kind::File { .. } => "",
        };
        let chevron = match bundled_font(CODICONS, 16.0) {
            Some(font) => text(mtm, glyph, font, VS_FOREGROUND),
            None => text(mtm, "", NSFont::systemFontOfSize(13.0), VS_FOREGROUND),
        };
        chevron.setAlignment(NSTextAlignment::Center);
        add(&view, &chevron);
        chevron
            .widthAnchor()
            .constraintEqualToConstant(16.0)
            .setActive(true);
        eq(&chevron.leadingAnchor(), &left, left_gap);
        middle(&chevron);
        left = chevron.trailingAnchor();
        left_gap = GAP;
    }
    let change = match &row.kind {
        Kind::File { change } => change.as_ref(),
        Kind::Folder { .. } => None,
    };
    let status = match &row.kind {
        Kind::File { change } => change.as_ref().map(|c| c.status),
        Kind::Folder { status, .. } => *status,
    };
    let font = NSFont::boldSystemFontOfSize(13.0);
    let color = match status {
        Some(status) => status_color(status),
        None if row.ignored => GIT_IGNORED,
        None => VS_FOREGROUND,
    };
    let glyph = row
        .icon
        .as_ref()
        .and_then(|icon| Some((icon, icon_font(icon)?)));
    let icon = match glyph {
        Some((icon, font)) => text(
            mtm,
            &icon.glyph.to_string(),
            font,
            icon.color.unwrap_or(color),
        ),
        None => text(mtm, "", NSFont::systemFontOfSize(13.0), DIM),
    };
    icon.setAlignment(NSTextAlignment::Center);
    add(&view, &icon);
    icon.widthAnchor()
        .constraintEqualToConstant(16.0)
        .setActive(true);
    eq(&icon.leadingAnchor(), &left, left_gap);
    middle(&icon);

    let name = text(mtm, &row.name, font.clone(), color);
    if change.is_some_and(|c| c.status == Status::Deleted) {
        name.setAttributedStringValue(&struck(&row.name, &font, &hex(color)));
    }
    shrinks(&name);
    if let Some(list) = rename {
        name.setEditable(true);
        name.setBezeled(true);
        name.setDrawsBackground(true);
        name.setAccessibilityIdentifier(Some(ns_string!("files.rename")));
        name.setAccessibilityLabel(Some(ns_string!("Name")));
        unsafe { name.setDelegate(Some(ProtocolObject::from_ref(list))) };
    }
    add(&view, &name);
    eq(&name.leadingAnchor(), &icon.trailingAnchor(), GAP);
    middle(&name);

    let mut right = view.trailingAnchor();
    let mut right_gap = 10.0;
    let mut place = |item: &NSView, gap_before: f64| {
        add(&view, item);
        eq(&right, &item.trailingAnchor(), right_gap);
        middle(item);
        right = item.leadingAnchor();
        right_gap = gap_before;
    };
    if let Kind::Folder {
        status: Some(status),
        ..
    } = row.kind
    {
        place(&dot(mtm, status_color(status), 6.0), GAP);
    }
    if let Some(c) = change {
        let letter = text(
            mtm,
            c.status.letter(),
            mono(13.0, unsafe { NSFontWeightBold }),
            status_color(c.status),
        );
        letter.setAlignment(NSTextAlignment::Center);
        letter
            .widthAnchor()
            .constraintEqualToConstant(14.0)
            .setActive(true);
        place(&letter, GAP);
        if flat {
            if let Some(n) = c.removed.filter(|&n| n > 0) {
                place(&text(mtm, &format!("−{n}"), mono(12.0, 0.0), RED), SPACE);
            }
            if let Some(n) = c.added.filter(|&n| n > 0) {
                place(&text(mtm, &format!("+{n}"), mono(12.0, 0.0), GREEN), GAP);
            }
        }
        right_gap = GAP;
    }
    if flat {
        name.widthAnchor()
            .constraintLessThanOrEqualToAnchor_multiplier(&view.widthAnchor(), 0.55)
            .setActive(true);
        let folder = text(mtm, &row.folder, NSFont::systemFontOfSize(12.0), DIM);
        shrinks(&folder);
        folder.setContentCompressionResistancePriority_forOrientation(
            200.0,
            NSLayoutConstraintOrientation::Horizontal,
        );
        add(&view, &folder);
        eq(&folder.leadingAnchor(), &name.trailingAnchor(), GAP);
        middle(&folder);
        at_most(&folder.trailingAnchor(), &right, -right_gap);
        view.setToolTip(Some(&NSString::from_str(&row.path)));
    } else {
        at_most(&name.trailingAnchor(), &right, -right_gap);
    }
    view
}

type Stamp = (SystemTime, u64);

struct Counted {
    stamp: Option<Stamp>,
    lines: Option<u32>,
}

pub struct ListIvars {
    flat: bool,
    project: PathBuf,
    rows: RefCell<Vec<FileRow>>,
    selected: RefCell<Vec<String>>,
    table: Retained<NSTableView>,
    /// New files are counted one at a time, only once their row is on screen.
    counts: RefCell<HashMap<String, Counted>>,
    checked: RefCell<HashSet<String>>,
    queue: RefCell<VecDeque<String>>,
    counting: Cell<bool>,
    generation: Cell<u32>,
    /// The path whose name is being typed; rows that arrive meanwhile wait in `waiting`.
    renaming: RefCell<Option<String>>,
    waiting: RefCell<Option<(Vec<FileRow>, Vec<String>)>>,
    dragging: RefCell<Option<Vec<String>>>,
    drag_ended_in_trash: Cell<bool>,
    cancelled: Cell<bool>,
    renamed: RefCell<Option<Renamed>>,
    pending_key: Cell<Option<Key>>,
    pending_drop: RefCell<Option<PendingDrop>>,
    drops: Cell<u32>,
    drop_accepted: Cell<bool>,
    springing: Cell<bool>,
    pending_spring: RefCell<Option<String>>,
    pending_box: RefCell<Option<(Vec<String>, bool)>>,
    pending_menu: RefCell<Option<FileRow>>,
    /// Rows drawn dimmed, as items the next Paste moves.
    cut: RefCell<Vec<String>>,
}

pub struct PendingDrop {
    pub items: Vec<PathBuf>,
    pub into: String,
    pub copy: bool,
    pub folder: Option<DropFolder>,
    pub errors: Vec<(String, String)>,
}

pub struct DropFolder(PathBuf);

impl Drop for DropFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

enum Dragged {
    Files(Vec<PathBuf>),
    Promises,
}

struct Receiving {
    list: Weak<FileList>,
    into: String,
    folder: RefCell<Option<DropFolder>>,
    left: Cell<usize>,
    items: RefCell<Vec<PathBuf>>,
    errors: RefCell<Vec<(String, String)>>,
}

/// A finished rename: the path, and the typed name unless Escape was pressed.
pub struct Renamed {
    pub path: String,
    pub name: Option<String>,
}

fn needs_count(row: &FileRow) -> bool {
    matches!(&row.kind, Kind::File { change: Some(c) }
        if matches!(c.status, Status::Added | Status::Untracked) && c.added.is_none())
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutFileList"]
    #[ivars = ListIvars]
    pub struct FileList;

    unsafe impl NSObjectProtocol for FileList {}

    impl FileList {
        // The table builds rows just off screen early; those are counted once scrolled in.
        #[unsafe(method(scrolled:))]
        fn scrolled(&self, _note: &NSNotification) {
            self.count_visible();
        }

        #[unsafe(method(finishRename))]
        fn finish_rename(&self) {
            let ivars = self.ivars();
            if let Some((rows, selected)) = ivars.waiting.take() {
                self.set(rows, selected);
            }
            // set skips the reload when the rows are unchanged, which would leave the name field up.
            ivars.table.reloadData();
            if let Some(target) = ivars.table.target() {
                let _: () = unsafe { msg_send![&*target, fileRenamed: self] };
            }
        }
    }

    unsafe impl NSTableViewDataSource for FileList {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn number_of_rows(&self, _table: &NSTableView) -> isize {
            self.ivars().rows.borrow().len() as isize
        }

        #[unsafe(method_id(tableView:pasteboardWriterForRow:))]
        fn pasteboard_writer(
            &self,
            table: &NSTableView,
            index: isize,
        ) -> Option<Retained<ProtocolObject<dyn NSPasteboardWriting>>> {
            self.drag_url(table, index).map(ProtocolObject::from_retained)
        }

        #[unsafe(method(tableView:draggingSession:willBeginAtPoint:forRowIndexes:))]
        fn drag_will_begin(
            &self,
            table: &NSTableView,
            _session: &NSDraggingSession,
            _point: NSPoint,
            indexes: &NSIndexSet,
        ) {
            let ivars = self.ivars();
            if ivars.flat {
                return;
            }
            let paths = ivars
                .rows
                .borrow()
                .iter()
                .enumerate()
                .filter(|(i, _)| indexes.containsIndex(*i))
                .map(|(_, r)| r.path.clone())
                .collect::<Vec<_>>();
            ivars.dragging.replace(Some(tree::outermost(&paths)));
            if let Some(target) = table.target() {
                let _: () = unsafe { msg_send![&*target, filesDragBegan: self] };
            }
        }

        #[unsafe(method(tableView:draggingSession:endedAtPoint:operation:))]
        fn drag_ended(
            &self,
            table: &NSTableView,
            _session: &NSDraggingSession,
            _point: NSPoint,
            operation: NSDragOperation,
        ) {
            let ivars = self.ivars();
            if ivars.flat {
                return;
            }
            let target = table.target();
            if operation.contains(NSDragOperation::Delete) {
                ivars.drag_ended_in_trash.set(true);
                if let Some(target) = &target {
                    let _: () = unsafe { msg_send![&**target, filesDraggedToTrash: self] };
                }
            }
            ivars.dragging.replace(None);
            if let Some((rows, selected)) = ivars.waiting.take() {
                self.set(rows, selected);
            }
            if let Some(target) = &target {
                let _: () = unsafe { msg_send![&**target, filesDragEnded: self] };
            }
        }

        #[unsafe(method(tableView:validateDrop:proposedRow:proposedDropOperation:))]
        fn validate_drop(
            &self,
            table: &NSTableView,
            info: &ProtocolObject<dyn NSDraggingInfo>,
            _row: isize,
            _operation: NSTableViewDropOperation,
        ) -> NSDragOperation {
            self.ivars().drop_accepted.set(false);
            let Some((_, into, copy)) = self.plan_drop(info) else {
                return NSDragOperation::None;
            };
            let folder = self.index_of(&into).map_or(-1, |i| i as isize);
            table.setDropRow_dropOperation(folder, NSTableViewDropOperation::On);
            if copy {
                NSDragOperation::Copy
            } else {
                NSDragOperation::Move
            }
        }

        #[unsafe(method(tableView:acceptDrop:row:dropOperation:))]
        fn accept_drop(
            &self,
            _table: &NSTableView,
            info: &ProtocolObject<dyn NSDraggingInfo>,
            _row: isize,
            _operation: NSTableViewDropOperation,
        ) -> bool {
            let accepted = match self.plan_drop(info) {
                Some((Dragged::Files(items), into, copy)) => {
                    self.send_drop(PendingDrop {
                        items,
                        into,
                        copy,
                        folder: None,
                        errors: Vec::new(),
                    });
                    true
                }
                Some((Dragged::Promises, into, _)) => self.receive(info, into),
                None => false,
            };
            self.ivars().drop_accepted.set(accepted);
            accepted
        }
    }

    unsafe impl NSControlTextEditingDelegate for FileList {
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn do_command(&self, _control: &NSControl, _view: &NSTextView, command: Sel) -> Bool {
            if command != sel!(cancelOperation:) {
                return Bool::NO;
            }
            self.ivars().cancelled.set(true);
            let table = &self.ivars().table;
            if let Some(window) = table.window() {
                window.makeFirstResponder(Some(table));
            }
            Bool::YES
        }

        #[unsafe(method(controlTextDidEndEditing:))]
        fn did_end_editing(&self, note: &NSNotification) {
            let ivars = self.ivars();
            let Some(path) = ivars.renaming.take() else { return };
            let typed = note
                .object()
                .and_then(|o| o.downcast::<NSTextField>().ok())
                .map(|f| f.stringValue().to_string());
            let name = typed.filter(|_| !ivars.cancelled.replace(false));
            ivars.renamed.replace(Some(Renamed { path, name }));
            // The field must not be removed during its own end-editing call.
            let _: () = unsafe {
                msg_send![self, performSelector: sel!(finishRename), withObject: None::<&AnyObject>, afterDelay: 0.0f64]
            };
        }
    }

    unsafe impl NSTextFieldDelegate for FileList {}

    unsafe impl QLPreviewPanelDataSource for FileList {
        #[unsafe(method(numberOfPreviewItemsInPreviewPanel:))]
        fn number_of_preview_items(&self, _panel: &QLPreviewPanel) -> isize {
            self.ivars().selected.borrow().len() as isize
        }

        #[unsafe(method_id(previewPanel:previewItemAtIndex:))]
        fn preview_item(
            &self,
            _panel: &QLPreviewPanel,
            index: isize,
        ) -> Option<Retained<ProtocolObject<dyn QLPreviewItem>>> {
            self.preview_url(index).map(ProtocolObject::from_retained)
        }
    }

    unsafe impl NSWindowDelegate for FileList {}

    unsafe impl QLPreviewPanelDelegate for FileList {
        #[unsafe(method(previewPanel:handleEvent:))]
        fn preview_panel_handle_event(&self, _panel: &QLPreviewPanel, event: &NSEvent) -> bool {
            let key = event.r#type() == NSEventType::KeyDown;
            if key {
                let _: () = unsafe { msg_send![&*self.ivars().table, keyDown: event] };
            }
            key
        }
    }

    unsafe impl NSTableViewDelegate for FileList {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for_row(
            &self,
            _table: &NSTableView,
            _column: Option<&NSTableColumn>,
            index: isize,
        ) -> Option<Retained<NSView>> {
            let ivars = self.ivars();
            self.row(index).map(|mut row| {
                if ivars.flat && needs_count(&row) {
                    let lines = ivars.counts.borrow().get(&row.path).and_then(|c| c.lines);
                    if let (Some(n), Kind::File { change: Some(c) }) = (lines, &mut row.kind) {
                        c.added = Some(n);
                        c.removed = Some(0);
                    }
                    self.enqueue(&row.path);
                }
                let selected = ivars.selected.borrow().contains(&row.path);
                let area = if ivars.flat { "changes" } else { "files" };
                let renaming = ivars.renaming.borrow().as_deref() == Some(row.path.as_str());
                let rename = renaming.then_some(self);
                let view = cell(self.mtm(), &row, area, ivars.flat, selected, rename);
                if ivars.cut.borrow().contains(&row.path) {
                    view.setAlphaValue(0.5);
                }
                Retained::into_super(view)
            })
        }
    }
);

// The panel does not retain its data source or delegate, so it must let go before this list is freed.
impl Drop for FileList {
    fn drop(&mut self) {
        let mtm = self.mtm();
        if !unsafe { QLPreviewPanel::sharedPreviewPanelExists(mtm) } {
            return;
        }
        let Some(panel) = (unsafe { QLPreviewPanel::sharedPreviewPanel(mtm) }) else {
            return;
        };
        // Raw pointers: retaining an object while it is being freed is not allowed.
        let source: *mut AnyObject = unsafe { msg_send![&*panel, dataSource] };
        let delegate: *mut AnyObject = unsafe { msg_send![&*panel, delegate] };
        let this = (self as *const Self).cast::<AnyObject>();
        if std::ptr::eq(source, this) || std::ptr::eq(delegate, this) {
            unsafe {
                panel.setDataSource(None);
                panel.setDelegate(None);
            }
            panel.orderOut(None);
        }
    }
}

pub fn quick_look_shown(mtm: MainThreadMarker) -> Option<Retained<QLPreviewPanel>> {
    if !unsafe { QLPreviewPanel::sharedPreviewPanelExists(mtm) } {
        return None;
    }
    unsafe { QLPreviewPanel::sharedPreviewPanel(mtm) }.filter(|panel| panel.isVisible())
}

impl FileList {
    fn drag_url(&self, table: &NSTableView, index: isize) -> Option<Retained<NSURL>> {
        let ivars = self.ivars();
        if ivars.flat {
            return None;
        }
        let index = usize::try_from(index).ok()?;
        let rows = ivars.rows.borrow();
        let picked = table.selectedRowIndexes();
        // A Finder drop would copy the folder and its dragged files too, so only the folder goes.
        if picked.containsIndex(index)
            && tree::in_picked_folder(&rows, index, |i| picked.containsIndex(i))
        {
            return None;
        }
        let path = ivars.project.join(&rows.get(index)?.path);
        Some(NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy())))
    }

    fn preview_url(&self, index: isize) -> Option<Retained<NSURL>> {
        let ivars = self.ivars();
        let index = usize::try_from(index).ok()?;
        let path = ivars.project.join(ivars.selected.borrow().get(index)?);
        Some(NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy())))
    }

    pub fn row(&self, index: isize) -> Option<FileRow> {
        let index = usize::try_from(index).ok()?;
        self.ivars().rows.borrow().get(index).cloned()
    }

    pub fn set(&self, rows: Vec<FileRow>, selected: Vec<String>) {
        let ivars = self.ivars();
        let springing = ivars.springing.get();
        let held = ivars.dragging.borrow().is_some() && !springing;
        // Reloading would end the typing in the rename field, or move the rows under a held drag.
        if ivars.renaming.borrow().is_some() || held {
            ivars.waiting.replace(Some((rows, selected)));
            return;
        }
        if springing {
            ivars.waiting.take();
        }
        ivars.generation.set(ivars.generation.get().wrapping_add(1));
        ivars.checked.borrow_mut().clear();
        ivars.queue.borrow_mut().clear();
        if *ivars.rows.borrow() == rows && *ivars.selected.borrow() == selected {
            self.mirror_selection();
            // A new file's text can change while git's output stays the same.
            return self.count_visible();
        }
        ivars.rows.replace(rows);
        ivars.selected.replace(selected);
        ivars.table.reloadData();
        self.mirror_selection();
    }

    pub fn set_cut(&self, cut: Vec<String>) {
        let ivars = self.ivars();
        if *ivars.cut.borrow() == cut {
            return;
        }
        ivars.cut.replace(cut);
        // Reloading would end the typing in the rename field; finishing it reloads anyway.
        if ivars.renaming.borrow().is_none() {
            ivars.table.reloadData();
        }
    }

    // The table drags its own (never drawn) selected rows, not `selected`.
    fn mirror_selection(&self) {
        let ivars = self.ivars();
        if ivars.flat {
            return;
        }
        let selected = ivars.selected.borrow();
        let selected: HashSet<&str> = selected.iter().map(String::as_str).collect();
        let indexes = NSMutableIndexSet::new();
        for (i, row) in ivars.rows.borrow().iter().enumerate() {
            if selected.contains(row.path.as_str()) {
                indexes.addIndex(i);
            }
        }
        ivars.table.selectRowIndexes_byExtendingSelection(&indexes, false);
    }

    /// Puts a name field on this path's row, with the name selected.
    pub fn start_rename(&self, path: &str) {
        let ivars = self.ivars();
        let Some(index) = self.index_of(path) else {
            return;
        };
        ivars.renaming.replace(Some(path.to_string()));
        ivars.cancelled.set(false);
        let table = &ivars.table;
        table.reloadData();
        table.scrollRowToVisible(index as isize);
        let field = table
            .viewAtColumn_row_makeIfNecessary(0, index as isize, true)
            .and_then(|cell| {
                cell.subviews().into_iter().find(|v| {
                    v.accessibilityIdentifier()
                        .is_some_and(|id| id.to_string() == "files.rename")
                })
            });
        match (field, table.window()) {
            (Some(field), Some(window)) => {
                window.makeFirstResponder(Some(&field));
            }
            _ => {
                ivars.renaming.replace(None);
            }
        }
    }

    /// Ends an open name field as a click elsewhere would, keeping the typed name.
    pub fn end_rename(&self) {
        let ivars = self.ivars();
        if ivars.renaming.borrow().is_none() {
            return;
        }
        let table = &ivars.table;
        if let Some(window) = table.window() {
            window.makeFirstResponder(Some(table));
        }
        if ivars.renaming.borrow().is_some() {
            return;
        }
        let _: () = unsafe {
            msg_send![NSObject::class(), cancelPreviousPerformRequestsWithTarget: self, selector: sel!(finishRename), object: None::<&AnyObject>]
        };
        let _: () = unsafe { msg_send![self, finishRename] };
    }

    pub fn has_focus(&self) -> bool {
        let table = &self.ivars().table;
        table
            .window()
            .and_then(|w| w.firstResponder())
            .is_some_and(|r| std::ptr::eq(&*r, AsRef::<NSResponder>::as_ref(&**table)))
    }

    /// The rows' paths from top to bottom.
    pub fn paths(&self) -> Vec<String> {
        self.ivars()
            .rows
            .borrow()
            .iter()
            .map(|r| r.path.clone())
            .collect()
    }

    pub fn take_renamed(&self) -> Option<Renamed> {
        self.ivars().renamed.take()
    }

    pub fn set_key(&self, key: Key) {
        self.ivars().pending_key.set(Some(key));
    }

    pub fn take_key(&self) -> Option<Key> {
        self.ivars().pending_key.take()
    }

    pub fn dragged(&self) -> Vec<String> {
        self.ivars().dragging.borrow().clone().unwrap_or_default()
    }

    // Leaves the drag open, so rows from the trashing still wait until it ends.
    pub fn take_dragged(&self) -> Vec<String> {
        self.ivars()
            .dragging
            .borrow_mut()
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    pub fn take_ended_in_trash(&self) -> bool {
        self.ivars().drag_ended_in_trash.take()
    }

    pub fn take_drop(&self) -> Option<PendingDrop> {
        self.ivars().pending_drop.take()
    }

    pub fn take_drop_accepted(&self) -> bool {
        self.ivars().drop_accepted.take()
    }

    // A sprung folder's rows must show during the held drag that `set` otherwise waits out.
    pub fn spring(&self, show: impl FnOnce()) {
        let springing = &self.ivars().springing;
        springing.set(true);
        show();
        springing.set(false);
    }

    pub fn set_spring(&self, folder: String) {
        self.ivars().pending_spring.replace(Some(folder));
    }

    pub fn take_spring(&self) -> Option<String> {
        self.ivars().pending_spring.take()
    }

    pub fn set_boxed(&self, paths: Vec<String>, toggle: bool) {
        self.ivars().pending_box.replace(Some((paths, toggle)));
    }

    pub fn take_boxed(&self) -> Option<(Vec<String>, bool)> {
        self.ivars().pending_box.take()
    }

    pub fn set_menu_row(&self, row: Option<FileRow>) {
        self.ivars().pending_menu.replace(row);
    }

    pub fn take_menu_row(&self) -> Option<FileRow> {
        self.ivars().pending_menu.take()
    }

    pub fn closed_folder_at(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> Option<String> {
        let index = self.row_under(info)?;
        let rows = self.ivars().rows.borrow();
        let row = rows.get(index)?;
        matches!(row.kind, Kind::Folder { open: false, .. }).then(|| row.path.clone())
    }

    fn row_under(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> Option<usize> {
        let table = &self.ivars().table;
        let point = table.convertPoint_fromView(info.draggingLocation(), None);
        usize::try_from(table.rowAtPoint(point)).ok()
    }

    fn send_drop(&self, drop: PendingDrop) {
        let ivars = self.ivars();
        ivars.pending_drop.replace(Some(drop));
        if let Some(target) = ivars.table.target() {
            let _: () = unsafe { msg_send![&*target, filesDropped: self] };
        }
    }

    // Called on every pointer move of a drag, so no git reads or folder scans here.
    fn plan_drop(
        &self,
        info: &ProtocolObject<dyn NSDraggingInfo>,
    ) -> Option<(Dragged, String, bool)> {
        let ivars = self.ivars();
        if ivars.flat {
            return None;
        }
        let into = file_ops::drop_dir(&ivars.rows.borrow(), self.row_under(info));
        let board = info.draggingPasteboard();
        let items = file_urls(&board);
        if items.is_empty() {
            board.availableTypeFromArray(&NSFilePromiseReceiver::readableDraggedTypes())?;
            return Some((Dragged::Promises, into, true));
        }
        let option = NSEvent::modifierFlags_class().contains(NSEventModifierFlags::Option);
        let movable = info
            .draggingSourceOperationMask()
            .contains(NSDragOperation::Move);
        let copy = file_ops::drop_copies(file_ops::same_disk(&items[0], &ivars.project), option)
            || !movable;
        file_ops::can_drop(&items, &ivars.project.join(&into), copy).then_some((
            Dragged::Files(items),
            into,
            copy,
        ))
    }

    fn receive(&self, info: &ProtocolObject<dyn NSDraggingInfo>, into: String) -> bool {
        let ivars = self.ivars();
        let classes = NSArray::from_slice(&[NSFilePromiseReceiver::class()]);
        let read = unsafe {
            info.draggingPasteboard()
                .readObjectsForClasses_options(&classes, None)
        };
        let receivers: Vec<Retained<NSFilePromiseReceiver>> = read
            .map(|objects| {
                objects
                    .iter()
                    .filter_map(|o| o.downcast::<NSFilePromiseReceiver>().ok())
                    .collect()
            })
            .unwrap_or_default();
        if receivers.is_empty() {
            return false;
        }
        // Each window and tab has its own list and counter, so a name can already be taken.
        let path = loop {
            let n = ivars.drops.get();
            ivars.drops.set(n.wrapping_add(1));
            let path =
                std::env::temp_dir().join(format!("lookout-drop-{}-{n}", std::process::id()));
            match std::fs::create_dir(&path) {
                Ok(()) => break path,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(_) => return false,
            }
        };
        let destination = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        let shared = Rc::new(Receiving {
            list: Weak::new(self),
            into,
            folder: RefCell::new(Some(DropFolder(path))),
            left: Cell::new(0),
            items: RefCell::new(Vec::new()),
            errors: RefCell::new(Vec::new()),
        });
        let state = Rc::clone(&shared);
        let reader = RcBlock::new(move |url: NonNull<NSURL>, error: *mut NSError| {
            if state.left.get() == 0 {
                return;
            }
            let url = unsafe { url.as_ref() };
            if let Some(error) = unsafe { error.as_ref() } {
                let name = url.lastPathComponent().map(|n| n.to_string());
                state.errors.borrow_mut().push((
                    name.unwrap_or_default(),
                    error.localizedDescription().to_string(),
                ));
            } else if let Some(path) = url.path() {
                state
                    .items
                    .borrow_mut()
                    .push(PathBuf::from(path.to_string()));
            }
            state.left.set(state.left.get() - 1);
            if state.left.get() > 0 {
                return;
            }
            let folder = state.folder.take();
            if let Some(list) = state.list.load() {
                list.send_drop(PendingDrop {
                    items: state.items.take(),
                    into: state.into.clone(),
                    copy: true,
                    folder,
                    errors: state.errors.take(),
                });
            }
        });
        let options = NSDictionary::new();
        let queue = NSOperationQueue::mainQueue();
        for receiver in &receivers {
            unsafe {
                receiver.receivePromisedFilesAtDestination_options_operationQueue_reader(
                    &destination,
                    &options,
                    &queue,
                    &reader,
                )
            };
        }
        // fileNames is only filled once receiving has begun.
        let files = receivers.iter().map(|r| r.fileNames().count().max(1)).sum();
        shared.left.set(files);
        true
    }

    pub fn reveal(&self, path: &str) {
        if let Some(index) = self.index_of(path) {
            self.ivars().table.scrollRowToVisible(index as isize);
        }
    }

    fn count_visible(&self) {
        for index in self.visible_rows() {
            if let Some(row) = self.row(index as isize).filter(needs_count) {
                self.enqueue(&row.path);
            }
        }
    }

    fn visible_rows(&self) -> std::ops::Range<usize> {
        let table = &self.ivars().table;
        let range = table.rowsInRect(table.visibleRect());
        range.location..range.location + range.length
    }

    fn enqueue(&self, path: &str) {
        let ivars = self.ivars();
        if !ivars.flat || ivars.checked.borrow().contains(path) {
            return;
        }
        let mut queue = ivars.queue.borrow_mut();
        if !queue.iter().any(|p| p == path) {
            queue.push_back(path.to_string());
        }
        drop(queue);
        self.count_next();
    }

    fn index_of(&self, path: &str) -> Option<usize> {
        self.ivars()
            .rows
            .borrow()
            .iter()
            .position(|r| r.path == path)
    }

    fn count_next(&self) {
        let ivars = self.ivars();
        if ivars.counting.get() {
            return;
        }
        let visible = self.visible_rows();
        let next = std::iter::from_fn(|| ivars.queue.borrow_mut().pop_front())
            .find(|path| self.index_of(path).is_some_and(|i| visible.contains(&i)));
        let Some(path) = next else { return };
        ivars.counting.set(true);
        let file = ivars.project.join(&path);
        let known = ivars.counts.borrow().get(&path).and_then(|c| c.stamp);
        let generation = ivars.generation.get();
        in_background(
            self,
            self.mtm(),
            move || {
                let stamp = std::fs::metadata(&file)
                    .ok()
                    .and_then(|m| Some((m.modified().ok()?, m.len())));
                let lines = (stamp.is_none() || stamp != known).then(|| git::new_file_lines(&file));
                (path, generation, stamp, lines)
            },
            |this, (path, generation, stamp, lines)| this.counted(path, generation, stamp, lines),
        );
    }

    /// `lines` is `None` when the file has not changed since it was last counted.
    fn counted(
        &self,
        path: String,
        generation: u32,
        stamp: Option<Stamp>,
        lines: Option<Option<u32>>,
    ) {
        let ivars = self.ivars();
        ivars.counting.set(false);
        if let Some(lines) = lines {
            let old = ivars
                .counts
                .borrow_mut()
                .insert(path.clone(), Counted { stamp, lines });
            if old.is_none_or(|c| c.lines != lines)
                && let Some(index) = self.index_of(&path)
            {
                ivars.table.reloadDataForRowIndexes_columnIndexes(
                    &NSIndexSet::indexSetWithIndex(index),
                    &NSIndexSet::indexSetWithIndex(0),
                );
            }
        }
        if generation == ivars.generation.get() {
            ivars.checked.borrow_mut().insert(path);
        }
        self.count_next();
    }
}

pub fn build(
    mtm: MainThreadMarker,
    project: &Path,
    rows: Vec<FileRow>,
    selected: Vec<String>,
    target: &AnyObject,
) -> (Retained<NSView>, Retained<FileList>) {
    let actions = panel(mtm, None, 0.0);
    let items = [
        (
            "doc.badge.plus",
            sel!(newFile:),
            "New File",
            "files.newFile",
        ),
        (
            "folder.badge.plus",
            sel!(newFolder:),
            "New Folder",
            "files.newFolder",
        ),
        (
            "minus.square",
            sel!(collapseFolders:),
            "Collapse Folders",
            "files.collapse",
        ),
    ];
    let mut x = 0.0;
    for (icon, action, label, id) in items {
        let spec = GlassButtonSpec {
            title: None,
            icon: Some((StyleIcon::Symbol(icon), None, 15.0)),
            style: ButtonStyle::Plain,
            id,
            label,
        };
        let button = glass_icon_button(mtm, spec, action, 0, Some(target), 36.0);
        add(&actions, &button);
        eq(&button.leadingAnchor(), &actions.leadingAnchor(), x);
        eq(&button.topAnchor(), &actions.topAnchor(), 0.0);
        x += 36.0 + GAP;
    }
    size(&actions, x - GAP, 36.0);
    let (root, top) = list_view::frame(mtm, "Files", Some(&actions));
    let (scroll, list) = table(mtm, project, false, rows, selected, target);
    add(&root, &scroll);
    eq(&scroll.topAnchor(), &top, 0.0);
    eq(&scroll.bottomAnchor(), &root.bottomAnchor(), 0.0);
    fill_width(&scroll, &root);
    (Retained::into_super(root), list)
}

/// The scrolling list alone; `target` gets `clickFile:`.
pub fn table(
    mtm: MainThreadMarker,
    project: &Path,
    flat: bool,
    rows: Vec<FileRow>,
    selected: Vec<String>,
    target: &AnyObject,
) -> (Retained<NSScrollView>, Retained<FileList>) {
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), NSRect::ZERO);
    scroll.setDrawsBackground(false);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setAutomaticallyAdjustsContentInsets(false);
    scroll.setContentInsets(NSEdgeInsets {
        top: 4.0,
        left: 0.0,
        bottom: 4.0,
        right: 0.0,
    });
    let table = if flat {
        Retained::into_super(ChangesTable::new(mtm))
    } else {
        Retained::into_super(FilesTable::new(mtm))
    };
    let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), ns_string!("file"));
    column.setResizingMask(NSTableColumnResizingOptions::AutoresizingMask);
    table.addTableColumn(&column);
    table.setHeaderView(None);
    table.setStyle(NSTableViewStyle::Plain);
    table.setRowHeight(ROW_HEIGHT);
    table.setIntercellSpacing(NSSize::new(0.0, 0.0));
    table.setBackgroundColor(&NSColor::clearColor());
    table.setGridStyleMask(NSTableViewGridLineStyle::GridNone);
    table.setSelectionHighlightStyle(NSTableViewSelectionHighlightStyle::None);
    table.setFocusRingType(NSFocusRingType::None);
    scroll.setDocumentView(Some(&table));
    table.sizeLastColumnToFit();

    let list = FileList::alloc(mtm).set_ivars(ListIvars {
        flat,
        project: project.to_path_buf(),
        rows: RefCell::new(rows),
        selected: RefCell::new(selected),
        table: table.clone(),
        counts: RefCell::new(HashMap::new()),
        checked: RefCell::new(HashSet::new()),
        queue: RefCell::new(VecDeque::new()),
        counting: Cell::new(false),
        generation: Cell::new(0),
        renaming: RefCell::new(None),
        waiting: RefCell::new(None),
        dragging: RefCell::new(None),
        drag_ended_in_trash: Cell::new(false),
        cancelled: Cell::new(false),
        renamed: RefCell::new(None),
        pending_key: Cell::new(None),
        pending_drop: RefCell::new(None),
        drops: Cell::new(0),
        drop_accepted: Cell::new(false),
        springing: Cell::new(false),
        pending_spring: RefCell::new(None),
        pending_box: RefCell::new(None),
        pending_menu: RefCell::new(None),
        cut: RefCell::new(Vec::new()),
    });
    let list: Retained<FileList> = unsafe { msg_send![super(list), init] };
    if flat {
        let clip = scroll.contentView();
        clip.setPostsBoundsChangedNotifications(true);
        unsafe {
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                &list,
                sel!(scrolled:),
                Some(NSViewBoundsDidChangeNotification),
                Some(&clip),
            );
        }
    } else {
        table.setDraggingSourceOperationMask_forLocal(
            NSDragOperation::Copy
                | NSDragOperation::Move
                | NSDragOperation::Generic
                | NSDragOperation::Delete,
            false,
        );
        table.setDraggingSourceOperationMask_forLocal(
            NSDragOperation::Copy | NSDragOperation::Move,
            true,
        );
        let types = NSFilePromiseReceiver::readableDraggedTypes()
            .arrayByAddingObject(unsafe { NSPasteboardTypeFileURL });
        table.registerForDraggedTypes(&types);
        table.setDraggingDestinationFeedbackStyle(
            NSTableViewDraggingDestinationFeedbackStyle::Regular,
        );
    }
    unsafe {
        table.setDataSource(Some(ProtocolObject::from_ref(&*list)));
        table.setDelegate(Some(ProtocolObject::from_ref(&*list)));
        table.setTarget(Some(target));
        table.setAction(Some(sel!(clickFile:)));
    }
    table.reloadData();
    list.mirror_selection();
    (scroll, list)
}
