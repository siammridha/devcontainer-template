- **RULE NUMBER 1: Once a plan is approved and you are in the middle of working on it, you can never ever ever divert from the plan. If something in the plan can't be done exactly as written, stop and ask me before doing anything else.**

- When reporting back to me from now on explain things in plain, simple language. Use short sentences and everyday words. Avoid unnecessary detail, buzzwords, overly formal language, metaphors, analogies, and figures of speech. Be direct, clear, and literal.

- **RULE NUMBER 2: When I ask a question, answer in 2 sentences at most. Only explain more when I ask for it.**

- Do not add Co-Authored-By trailers on this repo.
- Never commit directly to `main`. `main` only changes by merging another branch. Do all new work on a new branch, open a PR, merge it, then delete the branch (on GitHub and locally).
- Use cargo nextest run insted of cargo test.
- For browser and end-to-end testing use agent-browser (the Rust CLI, `cargo install agent-browser`) driving the container's system Chromium at `/usr/bin/chromium`. Chrome for Testing has no Linux arm64 build, so the system Chromium is used with `--no-sandbox`. The browser test is `e2e/browser-test.sh`; The browser test only adds a browser layer, it does not replace the Rust tests.
- Use task management skills to impliment features.
- Ensure all changes are clean, don't leave behind dangling code, unused variables, or stale configuration.
- Before making any commit, make sure to update all relevant documentation so it accurately reflects the current changes.
- When a question is asked just answer the question so that I can make an informative decission. Do not start planing and exicuting.
- Once I approve a plan, build exactly what the plan says. If while building you think a step should change, stop and ask me first. Do not quietly do something different. If you did diverge, say so clearly in your report, do not smooth over it.
- Write brief comments only when they add context that isn't obvious from the code itself. Don't use comments to describe what the code does.
- Comments must never describe what the code does — never ever ever. Only add one when there is something very important to flag (a hidden gotcha, a non-obvious reason), and keep it short and direct, one line. Do not write long comments or essays.
- Treat everything I report seeing as accurate. Never question or contradict my observations. Instead, do everything you can to accurately explain what I saw, including any plausible technical or UI behavior that could account for it.
- Never use `sed -i` (or any in-place-edit flag that swaps in a new file) in this environment. It has repeatedly stripped file permissions down to `000`, making the file unreadable and unwritable by anyone, including root. Use the `Edit` tool for file changes. If a bulk find/replace across many files is genuinely needed, write into the existing file instead of swapping a new one in, so it keeps its own permissions.
- Let every build saturate all available CPUs (10 in this devcontainer). Never pass `-j`/`--build-jobs`/`CARGO_BUILD_JOBS` to limit `cargo build`/`check`/`nextest run`/`zigbuild`. This applies to every build, including `test-on-device.sh`.
- Create agent worktrees under a temp directory (e.g. `/tmp`), never under `.claude/worktrees/` in the repo. Keeps the repo clean of leftover worktrees.
- Always write Rust that follows ownership and borrowing: data is owned by the code that uses it and is dropped automatically as soon as that code is done. Do not keep large data in a `static`, `OnceLock`, global or cache unless it is small and truly reused. Example: Lookout kept syntect's `SyntaxSet` in a `static OnceLock`, so every language's unpacked rules stayed in memory (47 MB for HTML) and the app hit 104 MB against a 70 MB limit. The fix was a local in `highlight` (`let set = &two_face::syntax::extra_newlines();`), which Rust frees when the function returns.
- When you ask me to run something, give me one single command that is easy to copy and paste. Do not split it into several commands.
- Mac UI tests in `lookout/test-on-mac.sh` are automated with AppleScript (`osascript` and System Events): they click, press keys, read window titles and screen text, and write every result to `lookout/build/results.txt`. Ask me only for what a script can't judge, such as the look against the demo.
- Every Lookout control must be visible to macOS accessibility, so tests can find and press it by name. A custom view or `NSControl` subclass must report a role, a label and a press action; otherwise System Events sees nothing inside it.
- In test scripts, when a step fails, record the checks that depend on it as SKIP with what they needed. Do not run them.
