#!/bin/sh
# watch-on-mac.sh runs a copy of this for each build or rerun verdict. Each step writes its name to build/status and PASS, FAIL or SKIP with what it read to build/results.txt.
# A FAIL pauses the run until Claude writes build/continue (go on) or build/retry (run the step again with this file's functions reloaded from disk).
set -u

HERE=$SPIKE_HERE
RUN=$SPIKE_RUN_NO
B="$HERE/build"
STATUS="$B/status"
RESULTS="$B/results.txt"
BIN="$HERE/bin/liquid-glass"
TITLE="Liquid Glass spike"
FAILED=0
PID=
# Errors from the shell itself would only show on the Mac's terminal, so they go to the results too.
exec 2>>"$RESULTS"
echo "run $RUN, $(date '+%H:%M:%S')" >>"$RESULTS"

says() {
	echo "  $1: $2" >>"$RESULTS"
}
record() {
	echo "$1  $2 [${SECS:-0} s]" >>"$RESULTS"
	echo "$1  $2"
}
skip() {
	echo "SKIP  $1 (needs: $2)" >>"$RESULTS"
	echo "SKIP  $1"
}
# check "name" 'command': the command runs here, so it can set variables for later steps.
check() {
	echo "running $RUN: $1" >"$STATUS"
	while true; do
		if timed "$2"; then
			record PASS "$1"
			return 0
		fi
		record FAIL "$1"
		pause "$1" || break
	done
	FAILED=$((FAILED + 1))
	return 1
}
# Succeeds when Claude asks for a retry.
pause() {
	rm -f "$B/continue" "$B/retry"
	echo "paused $RUN: $1" >"$STATUS"
	echo "Paused on this FAIL until Claude writes build/continue or build/retry."
	while [ ! -e "$B/continue" ] && [ ! -e "$B/retry" ]; do sleep 1; done
	if [ -e "$B/retry" ]; then
		rm -f "$B/retry"
		reload
		says retry "$1"
		echo "running $RUN: $1 (retry)" >"$STATUS"
		return 0
	fi
	rm -f "$B/continue"
	return 1
}
reload() {
	awk '/^[a-z_0-9]+\(\) \{$/ { f = 1 } f { print } /^\}$/ { f = 0 }' "$HERE/mac-steps.sh" >"$B/reload.sh"
	. "$B/reload.sh"
	rm -f "$B/reload.sh"
}
# No step may take over 30 s; past that, its osascript calls are killed so it fails instead of hanging.
timed() {
	_t0=$(date +%s)
	rm -f "$B/timed-out"
	_main=$$
	(sleep 30; touch "$B/timed-out"; while kill -0 "$_main" 2>/dev/null; do pkill -x osascript; sleep 1; done) 2>/dev/null &
	_dog=$!
	eval "$1"
	_rc=$?
	# The timer goes before its sleep, or the sleep's end marks the step as timed out.
	{ _sl=$(pgrep -P "$_dog"); kill "$_dog"; wait "$_dog"; kill $_sl; } 2>/dev/null
	SECS=$(($(date +%s) - _t0))
	if [ -e "$B/timed-out" ]; then
		rm -f "$B/timed-out"
		says "timed out" "after 30 s"
		return 1
	fi
	return $_rc
}
wait_until() {
	_end=$(($(date +%s) + $1))
	while ! eval "$2"; do
		[ "$(date +%s)" -ge "$_end" ] && return 1
		sleep 0.5
	done
}
windows() {
	osascript -e "tell application \"System Events\" to tell (first process whose unix id is $PID) to count windows" 2>/dev/null || echo 0
}
# Prints role, value, name, x, y, width and height of every element in the window, tab-separated.
dump() {
	osascript -l JavaScript "$HERE/../lookout/test-ax.js" dump "$PID" "$TITLE"
}
dump_window() {
	dump >"$B/dump.txt"
	says "window dump" "spikes/build/dump.txt"
}
scroll_to() {
	osascript -e "tell application \"System Events\" to tell (first process whose unix id is $PID) to set value of scroll bar 1 of scroll area 1 of window \"$TITLE\" to $1" >/dev/null
}

opens() {
	"$BIN" >"$B/app.log" 2>&1 &
	PID=$!
	wait_until 20 '[ "$(windows)" != 0 ] || ! kill -0 "$PID" 2>/dev/null'
	[ "$(windows)" != 0 ] || {
		says app.log "$(tail -5 "$B/app.log" | tr '\n' ' ')"
		return 1
	}
}
# The drawn-size labels start as "…" and fill in once the page has measured.
labels_fill() {
	wait_until 10 'dump | awk -F"\t" "\$1 == \"AXStaticText\" && \$3 ~ / drawn size\$/ { n++; if (\$2 == \"…\") wait = 1 } END { exit !(n > 0 && !wait) }"' || {
		dump_window
		return 1
	}
}
toolbar() {
	_d=$(dump)
	_t=$(echo "$_d" | awk -F'\t' '$1 == "AXStaticText" && index($2, "Toolbar sizes") == 1 { print $2; exit }')
	_c=$(echo "$_d" | awk -F'\t' '$1 == "AXStaticText" && index($2, "claude item:") == 1 { print $2; exit }')
	says toolbar "$_t"
	says "#3 note" "$_c"
	[ -n "$_t" ] && [ -n "$_c" ] || dump_window
	[ -n "$_t" ] && [ -n "$_c" ]
}
# Captures read the screen, so another app's window on top hides the buttons.
to_front() {
	osascript -e "tell application \"System Events\" to set frontmost of (first process whose unix id is $PID) to true" >/dev/null
	wait_until 5 '[ "$(osascript -e "tell application \"System Events\" to get unix id of first process whose frontmost is true")" = "$PID" ]' || {
		says front "the spike window did not come to the front"
		return 1
	}
}
# Presses Measure now 5 times; after each press every icon's "drawn size" label must read 20 on its shorter side, 30 for the 4 rail icons.
# 39 icons: 27 in #3, 4 in the rail, Measure now, New terminal, Start, Open window and 4 plain toolbar items.
sizes() {
	to_front || return 1
	for _i in 1 2 3 4 5; do
		_p=$(osascript -l JavaScript "$HERE/../lookout/test-ax.js" press "$PID" "$TITLE" AXButton "Measure now")
		[ "$_p" = pressed ] || {
			says "Measure now" "$_p"
			return 1
		}
		dump | awk -F'\t' '$1 == "AXStaticText" && $3 ~ / drawn size$/ { sub(/ drawn size$/, "", $3); print $3 "\t" $2 }' >"$B/sizes-$_i.txt"
	done
	awk -F'\t' -v want=39 '
		FNR == 1 { f++ }
		{
			count[f]++; name[FNR] = $1; seen[FNR] = seen[FNR] (f > 1 ? " " : "") $2
			split($2, s, "×"); sub(/^h/, "", s[2]); w = s[1] + 0; h = s[2] + 0
			short = w > h ? h : w
			side = $1 ~ /^(Files|Changes|Terminal|Ports)$/ ? 30 : 20
			if (short != side && !bad[FNR]) { bad[FNR] = 1; nbad++ }
		}
		END {
			for (i = 1; i <= count[1]; i++) printf "  %s: %s%s\n", name[i], seen[i], bad[i] ? " (off)" : ""
			ok = f == 5 && count[1] == want
			for (k = 2; k <= f; k++) if (count[k] != count[1]) ok = 0
			if (nbad) ok = 0
			printf "  icons: %d of %d in each of %d reads\n", count[1], want, f
			exit !ok
		}' "$B"/sizes-[1-5].txt >>"$RESULTS"
	_rc=$?
	rm -f "$B"/sizes-[1-5].txt
	return $_rc
}
# Finder takes the front so the spike window shows its inactive look, then the spike comes back.
inactive() {
	scroll_to 0 || return 1
	osascript -e 'tell application "Finder" to activate' >/dev/null
	wait_until 5 '[ "$(osascript -e "tell application \"System Events\" to get unix id of first process whose frontmost is true")" != "$PID" ]' || {
		says front "another app did not come to the front"
		return 1
	}
	_win=$(dump | awk -F'\t' '$1 == "AXWindow" { print $4 "," $5 "," $6 "," $7; exit }')
	screencapture -x -R "$_win" "$B/window-inactive.png"
	says picture "$B/window-inactive.png"
	to_front
}
if check "the app opens its window" opens; then
	check "the size labels fill in" labels_fill
	check "the toolbar sizes are read" toolbar
	check "every icon is drawn at 20 pt, read 5 times" sizes
	check "the inactive window is captured" inactive
else
	skip "the size labels fill in" "the app's window"
	skip "the toolbar sizes are read" "the app's window"
	skip "every icon is drawn at 20 pt, read 5 times" "the app's window"
	skip "the inactive window is captured" "the app's window"
fi
[ "$FAILED" -eq 0 ]
