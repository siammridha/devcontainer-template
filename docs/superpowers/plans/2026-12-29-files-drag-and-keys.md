# Files tab: drag and drop, and keys — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The Files tab gets every Finder drag-and-drop and keyboard feature in the spec, with undo and redo for every file action.

**Architecture:** The rules live in two new pure modules: `src/file_nav.rs` handles keys and selection, and `src/file_ops.rs` handles names, drops, moves and undo. They are tested on Linux. The tree's table becomes a subclass, `FilesTable`, that turns key presses and empty-area drags into calls to the project window, using the same "store on the list, send a selector to the target" pattern that `fileRenamed:` uses. Drag and drop goes through the table's own data source methods on `FileList`. Undo uses one `NSUndoManager` per project window. Each undo entry carries a Rust `Step` inside a small Objective-C object, so the undo manager owns it and frees it.

**Tech Stack:** Rust, objc2 0.6, objc2-app-kit / objc2-foundation 0.3, the new `objc2-quick-look-ui = "0.3"`, `cargo nextest`, AppleScript/JXA Mac tests in `lookout/test-on-mac.sh`.

**Spec:** `docs/superpowers/specs/2026-12-29-files-drag-and-keys-design.md`

## Global Constraints

- Only the Files tab changes. The Changes list (`file_list::table(.., flat: true, ..)`) keeps a plain `NSTableView` and gets no dragging and no new keys.
- Where Finder and VS Code differ, do what Finder does.
- No ⌘⌥-drag, no aliases, no symlinks, no ⌘X for files, no confirm dialogs, no new right-click items.
- Icons are SF Symbols only. Every new control is visible to accessibility with a role, a label and a press action.
- Rust follows ownership: no `static`/`OnceLock`/global caches for this work. Undo steps are owned by the undo manager's entries.
- Comments only for a hidden gotcha, one short line. Never describe what code does.
- Never use `sed -i`. Use the Edit tool.
- Builds use every CPU: never pass `-j`, `--build-jobs` or `CARGO_BUILD_JOBS`.
- Tests: `cargo nextest run` and `cargo clippy --all-targets` in `lookout/`. The Mac build and clippy run through `VM_HOST=host.docker.internal VM_PORT=2222 lookout/vm-build.sh`, which needs the user's relay.
- Mac tests: never wait blindly. Each wait reads real state with a short time limit. A failed step's dependent checks are recorded as SKIP with what they needed. On a paused FAIL, fix it and write `lookout/build/retry`. Ask the user before starting any new run.
- Commits: no Co-Authored-By trailer. Update `lookout/README.md` in the same commit as the behavior it describes.
- Error toasts use the existing `self.toast(Tone::Error, title, detail)`. Titles are "Couldn't move <name>", "Couldn't copy <name>", "Couldn't undo <action name>" and "Couldn't redo <action name>".
- The name-clash sheet text, exactly: `An item named “<name>” already exists in this location. Do you want to replace it with the one you're moving?` (or `…copying?`). Buttons: **Keep Both**, **Stop**, **Replace**. The checkbox is **Apply to all**, shown only when more than one item clashes.
- Copy names: `a copy.txt`, `a copy 2.txt`, and so on; a folder becomes `src copy`. Keep Both names: `a 2.txt`, `a 3.txt`, and so on.
- Undo menu names: `Move of “a.txt”`, `Copy of 3 Items`, `Duplicate of “a.txt”`, `Rename`, `New File`, `New Folder`. Move to Trash uses `Move of …`, as Finder does.

## Review Focus

1. **Rows reload while a drag is held** (git reads a change from the container mid-drag). The drag and the drop target must stay right. Rows that arrive mid-drag wait until the drag ends, as they do while a name field is open. Pinned by a Mac check in Task 9.
2. **Undo after the file changed outside Lookout** (deleted or recreated from the container). Expected: an error toast, nothing on disk changes, and the step is dropped. Pinned by `reverse_checks_everything_before_acting` in Task 5.
3. **Pasting a folder into a folder inside itself** (⌘C on `src`, select `src/lib`, ⌘V). Expected: an error toast "Couldn't copy src" with "A folder can't go inside itself.", and nothing else happens. Pinned by `transfer_refuses_folder_into_itself` in Task 5.
4. **Odd names in copy and Keep Both names:** dotfiles, two extensions, spaces, non-ASCII. Expected: `.env copy`, `a b.tar copy.gz`, `ünï 2.txt`. Pinned by the name tests in Task 5.
5. **⌥→ on a folder with 5,000 files in 500 folders.** Expected: every row shows within 5 s, and Lookout stays under 70 MB. Pinned by a Mac check in Task 2.

---

## Before Task 1

- [ ] Ask the user what to do with their uncommitted changes in `lookout/test-on-mac.sh` and `lookout/watch.sh` on `host-tasks`. Every task edits `test-on-mac.sh`, so those changes must not be committed by accident. Do what they say, then go on.
- [ ] Create branch `files-drag-and-keys` from `host-tasks`, since `host-tasks` is not merged yet.
- [ ] Commit the spec and this plan: `git add -- docs/superpowers/specs/2026-12-29-files-drag-and-keys-design.md docs/superpowers/plans/2026-12-29-files-drag-and-keys.md && git commit -m "Files drag and keys: design and plan" -- docs/superpowers/specs/2026-12-29-files-drag-and-keys-design.md docs/superpowers/plans/2026-12-29-files-drag-and-keys.md`

---

### Task 1: Key and selection rules (`file_nav.rs`)

**Files:**
- Create: `lookout/src/file_nav.rs` (tests inside, `#[cfg(test)] mod tests`)
- Modify: `lookout/src/lib.rs` (`pub mod file_nav;`)

**Interfaces:**
- Consumes: `tree::{FileRow, Kind, pick, Pick}`. Also `tree::HIDDEN`: make it `pub const HIDDEN`.
- Produces:
  - `pub struct Mods { pub shift: bool, pub option: bool, pub command: bool, pub control: bool }`
  - `pub enum Key { Up, Down, ExtendUp, ExtendDown, Right, Left, OpenAll, Rename, Open, Parent, QuickLook, ToggleHidden, Type(char) }` (derive `Clone, Copy, Debug, PartialEq, Eq`)
  - `pub fn key_for(code: u16, chars: &str, mods: Mods) -> Option<Key>`
  - `pub struct Sel { pub selection: Vec<String>, pub anchor: Option<String>, pub cursor: Option<String> }` (derive `Clone, Debug, PartialEq, Eq, Default`)
  - `pub fn step(order: &[String], sel: &Sel, down: bool, extend: bool) -> Sel`
  - `pub fn right(rows: &[FileRow], selection: &[String]) -> Vec<String>`: the closed folders to open
  - `pub enum Left { Close(Vec<String>), Select(String), Nothing }`
  - `pub fn left(rows: &[FileRow], selection: &[String], cursor: Option<&str>) -> Left`
  - `pub fn parent(path: &str) -> Option<&str>`
  - `pub fn folders_inside(path: &str, read_dir: &dyn Fn(&str) -> Vec<String>, show_hidden: bool) -> Vec<String>`. `read_dir` has the format of `project_window::list_dir` (subfolders end in `/`). Returns `path` and every folder below it.
  - `pub const PAUSE: Duration = Duration::from_secs(1);`
  - `pub fn typed(before: &str, last: Option<Instant>, now: Instant, ch: char) -> String`
  - `pub fn type_select(rows: &[FileRow], typed: &str) -> Option<String>`
  - `pub fn box_pick(before: &[String], boxed: &[String], toggle: bool) -> Vec<String>`
  - `pub fn spring_close(opened: &[String], drop_dir: Option<&str>) -> Vec<String>`: the folders a drag opened that close when it ends

- [ ] **Step 1: Write the failing tests** in `file_nav.rs`:

```rust
fn order() -> Vec<String> { ["a", "b", "c"].map(String::from).to_vec() }
fn one(p: &str) -> Sel { Sel { selection: vec![p.into()], anchor: Some(p.into()), cursor: Some(p.into()) } }

#[test] fn down_with_nothing_selected_picks_the_first_row() { assert_eq!(step(&order(), &Sel::default(), true, false), one("a")); }
#[test] fn up_with_nothing_selected_picks_the_last_row() { assert_eq!(step(&order(), &Sel::default(), false, false), one("c")); }
#[test] fn down_moves_and_stops_at_the_end() {
    assert_eq!(step(&order(), &one("b"), true, false), one("c"));
    assert_eq!(step(&order(), &one("c"), true, false), one("c"));
}
#[test] fn shift_down_grows_and_shift_up_shrinks_from_the_anchor() {
    let grown = step(&order(), &one("a"), true, true);
    assert_eq!(grown, Sel { selection: vec!["a".into(), "b".into()], anchor: Some("a".into()), cursor: Some("b".into()) });
    assert_eq!(step(&order(), &grown, false, true).selection, vec!["a".to_string()]);
}
#[test] fn a_cursor_that_left_the_list_counts_as_nothing() { assert_eq!(step(&order(), &one("gone"), true, false), one("a")); }

#[test] fn keys_map_as_in_finder() {
    let none = Mods { shift: false, option: false, command: false, control: false };
    assert_eq!(key_for(126, "", none), Some(Key::Up));
    assert_eq!(key_for(125, "", Mods { shift: true, ..none }), Some(Key::ExtendDown));
    assert_eq!(key_for(124, "", none), Some(Key::Right));
    assert_eq!(key_for(124, "", Mods { option: true, ..none }), Some(Key::OpenAll));
    assert_eq!(key_for(123, "", none), Some(Key::Left));
    assert_eq!(key_for(36, "\r", none), Some(Key::Rename));
    assert_eq!(key_for(76, "\u{3}", none), Some(Key::Rename));
    assert_eq!(key_for(125, "", Mods { command: true, ..none }), Some(Key::Open));
    assert_eq!(key_for(126, "", Mods { command: true, ..none }), Some(Key::Parent));
    assert_eq!(key_for(49, " ", none), Some(Key::QuickLook));
    assert_eq!(key_for(47, ">", Mods { command: true, shift: true, ..none }), Some(Key::ToggleHidden));
    assert_eq!(key_for(0, "a", none), Some(Key::Type('a')));
    assert_eq!(key_for(0, "a", Mods { command: true, ..none }), None);
    assert_eq!(key_for(53, "\u{1b}", none), None);
}
```

Also add, using `FileRow`s built with a small `row(path, kind)` test helper:
- `right_opens_selected_closed_folders_only`: closed `src` plus open `docs` plus file `a.txt` gives `["src"]`.
- `left_closes_open_folders_else_selects_the_parent`: an open `src` gives `Close(["src"])`. A closed `src/lib` with cursor `src/lib` gives `Select("src")`. A top-level `a.txt` gives `Nothing`.
- `parent_of_nested_and_top`: `parent("src/lib/a.rs") == Some("src/lib")` and `parent("a") == None`.
- `folders_inside_walks_every_level_and_skips_hidden`: a fake `read_dir` gives `"src"→["a/","c/","x.rs",".git/"]`, `"src/a"→["b/"]`, everything else empty. Result: `["src","src/a","src/a/b","src/c"]`. With `show_hidden: true`, `"src/.git"` is also included.
- `typing_joins_letters_until_a_pause`: `typed("", None, t, 'r') == "r"`, `typed("r", Some(t - 300ms), t, 'e') == "re"`, `typed("re", Some(t - 1200ms), t, 'm') == "m"`.
- `type_select_takes_the_first_row_starting_with_the_letters_ignoring_case`: rows `Cargo.toml, README.md, readme-old.md`. `"rE"` gives `Some("README.md")` and `"zz"` gives `None`.
- `box_pick_replaces_or_toggles`: `box_pick(&["a"], &["b","c"], false) == ["b","c"]`, `box_pick(&["a"], &["b","c"], true) == ["a","b","c"]`, `box_pick(&["a","b"], &["b","c"], true) == ["a","c"]`.
- `spring_close_keeps_the_drop_folder_and_its_parents`: `spring_close(&["x","x/y","z"], Some("x/y")) == ["z"]`, and with `None` it returns all three.

- [ ] **Step 2: Run** `cd lookout && cargo nextest run file_nav`. Expected: fails to compile (module missing).

- [ ] **Step 3: Implement** `file_nav.rs` to the signatures above.
  - `step` with `extend` keeps the anchor (or the old cursor when there is no anchor) and sets the selection with `tree::pick(.., Pick::Range)`.
  - `key_for` uses key codes for arrows (123–126), Return (36), keypad Enter (76), Space (49) and `.` (47, layout-independent). `Type` is any single printable char with no command or control.

- [ ] **Step 4: Run** `cargo nextest run file_nav && cargo clippy --all-targets`. Expected: all pass, no warnings.

- [ ] **Step 5: Commit** `git commit -m "Files: key and selection rules" -- lookout/src/file_nav.rs lookout/src/lib.rs lookout/src/tree.rs`

---

### Task 2: Keys in the Files list

**Files:**
- Create: `lookout/src/app/files_table.rs` (`FilesTable`, subclass of `NSTableView`)
- Modify: `lookout/src/app/mod.rs` (`mod files_table;`)
- Modify: `lookout/src/app/file_list.rs`. `table()` builds a `FilesTable` when `!flat`. Add `FileList::take_key() -> Option<Key>`, `FileList::reveal(&self, path: &str)` (scrolls the row into view) and a `pending_key: Cell<Option<Key>>` ivar. `FileCell` gets an `accessibilityValue` that returns `"selected"` when selected and nothing otherwise.
- Create: `lookout/src/app/file_actions.rs` (`impl ProjectWindow` file-action methods; `mod file_actions;` in `app/mod.rs`)
- Modify: `lookout/src/app/project_window.rs`. Add the `filesKey:` and `selectAll:` selectors as one-line forwards into `file_actions.rs`. Add a `typed: RefCell<(String, Option<Instant>)>` ivar. Make `selectAll:` enabled in `validateMenuItem:` only while the Files tab's list has focus.
- Modify: `lookout/test-ax.js` (new `selected` command), `lookout/test-on-mac.sh` (new part), `lookout/README.md`

**Interfaces:**
- Consumes: everything from Task 1.
- Produces:
  - `FilesTable` `keyDown:`. It maps the event with `file_nav::key_for(event.keyCode(), &event.characters(), mods)`. On `Some(key)` it stores the key on its `FileList` (the table's delegate, downcast) and sends `filesKey:` to `self.target()` with the list as the object. On `None` it calls `super`. `allowsTypeSelect` is false.
  - `ProjectWindow::files_key(&self, key: Key)` in `file_actions.rs`:
    - Up/Down/Extend use `file_nav::step` on `selection`/`anchor`/`selected_path` (the cursor).
    - Right opens `file_nav::right(..)` in `expanded`.
    - Left applies `file_nav::left(..)`.
    - OpenAll adds `folders_inside(..)` for each selected folder, using `list_dir` with the project root.
    - Rename sets `to_rename` when exactly one row is selected.
    - Open calls `open_file(path, View::File, None)` for each selected file and opens each selected folder.
    - Parent selects `file_nav::parent(cursor)`.
    - Type uses `typed` and `type_select`.
    - QuickLook and ToggleHidden do nothing until Tasks 3 and 4.
    - After any key, it calls `show_selected_view()`, then `list.reveal(cursor)`.
  - `ProjectWindow::select_all(&self)`: selection is every row, anchor the first row, cursor the last row.
  - test-ax.js `selected`: prints the path of each element whose id starts with `files.file.` or `files.folder.` and whose value is `selected`, without the prefix, top to bottom. test-on-mac.sh gets `lk_selected() { ax selected "$1"; }`.

- [ ] **Step 1: Build the Mac test part first.** Add `echo "== Files drag and keys"` in a new block placed after M3 and before M4.
  - Gate it with `case "$ONLY" in m3 | m4 | m5 | m6 | m6-budget | memory | host) ;; *)`.
  - Add `files` to the skip lists of M3 (`m4 | m5 | m6 | m6-budget | memory | host | files`) and M4 (`m3 | m5 | m6 | m6-budget | host | files`).
  - The first check makes `$FIX/files-test/` with `a.txt`, `b.txt`, `README.md`, `box/inner.txt`, and `many/f01.txt`…`many/f60.txt`. The last check of the part (added once, kept last in later tasks) deletes `files-test` and waits for its row to go.
  - Checks for this task. Each one clicks the `files-test` folder row with `click_at` to give the list focus, then presses keys with `lk -e "key code …"`, then reads `lk_selected "$FW"` or `lk_find`:
    - ↓ with nothing selected selects the first row.
    - ↑ selects the last row.
    - ⇧↓ twice from `a.txt` gives `a.txt b.txt box`... (as listed by `lk_selected`).
    - → on `files-test` shows `files.file.files-test/a.txt`.
    - ← on it hides it again.
    - ← on `files-test/a.txt` selects `files-test`.
    - ⌥→ on `files-test` shows `files-test/box/inner.txt`.
    - Return opens `files.rename`, and Escape closes it.
    - ⌘↓ on `a.txt` opens window `a.txt — fixture`.
    - ⌘↑ selects `files-test`.
    - Typing `re` selects `files-test/README.md`.
    - ⌘A selects every row (the count of `lk_selected` equals the count of `files.` rows).
    - The big-folder check (Review Focus 5): make `files-test/big/` with 500 folders × 10 files. ⌥→ on `big` shows `files.file.files-test/big/d499/f9.txt` within 5 s, `mem_mb` stays under 70, then close `big` with ←.
- [ ] **Step 2: Build** with `VM_HOST=host.docker.internal VM_PORT=2222 lookout/vm-build.sh`. Expected: the build passes. The checks are not run yet (run at checkpoint A, after Task 4).
- [ ] **Step 3: Implement** `FilesTable`, the `FileList` additions, `files_key`, `select_all`, the cell's accessibility value and test-ax.js `selected`.
- [ ] **Step 4: Run** `cargo nextest run && cargo clippy --all-targets`, then `vm-build.sh` as above. Expected: all pass, clean Mac clippy.
- [ ] **Step 5: Update** the README's Files view paragraph with the keys (the spec's key table, in prose) and the `selected` accessibility value. In Build and test, add `lookout/test-on-mac.sh files` runs only the Files drag and keys part.
- [ ] **Step 6: Commit** the files above: `git commit -m "Files: arrow keys, open and close, rename, open, parent, type-select, select all" -- <paths>`

---

### Task 3: Show hidden items (⌘⇧.)

**Files:**
- Modify: `lookout/src/tree.rs` (`tree_rows` gets `show_hidden: bool`; `Dir::insert` gets `hidden: bool`)
- Modify: `lookout/src/app/project_window.rs` (`show_files` passes the setting)
- Modify: `lookout/src/app/mod.rs` (`pub fn hidden_changed()` re-shows every project window)
- Modify: `lookout/src/app/file_actions.rs` (`Key::ToggleHidden`)
- Modify: `lookout/test-on-mac.sh`, `lookout/README.md`

**Interfaces:**
- Produces: `pub fn tree_rows(repo: &Repo, expanded: &HashSet<String>, read_dir: &dyn Fn(&str) -> Vec<String>, new_folders: &[String], show_hidden: bool) -> Vec<FileRow>`. When `show_hidden` is true, the `HIDDEN` names are kept. Also, for the top folder and every open folder that git lists, the entries from `read_dir` whose names are in `HIDDEN` are added as ignored (a folder when they end in `/`, else a file). The setting is the `NSUserDefaults` bool `"show hidden items"`.

- [ ] **Step 1: Write the failing tests** in `tree.rs`:
  - `hidden_names_stay_out_by_default`: a repo with files `a.txt` and `.DS_Store`, and a `read_dir("")` that returns `[".git/", "a.txt"]`. Rows are `["a.txt"]`.
  - `show_hidden_adds_git_as_an_ignored_folder_and_keeps_ds_store`: the same input with `show_hidden: true`. Rows are `[".git" (Folder, ignored: true), ".DS_Store", "a.txt"]`.
  - `show_hidden_adds_a_git_file`: `read_dir("")` returns `[".git"]` (a submodule). The row `.git` is a `Kind::File` with `ignored: true`.
- [ ] **Step 2: Run** `cargo nextest run tree`. Expected: fails to compile (wrong number of arguments).
- [ ] **Step 3: Implement** it, and update every existing `tree_rows` call and test to pass `false`.
- [ ] **Step 4: Add Mac checks.** ⌘⇧. shows `.git` (as `files.file..git` or `files.folder..git`). After ⌘⇧. again it is gone. The setting survives a second project window: open `$FIXB` and its tree shows `.git` while on. Then turn it off.
- [ ] **Step 5: Run** `cargo nextest run && cargo clippy --all-targets` and `vm-build.sh`. Expected: pass.
- [ ] **Step 6: Update the README** (hidden names paragraph: ⌘⇧. shows them, one setting kept across launches) and **commit** `"Files: ⌘⇧. shows hidden items"`.

---

### Task 4: Quick Look (Space)

**Files:**
- Modify: `lookout/Cargo.toml` (`objc2-quick-look-ui = "0.3"` under the macOS target dependencies)
- Modify: `lookout/src/app/files_table.rs`. Add the Quick Look panel control: `acceptsPreviewPanelControl:` returns true, `beginPreviewPanelControl:` sets the panel's data source and delegate to the table's `FileList`, and `endPreviewPanelControl:` clears them.
- Modify: `lookout/src/app/file_list.rs`. Add `numberOfPreviewItemsInPreviewPanel:`, `previewPanel:previewItemAtIndex:` (an `NSURL` of each selected path) and `previewPanel:handleEvent:` (a keyDown is sent to the table's `keyDown:` and returns true; other events return false).
- Modify: `lookout/src/app/file_actions.rs`. `Key::QuickLook` closes the shared panel when it is visible, else opens it with `makeKeyAndOrderFront`. After any selection change while the panel is visible, call `reloadData` on it.
- Modify: `lookout/test-on-mac.sh`, `lookout/README.md`

- [ ] **Step 1: Add Mac checks.**
  - Space on `files-test/a.txt` opens a Lookout window titled `a.txt` (`lk_windows`).
  - ↓ while it is open makes the panel's title `b.txt`, and `lk_selected` is `files-test/b.txt`.
  - Space again closes it.
- [ ] **Step 2: Implement it** and run `cargo nextest run && cargo clippy --all-targets` and `vm-build.sh`. Expected: pass.
- [ ] **Step 3: Checkpoint A.** Ask the user to start `lookout/test-on-mac.sh files`, then watch `lookout/build/status`. On FAIL, fix it and write `lookout/build/retry`. Finish when the run reports all passed.
- [ ] **Step 4: Update the README** (Space) and **commit** `"Files: Space shows Quick Look"`.

---

### Task 5: File action rules and undo steps (`file_ops.rs`)

**Files:**
- Create: `lookout/src/file_ops.rs` (tests inside; they use `tempfile` and a `TestDisk` in the test module: `std::fs::rename`, a recursive copy, and a trash that renames into `<tmp>/.trash/<n>`)
- Modify: `lookout/src/lib.rs` (`pub mod file_ops;`)

**Interfaces:**
- Consumes: `tree::{FileRow, Kind}`.
- Produces:
  - `pub trait Disk { fn move_item(&self, from: &Path, to: &Path) -> Result<(), String>; fn copy_item(&self, from: &Path, to: &Path) -> Result<(), String>; fn trash(&self, path: &Path) -> Result<PathBuf, String>; }`
  - `pub enum Done { Moved { from: PathBuf, to: PathBuf }, Made { path: PathBuf }, Unmade { path: PathBuf, trash: PathBuf } }` (derive `Clone, Debug, PartialEq, Eq`)
  - `pub struct Step { pub name: String, pub done: Vec<Done> }` (same derives)
  - `pub fn reverse(step: &Step, disk: &dyn Disk) -> Result<Step, String>`. It first checks every entry: for `Moved`, `to` exists and `from` does not. For `Made`, `path` exists. For `Unmade`, `trash` exists and `path` does not. Then it undoes the entries last to first: `Moved` → `Moved{from: to, to: from}`, `Made` → trash it → `Unmade`, `Unmade` → move back → `Made`. The result has the same name. A failed check returns `Err("“<name>” changed since.")` and changes nothing.
  - `pub enum Verb { Move, Copy, Duplicate, Rename, NewFile, NewFolder }`
  - `pub fn action_name(verb: Verb, names: &[String]) -> String`
  - `pub fn copy_name(name: &str, is_folder: bool, taken: impl Fn(&str) -> bool) -> String`
  - `pub fn keep_both_name(name: &str, is_folder: bool, taken: impl Fn(&str) -> bool) -> String`. The extension is the part after the last `.`, for files only, and not when the `.` is the first character.
  - `pub fn drop_dir(rows: &[FileRow], row: Option<usize>) -> String`: a folder row gives its path, a file row its `folder`, and `None` or past the end gives `""`.
  - `pub fn drop_copies(same_disk: bool, option: bool) -> bool` (`option || !same_disk`)
  - `pub fn can_drop(items: &[PathBuf], into: &Path, copy: bool) -> bool`
  - `pub fn same_disk(a: &Path, b: &Path) -> bool` (`std::os::unix::fs::MetadataExt::dev`; false when either can't be read)
  - `pub enum Clash { KeepBoth, Stop, Replace }`
  - `pub enum Next { Clash { name: String, copy: bool, many: bool }, Done { step: Option<Step>, placed: Vec<PathBuf>, errors: Vec<(String, String)> } }`
  - `pub struct Transfer`, with:
    - `pub fn new(items: Vec<(PathBuf, PathBuf)>, copy: bool, verb: Verb) -> Self`. Each item is a source and the folder it goes into.
    - `pub fn run(&mut self, disk: &dyn Disk) -> Next`. It goes on from where it stopped.
    - `pub fn answer(&mut self, clash: Clash, all: bool)`.
  - Rules inside `run`:
    - A copy into the folder the item is already in uses `copy_name`.
    - A move into that folder is skipped.
    - A folder into itself or a folder inside it is an error `(name, "A folder can't go inside itself.")`.
    - A name clash asks. `many` is true when more than one of the items left would clash.
    - KeepBoth uses `keep_both_name`.
    - Replace trashes the old item first (`Moved{from: old, to: trash}`).
    - Stop ends the run, and the items already done stay done.
    - A copy records `Made{path: new}`. A move records `Moved{from, to: new}`.
    - `step` is `None` when nothing was done.

- [ ] **Step 1: Write the failing tests**:

```rust
#[test] fn copy_names_follow_finder() {
    let none = |_: &str| false;
    assert_eq!(copy_name("a.txt", false, none), "a copy.txt");
    assert_eq!(copy_name("a.txt", false, |n| n == "a copy.txt"), "a copy 2.txt");
    assert_eq!(copy_name("src", true, none), "src copy");
    assert_eq!(copy_name("v1.2", true, none), "v1.2 copy");
    assert_eq!(copy_name(".env", false, none), ".env copy");
    assert_eq!(copy_name("a b.tar.gz", false, none), "a b.tar copy.gz");
}
#[test] fn keep_both_names_count_from_two() {
    assert_eq!(keep_both_name("a.txt", false, |_| false), "a 2.txt");
    assert_eq!(keep_both_name("a.txt", false, |n| n == "a 2.txt"), "a 3.txt");
    assert_eq!(keep_both_name("ünï.txt", false, |_| false), "ünï 2.txt");
    assert_eq!(keep_both_name("src", true, |_| false), "src 2");
}
#[test] fn action_names_read_like_finder() {
    assert_eq!(action_name(Verb::Move, &["a.txt".into()]), "Move of “a.txt”");
    assert_eq!(action_name(Verb::Copy, &["a".into(), "b".into(), "c".into()]), "Copy of 3 Items");
    assert_eq!(action_name(Verb::Duplicate, &["a.txt".into()]), "Duplicate of “a.txt”");
    assert_eq!(action_name(Verb::Rename, &["a.txt".into()]), "Rename");
    assert_eq!(action_name(Verb::NewFile, &["untitled".into()]), "New File");
    assert_eq!(action_name(Verb::NewFolder, &["untitled folder".into()]), "New Folder");
}
#[test] fn drop_copies_only_with_option_or_from_another_disk() {
    assert!(!drop_copies(true, false)); assert!(drop_copies(true, true)); assert!(drop_copies(false, false));
}
```

  Also add these tests, using real files in a `tempfile::tempdir()`:
  - `drop_dir_is_the_folder_row_the_file_rows_folder_or_the_top`
  - `can_drop_refuses_a_folder_into_itself_or_below`: `src` into `src` or `src/lib` is false, even with `copy`.
  - `can_drop_refuses_a_move_into_the_same_folder_but_allows_a_copy`: `a.txt` into its own folder: move is false, copy is true. A mix of `a.txt` (already there) and `x/b.txt` (not there) as a move is true.
  - `same_disk_is_true_inside_one_folder`
  - `transfer_moves_and_records_the_move`: `a.txt` into `box` gives `Done` with `placed == [box/a.txt]` and step `Move of “a.txt”` with `[Moved{a.txt → box/a.txt}]`. On disk `a.txt` is gone.
  - `transfer_copy_into_its_own_folder_makes_a_copy`: gives `a copy.txt` and `[Made{a copy.txt}]`.
  - `transfer_asks_on_a_clash_then_keeps_both`: `run` gives `Clash{name: "a.txt", copy: false, many: false}`. After `answer(KeepBoth, false)`, `run` places `box/a 2.txt`.
  - `transfer_replace_trashes_the_old_item_first`: the step is `[Moved{box/a.txt → trash}, Moved{a.txt → box/a.txt}]`.
  - `transfer_stop_keeps_what_was_done`: three items where the second clashes. After Stop, the first is moved and the third is not.
  - `transfer_apply_to_all_answers_the_rest`: two clashes, `many: true`. `answer(KeepBoth, true)` gives no second `Clash`.
  - `transfer_refuses_folder_into_itself` (Review Focus 3): `errors == [("src", "A folder can't go inside itself.")]` and `step == None`.
  - `reverse_undoes_moves_copies_and_trash_then_redoes_them`: reversing twice brings the disk back to the state after the action.
  - `reverse_checks_everything_before_acting` (Review Focus 2): a step with two `Moved` entries, where the second's `to` was deleted. It gives `Err("“b.txt” changed since.")` and the first file is still at its new place.
- [ ] **Step 2: Run** `cargo nextest run file_ops`. Expected: fails to compile.
- [ ] **Step 3: Implement** `file_ops.rs`.
- [ ] **Step 4: Run** `cargo nextest run && cargo clippy --all-targets`. Expected: pass.
- [ ] **Step 5: Commit** `"Files: move, copy, name and undo rules"`.

---

### Task 6: Undo and redo for rename, Move to Trash, New File and New Folder

**Files:**
- Create: `lookout/src/app/disk.rs`. `pub struct MacDisk;` implements `file_ops::Disk` with `NSFileManager` `moveItemAtURL_toURL_error`, `copyItemAtURL_toURL_error` and `trashItemAtURL_resultingItemURL_error` (it returns the resulting URL's path). Add `mod disk;` in `app/mod.rs`.
- Modify: `lookout/src/app/file_actions.rs`:
  - `UndoStep`, a `define_class!` subclass of `NSObject` named `LookoutUndoStep` with ivar `RefCell<Option<file_ops::Step>>`.
  - `fn record(&self, step: Step)`: `registerUndoWithTarget_selector_object(self, sel!(undoFileStep:), Some(&UndoStep))`, then `setActionName(&step.name)`.
  - `fn undo_file_step(&self, obj: &UndoStep)`: `reverse(step, &MacDisk)`. On Ok, `record(inverse)` (the undo manager files it as redo while it undoes) and `applied(&inverse)`. On Err, a toast "Couldn't undo <name>" (or "redo", from `isRedoing`) with the error as detail, and nothing is recorded.
  - `fn paths_moved(&self, old: &str, new: &str)`: the path fix-ups now inside `rename_item`, moved here unchanged.
  - `fn open_to(&self, dir: &str)`: the open-folders loop now inside `new_item`, moved here.
  - `fn applied(&self, step: &Step)`: `paths_moved` for each `Moved` with both ends inside the project, then `show_selected_view()` and `read_git()`.
- Modify: `lookout/src/app/project_window.rs`:
  - New ivar `undo: Retained<NSUndoManager>`.
  - `windowWillReturnUndoManager:` returns it.
  - `windowWillClose:` calls `removeAllActionsWithTarget(self)`.
  - New selector `undoFileStep:` forwards to `undo_file_step`.
  - `rename_item` records `Moved` (`Verb::Rename`). `new_item` records `Made` (`NewFile`/`NewFolder`).
  - `trash_items` records `Moved{from, to: resulting}` (`Verb::Move`, one step for the whole batch) and uses `MacDisk::trash`.
  - `rename_item` and `new_item` call `paths_moved`/`open_to`.
- Modify: `lookout/src/app/mod.rs`. The Edit menu becomes Undo (`undo:`, "z"), Redo (`redo:`, "⇧z"), separator, Cut, Copy, Paste, Select All.
- Modify: `lookout/test-on-mac.sh`, `lookout/README.md`

- [ ] **Step 1: Add Mac checks.** For each check, read the menu title with `lk_menu_items Edit`:
  - Rename `files-test/a.txt` to `a2.txt`. The Edit menu shows `Undo Rename`. ⌘Z brings back `a.txt` on disk. ⌘⇧Z gives `a2.txt` again. ⌘Z once more.
  - ⌘⌫ on `b.txt`, then the menu shows `Undo Move of “b.txt”`. ⌘Z puts `b.txt` back.
  - New File, then Escape, then the menu shows `Undo New File`. ⌘Z removes `untitled`.
  - Undo after an outside change (Review Focus 2, in the app): rename `a.txt` to `a3.txt`, then `rm $FIX/files-test/a3.txt`, then ⌘Z. A toast `Couldn't undo Rename` shows, and the menu no longer shows `Undo Rename`.
  - While the name field is open, typing `xy` then ⌘Z leaves the field open with `x`, read through `lk_value "$FW" AXTextField files.rename`.
- [ ] **Step 2: Implement it**, and run `cargo nextest run && cargo clippy --all-targets` and `vm-build.sh`. Expected: pass.
- [ ] **Step 3: Update the README** (undo and redo, the Edit menu) and **commit** `"Files: undo and redo for rename, trash and new items"`.

---

### Task 7: Copy, paste, Move Item Here and Duplicate, with the name-clash sheet

**Files:**
- Modify: `lookout/src/app/mod.rs`. In the menu builder, a key that starts with `⌥` means ⌘⌥ and makes the item the alternate of the item before it (one-line comment: an ⌥ item shows in place of the one before it while ⌥ is held). The Edit menu gets Move Item Here (`moveItemHere:`, "⌥v") right after Paste. The File menu becomes Open Project…, Projects…, separator, Duplicate (`duplicate:`, "d"), Move to Trash.
- Modify: `lookout/src/app/file_actions.rs`:
  - `fn copy_files(&self)`: writes `NSURL` file URLs of `tree::outermost(selection)` to the general pasteboard with `clearContents` and `writeObjects`.
  - `fn paste_files(&self, copy: bool)`: reads `NSURL`s with `readObjectsForClasses_options` (`NSPasteboardURLReadingFileURLsOnlyKey`). The target folder is `tree::new_item_dir(selected_path, is_folder)`.
  - `fn duplicate_files(&self)`: each item goes into its own folder as a copy.
  - `fn start_transfer(&self, t: Transfer)` and `fn go_on(&self)`. These run `Transfer::run(&MacDisk)`:
    - On `Next::Clash`, show the sheet with `NSAlert`:
      - Buttons in add order: Replace, Stop, Keep Both. Return codes 1000/1001/1002.
      - `setShowsSuppressionButton(many)`, with the suppression button titled "Apply to all".
      - Show it with `beginSheetModalForWindow_completionHandler`. Its block calls `answer` and `go_on`.
    - On `Next::Done`: record the step, `applied`, select the placed items that are inside the project, `open_to` their folder, and toast each error.
  - The running transfer lives in a new ivar `transfer: RefCell<Option<Transfer>>`.
- Modify: `lookout/src/app/project_window.rs`. Add the selectors `copy:`, `paste:`, `moveItemHere:` and `duplicate:` as one-line forwards. In `validateMenuItem:`:
  - `copy:` and `duplicate:` are enabled only while the Files tab's list has focus and something is selected.
  - `paste:` and `moveItemHere:` are enabled only while it has focus and the pasteboard has file URLs.
  - A disabled item lets the key reach whatever else has focus, as `trashSelected:` does now.
- Modify: `lookout/test-on-mac.sh`. Add `finder_open DIR` (a Finder window at `DIR` in list view, placed right of the fixture window), `finder_close`, `finder_select NAME`, and `pasteboard_files` (JXA, prints each file URL's path). Also `lookout/README.md`.

- [ ] **Step 1: Add Mac checks** (Finder dir `$HERE/build/files-finder`, made and removed by the part):
  - ⌘C on `files-test/a.txt` gives `pasteboard_files` = `$FIX/files-test/a.txt`.
  - ⌘V in Finder makes `files-finder/a.txt`.
  - In Finder, select `from-finder.txt`, ⌘C, then ⌘V in Lookout on `box` makes `files-test/box/from-finder.txt`, and the Finder file stays.
  - ⌥⌘V of a Finder file moves it: the file leaves `files-finder`.
  - The Edit menu shows Move Item Here only with ⌥ held (read `lk_menu_items Edit` with and without ⌥ held through `key down option`).
  - ⌘D on `a.txt` makes `a copy.txt`, and the menu shows `Undo Duplicate of “a.txt”`. ⌘Z removes it.
  - ⌘V of `a.txt` into `box` while `box/a.txt` exists shows the sheet. Its text is read through System Events, and its buttons Keep Both, Stop and Replace are found by name. Keep Both makes `box/a 2.txt`. The same again with Replace leaves one `box/a.txt` with the new content. ⌘Z brings the old content back.
  - Two clashing files show an `Apply to all` checkbox. Checking it and pressing Stop ends with no change.
  - ⌘C on `files-test`, select `files-test/box`, ⌘V: a toast `Couldn't copy files-test` (Review Focus 3, in the app).
- [ ] **Step 2: Implement it**, and run `cargo nextest run && cargo clippy --all-targets` and `vm-build.sh`. Expected: pass.
- [ ] **Step 3: Update the README** (copy, paste, Move Item Here, Duplicate, the sheet) and **commit** `"Files: copy, paste, move here and duplicate, with the name-clash sheet"`.

---

### Task 8: Dragging out

**Files:**
- Modify: `lookout/src/app/file_list.rs`:
  - `FileList::set` also mirrors the selection into the table's own (invisible) selection with `selectRowIndexes_byExtendingSelection`, so the table drags the right rows.
  - New ivars `dragging: RefCell<Option<Vec<String>>>` and `drag_ended_in_trash: Cell<bool>`.
  - While `dragging` is `Some`, `set` stores incoming rows in `waiting` as it does during a rename. When the drag ends, they are applied.
  - Data source methods (all return nothing when `flat`):
    - `tableView:pasteboardWriterForRow:` returns the row's `NSURL`.
    - `tableView:draggingSession:willBeginAtPoint:forRowIndexes:` stores the paths and sends `filesDragBegan:`.
    - `tableView:draggingSession:endedAtPoint:operation:`. When the operation has `NSDragOperation::Delete`, it sends `filesDraggedToTrash:`. Then it clears `dragging`, applies `waiting`, and sends `filesDragEnded:`.
  - In `table()` for the tree: `setDraggingSourceOperationMask_forLocal(Copy | Move | Generic | Delete, false)` and `(Copy | Move, true)`, plus `setAllowsMultipleSelection(true)`.
- Modify: `lookout/src/app/file_actions.rs`:
  - `fn drag_began(&self, paths: Vec<String>)`: if the dragged rows are not the selection, they become it.
  - `fn dragged_to_trash(&self)`: `trash_items(&outermost(dragged))`.
  - `fn drag_ended(&self)`: `read_git()`, since Finder may have moved the files.
- Modify: `lookout/src/app/project_window.rs` (forwards for `filesDragBegan:`, `filesDraggedToTrash:` and `filesDragEnded:`), `lookout/src/app/file_list.rs` (`FileList::take_dragged() -> Vec<String>`)
- Modify: `lookout/test-on-mac.sh`. Add `drag_to X1 Y1 X2 Y2 [option] [hold_seconds] [space]`. It uses JXA `CGEventPost`: mouse down (type 1), drag events (type 6) in 10 steps, an optional hold, an optional Space key, then mouse up (2). With `option` it sets flag `0x80000` on every event. Also `lookout/README.md`.

- [ ] **Step 1: Add Mac checks:**
  - Dragging the unselected `files-test/README.md` to the Finder window copies it into `files-finder`, and `lk_selected` becomes `files-test/README.md`.
  - Selecting `a.txt` and `b.txt` and dragging them onto the Dock's Trash (its position through System Events, as `dock_rect` does) moves both to the Trash, with the toast `Moved 2 items to the Trash`. ⌘Z puts them back.
- [ ] **Step 2: Implement it**, and run `cargo nextest run && cargo clippy --all-targets` and `vm-build.sh`. Expected: pass.
- [ ] **Step 3: Checkpoint B.** Ask the user to start `lookout/test-on-mac.sh files`. Fix and retry until it passes.
- [ ] **Step 4: Update the README** (dragging out) and **commit** `"Files: drag items out to Finder, other apps and the Trash"`.

---

### Task 9: Dropping in

**Files:**
- Modify: `lookout/src/app/file_list.rs`:
  - `table()` for the tree: `registerForDraggedTypes` with `NSPasteboardTypeFileURL` plus `NSFilePromiseReceiver::readableDraggedTypes()`, and `setDraggingDestinationFeedbackStyle(Regular)`.
  - `tableView:validateDrop:proposedRow:proposedDropOperation:`:
    - The row the pointer is over is the proposed row, for both On and Above.
    - The target folder is `file_ops::drop_dir(rows, row)`.
    - Retarget with `setDropRow_dropOperation(index of that folder, On)`, or `(-1, On)` for the top folder.
    - The items come from the dragging pasteboard's file URLs. Promises count as allowed copies from another disk.
    - Copy when `drop_copies(same_disk(first item, project), ⌥ held)`, where ⌥ comes from `NSEvent::modifierFlags_class()`.
    - Return `Copy`, `Move` or none from `can_drop`.
  - `tableView:acceptDrop:row:dropOperation:`:
    - With file URLs, it stores `PendingDrop { items: Vec<PathBuf>, into: String, copy: bool }` and sends `filesDropped:`.
    - With promises, it receives them with `receivePromisedFilesAtDestination_options_operationQueue_reader` into a new folder `std::env::temp_dir()/lookout-drop-<pid>-<n>`, on the main queue. When the last reader returns, it stores a `PendingDrop` of those files with `copy: false` and sends `filesDropped:`. That folder is removed once the transfer is done.
  - Add `FileList::take_drop() -> Option<PendingDrop>`.
- Modify: `lookout/src/app/file_actions.rs`. `fn dropped(&self, drop: PendingDrop)` calls `end_rename`, then `start_transfer(Transfer::new(.., drop.copy, Verb::Copy or Verb::Move))`.
- Modify: `lookout/src/app/project_window.rs` (forward `filesDropped:`), `lookout/test-on-mac.sh`, `lookout/README.md`

- [ ] **Step 1: Add Mac checks:**
  - Dragging `files-test/a.txt` onto `box` moves it to `files-test/box/a.txt`, `lk_selected` is `files-test/box/a.txt`, and `box` is open.
  - The same drag with ⌥ copies it.
  - Dragging `files-test/box/a.txt` onto the `files-test/b.txt` row moves it into `files-test`.
  - Dragging onto the empty part below the rows moves it to the top folder.
  - Dragging `box` onto `box/inner.txt`'s row changes nothing on disk.
  - Dragging `from-finder.txt` from the Finder window onto `box` moves it, and it leaves `files-finder`.
  - The same drag with ⌥ copies it.
  - A clash on drop shows the sheet (Stop leaves both files as they were).
  - Review Focus 1: start a drag of `a.txt`, hold over `box` while `echo x >>"$FIX/files-test/b.txt"` makes git read, wait for the Changes badge to change, then release. The result is `files-test/box/a.txt`.
  - ⌘Z after a drop move puts the file back.
- [ ] **Step 2: Implement it**, and run `cargo nextest run && cargo clippy --all-targets` and `vm-build.sh`. Expected: pass.
- [ ] **Step 3: Update the README** (dropping in, the copy/move rules, promised files) and **commit** `"Files: drop items in from the list, Finder and other apps"`.

---

### Task 10: Opening folders while dragging, and scrolling

**Files:**
- Modify: `lookout/src/app/files_table.rs`. `FilesTable` conforms to `NSSpringLoadingDestination`:
  - `springLoadingEntered:` returns `Enabled`.
  - `springLoadingUpdated:` returns `Disabled` once when the closed folder under the pointer changes, then `Enabled`, so the system's delay starts again for each folder.
  - `springLoadingActivated:draggingInfo:` with `true` sends `filesSpring:` with the folder under the pointer.
  - The system supplies the user's delay, the on/off setting and Space. If a per-row spring cannot be made to work this way, stop and ask the user (do not swap in a timer).
- Modify: `lookout/src/app/file_actions.rs`:
  - `fn spring_open(&self, folder: String)` adds it to `expanded`, records it in a new ivar `sprung: RefCell<Vec<String>>`, and calls `show_selected_view()`.
  - `drag_ended` and `dropped` close `file_nav::spring_close(&sprung, drop_dir)`, then clear `sprung`.
- Modify: `lookout/src/app/project_window.rs` (forward `filesSpring:`), `lookout/test-on-mac.sh`, `lookout/README.md`
- Scrolling: `NSTableView` scrolls by itself during a drop. Check it, and add nothing unless the check fails.

- [ ] **Step 1: Add Mac checks.** Read the delay with `defaults read -g com.apple.springing.delay` (0.5 when unset). When `com.apple.springing.enabled` is `0`, record these as SKIP with "spring-loading is off in System Settings".
  - Holding a drag of `a.txt` over the closed `box` for the delay plus 0.5 s shows `files.file.files-test/box/inner.txt`.
  - Releasing elsewhere (back on `files-test`) closes `box` again.
  - Pressing Space while over `box` opens it at once.
  - Dropping into a sprung `box` leaves it open.
  - With `many` open, holding a drag at the list's bottom edge for 2 s makes `files.file.files-test/many/f60.txt` appear.
- [ ] **Step 2: Implement it**, and run `cargo nextest run && cargo clippy --all-targets` and `vm-build.sh`. Expected: pass.
- [ ] **Step 3: Update the README** and **commit** `"Files: folders open while dragging over them"`.

---

### Task 11: The selection box

**Files:**
- Modify: `lookout/src/app/files_table.rs`. `mouseDown:` on the empty part below the rows (`rowAtPoint == -1`) tracks the mouse with `nextEventMatchingMask_untilDate_inMode_dequeue` until mouse up.
  - It draws a box view over the table, like Finder's: a light translucent fill with a thin light border.
  - On each drag it calls `autoscroll:` and finds the rows the box touches with `rowsInRect:`.
  - It stores `(boxed paths, ⌘ held)` on the `FileList` and sends `filesBoxed:`.
  - Mouse up removes the box. Anywhere else, `mouseDown:` calls `super`.
- Modify: `lookout/src/app/file_list.rs` (`FileList::take_boxed() -> Option<(Vec<String>, bool)>`), `lookout/src/app/file_actions.rs`:
  - `fn boxed(&self, paths: Vec<String>, toggle: bool)` sets `selection = file_nav::box_pick(&before, &paths, toggle)`, where `before` is the selection when the box started (a new ivar `box_base: RefCell<Option<Vec<String>>>`, set on the first `filesBoxed:` and cleared on mouse up).
  - A click with no drag gives an empty box, which clears the selection as a click on the empty part does now.
- Modify: `lookout/src/app/project_window.rs` (forward `filesBoxed:`), `lookout/test-on-mac.sh`, `lookout/README.md`

- [ ] **Step 1: Add Mac checks:**
  - With only `files-test` open (so empty space shows below the rows), dragging from the empty part up to the `a.txt` row selects every row from `a.txt` down.
  - The same with ⌘ held (flag `0x100000`) toggles those rows against the selection before.
  - A plain click on the empty part clears the selection (`lk_selected` is empty).
- [ ] **Step 2: Implement it**, and run `cargo nextest run && cargo clippy --all-targets` and `vm-build.sh`. Expected: pass.
- [ ] **Step 3: Checkpoint C.** Ask the user to start `lookout/test-on-mac.sh files`. Fix and retry until it passes. Then ask the user before the one full run (`lookout/test-on-mac.sh`), which checks that M3 and the other parts still pass.
- [ ] **Step 4: Hand checks.** In one message, ask the user for what the script can't judge:
  - The drop highlight (on a folder row, and on the whole list for the top folder).
  - The look of the box.
  - Dropping an image from Safari or a Mail attachment (promised files).
- [ ] **Step 5: Update the README** and **commit** `"Files: the selection box"`.

---

### Task 12: Finish the branch

- [ ] Read the whole README Files view paragraph against the spec once more, and fix any line that no longer matches.
- [ ] Run `cargo nextest run && cargo clippy --all-targets`. Expected: pass.
- [ ] Use superpowers:finishing-a-development-branch: push `files-drag-and-keys`, open a PR into `main` (its base must include `host-tasks`; if `host-tasks` is still not merged, ask the user whether to open that PR first). The body ends with `🤖 Generated with [Claude Code](https://claude.com/claude-code)`. Merge only when the user says so, then delete the branch on GitHub and locally.
