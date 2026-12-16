# Spike icons: SF Symbols for the demo's icons — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** In the liquid-glass spike, every icon outside the Native macOS page is a bold SF Symbol for an icon the demo really has (plus the real Claude logo), drawn with its longer side at exactly 20 pt and its true shape.

**Architecture:** One table, `DEMO_ICONS`, lists each demo icon once with its SF Symbol and color. #3, the toolbar, the rail and the #4 buttons all take their icons from it. `fit_icon` is changed so the drawn icon keeps the symbol's real shape, and the app reports the shape next to the drawn size so the Mac test can check both.

**Tech Stack:** Rust, objc2 0.6, objc2-app-kit 0.3 (`NSImage`, `NSImageSymbolConfiguration`, `NSBitmapImageRep`), the Mac loop in `spikes/mac-steps.sh`.

**Spec:** the decisions in this conversation, written out in Global Constraints below.

## Global Constraints

- Icons are SF Symbols only. The one exception is claude, which is the real Claude logo (`spikes/liquid-glass/src/claude.svg`, `#D97757`).
- "Use the demo icons" means: include only icons the demo has. It does not mean copy the demo's drawings.
- Weight: bold everywhere except the Native macOS page, which stays at the default regular weight and is not touched.
- Size: every icon draws with its longer side at exactly 20 pt; the other side follows the symbol's real shape (never stretched).
- Colors: Stop is red (`RED` 0xff453a). Toolbar Start is `play.fill` in green (`GREEN` 0x30d158). The Start task play icon is white on the blue (`ACC`) button. All other icons use the normal text color.
- Left out everywhere: the Material Icons file-type icons, the Lookout app icon, Arrange, New file, New folder, Collapse folders, Edit tasks.toml, Open file, Branch, the toast icons, and the window/menu bar buttons.
- Text-only buttons get no icon.
- The SF Symbols page and the Native macOS page are not changed.
- No `sed -i`. Comments are one line and only flag gotchas. Never commit to `main`; commit only when Siam asks.
- Builds run on all CPUs; never limit jobs.

The icon table (label → SF Symbol, color):

| Label | SF Symbol | Color |
|---|---|---|
| Toolbar: Stop | `stop` | RED |
| Toolbar: Start | `play.fill` | GREEN |
| Toolbar: Restart | `arrow.clockwise` | — |
| Toolbar: New terminal | `apple.terminal` | — |
| Toolbar: Refresh | `arrow.triangle.2.circlepath` | — |
| Toolbar: Pull | `arrow.down` | — |
| Toolbar: Push | `arrow.up` | — |
| Toolbar: Float on top | `pin` | — |
| Task: claude | Claude logo | its own `#D97757` |
| Task: server | `server.rack` | — |
| Task: worker | `gearshape` | — |
| Task: test | `flask` | — |
| Task: lint | `checkmark.circle` | — |
| Task: web | `globe` | — |
| Rail: Files | `folder` | — |
| Rail: Changes | `arrow.triangle.branch` | — |
| Rail: Terminal | `apple.terminal` | — |
| Rail: Ports | `globe` | — |
| Button: New terminal | `plus` | — |
| Button: Kill | `xmark` | — |
| Button: Start task | `play.fill` | WHITE (on the blue button) |
| Button: Copy URL | `doc.on.doc` | — |
| Button: Open in browser | `arrow.up.right.square` | — |
| Footer: Pull | `arrow.down` | — |
| Footer: Push | `arrow.up` | — |

storybook uses the same check icon as lint, so it is not listed twice. That makes 25 icons in #3.

## Review Focus

- A symbol name macOS doesn't have (for example `flask` on an older macOS): the #3 button must show the `questionmark.square.dashed` fallback and the shape check must still run, not crash.
- A tall or wide symbol (`arrow.down`, `pin`, `apple.terminal`): the longer side must be 20 and the shape must match the symbol's own shape.
- The window going inactive: Stop and Start must turn gray and keep their shape and size.
- Icon and Text toolbar mode: the icons must keep 20 pt and their shape.
- Measure now pressed many times: the labels must give the same values every time.

---

### Task 1: Write the rule down

**Files:**
- Modify: `CLAUDE.md`

- [ ] **Step 1:** Add one bullet to `CLAUDE.md`: "Icons are SF Symbols only, except the real Claude logo. 'Use the demo icons' means only include icons the demo has, not copy its drawings."

### Task 2: One icon table, SF Symbols only

**Files:**
- Delete: `spikes/liquid-glass/src/demo_icons.rs`
- Modify: `spikes/liquid-glass/src/main.rs`

**Interfaces:**
- Produces: `const DEMO_ICONS: [(&str, &str, Option<u32>); 25]` (label, SF Symbol name, color). The claude row uses the symbol name `""`, which means the Claude logo.
- Produces: `fn demo_icon(label: &str, color: Option<u32>) -> Retained<NSImage>`. It looks the label up in `DEMO_ICONS` and panics if the label is missing. It returns the fitted 20 pt image. With a color it is a palette image that is not a template; without one it is a template. Claude returns the logo.

- [ ] **Step 1:** Replace the generated `DEMO_ICONS` (and the `include!`) with the table above as a literal const in `main.rs`, and delete `demo_icons.rs`.
- [ ] **Step 2:** Rewrite `demo_icon` to build the image from `icon_symbol(name, …)` (bold), applying the color with `configurationWithPaletteColors`. Bring back the Claude logo loader for the `""` row (`NSImage::initWithData` of `include_bytes!("claude.svg")`).
- [ ] **Step 3:** Toolbar (`our_toolbar_item`):
  - Map `stop`, `restart`/`restart.container`, `task`, `start`, `newterm`, `refresh`, `pull`, `push` and `float` to their `Toolbar:` and `Task: claude` rows.
  - Map `build` to `Task: worker` and `test` to `Task: test`.
  - Pass `Some(GREEN)` for `start` and `Some(RED)` for `stop`.
  - Remove `arrange` from `our_toolbar_item` and from `our_toolbar_ids()` (not from the Native page's `toolbar_ids()`).
- [ ] **Step 4:** Rail uses `Rail: {title}`. In #4, New terminal uses `Button: New terminal` and Start uses `Button: Start task` with `Some(WHITE)`. Open window and Measure now keep their SF Symbols (`macwindow`, `ruler`); they are spike controls, not demo icons.
- [ ] **Step 5:** #3 loops over `DEMO_ICONS.chunks(9)`, giving 3 rows. Only colored rows get a gray inactive copy. Today that is just Stop; the claude logo stays as it is.
- [ ] **Step 6:** Update the #3 note text: "Every icon the demo has, as a bold SF Symbol (claude is the real Claude logo), in a glass button the size macOS gives the claude toolbar item."
- [ ] **Step 7:** Run `cd spikes && cargo fmt -p liquid-glass && cargo clippy --target aarch64-apple-darwin -p liquid-glass`. Expect no warnings, and no unused `white_symbol`, `colored_symbol` or `NSData`, or remove whatever is unused.

### Task 3: Keep the true shape at 20 pt, and check it

The stretched arrows and restart came from `fit_icon`. It redraws the symbol into a rect taken from `image.size()`. A symbol image's size includes padding that is not the glyph's own shape, so the glyph can come out a different shape. This is a hypothesis; Step 4 checks it on the Mac.

**Files:**
- Modify: `spikes/liquid-glass/src/main.rs`
- Modify: `spikes/mac-steps.sh`

**Interfaces:**
- Produces: `fn ink_aspect(image: &NSImage) -> Option<f64>`. It draws the image into an `NSBitmapImageRep` at 4× and returns the width/height of the box around the pixels whose alpha is above 0.
- Changes: `drawn_text` output becomes `"{w}×{h} shape {ok|off}"`, where `ok` means the fitted image's ink aspect is within 3 % of the same symbol drawn unscaled at its native point size.

- [ ] **Step 1:** Add `ink_aspect`. Keep the unscaled source image beside each fitted one: store it in `icon_sizes` as a third field, `Retained<NSImage>`. `measure_icons` can then compare the two.
- [ ] **Step 2:** Change `sizes()` in `mac-steps.sh` so a value is bad if the longer side is not 20, the shorter side is 0 or less, or the value contains `shape off`. Set `want=46`: 25 in #3, 4 in the rail, Measure now, New terminal, Start, Open window and 12 toolbar items (Arrange is gone, so 13 becomes 12). Update the count comment.
- [ ] **Step 3:** Run the loop with `echo build > spikes/build/verdict`, then watch with the Monitor on `spikes/watch.sh`. Expect: if the hypothesis holds, the arrows and restart read `shape off`.
- [ ] **Step 4:** Fix `fit_icon` so the glyph keeps its shape. First choice: build the symbol at the point size that makes its longer side 20 (native point size × 20 / native longer side, then rebuild the configuration). After that, `fit_icon` only fixes sub-point rounding, and it draws aspect-fit, centered, into the 20 pt box. On a FAIL, write `spikes/build/retry`, never a new run.
- [ ] **Step 5:** Expect `icons: 46 of 46 in each of 5 reads`, every value `20×… shape ok`, and the inactive window captured. After the run reaches the end, do one final full rerun.

### Task 4: Docs

**Files:**
- Modify: `spikes/README.md`

- [ ] **Step 1:** Update `spikes/README.md` to match:
  - the loop's 46 icons and the shape check;
  - the toolbar line: no Arrange, Start solid green, Stop red, Build and Test as gearshape and flask;
  - the parts intro: bold SF Symbols, 20 pt and the true shape;
  - the #3 text: 25 icons in 3 rows, only Stop turning gray;
  - the #4 text: the plus icon and the white play.
- [ ] **Step 2:** Ask Siam to look at #3 and the toolbar against the demo for anything the test can't judge.
- [ ] **Step 3:** Commit only when Siam asks, on `v2-m0-glass-spike`, without `.claude/settings.json`.
