use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSBackingStoreType, NSButton, NSControlTextEditingDelegate, NSLayoutConstraintOrientation,
    NSScrollView, NSTableColumn, NSTableView, NSTableViewDataSource, NSTableViewDelegate,
    NSTextField, NSUserInterfaceLayoutOrientation, NSView, NSWindow, NSWindowDelegate,
    NSWindowStyleMask,
};
use objc2_foundation::{NSInteger, NSNotification, NSPoint, NSRect, NSSize, NSString, ns_string};

use lookout::projects::{self, Project};

use super::{alert, choose_folder, open_project, project_list, stack, update_project_list};

pub struct Ivars {
    window: Retained<NSWindow>,
    table: Retained<NSTableView>,
    open: Retained<NSButton>,
    remove: Retained<NSButton>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutProjectsWindow"]
    #[ivars = Ivars]
    pub struct ProjectsWindow;

    unsafe impl NSObjectProtocol for ProjectsWindow {}

    unsafe impl NSWindowDelegate for ProjectsWindow {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _note: &NSNotification) {
            let ivars = self.ivars();
            unsafe {
                ivars.table.setDataSource(None);
                ivars.table.setDelegate(None);
            }
            ivars.window.setDelegate(None);
            super::projects_window_closed();
        }
    }

    unsafe impl NSTableViewDataSource for ProjectsWindow {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn number_of_rows(&self, _table: &NSTableView) -> NSInteger {
            project_list().len() as NSInteger
        }
    }

    unsafe impl NSControlTextEditingDelegate for ProjectsWindow {}

    unsafe impl NSTableViewDelegate for ProjectsWindow {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for_cell(
            &self,
            _table: &NSTableView,
            column: Option<&NSTableColumn>,
            row: NSInteger,
        ) -> Option<Retained<NSView>> {
            let column = column.map(|c| c.identifier().to_string());
            self.cell(row, column.as_deref())
        }

        #[unsafe(method(tableViewSelectionDidChange:))]
        fn selection_did_change(&self, _note: &NSNotification) {
            self.update_buttons();
        }
    }

    impl ProjectsWindow {
        #[unsafe(method(openProject:))]
        fn open_project_action(&self, _sender: Option<&AnyObject>) {
            let table = &self.ivars().table;
            let row = match table.clickedRow() {
                -1 => table.selectedRow(),
                row => row,
            };
            if let Some(project) = self.project_at(row) {
                open_project(self.mtm(), &project);
            }
        }

        #[unsafe(method(addProject:))]
        fn add_project(&self, _sender: Option<&AnyObject>) {
            let mtm = self.mtm();
            let Some(folder) = choose_folder(mtm, "Add") else {
                return;
            };
            let mut error = None;
            update_project_list(mtm, |list| {
                if let Err(e) = projects::add(list, &folder) {
                    error = Some(e);
                }
            });
            if let Some(e) = error {
                alert(mtm, "Could not add the project", &e);
            }
        }

        #[unsafe(method(removeProject:))]
        fn remove_project(&self, _sender: Option<&AnyObject>) {
            if let Some(project) = self.project_at(self.ivars().table.selectedRow()) {
                update_project_list(self.mtm(), |list| projects::remove(list, &project.path));
            }
        }
    }
);

impl ProjectsWindow {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(560.0, 380.0));
        let style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable
            | NSWindowStyleMask::Resizable;
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                frame,
                style,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(ns_string!("Projects"));

        let table = NSTableView::initWithFrame(NSTableView::alloc(mtm), frame);
        for (id, title, width) in [("name", "Name", 160.0), ("path", "Folder", 360.0)] {
            let column = NSTableColumn::initWithIdentifier(
                NSTableColumn::alloc(mtm),
                &NSString::from_str(id),
            );
            column.setTitle(&NSString::from_str(title));
            column.setWidth(width);
            table.addTableColumn(&column);
        }
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), frame);
        scroll.setDocumentView(Some(&table));
        scroll.setHasVerticalScroller(true);
        scroll
            .setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Vertical);

        let button = |title: &str, action| unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(title),
                None,
                Some(action),
                mtm,
            )
        };
        let add = button("Open Project…", sel!(addProject:));
        let remove = button("Remove", sel!(removeProject:));
        let open = button("Open", sel!(openProject:));
        open.setKeyEquivalent(ns_string!("\r"));
        let spacer = NSView::new(mtm);
        spacer.setContentHuggingPriority_forOrientation(
            1.0,
            NSLayoutConstraintOrientation::Horizontal,
        );
        let buttons = stack(
            mtm,
            NSUserInterfaceLayoutOrientation::Horizontal,
            &[&add, &remove, &spacer, &open],
            12.0,
        );
        let content = stack(
            mtm,
            NSUserInterfaceLayoutOrientation::Vertical,
            &[&scroll, &buttons],
            0.0,
        );
        content.setSpacing(0.0);
        let rows: [&NSView; 2] = [&scroll, &buttons];
        for view in rows {
            view.widthAnchor()
                .constraintEqualToAnchor(&content.widthAnchor())
                .setActive(true);
        }
        window.setContentView(Some(&content));

        let this = Self::alloc(mtm).set_ivars(Ivars {
            window,
            table,
            open,
            remove,
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        let ivars = this.ivars();
        unsafe {
            for b in [&add, &ivars.remove, &ivars.open] {
                b.setTarget(Some(&this));
            }
            ivars
                .table
                .setDataSource(Some(ProtocolObject::from_ref(&*this)));
            ivars
                .table
                .setDelegate(Some(ProtocolObject::from_ref(&*this)));
            ivars.table.setTarget(Some(&this));
            ivars.table.setDoubleAction(Some(sel!(openProject:)));
        }
        ivars
            .window
            .setDelegate(Some(ProtocolObject::from_ref(&*this)));
        ivars.window.center();
        this.update_buttons();
        this
    }

    pub fn show(&self) {
        self.ivars().window.makeKeyAndOrderFront(None);
    }

    pub fn reload(&self) {
        let table = &self.ivars().table;
        table.reloadData();
        unsafe { table.deselectAll(None) };
        self.update_buttons();
    }

    fn cell(&self, row: NSInteger, column: Option<&str>) -> Option<Retained<NSView>> {
        let project = self.project_at(row)?;
        let text = match column {
            Some("path") => project.path.display().to_string(),
            _ => project.name(),
        };
        let field = NSTextField::labelWithString(&NSString::from_str(&text), self.mtm());
        Some(Retained::into_super(Retained::into_super(field)))
    }

    fn project_at(&self, row: NSInteger) -> Option<Project> {
        usize::try_from(row)
            .ok()
            .and_then(|row| project_list().into_iter().nth(row))
    }

    fn update_buttons(&self) {
        let selected = self.ivars().table.selectedRow() >= 0;
        self.ivars().open.setEnabled(selected);
        self.ivars().remove.setEnabled(selected);
    }
}
