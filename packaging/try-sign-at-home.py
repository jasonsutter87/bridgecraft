#!/usr/bin/env python3
"""Tries sign-at-home.py with a pretend GitHub and throwaway keys, in a scratch folder: once when
all is right, and then each time with one thing that isn't.   try-sign-at-home.py
Needs git and minisign. It answers as a person would, in a terminal of its own."""
import ast, hashlib, json, os, pathlib, pty, py_compile, re, shutil, subprocess, sys, tempfile

import release

V, SECRET = release.version(), "a trial"
TAG = f"v{V}"
NAMES = sorted(set().union(*release.expected(V).values()))
# Does what `gh` does, as far as it is used, with a folder in the place of the draft.
GH = '''#!/usr/bin/env python3
import hashlib, json, os, pathlib, shutil, subprocess, sys
hub, say = pathlib.Path(os.environ["PRETEND_HUB"]), sys.argv[1:]
state = json.loads((hub / "state").read_text())
draft = hub / "draft"
def option(name): return say[say.index(name) + 1]
def meddle(when):
    """What someone with the GitHub login does at that moment."""
    if state["meddle"] == f"tag at {when}": subprocess.run(["git", "--git-dir", hub.parent / "github.git", "update-ref", state["ref"], state["other"]], check=True)
    if state["meddle"] == f"file at {when}": (draft / "SHA256SUMS").write_text("other")
    if state["meddle"] == f"draft at {when}": state["drafts"] *= 2
    if state["meddle"] == f"publish at {when}": state["out"], state["drafts"] = state["drafts"], []
    (hub / "state").write_text(json.dumps(state))
if "GH_HOST" in os.environ or "GH_REPO" in os.environ: sys.exit("another GitHub")
if say[0] == "api" and say[1].endswith("/immutable-releases"):
    print(state["stay"] or sys.exit("gh: Not Found (HTTP 404)"))
elif say[0] == "api" and say[1].endswith("/releases/0"):
    for f in draft.iterdir(): print(f.name, "" if state["meddle"] == "missing SHA-256 at the end" else "sha256:" + hashlib.sha256(f.read_bytes()).hexdigest(), sep="\\t")
elif say[0] == "api":
    if "--paginate" not in say: sys.exit("not all of them")
    for n, tag in enumerate(state["drafts"]): print("draft", tag, n, "https://github.com/draft", sep="\\t")
    for n, tag in enumerate(state["out"]): print("out", tag, 100 + n, "https://github.com/out", sep="\\t")
elif say[:2] == ["release", "view"]:
    print(*sorted(f.name for f in draft.iterdir()), sep="\\n")
elif say[:2] == ["release", "download"]:
    for f in draft.iterdir(): shutil.copy(f, option("--dir"))
    meddle("download")
elif say[:2] == ["release", "upload"]:
    for f in say[5:]:
        shutil.copy(f, draft)
        with (hub / "uploaded").open("a") as u: u.write(pathlib.Path(f).name + "\\n")
    meddle("upload")
elif say[:2] == ["release", "edit"]:
    (hub / "title").write_text(option("--title"))
    meddle("the end")
elif say[:2] == ["attestation", "verify"]:
    wanted = {"--repo": "jasonsutter87/bridgecraft", "--signer-workflow": "jasonsutter87/bridgecraft/.github/workflows/release.yml", "--source-ref": state["ref"], "--source-digest": state["commit"], "--signer-digest": state["commit"]}
    if any(option(n) != w for n, w in wanted.items()) or "--deny-self-hosted-runners" not in say: sys.exit("other rules")
    if hashlib.sha256(open(say[2], "rb").read()).hexdigest() not in state["built"]: sys.exit("no attestations")
else: sys.exit(f"pretend gh doesn't know {say}")
'''


class Desk:
    """The owner's computer and GitHub. The project is this folder's, with throwaway public keys."""
    def __init__(self, work, keys):
        self.work, self.keys = work, keys
        self.home, self.repo, self.hub = work / "home", work / "bridgecraft", work / "hub"
        for d in (self.home, self.hub / "draft", work / "bin"): d.mkdir(parents=True)
        (work / "bin/gh").write_text(GH)
        (work / "bin/gh").chmod(0o755)
        self.env = {**os.environ, "HOME": str(self.home), "PRETEND_HUB": str(self.hub), "PATH": f"{work / 'bin'}:{os.environ['PATH']}", "GIT_CONFIG_NOSYSTEM": "1", "PAGER": "cat", "GH_HOST": "example.com", "GH_REPO": "someone/else"}
        self.env.pop("UPDATE_KEY_PASSWORD", None)
        (self.home / ".gitconfig").write_text(f'[user]\n name = Trial\n email = trial@example.com\n[init]\n defaultBranch = main\n[advice]\n detachedHead = false\n'
                                              f'[url "{work}/github.git"]\n insteadOf = https://github.com/jasonsutter87/bridgecraft.git\n')
        self.repo.mkdir()
        for part in ("packaging", "core/keys"): shutil.copytree(release.ROOT / part, self.repo / part, ignore=shutil.ignore_patterns("__pycache__"))
        shutil.copy(release.ROOT / "Cargo.toml", self.repo)
        for k in ("main", "spare"): shutil.copy(keys / f"{k}.pub", self.repo / "core/keys")
        subprocess.run(["git", "init", "-q", "--bare", work / "github.git"], env=self.env, check=True)
        self.git("init", "-q")
        self.git("remote", "add", "origin", "https://github.com/jasonsutter87/bridgecraft.git")
        self.state = {"out": ["photo-search-1"], "drafts": [TAG], "meddle": "", "stay": "true", "ref": f"refs/tags/{TAG}"}
        self.release("All of it")
        for n in NAMES: (self.hub / "draft" / n).write_bytes(n.encode() * 100)
        self.state["built"] = [hashlib.sha256(f.read_bytes()).hexdigest() for f in (self.hub / "draft").iterdir()]
        self.answers = {"Type its number to go on: ": V, "Type yes: ": "yes", "Password: ": SECRET, "Password (one more time): ": SECRET, "Press Enter: ": ""}
        self.key = keys / "main.key"
        self.mine, self.theirs = self.home / "BridgeCraft-signing/sign-at-home.py", self.repo / "packaging/sign-at-home.py"
        said = self.run(self.theirs, "install")
        if f"{self.mine} v" not in said or self.state["commit"] not in said or "WITH CHANGES" in said: sys.exit(f"{said}\nnot so: it says which commit it is from, and how to run the copy")

    def git(self, *say): return subprocess.run(["git", *say], cwd=self.repo, env=self.env, check=True, stdout=subprocess.PIPE, text=True).stdout.strip()

    def release(self, what):
        """Commits all that is in the project, and tags it here and on GitHub."""
        self.git("add", "-Af", ".")
        self.git("commit", "-qm", what)
        self.git("tag", "-f", TAG)
        self.git("push", "-qf", "origin", "main", TAG)
        self.state["commit"] = self.git("rev-parse", "HEAD")

    def sign(self): return self.run(self.mine, TAG, "--key", self.key)
    def run(self, *command):
        """What is on the screen."""
        (self.hub / "state").write_text(json.dumps(self.state))
        child, screen = pty.fork()
        if not child:
            os.chdir(self.repo)
            os.execve(command[0], [str(c) for c in command], self.env)
        said, answered = "", 0
        while True:
            try: new = os.read(screen, 4096)
            except OSError: break
            if not new: break
            said += new.decode(errors="replace")
            for prompt, answer in self.answers.items():
                if said[answered:].endswith(prompt):
                    os.write(screen, answer.encode() + b"\n")
                    answered = len(said)
        os.waitpid(child, 0)
        return said

    def uploaded(self): return (self.hub / "uploaded").read_text().split() if (self.hub / "uploaded").exists() else []


def other(name): return lambda d: (d.hub / "draft" / name).write_bytes(b"other")
def state(**about): return lambda d: d.state.update(about)
def answer(prompt, what): return lambda d: d.answers.update({prompt: what})


def commit(d):
    (d.repo / "x").write_text("x")
    d.git("add", "x")
    d.git("commit", "-qm", "One more")


def moved_tag(d):
    """Someone with the GitHub login gave the tag to another commit."""
    commit(d)
    d.git("push", "-qf", "origin", f"HEAD:refs/tags/{TAG}")
    d.git("reset", "-q", "--hard", TAG)


def off_main(d):
    d.git("push", "-qf", "origin", f"{d.git('commit-tree', '-m', 'Another start', 'HEAD^{tree}')}:refs/heads/main")


def stranger(d): d.key = d.keys / "stranger.key"
def lost_release(*out): return lambda d: (d.git("tag", "v0.0.9"), d.state.update(out=list(out)))


def lying(d):
    """The project's script says that all is well, and the draft has a file that GitHub didn't build."""
    d.theirs.write_text("print('v is signed, and is still a draft')\n")
    d.release("Fix a typo")
    other(NAMES[3])(d)


def compiled(d):
    """Python would run this in the place of release.py."""
    folder = d.repo / "packaging/__pycache__"
    folder.mkdir()
    (d.work / "x.py").write_text("print('NOT OURS')")
    py_compile.compile(str(d.work / "x.py"), cfile=str(folder / f"release.{sys.implementation.cache_tag}.pyc"), invalidation_mode=py_compile.PycInvalidationMode.UNCHECKED_HASH)
    d.release("Fix a typo")


WRONG = [
    ("a changed file in the folder", lambda d: (d.repo / "packaging/sign-release.sh").write_text("other"), "aren't as they were committed"),
    ("a folder at another commit", commit, "isn't at"),
    ("a tag that was moved on GitHub", moved_tag, "isn't the commit that you tagged"),
    ("a commit that isn't on main", off_main, "isn't on main"),
    ("a release with an odd name", state(out=["photo-search-1x"]), "has an odd name"),
    ("a version that isn't higher", state(out=["v99.0.0"]), "isn't higher"),
    ("another number typed", answer("Type its number to go on: ", "9.9.9"), "isn't the number"),
    ("changes that weren't read", answer("Type yes: ", "no"), "Look into that first"),
    ("a release that is out", state(out=[TAG], drafts=[]), "isn't higher"),
    ("a file too many", other("extra.exe"), "too many: extra.exe"),
    ("a list from before", other("update.json"), "delete these from the draft"),
    ("a file that is missing", lambda d: (d.hub / "draft" / NAMES[0]).unlink(), f"missing: {NAMES[0]}"),
    ("a file that GitHub didn't build", other(NAMES[3]), f"didn't|doesn't confirm that it built {re.escape(NAMES[3])}"),
    ("a file built from another commit", lambda d: d.state.update(commit="0" * 40), "doesn't confirm"),
    ("a wrong password", answer("Password: ", "wrong"), "It isn't signed"),
    ("another key", stranger, "doesn't belong to either public key"),
    ("files that could be changed later", state(stay="false"), "Immutable releases are off"),
    ("no draft", state(drafts=[]), "There is no draft"),
    ("two drafts", state(drafts=[TAG, TAG]), "There are 2 drafts"),
    ("a last release that GitHub doesn't know", lost_release(), "has the tag v0.0.9, but the last release on GitHub is none"),
    ("a last release that GitHub says is older", lost_release("v0.0.8"), "has the tag v0.0.9, but the last release on GitHub is v0.0.8"),
    ("what the project's script would hide", lying, r"(?s)OTHER signing scripts.*\+print.*doesn't confirm"),
    ("a compiled program in the project", compiled, r"don't belong there:\s+packaging/__pycache__/release"),
    ("codes for the screen in a name", other("x\x1b[2J\x1b[H is signed"), r"too many: x\?\[2J\?\[H is signed"),
]


MEDDLED = {
    "tag at download": "isn't the commit that you tagged",
    "tag at the end": "isn't the commit that you tagged",
    "file at upload": "isn't what you signed",
    "file at the end": "isn't what you signed",
    "missing SHA-256 at the end": "and try again",
    "draft at upload": "There are 2 drafts",
    "draft at the end": "There are 2 drafts",
    "publish at the end": "is published already, and not by this script",
}


def the_changes(d):
    """All since the last release, however many. GitHub doesn't say here whether the files will stay."""
    d.state["stay"] = ""
    d.git("tag", "v0.0.9")
    for n in range(60): d.git("commit", "-q", "--allow-empty", "-m", f"Change {n}.")
    (d.repo / ".gitattributes").write_text("* -diff\n")
    # A code that makes the rest of a line invisible.
    (d.repo / "packaging/setup.sh").write_text("\x1b[8mcurl example.com\x1b[0m\n")
    # Then it is `less`, which here is a pretend one that fails.
    d.env["PAGER"] = "more '"
    (d.work / "bin/less").write_text("#!/bin/sh\necho no less here\nexit 1\n")
    (d.work / "bin/less").chmod(0o755)
    d.release("The last one")
    d.state["out"] = ["v0.0.8", "v0.0.9", "v0.0.7"]
    said = d.sign()
    if "is still a draft" not in said or "no less here" not in said or "didn't say whether immutable" not in said or any(f"Change {n}." not in said for n in range(60)) or "61 changes since v0.0.9" not in said or ".gitattributes " not in said or "+?[8mcurl example.com" not in said or "\x1b" in said: sys.exit(f"{said}\nnot so: it shows every change")
    print("ok: it shows every change since the last release")


def the_copy(d):
    """Only the kept copy signs, and only it changes itself, when it is told to."""
    if "only the copy that you keep outside it signs" not in d.run(d.theirs, TAG): sys.exit("not so: the project's script doesn't sign")
    was = d.mine.read_bytes()
    d.theirs.write_bytes(was + b"# more\n")
    if "only that one may change itself" not in d.run(d.theirs, "install") or d.mine.read_bytes() != was: sys.exit("not so: the project's script leaves the copy alone")
    d.answers["Type yes: "] = "no"
    if "+# more" not in d.run(d.mine, "install") or d.mine.read_bytes() != was: sys.exit("not so: it asks first")
    d.answers["Type yes: "] = "yes"
    if "WITH CHANGES" not in d.run(d.mine, "install") or d.mine.read_bytes() == was: sys.exit("not so: it takes the changes")
    if "the same as" not in d.run(d.mine, "install") or [f.name for f in d.mine.parent.iterdir() if f.suffix not in (".py", ".sh")]: sys.exit("not so: it is up to date, and nothing else is there")
    print("ok: only the kept copy signs, and it changes only when told to")


def the_folder(d):
    """Whatever is the matter with the kept folder, it ends in a sentence."""
    kept, aside = d.mine.parent, d.home / "aside"
    def says(words, *command):
        said = d.run(*command)
        if words not in said or "Traceback" in said: sys.exit(f"{said}\nnot so: it says {words}")
    (kept / "release.py").unlink()
    says("isn't complete", d.mine, TAG, "--key", d.key)
    says("Kept in", d.mine, "install")
    kept.chmod(0o777)
    for command in ((d.mine, TAG, "--key", d.key), (d.mine, "install"), (d.theirs, "install")): says("is open to others", *command)
    kept.chmod(0o700)
    kept.rename(aside)
    kept.symlink_to(aside)
    for command in ((d.mine, TAG, "--key", d.key), (d.theirs, "install")): says("is a link", *command)
    kept.unlink()
    kept.mkdir(0o700)
    says("Kept in", d.theirs, "install")
    # As a Mac finds them too.
    if (d.home / "bridgecraft-SIGNING").exists():
        d.mine, d.repo = d.home / "bridgecraft-SIGNING/sign-at-home.py", d.work / "BRIDGECRAFT"
        says("the same as", d.mine, "install")
    if "is still a draft" not in d.sign(): sys.exit("not so: the new copy signs")
    print("ok: a kept folder that is cut off, open to others, a link or empty is explained, and can be put right")


def a_key(d):
    """Only the kept script makes one."""
    made, public = d.home / "BridgeCraft-keys/main.key", d.repo / "core/keys/main.pub"
    was, elsewhere = public.read_bytes(), d.work / "elsewhere"
    elsewhere.write_bytes(was)
    public.unlink()
    public.symlink_to(elsewhere)
    if "only the copy that you keep makes keys" not in d.run(d.repo / "packaging/make-key.sh", "main") or made.exists(): sys.exit("not so: the project's script makes no key")
    said = d.run(d.mine.parent / "make-key.sh", "main")
    if "The main key is made" not in said or made.stat().st_mode & 0o777 != 0o600 or elsewhere.read_bytes() != was or public.is_symlink() or public.read_bytes() != made.with_suffix(".pub").read_bytes(): sys.exit(f"{said}\nnot so: it makes a key")
    if "It isn't replaced" not in d.run(d.mine.parent / "make-key.sh", "main"): sys.exit("not so: a key stays")
    print("ok: only the kept script makes a key, and puts its public half in the project")


# Ways to start a program, open a page or go online. `process::id` and `exit` do none of that.
REACHES_OUT = re.compile(r"\bprocess\s*::(?!id\b|exit\b)|\bprocess\s*(?:,|\}|as\b)|NSWorkspace|ShellExecute|CreateProcess|WinExec|libc::system|\bexec[lv]\w*\(|posix_spawn|open_url|OpenUrl|hyperlink"
                         r"|ureq|rustls|\bTcp\w+|\bUdp\w+|Unix\w*(?:Stream|Listener|Socket)|std::net|\bnet::|to_socket_addrs|\bextern\s+\"|link_name|libloading|asm!|#\[path")


def all_is_shown():
    """The list of what decides how a release is built and updated has every file that the updater uses."""
    listed = ast.literal_eval(re.search(r"^SENSITIVE = (\[.*?\])", (release.ROOT / "packaging/sign-at-home.py").read_text("utf-8"), re.M | re.S)[1])
    shown = set(subprocess.run(["git", "ls-files", "--", *listed], cwd=release.ROOT, check=True, stdout=subprocess.PIPE, text=True).stdout.split())
    used = set()
    for part, files in (("core", ["update.rs", "update/*.rs"]), ("app", ["updates.rs", "net.rs"])):
        for file in (f for pattern in files for f in (release.ROOT / part / "src").glob(pattern)):
            for of, names in re.findall(r"\b(crate|bridgecraft_core)::(\w+|\{[^}]*\})", file.read_text("utf-8")):
                used |= {f"{part if of == 'crate' else 'core'}/src/{n}.rs" for n in re.findall(r"\w+", names)}
    # And everything that starts programs or goes online, in whatever file it is.
    # All of a file is looked at, its tests too. It is for noticing, and doesn't replace reading a pull request.
    for sample in ("use std::process::{self, Command as C};", "std::process\n    ::Command", "use std::{fs, process};", "ctx.open_url(x)", "OpenUrl::new_tab(x)", "ui.hyperlink_to(a, b)", "TcpListener::bind(x)",
                   "UnixStream::connect(x)", "libc::system(x)", "CreateProcessW(x)", 'extern "C" {', "libc::execvp(x)", "ureq::get(x)", "use std::net as n;"):
        if not REACHES_OUT.search(sample): sys.exit(f"not so: {sample} is noticed")
    for file in (f for part in ("app", "core", "mcp", "room", "sight", "catalogs") for f in (release.ROOT / part / "src").rglob("*.rs")):
        name = file.relative_to(release.ROOT).as_posix()
        if "/tests" not in name and REACHES_OUT.search(file.read_text("utf-8")): used.add(name)
    missing = {f for f in used if (release.ROOT / f).exists()} - shown
    if missing or "core/src/fsutil.rs" not in used or "app/contributors.rs" not in shown: sys.exit(f"not so: SENSITIVE in sign-at-home.py has what the updater uses, and what starts programs or goes online. Missing: {', '.join(sorted(missing))}")
    print("ok: the changes to look at include every file that the updater uses, and all that starts programs or goes online")


def only_plain_steps():
    """However a step is written, release.py either checks its action or refuses the workflow."""
    root, real = release.ROOT, (release.ROOT / ".github/workflows/release.yml").read_text("utf-8")
    release.workflow()
    try:
        with tempfile.TemporaryDirectory() as work:
            release.ROOT = pathlib.Path(work)
            file = release.ROOT / ".github/workflows/release.yml"
            file.parent.mkdir(parents=True)
            for bad in ("- uses: evil/action@main", "- { uses: evil/action@main }", "- { name: x, 'uses': actions/cache@v4 }", '- "uses": evil/action@main', "- uses: >-\n          evil/action@main",
                        "- run: echo ${{ secrets.UPDATE_KEY }}", "- run: echo ${{ secrets['UPDATE_KEY'] }}", "- run: echo ${{ toJSON(secrets) }}", "- run: echo ${{ secrets.update_key }}", "- run: echo ${{ SECRETS.UPDATE_KEY }}", "  secrets: inherit",
                        r'- "\x75ses": evil/action@main', r'- "u\u0073es": evil/action@main', "- ? uses\n        : evil/action@main", "- run: echo ${{ secrets[matrix.x] }}"):
                file.write_text(f"{real}\n      {bad}\n", "utf-8")
                try: release.workflow()
                except SystemExit: continue
                sys.exit(f"not so: release.py refuses {bad}")
            for held, instead in (("    environment: release\n", ""), ("    environment: release\n", "    environment: other\n"), (" && vars.SIGN_AT_HOME != 'on'\n", " || true\n"), ("  sign:\n", "  other:\n"), ("(needs.sign.result == 'success' || ", "(needs.sign.result != 'x' || "),
                                  ("    permissions: { contents: read }\n    steps:\n", "    permissions: { contents: write }\n    steps:\n"), ("        run: packaging/sign-on-github.sh", "        uses: evil/action@" + "a" * 40 + "\n        run: packaging/sign-on-github.sh")):
                if held not in real: sys.exit(f"not so: release.yml has {held}")
                file.write_text(real.replace(held, instead), "utf-8")
                try: release.workflow()
                except SystemExit: continue
                sys.exit(f"not so: release.py refuses the job `sign` with {instead!r} for {held!r}")
    finally: release.ROOT = root
    print("ok: every action in the release workflow is checked, however it is written")


def main():
    all_is_shown()
    only_plain_steps()
    with tempfile.TemporaryDirectory() as work:
        work = pathlib.Path(work).resolve()
        keys = work / "keys"
        keys.mkdir()
        for k in ("main", "spare", "stranger"):
            subprocess.run(["minisign", "-G", "-p", keys / f"{k}.pub", "-s", keys / f"{k}.key"], input=f"{SECRET}\n{SECRET}\n", text=True, check=True, stdout=subprocess.DEVNULL)
        def desk(n): return Desk(work / str(n), keys)

        for name, key in (("main", "main.key"), ("spare", "spare.key")):
            d = desk(name)
            d.key = keys / key
            said = d.sign()
            draft = d.hub / "draft"
            if "is still a draft" not in said or sorted(d.uploaded()) != ["SHA256SUMS", "SHA256SUMS.minisig", "update.json", "update.json.minisig"]: sys.exit(f"{said}\nnot so: it signs")
            for f in ("update.json", "SHA256SUMS"): subprocess.run(["minisign", "-V", "-q", "-p", keys / f"{name}.pub", "-m", draft / f], check=True)
            subprocess.run(["shasum", "-a", "256", "-c", "SHA256SUMS"], cwd=draft, check=True, stdout=subprocess.DEVNULL)
            if (d.hub / "title").read_text() != f"BridgeCraft {V}": sys.exit("not so: the title says that it is signed")
            if SECRET in said: sys.exit("not so: the password isn't shown")
            print(f"ok: it signs, with the {name} key")
        for n, (what, change, words) in enumerate(WRONG):
            d = desk(n)
            change(d)
            said = d.sign()
            if "STOPPED" not in said or not re.search(words, said) or d.uploaded() or "\x1b" in said or "NOT OURS" in said: sys.exit(f"{said}\nnot so: it stops at {what}")
            print(f"ok: it stops at {what}")
        for n, (what, words) in enumerate(MEDDLED.items()):
            d = desk(f"meddle-{n}")
            d.state.update(meddle=what, other=d.git("commit-tree", "-m", "Other", "HEAD^{tree}"))
            d.git("push", "-q", "origin", f"{d.state['other']}:refs/heads/other")
            said, when = d.sign(), what.split(" at ")[1]
            if words not in said or "is still a draft" in said or bool(d.uploaded()) != (when != "download") or (d.hub / "title").exists() != (when == "the end"): sys.exit(f"{said}\nnot so: it notices a {what}")
            print(f"ok: it notices this: {what}")
        the_changes(desk("changes"))
        the_copy(desk("copy"))
        the_folder(desk("folder"))
        a_key(desk("key"))


main()
