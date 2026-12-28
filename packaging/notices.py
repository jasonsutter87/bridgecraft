#!/usr/bin/env python3
"""Writes the licence of every library and font inside the app to the file named.
It goes along with each packaged app, so it is made fresh rather than kept here."""
import json, pathlib, subprocess, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
SYSTEMS = ["aarch64-apple-darwin", "x86_64-apple-darwin", "x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"]
WORDS = ("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT", "UNLICENSE")
PROGRAMS = ("bridgecraft", "bridgecraft-mcp")
FONTS = "epaint_default_fonts"


def shipped():
    """Every package that ends up in the app on any system, without build tools and tests."""
    found = {}
    for system in SYSTEMS:
        meta = json.loads(subprocess.check_output(
            ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", system], cwd=ROOT))
        packages = {p["id"]: p for p in meta["packages"]}
        links = {n["id"]: n["deps"] for n in meta["resolve"]["nodes"]}
        todo = [p["id"] for p in meta["packages"] if p["name"] in PROGRAMS]
        seen = set()
        while todo:
            package = todo.pop()
            if package in seen: continue
            seen.add(package)
            todo += [d["pkg"] for d in links[package] if any(k["kind"] is None for k in d["dep_kinds"])]
        found.update({(packages[i]["name"], packages[i]["version"]): packages[i] for i in seen if packages[i]["source"] or "vendor" in pathlib.Path(packages[i]["manifest_path"]).relative_to(ROOT).parts})
    return [found[k] for k in sorted(found)]


def notices():
    texts, names = {}, {}
    for p in shipped():
        folder = pathlib.Path(p["manifest_path"]).parent
        files = [f for f in folder.iterdir() if f.is_file() and f.name.upper().startswith(WORDS)]
        if p["name"] == FONTS: files += (folder / "fonts").glob("*.txt")
        name = f"{p['name']} {p['version']} ({p['license'] or 'see below'})"
        for f in sorted(files):
            text = "\n".join(line.rstrip() for line in f.read_text("utf-8", "replace").strip().splitlines())
            texts.setdefault(text, []).append(name if p["name"] != FONTS else f"{name}, {f.name}")
        if not files: names[name] = ", ".join(p["authors"]) or p["repository"] or ""
    out = ["BridgeCraft includes these libraries and fonts. Made by packaging/notices.py.", ""]
    if names:
        out += ["These come without a copy of their licence. Its text is further down, with others that use it:", *(f"  {n}  {who}".rstrip() for n, who in sorted(names.items())), ""]
    for text, users in sorted(texts.items(), key=lambda t: t[1]):
        out += ["=" * 80, *users, "-" * 80, text, ""]
    return "\n".join(out)


if len(sys.argv) != 2: sys.exit("usage: notices.py FILE")
pathlib.Path(sys.argv[1]).write_text(notices(), "utf-8")
