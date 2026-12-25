#!/bin/bash
# Makes what people download, and what the app's updater takes, from target/BridgeCraft.app.
#   packaging/pack-mac.sh FOLDER
set -euo pipefail
cd "$(dirname "$0")/.."
out=$1; version=$(python3 packaging/release.py version); name="$out/BridgeCraft-$version-mac-universal"
mkdir -p "$out"
work=$(mktemp -d); trap 'rm -rf "${work:?}"' EXIT
cp -R target/BridgeCraft.app "$work/"
python3 packaging/release.py pack "$work" "$name.update.tar.gz"
# Next to the app in the window that opens, so that it can be dragged there.
ln -s /Applications "$work/Applications"
# hdiutil sometimes finds the disk busy on a computer that indexes files.
for try in 1 2 3 4 5; do
  hdiutil create -quiet -volname BridgeCraft -srcfolder "$work" -fs HFS+ -format UDZO -ov "$name.dmg" && break
  [ "$try" -lt 5 ] && sleep 5
done
hdiutil verify -quiet "$name.dmg"
