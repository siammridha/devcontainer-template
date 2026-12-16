#[cfg(target_os = "macos")]
fn main() {
    app::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("liquid-glass is an AppKit app and runs only on macOS 26 or later");
    std::process::exit(1);
}

#[cfg(target_os = "macos")]
mod app {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::time::SystemTime;

    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject, Sel};
    use objc2::{
        AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send,
        sel,
    };
    use objc2_app_kit::{
        NSAccessibility, NSAlert, NSAnimationContext, NSAppearance, NSAppearanceNameDarkAqua,
        NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate,
        NSAutoresizingMaskOptions, NSBackingStoreType, NSBezelStyle, NSBezierPath, NSButton,
        NSCellImagePosition, NSColor, NSComboBox, NSControlBorderShape, NSControlSize,
        NSControlTextEditingDelegate, NSEvent, NSFont, NSFontAttributeName, NSFontWeightBold,
        NSFontWeightSemibold, NSForegroundColorAttributeName, NSGlassEffectContainerView,
        NSGlassEffectView, NSGlassEffectViewStyle, NSImage, NSImageScaling,
        NSImageSymbolConfiguration, NSImageView, NSLayoutAttribute, NSMenu, NSMenuItem,
        NSPasteboard, NSPasteboardTypeString, NSPopUpButton, NSPopover, NSPopoverBehavior,
        NSProgressIndicator, NSProgressIndicatorStyle, NSScrollView, NSSearchField,
        NSSearchToolbarItem, NSSegmentStyle, NSSegmentSwitchTracking, NSSegmentedControl, NSSlider,
        NSSplitViewController, NSSplitViewItem, NSStackView, NSStepper, NSSwitch, NSTableCellView,
        NSTableColumn, NSTableView, NSTableViewColumnAutoresizingStyle, NSTableViewDataSource,
        NSTableViewDelegate, NSTableViewStyle, NSTextAlignment, NSTextField, NSTintProminence,
        NSToolbar, NSToolbarDelegate, NSToolbarDisplayMode, NSToolbarFlexibleSpaceItemIdentifier,
        NSToolbarItem, NSToolbarItemGroup, NSToolbarItemGroupSelectionMode,
        NSToolbarSidebarTrackingSeparatorItemIdentifier, NSToolbarSpaceItemIdentifier,
        NSToolbarToggleSidebarItemIdentifier, NSTrackingArea, NSTrackingAreaOptions,
        NSUserInterfaceLayoutOrientation, NSView, NSViewController, NSWindingRule, NSWindow,
        NSWindowDelegate, NSWindowStyleMask, NSWindowTitleVisibility, NSWindowToolbarStyle,
        NSWorkspace,
    };
    use objc2_foundation::{
        NSArray, NSAttributedString, NSCopying, NSData, NSDictionary, NSIndexSet, NSInteger,
        NSNotification, NSObjectNSDelayedPerforming, NSPoint, NSRect, NSRectEdge, NSSize, NSString,
        NSTimer, NSUInteger,
    };
    use objc2_quartz_core::CAMediaTimingFunction;
    use std::ptr::NonNull;

    const WIN: u32 = 0x161618;
    const TB: u32 = 0x1c1c1f;
    const TERM: u32 = 0x0e0e10;
    const TERM_INK: u32 = 0xe6e6ea;
    const INK: u32 = 0xf2f2f7;
    const SOFT: u32 = 0xebebf5;
    const ACC: u32 = 0x0a84ff;
    const AMBER: u32 = 0xff9f0a;
    const GREEN: u32 = 0x30d158;
    const RED: u32 = 0xff453a;
    const YELLOW: u32 = 0xffd60a;
    const WHITE: u32 = 0xffffff;
    const BADGE_DARK: u32 = 0x1d1d1f;
    const BADGE_GREEN_INK: u32 = 0x06210f;
    const GRAY: u32 = 0x787880;

    const PAGE_W: f64 = 960.0;
    // Every icon outside the Native macOS page is drawn with this shorter side.
    const ICON: f64 = 20.0;
    const RAIL_BUTTON: f64 = 45.0;
    const RAIL_ICON: f64 = 30.0;
    const LEFT: f64 = 24.0;
    // One line per toolbar item in the size list above the page buttons.
    const LIST_LINE: f64 = 14.0;

    const RAIL: [(&str, &str); 4] = [
        ("folder", "Files"),
        ("arrow.triangle.branch", "Changes"),
        ("terminal.fill", "Terminal"),
        ("globe", "Ports"),
    ];

    const IDLE: usize = 3;
    const STATUS: [(&str, Option<u32>); 5] = [
        ("Stopped", None),
        ("Running", Some(GREEN)),
        ("Working", Some(AMBER)),
        ("Idle", Some(ACC)),
        ("Exited", Some(RED)),
    ];

    // Only icons the demo has: label, SF Symbol, color. An empty symbol is the Claude logo.
    const DEMO_ICONS: [(&str, &str, Option<u32>); 27] = [
        ("Toolbar: Stop", "stop.circle", Some(RED)),
        ("Toolbar: Start", "play.fill", Some(GREEN)),
        ("Toolbar: Restart", "arrow.clockwise", None),
        ("Toolbar: Refresh", "arrow.triangle.2.circlepath", None),
        ("Toolbar: Pull", "arrow.down", None),
        ("Toolbar: Push", "arrow.up", None),
        ("Toolbar: Float on top", "pin", None),
        ("Task: claude", "", None),
        ("Task: server", "server.rack", None),
        ("Task: worker", "gearshape", None),
        ("Task: test", "flask", None),
        ("Task: lint", "checkmark.circle", None),
        ("Task: web", "globe", None),
        ("Rail: Files", "folder", None),
        ("Rail: Changes", "arrow.triangle.branch", None),
        ("Rail: Terminal", "terminal.fill", None),
        ("Rail: Ports", "globe", None),
        ("Button: New terminal", "plus", None),
        ("Button: Kill", "xmark", None),
        ("Button: Start task", "play.fill", None),
        ("Button: Copy URL", "doc.on.doc", None),
        ("Button: Open in browser", "arrow.up.right.square", None),
        ("Footer: Pull", "arrow.down", None),
        ("Footer: Push", "arrow.up", None),
        ("Files: New file", "doc.badge.plus", None),
        ("Files: New folder", "folder.badge.plus", None),
        ("Files: Collapse", "minus.square", None),
    ];

    // Toolbar icons #3 leaves out: Build is not in the demo, and New terminal repeats Rail: Terminal.
    const EXTRA_ICONS: [(&str, &str, Option<u32>); 2] = [
        ("Toolbar: Build", "hammer.fill", None),
        ("Toolbar: New terminal", "terminal.fill", None),
    ];

    const SYMBOLS: [(&str, [&str; 3]); 27] = [
        (
            "Files (rail)",
            ["folder", "folder.fill", "list.bullet.indent"],
        ),
        (
            "Changes (rail)",
            [
                "arrow.triangle.branch",
                "plusminus",
                "point.3.connected.trianglepath.dotted",
            ],
        ),
        (
            "Terminal (rail)",
            [
                "apple.terminal",
                "terminal",
                "chevron.left.forwardslash.chevron.right",
            ],
        ),
        (
            "Ports (rail)",
            ["globe", "network", "antenna.radiowaves.left.and.right"],
        ),
        (
            "New file",
            [
                "doc.badge.plus",
                "square.and.pencil",
                "plus.square.on.square",
            ],
        ),
        (
            "New folder",
            [
                "folder.badge.plus",
                "plus.rectangle.on.folder",
                "folder.fill.badge.plus",
            ],
        ),
        (
            "Collapse folders",
            [
                "rectangle.compress.vertical",
                "arrow.down.right.and.arrow.up.left",
                "chevron.up.chevron.down",
            ],
        ),
        ("Copy URL", ["doc.on.doc", "link", "square.on.square"]),
        (
            "Open in browser",
            ["arrow.up.right.square", "safari", "arrow.up.forward.app"],
        ),
        (
            "Edit tasks.toml",
            ["pencil", "square.and.pencil", "slider.horizontal.3"],
        ),
        (
            "Open file (diff)",
            ["doc.text", "arrow.up.right.square", "doc.richtext"],
        ),
        ("Start task", ["play.fill", "play.circle.fill", "play"]),
        ("Stop container", ["stop.fill", "stop.circle", "power"]),
        ("Start container", ["play.fill", "power", "play.circle"]),
        (
            "Restart container",
            [
                "arrow.clockwise",
                "arrow.triangle.2.circlepath",
                "arrow.counterclockwise",
            ],
        ),
        ("Task (claude)", ["sparkles", "sparkle", "terminal"]),
        (
            "Arrange windows",
            [
                "rectangle.split.3x1",
                "rectangle.3.group",
                "square.grid.2x2",
            ],
        ),
        ("Float on top", ["pin", "pin.fill", "square.stack.3d.up"]),
        ("New terminal", ["plus.rectangle", "terminal.fill", "plus"]),
        (
            "Refresh",
            [
                "arrow.clockwise",
                "arrow.clockwise.circle",
                "arrow.2.squarepath",
            ],
        ),
        (
            "Pull",
            ["arrow.down", "arrow.down.circle", "square.and.arrow.down"],
        ),
        (
            "Push",
            ["arrow.up", "arrow.up.circle", "square.and.arrow.up"],
        ),
        (
            "Branch (footer)",
            [
                "arrow.triangle.branch",
                "point.topleft.down.to.point.bottomright.curvepath",
                "arrow.branch",
            ],
        ),
        (
            "Toast: ok",
            ["checkmark.circle.fill", "checkmark", "checkmark.seal.fill"],
        ),
        (
            "Toast: notice",
            [
                "exclamationmark.triangle.fill",
                "info.circle.fill",
                "bell.fill",
            ],
        ),
        (
            "Toast: error",
            [
                "xmark.octagon.fill",
                "exclamationmark.circle.fill",
                "xmark.circle.fill",
            ],
        ),
        (
            "Customize toolbar",
            [
                "slider.horizontal.3",
                "wrench.and.screwdriver",
                "square.grid.3x3",
            ],
        ),
    ];

    fn rgba(rgb: u32, alpha: f64) -> Retained<NSColor> {
        let part = |shift: u32| f64::from((rgb >> shift) & 0xff) / 255.0;
        NSColor::colorWithSRGBRed_green_blue_alpha(part(16), part(8), part(0), alpha)
    }

    fn hex(rgb: u32) -> Retained<NSColor> {
        rgba(rgb, 1.0)
    }

    fn dim() -> Retained<NSColor> {
        rgba(SOFT, 0.62)
    }

    fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
        NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
    }

    fn ns(s: &str) -> Retained<NSString> {
        NSString::from_str(s)
    }

    fn system(point: f64) -> Retained<NSFont> {
        NSFont::systemFontOfSize(point)
    }

    fn semibold(point: f64) -> Retained<NSFont> {
        NSFont::systemFontOfSize_weight(point, unsafe { NSFontWeightSemibold })
    }

    fn mono(point: f64, bold: bool) -> Retained<NSFont> {
        let weight = if bold {
            unsafe { NSFontWeightBold }
        } else {
            0.0
        };
        NSFont::monospacedSystemFontOfSize_weight(point, weight)
    }

    // Bold everywhere except the Native macOS page, which keeps the default regular weight.
    fn icon_symbol(name: &str, point: f64) -> Option<Retained<NSImage>> {
        let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns(name), None)?;
        let config = NSImageSymbolConfiguration::configurationWithPointSize_weight(point, unsafe {
            NSFontWeightBold
        });
        Some(image.imageWithSymbolConfiguration(&config).unwrap_or(image))
    }

    fn our_symbol(name: &str) -> Retained<NSImage> {
        icon_symbol(name, NSFont::systemFontSize())
            .or_else(|| icon_symbol("questionmark.square.dashed", NSFont::systemFontSize()))
            .expect("questionmark.square.dashed is a system symbol")
    }

    fn plain_symbol(name: &str) -> Retained<NSImage> {
        NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns(name), None)
            .or_else(|| {
                NSImage::imageWithSystemSymbolName_accessibilityDescription(
                    &ns("questionmark.square.dashed"),
                    None,
                )
            })
            .expect("questionmark.square.dashed is a system symbol")
    }

    // Glass drops its tint in an inactive window, so the color sits under clear glass instead.
    fn colored_glass(
        mtm: MainThreadMarker,
        frame: NSRect,
        radius: f64,
        color: Retained<NSColor>,
    ) -> (Retained<Flip>, Retained<Flip>) {
        let view = flip(mtm, frame);
        let inside = rect(0.0, 0.0, frame.size.width, frame.size.height);
        view.addSubview(&shape(mtm, inside, color, radius, None));
        let (glass, content) = glass(mtm, inside, radius, None);
        view.addSubview(&glass);
        (view, content)
    }

    // claude.svg is the Claude mark from Bootstrap Icons (MIT), filled with the Claude color.
    fn claude_logo() -> Retained<NSImage> {
        let data = NSData::with_bytes(include_bytes!("claude.svg"));
        NSImage::initWithData(NSImage::alloc(), &data).expect("claude.svg is a valid SVG")
    }

    fn demo_icon(label: &str, color: Option<u32>) -> Retained<NSImage> {
        demo_icon_at(label, color, ICON)
    }

    fn demo_icon_at(label: &str, color: Option<u32>, side: f64) -> Retained<NSImage> {
        let name = symbol_of(label);
        let shown = if name.is_empty() { "Claude logo" } else { name };
        fit_icon(demo_source(label, color), side, shown)
    }

    // Toolbar icons turn gray in an inactive window, the Claude logo too.
    fn gray_icon_at(label: &str, side: f64) -> Retained<NSImage> {
        if !symbol_of(label).is_empty() {
            return demo_icon_at(label, None, side);
        }
        let logo = claude_logo();
        logo.setTemplate(true);
        fit_icon(logo, side, "Claude logo")
    }

    fn white_title(b: &NSButton, text: &str, white: bool) {
        let Some(font) = b.font().filter(|_| white) else {
            b.setTitle(&ns(text));
            return;
        };
        let color = hex(WHITE);
        let keys = unsafe { [NSForegroundColorAttributeName, NSFontAttributeName] };
        let values: [&AnyObject; 2] = [&color, &font];
        let attrs = NSDictionary::from_slices(&keys, &values);
        let text = unsafe {
            NSAttributedString::initWithString_attributes(
                NSAttributedString::alloc(),
                &ns(text),
                Some(&attrs),
            )
        };
        b.setAttributedTitle(&text);
    }

    fn symbol_of(label: &str) -> &'static str {
        DEMO_ICONS
            .iter()
            .chain(&EXTRA_ICONS)
            .find(|(l, _, _)| *l == label)
            .expect("the label is in DEMO_ICONS or EXTRA_ICONS")
            .1
    }

    // Glass bezels ignore contentTintColor, so a color goes into the symbol itself; without one it is a template.
    fn demo_source(label: &str, color: Option<u32>) -> Retained<NSImage> {
        let name = symbol_of(label);
        if name.is_empty() {
            return claude_logo();
        }
        let image = plain_symbol(name);
        let mut config = NSImageSymbolConfiguration::configurationWithPointSize_weight(
            NSFont::systemFontSize(),
            unsafe { NSFontWeightBold },
        );
        // A palette set on its own drops the bold weight, so the two are merged.
        if let Some(color) = color {
            let palette = NSImageSymbolConfiguration::configurationWithPaletteColors(
                &NSArray::from_slice(&[&*hex(color)]),
            );
            config = config.configurationByApplyingConfiguration(&palette);
        }
        let image = image.imageWithSymbolConfiguration(&config).unwrap_or(image);
        image.setTemplate(color.is_none());
        image
    }

    // AppKit draws a symbol at its own point size and ignores setSize, so the symbol is redrawn into a plain image whose shorter side is `side`.
    fn fit_icon(image: Retained<NSImage>, side: f64, symbol: &str) -> Retained<NSImage> {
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
        fitted.setAccessibilityDescription(Some(&ns(symbol)));
        fitted
    }

    fn tall(control: &NSSegmentedControl, height: Option<f64>) {
        control.setControlSize(NSControlSize::ExtraLarge);
        set_height(control, Some(height.unwrap_or(36.0)));
    }

    fn set_height(control: &NSSegmentedControl, height: Option<f64>) {
        control.sizeToFit();
        if let Some(height) = height {
            control.setFrameSize(NSSize::new(control.frame().size.width, height));
        }
    }

    fn glass_dot(mtm: MainThreadMarker, frame: NSRect, color: u32) -> Retained<Flip> {
        colored_glass(mtm, frame, frame.size.width / 2.0, hex(color)).0
    }

    fn name_it(view: &NSView, label: &str) {
        view.setAccessibilityLabel(Some(&ns(label)));
    }

    fn label(
        mtm: MainThreadMarker,
        text: &str,
        font: &NSFont,
        color: &NSColor,
        x: f64,
        y: f64,
    ) -> Retained<NSTextField> {
        let field = NSTextField::labelWithString(&ns(text), mtm);
        field.setFont(Some(font));
        field.setTextColor(Some(color));
        field.sizeToFit();
        field.setFrameOrigin(NSPoint::new(x, y));
        field
    }

    pub struct ShapeIvars {
        fill: Retained<NSColor>,
        border: Option<(Retained<NSColor>, f64)>,
        // Negative means a capsule: half the short side.
        radius: f64,
    }

    define_class!(
        #[unsafe(super(NSView))]
        #[thread_kind = MainThreadOnly]
        #[name = "GlassSpikeShape"]
        #[ivars = ShapeIvars]
        struct Shape;

        impl Shape {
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
                let inset = ivars.border.as_ref().map_or(0.0, |(_, w)| w / 2.0);
                let r = if ivars.radius < 0.0 {
                    b.size.width.min(b.size.height) / 2.0
                } else {
                    ivars.radius
                };
                let inner = rect(
                    b.origin.x + inset,
                    b.origin.y + inset,
                    b.size.width - 2.0 * inset,
                    b.size.height - 2.0 * inset,
                );
                let path =
                    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(inner, r - inset, r - inset);
                ivars.fill.setFill();
                path.fill();
                if let Some((color, width)) = &ivars.border {
                    color.setStroke();
                    path.setLineWidth(*width);
                    path.stroke();
                }
            }
        }
    );

    fn shape(
        mtm: MainThreadMarker,
        frame: NSRect,
        fill: Retained<NSColor>,
        radius: f64,
        border: Option<(Retained<NSColor>, f64)>,
    ) -> Retained<Shape> {
        let this = Shape::alloc(mtm).set_ivars(ShapeIvars {
            fill,
            border,
            radius,
        });
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }

    pub struct EdgeIvars {
        color: Retained<NSColor>,
        radius: f64,
    }

    // Like the demo's inset left shadow: the toast outline minus itself shifted 3 pt right.
    define_class!(
        #[unsafe(super(NSView))]
        #[thread_kind = MainThreadOnly]
        #[name = "GlassSpikeEdge"]
        #[ivars = EdgeIvars]
        struct Edge;

        impl Edge {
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
                let r = ivars.radius;
                let shifted = rect(3.0, 0.0, b.size.width, b.size.height);
                let band = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(b, r, r);
                band.appendBezierPath(&NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                    shifted, r, r,
                ));
                band.setWindingRule(NSWindingRule::EvenOdd);
                band.addClip();
                ivars.color.setFill();
                NSBezierPath::fillRect(rect(0.0, 0.0, 3.0 + r, b.size.height));
            }
        }
    );

    fn edge(
        mtm: MainThreadMarker,
        frame: NSRect,
        color: Retained<NSColor>,
        radius: f64,
    ) -> Retained<Edge> {
        let this = Edge::alloc(mtm).set_ivars(EdgeIvars { color, radius });
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }

    define_class!(
        #[unsafe(super(NSView))]
        #[thread_kind = MainThreadOnly]
        #[name = "GlassSpikeFlip"]
        struct Flip;

        impl Flip {
            #[unsafe(method(isFlipped))]
            fn is_flipped(&self) -> bool {
                true
            }
        }
    );

    fn flip(mtm: MainThreadMarker, frame: NSRect) -> Retained<Flip> {
        unsafe { msg_send![Flip::alloc(mtm), initWithFrame: frame] }
    }

    pub struct StripIvars {
        hover: Cell<bool>,
    }

    define_class!(
        #[unsafe(super(NSView))]
        #[thread_kind = MainThreadOnly]
        #[name = "GlassSpikeTitleStrip"]
        #[ivars = StripIvars]
        struct Strip;

        impl Strip {
            #[unsafe(method(isFlipped))]
            fn is_flipped(&self) -> bool {
                true
            }

            #[unsafe(method(drawRect:))]
            fn draw_rect(&self, _dirty: NSRect) {
                if !self.ivars().hover.get() {
                    return;
                }
                let b = self.bounds();
                hex(TB).setFill();
                NSBezierPath::fillRect(b);
                rgba(WHITE, 0.08).setFill();
                NSBezierPath::fillRect(rect(0.0, b.size.height - 0.5, b.size.width, 0.5));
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

    impl Strip {
        fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
            let this = Self::alloc(mtm).set_ivars(StripIvars {
                hover: Cell::new(false),
            });
            let strip: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
            let area = unsafe {
                NSTrackingArea::initWithRect_options_owner_userInfo(
                    NSTrackingArea::alloc(),
                    NSRect::ZERO,
                    NSTrackingAreaOptions::MouseEnteredAndExited
                        | NSTrackingAreaOptions::ActiveAlways
                        | NSTrackingAreaOptions::InVisibleRect,
                    Some(&strip),
                    None,
                )
            };
            strip.addTrackingArea(&area);
            strip
        }

        fn set_hover(&self, on: bool) {
            self.ivars().hover.set(on);
            self.setNeedsDisplay(true);
            if let Some(window) = self.window() {
                window.setTitleVisibility(if on {
                    NSWindowTitleVisibility::Visible
                } else {
                    NSWindowTitleVisibility::Hidden
                });
            }
        }
    }

    const TOASTS: [(u32, &str, &str, bool); 3] = [
        (GREEN, "Container started", "fixture is running.", false),
        (
            YELLOW,
            "Port 3000 is in use",
            "Using :3001 on your Mac for this project.",
            false,
        ),
        (
            RED,
            "Couldn't start the container",
            "Error: port 5432 is already allocated\nexit status 1\ndriver failed programming external\nconnectivity on endpoint fixture-db:\nBind for 0.0.0.0:5432 failed",
            true,
        ),
    ];

    pub struct Toast {
        holder: Retained<Flip>,
        glass: Retained<NSGlassEffectView>,
        content: Retained<Flip>,
        dot: Retained<NSGlassEffectView>,
        home: NSRect,
        body: Retained<NSTextField>,
        edge: Retained<Edge>,
        status: Retained<Flip>,
    }

    fn set_link_title(button: &NSButton, title: &str) {
        let (color, font) = (hex(ACC), semibold(12.0));
        let keys = unsafe { [NSForegroundColorAttributeName, NSFontAttributeName] };
        let values: [&AnyObject; 2] = [&color, &font];
        let attrs = NSDictionary::from_slices(&keys, &values);
        let text = unsafe {
            NSAttributedString::initWithString_attributes(
                NSAttributedString::alloc(),
                &ns(title),
                Some(&attrs),
            )
        };
        button.setAttributedTitle(&text);
        button.sizeToFit();
        name_it(button, title);
    }

    fn first_lines(text: &str, n: usize) -> String {
        text.lines().take(n).collect::<Vec<_>>().join("\n")
    }

    fn animator(view: &NSView) -> Retained<NSView> {
        unsafe { msg_send![view, animator] }
    }

    fn animate_then(
        duration: f64,
        curve: [f32; 4],
        changes: impl Fn() + 'static,
        done: impl Fn() + 'static,
    ) {
        let changes = RcBlock::new(move |context: NonNull<NSAnimationContext>| {
            let context = unsafe { context.as_ref() };
            context.setDuration(duration);
            context.setTimingFunction(Some(&CAMediaTimingFunction::functionWithControlPoints(
                curve[0], curve[1], curve[2], curve[3],
            )));
            changes();
        });
        let done = RcBlock::new(done);
        NSAnimationContext::runAnimationGroup_completionHandler(&changes, Some(&done));
    }

    fn morph(glass: &NSView, dot: &NSView, fade_in: &[&NSView], size: NSSize) {
        animate(0.7, [0.34, 1.3, 0.64, 1.0], || {
            animator(glass).setFrame(rect(0.0, 0.0, size.width, size.height));
            let dot = animator(dot);
            dot.setFrame(rect(14.0, size.height / 2.0 - 4.0, 8.0, 8.0));
            dot.setAlphaValue(0.0);
        });
        animate(0.7, [0.8, 0.0, 1.0, 1.0], || {
            for view in fade_in {
                animator(view).setAlphaValue(1.0);
            }
        });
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

    // A #3 button with its colored icon and the gray one it shows while the window is inactive.
    type ColoredIcon = (Retained<NSButton>, Retained<NSImage>, Retained<NSImage>);

    #[derive(Clone, Copy, Default)]
    struct Size {
        width: Option<f64>,
        height: Option<f64>,
        icon: Option<f64>,
    }

    type Sizes = HashMap<(String, String), Size>;

    /// Section, button name and key (width, height or icon) in sizes.json.
    type SizeField = (String, String, String);

    // The app runs from spikes/bin, and the file sits in spikes/liquid-glass.
    fn sizes_path() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        Some(exe.parent()?.parent()?.join("liquid-glass/sizes.json"))
    }

    fn stamp_of(path: &Path) -> Option<SystemTime> {
        std::fs::metadata(path).ok()?.modified().ok()
    }

    fn read_sizes(path: &Path) -> Result<Sizes, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let json: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| format!("sizes.json: {e}"))?;
        let sections = json
            .as_object()
            .ok_or("sizes.json: the top level must be an object")?;
        let mut sizes = Sizes::new();
        for (section, buttons) in sections {
            let buttons = buttons
                .as_object()
                .ok_or(format!("sizes.json: \"{section}\" must be an object"))?;
            for (name, fields) in buttons {
                let field = |key: &str| match fields.get(key) {
                    None | Some(serde_json::Value::Null) => Ok(None),
                    Some(value) => value.as_f64().filter(|n| *n > 0.0).map(Some).ok_or(format!(
                        "sizes.json: {section} / {name} / {key} must be a number above 0 or null"
                    )),
                };
                let size = Size {
                    width: field("width")?,
                    height: field("height")?,
                    icon: field("icon")?,
                };
                sizes.insert((section.clone(), name.clone()), size);
            }
        }
        Ok(sizes)
    }

    fn write_size(path: &Path, at: &SizeField, value: Option<f64>) -> Result<(), String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut json: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| format!("sizes.json: {e}"))?;
        let entry = json
            .get_mut(&at.0)
            .and_then(|s| s.get_mut(&at.1))
            .and_then(|e| e.as_object_mut())
            .ok_or(format!("sizes.json has no {} / {}", at.0, at.1))?;
        let number = match value {
            None => serde_json::Value::Null,
            Some(n) if n.fract() == 0.0 => (n as i64).into(),
            Some(n) => n.into(),
        };
        entry.insert(at.2.clone(), number);
        let text = serde_json::to_string_pretty(&json).map_err(|e| e.to_string())? + "\n";
        std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
    }

    #[derive(Default)]
    pub struct Ivars {
        rail_buttons: RefCell<Vec<Retained<NSButton>>>,
        rail_mark: RefCell<Option<Retained<NSGlassEffectView>>>,
        rail_sel: Cell<usize>,
        seg_buttons: RefCell<Vec<Retained<NSButton>>>,
        seg_mark: RefCell<Option<Retained<Shape>>>,
        overlay: RefCell<Option<Retained<Flip>>>,
        corner: RefCell<Option<Toast>>,
        toolbar_text: Cell<bool>,
        claude_status: Cell<usize>,
        stopped: Cell<bool>,
        pages: RefCell<Vec<Retained<NSScrollView>>>,
        title_window: RefCell<Option<Retained<NSWindow>>>,
        native_window: RefCell<Option<Retained<NSWindow>>>,
        main_toolbar: RefCell<Option<Retained<NSToolbar>>>,
        toolbar_sizes: RefCell<Option<Retained<NSTextField>>>,
        drawn_sizes: RefCell<Vec<Retained<NSView>>>,
        icon_sizes: RefCell<Vec<IconSize>>,
        colored_icons: RefCell<Vec<ColoredIcon>>,
        white_titles: RefCell<Vec<(Retained<NSButton>, String)>>,
        native_mode: Cell<NSUInteger>,
        popover: RefCell<Option<Retained<NSPopover>>>,
        alert: RefCell<Option<Retained<NSAlert>>>,
        copied: RefCell<Option<Retained<NSButton>>>,
        page_switch: RefCell<Option<Retained<NSSegmentedControl>>>,
        sizes: RefCell<Sizes>,
        sizes_error: RefCell<Option<String>>,
        sizes_stamp: Cell<Option<SystemTime>>,
        sizes_window: RefCell<Option<Retained<NSWindow>>>,
        size_fields: RefCell<Vec<(Retained<NSTextField>, SizeField)>>,
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "GlassSpikeGallery"]
        #[ivars = Ivars]
        struct Gallery;

        unsafe impl NSObjectProtocol for Gallery {}

        unsafe impl NSApplicationDelegate for Gallery {
            #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
            fn should_terminate_after_last_window_closed(&self, _app: &NSApplication) -> bool {
                true
            }
        }

        unsafe impl NSToolbarDelegate for Gallery {
            #[unsafe(method_id(toolbar:itemForItemIdentifier:willBeInsertedIntoToolbar:))]
            fn toolbar_item_for(
                &self,
                toolbar: &NSToolbar,
                id: &NSString,
                _flag: bool,
            ) -> Option<Retained<NSToolbarItem>> {
                if is_ours(toolbar) {
                    self.our_toolbar_item(id, toolbar.identifier().to_string() == MEASURE)
                } else {
                    self.native_toolbar_item(id)
                }
            }

            #[unsafe(method_id(toolbarDefaultItemIdentifiers:))]
            fn toolbar_default_ids(&self, toolbar: &NSToolbar) -> Retained<NSArray<NSString>> {
                self.ids_for(toolbar)
            }

            #[unsafe(method_id(toolbarAllowedItemIdentifiers:))]
            fn toolbar_allowed_ids(&self, toolbar: &NSToolbar) -> Retained<NSArray<NSString>> {
                self.ids_for(toolbar)
            }
        }

        unsafe impl NSControlTextEditingDelegate for Gallery {}

        // AppKit does not gray colored icons or white titles in an inactive window, so they are swapped by hand.
        unsafe impl NSWindowDelegate for Gallery {
            #[unsafe(method(windowDidBecomeKey:))]
            fn window_did_become_key(&self, _note: &NSNotification) {
                self.show_colored_icons(true);
            }

            #[unsafe(method(windowDidResignKey:))]
            fn window_did_resign_key(&self, _note: &NSNotification) {
                self.show_colored_icons(false);
            }

            // Customize Toolbar opens as a sheet, and there every item must be its own.
            #[unsafe(method(windowWillBeginSheet:))]
            fn window_will_begin_sheet(&self, note: &NSNotification) {
                if let Some(toolbar) = our_main_toolbar(note) {
                    self.ungroup_toolbar(&toolbar);
                    self.measure_toolbar();
                }
            }

            #[unsafe(method(windowDidEndSheet:))]
            fn window_did_end_sheet(&self, note: &NSNotification) {
                if let Some(toolbar) = our_main_toolbar(note) {
                    self.group_toolbar(&toolbar);
                    self.measure_toolbar();
                }
            }
        }

        unsafe impl NSTableViewDelegate for Gallery {
            #[unsafe(method_id(tableView:viewForTableColumn:row:))]
            fn sidebar_view_for(
                &self,
                _table: &NSTableView,
                _column: Option<&NSTableColumn>,
                row: NSInteger,
            ) -> Option<Retained<NSView>> {
                Some(sidebar_cell(self.mtm(), row as usize))
            }
        }

        unsafe impl NSTableViewDataSource for Gallery {
            #[unsafe(method(numberOfRowsInTableView:))]
            fn sidebar_rows(&self, _table: &NSTableView) -> NSInteger {
                RAIL.len() as NSInteger
            }
        }

        impl Gallery {
            #[unsafe(method(railPick:))]
            fn rail_pick(&self, sender: &NSButton) {
                self.ivars().rail_sel.set(sender.tag() as usize);
                self.show_rail(true);
            }

            #[unsafe(method(toastSlide:))]
            fn toast_slide(&self, sender: &NSButton) {
                self.show_toast(sender.tag());
            }

            #[unsafe(method(toastMore:))]
            fn toast_more(&self, sender: &NSButton) {
                let corner = self.ivars().corner.borrow();
                let Some(t) = corner.as_ref() else {
                    return;
                };
                let open = sender.title().to_string() == "Show full error";
                let full = TOASTS[sender.tag() as usize].2;
                let before = t.body.frame().size.height;
                let text = if open {
                    full.to_string()
                } else {
                    first_lines(full, 2)
                };
                t.body.setStringValue(&ns(&text));
                t.body.sizeToFit();
                let grow = t.body.frame().size.height - before;
                let mut frame = t.holder.frame();
                frame.origin.y -= grow;
                frame.size.height += grow;
                t.holder.setFrame(frame);
                let mut at = sender.frame().origin;
                at.y += grow;
                sender.setFrameOrigin(at);
                set_link_title(sender, if open { "Show less" } else { "Show full error" });
                t.edge.setNeedsDisplay(true);
                unsafe { NSObject::cancelPreviousPerformRequestsWithTarget(self.target()) };
                if !open {
                    drop(corner);
                    let _: () = unsafe { msg_send![self, hideToast: None::<&AnyObject>] };
                }
            }

            #[unsafe(method(hideToast:))]
            fn hide_toast(&self, _sender: Option<&AnyObject>) {
                let Some(t) = self.ivars().corner.take() else {
                    return;
                };
                if NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion() {
                    t.holder.removeFromSuperview();
                    return;
                }
                let holder = t.holder;
                let gone = holder.clone();
                let mut to = holder.frame();
                to.origin.x += 324.0;
                animate_then(
                    0.28,
                    [0.2, 0.8, 0.2, 1.0],
                    move || {
                        let holder = animator(&holder);
                        holder.setFrame(to);
                        holder.setAlphaValue(0.0);
                    },
                    move || gone.removeFromSuperview(),
                );
            }

            #[unsafe(method(segPick:))]
            fn seg_pick(&self, sender: &NSButton) {
                self.show_segment(sender.tag() as usize, true);
            }

            #[unsafe(method(toolbarMode:))]
            fn toolbar_mode(&self, sender: &NSSegmentedControl) {
                self.ivars().toolbar_text.set(sender.selectedSegment() == 1);
                if let Some(toolbar) = self.ivars().main_toolbar.borrow().as_ref() {
                    toolbar.setDisplayMode(self.our_display_mode());
                }
                self.measure_toolbar();
            }

            #[unsafe(method(claudeStatus:))]
            fn claude_status(&self, sender: &NSSegmentedControl) {
                self.ivars().claude_status.set(sender.selectedSegment() as usize);
                let Some(toolbar) = self.ivars().main_toolbar.borrow().clone() else {
                    return;
                };
                let task = ns("task");
                for (i, item) in toolbar.items().iter().enumerate() {
                    if *item.itemIdentifier() == *task {
                        toolbar.removeItemAtIndex(i as isize);
                        toolbar.insertItemWithItemIdentifier_atIndex(&task, i as isize);
                        self.measure_toolbar();
                        return;
                    }
                }
            }

            #[unsafe(method(measureNow:))]
            fn measure_now(&self, _sender: &AnyObject) {
                self.measure_toolbar();
            }

            #[unsafe(method(page:))]
            fn page(&self, sender: &NSSegmentedControl) {
                let pick = sender.selectedSegment() as usize;
                for (i, page) in self.ivars().pages.borrow().iter().enumerate() {
                    page.setHidden(i != pick);
                }
            }

            #[unsafe(method(openTitleWindow:))]
            fn open_title_window(&self, _sender: &AnyObject) {
                self.title_window();
            }

            #[unsafe(method(openNativeWindow:))]
            fn open_native_window(&self, _sender: &AnyObject) {
                self.native_window();
            }

            #[unsafe(method(nativeToolbarMode:))]
            fn native_toolbar_mode(&self, sender: &NSSegmentedControl) {
                let mode = if sender.selectedSegment() == 0 {
                    NSToolbarDisplayMode::IconOnly
                } else {
                    NSToolbarDisplayMode::IconAndLabel
                };
                self.ivars().native_mode.set(mode.0);
                if let Some(toolbar) =
                    self.ivars().native_window.borrow().as_ref().and_then(|w| w.toolbar())
                {
                    toolbar.setDisplayMode(mode);
                }
            }

            #[unsafe(method(showPopover:))]
            fn show_popover(&self, sender: &NSButton) {
                let mtm = self.mtm();
                let body = flip(mtm, rect(0.0, 0.0, 260.0, 80.0));
                let text = "Container started\nfixture is running.";
                body.addSubview(&label(mtm, text, &system(13.0), &NSColor::labelColor(), 16.0, 16.0));
                let controller = NSViewController::new(mtm);
                controller.setView(&body);
                let popover = NSPopover::new(mtm);
                popover.setContentViewController(Some(&controller));
                popover.setBehavior(NSPopoverBehavior::Transient);
                popover.showRelativeToRect_ofView_preferredEdge(
                    sender.bounds(),
                    sender,
                    NSRectEdge::MaxY,
                );
                self.ivars().popover.replace(Some(popover));
            }

            #[unsafe(method(showSheet:))]
            fn show_sheet(&self, sender: &NSButton) {
                let Some(window) = sender.window() else {
                    return;
                };
                let alert = NSAlert::new(self.mtm());
                alert.setMessageText(&ns("Stop the container?"));
                alert.setInformativeText(&ns("fixture has 2 terminals running."));
                alert.addButtonWithTitle(&ns("Stop"));
                alert.addButtonWithTitle(&ns("Cancel"));
                alert.beginSheetModalForWindow_completionHandler(&window, None);
                self.ivars().alert.replace(Some(alert));
            }

            #[unsafe(method(groupPick:))]
            fn group_pick(&self, sender: &NSSegmentedControl) {
                let segment = sender.selectedSegment();
                let tip = sender.toolTipForSegment(segment).map(|t| t.to_string());
                if !matches!(tip.as_deref(), Some("Stop" | "Start")) {
                    return;
                }
                self.ivars().stopped.set(!self.ivars().stopped.get());
                let (_, title, _) = self.shown_entry("stop").expect("stop is a toolbar entry");
                sender.setImage_forSegment(Some(&self.segment_icon("stop")), segment);
                sender.setToolTip_forSegment(Some(&ns(title)), segment);
            }

            #[unsafe(method(toggleRun:))]
            fn toggle_run(&self, sender: &NSToolbarItem) {
                let stopped = !self.ivars().stopped.get();
                self.ivars().stopped.set(stopped);
                let (icon, title, color) =
                    self.shown_entry("stop").expect("stop is a toolbar entry");
                sender.setLabel(&ns(title));
                sender.setToolTip(Some(&ns(title)));
                sender.setImage(Some(&demo_icon(icon, color)));
                self.measure_toolbar();
            }

            #[unsafe(method(copySymbol:))]
            fn copy_symbol(&self, sender: &NSButton) {
                let board = NSPasteboard::generalPasteboard();
                board.clearContents();
                board.setString_forType(&sender.title(), unsafe { NSPasteboardTypeString });
                if let Some(old) = self.ivars().copied.take() {
                    old.setImage(icon_symbol("doc.on.doc", 10.0).as_deref());
                }
                sender.setImage(icon_symbol("checkmark", 10.0).as_deref());
                self.ivars().copied.replace(Some(sender.retain()));
            }

            #[unsafe(method(openSizes:))]
            fn open_sizes(&self, _sender: &AnyObject) {
                self.sizes_window();
            }

            #[unsafe(method(sizeEdited:))]
            fn size_edited(&self, sender: &NSTextField) {
                self.save_size(sender);
            }

            #[unsafe(method(noop:))]
            fn noop(&self, _sender: &AnyObject) {}
        }
    );

    impl Gallery {
        fn new(mtm: MainThreadMarker) -> Retained<Self> {
            let this = Self::alloc(mtm).set_ivars(Ivars {
                claude_status: Cell::new(IDLE),
                ..Ivars::default()
            });
            unsafe { msg_send![super(this), init] }
        }

        fn target(&self) -> &AnyObject {
            self
        }

        fn icon_button(
            &self,
            image: &NSImage,
            label: &str,
            frame: NSRect,
            color: &NSColor,
            action: Sel,
        ) -> Retained<NSButton> {
            let b = unsafe {
                NSButton::buttonWithImage_target_action(
                    image,
                    Some(self.target()),
                    Some(action),
                    self.mtm(),
                )
            };
            b.setBordered(false);
            b.setContentTintColor(Some(color));
            b.setFrame(frame);
            b.setToolTip(Some(&ns(label)));
            name_it(&b, label);
            b
        }

        fn glass_button(
            &self,
            title: &str,
            image: Option<&dyn Fn(f64) -> Retained<NSImage>>,
            tint: Option<Retained<NSColor>>,
        ) -> Retained<NSButton> {
            self.capsule(self.size("text_buttons", title), Some(title), image, tint)
        }

        fn capsule(
            &self,
            size: Size,
            title: Option<&str>,
            image: Option<&dyn Fn(f64) -> Retained<NSImage>>,
            tint: Option<Retained<NSColor>>,
        ) -> Retained<NSButton> {
            let b = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &ns(title.unwrap_or("")),
                    Some(self.target()),
                    Some(sel!(noop:)),
                    self.mtm(),
                )
            };
            b.setBezelStyle(NSBezelStyle::Glass);
            b.setBorderShape(NSControlBorderShape::Capsule);
            b.setControlSize(if title.is_some() {
                NSControlSize::Large
            } else {
                NSControlSize::ExtraLarge
            });
            if let Some(image) = image {
                b.setImage(Some(&image(size.icon.unwrap_or(ICON))));
                b.setImagePosition(if title.is_some() {
                    NSCellImagePosition::ImageLeading
                } else {
                    NSCellImagePosition::ImageOnly
                });
                b.setImageScaling(NSImageScaling::ScaleNone);
            }
            let Some(title) = title else {
                b.setFrameSize(NSSize::new(
                    size.width.unwrap_or(36.0),
                    size.height.unwrap_or(36.0),
                ));
                return b;
            };
            if let Some(tint) = tint {
                b.setBezelColor(Some(&tint));
                let text = format!(" {title}");
                white_title(&b, &text, true);
                self.ivars()
                    .white_titles
                    .borrow_mut()
                    .push((b.clone(), text));
                if let Some(white) = b.image() {
                    let gray = white.copy();
                    gray.setTemplate(true);
                    self.ivars()
                        .colored_icons
                        .borrow_mut()
                        .push((b.clone(), white, gray));
                }
            }
            b.sizeToFit();
            b.setFrameSize(NSSize::new(
                size.width.unwrap_or(b.frame().size.width),
                size.height.unwrap_or(36.0),
            ));
            b
        }

        fn size(&self, section: &str, name: &str) -> Size {
            self.ivars()
                .sizes
                .borrow()
                .get(&(section.to_string(), name.to_string()))
                .copied()
                .unwrap_or_default()
        }

        // A bad file keeps the sizes read before it.
        fn load_sizes(&self) {
            let ivars = self.ivars();
            let path = sizes_path();
            ivars.sizes_stamp.set(path.as_deref().and_then(stamp_of));
            let read = path
                .ok_or_else(|| "Could not find sizes.json".to_string())
                .and_then(|p| read_sizes(&p));
            match read {
                Ok(sizes) => {
                    ivars.sizes.replace(sizes);
                    ivars.sizes_error.replace(None);
                }
                Err(error) => {
                    ivars.sizes_error.replace(Some(error));
                }
            }
        }

        fn check_sizes(&self) {
            if sizes_path().as_deref().and_then(stamp_of) == self.ivars().sizes_stamp.get() {
                return;
            }
            self.load_sizes();
            let ivars = self.ivars();
            let parts = ivars.pages.borrow().first().cloned();
            if let Some(parts) = parts {
                parts.setDocumentView(Some(&self.parts_page()));
            }
            ivars
                .icon_sizes
                .borrow_mut()
                .retain(|(b, ..)| b.window().is_some());
            let toolbar = ivars.main_toolbar.borrow().clone();
            if let Some(toolbar) = toolbar {
                let ids: Vec<_> = toolbar.items().iter().map(|i| i.itemIdentifier()).collect();
                for (i, id) in ids.iter().enumerate() {
                    toolbar.removeItemAtIndex(i as NSInteger);
                    toolbar.insertItemWithItemIdentifier_atIndex(id, i as NSInteger);
                }
            }
            let switch = ivars.page_switch.borrow().clone();
            if let Some(switch) = switch {
                set_height(&switch, self.size("segmented", "Page").height);
            }
            self.measure_toolbar();
            let window = ivars.overlay.borrow().as_ref().and_then(|v| v.window());
            self.show_colored_icons(window.is_some_and(|w| w.isKeyWindow()));
            // Refilling the panel while it is in use would drop the field being typed in.
            let panel = ivars.sizes_window.borrow().clone();
            if let Some(panel) = panel.filter(|w| w.isVisible() && !w.isKeyWindow()) {
                panel.setContentView(Some(&self.sizes_panel()));
            }
        }

        fn sizes_window(&self) {
            let mtm = self.mtm();
            let old = self.ivars().sizes_window.borrow().clone();
            let window = old.unwrap_or_else(|| {
                let window = unsafe {
                    NSWindow::initWithContentRect_styleMask_backing_defer(
                        NSWindow::alloc(mtm),
                        rect(0.0, 0.0, 520.0, 640.0),
                        NSWindowStyleMask::Titled
                            | NSWindowStyleMask::Closable
                            | NSWindowStyleMask::Resizable,
                        NSBackingStoreType::Buffered,
                        false,
                    )
                };
                unsafe { window.setReleasedWhenClosed(false) };
                window.setTitle(&ns("Sizes"));
                window.center();
                self.ivars().sizes_window.replace(Some(window.clone()));
                window
            });
            window.setContentView(Some(&self.sizes_panel()));
            window.makeKeyAndOrderFront(None);
        }

        fn sizes_panel(&self) -> Retained<NSScrollView> {
            let mtm = self.mtm();
            let page = flip(mtm, rect(0.0, 0.0, 500.0, 10.0));
            let mut fields = Vec::new();
            let mut y = 16.0;
            let note = |page: &NSView, text: &str, y: f64| {
                let note = label(mtm, text, &system(12.0), &hex(RED), 20.0, y);
                name_it(&note, "Sizes panel error");
                page.addSubview(&note);
            };
            let json = sizes_path()
                .ok_or_else(|| "Could not find sizes.json".to_string())
                .and_then(|p| std::fs::read_to_string(&p).map_err(|e| e.to_string()))
                .and_then(|t| {
                    serde_json::from_str::<serde_json::Value>(&t).map_err(|e| e.to_string())
                });
            match json {
                Err(error) => {
                    note(&page, &error, y);
                    y += 30.0;
                }
                Ok(json) => {
                    let sections = json.as_object().into_iter().flatten();
                    for (section, buttons) in sections {
                        page.addSubview(&label(mtm, section, &semibold(13.0), &hex(INK), 20.0, y));
                        for (i, key) in ["width", "height", "icon"].iter().enumerate() {
                            let x = 260.0 + i as f64 * 76.0;
                            page.addSubview(&label(mtm, key, &system(11.0), &dim(), x, y + 2.0));
                        }
                        y += 26.0;
                        let buttons = buttons.as_object().into_iter().flatten();
                        for (name, entry) in buttons {
                            page.addSubview(&label(
                                mtm,
                                name,
                                &system(12.0),
                                &hex(INK),
                                32.0,
                                y + 3.0,
                            ));
                            for (i, key) in ["width", "height", "icon"].iter().enumerate() {
                                let Some(value) = entry.get(*key) else {
                                    continue;
                                };
                                let text =
                                    value.as_f64().map(|n| n.to_string()).unwrap_or_default();
                                let field = NSTextField::initWithFrame(
                                    NSTextField::alloc(mtm),
                                    rect(260.0 + i as f64 * 76.0, y, 64.0, 22.0),
                                );
                                field.setStringValue(&ns(&text));
                                field.setPlaceholderString(Some(&ns("auto")));
                                name_it(&field, &format!("{section} / {name} / {key}"));
                                unsafe {
                                    field.setTarget(Some(self.target()));
                                    field.setAction(Some(sel!(sizeEdited:)));
                                }
                                page.addSubview(&field);
                                let at = (section.clone(), name.clone(), key.to_string());
                                fields.push((field, at));
                            }
                            y += 30.0;
                        }
                        y += 12.0;
                    }
                }
            }
            self.ivars().size_fields.replace(fields);
            page.setFrameSize(NSSize::new(500.0, y));
            scroll(mtm, rect(0.0, 0.0, 520.0, 640.0), &page)
        }

        // An empty field writes null; anything that is not a number above 0 is not saved.
        fn save_size(&self, sender: &NSTextField) {
            let at = self
                .ivars()
                .size_fields
                .borrow()
                .iter()
                .find(|(f, _)| std::ptr::eq(&**f, sender))
                .map(|(_, at)| at.clone());
            let Some(at) = at else {
                return;
            };
            let text = sender.stringValue().to_string();
            let text = text.trim();
            let value = match text {
                "" => Some(None),
                _ => text.parse::<f64>().ok().filter(|n| *n > 0.0).map(Some),
            };
            let saved = value
                .ok_or(format!(
                    "{} / {} / {}: type a number above 0, or leave it empty",
                    at.0, at.1, at.2
                ))
                .and_then(|v| {
                    let path = sizes_path().ok_or("Could not find sizes.json")?;
                    write_size(&path, &at, v)
                });
            let color = if saved.is_ok() {
                NSColor::textColor()
            } else {
                hex(RED)
            };
            sender.setTextColor(Some(&color));
            if let Err(error) = saved {
                eprintln!("{error}");
            }
        }

        fn segmented(&self, labels: &[&str], action: Sel) -> Retained<NSSegmentedControl> {
            let labels: Vec<_> = labels.iter().map(|l| ns(l)).collect();
            let control = unsafe {
                NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
                    &NSArray::from_retained_slice(&labels),
                    NSSegmentSwitchTracking::SelectOne,
                    Some(self.target()),
                    Some(action),
                    self.mtm(),
                )
            };
            control.setSegmentStyle(NSSegmentStyle::Automatic);
            control.setSelectedSegment(0);
            control.sizeToFit();
            control
        }

        fn show_rail(&self, animate: bool) {
            let ivars = self.ivars();
            let pick = ivars.rail_sel.get();
            let buttons = ivars.rail_buttons.borrow();
            let to = buttons[pick].frame();
            if let Some(mark) = ivars.rail_mark.borrow().as_ref() {
                if animate {
                    slide(mark, to);
                } else {
                    mark.setFrame(to);
                }
            }
            for (i, b) in buttons.iter().enumerate() {
                let color = if i == pick { hex(ACC) } else { dim() };
                b.setContentTintColor(Some(&color));
                name_it(
                    b,
                    &format!("{}{}", RAIL[i].1, if i == pick { ", selected" } else { "" }),
                );
            }
        }

        fn show_segment(&self, pick: usize, animate: bool) {
            let ivars = self.ivars();
            let buttons = ivars.seg_buttons.borrow();
            for (i, b) in buttons.iter().enumerate() {
                let on = i == pick;
                b.setFont(Some(&*if on { semibold(12.0) } else { system(12.0) }));
                b.setContentTintColor(Some(&*if on { hex(INK) } else { dim() }));
            }
            if let Some(mark) = ivars.seg_mark.borrow().as_ref() {
                let to = buttons[pick].frame();
                if animate {
                    slide(mark, to);
                } else {
                    mark.setFrame(to);
                }
            }
        }

        fn title_window(&self) {
            let mtm = self.mtm();
            if let Some(old) = self.ivars().title_window.take() {
                old.close();
            }
            let (w, h) = (560.0, 340.0);
            let window = unsafe {
                NSWindow::initWithContentRect_styleMask_backing_defer(
                    NSWindow::alloc(mtm),
                    rect(0.0, 0.0, w, h),
                    NSWindowStyleMask::Titled
                        | NSWindowStyleMask::Closable
                        | NSWindowStyleMask::Miniaturizable
                        | NSWindowStyleMask::Resizable
                        | NSWindowStyleMask::FullSizeContentView,
                    NSBackingStoreType::Buffered,
                    false,
                )
            };
            unsafe { window.setReleasedWhenClosed(false) };
            window.setTitle(&ns("fixture: claude — claude"));
            window.setTitlebarAppearsTransparent(true);
            window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
            window.setBackgroundColor(Some(&hex(TERM)));
            let content = flip(mtm, rect(0.0, 0.0, w, h));
            window.setContentView(Some(&content));
            let strip = Strip::new(mtm, rect(0.0, 0.0, w, 32.0));
            strip.setAutoresizingMask(
                NSAutoresizingMaskOptions::ViewWidthSizable
                    | NSAutoresizingMaskOptions::ViewMaxYMargin,
            );
            content.addSubview(&strip);
            let body = "Terminal window, background #0E0E10.\n\n\
                        The title bar is hidden. Move the pointer over the top 32 pt\n\
                        to show the title. The window buttons always show.";
            let text = label(mtm, body, &mono(12.0, false), &hex(TERM_INK), 20.0, 56.0);
            content.addSubview(&text);
            window.center();
            window.makeKeyAndOrderFront(None);
            self.ivars().title_window.replace(Some(window));
        }

        fn native_toolbar_item(&self, id: &NSString) -> Option<Retained<NSToolbarItem>> {
            let mtm = self.mtm();
            let key = id.to_string();
            if key == "layout" {
                let titles = NSArray::from_retained_slice(&[ns("Inline"), ns("Side by side")]);
                let group = unsafe {
                    NSToolbarItemGroup::groupWithItemIdentifier_titles_selectionMode_labels_target_action(
                        id,
                        &titles,
                        NSToolbarItemGroupSelectionMode::SelectOne,
                        None,
                        Some(self.target()),
                        Some(sel!(noop:)),
                        mtm,
                    )
                };
                group.setSelectedIndex(0);
                group.setLabel(&ns("Diff layout"));
                return Some(Retained::into_super(group));
            }
            if key == "search" {
                let item = NSSearchToolbarItem::initWithItemIdentifier(
                    NSSearchToolbarItem::alloc(mtm),
                    id,
                );
                return Some(Retained::into_super(item));
            }
            let (name, title) = match key.as_str() {
                "stop" => ("stop.circle", "Stop"),
                "restart" => ("arrow.clockwise", "Restart"),
                "task" => ("sparkles", "claude"),
                "arrange" => ("rectangle.split.3x1", "Arrange"),
                "newterm" => ("plus.rectangle", "New Terminal"),
                "refresh" => ("arrow.clockwise", "Refresh"),
                "pull" => ("arrow.down", "Pull"),
                "push" => ("arrow.up", "Push"),
                "float" => ("pin", "Float"),
                _ => return None,
            };
            let item = NSToolbarItem::initWithItemIdentifier(NSToolbarItem::alloc(mtm), id);
            item.setLabel(&ns(title));
            item.setToolTip(Some(&ns(title)));
            item.setImage(Some(&plain_symbol(name)));
            item.setBordered(true);
            unsafe {
                item.setTarget(Some(self.target()));
                item.setAction(Some(sel!(noop:)));
            }
            Some(item)
        }

        fn ids_for(&self, toolbar: &NSToolbar) -> Retained<NSArray<NSString>> {
            match toolbar.identifier().to_string().as_str() {
                MEASURE => NSArray::from_retained_slice(&[ns("task")]),
                OURS => our_toolbar_ids(),
                _ => toolbar_ids(),
            }
        }

        fn our_display_mode(&self) -> NSToolbarDisplayMode {
            if self.ivars().toolbar_text.get() {
                NSToolbarDisplayMode::IconAndLabel
            } else {
                NSToolbarDisplayMode::IconOnly
            }
        }

        // The measuring toolbar keeps the native claude item, so #3 still gets the native size.
        fn our_toolbar_item(
            &self,
            id: &NSString,
            measure: bool,
        ) -> Option<Retained<NSToolbarItem>> {
            if let Some(parts) = id.to_string().strip_prefix(GROUP) {
                return Some(self.group_item(id, parts));
            }
            let (icon, title, color) = self.shown_entry(&id.to_string())?;
            let item = NSToolbarItem::initWithItemIdentifier(NSToolbarItem::alloc(self.mtm()), id);
            item.setLabel(&ns(title));
            item.setToolTip(Some(&ns(title)));
            let size = self.size("toolbar", title);
            let image = demo_icon_at(icon, color, size.icon.unwrap_or(ICON));
            if title == "claude" && !measure {
                item.setView(Some(&self.claude_view(&image, size)));
                return Some(item);
            }
            item.setImage(Some(&image));
            item.setBordered(true);
            let action = if id.to_string() == "stop" {
                sel!(toggleRun:)
            } else {
                sel!(noop:)
            };
            unsafe {
                item.setTarget(Some(self.target()));
                item.setAction(Some(action));
            }
            Some(item)
        }

        // Stop shows as Start while stopped, wherever it sits.
        fn shown_entry(&self, id: &str) -> Option<(&'static str, &'static str, Option<u32>)> {
            toolbar_entry(if id == "stop" && self.ivars().stopped.get() {
                "start"
            } else {
                id
            })
        }

        // A segment is not its own view, so its image's description is the name System Events reads.
        fn segment_icon(&self, id: &str) -> Retained<NSImage> {
            let (icon, title, color) = self.shown_entry(id).expect("a group holds toolbar entries");
            let side = self.size("toolbar", title).icon.unwrap_or(ICON);
            let image = demo_icon_at(icon, color, side);
            image.setAccessibilityDescription(Some(&ns(title)));
            image
        }

        fn group_item(&self, id: &NSString, parts: &str) -> Retained<NSToolbarItem> {
            let parts: Vec<&str> = parts.split('+').collect();
            let images: Vec<_> = parts.iter().map(|p| self.segment_icon(p)).collect();
            let control = unsafe {
                NSSegmentedControl::segmentedControlWithImages_trackingMode_target_action(
                    &NSArray::from_retained_slice(&images),
                    NSSegmentSwitchTracking::Momentary,
                    Some(self.target()),
                    Some(sel!(groupPick:)),
                    self.mtm(),
                )
            };
            let mut titles = Vec::new();
            for (i, part) in parts.iter().enumerate() {
                let (_, title, _) = self
                    .shown_entry(part)
                    .expect("a group holds toolbar entries");
                control.setToolTip_forSegment(Some(&ns(title)), i as NSInteger);
                titles.push(title);
            }
            let label = titles.join(" | ");
            name_it(&control, &label);
            let item = NSToolbarItem::initWithItemIdentifier(NSToolbarItem::alloc(self.mtm()), id);
            item.setLabel(&ns(&label));
            item.setView(Some(&control));
            item
        }

        // Items with no space between them become one segmented control, run by run from the end.
        fn group_toolbar(&self, toolbar: &NSToolbar) {
            let ids: Vec<String> = toolbar
                .items()
                .iter()
                .map(|i| i.itemIdentifier().to_string())
                .collect();
            let mut runs = Vec::new();
            let mut start = 0;
            for i in 0..=ids.len() {
                if i < ids.len() && toolbar_entry(&ids[i]).is_some() {
                    continue;
                }
                if i - start > 1 {
                    runs.push((start, ids[start..i].join("+")));
                }
                start = i + 1;
            }
            for (start, joined) in runs.into_iter().rev() {
                for _ in joined.split('+') {
                    toolbar.removeItemAtIndex(start as NSInteger);
                }
                toolbar.insertItemWithItemIdentifier_atIndex(
                    &ns(&format!("{GROUP}{joined}")),
                    start as NSInteger,
                );
            }
        }

        fn ungroup_toolbar(&self, toolbar: &NSToolbar) {
            let ids: Vec<String> = toolbar
                .items()
                .iter()
                .map(|i| i.itemIdentifier().to_string())
                .collect();
            for (i, id) in ids.iter().enumerate().rev() {
                let Some(parts) = id.strip_prefix(GROUP) else {
                    continue;
                };
                toolbar.removeItemAtIndex(i as NSInteger);
                for (k, part) in parts.split('+').enumerate() {
                    toolbar.insertItemWithItemIdentifier_atIndex(&ns(part), (i + k) as NSInteger);
                }
            }
        }

        fn claude_view(&self, image: &NSImage, size: Size) -> Retained<Flip> {
            let mtm = self.mtm();
            let (status, dot) = STATUS[self.ivars().claude_status.get()];
            let (w, h) = (size.width.unwrap_or(36.0), size.height.unwrap_or(36.0));
            let side = size.icon.unwrap_or(ICON);
            let view = flip(mtm, rect(0.0, 0.0, w, h));
            let b = unsafe {
                NSButton::buttonWithImage_target_action(
                    image,
                    Some(self.target()),
                    Some(sel!(noop:)),
                    mtm,
                )
            };
            b.setBordered(false);
            b.setFrame(rect(0.0, 0.0, w, h));
            let tip = format!("claude, {}", status.to_lowercase());
            b.setToolTip(Some(&ns(&tip)));
            name_it(&b, &tip);
            view.addSubview(&b);
            if let Some(color) = dot {
                // The dot's center sits on the centered logo's bottom-right corner.
                let corner = rect((w + side) / 2.0 - 4.0, (h + side) / 2.0 - 4.0, 8.0, 8.0);
                view.addSubview(&glass_dot(mtm, corner, color));
            }
            view
        }

        fn our_toolbar(&self) -> Retained<NSToolbar> {
            let toolbar = NSToolbar::initWithIdentifier(NSToolbar::alloc(self.mtm()), &ns(OURS));
            toolbar.setDelegate(Some(ProtocolObject::from_ref(self)));
            toolbar.setDisplayMode(self.our_display_mode());
            toolbar.setAllowsUserCustomization(true);
            toolbar
        }

        fn native_window(&self) {
            let mtm = self.mtm();
            if let Some(old) = self.ivars().native_window.take() {
                old.close();
            }
            let table = NSTableView::new(mtm);
            let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns("name"));
            table.addTableColumn(&column);
            table.setHeaderView(None);
            table.setStyle(NSTableViewStyle::SourceList);
            table.setColumnAutoresizingStyle(
                NSTableViewColumnAutoresizingStyle::FirstColumnOnlyAutoresizingStyle,
            );
            unsafe {
                table.setDataSource(Some(ProtocolObject::from_ref(self)));
                table.setDelegate(Some(ProtocolObject::from_ref(self)));
            }
            name_it(&table, "Sidebar");
            let list = NSScrollView::new(mtm);
            list.setDocumentView(Some(&table));
            list.setDrawsBackground(false);
            let side = NSViewController::new(mtm);
            side.setView(&list);
            let side_item = NSSplitViewItem::sidebarWithViewController(&side);
            side_item.setMinimumThickness(180.0);

            let body = flip(mtm, rect(0.0, 0.0, 640.0, 520.0));
            let text = "A real macOS 26 window: unified toolbar, sidebar,\n\
                        grouped toolbar items, a segmented group and search.\n\
                        Nothing here is custom. Compare it with page 1.";
            body.addSubview(&label(
                mtm,
                text,
                &system(13.0),
                &NSColor::secondaryLabelColor(),
                24.0,
                80.0,
            ));
            let main = NSViewController::new(mtm);
            main.setView(&body);

            let split = NSSplitViewController::new(mtm);
            split.addSplitViewItem(&side_item);
            split.addSplitViewItem(&NSSplitViewItem::splitViewItemWithViewController(&main));

            let window = unsafe {
                NSWindow::initWithContentRect_styleMask_backing_defer(
                    NSWindow::alloc(mtm),
                    rect(0.0, 0.0, 900.0, 560.0),
                    NSWindowStyleMask::Titled
                        | NSWindowStyleMask::Closable
                        | NSWindowStyleMask::Miniaturizable
                        | NSWindowStyleMask::Resizable
                        | NSWindowStyleMask::FullSizeContentView,
                    NSBackingStoreType::Buffered,
                    false,
                )
            };
            unsafe { window.setReleasedWhenClosed(false) };
            window.setTitle(&ns("Native macOS window"));
            window.setContentViewController(Some(&split));
            window.setContentSize(NSSize::new(900.0, 560.0));
            let toolbar = NSToolbar::initWithIdentifier(NSToolbar::alloc(mtm), &ns("native"));
            toolbar.setDelegate(Some(ProtocolObject::from_ref(self)));
            toolbar.setDisplayMode(NSToolbarDisplayMode(self.ivars().native_mode.get()));
            window.setToolbar(Some(&toolbar));
            window.setToolbarStyle(NSWindowToolbarStyle::Unified);
            table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(0), false);
            window.center();
            window.makeKeyAndOrderFront(None);
            self.ivars().native_window.replace(Some(window));
        }

        fn push(
            &self,
            title: &str,
            bezel: NSBezelStyle,
            size: NSControlSize,
        ) -> Retained<NSButton> {
            let b = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &ns(title),
                    Some(self.target()),
                    Some(sel!(noop:)),
                    self.mtm(),
                )
            };
            b.setBezelStyle(bezel);
            b.setControlSize(size);
            b.sizeToFit();
            b
        }

        fn copy_button(&self, name: &str, color: &NSColor, x: f64, y: f64) -> Retained<NSButton> {
            let b = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &ns(name),
                    Some(self.target()),
                    Some(sel!(copySymbol:)),
                    self.mtm(),
                )
            };
            b.setBordered(false);
            b.setFont(Some(&mono(11.0, false)));
            b.setContentTintColor(Some(color));
            b.setImage(icon_symbol("doc.on.doc", 10.0).as_deref());
            b.setImagePosition(NSCellImagePosition::ImageTrailing);
            b.setToolTip(Some(&ns("Click to copy")));
            name_it(&b, &format!("Copy {name}"));
            b.sizeToFit();
            b.setFrameOrigin(NSPoint::new(x, y));
            b
        }

        // The symbol name under an icon; clicking it copies the name.
        fn name_button(&self, name: &str) -> Retained<NSButton> {
            let b = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &ns("…"),
                    Some(self.target()),
                    Some(sel!(copySymbol:)),
                    self.mtm(),
                )
            };
            b.setBordered(false);
            b.setFont(Some(&system(9.0)));
            b.setContentTintColor(Some(&dim()));
            b.setImage(icon_symbol("doc.on.doc", 10.0).as_deref());
            b.setImagePosition(NSCellImagePosition::ImageTrailing);
            b.setToolTip(Some(&ns("Click to copy")));
            name_it(&b, &format!("{name} symbol"));
            b
        }

        fn native_icon(&self, name: &str, title: &str) -> Retained<NSButton> {
            let b = unsafe {
                NSButton::buttonWithImage_target_action(
                    &plain_symbol(name),
                    Some(self.target()),
                    Some(sel!(noop:)),
                    self.mtm(),
                )
            };
            b.setBezelStyle(NSBezelStyle::Glass);
            b.setToolTip(Some(&ns(title)));
            name_it(&b, title);
            b
        }

        fn native_text(&self, title: &str, image: Option<&str>) -> Retained<NSButton> {
            let b = self.push(title, NSBezelStyle::Glass, NSControlSize::Regular);
            if let Some(name) = image {
                b.setImage(Some(&plain_symbol(name)));
                b.setImagePosition(NSCellImagePosition::ImageLeading);
                b.sizeToFit();
            }
            b
        }

        fn native_page(&self) -> Retained<Flip> {
            let mtm = self.mtm();
            let page = flip(mtm, rect(0.0, 0.0, PAGE_W, 10.0));
            let mut y = 20.0;
            let small = |text: &str| label(mtm, text, &system(11.0), &dim(), 0.0, 0.0);
            let button = |title: &str, action: Sel| unsafe {
                NSButton::buttonWithTitle_target_action(
                    &ns(title),
                    Some(self.target()),
                    Some(action),
                    mtm,
                )
            };

            y = self.heading(&page, y, "1 · Rail and 2 · Toolbar capsules", "Native: a sidebar list and a unified toolbar with all our toolbar items, in a real window.");
            let open = button("Open native window", sel!(openNativeWindow:));
            let modes = self.segmented(&["Icon Only", "Icon and Text"], sel!(nativeToolbarMode:));
            modes.setSelectedSegment(0);
            name_it(&modes, "Native toolbar mode");
            y = place(&page, y, &[&open, &modes]) + 20.0;

            y = self.heading(&page, y, "3 · Glass icon groups", "A: native glass icon buttons. B: the same icons as native segmented controls, the macOS way to group buttons.");
            let groups: [&[(&str, &str)]; 4] = [
                &[
                    ("doc.badge.plus", "New file"),
                    ("folder.badge.plus", "New folder"),
                    ("rectangle.compress.vertical", "Collapse folders"),
                ],
                &[
                    ("doc.on.doc", "Copy URL"),
                    ("arrow.up.right.square", "Open in browser"),
                ],
                &[("pencil", "Edit tasks.toml")],
                &[("doc.text", "Open file")],
            ];
            let mut views: Vec<Retained<NSView>> = Vec::new();
            for group in groups {
                for (name, title) in group {
                    views.push(Retained::into_super(Retained::into_super(
                        self.native_icon(name, title),
                    )));
                }
                views.push(Retained::into_super(flip(mtm, rect(0.0, 0.0, 10.0, 1.0))));
            }
            let refs: Vec<&NSView> = views.iter().map(|v| &**v).collect();
            y = place(&page, y, &refs);
            let mut views: Vec<Retained<NSView>> = Vec::new();
            for group in groups {
                let images: Vec<_> = group.iter().map(|(name, _)| plain_symbol(name)).collect();
                let control = unsafe {
                    NSSegmentedControl::segmentedControlWithImages_trackingMode_target_action(
                        &NSArray::from_retained_slice(&images),
                        NSSegmentSwitchTracking::Momentary,
                        Some(self.target()),
                        Some(sel!(noop:)),
                        mtm,
                    )
                };
                for (i, (_, title)) in group.iter().enumerate() {
                    control.setToolTip_forSegment(Some(&ns(title)), i as NSInteger);
                }
                let names: Vec<&str> = group.iter().map(|(_, title)| *title).collect();
                name_it(&control, &names.join(", "));
                views.push(Retained::into_super(Retained::into_super(control)));
            }
            let refs: Vec<&NSView> = views.iter().map(|v| &**v).collect();
            y = place(&page, y, &refs) + 20.0;

            y = self.heading(
                &page,
                y,
                "4 · Glass text buttons",
                "Native glass buttons at the default size. Start uses the native prominent style.",
            );
            let start = self.native_text("Start", Some("play.circle.fill"));
            start.setTintProminence(NSTintProminence::Primary);
            y = place(
                &page,
                y,
                &[
                    &self.native_text("Open", None),
                    &self.native_text("Show", None),
                    &self.native_text("New terminal", Some("plus")),
                    &self.native_text("Open Project…", None),
                    &start,
                ],
            ) + 20.0;

            y = self.heading(&page, y, "5 · Inline / Side by side", "Native segmented control at the default style. The native window also has it as a toolbar group.");
            let layout = self.segmented(&["Inline", "Side by side"], sel!(noop:));
            name_it(&layout, "Diff layout");
            y = place(&page, y, &[&layout]);
            let mut views: Vec<Retained<NSView>> = Vec::new();
            for (name, style) in [
                ("Rounded", NSSegmentStyle::Rounded),
                ("Separated", NSSegmentStyle::Separated),
                ("Capsule", NSSegmentStyle::Capsule),
            ] {
                let control = self.segmented(&["Inline", "Side by side"], sel!(noop:));
                control.setSegmentStyle(style);
                name_it(&control, &format!("Diff layout ({name})"));
                views.push(Retained::into_super(Retained::into_super(small(name))));
                views.push(Retained::into_super(Retained::into_super(control)));
            }
            let refs: Vec<&NSView> = views.iter().map(|v| &**v).collect();
            y = place(&page, y, &refs) + 20.0;

            y = self.heading(&page, y, "6 · Toasts", "macOS has no toast control. The closest native parts are a popover and an alert sheet.");
            let pop = button("Show popover", sel!(showPopover:));
            let sheet = button("Show sheet", sel!(showSheet:));
            y = place(&page, y, &[&pop, &sheet]) + 20.0;

            y = self.heading(
                &page,
                y,
                "7 · Status dots and pills",
                "macOS has no status dot or pill control, so there is no native example.",
            );
            y = self.heading(&page, y, "8 · Window with a hidden title bar", "Native: a transparent title bar with the title hidden, which is what our window uses.");
            y += 10.0;

            y = self.heading(&page, y, "More · Push buttons", "Mini, small, regular and large. The default button is blue. Right-click Delete for a context menu.");
            let mut delete = None;
            for size in [
                NSControlSize::Mini,
                NSControlSize::Small,
                NSControlSize::Regular,
                NSControlSize::Large,
            ] {
                let cancel = self.push("Cancel", NSBezelStyle::Push, size);
                let ok = self.push("Open", NSBezelStyle::Push, size);
                ok.setKeyEquivalent(&ns("\r"));
                let del = self.push("Delete", NSBezelStyle::Push, size);
                del.setHasDestructiveAction(true);
                y = place(&page, y, &[&cancel, &ok, &del]);
                delete = Some(del);
            }
            y += 20.0;
            if let Some(context) = delete {
                let menu = NSMenu::new(mtm);
                for title in ["Copy path", "Reveal in Finder", "Open in Terminal"] {
                    let item = unsafe {
                        NSMenuItem::initWithTitle_action_keyEquivalent(
                            NSMenuItem::alloc(mtm),
                            &ns(title),
                            Some(sel!(noop:)),
                            &ns(""),
                        )
                    };
                    unsafe { item.setTarget(Some(self.target())) };
                    menu.addItem(&item);
                }
                unsafe { context.setMenu(Some(&menu)) };
            }

            y = self.heading(
                &page,
                y,
                "More · Fields and menus",
                "Search field, text field, pop-up button, pull-down menu and combo box.",
            );
            let search = NSSearchField::initWithFrame(
                NSSearchField::alloc(mtm),
                rect(0.0, 0.0, 200.0, 28.0),
            );
            search.setPlaceholderString(Some(&ns("Search files")));
            name_it(&search, "Search files");
            let field =
                NSTextField::initWithFrame(NSTextField::alloc(mtm), rect(0.0, 0.0, 160.0, 24.0));
            field.setPlaceholderString(Some(&ns("Project name")));
            name_it(&field, "Project name");
            let popup = NSPopUpButton::initWithFrame_pullsDown(
                NSPopUpButton::alloc(mtm),
                NSRect::ZERO,
                false,
            );
            popup.addItemsWithTitles(&NSArray::from_retained_slice(&[
                ns("main"),
                ns("v2-m0-glass-spike"),
                ns("feature/rail"),
            ]));
            popup.sizeToFit();
            name_it(&popup, "Branch");
            let pulldown = NSPopUpButton::initWithFrame_pullsDown(
                NSPopUpButton::alloc(mtm),
                NSRect::ZERO,
                true,
            );
            pulldown.addItemsWithTitles(&NSArray::from_retained_slice(&[
                ns("Actions"),
                ns("Restart"),
                ns("Rebuild"),
                ns("Stop"),
            ]));
            pulldown.sizeToFit();
            name_it(&pulldown, "Actions");
            let combo =
                NSComboBox::initWithFrame(NSComboBox::alloc(mtm), rect(0.0, 0.0, 140.0, 26.0));
            for value in ["3000", "5173", "8080"] {
                unsafe { combo.addItemWithObjectValue(&ns(value)) };
            }
            combo.setPlaceholderString(Some(&ns("Port")));
            name_it(&combo, "Port");
            y = place(&page, y, &[&search, &field, &popup, &pulldown, &combo]) + 20.0;

            y = self.heading(
                &page,
                y,
                "More · Toggles and values",
                "Switch, checkbox, radio buttons, sliders, stepper and progress.",
            );
            let switch = NSSwitch::new(mtm);
            switch.setFrameSize(switch.fittingSize());
            unsafe {
                switch.setTarget(Some(self.target()));
                switch.setAction(Some(sel!(noop:)));
            }
            name_it(&switch, "Float window");
            let check = unsafe {
                NSButton::checkboxWithTitle_target_action(
                    &ns("Open on start"),
                    Some(self.target()),
                    Some(sel!(noop:)),
                    mtm,
                )
            };
            let radio_a = unsafe {
                NSButton::radioButtonWithTitle_target_action(
                    &ns("Inline"),
                    Some(self.target()),
                    Some(sel!(noop:)),
                    mtm,
                )
            };
            radio_a.setState(1);
            let radio_b = unsafe {
                NSButton::radioButtonWithTitle_target_action(
                    &ns("Side by side"),
                    Some(self.target()),
                    Some(sel!(noop:)),
                    mtm,
                )
            };
            y = place(&page, y, &[&switch, &check, &radio_a, &radio_b]);
            let slider = unsafe {
                NSSlider::sliderWithValue_minValue_maxValue_target_action(
                    40.0,
                    0.0,
                    100.0,
                    Some(self.target()),
                    Some(sel!(noop:)),
                    mtm,
                )
            };
            slider.setFrameSize(NSSize::new(160.0, slider.frame().size.height));
            name_it(&slider, "Font size");
            let ticks = unsafe {
                NSSlider::sliderWithValue_minValue_maxValue_target_action(
                    2.0,
                    0.0,
                    4.0,
                    Some(self.target()),
                    Some(sel!(noop:)),
                    mtm,
                )
            };
            ticks.setNumberOfTickMarks(5);
            ticks.setAllowsTickMarkValuesOnly(true);
            ticks.setFrameSize(NSSize::new(160.0, ticks.fittingSize().height));
            name_it(&ticks, "Columns");
            let stepper = NSStepper::new(mtm);
            stepper.sizeToFit();
            name_it(&stepper, "Count");
            let bar = NSProgressIndicator::initWithFrame(
                NSProgressIndicator::alloc(mtm),
                rect(0.0, 0.0, 160.0, 20.0),
            );
            bar.setStyle(NSProgressIndicatorStyle::Bar);
            bar.setIndeterminate(false);
            bar.setDoubleValue(60.0);
            name_it(&bar, "Build progress");
            y = place(&page, y, &[&slider, &ticks, &stepper, &bar]) + 20.0;

            page.setFrameSize(NSSize::new(PAGE_W, y + 40.0));
            page
        }

        fn parts_page(&self) -> Retained<Flip> {
            let mtm = self.mtm();
            let page = flip(mtm, rect(0.0, 0.0, PAGE_W, 10.0));
            let mut y = 20.0;
            self.ivars().colored_icons.borrow_mut().clear();
            self.ivars().white_titles.borrow_mut().clear();
            if let Some(error) = self.ivars().sizes_error.borrow().as_deref() {
                let note = label(mtm, error, &system(12.0), &hex(RED), LEFT, y);
                name_it(&note, "sizes.json error");
                page.addSubview(&note);
                y += 30.0;
            }
            let edit = self.glass_button("Edit sizes", None, None);
            unsafe { edit.setAction(Some(sel!(openSizes:))) };
            edit.setFrameOrigin(NSPoint::new(LEFT, y));
            page.addSubview(&edit);
            y += edit.frame().size.height + 24.0;

            y = self.heading(
                &page,
                y,
                "Glass buttons",
                "Regular buttons are 36 pt tall and as wide as their content. Icon buttons are 36 × 36 pt.",
            );
            y = self.button_styles(&page, y);

            y = self.heading(
                &page,
                y,
                "3 · Glass icon groups",
                "Every icon the demo has, as a bold SF Symbol (claude is the real Claude logo), in a glass button the size macOS gives the claude toolbar item.",
            );
            y = self.icon_groups(&page, y);

            y = self.heading(
                &page,
                y,
                "1 · Rail",
                "Click an icon: the glass bubble slides to it.",
            );
            y = self.rail(&page, y);

            y = self.heading(
                &page,
                y,
                "2 · Toolbar capsules",
                "Switch the toolbar at the top of this window between Icon Only and Icon and Text, and pick the claude item's status.",
            );
            y = self.toolbar_section(&page, y);

            y = self.heading(
                &page,
                y,
                "4 · Glass text buttons",
                "Regular size, as in macOS 26 toolbars. Start is tinted blue.",
            );
            y = self.text_buttons(&page, y);

            y = self.heading(
                &page,
                y,
                "5 · Inline / Side by side",
                "Custom glass control whose selection slides.",
            );
            y = self.segments(&page, y);

            y = self.heading(&page, y, "6 · Toasts", "Ok, notice and error.");
            y = self.toasts(&page, y);

            y = self.heading(
                &page,
                y,
                "7 · Status dots and pills",
                "Running, working, stopped; terminal and port states.",
            );
            y = dots_and_pills(mtm, &page, y);

            y = self.heading(
                &page,
                y,
                "8 · Window with a hidden title bar",
                "Opens a terminal-style window. Hover its top edge to show the title.",
            );
            let open = self.glass_button(
                "Open window",
                Some(&|side| fit_icon(our_symbol("macwindow"), side, "macwindow")),
                None,
            );
            unsafe { open.setAction(Some(sel!(openTitleWindow:))) };
            open.setFrameOrigin(NSPoint::new(LEFT, y));
            page.addSubview(&open);
            y = self.size_under(&page, &open, "Open window") + 40.0;

            page.setFrameSize(NSSize::new(PAGE_W, y));
            page
        }

        fn heading(&self, page: &NSView, y: f64, title: &str, note: &str) -> f64 {
            let mtm = self.mtm();
            let t = label(mtm, title, &semibold(15.0), &hex(INK), LEFT, y);
            page.addSubview(&t);
            let n = label(mtm, note, &system(12.0), &dim(), LEFT, y + 22.0);
            page.addSubview(&n);
            y + 50.0
        }

        fn rail(&self, page: &NSView, y: f64) -> f64 {
            let mtm = self.mtm();
            let sizes: Vec<_> = RAIL.iter().map(|(_, t)| self.size("rail", t)).collect();
            let frames: Vec<_> = sizes
                .iter()
                .scan(8.0, |top, s| {
                    let (w, h) = (
                        s.width.unwrap_or(RAIL_BUTTON),
                        s.height.unwrap_or(RAIL_BUTTON),
                    );
                    let frame = rect(8.0, *top, w, h);
                    *top += h + 8.0;
                    Some(frame)
                })
                .collect();
            // The three labels sit beside each button, outside the rail, so each button is followed by a gap.
            let height = frames.iter().map(|f| f.size.height + 8.0).sum::<f64>() + 12.0;
            let widest = frames.iter().map(|f| f.size.width).fold(0.0, f64::max);
            let width = 8.0 + widest + 8.0;
            let (rail, content) = glass(mtm, rect(LEFT, y, width, height), 16.0, None);
            page.addSubview(&rail);

            let (mark, _) = glass(mtm, NSRect::ZERO, 8.0, None);
            content.addSubview(&mark);

            let mut buttons = Vec::new();
            for (i, (_, title)) in RAIL.iter().enumerate() {
                let frame = frames[i];
                let side = sizes[i].icon.unwrap_or(RAIL_ICON);
                let icon = demo_icon_at(&format!("Rail: {title}"), None, side);
                let b = self.icon_button(&icon, title, frame, &dim(), sel!(railPick:));
                b.setTag(i as isize);
                name_it(&b, title);
                content.addSubview(&b);
                let top = y + frame.origin.y;
                self.size_labels(
                    page,
                    &b,
                    title,
                    rect(LEFT + width + 8.0, top, 170.0, 12.0),
                    NSTextAlignment::Left,
                );
                buttons.push(b);
            }
            for (i, count, fill, ink) in [
                (1, "3", hex(AMBER), hex(BADGE_DARK)),
                (2, "2", rgba(GRAY, 0.6), hex(INK)),
                (3, "1", hex(GREEN), hex(BADGE_GREEN_INK)),
            ] {
                let f = buttons[i].frame();
                content.addSubview(&badge(
                    mtm,
                    count,
                    fill,
                    &ink,
                    f.origin.x + f.size.width + 2.0,
                    f.origin.y,
                ));
            }
            self.ivars().rail_buttons.replace(buttons);
            self.ivars().rail_mark.replace(Some(mark));
            self.show_rail(false);
            y + height + 36.0
        }

        fn toolbar_section(&self, page: &NSView, y: f64) -> f64 {
            let modes = self.segmented(&["Icon Only", "Icon and Text"], sel!(toolbarMode:));
            tall(&modes, self.size("segmented", "Toolbar show mode").height);
            modes.setFrameOrigin(NSPoint::new(LEFT, y));
            name_it(&modes, "Toolbar show mode");
            page.addSubview(&modes);
            let titles: Vec<&str> = STATUS.iter().map(|(title, _)| *title).collect();
            let status = self.segmented(&titles, sel!(claudeStatus:));
            tall(&status, self.size("segmented", "claude status").height);
            status.setFrameOrigin(NSPoint::new(LEFT + modes.frame().size.width + 24.0, y));
            status.setSelectedSegment(IDLE as isize);
            name_it(&status, "claude status");
            page.addSubview(&status);
            let measure = self.glass_button(
                "Measure now",
                Some(&|side| fit_icon(our_symbol("ruler"), side, "ruler")),
                None,
            );
            unsafe { measure.setAction(Some(sel!(measureNow:))) };
            name_it(&measure, "Measure now");
            let status_end = status.frame().origin.x + status.frame().size.width;
            measure.setFrameOrigin(NSPoint::new(status_end + 24.0, y));
            page.addSubview(&measure);
            let below = self.size_under(page, &measure, "Measure now");
            let top = below + 10.0;
            let note = label(self.mtm(), "", &system(12.0), &dim(), LEFT, top);
            note.setFrame(rect(LEFT, top, PAGE_W - 2.0 * LEFT, 17.0 * 16.0));
            name_it(&note, "toolbar sizes");
            page.addSubview(&note);
            self.ivars().toolbar_sizes.replace(Some(note.clone()));
            top + note.frame().size.height + 24.0
        }

        fn icon_groups(&self, page: &NSView, y: f64) -> f64 {
            let mtm = self.mtm();
            let Some(size) = self.claude_item_size() else {
                page.addSubview(&label(
                    mtm,
                    "Could not read the size of the claude toolbar item.",
                    &system(12.0),
                    &hex(RED),
                    LEFT,
                    y,
                ));
                return y + 40.0;
            };
            let rows = NSStackView::new(mtm);
            rows.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
            rows.setAlignment(NSLayoutAttribute::Leading);
            rows.setSpacing(16.0);
            let mut sizes = Vec::new();
            let mut colored = Vec::new();
            let container = ["Toolbar: Stop", "Toolbar: Start", "Toolbar: Restart"];
            let demo = |keep: bool| -> Vec<_> {
                DEMO_ICONS
                    .iter()
                    .filter(|(what, _, _)| container.contains(what) == keep)
                    .copied()
                    .collect()
            };
            let (first, rest) = (demo(true), demo(false));
            for line in std::iter::once(&first[..]).chain(rest.chunks(9)) {
                let row = NSStackView::new(mtm);
                row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
                row.setAlignment(NSLayoutAttribute::Top);
                row.setSpacing(14.0);
                for &(what, _, color) in line {
                    let own = self.size("icon_buttons", what);
                    let side = own.icon.unwrap_or(ICON);
                    let icon = demo_icon_at(what, color, side);
                    let b = unsafe {
                        NSButton::buttonWithTitle_target_action(
                            &ns(""),
                            Some(self.target()),
                            Some(sel!(noop:)),
                            mtm,
                        )
                    };
                    b.setImage(Some(&icon));
                    b.setImagePosition(NSCellImagePosition::ImageOnly);
                    b.setBezelStyle(NSBezelStyle::Glass);
                    b.setBorderShape(NSControlBorderShape::Capsule);
                    b.setControlSize(NSControlSize::ExtraLarge);
                    b.setImageScaling(NSImageScaling::ScaleNone);
                    b.widthAnchor()
                        .constraintEqualToConstant(own.width.unwrap_or(size.width))
                        .setActive(true);
                    b.heightAnchor()
                        .constraintEqualToConstant(own.height.unwrap_or(size.height))
                        .setActive(true);
                    b.setToolTip(Some(&ns(what)));
                    name_it(&b, what);
                    let size_label = label(mtm, "…", &system(9.0), &dim(), 0.0, 0.0);
                    name_it(&size_label, &format!("{what} drawn size"));
                    let button_label = label(mtm, "…", &system(9.0), &dim(), 0.0, 0.0);
                    name_it(&button_label, &format!("{what} button size"));
                    let symbol_label = self.name_button(what);
                    let item = NSStackView::new(mtm);
                    item.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
                    item.setAlignment(NSLayoutAttribute::CenterX);
                    item.setSpacing(6.0);
                    item.addArrangedSubview(&b);
                    item.addArrangedSubview(&size_label);
                    item.addArrangedSubview(&button_label);
                    item.addArrangedSubview(&symbol_label);
                    row.addArrangedSubview(&item);
                    if color.is_some() || symbol_of(what).is_empty() {
                        colored.push((b.clone(), icon, gray_icon_at(what, side)));
                    }
                    sizes.push((b, size_label, button_label, symbol_label));
                }
                rows.addArrangedSubview(&row);
            }
            rows.addArrangedSubview(&label(
                mtm,
                &format!("claude item: {} × {} pt", size.width, size.height),
                &system(12.0),
                &dim(),
                0.0,
                0.0,
            ));
            self.ivars().icon_sizes.borrow_mut().extend(sizes);
            self.ivars().colored_icons.borrow_mut().extend(colored);
            // Pinned by constraints so the stack grows when the size labels get longer text.
            rows.setTranslatesAutoresizingMaskIntoConstraints(false);
            page.addSubview(&rows);
            rows.leadingAnchor()
                .constraintEqualToAnchor_constant(&page.leadingAnchor(), LEFT)
                .setActive(true);
            rows.topAnchor()
                .constraintEqualToAnchor_constant(&page.topAnchor(), y)
                .setActive(true);
            y + rows.fittingSize().height + 26.0
        }

        fn show_colored_icons(&self, active: bool) {
            for (b, color, gray) in self.ivars().colored_icons.borrow().iter() {
                b.setImage(Some(if active { color } else { gray }));
            }
            for (b, text) in self.ivars().white_titles.borrow().iter() {
                white_title(b, text, active);
            }
        }

        // Wider than a rail button, so the text fits.
        fn size_under(&self, parent: &NSView, b: &Retained<NSButton>, name: &str) -> f64 {
            let f = b.frame();
            let w = f.size.width.max(44.0);
            let bottom = f.origin.y + f.size.height;
            let at = rect(f.origin.x + (f.size.width - w) / 2.0, bottom + 2.0, w, 12.0);
            self.size_labels(parent, b, name, at, NSTextAlignment::Center);
            bottom + 38.0
        }

        // `first` is the frame of the top label; the other two follow 12 pt apart.
        fn size_labels(
            &self,
            parent: &NSView,
            b: &Retained<NSButton>,
            name: &str,
            first: NSRect,
            align: NSTextAlignment,
        ) {
            let line = |i: f64| {
                let mut f = first;
                f.origin.y += 12.0 * i;
                f
            };
            let field = |i: f64, kind: &str| {
                let l = label(self.mtm(), "…", &system(9.0), &dim(), 0.0, 0.0);
                l.setFrame(line(i));
                l.setAlignment(align);
                name_it(&l, &format!("{name} {kind}"));
                parent.addSubview(&l);
                l
            };
            let (drawn, size) = (field(0.0, "drawn size"), field(1.0, "button size"));
            let symbol = self.name_button(name);
            symbol.setFrame(line(2.0));
            symbol.setAlignment(align);
            parent.addSubview(&symbol);
            self.ivars()
                .icon_sizes
                .borrow_mut()
                .push((b.clone(), drawn, size, symbol));
        }

        fn measure_icons(&self) {
            for (b, size_label, button_label, symbol_label) in
                self.ivars().icon_sizes.borrow().iter()
            {
                size_label.setStringValue(&ns(&drawn_text(b)));
                button_label.setStringValue(&ns(&button_text(b)));
                symbol_label.setTitle(&ns(&symbol_text(b)));
                // A left-aligned name keeps its copy icon right after the text, not at the frame's far edge.
                if symbol_label.alignment() == NSTextAlignment::Left {
                    symbol_label.sizeToFit();
                }
            }
        }

        // Reads the size macOS gives the claude item, from a real toolbar in a hidden window.
        fn claude_item_size(&self) -> Option<NSSize> {
            let mtm = self.mtm();
            let window = unsafe {
                NSWindow::initWithContentRect_styleMask_backing_defer(
                    NSWindow::alloc(mtm),
                    rect(-20000.0, -20000.0, 600.0, 200.0),
                    NSWindowStyleMask::Titled | NSWindowStyleMask::FullSizeContentView,
                    NSBackingStoreType::Buffered,
                    false,
                )
            };
            unsafe { window.setReleasedWhenClosed(false) };
            window.setAlphaValue(0.0);
            let toolbar = NSToolbar::initWithIdentifier(NSToolbar::alloc(mtm), &ns(MEASURE));
            toolbar.setDelegate(Some(ProtocolObject::from_ref(self)));
            toolbar.setDisplayMode(NSToolbarDisplayMode::IconOnly);
            window.setToolbar(Some(&toolbar));
            window.setToolbarStyle(NSWindowToolbarStyle::Unified);
            window.orderFrontRegardless();
            let frame = window
                .contentView()
                .and_then(|v| unsafe { v.superview() })
                .and_then(|root| {
                    root.layoutSubtreeIfNeeded();
                    let viewer =
                        find_view(&root, &|v| class_name(v).contains("ToolbarItemViewer"))?;
                    let button = find_view(&viewer, &|v| v.downcast_ref::<NSButton>().is_some());
                    Some(button.unwrap_or(viewer).frame().size)
                });
            window.close();
            frame
        }

        // Reads each item's icon, button and glass sizes from the laid-out main toolbar.
        fn measure_toolbar(&self) {
            self.measure_icons();
            let ivars = self.ivars();
            let (Some(note), Some(toolbar)) = (
                ivars.toolbar_sizes.borrow().clone(),
                ivars.main_toolbar.borrow().clone(),
            ) else {
                return;
            };
            let Some(root) = note
                .window()
                .and_then(|w| w.contentView())
                .and_then(|v| unsafe { v.superview() })
            else {
                return;
            };
            root.layoutSubtreeIfNeeded();
            let mut viewers = Vec::new();
            find_all(
                &root,
                &|v| class_name(v).contains("ToolbarItemViewer"),
                &mut viewers,
            );
            viewers.sort_by(|a, b| {
                let x = |v: &NSView| v.convertRect_toView(v.bounds(), None).origin.x;
                x(a).total_cmp(&x(b))
            });
            let items = toolbar.items();
            let size = |s: NSSize| format!("{} × {}", s.width, s.height);
            self.show_drawn_sizes(&items, &viewers);
            let text = if items.len() != viewers.len() {
                format!(
                    "Could not match toolbar items to their views: {} items, {} views.",
                    items.len(),
                    viewers.len()
                )
            } else {
                let mut lines = vec!["Toolbar sizes (pt): icon, button, glass".to_string()];
                for (item, viewer) in items.iter().zip(&viewers) {
                    let id = item.itemIdentifier().to_string();
                    if id.starts_with("NSToolbar") {
                        continue;
                    }
                    let name = item.label().to_string();
                    let button = find_view(viewer, &|v| v.downcast_ref::<NSButton>().is_some());
                    let icon = item.image().or_else(|| {
                        button
                            .as_ref()
                            .and_then(|b| b.downcast_ref::<NSButton>().and_then(|b| b.image()))
                    });
                    let mut glass = unsafe { viewer.superview() };
                    while let Some(v) = glass.clone() {
                        if class_name(&v).contains("Glass") || std::ptr::eq(&*v, &*root) {
                            break;
                        }
                        glass = unsafe { v.superview() };
                    }
                    let glass = glass
                        .filter(|v| !std::ptr::eq(&**v, &*root))
                        .map(|v| size(v.frame().size))
                        .unwrap_or_else(|| "not found".into());
                    lines.push(format!(
                        "{name}: icon {}, button {}, glass {glass}",
                        icon.map(|i| size(i.size()))
                            .unwrap_or_else(|| "none".into()),
                        size(
                            button
                                .map(|b| b.frame().size)
                                .unwrap_or(viewer.frame().size)
                        ),
                    ));
                }
                lines.join("\n")
            };
            note.setStringValue(&ns(&text));
        }

        // The size each toolbar icon is drawn at, which can differ from the image the item was given.
        fn show_drawn_sizes(&self, items: &NSArray<NSToolbarItem>, viewers: &[Retained<NSView>]) {
            let mtm = self.mtm();
            for old in self.ivars().drawn_sizes.take() {
                old.removeFromSuperview();
            }
            let Some(overlay) = self.ivars().overlay.borrow().clone() else {
                return;
            };
            if items.len() != viewers.len() {
                return;
            }
            let mut fields = Vec::new();
            let mut row = 0.0;
            for (item, viewer) in items.iter().zip(viewers) {
                if item.itemIdentifier().to_string().starts_with("NSToolbar") {
                    continue;
                }
                let Some(button) = find_view(viewer, &|v| v.downcast_ref::<NSButton>().is_some())
                else {
                    continue;
                };
                let name = item.label().to_string();
                let y = 4.0 + row * LIST_LINE;
                row += 1.0;
                let text = |s: &str, kind: Option<&str>| {
                    let l = label(mtm, s, &system(9.0), &dim(), 0.0, y);
                    if let Some(kind) = kind {
                        name_it(&l, &format!("{name} {kind}"));
                    }
                    Retained::into_super(Retained::into_super(l))
                };
                let symbol = self.name_button(&name);
                symbol.setTitle(&ns(&symbol_text(&button)));
                symbol.sizeToFit();
                let columns: [(Retained<NSView>, f64); 4] = [
                    (text(&name, None), 0.0),
                    (text(&drawn_text(&button), Some("drawn size")), 90.0),
                    (text(&button_text(&button), Some("button size")), 150.0),
                    (Retained::into_super(Retained::into_super(symbol)), 250.0),
                ];
                for (view, x) in columns {
                    view.setFrameOrigin(NSPoint::new(LEFT + x, y));
                    overlay.addSubview(&view);
                    fields.push(view);
                }
            }
            self.ivars().drawn_sizes.replace(fields);
        }

        fn make_toast(&self, i: usize, origin: NSPoint, live: bool) -> Toast {
            let mtm = self.mtm();
            let sizable = NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable;
            let (color, title, body, error) = TOASTS[i];
            let h = if error { 96.0 } else { 54.0 };
            let home = NSRect::new(origin, NSSize::new(300.0, h));
            let holder = flip(mtm, home);
            let (g, content) = glass(mtm, rect(0.0, 0.0, 300.0, h), 14.0, None);
            g.setAutoresizingMask(sizable);
            let band = edge(mtm, rect(0.0, 0.0, 300.0, h), hex(color), 14.0);
            band.setAutoresizingMask(sizable);
            content.addSubview(&band);
            let title_label = label(mtm, title, &semibold(13.0), &hex(INK), 30.0, 9.0);
            title_label.setSelectable(true);
            content.addSubview(&title_label);
            let font = if error {
                mono(11.0, false)
            } else {
                system(12.0)
            };
            let text = if error {
                first_lines(body, 2)
            } else {
                body.to_string()
            };
            let body_label = label(mtm, &text, &font, &dim(), 30.0, 28.0);
            body_label.setSelectable(true);
            content.addSubview(&body_label);
            if error && live {
                let b = unsafe {
                    NSButton::buttonWithTitle_target_action(
                        &ns(""),
                        Some(self.target()),
                        Some(sel!(toastMore:)),
                        mtm,
                    )
                };
                b.setBordered(false);
                b.setTag(i as isize);
                set_link_title(&b, "Show full error");
                b.setFrameOrigin(NSPoint::new(30.0, 68.0));
                content.addSubview(&b);
            } else if error {
                content.addSubview(&label(
                    mtm,
                    "Show full error",
                    &semibold(12.0),
                    &hex(ACC),
                    30.0,
                    68.0,
                ));
            }
            name_it(&g, &format!("Toast: {title}"));
            // Glass shapes in one container melt together when they touch.
            let container = NSGlassEffectContainerView::initWithFrame(
                NSGlassEffectContainerView::alloc(mtm),
                rect(0.0, 0.0, 300.0, h),
            );
            container.setAutoresizingMask(sizable);
            container.setSpacing(24.0);
            let inner = flip(mtm, rect(0.0, 0.0, 300.0, h));
            inner.setAutoresizingMask(sizable);
            let (dot, _) = glass(mtm, NSRect::ZERO, 18.0, None);
            dot.setAlphaValue(0.0);
            inner.addSubview(&g);
            inner.addSubview(&dot);
            container.setContentView(Some(&inner));
            holder.addSubview(&container);
            // Outside the toast's glass, so it sits on top as its own glass piece.
            let status = glass_dot(mtm, rect(16.0, 14.0, 8.0, 8.0), color);
            holder.addSubview(&status);
            Toast {
                holder,
                glass: g,
                content,
                dot,
                home,
                body: body_label,
                edge: band,
                status,
            }
        }

        fn toasts(&self, page: &NSView, y: f64) -> f64 {
            let mtm = self.mtm();
            let mut x = LEFT;
            for (i, (_, title, _, _)) in TOASTS.iter().enumerate() {
                page.addSubview(&self.make_toast(i, NSPoint::new(x, y), false).holder);
                let b = unsafe {
                    NSButton::buttonWithTitle_target_action(
                        &ns("Slide in"),
                        Some(self.target()),
                        Some(sel!(toastSlide:)),
                        mtm,
                    )
                };
                b.setTag(i as isize);
                name_it(&b, &format!("Slide in: {title}"));
                b.setFrameOrigin(NSPoint::new(x, y + 96.0 + 12.0));
                page.addSubview(&b);
                button_size_under(page, &b, b.frame(), &format!("Slide in: {title}"));
                x += 316.0;
            }
            y + 96.0 + 12.0 + 32.0 + 40.0
        }

        // Plays the effect on a fresh toast at the window's bottom right, like the demo.
        fn show_toast(&self, tag: isize) {
            let Some(overlay) = self.ivars().overlay.borrow().clone() else {
                return;
            };
            let me: &NSObject = self;
            unsafe { NSObject::cancelPreviousPerformRequestsWithTarget(self.target()) };
            if let Some(old) = self.ivars().corner.take() {
                old.holder.removeFromSuperview();
            }
            let i = tag as usize;
            let h = if TOASTS[i].3 { 96.0 } else { 54.0 };
            let size = overlay.bounds().size;
            let t = self.make_toast(
                i,
                NSPoint::new(size.width - 16.0 - 300.0, size.height - 16.0 - h),
                true,
            );
            t.holder.setAutoresizingMask(
                NSAutoresizingMaskOptions::ViewMinXMargin
                    | NSAutoresizingMaskOptions::ViewMinYMargin,
            );
            overlay.addSubview(&t.holder);
            let home = t.home;
            unsafe { me.performSelector_withObject_afterDelay(sel!(hideToast:), None, 0.7 + 4.0) };
            if NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion() {
                self.ivars().corner.replace(Some(t));
                return;
            }
            let bud = rect(0.0, (home.size.height - 36.0) / 2.0, 36.0, 36.0);
            t.holder.setFrame(rect(
                home.origin.x + 324.0,
                home.origin.y,
                home.size.width,
                home.size.height,
            ));
            t.holder.setAlphaValue(0.0);
            t.content.setAlphaValue(0.0);
            t.status.setAlphaValue(0.0);
            t.glass.setFrame(bud);
            t.dot.setFrame(bud);
            t.dot.setAlphaValue(1.0);
            animate(0.7, [0.2, 0.8, 0.2, 1.0], || {
                let holder = animator(&t.holder);
                holder.setFrame(home);
                holder.setAlphaValue(1.0);
            });
            morph(&t.glass, &t.dot, &[&t.content, &t.status], home.size);
            self.ivars().corner.replace(Some(t));
        }

        fn button_styles(&self, page: &NSView, y: f64) -> f64 {
            let section = "button_styles";
            let icon = |side| demo_icon_at("Button: New terminal", None, side);
            let white_icon = |side| demo_icon_at("Button: New terminal", Some(WHITE), side);
            let regular = [
                ("Text button", None, None),
                ("Color text button", None, Some(hex(ACC))),
                ("Icon text button", Some(&icon as &dyn Fn(f64) -> _), None),
                (
                    "Color icon text button",
                    Some(&white_icon as &dyn Fn(f64) -> _),
                    Some(hex(ACC)),
                ),
            ];
            let mut x = LEFT;
            let mut bottom = y;
            for (name, image, tint) in regular {
                let b = self.capsule(self.size(section, name), Some(name), image, tint);
                name_it(&b, name);
                b.setFrameOrigin(NSPoint::new(x, y));
                page.addSubview(&b);
                x += b.frame().size.width + 10.0;
                bottom = bottom.max(y + b.frame().size.height);
            }

            let top = bottom + 16.0;
            let mut x = LEFT;
            for (name, label) in [
                ("Icon button", "Button: New terminal"),
                ("Custom icon button", "Task: claude"),
            ] {
                let size = self.size(section, name);
                let side = size.icon.unwrap_or(ICON);
                let b = self.capsule(
                    size,
                    None,
                    Some(&|side| demo_icon_at(label, None, side)),
                    None,
                );
                b.setFrameOrigin(NSPoint::new(x, top));
                b.setToolTip(Some(&ns(name)));
                name_it(&b, name);
                page.addSubview(&b);
                if let (true, Some(icon)) = (symbol_of(label).is_empty(), b.image()) {
                    let gray = gray_icon_at(label, side);
                    self.ivars()
                        .colored_icons
                        .borrow_mut()
                        .push((b.clone(), icon, gray));
                }
                x += b.frame().size.width + 14.0;
                bottom = bottom.max(top + b.frame().size.height);
            }
            bottom + 40.0
        }

        fn text_buttons(&self, page: &NSView, y: f64) -> f64 {
            let buttons = [
                self.glass_button("Open", None, None),
                self.glass_button("Show", None, None),
                self.glass_button(
                    "New terminal",
                    Some(&|side| demo_icon_at("Button: New terminal", None, side)),
                    None,
                ),
                self.glass_button("Open Project…", None, None),
                self.glass_button(
                    "Start",
                    Some(&|side| demo_icon_at("Button: Start task", Some(WHITE), side)),
                    Some(hex(ACC)),
                ),
            ];
            let mut x = LEFT;
            let mut bottom = y;
            for b in buttons {
                b.setFrameOrigin(NSPoint::new(x, y));
                page.addSubview(&b);
                x += b.frame().size.width + 10.0;
                bottom = bottom.max(b.frame().origin.y + b.frame().size.height);
                let name = b.title().to_string();
                if b.image().is_some() {
                    bottom = bottom.max(self.size_under(page, &b, name.trim()));
                } else {
                    button_size_under(page, &b, b.frame(), name.trim());
                }
            }
            bottom + 40.0
        }

        fn segments(&self, page: &NSView, y: f64) -> f64 {
            let mtm = self.mtm();
            let x = LEFT;
            let h = self
                .size("segmented", "Inline / Side by side")
                .height
                .unwrap_or(36.0);
            let mut buttons = Vec::new();
            let mut cx = 3.0;
            for (i, title) in ["Inline", "Side by side"].iter().enumerate() {
                let b = unsafe {
                    NSButton::buttonWithTitle_target_action(
                        &ns(title),
                        Some(self.target()),
                        Some(sel!(segPick:)),
                        mtm,
                    )
                };
                b.setBordered(false);
                b.setFont(Some(&semibold(12.0)));
                b.sizeToFit();
                let w = b.frame().size.width + 24.0;
                b.setFrame(rect(cx, 3.0, w, h));
                b.setTag(i as isize);
                name_it(&b, title);
                cx += w;
                buttons.push(b);
            }
            let (g, content) = glass(mtm, rect(x, y, cx + 3.0, h + 6.0), h / 2.0 + 3.0, None);
            let mark = shape(
                mtm,
                NSRect::ZERO,
                rgba(WHITE, 0.14),
                -1.0,
                Some((rgba(WHITE, 0.18), 0.5)),
            );
            content.addSubview(&mark);
            page.addSubview(&g);
            for b in &buttons {
                content.addSubview(b);
                let f = b.frame();
                let at = rect(x + f.origin.x, y, f.size.width, h + 6.0);
                button_size_under(page, b, at, &b.title().to_string());
            }
            self.ivars().seg_buttons.replace(buttons);
            self.ivars().seg_mark.replace(Some(mark));
            self.show_segment(0, false);
            y + h + 46.0
        }
    }

    fn glass(
        mtm: MainThreadMarker,
        frame: NSRect,
        radius: f64,
        tint: Option<&NSColor>,
    ) -> (Retained<NSGlassEffectView>, Retained<Flip>) {
        let view = NSGlassEffectView::initWithFrame(NSGlassEffectView::alloc(mtm), frame);
        view.setStyle(NSGlassEffectViewStyle::Clear);
        view.setCornerRadius(radius);
        view.setTintColor(tint);
        let content = flip(mtm, rect(0.0, 0.0, frame.size.width, frame.size.height));
        view.setContentView(Some(&content));
        (view, content)
    }

    fn slide(view: &NSView, to: NSRect) {
        if NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion() {
            view.setFrame(to);
            return;
        }
        animate(0.38, [0.34, 1.3, 0.64, 1.0], || animator(view).setFrame(to));
    }

    fn badge(
        mtm: MainThreadMarker,
        text: &str,
        fill: Retained<NSColor>,
        ink: &NSColor,
        right: f64,
        y: f64,
    ) -> Retained<Shape> {
        let l = label(mtm, text, &mono(10.0, true), ink, 0.0, 0.0);
        let lf = l.frame().size;
        let w = (lf.width + 4.0).max(16.0);
        let b = shape(mtm, rect(right - w, y, w, 16.0), fill, 8.0, None);
        l.setFrameOrigin(NSPoint::new((w - lf.width) / 2.0, (16.0 - lf.height) / 2.0));
        b.addSubview(&l);
        b
    }

    fn pill(
        mtm: MainThreadMarker,
        text: &str,
        tint: Option<Retained<NSColor>>,
        ink: &NSColor,
        x: f64,
        y: f64,
    ) -> Retained<NSView> {
        let l = label(mtm, text, &system(11.0), ink, 0.0, 0.0);
        let lf = l.frame().size;
        let w = lf.width + 16.0;
        let h = lf.height + 6.0;
        let frame = rect(x, y, w, h);
        let (p, content): (Retained<NSView>, _) = match tint {
            Some(tint) => {
                let (p, content) = colored_glass(mtm, frame, h / 2.0, tint);
                (Retained::into_super(p), content)
            }
            None => {
                let (p, content) = glass(mtm, frame, h / 2.0, None);
                (Retained::into_super(p), content)
            }
        };
        l.setFrameOrigin(NSPoint::new(8.0, 3.0));
        content.addSubview(&l);
        name_it(&p, text);
        p
    }

    fn dots_and_pills(mtm: MainThreadMarker, page: &NSView, y: f64) -> f64 {
        let mut x = LEFT;
        for (color, name) in [(GREEN, "running"), (AMBER, "working"), (RED, "stopped")] {
            page.addSubview(&glass_dot(mtm, rect(x, y + 1.0, 12.0, 12.0), color));
            page.addSubview(&label(mtm, name, &system(12.0), &dim(), x + 18.0, y));
            x += 100.0;
        }
        let mut x = LEFT;
        let y2 = y + 32.0;
        for (text, tint, ink) in [
            ("attached", Some(rgba(GREEN, 0.25)), hex(GREEN)),
            ("detached", None, dim()),
            ("working", Some(rgba(AMBER, 0.25)), hex(AMBER)),
            ("exited", Some(rgba(RED, 0.25)), hex(RED)),
            ("listening", Some(rgba(GREEN, 0.25)), hex(GREEN)),
            ("not listening", None, dim()),
        ] {
            let p = pill(mtm, text, tint, &ink, x, y2);
            x += p.frame().size.width + 12.0;
            page.addSubview(&p);
        }
        y2 + 60.0
    }

    fn symbols_page(gallery: &Gallery) -> Retained<Flip> {
        let mtm = gallery.mtm();
        let page = flip(mtm, rect(0.0, 0.0, PAGE_W, 10.0));
        let mut y = 20.0;
        page.addSubview(&label(
            mtm,
            "SF Symbols",
            &semibold(15.0),
            &hex(INK),
            LEFT,
            y,
        ));
        page.addSubview(&label(
            mtm,
            "Each demo icon with three SF Symbol choices. The first one is the current pick. A red name means macOS has no such symbol. Click a name to copy it.",
            &system(12.0),
            &dim(),
            LEFT,
            y + 22.0,
        ));
        y += 60.0;
        for (what, names) in SYMBOLS {
            page.addSubview(&label(mtm, what, &system(13.0), &hex(INK), LEFT, y + 6.0));
            for (i, name) in names.iter().enumerate() {
                let x = 200.0 + i as f64 * 250.0;
                match icon_symbol(name, 20.0) {
                    Some(image) => {
                        let view = NSImageView::imageViewWithImage(&image, mtm);
                        view.setContentTintColor(Some(&hex(INK)));
                        view.setFrame(rect(x, y, 30.0, 30.0));
                        name_it(&view, name);
                        page.addSubview(&view);
                        page.addSubview(&gallery.copy_button(name, &dim(), x + 34.0, y + 5.0));
                    }
                    None => {
                        page.addSubview(&gallery.copy_button(name, &hex(RED), x + 34.0, y + 5.0));
                    }
                }
            }
            y += 40.0;
        }
        page.setFrameSize(NSSize::new(PAGE_W, y + 20.0));
        page
    }

    const OURS: &str = "ours";
    const MEASURE: &str = "ours.measure";
    // A group's id lists its parts' ids, joined by "+".
    const GROUP: &str = "group:";

    fn our_main_toolbar(note: &NSNotification) -> Option<Retained<NSToolbar>> {
        let window = note.object()?.downcast::<NSWindow>().ok()?;
        window
            .toolbar()
            .filter(|t| t.identifier().to_string() == OURS)
    }

    fn is_ours(toolbar: &NSToolbar) -> bool {
        toolbar.identifier().to_string().starts_with(OURS)
    }

    fn class_name(view: &NSView) -> String {
        view.class().name().to_string_lossy().into_owned()
    }

    fn find_all(view: &NSView, hit: &dyn Fn(&NSView) -> bool, found: &mut Vec<Retained<NSView>>) {
        for child in view.subviews().iter() {
            if hit(&child) {
                found.push(child.clone());
            } else {
                find_all(&child, hit, found);
            }
        }
    }

    // A button with its icon-size, button-size and symbol-name labels.
    type IconSize = (
        Retained<NSButton>,
        Retained<NSTextField>,
        Retained<NSTextField>,
        Retained<NSButton>,
    );

    fn toolbar_entry(id: &str) -> Option<(&'static str, &'static str, Option<u32>)> {
        Some(match id {
            "stop" => ("Toolbar: Stop", "Stop", Some(RED)),
            "restart" => ("Toolbar: Restart", "Restart", None),
            "task" => ("Task: claude", "claude", None),
            "start" => ("Toolbar: Start", "Start", Some(GREEN)),
            "build" => ("Toolbar: Build", "Build", None),
            "test" => ("Task: test", "Test", None),
            "newterm" => ("Toolbar: New terminal", "New Terminal", None),
            "refresh" => ("Toolbar: Refresh", "Refresh", None),
            "pull" => ("Toolbar: Pull", "Pull", None),
            "push" => ("Toolbar: Push", "Push", None),
            "float" => ("Toolbar: Float on top", "Float", None),
            _ => return None,
        })
    }

    // Glass buttons may draw the icon in their own image view, so check for one before asking the cell.
    fn drawn_text(button: &NSView) -> String {
        button.layoutSubtreeIfNeeded();
        find_view(button, &|v| {
            v.downcast_ref::<NSImageView>().is_some() && v.frame().size.width > 0.0
        })
        .map(|v| v.frame().size)
        .or_else(|| {
            button
                .downcast_ref::<NSButton>()
                .and_then(|b| b.cell())
                .map(|c| c.imageRectForBounds(button.bounds()).size)
        })
        .map(|s| format!("{}×h{}", s.width, s.height))
        .unwrap_or_else(|| "none".into())
    }

    // `at` is the button's frame in `parent`, since some buttons sit inside a glass view.
    fn button_size_under(parent: &NSView, button: &NSView, at: NSRect, name: &str) {
        let mtm = MainThreadMarker::from(parent);
        let w = at.size.width.max(64.0);
        let size = label(
            mtm,
            &button_text(button),
            &system(9.0),
            &dim(),
            at.origin.x + (at.size.width - w) / 2.0,
            at.origin.y + at.size.height + 2.0,
        );
        size.setFrameSize(NSSize::new(w, 12.0));
        size.setAlignment(NSTextAlignment::Center);
        name_it(&size, &format!("{name} button size"));
        parent.addSubview(&size);
    }

    fn symbol_text(button: &NSView) -> String {
        button
            .downcast_ref::<NSButton>()
            .and_then(|b| b.image())
            .and_then(|i| i.accessibilityDescription())
            .map(|d| d.to_string())
            .unwrap_or_else(|| "none".into())
    }

    fn button_text(button: &NSView) -> String {
        let s = button.frame().size;
        format!("button {}×h{}", s.width, s.height)
    }

    fn find_view(view: &NSView, hit: &dyn Fn(&NSView) -> bool) -> Option<Retained<NSView>> {
        view.subviews().iter().find_map(|child| {
            if hit(&child) {
                Some(child)
            } else {
                find_view(&child, hit)
            }
        })
    }

    // A space item keeps neighbours apart; items with no space between share one glass capsule.
    fn our_toolbar_ids() -> Retained<NSArray<NSString>> {
        let space = || unsafe { NSToolbarSpaceItemIdentifier }.retain();
        let ids = [
            ns("stop"),
            ns("restart"),
            space(),
            ns("task"),
            space(),
            ns("build"),
            space(),
            ns("test"),
            unsafe { NSToolbarFlexibleSpaceItemIdentifier }.retain(),
            ns("newterm"),
            ns("refresh"),
            space(),
            ns("pull"),
            ns("push"),
            space(),
            ns("float"),
        ];
        NSArray::from_retained_slice(&ids)
    }

    fn toolbar_ids() -> Retained<NSArray<NSString>> {
        let ids: Vec<Retained<NSString>> = unsafe {
            [
                NSToolbarToggleSidebarItemIdentifier,
                NSToolbarSidebarTrackingSeparatorItemIdentifier,
            ]
        }
        .iter()
        .map(|id| id.retain())
        .chain(["stop", "restart"].map(ns))
        .chain([unsafe { NSToolbarSpaceItemIdentifier }.retain(), ns("task")])
        .chain([unsafe { NSToolbarFlexibleSpaceItemIdentifier }.retain()])
        .chain(
            [
                "layout", "newterm", "refresh", "pull", "push", "float", "arrange", "search",
            ]
            .map(ns),
        )
        .collect();
        NSArray::from_retained_slice(&ids)
    }

    fn sidebar_cell(mtm: MainThreadMarker, row: usize) -> Retained<NSView> {
        let (name, title) = RAIL[row];
        let cell = NSTableCellView::initWithFrame(
            NSTableCellView::alloc(mtm),
            rect(0.0, 0.0, 180.0, 24.0),
        );
        let image = NSImageView::imageViewWithImage(&plain_symbol(name), mtm);
        image.setFrame(rect(4.0, 4.0, 20.0, 16.0));
        let text = NSTextField::labelWithString(&ns(title), mtm);
        text.setFrame(rect(30.0, 4.0, 146.0, 16.0));
        text.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        cell.addSubview(&image);
        cell.addSubview(&text);
        unsafe {
            cell.setImageView(Some(&image));
            cell.setTextField(Some(&text));
        }
        Retained::into_super(cell)
    }

    fn place(page: &NSView, y: f64, views: &[&NSView]) -> f64 {
        let h = views
            .iter()
            .map(|v| v.frame().size.height)
            .fold(0.0, f64::max);
        let mut x = LEFT;
        for view in views {
            let size = view.frame().size;
            view.setFrameOrigin(NSPoint::new(x, y + (h - size.height) / 2.0));
            page.addSubview(view);
            x += size.width + 14.0;
        }
        y + h + 14.0
    }

    fn scroll(mtm: MainThreadMarker, frame: NSRect, document: &NSView) -> Retained<NSScrollView> {
        let view = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), frame);
        view.setDocumentView(Some(document));
        view.setHasVerticalScroller(true);
        view.setDrawsBackground(false);
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        view
    }

    fn menu(mtm: MainThreadMarker, app: &NSApplication) {
        let bar = NSMenu::new(mtm);
        let app_item = NSMenuItem::new(mtm);
        bar.addItem(&app_item);
        let app_menu = NSMenu::new(mtm);
        for (title, action, key) in [
            ("Close Window", sel!(performClose:), "w"),
            ("Quit", sel!(terminate:), "q"),
        ] {
            let item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm),
                    &ns(title),
                    Some(action),
                    &ns(key),
                )
            };
            app_menu.addItem(&item);
        }
        app_item.setSubmenu(Some(&app_menu));
        app.setMainMenu(Some(&bar));
    }

    pub fn run() {
        let mtm = MainThreadMarker::new().expect("must run on the main thread");
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
        let dark = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua });
        app.setAppearance(dark.as_deref());
        menu(mtm, &app);

        let gallery = Gallery::new(mtm);
        gallery.load_sizes();
        app.setDelegate(Some(ProtocolObject::from_ref(&*gallery)));

        let (w, h) = (PAGE_W + 20.0, 860.0);
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                rect(0.0, 0.0, w, h),
                NSWindowStyleMask::Titled
                    | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::Miniaturizable
                    | NSWindowStyleMask::Resizable,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&ns("Liquid Glass spike"));
        window.setDelegate(Some(ProtocolObject::from_ref(&*gallery)));
        window.setBackgroundColor(Some(&hex(WIN)));
        let toolbar = gallery.our_toolbar();
        window.setToolbar(Some(&toolbar));
        window.setToolbarStyle(NSWindowToolbarStyle::Unified);
        gallery.group_toolbar(&toolbar);
        gallery.ivars().main_toolbar.replace(Some(toolbar));
        let content = flip(mtm, rect(0.0, 0.0, w, h));
        window.setContentView(Some(&content));
        gallery.ivars().overlay.replace(Some(content.clone()));

        let pages = gallery.segmented(
            &["Liquid Glass parts", "Native macOS", "SF Symbols"],
            sel!(page:),
        );
        name_it(&pages, "Page");
        set_height(&pages, gallery.size("segmented", "Page").height);
        gallery.ivars().page_switch.replace(Some(pages.clone()));
        let pf = pages.frame().size;
        let lines = our_toolbar_ids()
            .iter()
            .filter(|id| toolbar_entry(&id.to_string()).is_some())
            .count() as f64;
        // Below the list of toolbar sizes.
        let top = 4.0 + lines * LIST_LINE + 6.0;
        pages.setFrameOrigin(NSPoint::new((w - pf.width) / 2.0, top));
        pages.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewMinXMargin | NSAutoresizingMaskOptions::ViewMaxXMargin,
        );
        content.addSubview(&pages);

        let body = rect(0.0, top + 36.0, w, h - top - 36.0);
        let scrolls = vec![
            scroll(mtm, body, &gallery.parts_page()),
            scroll(mtm, body, &gallery.native_page()),
            scroll(mtm, body, &symbols_page(&gallery)),
        ];
        for (i, s) in scrolls.iter().enumerate() {
            s.setHidden(i != 0);
            content.addSubview(s);
        }
        gallery.ivars().pages.replace(scrolls);

        window.center();
        window.makeKeyAndOrderFront(None);
        gallery.measure_toolbar();
        let watcher = gallery.clone();
        let check = RcBlock::new(move |_: NonNull<NSTimer>| watcher.check_sizes());
        // The run loop keeps the timer for the life of the app.
        let _ = unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.5, true, &check) };
        app.activate();
        app.run();
    }
}
