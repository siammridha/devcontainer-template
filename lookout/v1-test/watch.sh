#!/bin/sh
# Claude runs this as a Monitor: each time the v1 test run pauses or finishes it prints the results and the objective, which wakes that Claude session.
V1=$(cd "$(dirname "$0")" && pwd)
STATUS="$V1/build/status"
last=$(cat "$STATUS" 2>/dev/null)
while true; do
	s=$(cat "$STATUS" 2>/dev/null)
	if [ "$s" != "$last" ]; then
		last=$s
		case "$s" in
		paused:* | finished* | waiting*)
			echo "v1 status: $s"
			grep -E "^FAIL|^SKIP" "$V1/build/results.txt" | tail -6
			tail -10 "$V1/build/results.txt"
			cat "$V1/../MEMORY_PROMPT.md"
			;;
		esac
	fi
	sleep 2
done
