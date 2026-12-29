#!/bin/bash
# Puts the four files that were signed to the downloads in FILES, if all of it is right: our keys
# signed them, they are about exactly these downloads, and about this version. It needs no private key.
#   SUMS=… packaging/check-signed.sh FILES SIGNED PUBLIC-KEYS
set -euo pipefail
export LC_ALL=C
files=$1 signed=$2 public=$3
release() { python3 -I "$(dirname "$0")/release.py" "$@"; }
wrong() { echo "Don't publish this: $1"; exit 1; }
is_ours() { for key in main spare; do minisign -V -q -H -p "$public/$key.pub" -m "$1" -x "$2" 2> /dev/null && return; done; return 1; }

release match "$files" all
[ "$(ls -A "$signed" | tr '\n' ' ')" = "SHA256SUMS SHA256SUMS.minisig update.json update.json.minisig " ] || wrong "there are other files than the four that signing makes"
for f in SHA256SUMS update.json; do is_ours "$signed/$f" "$signed/$f.minisig" || wrong "none of our keys signed $f"; done
held=$(mktemp -d)
trap 'rm -rf "$held"' EXIT
# The same list that signing makes from these downloads, or it is about others.
cp "$files"/* "$signed/update.json" "$held/"
[ "$(cd "$held" && shasum -a 256 -- *)" = "$(cat "$signed/SHA256SUMS")" ] || wrong "SHA256SUMS is about other files"
release signatures "$signed/update.json" "$held" || wrong "update.json is about another version"
for f in "$held"/*.update.tar.gz; do is_ours "$f" "$f.minisig" || wrong "none of our keys signed ${f##*/}"; done
cp "$signed"/* "$files/"
echo "All of it is signed with our keys."
