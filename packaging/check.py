#!/usr/bin/env python3
"""Checks that every download holds what was built, before anything is signed.

  check.py release JOBS KEYS BUILT  the files of every job. Prints the SHA-256 of each
  check.py mac DISK PACKAGE         an opened .dmg, against the update for the Mac
  check.py setup AGAIN SETUP        a setup program, against one made again from the update

JOBS has the artifacts, each in its own folder, KEYS the two public keys. BUILT has the apps
from before they were packed. Of each file the name, kind, mode and contents count. Needs bsdtar and unsquashfs. Runs nothing it is given.
"""
import hashlib, io, os, pathlib, re, stat, struct, subprocess, sys, tarfile, tempfile, zipfile

import appimage, release

ROOT = release.ROOT
# Compiled in for tests only, by the feature `test-updates`.
TEST_MARK = b"BRIDGECRAFT_TEST_UPDATES"
PROGRAM, TEXT = 0o755, 0o644
# What an .rpm of ours says about itself. A script that runs on people's computers would be a new one.
RPM_TAGS = {63, 100, 1000, 1001, 1002, 1004, 1005, 1006, 1007, 1009, 1014, 1015, 1020, 1021, 1022, 1028, 1030, 1033, 1034, 1035, 1036, 1037, 1039, 1040, 1044,
            1045, 1047, 1048, 1049, 1050, 1064, 1095, 1096, 1097, 1112, 1113, 1116, 1117, 1118, 1124, 1125, 1126, 1140, 5011, 5046, 5047, 5048, 5092, 5093}


def refuse(why): sys.exit(f"refused: {why}")
def sha(held): return hashlib.sha256(held).hexdigest()
def source(path, mode=TEXT): return ("file", mode, sha((ROOT / path).read_bytes()))


def files_of(name, entries):
    """Leaves out the folders, which may only be the plain ones that the files need."""
    held = {}
    for path, *what in entries:
        path = path.removeprefix("./").rstrip("/")
        if path in ("", "."): continue
        if path in held or path.startswith("/") or ".." in path.split("/"): refuse(f"{name} has an odd or a second {path!r}")
        held[path] = tuple(what)
    files = {p: w for p, w in held.items() if w[0] != "folder"}
    for path, what in held.items():
        if what[0] == "folder" and (what[1] != PROGRAM or not any(f.startswith(path + "/") for f in files)): refuse(f"{name} has an odd folder {path}")
    return files


def in_tar(name, tar, owned=True):
    def entries():
        for m in tar:
            if owned and (m.uid or m.gid or m.uname not in ("", "root") or m.gname not in ("", "root")): refuse(f"{name}: {m.name} belongs to someone")
            if m.isdir(): yield m.name, "folder", m.mode
            elif m.isfile(): yield m.name, "file", m.mode, sha(tar.extractfile(m).read())
            elif m.issym(): yield m.name, "link", m.linkname
            else: refuse(f"{name}: {m.name} isn't a file")
    return files_of(name, entries())


def package(file, owned=True):
    with tarfile.open(file) as tar: return in_tar(file.name, tar, owned)


def in_folder(folder):
    def entries():
        for at, folders, files in os.walk(folder):
            for path in (pathlib.Path(at) / n for n in folders + files):
                name, about = path.relative_to(folder).as_posix(), path.lstat()
                mode = stat.S_IMODE(about.st_mode)
                if stat.S_ISLNK(about.st_mode): yield name, "link", os.readlink(path)
                elif stat.S_ISDIR(about.st_mode): yield name, "folder", mode
                elif stat.S_ISREG(about.st_mode): yield name, "file", mode, sha(path.read_bytes())
                else: refuse(f"{name} isn't a file")
    return files_of(str(folder), entries())


def in_zip(file):
    """Everything is in one folder, whose name is left out. Windows has no modes."""
    def entries():
        with zipfile.ZipFile(file) as z:
            for i in z.infolist():
                if stat.S_IFMT(i.external_attr >> 16) not in (0, stat.S_IFREG, stat.S_IFDIR): refuse(f"{file.name}: {i.filename} isn't a file")
                if not i.filename.startswith("BridgeCraft/"): refuse(f"{file.name}: {i.filename} is outside its folder")
                yield i.filename.removeprefix("BridgeCraft/"), *(("folder", PROGRAM) if i.is_dir() else ("file", sha(z.read(i))))
    # One with something before it would open as well.
    if file.read_bytes()[:4] != b"PK\3\4": refuse(f"{file.name} isn't a .zip")
    try: return files_of(file.name, entries())
    except zipfile.BadZipFile: refuse(f"{file.name} isn't a .zip")


def in_deb(file):
    """An `ar` archive of three files. Only two may be about the package, and neither is a script."""
    held, at, parts = file.read_bytes(), 8, {}
    if held[:8] != b"!<arch>\n": refuse(f"{file.name} isn't a .deb")
    while at + 60 <= len(held):
        size = int(held[at + 48:at + 58])
        parts[held[at:at + 16].decode().strip().rstrip("/")] = held[at + 60:at + 60 + size]
        at += 60 + size + size % 2
    if list(parts) != ["debian-binary", "control.tar.gz", "data.tar.gz"]: refuse(f"{file.name} has the parts {list(parts)}")
    about, files = (in_tar(file.name, tarfile.open(fileobj=io.BytesIO(parts[p]))) for p in ("control.tar.gz", "data.tar.gz"))
    if set(about) != {"control", "md5sums"}: refuse(f"{file.name} has more than control and md5sums: {sorted(about)}")
    return files


def in_rpm(file):
    held, at = file.read_bytes(), 96
    if held[:4] != b"\xed\xab\xee\xdb" or len(held) < 200: refuse(f"{file.name} isn't an .rpm")
    for part in ("signatures", "header"):
        if held[at:at + 3] != b"\x8e\xad\xe8": refuse(f"{file.name} has no {part}")
        count, size = struct.unpack_from(">II", held, at + 8)
        tags = {struct.unpack_from(">I", held, at + 16 + 16 * i)[0] for i in range(count)}
        at = (at + 16 + 16 * count + size + 7) // 8 * 8
    if tags - RPM_TAGS: refuse(f"{file.name} has the new tags {sorted(tags - RPM_TAGS)}, which could be scripts")
    tar = subprocess.run(["bsdtar", "-cf", "-", "--format", "pax", f"@{file}"], stdout=subprocess.PIPE)
    if tar.returncode: refuse(f"{file.name} can't be opened")
    return in_tar(file.name, tarfile.open(fileobj=io.BytesIO(tar.stdout)))


def runtime(file, cpu):
    """How long the small program is that an AppImage starts with. It has to be the one that linux.sh fetched,
    and only say besides where our updates are."""
    held = file.read_bytes()
    if held[:4] != b"\x7fELF" or len(held) < 64: refuse(f"{file.name} isn't an AppImage")
    headers, = struct.unpack_from("<Q", held, 0x28)
    size, count = struct.unpack_from("<HH", held, 0x3A)
    start = headers + size * count
    try: plain, updates = appimage.split(held[:start])
    except (ValueError, struct.error): refuse(f"{file.name} doesn't say where updates are")
    if updates != appimage.where(cpu): refuse(f"{file.name} gets its updates from {updates!r}")
    if sha(plain) not in re.findall(r"runtime_sum=(\w+)", (ROOT / "packaging/linux.sh").read_text("utf-8")): refuse(f"{file.name} starts with another program")
    return start


def in_appimage(file, cpu):
    start = runtime(file, cpu)
    with tempfile.TemporaryDirectory() as work:
        out = pathlib.Path(work) / "out"
        if subprocess.run(["unsquashfs", "-quiet", "-no-progress", "-no-xattrs", "-offset", str(start), "-dest", out, file]).returncode: refuse(f"{file.name} can't be opened")
        return in_folder(out)


def zsync(file, whole):
    """Lines about the AppImage, an empty one, and then the sums of its parts, which only save time."""
    lines = file.read_bytes().split(b"\n\n", 1)[0].decode("ascii", "replace").split("\n")
    said = dict(line.split(": ", 1) for line in lines if ": " in line)
    held = whole.read_bytes()
    wanted = {"Filename": whole.name, "URL": whole.name, "Length": str(len(held)), "SHA-1": hashlib.sha1(held).hexdigest()}
    if len(said) != len(lines) or {k: said.get(k) for k in wanted} != wanted or set(said) - set(wanted) - {"zsync", "MTime", "Blocksize", "Hash-Lengths"}: refuse(f"{file.name} isn't about {whole.name}")


def same(name, found, wanted):
    if found == wanted: return
    differ = sorted(n for n in found.keys() | wanted.keys() if found.get(n) != wanted.get(n))
    refuse(f"{name} doesn't hold what was built: {', '.join(differ[:20])}")


def linux(file, cpu):
    """Two programs and their licences were built, and are the same in all three. The rest is in the source."""
    deb = in_deb(file("deb"))
    built = {f"usr/{n}": ("file", mode, deb.get(f"usr/{n}", " ")[-1]) for n, mode in (("bin/bridgecraft", PROGRAM), ("bin/bridgecraft-mcp", PROGRAM), ("share/doc/bridgecraft/THIRD-PARTY.txt", TEXT))}
    wanted = {**built, "usr/share/doc/bridgecraft/LICENSE": source("LICENSE"), "usr/share/doc/bridgecraft/OFL.txt": source("app/assets/OFL.txt")}
    desktop, icon = source("packaging/bridgecraft.desktop"), source("app/assets/icon.png")
    installed = {**wanted, "usr/share/applications/bridgecraft.desktop": desktop, "usr/share/icons/hicolor/256x256/apps/bridgecraft.png": icon}
    same(file("deb").name, deb, installed)
    same(file("rpm").name, in_rpm(file("rpm")), installed)
    same(file("AppImage").name, in_appimage(file("AppImage"), cpu), {**wanted, "AppRun": source("packaging/AppRun", PROGRAM), "bridgecraft.desktop": ("file", TEXT, sha(appimage.desktop(cpu).encode())), "bridgecraft.png": icon, ".DirIcon": icon})
    zsync(file("AppImage.zsync"), file("AppImage"))


def updater(file, keys):
    """Every copy must be able to check the versions after it."""
    with tarfile.open(file) as tar:
        app = next(tar.extractfile(m).read() for m in tar if m.name.split("/")[-1] in ("BridgeCraft", "BridgeCraft.exe"))
    if TEST_MARK in app: refuse(f"{file.name} was built for tests")
    if any(line.encode() not in app for line in release.key_lines(keys)): refuse(f"{file.name} doesn't hold the public keys")


def without_modes(held): return {n: (w[0], w[-1]) for n, w in held.items()}


def check(jobs, keys, built):
    v, jobs = release.version(), pathlib.Path(jobs)
    found = {j.name: {f.name for f in j.iterdir()} for j in jobs.iterdir()}
    if found != release.expected(v): refuse(f"these aren't the files of a release.\nwanted: {release.expected(v)}\nfound: {found}")
    file = lambda job, what: jobs / f"files-{job}" / f"BridgeCraft-{v}-{what}"

    updates = file("mac", "mac-universal.update.tar.gz"), file("windows", "windows-x64.update.tar.gz")
    mac, windows = map(package, updates)
    same("the update for the Mac", mac, package(pathlib.Path(built) / "mac-app/mac-app.tar", owned=False))
    same("the update for Windows", without_modes(windows), without_modes(in_folder(pathlib.Path(built) / "windows-app")))
    for update in updates: updater(update, keys)
    same("the portable .zip", in_zip(file("windows", "windows-x64-portable.zip")), without_modes(windows))
    for cpu in ("x64", "arm64"): linux(lambda kind: file(f"linux-{cpu}", f"linux-{cpu}.{kind}"), cpu)
    return "".join(f"{sha(f.read_bytes())}  {f.name}\n" for f in sorted(jobs.glob("*/*")))


def mac(disk, update):
    held = in_folder(pathlib.Path(disk))
    if held.pop("Applications", None) != ("link", "/Applications"): refuse("the .dmg has no way to Applications")
    same("the .dmg", held, package(pathlib.Path(update)))


def setup(again, exe):
    if pathlib.Path(again).read_bytes() != pathlib.Path(exe).read_bytes(): refuse("the setup program isn't what packaging/windows.nsi makes from the update")


if __name__ == "__main__":
    do = {"release": lambda *a: print(check(*a), end=""), "mac": mac, "setup": setup}.get(sys.argv[1] if sys.argv[1:] else "")
    if not do: sys.exit(__doc__)
    do(*sys.argv[2:])
