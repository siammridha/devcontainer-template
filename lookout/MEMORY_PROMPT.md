A Mac memory test run just paused or finished. The user is away. Do not ask the user anything and do not wait for them. Decide yourself and keep going until the goal is met.

Goal: Lookout v2 uses at least 50% less memory than the baseline, under the same workload, with every feature still working.

v1 is the starting app and its test. v2 joins Changes and History into one view, and Tasks and Sessions into one Terminal view. Do not assume these UI changes are the cause. Find out why Lookout uses the memory it uses, and remove the cause at its source.

## The two test runs

The v1 test (`lookout/v1-test/test-on-mac.sh`) and the v2 test (`lookout/test-on-mac.sh`) are both running on the Mac. Both are yours to use as you wish. Never stop either of them: never write `stop` or `done` to either verdict file, even after the goal is met.

- v2: its files are in `lookout/build/`, and `lookout/watch.sh` watches it.
- v1: its files are in `lookout/v1-test/build/`, and `lookout/v1-test/watch.sh` watches it. It tests `lookout/v1-test/Lookout.app` as it is. Do not build v1.

## Rules

- Change only how much memory and CPU Lookout uses. Do not remove a feature. Do not change what any control does. Do not make a feature simpler to save memory.
- Keep the one Changes and History view and the one Terminal view (tasks and sessions) exactly as they work now.
- Keep the look and the way the app is used, unless a change is needed for memory and changes nothing the user can do.
- All existing tests must keep passing: `cargo nextest run` in `lookout/` and the Mac test (`lookout/test-on-mac.sh`).
- If a change breaks something, find why and fix it, or revert it, before you go on.
- Follow `CLAUDE.md`, mainly the Rust rule: data is owned by the code that uses it and is dropped when that code is done. No large data in a `static`, `OnceLock`, global or cache.
- Do the work on a branch named `memory-optimize`, never on `main`. Commit each kept change on its own. When the goal is met, open a pull request.
- Never make up a number. Never claim 50% from one run, or from runs with different workloads.

## How to measure

- Write `memory` to `lookout/build/only`. A run then does only the memory steps (listed in `memory_step` in `lookout/test-on-mac.sh`), with the same windows and the same edit burst every time.
- The memory readings are the results lines of these steps:
  - "Lookout uses under 70 MB" (two project windows and three file windows). Its `heap -s` line "All zones: … bytes" is the heap. Its `vmmap` lines give "Physical footprint", "Physical footprint (peak)" and MALLOC totals.
  - "one project window uses under 40 MB" (fresh launch, one window).
  - "no lasting memory growth after the burst" (memory kept after 200 files are added and deleted).
  - "two project windows and three file windows use under 70 MB".
  - The idle CPU and idle wakeup steps.
- Each results line ends with `[memory MB, CPU %, time]`. The end of the run shows the highest memory and the step it came at.
- Memory kept after closing windows, terminals or sessions: compare the reading before a window opens with the reading after it closes.
- `lookout/build/results.txt` is overwritten by every run. Copy each run's readings into the log before you start the next one.
- One run is not enough. Take the median of at least 3 runs for the baseline and for the final result, and of at least 2 runs after each change.

## Baseline (do this once, before any change)

1. Run `cargo nextest run` in `lookout/` and record the result.
2. Run 3 memory runs of the current v2 with no changes. This is the baseline. Record every reading of every run and the medians.
3. v1: write `rerun` to `lookout/v1-test/build/verdict` to start a v1 run. It runs the same memory steps. Do 3 v1 runs and record every reading and the medians as the v1 baseline.
4. List where the memory goes, from the heap and vmmap lines and the code: the biggest users first.

## The loop

Each time you wake, read `lookout/MEMORY_LOG.md` first to see which step you are on.

1. Measure: read the readings of the run that just finished and write them to the log.
2. Analyze: pick the biggest remaining cause of memory or CPU use, by what was measured, not by guess. Look at: data kept after it is used, leaks, the same data kept twice, caches with no limit, history and events kept too long, terminal output and session data that keeps growing, task and session lifetime, observers, timers and notifications not removed, background work that is not needed, views and view state kept after their window closes, data loaded or processed more than needed.
3. Hypothesize: write why it happens and what one change should fix it.
4. Implement: make one small change. Never mix unrelated changes in one step.
5. Test: run `cargo nextest run` in `lookout/`. If it fails, fix or revert before going on.
6. Benchmark: write `rerun` to `lookout/build/verdict`. The run builds the changed app in the Tart VM and runs the memory steps. Do at least 2 runs.
7. Compare: compare the medians with the run before the change and with the baseline.
8. Validate: clear `lookout/build/only` and run one full Mac test. Keep the change only if this run has no new FAIL compared with the last full run before the change. Then write `memory` to `lookout/build/only` again.
9. Keep or revert: keep the change only if memory went down by more than the spread between baseline runs and nothing broke. Commit it. Otherwise revert it with git and write in the log why it did not help.
10. Write the log entry. Then go back to step 1 with the next biggest cause.

## When a run pauses

- A memory step can fail only because memory is still over its limit (such as "Lookout uses under 70 MB" at 75 MB). Write its readings to the log and write `lookout/build/continue`, so the run goes on and records the rest.
- Any other FAIL is a break. If it comes from your change, fix the change or revert it, then write `lookout/build/retry`. If it has nothing to do with the memory work, fix the step the way `lookout/TEST_FAIL_PROMPT.md` says.
- Never start a new run to test a fix of a paused step. Write `lookout/build/retry`.

## The log

Keep `lookout/MEMORY_LOG.md`. At the top: the baseline readings (v2, and v1 if measured) and the current total change against the baseline. One entry per change:

- Iteration number.
- The problem found.
- The root cause.
- The code change (files and what changed).
- Tests run and their result.
- Readings before and after (each run and the median).
- Change in percent against the step before and against the baseline.
- Kept or reverted, and why.

Always measure the total change against the first baseline, not only against the step before.

## Done

The goal is met only when all of these are true:

- The median of 3 memory runs is at least 50% below the baseline, on the same steps.
- `cargo nextest run` passes.
- Two full Mac runs in a row pass with zero FAIL.
- No feature was removed or made worse.
- "no lasting memory growth after the burst" passes, and memory does not grow after windows, terminals or sessions close.
- The log is complete, and `lookout/README.md` is updated for every change.

Then open the pull request from `memory-optimize`. Do not write `done` or `stop`. Leave both test runs running.

Do not stop because better changes get hard to find. Keep looking at what still uses memory. If 50% cannot be reached, do not make up results and do not change how memory is measured. Keep going, and write in the log what still uses the memory and why it cannot be removed without changing a feature.

## The watcher

Keep both watchers (`lookout/watch.sh` and `lookout/v1-test/watch.sh`) running. Never stop it, even when the user says stop. If it stops or expires, start it again at once.

- A Monitor expires after its time limit, even when nothing happened. Every time either watcher expires, start it again at once, with the longest time limit. Do this even when its run is waiting and you think nothing can change.

## Web search

Do at least one web search on every run, before you choose the next change. Search for what the run's readings point at: how macOS, AppKit, SwiftUI, CoreAnimation or malloc use memory, what a tool's output means, or why a step fails. Also use it any other time it can help. Do not guess when a search can tell you.

One small change at a time. Measure everything. Keep every feature. Repeat until memory is 50% lower.
