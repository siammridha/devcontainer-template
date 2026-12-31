use std::cell::{Cell, RefCell};

use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSImage, NSImageScaling, NSSegmentSwitchTracking,
    NSSegmentedControl, NSToolbar, NSToolbarDelegate, NSToolbarDisplayMode,
    NSToolbarFlexibleSpaceItemIdentifier, NSToolbarItem, NSToolbarSpaceItemIdentifier,
    NSUserInterfaceItemIdentification, NSWindow, NSWindowToolbarStyle,
};
use objc2_foundation::{NSArray, NSInteger, NSString, NSUserDefaults};

use lookout::arrange::describe;
use lookout::container::Toggle;
use lookout::toolbar::{GROUP, Item, Slot, allowed, default_layout, load, runs, save};

use super::project_window::ProjectWindow;
use super::style::{
    ACC, GREEN, Icon, Panel, RED, WHITE, add, eq, fill, icon_image, panel, size, status_dot,
    task_symbol,
};

const VIEW_ITEM: f64 = 36.0;
const DOT: f64 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskStatus {
    Stopped,
    Running,
    Exited,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskLook {
    pub name: String,
    pub symbol: String,
    pub claude: bool,
    pub host: bool,
    pub status: TaskStatus,
}

/// Everything the items show; the toolbar is rebuilt only when this changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// `None` until the first read.
    pub toggle: Option<Toggle>,
    pub busy: bool,
    pub running: bool,
    pub can_restart: bool,
    pub tasks: Vec<TaskLook>,
    pub sync: bool,
    pub floating: bool,
    pub active: bool,
    /// This project's file and terminal windows that are not minimized.
    pub files: usize,
    pub terminals: usize,
}

struct Entry<'a> {
    label: String,
    tip: String,
    icon: Icon<'a>,
    color: Option<u32>,
    side: f64,
    enabled: bool,
}

impl Look {
    fn entry(&self, item: &Item) -> Option<Entry<'_>> {
        let plain = |label: &str, symbol: &'static str, side: f64, enabled: bool| Entry {
            label: label.to_string(),
            tip: label.to_string(),
            icon: Icon::Symbol(symbol),
            color: None,
            side,
            enabled,
        };
        let mut entry = match item {
            Item::Container => {
                let toggle = self.toggle.unwrap_or(Toggle::Stop);
                let (label, color) = match toggle {
                    Toggle::Stop => ("Stop", RED),
                    Toggle::Start => ("Start", GREEN),
                    Toggle::StartKiri => ("Start Kiri", GREEN),
                };
                Entry {
                    tip: toggle.tip().to_string(),
                    color: Some(color),
                    ..plain(
                        label,
                        toggle.symbol(),
                        19.0,
                        self.toggle.is_some() && !self.busy,
                    )
                }
            }
            Item::Restart => Entry {
                tip: "Restart container".to_string(),
                ..plain(
                    "Restart",
                    "arrow.clockwise",
                    19.0,
                    self.can_restart && !self.busy,
                )
            },
            Item::Task(name) => {
                let task = self.tasks.iter().find(|t| &t.name == name)?;
                let status = match task.status {
                    TaskStatus::Stopped => "stopped",
                    TaskStatus::Running => "running",
                    TaskStatus::Exited => "exited",
                };
                Entry {
                    tip: format!("{name}, {status}"),
                    icon: if task.claude {
                        Icon::Claude
                    } else {
                        Icon::Symbol(task_symbol(&task.symbol))
                    },
                    color: task.claude.then_some(WHITE),
                    ..plain(name, "", 20.0, self.running || task.host)
                }
            }
            Item::NewTerminal => plain("New Terminal", "terminal.fill", 20.0, self.running),
            Item::Refresh => plain("Refresh", "arrow.triangle.2.circlepath", 17.0, true),
            Item::Pull => plain("Pull", "arrow.down", 17.0, self.sync),
            Item::Push => plain("Push", "arrow.up", 17.0, self.sync),
            Item::Float => Entry {
                color: self.floating.then_some(ACC),
                ..plain("Float on Top", "pin", 20.0, true)
            },
            Item::Arrange => Entry {
                icon: Icon::Arrange {
                    files: self.files,
                    terminals: self.terminals,
                },
                color: Some(WHITE),
                ..plain("Arrange windows", "", 20.0, true)
            },
        };
        // AppKit does not gray colored icons in an inactive window.
        if !self.active {
            entry.color = None;
        }
        Some(entry)
    }

    fn dot(&self, name: &str) -> Option<(u32, &'static str)> {
        match self.tasks.iter().find(|t| t.name == name)?.status {
            TaskStatus::Stopped => None,
            TaskStatus::Running => Some((GREEN, "running")),
            TaskStatus::Exited => Some((RED, "exited")),
        }
    }
}

pub struct BarIvars {
    toolbar: Retained<NSToolbar>,
    key: String,
    owner: RefCell<Option<Weak<ProjectWindow>>>,
    look: RefCell<Look>,
    /// Customize Toolbar is a sheet; while it is open every item stays its own.
    sheet: Cell<bool>,
    pending: Cell<bool>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutToolbar"]
    #[ivars = BarIvars]
    pub struct Bar;

    unsafe impl NSObjectProtocol for Bar {}

    unsafe impl NSToolbarDelegate for Bar {
        #[unsafe(method_id(toolbar:itemForItemIdentifier:willBeInsertedIntoToolbar:))]
        fn item_for(
            &self,
            _toolbar: &NSToolbar,
            id: &NSString,
            _insert: bool,
        ) -> Option<Retained<NSToolbarItem>> {
            let id = id.to_string();
            match id.strip_prefix(GROUP) {
                Some(parts) => self.group_item(&id, parts),
                None => self.item(&id),
            }
        }

        #[unsafe(method_id(toolbarDefaultItemIdentifiers:))]
        fn default_ids(&self, _toolbar: &NSToolbar) -> Retained<NSArray<NSString>> {
            let look = self.ivars().look.borrow();
            let claude = look.tasks.iter().find(|t| t.claude).map(|t| t.name.as_str());
            ids(&default_layout(claude))
        }

        #[unsafe(method_id(toolbarAllowedItemIdentifiers:))]
        fn allowed_ids(&self, _toolbar: &NSToolbar) -> Retained<NSArray<NSString>> {
            let look = self.ivars().look.borrow();
            let names = look.tasks.iter().map(|t| t.name.as_str());
            let mut slots: Vec<Slot> = allowed(names).into_iter().map(Slot::Item).collect();
            slots.extend([Slot::Space, Slot::Flexible]);
            ids(&slots)
        }
    }

    impl Bar {
        #[unsafe(method(rebuildNow))]
        fn rebuild_now(&self) {
            let ivars = self.ivars();
            if ivars.pending.replace(false) && !ivars.sheet.get() {
                self.rebuild();
            }
        }

        #[unsafe(method(pressItem:))]
        fn press_item(&self, sender: &NSToolbarItem) {
            self.press(&sender.itemIdentifier().to_string());
        }

        #[unsafe(method(pressView:))]
        fn press_view(&self, sender: &NSButton) {
            if let Some(id) = sender.identifier() {
                self.press(&id.to_string());
            }
        }

        #[unsafe(method(pressSegment:))]
        fn press_segment(&self, sender: &NSSegmentedControl) {
            let Some(group) = sender.identifier() else { return };
            let group = group.to_string();
            let Some(parts) = group.strip_prefix(GROUP) else { return };
            if let Some(id) = parts.split('+').nth(sender.selectedSegment() as usize) {
                self.press(id);
            }
        }
    }
);

impl Bar {
    /// Set a look with the tasks before `attach`, or a saved layout loses its task items.
    pub fn new(mtm: MainThreadMarker, project: &str) -> Retained<Self> {
        let key = format!("toolbar {project}");
        let toolbar =
            NSToolbar::initWithIdentifier(NSToolbar::alloc(mtm), &NSString::from_str(&key));
        toolbar.setAllowsUserCustomization(true);
        let defaults = NSUserDefaults::standardUserDefaults();
        let mode = defaults.integerForKey(&NSString::from_str(&mode_key(&key)));
        toolbar.setDisplayMode(match mode {
            0 => NSToolbarDisplayMode::IconOnly,
            mode => NSToolbarDisplayMode(mode as _),
        });
        let this = Self::alloc(mtm).set_ivars(BarIvars {
            toolbar,
            key,
            owner: RefCell::new(None),
            look: RefCell::new(Look::default()),
            sheet: Cell::new(false),
            pending: Cell::new(false),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.ivars()
            .toolbar
            .setDelegate(Some(ProtocolObject::from_ref(&*this)));
        this
    }

    pub fn attach(&self, owner: &ProjectWindow, window: &NSWindow) {
        let ivars = self.ivars();
        ivars.owner.replace(Some(Weak::new(owner)));
        window.setToolbar(Some(&ivars.toolbar));
        window.setToolbarStyle(NSWindowToolbarStyle::Unified);
        let saved = NSUserDefaults::standardUserDefaults()
            .stringForKey(&NSString::from_str(&ivars.key))
            .map(|s| s.to_string());
        if let Some(saved) = saved {
            self.lay_out(&load(&saved));
        } else {
            self.group();
        }
    }

    pub fn set_look(&self, look: Look) {
        let ivars = self.ivars();
        if *ivars.look.borrow() == look {
            return;
        }
        ivars.look.replace(look);
        // A click's own item must not be removed while its action runs.
        if !ivars.sheet.get() && !ivars.pending.replace(true) {
            let _: () = unsafe {
                msg_send![self, performSelector: sel!(rebuildNow), withObject: None::<&AnyObject>, afterDelay: 0.0f64]
            };
        }
    }

    pub fn sheet_began(&self) {
        self.ivars().sheet.set(true);
        self.ungroup();
    }

    pub fn sheet_ended(&self) {
        let ivars = self.ivars();
        ivars.sheet.set(false);
        ivars.pending.set(false);
        let defaults = NSUserDefaults::standardUserDefaults();
        unsafe {
            defaults.setObject_forKey(
                Some(&NSString::from_str(&save(&self.slots()))),
                &NSString::from_str(&ivars.key),
            )
        };
        defaults.setInteger_forKey(
            ivars.toolbar.displayMode().0 as NSInteger,
            &NSString::from_str(&mode_key(&ivars.key)),
        );
        self.rebuild();
    }

    fn press(&self, id: &str) {
        let owner = self.ivars().owner.borrow().as_ref().and_then(Weak::load);
        if let (Some(owner), Some(item)) = (owner, Item::from_id(id)) {
            owner.press(&item);
        }
    }

    fn item(&self, id: &str) -> Option<Retained<NSToolbarItem>> {
        let mtm = self.mtm();
        let kind = Item::from_id(id)?;
        let look = self.ivars().look.borrow();
        let entry = look.entry(&kind)?;
        let item = NSToolbarItem::initWithItemIdentifier(
            NSToolbarItem::alloc(mtm),
            &NSString::from_str(id),
        );
        item.setLabel(&NSString::from_str(&entry.label));
        item.setToolTip(Some(&NSString::from_str(&entry.tip)));
        let image = icon_image(entry.icon, entry.color, entry.side);
        match &kind {
            Item::Task(name) => {
                let dot = look.dot(name);
                let state = dot.map_or("stopped", |(_, label)| label);
                item.setView(Some(&self.view_item(&image, id, &entry, state, dot)));
                return Some(item);
            }
            Item::Arrange => {
                let value = describe(look.files, look.terminals);
                item.setView(Some(&self.view_item(&image, id, &entry, &value, None)));
                return Some(item);
            }
            _ => {}
        }
        item.setImage(Some(&image));
        item.setBordered(true);
        item.setAutovalidates(false);
        item.setEnabled(entry.enabled);
        unsafe {
            item.setTarget(Some(self));
            item.setAction(Some(sel!(pressItem:)));
        }
        Some(item)
    }

    // Plain items have no accessibility id or value, so tasks and Arrange are views.
    fn view_item(
        &self,
        image: &NSImage,
        id: &str,
        entry: &Entry,
        value: &str,
        dot: Option<(u32, &str)>,
    ) -> Retained<Panel> {
        let mtm = self.mtm();
        let view = panel(mtm, None, 0.0);
        size(&view, VIEW_ITEM, VIEW_ITEM);
        let button = unsafe {
            NSButton::buttonWithImage_target_action(image, Some(self), Some(sel!(pressView:)), mtm)
        };
        button.setBordered(false);
        button.setImageScaling(NSImageScaling::ScaleNone);
        button.setEnabled(entry.enabled);
        button.setToolTip(Some(&NSString::from_str(&entry.tip)));
        button.setAccessibilityLabel(Some(&NSString::from_str(&entry.label)));
        let ax_id = format!("toolbar.{id}");
        button.setAccessibilityIdentifier(Some(&NSString::from_str(&ax_id)));
        unsafe { button.setAccessibilityValue(Some(&NSString::from_str(value))) };
        button.setIdentifier(Some(&NSString::from_str(id)));
        add(&view, &button);
        fill(&button, &view);
        if let Some((color, label)) = dot {
            let dot = status_dot(mtm, DOT, color, label, &format!("{ax_id}.status"));
            add(&view, &dot);
            let offset = entry.side / 2.0;
            eq(&dot.centerXAnchor(), &view.centerXAnchor(), offset);
            eq(&dot.centerYAnchor(), &view.centerYAnchor(), offset);
        }
        view
    }

    // A segment is not its own view, so its image's description is the name System Events reads.
    fn group_item(&self, id: &str, parts: &str) -> Option<Retained<NSToolbarItem>> {
        let mtm = self.mtm();
        let look = self.ivars().look.borrow();
        let entries: Vec<Entry> = parts
            .split('+')
            .map(|part| look.entry(&Item::from_id(part)?))
            .collect::<Option<_>>()?;
        let images: Vec<_> = entries
            .iter()
            .map(|e| {
                let image = icon_image(e.icon, e.color, e.side);
                image.setAccessibilityDescription(Some(&NSString::from_str(&e.label)));
                image
            })
            .collect();
        let control = unsafe {
            NSSegmentedControl::segmentedControlWithImages_trackingMode_target_action(
                &NSArray::from_retained_slice(&images),
                NSSegmentSwitchTracking::Momentary,
                Some(self),
                Some(sel!(pressSegment:)),
                mtm,
            )
        };
        for (i, e) in entries.iter().enumerate() {
            control.setToolTip_forSegment(Some(&NSString::from_str(&e.tip)), i as NSInteger);
            control.setEnabled_forSegment(e.enabled, i as NSInteger);
        }
        let label = entries
            .iter()
            .map(|e| e.label.as_str())
            .collect::<Vec<_>>()
            .join(" | ");
        control.setIdentifier(Some(&NSString::from_str(id)));
        control.setAccessibilityLabel(Some(&NSString::from_str(&label)));
        let item = NSToolbarItem::initWithItemIdentifier(
            NSToolbarItem::alloc(mtm),
            &NSString::from_str(id),
        );
        item.setLabel(&NSString::from_str(&label));
        item.setView(Some(&control));
        Some(item)
    }

    /// The layout with each group split back into its items.
    fn slots(&self) -> Vec<Slot> {
        let text = self
            .ivars()
            .toolbar
            .items()
            .iter()
            .flat_map(|item| {
                let id = item.itemIdentifier().to_string();
                let parts: Vec<String> = match id.strip_prefix(GROUP) {
                    Some(parts) => parts.split('+').map(str::to_string).collect(),
                    None => vec![slot_name(&id)],
                };
                parts
            })
            .collect::<Vec<_>>()
            .join(",");
        load(&text)
    }

    fn lay_out(&self, slots: &[Slot]) {
        let toolbar = &self.ivars().toolbar;
        for i in (0..toolbar.items().count()).rev() {
            toolbar.removeItemAtIndex(i as NSInteger);
        }
        for (i, id) in ids(slots).iter().enumerate() {
            toolbar.insertItemWithItemIdentifier_atIndex(&id, i as NSInteger);
        }
        self.group();
    }

    // Items with no space between them become one segmented control, run by run from the end.
    fn group(&self) {
        let toolbar = &self.ivars().toolbar;
        let slots = self.slots();
        for run in runs(&slots).into_iter().rev() {
            let joined = slots[run.clone()]
                .iter()
                .filter_map(|s| match s {
                    Slot::Item(item) => Some(item.id()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("+");
            for _ in run.clone() {
                toolbar.removeItemAtIndex(run.start as NSInteger);
            }
            toolbar.insertItemWithItemIdentifier_atIndex(
                &NSString::from_str(&format!("{GROUP}{joined}")),
                run.start as NSInteger,
            );
        }
    }

    fn ungroup(&self) {
        let toolbar = &self.ivars().toolbar;
        let ids: Vec<String> = toolbar
            .items()
            .iter()
            .map(|i| i.itemIdentifier().to_string())
            .collect();
        for (i, id) in ids.iter().enumerate().rev() {
            let Some(parts) = id.strip_prefix(GROUP) else {
                continue;
            };
            toolbar.removeItemAtIndex(i as NSInteger);
            for (k, part) in parts.split('+').enumerate() {
                toolbar.insertItemWithItemIdentifier_atIndex(
                    &NSString::from_str(part),
                    (i + k) as NSInteger,
                );
            }
        }
    }

    // An item draws what it had when it was made, so a changed look makes the items again.
    fn rebuild(&self) {
        let slots = self.slots();
        self.lay_out(&slots);
    }
}

fn mode_key(key: &str) -> String {
    format!("{key} mode")
}

fn slot_name(id: &str) -> String {
    if id == unsafe { NSToolbarSpaceItemIdentifier }.to_string() {
        "space".to_string()
    } else if id == unsafe { NSToolbarFlexibleSpaceItemIdentifier }.to_string() {
        "flexible".to_string()
    } else {
        id.to_string()
    }
}

fn ids(slots: &[Slot]) -> Retained<NSArray<NSString>> {
    let ids: Vec<Retained<NSString>> = slots
        .iter()
        .map(|slot| match slot {
            Slot::Item(item) => NSString::from_str(&item.id()),
            Slot::Space => NSString::from_str(&unsafe { NSToolbarSpaceItemIdentifier }.to_string()),
            Slot::Flexible => {
                NSString::from_str(&unsafe { NSToolbarFlexibleSpaceItemIdentifier }.to_string())
            }
        })
        .collect();
    NSArray::from_retained_slice(&ids)
}
