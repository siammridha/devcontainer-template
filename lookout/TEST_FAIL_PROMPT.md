A Mac test step just failed. Do this now, in order:

1. Do not stop the run. Do not write `done` or `stop`. Do not skip the step or move past it.
2. Read `lookout/build/results.txt` to see which step failed and what it read.
3. Find out why it failed.
4. Rewrite the step the way v1 test steps work. Read text and values through accessibility (`lk_find`, `lk_value`, `lk_has` on exact names) and real state (git, docker, files). Do not use screen pixels or screen positions. Report what was read with `says`.
5. Only change the app to add accessibility labels the test needs. Nothing else.
6. If you changed the app, rebuild only the app.
7. Write `lookout/build/retry` so the paused run tries the same step again with Lookout and its windows still open. Never start a new run.
8. The step must not repeat an action dozens of times or take more than 30 s, unless it waits on something outside Lookout, like a container rebuild.
9. If the retry fails, go back to step 2. Keep going until it passes.
10. The loop ends only when two full runs in a row pass with zero failures. Only then write `done` to `lookout/build/verdict`.
