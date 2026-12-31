#[cfg(target_os = "macos")]
mod listener;

#[cfg(target_os = "macos")]
pub use listener::{Event, Listener};
