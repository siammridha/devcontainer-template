# Files tab: right-click menus, Markdown preview and opening media in Mac apps

## Why

The user does their file work in Lookout's Files tab and wants to stop going to Finder for it. Today the right-click menu on a row has only Rename and Delete. A click on a photo, audio or video file opens a Lookout window that says "Binary file. Lookout shows text files only."

## Goals

- Right-click menus in five places, each with exactly the items the user picked (below).
- One click on a photo, audio, video or PDF file opens it in its Mac app (Preview, QuickTime Player and so on) right away.
- A Markdown preview that Lookout draws in its own text view.

## Non-goals

- Every item the user did not pick. That includes Make Alias, Get Info, Tags, Quick Actions, Services, Compress, Compare, Open Timeline, Find in Folder and Open to the Side.
- A web view. The preview uses no WebKit and no new library.
- Images inside the Markdown preview.
- Opening other binary files, such as programs and archives, in a Mac app on a click. For a program, the Mac's default app is Terminal, which would run it. These still open the "Binary file" window. Open With ▸ is how to send one to an app.

## Anti-goals

- Anything that changes files without a way back, unless the user confirms it first. Discard Changes always asks.
- Raising Lookout's memory. It has a 70 MB limit, which the `m6-budget` tests check. The preview builds its text in the function that shows it, and frees it when that function returns (see CLAUDE.md on ownership).

## The menus

### Which menu shows

- A right-click on a row that is **not** selected selects that row alone, then shows its menu, as in Finder and VS Code.
- A right-click on a row that is part of a selection of **two or more** shows the several-items menu, which acts on the whole selection.
- A right-click below the last row, or anywhere with no row under it, shows the empty-space menu.
- Changes-list rows always get the Changes menu for the right-clicked row only.

### On a file (Files tab)

| Item | What it does |
|---|---|
| Open | The same as one click: its Lookout window, or its Mac app for photo, audio, video and PDF files. |
| Open With ▸ | A submenu. For a file Lookout can show as text, **Lookout** comes first. Then the Mac apps that can open the file, with the default app first and marked "(default)", then a separator and **Other…**, which picks an app with an open panel, as in Finder. |
| Open Preview | Only for Markdown files (`.md`, `.markdown`). Opens the Markdown preview window (below). |
| Show in Finder | A Finder window with the file selected. |
| Rename | The name field on the row, as today. |
| Duplicate | The same as ⌘D. |
| Move to Trash | The same as ⌘⌫. It replaces today's Delete item. |
| Cut | The same as ⌘X (below). |
| Copy | The same as ⌘C. |
| Paste | The same as ⌘V. It pastes into the file's folder. It is greyed out when there is nothing to paste. |
| Copy Path | Copies the Mac path. |
| Copy Relative Path | Copies the path from the project folder, such as `src/app/mod.rs`. |
| Share ▸ | The Mac's own Share menu (AirDrop, Mail, Messages and others). |
| New File | A new file in the file's folder, with the name field open, as the bar's New File button does. |
| New Folder | The same, for a new folder. |

### On a folder (Files tab)

| Item | What it does |
|---|---|
| Open | Opens or closes the folder in the tree. |
| Open With ▸ | The Mac apps that can open a folder, with the default first, then **Other…**. There is no Lookout entry. |
| Show in Finder | A Finder window with the folder selected. |
| Open in Terminal | A new Lookout terminal whose shell starts in this folder, inside the container. |
| New File, New Folder | Inside this folder. The folder opens in the tree if it was closed. |
| Rename, Duplicate, Move to Trash, Cut, Copy | As on a file. |
| Paste | Pastes inside this folder. |
| Copy Path, Copy Relative Path, Share ▸ | As on a file. |

### On empty space (Files tab)

| Item | What it does |
|---|---|
| New File, New Folder | In the project folder. |
| Paste | Into the project folder. |
| Show in Finder | Opens the project folder in Finder. |
| Open in Terminal | A new Lookout terminal whose shell starts in the project folder, inside the container. |
| Show Hidden Files | The same as ⌘⇧.. It has a check mark while hidden files show. |

### On several selected items (Files tab)

| Item | What it does |
|---|---|
| Open | Opens every selected item, as Open does for each one. Folders open in the tree. |
| Open With ▸ | Only the apps that can open **every** selected item, as in Finder. Lookout comes first when every item is a text file. |
| Duplicate, Move to Trash, Cut, Copy | As ⌘D, ⌘⌫, ⌘X and ⌘C on the selection. |
| New Folder with Selection | Shown only when every selected item is in the same folder. It makes "New Folder With Items" in that folder, moves the items into it, and opens the name field on the new folder. ⌘Z undoes it in one step. |

### On a row in the Changes list

| Item | What it does |
|---|---|
| Open Changes | The diff window, as a click on a text file does today. |
| Open File | The same as Open in the Files tab: the file's own window, or its Mac app for a photo, audio, video or PDF file. Greyed out for a deleted file. |
| Open File (HEAD) | A read-only window with the file as it is in the last commit. Greyed out for a file that is not in the last commit, and for a file that is binary in the last commit. |
| Stage Changes | `git add` for the file. Shown when the file has changes that are not staged. |
| Unstage Changes | `git restore --staged` for the file (`git rm --cached` in a repo with no commits yet). Shown when the file has staged changes. |
| Discard Changes… | Asks first (below), then puts the file back as it is in the last commit. |
| Add to .gitignore | Adds the file's relative path, starting with `/` so it matches only that file, as a new line at the end of the `.gitignore` in the project folder. It makes the file if there is none. Greyed out for a file git already tracks, since `.gitignore` does not affect those. |
| Copy Path, Copy Relative Path | As in the Files tab. |
| Move to Trash | As in the Files tab. Greyed out for a deleted file. |

A Changes row can be a folder: a nested repo or submodule, shown with a path ending in `/`. Its menu has the same items, but only Copy Path, Copy Relative Path, Add to .gitignore and Move to Trash are on. The rest are greyed out, so Discard never moves a nested repo, with its `.git`, to the Trash.

## Cut

- ⌘X, or Cut in a menu, marks the selected items as cut. Their rows show dimmed, as in VS Code.
- The next Paste moves them, not copies them. That paste is one undo step, like a drag move. After it, nothing is marked.
- Copy, or a new Cut, ends the old cut. So does Esc while the list has focus.
- The pasteboard holds the files' URLs, as for Copy. So pasting into Finder or another app copies them. Only Lookout's own Paste moves them.

## Discard Changes

- It first shows a sheet on the project window: "Discard changes to “name”?", with the text "This can't be undone." and two buttons, **Discard** and **Cancel**. Cancel is the default.
- For a file in the last commit, Discard runs `git restore --source=HEAD --staged --worktree -- <path>`.
- For a file that is not in the last commit (untracked or newly added), Discard takes it out of the index if it is staged, then moves it to the Trash. The sheet's text then says "The file will be moved to the Trash."
- Git is given the path literally (`--literal-pathspecs`), so a name like `a[1]` never touches another file.
- If git fails, the git error shows in a toast.

## A click on a photo, audio, video or PDF file

- A file opens in its Mac default app when both are true: Lookout reads it as binary (git's rule, a NUL byte near the start, as the file window does now), and its Mac type conforms to `public.image`, `public.audiovisual-content` (audio and video) or `com.adobe.pdf`.
- A text file always opens in Lookout, whatever its Mac type. This matters because the Mac types `.ts` as MPEG-2 video and `.svg` as an image: TypeScript and SVG files must still open as text.
- This applies to one click, to Open, to ⌘↓ and to Return-to-open where it opens files, in the Files tab.
- In the Changes list, a click on such a file also opens it in its Mac app, since the diff window can't show it. Open Changes still opens the diff window, which says "Binary file".
- A deleted file can't be opened. Its click opens the diff window, as today.
- ⌘-click and ⇧-click still only select. Space still shows Quick Look.

## The Markdown preview window

- A file window with a new kind, **Preview**. The title is "name — Preview". It is one window per file, separate from the file's text window. The size, placement, quiet title bar and Arrange are the same as for other file windows.
- It is read-only and it updates when the file changes on disk, as file windows do now.
- It reads the file with the Markdown parser Lookout already has (`tree-sitter-md`), builds styled text, and shows it in an `NSTextView`.
- How it shows each part, in Lookout's dark colors:
  - Headings 1 to 6 are bold, at sizes going down from 24 pt to 13 pt. Headings 1 and 2 have a thin line under them, as on GitHub.
  - Body text is 13 pt in the system font.
  - Bold, italic, strikethrough and bold italic are shown as such.
  - Inline code is SF Mono on a slightly lighter background.
  - Code blocks are SF Mono on a lighter background, with Lookout's syntax colors when the block names a language Lookout knows.
  - Bulleted and numbered lists are indented, with nested lists indented more. Task items show ☐ or ☑.
  - Block quotes are indented, with gray text and a bar on the left.
  - Tables are real text tables (`NSTextTable`), with a bold header row and thin borders.
  - Links are blue. A web link opens in the default browser. A link to a file in the project opens that file in Lookout. A link to a heading (`#name`) scrolls to it.
  - An image shows as its alt text in gray, such as "[image: logo]".
  - A horizontal rule is a thin line.
  - HTML blocks show as plain text.
- The text model is built by a plain function from the Markdown to a list of styled pieces. That function has Rust tests that run on Linux.

## Accessibility and tests

- Every menu item is an `NSMenuItem`, so System Events can find and press it by name. The empty-space menu must open through accessibility too: the list must answer `AXShowMenu`, as rows do today.
- The menu contents for each place are built by a plain function, from the place, the selection and each item's kind, to a list of items. It has Rust tests for every place, including which items are greyed out or hidden.
- Pure parts with Rust tests: the menu contents, the Markdown-to-styled-pieces function, the `.gitignore` append, the "New Folder With Items" name (with a number added when the name is taken), and which Changes rows offer Stage or Unstage.
- The Mac tests get a new group, `lookout/test-on-mac.sh menus`. For each place, it opens the menu through accessibility, reads the item titles, presses each item that can be judged by a script, and checks the real result: the files on disk, `git status`, the pasteboard, the window titles, the front app for Open With and media clicks, and the preview's text through accessibility.
- The user judges by hand: the look of the Markdown preview against GitHub's, and the Share menu.

## What's left to the builder

- How to find the apps for Open With (for example, `NSWorkspace` `URLsForApplicationsToOpenURL:`), and how to show Finder's app picker for Other….
- How Open in Terminal starts the shell in a folder, given how Lookout's terminal sessions start today.
- How to keep the staged and unstaged state of each Changes row, if the list does not keep it now.
- How to style the preview's parts within the rules above.

## Approaches

**Markdown preview.**

1. A web view with pulldown-cmark, like VS Code. It looks the most like GitHub, with images. It adds WebKit and a new library, and raises memory against the 70 MB limit.
2. Lookout's own text view, from the `tree-sitter-md` parser it already has. It has no images and plainer tables, but no new library and little memory.

The user picked 2.

**Menus.** There is one sensible way: build each menu from the plain item-list function when it opens, using the Mac's own calls (`NSWorkspace` for opening and Show in Finder, the standard Share menu item), the git calls Lookout already makes, and the file actions the Files tab already has for Rename, Duplicate, Move to Trash, Copy, Paste and New File or Folder.

## The user's decisions

- The items in each place, picked from the full Finder and VS Code list.
- One click opens photo, audio, video and PDF files in their Mac app right away.
- Discard Changes asks first.
- The Markdown preview uses Lookout's own text view.

## Calls made in this design (for the user to check)

- A right-click on an unselected row selects it alone first.
- Open With lists Lookout first for text files, and has Other… at the end.
- PDF counts as a media file that opens in its app.
- Only binary files open in a Mac app on a click. Text files, including `.ts` and `.svg`, always open in Lookout.
- Open File in the Changes menu opens photo, audio, video and PDF files in their Mac app. Open File (HEAD) is greyed out for binary files.
- Folder rows in the Changes list (nested repos) have only Copy Path, Copy Relative Path, Add to .gitignore and Move to Trash on.
- In the Changes list, a click on a photo, audio, video or PDF file also opens it in its Mac app.
- Paste pastes into the file's folder, the folder itself, or the project folder, depending on where you right-clicked.
- Cut rows show dimmed, and pasting cut items into Finder copies them.
- Add to .gitignore uses the project folder's `.gitignore`, and is greyed out for tracked files.
- Discard on an untracked or newly added file moves it to the Trash.
- New Folder with Selection shows only when every selected item is in one folder.
- Code blocks in the preview get syntax colors, and project links open in Lookout.
