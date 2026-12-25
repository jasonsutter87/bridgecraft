#!/bin/bash
# Starts a copy of the app on a made-up folder, and fails unless it draws its window and
# says that it is VERSION.   packaging/try-start.sh VERSION PROGRAM [ARGUMENT…]
set -euo pipefail
version=$1; shift
work=$(mktemp -d); mkdir "$work/home" "$work/pictures"
path() { if command -v cygpath > /dev/null; then cygpath -w "$1"; else echo "$1"; fi; }
mkdir "$work/home/updates"
: > "$work/home/updates-off"
BRIDGECRAFT_HOME=$(path "$work/home") "$@" --updated "$(path "$work/pictures")" > "$work/said" 2>&1 & app=$!
trap 'kill "$app" 2> /dev/null || true' EXIT
for _ in $(seq 120); do
  if [ "$(cat "$work/home/updates/started" 2> /dev/null)" = "$version" ]; then echo "ok: it starts, version $version"; exit; fi
  kill -0 "$app" 2> /dev/null || { code=0; wait "$app" || code=$?; echo "not so: it starts. It ended with $code"; cat "$work/said"; ls -lR "$work"; exit 1; }
  sleep 0.5
done
cat "$work/said"
echo "not so: it starts within a minute"; exit 1
