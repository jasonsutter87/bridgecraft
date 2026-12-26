#!/bin/bash
# Builds the Linux app, and makes the .deb, the .rpm and the AppImage from it.
#   packaging/linux.sh FOLDER
# On the oldest Linux that it should run on, because it needs that system's C library or newer.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p "$1"; out=$(cd "$1" && pwd)
VERSION=$(python3 packaging/release.py version); export VERSION
machine=$(uname -m)
nfpm=https://github.com/goreleaser/nfpm/releases/download/v2.48.0/nfpm_2.48.0_Linux
runtime=https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-$machine
case $machine in
  x86_64) export CPU=amd64; cpu=x64; nfpm=${nfpm}_x86_64.tar.gz
    nfpm_sum=6d7f9a28b2f397934403950fcbba83f598b08d02edbe79a0815b3b4897341750
    runtime_sum=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d ;;
  aarch64) export CPU=arm64; cpu=arm64; nfpm=${nfpm}_arm64.tar.gz
    nfpm_sum=a9a75213763783b7669719e505474c748c5ad7dc66591a195619deb50f85c2f4
    runtime_sum=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444 ;;
esac
tools=$(mktemp -d); trap 'rm -rf "${tools:?}"' EXIT
fetch() { curl -fsSL --retry 3 "$1" -o "$2"; echo "$3  $2" | sha256sum -c --quiet -; } # address, file, SHA-256

packaging/build.sh
rm -rf target/linux; mkdir -p target/linux
cp target/release/bridgecraft target/release/bridgecraft-mcp target/linux/
strip target/linux/bridgecraft target/linux/bridgecraft-mcp
python3 packaging/release.py private target/linux/bridgecraft target/linux/bridgecraft-mcp
python3 packaging/notices.py target/linux/THIRD-PARTY.txt

fetch "$nfpm" "$tools/nfpm.tar.gz" "$nfpm_sum"
tar -xzf "$tools/nfpm.tar.gz" -C "$tools" nfpm
name="$out/BridgeCraft-$VERSION-linux-$cpu"
for kind in deb rpm; do "$tools/nfpm" package -f packaging/linux.yaml -p "$kind" -t "$name.$kind"; done

# An AppImage is a small program that opens the file system behind it.
dir=target/linux/AppDir
mkdir -p "$dir/usr/bin" "$dir/usr/share/doc/bridgecraft"
cp target/linux/bridgecraft target/linux/bridgecraft-mcp "$dir/usr/bin/"
cp LICENSE app/assets/OFL.txt target/linux/THIRD-PARTY.txt "$dir/usr/share/doc/bridgecraft/"
python3 packaging/appimage.py desktop "$cpu" > "$dir/bridgecraft.desktop"; chmod 644 "$dir/bridgecraft.desktop"
cp app/assets/icon.png "$dir/bridgecraft.png"; cp app/assets/icon.png "$dir/.DirIcon"
cp packaging/AppRun "$dir/"; chmod 755 "$dir/AppRun"
fetch "$runtime" "$tools/runtime" "$runtime_sum"
python3 packaging/appimage.py mark "$tools/runtime" "$cpu"
mksquashfs "$dir" "$tools/files" -root-owned -noappend -comp zstd -quiet
cat "$tools/runtime" "$tools/files" > "$name.AppImage"
chmod 755 "$name.AppImage"
# For AppImageUpdate: which parts of the file are new. It looks for the AppImage beside it.
file=$(basename "$name.AppImage")
(cd "$out" && zsyncmake -u "$file" -f "$file" -o "$file.zsync" "$file")
