use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{NSControl, NSEvent, NSEventModifierFlags, NSResponder, NSTableView, NSView};
use objc2_foundation::NSRect;
use objc2_quick_look_ui::QLPreviewPanel;

use lookout::file_nav::{self, Mods};

use super::file_list::FileList;

define_class!(
    #[unsafe(super(NSTableView, NSControl, NSView, NSResponder))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutFilesTable"]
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
                _ => {
                    let _: () = unsafe { msg_send![super(self), keyDown: event] };
                }
            }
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
);

impl FilesTable {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let table: Retained<Self> =
            unsafe { msg_send![Self::alloc(mtm), initWithFrame: NSRect::ZERO] };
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
}
