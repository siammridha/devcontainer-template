#!/bin/sh
# Claude runs this as a Monitor: each time build/status changes, it prints the status and the results lines added since, which wakes that Claude session.
HERE=$(cd "$(dirname "$0")" && pwd)
STATUS="$HERE/build/status"
RESULTS="$HERE/build/results.txt"
last=$(cat "$STATUS" 2>/dev/null)
last_run=$(echo "$last" | awk '{ print $2 }' | tr -d :)
seen=$(wc -l <"$RESULTS" 2>/dev/null || echo 0)
while true; do
	s=$(cat "$STATUS" 2>/dev/null)
	if [ "$s" != "$last" ]; then
		last=$s
		run=$(echo "$s" | awk '{ print $2 }' | tr -d :)
		n=$(wc -l <"$RESULTS" 2>/dev/null || echo 0)
		# A new run empties the results.
		if [ "$run" != "$last_run" ] || [ "$n" -lt "$seen" ]; then seen=0; fi
		last_run=$run
		echo "status: $s"
		tail -n +$((seen + 1)) "$RESULTS" 2>/dev/null | head -60
		seen=$n
	fi
	sleep 1
done
