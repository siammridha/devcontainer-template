#!/bin/sh
# Claude runs this as a Monitor: each time the Mac test run pauses or finishes it prints the results and the objective, which wakes that Claude session.
HERE=$(cd "$(dirname "$0")" && pwd)
STATUS="$HERE/build/status"
last=$(cat "$STATUS" 2>/dev/null)
while true; do
	s=$(cat "$STATUS" 2>/dev/null)
	if [ "$s" != "$last" ]; then
		last=$s
		case "$s" in
		paused:* | finished* | waiting*)
			echo "status: $s"
			grep -E "^FAIL|^SKIP" "$HERE/build/results.txt" | tail -6
			tail -10 "$HERE/build/results.txt"
			cat "$HERE/TEST_FAIL_PROMPT.md"
			;;
		esac
	fi
	sleep 2
done
