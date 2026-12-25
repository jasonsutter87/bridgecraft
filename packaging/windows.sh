#!/bin/bash
# Builds the Windows app into target/BridgeCraft/, in Git Bash. What follows goes to cargo.
# windows.nsi makes the setup program from it.
set -euo pipefail
cd "$(dirname "$0")/.."
target=x86_64-pc-windows-msvc
# So that it needs no Visual C++ to be installed.
RUSTFLAGS="-C target-feature=+crt-static" cargo build --release --locked --target $target -p bridgecraft -p bridgecraft-mcp "$@"
out=target/BridgeCraft
rm -rf "${out:?}"; mkdir -p "$out"
cp target/$target/release/bridgecraft.exe "$out/BridgeCraft.exe"
cp target/$target/release/bridgecraft-mcp.exe "$out/"
python packaging/release.py private "$out"/*.exe
cp LICENSE "$out/LICENSE.txt"; cp app/assets/OFL.txt "$out/"
python packaging/notices.py "$out/THIRD-PARTY.txt"
