#!/bin/sh
# Start the VM on the Mac first:
#
#   tart run rtc-build --no-graphics --dir=dev_container_image:/Volumes/HDD/Projects/dev_container_image
#
# Then run from the dev container or the Mac: lookout/vm-build.sh
set -eu

host="${VM_HOST:-192.168.64.8}"
port="${VM_PORT:-22}"

askpass=$(mktemp)
trap 'rm -f "$askpass"' EXIT
printf '#!/bin/sh\necho admin\n' > "$askpass"
chmod +x "$askpass"

# The first login after the VM starts can take minutes.
SSH_ASKPASS_REQUIRE=force SSH_ASKPASS="$askpass" ssh \
  -o ConnectTimeout=300 -o PubkeyAuthentication=no -o StrictHostKeyChecking=accept-new \
  -p "$port" "admin@$host" 'zsh -s' <<'EOF'
set -eu
. ~/.cargo/env
cd "/Volumes/My Shared Files/dev_container_image/lookout"
# Its own target dir: the container's Linux build must not share it.
export CARGO_TARGET_DIR=~/lookout-target
# With an older target the app looks for the Swift library in a folder it does not have.
export MACOSX_DEPLOYMENT_TARGET=27.0
# The grammars are C, which the container cannot compile for macOS, so Mac clippy runs here.
cargo clippy --all-targets
cargo build --release

app=build/Lookout.app
# A signed binary overwritten in place gets killed at launch: macOS keeps the old file's signature.
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$CARGO_TARGET_DIR/release/lookout" "$app/Contents/MacOS/Lookout"
cp -R icons "$app/Contents/Resources/icons"
rm "$app/Contents/Resources/icons/file-icons-icon-theme.json"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>Lookout</string>
  <key>CFBundleIdentifier</key><string>local.lookout.Lookout</string>
  <key>CFBundleName</key><string>Lookout</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.1.0</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>LSMinimumSystemVersion</key><string>27.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>Lookout listens while you talk to Claude with the right Option key.</string>
  <key>NSSpeechRecognitionUsageDescription</key><string>Lookout turns what you say into text for Claude.</string>
  <!-- malloc gives freed pages back at once instead of keeping them for reuse -->
  <key>LSEnvironment</key><dict><key>MallocSpaceEfficient</key><string>1</string></dict>
</dict>
</plist>
PLIST
codesign --force -s - "$app"
echo "Built lookout/$app"
EOF
