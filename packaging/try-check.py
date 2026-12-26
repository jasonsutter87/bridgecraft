#!/usr/bin/env python3
"""Tries check.py on the real files of a trial: each time one isn't what it should be, and in the
end all are right. Then it prints their SHA-256, like check.py.
  try-check.py JOBS KEYS BUILT"""
import io, pathlib, shutil, stat, struct, subprocess, sys, tarfile, tempfile, zipfile

import check, release

jobs, keys, built = map(pathlib.Path, sys.argv[1:])
start = f"BridgeCraft-{release.version()}-"
place = lambda name: next(jobs.glob(f"*/{start}{name}"))
say = lambda *words: print(*words, file=sys.stderr)


def refused(what, run=lambda: check.check(jobs, keys, built)):
    try: run()
    except SystemExit as no: say(f"{what}: {str(no).splitlines()[0]}")
    else: sys.exit(f"check.py took this for a release: {what}")


def instead(name, write, what):
    """With something else in the place of a file. `write` gets the real one and the new name."""
    file, aside = place(name), jobs.parent / "aside"
    file.rename(aside)
    write(aside, file)
    refused(f"{name} {what}")
    aside.replace(file)


def text(held): return lambda _, file: file.write_bytes(held)
def like(other): return lambda _, file: shutil.copy(place(other), file)


def two_in_a_zip(real, file):
    """The real program is outside the folder, and another has its place."""
    with zipfile.ZipFile(real) as a, zipfile.ZipFile(file, "w") as b:
        for i in a.infolist():
            app = i.filename.endswith("/BridgeCraft.exe")
            b.writestr(i.filename, b"MZ other" if app else a.read(i))
            if app: b.writestr("BridgeCraft.exe", a.read(i))


def deb_with(part, change=lambda m: None, extra=()):
    """The same .deb with something changed in one of its two archives."""
    def write(real, file):
        held, out, at = real.read_bytes(), b"!<arch>\n", 8
        while at + 60 <= len(held):
            head, size = held[at:at + 60], int(held[at + 48:at + 58])
            body = held[at + 60:at + 60 + size]
            at += 60 + size + size % 2
            if head.startswith(part.encode()): body = changed(body)
            out += head[:48] + str(len(body)).ljust(10).encode() + head[58:] + body + b"\n" * (len(body) % 2)
        file.write_bytes(out)

    def changed(body):
        new = io.BytesIO()
        with tarfile.open(fileobj=io.BytesIO(body)) as a, tarfile.open(fileobj=new, mode="w:gz") as b:
            for m in a:
                held = a.extractfile(m) if m.isfile() else None
                change(m)
                b.addfile(m, held)
            for m in extra: b.addfile(m, io.BytesIO(bytes(m.size)))
        return new.getvalue()
    return write


def entry(name, **about):
    m = tarfile.TarInfo(name)
    for k, v in about.items(): setattr(m, k, v)
    return m


def setuid(m):
    if m.name.endswith("bin/bridgecraft"): m.mode |= stat.S_ISUID


def rpm_with_a_script(real, file):
    """The tag of the licence becomes the one of a script."""
    held = real.read_bytes()
    at = held.index(b"\x8e\xad\xe8", 100)
    tag = held.index((1014).to_bytes(4, "big"), at)
    file.write_bytes(held[:tag] + (1024).to_bytes(4, "big") + held[tag + 4:])


def with_a_signature(exe):
    held = bytearray(exe)
    options = struct.unpack_from("<I", held, 0x3C)[0] + 24
    struct.pack_into("<II", held, options + (128 if held[options:options + 2] == b"\x0b\x01" else 144), len(held), 1000)
    return bytes(held) + bytes(1000)


def appimage_with_another_start(real, file):
    first = check.runtime(real, "x64")
    with tempfile.TemporaryDirectory() as work:
        subprocess.run(["unsquashfs", "-quiet", "-no-progress", "-offset", str(first), "-dest", f"{work}/dir", real], check=True)
        with open(f"{work}/dir/AppRun", "a") as run: run.write("true\n")
        subprocess.run(["mksquashfs", f"{work}/dir", f"{work}/files", "-root-owned", "-noappend", "-quiet"], check=True, stdout=subprocess.DEVNULL)
        file.write_bytes(real.read_bytes()[:first] + pathlib.Path(f"{work}/files").read_bytes())


instead("windows-x64-portable.zip", text(b"PK\3\4"), "only starts like one")
instead("windows-x64-portable.zip", two_in_a_zip, "has another program in its folder")
instead("windows-x64-portable.zip", lambda real, file: file.write_bytes(b"MZ other" + real.read_bytes()), "has something before it")
instead("linux-x64.AppImage", text(b"\x7fELF"), "only starts like one")
instead("linux-x64.AppImage", like("linux-arm64.AppImage"), "is for another processor")
instead("linux-x64.AppImage", appimage_with_another_start, "starts in another way")
instead("linux-x64.AppImage", lambda real, file: file.write_bytes(real.read_bytes().replace(b"|jasonsutter87|", b"|jasonsutter88|", 1)), "gets its updates from someone else")
instead("linux-x64.AppImage.zsync", like("linux-arm64.AppImage.zsync"), "is about another file")
instead("linux-x64.AppImage.zsync", lambda real, file: file.write_bytes(real.read_bytes().replace(b"\nURL: ", b"\nURL: https://example.com/", 1)), "leads somewhere else")
instead("linux-arm64.deb", text(b"!<arch>\n"), "only starts like one")
instead("linux-x64.deb", deb_with("control", extra=[entry("./postinst", mode=0o755, size=20)]), "has a script")
instead("linux-x64.deb", deb_with("data", change=setuid), "has a program that runs as its owner")
instead("linux-x64.deb", deb_with("data", extra=[entry("./usr/bin/sudo", type=tarfile.SYMTYPE, linkname="/tmp/x")]), "has a link more")
instead("linux-arm64.rpm", like("linux-x64.rpm"), "is for another processor")
instead("linux-x64.rpm", rpm_with_a_script, "has a script")
app = built / "windows-app/LICENSE.txt"
was = app.read_bytes()
app.write_bytes(was + b"!")
refused("the Windows app isn't what was built")
app.write_bytes(was)
setup = place("windows-x64-setup.exe")
with tempfile.TemporaryDirectory() as work:
    more = pathlib.Path(work) / "setup.exe"
    more.write_bytes(with_a_signature(setup.read_bytes()))
    refused("the setup program has something that is called a signature", lambda: check.setup(setup, more))
check.setup(setup, setup)
stray = jobs / "files-mac" / place("linux-x64.deb").name
stray.write_bytes(b"")
refused("a job hands over another job's file")
stray.unlink()

print(check.check(jobs, keys, built), end="")
say("and the real files are taken")
