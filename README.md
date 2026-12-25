<p align="center"><img src="brand/logo/png/mark-256.png" alt="BridgeCraft's golden retriever, carrying a photo" width="180"></p>

# BridgeCraft

**Good file. Fetch.**

A free file browser for creative work, and an open alternative to Adobe Bridge.
More at [trybridgecraft.com](https://trybridgecraft.com/).
Browse folders directly, with no importing. Rate, label and keyword your files,
rename them in batches, and open them in the Craft apps or in Adobe's.

**Status:** early, but usable from source on a Mac. There are no installers yet.

| Part | State |
| --- | --- |
| Browse folders, favorites, preview; thumbnail, detail and list views | Working |
| "This PC" or "Computer": every drive, also ones that are slow or not ready | Tested with stand-ins on Mac, Windows and Linux, not yet used by a person |
| New folder, move to the Trash or Recycle Bin | Working on Mac; not yet tried by a person on Windows or Linux |
| Ratings, labels, keywords (XMP) | Working: inside JPEGs and PNGs, sidecars for other files |
| Review: full-size view with keyboard rating | Working |
| Filters and collections | Working |
| Map: photos where they were taken, offline, with streets if you turn them on | Working on Mac; tested on Windows and Linux, not yet used by a person. [How it works](docs/MAP.md) |
| Cloud folders: files that are online only are marked and never downloaded by themselves | Tested with stand-ins on Mac, Windows and Linux, not yet with a real cloud folder. [How it works](docs/CLOUD.md) |
| System icons for files; camera, colour and copyright details | Working on Mac; tested on Windows, not yet tried by a person. Linux gets our own cards instead of icons |
| Batch rename with preview and undo | Working |
| Open in Craft and Adobe apps | Written for Mac and Windows; not yet tried with the real apps |
| RAW, layered, HEIC and video previews | Written for Mac (not video) and Windows, using the system's own readers; not yet tried with real files |
| Windows and Linux | Built and tested on every push; not yet used by a person. "Open in" doesn't cover Linux |
| AI assistants (MCP): browse, tag, rename, open, and steer the window. Photo locations stay private unless you share them | Working on Mac; tested on Windows and Linux, not yet used by a person. [How to set it up](docs/MCP.md) |
| PDF previews, stacks, smart collections | Not started |

## Run it

```sh
cargo run --release -p bridgecraft -- ~/Pictures
```

On a Mac, `packaging/mac.sh` builds `target/BridgeCraft.app` with its icon. It needs
`rsvg-convert` (`brew install librsvg`), and the app is signed for your own Mac only.

Run the tests with `cargo test`.

BridgeCraft is built clean-room, from public documentation and published
specifications. It is independent and not affiliated with Adobe or ArtCraft.

## Licence

[MIT](LICENSE)
