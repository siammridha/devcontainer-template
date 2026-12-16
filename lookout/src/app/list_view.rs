use std::cell::Cell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityGroupRole, NSColor, NSEvent, NSFont, NSFontWeightSemibold,
    NSLayoutYAxisAnchor, NSScrollView, NSTextAlignment, NSTextField, NSView,
};
use objc2_foundation::{NSRect, NSString};

use lookout::lists::{Body, PortRow, Primary, Row, State};

use super::style::{
    AMBER, ButtonStyle, DIM, FlatButton, GREEN, GlassButtonSpec, HOVER, INK, Icon, Kind, LINE,
    Panel, PillKind, RED, Rgba, SOFT, TAG_GRAY, TILE, WHITE, WIN, add, at_most, eq, fill_width,
    glass_icon_button, glass_text_button, hex, panel, pill as glass_pill, rounded, shrinks, size,
    status_dot, symbol_view, text, track_hover,
};

const ROW_HEIGHT: f64 = 62.0;
const ROW_MIDDLE: f64 = 30.5;
const TERM_ROW: f64 = 52.0;
const NOTE_INK: Rgba = Rgba(SOFT, 0.32);

/// A bar button: title, accessibility label, accessibility id and action.
pub type Button = (&'static str, &'static str, &'static str, Sel);

pub fn frame(
    mtm: MainThreadMarker,
    title: &str,
    button: Option<Button>,
    target: &AnyObject,
) -> (Retained<Panel>, Retained<NSLayoutYAxisAnchor>) {
    let root = panel(mtm, Some(hex(WIN)), 0.0);

    let bar = panel(mtm, None, 0.0);
    add(&root, &bar);
    eq(&bar.topAnchor(), &root.topAnchor(), 0.0);
    fill_width(&bar, &root);
    let name = text(
        mtm,
        title,
        NSFont::systemFontOfSize_weight(15.0, unsafe { NSFontWeightSemibold }),
        INK,
    );
    add(&bar, &name);
    eq(&name.leadingAnchor(), &bar.leadingAnchor(), 12.0);
    eq(&name.topAnchor(), &bar.topAnchor(), 12.0);
    eq(&bar.bottomAnchor(), &name.bottomAnchor(), 8.0);
    if let Some((title, label, id, action)) = button {
        let spec = GlassButtonSpec {
            title: Some(title),
            icon: None,
            style: ButtonStyle::Plain,
            id,
            label,
        };
        let button = glass_text_button(mtm, spec, action, 0, Some(target));
        add(&bar, &button);
        eq(&bar.trailingAnchor(), &button.trailingAnchor(), 12.0);
        eq(&button.centerYAnchor(), &name.centerYAnchor(), 0.0);
        at_most(&name.trailingAnchor(), &button.leadingAnchor(), -8.0);
    }
    let top = bar.bottomAnchor();
    (root, top)
}

pub fn build(
    mtm: MainThreadMarker,
    title: &str,
    button: Option<Button>,
    body: &Body,
    note: Option<&str>,
    target: &AnyObject,
) -> Retained<NSView> {
    let (root, top) = frame(mtm, title, button, target);
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), NSRect::ZERO);
    scroll.setDrawsBackground(false);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    add(&root, &scroll);
    eq(&scroll.topAnchor(), &top, 0.0);
    eq(&scroll.bottomAnchor(), &root.bottomAnchor(), 0.0);
    fill_width(&scroll, &root);

    let doc = panel(mtm, None, 0.0);
    doc.setTranslatesAutoresizingMaskIntoConstraints(false);
    scroll.setDocumentView(Some(&doc));
    let clip = scroll.contentView();
    eq(&doc.topAnchor(), &clip.topAnchor(), 0.0);
    fill_width(&doc, &clip);

    let views: Vec<Retained<Panel>> = match body {
        Body::Terminal { tasks, others } => {
            terminal(mtm, &doc, tasks, others, note.unwrap_or_default(), target);
            return Retained::into_super(root);
        }
        Body::Ports(rows) => rows.iter().map(|row| port_view(mtm, row, target)).collect(),
        Body::Empty(title, detail) => {
            empty_view(mtm, &doc, title, detail);
            return Retained::into_super(root);
        }
    };
    let mut bottom: Retained<NSLayoutYAxisAnchor> = doc.topAnchor();
    for view in views {
        add(&doc, &view);
        eq(&view.topAnchor(), &bottom, 0.0);
        fill_width(&view, &doc);
        view.heightAnchor()
            .constraintEqualToConstant(ROW_HEIGHT)
            .setActive(true);
        bottom = view.bottomAnchor();
    }
    let mut gap = 0.0;
    if let Some(note) = note {
        let label = text(mtm, note, NSFont::systemFontOfSize(12.0), DIM);
        shrinks(&label);
        add(&doc, &label);
        eq(&label.topAnchor(), &bottom, 12.0);
        eq(&label.leadingAnchor(), &doc.leadingAnchor(), 14.0);
        at_most(&label.trailingAnchor(), &doc.trailingAnchor(), -14.0);
        bottom = label.bottomAnchor();
        gap = 12.0;
    }
    eq(&doc.bottomAnchor(), &bottom, gap);
    Retained::into_super(root)
}

pub struct TermRowIvars {
    hover: Cell<bool>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutTermRow"]
    #[ivars = TermRowIvars]
    pub struct TermRow;

    impl TermRow {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            if self.ivars().hover.get() {
                rounded(self.bounds(), Some(&hex(Rgba(WHITE, 0.04))), None, 8.0);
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

fn terminal(
    mtm: MainThreadMarker,
    doc: &Panel,
    tasks: &Result<Vec<Row>, (String, String)>,
    others: &[Row],
    note: &str,
    target: &AnyObject,
) {
    let mut bottom: Retained<NSLayoutYAxisAnchor> = doc.topAnchor();
    let mut place = |view: &NSView, gap: f64| {
        add(doc, view);
        eq(&view.topAnchor(), &bottom, gap);
        eq(&view.leadingAnchor(), &doc.leadingAnchor(), 12.0);
        eq(&doc.trailingAnchor(), &view.trailingAnchor(), 12.0);
        bottom = view.bottomAnchor();
    };

    let edit = glass_icon_button(
        mtm,
        GlassButtonSpec {
            title: None,
            icon: Some((Icon::Symbol("pencil"), None, 15.0)),
            style: ButtonStyle::Plain,
            id: "terminal.editTasks",
            label: "Edit tasks.toml",
        },
        sel!(editTasks:),
        0,
        Some(target),
    );
    place(&header(mtm, "Tasks", Some(&edit)), 0.0);
    let mut index = 0;
    match tasks {
        Ok(rows) => {
            for (i, row) in rows.iter().enumerate() {
                place(&row_view(mtm, row, index, i > 0, target), 0.0);
                index += 1;
            }
        }
        Err((title, detail)) => place(&inline_empty(mtm, Some(title), detail), 0.0),
    }
    place(&header(mtm, "Other terminals", None), 0.0);
    if others.is_empty() {
        place(
            &inline_empty(
                mtm,
                None,
                "No other terminals. Use + New terminal to open one.",
            ),
            0.0,
        );
    }
    for (i, row) in others.iter().enumerate() {
        place(&row_view(mtm, row, index, i > 0, target), 0.0);
        index += 1;
    }
    let label = NSTextField::wrappingLabelWithString(&NSString::from_str(note), mtm);
    label.setFont(Some(&NSFont::systemFontOfSize(11.0)));
    label.setTextColor(Some(&hex(NOTE_INK)));
    add(doc, &label);
    eq(&label.topAnchor(), &bottom, 12.0);
    eq(&label.leadingAnchor(), &doc.leadingAnchor(), 16.0);
    eq(&doc.trailingAnchor(), &label.trailingAnchor(), 16.0);
    eq(&doc.bottomAnchor(), &label.bottomAnchor(), 24.0);
}

fn header(mtm: MainThreadMarker, title: &str, button: Option<&NSView>) -> Retained<Panel> {
    let view = panel(mtm, None, 0.0);
    let label = text(
        mtm,
        title,
        NSFont::systemFontOfSize_weight(11.0, unsafe { NSFontWeightSemibold }),
        DIM,
    );
    add(&view, &label);
    eq(&label.leadingAnchor(), &view.leadingAnchor(), 4.0);
    match button {
        Some(button) => {
            add(&view, button);
            eq(&view.trailingAnchor(), &button.trailingAnchor(), 4.0);
            eq(&button.topAnchor(), &view.topAnchor(), 4.0);
            eq(&view.bottomAnchor(), &button.bottomAnchor(), 2.0);
            eq(&label.centerYAnchor(), &button.centerYAnchor(), 0.0);
        }
        None => {
            eq(&label.topAnchor(), &view.topAnchor(), 8.0);
            eq(&view.bottomAnchor(), &label.bottomAnchor(), 4.0);
        }
    }
    view
}

fn inline_empty(mtm: MainThreadMarker, title: Option<&str>, detail: &str) -> Retained<Panel> {
    let view = panel(mtm, None, 0.0);
    let mut top = view.topAnchor();
    let mut gap = 28.0;
    if let Some(title) = title {
        let title = text(mtm, title, NSFont::boldSystemFontOfSize(13.0), INK);
        add(&view, &title);
        eq(&title.topAnchor(), &top, gap);
        eq(&title.centerXAnchor(), &view.centerXAnchor(), 0.0);
        top = title.bottomAnchor();
        gap = 4.0;
    }
    let detail = NSTextField::wrappingLabelWithString(&NSString::from_str(detail), mtm);
    detail.setFont(Some(&NSFont::systemFontOfSize(13.0)));
    detail.setTextColor(Some(&hex(DIM)));
    detail.setAlignment(NSTextAlignment::Center);
    add(&view, &detail);
    eq(&detail.topAnchor(), &top, gap);
    eq(&detail.leadingAnchor(), &view.leadingAnchor(), 16.0);
    eq(&view.trailingAnchor(), &detail.trailingAnchor(), 16.0);
    eq(&view.bottomAnchor(), &detail.bottomAnchor(), 28.0);
    view
}

fn row_view(
    mtm: MainThreadMarker,
    row: &Row,
    index: usize,
    line_above: bool,
    target: &AnyObject,
) -> Retained<TermRow> {
    let view = TermRow::alloc(mtm).set_ivars(TermRowIvars {
        hover: Cell::new(false),
    });
    let view: Retained<TermRow> = unsafe { msg_send![super(view), initWithFrame: NSRect::ZERO] };
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    view.heightAnchor()
        .constraintEqualToConstant(TERM_ROW)
        .setActive(true);
    track_hover(&view);
    let kind = if row.task { "task" } else { "session" };
    let ax = format!("terminal.{kind}.{}", row.name);
    let state = row.state.text();
    view.setAccessibilityElement(true);
    view.setAccessibilityRole(Some(unsafe { NSAccessibilityGroupRole }));
    view.setAccessibilityLabel(Some(&NSString::from_str(&format!("{}, {state}", row.name))));
    view.setAccessibilityIdentifier(Some(&NSString::from_str(&ax)));

    if line_above {
        let line = panel(mtm, Some(hex(LINE)), 0.0);
        add(&view, &line);
        fill_width(&line, &view);
        eq(&line.topAnchor(), &view.topAnchor(), 0.0);
        line.heightAnchor()
            .constraintEqualToConstant(0.5)
            .setActive(true);
    }

    let tile = panel(mtm, Some(hex(HOVER)), 8.0);
    add(&view, &tile);
    size(&tile, 32.0, 32.0);
    eq(&tile.leadingAnchor(), &view.leadingAnchor(), 10.0);
    eq(&tile.centerYAnchor(), &view.centerYAnchor(), 0.0);
    let image = symbol_view(mtm, row.symbol, DIM, 18.0, 32.0);
    add(&tile, &image);
    eq(&image.centerXAnchor(), &tile.centerXAnchor(), 0.0);
    eq(&image.centerYAnchor(), &tile.centerYAnchor(), 0.0);
    let dot = match row.state {
        State::Stopped => None,
        State::Exited => Some(RED),
        State::Attached | State::Detached => Some(GREEN),
    };
    if let Some(color) = dot {
        let ring = panel(mtm, Some(hex(WIN)), 6.5);
        add(&view, &ring);
        size(&ring, 13.0, 13.0);
        eq(&ring.trailingAnchor(), &tile.trailingAnchor(), 5.0);
        eq(&ring.bottomAnchor(), &tile.bottomAnchor(), 5.0);
        let dot = status_dot(mtm, 9.0, color, state, &format!("{ax}.status"));
        add(&ring, &dot);
        eq(&dot.centerXAnchor(), &ring.centerXAnchor(), 0.0);
        eq(&dot.centerYAnchor(), &ring.centerYAnchor(), 0.0);
    }

    let name = &row.name;
    let spec = match row.primary {
        Primary::Start => GlassButtonSpec {
            title: Some("Start"),
            icon: Some((Icon::Symbol("play.fill"), None, 11.0)),
            style: ButtonStyle::Primary,
            id: &format!("{ax}.start"),
            label: &format!("Start {name}"),
        },
        Primary::Open | Primary::Show => {
            let title = if row.primary == Primary::Show {
                "Show"
            } else {
                "Open"
            };
            GlassButtonSpec {
                title: Some(title),
                icon: None,
                style: ButtonStyle::Plain,
                id: &format!("{ax}.open"),
                label: &format!("{title} {name}"),
            }
        }
    };
    let action = match row.primary {
        Primary::Start => sel!(startRow:),
        Primary::Open | Primary::Show => sel!(openRow:),
    };
    let button = glass_text_button(mtm, spec, action, index as isize, Some(target));
    add(&view, &button);
    eq(&view.trailingAnchor(), &button.trailingAnchor(), 10.0);
    eq(&button.centerYAnchor(), &view.centerYAnchor(), 0.0);

    let label = text(mtm, name, NSFont::boldSystemFontOfSize(13.0), INK);
    shrinks(&label);
    add(&view, &label);
    eq(&label.leadingAnchor(), &tile.trailingAnchor(), 12.0);
    eq(&label.centerYAnchor(), &view.topAnchor(), 18.0);
    let mut after = label.trailingAnchor();
    let pill = match row.state {
        State::Stopped => None,
        State::Attached => Some(PillKind::Attached),
        State::Detached => Some(PillKind::Plain),
        State::Exited => Some(PillKind::Exited),
    };
    if let Some(kind) = pill {
        let pill = glass_pill(mtm, kind, state, &format!("{ax}.state"));
        add(&view, &pill);
        eq(&pill.leadingAnchor(), &after, 8.0);
        eq(&pill.centerYAnchor(), &label.centerYAnchor(), 0.0);
        after = pill.trailingAnchor();
    }
    at_most(&after, &button.leadingAnchor(), -12.0);

    let cmd = text(
        mtm,
        &row.cmd,
        NSFont::monospacedSystemFontOfSize_weight(11.0, 0.0),
        DIM,
    );
    shrinks(&cmd);
    add(&view, &cmd);
    eq(&cmd.leadingAnchor(), &label.leadingAnchor(), 0.0);
    eq(&cmd.centerYAnchor(), &view.topAnchor(), 35.0);
    at_most(&cmd.trailingAnchor(), &button.leadingAnchor(), -12.0);
    view
}

fn port_view(mtm: MainThreadMarker, row: &PortRow, target: &AnyObject) -> Retained<Panel> {
    let view = panel(mtm, None, 0.0);
    let tile = tile(mtm, &view, "globe", row.listening.then_some(GREEN));
    let host = usize::from(row.host);
    let buttons = [
        FlatButton::new(
            mtm,
            Kind::Icon("doc.on.doc"),
            "Copy URL",
            sel!(copyURL:),
            host,
            Some(target),
        ),
        FlatButton::new(
            mtm,
            Kind::Icon("arrow.up.right.square"),
            "Open in browser",
            sel!(openURL:),
            host,
            Some(target),
        ),
    ];
    let tag = if row.listening {
        pill(mtm, "listening", hex(Rgba(GREEN, 0.18)), GREEN)
    } else {
        pill(mtm, "not listening", hex(TAG_GRAY), DIM)
    };
    let name = format!("localhost:{}", row.host);
    if row.remapped {
        let remap = text(
            mtm,
            &format!("→ :{} in container", row.container),
            NSFont::monospacedSystemFontOfSize_weight(11.0, 0.0),
            AMBER,
        );
        let after: [(&NSView, f64); 2] = [(&remap, 10.0), (&tag, 8.0)];
        lines(mtm, &view, &tile, &buttons, &name, &after, &row.line);
    } else {
        let after: [(&NSView, f64); 1] = [(&tag, 8.0)];
        lines(mtm, &view, &tile, &buttons, &name, &after, &row.line);
    }
    view
}

fn tile(mtm: MainThreadMarker, view: &Panel, symbol: &str, dot: Option<u32>) -> Retained<Panel> {
    let tile = panel(mtm, Some(hex(TILE)), 8.0);
    add(view, &tile);
    size(&tile, 30.0, 30.0);
    eq(&tile.leadingAnchor(), &view.leadingAnchor(), 14.0);
    eq(&tile.centerYAnchor(), &view.topAnchor(), ROW_MIDDLE);
    let image = symbol_view(mtm, symbol, DIM, 18.0, 30.0);
    add(&tile, &image);
    eq(&image.centerXAnchor(), &tile.centerXAnchor(), 0.0);
    eq(&image.centerYAnchor(), &tile.centerYAnchor(), 0.0);
    if let Some(color) = dot {
        let ring = panel(mtm, Some(hex(WIN)), 6.5);
        add(view, &ring);
        size(&ring, 13.0, 13.0);
        eq(&ring.trailingAnchor(), &tile.trailingAnchor(), 5.0);
        eq(&ring.bottomAnchor(), &tile.bottomAnchor(), 5.0);
        let inner = panel(mtm, Some(hex(color)), 4.5);
        add(&ring, &inner);
        size(&inner, 9.0, 9.0);
        eq(&inner.centerXAnchor(), &ring.centerXAnchor(), 0.0);
        eq(&inner.centerYAnchor(), &ring.centerYAnchor(), 0.0);
    }
    tile
}

fn lines(
    mtm: MainThreadMarker,
    view: &Panel,
    tile: &Panel,
    buttons: &[Retained<FlatButton>],
    name: &str,
    after_name: &[(&NSView, f64)],
    cmd: &str,
) {
    let mut trailing = view.trailingAnchor();
    let mut gap = 14.0;
    for button in buttons.iter().rev() {
        add(view, button);
        eq(&trailing, &button.trailingAnchor(), gap);
        eq(&button.centerYAnchor(), &view.topAnchor(), ROW_MIDDLE);
        trailing = button.leadingAnchor();
        gap = 4.0;
    }

    let name = text(mtm, name, NSFont::boldSystemFontOfSize(14.0), INK);
    shrinks(&name);
    add(view, &name);
    eq(&name.leadingAnchor(), &tile.trailingAnchor(), 12.0);
    eq(&name.centerYAnchor(), &view.topAnchor(), 22.0);

    let mut after = name.trailingAnchor();
    for &(part, gap) in after_name {
        add(view, part);
        eq(&part.leadingAnchor(), &after, gap);
        eq(&part.centerYAnchor(), &name.centerYAnchor(), 0.0);
        after = part.trailingAnchor();
    }
    at_most(&after, &trailing, -12.0);

    let cmd = text(
        mtm,
        cmd,
        NSFont::monospacedSystemFontOfSize_weight(12.0, 0.0),
        DIM,
    );
    shrinks(&cmd);
    add(view, &cmd);
    eq(&cmd.leadingAnchor(), &name.leadingAnchor(), 0.0);
    eq(&cmd.centerYAnchor(), &view.topAnchor(), 40.5);
    at_most(&cmd.trailingAnchor(), &trailing, -12.0);

    let line = panel(mtm, Some(hex(LINE)), 0.0);
    add(view, &line);
    fill_width(&line, view);
    eq(&line.bottomAnchor(), &view.bottomAnchor(), 0.0);
    line.heightAnchor()
        .constraintEqualToConstant(1.0)
        .setActive(true);
}

fn pill(
    mtm: MainThreadMarker,
    label: &str,
    fill: Retained<NSColor>,
    color: impl Into<Rgba>,
) -> Retained<Panel> {
    let pill = panel(mtm, Some(fill), 9.0);
    let label = text(mtm, label, NSFont::systemFontOfSize(11.0), color);
    add(&pill, &label);
    pill.heightAnchor()
        .constraintEqualToConstant(18.0)
        .setActive(true);
    eq(&label.leadingAnchor(), &pill.leadingAnchor(), 7.0);
    eq(&pill.trailingAnchor(), &label.trailingAnchor(), 7.0);
    eq(&label.centerYAnchor(), &pill.centerYAnchor(), 0.0);
    pill
}

pub fn empty_view(mtm: MainThreadMarker, doc: &NSView, title: &str, detail: &str) {
    let title = text(mtm, title, NSFont::boldSystemFontOfSize(14.0), INK);
    add(doc, &title);
    eq(&title.topAnchor(), &doc.topAnchor(), 28.0);
    eq(&title.centerXAnchor(), &doc.centerXAnchor(), 0.0);
    if detail.is_empty() {
        eq(&doc.bottomAnchor(), &title.bottomAnchor(), 28.0);
        return;
    }
    let detail = NSTextField::wrappingLabelWithString(&NSString::from_str(detail), mtm);
    detail.setFont(Some(&NSFont::systemFontOfSize(13.0)));
    detail.setTextColor(Some(&hex(DIM)));
    detail.setSelectable(true);
    detail.setAlignment(NSTextAlignment::Center);
    add(doc, &detail);
    eq(&detail.topAnchor(), &title.bottomAnchor(), 4.0);
    eq(&detail.leadingAnchor(), &doc.leadingAnchor(), 16.0);
    eq(&doc.trailingAnchor(), &detail.trailingAnchor(), 16.0);
    eq(&doc.bottomAnchor(), &detail.bottomAnchor(), 28.0);
}
