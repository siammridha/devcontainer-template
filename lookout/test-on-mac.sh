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
BOLD=$(printf '\033[1m') CYAN=$(printf '\033[36m') YELLOW=$(printf '\033[33m')
GREEN=$(printf '\033[32m') RED=$(printf '\033[31m') RESET=$(printf '\033[0m')
record() {
	echo "$1  $2" >>"$RESULTS"
	if [ "$1" = PASS ]; then color=$GREEN; else color=$RED; fi
	echo "$color$1$RESET  $2"
	[ "$1" = PASS ] || FAILED=$((FAILED + 1))
}
check() {
	if eval "$2"; then record PASS "$1"; else record FAIL "$1"; fi
}
ask() {
	while true; do
		printf '%s%s? [Y/n/s(kip) or a comment]%s ' "$YELLOW$BOLD" "$1" "$RESET"
		read -r answer
		case "$answer" in
		"" | y | Y) record PASS "$1"; return ;;
		n | N) record FAIL "$1"; return ;;
		s | S | skip | Skip) echo "SKIP  $1" | tee -a "$RESULTS"; return ;;
		*) echo "NOTE  $answer" >>"$RESULTS" ;;
		esac
	done
}
do_this() {
	echo "$CYAN$1$RESET"
}
app_pid() {
	pgrep -x Lookout
}
wait_for_quit() {
	i=0
	while [ -n "$(app_pid)" ] && [ $i -lt "${1:-10}" ]; do
		sleep 1
		i=$((i + 1))
	done
	[ -z "$(app_pid)" ]
}

if [ -n "$(app_pid)" ]; then
	echo "Quit Lookout first, then run this again."
	exit 1
fi
OLD_LIST_FOLDER=$(defaults read local.lookout.Lookout ProjectListFolder 2>/dev/null)

echo "== Projects window"
open "$APP"
sleep 3
check "the app is running" '[ -n "$(app_pid)" ]'
ask "The Projects window is open and the app is dark"
do_this "Click Open Project… and add $FIX, then $FIX_B."
ask "Both projects are in the list, sorted by name"
do_this "Click Open Project… and pick a folder with no .devcontainer/devcontainer.json, like $HERE."
ask "An alert says the folder has no devcontainer.json, and the list did not change"
do_this "Select fixture-b, click Remove, then add $FIX_B again."
ask "Remove dropped it and adding it back worked"

echo "== Project window"
do_this "Double-click fixture. Click Changes, then Ports in the sidebar."
ask "Each sidebar view has an icon: folder, branch, clock, terminal, play, globe"
ask "A window \"Lookout — fixture\" opens, and the right side names the milestone for each view"
do_this "Select fixture in the Projects window and click Open."
ask "The same fixture window came to the front, and no second one opened"
do_this "In the fixture window, press Command-R and wait for the state."
ask "The top of the sidebar shows a colored dot, the name, a rebuild icon, a play or stop icon, and a gray line like \"container 3f2a1b9\""
do_this "Click Stop, then Start, then Rebuild, waiting for each to finish."
ask "The dot turns orange and the line says \"stopping…\", \"starting…\" or \"rebuilding…\" while it runs, then shows the new state"

echo "== Project list location"
LOC="$HERE/build/list-test"
rm -rf "$LOC" && mkdir -p "$LOC"
do_this "You do this one: choose Lookout > Change Project List Location… and pick the folder lookout/build/list-test in this repo."
ask "The list still shows both projects"
check "the list was copied to the new folder" 'grep -q fixture-b "$LOC/projects.json"'
do_this "Quit Lookout (Command-Q). The test opens it again."
check "the app quit" 'wait_for_quit 120'
open "$APP"
sleep 3
ask "The Projects window shows the same two projects"
LOC2="$HERE/build/list-test-2"
rm -rf "$LOC2" && mkdir -p "$LOC2"
printf '["%s"]\n' "$FIX" >"$LOC2/projects.json"
do_this "Choose Lookout > Change Project List Location… again and pick lookout/build/list-test-2. It already has a list with only fixture."
ask "The list shows only fixture"

echo "== Dock reopen"
do_this "Open fixture, then close the Projects window. Minimize the fixture window, then click the Lookout icon in the Dock."
ask "The Projects window comes back"
do_this "Unminimize the fixture window, click it, close the Projects window, then press Command-0."
ask "Command-0 brings the Projects window to the front"

echo "== Idle"
do_this "Leave the fixture window open, click another app so Lookout is not in front, and keep your hands off for 30 seconds."
pid=$(app_pid)
# The first top sample has no CPU figure yet; the last one covers the last 10 seconds.
sample=$(top -l 3 -s 10 -pid "$pid" -stats cpu,idlew | tail -1)
echo "top: $sample" | tee -a "$RESULTS"
cpu=$(echo "$sample" | awk '{print $1}')
wakeups=$(echo "$sample" | awk '{print $2}')
check "idle CPU is 0.0%" '[ "$cpu" = 0.0 ]'
check "no idle wakeups" '[ "$wakeups" = 0 ]'
check "no child processes" '[ -z "$(pgrep -P "$pid")" ]'

echo "== Kiri"
do_this "Stop Kiri from its menu bar icon (or run \"kiri engine stop\"), then click the fixture window and press Command-R."
ask "The line says \"Kiri is not running\" and the button says Start Kiri"
do_this "Click Start Kiri."
ask "Kiri starts and the line shows the container again"

echo "== Quit after the last window"
do_this "Close every Lookout window."
ask "All windows are closed"
check "the app quit" 'wait_for_quit'

if [ -n "$OLD_LIST_FOLDER" ]; then
	defaults write local.lookout.Lookout ProjectListFolder "$OLD_LIST_FOLDER"
else
	defaults delete local.lookout.Lookout ProjectListFolder 2>/dev/null
fi
rm -rf "$LOC" "$LOC2"

echo
if [ "$FAILED" -eq 0 ]; then
	echo "All passed. Results are in $RESULTS"
else
	echo "$FAILED failed. Results are in $RESULTS"
	exit 1
fi
