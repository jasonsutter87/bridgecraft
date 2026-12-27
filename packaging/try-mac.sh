#!/bin/bash
# Copies the app out of the .dmg into a scratch folder, as a person would into Applications,
# and starts it.   packaging/try-mac.sh FOLDER-WITH-DMG VERSION
set -euo pipefail
files=$(cd "$1" && pwd) version=$2 here=$(cd "$(dirname "$0")" && pwd)
must() { local what=$1; shift; "$@" || { echo "not so: $what"; exit 1; }; echo "ok: $what"; }
answers() { [[ $("$@" --help 2>&1) == *Usage* ]]; }
work=$(mktemp -d); disk="$work/disk"; app="$work/BridgeCraft.app"
trap 'hdiutil detach -quiet "$disk" || true; rm -rf "${work:?}"' EXIT
hdiutil attach -quiet -nobrowse -readonly -mountpoint "$disk" "$files/BridgeCraft-$version-mac-universal.dmg"
must "it can be dragged to Applications" [ "$(readlink "$disk/Applications")" = /Applications ]
holds() { python3 "$here/check.py" mac "$1" "$files/BridgeCraft-$version-mac-universal.update.tar.gz"; }
refuses() { ! holds "$1" 2> /dev/null; }
must "the disk holds what the update has" holds "$disk"
cp -R "$disk/BridgeCraft.app" "$app"
mkdir "$work/other"; cp -R "$app" "$work/other/"; ln -s /Applications "$work/other/Applications"
must "a copy of it does too" holds "$work/other"
chmod 777 "$work/other/BridgeCraft.app/Contents/MacOS/BridgeCraft"
must "but not with another mode" refuses "$work/other"
must "its signature is whole" codesign --verify --strict --deep "$app"
for p in BridgeCraft bridgecraft-mcp; do must "$p is for every Mac" lipo "$app/Contents/MacOS/$p" -verify_arch arm64 x86_64; done
must "it is version $version" [ "$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")" = "$version" ]
for f in LICENSE OFL.txt THIRD-PARTY.txt BridgeCraft.icns; do must "it has $f" [ -s "$app/Contents/Resources/$f" ]; done
must "bridgecraft-mcp answers" answers "$app/Contents/MacOS/bridgecraft-mcp"
"$here/try-start.sh" "$version" "$app/Contents/MacOS/BridgeCraft"
"$here/try-offline.sh" "$app/Contents/MacOS/BridgeCraft"
