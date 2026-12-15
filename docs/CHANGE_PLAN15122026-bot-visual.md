# План: визуальное обновление бота — фаза 1

> **Для исполнителя:** план написан так, чтобы его можно было выполнить без знания кодовой базы. Сначала прочитай спеку `docs/CHANGE_PLAN15122026-bot-visual-design.md` и раздел «Как устроено сейчас» в ней, затем делай задачи по порядку. Каждая задача — отдельный коммит. Шаги помечены чекбоксами (`- [ ]`). Проверки после каждой задачи: `cargo test --workspace`; в конце — полный verify-набор (`npx tsc --noEmit`, `npm run lint`, `npm test`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`). Rust-сборка требует Strawberry Perl в PATH (см. AGENTS.md).

**Цель:** цветные кнопки, disabled-пагинация, сворачиваемые цитаты и `<tg-time>` в Telegram-боте — без изменения логики визарда.

**Архитектура:** бот шлёт сырой JSON через `reqwest`; новые поля Bot API (`style`, `disabled`, `<blockquote expandable>`, `<tg-time>`) — это строки в существующих построителях. Центральная точка рефактора — функция `kb()` в `src-tauri/src/bot.rs`, через которую проходят все инлайн-клавиатуры.

**Спека:** `docs/CHANGE_PLAN15122026-bot-visual-design.md` (цветовая карта — там, она обязательна к исполнению).

## Глобальные ограничения

- Все новые пользовательские строки — только в `src-tauri/src/bot/text.rs` на трёх языках (ru/be/en), правило проекта.
- `callback_data` — 1–64 байта; существующий тест это проверяет, не сломать.
- **Disabled-кнопка НЕ должна содержать `callback_data`**: наблюдения за API (ноябрь 2026) показывают, что сервер отбрасывает `disabled`, если задан `callback_data`. Disabled-кнопка сериализуется как `{"text": ..., "disabled": {}}` плюс опциональный `style`.
- Цитаты не вкладываются друг в друга (ограничение Bot API); `<`/`>`/`&` внутри — только через `escape()`.
- Пользовательские данные в репозиторий не попадают; коммиты под noreply-identity.
- Никаких новых зависимостей.

## Review Focus

Наиболее вероятные места укусов, каждое закреплено тестом в своей задаче:

1. Disabled + `callback_data` в одной кнопке — сервер молча выкидывает `disabled`, кнопка остаётся активной → тест сериализации в задаче 1.
2. Комментарий пользователя с `<`, `>`, `&` внутри `<blockquote>` — сломанная разметка/отклонённое сообщение → тест экранирования в задаче 7.
3. Плюрализация «Ещё N категорий»: n=1, 2, 5, 11, 21 различаются в ru/be → тест в задаче 6.
4. Граница пагинации: элементов ровно `PAGE` — ряда нет вообще; `PAGE+1` — две страницы, `◀️` disabled → тест в задаче 5.
5. `<tg-time>` с битым/не-RFC3339 `createdAt` — не должно ломать карточку: откат на старый `local_stamp` → тест в задаче 8.

## Как устроено сейчас (минимум для исполнения)

- `src-tauri/src/bot.rs` — `fn kb(rows: Vec<Vec<(String, String)>>) -> Value` (строка ~222): превращает кортежи `(текст, callback)` в `{"inline_keyboard": [[{"text","callback_data"}]]}`. Используется в `wizard.rs` (один вызов в конце `view()`) и `notify.rs` (клавиатура напоминаний).
- `src-tauri/src/bot/wizard.rs` — `fn view(...)` строит `keys: Vec<Vec<(String, String)>>` по экранам; хелпер `fn button(d, lang, key, action) -> (String, String)` (строка ~359); `fn push_pages(d, len, keys)` (строка ~1170) добавляет `◀️`/`▶️` только когда есть куда листать; `fn reply_keyboard(lang)` (строка ~1228) — постоянная reply-клавиатура; `fn entry_lines(...)` (строка ~564) — строки карточки операции, включая комментарий; `fn tx_details(...)` (строка ~698) — карточка операции с `created`/`changed` через `local_stamp`.
- `src-tauri/src/bot/report.rs` — `summary_text` (топ-5 категорий, остальные отбрасываются `.take(5)`), `rates_text` (+`bsb_lines`: блок БСБ покупка/продажа).
- `src-tauri/src/bot/text.rs` — `tr(lang, key)` — матч ключей на тройки (ru, be, en); `escape`, `money`, `progress`, `local_stamp` (строка ~326) и др.
- Тесты wizard.rs (модуль `#[cfg(test)]` в конце файла) строят черновики, вызывают `view()` и проверяют JSON клавиатуры (`keys["inline_keyboard"][0][0]["text"]`) и тексты. `TestEnv` (строка ~2256) даёт `state()` и `ctx`.

---

### Задача 1: тип `Btn` и сериализация `kb()` со `style`/`disabled`

**Файлы:**
- Modify: `src-tauri/src/bot.rs` (функция `kb`, строка ~222)
- Modify: `src-tauri/src/bot/wizard.rs` (`button` ~359, `push_pages` ~1170, все точки построения кортежей в `view`, `reply_keyboard` не трогаем)
- Modify: `src-tauri/src/bot/notify.rs` (клавиатура напоминаний ~261)

**Interfaces:**
- Produces (для всех поздних задач):
  ```rust
  // src-tauri/src/bot.rs, видимость — как у kb (приватная в bot, доступна подмодулям)
  struct Btn {
      text: String,
      action: String,
      style: Option<&'static str>, // только "danger" | "success" | "primary"
      disabled: bool,
  }
  impl Btn {
      fn new(text: String, action: String) -> Self;      // style: None, disabled: false
      fn danger(self) -> Self;
      fn success(self) -> Self;
      fn primary(self) -> Self;
      fn disabled(self) -> Self;
  }
  fn kb(rows: Vec<Vec<Btn>>) -> Value;
  ```
- Сериализация одной кнопки: `{"text": text}` + `"style": s` если задан + либо `"callback_data": action` (обычная), либо `"disabled": {}` БЕЗ `callback_data` (если `disabled`).
- Consumes: ничего из других задач.

- [ ] **Шаг 1: падающий тест сериализации**

В `src-tauri/src/bot.rs` создать `#[cfg(test)] mod tests` (если нет) с тестом:

```rust
#[test]
fn kb_serializes_style_and_disabled() {
    let v = kb(vec![vec![
        Btn::new("a".into(), "act:1".into()).danger(),
        Btn::new("b".into(), "act:2".into()).disabled(),
    ]]);
    let row = &v["inline_keyboard"][0];
    assert_eq!(row[0]["style"], "danger");
    assert_eq!(row[0]["callback_data"], "act:1");
    assert!(row[1]["disabled"].is_object());
    assert!(row[1].get("callback_data").is_none()); // сервер иначе выкидывает disabled
    // обычная кнопка без стиля не несёт лишних полей
    let plain = kb(vec![vec![Btn::new("c".into(), "act:3".into())]]);
    let b = &plain["inline_keyboard"][0][0];
    assert!(b.get("style").is_none() && b.get("disabled").is_none());
}
```

- [ ] **Шаг 2: прогнать — должно упасть**

Run: `cargo test -p finance-app kb_serializes` (имя crate — из `src-tauri/Cargo.toml`, `[package] name = "finance-app"`)
Expected: FAIL — `Btn` не существует.

- [ ] **Шаг 3: реализовать `Btn` и новую `kb()`**

Сигнатуры из Interfaces. Тело тривиально из теста. Затем механическая миграция вызовов: `fn button(...)` в wizard.rs теперь возвращает `Btn` (`Btn::new(tr(lang, key), format!("{}:{action}", d.revision))`); все `keys` в `view()` — `Vec<Vec<Btn>>`; кортежи от `format!` оборачиваются `Btn::new(text, action)`; `push_pages` пушит `Btn::new`; в notify.rs три кортежа оборачиваются. Компилятор сам покажет все точки — типы не сойдутся.

- [ ] **Шаг 4: прогнать тесты — зелёные**

Run: `cargo test --workspace`
Expected: PASS, включая все существующие тесты wizard.rs (они работают на уровне JSON и не должны заметить рефактор).

- [ ] **Шаг 5: коммит**

```bash
git add src-tauri/src/bot.rs src-tauri/src/bot/wizard.rs src-tauri/src/bot/notify.rs
git commit -m "refactor(bot): тип Btn с поддержкой style/disabled в kb()"
```

---

### Задача 2: цвета в меню и постоянной reply-клавиатуре

**Файлы:**
- Modify: `src-tauri/src/bot/wizard.rs` (экран `Menu` в `view` ~802, `reply_keyboard` ~1228)
- Test: там же, модуль тестов

**Interfaces:**
- Consumes: `Btn` из задачи 1 — `.danger()/.success()/.primary()`.
- Produces: ничего именованного; цветовая карта — из спеки.

- [ ] **Шаг 1: падающий тест**

В тестах wizard.rs есть построение черновика и вызов `view(state, &d, &ctx)` — повторить паттерн существующего теста `screens_navigation` для `Step::Menu`:

```rust
#[test]
fn menu_buttons_carry_styles() {
    // ... TestEnv, Draft { step: Step::Menu, .. }, view()
    let (_, keys) = view(state, &d, &ctx).unwrap();
    let s = keys.to_string();
    // первая строка: expense — danger, income — success; transfer — primary
    let row0 = keys["inline_keyboard"][0].as_array().unwrap();
    assert_eq!(row0[0]["style"], "danger");
    assert_eq!(row0[1]["style"], "success");
    let row1 = keys["inline_keyboard"][1].as_array().unwrap();
    assert_eq!(row1[0]["style"], "primary");
    // остальные кнопки меню — без style
    assert!(!s.contains("\"balance\"") || !row1[1].get("style").is_some());
}
```

(Точные индексы сверить с раскладкой `Menu` в `view`: строка 0 — expense/income, строка 1 — transfer/balance.)

- [ ] **Шаг 2: прогнать — FAIL** (`cargo test -p finance-app menu_buttons_carry_styles`)

- [ ] **Шаг 3: применить цвета**

В `view`/`Menu`: `b("expense", "kind:expense").danger()`, `b("income", "kind:income").success()`, `b("transfer", "kind:transfer").primary()` — остальное без стиля. Хелпер `b` возвращает `Btn` после задачи 1, методы-построители чейнятся.

В `reply_keyboard()`: кнопкам `expense`/`income` добавить поле `"style"` (`"danger"`/`"success"`) прямо в JSON — это `KeyboardButton` reply-клавиатуры, механика та же. `balance`/`menu` — без стиля.

- [ ] **Шаг 4: прогнать — PASS** (`cargo test --workspace`)

- [ ] **Шаг 5: коммит**

```bash
git commit -m "feat(bot): цветные кнопки в меню и reply-клавиатуре (расход/доход/перевод)"
```

---

### Задача 3: цвета в визарде ввода и диалогах

**Файлы:**
- Modify: `src-tauri/src/bot/wizard.rs` (шаги `Time`/`Comment`/`Photo` — `save_now`; нижний ряд `back`/`cancel`; `Review` — `save`; `Cancel` — `discard`/`continue`; `Undo` — `undo_confirm`)

**Interfaces:**
- Consumes: `Btn` методы из задачи 1.

- [ ] **Шаг 1: падающий тест**

```rust
#[test]
fn wizard_action_buttons_carry_styles() {
    // save в Review — success
    let mut d = /* Draft на шаге Review (паттерн из amount_time_and_navigation) */;
    let (_, keys) = view(state, &d, &ctx).unwrap();
    let flat: Vec<&Value> = keys["inline_keyboard"].as_array().unwrap()
        .iter().flat_map(|r| r.as_array().unwrap()).collect();
    let by_cb = |cb: &str| flat.iter().find(|b| b["callback_data"].as_str().unwrap().ends_with(cb)).copied();
    assert_eq!(by_cb(":save").unwrap()["style"], "success");
    // cancel в нижнем ряду — danger
    assert_eq!(by_cb(":cancel").unwrap()["style"], "danger");
    // save_now на шаге Time — success
    d.step = Step::Time; d.editing = false;
    let (_, keys) = view(state, &d, &ctx).unwrap();
    assert!(keys.to_string().contains("save_now") && keys.to_string().contains("\"success\""));
    // Cancel-диалог: discard — danger, continue — primary
    d.step = Step::Cancel;
    let (_, keys) = view(state, &d, &ctx).unwrap();
    let flat: Vec<&Value> = keys["inline_keyboard"].as_array().unwrap()
        .iter().flat_map(|r| r.as_array().unwrap()).collect();
    let disc = flat.iter().find(|b| b["callback_data"].as_str().unwrap().ends_with(":discard")).unwrap();
    let cont = flat.iter().find(|b| b["callback_data"].as_str().unwrap().ends_with(":continue")).unwrap();
    assert_eq!(disc["style"], "danger");
    assert_eq!(cont["style"], "primary");
}
```

Замечание исполнителю: callback в кнопках имеет префикс ревизии (`{revision}:{action}`), поэтому поиск через `ends_with`.

- [ ] **Шаг 2: прогнать — FAIL**

- [ ] **Шаг 3: применить цвета по карте спеки**

`save` → `.success()`, `save_now` → `.success()`, нижний ряд `cancel` → `.danger()`, `discard` → `.danger()`, `continue` → `.primary()`, `undo_confirm` → `.danger()`. Всё остальное не трогать (выбор сущностей, `back`, `skip`, `edit` в Review — без стиля).

- [ ] **Шаг 4: прогнать — PASS** (`cargo test --workspace`)

- [ ] **Шаг 5: коммит** `git commit -m "feat(bot): цвета действий в визарде (сохранить/отмена/сброс)"`

---

### Задача 4: цвета в карточках операции и цели

**Файлы:**
- Modify: `src-tauri/src/bot/wizard.rs` (экраны `TxView`/`TxDelete` ~962, `Goal` ~941)

- [ ] **Шаг 1: падающий тест**

```rust
#[test]
fn txview_and_goal_buttons_carry_styles() {
    // TxView: edit — primary, delete — danger; TxDelete: delete_yes — danger
    // (паттерн: TestEnv с операцией, d.step = Step::TxView, d.tx = Some(id) —
    //  смотри существующий тест transfer_back_and_edit для построения операции)
    // Goal: goal_add — success, goal_sub и goal_archive — без style
}
```

Точные assertions: `by_cb(":txedit")["style"] == "primary"`, `by_cb(":txdel")["style"] == "danger"`, `by_cb(":txdel_yes")["style"] == "danger"`, `by_cb(":gop:add")["style"] == "success"`, у `gop:sub`/`gop:archive` поля `style` нет.

- [ ] **Шаг 2: прогнать — FAIL**

- [ ] **Шаг 3: применить цвета** — `edit` → `.primary()` (только в `TxView`; `edit` в Review остаётся без стиля — они в разных ветках матча, проверить по коду), `delete`/`delete_yes` → `.danger()`, `goal_add` → `.success()`.

- [ ] **Шаг 4: прогнать — PASS**

- [ ] **Шаг 5: коммит** `git commit -m "feat(bot): цвета в карточках операции и цели"`

---

### Задача 5: стабильная пагинация через disabled

**Файлы:**
- Modify: `src-tauri/src/bot/wizard.rs` (`push_pages` ~1170)

**Interfaces:**
- Consumes: `Btn::disabled()` из задачи 1.

- [ ] **Шаг 1: падающий тест**

```rust
#[test]
fn pagination_row_is_stable() {
    // вспомогательный вызов push_pages напрямую (она приватная — тест в том же файле)
    let mut d = Draft { page: 0, ..Draft::default() };
    d.revision = 7;
    let mut keys = Vec::new();
    // 11 элементов при PAGE=10 → две страницы: обе кнопки всегда в ряду
    push_pages(&d, 11, &mut keys);
    let row = &keys[0];
    assert_eq!(row.len(), 2);
    assert!(row[0].disabled);            // ◀️ на первой странице выключена
    assert!(!row[1].disabled);           // ▶️ активна
    d.page = 1;
    let mut keys = Vec::new();
    push_pages(&d, 11, &mut keys);
    assert!(!keys[0][0].disabled && keys[0][1].disabled);
    // ровно PAGE элементов — ряда нет вообще
    let mut keys = Vec::new();
    push_pages(&d, 10, &mut keys);
    assert!(keys.is_empty());
    // 21 элемент, средняя страница — обе активны
    d.page = 1;
    let mut keys = Vec::new();
    push_pages(&d, 21, &mut keys);
    assert!(!keys[0][0].disabled && !keys[0][1].disabled);
}
```

Но: `push_pages` пушит `Vec<Btn>`, поэтому тесту нужны публичные-в-модуле поля `Btn` или проверка через JSON: удобнее изменить `push_pages` так, чтобы тест читал поля `Btn` напрямую (поля `text/action/style/disabled` — `pub(crate)` или видимые в модуле). Решение за исполнителем, assertion-смысл фиксирован выше.

- [ ] **Шаг 2: прогнать — FAIL**

- [ ] **Шаг 3: переписать `push_pages`**

Логика: если `len <= PAGE` — ничего не пушим (одна страница, ряда нет никогда). Иначе всегда ряд из двух кнопок: `◀️` (`page-1`, `.disabled()` если `d.page == 0`), `▶️` (`page+1`, `.disabled()` если `(d.page + 1) * PAGE >= len`). Callback у disabled-кнопки в `Btn::new` всё равно передаём валидный — он не сериализуется (задача 1), но структура едина.

- [ ] **Шаг 4: прогнать — PASS** (`cargo test --workspace`; существующий тест `history_date_filter` проверяет `accepts(&d, "page:1")` — это про приём колбэков, не про рендер, не должен сломаться)

- [ ] **Шаг 5: коммит** `git commit -m "feat(bot): стабильный ряд пагинации с disabled-кнопками"`

---

### Задача 6: сворачиваемые цитаты в сводке и курсах

**Файлы:**
- Modify: `src-tauri/src/bot/report.rs` (`summary_text` ~323, `rates_text` ~222)
- Modify: `src-tauri/src/bot/text.rs` (хелпер плюрализации)
- Test: тесты в `report.rs` (модуль в конце файла) и `text.rs`

**Interfaces:**
- Produces:
  ```rust
  // src-tauri/src/bot/text.rs
  /// "Ещё N категорий" с правильным плюралем: ru/be — one/few/many, en — one/many.
  pub(super) fn more_categories(lang: &str, n: i64) -> String;
  ```

- [ ] **Шаг 1: падающий тест плюрализации** (в text.rs)

```rust
#[test]
fn more_categories_plurals() {
    assert_eq!(more_categories("ru", 1), "Ещё 1 категория");
    assert_eq!(more_categories("ru", 2), "Ещё 2 категории");
    assert_eq!(more_categories("ru", 5), "Ещё 5 категорий");
    assert_eq!(more_categories("ru", 11), "Ещё 11 категорий");
    assert_eq!(more_categories("ru", 21), "Ещё 21 категория");
    assert_eq!(more_categories("be", 2), "Яшчэ 2 катэгорыі");
    assert_eq!(more_categories("en", 1), "1 more category");
    assert_eq!(more_categories("en", 7), "7 more categories");
}
```

(Белорусские формы: катэгорыя/катэгорыі/катэгорый — те же правила, что в ru. Английский порядок — число перед словами, как в примере; подогнать под естественный en.)

- [ ] **Шаг 2: падающий тест сводки** (в report.rs)

Паттерн: существующий тестовый каркас report.rs имеет только `periods` — для `summary_text` нужен `AppState` с операциями. Исполнитель: посмотреть, как wizard-тесты строят `TestEnv` (state + актёры), и если вынос общего каркаса не тривиален — ограничиться строковым тестом чистой функции. Приоритет — покрыть логику сворачивания; допустимо вынести формирование «хвоста» категорий в чистую функцию:

```rust
// report.rs
/// Видимые топ-5 + хвост в <blockquote expandable>, либо всё видимое при len <= 5.
fn category_lines(lang: &str, slices: &[Slice], expense: i64, cur: &str) -> String;
```

Тест чистой функции: при 7 срезах вывод содержит `<blockquote expandable>`, первую строку `Ещё 2 категории` и 2 скрытые строки внутри цитаты; при 5 — цитаты нет; при 0 — пусто.

- [ ] **Шаг 3: прогнать — FAIL**

- [ ] **Шаг 4: реализовать**

`more_categories` — плюрализация: `n%10==1 && n%100!=11` → one; `n%10` в 2..=4 и `n%100` не в 12..=14 → few; иначе many (ru/be одинаково; en — one/many).

`summary_text`: заменить `.take(5)`-only рендер на `category_lines` — первые 5 как сейчас, срезы 6+ строками того же формата внутри `<blockquote expandable>Ещё N категорий\n…</blockquote>` (первая строка цитаты — заголовок, она видна в свёрнутом виде).

`rates_text`: блок БСБ завернуть в `<blockquote expandable>` — первой строкой внутри цитаты существующий заголовок `tr(lang, "rates_bsb")` (без перевода строки в конце), далее строки `bsb_lines`. Если `bsb` пуст — как сейчас, ничего. Важно: цитаты не бывают пустыми и не вкладываются — здесь вложенности нет.

- [ ] **Шаг 5: прогнать — PASS** (`cargo test --workspace`)

- [ ] **Шаг 6: коммит** `git commit -m "feat(bot): сворачиваемые детали в сводке и курсах"`

---

### Задача 7: комментарий операции — цитатой

**Файлы:**
- Modify: `src-tauri/src/bot/wizard.rs` (`entry_lines` ~564 — строка комментария)

**Interfaces:**
- Consumes: ничего; `escape` уже применяется к комментарию — сохранить это.

- [ ] **Шаг 1: падающий тест**

В существующем тестовом модуле wizard.rs: черновик с `comment = "хлеб <молоко> & сыр"`, шаг Review; проверить, что текст содержит `<blockquote>хлеб &lt;молоко&gt; &amp; сыр</blockquote>` и что label `tr(lang,"comment")` остался снаружи цитаты.

- [ ] **Шаг 2: прогнать — FAIL**

- [ ] **Шаг 3: реализовать** — в `entry_lines` строка комментария становится `format!("{}: <blockquote>{}</blockquote>", tr(lang, "comment"), escape(&d.comment))`. Тем самым цитата появляется и в визарде проверки, и в `tx_details` (он строится на `entry_lines`) — одной правкой.

- [ ] **Шаг 4: прогнать — PASS**

- [ ] **Шаг 5: коммит** `git commit -m "feat(bot): комментарий операции цитатой"`

---

### Задача 8: `<tg-time>` для «Создано/Изменено»

**Файлы:**
- Modify: `src-tauri/src/bot/text.rs` (хелпер) и `src-tauri/src/bot/wizard.rs` (`tx_details` ~698)

**Interfaces:**
- Produces:
  ```rust
  // text.rs
  /// <tg-time unix=".." format="dt">fallback</tg-time>; при не-RFC3339 входе — просто fallback.
  pub(super) fn tg_time(rfc3339: &str, fallback: &str) -> String;
  ```

- [ ] **Шаг 1: падающий тест**

```rust
#[test]
fn tg_time_formats_and_falls_back() {
    let s = tg_time("2026-11-04T15:30:00+00:00", "04.11.2026 18:30");
    assert!(s.starts_with("<tg-time unix=\"") && s.contains("\" format=\"dt\">04.11.2026 18:30</tg-time>"));
    assert_eq!(tg_time(" garbage ", "x"), "x");
}
```

- [ ] **Шаг 2: прогнать — FAIL**

- [ ] **Шаг 3: реализовать** — парсинг `chrono::DateTime::parse_from_rfc3339`, unix-секунды в атрибут, fallback — экранированный `escape()` внутри тега. В `tx_details` метки `created`/`changed`: `<tg-time>` оборачивает текущий вывод `local_stamp` (fallback = старое поведение).

- [ ] **Шаг 4: прогнать — PASS**

- [ ] **Шаг 5: коммит** `git commit -m "feat(bot): tg-time для меток создано/изменено"`

---

### Задача 9: единый типографический ритм заголовков

**Файлы:**
- Modify: `src-tauri/src/bot/wizard.rs` (`view` — экраны `Summary`, `Rates`, `Goals`/`History`)

**Объём (точно):** правило спеки — после жирного заголовка ровно одна пустая строка до тела. Привести три места: `Summary` (`"<b>{}</b>\n"` → `"\n\n"`), `Rates` (`"<b>{}</b>\n{}"` → `"\n\n{}"`), заголовок `Goals`/`History` (`"<b>{}{}</b>\n"` → `"\n\n"`). Остальные экраны уже соответствуют или имеют собственную структуру (шаги ввода с прогресс-линией — не трогаем; Menu — не трогаем: приветствие читается частью заголовка).

- [ ] **Шаг 1: падающий тест** — в существующем паттерне `screens_navigation`: для `Step::Summary` и `Step::Rates` assert `text.starts_with` с `"</b>\n\n"` после заголовка.

- [ ] **Шаг 2: FAIL → Шаг 3: правка → Шаг 4: PASS** (`cargo test --workspace`; проверить, что существующие assertions текстов не привязаны к старому числу `\n` — поправить их в том же коммите, если всплывут)

- [ ] **Шаг 5: коммит** `git commit -m "feat(bot): единый ритм заголовков в инфо-экранах"`

---

### Задача 10: verify-набор, CHANGELOG, финал

- [ ] **Шаг 1: полный verify**

Run: `npx tsc --noEmit && npm run lint && npm test` (из корня), затем `export PATH="<strawberry-perl>/perl/bin:$PATH"` и `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` (путь к Perl — см. AGENTS.md).
Expected: всё зелёное. Форматирование поправить `cargo fmt` заранее, не в коммите.

- [ ] **Шаг 2: CHANGELOG.md** — по-русски, дата и тема: «Бот: цветные кнопки, стабильная пагинация, сворачиваемые детали в отчётах». Коммит вместе с ним.

- [ ] **Шаг 3: коммит** `git commit -m "docs: changelog — визуальное обновление бота"`

- [ ] **Шаг 4: ручная визуальная проверка (передать пользователю)** — исполнитель НЕ делает сам: попросить пользователя запустить приложение и проверить в Telegram на десктопе и телефоне: цвета кнопок, серая пагинация на краях, сворачивание «Ещё N категорий» и курсов БСБ, отсутствие прыжков раскладки. Если клиенты старые и что-то не рендерится — это мягкая деградация по спеке, не баг; решение о доработке — за пользователем.

---

## Самопроверка плана (пройдена при написании)

- Покрытие спеки: цветовая карта → задачи 2–4; disabled-пагинация → 5; сворачивание → 6–7; tg-time → 8; ритм → 9; CHANGELOG/verify → 10. Фаза 2 (rich-таблицы) сознательно вне плана.
- Согласованность типов: `Btn` определён в задаче 1 и используется в 2–5; `more_categories`/`tg_time` — в 6/8 соответственно.
- Ничего не требует Premium и новых зависимостей.
