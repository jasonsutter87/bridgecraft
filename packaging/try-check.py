#!/usr/bin/env python3
"""Tries check.py on real files: each time one of them isn't what it should be, and in the end
all are right.   try-check.py JOBS KEYS OUT BUILT"""
import pathlib, shutil, sys

import check, release

jobs, keys, out, built = map(pathlib.Path, sys.argv[1:])
start = f"BridgeCraft-{release.version()}-"
place = lambda name: next(jobs.glob(f"*/{start}{name}"))


def refused(what):
    try: check.check(jobs, keys, out, built)
    except SystemExit as no: print(f"refused, {what}: {str(no).splitlines()[0]}")
    else: sys.exit(f"check.py took this for a release: {what}")


def instead(name, write, what):
    """With something else in the place of a file."""
    file = place(name)
    aside = jobs.parent / "aside"
    file.rename(aside)
    write(file)
    refused(f"{name} {what}")
    aside.replace(file)


text = lambda t: lambda file: file.write_bytes(t)
instead("mac-universal.dmg", text(b"not a disk image"), "is a text")
instead("mac-universal.dmg", text(b"koly".ljust(512, b"\0")), "only ends like one")
instead("windows-x64-setup.exe", text(b"MZ something else"), "only starts like one")
instead("windows-x64-setup.exe", lambda f: shutil.copy(built / "windows-app/bridgecraft-mcp.exe", f), "is another program")
instead("windows-x64-portable.zip", text(b"PK\3\4"), "only starts like one")
instead("linux-x64.AppImage", text(b"\x7fELF"), "only starts like one")
instead("linux-x64.AppImage", lambda f: shutil.copy(place("linux-arm64.AppImage"), f), "is for another processor")
instead("linux-arm64.deb", text(b"!<arch>\n"), "only starts like one")
instead("linux-arm64.rpm", lambda f: shutil.copy(place("linux-x64.rpm"), f), "is for another processor")
app = built / "windows-app/LICENSE.txt"
was = app.read_bytes()
app.write_bytes(was + b"!")
refused("the Windows app isn't what was built")
app.write_bytes(was)
stray = jobs / "files-mac" / place("linux-x64.deb").name
stray.write_bytes(b"")
refused("a job hands over another job's file")
stray.unlink()

check.check(jobs, keys, out, built)
print("and the real files are taken")
