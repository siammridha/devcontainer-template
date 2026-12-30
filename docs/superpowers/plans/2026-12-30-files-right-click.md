# Files Right-Click Menus, Media Open and Markdown Preview Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Right-click menus in five places of the Files tab and Changes list, one-click opening of photo, audio, video and PDF files in their Mac app, and a read-only Markdown preview window.

**Architecture:** Plain Rust modules (`menus.rs`, `markdown.rs`, additions to `git.rs`, `sessions.rs`, `tree.rs`) decide menu contents, Markdown pieces, git arguments and names, with Linux tests. The Mac code in `src/app/` builds `NSMenu`s from `menus::items` each time a menu opens and routes each item to an action on `ProjectWindow`, reusing the file actions the Files tab already has.

**Tech Stack:** Rust, objc2 0.6 / objc2-app-kit 0.3 / objc2-foundation 0.3, new `objc2-uniform-type-identifiers = "0.3"` (Mac only, for `UTType` conformance), tree-sitter-md 0.5 (already a dependency), cargo nextest, AppleScript Mac tests.

**Spec:** `docs/superpowers/specs/2026-12-30-files-right-click-design.md`

## Global Constraints

- Items are exactly the spec's picks; no Make Alias, Get Info, Tags, Quick Actions, Services, Compress, Compare, Open Timeline, Find in Folder or Open to the Side.
- The preview uses no WebKit and no new library; it builds its text in the function that shows it and drops it on return (70 MB `m6-budget` limit).
- A file opens in its Mac app only when `git::is_binary` is true AND its type conforms to `public.image`, `public.audiovisual-content` or `com.adobe.pdf`. Text files (`.ts`, `.svg`) always open in Lookout.
- Discard always asks first: title "Discard changes to “name”?", text "This can't be undone." (plus " The file will be moved to the Trash." when not in HEAD), buttons Discard and Cancel, Cancel default.
- Every menu item is an `NSMenuItem`; the Files list answers `AXShowMenu` with the empty-space menu.
- Icons are SF Symbols only. Comments only for hidden gotchas, one line. Never `sed -i`. Use `cargo nextest run`. No Co-Authored-By trailers.
- `define_class!` methods may not use `?` or early `return None/false`: put logic in a plain `impl` helper.
- Linux check for every task: `cd lookout && cargo nextest run && cargo clippy --all-targets && sh -n test-on-mac.sh`. It does not compile `src/app/`; Mac tasks are checked by the final `VM_HOST=host.docker.internal VM_PORT=2222 lookout/vm-build.sh`.
- Update `lookout/README.md` in the task that changes behaviour.

## Review Focus

- Paths with spaces, quotes or non-ASCII in Open in Terminal → the shell starts in that folder (test `shell_in_quotes_odd_names`, Task 6).
- `.gitignore` with no trailing newline, or a path with `#`, `!`, `*`, `?`, `[` or `\` → the new line is on its own line, starts with `/`, and matches only that path (tests in Task 2). Git commands use `--literal-pathspecs`, so `a[1]` never touches `a1`.
- An empty Markdown file, or one with an unclosed code fence → the preview shows without a panic (tests in Task 3).
- A cut item renamed or deleted in Finder before Paste → a toast names it, the rest still move, the cut ends (Mac test in Task 9).
- A file with both staged and unstaged changes → the menu shows both Stage and Unstage, and Discard restores both (test in Task 2, Mac test in Task 9).

---

### Task 1: Menu contents (pure)

**Files:**
- Create: `lookout/src/menus.rs` (add `pub mod menus;` in `src/lib.rs`)

**Interfaces:**
- Produces:
  - `pub enum Place { File, Folder, Empty, Many, Change }`
  - `pub struct Ctx { pub place: Place, pub text: bool, pub markdown: bool, pub can_paste: bool, pub same_folder: bool, pub hidden_shown: bool, pub change: Option<ChangeCtx> }` (`text`: every item is a text file; `same_folder`: every selected item shares one folder)
  - `pub struct ChangeCtx { pub folder: bool, pub deleted: bool, pub staged: bool, pub unstaged: bool, pub head_text: bool, pub tracked: bool }`
  - `pub enum Item { Open, OpenWith, OpenPreview, ShowInFinder, OpenInTerminal, Rename, Duplicate, MoveToTrash, Cut, Copy, Paste, CopyPath, CopyRelativePath, Share, NewFile, NewFolder, NewFolderWithSelection, ShowHiddenFiles, OpenChanges, OpenFile, OpenFileHead, Stage, Unstage, Discard, AddToGitignore, Separator }` with `pub fn title(self) -> &'static str`
  - `pub struct Entry { pub item: Item, pub enabled: bool }` and `pub fn items(ctx: &Ctx) -> Vec<Entry>`

- [ ] **Step 1: Write the failing tests** in `menus.rs`: `file_menu_order`, `folder_menu_order`, `empty_menu_order`, `many_menu_order`, `change_menu_order`, plus `preview_only_for_markdown`, `paste_greyed_without_pasteboard`, `new_folder_with_selection_needs_one_folder`, `stage_and_unstage_follow_state`, `deleted_change_greys_open_file_and_trash`, `head_greyed_when_not_text_in_head`, `gitignore_greyed_when_tracked`, `nested_repo_row_only_four_on`. Order tests assert the title list, with `-` for separators:
  - File: Open, Open With, Open Preview, -, Show in Finder, -, Rename, Duplicate, Move to Trash, -, Cut, Copy, Paste, -, Copy Path, Copy Relative Path, -, Share, -, New File, New Folder
  - Folder: Open, Open With, -, Show in Finder, Open in Terminal, -, New File, New Folder, -, Rename, Duplicate, Move to Trash, -, Cut, Copy, Paste, -, Copy Path, Copy Relative Path, -, Share
  - Empty: New File, New Folder, -, Paste, -, Show in Finder, Open in Terminal, -, Show Hidden Files
  - Many: Open, Open With, -, Duplicate, Move to Trash, -, Cut, Copy, -, New Folder with Selection
  - Change: Open Changes, Open File, Open File (HEAD), -, Stage Changes, Unstage Changes, Discard Changes…, -, Add to .gitignore, -, Copy Path, Copy Relative Path, -, Move to Trash
- [ ] **Step 2: Run** `cargo nextest run menus` — expect FAIL (module missing).
- [ ] **Step 3: Implement** `items`. Hidden (not greyed): Open Preview unless `markdown`; Stage unless `unstaged`; Unstage unless `staged`; New Folder with Selection unless `same_folder`. Greyed: Paste when `!can_paste`; Open File and Move to Trash when `deleted`; Open File (HEAD) when `!head_text`; Add to .gitignore when `tracked`; on a `folder` change row everything except Copy Path, Copy Relative Path, Add to .gitignore, Move to Trash. Never two separators in a row or a trailing one.
- [ ] **Step 4: Run** `cargo nextest run menus` — expect PASS.
- [ ] **Step 5: Commit** `git commit -m "Files: menu contents for each place"`

### Task 2: Git pieces for the Changes menu (pure)

**Files:**
- Modify: `lookout/src/git.rs`, `lookout/src/tree.rs` (and every `Change { .. }` literal the compiler flags)

**Interfaces:**
- Produces:
  - `pub struct Stage { pub staged: bool, pub unstaged: bool }` (Default), and `Change` gains `pub stage: Stage`. `parse_status` returns `Vec<(String, Status, Stage)>`: `staged` when X is not ` `/`?`, `unstaged` when Y is not ` ` (`??` → unstaged only).
  - `pub fn gitignore_line(existing: &str, rel: &str) -> String` — the text to append.
  - `pub fn stage_args(path: &str) -> Vec<String>` → `["--literal-pathspecs", "add", "--", path]`; `pub fn unstage_args(path, has_head: bool)` → with HEAD `["--literal-pathspecs", "restore", "--staged", "--", path]`, without `["--literal-pathspecs", "rm", "--cached", "-f", "--quiet", "--", path]`; `pub fn discard_args(path)` → `["--literal-pathspecs", "restore", "--source=HEAD", "--staged", "--worktree", "--", path]`; `pub fn untrack_args(path)` → `["--literal-pathspecs", "rm", "--cached", "-f", "--quiet", "--", path]`; `pub fn has_head(project: &Path) -> bool`.
  - `pub fn in_head(project: &Path, path: &str) -> bool` (`git cat-file -e HEAD:./<path>`, so a project that is a subfolder of its repo works).

- [ ] **Step 1: Write the failing tests:** `stage_from_xy` (`"M "`→staged, `" M"`→unstaged, `"MM"`→both, `"??"`→unstaged, `"A "`→staged); `gitignore_adds_newline_first` (`gitignore_line("target", "a.log") == "\n/a.log\n"`, `gitignore_line("", "a.log") == "/a.log\n"`, `gitignore_line("x\n", "a.log") == "/a.log\n"`); `gitignore_escapes_specials` (`"#n.md"`→`"/#n.md\n"`, `"a b "`→`"/a b\\ \n"`, `"a[1].txt"`→`"/a\\[1].txt\n"`, `"src/a.log"`→`"/src/a.log\n"`); real-repo tests: discard of `a[1]` leaves `a1` changed, untrack works on an `AM` file, unstage works with no commits; `discard_args_cover_index_and_tree`.
- [ ] **Step 2: Run** `cargo nextest run git::` — expect FAIL.
- [ ] **Step 3: Implement** the items above. Every `.gitignore` line starts with `/` so it matches only that path; `*`, `?`, `[`, `\` and trailing spaces are backslash-escaped. Folder rows (path ends in `/`) keep the trailing `/`.
- [ ] **Step 4: Run** the Linux check — expect PASS.
- [ ] **Step 5: Commit** `git commit -m "Git: staged state and Changes-menu commands"`

### Task 3: Markdown to styled pieces (pure)

**Files:**
- Create: `lookout/src/markdown.rs` (add `pub mod markdown;`)

**Interfaces:**
- Produces:
  - `pub struct Run { pub text: String, pub bold: bool, pub italic: bool, pub strike: bool, pub code: bool, pub link: Option<String>, pub image: bool }`
  - `pub enum Mark { Bullet, Number(u64), Task(bool) }`
  - `pub enum Block { Heading { level: u8, runs: Vec<Run>, anchor: String }, Paragraph { runs: Vec<Run>, quote: usize }, Item { depth: usize, mark: Mark, runs: Vec<Run>, quote: usize }, Code { lang: Option<String>, text: String, quote: usize }, Table { header: Vec<Vec<Run>>, rows: Vec<Vec<Vec<Run>>> }, Rule, Html(String) }`
  - `pub fn blocks(text: &str) -> Vec<Block>`; `pub fn anchor(heading: &str) -> String` (GitHub rule: lowercase, drop punctuation except `-` and `_`, spaces → `-`).

- [ ] **Step 1: Write the failing tests:** `headings_levels_and_anchor` (`"## Hello, World!"` → level 2, anchor `hello-world`); `inline_styles` (`**b** *i* ~~s~~ ***bi*** `c``); `links_and_images` (`[a](x.md)` link `x.md`; `![logo](l.png)` → run text `[image: logo]`, `image: true`); `lists_nest_and_tasks` (`- a\n  - b\n- [x] c\n1. d` → depths 0,1,0,0 and marks Bullet, Bullet, Task(true), Number(1)); `quote_depth`; `code_block_lang`; `table_header_and_rows`; `rule_and_html`; `empty_file_is_empty` (`blocks("")` is empty); `unclosed_fence_keeps_text` (```` "```rs\nfn a()" ```` → one Code block with text `fn a()`).
- [ ] **Step 2: Run** `cargo nextest run markdown` — expect FAIL.
- [ ] **Step 3: Implement** with `tree_sitter_md::MarkdownParser` (block tree plus inline trees), all data local to `blocks`.
- [ ] **Step 4: Run** the Linux check — expect PASS.
- [ ] **Step 5: Commit** `git commit -m "Markdown: blocks for the preview"`

### Task 4: Files-tab menus and right-click selection (Mac)

**Files:**
- Modify: `lookout/src/app/file_list.rs`, `lookout/src/app/files_table.rs`, `lookout/src/app/project_window.rs`, `lookout/src/app/file_actions.rs`, `lookout/README.md`

**Interfaces:**
- Consumes: `menus::{items, Ctx, Place, Item}` (Task 1).
- Produces: `fn build_menu(entries: &[Entry], target: &AnyObject, mtm) -> Retained<NSMenu>` in `file_list.rs`; every item's action is `menuItem:` on the project window with `tag = Item as isize`. `ProjectWindow::menu_targets() -> Vec<String>` (the paths the open menu acts on) is set when the menu opens. Selectors `cut:` and the Open With/Share hooks are left as greyed placeholders until Tasks 5 and 6 fill them.

- [ ] **Step 1:** Replace `FileCell::menu()` with `menuForEvent:` on `FilesTable`: find the row under the click; unselected row → select it alone; selected row in a selection of 2+ → `Place::Many`; no row → `Place::Empty`. Changes list rows → `Place::Change` (filled in Task 8). `accessibilityPerformShowMenu` on the table shows the Empty menu; on a row cell it shows that row's menu as today.
- [ ] **Step 2:** Route `menuItem:` by tag to existing code: Open (same path as `click_file`/folder toggle), Rename, Duplicate, Move to Trash (`trashSelected:`), Copy, Paste (`paste_files` into the right-clicked file's folder, the folder, or the project), New File/New Folder (folder opens in the tree first), Show Hidden Files (check mark from `show_hidden()`), Copy Path (Mac path), Copy Relative Path, Show in Finder (`NSWorkspace activateFileViewerSelectingURLs:`; empty space → the project folder).
- [ ] **Step 3:** README: the Files tab section lists the menus.
- [ ] **Step 4: Run** the Linux check — expect PASS.
- [ ] **Step 5: Commit** `git commit -m "Files: right-click menus for files, folders, empty space and selections"`

### Task 5: Cut, and New Folder with Selection

**Files:**
- Modify: `lookout/src/tree.rs`, `lookout/src/file_ops.rs`, `lookout/src/app/file_actions.rs`, `lookout/src/app/files_table.rs`, `lookout/src/app/file_list.rs`, `lookout/src/app/project_window.rs`, `lookout/README.md`

**Interfaces:**
- Produces: `Verb::NewFolderWithItems` (`action_name` → "New Folder with Selection"); `pub const WITH_ITEMS: &str = "New Folder With Items"`, named with `tree::free_name(WITH_ITEMS, taken)`; `ProjectWindow` ivar `cut: RefCell<Vec<PathBuf>>`.

- [ ] **Step 1: Write the failing tests:** `with_items_name_is_numbered` (`free_name(WITH_ITEMS, |n| n == WITH_ITEMS) == "New Folder With Items 2"`); `new_folder_with_items_undo_name`.
- [ ] **Step 2: Run** `cargo nextest run` — expect FAIL, then implement the Verb and const — expect PASS.
- [ ] **Step 3:** Cut: ⌘X and the Cut item write the URLs to the pasteboard (as Copy does) and store the paths in `cut`; cut rows draw at 0.5 alpha. Paste with a non-empty `cut` moves (one undo step, like a drag move) and clears it. Copy, a new Cut and Esc in the list clear it. Missing cut items → one toast naming them; the rest move.
- [ ] **Step 4:** New Folder with Selection: one undo step that makes the folder and moves the items in, then opens the name field on it.
- [ ] **Step 5:** README; Linux check; commit `git commit -m "Files: Cut and New Folder with Selection"`

### Task 6: Open With, Share, Open in Terminal, media click

**Files:**
- Modify: `lookout/Cargo.toml` (Mac deps: `objc2-uniform-type-identifiers = "0.3"`), `lookout/src/sessions.rs`, `lookout/src/app/project_window.rs`, `lookout/src/app/file_list.rs`, `lookout/README.md`

**Interfaces:**
- Produces: `pub fn shell_in(rel: &str) -> String` in `sessions.rs` (`cd -- '<rel>' && exec "${SHELL:-/bin/sh}" -l`, single quotes escaped as `'\''`; `""` → `SHELL`); `fn opens_in_mac_app(path: &Path) -> bool` in `project_window.rs`.

- [ ] **Step 1: Write the failing test** `shell_in_quotes_odd_names` (`shell_in("a b/it's") == r#"cd -- 'a b/it'\''s' && exec "${SHELL:-/bin/sh}" -l"#`, `shell_in("") == SHELL`); run — FAIL; implement — PASS.
- [ ] **Step 2:** Open in Terminal: `next_shell_name` as `new_terminal` does, then `attach_cmd(.., &shell_in(rel))`.
- [ ] **Step 3:** Open With submenu, built when the menu opens: "Lookout" first when `ctx.text`; then `NSWorkspace URLsForApplicationsToOpenURL:` (intersection across all items for Many), the `URLForApplicationToOpenURL:` app first titled "<App> (default)"; separator; "Other…" → `NSOpenPanel` at `/Applications`, `.app` only, then `openURLs:withApplicationAtURL:configuration:completionHandler:`.
- [ ] **Step 4:** Share: `NSSharingServicePicker::initWithItems(urls).standardShareMenuItem()` in place of the Share entry.
- [ ] **Step 5:** Media click: `opens_in_mac_app` reads the first 8000 bytes with `git::is_binary` and checks `UTType` conformance to the three types; when true, click/Open/⌘↓/Return and Changes-list clicks call `NSWorkspace openURL:`. Deleted files still open the diff.
- [ ] **Step 6:** README; Linux check; commit `git commit -m "Files: Open With, Share, Open in Terminal and media in Mac apps"`

### Task 7: Markdown preview window

**Files:**
- Create: `lookout/src/app/preview.rs`
- Modify: `lookout/src/app/file_window.rs` (`View::Preview`), `lookout/src/app/mod.rs`, `lookout/src/app/project_window.rs`, `lookout/README.md`

**Interfaces:**
- Consumes: `markdown::{blocks, anchor, Block, Run, Mark}` (Task 3), `syntax::highlight`.
- Produces: `fn styled(blocks: &[Block], base: &Path) -> Retained<NSAttributedString>` in `preview.rs`; `View::Preview` titled "name — Preview".

- [ ] **Step 1:** `View::Preview` reuses the file window's size, placement, quiet title bar, Arrange and reload-on-change; its body is a read-only `NSTextView` filled from `styled(&markdown::blocks(&text), dir)` built inside the load function.
- [ ] **Step 2:** Styles: H1–H6 bold at 24, 20, 17, 15, 14, 13 pt, rule under H1/H2; body 13 pt system; inline code and code blocks SF Mono on a lighter background, code blocks colored by `syntax::highlight` when the language is known; lists indent 18 pt per depth with •, `n.`, ☐, ☑; quotes gray, indented, with a left bar; tables `NSTextTable` with a bold header row and 0.5 pt borders; links blue with `NSLinkAttributeName`; images gray; rule a thin line; HTML plain.
- [ ] **Step 3:** Links: `textView:clickedOnLink:atIndex:` — `http(s)`/`mailto` → `NSWorkspace openURL:`; `#name` → scroll to the heading whose `anchor` matches; else a project file → `open_file(.., View::File, ..)`.
- [ ] **Step 4:** Open Preview item calls it.
- [ ] **Step 5:** README; Linux check; commit `git commit -m "Files: Markdown preview window"`

### Task 8: Changes-list menu (Mac)

**Files:**
- Modify: `lookout/src/app/file_list.rs`, `lookout/src/app/project_window.rs`, `lookout/src/app/file_window.rs` (`View::Head` read-only, titled "name — HEAD"), `lookout/README.md`

**Interfaces:**
- Consumes: `Change.stage`, `stage_args`, `unstage_args`, `discard_args`, `untrack_args`, `gitignore_line`, `in_head` (Task 2); `Place::Change` (Task 1).

- [ ] **Step 1:** Build `ChangeCtx` from the row: `folder` = path ends in `/`; `deleted` = `Status::Deleted`; `tracked` = status is not `Untracked`; `head_text` = `in_head` and `blob_text(.., "HEAD", ..)` is text.
- [ ] **Step 2:** Actions: Open Changes → `View::Diff`; Open File → as Task 6's Open; Open File (HEAD) → `View::Head`; Stage/Unstage → `git()` with the args (Unstage passes `has_head`) in the background, then refresh; Add to .gitignore → append `gitignore_line` to `<project>/.gitignore`.
- [ ] **Step 3:** Discard: the sheet text from Global Constraints. In HEAD → `discard_args`. Not in HEAD → `untrack_args` when staged, then move to the Trash. A git error → error toast.
- [ ] **Step 4:** README; Linux check; commit `git commit -m "Changes: right-click menu"`

### Task 9: Mac tests and README

**Files:**
- Modify: `lookout/test-on-mac.sh` (group `menus`), `lookout/README.md`

- [ ] **Step 1:** Add the `menus` group, following the `files` group's setup. For each place it opens the menu with `AXShowMenu`, checks the titles against Task 1's order lists, and presses each script-judged item, checking: files on disk (New File/Folder, Duplicate, Move to Trash, Cut+Paste, New Folder with Selection + ⌘Z), `git status --porcelain` (Stage, Unstage, Discard via the sheet's Discard button, Add to .gitignore), the pasteboard (Copy Path, Copy Relative Path), window titles ("— Preview", "— HEAD"), the front app (Show in Finder → Finder, a PNG click → Preview, Open With → TextEdit), the preview's text (a heading and "[image: logo]"), and the Review Focus cases (cut item deleted before Paste; file with staged and unstaged changes). Dependent checks SKIP with what they needed; every wait reads real state.
- [ ] **Step 2:** README: the test groups list `menus`, and the hand checks (preview look, Share menu).
- [ ] **Step 3:** `sh -n test-on-mac.sh`; commit `git commit -m "Mac tests: right-click menus group"`

### Task 10: Mac build

- [ ] **Step 1:** Run `VM_HOST=host.docker.internal VM_PORT=2222 lookout/vm-build.sh` from the repo root. Expected: Mac clippy clean, ends "Built lookout/build/Lookout.app". Fix any compile errors in a commit `Files: fix Mac build`.
