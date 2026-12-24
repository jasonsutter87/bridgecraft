# Files in the cloud

Services like iCloud Drive, OneDrive, Dropbox and Nextcloud can show files that
aren't on your computer yet. Reading one downloads all of it, so a program that
looks through a folder can fill a disk without anyone asking for that.

BridgeCraft doesn't. Such a file is listed with a cloud and the words **Online only**.
Its name, size and dates are known; its picture, tags and location aren't.

- **To download:** select files and choose File, then **Download…**. BridgeCraft
  shows how many there are, how large they are and how much room the disk has. It
  always leaves at least 1 GB free. You can stop it at any time; what is halfway
  stops after the file it is at if the system won't let go sooner.
- **To open one in another app:** open it as usual. BridgeCraft first says that this
  downloads it, and how large it is. If that doesn't fit, it doesn't open it.
- **Ratings, labels and keywords** need the file here. It may have some already, and
  writing without reading would lose them.
- **After a download,** by BridgeCraft or anything else, its picture and tags appear
  by themselves.
- **Filters** by rating or label leave these files out, since nothing is known.
- **AI assistants** can see that a file is online only. They can't download it.
- **Drives of a cloud service** are only asked for their name. BridgeCraft looks inside one
  when you open it, and lists it like any other folder.

## How it knows

The system marks these files, and BridgeCraft looks at the mark without opening the file.

| | |
| --- | --- |
| Mac | `SF_DATALESS`, in Apple's `sys/stat.h` |
| Windows | `OFFLINE`, `RECALL_ON_DATA_ACCESS` and, in a folder's listing, `RECALL_ON_OPEN`, from [Microsoft's list of file attributes](https://learn.microsoft.com/en-us/windows/win32/fileio/file-attribute-constants) |
| Linux | There is no common mark, so BridgeCraft can't tell |

A service that doesn't use its system's mark can't be recognised.
