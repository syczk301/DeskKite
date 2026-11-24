#!/bin/bash
set -euo pipefail
app="${1:?Usage: package-update.sh SIGNED_APP NEW_OUTPUT_DIR SPARKLE_SDK}"
out="${2:?Specify a new output directory}"
sdk="${3:?Specify the Sparkle 2.10.1 SDK directory}"
feed=https://github.com/syczk301/DeskKite/releases/download/sparkle/
plist="$app/Contents/Info.plist"
[[ "$(basename "$app")" == DeskKite.app ]]
[[ "$(plutil -extract CFBundleIdentifier raw "$plist")" == com.czk.desklink ]]
[[ "$(plutil -extract SUFeedURL raw "$plist")" == "${feed}appcast.xml" ]]
key="$("$sdk/bin/generate_keys" --account syczk301.DeskKite -p)"
[[ "$(plutil -extract SUPublicEDKey raw "$plist")" == "$key" ]]
codesign --verify --deep --strict "$app"
version="$(plutil -extract CFBundleShortVersionString raw "$plist")"
name="DeskKite-$version-arm64"
mkdir "$out"
ditto -c -k --sequesterRsrc --keepParent "$app" "$out/$name.zip"
"$sdk/bin/generate_appcast" --account syczk301.DeskKite --maximum-deltas 0 --download-url-prefix "$feed" "$out"
stage="$(mktemp -d -t deskkite-dmg)"
trap 'rm -rf "$stage"' EXIT
ditto "$app" "$stage/DeskKite.app"
ln -s /Applications "$stage/Applications"
hdiutil create -volname "DeskKite $version" -srcfolder "$stage" -format UDZO "$out/$name.dmg"
hdiutil verify "$out/$name.dmg"
(cd "$out" && shasum -a 256 "$name.zip" "$name.dmg" appcast.xml > SHA256SUMS.txt)
