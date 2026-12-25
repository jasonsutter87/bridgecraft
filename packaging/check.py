#!/usr/bin/env python3
"""Checks what the jobs of the release workflow made, before anything is signed.

  check.py JOBS KEYS OUT [BUILT]    fails unless JOBS is a release, and then puts its files in OUT

JOBS has the artifacts, each in its own folder. Every download is opened, and has to hold
what was built: a file with the right name isn't enough. KEYS has the two public keys. BUILT has the apps
from before they were packed, for a release that Apple and Microsoft don't sign.
Needs 7z, unsquashfs, dpkg-deb and bsdtar. Nothing from a download is run.
"""
import hashlib, pathlib, re, struct, subprocess, sys, tarfile, tempfile

import release

HERE = pathlib.Path(__file__).resolve().parent
# Compiled in for tests only, by the feature `test-updates`.
TEST_MARK = b"BRIDGECRAFT_TEST_UPDATES"
PROGRAMS = ("usr/bin/bridgecraft", "usr/bin/bridgecraft-mcp")
# In every download for Linux.
SHARED = ("usr/bin/", "usr/share/doc/")
# What the setup program needs for itself.
OF_SETUP = {f"$PLUGINSDIR/{n}" for n in ("System.dll", "nsDialogs.dll", "modern-wizard.bmp")}


def expected(v):
    """The files that each job hands over."""
    names = {"files-mac": ["mac-universal.dmg", "mac-universal.update.tar.gz"],
             "files-windows": ["windows-x64-setup.exe", "windows-x64-portable.zip", "windows-x64.update.tar.gz"]}
    names |= {f"files-linux-{cpu}": [f"linux-{cpu}.{kind}" for kind in ("AppImage", "deb", "rpm")] for cpu in ("x64", "arm64")}
    return {job: {f"BridgeCraft-{v}-{n}" for n in files} for job, files in names.items()}


def appimage(file):
    """The files are behind a small program, which has to be the one that linux.sh fetched."""
    held = file.read_bytes()
    if held[:4] != b"\x7fELF" or len(held) < 64: sys.exit(f"{file.name} isn't an AppImage")
    headers, = struct.unpack_from("<Q", held, 0x28)
    size, count = struct.unpack_from("<HH", held, 0x3A)
    start = headers + size * count
    known = re.findall(r"runtime_sum=(\w+)", (HERE / "linux.sh").read_text("utf-8"))
    if hashlib.sha256(held[:start]).hexdigest() not in known: sys.exit(f"{file.name} starts with another program")
    return ["unsquashfs", "-quiet", "-no-progress", "-no-xattrs", "-offset", str(start), "-dest"]


def opened(file, out):
    """The command that unpacks a download into the folder `out`."""
    kind = file.suffix
    if kind == ".AppImage": return [*appimage(file), out, file]
    out.mkdir()
    if kind == ".deb": return ["dpkg-deb", "-x", file, out]
    if kind == ".rpm": return ["bsdtar", "-xf", file, "-C", out]
    if kind in (".gz", ".tar"): return ["tar", "-xf", file, "-C", out]
    # A disk image ends with its description. 7z then finds its way through what is inside.
    if kind == ".dmg" and file.read_bytes()[-512:][:4] != b"koly": sys.exit(f"{file.name} isn't a disk image")
    return ["7z", "x", "-bso0", "-bsp0", *{".dmg": [], ".zip": ["-tzip"], ".exe": ["-tNsis"]}[kind], f"-o{out}", file]


def hashes(folder):
    """Each file's name and its SHA-256."""
    return {str(f.relative_to(folder)): hashlib.sha256(f.read_bytes()).hexdigest() for f in sorted(folder.rglob("*")) if f.is_file() and not f.is_symlink()}


def contents(file):
    with tempfile.TemporaryDirectory() as work:
        out = pathlib.Path(work) / "out"
        if subprocess.run(opened(file, out)).returncode: sys.exit(f"{file.name} can't be opened, so it isn't what its name says")
        return hashes(out)


def same(name, found, wanted):
    if found == wanted: return
    differ = sorted(n for n in found.keys() | wanted.keys() if found.get(n) != wanted.get(n))
    sys.exit(f"{name} doesn't hold what was built: {', '.join(differ[:20])}")


def inside(held, folder): return {n.removeprefix(folder): s for n, s in held.items()}


def updater(package, keys):
    """Every copy must be able to check the versions after it."""
    with tarfile.open(package) as tar:
        app = next(tar.extractfile(m).read() for m in tar if m.name.split("/")[-1] in ("BridgeCraft", "BridgeCraft.exe"))
    if TEST_MARK in app: sys.exit(f"{package.name} was built for tests")
    if any(line.encode() not in app for line in release.key_lines(keys)): sys.exit(f"{package.name} doesn't hold the public keys")


def linux(file):
    """What the three downloads for one kind of processor hold, which has to be the same."""
    deb, rpm, image = (contents(file(kind)) for kind in ("deb", "rpm", "AppImage"))
    if any(p not in deb for p in PROGRAMS): sys.exit("the .deb has no program")
    same("the .rpm", rpm, deb)
    same("the AppImage", *({n: s for n, s in held.items() if n.startswith(SHARED)} for held in (image, deb)))
    return {n: s for n, s in image.items() if not n.startswith("usr/bin/")}


def check(jobs, keys, out, built=None):
    v, jobs = release.version(), pathlib.Path(jobs)
    found = {j.name: {f.name for f in j.iterdir()} for j in jobs.iterdir()}
    if found != expected(v): sys.exit(f"not the files of a release.\nwanted: {expected(v)}\nfound: {found}")
    file = lambda job, what: jobs / f"files-{job}" / f"BridgeCraft-{v}-{what}"

    packages = file("mac", "mac-universal.update.tar.gz"), file("windows", "windows-x64.update.tar.gz")
    mac, windows = map(contents, packages)
    same("the .dmg", inside(contents(file("mac", "mac-universal.dmg")), "BridgeCraft/"), mac)
    same("the portable .zip", inside(contents(file("windows", "windows-x64-portable.zip")), "BridgeCraft/"), windows)
    setup = contents(file("windows", "windows-x64-setup.exe"))
    same("the setup program", {n: s for n, s in setup.items() if n not in OF_SETUP}, windows)
    if built:
        same("the update for the Mac", mac, contents(pathlib.Path(built) / "mac-app/mac-app.tar"))
        same("the update for Windows", windows, hashes(pathlib.Path(built) / "windows-app"))
    for package in packages: updater(package, keys)
    x64, arm64 = (linux(lambda kind: file(f"linux-{cpu}", f"linux-{cpu}.{kind}")) for cpu in ("x64", "arm64"))
    same("one of the AppImages", x64, arm64)

    pathlib.Path(out).mkdir()
    for f in jobs.glob("*/*"): f.rename(pathlib.Path(out) / f.name)


if __name__ == "__main__":
    if len(sys.argv) not in (4, 5): sys.exit(__doc__)
    check(*sys.argv[1:])
