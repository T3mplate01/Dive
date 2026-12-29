#!/bin/zsh
set -euo pipefail
cd "${0:A:h}/.."
cargo build --release
# Apple offers its own speech recognizer to Swift only.
[[ target/release/listen -nt native/listen.swift ]] || swiftc -O -parse-as-library native/listen.swift -o target/release/listen
# Runs Cohere Transcribe 2; made by scripts/crispasr.sh.
[[ -x native/crispasr ]] || scripts/crispasr.sh
cp native/crispasr target/release/
app=dist/Dive.app
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
rm -rf "$app" dist/icon.iconset
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" dist/icon.iconset
for s in 16 32 128 256 512; do
  sips -z $s $s scripts/icon.png --out dist/icon.iconset/icon_${s}x${s}.png >/dev/null
  sips -z $((s * 2)) $((s * 2)) scripts/icon.png --out dist/icon.iconset/icon_${s}x${s}@2x.png >/dev/null
done
iconutil -c icns dist/icon.iconset -o "$app/Contents/Resources/icon.icns"
rm -rf dist/icon.iconset
cp target/release/dive target/release/listen target/release/crispasr "$app/Contents/MacOS/"
cp native/crispasr-license.txt "$app/Contents/Resources/"
cat > "$app/Contents/Info.plist" <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Dive</string>
<key>CFBundleDisplayName</key><string>Dive</string>
<key>CFBundleIdentifier</key><string>app.dive.voice</string>
<key>CFBundleExecutable</key><string>dive</string>
<key>CFBundleIconFile</key><string>icon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>LSMinimumSystemVersion</key><string>14.0</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSAppTransportSecurity</key><dict><key>NSAllowsArbitraryLoadsInWebContent</key><true/></dict>
<key>NSMicrophoneUsageDescription</key><string>Dive listens while the microphone is on, so you can talk to it. Mute it any time.</string>
<key>NSAppleEventsUsageDescription</key><string>Dive controls apps when you ask it to, like quitting an app, typing or playing music.</string>
<key>NSCameraUsageDescription</key><string>Dive opens the camera only when you ask it to look at something.</string>
</dict></plist>
P
id=$(security find-certificate -c "Dive Local Signing" -Z 2>/dev/null | awk '/SHA-1/{print $NF}' || true)
[[ -n "$id" ]] || echo "No signing certificate, so macOS will forget Dive's permissions: run scripts/certificate.sh once" >&2
codesign --force --sign "${id:--}" --identifier app.dive.voice.listen "$app/Contents/MacOS/listen"
codesign --force --sign "${id:--}" --identifier app.dive.voice.crispasr "$app/Contents/MacOS/crispasr"
codesign --force --sign "${id:--}" "$app"
codesign --verify --strict "$app"
if [[ "${1:-}" == --install ]]; then
  osascript -e 'if application id "app.dive.voice" is running then tell application id "app.dive.voice" to quit' 2>/dev/null || true
  sleep 1
  rm -rf /Applications/Dive.app
  ditto "$app" /Applications/Dive.app
  open /Applications/Dive.app
fi
echo "$app"
