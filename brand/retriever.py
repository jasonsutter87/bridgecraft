"""BridgeCraft's golden retriever, carrying a photo. Drawn from code: change him here, then run build.py.

Smooth hand-placed shapes with strokes that follow the coat, denser in shadow. Seeded, so the output
only changes when this file does. `retriever()` is a 1000 x 1000 drawing; `small()` is the 32 x 32 cut.
"""
import math, random

INK, PAPER = "#15131c", "#f8f3e6"
RED, YELLOW, GREEN, BLUE, PURPLE = "#e2574c", "#f0c23c", "#5cb36a", "#4c8fe0", "#9a6bd0"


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


def small():
    return f'<path d="M9 5.500C4 5.500 2 11 2.300 17.500c.2 4 4 5 6.200 2.200ZM23 5.500c5 0 7 5.500 6.700 12-.2 4-4 5-6.200 2.200Z" fill="{GOLD}"/><path d="M16 2.500c-6 0-9.200 3.500-8.700 9.200C7.600 16 9.500 20 11.500 22h9c2-2 3.900-6 4.200-10.300.5-5.700-2.700-9.200-8.700-9.200Z" fill="#fbe6bb"/><circle cx="12" cy="10.600" r="1.900" fill="{INK}"/><circle cx="20" cy="10.600" r="1.900" fill="{INK}"/><path d="M16 12.500c-4.200 0-6 3-6 7.500h12c0-4.500-1.800-7.500-6-7.500Z" fill="#fff6e0"/><ellipse cx="16" cy="14.600" rx="2.900" ry="2.100" fill="{INK}"/><path d="M16 16.500V20" stroke="{INK}" stroke-width="1.300"/><rect x="6" y="20" width="20" height="9.500" rx="1.600" fill="{PAPER}" stroke="{INK}" stroke-width="1.700"/><path d="M6.900 26.200h18.200v2.500H6.900Z" fill="{GREEN}"/>'
