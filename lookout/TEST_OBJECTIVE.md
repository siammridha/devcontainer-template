M8 Mac test objective (lookout/test-on-mac.sh)

1. **RULE NUMBER 1: THE TESTING LOOP NEVER STOPS UNTIL TWO FULL RUNS IN A ROW PASS WITH ZERO FAILURES.** No exceptions. Never write `done` or `stop` before that, never ask to stop, never give up on a failing step, and never skip or continue past a FAIL. Every failure gets fixed and retried until it passes.
2. Starting `lookout/test-on-mac.sh` again picks up at the exact step it stopped on, with Lookout and its windows still open. Nothing before that step runs again.
3. When a step fails, rewrite it the way M6 steps work: read text and values through accessibility (`lk_find`, `lk_value`, `lk_has` on exact names) and real state (git, docker, files), not screen pixels or screen positions. Report what was read with `says`. Then retry the step in the paused run. When "dragging on the right half copies only from the right half" fails, write `build/rewind` in place of `build/retry`: the paused run closes the m4-new.rs windows and runs again from "clicking m4-new.rs opened a second diff window".
4. The only app changes allowed are accessibility labels, added so the test can read a part of the screen.
5. When the app changes, only rebuild the app, then resume the test at the step it stopped on.
6. No step repeats an action dozens of times, and no step takes more than 30 s. The exception is steps that wait on something outside Lookout, such as rebuilding the container.
7. When a run finishes, the script keeps waiting. Write `done` to `build/verdict` to make it exit, but only once rule 1 is met.
