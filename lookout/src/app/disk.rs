use std::path::{Path, PathBuf};

use objc2::rc::Retained;
use objc2_foundation::{NSError, NSFileManager, NSString, NSURL};

use lookout::file_ops::Disk;

pub struct MacDisk;

fn url(path: &Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
}

fn reason(e: Retained<NSError>) -> String {
    e.localizedDescription().to_string()
}

impl Disk for MacDisk {
    fn move_item(&self, from: &Path, to: &Path) -> Result<(), String> {
        NSFileManager::defaultManager()
            .moveItemAtURL_toURL_error(&url(from), &url(to))
            .map_err(reason)
    }

    fn copy_item(&self, from: &Path, to: &Path) -> Result<(), String> {
        NSFileManager::defaultManager()
            .copyItemAtURL_toURL_error(&url(from), &url(to))
            .map_err(reason)
    }

    fn trash(&self, path: &Path) -> Result<PathBuf, String> {
        let mut resulting = None;
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&url(path), Some(&mut resulting))
            .map_err(reason)?;
        resulting
            .and_then(|u| u.path())
            .map(|p| PathBuf::from(p.to_string()))
            .ok_or_else(|| "The Trash didn't say where it put the item.".into())
    }
}
