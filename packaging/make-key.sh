#!/bin/bash
# For the owner, on their own computer: makes one key for signing updates.
#   packaging/make-key.sh main      or      packaging/make-key.sh spare
# It asks for a password twice. docs/SIGNING.md says where everything goes afterwards.
set -euo pipefail
name=${1:-}
[ "$name" = main ] || [ "$name" = spare ] || { echo "Say which one: $0 main, or $0 spare"; exit 1; }
command -v minisign > /dev/null || { echo "Install minisign first: brew install minisign"; exit 1; }
folder="$HOME/BridgeCraft-keys"
mkdir -p "$folder" && chmod 700 "$folder"
[ ! -e "$folder/$name.key" ] || { echo "$folder/$name.key is there already. It isn't replaced."; exit 1; }
# Version 2 makes another kind of key unless it is told not to.
kind=(); minisign -G -h 2>&1 | grep -q -- '-E ' && kind=(-E)
minisign -G ${kind[@]+"${kind[@]}"} -p "$folder/$name.pub" -s "$folder/$name.key"
chmod 600 "$folder/$name.key"
cp "$folder/$name.pub" "$(dirname "$0")/../core/keys/$name.pub"
echo
echo "The $name key is made."
echo "  Private, never share it:  $folder/$name.key"
echo "  Public, now in the app:   core/keys/$name.pub"
