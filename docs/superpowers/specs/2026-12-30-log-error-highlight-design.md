# Container log error highlight — design

## Why

The container log window shows every line in the same color. In a long build log the failing lines are hard to find. Error lines should stand out.

## Goals

- Error lines in the container log window show in red text (`RED`).
- All other lines keep today's color (`INK`).

## Non-goals

- No warning color. Warnings stay `INK`.
- No background band behind error lines.
- No change to the toast, the window title, size, or scroll-to-end.

## Approaches

1. **Red text on error lines. Picked by the user.** Simplest, keeps the window quiet.
2. Red text plus a faint red band across the line (`DEL_BG`), like deleted lines in the diff view. Stands out more when scrolling fast, but louder.

## Design

- **Which lines:** a line is an error line when it contains the word `error`, `failed` or `fatal` in any case, or starts with `E:` (apt's error prefix). This covers common Docker and devcontainer failures such as `#5 ERROR: process ... did not complete`, `ERROR: failed to solve` and `Error: Command failed`.
- **Rule as a plain Rust function** with `cargo nextest` tests: real Docker error lines match, normal lines do not.
- **Window:** still read-only, selectable and copyable SF Mono text. Accessibility label stays "Container log" and its value stays the plain log text.
- **Mac test:** the container log group checks that the failing line in the window is red.

## Left to the builder

- Exact word matching (for example, whether `errors` or `failed:` count as a word match).
- How the text view gets the color per line.
- How the Mac test reads the color of a line.
