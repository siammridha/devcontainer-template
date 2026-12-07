#!/bin/sh
# Run on the Mac after lookout/vm-build.sh: lookout/test-on-mac.sh, or lookout/test-on-mac.sh m3 (or m4) for only those checks
set -u

HERE=$(cd "$(dirname "$0")" && pwd)
APP="$HERE/build/Lookout.app"
FIX=$(cd "$HERE/../gate-m0/fixture" && pwd)
RESULTS="$HERE/build/results.txt"
FAILED=0
ONLY=${1:-}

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
export PATH="$HOME/.kiri/bin:$PATH"
has_session() {
	devcontainer exec --workspace-folder "$FIX" abduco 2>/dev/null | awk -F'\t' '{print $NF}' | grep -qx "$1"
}

echo "== M1 smoke checks"
open "$APP"
sleep 3
check "the app is running" '[ -n "$(app_pid)" ]'
do_this "If fixture is not in the Projects window, add $FIX with Open Project…. Double-click fixture and wait for the state."
ask "The fixture window shows the green dot and a line like \"container 3f2a1b9\" (click Start if it is stopped)"
if [ -z "$ONLY" ]; then
	do_this "Close the Projects window, then press Command-0."
	ask "Command-0 brings the Projects window back"
	do_this "Click the fixture window, then click the Lookout icon in the Dock."
	ask "The Projects window comes to the front even though the fixture window was open"
	ask "The Projects window is about twice as tall as before, and the fixture window can only be resized up and down, not sideways"
	ask "The Lookout menu has Change Project List Location…"
	ask "Kiri: skip this unless you want to stop Kiri; if you do, the line says \"Kiri is not running\" and Start Kiri brings it back"

	echo "== M1 look (compare with LOOKOUT_DEMO.html)"
	ask "The Dock icon is the demo's binoculars on a purple-to-pink rounded square"
	ask "Every window has a dark gray title bar with a thin line under it"
	ask "The Projects window shows the binoculars icon, bold \"Lookout\" and a gray line under it, with no table or column headers"
	ask "Each project row has a colored dot, the bold name, the folder in gray mono with ~ for your home folder, Open and a ⋯ button; the row lights up on hover"
	do_this "Click ⋯ on a project row."
	ask "A menu with Remove and a trash icon opens under the ⋯ button (press Escape to close it)"
	ask "The bottom of the Projects window has a line on top and Open Project… on the right"
	ask "The fixture window is narrow and tall like the demo; its title bar and sidebar are frosted glass (the desktop shows through blurred), with a thin line next to the sidebar and Sessions selected in blue"
	ask "The sidebar top shows the round status dot, the bold name, Rebuild and Start/Stop as gray icons that light up on hover, and the gray mono status line; the sidebar icons are clearly sized, not tiny, and evenly spaced"
	do_this "Click Files in the sidebar, then Ports."
	ask "Each shows its name in the bar and \"Not built yet\" with the milestone that builds it; sidebar items light up on hover"
	do_this "Click Sessions in the sidebar again, then click the sidebar button at the left of the Sessions bar."
	ask "The sidebar becomes a narrow frosted rail: a box icon with the status dot, a short line, then the six view icons with Sessions in blue and a + under Sessions while the container runs"
	do_this "Click Tasks in the rail, then the box icon at the top of the rail."
	ask "Tasks showed with the rail still there, and the box icon brought the full sidebar back with Tasks selected"
	do_this "Click Sessions in the sidebar."

	echo "== Tasks"
	do_this "Click Tasks in the sidebar. Open LOOKOUT_DEMO.html next to it and click Tasks there too."
	ask "The bar with \"Tasks\" is at the top of the pane with a thin line under it, and the list starts right under it"
	ask "The Tasks view shows claude, server, ticker and check with their icons, gray commands, a gray stopped tag and a blue Start button with a play icon"
	ask "The rows match the demo: icon in a dark rounded square, bold name with the tag after it, the command under it in mono, the button on the right, a line between rows, and the gray note under the list"
	do_this "Click Start ▶ on ticker."
	ask "ticker turns to a green running tag, a green dot shows on its icon, and its button says Open"
	check "the ticker session runs in the container" 'has_session ticker'
	do_this "Click Open on ticker."
	ask "A window \"fixture: ticker — abduco — while true; do date; sleep 5; done\" opens and prints the date every 5 seconds"
	ask "The terminal is black with the terminal's default text color (Claude Code is not tinted) in SF Mono, a small black margin around the text, and lines spaced like the demo terminal"
	do_this "Close the ticker window."
	check "the ticker session still runs after its window closed" 'has_session ticker'
	do_this "Click Open on ticker again."
	ask "The window opens again and keeps printing dates"
	do_this "Click Start ▶ on check and wait 5 seconds, then press Command-R in the fixture window."
	ask "check shows a red exited tag, a red dot on its icon and Start again"
	do_this "Click Start on check, wait 5 seconds, then press Command-R."
	ask "check ran again and shows exited again, with no error"

	echo "== Claude"
	do_this "Click Open on claude (Start ▶ first if it says stopped, then Open). Type a short message, select some of the reply and press Command-C, then paste it somewhere."
	ask "Claude runs in the window with colors (not plain white text), typing works and the copied text pastes"
	do_this "Close the Claude window."
	check "the claude session still runs after its window closed" 'has_session claude'

	echo "== Sessions"
	do_this "Click Sessions in the sidebar."
	ask "The Sessions bar is at the top with + New terminal on its right"
	ask "Sessions lists claude, ticker and check with icons; ticker says open (green), claude says detached (gray), check says exited (red); each row has Open or Show and an ×"
	ask "Moving the mouse over Open turns its border blue; over × the × gets a light gray square"
	do_this "Click + New terminal."
	ask "A window \"fixture: shell-1 — abduco — \$SHELL -l\" opens with a shell prompt, a bit right and down from the last terminal window, and typing works"
	ask "The shell-1 row says \$SHELL -l as its command"
	do_this "Click Show on ticker in the Sessions view."
	ask "The open ticker window came to the front, and no second one opened"
fi

git_children() {
	ps -ax -o ppid=,comm= | awk -v p="$1" '$1 == p && $2 ~ /git$/'
}
if [ "$ONLY" != m4 ]; then
echo "== M3 Changes and Files"
do_this "Click Changes in the sidebar of the fixture window."
ask "Changes says No changes / Working tree matches HEAD. (or lists files you already changed in gate-m0/fixture)"
devcontainer exec --workspace-folder "$FIX" sh -c 'printf "one\ntwo\nthree\n" >m3-new.ts && echo changed >>mount/marker && mkdir -p m3-ignored && printf "*\n" >m3-ignored/.gitignore && echo x >m3-ignored/out.bin' >/dev/null
do_this "Click the fixture window."
ask "Changes shows mount/marker with M in tan and m3-new.ts with U in green, both with green +n counts and a file icon, and nothing from m3-ignored (made from the container while Lookout was behind)"
echo "git diff --numstat for comparison:" | tee -a "$RESULTS"
git -C "$FIX" diff --numstat -- . | tee -a "$RESULTS"
ask "The +n and −n numbers match the git output above (m3-new.ts is new, so +3)"
mv "$FIX/.devcontainer/devcontainer-lock.json" "$FIX/.devcontainer/devcontainer-lock.json.m3"
do_this "Click the fixture window."
ask "devcontainer-lock.json shows D in red with its name struck through (made on the Mac); devcontainer-lock.json.m3 shows as U"
do_this "Keep the fixture window in front. In another window run: echo x >>$FIX/m3-new.ts"
ask "Within about two seconds the m3-new.ts count goes up by one while the fixture window stays in front"
ask "The sidebar Changes item shows a gray count badge, Sessions shows one when sessions run, and Tasks shows 4 (each badge is hidden at 0)"
do_this "Click Files in the sidebar."
ask "Files shows a tree with every folder closed, folders first with VS Code's thin right chevrons: .devcontainer with a green name and green dot on the right, m3-ignored with a gray name, gray folder icon and no dot, mount with a tan name, tan folder icon and tan dot; then m3-new.ts in green with a blue TS icon"
do_this "Click the .devcontainer folder row."
ask "The folder opened (the chevron points down, as in VS Code) and shows its files one level in, each with a colored file icon; devcontainer-lock.json is there, struck through in red"
do_this "Click the m3-ignored folder row."
ask "m3-ignored opened and shows .gitignore and out.bin with gray names and no letters"
do_this "Click the .devcontainer folder row again."
ask "The folder closed and its files are hidden"
do_this "Click m3-new.ts."
ask "A diff window for m3-new.ts opens; close it. In the fixture window the row is dark blue (selected), and stays that way after you hover other rows"
do_this "Click the sidebar button at the left of the Files bar to show the rail."
ask "The rail's Changes icon has an amber badge with dark text, Sessions a gray badge when sessions run, Tasks a gray badge with the tasks not started; hovering Sessions says Sessions (n)"
do_this "Click the box icon at the top of the rail to bring the sidebar back, click Sessions, then press Command-1."
ask "Command-1 showed the Changes view"
mv "$FIX/.devcontainer/devcontainer-lock.json.m3" "$FIX/.devcontainer/devcontainer-lock.json"
rm -rf "$FIX/m3-new.ts" "$FIX/m3-ignored"
git -C "$FIX" checkout -q -- mount/marker
do_this "Click the fixture window."
ask "Changes says No changes, and the badges on Changes are gone"
do_this "Click Files, click another app so Lookout is not in front, and keep your hands off for 30 seconds."
pid=$(app_pid)
sample=$(top -l 3 -s 10 -pid "$pid" -stats cpu,idlew | tail -1)
echo "top: $sample" | tee -a "$RESULTS"
check "idle CPU is 0.0% with the Files view open" '[ "$(echo "$sample" | awk "{print \$1}")" = 0.0 ]'
check "no idle wakeups with the Files view open" '[ "$(echo "$sample" | awk "{print \$2}")" = 0 ]'
check "no git runs while nothing changes" '[ -z "$(git_children "$pid")" ]'
fi

if [ "$ONLY" != m3 ]; then
	echo "== M4 File and diff windows"
	devcontainer exec --workspace-folder "$FIX" sh -c 'printf "fn main() {\n    // hi\n    let n = 3;\n}\n" >m4-new.rs && echo changed >>mount/marker' >/dev/null
	mv "$FIX/.devcontainer/devcontainer-lock.json" "$FIX/.devcontainer/devcontainer-lock.json.m4"
	do_this "Click the fixture window, click Changes, then click mount/marker."
	ask "A window \"marker — fixture · working tree\" opens in the middle of the screen with a tan M at the right of its title bar; its bar shows mount/marker, HEAD → working tree, the Inline / Side by side switch with Inline selected, and Open file"
	ask "The whole file shows on a near-black background in SF Mono: old and new line numbers in gray, and the added last line on dark green with a green +"
	do_this "Click Side by side."
	ask "Side by side is selected; the old file is on the left and the new on the right with a thin line between, and the left side next to the added line is hatched with diagonal stripes"
	do_this "Click Inline, then click the fixture window and click m4-new.rs in Changes."
	ask "A second diff window opens 30 pt right and down from the first; every line is added, fn and let are purple, main blue, 3 orange, and the comment gray italic"
	do_this "Click Open file."
	ask "A window \"m4-new.rs — fixture · viewer\" opens a further 30 pt right and down, with a green bar at the left of every line, line numbers and syntax colors, and no switch"
	do_this "Click the fixture window, then click devcontainer-lock.json in Changes."
	ask "Its diff shows every line removed on dark red with a red −, and there is no Open file button"
	do_this "Click Side by side in that window."
	ask "The right side is hatched all the way down"
	do_this "Click Files in the fixture window, open .devcontainer and click devcontainer.json."
	ask "A file window \"devcontainer.json — fixture · viewer\" opens with keys in blue, strings in green and no change bars"
	do_this "In that window, drag from the middle of one line to the middle of a line further down."
	ask "The pointer is an I-beam over the code, and the text from where you started to where you stopped shows on blue, across the lines"
	do_this "Press Cmd+C and paste into any text editor."
	ask "The pasted text is exactly the part you selected"
	do_this "Double-click a word, then triple-click a line, then press Cmd+A."
	ask "Double-click selected the word, triple-click the whole line, and Cmd+A every line"
	do_this "Click the m4-new.rs diff window, click Side by side, then drag down across a few lines on the right half."
	ask "Only the right half shows the selection"
	do_this "Click Inline."
	printf '# Notes\n\nSome **bold**, *slant*, `code` and [link](https://example.com).\n\n- item\n' >"$FIX/m4-notes.md"
	{
		echo '<p class="a">before</p>'
		printf '<p title="long">%s</p>\n' "$(printf 'x%.0s' $(seq 15000))"
		echo '<a href="after">after</a>'
	} >"$FIX/m4-page.html"
	do_this "Click the fixture window, click Changes, then click m4-notes.md and m4-page.html."
	ask "In m4-notes.md the heading is bold blue, bold is bold, slant is italic, code is green, the link is blue and the - bullet is purple"
	ask "In m4-page.html the tags are blue, attribute names yellow and strings green, on the lines before and after the 15,000-character line too"
	do_this "Click the fixture window, click Changes, then click mount/marker again."
	ask "The first marker diff window came to the front and no second one opened"
	do_this "Click the marker diff window and keep it in front. The script changes the file from the container in 5 seconds."
	sleep 5
	devcontainer exec --workspace-folder "$FIX" sh -c 'echo more >>mount/marker' >/dev/null
	ask "Within about two seconds a new green line \"more\" showed at the bottom of the marker diff"
	rm "$FIX/m4-new.rs" "$FIX/m4-notes.md" "$FIX/m4-page.html"
	do_this "Click the m4-new.rs viewer window."
	ask "It says File no longer exists / It was deleted from the working tree."
	do_this "Click Tasks in the fixture window."
	ask "The Tasks bar shows Edit tasks.toml on its right"
	do_this "Click Edit tasks.toml."
	ask "tasks.toml opens in a file window, with the table names and keys in blue and the strings in green"

	echo "== M4 memory and idle"
	do_this "Open a second project from the Projects window (any project). Close file and diff windows until three are left. Then click another app so Lookout is not in front, and keep your hands off for 30 seconds."
	ask "Two project windows and three file or diff windows are open"
	pid=$(app_pid)
	sample=$(top -l 3 -s 10 -pid "$pid" -stats cpu,idlew | tail -1)
	echo "top: $sample" | tee -a "$RESULTS"
	check "idle CPU is 0.0% with file windows open" '[ "$(echo "$sample" | awk "{print \$1}")" = 0.0 ]'
	check "no idle wakeups with file windows open" '[ "$(echo "$sample" | awk "{print \$2}")" = 0 ]'
	footprint "$pid" | grep "Footprint:" | tee -a "$RESULTS"
	mb=$(footprint "$pid" | awk '/Footprint:/ { for (i = 1; i < NF; i++) if ($i == "Footprint:") { v = $(i + 1); u = $(i + 2) } } END { if (u == "KB") v /= 1024; if (u == "GB") v *= 1024; print int(v) }')
	check "Lookout uses under 70 MB (${mb} MB)" '[ "$mb" -lt 70 ]'
	do_this "Close every file and diff window."
	ask "All file and diff windows are closed"
	check "no git child process is left" '[ -z "$(git_children "$pid")" ]'
	mv "$FIX/.devcontainer/devcontainer-lock.json.m4" "$FIX/.devcontainer/devcontainer-lock.json"
	git -C "$FIX" checkout -q -- mount/marker
fi
if [ -z "$ONLY" ]; then
	do_this "Click Sessions in the fixture window."

	echo "== Idle with a terminal open"
	do_this "Leave only the shell-1 window and the fixture window open, click another app so Lookout is not in front, and keep your hands off for 30 seconds."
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
	ask "The shell-1 and ticker windows closed by themselves and the list says No sessions"
	for name in shell-1 ticker claude check; do
		check "the $name session is gone" '! has_session $name'
	done
	check "no child processes left, not even finished ones" '[ -z "$(ps -ax -o ppid= | awk -v p="$pid" '"'"'$1 == p'"'"')" ]'
fi

echo "== Quit after the last window"
do_this "Close every Lookout window."
ask "All windows are closed"
check "the app quit" 'wait_for_quit'

echo
if [ "$FAILED" -eq 0 ]; then
	echo "All passed. Results are in $RESULTS"
else
	echo "$FAILED failed. Results are in $RESULTS"
	exit 1
fi
