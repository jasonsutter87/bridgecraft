#!/usr/bin/env python3
"""Says whether vendor/zbus is the published library with vendor/zbus.patch and nothing else.
  packaging/vendored.py          checks it. GitHub does this for every change
  packaging/vendored.py write    writes the patch anew, after a change to the copy"""
import hashlib, io, pathlib, subprocess, sys, tarfile, tempfile, urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent
NAME, SHA256 = "zbus-5.19.0", "5db4be7c075cb421e4b7ee645541604239bd243ba7c357511f4ff3a74b555907"
# Not needed to build it.
LEFT_OUT = ["tests", "examples", "benches", "Cargo.lock", "Cargo.toml.orig", ".cargo_vcs_info.json"]


def published(into):
    request = urllib.request.Request(f"https://static.crates.io/crates/zbus/{NAME}.crate", headers={"User-Agent": "bridgecraft-check"})
    with urllib.request.urlopen(request, timeout=60) as r: crate = r.read()
    if hashlib.sha256(crate).hexdigest() != SHA256: sys.exit("The download isn't the published library.")
    with tarfile.open(fileobj=io.BytesIO(crate)) as t:
        t.extractall(into, [m for m in t if m.name.split("/")[1] not in LEFT_OUT], filter="data")
    (into / NAME).rename(into / "a")


def difference():
    with tempfile.TemporaryDirectory() as d:
        d = pathlib.Path(d)
        published(d)
        subprocess.run(["cp", "-R", ROOT / "vendor/zbus", d / "b"], check=True)
        # Also shows files that are new, gone or not text.
        r = subprocess.run(["git", "-c", "core.fileMode=false", "diff", "--no-index", "--no-ext-diff", "--no-color", "--no-renames", "--text", "--abbrev=12", "a", "b"], cwd=d, stdout=subprocess.PIPE)
        if r.returncode not in (0, 1): sys.exit("The two can't be compared.")
        return r.stdout


patch = ROOT / "vendor/zbus.patch"
if sys.argv[1:] == ["write"]: patch.write_bytes(difference())
elif sys.argv[1:]: sys.exit(__doc__)
elif difference() != patch.read_bytes(): sys.exit("not so: vendor/zbus is the published library with vendor/zbus.patch and nothing else")
else: print("ok: vendor/zbus is the published library with vendor/zbus.patch and nothing else")
