//! Cloud server client: one-shot family data upload that turns this device
//! from a sync host into a client of the remote server, plus the small
//! shared helpers (url rules, settings whitelist).

use finance_storage::migrations::SCHEMA_VERSION;
use finance_storage::{db::Mode, repos, Entity};
use serde_json::{json, Value};

use crate::state::AppState;

pub const CLOUD_DEFAULT_URL: &str = "";

/// Trims, drops a trailing '/', requires https:// (http only for
/// 127.0.0.1 / localhost). Err("bad_url") | Err("insecure_url").
pub fn normalize_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("bad_url".into());
    }
    for (scheme, secure) in [("https://", true), ("http://", false)] {
        if let Some(rest) = trimmed.strip_prefix(scheme) {
            if rest.is_empty() || rest.contains('/') {
                return Err("bad_url".into());
            }
            if !secure && !is_loopback(rest) {
                return Err("insecure_url".into());
            }
            return Ok(trimmed.to_string());
        }
    }
    Err("bad_url".into())
}

fn is_loopback(host_port: &str) -> bool {
    let host = host_port.split(':').next().unwrap_or("");
    host == "127.0.0.1" || host.eq_ignore_ascii_case("localhost")
}

/// Local settings that travel with the family: language, display_currency,
/// bot_* except bot_*_sent.
pub(crate) fn exportable_settings(all: &Value) -> serde_json::Map<String, Value> {
    let mut out = serde_json::Map::new();
    let Some(obj) = all.as_object() else {
        return out;
    };
    for (k, v) in obj {
        let allowed = k == "language"
            || k == "display_currency"
            || (k.starts_with("bot_") && !k.ends_with("_sent"));
        if allowed {
            out.insert(k.clone(), v.clone());
        }
    }
    out
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadProgress {
    pub entity: String,
    pub sent: usize,
    pub total: usize,
}

/// Uploads the whole local db and turns this device into a client of the
/// server. The one-time import code is `token`.
pub async fn upload(
    state: &AppState,
    base_url: &str,
    token: &str,
    device_name: &str,
    carry_tg_links: bool,
    progress: impl Fn(UploadProgress) + Send + Sync,
) -> Result<(), String> {
    upload_with(
        state,
        base_url,
        token,
        device_name,
        carry_tg_links,
        progress,
        |t| crate::keystore::write(crate::keystore::DEVICE_TOKEN, t.as_bytes()),
    )
    .await
}

/// POST helper: network failure → "host_unreachable"; non-2xx → the error
/// code from the response body. Tokens/URLs never reach the error strings.
async fn post_json(
    http: &reqwest::Client,
    url: &str,
    token: &str,
    body: &Value,
) -> Result<Value, String> {
    let resp = http
        .post(url)
        .bearer_auth(token)
        .json(body)
        .timeout(std::time::Duration::from_secs(60))
        .send()
        .await
        .map_err(|e| {
            crate::applog::append(
                "sync.log",
                &format!("cloud upload POST: {}", e.without_url()),
            );
            "host_unreachable".to_string()
        })?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if !status.is_success() {
        let code = body["error"].as_str().unwrap_or("server_error");
        return Err(code.to_string());
    }
    Ok(body)
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn upload_with(
    state: &AppState,
    base_url: &str,
    token: &str,
    device_name: &str,
    carry_tg_links: bool,
    progress: impl Fn(UploadProgress) + Send + Sync,
    save_token: impl Fn(&str) -> Result<(), String>,
) -> Result<(), String> {
    // 1. Only a fully-pushed host can move.
    let db = state.db.share();
    crate::blocking::run(move || {
        db.with_read_conn(|c| {
            if !db.is_host() {
                return Err(finance_storage::Error::Invalid("not_host".into()));
            }
            let pending: i64 = c.query_row("SELECT COUNT(*) FROM outbox", [], |r| r.get(0))?;
            if pending > 0 {
                return Err(finance_storage::Error::Invalid("pending_ops".into()));
            }
            Ok(())
        })
        .map_err(|e| {
            let msg = e.to_string();
            if msg.contains("not_host") {
                "not_host".to_string()
            } else if msg.contains("pending_ops") {
                "pending_ops".to_string()
            } else {
                msg
            }
        })
    })
    .await?;

    // 2. URL + server probe.
    let url = normalize_url(base_url)?;
    let http = state.engine.http.clone();
    let hello = http
        .get(format!("{url}/api/v1/hello"))
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| {
            crate::applog::append("sync.log", &format!("cloud hello: {}", e.without_url()));
            "host_unreachable".to_string()
        })?;
    let hello: Value = hello.json().await.unwrap_or(Value::Null);
    if hello["cloud"] != true {
        return Err("not_cloud_server".into());
    }

    // 3. Local safety net before anything destructive.
    let db = state.db.share();
    crate::blocking::run(move || {
        let dir = db.data_dir();
        finance_storage::backup::create(&db, &dir).map_err(|e| e.to_string())?;
        Ok(())
    })
    .await?;

    // 4. begin — wipes/creates the family db server-side.
    let timezone = iana_time_zone::get_timezone().unwrap_or_else(|_| "Europe/Minsk".into());
    let begin = post_json(
        &http,
        &format!("{url}/api/v1/cloud/import/begin"),
        token,
        &json!({
            "schemaVersion": SCHEMA_VERSION,
            "timezone": timezone,
            "familyName": "",
            "replace": false,
        }),
    )
    .await?;
    let import_id = begin["importId"].as_str().unwrap_or_default().to_string();

    // 5. Every replicated entity, in Entity::all() order, batches of 500.
    let mut counts = serde_json::Map::new();
    for entity in Entity::all().iter().copied() {
        let table = entity.table();
        let db = state.db.share();
        let rows = crate::blocking::run(move || {
            db.with_read_conn(|c| repos::list_rows(c, entity, true))
                .map_err(|e| e.to_string())
        })
        .await?;
        if rows.is_empty() {
            continue;
        }
        let total = rows.len();
        let mut sent = 0usize;
        for batch in rows.chunks(500) {
            post_json(
                &http,
                &format!("{url}/api/v1/cloud/import/rows"),
                token,
                &json!({"importId": import_id, "entity": table, "rows": batch}),
            )
            .await?;
            sent += batch.len();
            progress(UploadProgress {
                entity: table.to_string(),
                sent,
                total,
            });
        }
        counts.insert(table.to_string(), json!(total));
    }

    // 6. Receipt files: each referenced sha present on disk. A failed file
    // is logged and skipped — regular attachment sync will retry it.
    let db = state.db.share();
    let shas = crate::blocking::run(move || {
        db.with_read_conn(|c| {
            let mut st =
                c.prepare("SELECT DISTINCT sha256 FROM attachments WHERE deleted_at IS NULL")?;
            let rows = st
                .query_map([], |r| r.get::<_, String>(0))?
                .collect::<finance_storage::rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
        .map_err(|e| e.to_string())
    })
    .await?;
    for sha in shas {
        let path = state.db.attachments_dir.join(&sha);
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let resp = http
            .put(format!(
                "{url}/api/v1/cloud/import/attachments/{sha}?importId={import_id}"
            ))
            .bearer_auth(token)
            .body(bytes)
            .timeout(std::time::Duration::from_secs(60))
            .send()
            .await;
        match resp {
            Ok(r) if r.status().is_success() => {}
            Ok(r) => crate::applog::append(
                "sync.log",
                &format!("cloud attachment {}: status {}", &sha[..8], r.status()),
            ),
            Err(e) => crate::applog::append(
                "sync.log",
                &format!("cloud attachment {}: {}", &sha[..8], e.without_url()),
            ),
        }
    }

    // 7. finish — counts as actually sent, settings whitelist, tg links.
    let db = state.db.share();
    let (user_id, settings, tg_links) = crate::blocking::run(move || {
        db.with_read_conn(|c| {
            let user_id = repos::setting_get(c, "current_user_id")?.unwrap_or_default();
            let all = repos::settings_all(c)?;
            let links = if carry_tg_links {
                let mut st = c.prepare("SELECT user_id, chat_id FROM telegram_links")?;
                let rows = st
                    .query_map([], |r| {
                        Ok(json!({
                            "userId": r.get::<_, String>(0)?,
                            "chatId": r.get::<_, i64>(1)?,
                        }))
                    })?
                    .collect::<finance_storage::rusqlite::Result<Vec<_>>>()?;
                rows
            } else {
                Vec::new()
            };
            Ok((user_id, exportable_settings(&all), links))
        })
        .map_err(|e| e.to_string())
    })
    .await?;
    let finish = post_json(
        &http,
        &format!("{url}/api/v1/cloud/import/finish"),
        token,
        &json!({
            "importId": import_id,
            "counts": counts,
            "userId": user_id,
            "device": {"name": device_name, "platform": std::env::consts::OS},
            "settings": settings,
            "telegramLinks": tg_links,
        }),
    )
    .await?;

    // 8. Switch over: token into the keyring, sync state into settings,
    // host artifacts out, then client mode.
    let device_token = finish["deviceToken"]
        .as_str()
        .ok_or("server_error")?
        .to_string();
    save_token(&device_token)?;
    let epoch = finish["syncEpoch"].as_str().unwrap_or_default().to_string();
    let family_id = finish["familyId"].as_str().unwrap_or_default().to_string();
    let max_seq = finish["maxSeq"].as_i64().unwrap_or(0).to_string();
    let db = state.db.share();
    let host_url = url.clone();
    crate::blocking::run(move || {
        db.write(|c| {
            for (k, v) in [
                ("host_url", host_url.as_str()),
                ("sync_kind", "cloud"),
                ("sync_epoch", epoch.as_str()),
                ("last_seq", max_seq.as_str()),
                ("cloud_family_id", family_id.as_str()),
                ("cloud_ui", "1"),
            ] {
                repos::setting_set(c, k, v)?;
            }
            c.execute("DELETE FROM devices", [])?;
            c.execute("DELETE FROM device_pair_codes", [])?;
            c.execute("DELETE FROM sync_log", [])?;
            Ok(())
        })
        .map_err(|e| e.to_string())?;
        db.set_mode(Mode::Client).map_err(|e| e.to_string())?;
        Ok(())
    })
    .await?;
    Ok(())
}

// ---------- connecting a device to an existing cloud family ----------

/// What the server hands out in `POST /cloud/devices/claim`.
struct Grant {
    device_token: String,
    family_id: String,
    user_id: String,
    sync_epoch: String,
    family_user_ids: Vec<String>,
}

impl Grant {
    fn parse(body: &Value) -> Result<Grant, String> {
        let s = |k: &str| body[k].as_str().unwrap_or("").to_string();
        let token = s("deviceToken");
        if token.is_empty() {
            return Err("bad_response".into());
        }
        Ok(Grant {
            device_token: token,
            family_id: s("familyId"),
            user_id: s("userId"),
            sync_epoch: s("syncEpoch"),
            family_user_ids: body["familyUserIds"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
        })
    }
}

/// A connect interrupted by `foreign_data` waits here for the user's choice.
fn pending_connect() -> &'static std::sync::Mutex<Option<(String, Grant)>> {
    static PENDING: std::sync::OnceLock<std::sync::Mutex<Option<(String, Grant)>>> =
        std::sync::OnceLock::new();
    PENDING.get_or_init(|| std::sync::Mutex::new(None))
}

/// Shared tail of every connect path: token to the keyring, cloud settings
/// in one transaction, host pairing artifacts wiped, client mode persisted.
async fn finish_connect(
    state: &AppState,
    url: &str,
    grant: &Grant,
    reconcile: bool,
) -> Result<(), String> {
    crate::keystore::write(crate::keystore::DEVICE_TOKEN, grant.device_token.as_bytes())?;
    let db = state.db.share();
    let host_url = url.to_string();
    let epoch = grant.sync_epoch.clone();
    let family_id = grant.family_id.clone();
    let user_id = grant.user_id.clone();
    crate::blocking::run(move || {
        db.write(|c| {
            for (k, v) in [
                ("host_url", host_url.as_str()),
                ("sync_kind", "cloud"),
                ("sync_epoch", epoch.as_str()),
                ("last_seq", "0"),
                ("current_user_id", user_id.as_str()),
                ("cloud_family_id", family_id.as_str()),
                ("cloud_ui", "1"),
            ] {
                repos::setting_set(c, k, v)?;
            }
            if reconcile {
                repos::setting_set(c, "sync_reconcile", "1")?;
            }
            c.execute("DELETE FROM devices", [])?;
            c.execute("DELETE FROM device_pair_codes", [])?;
            c.execute("DELETE FROM sync_log", [])?;
            Ok(())
        })
        .map_err(|e| e.to_string())?;
        db.set_mode(Mode::Client).map_err(|e| e.to_string())?;
        Ok(())
    })
    .await?;
    Ok(())
}

/// How `connect` treats a local db that belongs to another family.
pub enum JoinMode {
    Auto,
    /// First-attempt replace: skip the foreign_data pause. No command wires
    /// this today — the UI flow continues an Auto attempt through
    /// `connect_replace` instead (the one-time code is consumed at claim,
    /// so a re-claim with this mode could never succeed after the fact).
    #[allow(dead_code)]
    ReplaceLocal,
}

/// Registers this device with the server and switches it to client mode.
/// Err("foreign_data") when the local db belongs to another family and the
/// mode is Auto — the grant then waits in `pending_connect` for
/// `connect_replace`.
pub async fn connect(
    state: &AppState,
    base_url: &str,
    one_time: &str,
    device_name: &str,
    mode: JoinMode,
) -> Result<(), String> {
    let url = normalize_url(base_url)?;
    let http = state.engine.http.clone();
    let body = post_json(
        &http,
        &format!("{url}/api/v1/cloud/devices/claim"),
        one_time,
        &json!({
            "name": device_name,
            "platform": std::env::consts::OS,
            "schemaVersion": SCHEMA_VERSION,
        }),
    )
    .await?;
    let grant = Grant::parse(&body)?;

    let db = state.db.share();
    let local_users: Vec<String> = crate::blocking::run(move || {
        db.with_read_conn(|c| {
            let mut st = c.prepare("SELECT id FROM users")?;
            let ids = st
                .query_map([], |r| r.get::<_, String>(0))?
                .collect::<finance_storage::rusqlite::Result<Vec<_>>>()?;
            Ok(ids)
        })
        .map_err(|e| e.to_string())
    })
    .await?;

    if local_users.is_empty() {
        return finish_connect(state, &url, &grant, false).await;
    }
    if local_users
        .iter()
        .any(|u| grant.family_user_ids.contains(u))
    {
        // Same family: load the server journal and reconcile local rows.
        return finish_connect(state, &url, &grant, true).await;
    }
    if let JoinMode::Auto = mode {
        *pending_connect().lock().unwrap_or_else(|e| e.into_inner()) = Some((url, grant));
        return Err("foreign_data".into());
    }
    replace_and_connect(state, &url, &grant).await
}

/// Continues a connect that stopped with "foreign_data": backs up, wipes the
/// replicated tables, connects into the server family.
pub async fn connect_replace(state: &AppState) -> Result<(), String> {
    let taken = pending_connect()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    let Some((url, grant)) = taken else {
        return Err("nothing_pending".into());
    };
    replace_and_connect(state, &url, &grant).await
}

/// Backup + reset_replicated + a fresh (non-reconcile) connect.
async fn replace_and_connect(state: &AppState, url: &str, grant: &Grant) -> Result<(), String> {
    let db = state.db.share();
    crate::blocking::run(move || {
        let dir = db.data_dir();
        finance_storage::backup::create(&db, &dir).map_err(|e| e.to_string())?;
        db.write(|c| finance_storage::db::reset_replicated(c))
            .map_err(|e| e.to_string())?;
        Ok(())
    })
    .await?;
    finish_connect(state, url, grant, false).await
}

/// Onboarding: connect with an empty db, drain the journal, mark onboarding
/// done. The app must relaunch afterwards — `db.mode` is read once at open.
pub async fn join(
    state: &AppState,
    base_url: &str,
    one_time: &str,
    device_name: &str,
) -> Result<(), String> {
    let db = state.db.share();
    crate::blocking::run(move || {
        db.with_read_conn(|c| {
            let users: i64 = c.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?;
            if users > 0 {
                return Err(finance_storage::Error::Invalid("not_empty".into()));
            }
            Ok(())
        })
        .map_err(|e| {
            if e.to_string().contains("not_empty") {
                "not_empty".to_string()
            } else {
                e.to_string()
            }
        })
    })
    .await?;
    connect(state, base_url, one_time, device_name, JoinMode::Auto).await?;
    for _ in 0..50 {
        match crate::sync::sync_once(state).await {
            Ok(rep) if rep.has_more || rep.pulled > 0 || rep.pushed > 0 => continue,
            Ok(_) => break,
            Err(e) => return Err(format!("sync failed: {e}")),
        }
    }
    let db = state.db.share();
    crate::blocking::run(move || {
        db.write(|c| repos::setting_set(c, "onboarding_done", "1"))
            .map_err(|e| e.to_string())
    })
    .await
}

// ---------- live cloud session helpers ----------

/// True when this device syncs with the cloud server.
pub fn is_cloud(db: &finance_storage::db::Db) -> bool {
    if !db.is_client() {
        return false;
    }
    db.with_read_conn(|c| repos::setting_get(c, "sync_kind"))
        .ok()
        .flatten()
        .as_deref()
        == Some("cloud")
}

/// Authorised JSON call to the server with this device's token.
/// Err = short error code; tokens/URLs never reach the error strings.
pub(crate) async fn call(
    state: &AppState,
    method: reqwest::Method,
    path: &str,
    body: Option<Value>,
) -> Result<Value, String> {
    let (host, token) = crate::sync::client_cfg(state).map_err(|e| e.to_string())?;
    let http = state.engine.http.clone();
    let mut req = http
        .request(method, format!("{host}{path}"))
        .bearer_auth(token)
        .timeout(std::time::Duration::from_secs(20));
    if let Some(b) = body {
        req = req.json(&b);
    }
    let resp = req.send().await.map_err(|e| {
        crate::applog::append("sync.log", &format!("cloud call: {}", e.without_url()));
        "host_unreachable".to_string()
    })?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if !status.is_success() {
        let code = body["error"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| format!("http_{}", status.as_u16()));
        return Err(code);
    }
    Ok(body)
}

/// Follows the server's canonicalUrl (IP → domain); best effort, never
/// fails the caller.
pub async fn refresh_canonical_url(state: &AppState) {
    if !is_cloud(&state.db) {
        return;
    }
    let Ok((host, _)) = crate::sync::client_cfg(state) else {
        return;
    };
    let http = state.engine.http.clone();
    let hello = http
        .get(format!("{host}/api/v1/hello"))
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await;
    let canonical = match hello {
        Ok(resp) => resp
            .json::<Value>()
            .await
            .ok()
            .and_then(|v| v["canonicalUrl"].as_str().map(str::to_string)),
        Err(_) => None,
    };
    let Some(canonical) = canonical else { return };
    let Ok(canonical) = normalize_url(&canonical) else {
        return;
    };
    if canonical == host {
        return;
    }
    let db = state.db.share();
    let _ = crate::blocking::run(move || {
        db.write(|c| repos::setting_set(c, "host_url", &canonical))
            .map_err(|e| e.to_string())?;
        crate::applog::append("sync.log", "cloud: canonical url updated");
        Ok(())
    })
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_storage::{db::Db, repos, Actor, Entity, Source};
    use std::sync::{Arc, Mutex};

    fn test_state() -> AppState {
        let db = Db::open_memory(Some(&[7u8; 32])).unwrap();
        let engine = Arc::new(finance_engine::Engine {
            db: db.share(),
            http: reqwest::Client::new(),
        });
        AppState {
            db,
            engine,
            db_existed: false,
            new_recovery_key: None,
        }
    }

    fn actor(db: &Db) -> Actor {
        Actor {
            user_id: None,
            device_id: Some(db.device_id.clone()),
            source: Source::Desktop,
        }
    }

    #[test]
    fn url_rules() {
        assert_eq!(
            normalize_url(" https://203.0.113.10/ ").unwrap(),
            "https://203.0.113.10"
        );
        assert_eq!(
            normalize_url("http://127.0.0.1:8787").unwrap(),
            "http://127.0.0.1:8787"
        );
        assert_eq!(
            normalize_url("http://localhost:8787/").unwrap(),
            "http://localhost:8787"
        );
        assert_eq!(
            normalize_url("http://203.0.113.10"),
            Err("insecure_url".into())
        );
        assert_eq!(normalize_url("ftp://x"), Err("bad_url".into()));
        assert_eq!(normalize_url(""), Err("bad_url".into()));
    }

    #[test]
    fn exportable_settings_whitelist() {
        let all = serde_json::json!({"language":"be","display_currency":"USD","bot_daily_time":"21:00",
            "bot_daily_sent":"2026-12-01","pin_hash":"x","host_url":"y","theme":"emerald"});
        let m = exportable_settings(&all);
        let mut keys: Vec<_> = m.keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, ["bot_daily_time", "display_currency", "language"]);
    }

    /// Axum stub recording the import call sequence and per-entity row counts.
    struct Stub {
        calls: Mutex<Vec<String>>,
        rows: Mutex<Vec<(String, usize)>>,
        finish_counts: Mutex<Option<Value>>,
        finish_settings: Mutex<Option<Value>>,
    }

    async fn stub_server(stub: Arc<Stub>) -> String {
        use axum::extract::{Path, Query, State};
        use axum::response::Json as AxumJson;
        use axum::routing::{post, put};
        use axum::Router;

        async fn hello() -> AxumJson<Value> {
            AxumJson(json!({"cloud": true, "schemaVersion": SCHEMA_VERSION}))
        }
        async fn begin() -> AxumJson<Value> {
            AxumJson(json!({"importId": "f1"}))
        }
        async fn rows(
            State(st): State<Arc<Stub>>,
            AxumJson(body): AxumJson<Value>,
        ) -> AxumJson<Value> {
            let entity = body["entity"].as_str().unwrap().to_string();
            let n = body["rows"].as_array().unwrap().len();
            st.calls.lock().unwrap().push(format!("rows:{entity}"));
            st.rows.lock().unwrap().push((entity, n));
            AxumJson(json!({"accepted": n}))
        }
        async fn attachment(
            State(st): State<Arc<Stub>>,
            Path(sha): Path<String>,
            Query(_q): Query<std::collections::HashMap<String, String>>,
        ) -> AxumJson<Value> {
            st.calls.lock().unwrap().push(format!("attachment:{sha}"));
            AxumJson(json!({"ok": true}))
        }
        async fn finish(
            State(st): State<Arc<Stub>>,
            AxumJson(body): AxumJson<Value>,
        ) -> AxumJson<Value> {
            *st.finish_counts.lock().unwrap() = Some(body["counts"].clone());
            *st.finish_settings.lock().unwrap() = Some(body["settings"].clone());
            st.calls.lock().unwrap().push("finish".into());
            AxumJson(json!({
                "deviceToken": "tok-stub",
                "deviceId": "d1",
                "familyId": "f1",
                "syncEpoch": "e1",
                "maxSeq": 42,
            }))
        }

        let app = Router::new()
            .route("/api/v1/hello", axum::routing::get(hello))
            .route("/api/v1/cloud/import/begin", post(begin))
            .route("/api/v1/cloud/import/rows", post(rows))
            .route("/api/v1/cloud/import/attachments/{sha}", put(attachment))
            .route("/api/v1/cloud/import/finish", post(finish))
            .with_state(stub);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.ok();
        });
        format!("http://{addr}")
    }

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap()
    }

    #[test]
    fn upload_sends_everything_then_switches_to_client() {
        let state = test_state();
        // Host db: user, account, category, 2 transactions (one deleted),
        // whitelisted + non-whitelisted settings.
        state
            .db
            .write(|c| {
                let a = actor(&state.db);
                let u = repos::user_upsert(c, &state.db, &a, json!({"name":"Иван"}))?;
                repos::setting_set(c, "current_user_id", u["id"].as_str().unwrap())?;
                repos::setting_set(c, "bot_daily_time", "21:00")?;
                repos::setting_set(c, "pin_hash", "secret")?;
                let acc = repos::account_upsert(
                    c,
                    &state.db,
                    &a,
                    json!({"name":"Карта","kind":"card","currency":"BYN"}),
                )?;
                let cat = repos::category_upsert(c, &state.db, &a, json!({"name":"Еда","kind":"expense"}))?;
                let t1 = repos::transaction_upsert(
                    c,
                    &state.db,
                    &a,
                    json!({"kind":"expense","occurredAt":"2026-11-02T10:00:00","accountId":acc["id"],"amountMinor":100,"categoryId":cat["id"]}),
                )?;
                repos::transaction_upsert(
                    c,
                    &state.db,
                    &a,
                    json!({"kind":"expense","occurredAt":"2026-11-02T11:00:00","accountId":acc["id"],"amountMinor":200,"categoryId":cat["id"]}),
                )?;
                repos::apply(
                    &state.db,
                    c,
                    &a,
                    Entity::Transactions,
                    finance_storage::models::Op::Delete,
                    t1["id"].as_str().unwrap(),
                    None,
                )?;
                Ok(())
            })
            .unwrap();

        runtime().block_on(async {
            let stub = Arc::new(Stub {
                calls: Mutex::new(Vec::new()),
                rows: Mutex::new(Vec::new()),
                finish_counts: Mutex::new(None),
                finish_settings: Mutex::new(None),
            });
            let url = stub_server(stub.clone()).await;
            let saved = Mutex::new(String::new());
            let r = upload_with(
                &state,
                &url,
                "one-time-code",
                "Тестовый ПК",
                false,
                |_p| {},
                |t| {
                    *saved.lock().unwrap() = t.to_string();
                    Ok(())
                },
            )
            .await;
            assert!(r.is_ok(), "upload: {r:?}");
            assert_eq!(*saved.lock().unwrap(), "tok-stub", "device token saved");

            // Entities arrived in Entity::all() order.
            let order: Vec<&str> = Entity::all().iter().map(|e| e.table()).collect();
            let rows = stub.rows.lock().unwrap();
            let mut last = 0usize;
            for (entity, _) in rows.iter() {
                let pos = order.iter().position(|t| t == entity).unwrap();
                assert!(pos >= last, "entities in order: {rows:?}");
                last = pos;
            }
            // The deleted transaction travelled too: 2 transaction rows.
            let tx_rows: usize = rows
                .iter()
                .filter(|(e, _)| e == "transactions")
                .map(|(_, n)| n)
                .sum();
            assert_eq!(tx_rows, 2, "deleted row included");
            let users: usize = rows
                .iter()
                .filter(|(e, _)| e == "users")
                .map(|(_, n)| n)
                .sum();
            assert_eq!(users, 1);
            drop(rows);

            // counts in finish equal what was sent.
            let counts = stub.finish_counts.lock().unwrap().clone().unwrap();
            assert_eq!(counts["users"], 1);
            assert_eq!(counts["transactions"], 2);
            assert_eq!(counts["accounts"], 1);
            assert_eq!(counts["categories"], 1);
            assert!(counts["audit_log"].as_i64().unwrap() > 0, "audit travels");

            // Settings whitelist applied.
            let settings = stub.finish_settings.lock().unwrap().clone().unwrap();
            assert_eq!(settings["bot_daily_time"], "21:00");
            assert!(settings.get("pin_hash").is_none(), "pin_hash stays home");

            // Local switch-over.
            state
                .db
                .with_read_conn(|c| {
                    let get = |k: &str| repos::setting_get(c, k).unwrap();
                    assert_eq!(get("host_url").as_deref(), Some(url.as_str()));
                    assert_eq!(get("sync_kind").as_deref(), Some("cloud"));
                    assert_eq!(get("sync_epoch").as_deref(), Some("e1"));
                    assert_eq!(get("last_seq").as_deref(), Some("42"));
                    assert_eq!(get("cloud_ui").as_deref(), Some("1"));
                    assert_eq!(get("cloud_family_id").as_deref(), Some("f1"));
                    let devices: i64 =
                        c.query_row("SELECT COUNT(*) FROM devices", [], |r| r.get(0))?;
                    assert_eq!(devices, 0, "host device rows gone");
                    let log: i64 =
                        c.query_row("SELECT COUNT(*) FROM sync_log", [], |r| r.get(0))?;
                    assert_eq!(log, 0, "host journal gone");
                    Ok::<_, finance_storage::Error>(())
                })
                .unwrap();
            state
                .db
                .with_read_conn(|c| {
                    let mode: String =
                        c.query_row("SELECT value FROM meta WHERE key='mode'", [], |r| r.get(0))?;
                    assert_eq!(mode, "client", "persisted mode after upload");
                    Ok::<_, finance_storage::Error>(())
                })
                .unwrap();
        });
    }

    #[test]
    fn upload_refuses_on_client_device() {
        let mut state = test_state();
        state.db.mode = Mode::Client;
        runtime().block_on(async {
            let r = upload_with(
                &state,
                "http://127.0.0.1:1",
                "code",
                "dev",
                false,
                |_| {},
                |_| Ok(()),
            )
            .await;
            assert_eq!(r, Err("not_host".into()));
        });
    }
}
