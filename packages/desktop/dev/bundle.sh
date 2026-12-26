#!/bin/sh
# Builds target/Pi Code.app, signed for this machine only. macOS delivers notifications only to an
# app with a bundle identifier, and to none under /tmp; elsewhere the client runs without them.
#
#   dev/bundle.sh && open "target/Pi Code.app" --args --url http://localhost:4180
set -eu
cd "$(dirname "$0")/.."
target="${CARGO_TARGET_DIR:-target}"
app="$target/Pi Code.app"

mise x -- cargo build --release
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$target/release/pi-code-desktop" "$app/Contents/MacOS/"
node dev/icon.ts "$target/AppIcon.iconset"
iconutil --convert icns --output "$app/Contents/Resources/AppIcon.icns" "$target/AppIcon.iconset"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key>
  <string>dev.pi-code.desktop</string>
  <key>CFBundleName</key>
  <string>Pi Code</string>
  <key>CFBundleExecutable</key>
  <string>pi-code-desktop</string>
  <key>CFBundleIconFile</key>
  <string>AppIcon</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>NSHighResolutionCapable</key>
  <true/>
</dict>
</plist>
PLIST
codesign --force --sign - "$app"
echo "$app"
