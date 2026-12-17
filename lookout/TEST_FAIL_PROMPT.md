A Mac test step just failed. The user is away. Do not ask the user anything and do not wait for them. Decide yourself and keep going until the goal is met.

Goal: two full runs in a row pass with zero failures. The memory test is not part of this goal.

Every time a step fails, do this loop:

1. Do not stop the run. Do not write `done` or `stop`. Do not skip the step or move past it.
2. Step back first. Before changing anything, look at the bigger picture:
   - What is this step meant to prove?
   - What did it read, and what did it expect? Read `lookout/build/results.txt`.
   - Why did it really fail: the app, the test, timing, or the state left by an earlier step?
   - Did a fix for this step fail before? Then do not try the same idea again. Try a different one.
   - Could the same cause break other steps? Fix them in the same pass.
3. Rewrite the step the way v1 test steps work. Read text and values through accessibility (`lk_find`, `lk_value`, `lk_label`, `lk_has` on exact names) and real state (git, docker, files). Do not use screen pixels. Use screen positions only to move or click the mouse, and get them from accessibility. Report what was read with `says`.
4. Only change the app to expose to accessibility what the test needs: labels, ids, values or states, such as a hover state. Change nothing else in the app.
5. If you changed the app, rebuild only the app.
6. Write `lookout/build/retry` so the paused run tries the same step again with Lookout and its windows still open. Never start a new run.
7. The step must not repeat an action dozens of times or take more than 30 s, unless it waits on something outside Lookout, like a container rebuild.
8. Keep the watcher (`lookout/watch.sh`) running. Never stop it, even when the user says stop. If it stops or expires, start it again at once.
9. If the retry fails, go back to step 2 and step back again with what the new result shows.
10. When a run finishes (`finished` in `lookout/build/status`), count its FAIL lines in `lookout/build/results.txt`. If it is not yet the second clean run in a row, write `rerun` to `lookout/build/verdict` to start the next full run. When two full runs in a row pass with zero failures, write `done` to `lookout/build/verdict`. Only then stop.
