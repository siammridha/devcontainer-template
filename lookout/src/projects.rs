use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

pub const LIST_FILE: &str = "projects.json";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    pub path: PathBuf,
}

impl Project {
    pub fn name(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.path.display().to_string())
    }

    pub fn color_index(&self) -> usize {
        let hash = self.name().bytes().fold(0x811c_9dc5_u32, |h, b| {
            (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
        });
        hash as usize % PROJECT_COLORS.len()
    }

    pub fn short_path(&self, home: &Path) -> String {
        match self.path.strip_prefix(home) {
            Ok(_) if home.as_os_str().is_empty() => self.path.display().to_string(),
            Ok(rest) if rest.as_os_str().is_empty() => "~".to_string(),
            Ok(rest) => format!("~/{}", rest.display()),
            _ => self.path.display().to_string(),
        }
    }
}

pub const PROJECT_COLORS: [u32; 8] = [
    0xe8590c, 0x7c5cff, 0x2f9e44, 0x1c7ed6, 0xd6336c, 0xf08c00, 0x0ca678, 0xae3ec9,
];

pub fn default_folder(home: &Path) -> PathBuf {
    home.join("Library/Application Support/Lookout")
}

pub fn load(folder: &Path) -> Result<Vec<Project>, String> {
    let file = folder.join(LIST_FILE);
    let text = match fs::read_to_string(&file) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(format!("{}: {e}", file.display())),
    };
    let paths: Vec<PathBuf> =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(paths.into_iter().map(|path| Project { path }).collect())
}

pub fn save(folder: &Path, projects: &[Project]) -> Result<(), String> {
    fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let paths: Vec<&Path> = projects.iter().map(|p| p.path.as_path()).collect();
    let text = serde_json::to_string_pretty(&paths).map_err(|e| e.to_string())?;
    let file = folder.join(LIST_FILE);
    let tmp = folder.join(format!(".{LIST_FILE}.tmp"));
    fs::write(&tmp, text + "\n")
        .and_then(|()| fs::rename(&tmp, &file))
        .map_err(|e| format!("{}: {e}", file.display()))
}

pub fn add(projects: &mut Vec<Project>, folder: &Path) -> Result<Project, String> {
    let path = folder
        .canonicalize()
        .map_err(|e| format!("{}: {e}", folder.display()))?;
    if !path.join(".devcontainer/devcontainer.json").is_file() {
        return Err(format!(
            "{} has no .devcontainer/devcontainer.json",
            path.display()
        ));
    }
    let project = Project { path };
    if !projects.contains(&project) {
        projects.push(project.clone());
        projects.sort_by(|a, b| a.name().cmp(&b.name()).then_with(|| a.path.cmp(&b.path)));
    }
    Ok(project)
}

pub fn remove(projects: &mut Vec<Project>, path: &Path) {
    projects.retain(|p| p.path != path);
}

pub fn move_to(new_folder: &Path, current: &[Project]) -> Result<Vec<Project>, String> {
    if new_folder.join(LIST_FILE).exists() {
        return load(new_folder);
    }
    save(new_folder, current)?;
    Ok(current.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn project_dir(root: &Path, name: &str) -> PathBuf {
        let dir = root.join(name);
        fs::create_dir_all(dir.join(".devcontainer")).unwrap();
        fs::write(dir.join(".devcontainer/devcontainer.json"), "{}").unwrap();
        dir.canonicalize().unwrap()
    }

    #[test]
    fn the_color_comes_from_the_folder_name() {
        let color = |p: &str| {
            Project {
                path: PathBuf::from(p),
            }
            .color_index()
        };
        assert_eq!(color("/code/acme-api"), 2);
        assert_eq!(color("/elsewhere/acme-api"), 2);
        assert_eq!(color("/code/fixture-b"), 5);
        assert!(["a", "bb", "ccc", "dddd", ""].iter().all(|n| color(n) < 8));
    }

    #[test]
    fn the_home_folder_shows_as_a_tilde() {
        let project = Project {
            path: PathBuf::from("/Users/me/code/acme-api"),
        };
        assert_eq!(
            project.short_path(Path::new("/Users/me")),
            "~/code/acme-api"
        );
        assert_eq!(
            project.short_path(Path::new("/Users/other")),
            "/Users/me/code/acme-api"
        );
        assert_eq!(project.short_path(Path::new("")), "/Users/me/code/acme-api");
        assert_eq!(
            Project {
                path: PathBuf::from("/Users/me"),
            }
            .short_path(Path::new("/Users/me")),
            "~"
        );
    }

    #[test]
    fn a_missing_list_file_is_an_empty_list() {
        let tmp = TempDir::new().unwrap();
        assert_eq!(load(&tmp.path().join("nope")).unwrap(), vec![]);
    }

    #[test]
    fn saved_projects_load_back() {
        let tmp = TempDir::new().unwrap();
        let list = vec![Project {
            path: project_dir(tmp.path(), "a"),
        }];
        let folder = tmp.path().join("store/deeper");
        save(&folder, &list).unwrap();
        save(&folder, &list).unwrap();
        assert_eq!(load(&folder).unwrap(), list);
        let files: Vec<_> = fs::read_dir(&folder)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(files, [LIST_FILE]);
    }

    #[test]
    fn a_broken_list_file_is_an_error() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join(LIST_FILE), "not json").unwrap();
        assert!(load(tmp.path()).is_err());
    }

    #[test]
    fn add_needs_a_devcontainer_json() {
        let tmp = TempDir::new().unwrap();
        let plain = tmp.path().join("plain");
        fs::create_dir(&plain).unwrap();
        let mut list = vec![];
        assert!(add(&mut list, &plain).is_err());
        assert!(list.is_empty());
    }

    #[test]
    fn add_keeps_the_list_sorted_by_name_without_duplicates() {
        let tmp = TempDir::new().unwrap();
        let b = project_dir(tmp.path(), "beta");
        let a = project_dir(tmp.path(), "alpha");
        let mut list = vec![];
        add(&mut list, &b).unwrap();
        add(&mut list, &a).unwrap();
        add(&mut list, &tmp.path().join("beta/../beta")).unwrap();
        let names: Vec<String> = list.iter().map(Project::name).collect();
        assert_eq!(names, ["alpha", "beta"]);
    }

    #[test]
    fn remove_drops_only_that_project() {
        let tmp = TempDir::new().unwrap();
        let a = project_dir(tmp.path(), "a");
        let b = project_dir(tmp.path(), "b");
        let mut list = vec![];
        add(&mut list, &a).unwrap();
        add(&mut list, &b).unwrap();
        remove(&mut list, &a);
        assert_eq!(list, vec![Project { path: b }]);
    }

    #[test]
    fn moving_to_an_empty_folder_copies_the_current_list() {
        let tmp = TempDir::new().unwrap();
        let list = vec![Project {
            path: project_dir(tmp.path(), "a"),
        }];
        let new = tmp.path().join("new");
        assert_eq!(move_to(&new, &list).unwrap(), list);
        assert_eq!(load(&new).unwrap(), list);
    }

    #[test]
    fn moving_to_a_folder_with_a_list_uses_that_list() {
        let tmp = TempDir::new().unwrap();
        let theirs = vec![Project {
            path: project_dir(tmp.path(), "theirs"),
        }];
        let new = tmp.path().join("new");
        save(&new, &theirs).unwrap();
        let mine = vec![Project {
            path: project_dir(tmp.path(), "mine"),
        }];
        assert_eq!(move_to(&new, &mine).unwrap(), theirs);
    }
}
