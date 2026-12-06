#[cfg(target_os = "macos")]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [ws, session, command @ ..] = args.as_slice() else {
        eprintln!("usage: terminal-view <workspace-folder> <session> [command...]");
        std::process::exit(2);
    };
    let ws = std::fs::canonicalize(ws).unwrap_or_else(|e| {
        eprintln!("{ws}: {e}");
        std::process::exit(1);
    });
    let program = terminal_view::pty_program(&ws, session, command).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(2);
    });
    app::run(&terminal_view::window_title(&ws, session), program);
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("terminal-view is an AppKit app and runs only on macOS");
    std::process::exit(1);
}

#[cfg(target_os = "macos")]
mod app {
    use objc2::rc::Retained;
    use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSBackingStoreType,
        NSMenu, NSMenuItem, NSWindow, NSWindowStyleMask,
    };
    use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

    use terminal_view::terminal_view::TerminalView;

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "LookoutSpikeTerminalApp"]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl NSApplicationDelegate for Delegate {
            #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
            fn should_terminate_after_last_window_closed(&self, _app: &NSApplication) -> bool {
                true
            }
        }
    );

    impl Delegate {
        fn new(mtm: MainThreadMarker) -> Retained<Self> {
            unsafe { msg_send![Self::alloc(mtm), init] }
        }
    }

    pub fn run(title: &str, (program, args): (String, Vec<String>)) {
        let mtm = MainThreadMarker::new().expect("must run on the main thread");
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
        let delegate = Delegate::new(mtm);
        app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        app.setMainMenu(Some(&main_menu(mtm)));

        let view = TerminalView::spawn(mtm, program, args).unwrap_or_else(|e| {
            eprintln!("could not start the terminal: {e}");
            std::process::exit(1);
        });

        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(800.0, 500.0));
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
        window.setTitle(&NSString::from_str(title));
        window.setContentView(Some(&view));
        window.center();
        window.makeKeyAndOrderFront(None);

        app.activate();
        app.run();
    }

    // Without menu items for these key equivalents, Command-C/V/A never reach the view.
    fn main_menu(mtm: MainThreadMarker) -> Retained<NSMenu> {
        let bar = NSMenu::new(mtm);
        for (title, items) in [
            ("Terminal View", &[("Quit", "q", sel!(terminate:))][..]),
            (
                "Edit",
                &[
                    ("Copy", "c", sel!(copy:)),
                    ("Paste", "v", sel!(paste:)),
                    ("Select All", "a", sel!(selectAll:)),
                ][..],
            ),
        ] {
            let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(title));
            for &(name, key, action) in items {
                let item = unsafe {
                    NSMenuItem::initWithTitle_action_keyEquivalent(
                        NSMenuItem::alloc(mtm),
                        &NSString::from_str(name),
                        Some(action),
                        &NSString::from_str(key),
                    )
                };
                menu.addItem(&item);
            }
            let holder = NSMenuItem::new(mtm);
            holder.setSubmenu(Some(&menu));
            bar.addItem(&holder);
        }
        bar
    }
}
