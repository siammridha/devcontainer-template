use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2::{
    ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send,
    sel,
};
use objc2_app_kit::{
    NSBox, NSBoxType, NSControl, NSDraggingInfo, NSEvent, NSEventMask, NSEventModifierFlags,
    NSEventTrackingRunLoopMode, NSEventType, NSMenu, NSResponder, NSSpringLoadingDestination,
    NSSpringLoadingOptions, NSTableView, NSTitlePosition, NSView, NSWindow, NSWindowOrderingMode,
};
use objc2_foundation::{NSDate, NSPoint, NSRect, NSSize};
use objc2_quick_look_ui::QLPreviewPanel;

use lookout::file_nav::{self, Mods};

use super::file_list::FileList;
use super::style::{Rgba, WHITE, hex};

const ESCAPE: u16 = 53;

define_class!(
    #[unsafe(super(NSTableView, NSControl, NSView, NSResponder))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutFilesTable"]
    #[ivars = RefCell<Option<String>>]
    pub struct FilesTable;

    impl FilesTable {
        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let flags = event.modifierFlags();
            let mods = Mods {
                shift: flags.contains(NSEventModifierFlags::Shift),
                option: flags.contains(NSEventModifierFlags::Option),
                command: flags.contains(NSEventModifierFlags::Command),
                control: flags.contains(NSEventModifierFlags::Control),
            };
            let chars = event.characters().map(|c| c.to_string()).unwrap_or_default();
            let key = file_nav::key_for(event.keyCode(), &chars, mods);
            match (key, self.list(), self.target()) {
                (Some(key), Some(list), Some(target)) => {
                    list.set_key(key);
                    let _: () = unsafe { msg_send![&*target, filesKey: &*list] };
                }
                (None, Some(list), Some(target)) if event.keyCode() == ESCAPE => {
                    let _: () = unsafe { msg_send![&*target, filesEscape: &*list] };
                }
                _ => {
                    let _: () = unsafe { msg_send![super(self), keyDown: event] };
                }
            }
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let control = event.modifierFlags().contains(NSEventModifierFlags::Control);
            let below_rows = self.rowAtPoint(self.point(event)) == -1;
            match (control, below_rows, self.window(), self.list(), self.target()) {
                (true, ..) => self.rightMouseDown(event),
                (false, true, Some(window), Some(list), Some(target)) => {
                    self.track_box(event, &window, &list, &target);
                }
                _ => {
                    let _: () = unsafe { msg_send![super(self), mouseDown: event] };
                }
            }
        }

        #[unsafe(method_id(menuForEvent:))]
        fn menu_for_event(&self, event: &NSEvent) -> Option<Retained<NSMenu>> {
            self.menu_at(self.rowAtPoint(self.point(event)))
        }

        // The menu tracks until it closes, so the accessibility call must return first.
        #[unsafe(method(accessibilityPerformShowMenu))]
        fn accessibility_perform_show_menu(&self) -> bool {
            let _: () = unsafe {
                msg_send![self, performSelector: sel!(lookoutMenu), withObject: None::<&AnyObject>, afterDelay: 0.0f64]
            };
            true
        }

        #[unsafe(method(lookoutMenu))]
        fn lookout_menu(&self) {
            self.show_menu(-1);
        }

        #[unsafe(method(selectAll:))]
        fn select_all(&self, _sender: Option<&AnyObject>) {
            if let Some(target) = self.target() {
                let _: () = unsafe { msg_send![&*target, selectAll: self] };
            }
        }

        #[unsafe(method(acceptsPreviewPanelControl:))]
        fn accepts_preview_panel_control(&self, _panel: &QLPreviewPanel) -> bool {
            true
        }

        #[unsafe(method(beginPreviewPanelControl:))]
        fn begin_preview_panel_control(&self, panel: &QLPreviewPanel) {
            if let Some(list) = self.list() {
                let delegate: &AnyObject = &list;
                unsafe {
                    panel.setDataSource(Some(ProtocolObject::from_ref(&*list)));
                    panel.setDelegate(Some(delegate));
                }
            }
        }

        #[unsafe(method(endPreviewPanelControl:))]
        fn end_preview_panel_control(&self, panel: &QLPreviewPanel) {
            unsafe {
                panel.setDataSource(None);
                panel.setDelegate(None);
            }
        }
    }

    unsafe impl NSObjectProtocol for FilesTable {}

    unsafe impl NSSpringLoadingDestination for FilesTable {
        #[unsafe(method(springLoadingEntered:))]
        fn spring_loading_entered(
            &self,
            info: &ProtocolObject<dyn NSDraggingInfo>,
        ) -> NSSpringLoadingOptions {
            self.ivars().replace(self.closed_folder_at(info));
            NSSpringLoadingOptions::Enabled
        }

        // Disabling once restarts the system's delay, so each folder waits its own full delay.
        #[unsafe(method(springLoadingUpdated:))]
        fn spring_loading_updated(
            &self,
            info: &ProtocolObject<dyn NSDraggingInfo>,
        ) -> NSSpringLoadingOptions {
            let folder = self.closed_folder_at(info);
            if *self.ivars().borrow() == folder {
                return NSSpringLoadingOptions::Enabled;
            }
            self.ivars().replace(folder);
            NSSpringLoadingOptions::Disabled
        }

        #[unsafe(method(springLoadingActivated:draggingInfo:))]
        fn spring_loading_activated(
            &self,
            activated: bool,
            info: &ProtocolObject<dyn NSDraggingInfo>,
        ) {
            if !activated {
                return;
            }
            if let (Some(list), Some(target)) = (self.list(), self.target())
                && let Some(folder) = list.closed_folder_at(info)
            {
                list.set_spring(folder);
                let _: () = unsafe { msg_send![&*target, filesSpring: &*list] };
            }
        }

        #[unsafe(method(springLoadingHighlightChanged:))]
        fn spring_loading_highlight_changed(&self, _info: &ProtocolObject<dyn NSDraggingInfo>) {}

        #[unsafe(method(draggingEnded:))]
        fn dragging_ended(&self, info: &ProtocolObject<dyn NSDraggingInfo>) {
            if NSTableView::class().responds_to(sel!(draggingEnded:)) {
                let _: () = unsafe { msg_send![super(self), draggingEnded: info] };
            }
            // A drop has already closed them, or will once its promised files arrive.
            if let (Some(list), Some(target)) = (self.list(), self.target())
                && !list.take_drop_accepted()
            {
                let _: () = unsafe { msg_send![&*target, filesDragFinished: &*list] };
            }
        }
    }
);

impl FilesTable {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(RefCell::new(None));
        let table: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        table.setAllowsTypeSelect(false);
        // NSTableView turns off Select All (Cmd+A) unless several rows may be selected.
        table.setAllowsMultipleSelection(true);
        table
    }

    fn list(&self) -> Option<Retained<FileList>> {
        let delegate = unsafe { self.delegate() }?;
        let object: &AnyObject = delegate.as_ref();
        object.downcast_ref::<FileList>().map(|l| l.retain())
    }

    fn closed_folder_at(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> Option<String> {
        self.list()?.closed_folder_at(info)
    }

    /// `row` is -1 for the empty-space menu.
    fn menu_at(&self, row: isize) -> Option<Retained<NSMenu>> {
        let list = self.list()?;
        let target = self.target()?;
        list.set_menu_row(list.row(row));
        unsafe { msg_send![&*target, filesMenu: &*list] }
    }

    /// Shows the menu below `row`, or at the top of the list for -1.
    pub fn show_menu(&self, row: isize) {
        let Some(menu) = self.menu_at(row) else {
            return;
        };
        let at = if row < 0 {
            self.visibleRect().origin
        } else {
            let rect = self.rectOfRow(row);
            NSPoint::new(rect.origin.x, rect.origin.y + rect.size.height)
        };
        menu.popUpMenuPositioningItem_atLocation_inView(None, at, Some(self));
    }

    fn point(&self, event: &NSEvent) -> NSPoint {
        self.convertPoint_fromView(event.locationInWindow(), None)
    }

    fn track_box(&self, event: &NSEvent, window: &NSWindow, list: &FileList, target: &AnyObject) {
        window.makeFirstResponder(Some(self));
        let toggle = event.modifierFlags().contains(NSEventModifierFlags::Command);
        let start = self.point(event);
        let outline = NSBox::new(self.mtm());
        outline.setBoxType(NSBoxType::Custom);
        outline.setTitlePosition(NSTitlePosition::NoTitle);
        outline.setBorderWidth(1.0);
        outline.setBorderColor(&hex(Rgba(WHITE, 0.4)));
        outline.setFillColor(&hex(Rgba(WHITE, 0.12)));
        let mut sent = None;
        let first = NSRect::new(start, NSSize::ZERO);
        self.draw_box(&outline, first, list, target, toggle, &mut sent);
        while let Some(next) = window.nextEventMatchingMask_untilDate_inMode_dequeue(
            NSEventMask::LeftMouseDragged | NSEventMask::LeftMouseUp,
            Some(&NSDate::distantFuture()),
            unsafe { NSEventTrackingRunLoopMode },
            true,
        ) {
            if next.r#type() == NSEventType::LeftMouseUp {
                break;
            }
            self.autoscroll(&next);
            let end = self.point(&next);
            let corner = NSPoint::new(start.x.min(end.x), start.y.min(end.y));
            let size = NSSize::new((end.x - start.x).abs(), (end.y - start.y).abs());
            let rect = NSRect::new(corner, size);
            self.draw_box(&outline, rect, list, target, toggle, &mut sent);
        }
        outline.removeFromSuperview();
        let _: () = unsafe { msg_send![target, filesBoxed: list] };
    }

    // Each send re-reads every open folder, so an unchanged box sends nothing.
    fn draw_box(
        &self,
        outline: &NSBox,
        rect: NSRect,
        list: &FileList,
        target: &AnyObject,
        toggle: bool,
        sent: &mut Option<(Vec<String>, bool)>,
    ) {
        outline.setFrame(rect);
        // An empty rect touches no rows, and a straight up or down drag has no width.
        let band = NSRect::new(
            NSPoint::new(0.0, rect.origin.y),
            NSSize::new(self.bounds().size.width, rect.size.height.max(1.0)),
        );
        let rows = self.rowsInRect(band);
        let paths: Vec<String> = (rows.location..rows.location + rows.length)
            .filter_map(|i| list.row(i as isize))
            .map(|row| row.path)
            .collect();
        let boxed = (paths, toggle);
        if sent.as_ref() != Some(&boxed) {
            list.set_boxed(boxed.0.clone(), toggle);
            let _: () = unsafe { msg_send![target, filesBoxed: list] };
            *sent = Some(boxed);
        }
        // A reload, from this send or from git, puts row views back above the box.
        self.addSubview_positioned_relativeTo(outline, NSWindowOrderingMode::Above, None);
    }
}
