# Gate before M0: findings

## Results with the official CLI

Run on Dec 6 2026, on the Mac, with the official Dev Containers CLI 0.92.0,
Node.js v26.14.0 and Kiri 0.3.0. Real project tested: `web_rtc`. Run with
`--skip-idle`.

| # | Check | Result |
| --- | --- | --- |
| 1 | Official CLI runs | PASS |
| 2 | It uses Kiri's `docker` | PASS |
| 3 | `kiri engine status --json` | PASS |
| 4 | `read-configuration` | PASS |
| 5 | `up` for each config kind | PASS (Dockerfile) |
| 6 | Features from ghcr.io install | PASS, user `gatefeature` with UID 1500 and bash |
| 7 | Hooks run in order | PASS |
| 8 | Mounts, env, user, UID | PASS. Image label settings work for the fixture and `web_rtc`. The container UID stays 1000 (expected on macOS, see below) |
| 9 | Port remap and clean rebuild | PASS |
| 10 | `exec` runs abduco as `remoteUser` | PASS |
| 11 | `devcontainer.local_folder` label | PASS |
| 12 | Kiri idle sleep pauses nothing | skipped in this run; passed earlier |
| 13 | File events reach macOS | PASS, 0.03 s |
| 14 | Busiest dev server through Kiri ports | passed earlier |

**Check 8, container UID.** The official CLI applies `updateRemoteUserUID`
only on Linux hosts. VS Code on a Mac does the same, so this matches VS Code.
Files the container writes into the project still show as owned by the Mac
user (501), because Kiri's bind mounts map the owner. devcontainer-rs did
change the UID, which is why the script expected 501.

**A project inside a git repo gets the whole repo mounted.** When the test
project moved into this repo, the official CLI mounted the repo root and put
the project at `/workspaces/dev_container_image/gate-m0/fixture`. Lookout must
take the container path from `remoteWorkspaceFolder` in `devcontainer up`'s
output, not build it from the folder name. Checks 10 and 13 failed once
because the script still used `/workspaces/fixture`; fixed.

**abduco is missing in `web_rtc`.** Lookout runs commands in abduco sessions,
so every project container needs it. devbase doesn't include it; only the gate
fixture adds it.

## Results with devcontainer-rs

Runs on Dec 5 2026, on the Mac, with devcontainer-rs 0.0.66 and Kiri 0.3.0
(arm64, no Node.js, no Docker Desktop). Real project tested: `web_rtc`
(Dockerfile on top of devbase). Last run: `--skip-idle`.

| # | Check | Result |
| --- | --- | --- |
| 1 | devcontainer-rs runs with no Node.js | PASS |
| 2 | It uses Kiri's `docker` | PASS |
| 3 | `kiri engine status --json` | PASS |
| 4 | `read-configuration` | PASS |
| 5 | `up` for each config kind | PASS (Dockerfile; no project uses image-only or Compose) |
| 6 | Features from ghcr.io install | FAIL, Feature installs but its `userUid` option didn't apply |
| 7 | Hooks run in order | PASS |
| 8 | Mounts, env, user, UID | FAIL, image label ignored |
| 9 | Port remap and clean rebuild | FAIL, `appPort` ignored |
| 10 | `exec` runs abduco as `remoteUser` | FAIL, runs as root (image label ignored) |
| 11 | `devcontainer.local_folder` label | PASS |
| 12 | Kiri idle sleep pauses nothing | PASS (seen by the user; the script's own check had a bug, now fixed) |
| 13 | File events reach macOS | PASS, 0.03 to 0.04 s |
| 14 | Busiest dev server through Kiri ports | PASS (the user uses it daily through Kiri, from VS Code) |
| 15 | `*.kiri.local` domains | dropped by the user, not needed |

## Gaps in devcontainer-rs

**1. It ignores the image's `devcontainer.metadata` label.**
devbase keeps the shared settings in that label: `remoteUser vscode`,
`remoteEnv` tokens, `containerEnv` (`CARGO_TARGET_DIR`), and mounts
(`~/.gitconfig`, cargo and Claude volumes). VS Code and the official CLI merge
the label under `devcontainer.json`. devcontainer-rs doesn't:

- `up` inspects the image only for `.Config.Env` and `.Config.User`.
- It writes a new container label built from `devcontainer.json` alone. For
  web_rtc that is `[{"workspaceFolder":"/workspaces/web_rtc"}]`.
- Result: the container runs as `root`, `CARGO_TARGET_DIR` is empty,
  `~/.gitconfig` is not mounted.

Settings written in `devcontainer.json` itself work: `containerEnv`,
`remoteEnv` and bind mounts all passed.

**2. It ignores `appPort`.** The source has no `appPort` handling and never
passes `-p` to `docker run`. No port reaches the Mac. Your projects use it
(`simple_rtc` has `appPort: "3000:3000"`).

**3. Check 6: the Feature installs, but the user has the wrong UID.**
A separate diagnosis script (since removed) showed:

- The Feature step is in the image's build history. devcontainer-rs passed the
  options as env vars: `USERNAME=gatefeature USERUID=1500 USERGID=1500`.
- User `gatefeature` exists in the image and the container, so the Feature ran.
- But the user is `gatefeature:x:1001:1001::/home/gatefeature:/bin/ash`. The
  config asked for UID 1500, and the Feature's current script (v2.7.2 on
  GitHub) would create it with UID 1500 and `/bin/bash`. The gate looks for
  UID 1500, so it reports a failure.
- Cause not found yet. UID 1001 and `/bin/ash` look like Alpine's own
  `adduser` was used, not the script's `useradd`. Possibly a different
  version of the Feature was downloaded.
- The Feature is not added to the container's `devcontainer.metadata` label.
- None of the projects in `projects/` lists any Feature in its
  `devcontainer.json`, so Features that depend on other Features don't need
  testing. devbase's own Features are baked into the image when it is built.

**4. `forwardPorts` doesn't forward anything either.** devcontainer-rs only
merges it into the `read-configuration` output. The official CLI doesn't
forward it either; VS Code does that itself.

**Newer version.** devcontainer-rs 0.1.5 came out on Dec 5 2026. Its changes
since 0.0.66 don't touch the image label or `appPort`. One fix, "run feature
installers as root and restore the base image user", may be related to the
UID in check 6.

## What works well

- Kiri: `docker` from `~/.kiri/bin`, status JSON, container labels, and file
  events (0.03 s, well under the 2 s limit).
- devcontainer-rs: config reading, Dockerfile builds, hooks in order, settings
  from `devcontainer.json`, and files written by the container are owned by the
  Mac user (UID 501).

## Other findings

- Kiri's socket is `~/.kiri/run/docker.sock`, not `/var/run/docker.sock`.
- devcontainer-rs runs only while a command runs. `devcontainer exec` waits for
  its `docker exec` child, so it stays open while a terminal is attached to an
  abduco session.
- Attaching can use plain `docker exec -it -u vscode <container> abduco -a
  <name>`. Creating a session still needs `devcontainer exec`, because it sets
  `remoteEnv`.
- Moving the tokens from `remoteEnv` to `containerEnv` would make plain
  `docker exec` enough everywhere, but `docker inspect` would show the tokens.

## Decision

Dec 6 2026: v1 uses the official Dev Containers CLI (Node.js) instead of
devcontainer-rs. The checks that depend on the CLI were run again with it the
same day; results are at the top.
