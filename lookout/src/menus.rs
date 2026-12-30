#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    File,
    Folder,
    Empty,
    Many,
    Change,
}

#[derive(Clone, Copy, Debug)]
pub struct Ctx {
    pub place: Place,
    pub text: bool,
    pub markdown: bool,
    pub can_paste: bool,
    pub same_folder: bool,
    pub hidden_shown: bool,
    pub change: Option<ChangeCtx>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ChangeCtx {
    pub folder: bool,
    pub deleted: bool,
    pub staged: bool,
    pub unstaged: bool,
    pub head_text: bool,
    pub tracked: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Open,
    OpenWith,
    OpenPreview,
    ShowInFinder,
    OpenInTerminal,
    Rename,
    Duplicate,
    MoveToTrash,
    Cut,
    Copy,
    Paste,
    CopyPath,
    CopyRelativePath,
    Share,
    NewFile,
    NewFolder,
    NewFolderWithSelection,
    ShowHiddenFiles,
    OpenChanges,
    OpenFile,
    OpenFileHead,
    Stage,
    Unstage,
    Discard,
    AddToGitignore,
    Separator,
}

impl Item {
    pub fn title(self) -> &'static str {
        match self {
            Item::Open => "Open",
            Item::OpenWith => "Open With",
            Item::OpenPreview => "Open Preview",
            Item::ShowInFinder => "Show in Finder",
            Item::OpenInTerminal => "Open in Terminal",
            Item::Rename => "Rename",
            Item::Duplicate => "Duplicate",
            Item::MoveToTrash => "Move to Trash",
            Item::Cut => "Cut",
            Item::Copy => "Copy",
            Item::Paste => "Paste",
            Item::CopyPath => "Copy Path",
            Item::CopyRelativePath => "Copy Relative Path",
            Item::Share => "Share",
            Item::NewFile => "New File",
            Item::NewFolder => "New Folder",
            Item::NewFolderWithSelection => "New Folder with Selection",
            Item::ShowHiddenFiles => "Show Hidden Files",
            Item::OpenChanges => "Open Changes",
            Item::OpenFile => "Open File",
            Item::OpenFileHead => "Open File (HEAD)",
            Item::Stage => "Stage Changes",
            Item::Unstage => "Unstage Changes",
            Item::Discard => "Discard Changes…",
            Item::AddToGitignore => "Add to .gitignore",
            Item::Separator => "-",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub item: Item,
    pub enabled: bool,
}

pub fn items(ctx: &Ctx) -> Vec<Entry> {
    use Item::*;

    let all: &[Item] = match ctx.place {
        Place::File => &[
            Open,
            OpenWith,
            OpenPreview,
            Separator,
            ShowInFinder,
            Separator,
            Rename,
            Duplicate,
            MoveToTrash,
            Separator,
            Cut,
            Copy,
            Paste,
            Separator,
            CopyPath,
            CopyRelativePath,
            Separator,
            Share,
            Separator,
            NewFile,
            NewFolder,
        ],
        Place::Folder => &[
            Open,
            OpenWith,
            Separator,
            ShowInFinder,
            OpenInTerminal,
            Separator,
            NewFile,
            NewFolder,
            Separator,
            Rename,
            Duplicate,
            MoveToTrash,
            Separator,
            Cut,
            Copy,
            Paste,
            Separator,
            CopyPath,
            CopyRelativePath,
            Separator,
            Share,
        ],
        Place::Empty => &[
            NewFile,
            NewFolder,
            Separator,
            Paste,
            Separator,
            ShowInFinder,
            OpenInTerminal,
            Separator,
            ShowHiddenFiles,
        ],
        Place::Many => &[
            Open,
            OpenWith,
            Separator,
            Duplicate,
            MoveToTrash,
            Separator,
            Cut,
            Copy,
            Separator,
            NewFolderWithSelection,
        ],
        Place::Change => &[
            OpenChanges,
            OpenFile,
            OpenFileHead,
            Separator,
            Stage,
            Unstage,
            Discard,
            Separator,
            AddToGitignore,
            Separator,
            CopyPath,
            CopyRelativePath,
            Separator,
            MoveToTrash,
        ],
    };
    let change = ctx.change.unwrap_or_default();

    let mut entries: Vec<Entry> = Vec::new();
    for &item in all {
        let shown = match item {
            OpenPreview => ctx.markdown,
            Stage => change.unstaged,
            Unstage => change.staged,
            NewFolderWithSelection => ctx.same_folder,
            Separator => entries.last().is_some_and(|e| e.item != Separator),
            _ => true,
        };
        if !shown {
            continue;
        }
        let mut enabled = match item {
            Paste => ctx.can_paste,
            OpenFile => !change.deleted,
            MoveToTrash => !change.deleted,
            OpenFileHead => change.head_text,
            AddToGitignore => !change.tracked,
            _ => true,
        };
        if change.folder {
            enabled &= matches!(
                item,
                CopyPath | CopyRelativePath | AddToGitignore | MoveToTrash | Separator
            );
        }
        entries.push(Entry { item, enabled });
    }
    if entries.last().is_some_and(|e| e.item == Separator) {
        entries.pop();
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change() -> ChangeCtx {
        ChangeCtx {
            folder: false,
            deleted: false,
            staged: true,
            unstaged: true,
            head_text: true,
            tracked: false,
        }
    }

    fn ctx(place: Place) -> Ctx {
        Ctx {
            place,
            text: true,
            markdown: true,
            can_paste: true,
            same_folder: true,
            hidden_shown: false,
            change: (place == Place::Change).then(change),
        }
    }

    fn titles(ctx: &Ctx) -> Vec<&'static str> {
        items(ctx).iter().map(|e| e.item.title()).collect()
    }

    fn greyed(ctx: &Ctx) -> Vec<Item> {
        items(ctx)
            .iter()
            .filter(|e| !e.enabled)
            .map(|e| e.item)
            .collect()
    }

    fn has(ctx: &Ctx, item: Item) -> bool {
        items(ctx).iter().any(|e| e.item == item)
    }

    #[test]
    fn file_menu_order() {
        assert_eq!(
            titles(&ctx(Place::File)),
            [
                "Open",
                "Open With",
                "Open Preview",
                "-",
                "Show in Finder",
                "-",
                "Rename",
                "Duplicate",
                "Move to Trash",
                "-",
                "Cut",
                "Copy",
                "Paste",
                "-",
                "Copy Path",
                "Copy Relative Path",
                "-",
                "Share",
                "-",
                "New File",
                "New Folder",
            ]
        );
    }

    #[test]
    fn folder_menu_order() {
        assert_eq!(
            titles(&ctx(Place::Folder)),
            [
                "Open",
                "Open With",
                "-",
                "Show in Finder",
                "Open in Terminal",
                "-",
                "New File",
                "New Folder",
                "-",
                "Rename",
                "Duplicate",
                "Move to Trash",
                "-",
                "Cut",
                "Copy",
                "Paste",
                "-",
                "Copy Path",
                "Copy Relative Path",
                "-",
                "Share",
            ]
        );
    }

    #[test]
    fn empty_menu_order() {
        assert_eq!(
            titles(&ctx(Place::Empty)),
            [
                "New File",
                "New Folder",
                "-",
                "Paste",
                "-",
                "Show in Finder",
                "Open in Terminal",
                "-",
                "Show Hidden Files",
            ]
        );
    }

    #[test]
    fn many_menu_order() {
        assert_eq!(
            titles(&ctx(Place::Many)),
            [
                "Open",
                "Open With",
                "-",
                "Duplicate",
                "Move to Trash",
                "-",
                "Cut",
                "Copy",
                "-",
                "New Folder with Selection",
            ]
        );
    }

    #[test]
    fn change_menu_order() {
        assert_eq!(
            titles(&ctx(Place::Change)),
            [
                "Open Changes",
                "Open File",
                "Open File (HEAD)",
                "-",
                "Stage Changes",
                "Unstage Changes",
                "Discard Changes…",
                "-",
                "Add to .gitignore",
                "-",
                "Copy Path",
                "Copy Relative Path",
                "-",
                "Move to Trash",
            ]
        );
    }

    #[test]
    fn preview_only_for_markdown() {
        let mut c = ctx(Place::File);
        assert!(has(&c, Item::OpenPreview));
        c.markdown = false;
        assert!(!has(&c, Item::OpenPreview));
    }

    #[test]
    fn paste_greyed_without_pasteboard() {
        for place in [Place::File, Place::Folder, Place::Empty] {
            let mut c = ctx(place);
            assert_eq!(greyed(&c), []);
            c.can_paste = false;
            assert_eq!(greyed(&c), [Item::Paste]);
        }
    }

    #[test]
    fn new_folder_with_selection_needs_one_folder() {
        let mut c = ctx(Place::Many);
        c.same_folder = false;
        assert!(!has(&c, Item::NewFolderWithSelection));
        assert_eq!(titles(&c).last(), Some(&"Copy"));
    }

    #[test]
    fn stage_and_unstage_follow_state() {
        for (staged, unstaged) in [(false, true), (true, false), (true, true), (false, false)] {
            let mut c = ctx(Place::Change);
            c.change = Some(ChangeCtx {
                staged,
                unstaged,
                ..change()
            });
            assert_eq!(has(&c, Item::Stage), unstaged);
            assert_eq!(has(&c, Item::Unstage), staged);
        }
    }

    #[test]
    fn deleted_change_greys_open_file_and_trash() {
        let mut c = ctx(Place::Change);
        c.change = Some(ChangeCtx {
            deleted: true,
            ..change()
        });
        assert_eq!(greyed(&c), [Item::OpenFile, Item::MoveToTrash]);
    }

    #[test]
    fn head_greyed_when_not_text_in_head() {
        let mut c = ctx(Place::Change);
        c.change = Some(ChangeCtx {
            head_text: false,
            ..change()
        });
        assert_eq!(greyed(&c), [Item::OpenFileHead]);
    }

    #[test]
    fn gitignore_greyed_when_tracked() {
        let mut c = ctx(Place::Change);
        c.change = Some(ChangeCtx {
            tracked: true,
            ..change()
        });
        assert_eq!(greyed(&c), [Item::AddToGitignore]);
    }

    #[test]
    fn nested_repo_row_only_four_on() {
        let mut c = ctx(Place::Change);
        c.change = Some(ChangeCtx {
            folder: true,
            ..change()
        });
        let on: Vec<Item> = items(&c)
            .iter()
            .filter(|e| e.enabled && e.item != Item::Separator)
            .map(|e| e.item)
            .collect();
        assert_eq!(
            on,
            [
                Item::AddToGitignore,
                Item::CopyPath,
                Item::CopyRelativePath,
                Item::MoveToTrash,
            ]
        );
    }
}
