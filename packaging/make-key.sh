#!/bin/bash
# For the owner, on their own computer: makes one key for signing updates. In the project's folder:
#   ~/BridgeCraft-signing/make-key.sh main      or      ~/BridgeCraft-signing/make-key.sh spare
# It asks for a password twice, so only the copy that is kept outside the project runs, which
# `packaging/sign-at-home.py install` makes. docs/SIGNING.md says where everything goes afterwards.
set -euo pipefail
name=${1:-}
[ "$name" = main ] || [ "$name" = spare ] || { echo "Say which one: $0 main, or $0 spare"; exit 1; }
kept="$HOME/BridgeCraft-signing"
[ ! -L "$kept" ] && [ "$(dirname "$0")" -ef "$kept" ] || { echo "This is the project's script, and only the copy that you keep makes keys. Run: packaging/sign-at-home.py install, and then: ~/BridgeCraft-signing/make-key.sh $name"; exit 1; }
project=$(git rev-parse --show-toplevel 2> /dev/null) && [ -d "$project/core/keys" ] || { echo "Run this in the project's folder."; exit 1; }
command -v minisign > /dev/null || { echo "Install minisign first: brew install minisign"; exit 1; }
folder="$HOME/BridgeCraft-keys"
mkdir -p "$folder" && chmod 700 "$folder"
[ ! -e "$folder/$name.key" ] || { echo "$folder/$name.key is there already. It isn't replaced."; exit 1; }
# Version 2 makes another kind of key unless it is told not to.
kind=(); minisign -G -h 2>&1 | grep -q -- '-E ' && kind=(-E)
minisign -G ${kind[@]+"${kind[@]}"} -p "$folder/$name.pub" -s "$folder/$name.key"
chmod 600 "$folder/$name.key"
# If a link is there, only the link goes.
rm -f "$project/core/keys/$name.pub"
cp "$folder/$name.pub" "$project/core/keys/$name.pub"
echo
echo "The $name key is made."
echo "  Private, never share it:  $folder/$name.key"
echo "  Public, now in the app:   core/keys/$name.pub"
