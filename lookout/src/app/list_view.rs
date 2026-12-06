use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSBox, NSBoxType, NSButton, NSColor, NSFont, NSImageView, NSLayoutAttribute,
    NSLayoutConstraintOrientation, NSLineBreakMode, NSScrollView, NSStackViewGravity, NSTextField,
    NSTitlePosition, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSRect, NSString};

use lookout::lists::{Body, Primary, Row, Tag};

use super::project_window::icon;
use super::stack;

const H: NSUserInterfaceLayoutOrientation = NSUserInterfaceLayoutOrientation::Horizontal;
const V: NSUserInterfaceLayoutOrientation = NSUserInterfaceLayoutOrientation::Vertical;

pub fn build(
    mtm: MainThreadMarker,
    frame: NSRect,
    title: &str,
    new_terminal: bool,
    body: &Body,
    note: Option<&str>,
    target: &AnyObject,
) -> Retained<NSView> {
    let name = NSTextField::labelWithString(&NSString::from_str(title), mtm);
    name.setFont(Some(&NSFont::boldSystemFontOfSize(14.0)));
    let bar = stack(mtm, H, &[&name], 0.0);
    bar.setEdgeInsets(objc2_foundation::NSEdgeInsets {
        top: 7.0,
        left: 10.0,
        bottom: 7.0,
        right: 10.0,
    });
    if new_terminal {
        let button = small_button(mtm, "+ New terminal", sel!(newTerminal:), 0, target);
        bar.addView_inGravity(&button, NSStackViewGravity::Trailing);
    }

    let mut lines: Vec<Retained<NSView>> = Vec::new();
    match body {
        Body::Rows(rows) => {
            for (i, row) in rows.iter().enumerate() {
                lines.push(row_view(mtm, row, i, target));
                lines.push(separator(mtm));
            }
            if let Some(note) = note {
                let label = gray(mtm, note, NSFont::systemFontOfSize(12.0));
                let note_row = stack(mtm, H, &[&label], 0.0);
                note_row.setEdgeInsets(objc2_foundation::NSEdgeInsets {
                    top: 12.0,
                    left: 14.0,
                    bottom: 12.0,
                    right: 14.0,
                });
                lines.push(Retained::into_super(note_row));
            }
        }
        Body::Empty(title, detail) => lines.push(empty_view(mtm, title, detail)),
    }
    let list = stack(mtm, V, &refs(&lines), 0.0);
    list.setSpacing(0.0);
    list.setAlignment(NSLayoutAttribute::Leading);
    for line in &lines {
        line.widthAnchor()
            .constraintEqualToAnchor(&list.widthAnchor())
            .setActive(true);
    }

    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), frame);
    scroll.setDrawsBackground(false);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    list.setTranslatesAutoresizingMaskIntoConstraints(false);
    scroll.setDocumentView(Some(&list));
    let clip = scroll.contentView();
    list.topAnchor()
        .constraintEqualToAnchor(&clip.topAnchor())
        .setActive(true);
    list.widthAnchor()
        .constraintEqualToAnchor(&clip.widthAnchor())
        .setActive(true);
    scroll.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Vertical);

    let line = separator(mtm);
    let view = stack(mtm, V, &[&bar, &line, &scroll], 0.0);
    view.setSpacing(0.0);
    let parts: [&NSView; 3] = [&bar, &line, &scroll];
    for part in parts {
        part.widthAnchor()
            .constraintEqualToAnchor(&view.widthAnchor())
            .setActive(true);
    }
    view.setFrame(frame);
    Retained::into_super(view)
}

fn refs(views: &[Retained<NSView>]) -> Vec<&NSView> {
    views.iter().map(|v| &**v).collect()
}

fn row_view(
    mtm: MainThreadMarker,
    row: &Row,
    index: usize,
    target: &AnyObject,
) -> Retained<NSView> {
    let image = NSImageView::imageViewWithImage(&icon(row.symbol, &row.name), mtm);
    image.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
    let name = NSTextField::labelWithString(&NSString::from_str(&row.name), mtm);
    name.setFont(Some(&NSFont::systemFontOfSize_weight(13.0, 0.3)));
    let tag = tag_view(mtm, row.tag);
    let title = stack(mtm, H, &[&name, &tag], 0.0);
    title.setSpacing(8.0);
    let mut text: Vec<Retained<NSView>> = vec![Retained::into_super(title)];
    if !row.cmd.is_empty() {
        let cmd = gray(
            mtm,
            &row.cmd,
            NSFont::monospacedSystemFontOfSize_weight(12.0, 0.0),
        );
        cmd.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        cmd.setContentCompressionResistancePriority_forOrientation(
            1.0,
            NSLayoutConstraintOrientation::Horizontal,
        );
        text.push(Retained::into_super(Retained::into_super(cmd)));
    }
    let text = stack(mtm, V, &refs(&text), 0.0);
    text.setSpacing(3.0);
    text.setAlignment(NSLayoutAttribute::Leading);
    text.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);

    let primary = match row.primary {
        Primary::Open => small_button(mtm, "Open", sel!(openRow:), index, target),
        Primary::Show => small_button(mtm, "Show", sel!(openRow:), index, target),
        Primary::Start { enabled } => {
            let b = small_button(mtm, "Start ▶", sel!(startRow:), index, target);
            b.setBezelColor(Some(&NSColor::controlAccentColor()));
            b.setEnabled(enabled);
            b
        }
    };
    let mut views: Vec<Retained<NSView>> = vec![
        Retained::into_super(Retained::into_super(image)),
        Retained::into_super(text),
        Retained::into_super(Retained::into_super(primary)),
    ];
    if row.stop {
        let stop = small_button(mtm, "×", sel!(stopRow:), index, target);
        stop.setToolTip(Some(&NSString::from_str("Stop")));
        views.push(Retained::into_super(Retained::into_super(stop)));
    }
    let view = stack(mtm, H, &refs(&views), 0.0);
    view.setSpacing(12.0);
    view.setEdgeInsets(objc2_foundation::NSEdgeInsets {
        top: 12.0,
        left: 14.0,
        bottom: 12.0,
        right: 14.0,
    });
    Retained::into_super(view)
}

fn tag_view(mtm: MainThreadMarker, tag: Tag) -> Retained<NSBox> {
    let color = match tag {
        Tag::Open | Tag::Running => NSColor::systemGreenColor(),
        Tag::Exited => NSColor::systemRedColor(),
        Tag::Detached | Tag::Stopped => NSColor::secondaryLabelColor(),
    };
    let label = NSTextField::labelWithString(&NSString::from_str(tag.text()), mtm);
    label.setFont(Some(&NSFont::systemFontOfSize(11.0)));
    label.setTextColor(Some(&color));
    let pill = NSBox::new(mtm);
    pill.setBoxType(NSBoxType::Custom);
    pill.setTitlePosition(NSTitlePosition::NoTitle);
    pill.setBorderWidth(0.0);
    pill.setCornerRadius(8.0);
    pill.setFillColor(&color.colorWithAlphaComponent(0.18));
    pill.setContentViewMargins(objc2_foundation::NSSize::new(7.0, 1.0));
    pill.setContentView(Some(&label));
    pill.sizeToFit();
    pill
}

fn empty_view(mtm: MainThreadMarker, title: &str, detail: &str) -> Retained<NSView> {
    let title = NSTextField::labelWithString(&NSString::from_str(title), mtm);
    title.setFont(Some(&NSFont::boldSystemFontOfSize(14.0)));
    let detail = NSTextField::wrappingLabelWithString(&NSString::from_str(detail), mtm);
    detail.setTextColor(Some(&NSColor::secondaryLabelColor()));
    detail.setSelectable(true);
    detail.setAlignment(objc2_app_kit::NSTextAlignment::Center);
    let view = stack(mtm, V, &[&title, &detail], 0.0);
    view.setSpacing(4.0);
    view.setAlignment(NSLayoutAttribute::CenterX);
    view.setEdgeInsets(objc2_foundation::NSEdgeInsets {
        top: 28.0,
        left: 16.0,
        bottom: 28.0,
        right: 16.0,
    });
    Retained::into_super(view)
}

fn gray(mtm: MainThreadMarker, text: &str, font: Retained<NSFont>) -> Retained<NSTextField> {
    let label = NSTextField::labelWithString(&NSString::from_str(text), mtm);
    label.setFont(Some(&font));
    label.setTextColor(Some(&NSColor::secondaryLabelColor()));
    label
}

fn small_button(
    mtm: MainThreadMarker,
    title: &str,
    action: Sel,
    tag: usize,
    target: &AnyObject,
) -> Retained<NSButton> {
    let b = unsafe {
        NSButton::buttonWithTitle_target_action(
            &NSString::from_str(title),
            Some(target),
            Some(action),
            mtm,
        )
    };
    b.setControlSize(objc2_app_kit::NSControlSize::Small);
    b.setFont(Some(&NSFont::systemFontOfSize(12.0)));
    b.setTag(tag as isize);
    b
}

fn separator(mtm: MainThreadMarker) -> Retained<NSView> {
    let line = NSBox::new(mtm);
    line.setBoxType(NSBoxType::Separator);
    Retained::into_super(line)
}
