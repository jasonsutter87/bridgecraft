# Changelog

What changes for people who use BridgeCraft, newest first.

## Next

- Import albums from Capture One too, as collections, along with your stars. [More about it](docs/IMPORT.md). Thanks to Evan Witek (@evanwitek), who wrote down how its catalogs keep them
- Mac: a PDF with dark text on plain paper has a readable thumbnail, not dark text on a dark background
- PDFs: look through all pages, in the preview, the filmstrip and full-size review, with the buttons or Page Up and Page Down. This works the same on Mac, Windows and Linux, and needs no other app. Thanks to Yodit on Discord
- Videos show a still picture among the thumbnails and in the preview on a Mac too (MP4, MOV and M4V), and on Linux where ffmpeg is installed. Thanks to Yodit on Discord
- Play videos in the preview, the filmstrip and full-size review, without their sound: MP4, MOV and M4V on a Mac, and on Linux all kinds where ffmpeg is installed. Nothing plays by itself. Windows follows. Thanks to Yodit on Discord
- Mac: a folder that macOS doesn't let BridgeCraft open says so, with a button that opens the right page of System Settings. And a favorite in Desktop, Documents, Downloads or on another drive, or "Find a folder", no longer makes macOS ask before you go there. Thanks to Yodit on Discord
- Help > About thanks everyone who wrote code, and the sponsors, who chip in for the signing of all our apps. Ideas and reports are thanked here in the changelog. Thanks to Alvaro Celis, Clark Wray, Endi Rabbit, @yangtzu520, and those who'd rather stay private
- Import stars from Capture One 12 and 13 too, under Tools. [More about it](docs/IMPORT.md). Thanks to Evan Witek (@evanwitek)
- "Move or copy to folder" has a **Browse…** button, which opens your computer's own folder picker. Thanks to @yangtzu520
- Help > About thanks Evan Witek as a sponsor as well
- Linux: a screen reader could make BridgeCraft stop answering it until it was started again (RUSTSEC-2026-0752, in the library zbus)
- Linux: what BridgeCraft uses to talk to screen readers is on zbus 6, without libraries that nobody looks after any more. One of them, zvariant, could crash on what another program sent (RUSTSEC-2026-0741)

## 0.3.0

- Linux: another program could cut BridgeCraft off from the screen reader until it was started again (RUSTSEC-2026-0724, in the library zbus).
  It couldn't read or change anything that way
- "Open in" finds Capture One by itself, on Mac and Windows. Thanks to Evan Witek (@evanwitek)
- 16 more RAW formats, among them Canon CRW, Hasselblad 3FR, Minolta MRW, Nikon NRW, Phase One IIQ and Sigma X3F. PPM pictures too. Thanks to Evan Witek (@evanwitek)
- Canon CR3 and Olympus ORF photos show the camera's own preview, on Windows and Linux as well, and CR3 can be rotated. A RAW photo with only a small preview shows that one, where the system has no reader for it
- Filter for all RAW photos at once. Thumbnails of RAW photos say so in a corner, and the details have the size of the camera's preview
- The filmstrip shows several photos side by side when you select them, with Shift or with Cmd or Ctrl. Click one to see it alone. Thanks to @Babykeks-030
- The Folders panel says how many photos each folder has, and with its subfolders when you point at it. It has a box to find a folder by name, and can open or close all folders at once. Your favorites are in it too, and say so when their drive isn't connected. Thanks to Evan Witek (@evanwitek)
- Search by what's in photos: type "dog on a beach" and see the photos that show one, in many languages. It is off until you turn it on under Tools, which downloads about 400 MB once. All of it happens on your computer, and no photo leaves it. [More about it](docs/PHOTO-SEARCH.md). Thanks to Evan Witek (@evanwitek)
- Find similar photos: select one, and see those most like it. It is part of searching by what's in photos. Thanks to Evan Witek (@evanwitek)
- Import stars, labels and keywords from digiKam or darktable, under Tools. It shows what it found first, and you choose what happens to photos that have some already. [More about it](docs/IMPORT.md). Thanks to Evan Witek (@evanwitek)
- The catalog: pick folders or whole drives under Tools > "Catalog…", and look through their photos, search and filter while the drive isn't connected.
  It keeps small pictures, tags and details on your computer, notices moved and renamed photos, and never takes an unplugged drive for deleted files. [More about it](docs/CATALOG.md). Thanks to Evan Witek (@evanwitek)
- The Filter tab lists the folders when files of several are shown, so you can see only those of one. Thanks to Evan Witek (@evanwitek)
- Photos on network drives show sooner: each is read once for all sizes, and large previews are kept for the next time. Leaving a folder stops what is still being read, and an open folder is looked at again when you come back to the window. Thanks to Evan Witek (@evanwitek)
- Batch rename can put more into a name: the date a photo was taken, its camera, lens, ISO, rating, title or creator, the folder, or the number in the current name. "Save as default" keeps yours for the next time. Thanks to @yangtzu520
- Traditional Chinese (繁體中文) is a language of its own, and what computers in Taiwan, Hong Kong and Macao start with. Thanks to @yangtzu520
- Help > About also thanks everyone whose ideas and reports made BridgeCraft better
- Mac: after Window > Minimize, the window no longer comes back frozen

### Not tried by hand yet

Automatic tests cover these, but nobody has told us yet that they used them on a real computer: turning the photo search off on
Windows while it is still downloading, the catalog and previews with a real network drive or external drive that goes away,
importing from a digiKam or darktable that is in use, starting in Traditional Chinese on a computer set to it, and dragging photos
on Windows and Linux. If one of them doesn't work for you, please [tell us](https://github.com/jasonsutter87/bridgecraft/issues)

### Security review

Before this release we attacked BridgeCraft ourselves again, and fixed what turned up. We know of nobody
who was harmed by any of it.

In 0.2.0:

- A HEIC, AVIF, WebP or Photoshop file could be made so that reading its details, its colors or its small picture used a lot of memory

In what is new here, before anyone had it:

- A catalog of digiKam or darktable could be made to fill the memory, or to bring in keywords without end. The import also lists
  the folders now that it is about to change
- A network drive that stopped answering could hold up the small pictures of every other folder
- A server could make up folders without end, and counting or searching them never stopped
- A photo's title could put invisible signs into a new file name
- What a photo search has stored could be damaged so that it used a lot of memory, and a download that was stopped left a part behind

Updates are signed in another way now: on GitHub, but only after the owner has looked at what changed and approved it.
[More about it](docs/UPDATES.md)

## 0.2.0

- Review with a friend: Tools > "Review with a friend…" opens a room where two people give stars to the same
  photos and chat. Your friend sees small copies, never the files. [How it works](docs/TOGETHER.md)
- PDFs show their first page among the thumbnails and in the preview, on Mac and on Linux. On Windows they do if a PDF app there offers it. Linux needs `pdftoppm`, which most desktops have. Thanks to u/Pendulla on Reddit
- Windows: BridgeCraft can stay in the tray when you close it, and start there when you log in. Both are off until you turn them on, under Window. Thanks to u/Recent-Simple-5991 on Reddit
- Tools > "Shared color settings…", on Mac and Windows: the same Adobe color settings and profiles on every computer of a studio. Point each one to a shared folder once. BridgeCraft says when something differs, copies it when you click, and can put the old files back
- BridgeCraft speaks 16 languages: English, Chinese, Dutch, French, German, Indonesian, Italian, Japanese, Korean, Lao, Polish, Portuguese, Spanish, Thai,
  Turkish and Vietnamese. It starts in your computer's, and Window > Language changes it. No native speakers have checked the translations yet, so corrections are very welcome:
  each language is one plain text file in `app/lang`. Messages of the system itself, and what a camera or an app wrote into a photo, stay as they are
- Fonts show their own letters, among the thumbnails and in the preview, without installing them. Presets, brushes and color lookup tables say what they are, so you can filter by them, and "Open in" knows FontCraft. Thanks to u/Recent-Simple-5991 on Reddit
- Photos in Adobe RGB, Display P3 and other color spaces show in their right colors, in the thumbnails, the preview and full-size review. Before, they could look dull. Thanks to u/MogensenJ on Reddit
- Linux: PSD and PSB files show their picture, among the thumbnails and in the preview. On Mac and Windows they show sooner, and very large ones work too. Thanks to u/Pendulla on Reddit
- Help > About says which graphics card draws the window. On Windows and Linux, `--gpu=dedicated` and `--gpu=integrated` ask for one of two. Thanks to u/Recent-Simple-5991 on Reddit
- View > "Show files of subfolders" shows the files of all folders inside the open one in one view, each with its folder. Thanks to u/Pendulla on Reddit
- "Open in" > "Add an app…" adds any app on your computer, by name, and the menu can take it out again. This works on Linux now too. Thanks to u/Pendulla on Reddit, and to @yangtzu520 on GitHub, who made "Open in" find Craft apps on Linux
- Linux: "Open in" finds Craft apps that are installed as Flatpaks. Thanks to u/Pendulla on Reddit
- Linux: drives mounted in /var/mnt are listed, as on Bazzite. Thanks to u/Pendulla on Reddit
- Tools > "Check before sharing…" says what photos tell besides the picture, such as where they were taken and the camera's serial number, and saves clean copies of JPEG and PNG files. The picture stays exactly the same
- Move photos to another folder: drag them onto it in the sidebar, or File > "Move or copy to folder…". Their tags go along, nothing is replaced, and a move can be undone. Hold Alt or Option to copy. To another disk they are always copied
- Move a folder to the Trash or Recycle Bin right in the folder tree: right-click it, or press the usual key when it has the keyboard
- Drag a folder from the Finder or File Explorer onto the window to open it. Dropped photos open their folder and are selected in it. On Linux this doesn't work under Wayland yet
- BridgeCraft opens where you left off: in the last folder, with the same window and thumbnail size. Thumbnails start out smaller
- Run a Photoshop action on the selected files: make a droplet of it in Photoshop, add it with Tools > Add to or take out of "Open in", and give it your photos
- Drag photos into your own order, or move them with Alt and the left and right arrows. It is saved in the folder the way Adobe Bridge does, and batch rename numbers files in that order
- RAW photos show much sooner: BridgeCraft uses the picture that the camera put in the file, and keeps finished thumbnails for the next time. Tools > "Clear saved thumbnails" removes them
- Rotate photos with [ and ], or from the Edit menu. The pixels stay as they are, and RAW files are never written to
- Full-size review zooms: click for 100% and again for all of it, or use the wheel, a pinch, Cmd or Ctrl with + and -, or Z. Drag to move around
- View > Filmstrip shows one photo large, with all of them in a row below it. Swipe the photo with the mouse or go on with the arrow keys, click it to zoom in, and set stars with the number keys.
  Drag the row sideways to slide it, or a photo up out of it to move it to a folder. Full-size review can be swiped too
- View > Timeline shows photos and videos by the day they were taken, with the years beside them to jump to
- Tools > "Find duplicates…" shows exact copies side by side, in a folder and those inside it. You choose
  which to keep, and the others go to the Trash or Recycle Bin
- Filter by color mode: RGB, CMYK, Grayscale and others. Assistants can filter on it too
- Rename has buttons that add a number or the current name
- Mac: "Open in" FilmCraft opens it with your files
- Windows: the list of installed apps shows BridgeCraft's version
- Linux: AppImage managers can find new versions, and fetch only what changed. They trust GitHub, and don't check our own signature. Thanks to @xmha97 on GitHub
- Windows: an assistant's change to a photo could fail if BridgeCraft was saving the same photo at that moment

### Not tried by hand yet

Automatic tests cover these, but nobody has used them on a real computer yet: the tray and dragging photos on Windows,
dragging photos on Linux, a review room between two different networks, Photoshop droplets, and shared color settings with Adobe's
own apps. If one of them doesn't work for you, please [tell us](https://github.com/jasonsutter87/bridgecraft/issues)

### Security review

Before this release we attacked BridgeCraft ourselves, and fixed what turned up. We know of nobody
who was harmed by any of it.

In 0.1.0:

- An assistant that asked for a picture of the window could get one with a dialog in it that you opened a moment
  later, such as Rename. Now it gets no picture then
- A tiny JPEG could claim to be huge, and use a lot of memory and time in a folder you only looked at
- Mac: BridgeCraft also asks before it opens files that connect to another computer or open a disk, such as
  `.vncloc`, `.rdp` and `.dmg`
- After a crash in the middle of saving, a hidden copy of a photo could stay in its folder and go along when you
  shared that. BridgeCraft now removes such copies after a day
- A folder that you or the system need could be moved to the Trash when it was selected among the files, after the usual question.
  Now it stays, as in the folder tree
- Tiny RAW, BMP, GIF and PNG files could claim to be huge, as JPEGs could
- An assistant could hold up the window for minutes by asking for a filter with an enormous text
- Photos made with hundreds of thousands of keywords could hold up the window. The filter knows the first 5,000 of a photo now
- Mac: if another user of the computer began an update and didn't finish it, BridgeCraft now says that

In what is new here, before anyone had it:

- Closing BridgeCraft or updating it could cut off files that were still being moved. An update waits now, and closing says so first
- A photo that arrived while another of the same name was being moved could lose its tags
- "Put the old ones back" for shared color settings only knew the last time, and couldn't be tried again. Now each time can be taken back
- A link in a shared color folder could copy a private file of yours next to Adobe's settings. Links are left alone now
- An assistant's picture of the window could show the name of a hidden file in the line at the bottom
- A photo with a damaged color profile could stop "Check before sharing", and a font or PSD made for it could take many seconds or a lot of memory
- Clean copies kept the photo's color profile whole, and that can name a person or a computer. They get a new one
  with the same colors now, and more places where something could hide are found and left out
- A folder that you or the system need could be moved to the Trash through a link to it. The main folders of cloud services are safe
  from that too
- In a review room, a dishonest friend could freeze the room, and the relay could show you an old visit again.
  And if your app closed, you couldn't get back in at once
- The hidden file with your own order named photos that were gone, and when they were made
- Moving a photo could leave its tags behind if they are in a linked file, or if the computer stopped halfway
- Small pictures of a photo stayed on your computer after it went to the Trash
- Small files could use a lot of memory in "Check before sharing" and when rotating
- In a review room, a dishonest friend could fill your computer's memory with small pictures that weren't small
  or with chat that never ends
- "Find duplicates" could take files out of another app's library if you opened a folder inside it. And it took very long with
  thousands of copies in one folder, or many files that begin alike
- If one drive can be reached in two ways, a photo could count as its own duplicate. Now it is never moved to the Trash for that
- The filmstrip kept the last photo you zoomed into in memory
- Dropping tens of thousands of photos onto the window could freeze it
- A folder's hidden file with its order could be made so that it took minutes to read,
  or that moving a photo from there held up the window

## 0.1.0

The first public release.

- Browsing folders without importing, as thumbnails, details or a list
- "This PC" ("Computer" on Mac and Linux), at the top of Favorites and of the folder tree, with
  every drive. One that is slow or not ready is greyed and never holds up the window
- Hidden files and folders stay out of the way. View > Show hidden files brings them back
- Ratings, labels and keywords, saved so that other apps can read them
- Filters, collections, favorite folders and full-size review
- A map of where photos were taken, which works offline. Streets from OpenStreetMap if you turn them on
- Files that are online only stay online until you ask for them
- Batch rename that can be undone, and the Trash or Recycle Bin instead of deleting for good. If the
  computer stops halfway a rename, BridgeCraft offers the old names when you next open that folder
- Opening files in the Craft apps and in Adobe's
- A version to try in a browser, with sample photos and nothing to install
- `bridgecraft-mcp`, so that an AI assistant can help in the folders you allow
- Downloads for Mac, Windows and Linux that need no other programs
- Updates: once a day it looks whether there is a new version, and on Mac and Windows it installs it
  when you say so. Help > "Check once a day" turns that off. [What is sent and checked](docs/UPDATES.md)
- Help > About, with a thank-you to everyone who has written code
