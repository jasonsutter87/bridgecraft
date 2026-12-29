# Security

## Reporting a problem

Please report security problems privately, not in a public issue:

1. Go to the [Security tab](https://github.com/jasonsutter87/bridgecraft/security) of this repository.
2. Choose **Report a vulnerability**. Only the maintainers can see what you write there.

It helps to say what happens, which version and system you use, and how to make it
happen again. If a file is needed, please describe how to make one rather than
sending a private photo.

There is no bug bounty. You will be credited in the fix if you want to be.

## Which versions get fixes

BridgeCraft is young: only the latest version and the `main` branch do. It says when there is a new one.

## What we consider a security problem

- A file that BridgeCraft only lists, shows or reads, and that makes it run
  something, crash, stop answering, or use up the computer's memory.
- Anything that loses or damages a file, or its tags, that BridgeCraft didn't say
  it would change.
- An AI assistant, through `bridgecraft-mcp`, reaching files outside the folders you
  allowed, starting a program, or changing something without the preview it needs.
  [docs/MCP.md](docs/MCP.md) says what it promises and what it can't.
- An assistant learning where a photo was taken while photo locations are Private, or
  changing that setting.
- Any use of the network besides four things: asking GitHub for the newest version, as
  [docs/UPDATES.md](docs/UPDATES.md) says, and, while the [street map](docs/MAP.md) is on,
  asking OpenStreetMap for squares of the area in view, downloading the model once when someone turns on
  [searching by what's in photos](docs/PHOTO-SEARCH.md), and [reviewing with a friend](docs/TOGETHER.md)
  while you are in a room. The first three can be off, and a room only opens when you start or join one.
- Anyone without the room code seeing the pictures, names, stars or chat of a room, or a friend in
  it changing your files, or learning more about them than docs/TOGETHER.md says.
- Installing an update that neither of our two keys signed, that is older than the copy it
  replaces, or that leaves BridgeCraft broken. This is about BridgeCraft's own updates. A package
  manager or a program that manages AppImages has its own rules.
- BridgeCraft downloading a file that is [online only](docs/CLOUD.md) without being asked.
- A photo, what is in it, or what you search for leaving the computer because of searching by what's in
  photos, or BridgeCraft using another model than the one we made.
- Another user of the same computer reading your library, your saved thumbnails or what was seen in your photos, or using your window.

Not included: what other programs running as you can do, and text in your files
that misleads an assistant without getting past the limits above.
