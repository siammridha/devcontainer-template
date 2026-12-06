// Copied from cterm (https://github.com/KarpelesLab/cterm, crates/cterm-cocoa, rev d502d69)
// and trimmed. MIT License, Copyright (c) 2026 Karpelès Lab Inc. See LICENSE-cterm.

//! NSView subclass that renders the terminal using CoreGraphics.

use std::cell::{Cell, RefCell};
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, define_class, msg_send, sel, DefinedClass, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSEvent, NSMenu, NSMenuItem, NSRequestUserAttentionType, NSTextInputClient,
    NSView,
};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSAttributedString, NSObjectProtocol, NSPoint, NSRange, NSRect,
    NSSize, NSString,
};
use parking_lot::Mutex;

use cterm_core::mouse::{self, MouseButton, MouseModifiers};
use cterm_core::pty::PtyConfig;
use cterm_core::screen::{ScreenConfig, SelectionMode};
use cterm_core::term::TerminalEvent;
use cterm_core::Terminal;
use cterm_ui::theme::Theme;

use crate::cg_renderer::CGRenderer;
use crate::{clipboard, keycode};

const FONT: &str = "Menlo";
const FONT_SIZE: f64 = 13.0;

/// Shared state between the view and PTY thread
struct ViewState {
    needs_redraw: AtomicBool,
    pty_closed: AtomicBool,
    /// Set when the view is being deallocated - threads should stop
    view_invalid: AtomicBool,
    /// Current terminal title (updated from PTY thread)
    title: std::sync::RwLock<String>,
    /// Flag indicating title has changed and needs UI update
    title_changed: AtomicBool,
    /// Whether title was explicitly set by user or template (locks out OSC updates)
    title_locked: AtomicBool,
    /// Flag indicating bell was triggered and needs UI update
    bell_changed: AtomicBool,
}

impl Default for ViewState {
    fn default() -> Self {
        Self {
            needs_redraw: AtomicBool::new(false),
            pty_closed: AtomicBool::new(false),
            view_invalid: AtomicBool::new(false),
            title: std::sync::RwLock::new(String::new()),
            title_changed: AtomicBool::new(false),
            title_locked: AtomicBool::new(false),
            bell_changed: AtomicBool::new(false),
        }
    }
}

/// Terminal view state
pub struct TerminalViewIvars {
    terminal: Arc<Mutex<Terminal>>,
    renderer: RefCell<Option<CGRenderer>>,
    cell_width: f64,
    cell_height: f64,
    /// Shared state with PTY thread
    state: Arc<ViewState>,
    /// Whether we're currently in a selection drag
    is_selecting: Cell<bool>,
    /// Auto-scroll direction during selection drag (-1 = up, 0 = none, 1 = down)
    auto_scroll_direction: Cell<i32>,
    /// Last mouse column during auto-scroll drag
    auto_scroll_col: Cell<usize>,
    /// Timer for auto-scroll during selection drag
    auto_scroll_timer: RefCell<Option<Retained<objc2_foundation::NSTimer>>>,
    /// Marked text for IME input (Japanese, Chinese, etc.)
    marked_text: RefCell<String>,
    /// Color palette for HTML export
    color_palette: cterm_core::color::ColorPalette,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "TerminalView"]
    #[ivars = TerminalViewIvars]
    pub struct TerminalView;

    unsafe impl NSObjectProtocol for TerminalView {}

    // Override NSView/NSResponder methods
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
            // Use top-left origin like most UI frameworks
            true
        }

        #[unsafe(method(viewDidMoveToWindow))]
        fn view_did_move_to_window(&self) {
            // Make ourselves first responder when added to window
            if let Some(window) = self.window() {
                window.makeFirstResponder(Some(self));
                // Trigger initial resize to match window content size
                self.handle_resize();
            }
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, new_size: NSSize) {
            // Call super
            let _: () = unsafe { msg_send![super(self), setFrameSize: new_size] };
            // Handle the resize
            self.handle_resize();
        }

        #[unsafe(method(viewWillMoveToWindow:))]
        fn view_will_move_to_window(&self, new_window: Option<&objc2_app_kit::NSWindow>) {
            // If moving to nil window (being removed), mark view as invalid
            // This tells background threads to stop using the view pointer
            if new_window.is_none() {
                log::debug!("View being removed from window, marking invalid");
                self.ivars().state.view_invalid.store(true, Ordering::SeqCst);

                // Take and drop the PTY to close the master FD.
                // This causes the background read thread to get an error/EOF and exit,
                // which drops its Arc<Mutex<Terminal>> and allows full cleanup.
                // Without this, the read thread blocks forever on read() and the FD leaks.
                let _pty = self.ivars().terminal.lock().take_pty();
            }
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty_rect: NSRect) {
            // Clear the redraw flag
            self.ivars().state.needs_redraw.store(false, Ordering::Relaxed);

            if let Some(ref renderer) = *self.ivars().renderer.borrow() {
                let terminal = self.ivars().terminal.lock();
                // Always use full view bounds for rendering to avoid artifacts
                // from partial dirty_rect updates after resize/fullscreen
                let bounds: NSRect = unsafe { msg_send![self, bounds] };
                renderer.render(&terminal, bounds);

                // Render IME marked text if present
                let marked_text = self.ivars().marked_text.borrow();
                if !marked_text.is_empty() {
                    let cursor = &terminal.screen().cursor;
                    renderer.render_marked_text(&marked_text, cursor.row, cursor.col);
                }
            }
        }

        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> objc2::runtime::Bool {
            let modifiers = keycode::modifiers_from_event(event);
            let raw_keycode = event.keyCode();

            // Handle Ctrl+Tab / Ctrl+Shift+Tab for tab switching
            // Tab key is virtual keycode 0x30 on macOS
            if raw_keycode == 0x30 && modifiers.contains(cterm_ui::events::Modifiers::CTRL) {
                if let Some(window) = self.window() {
                    if modifiers.contains(cterm_ui::events::Modifiers::SHIFT) {
                        let _: () = unsafe { msg_send![&*window, selectPreviousTab: std::ptr::null::<objc2::runtime::AnyObject>()] };
                    } else {
                        let _: () = unsafe { msg_send![&*window, selectNextTab: std::ptr::null::<objc2::runtime::AnyObject>()] };
                    }
                }
                return objc2::runtime::Bool::YES;
            }

            objc2::runtime::Bool::NO
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            use cterm_core::term::Key;

            log::debug!("keyDown: keyCode={}, modifiers={:?}", event.keyCode(), event.modifierFlags());

            let modifiers = keycode::modifiers_from_event(event);

            // Let Command+key combinations pass through to the menu system
            // Command is never part of terminal sequences
            if modifiers.contains(cterm_ui::events::Modifiers::SUPER) {
                // Don't handle - let the responder chain process it for menu shortcuts
                return;
            }

            // Check if IME composition is in progress (has marked text)
            let has_marked_text = !self.ivars().marked_text.borrow().is_empty();

            // If IME composition is in progress, route ALL keys through the input method system
            // This allows Enter to confirm composition, arrow keys to navigate candidates, etc.
            if has_marked_text {
                log::debug!("IME composition in progress, routing through interpretKeyEvents");
                let events = NSArray::from_slice(&[event]);
                self.interpretKeyEvents(&events);
                return;
            }

            // Reset scroll offset when any key is pressed (return to current content)
            {
                let mut terminal = self.ivars().terminal.lock();
                if terminal.screen().scroll_offset != 0 {
                    terminal.screen_mut().scroll_offset = 0;
                    drop(terminal);
                    self.set_needs_display();
                }
            }

            // Handle Option+Arrow keys specially to match macOS Terminal.app behavior
            let raw_keycode = event.keyCode();
            if modifiers.contains(cterm_ui::events::Modifiers::ALT) {
                let seq: Option<&[u8]> = match raw_keycode {
                    0x7B => Some(b"\x1bb"),  // Option+Left: backward-word (ESC b)
                    0x7C => Some(b"\x1bf"),  // Option+Right: forward-word (ESC f)
                    0x7E => Some(b"\x1b[A"), // Option+Up: plain up arrow
                    0x7D => Some(b"\x1b[B"), // Option+Down: plain down arrow
                    _ => None,
                };
                if let Some(data) = seq {
                    log::debug!("Option+Arrow -> {:?}", data);
                    self.write_to_pty(data);
                    return;
                }
            }

            // Convert macOS keycode to terminal Key
            let key = match raw_keycode {
                // Arrow keys
                0x7E => Some(Key::Up),
                0x7D => Some(Key::Down),
                0x7B => Some(Key::Left),
                0x7C => Some(Key::Right),
                // Navigation
                0x73 => Some(Key::Home),
                0x77 => Some(Key::End),
                0x74 => Some(Key::PageUp),
                0x79 => Some(Key::PageDown),
                // Editing
                0x72 => Some(Key::Insert),
                0x75 => Some(Key::Delete),
                0x33 => Some(Key::Backspace),
                0x24 => Some(Key::Enter),
                0x30 => Some(Key::Tab),
                0x35 => Some(Key::Escape),
                // Function keys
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

            // Convert cterm_ui Modifiers to cterm_core Modifiers
            let core_mods = cterm_core::term::Modifiers::from_bits_truncate(modifiers.bits());

            // If it's a special key, use Terminal::handle_key to get the escape sequence
            if let Some(key) = key {
                let terminal = self.ivars().terminal.lock();
                if let Some(data) = terminal.handle_key(key, core_mods) {
                    drop(terminal);
                    log::debug!("Special key: {:?} -> {:?}", key, data);
                    self.write_to_pty(&data);
                    return;
                }
            }

            // Handle Ctrl+key combinations - convert to control characters
            if modifiers.contains(cterm_ui::events::Modifiers::CTRL) {
                if let Some(chars) = keycode::characters_ignoring_modifiers(event) {
                    for c in chars.chars() {
                        // Convert letter to control character (Ctrl+C = 0x03, etc.)
                        let ctrl_char = match c.to_ascii_lowercase() {
                            'a'..='z' => (c.to_ascii_lowercase() as u8 - b'a' + 1) as char,
                            '[' => '\x1b',      // Escape
                            '\\' => '\x1c',     // File separator
                            ']' => '\x1d',      // Group separator
                            '^' => '\x1e',      // Record separator
                            '_' => '\x1f',      // Unit separator
                            '?' => '\x7f',      // Delete (Ctrl+?)
                            _ => continue,
                        };
                        log::debug!("Ctrl+{} -> 0x{:02x}", c, ctrl_char as u8);
                        self.write_to_pty(&[ctrl_char as u8]);
                    }
                }
                return;
            }

            // Route through input method system for IME support (Japanese, Chinese, etc.)
            // This will call insertText: for regular characters or setMarkedText: for composing
            log::debug!("Routing key event through interpretKeyEvents for IME");
            let events = NSArray::from_slice(&[event]);
            self.interpretKeyEvents(&events);
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            use objc2_app_kit::NSEventModifierFlags;

            // Convert window coordinates to view coordinates
            let location_in_window = event.locationInWindow();
            let location = self.convert_point_from_view(location_in_window, None);

            // Calculate cell position
            let col = (location.x / self.ivars().cell_width).floor().max(0.0) as usize;
            let row = (location.y / self.ivars().cell_height).floor().max(0.0) as usize;

            // Check for Cmd+click on hyperlinks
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

            // Forward the press to a tracking application (Shift bypasses).
            if self.report_mouse_button(event, MouseButton::Left, false) {
                // Track the drag so mouseDragged/mouseUp keep reporting.
                self.ivars().is_selecting.set(true);
                return;
            }

            // Normal selection mode
            // Determine selection mode based on click count and modifiers
            let click_count = event.clickCount();
            let mode = if flags.contains(NSEventModifierFlags::Option) {
                // Option+drag = block/rectangular selection
                SelectionMode::Block
            } else {
                match click_count {
                    2 => SelectionMode::Word,
                    3 => SelectionMode::Line,
                    _ => SelectionMode::Char,
                }
            };

            // Start selection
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

            // Forward the release to a tracking application (Shift bypasses).
            if self.report_mouse_button(event, MouseButton::Release, false) {
                return;
            }

            // Normal selection mode - check if selection is empty and clear it, or copy to clipboard
            let terminal = self.ivars().terminal.lock();
            if let Some(selection) = &terminal.screen().selection {
                if selection.anchor == selection.end
                    && matches!(
                        selection.mode,
                        SelectionMode::Char | SelectionMode::Block
                    )
                {
                    // Empty char/block selection - clear it
                    // Word/line selections are never "empty" since they select at minimum the clicked word/line
                    drop(terminal);
                    let mut terminal = self.ivars().terminal.lock();
                    terminal.screen_mut().clear_selection();
                    self.set_needs_display();
                } else {
                    // Copy selection to clipboard
                    if let Some(text) = terminal.screen().get_selected_text() {
                        drop(terminal);
                        clipboard::set_text(&text);
                        log::debug!("Copied {} chars to clipboard", text.len());
                    }
                }
            }
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            if !self.ivars().is_selecting.get() {
                return;
            }

            // Convert window coordinates to view coordinates
            let location_in_window = event.locationInWindow();
            let location = self.convert_point_from_view(location_in_window, None);

            // Calculate cell position (clamp to valid range)
            let col = (location.x / self.ivars().cell_width).floor().max(0.0) as usize;
            let row = (location.y / self.ivars().cell_height).floor().max(0.0) as usize;

            // Forward drag motion to a tracking application (ButtonEvent /
            // AnyEvent modes); Shift bypasses so a Shift-drag extends a local
            // text selection instead.
            if self.report_mouse_button(event, MouseButton::Left, true) {
                return;
            }

            // Check if mouse is above or below the view for auto-scroll
            let view_frame: NSRect = unsafe { msg_send![self, frame] };
            let view_height = view_frame.size.height;
            if location.y < 0.0 {
                // Mouse is above the view (flipped coords) - scroll up
                self.ivars().auto_scroll_col.set(col);
                self.start_auto_scroll(-1);
            } else if location.y > view_height {
                // Mouse is below the view - scroll down
                self.ivars().auto_scroll_col.set(col);
                self.start_auto_scroll(1);
            } else {
                // Mouse is within view bounds - stop auto-scroll
                self.stop_auto_scroll();
            }

            // Normal selection mode - extend selection
            let mut terminal = self.ivars().terminal.lock();
            let line = terminal.screen().visible_row_to_absolute_line(row);
            terminal.screen_mut().extend_selection(line, col);
            drop(terminal);

            self.set_needs_display();
        }

        /// Timer callback for auto-scrolling during selection drag
        #[unsafe(method(autoScrollFire:))]
        fn auto_scroll_fire(&self, _timer: &objc2_foundation::NSTimer) {
            let direction = self.ivars().auto_scroll_direction.get();
            if direction == 0 {
                return;
            }

            let col = self.ivars().auto_scroll_col.get();
            let mut terminal = self.ivars().terminal.lock();

            if direction < 0 {
                // Scroll up (into scrollback)
                terminal.scroll_viewport_up(1);
                let line = terminal.screen().visible_row_to_absolute_line(0);
                terminal.screen_mut().extend_selection(line, col);
            } else {
                // Scroll down (towards bottom)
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
            // Movement scales with the wheel/trackpad delta, as the local
            // scrollback path has always done on macOS.
            let count = (delta_y.abs() / 2.0).max(1.0) as usize;

            let terminal = self.ivars().terminal.lock();
            let mouse_mode = terminal.screen().modes.mouse_mode;
            let sgr_mouse = terminal.screen().modes.sgr_mouse;
            let in_alternate_screen = terminal.screen().modes.alternate_screen;
            let alternate_scroll = terminal.screen().modes.alternate_scroll;
            drop(terminal);

            // Shift+wheel always scrolls cterm's own scrollback, overriding any
            // application mouse/alternate-scroll handling (xterm/VTE convention).
            if !shift {
                // 1) Application is tracking the mouse: forward a wheel report.
                if mouse::should_capture_mouse(mouse_mode) {
                    let location_in_window = event.locationInWindow();
                    let location = self.convert_point_from_view(location_in_window, None);
                    let col = (location.x / self.ivars().cell_width).floor().max(0.0) as usize;
                    let row = (location.y / self.ivars().cell_height).floor().max(0.0) as usize;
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

                // 2) Alternate screen + alternate-scroll: translate the wheel into
                //    cursor-key input so pagers (less/man/vim) scroll even when
                //    they don't enable mouse tracking. Respects DECCKM.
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

            // 3) Default: scroll cterm's local scrollback viewport.
            let mut terminal = self.ivars().terminal.lock();
            if up {
                terminal.scroll_viewport_up(count);
            } else {
                terminal.scroll_viewport_down(count);
            }
            drop(terminal);

            self.set_needs_display();
        }

        /// Set up mouse tracking area for hover detection
        #[unsafe(method(updateTrackingAreas))]
        fn update_tracking_areas(&self) {
            use objc2_app_kit::{NSTrackingArea, NSTrackingAreaOptions};

            // Call super first
            let _: () = unsafe { msg_send![super(self), updateTrackingAreas] };

            // Remove existing tracking areas
            let existing: Retained<objc2_foundation::NSArray<NSTrackingArea>> =
                unsafe { msg_send![self, trackingAreas] };
            for area in existing.iter() {
                let _: () = unsafe { msg_send![self, removeTrackingArea: &*area] };
            }

            // Create new tracking area covering the entire view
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

        /// Handle mouse movement for hyperlink hover
        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            let location_in_window = event.locationInWindow();
            let location = self.convert_point_from_view(location_in_window, None);

            let col = (location.x / self.ivars().cell_width).floor().max(0.0) as usize;
            let row = (location.y / self.ivars().cell_height).floor().max(0.0) as usize;

            // Check if we're over a hyperlink
            let terminal = self.ivars().terminal.lock();
            let absolute_line = terminal.screen().visible_row_to_absolute_line(row);

            if let Some(cell) = terminal.screen().get_cell_with_scrollback(absolute_line, col) {
                if let Some(ref hyperlink) = cell.hyperlink {
                    // Show tooltip with URL
                    let uri = hyperlink.uri.clone();
                    drop(terminal);
                    self.set_tooltip(&uri);

                    // Set cursor to pointing hand
                    unsafe {
                        let cursor: Retained<AnyObject> = msg_send![class!(NSCursor), pointingHandCursor];
                        let _: () = msg_send![&*cursor, set];
                    }
                    return;
                }
            }
            drop(terminal);

            // Clear tooltip and reset cursor if not over a hyperlink
            self.clear_tooltip();
            unsafe {
                let cursor: Retained<AnyObject> = msg_send![class!(NSCursor), IBeamCursor];
                let _: () = msg_send![&*cursor, set];
            }
        }

        /// Copy selection to clipboard (Command+C)
        #[unsafe(method(copy:))]
        fn action_copy(&self, _sender: Option<&objc2::runtime::AnyObject>) {
            let terminal = self.ivars().terminal.lock();
            if let Some(text) = terminal.screen().get_selected_text() {
                drop(terminal);
                clipboard::set_text(&text);
                log::debug!("Copied {} chars to clipboard", text.len());
            }
        }

        /// Copy selection to clipboard as HTML (Command+Shift+C)
        #[unsafe(method(copyAsHTML:))]
        fn action_copy_as_html(&self, _sender: Option<&objc2::runtime::AnyObject>) {
            let terminal = self.ivars().terminal.lock();
            let palette = &self.ivars().color_palette;
            if let Some(html) = terminal.screen().get_selected_html(palette) {
                let plain_text = terminal.screen().get_selected_text().unwrap_or_default();
                drop(terminal);
                clipboard::set_html(&html, &plain_text);
                log::debug!("Copied {} chars as HTML to clipboard", html.len());
            }
        }

        /// Paste from clipboard (Command+V)
        #[unsafe(method(paste:))]
        fn action_paste(&self, _sender: Option<&objc2::runtime::AnyObject>) {
            if let Some(text) = clipboard::get_text() {
                // Check if bracketed paste mode is enabled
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

        /// Select all text (Command+A)
        #[unsafe(method(selectAll:))]
        fn action_select_all(&self, _sender: Option<&objc2::runtime::AnyObject>) {
            let mut terminal = self.ivars().terminal.lock();
            let total_lines = terminal.screen().total_lines();
            let width = terminal.screen().width();

            // Select from the first line to the last line
            terminal
                .screen_mut()
                .start_selection(0, 0, SelectionMode::Char);
            terminal
                .screen_mut()
                .extend_selection(total_lines.saturating_sub(1), width.saturating_sub(1));
            drop(terminal);

            self.set_needs_display();
        }

        /// Reset terminal to initial state
        #[unsafe(method(resetTerminal:))]
        fn action_reset_terminal(&self, _sender: Option<&objc2::runtime::AnyObject>) {
            let mut terminal = self.ivars().terminal.lock();
            terminal.screen_mut().reset();
            drop(terminal);
            self.set_needs_display();
            log::debug!("Terminal reset");
        }

        /// Clear screen and reset terminal
        #[unsafe(method(clearAndResetTerminal:))]
        fn action_clear_and_reset_terminal(&self, _sender: Option<&objc2::runtime::AnyObject>) {
            use cterm_core::screen::ClearMode;
            let mut terminal = self.ivars().terminal.lock();
            terminal.screen_mut().clear(ClearMode::All);
            terminal.screen_mut().reset();
            drop(terminal);
            self.set_needs_display();
            log::debug!("Terminal cleared and reset");
        }

        /// Set terminal title via dialog
        #[unsafe(method(setTerminalTitle:))]
        fn action_set_terminal_title(&self, _sender: Option<&objc2::runtime::AnyObject>) {
            use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSAlertStyle, NSTextField};
            use objc2_foundation::{NSRect, NSString};

            let mtm = objc2_foundation::MainThreadMarker::from(self);

            // Create alert with text field for input
            let alert = NSAlert::new(mtm);
            alert.setMessageText(&NSString::from_str("Set Terminal Title"));
            alert.setInformativeText(&NSString::from_str("Enter a new title for this terminal:"));
            alert.setAlertStyle(NSAlertStyle::Informational);
            alert.addButtonWithTitle(&NSString::from_str("OK"));
            alert.addButtonWithTitle(&NSString::from_str("Cancel"));

            // Create text field for input
            let input_frame = NSRect::new(
                objc2_foundation::NSPoint::new(0.0, 0.0),
                objc2_foundation::NSSize::new(300.0, 24.0),
            );
            let input = NSTextField::initWithFrame(mtm.alloc(), input_frame);

            // Get current title as placeholder
            if let Some(window) = self.window() {
                input.setStringValue(&window.title());
            }

            alert.setAccessoryView(Some(&input));

            // Run modal and check result
            let response = alert.runModal();
            if response == NSAlertFirstButtonReturn {
                let new_title = input.stringValue();
                if let Some(window) = self.window() {
                    window.setTitle(&new_title);
                }
                // Lock the title so OSC sequences won't override it
                self.ivars().state.title_locked.store(true, Ordering::Relaxed);
            }
        }

        #[unsafe(method(triggerRedraw))]
        fn trigger_redraw(&self) {
            self.set_needs_display();
        }

        /// Right-click handler for context menu
        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, event: &NSEvent) {
            // A tracking application gets the right button; only fall through to
            // cterm's context menus when reporting is off or Shift is held.
            if self.report_mouse_button(event, MouseButton::Right, false) {
                return;
            }

            // Convert window coordinates to view coordinates
            let location_in_window = event.locationInWindow();
            let location = self.convert_point_from_view(location_in_window, None);

            // Calculate cell position
            let col = (location.x / self.ivars().cell_width).floor().max(0.0) as usize;
            let row = (location.y / self.ivars().cell_height).floor().max(0.0) as usize;

            let terminal = self.ivars().terminal.lock();
            let absolute_line = terminal.screen().visible_row_to_absolute_line(row);

            // Check if we clicked on a hyperlink
            if let Some(cell) = terminal.screen().get_cell_with_scrollback(absolute_line, col) {
                if let Some(ref hyperlink) = cell.hyperlink {
                    let uri = hyperlink.uri.clone();
                    drop(terminal);
                    self.show_hyperlink_context_menu(event, &uri);
                    return;
                }
            }
            drop(terminal);

            // Default: no context menu for now
        }

        /// Forward right-button release to a tracking application.
        #[unsafe(method(rightMouseUp:))]
        fn right_mouse_up(&self, event: &NSEvent) {
            self.report_mouse_button(event, MouseButton::Release, false);
        }

        /// Forward right-button drag motion to a tracking application.
        #[unsafe(method(rightMouseDragged:))]
        fn right_mouse_dragged(&self, event: &NSEvent) {
            self.report_mouse_button(event, MouseButton::Right, true);
        }

        /// Forward middle-button (and other) press to a tracking application.
        #[unsafe(method(otherMouseDown:))]
        fn other_mouse_down(&self, event: &NSEvent) {
            // Only the middle button (buttonNumber 2) is reported; ignore the
            // rest so we don't misencode extra mouse buttons.
            if event.buttonNumber() == 2 {
                self.report_mouse_button(event, MouseButton::Middle, false);
            }
        }

        /// Forward middle-button release to a tracking application.
        #[unsafe(method(otherMouseUp:))]
        fn other_mouse_up(&self, event: &NSEvent) {
            if event.buttonNumber() == 2 {
                self.report_mouse_button(event, MouseButton::Release, false);
            }
        }

        /// Forward middle-button drag motion to a tracking application.
        #[unsafe(method(otherMouseDragged:))]
        fn other_mouse_dragged(&self, event: &NSEvent) {
            if event.buttonNumber() == 2 {
                self.report_mouse_button(event, MouseButton::Middle, true);
            }
        }

        /// Open URL from context menu
        #[unsafe(method(openURL:))]
        fn open_url_action(&self, sender: Option<&NSMenuItem>) {
            let Some(sender) = sender else { return };
            if let Some(url) = self.get_url_from_menu_item(sender) {
                self.open_url(&url);
            }
        }

        /// Copy URL to clipboard from context menu
        #[unsafe(method(copyURL:))]
        fn copy_url_action(&self, sender: Option<&NSMenuItem>) {
            let Some(sender) = sender else { return };
            if let Some(url) = self.get_url_from_menu_item(sender) {
                clipboard::set_text(&url);
                log::debug!("Copied URL to clipboard: {}", url);
            }
        }

        /// Older insertText: method (some input methods use this instead of insertText:replacementRange:)
        /// This is an NSResponder method, not part of NSTextInputClient protocol
        #[unsafe(method(insertText:))]
        fn insert_text(&self, string: &AnyObject) {
            log::debug!("insertText: called (NSResponder method)");
            // Clear marked text and send the text
            self.ivars().marked_text.borrow_mut().clear();

            // Get the string content (could be NSString or NSAttributedString)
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

    // NSTextInputClient protocol for IME support (Japanese, Chinese, Korean, etc.)
    unsafe impl NSTextInputClient for TerminalView {
        #[unsafe(method(insertText:replacementRange:))]
        fn insert_text_replacement_range(
            &self,
            string: &AnyObject,
            _replacement_range: NSRange,
        ) {
            log::debug!("NSTextInputClient: insertText:replacementRange: called");

            // Clear marked text
            self.ivars().marked_text.borrow_mut().clear();

            // Get the string content (could be NSString or NSAttributedString)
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

        /// Called when the input method wants to perform a command (e.g., delete, move cursor)
        #[unsafe(method(doCommandBySelector:))]
        fn do_command_by_selector(&self, selector: objc2::runtime::Sel) {
            log::debug!("NSTextInputClient: doCommandBySelector: {:?}", selector.name());
            // For "noop:" selector, just ignore - this is sent for unhandled keys
            if selector.name().to_str() == Ok("noop:") {
                return;
            }
            // We don't handle any commands - let the responder chain handle them
            // This is important: we need to call super or the input system won't work
            let _: () = unsafe { msg_send![super(self), doCommandBySelector: selector] };
        }

        #[unsafe(method(setMarkedText:selectedRange:replacementRange:))]
        fn set_marked_text_selected_range_replacement_range(
            &self,
            string: &AnyObject,
            _selected_range: NSRange,
            _replacement_range: NSRange,
        ) {
            // Get the string content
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
            // Trigger redraw to show the composition text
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
            // Return an empty array - we don't support any special attributes
            Retained::into_raw(NSArray::new())
        }

        #[unsafe(method(firstRectForCharacterRange:actualRange:))]
        fn first_rect_for_character_range_actual_range(
            &self,
            _range: NSRange,
            _actual_range: *mut NSRange,
        ) -> NSRect {
            // Return the rect where the IME candidate window should appear
            // Use cursor position
            let terminal = self.ivars().terminal.lock();
            let cursor = &terminal.screen().cursor;
            let cell_width = self.ivars().cell_width;
            let cell_height = self.ivars().cell_height;

            let x = cursor.col as f64 * cell_width;
            let y = cursor.row as f64 * cell_height;
            drop(terminal);

            // Convert to screen coordinates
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

impl TerminalView {
    pub fn spawn(
        mtm: MainThreadMarker,
        program: String,
        args: Vec<String>,
    ) -> Result<Retained<Self>, String> {
        let theme = Theme::dark();
        let renderer = CGRenderer::new(mtm, FONT, FONT_SIZE, &theme, false);
        let (cell_width, cell_height) = renderer.cell_size();

        let pty_config = PtyConfig {
            shell: Some(program),
            args,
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
            cell_width,
            cell_height,
            state: state.clone(),
            is_selecting: Cell::new(false),
            auto_scroll_direction: Cell::new(0),
            auto_scroll_col: Cell::new(0),
            auto_scroll_timer: RefCell::new(None),
            marked_text: RefCell::new(String::new()),
            color_palette: theme.colors.clone(),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };

        let view_ptr = &*this as *const _ as usize;
        let reader_state = state.clone();
        std::thread::spawn(move || Self::read_pty_loop(reader, terminal, reader_state));
        this.schedule_redraw_check(view_ptr, state);
        Ok(this)
    }

    fn read_pty_loop(
        mut reader: Box<dyn Read + Send>,
        terminal: Arc<Mutex<Terminal>>,
        state: Arc<ViewState>,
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
            let mut term = terminal.lock();
            for event in term.process(&buf[..n]) {
                match event {
                    TerminalEvent::TitleChanged(title) => {
                        if let Ok(mut current_title) = state.title.write() {
                            *current_title = title;
                        }
                        state.title_changed.store(true, Ordering::Relaxed);
                    }
                    TerminalEvent::Bell => {
                        state.bell_changed.store(true, Ordering::Relaxed);
                    }
                    _ => {}
                }
            }
            drop(term);
            state.needs_redraw.store(true, Ordering::Relaxed);
        }
        state.pty_closed.store(true, Ordering::Relaxed);
    }

    fn schedule_redraw_check(&self, view_ptr: usize, state: Arc<ViewState>) {
        // Start a background thread that periodically triggers redraws on main thread
        std::thread::spawn(move || {
            // Wait briefly for app to initialize
            std::thread::sleep(std::time::Duration::from_millis(100));
            loop {
                std::thread::sleep(std::time::Duration::from_millis(16));

                // Check if view has been invalidated (window closed)
                if state.view_invalid.load(Ordering::SeqCst) {
                    log::debug!("View invalidated, stopping redraw thread");
                    break;
                }

                // Check if PTY closed - if so, close the window
                if state.pty_closed.load(Ordering::Relaxed) {
                    log::info!("PTY closed, closing window");
                    // Only close if view is still valid
                    if !state.view_invalid.load(Ordering::SeqCst) {
                        let state_clone = state.clone();
                        #[allow(deprecated)]
                        dispatch2::Queue::main().exec_async(move || {
                            // Double-check validity on main thread
                            if !state_clone.view_invalid.load(Ordering::SeqCst) && view_ptr != 0 {
                                unsafe {
                                    let view = &*(view_ptr as *const TerminalView);
                                    if let Some(window) = view.window() {
                                        window.close();
                                    }
                                }
                            }
                        });
                    }
                    break;
                }

                // Check for title change (only if title is not locked by user/template)
                if state.title_changed.swap(false, Ordering::Relaxed) {
                    // Only update if title is not locked and view is still valid
                    if !state.title_locked.load(Ordering::Relaxed)
                        && !state.view_invalid.load(Ordering::SeqCst)
                    {
                        // Get the new title
                        let new_title = state.title.read().map(|t| t.clone()).unwrap_or_default();
                        let state_clone = state.clone();
                        #[allow(deprecated)]
                        dispatch2::Queue::main().exec_async(move || {
                            if !state_clone.view_invalid.load(Ordering::SeqCst) && view_ptr != 0 {
                                unsafe {
                                    let view = &*(view_ptr as *const TerminalView);
                                    if let Some(window) = view.window() {
                                        window.setTitle(&NSString::from_str(&new_title));
                                    }
                                }
                            }
                        });
                    }
                }

                // Check for bell
                if state.bell_changed.swap(false, Ordering::Relaxed)
                    && !state.view_invalid.load(Ordering::SeqCst)
                {
                    let state_clone = state.clone();
                    #[allow(deprecated)]
                    dispatch2::Queue::main().exec_async(move || {
                        if !state_clone.view_invalid.load(Ordering::SeqCst) && view_ptr != 0 {
                            unsafe {
                                let view = &*(view_ptr as *const TerminalView);
                                if let Some(window) = view.window() {
                                    // Only show bell indicator if window is not key (not focused)
                                    if !window.isKeyWindow() {
                                        // Get current title and prepend bell emoji if not already present
                                        let current_title: Retained<NSString> =
                                            msg_send![&window, title];
                                        let title_str = current_title.to_string();
                                        if !title_str.starts_with("🔔 ") {
                                            let new_title = format!("🔔 {}", title_str);
                                            window.setTitle(&NSString::from_str(&new_title));
                                        }
                                    }
                                    // Request attention in the dock
                                    let app = NSApplication::sharedApplication(
                                        MainThreadMarker::new().unwrap(),
                                    );
                                    app.requestUserAttention(
                                        NSRequestUserAttentionType::InformationalRequest,
                                    );
                                }
                            }
                        }
                    });
                }

                // Check for redraw
                if state.needs_redraw.swap(false, Ordering::Relaxed) {
                    // Only dispatch if view is still valid
                    if !state.view_invalid.load(Ordering::SeqCst) {
                        let state_clone = state.clone();
                        #[allow(deprecated)]
                        dispatch2::Queue::main().exec_async(move || {
                            // Double-check validity on main thread before accessing view
                            if !state_clone.view_invalid.load(Ordering::SeqCst) && view_ptr != 0 {
                                unsafe {
                                    let view = &*(view_ptr as *const TerminalView);
                                    let _: () = msg_send![view, setNeedsDisplay: true];
                                }
                            }
                        });
                    }
                }
            }
        });
    }

    /// Handle window resize
    pub fn handle_resize(&self) {
        let frame = self.frame();
        let cell_width = self.ivars().cell_width;
        let cell_height = self.ivars().cell_height;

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

    /// Write data to the PTY
    fn write_to_pty(&self, data: &[u8]) {
        let mut terminal = self.ivars().terminal.lock();
        if let Err(e) = terminal.write(data) {
            log::error!("Failed to write to PTY: {}", e);
        }
    }

    /// Request display update
    fn set_needs_display(&self) {
        unsafe {
            let _: () = msg_send![self, setNeedsDisplay: true];
        }
    }

    /// Start auto-scrolling in the given direction (-1 = up, 1 = down)
    fn start_auto_scroll(&self, direction: i32) {
        let current = self.ivars().auto_scroll_direction.get();
        if current == direction {
            return; // Already scrolling in this direction
        }
        self.ivars().auto_scroll_direction.set(direction);

        // Cancel existing timer
        if let Some(ref timer) = *self.ivars().auto_scroll_timer.borrow() {
            timer.invalidate();
        }

        // Create a repeating timer (every 50ms = ~20 lines/sec)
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

    /// Stop auto-scrolling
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

    /// Get frame rectangle
    fn frame(&self) -> NSRect {
        unsafe { msg_send![self, frame] }
    }

    /// Convert point from window coordinates to view coordinates
    fn convert_point_from_view(&self, point: NSPoint, view: Option<&NSView>) -> NSPoint {
        unsafe { msg_send![self, convertPoint: point, fromView: view] }
    }

    /// Forward a mouse button event to a tracking application.
    ///
    /// Returns `true` if the event was consumed — i.e. an application has mouse
    /// reporting enabled and Shift is not held. Holding Shift bypasses reporting
    /// (xterm/VTE convention) so text selection, scrollback, and context menus
    /// keep working while an app grabs the mouse. When this returns `false` the
    /// caller falls back to cterm's own local handling.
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
        let col = (location.x / self.ivars().cell_width).floor().max(0.0) as usize;
        let row = (location.y / self.ivars().cell_height).floor().max(0.0) as usize;
        let modifiers = self.get_mouse_modifiers(event);

        if let Some(seq) =
            mouse::encode_mouse_event(mouse_mode, sgr_mouse, button, col, row, modifiers, is_drag)
        {
            self.write_to_pty(&seq);
        }
        true
    }

    /// Get mouse modifiers from NSEvent
    fn get_mouse_modifiers(&self, event: &NSEvent) -> MouseModifiers {
        use objc2_app_kit::NSEventModifierFlags;

        let flags = event.modifierFlags();
        MouseModifiers {
            shift: flags.contains(NSEventModifierFlags::Shift),
            alt: flags.contains(NSEventModifierFlags::Option),
            ctrl: flags.contains(NSEventModifierFlags::Control),
        }
    }

    /// Set tooltip for the view (shows URL on hyperlink hover)
    fn set_tooltip(&self, text: &str) {
        let ns_text = NSString::from_str(text);
        let _: () = unsafe { msg_send![self, setToolTip: &*ns_text] };
    }

    /// Clear the tooltip
    fn clear_tooltip(&self) {
        let _: () = unsafe { msg_send![self, setToolTip: std::ptr::null::<NSString>()] };
    }

    /// Open a URL in the default browser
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

    /// Show context menu for a hyperlink
    fn show_hyperlink_context_menu(&self, event: &NSEvent, url: &str) {
        let mtm = MainThreadMarker::from(self);
        let menu = NSMenu::new(mtm);

        // Create NSString for the URL to use as represented object
        let url_string = NSString::from_str(url);

        // Open URL
        let open_item = NSMenuItem::new(mtm);
        open_item.setTitle(&NSString::from_str("Open URL"));
        unsafe {
            open_item.setTarget(Some(self));
            open_item.setAction(Some(sel!(openURL:)));
            open_item.setRepresentedObject(Some(&*url_string));
        }
        menu.addItem(&open_item);

        // Copy URL
        let copy_item = NSMenuItem::new(mtm);
        copy_item.setTitle(&NSString::from_str("Copy URL"));
        unsafe {
            copy_item.setTarget(Some(self));
            copy_item.setAction(Some(sel!(copyURL:)));
            copy_item.setRepresentedObject(Some(&*url_string));
        }
        menu.addItem(&copy_item);

        // Show the menu
        NSMenu::popUpContextMenu_withEvent_forView(&menu, event, self);
    }

    /// Get URL string from menu item's represented object
    fn get_url_from_menu_item(&self, item: &NSMenuItem) -> Option<String> {
        if let Some(obj) = item.representedObject() {
            // The represented object is an NSString
            let ns_str: &NSString = unsafe { &*(&*obj as *const _ as *const NSString) };
            Some(ns_str.to_string())
        } else {
            None
        }
    }
}
