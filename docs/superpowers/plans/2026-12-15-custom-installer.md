# Custom NSIS Installer Implementation Plan

> **For agentic workers:** implement task-by-task, native execution. Steps use checkbox (`- [ ]`) syntax.

**Goal:** Replace the stock MUI2 wizard of the NSIS installer with a single-window branded installer (full emerald gradient, 4 states) per the approved design.

**Architecture:** Fork Tauri bundler's `installer.nsi` (tag `@tauri-apps/cli-v2.11.4`) into `src-tauri/installer/installer.nsi`, wire it via `bundle.windows.nsis.template`. UI layer: classic NSIS wizard (`Page custom` nsDialogs pages + classic `Page instfiles`), wizard window resized and its Back/Next/Cancel buttons hidden — the same window flows through states. All non-UI logic (sections, registry, webview2, modes) stays byte-identical to stock. Assets pre-rendered as bitmaps by the Python generator. Fast iteration loop: edit a rendered copy compiled directly with makensis (seconds), integrate into the handlebars fork, verify with the real `npm run build:installer` once per milestone.

**Tech Stack:** NSIS 3 + nsDialogs (bundled in `~/AppData/Local/tauri/NSIS`), Tauri bundler handlebars template, Python/PIL for assets.

**Spec:** `docs/superpowers/specs/2026-12-15-custom-installer-design.md` — read it first.

## Global Constraints

- Окно: градиент emerald-700 `(4,120,87)` → emerald-400 `(52,211,153)`, белые тексты, иконка-кошелёк — как на утверждённых макетах в `.superpowers/brainstorm/8193-1797349162/content/installer-states.html`.
- 4 состояния: приветствие / прогресс / финал «Запустить»+галочка ярлыка / «уже установлено» с «Обновить» и ссылкой «Удалить вместо этого».
- Разрешение спека — интерактивное обновление (`basicUi` остаётся); `/S` silent и `/P` passive обязаны работать (анти-цель — сломать их).
- Деинсталляция версий, поставленных старым MUI2-установщиком и MSI (WixMode), обязана работать.
- Все handlebars-переменные и структура секций форка — как в оригинале; diff форка минимален (UI-слой + удалённые страницы).
- Тексты установщика: ru + en через LangString, как в стоке.
- Репозиторий публичный — ноль личных данных и локальных путей в коммитимых файлах (пути в шаблоне только относительные/handlebars).
- Windows, shell git-bash, перед cargo `export PATH="<strawberry-perl>/perl/bin:$PATH" (путь — см. AGENTS.md)`, без `> nul`.
- Не пушить. Коммиты локальные, с Devin-трейлером.

## Review Focus

1. **DPI 125%/150%** — битмапы не должны ломать раскладку: при PerMonitorV2 контролы масштабируются менеджером окон; ожидаемое поведение — растянутые фон/кнопки без смещения текстов. Тест — шаг в Task 5.
2. **Обновление поверх MUI2-установки 0.5.1** (текущий релиз): состояние «уже установлено» с корректными версиями, обновление проходит, приложение запускается. Тест — Task 7.
3. **Отмена msiexec при миграции с MSI** (код 1602): установщик не зависает и не молча падает — показывает ошибку/возврат. Тест — Task 7 (лучшее усилие; если msiexec цепочка сложна воспроизвести — хотя бы код-ревью ветки).
4. **Запуск при уже запущенном приложении** — системный MessageBox не перекрыт нашим окном-всегда-сверху; выбор OK продолжает установку. Тест — Task 7.
5. **`/S` silent-установка и последующая деинсталляция** — файлы/ярлыки/реестр как у стока (сравнение со стоковым установщиком 0.5.1). Тест — Task 7.

---

### Task 1: Ассеты установщика в генераторе

**Files:**
- Modify: `scripts/generate-installer-images.py`
- Create: `src-tauri/installer/ui/*.bmp` (генерируемые, коммитятся)

**Interfaces:**
- Produces: файлы `bg-welcome.bmp`, `bg-progress.bmp`, `bg-finish.bmp`, `bg-update.bmp`, `bg-uninstall.bmp`, `btn-white-{normal,pressed}.bmp`, `btn-pill-{normal,pressed}.bmp` в `src-tauri/installer/ui/` — размеры и раскладка ниже; их имена использует NSIS-шаблон (Task 4–6).

Решения (фиксируем тут, дальше не переобсуждаем):
- Размер клиентской области окна: **500×360** логических px (96 DPI). Битмапы генерим в **2×** (1000×720) и используем stretched-вывод — сглаживание на high-DPI.
- Градиент **строго вертикальный** (не диагональный — отступление от макета, незаметно глазу): горизонтальные полосы однотонные → непрозрачные лейблы с цветом фона полосы сливаются безпроблемно (техника прозрачных лейблов в NSIS ненадёжна). Цвет полосы в точке (x,y) вычислим: `lerp(dark, light, y/359)`.
- В фон **запекаем**: градиент, иконку (из `src-tauri/icons/icon.png`), «Финансы», слоган/статусные подписи, версию `vX.Y.Z` в углу. Версия — лейблом НЕ делаем: генератор читает версию из `src-tauri/tauri.conf.json` и запекает. Риск «забыли перегенерить» закрываем шагом проверки в Task 7 (скрипт сравнивает).
- Динамические надписи (процент, версии «установлена X → будет Y», ошибка) — лейблы поверх однотонных полос, цвет фона лейбла = цвет полосы в её y (константы выписать в шаблон из тех же функций генератора).
- Кнопки — bitmap-кнопки: генератор рисует pill-кнопку поверх вырезанного из того же градиента прямоугольника (фиксированные координаты на макете), так что скруглённые края сливаются. Состояния: normal + pressed (чуть темнее). Текст кнопки запечён («Установить»/«Запустить»/«Обновить» — разные битмапы? НЕТ: одна кнопка, текст — прозрачный поверх лейбл? — НЕТ, проще: у кнопок текст запечён, битмапы отдельные: `btn-install`, `btn-launch`, `btn-update`, по 2 состояния).
- Чекбокс «Ярлык на рабочем столе» и ссылка «Изменить папку»/«Удалить вместо этого» — НЕ битмапы: обычные Win32 контролы с цветами полосы (серый текст не нужен — белый 85%: `(216,240,231)` примерно — точный цвет по полосе).

Layout welcome (логические px, центр по x=250): иконка 64px центр y≈92; «Финансы» 26px bold y≈140; слоган 11px y≈172; кнопка 150×36 центр y≈240; ссылка y≈286; версия right-bottom (488,344) 9px. Остальные состояния — по макетам из spec. Точные координаты — в генераторе константами, там же комментарий «меняются в паре с custom-ui частью шаблона».

- [ ] **Step 1: Расширить `generate-installer-images.py`**

Добавить функции `installer_ui()`: генерация 5 фонов и кнопок в `src-tauri/installer/ui/`. Читать версию из `src-tauri/tauri.conf.json` (`json.load` — `version` или из `package.json`? — в tauri.conf.json `version` есть, проверить; если нет — из Cargo.toml workspace). Старые 5 ассетов (nsis-sidebar и пр.) оставить — MSI их использует; nsis-ключи из конфига уберём в Task 4.

- [ ] **Step 2: Прогон + пиксельные проверки**

Run: `python scripts/generate-installer-images.py` затем
```python
python -c "
from PIL import Image
im = Image.open('src-tauri/installer/ui/bg-welcome.bmp')
assert im.size == (1000, 720), im.size
px = im.convert('RGB')
# верх темнее низа (вертикальный градиент 700→400)
top, bot = px.getpixel((500, 4)), px.getpixel((500, 716))
assert abs(top[0]-4)<25 and abs(bot[1]-211)<30, (top, bot)
print('pixels ok', top, bot)
"
```
Expected: `pixels ok` + файлы всех 5 фонов и 6 кнопок существуют.

- [ ] **Step 3: Глазами**

Открыть `bg-welcome.bmp`/`bg-finish.bmp`/`bg-update.bmp`/`bg-uninstall.bmp` read-тулом — сравнить с макетами из `.superpowers/brainstorm/.../installer-states.html`. Нет overlap'ов, тексты читаемы, версия в углу.

---

### Task 2: Dev-loop — быстрая компиляция без cargo

**Files:**
- Create: `.superpowers/nsis-dev/` (gitignored — уже покрыто `.superpowers/`)

**Interfaces:**
- Produces: рабочий цикл «правка `installer-dev.nsi` → `makensis` за секунды → `dev-installer.exe`». Этим циклом пользуются Task 3–6 для механики UI; в конечный форк попадает только проверенное.

Решения: база — уже отрендеренный `target/release/nsis/x64/` (содержит абсолютные пути к реальным бинарям — dev-установщик ставит настоящее приложение). Копируем целиком в `.superpowers/nsis-dev/`, правим копию.

- [ ] **Step 1: Скопировать отрендеренное окружение**

```bash
mkdir -p .superpowers/nsis-dev && cp -r target/release/nsis/x64/* .superpowers/nsis-dev/ && ls .superpowers/nsis-dev/ | head
```
Expected: `installer.nsi`, `utils.nsh`, `FileAssociation.nsh`, `nsis_tauri_utils.dll` (или в Plugins), языковые файлы.

- [ ] **Step 2: Проверить компиляцию копии как есть**

Run: `cd .superpowers/nsis-dev && ~/AppData/Local/tauri/NSIS/makensis.exe installer.nsi 2>&1 | tail -5`
Expected: успех, exe собран. Если ругается на пути/плагины — разобраться (вероятно `!addplugindir` уже вшит). Зафиксировать рабочую команду в `.superpowers/nsis-dev/build.sh`.

- [ ] **Step 3: Smoke silent-прогон dev-установщика**

Run: `MSYS_NO_PATHCONV=1 .superpowers/nsis-dev/<out>.exe /S` затем проверить `%LOCALAPPDATA%/Финансы` (или куда ставит — сверить с шаблоном) и удалить через uninstall.exe `/S`. Expected: приложение ставится и удаляется — базовая механика копии жива.

---

### Task 3: Spike — механика кастомного UI в dev-loop

**Files:**
- Modify: `.superpowers/nsis-dev/installer-dev-ui.nsi` (throwaway-эксперименты)

**Interfaces:**
- Produces: рабочие ответы и сниппеты на вопросы ниже — их используют Task 4–6. Spike не коммитится.

Вопросы, на которые spike обязан ответить кодом (по одному мини-эксперименту на вопрос, фиксировать результат прямо в файле комментарием):
1. Классический wizard без MUI: `Page custom` + `Page instfiles` — как скрыть кнопки Back/Next/Cancel и бренд-текст (`GetDlgItem` на `$HWNDPARENT`, ID 1/2/3 + static 1018?) и как resize окна до 500×360 клиентки (`System::Call 'user32::SetWindowPos'`/`MoveWindow` + `AdjustWindowRect` учёт рамки). Когда делать — `.onGUIInit` или в show первой страницы.
2. Полноразмерный фон: `${NSD_CreateBitmap} 0 0 100% 100%` + `${NSD_SetStretchedImage}` — реально ли растягивает на весь контрол (сравнить с `NSD_SetImage`); z-order — битмап первый, остальное поверх. Куда класть файлы: `File /oname=$PLUGINSDIR\bg.bmp` до показа страницы.
3. Bitmap-кнопка: `nsDialogs::CreateControl BUTTON ... ${BS_BITMAP}` + `BM_SETIMAGE` — сливаются ли края с фоном, как задать pressed-state (нужен ли owner-draw или достаточно normal; если сложно — фиксируем «только normal, pressed опускаем»).
4. Лейблы: `${NSD_CreateLabel}` + `SetCtlColors $ctl 0xFFFFFF <bandcolor>` — выглядит ли бесшовно на полосе; SetCtlColors — стандартный макрос из WinCore? Проверить include.
5. Instfiles: классическая `Page instfiles` — можно ли в её show-callback (`MUI` не нужен — есть ли аналог pre/show для классики? — в классике коллбэки `Page instfiles` нет customfunction… проверить: у классики коллбэки задаются третьим параметром? `Page instfiles` не принимает — ТОГДА альтернатива: MUI_PAGE_INSTFILES с customfunction show, либо кастомная страница-имитация? — решить в spike по факту; критерий — возможность скрыть listbox и разместить свои контролы).
6. Как обновлять кастомный прогресс: реальный hwnd прогресс-бара instfiles (`FindWindow` по классу msctls_progress32 внутри страницы) — скрыть его и таймером (`System::Call user32::SetTimer` + callback или проще — нативный бар просто переместить/перестилизовать) — выбрать по простоте, зафиксировать решение. Fallback (принимаем заранее): оставить нативный themed-бар как есть в нашей раскладке, процент-число убрать из дизайна — отметить в spec если так.

- [ ] **Step 1:** мини-nsi с одним окном 500×360: фон stretched + лейбл + bitmap-кнопка, окно resized, кнопки скрыты. Компилим, запускаем, скриншот/глазами. Фиксируем сниппеты.
- [ ] **Step 2:** instfiles-эксперимент (вопросы 5–6): рестайл страницы прогресса. Фиксируем сниппеты и решение о прогрессе/проценте.
- [ ] **Step 3:** записать итоги spike в `.superpowers/nsis-dev/SPIKE-NOTES.md` — каждый вопрос: решение + 5–10 строк ключевого кода.

---

### Task 4: Форк шаблона + состояния приветствия/обновления

**Files:**
- Create: `src-tauri/installer/installer.nsi` (форк оригинала из `.superpowers/nsis-recon/installer-original.nsi`)
- Modify: `src-tauri/tauri.conf.json` (nsis.template)
- Modify: `.superpowers/nsis-dev/installer.nsi` (итерации, потом перенос)

**Interfaces:**
- Consumes: сниппеты из SPIKE-NOTES (Task 3); битмапы Task 1.
- Produces: `Page custom BrandWelcome` (состояния 1 и 4) с контрактом: кнопка «Установить/Обновить» валидирует и пропускает страницу; `$INSTDIR` по стоковой логике + необязательно переопределён «Изменить папку» (`${NSD_SelectFolderDialog}`); детект установки/версий — код из stock `PageReinstall` (переносим compare-логику в pre-функцию, ветки WixMode сохраняем).

Решения:
- Удаляем из форка: `MUI_PAGE_WELCOME`, `MUI_PAGE_LICENSE` (мёртвая), `PageReinstall`+`PageLeaveReinstall` (заменяем), `MUI_PAGE_DIRECTORY`, `MUI_PAGE_STARTMENU` (ярлык меню «Пуск» создаём безусловно — ровно как стоковый дефолт), `MUI_PAGE_FINISH`. Оставляем instfiles (по итогам spike — классика или MUI с customfunction).
- `Page custom BrandWelcome` ПЕРЕД instfiles; `Page custom BrandFinish` после.
- Тексты через `LangString` — добавить свои (installNow/updateNow/launchApp/changeFolder/deleteInstead/desktopShortcut/alreadyInstalledText…) в блок языков, ru+en.
- Пути к битмапам в `File /oname=$PLUGINSDIR\...`: относительные `..\..\..\..\src-tauri\installer\ui\…` от каталога рендера (`target/release/nsis/x64/`) — проверить в spike Task 2 шаге 3, что относительная адресация работает (иначе — альтернатива: копировать ui-битмапы в output dir… нет такого механизма; fallback: комментарием зафиксировать). Структура каталогов на CI идентична.

- [ ] **Step 1: Форк + baseline-сборка без изменений UI**

`cp .superpowers/nsis-recon/installer-original.nsi src-tauri/installer/installer.nsi`; в `tauri.conf.json` → `bundle.windows.nsis.template: "src-tauri/installer/installer.nsi"`. Прогон `npm run build:installer 2>&1 | tail -5` — установщик собирается и идентичен стоку. (Rust не менялся — сборка быстрая, пересобирается только бандлинг… на деле пересобирает и бинарь: ~10 мин, терпимо, дальше итерации без этого шага.)
- [ ] **Step 2: В dev-loop вырезать страницы и вставить BrandWelcome** — состояния 1/4 по SPIKE-NOTES. Итерации до визуального совпадения с макетом (скриншоты мне на глаз).
- [ ] **Step 3: Перенос в форк** — diff dev-копии против оригинала перенести в `src-tauri/installer/installer.nsi` (handlebars-сохранность: проверить `grep -o '{{[^}]*}}'` — все переменные оригинала на месте, кроме удалённых UI-страниц).
- [ ] **Step 4: Реальная сборка + ручной прогон** — `npm run build:installer`; запуск exe: состояние приветствия как в макете; «Установить» ставит приложение; «Изменить папку» меняет цель. Краткий отчёт глазами.

---

### Task 5: Прогресс и финал

**Files:**
- Modify: `src-tauri/installer/installer.nsi` (через dev-loop итерации)

**Interfaces:**
- Consumes: решение о прогресс-баре из SPIKE-NOTES.
- Produces: instfiles-страница в фирменном виде (без details-лога), `Page custom BrandFinish` — состояние «Готово»: «Запустить» (логика stock `RunMainBinary`), чекбокс «Ярлык на рабочем столе» (по умолчанию on; leave-обработчик вызывает логику stock `CreateOrUpdateDesktopShortcut` — ту самую, что сток прячет под SHOWREADME). Passive: кастомные страницы пропускаются (аналог stock `SkipIfPassive`), instfiles автозакрывается — проверка `/P`.

- [ ] **Step 1:** dev-loop: рестайл instfiles по решению spike + DPI-тест: `systempropertiesadvanced`? — нет: сменить масштаб Windows нельзя безболезненно, вместо этого проверить логику: битмапы stretched-режим + контролы в dialog units. Smoke: `ResHacker` не нужен — просто код-ревью+комментарий. (Review Focus #1.)
- [ ] **Step 2:** dev-loop: BrandFinish + чекбокс + «Запустить».
- [ ] **Step 3:** перенос в форк, реальная сборка, прогон: полный цикл глазами.
- [ ] **Step 4:** `/P` и `/S` прогоны — passive без кнопок автозакрывается; silent молчит. (Global constraint.)

---

### Task 6: Деинсталлятор + состояние «уже установлено» (ветки)

**Files:**
- Modify: `src-tauri/installer/installer.nsi`

**Interfaces:**
- Produces: `UninstPage custom BrandUninstall` — одно окно: «Удалить Финансы?», чекбокс «Удалить данные приложения» (логика stock un.ConfirmShow/Leave переносится), кнопка «Удалить», прогресс — стоковый uninstfiles рестайл как у instfiles. Состояние «уже установлено» полностью: «Обновить/Переустановить/Установить» по compare-веткам, «Удалить вместо этого» (Exec uninstall.exe → quit), WixMode-цепочка msiexec как в стоке.

- [ ] **Step 1:** dev-loop: деинсталлятор-окно + uninstfiles.
- [ ] **Step 2:** dev-loop: ветки update/downgrade/wix по коду из stock PageReinstall; «Удалить вместо этого».
- [ ] **Step 3:** перенос + реальная сборка + прогон поверх живой 0.5.1 (Review Focus #2): версии в тексте корректные, обновление в ту же папку, запуск работает.
- [ ] **Step 4:** DPI smoke на 125% если возможно (либо код-ревью зафиксировать — Review Focus #1).

---

### Task 7: Проверочная матрица + хозяйство

**Files:**
- Modify: `CHANGELOG.md`
- Modify: `docs/superpowers/specs/2026-12-15-custom-installer-design.md` (отметить отступления: вертикальный градиент, ошибки — MessageBox вместо in-window retry если так решит spike, версия запечена в фон)
- Modify: `src-tauri/tauri.conf.json` (убрать nsis header/sidebar keys — мёртвые; добавить проверку версии)

**Interfaces:** финальное качество. Каждый пункт матрицы — фактический прогон с записью результата.

- [ ] **Step 1: Матрица** (все прогоны на dev-или-релизном exe из `installers/<date>`):
  1. чистая установка (удалить всё перед) → файлы, ярлык «Пуск», десктоп по галочке
  2. поверх той же версии → «Переустановить»
  3. поверх старой (поставить 0.5.1 стоковым, потом новый) → «Обновить» — Review Focus #2
  4. `/S` → молчит, работает — Review Focus #5: сравнить дерево файлов/ярлыков со стоковой установкой (diff состава)
  5. `/P` → прогресс без кнопок, автозакрытие
  6. запущенное приложение + установка → MessageBox не перекрыт — Review Focus #4
  7. деинсталляция с галочкой данных и без — %APPDATA% уходит/остаётся соответственно
  8. «Изменить папку» → ставит в выбранное
  9. «Удалить вместо этого» → деинсталлятор запускается, setup закрывается
  10. MSI-миграция — Review Focus #3 (если есть чем: старый MSI 0.4.0 в `target/release/bundle/msi/`)
- [ ] **Step 2: Скрипт-проверка свежести битмап** — `scripts/check-installer-assets.py` или шаг в генераторе: версия, запечённая в фоне, == версии из tauri.conf.json; без неё — предупреждение в CHANGELOG/плане. (Простое: генератор пишет `ui/ASSETS-VERSION.txt` с версией; проверка сравнивает.)
- [ ] **Step 3: CHANGELOG** — раздел `## Нереализовано` пополнить: кастомный одностраничный установщик, что изменилось для пользователя, известные отступления от макета.
- [ ] **Step 4: Финальная сборка из чистого состояния** — `npm run build:installer` с нуля (убедиться, что template-пути работают не только в dev), + быстрый smoke `/S`.
- [ ] **Step 5: Один локальный коммит** — `src-tauri/installer/`, `scripts/generate-installer-images.py`, `tauri.conf.json`, `CHANGELOG.md`, spec+plan docs. Без пуша. Проверка секретов/личных путей в коммитимом: `git grep -n "Work\\\\\|Users\\\\" -- src-tauri/installer scripts` — пусто.
