#!/bin/bash
# Builds the Windows app into target/BridgeCraft/, in Git Bash. What follows goes to cargo.
# windows.nsi makes the setup program from it.
set -euo pipefail
cd "$(dirname "$0")/.."
target=x86_64-pc-windows-msvc
packaging/build.sh --target $target "$@"
out=target/BridgeCraft
rm -rf "${out:?}"; mkdir -p "$out"
cp target/$target/release/bridgecraft.exe "$out/BridgeCraft.exe"
cp target/$target/release/bridgecraft-mcp.exe "$out/"
python packaging/release.py private "$out"/*.exe
cp LICENSE "$out/LICENSE.txt"; cp app/assets/OFL.txt "$out/"
python packaging/notices.py "$out/THIRD-PARTY.txt"
