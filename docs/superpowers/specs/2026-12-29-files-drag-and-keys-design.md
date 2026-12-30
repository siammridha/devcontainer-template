# Files tab: drag and drop, and keys

## Why

Using the Files tab showed that many features a file manager has are missing, most of all dragging. The goal is to do your file work in Lookout without switching to Finder. Where Finder and VS Code work differently, the Files tab works like Finder.

## Goals

- Every drag-and-drop row and every keyboard row from the Finder / VS Code comparison works in the Files tab, except ⌘⌥-drag.
- Every file action can be undone and redone with ⌘Z and ⌘⇧Z.
- Lookout works with Finder and other apps both ways: dragging in and out, and copying and pasting files.

## Non-goals

- No ⌘⌥-drag: no alias and no symlink.
- No change to when the list updates. It still reads changes only while its window is in front.
- No new right-click menu items. That is a separate decision.
- No dragging or new keys in the Changes list. Only the Files tab changes.
- No confirm dialogs before moving or deleting, since undo covers mistakes, as in Finder.
- No ⌘X. Finder has no cut for files; ⌥⌘V moves instead.

## Approaches

- **A. Keep the current list (a table of rows) and add dragging and keys to it. (In the approved design.)** The tree, the selection and the accessibility ids the Mac tests use stay as they are.
- **B. Switch to Apple's tree view (`NSOutlineView`).** It gives → ←, opening folders while dragging and type-to-select partly for free. But the tree, the selection and the test ids would all have to be rebuilt. Dropped.
- **C. Draw a new list from scratch.** The most work, with nothing gained over A. Dropped.

## Decided

- Where Finder and VS Code differ, do what Finder does.
- ⌘⌥-drag is dropped.
- Files dragged in from the same disk are moved, as in Finder. So a file dragged in from the Desktop leaves the Desktop. Files from another disk are copied.
- A name clash asks Keep Both / Replace / Stop.
- Dragging from an empty spot draws a box that selects rows.
- No confirm dialogs; undo covers mistakes.
- Keep the current list (approach A).
- Tests: Rust tests for the logic, and Mac tests that do real drags and key presses.

## Design

### Dragging out of the list

- Pressing on a row and moving the mouse starts a drag. If the row is selected, every selected item is dragged (a folder takes what is inside it along). If not, only that row is dragged, and it becomes the selection, as in Finder.
- The drag carries each item's Mac file path. So Finder, Terminal (which types the path), Mail (which attaches the file) and other apps take it as they take a file from Finder.
- Dropping on the Trash in the Dock moves the items to the Trash.

### Dropping into the list

- **Where it goes.** Dropped on a folder row: into that folder. Dropped on a file row: into that file's folder. Dropped on the empty part below the rows: into the top folder of the project.
- **What shows.** The folder that will take the drop is highlighted. For the top folder, the whole list is highlighted.
- **What happens.** From inside the list, a drop moves, and with ⌥ it copies. From Finder or another app on the same disk, a drop moves, and with ⌥ it copies. From another disk, a drop copies. The pointer shows a green + when the drop will copy.
- **Not allowed.** Dropping a folder into itself or into a folder inside it. Dropping an item into the folder it is already in, unless ⌥ is held (then it copies, named "<name> copy").
- **Files that don't exist yet.** Some apps (Mail, Safari, Photos) drag a file they write only when it is dropped. The list takes those too, the way Finder does.
- **Name clash.** When the target already has an item with the same name, a sheet asks: "An item named “<name>” already exists in this location. Do you want to replace it with the one you're moving?" (or "…copying?") with **Keep Both**, **Stop** and **Replace**. When more than one item clashes, it has an "Apply to all" checkbox. Keep Both names the new item "<name> 2" (then 3, 4 and so on, before the extension: "a 2.txt"). Replace moves the old item to the Trash, so undo can bring it back. Stop ends the drop; items already done stay done.
- **Opening folders while dragging.** Holding a drag over a closed folder for the system's spring-loading delay opens it (the setting in System Settings > Accessibility > Pointer Control; off there means off here). Pressing Space while over a folder opens it at once. When the drag ends, folders it opened close again, except the folder that took the drop and the folders above it.
- **Scrolling.** The list scrolls while a drag is near its top or bottom edge.
- **After a drop.** The dropped items are selected in their new place, and their folders are open.

### The selection box

- Pressing on the empty part below the rows and dragging draws a box. Every row the box touches is selected, and the selection changes live as the box changes.
- With ⌘ held, the box adds to or removes from the current selection. Without it, the box replaces the selection.
- The list scrolls while the box is dragged past its top or bottom.

### Keys

These work while the list has focus. A click on a row gives it focus.

| Key | What it does |
|---|---|
| ↑ / ↓ | Selects the row above or below. With nothing selected, ↓ selects the first row and ↑ the last. The list scrolls to keep it in view. |
| ⇧↑ / ⇧↓ | Grows or shrinks the selection from the row where it started. |
| → | Opens the selected folder. On an open folder or a file, it does nothing. |
| ← | Closes the selected folder. On a closed folder or a file, it selects the folder it is in. |
| ⌥→ | Opens the selected folder and every folder inside it. |
| Return | Renames the selected item (the name field the list already has). With more than one selected, it does nothing. |
| ⌘↓ | Opens the selected files, each in its file window, and opens the selected folders. |
| ⌘↑ | Selects the folder the selected item is in. |
| Space | Shows Quick Look for the selected items. Space again closes it. While it is open, ↑ ↓ move the selection and Quick Look follows. |
| Typing letters | Selects the first row on screen whose name starts with the typed letters, ignoring case. A pause starts a new word. |
| ⌘A | Selects every row on screen. |
| ⌘C | Puts the selected items on the clipboard as files, so Finder can paste them too. |
| ⌘V | Copies the files on the clipboard (from Lookout or Finder) into the selected folder, the selected file's folder, or the top folder. |
| ⌥⌘V | Same as ⌘V, but moves the files instead of copying them. |
| ⌘D | Duplicates the selected items next to themselves. |
| ⌘Z / ⌘⇧Z | Undoes / redoes the last file action. |
| ⌘⌫ | Moves the selected items to the Trash (already built). |
| ⌘⇧. | Shows or hides the items the list hides now: `.git`, `.svn`, `.hg`, `CVS`, `.DS_Store`, `Thumbs.db`. |

### Copy names

- A copy in the same folder is named as Finder names it: "a copy.txt", then "a copy 2.txt", and so on. A folder becomes "src copy".
- A copy into another folder keeps its name. If that name is taken, the name-clash sheet asks.

### Undo and redo

- Every file action in the Files tab can be undone: move, copy, paste, duplicate, drop, rename, Move to Trash, New File and New Folder. Redo does it again.
- Undoing a copy, paste, duplicate, drop that copied, New File or New Folder moves what it made to the Trash. Undoing Move to Trash puts the items back where they were. Undoing a Replace puts the old item back.
- The Edit menu shows what will be undone, as in Finder: "Undo Move of “a.txt”", "Undo Copy of 3 Items", "Redo Rename".
- Each project window has its own undo list. It goes away when the window closes.
- If a step can't be undone because a file changed since (for example, it was deleted), an error toast says so, and that step is dropped.
- While a name field is open, ⌘Z undoes typing in the field instead.

### Menus

- **Edit:** Undo and Redo at the top. Paste gets an alternate item, Move Item Here (⌥⌘V), which shows while ⌥ is held, as in Finder.
- **File:** Duplicate (⌘D).
- Copy, Paste and Select All act on the list while it has focus, and keep doing what they do now in file windows.

### Showing hidden items

- ⌘⇧. is one setting for every project window, kept across launches, like Finder's.
- When on, `.git` shows as a gray folder, like an ignored one, and its contents are read from disk when you open it.

### Errors

Every failure shows the error toast the list already uses, for example "Couldn't move a.txt" with the reason.

### Accessibility

- Every new control stays visible to macOS accessibility, so the tests can find it by name. This includes the name-clash sheet's buttons and the menu items.
- The selection box and the drop highlight report nothing new. The tests read the result (the selection, the files on disk) instead.

## Tests

- **Rust tests** for the logic, kept apart from AppKit so it runs on Linux:
  - Where a drop goes, and which drops are not allowed.
  - Copy names and Keep Both names.
  - Which row each key selects.
  - What ⌥→ opens.
  - Type-to-select matching.
  - Which rows the box selects.
  - The undo list, and what each undo does.
- **Mac tests** in `lookout/test-on-mac.sh`, as a new part run alone with `lookout/test-on-mac.sh files`:
  - Real mouse drags (with and without ⌥) inside the list, to and from a Finder window, and onto a folder long enough to open it.
  - A box selection.
  - Each key above.
  - The name-clash sheet.
  - ⌘C in Lookout then ⌘V in Finder, and the other way round.
  - Undo and redo of each action.
  - Each check reads real state: the files on disk, the selection and the rows through accessibility, the menu titles.
- `lookout/README.md` describes all of it.

## My calls (please check)

- A drag starts from any part of a row. The box starts only from the empty part below the rows, because rows fill the list's full width.
- ⌥→ also opens folders git ignores, as Finder would. A huge folder such as `target` can make the list long, but only rows on screen are built.
- Replace moves the old item to the Trash rather than deleting it, so undo can bring it back.
- Undo and Redo work while a project window is in front, not from a file or terminal window.
- ⌘⇧. is one setting for all windows, kept across launches.
- Dropping files from apps that write them on drop (Mail, Safari, Photos) is included, since Finder takes those too.

## Left to the builder

- How the drag and drop is wired into the table (the table's own drag support or the row views).
- How Quick Look is reached from Rust (the `QLPreviewPanel` bindings).
- How the undo list is stored, as long as the logic is testable on Linux.
- How the Mac tests post the drags (for example, `CGEvent` mouse events as the tests already do for clicks).
