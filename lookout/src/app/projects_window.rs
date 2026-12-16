use std::cell::RefCell;
use std::path::PathBuf;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSControl, NSFont, NSLayoutConstraint, NSMenu, NSMenuItem,
    NSScreen, NSScrollView, NSTitlebarSeparatorStyle, NSView, NSWindow,
    NSWindowDelegate, NSWindowStyleMask,
};
use objc2_foundation::{NSNotification, NSPoint, NSRect, NSSize, NSString, ns_string};

use lookout::projects::{self, PROJECT_COLORS, Project};

use super::style::{
    ButtonStyle, DIM, GlassButtonSpec, HOVER, INK, Icon, LINE, Panel, RowControl, WIN, add,
    app_icon, at_most, dot, eq, fill_width, glass_icon_button, glass_text_button, height_of, hex,
    icon, panel, show_menu_image, shrinks, size, text,
};
use super::{add_project, open_project, project_list, update_project_list};

const ROW_HEIGHT: f64 = 52.0;

pub struct Ivars {
    window: Retained<NSWindow>,
    list: Retained<Panel>,
    list_end: RefCell<Option<Retained<NSLayoutConstraint>>>,
    home: PathBuf,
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
            self.ivars().window.setDelegate(None);
            super::projects_window_closed();
        }
    }

    impl ProjectsWindow {
        #[unsafe(method(openProject:))]
        fn open_project_action(&self, sender: Option<&NSControl>) {
            if let Some(project) = sender.and_then(|s| self.project_at(s.tag())) {
                open_project(self.mtm(), &project);
            }
        }

        #[unsafe(method(addProject:))]
        fn add_project(&self, _sender: Option<&AnyObject>) {
            add_project(self.mtm());
        }

        #[unsafe(method(showRowMenu:))]
        fn show_row_menu(&self, sender: Option<&NSControl>) {
            let Some(row) = sender else { return };
            let Some(window) = row.window() else { return };
            let at = row.convertPoint_fromView(window.mouseLocationOutsideOfEventStream(), None);
            self.row_menu(row.tag())
                .popUpMenuPositioningItem_atLocation_inView(None, at, Some(row));
        }

        #[unsafe(method(showMore:))]
        fn show_more(&self, sender: Option<&NSControl>) {
            let Some(button) = sender else { return };
            self.row_menu(button.tag()).popUpMenuPositioningItem_atLocation_inView(
                None,
                NSPoint::new(0.0, 0.0),
                Some(button),
            );
        }

        #[unsafe(method(removeProject:))]
        fn remove_project(&self, sender: Option<&NSMenuItem>) {
            if let Some(project) = sender.and_then(|s| self.project_at(s.tag())) {
                update_project_list(self.mtm(), |list| projects::remove(list, &project.path));
            }
        }
    }
);

impl ProjectsWindow {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let screen = NSScreen::mainScreen(mtm).map_or(f64::MAX, |s| s.visibleFrame().size.height);
        let frame = NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(520.0, 800.0_f64.min(screen - 28.0)),
        );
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
        window.setTitlebarAppearsTransparent(true);
        window.setTitlebarSeparatorStyle(NSTitlebarSeparatorStyle::None);
        window.setBackgroundColor(Some(&hex(WIN)));
        let body = panel(mtm, Some(hex(WIN)), 0.0);
        window.setContentView(Some(&body));

        let logo = app_icon(mtm, 52.0);
        add(&body, &logo);
        size(&logo, 52.0, 52.0);
        eq(&logo.leadingAnchor(), &body.leadingAnchor(), 18.0);
        eq(&logo.topAnchor(), &body.topAnchor(), 18.0);
        let title = text(mtm, "Lookout", NSFont::boldSystemFontOfSize(17.0), INK);
        add(&body, &title);
        eq(&title.leadingAnchor(), &logo.trailingAnchor(), 14.0);
        eq(&title.bottomAnchor(), &logo.centerYAnchor(), 1.0);
        let subtitle = text(
            mtm,
            "Open a project to see its files, changes and sessions.",
            NSFont::systemFontOfSize(13.0),
            DIM,
        );
        shrinks(&subtitle);
        add(&body, &subtitle);
        eq(&subtitle.leadingAnchor(), &title.leadingAnchor(), 0.0);
        eq(&subtitle.topAnchor(), &title.bottomAnchor(), 0.0);
        at_most(&subtitle.trailingAnchor(), &body.trailingAnchor(), -18.0);

        let footer = panel(mtm, None, 0.0);
        add(&body, &footer);
        fill_width(&footer, &body);
        eq(&footer.bottomAnchor(), &body.bottomAnchor(), 0.0);
        let border = panel(mtm, Some(hex(LINE)), 0.0);
        add(&footer, &border);
        fill_width(&border, &footer);
        eq(&border.topAnchor(), &footer.topAnchor(), 0.0);
        height_of(&border, 0.5);

        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), NSRect::ZERO);
        scroll.setDrawsBackground(false);
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        add(&body, &scroll);
        eq(&scroll.topAnchor(), &logo.bottomAnchor(), 12.0);
        eq(&scroll.bottomAnchor(), &footer.topAnchor(), 0.0);
        fill_width(&scroll, &body);
        let list = panel(mtm, None, 0.0);
        list.setTranslatesAutoresizingMaskIntoConstraints(false);
        scroll.setDocumentView(Some(&list));
        let clip = scroll.contentView();
        eq(&list.topAnchor(), &clip.topAnchor(), 0.0);
        fill_width(&list, &clip);

        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
        let this = Self::alloc(mtm).set_ivars(Ivars {
            window,
            list,
            list_end: RefCell::new(None),
            home,
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        let open = glass_text_button(
            mtm,
            GlassButtonSpec {
                title: Some("Open Project…"),
                icon: None,
                style: ButtonStyle::Plain,
                id: "projects.openProject",
                label: "Open Project…",
            },
            sel!(addProject:),
            0,
            Some(&this),
        );
        add(&footer, &open);
        eq(&footer.trailingAnchor(), &open.trailingAnchor(), 16.0);
        eq(&open.topAnchor(), &footer.topAnchor(), 10.0);
        eq(&footer.bottomAnchor(), &open.bottomAnchor(), 14.0);

        let ivars = this.ivars();
        ivars
            .window
            .setDelegate(Some(ProtocolObject::from_ref(&*this)));
        ivars.window.setContentMinSize(NSSize::new(360.0, 240.0));
        ivars.window.center();
        this.reload();
        this
    }

    pub fn show(&self) {
        self.ivars().window.makeKeyAndOrderFront(None);
    }

    pub fn reload(&self) {
        let mtm = self.mtm();
        let list = &self.ivars().list;
        for old in list.subviews().iter() {
            old.removeFromSuperview();
        }
        // The end constraint sits on the list itself, so removing the rows does not drop it.
        if let Some(old) = self.ivars().list_end.take() {
            old.setActive(false);
        }
        let mut bottom = list.topAnchor();
        for (i, project) in project_list().iter().enumerate() {
            let row = self.row(mtm, list, project, i);
            eq(&row.topAnchor(), &bottom, 0.0);
            eq(&row.leadingAnchor(), &list.leadingAnchor(), 10.0);
            eq(&list.trailingAnchor(), &row.trailingAnchor(), 10.0);
            height_of(&row, ROW_HEIGHT);
            bottom = row.bottomAnchor();
        }
        let end = list.bottomAnchor().constraintEqualToAnchor(&bottom);
        end.setActive(true);
        self.ivars().list_end.replace(Some(end));
    }

    fn row(
        &self,
        mtm: MainThreadMarker,
        list: &NSView,
        project: &Project,
        index: usize,
    ) -> Retained<RowControl> {
        let name = project.name();
        let row = RowControl::new(
            mtm,
            HOVER.1,
            8.0,
            Some(sel!(openProject:)),
            None,
            Some(sel!(showRowMenu:)),
            index,
            Some(self),
        );
        row.setAccessibilityIdentifier(Some(&NSString::from_str(&format!("projects.open.{name}"))));
        row.setAccessibilityLabel(Some(&NSString::from_str(&format!("Open {name}"))));
        add(list, &row);

        let color = dot(mtm, PROJECT_COLORS[project.color_index()], 10.0);
        add(&row, &color);
        eq(&color.leadingAnchor(), &row.leadingAnchor(), 10.0);
        eq(&color.centerYAnchor(), &row.centerYAnchor(), 0.0);

        let open = glass_text_button(
            mtm,
            GlassButtonSpec {
                title: Some("Open"),
                icon: None,
                style: ButtonStyle::Plain,
                id: "",
                label: "Open",
            },
            sel!(openProject:),
            index as isize,
            Some(self),
        );
        open.setAccessibilityElement(false);
        add(&row, &open);
        eq(&open.centerYAnchor(), &row.centerYAnchor(), 0.0);

        let more = glass_icon_button(
            mtm,
            GlassButtonSpec {
                title: None,
                icon: Some((Icon::Symbol("ellipsis"), None, 15.0)),
                style: ButtonStyle::Plain,
                id: &format!("projects.more.{name}"),
                label: "More",
            },
            sel!(showMore:),
            index as isize,
            Some(self),
        );
        // A sibling of the row, not a child: the row hides its own subviews from accessibility.
        add(list, &more);
        eq(&row.trailingAnchor(), &more.trailingAnchor(), 10.0);
        eq(&more.leadingAnchor(), &open.trailingAnchor(), 4.0);
        eq(&more.centerYAnchor(), &row.centerYAnchor(), 0.0);

        let name = text(mtm, &name, NSFont::boldSystemFontOfSize(13.0), INK);
        let path = text(
            mtm,
            &project.short_path(&self.ivars().home),
            NSFont::monospacedSystemFontOfSize_weight(12.0, 0.0),
            DIM,
        );
        for (label, middle) in [(&name, 17.5), (&path, 34.5)] {
            shrinks(label);
            add(&row, label);
            eq(&label.leadingAnchor(), &color.trailingAnchor(), 10.0);
            eq(&label.centerYAnchor(), &row.topAnchor(), middle);
            at_most(&label.trailingAnchor(), &open.leadingAnchor(), -10.0);
        }
        row
    }

    fn row_menu(&self, tag: isize) -> Retained<NSMenu> {
        let mtm = self.mtm();
        let menu = NSMenu::new(mtm);
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                ns_string!("Remove"),
                Some(sel!(removeProject:)),
                ns_string!(""),
            )
        };
        item.setImage(Some(&icon("trash", "Remove")));
        show_menu_image(&item);
        item.setTag(tag);
        unsafe { item.setTarget(Some(self)) };
        menu.addItem(&item);
        menu
    }

    fn project_at(&self, tag: isize) -> Option<Project> {
        usize::try_from(tag)
            .ok()
            .and_then(|row| project_list().into_iter().nth(row))
    }
}
