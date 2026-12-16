# План: брендированные установщики (NSIS + MSI + dmg)

Дата: 2026-12-15. Проект: `E:\Work\finance_app`.

## Решения (подтверждены)

- Охват: NSIS (-setup.exe, его же показывает автоапдейтер) + MSI + dmg.
- Глубина: свои картинки на стоковых шаблонах, без custom NSIS-шаблона.
- Стиль: emerald-градиент `emerald-700→400` + белый кошелёк (как `icon.png`).
- На картинках: логотип + «Финансы» + слоган «Учёт семейного бюджета» (только ru).
- `bundle.publisher`: «Финансы». Без EULA. NSIS `installMode: currentUser`.
- Версия на картинки не зашивается; языки мастера не меняются (be нет в WiX);
  `installerIcon` не задаём (Tauri берёт `icon.ico`); SmartScreen останется.

## Шаг 1. `scripts/generate-installer-images.py` → `src-tauri/installer/`

PIL-скрипт по образцу `generate-icon.py`; рендер 2x + downscale LANCZOS.
Шрифты: Segoe UI (segoeuib/segoeui) с fallback на Arial из `C:/Windows/Fonts`.

| Файл | Размер | Содержимое |
|---|---|---|
| `nsis-header.bmp` | 150×57 | белый фон, иконка 40px справа, «Финансы» emerald-700 слева |
| `nsis-sidebar.bmp` | 164×314 | полный emerald-градиент, иконка 104px, «Финансы» + слоган белым |
| `wix-banner.bmp` | 493×58 | белый фон, иконка 42px + «Финансы» emerald-700 |
| `wix-dialog.bmp` | 493×312 | слева панель 134px с градиентом + иконка + «Финансы»; справа белое (там текст WiX) |
| `dmg-background.png` | 1320×800 | бледно-мятный фон, emerald-стрелка → между позициями иконок |

BMP — RGB без альфы. Проверка: прогон скрипта + просмотр картинок.

## Шаг 2. `src-tauri/tauri.conf.json`

- `bundle.windows.nsis`: `+ headerImage`, `sidebarImage`, `installMode: "currentUser"`.
- `bundle.windows.wix`: `+ bannerBmp`, `dialogBmp`.
- `bundle.macOS.dmg`: `background`, `windowSize` 660×400,
  `appPosition` {180,170}, `applicationsFolderPosition` {480,170}.
- `bundle.publisher`: `"Финансы"`.

## Шаг 3. Сборка и проверка

`npm run build:installer` → MSI + NSIS в `installers/2026-12-15/`.
dmg — только в CI (на Windows не проверяется).

## Шаг 4. CHANGELOG + коммит

Секция `## 2026-12-15`. Один локальный коммит, без пуша.
