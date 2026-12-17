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
