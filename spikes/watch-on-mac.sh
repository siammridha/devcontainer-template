#!/bin/sh
# Run once on the Mac: spikes/watch-on-mac.sh. It does what Claude writes in build/verdict:
#   build  builds liquid-glass in the Tart VM, then runs a fresh copy of mac-steps.sh
#   rerun  runs a fresh copy of mac-steps.sh with the last build
#   stop   ends, leaving the app open
#   done   ends and closes the app
# A verdict written during a run stops that run first. Ctrl-C ends it too.
set -u

HERE=$(cd "$(dirname "$0")" && pwd)
B="$HERE/build"
STATUS="$B/status"
VERDICT="$B/verdict"
RESULTS="$B/results.txt"
BIN="$HERE/bin/liquid-glass"
mkdir -p "$B"
child=
stop_run() {
	[ -n "$child" ] || return 0
	kill "$child" 2>/dev/null
	i=0
	while kill -0 "$child" 2>/dev/null && [ $i -lt 10 ]; do sleep 1; i=$((i + 1)); done
	kill -KILL "$child" 2>/dev/null
}
trap 'stop_run; rm -f "$STATUS"; exit 130' INT TERM

next_verdict() {
	while [ ! -e "$VERDICT" ]; do sleep 1; done
	verdict=$(cat "$VERDICT")
	rm -f "$VERDICT"
}
# Starts over from the file on disk with the next verdict, so edits to this loop take effect too.
again() {
	next_verdict
	SPIKE_RUN=$run SPIKE_VERDICT=$verdict exec sh "$HERE/watch-on-mac.sh"
}

run=${SPIKE_RUN:-0}
verdict=${SPIKE_VERDICT:-}
if [ -z "$verdict" ]; then
	echo "waiting $run" >"$STATUS"
	echo "Waiting for Claude's verdict…"
	next_verdict
fi
echo "Claude: $verdict"
case $verdict in
done)
	pkill -x liquid-glass 2>/dev/null
	rm -f "$STATUS"
	exit 0
	;;
stop)
	rm -f "$STATUS"
	exit 0
	;;
build | rerun) ;;
*)
	echo "waiting $run (unknown verdict: $verdict)" >"$STATUS"
	again
	;;
esac

run=$((run + 1))
: >"$RESULTS"
pkill -x liquid-glass 2>/dev/null
i=0
while pgrep -x liquid-glass >/dev/null && [ $i -lt 20 ]; do sleep 0.5; i=$((i + 1)); done

if [ "$verdict" = build ]; then
	echo "building $run" >"$STATUS"
	echo "Run $run: building liquid-glass (log in spikes/build/build.log)…"
	if ! VM_HOST="$(tart ip rtc-build)" sh "$HERE/vm-build.sh" >"$B/build.log" 2>&1; then
		{
			echo "FAIL  vm-build.sh (see spikes/build/build.log)"
			tail -20 "$B/build.log"
		} | tee "$RESULTS"
		echo "finished $run failed" >"$STATUS"
		again
	fi
elif [ ! -x "$BIN" ]; then
	echo "FAIL  there is no build yet; the verdict build makes one" | tee "$RESULTS"
	echo "finished $run failed" >"$STATUS"
	again
fi

# The run is a copy, so Claude can edit mac-steps.sh while it runs.
cp "$HERE/mac-steps.sh" "$B/steps-run.sh"
SPIKE_HERE="$HERE" SPIKE_RUN_NO=$run sh "$B/steps-run.sh" &
child=$!
while kill -0 "$child" 2>/dev/null && [ ! -e "$VERDICT" ]; do sleep 1; done
if kill -0 "$child" 2>/dev/null; then
	echo "Claude stopped run $run."
	stop_run
	echo "stopped $run" >"$STATUS"
else
	if wait "$child"; then result=passed; else result=failed; fi
	echo "finished $run $result" >"$STATUS"
	echo "Run $run $result. Waiting for Claude's verdict…"
fi
again
