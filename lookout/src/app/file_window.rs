use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSAttributedStringNSStringDrawing, NSBackingStoreType, NSBezierPath, NSControl,
    NSControlTextEditingDelegate, NSEvent, NSFocusRingType, NSFont, NSFontAttributeName,
    NSFontManager, NSFontTraitMask, NSFontWeightBold, NSFontWeightSemibold,
    NSForegroundColorAttributeName, NSGraphicsContext, NSLayoutAttribute, NSLayoutConstraint,
    NSScrollView, NSShadow, NSTableColumn, NSTableView, NSTableViewColumnAutoresizingStyle,
    NSTableViewDataSource, NSTableViewDelegate, NSTableViewGridLineStyle,
    NSTableViewSelectionHighlightStyle, NSTableViewStyle, NSTextAlignment, NSTextField,
    NSTitlebarAccessoryViewController, NSView, NSViewFrameDidChangeNotification, NSWindow,
    NSWindowDelegate, NSWindowStyleMask,
};
use objc2_foundation::{
    NSAttributedString, NSAttributedStringKey, NSDictionary, NSMutableAttributedString,
    NSNotification, NSNotificationCenter, NSPoint, NSRect, NSSize, NSString, ns_string,
};

use lookout::diff::{self, Kind as LineKind, Line, Mark};
use lookout::git::{self, Status, Text};
use lookout::syntax::{self, Span};

use super::in_background;
use super::list_view::empty_view;
use super::style::{
    ACC, ADD_BG, CODE_BG, DEL_BG, DIM, FlatButton, GREEN, HATCH, INK, Kind, LINE, LINE_NO, Panel,
    RED, SEG_SELECTED, SEG_TRACK, WIN, add, at_most, dress, eq, fill, fill_width, height_of, hex,
    hex_alpha, panel, shrinks, text, track_hover,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum View {
    Diff,
    File,
}

pub type Key = (PathBuf, String, View);

const POINT: f64 = 12.5;
const ROW_HEIGHT: f64 = 20.0;
const NUMBER: f64 = 3.4 * POINT;
const FILE_NUMBER: f64 = 3.6 * POINT;
const SIGN: f64 = 1.6 * POINT;
const BAR: f64 = 4.0;
const NUMBER_PAD: f64 = 8.0;
const CODE_PAD: f64 = 20.0;
const TAB: usize = 4;
const TOO_BIG: &str = "Lookout shows files up to 8 MB.";

type Stamp = Option<(SystemTime, u64)>;
type Stamps = [Stamp; 4];

enum Body {
    Loading,
    Empty(&'static str, String),
    Diff {
        lines: Vec<Line>,
        pairs: Vec<(Option<Line>, Option<Line>)>,
        old_spans: Vec<Vec<Span>>,
        new_spans: Vec<Vec<Span>>,
        width: usize,
    },
    File {
        lines: Vec<String>,
        spans: Vec<Vec<Span>>,
        marks: Vec<Mark>,
        width: usize,
    },
}

struct Loaded {
    stamps: Stamps,
    body: Body,
    exists: bool,
}

fn stamp(path: &Path) -> Stamp {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

// HEAD changes on checkout; a commit or reset rewrites the branch's ref, loose or packed.
fn stamps(file: &Path, git_dir: Option<&Path>) -> Stamps {
    let in_git = |name: &str| git_dir.and_then(|dir| stamp(&dir.join(name)));
    let branch = git_dir
        .and_then(|dir| std::fs::read_to_string(dir.join("HEAD")).ok())
        .and_then(|head| Some(head.strip_prefix("ref: ")?.trim().to_string()));
    [
        stamp(file),
        in_git("HEAD"),
        branch.and_then(|r| in_git(&r)),
        in_git("packed-refs"),
    ]
}

fn display_width(line: &str) -> usize {
    line.chars().fold(0, |col, c| match c {
        '\t' => col + TAB - col % TAB,
        _ => col + 1,
    })
}

fn widest<'a>(lines: impl Iterator<Item = &'a str>) -> usize {
    lines.map(display_width).max().unwrap_or(0)
}

fn binary() -> Body {
    Body::Empty("Binary file", "Lookout shows text files only.".into())
}

fn load(project: &Path, path: &str, view: View, git_dir: Option<&Path>) -> Loaded {
    let file = project.join(path);
    let stamps = stamps(&file, git_dir);
    let name = path.rsplit('/').next().unwrap_or(path);
    let new = match git::read_text(&file) {
        Text::Text(text) => Text::Text(diff::one_ending(text)),
        other => other,
    };
    let exists = !matches!(new, Text::Missing);
    let body = match (view, new) {
        (_, Text::Binary) => binary(),
        (_, Text::TooBig) => Body::Empty("File too large", TOO_BIG.into()),
        (View::File, Text::Missing) => Body::Empty(
            "File no longer exists",
            "It was deleted from the working tree.".into(),
        ),
        (View::File, Text::Text(new)) => {
            let head = git_dir.map(|_| git::head_text(project, path));
            let marks = match head {
                Some(Ok(Text::Text(old))) => {
                    diff::marks(&diff::lines(Some(&diff::one_ending(old)), Some(&new)))
                }
                Some(Ok(Text::Missing)) => diff::marks(&diff::lines(None, Some(&new))),
                _ => Vec::new(),
            };
            Body::File {
                spans: syntax::highlight(name, &new),
                width: widest(new.lines()),
                lines: new.lines().map(str::to_string).collect(),
                marks,
            }
        }
        (View::Diff, new) => {
            let new = match new {
                Text::Text(new) => Some(new),
                _ => None,
            };
            let old = match git::head_text(project, path) {
                Err(e) => Err(Body::Empty("Could not read git", e)),
                Ok(Text::Binary) => Err(binary()),
                Ok(Text::TooBig) => Err(Body::Empty("File too large", TOO_BIG.into())),
                Ok(Text::Missing) if new.is_none() => {
                    Err(Body::Empty("Nothing to compare", String::new()))
                }
                Ok(Text::Missing) => Ok(None),
                Ok(Text::Text(old)) => Ok(Some(diff::one_ending(old))),
            };
            match old {
                Err(body) => body,
                Ok(old) => {
                    let lines = diff::lines(old.as_deref(), new.as_deref());
                    let spans = |text: &Option<String>| {
                        text.as_deref()
                            .map(|t| syntax::highlight(name, t))
                            .unwrap_or_default()
                    };
                    Body::Diff {
                        pairs: diff::side_by_side(&lines),
                        old_spans: spans(&old),
                        new_spans: spans(&new),
                        width: widest(lines.iter().map(|l| l.text.as_str())),
                        lines,
                    }
                }
            }
        }
    };
    Loaded {
        stamps,
        body,
        exists,
    }
}

thread_local! {
    static FONTS: Vec<Retained<NSFont>> = {
        let mtm = MainThreadMarker::new().expect("fonts are made on the main thread");
        let regular = NSFont::monospacedSystemFontOfSize_weight(POINT, 0.0);
        let bold = NSFont::monospacedSystemFontOfSize_weight(POINT, unsafe { NSFontWeightBold });
        let italic = |font: &NSFont| {
            NSFontManager::sharedFontManager(mtm)
                .convertFont_toHaveTrait(font, NSFontTraitMask::ItalicFontMask)
        };
        vec![italic(&regular), italic(&bold), regular, bold]
    };
}

fn font(bold: bool, italic: bool) -> Retained<NSFont> {
    FONTS.with(|fonts| fonts[usize::from(!italic) * 2 + usize::from(bold)].clone())
}

fn char_width() -> f64 {
    thread_local! {
        static WIDTH: f64 = styled("0", None, false, false).size().width;
    }
    WIDTH.with(|w| *w)
}

fn styled(
    value: &str,
    color: Option<u32>,
    bold: bool,
    italic: bool,
) -> Retained<NSAttributedString> {
    let font = font(bold, italic);
    let color = hex(color.unwrap_or(INK));
    let keys: [&NSAttributedStringKey; 2] =
        unsafe { [NSFontAttributeName, NSForegroundColorAttributeName] };
    let values: [&AnyObject; 2] = [font.as_ref(), color.as_ref()];
    let attributes = NSDictionary::from_slices(&keys, &values);
    unsafe {
        NSAttributedString::initWithString_attributes(
            NSAttributedString::alloc(),
            &NSString::from_str(value),
            Some(&attributes),
        )
    }
}

fn code(line: &str, spans: Option<&Vec<Span>>) -> Retained<NSAttributedString> {
    let out = NSMutableAttributedString::new();
    let mut column = 0;
    let mut push = |piece: &str, span: Option<&Span>| {
        let mut expanded = String::with_capacity(piece.len());
        for c in piece.chars() {
            if c == '\t' {
                let spaces = TAB - column % TAB;
                expanded.extend(std::iter::repeat_n(' ', spaces));
                column += spaces;
            } else {
                expanded.push(c);
                column += 1;
            }
        }
        let (color, bold, italic) =
            span.map_or((None, false, false), |s| (s.color, s.bold, s.italic));
        out.appendAttributedString(&styled(&expanded, color, bold, italic));
    };
    let mut at = 0;
    for span in spans.into_iter().flatten() {
        let Some(piece) = line.get(span.range.clone()) else {
            break;
        };
        if span.range.start > at {
            push(&line[at..span.range.start], None);
        }
        push(piece, Some(span));
        at = span.range.end;
    }
    if at < line.len() {
        push(&line[at..], None);
    }
    Retained::into_super(out)
}

fn number(n: Option<u32>) -> Option<Retained<NSAttributedString>> {
    n.map(|n| styled(&n.to_string(), Some(LINE_NO), false, false))
}

fn sign(kind: LineKind) -> Option<Retained<NSAttributedString>> {
    match kind {
        LineKind::Same => None,
        LineKind::Add => Some(styled("+", Some(GREEN), false, false)),
        LineKind::Del => Some(styled("−", Some(RED), false, false)),
    }
}

struct Half {
    kind: LineKind,
    number: Option<Retained<NSAttributedString>>,
    code: Retained<NSAttributedString>,
}

enum RowData {
    Inline {
        kind: LineKind,
        old: Option<Retained<NSAttributedString>>,
        new: Option<Retained<NSAttributedString>>,
        code: Retained<NSAttributedString>,
    },
    Split(Option<Half>, Option<Half>),
    File {
        mark: Mark,
        number: Option<Retained<NSAttributedString>>,
        code: Retained<NSAttributedString>,
    },
}

pub struct RowIvars {
    data: RowData,
    /// The row's top in the table, so hatching lines up from row to row.
    top: f64,
}

fn text_top() -> f64 {
    let font = font(false, false);
    (ROW_HEIGHT - (font.ascender() - font.descender() + font.leading())) / 2.0
}

fn fill_rect(x: f64, width: f64, color: u32) {
    hex(color).setFill();
    NSBezierPath::fillRect(NSRect::new(
        NSPoint::new(x, 0.0),
        NSSize::new(width, ROW_HEIGHT),
    ));
}

fn right_aligned(value: &NSAttributedString, right: f64) {
    let width = value.size().width;
    value.drawAtPoint(NSPoint::new(right - NUMBER_PAD - width, text_top()));
}

fn centered(value: &NSAttributedString, x: f64, width: f64) {
    let w = value.size().width;
    value.drawAtPoint(NSPoint::new(x + (width - w) / 2.0, text_top()));
}

fn line_fill(kind: LineKind) -> Option<u32> {
    match kind {
        LineKind::Same => None,
        LineKind::Add => Some(ADD_BG),
        LineKind::Del => Some(DEL_BG),
    }
}

fn hatch(x: f64, width: f64, top: f64) {
    fill_rect(x, width, CODE_BG);
    NSGraphicsContext::saveGraphicsState_class();
    NSBezierPath::clipRect(NSRect::new(
        NSPoint::new(x, 0.0),
        NSSize::new(width, ROW_HEIGHT),
    ));
    hex(HATCH).setStroke();
    let path = NSBezierPath::bezierPath();
    path.setLineWidth(4.0);
    // Stripes 4 pt wide and 4 pt apart, at 45°, so the period along x is 8√2.
    let period = 8.0 * std::f64::consts::SQRT_2;
    let first = ((x + top) / period).floor() - 1.0;
    let last = ((x + width + ROW_HEIGHT + top) / period).ceil() + 1.0;
    let mut k = first;
    while k <= last {
        let start = k * period - top;
        path.moveToPoint(NSPoint::new(start, 0.0));
        path.lineToPoint(NSPoint::new(start - ROW_HEIGHT, ROW_HEIGHT));
        k += 1.0;
    }
    path.stroke();
    NSGraphicsContext::restoreGraphicsState_class();
}

fn draw_half(half: Option<&Half>, x: f64, width: f64, top: f64) {
    let Some(half) = half else {
        return hatch(x, width, top);
    };
    if let Some(color) = line_fill(half.kind) {
        fill_rect(x, width, color);
    }
    NSGraphicsContext::saveGraphicsState_class();
    NSBezierPath::clipRect(NSRect::new(
        NSPoint::new(x, 0.0),
        NSSize::new(width, ROW_HEIGHT),
    ));
    if let Some(n) = &half.number {
        right_aligned(n, x + NUMBER);
    }
    if let Some(s) = sign(half.kind) {
        centered(&s, x + NUMBER, SIGN);
    }
    half.code
        .drawAtPoint(NSPoint::new(x + NUMBER + SIGN, text_top()));
    NSGraphicsContext::restoreGraphicsState_class();
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutCodeRow"]
    #[ivars = RowIvars]
    struct CodeRow;

    impl CodeRow {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let width = self.bounds().size.width;
            let ivars = self.ivars();
            match &ivars.data {
                RowData::Inline { kind, old, new, code } => {
                    if let Some(color) = line_fill(*kind) {
                        fill_rect(0.0, width, color);
                    }
                    if let Some(n) = old {
                        right_aligned(n, NUMBER);
                    }
                    if let Some(n) = new {
                        right_aligned(n, 2.0 * NUMBER);
                    }
                    if let Some(s) = sign(*kind) {
                        centered(&s, 2.0 * NUMBER, SIGN);
                    }
                    code.drawAtPoint(NSPoint::new(2.0 * NUMBER + SIGN, text_top()));
                }
                RowData::Split(left, right) => {
                    let half = ((width - 1.0) / 2.0).floor();
                    draw_half(left.as_ref(), 0.0, half, ivars.top);
                    fill_rect(half, 1.0, LINE);
                    draw_half(right.as_ref(), half + 1.0, width - half - 1.0, ivars.top);
                }
                RowData::File { mark, number, code } => {
                    match mark {
                        Mark::Added => fill_rect(0.0, BAR, GREEN),
                        Mark::Changed => fill_rect(0.0, BAR, ACC),
                        Mark::None => {}
                    }
                    if let Some(n) = number {
                        right_aligned(n, BAR + FILE_NUMBER);
                    }
                    code.drawAtPoint(NSPoint::new(BAR + FILE_NUMBER, text_top()));
                }
            }
        }
    }
);

fn code_row(mtm: MainThreadMarker, data: RowData, top: f64) -> Retained<CodeRow> {
    let this = CodeRow::alloc(mtm).set_ivars(RowIvars { data, top });
    unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] }
}

pub struct SegmentIvars {
    selected: Cell<bool>,
    label: Retained<NSTextField>,
}

define_class!(
    #[unsafe(super(NSControl, NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutSegment"]
    #[ivars = SegmentIvars]
    struct Segment;

    impl Segment {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            if !self.ivars().selected.get() {
                return;
            }
            NSGraphicsContext::saveGraphicsState_class();
            let shadow = NSShadow::new();
            shadow.setShadowOffset(NSSize::new(0.0, -1.0));
            shadow.setShadowBlurRadius(2.0);
            shadow.setShadowColor(Some(&hex_alpha(0x000000, 0.2)));
            shadow.set();
            hex(SEG_SELECTED).setFill();
            let b = self.bounds();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(b, 5.0, 5.0).fill();
            NSGraphicsContext::restoreGraphicsState_class();
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {}

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            let point = self.convertPoint_fromView(event.locationInWindow(), None);
            let b = self.bounds();
            let inside = point.x >= 0.0
                && point.y >= 0.0
                && point.x < b.size.width
                && point.y < b.size.height;
            if inside {
                let target = self.target();
                unsafe { self.sendAction_to(self.action(), target.as_deref()) };
            }
        }
    }
);

impl Segment {
    fn new(mtm: MainThreadMarker, title: &str, tag: isize) -> Retained<Self> {
        let label = text(mtm, title, NSFont::systemFontOfSize(12.0), INK);
        let this = Self::alloc(mtm).set_ivars(SegmentIvars {
            selected: Cell::new(false),
            label: label.clone(),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        unsafe { this.setAction(Some(sel!(setLayout:))) };
        this.setTag(tag);
        track_hover(&this);
        add(&this, &label);
        eq(&label.centerYAnchor(), &this.centerYAnchor(), 0.0);
        eq(&label.leadingAnchor(), &this.leadingAnchor(), 10.0);
        eq(&this.trailingAnchor(), &label.trailingAnchor(), 10.0);
        this.heightAnchor()
            .constraintGreaterThanOrEqualToConstant(22.0)
            .setActive(true);
        this
    }

    fn set_selected(&self, selected: bool) {
        let ivars = self.ivars();
        ivars.selected.set(selected);
        let weight = if selected {
            unsafe { NSFontWeightSemibold }
        } else {
            0.0
        };
        ivars
            .label
            .setFont(Some(&NSFont::systemFontOfSize_weight(12.0, weight)));
        NSView::setNeedsDisplay(self, true);
    }
}

pub struct Ivars {
    key: Key,
    git_dir: RefCell<Option<PathBuf>>,
    window: Retained<NSWindow>,
    scroll: Retained<NSScrollView>,
    table: Retained<NSTableView>,
    column: Retained<NSTableColumn>,
    empty: Retained<Panel>,
    status: Retained<NSTextField>,
    segments: Vec<Retained<Segment>>,
    open_button: Option<Retained<FlatButton>>,
    /// The switch ends at the Open file button, or at the bar's edge while the button is hidden.
    switch_ends: Option<(Retained<NSLayoutConstraint>, Retained<NSLayoutConstraint>)>,
    split: Cell<bool>,
    body: RefCell<Body>,
    stamps: Cell<Option<Stamps>>,
    reading: Cell<bool>,
    again: Cell<bool>,
    closed: Cell<bool>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutFileWindow"]
    #[ivars = Ivars]
    pub struct FileWindow;

    unsafe impl NSObjectProtocol for FileWindow {}

    unsafe impl NSWindowDelegate for FileWindow {
        #[unsafe(method(windowDidBecomeKey:))]
        fn window_did_become_key(&self, _note: &NSNotification) {
            self.check();
        }

        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _note: &NSNotification) {
            let ivars = self.ivars();
            ivars.closed.set(true);
            ivars.window.setDelegate(None);
            unsafe {
                ivars.table.setDataSource(None);
                ivars.table.setDelegate(None);
                NSNotificationCenter::defaultCenter().removeObserver(self);
            }
            ivars.body.replace(Body::Loading);
            super::file_window_closed(self.mtm(), &ivars.key);
        }
    }

    impl FileWindow {
        #[unsafe(method(setLayout:))]
        fn set_layout(&self, sender: Option<&NSControl>) {
            let split = sender.is_some_and(|s| s.tag() == 1);
            let ivars = self.ivars();
            if ivars.split.replace(split) != split {
                self.show_layout();
            }
        }

        #[unsafe(method(openFile:))]
        fn open_file(&self, _sender: Option<&AnyObject>) {
            let ivars = self.ivars();
            let (project, path, _) = &ivars.key;
            super::open_file(
                self.mtm(),
                project,
                path,
                View::File,
                ivars.git_dir.borrow().clone(),
                None,
            );
        }

        #[unsafe(method(resized:))]
        fn resized(&self, _note: &NSNotification) {
            self.size_column();
        }
    }

    unsafe impl NSTableViewDataSource for FileWindow {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn number_of_rows(&self, _table: &NSTableView) -> isize {
            let ivars = self.ivars();
            let rows = match &*ivars.body.borrow() {
                Body::Diff { pairs, .. } if ivars.split.get() => pairs.len(),
                Body::Diff { lines, .. } => lines.len(),
                Body::File { lines, .. } => lines.len(),
                Body::Loading | Body::Empty(..) => 0,
            };
            rows as isize
        }
    }

    unsafe impl NSControlTextEditingDelegate for FileWindow {}

    unsafe impl NSTableViewDelegate for FileWindow {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for_row(
            &self,
            _table: &NSTableView,
            _column: Option<&NSTableColumn>,
            index: isize,
        ) -> Option<Retained<NSView>> {
            let data = usize::try_from(index).ok().and_then(|i| self.row_data(i));
            data.map(|data| {
                Retained::into_super(code_row(self.mtm(), data, index as f64 * ROW_HEIGHT))
            })
        }
    }
);

struct DiffBar {
    segments: Vec<Retained<Segment>>,
    open: Retained<FlatButton>,
    to_button: Retained<NSLayoutConstraint>,
    to_edge: Retained<NSLayoutConstraint>,
}

impl DiffBar {
    fn new(mtm: MainThreadMarker, bar: &Panel, path_label: &NSTextField) -> Self {
        let vs = text(
            mtm,
            "HEAD → working tree",
            NSFont::systemFontOfSize(12.0),
            DIM,
        );
        add(bar, &vs);
        eq(&vs.leadingAnchor(), &path_label.trailingAnchor(), 8.0);
        eq(&vs.centerYAnchor(), &bar.centerYAnchor(), 0.0);

        let track = panel(mtm, Some(hex(SEG_TRACK)), 7.0);
        add(bar, &track);
        eq(&track.centerYAnchor(), &bar.centerYAnchor(), 0.0);
        let segments = vec![
            Segment::new(mtm, "Inline", 0),
            Segment::new(mtm, "Side by side", 1),
        ];
        let mut left = track.leadingAnchor();
        for segment in &segments {
            add(&track, segment);
            eq(&segment.leadingAnchor(), &left, 2.0);
            eq(&segment.topAnchor(), &track.topAnchor(), 2.0);
            eq(&track.bottomAnchor(), &segment.bottomAnchor(), 2.0);
            left = segment.trailingAnchor();
        }
        eq(&track.trailingAnchor(), &left, 2.0);
        segments[0].set_selected(true);
        at_most(&vs.trailingAnchor(), &track.leadingAnchor(), -8.0);

        let open = FlatButton::new(mtm, Kind::Plain, "Open file", sel!(openFile:), 0, None);
        add(bar, &open);
        eq(&bar.trailingAnchor(), &open.trailingAnchor(), 10.0);
        eq(&open.centerYAnchor(), &bar.centerYAnchor(), 0.0);
        open.setHidden(true);
        let to_button = track
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&open.leadingAnchor(), -8.0);
        let to_edge = track
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&bar.trailingAnchor(), -10.0);
        to_edge.setActive(true);
        Self {
            segments,
            open,
            to_button,
            to_edge,
        }
    }
}

fn spans_at(spans: &[Vec<Span>], number: Option<u32>) -> Option<&Vec<Span>> {
    spans.get(number? as usize - 1)
}

impl FileWindow {
    pub fn new(
        mtm: MainThreadMarker,
        key: Key,
        project_name: &str,
        git_dir: Option<PathBuf>,
    ) -> Retained<Self> {
        let (_, path, view) = &key;
        let diff = *view == View::Diff;
        let name = path.rsplit('/').next().unwrap_or(path);
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(660.0, 440.0));
        let style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable
            | NSWindowStyleMask::Resizable;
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
        let kind = if diff { "working tree" } else { "viewer" };
        window.setTitle(&NSString::from_str(&format!(
            "{name} — {project_name} · {kind}"
        )));
        window.setFrame_display(frame, false);

        let status = text(
            mtm,
            "",
            NSFont::monospacedSystemFontOfSize_weight(12.0, unsafe { NSFontWeightBold }),
            INK,
        );
        status.setAlignment(NSTextAlignment::Center);
        let accessory = NSTitlebarAccessoryViewController::new(mtm);
        let holder = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(24.0, 28.0)),
        );
        add(&holder, &status);
        eq(&status.centerYAnchor(), &holder.centerYAnchor(), 0.0);
        eq(&status.leadingAnchor(), &holder.leadingAnchor(), 4.0);
        eq(&holder.trailingAnchor(), &status.trailingAnchor(), 4.0);
        accessory.setView(&holder);
        accessory.setLayoutAttribute(NSLayoutAttribute::Right);
        window.addTitlebarAccessoryViewController(&accessory);

        let body = dress(mtm, &window, WIN);
        let root = panel(mtm, None, 0.0);
        add(&body, &root);
        fill(&root, &body);

        let bar = panel(mtm, None, 0.0);
        add(&root, &bar);
        eq(&bar.topAnchor(), &root.topAnchor(), 0.0);
        fill_width(&bar, &root);
        height_of(&bar, if diff { 40.0 } else { 29.0 });
        let path_label = text(
            mtm,
            path,
            NSFont::monospacedSystemFontOfSize_weight(12.0, 0.0),
            INK,
        );
        shrinks(&path_label);
        add(&bar, &path_label);
        eq(&path_label.leadingAnchor(), &bar.leadingAnchor(), 10.0);
        eq(&path_label.centerYAnchor(), &bar.centerYAnchor(), 0.0);

        let line = panel(mtm, Some(hex(LINE)), 0.0);
        add(&root, &line);
        eq(&line.topAnchor(), &bar.bottomAnchor(), 0.0);
        fill_width(&line, &root);
        height_of(&line, 1.0);

        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), NSRect::ZERO);
        scroll.setBackgroundColor(&hex(CODE_BG));
        scroll.setDrawsBackground(true);
        scroll.setHasVerticalScroller(true);
        scroll.setHasHorizontalScroller(true);
        scroll.setAutohidesScrollers(true);
        add(&root, &scroll);
        eq(&scroll.topAnchor(), &line.bottomAnchor(), 0.0);
        eq(&scroll.bottomAnchor(), &root.bottomAnchor(), 0.0);
        fill_width(&scroll, &root);

        let empty = panel(mtm, Some(hex(WIN)), 0.0);
        add(&root, &empty);
        eq(&empty.topAnchor(), &line.bottomAnchor(), 0.0);
        eq(&empty.bottomAnchor(), &root.bottomAnchor(), 0.0);
        fill_width(&empty, &root);
        empty.setHidden(true);

        let table = NSTableView::initWithFrame(NSTableView::alloc(mtm), NSRect::ZERO);
        let column =
            NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), ns_string!("code"));
        table.addTableColumn(&column);
        table.setColumnAutoresizingStyle(NSTableViewColumnAutoresizingStyle::NoColumnAutoresizing);
        table.setHeaderView(None);
        table.setStyle(NSTableViewStyle::Plain);
        table.setRowHeight(ROW_HEIGHT);
        table.setIntercellSpacing(NSSize::new(0.0, 0.0));
        table.setBackgroundColor(&hex(CODE_BG));
        table.setGridStyleMask(NSTableViewGridLineStyle::GridNone);
        table.setSelectionHighlightStyle(NSTableViewSelectionHighlightStyle::None);
        table.setFocusRingType(NSFocusRingType::None);
        scroll.setDocumentView(Some(&table));

        let diff_bar = diff.then(|| DiffBar::new(mtm, &bar, &path_label));
        if !diff {
            eq(&bar.trailingAnchor(), &path_label.trailingAnchor(), 10.0);
        }
        let (segments, open_button, switch_ends) = match diff_bar {
            Some(b) => (b.segments, Some(b.open), Some((b.to_button, b.to_edge))),
            None => (Vec::new(), None, None),
        };
        let this = Self::alloc(mtm).set_ivars(Ivars {
            key,
            git_dir: RefCell::new(git_dir),
            window,
            scroll,
            table,
            column,
            empty,
            status,
            segments,
            open_button,
            switch_ends,
            split: Cell::new(false),
            body: RefCell::new(Body::Loading),
            stamps: Cell::new(None),
            reading: Cell::new(false),
            again: Cell::new(false),
            closed: Cell::new(false),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        let target: &AnyObject = this.as_ref();
        for segment in &this.ivars().segments {
            unsafe { segment.setTarget(Some(target)) };
        }
        if let Some(open) = &this.ivars().open_button {
            unsafe { open.setTarget(Some(target)) };
        }

        let ivars = this.ivars();
        ivars
            .window
            .setDelegate(Some(ProtocolObject::from_ref(&*this)));
        unsafe {
            ivars
                .table
                .setDataSource(Some(ProtocolObject::from_ref(&*this)));
            ivars
                .table
                .setDelegate(Some(ProtocolObject::from_ref(&*this)));
            let clip = ivars.scroll.contentView();
            clip.setPostsFrameChangedNotifications(true);
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                &this,
                sel!(resized:),
                Some(NSViewFrameDidChangeNotification),
                Some(&clip),
            );
        }
        this.check();
        this
    }

    pub fn place(&self, after: Option<NSPoint>) -> NSPoint {
        let window = &self.ivars().window;
        match after {
            Some(p) => window.setFrameTopLeftPoint(p),
            None => window.center(),
        }
        let on_screen = window.screen().is_some_and(|screen| {
            let (w, s) = (window.frame(), screen.visibleFrame());
            w.origin.x + w.size.width <= s.origin.x + s.size.width && w.origin.y >= s.origin.y
        });
        if !on_screen {
            window.center();
        }
        let frame = window.frame();
        NSPoint::new(frame.origin.x, frame.origin.y + frame.size.height)
    }

    pub fn show(&self) {
        let window = &self.ivars().window;
        window.deminiaturize(None);
        window.makeKeyAndOrderFront(None);
    }

    pub fn set_status(&self, status: Option<Status>) {
        let label = &self.ivars().status;
        match status {
            Some(status) => {
                label.setStringValue(&NSString::from_str(status.letter()));
                label.setTextColor(Some(&hex(super::file_list::status_color(status))));
            }
            None => label.setStringValue(ns_string!("")),
        }
    }

    pub fn files_changed(&self, git_dir: Option<PathBuf>) {
        let ivars = self.ivars();
        ivars.git_dir.replace(git_dir);
        if ivars.window.isKeyWindow() {
            self.check();
        }
    }

    fn check(&self) {
        let ivars = self.ivars();
        if ivars.closed.get() {
            return;
        }
        if ivars.reading.get() {
            ivars.again.set(true);
            return;
        }
        ivars.reading.set(true);
        let (project, path, view) = ivars.key.clone();
        let git_dir = ivars.git_dir.borrow().clone();
        let known = ivars.stamps.get();
        in_background(
            self,
            self.mtm(),
            move || {
                let now = stamps(&project.join(&path), git_dir.as_deref());
                (known != Some(now)).then(|| load(&project, &path, view, git_dir.as_deref()))
            },
            |this, loaded| {
                let ivars = this.ivars();
                ivars.reading.set(false);
                if let Some(loaded) = loaded
                    && !ivars.closed.get()
                {
                    this.apply(loaded);
                }
                if ivars.again.replace(false) {
                    this.check();
                }
            },
        );
    }

    fn apply(&self, loaded: Loaded) {
        let ivars = self.ivars();
        ivars.stamps.set(Some(loaded.stamps));
        if let (Some(open), Some((to_button, to_edge))) = (&ivars.open_button, &ivars.switch_ends) {
            open.setHidden(!loaded.exists);
            to_edge.setActive(!loaded.exists);
            to_button.setActive(loaded.exists);
        }
        let empty = match &loaded.body {
            Body::Empty(title, detail) => Some((*title, detail.clone())),
            _ => None,
        };
        ivars.body.replace(loaded.body);
        ivars.empty.setHidden(empty.is_none());
        ivars.scroll.setHidden(empty.is_some());
        if let Some((title, detail)) = empty {
            for view in ivars.empty.subviews().iter() {
                view.removeFromSuperview();
            }
            let doc = panel(self.mtm(), None, 0.0);
            add(&ivars.empty, &doc);
            eq(&doc.topAnchor(), &ivars.empty.topAnchor(), 0.0);
            fill_width(&doc, &ivars.empty);
            empty_view(self.mtm(), &doc, title, &detail);
        }
        self.show_layout();
    }

    fn show_layout(&self) {
        let ivars = self.ivars();
        let split = ivars.split.get();
        for (i, segment) in ivars.segments.iter().enumerate() {
            segment.set_selected((i == 1) == split);
        }
        ivars.scroll.setHasHorizontalScroller(!split);
        self.size_column();
        ivars.table.reloadData();
    }

    fn size_column(&self) {
        let ivars = self.ivars();
        let chars = match &*ivars.body.borrow() {
            Body::Diff { width, .. } if !ivars.split.get() => {
                2.0 * NUMBER + SIGN + *width as f64 * char_width() + CODE_PAD
            }
            Body::File { width, .. } => BAR + FILE_NUMBER + *width as f64 * char_width() + CODE_PAD,
            _ => 0.0,
        };
        let visible = ivars.scroll.contentView().bounds().size.width;
        let width = chars.max(visible).ceil();
        if ivars.column.width() != width {
            ivars.column.setWidth(width);
        }
    }

    fn row_data(&self, index: usize) -> Option<RowData> {
        let ivars = self.ivars();
        let body = ivars.body.borrow();
        Some(match &*body {
            Body::Diff {
                lines,
                pairs,
                old_spans,
                new_spans,
                ..
            } => {
                let spans = |line: &Line| match line.new_no {
                    Some(n) => spans_at(new_spans, Some(n)),
                    None => spans_at(old_spans, line.old_no),
                };
                if ivars.split.get() {
                    let (left, right) = pairs.get(index)?;
                    let half = |line: &Option<Line>, new: bool| {
                        line.as_ref().map(|l| Half {
                            kind: l.kind,
                            number: number(if new { l.new_no } else { l.old_no }),
                            code: code(&l.text, spans(l)),
                        })
                    };
                    RowData::Split(half(left, false), half(right, true))
                } else {
                    let line = lines.get(index)?;
                    RowData::Inline {
                        kind: line.kind,
                        old: number(line.old_no),
                        new: number(line.new_no),
                        code: code(&line.text, spans(line)),
                    }
                }
            }
            Body::File {
                lines,
                spans,
                marks,
                ..
            } => RowData::File {
                mark: marks.get(index).copied().unwrap_or(Mark::None),
                number: number(Some(index as u32 + 1)),
                code: code(lines.get(index)?, spans.get(index)),
            },
            Body::Loading | Body::Empty(..) => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_count_to_the_next_stop_of_four() {
        assert_eq!(display_width("ab"), 2);
        assert_eq!(display_width("\tx"), 5);
        assert_eq!(display_width("ab\tc"), 5);
        assert_eq!(widest(["a", "\t\t", "abc"].into_iter()), 8);
    }
}
