// Copied from cterm (https://github.com/KarpelesLab/cterm, crates/cterm-cocoa, rev d502d69)
// and trimmed. MIT License, Copyright (c) 2026 Karpelès Lab Inc. See LICENSE-cterm.

use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
use objc2_foundation::NSString;

pub fn get_text() -> Option<String> {
    let pasteboard = NSPasteboard::generalPasteboard();

    unsafe { pasteboard.stringForType(NSPasteboardTypeString) }.map(|s| s.to_string())
}

pub fn set_text(text: &str) {
    let pasteboard = NSPasteboard::generalPasteboard();

    unsafe {
        pasteboard.clearContents();
        pasteboard.setString_forType(&NSString::from_str(text), NSPasteboardTypeString);
    }
}
