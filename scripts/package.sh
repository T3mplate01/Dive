#!/bin/zsh
set -euo pipefail
cd "${0:A:h}/.."
export MACOSX_DEPLOYMENT_TARGET=14.0
arch=$(uname -m)
cargo build --locked --release
# The secondary transcriber is optional on systems older than macOS 26.
swiftc -target "$arch-apple-macos26.0" -O -parse-as-library native/listen.swift -o target/release/listen
swiftc -target "$arch-apple-macos14.0" -O -parse-as-library native/companion.swift -o target/release/companion
helpers=(listen companion)
if [[ "${DIVE_COHERE:-1}" == 1 ]]; then
  [[ -x native/crispasr ]] || zsh scripts/crispasr.sh
  cp native/crispasr target/release/
  helpers+=(crispasr)
fi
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
for tool in dive "${helpers[@]}"; do
  cp "target/release/$tool" "$app/Contents/MacOS/"
done
cp LICENSE "$app/Contents/Resources/"
if [[ "${DIVE_COHERE:-1}" == 1 ]]; then
  cp native/crispasr-license.txt "$app/Contents/Resources/"
fi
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
<key>NSSpeechRecognitionUsageDescription</key><string>Speak once converts a short request to text on this Mac.</string>
<key>NSMicrophoneUsageDescription</key><string>Dive listens while the microphone is on, so you can talk to it. Mute it any time.</string>
<key>NSAppleEventsUsageDescription</key><string>Dive controls apps when you ask it to, like quitting an app, typing or playing music.</string>
<key>NSCameraUsageDescription</key><string>Dive opens the camera only when you ask it to look at something.</string>
</dict></plist>
P
id=${DIVE_SIGN_ID:-}
flags=()
if [[ -z "$id" ]]; then
  id=$(security find-certificate -c "Dive Local Signing" -Z 2>/dev/null | awk '/SHA-1/{print $NF; exit}' || true)
fi
if [[ "$id" == "Developer ID Application: "* ]]; then
  flags=(--options runtime --timestamp --entitlements scripts/dive.entitlements)
else
  echo "Local preview only. A public release needs Developer ID signing and notarization." >&2
fi
for tool in "${helpers[@]}"; do
  codesign --force --sign "${id:--}" "${flags[@]}" --identifier "app.dive.voice.$tool" "$app/Contents/MacOS/$tool"
done
codesign --force --sign "${id:--}" "${flags[@]}" "$app"
codesign --verify --deep --strict "$app"
if [[ "${1:-}" == --install ]]; then
  osascript -e 'if application id "app.dive.voice" is running then tell application id "app.dive.voice" to quit' 2>/dev/null || true
  sleep 1
  rm -rf /Applications/Dive.app
  ditto "$app" /Applications/Dive.app
  open /Applications/Dive.app
fi
echo "$app"
