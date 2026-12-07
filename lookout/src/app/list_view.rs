use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSFont, NSFontWeightSemibold, NSLayoutYAxisAnchor, NSScrollView, NSTextAlignment, NSTextField,
    NSView,
};
use objc2_foundation::{NSRect, NSString};

use lookout::lists::{Body, Primary, Row, Tag};

use super::style::{
    DIM, FlatButton, GREEN, INK, Kind, LINE, Panel, RED, TAG_GRAY, TILE, WIN, add, at_most, eq,
    fill_width, hex, hex_alpha, panel, shrinks, size, symbol_view, text,
};

const BAR_HEIGHT: f64 = 40.0;
const ROW_HEIGHT: f64 = 62.0;
const ROW_MIDDLE: f64 = 30.5;

pub fn frame(
    mtm: MainThreadMarker,
    title: &str,
    new_terminal: bool,
    target: &AnyObject,
) -> (Retained<Panel>, Retained<NSLayoutYAxisAnchor>) {
    let root = panel(mtm, Some(hex(WIN)), 0.0);

    let bar = panel(mtm, None, 0.0);
    add(&root, &bar);
    eq(&bar.topAnchor(), &root.topAnchor(), 0.0);
    fill_width(&bar, &root);
    bar.heightAnchor()
        .constraintEqualToConstant(BAR_HEIGHT)
        .setActive(true);
    let name = text(
        mtm,
        title,
        NSFont::systemFontOfSize_weight(14.0, unsafe { NSFontWeightSemibold }),
        INK,
    );
    add(&bar, &name);
    let sidebar = FlatButton::new(
        mtm,
        Kind::Icon("sidebar.left"),
        "Toggle sidebar",
        sel!(toggleSidebar:),
        0,
        Some(target),
    );
    add(&bar, &sidebar);
    eq(&sidebar.leadingAnchor(), &bar.leadingAnchor(), 10.0);
    eq(&sidebar.centerYAnchor(), &bar.centerYAnchor(), 0.0);
    eq(&name.leadingAnchor(), &sidebar.trailingAnchor(), 8.0);
    eq(&name.centerYAnchor(), &bar.centerYAnchor(), 0.0);
    if new_terminal {
        let button = FlatButton::new(
            mtm,
            Kind::Plain,
            "+ New terminal",
            sel!(newTerminal:),
            0,
            Some(target),
        );
        add(&bar, &button);
        eq(&bar.trailingAnchor(), &button.trailingAnchor(), 10.0);
        eq(&button.centerYAnchor(), &bar.centerYAnchor(), 0.0);
        at_most(&name.trailingAnchor(), &button.leadingAnchor(), -8.0);
    }

    let line = panel(mtm, Some(hex(LINE)), 0.0);
    add(&root, &line);
    eq(&line.topAnchor(), &bar.bottomAnchor(), 0.0);
    fill_width(&line, &root);
    line.heightAnchor()
        .constraintEqualToConstant(1.0)
        .setActive(true);
    let top = line.bottomAnchor();
    (root, top)
}

pub fn build(
    mtm: MainThreadMarker,
    title: &str,
    new_terminal: bool,
    body: &Body,
    note: Option<&str>,
    target: &AnyObject,
) -> Retained<NSView> {
    let (root, top) = frame(mtm, title, new_terminal, target);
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

    match body {
        Body::Rows(rows) => {
            let mut bottom: Retained<NSLayoutYAxisAnchor> = doc.topAnchor();
            for (i, row) in rows.iter().enumerate() {
                let view = row_view(mtm, row, i, target);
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
        }
        Body::Empty(title, detail) => empty_view(mtm, &doc, title, detail),
    }
    Retained::into_super(root)
}

fn row_view(mtm: MainThreadMarker, row: &Row, index: usize, target: &AnyObject) -> Retained<Panel> {
    let view = panel(mtm, None, 0.0);

    let tile = panel(mtm, Some(hex(TILE)), 8.0);
    add(&view, &tile);
    size(&tile, 30.0, 30.0);
    eq(&tile.leadingAnchor(), &view.leadingAnchor(), 14.0);
    eq(&tile.centerYAnchor(), &view.topAnchor(), ROW_MIDDLE);
    let image = symbol_view(mtm, row.symbol, DIM, 18.0, 30.0);
    add(&tile, &image);
    eq(&image.centerXAnchor(), &tile.centerXAnchor(), 0.0);
    eq(&image.centerYAnchor(), &tile.centerYAnchor(), 0.0);

    let dot = match row.tag {
        Tag::Open | Tag::Detached | Tag::Running => Some(GREEN),
        Tag::Exited => Some(RED),
        Tag::Stopped => None,
    };
    if let Some(color) = dot {
        let ring = panel(mtm, Some(hex(WIN)), 6.5);
        add(&view, &ring);
        size(&ring, 13.0, 13.0);
        eq(&ring.trailingAnchor(), &tile.trailingAnchor(), 5.0);
        eq(&ring.bottomAnchor(), &tile.bottomAnchor(), 5.0);
        let inner = panel(mtm, Some(hex(color)), 4.5);
        add(&ring, &inner);
        size(&inner, 9.0, 9.0);
        eq(&inner.centerXAnchor(), &ring.centerXAnchor(), 0.0);
        eq(&inner.centerYAnchor(), &ring.centerYAnchor(), 0.0);
    }

    let mut buttons = vec![match row.primary {
        Primary::Open => FlatButton::new(
            mtm,
            Kind::Plain,
            "Open",
            sel!(openRow:),
            index,
            Some(target),
        ),
        Primary::Show => FlatButton::new(
            mtm,
            Kind::Plain,
            "Show",
            sel!(openRow:),
            index,
            Some(target),
        ),
        Primary::Start { enabled } => {
            let b = FlatButton::new(
                mtm,
                Kind::Primary,
                "Start",
                sel!(startRow:),
                index,
                Some(target),
            );
            if !enabled {
                b.set_enabled(false);
            }
            b
        }
    }];
    if row.stop {
        buttons.push(FlatButton::new(
            mtm,
            Kind::Icon("xmark"),
            "Stop session",
            sel!(stopRow:),
            index,
            Some(target),
        ));
    }
    let mut trailing = view.trailingAnchor();
    let mut gap = 14.0;
    for button in buttons.iter().rev() {
        add(&view, button);
        eq(&trailing, &button.trailingAnchor(), gap);
        eq(&button.centerYAnchor(), &view.topAnchor(), ROW_MIDDLE);
        trailing = button.leadingAnchor();
        gap = 4.0;
    }

    let name = text(mtm, &row.name, NSFont::boldSystemFontOfSize(14.0), INK);
    shrinks(&name);
    add(&view, &name);
    eq(&name.leadingAnchor(), &tile.trailingAnchor(), 12.0);
    eq(&name.centerYAnchor(), &view.topAnchor(), 22.0);

    let tag = tag_view(mtm, row.tag);
    add(&view, &tag);
    eq(&tag.leadingAnchor(), &name.trailingAnchor(), 8.0);
    eq(&tag.centerYAnchor(), &name.centerYAnchor(), 0.0);
    at_most(&tag.trailingAnchor(), &trailing, -12.0);

    let cmd = text(
        mtm,
        &row.cmd,
        NSFont::monospacedSystemFontOfSize_weight(12.0, 0.0),
        DIM,
    );
    shrinks(&cmd);
    add(&view, &cmd);
    eq(&cmd.leadingAnchor(), &name.leadingAnchor(), 0.0);
    eq(&cmd.centerYAnchor(), &view.topAnchor(), 40.5);
    at_most(&cmd.trailingAnchor(), &trailing, -12.0);

    let line = panel(mtm, Some(hex(LINE)), 0.0);
    add(&view, &line);
    fill_width(&line, &view);
    eq(&line.bottomAnchor(), &view.bottomAnchor(), 0.0);
    line.heightAnchor()
        .constraintEqualToConstant(1.0)
        .setActive(true);
    view
}

fn tag_view(mtm: MainThreadMarker, tag: Tag) -> Retained<Panel> {
    let (fill, color) = match tag {
        Tag::Open | Tag::Running => (hex_alpha(GREEN, 0.18), GREEN),
        Tag::Exited => (hex_alpha(RED, 0.18), RED),
        Tag::Detached | Tag::Stopped => (hex(TAG_GRAY), DIM),
    };
    let pill = panel(mtm, Some(fill), 9.0);
    let label = text(mtm, tag.text(), NSFont::systemFontOfSize(11.0), color);
    add(&pill, &label);
    pill.heightAnchor()
        .constraintEqualToConstant(18.0)
        .setActive(true);
    eq(&label.leadingAnchor(), &pill.leadingAnchor(), 7.0);
    eq(&pill.trailingAnchor(), &label.trailingAnchor(), 7.0);
    eq(&label.centerYAnchor(), &pill.centerYAnchor(), 0.0);
    pill
}

fn empty_view(mtm: MainThreadMarker, doc: &NSView, title: &str, detail: &str) {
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
