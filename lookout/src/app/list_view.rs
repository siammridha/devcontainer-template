use std::cell::Cell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityGroupRole, NSEvent, NSFont, NSFontWeightSemibold,
    NSLayoutYAxisAnchor, NSScrollView, NSTextAlignment, NSTextField, NSView,
};
use objc2_foundation::{NSRect, NSString};

use lookout::lists::{Body, PortRow, Primary, Row, State, TaskRows};

use super::style::{
    AMBER, ButtonStyle, DIM, GREEN, GlassButtonSpec, HOVER, INK, Icon, LINE, Panel, PillKind, RED,
    Rgba, SOFT, WHITE, WIN, add, at_most, eq, fill_width, glass_icon_button, glass_text_button,
    hex, panel, pill as glass_pill, rounded, shrinks, size, status_dot, symbol_view, task_symbol,
    text, track_hover,
};

const ROW: f64 = 52.0;
const BUTTON_GAP: f64 = 6.0;
const NOTE_INK: Rgba = Rgba(SOFT, 0.32);

/// A bar button: title, SF Symbol, accessibility label, accessibility id, action and enabled.
pub type Button = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Sel,
    bool,
);

pub fn frame(
    mtm: MainThreadMarker,
    title: &str,
    trailing: Option<&NSView>,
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
    if let Some(button) = trailing {
        add(&bar, button);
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
    let button = button.map(|(title, symbol, label, id, action, enabled)| {
        let spec = GlassButtonSpec {
            title: Some(title),
            icon: Some((Icon::Symbol(symbol), None, 20.0)),
            style: ButtonStyle::Plain,
            id,
            label,
        };
        let button = glass_text_button(mtm, spec, action, 0, Some(target), 30.0);
        button.setEnabled(enabled);
        button
    });
    let (root, top) = frame(mtm, title, button.as_deref().map(|b| b as &NSView));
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

    let note = note.unwrap_or_default();
    match body {
        Body::Terminal { tasks, others } => terminal(mtm, &doc, tasks, others, note, target),
        Body::Ports(rows) => ports(mtm, &doc, rows, note, target),
        Body::Empty(title, detail) => empty_view(mtm, &doc, title, detail),
    }
    Retained::into_super(root)
}

pub struct ListRowIvars {
    hover: Cell<bool>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutListRow"]
    #[ivars = ListRowIvars]
    pub struct ListRow;

    impl ListRow {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(wantsUpdateLayer))]
        fn wants_update_layer(&self) -> bool {
            true
        }

        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            let fill = self.ivars().hover.get().then(|| hex(Rgba(WHITE, 0.04)));
            rounded(self, fill.as_deref(), None, 8.0);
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

struct Stack<'a> {
    doc: &'a Panel,
    bottom: Retained<NSLayoutYAxisAnchor>,
}

impl<'a> Stack<'a> {
    fn new(doc: &'a Panel) -> Self {
        Stack {
            doc,
            bottom: doc.topAnchor(),
        }
    }

    fn place(&mut self, view: &NSView) {
        add(self.doc, view);
        eq(&view.topAnchor(), &self.bottom, 0.0);
        eq(&view.leadingAnchor(), &self.doc.leadingAnchor(), 12.0);
        eq(&self.doc.trailingAnchor(), &view.trailingAnchor(), 12.0);
        self.bottom = view.bottomAnchor();
    }

    fn end(self, mtm: MainThreadMarker, note: &str) {
        let label = NSTextField::wrappingLabelWithString(&NSString::from_str(note), mtm);
        label.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        label.setTextColor(Some(&hex(NOTE_INK)));
        add(self.doc, &label);
        eq(&label.topAnchor(), &self.bottom, 12.0);
        eq(&label.leadingAnchor(), &self.doc.leadingAnchor(), 16.0);
        eq(&self.doc.trailingAnchor(), &label.trailingAnchor(), 16.0);
        eq(&self.doc.bottomAnchor(), &label.bottomAnchor(), 24.0);
    }
}

fn terminal(
    mtm: MainThreadMarker,
    doc: &Panel,
    tasks: &TaskRows,
    others: &[Row],
    note: &str,
    target: &AnyObject,
) {
    let mut stack = Stack::new(doc);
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
        30.0,
    );
    stack.place(&header(mtm, "Tasks", Some(&edit)));
    let mut index = 0;
    match tasks {
        Ok(rows) => {
            for (i, row) in rows.iter().enumerate() {
                stack.place(&terminal_row(mtm, row, index, i > 0, target));
                index += 1;
            }
        }
        Err((title, detail)) => stack.place(&inline_empty(mtm, Some(title), detail)),
    }
    stack.place(&header(mtm, "Other terminals", None));
    if others.is_empty() {
        stack.place(&inline_empty(
            mtm,
            None,
            "No other terminals. Use + New terminal to open one.",
        ));
    }
    for (i, row) in others.iter().enumerate() {
        stack.place(&terminal_row(mtm, row, index, i > 0, target));
        index += 1;
    }
    stack.end(mtm, note);
}

fn ports(mtm: MainThreadMarker, doc: &Panel, rows: &[PortRow], note: &str, target: &AnyObject) {
    let mut stack = Stack::new(doc);
    for (i, row) in rows.iter().enumerate() {
        stack.place(&port_row(mtm, row, i > 0, target));
    }
    stack.end(mtm, note);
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

/// What one row of the Terminal or Ports section shows.
struct RowParts<'a> {
    ax: &'a str,
    label: &'a str,
    symbol: &'a str,
    dot: Option<(u32, &'a str)>,
    name: &'a str,
    after_name: &'a [&'a NSView],
    trailing: &'a NSView,
    cmd: &'a str,
    dimmed: bool,
}

fn list_row(mtm: MainThreadMarker, parts: RowParts, line_above: bool) -> Retained<ListRow> {
    let view = ListRow::alloc(mtm).set_ivars(ListRowIvars {
        hover: Cell::new(false),
    });
    let view: Retained<ListRow> = unsafe { msg_send![super(view), initWithFrame: NSRect::ZERO] };
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    view.heightAnchor()
        .constraintEqualToConstant(ROW)
        .setActive(true);
    track_hover(&view);
    view.setAccessibilityElement(true);
    view.setAccessibilityRole(Some(unsafe { NSAccessibilityGroupRole }));
    view.setAccessibilityLabel(Some(&NSString::from_str(parts.label)));
    view.setAccessibilityIdentifier(Some(&NSString::from_str(parts.ax)));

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
    let image = symbol_view(mtm, parts.symbol, DIM, 18.0, 32.0);
    add(&tile, &image);
    eq(&image.centerXAnchor(), &tile.centerXAnchor(), 0.0);
    eq(&image.centerYAnchor(), &tile.centerYAnchor(), 0.0);
    if let Some((color, state)) = parts.dot {
        let ring = panel(mtm, Some(hex(WIN)), 6.5);
        add(&view, &ring);
        size(&ring, 13.0, 13.0);
        eq(&ring.trailingAnchor(), &tile.trailingAnchor(), 5.0);
        eq(&ring.bottomAnchor(), &tile.bottomAnchor(), 5.0);
        let ax = parts.ax;
        let dot = status_dot(mtm, 9.0, color, state, &format!("{ax}.status"));
        add(&ring, &dot);
        eq(&dot.centerXAnchor(), &ring.centerXAnchor(), 0.0);
        eq(&dot.centerYAnchor(), &ring.centerYAnchor(), 0.0);
    }

    let trailing = parts.trailing;
    add(&view, trailing);
    eq(&view.trailingAnchor(), &trailing.trailingAnchor(), 10.0);
    eq(&trailing.centerYAnchor(), &view.centerYAnchor(), 0.0);

    let label = text(mtm, parts.name, NSFont::boldSystemFontOfSize(13.0), INK);
    shrinks(&label);
    add(&view, &label);
    eq(&label.leadingAnchor(), &tile.trailingAnchor(), 12.0);
    eq(&label.centerYAnchor(), &view.topAnchor(), 18.0);
    let mut after = label.trailingAnchor();
    for part in parts.after_name {
        add(&view, part);
        eq(&part.leadingAnchor(), &after, 8.0);
        eq(&part.centerYAnchor(), &label.centerYAnchor(), 0.0);
        after = part.trailingAnchor();
    }
    at_most(&after, &trailing.leadingAnchor(), -12.0);

    let cmd = text(
        mtm,
        parts.cmd,
        NSFont::monospacedSystemFontOfSize_weight(11.0, 0.0),
        DIM,
    );
    shrinks(&cmd);
    add(&view, &cmd);
    eq(&cmd.leadingAnchor(), &label.leadingAnchor(), 0.0);
    eq(&cmd.centerYAnchor(), &view.topAnchor(), 35.0);
    at_most(&cmd.trailingAnchor(), &trailing.leadingAnchor(), -12.0);
    if parts.dimmed {
        let own: [&NSView; 3] = [&tile, &label, &cmd];
        for part in own.into_iter().chain(parts.after_name.iter().copied()) {
            part.setAlphaValue(0.4);
        }
    }
    view
}

fn terminal_row(
    mtm: MainThreadMarker,
    row: &Row,
    index: usize,
    line_above: bool,
    target: &AnyObject,
) -> Retained<ListRow> {
    let kind = if row.task { "task" } else { "session" };
    let ax = format!("terminal.{kind}.{}", row.name);
    let state = row.state.text();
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
    let button = glass_text_button(mtm, spec, action, index as isize, Some(target), 30.0);
    button.setEnabled(row.enabled);
    let dot = match row.state {
        State::Stopped => None,
        State::Exited => Some((RED, state)),
        State::Attached | State::Detached => Some((GREEN, state)),
    };
    let kind = match row.state {
        State::Stopped => None,
        State::Attached => Some(PillKind::Attached),
        State::Detached => Some(PillKind::Plain),
        State::Exited => Some(PillKind::Exited),
    };
    let pill = kind.map(|kind| glass_pill(mtm, kind, state, &format!("{ax}.state")));
    let mac = row
        .host
        .then(|| glass_pill(mtm, PillKind::Plain, "Host", &format!("{ax}.host")));
    let after: Vec<&NSView> = mac.iter().chain(&pill).map(|p| -> &NSView { p }).collect();
    list_row(
        mtm,
        RowParts {
            ax: &ax,
            label: &format!("{name}, {state}"),
            symbol: task_symbol(&row.symbol),
            dot,
            name,
            after_name: &after,
            trailing: &button,
            cmd: &row.cmd,
            dimmed: !row.enabled,
        },
        line_above,
    )
}

fn port_row(
    mtm: MainThreadMarker,
    row: &PortRow,
    line_above: bool,
    target: &AnyObject,
) -> Retained<ListRow> {
    let host = row.host;
    let ax = format!("ports.{host}");
    let state = if row.listening {
        "listening"
    } else {
        "not listening"
    };
    let group = panel(mtm, None, 0.0);
    let items = [
        ("doc.on.doc", sel!(copyURL:), "Copy URL", "copy"),
        (
            "arrow.up.right.square",
            sel!(openURL:),
            "Open in browser",
            "open",
        ),
    ];
    let mut x = 0.0;
    for (symbol, action, label, id) in items {
        let id = format!("{ax}.{id}");
        let spec = GlassButtonSpec {
            title: None,
            icon: Some((Icon::Symbol(symbol), None, 15.0)),
            style: ButtonStyle::Plain,
            id: &id,
            label,
        };
        let button = glass_icon_button(mtm, spec, action, host as isize, Some(target), 36.0);
        add(&group, &button);
        eq(&button.leadingAnchor(), &group.leadingAnchor(), x);
        eq(&button.topAnchor(), &group.topAnchor(), 0.0);
        x += 36.0 + BUTTON_GAP;
    }
    size(&group, x - BUTTON_GAP, 36.0);
    let kind = if row.listening {
        PillKind::Attached
    } else {
        PillKind::Plain
    };
    let pill = glass_pill(mtm, kind, state, &format!("{ax}.state"));
    let remap = row.remapped.then(|| {
        text(
            mtm,
            &format!("→ :{} in container", row.container),
            NSFont::monospacedSystemFontOfSize_weight(11.0, 0.0),
            AMBER,
        )
    });
    let mut after: Vec<&NSView> = remap.iter().map(|r| -> &NSView { r }).collect();
    after.push(&pill);
    let name = format!("localhost:{host}");
    list_row(
        mtm,
        RowParts {
            ax: &ax,
            label: &format!("{name}, {state}"),
            symbol: "globe",
            dot: row.listening.then_some((GREEN, state)),
            name: &name,
            after_name: &after,
            trailing: &group,
            cmd: &row.line,
            dimmed: false,
        },
        line_above,
    )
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
