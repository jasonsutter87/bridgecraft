#!/bin/bash
# Installs a package on a plain system, starts the app without a screen, and removes it.
# For a container that is thrown away, as root:   packaging/try-linux.sh FOLDER-WITH-PACKAGES VERSION
set -euo pipefail
folder=$1 version=$2 here=$(dirname "$0")
case $(uname -m) in x86_64) cpu=x64 ;; aarch64) cpu=arm64 ;; esac
file="$folder/BridgeCraft-$version-linux-$cpu"
. /etc/os-release
echo "== $PRETTY_NAME"
# Only a screen and something that draws: what the app itself needs must come with its package.
case $ID in
  # These small systems leave documents out of every package, and so the licences.
  debian|ubuntu) rm -f /etc/dpkg/dpkg.cfg.d/excludes; export DEBIAN_FRONTEND=noninteractive; apt-get update -q > /dev/null
    install() { apt-get install -yq --no-install-recommends "$@" > /dev/null; }
    install "$(realpath "$file.deb")"; install xvfb xauth libgl1-mesa-dri
    remove() { apt-get purge -yq bridgecraft > /dev/null; } ;;
  fedora) dnf install -yq "$file.rpm" > /dev/null; dnf install -yq xorg-x11-server-Xvfb mesa-dri-drivers procps-ng gawk > /dev/null
    remove() { dnf remove -yq bridgecraft > /dev/null; } ;;
  opensuse*) zypper -nq install --allow-unsigned-rpm "$file.rpm" > /dev/null; zypper -nq install xvfb-run Mesa-dri findutils gawk > /dev/null
    remove() { zypper -nq remove bridgecraft > /dev/null; } ;;
esac
must() { local what=$1; shift; "$@" || { echo "not so: $what"; exit 1; }; echo "ok: $what"; }
answers() { [[ $("$@" --help 2>&1) == *Usage* ]]; }
with_screen() { LIBGL_ALWAYS_SOFTWARE=1 xvfb-run -a -s "-screen 0 1400x900x24" "$@"; }
in_window() { with_screen "$here/try-start.sh" "$version" "$@"; }
in_window bridgecraft
with_screen "$here/try-offline.sh" bridgecraft
must "bridgecraft-mcp answers" answers bridgecraft-mcp
for f in doc/bridgecraft/{LICENSE,OFL.txt,THIRD-PARTY.txt} applications/bridgecraft.desktop icons/hicolor/256x256/apps/bridgecraft.png; do must "it has $f" [ -s "/usr/share/$f" ]; done
# The AppImage unpacks itself here, because a container can't mount it. It uses the
# libraries that came with the package, which every desktop has.
export APPIMAGE_EXTRACT_AND_RUN=1
cp "$file.AppImage" /tmp/BridgeCraft.AppImage; chmod +x /tmp/BridgeCraft.AppImage
in_window /tmp/BridgeCraft.AppImage
must "the AppImage has both programs" answers /tmp/BridgeCraft.AppImage --mcp
remove
find /usr -iname '*bridgecraft*'
must "nothing is left" [ -z "$(find /usr -iname '*bridgecraft*')" ]
