#!/bin/bash
# Signs what the app's updater takes, and adds update.json and SHA256SUMS, both signed too.
# check.py has looked at the files before. This is the only part of a release that needs
# the key: it works anywhere that has minisign and Python, and opens no file it signs.
#   UPDATE_KEY_PASSWORD=… packaging/sign-release.sh FILES PUBLIC-KEYS PRIVATE-KEY
set -euo pipefail
cd "$(dirname "$0")/.."
files=$1 public=$2 private=$3
python3 packaging/release.py keys "$public"

# Signed, and then checked with the keys that are in the app.
sign() {
  printf '%s\n' "$UPDATE_KEY_PASSWORD" | minisign -S -s "$private" -m "$1" -x "$1.minisig" -t "$(basename "$1")" > /dev/null
  for key in main spare; do minisign -V -q -H -p "$public/$key.pub" -m "$1" && return; done
  echo "The private key doesn't belong to either public key in $public"; exit 1
}
for package in "$files"/*.update.tar.gz; do sign "$package"; done
python3 packaging/release.py manifest "$files"
sign "$files/update.json"
# Their signatures are in update.json.
rm "${files:?}"/*.update.tar.gz.minisig
sums=$(cd "$files" && shasum -a 256 -- *)
echo "$sums" > "$files/SHA256SUMS"
sign "$files/SHA256SUMS"
