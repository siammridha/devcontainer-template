use std::cell::{Cell, RefCell};
use std::time::Instant;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSBackingStoreType, NSControl, NSFont, NSFontWeightSemibold, NSImageView, NSLayoutConstraint,
    NSScreen, NSTextField, NSView, NSVisualEffectMaterial, NSVisualEffectView, NSWindow,
    NSWindowDelegate, NSWindowStyleMask,
};
use objc2_foundation::{NSNotification, NSPoint, NSRect, NSSize, NSString, ns_string};

use lookout::container::{
    Cmd, Output, State, Toggle, kiri_status_cmd, kiri_stopped, last_lines, parse_state,
    rebuild_cmd, start_cmd, start_kiri_cmd, state_cmd, stop_cmd,
};
use lookout::lists::{Body, Row, Tag, open_command, sessions_body, shown_command, tasks_body};
use lookout::projects::Project;
use lookout::refresh::Throttle;
use lookout::sessions::{self, Sessions, next_shell_name};
use lookout::tasks::{self, Task};

use super::style::{
    ACC, AMBER, DIM, FlatButton, GLASS, GREEN, INK, Kind, Panel, RED, RowControl, WHITE, WIN, add,
    at_most, dot, eq, fill, fill_width, frosted, height_of, hex, hex_alpha, line, panel, shrinks,
    size, symbol_view, text,
};
use super::{in_background, list_view, open_terminal, terminal_open};

const TASKS_NOTE: &str =
    "Started tasks run detached in abduco. Open one to attach a terminal window.";

const VIEWS: [(&str, &str, u8); 6] = [
    ("Files", "folder", 3),
    ("Changes", "arrow.triangle.branch", 3),
    ("History", "clock", 5),
    ("Sessions", "terminal", 2),
    ("Tasks", "play", 2),
    ("Ports", "globe", 6),
];
const SESSIONS: usize = 3;
const SIDEBAR_WIDTH: f64 = 196.0;
const RAIL_WIDTH: f64 = 46.0;

struct NavItem {
    row: Retained<RowControl>,
    icon: Retained<NSImageView>,
    name: Retained<NSTextField>,
}

pub struct Ivars {
    project: Project,
    window: Retained<NSWindow>,
    dot: Retained<Panel>,
    line: Retained<NSTextField>,
    error_label: Retained<NSTextField>,
    error_strip: Retained<Panel>,
    error_shown: Retained<NSLayoutConstraint>,
    error_hidden: Retained<NSLayoutConstraint>,
    toggle: Retained<FlatButton>,
    rebuild: Retained<FlatButton>,
    nav: Vec<NavItem>,
    sidebar: Retained<NSVisualEffectView>,
    rail: Retained<NSVisualEffectView>,
    sidebar_shown: Retained<NSLayoutConstraint>,
    sidebar_hidden: Retained<NSLayoutConstraint>,
    rail_container: Retained<RowControl>,
    rail_dot: Retained<Panel>,
    rail_views: Vec<(Retained<RowControl>, Retained<NSImageView>)>,
    rail_new: Retained<RowControl>,
    rail_new_shown: Retained<NSLayoutConstraint>,
    rail_new_hidden: Retained<NSLayoutConstraint>,
    selected: Cell<usize>,
    detail_box: Retained<Panel>,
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
            ivars.window.setDelegate(None);
            super::project_window_closed(&ivars.project.path);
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

        #[unsafe(method(selectView:))]
        fn select_view(&self, sender: Option<&NSControl>) {
            if let Some(index) = sender.and_then(|s| usize::try_from(s.tag()).ok()) {
                self.select(index);
            }
        }

        #[unsafe(method(toggleSidebar:))]
        fn toggle_sidebar(&self, _sender: Option<&AnyObject>) {
            let ivars = self.ivars();
            let show = ivars.sidebar.isHidden();
            ivars.sidebar.setHidden(!show);
            ivars.rail.setHidden(show);
            swap(&ivars.sidebar_shown, &ivars.sidebar_hidden, show);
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
        let screen = NSScreen::mainScreen(mtm).map_or(f64::MAX, |s| s.visibleFrame().size.height);
        let frame = NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(660.0, 780.0_f64.min(screen - 28.0)),
        );
        let style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable
            | NSWindowStyleMask::Resizable
            | NSWindowStyleMask::FullSizeContentView;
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
        window.setTitlebarAppearsTransparent(true);
        let root = panel(mtm, None, 0.0);
        window.setContentView(Some(&root));
        let titlebar_height = root.bounds().size.height - window.contentLayoutRect().size.height;
        let titlebar = frosted(mtm, NSVisualEffectMaterial::Titlebar);
        add(&root, &titlebar);
        fill_width(&titlebar, &root);
        eq(&titlebar.topAnchor(), &root.topAnchor(), 0.0);
        height_of(&titlebar, titlebar_height);
        let titlebar_line = line(mtm);
        root.addSubview(&titlebar_line);
        fill_width(&titlebar_line, &root);
        eq(&titlebar_line.topAnchor(), &titlebar.bottomAnchor(), 0.0);
        height_of(&titlebar_line, 1.0);
        let body = panel(mtm, None, 0.0);
        add(&root, &body);
        fill_width(&body, &root);
        eq(&body.topAnchor(), &titlebar_line.bottomAnchor(), 0.0);
        eq(&body.bottomAnchor(), &root.bottomAnchor(), 0.0);

        let sidebar = frosted(mtm, NSVisualEffectMaterial::Sidebar);
        add(&body, &sidebar);
        eq(&sidebar.leadingAnchor(), &body.leadingAnchor(), 0.0);
        eq(&sidebar.topAnchor(), &body.topAnchor(), 0.0);
        eq(&sidebar.bottomAnchor(), &body.bottomAnchor(), 0.0);
        sidebar
            .widthAnchor()
            .constraintEqualToConstant(SIDEBAR_WIDTH)
            .setActive(true);
        let rail = frosted(mtm, NSVisualEffectMaterial::Sidebar);
        add(&body, &rail);
        eq(&rail.leadingAnchor(), &body.leadingAnchor(), 0.0);
        eq(&rail.topAnchor(), &body.topAnchor(), 0.0);
        eq(&rail.bottomAnchor(), &body.bottomAnchor(), 0.0);
        rail.widthAnchor()
            .constraintEqualToConstant(RAIL_WIDTH)
            .setActive(true);
        rail.setHidden(true);
        let divider = panel(mtm, Some(hex_alpha(WHITE, 0.1)), 0.0);
        add(&body, &divider);
        let sidebar_shown = divider
            .leadingAnchor()
            .constraintEqualToAnchor(&sidebar.trailingAnchor());
        let sidebar_hidden = divider
            .leadingAnchor()
            .constraintEqualToAnchor(&rail.trailingAnchor());
        sidebar_shown.setActive(true);
        eq(&divider.topAnchor(), &body.topAnchor(), 0.0);
        eq(&divider.bottomAnchor(), &body.bottomAnchor(), 0.0);
        divider
            .widthAnchor()
            .constraintEqualToConstant(1.0)
            .setActive(true);
        let pane = panel(mtm, Some(hex(WIN)), 0.0);
        add(&body, &pane);
        eq(&pane.leadingAnchor(), &divider.trailingAnchor(), 0.0);
        eq(&pane.trailingAnchor(), &body.trailingAnchor(), 0.0);
        eq(&pane.topAnchor(), &body.topAnchor(), 0.0);
        eq(&pane.bottomAnchor(), &body.bottomAnchor(), 0.0);

        let status = dot(mtm, DIM, 8.0);
        add(&sidebar, &status);
        eq(&status.leadingAnchor(), &sidebar.leadingAnchor(), 14.0);
        let toggle = FlatButton::new(
            mtm,
            Kind::Icon(Toggle::Start.symbol()),
            Toggle::Start.tip(),
            sel!(toggleContainer:),
            0,
            None,
        );
        add(&sidebar, &toggle);
        eq(&sidebar.trailingAnchor(), &toggle.trailingAnchor(), 8.0);
        eq(&toggle.topAnchor(), &sidebar.topAnchor(), 12.0);
        let rebuild = FlatButton::new(
            mtm,
            Kind::Icon("arrow.triangle.2.circlepath"),
            "Rebuild container",
            sel!(rebuildContainer:),
            0,
            None,
        );
        add(&sidebar, &rebuild);
        eq(&toggle.leadingAnchor(), &rebuild.trailingAnchor(), 6.0);
        eq(&rebuild.centerYAnchor(), &toggle.centerYAnchor(), 0.0);
        eq(&status.centerYAnchor(), &toggle.centerYAnchor(), 0.0);
        let name = text(
            mtm,
            &project.name(),
            NSFont::boldSystemFontOfSize(14.0),
            INK,
        );
        shrinks(&name);
        add(&sidebar, &name);
        eq(&name.leadingAnchor(), &status.trailingAnchor(), 6.0);
        eq(&name.centerYAnchor(), &toggle.centerYAnchor(), 0.0);
        at_most(&name.trailingAnchor(), &rebuild.leadingAnchor(), -6.0);
        let state_line = text(
            mtm,
            "reading…",
            NSFont::monospacedSystemFontOfSize_weight(12.0, 0.0),
            DIM,
        );
        shrinks(&state_line);
        add(&sidebar, &state_line);
        eq(&state_line.leadingAnchor(), &status.leadingAnchor(), 0.0);
        eq(&state_line.topAnchor(), &toggle.bottomAnchor(), 1.0);
        at_most(
            &state_line.trailingAnchor(),
            &sidebar.trailingAnchor(),
            -8.0,
        );

        let nav_line = line(mtm);
        sidebar.addSubview(&nav_line);
        eq(&nav_line.topAnchor(), &state_line.bottomAnchor(), 10.0);
        eq(&nav_line.leadingAnchor(), &sidebar.leadingAnchor(), 6.0);
        eq(&sidebar.trailingAnchor(), &nav_line.trailingAnchor(), 6.0);
        height_of(&nav_line, 1.0);
        let mut top = nav_line.bottomAnchor();
        let mut gap = 8.0;
        let nav: Vec<NavItem> = VIEWS
            .iter()
            .enumerate()
            .map(|(i, (title, symbol, _))| {
                let row = RowControl::new(mtm, 0.07, 6.0, Some(sel!(selectView:)), None, i, None);
                add(&sidebar, &row);
                eq(&row.topAnchor(), &top, gap);
                eq(&row.leadingAnchor(), &sidebar.leadingAnchor(), 6.0);
                eq(&sidebar.trailingAnchor(), &row.trailingAnchor(), 6.0);
                height_of(&row, 28.0);
                let icon = symbol_view(mtm, symbol, DIM, 16.0, 18.0);
                add(&row, &icon);
                eq(&icon.leadingAnchor(), &row.leadingAnchor(), 8.0);
                eq(&icon.centerYAnchor(), &row.centerYAnchor(), 0.0);
                let name = text(mtm, title, NSFont::systemFontOfSize(13.0), INK);
                shrinks(&name);
                add(&row, &name);
                eq(&name.leadingAnchor(), &icon.trailingAnchor(), 7.0);
                eq(&name.centerYAnchor(), &row.centerYAnchor(), 0.0);
                at_most(&name.trailingAnchor(), &row.trailingAnchor(), -6.0);
                top = row.bottomAnchor();
                gap = 1.0;
                NavItem { row, icon, name }
            })
            .collect();

        let rail_button = |click: Sel, tag: usize, symbol: &str, tip: &str| {
            let button = RowControl::new(mtm, 0.08, 8.0, Some(click), None, tag, None);
            add(&rail, &button);
            size(&button, 34.0, 34.0);
            eq(&button.centerXAnchor(), &rail.centerXAnchor(), 0.0);
            button.setToolTip(Some(&NSString::from_str(tip)));
            let icon = symbol_view(mtm, symbol, DIM, 17.0, 34.0);
            add(&button, &icon);
            eq(&icon.centerXAnchor(), &button.centerXAnchor(), 0.0);
            eq(&icon.centerYAnchor(), &button.centerYAnchor(), 0.0);
            (button, icon)
        };
        let (rail_container, _) = rail_button(sel!(toggleSidebar:), 0, "shippingbox", "");
        eq(&rail_container.topAnchor(), &rail.topAnchor(), 6.0);
        let ring = panel(mtm, Some(hex(GLASS)), 5.5);
        add(&rail_container, &ring);
        size(&ring, 11.0, 11.0);
        eq(
            &rail_container.trailingAnchor(),
            &ring.trailingAnchor(),
            3.0,
        );
        eq(&rail_container.bottomAnchor(), &ring.bottomAnchor(), 3.0);
        let rail_dot = dot(mtm, DIM, 7.0);
        add(&ring, &rail_dot);
        eq(&rail_dot.centerXAnchor(), &ring.centerXAnchor(), 0.0);
        eq(&rail_dot.centerYAnchor(), &ring.centerYAnchor(), 0.0);
        let rail_line = line(mtm);
        rail.addSubview(&rail_line);
        size(&rail_line, 22.0, 1.0);
        eq(&rail_line.centerXAnchor(), &rail.centerXAnchor(), 0.0);
        eq(&rail_line.topAnchor(), &rail_container.bottomAnchor(), 7.0);
        let (rail_new, _) = rail_button(sel!(newTerminal:), 0, "plus", "New terminal");
        rail_new.setHidden(true);
        let mut top = rail_line.bottomAnchor();
        let mut gap = 7.0;
        let rail_views: Vec<_> = VIEWS
            .iter()
            .enumerate()
            .map(|(i, (title, symbol, _))| {
                let (button, icon) = rail_button(sel!(selectView:), i, symbol, title);
                if i != SESSIONS + 1 {
                    eq(&button.topAnchor(), &top, gap);
                }
                top = button.bottomAnchor();
                gap = 2.0;
                (button, icon)
            })
            .collect();
        let after_sessions = rail_views[SESSIONS].0.bottomAnchor();
        let tasks_top = rail_views[SESSIONS + 1].0.topAnchor();
        eq(&rail_new.topAnchor(), &after_sessions, 2.0);
        let rail_new_shown =
            tasks_top.constraintEqualToAnchor_constant(&rail_new.bottomAnchor(), 2.0);
        let rail_new_hidden = tasks_top.constraintEqualToAnchor_constant(&after_sessions, 2.0);
        rail_new_hidden.setActive(true);

        let error_strip = panel(mtm, Some(hex(WIN)), 0.0);
        add(&pane, &error_strip);
        fill_width(&error_strip, &pane);
        eq(&error_strip.topAnchor(), &pane.topAnchor(), 0.0);
        let error_label = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
        error_label.setFont(Some(&NSFont::systemFontOfSize(12.0)));
        error_label.setTextColor(Some(&hex(RED)));
        error_label.setSelectable(true);
        add(&error_strip, &error_label);
        eq(&error_label.topAnchor(), &error_strip.topAnchor(), 8.0);
        eq(
            &error_label.leadingAnchor(),
            &error_strip.leadingAnchor(),
            14.0,
        );
        eq(
            &error_strip.trailingAnchor(),
            &error_label.trailingAnchor(),
            14.0,
        );
        let error_line = line(mtm);
        error_strip.addSubview(&error_line);
        fill_width(&error_line, &error_strip);
        eq(&error_line.topAnchor(), &error_label.bottomAnchor(), 8.0);
        eq(&error_line.bottomAnchor(), &error_strip.bottomAnchor(), 0.0);
        height_of(&error_line, 1.0);
        error_strip.setHidden(true);

        let detail_box = panel(mtm, None, 0.0);
        add(&pane, &detail_box);
        fill_width(&detail_box, &pane);
        eq(&detail_box.bottomAnchor(), &pane.bottomAnchor(), 0.0);
        let error_shown = detail_box
            .topAnchor()
            .constraintEqualToAnchor(&error_strip.bottomAnchor());
        let error_hidden = detail_box
            .topAnchor()
            .constraintEqualToAnchor(&pane.topAnchor());
        error_hidden.setActive(true);

        let this = Self::alloc(mtm).set_ivars(Ivars {
            project,
            window,
            dot: status,
            line: state_line,
            error_label,
            error_strip,
            error_shown,
            error_hidden,
            toggle,
            rebuild,
            nav,
            sidebar,
            rail,
            sidebar_shown,
            sidebar_hidden,
            rail_container,
            rail_dot,
            rail_views,
            rail_new,
            rail_new_shown,
            rail_new_hidden,
            selected: Cell::new(SESSIONS),
            detail_box,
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
        let controls = [&**ivars.toggle, &**ivars.rebuild]
            .into_iter()
            .chain(ivars.nav.iter().map(|item| -> &NSControl { &item.row }))
            .chain(ivars.rail_views.iter().map(|(b, _)| -> &NSControl { b }))
            .chain([&**ivars.rail_container, &**ivars.rail_new]);
        for control in controls {
            unsafe { control.setTarget(Some(&this)) };
        }
        ivars
            .window
            .setDelegate(Some(ProtocolObject::from_ref(&*this)));
        this.select(SESSIONS);
        this.apply_state();
        ivars.window.setContentMinSize(NSSize::new(660.0, 360.0));
        ivars.window.setContentMaxSize(NSSize::new(660.0, f64::MAX));
        ivars.window.center();
        this
    }

    fn select(&self, index: usize) {
        let ivars = self.ivars();
        ivars.selected.set(index);
        for (i, item) in ivars.nav.iter().enumerate() {
            let on = i == index;
            item.row.set_selected(on);
            let color = hex(if on { ACC } else { DIM });
            item.icon.setContentTintColor(Some(&color));
            item.name
                .setTextColor(Some(&hex(if on { ACC } else { INK })));
            let weight = if on {
                unsafe { NSFontWeightSemibold }
            } else {
                0.0
            };
            item.name
                .setFont(Some(&NSFont::systemFontOfSize_weight(13.0, weight)));
        }
        for (i, (button, icon)) in ivars.rail_views.iter().enumerate() {
            button.set_selected(i == index);
            icon.setContentTintColor(Some(&hex(if i == index { ACC } else { DIM })));
        }
        self.show_selected_view();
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
            (Some(doing), _) => (AMBER, doing.to_string()),
            (None, Some(s @ State::Running { .. })) => (GREEN, s.line()),
            (None, Some(s)) => (RED, s.line()),
            (None, None) => (DIM, "reading…".to_string()),
        };
        ivars.dot.set_fill(color);
        ivars.rail_dot.set_fill(color);
        let up = matches!(state.as_ref(), Some(State::Running { .. }));
        let tip = if up {
            "Container running · open sidebar"
        } else {
            "Container stopped · open sidebar"
        };
        ivars
            .rail_container
            .setToolTip(Some(&NSString::from_str(tip)));
        ivars.line.setStringValue(&NSString::from_str(&line));
        let idle = doing.is_none();
        if let Some(state) = state.as_ref() {
            let toggle = state.toggle();
            ivars.toggle.set_symbol(toggle.symbol(), toggle.tip());
        }
        ivars.toggle.set_enabled(idle && state.is_some());
        ivars
            .rebuild
            .set_enabled(idle && state.as_ref().is_some_and(State::can_rebuild));
    }

    fn show_error(&self, text: Option<&str>) {
        let ivars = self.ivars();
        ivars
            .error_label
            .setStringValue(&NSString::from_str(text.unwrap_or("")));
        ivars.error_strip.setHidden(text.is_none());
        swap(&ivars.error_shown, &ivars.error_hidden, text.is_some());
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
        let (name, _, milestone) = VIEWS[ivars.selected.get()];
        let running = matches!(*ivars.state.borrow(), Some(State::Running { .. }));
        let sessions = ivars.sessions.borrow();
        let tasks = ivars.tasks.borrow();
        let path = &ivars.project.path;
        let body = match name {
            "Sessions" => sessions_body(
                running,
                sessions.as_ref(),
                tasks.as_deref().unwrap_or_default(),
                |name| terminal_open(path, name),
            ),
            "Tasks" => tasks_body(running, sessions.as_ref(), &tasks),
            _ => Body::Empty(
                "Not built yet".to_string(),
                format!("{name} comes in milestone {milestone}."),
            ),
        };
        let new_terminal =
            name == "Sessions" && running && matches!(&*sessions, Some(Sessions::List(_)));
        if ivars.rail_new.isHidden() == new_terminal {
            ivars.rail_new.setHidden(!new_terminal);
            swap(&ivars.rail_new_shown, &ivars.rail_new_hidden, new_terminal);
        }
        let shown = (name, new_terminal, body);
        // Rebuilding an unchanged list would reset its scroll position on every refresh.
        if ivars.shown.borrow().as_ref() == Some(&shown) {
            return;
        }
        let (name, new_terminal, body) = shown.clone();
        ivars.shown.replace(Some(shown));
        if let Some(old) = ivars.list.take() {
            old.removeFromSuperview();
        }
        let note = (name == "Tasks" && matches!(body, Body::Rows(_))).then_some(TASKS_NOTE);
        let list = list_view::build(self.mtm(), name, new_terminal, &body, note, self);
        add(&ivars.detail_box, &list);
        fill(&list, &ivars.detail_box);
        *ivars.rows.borrow_mut() = match body {
            Body::Rows(rows) => rows,
            Body::Empty(..) => Vec::new(),
        };
        *ivars.list.borrow_mut() = Some(list);
    }
}

fn swap(on: &NSLayoutConstraint, off: &NSLayoutConstraint, first: bool) {
    let (on, off) = if first { (on, off) } else { (off, on) };
    off.setActive(false);
    on.setActive(true);
}
