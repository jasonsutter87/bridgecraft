#!/usr/bin/env python3
"""What the release workflow needs to know and check. It compiles nothing.

  release.py version              the version, from Cargo.toml
  release.py pack FOLDER FILE     an update package of what is in FOLDER
  release.py keys FOLDER          fails unless main.pub and spare.pub are two real keys
  release.py workflow             fails if release.yml uses a cache, an action that isn't pinned, or the key for updates outside the job `sign`
  release.py match FOLDER [all]   fails unless the files in FOLDER have the SHA-256 in $SUMS
  release.py notes                what CHANGELOG.md says about this version
  release.py changes              what is new since the last release, for the owner to read. Fails if this one isn't higher
  release.py private PROGRAM…     fails if a program names the home folder of who built it
  release.py switch               fails if SIGNING, which is in $SWITCH, is on
  release.py signing              fails unless everything for Apple and Microsoft is set
  release.py manifest FOLDER      writes update.json from the packages and their signatures
  release.py signatures FILE FOLDER    the other way: from an update.json of this version, the signature of each package
"""
import ast, base64, gzip, hashlib, json, os, pathlib, re, subprocess, sys, tarfile

# The project. The copy that the owner keeps outside it is told where that is.
ROOT = pathlib.Path(os.environ.get("BRIDGECRAFT_PROJECT") or pathlib.Path(__file__).resolve().parent.parent)
# Copies older than this can't go to the new version by themselves. So far, all can.
OLDEST = "0.0.0"


def version():
    v = re.search(r'^version = "(.*)"$', (ROOT / "Cargo.toml").read_text("utf-8"), re.M)[1]
    if not re.fullmatch(r"(0|[1-9]\d*)(\.(0|[1-9]\d*)){2}", v): sys.exit(f"the version should be like 1.2.3: {v}")
    return v


def updates(v): return {p: f"BridgeCraft-{v}-{p}.update.tar.gz" for p in ("mac-universal", "windows-x64")}


def expected(v):
    """The files that each job hands over."""
    names = {"files-mac": ["mac-universal.dmg", "mac-universal.update.tar.gz"],
             "files-windows": ["windows-x64-setup.exe", "windows-x64-portable.zip", "windows-x64.update.tar.gz"],
             **{f"files-linux-{cpu}": [f"linux-{cpu}.{kind}" for kind in ("AppImage", "AppImage.zsync", "deb", "rpm")] for cpu in ("x64", "arm64")}}
    return {job: {f"BridgeCraft-{v}-{n}" for n in files} for job, files in names.items()}


def match(folder, whole=None):
    """Against the lines of SHA256SUMS that check.py gave, in the variable SUMS."""
    sums = {name: s for s, name in (line.split("  ") for line in os.environ["SUMS"].splitlines() if line)}
    found = {f.name: hashlib.sha256(f.read_bytes()).hexdigest() for f in pathlib.Path(folder).iterdir() if f.is_file() and not f.is_symlink() or sys.exit(f"{f} isn't a file")}
    wrong = sorted(n for n in found if found[n] != sums.get(n))
    if wrong or not found: sys.exit(f"these aren't the files that were checked: {', '.join(wrong) or 'there are none'}")
    if whole and set(found) != set().union(*expected(version()).values()): sys.exit(f"these aren't all the files of a release: {', '.join(sorted(found))}")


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


def workflow():
    """What another run left in GitHub's cache must not end up in a release. The signing action keeps one unless told.
    This is against mistakes. It can't stop someone who changes it as well: what does is reading the changes."""
    text = (ROOT / ".github/workflows/release.yml").read_text("utf-8")
    # Only the plain way of writing a step is read here, so there may be no other: no letters
    # written as numbers, and no keys in quotes or after a question mark.
    if re.search(r"\\[xuU]", text) or re.search(r"^[ \t]*(?:-[ \t]+)*(?:\?[ \t]|[\"'][^\"'\n]*[\"'][ \t]*:)", text, re.M): sys.exit("release.yml: a name is written in a way that this can't read")
    plain = len(re.findall(r"^ *(?:- +)?uses: *\S", text, re.M))
    if plain != len(re.findall(r"\buses\b[\"']? *:", text)): sys.exit("release.yml: a step names its action in another way than on a line of its own")
    for step in re.split(r"^ +- ", text, flags=re.M):
        uses = re.search(r"^(?: *)uses: *(\S+)", step, re.M)
        if not uses: continue
        if "cache@" in uses[1] or uses[1].startswith("azure/artifact-signing-action@") and not re.search(r"^ +cache-dependencies: false\b", step, re.M): sys.exit(f"release.yml: this step uses a cache:\n{step}")
        if not re.search(r"@[0-9a-f]{40}$", uses[1]): sys.exit(f"release.yml: {uses[1]} isn't pinned to a commit")
    said = re.sub(r"^ *#.*$", "", text, flags=re.M)
    key = re.findall(r"\$\{\{ secrets\.UPDATE_KEY(?:_PASSWORD)? \}\}", said)
    if len(re.findall("secrets", said, re.I)) != len(key) + len(re.findall(r"\$\{\{ secrets\.(?:APPLE|AZURE)_[A-Z_]+ \}\}", said)): sys.exit("release.yml: only the secrets for signing belong here")
    signs = re.search(r"^  sign:\n((?:    .*\n|\n)*)", said, re.M)
    signs = signs[1] if signs else ""
    # Nothing that was built or that comes from elsewhere may run beside the key, and only the owner lets it start.
    lines = ["    if: github.ref_type == 'tag' && vars.SIGN_AT_HOME != 'on'", "    environment: release", "    permissions: { contents: read }"]
    if len(key) != 2 or any(k not in signs for k in key) or any(f"{line}\n" not in signs for line in lines): sys.exit("release.yml: the key for updates belongs in the job `sign` and nowhere else, only for a tag, and only after the owner approved")
    # A refusal, or a signing that failed, may not end in a draft that looks right.
    if "    if: ${{ !cancelled() && github.ref_type == 'tag' && needs.plan.result == 'success' && needs.check.result == 'success' && needs.try-mac.result == 'success' && needs.try-windows.result == 'success' && needs.try-linux.result == 'success' && (needs.sign.result == 'success' || needs.sign.result == 'skipped' && vars.SIGN_AT_HOME == 'on') }}\n" not in said: sys.exit("release.yml: the job `draft` has to wait for the signing")
    others = [u for u in re.findall(r"uses: *(\S+)@", signs) if u not in ("actions/checkout", "actions/download-artifact", "actions/upload-artifact")]
    if others: sys.exit(f"release.yml: the job `sign` uses {', '.join(others)}, beside the key")


def private(*programs):
    home = os.path.expanduser("~")
    for program in programs:
        held = pathlib.Path(program).read_bytes()
        found = [re.search(rb"[ -~]*" + re.escape(h.encode(how)) + rb"[ -~]*", held) for h in (home, home.replace("\\", "/")) for how in ("utf-8", "utf-16-le")]
        if any(found): sys.exit(f"{program} names a home folder: {next(f for f in found if f)[0][:300]}")


def switch():
    """What Apple and Microsoft sign can't be compared with what was built yet, so it stays off until check.py can do that."""
    said = os.environ.get("SWITCH", "")
    if said == "on": sys.exit("SIGNING is on, but packaging/check.py can't compare signed programs with what was built yet. docs/SIGNING.md says what is missing. Until then: gh variable delete SIGNING")
    if said not in ("", "off"): sys.exit(f"The variable SIGNING is '{said}'. It should be off, or not be there")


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


def changes():
    """What the owner reads before they approve. Whether it is right, only they can say."""
    git = lambda *say: subprocess.run(["git", "-C", str(ROOT), *say], check=True, stdout=subprocess.PIPE).stdout.decode("utf-8", "replace").rstrip()
    numbers = lambda tag: [int(n) for n in tag[1:].split(".")]
    this = f"v{version()}"
    others = [t for t in git("tag", "--list", "v*").splitlines() if re.fullmatch(r"v\d+\.\d+\.\d+", t) and t != this]
    last = max(others, key=numbers, default=None)
    if last and numbers(this) <= numbers(last): sys.exit(f"{this} isn't higher than {last}")
    # The list that signing at home shows too. Read from its text, because it starts Python again when it is run.
    listed = re.search(r"^SENSITIVE = (\[.*?\])", (ROOT / "packaging/sign-at-home.py").read_text("utf-8"), re.M | re.S)
    span = f"{last}..HEAD" if last else "HEAD"
    # Indented, so that it stays plain text on the page, whatever a commit is called.
    plain = lambda text: "\n".join("    " + "".join(c if c.isprintable() else "?" for c in line) for line in text.splitlines()) or "    Nothing."
    print(f"## {this}: read this before you approve\n\nThe commit is `{git('rev-parse', 'HEAD')}`. The last release was {last or 'none'}.\n\nChanges since then:\n")
    print(plain(git("log", "--no-color", "--no-decorate", "--format=%h %as %an: %s", span)))
    if last:
        print("\nWhat changed in how releases are built, signed and updated, and in what goes online or starts programs:\n")
        print(plain(git("diff", "--no-color", "--no-ext-diff", "--no-renames", "--stat=120", last, "HEAD", "--", *ast.literal_eval(listed[1]))))
        # What runs beside the key comes from this very tag, so all of that is shown here.
        beside = plain(git("diff", "--text", "--no-color", "--no-ext-diff", "--no-textconv", "--no-renames", last, "HEAD", "--", ".github", "packaging", "core/keys"))
        if len(beside.encode()) > 700_000: beside = "    It is too long for this page. Read it with the link below."
        print(f"\nLine by line, what builds and signs this release, and our public keys. **Read this one:** it runs beside the key.\n\n<details><summary>Show it</summary>\n\n{beside}\n\n</details>")
        print(f"\n[Every line of the rest](https://github.com/jasonsutter87/bridgecraft/compare/{last}...{this})")
    print("\nIf you didn't start this release, or don't know one of these changes, choose **Reject**.")


def signatures(file, folder):
    says, v = json.loads(pathlib.Path(file).read_text("utf-8")), version()
    if says["product"] != "BridgeCraft" or says["version"] != v or {p: a["name"] for p, a in says["packages"].items()} != updates(v): sys.exit(f"this isn't about {v}")
    for about in says["packages"].values():
        package = pathlib.Path(folder) / about["name"]
        if package.stat().st_size != about["size"]: sys.exit(f"{about['name']} has another size")
        package.with_name(f"{about['name']}.minisig").write_text(about["signature"], "utf-8")


def manifest(folder):
    v, folder = version(), pathlib.Path(folder)
    package = lambda name: {"name": name, "size": (folder / name).stat().st_size, "signature": (folder / f"{name}.minisig").read_text("utf-8")}
    says = {"product": "BridgeCraft", "version": v, "from": OLDEST, "packages": {p: package(n) for p, n in updates(v).items()}}
    (folder / "update.json").write_text(json.dumps(says, indent=1) + "\n", "utf-8")


DO = {"version": lambda: print(version()), "pack": pack, "keys": keys, "match": match, "workflow": workflow, "notes": notes, "switch": switch, "signing": signing, "private": private, "manifest": manifest, "signatures": signatures, "changes": changes}
if __name__ == "__main__":
    if len(sys.argv) < 2 or sys.argv[1] not in DO: sys.exit(__doc__)
    DO[sys.argv[1]](*sys.argv[2:])
