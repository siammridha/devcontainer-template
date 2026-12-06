use std::path::PathBuf;

use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSBackingStoreType, NSWindow, NSWindowDelegate, NSWindowStyleMask};
use objc2_foundation::{NSNotification, NSPoint, NSRect, NSSize, NSString};

use lookout::container::Cmd;
use lookout_terminal::TerminalView;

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
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _note: &NSNotification) {
            let ivars = self.ivars();
            ivars.window.setDelegate(None);
            // Closing alone keeps the view in the window; removing it stops its reader and ends the local exec.
            ivars.window.setContentView(None);
            super::terminal_window_closed(&ivars.key);
        }
    }
);

impl TerminalWindow {
    pub fn new(
        mtm: MainThreadMarker,
        key: Key,
        title: &str,
        attach: Cmd,
    ) -> Result<Retained<Self>, String> {
        let view = TerminalView::spawn(mtm, attach.program, attach.args)?;
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(800.0, 500.0));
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
        window.setTitle(&NSString::from_str(title));
        window.setContentView(Some(&view));
        window.center();

        let this = Self::alloc(mtm).set_ivars(Ivars { key, window });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.ivars()
            .window
            .setDelegate(Some(ProtocolObject::from_ref(&*this)));
        Ok(this)
    }

    pub fn show(&self) {
        let window = &self.ivars().window;
        window.deminiaturize(None);
        window.makeKeyAndOrderFront(None);
    }
}
