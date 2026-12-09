use std::ffi::{CStr, c_char, c_void};
use std::path::Path;

use dispatch2::DispatchQueue;
use objc2_foundation::{NSArray, NSString};

use lookout::git::ignored_event;

type Stream = *mut c_void;
type Callback =
    extern "C" fn(Stream, *mut c_void, usize, *const *const c_char, *const u32, *const u64);

#[repr(C)]
struct Context {
    version: isize,
    info: *mut c_void,
    retain: *const c_void,
    release: *const c_void,
    copy_description: *const c_void,
}

const SINCE_NOW: u64 = u64::MAX;
const FILE_EVENTS: u32 = 0x10;
// Batches come at most this often, so a burst longer than this arrives in several.
const LATENCY: f64 = 0.25;

#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    fn FSEventStreamCreate(
        allocator: *const c_void,
        callback: Callback,
        context: *const Context,
        paths: *const c_void,
        since: u64,
        latency: f64,
        flags: u32,
    ) -> Stream;
    fn FSEventStreamSetDispatchQueue(stream: Stream, queue: *const c_void);
    fn FSEventStreamStart(stream: Stream) -> bool;
    fn FSEventStreamStop(stream: Stream);
    fn FSEventStreamInvalidate(stream: Stream);
    fn FSEventStreamRelease(stream: Stream);
}

struct Info {
    root: String,
    git_dir: Option<String>,
    on_change: Box<dyn Fn()>,
}

impl Info {
    fn relevant(&self, path: &str) -> bool {
        let under = |root: &str| {
            path.strip_prefix(root)
                .filter(|rest| rest.is_empty() || rest.starts_with('/'))
                .map(|rest| rest.trim_start_matches('/').to_string())
        };
        let rel = match self.git_dir.as_deref().and_then(under) {
            Some(rest) => format!(".git/{rest}"),
            None => match under(&self.root) {
                Some(rel) => rel,
                None => return true,
            },
        };
        !ignored_event(&rel)
    }
}

pub struct Watcher {
    stream: Stream,
    _info: Box<Info>,
}

extern "C" fn changed(
    _stream: Stream,
    info: *mut c_void,
    count: usize,
    paths: *const *const c_char,
    _flags: *const u32,
    _ids: *const u64,
) {
    let info = unsafe { &*(info as *const Info) };
    let paths = unsafe { std::slice::from_raw_parts(paths, count) };
    let relevant = paths
        .iter()
        .any(|&p| info.relevant(&unsafe { CStr::from_ptr(p) }.to_string_lossy()));
    if relevant {
        (info.on_change)();
    }
}

impl Watcher {
    pub fn start(
        folder: &Path,
        git_dir: Option<&Path>,
        on_change: impl Fn() + 'static,
    ) -> Option<Self> {
        // FSEvents reports real paths, such as /private/var for /var.
        let root = std::fs::canonicalize(folder).ok()?;
        let git_dir = git_dir
            .and_then(|dir| std::fs::canonicalize(dir).ok())
            .filter(|dir| !dir.starts_with(&root));
        let info = Box::new(Info {
            root: root.to_string_lossy().into_owned(),
            git_dir: git_dir.map(|dir| dir.to_string_lossy().into_owned()),
            on_change: Box::new(on_change),
        });
        let context = Context {
            version: 0,
            info: &*info as *const Info as *mut c_void,
            retain: std::ptr::null(),
            release: std::ptr::null(),
            copy_description: std::ptr::null(),
        };
        let paths: Vec<_> = std::iter::once(&info.root)
            .chain(&info.git_dir)
            .map(|path| NSString::from_str(path))
            .collect();
        let paths = NSArray::from_retained_slice(&paths);
        let stream = unsafe {
            FSEventStreamCreate(
                std::ptr::null(),
                changed,
                &context,
                &*paths as *const NSArray<NSString> as *const c_void,
                SINCE_NOW,
                LATENCY,
                FILE_EVENTS,
            )
        };
        if stream.is_null() {
            return None;
        }
        unsafe {
            FSEventStreamSetDispatchQueue(
                stream,
                DispatchQueue::main() as *const DispatchQueue as *const c_void,
            );
            if !FSEventStreamStart(stream) {
                FSEventStreamInvalidate(stream);
                FSEventStreamRelease(stream);
                return None;
            }
        }
        Some(Self {
            stream,
            _info: info,
        })
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        unsafe {
            FSEventStreamStop(self.stream);
            FSEventStreamInvalidate(self.stream);
            FSEventStreamRelease(self.stream);
        }
    }
}
