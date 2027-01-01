// Copied from cterm (https://github.com/KarpelesLab/cterm, crates/cterm-cocoa, rev d502d69)
// and trimmed. MIT License, Copyright (c) 2026 Karpelès Lab Inc. See LICENSE-cterm.

use std::cell::{Cell, RefCell};
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, define_class, msg_send, sel, DefinedClass, MainThreadOnly};
use objc2_app_kit::{
    NSAccessibilityPostNotification, NSAccessibilitySelectedTextChangedNotification, NSEvent,
    NSMenu, NSMenuItem, NSTextInputClient, NSView,
};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSAttributedString, NSObjectProtocol, NSPoint, NSRange, NSRect,
    NSSize, NSString, NSValue,
};
use parking_lot::Mutex;

use cterm_core::color::Rgb;
use cterm_core::mouse::{self, MouseButton, MouseModifiers};
use cterm_core::pty::PtyConfig;
use cterm_core::screen::{ClipboardOperation, ScreenConfig, SelectionMode};
use cterm_core::term::TerminalEvent;
use cterm_core::Terminal;
use cterm_ui::theme::Theme;

use crate::cg_renderer::CGRenderer;
use crate::{clipboard, keycode};

const FONT_SIZE: f64 = 13.0;
const MIN_FONT_SIZE: f64 = 9.0;
const MAX_FONT_SIZE: f64 = 32.0;
const LINE_HEIGHT: f64 = 1.5;

const RIGHT_OPTION: u16 = 61;
// AppKit has no name for this bit; without it, left and right Option look the same.
const RIGHT_OPTION_DOWN: usize = 0x40;

type KeyHook = Box<dyn Fn(bool)>;

struct ViewState {
    needs_redraw: AtomicBool,
    view_invalid: AtomicBool,
}

impl Default for ViewState {
    fn default() -> Self {
        Self {
            needs_redraw: AtomicBool::new(false),
            view_invalid: AtomicBool::new(false),
        }
    }
}

pub struct TerminalViewIvars {
    terminal: Arc<Mutex<Terminal>>,
    renderer: RefCell<Option<CGRenderer>>,
    font_size: Cell<f64>,
    cell_width: Cell<f64>,
    cell_height: Cell<f64>,
    state: Arc<ViewState>,
    is_selecting: Cell<bool>,
    auto_scroll_direction: Cell<i32>,
    auto_scroll_col: Cell<usize>,
    auto_scroll_timer: RefCell<Option<Retained<objc2_foundation::NSTimer>>>,
    marked_text: RefCell<String>,
    on_right_option: RefCell<Option<KeyHook>>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "TerminalView"]
    #[ivars = TerminalViewIvars]
    pub struct TerminalView;

    unsafe impl NSObjectProtocol for TerminalView {}

    impl TerminalView {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(isAccessibilityElement))]
        fn is_accessibility_element(&self) -> bool {
            true
        }

        #[unsafe(method_id(accessibilityRole))]
        fn accessibility_role(&self) -> Option<Retained<NSString>> {
            Some(NSString::from_str("AXTextArea"))
        }

        #[unsafe(method_id(accessibilityValue))]
        fn accessibility_value(&self) -> Option<Retained<NSString>> {
            Some(NSString::from_str(&self.screen_text().0))
        }

        #[unsafe(method_id(accessibilitySelectedText))]
        fn accessibility_selected_text(&self) -> Option<Retained<NSString>> {
            let text = self.ivars().terminal.lock().screen().get_selected_text();
            Some(NSString::from_str(&text.unwrap_or_default()))
        }

        #[unsafe(method(accessibilitySelectedTextRange))]
        fn accessibility_selected_text_range(&self) -> NSRange {
            self.screen_text().1
        }

        #[unsafe(method_id(accessibilitySelectedTextRanges))]
        fn accessibility_selected_text_ranges(&self) -> Option<Retained<NSArray<NSValue>>> {
            let range = unsafe { NSValue::valueWithRange(self.screen_text().1) };
            Some(NSArray::from_retained_slice(&[range]))
        }

        #[unsafe(method(viewDidMoveToWindow))]
        fn view_did_move_to_window(&self) {
            if let Some(window) = self.window() {
                window.makeFirstResponder(Some(self));
                self.handle_resize();
            }
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, new_size: NSSize) {
            let _: () = unsafe { msg_send![super(self), setFrameSize: new_size] };
            self.handle_resize();
        }

        #[unsafe(method(viewWillMoveToWindow:))]
        fn view_will_move_to_window(&self, new_window: Option<&objc2_app_kit::NSWindow>) {
            if new_window.is_none() {
                log::debug!("View being removed from window, marking invalid");
                self.ivars().state.view_invalid.store(true, Ordering::SeqCst);

                // Without this the reader blocks on read() forever and the child is never reaped.
                if let Some(mut pty) = self.ivars().terminal.lock().take_pty() {
                    let _ = pty.send_signal(libc::SIGHUP);
                    std::thread::spawn(move || {
                        let _ = pty.wait();
                    });
                }
            }
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty_rect: NSRect) {
            self.ivars().state.needs_redraw.store(false, Ordering::Relaxed);

            if let Some(ref renderer) = *self.ivars().renderer.borrow() {
                let terminal = self.ivars().terminal.lock();
                // Partial dirty_rect updates leave artifacts after a resize or fullscreen.
                let bounds: NSRect = unsafe { msg_send![self, bounds] };
                renderer.render(&terminal, bounds);

                let marked_text = self.ivars().marked_text.borrow();
                if !marked_text.is_empty() {
                    let cursor = &terminal.screen().cursor;
                    renderer.render_marked_text(&marked_text, cursor.row, cursor.col);
                }
            }
        }

        #[unsafe(method(flagsChanged:))]
        fn flags_changed(&self, event: &NSEvent) {
            if event.keyCode() == RIGHT_OPTION {
                if let Some(f) = &*self.ivars().on_right_option.borrow() {
                    f(event.modifierFlags().0 & RIGHT_OPTION_DOWN != 0);
                }
            }
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            use cterm_core::term::Key;

            log::debug!("keyDown: keyCode={}, modifiers={:?}", event.keyCode(), event.modifierFlags());

            let modifiers = keycode::modifiers_from_event(event);

            // Command is never part of terminal sequences, so the menus get it.
            if modifiers.contains(cterm_ui::events::Modifiers::SUPER) {
                return;
            }

            let has_marked_text = !self.ivars().marked_text.borrow().is_empty();

            if has_marked_text {
                log::debug!("IME composition in progress, routing through interpretKeyEvents");
                let events = NSArray::from_slice(&[event]);
                self.interpretKeyEvents(&events);
                return;
            }

            {
                let mut terminal = self.ivars().terminal.lock();
                if terminal.screen().scroll_offset != 0 {
                    terminal.screen_mut().scroll_offset = 0;
                    drop(terminal);
                    self.set_needs_display();
                }
            }

            let raw_keycode = event.keyCode();
            if modifiers.contains(cterm_ui::events::Modifiers::ALT) {
                let seq: Option<&[u8]> = match raw_keycode {
                    0x7B => Some(b"\x1bb"),
                    0x7C => Some(b"\x1bf"),
                    0x7E => Some(b"\x1b[A"),
                    0x7D => Some(b"\x1b[B"),
                    _ => None,
                };
                if let Some(data) = seq {
                    log::debug!("Option+Arrow -> {:?}", data);
                    self.write_to_pty(data);
                    return;
                }
            }

            let key = match raw_keycode {
                0x7E => Some(Key::Up),
                0x7D => Some(Key::Down),
                0x7B => Some(Key::Left),
                0x7C => Some(Key::Right),
                0x73 => Some(Key::Home),
                0x77 => Some(Key::End),
                0x74 => Some(Key::PageUp),
                0x79 => Some(Key::PageDown),
                0x72 => Some(Key::Insert),
                0x75 => Some(Key::Delete),
                0x33 => Some(Key::Backspace),
                0x24 => Some(Key::Enter),
                0x30 => Some(Key::Tab),
                0x35 => Some(Key::Escape),
                0x7A => Some(Key::F(1)),
                0x78 => Some(Key::F(2)),
                0x63 => Some(Key::F(3)),
                0x76 => Some(Key::F(4)),
                0x60 => Some(Key::F(5)),
                0x61 => Some(Key::F(6)),
                0x62 => Some(Key::F(7)),
                0x64 => Some(Key::F(8)),
                0x65 => Some(Key::F(9)),
                0x6D => Some(Key::F(10)),
                0x67 => Some(Key::F(11)),
                0x6F => Some(Key::F(12)),
                _ => None,
            };

            let core_mods = cterm_core::term::Modifiers::from_bits_truncate(modifiers.bits());

            if let Some(key) = key {
                let terminal = self.ivars().terminal.lock();
                if let Some(data) = terminal.handle_key(key, core_mods) {
                    drop(terminal);
                    log::debug!("Special key: {:?} -> {:?}", key, data);
                    self.write_to_pty(&data);
                    return;
                }
            }

            if modifiers.contains(cterm_ui::events::Modifiers::CTRL) {
                if let Some(chars) = keycode::characters_ignoring_modifiers(event) {
                    for c in chars.chars() {
                        let ctrl_char = match c.to_ascii_lowercase() {
                            'a'..='z' => (c.to_ascii_lowercase() as u8 - b'a' + 1) as char,
                            '[' => '\x1b',
                            '\\' => '\x1c',
                            ']' => '\x1d',
                            '^' => '\x1e',
                            '_' => '\x1f',
                            '?' => '\x7f',
                            _ => continue,
                        };
                        log::debug!("Ctrl+{} -> 0x{:02x}", c, ctrl_char as u8);
                        self.write_to_pty(&[ctrl_char as u8]);
                    }
                }
                return;
            }

            log::debug!("Routing key event through interpretKeyEvents for IME");
            let events = NSArray::from_slice(&[event]);
            self.interpretKeyEvents(&events);
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            use objc2_app_kit::NSEventModifierFlags;

            let location_in_window = event.locationInWindow();
            let location = self.convert_point_from_view(location_in_window, None);

            let col = (location.x / self.ivars().cell_width.get()).floor().max(0.0) as usize;
            let row = (location.y / self.ivars().cell_height.get()).floor().max(0.0) as usize;

            let flags = event.modifierFlags();
            if flags.contains(NSEventModifierFlags::Command) {
                let terminal = self.ivars().terminal.lock();
                let absolute_line = terminal.screen().visible_row_to_absolute_line(row);

                if let Some(cell) = terminal.screen().get_cell_with_scrollback(absolute_line, col) {
                    if let Some(ref hyperlink) = cell.hyperlink {
                        let uri = hyperlink.uri.clone();
                        drop(terminal);
                        self.open_url(&uri);
                        return;
                    }
                }
                drop(terminal);
            }

            if self.report_mouse_button(event, MouseButton::Left, false) {
                self.ivars().is_selecting.set(true);
                return;
            }

            let click_count = event.clickCount();
            let mode = if flags.contains(NSEventModifierFlags::Option) {
                SelectionMode::Block
            } else {
                match click_count {
                    2 => SelectionMode::Word,
                    3 => SelectionMode::Line,
                    _ => SelectionMode::Char,
                }
            };

            let mut terminal = self.ivars().terminal.lock();
            let line = terminal.screen().visible_row_to_absolute_line(row);
            terminal.screen_mut().start_selection(line, col, mode);
            drop(terminal);

            self.ivars().is_selecting.set(true);
            self.set_needs_display();

            log::trace!("Mouse down at row={}, col={}, mode={:?}", row, col, mode);
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            if !self.ivars().is_selecting.get() {
                return;
            }

            self.ivars().is_selecting.set(false);
            self.stop_auto_scroll();

            if self.report_mouse_button(event, MouseButton::Release, false) {
                return;
            }

            let terminal = self.ivars().terminal.lock();
            if let Some(selection) = &terminal.screen().selection {
                if selection.anchor == selection.end
                    && matches!(
                        selection.mode,
                        SelectionMode::Char | SelectionMode::Block
                    )
                {
                    drop(terminal);
                    let mut terminal = self.ivars().terminal.lock();
                    terminal.screen_mut().clear_selection();
                    self.set_needs_display();
                } else {
                    if let Some(text) = terminal.screen().get_selected_text() {
                        drop(terminal);
                        clipboard::set_text(&text);
                        log::debug!("Copied {} chars to clipboard", text.len());
                    }
                }
            }
            self.post_selection_changed();
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            if !self.ivars().is_selecting.get() {
                return;
            }

            let location_in_window = event.locationInWindow();
            let location = self.convert_point_from_view(location_in_window, None);

            let col = (location.x / self.ivars().cell_width.get()).floor().max(0.0) as usize;
            let row = (location.y / self.ivars().cell_height.get()).floor().max(0.0) as usize;

            if self.report_mouse_button(event, MouseButton::Left, true) {
                return;
            }

            let view_frame: NSRect = unsafe { msg_send![self, frame] };
            let view_height = view_frame.size.height;
            if location.y < 0.0 {
                self.ivars().auto_scroll_col.set(col);
                self.start_auto_scroll(-1);
            } else if location.y > view_height {
                self.ivars().auto_scroll_col.set(col);
                self.start_auto_scroll(1);
            } else {
                self.stop_auto_scroll();
            }

            let mut terminal = self.ivars().terminal.lock();
            let line = terminal.screen().visible_row_to_absolute_line(row);
            terminal.screen_mut().extend_selection(line, col);
            drop(terminal);

            self.set_needs_display();
        }

        #[unsafe(method(autoScrollFire:))]
        fn auto_scroll_fire(&self, _timer: &objc2_foundation::NSTimer) {
            let direction = self.ivars().auto_scroll_direction.get();
            if direction == 0 {
                return;
            }

            let col = self.ivars().auto_scroll_col.get();
            let mut terminal = self.ivars().terminal.lock();

            if direction < 0 {
                terminal.scroll_viewport_up(1);
                let line = terminal.screen().visible_row_to_absolute_line(0);
                terminal.screen_mut().extend_selection(line, col);
            } else {
                terminal.scroll_viewport_down(1);
                let rows = terminal.screen().height();
                let line = terminal.screen().visible_row_to_absolute_line(rows.saturating_sub(1));
                let width = terminal.screen().width();
                terminal
                    .screen_mut()
                    .extend_selection(line, width.saturating_sub(1));
            }

            drop(terminal);
            self.set_needs_display();
        }

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            use objc2_app_kit::NSEventModifierFlags;

            let delta_y = event.scrollingDeltaY();
            log::trace!("Scroll wheel delta: {}", delta_y);
            if delta_y == 0.0 {
                return;
            }
            let up = delta_y > 0.0;
            let shift = event.modifierFlags().contains(NSEventModifierFlags::Shift);
            let count = (delta_y.abs() / 2.0).max(1.0) as usize;

            let terminal = self.ivars().terminal.lock();
            let mouse_mode = terminal.screen().modes.mouse_mode;
            let sgr_mouse = terminal.screen().modes.sgr_mouse;
            let in_alternate_screen = terminal.screen().modes.alternate_screen;
            let alternate_scroll = terminal.screen().modes.alternate_scroll;
            drop(terminal);

            if !shift {
                if mouse::should_capture_mouse(mouse_mode) {
                    let location_in_window = event.locationInWindow();
                    let location = self.convert_point_from_view(location_in_window, None);
                    let col = (location.x / self.ivars().cell_width.get()).floor().max(0.0) as usize;
                    let row = (location.y / self.ivars().cell_height.get()).floor().max(0.0) as usize;
                    let modifiers = self.get_mouse_modifiers(event);
                    let button = if up {
                        MouseButton::WheelUp
                    } else {
                        MouseButton::WheelDown
                    };

                    for _ in 0..count {
                        if let Some(seq) = mouse::encode_mouse_event(
                            mouse_mode,
                            sgr_mouse,
                            button,
                            col,
                            row,
                            modifiers,
                            false,
                        ) {
                            self.write_to_pty(&seq);
                        }
                    }
                    return;
                }

                if in_alternate_screen && alternate_scroll {
                    let key = if up {
                        cterm_core::term::Key::Up
                    } else {
                        cterm_core::term::Key::Down
                    };
                    let terminal = self.ivars().terminal.lock();
                    let bytes = terminal.handle_key(key, cterm_core::term::Modifiers::empty());
                    drop(terminal);
                    if let Some(bytes) = bytes {
                        for _ in 0..count {
                            self.write_to_pty(&bytes);
                        }
                    }
                    return;
                }
            }

            let mut terminal = self.ivars().terminal.lock();
            if up {
                terminal.scroll_viewport_up(count);
            } else {
                terminal.scroll_viewport_down(count);
            }
            drop(terminal);

            self.set_needs_display();
        }

        #[unsafe(method(updateTrackingAreas))]
        fn update_tracking_areas(&self) {
            use objc2_app_kit::{NSTrackingArea, NSTrackingAreaOptions};

            let _: () = unsafe { msg_send![super(self), updateTrackingAreas] };

            let existing: Retained<objc2_foundation::NSArray<NSTrackingArea>> =
                unsafe { msg_send![self, trackingAreas] };
            for area in existing.iter() {
                let _: () = unsafe { msg_send![self, removeTrackingArea: &*area] };
            }

            let mtm = MainThreadMarker::from(self);
            let options = NSTrackingAreaOptions::MouseMoved
                | NSTrackingAreaOptions::ActiveInKeyWindow
                | NSTrackingAreaOptions::InVisibleRect;

            let bounds: NSRect = unsafe { msg_send![self, bounds] };
            let tracking_area = unsafe {
                NSTrackingArea::initWithRect_options_owner_userInfo(
                    mtm.alloc(),
                    bounds,
                    options,
                    Some(self),
                    None,
                )
            };

            let _: () = unsafe { msg_send![self, addTrackingArea: &*tracking_area] };
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            let location_in_window = event.locationInWindow();
            let location = self.convert_point_from_view(location_in_window, None);

            let col = (location.x / self.ivars().cell_width.get()).floor().max(0.0) as usize;
            let row = (location.y / self.ivars().cell_height.get()).floor().max(0.0) as usize;

            let terminal = self.ivars().terminal.lock();
            let absolute_line = terminal.screen().visible_row_to_absolute_line(row);

            if let Some(cell) = terminal.screen().get_cell_with_scrollback(absolute_line, col) {
                if let Some(ref hyperlink) = cell.hyperlink {
                    let uri = hyperlink.uri.clone();
                    drop(terminal);
                    self.set_tooltip(&uri);

                    unsafe {
                        let cursor: Retained<AnyObject> = msg_send![class!(NSCursor), pointingHandCursor];
                        let _: () = msg_send![&*cursor, set];
                    }
                    return;
                }
            }
            drop(terminal);

            self.clear_tooltip();
            unsafe {
                let cursor: Retained<AnyObject> = msg_send![class!(NSCursor), IBeamCursor];
                let _: () = msg_send![&*cursor, set];
            }
        }

        #[unsafe(method(copy:))]
        fn action_copy(&self, _sender: Option<&objc2::runtime::AnyObject>) {
            let terminal = self.ivars().terminal.lock();
            if let Some(text) = terminal.screen().get_selected_text() {
                drop(terminal);
                clipboard::set_text(&text);
                log::debug!("Copied {} chars to clipboard", text.len());
            }
        }

        #[unsafe(method(paste:))]
        fn action_paste(&self, _sender: Option<&objc2::runtime::AnyObject>) {
            if let Some(text) = clipboard::get_text() {
                let terminal = self.ivars().terminal.lock();
                let bracketed = terminal.screen().modes.bracketed_paste;
                drop(terminal);

                let paste_text = if bracketed {
                    format!("\x1b[200~{}\x1b[201~", text)
                } else {
                    text
                };

                self.write_to_pty(paste_text.as_bytes());
            }
        }

        #[unsafe(method(selectAll:))]
        fn action_select_all(&self, _sender: Option<&objc2::runtime::AnyObject>) {
            let mut terminal = self.ivars().terminal.lock();
            let total_lines = terminal.screen().total_lines();
            let width = terminal.screen().width();

            terminal
                .screen_mut()
                .start_selection(0, 0, SelectionMode::Char);
            terminal
                .screen_mut()
                .extend_selection(total_lines.saturating_sub(1), width.saturating_sub(1));
            drop(terminal);

            self.set_needs_display();
            self.post_selection_changed();
        }

        #[unsafe(method(makeTextLarger:))]
        fn action_make_text_larger(&self, _sender: Option<&AnyObject>) {
            self.set_font_size(self.ivars().font_size.get() + 1.0);
        }

        #[unsafe(method(makeTextSmaller:))]
        fn action_make_text_smaller(&self, _sender: Option<&AnyObject>) {
            self.set_font_size(self.ivars().font_size.get() - 1.0);
        }

        #[unsafe(method(makeTextStandardSize:))]
        fn action_make_text_standard_size(&self, _sender: Option<&AnyObject>) {
            self.set_font_size(FONT_SIZE);
        }

        // The View menu's Bigger item holds ⌘+, so ⌘= (the same key without Shift) is caught here.
        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
            use objc2_app_kit::NSEventModifierFlags;

            let flags = event.modifierFlags() & NSEventModifierFlags::DeviceIndependentFlagsMask;
            let key = event.charactersIgnoringModifiers().map(|c| c.to_string());
            if flags == NSEventModifierFlags::Command && key.as_deref() == Some("=") {
                self.set_font_size(self.ivars().font_size.get() + 1.0);
                true
            } else {
                unsafe { msg_send![super(self), performKeyEquivalent: event] }
            }
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, event: &NSEvent) {
            if self.report_mouse_button(event, MouseButton::Right, false) {
                return;
            }

            let location_in_window = event.locationInWindow();
            let location = self.convert_point_from_view(location_in_window, None);

            let col = (location.x / self.ivars().cell_width.get()).floor().max(0.0) as usize;
            let row = (location.y / self.ivars().cell_height.get()).floor().max(0.0) as usize;

            let terminal = self.ivars().terminal.lock();
            let absolute_line = terminal.screen().visible_row_to_absolute_line(row);

            if let Some(cell) = terminal.screen().get_cell_with_scrollback(absolute_line, col) {
                if let Some(ref hyperlink) = cell.hyperlink {
                    let uri = hyperlink.uri.clone();
                    drop(terminal);
                    self.show_hyperlink_context_menu(event, &uri);
                    return;
                }
            }
            drop(terminal);

        }

        #[unsafe(method(rightMouseUp:))]
        fn right_mouse_up(&self, event: &NSEvent) {
            self.report_mouse_button(event, MouseButton::Release, false);
        }

        #[unsafe(method(rightMouseDragged:))]
        fn right_mouse_dragged(&self, event: &NSEvent) {
            self.report_mouse_button(event, MouseButton::Right, true);
        }

        #[unsafe(method(otherMouseDown:))]
        fn other_mouse_down(&self, event: &NSEvent) {
            if event.buttonNumber() == 2 {
                self.report_mouse_button(event, MouseButton::Middle, false);
            }
        }

        #[unsafe(method(otherMouseUp:))]
        fn other_mouse_up(&self, event: &NSEvent) {
            if event.buttonNumber() == 2 {
                self.report_mouse_button(event, MouseButton::Release, false);
            }
        }

        #[unsafe(method(otherMouseDragged:))]
        fn other_mouse_dragged(&self, event: &NSEvent) {
            if event.buttonNumber() == 2 {
                self.report_mouse_button(event, MouseButton::Middle, true);
            }
        }

        #[unsafe(method(openURL:))]
        fn open_url_action(&self, sender: Option<&NSMenuItem>) {
            let Some(sender) = sender else { return };
            if let Some(url) = self.get_url_from_menu_item(sender) {
                self.open_url(&url);
            }
        }

        #[unsafe(method(copyURL:))]
        fn copy_url_action(&self, sender: Option<&NSMenuItem>) {
            let Some(sender) = sender else { return };
            if let Some(url) = self.get_url_from_menu_item(sender) {
                clipboard::set_text(&url);
                log::debug!("Copied URL to clipboard: {}", url);
            }
        }

        #[unsafe(method(insertText:))]
        fn insert_text(&self, string: &AnyObject) {
            log::debug!("insertText: called (NSResponder method)");
            self.ivars().marked_text.borrow_mut().clear();

            let text: String = unsafe {
                if msg_send![string, isKindOfClass: objc2::class!(NSAttributedString)] {
                    let attr_str: &NSAttributedString = &*(string as *const _ as *const _);
                    attr_str.string().to_string()
                } else {
                    let ns_str: &NSString = &*(string as *const _ as *const _);
                    ns_str.to_string()
                }
            };

            if !text.is_empty() {
                log::debug!("IME insert text (old method): {:?}", text);
                self.write_to_pty(text.as_bytes());
            }
        }

    }

    unsafe impl NSTextInputClient for TerminalView {
        #[unsafe(method(insertText:replacementRange:))]
        fn insert_text_replacement_range(
            &self,
            string: &AnyObject,
            _replacement_range: NSRange,
        ) {
            log::debug!("NSTextInputClient: insertText:replacementRange: called");

            self.ivars().marked_text.borrow_mut().clear();

            let text: String = unsafe {
                if msg_send![string, isKindOfClass: objc2::class!(NSAttributedString)] {
                    let attr_str: &NSAttributedString = &*(string as *const _ as *const _);
                    attr_str.string().to_string()
                } else {
                    let ns_str: &NSString = &*(string as *const _ as *const _);
                    ns_str.to_string()
                }
            };

            if !text.is_empty() {
                log::debug!("IME insert text: {:?}", text);
                self.write_to_pty(text.as_bytes());
            }
        }

        #[unsafe(method(doCommandBySelector:))]
        fn do_command_by_selector(&self, selector: objc2::runtime::Sel) {
            log::debug!("NSTextInputClient: doCommandBySelector: {:?}", selector.name());
            if selector.name().to_str() == Ok("noop:") {
                return;
            }
            // The input system stops working unless super gets these.
            let _: () = unsafe { msg_send![super(self), doCommandBySelector: selector] };
        }

        #[unsafe(method(setMarkedText:selectedRange:replacementRange:))]
        fn set_marked_text_selected_range_replacement_range(
            &self,
            string: &AnyObject,
            _selected_range: NSRange,
            _replacement_range: NSRange,
        ) {
            let text: String = unsafe {
                if msg_send![string, isKindOfClass: objc2::class!(NSAttributedString)] {
                    let attr_str: &NSAttributedString = &*(string as *const _ as *const _);
                    attr_str.string().to_string()
                } else {
                    let ns_str: &NSString = &*(string as *const _ as *const _);
                    ns_str.to_string()
                }
            };

            log::debug!("NSTextInputClient: setMarkedText: {:?}", text);
            *self.ivars().marked_text.borrow_mut() = text;
            self.set_needs_display();
        }

        #[unsafe(method(unmarkText))]
        fn unmark_text(&self) {
            log::debug!("NSTextInputClient: unmarkText");
            self.ivars().marked_text.borrow_mut().clear();
        }

        #[unsafe(method(selectedRange))]
        fn selected_range(&self) -> NSRange {
            log::trace!("NSTextInputClient: selectedRange");
            NSRange::new(0, 0)
        }

        #[unsafe(method(markedRange))]
        fn marked_range(&self) -> NSRange {
            let marked = self.ivars().marked_text.borrow();
            log::trace!("NSTextInputClient: markedRange (len={})", marked.len());
            if marked.is_empty() {
                NSRange::new(usize::MAX, 0) // NSNotFound
            } else {
                NSRange::new(0, marked.len())
            }
        }

        #[unsafe(method(hasMarkedText))]
        fn has_marked_text(&self) -> bool {
            let has = !self.ivars().marked_text.borrow().is_empty();
            log::trace!("NSTextInputClient: hasMarkedText -> {}", has);
            has
        }

        #[unsafe(method(attributedSubstringForProposedRange:actualRange:))]
        fn attributed_substring_for_proposed_range_actual_range(
            &self,
            _range: NSRange,
            _actual_range: *mut NSRange,
        ) -> *mut NSAttributedString {
            std::ptr::null_mut()
        }

        #[unsafe(method(validAttributesForMarkedText))]
        fn valid_attributes_for_marked_text(&self) -> *mut NSArray<NSString> {
            Retained::into_raw(NSArray::new())
        }

        #[unsafe(method(firstRectForCharacterRange:actualRange:))]
        fn first_rect_for_character_range_actual_range(
            &self,
            _range: NSRange,
            _actual_range: *mut NSRange,
        ) -> NSRect {
            let terminal = self.ivars().terminal.lock();
            let cursor = &terminal.screen().cursor;
            let cell_width = self.ivars().cell_width.get();
            let cell_height = self.ivars().cell_height.get();

            let x = cursor.col as f64 * cell_width;
            let y = cursor.row as f64 * cell_height;
            drop(terminal);

            let view_rect = NSRect::new(
                NSPoint::new(x, y + cell_height),
                NSSize::new(cell_width, cell_height),
            );

            if let Some(window) = self.window() {
                let window_rect = self.convertRect_toView(view_rect, None);
                window.convertRectToScreen(window_rect)
            } else {
                view_rect
            }
        }

        #[unsafe(method(characterIndexForPoint:))]
        fn character_index_for_point(&self, _point: NSPoint) -> usize {
            0
        }
    }
);

fn theme() -> Theme {
    let mut theme = Theme::dark();
    // Lookout's terminal colors, also the window's background.
    theme.colors.background = Rgb::new(0x0e, 0x0e, 0x10);
    theme.colors.foreground = Rgb::new(0xe6, 0xe6, 0xea);
    theme
}

impl TerminalView {
    // The range is in UTF-16 units, as NSString counts.
    fn screen_text(&self) -> (String, NSRange) {
        let terminal = self.ivars().terminal.lock();
        let screen = terminal.screen();
        let width = screen.width();
        let mut text = String::new();
        let mut offset = 0;
        let mut selected: Option<(usize, usize)> = None;
        for row in 0..screen.height() {
            if row > 0 {
                text.push('\n');
                offset += 1;
            }
            let line = screen.visible_row_to_absolute_line(row);
            let cells: Vec<(usize, char)> = (0..width)
                .filter_map(|col| {
                    screen
                        .get_cell_with_scrollback(line, col)
                        .map(|c| (col, c.c))
                })
                .collect();
            let kept = cells
                .iter()
                .rposition(|(_, c)| !c.is_whitespace())
                .map_or(0, |i| i + 1);
            for &(col, c) in &cells[..kept] {
                let next = offset + c.len_utf16();
                if screen.is_selected(line, col) {
                    selected.get_or_insert((offset, next)).1 = next;
                }
                text.push(c);
                offset = next;
            }
        }
        let range = selected.map_or(NSRange::new(0, 0), |(start, end)| {
            NSRange::new(start, end - start)
        });
        (text, range)
    }

    pub fn spawn(
        mtm: MainThreadMarker,
        program: String,
        args: Vec<String>,
        env: Vec<(String, String)>,
    ) -> Result<Retained<Self>, String> {
        let renderer = CGRenderer::new(mtm, FONT_SIZE, LINE_HEIGHT, &theme(), false);
        let (cell_width, cell_height) = renderer.cell_size();

        let pty_config = PtyConfig {
            shell: Some(program),
            args,
            env,
            ..PtyConfig::default()
        };
        let mut terminal = Terminal::with_shell(80, 24, ScreenConfig::default(), &pty_config)
            .map_err(|e| e.to_string())?;
        terminal.screen_mut().set_cell_height_hint(cell_height);
        terminal.screen_mut().set_cell_width_hint(cell_width);
        let reader = terminal
            .pty_reader()
            .ok_or("could not open a reader for the PTY")?;
        let terminal = Arc::new(Mutex::new(terminal));

        let state = Arc::new(ViewState::default());
        let frame = NSRect::new(NSPoint::ZERO, NSSize::new(800.0, 600.0));
        let this = mtm.alloc::<Self>().set_ivars(TerminalViewIvars {
            terminal: terminal.clone(),
            renderer: RefCell::new(Some(renderer)),
            font_size: Cell::new(FONT_SIZE),
            cell_width: Cell::new(cell_width),
            cell_height: Cell::new(cell_height),
            state: state.clone(),
            is_selecting: Cell::new(false),
            auto_scroll_direction: Cell::new(0),
            auto_scroll_col: Cell::new(0),
            auto_scroll_timer: RefCell::new(None),
            marked_text: RefCell::new(String::new()),
            on_right_option: RefCell::new(None),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };

        let view_ptr = &*this as *const _ as usize;
        let reader_state = state.clone();
        std::thread::spawn(move || Self::read_pty_loop(reader, terminal, reader_state, view_ptr));
        Ok(this)
    }

    // Lookout lets no thread poll: the reader asks the main thread to redraw only when output arrives.
    fn read_pty_loop(
        mut reader: Box<dyn Read + Send>,
        terminal: Arc<Mutex<Terminal>>,
        state: Arc<ViewState>,
        view_ptr: usize,
    ) {
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let n = match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                // macOS reports EIO once the child side of the PTY has closed.
                Err(_) => break,
            };
            let events = terminal.lock().process(&buf[..n]);
            for event in events {
                // Only writes are honoured: an OSC 52 read would let any program read the clipboard.
                if let TerminalEvent::ClipboardRequest(ClipboardOperation::Set { data, .. }) = event
                {
                    let text = String::from_utf8_lossy(&data).into_owned();
                    Self::on_main(&state, view_ptr, move |_| clipboard::set_text(&text));
                }
            }
            if !state.needs_redraw.swap(true, Ordering::Relaxed) {
                Self::on_main(&state, view_ptr, |view| view.set_needs_display());
            }
        }
        Self::on_main(&state, view_ptr, |view| {
            if let Some(window) = view.window() {
                window.close();
            }
        });
    }

    fn on_main(
        state: &Arc<ViewState>,
        view_ptr: usize,
        f: impl FnOnce(&TerminalView) + Send + 'static,
    ) {
        let state = state.clone();
        DispatchQueue::main().exec_async(move || {
            // view_invalid is set on the main thread before the view can be freed.
            if !state.view_invalid.load(Ordering::SeqCst) {
                f(unsafe { &*(view_ptr as *const TerminalView) });
            }
        });
    }

    pub fn on_right_option(&self, f: impl Fn(bool) + 'static) {
        self.ivars().on_right_option.replace(Some(Box::new(f)));
    }

    pub fn visible_text(&self) -> String {
        self.screen_text().0
    }

    pub fn row_top(&self, row: usize) -> f64 {
        row as f64 * self.ivars().cell_height.get()
    }

    pub fn type_text(&self, text: &str) {
        self.ivars().terminal.lock().screen_mut().scroll_offset = 0;
        self.write_to_pty(text.as_bytes());
        self.set_needs_display();
    }

    pub fn handle_resize(&self) {
        let frame = self.frame();
        let cell_width = self.ivars().cell_width.get();
        let cell_height = self.ivars().cell_height.get();

        log::debug!(
            "handle_resize: frame={}x{}, cell={}x{}",
            frame.size.width,
            frame.size.height,
            cell_width,
            cell_height
        );

        if cell_width <= 0.0 || cell_height <= 0.0 {
            log::warn!("Invalid cell dimensions: {}x{}", cell_width, cell_height);
            return;
        }

        let cols = (frame.size.width / cell_width).floor() as usize;
        let rows = (frame.size.height / cell_height).floor() as usize;

        if cols > 0 && rows > 0 {
            let mut terminal = self.ivars().terminal.lock();
            terminal.resize(cols, rows);
            drop(terminal);
            log::debug!("Resized terminal to {}x{}", cols, rows);
        }
    }

    fn set_font_size(&self, size: f64) {
        let size = size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
        if size == self.ivars().font_size.get() {
            return;
        }
        let renderer = CGRenderer::new(
            MainThreadMarker::from(self),
            size,
            LINE_HEIGHT,
            &theme(),
            false,
        );
        let (cell_width, cell_height) = renderer.cell_size();
        *self.ivars().renderer.borrow_mut() = Some(renderer);
        self.ivars().font_size.set(size);
        self.ivars().cell_width.set(cell_width);
        self.ivars().cell_height.set(cell_height);
        let mut terminal = self.ivars().terminal.lock();
        terminal.screen_mut().set_cell_height_hint(cell_height);
        terminal.screen_mut().set_cell_width_hint(cell_width);
        drop(terminal);
        self.handle_resize();
        self.set_needs_display();
    }

    fn write_to_pty(&self, data: &[u8]) {
        let mut terminal = self.ivars().terminal.lock();
        if let Err(e) = terminal.write(data) {
            log::error!("Failed to write to PTY: {}", e);
        }
    }

    fn post_selection_changed(&self) {
        let element: &AnyObject = self.as_ref();
        unsafe {
            NSAccessibilityPostNotification(element, NSAccessibilitySelectedTextChangedNotification)
        };
    }

    fn set_needs_display(&self) {
        unsafe {
            let _: () = msg_send![self, setNeedsDisplay: true];
        }
    }

    fn start_auto_scroll(&self, direction: i32) {
        let current = self.ivars().auto_scroll_direction.get();
        if current == direction {
            return;
        }
        self.ivars().auto_scroll_direction.set(direction);

        if let Some(ref timer) = *self.ivars().auto_scroll_timer.borrow() {
            timer.invalidate();
        }

        let timer: Retained<objc2_foundation::NSTimer> = unsafe {
            msg_send![
                class!(NSTimer),
                scheduledTimerWithTimeInterval: 0.05f64,
                target: self,
                selector: sel!(autoScrollFire:),
                userInfo: std::ptr::null::<AnyObject>(),
                repeats: true
            ]
        };
        *self.ivars().auto_scroll_timer.borrow_mut() = Some(timer);
    }

    fn stop_auto_scroll(&self) {
        if self.ivars().auto_scroll_direction.get() == 0 {
            return;
        }
        self.ivars().auto_scroll_direction.set(0);
        if let Some(ref timer) = *self.ivars().auto_scroll_timer.borrow() {
            timer.invalidate();
        }
        *self.ivars().auto_scroll_timer.borrow_mut() = None;
    }

    fn frame(&self) -> NSRect {
        unsafe { msg_send![self, frame] }
    }

    fn convert_point_from_view(&self, point: NSPoint, view: Option<&NSView>) -> NSPoint {
        unsafe { msg_send![self, convertPoint: point, fromView: view] }
    }

    fn report_mouse_button(&self, event: &NSEvent, button: MouseButton, is_drag: bool) -> bool {
        let shift = event
            .modifierFlags()
            .contains(objc2_app_kit::NSEventModifierFlags::Shift);
        let terminal = self.ivars().terminal.lock();
        let mouse_mode = terminal.screen().modes.mouse_mode;
        let sgr_mouse = terminal.screen().modes.sgr_mouse;
        drop(terminal);

        if shift || !mouse::should_capture_mouse(mouse_mode) {
            return false;
        }

        let location = self.convert_point_from_view(event.locationInWindow(), None);
        let col = (location.x / self.ivars().cell_width.get())
            .floor()
            .max(0.0) as usize;
        let row = (location.y / self.ivars().cell_height.get())
            .floor()
            .max(0.0) as usize;
        let modifiers = self.get_mouse_modifiers(event);

        if let Some(seq) =
            mouse::encode_mouse_event(mouse_mode, sgr_mouse, button, col, row, modifiers, is_drag)
        {
            self.write_to_pty(&seq);
        }
        true
    }

    fn get_mouse_modifiers(&self, event: &NSEvent) -> MouseModifiers {
        use objc2_app_kit::NSEventModifierFlags;

        let flags = event.modifierFlags();
        MouseModifiers {
            shift: flags.contains(NSEventModifierFlags::Shift),
            alt: flags.contains(NSEventModifierFlags::Option),
            ctrl: flags.contains(NSEventModifierFlags::Control),
        }
    }

    fn set_tooltip(&self, text: &str) {
        let ns_text = NSString::from_str(text);
        let _: () = unsafe { msg_send![self, setToolTip: &*ns_text] };
    }

    fn clear_tooltip(&self) {
        let _: () = unsafe { msg_send![self, setToolTip: std::ptr::null::<NSString>()] };
    }

    fn open_url(&self, url: &str) {
        use objc2_app_kit::NSWorkspace;
        use objc2_foundation::NSURL;

        let workspace = NSWorkspace::sharedWorkspace();
        if let Some(ns_url) = NSURL::URLWithString(&NSString::from_str(url)) {
            workspace.openURL(&ns_url);
            log::debug!("Opened URL: {}", url);
        } else {
            log::warn!("Failed to parse URL: {}", url);
        }
    }

    fn show_hyperlink_context_menu(&self, event: &NSEvent, url: &str) {
        let mtm = MainThreadMarker::from(self);
        let menu = NSMenu::new(mtm);

        let url_string = NSString::from_str(url);

        let open_item = NSMenuItem::new(mtm);
        open_item.setTitle(&NSString::from_str("Open URL"));
        unsafe {
            open_item.setTarget(Some(self));
            open_item.setAction(Some(sel!(openURL:)));
            open_item.setRepresentedObject(Some(&*url_string));
        }
        menu.addItem(&open_item);

        let copy_item = NSMenuItem::new(mtm);
        copy_item.setTitle(&NSString::from_str("Copy URL"));
        unsafe {
            copy_item.setTarget(Some(self));
            copy_item.setAction(Some(sel!(copyURL:)));
            copy_item.setRepresentedObject(Some(&*url_string));
        }
        menu.addItem(&copy_item);

        NSMenu::popUpContextMenu_withEvent_forView(&menu, event, self);
    }

    fn get_url_from_menu_item(&self, item: &NSMenuItem) -> Option<String> {
        if let Some(obj) = item.representedObject() {
            let ns_str: &NSString = unsafe { &*(&*obj as *const _ as *const NSString) };
            Some(ns_str.to_string())
        } else {
            None
        }
    }
}
