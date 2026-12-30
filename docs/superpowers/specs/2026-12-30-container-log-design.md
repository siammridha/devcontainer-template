# Container log window — design

## Why

When a container start or restart fails, the toast shows only the last 5 lines. That is often not enough to see what went wrong. The user wants the full build log, like VS Code's "Show log", but only when there is an error.

## Goals

- The "Couldn't start the container" and "Couldn't restart the container" toasts get a "Show log" link button.
- Pressing it opens a "Container log — <project>" window with the full output of that failed run.
- The log holds normal output and error output together, in the order they were written.

## Non-goals

- No live log while the container builds.
- No "Show log" on other toasts (starting, started, restarted, stopped, Kiri, git push/pull).
- No way to reopen the log after the toast is gone.
- No saved log file on disk.

## Approaches

1. A new log window inside Lookout. **Picked by the user.** Matches the rest of Lookout, and Mac tests can read its text.
2. Write a temp file and open it in Lookout's file window. Less code, but shows a temp path and file buttons that do not fit a log.
3. Write a file and open it in TextEdit or Console. Least code, but the log leaves Lookout and is harder to test.

## Design

- **Toast:** on the two failure toasts above, "Show log" replaces "Show full error". The toast still shows the last 5 lines. Every other error toast keeps "Show full error" as it is today.
- **Window:** one log window per project. Title "Container log — <project name>". Read-only text in SF Mono, selectable and copyable, scrolled to the end when it opens. It stays open after the toast closes.
- **Again:** pressing "Show log" on a newer failure toast for the same project replaces the text in the open window with that run's log and brings it to the front.
- **Capture:** the start and restart commands run with stdout and stderr going to one pipe, so the lines keep their real order. The toast's last 5 lines come from the same combined text. Success and failure are still read from the exit code.
- **Accessibility:** the "Show log" button has the label "Show log". The window's text view has the label "Container log" and its value is the log text.
- **Tests:** Rust tests for the combined capture (order kept, exit code kept). A Mac test that makes a start fail, presses "Show log", and checks the window title and that the text has the failing line.

## Left to the builder

- How to join the two streams into one pipe.
- How the Mac test makes a start fail.
- Window size and where it opens.
