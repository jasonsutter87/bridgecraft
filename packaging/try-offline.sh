#!/bin/bash
# Fails if the app opens a connection to anywhere while the daily look for updates and the street
# map are off. Then it starts again with that look on, which must be seen: otherwise this proves
# nothing. That is one question to GitHub.   packaging/try-offline.sh PROGRAM [ARGUMENT…]
# It looks many times a second, so on a Mac and on Windows it can miss a connection that is over
# at once, and it doesn't see questions for an address (DNS). A firewall sees all of it.
set -euo pipefail
# The app looks for updates 10 to 60 seconds after it starts.
quiet=70
work=$(mktemp -d); app=
trap '[ -z "$app" ] || kill "$app" 2> /dev/null || true' EXIT
path() { if command -v cygpath > /dev/null; then cygpath -w "$1"; else echo "$1"; fi; }

# Connections out of this computer: where to, one in a line. On Linux it is every program's,
# as in a container there is no other.
connections() {
  case $(uname -s) in
    Darwin) lsof -nP -a -p "$(echo "$app" $(pgrep -P "$app") | tr ' ' ,)" -i 2> /dev/null | awk '/->/ { sub(/.*->/, "", $9); print $9 }' ;;
    Linux) awk 'FNR > 1 && $3 !~ /^0+:0000$/ && $3 !~ /^(0*|0*FFFF0000)0100007F:/ && $3 !~ /^0*01000000:/ { print $3 }' /proc/net/tcp /proc/net/tcp6 /proc/net/udp /proc/net/udp6 2> /dev/null ;;
    *) netstat -ano | awk -v pid="$(cat "/proc/$app/winpid")" '$NF == pid && $3 !~ /^(0\.0\.0\.0|\[::\]|\*|127\.|\[::1\])/ { print $3 }' ;;
  esac | sort -u
}

# Starts the app on a picture, and says where it connects to.
watch() {
  local home=$1 seconds=$2; shift 2
  app=; connections > "$work/before" 2> /dev/null || true; : > "$work/seen"
  BRIDGECRAFT_HOME=$(path "$home") "$@" "$(path "$work/pictures")" > "$work/said" 2>&1 & app=$!
  local end=$((SECONDS + seconds))
  while [ $SECONDS -lt $end ]; do
    kill -0 "$app" 2> /dev/null || { echo "not so: it stays open"; cat "$work/said"; exit 1; }
    connections >> "$work/seen" || true
    [ "$seconds" -gt "$quiet" ] && [ -n "$(new)" ] && break
    sleep 0.05
  done
  kill "$app" 2> /dev/null || true; wait "$app" 2> /dev/null || true; app=
}
new() { sort -u "$work/seen" | grep -vxFf "$work/before" || true; }

mkdir "$work/pictures" "$work/off" "$work/on"
cp "$(dirname "$0")/../app/assets/icon.png" "$work/pictures/"
: > "$work/off/updates-off"
watch "$work/off" "$quiet" "$@"
[ -z "$(new)" ] || { echo "not so: with both off it connects to nothing. It did, to:"; new; exit 1; }
echo "ok: with updates and the street map off, it connects to nothing"
watch "$work/on" $((quiet + 20)) "$@"
[ -n "$(new)" ] || { echo "not so: the daily look is seen, so the check above says nothing"; cat "$work/said"; ls -lR "$work/on"; exit 1; }
[ -z "$(new | grep -v -E '[:.]443$|:01BB$|:0035$' || true)" ] || { echo "not so: it only uses https"; new; exit 1; }
echo "ok: with the daily look on, that is seen"
