#!/usr/bin/env -S python3 -I
"""For the owner, on their own Mac: signs a release that GitHub has built. The private key never
leaves this computer.

  packaging/sign-at-home.py install                   once: keeps a copy of this in ~/BridgeCraft-signing
  ~/BridgeCraft-signing/sign-at-home.py v1.2.3        signs, from the project's folder
  ~/BridgeCraft-signing/sign-at-home.py v1.2.3 --key ANOTHER-KEY     with the spare, if the main key is lost
  ~/BridgeCraft-signing/sign-at-home.py install       shows what the project changed in it, and then takes that

Only the copy signs, and it runs nothing from the project: what comes with a release can't judge
that release. It takes the draft from GitHub, checks where every file comes from, signs, and adds
the signatures to the draft. It stops at the first thing that isn't right, and it never publishes:
that stays your click. It opens none of the downloads. docs/RELEASING.md is the guide.
"""
import os, sys

# Python would look for its libraries beside this file first, and in folders that variables name.
if not sys.flags.isolated: os.execv(sys.executable, [sys.executable, "-I", *sys.argv])
import argparse, difflib, hashlib, pathlib, re, shlex, shutil, subprocess, tempfile, types

REPO = "jasonsutter87/bridgecraft"
# Not a version of BridgeCraft, but what searching by photos downloads: app/src/sight/model.rs.
MODEL = "photo-search-1"
GITHUB = f"https://github.com/{REPO}.git"
WORKFLOW = f"{REPO}/.github/workflows/release.yml"
HERE = pathlib.Path(__file__).resolve().parent
KEPT = pathlib.Path.home().resolve() / "BridgeCraft-signing"
# The one that is run comes last, so that it is only there when the others are.
SCRIPTS = ["make-key.sh", "release.py", "sign-release.sh", "sign-at-home.py"]
ADDED = {"update.json", "update.json.minisig", "SHA256SUMS", "SHA256SUMS.minisig"}
# What decides how a release is built, signed and updated.
SENSITIVE = [".github", "packaging", "core/keys", ":(glob)**/Cargo.toml", "Cargo.lock", ":(glob)**/.cargo/**", ":(glob)**/build.rs", "app/contributors.rs", ":(glob)**/.gitattributes",
             ":(glob)rust-toolchain*", "core/src/update*", "app/src/updates.rs",
             # All that goes online, and what assistants can do.
             "app/src/net.rs", "app/src/streets.rs", "app/src/together", "app/src/remote.rs", "app/src/sight*", "sight", "room", "mcp", "deny.toml", "vendor",
             # What the updater uses. try-sign-at-home.py fails if one is missing.
             "core/src/attributes.rs", "core/src/background.rs", "core/src/disk*", "core/src/entry.rs", "core/src/files.rs", "core/src/fsutil.rs", "core/src/lib.rs", "core/src/library.rs", "core/src/registry.rs", "core/src/words.rs",
             # What starts programs, or makes BridgeCraft start.
             "core/src/access.rs", "core/src/at_login.rs", "core/src/desktop.rs", "core/src/icons.rs", "core/src/limits.rs", "core/src/pdf.rs", "core/src/pictures.rs", "core/src/play.rs", "app/src/adding.rs", "core/src/handoff.rs", "core/src/tray.rs", "core/src/two_cards.rs", "app/src/open_in.rs", "app/src/tray.rs",
             # What opens a page, or talks to one.
             "app/src/about.rs", "app/src/bars.rs", "app/src/map.rs", "app/src/web",
             # What people read before they decide, and the browser version.
             "app/lang", "app/assets", "web",
             "app/src/act.rs", "app/src/app.rs", "app/src/commands.rs", "app/src/lang.rs", "app/src/main.rs", "app/src/widgets.rs"]
# All of a file, also if it or .gitattributes says that it can't be shown.
DIFF = ["diff", "--text", "--no-color", "--no-ext-diff", "--no-textconv", "--no-renames"]
SCREEN = 40
CHANGED = "The draft isn't what you signed. Someone may have changed it. Don't publish it, and delete the draft."


def clean(text): return "".join(c if c.isprintable() or c == "\n" else "?" for c in text.replace("\t", "    "))
def show(text): print(clean(text), flush=True)
def stop(why): sys.exit(clean(f"\nSTOPPED. {why}\nThis script has published nothing."))


def show_all(text):
    """Page by page, if it is more than a screen."""
    try: pager = shlex.split(os.environ.get("PAGER", "")) or ["less"]
    except ValueError: pager = ["less"]
    if text.count("\n") < SCREEN or not shutil.which(pager[0]): return show(text)
    input(f"{len(text.splitlines())} lines follow. Space shows more of them, and q ends it. Press Enter: ")
    # One that fails may have shown nothing.
    if subprocess.run(pager, input=clean(text), text=True).returncode: show(text)


def run(*command):
    return subprocess.run([str(c) for c in command], stdout=subprocess.PIPE, stderr=subprocess.PIPE, encoding="utf-8", errors="replace")


def ask(command, otherwise):
    """What a command says. If it fails, that is the end."""
    done = run(*command)
    if done.returncode: stop(f"{otherwise}\n{done.stderr.strip()}")
    return done.stdout.strip()


def step(number, what): show(f"\n{number} of 9: {what}")
def numbers(tag): return [int(n) for n in tag[1:].split(".")]
def is_version(tag): return re.fullmatch(r"v\d+\.\d+\.\d+", tag)


def bytes_of(folder): return {n: (folder / n).read_bytes() if (folder / n).is_file() else b"" for n in SCRIPTS}


def differences(old, new):
    """Between two versions of the scripts, line by line."""
    lines = lambda held: held.decode("utf-8", "replace").split("\n")
    return "\n".join(line for n in SCRIPTS for line in difflib.unified_diff(lines(old[n]), lines(new[n]), f"yours/{n}", f"the project's/{n}", lineterm=""))


# A Mac finds a folder in upper and lower case.
def is_same(a, b): return a.exists() and b.exists() and a.samefile(b)
def is_kept(): return is_same(HERE, KEPT)


def look_at_kept():
    """Only this person may have been in there."""
    if KEPT.is_symlink() or KEPT.exists() and not KEPT.is_dir(): stop(f"{KEPT} should be a folder of its own, and is a link or a file. Move it away, and then run in the project's folder: packaging/sign-at-home.py install")
    if KEPT.exists() and (KEPT.stat().st_mode & 0o077 or KEPT.stat().st_uid != os.getuid()): stop(f"{KEPT} is open to others, so someone may have changed what is in it. Delete it, and then run in the project's folder: packaging/sign-at-home.py install")


def install(project):
    """The first time from the project. After that the kept copy does it, so that it can't be lied to about what changed."""
    if not is_kept() and not is_same(HERE, project / "packaging"): stop("Run this in the project's folder.")
    if not is_kept() and (KEPT / "sign-at-home.py").exists(): stop(f"You keep a copy already, and only that one may change itself. Run: {KEPT}/sign-at-home.py install")
    new = bytes_of(project / "packaging" if is_kept() else HERE)
    if not all(new.values()): stop("This isn't the project's folder.")
    if is_kept():
        old = bytes_of(KEPT)
        if new == old: return show("Your copy is the same as the project's.")
        show_all(differences(old, new))
        if input("These are the changes. Did you read them, and should your copy take them? Type yes: ").strip().lower() != "yes": stop("Your copy stays as it is.")
    KEPT.mkdir(mode=0o700, exist_ok=True)
    for name, held in new.items():
        part = KEPT / f"{name}.new"
        part.write_bytes(held)
        part.chmod(0o700)
        part.replace(KEPT / name)
    commit = ask(["git", "rev-parse", "HEAD"], "The project has no commit yet.")
    changed = ask(["git", "status", "--porcelain", "--", "packaging"], "This isn't the project's folder.")
    show(f"Kept in {KEPT}, from this commit{', WITH CHANGES that are not in it' if changed else ''}:\n  {commit}\nIt should be the number from step 5 of the guide, which `git rev-parse HEAD` gave you. To sign a release, in the project's folder, with its version:\n  {KEPT}/sign-at-home.py v1.2.3")


def is_mine(project):
    """This copy goes on, whatever the project's says."""
    changed = differences(bytes_of(KEPT), bytes_of(project / "packaging"))
    if not changed: return
    show("The project has OTHER signing scripts than the ones you keep. Yours are used, and these are the differences:")
    show_all(changed)
    show(f"If they are yours and you want them, end this with Ctrl-C and run: {KEPT}/sign-at-home.py install")


def releases():
    """All of them on GitHub: draft or out, the tag, the number, and the page."""
    said = ask(["gh", "api", "--paginate", f"repos/{REPO}/releases?per_page=100", "--jq", '.[] | [if .draft then "draft" else "out" end, .tag_name, .id, .html_url] | @tsv'], "GitHub didn't list the releases.")
    return [line.split("\t") for line in said.splitlines()]


def last_release(tag):
    """Its tag, or None before the first one. This computer's tags must know of no later one."""
    out = [t for kind, t, *_ in releases() if kind == "out" and t != MODEL]
    if any(not is_version(t) for t in out): stop(f"A release has an odd name: {', '.join(out)}")
    here = [t for t in ask(["git", "tag", "--list", "v*"], "This isn't the project's folder.").splitlines() if is_version(t) and t != tag]
    last, mine = (max(tags, key=numbers, default=None) for tags in (out, here))
    if mine and (not last or numbers(mine) > numbers(last)):
        stop(f"This computer has the tag {mine}, but the last release on GitHub is {last or 'none'}. If {mine} was published, someone deleted it: look into that first.\nIf you are sure that it never was, delete the tag here and start again: git tag -d {mine}")
    return last


def files_will_stay():
    """Once it is published, nobody can put other files in the release."""
    said = run("gh", "api", f"repos/{REPO}/immutable-releases", "--jq", ".enabled").stdout.strip()
    if said == "false": stop("Immutable releases are off, so the files could be changed after you publish. Turn them on under Settings > General > Releases, and start again.")
    show("Nobody can change its files once it is published." if said == "true" else "GitHub didn't say whether immutable releases are on. Look under Settings > General > Releases.")


def the_draft(tag):
    """Its number and page. With two, one could be signed and the other published."""
    found = [(kind, about) for kind, t, *about in releases() if t == tag]
    if any(kind == "out" for kind, _ in found): stop(f"{tag} is published already, and not by this script. If that wasn't you, someone else is in your GitHub account.")
    pages = [about for _, about in found]
    if not pages: stop(f"There is no draft for {tag}. Is the Release workflow done?")
    if len(pages) > 1: stop(f"There are {len(pages)} drafts for {tag}. Delete them all, and run the workflow's job `draft` again:\n" + "\n".join(p for _, p in pages))
    return pages[0]


def on_github(tag, commit):
    """Fails unless GitHub's tag is this commit. Gives main's."""
    refs = dict(reversed(line.split("\t")) for line in ask(["git", "ls-remote", GITHUB, f"refs/tags/{tag}", f"refs/tags/{tag}^{{}}", "refs/heads/main"], "GitHub can't be reached.").splitlines())
    if refs.get(f"refs/tags/{tag}^{{}}", refs.get(f"refs/tags/{tag}")) != commit: stop(f"GitHub's {tag} isn't the commit that you tagged. Someone may have changed it. Don't sign or publish this.")
    return refs.get("refs/heads/main", "")


def right_commit(tag):
    """The commit that you tagged, GitHub's tag and what is in this folder are the same."""
    if ask(["git", "status", "--porcelain"], "This isn't the project's folder."): stop("Some files in this folder aren't as they were committed. `git status` lists them.")
    commit = ask(["git", "rev-parse", "--verify", f"refs/tags/{tag}^{{commit}}"], f"There is no tag {tag} on this computer. Use the one where you made it.")
    if ask(["git", "rev-parse", "HEAD"], "") != commit: stop(f"This folder isn't at {tag}. Run: git switch --detach {tag}")
    main = on_github(tag, commit)
    ask(["git", "fetch", "--quiet", "--no-tags", GITHUB, "refs/heads/main"], "GitHub's main can't be fetched.")
    if run("git", "merge-base", "--is-ancestor", commit, main).returncode: stop(f"{tag} isn't on main.")
    ready = [f for f in ask(["git", "ls-files", "-z"], "The files can't be listed.").split("\0") if "__pycache__" in f.split("/") or f.endswith((".pyc", ".pyo"))]
    if ready: stop(f"The project has programs that a list of changes doesn't show. They don't belong there:\n" + "\n".join(ready))
    return commit


def higher(tag, last):
    version = release.version()
    if tag != f"v{version}": stop(f"Cargo.toml says {version}, and you asked for {tag}.")
    if last and numbers(tag) <= numbers(last): stop(f"{version} isn't higher than the last release, {last}.")
    show(f"The last release was {last or 'none: this is the first one'}. This one is {version}.")
    if input("Type its number to go on: ").strip() != version: stop("That isn't the number.")


def have_read(tag, last, commit):
    """Whether the changes are good, only a person can say."""
    if last: ask(["git", "rev-parse", "--verify", f"refs/tags/{last}^{{commit}}"], f"The tag {last} isn't on this computer. Run: git fetch origin tag {last}")
    log = ask(["git", "log", "--no-color", "--no-decorate", "--format=%h %as %an: %s", f"{last}..{tag}" if last else tag], "The changes can't be listed.")
    show_all(log)
    show(f"{len(log.splitlines())} changes since {last or 'the start of the project'}.")
    if last:
        show("\nIn how releases are built, signed and updated, line by line:")
        show_all(ask(["git", *DIFF, "--stat=120", "--patch", last, tag, "--", *SENSITIVE], "The changes can't be listed.") or "Nothing changed.")
        question = "Do you know all of these changes, and are they yours?"
    else:
        show(f"This is the first release, so all of it is new. Nobody can read that here. Instead, compare this commit with the number from step 5 of the guide, which `git rev-parse HEAD` gave you:\n  {commit}")
        question = "Is it the same one?"
    if input(f"{question} Type yes: ").strip().lower() != "yes": stop("Look into that first, then start again.")


def fetch(tag, into, wanted):
    """Exactly the files wanted, from the draft."""
    names = ask(["gh", "release", "view", tag, "--repo", REPO, "--json", "assets", "--jq", ".assets[].name"], f"There is no draft for {tag}.").splitlines()
    if sorted(names) != sorted(wanted):
        extra = set(names) - wanted
        hint = "\nIf you stopped in the middle before, delete these from the draft and start again." if extra and extra <= ADDED else ""
        stop(f"The draft doesn't have the right files.\nmissing: {', '.join(sorted(wanted - set(names))) or 'none'}\ntoo many: {', '.join(sorted(extra)) or 'none'}{hint}")
    into.mkdir(mode=0o700)
    ask(["gh", "release", "download", tag, "--repo", REPO, "--dir", into], "The draft can't be downloaded.")
    if {f.name for f in into.iterdir() if f.is_file() and not f.is_symlink()} != wanted or len(list(into.iterdir())) != len(wanted): stop("The download isn't what the draft lists.")
    return sums(into)


def sums(folder): return {f.name: hashlib.sha256(f.read_bytes()).hexdigest() for f in sorted(folder.iterdir())}


def built_by_us(tag, commit, files):
    for f in sorted(files.iterdir()):
        ask(["gh", "attestation", "verify", f, "--repo", REPO, "--signer-workflow", WORKFLOW, "--source-ref", f"refs/tags/{tag}",
             "--source-digest", commit, "--signer-digest", commit, "--deny-self-hosted-runners"], f"GitHub doesn't confirm that it built {f.name} from {commit[:10]}. Don't sign this.")
        show(f"  {f.name}")


def last_look(tag, commit, number, signed):
    """Until the very end. GitHub knows the SHA-256 of what it holds, so nothing is downloaded a third time."""
    on_github(tag, commit)
    held = ask(["gh", "api", f"repos/{REPO}/releases/{number}", "--jq", ".assets[] | [.name, .digest] | @tsv"], "The draft is gone.")
    # The last line has no tab if its SHA-256 is empty.
    held = dict((line.split("\t") + [""])[:2] for line in held.splitlines())
    if the_draft(tag)[0] != number or held.keys() != signed.keys(): stop(CHANGED)
    if not all(held.values()): stop(f"GitHub has no SHA-256 of some files yet, so the last look can't be finished. Nothing looks wrong. Wait a few minutes, delete {', '.join(sorted(ADDED))} from the draft, and try again.")
    if held != {n: f"sha256:{s}" for n, s in signed.items()}: stop(CHANGED)


def sign(project, files, checked, key):
    show("minisign asks for the key's password, twice: for the updates, and for the lists of them.\nNothing shows while you type.")
    about = {**os.environ, "SUMS": "".join(f"{s}  {n}\n" for n, s in checked.items())}
    about.pop("UPDATE_KEY_PASSWORD", None)
    if subprocess.run([KEPT / "sign-release.sh", files, project / "core/keys", key], env=about).returncode: stop("It isn't signed. The message above says why.")
    signed = sums(files)
    if set(signed) != set(checked) | ADDED or any(signed[n] != s for n, s in checked.items()): stop("A file changed while it was being signed.")
    return signed


def sign_release(project, tag, key):
    if not is_kept(): stop(f"This is the project's script, and only the copy that you keep outside it signs.\nThe first time, make that copy: packaging/sign-at-home.py install\nThen run: {KEPT}/sign-at-home.py {tag}")
    if not is_version(tag): stop("Say which release, such as v1.2.3.")
    if not all(bytes_of(KEPT).values()): stop(f"Your copy isn't complete, perhaps because installing it was cut off. Run: {KEPT}/sign-at-home.py install")
    for tool, how in (("gh", "brew install gh"), ("minisign", "brew install minisign")):
        if not shutil.which(tool): stop(f"{tool} isn't installed. Run: {how}")
    if not key.is_file(): stop(f"There is no key at {key}. docs/SIGNING.md says where it goes.")

    step(1, "the commit is the one that you tagged")
    commit = right_commit(tag)
    show(commit)
    is_mine(project)
    step(2, "the version")
    last = last_release(tag)
    higher(tag, last)
    files_will_stay()
    step(3, "what changed")
    have_read(tag, last, commit)
    with tempfile.TemporaryDirectory(prefix="bridgecraft-") as work:
        files, again = pathlib.Path(work) / "files", pathlib.Path(work) / "again"
        step(4, "downloading the draft")
        number, _ = the_draft(tag)
        checked = fetch(tag, files, set().union(*release.expected(tag[1:]).values()))
        step(5, "GitHub built each file from that commit")
        built_by_us(tag, commit, files)
        step(6, "signing, on this computer")
        signed = sign(project, files, checked, key)
        step(7, "adding the signatures to the draft")
        on_github(tag, commit)
        ask(["gh", "release", "upload", tag, "--repo", REPO, *(files / n for n in sorted(ADDED))], "They can't be added.")
        step(8, "downloading the draft again, and comparing")
        if the_draft(tag)[0] != number or fetch(tag, again, set(signed)) != signed: stop(CHANGED)
        ask(["gh", "release", "edit", tag, "--repo", REPO, "--title", f"BridgeCraft {tag[1:]}"], "It is signed, but its title still says that it isn't. Change that on its page.")
    step(9, "a last look at the tag and the draft")
    last_look(tag, commit, number, signed)
    show(f"{tag} is signed, and is still a draft. Try the file for your own computer, then choose Publish:\n{the_draft(tag)[1]}")


def main():
    global release
    say = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    say.add_argument("what", metavar="install or v0.1.1")
    say.add_argument("--key", type=pathlib.Path, default=pathlib.Path.home() / "BridgeCraft-keys/main.key")
    told = say.parse_args()
    # These would send `gh` to another place.
    for name in ("GH_HOST", "GH_REPO"): os.environ.pop(name, None)
    look_at_kept()
    project = pathlib.Path(ask(["git", "rev-parse", "--show-toplevel"], "Run this in the project's folder.")).resolve()
    key = told.key.absolute()
    os.chdir(project)
    if told.what == "install": return install(project)
    os.environ["BRIDGECRAFT_PROJECT"] = str(project)
    # From its text: `import` would prefer a compiled one that lies beside it.
    release = types.ModuleType("release")
    if (HERE / "release.py").exists(): exec(compile((HERE / "release.py").read_bytes(), "release.py", "exec"), release.__dict__)
    sign_release(project, told.what, key)


if __name__ == "__main__":
    try: main()
    except (KeyboardInterrupt, EOFError): stop("You ended it.")
    except OSError as e: stop(f"A file or program can't be used: {e}")
