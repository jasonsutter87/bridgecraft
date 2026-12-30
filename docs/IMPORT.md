# Importing from another app

Stars, labels and keywords that you gave your photos in digiKam or darktable can come along, and stars and
albums from Capture One. Choose Tools, then
**Import from another app…**, and pick the app's catalog. BridgeCraft first shows what it found, and changes
nothing until you say so.

| App | Its catalog | Versions |
| --- | --- | --- |
| digiKam | `digikam4.db`, usually in your Pictures folder | Database versions 6 to 17 |
| darktable | `library.db` with `data.db` beside it, in `~/.config/darktable`, or in `%LOCALAPPDATA%\darktable` on Windows | Database versions 29 to 57 |
| Capture One | The folder that ends in `.cocatalog`, or the `.cocatalogdb` in it | Database versions 1200 and 1310, which Capture One 12 and 13 wrote, and 1431 |

Close the other app first. While it is open, its latest changes may not be in the catalog yet, so BridgeCraft waits
until it is closed. Any other version is refused, since guessing could give photos the wrong stars.

## What comes along

- **Stars,** and that a photo is rejected.
- **Labels** that BridgeCraft has: red, yellow, green, blue and purple. It lists the others, such as digiKam's orange
  and magenta. darktable can give one photo several labels; the first one comes along.
- **Keywords.** Of one inside others, such as `places|italy|rome`, that is the last part: `rome`. What the apps use
  for themselves stays behind, and so do darktable's private tags and digiKam's faces without a name.

- **Albums** of Capture One, as collections. digiKam and darktable have none other than your folders and their tags.

 Edits, titles and
places aren't imported. darktable can have several versions of one photo; the first one counts.

## From Capture One

BridgeCraft reads these catalogs by a description that @evanwitek wrote down from catalogs on a Mac. They
also tried the stars on three real ones, one of each version, and they were right in all of them. One made on Windows **has not been
tried yet.** So look at what it found before you import, and tell us if something is off.

A catalog that Capture One has upgraded lists every version it had. BridgeCraft goes by the newest one.

- Only stars and albums come along. We don't know yet which number stands for which color tag, or how keywords belong to their
  photos.
- An album becomes a collection of the same name, with the photos that are found on this computer. If you have a collection
  of that name, its photos stay and the album's are added. Two albums of one name also get the name of the project or
  group they are in. Smart albums and albums without photos stay behind.
- Albums **have not been tried on a real catalog yet.** Should a catalog keep them elsewhere, the window says so, and the
  stars come along all the same.
- A photo can have several variants, each with its own stars. They are all one file, so the variant that was added first
  counts, even when it has no stars and a later one does.
- What is in Capture One's trash is left out.
- Capture One can keep photos inside the catalog's folder. Those are left alone, since saving stars would change the
  catalog. The window says how many there are. This is so for any folder that ends in `.cocatalog`, whichever way leads there.
- In a catalog that was made on Windows, photos may count as moved. Then type the folder they are in.
- Sessions can't be imported.

## When a photo has something already

- **Only add what it doesn't have:** its stars and label stay, and it gets those that are missing. BridgeCraft
  suggests this.
- **Leave that photo as it is:** one with any stars, label or keyword isn't changed at all.
- **Use the stars and label from the other app:** where the catalog has them. Where it has none, yours stay.

Keywords are added and never taken away. Importing the same catalog again changes nothing that is already done, so you
can stop at any time and go on later.

## When photos have moved

BridgeCraft lists the photos that aren't where the catalog says. Type the folder they are in now, and it looks there. The
folders inside it have to be the same as before. digiKam often notes only which drive a photo is on, in its own way. BridgeCraft
then looks on all connected drives, and uses a photo only if just one of them has its folder.

On Windows, photos on another computer (`\\server\photos`) are only looked for when you type that folder, because
Windows signs in to any computer that is looked for.

## Your files

- The catalog is only read. BridgeCraft writes nothing to it or beside it, nor to photos that are kept inside it.
- A keyword of more than 200 letters stays behind.
- Stars, labels and keywords are saved like those you give in BridgeCraft: in JPEG and PNG files, and in an
  `.xmp` file beside all others.
- Photos that are online only are left alone, since reading them would download them.

## Lightroom

Not yet: there was no catalog that may be used freely, and nobody has described one to us. Lightroom can write everything to the photos itself: select
them and choose Metadata, then **Save Metadata to Files**. BridgeCraft then shows it.
