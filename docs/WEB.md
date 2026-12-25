# The browser version

BridgeCraft in a page, for trying it out before installing anything. It is the same
app, compiled to WebAssembly, with sample photos to play with.

- **Everything stays in the page.** Files are in the page's memory. Pictures you add are
  read there and never uploaded; closing or reloading the page starts over.
- **It asks the network for nothing** but its own files, from where the page came from. No
  street map, no fonts or code from elsewhere, no counting of visits, no updates.
- **What a page can't do is left out or says so:** your own folders and drives, opening
  files in other apps, RAW, Photoshop and HEIC pictures, assistants.

## Build and test it

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --locked --version 0.2.130   # the version in Cargo.lock
web/build.sh                                                # makes target/page
node web/test.mjs                                           # needs playwright-core
```

`target/page` can be served from any folder, over HTTPS or from this computer, by any
server that sends `.wasm` as `application/wasm`. Everything except `index.html` is in a
folder named after its contents, so that can be cached for good.

## How it fits in

| What | Where |
| --- | --- |
| Files | `core/src/disk.rs`: the computer's disk, or in a browser one in memory with the same functions |
| Time | `core/src/clock.rs` |
| Threads | `core/src/background.rs`. A page has one thread, so there the work takes turns, a few milliseconds in every frame |
| What a page has in place of parts of the app | `app/src/web/`, `core/src/web.rs` |
| The page around the app | `web/page/` |
| Sample photos | `web/samples/`, all CC0 |

`std` compiles for a browser, but its files, clock and threads fail there when they are
used. `web/clippy.toml` keeps them out of what the browser version uses.

## Files from a visitor

Any file can be dropped on the page, so none is opened there first. A worker, which is a
second copy of BridgeCraft without a window, does with it everything the page would do
later. If it stops or takes longer than 20 seconds, it is replaced and the file refused.
If it doesn't start three times in a row, the page says so when a file is added.
Pictures are always decoded there. A file can have 64 MB and 100 megapixels, and all
files together 512 MB. The page's content security policy allows scripts and requests from its own server only.
