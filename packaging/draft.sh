#!/bin/bash
# Makes the draft release for $GITHUB_REF_NAME from the downloads in FILES: the last job of
# release.yml. The title says "not signed yet" until GitHub holds exactly the files that are signed.
#   packaging/draft.sh FILES true|false
set -euo pipefail
export LC_ALL=C
files=$1 signed=$2 tag=$GITHUB_REF_NAME title="BridgeCraft ${GITHUB_REF_NAME#v}"
# A draft of the same tag from before: one could be tried, and the other published.
there=$(gh api --paginate "repos/$GH_REPO/releases?per_page=100" --jq '.[].tag_name')
if grep -qxF "$tag" <<< "$there"; then echo "There is a release or a draft for $tag already. Delete the draft, and run this job again."; exit 1; fi
python3 "$(dirname "$0")/release.py" notes > notes.md
gh release create "$tag" "$files"/* --draft --verify-tag --title "$title (not signed yet)" --notes-file notes.md
[ "$signed" = true ] || exit 0

# GitHub knows the SHA-256 of what it holds, sometimes only after a moment.
ours=$(cd "$files" && shasum -a 256 -- * | sort)
for try in 1 2 3 4 5 6; do
  held=$(gh release view "$tag" --json assets --jq '.assets[] | "\(.digest // "" | ltrimstr("sha256:"))  \(.name)"' | sort)
  if [ "$held" = "$ours" ]; then gh release edit "$tag" --title "$title"; exit; fi
  [ "$try" = 6 ] || sleep "${WAIT:-20}"
done
echo "The draft doesn't hold the files that were signed. Delete it, and look into that first."
diff <(echo "$ours") <(echo "$held") || true
exit 1
