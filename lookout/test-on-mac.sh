#!/bin/sh
# Run on the Mac: lookout/test-on-mac.sh, or lookout/test-on-mac.sh m3 (or files, menus, log, m4, m5, m6, m6-budget, memory or host) for only those checks. Each run first builds the app in the Tart VM with vm-build.sh, when an app file changed since the last build.
# It runs in a loop: it pauses on each FAIL until Claude writes build/continue, build/retry, build/rewind or build/verdict, and after each run it waits for Claude's verdict in build/verdict (rerun or done).
# The verdict stop, or Ctrl-C, ends it with Lookout and its windows left open; starting it again goes on from the step it was on, saved in build/progress.
# lookout/test-on-mac.sh skip runs no tests: each time Claude writes build in build/verdict it quits Lookout, builds the app and opens the new build; done in build/verdict, or Ctrl-C, ends it.
set -u

# The run is a copy in build/, so its own folder is passed in.
HERE=${LOOKOUT_TEST_HERE:-$(cd "$(dirname "$0")" && pwd)}
APP="$HERE/build/$(cat "$HERE/build/app" 2>/dev/null || echo Lookout.app)"
RESULTS="$HERE/build/results.txt"

source_hash() {
	(cd "$HERE" && find src terminal/src icons build-icons.rs Cargo.toml Cargo.lock terminal/Cargo.toml vm-build.sh -type f -exec shasum {} + | sort -k2 | shasum | cut -d' ' -f1)
}
app_built() {
	[ -f "$APP/Contents/MacOS/Lookout" ] && [ "$(source_hash)" = "$(cat "$HERE/build/built.hash" 2>/dev/null)" ]
}
build_app() {
	_hash=$(source_hash)
	VM_HOST="$(tart ip rtc-build)" sh "$HERE/vm-build.sh" >"$HERE/build/build.log" 2>&1 && echo "$_hash" >"$HERE/build/built.hash"
}

if [ -z "${LOOKOUT_TEST_HERE:-}" ] && [ "${1:-}" = skip ]; then
	STATUS="$HERE/build/status"
	VERDICT="$HERE/build/verdict"
	mkdir -p "$HERE/build"
	rm -f "$VERDICT"
	while true; do
		echo "skip waiting" >"$STATUS"
		echo "Tests skipped. Waiting for Claude's verdict (build or done)…"
		while [ ! -e "$VERDICT" ]; do sleep 2; done
		verdict=$(cat "$VERDICT")
		rm -f "$VERDICT"
		echo "Claude: $verdict"
		if [ "$verdict" = done ]; then
			rm -f "$STATUS"
			exit 0
		fi
		[ "$verdict" = build ] || continue
		pkill -x Lookout 2>/dev/null
		i=0
		while pgrep -x Lookout >/dev/null && [ $i -lt 20 ]; do sleep 0.5; i=$((i + 1)); done
		echo "skip building" >"$STATUS"
		echo "Building Lookout.app (log in build/build.log)…"
		if ! build_app; then
			echo "skip failed" >"$STATUS"
			echo "Build failed (see build/build.log)."
			continue
		fi
		open "$APP"
		echo "skip opened" >"$STATUS"
		echo "Built and opened Lookout."
	done
fi

# Claude reads build/status and the results from the container and answers in build/verdict.
if [ -z "${LOOKOUT_TEST_HERE:-}" ]; then
	STATUS="$HERE/build/status"
	VERDICT="$HERE/build/verdict"
	stop_run() {
		pkill -TERM -P "$child" 2>/dev/null
		kill -TERM "$child" 2>/dev/null
		i=0
		while kill -0 "$child" 2>/dev/null && [ $i -lt 30 ]; do sleep 1; i=$((i + 1)); done
		kill -KILL "$child" 2>/dev/null
	}
	trap 'stop_run; exit 130' INT TERM
	mkdir -p "$HERE/build"
	run=${LOOKOUT_TEST_RUN:-0}
	while true; do
		run=$((run + 1))
		rm -f "$VERDICT"
		echo "running $run" >"$STATUS"
		resume=
		if [ -s "$HERE/build/progress" ] && [ "$(osascript -e 'tell application "System Events" to tell process "Lookout" to count windows' 2>/dev/null || echo 0)" != 0 ]; then
			resume=$(cat "$HERE/build/progress")
		else
			rm -f "$HERE/build/progress"
			[ -f "$HERE/build/state.sh" ] && mv "$HERE/build/state.sh" "$HERE/build/leftover.sh"
			pkill -x Lookout 2>/dev/null
			i=0
			while pgrep -x Lookout >/dev/null && [ $i -lt 20 ]; do sleep 0.5; i=$((i + 1)); done
		fi
		# The run is a copy, so Claude can edit this file while it runs.
		cp "$HERE/test-on-mac.sh" "$HERE/build/test-run.sh"
		if [ -n "$resume" ]; then
			echo "Going on from \"$resume\" with the Lookout that is open, so the app is not built again." >"$HERE/build/build.log"
			built=true
		elif app_built; then
			echo "The app code has not changed since the last build." >"$HERE/build/build.log"
			built=true
		else
			echo "Building Lookout.app (log in build/build.log)…"
			build_app && built=true || built=false
		fi
		if [ "$built" = false ]; then
			echo "FAIL  vm-build.sh (see build/build.log)" | tee "$HERE/build/results.txt"
			echo "finished $run failed" >"$STATUS"
			echo "Run $run failed to build. Waiting for Claude's verdict…"
			while [ ! -e "$VERDICT" ]; do sleep 2; done
		else
		LOOKOUT_TEST_HERE="$HERE" LOOKOUT_RESUME="$resume" sh "$HERE/build/test-run.sh" "$@" &
		child=$!
		while kill -0 "$child" 2>/dev/null && [ ! -e "$VERDICT" ]; do sleep 2; done
		if kill -0 "$child" 2>/dev/null; then
			echo
			echo "Claude stopped run $run."
			stop_run
			if [ "$(cat "$VERDICT")" = stop ]; then
				rm -f "$VERDICT"
				echo "stopped at: $(cat "$HERE/build/progress" 2>/dev/null)" >"$STATUS"
				echo "Lookout is left open. Run lookout/test-on-mac.sh again to go on from this step."
				exit 0
			fi
			echo "stopped $run" >"$STATUS"
		else
			if wait "$child"; then result=passed; else result=failed; fi
			echo "finished $run $result" >"$STATUS"
			echo "Run $run $result. Waiting for Claude's verdict…"
			while [ ! -e "$VERDICT" ]; do sleep 2; done
		fi
		fi
		verdict=$(cat "$VERDICT")
		rm -f "$VERDICT"
		echo "Claude: $verdict"
		if [ "$verdict" = done ]; then
			rm -f "$HERE/build/test-run.sh" "$STATUS"
			exit 0
		fi
		rm -f "$HERE/build/progress"
		[ -f "$HERE/build/state.sh" ] && mv "$HERE/build/state.sh" "$HERE/build/leftover.sh"
		# Starts over from the file on disk, so edits to this loop take effect too.
		LOOKOUT_TEST_RUN=$run exec sh "$HERE/test-on-mac.sh" "$@"
	done
fi
FIX=$(cd "$HERE/../gate-m0/fixture" && pwd)
FAILED=0
REWIND=false
REWIND_AT=
PEAK_MB=0
PEAK_AT=
ONLY=${1:-$(cat "$HERE/build/only" 2>/dev/null)}

if [ ! -d "$APP" ]; then
	echo "Lookout.app is not built. Run lookout/test-on-mac.sh, which builds it first in the Tart VM."
	exit 1
fi

PROGRESS="$HERE/build/progress"
STATE="$HERE/build/state.sh"
TMP="$HERE/build/m5-tmp"
BARE="$TMP/origin.git"
NETLOG="$TMP/net.log"
TMP6="$HERE/build/m6-tmp"
TRACE="$TMP6/git-trace.log"
BIG="$HERE/build/lookout-5000"
PORTP="$HERE/build/lookout-port"
BADIMG="$HERE/build/lookout-badimg"
RESUME_AT=${LOOKOUT_RESUME:-}
[ -n "$RESUME_AT" ] || : >"$RESULTS"
# Errors from the shell itself would only show on your terminal, so they go to the results too.
exec 2>>"$RESULTS"
BOLD=$(printf '\033[1m') YELLOW=$(printf '\033[33m')
GREEN=$(printf '\033[32m') RED=$(printf '\033[31m') RESET=$(printf '\033[0m')
mem_mb() {
	footprint "$1" 2>/dev/null | awk '/Footprint:/ { for (i = 1; i < NF; i++) if ($i == "Footprint:") { v = $(i + 1); u = $(i + 2) } } END { if (u == "KB") v /= 1024; if (u == "GB") v *= 1024; print int(v) }'
}
# Where the memory of process $1 goes, for the memory work in MEMORY_PROMPT.md: footprint by kind, vmmap regions and malloc zones, and the biggest heap classes.
mem_detail() {
	footprint "$1" 2>&1 | sed -n '/Dirty/,/TOTAL/p' | sed 's/^/  fp| /' >>"$RESULTS"
	vmmap --summary "$1" 2>&1 | sed -n '/^REGION TYPE/,/^TOTAL, minus/p; /^MALLOC ZONE/,/^TOTAL/p' | sed 's/^/  vm| /' >>"$RESULTS"
	heap -sortBySize "$1" >"$HERE/build/heap.txt" 2>&1
	sed -n '/^All zones: .*bytes)/p; /COUNT *BYTES/,$p' "$HERE/build/heap.txt" | head -31 | sed 's/^/  hp| /' >>"$RESULTS"
	# Live windows by class, so a closed window that is never freed shows.
	grep -E ' (Lookout[A-Za-z]*|NSWindow|NSThemeFrame|NSScrollView) ' "$HERE/build/heap.txt" | sed 's/^/  wn| /' >>"$RESULTS"
	leaks "$1" >"$HERE/build/leaks.txt" 2>&1
	{ grep -E "leaks for" "$HERE/build/leaks.txt"; awk '/^Leak: / { t = $0; sub(/^.*zone: [^ ]+ +/, "", t); n[t]++ } END { for (k in n) print n[k], k }' "$HERE/build/leaks.txt" | sort -rn | head -20; } | sed 's/^/  lk| /' >>"$RESULTS"
	[ -z "$STACKS" ] && return
	STACKS_N=$((STACKS_N + 1))
	malloc_history "$1" -allBySize >"$HERE/build/stacks-$STACKS_N.txt" 2>&1
	malloc_history "$1" -highWaterMark -allBySize >"$HERE/build/stacks-$STACKS_N-peak.txt" 2>&1
	echo "  stacks: build/stacks-$STACKS_N.txt and build/stacks-$STACKS_N-peak.txt" >>"$RESULTS"
}
# With build/stacks present, Lookout runs with malloc stack logging, and mem_detail saves the call stacks that hold its memory.
STACKS=$([ -f "$HERE/build/stacks" ] && echo "--env MallocStackLogging=1")
STACKS_N=0
usage() {
	usage_pid=$(app_pid | head -1)
	if [ -z "$usage_pid" ]; then
		USAGE="app not running"
		return
	fi
	usage_mb=$(mem_mb "$usage_pid")
	USAGE="$usage_mb MB, $(ps -o %cpu= -p "$usage_pid" | tr -d ' ')% CPU"
	if [ "${usage_mb:-0}" -gt "$PEAK_MB" ]; then
		PEAK_MB=$usage_mb
		PEAK_AT=$1
	fi
}
record() {
	usage "$2"
	echo "$1  $2 [$USAGE, ${SECS:-0} s]" >>"$RESULTS"
	if [ "$1" = PASS ]; then color=$GREEN; else color=$RED; fi
	echo "$color$1$RESET  $2 [$USAGE, ${SECS:-0} s]"
	[ -n "${usage_pid:-}" ] && [ -f "$HERE/build/detail-at" ] && grep -qxF "$2" "$HERE/build/detail-at" && mem_detail "$usage_pid"
	[ "$1" = PASS ] || { FAILED=$((FAILED + 1)); pause_on_fail "$2"; }
}
# Claude answers a pause with build/continue (go on from here), build/retry (run this check again with its fixed code from disk), build/rewind (inside the m4-new.rs steps only: close their windows and run them again from REWIND_AT with fixed code from disk) or build/verdict (stop or rerun, handled by the loop).
pause_on_fail() {
	[ -n "${LOOKOUT_TEST_HERE:-}" ] || return 0
	rm -f "$HERE/build/continue" "$HERE/build/retry" "$HERE/build/rewind"
	# Other apps come to the front during a pause, and pixel checks need Lookout's window back on top.
	_front=$(front_window)
	[ -n "$_front" ] || _front=${FW:-}
	echo "paused: $1" >"$HERE/build/status"
	echo "${YELLOW}Paused on this FAIL until Claude fixes it.${RESET}"
	while [ ! -e "$HERE/build/continue" ] && [ ! -e "$HERE/build/retry" ] && { [ -z "$REWIND_AT" ] || [ ! -e "$HERE/build/rewind" ]; }; do sleep 2; done
	if [ -e "$HERE/build/retry" ]; then
		rm -f "$HERE/build/retry"
		reload_check "$1"
	elif [ -e "$HERE/build/rewind" ]; then
		rm -f "$HERE/build/rewind"
		reload_functions
		REWIND=true
	fi
	rm -f "$HERE/build/continue"
	[ -n "$_front" ] && lk_front "$_front"
	echo "running" >"$HERE/build/status"
}
reload_functions() {
	awk '/^[a-z_0-9]+\(\) \{$/ { f = 1 } f { print } /^\}$/ { f = 0 }' "$HERE/test-on-mac.sh" >"$HERE/build/reload.sh"
	. "$HERE/build/reload.sh"
	rm -f "$HERE/build/reload.sh"
}
# Loads every top-level function again from test-on-mac.sh, and puts the fixed command of the check named $1 in RETRY_CMD.
reload_check() {
	reload_functions
	# Names can hold $t or $(…), so they match as patterns; the command between the single quotes is taken as written.
	_tab=$(printf '\t')
	awk -v q="'" '/^[[:space:]]*(if )?check "/ { i = index($0, "\" " q); j = index($0, "\""); e = length($0); while (e > 0 && substr($0, e, 1) != q) e--
		if (i > j && e > i + 2) print substr($0, j + 1, i - j - 1) "\t" substr($0, i + 3, e - i - 3) }' "$HERE/test-on-mac.sh" >"$HERE/build/checks.txt"
	while IFS=$_tab read -r _name _c; do
		# An escaped \$ is a literal $ in the name, so it is kept out of the wildcard swaps.
		_pat=$(printf '%s' "$_name" | sed -e 's/\\\$/@LITERAL_DOLLAR@/g' -e 's/\$(.*)/*/g' -e 's/\${[^}]*}/*/g' -e 's/\$[A-Za-z_0-9][A-Za-z_0-9]*/*/g' -e 's/@LITERAL_DOLLAR@/$/g')
		# shellcheck disable=SC2254
		case "$1" in $_pat) RETRY_CMD=$_c; break ;; esac
	done <"$HERE/build/checks.txt"
	rm -f "$HERE/build/checks.txt"
	if [ -n "$RETRY_CMD" ]; then says retry "$1"; else says "retry found no check named" "$1"; fi
}
# The memory part runs only the steps that open, close or change what the memory readings count; the rest pass without running.
memory_step() {
	case "$1" in
	"the fixture is clean and Lookout is opened" | "the app is running" | "the Projects window opened" | "the fixture window opened" | "the fixture container is running" | \
		"the M4 test changes are made" | "clicking marker opened its diff window" | "clicking m4-new.rs opened a second diff window" | "Open file opened m4-new.rs's file window" | \
		"clicking devcontainer-lock.json opened its diff" | "devcontainer.json opened in a file window" | \
		"marker, m4-new.rs and its file window each opened 30 pt right and down from the one before" | "the M4 Markdown and HTML files are made" | \
		"m4-notes.md opens with its first line added" | "m4-page.html, with a 15,000-character line, opens with its last line" | "the M4 test files are deleted" | \
		"the Terminal bar has Edit tasks.toml" | "Edit tasks.toml opens tasks.toml in a file window" | "the three sample files opened" | \
		"two project windows are open" | "three file or diff windows are open" | "Lookout uses under 70 MB" | "the M4 changes are undone" | \
		"file windows open: idle CPU is 0.0%" | "file windows open: no idle wakeups" | "one project window: idle CPU is 0.0%" | "one project window: no idle wakeups" | \
		"two project windows and three file windows: idle CPU is 0.0%" | "two project windows and three file windows: no idle wakeups" | \
		"the M6 temp folder is made" | "fixture's container is running for the budget" | "closing every window quit Lookout" | "Lookout opened again with git tracing" | \
		"the fixture window opened for the budget" | "only the fixture window is open" | "one project window uses under 40 MB" | \
		"a burst of 200 new files showed in the Changes badge" | "the burst files are gone and the Changes badge went back" | "no lasting memory growth after the burst" | \
		"the fixture-b window opened for the budget" | "README.md, samples/main.rs and samples/notes.md opened in file windows" | \
		"two project windows and three file windows are open, and nothing else" | "two project windows and three file windows use under 70 MB" | \
		"the M6 test containers and folders are removed" | "closing every window quit the app") return 0 ;;
	esac
	return 1
}
# Before the step a stopped run was on, each step only gives back its earlier result, so branches go the same way.
check() {
	$REWIND && return 1
	[ "$ONLY" = memory ] && ! memory_step "$1" && return 0
	if [ -n "${RESUME_AT:-}" ]; then
		if [ "$1" != "$RESUME_AT" ]; then
			case $(earlier "$1") in
			PASS) return 0 ;;
			FAIL) FAILED=$((FAILED + 1)) ;;
			esac
			return 1
		fi
		RESUME_AT=
		# Values kept by the steps before; read here, so nothing that ran while skipping overwrites them.
		[ -f "$STATE" ] && . "$STATE"
		echo "  resumed at: $1" >>"$RESULTS"
	fi
	echo "$1" >"$PROGRESS"
	_cmd=$2
	while true; do
		if timed "$_cmd" "${3:-30}"; then record PASS "$1"; return 0; fi
		RETRY_CMD=
		record FAIL "$1"
		[ -n "$RETRY_CMD" ] || return 1
		FAILED=$((FAILED - 1))
		_cmd=$RETRY_CMD
	done
}
# No check may take over 30 s (only the container rebuild gets more); past that, its osascript and pixel calls are killed so it fails instead of hanging.
timed() {
	_limit=$2
	_t0=$(date +%s)
	rm -f "$HERE/build/timed-out"
	_main=$$
	(sleep "$_limit"; touch "$HERE/build/timed-out"; while kill -0 "$_main" 2>/dev/null; do pkill -x osascript; pkill -f test-look.py; sleep 1; done) 2>/dev/null &
	_dog=$!
	# A return in the check code would leave timed() too and keep the watchdog killing osascript.
	_run() { eval "$1"; }
	_run "$1"
	_rc=$?
	# The timer goes before its sleep, or the sleep's end lets it mark the check as timed out.
	{ _sl=$(pgrep -P "$_dog"); kill "$_dog"; wait "$_dog"; kill $_sl; } 2>/dev/null
	SECS=$(($(date +%s) - _t0))
	if [ -e "$HERE/build/timed-out" ]; then
		rm -f "$HERE/build/timed-out"
		says "timed out" "after $_limit s"
		return 1
	fi
	return $_rc
}
skip() {
	[ -z "${RESUME_AT:-}" ] || return 0
	echo "SKIP  $1 (needs: $2)" | tee -a "$RESULTS"
}
# With the details hidden, the divider stays at the bottom of its split view; only one above that counts.
splitter() {
	lk_rect "$FW" AXSplitter changes.splitter | awk '{ printf "%d %d %d %d\n", $1, $2, $3, $4 }'
}
splitter_y() {
	splitter | awk '{ printf "%d\n", $2 + $4 / 2 }'
}
# The splitter's place is saved between runs, and the top list keeps at least 15% (split::MIN), so a drag up can stop short.
splitter_floor() {
	_top=$(lk_rect "$FW" AXScrollArea "scroll area" | awk '{ printf "%d", $2 }')
	_pct=$(lk_value "$FW" AXSplitter changes.splitter)
	echo $((_top + ($(splitter_y) - _top) * 15 / _pct))
}
# Prints PASS, FAIL or SKIP: the step's last result in this run's results.
earlier() {
	awk -v n="$1" 'index($0, "PASS  " n " [") == 1 { r = "PASS" } index($0, "FAIL  " n " [") == 1 { r = "FAIL" } index($0, "SKIP  " n " (") == 1 { r = "SKIP" } END { print r }' "$RESULTS"
}
# Saves these variables for the steps after a stop: keep NAME...
keep() {
	for _v in "$@"; do
		eval "_val=\${$_v-}"
		printf "%s='%s'\n" "$_v" "$(printf %s "$_val" | sed "s/'/'\\\\''/g")" >>"$STATE"
	done
}
dock_rect() {
	osascript -e "tell application \"System Events\" to tell process \"Dock\" to tell UI element \"${1:-Lookout}\" of list 1" -e 'set {x, y} to position' -e 'set {w, h} to size' -e 'return (x as text) & " " & y & " " & w & " " & h' -e 'end tell' 2>>"$RESULTS"
}
primary_size() {
	osascript -l JavaScript -e "ObjC.import('AppKit'); const f = \$.NSScreen.screens.objectAtIndex(0).frame; f.size.width + ' ' + f.size.height" 2>>"$RESULTS"
}
dock_on_screen() {
	r=$(dock_rect) && set -- $r $(primary_size) && [ "$1" -ge 0 ] && [ $(($1 + $3)) -le "$5" ] && [ "$2" -ge 0 ] && [ $(($2 + $4)) -le "$6" ]
}
# With more than one display the Dock stays on the display where the pointer last rested at the bottom edge.
dock_on_main() {
	dock_on_screen && return
	set -- $(primary_size)
	mouse "for (let t = 0; t < 10; t++) { ev(5, $1 / 2, $2 - 1); delay(0.1); }"
	wait_until 5 "the Dock on the main display" dock_on_screen || { says "Dock icon rect, main display size" "$(dock_rect); $(primary_size)"; false; }
}
shortcut_of() {
	lk -e "tell menu item \"$2\" of menu 1 of menu bar item \"$1\" of menu bar 1 to get {value of attribute \"AXMenuItemCmdChar\", value of attribute \"AXMenuItemCmdModifiers\"}"
}
term_area() {
	lk_elements "$1" | awk -F'\t' '$1 == "AXTextArea" { print $4, $5, $6, $7; exit }'
}
line_of() {
	sed -n "$2p" "$FIX/samples/$1" | sed 's/^[[:space:]]*//' | cut -c1-30
}
make_m4_pages() {
	printf '# Notes\n\nSome **bold**, *slant*, `code` and [link](https://example.com).\n\n- item\n' >"$FIX/m4-notes.md"
	{
		echo '<p class="a">before</p>'
		printf '<p title="long">%s</p>\n' "$(printf 'x%.0s' $(seq 15000))"
		echo '<a href="after">after</a>'
	} >"$FIX/m4-page.html"
}
m4_diff_windows() {
	# The diff and the file window share this title; System Events picks the front one, so the file window opens in front and closes after its checks.
	NW="m4-new.rs — fixture"
	VW=$NW
	NEW_OPEN=false VIEW_OPEN=false
	# After a rewind the fixture window still shows Files, from the devcontainer.json step.
	if check "clicking m4-new.rs opened a second diff window" '{ lk_windows | grep -qxF "$NW" || { lk_press "$FW" rail.changes AXRadioButton && wait_has "$FW" m4-new.rs 5 && lk_press "$FW" changes.file.m4-new.rs; }; } && lk_wait "$NW" 10'; then
		NEW_OPEN=true
		check "every line is added" 'rows=$(code_rows "$NW"); says "m4-new.rs rows" "$(printf "%s\n" "$rows" | tr "\n" "|")"; [ "$(printf "%s\n" "$rows" | grep -c "^+ ")" = 4 ] && [ "$(printf "%s\n" "$rows" | grep -c .)" = 4 ]'
		check "fn is purple and main blue" 'row_colors "$NW" "fn main() {" d38cf0 7cb4ff'
		check "let is purple and 3 orange" 'row_colors "$NW" "let n = 3;" d38cf0 f5a35a'
		check "the comment is gray, with no keyword color" 'row_colors "$NW" "// hi" 7a7a82 && ! row_colors "$NW" "// hi" d38cf0'
		if check "Open file opened m4-new.rs's file window" '{ [ "$(lk_windows | grep -cxF "$VW")" = 2 ] || lk_press "$NW" diff.openFile; } && wait_until 10 "a second m4-new.rs window" "[ \"\$(lk_windows | grep -cxF \"\$VW\")\" = 2 ]"'; then
			VIEW_OPEN=true
			check "every line has the added bar" '[ "$(code_rows "$VW" | grep -c "^+ ")" = 4 ]'
			check "the bars are green, at the left of every line" 'code_rects "$VW" | while read -r x y w h; do has_color "$x $y 8 $h" 81b88b || has_color "$x $y 8 $h" 5fd07a || exit 1; done'
			check "it has line numbers and syntax colors" 'has_color "$(at "$(code_rects "$VW" | head -1)" x y 70 h)" 7a7a82 && row_colors "$VW" "fn main() {" d38cf0 7cb4ff'
			check "the file window has no switch" '! lk_find "$VW" AXRadioButton diff.inline | grep -q .'
			check "m4-new.rs's file window closed, so only its diff has that title" 'lk_close "$VW"; wait_until 10 "one m4-new.rs window" "[ \"\$(lk_windows | grep -cxF \"\$VW\")\" = 1 ]" && lk_find "$NW" AXRadioButton diff.inline | grep -q .'
		fi
	fi
	LW="devcontainer-lock.json — fixture"
	if check "clicking devcontainer-lock.json opened its diff" '{ lk_windows | grep -qxF "$LW" || lk_press "$FW" changes.file..devcontainer/devcontainer-lock.json; } && lk_wait "$LW" 10'; then
		check "every line is removed" '[ -z "$(code_rows "$LW" | grep -v "^− ")" ] && [ -n "$(code_rows "$LW")" ]'
		# The thin − is anti-aliased to about a94747, too dim to match ff6b6b, so its column is read for red at all.
		check "removed lines are on dark red with a red −" 'r=$(code_rects "$LW" | head -1) && share_over "$r" 2c1214 0.3 && [ "$(look_at hues "$(at "$r" "x + 80" y 22 h)")" = red ]'
		check "it has no Open file button" '! lk_find "$LW" AXButton diff.openFile | grep -q .'
		check "in Side by side the right side is empty all the way down" 'lk_press "$LW" diff.split AXRadioButton && wait_until 5 "Side by side" "[ -z \"\$(code_rows \"\$LW\" | grep -v \" │ ▨\$\")\" ]"'
		check "and hatched all the way down" 'code_rects "$LW" | while read -r x y w h; do [ "$(look_at stripes "$((x + w / 2 + 80)) $y $((w / 2 - 100)) $h")" -ge 6 ] || exit 1; done'
	fi
	DW="devcontainer.json — fixture"
	if check "devcontainer.json opened in a file window" 'lk_windows | grep -qxF "$DW" || { lk_press "$FW" rail.files AXRadioButton && { [ -n "$(lk_find "$FW" AXButton files.file..devcontainer/devcontainer.json)" ] || lk_press "$FW" files.folder..devcontainer; } && lk_press "$FW" files.file..devcontainer/devcontainer.json; }; lk_wait "$DW" 10'; then
		check "it has no change bars" '[ -z "$(code_rows "$DW" | grep -v "^  ")" ]'
		check "in devcontainer.json, keys are blue and strings green" 'row_colors "$DW" "\"name\": \"lookout-gate-fixture\"" 7cb4ff a5d68a'
		SZW=$DW
		text_size_checks "devcontainer.json file window"
		check "the pointer is an I-beam over the code" 'rows=$(code_rects "$DW"); read_rect "$(echo "$rows" | sed -n 2p)"; x_mid=$((RX + 140)) y2=$((RY + RH / 2)); y4=$(echo "$rows" | sed -n 4p | awk "{ print int(\$2 + \$4 / 2) }"); keep x_mid y2 y4; move_to "$x_mid" "$y2" && wait_until 3 "the I-beam" "cursor_is IBeamCursor"'
		# The drag and copy are inside the check, so a retry does them again; the click first clears a selection a drag could start inside.
		# Row 3 is read after the copy: right after the window becomes key its rows can be read again.
		check "dragging across three lines copies from the start point to the end point" 'to_key "$DW" && mouse "ev(1, $x_mid, $y4); ev(2, $x_mid, $y4); delay(0.2);" && copied_after drag "$x_mid" "$y2" "$x_mid" "$y4"; says "row 3 shows the selection" "$(has_color "$(code_rects "$DW" | sed -n 3p)" 264f78 && echo yes || echo no)"; line3=$(code_rows "$DW" | sed -n 3p | cut -c3-); says "drag copy" "$(pbpaste | tr "\n" "|")"; says "row 2 and row 3 text" "$(code_rows "$DW" | sed -n 2p) | $line3"; says "front, drag from and to, rows 2 and 4 now" "$(front_window) | $x_mid $y2 → $x_mid $y4 | $(code_rects "$DW" | sed -n 2p) / $(code_rects "$DW" | sed -n 4p)"; [ "$(pbpaste | wc -l | tr -d " ")" = 2 ] && [ "$(pbpaste | sed -n 2p | trim_start)" = "$(printf %s "$line3" | trim_start)" ] && code_rows "$DW" | sed -n 2p | cut -c3- | grep -qF -- "$(pbpaste | head -1)"'
		check "the selection shows on blue across the lines" 'has_color "$(code_rects "$DW" | sed -n 3p)" 264f78'
		# A retry finds the window already 220 pt tall, so the size to go back to is read only once.
		check "holding the mouse below the window kept scrolling and selecting" '[ -n "${dsize:-}" ] || dsize=$(size_of "$DW"); lk -e "set size of window \"$DW\" to {${dsize% *}, 220}" >/dev/null; shown=$(code_rects "$DW" | wc -l | tr -d " "); dpos=$(lk_position "$DW"); keep dsize shown dpos; read_rect "$(code_rects "$DW" | head -1)"; copied_after drag $((RX + 20)) $((RY + RH / 2)) $((RX + 20)) $((${dpos#* } + 280)) 2; says "lines copied and shown" "$(pbpaste | awk "END { print NR }"), $shown"; [ "$(pbpaste | awk "END { print NR }")" -ge "$shown" ]'
		# The drag starts before the last row's text, so every row above it is copied but not that row.
		check "holding it above the window scrolled back up and selected" 'read_rect "$(code_rects "$DW" | tail -1)" && copied_after drag $((RX + 20)) $((RY + RH / 2)) $((RX + 20)) $((${dpos#* } - 40)) 2 && says "copied lines, first and last" "$(pbpaste | awk "END { print NR }") | $(pbpaste | head -1) | $(pbpaste | tail -1)" && [ "$(pbpaste | awk "END { print NR }")" -ge $((shown - 1)) ] && [ "$(pbpaste | head -1)" = "$(code_rows "$DW" | head -1 | cut -c3-)" ]'
		# Every row is listed to accessibility, even scrolled out of view, so "grew" means more rows than the 220 pt window can hold.
		check "the wheel scrolled and the selection grew while the button was down" 'release_mouse; read_rect "$(code_rects "$DW" | head -1)" && copied_after hold_and_scroll $((RX + 20)) $((RY + RH / 2)) && held=$(pbpaste) && keep held && says "copied lines, rows the window holds" "$(echo "$held" | wc -l) | $((220 / RH))" && [ "$(echo "$held" | wc -l)" -gt $((220 / RH)) ]'
		check "the selection stayed after letting go and scrolling" 'read_rect "$(code_rects "$DW" | head -1)"; copied_after scroll_wheel $((RX + 20)) $((RY + RH / 2)); [ "$(pbpaste)" = "$held" ]'
		# The drags left the view scrolled down, so it goes back to the top; x + 160 is inside "name" on row 2.
		check "double-click selects a word" 'lk -e "set size of window \"$DW\" to {${dsize% *}, ${dsize#* }}" >/dev/null; line2=$(code_rows "$DW" | sed -n 2p | cut -c3-); keep line2; lk_front "$DW" && dpos=$(lk_position "$DW") && scroll_wheel $((${dpos% *} + 300)) $((${dpos#* } + 200)) 5000 && read_rect "$(code_rects "$DW" | sed -n 2p)" && copied_after click_at $((RX + 160)) $((RY + RH / 2)) 2; says "double-click copied" "$(pbpaste)"; pbpaste | grep -qx "[[:alnum:]_-][[:alnum:]_-]*" && echo "$line2" | grep -qF -- "$(pbpaste)"'
		check "triple-click selects the whole line" 'read_rect "$(code_rects "$DW" | sed -n 2p)"; copied_after click_at $((RX + 160)) $((RY + RH / 2)) 3; says "triple-click copied" "$(pbpaste)"; [ "$(pbpaste | sed "/^\$/d" | trim_start)" = "$(echo "$line2" | trim_start)" ]'
		check "Command-A selects every line" 'copied_after lk_key "$DW" a "command down"; [ "$(pbpaste)" = "$(cat "$FIX/.devcontainer/devcontainer.json")" ]'
	fi
	if $NEW_OPEN; then
		# The first click on a window that was just raised only makes it key, so a click goes before the drag.
		check "dragging on the right half copies only from the right half" 'lk_press "$NW" diff.split AXRadioButton && wait_until 5 "Side by side" "[ \"\$(lk_value \"\$NW\" AXRadioButton diff.split)\" = 1 ]" && wait_until 5 "the rows in two columns" "code_rows \"\$NW\" | head -1 | grep -qF \" │ \"" && to_key "$NW" && rows=$(code_rects "$NW") && read_rect "$(echo "$rows" | head -1)" && y3=$(echo "$rows" | sed -n 3p | awk "{ print int(\$2 + \$4 / 2) }") && right=$((RX + RW * 3 / 4)) && mouse "ev(1, $right, $y3); ev(2, $right, $y3); delay(0.2);" && copied_after drag $right $((RY + RH / 2)) $right "$y3"; says "row 2 right half shows the selection" "$(read_rect "$(echo "$rows" | sed -n 2p)" && has_color "$((RX + RW / 2 + 40)) $RY $((RW / 2 - 40)) $RH" 264f78 && echo yes || echo no)"; says "rows 1 and 3, front, right half copy" "$(echo "$rows" | sed -n 1p) / $(echo "$rows" | sed -n 3p) | $(front_window) | $(pbpaste | tr "\n" "|")"; says "row texts, window, screen" "$(code_rows "$NW" | head -3 | tr "\n" "|") / $(win_rect "$NW") / $(screen_size)"; [ "$(pbpaste | wc -l | tr -d " ")" = 2 ] && pbpaste | while IFS= read -r l; do grep -qF -- "$l" "$FIX/m4-new.rs" || exit 1; done'
		check "only the right half shows the selection" 'read_rect "$(code_rects "$NW" | sed -n 2p)"; has_color "$((RX + RW / 2 + 40)) $RY $((RW / 2 - 40)) $RH" 264f78 && ! has_color "$((RX + 40)) $RY $((RW / 2 - 80)) $RH" 264f78'
		check "the m4-new.rs diff is back on Inline" 'lk_press "$NW" diff.inline AXRadioButton && wait_until 5 "Inline" "[ \"\$(lk_value \"\$NW\" AXRadioButton diff.inline)\" = 1 ]"'
	fi
}
# Closed windows make each opening step open its window again.
close_m4_windows() {
	for _w in "$NW" "$VW" "$LW" "$DW"; do
		lk_windows | grep -qxF "$_w" && lk_close "$_w"
	done
	wait_until 10 "the m4 windows to close" '! lk_windows | grep -qxF -e "$NW" -e "$VW" -e "$LW" -e "$DW"'
}
tgit() { git -c user.name="Lookout Test" -c user.email=test@example.invalid "$@"; }
# Makes M5's test remote and branches, keeping what m5_cleanup needs to put the fixture back.
m5_setup() {
	m5_cleanup
	# A stop file left in it would end the network watcher at once.
	rm -rf "$TMP"
	mkdir -p "$TMP" || return 1
	FIX_URL=$(git -C "$FIX" remote get-url origin)
	FIX_BRANCH=$(git -C "$FIX" branch --show-current)
	FIX_HEAD=$(git -C "$FIX" rev-parse HEAD)
	keep FIX_URL FIX_BRANCH FIX_HEAD
	git clone -q --bare "$FIX" "$BARE" &&
		git -C "$FIX" remote set-url origin "$BARE" &&
		git -C "$FIX" switch -q -c m5-test &&
		git -C "$FIX" push -q -u origin m5-test &&
		git -C "$FIX" switch -q -c m5-side &&
		echo side >"$FIX/m5-side.txt" &&
		tgit -C "$FIX" add m5-side.txt &&
		tgit -C "$FIX" commit -qm "Add a side file" &&
		git -C "$FIX" switch -q m5-test &&
		echo main >"$FIX/m5-main.txt" &&
		tgit -C "$FIX" add m5-main.txt &&
		tgit -C "$FIX" commit -qm "Add a main file" &&
		tgit -C "$FIX" merge -q --no-ff -m "Merge the side branch" m5-side &&
		git -C "$FIX" push -q || return 1
	# A slow push keeps the spinner up long enough to see.
	printf '#!/bin/sh\nsleep 3\n' >"$BARE/hooks/pre-receive"
	chmod +x "$BARE/hooks/pre-receive"
	echo changed >>"$FIX/mount/marker"
	SIDE=$(git -C "$FIX" rev-parse --short=7 m5-side)
	SIDE_PARENT=$(git -C "$FIX" rev-parse --short=7 m5-side~1)
	MERGE=$(git -C "$FIX" rev-parse --short=7 HEAD)
	keep SIDE SIDE_PARENT MERGE
}
m5_cleanup() {
	[ -n "${FIX_URL:-}" ] || return 0
	[ -d "$TMP" ] && touch "$TMP/stop"
	# After `git submodule update` the fixture is on a detached HEAD, with no branch to go back to.
	if [ -n "$FIX_BRANCH" ]; then
		git -C "$FIX" switch -q -f "$FIX_BRANCH"
	else
		git -C "$FIX" switch -q -f --detach "$FIX_HEAD"
	fi
	rm -f "$FIX"/m5-*.txt
	git -C "$FIX" branch -q -D m5-test m5-side 2>/dev/null
	git -C "$FIX" branch -q -dr origin/m5-test origin/m5-side 2>/dev/null
	git -C "$FIX" remote set-url origin "$FIX_URL"
	rm -rf "$TMP"
	FIX_URL=
	keep FIX_URL
}
# Lookout's git runs as its children; git-remote-* and ssh run under those.
lookout_net() {
	ps -ax -o pid=,ppid=,command= | awk -v root="$1" '
		{ pid[NR] = $1; ppid[NR] = $2; c = $0; sub(/^ *[0-9]+ +[0-9]+ +/, "", c); cmd[NR] = c }
		END {
			mine[root] = 1
			do { grew = 0; for (i = 1; i <= NR; i++) if (!(pid[i] in mine) && (ppid[i] in mine)) { mine[pid[i]] = 1; grew = 1 } } while (grew)
			for (i = 1; i <= NR; i++) {
				if (!(pid[i] in mine)) continue
				c = cmd[i]
				if (c ~ /git-remote-/ || c ~ /(^|\/)ssh / || (c ~ /(^|\/)git / && c ~ / (fetch|pull|push)( |$)/)) print c
			}
		}'
}
# Logs Lookout's network git to $NETLOG until $TMP/stop shows. A stop verdict ends it, so the step that reads the log starts it again.
net_watch() {
	[ -f "$TMP/net.pid" ] && kill -0 "$(cat "$TMP/net.pid")" 2>/dev/null && return 0
	touch "$NETLOG" || return 1
	(while [ ! -f "$TMP/stop" ]; do lookout_net "$1" >>"$NETLOG"; sleep 0.2; done) 2>/dev/null &
	echo $! >"$TMP/net.pid"
}
m6_cleanup() {
	stop_fixb
	docker rm -f lookout-port-holder >/dev/null 2>&1
	docker ps -aq --filter "label=devcontainer.local_folder=$PORTP" | xargs docker rm -f >/dev/null 2>&1
	rm -rf "$FIX/m6-burst" "$TMP6" "$PORTP" "$BIG"
	[ ! -e "$PORTP" ] && [ ! -e "$BIG" ]
}
stop_fixb() {
	docker ps -q --filter "label=devcontainer.local_folder=$FIXB" | xargs docker stop >/dev/null 2>&1
	[ -z "$(docker ps -q --filter "label=devcontainer.local_folder=$FIXB")" ]
}
# While a window of a project is in front, one child waits for session changes, and while its container runs, one waits for its servers; they are not counted.
lookout_children() {
	ps -ax -o ppid=,command= | awk -v p="$1" '$1 == p && !/ inotifyd / && !/ exec -i -u /' | wc -l | tr -d ' '
}
ports_log() {
	echo "containers ($1):" >>"$RESULTS"
	for c in $(docker ps -aq --filter label=devcontainer.local_folder); do
		docker inspect --format '  {{index .Config.Labels "devcontainer.local_folder"}} {{.State.Status}} made-with: {{range $p, $b := .HostConfig.PortBindings}}{{range $b}}{{.HostPort}}->{{$p}} {{end}}{{end}}' "$c" >>"$RESULTS"
	done
}
fix_host() {
	docker ps -aq --filter "label=devcontainer.local_folder=$FIX" | head -1 |
		xargs docker inspect --format '{{range $p, $b := .HostConfig.PortBindings}}{{range $b}}{{.HostPort}} {{end}}{{end}}' 2>/dev/null | tr -d ' '
}
fixture_id() {
	docker ps -q --filter "label=devcontainer.local_folder=$FIX" | head -1
}
in_fixture() {
	docker exec -d -u vscode "$(fixture_id)" "$@"
}
end_server() {
	docker exec "$(fixture_id)" pkill -f "http.server $1" 2>/dev/null
	wait_until 5 "the server on $1 to end" "! docker exec \"\$(fixture_id)\" pgrep -f \"http.server $1\" >/dev/null"
}
hold_port() {
	nc -z 127.0.0.1 18182 || { nc -kl 127.0.0.1 18182 >/dev/null 2>&1 & }
	wait_until 5 "port 18182 to be held" "nc -z 127.0.0.1 18182"
}
# The status dot's value: reading, running, stopped, or the action in progress (starting, stopping).
container_status() {
	lk_value "$1" AXStaticText window.containerStatus
}
# The status reads "reading" until the first state read, so it is awaited before deciding to press Start.
start_container() {
	wait_until 10 "the container state" "s=\$(container_status \"$1\"); [ -n \"\$s\" ] && [ \"\$s\" != reading ]" || return 1
	st=$(container_status "$1")
	says "container status" "$st"
	# The toolbar's Start is a segment of the Start | Restart group, so it has a name but no id.
	[ "$st" = running ] || [ "$st" = starting ] || lk_press "$1" Start
}
refreshed_listening() {
	lk_front "$FW"
	lk -e 'keystroke "r" using command down' >/dev/null
	[ "$(lk_label "$FW" AXGroup ports.18080)" = "localhost:18080, listening" ]
}
# Safari's own new-window command, since with "Prefer tabs" on Command-N adds a tab; Lookout's page then opens as a tab in Safari's front window, the new one.
listing_window() {
	# A retry keeps the window made by the first try.
	if [ -z "${safari_win:-}" ]; then
		safari_n=$(safari_count)
		safari_win=$(osascript -e 'tell application "Safari"' -e 'make new document' -e 'activate' -e 'return id of front window' -e 'end tell') || return 1
		keep safari_n safari_win
	fi
	safari_tab | grep -q "^Directory listing" || lk_press "$FW" ports.18080.open || return 1
	wait_until 10 "the Directory listing tab in the new Safari window" "safari_tab | grep -q \"^Directory listing\""
	says "Safari windows before and now, tabs in the new window, its front tab" "$safari_n, $(safari_count), $(osascript -e "tell application \"Safari\" to count tabs of window id $safari_win"), $(safari_tab)"
	[ "$(safari_count)" -gt "$safari_n" ] && safari_tab | grep -q "^Directory listing"
}
safari_count() {
	osascript -e 'tell application "Safari" to count windows' 2>/dev/null || echo 0
}
safari_tab() {
	osascript -e "tell application \"Safari\" to get name of current tab of window id $safari_win" 2>/dev/null
}
# Prints the new Safari window's top-left corner as "x y", like lk_position.
safari_position() {
	osascript -e "tell application \"Safari\" to get bounds of window id $safari_win" | awk -F', ' '{ print $1, $2 }'
}
safari_move() {
	osascript -e "tell application \"Safari\"" -e "set b to bounds of window id $safari_win" -e "set bounds of window id $safari_win to {$1, $2, $1 + (item 3 of b) - (item 1 of b), $2 + (item 4 of b) - (item 2 of b)}" -e "end tell" >/dev/null
}
# Closes only the window the test made, by its id, so Safari's other windows stay open.
close_browser_window() {
	osascript -e "tell application \"Safari\" to close window id $safari_win" >/dev/null
	wait_until 5 "the new Safari window to close" "[ \"\$(safari_count)\" -le $safari_n ]"
	says "Safari windows before the test and now" "$safari_n, $(safari_count)"
	[ "$(safari_count)" -le "$safari_n" ]
}
menu_is() {
	got=$(lk_menu_items "$1")
	[ "$got" = "$2" ] && return 0
	printf '%s menu:\n%s\n' "$1" "$got" | sed 's/^/  /' >>"$RESULTS"
	return 1
}
in_keychain() {
	security find-generic-password -s "Lookout environment" -a "$1" >/dev/null 2>&1
}
# Types a name and a value in the Settings window and presses Return: add_variable NAME VALUE.
add_variable() {
	lk_front Settings
	lk -e 'tell window "Settings"' -e 'repeat with e in (entire contents as list)' -e 'try' -e 'if value of attribute "AXIdentifier" of e is "settings.name" then set value of attribute "AXFocused" of e to true' -e 'end try' -e 'end repeat' -e 'end tell' -e 'keystroke "a" using command down' -e "keystroke \"$1\"" -e 'key code 48' -e 'keystroke "a" using command down' -e "keystroke \"$2\"" -e 'key code 36' >/dev/null
}
make_portp() {
	rm -rf "$PORTP"
	mkdir -p "$PORTP/.devcontainer" || return 1
	printf '{ "image": "mcr.microsoft.com/devcontainers/base:alpine", "onCreateCommand": "test -s /usr/local/share/ca-certificates/lookout-proxy.crt && printenv NODE_EXTRA_CA_CERTS >/tmp/certificate-first || true", "appPort": ["18090:8080"], "containerEnv": { "LOOKOUT_TEST": "${localEnv:LOOKOUT_TEST}", "LOOKOUT_PLAIN": "${localEnv:LOOKOUT_PLAIN}" } }\n' >"$PORTP/.devcontainer/devcontainer.json"
	echo "Its container is kept when stopped, so Start restarts it." >"$PORTP/README.md"
	# A hook blocks commits on main, so the temp repos use their own branch.
	git -C "$PORTP" init -q -b lookout-test &&
		git -C "$PORTP" add -A &&
		tgit -C "$PORTP" commit -qm "port test"
}
make_badimg() {
	rm -rf "$BADIMG"
	mkdir -p "$BADIMG/.devcontainer" || return 1
	printf '{ "image": "lookout-test-missing-image:none" }\n' >"$BADIMG/.devcontainer/devcontainer.json"
	git -C "$BADIMG" init -q -b lookout-test &&
		git -C "$BADIMG" add -A &&
		tgit -C "$BADIMG" commit -qm "missing image test"
}
START_FAILED="Couldn't start the container"
start_fails() {
	_sf=$1
	wait_until 10 "the container state" 's=$(container_status "$_sf"); [ -n "$s" ] && [ "$s" != reading ]' || return 1
	if [ -z "$(lk_find "$1" AXGroup "$START_FAILED")" ] && [ "$(container_status "$1")" != starting ]; then
		lk_press "$1" Start || return 1
	fi
	# Pulling the missing image can take a while; a running container ends the wait at once, since then the start did not fail.
	wait_until 60 "the $START_FAILED toast" '[ -n "$(lk_find "$_sf" AXGroup "$START_FAILED")" ] || [ "$(container_status "$_sf")" = running ]'
	says "container status" "$(container_status "$1")"
	[ -n "$(lk_find "$1" AXGroup "$START_FAILED")" ] && hold_toast "$1" "$START_FAILED"
}
# The 6 s hide timer stops only when the pointer moves into the toast, so it comes in from the left.
hold_toast() {
	lk_front "$1"
	read_rect "$(lk_rect "$1" AXGroup "$2" | awk '{ printf "%d %d %d %d\n", $1, $2, $3, $4 }')"
	says "\"$2\" toast at" "$RX $RY $RW $RH"
	[ "$RW" -gt 0 ] || return 1
	move_to $((RX - 40)) $((RY + RH / 2)) && move_to $((RX + RW / 2)) $((RY + RH / 2))
}
# An earlier toast would pass for the new one; with the pointer off it, it hides by itself if the press closed another toast.
toast_closed() {
	_tc=$1 _tt=$2
	if [ -n "$(lk_find "$1" AXGroup "$2")" ]; then
		read_rect "$(lk_rect "$1" AXGroup "$2" | awk '{ printf "%d %d %d %d\n", $1, $2, $3, $4 }')"
		[ "$RW" -gt 0 ] && move_to $((RX - 40)) $((RY + RH / 2))
		ax press "$1" AXButton toast.close >/dev/null
	fi
	wait_until 10 "the \"$2\" toast to close" '[ -z "$(lk_find "$_tc" AXGroup "$_tt")" ]'
}
make_big() {
	rm -rf "$BIG"
	mkdir -p "$BIG/.devcontainer" "$BIG/src" || return 1
	printf '{ "image": "alpine" }\n' >"$BIG/.devcontainer/devcontainer.json"
	i=0
	while [ $i -lt 50 ]; do
		mkdir -p "$BIG/src/d$i"
		j=0
		while [ $j -lt 100 ]; do echo "$i $j" >"$BIG/src/d$i/f$j.txt"; j=$((j + 1)); done
		i=$((i + 1))
	done
	# A background gc after the big commit kept writing into .git while cleanup removed the folder.
	git -C "$BIG" init -q -b lookout-test &&
		git -C "$BIG" config gc.auto 0 &&
		git -C "$BIG" config maintenance.auto false &&
		git -C "$BIG" add -A &&
		tgit -C "$BIG" commit -qm "5,000 files"
}
git_status_runs() {
	grep -c 'trace: built-in: git status' "$TRACE"
}
git_status_times() {
	grep 'trace: built-in: git status' "$TRACE" | cut -c1-15 | tr '\n' ' '
}
written_at() {
	python3 -c 'import os, sys, datetime; print(" → ".join(datetime.datetime.fromtimestamp(os.stat(p).st_mtime).strftime("%H:%M:%S.%f") for p in sys.argv[1:]))' "$@"
}
changes_badge() {
	lk_badge "$FW" rail.changes
}
app_pid() {
	pgrep -x Lookout
}
# On a locked screen a new app does not finish launching, so it shows no window.
screen_locked() {
	ioreg -n Root -d1 -a | grep -A1 CGSSessionScreenIsLocked | grep -q true
}
front_window() {
	osascript -e 'tell application "System Events"' -e 'set p to first process whose frontmost is true' -e 'if name of p is not "Lookout" then return ""' -e 'try' -e 'return name of window 1 of p' -e 'end try' -e 'return ""' -e 'end tell' 2>/dev/null
}
wait_for_quit() {
	i=0
	while [ -n "$(app_pid)" ] && [ $i -lt "${1:-10}" ]; do
		sleep 1
		i=$((i + 1))
	done
	[ -z "$(app_pid)" ]
}
lk() {
	osascript -e 'tell application "System Events" to tell process "Lookout"' "$@" -e 'end tell' 2>>"$RESULTS"
}
lk_windows() {
	lk -e 'set out to ""' -e 'repeat with w in windows' -e 'set out to out & name of w & linefeed' -e 'end repeat' -e 'return out' | sed '/^$/d'
}
# wait_until seconds "what" "command": each try can take seconds, so the limit is clock time, not a count of tries.
# The command runs here, so callers put their own arguments into it before passing it.
wait_until() {
	end=$(($(date +%s) + $1))
	while ! eval "$3"; do
		now=$(date +%s)
		if [ "$now" -ge "$end" ]; then
			printf '\r\033[K'
			return 1
		fi
		printf '\r\033[K%sWaiting up to %s s for %s (%s s left)%s' "$YELLOW" "$1" "$2" $((end - now)) "$RESET"
		sleep 1
	done
	printf '\r\033[K'
}
lk_wait() {
	wait_until "${2:-60}" "the window \"$1\"" "lk_windows | grep -qxF \"$1\""
}
lk_close() {
	lk -e "click (first button of window \"$1\" whose subrole is \"AXCloseButton\")" >/dev/null
}
lk_close_all() {
	i=0
	while [ -n "$(app_pid)" ] && [ -n "$(lk_windows)" ] && [ $i -lt 30 ]; do
		lk -e 'click (first button of window 1 whose subrole is "AXCloseButton")' >/dev/null
		sleep 0.5
		i=$((i + 1))
	done
}
lk_front() {
	lk -e 'set frontmost to true' -e "perform action \"AXRaise\" of window \"$1\"" >/dev/null
}
lk_menu() {
	lk -e 'set frontmost to true' -e "click menu item \"$2\" of menu 1 of menu bar item \"$1\" of menu bar 1" >/dev/null
}
# Open Project… with a folder already in the list only opens its window, so this opens any project.
lk_open_project() {
	lk_menu File "Open Project…"
	open_panel_pick "$1"
}
# Picks a file or folder in the Open panel that the step before brought up.
open_panel_pick() {
	wait_until 10 "the Open panel" "lk_windows | grep -qx Open" || { echo "no Open panel to pick $1 in" >>"$RESULTS"; return 1; }
	lk -e 'set frontmost to true' -e 'keystroke "g" using {command down, shift down}' >/dev/null
	wait_until 10 "the Go to folder sheet" "[ \"\$(lk -e 'exists sheet 1 of window \"Open\"')\" = true ]" || { open_failed "no Go to folder sheet after Shift-Cmd-G"; return 1; }
	# Typing the path key by key drops letters, so the field's value is set and read back.
	lk -e "set value of text field 1 of sheet 1 of window \"Open\" to \"$1\"" >/dev/null
	typed=$(lk -e 'get value of text field 1 of sheet 1 of window "Open"')
	says "Go to folder field" "$typed"
	[ "$typed" = "$1" ] || { open_failed "the Go to folder field holds '$typed', not $1"; return 1; }
	lk -e 'set frontmost to true' -e 'keystroke return' >/dev/null
	wait_until 10 "the Go to folder sheet to close" "[ \"\$(lk -e 'exists sheet 1 of window \"Open\"')\" = false ]" || { open_failed "the Go to folder sheet stayed open after typing $1"; return 1; }
	lk -e 'set frontmost to true' -e 'keystroke return' >/dev/null
	wait_until 10 "the Open panel to close" "! lk_windows | grep -qx Open" || { open_failed "the Open panel stayed open after Return"; return 1; }
}
open_failed() {
	echo "$1; front app: $(osascript -e 'tell application "System Events" to get name of first process whose frontmost is true'); Lookout windows: $(lk_windows | tr '\n' ',')" >>"$RESULTS"
	lk_dump Open
	lk -e 'key code 53' -e 'delay 0.5' -e 'key code 53' >/dev/null
}
# test-ax.js reads the window in this process with one request per element, not one AppleEvent per element and property.
ax() {
	osascript -l JavaScript "$HERE/test-ax.js" "$1" "$(app_pid)" "$2" "${3:-}" "${4:-}" 2>>"$RESULTS"
}
# Prints role, text, description, x, y, width and height of every element in the window, tab-separated.
# A multi-line text, such as an error, is joined into one line so each element stays on one line.
lk_elements() {
	ax dump "$1"
}
marker_again() {
	lk_front "$FW"
	wait_until 5 "the project window in front" "[ \"\$(front_window)\" = \"\$FW\" ]" || { marker_failed; return 1; }
	_sel=$(lk_elements "$FW" | awk -F'\t' '$1 == "AXRadioButton" && $2 == "1" && $8 ~ /^history\.commit\./ { print $8; exit }')
	if [ -n "$_sel" ]; then
		says "a selected commit hides the Changes list, so it is pressed again" "$_sel"
		lk_press "$FW" "$_sel" AXRadioButton || return 1
	fi
	wait_until 5 "marker in the Changes list" '[ -n "$(lk_rect "$FW" AXButton changes.file.mount/marker)" ]' || { marker_failed; return 1; }
	# The Changes list is short, so marker can sit below its visible part, where its position is over the history list.
	_pass=0
	while true; do
		read_rect "$(lk_rect "$FW" AXScrollArea "scroll area" | awk '{ printf "%d %d %d %d\n", $1, $2, $3, $4 }')"
		_ax=$RX _ay=$RY _aw=$RW _ah=$RH
		read_rect "$(lk_rect "$FW" AXButton changes.file.mount/marker | awk '{ printf "%d %d %d %d\n", $1, $2, $3, $4 }')"
		[ "$RY" -ge "$_ay" ] && [ $((RY + RH)) -le $((_ay + _ah)) ] && break
		_pass=$((_pass + 1))
		[ $_pass -gt 5 ] && { says "marker row; Changes list" "$RX $RY $RW $RH; $_ax $_ay $_aw $_ah"; marker_failed; return 1; }
		scroll_wheel $((_ax + _aw / 2)) $((_ay + _ah / 2))
	done
	says "marker row inside the Changes list after scrolling" "$_pass times"
	click_at $((RX + RW / 2)) $((RY + RH / 2)) &&
		wait_until 5 "marker in front" "[ \"\$(front_window)\" = \"\$MW\" ]" &&
		[ "$(lk_windows | grep -cxF "$MW")" = 1 ] && return 0
	marker_failed
	return 1
}
marker_failed() {
	says "front window; windows" "$(front_window); $(lk_windows | tr '\n' ';')"
	lk_elements "$FW" | awk -F'\t' '$1 != "AXStaticText" && $1 != "AXImage" && $1 != "AXGroup" { printf "  %s | %s | %s | %s,%s %sx%s | %s\n", $1, $2, $3, $4, $5, $6, $7, $8 }' | head -80 >>"$RESULTS"
}
# Prints "x y", the centre on screen, of each element in the window with this role whose text or description matches.
lk_find() {
	ax find "$1" "$2" "$3"
}
# Prints title, x, y, width and height of each item of the open pop-up menu.
lk_popup() {
	ax menu ""
}
# Prints the value of the element with this role and name, such as a rail item's selected state.
lk_value() {
	ax value "$1" "$2" "$3"
}
# Prints the accessibility label of the element with this role and name or id.
lk_label() {
	ax label "$1" "$2" "$3"
}
# Prints true or false: whether the control with this role and name or id can be used.
lk_enabled() {
	ax enabled "$1" "$2" "$3"
}
# Prints the rail item's badge, or nothing when it is hidden.
lk_badge() {
	ax badge "$1" AXRadioButton "$2"
}
# Prints the state of a Terminal row, such as stopped or detached: row_state WINDOW task|session NAME.
row_state() {
	lk_label "$1" AXGroup "terminal.$2.$3" | sed 's/.*, //'
}
# Waits up to $3 seconds (default 10) for the Changes row of path $1 to say change $2, such as modified.
change_is() {
	_c="$1, $2"
	wait_until "${3:-10}" "$_c in Changes" '[ "$(lk_label "$FW" AXButton "changes.file.${_c%, *}")" = "$_c" ]' || { says "changes.file.$1" "$(lk_label "$FW" AXButton "changes.file.$1")";  return 1; }
}
# True when some element's text or description in the window contains this text.
lk_has() {
	lk_elements "$1" | awk -F'\t' -v n="$2" 'index($2, n) || index($3, n) { found = 1 } END { exit !found }'
}
# A press through accessibility would wait until the menu closes, so the "…" button gets a mouse click.
remove_project() {
	_more=$(lk_find Projects AXButton "projects.more.$1")
	says "projects.more.$1 at" "${_more:-none}"
	[ -n "$_more" ] || return 1
	lk_front Projects
	# shellcheck disable=SC2086
	click_at $_more
	wait_until 5 "the row menu" '[ -n "$(lk_popup)" ]' || return 1
	lk -e 'key code 125' -e 'keystroke return' >/dev/null
	wait_until 10 "$1 to leave the list" "[ -z \"\$(lk_find Projects AXButton \"projects.open.$1\")\" ]"
}
# Prints each item of a menu as "name|key|modifiers" (a line is "-", modifiers 1 means Shift and Command), opening it first so the Window menu fills its list.
# macOS adds hidden Option items (Close All, Quit and Keep Windows), so those are left out.
lk_menu_items() {
	lk -e 'set frontmost to true' -e "click menu bar item \"$1\" of menu bar 1" -e "repeat until exists menu 1 of menu bar item \"$1\" of menu bar 1" -e 'end repeat' -e 'set out to ""' \
		-e "repeat with m in menu items of menu 1 of menu bar item \"$1\" of menu bar 1" \
		-e 'set n to name of m' -e 'if n is missing value then set n to "-"' \
		-e 'set k to ""' -e 'try' -e 'set k to value of attribute "AXMenuItemCmdChar" of m' -e 'end try' -e 'if k is missing value then set k to ""' \
		-e 'set d to ""' -e 'try' -e 'set d to value of attribute "AXMenuItemCmdModifiers" of m' -e 'end try' \
		-e 'if k is "" then set d to ""' \
		-e 'set out to out & n & "|" & k & "|" & d & linefeed' -e 'end repeat' -e 'key code 53' -e 'return out' | sed '/^$/d; /^Close All|/d; /^Quit and Keep Windows|/d' | awk -F'|' -v OFS='|' '{ $2 = tolower($2) } 1'
}
# Prints "x y", the top left corner of the window on screen.
# Prints "x y" of every window with this title, front first.
lk_positions() {
	lk -e 'set out to ""' -e "repeat with w in (windows whose name is \"$1\")" -e 'set {x, y} to position of w' -e 'set out to out & x & " " & y & linefeed' -e 'end repeat' -e 'return out' | sed '/^$/d'
}
lk_position() {
	lk -e "set {x, y} to position of window \"$1\"" -e 'return (x as text) & " " & y'
}
# Records what System Events sees in the window, once per window, to show why a find failed.
lk_dump() {
	case " ${DUMPED:-} " in *" $1 "*) return ;; esac
	DUMPED="${DUMPED:-} $1"
	echo "what System Events sees in \"$1\":" >>"$RESULTS"
	lk_elements "$1" | awk -F'\t' '{ printf "  %s | %s | %s | %s,%s %sx%s\n", $1, $2, $3, $4, $5, $6, $7 }' | head -120 >>"$RESULTS"
}
# A table row opens only on a real mouse click, which AppleScript's click doesn't send. $3 is the number of clicks.
click_at() {
	osascript -l JavaScript -e "ObjC.import('CoreGraphics'); const p = \$.CGPointMake($1, $2);
		\$.CGEventPost(0, \$.CGEventCreateMouseEvent(null, 5, p, 0)); delay(0.2);
		for (let c = 1; c <= ${3:-1}; c++) for (const t of [1, 2]) { const e = \$.CGEventCreateMouseEvent(null, t, p, 0); \$.CGEventSetIntegerValueField(e, 1, c); \$.CGEventPost(0, e); delay(0.03); }" >/dev/null 2>>"$RESULTS"
}
right_click_at() {
	osascript -l JavaScript -e "ObjC.import('CoreGraphics'); const p = \$.CGPointMake($1, $2);
		\$.CGEventPost(0, \$.CGEventCreateMouseEvent(null, 5, p, 0)); delay(0.2);
		for (const t of [3, 4]) { \$.CGEventPost(0, \$.CGEventCreateMouseEvent(null, t, p, 1)); delay(0.03); }" >/dev/null 2>>"$RESULTS"
}
# Right-clicks this file's row in the fixture's Files tree and waits for its menu.
open_file_menu() {
	wait_until 10 "files.file.$1 in the tree" "_at=\$(lk_find \"\$FW\" AXButton \"files.file.$1\" | head -1); [ -n \"\$_at\" ]"
	says "files.file.$1 at" "${_at:-none}"
	[ -n "$_at" ] || return 1
	[ -z "$(lk_popup)" ] || lk -e "key code 53" >/dev/null
	lk_front "$FW"
	# shellcheck disable=SC2086
	right_click_at $_at
	wait_until 5 "the file menu" '[ -n "$(lk_popup)" ]'
}
# Clicks this item of the open pop-up menu.
popup_click() {
	_item=$(lk_popup | awk -F'\t' -v t="$1" '$1 == t { print int($2 + $4 / 2), int($3 + $5 / 2); exit }')
	says "$1 at" "${_item:-none}"
	# shellcheck disable=SC2086
	[ -n "$_item" ] && click_at $_item
}
lk_selected() { ax selected "$1"; }
# Prints the path of each row of the Files tree on screen, top to bottom.
files_rows() {
	lk_elements "$FW" | awk -F'\t' '$8 ~ /^files\.(file|folder)\./ { p = $8; sub(/^files\.(file|folder)\./, "", p); print $5 "\t" p }' | sort -n | cut -f2-
}
# Waits up to $2 seconds (default 5) for the Files row files.$1, such as file.files-test/a.txt, to show on screen.
files_row_shows() {
	_row=$1
	wait_until "${2:-5}" "files.$1 on screen" '[ -n "$(lk_find "$FW" AXButton "files.$_row")" ]'
}
files_row_gone() {
	_row=$1
	wait_until "${2:-5}" "files.$1 to leave the screen" '[ -z "$(lk_find "$FW" AXButton "files.$_row")" ]'
}
# Waits up to 5 s for the Files selection, top to bottom and joined by spaces, to be $1.
files_selected_is() {
	_sel=$1
	wait_until 5 "the selection $1" '[ "$(lk_selected "$FW" | paste -sd " " -)" = "$_sel" ]' && return 0
	says "selected" "$(lk_selected "$FW" | paste -sd " " -)"
	return 1
}
# Clicks the Files row files.$1 with the mouse, which also gives the list focus.
files_click() {
	_at=$(lk_find "$FW" AXButton "files.$1" | head -1)
	says "files.$1 at" "${_at:-none}"
	[ -n "$_at" ] || return 1
	lk_front "$FW"
	# shellcheck disable=SC2086
	click_at $_at
}
# Closes every folder, then clicks files-test so it alone is selected, the list has focus, and files-test is open ($1 open) or closed ($1 closed).
files_test_at() {
	_shut=$1
	lk_press "$FW" files.collapse && files_row_gone file.files-test/a.txt || return 1
	files_click folder.files-test && files_row_shows file.files-test/a.txt && files_selected_is files-test || return 1
	[ "$_shut" = open ] && return 0
	files_click folder.files-test && files_row_gone file.files-test/a.txt && files_selected_is files-test
}
# Prints a point in the empty part of the Files list under the rows.
files_empty_point() {
	read_rect "$(lk_rect "$FW" AXScrollArea "scroll area" | awk '{ printf "%d %d %d %d\n", $1, $2, $3, $4 }')"
	_bottom=$(lk_elements "$FW" | awk -F'\t' '$8 ~ /^files\.(file|folder)\./ && $5 + $7 > b { b = $5 + $7 } END { printf "%d\n", b }')
	_y=$((RY + RH - 12))
	says "list; bottom of the last row; empty point y" "$RX $RY $RW $RH; $_bottom; $_y"
	[ "$RH" -gt 0 ] && [ "$_y" -gt "$_bottom" ] || return 1
	echo "$((RX + RW / 2)) $_y"
}
# Closes every folder, then clicks the empty part of the Files list under the rows, which selects nothing and gives the list focus.
files_none() {
	lk_press "$FW" files.collapse && files_row_gone file.files-test/a.txt || return 1
	_empty=$(files_empty_point) || return 1
	lk_front "$FW"
	# shellcheck disable=SC2086
	click_at $_empty
	files_selected_is ""
}
# Prints the centre of the Files row files.$1.
files_row_at() {
	_ra=$(lk_find "$FW" AXButton "files.$1" | head -1)
	says "files.$1 at" "${_ra:-none}"
	[ -n "$_ra" ] && echo "$_ra"
}
# Presses ↓ once for each row from the one selected row down to $1, then waits for $1 to be selected.
files_down_to() {
	_to=$1
	_from=$(lk_selected "$FW")
	[ -n "$_from" ] && [ "$(printf '%s\n' "$_from" | grep -c .)" = 1 ] || { says "selected before ↓" "$(printf '%s' "$_from" | paste -sd " " -)"; return 1; }
	_n=$(files_rows | awk -v a="$_from" -v b="$_to" '$0 == a { i = NR } $0 == b { j = NR } END { n = (i && j > i) ? j - i : 0; print n }')
	says "↓ presses from $_from to $_to" "$_n"
	[ "$_n" -gt 0 ] || return 1
	lk_front "$FW"
	lk -e "repeat $_n times" -e 'key code 125' -e 'end repeat' >/dev/null
	files_selected_is "$_to"
}
# Opens the name field on the selected Files row, types $1 and Enter, and waits for the field to close.
files_rename_to() {
	lk_front "$FW" && lk -e "key code 36" >/dev/null && wait_until 5 "the name field" "lk_find \"\$FW\" AXTextField files.rename | grep -q ." || return 1
	lk -e "keystroke \"$1\"" -e "key code 36" >/dev/null
	wait_until 5 "the name field to close" "! lk_find \"\$FW\" AXTextField files.rename | grep -q ."
}
# Is the first item of the Edit menu, read with the fixture window in front, named $1, such as Undo Rename?
undo_item_is() {
	lk_front "$FW" || return 1
	_undo=$(lk_menu_items Edit | head -1 | cut -d'|' -f1)
	says "Edit menu's first item" "$_undo"
	[ "$_undo" = "$1" ]
}
UNDO_FAILED="Couldn't undo Rename"
# Waits up to 5 s for every Files row on screen, more than one, to be selected.
files_all_selected() {
	wait_until 5 "every row selected" '[ "$(lk_selected "$FW" | grep -c .)" = "$(files_rows | grep -c .)" ]'
	_rc=$?
	says "selected of rows" "$(lk_selected "$FW" | grep -c .) of $(files_rows | grep -c .)"
	[ $_rc = 0 ] && [ "$(files_rows | grep -c .)" -gt 1 ]
}
files_toggle_hidden() {
	lk -e "key code 47 using {command down, shift down}" >/dev/null
}
# Gives the Files list focus and turns hidden items off when they are on, since the setting outlasts a stopped run.
files_hidden_off() {
	files_none || return 1
	[ -z "$(lk_find "$FW" AXButton files.file..git)" ] || files_toggle_hidden
	files_row_gone file..git
}
# A retry can start with Quick Look still open from the try before; its title is the file's name.
quick_look_closed() {
	for _w in a.txt b.txt; do
		! lk_windows | grep -qxF "$_w" || lk_close "$_w"
	done
	wait_until 5 "Quick Look from before to close" '! lk_windows | grep -qxF -e a.txt -e b.txt'
}
make_files_test() {
	rm -rf "$FIX/files-test"
	mkdir -p "$FIX/files-test/box" "$FIX/files-test/many" || return 1
	for _f in a.txt b.txt README.md box/inner.txt; do echo "$_f" >"$FIX/files-test/$_f"; done
	awk 'BEGIN { for (i = 1; i <= 60; i++) printf "f%02d.txt\n", i }' | (cd "$FIX/files-test/many" && xargs touch)
}
make_files_big() {
	rm -rf "$FIX/files-test/big"
	mkdir -p "$FIX/files-test/big" || return 1
	(cd "$FIX/files-test/big" &&
		awk 'BEGIN { for (i = 0; i < 500; i++) printf "d%03d\n", i }' | xargs mkdir &&
		awk 'BEGIN { for (i = 0; i < 500; i++) for (j = 0; j < 10; j++) printf "d%03d/f%d.txt\n", i, j }' | xargs touch)
}
FINDER_DIR="$HERE/build/files-finder"
CLASH_COPY="An item named “a.txt” already exists in this location. Do you want to replace it with the one you're copying?"
CLASH_MOVE="An item named “a.txt” already exists in this location. Do you want to replace it with the one you're moving?"
COPY_FAILED="Couldn't copy files-test"
# Prints the folder of each Finder window, front first.
finder_windows() {
	osascript -e 'tell application "Finder"' -e 'set out to ""' -e 'repeat with w in Finder windows' -e 'try' -e 'set out to out & POSIX path of (target of w as alias) & linefeed' -e 'end try' -e 'end repeat' -e 'return out' -e 'end tell' 2>>"$RESULTS" | sed '/^$/d; s:/$::'
}
# Is Finder the front app, with its front window at $1?
finder_in_front() {
	[ "$(osascript -e 'tell application "System Events" to return frontmost of process "Finder"' 2>>"$RESULTS")" = true ] && [ "$(finder_windows | head -1)" = "$1" ]
}
# Opens a Finder window at $1 in list view, right of the fixture window (or as far right as the screen allows), and waits for it in front.
finder_open() {
	_fdir=$1
	read_rect "$(win_rect "$FW")"
	_sw=$(primary_size | cut -d' ' -f1)
	_sw=${_sw%.*}
	_fx=$((RX + RW))
	[ $((_fx + 500)) -le "${_sw:-0}" ] || _fx=$((${_sw:-500} - 500))
	says "Finder window left, top" "$_fx $RY"
	osascript -e "set f to (POSIX file \"$_fdir\") as alias" -e 'tell application "Finder"' -e 'set w to make new Finder window to f' -e 'set current view of w to list view' -e "set bounds of w to {$_fx, $RY, $((_fx + 500)), $((RY + 400))}" -e 'activate' -e 'end tell' >/dev/null 2>>"$RESULTS" || return 1
	wait_until 5 "a Finder window at $_fdir in front" 'finder_in_front "$_fdir"'
}
# Closes every Finder window at $1, or at files-finder.
finder_close() {
	_fc=${1:-$FINDER_DIR}
	osascript -e 'tell application "Finder"' -e 'repeat with i from (count Finder windows) to 1 by -1' -e 'try' -e "if POSIX path of (target of Finder window i as alias) starts with \"$_fc/\" then close Finder window i" -e 'end try' -e 'end repeat' -e 'end tell' >/dev/null 2>>"$RESULTS"
	wait_until 5 "the Finder window at $_fc to close" '! finder_windows | grep -qxF "$_fc"'
}
# Prints x, y, width and height of the Finder window at files-finder.
finder_rect() {
	osascript -e 'tell application "Finder"' -e 'repeat with w in Finder windows' -e 'try' -e "if POSIX path of (target of w as alias) is \"$FINDER_DIR/\" then" -e 'set {l, t, r, b} to bounds of w' -e 'return (l as text) & " " & t & " " & (r - l) & " " & (b - t)' -e 'end if' -e 'end try' -e 'end repeat' -e 'end tell' 2>>"$RESULTS"
}
# Prints a point in the empty lower right of the files-finder window that the fixture window doesn't cover.
finder_drop_point() {
	read_rect "$(win_rect "$FW")"
	_lx=$RX _ly=$RY _lw=$RW _lh=$RH
	read_rect "$(finder_rect)"
	_px=$((RX + RW - 60)) _py=$((RY + RH - 60))
	says "fixture window; Finder window; drop at" "$_lx $_ly $_lw $_lh; $RX $RY $RW $RH; $_px $_py"
	[ "$RW" -gt 120 ] && [ "$RH" -gt 120 ] || return 1
	[ "$_px" -lt "$_lx" ] || [ "$_px" -ge $((_lx + _lw)) ] || [ "$_py" -lt "$_ly" ] || [ "$_py" -ge $((_ly + _lh)) ] || return 1
	echo "$_px $_py"
}
# Prints the path of each item selected in Finder.
finder_selection() {
	osascript -e 'tell application "Finder"' -e 'set out to ""' -e 'repeat with i in (get selection)' -e 'set out to out & POSIX path of (i as alias) & linefeed' -e 'end repeat' -e 'return out' -e 'end tell' 2>>"$RESULTS" | sed '/^$/d'
}
# Selects files-finder/$1 in Finder, alone, and waits for Finder to report it.
finder_select() {
	_want="$FINDER_DIR/$1"
	osascript -e "set f to (POSIX file \"$_want\") as alias" -e 'tell application "Finder"' -e 'activate' -e 'select f' -e 'end tell' >/dev/null 2>>"$RESULTS" || return 1
	wait_until 5 "$1 selected in Finder" '[ "$(finder_selection)" = "$_want" ]'
}
finder_front() {
	osascript -e 'tell application "Finder" to activate' >/dev/null 2>>"$RESULTS"
	wait_until 5 "Finder in front at files-finder" 'finder_in_front "$FINDER_DIR"'
}
# Brings Finder to the front at files-finder and presses ⌘ and $1 there.
finder_key() {
	finder_front || return 1
	osascript -e "tell application \"System Events\" to keystroke \"$1\" using command down" >/dev/null 2>>"$RESULTS"
}
# Prints the path of each file URL on the general pasteboard, or on the drag pasteboard with $1 drag.
pasteboard_files() {
	_board=generalPasteboard
	[ "${1:-}" = drag ] && _board='pasteboardWithName($.NSPasteboardNameDrag)'
	osascript -l JavaScript -e "ObjC.import('AppKit');
		const options = \$.NSMutableDictionary.alloc.init;
		options.setObjectForKey(\$.NSNumber.numberWithBool(true), \$.NSPasteboardURLReadingFileURLsOnlyKey);
		const urls = \$.NSPasteboard.$_board.readObjectsForClassesOptions(\$.NSArray.arrayWithObject(\$.NSURL), options);
		const out = [];
		if (!urls.isNil()) for (let i = 0; i < urls.count; i++) out.push(urls.objectAtIndex(i).path.js);
		out.join('\n')" 2>>"$RESULTS" | sed '/^$/d'
}
# Waits up to 5 s for the pasteboard's files, sorted and joined by |, to be $1.
pasteboard_is() {
	_pb=$1
	wait_until 5 "the pasteboard to hold $1" '[ "$(pasteboard_files | sort | paste -sd "|" -)" = "$_pb" ]' && return 0
	says "pasteboard" "$(pasteboard_files | paste -sd "|" -)"
	return 1
}
clash_sheet_open() {
	[ "$(lk -e "exists sheet 1 of window \"$FW\"")" = true ]
}
sheet_text() {
	lk -e 'set out to ""' -e "repeat with t in (static texts of sheet 1 of window \"$FW\")" -e 'set out to out & value of t & linefeed' -e 'end repeat' -e 'return out' | sed '/^$/d'
}
# Waits for the name-clash sheet, then checks that it says $1 and has its Keep Both, Stop and Replace buttons.
clash_sheet_shows() {
	wait_until 5 "the name-clash sheet" clash_sheet_open || return 1
	_text=$(sheet_text)
	says "sheet text" "$(printf '%s' "$_text" | paste -sd "|" -)"
	printf '%s\n' "$_text" | grep -qxF "$1" || return 1
	for _b in "Keep Both" Stop Replace; do
		[ "$(lk -e "exists button \"$_b\" of sheet 1 of window \"$FW\"")" = true ] || { says "no button" "$_b"; return 1; }
	done
}
# Presses the sheet's button $1 and waits for the sheet to close.
clash_press() {
	lk -e "click button \"$1\" of sheet 1 of window \"$FW\"" >/dev/null
	wait_until 5 "the name-clash sheet to close" '! clash_sheet_open'
}
clash_has_apply_all() {
	[ "$(lk -e "exists checkbox \"Apply to all\" of sheet 1 of window \"$FW\"")" = true ]
}
# Checks the sheet's Apply to all box and waits for it to read as checked.
clash_apply_all() {
	lk -e "click checkbox \"Apply to all\" of sheet 1 of window \"$FW\"" >/dev/null
	wait_until 5 "Apply to all checked" '[ "$(lk -e "get value of checkbox \"Apply to all\" of sheet 1 of window \"$FW\"")" = 1 ]'
}
# A retry can start with the sheet still open from the try before.
clash_sheet_closed() {
	! clash_sheet_open || clash_press Stop
}
# Prints a point at the start of the name of $1 in Finder's front window; Finder can hide the extension.
finder_item_at() {
	osascript -e 'tell application "System Events" to tell process "Finder"' -e 'repeat with e in (entire contents of window 1)' -e 'try' -e "if (value of e as text) is in {\"$1\", \"${1%.*}\"} then" -e 'set {x, y} to position of e' -e 'set {w, h} to size of e' -e 'return ((x + 12) as text) & " " & ((y + h div 2) as text)' -e 'end if' -e 'end try' -e 'end repeat' -e 'end tell' 2>>"$RESULTS"
}
# Is the point $2 $3 outside the rectangle $1?
outside() {
	read_rect "$1"
	[ "$2" -lt "$RX" ] || [ "$2" -ge $((RX + RW)) ] || [ "$3" -lt "$RY" ] || [ "$3" -ge $((RY + RH)) ]
}
# Is the left button down with the pointer within 2 points of $1 $2?
pointer_held_at() {
	[ "$(osascript -l JavaScript -e "ObjC.import('CoreGraphics'); const p = \$.CGEventGetLocation(\$.CGEventCreate(null)); \$.CGEventSourceButtonState(0, 0) && Math.abs(p.x - $1) <= 2 && Math.abs(p.y - $2) <= 2" 2>>"$RESULTS")" = true ]
}
# Puts a.txt, b.txt and box/inner.txt back in files-test as make_files_test made them, with nothing left from a drop.
drop_reset() {
	clash_sheet_closed || return 1
	rm -rf "$FIX/a.txt" "$FIX/files-test/a-new" "$FIX/files-test/from-finder.txt" "$FIX/files-test/box"
	mkdir -p "$FIX/files-test/box" || return 1
	for _f in a.txt b.txt box/inner.txt; do echo "$_f" >"$FIX/files-test/$_f"; done
}
# The system's spring-loading delay in seconds; unset means 0.5.
spring_delay() {
	defaults read -g com.apple.springing.delay 2>/dev/null || echo 0.5
}
# Unset means on.
spring_off() {
	[ "$(defaults read -g com.apple.springing.enabled 2>/dev/null)" = 0 ]
}
# Prints the middle of the Files list's bottom edge.
files_bottom_edge() {
	read_rect "$(lk_rect "$FW" AXScrollArea "scroll area" | awk '{ printf "%d %d %d %d\n", $1, $2, $3, $4 }')"
	says "list" "$RX $RY $RW $RH"
	[ "$RH" -gt 0 ] && echo "$((RX + RW / 2)) $((RY + RH - 4))"
}
# Prints each item in files-test/box with its content, joined by |.
box_state() {
	for _f in "$FIX/files-test/box/"*; do printf '%s=%s|' "${_f##*/}" "$(cat "$_f" 2>/dev/null)"; done
}
MT="$FIX/menus-test"
# lk_popup leaves out the separators, which have no title.
MENU_FILE="Open,Open With,Show in Finder,Rename,Duplicate,Move to Trash,Cut,Copy,Paste,Copy Path,Copy Relative Path,Share,New File,New Folder"
MENU_MARKDOWN="Open,Open With,Open Preview,Show in Finder,Rename,Duplicate,Move to Trash,Cut,Copy,Paste,Copy Path,Copy Relative Path,Share,New File,New Folder"
MENU_FOLDER="Open,Open With,Show in Finder,Open in Terminal,New File,New Folder,Rename,Duplicate,Move to Trash,Cut,Copy,Paste,Copy Path,Copy Relative Path,Share"
MENU_EMPTY="New File,New Folder,Paste,Show in Finder,Open in Terminal,Show Hidden Files"
MENU_MANY="Open,Open With,Duplicate,Move to Trash,Cut,Copy,New Folder with Selection"
CUT_GONE="Couldn't move c.txt"
DISCARD_TEXT="This can't be undone."
DISCARD_TRASH="This can't be undone. The file will be moved to the Trash."
# The Changes menu with $1 as its stage items, such as "Stage Changes,Unstage Changes".
menu_change() {
	echo "Open Changes,Open File,Open File (HEAD),$1,Discard Changes…,Add to .gitignore,Copy Path,Copy Relative Path,Move to Trash"
}
make_menus_test() {
	rm -rf "$MT"
	mkdir -p "$MT/box" || return 1
	for _f in a.txt b.txt c.txt d.txt e.txt box/inner.txt; do echo "$_f" >"$MT/$_f"; done
	printf '# Menus heading\n\n![logo](logo.png)\n' >"$MT/notes.md"
	# Lookout hands a file to a Mac app only when its bytes are binary, so this is a real 1×1 PNG.
	printf 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==' | base64 -D >"$MT/logo.png"
}
# Closes every folder, then clicks menus-test so it alone is selected, open, and the list has focus.
menus_test_open() {
	menu_closed || return 1
	lk_press "$FW" files.collapse && files_row_gone file.menus-test/notes.md || return 1
	files_click folder.menus-test && files_row_shows file.menus-test/notes.md && files_selected_is menus-test
}
# The app's AXShowMenu handler returns before the menu shows, so this call doesn't wait for the menu to close.
# With one argument it shows the menu of the element with that id in the fixture window; with $2 $3, of the AXTable at that point.
ax_show_menu() {
	osascript -l JavaScript - "$(app_pid)" "$FW" "$@" 2>>"$RESULTS" <<-'JXA'
	ObjC.import('ApplicationServices');
	function run([pid, title, want, x, y]) {
		const get = (el, a) => { const r = Ref(); return $.AXUIElementCopyAttributeValue(el, $(a), r) === 0 ? ObjC.castRefToObject(r[0]) : null; };
		const str = (el, a) => { const v = get(el, a); return v && v.isKindOfClass($.NSString) ? v.js : ''; };
		const kids = (el) => { const k = get(el, 'AXChildren'); const out = []; for (let i = 0; k && i < k.count; i++) out.push(k.objectAtIndex(i)); return out; };
		const find = (el, ok) => { if (ok(el)) return el; for (const k of kids(el)) { const f = find(k, ok); if (f) return f; } return null; };
		let el = null;
		if (x) {
			const at = Ref();
			if ($.AXUIElementCopyElementAtPosition($.AXUIElementCreateSystemWide(), Number(x), Number(y), at) !== 0) return 'nothing at the point';
			el = ObjC.castRefToObject(at[0]);
			const hit = str(el, 'AXRole');
			while (el && str(el, 'AXRole') !== want) el = get(el, 'AXParent');
			if (!el) return `not found: the point is on ${hit}`;
		} else {
			const ws = get($.AXUIElementCreateApplication(Number(pid)), 'AXWindows');
			for (let i = 0; ws && i < ws.count && !el; i++) {
				const w = ws.objectAtIndex(i);
				if (str(w, 'AXTitle') === title) el = find(w, (e) => str(e, 'AXIdentifier') === want);
			}
			if (!el) return 'not found';
		}
		const code = $.AXUIElementPerformAction(el, $('AXShowMenu'));
		return code === 0 ? 'shown' : `failed: ${code}`;
	}
	JXA
}
menu_closed() {
	[ -z "$(lk_popup)" ] && return 0
	lk -e "key code 53" >/dev/null
	wait_until 5 "the open menu to close" '[ -z "$(lk_popup)" ]'
}
# Opens the menu of the Files or Changes row with id $1 through AXShowMenu, or with AXTable, of the empty part of the Files list.
show_menu() {
	menu_closed || return 1
	lk_front "$FW"
	if [ "$1" = AXTable ]; then
		_sm=$(files_empty_point) || return 1
		# shellcheck disable=SC2086
		_r=$(ax_show_menu AXTable $_sm)
	else
		_r=$(ax_show_menu "$1")
	fi
	says "AXShowMenu on $1" "$_r"
	[ "$_r" = shown ] && wait_until 5 "the menu of $1" '[ -n "$(lk_popup)" ]'
}
# Prints the titles of the open menu's own items, joined by commas; a submenu's items sit at another x.
menu_titles() {
	lk_popup | awk -F'\t' 'NR == 1 { x = $2 } $2 == x { printf "%s%s", s, $1; s = "," }'
}
# Opens the menu of $1, closes it again, and checks that its titles were $2.
menu_shows() {
	show_menu "$1" || return 1
	_mt=$(menu_titles)
	says "menu of $1" "${_mt:-none}"
	menu_closed && [ "$_mt" = "$2" ]
}
# Opens the menu of $1 and clicks its item $2.
menu_press() {
	show_menu "$1" && popup_click "$2"
}
# Prints the centre of the app $1, or "$1 (default)", in the open Open With submenu, whose items are not at the menu's x $2.
open_with_item() {
	lk_popup | awk -F'\t' -v a="$1" -v x="$2" '($1 == a || $1 == a " (default)") && $2 != x && $4 > 0 && $5 > 0 { print int($2 + $4 / 2), int($3 + $5 / 2); exit }'
}
# Points at Open With in the open menu, then clicks the app $1 in its submenu.
open_with_click() {
	_ow=$(lk_popup | awk -F'\t' '$1 == "Open With" { print $2, int($2 + $4 / 2), int($3 + $5 / 2); exit }')
	says "Open With at" "${_ow:-none}"
	[ -n "$_ow" ] || return 1
	_app=$1
	# shellcheck disable=SC2086
	set -- $_ow
	_ox=$1
	move_to "$2" "$3"
	wait_until 5 "$_app in the Open With menu" '_at=$(open_with_item "$_app" "$_ox"); [ -n "$_at" ]' || { says "menu items" "$(lk_popup | cut -f1 | paste -sd , -)"; return 1; }
	says "$_app at" "$_at"
	# shellcheck disable=SC2086
	click_at $_at
}
front_app() {
	osascript -e 'tell application "System Events" to get name of first process whose frontmost is true' 2>>"$RESULTS"
}
front_app_is() {
	_fa=$1
	wait_until 10 "$1 in front" '[ "$(front_app)" = "$_fa" ]' && return 0
	says "front app" "$(front_app)"
	return 1
}
doc_count() {
	osascript -e "tell application \"$1\" to count (documents whose path is \"$2\")" 2>>"$RESULTS"
}
doc_open() {
	[ "$(doc_count "$1" "$2")" -ge 1 ] 2>/dev/null
}
pasteboard_text_is() {
	_pt=$1
	wait_until 5 "the pasteboard text $1" '[ "$(pbpaste)" = "$_pt" ]' && return 0
	says "pasteboard text" "$(pbpaste | paste -sd "|" -)"
	return 1
}
lk_close_wait() {
	_cw=$1
	lk_close "$1"
	wait_until 5 "\"$1\" to close" '! lk_windows | grep -qxF "$_cw"'
}
# Closes the documents of the app $1 at the path $2 and waits until none is left.
close_doc() {
	_ca=$1 _cp=$2
	osascript -e "tell application \"$1\" to close (every document whose path is \"$2\") saving no" >/dev/null 2>>"$RESULTS"
	wait_until 5 "$1 to close $2" '[ "$(doc_count "$_ca" "$_cp")" = 0 ]'
}
name_field_open() {
	wait_until 5 "the name field" 'lk_find "$FW" AXTextField files.rename | grep -q .'
}
name_field_escape() {
	lk_front "$FW" && lk -e "key code 53" >/dev/null && wait_until 5 "the name field to close" '! lk_find "$FW" AXTextField files.rename | grep -q .'
}
# Waits for git status of the fixture's path $1 to be the porcelain line $2, or nothing when $2 is empty.
porcelain_is() {
	_pp=$1 _pl=$2
	wait_until 10 "git status of $1 to be '$2'" '[ "$(git -C "$FIX" status --porcelain -- "$_pp")" = "$_pl" ]' && return 0
	says "git status" "$(git -C "$FIX" status --porcelain | paste -sd "|" -)"
	return 1
}
# Waits for the Discard sheet, then checks that it asks about $1, says $2 and has its Discard and Cancel buttons.
discard_sheet_shows() {
	wait_until 5 "the Discard sheet" clash_sheet_open || return 1
	_text=$(sheet_text)
	says "sheet text" "$(printf '%s' "$_text" | paste -sd "|" -)"
	printf '%s\n' "$_text" | grep -qxF "Discard changes to “$1”?" && printf '%s\n' "$_text" | grep -qxF "$2" || return 1
	for _b in Discard Cancel; do
		[ "$(lk -e "exists button \"$_b\" of sheet 1 of window \"$FW\"")" = true ] || { says "no button" "$_b"; return 1; }
	done
}
# Presses the sheet's button $1 and waits for the sheet to close.
sheet_press() {
	lk -e "click button \"$1\" of sheet 1 of window \"$FW\"" >/dev/null
	wait_until 5 "the sheet to close" '! clash_sheet_open'
}
# While the fixture container is not running yet, Container starting… must stay; then Container started replaces it.
starting_stays() {
	_end=$(($(date +%s) + 300))
	while lk_has "$FW" "Container starting…"; do
		[ "$(date +%s)" -lt "$_end" ] || return 1
		sleep 1
	done
	# Started replaces it as soon as devcontainer up ends; the status says running only after the state read that follows.
	wait_has "$FW" "Container started" 3 || { says "Container starting… left with no Container started, while the container was" "$(container_status "$FW")"; return 1; }
	wait_until 10 "the status to say running" "[ \"\$(container_status \"\$FW\")\" = running ]" || { says "status after Container started" "$(container_status "$FW")"; return 1; }
}
# Clicks the "…" button of the fixture-b row, first putting fixture-b back on the list if a Remove took it off.
# A press through accessibility would wait until the menu closes, so the button gets a mouse click.
open_row_menu() {
	if [ -z "$(lk_find Projects AXButton projects.open.fixture-b)" ]; then
		says "fixture-b missing, so it is opened again" "$FIXB"
		lk_open_project "$FIXB"
		wait_win_like "Lookout — fixture-b" >/dev/null && lk_close "Lookout — fixture-b"
		wait_until 10 "fixture-b on the list" '[ -n "$(lk_find Projects AXButton projects.open.fixture-b)" ]' || return 1
	fi
	_more=$(lk_find Projects AXButton projects.more.fixture-b)
	says "projects.more.fixture-b at" "${_more:-none}"
	[ -n "$_more" ] || return 1
	lk_front Projects
	# shellcheck disable=SC2086
	click_at $_more
	wait_until 5 "the row menu" '[ -n "$(lk_popup)" ]'
}
# Clicks the leftmost match with the mouse.
lk_click() {
	lk_front "$1"
	# Lists load in the background, so a row can show up a moment after its view opens.
	wait_until 10 "\"$3\" in \"$1\"" "at=\$(lk_find \"$1\" \"$2\" \"$3\" | sort -n | head -1); [ -n \"\$at\" ]"
	if [ -z "$at" ]; then
		echo "not found: $2 \"$3\" in \"$1\"" >>"$RESULTS"
		lk_dump "$1"
		return 1
	fi
	# shellcheck disable=SC2086
	click_at $at
}
# Lookout's rows and buttons are named by their tooltip, else their first label. $3 is the role, AXButton by default.
# Lists load in the background, so the press is tried until the control is there.
lk_press() {
	role=${3:-AXButton}
	lk_front "$1"
	_p=$1 _n=$2
	wait_until 10 "$role \"$2\" in \"$1\"" 'r=$(ax press "$_p" "$role" "$_n"); [ "$r" != "not found" ]'
	[ "$r" = pressed ] && return 0
	echo "$role \"$2\" in \"$1\": $r" >>"$RESULTS"
	lk_dump "$1"
	[ "$r" = "not found" ] && return 1
	# -25205 comes back when the press ran but the app was slow to answer; a click would press it twice.
	case $r in *-25205*) echo "  so it is not clicked again; the step reads what the press did" >>"$RESULTS"; return 0 ;; esac
	echo "  so it is clicked with the mouse instead" >>"$RESULTS"
	lk_click "$1" "$role" "$2"
}
stop_test() {
	echo "FAIL  $1" | tee -a "$RESULTS"
	exit 1
}
back_to_terminal() {
	osascript -e "tell application \"System Events\" to set frontmost of process \"$TERM_APP\" to true" >/dev/null 2>&1
}
hands_off() {
	back_to_terminal
	echo "${YELLOW}${BOLD}Hands off for $1 seconds.${RESET}"
}

# Reading process names works without Accessibility; clicking and key presses don't.
if [ "$(osascript -e 'tell application "System Events" to get UI elements enabled' 2>/dev/null)" != true ]; then
	stop_test "Allow Terminal in System Settings → Privacy & Security → Accessibility, then run this again."
fi
TERM_APP=$(osascript -e 'tell application "System Events" to get name of first process whose frontmost is true')
if [ -z "$RESUME_AT" ] && [ -n "$(app_pid)" ]; then
	stop_test "Quit Lookout first, then run this again."
fi
export PATH="$HOME/.kiri/bin:$PATH"
has_session() {
	devcontainer exec --workspace-folder "$FIX" abduco 2>/dev/null | awk -F'\t' '{print $NF}' | grep -qx "$1"
}
# Terminal's windows through the accessibility API, matched on their text with soft line wraps taken out.
# text prints, after a "@@window" line, the text of each window whose text has $2; close presses the close button, or Terminate on the sheet asking, of each one.
term_ax() {
	# pgrep -x does not match Terminal, so its pid comes from its full path.
	_p=$(ps -axo pid=,comm= | awk '$2 == "/System/Applications/Utilities/Terminal.app/Contents/MacOS/Terminal" { print $1; exit }')
	[ -n "$_p" ] || return 0
	osascript -l JavaScript - "$1" "$_p" "$2" 2>>"$RESULTS" <<-'JXA'
	ObjC.import('ApplicationServices');
	function run([mode, pid, has]) {
		const get = (el, a) => { const r = Ref(); return $.AXUIElementCopyAttributeValue(el, $(a), r) === 0 ? ObjC.castRefToObject(r[0]) : null; };
		const kids = (el) => { const k = get(el, 'AXChildren'); const out = []; for (let i = 0; k && i < k.count; i++) out.push(k.objectAtIndex(i)); return out; };
		const find = (el, ok) => { if (ok(el)) return el; for (const k of kids(el)) { const f = find(k, ok); if (f) return f; } return null; };
		const str = (el, a) => { const v = get(el, a); return v && v.isKindOfClass($.NSString) ? v.js : ''; };
		const out = [];
		const ws = get($.AXUIElementCreateApplication(Number(pid)), 'AXWindows');
		for (let i = 0; ws && i < ws.count; i++) {
			const w = ws.objectAtIndex(i);
			const area = find(w, (el) => str(el, 'AXRole') === 'AXTextArea');
			const t = area ? str(area, 'AXValue') : '';
			if (!t.replace(/\n/g, '').includes(has)) continue;
			if (mode === 'text') { out.push('@@window', t); continue; }
			const sheet = kids(w).find((el) => str(el, 'AXRole') === 'AXSheet');
			const button = sheet ? find(sheet, (el) => str(el, 'AXRole') === 'AXButton' && str(el, 'AXTitle') === 'Terminate') : get(w, 'AXCloseButton');
			if (button) $.AXUIElementPerformAction(button, $('AXPress'));
		}
		return out.join('\n');
	}
	JXA
}
# How many ping lines the Terminal windows running hostping printed.
pings() {
	term_ax text "$HP" | grep -cE '^ping *$'
}
# Closes the Terminal windows whose text has $1; true once none is left.
term_closed() {
	term_ax close "$1"
	[ -z "$(term_ax text "$1")" ]
}
# True when the Terminal view has a row for each task named.
has_rows() {
	for _t in "$@"; do [ -n "$(lk_find "$FW" AXGroup "terminal.task.$_t")" ] || return 1; done
}
reopen_fixture() {
	{ [ -n "$(app_pid)" ] || open $STACKS "$APP"; } && lk_wait Projects 20 && { lk_windows | grep -qxF "$FW" || lk_open_project "$FIX"; } && lk_wait "$FW" 20
}

FW="Lookout — fixture"
# Lookout types each host task into Terminal as this line.
HP="cd '$FIX' && while true; do echo ping; sleep 5; done"
BW="Lookout — fixture-b"
FIXB=$(cd "$HERE/../gate-m0/fixture-b" && pwd)
running() {
	wait_until "${2:-300}" "the container to run" "[ \"\$(container_status \"$1\")\" = running ]"
}
terminals() {
	lk_windows | grep -c '^fixture: shell-'
}
# The ticker's window prints every 5 s, so it is closed before a sample.
idle_ready() {
	lk_windows | grep "^fixture: ticker" | while IFS= read -r w; do lk_close "$w"; done
	wait_until 5 "the ticker window to close" "! lk_windows | grep -q \"^fixture: ticker\"" ||
		{ says "windows open" "$(lk_windows | tr '\n' ';')"; return 1; }
	# An open terminal window keeps its attach command running as a child, and a project its session and server watches, so only other children count.
	wait_until 5 "the child processes to exit" "[ \"\$(ps -ax -o ppid=,command= | awk -v p=\"\$pid\" '\$1 == p && !/ abduco -A / && !/ inotifyd / && !/ exec -i -u /' | wc -l | tr -d ' ')\" = 0 ]" ||
		{ says "Lookout's child processes (pid, command)" "$(ps -ax -o pid=,ppid=,command= | awk -v p="$pid" '$2 == p { $2 = ""; print }' | tr '\n' ';')"; return 1; }
}
# Without -c d, top shows idle wakeups since Lookout started, not over the last 10 s.
idle_take() {
	hands_off 30 && idle_ready && g0=$(cat "$TRACE" 2>/dev/null | wc -l) && sample=$(top -l 3 -s 10 -c d -pid "$pid" -stats cpu,idlew | tail -1) && g1=$(cat "$TRACE" 2>/dev/null | wc -l) && says "top, child processes after, git commands during" "$sample, $(lookout_children "$pid"), $((g1 - g0))" && keep sample
}
# idle_sample NAME [COMMAND]: COMMAND runs first, inside the step.
idle_sample() {
	_setup=${2:-:}
	# The wakeups check uses up the sample, so a retry of either check samples again.
	check "$1: idle CPU is 0.0%" 'eval "$_setup" && idle_take && [ "$(echo "$sample" | awk "{print \$1}")" = 0.0 ]'
	check "$1: no idle wakeups" '{ [ -n "$sample" ] || idle_take; } && _w=$(echo "$sample" | awk "{print \$2}") && sample= && [ "$_w" = 0 ]'
}
git_children() {
	ps -ax -o ppid=,comm= | awk -v p="$1" '$1 == p && $2 ~ /git$/'
}
lk_key() {
	lk_front "$1"
	# ${3:+ using {$3}} leaves a stray } when $3 is empty, so the two forms are written out.
	if [ -n "${3:-}" ]; then lk -e "keystroke \"$2\" using {$3}" >/dev/null; else lk -e "keystroke \"$2\"" >/dev/null; fi
}
wait_has() {
	_w=$1 _t=$2
	wait_until "${3:-30}" "\"$2\" in \"$1\"" 'lk_has "$_w" "$_t"'
}
wait_gone() {
	_w=$1 _t=$2
	wait_until "${3:-30}" "\"$2\" to leave \"$1\"" '! lk_has "$_w" "$_t"'
}
# Prints the texts on the same line as the element named $2, joined by |, such as a row's tag or counts.
lk_row() {
	lk_elements "$1" | awk -F'\t' -v row="$2" '
		{ y[NR] = $5 + $7 / 2; t[NR] = ($2 != "" ? $2 : $3) }
		($2 == row || $3 == row) && !ry { ry = y[NR] }
		END { for (i = 1; i <= NR; i++) { d = y[i] - ry; if (d < 0) d = -d; if (ry && d <= 8) printf "%s|", t[i] } }'
}
row_has() {
	lk_row "$1" "$2" | tr '|' '\n' | grep -qxF "$3"
}
wait_row() {
	_w=$1 _r=$2 _t=$3
	wait_until "${4:-30}" "\"$3\" next to \"$2\"" 'row_has "$_w" "$_r" "$_t"' || { says "elements near row $2 (role, text, name, x, y)" "$(lk_elements "$_w" | awk -F'\t' -v n="$_r" '{ e[NR] = $1 "," $2 "," $3 "," $4 "," $5; y[NR] = $5 + $7 / 2 } ($2 == n || $3 == n) && !ry { ry = y[NR] } END { for (i = 1; i <= NR; i++) { d = y[i] - ry; if (d < 0) d = -d; if (ry && d <= 30) printf "%s | ", e[i] } }')"; return 1; }
}
win_like() {
	lk_windows | awk -v p="$1" 'index($0, p) == 1 { print; exit }'
}
wait_win_like() {
	_p=$1
	wait_until "${2:-20}" "a window \"$1…\"" '[ -n "$(win_like "$_p")" ]'
}
close_windows_but() {
	lk_windows | while IFS= read -r w; do
		keep=false
		for k in "$@"; do [ "$w" = "$k" ] && keep=true; done
		$keep || lk_close "$w"
	done
}
# File and diff windows are "<name> — fixture", or "<name> — fixture · <hash>" at a commit.
file_windows() {
	lk_windows | grep -E " — fixture( · |$)" | grep -v "^Lookout — "
}
close_all_but_budget() {
	lk_windows | while IFS= read -r w; do
		case "$w" in "$FW" | "$BW" | *" — fixture" | *" — fixture · "*) ;; *) lk_close "$w" ;; esac
	done
}
size_of() {
	lk -e "set {w, h} to size of window \"$1\"" -e 'return (w as text) & " " & h'
}
win_rect() {
	echo "$(lk_position "$1") $(size_of "$1")"
}
# lk_elements joins lines, so the terminal's text is read on its own to keep its rows.
term_text() {
	lk -e "set all to entire contents of window \"$1\"" -e 'repeat with e in all' -e 'try' -e 'if role of e is "AXTextArea" then return value of e' -e 'end try' -e 'end repeat' -e 'return ""' | tr '\r' '\n'
}
# Prints the shell's rows and columns as "RxC", from stty in that window; $2 tags the output so an older answer is not read.
term_size() {
	lk_key "$1" "echo $2-\$(stty size | tr ' ' x)" && lk -e "key code 36" >/dev/null && wait_until 5 "the $2 size" "term_text \"$1\" | grep -q '$2-[0-9]'" && term_text "$1" | grep -o "$2-[0-9]*x[0-9]*" | tail -1 | cut -d- -f2
}
# Whether View → $1 can be picked with window $2 in front.
view_item_enabled() {
	lk_front "$2"
	lk -e 'set frontmost to true' -e 'click menu bar item "View" of menu bar 1' -e 'repeat until exists menu 1 of menu bar item "View" of menu bar 1' -e 'end repeat' -e "set e to enabled of menu item \"$1\" of menu 1 of menu bar item \"View\" of menu bar 1" -e 'key code 53' -e 'return e'
}
view_item_mark() {
	lk_front "$2"
	lk -e 'set frontmost to true' -e 'click menu bar item "View" of menu bar 1' -e 'repeat until exists menu 1 of menu bar item "View" of menu bar 1' -e 'end repeat' -e "set c to value of attribute \"AXMenuItemMarkChar\" of menu item \"$1\" of menu 1 of menu bar item \"View\" of menu bar 1" -e 'key code 53' -e 'if c is missing value then return ""' -e 'return c'
}
# The message reader keeps a pipe there while it runs.
auto_talk_reader() {
	devcontainer exec --workspace-folder "$FIX" sh -c 'ls /tmp/lookout-talk/claude 2>/dev/null | grep -q . && echo running || echo none' 2>/dev/null
}
# The text Speak Selection reads.
term_selected() {
	lk -e "set all to entire contents of window \"$1\"" -e 'repeat with e in all' -e 'try' -e 'if role of e is "AXTextArea" then return value of attribute "AXSelectedText" of e' -e 'end try' -e 'end repeat' -e 'return ""' | tr '\r' '\n'
}
# Some elements labeled "code line" have no text and are not rows.
# A new window shows before its rows are filled in.
code_rows() {
	_cw=$1
	_rows=$(ax rows "$_cw")
	[ -n "$_rows" ] || wait_until 5 "the code rows in $_cw" '_rows=$(ax rows "$_cw"); [ -n "$_rows" ]' >&2
	[ -z "$_rows" ] || printf '%s\n' "$_rows"
}
code_rects() {
	lk_elements "$1" | awk -F'\t' '$3 == "code line" && $2 != "missing value" { print $5, $4, $5, $6, $7 }' | sort -n | cut -d" " -f2-
}
row_height() {
	code_rects "$1" | head -1 | cut -d" " -f4
}
# ⌘+, ⌘0, ⌘− and ⌘= in the file or diff window named in SZW, read from its row height; $1 names it in the results.
text_size_checks() {
	if check "the $1's rows are 20 pt tall at the first text size" 'h=$(row_height "$SZW"); says "row height" "${h:-none}"; [ "$h" = 20 ]'; then
		check "⌘+ makes the $1's text bigger: taller rows" 'lk_key "$SZW" "+" "command down"; wait_until 5 "taller rows" "[ \"\$(row_height \"\$SZW\")\" -gt 20 ]"; h=$(row_height "$SZW"); says "row height" "$h"; [ "$h" -gt 20 ]'
		check "⌘0 puts the $1's rows back at 20 pt" 'lk_key "$SZW" 0 "command down"; wait_until 5 "20 pt rows" "[ \"\$(row_height \"\$SZW\")\" = 20 ]"; h=$(row_height "$SZW"); says "row height" "$h"; [ "$h" = 20 ]'
		check "⌘− makes the $1's text smaller: shorter rows" 'lk_key "$SZW" "-" "command down"; wait_until 5 "shorter rows" "[ \"\$(row_height \"\$SZW\")\" -lt 20 ]"; h=$(row_height "$SZW"); says "row height" "$h"; [ "$h" -lt 20 ]'
		check "⌘= makes the $1's text bigger, back to 20 pt" 'lk_key "$SZW" "=" "command down"; wait_until 5 "20 pt rows" "[ \"\$(row_height \"\$SZW\")\" = 20 ]"; h=$(row_height "$SZW"); says "row height" "$h"; [ "$h" = 20 ]'
	else
		skip "⌘+, ⌘0, ⌘− and ⌘= in the $1" "the $1's rows are 20 pt tall at the first text size"
	fi
}
# Inside "$(…)", the Mac's /bin/sh (bash 3.2) broke this awk program's quoting, so it lives here.
# The copy keeps the file's tabs, but a row's text shows its indent another way.
trim_start() {
	sed 's/^[[:space:]]*//'
}
step_thirty() {
	echo "$1" | awk '{ print $1 + 30, $2 + 30 }'
}
# One request reads every row's text from the code table.
code_row_number() {
	lk -e "tell table 1 of scroll area 1 of window \"$1\"" -e 'set v to value of static text 1 of UI element 1 of every row' -e 'end tell' \
		-e 'set AppleScript'"'"'s text item delimiters to linefeed' -e 'return v as text' | awk -v t="$2" 'index($0, t) { print NR, index($0, t) - 1, length(t), length($0); exit }'
}
code_row_rect() {
	lk -e "tell static text 1 of UI element 1 of row $2 of table 1 of scroll area 1 of window \"$1\"" -e 'set {px, py} to position' -e 'set {sx, sy} to size' -e 'end tell' \
		-e 'return (px as text) & " " & py & " " & sx & " " & sy'
}
# A missing row fails at once; a row out of view, up and down or to the side, is scrolled to by setting its scroll bar, not by wheel events.
# The colors are read from the screen, so the window must be in front.
in_view() {
	lk_front "$1"
	set -- "$1" "$2" $(code_row_number "$1" "$2")
	[ -n "${3:-}" ] || { says "no row has" "$2"; return 1; }
	_w="$(lk_position "$1") $(size_of "$1")"
	_r=$(code_row_rect "$1" "$3")
	if ! echo "$_r $_w" | awk '{ exit !($2 >= $6 + 60 && $2 + $4 <= $6 + $8) }'; then
		scroll_bar "$1" AXVerticalOrientation "(($3 - 1) * ${_r##* } - ay / 2) / ((count rows of table 1) * ${_r##* } - ay)"
		wait_until 3 "\"$2\" in view" "echo \"\$(code_row_rect \"$1\" $3) $_w\" | awk '{ exit !(\$2 >= \$6 + 60 && \$2 + \$4 <= \$6 + \$8) }'" >/dev/null || { says "still out of view" "$2: $(code_row_rect "$1" "$3")"; return 1; }
		_r=$(code_row_rect "$1" "$3")
	fi
	# A row's width is the table's, not its text's, so the text is placed by the code font's advance: 0.6 of POINT (12.5) in file_window.rs.
	_span="echo \"\$(code_row_rect \"$1\" $3) $4 $5\" | awk '{ print \$1 + \$5 * 7.5, \$1 + (\$5 + \$6) * 7.5 }'"
	_s=$(eval "$_span")
	if ! echo "$_s $_w" | awk '{ exit !($1 >= $3 && $2 <= $3 + $5 - 20) }'; then
		_f=$(echo "$_r $_s $_w" | awk '{ print ($5 + $6) / 2 - $1 - $9 / 2 }')
		scroll_bar "$1" AXHorizontalOrientation "$_f / (item 1 of (get size of table 1) - ax)"
		wait_until 3 "\"$2\" in view across" "$_span | awk -v x=${_w%% *} -v w=$(echo "$_w" | cut -d" " -f3) '{ exit !(\$1 >= x && \$2 <= x + w - 20) }'" >/dev/null || { says "still out of view across" "$2: $(eval "$_span")"; return 1; }
		_r=$(code_row_rect "$1" "$3")
	fi
	echo "$_r"
}
# Sets the scroll bar with this orientation to an AppleScript fraction that may use the scroll area's size (ax, ay) and table 1.
scroll_bar() {
	lk -e "tell scroll area 1 of window \"$1\"" -e 'set {ax, ay} to size' -e "set f to $3" -e 'if f < 0 then set f to 0' -e 'if f > 1 then set f to 1' \
		-e 'repeat with b in scroll bars' -e "if value of attribute \"AXOrientation\" of b is \"$2\" then set value of b to f" -e 'end repeat' -e 'end tell' >/dev/null
}
year_count() {
	term_text "$1" | grep -o "$(date +%Y)" | wc -l | tr -d ' '
}
# A full screen keeps the same number of dates, so a new one shows as a new last line.
last_date() {
	term_text "$1" | grep "$(date +%Y)" | tail -1
}
board_count() {
	osascript -l JavaScript -e "ObjC.import('AppKit'); \$.NSPasteboard.generalPasteboard.changeCount" 2>>"$RESULTS"
}
copied_after() {
	printf 'none' | pbcopy
	_count=$(board_count)
	"$@"
	_win=$(front_window)
	# Copy went out with the selection on screen and still found nothing to copy, so a file window's selected text is read first.
	if [ -n "$(lk_find "$_win" AXTable file.code)" ]; then
		wait_until 5 "the selected text in \"$_win\"" '[ -n "$(lk_value "$_win" AXTable file.code)" ]' || return 1
	fi
	# Cmd-C sent by System Events, and Copy pressed with the Edit menu closed, were sometimes lost after a drag that did select; Edit is opened, then Copy clicked.
	lk -e 'set frontmost to true' -e 'click menu bar item "Edit" of menu bar 1' -e 'click menu item "Copy" of menu 1 of menu bar item "Edit" of menu bar 1' >/dev/null
	# pbpaste passed this wait once with the board still holding none, so only a new write to the board counts.
	wait_until 5 "the clipboard" '[ "$(board_count)" != "$_count" ] && [ "$(pbpaste)" != none ]' || {
		says "Edit > Copy enabled, board writes before and now" "$(lk -e 'get enabled of menu item "Copy" of menu 1 of menu bar item "Edit" of menu bar 1'), $_count → $(board_count)"
		says "focused element, clipboard types, selected text" "$(lk -e 'set f to value of attribute "AXFocusedUIElement"' -e 'return (role of f) & " " & (description of f)') | $(osascript -l JavaScript -e "ObjC.import('AppKit'); ObjC.deepUnwrap(\$.NSPasteboard.generalPasteboard.types).join(',')" 2>>"$RESULTS") | $(lk_value "$_win" AXTable file.code | head -3 | tr '\n' '|')"
		return 1
	}
}
screen_size() {
	osascript -l JavaScript -e "ObjC.import('AppKit'); const f = \$.NSScreen.mainScreen.frame; f.size.width + ' ' + f.size.height" 2>>"$RESULTS"
}
screen_mid_x() {
	osascript -l JavaScript -e "ObjC.import('AppKit'); const f = \$.NSScreen.mainScreen.frame; f.origin.x + f.size.width / 2" 2>>"$RESULTS"
}
clean_fixture() {
	git -C "$FIX" checkout -q -- mount/marker
	git -C "$FIX" checkout -q HEAD -- samples/page.html .gitignore
	for f in m3 m4; do
		[ -e "$FIX/.devcontainer/devcontainer-lock.json.$f" ] && mv "$FIX/.devcontainer/devcontainer-lock.json.$f" "$FIX/.devcontainer/devcontainer-lock.json"
	done
	rm -rf "$FIX/m3-new.ts" "$FIX/m3-ignored" "$FIX/m4-new.rs" "$FIX/m4-notes.md" "$FIX/m4-page.html" "$FIX/m10-typed.txt" "$FIX/untitled" "$FIX/untitled folder" "$FIX/m10-menu.txt" "$FIX/m10-renamed.txt" "$FIX/m10-stack.txt" "$FIX/files-test" "$FIX/a.txt" "$MT" "$FIX/menus-new.txt" "$FIX/menus-ignore.txt" "$FIXB/CVS"
	# A run stopped inside M5 or M6 left its values here; the subshell keeps them out of this run.
	if [ -f "$HERE/build/leftover.sh" ]; then
		(. "$HERE/build/leftover.sh" && m5_cleanup; m6_cleanup) >/dev/null 2>&1
		rm -f "$HERE/build/leftover.sh"
	fi
}

# Rectangles are "x y w h" in screen points, as System Events gives them.
lk_rect() {
	ax rect "$1" "$2" "$3"
}
# check's eval sees check's own $1 and $2, so rectangles go into named variables.
read_rect() {
	# shellcheck disable=SC2086
	set -- $1
	RX=${1:-0} RY=${2:-0} RW=${3:-0} RH=${4:-0}
}
left_of() {
	echo "$1" | awk -v d="$2" '{ print $1 - d, $2, d, $4 }'
}
# at RECT X Y W H prints a rectangle; each part is shell arithmetic on the rectangle's x, y, w and h.
# Old bash as /bin/sh mangles backslashes inside nested $( ), so check strings use this instead of awk.
at() {
	# shellcheck disable=SC2086
	set -- $1 "$2" "$3" "$4" "$5"
	x=${1%.*} y=${2%.*} w=${3%.*} h=${4%.*}
	echo "$(($5)) $(($6)) $(($7)) $(($8))"
}
mid() {
	echo "$1" | awk '{ printf "%d %d\n", $1 + $3 / 2, $2 + $4 / 2 }'
}
LOOK="$HERE/build/look.bmp"
look_at() {
	_m=$1 _r=$2
	shift 2
	# shellcheck disable=SC2086
	[ "$(echo $_r | wc -w)" -eq 4 ] || return 1
	# shellcheck disable=SC2086
	set -- $_r "$@"
	_x=$(printf %.0f "$1") _y=$(printf %.0f "$2") _w=$(printf %.0f "$3") _h=$(printf %.0f "$4")
	shift 4
	screencapture -x -t bmp -R "$_x,$_y,$_w,$_h" "$LOOK" && python3 "$HERE/test-look.py" "$_m" "$LOOK" "$_w" "$_h" "$@"
}
has_color() {
	[ -n "$1" ] && [ "$(look_at near "$1" "$2")" = 1 ]
}
share_over() {
	[ -n "$1" ] && look_at share "$1" "$2" | awk -v m="$3" '{ exit !($1 > m) }'
}
says() {
	echo "  $1: $2" >>"$RESULTS"
}
mouse() {
	osascript -l JavaScript -e "ObjC.import('CoreGraphics');
		const ev = (t, x, y) => { const e = \$.CGEventCreateMouseEvent(null, t, \$.CGPointMake(x, y), 0); \$.CGEventSetIntegerValueField(e, 1, 1); \$.CGEventPost(0, e); };
		const wheel = (unit, n) => \$.CGEventPost(0, \$.CGEventCreateScrollWheelEvent2(null, unit, 1, n, 0, 0));
		$1" >/dev/null 2>>"$RESULTS"
}
move_to() {
	mouse "ev(5, $1, $2); delay(0.4);"
}
drag() {
	mouse "ev(5, $1, $2); delay(0.2); ev(1, $1, $2); delay(0.1);
		for (let i = 1; i <= 10; i++) { ev(6, $1 + ($3 - $1) * i / 10, $2 + ($4 - $2) * i / 10); delay(0.03); }
		for (let t = 0; t < ${5:-0} * 10; t++) { ev(6, $3, $4); delay(0.1); }
		ev(2, $3, $4); delay(0.2);"
}
drag_to() {
	_flags=0
	[ "${5:-}" = option ] && _flags=0x80000
	[ "${5:-}" = command ] && _flags=0x100000
	_space=false
	[ "${7:-}" = space ] && _space=true
	osascript -l JavaScript -e "ObjC.import('CoreGraphics');
		const post = (e) => { if ($_flags) \$.CGEventSetFlags(e, $_flags); \$.CGEventPost(0, e); };
		const ev = (t, x, y) => { const e = \$.CGEventCreateMouseEvent(null, t, \$.CGPointMake(x, y), 0); \$.CGEventSetIntegerValueField(e, 1, 1); post(e); };
		ev(5, $1, $2); delay(0.2); ev(1, $1, $2); delay(0.1);
		for (let i = 1; i <= 10; i++) { ev(6, $1 + ($3 - $1) * i / 10, $2 + ($4 - $2) * i / 10); delay(0.03); }
		for (let t = 0; t < ${6:-0} * 10; t++) { ev(6, $3, $4); delay(0.1); }
		if ($_space) { for (const down of [true, false]) { post(\$.CGEventCreateKeyboardEvent(null, 49, down)); delay(0.05); } delay(0.2); }
		ev(2, $3, $4); delay(0.2);" >/dev/null 2>>"$RESULTS"
}
# Drags from $1 $2 to $3 $4, presses Space there when $6 is space, holds $5 s, then drops at once on $7 $8.
drag_via() {
	_space=false
	[ "$6" = space ] && _space=true
	osascript -l JavaScript -e "ObjC.import('CoreGraphics');
		const ev = (t, x, y) => { const e = \$.CGEventCreateMouseEvent(null, t, \$.CGPointMake(x, y), 0); \$.CGEventSetIntegerValueField(e, 1, 1); \$.CGEventPost(0, e); };
		ev(5, $1, $2); delay(0.2); ev(1, $1, $2); delay(0.1);
		for (let i = 1; i <= 10; i++) { ev(6, $1 + ($3 - $1) * i / 10, $2 + ($4 - $2) * i / 10); delay(0.03); }
		if ($_space) { for (const down of [true, false]) { \$.CGEventPost(0, \$.CGEventCreateKeyboardEvent(null, 49, down)); delay(0.05); } }
		for (let t = 0; t < $5 * 10; t++) { ev(6, $3, $4); delay(0.1); }
		ev(6, $7, $8); delay(0.05); ev(2, $7, $8); delay(0.2);" >/dev/null 2>>"$RESULTS"
}
# Drags from $1 $2 and holds at the point written in the file $3, which can change mid-drag; "drop" there drops, and $4 s drops anyway.
drag_steer() {
	osascript -l JavaScript -e "ObjC.import('CoreGraphics');
		const ev = (t, x, y) => { const e = \$.CGEventCreateMouseEvent(null, t, \$.CGPointMake(x, y), 0); \$.CGEventSetIntegerValueField(e, 1, 1); \$.CGEventPost(0, e); };
		const read = () => { const s = \$.NSString.stringWithContentsOfFileEncodingError('$3', 4, null); return s.isNil() ? '' : s.js.trim(); };
		let x = $1, y = $2;
		ev(5, x, y); delay(0.2); ev(1, x, y); delay(0.1);
		for (let t = 0; t < $4 * 10; t++) {
			const at = read();
			if (at === 'drop') break;
			const [nx, ny] = at.split(' ').map(Number);
			if (nx > 0 && ny > 0 && (nx !== x || ny !== y)) { for (let i = 1; i <= 10; i++) { ev(6, x + (nx - x) * i / 10, y + (ny - y) * i / 10); delay(0.03); } x = nx; y = ny; }
			ev(6, x, y); delay(0.1);
		}
		ev(2, x, y); delay(0.2);" >/dev/null 2>>"$RESULTS"
}
# A failed try can leave the button down, which would turn the next click into a drag.
release_mouse() {
	mouse "if (\$.CGEventSourceButtonState(0, 0)) { const p = \$.CGEventGetLocation(\$.CGEventCreate(null)); ev(2, p.x, p.y); delay(0.2); }"
}
hold_and_scroll() {
	mouse "ev(5, $1, $2); delay(0.2); ev(1, $1, $2); delay(0.1);
		for (let i = 0; i < 10; i++) { wheel(1, -3); delay(0.05); ev(6, $1, $2); delay(0.05); }
		ev(2, $1, $2); delay(0.2);"
}
# Lines by default; a third argument scrolls that many pixels.
scroll_wheel() {
	if [ -n "${3:-}" ]; then _u=0 _n=$3; else _u=1 _n=-3; fi
	mouse "ev(5, $1, $2); delay(0.1); wheel($_u, $_n); delay(0.3);"
}
# Compares the pointer with AppKit's named cursors by hot spot and size; any one named matches.
# NSCursor's built-in cursors are undefined in JXA until NSApplication exists.
cursor_is() {
	[ "$(osascript -l JavaScript -e "ObjC.import('AppKit'); \$.NSApplication.sharedApplication; const c = \$.NSCursor.currentSystemCursor;
		[$(printf "'%s'," "$@")].some(n => { try { const w = \$.NSCursor[n]; return c.hotSpot.x === w.hotSpot.x && c.hotSpot.y === w.hotSpot.y && c.image.size.width === w.image.size.width && c.image.size.height === w.image.size.height } catch (e) { return false } })" 2>>"$RESULTS")" = true ]
}
# hovers WINDOW ID: a row's value says hover while the mouse is over it. Hover only shows while Lookout is the active app.
hovers() {
	to_front "$1" || return 1
	move_to 5 300
	_hw=$1 _hid=$2
	_hb=$(lk_value "$1" AXButton "$2")
	_hp=$(lk_find "$1" AXButton "$2" | head -1)
	[ -n "$_hp" ] || { says "$2" "not found"; return 1; }
	# shellcheck disable=SC2086
	move_to $_hp
	wait_until 3 "$2 to say hover" '[ "$(lk_value "$_hw" AXButton "$_hid")" = hover ]'
	_ha=$(lk_value "$1" AXButton "$2")
	move_to 5 300
	says "$2 value before and while hovering" "${_hb:-none} → ${_ha:-none}"
	[ "$_hb" != hover ] && [ "$_ha" = hover ]
}
# A paused run keeps the Lookout it opened, so an app fix reaches a retry only through this: build it, then reopen Lookout with its project windows.
# Past 30 s every osascript is killed, so a build ends the try and the next retry reopens; the windows to reopen wait in build/reopen.
app_current() {
	_bin="$APP/Contents/MacOS/Lookout"
	if ! app_built; then
		says "the app changed" "building it in the VM, log in build/build.log"
		build_app || { says build "failed, see build/build.log"; return 1; }
		says build "done; retry to reopen Lookout with it"
		return 1
	fi
	_pid=$(app_pid)
	if [ -n "$_pid" ]; then
		_started=$(date -j -f "%a %b %d %T %Y" "$(ps -o lstart= -p "$_pid" | sed "s/ *\$//")" +%s)
		[ "$_started" -lt "$(stat -f %m "$_bin")" ] || return 0
		lk_windows >"$HERE/build/reopen"
		says "Lookout is older than its build, so it reopens; windows were" "$(tr "\n" ";" <"$HERE/build/reopen")"
		[ -s "$HERE/build/reopen" ] || { says "windows" "none read"; return 1; }
		pkill -x Lookout
		wait_for_quit || return 1
	fi
	[ -s "$HERE/build/reopen" ] || { says Lookout "not running, and build/reopen does not list its windows"; return 1; }
	open $STACKS "$APP" && lk_wait Projects 20 || return 1
	if grep -qxF "$FW" "$HERE/build/reopen"; then lk_open_project "$FIX" && lk_wait "$FW" 10 || return 1; fi
	if grep -qxF "$BW" "$HERE/build/reopen"; then lk_open_project "$FIXB" && lk_wait "$BW" 10 || return 1; fi
	grep -qx Projects "$HERE/build/reopen" || lk_close Projects
	rm -f "$HERE/build/reopen"
	says "windows now" "$(lk_windows | tr "\n" ";")"
}
# Pixel checks read the screen, so the window must be in front first.
to_front() {
	lk_front "$1"
	wait_until 5 "\"$1\" in front" "[ \"\$(front_window)\" = \"$1\" ]"
}
# AXRaise only puts a window on top; a drag needs it to be the main (key) window too.
to_key() {
	to_front "$1" || return 1
	lk -e "set value of attribute \"AXMain\" of window \"$1\" to true" >/dev/null
	wait_until 5 "\"$1\" as the main window" "[ \"\$(lk -e 'get value of attribute \"AXMain\" of window \"$1\"')\" = true ]"
}
title_bar_ok() {
	to_front "$1" || return 1
	read_rect "$(win_rect "$1")"
	_m=$(look_at mean "$((RX + 80)) $((RY + 6)) 30 14")
	says "title bar color" "$_m"
	echo "$_m" | awk '{ mx = $1; mn = $1; for (i = 2; i <= 3; i++) { if ($i > mx) mx = $i; if ($i < mn) mn = $i } exit !(mn >= 8 && mx <= 64 && mx - mn <= 14) }' || return 1
	_l=$(look_at rowlines "$((RX + 80)) $RY 20 70")
	says "lines under the title bar" "${_l:-none}"
	[ -n "$_l" ]
}
row_colors() {
	_r=$(in_view "$1" "$2") || return 1
	# A row much wider than the window reports a nonsense width (-14886 for a 15,000-character line), so it is cut at the window's edges.
	_r=$(echo "$_r $(lk_position "$1") $(size_of "$1")" | awk '{ e = $5 + $7; if ($3 <= 0 || $1 + $3 > e) $3 = e - $1; if ($1 < $5) { $3 -= $5 - $1; $1 = $5 } print $1, $2, $3, $4 }')
	shift 2
	_got=$(look_at glyph "$_r" "$@")
	says "colors $*" "$_got at $_r, hues $(look_at hues "$_r")"
	[ "$_got" = "$(printf '1 %.0s' "$@" | sed 's/ $//')" ]
}

# JavaScript for Automation's bridge has no CGPreflightScreenCaptureAccess, so Python calls it.
screen_access() {
	python3 -c "import ctypes; f = getattr(ctypes.CDLL('/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics'), '$1'); f.restype = ctypes.c_bool; print(f())" 2>&1
}
if [ "$(screen_access CGPreflightScreenCaptureAccess)" != True ]; then
	screen_access CGRequestScreenCaptureAccess >/dev/null
	[ -n "${LOOKOUT_TEST_HERE:-}" ] && echo "waiting for Screen Recording permission" >"$HERE/build/status"
	echo "${YELLOW}Allow Terminal to record the screen in System Settings → Privacy & Security → Screen & System Audio Recording. The test goes on once it is allowed.${RESET}"
	open "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
	# Each check is a new process, so it sees the permission without restarting Terminal.
	while [ "$(screen_access CGPreflightScreenCaptureAccess)" != True ]; do sleep 2; done
	[ -n "${LOOKOUT_TEST_HERE:-}" ] && echo "running" >"$HERE/build/status"
fi

FIX_UP=false
case "$ONLY" in m6 | m6-budget) ;; *)
	echo "== M1 smoke checks"
	check "the fixture is clean and Lookout is opened" 'clean_fixture; open $STACKS "$APP"'
	check "the app is running" 'wait_until 10 "Lookout to start" "[ -n \"\$(app_pid)\" ]"'
	check "the Projects window opened" 'lk_wait Projects 20 || { says "screen locked" "$(screen_locked && echo yes || echo no)"; false; }'
	if check "the fixture window opened" '{ lk_windows | grep -qxF "$FW" || lk_open_project "$FIX"; } && lk_wait "$FW" 10'; then
		if check "the fixture container is running" 'start_container "$FW" && running "$FW"'; then
			FIX_UP=true
			check "the status dot says running and the container runs in docker" 'state=$(container_status "$FW"); says status "$state"; id=$(docker ps -q --filter "label=devcontainer.local_folder=$FIX" | head -1); says "docker container" "${id:-none}"; [ "$state" = running ] && [ -n "$id" ]'
		fi
	else
		skip "the fixture container is running" "the fixture window opened"
	fi
	;;
esac

if [ -z "$ONLY" ] && ! $FIX_UP; then
	skip "M1 look, Tasks, Claude and Sessions" "the fixture container running"
elif [ -z "$ONLY" ]; then
	check "Shift-Command-0 brings the Projects window back" 'lk_close Projects; wait_until 10 "Projects to close" "! lk_windows | grep -qx Projects" && lk_front "$FW" && lk -e "key code 29 using {command down, shift down}" >/dev/null && lk_wait Projects 10 || { says "the Projects… menu item shortcut" "$(shortcut_of Lookout "Projects…")"; false; }'
	check "clicking the Dock icon brought the Projects window to the front over the fixture window" 'lk_front "$FW"; osascript -e "tell application \"System Events\" to tell process \"Dock\" to click UI element \"Lookout\" of list 1" >/dev/null 2>>"$RESULTS"; wait_until 5 "Projects in front" "[ \"\$(front_window)\" = Projects ]"'
	check "the Projects window is tall" 'psize=$(size_of Projects); says size "$psize"; [ "${psize#* }" -gt "${psize% *}" ]'
	check "the fixture window grows taller but not wider" 'before=$(size_of "$FW"); w=${before% *} h=${before#* }; lk -e "set size of window \"$FW\" to {$((w + 200)), $((h - 100))}" >/dev/null; after=$(size_of "$FW"); lk -e "set size of window \"$FW\" to {$w, $h}" >/dev/null; says "size, asked for 200 wider and 100 shorter, since the window may already be as tall as the screen" "$before → $after"; [ "${after% *}" = "$w" ] && [ "${after#* }" -lt "$h" ]'
	check "the Lookout menu has Change Project List Location…" 'lk_menu_items Lookout | grep -q "^Change Project List Location…|"'

	echo "== M1 look"
	check "the Dock icon is purple to pink" 'dock_on_main && hues=$(look_at hues "$(dock_rect)"); says hues "$hues"; echo "$hues" | grep -Eq "purple|pink"'
	check "the Projects window has a dark gray title bar with a thin line under it" 'title_bar_ok Projects'
	check "the Projects window shows the binoculars icon left of Lookout" 'to_front Projects && hues=$(look_at hues "$(left_of "$(lk_rect Projects AXStaticText Lookout)" 44)"); says hues "$hues"; echo "$hues" | grep -Eq "purple|pink"'
	check "a thin line is under the Projects header" 'to_front Projects && [ -n "$(look_at rowlines "$(at "$(lk_rect Projects AXStaticText Lookout)" x "y + h" 80 40)")" ]'
	check "the Projects window has no table or column headers" '! lk_elements Projects | cut -f1 | grep -Eqx "AXSortButton|AXColumn"'
	check "the fixture row has a colored dot" 'to_front Projects && [ -n "$(look_at hues "$(left_of "$(lk_rect Projects AXStaticText fixture)" 30)")" ]'
	case "$FIX" in "$HOME"/*) fix_shown="~${FIX#"$HOME"}" ;; *) fix_shown=$FIX ;; esac
	check "the fixture row shows its folder, with ~ for the home folder" 'says folder "$fix_shown"; lk_elements Projects | cut -f2 | grep -qxF "$fix_shown"'
	check "the fixture row has Open and More" 'row=$(lk_find Projects AXButton projects.open.fixture); more=$(lk_find Projects AXButton projects.more.fixture); says "projects.open.fixture, projects.more.fixture" "${row:-none}, ${more:-none}"; [ -n "$more" ] || lk_dump Projects; [ -n "$row" ] && [ -n "$more" ] && [ -n "$(lk_find Projects AXButton More)" ]'
	check "the fixture row lights up on hover" 'app_current && hovers Projects projects.open.fixture'
	check "More opens a menu" '[ -z "$(lk_popup)" ] || lk -e "key code 53" >/dev/null; open_row_menu; items=$(lk_popup | cut -f1 | paste -sd, -); says "menu items" "${items:-none}"; [ "$items" = Remove ]'
	check "the menu item has a trash icon before its name" '[ -n "$(lk_popup)" ] || open_row_menu; items=$(lk_popup | cut -f1 | paste -sd, -); says "menu open with" "${items:-none}"; says "trash icon" "not checked, since accessibility does not show the image of a menu item"; [ "$items" = Remove ]'
	if check "its Remove takes fixture-b off the list" 'item=$(lk_popup | awk -F"\t" "\$1 == \"Remove\" { print int(\$2 + \$4 / 2), int(\$3 + \$5 / 2); exit }"); says "Remove at" "${item:-none}"; [ -n "$item" ] && click_at $item; wait_until 10 "fixture-b to leave the list" "[ -z \"\$(lk_find Projects AXButton projects.open.fixture-b)\" ]"'; then
		check "Open Project… puts fixture-b back on the list" 'lk_open_project "$FIXB"; wait_win_like "Lookout — fixture-b" >/dev/null && lk_close "Lookout — fixture-b"; wait_until 10 "fixture-b on the list" "[ -n \"\$(lk_find Projects AXButton projects.open.fixture-b)\" ]"'
	fi
	check "Open Project… is at the bottom right" 'op=$(lk_rect Projects AXButton "Open Project…"); read_rect "$(win_rect Projects)"; [ -n "$op" ] && [ "$(echo "$op" | cut -d" " -f1)" -gt $((RX + RW / 2)) ] && [ "$(echo "$op" | cut -d" " -f2)" -gt $((RY + RH - 80)) ]'
	check "a thin line is above the Projects bottom bar" '[ -n "$(look_at rowlines "$(at "$(lk_rect Projects AXButton "Open Project…")" x "y - 24" 60 24)")" ]'

	check "the fixture window is narrow and tall" 'read_rect "$(win_rect "$FW")"; [ "$RH" -gt "$RW" ]'
	check "the rail has Files, Changes, Terminal and Ports, top to bottom" 'ys=$(for n in files changes terminal ports; do lk_rect "$FW" AXRadioButton "rail.$n" | cut -d" " -f2; done | tr "\n" " "); says "rail tops" "$ys"; [ "$(echo "$ys" | wc -w | tr -d " ")" = 4 ] && [ "$ys" = "$(echo "$ys" | tr " " "\n" | sed "/^\$/d" | sort -n | tr "\n" " ")" ]'
	check "the four rail buttons are the same size" 'sizes=$(for n in files changes terminal ports; do lk_rect "$FW" AXRadioButton "rail.$n" | cut -d" " -f3,4; done | sort -u); says sizes "$(echo "$sizes" | tr "\n" "|")"; [ -n "$sizes" ] && [ "$(echo "$sizes" | wc -l | tr -d " ")" = 1 ]'
	check "the toolbar has Stop, Restart and claude" 'ok=true; for n in Stop Restart toolbar.task.claude; do [ -n "$(lk_find "$FW" "*" "$n")" ] || { says missing "$n"; ok=false; }; done; $ok'

	echo "== M1 Rail"
	for v in files:Files changes:Changes ports:Ports terminal:Terminal; do
		check "${v#*:} on the rail selects it alone and shows the ${v#*:} view" 'lk_press "$FW" "rail.${v%%:*}" AXRadioButton && wait_until 5 "the ${v#*:} view" "[ \"\$(lk_value \"\$FW\" AXRadioButton rail.${v%%:*})\" = 1 ] && lk_find \"\$FW\" AXStaticText \"${v#*:}\" | grep -q ."; vals=$(for n in files changes terminal ports; do printf "%s=%s " "$n" "$(lk_value "$FW" AXRadioButton "rail.$n")"; done); says values "$vals"; [ "$(echo "$vals" | grep -o "=1" | wc -l | tr -d " ")" = 1 ]'
	done
	check "the rail's Ports button names how many ports listen" 'l=$(lk_label "$FW" AXRadioButton rail.ports); says label "$l"; echo "$l" | grep -Eq "^Ports: [0-9]+ of [0-9]+ listening\$"'

	echo "== Terminal tasks"
	# Sessions left from an earlier run would change the states and the shell's number.
	check "no session is left from an earlier run" 'devcontainer exec --workspace-folder "$FIX" sh -c "pkill -x abduco; true" >/dev/null 2>&1; wait_until 20 "the old sessions to end" "[ -z \"\$(devcontainer exec --workspace-folder \"\$FIX\" abduco 2>/dev/null | tail -n +2)\" ]"'
	check "the Terminal view is read again with Command-R" 'lk_press "$FW" rail.terminal AXRadioButton && lk_key "$FW" r "command down"'
	for t in claude server ticker check; do
		check "Terminal lists $t, stopped, with Start" 'wait_until 15 "$t, stopped" "[ \"\$(row_state \"\$FW\" task \"\$t\")\" = stopped ]" && ! has_session "$t" && lk_find "$FW" AXButton "terminal.task.$t.start" | grep -q .'
	done
	check "ticker shows its command" 'lk_has "$FW" "while true; do date; sleep 5; done"'
	check "a note is under the list" 'lk_has "$FW" "Tasks and terminals keep running in the background."'
	check "ticker opens its window when started" '{ [ -z "$(lk_find "$FW" AXButton terminal.task.ticker.start)" ] || lk_press "$FW" terminal.task.ticker.start; } && wait_until 15 "ticker to run" "has_session ticker" && lk_wait "fixture: ticker — while true; do date; sleep 5; done" 20'
	check "ticker's row has an attached pill and Show" 'wait_until 10 "ticker'\''s state pill" "lk_find \"\$FW\" \"*\" terminal.task.ticker.state | grep -q ." && wait_until 10 "Show ticker" "lk_find \"\$FW\" AXButton \"Show ticker\" | grep -q ."'
	check "the ticker session runs in the container" 'has_session ticker'
	if check "the ticker window is open" 'TW="fixture: ticker — while true; do date; sleep 5; done"; keep TW; { lk_windows | grep -qxF "$TW" || lk_press "$FW" terminal.task.ticker.open; } && lk_wait "$TW" 20'; then
		check "the ticker window prints the date" 'wait_until 15 "a date" "[ \"\$(year_count \"\$TW\")\" -gt 0 ]"'
		check "it prints a new date about every 5 seconds" 'd=$(last_date "$TW"); says "dates on screen, last" "$(year_count "$TW"), $d"; wait_until 15 "a new date" "[ \"\$(last_date \"\$TW\")\" != \"\$d\" ]"; says "last date now" "$(last_date "$TW")"; [ "$(last_date "$TW")" != "$d" ]'
		check "the terminal is #0e0e10" 'lk_front "$TW"; read_rect "$(win_rect "$TW")"; c=$(look_at mean "$((RX + 20)) $((RY + RH - 6)) 20 3"); says color "$c"; echo "$c" | awk "{ d = 0; split(\"14 14 16\", w, \" \"); for (i = 1; i <= 3; i++) { x = \$i - w[i]; if (x < 0) x = -x; if (x > d) d = x }; exit !(d <= 4) }"'
		check "the terminal's text is not tinted" 'lk_front "$TW"; says "front window" "$(front_window)"; ta=$(term_area "$TW"); h=$(look_at hues "$ta"); says "hues in $ta" "${h:-none}"; [ -z "$h" ]'
		check "a small black margin is around the text" 'ta=$(term_area "$TW"); read_rect "$(win_rect "$TW")"; says "text area in window" "$ta in $RX $RY $RW $RH"; echo "$ta $RX $RW" | awk "{ l = \$1 - \$5; r = \$5 + \$6 - \$1 - \$3; exit !(l >= 2 && l <= 16 && r >= 2 && r <= 16) }"'
		check "lines are 1.5 times the 13 pt font apart" 'ta=$(term_area "$TW"); rows=$(term_text "$TW" | awk "END { print NR }"); says "rows in text area" "$rows in $ta"; echo "$ta $rows" | awk "{ p = \$4 / \$5; exit !(p > 18.5 && p < 21) }"'
		check "ticker says attached, with Show" 'wait_until 10 "ticker attached" "[ \"\$(row_state \"\$FW\" task ticker)\" = attached ]" && lk_find "$FW" AXButton "Show ticker" | grep -q .'
		check "the ticker window closed" 'lk_close "$TW"; wait_until 10 "the ticker window to close" "! lk_windows | grep -qxF \"\$TW\""'
		check "closing it showed a Detached from ticker toast" '{ wait_has "$FW" "Detached from ticker" 3 || { { lk_windows | grep -qxF "$TW" || { lk_press "$FW" terminal.task.ticker.open && lk_wait "$TW" 20; }; } && lk_close "$TW" && wait_has "$FW" "Detached from ticker" 10; }; } && lk_has "$FW" "Still running in the container."'
		check "the ticker session still runs after its window closed" 'has_session ticker'
		if check "Open on ticker opened it again" '{ lk_windows | grep -qxF "$TW" || lk_press "$FW" terminal.task.ticker.open; } && lk_wait "$TW" 20'; then
			check "opening it showed a Reattached to ticker toast" 'wait_has "$FW" "Reattached to ticker" 3 || { lk_close "$TW" && wait_until 10 "the ticker window to close" "! lk_windows | grep -qxF \"\$TW\"" && lk_press "$FW" terminal.task.ticker.open && lk_wait "$TW" 20 && wait_has "$FW" "Reattached to ticker" 5; }'
			check "it keeps printing dates" 'n=$(year_count "$TW"); wait_until 15 "a new date" "[ \"\$(year_count \"\$TW\")\" -gt $n ]"'
		fi
	else
		skip "the ticker window's dates, look and reopening it" "Open on ticker opened its window"
	fi
	# check ends after 3 s, so its checks press Start themselves when it shows, which a retry needs too.
	check "check runs and opens its window when started" '{ [ -z "$(lk_find "$FW" AXButton terminal.task.check.start)" ] || lk_press "$FW" terminal.task.check.start; } && wait_until 10 "check to run" "has_session check" && wait_win_like "fixture: check — " 10'
	check "check shows exited after it ends and Command-R" 'wait_until 25 "check to exit" "lk_key \"\$FW\" r \"command down\"; [ \"\$(row_state \"\$FW\" task check)\" = exited ]" || { says "check row" "$(lk_label "$FW" AXGroup terminal.task.check)"; says "sessions" "$(devcontainer exec --workspace-folder "$FIX" abduco 2>&1 | paste -sd "|" -)"; says "windows" "$(lk_windows | paste -sd "|" -)"; false; }'
	check "the check window closed" 'CK=$(win_like "fixture: check — "); { [ -z "$CK" ] || lk_close "$CK"; } && wait_until 10 "the check window to close" "[ -z \"\$(win_like \"fixture: check — \")\" ]"'
	check "check has Start again" 'lk_find "$FW" AXButton terminal.task.check.start | grep -q .'
	check "check runs again when started again" '{ [ -z "$(lk_find "$FW" AXButton terminal.task.check.start)" ] || lk_press "$FW" terminal.task.check.start; } && wait_until 10 "check to run" "[ \"\$(row_state \"\$FW\" task check)\" = attached ]" && wait_win_like "fixture: check — " 10'
	check "check shows exited again, with no error" 'wait_until 25 "check to exit" "lk_key \"\$FW\" r \"command down\"; [ \"\$(row_state \"\$FW\" task check)\" = exited ]" && ! lk_has "$FW" rror'
	check "the check window closed again" 'CK=$(win_like "fixture: check — "); { [ -z "$CK" ] || lk_close "$CK"; } && wait_until 10 "the check window to close" "[ -z \"\$(win_like \"fixture: check — \")\" ]"'

	echo "== Claude"
	if check "Open on claude opened its terminal window" '{ [ -z "$(lk_find "$FW" AXButton terminal.task.claude.start)" ] || lk_press "$FW" terminal.task.claude.start; }; wait_until 10 "claude to run" "[ \"\$(row_state \"\$FW\" task claude)\" != stopped ]" && { [ -n "$(win_like "fixture: claude — ")" ] || lk_press "$FW" terminal.task.claude.open; } && wait_win_like "fixture: claude — " 15 && CW=$(win_like "fixture: claude — ") && keep CW'; then
		check "Claude shows text in the window" 'wait_until 25 "Claude" "term_text \"\$CW\" | grep -qi claude"'
		check "Claude runs with colors, not plain white text" 'hues=$(look_at hues "$(term_area "$CW")"); says hues "$hues"; [ -n "$hues" ]'
		if check "View → Auto Talk is on with the claude window in front, without a check mark" 'e=$(view_item_enabled "Auto Talk" "$CW"); m=$(view_item_mark "Auto Talk" "$CW"); says "enabled, mark" "$e, ${m:-none}"; [ "$e" = true ] && [ -z "$m" ]'; then
			if check "Auto Talk gets a check mark when chosen, and its message reader runs in the container" 'lk_front "$CW" && lk_menu View "Auto Talk" && m=$(view_item_mark "Auto Talk" "$CW"); wait_until 10 "the message reader" "[ \"\$(auto_talk_reader)\" = running ]"; r=$(auto_talk_reader); says "mark, reader" "${m:-none}, $r"; [ -n "$m" ] && [ "$r" = running ]'; then
				check "Auto Talk loses its check mark when chosen again, and its message reader ends" 'lk_front "$CW" && lk_menu View "Auto Talk" && m=$(view_item_mark "Auto Talk" "$CW"); wait_until 10 "the message reader to end" "[ \"\$(auto_talk_reader)\" = none ]"; r=$(auto_talk_reader); says "mark, reader" "${m:-none}, $r"; [ -z "$m" ] && [ "$r" = none ]'
			else
				skip "Auto Talk turned off, with its message reader" "Auto Talk gets a check mark when chosen"
			fi
		else
			skip "Auto Talk's check mark and message reader" "View → Auto Talk is on with the claude window in front"
		fi
		# shellcheck disable=SC2046
		check "selected text in the Claude window copies with Command-C" 'copied_after drag $(term_area "$CW" | awk "{ print \$1 + 12, \$2 + 12, \$1 + \$3 - 12, \$2 + 60 }"); says "copied from Claude" "$(pbpaste | head -3)"; [ "$(pbpaste)" != none ] && [ -n "$(pbpaste | tr -d "[:space:]")" ]'
		check "the claude session still runs after its window closed" 'lk_close "$CW"; wait_until 10 "the claude window to close" "[ -z \"\$(win_like \"fixture: claude — \")\" ]" && has_session claude'
	else
		skip "Claude's window, colors, copy and its session" "Open on claude opened its window"
	fi

	echo "== Other terminals"
	check "the Terminal bar has + New terminal" 'lk_press "$FW" rail.terminal AXRadioButton && wait_until 5 "+ New terminal" "lk_find \"\$FW\" AXButton terminal.newTerminal | grep -q ."'
	check "ticker says attached, with Show" 'wait_until 10 "ticker attached" "[ \"\$(row_state \"\$FW\" task ticker)\" = attached ]" && has_session ticker && lk_find "$FW" AXButton "Show ticker" | grep -q .'
	check "claude says detached, with Open" 'wait_until 10 "claude detached" "[ \"\$(row_state \"\$FW\" task claude)\" = detached ]" && has_session claude && lk_find "$FW" AXButton "Open claude" | grep -q .'
	check "check says exited, with Start" '[ "$(row_state "$FW" task check)" = exited ] && lk_find "$FW" AXButton "Start check" | grep -q .'
	check "with no other terminal open, the list says how to open one" '[ -n "$(win_like "fixture: shell-")" ] || lk_has "$FW" "No other terminals. Use + New terminal to open one."'
	# abduco marks an ended session with +, and the badge counts the others.
	check "the Terminal badge counts the running sessions" 'n=$(devcontainer exec --workspace-folder "$FIX" abduco 2>/dev/null | tail -n +2 | grep -v "^+" | grep -c .); wait_until 10 "the Terminal badge" "[ \"\$(lk_badge \"\$FW\" rail.terminal)\" = \"$n\" ]"; says "running sessions, badge" "$n, $(lk_badge "$FW" rail.terminal)"; [ "$(lk_badge "$FW" rail.terminal)" = "$n" ]'
	# Like M6, the shell window is found by the start of its title; the whole title is recorded.
	SHELL_OPEN=false
	if check "+ New terminal opened shell-1" '{ [ -n "$(win_like "fixture: shell-")" ] || lk_press "$FW" terminal.newTerminal; } && wait_win_like "fixture: shell-" 20 && SW=$(win_like "fixture: shell-") && SH=${SW#fixture: } && SH=${SH%% — *} && keep SW SH && says "shell window" "$SW"'; then
		SHELL_OPEN=true
		check "shell-1 opened right of and below the ticker window" 'tpos=$(lk_position "$TW"); spos=$(lk_position "$SW"); says positions "$tpos → $spos"; [ "${spos% *}" -gt "${tpos% *}" ] && [ "${spos#* }" -gt "${tpos#* }" ]'
		check "shell-1 shows a prompt" 'wait_until 15 "the shell prompt" "[ -n \"\$(term_text \"\$SW\" | tr -d \"[:space:]\")\" ]"'
		if check "typing in shell-1 works" 'lk_key "$SW" "echo lookout-\$((40+2))" && lk -e "key code 36" >/dev/null && wait_until 10 "the echo" "term_text \"\$SW\" | grep -q lookout-42"'; then
			# keystroke can't type ESC or BEL, so the OSC 52 sequence is typed as base64.
			check "an OSC 52 copy in shell-1 reaches the clipboard" 'printf none | pbcopy; seq=$(printf "\033]52;c;%s\007" "$(printf lookout-osc52 | base64)" | base64); lk_key "$SW" "echo $seq | base64 -d" && lk -e "key code 36" >/dev/null && wait_until 5 "lookout-osc52 on the clipboard" "[ \"\$(pbpaste)\" = lookout-osc52 ]"; says clipboard "$(pbpaste)"; [ "$(pbpaste)" = lookout-osc52 ]'
			check "after Select All, shell-1's selected text for Speak Selection is what Copy copies" 'printf none | pbcopy; lk_key "$SW" a "command down" && lk_key "$SW" c "command down" && wait_until 5 "the copy" "[ \"\$(pbpaste)\" != none ]" && sel=$(term_selected "$SW") && says "selected text, clipboard" "$(printf %s "$sel" | tail -2 | tr "\n" "|") / $(pbpaste | tail -2 | tr "\n" "|")" && printf %s "$sel" | grep -q lookout-42 && [ "$sel" = "$(pbpaste)" ]'
			check "the View menu has Bigger ⌘+, Smaller ⌘−, Actual Size ⌘0" 'lk_front "$SW" && view=$(lk_menu_items View) && says "View menu" "$(printf "%s" "$view" | paste -sd ";" -)" && [ "$(printf "%s\n" "$view" | grep -A2 "^Bigger|" | paste -sd ";" -)" = "Bigger|+|0;Smaller|-|0;Actual Size|0|0" ]'
			check "Bigger is on with shell-1 in front and off with the project window in front" 'on=$(view_item_enabled Bigger "$SW"); off=$(view_item_enabled Bigger "$FW"); says "Bigger with shell-1, with the project window" "$on, $off"; [ "$on" = true ] && [ "$off" = false ]'
			check "Auto Talk is off with shell-1 or the project window in front" 's=$(view_item_enabled "Auto Talk" "$SW"); p=$(view_item_enabled "Auto Talk" "$FW"); says "Auto Talk with shell-1, with the project window" "$s, $p"; [ "$s" = false ] && [ "$p" = false ]'
			if check "shell-1 reports its rows and columns with stty" 'SZ0=$(term_size "$SW" sz0) && keep SZ0 && says "rows x columns at 13 pt" "$SZ0" && [ -n "$SZ0" ]'; then
				check "⌘+ makes shell-1's text bigger: fewer rows and columns" 'lk_key "$SW" "+" "command down" && s=$(term_size "$SW" sz1) && says "rows x columns" "$SZ0 → $s" && [ "${s%x*}" -lt "${SZ0%x*}" ] && [ "${s#*x}" -lt "${SZ0#*x}" ]'
				check "⌘0 puts shell-1 back at 13 pt" 'lk_key "$SW" 0 "command down" && s=$(term_size "$SW" sz2) && says "rows x columns" "$s" && [ "$s" = "$SZ0" ]'
				check "⌘− makes shell-1's text smaller: more rows and columns" 'lk_key "$SW" "-" "command down" && s=$(term_size "$SW" sz3) && says "rows x columns" "$SZ0 → $s" && [ "${s%x*}" -gt "${SZ0%x*}" ] && [ "${s#*x}" -gt "${SZ0#*x}" ]'
				check "⌘= also makes it bigger, back to 13 pt" 'lk_key "$SW" "=" "command down" && s=$(term_size "$SW" sz4) && says "rows x columns" "$s" && [ "$s" = "$SZ0" ]'
			else
				skip "⌘+, ⌘0, ⌘− and ⌘= in shell-1" "shell-1 reports its rows and columns with stty"
			fi
		else
			skip "an OSC 52 copy in shell-1" "typing in shell-1"
			skip "shell-1's selected text for Speak Selection" "typing in shell-1"
			skip "the View menu text size items, Auto Talk and ⌘+, ⌘0, ⌘−, ⌘= in shell-1" "typing in shell-1"
		fi
		check "the shell-1 row says \$SHELL -l and attached" 'lk_press "$FW" rail.terminal AXRadioButton && wait_has "$FW" "\$SHELL -l" 10 && wait_until 5 "$SH attached" "[ \"\$(row_state \"\$FW\" session \"\$SH\")\" = attached ]" || { says "windows, fixture window texts" "$(lk_windows | tr "\n" ";") / $(lk_elements "$FW" | cut -f2,3 | tr "\t\n" " |" | cut -c1-800)"; false; }'
		if check "with $SH in front, a session started in the container shows in the project window by itself" 'to_front "$SW" && devcontainer exec --workspace-folder "$FIX" abduco -n live-1 sleep 600 >/dev/null 2>&1; wait_until 5 "live-1, detached" "[ \"\$(row_state \"\$FW\" session live-1)\" = detached ]"; says "live-1 row, front window" "$(row_state "$FW" session live-1), $(front_window)"; [ "$(row_state "$FW" session live-1)" = detached ] && [ "$(front_window)" = "$SW" ]'; then
			check "with $SH in front, the session's row goes away when it is ended" 'to_front "$SW" && devcontainer exec --workspace-folder "$FIX" pkill -f "^abduco -n live-1" >/dev/null 2>&1; wait_until 5 "live-1 to go" "[ -z \"\$(row_state \"\$FW\" session live-1)\" ]"'
		else
			skip "the session's row going away" "the live-1 row"
		fi
		if check "with $SH in front, a new file raises the Changes badge by itself" 'rm -f "$FIX/live.txt"; to_front "$SW" && b=$(changes_badge) && echo x >"$FIX/live.txt" && wait_until 15 "the Changes badge to go up" "[ \"\$(changes_badge)\" = $((${b:-0} + 1)) ]"; r=$?; says "Changes badge, front window" "${b:-none} → $(changes_badge), $(front_window)"; [ $r = 0 ] && [ "$(front_window)" = "$SW" ]'; then
			check "the badge goes back when the file is removed" 'b=$(changes_badge); rm -f "$FIX/live.txt"; wait_until 15 "the Changes badge to go down" "[ \"\$(changes_badge)\" != \"$b\" ]"'
		else
			skip "the badge going back" "the badge to go up"
		fi
		check "Show on ticker brought its window to the front" 'lk_press "$FW" terminal.task.ticker.open; wait_until 5 "ticker in front" "[ \"\$(front_window)\" = \"\$TW\" ]"'
		check "no second ticker window opened" '[ "$(lk_windows | grep -cxF "$TW")" = 1 ]'
	else
		skip "shell-1's place, prompt, typing and Show" "+ New terminal opened shell-1"
	fi
fi

if { [ -z "$ONLY" ] && $FIX_UP; } || [ "$ONLY" = host ]; then
	echo "== Host tasks"
	check "no Terminal window is left from an earlier run" 'wait_until 15 "old Terminal windows to close" "term_closed \"\$HP\""'
	check "the Terminal view is read again with Command-R" 'lk_press "$FW" rail.terminal AXRadioButton && lk_key "$FW" r "command down"'
	for t in hostping; do
		check "Terminal lists $t with Start and a Host pill" 'wait_until 15 "$t, stopped" "lk_key \"\$FW\" r \"command down\"; [ \"\$(row_state \"\$FW\" task \"\$t\")\" = stopped ]" && lk_find "$FW" AXButton "terminal.task.$t.start" | grep -q . && lk_find "$FW" "*" "terminal.task.$t.host" | grep -q . && lk_find "$FW" "*" Host | grep -q .'
	done
	if check "Start on hostping opens Terminal, which prints ping" 'lk_press "$FW" terminal.task.hostping.start && { wait_until 20 "Lookout to say it started hostping" "lk_has \"\$FW\" \"start hostping\" || lk_has \"\$FW\" \"Started hostping\""; says "Lookout says" "$(lk_elements "$FW" | cut -f2,3 | grep -iE -A3 "start hostping|started hostping" | paste -sd "|" -)"; lk_has "$FW" "Started hostping"; } && wait_until 20 "ping in Terminal" "[ \"\$(pings)\" -ge 1 ]" || { says "Terminal windows" "$(term_ax text "" | grep -c @@window)"; false; }'; then
		check "hostping still says Start, and no Lookout window opened for it" '[ "$(row_state "$FW" task hostping)" = stopped ] && [ -z "$(win_like "fixture: hostping — ")" ]'
		if check "Command-Q quits Lookout with no dialog" 'lk_key "$FW" q "command down"; wait_for_quit 10'; then
			check "with Lookout closed, hostping still prints ping" 'n=$(pings); says "pings so far" "$n"; wait_until 15 "a new ping" "[ \"\$(pings)\" -gt $n ]"'
		else
			skip "hostping running with Lookout closed" "Command-Q quit Lookout"
		fi
		check "Lookout opened again with the fixture window" 'reopen_fixture && lk_press "$FW" rail.terminal AXRadioButton'
		check "the hostping Terminal window closed" 'wait_until 15 "the hostping Terminal window to close" "term_closed \"\$HP\""'
	else
		skip "hostping with Lookout closed" "hostping started in Terminal"
	fi
fi

m4_memory_and_idle() {
	echo "== M4 memory and idle"
	check "two project windows are open" '{ lk_windows | grep -qxF "$BW" || lk_open_project "$FIXB"; } && lk_wait "$BW" 10 && { file_windows | tail -n +4 | while IFS= read -r w; do lk_close "$w"; done; } && wait_until 10 "two project windows" "[ \"\$(lk_windows | grep -c \"^Lookout — \")\" = 2 ]"'
	check "three file or diff windows are open" 'lk_windows | sed "s/^/  open: /" >>"$RESULTS"; wait_until 10 "three file windows" "[ \"\$(file_windows | grep -c .)\" = 3 ]"'
	pid=$(app_pid)
	check "Lookout is still running, once" '[ -n "$pid" ] && [ "$(echo "$pid" | wc -l)" -eq 1 ]'
	idle_sample "file windows open"
	# The budget counts only two project windows and three file windows, so shell-1 and Projects are closed for the reading.
	check "Lookout uses under 70 MB" 'before=$(mem_mb "$pid"); close_all_but_budget; wait_until 10 "five windows" "[ \"\$(lk_windows | wc -l | tr -d \" \")\" = 5 ]"; says "windows, memory with all open" "$(lk_windows | tr "\n" ";") $before MB"; heap -s "$pid" 2>&1 | grep -E "^(Process|All zones)" >>"$RESULTS"; vmmap --summary "$pid" 2>&1 | grep -E "^(MALLOC|Physical footprint|TOTAL)" >>"$RESULTS"; mem_detail "$pid"; mb=$(mem_mb "$pid") && says footprint "$mb MB" && [ "$mb" -gt 0 ] && [ "$mb" -lt 70 ]'
	check "all file and diff windows closed" 'file_windows | while IFS= read -r w; do lk_close "$w"; done; lk_close "$BW"; wait_until 10 "the file windows to close" "[ -z \"\$(file_windows)\" ]"'
	check "no git child process is left" '[ -z "$(git_children "$pid")" ]'
}

case "$ONLY" in m4 | m5 | m6 | m6-budget | memory | host | files | menus | log) ;; *)
	echo "== M3 Changes and Files"
	check "Changes says No changes / Working tree matches HEAD." 'lk_press "$FW" rail.changes AXRadioButton && { wait_has "$FW" "No changes" 15 || { says "git status" "$(git -C "$FIX" status --porcelain | paste -sd "|" -)"; false; }; } && lk_has "$FW" "Working tree matches HEAD."'
	check "Changes shows mount/marker as modified, with its added count (made from the container while Lookout was behind)" 'back_to_terminal; [ -e "$FIX/m3-new.ts" ] || devcontainer exec --workspace-folder "$FIX" sh -c "printf \"one\\ntwo\\nthree\\n\" >m3-new.ts && echo changed >>mount/marker && mkdir -p m3-ignored && printf \"*\\n\" >m3-ignored/.gitignore && echo x >m3-ignored/out.bin" >/dev/null; lk_front "$FW"; says "Changes selected" "$(lk_value "$FW" AXRadioButton rail.changes)"; lk_press "$FW" rail.changes AXRadioButton; marker_add=$(git -C "$FIX" diff --numstat -- mount/marker | cut -f1); keep marker_add; says added "+$marker_add"; change_is mount/marker modified 15 && row_has "$FW" marker "+$marker_add"'
	check "Changes shows m3-new.ts as untracked, with +3" 'says "row" "$(lk_row "$FW" m3-new.ts)"; change_is m3-new.ts untracked 5 && row_has "$FW" m3-new.ts +3'
	check "nothing from m3-ignored shows" '! lk_has "$FW" m3-ignored'
	check "devcontainer-lock.json shows as deleted (made on the Mac)" 'back_to_terminal; [ -e "$FIX/.devcontainer/devcontainer-lock.json.m3" ] || mv "$FIX/.devcontainer/devcontainer-lock.json" "$FIX/.devcontainer/devcontainer-lock.json.m3"; lk_front "$FW"; change_is .devcontainer/devcontainer-lock.json deleted 15'
	check "devcontainer-lock.json.m3 shows as untracked" 'change_is .devcontainer/devcontainer-lock.json.m3 untracked 5'
	# It adds the line itself, so a retry sees the count go up by one from wherever it is; like M6's burst, it allows 15 s.
	check "with the fixture window in front, m3-new.ts's count goes up by one" 'n=$(lk_row "$FW" m3-new.ts | tr "|" "\n" | sed -n "s/^+//p" | head -1) && [ -n "$n" ] && lk_front "$FW" && t0=$(date +%s) && echo x >>"$FIX/m3-new.ts" && wait_row "$FW" m3-new.ts "+$((n + 1))" 15 && says "it went from +$n to +$((n + 1)) in" "$(( $(date +%s) - t0 )) s"'
	check "the Changes badge says 4" 'wait_until 5 "the Changes badge" "[ \"\$(lk_badge \"\$FW\" rail.changes)\" = 4 ]"; says badge "$(lk_badge "$FW" rail.changes)"; [ "$(lk_badge "$FW" rail.changes)" = 4 ]'
	check "Files shows .devcontainer, m3-ignored, mount, then m3-new.ts" 'lk_press "$FW" rail.files AXRadioButton && wait_until 10 "m3-new.ts in Files" "lk_find \"\$FW\" AXButton files.file.m3-new.ts | grep -q ." && order=$(for id in folder..devcontainer folder.m3-ignored folder.mount file.m3-new.ts; do echo "$(lk_find "$FW" AXButton "files.$id" | head -1 | cut -d" " -f2) $id"; done | sort -n | cut -d" " -f2 | tr "\n" " "); says order "$order"; [ "$order" = "folder..devcontainer folder.m3-ignored folder.mount file.m3-new.ts " ]'
	check "every folder starts closed" '[ -z "$(lk_find "$FW" AXButton files.file..devcontainer/devcontainer.json)" ] && [ -z "$(lk_find "$FW" AXButton files.file.m3-ignored/out.bin)" ]'
	check "pressing .devcontainer opened it" '{ [ -n "$(lk_find "$FW" AXButton files.file..devcontainer/devcontainer.json)" ] || lk_press "$FW" files.folder..devcontainer; } && wait_until 5 "devcontainer.json" "lk_find \"\$FW\" AXButton files.file..devcontainer/devcontainer.json | grep -q ."'
	check "the deleted devcontainer-lock.json is left out, as in VS Code" '[ -z "$(lk_find "$FW" AXButton files.file..devcontainer/devcontainer-lock.json)" ]'
	check "m3-ignored opened with .gitignore and out.bin" '{ [ -n "$(lk_find "$FW" AXButton files.file.m3-ignored/out.bin)" ] || lk_press "$FW" files.folder.m3-ignored; } && wait_until 5 "out.bin" "lk_find \"\$FW\" AXButton files.file.m3-ignored/out.bin | grep -q ." && lk_find "$FW" AXButton files.file.m3-ignored/.gitignore | grep -q .'
	check "out.bin is named by its path alone, with no change" 'l=$(lk_label "$FW" AXButton files.file.m3-ignored/out.bin); says label "$l"; [ "$l" = m3-ignored/out.bin ]'
	check "pressing .devcontainer again closed it" '{ [ -z "$(lk_find "$FW" AXButton files.file..devcontainer/devcontainer.json)" ] || lk_press "$FW" files.folder..devcontainer; } && wait_until 5 "devcontainer.json to go" "[ -z \"\$(lk_find \"\$FW\" AXButton files.file..devcontainer/devcontainer.json)\" ]"'
	check "pressing m3-new.ts opened its file window, not a diff" '{ lk_windows | grep -qxF "m3-new.ts — fixture" || lk_press "$FW" files.file.m3-new.ts; } && lk_wait "m3-new.ts — fixture" 10 && lk_close "m3-new.ts — fixture"'
	if check "New File made untitled at the top folder, with its name field open" 'rm -rf "$FIX/untitled" "$FIX/m10-typed.txt"; lk_press "$FW" files.newFile && wait_until 5 "the name field" "lk_find \"\$FW\" AXTextField files.rename | grep -q ." && [ -f "$FIX/untitled" ]'; then
		check "typing a name and Enter renamed it on disk" 'lk_front "$FW"; lk -e "keystroke \"m10-typed.txt\"" -e "key code 36" >/dev/null; wait_until 5 "m10-typed.txt on disk" "[ -f \"\$FIX/m10-typed.txt\" ] && [ ! -e \"\$FIX/untitled\" ]" && wait_has "$FW" m10-typed.txt 5'
	else
		skip "renaming the new file" "New File and its name field"
	fi
	if check "right-clicking a file shows the file menu" 'rm -f "$FIX/m10-renamed.txt"; : >"$FIX/m10-menu.txt"; open_file_menu m10-menu.txt; items=$(menu_titles); says "menu items" "${items:-none}"; [ "$items" = "$MENU_FILE" ]'; then
		if check "its Rename opened the name field and Enter renamed it on disk" '{ [ -n "$(lk_popup)" ] || open_file_menu m10-menu.txt; } && popup_click Rename && wait_until 5 "the name field" "lk_find \"\$FW\" AXTextField files.rename | grep -q ." && lk_front "$FW" && lk -e "keystroke \"m10-renamed.txt\"" -e "key code 36" >/dev/null && wait_until 5 "m10-renamed.txt on disk" "[ -f \"\$FIX/m10-renamed.txt\" ] && [ ! -e \"\$FIX/m10-menu.txt\" ]" && wait_has "$FW" m10-renamed.txt 5'; then
			check "its Move to Trash took it off the disk and the tree, with a Moved toast" 'open_file_menu m10-renamed.txt && popup_click "Move to Trash" && wait_until 5 "m10-renamed.txt to leave the disk" "[ ! -e \"\$FIX/m10-renamed.txt\" ]" && wait_has "$FW" "Moved m10-renamed.txt to the Trash" 3 && wait_until 5 "the row to go" "[ -z \"\$(lk_find \"\$FW\" AXButton files.file.m10-renamed.txt)\" ]"'
		else
			skip "Move to Trash" "the renamed file"
		fi
	else
		skip "Rename and Move to Trash" "the file menu"
	fi
	check "New Folder then Escape kept untitled folder" 'if lk_find "$FW" AXTextField files.rename | grep -q .; then lk_front "$FW"; lk -e "key code 36" >/dev/null; wait_until 5 "the open name field to close" "! lk_find \"\$FW\" AXTextField files.rename | grep -q ." || { says "a name field from before stays open" "$(lk_value "$FW" AXTextField files.rename)"; false; } || return 1; fi; rm -rf "$FIX"/untitled\ folder*; wait_gone "$FW" "untitled folder" 10 || return 1; lk_press "$FW" files.newFolder && wait_until 5 "the name field" "lk_find \"\$FW\" AXTextField files.rename | grep -q ." && lk_front "$FW" && lk -e "key code 53" >/dev/null && { wait_until 5 "the name field to close" "! lk_find \"\$FW\" AXTextField files.rename | grep -q ." || { says "name field still open after Escape" "$(lk_value "$FW" AXTextField files.rename)"; false; }; } && { says "on disk" "$(ls -d "$FIX"/untitled* 2>/dev/null | xargs -I{} basename {} | paste -sd , -)"; says "folder cell" "$(lk_label "$FW" AXButton "files.folder.untitled folder")"; [ -d "$FIX/untitled folder" ]; } && wait_until 5 "the untitled folder cell" "lk_find \"\$FW\" AXButton \"files.folder.untitled folder\" | grep -q ."'
	check "Collapse Folders closed every open folder" '{ [ -n "$(lk_find "$FW" AXButton files.file..devcontainer/devcontainer.json)" ] || lk_press "$FW" files.folder..devcontainer; } && wait_until 5 "devcontainer.json" "lk_find \"\$FW\" AXButton files.file..devcontainer/devcontainer.json | grep -q ." && lk_press "$FW" files.collapse && wait_until 5 "the folders to close" "[ -z \"\$(lk_find \"\$FW\" AXButton files.file..devcontainer/devcontainer.json)\" ]" && [ -z "$(lk_find "$FW" AXButton files.file.m3-ignored/out.bin)" ]'
	check "the new file and folder are deleted" 'rm -rf "$FIX/m10-typed.txt" "$FIX/untitled" "$FIX/untitled folder"; wait_gone "$FW" m10-typed.txt 10 && wait_gone "$FW" "untitled folder" 10'
	check "Command-1 showed the Changes view" 'lk_press "$FW" rail.terminal AXRadioButton && lk_key "$FW" 1 "command down" && wait_until 5 "Changes selected" "[ \"\$(lk_value \"\$FW\" AXRadioButton rail.changes)\" = 1 ]"'
	check "Changes says No changes again" 'back_to_terminal; clean_fixture; lk_front "$FW"; wait_has "$FW" "No changes" 15'
	check "the Changes badge is gone" 'wait_until 5 "the badge to go" "[ -z \"\$(lk_badge \"\$FW\" rail.changes)\" ]"'
	pid=$(app_pid)
	idle_sample "Files view open" 'lk_press "$FW" rail.files AXRadioButton'
	check "no git runs while nothing changes" '[ -z "$(git_children "$pid")" ]'
	;;
esac

case "$ONLY" in m3 | m4 | m5 | m6 | m6-budget | memory | host | menus | log) ;; *)
	echo "== Files drag and keys"
	if check "files-test is made and shows in Files" 'lk_press "$FW" rail.files AXRadioButton && make_files_test && files_row_shows folder.files-test 15'; then
		check "↓ with nothing selected selects the first row" 'files_none && first=$(files_rows | head -1) && says "first row" "$first" && lk -e "key code 125" >/dev/null && files_selected_is "$first"'
		check "↑ with nothing selected selects the last row" 'files_none && last=$(files_rows | tail -1) && says "last row" "$last" && lk -e "key code 126" >/dev/null && files_selected_is "$last"'
		check "Shift-↓ twice from a.txt selects it and the two rows under it" 'files_test_at open && files_down_to files-test/a.txt && want=$(files_rows | grep -A2 -xF files-test/a.txt | paste -sd " " -) && says "a.txt and the two rows under it" "$want" && lk -e "key code 125 using shift down" -e "key code 125 using shift down" >/dev/null && files_selected_is "$want"'
		check "→ on files-test opens it" 'files_test_at closed && lk -e "key code 124" >/dev/null && files_row_shows file.files-test/a.txt'
		check "← on the open files-test closes it" 'files_test_at open && lk -e "key code 123" >/dev/null && files_row_gone file.files-test/a.txt && files_selected_is files-test'
		check "← on files-test/a.txt selects files-test" 'files_test_at open && files_down_to files-test/a.txt && lk -e "key code 123" >/dev/null && files_selected_is files-test'
		check "Option-→ on files-test opens it and every folder inside it" 'files_test_at closed && lk -e "key code 124 using option down" >/dev/null && files_row_shows file.files-test/box/inner.txt && files_row_shows file.files-test/many/f01.txt'
		check "Return opens the name field on files-test, and Escape closes it" 'files_test_at closed && lk -e "key code 36" >/dev/null && wait_until 5 "the name field" "lk_find \"\$FW\" AXTextField files.rename | grep -q ." && lk -e "key code 53" >/dev/null && wait_until 5 "the name field to close" "! lk_find \"\$FW\" AXTextField files.rename | grep -q ." && [ -d "$FIX/files-test" ]'
		check "Command-↓ on files-test/a.txt opens its file window" 'if lk_windows | grep -qxF "a.txt — fixture"; then lk_close "a.txt — fixture"; wait_until 5 "the a.txt window from before to close" "! lk_windows | grep -qxF \"a.txt — fixture\"" || return 1; fi; files_test_at open && files_down_to files-test/a.txt && lk -e "key code 125 using command down" >/dev/null && lk_wait "a.txt — fixture" 10 && lk_close "a.txt — fixture" && wait_until 5 "the a.txt window to close" "! lk_windows | grep -qxF \"a.txt — fixture\""'
		check "Command-↑ on files-test/a.txt selects files-test" 'files_test_at open && files_down_to files-test/a.txt && lk -e "key code 126 using command down" >/dev/null && files_selected_is files-test'
		check "typing re selects files-test/README.md" 'files_test_at open && lk -e "keystroke \"re\"" >/dev/null && files_selected_is files-test/README.md'
		check "Command-A selects every row" 'files_test_at open && lk -e "keystroke \"a\" using command down" >/dev/null && files_all_selected'
		if check "Space on files-test/a.txt opens Quick Look titled a.txt" 'quick_look_closed && files_test_at open && files_down_to files-test/a.txt && lk -e "key code 49" >/dev/null && lk_wait a.txt 5'; then
			if check "↓ in Quick Look shows b.txt and selects files-test/b.txt" 'lk -e "key code 125" >/dev/null && wait_until 5 "the Quick Look title b.txt" "lk_windows | grep -qxF b.txt && ! lk_windows | grep -qxF a.txt" && files_selected_is files-test/b.txt'; then
				check "Space again closes Quick Look" 'lk -e "key code 49" >/dev/null && wait_until 5 "Quick Look to close" "! lk_windows | grep -qxF b.txt"'
			else
				skip "Space closing Quick Look" "↓ moving Quick Look to b.txt"
			fi
		else
			skip "↓ in Quick Look, and Space closing it" "Space opening Quick Look on a.txt"
		fi
		if check "renaming files-test/a.txt to a2.txt makes Edit show Undo Rename" '{ [ ! -e "$FIX/files-test/a2.txt" ] || mv "$FIX/files-test/a2.txt" "$FIX/files-test/a.txt"; } && files_test_at open && files_down_to files-test/a.txt && files_rename_to a2.txt && wait_until 5 "a2.txt on disk" "[ -f \"\$FIX/files-test/a2.txt\" ] && [ ! -e \"\$FIX/files-test/a.txt\" ]" && undo_item_is "Undo Rename"'; then
			check "⌘Z brings back a.txt, ⌘⇧Z makes a2.txt again, and ⌘Z brings back a.txt" 'lk_front "$FW" && lk -e "keystroke \"z\" using command down" >/dev/null && wait_until 5 "a.txt back on disk" "[ -f \"\$FIX/files-test/a.txt\" ] && [ ! -e \"\$FIX/files-test/a2.txt\" ]" && lk -e "keystroke \"z\" using {command down, shift down}" >/dev/null && wait_until 5 "a2.txt on disk again" "[ -f \"\$FIX/files-test/a2.txt\" ] && [ ! -e \"\$FIX/files-test/a.txt\" ]" && lk -e "keystroke \"z\" using command down" >/dev/null && wait_until 5 "a.txt back on disk again" "[ -f \"\$FIX/files-test/a.txt\" ] && [ ! -e \"\$FIX/files-test/a2.txt\" ]"'
		else
			skip "⌘Z and ⌘⇧Z on the rename" "renaming a.txt to a2.txt with Undo Rename in Edit"
		fi
		if check "⌘⌫ on files-test/b.txt makes Edit show Undo Move of “b.txt”" '{ [ -f "$FIX/files-test/b.txt" ] || echo b.txt >"$FIX/files-test/b.txt"; } && files_test_at open && files_down_to files-test/b.txt && lk -e "key code 51 using command down" >/dev/null && wait_until 5 "b.txt to leave the disk" "[ ! -e \"\$FIX/files-test/b.txt\" ]" && undo_item_is "Undo Move of “b.txt”"'; then
			check "⌘Z puts b.txt back" 'lk_front "$FW" && lk -e "keystroke \"z\" using command down" >/dev/null && wait_until 5 "b.txt back on disk" "[ -f \"\$FIX/files-test/b.txt\" ]" && files_row_shows file.files-test/b.txt'
		else
			skip "⌘Z putting b.txt back" "b.txt moved to the Trash with Undo Move of “b.txt” in Edit"
		fi
		if check "New File then Escape makes Edit show Undo New File" 'rm -rf "$FIX/files-test/untitled"; files_test_at open && lk_press "$FW" files.newFile && wait_until 5 "the name field" "lk_find \"\$FW\" AXTextField files.rename | grep -q ." && lk_front "$FW" && lk -e "key code 53" >/dev/null && wait_until 5 "the name field to close" "! lk_find \"\$FW\" AXTextField files.rename | grep -q ." && [ -f "$FIX/files-test/untitled" ] && undo_item_is "Undo New File"'; then
			check "⌘Z removes untitled" 'lk_front "$FW" && lk -e "keystroke \"z\" using command down" >/dev/null && wait_until 5 "untitled to leave the disk" "[ ! -e \"\$FIX/files-test/untitled\" ]" && files_row_gone file.files-test/untitled'
		else
			skip "⌘Z removing untitled" "New File then Escape with Undo New File in Edit"
		fi
		if check "renaming files-test/a.txt to a3.txt, then deleting a3.txt outside Lookout" 'rm -f "$FIX/files-test/a3.txt"; { [ -f "$FIX/files-test/a.txt" ] || echo a.txt >"$FIX/files-test/a.txt"; } && files_test_at open && files_down_to files-test/a.txt && files_rename_to a3.txt && wait_until 5 "a3.txt on disk" "[ -f \"\$FIX/files-test/a3.txt\" ]" && rm "$FIX/files-test/a3.txt"'; then
			check "⌘Z shows Couldn't undo Rename, and Edit no longer shows Undo Rename" 'lk_front "$FW" && lk -e "keystroke \"z\" using command down" >/dev/null && wait_has "$FW" "$UNDO_FAILED" 5 && ! undo_item_is "Undo Rename"'
		else
			skip "the failed undo toast and menu" "a.txt renamed to a3.txt and a3.txt deleted"
		fi
		if check "typing xy in the name field on files-test/a.txt" '{ [ -f "$FIX/files-test/a.txt" ] || echo a.txt >"$FIX/files-test/a.txt"; } && files_test_at open && files_down_to files-test/a.txt && lk -e "key code 36" >/dev/null && wait_until 5 "the name field" "lk_find \"\$FW\" AXTextField files.rename | grep -q ." && lk_front "$FW" && lk -e "keystroke \"xy\"" >/dev/null && wait_until 5 "xy in the name field" "[ \"\$(lk_value \"\$FW\" AXTextField files.rename)\" = xy ]"'; then
			check "⌘Z in the name field leaves it open with x" 'lk_front "$FW" && lk -e "keystroke \"z\" using command down" >/dev/null && wait_until 5 "x in the name field" "[ \"\$(lk_value \"\$FW\" AXTextField files.rename)\" = x ]" || { says "name field" "$(lk_value "$FW" AXTextField files.rename)"; false; }'
		else
			skip "⌘Z in the name field" "xy typed in the name field"
		fi
		check "Escape closes the name field and a.txt keeps its name" 'if lk_find "$FW" AXTextField files.rename | grep -q .; then lk_front "$FW" && lk -e "key code 53" >/dev/null && wait_until 5 "the name field to close" "! lk_find \"\$FW\" AXTextField files.rename | grep -q ." || return 1; fi; [ -f "$FIX/files-test/a.txt" ]'
		if check "⌘C on files-test/a.txt puts its file on the pasteboard" 'printf "" | pbcopy && { [ -f "$FIX/files-test/a.txt" ] || echo a.txt >"$FIX/files-test/a.txt"; } && files_test_at open && files_down_to files-test/a.txt && lk -e "keystroke \"c\" using command down" >/dev/null && pasteboard_is "$FIX/files-test/a.txt"'; then
			if check "a Finder window opens at build/files-finder, right of the fixture window" 'finder_close && rm -rf "$FINDER_DIR" && mkdir -p "$FINDER_DIR" && echo from-finder.txt >"$FINDER_DIR/from-finder.txt" && finder_open "$FINDER_DIR"'; then
				check "⌘V in Finder makes files-finder/a.txt" 'finder_key v && wait_until 5 "files-finder/a.txt on disk" "[ -f \"\$FINDER_DIR/a.txt\" ]"'
				if check "⌘C on from-finder.txt in Finder, then ⌘V in Lookout on box, makes box/from-finder.txt and the Finder file stays" 'rm -f "$FIX/files-test/box/from-finder.txt"; finder_select from-finder.txt && finder_key c && pasteboard_is "$FINDER_DIR/from-finder.txt" && files_test_at open && files_down_to files-test/box && lk -e "keystroke \"v\" using command down" >/dev/null && wait_until 5 "box/from-finder.txt on disk" "[ -f \"\$FIX/files-test/box/from-finder.txt\" ]" && [ -f "$FINDER_DIR/from-finder.txt" ]'; then
					check "⌥⌘V in Lookout on files-test moves from-finder.txt out of files-finder" 'rm -f "$FIX/files-test/from-finder.txt"; files_test_at open && lk -e "keystroke \"v\" using {command down, option down}" >/dev/null && wait_until 5 "from-finder.txt to move into files-test" "[ -f \"\$FIX/files-test/from-finder.txt\" ] && [ ! -e \"\$FINDER_DIR/from-finder.txt\" ]"'
				else
					skip "⌥⌘V moving a Finder file" "from-finder.txt copied in Finder and pasted on box"
				fi
				if check "dragging the unselected files-test/README.md to the Finder window puts it in files-finder" 'rm -f "$FINDER_DIR/README.md"; { [ -f "$FIX/files-test/README.md" ] || echo README.md >"$FIX/files-test/README.md"; } && files_test_at open && files_row_shows file.files-test/README.md && from=$(lk_find "$FW" AXButton files.file.files-test/README.md | head -1) && says "README.md row at" "${from:-none}" && [ -n "$from" ] && to=$(finder_drop_point) && lk_front "$FW" && drag_to $from $to - 1 && wait_until 5 "files-finder/README.md on disk" "[ -f \"\$FINDER_DIR/README.md\" ]" && says "files-test/README.md still in files-test" "$([ -f "$FIX/files-test/README.md" ] && echo yes || echo no)"'; then
					# Finder moves on the same volume, and a moved row is gone, so its selection can't be read.
					if [ -f "$FIX/files-test/README.md" ]; then
						check "the dragged files-test/README.md is selected" 'files_selected_is files-test/README.md'
					else
						skip "the dragged files-test/README.md being selected" "files-test/README.md to stay in files-test"
					fi
				else
					skip "the dragged files-test/README.md being selected" "README.md dragged into files-finder"
				fi
				check "dragging the folder files-test/drag-out with its selected x.txt to the Finder window carries only the folder" 'rm -rf "$FIX/files-test/drag-out" "$FINDER_DIR/drag-out" "$FINDER_DIR/x.txt"; mkdir "$FIX/files-test/drag-out" && echo x.txt >"$FIX/files-test/drag-out/x.txt" && files_test_at open && files_row_shows folder.files-test/drag-out && files_click folder.files-test/drag-out && files_row_shows file.files-test/drag-out/x.txt && files_selected_is files-test/drag-out && lk -e "key code 125 using shift down" >/dev/null && files_selected_is "files-test/drag-out files-test/drag-out/x.txt" && from=$(files_row_at folder.files-test/drag-out) && to=$(finder_drop_point) && lk_front "$FW" && drag_to $from $to - 1 && wait_until 5 "files-finder/drag-out/x.txt on disk" "[ -f \"\$FINDER_DIR/drag-out/x.txt\" ]" && says "drag pasteboard" "$(pasteboard_files drag | paste -sd "|" -)" && [ "$(pasteboard_files drag)" = "$FIX/files-test/drag-out" ] && [ ! -e "$FINDER_DIR/x.txt" ]; ok=$?; rm -rf "$FIX/files-test/drag-out" "$FINDER_DIR/drag-out" "$FINDER_DIR/x.txt"; files_row_gone folder.files-test/drag-out 10 || ok=1; [ $ok = 0 ]'
			else
				skip "⌘V in Finder, Finder files copied and moved into Lookout, and README.md dragged to Finder" "a Finder window at build/files-finder"
			fi
		else
			skip "the Finder copy and paste checks, and README.md dragged to Finder" "a.txt's file on the pasteboard after ⌘C"
		fi
		check "the Finder window at files-finder closes and the folder is removed" 'finder_close && rm -rf "$FINDER_DIR"'
		if check "dragging files-test/a.txt and b.txt onto the Dock's Trash moves both to the Trash and shows Moved 2 items to the Trash" '{ [ -f "$FIX/files-test/a.txt" ] || echo a.txt >"$FIX/files-test/a.txt"; } && { [ -f "$FIX/files-test/b.txt" ] || echo b.txt >"$FIX/files-test/b.txt"; } && files_test_at open && files_down_to files-test/a.txt && lk -e "key code 125 using shift down" >/dev/null && files_selected_is "files-test/a.txt files-test/b.txt" && from=$(lk_find "$FW" AXButton files.file.files-test/a.txt | head -1) && dock_on_main && trash=$(dock_rect Trash) && says "a.txt row; Trash in the Dock" "${from:-none}; ${trash:-none}" && [ -n "$from" ] && [ -n "$trash" ] && to=$(mid "$trash") && lk_front "$FW" && drag_to $from $to - 1 && wait_until 5 "a.txt and b.txt to leave the disk" "[ ! -e \"\$FIX/files-test/a.txt\" ] && [ ! -e \"\$FIX/files-test/b.txt\" ]" && wait_has "$FW" "Moved 2 items to the Trash" 5'; then
			check "⌘Z puts a.txt and b.txt back" 'lk_front "$FW" && lk -e "keystroke \"z\" using command down" >/dev/null && wait_until 5 "a.txt and b.txt back on disk" "[ -f \"\$FIX/files-test/a.txt\" ] && [ -f \"\$FIX/files-test/b.txt\" ]"'
		else
			skip "⌘Z putting a.txt and b.txt back" "a.txt and b.txt dragged onto the Dock's Trash"
		fi
		# Accessibility lists an alternate item even while ⌥ is up, so its key and modifiers are read instead.
		check "the Edit menu has Move Item Here ⌥⌘V right after Paste ⌘V" 'lk_front "$FW" && edit=$(lk_menu_items Edit) && pair=$(printf "%s\n" "$edit" | grep -A1 "^Paste|" | paste -sd ";" -) && { [ "$pair" = "Paste|v|0;Move Item Here|v|2" ] || { says "Paste and the item after it" "$pair"; says "Edit menu" "$(printf "%s" "$edit" | paste -sd ";" -)"; false; }; }'
		if check "⌘D on files-test/a.txt makes a copy.txt and Edit shows Undo Duplicate of “a.txt”" 'rm -f "$FIX/files-test/a copy.txt"; { [ -f "$FIX/files-test/a.txt" ] || echo a.txt >"$FIX/files-test/a.txt"; } && files_test_at open && files_down_to files-test/a.txt && lk -e "keystroke \"d\" using command down" >/dev/null && wait_until 5 "a copy.txt on disk" "[ -f \"\$FIX/files-test/a copy.txt\" ]" && undo_item_is "Undo Duplicate of “a.txt”"'; then
			check "⌘Z removes a copy.txt" 'lk_front "$FW" && lk -e "keystroke \"z\" using command down" >/dev/null && wait_until 5 "a copy.txt to leave the disk" "[ ! -e \"\$FIX/files-test/a copy.txt\" ]"'
		else
			skip "⌘Z removing a copy.txt" "⌘D making a copy.txt with Undo Duplicate of “a.txt” in Edit"
		fi
		if check "⌘V of a.txt on box, which has an a.txt, shows the name-clash sheet with Keep Both, Stop and Replace" 'clash_sheet_closed && { [ -f "$FIX/files-test/a.txt" ] || echo a.txt >"$FIX/files-test/a.txt"; } && echo box-a >"$FIX/files-test/box/a.txt" && rm -f "$FIX/files-test/box/a 2.txt" && files_test_at open && files_down_to files-test/a.txt && lk -e "keystroke \"c\" using command down" >/dev/null && pasteboard_is "$FIX/files-test/a.txt" && files_test_at open && files_down_to files-test/box && lk -e "keystroke \"v\" using command down" >/dev/null && clash_sheet_shows "$CLASH_COPY"'; then
			if check "Keep Both makes box/a 2.txt and leaves box/a.txt as it was" 'clash_press "Keep Both" && wait_until 5 "box/a 2.txt on disk" "[ -f \"\$FIX/files-test/box/a 2.txt\" ]" && [ "$(cat "$FIX/files-test/box/a.txt")" = box-a ]'; then
				if check "⌘V again with Replace leaves one box/a.txt, with a.txt in it" 'files_test_at open && files_down_to files-test/box && lk -e "keystroke \"v\" using command down" >/dev/null && clash_sheet_shows "$CLASH_COPY" && clash_press Replace && wait_until 5 "box/a.txt with a.txt in it" "[ \"\$(cat \"\$FIX/files-test/box/a.txt\")\" = a.txt ]" && [ ! -e "$FIX/files-test/box/a 3.txt" ]'; then
					check "⌘Z brings back box/a.txt with box-a in it" 'lk_front "$FW" && lk -e "keystroke \"z\" using command down" >/dev/null && wait_until 5 "box/a.txt with box-a in it" "[ \"\$(cat \"\$FIX/files-test/box/a.txt\" 2>/dev/null)\" = box-a ]"'
				else
					skip "⌘Z after Replace" "Replace putting a.txt's content in box/a.txt"
				fi
			else
				skip "Replace, and ⌘Z after it" "Keep Both making box/a 2.txt"
			fi
		else
			skip "Keep Both, Replace, and ⌘Z after Replace" "the name-clash sheet on ⌘V of a.txt on box"
		fi
		if check "⌘V of a.txt and b.txt on box, which has both, shows the sheet with Apply to all" 'clash_sheet_closed && { [ -f "$FIX/files-test/b.txt" ] || echo b.txt >"$FIX/files-test/b.txt"; } && echo box-a >"$FIX/files-test/box/a.txt" && echo box-b >"$FIX/files-test/box/b.txt" && files_test_at open && files_down_to files-test/a.txt && lk -e "key code 125 using shift down" >/dev/null && files_selected_is "files-test/a.txt files-test/b.txt" && lk -e "keystroke \"c\" using command down" >/dev/null && pasteboard_is "$FIX/files-test/a.txt|$FIX/files-test/b.txt" && files_test_at open && files_down_to files-test/box && lk -e "keystroke \"v\" using command down" >/dev/null && clash_sheet_shows "$CLASH_COPY" && clash_has_apply_all'; then
			check "checking Apply to all and pressing Stop leaves box as it was" 'before=$(box_state) && clash_apply_all && clash_press Stop && says "box before; after" "$before; $(box_state)" && [ "$(box_state)" = "$before" ]'
		else
			skip "Apply to all with Stop" "the sheet with Apply to all on ⌘V of a.txt and b.txt on box"
		fi
		check "⌘C on files-test, then ⌘V on files-test/box, shows $COPY_FAILED" 'clash_sheet_closed && files_test_at open && lk -e "keystroke \"c\" using command down" >/dev/null && pasteboard_is "$FIX/files-test" && files_down_to files-test/box && lk -e "keystroke \"v\" using command down" >/dev/null && wait_has "$FW" "$COPY_FAILED" 5 && [ ! -e "$FIX/files-test/box/files-test" ]'
		if check "dragging files-test/a.txt onto box moves it into box, selects box/a.txt and opens box" 'drop_reset && files_test_at open && from=$(files_row_at file.files-test/a.txt) && to=$(files_row_at folder.files-test/box) && lk_front "$FW" && drag_to $from $to - 1 && wait_until 5 "a.txt to move into box" "[ -f \"\$FIX/files-test/box/a.txt\" ] && [ ! -e \"\$FIX/files-test/a.txt\" ]" && files_selected_is files-test/box/a.txt && files_row_shows file.files-test/box/inner.txt'; then
			check "⌘Z after the drop puts a.txt back" 'undo_item_is "Undo Move of “a.txt”" && lk -e "keystroke \"z\" using command down" >/dev/null && wait_until 5 "a.txt back in files-test" "[ -f \"\$FIX/files-test/a.txt\" ] && [ ! -e \"\$FIX/files-test/box/a.txt\" ]"'
		else
			skip "⌘Z after a drop" "a.txt dragged onto box and moved into it"
		fi
		check "the same drag with ⌥ copies a.txt into box" 'drop_reset && files_test_at open && from=$(files_row_at file.files-test/a.txt) && to=$(files_row_at folder.files-test/box) && lk_front "$FW" && drag_to $from $to option 1 && wait_until 5 "box/a.txt on disk" "[ -f \"\$FIX/files-test/box/a.txt\" ]" && [ -f "$FIX/files-test/a.txt" ]'
		check "dragging files-test/box/a.txt onto the files-test/b.txt row moves it into files-test" 'drop_reset && echo box-a >"$FIX/files-test/box/a.txt" && rm "$FIX/files-test/a.txt" && files_test_at open && files_click folder.files-test/box && files_row_shows file.files-test/box/a.txt && from=$(files_row_at file.files-test/box/a.txt) && to=$(files_row_at file.files-test/b.txt) && lk_front "$FW" && drag_to $from $to - 1 && wait_until 5 "box/a.txt to move into files-test" "[ \"\$(cat \"\$FIX/files-test/a.txt\" 2>/dev/null)\" = box-a ] && [ ! -e \"\$FIX/files-test/box/a.txt\" ]"'
		check "dragging files-test/a.txt onto the empty part under the rows moves it to the top folder" 'drop_reset && files_test_at open && from=$(files_row_at file.files-test/a.txt) && to=$(files_empty_point) && lk_front "$FW" && drag_to $from $to - 1 && wait_until 5 "a.txt to move to the top folder" "[ -f \"\$FIX/a.txt\" ] && [ ! -e \"\$FIX/files-test/a.txt\" ]" && rm "$FIX/a.txt"'
		check "dragging box onto the box/inner.txt row changes nothing on disk" 'drop_reset && files_test_at open && files_click folder.files-test/box && files_row_shows file.files-test/box/inner.txt && before=$(cd "$FIX/files-test" && find . | sort | paste -sd " " -) && from=$(files_row_at folder.files-test/box) && to=$(files_row_at file.files-test/box/inner.txt) && lk_front "$FW" && drag_to $from $to - 1 && files_row_shows file.files-test/box/inner.txt && ! clash_sheet_open && after=$(cd "$FIX/files-test" && find . | sort | paste -sd " " -) && says "files-test before; after" "$before; $after" && [ "$after" = "$before" ]'
		if check "a clash on dropping a.txt onto box, which has an a.txt, shows the name-clash sheet" 'drop_reset && echo box-a >"$FIX/files-test/box/a.txt" && files_test_at open && from=$(files_row_at file.files-test/a.txt) && to=$(files_row_at folder.files-test/box) && lk_front "$FW" && drag_to $from $to - 1 && clash_sheet_shows "$CLASH_MOVE"'; then
			check "Stop leaves a.txt and box/a.txt as they were" 'clash_press Stop && [ "$(cat "$FIX/files-test/a.txt")" = a.txt ] && [ "$(cat "$FIX/files-test/box/a.txt")" = box-a ]'
		else
			skip "Stop on the drop clash" "the name-clash sheet on dropping a.txt onto box"
		fi
		# Rows that come in during a drag wait for it to end, so the drop still lands on box.
		# The 8 s hold springs box open first (when spring-loading is on), so the git change comes after the spring and must wait.
		check "a new files-test/a-new/c.txt during a held drag onto box changes the Changes badge while the drag is held, the a-new row waits, a.txt still drops into box, and the a-new row shows after" 'held=1 dpid=; drop_reset && files_test_at open && from=$(files_row_at file.files-test/a.txt) && to=$(files_row_at folder.files-test/box) && badge=$(changes_badge) && says "Changes badge before" "${badge:-none}" && lk_front "$FW" && { drag_to $from $to - 8 & dpid=$!; } && wait_until 5 "the drag to hold over box" "pointer_held_at $to" && { spring_off || files_row_shows file.files-test/box/inner.txt 3; } && mkdir "$FIX/files-test/a-new" && echo c.txt >"$FIX/files-test/a-new/c.txt" && wait_until 6 "the Changes badge to change" "[ \"\$(changes_badge)\" != \"\$badge\" ]" && says "Changes badge during the drag" "$(changes_badge)" && [ -z "$(lk_find "$FW" AXButton files.folder.files-test/a-new)" ] && pointer_held_at $to && held=0; says "drag still held after the badge changed" "$([ $held = 0 ] && echo yes || echo no)"; [ -z "$dpid" ] || wait_until 12 "the drag to finish" "! kill -0 $dpid 2>/dev/null" || { kill $dpid 2>/dev/null; release_mouse; }; [ $held = 0 ] && wait_until 5 "a.txt to move into box" "[ -f \"\$FIX/files-test/box/a.txt\" ] && [ ! -e \"\$FIX/files-test/a.txt\" ]" && files_row_shows folder.files-test/a-new; ok=$?; rm -rf "$FIX/files-test/a-new"; [ $ok = 0 ]'
		spring_at=$(spring_delay)
		spring_hold=$(awk -v d="$spring_at" 'BEGIN { print d + 0.5 }')
		spring_wait=$(awk -v d="$spring_at" 'BEGIN { w = int(d + 0.5); if (w < d + 0.5) w++; print w }')
		if spring_off; then
			skip "the spring-loading checks" "spring-loading is off in System Settings"
		else
			if check "holding a drag of a.txt over the closed box for the delay plus 0.5 s shows box/inner.txt" 'spring_pid=; drop_reset && files_test_at open && from=$(files_row_at file.files-test/a.txt) && box=$(files_row_at folder.files-test/box) && top=$(files_row_at folder.files-test) && says "spring-loading delay" "$spring_at s" && lk_front "$FW" && { drag_via $from $box $((spring_wait + 4)) - $top & spring_pid=$!; } && wait_until 5 "the drag to hold over box" "pointer_held_at $box" && files_row_shows file.files-test/box/inner.txt "$spring_wait" && pointer_held_at $box; ok=$?; [ $ok = 0 ] || { [ -z "$spring_pid" ] || kill "$spring_pid" 2>/dev/null; release_mouse; }; [ $ok = 0 ]'; then
				check "releasing the drag on files-test closes box again" 'if wait_until 12 "the drag to finish" "! kill -0 $spring_pid 2>/dev/null"; then files_row_gone file.files-test/box/inner.txt && [ -f "$FIX/files-test/a.txt" ]; else kill "$spring_pid" 2>/dev/null; release_mouse; false; fi'
				check "dropping a.txt into the sprung box leaves box open" 'drop_reset && files_test_at open && from=$(files_row_at file.files-test/a.txt) && to=$(files_row_at folder.files-test/box) && lk_front "$FW" && drag_to $from $to - "$spring_hold" && wait_until 5 "a.txt to move into box" "[ -f \"\$FIX/files-test/box/a.txt\" ] && [ ! -e \"\$FIX/files-test/a.txt\" ]" && files_row_shows file.files-test/box/inner.txt'
				# Every finished drop opens its folder, so only box closing shows the keep or close choice.
				if check "one drag springs box, then many, and drops a.txt into many" 'steer_pid=; steer="$HERE/build/steer-point"; rm -f "$FIX/files-test/many/a.txt" && drop_reset && files_test_at open && from=$(files_row_at file.files-test/a.txt) && box=$(files_row_at folder.files-test/box) && echo "$box" >"$steer" && lk_front "$FW" && { drag_steer $from "$steer" 20 & steer_pid=$!; } && wait_until 5 "the drag to hold over box" "pointer_held_at $box" && files_row_shows file.files-test/box/inner.txt "$spring_wait" && many=$(files_row_at folder.files-test/many) && echo "$many" >"$steer" && wait_until 3 "the drag to hold over many" "pointer_held_at $many" && files_row_shows file.files-test/many/f01.txt "$spring_wait" && files_row_shows file.files-test/box/inner.txt 1 && echo drop >"$steer" && wait_until 5 "the drag to finish" "! kill -0 $steer_pid 2>/dev/null" && wait_until 5 "a.txt to move into many" "[ -f \"\$FIX/files-test/many/a.txt\" ] && [ ! -e \"\$FIX/files-test/a.txt\" ]"; ok=$?; [ $ok = 0 ] || { [ -z "$steer_pid" ] || kill "$steer_pid" 2>/dev/null; release_mouse; }; rm -f "$steer"; [ $ok = 0 ]'; then
					check "after the drop into many, many stays open and box is closed again" 'files_row_shows file.files-test/many/f01.txt && files_row_gone file.files-test/box/inner.txt'
				else
					skip "many staying open and box closing after the drop into many" "one drag springing box, then many, and dropping a.txt into many"
				fi
				check "files-test is put back after the drop into many" 'rm -f "$FIX/files-test/many/a.txt" && drop_reset && lk_press "$FW" files.collapse && files_row_gone file.files-test/a.txt'
			else
				skip "box closing after the drag, the drop into a sprung box, and the drop into many after box and many spring" "box opening under a held drag"
			fi
			# Dropped on the row under box: box/inner.txt if Space opened box, many if not.
			if awk -v d="$spring_at" 'BEGIN { exit !(d >= 0.4) }'; then
				check "pressing Space while over box opens it at once" 'drop_reset && rm -f "$FIX/files-test/many/a.txt" && files_test_at open && says "row under box" "$(files_rows | grep -A1 -xF files-test/box | tail -1)" && [ "$(files_rows | grep -A1 -xF files-test/box | tail -1)" = files-test/many ] && from=$(files_row_at file.files-test/a.txt) && box=$(files_row_at folder.files-test/box) && under=$(files_row_at folder.files-test/many) && lk_front "$FW" && drag_via $from $box 0.1 space $under && wait_until 5 "a.txt to leave files-test" "[ ! -e \"\$FIX/files-test/a.txt\" ]" && says "a.txt in box; in many" "$([ -f "$FIX/files-test/box/a.txt" ] && echo yes || echo no); $([ -f "$FIX/files-test/many/a.txt" ] && echo yes || echo no)" && [ -f "$FIX/files-test/box/a.txt" ]; ok=$?; rm -f "$FIX/files-test/many/a.txt"; [ $ok = 0 ]'
			else
				skip "Space opening box at once" "a spring-loading delay of at least 0.4 s, to tell Space from the delay"
			fi
		fi
		# The drop at the edge moves box into many, so box is put back after.
		check "holding a drag of box at the list's bottom edge for 2 s, with many open, shows many/f60.txt" 'drop_reset && rm -rf "$FIX/files-test/many/box" && files_test_at open && files_click folder.files-test/many && files_row_shows file.files-test/many/f01.txt && { [ -z "$(lk_find "$FW" AXButton files.file.files-test/many/f60.txt)" ] || { says "many/f60.txt" "on screen before the drag"; false; }; } && from=$(files_row_at folder.files-test/box) && edge=$(files_bottom_edge) && lk_front "$FW" && drag_to $from $edge - 2 && files_row_shows file.files-test/many/f60.txt 2; ok=$?; rm -rf "$FIX/files-test/many/box"; drop_reset; [ $ok = 0 ]'
		if check "a Finder window at files-finder shows from-finder.txt" 'finder_close && rm -rf "$FINDER_DIR" && mkdir -p "$FINDER_DIR" && echo from-finder.txt >"$FINDER_DIR/from-finder.txt" && finder_open "$FINDER_DIR" && wait_until 5 "from-finder.txt in the Finder window" "finder_item_at from-finder.txt | grep -q ."'; then
			check "dragging from-finder.txt from Finder onto box moves it out of files-finder" 'drop_reset && { [ -f "$FINDER_DIR/from-finder.txt" ] || echo from-finder.txt >"$FINDER_DIR/from-finder.txt"; } && files_test_at open && to=$(files_row_at folder.files-test/box) && finder_front && from=$(finder_item_at from-finder.txt) && says "from-finder.txt in Finder at" "${from:-none}" && [ -n "$from" ] && outside "$(win_rect "$FW")" $from && outside "$(finder_rect)" $to && drag_to $from $to - 1 && wait_until 5 "from-finder.txt to move into box" "[ -f \"\$FIX/files-test/box/from-finder.txt\" ] && [ ! -e \"\$FINDER_DIR/from-finder.txt\" ]"'
			check "the same Finder drag with ⌥ copies from-finder.txt into box, and it stays in files-finder" 'drop_reset && { [ -f "$FINDER_DIR/from-finder.txt" ] || echo from-finder.txt >"$FINDER_DIR/from-finder.txt"; } && files_test_at open && to=$(files_row_at folder.files-test/box) && finder_front && from=$(finder_item_at from-finder.txt) && says "from-finder.txt in Finder at" "${from:-none}" && [ -n "$from" ] && outside "$(win_rect "$FW")" $from && outside "$(finder_rect)" $to && drag_to $from $to option 1 && wait_until 5 "box/from-finder.txt on disk" "[ -f \"\$FIX/files-test/box/from-finder.txt\" ]" && [ -f "$FINDER_DIR/from-finder.txt" ]'
		else
			skip "the Finder drags onto box" "a Finder window at files-finder showing from-finder.txt"
		fi
		check "the Finder window at files-finder closes, the folder is removed, and files-test is as it was" 'finder_close && rm -rf "$FINDER_DIR" && drop_reset'
		check "dragging from the empty part up to the files-test/a.txt row selects every row from a.txt down" 'files_test_at open && want=$(files_rows | grep -xF -A999 files-test/a.txt | paste -sd " " -) && says "rows from a.txt down" "$want" && [ -n "$want" ] && from=$(files_empty_point) && to=$(files_row_at file.files-test/a.txt) && lk_front "$FW" && drag_to $from $to - 0 && files_selected_is "$want"'
		check "the same box with ⌘ held, after files-test and a.txt are selected, keeps files-test, drops a.txt and adds the rows below it" 'files_test_at open && lk -e "key code 125 using shift down" >/dev/null && files_selected_is "files-test files-test/a.txt" && want="files-test $(files_rows | grep -xF -A999 files-test/a.txt | tail -n +2 | paste -sd " " -)" && says "files-test and the rows below a.txt" "$want" && [ "$want" != "files-test " ] && from=$(files_empty_point) && to=$(files_row_at file.files-test/a.txt) && lk_front "$FW" && drag_to $from $to command 0 && files_selected_is "$want"'
		check "a plain click on the empty part clears the selection" 'files_test_at open && at=$(files_empty_point) && lk_front "$FW" && click_at $at && files_selected_is ""'
		if check "files-test/big is made with 500 folders of 10 files" 'make_files_big && files_test_at open && files_row_shows folder.files-test/big 15' 60; then
			# Shift-↓ puts the cursor on box, the row after big's last file, so the list scrolls that file into view.
			if check "Option-→ on big and box shows big/d499/f9.txt within 5 s" 'files_test_at open && files_down_to files-test/big && lk -e "key code 125 using shift down" >/dev/null && files_selected_is "files-test/big files-test/box" && t0=$(date +%s) && lk -e "key code 124 using option down" >/dev/null && files_row_shows file.files-test/big/d499/f9.txt 5 && says "it showed in" "$(($(date +%s) - t0)) s"'; then
				check "Lookout stays under 70 MB with big open" 'mb=$(mem_mb "$(app_pid)"); says footprint "$mb MB"; [ "$mb" -gt 0 ] && [ "$mb" -lt 70 ]'
				check "← closes big" 'lk_front "$FW" && lk -e "key code 123" >/dev/null && files_row_shows folder.files-test/big && files_row_gone folder.files-test/big/d000'
			else
				skip "memory with big open, and ← closing big" "Option-→ showing big/d499/f9.txt"
			fi
		else
			skip "Option-→ on big, memory with big open, and ← closing big" "files-test/big made"
		fi
	else
		skip "the Files keys" "files-test made and shown in Files"
	fi
	check "⌘⇧. shows .git and ⌘⇧. again hides it" 'lk_press "$FW" rail.files AXRadioButton && files_hidden_off && files_toggle_hidden && files_row_shows file..git && files_toggle_hidden && files_row_gone file..git'
	if check "with hidden items on, a fixture-b window opened after shows CVS" 'rm -rf "$FIXB/CVS" && mkdir "$FIXB/CVS" && lk_press "$FW" rail.files AXRadioButton && files_hidden_off && files_toggle_hidden && files_row_shows file..git && { lk_windows | grep -qxF "$BW" || lk_open_project "$FIXB"; } && lk_wait "$BW" 10 && lk_press "$BW" rail.files AXRadioButton && wait_until 15 "files.folder.CVS in fixture-b" "[ -n \"\$(lk_find \"\$BW\" AXButton files.folder.CVS)\" ]"'; then
		check "⌘⇧. off hides .git in the fixture window and CVS in fixture-b" 'files_none && files_toggle_hidden && files_row_gone file..git && wait_until 5 "files.folder.CVS to leave fixture-b" "[ -z \"\$(lk_find \"\$BW\" AXButton files.folder.CVS)\" ]"'
	else
		skip "⌘⇧. off hiding .git and CVS" "CVS shown in fixture-b"
	fi
	check "hidden items are off, and the CVS folder and fixture-b window are gone" 'files_hidden_off && rm -rf "$FIXB/CVS" && { ! lk_windows | grep -qxF "$BW" || lk_close "$BW"; } && wait_until 5 "the fixture-b window to close" "! lk_windows | grep -qxF \"\$BW\""'
	check "files-test is deleted and leaves Files" 'rm -rf "$FIX/files-test" && files_row_gone folder.files-test 15'
	;;
esac

case "$ONLY" in m3 | m4 | m5 | m6 | m6-budget | memory | host | files | log) ;; *)
	echo "== Right-click menus"
	if check "menus-test is made and shows open in Files" 'lk_press "$FW" rail.files AXRadioButton && make_menus_test && files_row_shows folder.menus-test 15 && menus_test_open'; then
		check "a file's menu shows the file items" 'menu_shows files.file.menus-test/a.txt "$MENU_FILE"'
		check "a Markdown file's menu also shows Open Preview" 'menu_shows files.file.menus-test/notes.md "$MENU_MARKDOWN"'
		check "a folder's menu shows the folder items" 'menu_shows files.folder.menus-test/box "$MENU_FOLDER"'
		check "the empty part of the list shows its own menu" 'menu_shows AXTable "$MENU_EMPTY"'
		check "a.txt and b.txt selected show the many-items menu" 'menus_test_open && files_down_to menus-test/a.txt && lk -e "key code 125 using shift down" >/dev/null && files_selected_is "menus-test/a.txt menus-test/b.txt" && menu_shows files.file.menus-test/a.txt "$MENU_MANY"'
		check "Copy Path put the full path of a.txt on the pasteboard" 'menus_test_open && files_down_to menus-test/a.txt && printf x | pbcopy && menu_press files.file.menus-test/a.txt "Copy Path" && pasteboard_text_is "$MT/a.txt"'
		check "Copy Relative Path put menus-test/a.txt on the pasteboard" 'printf x | pbcopy && menu_press files.file.menus-test/a.txt "Copy Relative Path" && pasteboard_text_is menus-test/a.txt'
		if check "Show in Finder brought Finder to the front at menus-test with a.txt selected" 'finder_close "$MT" && menu_press files.file.menus-test/a.txt "Show in Finder" && wait_until 10 "Finder in front at menus-test" "finder_in_front \"\$MT\"" && wait_until 5 "a.txt selected in Finder" "[ \"\$(finder_selection)\" = \"\$MT/a.txt\" ]" || { says "Finder selection" "$(finder_selection | paste -sd "|" -)"; false; }'; then
			check "the menus-test Finder window closed" 'finder_close "$MT" && lk_front "$FW"'
		else
			skip "closing the menus-test Finder window" "Show in Finder"
		fi
		if check "Open With, TextEdit opened a.txt in TextEdit, in front" 'show_menu files.file.menus-test/a.txt && open_with_click TextEdit && front_app_is TextEdit && wait_until 5 "a.txt open in TextEdit" "doc_open TextEdit \"\$MT/a.txt\""'; then
			check "TextEdit closed a.txt" 'close_doc TextEdit "$MT/a.txt" && lk_front "$FW"'
		else
			skip "closing a.txt in TextEdit" "Open With, TextEdit"
		fi
		if check "clicking logo.png opened it in Preview, in front" 'files_click file.menus-test/logo.png && front_app_is Preview && wait_until 5 "logo.png open in Preview" "doc_open Preview \"\$MT/logo.png\""'; then
			check "Preview closed logo.png" 'close_doc Preview "$MT/logo.png" && lk_front "$FW"'
		else
			skip "closing logo.png in Preview" "logo.png open in Preview"
		fi
		if check "Open Preview on notes.md opened notes.md — Preview" '{ lk_windows | grep -qxF "notes.md — Preview" || menu_press files.file.menus-test/notes.md "Open Preview"; } && lk_wait "notes.md — Preview" 10'; then
			check "the preview shows the heading and [image: logo]" 'text=$(lk_value "notes.md — Preview" AXTextArea file.preview); says "preview text" "$text"; case $text in *"Menus heading"*"[image: logo]"*) ;; *) false ;; esac'
			check "the preview window closed" 'lk_close_wait "notes.md — Preview"'
		else
			skip "the preview text and closing it" "notes.md — Preview"
		fi
		if check "Duplicate made a copy.txt next to a.txt" 'rm -f "$MT/a copy.txt" && menu_press files.file.menus-test/a.txt Duplicate && wait_until 5 "a copy.txt on disk" "[ -f \"\$MT/a copy.txt\" ]" && files_row_shows "file.menus-test/a copy.txt"'; then
			check "Move to Trash took a copy.txt off the disk" 'menu_press "files.file.menus-test/a copy.txt" "Move to Trash" && wait_until 5 "a copy.txt to leave the disk" "[ ! -e \"\$MT/a copy.txt\" ]"'
		else
			skip "Move to Trash on a copy.txt" "Duplicate making a copy.txt"
		fi
		check "New File on a.txt made untitled in menus-test and opened its name field" 'rm -f "$MT/untitled" && menu_press files.file.menus-test/a.txt "New File" && wait_until 5 "untitled on disk" "[ -f \"\$MT/untitled\" ]" && name_field_open && name_field_escape'
		check "New Folder on box made untitled folder in box and opened its name field" 'rm -rf "$MT/box/untitled folder" && menu_press files.folder.menus-test/box "New Folder" && wait_until 5 "untitled folder in box" "[ -d \"\$MT/box/untitled folder\" ]" && name_field_open && name_field_escape'
		check "Cut on a.txt, then Paste on box, moved a.txt into box" '{ [ ! -e "$MT/box/a.txt" ] || mv "$MT/box/a.txt" "$MT/a.txt"; } && files_row_shows file.menus-test/a.txt && menu_press files.file.menus-test/a.txt Cut && pasteboard_is "$MT/a.txt" && menu_press files.folder.menus-test/box Paste && wait_until 5 "a.txt to move into box" "[ -f \"\$MT/box/a.txt\" ] && [ ! -e \"\$MT/a.txt\" ]"'
		if check "Cut with b.txt and c.txt selected put both on the pasteboard" 'rm -f "$MT/box/b.txt"; for f in b.txt c.txt; do [ -e "$MT/$f" ] || echo "$f" >"$MT/$f"; done; menus_test_open && files_down_to menus-test/b.txt && lk -e "key code 125 using shift down" >/dev/null && files_selected_is "menus-test/b.txt menus-test/c.txt" && menu_press files.file.menus-test/b.txt Cut && pasteboard_is "$MT/b.txt|$MT/c.txt"'; then
			check "with c.txt deleted after Cut, Paste on box named it in a toast and still moved b.txt" 'rm -f "$MT/c.txt" && menu_press files.folder.menus-test/box Paste && wait_has "$FW" "$CUT_GONE" 5 && wait_has "$FW" "It was renamed or deleted after Cut." 5 && wait_until 5 "b.txt to move into box" "[ -f \"\$MT/box/b.txt\" ] && [ ! -e \"\$MT/b.txt\" ]"'
		else
			skip "Paste after c.txt was deleted" "b.txt and c.txt cut"
		fi
		if check "New Folder with Selection put d.txt and e.txt in New Folder With Items and opened its name field" 'rm -rf "$MT/New Folder With Items"; for f in d.txt e.txt; do [ -e "$MT/$f" ] || echo "$f" >"$MT/$f"; done; menus_test_open && files_down_to menus-test/d.txt && lk -e "key code 125 using shift down" >/dev/null && files_selected_is "menus-test/d.txt menus-test/e.txt" && menu_press files.file.menus-test/d.txt "New Folder with Selection" && wait_until 5 "d.txt and e.txt in New Folder With Items" "[ -f \"\$MT/New Folder With Items/d.txt\" ] && [ -f \"\$MT/New Folder With Items/e.txt\" ] && [ ! -e \"\$MT/d.txt\" ] && [ ! -e \"\$MT/e.txt\" ]" && name_field_open'; then
			if check "Escape kept New Folder With Items, and the Edit menu says Undo New Folder with Selection" 'name_field_escape && [ -d "$MT/New Folder With Items" ] && undo_item_is "Undo New Folder with Selection"'; then
				check "⌘Z put d.txt and e.txt back and removed New Folder With Items" 'lk_front "$FW" && lk -e "keystroke \"z\" using command down" >/dev/null && wait_until 5 "d.txt and e.txt back and the folder gone" "[ -f \"\$MT/d.txt\" ] && [ -f \"\$MT/e.txt\" ] && [ ! -e \"\$MT/New Folder With Items\" ]"'
			else
				skip "⌘Z on New Folder with Selection" "Undo New Folder with Selection in the Edit menu"
			fi
		else
			skip "the name and undo of New Folder with Selection" "New Folder With Items made"
		fi
		check "menus-test is deleted and leaves Files" 'menu_closed && rm -rf "$MT" && files_row_gone folder.menus-test 15'
	else
		skip "the right-click menus in Files" "menus-test made and shown open in Files"
	fi
	if check "Changes shows samples/page.html as modified, with +1" 'lk_press "$FW" rail.changes AXRadioButton && git -C "$FIX" checkout -q HEAD -- samples/page.html && echo "<!-- menus 1 -->" >>"$FIX/samples/page.html" && change_is samples/page.html modified 15 && wait_row "$FW" page.html +1 10'; then
		check "its menu shows the change items with Stage Changes" 'menu_shows changes.file.samples/page.html "$(menu_change "Stage Changes")"'
		check "Open File (HEAD) opened page.html — HEAD" '{ lk_windows | grep -qxF "page.html — HEAD" || menu_press changes.file.samples/page.html "Open File (HEAD)"; } && lk_wait "page.html — HEAD" 10 && lk_close_wait "page.html — HEAD"'
		if check "Stage Changes staged page.html" '{ git -C "$FIX" diff --quiet -- samples/page.html || menu_press changes.file.samples/page.html "Stage Changes"; } && porcelain_is samples/page.html "M  samples/page.html"'; then
			if check "with one more line unstaged, the menu shows Stage Changes and Unstage Changes" '{ grep -qxF "<!-- menus 2 -->" "$FIX/samples/page.html" || echo "<!-- menus 2 -->" >>"$FIX/samples/page.html"; } && porcelain_is samples/page.html "MM samples/page.html" && wait_row "$FW" page.html +2 10 && menu_shows changes.file.samples/page.html "$(menu_change "Stage Changes,Unstage Changes")"'; then
				check "Unstage Changes unstaged page.html" 'menu_press changes.file.samples/page.html "Unstage Changes" && porcelain_is samples/page.html " M samples/page.html"'
			else
				skip "Unstage Changes" "page.html with staged and unstaged changes"
			fi
		else
			skip "the staged and unstaged menu and Unstage Changes" "page.html staged"
		fi
		if check "with staged and unstaged changes, Discard Changes… asks on a sheet" 'git -C "$FIX" add samples/page.html && { grep -qxF "<!-- menus 3 -->" "$FIX/samples/page.html" || echo "<!-- menus 3 -->" >>"$FIX/samples/page.html"; } && porcelain_is samples/page.html "MM samples/page.html" && { clash_sheet_open || menu_press changes.file.samples/page.html "Discard Changes…"; } && discard_sheet_shows page.html "$DISCARD_TEXT"'; then
			check "its Discard button put page.html back to HEAD, staged and unstaged" 'sheet_press Discard && porcelain_is samples/page.html "" && git -C "$FIX" diff --quiet HEAD -- samples/page.html'
		else
			skip "the Discard button on page.html" "the Discard sheet for page.html"
		fi
	else
		skip "the right-click menu on page.html" "page.html modified in Changes"
	fi
	if check "Changes shows menus-new.txt as untracked" 'echo new >"$FIX/menus-new.txt" && change_is menus-new.txt untracked 15'; then
		if check "Discard Changes… on menus-new.txt says it will be moved to the Trash" '{ clash_sheet_open || menu_press changes.file.menus-new.txt "Discard Changes…"; } && discard_sheet_shows menus-new.txt "$DISCARD_TRASH"'; then
			check "its Discard button took menus-new.txt off the disk and out of git status" 'sheet_press Discard && wait_until 5 "menus-new.txt to leave the disk" "[ ! -e \"\$FIX/menus-new.txt\" ]" && porcelain_is menus-new.txt ""'
		else
			skip "the Discard button on menus-new.txt" "the Discard sheet for menus-new.txt"
		fi
	else
		skip "Discard Changes… on an untracked file" "menus-new.txt untracked in Changes"
	fi
	if check "Changes shows menus-ignore.txt as untracked" 'git -C "$FIX" checkout -q HEAD -- .gitignore && echo ignore >"$FIX/menus-ignore.txt" && change_is menus-ignore.txt untracked 15'; then
		check "Add to .gitignore added /menus-ignore.txt, so git no longer lists the file" '{ grep -qxF /menus-ignore.txt "$FIX/.gitignore" || menu_press changes.file.menus-ignore.txt "Add to .gitignore"; } && porcelain_is menus-ignore.txt "" && porcelain_is .gitignore " M .gitignore" && last=$(tail -n 1 "$FIX/.gitignore") && says ".gitignore last line" "$last" && [ "$last" = /menus-ignore.txt ]'
	else
		skip "Add to .gitignore" "menus-ignore.txt untracked in Changes"
	fi
	check "the menus changes are undone and Changes says No changes" 'menu_closed && git -C "$FIX" checkout -q HEAD -- .gitignore samples/page.html && rm -f "$FIX/menus-new.txt" "$FIX/menus-ignore.txt" && wait_has "$FW" "No changes" 15'
	;;
esac

case "$ONLY" in m3 | m4 | m5 | m6 | m6-budget | memory | host | files | menus) ;; *)
	echo "== Container log"
	BIW="Lookout — lookout-badimg"
	CLW="Container log — lookout-badimg"
	if check "the lookout-badimg project is made" 'make_badimg' &&
		check "the lookout-badimg window opened" '{ lk_windows | grep -qxF "$BIW" || lk_open_project "$BADIMG"; } && lk_wait "$BIW"'; then
		if check "Start shows a toast labelled Couldn't start the container" 'start_fails "$BIW"' 90; then
			if check "the toast has toast.log and no toast.more" 'start_fails "$BIW" && { tl=$(lk_find "$BIW" AXButton toast.log); tm=$(lk_find "$BIW" AXButton toast.more); says "toast.log, toast.more" "${tl:-none}, ${tm:-none}"; [ -n "$tl" ] && [ -z "$tm" ]; }' 90; then
				if check "pressing toast.log opened Container log — lookout-badimg" '{ lk_windows | grep -qxF "$CLW" || { start_fails "$BIW" && lk_press "$BIW" toast.log; }; } && lk_wait "$CLW" 10' 90; then
					if check "the Container log text holds lookout-test-missing-image" 't=$(lk_value "$CLW" AXTextArea "Container log"); says "log length, its end" "${#t}, $(printf %s "$t" | tail -c 200)"; case $t in *lookout-test-missing-image*) ;; *) false ;; esac'; then
						check "the Container log shows error lines in red and the rest in ink" 'r=$(lk_rect "$CLW" AXScrollArea "scroll area"); got=$(look_at glyph "$r" ff453a f2f2f7); says "red, ink" "${got:-none} at ${r:-none}, hues $(look_at hues "$r")"; [ "$got" = "1 1" ]'
						if check "a second failed Start, then Show log, leaves one log window, in front" 'toast_closed "$BIW" "$START_FAILED" && start_fails "$BIW" && lk_front "$BIW" && wait_until 5 "the lookout-badimg window in front" "[ \"\$(front_window)\" = \"\$BIW\" ]" && lk_press "$BIW" toast.log && { wait_until 5 "the log window in front" "[ \"\$(front_window)\" = \"\$CLW\" ]"; n=$(lk_windows | grep -cxF "$CLW"); says "log windows, front window" "$n, $(front_window)"; [ "$n" = 1 ] && [ "$(front_window)" = "$CLW" ]; }' 90; then
							check "closing the log window took it off the window list" 'lk_close_wait "$CLW"'
						else
							skip "closing the log window" "a second Show log leaving one log window in front"
						fi
					else
						skip "the red error lines, a second failed Start and closing the log window" "the log text holding lookout-test-missing-image"
					fi
				else
					skip "the log text, the red error lines, a second failed Start and closing the log window" "toast.log opening the log window"
				fi
			else
				skip "Show log, the log text, the red error lines, a second failed Start and closing the log window" "the toast having toast.log and no toast.more"
			fi
		else
			skip "the toast's buttons, Show log, the log text, the red error lines, a second failed Start and closing the log window" "Start showing the Couldn't start the container toast"
		fi
		check "the lookout-badimg windows closed" 'for w in "$CLW" "$BIW"; do lk_windows | grep -qxF "$w" && lk_close "$w"; done; wait_until 5 "the windows to close" "! lk_windows | grep -qxF -e \"\$CLW\" -e \"\$BIW\""'
	else
		skip "the container log checks" "the lookout-badimg project and its window"
	fi
	check "the Projects window opened to remove lookout-badimg" '{ lk_windows | grep -qx Projects || { lk_front "$FW"; lk_menu File "Projects…" || { says "front window, File menu" "$(front_window), $(lk_menu_items File | paste -sd ";" -)"; false; }; }; } && lk_wait Projects' &&
		check "removed lookout-badimg from the Projects window" 'remove_project lookout-badimg'
	check "the lookout-badimg folder is removed" 'rm -rf "$BADIMG"; [ ! -e "$BADIMG" ]'
	;;
esac

case "$ONLY" in m3 | m5 | m6 | m6-budget | host | files | menus | log) ;; *)
	echo "== M4 File and diff windows"
	check "the M4 test changes are made" '[ -e "$FIX/m4-new.rs" ] || devcontainer exec --workspace-folder "$FIX" sh -c "printf \"fn main() {\n    // hi\n    let n = 3;\n}\n\" >m4-new.rs && echo changed >>mount/marker" >/dev/null; [ -e "$FIX/.devcontainer/devcontainer-lock.json.m4" ] || mv "$FIX/.devcontainer/devcontainer-lock.json" "$FIX/.devcontainer/devcontainer-lock.json.m4"; [ -e "$FIX/m4-new.rs" ] && [ -e "$FIX/.devcontainer/devcontainer-lock.json.m4" ]'
	MW="marker — fixture"
	if check "clicking marker opened its diff window" 'lk_press "$FW" rail.changes AXRadioButton && { lk_windows | grep -qxF "$MW" || lk_press "$FW" changes.file.mount/marker; } && lk_wait "$MW" 10'; then
		check "it opened in the middle of the screen" 'mid_x=$(screen_mid_x); read_rect "$(win_rect "$MW")"; says "left, width, screen middle" "$RX $RW $mid_x"; d=$((RX + RW / 2 - ${mid_x%.*})); [ $d -ge -2 ] && [ $d -le 2 ]'
		check "the title bar shows the status letter M" 'v=$(lk_elements "$MW" | awk -F"\t" "\$1 == \"AXStaticText\" && \$2 == \"M\" { print \$2 }"); says "status letter" "${v:-none}"; [ "$v" = M ]'
		check "the diff window has a dark gray title bar with a thin line under it" 'title_bar_ok "$MW"'
		check "the bar shows mount/marker and HEAD → working tree" 'lk_has "$MW" mount/marker && lk_has "$MW" "HEAD → working tree"'
		check "the bar has Inline selected and Open file" 'v=$(lk_value "$MW" AXRadioButton diff.inline) o=$(lk_find "$MW" AXButton diff.openFile); says "Inline value, Open file at" "${v:-none}, ${o:-none}"; [ "$v" = 1 ] && [ -n "$o" ]'
		check "the whole file shows, with only the last line added" 'code_rows "$MW" | sed "s/^/  marker: /" >>"$RESULTS"; [ "$(code_rows "$MW" | tail -1)" = "+ changed" ] && [ -z "$(code_rows "$MW" | sed \$d | grep -v "^  ")" ]'
		check "the code is on a near-black background" 'share_over "$(code_rects "$MW" | head -1)" 050506 0.5'
		check "the line numbers are gray" 'has_color "$(at "$(code_rects "$MW" | head -1)" x y 70 h)" 7a7a82'
		# The + is one small glyph, too few pixels to count across the whole row, so only its column is read.
		check "the added line is on dark green with a green +" 'last=$(code_rects "$MW" | tail -1) && share_over "$last" 0f2617 0.3 && has_color "$(at "$last" "x + 80" y 22 h)" 5fd07a'
		check "Side by side is selected" 'lk_press "$MW" diff.split AXRadioButton && wait_until 5 "Side by side" "[ \"\$(lk_value \"\$MW\" AXRadioButton diff.split)\" = 1 ]"'
		check "the old file is left, the new right, and the left of the added line is empty" '[ "$(code_rows "$MW" | tail -1)" = "▨ │ + changed" ]'
		check "the empty left side is hatched with diagonal stripes" 'r=$(code_rects "$MW" | tail -1 | awk "{ print \$1 + 80, \$2, \$3 / 2 - 100, \$4 }"); stripes=$(look_at stripes "$r"); says stripes "$stripes"; [ "${stripes:-0}" -ge 6 ]'
		check "a thin line is between the two sides" 'rows=$(code_rows "$MW"); all=$(printf "%s\n" "$rows" | grep -c .); with=$(printf "%s\n" "$rows" | grep -c " │ "); says "rows, rows with the line" "$all, $with"; [ "$all" -gt 0 ] && [ "$with" = "$all" ]'
		check "the marker diff is back on Inline" 'lk_press "$MW" diff.inline AXRadioButton && wait_until 5 "Inline" "[ \"\$(lk_value \"\$MW\" AXRadioButton diff.inline)\" = 1 ]"'
		SZW=$MW
		text_size_checks "marker diff window"
	else
		skip "the marker diff window" "clicking marker opened it"
	fi
	# The steps count again after a rewind, so their earlier fails are taken back out.
	REWIND_AT="clicking m4-new.rs opened a second diff window"
	m4_failed=$FAILED
	while true; do
		REWIND=false
		m4_diff_windows
		$REWIND || break
		FAILED=$m4_failed
		close_m4_windows
		says "rewound to" "$REWIND_AT"
	done
	REWIND_AT=
	# The app steps a new file window 30 pt from the last only while another stays open, so every one is closed first.
	check "marker, m4-new.rs and its file window each opened 30 pt right and down from the one before" 'file_windows | while IFS= read -r w; do lk_close "$w"; done; wait_until 10 "the file windows to close" "[ -z \"\$(file_windows)\" ]" && lk_press "$FW" rail.changes AXRadioButton && wait_has "$FW" m4-new.rs 5 && lk_press "$FW" changes.file.mount/marker && lk_wait "$MW" 10 && lk_press "$FW" changes.file.m4-new.rs && lk_wait "$NW" 10 && lk_press "$NW" diff.openFile && wait_until 10 "a second m4-new.rs window" "[ \"\$(lk_windows | grep -cxF \"\$VW\")\" = 2 ]" && mpos=$(lk_position "$MW") && npos=$(lk_positions "$NW" | sed -n 2p) && vpos=$(lk_positions "$VW" | head -1) && says positions "$mpos → $npos → $vpos" && [ "$npos" = "$(step_thirty "$mpos")" ] && [ "$vpos" = "$(step_thirty "$npos")" ]'
	check "the M4 Markdown and HTML files are made" 'make_m4_pages'
	NOTES="m4-notes.md — fixture"
	PAGE="m4-page.html — fixture"
	if check "m4-notes.md opens with its first line added" 'lk_press "$FW" rail.changes AXRadioButton && { lk_windows | grep -qxF "$NOTES" || lk_press "$FW" changes.file.m4-notes.md; } && lk_wait "$NOTES" 10 && [ "$(code_rows "$NOTES" | head -1)" = "+ # Notes" ]'; then
		check "the heading is blue" 'row_colors "$NOTES" "# Notes" 7cb4ff'
		check "code is green and the link blue" 'row_colors "$NOTES" "Some **bold**" a5d68a 7cb4ff'
		check "the - bullet is purple" 'row_colors "$NOTES" "- item" d38cf0'
	fi
	if check "m4-page.html, with a 15,000-character line, opens with its last line" '{ lk_windows | grep -qxF "$PAGE" || lk_press "$FW" changes.file.m4-page.html; } && lk_wait "$PAGE" 10 && code_rows "$PAGE" | grep -qxF "+ <a href=\"after\">after</a>"'; then
		check "before the long line, tags are blue, attribute names yellow and strings green" 'row_colors "$PAGE" "<p class=" 7cb4ff e8c46a a5d68a'
		check "after the long line, the same colors" 'row_colors "$PAGE" "<a href=" 7cb4ff e8c46a a5d68a'
	fi
	check "clicking marker again brought its window to the front, and no second one opened" 'marker_again'
	check "within seconds a new green line more shows at the bottom of the marker diff" 'lk_front "$MW"; grep -qx more "$FIX/mount/marker" || devcontainer exec --workspace-folder "$FIX" sh -c "echo more >>mount/marker" >/dev/null; wait_until 5 "the new line" "[ \"\$(code_rows \"\$MW\" | tail -1)\" = \"+ more\" ]" && has_color "$(code_rects "$MW" | tail -1)" 0f2617'
	check "the M4 test files are deleted" 'rm -f "$FIX/m4-new.rs" "$FIX/m4-notes.md" "$FIX/m4-page.html"'
	if $VIEW_OPEN; then
		check "the m4-new.rs file window says File no longer exists" 'lk_front "$VW"; wait_has "$VW" "File no longer exists" 5 && lk_has "$VW" "It was deleted from the working tree."'
	else
		skip "File no longer exists" "the m4-new.rs file window"
	fi
	check "the Terminal bar has Edit tasks.toml" 'lk_press "$FW" rail.terminal AXRadioButton && wait_until 5 "Edit tasks.toml" "lk_find \"\$FW\" AXButton terminal.editTasks | grep -q ."'
	TT="tasks.toml — fixture"
	if check "Edit tasks.toml opens tasks.toml in a file window" '{ lk_windows | grep -qxF "$TT" || lk_press "$FW" terminal.editTasks; } && lk_wait "$TT" 10 && code_rows "$TT" | grep -qxF "  [tasks.claude]"'; then
		check "table names are blue" 'row_colors "$TT" "[tasks.claude]" 7cb4ff'
		check "keys are blue and strings green" 'row_colors "$TT" "cmd  = \"claude\"" 7cb4ff a5d68a'
	fi

	echo "== M4 sample files"
	SP="page.html — fixture" SN="notes.md — fixture" SM="main.rs — fixture"
	if check "the three sample files opened" '{ lk_windows | grep -qxF "$SP" && lk_windows | grep -qxF "$SN" && lk_windows | grep -qxF "$SM"; } || { lk_press "$FW" rail.files AXRadioButton && { [ -n "$(lk_find "$FW" AXButton files.file.samples/page.html)" ] || lk_press "$FW" files.folder.samples; } && for f in page.html notes.md main.rs; do lk_press "$FW" "files.file.samples/$f"; done; }; lk_wait "$SP" 10 && lk_wait "$SN" 10 && lk_wait "$SM" 10'; then
		check "page.html line 387 (CSS): padding blue, 2 orange" 'row_colors "$SP" ".msl span{padding:2px" 7cb4ff f5a35a'
		check "page.html line 390: div blue, class yellow, \"menu\" green" 'row_colors "$SP" "<div class=\"menu\"" 7cb4ff e8c46a a5d68a'
		check "page.html line 396 (JavaScript): const purple" 'row_colors "$SP" "const \$=(s,r=document)=>" d38cf0'
		check "notes.md line 1: # Lookout blue, the # too" 'r=$(in_view "$SN" "# Lookout") && has_color "$r" 7cb4ff && look_at leftmost "$r" 7cb4ff | awk "{ exit !(\$1 - \$2 <= 1) }"'
		check "notes.md line 3: \`LOOKOUT_PLAN.md\` green" 'row_colors "$SN" "\`LOOKOUT_PLAN.md\`" a5d68a'
		check "notes.md line 7: a purple - before **Projects window.**" 'row_colors "$SN" "**Projects window.**" d38cf0'
		check "notes.md line 23: abduco blue" 'row_colors "$SN" "$(line_of notes.md 23)" 7cb4ff'
		check "main.rs line 16: pub and struct purple, FileRow yellow" 'row_colors "$SM" "pub struct FileRow {" d38cf0 e8c46a'
		check "main.rs line 26: split blue" 'row_colors "$SM" "$(line_of main.rs 26)" 7cb4ff'
		check "main.rs line 29: \"\" green" 'row_colors "$SM" "$(line_of main.rs 29)" a5d68a'
		check "main.rs line 61: the // comment gray" 'row_colors "$SM" "$(line_of main.rs 61)" 7a7a82'
	fi
	m4_memory_and_idle
	check "the M4 changes are undone" 'clean_fixture'
	;;
esac

if [ -z "$ONLY" ] || [ "$ONLY" = m5 ]; then
	echo "== M5 History and sync"
	check "the fixture is clean before M5" '[ -z "$(git -C "$FIX" status --porcelain)" ] && ! git -C "$FIX" rev-parse -q --verify m5-test >/dev/null' ||
		stop_test "The fixture is not clean. Put it back first: git -C $FIX switch -f main && git -C $FIX branch -D m5-test m5-side"
	check "the M5 test remote and branches are made" 'm5_setup'
	check "the network watcher runs" 'net_watch "$(app_pid)"'
	check "Command-1 shows the commit list, with Merge the side branch on it" 'lk_key "$FW" 1 "command down" && wait_until 15 "the merge commit" "lk_find \"\$FW\" AXRadioButton history.commit.$MERGE | grep -q ."; l=$(lk_label "$FW" AXRadioButton "history.commit.$MERGE"); says label "$l"; [ "$l" = "Merge the side branch, $MERGE" ]'
	check "the top lists marker as modified, and no commit is selected" 'change_is mount/marker modified 10 && ! lk_has "$FW" "Merge of" && [ "$(lk_value "$FW" AXRadioButton "history.commit.$MERGE")" = 0 ]'
	if check "a splitter is between the changes and the commit list" 'sp=$(splitter); says splitter "$sp"; [ -n "$sp" ]'; then
		check "the pointer turns into an up-down arrow over the splitter" 'sx=$(mid "$(splitter)" | cut -d" " -f1) sy=$(splitter_y); keep sx sy; move_to "$sx" "$sy"; cursor_is resizeUpDownCursor rowResizeCursor'
		# The drags start where the splitter is now and end at a set place, so a retry lands in the same place.
		check "dragging the splitter up moved it up" 'floor=$(splitter_floor); goal=$((sy - 60)); [ "$goal" -ge $((floor + 10)) ] || goal=$((floor + 10)); drag "$sx" "$(splitter_y)" "$sx" "$goal"; up=$(splitter_y); keep up; says "splitter moved; aimed at; highest it goes" "$sy → $up; $goal; $floor"; [ "$goal" -lt "$sy" ] && [ $((up - goal)) -ge -3 ] && [ $((up - goal)) -le 3 ]'
		check "dragging it down moved it down" 'drag "$sx" "$(splitter_y)" "$sx" "$sy"; down=$(splitter_y); keep down; says "splitter moved" "$up → $down"; [ "$down" -gt "$up" ]'
		check "the splitter stays where it was dragged after Files and back" 'lk_press "$FW" rail.files AXRadioButton && lk_press "$FW" rail.changes AXRadioButton && wait_until 5 "the splitter" "[ -n \"\$(splitter)\" ]"; again=$(splitter_y); says "splitter at" "$down → $again"; [ "$again" = "$down" ]'
	else
		skip "the splitter's pointer and drags" "the splitter"
	fi
	check "the merge row has the HEAD → m5-test and origin/m5-test labels" 'row_has "$FW" "Merge the side branch" "HEAD → m5-test" && row_has "$FW" "Merge the side branch" origin/m5-test'
	# Retries can pause the run for minutes after the commit is made, so a few minutes ago counts as recent too.
	check "rows show the hash, the author Lookout Test and just now" 'lk_has "$FW" "$MERGE" && lk_elements "$FW" | cut -f2,3 | grep -qE "Lookout Test · (just now|[0-9]+m ago)"'
	check "the merge details say Merge of with two hash chips joined by +" '{ [ "$(lk_value "$FW" AXRadioButton "history.commit.$MERGE")" = 1 ] || lk_press "$FW" "history.commit.$MERGE" AXRadioButton; } && wait_has "$FW" "Merge of" 5 && lk_find "$FW" AXButton "$SIDE" | grep -q . && lk_find "$FW" "*" "+" | grep -q .'
	check "they show the hash, Lookout Test and the date and time" '[ "$(lk_elements "$FW" | awk -F"\t" -v h="$MERGE" "index(\$2, h) || index(\$3, h)" | wc -l)" -ge 2 ] && lk_has "$FW" "$(date +%Y)"'
	check "they note Changes brought in, compared with first parent" 'lk_has "$FW" "Changes brought in, compared with first parent"'
	check "they list m5-side.txt as added" 'wait_until 5 "m5-side.txt, added" "[ \"\$(lk_label \"\$FW\" AXButton history.file.m5-side.txt)\" = \"m5-side.txt, added\" ]"'
	check "the second chip selected Add a side file, whose details say Parent" '{ ! lk_has "$FW" "Merge of" || lk_press "$FW" "$SIDE"; } && wait_has "$FW" Parent 5 && ! lk_has "$FW" "Merge of"'
	check "Add a side file is now selected in the list" '[ "$(lk_value "$FW" AXRadioButton "history.commit.$SIDE")" = 1 ]'
	check "the details have one parent chip" '[ "$(lk_elements "$FW" | awk -F"\t" "\$1 == \"AXButton\" && \$3 ~ /^[0-9a-f]{7}\$/" | wc -l | tr -d " ")" = 1 ]'
	if check "pressing m5-side.txt opened its window at the side commit" 'XW="m5-side.txt — fixture · $SIDE"; keep XW; says window "$XW"; { lk_windows | grep -qxF "$XW" || lk_press "$FW" history.file.m5-side.txt; } && lk_wait "$XW" 10'; then
		check "its bar shows the parent → side commit hashes" 'says hashes "$SIDE_PARENT → $SIDE"; lk_has "$XW" "$SIDE_PARENT → $SIDE"'
		check "the whole file is one added line" '[ "$(code_rows "$XW")" = "+ side" ]'
		check "the m5-side.txt window closed" 'lk_close "$XW"; wait_until 5 "the window to close" "! lk_windows | grep -qxF \"\$XW\""'
	fi
	check "no network git (fetch, pull, push, ssh, git-remote-*) ran without a click" 'rm -f "$TMP/stop"; net_watch "$(app_pid)" && main=$(git -C "$FIX" log -1 --format=%h --abbrev=7 --grep="^Add a main file\$") && for c in "$main" "$SIDE" "$MERGE"; do lk_press "$FW" "history.commit.$c" AXRadioButton; done; lk_key "$FW" r "command down"; touch "$TMP/stop"; p=$(cat "$TMP/net.pid" 2>/dev/null); wait_until 5 "the watcher to stop" "! kill -0 \"$p\" 2>/dev/null"; NET=$(sort -u "$NETLOG"); [ -z "$NET" ] || echo "$NET" >>"$RESULTS"; [ -z "$NET" ]'
	check "Add a local file shows at the top of the list" '{ [ -e "$FIX/m5-local.txt" ] || { echo local >"$FIX/m5-local.txt" && tgit -C "$FIX" add m5-local.txt && tgit -C "$FIX" commit -qm "Add a local file"; }; } && LOCAL=$(git -C "$FIX" rev-parse --short=7 HEAD) && keep LOCAL && lk_front "$FW" && wait_until 15 "Add a local file" "lk_find \"\$FW\" AXRadioButton history.commit.$LOCAL | grep -q ." && a=$(lk_rect "$FW" AXRadioButton "history.commit.$LOCAL" | cut -d" " -f2) && m=$(lk_rect "$FW" AXRadioButton "history.commit.$MERGE" | cut -d" " -f2) && says "tops" "$a, $m" && [ "$a" -lt "$m" ]'
	check "its details end the Parent line with not pushed" '{ [ "$(lk_value "$FW" AXRadioButton "history.commit.$LOCAL")" = 1 ] || lk_press "$FW" "history.commit.$LOCAL" AXRadioButton; } && wait_has "$FW" "not pushed" 5'
	PULL0="Pull 0 commits from origin/m5-test"
	PUSH0="Push 0 commits to origin/m5-test"
	PUSH1="Push 1 commit to origin/m5-test"
	check "the footer shows the branch m5-test" 'lk_has "$FW" m5-test'
	check "Pull says 0 and is named $PULL0" 'says Pull "$(lk_value "$FW" AXButton footer.pull), $(lk_label "$FW" AXButton footer.pull)"; [ "$(lk_value "$FW" AXButton footer.pull)" = 0 ] && [ "$(lk_label "$FW" AXButton footer.pull)" = "$PULL0" ]'
	check "Push says 1 and is named $PUSH1" 'says Push "$(lk_value "$FW" AXButton footer.push), $(lk_label "$FW" AXButton footer.push)"; [ "$(lk_value "$FW" AXButton footer.push)" = 1 ] && [ "$(lk_label "$FW" AXButton footer.push)" = "$PUSH1" ]'
	# A retry first undoes the push it made, so the toast shows again.
	check "Push pushed 1 commit, with a Pushed 1 commit toast" '{ [ "$(git -C "$FIX" rev-parse origin/m5-test)" != "$(git -C "$FIX" rev-parse HEAD)" ] || { p=$(git -C "$FIX" rev-parse HEAD~1) && git -C "$BARE" update-ref refs/heads/m5-test "$p" && git -C "$FIX" update-ref refs/remotes/origin/m5-test "$p"; }; } && lk_key "$FW" r "command down" && wait_until 10 "Push 1" "[ \"\$(lk_value \"\$FW\" AXButton footer.push)\" = 1 ]" && lk_press "$FW" footer.push && wait_has "$FW" "Pushed 1 commit" 25 && lk_has "$FW" "To origin/m5-test." && [ "$(git -C "$BARE" rev-parse m5-test)" = "$(git -C "$FIX" rev-parse HEAD)" ]'
	check "after Push, Push says 0 and is named $PUSH0" 'wait_until 10 "Push 0" "[ \"\$(lk_value \"\$FW\" AXButton footer.push)\" = 0 ]" && [ "$(lk_label "$FW" AXButton footer.push)" = "$PUSH0" ]'
	check "not pushed is gone from the details" 'wait_gone "$FW" "not pushed" 5'
	check "another clone pushed Add their file" '[ -d "$TMP/other" ] || { tgit clone -q -b m5-test "$BARE" "$TMP/other" && echo theirs >"$TMP/other/m5-theirs.txt" && tgit -C "$TMP/other" add m5-theirs.txt && tgit -C "$TMP/other" commit -qm "Add their file" && git -C "$TMP/other" push -q; }'
	check "Pull still says 0, because Lookout has not fetched" 'lk_front "$FW" && lk_key "$FW" r "command down" && [ "$(lk_value "$FW" AXButton footer.pull)" = 0 ]'
	# A retry first takes back the commit the pull brought in, so the toast shows again.
	check "Pull brought in Add their file, with a Pulled 1 commit toast" '{ [ "$(git -C "$FIX" rev-parse HEAD)" != "$(git -C "$BARE" rev-parse m5-test)" ] || { git -C "$FIX" reset -q --keep HEAD~1 && lk_key "$FW" r "command down" && wait_until 10 "Pull 1" "[ \"\$(lk_value \"\$FW\" AXButton footer.pull)\" = 1 ]"; }; } && lk_press "$FW" footer.pull && wait_has "$FW" "Pulled 1 commit" 25 && lk_has "$FW" "From origin/m5-test." && says "git status after Pull" "$(git -C "$FIX" status -sb | head -1)" && [ "$(git -C "$FIX" rev-parse HEAD)" = "$(git -C "$BARE" rev-parse m5-test)" ]'
	check "after Pull, Pull says 0" 'wait_until 10 "Pull 0" "[ \"\$(lk_value \"\$FW\" AXButton footer.pull)\" = 0 ]"'
	check "Add their file now has the HEAD → m5-test and origin/m5-test labels" 'wait_row "$FW" "Add their file" "HEAD → m5-test" 5 && row_has "$FW" "Add their file" origin/m5-test'
	check "both clones changed their files" '{ grep -qx again "$TMP/other/m5-theirs.txt" || { echo again >"$TMP/other/m5-theirs.txt" && tgit -C "$TMP/other" commit -qam "Change their file" && git -C "$TMP/other" push -q; }; } && { grep -qx mine "$FIX/m5-local.txt" || { echo mine >"$FIX/m5-local.txt" && tgit -C "$FIX" commit -qm "Change my file" m5-local.txt; }; }'
	# Git's message has several lines, and its later lines come out of the element list on lines of their own.
	check "a rejected push shows a Push failed toast with git's message (fetch first)" 'lk_front "$FW"; lk_key "$FW" r "command down"; wait_until 10 "Push 1" "[ \"\$(lk_value \"\$FW\" AXButton footer.push)\" = 1 ]" && lk_press "$FW" footer.push && wait_until 15 "fetch first" "lk_elements \"\$FW\" | grep -qF \"fetch first\""; says "error text" "$(lk_elements "$FW" | grep -iE "reject|error|fetch first" | head -4 | tr "\t\n" " |")"; lk_elements "$FW" | grep -qF "fetch first" && lk_has "$FW" "Push failed"'
	check "the footer shows under Files" 'lk_press "$FW" rail.files AXRadioButton && wait_until 5 "the footer" "lk_find \"\$FW\" AXButton footer.push | grep -q ."'
	check "the footer shows under Terminal" 'lk_press "$FW" rail.terminal AXRadioButton && wait_until 5 "the footer" "lk_find \"\$FW\" AXButton footer.push | grep -q ."'
	pid=$(app_pid)
	idle_sample "Changes open" 'lk_key "$FW" 1 "command down"'
	check "no git runs while Changes is open and nothing changes" '[ -z "$(git_children "$pid")" ]'
	check "the fixture is put back after M5" 'm5_cleanup; [ -z "$(git -C "$FIX" status --porcelain)" ]'
fi

if [ -z "$ONLY" ]; then
	echo "== Idle with a terminal open"
	if ${SHELL_OPEN:-false}; then
		check "only shell-1 and the fixture window are open" 'lk_press "$FW" rail.terminal AXRadioButton; { [ -n "$(win_like "fixture: shell-")" ] || { lk_press "$FW" "terminal.session.$SH.open" && wait_win_like "fixture: shell-" 10; }; } && SW=$(win_like "fixture: shell-") && keep SW; close_windows_but "$FW" "$SW"; wait_until 10 "the other windows to close" "[ \"\$(lk_windows | sort | tr \"\n\" \"|\")\" = \"\$(printf \"%s\n%s\n\" \"\$FW\" \"\$SW\" | sort | tr \"\n\" \"|\")\" ]"'
		pid=$(app_pid)
		idle_sample "a terminal open"
	else
		skip "idle with a terminal open" "the shell-1 window"
	fi

	echo "== Stop"
	if ${SHELL_OPEN:-false}; then
		check "typing exit in $SH closed its window with a Killed $SH toast" '{ [ -z "$(win_like "fixture: shell-")" ] || { lk_key "$SW" exit && lk -e "key code 36" >/dev/null; }; } && wait_until 10 "the $SH window to close" "[ -z \"\$(win_like \"fixture: shell-\")\" ]" && wait_has "$FW" "Killed $SH" 10'
	else
		skip "typing exit in shell-1" "the shell-1 window"
	fi
	check "the other sessions were ended in the container" 'devcontainer exec --workspace-folder "$FIX" sh -c "pkill -x abduco; true" >/dev/null 2>&1; wait_until 20 "the sessions to end" "[ -z \"\$(devcontainer exec --workspace-folder \"\$FIX\" abduco 2>/dev/null | tail -n +2)\" ]"'
	check "the ticker window closed by itself" 'wait_until 10 "the windows to close" "! lk_windows | grep -q \"^fixture: \""'
	check "the list says No other terminals" 'lk_press "$FW" rail.terminal AXRadioButton && lk_key "$FW" r "command down" && wait_has "$FW" "No other terminals. Use + New terminal to open one." 10'
	for t in claude server ticker check; do
		check "$t is back to stopped" 'wait_until 15 "$t, stopped" "lk_key \"\$FW\" r \"command down\"; [ \"\$(row_state \"\$FW\" task \"\$t\")\" = stopped ]" || { says "$t row, sessions in the container" "$(lk_label "$FW" AXGroup "terminal.task.$t"), $(devcontainer exec --workspace-folder "$FIX" abduco 2>/dev/null | tail -n +2 | paste -sd ";" -)"; false; }'
	done
	for name in "${SH:-shell-1}" ticker claude check; do
		check "the $name session is gone" '! has_session $name'
	done
	pid=$(app_pid)
	check "no child processes left, not even finished ones" '[ "$(lookout_children "$pid")" = 0 ]'
fi

if [ -z "$ONLY" ] || [ "$ONLY" = m6 ] || [ "$ONLY" = m6-budget ] || [ "$ONLY" = memory ]; then
	echo "== M6 Ports and release"
	check "the M6 temp folder is made" 'rm -rf "$TMP6" && mkdir -p "$TMP6"'

	if [ "$ONLY" != m6-budget ] && [ "$ONLY" != memory ]; then
	echo "== M6 fixture on port 18080"
	check "fixture-b's container is stopped" 'stop_fixb'
	check "Lookout is open" '[ -n "$(app_pid)" ] || { open $STACKS "$APP" && lk_wait Projects; }'
	FIX_UP=false
	if check "the fixture window is open for M6" '{ lk_windows | grep -qxF "$FW" || lk_open_project "$FIX"; } && lk_wait "$FW"'; then
		if check "the fixture container is running for M6" 'start_container "$FW" && running "$FW"'; then
			# A rebuild can take minutes, so this is the one step allowed more than 30 s.
			check "fixture's container uses port 18080, rebuilt if it did not" 'host=$(fix_host); says "host port before" "${host:-none}"; [ "$host" = 18080 ] || { old=$(docker ps -q --filter "label=devcontainer.local_folder=$FIX" | head -1); lk_press "$FW" Restart && wait_until 590 "the rebuilt container" "id=\$(docker ps -q --filter \"label=devcontainer.local_folder=\$FIX\" | head -1); [ -n \"\$id\" ] && [ \"\$id\" != \"\$old\" ] && [ \"\$(container_status \"\$FW\")\" = running ]" && host=$(fix_host); says "host port after the rebuild" "${host:-none}"; [ "$host" = 18080 ]; }' 600 && FIX_UP=true
		fi
	else
		skip "the fixture container is running" "the fixture window opened"
	fi

	echo "== M6 Stop closes terminals"
	if $FIX_UP && check "a shell terminal window opened from Terminal" '{ [ "$(terminals)" != 0 ] || { lk_press "$FW" rail.terminal AXRadioButton && lk_press "$FW" terminal.newTerminal; }; } && wait_until 20 "a shell window" "[ \"\$(terminals)\" != 0 ]"'; then
		check "Stop closed the shell window" '{ [ "$(container_status "$FW")" = stopped ] || lk_press "$FW" Stop; } && wait_until 25 "the shell window to close" "[ \"\$(terminals)\" = 0 ]"'
		# fixture runs with --rm, so Stop also removes its container.
		check "the fixture window says stopped" 'wait_until 10 "stopped" "[ \"\$(container_status \"\$FW\")\" = stopped ]"; says "status after Stop" "$(container_status "$FW")"; [ "$(container_status "$FW")" = stopped ]'
		check "with the container stopped, Terminal lists every task" 'lk_press "$FW" rail.terminal AXRadioButton && lk_key "$FW" r "command down" && wait_until 10 "every task" "has_rows claude server ticker check hostping"'
		check "with the container stopped, claude's Start is disabled" 'e=$(lk_enabled "$FW" AXButton terminal.task.claude.start); says enabled "${e:-none}"; [ "$e" = false ]'
		check "with the container stopped, + New terminal is disabled" 'e=$(lk_enabled "$FW" AXButton terminal.newTerminal); says enabled "${e:-none}"; [ "$e" = false ]'
		check "with the container stopped, hostping opens Terminal, which prints ping" 'lk_press "$FW" terminal.task.hostping.start && wait_until 20 "ping in Terminal" "[ \"\$(pings)\" -ge 1 ]"'
		check "the hostping Terminal window closed" 'wait_until 15 "the hostping Terminal window to close" "term_closed \"\$HP\""'
		FIX_UP=false
		if check "Start showed Container starting…" ': >"$FIX/m10-stack.txt"; lk_press "$FW" rail.files AXRadioButton; { lk_has "$FW" "Container starting…" || [ "$(container_status "$FW")" = running ] || lk_press "$FW" Start; } && wait_has "$FW" "Container starting…" 10'; then
			check "a Move to Trash toast stacked below it" 'open_file_menu m10-stack.txt && popup_click "Move to Trash" && wait_has "$FW" "Moved m10-stack.txt to the Trash" 5 && all=$(lk_find "$FW" AXGroup toast | sort -n -k2); moved=$(lk_find "$FW" AXGroup "Moved m10-stack.txt to the Trash"); says "toast centers, top to bottom; the Moved toast" "$(echo $all), $moved"; [ "$(echo "$all" | wc -l)" -ge 2 ] && [ "$(echo "$all" | tail -1)" = "$moved" ]'
			# A retry finds the container running, so it stops and starts it again to see the toasts.
			check "Container starting… stayed until the container ran, then Container started replaced it" '{ [ "$(container_status "$FW")" != running ] || { lk_press "$FW" Stop && wait_until 25 "stopped" "[ \"\$(container_status \"\$FW\")\" = stopped ]" && lk_press "$FW" Start && wait_has "$FW" "Container starting…" 10; }; } && starting_stays' 360
		else
			skip "the stacked and working toasts" "Container starting…"
		fi
		if check "the fixture container started again" 'start_container "$FW" && running "$FW"'; then
			check "fixture's new container uses port 18080" 'ports_log "fixture started again"; host=$(fix_host); says "host port" "${host:-none}"; [ "$host" = 18080 ]' && FIX_UP=true
		fi
	else
		skip "Stop closes terminals" "the fixture container on port 18080 and a shell window"
	fi

	echo "== M10 Restart"
	if $FIX_UP && check "Restart showed Container restarting…" 'lk_press "$FW" Restart && wait_has "$FW" "Container restarting…" 10'; then
		check "the container ran again and Container restarted replaced it" 'wait_has "$FW" "Container restarted" 300 && running "$FW" 10' || FIX_UP=false
	else
		skip "the container ran again after Restart" "the fixture container running and Container restarting…"
	fi

	echo "== M6 Remap"
	if $FIX_UP; then
		if check "the fixture-b window opened" '{ lk_windows | grep -qxF "$BW" || lk_open_project "$FIXB"; } && lk_wait "$BW"'; then
			# The app staggers from the last project window it placed, so windows opened earlier in the run add more steps.
			check "fixture-b opened 48 pt left and 36 pt down from fixture" 'fpos=$(lk_position "$FW") bpos=$(lk_position "$BW"); steps=$(echo "$fpos $bpos" | awk "{ dx = \$1 - \$3; dy = \$4 - \$2; if (dx > 0 && dx % 48 == 0 && dy == dx / 48 * 36) print dx / 48; else print 0 }"); says "window places, steps" "fixture at $fpos, fixture-b at $bpos, $steps"; [ "$steps" -ge 1 ]'
			if check "the fixture-b container is running" 'start_container "$BW" && running "$BW"' && check "pressed Ports in fixture-b" 'lk_press "$BW" rail.ports AXRadioButton'; then
				check "fixture-b Ports shows localhost:18081" 'ports_log "fixture-b started"; wait_until 15 "localhost:18081" "lk_find \"\$BW\" AXGroup ports.18081 | grep -q ."'
				check "it shows → :8080 in container" 'lk_find "$BW" AXStaticText "→ :8080 in container" | grep -q .'
				check "it shows not listening" 'l=$(lk_label "$BW" AXGroup ports.18081); says label "$l"; [ "$l" = "localhost:18081, not listening" ]'
				check "the line under it says 18080 is taken by fixture" 'lk_has "$BW" "18080 is taken by fixture"'
				check "the row has Copy URL and Open in browser" 'lk_find "$BW" AXButton ports.18081.copy | grep -q . && lk_find "$BW" AXButton ports.18081.open | grep -q .'
				check "the note under the list says a taken port moves to the next free port" 'lk_has "$BW" "When another open project already uses the same port, Lookout maps this one to the next free port on your Mac."'
				check "the fixture-b rail's Ports says 0 of 1 listening, with the badge 0" 'l=$(lk_label "$BW" AXRadioButton rail.ports) b=$(lk_badge "$BW" rail.ports); says "label, badge" "$l, $b"; [ "$l" = "Ports: 0 of 1 listening" ] && [ "$b" = 0 ]'
				check "docker publishes fixture-b on 18081" 'p=$(docker ps --filter "label=devcontainer.local_folder=$FIXB" --format "{{.Ports}}"); says "fixture-b ports" "$p"; echo "$p" | grep -q ":18081->8080"'
			else
				skip "the fixture-b Ports view" "fixture-b running and its Ports view"
			fi
		else
			skip "window places and the remap" "the fixture-b window opened"
		fi
	else
		skip "the remap" "the fixture container on port 18080"
	fi

	echo "== M6 Listening"
	if $FIX_UP && check "fixture Ports says listening after the server task starts and Command-R" 'lk_press "$FW" rail.terminal AXRadioButton && wait_until 10 "the server task" "[ -n \"\$(lk_find \"\$FW\" AXGroup terminal.task.server)\" ]" && { [ -z "$(lk_find "$FW" AXButton terminal.task.server.start)" ] || lk_press "$FW" terminal.task.server.start; } && lk_press "$FW" rail.ports AXRadioButton && wait_until 15 "listening" refreshed_listening'; then
		check "it shows localhost:18080 with no remap note" 'lk_find "$FW" AXGroup ports.18080 | grep -q . && ! lk_has "$FW" "in container"'
		check "the line under it says appPort 18080:8080" 'lk_has "$FW" "appPort 18080:8080"'
		check "the fixture rail's Ports badge says 1" 'b=$(lk_badge "$FW" rail.ports); says badge "$b"; [ "$b" = 1 ]'
		check "Copy URL put http://localhost:18080 on the clipboard" 'printf none | pbcopy; lk_press "$FW" ports.18080.copy; wait_until 5 "the clipboard" "[ \"\$(pbpaste)\" != none ]"; says clipboard "$(pbpaste)"; [ "$(pbpaste)" = "http://localhost:18080" ]'
		check "a new Safari window opened, then Open in browser showed the Directory listing as a tab in it" 'listing_window'
		check "the new Safari window is moved to where the fixture window is" 'pos=$(lk_position "$FW") && safari_move ${pos% *} ${pos#* } && got=$(safari_position); says "fixture at, Safari window at" "$pos, $got"; [ "$got" = "$pos" ]'
		check "the new Safari window closed" 'close_browser_window'
		check "the rail's Ports is named Ports: 1 of 1 listening" 'l=$(lk_label "$FW" AXRadioButton rail.ports); says label "$l"; [ "$l" = "Ports: 1 of 1 listening" ]'
	else
		skip "listening, Copy URL, Open in browser and the rail" "the fixture container on port 18080 and fixture listening on 18080"
	fi

	echo "== M6 Servers without an appPort"
	if $FIX_UP && check "a server started outside appPort shows as localhost:18181, listening" 'in_fixture python3 -m http.server 18181 --bind 127.0.0.1 && lk_press "$FW" rail.ports AXRadioButton && wait_until 10 "localhost:18181" "[ \"\$(lk_label \"\$FW\" AXGroup ports.18181)\" = \"localhost:18181, listening\" ]"'; then
		check "the line under it says Started in the container" 'lk_has "$FW" "Started in the container"'
		check "localhost:18181 on the Mac shows the server in the container" 'curl -fsS -m 10 http://localhost:18181/ | grep -q "Directory listing for"'
		check "the server on the appPort has only its own row" '[ "$(lk_find "$FW" AXGroup ports.18080 | wc -l | tr -d " ")" = 1 ] && [ -z "$(lk_find "$FW" AXGroup ports.8080)" ]'
		check "the row and the Mac port went away when the server stopped" 'end_server 18181; wait_until 10 "the row to go" "[ -z \"\$(lk_find \"\$FW\" AXGroup ports.18181)\" ]" && ! nc -z localhost 18181'
	else
		skip "servers without an appPort" "the fixture container running and a server's row"
	fi
	if $FIX_UP && check "an app on the Mac holds port 18182" 'hold_port'; then
		if check "a server that wants it gets localhost:18183" 'in_fixture python3 -m http.server 18182 && wait_until 10 "localhost:18183" "[ \"\$(lk_label \"\$FW\" AXGroup ports.18183)\" = \"localhost:18183, listening\" ]"'; then
			check "the line under it says 18182 is taken by another app" 'lk_has "$FW" "18182 is taken by another app"'
			check "localhost:18183 on the Mac shows the server in the container" 'curl -fsS -m 10 http://localhost:18183/ | grep -q "Directory listing for"'
		else
			skip "the server on the next free port" "the localhost:18183 row"
		fi
		if check "that server ended" 'end_server 18182; wait_until 10 "the row to go" "[ -z \"\$(lk_find \"\$FW\" AXGroup ports.18183)\" ]"' &&
			check "a task that wants it is stopped, with the reason" 'in_fixture abduco -n check sh -c "python3 -m http.server 18182" && wait_has "$FW" "Port 18182 is already used by another app" 15 && lk_has "$FW" "The task check was stopped."'; then
			check "the task's server is gone from the container" '! docker exec "$(fixture_id)" pgrep -f "http.server 18182" >/dev/null'
		else
			skip "the stopped task's server is gone" "the task was stopped"
		fi
		check "the app on the Mac let go of port 18182" 'end_server 18182; pkill -f "^nc -kl 127.0.0.1 18182"; wait_until 5 "port 18182 to be free" "! nc -z localhost 18182"'
	else
		skip "servers on a taken port" "the fixture container running and port 18182 held on the Mac"
	fi

	echo "== Settings: environment variables"
	check "no LOOKOUT_TEST is left in the Keychain from before" 'security delete-generic-password -s "Lookout environment" -a LOOKOUT_TEST >/dev/null 2>&1; ! in_keychain LOOKOUT_TEST'
	VAR_ADDED=false
	PLAIN_ADDED=false
	if check "Lookout > Settings… opened the Settings window" '{ lk_windows | grep -qx Settings || lk_menu Lookout "Settings…"; } && lk_wait Settings 5'; then
		check "a name with a dash is refused with a message" 'add_variable LOOKOUT-TEST x && wait_has Settings "A name uses only letters, digits and _, and does not start with a digit." 5'
		if check "adding LOOKOUT_PLAIN without Secret shows its name and value" 'add_variable LOOKOUT_PLAIN plain-value && wait_until 5 "the LOOKOUT_PLAIN row" "lk_find Settings AXButton settings.remove.LOOKOUT_PLAIN | grep -q ." && lk_has Settings plain-value'; then
			PLAIN_ADDED=true
			check "LOOKOUT_PLAIN is not in the Keychain" '! in_keychain LOOKOUT_PLAIN'
		else
			skip "LOOKOUT_PLAIN outside the Keychain, in a container and its removal" "the LOOKOUT_PLAIN row"
		fi
		if check "adding LOOKOUT_TEST with Secret on shows its row, empties both fields and turns Secret off" '{ [ "$(lk_value Settings AXCheckBox settings.secret)" = 1 ] || lk_press Settings settings.secret AXCheckBox; } && wait_until 5 "Secret to be on" "[ \"\$(lk_value Settings AXCheckBox settings.secret)\" = 1 ]" && add_variable LOOKOUT_TEST "a b\$c" && wait_until 5 "the LOOKOUT_TEST row" "lk_find Settings AXButton settings.remove.LOOKOUT_TEST | grep -q ." && [ -z "$(lk_value Settings AXTextField settings.name)" ] && [ -z "$(lk_value Settings AXTextField settings.value)" ] && [ "$(lk_value Settings AXCheckBox settings.secret)" = 0 ]'; then
			VAR_ADDED=true
			check "LOOKOUT_TEST is in the Keychain" 'in_keychain LOOKOUT_TEST'
			check "its value is not shown, and not in Lookout's settings file" '! lk_has Settings "a b\$c" && v=$(defaults read local.lookout.Lookout EnvironmentVariables) && ! echo "$v" | grep -qF "a b\$c"'
		else
			skip "LOOKOUT_TEST in the Keychain, its hidden value, in a container and its removal" "the LOOKOUT_TEST row"
		fi
	else
		skip "adding, using and removing LOOKOUT_PLAIN and LOOKOUT_TEST" "the Settings window"
	fi

	echo "== Settings: proxy certificate"
	CERTS=$(mktemp -d)
	CERT_SET=false
	if check "a test certificate is made" 'openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj "/CN=lookout-test-proxy" -keyout "$CERTS/key.pem" -out "$CERTS/proxy.crt" 2>/dev/null && cat "$CERTS/key.pem" "$CERTS/proxy.crt" >"$CERTS/both.pem"' &&
		check "the Settings window is open for the certificate" '{ lk_windows | grep -qx Settings || lk_menu Lookout "Settings…"; } && lk_wait Settings 5'; then
		check "a file with a private key is refused with a message" 'lk_press Settings settings.certificate.choose; open_panel_pick "$CERTS/both.pem" && wait_has Settings "This file has a private key in it. Choose the file with only the certificate." 5'
		if check "choosing the certificate shows its path" 'lk_press Settings settings.certificate.choose; open_panel_pick "$CERTS/proxy.crt" && wait_has Settings "$CERTS/proxy.crt" 5'; then
			CERT_SET=true
		else
			skip "the certificate in a container and its removal" "the certificate chosen in Settings"
		fi
	else
		skip "choosing, installing and removing the proxy certificate" "a test certificate and the Settings window"
	fi

	echo "== M6 Port taken on Start"
	PW="Lookout — lookout-port"
	check "the lookout-port project is made" 'make_portp'
	if check "the lookout-port window opened" '{ lk_windows | grep -qxF "$PW" || lk_open_project "$PORTP"; } && lk_wait "$PW"'; then
		if check "lookout-port started" 'start_container "$PW" && running "$PW"'; then
			if $CERT_SET; then
				check "the certificate is in the container's trusted list" 'docker exec "$(docker ps -q --filter "label=devcontainer.local_folder=$PORTP" | head -1)" cat /etc/ssl/certs/ca-certificates.crt | grep -qF "$(sed -n 2p "$CERTS/proxy.crt")"'
				check "it was there, with NODE_EXTRA_CA_CERTS, before the project's onCreateCommand" 'docker exec "$(docker ps -q --filter "label=devcontainer.local_folder=$PORTP" | head -1)" grep -qx /usr/local/share/ca-certificates/lookout-proxy.crt /tmp/certificate-first'
			fi
			if $PLAIN_ADDED; then
				check "the container has LOOKOUT_PLAIN from Settings" 'v=$(docker exec "$(docker ps -q --filter "label=devcontainer.local_folder=$PORTP" | head -1)" printenv LOOKOUT_PLAIN); says LOOKOUT_PLAIN "$v"; [ "$v" = plain-value ]'
			fi
			if $VAR_ADDED; then
				check "the container has LOOKOUT_TEST from Settings" 'v=$(docker exec "$(docker ps -q --filter "label=devcontainer.local_folder=$PORTP" | head -1)" printenv LOOKOUT_TEST); says LOOKOUT_TEST "$v"; [ "$v" = "a b\$c" ]'
			fi
			check "lookout-port stopped" '{ [ "$(container_status "$PW")" = stopped ] || lk_press "$PW" Stop; } && wait_until 25 "stopped" "[ \"\$(container_status \"\$PW\")\" = stopped ]"'
			if check "another container holds port 18090" 'ports_log "lookout-port stopped"; [ -n "$(docker ps -q --filter name=lookout-port-holder)" ] || docker run -d --rm --name lookout-port-holder -p 18090:80 alpine sleep 900 >/dev/null; [ -n "$(docker ps -q --filter name=lookout-port-holder)" ]'; then
				check "Lookout says Port 18090 is taken by another app. Rebuild to move this project to a free port." '{ lk_has "$PW" "is taken by" || lk_press "$PW" Start; }; wait_until 25 "the port taken message" "lk_has \"\$PW\" \"Port 18090 is taken by another app. Rebuild to move this project to a free port.\"" || { lk_dump "$PW"; false; }'
				check "with the port free, Start works" 'docker rm -f lookout-port-holder >/dev/null 2>&1; { [ "$(container_status "$PW")" != stopped ] || lk_press "$PW" Start; } && running "$PW"'
				check "the port taken message is gone" 'wait_until 10 "the port taken message to go" "! lk_has \"\$PW\" \"is taken by\"" || { says "still shown" "$(lk_elements "$PW" | grep "is taken by" | cut -f1-3,8 | paste -sd "|" -)"; false; }'
			else
				skip "the port taken message" "another container holding port 18090"
			fi
		else
			skip "the port taken message" "lookout-port started once"
		fi
		check "the lookout-port window closed" 'lk_close "$PW"; wait_until 5 "the window to close" "! lk_windows | grep -qxF \"\$PW\""'
	else
		skip "the port taken message" "the lookout-port window opened"
	fi
	check "the Projects window opened to remove lookout-port" '{ lk_windows | grep -qx Projects || { lk_front "$FW"; lk_menu File "Projects…" || { says "front window, File menu" "$(front_window), $(lk_menu_items File | paste -sd ";" -)"; false; }; }; } && lk_wait Projects' &&
		check "removed lookout-port from the Projects window" 'remove_project lookout-port'
	check "the lookout-port container and folder are removed" 'docker ps -aq --filter "label=devcontainer.local_folder=$PORTP" | xargs docker rm -f >/dev/null 2>&1; rm -rf "$PORTP"; [ ! -e "$PORTP" ]'

	if $CERT_SET; then
		check "Remove took the proxy certificate out of Settings" '{ lk_windows | grep -qx Settings || lk_menu Lookout "Settings…"; } && lk_wait Settings 5 && { ! lk_has Settings "$CERTS/proxy.crt" || lk_press Settings settings.certificate.remove; } && wait_until 5 "the certificate path to go" "! lk_has Settings \"\$CERTS/proxy.crt\"" && ! defaults read local.lookout.Lookout ProxyCertificate >/dev/null 2>&1'
	fi
	rm -rf "$CERTS"
	if $PLAIN_ADDED; then
		check "Remove LOOKOUT_PLAIN took away its row" '{ lk_windows | grep -qx Settings || lk_menu Lookout "Settings…"; } && lk_wait Settings 5 && { [ -z "$(lk_find Settings AXButton settings.remove.LOOKOUT_PLAIN)" ] || lk_press Settings settings.remove.LOOKOUT_PLAIN; } && wait_until 5 "the LOOKOUT_PLAIN row to go" "[ -z \"\$(lk_find Settings AXButton settings.remove.LOOKOUT_PLAIN)\" ]"'
	fi
	if $VAR_ADDED; then
		check "Remove LOOKOUT_TEST took away its row and its Keychain item" '{ lk_windows | grep -qx Settings || lk_menu Lookout "Settings…"; } && lk_wait Settings 5 && { [ -z "$(lk_find Settings AXButton settings.remove.LOOKOUT_TEST)" ] || lk_press Settings settings.remove.LOOKOUT_TEST; } && wait_until 5 "the LOOKOUT_TEST row to go" "[ -z \"\$(lk_find Settings AXButton settings.remove.LOOKOUT_TEST)\" ]" && ! in_keychain LOOKOUT_TEST'
	fi
	check "the Settings window closed" '{ ! lk_windows | grep -qx Settings || lk_close Settings; }; wait_until 5 "the Settings window to close" "! lk_windows | grep -qx Settings"'

	echo "== M6 Menus"
	check "Lookout menu: About Lookout, a line, Settings… ⌘,, Change Project List Location…, a line, Quit Lookout ⌘Q" 'menu_is Lookout "$(printf "About Lookout||\n-||\nSettings…|,|0\nChange Project List Location…||\n-||\nQuit Lookout|q|0")"'
	check "File menu: Open Project… ⌘O, Projects… ⇧⌘0, a line, Duplicate ⌘D, Move to Trash ⌘⌫" 'menu_is File "$(printf "Open Project…|o|0\nProjects…|0|1\n-||\nDuplicate|d|0\nMove to Trash|\b|0")"'
	check "About Lookout opened a window with the Lookout name" 'lk_menu Lookout "About Lookout"; wait_until 5 "the About window" "lk -e \"return value of every static text of window 1\" | grep -q Lookout"'
	# Command-W closes the front window, so it is pressed only while the front one is not a project, Projects, file or terminal window.
	check "the About and Projects windows closed" 'case "$(front_window)" in "Lookout — "* | Projects | *" — fixture"* | "fixture: "*) ;; *) lk -e "keystroke \"w\" using command down" >/dev/null ;; esac; { ! lk_windows | grep -qx Projects || lk_close Projects; }; wait_until 5 "the Projects window to close" "! lk_windows | grep -qx Projects"'
	check "Shift-Command-0 opened the Projects window" 'lk_front "$FW"; lk -e "keystroke \"0\" using {command down, shift down}" >/dev/null; lk_wait Projects 5'
	check "Window menu starts Minimize ⌘M, Close ⌘W, a line" 'lk_front "$FW"; wmenu=$(lk_menu_items Window); keep wmenu; says "window menu" "$(echo "$wmenu" | tr "\n" ";")"; [ "$(echo "$wmenu" | head -3)" = "$(printf "Minimize|m|0\nClose|w|0\n-||")" ]'
	check "Window menu then lists every open project, terminal and file window" 'says "menu list, windows" "$(echo "$wmenu" | tail -n +4 | cut -d"|" -f1 | paste -sd ";" -), $(lk_windows | grep -vx Projects | paste -sd ";" -)"; [ "$(echo "$wmenu" | tail -n +4 | cut -d"|" -f1 | sort)" = "$(lk_windows | grep -vx Projects | sort)" ]'
	check "picking fixture-b from the Window menu brought it to the front" 'lk_menu Window "$BW"; wait_until 5 "fixture-b in front" "[ \"\$(front_window)\" = \"\$BW\" ]"'
	check "fixture-b's container is stopped after M6" 'stop_fixb'
	fi

	echo "== M6 Budget: one project window"
	FIX_OPEN=false
	if check "fixture's container is running for the budget" 'devcontainer up --workspace-folder "$FIX" >/dev/null 2>&1' &&
		check "closing every window quit Lookout" 'lk_close_all; wait_for_quit'; then
		# git writes one line per command it runs to GIT_TRACE, so even a fast git status is counted.
		if check "Lookout opened again with git tracing" '{ [ -n "$(app_pid)" ] || open $STACKS --env "GIT_TRACE=$TRACE" "$APP"; } && lk_wait Projects'; then
			check "the fixture window opened for the budget" '{ lk_windows | grep -qxF "$FW" || lk_open_project "$FIX"; } && lk_wait "$FW"' && FIX_OPEN=true
		fi
	fi
	pid=$(app_pid)
	if $FIX_OPEN; then
		if check "only the fixture window is open" '{ ! lk_windows | grep -qx Projects || lk_close Projects; }; wait_until 5 "the Projects window to close" "! lk_windows | grep -qx Projects"; says windows "$(lk_windows | tr "\n" ";")"; [ "$(lk_windows)" = "$FW" ]'; then
			idle_sample "one project window"
			check "one project window uses under 40 MB" 'mb=$(mem_mb "$pid"); says memory "$mb MB"; mem_detail "$pid"; [ "$mb" -gt 0 ] && [ "$mb" -lt 40 ]'
			check "one project window has 0 child processes" 'wait_until 5 "Lookout to have no child processes" "[ \"\$(lookout_children \"\$pid\")\" = 0 ]" || { says children "$(ps -ax -o ppid=,pid=,etime=,command= | awk -v p="$pid" "\$1 == p" | cut -c1-200 | paste -sd ";" -)"; false; }'
		else
			skip "one project window: idle, memory and children" "only the fixture window open"
		fi

		echo "== M6 Budget: edits in a burst"
		# A burst left by an earlier try is removed first, so the badge read before the burst is the clean one.
		check "a burst of 200 new files showed in the Changes badge" 'lk_front "$FW"; if [ -d "$FIX/m6-burst" ]; then b=$(changes_badge); rm -rf "$FIX/m6-burst"; wait_until 10 "the Changes badge to go back" "[ \"\$(changes_badge)\" != \"\$b\" ]"; fi; before=$(mem_mb "$pid") badge=$(changes_badge); keep before badge; : >"$TRACE"; devcontainer exec --workspace-folder "$FIX" sh -c "mkdir -p m6-burst && for i in \$(seq 200); do echo \$i >m6-burst/f\$i.txt; done" >/dev/null; wait_until 15 "the Changes badge to show the burst" "[ \"\$(changes_badge)\" != \"\$badge\" ]"; says "Changes badge" "${badge:-none} → $(changes_badge)"; [ "$(changes_badge)" != "$badge" ]'
		check "the burst ran one git status" 'runs=$(git_status_runs); says "git status runs during the burst" "$runs"; says "git status times" "$(git_status_times)"; says "first and last burst file written" "$(written_at "$FIX/m6-burst/f1.txt" "$FIX/m6-burst/f200.txt")"; [ "$runs" = 1 ]'
		# Going on from a pause brings the window to the front, which starts a refresh that runs git.
		check "no git process is left after the burst" 'wait_until 5 "git to finish" "[ -z \"\$(git_children \"\$pid\")\" ]"; left=$(git_children "$pid"); says "git processes left" "${left:-none}"; [ -z "$left" ]'
		# The 200 new files are listed while they exist, so memory is measured after they are gone.
		check "the burst files are gone and the Changes badge went back" 'rm -rf "$FIX/m6-burst"; wait_until 15 "the Changes badge to go back" "[ \"\$(changes_badge)\" = \"\$badge\" ]"'
		check "no lasting memory growth after the burst" 'after=$(mem_mb "$pid"); says memory "$before → $after MB"; mem_detail "$pid"; [ $((after - before)) -lt 5 ]'

		echo "== M6 Budget: two project windows and three file windows"
		if check "the fixture-b window opened for the budget" '{ lk_windows | grep -qxF "$BW" || lk_open_project "$FIXB"; } && lk_wait "$BW"' &&
			check "README.md, samples/main.rs and samples/notes.md opened in file windows" 'lk_press "$FW" rail.files AXRadioButton && { lk_windows | grep -q "^README.md " || lk_press "$FW" files.file.README.md; } && { [ -n "$(lk_find "$FW" AXButton files.file.samples/main.rs)" ] || lk_press "$FW" files.folder.samples; } && { lk_windows | grep -q "^main.rs " || lk_press "$FW" files.file.samples/main.rs; } && { lk_windows | grep -q "^notes.md " || lk_press "$FW" files.file.samples/notes.md; } && { wait_until 10 "three file windows" "[ \"\$(file_windows | grep -c .)\" = 3 ]" || { says windows "$(lk_windows | paste -sd ";" -)"; false; }; }'; then
			if check "two project windows and three file windows are open, and nothing else" 'says windows "$(lk_windows | tr "\n" ";")"; [ "$(lk_windows | grep -c "^Lookout — ")" = 2 ] && [ "$(file_windows | grep -c .)" = 3 ] && [ "$(lk_windows | wc -l | tr -d " ")" = 5 ]'; then
				idle_sample "two project windows and three file windows"
				check "two project windows and three file windows use under 70 MB" 'mb=$(mem_mb "$pid"); says memory "$mb MB"; mem_detail "$pid"; [ "$mb" -gt 0 ] && [ "$mb" -lt 70 ]'
				check "two project windows and three file windows have 0 child processes" 'wait_until 5 "Lookout to have no child processes" "[ \"\$(lookout_children \"\$pid\")\" = 0 ]" || { says children "$(ps -ax -o ppid=,pid=,etime=,command= | awk -v p="$pid" "\$1 == p" | cut -c1-200 | paste -sd ";" -)"; false; }'
			else
				skip "two project windows and three file windows: idle, memory and children" "exactly those five windows open"
			fi
		else
			skip "two project windows and three file windows: idle, memory and children" "fixture-b and three file windows opened"
		fi
	else
		skip "one project window, edits in a burst, and two project windows with three file windows" "the fixture window opened"
	fi

	echo "== M6 Budget: Command-R on a 5,000-file repo"
	GW="Lookout — lookout-5000"
	if check "Lookout is still running for the 5,000-file repo" '[ -n "$(app_pid)" ]'; then
		check "the 5,000-file repo is made" 'make_big'
		if check "the lookout-5000 window opened" '{ lk_windows | grep -qxF "$GW" || lk_open_project "$BIG"; } && lk_wait "$GW"'; then
			skip "20 refreshes in the Files view: memory, git and idle" "the user's go-ahead; skipped for now"
			check "the lookout-5000 window closed" 'lk_close "$GW"; wait_until 5 "the window to close" "! lk_windows | grep -qxF \"\$GW\""'
		else
			skip "20 refreshes: memory, git and idle" "the lookout-5000 window opened"
		fi
		check "the Projects window opened to remove lookout-5000" '{ lk_windows | grep -qx Projects || { lk_front "$FW"; lk_menu File "Projects…" || { says "front window, File menu" "$(front_window), $(lk_menu_items File | paste -sd ";" -)"; false; }; }; } && lk_wait Projects' &&
			check "removed lookout-5000 from the Projects window" 'remove_project lookout-5000'
	else
		skip "the 5,000-file refresh checks" "Lookout running"
	fi
	# Docker stops and 5,000 files deleted from the HDD can pass 30 s.
	check "the M6 test containers and folders are removed" 'm6_cleanup' 90
fi

echo "== Quit after the last window"
check "closing every window quit the app" 'lk_close_all; wait_for_quit'

if [ -n "$RESUME_AT" ]; then
	echo "FAIL  the step to go on from was not found: $RESUME_AT" | tee -a "$RESULTS"
	FAILED=$((FAILED + 1))
fi
rm -f "$PROGRESS" "$STATE"
echo "Highest memory: $PEAK_MB MB, at: $PEAK_AT" | tee -a "$RESULTS"
echo
if [ "$FAILED" -eq 0 ]; then
	echo "All passed. Results are in $RESULTS"
else
	echo "$FAILED failed. Results are in $RESULTS"
	back_to_terminal
	exit 1
fi
