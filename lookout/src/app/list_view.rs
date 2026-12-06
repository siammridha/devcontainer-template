use std::cell::Cell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSBezierPath, NSColor, NSControl, NSEvent, NSFont, NSFontWeightSemibold, NSImageScaling,
    NSImageView, NSLayoutAnchor, NSLayoutConstraintOrientation, NSLayoutYAxisAnchor,
    NSLineBreakMode, NSScrollView, NSTextAlignment, NSTextField, NSTrackingArea,
    NSTrackingAreaOptions, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use lookout::lists::{Body, Primary, Row, Tag};

use super::project_window::icon;

const WIN: u32 = 0x0c0c0d;
const LINE: u32 = 0x2a2a2e;
const INK: u32 = 0xececf0;
const DIM: u32 = 0x9a9aa0;
const ACC: u32 = 0x0a7cff;
const GREEN: u32 = 0x5fd07a;
const RED: u32 = 0xff6b6b;
const TAG_GRAY: u32 = 0x38383c;
const BUTTON_FILL: u32 = 0x3a3a3e;
const TILE: u32 = 0x1c1c1f;
const WHITE: u32 = 0xffffff;

const BAR_HEIGHT: f64 = 40.0;
const ROW_HEIGHT: f64 = 62.0;
const ROW_MIDDLE: f64 = 30.5;

pub fn hex(rgb: u32) -> Retained<NSColor> {
    hex_alpha(rgb, 1.0)
}

fn hex_alpha(rgb: u32, alpha: f64) -> Retained<NSColor> {
    let part = |shift: u32| f64::from((rgb >> shift) & 0xff) / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(part(16), part(8), part(0), alpha)
}

fn rounded(bounds: NSRect, fill: Option<&NSColor>, border: Option<&NSColor>, radius: f64) {
    let rect = match border {
        Some(_) => NSRect::new(
            NSPoint::new(bounds.origin.x + 0.5, bounds.origin.y + 0.5),
            NSSize::new(bounds.size.width - 1.0, bounds.size.height - 1.0),
        ),
        None => bounds,
    };
    let r = if border.is_some() {
        radius - 0.5
    } else {
        radius
    };
    let path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, r, r);
    if let Some(fill) = fill {
        fill.setFill();
        path.fill();
    }
    if let Some(border) = border {
        border.setStroke();
        path.setLineWidth(1.0);
        path.stroke();
    }
}

pub struct PanelIvars {
    fill: Option<Retained<NSColor>>,
    radius: f64,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutPanel"]
    #[ivars = PanelIvars]
    pub struct Panel;

    impl Panel {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let ivars = self.ivars();
            rounded(self.bounds(), ivars.fill.as_deref(), None, ivars.radius);
        }
    }
);

pub fn panel(
    mtm: MainThreadMarker,
    fill: Option<Retained<NSColor>>,
    radius: f64,
) -> Retained<Panel> {
    let this = Panel::alloc(mtm).set_ivars(PanelIvars { fill, radius });
    unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Plain,
    Primary,
    Stop,
}

pub struct ButtonIvars {
    kind: Kind,
    hover: Cell<bool>,
    icon: Option<Retained<NSImageView>>,
}

define_class!(
    #[unsafe(super(NSControl, NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutFlatButton"]
    #[ivars = ButtonIvars]
    struct FlatButton;

    impl FlatButton {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let ivars = self.ivars();
            let hover = ivars.hover.get();
            let bounds = self.bounds();
            match ivars.kind {
                Kind::Plain => {
                    let border = hex(if hover { ACC } else { LINE });
                    rounded(bounds, Some(&hex(BUTTON_FILL)), Some(&border), 6.0);
                }
                Kind::Primary => rounded(bounds, Some(&hex(ACC)), Some(&hex(ACC)), 6.0),
                Kind::Stop if hover => {
                    rounded(bounds, Some(&hex_alpha(0xffffff, 0.1)), None, 6.0);
                }
                Kind::Stop => {}
            }
        }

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

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        // Without a mouseDown: override the mouseUp: goes to another view.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {}

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            let p = self.convertPoint_fromView(event.locationInWindow(), None);
            let b = self.bounds();
            let inside = p.x >= 0.0 && p.x < b.size.width && p.y >= 0.0 && p.y < b.size.height;
            if inside && self.isEnabled() {
                // The action can rebuild the list and free this button before it returns.
                let _keep = self.retain();
                let target = self.target();
                unsafe { self.sendAction_to(self.action(), target.as_deref()) };
            }
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            self.set_hover(true);
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.set_hover(false);
        }
    }
);

impl FlatButton {
    fn new(
        mtm: MainThreadMarker,
        kind: Kind,
        title: &str,
        action: Sel,
        tag: usize,
        target: &AnyObject,
    ) -> Retained<Self> {
        let image = match kind {
            Kind::Plain => None,
            Kind::Primary => Some(("play.fill", WHITE)),
            Kind::Stop => Some(("xmark", DIM)),
        }
        .map(|(symbol, color)| {
            let view = NSImageView::imageViewWithImage(&icon(symbol, title), mtm);
            view.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
            view.setContentTintColor(Some(&hex(color)));
            view
        });
        let this = Self::alloc(mtm).set_ivars(ButtonIvars {
            kind,
            hover: Cell::new(false),
            icon: image.clone(),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        unsafe {
            this.setTarget(Some(target));
            this.setAction(Some(action));
        }
        this.setTag(tag as isize);
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                NSRect::ZERO,
                NSTrackingAreaOptions::MouseEnteredAndExited
                    | NSTrackingAreaOptions::ActiveInActiveApp
                    | NSTrackingAreaOptions::InVisibleRect,
                Some(&this),
                None,
            )
        };
        this.addTrackingArea(&area);

        if kind == Kind::Stop {
            this.setToolTip(Some(&NSString::from_str(title)));
            size(&this, 26.0, 26.0);
            if let Some(image) = &image {
                add(&this, image);
                size(image, 14.0, 14.0);
                eq(&image.centerXAnchor(), &this.centerXAnchor(), 0.0);
                eq(&image.centerYAnchor(), &this.centerYAnchor(), 0.0);
            }
            return this;
        }
        let color = if kind == Kind::Primary { WHITE } else { INK };
        let label = text(mtm, title, NSFont::systemFontOfSize(12.0), color);
        add(&this, &label);
        this.heightAnchor()
            .constraintEqualToConstant(21.0)
            .setActive(true);
        eq(&label.centerYAnchor(), &this.centerYAnchor(), 0.0);
        eq(&this.trailingAnchor(), &label.trailingAnchor(), 9.0);
        match &image {
            Some(image) => {
                add(&this, image);
                size(image, 14.0, 14.0);
                eq(&image.leadingAnchor(), &this.leadingAnchor(), 9.0);
                eq(&image.centerYAnchor(), &this.centerYAnchor(), 0.0);
                eq(&label.leadingAnchor(), &image.trailingAnchor(), 4.0);
            }
            None => eq(&label.leadingAnchor(), &this.leadingAnchor(), 9.0),
        }
        this
    }

    fn set_hover(&self, hover: bool) {
        let ivars = self.ivars();
        ivars.hover.set(hover);
        if ivars.kind == Kind::Stop
            && let Some(icon) = &ivars.icon
        {
            icon.setContentTintColor(Some(&hex(if hover { INK } else { DIM })));
        }
        let view: &NSView = self;
        view.setNeedsDisplay(true);
    }

    fn disable(&self) {
        self.setEnabled(false);
        self.setAlphaValue(0.4);
    }
}

fn add(parent: &NSView, child: &NSView) {
    child.setTranslatesAutoresizingMaskIntoConstraints(false);
    parent.addSubview(child);
}

fn eq(a: &NSLayoutAnchor, b: &NSLayoutAnchor, constant: f64) {
    a.constraintEqualToAnchor_constant(b, constant)
        .setActive(true);
}

fn at_most(a: &NSLayoutAnchor, b: &NSLayoutAnchor, constant: f64) {
    a.constraintLessThanOrEqualToAnchor_constant(b, constant)
        .setActive(true);
}

fn size(view: &NSView, width: f64, height: f64) {
    view.widthAnchor()
        .constraintEqualToConstant(width)
        .setActive(true);
    view.heightAnchor()
        .constraintEqualToConstant(height)
        .setActive(true);
}

fn fill_width(view: &NSView, parent: &NSView) {
    eq(&view.leadingAnchor(), &parent.leadingAnchor(), 0.0);
    eq(&view.trailingAnchor(), &parent.trailingAnchor(), 0.0);
}

fn text(
    mtm: MainThreadMarker,
    value: &str,
    font: Retained<NSFont>,
    color: u32,
) -> Retained<NSTextField> {
    let label = NSTextField::labelWithString(&NSString::from_str(value), mtm);
    label.setFont(Some(&font));
    label.setTextColor(Some(&hex(color)));
    label
}

fn shrinks(label: &NSTextField) {
    label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    label.setContentCompressionResistancePriority_forOrientation(
        250.0,
        NSLayoutConstraintOrientation::Horizontal,
    );
}

pub fn build(
    mtm: MainThreadMarker,
    frame: NSRect,
    title: &str,
    new_terminal: bool,
    body: &Body,
    note: Option<&str>,
    target: &AnyObject,
) -> Retained<NSView> {
    let root = panel(mtm, Some(hex(WIN)), 0.0);
    root.setFrame(frame);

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
    eq(&name.leadingAnchor(), &bar.leadingAnchor(), 10.0);
    eq(&name.centerYAnchor(), &bar.centerYAnchor(), 0.0);
    if new_terminal {
        let button = FlatButton::new(
            mtm,
            Kind::Plain,
            "+ New terminal",
            sel!(newTerminal:),
            0,
            target,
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

    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), NSRect::ZERO);
    scroll.setDrawsBackground(false);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    add(&root, &scroll);
    eq(&scroll.topAnchor(), &line.bottomAnchor(), 0.0);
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
    let image = NSImageView::imageViewWithImage(&icon(row.symbol, &row.name), mtm);
    image.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
    image.setContentTintColor(Some(&hex(DIM)));
    add(&tile, &image);
    size(&image, 18.0, 18.0);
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
        Primary::Open => FlatButton::new(mtm, Kind::Plain, "Open", sel!(openRow:), index, target),
        Primary::Show => FlatButton::new(mtm, Kind::Plain, "Show", sel!(openRow:), index, target),
        Primary::Start { enabled } => {
            let b = FlatButton::new(mtm, Kind::Primary, "Start", sel!(startRow:), index, target);
            if !enabled {
                b.disable();
            }
            b
        }
    }];
    if row.stop {
        buttons.push(FlatButton::new(
            mtm,
            Kind::Stop,
            "Stop session",
            sel!(stopRow:),
            index,
            target,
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
