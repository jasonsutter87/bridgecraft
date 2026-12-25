#!/bin/bash
# Makes the Windows setup program from target/BridgeCraft/, in Git Bash. The same files
# always give the same program, so that it can be made again and compared.
#   packaging/setup.sh FOLDER
set -euo pipefail
cd "$(dirname "$0")/.."
tools=$(mktemp -d); trap 'rm -rf "${tools:?}"' EXIT
curl -fsSL --retry 3 https://github.com/tauri-apps/binary-releases/releases/download/nsis-3.13/nsis-3.13.zip -o "$tools/nsis.zip"
echo "ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8  $tools/nsis.zip" | sha256sum -c -
7z x -bso0 -o"$tools/nsis" "$tools/nsis.zip"
mkdir -p "$1"
"$(find "$tools/nsis" -name makensis.exe | head -1)" -V2 -WX "-DVERSION=$(python packaging/release.py version)" "-DOUT=$1" packaging/windows.nsi
