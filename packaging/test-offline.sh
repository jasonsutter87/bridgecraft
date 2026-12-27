#!/bin/bash
# Looks through, rates, renames and moves files with no way to the internet: these are the tests of
# all that, in a program that is cut off. First it is seen that the program can get out without
# that, and then that it can't. For a computer that is thrown away: on Windows it adds rules to the
# firewall, and takes them out again.   packaging/test-offline.sh
set -euo pipefail
cd "$(dirname "$0")/.."
rule="BridgeCraft tests without the internet"
APP_TESTS="tests::acts tests::arranged tests::duplicates tests::keys tests::moving tests::review tests::work"

# The programs with the tests of the app and of the core, as cargo test has built them.
programs=$(cargo test --locked --no-run --message-format=json | python3 -I -c '
import json, sys
for line in sys.stdin:
    said = json.loads(line) if line.startswith("{") else {}
    if said.get("executable") and said["profile"]["test"]: print(said["target"]["name"], said["executable"], sep="\t")')
program() { echo "$programs" | awk -F'\t' -v n="$1" '$1 == n { print $2 }' | tr -d '\r'; }
app=$(program bridgecraft) core=$(program bridgecraft_core)
[ -n "$app" ] && [ -n "$core" ] || { echo "not so: the tests are built"; exit 1; }

powershell_() { powershell -NoProfile -NonInteractive -Command "\$ErrorActionPreference = 'Stop'; $1"; }
give_back() { powershell_ "Remove-NetFirewallRule -DisplayName '$rule'" || true; }
case $(uname -s) in MINGW* | MSYS*) [ -n "${CI:-}" ] || { echo "On Windows this changes the firewall, so it only runs on a computer for tests"; exit 1; } ;; esac
case $(uname -s) in
  # Only this computer itself can be reached.
  Darwin) cut_off() { sandbox-exec -p '(version 1)(allow default)(deny network-outbound (remote ip "*:*"))(allow network-outbound (remote ip "localhost:*"))' "$@"; } ;;
  # A network of its own, with nothing in it.
  Linux) cut_off() { sudo unshare --net -- sh -c 'ip link set lo up; user=$1; shift; exec setpriv --reuid "$user" --regid "$(id -g "$user")" --init-groups -- env HOME="$(getent passwd "$user" | cut -d: -f6)" "$@"' sh "$(id -un)" "$@"; } ;;
  *) cut_off() { "$@"; } ;;
esac

"$app" --ignored --exact net::tests::the_internet_is_there > /dev/null || { echo "not so: there is a way to the internet now, so that cutting it off means something"; exit 1; }
case $(uname -s) in MINGW* | MSYS*)
  trap give_back EXIT
  # As variables: Git's shell changes what looks like a path in a command.
  APP="$app" CORE="$core" powershell_ "Set-NetFirewallProfile -All -Enabled True
    foreach (\$p in \$env:APP, \$env:CORE) { \$p = [IO.Path]::GetFullPath(\$p); echo \$p; New-NetFirewallRule -DisplayName '$rule' -Direction Outbound -Action Block -Program \$p | Out-Null }" ;;
esac
said=$(cut_off "$app" --ignored --exact net::tests::the_internet_is_there 2>&1) && { echo "not so: it is cut off"; exit 1; }
echo "$said" | grep -q "nobody answers" || { echo "not so: it failed because it is cut off"; echo "$said"; exit 1; }
echo "ok: the program is cut off"

# Each starts in the folder of its part, as with cargo test.
run() {
  local name=$1 folder=$2; shift 2
  local out; out=$(cd "$folder" && cut_off "$@" 2>&1) || { echo "$out"; echo "not so: $name works without the internet"; exit 1; }
  echo "$out" | grep -qE '^test result: ok\. [1-9][0-9]+ passed' || { echo "$out" | tail -5; echo "not so: $name was tested"; exit 1; }
  echo "ok: $name works without the internet ($(echo "$out" | sed -n 's/^test result: ok\. \([0-9]*\) passed.*/\1/p') tests)"
}
# shellcheck disable=SC2086
run "the app" app "$app" $APP_TESTS & one=$!
run "the core" core "$core" & other=$!
wait "$one"; wait "$other"
