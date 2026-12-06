// Copied from cterm (https://github.com/KarpelesLab/cterm, crates/cterm-cocoa, rev d502d69)
// and trimmed. MIT License, Copyright (c) 2026 Karpelès Lab Inc. See LICENSE-cterm.

//! Clipboard implementation for macOS
//!
//! Handles copy/paste operations using NSPasteboard.

use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
use objc2_foundation::NSString;

/// Get text from the system clipboard
pub fn get_text() -> Option<String> {
    let pasteboard = NSPasteboard::generalPasteboard();

    // Read string directly from pasteboard
    unsafe { pasteboard.stringForType(NSPasteboardTypeString) }.map(|s| s.to_string())
}

/// Set text to the system clipboard
pub fn set_text(text: &str) {
    let pasteboard = NSPasteboard::generalPasteboard();

    // Clear and set new content
    unsafe {
        pasteboard.clearContents();
        pasteboard.setString_forType(&NSString::from_str(text), NSPasteboardTypeString);
    }
}
