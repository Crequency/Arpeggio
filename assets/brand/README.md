# Arpeggio README banners

Original, programmatically drawn vector artwork for the README headers. Nothing here is a screenshot, stock image or generated bitmap: the SVGs are built from shapes, gradients and glyph outlines by `generate_banner.py`, then rendered to PNG with Inkscape.

| File | Language | Notes |
| --- | --- | --- |
| `banner-zh.svg` / `banner-zh.png` | 简体中文 | used by the Chinese README; tagline “复制过的，都在这里。” |
| `banner-en.svg` / `banner-en.png` | English | used by the English README; tagline “Everything you copy, in tune.” |

Both PNGs are 1600×600 (8:3) and under 500 KB.

## Design concept — “Clipboard score”

- **Glass clipboard stack**: three translucent clipboard cards fanned out in depth. The front card holds abstract text, image, code and link rows (an illustration, not a UI screenshot), with the first row highlighted.
- **Three-note arpeggio**: the app icon's beamed three-note motif rises out of the stack, glowing cyan → blue → violet. A chord played one note at a time is an arpeggio; the clipboard history does the same with things you copy.
- **Lockup**: the vector-redrawn app icon, the Arpeggio wordmark, a short tagline and one meta line (Rust + Slint · Windows 10/11 x64 · local-first).
- **Palette**: midnight navy `#040714` → indigo `#1A1042`; brand blues `#0E73F8` → `#58B8FF` (taken from `ui/assets/appicon.png`); accent cyan `#7DD3FC` and violet `#8B7CFF`. All lettering is white / pale lavender.

## Files

- `generate_banner.py` — the generator (Python 3.10+). Shapes, gradients, filters, the icon redraw and the layout live here; text is converted to SVG paths with `fontTools`, so the SVGs have no `<text>` nodes and need no fonts when rendered.
- `banner-zh.svg`, `banner-en.svg` — vector sources (the canonical source files).
- `banner-zh.png`, `banner-en.png` — rendered 1600×600 PNGs with a 256-colour dithered palette.

## Regenerate

```powershell
python assets/brand/generate_banner.py            # SVG + PNG
python assets/brand/generate_banner.py --svg-only # SVG only
```

Dependencies: Python 3.10+, `fontTools`, `Pillow`, Inkscape 1.4+ (CLI), and for the nicest PNG palette optionally `imagequant` (`pip install imagequant`). Without `imagequant` the script falls back to Pillow's own 256-colour dithering; both outputs stay below 500 KB.

Fonts used to build the outlines (read from `ARPEGGIO_BANNER_FONT_DIR`, default `C:\Windows\Fonts`; both families are under the SIL Open Font License):

- `SourceSansPro-Semibold.otf` / `SourceSansPro-Regular.otf` — wordmark, English copy, eyebrow and meta.
- `NotoSansSC-VF.ttf` (weight 600 / 500 instances) — Chinese copy.

The committed SVGs are self-contained: they reference no external images, fonts or URLs. If you change colours or layout, update both language variants from the same script and re-check the rendered PNGs (text bounds are asserted to stay inside the left column).

## Reuse

The banner is part of the Arpeggio project and follows the repository's [Apache-2.0 license](../../LICENSE).
