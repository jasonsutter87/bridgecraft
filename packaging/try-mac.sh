#!/bin/bash
# Copies the app out of the .dmg into a scratch folder, as a person would into Applications,
# and starts it.   packaging/try-mac.sh FOLDER-WITH-DMG VERSION
set -euo pipefail
version=$2 here=$(cd "$(dirname "$0")" && pwd)
must() { local what=$1; shift; "$@" || { echo "not so: $what"; exit 1; }; echo "ok: $what"; }
answers() { [[ $("$@" --help 2>&1) == *Usage* ]]; }
work=$(mktemp -d); disk="$work/disk"; app="$work/BridgeCraft.app"
trap 'hdiutil detach -quiet "$disk" || true; rm -rf "${work:?}"' EXIT
hdiutil attach -quiet -nobrowse -readonly -mountpoint "$disk" "$1/BridgeCraft-$version-mac-universal.dmg"
must "it can be dragged to Applications" [ "$(readlink "$disk/Applications")" = /Applications ]
cp -R "$disk/BridgeCraft.app" "$app"
must "its signature is whole" codesign --verify --strict --deep "$app"
for p in BridgeCraft bridgecraft-mcp; do must "$p is for every Mac" lipo "$app/Contents/MacOS/$p" -verify_arch arm64 x86_64; done
must "it is version $version" [ "$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")" = "$version" ]
for f in LICENSE OFL.txt THIRD-PARTY.txt BridgeCraft.icns; do must "it has $f" [ -s "$app/Contents/Resources/$f" ]; done
must "bridgecraft-mcp answers" answers "$app/Contents/MacOS/bridgecraft-mcp"
"$here/try-start.sh" "$version" "$app/Contents/MacOS/BridgeCraft"
