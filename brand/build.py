"""Writes the logo, icon and picture files here: python3 brand/build.py
Then run brand-export (see HANDOFF.md) for the PNGs, favicon.ico and tokens.css."""
import re
from pathlib import Path

import retriever as r

here = Path(__file__).parent
INK, TEAL, DEEP, GOLD, WHITE, FOAM = r.INK, "#0F6B72", "#0B565C", "#F3C877", "#FFFFFF", "#EEF4F3"
# "BridgeCraft" in Familjen Grotesk Bold (SIL Open Font License), as shapes: (x, outline)

UPM, WIDTH = 1200, 5824
WORD = [
    (0, 'M76 0V780H382Q528 780 593 727Q658 674 658 584Q658 526 630 490Q602 454 545 437V413Q621 396 660 353Q700 310 700 228Q700 125 632 62Q565 0 410 0ZM236 120H388Q464 120 498 150Q532 181 532 234Q532 293 494 320Q456 348 388 348H236ZM236 466H370Q427 466 460 490Q494 513 494 563Q494 660 370 660H236Z'),
    (694, 'M72 0V600H220V490H244Q250 520 266 546Q283 573 317 590Q351 606 408 606H440V460H396Q311 460 272 417Q234 374 234 288V0Z'),
    (1128, 'M74 0V600H236V0ZM155 669Q112 669 90 692Q68 714 68 750Q68 786 90 808Q112 831 155 831Q198 831 220 808Q242 786 242 750Q242 714 220 692Q198 669 155 669Z'),
    (1402, 'M274 -12Q192 -12 139 28Q86 69 60 140Q34 211 34 301Q34 394 60 464Q87 534 140 573Q194 612 274 612Q333 612 370 591Q408 570 430 534H454V800H616V0H466V78H442Q421 40 381 14Q341 -12 274 -12ZM320 102Q381 102 418 156Q454 209 454 300Q454 392 418 445Q381 498 320 498Q265 498 234 448Q202 399 202 300Q202 201 234 152Q265 102 320 102Z'),
    (2056, 'M328 -215Q244 -215 192 -194Q141 -174 114 -143Q86 -112 75 -80Q64 -48 62 -24H220Q225 -53 248 -77Q271 -101 326 -101Q388 -101 419 -64Q450 -28 450 39V110H426Q412 67 374 42Q336 18 274 18Q157 18 96 100Q34 181 34 317Q34 404 61 472Q88 539 142 577Q196 615 277 615Q339 615 376 592Q414 568 432 528H456V600H606V45Q606 -79 538 -147Q470 -215 328 -215ZM318 132Q377 132 410 182Q444 232 444 317Q444 402 410 452Q377 501 318 501Q263 501 230 455Q198 409 198 317Q198 223 230 178Q263 132 318 132Z'),
    (2700, 'M325 -15Q183 -15 108 70Q34 155 34 301Q34 399 68 469Q101 539 166 577Q230 615 323 615Q457 615 528 534Q600 453 600 296V262H192Q197 186 232 142Q266 99 325 99Q372 99 400 127Q429 155 438 192H592Q583 137 552 90Q521 43 465 14Q409 -15 325 -15ZM192 364H442Q438 432 408 470Q378 507 322 507Q267 507 234 472Q200 436 192 364Z'),
    (3294, 'M387 -15Q217 -15 124 92Q30 199 30 390Q30 579 122 687Q214 795 386 795Q489 795 562 756Q635 718 676 650Q717 582 724 494H557Q549 576 504 622Q459 669 387 669Q296 669 250 596Q204 523 204 389Q204 250 252 180Q299 111 386 111Q461 111 506 159Q550 207 557 286H724Q717 198 676 130Q635 62 562 24Q490 -15 387 -15Z'),
    (4008, 'M72 0V600H220V490H244Q250 520 266 546Q283 573 317 590Q351 606 408 606H440V460H396Q311 460 272 417Q234 374 234 288V0Z'),
    (4442, 'M278 -12Q194 -12 140 28Q86 69 60 140Q34 211 34 301Q34 394 60 464Q87 534 141 573Q195 612 277 612Q340 612 380 588Q421 563 442 522H466V600H616V0H466V78H442Q421 40 381 14Q341 -12 278 -12ZM320 102Q381 102 418 156Q454 209 454 300Q454 392 418 445Q381 498 320 498Q265 498 234 448Q202 399 202 300Q202 201 234 152Q265 102 320 102Z'),
    (5096, 'M114 0V486H30V600H114V636Q114 688 132 725Q151 762 194 782Q238 802 313 802Q342 802 370 799V689Q355 692 335 692Q301 692 286 678Q272 663 272 630V600H370V486H272V0Z'),
    (5460, 'M162 0Q139 27 126 65Q112 103 112 179V486H30V600H114V750H273V600H370V486H273V196Q273 117 291 75Q309 33 334 6V0Z'),
]


def word(x, y, size, color):
    k = size / UPM
    return f'<g fill="{color}" transform="translate({x} {y}) scale({k:.5f} {-k:.5f})">' + "".join(f'<path transform="translate({dx})" d="{d}"/>' for dx, d in WORD) + "</g>"


def svg(w, h, body): return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}">{body}</svg>\n'


def out(path, text): (here / path).write_text(text)


dog, small = r.retriever(), r.small()
GLOW = f'<circle cx="500" cy="440" r="450" fill="{DEEP}" opacity=".7"/>'
TILE = f'<clipPath id="t"><rect width="1000" height="1000" rx="210"/></clipPath><g clip-path="url(#t)"><rect width="1000" height="1000" fill="{TEAL}"/>{GLOW}{dog}</g>'
SMALL = f'<clipPath id="t"><rect width="32" height="32" rx="7"/></clipPath><g clip-path="url(#t)"><rect width="32" height="32" fill="{TEAL}"/>{small}</g>'
# one colour: ink on white, with the ears and label strip left as ink
mono = re.sub(r'fill="(#[0-9A-Fa-f]{3,6})"', lambda m: f'fill="{INK if m[1] in (r.INK, r.GOLD, r.GREEN) else WHITE}"', small)
MONO = f'<rect x="1" y="1" width="30" height="30" rx="6.5" fill="{WHITE}" stroke="{INK}" stroke-width="1.600"/><clipPath id="t"><rect x="1.800" y="1.800" width="28.400" height="28.400" rx="5.700"/></clipPath><g clip-path="url(#t)">{mono}</g>'
SIZE = 42
WIDE = round(80 + WIDTH * SIZE / UPM + 4)


def lockup(color, tile, units): return svg(WIDE, 64, f'<g transform="scale({64 / units:g})">{tile}</g>' + word(80, 46.5, SIZE, color))


out("logo/logo.svg", lockup(INK, TILE, 1000))
out("logo/logo-reversed.svg", lockup(WHITE, TILE, 1000))
out("logo/logo-mono.svg", lockup(INK, MONO, 32))
w = round(WIDTH * SIZE / UPM)
out("logo/logo-stacked.svg", svg(w + 16, 164, f'<g transform="translate({(w + 16 - 104) / 2:g} 4) scale(.104)">{TILE}</g>' + word(8, 148, SIZE, INK)))
out("logo/mark.svg", svg(1000, 1000, TILE))
out("logo/favicon.svg", svg(32, 32, SMALL))
out("logo/app-icon.svg", svg(1000, 1000, f'<rect width="1000" height="1000" fill="{TEAL}"/>{GLOW}{dog}'))
out("imagery/retriever.svg", svg(1000, 1000, dog))


def ball(x, y, s): return f'<g transform="translate({x} {y}) scale({s})"><circle r="30" fill="{GOLD}" stroke="{INK}" stroke-width="5"/><path d="M-19 -21Q2 0 -19 21M19 -21Q-2 0 19 21" fill="none" stroke="{INK}" stroke-width="5" stroke-linecap="round"/></g>'


def paw(x, y, s, turn, color): return f'<g transform="translate({x} {y}) rotate({turn}) scale({s})" fill="{color}"><path d="M0 -2c11 0 20 10 20 20 0 9-9 11-20 9-11 2-20 0-20-9C-20 8-11-2 0-2Z"/><ellipse cx="-22" cy="-8" rx="7" ry="10" transform="rotate(-24 -22 -8)"/><ellipse cx="-8" cy="-20" rx="7.500" ry="11" transform="rotate(-8 -8 -20)"/><ellipse cx="8" cy="-20" rx="7.500" ry="11" transform="rotate(8 8 -20)"/><ellipse cx="22" cy="-8" rx="7" ry="10" transform="rotate(24 22 -8)"/></g>'


# the throw: a ball's path, which is also a bridge
out("imagery/throw.svg", svg(1200, 320, f'<path d="M60 290Q600 -190 1140 290" fill="none" stroke="{GOLD}" stroke-width="7" stroke-linecap="round" stroke-dasharray="1 22"/>{ball(842, 98, 1)}<path d="M20 306H1180" stroke="{INK}" stroke-width="7" stroke-linecap="round"/>'))
steps = [(70 + i * 118, 84 if i % 2 else 142, 90 + (6 if i % 2 else -6)) for i in range(10)]
out("imagery/tracks.svg", svg(1200, 220, "".join(paw(x, y, 1, t, TEAL) for x, y, t in steps)))
out("imagery/nothing-here.svg", svg(600, 360, f'<path d="M60 300H540" stroke="{INK}" stroke-width="7" stroke-linecap="round"/><path d="M120 300V132a14 14 0 0 1 14-14h92l30 34h176a14 14 0 0 1 14 14V300Z" fill="{WHITE}" stroke="{INK}" stroke-width="7" stroke-linejoin="round"/>{ball(494, 268, .95)}<path d="M400 124Q478 66 494 226" fill="none" stroke="{GOLD}" stroke-width="7" stroke-linecap="round" stroke-dasharray="1 17"/>'))

# 24 grid, 2 px line, round ends and corners: nothing sharp, like a soft mouth
ICONS = {
    "folder": "M3 7a2 2 0 0 1 2-2h4l2 3h8a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z", "picture": "M5 4h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zM4 18l5-6 4 4 3-3 4 5M16 8h.01",
    "star": "M12 3l2.700 5.700 6.300.8-4.600 4.300 1.200 6.200L12 17l-5.600 3 1.200-6.200L3 9.500l6.300-.8z", "label": "M4 5a1 1 0 0 1 1-1h7l8 8-8 8-8-8zM8.500 8.500h.01", "filter": "M4 6h16M7 12h10M10 18h4",
    "collection": "M4 9h16v11H4zM6 6h12M8 3h8", "rename": "M4 20l1-4L16 5l3 3L8 19zM13 20h7", "undo": "M8 5L4 9l4 4M4 9h10a5 5 0 0 1 0 10H8", "search": "M4 11a7 7 0 1 0 14 0a7 7 0 1 0-14 0M16 16l4 4",
    "review": "M2 12c5-8 15-8 20 0c-5 8-15 8-20 0zM9 12a3 3 0 1 0 6 0a3 3 0 1 0-6 0", "sort": "M7 5v14M4 16l3 3 3-3M14 7h6M14 12h4M14 17h2", "grid": "M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z",
    "open-in": "M12 5H6a2 2 0 0 0-2 2v11a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-6M14 4h6v6M20 4l-9 9", "back": "M20 12H4M10 6l-6 6 6 6", "forward": "M4 12h16M14 6l6 6-6 6", "up": "M12 20V4M6 10l6-6 6 6",
    "refresh": "M20 5v5h-5M20 10a8 8 0 1 0 0 5", "check": "M4 12l6 6L20 6", "close": "M6 6l12 12M18 6L6 18", "plus": "M12 5v14M5 12h14", "warning": "M12 4l9 16H3zM12 10v4M12 17h.01",
    "paw": "M12 12c3 0 5 3 5 5s-2 3-5 2c-3 1-5 0-5-2s2-5 5-5zM5 11v-1M9.500 7V6M14.500 7V6M19 11v-1", "ball": "M4 12a8 8 0 1 0 16 0a8 8 0 1 0-16 0M7 6c4 4 4 8 0 12M17 6c-4 4-4 8 0 12",
    "fetch": "M3 19C5 7 19 7 21 19M10 6a2 2 0 1 0 4 0a2 2 0 1 0-4 0M3 19h.01M21 19h.01", "handoff": "M3 5h8v8H3zM13 11h8v8h-8zM15 5h4v3M9 19H5v-3",
}
line = 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"'
for n, d in ICONS.items(): out(f"icons/{n}.svg", f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24" {line}><path d="{d}"/></svg>\n')
out("icons/sprite.svg", '<svg xmlns="http://www.w3.org/2000/svg" style="display:none">' + "".join(f'<symbol id="{n}" viewBox="0 0 24 24" {line}><path d="{d}"/></symbol>' for n, d in ICONS.items()) + "</svg>\n")
