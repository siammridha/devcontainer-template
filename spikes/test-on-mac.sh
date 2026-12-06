#!/bin/sh
# Run the M0 tests on the Mac (outline-view passed by hand on Dec 6 2026). Run from anywhere:
#
#   spikes/test-on-mac.sh        terminal-attach and terminal-view
#   spikes/test-on-mac.sh view   terminal-view only
#
# Build the programs first with spikes/vm-build.sh. Results go to spikes/results.txt.
set -u

HERE=$(cd "$(dirname "$0")" && pwd)
FIX=$(cd "$HERE/../gate-m0/fixture" && pwd)
T="$HERE/bin/terminal-attach"
V="$HERE/bin/terminal-view"
RESULTS="$HERE/results.txt"
FAILED=0

if [ ! -x "$T" ] || [ ! -x "$V" ]; then
	echo "The programs are not built yet. Run spikes/vm-build.sh first, then run this again."
	exit 1
fi

: >"$RESULTS"
record() {
	echo "$1  $2" | tee -a "$RESULTS"
	[ "$1" = PASS ] || FAILED=$((FAILED + 1))
}
check() {
	if eval "$2"; then record PASS "$1"; else record FAIL "$1"; fi
}
ask() {
	printf '%s [y/n] ' "$1"
	read -r answer
	if [ "$answer" = y ]; then record PASS "$1"; else record FAIL "$1"; fi
}

# Prints "window-id<TAB>tty<TAB>busy" for each Terminal tab with this exact title.
tabs_titled() {
	"$T" windows | awk -F'\t' -v t="$1" '$4 == t { print $1 "\t" $2 "\t" $3 }'
}
session_pid() {
	devcontainer exec --workspace-folder "$FIX" pgrep -o -f "abduco -A $1" 2>/dev/null
}
ask_close() {
	[ -n "$(tabs_titled "$1")" ] || return 0
	echo "Close the window \"$1\". Click Terminate if Terminal asks."
	i=0
	while [ -n "$(tabs_titled "$1")" ] && [ $i -lt 120 ]; do
		sleep 1
		i=$((i + 1))
	done
}
end_session() {
	devcontainer exec --workspace-folder "$FIX" pkill -f "abduco -A $1" >/dev/null 2>&1
}

echo "== Start the test project"
check "devcontainer up gate-m0/fixture" \
	'devcontainer up --workspace-folder "$FIX" >/dev/null 2>&1'
for s in ticker claude; do
	ask_close "Lookout — fixture — $s"
	end_session "$s"
done

if [ "${1:-}" != view ]; then
echo "== Attach, close, reattach"
TICKER="Lookout — fixture — ticker"
out=$("$T" attach "$FIX" ticker sh -c 'while true; do date; sleep 1; done' 2>&1)
echo "$out" | tee -a "$RESULTS"
check "attach opens a new window" 'echo "$out" | grep -q "^opened"'
sleep 8
check "the window has the title and is running" 'tabs_titled "$TICKER" | grep -q "true$"'
pid=$(session_pid ticker)
check "the ticker session runs in the container" '[ -n "$pid" ]'

out=$("$T" attach "$FIX" ticker 2>&1)
echo "$out" | tee -a "$RESULTS"
check "a second attach focuses the same window" 'echo "$out" | grep -q "focused the existing window"'
check "there is still only one ticker window" '[ "$(tabs_titled "$TICKER" | wc -l | tr -d " ")" = 1 ]'

ask_close "$TICKER"
check "the window is closed" '[ -z "$(tabs_titled "$TICKER")" ]'
check "the session still runs after the window closed" '[ -n "$pid" ] && [ "$(session_pid ticker)" = "$pid" ]'
"$T" sessions "$FIX" 2>&1 | tee -a "$RESULTS"

out=$("$T" attach "$FIX" ticker 2>&1)
echo "$out" | tee -a "$RESULTS"
check "attach opens a new window again" 'echo "$out" | grep -q "^opened"'
sleep 8
check "the reattached window is running" 'tabs_titled "$TICKER" | grep -q "true$"'
check "it is the same session, not a new one" '[ -n "$pid" ] && [ "$(session_pid ticker)" = "$pid" ]'
ask_close "$TICKER"
end_session ticker

echo "== Window title while Claude Code runs"
CLAUDE="Lookout — fixture — claude"
"$T" attach "$FIX" claude claude 2>&1 | tee -a "$RESULTS"
echo "Waiting 20 seconds for Claude Code to start..."
sleep 20
"$T" windows 2>&1 | tee -a "$RESULTS"
check "the claude tab keeps its title" '[ -n "$(tabs_titled "$CLAUDE")" ]'
out=$("$T" focus "$FIX" claude 2>&1)
echo "$out" | tee -a "$RESULTS"
check "focus finds the claude window by title" 'echo "$out" | grep -q "^focused"'
ask_close "$CLAUDE"
end_session claude
fi

echo "== Terminal view inside the app"
"$V" "$FIX" claude claude &
view=$!
echo "Waiting 20 seconds for Claude Code to start in the terminal-view window..."
sleep 20
pid=$(session_pid claude)
check "the claude session runs in the container" '[ -n "$pid" ]'
ask "Does the window show Claude Code?"
ask "Type some text. Does it show up?"
ask "Are there colors?"
ask "Scroll up and down with the trackpad. Does it scroll?"
ask "Select some text, press Command-C, and paste it somewhere else. Was it copied?"
echo "Close the terminal-view window."
wait "$view"
check "the session still runs after the window closed" '[ -n "$pid" ] && [ "$(session_pid claude)" = "$pid" ]'
"$V" "$FIX" claude &
view=$!
sleep 8
check "it is the same session, not a new one" '[ -n "$pid" ] && [ "$(session_pid claude)" = "$pid" ]'
ask "Does the reopened window show the same Claude Code screen?"
echo "Close the terminal-view window."
wait "$view"
end_session claude

echo
echo "$FAILED failed. Results are in $RESULTS."
