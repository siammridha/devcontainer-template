use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
}

pub fn children(dir: &Path) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for item in std::fs::read_dir(dir)?.flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        if name == ".git" {
            continue;
        }
        let path = item.path();
        entries.push(Entry {
            name,
            is_dir: path.is_dir(),
            path,
        });
    }
    entries.sort_by_cached_key(|e| (!e.is_dir, e.name.to_lowercase()));
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn names(entries: &[Entry]) -> Vec<&str> {
        entries.iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn folders_come_first_then_files_ignoring_case() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("b.rs"), "").unwrap();
        fs::write(dir.path().join("A.md"), "").unwrap();
        fs::create_dir(dir.path().join("src")).unwrap();
        fs::create_dir(dir.path().join("Docs")).unwrap();

        let entries = children(dir.path()).unwrap();

        assert_eq!(names(&entries), ["Docs", "src", "A.md", "b.rs"]);
        assert!(entries[0].is_dir && entries[1].is_dir);
        assert!(!entries[2].is_dir && !entries[3].is_dir);
        assert_eq!(entries[1].path, dir.path().join("src"));
    }

    #[test]
    fn the_git_folder_is_hidden_but_other_dotfiles_show() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(".git")).unwrap();
        fs::create_dir(dir.path().join(".devcontainer")).unwrap();
        fs::write(dir.path().join(".gitignore"), "").unwrap();

        assert_eq!(
            names(&children(dir.path()).unwrap()),
            [".devcontainer", ".gitignore"]
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_to_a_folder_counts_as_a_folder() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("real")).unwrap();
        fs::write(dir.path().join("a.txt"), "").unwrap();
        std::os::unix::fs::symlink(dir.path().join("real"), dir.path().join("link")).unwrap();
        std::os::unix::fs::symlink(dir.path().join("gone"), dir.path().join("broken")).unwrap();

        let entries = children(dir.path()).unwrap();

        assert_eq!(names(&entries), ["link", "real", "a.txt", "broken"]);
        assert!(entries[0].is_dir && !entries[3].is_dir);
    }

    #[test]
    fn a_missing_folder_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        assert!(children(&dir.path().join("nope")).is_err());
    }
}
