#!/usr/bin/env python3
"""Tries sign-at-home.py with a pretend GitHub and throwaway keys, in a scratch folder: once when
all is right, and then each time with one thing that isn't.   try-sign-at-home.py
Needs git and minisign. It answers as a person would, in a terminal of its own."""
import hashlib, json, os, pathlib, pty, re, shutil, subprocess, sys, tempfile

import release

V, SECRET = release.version(), "a trial"
TAG = f"v{V}"
NAMES = sorted(set().union(*release.expected(V).values()))
# Does what `gh` does, as far as it is used, with a folder in the place of the draft.
GH = '''#!/usr/bin/env python3
import hashlib, json, os, pathlib, shutil, sys
hub, say = pathlib.Path(os.environ["PRETEND_HUB"]), sys.argv[1:]
state = json.loads((hub / "state").read_text())
draft = hub / "draft"
def option(name): return say[say.index(name) + 1]
if say[0] == "api":
    if not state["last"]: sys.exit("gh: Not Found (HTTP 404)")
    print(state["last"])
elif say[:2] == ["release", "view"]:
    print("true" if state["draft"] else "false", *sorted(f.name for f in draft.iterdir()), sep="\\n")
elif say[:2] == ["release", "download"]:
    for f in draft.iterdir(): shutil.copy(f, option("--dir"))
elif say[:2] == ["release", "upload"]:
    for f in say[5:]:
        shutil.copy(f, draft)
        with (hub / "uploaded").open("a") as u: u.write(pathlib.Path(f).name + "\\n")
    if state["meddle"]: (draft / "SHA256SUMS").write_text("other")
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
        self.env = {**os.environ, "HOME": str(self.home), "PRETEND_HUB": str(self.hub), "PATH": f"{work / 'bin'}:{os.environ['PATH']}", "GIT_CONFIG_NOSYSTEM": "1", "PYTHONDONTWRITEBYTECODE": "1"}
        self.env.pop("UPDATE_KEY_PASSWORD", None)
        (self.home / ".gitconfig").write_text(f'[user]\n name = Trial\n email = trial@example.com\n[init]\n defaultBranch = main\n[advice]\n detachedHead = false\n'
                                              f'[url "{work}/github.git"]\n insteadOf = https://github.com/jasonsutter87/bridgecraft.git\n')
        self.repo.mkdir()
        for part in ("packaging", "core/keys"): shutil.copytree(release.ROOT / part, self.repo / part, ignore=shutil.ignore_patterns("__pycache__"))
        shutil.copy(release.ROOT / "Cargo.toml", self.repo)
        for k in ("main", "spare"): shutil.copy(keys / f"{k}.pub", self.repo / "core/keys")
        subprocess.run(["git", "init", "-q", "--bare", work / "github.git"], env=self.env, check=True)
        self.git("init", "-q")
        self.git("add", ".")
        self.git("commit", "-qm", "All of it")
        self.git("tag", TAG)
        self.git("remote", "add", "origin", "https://github.com/jasonsutter87/bridgecraft.git")
        self.git("push", "-q", "origin", "main", TAG)
        for n in NAMES: (self.hub / "draft" / n).write_bytes(n.encode() * 100)
        self.state = {"last": None, "draft": True, "meddle": False, "ref": f"refs/tags/{TAG}", "commit": self.git("rev-parse", "HEAD"),
                      "built": [hashlib.sha256(f.read_bytes()).hexdigest() for f in (self.hub / "draft").iterdir()]}
        self.answers = {"Type its number to go on: ": V, "Type yes: ": "yes", "Password: ": SECRET}
        self.key = keys / "main.key"

    def git(self, *say): return subprocess.run(["git", *say], cwd=self.repo, env=self.env, check=True, stdout=subprocess.PIPE, text=True).stdout.strip()

    def sign(self):
        """What is on the screen, and how it ended."""
        (self.hub / "state").write_text(json.dumps(self.state))
        child, screen = pty.fork()
        if not child: os.execve(sys.executable, [sys.executable, str(self.repo / "packaging/sign-at-home.py"), TAG, "--key", str(self.key)], self.env)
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
        return said, os.waitstatus_to_exitcode(os.waitpid(child, 0)[1]) if hasattr(os, "waitstatus_to_exitcode") else 0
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


WRONG = [
    ("a changed file in the folder", lambda d: (d.repo / "packaging/sign-release.sh").write_text("other"), "aren't as they were committed"),
    ("a folder at another commit", commit, "isn't at"),
    ("a tag that was moved on GitHub", moved_tag, "isn't the commit that you tagged"),
    ("a commit that isn't on main", off_main, "isn't on main"),
    ("a version that isn't higher", state(last=TAG), "isn't higher"),
    ("another number typed", answer("Type its number to go on: ", "9.9.9"), "isn't the number"),
    ("changes that weren't read", answer("Type yes: ", "no"), "Read them first"),
    ("a release that is out", state(draft=False), "published already"),
    ("a file too many", other("extra.exe"), "too many: extra.exe"),
    ("a list from before", other("update.json"), "delete these from the draft"),
    ("a file that is missing", lambda d: (d.hub / "draft" / NAMES[0]).unlink(), f"missing: {NAMES[0]}"),
    ("a file that GitHub didn't build", other(NAMES[3]), f"didn't|doesn't confirm that it built {re.escape(NAMES[3])}"),
    ("a file built from another commit", lambda d: d.state.update(commit="0" * 40), "doesn't confirm"),
    ("a wrong password", answer("Password: ", "wrong"), "It isn't signed"),
    ("another key", stranger, "doesn't belong to either public key"),
]


def main():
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
            said, _ = d.sign()
            draft = d.hub / "draft"
            if "is still a draft" not in said or sorted(d.uploaded()) != ["SHA256SUMS", "SHA256SUMS.minisig", "update.json", "update.json.minisig"]: sys.exit(f"{said}\nnot so: it signs")
            for f in ("update.json", "SHA256SUMS"): subprocess.run(["minisign", "-V", "-q", "-p", keys / f"{name}.pub", "-m", draft / f], check=True)
            subprocess.run(["shasum", "-a", "256", "-c", "SHA256SUMS"], cwd=draft, check=True, stdout=subprocess.DEVNULL)
            if SECRET in said: sys.exit("not so: the password isn't shown")
            print(f"ok: it signs, with the {name} key")
        for n, (what, change, words) in enumerate(WRONG):
            d = desk(n)
            change(d)
            said, _ = d.sign()
            if "STOPPED" not in said or not re.search(words, said) or d.uploaded(): sys.exit(f"{said}\nnot so: it stops at {what}")
            print(f"ok: it stops at {what}")
        d = desk("meddle")
        d.state["meddle"] = True
        said, _ = d.sign()
        if "isn't what you signed" not in said: sys.exit(f"{said}\nnot so: it notices a draft that changed")
        print("ok: it notices a draft that changed after the signing")


main()
