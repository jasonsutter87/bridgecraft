# Rotating photos

Select photos and press <kbd>[</kbd> or <kbd>]</kbd>, or use the Edit menu or a right-click.
In full-size review, Bridge's keys work as well: Cmd or Ctrl with <kbd>[</kbd> or <kbd>]</kbd>.
Elsewhere those go back and forward.

The picture itself isn't touched, so it loses no quality however often you rotate it.
BridgeCraft only changes the note in the file that says which way up it goes:

| Photos | Where the note is |
| --- | --- |
| JPEG, TIFF | in the file's EXIF or first directory |
| PNG | in its EXIF and its XMP |
| RAW | in the `.xmp` file beside it. The RAW file is never written to |

Other files, such as HEIC and Photoshop files, can't be rotated yet.

- Finder's previews on a Mac don't look at this note in a PNG. Preview and most other apps do.
- Adobe's apps may pass over an `.xmp` file beside a DNG, since they keep such things inside it.
- A few RAW files, such as CR3, don't say in a way BridgeCraft can read how they were taken.
  It leaves those alone.
