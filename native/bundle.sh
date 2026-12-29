#!/bin/sh
# Build bedroq.app: the app, the `tdx` command and the Swift helper, signed on this Mac.
# `sh bundle.sh install` also puts it in Applications and starts it again.
# FEATURES=driver-in-release sh bundle.sh makes one that can be driven from stdin, for testing.
set -eu
cd "$(dirname "$0")"
BEDROQ_VERSION="3.0.1 ($(git rev-parse --short HEAD))" cargo build --release -p bedroq -p tdx ${FEATURES:+--features bedroq/$FEATURES}
swiftc -O helper/main.swift -o target/bedroq-helper
rm -rf bedroq.app
app=bedroq.app/Contents
mkdir -p "$app/MacOS" "$app/Resources"
cp target/release/bedroq target/release/tdx target/bedroq-helper "$app/MacOS/"
cp icon.icns "$app/Resources/"
[ -d docs/shots ] && cp -R docs/shots "$app/Resources/shots"
cat > "$app/Info.plist" <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.hritish.bedroq</string>
<key>CFBundleName</key><string>bedroq</string>
<key>CFBundleExecutable</key><string>bedroq</string>
<key>CFBundleIconFile</key><string>icon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>3.0.1</string>
<key>CFBundleVersion</key><string>$(git rev-list --count HEAD)</string>
<key>LSMinimumSystemVersion</key><string>26.0</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSCalendarsFullAccessUsageDescription</key><string>Your events are shown beside your tasks. bedroq never changes them.</string>
<key>NSFaceIDUsageDescription</key><string>To open private notes.</string>
</dict></plist>
P
sign="${SIGN:-PopChat Local Signing}"
codesign -f -s "$sign" "$app/MacOS/tdx" "$app/MacOS/bedroq-helper"
codesign -f -s "$sign" bedroq.app
echo "built $(pwd)/bedroq.app"
if [ "${1:-}" = install ]; then
	osascript -e 'tell application id "com.hritish.bedroq" to quit' 2>/dev/null || true
	while pgrep -qf /Applications/bedroq.app/Contents/MacOS/bedroq$; do sleep 0.2; done
	rm -rf /Applications/bedroq.app
	ditto bedroq.app /Applications/bedroq.app
	ln -sfn /Applications/bedroq.app/Contents/MacOS/tdx ~/.local/bin/tdx
	ln -sfn /Applications/bedroq.app/Contents/MacOS/tdx ~/.local/bin/bedroq
	open -g /Applications/bedroq.app
	echo installed
fi
