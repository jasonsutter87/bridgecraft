#!/usr/bin/env python3
"""BridgeCraft mascot candidates, drawn from code in a 1000 x 1000 tile.

    python3 engrave.py      # writes <animal>.svg and <animal>-16.svg here

Same engraving idea as SketchCraft's brand/beaver.py: smooth hand-placed shapes, with strokes that
follow the form and get denser in shadow. Seeded, so output only changes when the code does.
"""
import math, os, random
from functools import lru_cache

INK, PAPER = "#15131c", "#f8f3e6"
RED, YELLOW, GREEN, BLUE, PURPLE = "#e2574c", "#f0c23c", "#5cb36a", "#4c8fe0", "#9a6bd0"
OUT = os.path.dirname(os.path.abspath(__file__))


def smooth(pts, closed=True, steps=12):
    n, out = len(pts), []
    for i in range(n if closed else n - 1):
        g = (lambda k: pts[k % n]) if closed else (lambda k: pts[max(0, min(n - 1, k))])
        a, b, c, d = g(i - 1), g(i), g(i + 1), g(i + 2)
        for s in range(steps):
            t = s / steps
            out.append(tuple(.5 * (2*b[k] + (c[k]-a[k])*t + (2*a[k]-5*b[k]+4*c[k]-d[k])*t*t + (3*b[k]-a[k]-3*c[k]+d[k])*t**3) for k in (0, 1)))
    return out if closed else out + [pts[-1]]


def mirror(half):
    """A shape symmetric about x=500, from (offset, y) points running top to bottom."""
    left = [(500 - x, y) for x, y in reversed(half) if x > 0]
    return [(500 + x, y) for x, y in half] + left


def flip(pts): return [(1000 - x, y) for x, y in pts]


def d(pts, close=True): return "M" + "L".join(f"{x:.1f} {y:.1f}" for x, y in pts) + ("Z" if close else "")


def shape(pts, fill=PAPER, w=9, stroke=INK):
    return f'<path d="{d(pts)}" fill="{fill}" stroke="{stroke}" stroke-width="{w}" stroke-linejoin="round"/>'


def line(pts, w, color=INK):
    return f'<path d="{d(pts, False)}" fill="none" stroke="{color}" stroke-width="{w:.1f}" stroke-linecap="round" stroke-linejoin="round"/>'


def dot(x, y, r, fill=INK, w=0): return f'<circle cx="{x:.1f}" cy="{y:.1f}" r="{r:.1f}" fill="{fill}" stroke="{INK}" stroke-width="{w}"/>'


def spans(poly, y):
    xs = []
    for i, (x1, y1) in enumerate(poly):
        x0, y0 = poly[i - 1]
        if (y0 > y) != (y1 > y): xs.append(x0 + (y - y0) * (x1 - x0) / (y1 - y0))
    return sorted(xs)


def inside(poly, x, y): return sum(1 for v in spans(poly, y) if v < x) % 2 == 1


def fur(poly, flow, seed, gap=9.0, dark=0.0, length=34, skip=()):
    """Strokes over `poly`: sparse on the lit left, dense toward the right edge and the bottom."""
    rng, out = random.Random(seed), []
    ys = [p[1] for p in poly]
    lo, hi = min(ys), max(ys)
    y = lo
    while y < min(hi, 1005):
        xs = spans(poly, y)
        for a, b in zip(xs[::2], xs[1::2]):
            x = a + rng.random() * gap
            while x < b:
                u = (x - a) / max(1, b - a) * 2 - 1
                t = max(0, min(1, dark + .1 + .42 * max(0, u) + .32 * abs(u) ** 4 + .25 * (y - lo) / (hi - lo)))
                if rng.random() < .05 + t ** 1.3 and not any(inside(s, x, y) for s in skip):
                    px, py, pts = x, y, [(x, y)]
                    for _ in range(3):
                        fx, fy = flow(px, py)
                        px, py = px + fx * length * (.5 + t) / 3, py + fy * length * (.5 + t) / 3
                        if not inside(poly, px, py): break
                        pts.append((px, py))
                    if len(pts) > 2: out.append(line(pts, .9 + 1.9 * t))
                x += gap * rng.uniform(.8, 1.2)
        y += gap
    return "".join(out)


def away(cx, cy, down=.35):
    def f(x, y):
        a = math.atan2(y - cy, x - cx)
        vx, vy = math.cos(a), math.sin(a) + down
        n = math.hypot(vx, vy) or 1
        return vx / n, vy / n
    return f


def card(cx, cy, w, h, deg, color, sun=(.2, -.2)):
    """A small picture card with a coloured label strip."""
    art = f'<path d="M{-w/2+14} {h/2-34}L{-w*.12} {-h*.02}L{w*.1} {h*.2}L{w*.22} {h*.06}L{w/2-14} {h/2-34}Z" fill="{INK}"/><circle cx="{w*sun[0]}" cy="{h*sun[1]}" r="{min(w, h)*.09}" fill="{INK}"/>'
    return (f'<g transform="translate({cx} {cy}) rotate({deg})"><rect x="{-w/2}" y="{-h/2}" width="{w}" height="{h}" rx="12" fill="{PAPER}" stroke="{INK}" stroke-width="9"/>'
            f'{art}<path d="M{-w/2+4.5} {h/2-26}H{w/2-4.5}V{h/2-12}q0 7.500 -7.500 7.500H{-w/2+12}q-7.500 0 -7.500 -7.500Z" fill="{color}"/></g>')


# ---- octopus ---------------------------------------------------------------------
def tube(center, r0, r1):
    pts = smooth(center, False, 14)
    n, left, right, mid = len(pts), [], [], []
    for i, (x, y) in enumerate(pts):
        x0, y0 = pts[max(0, i - 1)]; x1, y1 = pts[min(n - 1, i + 1)]
        L = math.hypot(x1 - x0, y1 - y0) or 1
        nx, ny = -(y1 - y0) / L, (x1 - x0) / L
        r = r0 + (r1 - r0) * (i / (n - 1)) ** .8
        left.append((x + nx * r, y + ny * r)); right.append((x - nx * r, y - ny * r)); mid.append((x, y, nx, ny, r))
    x, y, nx, ny, r = mid[-1]
    a = math.atan2(ny, nx)
    cap = [(x + math.cos(a - k * math.pi / 8) * r, y + math.sin(a - k * math.pi / 8) * r) for k in range(1, 8)]
    return left + cap + right[::-1], mid


def arm(center, r0, side, r1=9):
    """`side` picks which edge carries the suckers; the other edge is hatched."""
    outline, mid = tube(center, r0, r1)
    g = [shape(outline, w=8)]
    for i, (x, y, nx, ny, r) in enumerate(mid):
        if i % 2 == 0 and i > 3:
            g.append(line([(x - nx * side * r * .95, y - ny * side * r * .95), (x - nx * side * r * .3, y - ny * side * r * .3)], 2.6))
    step, last = 0, None
    for x, y, nx, ny, r in mid[6:]:
        if last and math.hypot(x - last[0], y - last[1]) < r * 1.05: continue
        last = (x, y)
        if r > 11: g.append(dot(x + nx * side * r * .48, y + ny * side * r * .48, r * .3, PAPER, 4))
    return "".join(g)


def octopus():
    head = smooth(mirror([(0, 92), (120, 112), (212, 190), (244, 310), (222, 430), (176, 520), (168, 600), (120, 660), (0, 680)]))
    g = []
    back = [[(400, 590), (320, 590), (262, 520), (252, 420), (276, 340), (288, 298)],
            [(420, 610), (350, 690), (280, 712), (228, 680), (222, 620), (234, 590)]]
    front = [[(430, 630), (380, 760), (250, 820), (140, 800), (84, 850), (118, 906), (170, 890)],
             [(465, 640), (460, 770), (400, 880), (300, 916), (262, 960), (300, 1040)]]
    cards = [(196, 268, -12, RED), (142, 560, 9, YELLOW)]
    for a, (x, y, t, c), c2 in zip(back, cards, (BLUE, GREEN)):
        g += [arm(a, 46, 1), arm(flip(a), 46, -1), card(x, y, 150, 168, t, c), card(1000 - x, y, 150, 168, -t, c2)]
        tip = [(x + 92, y + 30), (x + 52, y + 44), (x + 18, y + 24)]
        g += [arm(tip, 21, 1, 13), arm(flip(tip), 21, -1, 13)]
    for a in front: g += [arm(a, 50, 1), arm(flip(a), 50, -1)]
    g.append(shape(head))
    eyes = [ellipse(500 + s * 108, 448, 62, 66) for s in (-1, 1)]
    g.append(fur(head, away(500, 520, .05), 4, 10, skip=eyes))
    rng = random.Random(3)
    for _ in range(26):
        x, y = rng.uniform(320, 690), rng.uniform(140, 370)
        if inside(head, x - 24, y) and inside(head, x + 24, y): g.append(dot(x, y, rng.uniform(5, 13), PAPER, 3.5))
    for s, e in zip((-1, 1), eyes):
        cx = 500 + s * 108
        # wide open, looking up at the photos; tall round pupils read as alert
        g += [shape(e, YELLOW, 8), shape(ellipse(cx, 442, 34, 40), INK, 0), dot(cx - 12, 424, 13, PAPER), dot(cx + 13, 460, 6, PAPER)]
        g.append(line(smooth([(500 + s * 56, 356), (500 + s * 112, 330), (500 + s * 172, 358)], False), 10))
    g.append(line(smooth([(436, 566), (464, 592), (500, 602), (536, 592), (564, 566)], False), 9))
    return "".join(g)


# ---- retriever -------------------------------------------------------------------
GOLD = "#eebb66"


def tufts(curve, rng, flow, n, size=20, w=4):
    """Hairs breaking the outline, so the coat reads as long and soft."""
    g = []
    for k in range(n):
        x, y = curve[int(len(curve) * k / n)]
        fx, fy = flow(x, y)
        L = size * rng.uniform(.6, 1.3)
        g.append(line([(x - fx * 6, y - fy * 6), (x + fx * L, y + fy * L)], w))
    return "".join(g)


def retriever():
    rng = random.Random(12)
    chest = smooth(mirror([(0, 560), (180, 600), (268, 720), (330, 880), (372, 1030), (0, 1050)]))
    head = smooth(mirror([(0, 142), (110, 146), (204, 196), (246, 300), (236, 420), (196, 520), (170, 610), (120, 672), (0, 690)]))
    ear = smooth([(664, 206), (740, 220), (806, 304), (838, 430), (836, 560), (786, 640), (716, 600), (690, 480), (694, 340)])
    muzzle = smooth(mirror([(0, 388), (62, 402), (112, 470), (152, 560), (146, 634), (92, 672), (0, 660)]))
    eyes = [ellipse(500 + s * 112, 360, 33, 29) for s in (-1, 1)]
    out = away(500, 420, .9)
    COAT = "#f7d592"
    g = [shape(chest, COAT), fur(chest, out, 21, 10, .06, 58)]
    for k in range(34):
        s = 1 if k % 2 else -1
        y = 640 + k * 11
        x = 500 + s * (205 + (y - 640) * .42)
        g.append(line(smooth([(x - s * 26, y - 30), (x + s * 6, y + 4), (x + s * 14, y + 34)], False), 5))
    g.append(shape(head, COAT))
    g.append(fur(head, away(500, 470, .1), 22, 9.5, -.02, skip=eyes + [muzzle]))
    for s, f in ((1, lambda p: p), (-1, flip)):
        e = f(ear)
        g += [shape(e, GOLD), fur(e, lambda x, y, s=s: (s * .18, .98), 23, 9, .22, 52), tufts(e[int(len(e) * .3):int(len(e) * .75)] if s > 0 else e[int(len(e) * .3):int(len(e) * .75)], rng, lambda x, y, s=s: (s * .22, .97), 26, 34, 5)]
    # the lower jaw, then the photo, then the soft upper lip that holds it
    g.append(shape(smooth(mirror([(0, 640), (92, 650), (84, 730), (44, 786), (0, 794)])), PAPER, 8))
    g.append(card(500, 758, 470, 290, -4, GREEN, (.37, -.14)))
    g.append(shape(muzzle, "#fdf0d2", 8))
    g.append(fur(muzzle, away(500, 470, .5), 24, 13, -.12, 24))
    g += [line(smooth([(500, 540), (500, 596), (476, 640), (420, 662), (362, 640)], False), 9), line(smooth([(500, 596), (524, 640), (580, 662), (638, 640)], False), 9)]
    for s in (-1, 1):
        for k in range(6): g.append(dot(500 + s * (62 + (k % 3) * 24), 574 + (k // 3) * 24 + (k % 3) * 5, 4.5))
    g.append(shape(smooth(mirror([(0, 432), (56, 436), (78, 470), (52, 520), (0, 546)])), INK, 0))
    g.append(line(smooth([(462, 460), (490, 450), (520, 452)], False), 8, PAPER))
    for s, e in zip((-1, 1), eyes):
        cx = 500 + s * 112
        g += [shape(e, "#7a4a22", 8), dot(cx, 362, 19), dot(cx - 9, 351, 8, PAPER)]
        g.append(line(smooth([(500 + s * 74, 296), (500 + s * 116, 288), (500 + s * 156, 306)], False), 9))
        g.append(line(smooth([(500 + s * 74, 388), (500 + s * 112, 404), (500 + s * 148, 388)], False), 5))
    g.append(line(smooth([(500, 180), (496, 260), (500, 330)], False), 4))
    return "".join(g)


def ellipse(cx, cy, rx, ry, n=32): return [(cx + rx * math.cos(2 * math.pi * k / n), cy + ry * math.sin(2 * math.pi * k / n)) for k in range(n)]


# ---- pelican ---------------------------------------------------------------------
BILL, POUCH = "#f2a03d", "#f7bd62"


def pelican():
    rng = random.Random(31)
    body = smooth([(664, 128), (760, 156), (812, 246), (806, 356), (770, 460), (772, 560), (850, 660), (960, 760), (1040, 880), (1040, 1040), (420, 1040), (430, 900), (520, 780), (600, 660), (636, 540), (640, 430), (596, 366), (556, 290), (576, 190)])
    wing = smooth([(700, 800), (830, 730), (960, 790), (1060, 900), (1060, 1060), (720, 1060), (670, 940)])
    upper = smooth([(622, 236), (520, 214), (360, 160), (200, 108), (96, 92), (72, 118), (96, 146), (240, 196), (420, 262), (580, 312), (632, 300)])
    pouch = smooth([(640, 356), (520, 398), (340, 420), (180, 412), (74, 396), (60, 420), (112, 520), (210, 640), (340, 706), (470, 700), (578, 620), (640, 500), (662, 410)])
    down = lambda x, y: ((x - 640) / 900, .95)
    g = []
    for k in range(7):
        a = -1.05 + k * .19
        x, y = 742 + k * 11, 156 + k * 20
        g.append(shape(smooth([(x - 10, y + 14), (x + 60 * math.cos(a), y + 60 * math.sin(a) - 12), (x + 116 * math.cos(a), y + 116 * math.sin(a)), (x + 56 * math.cos(a) + 8, y + 56 * math.sin(a) + 14)], True, 8), PAPER, 6))
    g += [shape(body), fur(body, down, 32, 10, -.02, 40)]
    g.append(shape(wing))
    g.append(fur(wing, lambda x, y: (.75, .66), 33, 11, .15, 40))
    for k in range(5):
        x = 730 + k * 62
        g.append(line(smooth([(x, 850 - k * 16), (x + 56, 930 - k * 8), (x + 80, 1020)], False), 8))
    for x, y, t, c in ((188, 346, -15, RED), (476, 372, 13, BLUE), (330, 336, -2, GREEN)): g.append(card(x, y, 176, 226, t, c))
    g.append(shape(upper, BILL))
    g += [line(smooth([(596, 262), (420, 222), (240, 160), (112, 114)], False), 5), shape(smooth([(66, 104), (104, 94), (120, 122), (96, 176), (74, 164)]), RED, 7)]
    g.append(shape(pouch, POUCH))
    for k in range(9):
        y0 = 430 + k * 7
        x0 = 118 + k * 60
        g.append(line(smooth([(x0, y0 if k < 5 else y0 - (k - 4) * 12), (x0 + 34 - k * 3, y0 + 96), (x0 + 76 - k * 10, y0 + (150 if 1 < k < 7 else 96))], False), 4))
    g.append(line(smooth([(74, 400), (190, 428), (340, 438), (520, 416), (640, 372)], False), 13))
    face = smooth([(580, 236), (640, 200), (708, 212), (728, 262), (690, 306), (624, 316), (586, 290)])
    g += [shape(face, "#f7d9a0", 7), dot(662, 254, 25, YELLOW, 7), dot(662, 254, 12), dot(656, 247, 4.5, PAPER)]
    g.append(line(smooth([(620, 214), (668, 194), (716, 214)], False), 9))
    return "".join(g)


def tile(art, color, shade, r=210):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1000 1000"><clipPath id="t"><rect width="1000" height="1000" rx="{r}"/></clipPath>'
            f'<g clip-path="url(#t)"><rect width="1000" height="1000" fill="{color}"/>{shade}{art}</g></svg>')


SMALL = {
    "octopus": "".join(f'<path d="{p}" fill="none" stroke="{PAPER}" stroke-width="3.200" stroke-linecap="round"/>' for p in ("M11 18C9 22 5 21 4.500 17.500", "M21 18c2 4 6 3 6.500-.5", "M13 19c0 5-3 8-7 7.500", "M19 19c0 5 3 8 7 7.500", "M16 19v8.500")) + f'<path d="M16 3.500c-5 0-8 3.500-8 8.200 0 5.300 3.500 8.800 8 8.800s8-3.500 8-8.800c0-4.700-3-8.200-8-8.200Z" fill="{PAPER}"/><circle cx="12.600" cy="13.500" r="2.200" fill="{INK}"/><circle cx="19.400" cy="13.500" r="2.200" fill="{INK}"/>',
    "retriever": f'<path d="M9 5.500C4 5.500 2 11 2.300 17.500c.2 4 4 5 6.200 2.200ZM23 5.500c5 0 7 5.500 6.700 12-.2 4-4 5-6.200 2.200Z" fill="{GOLD}"/><path d="M16 2.500c-6 0-9.200 3.500-8.700 9.200C7.600 16 9.500 20 11.500 22h9c2-2 3.900-6 4.200-10.300.5-5.700-2.700-9.200-8.700-9.200Z" fill="#fbe6bb"/><circle cx="12" cy="10.600" r="1.900" fill="{INK}"/><circle cx="20" cy="10.600" r="1.900" fill="{INK}"/><path d="M16 12.500c-4.200 0-6 3-6 7.500h12c0-4.500-1.800-7.500-6-7.500Z" fill="#fff6e0"/><ellipse cx="16" cy="14.600" rx="2.900" ry="2.100" fill="{INK}"/><path d="M16 16.500V20" stroke="{INK}" stroke-width="1.300"/><rect x="6" y="20" width="20" height="9.500" rx="1.600" fill="{PAPER}" stroke="{INK}" stroke-width="1.700"/><path d="M6.900 26.200h18.200v2.500H6.900Z" fill="{GREEN}"/>',
    "pelican": f'<path d="M21 4c5 0 7.500 3.500 6.500 8-.8 3.500 0 6 2.500 9 1.500 2 2 6 2 11H17c0-5 5-8 5-14Z" fill="{PAPER}"/><rect x="9" y="7.500" width="8" height="10" rx="1" transform="rotate(-6 13 12)" fill="{PAPER}"/><path d="M22 7.500 2.500 3.500v2.300L22 11.500Z" fill="{BILL}"/><path d="M22.500 13 2 14.200C4 20.500 9 25 14.500 24.500c4.500-.5 7.500-4.500 8-11.500Z" fill="{BILL}"/><circle cx="23.600" cy="8.800" r="1.600" fill="{INK}"/>',
}
COLORS = {"octopus": "#ff7465", "retriever": "#0f6b72", "pelican": "#2b3a7c"}

if __name__ == "__main__":
    shades = {
        "octopus": '<circle cx="500" cy="380" r="430" fill="#ec5a4d" opacity=".55"/>',
        "retriever": '<circle cx="500" cy="440" r="450" fill="#0b565c" opacity=".7"/>',
        "pelican": '<circle cx="600" cy="420" r="470" fill="#22306a" opacity=".8"/>',
    }
    for name, art in (("octopus", octopus), ("retriever", retriever), ("pelican", pelican)):
        c = COLORS[name]
        open(f"{OUT}/{name}.svg", "w").write(tile(art(), c, shades[name]))
        open(f"{OUT}/{name}-16.svg", "w").write(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><clipPath id="c"><rect width="32" height="32" rx="7"/></clipPath><g clip-path="url(#c)"><rect width="32" height="32" fill="{c}"/>{SMALL[name]}</g></svg>')
        print(name, os.path.getsize(f"{OUT}/{name}.svg") // 1024, "KB")
