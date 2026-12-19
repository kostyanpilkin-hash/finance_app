//! Telegram bot (host-side): pairing by code, card-based wizard, summaries,
//! scheduled notifications, status reporting and an error log.

use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use finance_storage::db::now_iso;
use finance_storage::{models::Source, repos, Actor, Entity};

use crate::Engine;

mod chart;
pub mod notify;
mod report;
mod rich;
mod text;
mod wizard;

// ---------- error log & status ----------

/// Appends a line to `<appdata>/logs/bot.log` (rotated at 1 MB). Never pass secrets.
fn log(message: &str) {
    crate::applog("bot.log", message);
    let mut s = STATUS.lock().unwrap_or_else(|e| e.into_inner());
    s.last_error = Some(message.chars().take(300).collect());
    s.last_error_at = Some(now_iso());
}

#[derive(Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct BotStatus {
    running: bool,
    last_poll: Option<String>,
    last_message: Option<String>,
    last_error: Option<String>,
    last_error_at: Option<String>,
}

static STATUS: Mutex<BotStatus> = Mutex::new(BotStatus {
    running: false,
    last_poll: None,
    last_message: None,
    last_error: None,
    last_error_at: None,
});

fn status_update(f: impl FnOnce(&mut BotStatus)) {
    f(&mut STATUS.lock().unwrap_or_else(|e| e.into_inner()));
}

// ---------- telegram api ----------

#[derive(Deserialize)]
struct TgResp<T> {
    ok: bool,
    result: Option<T>,
    #[serde(default)]
    description: String,
}

#[derive(Deserialize)]
struct TgUser {
    id: i64,
    username: Option<String>,
}

#[derive(Deserialize)]
struct TgMessage {
    message_id: i64,
    text: Option<String>,
    chat: TgChat,
    from: Option<TgUser>,
    photo: Option<Vec<TgPhoto>>,
}

#[derive(Deserialize)]
struct TgPhoto {
    file_id: String,
}

#[derive(Deserialize)]
struct TgChat {
    id: i64,
}

#[derive(Deserialize)]
struct TgCallback {
    id: String,
    data: Option<String>,
    message: Option<TgMessage>,
    from: TgUser,
}

#[derive(Deserialize)]
pub struct TgUpdate {
    pub update_id: i64,
    message: Option<TgMessage>,
    callback_query: Option<TgCallback>,
}

impl TgUpdate {
    /// Chat of the message or the callback.
    pub fn chat_id(&self) -> Option<i64> {
        self.message.as_ref().map(|m| m.chat.id).or_else(|| {
            self.callback_query
                .as_ref()
                .and_then(|c| c.message.as_ref())
                .map(|m| m.chat.id)
        })
    }

    pub fn from_id(&self) -> Option<i64> {
        self.message
            .as_ref()
            .and_then(|m| m.from.as_ref())
            .map(|u| u.id)
            .or_else(|| self.callback_query.as_ref().map(|c| c.from.id))
    }

    /// Text of the message (not the callback).
    pub fn text(&self) -> Option<&str> {
        self.message.as_ref().and_then(|m| m.text.as_deref())
    }
}

#[derive(Clone)]
pub struct Tg {
    pub http: reqwest::Client,
    pub token: String,
}

impl Tg {
    fn base(&self) -> String {
        format!("https://api.telegram.org/bot{}", self.token)
    }

    /// Calls a Bot API method. Errors never contain the token (URLs are stripped).
    async fn call<T: for<'de> Deserialize<'de>>(
        &self,
        method: &str,
        body: &Value,
    ) -> Result<Option<T>, String> {
        let r: TgResp<T> = self
            .http
            .post(format!("{}/{}", self.base(), method))
            .json(body)
            .timeout(Duration::from_secs(if method == "getUpdates" {
                40
            } else {
                20
            }))
            .send()
            .await
            .map_err(|e| format!("{method}: {}", e.without_url()))?
            .json()
            .await
            .map_err(|e| format!("{method}: {}", e.without_url()))?;
        if !r.ok {
            return Err(format!("{method}: {}", r.description));
        }
        Ok(r.result)
    }

    async fn answer(&self, id: &str, text: &str) {
        let _ = self
            .call::<Value>(
                "answerCallbackQuery",
                &json!({"callback_query_id": id, "text": text}),
            )
            .await;
    }

    async fn send(&self, chat: i64, text: &str) -> Result<(), String> {
        self.call::<Value>("sendMessage", &json!({"chat_id": chat, "text": text}))
            .await
            .map(|_| ())
    }

    /// sendPhoto with a hand-built multipart body (PNG bytes + HTML caption).
    async fn send_photo(&self, chat: i64, png: Vec<u8>, caption: &str) -> Result<(), String> {
        let boundary = format!("finance-{}", uuid::Uuid::new_v4().simple());
        let mut body = Vec::with_capacity(png.len() + 1024);
        for (name, value) in [
            ("chat_id", chat.to_string()),
            ("caption", caption.to_string()),
            ("parse_mode", "HTML".to_string()),
        ] {
            body.extend_from_slice(
                format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
                    .as_bytes(),
            );
        }
        body.extend_from_slice(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"photo\"; filename=\"chart.png\"\r\nContent-Type: image/png\r\n\r\n")
                .as_bytes(),
        );
        body.extend_from_slice(&png);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let r: TgResp<Value> = self
            .http
            .post(format!("{}/sendPhoto", self.base()))
            .header(
                reqwest::header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(body)
            .send()
            .await
            .map_err(|e| format!("sendPhoto: {}", e.without_url()))?
            .json()
            .await
            .map_err(|e| format!("sendPhoto: {}", e.without_url()))?;
        if r.ok {
            Ok(())
        } else {
            Err(format!("sendPhoto: {}", r.description))
        }
    }

    async fn updates(&self, offset: i64) -> Result<Vec<TgUpdate>, String> {
        let r: Option<Vec<TgUpdate>> = self
            .call("getUpdates", &json!({"offset": offset, "timeout": 25, "allowed_updates": ["message", "callback_query"]}))
            .await?;
        Ok(r.unwrap_or_default())
    }
}

// ---------- shared helpers ----------

/// Inline button: callback `action`, optional colour (`danger`/`success`/`primary`),
/// or a disabled placeholder that keeps the row layout stable.
#[derive(Clone)]
struct Btn {
    text: String,
    action: String,
    style: Option<&'static str>,
    disabled: bool,
}

impl Btn {
    fn new(text: String, action: String) -> Self {
        Btn {
            text,
            action,
            style: None,
            disabled: false,
        }
    }

    fn danger(self) -> Self {
        Btn {
            style: Some("danger"),
            ..self
        }
    }

    fn success(self) -> Self {
        Btn {
            style: Some("success"),
            ..self
        }
    }

    fn primary(self) -> Self {
        Btn {
            style: Some("primary"),
            ..self
        }
    }

    fn disabled(self) -> Self {
        Btn {
            disabled: true,
            ..self
        }
    }

    fn json(self) -> Value {
        let mut b = json!({"text": self.text});
        if let Some(s) = self.style.or_else(|| default_style(&self.action)) {
            b["style"] = json!(s);
        }
        // The server drops `disabled` when `callback_data` is also set.
        if self.disabled {
            b["disabled"] = json!({});
        } else {
            b["callback_data"] = json!(self.action);
        }
        b
    }
}

/// Colour by role for buttons without an explicit one: money out and
/// destructive actions red, money in and confirmations green, navigation and
/// other actions in the accent colour. Choice lists (accounts, categories,
/// currencies, entries, goals) stay plain.
fn default_style(action: &str) -> Option<&'static str> {
    let a = action
        .split_once(':')
        .filter(|(rev, _)| rev.parse::<u64>().is_ok())
        .map_or(action, |(_, a)| a);
    if ["pick:", "cur:", "tx:", "goal:"]
        .iter()
        .any(|p| a.starts_with(p))
    {
        return None;
    }
    Some(match a {
        "save" | "save_now" | "gop:add" | "ask_owner:on" | "kind:income" => "success",
        "cancel" | "discard" | "txdel" | "txdel_yes" | "undo_yes" | "gop:sub" | "gop:archive"
        | "ask_owner:off" | "kind:expense" => "danger",
        _ if a.starts_with("rem:p:") => "success",
        _ => "primary",
    })
}

fn kb(rows: Vec<Vec<Btn>>) -> Value {
    json!({
        "inline_keyboard": rows.into_iter().map(|r| {
            r.into_iter().map(Btn::json).collect::<Vec<_>>()
        }).collect::<Vec<_>>()
    })
}

struct Ctx {
    tg: Tg,
    db_user: Option<String>, // linked users.id
    lang: String,
    /// Whether the wizard asks this user whose entry it is (per-user setting).
    ask_owner: bool,
    /// Cards with buttons inside the message (per-user setting; off = buttons below).
    rich: bool,
}

fn linked_user(state: &Engine, chat: i64) -> Option<String> {
    state
        .db
        .with_read_conn(|c| {
            c.query_row(
                "SELECT user_id FROM telegram_links WHERE chat_id=?1",
                [chat],
                |r| r.get(0),
            )
            .map_err(|e| e.into())
        })
        .ok()
}

/// Per-user wizard preference: ask whose entry it is (default on).
/// Stored on the host in `settings` as `bot_ask_owner_<user_id>` ("1"/"0").
fn ask_owner(state: &Engine, user_id: Option<&String>) -> bool {
    user_id
        .and_then(|u| {
            state
                .db
                .with_read_conn(|c| repos::setting_get(c, &format!("bot_ask_owner_{u}")))
                .ok()
                .flatten()
        })
        .map(|v| v != "0")
        .unwrap_or(true)
}

/// Per-user look of the bot: buttons inside the message (default) or the classic
/// keyboard below it. Stored on the host in `settings` as `bot_view_<user_id>`
/// ("rich"/"classic").
fn rich_view(state: &Engine, user_id: Option<&String>) -> bool {
    user_id
        .and_then(|u| {
            state
                .db
                .with_read_conn(|c| repos::setting_get(c, &format!("bot_view_{u}")))
                .ok()
                .flatten()
        })
        .is_none_or(|v| v != "classic")
}

/// The bot speaks the app's language (shared by both users).
fn user_lang(state: &Engine, _user_id: Option<&String>) -> String {
    state
        .db
        .with_read_conn(|c| repos::setting_get(c, "language"))
        .ok()
        .flatten()
        .filter(|l| matches!(l.as_str(), "ru" | "be" | "en"))
        .unwrap_or_else(|| "ru".into())
}

/// "12,5" | "12.50" | "1 200" → minor units; None on invalid or overflow.
fn parse_minor(s: &str) -> Option<i64> {
    let t = s.trim().replace([' ', '\u{a0}'], "").replace(',', ".");
    let (i, f) = t.split_once('.').unwrap_or((&t, ""));
    if i.is_empty()
        || !i.chars().all(|c| c.is_ascii_digit())
        || f.len() > 2
        || !f.chars().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    i.parse::<i64>()
        .ok()?
        .checked_mul(100)?
        .checked_add(format!("{:0<2}", f).parse::<i64>().ok()?)
}

// ---------- pairing (unlinked chats) ----------

async fn handle_unlinked(state: &Engine, tg: &Tg, m: &TgMessage) -> Result<(), String> {
    let chat = m.chat.id;
    // Private chats only: chat id equals the sender id.
    if chat <= 0 || m.from.as_ref().map(|u| u.id) != Some(chat) {
        return Ok(());
    }
    let lang = user_lang(state, None);
    let text = m.text.clone().unwrap_or_default();
    let code = text.trim();
    if !(code.len() == 6 && code.chars().all(|c| c.is_ascii_digit())) {
        return tg.send(chat, &text::tr(&lang, "pair_help")).await;
    }
    let uid = state
        .db
        .with_conn(|c| {
            c.query_row(
                "SELECT user_id FROM tg_pair_codes WHERE code=?1 AND expires_at > ?2",
                finance_storage::rusqlite::params![code, now_iso()],
                |r| r.get::<_, String>(0),
            )
            .map_err(|e| e.into())
        })
        .ok();
    let Some(uid) = uid else {
        return tg.send(chat, &text::tr(&lang, "badcode")).await;
    };
    state
        .db
        .write(|c| {
            c.execute(
                "INSERT OR REPLACE INTO telegram_links (user_id, chat_id, linked_at) VALUES (?1,?2,?3)",
                finance_storage::rusqlite::params![uid, chat, now_iso()],
            )?;
            c.execute("DELETE FROM tg_pair_codes WHERE code=?1", [code])?;
            Ok(())
        })
        .map_err(|e| e.to_string())?;
    tg.send(chat, &text::tr(&lang, "linked")).await?;
    wizard::message(state, tg, m).await
}

// ---------- polling ----------

static RUNNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

tokio::task_local! {
    static ZONE: finance_storage::core::Zone;
}

/// Zone of the family being served; device-local outside a bot entry point.
pub(crate) fn zone() -> finance_storage::core::Zone {
    ZONE.try_with(|z| *z)
        .unwrap_or(finance_storage::core::Zone::Local)
}

/// Long poll batch from the Bot API.
pub async fn updates(tg: &Tg, offset: i64) -> Result<Vec<TgUpdate>, String> {
    tg.updates(offset).await
}

/// Plain text message (used by the pairing flow and the sync host).
pub async fn send_text(tg: &Tg, chat: i64, text: &str) -> Result<(), String> {
    tg.send(chat, text).await
}

/// Bot text in one of the UI languages (ru/be/en).
pub fn text(lang: &str, key: &str) -> String {
    text::tr(lang, key)
}

pub async fn set_commands(tg: &Tg, lang: &str) {
    let commands: Vec<Value> = [
        ("menu", "cmd_menu"),
        ("expense", "cmd_expense"),
        ("income", "cmd_income"),
        ("balance", "cmd_balance"),
        ("transfer", "cmd_transfer"),
        ("summary", "cmd_summary"),
        ("history", "cmd_history"),
        ("goals", "cmd_goals"),
        ("rates", "cmd_rates"),
        ("undo", "cmd_undo"),
        ("settings", "cmd_settings"),
        ("help", "cmd_help"),
    ]
    .into_iter()
    .map(|(c, k)| json!({"command": c, "description": text::tr(lang, k)}))
    .collect();
    if let Err(e) = tg
        .call::<Value>("setMyCommands", &json!({"commands": commands}))
        .await
    {
        log(&e);
    }
}

async fn dispatch(
    state: &Engine,
    tg: &Tg,
    u: &TgUpdate,
    local_pairing: bool,
) -> Result<(), String> {
    status_update(|s| s.last_message = Some(now_iso()));
    if let Some(m) = &u.message {
        if linked_user(state, m.chat.id).is_some() {
            wizard::message(state, tg, m).await
        } else if local_pairing {
            handle_unlinked(state, tg, m).await
        } else {
            Ok(())
        }
    } else if let Some(cb) = &u.callback_query {
        let chat = cb.message.as_ref().map(|m| m.chat.id).unwrap_or(0);
        let user = linked_user(state, chat);
        let ctx = Ctx {
            tg: tg.clone(),
            lang: user_lang(state, user.as_ref()),
            ask_owner: ask_owner(state, user.as_ref()),
            rich: rich_view(state, user.as_ref()),
            db_user: user,
        };
        wizard::callback(state, &ctx, cb).await
    } else {
        Ok(())
    }
}

/// Desktop entry point: a linked chat goes to the wizard, an unlinked one to
/// pairing by a code from the app.
pub async fn handle_update(state: &Engine, tg: &Tg, u: &TgUpdate) -> Result<(), String> {
    ZONE.scope(state.db.zone, dispatch(state, tg, u, true))
        .await
}

/// Sync-host entry point: the chat is already mapped to this family.
pub async fn handle_linked(state: &Engine, tg: &Tg, u: &TgUpdate) -> Result<(), String> {
    ZONE.scope(state.db.zone, dispatch(state, tg, u, false))
        .await
}

/// Fresh menu card for a chat (right after linking).
pub async fn open_menu(state: &Engine, tg: &Tg, chat: i64) -> Result<(), String> {
    ZONE.scope(state.db.zone, wizard::open_menu(state, tg, chat))
        .await
}

/// Desktop polling loop; ends when `token()` returns None.
pub async fn run_polling(
    state: std::sync::Arc<Engine>,
    token: impl Fn() -> Option<String> + Send + 'static,
) {
    if RUNNING.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let state = &*state;
    let http = state.http.clone();
    let mut offset = 0i64;
    let mut commands_for = String::new();
    status_update(|s| s.running = true);
    while let Some(token) = token() {
        let tg = Tg {
            http: http.clone(),
            token,
        };
        let lang = user_lang(state, None);
        if commands_for != lang {
            set_commands(&tg, &lang).await;
            commands_for = lang;
        }
        match tg.updates(offset).await {
            Ok(ups) => {
                status_update(|s| s.last_poll = Some(now_iso()));
                for u in ups {
                    offset = offset.max(u.update_id + 1);
                    if let Err(e) = handle_update(state, &tg, &u).await {
                        log(&format!("update {}: {e}", u.update_id));
                    }
                }
            }
            Err(e) => {
                log(&e);
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
    }
    status_update(|s| s.running = false);
    RUNNING.store(false, std::sync::atomic::Ordering::SeqCst);
}

// ---------- commands used by the UI ----------

/// getMe: Ok((username, bot id)) for a valid token.
pub async fn check_token(http: &reqwest::Client, token: &str) -> Result<(String, String), String> {
    let tg = Tg {
        http: http.clone(),
        token: token.trim().into(),
    };
    let me: Option<TgUser> = tg.call("getMe", &json!({})).await?;
    let me = me.ok_or("invalid token")?;
    Ok((me.username.unwrap_or_default(), me.id.to_string()))
}

/// Marks the bot as connected in local settings (tg_bot_username, tg_enabled = 1).
pub fn tg_enable(db: &finance_storage::db::Db, username: &str) -> Result<(), String> {
    db.write(|c| {
        repos::setting_set(c, "tg_bot_username", username)?;
        repos::setting_set(c, "tg_enabled", "1")
    })
    .map_err(|e| e.to_string())
}

pub fn tg_pair_code(db: &finance_storage::db::Db, user_id: &str) -> Result<String, String> {
    let code = finance_storage::secrets::numeric_code(6);
    let exp = (chrono::Utc::now() + chrono::Duration::minutes(10)).to_rfc3339();
    db.write(|c| {
        c.execute(
            "INSERT OR REPLACE INTO tg_pair_codes (code, user_id, expires_at) VALUES (?1,?2,?3)",
            finance_storage::rusqlite::params![code, user_id, exp],
        )?;
        Ok(())
    })
    .map_err(|e| e.to_string())?;
    Ok(code)
}

/// Serialized STATUS (running flag, last poll/message/error times).
pub fn status() -> Value {
    serde_json::to_value(STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone())
        .unwrap_or_default()
}

/// (user id, chat id) pairs of linked chats — the part of `tg_status` the
/// sync host needs to route updates.
pub fn tg_links(db: &finance_storage::db::Db) -> Value {
    db.with_read_conn(|c| {
        let mut st = c.prepare("SELECT user_id, chat_id FROM telegram_links")?;
        let links: Vec<(String, i64)> = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        Ok(json!(links))
    })
    .unwrap_or(json!([]))
}

pub fn tg_status(db: &finance_storage::db::Db) -> Value {
    let status = STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let fresh = |t: &Option<String>| {
        t.as_deref()
            .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
            .map(|t| (chrono::Utc::now() - t.with_timezone(&chrono::Utc)).num_seconds() < 90)
            .unwrap_or(false)
    };
    let health = if !status.running {
        "stopped"
    } else if fresh(&status.last_poll) {
        "ok"
    } else {
        "offline"
    };
    let mut v = db
        .with_read_conn(|c| {
            let username = repos::setting_get(c, "tg_bot_username")?.filter(|u| !u.is_empty());
            let mut st = c.prepare("SELECT user_id, chat_id FROM telegram_links")?;
            let links: Vec<(String, i64)> = st
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<_, _>>()?;
            Ok(json!({
                "enabled": username.is_some(),
                "username": username,
                "linked": links,
            }))
        })
        .unwrap_or(json!({"enabled": false}));
    v["health"] = health.into();
    v["status"] = serde_json::to_value(status).unwrap_or_default();
    v
}

/// Unlinks all chats and clears the connection settings. The token storage is
/// the host's job (`delete_token` in the desktop wrapper).
pub fn tg_disconnect(db: &finance_storage::db::Db) -> Result<(), String> {
    db.write(|c| {
        c.execute("DELETE FROM telegram_links", [])?;
        repos::setting_set(c, "tg_bot_username", "")?;
        repos::setting_set(c, "tg_enabled", "0")
    })
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bot_time_follows_scoped_zone() {
        use finance_storage::core::Zone;
        let east = Zone::parse("Pacific/Kiritimati").unwrap();
        let west = Zone::parse("Pacific/Pago_Pago").unwrap();
        let e = crate::block_on(ZONE.scope(east, async { report::today() }));
        let w = crate::block_on(ZONE.scope(west, async { report::today() }));
        assert!(e > w);
        assert_eq!(zone(), Zone::Local);
    }

    #[test]
    fn default_styles_by_role() {
        assert_eq!(default_style("7:save"), Some("success"));
        assert_eq!(default_style("7:kind:expense"), Some("danger"));
        assert_eq!(default_style("7:sum:week"), Some("primary"));
        assert_eq!(default_style("7:page:2"), Some("primary"));
        for list in ["7:pick:abc", "7:cur:USD", "7:tx:abc", "7:goal:abc"] {
            assert_eq!(default_style(list), None, "{list}");
        }
        assert_eq!(default_style("rem:p:id:2026-01-01"), Some("success"));
        assert_eq!(default_style("rem:l:id:2026-01-01"), Some("primary"));
        let plain = kb(vec![vec![Btn::new("x".into(), "7:pick:a".into())]]);
        assert!(plain["inline_keyboard"][0][0].get("style").is_none());
    }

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
        assert!(row[1].get("callback_data").is_none());
        let plain = kb(vec![vec![Btn::new("c".into(), "7:pick:3".into())]]);
        let b = &plain["inline_keyboard"][0][0];
        assert!(b.get("style").is_none() && b.get("disabled").is_none());
        assert_eq!(b["callback_data"], "7:pick:3");
    }
}
