#!/usr/bin/env python3
"""What the release workflow needs to know and check. It compiles nothing.

  release.py version              the version, from Cargo.toml
  release.py pack FOLDER FILE     an update package of what is in FOLDER
  release.py keys FOLDER          fails unless main.pub and spare.pub are two real keys
  release.py check FOLDER KEYS    fails unless FOLDER has exactly the files of a release
  release.py workflow             fails if release.yml uses a cache, or an action that isn't pinned
  release.py notes                what CHANGELOG.md says about this version
  release.py private PROGRAM…     fails if a program names the home folder of who built it
  release.py signing              fails unless everything for Apple and Microsoft is set
  release.py manifest FOLDER      writes update.json from the packages and their signatures
"""
import base64, gzip, json, os, pathlib, re, sys, tarfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
# Copies older than this can't go to the new version by themselves. So far, all can.
OLDEST = "0.0.0"
# The first bytes of each kind of file.
KINDS = {".gz": b"\x1f\x8b", ".zip": b"PK\3\4", ".exe": b"MZ", ".AppImage": b"\x7fELF", ".deb": b"!<arch>\n", ".rpm": b"\xed\xab\xee\xdb"}
# Compiled in for tests only, by the feature `test-updates`.
TEST_MARK = b"BRIDGECRAFT_TEST_UPDATES"


def version():
    v = re.search(r'^version = "(.*)"$', (ROOT / "Cargo.toml").read_text("utf-8"), re.M)[1]
    if not re.fullmatch(r"(0|[1-9]\d*)(\.(0|[1-9]\d*)){2}", v): sys.exit(f"the version should be like 1.2.3: {v}")
    return v


def updates(v): return {p: f"BridgeCraft-{v}-{p}.update.tar.gz" for p in ("mac-universal", "windows-x64")}


def expected(v):
    people = ["mac-universal.dmg", "windows-x64-setup.exe", "windows-x64-portable.zip"]
    people += [f"linux-{cpu}.{kind}" for cpu in ("x64", "arm64") for kind in ("AppImage", "deb", "rpm")]
    return sorted([f"BridgeCraft-{v}-{n}" for n in people] + list(updates(v).values()))


def pack(folder, file):
    """Only plain files and folders, in an order and with dates that don't change."""
    def plain(entry):
        if not (entry.isfile() or entry.isdir()): sys.exit(f"not a plain file: {entry.name}")
        entry.uid = entry.gid = entry.mtime = 0
        entry.uname = entry.gname = ""
        entry.mode = 0o755 if entry.isdir() or entry.mode & 0o100 or entry.name.endswith(".exe") else 0o644
        return entry
    with open(file, "wb") as out, gzip.GzipFile(filename="", mode="wb", fileobj=out, mtime=0) as gz, \
            tarfile.open(fileobj=gz, mode="w", format=tarfile.USTAR_FORMAT) as tar:
        for f in sorted(pathlib.Path(folder).iterdir()): tar.add(f, f.name, filter=plain)


def key_lines(folder):
    return [(pathlib.Path(folder) / f"{k}.pub").read_text("utf-8").splitlines()[1].strip() for k in ("main", "spare")]


def keys(folder):
    lines = key_lines(folder)
    for name, line in zip(("main", "spare"), lines):
        try: raw = base64.b64decode(line, validate=True)
        except ValueError: raw = b""
        if len(raw) != 42 or raw[:2] != b"Ed": sys.exit(f"{folder}/{name}.pub holds no real key yet. docs/SIGNING.md says how to make one.")
    if lines[0] == lines[1]: sys.exit("the main key and the spare are the same")


def check(folder, key_folder):
    v, folder = version(), pathlib.Path(folder)
    found = sorted(f.name for f in folder.iterdir())
    if found != expected(v): sys.exit(f"not the files of a release.\nmissing: {set(expected(v)) - set(found)}\nextra: {set(found) - set(expected(v))}")
    for f in folder.iterdir():
        start = KINDS.get(f.suffix, b"")
        with f.open("rb") as opened:
            if opened.read(len(start)) != start: sys.exit(f"{f.name} isn't what its name says")
    # Every copy must be able to check the versions after it.
    for name in updates(v).values():
        with tarfile.open(folder / name) as tar:
            app = next(tar.extractfile(m).read() for m in tar if m.name.split("/")[-1] in ("BridgeCraft", "BridgeCraft.exe"))
        if TEST_MARK in app: sys.exit(f"{name} was built for tests")
        if any(line.encode() not in app for line in key_lines(key_folder)): sys.exit(f"{name} doesn't hold the public keys")


def workflow():
    """What another run left in GitHub's cache must not end up in a release. The signing action keeps one unless told."""
    text = (ROOT / ".github/workflows/release.yml").read_text("utf-8")
    for step in re.split(r"^ +- ", text, flags=re.M):
        uses = re.search(r"^(?: *)uses: *(\S+)", step, re.M)
        if not uses: continue
        if "cache@" in uses[1] or uses[1].startswith("azure/artifact-signing-action@") and not re.search(r"^ +cache-dependencies: false\b", step, re.M): sys.exit(f"release.yml: this step uses a cache:\n{step}")
        if not re.search(r"@[0-9a-f]{40}$", uses[1]): sys.exit(f"release.yml: {uses[1]} isn't pinned to a commit")


def private(*programs):
    home = os.path.expanduser("~")
    for program in programs:
        held = pathlib.Path(program).read_bytes()
        found = [re.search(rb"[ -~]*" + re.escape(h.encode(how)) + rb"[ -~]*", held) for h in (home, home.replace("\\", "/")) for how in ("utf-8", "utf-16-le")]
        if any(found): sys.exit(f"{program} names a home folder: {next(f for f in found if f)[0][:300]}")


def signing():
    """Both or neither, so that Mac and Windows get it together. docs/SIGNING.md has the list."""
    names = [f"APPLE_{n}" for n in ("CERTIFICATE", "CERTIFICATE_PASSWORD", "SIGNING_IDENTITY", "ID", "PASSWORD", "TEAM_ID")]
    names += [f"AZURE_{n}" for n in ("TENANT_ID", "CLIENT_ID", "CLIENT_SECRET", "SIGNING_ENDPOINT", "SIGNING_ACCOUNT", "SIGNING_PROFILE")]
    missing = [n for n in names if not os.environ.get(n, "").strip()]
    if missing: sys.exit(f"SIGNING is on, but these are missing: {', '.join(missing)}")


def notes():
    said = re.search(rf"^## {re.escape(version())}\n(.*?)(?=^## |\Z)", (ROOT / "CHANGELOG.md").read_text("utf-8"), re.M | re.S)
    if not said: sys.exit(f"CHANGELOG.md has no section for {version()}")
    print(said[1].strip())


def manifest(folder):
    v, folder = version(), pathlib.Path(folder)
    package = lambda name: {"name": name, "size": (folder / name).stat().st_size, "signature": (folder / f"{name}.minisig").read_text("utf-8")}
    says = {"product": "BridgeCraft", "version": v, "from": OLDEST, "packages": {p: package(n) for p, n in updates(v).items()}}
    (folder / "update.json").write_text(json.dumps(says, indent=1) + "\n", "utf-8")


DO = {"version": lambda: print(version()), "pack": pack, "keys": keys, "check": check, "workflow": workflow, "notes": notes, "signing": signing, "private": private, "manifest": manifest}
if __name__ == "__main__":
    if len(sys.argv) < 2 or sys.argv[1] not in DO: sys.exit(__doc__)
    DO[sys.argv[1]](*sys.argv[2:])
