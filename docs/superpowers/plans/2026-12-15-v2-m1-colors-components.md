# V2-M1 · Colors and shared components — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** One set of colors and glass components in `lookout/src/app/style.rs`, built from the spike's code, that every later V2 milestone uses; the Projects window is the first window to use them.

**Architecture:** The spike's colors replace v1's in `style.rs`. A small `Rgba` type lets a color carry alpha, so `hex(...)` keeps working for every existing call. Six new components (`GlassTextButton`, `GlassIconButton`, `GlassIconGroup`, `GlassSegment`, `StatusDot`, `Pill`) are ported from `spikes/liquid-glass/src/main.rs` into `style.rs`, switched from frames to Auto Layout. The Projects window is rebuilt with them.

**Tech Stack:** Rust 2024, objc2 0.6, objc2-app-kit 0.3.2 (`NSGlassEffectView`, `NSButton` Glass bezel), objc2-quartz-core 0.3 and block2 0.6 (new deps, same versions as the spike), macOS 26+.

**Spec:** `LOOKOUT_V2.md` → "Shared styles" and "V2-M1 · Colors and shared components". Style source: `spikes/liquid-glass` (+ `sizes.json`). Placement source: `LOOKOUT_DEMO_V2_PROTOTYPE.html` (Now, dark, Long name off).

## Global Constraints

- Spike wins on style (size, color, font, glass, radius, motion). Demo wins on placement. A piece the spike lacks is built new in the spike's style.
- Glass is `NSGlassEffectView` with style `Clear`. Behind glass is always a solid window color.
- Shared glass button: Glass bezel, Capsule shape, `NSImageScaling::ScaleNone`. Text buttons: 36 pt tall, as wide as content, `NSControlSize::Large`, icon before text. Icon buttons: 36 × 36 pt, `NSControlSize::ExtraLarge`, icon only.
- Color (primary) button: bezel tinted `ACC`, text and icon white; in an inactive window text and icon turn gray, the blue stays.
- Colored icons turn gray while the window is inactive and come back when it is active.
- Icons are bold SF Symbols drawn with the spike's `fit_icon`; the only non-symbol is the Claude logo (`claude.svg`).
- Motion: 0.38 s, curve `[0.34, 1.3, 0.64, 1.0]`; Reduce motion moves at once. No timers; nothing moves unless clicked.
- Every component reports a role, label, value (where it has state) and a press action, and takes a stable accessibility id.
- Ownership: components own only their own views and text. Colors are made when needed with `hex(...)`; no static table of `NSColor`s.
- Tests: per the V2 plan, all new Mac tests are written in V2-M10. M1 keeps `cargo nextest run` green and the Mac build clean.
- No `sed -i`. Comments only for a hidden gotcha, one line. No Co-Authored-By trailers. Builds use all CPUs.
- Branch `v2-m1-colors-components`; PR into `main`; merge; delete the branch on GitHub and locally.

## Decisions this plan makes (please check)

These are not spelled out in the V2 plan; each follows "spike first, then demo".

1. **Colors the spike lacks** take the demo's value (table in Task 1). The few with neither a spike nor a demo value keep their current value; the milestone that rebuilds that view (M2, M5, M6, M8) replaces them.
2. **`GlassIconGroup`** is one clear glass capsule with borderless 36 × 36 icon buttons inside, built like the spike's Inline / Side by side control (the V2 plan says Files' buttons sit "in one glass capsule"). **`GlassIconButton`** is the spike's standalone round glass icon button (used later for Edit tasks.toml and Open file).
3. **Projects window rows** follow the demo: color dot, name, path, Open. The row is one button (id `projects.open.<name>`) and a single click opens the project, as in the demo. The "…" button is gone; Remove moves to a right-click menu on the row so it is not lost.
4. **Projects window title bar** is transparent with no line under it (section 1, "Window title bars").
5. **Icon sizes** are passed per use, since "each icon size will be set one by one later". Defaults from `sizes.json`: text-button icons 16, icon buttons 20.
6. Existing `test-on-mac.sh` Projects checks that use "More" will fail after this milestone; V2-M10 rewrites them.

## Review Focus

1. Primary button in an inactive window: white text/icon must turn gray and back on reactivation, including after the window is closed and reopened (observer must not leak or fire on a freed button).
2. `GlassSegment` clicked twice fast: the mark must end on the last pick, never between two items.
3. Reduce motion on: segment selection moves at once.
4. A long project name or path in the Projects window: cut off with "…", never pushing Open out of the row.
5. Empty project list: the Projects window still shows the header and the Open Project… footer.

---

## File Structure

- Modify `lookout/Cargo.toml`: add `objc2-quartz-core = "0.3"`, `block2 = "0.6"` under the macOS deps.
- Modify `lookout/src/app/style.rs`: colors, `Rgba`, `hex`, glass helpers, the six components.
- Create `lookout/src/app/claude.svg`: copy of `spikes/liquid-glass/src/claude.svg`.
- Modify `lookout/src/app/projects_window.rs`: new layout.
- Modify every file that uses a renamed or deleted color (`project_window.rs`, `list_view.rs`, `file_window.rs`, `file_list.rs`, `history_view.rs`).
- Modify `lookout/README.md`, `LOOKOUT_V2.md` (M1 marked done, decisions above recorded under M1).

### Task 1: Spike colors and `Rgba`

**Files:** Modify `lookout/src/app/style.rs` and every file the compiler names.

**Interfaces:**
- Produces: `pub struct Rgba(pub u32, pub f64)` (`Clone, Copy`), `impl From<u32> for Rgba` (alpha 1.0), `pub fn hex(color: impl Into<Rgba>) -> Retained<NSColor>`. `hex_alpha` is deleted; its 20 calls become `hex(Rgba(x, a))`. `text`, `dot`, `symbol_view`, `Badge::new`, `Badge::set_colors`, `Panel::set_fill` take `impl Into<Rgba>` instead of `u32`.

- [ ] **Step 1: Create the branch** `git switch -c v2-m1-colors-components`.
- [ ] **Step 2: Replace the color constants** with these values (`Rgba` where alpha < 1):

| Constant | Value | From |
|---|---|---|
| `WIN` | `0x161618` | spike |
| `TB` | `0x1c1c1f` | spike |
| `TERM` (replaces `GLASS`) | `0x0e0e10` | spike |
| `TERM_INK` | `0xe6e6ea` | spike |
| `INK` | `0xf2f2f7` | spike |
| `SOFT` | `0xebebf5` | spike |
| `DIM` | `Rgba(SOFT, 0.62)` | spike `dim()` |
| `ACC` | `0x0a84ff` | spike |
| `AMBER` | `0xff9f0a` | spike |
| `GREEN` | `0x30d158` | spike |
| `RED` | `0xff453a` | spike |
| `YELLOW` | `0xffd60a` | spike |
| `WHITE` | `0xffffff` | spike |
| `BADGE_DARK` (replaces `BADGE_INK`) | `0x1d1d1f` | spike |
| `BADGE_GREEN_INK` | `0x06210f` | spike |
| `GRAY` | `0x787880` | spike |
| `BADGE_GRAY` | `Rgba(GRAY, 0.6)` | spike rail badge |
| `LINE` | `Rgba(WHITE, 0.08)` | spike title strip / demo `--line` |
| `HOVER` | `Rgba(WHITE, 0.08)` | demo `--hov` |
| `SEL` | `Rgba(WHITE, 0.14)` | demo `--sel` |
| `CODE_BG` | `0x111113` | demo `.code` |
| `HATCH` | `0x19191c` | demo `.r.nil` stripe |
| `ADD_BG` | `Rgba(GREEN, 0.12)` | demo `--addbg` |
| `DEL_BG` | `Rgba(RED, 0.13)` | demo `--delbg` |
| `CHIP` | `Rgba(ACC, 0.18)` | demo `.hash` |

Kept as they are (no spike or demo value): `TAG_GRAY`, `BUTTON_FILL`, `TILE`, `LINE_NO`, `SEG_TRACK`, `SEG_SELECTED`, `CODE_SEL`, `SIDE`, `LANES`, the `GIT_*` colors and `VS_FOREGROUND` (kept from v1 on purpose).

- [ ] **Step 3: Fix every call site** the compiler names (renames above; `hex_alpha` → `hex(Rgba(..))`; places that need an opaque `u32` from `DIM` or `LINE` use the `Rgba`). Delete any constant left with no user.
- [ ] **Step 4: Build in the VM**: `lookout/vm-build.sh`. Expected: build succeeds with no warnings.
- [ ] **Step 5: Rust tests**: `cd lookout && cargo nextest run`. Expected: all pass.
- [ ] **Step 6: Commit** `git commit -am "V2-M1: spike colors replace v1 colors"`.

### Task 2: Glass helpers and the shared glass buttons

**Files:** Modify `lookout/Cargo.toml`, `lookout/src/app/style.rs`; create `lookout/src/app/claude.svg`.

**Interfaces:**
- Produces:
  - `pub enum Icon<'a> { Symbol(&'a str), Claude }`
  - `fn fit_icon(image: Retained<NSImage>, side: f64, name: &str) -> Retained<NSImage>` — ported from the spike unchanged.
  - `pub fn icon_image(icon: Icon, color: Option<u32>, side: f64) -> Retained<NSImage>` — bold symbol, color baked in (spike `demo_source` + `fit_icon`); `None` gives a template.
  - `pub fn glass(mtm, radius: f64) -> (Retained<NSGlassEffectView>, Retained<Panel>)` — `Clear` style, corner radius, content view filling it.
  - `pub fn slide(view: &NSView, to: NSRect)` — spike `slide` (0.38 s, `[0.34, 1.3, 0.64, 1.0]`, instant with Reduce motion).
  - `pub enum ButtonStyle { Plain, Primary }`
  - `pub struct GlassButtonSpec<'a> { title: Option<&'a str>, icon: Option<(Icon<'a>, Option<u32>, f64)>, style: ButtonStyle, id: &'a str, label: &'a str }`
  - `GlassButton` — `define_class!` subclass of `NSButton` (`LookoutGlassButton`) with ivars `{ active: Retained<NSImage>?, inactive: Retained<NSImage>?, title: String, white: bool }`.
  - `pub fn glass_text_button(mtm, spec: GlassButtonSpec, action: Sel, tag: isize, target: Option<&AnyObject>) -> Retained<GlassButton>` — `Large`, 36 pt tall, width from `sizeToFit`.
  - `pub fn glass_icon_button(mtm, spec: GlassButtonSpec, action: Sel, tag: isize, target: Option<&AnyObject>) -> Retained<GlassButton>` — `ExtraLarge`, 36 × 36, icon only, tooltip = label.

- [ ] **Step 1: Add deps** `objc2-quartz-core = "0.3"` and `block2 = "0.6"` under `[target.'cfg(target_os = "macos")'.dependencies]`; copy `claude.svg` (loaded with `include_bytes!`, made when needed, not cached).
- [ ] **Step 2: Port `fit_icon`, `icon_image`, `glass`, `slide`, `animate`** from the spike into `style.rs`, using Auto Layout (`add`, `fill`, `size`) instead of frames.
- [ ] **Step 3: Write `GlassButton`.** Glass bezel, `NSControlBorderShape::Capsule`, `ScaleNone`, image position leading (text) or only (icon). Primary: `setBezelColor(hex(ACC))`, white attributed title and white icon. In `viewDidMoveToWindow` it observes its window's `NSWindowDidBecomeKeyNotification` / `NSWindowDidResignKeyNotification` and swaps to the template (gray) title/icon while inactive; it removes the observer when it leaves the window. Only buttons with a colored icon or Primary style observe. Accessibility: `setAccessibilityIdentifier(id)`, `setAccessibilityLabel(label)`; role and press come from `NSButton`.
- [ ] **Step 4: Build in the VM** (`lookout/vm-build.sh`). Expected: succeeds with no warnings. Pieces with no user yet carry `#[allow(dead_code)]` (see the note in Task 5).
- [ ] **Step 5: Commit** `git commit -am "V2-M1: shared glass text and icon buttons"`.

### Task 3: `GlassIconGroup` and `GlassSegment`

**Files:** Modify `lookout/src/app/style.rs`.

**Interfaces:**
- Consumes: `glass`, `icon_image`, `slide`, `Icon` (Task 2).
- Produces:
  - `pub struct GroupItem<'a> { icon: Icon<'a>, side: f64, label: &'a str, id: &'a str, tag: isize }`
  - `pub fn glass_icon_group(mtm, items: &[GroupItem], action: Sel, target: Option<&AnyObject>) -> Retained<NSGlassEffectView>` — one capsule, radius 18, 36 pt tall, items 36 × 36 edge to edge, borderless `NSButton`s with template icons tinted `DIM` (`INK` on hover is not added: the spike has no hover state). Each button: id, label, tooltip = label. The group: role `AXGroup`, no label.
  - `GlassSegment` — `define_class!` view (`LookoutGlassSegment`) owning `buttons: Vec<Retained<NSButton>>`, `mark: Retained<Panel>`, `selected: Cell<usize>`.
  - `pub fn glass_segment(mtm, items: &[(&str, &str)], selected: usize, action: Sel, target: Option<&AnyObject>) -> Retained<GlassSegment>` — `(title, id)` pairs.
  - `impl GlassSegment { pub fn selected(&self) -> usize; pub fn select(&self, index: usize, animate: bool) }`

- [ ] **Step 1: Write `glass_icon_group`** as above.
- [ ] **Step 2: Write `GlassSegment`** from the spike's `segments()` / `show_segment()`: glass capsule 3 pt padding around 36 pt buttons (radius 21); each button borderless, width = text + 24; mark fill `Rgba(WHITE, 0.14)` with a 0.5 pt `Rgba(WHITE, 0.18)` border, capsule; selected title semibold 12 `INK`, others system 12 `DIM`; a click calls `select(i, true)` then sends `action` to `target`. Accessibility: the segment is `AXRadioGroup` with its id; each button `AXRadioButton`, value `1` when selected else `0`.
- [ ] **Step 3: Commit** `git commit -am "V2-M1: glass icon group and sliding segment"`.

### Task 4: `StatusDot` and `Pill`

**Files:** Modify `lookout/src/app/style.rs`.

**Interfaces:**
- Produces:
  - `pub fn status_dot(mtm, diameter: f64, color: u32, label: &str, id: &str) -> Retained<StatusDot>` — spike `glass_dot`: solid color circle under clear glass. `impl StatusDot { pub fn set(&self, color: u32, label: &str) }`. Accessibility: `AXStaticText`, value = label.
  - `pub enum PillKind { Attached, Working, Exited, Plain }` — tint/ink: Attached `Rgba(GREEN, 0.25)`/`GREEN`, Working `Rgba(AMBER, 0.25)`/`AMBER`, Exited `Rgba(RED, 0.25)`/`RED`, Plain no tint (clear glass)/`DIM`.
  - `pub fn pill(mtm, kind: PillKind, text: &str, id: &str) -> Retained<Pill>` — system 11, 8 pt side and 3 pt top/bottom padding, capsule. `impl Pill { pub fn set(&self, kind: PillKind, text: &str) }`. Accessibility: `AXStaticText`, value = text.

- [ ] **Step 1: Write `StatusDot`** (color under glass, since tinted glass turns gray in an inactive window).
- [ ] **Step 2: Write `Pill`** the same way.
- [ ] **Step 3: Commit** `git commit -am "V2-M1: status dot and pill"`.

### Task 5: Projects window in the new style

**Files:** Modify `lookout/src/app/projects_window.rs`.

**Interfaces:**
- Consumes: `glass_text_button` (Task 2), `HOVER`, `LINE`, `WIN`, `INK`, `DIM` (Task 1).

Layout (demo `.pw`, sizes in pt):
- Window and content background `WIN`; title bar transparent, no line under it; title "Projects" (unchanged).
- Header: app icon 52 × 52 at 18 from left and top; 14 gap; "Lookout" bold 17 `INK`; under it "Open a project to see its files, changes and sessions." 13 `DIM`, cut off with "…". 12 below the header the list starts.
- List: 10 side padding. Row: height 52, radius 8, hover fill `HOVER`, 10 pt padding left/right, 10 gap. Color dot 10; name bold 13 `INK` over path mono 12 `DIM`, both cut off with "…"; at the right an Open glass text button (Plain).
- Footer: 0.5 pt `LINE` on top; Open Project… glass text button (Plain) at the right, 10 top, 16 right, 14 bottom.

Interaction:
- Single click on a row or its Open button opens the project.
- Right-click on a row shows a menu with Remove (`trash` icon); Remove takes it off the list.
- The "…" More button and `showMore:` are deleted.

Accessibility:
- Row: `AXButton`, id `projects.open.<name>`, label `Open <name>`, press opens.
- The row's Open button is part of the row: hidden from accessibility (`setAccessibilityElement(false)`), so the row has one press.
- Footer: id `projects.openProject`, label `Open Project…`.

- [ ] **Step 1: Rebuild the header, list rows and footer** as above, using `RowControl` with a single-click action and a `menuForEvent:`-style right-click (add `rightMouseDown:` handling to `RowControl` via a new optional `menu: Option<Sel>` ivar, sent on right-click).
- [ ] **Step 2: Delete dead code**: `showMore:`, `Kind::Icon("ellipsis")` use, `ROW_HEIGHT` 56 → 52, any `FlatButton` import no longer used.
- [ ] **Step 3: Build in the VM** (`lookout/vm-build.sh`). Expected: succeeds with no warnings (every Task 2–4 component is either used here or allowed to be unused until its milestone with `#[allow(dead_code)]` — see note).
- [ ] **Step 4: Rust tests**: `cd lookout && cargo nextest run`. Expected: all pass.
- [ ] **Step 5: Look check by you on the Mac**: open Lookout, open the Projects window (⇧⌘0), compare with the demo's Projects window. Also check: Open Project… opens the panel; clicking a row opens the project; right-click → Remove works; making Finder active turns no colored item odd (the Projects window has no colored items yet).
- [ ] **Step 6: Commit** `git commit -am "V2-M1: Projects window in the glass style"`.

Note on unused components: `GlassIconButton`, `GlassIconGroup`, `GlassSegment`, `StatusDot` and `Pill` have no user until M2–M8. They get `#[allow(dead_code)]` with a one-line comment naming the milestone that uses them; each later milestone removes the attribute when it uses the piece.

### Task 6: Docs, PR, merge

**Files:** Modify `lookout/README.md`, `LOOKOUT_V2.md`.

- [ ] **Step 1: Update `lookout/README.md`**: the colors section and the components list; the Projects window description (single click opens, right-click Remove).
- [ ] **Step 2: Update `LOOKOUT_V2.md`**: mark "V2-M1 · Colors and shared components (done)"; add the six decisions above under M1.
- [ ] **Step 3: Commit** `git commit -am "V2-M1: docs"`.
- [ ] **Step 4: Push and open the PR** `git push -u origin v2-m1-colors-components && gh pr create --base main --title "V2-M1: colors and shared components" --body "..."` (body ends with the Claude Code line, no Co-Authored-By).
- [ ] **Step 5: After you approve, merge and delete the branch**: `gh pr merge --merge --delete-branch && git switch main && git pull && git branch -d v2-m1-colors-components`.
