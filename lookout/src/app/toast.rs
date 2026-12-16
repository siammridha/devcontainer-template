use std::cell::{Cell, RefCell};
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
    NSBezierPath, NSButton, NSColor, NSFont, NSFontAttributeName, NSFontWeightSemibold,
    NSForegroundColorAttributeName, NSLayoutConstraint, NSScreen, NSStatusWindowLevel, NSTextField,
    NSView, NSWindingRule, NSWindow, NSWindowStyleMask, NSWorkspace,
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

struct Shown {
    view: Retained<NSView>,
    slide: Retained<NSLayoutConstraint>,
    away: f64,
    body: Option<Retained<NSTextField>>,
}

pub struct Ivars {
    host: Retained<NSView>,
    /// The toast sits 12 pt above this view; without one, 16 pt above the host's bottom.
    above: Option<Retained<NSView>>,
    /// The borderless window a toast uses when no project window is open.
    window: Option<Retained<NSWindow>>,
    shown: RefCell<Option<Shown>>,
    open: Cell<bool>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutToaster"]
    #[ivars = Ivars]
    pub struct Toaster;

    unsafe impl NSObjectProtocol for Toaster {}

    impl Toaster {
        #[unsafe(method(hideToast:))]
        fn hide_toast(&self, _sender: Option<&AnyObject>) {
            self.hide();
        }

        #[unsafe(method(toastMore:))]
        fn toast_more(&self, sender: &NSButton) {
            let open = !self.ivars().open.get();
            self.ivars().open.set(open);
            if let Some(body) = self.ivars().shown.borrow().as_ref().and_then(|s| s.body.clone()) {
                body.setMaximumNumberOfLines(if open { 0 } else { 2 });
            }
            link_title(sender, if open { SHOW_LESS } else { SHOW_MORE });
            self.cancel_timer();
            if !open {
                self.start_timer(Tone::Error);
            }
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
            shown: RefCell::new(None),
            open: Cell::new(false),
        });
        unsafe { msg_send![super(this), init] }
    }

    pub fn show(&self, tone: Tone, title: &str, detail: &str) {
        let mtm = self.mtm();
        let ivars = self.ivars();
        self.cancel_timer();
        if let Some(old) = ivars.shown.take() {
            old.view.removeFromSuperview();
        }
        ivars.open.set(false);
        if let Some(window) = &ivars.window {
            window.orderFrontRegardless();
        }
        let target: &AnyObject = self.as_ref();
        let (view, body) = build(mtm, tone, title, detail, target);
        let host = &ivars.host;
        add(host, &view);
        match &ivars.above {
            Some(above) => eq(&view.bottomAnchor(), &above.topAnchor(), -12.0),
            None => eq(&view.bottomAnchor(), &host.bottomAnchor(), -16.0),
        }
        let margin = if ivars.above.is_some() { 12.0 } else { 16.0 };
        let away = -(view.fittingSize().width + 24.0);
        let slide = host
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&view.trailingAnchor(), away);
        slide.setActive(true);
        host.layoutSubtreeIfNeeded();
        if reduce_motion() {
            slide.setConstant(margin);
        } else {
            view.setAlphaValue(0.0);
            let (s, v, h) = (slide.clone(), view.clone(), host.clone());
            run(
                move || {
                    constraint_animator(&s).setConstant(margin);
                    view_animator(&v).setAlphaValue(1.0);
                    h.layoutSubtreeIfNeeded();
                },
                || {},
            );
        }
        ivars.shown.replace(Some(Shown {
            view,
            slide,
            away,
            body,
        }));
        self.start_timer(tone);
    }

    fn hide(&self) {
        self.cancel_timer();
        let ivars = self.ivars();
        let Some(shown) = ivars.shown.take() else {
            return;
        };
        let window = ivars.window.clone();
        let gone = move |view: &NSView| {
            view.removeFromSuperview();
            if let Some(window) = &window {
                window.orderOut(None);
            }
        };
        if reduce_motion() {
            return gone(&shown.view);
        }
        let host = ivars.host.clone();
        let Shown {
            view, slide, away, ..
        } = shown;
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

    fn start_timer(&self, tone: Tone) {
        let _: () = unsafe {
            msg_send![self, performSelector: sel!(hideToast:), withObject: None::<&AnyObject>, afterDelay: tone.seconds()]
        };
    }

    fn cancel_timer(&self) {
        let _: () =
            unsafe { msg_send![NSObject::class(), cancelPreviousPerformRequestsWithTarget: self] };
    }
}

fn build(
    mtm: MainThreadMarker,
    tone: Tone,
    title: &str,
    detail: &str,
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
    if tone == Tone::Error && needs_more(detail) {
        let more = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(SHOW_MORE),
                Some(target),
                Some(sel!(toastMore:)),
                mtm,
            )
        };
        more.setBordered(false);
        link_title(&more, SHOW_MORE);
        more.setAccessibilityIdentifier(Some(&NSString::from_str("toast.more")));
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
