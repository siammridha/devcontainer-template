use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSColor, NSControlTextEditingDelegate, NSEvent, NSFocusRingType, NSFont, NSFontAttributeName,
    NSFontDescriptor, NSFontWeightBold, NSForegroundColorAttributeName,
    NSLayoutConstraintOrientation, NSRectFill, NSScrollView, NSStrikethroughStyleAttributeName,
    NSTableColumn, NSTableColumnResizingOptions, NSTableView, NSTableViewDataSource,
    NSTableViewDelegate, NSTableViewGridLineStyle, NSTableViewSelectionHighlightStyle,
    NSTableViewStyle, NSTextAlignment, NSView,
};
use objc2_foundation::{
    NSArray, NSAttributedString, NSAttributedStringKey, NSBundle, NSData, NSDictionary,
    NSEdgeInsets, NSNumber, NSPoint, NSRect, NSSize, NSString, ns_string,
};

use lookout::git::Status;
use lookout::icons::{Icon, Theme};
use lookout::tree::{FileRow, Kind};

use super::list_view;
use super::style::{
    DIM, GIT_ADDED, GIT_CONFLICT, GIT_DELETED, GIT_IGNORED, GIT_MODIFIED, GIT_UNTRACKED, GREEN,
    RED, SEL, VS_FOREGROUND, WHITE, add, at_most, dot, eq, fill_width, hex, hex_alpha, shrinks,
    text, track_hover,
};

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

pub fn theme() -> &'static Theme {
    static THEME: OnceLock<Theme> = OnceLock::new();
    THEME.get_or_init(|| {
        icons_dir()
            .and_then(|dir| std::fs::read_to_string(dir.join("file-icons-icon-theme.json")).ok())
            .and_then(|json| Theme::parse(&json).ok())
            .unwrap_or_default()
    })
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
    bundled_font(&icon.font, ICON_POINT * icon.size as f64 / 100.0)
}

fn status_color(status: Status) -> u32 {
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
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutFileCell"]
    #[ivars = CellIvars]
    struct FileCell;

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
                hex_alpha(WHITE, 0.06)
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
            if inside {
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
    }
);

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

fn cell(mtm: MainThreadMarker, row: &FileRow, flat: bool, selected: bool) -> Retained<FileCell> {
    let this = FileCell::alloc(mtm).set_ivars(CellIvars {
        hover: Cell::new(false),
        selected,
    });
    let view: Retained<FileCell> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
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
        if let Some(n) = c.removed.filter(|&n| n > 0) {
            place(&text(mtm, &format!("−{n}"), mono(12.0, 0.0), RED), SPACE);
        }
        if let Some(n) = c.added.filter(|&n| n > 0) {
            place(&text(mtm, &format!("+{n}"), mono(12.0, 0.0), GREEN), GAP);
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

pub struct ListIvars {
    flat: bool,
    rows: RefCell<Vec<FileRow>>,
    selected: RefCell<Option<String>>,
    table: Retained<NSTableView>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutFileList"]
    #[ivars = ListIvars]
    pub struct FileList;

    unsafe impl NSObjectProtocol for FileList {}

    unsafe impl NSTableViewDataSource for FileList {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn number_of_rows(&self, _table: &NSTableView) -> isize {
            self.ivars().rows.borrow().len() as isize
        }
    }

    unsafe impl NSControlTextEditingDelegate for FileList {}

    unsafe impl NSTableViewDelegate for FileList {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for_row(
            &self,
            _table: &NSTableView,
            _column: Option<&NSTableColumn>,
            index: isize,
        ) -> Option<Retained<NSView>> {
            let ivars = self.ivars();
            self.row(index).map(|row| {
                let selected = ivars.selected.borrow().as_deref() == Some(row.path.as_str());
                Retained::into_super(cell(self.mtm(), &row, ivars.flat, selected))
            })
        }
    }
);

impl FileList {
    pub fn flat(&self) -> bool {
        self.ivars().flat
    }

    pub fn row(&self, index: isize) -> Option<FileRow> {
        let index = usize::try_from(index).ok()?;
        self.ivars().rows.borrow().get(index).cloned()
    }

    pub fn set(&self, rows: Vec<FileRow>, selected: Option<String>) {
        let ivars = self.ivars();
        if *ivars.rows.borrow() == rows && *ivars.selected.borrow() == selected {
            return;
        }
        ivars.rows.replace(rows);
        ivars.selected.replace(selected);
        ivars.table.reloadData();
    }
}

pub fn build(
    mtm: MainThreadMarker,
    title: &str,
    flat: bool,
    rows: Vec<FileRow>,
    selected: Option<String>,
    target: &AnyObject,
) -> (Retained<NSView>, Retained<FileList>) {
    let (root, top) = list_view::frame(mtm, title, false, target);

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
    add(&root, &scroll);
    eq(&scroll.topAnchor(), &top, 0.0);
    eq(&scroll.bottomAnchor(), &root.bottomAnchor(), 0.0);
    fill_width(&scroll, &root);

    let table = NSTableView::initWithFrame(NSTableView::alloc(mtm), NSRect::ZERO);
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
        rows: RefCell::new(rows),
        selected: RefCell::new(selected),
        table: table.clone(),
    });
    let list: Retained<FileList> = unsafe { msg_send![super(list), init] };
    unsafe {
        table.setDataSource(Some(ProtocolObject::from_ref(&*list)));
        table.setDelegate(Some(ProtocolObject::from_ref(&*list)));
        table.setTarget(Some(target));
        table.setAction(Some(sel!(clickFile:)));
    }
    table.reloadData();
    (Retained::into_super(root), list)
}
