#!/bin/bash
# Signs what the app's updater takes, and adds update.json and SHA256SUMS, both signed too.
# FILES has the downloads and nothing else, and each must have its SHA-256 in $SUMS, which
# are from when they were checked. No download is opened here. minisign asks for the
# password, unless UPDATE_KEY_PASSWORD has it.
#   SUMS=… packaging/sign-release.sh FILES PUBLIC-KEYS PRIVATE-KEY
set -euo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.."
files=$1 public=$2 private=$3
python3 packaging/release.py keys "$public"
python3 packaging/release.py match "$files" all

# All at once, for one password. Then checked with the keys that are in the app.
sign() {
  if [ -n "${UPDATE_KEY_PASSWORD:-}" ]; then printf '%s\n' "$UPDATE_KEY_PASSWORD" | minisign -S -s "$private" -m "$@" > /dev/null
  else minisign -S -s "$private" -m "$@"; fi
  for file in "$@"; do is_ours "$file" || { echo "The private key doesn't belong to either public key in $public"; exit 1; }; done
}
is_ours() { for key in main spare; do minisign -V -q -H -p "$public/$key.pub" -m "$1" && return; done; return 1; }

sign "$files"/*.update.tar.gz
python3 packaging/release.py manifest "$files"
# Their signatures are in update.json.
rm "${files:?}"/*.update.tar.gz.minisig
sums=$(cd "$files" && shasum -a 256 -- *)
[ "$(grep -v ' update.json$' <<< "$sums")" = "$(grep . <<< "$SUMS" | sort -k 2)" ] || { echo "A file changed while it was being signed"; exit 1; }
echo "$sums" > "$files/SHA256SUMS"
sign "$files/update.json" "$files/SHA256SUMS"
