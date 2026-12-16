use std::path::PathBuf;

use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBackingStoreType, NSWindow, NSWindowDelegate,
    NSWindowOrderingMode, NSWindowStyleMask,
};
use objc2_foundation::{NSNotification, NSPoint, NSRect, NSSize};

use lookout::container::Cmd;
use lookout_terminal::TerminalView;

use super::style::{TERM, quiet_window};

pub type Key = (PathBuf, String);

pub struct Ivars {
    key: Key,
    window: Retained<NSWindow>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutTerminalWindow"]
    #[ivars = Ivars]
    pub struct TerminalWindow;

    unsafe impl NSObjectProtocol for TerminalWindow {}

    unsafe impl NSWindowDelegate for TerminalWindow {
        #[unsafe(method(windowDidMiniaturize:))]
        fn window_did_miniaturize(&self, _note: &NSNotification) {
            super::windows_changed(&self.ivars().key.0);
        }

        #[unsafe(method(windowDidDeminiaturize:))]
        fn window_did_deminiaturize(&self, _note: &NSNotification) {
            super::windows_changed(&self.ivars().key.0);
        }

        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _note: &NSNotification) {
            let ivars = self.ivars();
            ivars.window.setDelegate(None);
            // Closing alone keeps the view in the window; removing it stops its reader and ends the local exec.
            ivars.window.setContentView(None);
            super::terminal_window_closed(self.mtm(), &ivars.key);
        }
    }
);

impl TerminalWindow {
    pub fn new(
        mtm: MainThreadMarker,
        key: Key,
        title: &str,
        size: NSSize,
        attach: Cmd,
    ) -> Result<Retained<Self>, String> {
        let view = TerminalView::spawn(mtm, attach.program, attach.args)?;
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), size);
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
        let quiet = quiet_window(mtm, &window, TERM, title);
        let body = quiet.body;
        let inside = body.bounds().size;
        view.setFrame(NSRect::new(
            NSPoint::new(12.0, quiet.top + 8.0),
            NSSize::new(inside.width - 24.0, inside.height - quiet.top - 12.0),
        ));
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        body.addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Below, None);

        let this = Self::alloc(mtm).set_ivars(Ivars { key, window });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.ivars()
            .window
            .setDelegate(Some(ProtocolObject::from_ref(&*this)));
        Ok(this)
    }

    pub fn place(&self, after: Option<NSPoint>) -> NSPoint {
        let window = &self.ivars().window;
        match after {
            Some(p) => window.setFrameTopLeftPoint(NSPoint::new(p.x + 34.0, p.y - 30.0)),
            None => window.center(),
        }
        let on_screen = window.screen().is_some_and(|screen| {
            let (w, s) = (window.frame(), screen.visibleFrame());
            w.origin.x + w.size.width <= s.origin.x + s.size.width && w.origin.y >= s.origin.y
        });
        if !on_screen {
            window.center();
        }
        let frame = window.frame();
        NSPoint::new(frame.origin.x, frame.origin.y + frame.size.height)
    }

    pub fn window(&self) -> &NSWindow {
        &self.ivars().window
    }

    pub fn show(&self) {
        let window = &self.ivars().window;
        window.deminiaturize(None);
        window.makeKeyAndOrderFront(None);
    }
}
