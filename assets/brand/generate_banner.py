#!/usr/bin/env python3
r"""Generate the Arpeggio README banners from scratch (vector art, no stock assets).

Design: "Clipboard score" - a dark blue/violet glass stack of clipboard cards,
a luminous three-note arpeggio (the app-icon motif) and a typographic lockup.
All lettering is converted to SVG paths with fontTools, so the committed SVG
renders identically without the fonts installed. The PNGs are exported by
Inkscape at 1600x600 and recompressed with Pillow.

Outputs (next to this script):
    banner-zh.svg / banner-zh.png
    banner-en.svg / banner-en.png

Usage:
    python assets/brand/generate_banner.py            # SVG + PNG
    python assets/brand/generate_banner.py --svg-only # SVG only

Requirements:
    Python 3.10+, fontTools, Pillow, Inkscape 1.4+ (only for the PNG export).
    Optional: imagequant (pip install imagequant) for the best 256-colour
    dithered PNG. Without it the script falls back to Pillow's own dithering.
    Fonts read from ARPEGGIO_BANNER_FONT_DIR (default C:\Windows\Fonts):
        SourceSansPro-Semibold.otf, SourceSansPro-Regular.otf, NotoSansSC-VF.ttf
    Override the Inkscape CLI with the INKSCAPE environment variable or --inkscape.
"""
from __future__ import annotations

import argparse
import os
import subprocess
import sys
from pathlib import Path

from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

HERE = Path(__file__).resolve().parent
FONT_DIR = Path(os.environ.get("ARPEGGIO_BANNER_FONT_DIR", r"C:\Windows\Fonts"))
W, H = 1600, 600

SSP_SEMI = "SourceSansPro-Semibold.otf"
SSP_REG = "SourceSansPro-Regular.otf"
NOTO_SC = "NotoSansSC-VF.ttf"

_fonts: dict[tuple[str, int | None], TTFont] = {}


def get_font(filename: str, weight: int | None = None) -> TTFont:
    key = (filename, weight)
    if key not in _fonts:
        font = TTFont(FONT_DIR / filename)
        if weight is not None:
            font = instantiateVariableFont(font, {"wght": weight}, inplace=False)
        _fonts[key] = font
    return _fonts[key]


def _num(value: float) -> str:
    text = f"{value:.2f}".rstrip("0").rstrip(".")
    return "0" if text in ("", "-0") else text


def text_path(font: TTFont, text: str, size: float, x: float, baseline: float,
              tracking: float = 0.0) -> tuple[str, float]:
    """Return (SVG path data, advance width) for a single line of text."""
    upm = font["head"].unitsPerEm
    scale = size / upm
    cmap = font.getBestCmap()
    glyphs = font.getGlyphSet()
    hmtx = font["hmtx"]
    parts: list[str] = []
    cur = x
    for char in text:
        name = cmap.get(ord(char))
        if name is None:
            raise KeyError(f"font has no glyph for {char!r}")
        pen = SVGPathPen(glyphs, ntos=_num)
        glyphs[name].draw(TransformPen(pen, (scale, 0, 0, -scale, cur, baseline)))
        commands = pen.getCommands()
        if commands:
            parts.append(commands)
        cur += hmtx[name][0] * scale + tracking
    return " ".join(parts), cur - x - tracking


def bar(x: float, y: float, w: float, h: float, fill: str = "#FFFFFF",
        opacity: float = 0.9) -> str:
    return (f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{h / 2}" '
            f'fill="{fill}" fill-opacity="{opacity}"/>')


def sparkle(cx: float, cy: float, size: float, fill: str, opacity: float) -> str:
    k = size * 0.2
    d = (f"M {_num(cx)} {_num(cy - size)} L {_num(cx + k)} {_num(cy - k)} "
         f"L {_num(cx + size)} {_num(cy)} L {_num(cx + k)} {_num(cy + k)} "
         f"L {_num(cx)} {_num(cy + size)} L {_num(cx - k)} {_num(cy + k)} "
         f"L {_num(cx - size)} {_num(cy)} L {_num(cx - k)} {_num(cy - k)} Z")
    return f'<path d="{d}" fill="{fill}" fill-opacity="{opacity}"/>'


def note_shapes(fill: str) -> str:
    """The Arpeggio motif: three beamed eighth notes on an ascending beam."""
    out: list[str] = []
    for x, y_top in ((50, 170), (123, 138), (196, 106)):
        out.append(f'<line x1="{x}" y1="{y_top}" x2="{x}" y2="{y_top - 68}" '
                   f'stroke="{fill}" stroke-width="9.5" stroke-linecap="round"/>')
    out.append(f'<line x1="50" y1="100" x2="216" y2="37" stroke="{fill}" '
               f'stroke-width="23" stroke-linecap="round"/>')
    for cx, cy in ((31, 171), (104, 139), (177, 107)):
        out.append(f'<ellipse cx="{cx}" cy="{cy}" rx="27" ry="19.5" '
                   f'transform="rotate(-20 {cx} {cy})" fill="{fill}"/>')
    return "\n".join(out)


DEFS = """
<defs>
  <linearGradient id="bg" x1="0" y1="0" x2="1600" y2="600" gradientUnits="userSpaceOnUse">
    <stop offset="0" stop-color="#040714"/>
    <stop offset="0.42" stop-color="#080C22"/>
    <stop offset="0.74" stop-color="#111035"/>
    <stop offset="1" stop-color="#1A1042"/>
  </linearGradient>

  <radialGradient id="glowBlue" cx="0.5" cy="0.5" r="0.5">
    <stop offset="0" stop-color="#2E63FF" stop-opacity="0.60"/>
    <stop offset="0.45" stop-color="#2E63FF" stop-opacity="0.20"/>
    <stop offset="1" stop-color="#2E63FF" stop-opacity="0"/>
  </radialGradient>
  <radialGradient id="glowViolet" cx="0.5" cy="0.5" r="0.5">
    <stop offset="0" stop-color="#8B3DFF" stop-opacity="0.48"/>
    <stop offset="0.45" stop-color="#8B3DFF" stop-opacity="0.16"/>
    <stop offset="1" stop-color="#8B3DFF" stop-opacity="0"/>
  </radialGradient>
  <radialGradient id="glowCyan" cx="0.5" cy="0.5" r="0.5">
    <stop offset="0" stop-color="#0EA5E9" stop-opacity="0.26"/>
    <stop offset="1" stop-color="#0EA5E9" stop-opacity="0"/>
  </radialGradient>
  <radialGradient id="glowLeft" cx="0.5" cy="0.5" r="0.5">
    <stop offset="0" stop-color="#1D4ED8" stop-opacity="0.30"/>
    <stop offset="1" stop-color="#1D4ED8" stop-opacity="0"/>
  </radialGradient>
  <radialGradient id="glowPink" cx="0.5" cy="0.5" r="0.5">
    <stop offset="0" stop-color="#D946EF" stop-opacity="0.15"/>
    <stop offset="1" stop-color="#D946EF" stop-opacity="0"/>
  </radialGradient>
  <radialGradient id="glowNote" cx="0.5" cy="0.5" r="0.5">
    <stop offset="0" stop-color="#6DB7FF" stop-opacity="0.34"/>
    <stop offset="0.55" stop-color="#6D8CFF" stop-opacity="0.12"/>
    <stop offset="1" stop-color="#6D8CFF" stop-opacity="0"/>
  </radialGradient>
  <radialGradient id="vignette" cx="0.5" cy="0.45" r="0.78">
    <stop offset="0.55" stop-color="#01030C" stop-opacity="0"/>
    <stop offset="1" stop-color="#01030C" stop-opacity="0.62"/>
  </radialGradient>

  <linearGradient id="ringGrad" x1="860" y1="560" x2="1520" y2="80" gradientUnits="userSpaceOnUse">
    <stop offset="0" stop-color="#60A5FA" stop-opacity="0"/>
    <stop offset="0.45" stop-color="#93C5FD" stop-opacity="0.34"/>
    <stop offset="1" stop-color="#C4B5FD" stop-opacity="0.22"/>
  </linearGradient>

  <linearGradient id="iconBg" x1="0" y1="0" x2="0.25" y2="1">
    <stop offset="0" stop-color="#0E73F8"/>
    <stop offset="1" stop-color="#58B8FF"/>
  </linearGradient>
  <linearGradient id="wordGrad" x1="0" y1="0" x2="0.12" y2="1">
    <stop offset="0" stop-color="#FFFFFF"/>
    <stop offset="1" stop-color="#C9D5FF"/>
  </linearGradient>
  <linearGradient id="hairGrad" x1="94" y1="0" x2="720" y2="0" gradientUnits="userSpaceOnUse">
    <stop offset="0" stop-color="#FFFFFF" stop-opacity="0.24"/>
    <stop offset="1" stop-color="#FFFFFF" stop-opacity="0"/>
  </linearGradient>

  <linearGradient id="noteGrad" x1="20" y1="190" x2="212" y2="30" gradientUnits="userSpaceOnUse">
    <stop offset="0" stop-color="#8B7CFF"/>
    <stop offset="0.42" stop-color="#4E8DFF"/>
    <stop offset="0.72" stop-color="#58B6FF"/>
    <stop offset="1" stop-color="#A6F0FF"/>
  </linearGradient>

  <linearGradient id="cardFront" x1="0" y1="0" x2="1" y2="1">
    <stop offset="0" stop-color="#A9B8FF" stop-opacity="0.32"/>
    <stop offset="0.35" stop-color="#5264C8" stop-opacity="0.38"/>
    <stop offset="1" stop-color="#141A45" stop-opacity="0.86"/>
  </linearGradient>
  <linearGradient id="cardMid" x1="0" y1="0" x2="1" y2="1">
    <stop offset="0" stop-color="#7C8FFF" stop-opacity="0.26"/>
    <stop offset="0.4" stop-color="#384A9F" stop-opacity="0.32"/>
    <stop offset="1" stop-color="#121839" stop-opacity="0.80"/>
  </linearGradient>
  <linearGradient id="cardBack" x1="0" y1="0" x2="1" y2="1">
    <stop offset="0" stop-color="#A78BFA" stop-opacity="0.24"/>
    <stop offset="0.4" stop-color="#5B4BC4" stop-opacity="0.28"/>
    <stop offset="1" stop-color="#1A1448" stop-opacity="0.78"/>
  </linearGradient>
  <linearGradient id="strokeFront" x1="0" y1="0" x2="1" y2="1">
    <stop offset="0" stop-color="#FFFFFF" stop-opacity="0.55"/>
    <stop offset="0.35" stop-color="#C7D2FF" stop-opacity="0.26"/>
    <stop offset="1" stop-color="#93A4FF" stop-opacity="0.08"/>
  </linearGradient>
  <linearGradient id="strokeMid" x1="0" y1="0" x2="1" y2="1">
    <stop offset="0" stop-color="#FFFFFF" stop-opacity="0.32"/>
    <stop offset="1" stop-color="#93A4FF" stop-opacity="0.06"/>
  </linearGradient>
  <linearGradient id="strokeBack" x1="0" y1="0" x2="1" y2="1">
    <stop offset="0" stop-color="#FFFFFF" stop-opacity="0.24"/>
    <stop offset="1" stop-color="#A78BFA" stop-opacity="0.06"/>
  </linearGradient>
  <linearGradient id="sheen" x1="0" y1="0" x2="1" y2="0">
    <stop offset="0" stop-color="#FFFFFF" stop-opacity="0"/>
    <stop offset="0.5" stop-color="#FFFFFF" stop-opacity="0.13"/>
    <stop offset="1" stop-color="#FFFFFF" stop-opacity="0"/>
  </linearGradient>
  <linearGradient id="clipGrad" x1="0" y1="0" x2="0" y2="1">
    <stop offset="0" stop-color="#EEF2FF" stop-opacity="0.95"/>
    <stop offset="0.5" stop-color="#B9C6FF" stop-opacity="0.85"/>
    <stop offset="1" stop-color="#6F7FC4" stop-opacity="0.72"/>
  </linearGradient>
  <linearGradient id="rowActive" x1="0" y1="0" x2="1" y2="0">
    <stop offset="0" stop-color="#5B8CFF" stop-opacity="0.38"/>
    <stop offset="1" stop-color="#8B5CF6" stop-opacity="0.10"/>
  </linearGradient>
  <linearGradient id="accentGrad" x1="0" y1="0" x2="0" y2="1">
    <stop offset="0" stop-color="#67E8F9"/>
    <stop offset="1" stop-color="#818CF8"/>
  </linearGradient>
  <linearGradient id="thumbGrad" x1="0" y1="0" x2="1" y2="1">
    <stop offset="0" stop-color="#38BDF8"/>
    <stop offset="1" stop-color="#6366F1"/>
  </linearGradient>

  <filter id="blur22" x="-45%" y="-45%" width="190%" height="190%" color-interpolation-filters="sRGB">
    <feGaussianBlur stdDeviation="22"/>
  </filter>
  <filter id="blur8" x="-25%" y="-25%" width="150%" height="150%" color-interpolation-filters="sRGB">
    <feGaussianBlur stdDeviation="8"/>
  </filter>
  <filter id="noteGlow" x="-35%" y="-35%" width="170%" height="170%" color-interpolation-filters="sRGB">
    <feGaussianBlur in="SourceGraphic" stdDeviation="9" result="glow"/>
    <feComponentTransfer in="glow" result="glowA">
      <feFuncA type="linear" slope="0.7"/>
    </feComponentTransfer>
    <feMerge>
      <feMergeNode in="glowA"/>
      <feMergeNode in="SourceGraphic"/>
    </feMerge>
  </filter>

  <clipPath id="rightClip"><rect x="820" y="0" width="780" height="600"/></clipPath>
  <clipPath id="frontClip"><rect x="980" y="95" width="400" height="440" rx="30"/></clipPath>
  <clipPath id="midClip"><rect x="1045" y="85" width="400" height="440" rx="30"/></clipPath>
  <clipPath id="backClip"><rect x="1105" y="75" width="400" height="440" rx="30"/></clipPath>
  <clipPath id="thumbClip"><rect x="1032" y="247" width="58" height="54" rx="12"/></clipPath>
</defs>
"""


COPY = {
    "zh": {
        "eyebrow": "WINDOWS 剪贴板历史",
        "tagline": "复制过的，都在这里。",
        "meta": [("Rust + Slint", "ssp"), ("Windows 10/11 x64", "ssp"), ("本地优先", "noto")],
        "alt": "Arpeggio 横幅海报：深蓝紫色的玻璃剪贴板卡片上方悬浮着青蓝紫渐变的三连音符，左侧是 Arpeggio 字标和“复制过的，都在这里。”",
    },
    "en": {
        "eyebrow": "CLIPBOARD HISTORY FOR WINDOWS",
        "tagline": "Everything you copy, in tune.",
        "meta": [("Rust + Slint", "ssp"), ("Windows 10/11 x64", "ssp"), ("Local-first", "ssp")],
        "alt": "Arpeggio banner: a dark blue-violet glass stack of clipboard cards under a glowing cyan-blue-violet three-note motif, with the Arpeggio wordmark and the line “Everything you copy, in tune.”",
    },
}


def build_left(lang: str) -> tuple[str, dict[str, float]]:
    copy = COPY[lang]
    out: list[str] = []

    # App mark (vector redraw of the three-note icon).
    out.append('<g>')
    out.append('<rect x="92" y="84" width="68" height="68" rx="17" fill="url(#iconBg)"/>')
    out.append('<rect x="93.2" y="85.2" width="65.6" height="65.6" rx="15.8" fill="none" '
               'stroke="#FFFFFF" stroke-opacity="0.30" stroke-width="1.2"/>')
    out.append('<g transform="translate(93.5 87.8) scale(0.28)">')
    out.append(note_shapes("#FFFFFF"))
    out.append('</g></g>')

    # Eyebrow.
    if lang == "zh":
        d, w = text_path(get_font(NOTO_SC, 600), copy["eyebrow"], 19, 180, 127, 2.2)
    else:
        d, w = text_path(get_font(SSP_SEMI), copy["eyebrow"], 19, 180, 127, 2.9)
    out.append(f'<path d="{d}" fill="#A8B7E3"/>')

    # Wordmark.
    word_d, word_w = text_path(get_font(SSP_SEMI), "Arpeggio", 152, 88, 292, -2.0)
    out.append('<g filter="url(#blur8)" opacity="0.55" transform="translate(0 7)">'
               f'<path d="{word_d}" fill="#01030C"/></g>')
    out.append(f'<path d="{word_d}" fill="url(#wordGrad)"/>')

    # Tagline.
    if lang == "zh":
        d, tw = text_path(get_font(NOTO_SC, 600), copy["tagline"], 42, 94, 384, 1.0)
    else:
        d, tw = text_path(get_font(SSP_REG), copy["tagline"], 43, 94, 384, 0.2)
    out.append(f'<path d="{d}" fill="#DAE3FF"/>')

    # Hairline.
    out.append('<line x1="94" y1="432" x2="720" y2="432" stroke="url(#hairGrad)" stroke-width="1"/>')

    # Meta row with coloured separators.
    x = 94.0
    baseline = 482.0
    for i, (label, kind) in enumerate(copy["meta"]):
        if kind == "noto":
            font = get_font(NOTO_SC, 500)
            d, w = text_path(font, label, 20, x, baseline, 0.5)
        else:
            d, w = text_path(get_font(SSP_SEMI), label, 21, x, baseline, 0.3)
        out.append(f'<path d="{d}" fill="#A9B7DD"/>')
        x += w
        if i < len(copy["meta"]) - 1:
            out.append(f'<circle cx="{_num(x + 19)}" cy="{_num(baseline - 7)}" r="2.6" fill="#5E7BF0"/>')
            x += 38

    bounds = {"word_right": 88 + word_w, "tagline_right": 94 + tw, "meta_right": x}
    return "\n".join(out), bounds


def card(cx: float, cy: float, w: float, h: float, rot: float, body: str, stroke: str,
         clip_id: str, content: str) -> str:
    x, y = cx - w / 2, cy - h / 2
    sheen = (f'<rect x="{x - 80}" y="{y - 100}" width="96" height="{h + 200}" fill="url(#sheen)" '
             f'transform="rotate(-22 {cx} {cy})"/>')
    return "\n".join([
        f'<g transform="rotate({rot} {cx} {cy})">',
        f'  <rect x="{x}" y="{y + 20}" width="{w}" height="{h}" rx="30" fill="#01030C" opacity="0.6" filter="url(#blur22)"/>',
        f'  <rect x="{x}" y="{y}" width="{w}" height="{h}" rx="30" fill="url(#{body})" stroke="url(#{stroke})" stroke-width="1.6"/>',
        f'  <g clip-path="url(#{clip_id})">',
        f'    {sheen}',
        f'    {content}',
        '  </g>',
        f'  <rect x="{x + 1.2}" y="{y + 1.2}" width="{w - 2.4}" height="{h - 2.4}" rx="28.8" fill="none" stroke="url(#strokeFront)" stroke-width="1.1" opacity="0.75"/>',
        '</g>',
    ])


def build_art(lang: str) -> str:
    out: list[str] = []

    # Back cards (drawn first, furthest away).
    back_content = "\n".join([
        bar(1170, 150, 230, 12, "#FFFFFF", 0.10),
        bar(1170, 174, 150, 10, "#FFFFFF", 0.07),
        bar(1170, 250, 200, 10, "#FFFFFF", 0.07),
        bar(1170, 270, 260, 10, "#FFFFFF", 0.05),
        bar(1170, 360, 170, 10, "#FFFFFF", 0.07),
        bar(1170, 380, 220, 10, "#FFFFFF", 0.05),
    ])
    mid_content = "\n".join([
        bar(1140, 150, 230, 12, "#FFFFFF", 0.12),
        bar(1140, 174, 160, 10, "#FFFFFF", 0.08),
        '<rect x="1140" y="248" width="58" height="54" rx="12" fill="#FFFFFF" fill-opacity="0.08"/>',
        bar(1216, 258, 180, 10, "#FFFFFF", 0.12),
        bar(1216, 279, 130, 8, "#FFFFFF", 0.07),
        bar(1140, 360, 200, 10, "#FFFFFF", 0.08),
        bar(1140, 380, 140, 8, "#FFFFFF", 0.06),
    ])
    out.append(card(1305, 295, 400, 440, 11, "cardBack", "strokeBack", "backClip", back_content))
    out.append(card(1245, 305, 400, 440, 3, "cardMid", "strokeMid", "midClip", mid_content))

    # Front card content: abstract clipboard rows (no real UI screenshot).
    rows: list[str] = []
    # Row 1 - selected text item.
    rows.append('<rect x="1004" y="140" width="352" height="84" rx="20" fill="url(#rowActive)" '
                'stroke="#B7CCFF" stroke-opacity="0.45" stroke-width="1.1"/>')
    rows.append('<rect x="1018" y="164" width="4" height="36" rx="2" fill="url(#accentGrad)"/>')
    rows.append('<rect x="1032" y="158" width="48" height="48" rx="13" fill="#FFFFFF" fill-opacity="0.12"/>')
    rows.append(bar(1043, 170, 26, 4, "#FFFFFF", 0.9))
    rows.append(bar(1043, 180, 20, 4, "#FFFFFF", 0.9))
    rows.append(bar(1043, 190, 24, 4, "#FFFFFF", 0.9))
    rows.append(bar(1098, 162, 170, 10, "#FFFFFF", 0.95))
    rows.append(bar(1098, 183, 128, 8, "#DCE6FF", 0.58))
    rows.append(bar(1098, 199, 200, 8, "#B8C8FF", 0.32))
    # Row 2 - image item.
    rows.append('<rect x="1004" y="232" width="352" height="84" rx="20" fill="#FFFFFF" fill-opacity="0.04"/>')
    rows.append('<rect x="1032" y="247" width="58" height="54" rx="12" fill="url(#thumbGrad)"/>')
    rows.append('<g clip-path="url(#thumbClip)">'
                '<circle cx="1074" cy="263" r="6.5" fill="#FFFFFF" fill-opacity="0.85"/>'
                '<path d="M1032 301 L1052 278 L1066 291 L1078 274 L1090 301 Z" fill="#EAF3FF" fill-opacity="0.55"/>'
                '</g>')
    rows.append(bar(1106, 260, 170, 10, "#FFFFFF", 0.88))
    rows.append(bar(1106, 281, 206, 8, "#DCE6FF", 0.48))
    rows.append(bar(1106, 298, 120, 8, "#B8C8FF", 0.28))
    # Row 3 - code item.
    rows.append('<rect x="1004" y="324" width="352" height="84" rx="20" fill="#FFFFFF" fill-opacity="0.04"/>')
    rows.append('<rect x="1032" y="340" width="48" height="48" rx="13" fill="#FFFFFF" fill-opacity="0.10"/>')
    code_d, code_w = text_path(get_font(SSP_SEMI), "</>", 19, 0, 0)
    rows.append(f'<g transform="translate({_num(1056 - code_w / 2)} 369)">'
                f'<path d="{code_d}" fill="#CFF4FF" fill-opacity="0.9"/></g>')
    rows.append(bar(1104, 346, 66, 9, "#7DD3FC", 0.85))
    rows.append(bar(1178, 346, 82, 9, "#E9D5FF", 0.55))
    rows.append(bar(1104, 366, 150, 8, "#C7D2FE", 0.42))
    rows.append(bar(1104, 382, 90, 8, "#93C5FD", 0.45))
    # Row 4 - link item.
    rows.append('<rect x="1004" y="416" width="352" height="84" rx="20" fill="#FFFFFF" fill-opacity="0.04"/>')
    rows.append('<rect x="1032" y="432" width="48" height="48" rx="13" fill="#FFFFFF" fill-opacity="0.10"/>')
    rows.append('<g fill="none" stroke="#DDE7FF" stroke-opacity="0.85" stroke-width="2">'
                '<circle cx="1056" cy="456" r="11.5"/>'
                '<ellipse cx="1056" cy="456" rx="5" ry="11.5"/>'
                '<line x1="1044.5" y1="456" x2="1067.5" y2="456"/></g>')
    rows.append(bar(1104, 438, 186, 10, "#FFFFFF", 0.88))
    rows.append(bar(1104, 459, 156, 8, "#DCE6FF", 0.48))
    rows.append(bar(1104, 475, 118, 8, "#B8C8FF", 0.28))
    out.append(card(1180, 315, 400, 440, -7, "cardFront", "strokeFront", "frontClip", "\n".join(rows)))

    # Clipboard clip on top of the front card.
    out.append('<g transform="rotate(-7 1180 315)">')
    out.append('<rect x="1084" y="68" width="192" height="62" rx="24" fill="url(#clipGrad)" stroke="#F3F6FF" stroke-opacity="0.38" stroke-width="1.2"/>')
    out.append('<rect x="1136" y="86" width="88" height="16" rx="8" fill="#0B1130" fill-opacity="0.82"/>')
    out.append('<path d="M1106 82 H1254" stroke="#FFFFFF" stroke-opacity="0.55" stroke-width="2" stroke-linecap="round"/>')
    out.append('</g>')

    # Big luminous three-note motif.
    out.append('<ellipse cx="1440" cy="170" rx="270" ry="210" fill="url(#glowNote)"/>')
    out.append('<g transform="translate(1314 54) rotate(-3) scale(1.12)" filter="url(#noteGlow)">')
    out.append(note_shapes("url(#noteGrad)"))
    out.append('</g>')

    # Sparkles and dust.
    out.append(sparkle(1512, 68, 11, "#A5F3FF", 0.9))
    out.append(sparkle(1560, 322, 8, "#C4B5FD", 0.8))
    out.append(sparkle(1378, 52, 6, "#93C5FD", 0.8))
    out.append(sparkle(1556, 444, 5, "#7DD3FC", 0.55))
    out.append('<circle cx="1488" cy="330" r="2.2" fill="#A5F3FF" fill-opacity="0.6"/>')
    out.append('<circle cx="1530" cy="96" r="1.8" fill="#C4B5FD" fill-opacity="0.6"/>')
    out.append('<circle cx="1416" cy="300" r="1.6" fill="#93C5FD" fill-opacity="0.5"/>')

    return "\n".join(out)


def build_svg(lang: str) -> str:
    left, bounds = build_left(lang)
    art = build_art(lang)
    if bounds["word_right"] > 800 or bounds["tagline_right"] > 800 or bounds["meta_right"] > 800:
        raise SystemExit(f"left column overflows its column: {bounds}")
    print(f"[{lang}] text bounds: " + ", ".join(f"{k}={v:.1f}" for k, v in bounds.items()))

    staff: list[str] = []
    for i in range(5):
        y1 = 452 + i * 24
        y2 = y1 - 0.13 * (1600 - 820)
        staff.append(f'<line x1="820" y1="{y1}" x2="1600" y2="{_num(y2)}" '
                     'stroke="#A5B4FC" stroke-opacity="0.07" stroke-width="1"/>')

    background = "\n".join([
        '<rect width="1600" height="600" fill="url(#bg)"/>',
        '<ellipse cx="1280" cy="30" rx="700" ry="540" fill="url(#glowBlue)"/>',
        '<ellipse cx="1560" cy="580" rx="540" ry="460" fill="url(#glowViolet)"/>',
        '<ellipse cx="930" cy="590" rx="420" ry="330" fill="url(#glowCyan)"/>',
        '<ellipse cx="120" cy="560" rx="620" ry="470" fill="url(#glowLeft)"/>',
        '<ellipse cx="840" cy="-40" rx="330" ry="300" fill="url(#glowPink)"/>',
        '<rect width="1600" height="600" fill="url(#vignette)"/>',
        '<g clip-path="url(#rightClip)">',
        '  <g fill="none" stroke="url(#ringGrad)" stroke-width="1.4">',
        '    <circle cx="1240" cy="310" r="350"/>',
        '    <circle cx="1240" cy="310" r="410"/>',
        '    <circle cx="1240" cy="310" r="470" opacity="0.6"/>',
        '  </g>',
        "\n".join("  " + line for line in staff),
        '</g>',
    ])

    return "\n".join([
        '<?xml version="1.0" encoding="UTF-8"?>',
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}" role="img" aria-label="{COPY[lang]["alt"]}">',
        '  <title>Arpeggio</title>',
        f'  <desc>{COPY[lang]["alt"]}</desc>',
        DEFS,
        '  <g id="background">',
        background,
        '  </g>',
        '  <g id="lockup">',
        left,
        '  </g>',
        '  <g id="artwork">',
        art,
        '  </g>',
        '</svg>',
        '',
    ])


def find_inkscape(explicit: str | None) -> str:
    candidates = [explicit, os.environ.get("INKSCAPE"),
                  r"C:\Program Files\Inkscape\bin\inkscape.com", r"C:\Program Files\Inkscape\bin\inkscape.exe",
                  "inkscape"]
    for candidate in candidates:
        if candidate and (Path(candidate).exists() or candidate == "inkscape"):
            return candidate
    raise SystemExit("Inkscape not found; pass --inkscape or set INKSCAPE. Use --svg-only to skip PNG export.")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--svg-only", action="store_true", help="write SVG files only (skip Inkscape)")
    parser.add_argument("--inkscape", help="path to the Inkscape CLI")
    args = parser.parse_args()

    for lang in ("zh", "en"):
        svg = build_svg(lang)
        svg_path = HERE / f"banner-{lang}.svg"
        svg_path.write_text(svg, encoding="utf-8", newline="\n")
        print(f"wrote {svg_path.name} ({svg_path.stat().st_size} bytes)")

    if args.svg_only:
        return

    from PIL import Image

    inkscape = find_inkscape(args.inkscape)
    for lang in ("zh", "en"):
        svg_path = HERE / f"banner-{lang}.svg"
        png_path = HERE / f"banner-{lang}.png"
        cmd = [inkscape, str(svg_path), "--export-type=png",
               f"--export-filename={png_path}", "--export-width=1600",
               "--export-png-color-mode=RGB_8"]
        subprocess.run(cmd, check=True)
        with Image.open(png_path) as img:
            img = img.convert("RGB")
            if img.size != (W, H):
                raise SystemExit(f"unexpected PNG size {img.size}, wanted {(W, H)}")
            # Indexed colour + dithering keeps the 1600x600 PNG under 500 KB
            # while hiding banding in the dark gradients.
            try:
                import imagequant
                out = imagequant.quantize_pil_image(
                    img, dithering_level=1.0, max_colors=256,
                    min_quality=0, max_quality=100)
                encoder = "imagequant"
            except ImportError:
                palette = img.quantize(colors=256, method=Image.Quantize.MEDIANCUT)
                out = img.quantize(palette=palette, dither=Image.Dither.FLOYDSTEINBERG)
                encoder = "Pillow fallback"
            out.save(png_path, "PNG", optimize=True, compress_level=9)
            size = png_path.stat().st_size
            if size > 500 * 1024:
                raise SystemExit(f"{png_path.name} is {size} bytes (> 500 KB); install imagequant")
            print(f"rendered {png_path.name} ({size} bytes, {encoder})")


if __name__ == "__main__":
    main()
