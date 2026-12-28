#!/bin/sh
# Build a release teauxdeaux.app with the tdx CLI inside it, and sign it locally.
set -eu
cd "$(dirname "$0")"
cargo build --release -p teauxdeaux -p tdx
app=teauxdeaux.app/Contents
mkdir -p "$app/MacOS" "$app/Resources"
cp target/release/teauxdeaux target/release/tdx "$app/MacOS/"
[ -f icon.icns ] && cp icon.icns "$app/Resources/"
cat > "$app/Info.plist" <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>local.teauxdeaux</string>
<key>CFBundleName</key><string>teauxdeaux</string>
<key>CFBundleExecutable</key><string>teauxdeaux</string>
<key>CFBundleIconFile</key><string>icon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>2.0</string>
<key>CFBundleVersion</key><string>$(git rev-list --count HEAD)</string>
<key>LSMinimumSystemVersion</key><string>13.0</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
P
codesign -f -s "${SIGN:-PopChat Local Signing}" "$app/MacOS/tdx" teauxdeaux.app
echo "built $(pwd)/teauxdeaux.app"
