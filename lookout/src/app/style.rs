use std::cell::{Cell, RefCell};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObjectProtocol, Sel};
use objc2::{
    AnyThread, ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class,
    msg_send, sel,
};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityGroupRole, NSAccessibilityRadioButtonRole,
    NSAccessibilityRadioGroupRole, NSAccessibilityStaticTextRole, NSAnimationContext,
    NSApplication, NSBezelStyle, NSBezierPath, NSButton, NSCellImagePosition, NSColor, NSControl,
    NSControlBorderShape, NSControlSize, NSEvent, NSFont, NSFontAttributeName, NSFontWeightBold,
    NSFontWeightSemibold, NSForegroundColorAttributeName, NSGlassEffectView,
    NSGlassEffectViewStyle, NSGradient, NSImage, NSImageScaling, NSImageSymbolConfiguration,
    NSImageView, NSLayoutAnchor, NSLayoutConstraintOrientation, NSLineBreakMode, NSLineCapStyle,
    NSLineJoinStyle, NSMenuItem, NSTableView, NSTextAlignment, NSTextField,
    NSTitlebarSeparatorStyle, NSTrackingArea, NSTrackingAreaOptions, NSView, NSWindow,
    NSWindowDidBecomeKeyNotification, NSWindowDidResignKeyNotification, NSWindowStyleMask,
    NSWindowTitleVisibility, NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSAttributedString, NSCopying, NSData, NSDictionary, NSIndexSet, NSNotification,
    NSNotificationCenter, NSNumber, NSPoint, NSRect, NSSize, NSString,
};
use objc2_quartz_core::CAMediaTimingFunction;

pub const WIN: u32 = 0x161618;
pub const TB: u32 = 0x1c1c1f;
pub const TERM: u32 = 0x0e0e10;
pub const INK: u32 = 0xf2f2f7;
pub const SOFT: u32 = 0xebebf5;
pub const DIM: Rgba = Rgba(SOFT, 0.62);
pub const ACC: u32 = 0x0a84ff;
pub const AMBER: u32 = 0xff9f0a;
pub const GREEN: u32 = 0x30d158;
pub const RED: u32 = 0xff453a;
pub const YELLOW: u32 = 0xffd60a;
pub const WHITE: u32 = 0xffffff;
pub const BADGE_DARK: u32 = 0x1d1d1f;
pub const BADGE_GREEN_INK: u32 = 0x06210f;
pub const GRAY: u32 = 0x787880;
pub const BADGE_GRAY: Rgba = Rgba(GRAY, 0.6);
pub const LINE: Rgba = Rgba(WHITE, 0.08);
pub const HOVER: Rgba = Rgba(WHITE, 0.08);
pub const SEL: Rgba = Rgba(WHITE, 0.14);
pub const CODE_BG: u32 = 0x111113;
pub const HATCH: u32 = 0x19191c;
pub const ADD_BG: Rgba = Rgba(GREEN, 0.12);
pub const DEL_BG: Rgba = Rgba(RED, 0.13);
pub const CHIP: Rgba = Rgba(ACC, 0.18);
pub const BUTTON_FILL: u32 = 0x3a3a3e;
pub const LINE_NO: u32 = 0x7a7a82;
pub const CODE_SEL: u32 = 0x264f78;
pub const SIDE: u32 = 0x121214;
pub const LANES: [u32; 6] = [0x0a7cff, 0xe8590c, 0x2b9a4a, 0xae3ec9, 0xd6336c, 0x1098ad];
// VS Code's dark theme gitDecoration colors.
pub const GIT_MODIFIED: u32 = 0xe2c08d;
pub const GIT_UNTRACKED: u32 = 0x73c991;
pub const GIT_ADDED: u32 = 0x81b88b;
pub const GIT_DELETED: u32 = 0xc74e39;
pub const GIT_CONFLICT: u32 = 0xe4676b;
pub const GIT_IGNORED: u32 = 0x8c8c8c;
// VS Code's dark theme foreground and icon.foreground.
pub const VS_FOREGROUND: u32 = 0xcccccc;

#[derive(Clone, Copy, PartialEq)]
pub struct Rgba(pub u32, pub f64);

impl From<u32> for Rgba {
    fn from(rgb: u32) -> Self {
        Rgba(rgb, 1.0)
    }
}

pub fn hex(color: impl Into<Rgba>) -> Retained<NSColor> {
    let Rgba(rgb, alpha) = color.into();
    let part = |shift: u32| f64::from((rgb >> shift) & 0xff) / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(part(16), part(8), part(0), alpha)
}

// A drawRect: view gets its own backing store and a display list that macOS 26 replays through Metal.
pub fn rounded(view: &NSView, fill: Option<&NSColor>, border: Option<&NSColor>, radius: f64) {
    let Some(layer) = view.layer() else { return };
    layer.setBackgroundColor(fill.map(|c| c.CGColor()).as_deref());
    layer.setBorderColor(border.map(|c| c.CGColor()).as_deref());
    layer.setBorderWidth(if border.is_some() { 1.0 } else { 0.0 });
    layer.setCornerRadius(radius);
}

fn inside(view: &NSView, event: &NSEvent) -> bool {
    let p = view.convertPoint_fromView(event.locationInWindow(), None);
    let b = view.bounds();
    p.x >= 0.0 && p.x < b.size.width && p.y >= 0.0 && p.y < b.size.height
}

fn in_frame(view: &NSView, point: NSPoint) -> bool {
    let f = view.frame();
    point.x >= f.origin.x
        && point.x < f.origin.x + f.size.width
        && point.y >= f.origin.y
        && point.y < f.origin.y + f.size.height
}

fn redraw(view: &NSView) {
    view.setNeedsDisplay(true);
}

/// An accessibility press on a table cell runs the table's action as a click on its row would.
pub fn press_row(cell: &NSView, mtm: MainThreadMarker) {
    let mut view = unsafe { cell.superview() };
    while let Some(v) = view {
        if let Ok(table) = v.clone().downcast::<NSTableView>() {
            let row = table.rowForView(cell);
            let Some(action) = table.action().filter(|_| row >= 0) else {
                return;
            };
            let rows = NSIndexSet::indexSetWithIndex(row as usize);
            table.selectRowIndexes_byExtendingSelection(&rows, false);
            let target = table.target();
            unsafe {
                NSApplication::sharedApplication(mtm).sendAction_to_from(
                    action,
                    target.as_deref(),
                    Some(&table),
                )
            };
            unsafe { table.deselectAll(None) };
            return;
        }
        view = unsafe { v.superview() };
    }
}

/// The row a click or an accessibility press (see `press_row`) acted on.
pub fn pressed_row(table: &NSTableView) -> isize {
    match table.clickedRow() {
        -1 => table.selectedRow(),
        row => row,
    }
}

pub fn track_hover(view: &NSView) {
    let area = unsafe {
        NSTrackingArea::initWithRect_options_owner_userInfo(
            NSTrackingArea::alloc(),
            NSRect::ZERO,
            NSTrackingAreaOptions::MouseEnteredAndExited
                | NSTrackingAreaOptions::ActiveInActiveApp
                | NSTrackingAreaOptions::InVisibleRect,
            Some(view),
            None,
        )
    };
    view.addTrackingArea(&area);
}

pub struct PanelIvars {
    fill: RefCell<Option<Retained<NSColor>>>,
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

        #[unsafe(method(wantsUpdateLayer))]
        fn wants_update_layer(&self) -> bool {
            true
        }

        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            let ivars = self.ivars();
            rounded(self, ivars.fill.borrow().as_deref(), None, ivars.radius);
        }
    }
);

pub fn panel(
    mtm: MainThreadMarker,
    fill: Option<Retained<NSColor>>,
    radius: f64,
) -> Retained<Panel> {
    let this = Panel::alloc(mtm).set_ivars(PanelIvars {
        fill: RefCell::new(fill),
        radius,
    });
    unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] }
}

impl Panel {
    pub fn set_fill(&self, color: impl Into<Rgba>) {
        self.set_fill_color(hex(color));
    }

    pub fn set_fill_color(&self, color: Retained<NSColor>) {
        self.ivars().fill.replace(Some(color));
        self.setNeedsDisplay(true);
    }
}

pub struct Badge {
    pub pill: Retained<Panel>,
    label: Retained<NSTextField>,
}

impl Badge {
    pub fn new(
        mtm: MainThreadMarker,
        font: Retained<NSFont>,
        color: impl Into<Rgba>,
        fill: impl Into<Rgba>,
        pad: f64,
    ) -> Self {
        let pill = panel(mtm, Some(hex(fill)), 8.0);
        let label = text(mtm, "", font, color);
        label.setAlignment(NSTextAlignment::Center);
        add(&pill, &label);
        height_of(&pill, 16.0);
        pill.widthAnchor()
            .constraintGreaterThanOrEqualToConstant(16.0)
            .setActive(true);
        eq(&label.centerYAnchor(), &pill.centerYAnchor(), 0.0);
        // A label already insets its text by about 2 pt on each side.
        eq(&label.leadingAnchor(), &pill.leadingAnchor(), pad - 2.0);
        eq(&pill.trailingAnchor(), &label.trailingAnchor(), pad - 2.0);
        pill.setHidden(true);
        Self { pill, label }
    }

    pub fn set(&self, count: Option<usize>) {
        self.set_text(count.map(|n| n.to_string()).as_deref());
    }

    pub fn set_text(&self, text: Option<&str>) {
        if let Some(text) = text {
            self.label.setStringValue(&NSString::from_str(text));
        }
        self.pill.setHidden(text.is_none());
    }

    pub fn set_colors(&self, color: impl Into<Rgba>, fill: Retained<NSColor>) {
        self.label.setTextColor(Some(&hex(color)));
        self.pill.set_fill_color(fill);
    }
}

pub fn dot(mtm: MainThreadMarker, color: impl Into<Rgba>, diameter: f64) -> Retained<Panel> {
    let view = panel(mtm, Some(hex(color)), diameter / 2.0);
    size(&view, diameter, diameter);
    view
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Icon(&'static str),
    Chip,
    Sync(&'static str),
}

pub struct ButtonIvars {
    kind: Kind,
    hover: Cell<bool>,
    hot: Cell<bool>,
    icon: Option<Retained<NSImageView>>,
    label: Option<Retained<NSTextField>>,
}

define_class!(
    #[unsafe(super(NSControl, NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutFlatButton"]
    #[ivars = ButtonIvars]
    pub struct FlatButton;

    impl FlatButton {
        #[unsafe(method(wantsUpdateLayer))]
        fn wants_update_layer(&self) -> bool {
            true
        }

        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            let ivars = self.ivars();
            let hover = ivars.hover.get() && self.isEnabled();
            match ivars.kind {
                Kind::Icon(_) if hover => rounded(self, Some(&hex(Rgba(WHITE, 0.1))), None, 6.0),
                Kind::Chip => rounded(self, Some(&hex(CHIP)), None, 4.0),
                Kind::Sync(_) if hover => {
                    rounded(self, Some(&hex(BUTTON_FILL)), Some(&hex(LINE)), 5.0);
                }
                Kind::Icon(_) | Kind::Sync(_) => rounded(self, None, None, 0.0),
            }
        }

        #[unsafe(method(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> *mut NSView {
            if in_frame(self, point) {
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
            if inside(self, event) {
                self.press();
            }
        }

        #[unsafe(method(lookoutPress))]
        fn lookout_press(&self) {
            self.press();
        }

        #[unsafe(method(isAccessibilityElement))]
        fn is_accessibility_element(&self) -> bool {
            true
        }

        #[unsafe(method_id(accessibilityRole))]
        fn accessibility_role(&self) -> Option<Retained<NSString>> {
            Some(NSString::from_str("AXButton"))
        }

        #[unsafe(method_id(accessibilityLabel))]
        fn accessibility_label(&self) -> Option<Retained<NSString>> {
            ax_label(self)
        }

        #[unsafe(method_id(accessibilityValue))]
        fn accessibility_value(&self) -> Option<Retained<NSString>> {
            self.ivars().label.as_ref().map(|l| l.stringValue())
        }

        #[unsafe(method(isAccessibilityEnabled))]
        fn is_accessibility_enabled(&self) -> bool {
            self.isEnabled()
        }

        // A press that opens a menu would block the caller until the menu closes.
        #[unsafe(method(accessibilityPerformPress))]
        fn accessibility_perform_press(&self) -> bool {
            let _: () = unsafe {
                msg_send![self, performSelector: sel!(lookoutPress), withObject: None::<&AnyObject>, afterDelay: 0.0f64]
            };
            true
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
    pub fn new(
        mtm: MainThreadMarker,
        kind: Kind,
        title: &str,
        action: Sel,
        tag: usize,
        target: Option<&AnyObject>,
    ) -> Retained<Self> {
        let image = match kind {
            Kind::Icon(symbol) => Some(symbol_view(mtm, symbol, DIM, 16.0, 26.0)),
            Kind::Chip => None,
            Kind::Sync(symbol) => Some(symbol_view(mtm, symbol, DIM, 12.0, 14.0)),
        };
        let sync_label = match kind {
            Kind::Sync(_) if !title.is_empty() => Some(text(
                mtm,
                title,
                NSFont::monospacedSystemFontOfSize_weight(12.0, unsafe { NSFontWeightSemibold }),
                DIM,
            )),
            _ => None,
        };
        let this = Self::alloc(mtm).set_ivars(ButtonIvars {
            kind,
            hover: Cell::new(false),
            hot: Cell::new(false),
            icon: image.clone(),
            label: sync_label.clone(),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        unsafe {
            this.setTarget(target);
            this.setAction(Some(action));
        }
        this.setTag(tag as isize);
        track_hover(&this);

        if let Kind::Icon(_) = kind {
            this.setToolTip(Some(&NSString::from_str(title)));
            size(&this, 26.0, 26.0);
            if let Some(image) = &image {
                add(&this, image);
                eq(&image.centerXAnchor(), &this.centerXAnchor(), 0.0);
                eq(&image.centerYAnchor(), &this.centerYAnchor(), 0.0);
            }
            return this;
        }
        if let (Kind::Sync(_), Some(image)) = (kind, &image) {
            height_of(&this, 22.0);
            add(&this, image);
            eq(&image.leadingAnchor(), &this.leadingAnchor(), 4.0);
            eq(&image.centerYAnchor(), &this.centerYAnchor(), 0.0);
            match &sync_label {
                Some(label) => {
                    add(&this, label);
                    // A label already insets its text by about 2 pt on each side.
                    eq(&label.leadingAnchor(), &image.trailingAnchor(), 0.0);
                    eq(&label.centerYAnchor(), &this.centerYAnchor(), 0.0);
                    eq(&this.trailingAnchor(), &label.trailingAnchor(), 2.0);
                }
                None => eq(&this.trailingAnchor(), &image.trailingAnchor(), 4.0),
            }
            return this;
        }
        let label = text(
            mtm,
            title,
            NSFont::monospacedSystemFontOfSize_weight(12.0, 0.0),
            ACC,
        );
        add(&this, &label);
        // A label already insets its text by about 2 pt on each side.
        eq(&label.leadingAnchor(), &this.leadingAnchor(), 4.0);
        eq(&this.trailingAnchor(), &label.trailingAnchor(), 4.0);
        eq(&label.topAnchor(), &this.topAnchor(), 2.0);
        eq(&this.bottomAnchor(), &label.bottomAnchor(), 2.0);
        this
    }

    fn press(&self) {
        if self.isEnabled() {
            // The action can rebuild the view and free this button before it returns.
            let _keep = self.retain();
            let target = self.target();
            unsafe { self.sendAction_to(self.action(), target.as_deref()) };
        }
    }

    fn set_hover(&self, hover: bool) {
        let ivars = self.ivars();
        ivars.hover.set(hover);
        let lit = hover && self.isEnabled();
        match (ivars.kind, &ivars.icon) {
            (Kind::Icon(_), Some(icon)) => {
                icon.setContentTintColor(Some(&hex(if lit { INK.into() } else { DIM })));
            }
            (Kind::Sync(_), Some(icon)) => {
                let color = hex(match (ivars.hot.get(), lit) {
                    (true, _) => ACC.into(),
                    (false, true) => INK.into(),
                    (false, false) => DIM,
                });
                icon.setContentTintColor(Some(&color));
                if let Some(label) = &ivars.label {
                    label.setTextColor(Some(&color));
                }
            }
            _ => {}
        }
        redraw(self);
    }

    /// Sets a sync button's count; it shows in acc when above 0.
    pub fn set_count(&self, count: u32, tip: &str) {
        let ivars = self.ivars();
        if let Some(label) = &ivars.label {
            label.setStringValue(&NSString::from_str(&count.to_string()));
        }
        ivars.hot.set(count > 0);
        self.setToolTip(Some(&NSString::from_str(tip)));
        self.set_hover(ivars.hover.get());
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.setEnabled(enabled);
        let dimmed = if let Kind::Icon(_) = self.ivars().kind {
            0.35
        } else {
            0.4
        };
        self.setAlphaValue(if enabled { 1.0 } else { dimmed });
        self.set_hover(self.ivars().hover.get());
    }
}

pub struct RowIvars {
    hover: Cell<bool>,
    hover_alpha: f64,
    radius: f64,
    menu: Option<Sel>,
}

define_class!(
    #[unsafe(super(NSControl, NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutRow"]
    #[ivars = RowIvars]
    pub struct RowControl;

    impl RowControl {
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
            let ivars = self.ivars();
            let fill = ivars.hover.get().then(|| hex(Rgba(WHITE, ivars.hover_alpha)));
            rounded(self, fill.as_deref(), None, ivars.radius);
        }

        #[unsafe(method(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> *mut NSView {
            let hit: *mut NSView = unsafe { msg_send![super(self), hitTest: point] };
            if let Some(view) = unsafe { hit.as_ref() }
                && (view.isKindOfClass(FlatButton::class())
                    || view.isKindOfClass(GlassButton::class()))
            {
                return hit;
            }
            if in_frame(self, point) {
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

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {}

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            if !inside(self, event) {
                return;
            }
            if event.clickCount() == 1 {
                self.send(self.action());
            }
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, _event: &NSEvent) {
            self.send(self.ivars().menu);
        }

        #[unsafe(method(lookoutPress))]
        fn lookout_press(&self) {
            self.send(self.action());
        }

        #[unsafe(method_id(accessibilityChildren))]
        fn accessibility_children(&self) -> Option<Retained<NSArray<NSView>>> {
            let buttons: Vec<_> = self
                .subviews()
                .iter()
                .filter(|v| {
                    (v.isKindOfClass(FlatButton::class()) || v.isKindOfClass(NSTextField::class()))
                        && !v.isHidden()
                })
                .collect();
            Some(NSArray::from_retained_slice(&buttons))
        }

        #[unsafe(method(isAccessibilityElement))]
        fn is_accessibility_element(&self) -> bool {
            true
        }

        #[unsafe(method_id(accessibilityRole))]
        fn accessibility_role(&self) -> Option<Retained<NSString>> {
            Some(NSString::from_str("AXButton"))
        }

        #[unsafe(method_id(accessibilityLabel))]
        fn accessibility_label(&self) -> Option<Retained<NSString>> {
            let own: Option<Retained<NSString>> =
                unsafe { msg_send![super(self), accessibilityLabel] };
            own.or_else(|| ax_label(self))
        }

        #[unsafe(method_id(accessibilityValue))]
        fn accessibility_value(&self) -> Option<Retained<NSString>> {
            if self.ivars().hover.get() {
                Some(NSString::from_str("hover"))
            } else {
                ax_badge(self)
            }
        }

        // A press that opens a menu would block the caller until the menu closes.
        #[unsafe(method(accessibilityPerformPress))]
        fn accessibility_perform_press(&self) -> bool {
            let _: () = unsafe {
                msg_send![self, performSelector: sel!(lookoutPress), withObject: None::<&AnyObject>, afterDelay: 0.0f64]
            };
            true
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            self.ivars().hover.set(true);
            redraw(self);
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.ivars().hover.set(false);
            redraw(self);
        }
    }
);

impl RowControl {
    pub fn new(
        mtm: MainThreadMarker,
        hover_alpha: f64,
        radius: f64,
        click: Option<Sel>,
        menu: Option<Sel>,
        tag: usize,
        target: Option<&AnyObject>,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(RowIvars {
            hover: Cell::new(false),
            hover_alpha,
            radius,
            menu,
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        unsafe {
            this.setTarget(target);
            this.setAction(click);
        }
        this.setTag(tag as isize);
        track_hover(&this);
        this
    }

    fn send(&self, action: Option<Sel>) {
        if action.is_some() {
            let _keep = self.retain();
            let target = self.target();
            unsafe { self.sendAction_to(action, target.as_deref()) };
        }
    }
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutAppIcon"]
    pub struct AppIcon;

    impl AppIcon {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            draw_app_icon(self.bounds().size.width);
        }
    }
);

fn draw_app_icon(side: f64) {
    let k = side / 64.0;
    let p = |x: f64, y: f64| NSPoint::new(x * k, y * k);
    let square = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
        NSRect::new(p(2.0, 2.0), NSSize::new(60.0 * k, 60.0 * k)),
        14.0 * k,
        14.0 * k,
    );
    if let Some(gradient) = NSGradient::initWithStartingColor_endingColor(
        NSGradient::alloc(),
        &hex(0x3b1d3a),
        &hex(0xc2546a),
    ) {
        gradient.drawInBezierPath_angle(&square, 90.0);
    }
    let path = NSBezierPath::bezierPath();
    for x in [21.0, 43.0] {
        path.appendBezierPathWithOvalInRect(NSRect::new(
            p(x - 9.0, 29.0),
            NSSize::new(18.0 * k, 18.0 * k),
        ));
    }
    for line in [
        &[(30.0, 38.0), (34.0, 38.0)][..],
        &[(14.0, 30.0), (19.0, 17.0), (26.0, 17.0), (27.0, 28.0)],
        &[(50.0, 30.0), (45.0, 17.0), (38.0, 17.0), (37.0, 28.0)],
    ] {
        path.moveToPoint(p(line[0].0, line[0].1));
        for &(x, y) in &line[1..] {
            path.lineToPoint(p(x, y));
        }
    }
    path.setLineWidth(4.0 * k);
    path.setLineCapStyle(NSLineCapStyle::Round);
    path.setLineJoinStyle(NSLineJoinStyle::Round);
    hex(0xffd9a0).setStroke();
    path.stroke();
}

pub fn app_icon(mtm: MainThreadMarker, side: f64) -> Retained<AppIcon> {
    let this: Retained<AppIcon> = unsafe { msg_send![AppIcon::alloc(mtm), init] };
    this.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(side, side)));
    this
}

// AppKit keeps two bitmaps of this size; 256 pt still covers the Dock's largest tile (128 pt) at 2x.
pub fn dock_image() -> Retained<NSImage> {
    let draw = RcBlock::new(|to: NSRect| {
        draw_app_icon(to.size.width);
        Bool::YES
    });
    NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(256.0, 256.0), true, &draw)
}

pub fn dot_image(mtm: MainThreadMarker, color: u32, diameter: f64) -> Option<Retained<NSImage>> {
    let view = dot(mtm, color, diameter);
    view.setFrame(NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(diameter, diameter),
    ));
    let rect = view.bounds();
    let bitmap = view.bitmapImageRepForCachingDisplayInRect(rect)?;
    view.cacheDisplayInRect_toBitmapImageRep(rect, &bitmap);
    let image = NSImage::initWithSize(NSImage::alloc(), rect.size);
    image.addRepresentation(&bitmap);
    Some(image)
}

pub fn show_menu_image(item: &NSMenuItem) {
    // macOS 27 hides menu item images unless asked; NSMenuItemImageVisibilityVisible is 1.
    if item.respondsToSelector(sel!(setPreferredImageVisibility:)) {
        let _: () = unsafe { msg_send![item, setPreferredImageVisibility: 1isize] };
    }
}

pub fn place_window(window: &NSWindow, top_left: Option<NSPoint>) -> NSPoint {
    match top_left {
        Some(p) => window.setFrameTopLeftPoint(p),
        None => window.center(),
    }
    let on_screen = window.screen().is_some_and(|screen| {
        let (w, s) = (window.frame(), screen.visibleFrame());
        w.origin.x >= s.origin.x
            && w.origin.x + w.size.width <= s.origin.x + s.size.width
            && w.origin.y >= s.origin.y
            && w.origin.y + w.size.height <= s.origin.y + s.size.height
    });
    if !on_screen {
        window.center();
    }
    let frame = window.frame();
    NSPoint::new(frame.origin.x, frame.origin.y + frame.size.height)
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutTitleBar"]
    pub struct TitleBar;

    impl TitleBar {
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, _point: NSPoint) -> *mut NSView {
            std::ptr::null_mut()
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            fade(self, 1.0);
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            fade(self, 0.0);
        }
    }
);

fn fade(view: &NSView, alpha: f64) {
    if NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion() {
        view.setAlphaValue(alpha);
        return;
    }
    animate(0.18, [0.2, 0.8, 0.2, 1.0], || {
        animator(view).setAlphaValue(alpha)
    });
}

/// A window whose title bar stays clear, showing only the window buttons, until the mouse is over it.
pub struct Quiet {
    pub body: Retained<Panel>,
    pub bar: Retained<TitleBar>,
    pub top: f64,
}

pub fn quiet_window(mtm: MainThreadMarker, window: &NSWindow, color: u32, title: &str) -> Quiet {
    window.setStyleMask(window.styleMask() | NSWindowStyleMask::FullSizeContentView);
    window.setTitlebarAppearsTransparent(true);
    window.setTitlebarSeparatorStyle(NSTitlebarSeparatorStyle::None);
    window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
    window.setTitle(&NSString::from_str(title));
    window.setBackgroundColor(Some(&hex(color)));
    let body = panel(mtm, Some(hex(color)), 0.0);
    window.setContentView(Some(&body));
    let top = body.bounds().size.height - window.contentLayoutRect().size.height;

    let bar: Retained<TitleBar> =
        unsafe { msg_send![TitleBar::alloc(mtm), initWithFrame: NSRect::ZERO] };
    add(&body, &bar);
    eq(&bar.topAnchor(), &body.topAnchor(), 0.0);
    fill_width(&bar, &body);
    height_of(&bar, top);
    bar.setAlphaValue(0.0);
    let shade = panel(mtm, Some(hex(TB)), 0.0);
    add(&bar, &shade);
    fill(&shade, &bar);
    let line = panel(mtm, Some(hex(LINE)), 0.0);
    add(&bar, &line);
    fill_width(&line, &bar);
    eq(&line.bottomAnchor(), &bar.bottomAnchor(), 0.0);
    height_of(&line, 0.5);
    let label = text(
        mtm,
        title,
        NSFont::systemFontOfSize_weight(13.0, unsafe { NSFontWeightSemibold }),
        INK,
    );
    shrinks(&label);
    add(&bar, &label);
    eq(&label.centerXAnchor(), &bar.centerXAnchor(), 0.0);
    eq(&label.centerYAnchor(), &bar.centerYAnchor(), 0.0);
    // Equal room on both sides, so a long title is cut off instead of pushed off center by the window buttons.
    label
        .leadingAnchor()
        .constraintGreaterThanOrEqualToAnchor_constant(&bar.leadingAnchor(), 80.0)
        .setActive(true);
    at_most(&label.trailingAnchor(), &bar.trailingAnchor(), -80.0);
    track_hover(&bar);
    Quiet { body, bar, top }
}

pub fn add(parent: &NSView, child: &NSView) {
    child.setTranslatesAutoresizingMaskIntoConstraints(false);
    parent.addSubview(child);
}

pub fn eq(a: &NSLayoutAnchor, b: &NSLayoutAnchor, constant: f64) {
    a.constraintEqualToAnchor_constant(b, constant)
        .setActive(true);
}

pub fn at_most(a: &NSLayoutAnchor, b: &NSLayoutAnchor, constant: f64) {
    a.constraintLessThanOrEqualToAnchor_constant(b, constant)
        .setActive(true);
}

pub fn size(view: &NSView, width: f64, height: f64) {
    view.widthAnchor()
        .constraintEqualToConstant(width)
        .setActive(true);
    height_of(view, height);
}

pub fn height_of(view: &NSView, height: f64) {
    view.heightAnchor()
        .constraintEqualToConstant(height)
        .setActive(true);
}

pub fn fill_width(view: &NSView, parent: &NSView) {
    eq(&view.leadingAnchor(), &parent.leadingAnchor(), 0.0);
    eq(&view.trailingAnchor(), &parent.trailingAnchor(), 0.0);
}

pub fn fill(view: &NSView, parent: &NSView) {
    fill_width(view, parent);
    eq(&view.topAnchor(), &parent.topAnchor(), 0.0);
    eq(&view.bottomAnchor(), &parent.bottomAnchor(), 0.0);
}

pub fn line(mtm: MainThreadMarker) -> Retained<Panel> {
    let view = panel(mtm, Some(hex(LINE)), 0.0);
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    view
}

pub fn text(
    mtm: MainThreadMarker,
    value: &str,
    font: Retained<NSFont>,
    color: impl Into<Rgba>,
) -> Retained<NSTextField> {
    let label = NSTextField::labelWithString(&NSString::from_str(value), mtm);
    label.setFont(Some(&font));
    label.setTextColor(Some(&hex(color)));
    label
}

pub fn shrinks(label: &NSTextField) {
    label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    label.setContentCompressionResistancePriority_forOrientation(
        250.0,
        NSLayoutConstraintOrientation::Horizontal,
    );
}

/// A view's tooltip, else the text of its first label, so tests and VoiceOver can name it.
fn ax_label(view: &NSView) -> Option<Retained<NSString>> {
    view.toolTip().or_else(|| {
        view.subviews()
            .iter()
            .find_map(|v| v.downcast_ref::<NSTextField>().map(|t| t.stringValue()))
    })
}

/// The text of a shown badge in the view, such as the Ports item's "1/1".
fn ax_badge(view: &NSView) -> Option<Retained<NSString>> {
    view.subviews()
        .iter()
        .filter(|v| v.isKindOfClass(Panel::class()) && !v.isHidden())
        .find_map(|v| {
            v.subviews()
                .iter()
                .find_map(|t| t.downcast_ref::<NSTextField>().map(|t| t.stringValue()))
        })
}

// Scaling a symbol into a box draws it smaller than its point size, so it is drawn at size and centered.
pub fn symbol_view(
    mtm: MainThreadMarker,
    symbol: &str,
    color: impl Into<Rgba>,
    point: f64,
    side: f64,
) -> Retained<NSImageView> {
    let image = NSImageView::imageViewWithImage(&sized_icon(symbol, symbol, point), mtm);
    image.setImageScaling(NSImageScaling::ScaleNone);
    image.setContentTintColor(Some(&hex(color)));
    size(&image, side, side);
    image
}

fn sized_icon(symbol: &str, description: &str, point: f64) -> Retained<NSImage> {
    let image = icon(symbol, description);
    let config = NSImageSymbolConfiguration::configurationWithPointSize_weight(point, 0.0);
    image.imageWithSymbolConfiguration(&config).unwrap_or(image)
}

pub fn icon(symbol: &str, description: &str) -> Retained<NSImage> {
    NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(symbol),
        Some(&NSString::from_str(description)),
    )
    .unwrap_or_default()
}

pub fn task_symbol(name: &str) -> &str {
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(name),
        None,
    );
    if image.is_some() { name } else { "terminal" }
}

#[derive(Clone, Copy)]
pub enum Icon<'a> {
    Symbol(&'a str),
    Claude,
    /// The windows Arrange will place: the project, then file windows above terminals.
    Arrange {
        files: usize,
        terminals: usize,
    },
}

// claude.svg is the Claude mark from Bootstrap Icons (MIT), filled with the Claude color.
fn claude_logo() -> Retained<NSImage> {
    let data = NSData::with_bytes(include_bytes!("claude.svg"));
    NSImage::initWithData(NSImage::alloc(), &data).expect("claude.svg is a valid SVG")
}

// Glass bezels ignore contentTintColor, so a color goes into the symbol itself; without one it is a template.
fn icon_source(source: Icon, color: Option<u32>) -> Retained<NSImage> {
    let Icon::Symbol(name) = source else {
        let logo = claude_logo();
        logo.setTemplate(color.is_none());
        return logo;
    };
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(name),
        None,
    )
    .unwrap_or_else(|| icon("questionmark.square.dashed", name));
    let mut config = NSImageSymbolConfiguration::configurationWithPointSize_weight(
        NSFont::systemFontSize(),
        unsafe { NSFontWeightBold },
    );
    // A palette set on its own drops the bold weight, so the two are merged.
    if let Some(color) = color {
        let palette =
            NSImageSymbolConfiguration::configurationWithPaletteColors(&NSArray::from_slice(&[
                &*hex(color),
            ]));
        config = config.configurationByApplyingConfiguration(&palette);
    }
    let image = image.imageWithSymbolConfiguration(&config).unwrap_or(image);
    image.setTemplate(color.is_none());
    image
}

pub fn icon_image(icon: Icon, color: Option<u32>, side: f64) -> Retained<NSImage> {
    let name = match icon {
        Icon::Symbol(name) => name,
        Icon::Claude => "Claude logo",
        Icon::Arrange { files, terminals } => return arrange_icon(files, terminals, color, side),
    };
    fit_icon(icon_source(icon, color), side, name)
}

// No public SF Symbol has these layouts, so they are drawn to match the Mac's window tiling symbols, measured in that symbol's 83.5 x 65.5 units.
fn arrange_icon(
    files: usize,
    terminals: usize,
    color: Option<u32>,
    width: f64,
) -> Retained<NSImage> {
    const INSET: f64 = 11.0;
    const GAP: f64 = 4.5;
    const HALF: f64 = 28.5;
    const TALL: f64 = 43.5;
    let u = width / 83.5;
    let base = color.unwrap_or(0);
    let draw = RcBlock::new(move |_: NSRect| {
        let rect = |x: f64, y: f64, w: f64, h: f64| {
            NSRect::new(NSPoint::new(x * u, y * u), NSSize::new(w * u, h * u))
        };
        let tile = |x: f64, y: f64, w: f64, h: f64, alpha: f64| {
            hex(Rgba(base, alpha)).setFill();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                rect(x, y, w, h),
                2.5 * u,
                2.5 * u,
            )
            .fill();
        };
        hex(Rgba(base, 0.5)).setStroke();
        let frame = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
            rect(3.0, 3.0, 77.5, 59.5),
            8.0 * u,
            8.0 * u,
        );
        frame.setLineWidth(6.0 * u);
        frame.stroke();
        tile(INSET, INSET, HALF, TALL, 1.0);
        let row = |n: usize, y: f64, h: f64| {
            let each = (HALF - GAP * (n - 1) as f64) / n as f64;
            for i in 0..n {
                tile(
                    INSET + HALF + GAP + i as f64 * (each + GAP),
                    y,
                    each,
                    h,
                    0.25,
                );
            }
        };
        if files > 0 && terminals > 0 {
            let h = (TALL - GAP) / 2.0;
            row(files, INSET, h);
            row(terminals, INSET + h + GAP, h);
        } else {
            row(files.max(terminals).max(1), INSET, TALL);
        }
        Bool::YES
    });
    let size = NSSize::new(width.round(), (65.5 * u).round());
    let image = NSImage::imageWithSize_flipped_drawingHandler(size, true, &draw);
    image.setTemplate(color.is_none());
    image.setAccessibilityDescription(Some(&NSString::from_str("Arrange windows")));
    image
}

// AppKit draws a symbol at its own point size and ignores setSize, so the symbol is redrawn into a plain image whose shorter side is `side`.
fn fit_icon(image: Retained<NSImage>, side: f64, name: &str) -> Retained<NSImage> {
    let template = image.isTemplate();
    let native = image.size();
    let point = NSFont::systemFontSize() * side / native.width.min(native.height);
    let config = image
        .symbolConfiguration()
        .configurationByApplyingConfiguration(
            &NSImageSymbolConfiguration::configurationWithPointSize_weight(point, unsafe {
                NSFontWeightBold
            }),
        );
    let image = image.imageWithSymbolConfiguration(&config).unwrap_or(image);
    let own = image.size();
    let scale = side / own.width.min(own.height);
    let size = NSSize::new((own.width * scale).round(), (own.height * scale).round());
    let draw = RcBlock::new(move |to: NSRect| {
        let fit = (to.size.width / own.width).min(to.size.height / own.height);
        let (w, h) = (own.width * fit, own.height * fit);
        image.drawInRect(NSRect::new(
            NSPoint::new((to.size.width - w) / 2.0, (to.size.height - h) / 2.0),
            NSSize::new(w, h),
        ));
        Bool::YES
    });
    let fitted = NSImage::imageWithSize_flipped_drawingHandler(size, false, &draw);
    fitted.setTemplate(template);
    fitted.setAccessibilityDescription(Some(&NSString::from_str(name)));
    fitted
}

pub fn glass(mtm: MainThreadMarker, radius: f64) -> (Retained<NSGlassEffectView>, Retained<Panel>) {
    let view = NSGlassEffectView::initWithFrame(NSGlassEffectView::alloc(mtm), NSRect::ZERO);
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    view.setStyle(NSGlassEffectViewStyle::Clear);
    view.setCornerRadius(radius);
    let content = panel(mtm, None, 0.0);
    content.setTranslatesAutoresizingMaskIntoConstraints(false);
    view.setContentView(Some(&content));
    fill(&content, &view);
    (view, content)
}

fn animator(view: &NSView) -> Retained<NSView> {
    unsafe { msg_send![view, animator] }
}

fn animate(duration: f64, curve: [f32; 4], changes: impl FnOnce()) {
    NSAnimationContext::beginGrouping();
    let context = NSAnimationContext::currentContext();
    context.setDuration(duration);
    context.setTimingFunction(Some(&CAMediaTimingFunction::functionWithControlPoints(
        curve[0], curve[1], curve[2], curve[3],
    )));
    changes();
    NSAnimationContext::endGrouping();
}

pub fn slide(view: &NSView, to: NSRect) {
    if NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion() {
        view.setFrame(to);
        return;
    }
    animate(0.38, [0.34, 1.3, 0.64, 1.0], || animator(view).setFrame(to));
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonStyle {
    Plain,
    Primary,
}

pub struct GlassButtonSpec<'a> {
    pub title: Option<&'a str>,
    pub icon: Option<(Icon<'a>, Option<u32>, f64)>,
    pub style: ButtonStyle,
    pub id: &'a str,
    pub label: &'a str,
}

pub struct GlassButtonIvars {
    active: Option<Retained<NSImage>>,
    inactive: Option<Retained<NSImage>>,
    title: String,
    white: bool,
}

define_class!(
    #[unsafe(super(NSButton, NSControl, NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutGlassButton"]
    #[ivars = GlassButtonIvars]
    pub struct GlassButton;

    impl GlassButton {
        #[unsafe(method(viewWillMoveToWindow:))]
        fn view_will_move_to_window(&self, window: Option<&NSWindow>) {
            unsafe {
                NSNotificationCenter::defaultCenter().removeObserver(self);
                let _: () = msg_send![super(self), viewWillMoveToWindow: window];
            }
        }

        #[unsafe(method(viewDidMoveToWindow))]
        fn view_did_move_to_window(&self) {
            unsafe {
                let _: () = msg_send![super(self), viewDidMoveToWindow];
            }
            let ivars = self.ivars();
            let Some(window) = self.window().filter(|_| ivars.inactive.is_some() || ivars.white)
            else {
                return;
            };
            let center = NSNotificationCenter::defaultCenter();
            for name in unsafe { [NSWindowDidBecomeKeyNotification, NSWindowDidResignKeyNotification] } {
                unsafe {
                    center.addObserver_selector_name_object(
                        self,
                        sel!(keyChanged:),
                        Some(name),
                        Some(&window),
                    );
                }
            }
            self.show_active(window.isKeyWindow());
        }

        #[unsafe(method(keyChanged:))]
        fn key_changed(&self, _note: &NSNotification) {
            if let Some(window) = self.window() {
                self.show_active(window.isKeyWindow());
            }
        }
    }
);

impl GlassButton {
    // Colored glass and colored symbols turn gray in an inactive window, like the system's own.
    fn show_active(&self, active: bool) {
        let ivars = self.ivars();
        if let (Some(color), Some(gray)) = (&ivars.active, &ivars.inactive) {
            self.setImage(Some(if active { color } else { gray }));
        }
        if ivars.white {
            white_title(self, &ivars.title, active);
        }
    }
}

fn white_title(button: &NSButton, title: &str, white: bool) {
    let Some(font) = button.font().filter(|_| white) else {
        button.setTitle(&NSString::from_str(title));
        return;
    };
    let color = hex(WHITE);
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
}

fn glass_button(
    mtm: MainThreadMarker,
    spec: GlassButtonSpec,
    action: Sel,
    tag: isize,
    target: Option<&AnyObject>,
) -> Retained<GlassButton> {
    let primary = spec.style == ButtonStyle::Primary;
    let active = spec.icon.map(|(icon, color, side)| {
        let color = if primary { Some(WHITE) } else { color };
        icon_image(icon, color, side)
    });
    let inactive = active
        .as_ref()
        .filter(|image| !image.isTemplate())
        .map(|image| {
            let gray = image.copy();
            gray.setTemplate(true);
            gray
        });
    let title = match spec.title {
        Some(title) if primary => format!(" {title}"),
        title => title.unwrap_or_default().to_string(),
    };
    let this = GlassButton::alloc(mtm).set_ivars(GlassButtonIvars {
        active: active.clone(),
        inactive,
        title: title.clone(),
        white: primary && spec.title.is_some(),
    });
    let button: Retained<GlassButton> =
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
    button.setTranslatesAutoresizingMaskIntoConstraints(false);
    button.setBezelStyle(NSBezelStyle::Glass);
    button.setBorderShape(NSControlBorderShape::Capsule);
    button.setTitle(&NSString::from_str(&title));
    if let Some(image) = &active {
        button.setImage(Some(image));
        button.setImagePosition(if spec.title.is_some() {
            NSCellImagePosition::ImageLeading
        } else {
            NSCellImagePosition::ImageOnly
        });
        button.setImageScaling(NSImageScaling::ScaleNone);
    }
    if primary {
        button.setBezelColor(Some(&hex(ACC)));
        white_title(&button, &title, true);
    }
    unsafe {
        button.setTarget(target);
        button.setAction(Some(action));
    }
    button.setTag(tag);
    button.setAccessibilityIdentifier(Some(&NSString::from_str(spec.id)));
    button.setAccessibilityLabel(Some(&NSString::from_str(spec.label)));
    button
}

pub fn glass_text_button(
    mtm: MainThreadMarker,
    spec: GlassButtonSpec,
    action: Sel,
    tag: isize,
    target: Option<&AnyObject>,
    height: f64,
) -> Retained<GlassButton> {
    let button = glass_button(mtm, spec, action, tag, target);
    button.setControlSize(NSControlSize::Large);
    button.sizeToFit();
    size(&button, button.frame().size.width, height);
    button
}

pub fn glass_icon_button(
    mtm: MainThreadMarker,
    spec: GlassButtonSpec,
    action: Sel,
    tag: isize,
    target: Option<&AnyObject>,
    side: f64,
) -> Retained<GlassButton> {
    let tip = NSString::from_str(spec.label);
    let button = glass_button(mtm, spec, action, tag, target);
    button.setControlSize(NSControlSize::ExtraLarge);
    button.setToolTip(Some(&tip));
    size(&button, side, side);
    button
}

pub struct GroupItem<'a> {
    pub icon: Icon<'a>,
    pub action: Sel,
    pub side: f64,
    pub label: &'a str,
    pub id: &'a str,
    pub tag: isize,
}

pub fn glass_icon_group(
    mtm: MainThreadMarker,
    items: &[GroupItem],
    target: Option<&AnyObject>,
) -> Retained<NSGlassEffectView> {
    let (group, content) = glass(mtm, 18.0);
    size(&group, 36.0 * items.len() as f64, 36.0);
    let mut x = 0.0;
    for item in items {
        let spec = GlassButtonSpec {
            title: None,
            icon: Some((item.icon, None, item.side)),
            style: ButtonStyle::Plain,
            id: item.id,
            label: item.label,
        };
        let button = glass_icon_button(mtm, spec, item.action, item.tag, target, 36.0);
        // A glass bezel runs its own SwiftUI graph; the group's glass already sits under these buttons.
        button.setBordered(false);
        button.setContentTintColor(Some(&hex(DIM)));
        add(&content, &button);
        eq(&button.leadingAnchor(), &content.leadingAnchor(), x);
        eq(&button.topAnchor(), &content.topAnchor(), 0.0);
        x += 36.0;
    }
    group.setAccessibilityElement(true);
    group.setAccessibilityRole(Some(unsafe { NSAccessibilityGroupRole }));
    group
}

pub fn set_group_target(group: &NSGlassEffectView, target: &AnyObject) {
    let Some(content) = group.contentView() else {
        return;
    };
    for view in content.subviews().iter() {
        if let Some(button) = view.downcast_ref::<NSButton>() {
            unsafe { button.setTarget(Some(target)) };
        }
    }
}

pub struct MarkIvars {
    fill: Retained<NSColor>,
    border: Retained<NSColor>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutSegmentMark"]
    #[ivars = MarkIvars]
    pub struct SegmentMark;

    impl SegmentMark {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(hitTest:))]
        fn hit_test(&self, _point: NSPoint) -> *mut NSView {
            std::ptr::null_mut()
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let ivars = self.ivars();
            let b = self.bounds();
            let inner = NSRect::new(
                NSPoint::new(b.origin.x + 0.25, b.origin.y + 0.25),
                NSSize::new(b.size.width - 0.5, b.size.height - 0.5),
            );
            let r = inner.size.width.min(inner.size.height) / 2.0;
            let path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(inner, r, r);
            ivars.fill.setFill();
            path.fill();
            ivars.border.setStroke();
            path.setLineWidth(0.5);
            path.stroke();
        }
    }
);

pub struct SegmentIvars {
    buttons: Vec<Retained<NSButton>>,
    mark: Retained<SegmentMark>,
    selected: Cell<usize>,
}

define_class!(
    #[unsafe(super(NSControl, NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutGlassSegment"]
    #[ivars = SegmentIvars]
    pub struct GlassSegment;

    impl GlassSegment {
        #[unsafe(method(pick:))]
        fn pick(&self, sender: &NSButton) {
            self.select(sender.tag() as usize, true);
            unsafe { self.sendAction_to(self.action(), self.target().as_deref()) };
        }

        // A control that is an accessibility element shows no children unless it lists them.
        #[unsafe(method_id(accessibilityChildren))]
        fn accessibility_children(&self) -> Option<Retained<NSArray<NSView>>> {
            let buttons: Vec<Retained<NSView>> = self
                .ivars()
                .buttons
                .iter()
                .map(|b| Retained::into_super(Retained::into_super(b.clone())))
                .collect();
            Some(NSArray::from_retained_slice(&buttons))
        }
    }
);

impl GlassSegment {
    pub fn selected(&self) -> usize {
        self.ivars().selected.get()
    }

    pub fn select(&self, index: usize, animate: bool) {
        let ivars = self.ivars();
        ivars.selected.set(index);
        for (i, button) in ivars.buttons.iter().enumerate() {
            let on = i == index;
            let font = if on {
                NSFont::systemFontOfSize_weight(12.0, unsafe { NSFontWeightSemibold })
            } else {
                NSFont::systemFontOfSize(12.0)
            };
            button.setFont(Some(&font));
            button.setContentTintColor(Some(&hex(if on { INK.into() } else { DIM })));
            unsafe { button.setAccessibilityValue(Some(&NSNumber::new_i32(i32::from(on)))) };
        }
        let to = ivars.buttons[index].frame();
        if animate {
            slide(&ivars.mark, to);
        } else {
            ivars.mark.setFrame(to);
        }
    }
}

pub fn glass_segment(
    mtm: MainThreadMarker,
    id: &str,
    items: &[(&str, &str)],
    selected: usize,
    action: Sel,
    target: Option<&AnyObject>,
) -> Retained<GlassSegment> {
    let height = 36.0;
    let mut x = 3.0;
    let buttons: Vec<_> = items
        .iter()
        .enumerate()
        .map(|(i, &(title, button_id))| {
            let button = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(title),
                    None,
                    Some(sel!(pick:)),
                    mtm,
                )
            };
            button.setBordered(false);
            button.setFont(Some(&NSFont::systemFontOfSize_weight(12.0, unsafe {
                NSFontWeightSemibold
            })));
            button.sizeToFit();
            let width = button.frame().size.width + 24.0;
            button.setFrame(NSRect::new(
                NSPoint::new(x, 3.0),
                NSSize::new(width, height),
            ));
            button.setTag(i as isize);
            button.setAccessibilityIdentifier(Some(&NSString::from_str(button_id)));
            button.setAccessibilityRole(Some(unsafe { NSAccessibilityRadioButtonRole }));
            x += width;
            button
        })
        .collect();
    let mark = SegmentMark::alloc(mtm).set_ivars(MarkIvars {
        fill: hex(Rgba(WHITE, 0.14)),
        border: hex(Rgba(WHITE, 0.18)),
    });
    let mark: Retained<SegmentMark> =
        unsafe { msg_send![super(mark), initWithFrame: NSRect::ZERO] };
    let this = GlassSegment::alloc(mtm).set_ivars(SegmentIvars {
        buttons,
        mark,
        selected: Cell::new(selected),
    });
    let this: Retained<GlassSegment> =
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
    this.setTranslatesAutoresizingMaskIntoConstraints(false);
    let (glass_view, content) = glass(mtm, height / 2.0 + 3.0);
    add(&this, &glass_view);
    fill(&glass_view, &this);
    size(&this, x + 3.0, height + 6.0);
    let ivars = this.ivars();
    content.addSubview(&ivars.mark);
    for button in &ivars.buttons {
        unsafe { button.setTarget(Some(&this)) };
        content.addSubview(button);
    }
    unsafe {
        this.setTarget(target);
        this.setAction(Some(action));
    }
    this.setAccessibilityElement(true);
    this.setAccessibilityRole(Some(unsafe { NSAccessibilityRadioGroupRole }));
    this.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
    this.select(selected, false);
    this
}

fn static_text(view: &NSView, id: &str, value: &str) {
    view.setAccessibilityElement(true);
    view.setAccessibilityRole(Some(unsafe { NSAccessibilityStaticTextRole }));
    view.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
    unsafe { view.setAccessibilityValue(Some(&NSString::from_str(value))) };
}

// Tinted glass turns gray in an inactive window, so the color sits under clear glass instead.
fn under_glass(
    mtm: MainThreadMarker,
    parent: &NSView,
    color: &Panel,
    radius: f64,
) -> Retained<Panel> {
    add(parent, color);
    fill(color, parent);
    let (glass_view, content) = glass(mtm, radius);
    add(parent, &glass_view);
    fill(&glass_view, parent);
    content
}

pub struct StatusDotIvars {
    color: Retained<Panel>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutStatusDot"]
    #[ivars = StatusDotIvars]
    pub struct StatusDot;

    impl StatusDot {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

impl StatusDot {
    pub fn set(&self, color: u32, label: &str) {
        self.ivars().color.set_fill(color);
        unsafe { self.setAccessibilityValue(Some(&NSString::from_str(label))) };
    }
}

pub fn status_dot(
    mtm: MainThreadMarker,
    diameter: f64,
    color: u32,
    label: &str,
    id: &str,
) -> Retained<StatusDot> {
    let radius = diameter / 2.0;
    let this = StatusDot::alloc(mtm).set_ivars(StatusDotIvars {
        color: panel(mtm, Some(hex(color)), radius),
    });
    let this: Retained<StatusDot> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
    this.setTranslatesAutoresizingMaskIntoConstraints(false);
    let color = &this.ivars().color;
    add(&this, color);
    fill(color, &this);
    size(&this, diameter, diameter);
    static_text(&this, id, label);
    this
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PillKind {
    Attached,
    Exited,
    Plain,
}

impl PillKind {
    fn colors(self) -> (Option<Rgba>, Rgba) {
        match self {
            PillKind::Attached => (Some(Rgba(GREEN, 0.25)), GREEN.into()),
            PillKind::Exited => (Some(Rgba(RED, 0.25)), RED.into()),
            PillKind::Plain => (None, DIM),
        }
    }
}

pub struct PillIvars {
    tint: Retained<Panel>,
    label: Retained<NSTextField>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutPill"]
    #[ivars = PillIvars]
    pub struct Pill;

    impl Pill {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

impl Pill {
    pub fn set(&self, kind: PillKind, text: &str) {
        let ivars = self.ivars();
        let (tint, ink) = kind.colors();
        ivars
            .tint
            .set_fill_color(tint.map_or_else(NSColor::clearColor, hex));
        ivars.label.setTextColor(Some(&hex(ink)));
        let text = NSString::from_str(text);
        ivars.label.setStringValue(&text);
        unsafe { self.setAccessibilityValue(Some(&text)) };
    }
}

pub fn pill(mtm: MainThreadMarker, kind: PillKind, value: &str, id: &str) -> Retained<Pill> {
    let label = text(mtm, value, NSFont::systemFontOfSize(11.0), DIM);
    let height = label.fittingSize().height + 6.0;
    let radius = height / 2.0;
    let this = Pill::alloc(mtm).set_ivars(PillIvars {
        tint: panel(mtm, None, radius),
        label,
    });
    let this: Retained<Pill> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
    this.setTranslatesAutoresizingMaskIntoConstraints(false);
    let ivars = this.ivars();
    let content = under_glass(mtm, &this, &ivars.tint, radius);
    add(&content, &ivars.label);
    eq(&ivars.label.leadingAnchor(), &content.leadingAnchor(), 8.0);
    eq(
        &content.trailingAnchor(),
        &ivars.label.trailingAnchor(),
        8.0,
    );
    eq(&ivars.label.centerYAnchor(), &content.centerYAnchor(), 0.0);
    height_of(&this, height);
    static_text(&this, id, value);
    this.set(kind, value);
    this
}
