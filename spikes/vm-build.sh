#!/bin/sh
# Builds the macOS spike programs on the Tart macOS VM over SSH, from the repo
# folder the VM shares, and puts them in spikes/bin to run on the real Mac.
# Start the VM on the Mac first:
#
#   tart run rtc-build --no-graphics --dir=dev_container_image:/Volumes/HDD/Projects/dev_container_image
#
# Then run from the dev container or the Mac: spikes/vm-build.sh
set -eu

host="${VM_HOST:-192.168.64.8}"

askpass=$(mktemp)
trap 'rm -f "$askpass"' EXIT
printf '#!/bin/sh\necho admin\n' > "$askpass"
chmod +x "$askpass"

# The first login after the VM starts can take minutes.
SSH_ASKPASS_REQUIRE=force SSH_ASKPASS="$askpass" ssh \
  -o ConnectTimeout=300 -o PubkeyAuthentication=no -o StrictHostKeyChecking=accept-new \
  "admin@$host" 'zsh -s' <<'EOF'
set -eu
. ~/.cargo/env
cd "/Volumes/My Shared Files/dev_container_image/spikes"
# Its own target dir: the container's Linux build must not share it.
export CARGO_TARGET_DIR=~/lookout-spikes-target
cargo build --release
mkdir -p bin
for prog in terminal-attach outline-view terminal-view liquid-glass; do
  codesign --force -s - "$CARGO_TARGET_DIR/release/$prog"
  # A signed binary overwritten in place gets killed at launch: macOS keeps the old file's signature.
  rm -f "bin/$prog"
  cp "$CARGO_TARGET_DIR/release/$prog" bin/
done
echo "Built terminal-attach, outline-view, terminal-view and liquid-glass in spikes/bin"
EOF
