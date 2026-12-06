use std::cell::{Cell, RefCell};
use std::time::Instant;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBackingStoreType, NSButton, NSColor, NSControlTextEditingDelegate,
    NSFont, NSImage, NSImageView, NSLayoutAttribute, NSLayoutConstraintOrientation, NSScrollView,
    NSSplitView, NSSplitViewDividerStyle, NSTableColumn, NSTableView, NSTableViewDataSource,
    NSTableViewDelegate, NSTableViewStyle, NSTextField, NSUserInterfaceLayoutOrientation, NSView,
    NSWindow, NSWindowDelegate, NSWindowStyleMask,
};
use objc2_foundation::{NSInteger, NSNotification, NSPoint, NSRect, NSSize, NSString, ns_string};

use lookout::container::{
    Cmd, Output, State, Toggle, kiri_status_cmd, kiri_stopped, last_lines, parse_state,
    rebuild_cmd, start_cmd, start_kiri_cmd, state_cmd, stop_cmd,
};
use lookout::projects::Project;
use lookout::refresh::Throttle;

use super::{in_background, stack};

const VIEWS: [(&str, &str, &str); 6] = [
    ("Files", "folder", "M3"),
    ("Changes", "arrow.triangle.branch", "M3"),
    ("History", "clock", "M5"),
    ("Sessions", "terminal", "M2"),
    ("Tasks", "play", "M2"),
    ("Ports", "globe", "M6"),
];

pub struct Ivars {
    project: Project,
    window: Retained<NSWindow>,
    dot: Retained<NSTextField>,
    line: Retained<NSTextField>,
    error_label: Retained<NSTextField>,
    toggle: Retained<NSButton>,
    rebuild: Retained<NSButton>,
    sidebar: Retained<NSTableView>,
    detail: Retained<NSTextField>,
    state: RefCell<Option<State>>,
    doing: Cell<Option<&'static str>>,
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

        #[unsafe(method(toggleContainer:))]
        fn toggle_container(&self, _sender: Option<&AnyObject>) {
            let Some(state) = self.ivars().state.borrow().clone() else {
                return;
            };
            match (state.toggle(), state) {
                (Toggle::Stop, State::Running { id }) => self.run_action("stopping…", stop_cmd(&id)),
                (Toggle::Start, _) => {
                    self.run_action("starting…", start_cmd(&self.ivars().project.path))
                }
                (Toggle::StartKiri, _) => self.run_action("starting Kiri…", start_kiri_cmd()),
                _ => {}
            }
        }

        #[unsafe(method(rebuildContainer:))]
        fn rebuild_container(&self, _sender: Option<&AnyObject>) {
            self.run_action("rebuilding…", rebuild_cmd(&self.ivars().project.path));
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

        let dot = NSTextField::labelWithString(ns_string!("●"), mtm);
        let name = NSTextField::labelWithString(&NSString::from_str(&project.name()), mtm);
        name.setFont(Some(&NSFont::boldSystemFontOfSize(13.0)));
        name.setContentHuggingPriority_forOrientation(
            1.0,
            NSLayoutConstraintOrientation::Horizontal,
        );
        name.setContentCompressionResistancePriority_forOrientation(
            1.0,
            NSLayoutConstraintOrientation::Horizontal,
        );
        let button = |symbol: &str, tip: &str, action: Sel| {
            let b = unsafe {
                NSButton::buttonWithImage_target_action(&icon(symbol, tip), None, Some(action), mtm)
            };
            b.setBordered(false);
            b.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
            b.setToolTip(Some(&NSString::from_str(tip)));
            b
        };
        let rebuild = button(
            "arrow.triangle.2.circlepath",
            "Rebuild container",
            sel!(rebuildContainer:),
        );
        let toggle = button(
            Toggle::Start.symbol(),
            Toggle::Start.tip(),
            sel!(toggleContainer:),
        );
        let title_row = stack(
            mtm,
            NSUserInterfaceLayoutOrientation::Horizontal,
            &[&dot, &name, &rebuild, &toggle],
            0.0,
        );
        title_row.setSpacing(6.0);
        let line = NSTextField::labelWithString(ns_string!("reading…"), mtm);
        line.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(11.0, 0.0)));
        line.setTextColor(Some(&NSColor::secondaryLabelColor()));
        let header = stack(
            mtm,
            NSUserInterfaceLayoutOrientation::Vertical,
            &[&title_row, &line],
            8.0,
        );
        header.setAlignment(NSLayoutAttribute::Leading);
        header.setSpacing(2.0);
        title_row
            .widthAnchor()
            .constraintEqualToAnchor_constant(&header.widthAnchor(), -16.0)
            .setActive(true);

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
        let sidebar_column = stack(
            mtm,
            NSUserInterfaceLayoutOrientation::Vertical,
            &[&header, &sidebar_scroll],
            0.0,
        );
        sidebar_column.setSpacing(0.0);
        let column_rows: [&NSView; 2] = [&header, &sidebar_scroll];
        for view in column_rows {
            view.widthAnchor()
                .constraintEqualToAnchor(&sidebar_column.widthAnchor())
                .setActive(true);
        }
        split.addArrangedSubview(&sidebar_column);
        split.addArrangedSubview(&detail_box);
        split.setHoldingPriority_forSubviewAtIndex(260.0, 0);
        split
            .setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Vertical);

        let content = stack(
            mtm,
            NSUserInterfaceLayoutOrientation::Vertical,
            &[&error_row, &split],
            0.0,
        );
        content.setSpacing(0.0);
        let rows: [&NSView; 2] = [&error_row, &split];
        for view in rows {
            view.widthAnchor()
                .constraintEqualToAnchor(&content.widthAnchor())
                .setActive(true);
        }
        window.setContentView(Some(&content));

        let this = Self::alloc(mtm).set_ivars(Ivars {
            project,
            window,
            dot,
            line,
            error_label,
            toggle,
            rebuild,
            sidebar,
            detail,
            state: RefCell::new(None),
            doing: Cell::new(None),
            reading: Cell::new(false),
            reread: Cell::new(false),
            throttle: RefCell::new(Throttle::default()),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        let ivars = this.ivars();
        unsafe {
            for b in [&ivars.toggle, &ivars.rebuild] {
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
        let (name, symbol, _) = VIEWS.get(usize::try_from(row).ok()?)?;
        let mtm = self.mtm();
        let image = NSImageView::imageViewWithImage(&icon(symbol, name), mtm);
        image.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
        let field = NSTextField::labelWithString(&NSString::from_str(name), mtm);
        let cell = stack(
            mtm,
            NSUserInterfaceLayoutOrientation::Horizontal,
            &[&image, &field],
            0.0,
        );
        cell.setSpacing(6.0);
        Some(Retained::into_super(cell))
    }

    pub fn show(&self) {
        self.ivars().window.makeKeyAndOrderFront(None);
    }

    fn refresh(&self, force: bool) {
        let ivars = self.ivars();
        if ivars.reading.get() && force {
            ivars.reread.set(true);
        }
        if ivars.doing.get().is_some() || ivars.reading.get() {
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
                let kiri = kiri_status_cmd().run();
                if kiri_stopped(kiri.ok, &kiri.stdout) {
                    return (State::KiriDown, kiri.stderr);
                }
                let out = cmd.run();
                (parse_state(out.ok, &out.stdout), out.stderr)
            },
            |this, (state, stderr)| {
                let ivars = this.ivars();
                ivars.reading.set(false);
                // A read that started before an action finished shows the old state.
                if ivars.doing.get().is_some() || ivars.reread.replace(false) {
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

    fn run_action(&self, doing: &'static str, cmd: Cmd) {
        let ivars = self.ivars();
        if ivars.doing.get().is_some() {
            return;
        }
        ivars.doing.set(Some(doing));
        self.show_error(None);
        self.apply_state();
        in_background(
            self,
            self.mtm(),
            move || cmd.run(),
            |this, out: Output| {
                this.ivars().doing.set(None);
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
        let doing = ivars.doing.get();
        let (color, line) = match (doing, state.as_ref()) {
            (Some(doing), _) => (NSColor::systemOrangeColor(), doing.to_string()),
            (None, Some(s @ State::Running { .. })) => (NSColor::systemGreenColor(), s.line()),
            (None, Some(s)) => (NSColor::systemRedColor(), s.line()),
            (None, None) => (NSColor::secondaryLabelColor(), "reading…".to_string()),
        };
        ivars.dot.setTextColor(Some(&color));
        ivars.line.setStringValue(&NSString::from_str(&line));
        let idle = doing.is_none();
        if let Some(state) = state.as_ref() {
            let toggle = state.toggle();
            ivars
                .toggle
                .setImage(Some(&icon(toggle.symbol(), toggle.tip())));
            ivars
                .toggle
                .setToolTip(Some(&NSString::from_str(toggle.tip())));
        }
        ivars.toggle.setEnabled(idle && state.is_some());
        ivars
            .rebuild
            .setEnabled(idle && state.as_ref().is_some_and(State::can_rebuild));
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
            .map(|(name, _, milestone)| format!("{name} is built in milestone {milestone}."))
            .unwrap_or_default();
        ivars.detail.setStringValue(&NSString::from_str(&text));
    }
}

fn icon(symbol: &str, description: &str) -> Retained<NSImage> {
    NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(symbol),
        Some(&NSString::from_str(description)),
    )
    .unwrap_or_default()
}
