#!/usr/bin/env python3
"""Says whether the libraries in vendor/ are the published ones with vendor/changes.patch and nothing else.
  packaging/vendored.py          checks them. GitHub does this for every change
  packaging/vendored.py write    writes the patch anew, after a change to the copies"""
import hashlib, io, pathlib, subprocess, sys, tarfile, tempfile, urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent
CRATES = {
    "accesskit_atspi_common": ("0.21.2", "49d8189d4f4ea662799d2ecfc5274643d6c00ae0537f3b117e59cb71674ebb0a"),
    "accesskit_unix": ("0.24.2", "f3306042385f495780540ed0689c8caf3b976b13a6caccda93be9b745417060e"),
}
# Not published yet. Git makes sure that a commit is what its name says.
ATSPI, COMMIT = "https://github.com/odilia-app/atspi", "f17d9336d570e04059874953deec0dd44091d7ee"
FOLDERS = ["atspi", "atspi-common", "atspi-proxies"]
# What isn't needed to build them.
LEFT_OUT = ["tests", "examples", "benches", "xml", "Cargo.lock", "Cargo.toml.orig", ".cargo_vcs_info.json"]


def crate(name, into):
    version, sha256 = CRATES[name]
    request = urllib.request.Request(f"https://static.crates.io/crates/{name}/{name}-{version}.crate", headers={"User-Agent": "bridgecraft-check"})
    with urllib.request.urlopen(request, timeout=60) as r: data = r.read()
    if hashlib.sha256(data).hexdigest() != sha256: sys.exit(f"The download of {name} isn't the published library.")
    with tarfile.open(fileobj=io.BytesIO(data)) as t:
        t.extractall(into, [m for m in t if m.name.split("/")[1] not in LEFT_OUT], filter="data")
    (into / f"{name}-{version}").rename(into / name)


def atspi(into, scratch):
    git = lambda *a: subprocess.run(["git", "-C", scratch, *a], check=True, stdout=subprocess.PIPE).stdout
    git("init", "-q")
    git("fetch", "-q", "--depth", "1", ATSPI, COMMIT)
    with tarfile.open(fileobj=io.BytesIO(git("archive", COMMIT, *FOLDERS))) as t:
        t.extractall(into, [m for m in t if (m.name.split("/") + [""])[1] not in LEFT_OUT], filter="data")


def difference():
    with tempfile.TemporaryDirectory() as d:
        d = pathlib.Path(d)
        for n in ("a", "b", "git"): (d / n).mkdir()
        for name in CRATES: crate(name, d / "a")
        atspi(d / "a", d / "git")
        for f in (ROOT / "vendor").iterdir():
            if f.name not in ("README.md", "changes.patch"): subprocess.run(["cp", "-R", f, d / "b"], check=True)
        # Also shows files that are new, gone or not text.
        r = subprocess.run(["git", "-c", "core.fileMode=false", "diff", "--no-index", "--no-ext-diff", "--no-color", "--no-renames", "--text", "--abbrev=12", "a", "b"], cwd=d, stdout=subprocess.PIPE)
        if r.returncode not in (0, 1): sys.exit("The two can't be compared.")
        return r.stdout


patch = ROOT / "vendor/changes.patch"
if sys.argv[1:] == ["write"]: patch.write_bytes(difference())
elif sys.argv[1:]: sys.exit(__doc__)
elif difference() != patch.read_bytes(): sys.exit("not so: vendor/ has the published libraries with vendor/changes.patch and nothing else")
else: print("ok: vendor/ has the published libraries with vendor/changes.patch and nothing else")
