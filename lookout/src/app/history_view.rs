use std::cell::{Cell, RefCell};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSBezierPath, NSColor, NSControl, NSControlTextEditingDelegate, NSEvent, NSFocusRingType,
    NSFont, NSFontWeightSemibold, NSRectFill, NSScrollView, NSSplitView, NSSplitViewDividerStyle,
    NSTableColumn, NSTableColumnResizingOptions, NSTableView, NSTableViewDataSource,
    NSTableViewDelegate, NSTableViewGridLineStyle, NSTableViewSelectionHighlightStyle,
    NSTableViewStyle, NSTextField, NSView,
};
use objc2_foundation::{
    NSDate, NSDateFormatter, NSDateFormatterStyle, NSEdgeInsets, NSPoint, NSRect, NSSize, NSString,
    ns_string,
};

use lookout::git::{Change, Status};
use lookout::history::{self, Commit, End, GraphRow, PAGE, Ref, Segment};
use lookout::tree::{FileRow, Kind as TreeKind, change_rows};

use super::file_list;
use super::file_window::{View, git_stamp};
use super::style::{
    ACC, AMBER, DIM, FlatButton, INK, Kind, LANES, LINE, Panel, SEL, SIDE, WHITE, add, at_most, eq,
    fill_width, height_of, hex, hex_alpha, panel, shrinks, text, track_hover,
};
use super::{in_background, list_view};

const ROW_HEIGHT: f64 = 50.0;
const MORE_HEIGHT: f64 = 32.0;
const FILE_HEIGHT: f64 = 26.0;
const CLEAN_HEIGHT: f64 = 72.0;
const LEFT: f64 = 4.0;
const DOT_RADIUS: f64 = 5.0;
const PILL_HEIGHT: f64 = 19.0;
const TITLE_LINE: f64 = 20.0;
const META_LINE: f64 = 16.0;
const PAR_LINE: f64 = 20.0;
const GAP: f64 = 10.0;
const MIN_LIST: f64 = 100.0;
const MIN_DETAILS: f64 = 120.0;

fn lane_x(i: usize) -> f64 {
    LEFT + 12.0 + 16.0 * i as f64
}

fn lane_color(i: usize) -> u32 {
    LANES[i % LANES.len()]
}

fn graph_width(lanes: usize) -> f64 {
    12.0 + 16.0 * lanes.saturating_sub(1) as f64 + 14.0
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn semibold(point: f64) -> Retained<NSFont> {
    NSFont::systemFontOfSize_weight(point, unsafe { NSFontWeightSemibold })
}

fn mono(point: f64, weight: f64) -> Retained<NSFont> {
    NSFont::monospacedSystemFontOfSize_weight(point, weight)
}

fn dashed(path: &NSBezierPath, pattern: &[f64]) {
    unsafe { path.setLineDash_count_phase(pattern.as_ptr(), pattern.len() as isize, 0.0) };
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Pick {
    Wip,
    Commit(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dot {
    Solid,
    Hollow,
    Wip,
}

enum Item {
    Wip,
    Commit(usize),
    More,
}

pub struct CellIvars {
    segments: Vec<Segment>,
    dot: Option<(usize, Dot)>,
    hover: Cell<bool>,
    selected: bool,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutCommitCell"]
    #[ivars = CellIvars]
    struct CommitCell;

    impl CommitCell {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let ivars = self.ivars();
            let fill = if ivars.selected {
                Some(hex(SEL))
            } else if ivars.hover.get() {
                Some(hex_alpha(WHITE, 0.05))
            } else {
                None
            };
            if let Some(fill) = fill {
                fill.setFill();
                NSRectFill(self.bounds());
            }
            let wip = matches!(ivars.dot, Some((_, Dot::Wip)));
            for s in &ivars.segments {
                let color = if wip { AMBER } else { lane_color(s.color) };
                stroke(point(s.from), point(s.to), color, wip);
            }
            if let Some((col, dot)) = ivars.dot {
                draw_dot(col, dot);
            }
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

fn point((lane, end): (usize, End)) -> NSPoint {
    let y = match end {
        End::Top => 0.0,
        End::Dot => ROW_HEIGHT / 2.0,
        End::Bottom => ROW_HEIGHT,
    };
    NSPoint::new(lane_x(lane), y)
}

fn stroke(from: NSPoint, to: NSPoint, color: u32, dash: bool) {
    let path = NSBezierPath::bezierPath();
    path.moveToPoint(from);
    if from.x == to.x {
        path.lineToPoint(to);
    } else {
        let mid = (from.y + to.y) / 2.0;
        path.curveToPoint_controlPoint1_controlPoint2(
            to,
            NSPoint::new(from.x, mid),
            NSPoint::new(to.x, mid),
        );
    }
    path.setLineWidth(2.0);
    if dash {
        dashed(&path, &[3.0, 3.0]);
    }
    hex(color).setStroke();
    path.stroke();
}

fn draw_dot(col: usize, dot: Dot) {
    let x = lane_x(col);
    let y = ROW_HEIGHT / 2.0;
    let rect = NSRect::new(
        NSPoint::new(x - DOT_RADIUS, y - DOT_RADIUS),
        NSSize::new(DOT_RADIUS * 2.0, DOT_RADIUS * 2.0),
    );
    let path = NSBezierPath::bezierPathWithOvalInRect(rect);
    let ring = if dot == Dot::Wip {
        AMBER
    } else {
        lane_color(col)
    };
    let fill = if dot == Dot::Solid { ring } else { SIDE };
    hex(fill).setFill();
    path.fill();
    path.setLineWidth(2.5);
    if dot == Dot::Wip {
        dashed(&path, &[3.0, 2.0]);
    }
    hex(ring).setStroke();
    path.stroke();
}

fn commit_cell(
    mtm: MainThreadMarker,
    segments: Vec<Segment>,
    dot: Option<(usize, Dot)>,
    selected: bool,
) -> Retained<CommitCell> {
    let this = CommitCell::alloc(mtm).set_ivars(CellIvars {
        segments,
        dot,
        hover: Cell::new(false),
        selected,
    });
    let view: Retained<CommitCell> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
    track_hover(&view);
    view
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PillStyle {
    Head,
    Plain,
    Remote,
}

pub struct PillIvars {
    color: u32,
    style: PillStyle,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutRefPill"]
    #[ivars = PillIvars]
    struct Pill;

    impl Pill {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let PillIvars { color, style } = *self.ivars();
            let b = self.bounds();
            let rect = NSRect::new(
                NSPoint::new(b.origin.x + 0.5, b.origin.y + 0.5),
                NSSize::new(b.size.width - 1.0, b.size.height - 1.0),
            );
            let path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, 3.5, 3.5);
            let fill = match style {
                PillStyle::Head => Some(hex(color)),
                PillStyle::Plain => Some(hex_alpha(color, 0.18)),
                PillStyle::Remote => None,
            };
            if let Some(fill) = fill {
                fill.setFill();
                path.fill();
            }
            path.setLineWidth(1.0);
            if style == PillStyle::Remote {
                dashed(&path, &[3.0, 2.0]);
            }
            hex_alpha(color, 0.45).setStroke();
            path.stroke();
        }
    }
);

fn pill(mtm: MainThreadMarker, r: &Ref, color: u32) -> Retained<Pill> {
    let (name, style) = match r {
        Ref::Head(Some(branch)) => (format!("HEAD → {branch}"), PillStyle::Head),
        Ref::Head(None) => ("HEAD".to_string(), PillStyle::Head),
        Ref::Local(name) | Ref::Tag(name) => (name.clone(), PillStyle::Plain),
        Ref::Remote(name) => (name.clone(), PillStyle::Remote),
    };
    let this = Pill::alloc(mtm).set_ivars(PillIvars { color, style });
    let view: Retained<Pill> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
    let ink = if style == PillStyle::Head {
        WHITE
    } else {
        color
    };
    let label = text(mtm, &name, mono(11.0, unsafe { NSFontWeightSemibold }), ink);
    add(&view, &label);
    height_of(&view, PILL_HEIGHT);
    // A label already insets its text by about 2 pt on each side; the border adds 1 pt.
    eq(&label.leadingAnchor(), &view.leadingAnchor(), 5.0);
    eq(&view.trailingAnchor(), &label.trailingAnchor(), 5.0);
    eq(&label.centerYAnchor(), &view.centerYAnchor(), 0.0);
    view
}

/// The two text lines of a row: refs and the message on top, the meta line under it.
fn row_text(
    mtm: MainThreadMarker,
    cell: &NSView,
    left: f64,
    pills: Vec<Retained<Pill>>,
    message: &str,
    hash: Option<&str>,
    meta: &str,
) {
    let mut leading = cell.leadingAnchor();
    let mut gap = left;
    for p in &pills {
        add(cell, p);
        eq(&p.leadingAnchor(), &leading, gap);
        eq(&p.centerYAnchor(), &cell.topAnchor(), 17.0);
        leading = p.trailingAnchor();
        gap = 5.0;
    }
    let msg = text(mtm, message, semibold(13.0), INK);
    shrinks(&msg);
    add(cell, &msg);
    eq(&msg.leadingAnchor(), &leading, gap);
    eq(&msg.centerYAnchor(), &cell.topAnchor(), 17.0);
    at_most(&msg.trailingAnchor(), &cell.trailingAnchor(), -10.0);

    let mut leading = cell.leadingAnchor();
    let mut gap = left;
    if let Some(hash) = hash {
        let code = text(mtm, hash, mono(12.0, 0.0), ACC);
        add(cell, &code);
        eq(&code.leadingAnchor(), &leading, gap);
        eq(&code.centerYAnchor(), &cell.topAnchor(), 34.0);
        leading = code.trailingAnchor();
        gap = 0.0;
    }
    let rest = text(mtm, meta, NSFont::systemFontOfSize(12.0), DIM);
    shrinks(&rest);
    add(cell, &rest);
    eq(&rest.leadingAnchor(), &leading, gap);
    eq(&rest.centerYAnchor(), &cell.topAnchor(), 34.0);
    at_most(&rest.trailingAnchor(), &cell.trailingAnchor(), -10.0);
}

fn header_height(commit: Option<&Commit>) -> f64 {
    let top = TITLE_LINE + 2.0 + META_LINE + GAP;
    match commit {
        None => top,
        Some(c) if c.parents.len() > 1 => top + PAR_LINE + GAP + META_LINE + GAP,
        Some(_) => top + PAR_LINE + GAP,
    }
}

fn line_at(view: &NSView, item: &NSView, top: f64, height: f64) {
    eq(&item.centerYAnchor(), &view.topAnchor(), top + height / 2.0);
}

pub struct Ivars {
    project: PathBuf,
    git_dir: PathBuf,
    list: Retained<NSTableView>,
    details: Retained<NSTableView>,
    split: Retained<Split>,
    details_scroll: Retained<NSScrollView>,
    note: Retained<NSTextField>,
    commits: RefCell<Vec<Commit>>,
    graph: RefCell<Vec<GraphRow>>,
    lanes: Cell<usize>,
    head: RefCell<Option<String>>,
    /// Commits to read: a page more on each "Load more".
    count: Cell<usize>,
    /// For the selected commit.
    unpushed: Cell<bool>,
    more: Cell<bool>,
    changes: RefCell<Vec<Change>>,
    selected: RefCell<Option<Pick>>,
    files: RefCell<Vec<FileRow>>,
    /// A hash chip's commit, read page by page until it is found.
    wanted: RefCell<Option<String>>,
    stamp: Cell<Option<u64>>,
    reading: Cell<bool>,
    again: Cell<Option<bool>>,
    generation: Cell<u32>,
}

define_class!(
    #[unsafe(super(NSSplitView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutHistorySplit"]
    pub struct Split;

    impl Split {
        #[unsafe(method_id(dividerColor))]
        fn divider_color(&self) -> Retained<NSColor> {
            hex(LINE)
        }
    }
);

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutHistoryView"]
    #[ivars = Ivars]
    pub struct HistoryView;

    unsafe impl NSObjectProtocol for HistoryView {}

    impl HistoryView {
        #[unsafe(method(clickCommit:))]
        fn click_commit(&self, sender: Option<&NSTableView>) {
            let Some(index) = sender.map(|t| t.clickedRow()) else {
                return;
            };
            let pick = match self.item(index) {
                Some(Item::Wip) => Pick::Wip,
                Some(Item::Commit(i)) => Pick::Commit(self.ivars().commits.borrow()[i].hash.clone()),
                Some(Item::More) => return self.load_more(),
                None => return,
            };
            let again = self.ivars().selected.borrow().as_ref() == Some(&pick);
            self.select((!again).then_some(pick));
        }

        #[unsafe(method(goToCommit:))]
        fn go_to_commit(&self, sender: Option<&NSControl>) {
            let Some(tag) = sender.and_then(|s| usize::try_from(s.tag()).ok()) else {
                return;
            };
            let hash = self
                .selected_commit()
                .and_then(|c| c.parents.get(tag).cloned());
            if let Some(hash) = hash {
                self.go_to(hash);
            }
        }
    }

    unsafe impl NSTableViewDataSource for HistoryView {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn number_of_rows(&self, table: &NSTableView) -> isize {
            if self.is_list(table) {
                self.list_len() as isize
            } else {
                self.details_len() as isize
            }
        }
    }

    unsafe impl NSControlTextEditingDelegate for HistoryView {}

    unsafe impl NSTableViewDelegate for HistoryView {
        #[unsafe(method(tableView:heightOfRow:))]
        fn height_of_row(&self, table: &NSTableView, index: isize) -> f64 {
            if self.is_list(table) {
                return match self.item(index) {
                    Some(Item::More) => MORE_HEIGHT,
                    _ => ROW_HEIGHT,
                };
            }
            match index {
                0 => header_height(self.selected_commit().as_ref()),
                _ if self.ivars().files.borrow().is_empty() => CLEAN_HEIGHT,
                _ => FILE_HEIGHT,
            }
        }

        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for_row(
            &self,
            table: &NSTableView,
            _column: Option<&NSTableColumn>,
            index: isize,
        ) -> Option<Retained<NSView>> {
            if self.is_list(table) {
                self.list_cell(index)
            } else {
                self.details_cell(index)
            }
        }
    }
);

impl HistoryView {
    fn is_list(&self, table: &NSTableView) -> bool {
        std::ptr::eq(table, &*self.ivars().list)
    }

    fn wip(&self) -> bool {
        let ivars = self.ivars();
        ivars.graph.borrow().len() > ivars.commits.borrow().len()
    }

    fn list_len(&self) -> usize {
        let ivars = self.ivars();
        self.wip() as usize + ivars.commits.borrow().len() + ivars.more.get() as usize
    }

    fn item(&self, index: isize) -> Option<Item> {
        let index = usize::try_from(index).ok()?;
        let wip = self.wip() as usize;
        let commits = self.ivars().commits.borrow().len();
        match index {
            0 if wip == 1 => Some(Item::Wip),
            i if i - wip < commits => Some(Item::Commit(i - wip)),
            i if i - wip == commits && self.ivars().more.get() => Some(Item::More),
            _ => None,
        }
    }

    fn index_of(&self, pick: &Pick) -> Option<usize> {
        let wip = self.wip() as usize;
        match pick {
            Pick::Wip => (wip == 1).then_some(0),
            Pick::Commit(hash) => self
                .ivars()
                .commits
                .borrow()
                .iter()
                .position(|c| &c.hash == hash)
                .map(|i| i + wip),
        }
    }

    fn selected_commit(&self) -> Option<Commit> {
        let ivars = self.ivars();
        let Some(Pick::Commit(hash)) = &*ivars.selected.borrow() else {
            return None;
        };
        ivars
            .commits
            .borrow()
            .iter()
            .find(|c| &c.hash == hash)
            .cloned()
    }

    fn list_cell(&self, index: isize) -> Option<Retained<NSView>> {
        let mtm = self.mtm();
        let ivars = self.ivars();
        let item = self.item(index)?;
        let left = LEFT + graph_width(ivars.lanes.get());
        let selected = ivars.selected.borrow();
        let row = usize::try_from(index).ok()?;
        let cell = match item {
            Item::Wip => {
                let segments = ivars.graph.borrow()[0].segments("", &[]);
                let cell = commit_cell(
                    mtm,
                    segments,
                    Some((0, Dot::Wip)),
                    *selected == Some(Pick::Wip),
                );
                let n = ivars.changes.borrow().len();
                let files = if n == 1 { "file" } else { "files" };
                let meta = format!("{n} {files} · working tree");
                row_text(
                    mtm,
                    &cell,
                    left,
                    Vec::new(),
                    "Uncommitted changes",
                    None,
                    &meta,
                );
                cell
            }
            Item::Commit(i) => {
                let commits = ivars.commits.borrow();
                let c = &commits[i];
                let graph = &ivars.graph.borrow()[row];
                let dot = if c.parents.len() > 1 {
                    Dot::Hollow
                } else {
                    Dot::Solid
                };
                let on = matches!(&*selected, Some(Pick::Commit(h)) if *h == c.hash);
                let cell = commit_cell(
                    mtm,
                    graph.segments(&c.hash, &c.parents),
                    Some((graph.col, dot)),
                    on,
                );
                let color = lane_color(graph.col);
                let pills = c.refs.iter().map(|r| pill(mtm, r, color)).collect();
                let meta = format!(" · {} · {}", c.author, history::ago(now(), c.time));
                row_text(mtm, &cell, left, pills, &c.subject, Some(c.short()), &meta);
                cell
            }
            Item::More => {
                let cell = commit_cell(mtm, Vec::new(), None, false);
                let label = text(mtm, "Load more", NSFont::systemFontOfSize(12.0), ACC);
                add(&cell, &label);
                eq(&label.centerXAnchor(), &cell.centerXAnchor(), 0.0);
                eq(&label.centerYAnchor(), &cell.centerYAnchor(), 0.0);
                cell
            }
        };
        Some(Retained::into_super(cell))
    }

    fn details_len(&self) -> usize {
        let ivars = self.ivars();
        match &*ivars.selected.borrow() {
            None => 0,
            Some(Pick::Wip) if ivars.files.borrow().is_empty() => 2,
            Some(_) => 1 + ivars.files.borrow().len(),
        }
    }

    fn details_cell(&self, index: isize) -> Option<Retained<NSView>> {
        let mtm = self.mtm();
        let ivars = self.ivars();
        let index = usize::try_from(index).ok()?;
        if index == 0 {
            return Some(Retained::into_super(self.header()));
        }
        let files = ivars.files.borrow();
        match files.get(index - 1) {
            Some(row) => Some(Retained::into_super(file_list::cell(mtm, row, true, false))),
            None => {
                let view = panel(mtm, None, 0.0);
                let label = text(
                    mtm,
                    "Working tree clean.",
                    NSFont::systemFontOfSize(13.0),
                    DIM,
                );
                add(&view, &label);
                eq(&label.centerXAnchor(), &view.centerXAnchor(), 0.0);
                eq(&label.centerYAnchor(), &view.centerYAnchor(), 0.0);
                Some(Retained::into_super(view))
            }
        }
    }

    fn header(&self) -> Retained<Panel> {
        let mtm = self.mtm();
        let view = panel(mtm, None, 0.0);
        let commit = self.selected_commit();
        let title = commit
            .as_ref()
            .map_or("Uncommitted changes", |c| c.subject.as_str());
        let h3 = text(mtm, title, semibold(15.0), INK);
        shrinks(&h3);
        h3.setToolTip(Some(&NSString::from_str(title)));
        add(&view, &h3);
        eq(&h3.leadingAnchor(), &view.leadingAnchor(), 12.0);
        at_most(&h3.trailingAnchor(), &view.trailingAnchor(), -12.0);
        line_at(&view, &h3, 0.0, TITLE_LINE);
        let meta_top = TITLE_LINE + 2.0;

        let Some(c) = commit else {
            let head = self
                .ivars()
                .head
                .borrow()
                .as_deref()
                .map_or("HEAD", history::short)
                .to_string();
            let meta = text(
                mtm,
                &format!("Compared with HEAD ({head})"),
                NSFont::systemFontOfSize(12.0),
                DIM,
            );
            add(&view, &meta);
            eq(&meta.leadingAnchor(), &view.leadingAnchor(), 12.0);
            line_at(&view, &meta, meta_top, META_LINE);
            return view;
        };

        let code = text(mtm, c.short(), mono(12.0, 0.0), ACC);
        add(&view, &code);
        eq(&code.leadingAnchor(), &view.leadingAnchor(), 12.0);
        line_at(&view, &code, meta_top, META_LINE);
        let date = NSDateFormatter::localizedStringFromDate_dateStyle_timeStyle(
            &NSDate::dateWithTimeIntervalSince1970(c.time as f64),
            NSDateFormatterStyle::MediumStyle,
            NSDateFormatterStyle::ShortStyle,
        );
        let rest = text(
            mtm,
            &format!(" · {} · {date}", c.author),
            NSFont::systemFontOfSize(12.0),
            DIM,
        );
        shrinks(&rest);
        add(&view, &rest);
        eq(&rest.leadingAnchor(), &code.trailingAnchor(), 0.0);
        at_most(&rest.trailingAnchor(), &view.trailingAnchor(), -12.0);
        line_at(&view, &rest, meta_top, META_LINE);

        let par_top = meta_top + META_LINE + GAP;
        let small = || NSFont::systemFontOfSize(12.5);
        let mut leading = view.leadingAnchor();
        let mut place = |item: &NSView, before: f64| {
            add(&view, item);
            eq(&item.leadingAnchor(), &leading, before);
            line_at(&view, item, par_top, PAR_LINE);
            leading = item.trailingAnchor();
        };
        let label = match c.parents.len() {
            0 => "Root commit",
            1 => "Parent",
            _ => "Merge of",
        };
        place(&text(mtm, label, small(), DIM), 12.0);
        for (i, parent) in c.parents.iter().enumerate() {
            if i > 0 {
                place(&text(mtm, "+", small(), DIM), 4.0);
            }
            let chip = FlatButton::new(
                mtm,
                Kind::Chip,
                history::short(parent),
                sel!(goToCommit:),
                i,
                Some(self),
            );
            place(&chip, 4.0);
        }
        if self.ivars().unpushed.get() {
            place(&text(mtm, "not pushed", semibold(12.5), AMBER), 8.0);
        }
        if c.parents.len() > 1 {
            let note = text(
                mtm,
                "Changes brought in, compared with first parent",
                NSFont::systemFontOfSize(12.0),
                DIM,
            );
            shrinks(&note);
            add(&view, &note);
            eq(&note.leadingAnchor(), &view.leadingAnchor(), 12.0);
            at_most(&note.trailingAnchor(), &view.trailingAnchor(), -12.0);
            line_at(&view, &note, par_top + PAR_LINE + GAP, META_LINE);
        }
        view
    }

    /// The file under a click in the details, with the window it opens in.
    pub fn file_at(&self, index: isize) -> Option<(String, View, Option<Status>)> {
        let ivars = self.ivars();
        let i = usize::try_from(index).ok()?.checked_sub(1)?;
        let row = ivars.files.borrow().get(i).cloned()?;
        let status = match &row.kind {
            TreeKind::File { change } => change.as_ref().map(|c| c.status),
            TreeKind::Folder { .. } => None,
        };
        let view = match &*ivars.selected.borrow() {
            Some(Pick::Wip) => View::Diff,
            Some(Pick::Commit(hash)) => View::Commit(hash.clone()),
            None => return None,
        };
        Some((row.path, view, status))
    }

    /// The working tree's changes, from the project window's git read.
    pub fn set_changes(&self, changes: Vec<Change>) {
        let ivars = self.ivars();
        if *ivars.changes.borrow() == changes {
            return;
        }
        ivars.changes.replace(changes);
        self.regraph();
        let pick = ivars.selected.borrow().clone();
        if pick == Some(Pick::Wip) || pick.is_none() || !self.still_there(pick.as_ref()) {
            self.select(self.valid(pick));
        } else {
            ivars.list.reloadData();
        }
    }

    fn regraph(&self) {
        let ivars = self.ivars();
        let head = ivars.head.borrow();
        let wip = head
            .as_deref()
            .filter(|_| !ivars.changes.borrow().is_empty());
        let graph = history::graph(&ivars.commits.borrow(), wip);
        let lanes = graph.iter().map(GraphRow::width).max().unwrap_or(1);
        ivars.lanes.set(lanes);
        ivars.graph.replace(graph);
    }

    fn still_there(&self, pick: Option<&Pick>) -> bool {
        pick.is_some_and(|p| self.index_of(p).is_some())
    }

    fn valid(&self, pick: Option<Pick>) -> Option<Pick> {
        pick.filter(|p| self.index_of(p).is_some())
    }

    fn select(&self, pick: Option<Pick>) {
        let ivars = self.ivars();
        let same = *ivars.selected.borrow() == pick;
        if !same {
            ivars.generation.set(ivars.generation.get().wrapping_add(1));
            ivars.unpushed.set(false);
        }
        ivars.selected.replace(pick.clone());
        match &pick {
            Some(Pick::Wip) => {
                let rows = change_rows(&ivars.changes.borrow(), file_list::theme());
                ivars.files.replace(rows);
            }
            Some(Pick::Commit(_)) if same => {}
            Some(Pick::Commit(_)) => {
                ivars.files.borrow_mut().clear();
                self.read_details();
            }
            None => ivars.files.borrow_mut().clear(),
        }
        ivars.list.reloadData();
        ivars.details.reloadData();
        self.show_details(pick.is_some());
        if let Some(index) = pick.as_ref().and_then(|p| self.index_of(p)) {
            ivars.list.scrollRowToVisible(index as isize);
        }
    }

    fn show_details(&self, show: bool) {
        let ivars = self.ivars();
        if ivars.details_scroll.isHidden() != show {
            return;
        }
        ivars.details_scroll.setHidden(!show);
        if !show {
            return;
        }
        ivars.split.layoutSubtreeIfNeeded();
        // At its minimum it was never sized by a drag or the saved height, so start it at 1 : 1.25.
        if ivars.details_scroll.frame().size.height <= MIN_DETAILS + 1.0 {
            let total = ivars.split.frame().size.height;
            ivars
                .split
                .setPosition_ofDividerAtIndex(total * 1.25 / 2.25, 0);
        }
    }

    fn read_details(&self) {
        let ivars = self.ivars();
        let Some(commit) = self.selected_commit() else {
            return;
        };
        let generation = ivars.generation.get();
        let project = ivars.project.clone();
        in_background(
            self,
            self.mtm(),
            move || {
                let read = history::details(&project, &commit)
                    .and_then(|changes| Ok((changes, history::unpushed(&project, &commit.hash)?)));
                (generation, read)
            },
            |this, (generation, result)| {
                let ivars = this.ivars();
                if generation != ivars.generation.get() {
                    return;
                }
                match result {
                    Ok((changes, unpushed)) => {
                        ivars.unpushed.set(unpushed);
                        ivars
                            .files
                            .replace(change_rows(&changes, file_list::theme()));
                        this.show_note(None);
                    }
                    Err(e) => this.show_note(Some(&e)),
                }
                ivars.details.reloadData();
            },
        );
    }

    fn go_to(&self, hash: String) {
        let pick = Pick::Commit(hash.clone());
        if self.index_of(&pick).is_some() {
            return self.select(Some(pick));
        }
        if self.ivars().more.get() || self.ivars().reading.get() {
            self.ivars().wanted.replace(Some(hash));
            self.load_more();
        }
    }

    /// Reads the log again when the git folder or its refs changed, or always with `force`.
    pub fn reread(&self, force: bool) {
        let ivars = self.ivars();
        if ivars.reading.get() {
            ivars
                .again
                .set(Some(force || ivars.again.get().unwrap_or(false)));
            return;
        }
        ivars.reading.set(true);
        let count = ivars.count.get();
        let known = if force { None } else { ivars.stamp.get() };
        let project = ivars.project.clone();
        let git_dir = ivars.git_dir.clone();
        in_background(
            self,
            self.mtm(),
            move || {
                let stamp = history_stamp(&git_dir);
                if known == Some(stamp) {
                    return (stamp, count, None);
                }
                (stamp, count, Some(read_log(&project, count)))
            },
            |this, (stamp, count, result)| {
                let ivars = this.ivars();
                ivars.reading.set(false);
                match result {
                    Some(Ok((commits, head))) => {
                        ivars.stamp.set(Some(stamp));
                        ivars.more.set(commits.len() == count);
                        ivars.head.replace(head);
                        this.show_commits(commits);
                        if let Some(hash) = ivars.wanted.take() {
                            this.go_to(hash);
                        }
                    }
                    Some(Err(e)) => {
                        ivars.wanted.take();
                        this.show_note(Some(&e));
                    }
                    None => {}
                }
                if let Some(force) = ivars.again.take() {
                    this.reread(force);
                }
            },
        );
    }

    // The whole log is read again with a page more, so commits made since the last read can't shift a page.
    fn load_more(&self) {
        let ivars = self.ivars();
        if ivars.commits.borrow().len() >= ivars.count.get() {
            ivars.count.set(ivars.count.get() + PAGE);
        }
        self.reread(true);
    }

    fn show_commits(&self, commits: Vec<Commit>) {
        let ivars = self.ivars();
        let empty = commits.is_empty();
        ivars.commits.replace(commits);
        self.regraph();
        self.show_note(empty.then_some("No commits yet"));
        let pick = ivars.selected.borrow().clone();
        let valid = self.valid(pick.clone());
        if valid == pick {
            ivars.list.reloadData();
            ivars.details.reloadData();
            // A push or fetch moves the remote branch, so the selected commit's "not pushed" is read again.
            if matches!(pick, Some(Pick::Commit(_))) {
                self.read_details();
            }
        } else {
            self.select(valid);
        }
    }

    fn show_note(&self, note: Option<&str>) {
        let label = &self.ivars().note;
        label.setStringValue(&NSString::from_str(note.unwrap_or("")));
        label.setToolTip(note.map(NSString::from_str).as_deref());
        label.setHidden(note.is_none());
    }
}

fn read_log(project: &Path, count: usize) -> Result<(Vec<Commit>, Option<String>), String> {
    Ok((history::log(project, count)?, history::head(project)?))
}

/// `git_stamp` plus the loose refs, which sit below the git folder's own entries.
fn history_stamp(git_dir: &Path) -> u64 {
    let common = std::fs::read_to_string(git_dir.join("commondir"))
        .map_or_else(|_| git_dir.to_path_buf(), |c| git_dir.join(c.trim()));
    let mut refs = Vec::new();
    let mut dirs = vec![common.join("refs")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            match entry.file_type() {
                Ok(t) if t.is_dir() => dirs.push(path),
                _ => {
                    let modified = entry.metadata().ok().and_then(|m| m.modified().ok());
                    refs.push((path, modified));
                }
            }
        }
    }
    refs.sort();
    let mut hasher = DefaultHasher::new();
    (
        git_stamp(git_dir),
        (common != git_dir).then(|| git_stamp(&common)),
        refs,
    )
        .hash(&mut hasher);
    hasher.finish()
}

fn table(mtm: MainThreadMarker, scroll: &NSScrollView) -> Retained<NSTableView> {
    let table = NSTableView::initWithFrame(NSTableView::alloc(mtm), NSRect::ZERO);
    let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), ns_string!("row"));
    column.setResizingMask(NSTableColumnResizingOptions::AutoresizingMask);
    table.addTableColumn(&column);
    table.setHeaderView(None);
    table.setStyle(NSTableViewStyle::Plain);
    table.setIntercellSpacing(NSSize::new(0.0, 0.0));
    table.setBackgroundColor(&NSColor::clearColor());
    table.setGridStyleMask(NSTableViewGridLineStyle::GridNone);
    table.setSelectionHighlightStyle(NSTableViewSelectionHighlightStyle::None);
    table.setFocusRingType(NSFocusRingType::None);
    scroll.setDocumentView(Some(&table));
    table.sizeLastColumnToFit();
    table
}

fn scroll_view(mtm: MainThreadMarker, top: f64, bottom: f64) -> Retained<NSScrollView> {
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), NSRect::ZERO);
    scroll.setDrawsBackground(false);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setAutomaticallyAdjustsContentInsets(false);
    scroll.setContentInsets(NSEdgeInsets {
        top,
        left: 0.0,
        bottom,
        right: 0.0,
    });
    scroll
}

/// `target` gets `clickCommitFile:` from the details and the sidebar button's action.
pub fn build(
    mtm: MainThreadMarker,
    project: &Path,
    git_dir: PathBuf,
    changes: Vec<Change>,
    target: &AnyObject,
) -> (Retained<NSView>, Retained<HistoryView>) {
    let (root, top) = list_view::frame(mtm, "History", None, target);

    let split: Retained<Split> =
        unsafe { msg_send![Split::alloc(mtm), initWithFrame: NSRect::ZERO] };
    split.setVertical(false);
    split.setDividerStyle(NSSplitViewDividerStyle::Thin);
    add(&root, &split);
    eq(&split.topAnchor(), &top, 0.0);
    eq(&split.bottomAnchor(), &root.bottomAnchor(), 0.0);
    fill_width(&split, &root);
    let list_scroll = scroll_view(mtm, 0.0, 0.0);
    let details_scroll = scroll_view(mtm, 12.0, 12.0);
    split.addArrangedSubview(&list_scroll);
    split.addArrangedSubview(&details_scroll);
    for (view, min) in [(&list_scroll, MIN_LIST), (&details_scroll, MIN_DETAILS)] {
        view.heightAnchor()
            .constraintGreaterThanOrEqualToConstant(min)
            .setActive(true);
    }
    split.setHoldingPriority_forSubviewAtIndex(250.0, 0);
    split.setHoldingPriority_forSubviewAtIndex(260.0, 1);
    split.setAutosaveName(Some(ns_string!("LookoutHistoryDetails")));
    // The saved state also restores the details as shown, so hide them after it loads.
    details_scroll.setHidden(true);

    let note = text(mtm, "", NSFont::systemFontOfSize(13.0), DIM);
    shrinks(&note);
    note.setHidden(true);
    add(&root, &note);
    eq(&note.centerXAnchor(), &list_scroll.centerXAnchor(), 0.0);
    eq(&note.centerYAnchor(), &list_scroll.centerYAnchor(), 0.0);
    at_most(&note.widthAnchor(), &list_scroll.widthAnchor(), -28.0);

    let list = table(mtm, &list_scroll);
    let details = table(mtm, &details_scroll);
    let this = HistoryView::alloc(mtm).set_ivars(Ivars {
        project: project.to_path_buf(),
        git_dir,
        list: list.clone(),
        details: details.clone(),
        split,
        details_scroll,
        note,
        commits: RefCell::new(Vec::new()),
        graph: RefCell::new(Vec::new()),
        lanes: Cell::new(1),
        head: RefCell::new(None),
        count: Cell::new(PAGE),
        unpushed: Cell::new(false),
        more: Cell::new(false),
        changes: RefCell::new(changes),
        selected: RefCell::new(None),
        files: RefCell::new(Vec::new()),
        wanted: RefCell::new(None),
        stamp: Cell::new(None),
        reading: Cell::new(false),
        again: Cell::new(None),
        generation: Cell::new(0),
    });
    let this: Retained<HistoryView> = unsafe { msg_send![super(this), init] };
    unsafe {
        for t in [&list, &details] {
            t.setDataSource(Some(ProtocolObject::from_ref(&*this)));
            t.setDelegate(Some(ProtocolObject::from_ref(&*this)));
        }
        list.setTarget(Some(&this));
        list.setAction(Some(sel!(clickCommit:)));
        details.setTarget(Some(target));
        details.setAction(Some(sel!(clickCommitFile:)));
    }
    this.reread(true);
    (Retained::into_super(root), this)
}
