#!/bin/bash
# Builds Grove.app in .build, signed ad hoc, with the `grove`, extensions and `upheap` it runs
# (../scripts/release/build-programs.sh), so it needs cargo and npm too.
# Copy it to ~/Applications to use it.
set -euo pipefail
cd "$(dirname "$0")"

programs=.build/programs
rm -rf "$programs"
../scripts/release/build-programs.sh "$programs"
version=$(../scripts/release/version.sh)
swift build -c release
app=.build/Grove.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Helpers" "$app/Contents/Resources"
cp .build/release/Grove "$app/Contents/MacOS/Grove"
cp Resources/* "$app/Contents/Resources/"
for helper in "$programs"/*; do
    cp "$helper" "$app/Contents/Helpers/"
    codesign --force --sign - "$app/Contents/Helpers/$(basename "$helper")"
done
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key><string>org.typed-graph.grove</string>
    <key>CFBundleName</key><string>Grove</string>
    <key>CFBundleExecutable</key><string>Grove</string>
    <key>CFBundleIconFile</key><string>Grove</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>LSMinimumSystemVersion</key><string>14.0</string>
    <key>LSUIElement</key><true/>
    <key>NSAppTransportSecurity</key><dict><key>NSAllowsLocalNetworking</key><true/></dict>
</dict>
</plist>
PLIST
codesign --force --sign - "$app"
echo "built $app"
