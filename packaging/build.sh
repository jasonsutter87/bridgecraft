#!/bin/bash
# Builds both programs for a release. What follows goes to cargo.
set -euo pipefail
cd "$(dirname "$0")/.."
home=$HOME; flags=()
if command -v cygpath > /dev/null; then
  home=$(cygpath -w "$HOME")
  # So that it needs no Visual C++ to be installed.
  flags=(-C target-feature=+crt-static)
fi
# Messages about crashes name source files. Not the folder of the person who built it.
flags+=("--remap-path-prefix=$home=~")
CARGO_ENCODED_RUSTFLAGS=$(IFS=$'\x1f'; echo "${flags[*]}"); export CARGO_ENCODED_RUSTFLAGS
cargo build --release --locked -p bridgecraft -p bridgecraft-mcp "$@"
