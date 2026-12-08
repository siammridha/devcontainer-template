#!/bin/sh
# Run on the Mac after lookout/vm-build.sh: lookout/test-on-mac.sh, or lookout/test-on-mac.sh m3 (or m4, m4-retest or m5) for only those checks
set -u

HERE=$(cd "$(dirname "$0")" && pwd)
APP="$HERE/build/Lookout.app"
FIX=$(cd "$HERE/../gate-m0/fixture" && pwd)
RESULTS="$HERE/build/results.txt"
FAILED=0
PEAK_MB=0
PEAK_AT=
ONLY=${1:-}

if [ ! -d "$APP" ]; then
	echo "Lookout.app is not built yet. Run lookout/vm-build.sh first, then run this again."
	exit 1
fi

: >"$RESULTS"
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
	[ "$1" = PASS ] || FAILED=$((FAILED + 1))
}
check() {
	if eval "$2"; then record PASS "$1"; else record FAIL "$1"; fi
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

if ! osascript -e 'tell application "System Events" to get name of first process whose frontmost is true' >/dev/null 2>&1; then
	echo "Allow Terminal in System Settings → Privacy & Security → Accessibility, then run this again."
	exit 1
fi
if [ -n "$(app_pid)" ]; then
	echo "Quit Lookout first, then run this again."
	exit 1
fi
export PATH="$HOME/.kiri/bin:$PATH"
has_session() {
	devcontainer exec --workspace-folder "$FIX" abduco 2>/dev/null | awk -F'\t' '{print $NF}' | grep -qx "$1"
}

echo "== M1 smoke checks"
open "$APP"
sleep 3
check "the app is running" '[ -n "$(app_pid)" ]'
wait_window "Lookout — fixture" "If fixture is not in the Projects window, add $FIX with Open Project…. Double-click fixture and wait for the state."
do_this "If the fixture container is stopped, click Start."
ask "The fixture window shows the green dot and a line like «container 3f2a1b9»"
if [ -z "$ONLY" ]; then
	wait_window "Projects" "Close the Projects window, then press Command-0."
	ask "Command-0 brings the Projects window back"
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
	do_this "Click Files in the sidebar, then Ports."
	ask "Each shows its name in the bar and «Not built yet» with the milestone that builds it; sidebar items light up on hover"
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
if [ "$ONLY" != m4 ] && [ "$ONLY" != m4-retest ] && [ "$ONLY" != m5 ]; then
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

if [ "$ONLY" != m3 ] && [ "$ONLY" != m4-retest ] && [ "$ONLY" != m5 ]; then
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
	TMP=$(mktemp -d)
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

echo "== Quit after the last window"
do_this "Close every Lookout window."
ask "All windows are closed"
check "the app quit" 'wait_for_quit'

echo "Highest memory: $PEAK_MB MB, at: $PEAK_AT" | tee -a "$RESULTS"
echo
if [ "$FAILED" -eq 0 ]; then
	echo "All passed. Results are in $RESULTS"
else
	echo "$FAILED failed. Results are in $RESULTS"
	exit 1
fi
