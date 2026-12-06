// Copied from cterm (https://github.com/KarpelesLab/cterm, crates/cterm-cocoa, rev d502d69)
// and trimmed. MIT License, Copyright (c) 2026 Karpelès Lab Inc. See LICENSE-cterm.

//! Keyboard helpers for macOS key events.

use cterm_ui::events::Modifiers;
use objc2_app_kit::{NSEvent, NSEventModifierFlags};

/// Convert NSEvent modifier flags to our Modifiers
pub fn modifiers_from_event(event: &NSEvent) -> Modifiers {
    let flags = event.modifierFlags();
    let mut modifiers = Modifiers::empty();

    if flags.contains(NSEventModifierFlags::Shift) {
        modifiers.insert(Modifiers::SHIFT);
    }
    if flags.contains(NSEventModifierFlags::Control) {
        modifiers.insert(Modifiers::CTRL);
    }
    if flags.contains(NSEventModifierFlags::Option) {
        modifiers.insert(Modifiers::ALT);
    }
    if flags.contains(NSEventModifierFlags::Command) {
        modifiers.insert(Modifiers::SUPER);
    }

    modifiers
}

/// Get the character string ignoring modifiers (useful for Ctrl+key combinations)
pub fn characters_ignoring_modifiers(event: &NSEvent) -> Option<String> {
    event.charactersIgnoringModifiers().map(|s| s.to_string())
}
