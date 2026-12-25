#!/bin/bash
# Makes the portable .zip and the updater's package from target/BridgeCraft/, in Git Bash.
#   packaging/pack-windows.sh FOLDER
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(python packaging/release.py version); mkdir -p "$1"; out=$(cd "$1" && pwd)
python packaging/release.py pack target/BridgeCraft "$out/BridgeCraft-$version-windows-x64.update.tar.gz"
(cd target && 7z a -bso0 "$out/BridgeCraft-$version-windows-x64-portable.zip" BridgeCraft)
