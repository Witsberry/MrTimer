#!/usr/bin/env python3
"""Generate every Mr.Timer brand asset from one geometry.

    python3 -m venv .venv && .venv/bin/pip install fonttools cairosvg pillow
    .venv/bin/python tools/brand.py

Writes assets/brand/*.svg (text converted to outlines, so they render the same
everywhere), PNG sizes, mrtimer.ico, mrtimer.icns, raw RGBA icons the app
embeds, and a small Archivo instance used for the Witsberry wordmark.

The mark: a stopwatch whose coral arc is the time tracked so far, the hand
pointing at the playhead where tracking currently is.
"""
import io
import math
import os
from pathlib import Path

import cairosvg
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "assets" / "brand"
FONTS = ROOT / "assets" / "fonts"

INK = "#0F1115"
INK_2 = "#1D2027"
PAPER = "#F4F4F1"
TRACK = "#2C3039"
CORAL_A = "#FF8A4C"
CORAL_B = "#FF4D2E"
CORAL = "#FF5C39"
AMBER = "#F2B544"

# ---------------------------------------------------------------- geometry
CX, CY, R = 50.0, 55.0, 26.5
SWEEP = 300.0  # degrees of tracked time on the dial
RING_W = 8.0


def polar(deg, r=R):
    a = math.radians(deg - 90)  # 0 deg = 12 o'clock, clockwise
    return CX + r * math.cos(a), CY + r * math.sin(a)


def arc_path(start, sweep, r=R):
    x0, y0 = polar(start, r)
    x1, y1 = polar(start + sweep, r)
    large = 1 if sweep > 180 else 0
    return f"M{x0:.2f} {y0:.2f} A{r} {r} 0 {large} 1 {x1:.2f} {y1:.2f}"


END = SWEEP  # playhead angle
HX, HY = polar(END, 14.5)
PX, PY = polar(END)


def glyph(ink=PAPER, arc="url(#arc)", track=TRACK, defs=True, playhead=None):
    """The stopwatch, 100x100 units, no background."""
    playhead = playhead or ink
    d = ""
    if defs:
        d += (f'<defs><linearGradient id="arc" x1="20" y1="20" x2="80" y2="85" gradientUnits="userSpaceOnUse">'
              f'<stop offset="0" stop-color="{CORAL_A}"/><stop offset="1" stop-color="{CORAL_B}"/></linearGradient></defs>')
    return d + f"""
  <rect x="44" y="13" width="12" height="6.5" rx="2.4" fill="{ink}"/>
  <rect x="47.6" y="18" width="4.8" height="9" fill="{ink}"/>
  <path d="M71.2 29.6 l4.6 -4.6" stroke="{ink}" stroke-width="5" stroke-linecap="round"/>
  <circle cx="{CX}" cy="{CY}" r="{R}" fill="none" stroke="{track}" stroke-width="{RING_W}"/>
  <path d="{arc_path(0, SWEEP)}" fill="none" stroke="{arc}" stroke-width="{RING_W}" stroke-linecap="round"/>
  <path d="M{CX} {CY} L{HX:.2f} {HY:.2f}" stroke="{ink}" stroke-width="5.2" stroke-linecap="round"/>
  <circle cx="{CX}" cy="{CY}" r="4.6" fill="{ink}"/>
  <circle cx="{PX:.2f}" cy="{PY:.2f}" r="5.6" fill="{playhead}" stroke="{INK}" stroke-width="2.2"/>"""


def tile_svg(size=1024, pad=0.0):
    """App icon: ink squircle tile with the glyph. `pad` shrinks the tile
    (macOS icons sit inside a margin)."""
    s = 100 * (1 - 2 * pad)
    o = 100 * pad
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="{size}" height="{size}" role="img" aria-label="Mr.Timer">
  <defs>
    <linearGradient id="tile" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{INK_2}"/><stop offset="1" stop-color="{INK}"/></linearGradient>
    <linearGradient id="sheen" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#FFFFFF" stop-opacity="0.10"/><stop offset="0.5" stop-color="#FFFFFF" stop-opacity="0"/></linearGradient>
    <linearGradient id="arc" x1="20" y1="20" x2="80" y2="85" gradientUnits="userSpaceOnUse"><stop offset="0" stop-color="{CORAL_A}"/><stop offset="1" stop-color="{CORAL_B}"/></linearGradient>
  </defs>
  <g transform="translate({o} {o}) scale({s / 100})">
    <rect width="100" height="100" rx="23" fill="url(#tile)"/>
    <rect width="100" height="100" rx="23" fill="url(#sheen)"/>
    <rect x="0.5" y="0.5" width="99" height="99" rx="22.5" fill="none" stroke="#FFFFFF" stroke-opacity="0.07"/>
    <g transform="translate(6 3) scale(0.88)">{glyph(defs=False)}
    </g>
  </g>
</svg>
"""


# ------------------------------------------------------------- wordmark
def text_outline(font_path, text, size, x, y, fills):
    """SVG <path>s for `text` (baseline at y). `fills` maps char index ->
    color, default first entry. Returns (svg, width)."""
    f = TTFont(font_path)
    gs = f.getGlyphSet()
    cmap = f.getBestCmap()
    upm = f["head"].unitsPerEm
    sc = size / upm
    out = []
    pen_x = x
    for i, ch in enumerate(text):
        g = cmap[ord(ch)]
        sp = SVGPathPen(gs)
        gs[g].draw(TransformPen(sp, (sc, 0, 0, -sc, pen_x, y)))
        out.append(f'<path d="{sp.getCommands()}" fill="{fills.get(i, fills["*"])}"/>')
        pen_x += gs[g].width * sc
    return "\n  ".join(out), pen_x - x


SEMIBOLD = FONTS / "Geist-SemiBold.ttf"


def wordmark(ink):
    # "Mr.Timer" with the full stop in coral: the playhead.
    return text_outline(SEMIBOLD, "Mr.Timer", 40, 0, 0, {"*": ink, 2: CORAL})


def logo_svg(ink, on):
    mark_size = 56
    words, w = wordmark(ink)
    gap = 16
    width = mark_size + gap + w + 2
    tile = tile_svg(mark_size).replace('<svg xmlns="http://www.w3.org/2000/svg"', '<svg')
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width:.1f} {mark_size}" width="{width * 4:.0f}" height="{mark_size * 4}" role="img" aria-label="Mr.Timer">
  {f'<rect width="100%" height="100%" fill="{on}"/>' if on else ''}
  {tile.replace(f'width="{mark_size}" height="{mark_size}"', f'x="0" y="0" width="{mark_size}" height="{mark_size}"')}
  <g transform="translate({mark_size + gap} {mark_size / 2 + 14})">
  {words}
  </g>
</svg>
"""


MEDIUM = FONTS / "Geist-Medium.ttf"


def banner_svg():
    """README / social banner: logo and line on their own ink tile, so it
    reads the same on light and dark pages (no theme switching needed)."""
    W, H = 880, 200
    mark = 96
    words, ww = text_outline(SEMIBOLD, "Mr.Timer", 64, 0, 0, {"*": PAPER, 2: CORAL})
    line, lw = text_outline(MEDIUM, "Time, kept honestly.", 22, 0, 0, {"*": "#9AA0AB"})
    block = mark + 32 + max(ww, lw)
    x0 = (W - block) / 2
    tile = tile_svg(mark).replace('<svg xmlns="http://www.w3.org/2000/svg"', '<svg')
    tile = tile.replace(f'width="{mark}" height="{mark}"', f'x="{x0:.1f}" y="{(H - mark) / 2:.1f}" width="{mark}" height="{mark}"')
    tx = x0 + mark + 32
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" width="{W}" height="{H}" role="img" aria-label="Mr.Timer: Time, kept honestly.">
  <defs>
    <linearGradient id="bannerbg" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#171A21"/><stop offset="1" stop-color="{INK}"/></linearGradient>
    <radialGradient id="glow" cx="0.3" cy="0.5" r="0.5"><stop offset="0" stop-color="{CORAL}" stop-opacity="0.22"/><stop offset="1" stop-color="{CORAL}" stop-opacity="0"/></radialGradient>
  </defs>
  <rect width="{W}" height="{H}" rx="24" fill="url(#bannerbg)"/>
  <rect width="{W}" height="{H}" rx="24" fill="url(#glow)"/>
  <rect x="0.5" y="0.5" width="{W - 1}" height="{H - 1}" rx="23.5" fill="none" stroke="#FFFFFF" stroke-opacity="0.08"/>
  {tile}
  <g transform="translate({tx:.1f} {H / 2 + 10:.1f})">
  {words}
  </g>
  <g transform="translate({tx + 2:.1f} {H / 2 + 46:.1f})">
  {line}
  </g>
</svg>
"""


def wordmark_svg(ink):
    words, w = wordmark(ink)
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 -32 {w + 2:.1f} 42" width="{(w + 2) * 4:.0f}" height="168" role="img" aria-label="Mr.Timer">
  {words}
</svg>
"""


def mono_svg():
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="512" height="512" role="img" aria-label="Mr.Timer">
  <g fill="currentColor" stroke="currentColor">{glyph(ink="currentColor", arc="currentColor", track="none", defs=False, playhead="currentColor").replace(f'stroke="{INK}"', 'stroke="none"')}
  </g>
</svg>
"""


def glyph_svg(ink=PAPER, track=TRACK):
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="512" height="512" role="img" aria-label="Mr.Timer">
  {glyph(ink=ink, track=track)}
</svg>
"""


def tray_svg(state):
    arc = {"idle": "#8A8F99", "work": CORAL, "break": AMBER}[state]
    sweep = SWEEP if state != "idle" else 0.01
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="8 6 84 84" width="64" height="64">
  <rect x="44" y="13" width="12" height="6.5" rx="2.4" fill="{PAPER}"/>
  <rect x="47.6" y="18" width="4.8" height="9" fill="{PAPER}"/>
  <circle cx="{CX}" cy="{CY}" r="{R}" fill="none" stroke="{PAPER}" stroke-opacity="0.45" stroke-width="{RING_W + 1}"/>
  {f'<path d="{arc_path(0, sweep)}" fill="none" stroke="{arc}" stroke-width="{RING_W + 3}" stroke-linecap="round"/>' if state != "idle" else ''}
  <path d="M{CX} {CY} L{HX:.2f} {HY:.2f}" stroke="{PAPER}" stroke-width="7" stroke-linecap="round"/>
  <circle cx="{CX}" cy="{CY}" r="6" fill="{PAPER}"/>
</svg>
"""


# ------------------------------------------------------------- witsberry
BERRY = "#9B2D7F"


def witsberry_mark_svg(ink=PAPER, ground=INK):
    # Geometry from Witsberry's own mark.
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200" width="200" height="200" role="img" aria-label="Witsberry">
  <circle cx="100" cy="110" r="78" fill="{BERRY}"/>
  <path d="M100 58 L100 104 M52 92 L76 148 L100 104 L124 148 L148 92" fill="none" stroke="{ground}" stroke-width="20" stroke-linejoin="round" stroke-linecap="round"/>
  <path d="M100 56 C100 36 116 24 138 20 C138 44 122 56 100 56 Z" fill="{ink}" stroke="{ground}" stroke-width="6" stroke-linejoin="round"/>
</svg>
"""


def archivo_instance():
    """Static Archivo (wdth 115, wght 650) cut to basic Latin: the Witsberry
    wordmark face, small enough to embed."""
    from fontTools.subset import Options, Subsetter
    from fontTools.varLib.instancer import instantiateVariableFont

    src = Path(os.environ.get("ARCHIVO", ""))
    if not src.is_file():
        print("  skip Archivo instance (set ARCHIVO=/path/Archivo-Variable.ttf)")
        return
    f = TTFont(src)
    inst = instantiateVariableFont(f, {"wdth": 115, "wght": 650})
    opts = Options()
    opts.layout_features = ["kern"]
    sub = Subsetter(opts)
    sub.populate(text="abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 .,&-")
    sub.subset(inst)
    inst.save(FONTS / "Archivo-Witsberry.ttf")
    print("  fonts/Archivo-Witsberry.ttf", (FONTS / "Archivo-Witsberry.ttf").stat().st_size, "bytes")


# ------------------------------------------------------------------ write
def png(svg, size):
    return Image.open(io.BytesIO(cairosvg.svg2png(bytestring=svg.encode(), output_width=size, output_height=size))).convert("RGBA")


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    (OUT / "png").mkdir(exist_ok=True)
    files = {
        "mrtimer-mark.svg": tile_svg(),
        "mrtimer-mark-macos.svg": tile_svg(pad=0.098),
        "mrtimer-glyph.svg": glyph_svg(),
        "mrtimer-glyph-on-light.svg": glyph_svg(ink=INK, track="#D9DAD5"),
        "mrtimer-mark-mono.svg": mono_svg(),
        "mrtimer-logo.svg": logo_svg(PAPER, None),
        "mrtimer-logo-on-light.svg": logo_svg(INK, None),
        "mrtimer-wordmark.svg": wordmark_svg(PAPER),
        "mrtimer-wordmark-on-light.svg": wordmark_svg(INK),
        "witsberry-mark.svg": witsberry_mark_svg(),
        "mrtimer-banner.svg": banner_svg(),
    }
    for name, svg in files.items():
        (OUT / name).write_text(svg)
        print("  brand/" + name)

    mark = files["mrtimer-mark.svg"]
    for s in (16, 24, 32, 48, 64, 128, 256, 512, 1024):
        png(mark, s).save(OUT / "png" / f"mrtimer-{s}.png")
    big = png(mark, 1024)
    big.save(OUT / "mrtimer.ico", sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
    png(files["mrtimer-mark-macos.svg"], 1024).save(OUT / "mrtimer.icns")
    for name in ("mrtimer-logo.svg", "mrtimer-logo-on-light.svg"):
        svg = files[name]
        out = Image.open(io.BytesIO(cairosvg.svg2png(bytestring=svg.encode())))
        out.save(OUT / "png" / name.replace(".svg", ".png"))
    print("  png sizes, mrtimer.ico, mrtimer.icns")

    # Raw RGBA the binary embeds (no image decoder in the app).
    raw = ROOT / "assets" / "icons"
    raw.mkdir(exist_ok=True)
    (raw / "app-256.rgba").write_bytes(png(mark, 256).tobytes())
    for st in ("idle", "work", "break"):
        (raw / f"tray-{st}-32.rgba").write_bytes(png(tray_svg(st), 32).tobytes())
        (OUT / f"tray-{st}.svg").write_text(tray_svg(st))
    print("  icons/*.rgba")
    archivo_instance()


if __name__ == "__main__":
    main()
