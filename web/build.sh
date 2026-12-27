#!/bin/bash
# Builds the browser version into target/page, ready to be served from any folder.
# Needs `rustup target add wasm32-unknown-unknown`, and wasm-bindgen in the version
# that Cargo.lock names: `cargo install wasm-bindgen-cli --locked --version ...`.
set -euo pipefail
cd "$(dirname "$0")/.."
wanted=$(grep -A1 '^name = "wasm-bindgen"$' Cargo.lock | sed -n 's/^version = "\(.*\)"/\1/p')
bindgen=${WASM_BINDGEN:-wasm-bindgen}
[ "$("$bindgen" --version)" = "wasm-bindgen $wanted" ] || { echo "Needs wasm-bindgen $wanted" >&2; exit 1; }

# Messages about crashes name source files. Not the folder of the person who built it.
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=~"
target=${CARGO_TARGET_DIR:-target}
cargo build --locked --profile web --target wasm32-unknown-unknown -p bridgecraft

out=$target/page
rm -rf "$out"
mkdir -p "$out/new"
"$bindgen" --target web --no-typescript --remove-name-section --remove-producers-section --out-dir "$out/new" "$target/wasm32-unknown-unknown/web/bridgecraft.wasm"
cp web/page/{app.js,worker.js,style.css} "$out/new/"
cp brand/logo/png/icon-192.png "$out/new/icon.png"

# The words of the page, from the app's own lists: only those that the page has.
python3 -I - "$out/new" <<'END'
import json, pathlib, sys
page = "".join(pathlib.Path("web/page", n).read_text("utf-8").replace("\\'", "'").replace('\\"', '"') for n in ("index.html", "app.js"))
for file in pathlib.Path("app/lang").glob("[a-z][a-z].txt"):
    lines = [l for l in file.read_text("utf-8").splitlines() if l and not l.startswith("#")]
    own = {english: words for english, words in zip(lines[::2], lines[1::2]) if english in page}
    pathlib.Path(sys.argv[1], f"words-{file.stem}.json").write_text(json.dumps(own, ensure_ascii=False), "utf-8")
END
languages=$(cd app/lang && ls -- [a-z][a-z].txt | sed 's/\.txt$//' | tr '\n' ' ' | sed 's/ $//')

# Everything but the page itself is in a folder named after its contents, so a
# browser can keep it for good and never mixes two versions.
build=$(cd "$out/new" && cat -- * | shasum -a 256 | cut -c1-12)
mv "$out/new" "$out/$build"
size=$(wc -c < "$out/$build/bridgecraft_bg.wasm" | tr -d ' ')
sed -e "s/BUILD/$build/g" -e "s/data-size=\"SIZE\"/data-size=\"$size\"/" -e "s/LANGUAGES/$languages/" web/page/index.html > "$out/index.html"
echo "$out: $(du -sk "$out" | cut -f1) KB, $(tar cz -C "$out" . | wc -c | awk '{ print int($1 / 1024) }') KB compressed"
