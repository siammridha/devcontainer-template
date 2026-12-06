#[cfg(target_os = "macos")]
fn main() {
    let root = std::env::args().nth(1).unwrap_or_else(|| ".".to_string());
    let root = std::fs::canonicalize(&root).unwrap_or_else(|e| {
        eprintln!("{root}: {e}");
        std::process::exit(1);
    });
    app::run(root);
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("outline-view is an AppKit app and runs only on macOS");
    std::process::exit(1);
}

#[cfg(target_os = "macos")]
mod app {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};

    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSBackingStoreType,
        NSControlTextEditingDelegate, NSOutlineView, NSOutlineViewDataSource,
        NSOutlineViewDelegate, NSScrollView, NSTableColumn, NSTextField, NSView, NSWindow,
        NSWindowStyleMask,
    };
    use objc2_foundation::{NSInteger, NSPoint, NSRect, NSSize, NSString};

    use outline_view::{Entry, children};

    pub struct Ivars {
        root: PathBuf,
        // NSOutlineView compares items by pointer, so each path keeps one NSString for its lifetime.
        items: RefCell<HashMap<PathBuf, Retained<NSString>>>,
        kids: RefCell<HashMap<PathBuf, Vec<Entry>>>,
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "LookoutSpikeTree"]
        #[ivars = Ivars]
        struct Tree;

        unsafe impl NSObjectProtocol for Tree {}

        unsafe impl NSOutlineViewDataSource for Tree {
            #[unsafe(method(outlineView:numberOfChildrenOfItem:))]
            fn number_of_children(
                &self,
                _ov: &NSOutlineView,
                item: Option<&AnyObject>,
            ) -> NSInteger {
                self.with_kids(item, |kids| kids.len() as NSInteger)
            }

            #[unsafe(method_id(outlineView:child:ofItem:))]
            fn child(
                &self,
                _ov: &NSOutlineView,
                index: NSInteger,
                item: Option<&AnyObject>,
            ) -> Retained<AnyObject> {
                let path = self.with_kids(item, |kids| kids[index as usize].path.clone());
                self.item_for(&path)
            }

            #[unsafe(method(outlineView:isItemExpandable:))]
            fn is_expandable(&self, _ov: &NSOutlineView, item: &AnyObject) -> bool {
                path_of(item).is_dir()
            }
        }

        unsafe impl NSControlTextEditingDelegate for Tree {}

        unsafe impl NSOutlineViewDelegate for Tree {
            #[unsafe(method_id(outlineView:viewForTableColumn:item:))]
            fn view_for_item(
                &self,
                _ov: &NSOutlineView,
                _column: Option<&NSTableColumn>,
                item: &AnyObject,
            ) -> Retained<NSView> {
                let path = path_of(item);
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let label = if path.is_dir() {
                    format!("📁 {name}")
                } else {
                    name
                };
                let field = NSTextField::labelWithString(&NSString::from_str(&label), self.mtm());
                Retained::into_super(Retained::into_super(field))
            }
        }

        unsafe impl NSApplicationDelegate for Tree {
            #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
            fn should_terminate_after_last_window_closed(&self, _app: &NSApplication) -> bool {
                true
            }
        }
    );

    impl Tree {
        fn new(mtm: MainThreadMarker, root: PathBuf) -> Retained<Self> {
            let this = Self::alloc(mtm).set_ivars(Ivars {
                root,
                items: RefCell::default(),
                kids: RefCell::default(),
            });
            unsafe { msg_send![super(this), init] }
        }

        fn with_kids<R>(&self, item: Option<&AnyObject>, f: impl FnOnce(&[Entry]) -> R) -> R {
            let dir = item
                .map(path_of)
                .unwrap_or_else(|| self.ivars().root.clone());
            let mut kids = self.ivars().kids.borrow_mut();
            let list = kids
                .entry(dir.clone())
                .or_insert_with(|| children(&dir).unwrap_or_default());
            f(list)
        }

        fn item_for(&self, path: &Path) -> Retained<AnyObject> {
            let mut items = self.ivars().items.borrow_mut();
            let s = items
                .entry(path.to_path_buf())
                .or_insert_with(|| NSString::from_str(&path.to_string_lossy()));
            Retained::into_super(Retained::into_super(s.clone()))
        }
    }

    fn path_of(item: &AnyObject) -> PathBuf {
        let s = item
            .downcast_ref::<NSString>()
            .expect("outline items are NSStrings");
        PathBuf::from(s.to_string())
    }

    pub fn run(root: PathBuf) {
        let mtm = MainThreadMarker::new().expect("must run on the main thread");
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);

        let tree = Tree::new(mtm, root.clone());
        app.setDelegate(Some(ProtocolObject::from_ref(&*tree)));

        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(360.0, 600.0));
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
            "Outline spike — {}",
            root.display()
        )));

        let column = NSTableColumn::initWithIdentifier(
            NSTableColumn::alloc(mtm),
            &NSString::from_str("name"),
        );
        column.setWidth(340.0);
        let outline = NSOutlineView::initWithFrame(NSOutlineView::alloc(mtm), frame);
        outline.addTableColumn(&column);
        outline.setHeaderView(None);
        unsafe {
            outline.setOutlineTableColumn(Some(&column));
            outline.setDataSource(Some(ProtocolObject::from_ref(&*tree)));
            outline.setDelegate(Some(ProtocolObject::from_ref(&*tree)));
        }

        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), frame);
        scroll.setDocumentView(Some(&outline));
        scroll.setHasVerticalScroller(true);
        window.setContentView(Some(&scroll));
        window.center();
        window.makeKeyAndOrderFront(None);

        app.activate();
        app.run();
    }
}
