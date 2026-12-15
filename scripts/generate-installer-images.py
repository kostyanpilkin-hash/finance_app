"""Generate branded installer images (NSIS / WiX / dmg) for the Finance app.

Style: emerald-700 -> emerald-400 gradient + the white wallet icon,
same palette as scripts/generate-icon.py. Rendered at 2x and downscaled.

Usage: python scripts/generate-installer-images.py
Writes BMP/PNG assets into src-tauri/installer/ — committed to the repo so
CI (release.yml) can bundle them into the installers.
"""
from PIL import Image, ImageDraw, ImageFont
import os

ROOT = os.path.join(os.path.dirname(__file__), "..")
OUT = os.path.join(ROOT, "src-tauri", "installer")
ICON = os.path.join(ROOT, "src-tauri", "icons", "icon.png")

EMERALD_DARK = (4, 120, 87)     # emerald-700
EMERALD_LIGHT = (52, 211, 153)  # emerald-400
WHITE = (255, 255, 255)
MINT_BG = (247, 252, 249)

SS = 2  # supersample factor


def lerp(a, b, t):
    return tuple(int(a[i] + (b[i] - a[i]) * t) for i in range(3))


def gradient(size):
    """Top-to-bottom emerald gradient, same palette as the app icon."""
    w, h = size
    img = Image.new("RGB", size)
    gd = ImageDraw.Draw(img)
    for y in range(h):
        gd.line([(0, y), (w, y)], fill=lerp(EMERALD_DARK, EMERALD_LIGHT, y / max(h - 1, 1)))
    return img


def font(size, bold=False):
    """Segoe UI (handles Cyrillic); Arial as the universal fallback."""
    candidates = [
        "segoeuib.ttf" if bold else "segoeui.ttf",
        "arialbd.ttf" if bold else "arial.ttf",
    ]
    for name in candidates:
        try:
            return ImageFont.truetype(os.path.join("C:/Windows/Fonts", name), size)
        except OSError:
            continue
    return ImageFont.load_default()


def paste_icon(canvas, size_px, center):
    """Paste the app icon (rounded-square gradient + wallet) at the given center."""
    icon = Image.open(ICON).resize((size_px, size_px), Image.LANCZOS)
    canvas.paste(
        icon,
        (int(center[0] - size_px / 2), int(center[1] - size_px / 2)),
        icon,
    )


def centered(draw, cx, y, text, fnt, fill):
    w = draw.textlength(text, font=fnt)
    draw.text((cx - w / 2, y), text, font=fnt, fill=fill)


def save(img, name, size):
    img = img.resize((size[0], size[1]), Image.LANCZOS)
    path = os.path.join(OUT, name)
    img.save(path)
    print(f"{name} {size[0]}x{size[1]} written")


def nsis_header():
    """150x57: white background, wallet icon on the right, wordmark on the left."""
    s = SS
    w, h = 150 * s, 57 * s
    img = Image.new("RGB", (w, h), WHITE)
    paste_icon(img, 40 * s, (121 * s, 28.5 * s))
    d = ImageDraw.Draw(img)
    d.text((10 * s, h / 2), "Финансы", font=font(20 * s, bold=True), fill=EMERALD_DARK, anchor="lm")
    save(img, "nsis-header.bmp", (150, 57))


def nsis_sidebar():
    """164x314: full emerald gradient — left panel of welcome/finish pages."""
    s = SS
    w, h = 164 * s, 314 * s
    img = gradient((w, h))
    paste_icon(img, 104 * s, (82 * s, 94 * s))
    d = ImageDraw.Draw(img)
    centered(d, 82 * s, 170 * s, "Финансы", font(26 * s, bold=True), WHITE)
    f = font(13 * s)
    centered(d, 82 * s, 208 * s, "Учёт семейного", f, WHITE)
    centered(d, 82 * s, 224 * s, "бюджета", f, WHITE)
    save(img, "nsis-sidebar.bmp", (164, 314))


def wix_banner():
    """493x58: white top strip, icon + wordmark on the left."""
    s = SS
    w, h = 493 * s, 58 * s
    img = Image.new("RGB", (w, h), WHITE)
    paste_icon(img, 42 * s, (35 * s, 29 * s))
    d = ImageDraw.Draw(img)
    d.text((66 * s, h / 2), "Финансы", font=font(28 * s, bold=True), fill=EMERALD_DARK, anchor="lm")
    save(img, "wix-banner.bmp", (493, 58))


def wix_dialog():
    """493x312: emerald panel on the left (icon + wordmark); the right side
    stays white — the WiX wizard draws its own title/description text there."""
    s = SS
    w, h = 493 * s, 312 * s
    img = Image.new("RGB", (w, h), WHITE)
    panel_w = 134 * s
    img.paste(gradient((panel_w, h)), (0, 0))
    paste_icon(img, 88 * s, (67 * s, 108 * s))
    d = ImageDraw.Draw(img)
    centered(d, 67 * s, 178 * s, "Финансы", font(18 * s, bold=True), WHITE)
    save(img, "wix-dialog.bmp", (493, 312))


def dmg_background():
    """1320x800 (@2x of the 660x400 dmg window): pale mint background with an
    emerald arrow pointing from the app icon to the Applications folder."""
    w, h = 1320, 800
    img = Image.new("RGB", (w, h), MINT_BG)
    d = ImageDraw.Draw(img)
    # Drag arrow between icon centers: app at (360,340), Applications at (960,340).
    y0, y1 = 333, 347
    x0, tip = 560, 822
    d.rounded_rectangle([x0, y0, tip - 42, y1], radius=7, fill=EMERALD_LIGHT)
    d.polygon([(tip - 44, y0 - 16), (tip, (y0 + y1) // 2), (tip - 44, y1 + 16)], fill=EMERALD_LIGHT)
    img.save(os.path.join(OUT, "dmg-background.png"))
    print("dmg-background.png 1320x800 written")


def main():
    os.makedirs(OUT, exist_ok=True)
    nsis_header()
    nsis_sidebar()
    wix_banner()
    wix_dialog()
    dmg_background()


if __name__ == "__main__":
    main()
