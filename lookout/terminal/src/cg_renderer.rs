// Copied from cterm (https://github.com/KarpelesLab/cterm, crates/cterm-cocoa, rev d502d69)
// and trimmed. MIT License, Copyright (c) 2026 Karpelès Lab Inc. See LICENSE-cterm.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_app_kit::{NSFont, NSFontManager, NSFontTraitMask, NSGraphicsContext};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString};

use cterm_core::cell::CellAttrs;
use cterm_core::color::{Color, Rgb};
use cterm_core::drcs::DrcsGlyph;
use cterm_core::Terminal;
use cterm_core::TerminalImage;
use cterm_ui::theme::Theme;

pub struct CGRenderer {
    font: Retained<NSFont>,
    bold_font: Retained<NSFont>,
    italic_font: Retained<NSFont>,
    bold_italic_font: Retained<NSFont>,
    theme: Theme,
    cell_width: f64,
    cell_height: f64,
    text_top: f64,
    text_bottom: f64,
    bold_is_bright: bool,
}

impl CGRenderer {
    pub fn new(
        mtm: MainThreadMarker,
        font_size: f64,
        line_height: f64,
        theme: &Theme,
        bold_is_bright: bool,
    ) -> Self {
        let font = NSFont::monospacedSystemFontOfSize_weight(font_size, 0.0);

        let fm = NSFontManager::sharedFontManager(mtm);
        let bold_font = fm.convertFont_toHaveTrait(&font, NSFontTraitMask::BoldFontMask);
        let italic_font = fm.convertFont_toHaveTrait(&font, NSFontTraitMask::ItalicFontMask);
        let bold_italic_font =
            fm.convertFont_toHaveTrait(&bold_font, NSFontTraitMask::ItalicFontMask);

        let cell_width = Self::get_advance_for_glyph(&font);
        let cell_height = font_size * line_height;
        let glyph_height = font.ascender() - font.descender();
        let text_top = (cell_height - glyph_height) / 2.0;
        let text_bottom = text_top + glyph_height;

        log::debug!(
            "CGRenderer: font_size={}, cell_width={}, cell_height={}",
            font_size,
            cell_width,
            cell_height
        );

        Self {
            font,
            bold_font,
            italic_font,
            bold_italic_font,
            theme: theme.clone(),
            cell_width,
            cell_height,
            text_top,
            text_bottom,
            bold_is_bright,
        }
    }

    fn get_advance_for_glyph(font: &NSFont) -> f64 {
        let advancement: NSSize = unsafe {
            let glyph: u32 = msg_send![font, glyphWithName: &*NSString::from_str("M")];
            msg_send![font, advancementForGlyph: glyph]
        };
        if advancement.width > 0.0 {
            advancement.width
        } else {
            font.pointSize() * 0.6
        }
    }

    pub fn cell_size(&self) -> (f64, f64) {
        (self.cell_width, self.cell_height)
    }

    pub fn render(&self, terminal: &Terminal, bounds: NSRect) {
        let Some(_context) = NSGraphicsContext::currentContext() else {
            log::warn!("No graphics context");
            return;
        };

        let screen = terminal.screen();
        let cols = screen.width();
        let rows = screen.height();

        self.draw_background(bounds);

        for row in 0..rows {
            let absolute_line = screen.visible_row_to_absolute_line(row);

            for col in 0..cols {
                if let Some(cell) = screen.get_cell_with_scrollback(absolute_line, col) {
                    if cell.is_wide_spacer() {
                        continue;
                    }

                    let x = col as f64 * self.cell_width;
                    let y = row as f64 * self.cell_height;

                    let is_selected = screen.is_selected(absolute_line, col);

                    let is_inverted = cell.attrs.contains(CellAttrs::INVERSE) != is_selected;

                    let fg = if self.bold_is_bright && cell.attrs.contains(CellAttrs::BOLD) {
                        match cell.fg {
                            Color::Ansi(ansi) => Color::Ansi(ansi.bright()),
                            Color::Indexed(idx @ 0..=7) => Color::Indexed(idx + 8),
                            other => other,
                        }
                    } else {
                        cell.fg
                    };

                    let (fg_color, bg_color) = if is_inverted {
                        let fg_rgb = if cell.bg.is_default() {
                            self.theme.colors.background
                        } else {
                            self.color_to_rgb(&cell.bg)
                        };
                        let bg_rgb = if fg.is_default() {
                            self.theme.colors.foreground
                        } else {
                            self.color_to_rgb(&fg)
                        };
                        (fg_rgb, bg_rgb)
                    } else {
                        (self.color_to_rgb(&fg), self.color_to_rgb(&cell.bg))
                    };

                    let fg_color = if cell.attrs.contains(CellAttrs::DIM) {
                        Rgb::new(
                            (fg_color.r as f64 * 0.5) as u8,
                            (fg_color.g as f64 * 0.5) as u8,
                            (fg_color.b as f64 * 0.5) as u8,
                        )
                    } else {
                        fg_color
                    };

                    let fg_color = if cell.hyperlink.is_some() && fg.is_default() && !is_inverted {
                        Rgb::new(100, 149, 237)
                    } else {
                        fg_color
                    };

                    let char_width = if cell.is_wide() {
                        self.cell_width * 2.0
                    } else {
                        self.cell_width
                    };

                    if !cell.bg.is_default() || is_inverted || is_selected {
                        self.draw_cell_background_sized(x, y, char_width, &bg_color);
                    }

                    if cell.c != ' ' && cell.c != '\0' {
                        if let Some(glyph) = screen.get_drcs_for_char(cell.c) {
                            self.draw_drcs_glyph(glyph, x, y, &fg_color);
                        } else {
                            self.draw_char_rgb(cell.c, x, y, &fg_color, cell.attrs);
                        }
                    }

                    let has_hyperlink = cell.hyperlink.is_some();
                    if cell.attrs.has_underline() || has_hyperlink {
                        let underline_color = if has_hyperlink {
                            Rgb {
                                r: 100,
                                g: 149,
                                b: 237,
                            }
                        } else if let Some(ref uc) = cell.underline_color {
                            self.color_to_rgb(uc)
                        } else {
                            fg_color
                        };

                        self.draw_underline(
                            x,
                            y,
                            char_width,
                            &underline_color,
                            &cell.attrs,
                            has_hyperlink,
                        );
                    }

                    if cell.attrs.contains(CellAttrs::STRIKETHROUGH) {
                        self.draw_strikethrough(x, y, char_width, &fg_color);
                    }

                    if cell.attrs.contains(CellAttrs::OVERLINE) {
                        self.draw_overline(x, y, char_width, &fg_color);
                    }
                }
            }
        }

        self.render_images(screen);

        let cursor = &screen.cursor;
        if screen.modes.show_cursor && screen.scroll_offset == 0 {
            let cursor_x = cursor.col as f64 * self.cell_width;
            let cursor_y = cursor.row as f64 * self.cell_height;

            let cursor_width = if let Some(cell) = screen.grid().get(cursor.row, cursor.col) {
                if cell.is_wide() {
                    self.cell_width * 2.0
                } else {
                    self.cell_width
                }
            } else {
                self.cell_width
            };

            self.draw_cursor(cursor_x, cursor_y, cursor_width);
        }

        let scrollback_len = screen.scrollback().len();
        if scrollback_len > 0 {
            self.draw_scrollbar(screen, bounds);
        }
    }

    fn draw_scrollbar(&self, screen: &cterm_core::Screen, bounds: NSRect) {
        let scrollback_len = screen.scrollback().len();
        let rows = screen.height();
        let total_lines = scrollback_len + rows;
        let view_height = bounds.size.height;

        let bar_width: f64 = 6.0;
        let bar_inset: f64 = 2.0;
        let bar_x = bounds.origin.x + bounds.size.width - bar_width - bar_inset;
        let min_thumb_height: f64 = 20.0;

        let thumb_height = (rows as f64 / total_lines as f64 * view_height).max(min_thumb_height);

        let scrollable = view_height - thumb_height;
        let fraction = if scrollback_len > 0 {
            screen.scroll_offset as f64 / scrollback_len as f64
        } else {
            0.0
        };
        let thumb_y = (1.0 - fraction) * scrollable;

        let opacity = if screen.scroll_offset > 0 { 0.5 } else { 0.25 };
        let Some(context) = NSGraphicsContext::currentContext() else {
            return;
        };
        unsafe {
            let cg_context: *mut std::ffi::c_void = msg_send![&context, CGContext];

            #[repr(C)]
            #[derive(Copy, Clone)]
            struct CGPoint {
                x: f64,
                y: f64,
            }
            #[repr(C)]
            #[derive(Copy, Clone)]
            struct CGSize {
                width: f64,
                height: f64,
            }
            #[repr(C)]
            #[derive(Copy, Clone)]
            struct CGRect {
                origin: CGPoint,
                size: CGSize,
            }

            type CGPathRef = *const std::ffi::c_void;

            extern "C" {
                fn CGContextSetRGBFillColor(
                    c: *mut std::ffi::c_void,
                    r: f64,
                    g: f64,
                    b: f64,
                    a: f64,
                );
                fn CGContextFillRect(c: *mut std::ffi::c_void, rect: CGRect);
                fn CGContextSaveGState(c: *mut std::ffi::c_void);
                fn CGContextRestoreGState(c: *mut std::ffi::c_void);
                fn CGContextAddPath(c: *mut std::ffi::c_void, path: CGPathRef);
                fn CGContextClip(c: *mut std::ffi::c_void);
                fn CGPathCreateWithRoundedRect(
                    rect: CGRect,
                    corner_width: f64,
                    corner_height: f64,
                    transform: *const std::ffi::c_void,
                ) -> CGPathRef;
                fn CGPathRelease(path: CGPathRef);
            }

            if !cg_context.is_null() {
                let rect = CGRect {
                    origin: CGPoint {
                        x: bar_x,
                        y: thumb_y,
                    },
                    size: CGSize {
                        width: bar_width,
                        height: thumb_height,
                    },
                };
                let radius = bar_width / 2.0;
                let path = CGPathCreateWithRoundedRect(rect, radius, radius, std::ptr::null());
                CGContextSaveGState(cg_context);
                CGContextAddPath(cg_context, path);
                CGContextClip(cg_context);
                CGContextSetRGBFillColor(cg_context, 0.5, 0.5, 0.5, opacity);
                CGContextFillRect(cg_context, rect);
                CGContextRestoreGState(cg_context);
                CGPathRelease(path);
            }
        }
    }

    fn render_images(&self, screen: &cterm_core::Screen) {
        for image in screen.visible_images() {
            if let Some(visible_row) = screen.image_visible_row(image) {
                let x = image.col as f64 * self.cell_width;
                let y = visible_row as f64 * self.cell_height;

                let width = image.pixel_width as f64;
                let height = image.pixel_height as f64;

                self.draw_image(image, x, y, width, height);
            }
        }
    }

    fn draw_image(&self, image: &TerminalImage, x: f64, y: f64, width: f64, height: f64) {
        #[repr(C)]
        #[derive(Copy, Clone)]
        struct CGPoint {
            x: f64,
            y: f64,
        }

        #[repr(C)]
        #[derive(Copy, Clone)]
        struct CGSize {
            width: f64,
            height: f64,
        }

        #[repr(C)]
        #[derive(Copy, Clone)]
        struct CGRect {
            origin: CGPoint,
            size: CGSize,
        }

        extern "C" {
            fn CGDataProviderCreateWithData(
                info: *mut std::ffi::c_void,
                data: *const u8,
                size: usize,
                release_callback: *const std::ffi::c_void,
            ) -> *mut std::ffi::c_void;

            fn CGImageCreate(
                width: usize,
                height: usize,
                bits_per_component: usize,
                bits_per_pixel: usize,
                bytes_per_row: usize,
                color_space: *mut std::ffi::c_void,
                bitmap_info: u32,
                provider: *mut std::ffi::c_void,
                decode: *const f64,
                should_interpolate: bool,
                intent: u32,
            ) -> *mut std::ffi::c_void;

            fn CGContextDrawImage(
                context: *mut std::ffi::c_void,
                rect: CGRect,
                image: *mut std::ffi::c_void,
            );

            fn CGImageRelease(image: *mut std::ffi::c_void);
            fn CGDataProviderRelease(provider: *mut std::ffi::c_void);
            fn CGColorSpaceCreateDeviceRGB() -> *mut std::ffi::c_void;
            fn CGColorSpaceRelease(color_space: *mut std::ffi::c_void);
            fn CGContextSaveGState(context: *mut std::ffi::c_void);
            fn CGContextRestoreGState(context: *mut std::ffi::c_void);
            fn CGContextTranslateCTM(context: *mut std::ffi::c_void, tx: f64, ty: f64);
            fn CGContextScaleCTM(context: *mut std::ffi::c_void, sx: f64, sy: f64);
        }

        unsafe {
            let data_ptr = image.data.as_ptr();
            let data_len = image.data.len();

            let cg_color_space = CGColorSpaceCreateDeviceRGB();
            if cg_color_space.is_null() {
                log::warn!("Failed to create CGColorSpace");
                return;
            }

            let provider = CGDataProviderCreateWithData(
                std::ptr::null_mut(),
                data_ptr,
                data_len,
                std::ptr::null(),
            );

            if provider.is_null() {
                log::warn!("Failed to create CGDataProvider for image");
                CGColorSpaceRelease(cg_color_space);
                return;
            }

            const K_CG_IMAGE_ALPHA_LAST: u32 = 3;
            let cg_image = CGImageCreate(
                image.pixel_width,
                image.pixel_height,
                8,
                32,
                image.pixel_width * 4,
                cg_color_space,
                K_CG_IMAGE_ALPHA_LAST,
                provider,
                std::ptr::null(),
                true,
                0,
            );

            CGDataProviderRelease(provider);
            CGColorSpaceRelease(cg_color_space);

            if cg_image.is_null() {
                log::warn!("Failed to create CGImage");
                return;
            }

            if let Some(context) = NSGraphicsContext::currentContext() {
                let cg_context: *mut std::ffi::c_void = msg_send![&context, CGContext];

                if !cg_context.is_null() {
                    CGContextSaveGState(cg_context);

                    CGContextTranslateCTM(cg_context, x, y + height);
                    CGContextScaleCTM(cg_context, 1.0, -1.0);

                    let draw_rect = CGRect {
                        origin: CGPoint { x: 0.0, y: 0.0 },
                        size: CGSize { width, height },
                    };

                    CGContextDrawImage(cg_context, draw_rect, cg_image);
                    CGContextRestoreGState(cg_context);
                }
            }

            CGImageRelease(cg_image);
        }
    }

    fn draw_background(&self, bounds: NSRect) {
        let bg = &self.theme.colors.background;
        unsafe {
            let color = Self::ns_color(bg.r, bg.g, bg.b);
            let _: () = msg_send![&*color, setFill];
            let _: () = msg_send![class!(NSBezierPath), fillRect: bounds];
        }
    }

    fn draw_cell_background_sized(&self, x: f64, y: f64, width: f64, rgb: &Rgb) {
        let rect = NSRect::new(NSPoint::new(x, y), NSSize::new(width, self.cell_height));
        unsafe {
            let ns_color = Self::ns_color(rgb.r, rgb.g, rgb.b);
            let _: () = msg_send![&*ns_color, setFill];
            let _: () = msg_send![class!(NSBezierPath), fillRect: rect];
        }
    }

    fn draw_char_rgb(&self, ch: char, x: f64, y: f64, rgb: &Rgb, attrs: CellAttrs) {
        let text = NSString::from_str(&ch.to_string());

        let font = match (
            attrs.contains(CellAttrs::BOLD),
            attrs.contains(CellAttrs::ITALIC),
        ) {
            (true, true) => &self.bold_italic_font,
            (true, false) => &self.bold_font,
            (false, true) => &self.italic_font,
            (false, false) => &self.font,
        };

        unsafe {
            let ns_color = Self::ns_color(rgb.r, rgb.g, rgb.b);

            let font_key = NSString::from_str("NSFont");
            let color_key = NSString::from_str("NSColor");

            let keys: [&AnyObject; 2] = [
                std::mem::transmute::<&NSString, &AnyObject>(&font_key),
                std::mem::transmute::<&NSString, &AnyObject>(&color_key),
            ];
            let values: [&AnyObject; 2] = [&**font, &*ns_color];

            let dict: Retained<AnyObject> = msg_send![
                class!(NSDictionary),
                dictionaryWithObjects: values.as_ptr(),
                forKeys: keys.as_ptr(),
                count: 2usize
            ];

            let point = NSPoint::new(x, y + self.text_top);
            let _: () = msg_send![&*text, drawAtPoint: point, withAttributes: &*dict];
        }
    }

    fn draw_drcs_glyph(&self, glyph: &DrcsGlyph, x: f64, y: f64, rgb: &Rgb) {
        let scale_x = self.cell_width / glyph.width as f64;
        let scale_y = self.cell_height / glyph.height as f64;

        unsafe {
            let ns_color = Self::ns_color(rgb.r, rgb.g, rgb.b);
            let _: () = msg_send![&*ns_color, setFill];

            for gy in 0..glyph.height {
                for gx in 0..glyph.width {
                    if glyph.get_pixel(gx, gy) {
                        let px = x + gx as f64 * scale_x;
                        let py = y + gy as f64 * scale_y;
                        let rect = NSRect::new(
                            NSPoint::new(px, py),
                            NSSize::new(scale_x.ceil(), scale_y.ceil()),
                        );
                        let _: () = msg_send![class!(NSBezierPath), fillRect: rect];
                    }
                }
            }
        }
    }

    fn draw_cursor(&self, x: f64, y: f64, width: f64) {
        let cursor_color = &self.theme.colors.cursor;
        let rect = NSRect::new(NSPoint::new(x, y), NSSize::new(width, self.cell_height));
        unsafe {
            let color = Self::ns_color_alpha(cursor_color.r, cursor_color.g, cursor_color.b, 0.7);
            let _: () = msg_send![&*color, setFill];
            let _: () = msg_send![class!(NSBezierPath), fillRect: rect];
        }
    }

    fn draw_underline(
        &self,
        x: f64,
        y: f64,
        width: f64,
        rgb: &Rgb,
        attrs: &CellAttrs,
        is_hyperlink: bool,
    ) {
        let underline_y = y + self.text_bottom - 2.0;
        let thickness = 1.0;

        unsafe {
            let color = Self::ns_color(rgb.r, rgb.g, rgb.b);
            let _: () = msg_send![&*color, setStroke];

            if is_hyperlink || attrs.contains(CellAttrs::UNDERLINE) {
                let path: Retained<AnyObject> = msg_send![class!(NSBezierPath), bezierPath];
                let _: () = msg_send![&*path, setLineWidth: thickness];
                let _: () = msg_send![&*path, moveToPoint: NSPoint::new(x, underline_y)];
                let _: () = msg_send![&*path, lineToPoint: NSPoint::new(x + width, underline_y)];
                let _: () = msg_send![&*path, stroke];
            } else if attrs.contains(CellAttrs::DOUBLE_UNDERLINE) {
                let path: Retained<AnyObject> = msg_send![class!(NSBezierPath), bezierPath];
                let _: () = msg_send![&*path, setLineWidth: thickness];
                let _: () = msg_send![&*path, moveToPoint: NSPoint::new(x, underline_y)];
                let _: () = msg_send![&*path, lineToPoint: NSPoint::new(x + width, underline_y)];
                let _: () = msg_send![&*path, moveToPoint: NSPoint::new(x, underline_y - 2.0)];
                let _: () =
                    msg_send![&*path, lineToPoint: NSPoint::new(x + width, underline_y - 2.0)];
                let _: () = msg_send![&*path, stroke];
            } else if attrs.contains(CellAttrs::CURLY_UNDERLINE) {
                let path: Retained<AnyObject> = msg_send![class!(NSBezierPath), bezierPath];
                let _: () = msg_send![&*path, setLineWidth: thickness];
                let wave_width = width / 4.0;
                let wave_height = 1.5;
                let _: () = msg_send![&*path, moveToPoint: NSPoint::new(x, underline_y)];
                for i in 0..4 {
                    let x1 = x + (i as f64 + 0.5) * wave_width;
                    let y1 = underline_y
                        + if i % 2 == 0 {
                            -wave_height
                        } else {
                            wave_height
                        };
                    let x2 = x + (i as f64 + 1.0) * wave_width;
                    let y2 = underline_y;
                    let _: () = msg_send![&*path, curveToPoint: NSPoint::new(x2, y2),
                        controlPoint1: NSPoint::new(x1, y1),
                        controlPoint2: NSPoint::new(x1, y1)];
                }
                let _: () = msg_send![&*path, stroke];
            } else if attrs.contains(CellAttrs::DOTTED_UNDERLINE) {
                let path: Retained<AnyObject> = msg_send![class!(NSBezierPath), bezierPath];
                let _: () = msg_send![&*path, setLineWidth: thickness];
                let pattern: [f64; 2] = [2.0, 2.0];
                let _: () =
                    msg_send![&*path, setLineDash: pattern.as_ptr(), count: 2usize, phase: 0.0f64];
                let _: () = msg_send![&*path, moveToPoint: NSPoint::new(x, underline_y)];
                let _: () = msg_send![&*path, lineToPoint: NSPoint::new(x + width, underline_y)];
                let _: () = msg_send![&*path, stroke];
            } else if attrs.contains(CellAttrs::DASHED_UNDERLINE) {
                let path: Retained<AnyObject> = msg_send![class!(NSBezierPath), bezierPath];
                let _: () = msg_send![&*path, setLineWidth: thickness];
                let pattern: [f64; 2] = [4.0, 2.0];
                let _: () =
                    msg_send![&*path, setLineDash: pattern.as_ptr(), count: 2usize, phase: 0.0f64];
                let _: () = msg_send![&*path, moveToPoint: NSPoint::new(x, underline_y)];
                let _: () = msg_send![&*path, lineToPoint: NSPoint::new(x + width, underline_y)];
                let _: () = msg_send![&*path, stroke];
            }
        }
    }

    fn draw_strikethrough(&self, x: f64, y: f64, width: f64, rgb: &Rgb) {
        let strike_y = y + self.cell_height * 0.5;
        unsafe {
            let color = Self::ns_color(rgb.r, rgb.g, rgb.b);
            let _: () = msg_send![&*color, setStroke];
            let path: Retained<AnyObject> = msg_send![class!(NSBezierPath), bezierPath];
            let _: () = msg_send![&*path, setLineWidth: 1.0f64];
            let _: () = msg_send![&*path, moveToPoint: NSPoint::new(x, strike_y)];
            let _: () = msg_send![&*path, lineToPoint: NSPoint::new(x + width, strike_y)];
            let _: () = msg_send![&*path, stroke];
        }
    }

    fn draw_overline(&self, x: f64, y: f64, width: f64, rgb: &Rgb) {
        let overline_y = y + self.text_top + 1.0;
        unsafe {
            let color = Self::ns_color(rgb.r, rgb.g, rgb.b);
            let _: () = msg_send![&*color, setStroke];
            let path: Retained<AnyObject> = msg_send![class!(NSBezierPath), bezierPath];
            let _: () = msg_send![&*path, setLineWidth: 1.0f64];
            let _: () = msg_send![&*path, moveToPoint: NSPoint::new(x, overline_y)];
            let _: () = msg_send![&*path, lineToPoint: NSPoint::new(x + width, overline_y)];
            let _: () = msg_send![&*path, stroke];
        }
    }

    fn ns_color(r: u8, g: u8, b: u8) -> Retained<AnyObject> {
        Self::ns_color_alpha(r, g, b, 1.0)
    }

    fn ns_color_alpha(r: u8, g: u8, b: u8, a: f64) -> Retained<AnyObject> {
        unsafe {
            msg_send![
                class!(NSColor),
                colorWithRed: r as f64 / 255.0,
                green: g as f64 / 255.0,
                blue: b as f64 / 255.0,
                alpha: a
            ]
        }
    }

    fn color_to_rgb(&self, color: &Color) -> Rgb {
        match color {
            Color::Default => self.theme.colors.foreground,
            Color::Rgb(rgb) => *rgb,
            Color::Ansi(ansi) => self.theme.colors.ansi[*ansi as usize],
            Color::Indexed(idx) => self.index_to_rgb(*idx),
        }
    }

    fn index_to_rgb(&self, idx: u8) -> Rgb {
        match idx {
            0..=15 => self.theme.colors.ansi[idx as usize],
            16..=231 => {
                let n = idx - 16;
                let b = (n % 6) * 51;
                let g = ((n / 6) % 6) * 51;
                let r = (n / 36) * 51;
                Rgb::new(r, g, b)
            }
            232..=255 => {
                let gray = (idx - 232) * 10 + 8;
                Rgb::new(gray, gray, gray)
            }
        }
    }

    pub fn render_marked_text(&self, text: &str, cursor_row: usize, cursor_col: usize) {
        if text.is_empty() {
            return;
        }

        let x = cursor_col as f64 * self.cell_width;
        let y = cursor_row as f64 * self.cell_height;

        let char_count: usize = text.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum();
        let text_width = char_count as f64 * self.cell_width;

        let bg_rect = NSRect::new(
            NSPoint::new(x, y),
            NSSize::new(text_width, self.cell_height),
        );
        unsafe {
            let bg_color = Self::ns_color_alpha(255, 255, 200, 0.9);
            let _: () = msg_send![&*bg_color, setFill];
            let _: () = msg_send![class!(NSBezierPath), fillRect: bg_rect];
        }

        let ns_text = NSString::from_str(text);
        unsafe {
            let text_color = Self::ns_color(0, 0, 0);

            let font_key = NSString::from_str("NSFont");
            let color_key = NSString::from_str("NSColor");

            let keys: [&AnyObject; 2] = [
                std::mem::transmute::<&NSString, &AnyObject>(&font_key),
                std::mem::transmute::<&NSString, &AnyObject>(&color_key),
            ];
            let values: [&AnyObject; 2] = [&*self.font, &*text_color];

            let dict: Retained<AnyObject> = msg_send![
                class!(NSDictionary),
                dictionaryWithObjects: values.as_ptr(),
                forKeys: keys.as_ptr(),
                count: 2usize
            ];

            let point = NSPoint::new(x, y + self.text_top);
            let _: () = msg_send![&*ns_text, drawAtPoint: point, withAttributes: &*dict];
        }

        let underline_rect = NSRect::new(
            NSPoint::new(x, y + self.text_bottom - 2.0),
            NSSize::new(text_width, 2.0),
        );
        unsafe {
            let underline_color = Self::ns_color(0, 100, 200);
            let _: () = msg_send![&*underline_color, setFill];
            let _: () = msg_send![class!(NSBezierPath), fillRect: underline_rect];
        }
    }
}
