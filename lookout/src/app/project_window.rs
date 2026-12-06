use std::cell::{Cell, RefCell};
use std::time::Instant;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBackingStoreType, NSButton, NSColor, NSControl,
    NSControlTextEditingDelegate, NSFont, NSImage, NSImageView, NSLayoutAttribute,
    NSLayoutConstraintOrientation, NSScrollView, NSSplitView, NSSplitViewDividerStyle,
    NSTableColumn, NSTableView, NSTableViewDataSource, NSTableViewDelegate, NSTableViewStyle,
    NSTextField, NSUserInterfaceLayoutOrientation, NSView, NSWindow, NSWindowDelegate,
    NSWindowStyleMask,
};
use objc2_foundation::{NSInteger, NSNotification, NSPoint, NSRect, NSSize, NSString, ns_string};

use lookout::container::{
    Cmd, Output, State, Toggle, kiri_status_cmd, kiri_stopped, last_lines, parse_state,
    rebuild_cmd, start_cmd, start_kiri_cmd, state_cmd, stop_cmd,
};
use lookout::lists::{Body, Row, Tag, open_command, sessions_body, shown_command, tasks_body};
use lookout::projects::Project;
use lookout::refresh::Throttle;
use lookout::sessions::{self, Sessions, next_shell_name};
use lookout::tasks::{self, Task};

use super::{in_background, list_view, open_terminal, stack, terminal_open};

const TASKS_NOTE: &str =
    "Started tasks run detached in abduco. Open one to attach a terminal window.";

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
    detail_box: Retained<NSView>,
    detail: Retained<NSTextField>,
    list: RefCell<Option<Retained<NSView>>>,
    rows: RefCell<Vec<Row>>,
    shown: RefCell<Option<(&'static str, bool, Body)>>,
    sessions: RefCell<Option<Sessions>>,
    tasks: RefCell<Result<Vec<Task>, String>>,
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

        #[unsafe(method(newTerminal:))]
        fn new_terminal(&self, _sender: Option<&AnyObject>) {
            let path = &self.ivars().project.path;
            let name = match &*self.ivars().sessions.borrow() {
                Some(Sessions::List(list)) => next_shell_name(list, |n| terminal_open(path, n)),
                _ => return,
            };
            self.open_session(&name);
        }

        #[unsafe(method(openRow:))]
        fn open_row(&self, sender: Option<&NSControl>) {
            let Some(row) = self.row(sender) else { return };
            self.open_session(&row.name);
        }

        #[unsafe(method(startRow:))]
        fn start_row(&self, sender: Option<&NSControl>) {
            let Some(row) = self.row(sender) else { return };
            let path = &self.ivars().project.path;
            let cmd = if row.tag == Tag::Exited {
                sessions::restart_cmd(path, &row.name, &row.cmd)
            } else {
                sessions::start_cmd(path, &row.name, &row.cmd)
            };
            self.run_session_cmd(cmd, "Could not start the task.");
        }

        #[unsafe(method(stopRow:))]
        fn stop_row(&self, sender: Option<&NSControl>) {
            let Some(row) = self.row(sender) else { return };
            self.run_session_cmd(
                sessions::stop_cmd(&self.ivars().project.path, &row.name),
                "No abduco process matched this session, so nothing was stopped.",
            );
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
            detail_box,
            detail,
            list: RefCell::new(None),
            rows: RefCell::new(Vec::new()),
            shown: RefCell::new(None),
            sessions: RefCell::new(None),
            tasks: RefCell::new(Ok(Vec::new())),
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
        let path = ivars.project.path.clone();
        in_background(
            self,
            self.mtm(),
            move || {
                let tasks = tasks::load(&path);
                let kiri = kiri_status_cmd().run();
                if kiri_stopped(kiri.ok, &kiri.stdout) {
                    return (State::KiriDown, kiri.stderr, None, tasks);
                }
                let out = state_cmd(&path).run();
                let state = parse_state(out.ok, &out.stdout);
                let sessions = matches!(state, State::Running { .. }).then(|| {
                    let list = sessions::list_cmd(&path).run();
                    sessions::parse_list(list.ok, &list.stdout, &list.stderr)
                });
                (state, out.stderr, sessions, tasks)
            },
            |this, (state, stderr, sessions, tasks)| {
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
                *ivars.sessions.borrow_mut() = sessions;
                *ivars.tasks.borrow_mut() = tasks;
                this.apply_state();
                this.show_selected_view();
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

    pub fn terminals_changed(&self) {
        self.show_selected_view();
        self.refresh(true);
    }

    fn row(&self, sender: Option<&NSControl>) -> Option<Row> {
        let index = usize::try_from(sender?.tag()).ok()?;
        self.ivars().rows.borrow().get(index).cloned()
    }

    fn open_session(&self, name: &str) {
        let ivars = self.ivars();
        // Opening can show a modal alert, during which a refresh replaces the tasks.
        let (attach, shown) = {
            let tasks = ivars.tasks.borrow();
            let tasks = tasks.as_deref().unwrap_or_default();
            (
                sessions::attach_cmd(&ivars.project.path, name, open_command(name, tasks)),
                shown_command(name, tasks).to_string(),
            )
        };
        let claude = name == "claude" || shown.split_whitespace().next() == Some("claude");
        match attach {
            Ok(attach) => open_terminal(self.mtm(), &ivars.project, name, &shown, claude, attach),
            Err(e) => self.show_error(Some(&e)),
        }
    }

    fn run_session_cmd(&self, cmd: Result<Cmd, String>, failed: &'static str) {
        let cmd = match cmd {
            Ok(cmd) => cmd,
            Err(e) => return self.show_error(Some(&e)),
        };
        self.show_error(None);
        in_background(
            self,
            self.mtm(),
            move || (cmd.run(), failed),
            |this, (out, failed): (Output, &'static str)| {
                if !out.ok {
                    let text = match out.stderr.trim() {
                        "" => failed.to_string(),
                        _ => last_lines(&out.stderr, 5),
                    };
                    this.show_error(Some(&text));
                }
                this.refresh(true);
            },
        );
    }

    fn show_selected_view(&self) {
        let ivars = self.ivars();
        let selected = usize::try_from(ivars.sidebar.selectedRow())
            .ok()
            .and_then(|row| VIEWS.get(row));
        let running = matches!(*ivars.state.borrow(), Some(State::Running { .. }));
        let sessions = ivars.sessions.borrow();
        let tasks = ivars.tasks.borrow();
        let path = &ivars.project.path;
        let body = match selected {
            Some(("Sessions", ..)) => Some(sessions_body(
                running,
                sessions.as_ref(),
                tasks.as_deref().unwrap_or_default(),
                |name| terminal_open(path, name),
            )),
            Some(("Tasks", ..)) => Some(tasks_body(running, sessions.as_ref(), &tasks)),
            _ => None,
        };
        let new_terminal = running && matches!(&*sessions, Some(Sessions::List(_)));
        let shown = selected
            .zip(body)
            .map(|((name, ..), body)| (*name, *name == "Sessions" && new_terminal, body));
        // Rebuilding an unchanged list would reset its scroll position on every refresh.
        if shown.is_some() && *ivars.shown.borrow() == shown {
            return;
        }
        ivars.shown.replace(shown.clone());
        if let Some(old) = ivars.list.take() {
            old.removeFromSuperview();
        }
        let Some((name, new_terminal, body)) = shown else {
            ivars.rows.borrow_mut().clear();
            let text = selected
                .map(|(name, _, milestone)| format!("{name} is built in milestone {milestone}."))
                .unwrap_or_default();
            ivars.detail.setStringValue(&NSString::from_str(&text));
            ivars.detail.setHidden(false);
            return;
        };
        let is_sessions = name == "Sessions";
        let note = (!is_sessions && matches!(body, Body::Rows(_))).then_some(TASKS_NOTE);
        let list = list_view::build(
            self.mtm(),
            ivars.detail_box.bounds(),
            name,
            new_terminal,
            &body,
            note,
            self,
        );
        list.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        ivars.detail_box.addSubview(&list);
        ivars.detail.setHidden(true);
        *ivars.rows.borrow_mut() = match body {
            Body::Rows(rows) => rows,
            Body::Empty(..) => Vec::new(),
        };
        *ivars.list.borrow_mut() = Some(list);
    }
}

pub fn icon(symbol: &str, description: &str) -> Retained<NSImage> {
    NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(symbol),
        Some(&NSString::from_str(description)),
    )
    .unwrap_or_default()
}
