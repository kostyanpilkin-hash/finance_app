"""Generate branded installer images (NSIS / WiX / dmg) for the Finance app.

Style: emerald-700 -> emerald-400 gradient + the white wallet icon,
same palette as scripts/generate-icon.py. Rendered at 2x and downscaled.

Usage: python scripts/generate-installer-images.py
Writes BMP/PNG assets into src-tauri/installer/ — committed to the repo so
CI (release.yml) can bundle them into the installers.

installer/ui/* — full-window backgrounds (baked gradient+icon+static text)
and bitmap buttons for the custom single-window NSIS installer. Layout
constants below must stay in sync with the NSIS UI code in
src-tauri/installer/installer.nsi; ui/layout.json is the shared reference.
"""
from PIL import Image, ImageDraw, ImageFont
import json
import os

ROOT = os.path.join(os.path.dirname(__file__), "..")
OUT = os.path.join(ROOT, "src-tauri", "installer")
UI_OUT = os.path.join(OUT, "ui")
ICON = os.path.join(ROOT, "src-tauri", "icons", "icon.png")
CONF = os.path.join(ROOT, "src-tauri", "tauri.conf.json")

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


# ---------------------------------------------------------------------------
# Custom single-window NSIS installer UI bitmaps.
#
# Window client area: 500x360 logical px. Bitmaps are saved at 2x (1000x720)
# and stretched into dialog-unit-sized controls at runtime, so they stay crisp
# on high-DPI displays. All static text is baked into the backgrounds; dynamic
# strings (percent, version compare line, errors) are live NSIS labels painted
# in the band color of their y position — see layout.json "bandColors".
# Layout constants must match src-tauri/installer/installer.nsi.
# ---------------------------------------------------------------------------

WIN_W, WIN_H = 500, 360          # logical px of the window client area
BTN = {"cx": 250, "cy": 246, "w": 150, "h": 36}  # same spot in every state
RS = 2                           # internal supersample on top of the 2x output

GRAD_TOP = EMERALD_DARK
GRAD_BOT = EMERALD_LIGHT


def band(y_logical):
    """RGB color of the vertical gradient at logical y — for label backgrounds."""
    return lerp(GRAD_TOP, GRAD_BOT, y_logical / (WIN_H - 1))


def hexrgb(rgb):
    return "%02X%02X%02X" % rgb


def ui_canvas():
    """Render-scale canvas (4x logical) with the vertical gradient."""
    w, h = WIN_W * 2 * RS, WIN_H * 2 * RS
    img = Image.new("RGB", (w, h))
    gd = ImageDraw.Draw(img)
    for y in range(h):
        gd.line([(0, y), (w, y)], fill=lerp(GRAD_TOP, GRAD_BOT, y / max(h - 1, 1)))
    return img


def u(v):
    """logical px -> render px"""
    return int(v * 2 * RS)


def ui_font(size_logical, bold=False):
    return font(int(size_logical * 2 * RS), bold=bold)


def ui_text(img, cx, cy, text, size, bold=False, fill=WHITE):
    d = ImageDraw.Draw(img)
    d.text((u(cx), u(cy)), text, font=ui_font(size, bold), fill=fill, anchor="mm")


def ui_icon(img, size, center):
    paste_icon(img, u(size), (u(center[0]), u(center[1])))


def ui_version(img, version):
    d = ImageDraw.Draw(img)
    d.text((u(492), u(348)), f"v{version}", font=ui_font(9),
           fill=(255, 255, 255), anchor="rm")


UI_SCALES = (100, 125, 150, 200)  # percent; one exact-size bitmap per DPI bucket, no runtime resampling


def save_ui(img, name):
    stem = name[:-4]
    for pct in UI_SCALES:
        w, h = round(WIN_W * pct / 100), round(WIN_H * pct / 100)
        final = img.resize((w, h), Image.LANCZOS).convert("RGB")
        final.save(os.path.join(UI_OUT, f"{stem}-{pct}.bmp"))
    print(f"ui/{stem}-* x{len(UI_SCALES)} written")


def bg_base(version):
    img = ui_canvas()
    ui_version(img, version)
    return img


def bg_welcome(version):
    img = bg_base(version)
    ui_icon(img, 64, (250, 96))
    ui_text(img, 250, 152, "Финансы", 26, bold=True)
    ui_text(img, 250, 186, "Учёт семейного бюджета", 12)
    save_ui(img, "bg-welcome.bmp")


def bg_progress(version):
    img = bg_base(version)
    ui_icon(img, 64, (250, 96))
    ui_text(img, 250, 152, "Финансы", 26, bold=True)
    ui_text(img, 250, 186, "Установка…", 12)
    save_ui(img, "bg-progress.bmp")


def bg_finish(version):
    img = bg_base(version)
    # white 18% circle badge with a hand-drawn check (no font glyph dependency)
    overlay = Image.new("RGBA", img.size, (0, 0, 0, 0))
    od = ImageDraw.Draw(overlay)
    cx, cy, r = u(250), u(82), u(20)
    od.ellipse([cx - r, cy - r, cx + r, cy + r], fill=(255, 255, 255, 46))
    img = Image.alpha_composite(img.convert("RGBA"), overlay).convert("RGB")
    d = ImageDraw.Draw(img)
    lw = u(2.4)
    pts = [(cx - u(7), cy + u(0.5)), (cx - u(2), cy + u(5.5)), (cx + u(8), cy - u(5))]
    d.line([pts[0], pts[1]], fill=WHITE, width=lw)
    d.line([pts[1], pts[2]], fill=WHITE, width=lw)
    ui_text(img, 250, 132, "Готово!", 20, bold=True)
    ui_text(img, 250, 162, "Финансы установлены", 12)
    save_ui(img, "bg-finish.bmp")


def bg_update(version):
    img = bg_base(version)
    ui_icon(img, 48, (250, 76))
    ui_text(img, 250, 124, "Уже установлено", 18, bold=True)
    # the version-compare line at y=152 is a live label — not baked
    save_ui(img, "bg-update.bmp")


def bg_uninstall(version):
    img = bg_base(version)
    ui_icon(img, 48, (250, 76))
    ui_text(img, 250, 124, "Удалить Финансы?", 18, bold=True)
    ui_text(img, 250, 152, "Программа будет удалена с этого компьютера", 11)
    save_ui(img, "bg-uninstall.bmp")


def bg_uninstalling(version):
    img = bg_base(version)
    ui_icon(img, 64, (250, 96))
    ui_text(img, 250, 152, "Финансы", 26, bold=True)
    ui_text(img, 250, 186, "Удаление…", 12)
    save_ui(img, "bg-uninstalling.bmp")


def ui_buttons():
    """Pill buttons baked over the gradient patch at the fixed button position,
    per language and state. White pill, emerald-700 text, pressed = mint tint."""
    actions = {
        "install": {"ru": "Установить", "en": "Install"},
        "launch": {"ru": "Запустить", "en": "Launch"},
        "update": {"ru": "Обновить", "en": "Update"},
        "reinstall": {"ru": "Переустановить", "en": "Reinstall"},
        "uninstall": {"ru": "Удалить", "en": "Uninstall"},
    }
    x0 = BTN["cx"] - BTN["w"] // 2
    y0 = BTN["cy"] - BTN["h"] // 2
    w, h = u(BTN["w"]), u(BTN["h"])
    # gradient patch at the button rect, rendered scale
    patch = Image.new("RGB", (w, h))
    pd = ImageDraw.Draw(patch)
    for yy in range(h):
        pd.line([(0, yy), (w, yy)],
                fill=lerp(GRAD_TOP, GRAD_BOT, (y0 * 2 * RS + yy) / (WIN_H * 2 * RS - 1)))
    for action, langs in actions.items():
        for lang, text in langs.items():
            img = patch.copy()
            d = ImageDraw.Draw(img)
            d.rounded_rectangle([0, 0, w - 1, h - 1], radius=h // 2, fill=WHITE)
            d.text((w // 2, h // 2), text, font=ui_font(13, bold=True),
                   fill=EMERALD_DARK, anchor="mm")
            for pct in UI_SCALES:
                bw, bh = round(BTN["w"] * pct / 100), round(BTN["h"] * pct / 100)
                final = img.resize((bw, bh), Image.LANCZOS)
                final.save(os.path.join(UI_OUT, f"btn-{action}-{lang}-{pct}.bmp"))
    print(f"ui/btn-* {len(actions) * 2 * len(UI_SCALES)} button bitmaps written")


def write_layout(version):
    layout = {
        "window": [WIN_W, WIN_H],
        "scales": list(UI_SCALES),
        "button": BTN,
        "iconCenter": [250, 96],
        "nameY": 152,
        "sloganY": 186,
        "linkY": 295,
        "versionRightBottom": [492, 348],
        "bandColors": {
            # y -> RGB hex of the gradient band, for SetCtlColors label backgrounds
            str(y): hexrgb(band(y))
            for y in (152, 186, 262, 278, 295)
        },
    }
    with open(os.path.join(UI_OUT, "layout.json"), "w", encoding="utf-8") as f:
        json.dump(layout, f, ensure_ascii=False, indent=2)
    with open(os.path.join(UI_OUT, "ASSETS-VERSION.txt"), "w") as f:
        f.write(version + "\n")
    print("ui/layout.json + ASSETS-VERSION.txt written")


def write_nsh():
    """brand-assets.nsh: File lists per DPI bucket (NSIS File needs compile-time paths)."""
    bs = chr(92)
    langs = ("ru", "en")
    inst_bg = ("welcome", "update", "progress", "finish")
    inst_btn = ("install", "reinstall", "update", "launch")
    lines = ["; generated by scripts/generate-installer-images.py - do not edit", ""]
    for pct in UI_SCALES:
        lines.append(f"!macro BRAND_EXTRACT_{pct}")
        for n in inst_bg:
            lines.append(f'  File /oname=$PLUGINSDIR{bs}bg-{n}.bmp "${{BRAND_UI_ASSETS}}{bs}bg-{n}-{pct}.bmp"')
        for a in inst_btn:
            for l in langs:
                lines.append(f'  File /oname=$PLUGINSDIR{bs}btn-{a}-{l}.bmp "${{BRAND_UI_ASSETS}}{bs}btn-{a}-{l}-{pct}.bmp"')
        lines.append("!macroend")
        lines.append("")
    lines.append("!macro BRAND_UNINST_FILES")
    for pct in UI_SCALES:
        for n in ("uninstall", "uninstalling"):
            lines.append(f'  File /oname=$INSTDIR{bs}uninstall-ui{bs}bg-{n}-{pct}.bmp "${{BRAND_UI_ASSETS}}{bs}bg-{n}-{pct}.bmp"')
        for l in langs:
            lines.append(f'  File /oname=$INSTDIR{bs}uninstall-ui{bs}btn-uninstall-{l}-{pct}.bmp "${{BRAND_UI_ASSETS}}{bs}btn-uninstall-{l}-{pct}.bmp"')
    lines.append("!macroend")
    with open(os.path.join(OUT, "brand-assets.nsh"), "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    print("brand-assets.nsh written")


def installer_ui():
    os.makedirs(UI_OUT, exist_ok=True)
    with open(CONF, encoding="utf-8") as f:
        version = json.load(f)["version"]
    bg_welcome(version)
    bg_progress(version)
    bg_finish(version)
    bg_update(version)
    bg_uninstall(version)
    bg_uninstalling(version)
    ui_buttons()
    write_layout(version)
    write_nsh()


def main():
    os.makedirs(OUT, exist_ok=True)
    nsis_header()
    nsis_sidebar()
    wix_banner()
    wix_dialog()
    dmg_background()
    installer_ui()


if __name__ == "__main__":
    main()
