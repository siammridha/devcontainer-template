# Memory log

The goal and the loop are in `MEMORY_PROMPT.md`. Readings are the Mac memory steps (`memory` in `build/only` for v2; the v1 test runs the same steps). Footprint is macOS `footprint`, in MB.

## Baseline

Readings: M4 gate = "Lookout uses under 70 MB" (two project windows, three file windows). One window = "one project window uses under 40 MB". Burst = "no lasting memory growth after the burst". Budget 5 = "two project windows and three file windows use under 70 MB". Peak = vmmap's "Physical footprint (peak)" at the M4 gate.

| Run | App | M4 gate | Heap (All zones) | Peak footprint | One window | Burst | Budget 5 | Highest memory in the run |
|---|---|---|---|---|---|---|---|---|
| v2 base 1 | v2 `main` 67aae38 | 75 MB | 34.8 MB | 122.7 MB | 44 MB | 44 → 44 MB | 67 MB | 119 MB, the Terminal bar has Edit tasks.toml |
| v2 base 2 | v2 `main` 67aae38 | 72 MB | 34.7 MB | 121.5 MB | 43 MB | 43 → 43 MB | 62 MB | 120 MB, devcontainer.json opened in a file window |
| v2 base 3 | v2 `main` 67aae38 | 73 MB | 34.7 MB | 126.4 MB | 43 MB | 43 → 43 MB | 65 MB | 119 MB, the Terminal bar has Edit tasks.toml |
| **v2 baseline (median)** | | **73 MB** | **34.7 MB** | **122.7 MB** | **43 MB** | **43 MB** | **65 MB** | **119 MB** |
| v1 1 | `v1-test/Lookout.app` | 78 MB | 30.8 MB | 118.7 MB | | | | 116 MB, the Tasks bar has Edit tasks.toml |
| v1 2 | `v1-test/Lookout.app` | 63 MB | 30.8 MB | 113.2 MB | 35 MB | 35 → 35 MB | 55 MB | 111 MB, the Tasks bar has Edit tasks.toml |

v1 1 paused at its M4 gate at 22:34 and its later steps did not run. Its M4 gate reading (78 MB) is much higher than v1 2 (63 MB) with the same heap, so it was most likely skewed by the collision described below. v1 2 ran alone.

v1 2 at the M4 gate: malloc 39.7 MB dirty, 30.8 MB allocated, 10.9 MB fragmentation (27%); CoreAnimation 7.5 MB, CG Image 3.6 MB. So v2 holds about 4 MB more heap and about 7 MB more fragmentation than v1.

Note on v2 base 1: the v1 run started at 22:33 while v2 base 1 was paused at its M4 gate. v1's fresh start quits every process named Lookout, and both tests drive the process named Lookout, so v2's readings after 22:33 (one window, burst, budget 5) may have been taken with v1's Lookout open too. Only its M4 gate reading (22:24) is clean. From now on only one of the two tests runs at a time: the other is left paused or waiting for its verdict.

### Where the memory goes (v2 base 2)

At the M4 gate (72 MB): malloc heap 50.6 MB dirty, of which 34.7 MB is allocated and 17.6 MB is fragmentation (34%). The rest: CoreAnimation 6 MB, Untagged 4.3 MB, CG Image 3.7 MB, `__DATA`/`__DATA_DIRTY` 3.8 MB, malloc metadata 1.4 MB, graphics 1.4 MB. The largest heap class is "non-object" (Rust and C allocations): 16.6 MB in 116k blocks.

At one window (43 MB): malloc 25 MB dirty, "non-object" 12.5 MB in 72k blocks, CG Image 3.6 MB, Untagged 2.9 MB, CoreAnimation 2 MB.

Within a run, memory jumps by about 50 MB at a few steps and falls back at the next one: "the fixture container is running" (96 MB), "devcontainer.json opened in a file window" (117-120 MB), "the Terminal bar has Edit tasks.toml" (118-119 MB), "only the fixture window is open" (96 MB). The heap fragmentation at the M4 gate is what these jumps leave behind.

Spread between the v2 baseline runs: 72-75 MB at the M4 gate (3 MB), 43-44 MB at one window (1 MB), 62-67 MB at budget 5 (5 MB). A change is kept only if it saves more than that.

Target (50% below the median): M4 gate 36 MB or less, one window 21 MB or less, budget 5 32 MB or less.

See the last iteration for the total change against the v2 baseline.

## Iterations

### 1. Draw the Dock icon when asked (kept)

Cause: `dock_image` drew the 512 pt app icon into a bitmap and handed that to `setApplicationIconImage`. AppKit then kept the bitmap and made its own copy of it as a CGImage, about 1 MB each (the call stacks at one window show `dock_image → CGBitmapAllocateData` 1 MB and `NSBitmapImageRep CGImage → vm_allocate` 1 MB).

Change: the Dock icon is an `NSImage` with a drawing handler that runs the same drawing code as the in-window icon, so no bitmap of ours stays in memory.

| Run | M4 gate | one window | budget 5 | CG Image at one window |
|---|---|---|---|---|
| baseline (median) | 73 MB | 43 MB | 65 MB | 3600 KB |
| 1 | 72 MB | 42 MB | 65 MB | 2624 KB |
| 2 | 70 MB | 42 MB | 64 MB | 2624 KB |

The total saving (1-2 MB) is not bigger than the spread between baseline runs, so by the rule it would be reverted. It is kept because the CG Image category, which does not vary between runs, drops by the same 976 KB in both runs: the saving is real and only smaller than the noise of the total.

Total change against the v2 baseline: M4 gate 73 → 71 MB, one window 43 → 42 MB, budget 5 65 → 64.5 MB (medians of 2 runs).

### 2. Give free malloc pages back after a window closes (reverted)

Cause tested: the 16-18 MB of heap fragmentation at the M4 gate. The idea was that after a window closes, malloc keeps the freed pages.

Change: one second after the last window-close in a burst, Lookout called `malloc_zone_pressure_relief` to hand free pages back to the system.

| Run | M4 gate | one window | budget 5 | malloc fragmentation at M4 |
|---|---|---|---|---|
| baseline (median) | 73 MB | 43 MB | 65 MB | 17.6 MB |
| 1 | 75 MB | 42 MB | 61 MB | 16.5 MB (32%) |

The fragmentation did not move. The free space sits inside pages that still hold live blocks, so malloc has no whole page to give back. Reverted.

Total change against the v2 baseline: unchanged from iteration 1.

### 3. Build the icon theme into the app (kept)

Cause: at startup Lookout parsed `file-icons-icon-theme.json` (about 6,000 names) into three `HashMap<String, String>` and a `HashMap<String, Icon>`, and kept them for the life of the app in a `static OnceLock`. The M4 call stacks show `Theme::parse` holding 1.27 MB.

Change: `build-icons.rs` turns the theme into sorted tables in the binary at build time. A lookup is a binary search over those tables, so the theme is never parsed or held on the heap. The JSON is left out of the app bundle. The build script is not named `build.rs`, because the Tart VM's shared folder kept answering that `build.rs` does not exist (it had looked that name up before the file was made).

| Run | M4 gate | one window | budget 5 | heap blocks at M4 |
|---|---|---|---|---|
| baseline (median) | 73 MB | 43 MB | 65 MB | 276,966 |
| iteration 1 (median) | 71 MB | 42 MB | 64.5 MB | 277,163 |
| 1 | 69 MB | 42 MB | 56 MB | 258,983 |
| 2 | 73 MB | 42 MB | 60 MB | 258,924 |

Budget 5 drops by more than the spread between runs, and the heap holds about 18,500 fewer blocks at M4 in both runs.

Total change against the v2 baseline: M4 gate 73 → 71 MB, one window 43 → 42 MB, budget 5 65 → 58 MB (medians of 2 runs).

### 4. Load the icon fonts from their files (reverted)

Cause tested: Lookout read each woff2 font into a `Vec`, copied it into an `NSData` and handed that to CoreText, so the font bytes seemed to stay on the heap twice.

Change: `CTFontManagerCreateFontDescriptorsFromURL` with the font's file URL, so CoreText reads the file itself.

| Run | M4 gate | one window | budget 5 | CFData bytes at M4 |
|---|---|---|---|---|
| iteration 3 (median) | 71 MB | 42 MB | 58 MB | 1,889,600 |
| 1 | 68 MB | 41 MB | 59 MB | 1,889,600 |
| 2 | 72 MB | 42 MB | 55 MB | 1,889,600 |

The CFData held at M4 is the same to the byte, and the totals stay inside the spread. A woff2 font is compressed, so CoreText reads the whole file and keeps the decoded font (1.55 MB, `WOFF2CFDataOut::Write` in the M4 call stacks) either way. Reverted.

The same runs also took a `leaks` reading at each memory step: 2 to 4 blocks, 64 to 128 bytes. Closed windows are freed, so the memory at M4 is held by what is open.

Total change against the v2 baseline: unchanged from iteration 3.

### Run 14: where the heap grows (iteration 3 code, no change)

A memory run of iteration 3's code, with readings right after the M4 steps listed in `build/detail-at`. At the start, Lookout opened but showed no window for about an hour while the Mac sat idle with no one at it; the window opened at once on a retry once the Mac was in use again.

M4 gate 69 MB, one window 42 MB, budget 5 59 MB, leaks 2 to 4 blocks (128 bytes at most).

| Step | Footprint | Heap allocated | Malloc Small dirty |
|---|---|---|---|
| clicking devcontainer-lock.json opened its diff | 58 MB | 31.6 MB | 30.8 MB |
| devcontainer.json opened in a file window | 112 MB | 34.4 MB | 33.3 MB |
| marker, m4-new.rs and its file window each opened 30 pt … | 60 MB | 30.5 MB | 33.7 MB |
| m4-page.html, with a 15,000-character line, opens … | 64 MB | 34.8 MB | 35.7 MB |
| the Terminal bar has Edit tasks.toml | 115 MB | 35.8 MB | 36.5 MB |
| Edit tasks.toml opens tasks.toml in a file window | 67 MB | 37.2 MB | 37.1 MB |
| **the three sample files opened** | 82 MB | 42.9 MB | **47.5 MB** |
| two project windows are open | 70 MB | 37.8 MB | 50.6 MB |
| three file or diff windows are open | 69 MB | 37.6 MB | 50.6 MB |
| M4 gate | 69 MB | 35.7 MB | 50.2 MB |

Opening `samples/page.html`, `notes.md` and `main.rs` adds 10.4 MB of dirty small-heap pages, and they stay after those windows close: the heap's live bytes fall back by 5 MB, its dirty pages do not. Measured in the container with a counting allocator, coloring `page.html` makes 37,129 Rust blocks (5.6 MB at the peak) and 55,969 tree-sitter C blocks (3.5 MB at the peak), and `main.rs` 5,981 and 19,545 (3.6 MB); all but the final spans are freed when coloring ends. These short-lived blocks share pages with AppKit's long-lived ones, so the pages can't be given back after they are freed.

### 5. Color code in its own malloc zone (reverted)

Cause tested: coloring makes many short-lived blocks (run 14) among AppKit's long-lived ones, so its freed pages can't be given back.

Change: a global allocator that sends Rust's blocks to a separate malloc zone while `syntax::highlight` colors a file, with tree-sitter's C allocations sent there too (`ts_set_allocator`), and `malloc_zone_pressure_relief` on that zone when coloring ends.

Tests: `cargo nextest run` 169 passed; the macOS code type-checked with `rustc --target aarch64-apple-darwin`.

| Run | M4 gate | one window | budget 5 | heap at M4 |
|---|---|---|---|---|
| iteration 3 (median) | 71 MB | 42 MB | 58 MB | |
| 15 | 70 MB | 42 MB | 63 MB | 34.0 MB |
| 16 | 70 MB | 43 MB | 62 MB | 33.9 MB |
| median | 70 MB | 42.5 MB | 62.5 MB | |

The zone table (run 16) shows the coloring blocks did go to the new zone, and it held none once a file was colored, yet it kept 2.1 to 6.8 MB of empty pages dirty (2.7 MB at M4): the release call did not give them back. The default zone's fragmentation still went from 5.9 to 11.4 MB when the three sample windows closed, so most of the gaps come from what the windows themselves hold, not from coloring. No gain, and the empty zone costs memory. Reverted.

macOS malloc keeps freed pages until the system is short of memory; WebKit calls `malloc_zone_pressure_relief` from its memory pressure handler for this reason (WebKit bug 129908). That points at the next change.

Total change against the v2 baseline: unchanged from iteration 3.

### 6. Give free malloc pages back after a window closes (reverted)

Cause tested: macOS malloc keeps the pages a closed window freed until the system runs short of memory (WebKit calls `malloc_zone_pressure_relief` from its memory pressure handler for this reason), so they still count in Lookout's footprint.

Change: one second after a project, file or terminal window closed, `malloc_zone_pressure_relief(NULL, 0)` on a utility queue.

Tests: `cargo nextest run` 169 passed; the function type-checked for `aarch64-apple-darwin`.

| Run | M4 gate | one window | budget 5 |
|---|---|---|---|
| iteration 3 (median) | 71 MB | 42 MB | 58 MB |
| 17 | 69 MB | 43 MB | 60 MB |
| 18 | 68 MB | 42 MB | 58 MB |
| median | 68.5 MB | 42.5 MB | 59 MB |

At the M4 gate the default zone's dirty plus swapped pages were 44.2 MB (run 17), against 43.5 MB in run 16 without the change, and its free space inside used pages stayed at 12.3 MB. The call can only give back pages with nothing live on them; the gaps sit in pages that still hold live blocks. The 2.5 MB drop on M4 is within the 3 MB spread and the other two gates did not move. Reverted.

The heap at the M4 gate holds 97,345 blocks with no class (16.3 MB of 36 MB), the biggest part by far. The next step is to find whose they are.

Total change against the v2 baseline: unchanged from iteration 3.

### Runs 19 to 21: call stacks at each gate (no change)

Runs 19 and 21 ran the memory steps with `MallocStackLogging` (`build/stacks`), which inflates every reading, so their numbers only compare with each other. Run 20 tried an sRGB color space on every window: the ColorSync tables stayed at 4.74 MB (4.76 MB without it), so it was reverted.

At one window (run 19) the accelerated drawing queue held about 6 MB: `CA::CG::Queue`, `AccelRenderer`, `new_metal_context` and 55 AGX render contexts of about 43 KB each. Every view that draws in `drawRect:` gets a backing store and a CGDisplayList, and on macOS 26 Core Animation replays that list through Metal. The JUCE fix for the same cost (github.com/Minimal-Audio/JUCE/pull/48) is `wantsUpdateLayer` with `updateLayer`.

### 7. Plain fills set their layer instead of drawing (kept)

Cause: Panel, FlatButton, RowControl and ListRow only fill a rounded rectangle, but they did it in `drawRect:`, so each one got a backing store and a display list replayed through Metal.

Change: these four views return true from `wantsUpdateLayer`, and `updateLayer` sets the layer's background color, border and corner radius (`style::rounded`). The look is the same; the look checks in the full runs pass.

Tests: `cargo nextest run` 169 passed; the macOS calls type-checked for `aarch64-apple-darwin`.

| Run | M4 gate | one window | budget 5 |
|---|---|---|---|
| iteration 3 (median) | 71 MB | 42 MB | 58 MB |
| 22 | 63 MB | 37 MB | 49 MB |
| 23 | 62 MB | 38 MB | 49 MB |
| median | 62.5 MB | 37.5 MB | 49 MB |

Run 21 (call stacks, this change) against run 19: `CA::CG::Queue` went to 0, IOAccelerator graphics from 944 KB to 16 KB, and malloc at one window from 23.8 to 21.1 MB.

Full runs: run 24 paused on "Files view open: no idle wakeups" (8 wakeups in 10 s, 0.0% CPU). A `sample` of 10 s found every thread blocked. A retry of that check read the same old sample, so `idle_sample` now clears the sample after the wakeups check uses it, and a retry samples again; the fresh sample also read 8. To compare, a retry rebuilt the app without this change and reopened it: 0 wakeups, but the reopen did not bring back the shell-1 terminal window that was open before, and the rest of run 24 ran the old build. Run 25 (full, this change, shell-1 open) read 0 wakeups in the Files view and at every other idle step, so the 8 wakeups were a state of run 24, not of this change. Run 25's FAILs: "double-click selects a word" (it copied nothing; the retry passed with no change, and run 24 passed it) and the M4 gate in a full run (77 MB). 347 checks passed.

Total change against the v2 baseline: M4 gate 73 → 62.5 MB, one window 43 → 37.5 MB, budget 5 65 → 49 MB (medians of 2 runs).

### 8. No cached snapshot of the Dock icon (reverted)

Cause: run 21's call stacks show two 512 × 512 bitmaps of 1 MB each from `setApplicationIconImage`: one is AppKit's own copy, and one is a snapshot (`NSCGImageSnapshotRep`) cached on Lookout's drawing-handler image.

Change: `setCacheMode(NSImageCacheMode::Never)` on the Dock image.

| Run | M4 gate | one window | budget 5 |
|---|---|---|---|
| 26 | 75 MB | 39 MB | 54 MB |

CG Image at one window stayed at 2624 KB, the same as run 23, so the snapshot is still made. Reverted.

The M4 gate's 75 MB is not from this change: live heap at the gate is 32.1 MB in both run 23 and run 26, but malloc kept 24.3 MB of freed blocks in its dirty pages in run 26, against 15.2 MB in run 23. Freed memory that malloc keeps is the main spread of the M4 gate.

### 9. Hand freed malloc pages back after each background job (reverted)

Change: `malloc_zone_pressure_relief(NULL, 0)` on the main queue after each `in_background` job is done.

| Run | M4 gate | one window | budget 5 |
|---|---|---|---|
| 27 | 75 MB | 39 MB | 54 MB |

Freed space in malloc's dirty pages at the gate stayed at 24.2 MB. The free space is spread across pages that still hold live blocks, so malloc has no whole free pages to hand back. Reverted.

Why the pages hold live blocks, measured in the container with a counting allocator: highlighting `samples/page.html` (1,171 lines, 135 KB) makes 38,279 blocks and peaks 5.6 MB above what it keeps. arborium returns 32,780 spans, each with its own small string for the capture name, and Lookout frees them after painting. Right after, Lookout makes what it keeps: one block per line of spans (2,221 blocks) and one string per line of text (1,171), which land in the holes the spans left and keep those pages from being handed back.

### 10. One list of spans and one text per file window (reverted)

Change: a file window kept one `String` and one `Vec` of spans per line. It now keeps the whole text with each line's range, and every line's spans in one list with each line's end.

| Run | M4 gate | one window | budget 5 |
|---|---|---|---|
| 28 | 74 MB | 38 MB | 54 MB |
| 30 | 62 MB | 38 MB | 49 MB |

No drop beyond the spread against iteration 7 (62.5 / 37.5 / 49). Reverted.

Run 28 at the M4 gate: live heap is 29.5 MB and malloc keeps 20.3 MB of freed space in the default zone (41%). Run 29 (call stacks, this change): of the live heap, Lookout's own Rust data is small; each file window's `NSWindow` and first layout take about 0.6 MB. The Files list keeps its icon fonts for the session: 545 KB of font bytes copied into `NSData` and 1.6 MB that CoreText makes when it unpacks the woff2 files. Drawing code rows keeps CoreText lines in the layers' display lists (2.2 MB at "the three sample files opened"). Color conversion caches hold 3.6 MB, half from drawn glyphs and half from glass backdrops. Apple's xzone malloc document says freed memory goes back to the system only as whole 16 KB pages, so a page with one live block stays dirty.

### 11. Icon fonts read from their files (reverted)

Change: the Files list made its icon fonts from an `NSData` copy of each font file. It now asks CoreText for the font by the file's URL.

| Run | M4 gate | one window | budget 5 |
|---|---|---|---|
| 32 | 61 MB | 38 MB | 52 MB |
| 33 | 61 MB | 38 MB | 49 MB |

No drop beyond the spread against iteration 7 (62.5 / 37.5 / 49). Reverted.

Run 31 (call stacks, iteration 7 code) at one window: 21 MB of heap and VM allocations. ColorSync holds 4.6 MB, mostly 15 blocks of 272 KB each: tone curve tables of color transforms, made when glyphs are drawn, when glass backdrop colors are sent to the render server, and when Core Animation checks a color space's gamma. AttributeGraph (SwiftUI inside the glass views) holds 4.4 MB, and HIToolbox maps 1.6 MB of keyboard layout data.

### 12. Every window in sRGB (reverted)

Change: each window set its color space to sRGB, so that sRGB colors need no conversion.

| Run | M4 gate | one window | budget 5 |
|---|---|---|---|
| 34 | 72 MB | 38 MB | 54 MB |
| 35 | 70 MB | 39 MB | 54 MB |

No drop. Reverted.

### 13. malloc gives freed pages back at once (kept)

Change: the app's `Info.plist` sets `MallocSpaceEfficient=1` in `LSEnvironment`, so macOS starts Lookout with it. libmalloc reads it before it sets up xzone malloc. xzone then uses one slot set instead of one per CPU cluster, has no deferred reclaim and no per-thread batches, and gives a freed segment back to the system at once.

| Run | M4 gate | one window | budget 5 |
|---|---|---|---|
| 36 | 53 MB | 28 MB | 43 MB |
| 37 | 53 MB | 28 MB | 46 MB |
| 38 | 55 MB | 28 MB | 43 MB |
| **median** | **53 MB** | **28 MB** | **43 MB** |

A drop of 9.5 / 9.5 / 6 MB against iteration 7 (62.5 / 37.5 / 49). Free space kept in the default zone fell from about 40% to 0–2%. Highest memory in a run fell to 53–55 MB.

Full run 39 (all steps, this change): every check passed.

Run 37 paused on "two project windows and three file windows: no idle wakeups": 1, then 2, 2 and 2 wakeups in 10 s at 0.0% CPU. A 10 s `sample` found all three threads blocked the whole time (main, event thread, one parked worker thread). Lookout logged nothing while idle, no file in either fixture changed, no git ran, and the system had 51% memory free. Runs 36 and 38 of this build read 0 at every idle step, and so did 26 earlier runs; run 31 (iteration 7 code) read 1 at the same step. So, as in run 24, it was a state of that app instance, not of this change.

### 14. malloc with one magazine (reverted)

Change: `MallocMaxMagazines=1` added next to `MallocSpaceEfficient=1`. xzone then also uses one type-isolation bucket instead of several.

| Run | M4 gate | one window | budget 5 |
|---|---|---|---|
| 40 | 55 MB | 31 MB | 41 MB |
| 41 | 54 MB | 33 MB | 41 MB |

One window went up 3–5 MB against iteration 13, M4 up 1–2 MB, budget 5 down 2 MB. No clear drop, and it weakens a heap hardening. Reverted.

### 15. Drop unused system libraries at link time (reverted)

Cause tested: `objc2-app-kit`'s default features link CloudKit, CoreData, CoreImage and others that Lookout never calls, and each loaded library adds its own dirty `__DATA` pages.

Change: the build script passes `-Wl,-dead_strip_dylibs` for macOS. The built binary then loads 6 libraries instead of 15 (CloudKit and CoreData gone).

| Run | M4 gate | one window | budget 5 |
|---|---|---|---|
| 42 | 54 MB | 30 MB | 43 MB |
| 43 | 57 MB | 34 MB | 42 MB |

No drop against iteration 13 (53 / 28 / 43). AppKit loads the same frameworks itself. Reverted.

### 16. Draw the Dock icon at 256 pt (kept)

Cause: `setApplicationIconImage` got a 512 pt drawing-handler image. AppKit keeps two bitmaps of it (a snapshot of the drawing and its own copy), each 1 MB at 512 × 512.

Change: `dock_image()` draws at 256 pt. That still covers the Dock's largest tile (128 pt) at 2x.

| Run | M4 gate | one window | budget 5 |
|---|---|---|---|
| 44 | 54 MB | 32 MB | 41 MB |
| 45 | 53 MB | 32 MB | 41 MB |

CG Image at one window fell from 2,624 KB to about 960–1,088 KB in both runs, and budget 5 fell from 43 to 41 MB. One window has read 30–34 MB in every run since iteration 13, with or without a change, so its 32 is within that spread.

Full run 46 (all steps, this change): every check passed except "file windows open: no idle wakeups", which read 5. That was a test bug: without `-c d`, `top` shows idle wakeups as a total since Lookout started, so a one-time timer that fired during earlier steps failed every later idle check. With `-c d` the same paused app read 0 over 10 s and passed. This also explains the idle wakeup failures in runs 24 and 37.

Total against the baseline (73 / 43 / 65): 53.5 / 32 / 41 MB, a drop of 27% / 26% / 37%.

### 17. Every window in sRGB (reverted)

Cause tested: about 4.6 MB at one window is ColorSync converters from Lookout's sRGB colors to the display's color space, made when layers and glyphs are drawn.

Change: each window got `setColorSpace(sRGB)` right after it was made, so drawing would need no converter and WindowServer would match to the display.

| Run | M4 gate | one window | budget 5 |
|---|---|---|---|
| 47 | 53 MB | 33 MB | 43 MB |
| 48 | 53 MB | 33 MB | 41 MB |

No drop against iteration 16 (53.5 / 32 / 41), and Malloc Small, CoreAnimation and CG Image at one window stayed the same. Reverted.

### Run 49: call stacks at each gate (no change)

Stack logging run, readings not counted. At one window the live heap is 23 MB with logging. The biggest parts: drawing and layout during Core Animation commits 9.2 MB, of which ColorSync converters for glyphs 1.7 MB and for glass backdrop layers 1.7 MB; SwiftUI state behind the glass views 2.9 MB; symbol images 2 MB. At the M4 gate the Files list rows hold 4.1 MB, of which 1.4 MB is a layout engine the table makes for each row.

Without logging, the heap at one window is the same in every run (about 20.6 MB, "All zones"). The one-window reading moves between 27 and 33 MB only by how many freed malloc pages macOS has marked reclaimable when it is read.

### 18. Files list rows placed by frame, not constraints (reverted)

Cause tested: each Files row had Auto Layout constraints, and the table gave each row its own layout engine (`_tryToEncapsulateSubtreeLayout`).

Change: `FileCell` placed its labels in `setFrameSize:`, with no constraints.

| Run | M4 gate | one window | budget 5 |
|---|---|---|---|
| 51 | 54 MB | 30 MB | 41 MB |
| 52 | 54 MB | 28 MB | 41 MB |

The heap at the M4 gate stayed at 33.5–33.6 MB, as before. The table makes the row engines whether or not the row has constraints. Reverted.

### 19. One glass container per window (reverted)

Cause tested: each glass view had its own SwiftUI host. At one window the SwiftUI state behind glass is about 2.9 MB.

Change: each window's content was put inside one `NSGlassEffectContainerView`, so its glass views could share one host.

| Run | M4 gate | one window | budget 5 |
|---|---|---|---|
| 53 | 54 MB | 28 MB | 41 MB |
| 54 | 53 MB | 31 MB | 41 MB |

Glass containers at the M4 gate fell from 12 to 7, but the heap at one window fell only from 20.65 to 20.58 MB, and the M4 heap stayed at 33.7 MB. Reverted.

### 20. Glass buttons skip SwiftUI sizing (reverted)

Cause tested: at one window, glass buttons asking their cell for a size kept about 1.2 MB of SwiftUI layout state; `glass_text_button`'s `sizeToFit` was 733 KB of it.

Change: `GlassButton` reported no intrinsic size, since each one has fixed size constraints, and `glass_text_button` measured its width on a throwaway copy inside an autorelease pool.

| Run | M4 gate | one window | budget 5 |
|---|---|---|---|
| 55 | 53 MB | 31 MB | 41 MB |
| 56 | 52 MB | 27 MB | 41 MB |

The heap did not move: 20.64 MB at one window, 30.13 to 30.15 MB at budget 5, 33.6 to 33.8 MB at the M4 gate. The SwiftUI layout is built when the button draws anyway, so sizing only decided where it was counted. Reverted.

### 21. Status dots without their own glass (kept)

Cause: each 8–9 pt status dot had its own `NSGlassEffectView` over its color, and each glass view keeps its own SwiftUI state.

Change: `status_dot` fills its color circle with no glass view on top. Pills keep their glass. The look changes slightly: the dots lose the faint clear-glass sheen. This is needed for the memory drop, and nothing the user can do changes.

| Run | M4 gate | one window | budget 5 |
|---|---|---|---|
| 57 | 53 MB | 26 MB | 42 MB |
| 58 | 54 MB | 26 MB | 41 MB |

The heap fell about 0.4 MB at every gate, the same in both runs: one window 20.64 → 20.23 MB, budget 5 30.15 → 29.71 MB, M4 gate 33.6 → 33.19 MB.

Run 58 paused on "no lasting memory growth after the burst": footprint 26 → 33 MB, heap 20.22 → 20.32 MB. Full run 59 read 26 → 31 MB, heap 20.25 → 20.33 MB. The footprint after the burst is the same 31–33 MB as before this change; the check fails because the reading before the burst is now lower. It is memory only.

Full run 59 (all steps, this change): 337 passed. FAILs besides the burst check:
- "the Dock icon is purple to pink": the Dock sat below the second display, off screen. The test now moves the pointer to the bottom of the main display first and waits until the Dock icon is on it. The retry passed.
- "file windows open: no idle wakeups": 1 wakeup in 10 s at 0.0% CPU. The retry, with no change, read 0.
Highest memory in the run: 107 MB (run 39: 109 MB).

Total change against the v2 baseline (73 / 43 / 65): about 53.5 / 26 / 41.5 MB (medians of 2 runs).

### 22. Files list cells set their layer instead of drawing (reverted)

Cause tested: `FileCell` (one per Files or Changes row) still filled its selection and hover color in `drawRect:`, which gives each cell a backing store, as iteration 7 found for other plain fills.

Change: `FileCell` returned true from `wantsUpdateLayer` and set its layer color in `updateLayer`.

| Run | M4 gate | one window | budget 5 |
|---|---|---|---|
| 60 | 54 MB | 26 MB | 43 MB |
| 61 | 51 MB | 32 MB | 41 MB |

The heap did not move (M4 33.17–33.19 MB, one window 20.24–20.26 MB, budget 5 29.70–29.72 MB), and CoreAnimation memory changed by one region (16 KB). The Files list shows few rows at the gates. Reverted.

Why the burst check fails at times: right before the burst at one window, malloc held 13 MB dirty and 10 MB it had already marked reclaimable (run 60). Right after, it held 19 MB dirty and 2 MB reclaimable, while the heap grew only 0.08 MB. The burst reuses pages malloc had marked reclaimable and frees them again without marking them. When one window starts at 32–33 MB (run 61), nothing was marked, and the burst passes at 33 → 33 MB.

### 23. Malloc pressure relief after each background job (reverted)

Cause tested: after the burst, pages that malloc had marked reclaimable stay dirty (iteration 22). Iteration 9 tried pressure relief before `MallocSpaceEfficient` (iteration 13) changed the allocator, so it was measured again.

Change: `in_background` called `malloc_zone_pressure_relief(NULL, 0)` on the main thread after each job's result was applied.

| Run | M4 gate | one window | budget 5 | burst |
|---|---|---|---|---|
| 62 | 53 MB | 26 MB | 43 MB | 26 → 32 MB |
| 63 | 55 MB | 28 MB | 41 MB | 28 → 33 MB |

The heap did not move (M4 33.0–33.2 MB, one window 20.2 MB, budget 5 29.7 MB). In run 63 the reclaimable malloc pages fell from 8.5 MB to 0.3 MB across the burst, the same as without the change. Reverted.

Why: xzone malloc (the allocator macOS uses now) has no pressure relief of its own; its zone points `pressure_relief` at a fallback. It marks freed small blocks reclaimable only in chunks that are not the ones it is allocating from, and frees tiny chunks only when they are empty.

### 24. Symbol icons kept only as bitmaps (reverted)

Cause tested: `fit_icon` kept each SF Symbol image alive inside its drawing block, and run 49 put about 2.9 MB of the heap under symbol images, most of it parsed SVG data.

Change: `fit_icon` drew the symbol once into a 1x and a 2x bitmap and kept only those.

| Run | M4 gate | one window | budget 5 |
|---|---|---|---|
| 64 | 53 MB | 31 MB | 41 MB |
| 65 | 53 MB | 31 MB | 41 MB |

The heap fell only 0.1 MB at one window (20.09–20.15 MB) and not at all at the M4 gate (33.17 MB) or budget 5 (29.70 MB). The SVG objects stayed at about 2,900. The call stacks show why: the SVG document is loaded by `_CUIThemeVectorGlyphRendition svgDocument` when the symbol is first made, and CoreUI keeps that rendition in its own cache whether or not Lookout keeps the image. Reverted.

Both runs passed the burst check (31 → 33 MB), because one window read 31 MB before it.

### 25. Buttons inside a glass icon group without their own glass (kept)

Cause: each button in a glass icon group (Files actions, Ports Copy URL and Open in browser, a file window's Open file) had a glass bezel of its own on top of the group's glass. A glass bezel runs its own SwiftUI graph, and those graphs keep heap state and AttributeGraph tables (the "Untagged" memory, about 4 MB at the M4 gate).

Change: `glass_icon_group` makes its buttons borderless, the way `glass_segment` already does for its parts. The group keeps its glass. The look changes slightly: a button in a group no longer shows its own glass capsule inside the group's. This is needed for the memory drop, and nothing the user can do changes.

| Run | M4 gate | one window | budget 5 |
|---|---|---|---|
| 66 | 50 MB | 27 MB | 41 MB |
| 67 | 52 MB | 31 MB | 40 MB |

The heap fell about 0.6 MB at the M4 gate (33.17 → 32.56–32.57 MB) and at budget 5 (29.70 → 29.05–29.06 MB), the same in both runs, and Untagged memory fell about 0.35 MB at the M4 gate. One window did not change (20.24–20.26 MB): no button group is built there.

Full run 68 (all steps, this change): 348 passed, no FAIL. The burst check passed (32 → 33 MB). Highest memory in the run: 107 MB.

Total change against the v2 baseline (73 / 43 / 65): about 51 / 29 / 40.5 MB (medians of 2 runs).

### 26. The rail's selection mark drawn instead of glass (kept, later reverted)

Cause: a stack-logged run (69) showed that each glass view and each glass-bezel button keeps its own SwiftUI graph (about 0.3 MB or more each under stack logging). The rail's selection mark was a second `NSGlassEffectView` inside the rail's glass.

Change: the mark is now a drawn view (`selection_mark`, the same one the Inline / Side by side switch uses for its selected part), with the rail's 8 pt corner radius. It still slides to the selected view. The look changes slightly: the mark is a light rounded shape on the rail's glass, not a second glass shape.

| Run | M4 gate | one window | budget 5 |
|---|---|---|---|
| 70 | 49 MB | 26 MB | 40 MB |
| 71 | 49 MB | 26 MB | 41 MB |

The heap fell at every gate, the same in both runs: M4 32.56 → 32.18 MB, one window 20.25 → 20.05 MB, budget 5 29.06 → 28.67 MB. Run 70 paused on the burst check (26 → 31 MB), the same memory-only FAIL as runs 62 and 63; run 71 passed it.

Full run 72 (all steps, this change): 348 passed, no FAIL.

Total change against the v2 baseline (73 / 43 / 65): about 49 / 26 / 40.5 MB (medians of 2 runs), that is −33% / −40% / −38%.

Run 73 (a third memory run of this change): 53 / 31 / 41 MB, heap 32.18 / 20.05 / 28.69 MB, the same heap as runs 70 and 71. The memory step now also logs the live windows by class (`wn|` lines in `build/results.txt`, from the saved `build/heap.txt`). They show the closed Projects window is freed: no `LookoutProjectsWindow` is left at any gate. The about 2 MB charged to it is one-time framework setup paid by the first window, not a leak.

### 27. Buttons drawn as capsules instead of glass bezels (kept, later reverted)

Cause: on macOS 26 a glass-bezel `NSButton` is drawn by a SwiftUI hosting view, so each one keeps its own SwiftUI graph (run 69; see [Apple forum 807274](https://developer.apple.com/forums/thread/807274), where the button shows as `_NSCoreHostingView<AppKitButton>`).

Change: `glass_button` makes a borderless button and draws the capsule on its own layer: white at 14% with a white 18% border, 18 pt radius; Primary (Start) is filled blue and keeps its white title. Text buttons get 32 pt more width, as the bezel's padding. Buttons inside a glass icon group stay without a capsule, on the group's glass. The look changes slightly: the capsule is a drawn shape, not glass. A new check, "Start is a blue button", reads the Start button's color on screen.

| Run | M4 gate | one window | budget 5 |
|---|---|---|---|
| 74 | 50 MB | 24 MB | 40 MB |
| 75 | 50 MB | 24 MB | 40 MB |

Heap, the same in both runs: M4 32.18 → 32.04 MB, one window 20.05 → 19.39 MB, budget 5 28.69 → 29.27 MB. The budget 5 heap rose in large non-object blocks (fewer blocks, larger in all), but its footprint did not rise (40 MB against 40–41 MB). One window fell 2 MB or more in footprint (24 against 26–31 MB). Run 74 paused on the burst check (memory only).

Full run 76 (all steps, this change): 349 passed, no FAIL.

Total change against the v2 baseline (73 / 43 / 65): about 50 / 24 / 40 MB (medians of 2 runs), that is −32% / −44% / −38%.

### Iterations 26 and 27 reverted

The user asked to bring back the glass buttons and the rail's glass selection mark: both changes changed the look, and about 2 MB was not worth it. The code is back to iteration 25, so the totals are those of iteration 25: about 51 / 29 / 40.5 MB (medians of 2 runs) against 73 / 43 / 65. Lesson: do not replace Liquid Glass with drawn shapes, even when the look is close.

### 28. Each code line as the table's row view (reverted)

Idea: a stack-logged run showed each table row gets two layout engines, one for the row view and one for the cell view. Making `CodeRow` the `NSTableRowView` (from `tableView:rowViewForRow:`, with no cell view) would leave one, about 0.6 MB at the file-window gates.

Result: the code lines vanished from accessibility. The table shows each row as an `AXCell` of its own, with the label but no text (run 78). Giving the table its row views as its accessibility children took the table itself out of the tree (run 79). The test reads every code line through accessibility, so this was reverted before any memory reading.

### Runs 80 and 81: glass buttons and the rail's glass mark back (iteration 25 code)

| Run | M4 gate | one window | budget 5 |
|---|---|---|---|
| 80 | 52 MB | 32 MB | 42 MB |
| 81 | 53 MB | 34 MB | 43 MB |

Run 81 paused once on "one project window: idle CPU is 0.0%" (top read 0.1%, no child processes, no git); the retry passed. Its heap after that retry was 2 MB higher at one window and budget 5, so only its M4 gate heap (32.62 MB, run 80 32.65 MB) is comparable.

### 29. Syntax spans stored in less memory (reverted)

Cause tested: at the M4 gate the file windows' syntax spans held about 0.8 MB (run 69 call stacks): 32 bytes per span, and each line's list grown by doubling.

Change: a span's range became `Range<u16>` (16 bytes per span), and each line's list and the list of lines were shrunk to fit.

| Run | M4 gate | one window | budget 5 |
|---|---|---|---|
| 82 | 53 MB | 35 MB | 42 MB |
| 83 | 53 MB | 35 MB | 44 MB |

Footprint did not drop. In both runs the heap held a new block of about 8.4 MB from the first reading on, counted as allocated but never written, so it did not show in the footprint. Without that block, the heap was about 1 MB lower while file windows were open. Reverted.
