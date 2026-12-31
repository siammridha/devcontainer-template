use std::path::PathBuf;

use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSFont, NSForegroundColorAttributeName, NSTextView,
    NSWindow, NSWindowDelegate, NSWindowStyleMask,
};
use objc2_foundation::{NSNotification, NSPoint, NSRange, NSRect, NSSize, NSString, ns_string};

use lookout::container::error_lines;

use super::style::{INK, RED, WIN, add, eq, fill_width, hex, quiet_window};

pub struct Ivars {
    project: PathBuf,
    window: Retained<NSWindow>,
    text: Retained<NSTextView>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutLogWindow"]
    #[ivars = Ivars]
    pub struct LogWindow;

    unsafe impl NSObjectProtocol for LogWindow {}

    unsafe impl NSWindowDelegate for LogWindow {
        #[unsafe(method(windowDidBecomeKey:))]
        fn window_did_become_key(&self, _note: &NSNotification) {
            super::front_window_changed(&self.ivars().project);
        }

        #[unsafe(method(windowDidResignKey:))]
        fn window_did_resign_key(&self, _note: &NSNotification) {
            super::front_window_changed(&self.ivars().project);
        }

        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _note: &NSNotification) {
            let ivars = self.ivars();
            ivars.window.setDelegate(None);
            super::log_window_closed(self.mtm(), &ivars.project);
        }
    }
);

impl LogWindow {
    pub fn new(mtm: MainThreadMarker, project: PathBuf, title: &str, text: &str) -> Retained<Self> {
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(720.0, 460.0));
        let style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable
            | NSWindowStyleMask::Resizable;
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                frame,
                style,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { window.setReleasedWhenClosed(false) };
        window.setFrame_display(frame, false);
        let quiet = quiet_window(mtm, &window, WIN, title);
        let body = quiet.body;

        let scroll = NSTextView::scrollableTextView(mtm);
        scroll.setDrawsBackground(false);
        scroll.setAutohidesScrollers(true);
        add(&body, &scroll);
        eq(&scroll.topAnchor(), &body.topAnchor(), quiet.top);
        eq(&scroll.bottomAnchor(), &body.bottomAnchor(), 0.0);
        fill_width(&scroll, &body);
        let view = scroll
            .documentView()
            .and_then(|v| v.downcast::<NSTextView>().ok())
            .expect("scrollableTextView holds an NSTextView");
        view.setEditable(false);
        view.setSelectable(true);
        view.setRichText(false);
        view.setDrawsBackground(false);
        view.setTextContainerInset(NSSize::new(12.0, 10.0));
        view.setAccessibilityLabel(Some(ns_string!("Container log")));

        let this = Self::alloc(mtm).set_ivars(Ivars {
            project,
            window,
            text: view,
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        let ivars = this.ivars();
        ivars
            .window
            .setDelegate(Some(ProtocolObject::from_ref(&*this)));
        ivars.window.center();
        // Without a laid-out scroll view, scrolling to the end in set_text does nothing.
        body.layoutSubtreeIfNeeded();
        this.set_text(text);
        this
    }

    pub fn window(&self) -> &NSWindow {
        &self.ivars().window
    }

    pub fn set_text(&self, text: &str) {
        let view = &self.ivars().text;
        view.setString(&NSString::from_str(text));
        view.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(12.0, 0.0)));
        view.setTextColor(Some(&hex(INK)));
        if let Some(storage) = unsafe { view.textStorage() } {
            let red = hex(RED);
            storage.beginEditing();
            for line in error_lines(text) {
                let range = NSRange::new(line.start, line.len());
                unsafe {
                    storage.addAttribute_value_range(
                        NSForegroundColorAttributeName,
                        red.as_ref(),
                        range,
                    )
                };
            }
            storage.endEditing();
        }
        view.scrollRangeToVisible(NSRange::new(view.string().length(), 0));
    }

    pub fn show(&self) {
        let window = &self.ivars().window;
        window.deminiaturize(None);
        window.makeKeyAndOrderFront(None);
    }
}
