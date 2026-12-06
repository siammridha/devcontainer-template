#!/bin/bash
# Must run on macOS's bash 3.2: no associative arrays, mapfile or ${var,,}.
set -o pipefail

usage() {
	echo "usage: $0 [--skip-idle] <project-folder>..."
	echo "Runs the Lookout gate before M0. See gate-m0/README.md."
}

SKIP_IDLE=0
PROJECTS=()
for arg in "$@"; do
	case "$arg" in
		--skip-idle) SKIP_IDLE=1 ;;
		-h|--help) usage; exit 0 ;;
		*)
			p=$(cd "$arg" 2>/dev/null && pwd) || { echo "not a folder: $arg"; exit 1; }
			PROJECTS+=("$p")
			;;
	esac
done

HERE="$(cd "$(dirname "$0")" && pwd)"
FIX="$HERE/fixture"
LOGS="$HERE/gate-logs"
RESULTS="$HERE/results.txt"

rm -rf "$FIX/.gate" "$LOGS"
mkdir -p "$LOGS"
sed 's/"18080:8080"/"18081:8080"/' "$FIX/.devcontainer/devcontainer.json" > "$FIX/.devcontainer/override.json"
: > "$RESULTS"

record() { printf '[%s] %s. %s\n' "$2" "$1" "$3" | tee -a "$RESULTS"; }
note() { printf '%s\n' "$*" | sed 's/^/      /' | tee -a "$RESULTS"; }
fexec() { devcontainer exec --workspace-folder "$FIX" "$@" 2>>"$LOGS/exec.err"; }
json_field() { printf '%s' "$1" | grep -o "\"$2\" *: *\"[^\"]*\"" | head -1 | sed 's/.*"\([^"]*\)"$/\1/'; }
container_id() { json_field "$1" containerId; }
contains() { case "$1" in *"$2"*) return 0 ;; *) return 1 ;; esac; }

config_kind() {
	local f
	for f in "$1/.devcontainer/devcontainer.json" "$1/.devcontainer.json"; do
		[ -f "$f" ] || continue
		if grep -q '"dockerComposeFile"' "$f"; then echo "Docker Compose"
		elif grep -Eqi '"dockerfile"' "$f"; then echo "Dockerfile"
		elif grep -q '"image"' "$f"; then echo "image"
		else echo "unknown"; fi
		return
	done
	echo "no devcontainer.json"
}

check_image_label() {
	local d=$1 name=$2 id=$3 image img_label ctr_label want got
	image=$(docker inspect --format '{{.Config.Image}}' "$id" 2>/dev/null)
	img_label=$(docker image inspect --format '{{index .Config.Labels "devcontainer.metadata"}}' "$image" 2>/dev/null)
	ctr_label=$(docker inspect --format '{{index .Config.Labels "devcontainer.metadata"}}' "$id" 2>/dev/null)
	printf '%s\n' "$img_label" >"$LOGS/label-image-$name.json"
	printf '%s\n' "$ctr_label" >"$LOGS/label-container-$name.json"
	if [ -z "$img_label" ] || [ "$img_label" = "<no value>" ]; then
		record 8 SKIP "image label: $name's image ${image:-?} has no devcontainer.metadata label"
		return
	fi
	want=$(printf '%s' "$img_label" | grep -o '"remoteUser": *"[^"]*"' | head -1 | sed 's/.*"\([^"]*\)"$/\1/')
	got=$(devcontainer exec --workspace-folder "$d" id -un 2>/dev/null | tail -1)
	if [ -z "$want" ]; then
		record 8 MANUAL "image label: $name's image has a devcontainer.metadata label with no remoteUser; compare the two label logs"
	elif [ "$got" = "$want" ]; then
		record 8 PASS "image label: $name runs as '$got', the remoteUser from its image label"
	else
		record 8 FAIL "image label: $name runs as '$got', but its image label sets remoteUser '$want'"
	fi
	note "image $image; labels saved to label-image-$name.json and label-container-$name.json"
}

echo "Lookout gate before M0 - $(date)" | tee -a "$RESULTS"
echo | tee -a "$RESULTS"

# 1
if ver=$(devcontainer --version 2>&1); then
	dc_file=$(readlink -f "$(command -v devcontainer)")
	if head -1 "$dc_file" | grep -q node; then
		record 1 PASS "official devcontainer CLI $ver runs on node $(node --version 2>&1)"
	else
		record 1 FAIL "devcontainer $ver at $dc_file is not the official Node.js CLI; uninstall devcontainer-rs"
	fi
	note "devcontainer is at $(command -v devcontainer) -> $dc_file"
else
	record 1 FAIL "devcontainer --version failed: $ver"
fi

# 2
dk=$(command -v docker)
problems=""
[ "$dk" = "$HOME/.kiri/bin/docker" ] || problems="docker on PATH is '${dk:-none}', not ~/.kiri/bin/docker. "
[ -d /Applications/Docker.app ] && problems="${problems}Docker Desktop is installed. "
docker info >/dev/null 2>&1 || problems="${problems}docker info failed. "
if [ -z "$problems" ]; then
	record 2 PASS "docker is Kiri's ~/.kiri/bin/docker and no Docker Desktop is installed"
	note "the devcontainer CLI using it is shown by the fixture 'up' in check 5"
else
	record 2 FAIL "$problems"
fi

# 3
if out=$(kiri engine status --json 2>&1) && contains "$out" "{"; then
	record 3 PASS "kiri engine status --json returned JSON"
else
	record 3 FAIL "kiri engine status --json did not return JSON"
fi
note "$out"

# 4
for d in "$FIX" ${PROJECTS[@]+"${PROJECTS[@]}"}; do
	name=$(basename "$d")
	if devcontainer read-configuration --workspace-folder "$d" >"$LOGS/read-config-$name.json" 2>&1; then
		record 4 PASS "read-configuration: $name"
	else
		record 4 FAIL "read-configuration: $name (see $LOGS/read-config-$name.json)"
	fi
done

# 5, real projects
project_ids=()
for d in ${PROJECTS[@]+"${PROJECTS[@]}"}; do
	name=$(basename "$d")
	kind=$(config_kind "$d")
	if out=$(devcontainer up --workspace-folder "$d" 2>"$LOGS/up-$name.err"); then
		printf '%s\n' "$out" >"$LOGS/up-$name.out"
		record 5 PASS "up: $name ($kind)"
		note "$(devcontainer exec --workspace-folder "$d" sh -c 'echo "user=$(id -un) CARGO_TARGET_DIR=$CARGO_TARGET_DIR gitconfig=$(test -f ~/.gitconfig && echo mounted || echo missing) abduco=$(command -v abduco || echo missing)"' 2>&1 | tail -1)"
		project_ids+=("$(container_id "$out")")
		check_image_label "$d" "$name" "$(container_id "$out")"
	else
		printf '%s\n' "$out" >"$LOGS/up-$name.out"
		record 5 FAIL "up: $name ($kind) (see $LOGS/up-$name.err)"
	fi
done

# 5, fixture
fixture_out=$(devcontainer up --workspace-folder "$FIX" 2>"$LOGS/up-fixture.err")
fixture_rc=$?
printf '%s\n' "$fixture_out" >"$LOGS/up-fixture.out"
cid=$(container_id "$fixture_out")
# Inside a git repo the CLI mounts the repo root, so the path in the container isn't /workspaces/fixture.
REMOTE_FIX=$(json_field "$fixture_out" remoteWorkspaceFolder)
label_id=$(docker ps -q --filter "label=devcontainer.local_folder=$FIX" | head -1)
[ -n "$cid" ] || cid=$label_id

if [ $fixture_rc -ne 0 ] || [ -z "$cid" ]; then
	record 5 FAIL "up: gate fixture (Dockerfile + Feature) (see $LOGS/up-fixture.err)"
	for n in 6 7 8 9 10 11 12 13; do record $n SKIP "needs the gate fixture, which did not start"; done
else
	record 5 PASS "up: gate fixture (Dockerfile + Feature)"

	# 6
	if feature_user=$(fexec getent passwd gatefeature | tail -1) && contains "$feature_user" "gatefeature:x:1500"; then
		record 6 PASS "common-utils Feature from ghcr.io installed and created user gatefeature"
	else
		record 6 FAIL "common-utils Feature from ghcr.io did not create user gatefeature with UID 1500"
	fi
	note "got: '${feature_user}'"

	# 7
	for _ in 1 2 3 4 5 6 7 8 9 10; do
		[ "$(wc -l <"$FIX/.gate/hooks.log" 2>/dev/null)" -ge 3 ] 2>/dev/null && break
		sleep 1
	done
	hooks=$(tr '\n' ' ' <"$FIX/.gate/hooks.log" 2>/dev/null)
	if [ "$hooks" = "onCreate postCreate postStart " ]; then
		record 7 PASS "hooks ran in order: $hooks"
	else
		record 7 FAIL "hooks ran as: '${hooks}', expected 'onCreate postCreate postStart'"
	fi

	# 8
	got=$(fexec sh -c 'echo "$(id -un) $CARGO_TARGET_DIR $(test -f ~/.gitconfig && echo gitconfig) $GATE_CONTAINER_ENV $GATE_REMOTE_ENV $(cat /gate-mount/marker)"' | tail -1)
	want="vscode /home/vscode/cargo-target gitconfig c1 r1 marker"
	uid_in=$(fexec id -u | tail -1)
	owner=$(stat -f %u "$FIX/.gate/hooks.log" 2>/dev/null)
	# The CLI applies updateRemoteUserUID only on Linux hosts, so on macOS only the file owner must match.
	if [ "$got" = "$want" ] && [ "$owner" = "$(id -u)" ]; then
		record 8 PASS "label merge, containerEnv, remoteEnv, remoteUser, mount and file owner are right"
	else
		record 8 FAIL "env/user/mount check failed"
	fi
	note "label user, label env, label mount, containerEnv, remoteEnv, mount: got '$got', want '$want'"
	note "container uid $uid_in, Mac uid $(id -u), owner of a file the container wrote: $owner"

	# 11
	if [ -n "$label_id" ] && contains "$cid" "$label_id"; then
		record 11 PASS "container has the devcontainer.local_folder label"
	else
		record 11 FAIL "no container found by label devcontainer.local_folder=$FIX"
	fi

	# 10
	fexec abduco -n gate-idle sh -c "id -un > $REMOTE_FIX/.gate/abduco-env; echo \"\$GATE_REMOTE_ENV\" >> $REMOTE_FIX/.gate/abduco-env; exec cat" >/dev/null
	fexec abduco -n gate-http sh -c "cd /tmp && exec python3 -m http.server 8080" >/dev/null
	sleep 2
	abduco_env=$(tr '\n' ' ' <"$FIX/.gate/abduco-env" 2>/dev/null)
	sessions=$(fexec abduco)
	if [ "$abduco_env" = "vscode r1 " ] && contains "$sessions" gate-idle && contains "$sessions" gate-http; then
		record 10 PASS "exec started abduco sessions as vscode with remoteEnv"
	else
		record 10 FAIL "abduco via exec: env '${abduco_env}', sessions:"
		note "$sessions"
	fi

	# 13
	if command -v swift >/dev/null 2>&1; then
		ev=$(swift "$HERE/fsevents-watch.swift" "$FIX/.gate" docker exec "$cid" touch "$REMOTE_FIX/.gate/event-test" 2>&1 | tail -1)
		secs=$(printf '%s' "$ev" | sed -n 's/^event after \([0-9.]*\) s$/\1/p')
		if [ -n "$secs" ] && awk "BEGIN { exit !($secs <= 2.0) }"; then
			record 13 PASS "container edit reached macOS file events: $ev"
		else
			record 13 FAIL "container edit and macOS file events: $ev"
		fi
		note "the time includes starting docker exec, so the real delay is a bit shorter"
	else
		record 13 FAIL "swift not found; install the Xcode Command Line Tools and run again"
	fi

	# 12
	# The server is checked from inside the container, so check 9's port publishing doesn't affect this check.
	server_up() { fexec wget -q -T 5 -O /dev/null http://localhost:8080/ && echo up || echo down; }
	before=$(server_up)
	if [ $SKIP_IDLE -eq 1 ]; then
		record 12 SKIP "--skip-idle given"
	else
		echo "Waiting 10 minutes with the container idle (check 12). Leave it alone."
		sleep 600
		t0=$(date +%s)
		idle_sessions=$(fexec abduco)
		after=$(server_up)
		took=$(( $(date +%s) - t0 ))
		if [ "$before" = up ] && [ "$after" = up ] && contains "$idle_sessions" gate-idle && contains "$idle_sessions" gate-http && [ $took -le 5 ]; then
			record 12 PASS "after 10 idle minutes the dev server and the waiting session still respond (${took}s)"
		else
			record 12 FAIL "after 10 idle minutes: server before $before, after $after, ${took}s, sessions:"
			note "$idle_sessions"
		fi
	fi
	note "also check by hand: Claude Code waiting for input in a real project (see README)"

	# 9
	if out=$(devcontainer up --workspace-folder "$FIX" --override-config "$FIX/.devcontainer/override.json" --remove-existing-container 2>"$LOGS/up-override.err"); then
		printf '%s\n' "$out" >"$LOGS/up-override.out"
		new=$(container_id "$out")
		[ -n "$new" ] || new=$(docker ps -q --filter "label=devcontainer.local_folder=$FIX" | head -1)
		port=$(docker port "$new" 8080 2>&1)
		old_left=$(docker ps -aq --filter "id=$cid")
		if contains "$port" 18081 && [ -z "$old_left" ] && ! contains "$new" "$cid" && ! contains "$cid" "$new"; then
			record 9 PASS "--override-config moved port 8080 to 18081 and --remove-existing-container made a new container"
		else
			record 9 FAIL "port 8080 maps to '$port'; old container left: '${old_left:-none}'"
		fi
		cid=$new
	else
		printf '%s\n' "$out" >"$LOGS/up-override.out"
		record 9 FAIL "up --override-config --remove-existing-container failed (see $LOGS/up-override.err)"
	fi

	docker rm -f "$cid" >/dev/null 2>&1
fi

record 14 MANUAL "use your busiest dev server through Kiri's published ports (see README)"

echo | tee -a "$RESULTS"
for s in PASS FAIL SKIP MANUAL; do
	printf '%s: %s\n' "$s" "$(grep -c "^\[$s\]" "$RESULTS")"
done | tee -a "$RESULTS"
echo
echo "Results: $RESULTS"
echo "Logs:    $LOGS"
[ ${#project_ids[@]} -gt 0 ] && docker stop "${project_ids[@]}" >/dev/null 2>&1
echo "Your project containers were stopped. The gate fixture container was removed."
