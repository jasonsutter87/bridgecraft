#!/bin/bash
# Makes the small fonts of the browser version, which can't use those of the computer: only the
# letters that BridgeCraft's own words need. Run it again when a test says that a letter is missing.
# Needs hb-subset, from HarfBuzz.   web/fonts.sh [CODE…]
set -euo pipefail
cd "$(dirname "$0")/.."
cjk=https://raw.githubusercontent.com/notofonts/noto-cjk/f8d157532fbfaeda587e826d4cd5b21a49186f7c/Sans
noto=https://raw.githubusercontent.com/notofonts/notofonts.github.io/927c66893c0e66891357875a401c6191729a8883/fonts
work=$(mktemp -d); trap 'rm -rf "${work:?}"' EXIT
[ $# -gt 0 ] || set -- ja ko zh zh-tw th lo
for code in "$@"; do
  # Kana are few, so all of them are in.
  more=
  case $code in
    ja) from=$cjk/SubsetOTF/JP/NotoSansJP-Regular.otf more=3000-30FF ;;
    ko) from=$cjk/SubsetOTF/KR/NotoSansKR-Regular.otf ;;
    zh) from=$cjk/SubsetOTF/SC/NotoSansSC-Regular.otf ;;
    zh-tw) from=$cjk/SubsetOTF/TC/NotoSansTC-Regular.otf ;;
    th) from=$noto/NotoSansThai/hinted/ttf/NotoSansThai-Regular.ttf more=0E01-0E5B ;;
    lo) from=$noto/NotoSansLao/hinted/ttf/NotoSansLao-Regular.ttf more=0E81-0EDF ;;
    *) echo "No font is needed for $code" >&2; exit 1 ;;
  esac
  curl -fsSL --max-time 120 "$from" -o "$work/whole"
  # Its name for itself is in app/src/lang.rs.
  { cat "app/lang/$code.txt"; grep "\"$code\" " app/src/lang.rs; } > "$work/words"
  hb-subset "$work/whole" --text-file="$work/words" ${more:+--unicodes+="$more"} --no-hinting --desubroutinize --output-file="app/assets/web/$code.font"
  echo "$code: $(wc -c < "app/assets/web/$code.font" | tr -d ' ') bytes"
done
