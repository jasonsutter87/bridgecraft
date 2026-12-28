#!/bin/bash
# Tries sign-on-github.sh and check-signed.sh with throwaway keys and made-up downloads: what is
# right goes through, and what someone changed doesn't.
set -euo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work"/{keys,good}
for k in main spare stranger; do printf 'trial\ntrial\n' | minisign -G -p "$work/keys/$k.pub" -s "$work/keys/$k.key" > /dev/null; done
python3 - "$work/good" <<'P'
import pathlib, sys
sys.path.insert(0, "packaging")
import release
for name in set().union(*release.expected(release.version()).values()): (pathlib.Path(sys.argv[1]) / name).write_text(f"this is {name}")
P
SUMS=$(cd "$work/good" && shasum -a 256 -- *)
export SUMS UPDATE_KEY_PASSWORD=trial
update=$(cd "$work/good" && ls *mac-universal.update.tar.gz)

fresh() { rm -rf "$work"/{files,signed}; cp -R "$work/good" "$work/files"; }
sign() { UPDATE_KEY=$(cat "$work/keys/$1.key") packaging/sign-on-github.sh "$work/files" "$work/keys" "$work/signed"; }
check() { packaging/check-signed.sh "$work/files" "$work/signed" "$work/keys"; }
# refused WORDS COMMAND…: it has to fail, and for that reason.
refused() {
  local words=$1; shift
  if said=$("$@" 2>&1); then echo "not so: it is refused when $words"; exit 1; fi
  grep -qF "$words" <<< "$said" || { echo "refused, but not because $words: $said"; exit 1; }
  echo "ok: refused, $words"
}

# Signing takes a second or more on purpose, so what is only checked starts from one signed copy.
fresh; sign main; cp -R "$work/signed" "$work/once"
check > /dev/null
[ "$(ls "$work/files" | wc -l)" -eq 17 ] || { echo "not so: a signed release has 17 files"; exit 1; }
echo "ok: signed with main"
ready() { fresh; cp -R "$work/once" "$work/signed"; }
fresh; refused "is the SPARE key" sign spare
fresh; UPDATE_KEY_PASSWORD=other refused "doesn't fit UPDATE_KEY" sign main
fresh; refused "UPDATE_KEY isn't in the environment" env UPDATE_KEY= packaging/sign-on-github.sh "$work/files" "$work/keys" "$work/signed"
fresh; refused "doesn't belong to either public key" sign stranger
fresh; echo more >> "$work/files/$update"; refused "these aren't the files that were checked" sign main
fresh; rm "$work/files/$update"; refused "these aren't all the files" sign main
ready; echo more >> "$work/files/$update"; refused "these aren't the files that were checked" check
ready; echo >> "$work/signed/SHA256SUMS"; refused "none of our keys signed SHA256SUMS" check
ready; echo >> "$work/signed/update.json"; refused "none of our keys signed update.json" check
ready; touch "$work/signed/extra"; refused "other files than the four" check
# Signed by us, but about another version or other downloads.
again() { printf 'trial\n' | minisign -S -s "$work/keys/main.key" -m "$work/signed/$1" > /dev/null; }
ready; sed -i.old 's/^\([0-9a-f]\)/0\1/' "$work/signed/SHA256SUMS"; rm "$work/signed/SHA256SUMS.old"; again SHA256SUMS; refused "SHA256SUMS is about other files" check
ready; sed -i.old 's/"version": "[^"]*"/"version": "9.9.9"/' "$work/signed/update.json"; rm "$work/signed/update.json.old"; again update.json
(cd "$work/files" && cp "$work/signed/update.json" . && shasum -a 256 -- * > "$work/signed/SHA256SUMS" && rm update.json); again SHA256SUMS; refused "about another version" check

# draft.sh, with a stand-in for GitHub that keeps the title, and says what it holds.
mkdir "$work"/{bin,hub}
cat > "$work/bin/gh" <<'G'
#!/bin/bash
case "$1 $2" in
  "api --paginate") cat "$HUB/tags";;
  "release create") while [ "$1" != --title ]; do shift; done; echo "$2" > "$HUB/title";;
  "release view") cat "$HUB/holds";;
  "release edit") echo "$5" > "$HUB/title";;
  *) echo "not known: $*"; exit 1;;
esac
G
chmod +x "$work/bin/gh"
v=$(python3 packaging/release.py version)
here=$PWD
draft() { (cd "$work" && PATH="$work/bin:$PATH" HUB="$work/hub" WAIT=0 GH_REPO=a/b GITHUB_REF_NAME="v$v" "$here/packaging/draft.sh" "$work/files" "$1"); }
titled() { [ "$(cat "$work/hub/title")" = "BridgeCraft $v$1" ] || { echo "not so: the title is right: $(cat "$work/hub/title")"; exit 1; }; }
if python3 packaging/release.py notes > /dev/null 2>&1; then
  ready; check > /dev/null
  (cd "$work/files" && shasum -a 256 -- * | sort) > "$work/hub/holds"; echo v0.0.1 > "$work/hub/tags"
  draft true; titled ""; echo "ok: a signed draft"
  draft false; titled " (not signed yet)"; echo "ok: a draft to sign at home"
  sed -i.old '1s/^./x/' "$work/hub/holds"; refused "doesn't hold the files that were signed" draft true; titled " (not signed yet)"
  echo "v$v" >> "$work/hub/tags"; refused "There is a release or a draft for v$v already" draft true
else echo "not so: CHANGELOG.md says something about $v"; exit 1; fi
