use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAccessibility, NSFont, NSGlassEffectView, NSLayoutConstraint, NSTextField, NSView,
};
use objc2_foundation::{NSSize, NSString};

use super::project_window;
use super::style::{INK, add, eq, glass, hex};

const MAX_HEIGHT: f64 = 160.0;
const MAX_WIDTH: f64 = 3.0 * project_window::WIDTH;
const MARGIN: f64 = 12.0;
const PADDING: f64 = 14.0;

/// The bubble above Claude's prompt with the words heard so far.
pub struct LiveText {
    bubble: Retained<NSGlassEffectView>,
    label: Retained<NSTextField>,
    width: Retained<NSLayoutConstraint>,
    bottom: Retained<NSLayoutConstraint>,
}

impl LiveText {
    pub fn new(mtm: MainThreadMarker, body: &NSView) -> Self {
        let (bubble, content) = glass(mtm, 16.0);
        bubble.setHidden(true);
        content.setClipsToBounds(true);
        add(body, &bubble);

        let label = NSTextField::wrappingLabelWithString(&NSString::from_str(""), mtm);
        label.setFont(Some(&NSFont::systemFontOfSize(14.0)));
        label.setTextColor(Some(&hex(INK)));
        label.setSelectable(false);
        label.setAccessibilityIdentifier(Some(&NSString::from_str("talk.live")));
        add(&content, &label);
        eq(&label.leadingAnchor(), &content.leadingAnchor(), PADDING);
        eq(&label.trailingAnchor(), &content.trailingAnchor(), -PADDING);
        eq(&label.bottomAnchor(), &content.bottomAnchor(), -10.0);
        // Gives way at the greatest height, so long text is cut off at its start.
        let top = label
            .topAnchor()
            .constraintEqualToAnchor_constant(&content.topAnchor(), 10.0);
        top.setPriority(500.0);
        top.setActive(true);
        bubble
            .heightAnchor()
            .constraintLessThanOrEqualToConstant(MAX_HEIGHT)
            .setActive(true);

        eq(&bubble.leadingAnchor(), &body.leadingAnchor(), MARGIN);
        let width = bubble.widthAnchor().constraintEqualToConstant(0.0);
        width.setActive(true);
        let bottom = bubble
            .bottomAnchor()
            .constraintEqualToAnchor(&body.topAnchor());
        bottom.setActive(true);
        LiveText {
            bubble,
            label,
            width,
            bottom,
        }
    }

    pub fn show(&self, words: &str, bottom: f64) {
        self.label.setStringValue(&NSString::from_str(words));
        let one_line = self
            .label
            .sizeThatFits(NSSize::new(f64::MAX, f64::MAX))
            .width;
        let window = unsafe { self.bubble.superview() }
            .map_or(MAX_WIDTH, |body| body.bounds().size.width - 2.0 * MARGIN);
        let width = (one_line.ceil() + 2.0 * PADDING).min(MAX_WIDTH).min(window);
        self.width.setConstant(width);
        self.label.setPreferredMaxLayoutWidth(width - 2.0 * PADDING);
        self.bottom.setConstant(bottom - 6.0);
        self.bubble.setHidden(false);
    }

    pub fn hide(&self) {
        self.bubble.setHidden(true);
    }
}
