use std::ffi::{CStr, c_char, c_void};
use std::ptr::NonNull;

use objc2::MainThreadMarker;

pub enum Event {
    Listening,
    SoFar(String),
    Heard(String),
    Failed(String),
}

type Hook = Box<dyn Fn(Event)>;

unsafe extern "C" {
    fn lookout_listen_start(
        context: *mut c_void,
        callback: extern "C" fn(*mut c_void, i32, *const c_char),
    ) -> NonNull<c_void>;
    fn lookout_listen_finish(listener: NonNull<c_void>);
}

/// Records from `start` until it is dropped. `on_event` runs on the main thread, and its last event is `Heard` or `Failed`.
pub struct Listener(NonNull<c_void>);

impl Listener {
    pub fn start(_mtm: MainThreadMarker, on_event: impl Fn(Event) + 'static) -> Self {
        let hook: Hook = Box::new(on_event);
        let context = Box::into_raw(Box::new(hook)).cast();
        Listener(unsafe { lookout_listen_start(context, event) })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        unsafe { lookout_listen_finish(self.0) };
    }
}

extern "C" fn event(context: *mut c_void, kind: i32, text: *const c_char) {
    let hook: *mut Hook = context.cast();
    let text = unsafe { CStr::from_ptr(text) }
        .to_string_lossy()
        .into_owned();
    match kind {
        0 => unsafe { (*hook)(Event::Listening) },
        1 => unsafe { (*hook)(Event::SoFar(text)) },
        2 => unsafe { Box::from_raw(hook)(Event::Heard(text)) },
        _ => unsafe { Box::from_raw(hook)(Event::Failed(text)) },
    }
}
