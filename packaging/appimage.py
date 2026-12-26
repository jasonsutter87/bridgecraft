#!/usr/bin/env python3
"""What an AppImage says about itself, so that AppImage managers can find newer versions.

  appimage.py desktop CPU          the desktop entry, with its version and where it is from
  appimage.py mark RUNTIME CPU     writes into the small program at its start where updates are

CPU is x64 or arm64. AppImageUpdate reads the second one, and then the .zsync file of the
newest release, so that it only fetches what changed.
"""
import pathlib, struct, sys

import release

REPO = "jasonsutter87/bridgecraft"
HOME = f"https://github.com/{REPO}"
SECTION = b".upd_info"


def where(cpu): return f"gh-releases-zsync|{REPO.replace('/', '|')}|latest|BridgeCraft-*-linux-{cpu}.AppImage.zsync"


def desktop(cpu):
    about = {"Homepage": HOME, "Name": "BridgeCraft", "Version": release.version(), "Arch": {"x64": "x86_64", "arm64": "aarch64"}[cpu], "UpdateURL": HOME}
    return (release.ROOT / "packaging/bridgecraft.desktop").read_text("utf-8") + "".join(f"X-AppImage-{k}={v}\n" for k, v in about.items())


def place(held):
    """Where the room for it starts, and its size: a section of a 64-bit ELF file."""
    table, = struct.unpack_from("<Q", held, 0x28)
    size, count, names = struct.unpack_from("<HHH", held, 0x3A)
    section = lambda n: struct.unpack_from("<IIQQQQ", held, table + size * n)
    words = section(names)[4]
    for n in range(count):
        name, _, _, _, at, long = section(n)
        if held[words + name:].split(b"\0", 1)[0] == SECTION: return at, long
    raise ValueError("it has no room for where updates are")


def split(held):
    """The program as it was before it was marked, and what it was marked with."""
    at, long = place(held)
    return held[:at] + bytes(long) + held[at + long:], held[at:at + long].rstrip(b"\0").decode("ascii", "replace")


def mark(file, cpu):
    held, words = pathlib.Path(file).read_bytes(), where(cpu).encode()
    at, long = place(held)
    if any(held[at:at + long]) or len(words) >= long: sys.exit("the room for where updates are is taken, or too small")
    pathlib.Path(file).write_bytes(held[:at] + words.ljust(long, b"\0") + held[at + long:])


if __name__ == "__main__":
    do = {"desktop": lambda cpu: print(desktop(cpu), end=""), "mark": mark}.get(sys.argv[1] if sys.argv[1:] else "")
    if not do: sys.exit(__doc__)
    do(*sys.argv[2:])
