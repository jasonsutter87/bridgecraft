#!/bin/bash
# For the rehearsal: a signed update whose app stops at once, because it is another program.
#   packaging/broken-update.sh FILES OUT PRIVATE-KEY
set -euo pipefail
cd "$(dirname "$0")/.."
files=$1 out=$2 private=$3
sign() { printf '%s\n' "$UPDATE_KEY_PASSWORD" | minisign -S -s "$private" -m "$1" > /dev/null; }
mkdir -p "$out"
for package in "$files"/*.update.tar.gz; do
  work=$(mktemp -d); new="$out/$(basename "$package")"
  tar -xzf "$package" -C "$work"
  server=$(find "$work" -name 'bridgecraft-mcp*'); app=$(find "$work" -name BridgeCraft -type f -o -name BridgeCraft.exe)
  cp "$server" "$app"
  python3 packaging/release.py pack "$work" "$new"
  sign "$new"
  rm -r "${work:?}"
done
python3 packaging/release.py manifest "$out"
sign "$out/update.json"
