# BridgeCraft

A free file browser for creative work, and an open alternative to Adobe Bridge.
Browse folders directly, with no importing. Rate, label and keyword your files,
rename them in batches, and open them in the Craft apps or in Adobe's.

**Status:** early. The engine works and is tested; the app window is next.

| Part | State |
| --- | --- |
| Folder browsing and sorting | Engine done |
| Ratings, labels, keywords (XMP) | Engine done: inside JPEGs, sidecars for other files |
| Batch rename | Engine done |
| Open in Craft and Adobe apps | Written for Mac; not yet tried with the real apps |
| Window, thumbnails, culling, filters, collections | Not started |

Run the tests with `cargo test`.

BridgeCraft is built clean-room, from public documentation and published
specifications. It is independent and not affiliated with Adobe or ArtCraft.

## Licence

[MIT](LICENSE)
