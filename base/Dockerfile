# syntax=docker/dockerfile:1
# The shared "devbase" image every project's devcontainer builds FROM. It holds
# everything the projects have in common, so Docker stores it once instead of
# once per project; each project's own Dockerfile adds only its extras. The
# devcontainer.metadata label near the end holds the shared dev container
# settings (mounts, env vars, extensions).
#
# Built on the Mac by release-devbase.sh and published as
# ghcr.io/siammridha/devbase:latest. To pick up a
# new release, run "Rebuild Container" in each project (with the "pull"
# option, or after `docker pull ghcr.io/siammridha/devbase:latest`).

FROM mcr.microsoft.com/devcontainers/base:alpine AS base

# Toolchain deps the base image lacks: a C linker for rustc, plus pkg-config /
# OpenSSL headers commonly needed by Rust crates.
RUN apk add --no-cache build-base pkgconf openssl-dev abduco

ENV CARGO_HOME=/usr/local/cargo \
    RUSTUP_HOME=/usr/local/rustup \
    PATH=/usr/local/cargo/bin:$PATH
RUN curl -fsSL https://sh.rustup.rs | sh -s -- -y --no-modify-path \
        --default-toolchain stable --profile minimal \
        -c rustfmt -c clippy -c rust-src -c rust-analyzer \
    && chown -R vscode:vscode /usr/local/cargo /usr/local/rustup


# Dev CLIs: the test runner (cargo nextest), the file watcher (bacon), and the
# browser-test driver (agent-browser). Built in their own stage so BuildKit
# runs this compile-heavy work in parallel with the main stage below, as three
# concurrent installs (each with its own target dir, since cargo locks a
# target dir while building) so a stall in one doesn't idle the others.
FROM base AS tools
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/usr/local/cargo-target-nextest \
    --mount=type=cache,target=/usr/local/cargo-target-bacon \
    --mount=type=cache,target=/usr/local/cargo-target-agent-browser \
    cargo install --locked --target-dir /usr/local/cargo-target-nextest cargo-nextest & pid1=$!; \
    cargo install --locked --target-dir /usr/local/cargo-target-bacon bacon & pid2=$!; \
    cargo install --locked --target-dir /usr/local/cargo-target-agent-browser agent-browser & pid3=$!; \
    wait "$pid1" && wait "$pid2" && wait "$pid3"

FROM base

# Chromium for agent-browser (Chrome for Testing has no arm64 build, so tests
# drive this system Chromium at /usr/bin/chromium), gh, and jq (used below to
# edit Claude Code's config files).
RUN apk add --no-cache chromium github-cli jq

# Mount points for the template's volumes, plus cargo-target (CARGO_TARGET_DIR,
# not a volume, so build output goes away with the container). A fresh (empty)
# named volume takes the ownership of the directory it's mounted over, so
# creating them here as vscode keeps them writable by vscode, not root-owned.
RUN mkdir -p /usr/local/cargo/registry /usr/local/cargo/git /home/vscode/cargo-target \
    && chown vscode:vscode /usr/local/cargo/registry /usr/local/cargo/git /home/vscode/cargo-target

# Keep ALL Claude state (including what would otherwise be ~/.claude.json) in
# one directory, so a single volume mount persists sessions and settings.
ENV CLAUDE_CONFIG_DIR=/home/vscode/.claude

# The native installer is a PER-USER install into ~/.local/bin, so Claude Code
# and its plugins are installed as vscode. Updates happen via `claude update`.
ENV PATH=/home/vscode/.local/bin:$PATH
USER vscode
RUN curl -fsSL https://claude.ai/install.sh | bash
RUN claude plugin marketplace add anthropics/claude-plugins-official && \
    (claude plugin install rust-analyzer-lsp@claude-plugins-official || echo "Warning: plugin install failed, continuing build")

# Don't auto-install the VS Code extension (a /config toggle in .claude.json),
# and use the shared status line script. Baked in here so they land in each
# project's claude-config volume when it's first created.
RUN cd "$CLAUDE_CONFIG_DIR" \
    && for f in .claude.json settings.json; do [ -f "$f" ] || echo '{}' > "$f"; done \
    && jq '.autoInstallIdeExtension = false' .claude.json > /tmp/c.json && mv /tmp/c.json .claude.json \
    && jq '.statusLine = {"type": "command", "command": "claude-statusline"}' settings.json > /tmp/s.json \
    && mv /tmp/s.json settings.json

USER root

# In the system config because git can't save to ~/.gitconfig, a mounted file.
RUN git config --system credential.https://github.com.helper '!gh auth git-credential'

# Dev container settings every project shares; VS Code merges them under each
# project's devcontainer.json, and the project's values win. Gotchas:
# - CARGO_TARGET_DIR: parallel cargo builds on the virtiofs-mounted workspace
#   fail with "Bad address (os error 14)", so build output stays in the container.
# - CLAUDE_CODE_OAUTH_TOKEN: a token from `claude setup-token`; sharing
#   .credentials.json fails because Claude Code replaces symlinks when it saves.
# - No SSH keys are mounted: VS Code forwards the Mac's SSH agent.
# - ~/.githooks: the Mac's ~/.gitconfig sets core.hooksPath = ~/.githooks.
# - /etc/localtime: Docker's VM uses UTC.
LABEL devcontainer.metadata='[{ \
  "remoteUser": "vscode", \
  "remoteEnv": { \
    "GH_TOKEN": "${localEnv:GH_TOKEN}", \
    "CLAUDE_CODE_OAUTH_TOKEN": "${localEnv:CLAUDE_CODE_OAUTH_TOKEN}" \
  }, \
  "containerEnv": { \
    "CARGO_TARGET_DIR": "/home/vscode/cargo-target", \
    "CARGO_PROFILE_DEV_DEBUG": "line-tables-only" \
  }, \
  "mounts": [ \
    {"source": "devcontainer-cargo-registry", "target": "/usr/local/cargo/registry", "type": "volume"}, \
    {"source": "devcontainer-cargo-git", "target": "/usr/local/cargo/git", "type": "volume"}, \
    {"source": "${localWorkspaceFolderBasename}-devcontainer-claude-config", "target": "/home/vscode/.claude", "type": "volume"}, \
    {"source": "${localEnv:HOME}/.gitconfig", "target": "/home/vscode/.gitconfig", "type": "bind"}, \
    {"source": "${localEnv:HOME}/.githooks", "target": "/home/vscode/.githooks", "type": "bind"}, \
    {"source": "/etc/localtime", "target": "/etc/localtime", "type": "bind", "readonly": true} \
  ], \
  "customizations": {"vscode": {"extensions": ["spencerwmiles.vscode-task-buttons"]}} \
}]'

COPY --chmod=755 statusline-command.sh /usr/local/bin/claude-statusline
COPY --from=tools --chown=vscode:vscode \
    /usr/local/cargo/bin/cargo-nextest \
    /usr/local/cargo/bin/bacon \
    /usr/local/cargo/bin/agent-browser \
    /usr/local/cargo/bin/
