#!/bin/sh
# Run on the Mac after lookout/vm-build.sh: lookout/test-on-mac.sh, or lookout/test-on-mac.sh m3 (or m4, m4-retest, m5, m6 or m6-budget) for only those checks
# It runs in a loop: it pauses on each FAIL until Claude writes build/continue or build/verdict, and after each run it waits for Claude's verdict in build/verdict (rerun or done); Ctrl-C stops it.
set -u

# The run is a copy in build/, so its own folder is passed in.
HERE=${LOOKOUT_TEST_HERE:-$(cd "$(dirname "$0")" && pwd)}
APP="$HERE/build/Lookout.app"
RESULTS="$HERE/build/results.txt"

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
		pkill -x Lookout 2>/dev/null
	}
	trap 'stop_run; exit 130' INT TERM
	mkdir -p "$HERE/build"
	run=0
	while true; do
		run=$((run + 1))
		rm -f "$VERDICT"
		echo "running $run" >"$STATUS"
		pkill -x Lookout 2>/dev/null && sleep 2
		# The run is a copy, so Claude can edit this file while it runs.
		cp "$HERE/test-on-mac.sh" "$HERE/build/test-run.sh"
		# A background job's input is /dev/null, so the look questions read from the terminal.
		LOOKOUT_TEST_HERE="$HERE" sh "$HERE/build/test-run.sh" "$@" </dev/tty &
		child=$!
		while kill -0 "$child" 2>/dev/null && [ ! -e "$VERDICT" ]; do sleep 2; done
		if kill -0 "$child" 2>/dev/null; then
			echo
			echo "Claude stopped run $run."
			stop_run
			echo "stopped $run" >"$STATUS"
		else
			if wait "$child"; then result=passed; else result=failed; fi
			echo "finished $run $result" >"$STATUS"
			echo "Run $run $result. Waiting for Claude's verdict…"
			while [ ! -e "$VERDICT" ]; do sleep 2; done
		fi
		verdict=$(cat "$VERDICT")
		rm -f "$VERDICT"
		echo "Claude: $verdict"
		if [ "$verdict" = done ]; then
			rm -f "$HERE/build/test-run.sh" "$STATUS"
			exit 0
		fi
	done
fi
FIX=$(cd "$HERE/../gate-m0/fixture" && pwd)
FAILED=0
PEAK_MB=0
PEAK_AT=
ONLY=${1:-}

if [ ! -d "$APP" ]; then
	echo "Lookout.app is not built yet. Run lookout/vm-build.sh first, then run this again."
	exit 1
fi

: >"$RESULTS"
# Errors from the shell itself would only show on your terminal, so they go to the results too.
exec 2>>"$RESULTS"
BOLD=$(printf '\033[1m') CYAN=$(printf '\033[36m') YELLOW=$(printf '\033[33m')
GREEN=$(printf '\033[32m') RED=$(printf '\033[31m') RESET=$(printf '\033[0m')
MAGENTA=$(printf '\033[1;35m')
mem_mb() {
	footprint "$1" 2>/dev/null | awk '/Footprint:/ { for (i = 1; i < NF; i++) if ($i == "Footprint:") { v = $(i + 1); u = $(i + 2) } } END { if (u == "KB") v /= 1024; if (u == "GB") v *= 1024; print int(v) }'
}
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
	echo "$1  $2 [$USAGE]" >>"$RESULTS"
	if [ "$1" = PASS ]; then color=$GREEN; else color=$RED; fi
	echo "$color$1$RESET  $2 [$USAGE]"
	[ "$1" = PASS ] || { FAILED=$((FAILED + 1)); pause_on_fail "$2"; }
}
# Claude answers a pause with build/continue (go on from here) or build/verdict rerun (start over, handled by the loop).
pause_on_fail() {
	[ -n "${LOOKOUT_TEST_HERE:-}" ] || return 0
	rm -f "$HERE/build/continue"
	echo "paused: $1" >"$HERE/build/status"
	echo "${YELLOW}Paused on this FAIL until Claude fixes it.${RESET}"
	while [ ! -e "$HERE/build/continue" ]; do sleep 2; done
	rm -f "$HERE/build/continue"
	echo "running" >"$HERE/build/status"
}
check() {
	if eval "$2"; then record PASS "$1"; else record FAIL "$1"; return 1; fi
}
skip() {
	echo "SKIP  $1 (needs: $2)" | tee -a "$RESULTS"
}
# Text in «» is what shows on screen in Lookout: magenta on the terminal, quoted in the results.
paint() {
	printf '%s' "$1" | sed "s/«/$MAGENTA/g; s/»/$RESET$YELLOW/g"
}
plain() {
	printf '%s' "$1" | sed 's/«/"/g; s/»/"/g'
}
# ask "one check" or ask "title" "item" "item": items print as a numbered list.
ask() {
	what=$(plain "$1")
	if [ $# -gt 1 ]; then
		echo "${YELLOW}${BOLD}CHECK in Lookout: $(paint "$1")${RESET}"
		shift
		n=1
		for item in "$@"; do
			echo "${YELLOW}  $n. $(paint "$item")${RESET}"
			what="$what; $n. $(plain "$item")"
			n=$((n + 1))
		done
		prompt="All of these"
	else
		prompt="CHECK in Lookout: $(paint "$1")"
	fi
	while true; do
		printf '%s%s? [Y/n/s(kip) or a comment]%s ' "$YELLOW$BOLD" "$prompt" "$RESET"
		read -r answer
		case "$answer" in
		"" | y | Y) record PASS "$what"; return ;;
		n | N) record FAIL "$what"; return ;;
		s | S | skip | Skip)
			usage "$what"
			echo "SKIP  $what [$USAGE]" | tee -a "$RESULTS"
			return
			;;
		*) echo "NOTE  $answer" >>"$RESULTS" ;;
		esac
	done
}
do_this() {
	echo "${CYAN}${BOLD}DO:${RESET}${CYAN} $1$RESET"
}
ready() {
	printf '%sDO:%s%s %s, then press Enter here.%s ' "$CYAN$BOLD" "$RESET" "$CYAN" "$1" "$RESET"
	read -r _
}
app_pid() {
	pgrep -x Lookout
}
front_window() {
	osascript -e 'tell application "System Events"' -e 'set p to first process whose frontmost is true' -e 'if name of p is not "Lookout" then return ""' -e 'try' -e 'return name of window 1 of p' -e 'end try' -e 'return ""' -e 'end tell' 2>/dev/null
}
# The title is a case pattern, so a trailing * matches terminal titles that end with the command.
wait_window() {
	do_this "$2"
	while true; do
		now=$(front_window)
		# shellcheck disable=SC2254
		case "$now" in $1) break ;; esac
		printf '\r\033[K%sWaiting for "%s" to be in front (now: %s)%s' "$YELLOW" "$1" "${now:-not Lookout}" "$RESET"
		sleep 0.5
	done
	printf '\r\033[K%s✓ %s is open%s\n' "$GREEN" "$now" "$RESET"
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
	wait_until 10 "the Open panel" "lk_windows | grep -qx Open" || { echo "no Open panel after File > Open Project…" >>"$RESULTS"; return 1; }
	lk -e 'keystroke "g" using {command down, shift down}' >/dev/null
	wait_until 10 "the Go to folder sheet" "[ \"\$(lk -e 'exists sheet 1 of window \"Open\"')\" = true ]"
	lk -e "keystroke \"$1\"" -e 'keystroke return' >/dev/null
	wait_until 10 "the Go to folder sheet to close" "[ \"\$(lk -e 'exists sheet 1 of window \"Open\"')\" = false ]"
	lk -e 'keystroke return' >/dev/null
	wait_until 10 "the Open panel to close" "! lk_windows | grep -qx Open"
}
# Prints role, text, description, x, y, width and height of every element in the window, tab-separated.
# A multi-line text, such as an error, is joined into one line so each element stays on one line.
lk_elements() {
	lk -e 'set out to ""' -e "set all to entire contents of window \"$1\"" \
		-e 'repeat with e in all' -e 'try' -e 'set r to role of e' -e 'set t to ""' -e 'try' -e 'set t to value of e as text' -e 'end try' \
		-e 'set AppleScript'"'"'s text item delimiters to {linefeed, return}' -e 'set t to text items of t' -e 'set AppleScript'"'"'s text item delimiters to " "' -e 'set t to t as text' \
		-e 'set d to ""' -e 'try' -e 'set d to description of e' -e 'end try' -e 'set {px, py} to position of e' -e 'set {sx, sy} to size of e' \
		-e 'set out to out & r & tab & t & tab & d & tab & px & tab & py & tab & sx & tab & sy & linefeed' \
		-e 'end try' -e 'end repeat' -e 'return out'
}
# Matching inside AppleScript found nothing even when the element was listed, so the shell matches.
# Prints "x y", the centre on screen, of each element in the window with this role whose text or description matches.
lk_find() {
	lk_elements "$1" | awk -F'\t' -v r="$2" -v n="$3" '($1 == r || r == "*") && ($2 == n || $3 == n) { printf "%d %d\n", $4 + $6 / 2, $5 + $7 / 2 }'
}
# Prints the value of the element with this role and name, such as a sidebar item's badge.
lk_value() {
	lk_elements "$1" | awk -F'\t' -v r="$2" -v n="$3" '$1 == r && $3 == n { print $2; exit }'
}
# True when some element's text or description in the window contains this text.
lk_has() {
	lk_elements "$1" | awk -F'\t' -v n="$2" 'index($2, n) || index($3, n) { found = 1 } END { exit !found }'
}
# Waits up to $4 seconds (default 60) for an element with this role and text.
lk_wait_for() {
	wait_until "${4:-60}" "\"$3\" in \"$1\"" "[ -n \"\$(lk_find \"$1\" \"$2\" \"$3\")\" ]"
}
# Clicks the button named $2 in the same row as the element named $3, such as a row's More or Start.
lk_press_near() {
	lk_front "$1"
	row_y=$(lk_find "$1" "*" "$3" | head -1 | cut -d" " -f2)
	[ -n "$row_y" ] || { echo "not found: \"$3\" in \"$1\"" >>"$RESULTS"; lk_dump "$1"; return 1; }
	at=$(lk_find "$1" AXButton "$2" | awk -v y="$row_y" '{ d = $2 - y; if (d < 0) d = -d; if (d < 25) print d, $1, $2 }' | sort -n | head -1 | cut -d" " -f2-)
	[ -n "$at" ] || { echo "not found: button \"$2\" near \"$3\" in \"$1\"" >>"$RESULTS"; lk_dump "$1"; return 1; }
	# shellcheck disable=SC2086
	click_at $at
}
remove_project() {
	lk_press_near Projects More "$1" || return 1
	lk -e 'key code 125' -e 'keystroke return' >/dev/null
	wait_until 10 "$1 to leave the list" "[ -z \"\$(lk_find Projects AXButton \"$1\")\" ]"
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
# A table row opens only on a real mouse click, which AppleScript's click doesn't send.
click_at() {
	osascript -l JavaScript -e "ObjC.import('CoreGraphics'); const p = \$.CGPointMake($1, $2);
		\$.CGEventPost(0, \$.CGEventCreateMouseEvent(null, 5, p, 0)); delay(0.2);
		for (const t of [1, 2]) { const e = \$.CGEventCreateMouseEvent(null, t, p, 0); \$.CGEventSetIntegerValueField(e, 1, 1); \$.CGEventPost(0, e); delay(0.05); }" >/dev/null 2>>"$RESULTS"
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
# Lookout's rows and buttons are named by their tooltip, else their first label.
lk_press() {
	lk_front "$1"
	wait_until 10 "button \"$2\" in \"$1\"" "[ -n \"\$(lk_find \"$1\" AXButton \"$2\")\" ]"
	r=$(lk -e "set all to entire contents of window \"$1\"" -e 'repeat with e in all' -e 'try' -e 'set r to role of e' -e 'set d to description of e' -e "if r is \"AXButton\" and d is \"$2\" then" \
		-e 'try' -e 'perform action "AXPress" of e' -e 'return "pressed"' -e 'on error m' -e 'return "press failed: " & m' -e 'end try' \
		-e 'end if' -e 'end try' -e 'end repeat' -e 'return "not found"')
	[ "$r" = pressed ] && return 0
	echo "button \"$2\" in \"$1\": $r" >>"$RESULTS"
	lk_dump "$1"
	[ "$r" = "not found" ] && return 1
	echo "  so it is clicked with the mouse instead" >>"$RESULTS"
	lk_click "$1" AXButton "$2"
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
	echo "Allow Terminal in System Settings → Privacy & Security → Accessibility, then run this again."
	exit 1
fi
TERM_APP=$(osascript -e 'tell application "System Events" to get name of first process whose frontmost is true')
if [ -n "$(app_pid)" ]; then
	echo "Quit Lookout first, then run this again."
	exit 1
fi
export PATH="$HOME/.kiri/bin:$PATH"
has_session() {
	devcontainer exec --workspace-folder "$FIX" abduco 2>/dev/null | awk -F'\t' '{print $NF}' | grep -qx "$1"
}

if [ "$ONLY" != m6 ] && [ "$ONLY" != m6-budget ]; then
echo "== M1 smoke checks"
open "$APP"
sleep 3
check "the app is running" '[ -n "$(app_pid)" ]'
wait_window "Lookout — fixture" "If fixture is not in the Projects window, add $FIX with Open Project…. Double-click fixture and wait for the state."
do_this "If the fixture container is stopped, click Start."
ask "The fixture window shows the green dot and a line like «container 3f2a1b9»"
fi
if [ -z "$ONLY" ]; then
	wait_window "Projects" "Close the Projects window, then hold Shift and Command and press the number 0 (zero)."
	ask "Shift-Command-0 (zero) brings the Projects window back"
	wait_window "Projects" "Click the fixture window, then click the Lookout icon in the Dock."
	ask "The Projects window comes to the front even though the fixture window was open"
	ask "The Projects window is about twice as tall as before, and the fixture window can only be resized up and down, not sideways"
	ask "The Lookout menu has «Change Project List Location…»"
	ask "Kiri: skip this unless you want to stop Kiri; if you do, the line says «Kiri is not running» and «Start Kiri» brings it back"

	echo "== M1 look (compare with LOOKOUT_DEMO.html)"
	ask "The Dock icon is the demo's binoculars on a purple-to-pink rounded square"
	ask "Every window has a dark gray title bar with a thin line under it"
	ask "The Projects window shows the binoculars icon, bold «Lookout» and a gray line under it, with no table or column headers"
	ask "Each project row has a colored dot, the bold name, the folder in gray mono with ~ for your home folder, «Open» and a «⋯» button; the row lights up on hover"
	do_this "Click ⋯ on a project row."
	ask "A menu with «Remove» and a trash icon opens under the «⋯» button (press Escape to close it)"
	ask "The bottom of the Projects window has a line on top and «Open Project…» on the right"
	ask "The fixture window is narrow and tall like the demo; its title bar and sidebar are frosted glass (the desktop shows through blurred), with a thin line next to the sidebar and «Sessions» selected in blue"
	ask "The sidebar top shows the round status dot, the bold name, «Rebuild» and «Start»/«Stop» as gray icons that light up on hover, and the gray mono status line; the sidebar icons are clearly sized, not tiny, and evenly spaced"
	do_this "Click Ports in the sidebar."
	ask "The bar says «Ports»; sidebar items light up on hover"
	do_this "Click Sessions in the sidebar again, then click the sidebar button at the left of the Sessions bar."
	ask "The sidebar becomes a narrow frosted rail: a box icon with the status dot, a short line, then the six view icons with Sessions in blue and a «+» under Sessions while the container runs"
	do_this "Click Tasks in the rail, then the box icon at the top of the rail."
	ask "Tasks showed with the rail still there, and the box icon brought the full sidebar back with Tasks selected"
	do_this "Click Sessions in the sidebar."

	echo "== Tasks"
	do_this "Click Tasks in the sidebar. Open LOOKOUT_DEMO.html next to it and click Tasks there too."
	ask "The bar with «Tasks» is at the top of the pane with a thin line under it, and the list starts right under it"
	ask "The Tasks view shows claude, server, ticker and check with their icons, gray commands, a gray stopped tag and a blue Start button with a play icon"
	ask "The rows match the demo: icon in a dark rounded square, bold name with the tag after it, the command under it in mono, the button on the right, a line between rows, and the gray note under the list"
	do_this "Click Start ▶ on ticker."
	ask "«ticker» turns to a green «running» tag, a green dot shows on its icon, and its button says «Open»"
	check "the ticker session runs in the container" 'has_session ticker'
	wait_window "fixture: ticker — *" "Click Open on ticker."
	ask "A window «fixture: ticker — abduco — while true; do date; sleep 5; done» opens and prints the date every 5 seconds"
	ask "The terminal is black with the terminal's default text color (Claude Code is not tinted) in SF Mono, a small black margin around the text, and lines spaced like the demo terminal"
	do_this "Close the ticker window."
	check "the ticker session still runs after its window closed" 'has_session ticker'
	wait_window "fixture: ticker — *" "Click Open on ticker again."
	ask "The window opens again and keeps printing dates"
	do_this "Click Start ▶ on check and wait 5 seconds, then press Command-R in the fixture window."
	ask "check shows a red exited tag, a red dot on its icon and Start again"
	do_this "Click Start on check, wait 5 seconds, then press Command-R."
	ask "check ran again and shows exited again, with no error"

	echo "== Claude"
	wait_window "fixture: claude — *" "Click Open on claude (Start ▶ first if it says stopped, then Open)."
	do_this "Type a short message, select some of the reply and press Command-C, then paste it somewhere."
	ask "Claude runs in the window with colors (not plain white text), typing works and the copied text pastes"
	do_this "Close the Claude window."
	check "the claude session still runs after its window closed" 'has_session claude'

	echo "== Sessions"
	do_this "Click Sessions in the sidebar."
	ask "The «Sessions» bar is at the top with «+ New terminal» on its right"
	ask "Sessions lists claude, ticker and check with icons; ticker says open (green), claude says detached (gray), check says exited (red); each row has Open or Show and an ×"
	ask "Moving the mouse over «Open» turns its border blue; over «×» the × gets a light gray square"
	wait_window "fixture: shell-1 — *" "Click + New terminal."
	ask "A window «fixture: shell-1 — abduco — \$SHELL -l» opens with a shell prompt, a bit right and down from the last terminal window, and typing works"
	ask "The «shell-1» row says «\$SHELL -l» as its command"
	wait_window "fixture: ticker — *" "Click Show on ticker in the Sessions view."
	ask "The open ticker window came to the front, and no second one opened"
fi

git_children() {
	ps -ax -o ppid=,comm= | awk -v p="$1" '$1 == p && $2 ~ /git$/'
}
m4_memory_and_idle() {
	echo "== M4 memory and idle"
	do_this "Close file and diff windows until three are left. Then open a second project from the Projects window (any project)."
	ask "Two project windows and three file or diff windows are open"
	ready "Come back to this Terminal (so Lookout is not in front); after Enter, keep your hands off for 30 seconds"
	pid=$(app_pid)
	check "Lookout is still running, once" '[ -n "$pid" ] && [ "$(echo "$pid" | wc -l)" -eq 1 ]'
	sample=$(top -l 3 -s 10 -pid "$pid" -stats cpu,idlew | tail -1)
	echo "top: $sample" | tee -a "$RESULTS"
	check "idle CPU is 0.0% with file windows open" '[ "$(echo "$sample" | awk "{print \$1}")" = 0.0 ]'
	check "no idle wakeups with file windows open" '[ "$(echo "$sample" | awk "{print \$2}")" = 0 ]'
	footprint "$pid" | grep "Footprint:" | tee -a "$RESULTS"
	mb=$(mem_mb "$pid")
	check "Lookout uses under 70 MB (${mb} MB)" '[ "$mb" -gt 0 ] && [ "$mb" -lt 70 ]'
	heap -s "$pid" 2>&1 | grep -E "^(Process|All zones)" | tee -a "$RESULTS"
	vmmap --summary "$pid" 2>&1 | grep -E "^(MALLOC|Physical footprint|TOTAL)" | tee -a "$RESULTS"
	do_this "Close every file and diff window."
	ask "All file and diff windows are closed"
	check "no git child process is left" '[ -z "$(git_children "$pid")" ]'
	git -C "$FIX" checkout -q -- mount/marker
}
if [ "$ONLY" != m4 ] && [ "$ONLY" != m4-retest ] && [ "$ONLY" != m5 ] && [ "$ONLY" != m6 ] && [ "$ONLY" != m6-budget ]; then
echo "== M3 Changes and Files"
wait_window "Lookout — fixture" "Click the fixture window."
do_this "Click Changes in the sidebar."
ask "Changes says «No changes» / «Working tree matches HEAD.» (or lists files you already changed in gate-m0/fixture)"
devcontainer exec --workspace-folder "$FIX" sh -c 'printf "one\ntwo\nthree\n" >m3-new.ts && echo changed >>mount/marker && mkdir -p m3-ignored && printf "*\n" >m3-ignored/.gitignore && echo x >m3-ignored/out.bin' >/dev/null
wait_window "Lookout — fixture" "Click the fixture window."
ask "Changes shows «mount/marker» with «M» in tan and «m3-new.ts» with «U» in green, both with green «+n» counts and a file icon, and nothing from «m3-ignored» (made from the container while Lookout was behind)"
echo "git diff --numstat for comparison:" | tee -a "$RESULTS"
git -C "$FIX" diff --numstat -- . | tee -a "$RESULTS"
ask "The +n and −n numbers match the git output above (m3-new.ts is new, so +3)"
mv "$FIX/.devcontainer/devcontainer-lock.json" "$FIX/.devcontainer/devcontainer-lock.json.m3"
wait_window "Lookout — fixture" "Click the fixture window."
ask "«devcontainer-lock.json» shows «D» in red with its name struck through (made on the Mac); «devcontainer-lock.json.m3» shows as «U»"
do_this "Keep the fixture window in front. In another window run: echo x >>$FIX/m3-new.ts"
ask "Within about two seconds the «m3-new.ts» count goes up by one while the fixture window stays in front"
ask "The sidebar «Changes» item shows a gray count badge, «Sessions» shows one when sessions run, and «Tasks» shows «4» (each badge is hidden at 0)"
do_this "Click Files in the sidebar."
ask "Files shows a tree with every folder closed, folders first with VS Code's thin right chevrons: «.devcontainer» with a green name and green dot on the right, «m3-ignored» with a gray name, gray folder icon and no dot, «mount» with a tan name, tan folder icon and tan dot; then «m3-new.ts» in green with a blue TS icon"
do_this "Click the .devcontainer folder row."
ask "The folder opened (the chevron points down, as in VS Code) and shows its files one level in, each with a colored file icon; «devcontainer-lock.json» is not there (deleted files are left out, as in VS Code)"
do_this "Click the m3-ignored folder row."
ask "«m3-ignored» opened and shows «.gitignore» and «out.bin» with gray names and no letters"
do_this "Click the .devcontainer folder row again."
ask "The folder closed and its files are hidden"
wait_window "m3-new.ts — fixture · viewer" "Click m3-new.ts."
ask "A file window for «m3-new.ts» opens (not a diff, as in VS Code); close it. In the fixture window the row is dark blue (selected), and stays that way after you hover other rows"
do_this "Click the sidebar button at the left of the Files bar to show the rail."
ask "The rail's Changes icon has an amber badge with dark text, Sessions a gray badge when sessions run, Tasks a gray badge with the tasks not started; hovering Sessions says «Sessions (n)»"
do_this "Click the box icon at the top of the rail to bring the sidebar back, click Sessions, then press Command-1."
ask "Command-1 showed the Changes view"
mv "$FIX/.devcontainer/devcontainer-lock.json.m3" "$FIX/.devcontainer/devcontainer-lock.json"
rm -rf "$FIX/m3-new.ts" "$FIX/m3-ignored"
git -C "$FIX" checkout -q -- mount/marker
wait_window "Lookout — fixture" "Click the fixture window."
ask "Changes says «No changes», and the badges on Changes are gone"
wait_window "Lookout — fixture" "Click the fixture window."
do_this "Click Files."
ready "Come back to this Terminal (so Lookout is not in front); after Enter, keep your hands off for 30 seconds"
pid=$(app_pid)
sample=$(top -l 3 -s 10 -pid "$pid" -stats cpu,idlew | tail -1)
echo "top: $sample" | tee -a "$RESULTS"
check "idle CPU is 0.0% with the Files view open" '[ "$(echo "$sample" | awk "{print \$1}")" = 0.0 ]'
check "no idle wakeups with the Files view open" '[ "$(echo "$sample" | awk "{print \$2}")" = 0 ]'
check "no git runs while nothing changes" '[ -z "$(git_children "$pid")" ]'
fi

if [ "$ONLY" != m3 ] && [ "$ONLY" != m4-retest ] && [ "$ONLY" != m5 ] && [ "$ONLY" != m6 ] && [ "$ONLY" != m6-budget ]; then
	echo "== M4 File and diff windows"
	devcontainer exec --workspace-folder "$FIX" sh -c 'printf "fn main() {\n    // hi\n    let n = 3;\n}\n" >m4-new.rs && echo changed >>mount/marker' >/dev/null
	mv "$FIX/.devcontainer/devcontainer-lock.json" "$FIX/.devcontainer/devcontainer-lock.json.m4"
	wait_window "marker — fixture · working tree" "Click the fixture window, click Changes, then click mount/marker."
	ask "A window «marker — fixture · working tree» opens in the middle of the screen with a tan «M» at the right of its title bar; its bar shows «mount/marker», «HEAD → working tree», the «Inline» / «Side by side» switch with Inline selected, and «Open file»"
	ask "The whole file shows on a near-black background in SF Mono: old and new line numbers in gray, and the added last line on dark green with a green «+»"
	do_this "Click Side by side."
	ask "«Side by side» is selected; the old file is on the left and the new on the right with a thin line between, and the left side next to the added line is hatched with diagonal stripes"
	do_this "Click Inline."
	wait_window "m4-new.rs — fixture · working tree" "Click the fixture window and click m4-new.rs in Changes."
	ask "A second diff window opens 30 pt right and down from the first; every line is added, «fn» and «let» are purple, «main» blue, «3» orange, and the comment gray italic"
	wait_window "m4-new.rs — fixture · viewer" "Click Open file."
	ask "A window «m4-new.rs — fixture · viewer» opens a further 30 pt right and down, with a green bar at the left of every line, line numbers and syntax colors, and no switch"
	wait_window "devcontainer-lock.json — fixture · working tree" "Click the fixture window, then click devcontainer-lock.json in Changes."
	ask "Its diff shows every line removed on dark red with a red «−», and there is no «Open file» button"
	do_this "Click Side by side in that window."
	ask "The right side is hatched all the way down"
	wait_window "devcontainer.json — fixture · viewer" "Click Files in the fixture window, open .devcontainer and click devcontainer.json."
	ask "A file window «devcontainer.json — fixture · viewer» opens with keys in blue, strings in green and no change bars"
	do_this "In that window, drag from the middle of one line to the middle of a line further down."
	ask "The pointer is an I-beam over the code, and the text from where you started to where you stopped shows on blue, across the lines"
	do_this "Press Cmd+C and paste into any text editor."
	ask "The pasted text is exactly the part you selected"
	do_this "Make the window short so the file does not fit, then drag and hold the mouse below the window for a moment, then above it."
	ask "Holding the mouse past the bottom or top kept scrolling and the selection grew with it"
	do_this "Press the mouse on a line, keep it down and scroll with the wheel, then let go and scroll again."
	ask "The wheel scrolled and the selection grew while the button was down, and the selection stayed after you let go"
	do_this "Double-click a word, then triple-click a line, then press Cmd+A."
	ask "Double-click selected the word, triple-click the whole line, and Cmd+A every line"
	wait_window "m4-new.rs — fixture · working tree" "Click the m4-new.rs diff window."
	do_this "Click Side by side, then drag down across a few lines on the right half."
	ask "Only the right half shows the selection"
	do_this "Click Inline."
	printf '# Notes\n\nSome **bold**, *slant*, `code` and [link](https://example.com).\n\n- item\n' >"$FIX/m4-notes.md"
	{
		echo '<p class="a">before</p>'
		printf '<p title="long">%s</p>\n' "$(printf 'x%.0s' $(seq 15000))"
		echo '<a href="after">after</a>'
	} >"$FIX/m4-page.html"
	wait_window "m4-notes.md — fixture · working tree" "Click the fixture window, click Changes, then click m4-notes.md."
	ask "In «m4-notes.md» the «heading» is bold blue, «bold» is bold, «slant» is italic, «code» is green, the «link» is blue and the «-» bullet is purple"
	wait_window "m4-page.html — fixture · working tree" "Click the fixture window, click Changes, then click m4-page.html."
	ask "In «m4-page.html» the tags are blue, attribute names yellow and strings green, on the lines before and after the 15,000-character line too"
	wait_window "marker — fixture · working tree" "Click the fixture window, click Changes, then click mount/marker again."
	ask "The first marker diff window came to the front and no second one opened"
	wait_window "marker — fixture · working tree" "Click the marker diff window and keep it in front; the script then changes the file from the container."
	devcontainer exec --workspace-folder "$FIX" sh -c 'echo more >>mount/marker' >/dev/null
	ask "Within about two seconds a new green line «more» showed at the bottom of the marker diff"
	rm "$FIX/m4-new.rs" "$FIX/m4-notes.md" "$FIX/m4-page.html"
	wait_window "m4-new.rs — fixture · viewer" "Click the m4-new.rs viewer window."
	ask "It says «File no longer exists» / «It was deleted from the working tree.»"
	wait_window "Lookout — fixture" "Click the fixture window."
	do_this "Click Tasks."
	ask "The «Tasks» bar shows «Edit tasks.toml» on its right"
	wait_window "tasks.toml — fixture · viewer" "Click Edit tasks.toml."
	ask "«tasks.toml» opens in a file window, with the table names and keys in blue and the strings in green"

	m4_memory_and_idle
	mv "$FIX/.devcontainer/devcontainer-lock.json.m4" "$FIX/.devcontainer/devcontainer-lock.json"
fi
if [ "$ONLY" = m4-retest ]; then
	echo "== M4 retest: the checks that failed last time"
	wait_window "page.html — fixture · viewer" "Click the fixture window, click Files, open samples and click page.html."
	ask "In «page.html»: on line 387 (CSS), «.msl span{padding:2px ...», is «padding» blue and «2» orange; on line 390, «<div class=\"menu\" ...», is «div» blue, «class» yellow and «\"menu\"» green; on line 396 (JavaScript), «const \$=(s,r=document)=>...», is «const» purple"
	wait_window "notes.md — fixture · viewer" "Click the fixture window and click notes.md in Files."
	ask "In «notes.md»: is line 1, «# Lookout», bold blue including the «#»; on line 3, is «\`LOOKOUT_PLAN.md\`» green; on line 7, is «**Projects window.**» bold with a purple «-» before it; on line 23, is «abduco» blue"
	wait_window "main.rs — fixture · viewer" "Click the fixture window and click main.rs in Files."
	ask "In «main.rs»: on line 16, «pub struct FileRow {», are «pub» and «struct» purple and «FileRow» yellow; on line 26, is «split» blue; on line 29, is «\"\"» green; on line 61, is the «//» comment gray italic"
	m4_memory_and_idle
fi
if [ -z "$ONLY" ] || [ "$ONLY" = m5 ]; then
	echo "== M5 History and sync"
	if [ -n "$(git -C "$FIX" status --porcelain)" ] || git -C "$FIX" rev-parse -q --verify m5-test >/dev/null; then
		echo "The fixture is not clean (a stopped run can leave it on m5-test). Put it back first:"
		echo "  git -C $FIX switch -f main && git -C $FIX branch -D m5-test m5-side"
		exit 1
	fi
	TMP="$HERE/build/m5-tmp"
	rm -rf "$TMP"
	mkdir -p "$TMP"
	BARE="$TMP/origin.git"
	FIX_URL=$(git -C "$FIX" remote get-url origin)
	FIX_BRANCH=$(git -C "$FIX" branch --show-current)
	FIX_HEAD=$(git -C "$FIX" rev-parse HEAD)
	tgit() { git -c user.name="Lookout Test" -c user.email=test@example.invalid "$@"; }
	m5_cleanup() {
		touch "$TMP/stop"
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
	}
	# Ctrl-C mid-run must still put the fixture back, or the next run starts from leftovers.
	trap m5_cleanup EXIT
	trap 'exit 130' INT TERM
	git clone -q --bare "$FIX" "$BARE"
	git -C "$FIX" remote set-url origin "$BARE"
	git -C "$FIX" switch -q -c m5-test
	git -C "$FIX" push -q -u origin m5-test
	git -C "$FIX" switch -q -c m5-side
	echo side >"$FIX/m5-side.txt"
	tgit -C "$FIX" add m5-side.txt
	tgit -C "$FIX" commit -qm "Add a side file"
	git -C "$FIX" switch -q m5-test
	echo main >"$FIX/m5-main.txt"
	tgit -C "$FIX" add m5-main.txt
	tgit -C "$FIX" commit -qm "Add a main file"
	tgit -C "$FIX" merge -q --no-ff -m "Merge the side branch" m5-side
	git -C "$FIX" push -q
	echo changed >>"$FIX/mount/marker"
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
	pid=$(app_pid)
	NETLOG="$TMP/net.log"
	: >"$NETLOG"
	(while [ ! -f "$TMP/stop" ]; do lookout_net "$pid" >>"$NETLOG"; sleep 0.2; done) &
	WATCH=$!
	wait_window "Lookout — fixture" "Click the fixture window, then press Command-2."
	ask "History view" \
		"Only the commit list shows; it fills the view down to the footer" \
		"No row is selected" \
		"The top row says «Uncommitted changes» / «1 file · working tree»" \
		"That row has a dashed amber line and a hollow dashed amber dot"
	do_this "Click the «Uncommitted changes» row."
	ask "Details under the list" \
		"The details opened under the list, with a thin line between them" \
		"They say «Compared with HEAD» and a short hash" \
		"They list «mount/marker» with a tan «M» and «+1»"
	do_this "Drag the thin line between the list and the details up, then down."
	ask "Changing the details height" \
		"The pointer turns into an up-down arrow over the line" \
		"The details get taller and shorter as you drag"
	do_this "Click the «Uncommitted changes» row again."
	ask "The details closed and the list fills the view again"
	do_this "Click the «Uncommitted changes» row once more."
	ask "The details opened again at the height you dragged them to"
	ask "Commit graph" \
		"The lines have colors" \
		"«Merge the side branch» has a hollow dot" \
		"A second line curves out and back into the merge" \
		"«Add a side file» sits on that second line"
	ask "Labels on the rows" \
		"The merge row has a solid blue «HEAD → m5-test» label" \
		"The merge row has a dashed «origin/m5-test» label" \
		"Each row's second line is: blue hash · «Lookout Test» · «just now» (or «Nm ago»)"
	do_this "Click the \"Merge the side branch\" row."
	ask "Details of the merge" \
		"The title, then hash · «Lookout Test» · date and time" \
		"«Merge of» with two hash chips joined by «+»" \
		"The note «Changes brought in, compared with first parent»" \
		"«m5-side.txt» with an «A»"
	do_this "Click the second hash chip."
	ask "Details after the chip click" \
		"«Add a side file» is now selected in the list" \
		"Its details say «Parent» with one chip"
	wait_window "m5-side.txt — fixture · *" "Click m5-side.txt in its details."
	ask "Diff window" \
		"Its title is «m5-side.txt — fixture · <short hash>»" \
		"Its bar shows «<short parent> → <short hash>»" \
		"The whole file is one added line"
	do_this "Close the diff window, click the fixture window, scroll the History list and click a few commits, then come back here."
	ready "Done clicking around History without pressing Pull, Push or Fetch"
	touch "$TMP/stop"
	wait "$WATCH"
	NET=$(sort -u "$NETLOG")
	check "no network git (fetch, pull, push, ssh, git-remote-*) ran without a click" '[ -z "$NET" ]'
	[ -n "$NET" ] && echo "$NET" | tee -a "$RESULTS"
	echo local >"$FIX/m5-local.txt"
	tgit -C "$FIX" add m5-local.txt
	tgit -C "$FIX" commit -qm "Add a local file"
	wait_window "Lookout — fixture" "Click the fixture window, then click the \"Add a local file\" row."
	ask "Unpushed commit" \
		"«Add a local file» is the row right under «Uncommitted changes»" \
		"In its details, the «Parent» line ends with the words «not pushed» in amber"
	do_this "Hover over ↑ 1 in the footer (bottom left)."
	ask "Footer" \
		"Left side: «⎇ m5-test», a gray «↓ 0», a blue «↑ 1», then the Fetch arrows" \
		"Right side: a dot with «claude running» (green) or «claude not running» (gray)" \
		"The «↑ 1» tooltip says «Push 1 commit to origin/m5-test»" \
		"A gray box shows behind «↑ 1» while hovering"
	do_this "Click Push (↑ 1) in the footer."
	ask "After Push" \
		"A small spinner showed while it ran" \
		"«↑» is now «0»" \
		"«not pushed» is gone from the details"
	tgit clone -q -b m5-test "$BARE" "$TMP/other"
	echo theirs >"$TMP/other/m5-theirs.txt"
	tgit -C "$TMP/other" add m5-theirs.txt
	tgit -C "$TMP/other" commit -qm "Add their file"
	git -C "$TMP/other" push -q
	wait_window "Lookout — fixture" "Click the fixture window. (The script just pushed a new commit to the test remote.)"
	ask "The footer still shows «↓ 0», because Lookout has not fetched"
	ready "Click Fetch (the circle arrows) in the footer and wait for the spinner to stop"
	check "Lookout's Fetch brought origin/m5-test up to the test remote" \
		'[ "$(git -C "$FIX" rev-parse origin/m5-test)" = "$(git -C "$BARE" rev-parse m5-test)" ]'
	echo "git status after Fetch: $(git -C "$FIX" status -sb | head -1)" | tee -a "$RESULTS"
	ask "After Fetch" \
		"«↓» shows «1» in blue" \
		"The «↓» tooltip says «Pull 1 commit from origin/m5-test»" \
		"In the graph, the «origin/m5-test» label is now on «Add their file»"
	do_this "Click Pull (↓ 1)."
	ask "After Pull" \
		"«↓» is now «0»" \
		"«Add their file» now has the «HEAD → m5-test» label"
	echo again >"$TMP/other/m5-theirs.txt"
	tgit -C "$TMP/other" commit -qam "Change their file"
	git -C "$TMP/other" push -q
	echo mine >"$FIX/m5-local.txt"
	tgit -C "$FIX" commit -qm "Change my file" m5-local.txt
	wait_window "Lookout — fixture" "Click the fixture window, then click Push (↑ 1). (The script made the remote and the fixture differ, so this push must fail.)"
	ask "A red strip at the top shows git's message that the push was rejected («fetch first»)"
	do_this "Click Files, then Sessions."
	ask "The same footer shows under both views"
	wait_window "Lookout — fixture" "Click the fixture window and press Command-2."
	ready "Come back to this Terminal (so Lookout is not in front); after Enter, keep your hands off for 30 seconds"
	pid=$(app_pid)
	sample=$(top -l 3 -s 10 -pid "$pid" -stats cpu,idlew | tail -1)
	echo "top: $sample" | tee -a "$RESULTS"
	check "idle CPU is 0.0% with History open" '[ "$(echo "$sample" | awk "{print \$1}")" = 0.0 ]'
	check "no idle wakeups with History open" '[ "$(echo "$sample" | awk "{print \$2}")" = 0 ]'
	check "no git runs while nothing changes" '[ -z "$(git_children "$pid")" ]'
	m5_cleanup
	trap - EXIT INT TERM
fi
if [ -z "$ONLY" ]; then
	wait_window "Lookout — fixture" "Click the fixture window."
	do_this "Click Sessions."

	echo "== Idle with a terminal open"
	do_this "Leave only the shell-1 window and the fixture window open."
	ready "Come back to this Terminal (so Lookout is not in front); after Enter, keep your hands off for 30 seconds"
	pid=$(app_pid)
	# The first top sample has no CPU figure yet; the last one covers the last 10 seconds.
	sample=$(top -l 3 -s 10 -pid "$pid" -stats cpu,idlew | tail -1)
	echo "top: $sample" | tee -a "$RESULTS"
	cpu=$(echo "$sample" | awk '{print $1}')
	wakeups=$(echo "$sample" | awk '{print $2}')
	check "idle CPU is 0.0%" '[ "$cpu" = 0.0 ]'
	check "no idle wakeups" '[ "$wakeups" = 0 ]'

	echo "== Stop"
	do_this "In the Sessions view, click × on shell-1, ticker, claude and check."
	ask "The shell-1 and ticker windows closed by themselves and the list says «No sessions»"
	for name in shell-1 ticker claude check; do
		check "the $name session is gone" '! has_session $name'
	done
	check "no child processes left, not even finished ones" '[ -z "$(ps -ax -o ppid= | awk -v p="$pid" '"'"'$1 == p'"'"')" ]'
fi

if [ -z "$ONLY" ] || [ "$ONLY" = m6 ] || [ "$ONLY" = m6-budget ]; then
	echo "== M6 Ports and release"
	FIXB=$(cd "$HERE/../gate-m0/fixture-b" && pwd)
	TMP6="$HERE/build/m6-tmp"
	rm -rf "$TMP6"
	mkdir -p "$TMP6"
	BIG="$HERE/build/lookout-5000"
	PORTP="$HERE/build/lookout-port"
	m6_cleanup() {
		stop_fixb
		docker rm -f lookout-port-holder >/dev/null 2>&1
		docker ps -aq --filter "label=devcontainer.local_folder=$PORTP" | xargs docker rm -f >/dev/null 2>&1
		rm -rf "$FIX/m6-burst" "$TMP6" "$PORTP" "$BIG"
	}
	trap m6_cleanup EXIT
	trap 'exit 130' INT TERM
	stop_fixb() {
		docker ps -q --filter "label=devcontainer.local_folder=$FIXB" | xargs docker stop >/dev/null 2>&1
	}
	lookout_children() {
		ps -ax -o ppid= | awk -v p="$1" '$1 == p' | wc -l | tr -d ' '
	}
	idle_sample() {
		sample=$(top -l 3 -s 10 -pid "$pid" -stats cpu,idlew | tail -1)
		echo "top: $sample" | tee -a "$RESULTS"
		check "$1: idle CPU is 0.0%" '[ "$(echo "$sample" | awk "{print \$1}")" = 0.0 ]'
		check "$1: no idle wakeups" '[ "$(echo "$sample" | awk "{print \$2}")" = 0 ]'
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

	if [ "$ONLY" != m6-budget ]; then
	FW="Lookout — fixture"
	BW="Lookout — fixture-b"
	running() {
		lk_wait_for "$1" AXButton "Stop container" "${2:-300}"
	}
	terminals() {
		lk_windows | grep -c '^fixture: shell-'
	}
	echo "== M6 fixture on port 18080"
	stop_fixb
	if [ -z "$(app_pid)" ]; then
		open "$APP"
		check "the Projects window opened" 'lk_wait Projects'
	fi
	lk_windows | grep -qxF "$FW" || lk_open_project "$FIX"
	FIX_UP=false
	if check "the fixture window opened" 'lk_wait "$FW"'; then
		# The button reads Start until the first state read, so the state line is awaited first.
		wait_until 30 "the fixture's container state" "lk_has \"\$FW\" \"container \""
		lk_find "$FW" AXButton "Start container" | grep -q . && lk_press "$FW" "Start container"
		if check "the fixture container is running" 'running "$FW"'; then
			host=$(fix_host)
			echo "fixture's container uses host port: ${host:-none}" | tee -a "$RESULTS"
			if [ "$host" != 18080 ]; then
				old=$(lk_elements "$FW" | awk -F'\t' '$1 == "AXStaticText" && $2 ~ /^container / { print $2; exit }')
				lk_press "$FW" "Rebuild container"
				wait_until 600 "the rebuilt container" "state=\$(lk_elements \"\$FW\" | awk -F'\t' '\$1 == \"AXStaticText\" && \$2 ~ /^container [0-9a-f]/ { print \$2; exit }'); [ -n \"\$state\" ] && [ \"\$state\" != \"$old\" ]"
				host=$(fix_host)
			fi
			check "fixture's container uses port 18080 (${host:-none})" '[ "$host" = 18080 ]' && FIX_UP=true
		fi
	else
		skip "the fixture container is running" "the fixture window opened"
	fi

	echo "== M6 Stop closes terminals"
	if $FIX_UP && check "pressed Sessions" 'lk_press "$FW" Sessions' &&
		check "pressed + New terminal" 'lk_press "$FW" "+ New terminal"' &&
		check "a shell terminal window opened" 'wait_until 20 "a shell window" "[ \"\$(terminals)\" != 0 ]"'; then
		lk_press "$FW" "Stop container"
		check "Stop closed the shell window" 'wait_until 60 "the shell window to close" "[ \"\$(terminals)\" = 0 ]"'
		state=$(lk_elements "$FW" | awk -F'\t' '$1 == "AXStaticText" && $2 ~ /^container / { print $2; exit }')
		echo "fixture's state line after Stop: $state" >>"$RESULTS"
		# fixture runs with --rm, so Stop also removes its container.
		check "the fixture window says container stopped or container not created ($state)" 'case "$state" in "container stopped" | "container not created") true ;; *) false ;; esac'
		lk_press "$FW" "Start container"
		FIX_UP=false
		if check "the fixture container started again" 'running "$FW"'; then
			ports_log "fixture started again"
			host=$(fix_host)
			check "fixture's new container uses port 18080 (${host:-none})" '[ "$host" = 18080 ]' && FIX_UP=true
		fi
	else
		skip "Stop closes terminals" "the fixture container on port 18080 and a shell window"
	fi

	echo "== M6 Remap"
	if $FIX_UP; then
		fpos=$(lk_position "$FW")
		lk_open_project "$FIXB"
		if check "the fixture-b window opened" 'lk_wait "$BW"'; then
			bpos=$(lk_position "$BW")
			echo "window places: fixture at $fpos, fixture-b at $bpos" | tee -a "$RESULTS"
			want=$(echo "$fpos" | awk '{ print $1 - 48, $2 + 36 }')
			check "fixture-b opened 48 pt left and 36 pt down from fixture" '[ "$bpos" = "$want" ]'
			lk_press "$BW" "Start container"
			if check "the fixture-b container is running" 'running "$BW"' && check "pressed Ports in fixture-b" 'lk_press "$BW" Ports'; then
				ports_log "fixture-b started"
				check "fixture-b Ports shows localhost:18081" 'lk_wait_for "$BW" AXStaticText localhost:18081 15'
				check "it shows → :8080 in container" 'lk_find "$BW" AXStaticText "→ :8080 in container" | grep -q .'
				check "it shows not listening" 'lk_find "$BW" AXStaticText "not listening" | grep -q .'
				check "the line under it says 18080 is taken by fixture" 'lk_has "$BW" "18080 is taken by fixture"'
				check "the row has Copy URL and Open in browser" 'lk_find "$BW" AXButton "Copy URL" | grep -q . && lk_find "$BW" AXButton "Open in browser" | grep -q .'
				check "the note under the list starts Ports come from appPort in devcontainer.json." 'lk_has "$BW" "Ports come from appPort in devcontainer.json."'
				check "the sidebar Ports badge says 0/1 ($(lk_value "$BW" AXButton Ports))" '[ "$(lk_value "$BW" AXButton Ports)" = 0/1 ]'
				FIXB_PORTS=$(docker ps --filter "label=devcontainer.local_folder=$FIXB" --format '{{.Ports}}')
				echo "fixture-b ports: $FIXB_PORTS" | tee -a "$RESULTS"
				check "docker publishes fixture-b on 18081" 'echo "$FIXB_PORTS" | grep -q ":18081->8080"'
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
	if $FIX_UP && check "pressed Tasks in fixture" 'lk_press "$FW" Tasks'; then
		wait_until 10 "the server task" "[ -n \"\$(lk_find \"\$FW\" '*' server)\" ]"
		lk_find "$FW" AXButton Start | grep -q . && lk_press_near "$FW" Start server
		lk_press "$FW" Ports
		refreshed_listening() {
			lk_front "$FW"
			lk -e 'keystroke "r" using command down' >/dev/null
			lk_find "$FW" AXStaticText listening | grep -q .
		}
		if check "fixture Ports says listening after Command-R" 'wait_until 40 "listening" refreshed_listening'; then
			check "it shows localhost:18080 with no remap note" 'lk_find "$FW" AXStaticText localhost:18080 | grep -q . && ! lk_has "$FW" "in container"'
			check "the line under it says appPort 18080:8080" 'lk_has "$FW" "appPort 18080:8080"'
			check "the sidebar Ports badge says 1/1 ($(lk_value "$FW" AXButton Ports))" '[ "$(lk_value "$FW" AXButton Ports)" = 1/1 ]'
			printf 'none' | pbcopy
			lk_press "$FW" "Copy URL"
			echo "clipboard: $(pbpaste)" >>"$RESULTS"
			check "Copy URL put http://localhost:18080 on the clipboard" '[ "$(pbpaste)" = "http://localhost:18080" ]'
			browser_windows() {
				osascript -e 'tell application "System Events"' -e 'set p to first process whose frontmost is true' -e 'set out to name of p' -e 'repeat with w in windows of p' -e 'set out to out & " | " & name of w' -e 'end repeat' -e 'return out' -e 'end tell' 2>>"$RESULTS"
			}
			lk_press "$FW" "Open in browser"
			# The page can open in a browser window that isn't the front one, so every window's title is checked.
			check "the browser shows the Directory listing page" 'wait_until 15 "the Directory listing page" "browser_windows | grep -q \"Directory listing\""'
			echo "browser windows after Open in browser: $(browser_windows)" >>"$RESULTS"
			lk_press "$FW" "Toggle sidebar"
			check "the rail's globe is named Ports: 1 of 1 listening" 'lk_find "$FW" AXButton "Ports: 1 of 1 listening" | grep -q .'
			check "the rail's globe badge says 1" '[ "$(lk_value "$FW" AXButton "Ports: 1 of 1 listening")" = 1 ]'
			lk_press "$FW" "Toggle sidebar"
			check "the sidebar came back" 'lk_find "$FW" AXButton Files | grep -q .'
		else
			skip "localhost:18080 row, Copy URL, Open in browser and the rail" "fixture listening on 18080"
		fi
	else
		skip "listening, Copy URL, Open in browser and the rail" "the fixture container on port 18080 and its Tasks view"
	fi

	echo "== M6 Port taken on Start"
	rm -rf "$PORTP"
	mkdir -p "$PORTP/.devcontainer"
	printf '{ "image": "alpine", "appPort": ["18090:8080"] }\n' >"$PORTP/.devcontainer/devcontainer.json"
	echo "Its container is kept when stopped, so Start restarts it." >"$PORTP/README.md"
	# A hook blocks commits on main, so the temp repos use their own branch.
	git -C "$PORTP" init -q -b lookout-test
	git -C "$PORTP" add -A
	git -c user.name="Lookout Test" -c user.email=test@example.invalid -C "$PORTP" commit -qm "port test"
	PW="Lookout — lookout-port"
	lk_open_project "$PORTP"
	if check "the lookout-port window opened" 'lk_wait "$PW"'; then
		lk_press "$PW" "Start container"
		if check "lookout-port started" 'running "$PW"'; then
			lk_press "$PW" "Stop container"
			check "lookout-port stopped" 'lk_wait_for "$PW" AXButton "Start container" 60'
			ports_log "lookout-port stopped"
			docker run -d --rm --name lookout-port-holder -p 18090:80 alpine sleep 900 >/dev/null
			if check "another container holds port 18090" '[ -n "$(docker ps -q --filter name=lookout-port-holder)" ]'; then
				lk_press "$PW" "Start container"
				check "the red strip says Port 18090 is taken by another app. Rebuild to move this project to a free port." 'wait_until 90 "the port taken message" "lk_has \"\$PW\" \"Port 18090 is taken by another app. Rebuild to move this project to a free port.\"" || { lk_dump "$PW"; false; }'
				docker rm -f lookout-port-holder >/dev/null 2>&1
				lk_press "$PW" "Start container"
				check "with the port free, Start works" 'running "$PW"'
				check "the red strip is gone" '! lk_has "$PW" "is taken by"'
			else
				skip "the port taken message" "another container holding port 18090"
			fi
		else
			skip "the port taken message" "lookout-port started once"
		fi
		lk_close "$PW"
	else
		skip "the port taken message" "the lookout-port window opened"
	fi
	lk_menu Window "Projects…"
	check "the Projects window opened" 'lk_wait Projects' &&
		check "removed lookout-port from the Projects window" 'remove_project lookout-port'
	docker ps -aq --filter "label=devcontainer.local_folder=$PORTP" | xargs docker rm -f >/dev/null 2>&1
	rm -rf "$PORTP"

	echo "== M6 Menus"
	menu_is() {
		got=$(lk_menu_items "$1")
		[ "$got" = "$2" ] && return 0
		printf '%s menu:\n%s\n' "$1" "$got" | sed 's/^/  /' >>"$RESULTS"
		return 1
	}
	check "Lookout menu: About Lookout, a line, Projects… ⇧⌘0, Change Project List Location…, a line, Quit Lookout ⌘Q" \
		'menu_is Lookout "$(printf "About Lookout||\n-||\nProjects…|0|1\nChange Project List Location…||\n-||\nQuit Lookout|q|0")"'
	check "File menu: Open Project… ⌘O, Projects… ⇧⌘0" 'menu_is File "$(printf "Open Project…|o|0\nProjects…|0|1")"'
	lk_menu Lookout "About Lookout"
	check "About Lookout opened a window with the Lookout name" 'wait_until 5 "the About window" "lk -e \"return value of every static text of window 1\" | grep -q Lookout"'
	lk -e 'keystroke "w" using command down' >/dev/null
	lk_close Projects
	wait_until 5 "the Projects window to close" "! lk_windows | grep -qx Projects"
	lk_front "$FW"
	lk -e 'keystroke "0" using {command down, shift down}' >/dev/null
	check "Shift-Command-0 opened the Projects window" 'lk_wait Projects 5'
	lk_front "$FW"
	wmenu=$(lk_menu_items Window)
	echo "$wmenu" | sed 's/^/  window menu: /' >>"$RESULTS"
	check "Window menu starts Minimize ⌘M, Close ⌘W, a line, Projects… ⇧⌘0, a line" '[ "$(echo "$wmenu" | head -5)" = "$(printf "Minimize|m|0\nClose|w|0\n-||\nProjects…|0|1\n-||")" ]'
	check "Window menu then lists every open project, terminal and file window" '[ "$(echo "$wmenu" | tail -n +6 | cut -d"|" -f1 | sort)" = "$(lk_windows | grep -vx Projects | sort)" ]'
	lk -e 'set frontmost to true' -e "click menu item \"$BW\" of menu 1 of menu bar item \"Window\" of menu bar 1" >/dev/null 2>&1
	check "picking fixture-b from the Window menu brought it to the front" 'wait_until 5 "fixture-b in front" "[ \"\$(front_window)\" = \"\$BW\" ]"'

	stop_fixb
	fi

	echo "== M6 Budget: one project window"
	TRACE="$TMP6/git-trace.log"
	refresh() {
		lk_front "Lookout — lookout-5000"
		lk -e 'keystroke "r" using command down' >/dev/null
	}
	git_status_runs() {
		grep -c 'trace: built-in: git status' "$TRACE"
	}
	# A Command-R inside the 5 s throttle does nothing, so it is pressed again until git status runs.
	refresh_once() {
		had=$(git_status_runs)
		wait_until 30 "a refresh to run git status" "refresh; [ \"\$(git_status_runs)\" -gt $had ]"
	}
	changes_badge() {
		lk_value "Lookout — fixture" AXButton Changes
	}
	if check "fixture's container is running" 'devcontainer up --workspace-folder "$FIX" >/dev/null 2>&1' &&
		{ lk_close_all; check "closing every window quit Lookout" 'wait_for_quit'; }; then
		# git writes one line per command it runs to GIT_TRACE, so even a fast git status is counted.
		open --env "GIT_TRACE=$TRACE" "$APP"
		if check "the Projects window opened" 'lk_wait "Projects"'; then
			lk_open_project "$FIX"
			check "the fixture window opened" 'lk_wait "Lookout — fixture"'
		fi
	fi
	pid=$(app_pid)
	FIX_OPEN=false
	lk_windows | grep -qxF "Lookout — fixture" && FIX_OPEN=true
	if $FIX_OPEN; then
		lk_close "Projects"
		wait_until 5 "the Projects window to close" "! lk_windows | grep -qx Projects"
		lk_windows | sed 's/^/window: /' >>"$RESULTS"
		if check "only the fixture window is open" '[ "$(lk_windows)" = "Lookout — fixture" ]'; then
			hands_off 30
			idle_sample "one project window"
			mb=$(mem_mb "$pid")
			check "one project window uses under 40 MB (${mb} MB)" '[ "$mb" -gt 0 ] && [ "$mb" -lt 40 ]'
			check "one project window has 0 child processes" '[ "$(lookout_children "$pid")" = 0 ]'
		else
			skip "one project window: idle, memory and children" "only the fixture window open"
		fi

		echo "== M6 Budget: edits in a burst"
		lk_front "Lookout — fixture"
		before=$(mem_mb "$pid")
		badge=$(changes_badge)
		: >"$TRACE"
		devcontainer exec --workspace-folder "$FIX" sh -c 'mkdir -p m6-burst && for i in $(seq 200); do echo $i >m6-burst/f$i.txt; done' >/dev/null
		wait_until 15 "the Changes badge to show the burst" "[ \"\$(changes_badge)\" != \"$badge\" ]"
		echo "Changes badge before and after the burst: ${badge:-none} → $(changes_badge)" >>"$RESULTS"
		runs=$(git_status_runs)
		echo "git status runs during the burst: $runs" | tee -a "$RESULTS"
		check "the burst ran one git status" '[ "$runs" = 1 ]'
		check "no git process is left after the burst" '[ -z "$(git_children "$pid")" ]'
		# The 200 new files are listed while they exist, so memory is measured after they are gone.
		rm -rf "$FIX/m6-burst"
		wait_until 15 "the Changes badge to go back" "[ \"\$(changes_badge)\" = \"$badge\" ]"
		after=$(mem_mb "$pid")
		check "no lasting memory growth after the burst (${before} → ${after} MB)" '[ $((after - before)) -lt 5 ]'

		echo "== M6 Budget: two project windows and three file windows"
		lk_open_project "$FIXB"
		if check "the fixture-b window opened" 'lk_wait "Lookout — fixture-b"' &&
			check "clicked Files in the fixture window" 'lk_press "Lookout — fixture" Files' &&
			check "opened README.md" 'lk_click "Lookout — fixture" AXStaticText README.md' &&
			check "opened the samples folder" 'lk_click "Lookout — fixture" AXStaticText samples' &&
			check "opened samples/main.rs" 'lk_click "Lookout — fixture" AXStaticText main.rs' &&
			check "opened samples/notes.md" 'lk_click "Lookout — fixture" AXStaticText notes.md'; then
			wait_until 10 "three file windows" "[ \"\$(lk_windows | grep -c ' · ')\" = 3 ]"
			lk_windows | sed 's/^/window: /' >>"$RESULTS"
			if check "two project windows and three file windows are open, and nothing else" '[ "$(lk_windows | grep -c "^Lookout — ")" = 2 ] && [ "$(lk_windows | grep -c " · ")" = 3 ] && [ "$(lk_windows | wc -l | tr -d " ")" = 5 ]'; then
				hands_off 30
				idle_sample "two project windows and three file windows"
				mb=$(mem_mb "$pid")
				check "two project windows and three file windows use under 70 MB (${mb} MB)" '[ "$mb" -gt 0 ] && [ "$mb" -lt 70 ]'
				check "they have 0 child processes" '[ "$(lookout_children "$pid")" = 0 ]'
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
	if [ -n "$(app_pid)" ]; then
		rm -rf "$BIG"
		mkdir -p "$BIG/.devcontainer" "$BIG/src"
		printf '{ "image": "alpine" }\n' >"$BIG/.devcontainer/devcontainer.json"
		i=0
		while [ $i -lt 50 ]; do
			mkdir -p "$BIG/src/d$i"
			j=0
			while [ $j -lt 100 ]; do echo "$i $j" >"$BIG/src/d$i/f$j.txt"; j=$((j + 1)); done
			i=$((i + 1))
		done
		git -C "$BIG" init -q -b lookout-test
		git -C "$BIG" add -A
		git -c user.name="Lookout Test" -c user.email=test@example.invalid -C "$BIG" commit -qm "5,000 files"
		lk_open_project "$BIG"
		if check "the lookout-5000 window opened" 'lk_wait "Lookout — lookout-5000"'; then
			if check "clicked Files in the lookout-5000 window" 'lk_press "Lookout — lookout-5000" Files'; then
				echo "${YELLOW}${BOLD}Hands off for about 2 minutes: the script refreshes 20 times, each when the 5 s throttle allows.${RESET}"
				refresh_once
				before=$(mem_mb "$pid")
				n=0
				while [ $n -lt 20 ] && refresh_once; do
					n=$((n + 1))
					printf '\r\033[K%sRefresh %s of 20%s' "$YELLOW" "$n" "$RESET"
				done
				echo
				check "20 refreshes each ran git status ($n)" '[ "$n" = 20 ]'
				wait_until 10 "git to exit" "[ -z \"\$(git_children \"$pid\")\" ]"
				after=$(mem_mb "$pid")
				check "no lasting memory growth after 20 refreshes (${before} → ${after} MB)" '[ $((after - before)) -lt 5 ]'
				check "no git process is left after the refreshes" '[ -z "$(git_children "$pid")" ]'
				hands_off 30
				idle_sample "after the refreshes"
			else
				skip "20 refreshes: memory, git and idle" "the Files view of lookout-5000"
			fi
			lk_close "Lookout — lookout-5000"
		else
			skip "20 refreshes: memory, git and idle" "the lookout-5000 window opened"
		fi
		lk_menu Window "Projects…"
		check "the Projects window opened again" 'lk_wait "Projects"' &&
			check "removed lookout-5000 from the Projects window" 'remove_project lookout-5000'
	else
		skip "the 5,000-file refresh checks" "Lookout running"
	fi
	m6_cleanup
	trap - EXIT INT TERM
fi

echo "== Quit after the last window"
lk_close_all
check "closing every window quit the app" 'wait_for_quit'

echo "Highest memory: $PEAK_MB MB, at: $PEAK_AT" | tee -a "$RESULTS"
echo
if [ "$FAILED" -eq 0 ]; then
	echo "All passed. Results are in $RESULTS"
else
	echo "$FAILED failed. Results are in $RESULTS"
	back_to_terminal
	exit 1
fi
