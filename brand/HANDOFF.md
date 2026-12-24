# BridgeCraft: brand handoff

This folder is the whole brand. **Read this first, then open `guidelines.html` in a browser.**

- **What BridgeCraft is:** a free file browser for photos, video and design work, for people who edit in the Craft apps or Adobe's
- **Personality:** quick, clever, dependable. Never corporate, precious or chaotic.
- **In one line:** river teal and morning mist, a golden retriever carrying a photo, and a thrown ball whose path is also a bridge
- **The family:** the beaver builds it (SketchCraft), the raccoon lights it (RenderCraft), the dog fetches it

## 1. Files

| Path | What it is |
| --- | --- |
| `tokens/tokens.json` | The source of truth. `tokens.css`, `tailwind.preset.js` and `tokens.flat.json` are generated from it |
| `logo/` | SVG masters, `png/`, `favicon.ico`, web manifest |
| `icons/` | UI icons in `currentColor`, plus `sprite.svg` |
| `imagery/` | The retriever, the throw, tracks, the empty folder, `art-direction.md` |
| `type/type.md`, `color/contrast.md` | Type scale; approved colour pairs (generated) |
| `layouts/<name>/index.html` | Reference pages: home, pricing, app, email, social-card |
| `retriever.py`, `build.py` | The code that draws everything |

To change a drawing, icon or logo, edit the Python, never the SVG. From the repo root:

```sh
python3 brand/build.py
node ~/.claude/skills/design/scripts/brand-export.mjs brand
```

## 2. Install

**Web:** load `tokens/tokens.css` first, then the font, then use only the variables.

```html
<link rel="preconnect" href="https://fonts.googleapis.com"><link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>
<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=Familjen+Grotesk:wght@400;500;600;700&display=swap">
```

**Tailwind:** add `presets: [require('./brand/tokens/tailwind.preset.js')]` and use the token classes (`bg-brand`, `text-on-brand`).

**The desktop app (Rust, egui):** take values from `tokens/tokens.flat.json`, using the dark set. Gold is the accent there: selection, stars and focus. Bundle the font with `type/OFL.txt`.

**Dark mode:** the app is dark. The website and emails are light only: put `data-theme="light"` on `<html>`.

## 3. Logo

| File | Use it for |
| --- | --- |
| `logo.svg` | The default |
| `logo-reversed.svg` | On dark or teal |
| `logo-mono.svg` | One colour only |
| `logo-stacked.svg` | Square spaces |
| `mark.svg` | Where the name is already present |
| `favicon.svg` | Anything under 48 px |
| `app-icon.svg` | Stores and launchers that round the corners themselves |

- **Smallest:** logo 110 px wide; engraved mark 48 px; small cut 16 px
- **Clear space:** a quarter of the tile on every side
- **Never:** stretch, recolour, add effects, or put it on something busy

The engraved files are about 360 KB because every hair is a stroke. On web pages, prefer the PNGs in `logo/png/` at small sizes.

```html
<link rel="icon" href="/favicon.ico" sizes="any">
<link rel="icon" href="/logo/favicon.svg" type="image/svg+xml">
<link rel="apple-touch-icon" href="/logo/png/apple-touch-icon-180.png">
<link rel="manifest" href="/site.webmanifest">
<meta name="theme-color" content="#0F6B72">
```

## 4. Colour

| Token | Hex | Role |
| --- | --- | --- |
| `--color-bg` | #EEF4F3 | Page |
| `--color-surface` | #FFFFFF | Cards |
| `--color-text` | #15131C | Text |
| `--color-muted` | #4F5F62 | Second-level text |
| `--color-brand` | #0F6B72 | Buttons, links, big fields |
| `--color-gold` | #F3C877 | His coat and the ball. One thing per screen on light pages; never text on a light background |
| `--color-night` | #15131C | Dark bands |

About 65% mist and white, 20% teal, 10% ink, 5% gold. Use only the text pairs in `color/contrast.md`. Status colours always come with words or an icon.

## 5. Type

Familjen Grotesk for everything, sentence case. Bold and tight for headlines, regular for reading. Full scale in `type/type.md`.

## 6. Layout and components

- 1200 px wide, 24 px at the sides, stacking at 820 px
- 8 px corners on controls, 14 px on cards, 12 px on windows. Flat: no shadows except on things that float
- One primary button per screen; secondary buttons are white with a `control` edge. On teal, the primary is gold
- Focus is a 3 px outline, 3 px away: teal on light, gold on teal
- Motion answers an action (`--motion-fast`, `--motion-normal`). Nothing fades in on scroll

When unsure, copy the matching page in `layouts/`.

## 7. Icons and imagery

Icons: 24 grid, 2 px line, round ends. Our own are `paw`, `ball`, `fetch` and `handoff`. The retriever appears once per screen and never talks. The throw joins two things. More in `imagery/art-direction.md`.

## 8. Voice

- **Sounds like:** "Good file. Fetch." "Renamed 40 files. You can undo it."
- **Never:** "Unleash your creative asset workflow." "Paw-some!"
- One dog joke per page at most, and none in an error message. Errors say what to do next
- Say only what works today. There are no installers yet
- Name other companies' apps only to say what BridgeCraft opens files in. Never use their logos

## 9. Checklist

- [ ] Only token colours, sizes and fonts, and approved colour pairs
- [ ] An approved logo file, at or above its smallest size, with clear space
- [ ] Favicons and theme colour installed
- [ ] Works at 375, 768 and 1280 px with no sideways scroll
- [ ] Focus is visible, and reduced motion is respected
- [ ] The copy follows the voice rules
