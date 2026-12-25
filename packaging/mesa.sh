#!/bin/bash
# Fetches Mesa into the folder named, in Git Bash. It draws windows on a computer without a
# graphics card, for trying the app out. It is never part of a release.
set -euo pipefail
mkdir -p "$1"; cd "$1"
curl -fsSL --retry 3 https://github.com/pal1000/mesa-dist-win/releases/download/26.3.3/mesa3d-26.3.3-release-msvc.7z -o mesa.7z
echo "13e1eac06eae95235d9fc539479e76249aae620073db2a9f3724c25a4d92f48c  mesa.7z" | sha256sum -c -
7z e -bso0 mesa.7z x64/opengl32.dll x64/libgallium_wgl.dll
rm mesa.7z; ls
