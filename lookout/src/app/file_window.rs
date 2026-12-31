use std::cell::{Cell, RefCell};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSAccessibility, NSApplication, NSAttributedStringNSStringDrawing, NSBackingStoreType,
    NSBezierPath, NSControl, NSControlTextEditingDelegate, NSCursor, NSEvent, NSEventMask,
    NSEventModifierFlags, NSEventTrackingRunLoopMode, NSEventType, NSFocusRingType, NSFont,
    NSFontAttributeName, NSFontManager, NSFontTraitMask, NSFontWeightBold,
    NSForegroundColorAttributeName, NSGlassEffectView, NSGraphicsContext, NSLayoutConstraint,
    NSPasteboard, NSPasteboardTypeString, NSResponder, NSScrollView, NSTableColumn, NSTableView,
    NSTableViewColumnAutoresizingStyle, NSTableViewDataSource, NSTableViewDelegate,
    NSTableViewGridLineStyle, NSTableViewSelectionHighlightStyle, NSTableViewStyle,
    NSTextAlignment, NSTextDelegate, NSTextField, NSTextView, NSTextViewDelegate, NSView,
    NSViewFrameDidChangeNotification, NSWindow, NSWindowDelegate, NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{
    NSAttributedString, NSAttributedStringKey, NSDate, NSDictionary, NSMutableAttributedString,
    NSNotification, NSNotificationCenter, NSPoint, NSRect, NSSize, NSString, NSURL, ns_string,
};

use lookout::diff::{self, Kind as LineKind, Line, Mark};
use lookout::git::{self, Status, Text};
use lookout::history;
use lookout::markdown;
use lookout::selection::{self, Pos, TAB, display_width, snap, widest};
use lookout::syntax::{self, Span};

use super::in_background;
use super::list_view::empty_view;
use super::preview;
use super::style::{
    ACC, ADD_BG, CODE_BG, CODE_SEL, DEL_BG, DIM, GREEN, GlassSegment, GroupItem, HATCH, INK, Icon,
    LINE, LINE_NO, Panel, RED, Rgba, WIN, add, at_most, eq, fill_width, glass_icon_group,
    glass_segment, height_of, hex, panel, quiet_window, set_group_target, shrinks, text,
};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum View {
    Diff,
    File,
    /// A commit's change to the file, compared with its first parent.
    Commit(String),
    Preview,
    Head,
}

pub type Key = (PathBuf, String, View);

const POINT: f64 = 12.5;
const MIN_POINT: f64 = 9.0;
const MAX_POINT: f64 = 32.0;
const ROW_HEIGHT: f64 = 20.0;
const BAR: f64 = 4.0;
const NUMBER_PAD: f64 = 8.0;
const CODE_PAD: f64 = 20.0;
const TOO_BIG: &str = "Lookout shows files up to 8 MB.";

type Stamp = Option<(SystemTime, u64)>;
type Stamps = (Stamp, u64);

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
    Preview(String),
}

struct Loaded {
    stamps: Stamps,
    body: Body,
    exists: bool,
    /// The bar's `<parent> → <hash>`, for a commit diff.
    versus: Option<String>,
}

fn stamp(path: &Path) -> Stamp {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

// As VS Code: any change among the git folder's own entries counts, except index.lock.
pub fn git_stamp(git_dir: &Path) -> u64 {
    let mut entries: Vec<_> = std::fs::read_dir(git_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name() != "index.lock")
        .map(|e| (e.file_name(), stamp(&e.path())))
        .collect();
    entries.sort();
    let mut hasher = DefaultHasher::new();
    entries.hash(&mut hasher);
    hasher.finish()
}

fn stamps(file: &Path, git_dir: Option<&Path>) -> Stamps {
    (stamp(file), git_dir.map_or(0, git_stamp))
}

fn binary() -> Body {
    Body::Empty("Binary file", "Lookout shows text files only.".into())
}

fn too_big() -> Body {
    Body::Empty("File too large", TOO_BIG.into())
}

fn diff_body(name: &str, old: Result<Text, String>, new: Option<String>) -> Body {
    let old = match old {
        Err(e) => return Body::Empty("Couldn't read the repository", e),
        Ok(Text::Binary) => return binary(),
        Ok(Text::TooBig) => return too_big(),
        Ok(Text::Missing) if new.is_none() => {
            return Body::Empty("Nothing to compare", String::new());
        }
        Ok(Text::Missing) => None,
        Ok(Text::Text(old)) => Some(diff::one_ending(old)),
    };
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

fn commit_body(project: &Path, path: &str, name: &str, hash: &str) -> (Body, String) {
    let parent = match history::first_parent(project, hash) {
        Ok(parent) => parent,
        Err(e) => {
            return (
                Body::Empty("Couldn't read the repository", e),
                String::new(),
            );
        }
    };
    let versus = format!(
        "{} → {}",
        parent.as_deref().map_or("empty", history::short),
        history::short(hash)
    );
    let new = match git::blob_text(project, hash, path) {
        Err(e) => return (Body::Empty("Couldn't read the repository", e), versus),
        Ok(Text::Binary) => return (binary(), versus),
        Ok(Text::TooBig) => return (too_big(), versus),
        Ok(Text::Missing) => None,
        Ok(Text::Text(new)) => Some(diff::one_ending(new)),
    };
    let old = parent.map_or(Ok(Text::Missing), |p| git::blob_text(project, &p, path));
    (diff_body(name, old, new), versus)
}

fn file_body(name: &str, text: String, marks: Vec<Mark>) -> Body {
    Body::File {
        spans: syntax::highlight(name, &text),
        width: widest(text.lines()),
        lines: text.lines().map(str::to_string).collect(),
        marks,
    }
}

fn load(project: &Path, path: &str, view: &View, git_dir: Option<&Path>) -> Loaded {
    let file = project.join(path);
    let stamps = stamps(&file, git_dir);
    let name = path.rsplit('/').next().unwrap_or(path);
    if let View::Commit(hash) = view {
        let (body, versus) = commit_body(project, path, name, hash);
        return Loaded {
            stamps,
            body,
            exists: file.is_file(),
            versus: Some(versus),
        };
    }
    if *view == View::Head {
        let body = match git::blob_text(project, "HEAD", path) {
            Err(e) => Body::Empty("Couldn't read the repository", e),
            Ok(Text::Binary) => binary(),
            Ok(Text::TooBig) => too_big(),
            Ok(Text::Missing) => Body::Empty("Not in the last commit", String::new()),
            Ok(Text::Text(text)) => file_body(name, diff::one_ending(text), Vec::new()),
        };
        return Loaded {
            stamps,
            body,
            exists: file.is_file(),
            versus: None,
        };
    }
    let new = match git::read_text(&file) {
        Text::Text(text) => Text::Text(diff::one_ending(text)),
        other => other,
    };
    let exists = !matches!(new, Text::Missing);
    let body = match new {
        Text::Binary => binary(),
        Text::TooBig => too_big(),
        _ if *view == View::Diff => {
            let new = match new {
                Text::Text(new) => Some(new),
                _ => None,
            };
            diff_body(name, git::blob_text(project, "HEAD", path), new)
        }
        Text::Missing => Body::Empty(
            "File no longer exists",
            "It was deleted from the working tree.".into(),
        ),
        Text::Text(new) if *view == View::Preview => Body::Preview(new),
        Text::Text(new) => {
            let head = git_dir.map(|_| git::blob_text(project, "HEAD", path));
            let marks = match head {
                Some(Ok(Text::Text(old))) => {
                    diff::marks(&diff::lines(Some(&diff::one_ending(old)), Some(&new)))
                }
                Some(Ok(Text::Missing)) => diff::marks(&diff::lines(None, Some(&new))),
                _ => Vec::new(),
            };
            file_body(name, new, marks)
        }
    };
    Loaded {
        stamps,
        body,
        exists,
        versus: None,
    }
}

pub(super) struct Sizes {
    point: f64,
    fonts: [Retained<NSFont>; 4],
    char_width: f64,
    row: f64,
    text_top: f64,
    number: f64,
    file_number: f64,
    sign: f64,
}

impl Sizes {
    fn new(mtm: MainThreadMarker, point: f64) -> Self {
        let regular = NSFont::monospacedSystemFontOfSize_weight(point, 0.0);
        let bold = NSFont::monospacedSystemFontOfSize_weight(point, unsafe { NSFontWeightBold });
        let italic = |font: &NSFont| {
            NSFontManager::sharedFontManager(mtm)
                .convertFont_toHaveTrait(font, NSFontTraitMask::ItalicFontMask)
        };
        let row = (ROW_HEIGHT * point / POINT).round();
        let text_top = (row - (regular.ascender() - regular.descender() + regular.leading())) / 2.0;
        let mut sizes = Self {
            point,
            fonts: [italic(&regular), italic(&bold), regular, bold],
            char_width: 0.0,
            row,
            text_top,
            number: 3.4 * point,
            file_number: 3.6 * point,
            sign: 1.6 * point,
        };
        sizes.char_width = sizes.styled("0", None, false, false).size().width;
        sizes
    }

    pub(super) fn scale(&self) -> f64 {
        self.point / POINT
    }

    fn font(&self, bold: bool, italic: bool) -> &NSFont {
        &self.fonts[usize::from(!italic) * 2 + usize::from(bold)]
    }

    fn styled(
        &self,
        value: &str,
        color: Option<u32>,
        bold: bool,
        italic: bool,
    ) -> Retained<NSAttributedString> {
        let font = self.font(bold, italic);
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

    pub(super) fn code(
        &self,
        line: &str,
        spans: Option<&Vec<Span>>,
    ) -> Retained<NSAttributedString> {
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
            out.appendAttributedString(&self.styled(&expanded, color, bold, italic));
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

    fn number_label(&self, n: Option<u32>) -> Option<Retained<NSAttributedString>> {
        n.map(|n| self.styled(&n.to_string(), Some(LINE_NO), false, false))
    }

    fn sign_label(&self, kind: LineKind) -> Option<Retained<NSAttributedString>> {
        match kind {
            LineKind::Same => None,
            LineKind::Add => Some(self.styled("+", Some(GREEN), false, false)),
            LineKind::Del => Some(self.styled("−", Some(RED), false, false)),
        }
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
    sizes: Rc<Sizes>,
    /// The row's top in the table, so hatching lines up from row to row.
    top: f64,
    selection: Cell<Option<(bool, usize, usize)>>,
}

fn fill_rect(s: &Sizes, x: f64, width: f64, color: impl Into<Rgba>) {
    hex(color).setFill();
    NSBezierPath::fillRect(NSRect::new(NSPoint::new(x, 0.0), NSSize::new(width, s.row)));
}

fn right_aligned(s: &Sizes, value: &NSAttributedString, right: f64) {
    let width = value.size().width;
    value.drawAtPoint(NSPoint::new(right - NUMBER_PAD - width, s.text_top));
}

fn centered(s: &Sizes, value: &NSAttributedString, x: f64, width: f64) {
    let w = value.size().width;
    value.drawAtPoint(NSPoint::new(x + (width - w) / 2.0, s.text_top));
}

fn line_fill(kind: LineKind) -> Option<Rgba> {
    match kind {
        LineKind::Same => None,
        LineKind::Add => Some(ADD_BG),
        LineKind::Del => Some(DEL_BG),
    }
}

fn paint_selection(s: &Sizes, x: f64, (from, to): (usize, usize)) {
    let cw = s.char_width;
    fill_rect(s, x + from as f64 * cw, (to - from) as f64 * cw, CODE_SEL);
}

fn hatch(s: &Sizes, x: f64, width: f64, top: f64) {
    let row = s.row;
    fill_rect(s, x, width, CODE_BG);
    NSGraphicsContext::saveGraphicsState_class();
    NSBezierPath::clipRect(NSRect::new(NSPoint::new(x, 0.0), NSSize::new(width, row)));
    hex(HATCH).setStroke();
    let path = NSBezierPath::bezierPath();
    path.setLineWidth(4.0);
    // Stripes 4 pt wide and 4 pt apart, at 45°, so the period along x is 8√2.
    let period = 8.0 * std::f64::consts::SQRT_2;
    let first = ((x + top) / period).floor() - 1.0;
    let last = ((x + width + row + top) / period).ceil() + 1.0;
    let mut k = first;
    while k <= last {
        let start = k * period - top;
        path.moveToPoint(NSPoint::new(start, 0.0));
        path.lineToPoint(NSPoint::new(start - row, row));
        k += 1.0;
    }
    path.stroke();
    NSGraphicsContext::restoreGraphicsState_class();
}

fn draw_half(
    s: &Sizes,
    half: Option<&Half>,
    x: f64,
    width: f64,
    top: f64,
    selection: Option<(usize, usize)>,
) {
    let Some(half) = half else {
        return hatch(s, x, width, top);
    };
    if let Some(color) = line_fill(half.kind) {
        fill_rect(s, x, width, color);
    }
    NSGraphicsContext::saveGraphicsState_class();
    NSBezierPath::clipRect(NSRect::new(NSPoint::new(x, 0.0), NSSize::new(width, s.row)));
    if let Some(span) = selection {
        paint_selection(s, x + s.number + s.sign, span);
    }
    if let Some(n) = &half.number {
        right_aligned(s, n, x + s.number);
    }
    if let Some(mark) = s.sign_label(half.kind) {
        centered(s, &mark, x + s.number, s.sign);
    }
    half.code
        .drawAtPoint(NSPoint::new(x + s.number + s.sign, s.text_top));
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
            let s = &*ivars.sizes;
            let selection = ivars.selection.get();
            let on = |right: bool| {
                selection.and_then(|(r, from, to)| (r == right).then_some((from, to)))
            };
            match &ivars.data {
                RowData::Inline { kind, old, new, code } => {
                    if let Some(color) = line_fill(*kind) {
                        fill_rect(s, 0.0, width, color);
                    }
                    if let Some(n) = old {
                        right_aligned(s, n, s.number);
                    }
                    if let Some(n) = new {
                        right_aligned(s, n, 2.0 * s.number);
                    }
                    if let Some(mark) = s.sign_label(*kind) {
                        centered(s, &mark, 2.0 * s.number, s.sign);
                    }
                    if let Some(span) = on(false) {
                        paint_selection(s, 2.0 * s.number + s.sign, span);
                    }
                    code.drawAtPoint(NSPoint::new(2.0 * s.number + s.sign, s.text_top));
                }
                RowData::Split(left, right) => {
                    let half = half_width(width);
                    draw_half(s, left.as_ref(), 0.0, half, ivars.top, on(false));
                    fill_rect(s, half, 1.0, LINE);
                    let rest = width - half - 1.0;
                    draw_half(s, right.as_ref(), half + 1.0, rest, ivars.top, on(true));
                }
                RowData::File { mark, number, code } => {
                    match mark {
                        Mark::Added => fill_rect(s, 0.0, BAR, GREEN),
                        Mark::Changed => fill_rect(s, 0.0, BAR, ACC),
                        Mark::None => {}
                    }
                    if let Some(n) = number {
                        right_aligned(s, n, BAR + s.file_number);
                    }
                    if let Some(span) = on(false) {
                        paint_selection(s, BAR + s.file_number, span);
                    }
                    code.drawAtPoint(NSPoint::new(BAR + s.file_number, s.text_top));
                }
            }
        }

        #[unsafe(method(isAccessibilityElement))]
        fn is_accessibility_element(&self) -> bool {
            true
        }

        #[unsafe(method_id(accessibilityRole))]
        fn accessibility_role(&self) -> Option<Retained<NSString>> {
            Some(NSString::from_str("AXStaticText"))
        }

        #[unsafe(method_id(accessibilityLabel))]
        fn accessibility_label(&self) -> Option<Retained<NSString>> {
            Some(NSString::from_str("code line"))
        }

        #[unsafe(method_id(accessibilityValue))]
        fn accessibility_value(&self) -> Option<Retained<NSString>> {
            Some(NSString::from_str(&ax_line(&self.ivars().data)))
        }
    }
);

fn ax_mark(kind: LineKind) -> &'static str {
    match kind {
        LineKind::Same => "  ",
        LineKind::Add => "+ ",
        LineKind::Del => "− ",
    }
}

fn ax_half(half: Option<&Half>) -> String {
    half.map_or_else(
        || "▨".to_string(),
        |h| format!("{}{}", ax_mark(h.kind), h.code.string()),
    )
}

fn ax_line(data: &RowData) -> String {
    match data {
        RowData::Inline { kind, code, .. } => format!("{}{}", ax_mark(*kind), code.string()),
        RowData::Split(left, right) => {
            format!("{} │ {}", ax_half(left.as_ref()), ax_half(right.as_ref()))
        }
        RowData::File { mark, code, .. } => {
            let bar = match mark {
                Mark::Added => "+ ",
                Mark::Changed => "~ ",
                Mark::None => "  ",
            };
            format!("{bar}{}", code.string())
        }
    }
}

fn half_width(width: f64) -> f64 {
    ((width - 1.0) / 2.0).floor()
}

fn code_row(
    mtm: MainThreadMarker,
    data: RowData,
    sizes: Rc<Sizes>,
    top: f64,
    selection: Option<(bool, usize, usize)>,
) -> Retained<CodeRow> {
    let this = CodeRow::alloc(mtm).set_ivars(RowIvars {
        data,
        sizes,
        top,
        selection: Cell::new(selection),
    });
    unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] }
}

define_class!(
    #[unsafe(super(NSTableView, NSControl, NSView, NSResponder))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutCodeTable"]
    struct CodeTable;

    impl CodeTable {
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            if let Some(window) = self.window() {
                window.makeFirstResponder(Some(self));
            }
            let extend = event.modifierFlags().contains(NSEventModifierFlags::Shift);
            let Some(owner) = self.owner() else {
                return;
            };
            owner.mouse_down(self.point(event), event.clickCount(), extend);
            self.track(&owner);
        }

        // As VS Code's scrollBeyondLastLine; a scroll view bottom inset made only the top row clickable.
        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            let row = self.rowHeight();
            let rows = self.numberOfRows() as f64 * row;
            let visible = self
                .enclosingScrollView()
                .map_or(0.0, |s| s.contentSize().height);
            let height = size.height.max(rows + (visible - row).max(0.0));
            let size = NSSize::new(size.width, height);
            let _: () = unsafe { msg_send![super(self), setFrameSize: size] };
        }

        #[unsafe(method(copy:))]
        fn copy(&self, _sender: Option<&AnyObject>) {
            if let Some(owner) = self.owner() {
                owner.copy_selection();
            }
        }

        #[unsafe(method_id(accessibilityValue))]
        fn accessibility_value(&self) -> Option<Retained<NSString>> {
            let text = self.owner().and_then(|o| o.selected_text());
            Some(NSString::from_str(text.as_deref().unwrap_or_default()))
        }

        #[unsafe(method(selectAll:))]
        fn select_all(&self, _sender: Option<&AnyObject>) {
            if let Some(owner) = self.owner() {
                owner.select_all();
            }
        }

        #[unsafe(method(resetCursorRects))]
        fn reset_cursor_rects(&self) {
            self.addCursorRect_cursor(self.visibleRect(), &NSCursor::IBeamCursor());
        }
    }
);

impl CodeTable {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        unsafe { msg_send![Self::alloc(mtm), initWithFrame: NSRect::ZERO] }
    }

    // A mouse held still past the edge sends no drags, so periodic events keep it scrolling.
    fn track(&self, owner: &FileWindow) {
        let Some(window) = self.window() else {
            return;
        };
        let mask = NSEventMask::LeftMouseDragged
            | NSEventMask::LeftMouseUp
            | NSEventMask::Periodic
            | NSEventMask::ScrollWheel;
        let mut last: Option<Retained<NSEvent>> = None;
        NSEvent::startPeriodicEventsAfterDelay_withPeriod(0.1, 0.05);
        while let Some(next) = window.nextEventMatchingMask_untilDate_inMode_dequeue(
            mask,
            Some(&NSDate::distantFuture()),
            unsafe { NSEventTrackingRunLoopMode },
            true,
        ) {
            match next.r#type() {
                NSEventType::LeftMouseUp => break,
                NSEventType::LeftMouseDragged => last = Some(next),
                NSEventType::ScrollWheel => {
                    if let Some(scroll) = self.enclosingScrollView() {
                        scroll.scrollWheel(&next);
                    }
                    owner.mouse_dragged(self.point(&next));
                    continue;
                }
                _ => {}
            }
            let Some(last) = &last else {
                continue;
            };
            self.autoscroll(last);
            owner.mouse_dragged(self.point(last));
        }
        NSEvent::stopPeriodicEvents();
    }

    fn point(&self, event: &NSEvent) -> NSPoint {
        self.convertPoint_fromView(event.locationInWindow(), None)
    }

    fn owner(&self) -> Option<Retained<FileWindow>> {
        let delegate = unsafe { self.delegate() }?;
        let object: &AnyObject = delegate.as_ref();
        object.downcast_ref::<FileWindow>().map(|w| w.retain())
    }
}

define_class!(
    #[unsafe(super(NSScrollView, NSView, NSResponder))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutCodeScroll"]
    struct CodeScroll;

    impl CodeScroll {
        // The View menu's Bigger item holds ⌘+, so ⌘= (the same key without Shift) is caught here.
        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
            let flags = event.modifierFlags() & NSEventModifierFlags::DeviceIndependentFlagsMask;
            let key = event.charactersIgnoringModifiers().map(|c| c.to_string());
            if flags == NSEventModifierFlags::Command && key.as_deref() == Some("=") {
                let app = NSApplication::sharedApplication(self.mtm());
                unsafe { app.sendAction_to_from(sel!(makeTextLarger:), None, Some(self)) }
            } else {
                unsafe { msg_send![super(self), performKeyEquivalent: event] }
            }
        }
    }
);

impl CodeScroll {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        unsafe { msg_send![Self::alloc(mtm), initWithFrame: NSRect::ZERO] }
    }
}

pub struct Ivars {
    key: Key,
    sizes: RefCell<Rc<Sizes>>,
    git_dir: RefCell<Option<PathBuf>>,
    window: Retained<NSWindow>,
    scroll: Retained<NSScrollView>,
    table: Retained<NSTableView>,
    preview: Option<Retained<NSTextView>>,
    column: Retained<NSTableColumn>,
    empty: Retained<Panel>,
    status: Retained<NSTextField>,
    segment: Option<Retained<GlassSegment>>,
    open_button: Option<Retained<NSGlassEffectView>>,
    versus: Option<Retained<NSTextField>>,
    /// The switch ends at the Open file button, or at the bar's edge while the button is hidden.
    switch_ends: Option<(Retained<NSLayoutConstraint>, Retained<NSLayoutConstraint>)>,
    split: Cell<bool>,
    selection: Cell<Option<(Pos, Pos)>>,
    right: Cell<bool>,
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
        #[unsafe(method(windowDidMiniaturize:))]
        fn window_did_miniaturize(&self, _note: &NSNotification) {
            super::windows_changed(&self.ivars().key.0);
        }

        #[unsafe(method(windowDidDeminiaturize:))]
        fn window_did_deminiaturize(&self, _note: &NSNotification) {
            super::windows_changed(&self.ivars().key.0);
        }

        #[unsafe(method(windowDidBecomeKey:))]
        fn window_did_become_key(&self, _note: &NSNotification) {
            self.check();
            super::front_window_changed(&self.ivars().key.0);
        }

        #[unsafe(method(windowDidResignKey:))]
        fn window_did_resign_key(&self, _note: &NSNotification) {
            super::front_window_changed(&self.ivars().key.0);
        }

        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _note: &NSNotification) {
            let ivars = self.ivars();
            ivars.closed.set(true);
            ivars.window.setDelegate(None);
            if let Some(text) = &ivars.preview {
                text.setDelegate(None);
            }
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
        fn set_layout(&self, sender: &GlassSegment) {
            let split = sender.selected() == 1;
            let ivars = self.ivars();
            if ivars.split.replace(split) != split {
                ivars.selection.set(None);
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
            self.size_bottom();
        }

        #[unsafe(method(makeTextLarger:))]
        fn make_text_larger(&self, _sender: Option<&AnyObject>) {
            self.set_point(self.text_point() + 1.0);
        }

        #[unsafe(method(makeTextSmaller:))]
        fn make_text_smaller(&self, _sender: Option<&AnyObject>) {
            self.set_point(self.text_point() - 1.0);
        }

        #[unsafe(method(makeTextStandardSize:))]
        fn make_text_standard_size(&self, _sender: Option<&AnyObject>) {
            self.set_point(POINT);
        }
    }

    unsafe impl NSTableViewDataSource for FileWindow {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn number_of_rows(&self, _table: &NSTableView) -> isize {
            self.row_count() as isize
        }
    }

    unsafe impl NSControlTextEditingDelegate for FileWindow {}

    unsafe impl NSTextDelegate for FileWindow {}

    unsafe impl NSTextViewDelegate for FileWindow {
        #[unsafe(method(textView:clickedOnLink:atIndex:))]
        fn clicked_on_link(&self, _view: &NSTextView, link: &AnyObject, _index: usize) -> bool {
            self.follow_link(link);
            true
        }
    }

    unsafe impl NSTableViewDelegate for FileWindow {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for_row(
            &self,
            _table: &NSTableView,
            _column: Option<&NSTableColumn>,
            index: isize,
        ) -> Option<Retained<NSView>> {
            let row = usize::try_from(index).ok();
            row.and_then(|row| {
                let data = self.row_data(row)?;
                let sizes = self.ivars().sizes.borrow().clone();
                let top = index as f64 * sizes.row;
                let view = code_row(self.mtm(), data, sizes, top, self.row_selection(row));
                Some(Retained::into_super(view))
            })
        }
    }
);

struct DiffBar {
    versus: Retained<NSTextField>,
    segment: Retained<GlassSegment>,
    open: Retained<NSGlassEffectView>,
    to_button: Retained<NSLayoutConstraint>,
    to_edge: Retained<NSLayoutConstraint>,
}

impl DiffBar {
    fn new(mtm: MainThreadMarker, bar: &Panel, path_label: &NSTextField, versus: &str) -> Self {
        let vs = text(mtm, versus, NSFont::systemFontOfSize(12.0), DIM);
        add(bar, &vs);
        eq(&vs.leadingAnchor(), &path_label.trailingAnchor(), 8.0);
        eq(&vs.centerYAnchor(), &bar.centerYAnchor(), 0.0);

        let segment = glass_segment(
            mtm,
            "diff.layout",
            &[("Inline", "diff.inline"), ("Side by side", "diff.split")],
            0,
            sel!(setLayout:),
            None,
        );
        add(bar, &segment);
        eq(&segment.centerYAnchor(), &bar.centerYAnchor(), 0.0);
        at_most(&vs.trailingAnchor(), &segment.leadingAnchor(), -8.0);

        let open = glass_icon_group(
            mtm,
            &[GroupItem {
                icon: Icon::Symbol("doc.text"),
                action: sel!(openFile:),
                side: 15.0,
                label: "Open file",
                id: "diff.openFile",
                tag: 0,
            }],
            None,
        );
        add(bar, &open);
        eq(&bar.trailingAnchor(), &open.trailingAnchor(), 10.0);
        eq(&open.centerYAnchor(), &bar.centerYAnchor(), 0.0);
        open.setHidden(true);
        let to_button = segment
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&open.leadingAnchor(), -8.0);
        let to_edge = segment
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&bar.trailingAnchor(), -10.0);
        to_edge.setActive(true);
        Self {
            versus: vs,
            segment,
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
        let diff = matches!(view, View::Diff | View::Commit(_));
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
        let title = match view {
            View::Commit(hash) => format!("{name} — {project_name} · {}", history::short(hash)),
            View::Preview => format!("{name} — Preview"),
            View::Head => format!("{name} — HEAD"),
            _ => format!("{name} — {project_name}"),
        };
        window.setFrame_display(frame, false);
        let quiet = quiet_window(mtm, &window, WIN, &title);

        let status = text(
            mtm,
            "",
            NSFont::monospacedSystemFontOfSize_weight(12.0, unsafe { NSFontWeightBold }),
            INK,
        );
        status.setAlignment(NSTextAlignment::Center);
        add(&quiet.bar, &status);
        eq(&status.centerYAnchor(), &quiet.bar.centerYAnchor(), 0.0);
        eq(&quiet.bar.trailingAnchor(), &status.trailingAnchor(), 12.0);

        let body = quiet.body;
        let root = panel(mtm, None, 0.0);
        add(&body, &root);
        eq(&root.topAnchor(), &body.topAnchor(), quiet.top);
        eq(&root.bottomAnchor(), &body.bottomAnchor(), 0.0);
        fill_width(&root, &body);

        let bar = panel(mtm, None, 0.0);
        add(&root, &bar);
        eq(&bar.topAnchor(), &root.topAnchor(), 0.0);
        fill_width(&bar, &root);
        height_of(&bar, if diff { 52.0 } else { 29.0 });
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

        let scroll = Retained::into_super(CodeScroll::new(mtm));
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

        let table = Retained::into_super(CodeTable::new(mtm));
        table.setAccessibilityIdentifier(Some(ns_string!("file.code")));
        let column =
            NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), ns_string!("code"));
        table.addTableColumn(&column);
        table.setColumnAutoresizingStyle(NSTableViewColumnAutoresizingStyle::NoColumnAutoresizing);
        table.setHeaderView(None);
        table.setStyle(NSTableViewStyle::Plain);
        let sizes = Rc::new(Sizes::new(mtm, POINT));
        table.setRowHeight(sizes.row);
        table.setIntercellSpacing(NSSize::new(0.0, 0.0));
        table.setBackgroundColor(&hex(CODE_BG));
        table.setGridStyleMask(NSTableViewGridLineStyle::GridNone);
        table.setSelectionHighlightStyle(NSTableViewSelectionHighlightStyle::None);
        // NSTableView turns off Select All (Cmd+A) unless several rows may be selected.
        table.setAllowsMultipleSelection(true);
        table.setFocusRingType(NSFocusRingType::None);
        let preview = (*view == View::Preview).then(|| preview::text_view(mtm));
        match &preview {
            Some(text) => scroll.setDocumentView(Some(text)),
            None => scroll.setDocumentView(Some(&table)),
        }

        let versus = match view {
            View::Commit(hash) => history::short(hash),
            _ => "HEAD → working tree",
        };
        let diff_bar = diff.then(|| DiffBar::new(mtm, &bar, &path_label, versus));
        if !diff {
            eq(&bar.trailingAnchor(), &path_label.trailingAnchor(), 10.0);
        }
        let (versus, segment, open_button, switch_ends) = match diff_bar {
            Some(b) => (
                Some(b.versus),
                Some(b.segment),
                Some(b.open),
                Some((b.to_button, b.to_edge)),
            ),
            None => (None, None, None, None),
        };
        let this = Self::alloc(mtm).set_ivars(Ivars {
            key,
            sizes: RefCell::new(sizes),
            git_dir: RefCell::new(git_dir),
            window,
            scroll,
            table,
            preview,
            column,
            empty,
            status,
            segment,
            open_button,
            versus,
            switch_ends,
            split: Cell::new(false),
            selection: Cell::new(None),
            right: Cell::new(false),
            body: RefCell::new(Body::Loading),
            stamps: Cell::new(None),
            reading: Cell::new(false),
            again: Cell::new(false),
            closed: Cell::new(false),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        let target: &AnyObject = this.as_ref();
        if let Some(segment) = &this.ivars().segment {
            unsafe { segment.setTarget(Some(target)) };
        }
        if let Some(open) = &this.ivars().open_button {
            set_group_target(open, target);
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
            if let Some(text) = &ivars.preview {
                text.setDelegate(Some(ProtocolObject::from_ref(&*this)));
            }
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

    pub fn window(&self) -> &NSWindow {
        &self.ivars().window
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
        // A commit never changes, so its diff is read once.
        if matches!(ivars.key.2, View::Commit(_)) && ivars.stamps.get().is_some() {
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
                (known != Some(now)).then(|| load(&project, &path, &view, git_dir.as_deref()))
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
        if let (Some(label), Some(versus)) = (&ivars.versus, &loaded.versus) {
            label.setStringValue(&NSString::from_str(versus));
        }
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
        self.show_preview();
        ivars.selection.set(None);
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
        if let Some(segment) = &ivars.segment
            && segment.selected() != usize::from(split)
        {
            segment.select(usize::from(split), false);
        }
        ivars
            .scroll
            .setHasHorizontalScroller(!split && ivars.preview.is_none());
        self.size_column();
        ivars.table.reloadData();
    }

    fn size_bottom(&self) {
        let table = &self.ivars().table;
        table.setFrameSize(table.frame().size);
    }

    fn text_point(&self) -> f64 {
        self.ivars().sizes.borrow().point
    }

    fn set_point(&self, point: f64) {
        let point = point.clamp(MIN_POINT, MAX_POINT);
        if point == self.text_point() {
            return;
        }
        let ivars = self.ivars();
        ivars.sizes.replace(Rc::new(Sizes::new(self.mtm(), point)));
        if ivars.preview.is_some() {
            return self.show_preview();
        }
        let clip = ivars.scroll.contentView();
        let first_row = (clip.bounds().origin.y / ivars.table.rowHeight()).round();
        let row = ivars.sizes.borrow().row;
        ivars.table.setRowHeight(row);
        self.size_column();
        ivars.table.reloadData();
        self.size_bottom();
        clip.scrollToPoint(NSPoint::new(clip.bounds().origin.x, first_row * row));
        ivars.scroll.reflectScrolledClipView(&clip);
    }

    fn size_column(&self) {
        let ivars = self.ivars();
        let s = ivars.sizes.borrow();
        let chars = match &*ivars.body.borrow() {
            Body::Diff { width, .. } if !ivars.split.get() => {
                2.0 * s.number + s.sign + *width as f64 * s.char_width + CODE_PAD
            }
            Body::File { width, .. } => {
                BAR + s.file_number + *width as f64 * s.char_width + CODE_PAD
            }
            _ => 0.0,
        };
        let visible = ivars.scroll.contentView().bounds().size.width;
        let width = chars.max(visible).ceil();
        if ivars.column.width() != width {
            ivars.column.setWidth(width);
        }
    }

    fn code_x(&self, right: bool) -> f64 {
        let ivars = self.ivars();
        let s = ivars.sizes.borrow();
        match &*ivars.body.borrow() {
            Body::File { .. } => BAR + s.file_number,
            _ if !ivars.split.get() => 2.0 * s.number + s.sign,
            _ if right => half_width(ivars.table.bounds().size.width) + 1.0 + s.number + s.sign,
            _ => s.number + s.sign,
        }
    }

    fn row_count(&self) -> usize {
        let ivars = self.ivars();
        match &*ivars.body.borrow() {
            Body::Diff { pairs, .. } if ivars.split.get() => pairs.len(),
            Body::Diff { lines, .. } => lines.len(),
            Body::File { lines, .. } => lines.len(),
            Body::Loading | Body::Empty(..) | Body::Preview(_) => 0,
        }
    }

    /// `None` past the last row; `Some(None)` for a hatched half.
    fn row_line(&self, row: usize) -> Option<Option<String>> {
        let ivars = self.ivars();
        let text = |line: &Option<Line>| line.as_ref().map(|l| l.text.clone());
        match &*ivars.body.borrow() {
            Body::Diff { pairs, .. } if ivars.split.get() => {
                let (left, right) = pairs.get(row)?;
                Some(text(if ivars.right.get() { right } else { left }))
            }
            Body::Diff { lines, .. } => Some(Some(lines.get(row)?.text.clone())),
            Body::File { lines, .. } => Some(Some(lines.get(row)?.clone())),
            Body::Loading | Body::Empty(..) | Body::Preview(_) => None,
        }
    }

    fn row_width(&self, row: usize) -> usize {
        self.row_line(row)
            .flatten()
            .map_or(0, |line| display_width(&line))
    }

    fn pos_at(&self, point: NSPoint) -> Pos {
        let rows = self.row_count();
        if rows == 0 || point.y < 0.0 {
            return Pos { row: 0, col: 0 };
        }
        let row = (point.y / self.ivars().table.rowHeight()) as usize;
        if row >= rows {
            let row = rows - 1;
            return Pos {
                row,
                col: self.row_width(row),
            };
        }
        let x = point.x - self.code_x(self.ivars().right.get());
        let col = (x / self.ivars().sizes.borrow().char_width)
            .round()
            .max(0.0) as usize;
        let line = self.row_line(row).flatten().unwrap_or_default();
        Pos {
            row,
            col: snap(&line, col),
        }
    }

    fn mouse_down(&self, point: NSPoint, clicks: isize, extend: bool) {
        let ivars = self.ivars();
        if self.row_count() == 0 {
            return;
        }
        if extend && let Some((anchor, _)) = ivars.selection.get() {
            ivars.selection.set(Some((anchor, self.pos_at(point))));
            return self.show_selection();
        }
        let width = ivars.table.bounds().size.width;
        ivars
            .right
            .set(ivars.split.get() && point.x > half_width(width));
        let at = self.pos_at(point);
        let line = self.row_line(at.row).flatten().unwrap_or_default();
        let pos = |col| Pos { row: at.row, col };
        let range = match clicks {
            2 => {
                let (from, to) = selection::word(&line, at.col);
                (pos(from), pos(to))
            }
            n if n >= 3 && at.row + 1 < self.row_count() => (
                pos(0),
                Pos {
                    row: at.row + 1,
                    col: 0,
                },
            ),
            n if n >= 3 => (pos(0), pos(display_width(&line))),
            _ => (at, at),
        };
        ivars.selection.set(Some(range));
        self.show_selection();
    }

    fn mouse_dragged(&self, point: NSPoint) {
        let ivars = self.ivars();
        if let Some((anchor, _)) = ivars.selection.get() {
            ivars.selection.set(Some((anchor, self.pos_at(point))));
            self.show_selection();
        }
    }

    fn selected_text(&self) -> Option<String> {
        let (a, b) = self.ivars().selection.get()?;
        let lines: Vec<Option<String>> = (a.min(b).row..=a.max(b).row)
            .map_while(|row| self.row_line(row))
            .collect();
        let rows: Vec<Option<&str>> = lines.iter().map(Option::as_deref).collect();
        Some(selection::selected(&rows, a, b))
    }

    fn copy_selection(&self) {
        let Some(text) = self.selected_text() else {
            return;
        };
        let board = NSPasteboard::generalPasteboard();
        board.clearContents();
        board.setString_forType(&NSString::from_str(&text), unsafe {
            NSPasteboardTypeString
        });
    }

    fn select_all(&self) {
        let rows = self.row_count();
        if rows == 0 {
            return;
        }
        let end = Pos {
            row: rows - 1,
            col: self.row_width(rows - 1),
        };
        self.ivars()
            .selection
            .set(Some((Pos { row: 0, col: 0 }, end)));
        self.show_selection();
    }

    fn row_selection(&self, row: usize) -> Option<(bool, usize, usize)> {
        let ivars = self.ivars();
        let (a, b) = ivars.selection.get()?;
        let (from, to) = selection::row_span(a, b, row, self.row_width(row))?;
        Some((ivars.right.get(), from, to))
    }

    fn show_selection(&self) {
        let table = &self.ivars().table;
        let rows = table.rowsInRect(table.visibleRect());
        for row in rows.location..rows.location + rows.length {
            let view = table.viewAtColumn_row_makeIfNecessary(0, row as isize, false);
            if let Some(view) = view.as_deref().and_then(|v| v.downcast_ref::<CodeRow>()) {
                view.ivars().selection.set(self.row_selection(row));
                NSView::setNeedsDisplay(view, true);
            }
        }
    }

    fn row_data(&self, index: usize) -> Option<RowData> {
        let ivars = self.ivars();
        let s = ivars.sizes.borrow();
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
                            number: s.number_label(if new { l.new_no } else { l.old_no }),
                            code: s.code(&l.text, spans(l)),
                        })
                    };
                    RowData::Split(half(left, false), half(right, true))
                } else {
                    let line = lines.get(index)?;
                    RowData::Inline {
                        kind: line.kind,
                        old: s.number_label(line.old_no),
                        new: s.number_label(line.new_no),
                        code: s.code(&line.text, spans(line)),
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
                number: s.number_label(Some(index as u32 + 1)),
                code: s.code(lines.get(index)?, spans.get(index)),
            },
            Body::Loading | Body::Empty(..) | Body::Preview(_) => return None,
        })
    }

    fn show_preview(&self) {
        let ivars = self.ivars();
        let Some(view) = &ivars.preview else {
            return;
        };
        let Body::Preview(text) = &*ivars.body.borrow() else {
            return;
        };
        let (project, path, _) = &ivars.key;
        let file = project.join(path);
        let dir = file.parent().unwrap_or(project.as_path());
        let styled = preview::styled(&markdown::blocks(text), dir, &ivars.sizes.borrow());
        if let Some(storage) = unsafe { view.textStorage() } {
            storage.setAttributedString(&styled);
        }
    }

    fn follow_link(&self, link: &AnyObject) {
        let Some(link) = link.downcast_ref::<NSString>().map(|l| l.to_string()) else {
            return;
        };
        let ivars = self.ivars();
        let project = &ivars.key.0;
        if preview::is_web(&link) {
            if let Some(url) = NSURL::URLWithString(&NSString::from_str(&link)) {
                NSWorkspace::sharedWorkspace().openURL(&url);
            }
        } else if let Some(name) = link.strip_prefix('#') {
            if let Some(view) = &ivars.preview {
                preview::scroll_to(view, name);
            }
        } else if let Some(path) = preview::project_file(project, &link) {
            super::open_file(
                self.mtm(),
                project,
                &path,
                View::File,
                ivars.git_dir.borrow().clone(),
                None,
            );
        }
    }
}
