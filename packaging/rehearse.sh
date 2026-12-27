#!/bin/bash
# Updates an older test build for real, on a Mac or in Git Bash on Windows: once with a
# changed package, once with a version that doesn't start, and once with a good one.
#   packaging/rehearse.sh OLD-APP FILES BROKEN-FILES PUBLIC-KEYS VERSION
# OLD-APP is a BridgeCraft.app or a folder with BridgeCraft.exe, built with the feature
# `test-updates`. Everything happens in a scratch folder.
set -euo pipefail
old=$1 files=$2 broken=$3 keys=$4 version=$5
work=$(cd "$(mktemp -d)" && pwd -P); port=8123; trial="$work/trial"; www="$work/www"
must() { local what=$1; shift; "$@" || { echo "not so: $what. It said: $(cat "$trial/said" 2> /dev/null)"; exit 1; }; echo "ok: $what"; }
if [ "$(uname)" = Darwin ]; then
  name="My photos/BridgeCraft.app"; program=Contents/MacOS/BridgeCraft; beside="$work/My photos/.BridgeCraft-update"
  native() { echo "$1"; }; stop() { pkill -f "^$work/My photos/" || true; }
else
  name=BridgeCraft-test; program=BridgeCraft.exe; beside="$work/$name/.BridgeCraft-update"
  native() { cygpath -w "$1"; }; stop() { taskkill //F //IM BridgeCraft.exe > /dev/null 2>&1 || true; }
fi
app="$work/$name"
mkdir -p "$trial" "$www/latest/download" "$www/download/v$version" "$work/pictures" "$(dirname "$app")"
cp "$keys/main.pub" "$keys/spare.pub" "$trial/"
printf 'http://127.0.0.1:%s' "$port" > "$trial/server"
python3 -m http.server "$port" --bind 127.0.0.1 --directory "$(native "$www")" > /dev/null 2>&1 & web=$!
trap 'kill "$web"; stop; sleep 1; rm -rf "${work:?}"' EXIT

publish() { cp "$1"/update.json "$1"/update.json.minisig "$www/latest/download/"; cp "$1"/*.update.tar.gz "$www/download/v$version/"; }
start_old() {
  stop; sleep 1
  rm -rf "${app:?}" "${work:?}/home" "$trial/said"
  cp -R "$old" "$app"
  before=$(cksum < "$app/$program")
  BRIDGECRAFT_TEST_UPDATES=$(native "$trial") BRIDGECRAFT_HOME=$(native "$work/home") "$app/$program" "$(native "$work/pictures")" & running=$!
}
wait_for() { for _ in $(seq 200); do if "$@"; then return 0; fi; sleep 0.5; done; return 1; }
said() { grep -q "$1" "$trial/said" 2> /dev/null; }
runs() { kill -0 "$running" 2> /dev/null; }
ended() { ! runs; }
same() { [ "$(cksum < "$app/$program")" = "$before" ]; }
new() { [ "$(cat "$work/home/updates/started" 2> /dev/null)" = "$version" ]; }
clean() { [ ! -e "$beside" ]; }
answers() { kill -0 "$web" 2> /dev/null && curl -fs -m 5 -o /dev/null "http://127.0.0.1:$port/"; }

# The app asks once and then not for an hour, so the server has to be there first.
must "the server answers" wait_for answers

echo "== a package that was changed on the way"
publish "$files"
for f in "$www/download/v$version"/*; do
  printf 'other than before' | dd of="$f" bs=1 seek=5000 conv=notrunc 2> /dev/null
  must "$(basename "$f") was changed" eval '! cmp -s "$f" "$files/$(basename "$f")"'
done
start_old
must "it is refused" wait_for said "isn't signed"
must "the old version still runs, unchanged" eval 'runs && same && clean'

echo "== a version that doesn't start"
publish "$broken"
start_old
must "the old one comes back" wait_for said "didn't start"
must "it still runs, unchanged" eval 'runs && same && clean'

echo "== a good version"
publish "$files"
start_old
must "version $version runs" wait_for new
must "the old window closes" wait_for ended
must "the app was replaced" eval '! same'
[ "$(uname)" != Darwin ] || must "its signature is whole" codesign --verify --strict --deep "$app"
