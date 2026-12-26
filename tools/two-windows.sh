#!/bin/sh
# Try "Review with a friend" on one computer, without the internet: starts a partyparrot relay and two windows.
#   tools/two-windows.sh <partyparrot folder> [photo folder]
# In one window: Tools > Review with a friend > Start a room. Copy the code, and join with it in the other.
# The relay stops when both windows are closed.
set -eu
parrot=${1:?"give the partyparrot folder"}
photos=${2:-$HOME/Pictures}
cd "$(dirname "$0")/.."
cargo build --release -p bridgecraft
export BRIDGECRAFT_RELAY_PORT="${BRIDGECRAFT_RELAY_PORT:-8787}"
PORT=$BRIDGECRAFT_RELAY_PORT PARTYPARROT_MAX_USERS_PER_ROOM=6 bun run "$parrot/src/server.ts" &
relay=$!
trap 'kill $relay 2>/dev/null' EXIT INT TERM
./target/release/bridgecraft "$photos" &
one=$!
./target/release/bridgecraft "$photos" &
wait $one $!
