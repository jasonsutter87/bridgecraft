#!/bin/bash
# Signs a release on GitHub, after the owner approved it: the job `sign` in release.yml. The key and
# its password are in UPDATE_KEY and UPDATE_KEY_PASSWORD, and $SUMS is from when the files were
# checked. OUT gets only the four small files that sign-release.sh adds.
#   packaging/sign-on-github.sh FILES PUBLIC-KEYS OUT
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
files=$1 public=$2 out=$3
for name in UPDATE_KEY UPDATE_KEY_PASSWORD; do
  [ -n "${!name:-}" ] || { echo "$name isn't in the environment \`release\`. docs/SIGNING.md says how to put it there."; exit 1; }
done
umask 077
held=$(mktemp -d)
trap 'rm -rf "$held"' EXIT
printf '%s\n' "$UPDATE_KEY" > "$held/key"
unset UPDATE_KEY
# The spare is only worth something while it isn't here.
printf 'which key is this?\n' > "$held/try"
printf '%s\n' "$UPDATE_KEY_PASSWORD" | minisign -S -s "$held/key" -m "$held/try" > /dev/null || { echo "UPDATE_KEY_PASSWORD doesn't fit UPDATE_KEY."; exit 1; }
if minisign -V -q -H -p "$public/spare.pub" -m "$held/try" 2> /dev/null; then echo "UPDATE_KEY is the SPARE key. Take it off GitHub now, and put the main key there. docs/SIGNING.md"; exit 1; fi
"$here/sign-release.sh" "$files" "$public" "$held/key"
mkdir "$out"
mv "$files"/{update.json,SHA256SUMS}{,.minisig} "$out/"
