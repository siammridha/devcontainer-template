use std::cell::{Cell, RefCell};

use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSBezierPath, NSCursor, NSEvent, NSLayoutConstraint, NSVerticalDirections,
    NSView,
};
use objc2_foundation::{NSNumber, NSPoint, NSRect, NSSize, NSString, NSUserDefaults, ns_string};

use lookout::split;

use super::style::{ACC, HOVER, LINE, hex, track_hover};

pub const HEIGHT: f64 = 7.0;
const HANDLE: NSSize = NSSize::new(36.0, 5.0);

pub struct Ivars {
    upper: Weak<NSView>,
    body: Weak<NSView>,
    constraint: RefCell<Option<Retained<NSLayoutConstraint>>>,
    share: Cell<f64>,
    hover: Cell<bool>,
    dragging: Cell<bool>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutSplitter"]
    #[ivars = Ivars]
    pub struct Splitter;

    impl Splitter {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let b = self.bounds();
            hex(LINE).setFill();
            NSBezierPath::fillRect(NSRect::new(
                NSPoint::new(0.0, 3.0),
                NSSize::new(b.size.width, 0.5),
            ));
            let ivars = self.ivars();
            let on = ivars.hover.get() || ivars.dragging.get();
            let color = if on { hex(ACC) } else { hex(HOVER) };
            color.setFill();
            let handle = NSRect::new(
                NSPoint::new(
                    (b.size.width - HANDLE.width) / 2.0,
                    (b.size.height - HANDLE.height) / 2.0,
                ),
                HANDLE,
            );
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(handle, 3.0, 3.0).fill();
        }

        #[unsafe(method(resetCursorRects))]
        fn reset_cursor_rects(&self) {
            self.addCursorRect_cursor(self.bounds(), &NSCursor::rowResizeCursorInDirections(NSVerticalDirections::All));
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {
            self.ivars().dragging.set(true);
            self.setNeedsDisplay(true);
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            let Some(body) = self.ivars().body.load() else {
                return;
            };
            let point = body.convertPoint_fromView(event.locationInWindow(), None);
            self.set_share(split::at(point.y, body.bounds().size.height));
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, _event: &NSEvent) {
            self.ivars().dragging.set(false);
            self.setNeedsDisplay(true);
            NSUserDefaults::standardUserDefaults()
                .setDouble_forKey(self.ivars().share.get(), ns_string!("changes split"));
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

        #[unsafe(method(isAccessibilityElement))]
        fn is_accessibility_element(&self) -> bool {
            true
        }

        #[unsafe(method_id(accessibilityRole))]
        fn accessibility_role(&self) -> Option<Retained<NSString>> {
            Some(NSString::from_str("AXSplitter"))
        }

        #[unsafe(method_id(accessibilityLabel))]
        fn accessibility_label(&self) -> Option<Retained<NSString>> {
            Some(NSString::from_str("Changes and history"))
        }

        #[unsafe(method_id(accessibilityValue))]
        fn accessibility_value(&self) -> Option<Retained<NSNumber>> {
            Some(NSNumber::new_i32(split::percent(self.ivars().share.get())))
        }
    }
);

impl Splitter {
    fn set_share(&self, share: f64) {
        let ivars = self.ivars();
        let (Some(upper), Some(body)) = (ivars.upper.load(), ivars.body.load()) else {
            return;
        };
        if let Some(old) = ivars.constraint.take() {
            old.setActive(false);
        }
        let constraint = upper
            .heightAnchor()
            .constraintEqualToAnchor_multiplier(&body.heightAnchor(), share);
        constraint.setActive(true);
        ivars.constraint.replace(Some(constraint));
        ivars.share.set(share);
    }
}

/// Sizes `upper`, already inside `body`, to the saved share of `body`; dragging changes and saves it.
pub fn new(mtm: MainThreadMarker, upper: &NSView, body: &NSView) -> Retained<Splitter> {
    let this = Splitter::alloc(mtm).set_ivars(Ivars {
        upper: Weak::new(upper),
        body: Weak::new(body),
        constraint: RefCell::new(None),
        share: Cell::new(split::DEFAULT),
        hover: Cell::new(false),
        dragging: Cell::new(false),
    });
    let view: Retained<Splitter> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
    view.setAccessibilityIdentifier(Some(ns_string!("changes.splitter")));
    track_hover(&view);
    let saved = NSUserDefaults::standardUserDefaults().doubleForKey(ns_string!("changes split"));
    view.set_share(split::clamp(saved));
    view
}
