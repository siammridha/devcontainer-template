#!/bin/sh
# Run on the Mac after lookout/vm-build.sh: lookout/test-on-mac.sh
set -u

HERE=$(cd "$(dirname "$0")" && pwd)
APP="$HERE/build/Lookout.app"
FIX=$(cd "$HERE/../gate-m0/fixture" && pwd)
FIX_B=$(cd "$HERE/../gate-m0/fixture-b" && pwd)
RESULTS="$HERE/build/results.txt"
FAILED=0

if [ ! -d "$APP" ]; then
	echo "Lookout.app is not built yet. Run lookout/vm-build.sh first, then run this again."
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
app_pid() {
	pgrep -x Lookout
}
wait_for_quit() {
	i=0
	while [ -n "$(app_pid)" ] && [ $i -lt 10 ]; do
		sleep 1
		i=$((i + 1))
	done
	[ -z "$(app_pid)" ]
}

if [ -n "$(app_pid)" ]; then
	echo "Quit Lookout first, then run this again."
	exit 1
fi

echo "== Projects window"
open "$APP"
sleep 3
check "the app is running" '[ -n "$(app_pid)" ]'
ask "The Projects window is open and the app is dark"
echo "Click Open Project… and add $FIX, then $FIX_B."
ask "Both projects are in the list, sorted by name"
echo "Click Open Project… and pick a folder with no .devcontainer/devcontainer.json, like $HERE."
ask "An alert says the folder has no devcontainer.json, and the list did not change"
echo "Select fixture-b, click Remove, then add $FIX_B again."
ask "Remove dropped it and adding it back worked"

echo "== Project window"
echo "Double-click fixture. Click Changes, then Ports in the sidebar."
ask "A window \"Lookout — fixture\" opens, and the right side names the milestone for each view"
echo "Select fixture in the Projects window and click Open."
ask "The same fixture window came to the front, and no second one opened"
echo "In the fixture window, press Command-R and wait for the state."
ask "The bar shows the container state, and only the buttons that make sense are enabled"
echo "Click Stop, then Start, then Rebuild, waiting for each to finish."
ask "Each shows \"Stopping…\", \"Starting…\" or \"Rebuilding…\" while it runs, then the new state"
echo "Run \"kiri stop\" in another terminal, then click the fixture window and press Command-R."
ask "The bar says \"Kiri is not running\" and a Start Kiri button shows"
echo "Click Start Kiri."
ask "Kiri starts and the bar shows the container state again"

echo "== Project list location"
LOC=$(mktemp -d)
echo "Choose Lookout > Change Project List Location… and pick $LOC."
ask "The list still shows both projects"
check "the list was copied to the new folder" 'grep -q fixture-b "$LOC/projects.json"'
echo "Quit Lookout (Command-Q), then open it again from Finder: open \"$APP\""
ask "The Projects window shows the same two projects"
echo "Change the list location back to ~/Library/Application Support/Lookout."
ask "The list shows the projects saved there"
rm -rf "$LOC"

echo "== Dock reopen"
echo "Open fixture, then close the Projects window. Minimize the fixture window, then click the Lookout icon in the Dock."
ask "The Projects window comes back"
echo "Press Command-0 in Lookout."
ask "Command-0 brings the Projects window to the front"

echo "== Idle"
echo "Leave the fixture window open, click another app so Lookout is not in front, and keep your hands off for 30 seconds."
pid=$(app_pid)
# The first top sample has no CPU figure yet; the last one covers the last 10 seconds.
sample=$(top -l 3 -s 10 -pid "$pid" -stats cpu,idlew | tail -1)
echo "top: $sample" | tee -a "$RESULTS"
cpu=$(echo "$sample" | awk '{print $1}')
wakeups=$(echo "$sample" | awk '{print $2}')
check "idle CPU is 0.0%" '[ "$cpu" = 0.0 ]'
check "no idle wakeups" '[ "$wakeups" = 0 ]'
check "no child processes" '[ -z "$(pgrep -P "$pid")" ]'

echo "== Quit after the last window"
echo "Close every Lookout window."
ask "All windows are closed"
check "the app quit" 'wait_for_quit'

echo
if [ "$FAILED" -eq 0 ]; then
	echo "All passed. Results are in $RESULTS"
else
	echo "$FAILED failed. Results are in $RESULTS"
	exit 1
fi
