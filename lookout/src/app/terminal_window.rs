use std::cell::{Cell, RefCell};
use std::path::PathBuf;

use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBackingStoreType, NSControlStateValueOff, NSControlStateValueOn,
    NSMenuItem, NSWindow, NSWindowDelegate, NSWindowOrderingMode, NSWindowStyleMask,
};
use objc2_avf_audio::{AVSpeechBoundary, AVSpeechSynthesizer, AVSpeechUtterance};
use objc2_foundation::{NSNotification, NSPoint, NSRect, NSSize, NSString};

use lookout::container::Cmd;
use lookout::talk;
use lookout_terminal::TerminalView;

use super::style::{TERM, quiet_window};

pub type Key = (PathBuf, String);

pub struct Ivars {
    key: Key,
    window: Retained<NSWindow>,
    claude: bool,
    auto_talk: Cell<bool>,
    title: RefCell<String>,
    spoken: RefCell<Option<String>>,
    voice: RefCell<Option<Retained<AVSpeechSynthesizer>>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutTerminalWindow"]
    #[ivars = Ivars]
    pub struct TerminalWindow;

    unsafe impl NSObjectProtocol for TerminalWindow {}

    impl TerminalWindow {
        #[unsafe(method(toggleAutoTalk:))]
        fn toggle_auto_talk(&self, _sender: Option<&AnyObject>) {
            let ivars = self.ivars();
            if ivars.claude {
                ivars.auto_talk.set(!ivars.auto_talk.get());
                if !ivars.auto_talk.get() {
                    self.stop_talking();
                }
            }
        }

        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            if item.action() == Some(sel!(toggleAutoTalk:)) {
                let on = self.ivars().auto_talk.get();
                item.setState(if on { NSControlStateValueOn } else { NSControlStateValueOff });
                self.ivars().claude
            } else {
                true
            }
        }
    }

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
            self.stop_talking();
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
        claude: bool,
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

        let this = Self::alloc(mtm).set_ivars(Ivars {
            key,
            window,
            claude,
            auto_talk: Cell::new(false),
            title: RefCell::new(String::new()),
            spoken: RefCell::new(None),
            voice: RefCell::new(None),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.ivars()
            .window
            .setDelegate(Some(ProtocolObject::from_ref(&*this)));
        if claude {
            let weak = Weak::from_retained(&this);
            view.on_title_change(move |title| {
                if let Some(this) = weak.load() {
                    this.title_changed(title);
                }
            });
        }
        Ok(this)
    }

    fn title_changed(&self, title: &str) {
        let ivars = self.ivars();
        let before = ivars.title.replace(title.to_string());
        if ivars.auto_talk.get() && talk::turn_ended(&before, title) {
            let cmd = talk::last_reply_cmd(&ivars.key.0);
            super::in_background(
                self,
                self.mtm(),
                move || cmd.run(),
                |this, out| {
                    if let Some(reply) = talk::last_reply(&out.stdout) {
                        this.speak(reply);
                    }
                },
            );
        }
    }

    fn speak(&self, reply: talk::Reply) {
        let ivars = self.ivars();
        if !ivars.auto_talk.get() || ivars.spoken.borrow().as_ref() == Some(&reply.id) {
            return;
        }
        ivars.spoken.replace(Some(reply.id));
        let text = talk::spoken(&reply.text);
        if text.is_empty() {
            return;
        }
        let mut voice = ivars.voice.borrow_mut();
        let voice = voice.get_or_insert_with(|| unsafe { AVSpeechSynthesizer::new() });
        unsafe {
            voice.stopSpeakingAtBoundary(AVSpeechBoundary::Immediate);
            let utterance =
                AVSpeechUtterance::speechUtteranceWithString(&NSString::from_str(&text));
            // Uses the voice and speed set for Spoken Content, like Speak Selection does.
            utterance.setPrefersAssistiveTechnologySettings(true);
            voice.speakUtterance(&utterance);
        }
    }

    fn stop_talking(&self) {
        if let Some(voice) = self.ivars().voice.take() {
            unsafe { voice.stopSpeakingAtBoundary(AVSpeechBoundary::Immediate) };
        }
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
