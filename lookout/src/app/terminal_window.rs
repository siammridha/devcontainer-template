use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use dispatch2::MainThreadBound;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAutoresizingMaskOptions, NSBackingStoreType, NSControlStateValueOff,
    NSControlStateValueOn, NSImageView, NSMenuItem, NSWindow, NSWindowDelegate,
    NSWindowOrderingMode, NSWindowStyleMask,
};
use objc2_avf_audio::{AVSpeechBoundary, AVSpeechSynthesizer, AVSpeechUtterance};
use objc2_foundation::{NSNotification, NSPoint, NSRect, NSSize, NSString};

use lookout::container::{Cmd, Follow};
use lookout::talk::{self, Paragraphs};
use lookout::talk_key::{Action, DOUBLE_PRESS, TalkKey};
use lookout::variables::passed_to;
use lookout_listen::{Event, Listener};
use lookout_terminal::TerminalView;

use super::live_text::LiveText;
use super::style::{RED, TERM, add, eq, quiet_window, symbol_view};

pub type Key = (PathBuf, String);

pub struct Ivars {
    key: Key,
    window: Retained<NSWindow>,
    claude: bool,
    view: Weak<TerminalView>,
    microphone: Retained<NSImageView>,
    live: LiveText,
    follow: RefCell<Option<Follow>>,
    // A follower that was turned off can still report; its number no longer matches then.
    follow_number: Cell<u32>,
    voice: RefCell<Option<Retained<AVSpeechSynthesizer>>>,
    listener: RefCell<Option<Listener>>,
    talk_key: RefCell<TalkKey>,
    unspoken: RefCell<Vec<String>>,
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
                if ivars.follow.borrow().is_some() {
                    self.stop_auto_talk();
                } else {
                    self.start_auto_talk();
                }
            }
        }

        #[unsafe(method(lookoutTalkKeyWaited))]
        fn talk_key_waited(&self) {
            let action = self.ivars().talk_key.borrow_mut().waited(Instant::now());
            self.talk_key_action(action);
        }

        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            if item.action() == Some(sel!(toggleAutoTalk:)) {
                let on = self.ivars().follow.borrow().is_some();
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

        #[unsafe(method(windowDidBecomeKey:))]
        fn window_did_become_key(&self, _note: &NSNotification) {
            super::front_window_changed(&self.ivars().key.0);
        }

        // The key goes to the window in front, so this one would never hear it stop.
        #[unsafe(method(windowDidResignKey:))]
        fn window_did_resign_key(&self, _note: &NSNotification) {
            self.stop_listening();
            super::front_window_changed(&self.ivars().key.0);
        }

        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _note: &NSNotification) {
            let ivars = self.ivars();
            ivars.window.setDelegate(None);
            self.stop_auto_talk();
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
        let env = passed_to(&attach.program);
        let view = TerminalView::spawn(mtm, attach.program, attach.args, env)?;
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

        let microphone = symbol_view(mtm, "mic.fill", RED, 18.0, 28.0);
        microphone.setAccessibilityLabel(Some(&NSString::from_str("Listening")));
        microphone.setHidden(true);
        add(&body, &microphone);
        eq(&microphone.topAnchor(), &body.topAnchor(), quiet.top + 8.0);
        eq(&microphone.trailingAnchor(), &body.trailingAnchor(), -16.0);

        let this = Self::alloc(mtm).set_ivars(Ivars {
            key,
            window,
            claude,
            view: Weak::from_retained(&view),
            microphone,
            live: LiveText::new(mtm, &body),
            follow: RefCell::new(None),
            follow_number: Cell::new(0),
            voice: RefCell::new(None),
            listener: RefCell::new(None),
            talk_key: RefCell::default(),
            unspoken: RefCell::new(Vec::new()),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.ivars()
            .window
            .setDelegate(Some(ProtocolObject::from_ref(&*this)));
        if claude {
            let weak = Weak::from_retained(&this);
            view.on_right_option(move |down| {
                if let Some(this) = weak.load() {
                    this.talk_key(down);
                }
            });
        }
        Ok(this)
    }

    fn start_auto_talk(&self) {
        let ivars = self.ivars();
        let number = ivars.follow_number.get() + 1;
        ivars.follow_number.set(number);
        let window = Arc::new(MainThreadBound::new(Weak::from(self), self.mtm()));
        let ended = window.clone();
        let mut paragraphs = Paragraphs::default();
        let on_line = move |line: &str| {
            let window = window.clone();
            if line.trim() == talk::NOT_READY {
                super::later(move || {
                    Self::if_following(&window, number, |this| {
                        this.stop_auto_talk();
                        let detail = "This Claude session was started before Auto Talk could follow it. Type /exit, start it again, then type /resume.";
                        super::error_toast(this.mtm(), "Restart Claude to use Auto Talk", detail);
                    });
                });
            } else if let Some(text) = paragraphs.add(line) {
                super::later(move || Self::if_following(&window, number, |this| this.say(text)));
            }
        };
        let on_end = move || {
            super::later(move || {
                Self::if_following(&ended, number, |this| {
                    this.stop_auto_talk();
                    let detail = "The connection to the container ended.";
                    super::error_toast(this.mtm(), "Auto Talk stopped", detail);
                });
            });
        };
        match talk::follow_cmd(&ivars.key.0, &ivars.key.1).follow(on_line, on_end) {
            Ok(follow) => {
                ivars.follow.replace(Some(follow));
            }
            Err(e) => super::error_toast(self.mtm(), "Couldn't start Auto Talk", &e.to_string()),
        }
    }

    fn if_following(window: &MainThreadBound<Weak<Self>>, number: u32, f: impl FnOnce(&Self)) {
        let mtm = MainThreadMarker::new().expect("the main queue runs on the main thread");
        if let Some(this) = window.get(mtm).load() {
            let ivars = this.ivars();
            if ivars.follow.borrow().is_some() && ivars.follow_number.get() == number {
                f(&this);
            }
        }
    }

    fn stop_auto_talk(&self) {
        let ivars = self.ivars();
        ivars.follow.take();
        ivars.unspoken.take();
        self.stop_listening();
        self.stop_talking();
    }

    fn say(&self, text: String) {
        let ivars = self.ivars();
        if ivars.listener.borrow().is_some() {
            ivars.unspoken.borrow_mut().push(text);
            return;
        }
        let mut voice = ivars.voice.borrow_mut();
        let voice = voice.get_or_insert_with(|| unsafe { AVSpeechSynthesizer::new() });
        unsafe {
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

    fn talk_key(&self, down: bool) {
        let ivars = self.ivars();
        if ivars.follow.borrow().is_none() {
            return;
        }
        let action = {
            let mut key = ivars.talk_key.borrow_mut();
            if down {
                key.pressed(Instant::now())
            } else {
                key.released(Instant::now())
            }
        };
        self.talk_key_action(action);
    }

    fn talk_key_action(&self, action: Action) {
        match action {
            Action::Start => self.start_listening(),
            Action::Stop => self.stop_listening(),
            Action::Wait => {
                let delay = DOUBLE_PRESS.as_secs_f64();
                let _: () = unsafe {
                    msg_send![self, performSelector: sel!(lookoutTalkKeyWaited), withObject: None::<&AnyObject>, afterDelay: delay]
                };
            }
            Action::Nothing => {}
        }
    }

    fn start_listening(&self) {
        let ivars = self.ivars();
        self.stop_talking();
        self.show_live("Getting ready…");
        let weak = Weak::from(self);
        let listener = Listener::start(self.mtm(), move |event| {
            if let Some(this) = weak.load() {
                this.listened(event);
            }
        });
        ivars.listener.replace(Some(listener));
    }

    fn stop_listening(&self) {
        let ivars = self.ivars();
        ivars.talk_key.take();
        if ivars.listener.take().is_some() {
            ivars.microphone.setHidden(true);
            for text in ivars.unspoken.take() {
                self.say(text);
            }
        }
    }

    fn show_live(&self, words: &str) {
        let ivars = self.ivars();
        if let Some(view) = ivars.view.load() {
            let row = talk::prompt_top(&view.visible_text());
            let frame = view.frame();
            let y = row.map_or(frame.size.height, |row| view.row_top(row));
            ivars.live.show(words, frame.origin.y + y);
        }
    }

    fn listened(&self, event: Event) {
        let ivars = self.ivars();
        // After Heard the key may be down again, and then the bubble belongs to the newer words.
        let done = match event {
            Event::Heard(_) => ivars.listener.borrow().is_none(),
            Event::Failed(_) => true,
            _ => false,
        };
        if done {
            ivars.live.hide();
        }
        match event {
            Event::Listening => {
                ivars.microphone.setHidden(false);
                self.show_live("Listening…");
            }
            Event::SoFar(words) if words.is_empty() => {}
            Event::SoFar(words) => self.show_live(&words),
            Event::Heard(words) => {
                if let Some(view) = ivars.view.load().filter(|_| !words.is_empty()) {
                    view.type_text(&format!("{words} "));
                }
            }
            Event::Failed(why) => {
                self.stop_listening();
                super::error_toast(self.mtm(), "Couldn't turn speech into text", &why);
            }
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
