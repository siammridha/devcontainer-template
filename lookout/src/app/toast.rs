use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol};
use objc2::{
    AnyThread, ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class,
    msg_send, sel,
};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityGroupRole, NSAnimationContext, NSBackingStoreType,
    NSBezierPath, NSButton, NSColor, NSEvent, NSFont, NSFontAttributeName, NSFontWeightSemibold,
    NSForegroundColorAttributeName, NSLayoutConstraint, NSScreen, NSStatusWindowLevel, NSTextField,
    NSTrackingArea, NSTrackingAreaOptions, NSView, NSWindingRule, NSWindow, NSWindowStyleMask,
    NSWorkspace,
};
use objc2_foundation::{
    NSAttributedString, NSDictionary, NSObject, NSPoint, NSRect, NSSize, NSString,
};
use objc2_quartz_core::CAMediaTimingFunction;

use lookout::toast::needs_more;

use super::style::{
    ACC, DIM, GREEN, INK, Icon, RED, YELLOW, add, eq, glass, hex, icon_image, size, status_dot,
    text,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Ok,
    Notice,
    Error,
}

impl Tone {
    fn color(self) -> u32 {
        match self {
            Tone::Ok => GREEN,
            Tone::Notice => YELLOW,
            Tone::Error => RED,
        }
    }

    fn seconds(self) -> f64 {
        match self {
            Tone::Error => 6.0,
            _ => 3.0,
        }
    }
}

const WIDTH: f64 = 340.0;
const RADIUS: f64 = 14.0;
const EASE: [f32; 4] = [0.2, 0.8, 0.2, 1.0];
const SHOW_MORE: &str = "Show full error";
const SHOW_LESS: &str = "Show less";
const SHOW_LOG: &str = "Show log";
const MAX_SHOWN: usize = 3;

pub struct EdgeIvars {
    color: Retained<NSColor>,
}

// Like the demo's inset left shadow: the toast outline minus itself shifted 3 pt right.
define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutToastEdge"]
    #[ivars = EdgeIvars]
    struct Edge;

    impl Edge {
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, _point: NSPoint) -> *mut NSView {
            std::ptr::null_mut()
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let b = self.bounds();
            let shifted = NSRect::new(NSPoint::new(3.0, 0.0), b.size);
            let band = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(b, RADIUS, RADIUS);
            band.appendBezierPath(&NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                shifted, RADIUS, RADIUS,
            ));
            band.setWindingRule(NSWindingRule::EvenOdd);
            band.addClip();
            self.ivars().color.setFill();
            NSBezierPath::fillRect(NSRect::new(
                NSPoint::new(0.0, 0.0),
                NSSize::new(3.0 + RADIUS, b.size.height),
            ));
        }
    }
);

/// The full container log a failure toast opens with "Show log".
pub struct Log {
    pub project: PathBuf,
    pub name: String,
    pub text: String,
}

struct Shown {
    key: u64,
    tone: Tone,
    view: Retained<NSView>,
    area: Retained<NSTrackingArea>,
    hover: Cell<bool>,
    slide: Retained<NSLayoutConstraint>,
    away: f64,
    body: Option<Retained<NSTextField>>,
    open: Cell<bool>,
    /// A toast for work still going on: it has no timer and is never pushed out.
    working: bool,
    bottom: RefCell<Option<Retained<NSLayoutConstraint>>>,
    log: Option<Log>,
}

pub struct Ivars {
    host: Retained<NSView>,
    /// The newest toast sits 12 pt above this view; without one, 16 pt above the host's bottom.
    above: Option<Retained<NSView>>,
    /// The borderless window toasts use when no project window is open.
    window: Option<Retained<NSWindow>>,
    /// Oldest first; the newest is at the bottom of the stack.
    shown: RefCell<Vec<Shown>>,
    next: Cell<u64>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutToaster"]
    #[ivars = Ivars]
    pub struct Toaster;

    unsafe impl NSObjectProtocol for Toaster {}

    impl Toaster {
        /// From a toast's close button, or its timer with the toast itself.
        #[unsafe(method(hideToast:))]
        fn hide_toast(&self, sender: Option<&NSView>) {
            if let Some(index) = sender.and_then(|s| self.index_of(s)) {
                self.hide(index);
            }
        }

        #[unsafe(method(toastMore:))]
        fn toast_more(&self, sender: &NSButton) {
            let shown = self.ivars().shown.borrow();
            let Some(toast) = self.index_of(sender).map(|i| &shown[i]) else {
                return;
            };
            let open = !toast.open.get();
            toast.open.set(open);
            if let Some(body) = &toast.body {
                body.setMaximumNumberOfLines(if open { 0 } else { 2 });
            }
            link_title(sender, if open { SHOW_LESS } else { SHOW_MORE });
            self.cancel_timer(&toast.view);
            if !open && !toast.hover.get() {
                self.start_timer(&toast.view, toast.tone);
            }
        }

        #[unsafe(method(showLog:))]
        fn show_log(&self, sender: &NSButton) {
            let shown = self.ivars().shown.borrow();
            let log = self.index_of(sender).and_then(|i| shown[i].log.as_ref());
            if let Some(log) = log {
                super::open_container_log(self.mtm(), &log.project, &log.name, &log.text);
            }
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, event: &NSEvent) {
            self.set_hover(event, true);
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, event: &NSEvent) {
            self.set_hover(event, false);
        }
    }
);

impl Toaster {
    pub fn new(mtm: MainThreadMarker, host: &NSView, above: Option<&NSView>) -> Retained<Self> {
        Self::make(mtm, host.retain(), above.map(|v| v.retain()), None)
    }

    /// A toaster in its own clear window at the bottom right of the screen.
    pub fn on_screen(mtm: MainThreadMarker) -> Retained<Self> {
        let screen = NSScreen::mainScreen(mtm).map(|s| s.visibleFrame());
        let area = screen.unwrap_or(NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(800.0, 600.0),
        ));
        let frame_size = NSSize::new(WIDTH + 40.0, 420.0);
        let frame = NSRect::new(
            NSPoint::new(
                area.origin.x + area.size.width - frame_size.width,
                area.origin.y,
            ),
            frame_size,
        );
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                frame,
                NSWindowStyleMask::Borderless,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { window.setReleasedWhenClosed(false) };
        window.setOpaque(false);
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        window.setHasShadow(false);
        window.setLevel(NSStatusWindowLevel);
        let host = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        window.setContentView(Some(&host));
        Self::make(mtm, host, None, Some(window))
    }

    fn make(
        mtm: MainThreadMarker,
        host: Retained<NSView>,
        above: Option<Retained<NSView>>,
        window: Option<Retained<NSWindow>>,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            host,
            above,
            window,
            shown: RefCell::new(Vec::new()),
            next: Cell::new(0),
        });
        unsafe { msg_send![super(this), init] }
    }

    pub fn show(&self, tone: Tone, title: &str, detail: &str) {
        self.add(tone, title, detail, false, None);
    }

    /// A notice that stays until `finish` replaces it; returns its key for that.
    pub fn working(&self, title: &str) -> u64 {
        self.add(Tone::Notice, title, "", true, None)
    }

    /// Replaces the working toast `key` in its place, or shows a new toast when it was closed.
    pub fn finish(&self, key: u64, tone: Tone, title: &str, detail: &str) {
        self.replace(key, tone, title, detail, None);
    }

    /// Like `finish` with an error, plus a "Show log" button that opens `log`.
    pub fn finish_with_log(&self, key: u64, title: &str, detail: &str, log: Log) {
        self.replace(key, Tone::Error, title, detail, Some(log));
    }

    fn replace(&self, key: u64, tone: Tone, title: &str, detail: &str, log: Option<Log>) {
        let ivars = self.ivars();
        let index = ivars.shown.borrow().iter().position(|s| s.key == key);
        let Some(index) = index else {
            self.add(tone, title, detail, false, log);
            return;
        };
        let hover = ivars.shown.borrow()[index].hover.get();
        let toast = self.make_toast(tone, title, detail, false, hover, log);
        toast.slide.setConstant(self.margin());
        let old = std::mem::replace(&mut ivars.shown.borrow_mut()[index], toast);
        old.view.removeFromSuperview();
        self.restack();
        ivars.host.layoutSubtreeIfNeeded();
        let view = ivars.shown.borrow()[index].view.clone();
        if !hover {
            self.start_timer(&view, tone);
        }
    }

    fn add(&self, tone: Tone, title: &str, detail: &str, working: bool, log: Option<Log>) -> u64 {
        let ivars = self.ivars();
        if let Some(window) = &ivars.window {
            window.orderFrontRegardless();
        }
        let oldest = {
            let shown = ivars.shown.borrow();
            (shown.len() >= MAX_SHOWN)
                .then(|| shown.iter().position(|s| !s.working))
                .flatten()
        };
        if let Some(index) = oldest {
            self.hide(index);
        }
        let toast = self.make_toast(tone, title, detail, working, false, log);
        let key = toast.key;
        let view = toast.view.clone();
        let slide = toast.slide.clone();
        ivars.shown.borrow_mut().push(toast);
        self.restack();
        let host = ivars.host.clone();
        host.layoutSubtreeIfNeeded();
        let margin = self.margin();
        if reduce_motion() {
            slide.setConstant(margin);
            host.layoutSubtreeIfNeeded();
        } else {
            view.setAlphaValue(0.0);
            let v = view.clone();
            run(
                move || {
                    constraint_animator(&slide).setConstant(margin);
                    view_animator(&v).setAlphaValue(1.0);
                    host.layoutSubtreeIfNeeded();
                },
                || {},
            );
        }
        if !working {
            self.start_timer(&view, tone);
        }
        key
    }

    /// `hover` says the pointer is already over its place, as when a working toast is replaced.
    fn make_toast(
        &self,
        tone: Tone,
        title: &str,
        detail: &str,
        working: bool,
        hover: bool,
        log: Option<Log>,
    ) -> Shown {
        let ivars = self.ivars();
        let target: &AnyObject = self.as_ref();
        let (view, body) = build(self.mtm(), tone, title, detail, log.as_ref(), target);
        let mut options = NSTrackingAreaOptions::MouseEnteredAndExited
            | NSTrackingAreaOptions::ActiveAlways
            | NSTrackingAreaOptions::InVisibleRect;
        if hover {
            options |= NSTrackingAreaOptions::AssumeInside;
        }
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                NSRect::ZERO,
                options,
                Some(target),
                None,
            )
        };
        view.addTrackingArea(&area);
        let host = &ivars.host;
        add(host, &view);
        let away = -(view.fittingSize().width + 24.0);
        let slide = host
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&view.trailingAnchor(), away);
        slide.setActive(true);
        let key = ivars.next.get();
        ivars.next.set(key + 1);
        Shown {
            key,
            tone,
            view,
            area,
            hover: Cell::new(hover),
            slide,
            away,
            body,
            open: Cell::new(false),
            working,
            bottom: RefCell::new(None),
            log,
        }
    }

    fn margin(&self) -> f64 {
        if self.ivars().above.is_some() {
            12.0
        } else {
            16.0
        }
    }

    /// Puts the newest toast at the bottom and each older one 8 pt above the next.
    fn restack(&self) {
        let ivars = self.ivars();
        let shown = ivars.shown.borrow();
        for toast in shown.iter() {
            if let Some(old) = toast.bottom.take() {
                old.setActive(false);
            }
        }
        for (i, toast) in shown.iter().enumerate() {
            let bottom = match (shown.get(i + 1), &ivars.above) {
                (Some(newer), _) => toast
                    .view
                    .bottomAnchor()
                    .constraintEqualToAnchor_constant(&newer.view.topAnchor(), -8.0),
                (None, Some(above)) => toast
                    .view
                    .bottomAnchor()
                    .constraintEqualToAnchor_constant(&above.topAnchor(), -12.0),
                (None, None) => toast
                    .view
                    .bottomAnchor()
                    .constraintEqualToAnchor_constant(&ivars.host.bottomAnchor(), -16.0),
            };
            bottom.setActive(true);
            toast.bottom.replace(Some(bottom));
        }
    }

    /// The hide timer waits while the pointer is over the toast, and starts again in full when it leaves.
    fn set_hover(&self, event: &NSEvent, hover: bool) {
        let Some(area) = event.trackingArea() else {
            return;
        };
        let shown = self.ivars().shown.borrow();
        let Some(toast) = shown.iter().find(|s| *s.area == *area) else {
            return;
        };
        toast.hover.set(hover);
        self.cancel_timer(&toast.view);
        if !hover && !toast.working && !toast.open.get() {
            self.start_timer(&toast.view, toast.tone);
        }
    }

    fn index_of(&self, view: &NSView) -> Option<usize> {
        self.ivars()
            .shown
            .borrow()
            .iter()
            .position(|s| view.isDescendantOf(&s.view))
    }

    fn hide(&self, index: usize) {
        let ivars = self.ivars();
        let toast = ivars.shown.borrow_mut().remove(index);
        self.cancel_timer(&toast.view);
        // Its own bottom constraint stays, so it slides out from where it was.
        self.restack();
        let window = ivars
            .window
            .clone()
            .filter(|_| ivars.shown.borrow().is_empty());
        let gone = move |view: &NSView| {
            view.removeFromSuperview();
            if let Some(window) = &window {
                window.orderOut(None);
            }
        };
        if reduce_motion() {
            gone(&toast.view);
            return ivars.host.layoutSubtreeIfNeeded();
        }
        let host = ivars.host.clone();
        let Shown {
            view, slide, away, ..
        } = toast;
        let v = view.clone();
        run(
            move || {
                constraint_animator(&slide).setConstant(away);
                view_animator(&v).setAlphaValue(0.0);
                host.layoutSubtreeIfNeeded();
            },
            move || gone(&view),
        );
    }

    fn start_timer(&self, view: &NSView, tone: Tone) {
        let _: () = unsafe {
            msg_send![self, performSelector: sel!(hideToast:), withObject: Some(view), afterDelay: tone.seconds()]
        };
    }

    fn cancel_timer(&self, view: &NSView) {
        let _: () = unsafe {
            msg_send![NSObject::class(), cancelPreviousPerformRequestsWithTarget: self, selector: sel!(hideToast:), object: Some(view)]
        };
    }
}

fn build(
    mtm: MainThreadMarker,
    tone: Tone,
    title: &str,
    detail: &str,
    log: Option<&Log>,
    target: &AnyObject,
) -> (Retained<NSView>, Option<Retained<NSTextField>>) {
    let (view, content) = glass(mtm, RADIUS);
    view.setAccessibilityElement(true);
    view.setAccessibilityRole(Some(unsafe { NSAccessibilityGroupRole }));
    view.setAccessibilityIdentifier(Some(&NSString::from_str("toast")));
    view.setAccessibilityLabel(Some(&NSString::from_str(title)));
    unsafe { view.setAccessibilityValue(Some(&NSString::from_str(detail))) };
    view.widthAnchor()
        .constraintLessThanOrEqualToConstant(WIDTH)
        .setActive(true);

    let edge = Edge::alloc(mtm).set_ivars(EdgeIvars {
        color: hex(tone.color()),
    });
    let edge: Retained<Edge> = unsafe { msg_send![super(edge), initWithFrame: NSRect::ZERO] };
    edge.setTranslatesAutoresizingMaskIntoConstraints(false);
    add(&content, &edge);
    super::style::fill(&edge, &content);

    let tone_name = match tone {
        Tone::Ok => "ok",
        Tone::Notice => "notice",
        Tone::Error => "error",
    };
    let dot = status_dot(mtm, 8.0, tone.color(), tone_name, "toast.tone");
    add(&content, &dot);
    eq(&dot.leadingAnchor(), &content.leadingAnchor(), 14.0);

    let heading = text(
        mtm,
        title,
        NSFont::systemFontOfSize_weight(13.0, unsafe { NSFontWeightSemibold }),
        INK,
    );
    heading.setSelectable(true);
    add(&content, &heading);
    eq(&heading.leadingAnchor(), &dot.trailingAnchor(), 7.0);
    eq(&heading.topAnchor(), &content.topAnchor(), 9.0);
    eq(&dot.centerYAnchor(), &heading.centerYAnchor(), 0.0);

    let close = unsafe {
        NSButton::buttonWithImage_target_action(
            &icon_image(Icon::Symbol("xmark"), None, 10.0),
            Some(target),
            Some(sel!(hideToast:)),
            mtm,
        )
    };
    close.setBordered(false);
    close.setContentTintColor(Some(&hex(DIM)));
    close.setAccessibilityLabel(Some(&NSString::from_str("Close")));
    close.setAccessibilityIdentifier(Some(&NSString::from_str("toast.close")));
    add(&content, &close);
    size(&close, 16.0, 16.0);
    eq(&content.trailingAnchor(), &close.trailingAnchor(), 8.0);
    eq(&close.centerYAnchor(), &heading.centerYAnchor(), 0.0);
    eq(&close.leadingAnchor(), &heading.trailingAnchor(), 10.0);

    let mut last = heading.bottomAnchor();
    let mut gap = 9.0;
    let body = (!detail.is_empty()).then(|| {
        let body = NSTextField::wrappingLabelWithString(&NSString::from_str(detail), mtm);
        let font = if tone == Tone::Error {
            NSFont::monospacedSystemFontOfSize_weight(11.0, 0.0)
        } else {
            NSFont::systemFontOfSize(12.0)
        };
        body.setFont(Some(&font));
        body.setTextColor(Some(&hex(DIM)));
        body.setSelectable(true);
        body.setPreferredMaxLayoutWidth(WIDTH - 21.0 - 12.0);
        if tone == Tone::Error {
            body.setMaximumNumberOfLines(2);
        }
        add(&content, &body);
        eq(&body.leadingAnchor(), &heading.leadingAnchor(), 0.0);
        eq(&body.topAnchor(), &last, 3.0);
        body.trailingAnchor()
            .constraintLessThanOrEqualToAnchor_constant(&content.trailingAnchor(), -12.0)
            .setActive(true);
        last = body.bottomAnchor();
        body
    });
    let link = match log {
        Some(_) => Some((SHOW_LOG, sel!(showLog:), "toast.log")),
        None => (tone == Tone::Error && needs_more(detail)).then_some((
            SHOW_MORE,
            sel!(toastMore:),
            "toast.more",
        )),
    };
    if let Some((label, action, id)) = link {
        let more = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(label),
                Some(target),
                Some(action),
                mtm,
            )
        };
        more.setBordered(false);
        link_title(&more, label);
        more.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
        add(&content, &more);
        eq(&more.leadingAnchor(), &heading.leadingAnchor(), 0.0);
        eq(&more.topAnchor(), &last, 5.0);
        last = more.bottomAnchor();
        gap = 9.0;
    }
    eq(&content.bottomAnchor(), &last, gap);
    (view.into_super(), body)
}

fn link_title(button: &NSButton, title: &str) {
    let color = hex(ACC);
    let font = NSFont::systemFontOfSize_weight(12.0, unsafe { NSFontWeightSemibold });
    let keys = unsafe { [NSForegroundColorAttributeName, NSFontAttributeName] };
    let values: [&AnyObject; 2] = [&color, &font];
    let attrs = NSDictionary::from_slices(&keys, &values);
    let text = unsafe {
        NSAttributedString::initWithString_attributes(
            NSAttributedString::alloc(),
            &NSString::from_str(title),
            Some(&attrs),
        )
    };
    button.setAttributedTitle(&text);
    button.setAccessibilityLabel(Some(&NSString::from_str(title)));
}

fn reduce_motion() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

fn view_animator(view: &NSView) -> Retained<NSView> {
    unsafe { msg_send![view, animator] }
}

fn constraint_animator(constraint: &NSLayoutConstraint) -> Retained<NSLayoutConstraint> {
    unsafe { msg_send![constraint, animator] }
}

fn run(changes: impl Fn() + 'static, done: impl Fn() + 'static) {
    let changes = RcBlock::new(move |context: NonNull<NSAnimationContext>| {
        let context = unsafe { context.as_ref() };
        context.setDuration(0.28);
        context.setAllowsImplicitAnimation(true);
        context.setTimingFunction(Some(&CAMediaTimingFunction::functionWithControlPoints(
            EASE[0], EASE[1], EASE[2], EASE[3],
        )));
        changes();
    });
    let done = RcBlock::new(done);
    NSAnimationContext::runAnimationGroup_completionHandler(&changes, Some(&done));
}
