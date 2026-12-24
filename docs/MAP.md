# The map

View, then **Map**, shows your photos where they were taken. Photos close together
share one hotspot, with a picture and a count. Zoom in and it splits.

- **Move:** drag, or use the arrow keys.
- **Zoom:** scroll, pinch, the buttons, or <kbd>+</kbd> and <kbd>-</kbd>.
- **See everything:** the third button, or <kbd>0</kbd>.
- **Pick photos:** click a hotspot. Its photos are selected and appear in the strip
  below, so Preview, Metadata, Keywords, Open and Rename work as in any other view.
  Hold Shift, or Ctrl (Cmd on a Mac), to add another hotspot.
- **Without a mouse:** Tab goes from hotspot to hotspot and Enter picks one.
- **Grid lines** in the bar below draws latitude and longitude.

The filters apply to the map too. Videos and other files that aren't photos aren't on it.

## Where the locations come from

BridgeCraft reads them from your files, in the background. It never writes them.

1. The camera's own GPS data (EXIF).
2. If there is none, XMP: inside JPEGs and PNGs, then in an `.xmp` file beside the photo.

A location that can't be right, such as latitude 95 or exactly 0, 0, counts as none.
BridgeCraft tells you how many photos have no location and shows them if you ask.
Phones add a location when that is switched on for the camera. Many websites and
messaging apps take it out again.

Not read: XMP inside TIFF, Photoshop, HEIC, WebP and RAW files. Those usually have
EXIF as well. EXIF in CR3 files isn't read either, only an `.xmp` file beside them.

Photos that are online only are counted apart, as "not downloaded": BridgeCraft
can't know where they were taken. See [Files in the cloud](CLOUD.md).

## The built-in map

Land, large lakes, borders and some 7,300 cities are part of the app. Nothing is
downloaded. The map is meant for finding your way, not for measuring: it has no
streets, and close up its coasts are only roughly right.

It is made from [Natural Earth](https://www.naturalearthdata.com), version 5.1.2,
which is [in the public domain](https://www.naturalearthdata.com/about/terms-of-use/).
Borders are drawn as Natural Earth draws them, which is by who controls the land in
practice. Disputed ones are fainter. BridgeCraft takes no side.

`tools/worldmap.py` downloads the original data, checks it and makes
`core/assets/world.bin` from it.
