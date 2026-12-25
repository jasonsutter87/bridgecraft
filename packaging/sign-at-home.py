#!/usr/bin/env python3
"""For the owner, on their own Mac: signs a release that GitHub has built. The private key never
leaves this computer.

  packaging/sign-at-home.py v0.1.1
  packaging/sign-at-home.py v0.1.1 --key ANOTHER-KEY     the spare one, if the main key is lost

It takes the draft from GitHub, checks where every file comes from, signs, and adds the
signatures to the draft. It stops at the first thing that isn't right, and it never publishes:
that stays your click. It opens none of the downloads. docs/RELEASING.md is the guide.
"""
import argparse, hashlib, os, pathlib, re, shutil, subprocess, sys, tempfile

import release

REPO = "jasonsutter87/bridgecraft"
WORKFLOW = f"{REPO}/.github/workflows/release.yml"
ADDED = {"update.json", "update.json.minisig", "SHA256SUMS", "SHA256SUMS.minisig"}
# What decides how a release is built and signed.
SENSITIVE = [".github", "packaging", "core/keys", "Cargo.toml"]


def stop(why): sys.exit(f"\nSTOPPED. {why}\nNothing was published.")


def run(*command):
    return subprocess.run([str(c) for c in command], cwd=release.ROOT, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)


def ask(command, otherwise):
    """What a command says. If it fails, that is the end."""
    done = run(*command)
    if done.returncode: stop(f"{otherwise}\n{done.stderr.strip()}")
    return done.stdout.strip()


def step(number, what): print(f"\n{number} of 9: {what}", flush=True)
def numbers(version): return [int(n) for n in version.split(".")]
def show(text): print("".join(c if c.isprintable() or c == "\n" else "?" for c in text))


def last_release():
    """Its tag, or None before the first one."""
    done = run("gh", "api", f"repos/{REPO}/releases/latest", "--jq", ".tag_name")
    if done.returncode and "404" not in done.stderr: stop(f"GitHub didn't say what the last release is.\n{done.stderr.strip()}")
    tag = "" if done.returncode else done.stdout.strip()
    if tag and not re.fullmatch(r"v\d+\.\d+\.\d+", tag): stop(f"The last release has an odd name: {tag}")
    return tag or None


def right_commit(tag):
    """The commit that you tagged, GitHub's tag and what is in this folder are the same."""
    if ask(["git", "status", "--porcelain"], "This isn't the project's folder."): stop("Some files in this folder aren't as they were committed. `git status` lists them.")
    commit = ask(["git", "rev-parse", "--verify", f"refs/tags/{tag}^{{commit}}"], f"There is no tag {tag} on this computer. Use the one where you made it.")
    if ask(["git", "rev-parse", "HEAD"], "") != commit: stop(f"This folder isn't at {tag}. Run: git switch --detach {tag}")
    url = f"https://github.com/{REPO}.git"
    refs = dict(reversed(line.split("\t")) for line in ask(["git", "ls-remote", url, f"refs/tags/{tag}", f"refs/tags/{tag}^{{}}", "refs/heads/main"], "GitHub can't be reached.").splitlines())
    if refs.get(f"refs/tags/{tag}^{{}}", refs.get(f"refs/tags/{tag}")) != commit: stop(f"GitHub's {tag} isn't the commit that you tagged. Someone may have changed it. Don't sign this.")
    ask(["git", "fetch", "--quiet", "--no-tags", url, "refs/heads/main"], "GitHub's main can't be fetched.")
    if run("git", "merge-base", "--is-ancestor", commit, refs.get("refs/heads/main", "")).returncode: stop(f"{tag} isn't on main.")
    return commit


def higher(tag, last):
    version = release.version()
    if tag != f"v{version}": stop(f"Cargo.toml says {version}, and you asked for {tag}.")
    if last and numbers(version) <= numbers(last[1:]): stop(f"{version} isn't higher than the last release, {last}.")
    print(f"The last release was {last or 'none: this is the first one'}. This one is {version}.")
    if input("Type its number to go on: ").strip() != version: stop("That isn't the number.")


def have_read(tag, last):
    """The scripts that run here came with this commit too, so only a person can say that they are good."""
    if last: ask(["git", "rev-parse", "--verify", f"refs/tags/{last}^{{commit}}"], f"The tag {last} isn't on this computer. Run: git fetch origin tag {last}")
    since = f"{last}..{tag}" if last else tag
    show(ask(["git", "log", "--oneline", "--no-decorate", *([] if last else ["-20"]), since], "The changes can't be listed."))
    if last: show("\nChanges in how releases are built and signed:\n" + (ask(["git", "diff", "--stat", last, tag, "--", *SENSITIVE], "The changes can't be listed.") or "none"))
    print(f"\nTo read them: git diff {last} {tag} -- {' '.join(SENSITIVE)}" if last else "\nThis is the first release, so all of it is new.")
    if input("Do you know all of these changes, and are they yours? Type yes: ").strip().lower() != "yes": stop("Read them first, then start again.")


def fetch(tag, into, wanted):
    """Exactly the files wanted, from the draft."""
    about = ask(["gh", "release", "view", tag, "--repo", REPO, "--json", "isDraft,assets", "--jq", "(.isDraft|tostring), .assets[].name"], f"There is no draft for {tag}. Is the Release workflow done?").splitlines()
    if about[0] != "true": stop(f"{tag} is published already.")
    if sorted(about[1:]) != sorted(wanted):
        extra = set(about[1:]) - wanted
        hint = "\nIf you stopped in the middle before, delete these from the draft and start again." if extra and extra <= ADDED else ""
        stop(f"The draft doesn't have the right files.\nmissing: {', '.join(sorted(wanted - set(about[1:]))) or 'none'}\ntoo many: {', '.join(sorted(extra)) or 'none'}{hint}")
    into.mkdir(mode=0o700)
    ask(["gh", "release", "download", tag, "--repo", REPO, "--dir", into], "The draft can't be downloaded.")
    if {f.name for f in into.iterdir() if f.is_file() and not f.is_symlink()} != wanted or len(list(into.iterdir())) != len(wanted): stop("The download isn't what the draft lists.")
    return sums(into)


def sums(folder): return {f.name: hashlib.sha256(f.read_bytes()).hexdigest() for f in sorted(folder.iterdir())}


def built_by_us(tag, commit, files):
    for f in sorted(files.iterdir()):
        ask(["gh", "attestation", "verify", f, "--repo", REPO, "--signer-workflow", WORKFLOW, "--source-ref", f"refs/tags/{tag}",
             "--source-digest", commit, "--signer-digest", commit, "--deny-self-hosted-runners"], f"GitHub doesn't confirm that it built {f.name} from {commit[:10]}. Don't sign this.")
        print(f"  {f.name}")


def sign(files, checked, key):
    print("minisign asks for the key's password, twice: for the updates, and for the lists of them.\nNothing shows while you type.", flush=True)
    about = {**os.environ, "SUMS": "".join(f"{s}  {n}\n" for n, s in checked.items())}
    about.pop("UPDATE_KEY_PASSWORD", None)
    if subprocess.run([release.ROOT / "packaging/sign-release.sh", files, release.ROOT / "core/keys", key], env=about).returncode: stop("It isn't signed. The message above says why.")
    signed = sums(files)
    if set(signed) != set(checked) | ADDED or any(signed[n] != s for n, s in checked.items()): stop("A file changed while it was being signed.")
    return signed


def main():
    say = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    say.add_argument("tag")
    say.add_argument("--key", type=pathlib.Path, default=pathlib.Path.home() / "BridgeCraft-keys/main.key")
    told = say.parse_args()
    tag, key = told.tag, told.key.absolute()
    if not re.fullmatch(r"v\d+\.\d+\.\d+", tag): stop("Say which release, such as v0.1.1.")
    for tool, how in (("gh", "brew install gh"), ("minisign", "brew install minisign")):
        if not shutil.which(tool): stop(f"{tool} isn't installed. Run: {how}")
    if not key.is_file(): stop(f"There is no key at {key}. docs/SIGNING.md says where it goes.")

    step(1, "the commit is the one that you tagged")
    commit = right_commit(tag)
    print(commit)
    step(2, "the version")
    last = last_release()
    higher(tag, last)
    step(3, "what changed")
    have_read(tag, last)
    with tempfile.TemporaryDirectory(prefix="bridgecraft-") as work:
        files, again = pathlib.Path(work) / "files", pathlib.Path(work) / "again"
        step(4, "downloading the draft")
        checked = fetch(tag, files, set().union(*release.expected(tag[1:]).values()))
        step(5, "GitHub built each file from that commit")
        built_by_us(tag, commit, files)
        step(6, "signing, on this computer")
        signed = sign(files, checked, key)
        step(7, "adding the signatures to the draft")
        ask(["gh", "release", "upload", tag, "--repo", REPO, *(files / n for n in sorted(ADDED))], "They can't be added.")
        step(8, "downloading the draft again, and comparing")
        if fetch(tag, again, set(signed)) != signed: stop("The draft isn't what you signed. Someone may have changed it. Don't publish it, and delete the draft.")
        step(9, "done")
    print(f"{tag} is signed, and is still a draft. Try the file for your own computer, then choose Publish:\nhttps://github.com/{REPO}/releases")


if __name__ == "__main__":
    try: main()
    except (KeyboardInterrupt, EOFError): stop("You ended it.")
