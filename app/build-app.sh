#!/bin/bash
# Builds Grove.app in .build, signed ad hoc, with the `grove`, `grove-classify`, `grove-telegram`, `grove-browse`,
# `grove-share`, `grove-remote`, `grove-upheap` and `upheap` it runs, the web apps in those that have one: it needs cargo and npm too.
# Copy it to ~/Applications to use it.
set -euo pipefail
cd "$(dirname "$0")"

# grove-browse, grove-classify and grove-upheap embed their web apps as they are in each one's web/dist when they are
# built, so the web apps come first. Their packages install at the root, an npm workspace.
(cd .. && npm ci --silent)
for web in ../crates/browse/web ../crates/classify/web ../upheap/web; do
    (cd "$web" && npm run --silent build)
done
(cd .. && cargo build --release --locked -p grove -p grove-classify -p grove-telegram -p grove-browse -p grove-remote)
(cd ../upheap && cargo build --release --locked -p grove-upheap -p cli)
swift build -c release
app=.build/Grove.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Helpers"
cp .build/release/Grove "$app/Contents/MacOS/Grove"
for helper in ../target/release/{grove,grove-classify,grove-telegram,grove-browse,grove-share,grove-remote} ../upheap/target/release/{grove-upheap,upheap}; do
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
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleVersion</key><string>1</string>
    <key>CFBundleShortVersionString</key><string>0.1</string>
    <key>LSMinimumSystemVersion</key><string>14.0</string>
    <key>LSUIElement</key><true/>
    <key>NSAppTransportSecurity</key><dict><key>NSAllowsLocalNetworking</key><true/></dict>
</dict>
</plist>
PLIST
codesign --force --sign - "$app"
echo "built $app"
