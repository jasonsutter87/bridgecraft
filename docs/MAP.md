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
downloaded for it. The map is meant for finding your way, not for measuring: it has no
streets of its own, and close up its coasts are only roughly right.

It is made from [Natural Earth](https://www.naturalearthdata.com), version 5.1.2,
which is [in the public domain](https://www.naturalearthdata.com/about/terms-of-use/).
Borders are drawn as Natural Earth draws them, which is by who controls the land in
practice. Disputed ones are fainter. BridgeCraft takes no side.

## The street map

It is **off** until you turn it on, with the last button on the map or in the View
menu. While it is off, BridgeCraft uses no network at all.

It comes from [OpenStreetMap](https://www.openstreetmap.org). To show it, BridgeCraft
asks their server for the squares of the area in view. So **they can see which area
you look at, and your internet address, and never your photos**, their names or how
many there are. Often that area is where your photos were taken. If you'd rather
nobody knew, stay with the built-in map. Their
[privacy policy](https://osmfoundation.org/wiki/Privacy_Policy) says what they keep.

- Only the squares in view are asked for, once you stay at a zoom level. Nothing is
  fetched ahead, and there is no download for offline use: their
  [rules](https://operations.osmfoundation.org/policies/tiles/) don't allow it.
- Squares are kept on your disk for as long as OpenStreetMap says, 100 MB at most,
  in `street-map` in BridgeCraft's own folder. Only your user account can read them.
  They show where you looked, so turning the street map off deletes them. If that
  folder is a link to somewhere else, nothing is kept in it and nothing there is
  touched. A square that OpenStreetMap says not to keep is only shown.
- Turning it off counts at once in every window. A question that was already on its way
  can't be taken back; it ends within 20 seconds, and its answer isn't kept. Turning it
  on counts in that window, and in others from their next start. If the choice can't be
  saved, BridgeCraft says so.
- If your computer or company sends web traffic through a proxy, so does the street map,
  as `HTTPS_PROXY` and `ALL_PROXY` say. The proxy can see that you use OpenStreetMap, and
  when, but not which area. Only if your computer trusts a certificate of theirs, as on
  some work computers, can they see that too.
- If the server can't be reached or asks for a rest, you see the built-in map.
- OpenStreetMap is run by volunteers and donations. They may refuse an app at any time.

## How the built-in map is made

`tools/worldmap.py` downloads the original data, checks it and makes
`core/assets/world.bin` from it.
