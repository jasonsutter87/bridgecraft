#!/usr/bin/env python3
"""Writes one brand board per animal into ../variants/. Run engrave.py first."""
import os, shutil
HERE = os.path.dirname(os.path.abspath(__file__))
APPS = ["PhotoCraft", "LightCraft", "EffectCraft", "FilmCraft", "Photoshop", "Lightroom", "After Effects", "Premiere Pro"]
LABEL = ["#e2574c", "#f0c23c", "#5cb36a", "#4c8fe0", "#9a6bd0"]


def scene(i):
    sky = ["#e9b872", "#7fb4c9", "#c98aa0", "#8fae7a", "#a7a0d6", "#dd8f6b", "#74a8a0", "#d9c27a"][i % 8]
    y = 44 + (i * 7) % 18
    return f'<svg viewBox="0 0 120 80" aria-hidden="true"><rect width="120" height="80" fill="{sky}"/><circle cx="{30 + i * 23 % 70}" cy="24" r="9" fill="#fff6dc"/><path d="M0 {y}Q30 {y-18} 62 {y+4}T120 {y-6}V80H0Z" fill="#15131c" opacity=".62"/></svg>'


def app(accent):
    """The real app's layout, simplified, in this direction's accent."""
    star = '<svg viewBox="0 0 10 10"><path d="M5 .5 6.400 3.500 9.700 3.900 7.200 6.100 7.900 9.400 5 7.700 2.100 9.400 2.800 6.100.3 3.900 3.600 3.500Z"/></svg>'
    cards = "".join(f'<figure class="{"on" if i == 1 else ""}">{scene(i)}<figcaption><i style="background:{LABEL[i % 5]}"></i>shoot_{i+1:02}.jpg<b>{star * (i % 4 + 1)}</b></figcaption></figure>' for i in range(8))
    return f'''<div class="app" role="img" aria-label="BridgeCraft window with folders, thumbnails and a preview" style="--a:{accent}"><div class="bar"><u>Open in</u><u>Rename…</u><u>Review</u></div>
<div class="cols"><div class="side"><strong>Favorites</strong><span>Pictures</span><span>Desktop</span><strong>Filter</strong><span>4 stars (2)</span><span>3 stars (2)</span></div><div class="grid">{cards}</div><div class="side pv"><strong>Preview</strong>{scene(1)}<strong>Metadata</strong><span>shoot_02.jpg</span><em>{star * 5}</em></div></div></div>'''


APP_CSS = '''
.app{background:#1b1b1d;color:#e4e4e6;border-radius:12px;overflow:hidden;font-size:14px;line-height:1.4}
.app .bar{display:flex;gap:8px;padding:10px;border-bottom:1px solid #38383c}.app u{text-decoration:none;background:#333337;border-radius:6px;padding:3px 10px}
.app .cols{display:grid;grid-template-columns:130px 1fr 190px}.app .side{padding:12px;display:flex;flex-direction:column;gap:5px;border-right:1px solid #38383c}.app .pv{border:0;border-left:1px solid #38383c}
.app strong{color:var(--a);margin-top:6px}.app svg{display:block;width:100%}.app .grid{display:grid;grid-template-columns:repeat(4,1fr);gap:8px;padding:10px}
.app figure{margin:0;background:#29292c;border-radius:6px;padding:6px;border:2px solid transparent}.app .on{border-color:var(--a);background:#3a3a3e}
.app figcaption{padding-top:5px;display:flex;flex-wrap:wrap;align-items:center;gap:4px;font-size:12px}.app i{width:8px;height:8px;border-radius:50%}
.app b,.app em{display:flex;gap:1px;width:100%}.app b svg{width:10px}.app em svg{width:18px}.app b path,.app em path{fill:var(--a)}
@media(max-width:760px){.app .cols{grid-template-columns:1fr}.app .side{display:none}.app .grid{grid-template-columns:repeat(2,1fr)}}
'''


def sizes(name):
    return f'<div class="sizes"><img src="mark.svg" width="180" height="180" alt="{name} app icon at 180 pixels"><img src="mark.svg" width="64" height="64" alt="at 64 pixels"><img src="favicon.svg" width="32" height="32" alt="Small version at 32 pixels"><img src="favicon.svg" width="16" height="16" alt="at 16 pixels"></div>'


def swatches(items):
    return '<div class="sw">' + "".join(f'<div style="background:{h};color:{t};flex:{f}"><b>{n}</b><span>{h}</span></div>' for n, h, t, f in items) + "</div>"


def page(slug, title, font, css, body):
    d = f"{HERE}/../variants/{slug}"
    os.makedirs(d, exist_ok=True)
    shutil.copy(f"{HERE}/{slug}.svg", f"{d}/mark.svg")
    shutil.copy(f"{HERE}/{slug}-16.svg", f"{d}/favicon.svg")
    fam = font.replace(" ", "+")
    open(f"{d}/index.html", "w").write(f'''<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>BridgeCraft brand: {title}</title><link rel="icon" href="favicon.svg">
<link rel="preconnect" href="https://fonts.googleapis.com"><link rel="stylesheet" href="https://fonts.googleapis.com/css2?family={fam}:wght@400;500;600;700&display=swap">
<style>*{{box-sizing:border-box}}body{{margin:0;font:400 18px/1.5 "{font}",system-ui,sans-serif;color:var(--ink);background:var(--bg)}}h1,h2,p{{margin:0}}h2{{font-size:28px;line-height:1.15;font-weight:700}}img{{display:block;max-width:100%}}
.sizes{{display:flex;align-items:flex-end;gap:20px;flex-wrap:wrap}}.sw{{display:flex;min-height:150px}}.sw div{{padding:14px;display:flex;flex-direction:column;justify-content:flex-end;min-width:0}}.sw span{{font-size:15px}}
@media(max-width:760px){{.sw{{flex-direction:column}}.sw div{{min-height:76px}}}}
{APP_CSS}{css}</style></head><body><main>{body}</main></body></html>''')


page("retriever", "retriever", "Familjen Grotesk", '''
:root{--ink:#15131c;--bg:#e4efee;--teal:#0f6b72;--eye:#f3c877}
main{display:grid;grid-template-columns:repeat(12,1fr);gap:10px;padding:10px;max-width:1500px;margin:auto}main>*{background:#fff;padding:28px;min-width:0}
.hero{grid-column:span 7;background:var(--teal);padding:0;display:flex;align-items:flex-end}.hero img{width:100%}
.say{grid-column:span 5;display:flex;flex-direction:column;justify-content:space-between;gap:40px;background:var(--ink);color:#fff}
h1{font-size:clamp(52px,7.2vw,112px);line-height:.92;font-weight:700;letter-spacing:-.04em}.say p{font-size:22px;max-width:26em}.name{font-size:30px;font-weight:700;letter-spacing:-.02em}
.pick{outline:6px solid var(--eye);outline-offset:-6px}.a{grid-column:span 4;display:flex;flex-direction:column;gap:18px;justify-content:space-between}.w{grid-column:span 12}.sw{grid-column:span 12;padding:0}
.mask{background:var(--eye)}.mask img{width:100%}@media(max-width:900px){.hero,.say,.a{grid-column:span 12}}''',
f'''<div class="hero"><img src="mark.svg" alt="Engraved golden retriever carrying a photo in its mouth"></div>
<div class="say"><p class="name">BridgeCraft</p><h1>Good file. Fetch.</h1><p>A free file browser for photos, video and design work. It finds the one you want and brings it to the app you edit in.</p></div>
<div class="a">{sizes("Retriever")}<p>Golden ears and a photo, even at 16 pixels.</p></div>
<div class="a pick"><h2>A soft mouth.</h2><p>Retrievers carry things without leaving a mark. Nothing is imported, and your files stay where they are.</p></div>
<div class="a mask"><h2>Familjen Grotesk</h2><p>Plain and quick, with a slight quirk in the curves. Bold for headlines, regular for everything else.</p></div>
<div class="w">{app("#f3c877")}</div>
{swatches([("River teal","#0f6b72","#fff",5),("Nose ink","#15131c","#fff",3),("Enamel","#e4efee","#15131c",3),("Golden coat","#f3c877","#15131c",1.4)])}''')

around = "".join(f'<li class="p{i}">{a}</li>' for i, a in enumerate(APPS))
page("octopus", "octopus", "Gabarito", '''
:root{--ink:#15131c;--bg:#ff7465;--deep:#7a1f2b;--foam:#ffe9e4}
.hero{max-width:1240px;margin:auto;padding:32px 24px 72px;text-align:center}h1{font-size:clamp(50px,8.5vw,124px);line-height:.95;font-weight:700;letter-spacing:-.03em}.name{font-size:28px;font-weight:700;margin-bottom:26px}
.hero>p:last-child{font-size:22px;max-width:32em;margin:auto}.ring{list-style:none;margin:36px 0;padding:0;display:grid;grid-template-columns:1fr minmax(0,520px) 1fr;grid-template-rows:repeat(4,1fr);gap:16px 28px;align-items:center}
.ring li{background:var(--foam);border-radius:99px;padding:12px 22px;font-weight:600;font-size:20px;border:3px solid var(--ink)}.ring .m{grid-area:1/2/5/3;background:none;border:0;padding:0}.ring .m img{width:100%}
.p0,.p1,.p2,.p3{grid-column:1}.p4,.p5,.p6,.p7{grid-column:3}.p0,.p4{grid-row:1}.p1,.p5{grid-row:2}.p2,.p6{grid-row:3}.p3,.p7{grid-row:4}
section{padding:72px 24px}.in{max-width:1192px;margin:auto}.foam{background:var(--foam)}.two{display:grid;grid-template-columns:1fr 1fr;gap:48px;align-items:center}.deep{background:var(--deep);color:#fff}.deep h2{font-size:44px;margin-bottom:28px}
@media(max-width:760px){.ring{grid-template-columns:1fr 1fr;grid-template-rows:auto}.ring li{grid-area:auto;font-size:16px;padding:10px}.ring .m{grid-column:1/3}.two{grid-template-columns:1fr}}''',
f'''<div class="hero"><p class="name">BridgeCraft</p><h1>Eight arms.<br>Eight apps.</h1><ul class="ring"><li class="m"><img src="mark.svg" alt="Engraved octopus holding four photos"></li>{around}</ul><p>One free place to browse your files, and a direct line to everything you make them in.</p></div>
<section class="foam"><div class="in two">{sizes("Octopus")}<div><h2>Gabarito</h2><p>Round and sturdy, like the suckers. It keeps the brand friendly even in small text.</p></div></div></section>
<section class="deep"><div class="in"><h2>Hand it over in one click.</h2>{app("#ff9a8e")}</div></section>
{swatches([("Reef coral","#ff7465","#15131c",6),("Foam","#ffe9e4","#15131c",3),("Deep","#7a1f2b","#fff",2),("Ink","#15131c","#fff",1.4)])}''')

waves = "".join(f'<path d="M0 {y}' + "".join(f'q30 -{22 - k * 4} 60 0t60 0' for _ in range(12)) + f'" stroke="{c}" stroke-width="{7 - k}" fill="none"/>' for k, (y, c) in enumerate(((50, "#f2a03d"), (92, "#5b6cc0"), (130, "#4354a4"))))
page("pelican", "pelican", "Zilla Slab", '''
:root{--ink:#15131c;--bg:#f3f1ea;--sea:#2b3a7c;--bill:#f2a03d}
.top{background:var(--sea);color:#fff}.top .in{display:grid;grid-template-columns:1fr 1.15fr;gap:40px;align-items:center}.in{max-width:1240px;margin:auto;padding:0 28px}
.words{padding:44px 0}h1{font-size:clamp(56px,7.6vw,112px);line-height:.92;font-weight:700;letter-spacing:-.025em;margin:48px 0 24px}.words p{font-size:23px;max-width:25em}.words .name{font-size:32px;font-weight:700}.top img{width:100%}
.sea{display:block;width:100%;height:150px;background:var(--sea)}.story{display:grid;grid-template-columns:1.6fr 1fr 1fr;gap:48px;padding:64px 28px}.story p{margin-top:10px}.story div:first-child h2{font-size:44px}
.row{display:grid;grid-template-columns:1fr auto;gap:56px;align-items:center;padding-bottom:64px}.appw{padding-bottom:64px}
@media(max-width:760px){.top .in,.story,.row{grid-template-columns:1fr}.words{padding-bottom:0}h1{margin-top:28px}}''',
f'''<div class="top"><div class="in"><div class="words"><p class="name">BridgeCraft</p><h1>Carry the whole shoot.</h1><p>A free file browser with room for everything: photos, video, layered files and projects, all in one place.</p></div><img src="mark.svg" alt="Engraved pelican with three photos in its beak"></div></div>
<svg class="sea" viewBox="0 0 1440 150" preserveAspectRatio="xMidYMid slice" aria-hidden="true">{waves}</svg>
<div class="in story"><div><h2>Scoop it up, sort it out, drop it off.</h2><p>Open a folder, star the keepers, and send them to a Craft app or an Adobe one.</p></div><div><h2>Nothing to import</h2><p>It opens the folders you already have.</p></div><div><h2>Nothing to pay</h2><p>Free and open source under MIT.</p></div></div>
<div class="in appw">{app("#f2a03d")}</div>
<div class="in row"><div><h2>Zilla Slab</h2><p>Square-shouldered serifs with the feel of a harbour sign. Bold for headlines, regular for reading.</p></div>{sizes("Pelican")}</div>
{swatches([("Harbour blue","#2b3a7c","#fff",5),("Sailcloth","#f3f1ea","#15131c",4),("Bill orange","#f2a03d","#15131c",2),("Ink","#15131c","#fff",1.6),("Beak-tip red","#e2574c","#15131c",1.2)])}''')
print("wrote", ", ".join(sorted(os.listdir(f"{HERE}/../variants"))))
