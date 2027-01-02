#!/bin/zsh
set -euo pipefail
cd "${0:A:h}/.."
mode=${1:---preview}
case "$mode" in
  --release)
    [[ "${DIVE_SIGN_ID:-}" == "Developer ID Application: "* && -n "${DIVE_NOTARY_PROFILE:-}" ]] || {
      echo "Set DIVE_SIGN_ID and DIVE_NOTARY_PROFILE for a notarized build." >&2
      exit 2
    }
    xcrun --find notarytool >/dev/null
    suffix=""
    ;;
  --preview)
    export DIVE_SIGN_ID=-
    export DIVE_COHERE=${DIVE_COHERE:-1}
    suffix="-preview"
    ;;
  *) echo "Use --preview or --release" >&2; exit 2 ;;
esac
zsh scripts/package.sh
app=dist/Dive.app
version=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$app/Contents/Info.plist")
name="Dive-$version-$(uname -m)$suffix.dmg"
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir "$stage/image"
ditto "$app" "$stage/image/Dive.app"
ln -s /Applications "$stage/image/Applications"
cp LICENSE "$stage/image/License.txt"
hdiutil create -quiet -volname Dive -srcfolder "$stage/image" -format UDZO "$stage/$name"
if [[ "$mode" == --release ]]; then
  codesign -s "$DIVE_SIGN_ID" --timestamp "$stage/$name"
  xcrun notarytool submit "$stage/$name" --keychain-profile "$DIVE_NOTARY_PROFILE" --wait
  xcrun stapler staple "$stage/$name"
  xcrun stapler validate "$stage/$name"
  spctl --assess --type open --context context:primary-signature "$stage/$name"
fi
hdiutil verify -quiet "$stage/$name"
mv "$stage/$name" dist/
(cd dist && shasum -a 256 "$name" > "$name.sha256")
echo "dist/$name"
