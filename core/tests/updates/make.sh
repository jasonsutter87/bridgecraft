#!/bin/bash
# Makes the signed files in this folder again, with new keys that are thrown away.
# Needs minisign. The programs inside are only scripts.
#   good.json    0.2.0, signed with the main key     spare.json  the same with the spare
#   broken.json  0.3.0, whose app stops at once      stranger.json  signed by someone else
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd); root="$here/../../.."; work=$(mktemp -d)
trap 'rm -rf "${work:?}"' EXIT
for key in main spare stranger; do minisign -G -W -p "$work/$key.pub" -s "$work/$key.key" > /dev/null; done
cp "$work/main.pub" "$work/spare.pub" "$here"

package() { # name, version, script
  local win="$work/$1/win" mac="$work/$1/mac/BridgeCraft.app/Contents"
  mkdir -p "$win" "$mac/MacOS"
  printf '%s\n' "$3" > "$win/BridgeCraft.exe"
  echo "server $2" > "$win/bridgecraft-mcp.exe"
  echo "licences $2" > "$win/THIRD-PARTY.txt"
  cp "$win/BridgeCraft.exe" "$mac/MacOS/BridgeCraft"; cp "$win/bridgecraft-mcp.exe" "$mac/MacOS/bridgecraft-mcp"
  chmod +x "$mac"/MacOS/* "$win"/*.exe
  echo "plist $2" > "$mac/Info.plist"
  "$root/packaging/release.py" pack "$win" "$here/$1-windows.tar.gz"
  "$root/packaging/release.py" pack "$work/$1/mac" "$here/$1-mac.tar.gz"
}
manifest() { # file, packages, version, key
  for p in windows mac; do minisign -S -s "$work/$4.key" -m "$here/$2-$p.tar.gz" -x "$work/$p.sig" > /dev/null; done
  python3 - "$here" "$work" "$2" "$3" > "$here/$1.json" <<'PY'
import json, os, sys
here, work, name, v = sys.argv[1:]
def package(short, platform):
    return {"name": f"BridgeCraft-{v}-{platform}.update.tar.gz", "size": os.path.getsize(f"{here}/{name}-{short}.tar.gz"), "signature": open(f"{work}/{short}.sig").read()}
print(json.dumps({"product": "BridgeCraft", "version": v, "from": "0.1.0", "packages": {"windows-x64": package("windows", "windows-x64"), "mac-universal": package("mac", "mac-universal")}}, indent=1))
PY
  minisign -S -s "$work/$4.key" -m "$here/$1.json" > /dev/null
}
# The good one says that it runs, as the app does, and goes on for a while.
package good 0.2.0 '#!/bin/sh
[ "$1" = --updated ] || exit 1
printf 0.2.0 > "$BRIDGECRAFT_HOME/updates/started"; sleep 2'
package broken 0.3.0 '#!/bin/sh
exit 1'
manifest good good 0.2.0 main
manifest spare good 0.2.0 spare
manifest stranger good 0.2.0 stranger
manifest broken broken 0.3.0 main
