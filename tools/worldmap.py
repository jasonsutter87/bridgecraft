#!/usr/bin/env python3
"""Makes core/assets/world.bin, the map built into BridgeCraft, from Natural Earth.

Natural Earth is in the public domain: https://www.naturalearthdata.com/about/terms-of-use/
Give a folder to keep the downloads in. Files already there are used if they are the
expected ones. Needs only Python. The same input always gives the same map.

    python3 tools/worldmap.py /some/scratch/folder
"""
import hashlib, json, pathlib, sys, urllib.request, zlib

VERSION = "v5.1.2"
SOURCE = f"https://raw.githubusercontent.com/nvkelso/natural-earth-vector/{VERSION}/geojson/"
FILES = {
    "ne_10m_admin_0_boundary_lines_land": "74d9c16229c095fde65943a9919e337682f044bcebccb120764f38edf3b70f4a",
    "ne_10m_lakes": "2d036f53dedec578001c5c30c2959ee7d4eebc1306900fa4367c49929ec8f2d9",
    "ne_10m_land": "1ac90796408bc6ad6911d69448485d3c4dbf2190370080368a09976e1c9f7416",
    "ne_10m_populated_places_simple": "fd3fa867a320cbd5c5b6bb5bc550afeec2939fb2cef688e508007282a55ac42f",
    "ne_50m_admin_0_boundary_lines_land": "2faac4f6b34386f3d21b6e018cf151f241f00e5c936d44dd17d7d9bfb147fa48",
    "ne_50m_lakes": "d350b75978b26fe839b797c2c529b2fb8f47fb3983c03f4964e36d5df9378a52",
    "ne_50m_land": "e874b27a51d146452be360cafb3cc50c86001074a67d534113e6534682f9826b",
}
OUT = pathlib.Path(__file__).resolve().parent.parent / "core/assets/world.bin"
STEPS = 1000  # positions are kept to a thousandth of a degree, about 110 metres
# How far a line may stray from the original, in steps, for the far and the near map.
FAR, NEAR = 12, 2


def features(folder, name):
    file = folder / f"{name}.geojson"
    if not file.exists():
        with urllib.request.urlopen(SOURCE + file.name, timeout=120) as r: file.write_bytes(r.read())
    if hashlib.sha256(file.read_bytes()).hexdigest() != FILES[name]: sys.exit(f"{file} is not the expected file")
    return json.loads(file.read_text("utf-8"))["features"]


def thinned(line, stray):
    """Ramer-Douglas-Peucker: leaves out points that hardly change the line."""
    keep = {0, len(line) - 1}
    todo = [(0, len(line) - 1)]
    while todo:
        a, b = todo.pop()
        (ax, ay), (bx, by) = line[a], line[b]
        dx, dy = bx - ax, by - ay
        long = dx * dx + dy * dy
        worst, at = 0, None
        for i in range(a + 1, b):
            x, y = line[i][0] - ax, line[i][1] - ay
            t = max(0, min(1, (x * dx + y * dy) / long)) if long else 0
            off = (x - t * dx) ** 2 + (y - t * dy) ** 2
            if off > worst: worst, at = off, i
        if worst > stray * stray: keep.add(at); todo += [(a, at), (at, b)]
    return [line[i] for i in sorted(keep)]


def steps(line):
    out = []
    for x, y in ((round(p[0] * STEPS), round(p[1] * STEPS)) for p in line):
        if not out or out[-1] != (x, y): out.append((x, y))
    return out


def area(ring): return sum(a[0] * b[1] - b[0] * a[1] for a, b in zip(ring, ring[1:] + ring[:1])) / 2


def rings(shapes, stray):
    """Outlines one way around and holes the other, so that a hole takes away what is around it."""
    out = []
    for f in shapes:
        g = f["geometry"]
        for polygon in g["coordinates"] if g["type"] == "MultiPolygon" else [g["coordinates"]]:
            for n, ring in enumerate(polygon):
                line = steps(ring)
                if line[0] == line[-1]: line.pop()
                if len(line) < 3: continue
                far = max(range(len(line)), key=lambda i: (line[i][0] - line[0][0]) ** 2 + (line[i][1] - line[0][1]) ** 2)
                line = thinned(line[:far + 1], stray)[:-1] + thinned(line[far:] + line[:1], stray)[:-1]
                if len(line) < 3 or area(line) == 0: continue
                out.append(line if (area(line) > 0) == (n == 0) else line[::-1])
    return out


def lines(shapes, stray, disputed):
    out = []
    for f in shapes:
        kind = f["properties"].get("FEATURECLA", "")
        if kind.startswith(("Overlay", "Lease")) or kind.startswith("International") == disputed: continue
        g = f["geometry"]
        for line in g["coordinates"] if g["type"] == "MultiLineString" else [g["coordinates"]]:
            line = steps(line)
            if len(line) > 1: out.append(thinned(line, stray))
    return out


def number(n):
    out = bytearray()
    while n > 127: out.append(n & 127 | 128); n >>= 7
    out.append(n)
    return bytes(out)


def signed(n): return number(n * 2 if n >= 0 else -n * 2 - 1)


def pack(shapes):
    """A count, then for each its points, each as the step from the one before."""
    out = [number(len(shapes))]
    x = y = 0
    for shape in shapes:
        out.append(number(len(shape)))
        for a, b in shape: out.append(signed(a - x) + signed(b - y)); x, y = a, b
    return b"".join(out)


def cities(shapes):
    """The most important first. Each says from which zoom on it should be named."""
    all = [f["properties"] for f in shapes]
    all.sort(key=lambda p: (p["min_zoom"], -p["pop_max"], p["ne_id"]))
    out = [number(len(all))]
    for p in all:
        name = " ".join(p["name"].replace("\u200e", "").split()).encode()
        out.append(signed(round(p["longitude"] * STEPS)) + signed(round(p["latitude"] * STEPS)) + number(round(p["min_zoom"] * 10)) + number(len(name)) + name)
    return b"".join(out)


def main():
    if len(sys.argv) != 2: sys.exit(__doc__)
    folder = pathlib.Path(sys.argv[1])
    folder.mkdir(parents=True, exist_ok=True)
    out = [b"BCMAP1"]
    for scale, stray in (("50m", FAR), ("10m", NEAR)):
        borders = features(folder, f"ne_{scale}_admin_0_boundary_lines_land")
        parts = [rings(features(folder, f"ne_{scale}_land"), stray), rings(features(folder, f"ne_{scale}_lakes"), stray),
                 lines(borders, stray, False), lines(borders, stray, True)]
        for name, part in zip(("land", "lakes", "borders", "disputed borders"), parts):
            out.append(pack(part))
            print(f"{scale} {name}: {len(part)} shapes, {sum(map(len, part))} points, {len(out[-1])} bytes")
    out.append(cities(features(folder, "ne_10m_populated_places_simple")))
    OUT.write_bytes(zlib.compress(b"".join(out), 9))
    print(f"{OUT}: {OUT.stat().st_size} bytes")


main()
