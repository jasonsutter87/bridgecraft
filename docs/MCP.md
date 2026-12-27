# BridgeCraft and AI assistants

`bridgecraft-mcp` lets an AI assistant browse, tag, rename and open your files
through BridgeCraft. It speaks the Model Context Protocol (MCP), so it works with
Claude Code, Claude Desktop and other assistants that do.

It is a separate small program. BridgeCraft doesn't need to be open, except for
the three window tools.

## Set it up

You name the folders an assistant may use. It can't touch anything else, and with
no folder named it can't use any file.

Where the program is:

| | |
| --- | --- |
| Mac, from `packaging/mac.sh` | inside the app: `BridgeCraft.app/Contents/MacOS/bridgecraft-mcp` |
| Windows | `bridgecraft-mcp.exe`, beside `bridgecraft.exe` |
| From source | `cargo build --release -p bridgecraft-mcp`, then `target/release/bridgecraft-mcp` |

**Claude Code**, on a Mac with BridgeCraft in Applications:

```sh
claude mcp add --transport stdio bridgecraft -- \
  /Applications/BridgeCraft.app/Contents/MacOS/bridgecraft-mcp --folder "$HOME/Pictures"
```

**Claude Desktop:** open Settings, then Developer, then Edit Config. The file is
`~/Library/Application Support/Claude/claude_desktop_config.json` on a Mac and
`%APPDATA%\Claude\claude_desktop_config.json` on Windows. Add this with your own
paths, then start Claude Desktop again:

```json
{
  "mcpServers": {
    "bridgecraft": {
      "command": "/Applications/BridgeCraft.app/Contents/MacOS/bridgecraft-mcp",
      "args": ["--folder", "/Users/you/Pictures"]
    }
  }
}
```

On Windows, write each backslash twice:

```json
{
  "mcpServers": {
    "bridgecraft": {
      "command": "C:\\Tools\\BridgeCraft\\bridgecraft-mcp.exe",
      "args": ["--folder", "C:\\Users\\you\\Pictures"]
    }
  }
}
```

- Repeat `--folder` to allow more folders. Each needs its full path.
- A whole drive or your home folder is refused. `--any-path` allows it, if you
  really want that.
- Folders on a network are refused on Windows.
- A Mac may ask whether the assistant's app can use the folder. Say yes, or it
  sees nothing there.

To let an assistant see and steer an open window too, tick **Let assistants use
this window** in BridgeCraft's Window menu. BridgeCraft remembers it until you
untick it, and the bar under the files says "Assistants allowed" meanwhile.

**Photo locations are private.** In the same menu, *Photo locations for assistants* has
two choices, for every assistant that uses `bridgecraft-mcp`:

- **Private**, which it is until you change it. An assistant gets no coordinates and
  can't find or count photos by place. It only learns that locations are turned off,
  the same for every photo, and not which photos have one. It can't see the window
  while that shows the map, or which photos you picked on the map. That lasts, also in
  other views and with other filters, until you or it picks others, or another folder
  is opened. It can't open review meanwhile, unless it picks a photo itself.
- **Full.** Assistants you connect can see exactly where your photos were taken, and
  may send that to the company that runs them.

Only you can change this, in BridgeCraft. It counts from the next answer on, also for an
assistant that is already running. What an assistant has read, it can't forget. If the
setting is missing or damaged, it is Private.

An assistant can take the window to another allowed folder. If that shows the
[street map](MAP.md) then, it goes to thumbnails first: only you can show OpenStreetMap
the area of other photos. In a folder that is on the street map already, a filter an
assistant sets can still make the map move closer, to the photos that are left.

## What it can do

All names start with `bridgecraft_`.

**Looks only**

| Tool | |
| --- | --- |
| `allowed_folders` | The folders you named |
| `browse` | Lists a folder or collection, with filters, sorting and pages |
| `filter_counts` | Counts files by rating, label, type, keyword, date and more |
| `file_info` | Tags, size, camera details and credits of up to 50 files |
| `photos_in_area` | Finds a folder's photos by where they were taken. Only with Full, see above |
| `look_at_file` | Shows the assistant a picture |
| `library` | Collections, favorites and recent folders |
| `apps` | The Craft and Adobe apps it can open files in, and Capture One |
| `rename_preview`, `trash_preview` | What a rename or a move to the Trash would do |
| `window_state`, `window_picture` | What the BridgeCraft window shows |

**Changes something**

| Tool | |
| --- | --- |
| `tag_files` | Sets ratings and labels, adds and removes keywords. Reports the old values |
| `rename_apply`, `rename_undo` | Renames as previewed, and takes the last one back |
| `new_folder` | Makes an empty folder |
| `collection_add`, `collection_remove`, `collection_delete` | Changes a collection, never its files |
| `favorite` | Adds or removes a favorite folder |
| `open_files` | Opens documents in their usual app or a creative app |
| `trash_apply` | Moves files to the Trash or Recycle Bin as previewed |
| `window_show` | Changes what the BridgeCraft window shows, never a file |

A good habit is to let your assistant use the first group freely, and have it ask
you before each tool in the second.

## How your files are kept safe

- **Only your folders.** A path is followed to where it really leads and then
  checked, and checked again right before a file is changed, and before and after its
  tags, details or location are read. Links, `..`, short names and other spellings
  don't get around that. Neither do collections: files elsewhere are counted, not named.
  One limit: another program of yours that swaps a file for a link and back again in
  the middle of a reading isn't noticed. Assistants can't make links with these tools.
- **Your drives stay private.** An assistant isn't told which drives this computer has.
  While the window lists them, it can't be seen, and pictures of it leave out the Folders
  tree and what your drives are called.
- **Hidden files are off limits,** also when you have the app show them, and so are
  BridgeCraft's own. While the window shows hidden files, it can't be photographed.
  An assistant that already knows or guesses a full name can still notice that it is
  taken: a file can't be renamed to it, and `Photo.xmp` beside a hidden `Photo.psd` can
  be seen if it isn't hidden itself. Collections count hidden files as left out.
  If you step through or pick hidden files yourself, which file is selected next can hint at them.
- **Previews first.** Renaming and the Trash need a preview. It can be carried out
  once, within ten minutes, and only if the files haven't changed.
- **A rename that was cut off,** say by a power cut, is put back in the window: open that
  folder in BridgeCraft and it offers the old names. Until then the assistant is told so
  and can't rename anything there. A preview it had already made can still be used after that.
- **Nothing is deleted for good** and nothing is replaced by a rename, not even a
  link to a disk that isn't plugged in. A file without an ending isn't given one.
- **No programs.** `open_files` opens a fixed list of document types. It refuses
  programs, scripts, installers, shortcuts, web pages, and files that only look
  like documents.
- **No network.** The program only talks to the assistant that started it. It
  opens no port. Windows are reached through a private connection that only your
  own user account can use.
- **Only ordinary files.** Devices, pipes, and files whose tags are too large or
  too tangled to read safely are left alone.
- **No downloads.** A file that is [online only](CLOUD.md) is listed with its name and
  size. Reading, showing, tagging or opening it is refused.
- **Limits** on the size of requests, lists, pictures and the time a call takes.
- **You come first.** An assistant can't change the window while you are typing in
  it or have a menu or a small window open. It can't see the window at all while
  it shows a place you didn't allow.

- **Pictures without extras.** A picture an assistant gets is drawn anew, without the
  camera data, location or tags of the original.

What this can't do:

- **What an assistant reads leaves BridgeCraft.** Names, tags and pictures go to
  the assistant, and from there to whoever runs it.
- **Files can contain misleading text.** A keyword or a title may say "delete
  everything". BridgeCraft marks such text as data. It takes invisible characters
  out of names, keywords and other text, and spells them out in paths, like
  `\u{202e}`, because a path must stay exact to work. An assistant might still be
  fooled. Look at previews before you
  agree to them.
- **A picture can show where it is.** Private locations don't hide a street sign in a
  photo, or a place that a file name, folder name or keyword mentions.
- **A picture of the window shows the side panels too,** with the names of your
  favorites and collections. The Folders tree is left out.
- **Other programs running as you** can already use your files. BridgeCraft can't
  protect you from those.
