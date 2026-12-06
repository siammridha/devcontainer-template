use std::cell::{Cell, RefCell};
use std::time::Instant;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBackingStoreType, NSButton, NSColor, NSControlTextEditingDelegate,
    NSLayoutConstraintOrientation, NSScrollView, NSSplitView, NSSplitViewDividerStyle,
    NSTableColumn, NSTableView, NSTableViewDataSource, NSTableViewDelegate, NSTableViewStyle,
    NSTextField, NSUserInterfaceLayoutOrientation, NSView, NSWindow, NSWindowDelegate,
    NSWindowStyleMask,
};
use objc2_foundation::{NSInteger, NSNotification, NSPoint, NSRect, NSSize, NSString, ns_string};

use lookout::container::{
    Cmd, Output, State, last_lines, parse_state, rebuild_cmd, start_cmd, start_kiri_cmd, state_cmd,
    stop_cmd,
};
use lookout::projects::Project;
use lookout::refresh::Throttle;

use super::{in_background, stack};

const VIEWS: [(&str, &str); 6] = [
    ("Changes", "M3"),
    ("Files", "M3"),
    ("History", "M5"),
    ("Sessions", "M2"),
    ("Tasks", "M2"),
    ("Ports", "M6"),
];

pub struct Ivars {
    project: Project,
    window: Retained<NSWindow>,
    state_label: Retained<NSTextField>,
    error_label: Retained<NSTextField>,
    start: Retained<NSButton>,
    stop: Retained<NSButton>,
    rebuild: Retained<NSButton>,
    start_kiri: Retained<NSButton>,
    sidebar: Retained<NSTableView>,
    detail: Retained<NSTextField>,
    state: RefCell<Option<State>>,
    busy: Cell<bool>,
    reading: Cell<bool>,
    reread: Cell<bool>,
    throttle: RefCell<Throttle>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutProjectWindow"]
    #[ivars = Ivars]
    pub struct ProjectWindow;

    unsafe impl NSObjectProtocol for ProjectWindow {}

    unsafe impl NSWindowDelegate for ProjectWindow {
        #[unsafe(method(windowDidBecomeKey:))]
        fn window_did_become_key(&self, _note: &NSNotification) {
            self.refresh(false);
        }

        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _note: &NSNotification) {
            let ivars = self.ivars();
            unsafe {
                ivars.sidebar.setDataSource(None);
                ivars.sidebar.setDelegate(None);
            }
            ivars.window.setDelegate(None);
            super::project_window_closed(&ivars.project.path);
        }
    }

    unsafe impl NSTableViewDataSource for ProjectWindow {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn number_of_rows(&self, _table: &NSTableView) -> NSInteger {
            VIEWS.len() as NSInteger
        }
    }

    unsafe impl NSControlTextEditingDelegate for ProjectWindow {}

    unsafe impl NSTableViewDelegate for ProjectWindow {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for_cell(
            &self,
            _table: &NSTableView,
            _column: Option<&NSTableColumn>,
            row: NSInteger,
        ) -> Option<Retained<NSView>> {
            self.label(row)
        }

        #[unsafe(method(tableViewSelectionDidChange:))]
        fn selection_did_change(&self, _note: &NSNotification) {
            self.show_selected_view();
        }
    }

    impl ProjectWindow {
        #[unsafe(method(refresh:))]
        fn refresh_action(&self, _sender: Option<&AnyObject>) {
            self.refresh(false);
        }

        #[unsafe(method(startContainer:))]
        fn start_container(&self, _sender: Option<&AnyObject>) {
            self.run_action("Starting…", start_cmd(&self.ivars().project.path));
        }

        #[unsafe(method(stopContainer:))]
        fn stop_container(&self, _sender: Option<&AnyObject>) {
            if let Some(State::Running { id }) = self.ivars().state.borrow().clone() {
                self.run_action("Stopping…", stop_cmd(&id));
            }
        }

        #[unsafe(method(rebuildContainer:))]
        fn rebuild_container(&self, _sender: Option<&AnyObject>) {
            self.run_action("Rebuilding…", rebuild_cmd(&self.ivars().project.path));
        }

        #[unsafe(method(startKiri:))]
        fn start_kiri_action(&self, _sender: Option<&AnyObject>) {
            self.run_action("Starting Kiri…", start_kiri_cmd());
        }
    }
);

impl ProjectWindow {
    pub fn new(mtm: MainThreadMarker, project: Project) -> Retained<Self> {
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(900.0, 600.0));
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
        window.setTitle(&NSString::from_str(&format!(
            "Lookout — {}",
            project.name()
        )));

        let state_label = NSTextField::labelWithString(ns_string!("Reading container state…"), mtm);
        state_label.setContentHuggingPriority_forOrientation(
            1.0,
            NSLayoutConstraintOrientation::Horizontal,
        );
        let button = |title: &str, action: Sel| unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(title),
                None,
                Some(action),
                mtm,
            )
        };
        let start_kiri = button("Start Kiri", sel!(startKiri:));
        let start = button("Start", sel!(startContainer:));
        let stop = button("Stop", sel!(stopContainer:));
        let rebuild = button("Rebuild", sel!(rebuildContainer:));
        let bar = stack(
            mtm,
            NSUserInterfaceLayoutOrientation::Horizontal,
            &[&state_label, &start_kiri, &start, &stop, &rebuild],
            12.0,
        );

        let error_label = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error_label.setTextColor(Some(&NSColor::systemRedColor()));
        error_label.setSelectable(true);
        let error_row = stack(
            mtm,
            NSUserInterfaceLayoutOrientation::Horizontal,
            &[&error_label],
            12.0,
        );
        error_row.setHidden(true);

        let sidebar = NSTableView::initWithFrame(NSTableView::alloc(mtm), frame);
        let column =
            NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), ns_string!("view"));
        sidebar.addTableColumn(&column);
        sidebar.setHeaderView(None);
        sidebar.setStyle(NSTableViewStyle::SourceList);
        let sidebar_scroll = NSScrollView::initWithFrame(
            NSScrollView::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(180.0, 500.0)),
        );
        sidebar_scroll.setDocumentView(Some(&sidebar));

        let detail_box = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(720.0, 500.0)),
        );
        let detail = NSTextField::labelWithString(ns_string!(""), mtm);
        detail.setTextColor(Some(&NSColor::secondaryLabelColor()));
        detail.setFrame(NSRect::new(
            NSPoint::new(0.0, 240.0),
            NSSize::new(720.0, 20.0),
        ));
        detail.setAlignment(objc2_app_kit::NSTextAlignment::Center);
        detail.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewMinYMargin
                | NSAutoresizingMaskOptions::ViewMaxYMargin,
        );
        detail_box.addSubview(&detail);

        let split = NSSplitView::initWithFrame(NSSplitView::alloc(mtm), frame);
        split.setVertical(true);
        split.setDividerStyle(NSSplitViewDividerStyle::Thin);
        split.addArrangedSubview(&sidebar_scroll);
        split.addArrangedSubview(&detail_box);
        split.setHoldingPriority_forSubviewAtIndex(260.0, 0);
        split
            .setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Vertical);

        let content = stack(
            mtm,
            NSUserInterfaceLayoutOrientation::Vertical,
            &[&bar, &error_row, &split],
            0.0,
        );
        content.setSpacing(0.0);
        let rows: [&NSView; 3] = [&bar, &error_row, &split];
        for view in rows {
            view.widthAnchor()
                .constraintEqualToAnchor(&content.widthAnchor())
                .setActive(true);
        }
        window.setContentView(Some(&content));

        let this = Self::alloc(mtm).set_ivars(Ivars {
            project,
            window,
            state_label,
            error_label,
            start,
            stop,
            rebuild,
            start_kiri,
            sidebar,
            detail,
            state: RefCell::new(None),
            busy: Cell::new(false),
            reading: Cell::new(false),
            reread: Cell::new(false),
            throttle: RefCell::new(Throttle::default()),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        let ivars = this.ivars();
        unsafe {
            for b in [&ivars.start_kiri, &ivars.start, &ivars.stop, &ivars.rebuild] {
                b.setTarget(Some(&this));
            }
            ivars
                .sidebar
                .setDataSource(Some(ProtocolObject::from_ref(&*this)));
            ivars
                .sidebar
                .setDelegate(Some(ProtocolObject::from_ref(&*this)));
        }
        ivars
            .window
            .setDelegate(Some(ProtocolObject::from_ref(&*this)));
        split.setPosition_ofDividerAtIndex(180.0, 0);
        this.apply_state();
        ivars.window.center();
        this
    }

    fn label(&self, row: NSInteger) -> Option<Retained<NSView>> {
        let (name, _) = VIEWS.get(usize::try_from(row).ok()?)?;
        let field = NSTextField::labelWithString(&NSString::from_str(name), self.mtm());
        Some(Retained::into_super(Retained::into_super(field)))
    }

    pub fn show(&self) {
        self.ivars().window.makeKeyAndOrderFront(None);
    }

    fn refresh(&self, force: bool) {
        let ivars = self.ivars();
        if ivars.reading.get() && force {
            ivars.reread.set(true);
        }
        if ivars.busy.get() || ivars.reading.get() {
            return;
        }
        let mut throttle = ivars.throttle.borrow_mut();
        if force {
            throttle.reset();
        }
        if !throttle.should_run(Instant::now()) {
            return;
        }
        drop(throttle);
        ivars.reading.set(true);
        let cmd = state_cmd(&ivars.project.path);
        in_background(
            self,
            self.mtm(),
            move || {
                let out = cmd.run();
                (parse_state(out.ok, &out.stdout), out.stderr)
            },
            |this, (state, stderr)| {
                let ivars = this.ivars();
                ivars.reading.set(false);
                // A read that started before an action finished shows the old state.
                if ivars.busy.get() || ivars.reread.replace(false) {
                    this.refresh(true);
                    return;
                }
                if state == State::KiriDown && !stderr.trim().is_empty() {
                    this.show_error(Some(&last_lines(&stderr, 5)));
                }
                *ivars.state.borrow_mut() = Some(state);
                this.apply_state();
            },
        );
    }

    fn run_action(&self, doing: &str, cmd: Cmd) {
        let ivars = self.ivars();
        if ivars.busy.get() {
            return;
        }
        ivars.busy.set(true);
        ivars.state_label.setStringValue(&NSString::from_str(doing));
        self.show_error(None);
        self.apply_state();
        in_background(
            self,
            self.mtm(),
            move || cmd.run(),
            |this, out: Output| {
                this.ivars().busy.set(false);
                if !out.ok {
                    let text = if out.stderr.trim().is_empty() {
                        &out.stdout
                    } else {
                        &out.stderr
                    };
                    this.show_error(Some(&last_lines(text, 5)));
                }
                this.refresh(true);
            },
        );
    }

    fn apply_state(&self) {
        let ivars = self.ivars();
        let state = ivars.state.borrow();
        let busy = ivars.busy.get();
        let actions = state.as_ref().map(State::actions).unwrap_or_default();
        if !busy && let Some(state) = state.as_ref() {
            ivars
                .state_label
                .setStringValue(&NSString::from_str(&format!(
                    "Container: {}",
                    state.label()
                )));
        }
        ivars.start.setEnabled(!busy && actions.start);
        ivars.stop.setEnabled(!busy && actions.stop);
        ivars.rebuild.setEnabled(!busy && actions.rebuild);
        ivars.start_kiri.setEnabled(!busy);
        ivars.start_kiri.setHidden(!actions.start_kiri);
    }

    fn show_error(&self, text: Option<&str>) {
        let ivars = self.ivars();
        ivars
            .error_label
            .setStringValue(&NSString::from_str(text.unwrap_or("")));
        if let Some(row) = unsafe { ivars.error_label.superview() } {
            row.setHidden(text.is_none());
        }
    }

    fn show_selected_view(&self) {
        let ivars = self.ivars();
        let text = usize::try_from(ivars.sidebar.selectedRow())
            .ok()
            .and_then(|row| VIEWS.get(row))
            .map(|(name, milestone)| format!("{name} is built in milestone {milestone}."))
            .unwrap_or_default();
        ivars.detail.setStringValue(&NSString::from_str(&text));
    }
}
