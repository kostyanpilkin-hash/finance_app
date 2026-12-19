use finance_storage::{models, repos, seed_categories, Entity};
use serde::Deserialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::blocking::run;
use crate::state::AppState;

#[tauri::command]
pub fn app_info(app: AppHandle) -> serde_json::Value {
    json!({
        "version": app.package_info().version.to_string(),
        "apiVersion": finance_api::API_VERSION,
        "platform": std::env::consts::OS,
        "profile": crate::profile::profile(),
    })
}

#[tauri::command]
pub fn set_tray_labels(
    app: AppHandle,
    open: String,
    quit: String,
    tooltip: String,
) -> Result<(), String> {
    let tray = app
        .tray_by_id(crate::tray::TRAY_ID)
        .ok_or("tray not found")?;
    let menu = crate::tray::build_menu(&app, &open, &quit).map_err(|e| e.to_string())?;
    tray.set_menu(Some(menu)).map_err(|e| e.to_string())?;
    tray.set_tooltip(Some(tooltip)).map_err(|e| e.to_string())
}

fn display_currency_on(
    c: &finance_storage::rusqlite::Connection,
) -> Result<String, finance_storage::Error> {
    Ok(repos::setting_get(c, "display_currency")?
        .filter(|s| s.len() == 3)
        .unwrap_or_else(|| "BYN".into()))
}

// ---------- onboarding / bootstrap ----------

#[tauri::command]
pub async fn onboarding_status(state: State<'_, AppState>) -> Result<Value, String> {
    let db_existed = state.db_existed;
    let mode = state.db.mode().as_str();
    state
        .read(move |c| {
            let done = repos::setting_get(c, "onboarding_done")? == Some("1".into());
            let users = repos::list_rows(c, Entity::Users, false)?.len();
            Ok(json!({
                "done": done,
                "users": users,
                "dbExisted": db_existed,
                "mode": mode,
            }))
        })
        .await
}

/// Shows the freshly generated recovery key once (fresh installs only).
#[tauri::command]
pub fn recovery_key(state: State<AppState>) -> Option<String> {
    state.new_recovery_key.clone()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingInput {
    pub user_names: Vec<String>,
    pub current_user: usize,
    pub starter_accounts: Vec<String>, // kinds: cash|savings
}

#[tauri::command]
pub async fn complete_onboarding(
    state: State<'_, AppState>,
    input: OnboardingInput,
) -> Result<(), String> {
    state
        .write(move |c, db, a| {
            seed_categories(c, db, a)?;
            let mut ids = Vec::new();
            for (i, name) in input.user_names.iter().enumerate() {
                let u = repos::user_upsert(c, db, a, json!({"name": name, "sort": i as i64}))?;
                ids.push(u["id"].as_str().unwrap().to_string());
            }
            let owner = ids
                .get(input.current_user)
                .cloned()
                .or_else(|| ids.first().cloned());
            for kind in &input.starter_accounts {
                let name = if kind == "cash" {
                    "Наличные"
                } else {
                    "Сбережения"
                };
                repos::account_upsert(
                    c,
                    db,
                    a,
                    json!({
                        "name": name, "kind": kind, "currency": "BYN", "ownerUserId": owner
                    }),
                )?;
            }
            repos::setting_set(c, "onboarding_done", "1")?;
            repos::setting_set(c, "current_user_id", owner.as_deref().unwrap_or(""))?;
            c.execute(
                "INSERT OR REPLACE INTO meta (key, value) VALUES ('mode', 'host')",
                [],
            )?;
            Ok(())
        })
        .await
}

#[tauri::command]
pub async fn set_current_user(state: State<'_, AppState>, user_id: String) -> Result<(), String> {
    state
        .write(move |c, _db, _a| repos::setting_set(c, "current_user_id", &user_id))
        .await
}

// ---------- settings ----------

/// Settings only the backend may write (sync state, onboarding, PIN, bot link).
const PROTECTED_SETTINGS: &[&str] = &[
    "pin_hash",
    "pin_salt",
    "current_user_id",
    "onboarding_done",
    "last_seq",
    "host_url",
    "device_token",
    "auto_backup_month",
    "tg_bot_username",
    "tg_enabled",
    "sync_kind",
    "sync_epoch",
    "sync_reconcile",
    "cloud_family_id",
    "cloud_email",
];

pub(crate) fn setting_writable(key: &str) -> bool {
    !key.is_empty() && key.len() <= 64 && !PROTECTED_SETTINGS.contains(&key)
}

#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> Result<Value, String> {
    state.read(repos::settings_all).await
}

#[tauri::command]
pub async fn set_setting(
    state: State<'_, AppState>,
    key: String,
    value: String,
) -> Result<(), String> {
    if !setting_writable(&key) {
        return Err("setting is read-only".into());
    }
    state
        .write(move |c, _db, _a| repos::setting_set(c, &key, &value))
        .await
}

// ---------- generic entity CRUD ----------

#[tauri::command]
pub async fn entity_list(
    state: State<'_, AppState>,
    entity: String,
    include_deleted: Option<bool>,
) -> Result<Vec<Value>, String> {
    let e = Entity::parse(&entity).ok_or("unknown entity")?;
    state
        .read(move |c| repos::list_rows(c, e, include_deleted.unwrap_or(false)))
        .await
}

#[tauri::command]
pub async fn entity_delete(
    state: State<'_, AppState>,
    entity: String,
    id: String,
) -> Result<(), String> {
    let e = Entity::parse(&entity).ok_or("unknown entity")?;
    state
        .write(move |c, db, a| {
            repos::apply(db, c, a, e, models::Op::Delete, &id, None)?;
            Ok(())
        })
        .await
}

#[tauri::command]
pub async fn entity_restore(
    state: State<'_, AppState>,
    entity: String,
    id: String,
) -> Result<(), String> {
    state
        .write(move |c, db, a| repos::restore(c, db, a, &entity, &id))
        .await
}

#[tauri::command]
pub async fn user_upsert(state: State<'_, AppState>, input: Value) -> Result<Value, String> {
    state
        .write(move |c, db, a| repos::user_upsert(c, db, a, input))
        .await
}

#[tauri::command]
pub async fn account_upsert(state: State<'_, AppState>, input: Value) -> Result<Value, String> {
    state
        .write(move |c, db, a| repos::account_upsert(c, db, a, input))
        .await
}

#[tauri::command]
pub async fn category_upsert(state: State<'_, AppState>, input: Value) -> Result<Value, String> {
    state
        .write(move |c, db, a| repos::category_upsert(c, db, a, input))
        .await
}

#[tauri::command]
pub async fn category_delete(
    state: State<'_, AppState>,
    id: String,
    move_to: Option<String>,
) -> Result<(), String> {
    state
        .write(move |c, db, a| repos::category_delete(c, db, a, &id, move_to.as_deref()))
        .await
}

#[tauri::command]
pub async fn transaction_upsert(state: State<'_, AppState>, input: Value) -> Result<Value, String> {
    state
        .write(move |c, db, a| repos::transaction_upsert(c, db, a, input))
        .await
}

#[tauri::command]
pub async fn transaction_list(
    state: State<'_, AppState>,
    filter: Value,
) -> Result<Vec<Value>, String> {
    let f: repos::TransactionFilter = serde_json::from_value(filter).map_err(|e| e.to_string())?;
    state.read(move |c| repos::transaction_list(c, &f)).await
}

#[tauri::command]
pub async fn transaction_days(
    state: State<'_, AppState>,
    from: String,
    to: String,
) -> Result<Vec<String>, String> {
    state
        .read(move |c| repos::transaction_days(c, &from, &to))
        .await
}

#[tauri::command]
pub async fn dashboard(
    state: State<'_, AppState>,
    from: String,
    to: String,
) -> Result<Value, String> {
    state.read(move |c| repos::dashboard(c, &from, &to)).await
}

#[tauri::command]
pub async fn analytics_summary(
    state: State<'_, AppState>,
    from: String,
    to: String,
    currency: Option<String>,
) -> Result<finance_storage::analytics::Summary, String> {
    state
        .read(move |c| {
            let cur = match currency {
                Some(c) => c,
                None => display_currency_on(c)?,
            };
            finance_storage::analytics::summary(c, &from, &to, &cur)
        })
        .await
}

#[tauri::command]
pub async fn analytics_monthly(
    state: State<'_, AppState>,
    from: String,
    to: String,
    currency: Option<String>,
) -> Result<Vec<finance_storage::analytics::Bucket>, String> {
    state
        .read(move |c| {
            let cur = match currency {
                Some(c) => c,
                None => display_currency_on(c)?,
            };
            finance_storage::analytics::monthly(c, &from, &to, &cur)
        })
        .await
}

#[tauri::command]
pub async fn journal(state: State<'_, AppState>, filter: Value) -> Result<Vec<Value>, String> {
    let f: repos::JournalFilter = serde_json::from_value(filter).map_err(|e| e.to_string())?;
    let self_id = state.db.device_id.clone();
    // On a client, host echoes of this device's own writes would double the rows.
    let echo = state.db.is_client().then(|| self_id.clone());
    state
        .read(move |c| repos::journal(c, &f, &self_id, echo.as_deref()))
        .await
}

#[tauri::command]
pub async fn goal_upsert(state: State<'_, AppState>, input: Value) -> Result<Value, String> {
    state
        .write(move |c, db, a| repos::goal_upsert(c, db, a, input))
        .await
}

#[tauri::command]
pub async fn goal_reorder(state: State<'_, AppState>, ids: Vec<String>) -> Result<(), String> {
    state
        .write(move |c, db, a| repos::goal_reorder(c, db, a, &ids))
        .await
}

#[tauri::command]
pub async fn reminder_upsert(state: State<'_, AppState>, input: Value) -> Result<Value, String> {
    state
        .write(move |c, db, a| repos::reminder_upsert(c, db, a, input))
        .await
}

#[tauri::command]
pub async fn reminder_resolve(
    state: State<'_, AppState>,
    id: String,
    status: String,
    create_tx: Option<Value>,
) -> Result<(), String> {
    state
        .write(move |c, db, a| {
            let mut tx_id = None;
            if let Some(v) = create_tx {
                let row = repos::transaction_upsert(c, db, a, v)?;
                tx_id = row["id"].as_str().map(|s| s.to_string());
            }
            repos::reminder_resolve(c, db, a, &id, &status, tx_id.as_deref())?;
            Ok(())
        })
        .await
}

// ---------- security & backups ----------

#[tauri::command]
pub async fn pin_set(state: State<'_, AppState>, pin: String) -> Result<(), String> {
    use sha2::Digest;
    let salt = uuid::Uuid::new_v4().to_string();
    let hash = sha2::Sha256::digest(format!("{salt}{pin}").as_bytes());
    let hex: String = hash.iter().map(|b| format!("{b:02x}")).collect();
    state
        .write(move |c, _db, _a| {
            repos::setting_set(c, "pin_salt", &salt)?;
            repos::setting_set(c, "pin_hash", &hex)
        })
        .await
}

#[tauri::command]
pub async fn pin_verify(state: State<'_, AppState>, pin: String) -> Result<bool, String> {
    use sha2::Digest;
    state
        .read(move |c| {
            let salt = repos::setting_get(c, "pin_salt")?.unwrap_or_default();
            let expect = repos::setting_get(c, "pin_hash")?;
            match expect {
                None => Ok(true),
                Some(h) => {
                    let got = sha2::Sha256::digest(format!("{salt}{pin}").as_bytes());
                    Ok(got.iter().map(|b| format!("{b:02x}")).collect::<String>() == h)
                }
            }
        })
        .await
}

#[tauri::command]
pub async fn pin_clear(state: State<'_, AppState>) -> Result<(), String> {
    state
        .write(move |c, _db, _a| {
            repos::setting_set(c, "pin_salt", "")?;
            repos::setting_set(c, "pin_hash", "")
        })
        .await
}

#[tauri::command]
pub async fn pin_enabled(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(state
        .read(|c| repos::setting_get(c, "pin_hash"))
        .await
        .ok()
        .flatten()
        .map(|h| !h.is_empty())
        .unwrap_or(false))
}

#[tauri::command]
pub async fn backup_create(state: State<'_, AppState>) -> Result<String, String> {
    let db = state.db.share();
    run(move || {
        finance_storage::backup::create(&db, &db.data_dir())
            .map(|p| p.to_string_lossy().into_owned())
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn backup_list(app: AppHandle) -> Vec<String> {
    crate::profile::data_dir(&app)
        .map(|dir| finance_storage::backup::list(&dir))
        .unwrap_or_default()
}

/// Validates the backup and stages it as finance.db.restore; the swap happens
/// at the next startup, so the live db is never written over. Works on the
/// startup-error screen too (no AppState needed).
#[tauri::command]
pub async fn backup_restore(app: AppHandle, name: String) -> Result<(), String> {
    let dir = crate::profile::data_dir(&app)?;
    let key = finance_storage::secrets::read_key("primary")
        .map_err(|e| e.to_string())?
        .ok_or("database key unavailable")?;
    tauri::async_runtime::spawn_blocking(move || {
        finance_storage::backup::stage_restore(&dir, &name, &key).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Reminders due by today (local time — the user plans payments by their clock).
#[tauri::command]
pub async fn reminders_due(state: State<'_, AppState>) -> Result<Vec<Value>, String> {
    let today = chrono::Local::now().date_naive().to_string();
    state.read(move |c| repos::reminders_due(c, &today)).await
}

// ---------- attachments ----------

/// Receipts are capped: they go over IPC raw, get hashed and written to disk.
const MAX_ATTACHMENT_BYTES: usize = 15 * 1024 * 1024;

/// Decodes `encodeURIComponent` output — header values are ASCII-only, so the
/// file name travels percent-encoded.
fn unescape(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            out.push(u8::from_str_radix(s.get(i + 1..i + 3)?, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The photo goes as a raw `Uint8Array` body — metadata rides in headers.
#[tauri::command]
pub async fn attachment_add(
    state: State<'_, AppState>,
    request: tauri::ipc::Request<'_>,
) -> Result<Value, String> {
    let headers = request.headers();
    let header = |k: &str| {
        headers
            .get(k)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string())
    };
    let transaction_id = header("x-transaction-id").ok_or("missing transaction id")?;
    let file_name = header("x-file-name")
        .and_then(|n| unescape(&n))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "receipt".into());
    let mime = header("x-mime")
        .filter(|m| !m.is_empty() && m.len() <= 100)
        .unwrap_or_else(|| "image/jpeg".into());
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("expected raw photo bytes".into());
    };
    if bytes.is_empty() || bytes.len() > MAX_ATTACHMENT_BYTES {
        return Err("attachment size out of range".into());
    }
    let bytes = bytes.clone();
    state
        .write(move |c, db, a| {
            repos::attachment_add(c, db, a, &transaction_id, &file_name, &mime, &bytes)
        })
        .await
}

/// Attachment file names are sha256 hex digests — reject anything else so a
/// crafted name can't wander the filesystem under the asset protocol.
pub(crate) fn valid_attachment_hash(sha256: &str) -> bool {
    sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_hexdigit())
}

#[tauri::command]
pub async fn attachment_path(state: State<'_, AppState>, sha256: String) -> Result<String, String> {
    if !valid_attachment_hash(&sha256) {
        return Err("invalid attachment id".into());
    }
    let p = state.db.attachments_dir.join(&sha256);
    if p.exists() {
        Ok(p.to_string_lossy().into_owned())
    } else {
        Err("attachment missing".into())
    }
}

// ---------- exchange rates ----------

#[tauri::command]
pub async fn export_xlsx(
    state: State<'_, AppState>,
    app: AppHandle,
    from: String,
    to: String,
) -> Result<String, String> {
    let dir = app
        .path()
        .document_dir()
        .unwrap_or_else(|_| std::env::temp_dir())
        .join("Финансы");
    state
        .read(move |c| finance_storage::export::export_xlsx(c, &dir, &from, &to))
        .await
}

#[tauri::command]
pub async fn rates_latest(state: State<'_, AppState>) -> Result<Vec<Value>, String> {
    state.read(repos::rates_latest).await
}

// ---------- telegram bot ----------

#[tauri::command]
pub async fn tg_connect(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    token: String,
) -> Result<Value, String> {
    let (username, bot_id) = crate::bot::tg_connect(&state, token).await?;
    crate::bot::start_polling(app);
    Ok(json!({"username": username, "botId": bot_id}))
}

#[tauri::command]
pub async fn tg_disconnect(state: State<'_, AppState>) -> Result<(), String> {
    let db = state.db.share();
    run(move || crate::bot::tg_disconnect(&db)).await
}

#[tauri::command]
pub async fn tg_status(state: State<'_, AppState>) -> Result<Value, String> {
    let db = state.db.share();
    run(move || Ok(crate::bot::tg_status(&db))).await
}

#[tauri::command]
pub async fn tg_pair_code(state: State<'_, AppState>, user_id: String) -> Result<String, String> {
    let db = state.db.share();
    run(move || crate::bot::tg_pair_code(&db, &user_id)).await
}

// ---------- LAN sync ----------

#[tauri::command]
pub async fn device_pair_code<R: tauri::Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    user_id: String,
) -> Result<String, String> {
    let db = state.db.share();
    run(move || crate::sync::pair_code(&app, &db, &user_id)).await
}

/// The pairing_requests payload for a given hub (None = client mode,
/// locked/error screens). Split out so it can be tested without an AppHandle.
pub(crate) fn pairing_report(hub: Option<&finance_api::PairingHub>) -> Value {
    match hub {
        Some(hub) => {
            let pending = hub.pending();
            json!({
                "requests": pending,
                "locked": hub.locked(),
                "failures": hub.failures(),
            })
        }
        None => json!({"requests": [], "locked": false, "failures": 0}),
    }
}

/// Pending pairing requests for the host UI.
#[tauri::command]
pub fn pairing_requests<R: tauri::Runtime>(app: AppHandle<R>) -> Value {
    pairing_report(crate::sync::hub(&app).as_deref())
}

#[tauri::command]
pub async fn pairing_decide<R: tauri::Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    request_id: String,
    allow: bool,
) -> Result<(), String> {
    let hub = crate::sync::hub(&app).ok_or("pairing unavailable")?;
    let db = state.db.share();
    run(move || {
        hub.decide(&db, &request_id, allow)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn pair_to_host(
    state: State<'_, AppState>,
    host_url: String,
    code: String,
    name: String,
) -> Result<(), String> {
    crate::sync::pair_client(&state, &host_url, &code, &name)
        .await
        .map(|_| ())
}

/// Onboarding "join existing host": pair, pull the whole journal, mark done.
/// The frontend relaunches the app afterwards to restart cleanly in client mode.
#[tauri::command]
pub async fn join_host(
    state: State<'_, AppState>,
    host_url: String,
    code: String,
    name: String,
) -> Result<(), String> {
    crate::sync::join_host(&state, &host_url, &code, &name).await
}

/// Works without AppState — reports whether the db opened or is waiting for a
/// recovery key (init failed with db_locked → nothing is managed).
#[tauri::command]
pub fn db_status(app: AppHandle) -> &'static str {
    if app.try_state::<AppState>().is_some() {
        "ready"
    } else if app.try_state::<crate::state::StartupError>().is_some() {
        "error"
    } else {
        "locked"
    }
}

/// Details for the startup-error screen; works without AppState.
#[tauri::command]
pub fn startup_error(app: AppHandle) -> Option<Value> {
    let e = app.try_state::<crate::state::StartupError>()?;
    let dir = crate::profile::data_dir(&app).ok()?;
    Some(json!({"message": e.0, "dataDir": dir.to_string_lossy()}))
}

/// Accepts a recovery key from the lock screen, verifies it opens the db and
/// stores it in the OS keyring. The frontend relaunches on success.
#[tauri::command]
pub async fn unlock_db(app: AppHandle, recovery: String) -> Result<(), String> {
    let dir = crate::profile::data_dir(&app)?;
    run(move || crate::state::unlock_with_recovery(&dir, &recovery)).await
}

#[tauri::command]
pub async fn sync_status(state: State<'_, AppState>) -> Result<Value, String> {
    let db = state.db.share();
    run(move || Ok(crate::sync::sync_status(&db))).await
}

/// "Sync now" button — drains the exchange on a client, status-only on a host.
#[tauri::command]
pub async fn sync_now(state: State<'_, AppState>) -> Result<Value, String> {
    crate::sync::sync_now(&state).await
}

/// Cloud connection overview for the settings page.
#[tauri::command]
pub async fn cloud_status(state: State<'_, AppState>) -> Result<Value, String> {
    let db = state.db.share();
    run(move || {
        db.with_read_conn(|c| {
            let kind = if repos::setting_get(c, "sync_kind")?.as_deref() == Some("cloud") {
                "cloud"
            } else {
                "lan"
            };
            Ok(json!({
                "kind": kind,
                "url": repos::setting_get(c, "host_url")?,
                "defaultUrl": crate::cloud::CLOUD_DEFAULT_URL,
                "familyId": repos::setting_get(c, "cloud_family_id")?,
                "email": repos::setting_get(c, "cloud_email")?,
                "mode": if db.is_host() { "host" } else { "client" },
            }))
        })
        .map_err(|e| e.to_string())
    })
    .await
}

/// One-shot move of the family data onto the cloud server; progress is
/// reported as `cloud-upload-progress` events.
#[tauri::command]
pub async fn cloud_upload(
    app: AppHandle,
    state: State<'_, AppState>,
    url: String,
    code: String,
    device_name: String,
    carry_telegram: bool,
) -> Result<(), String> {
    crate::cloud::upload(
        &state,
        &url,
        &code,
        &device_name,
        carry_telegram,
        move |p| {
            let _ = app.emit("cloud-upload-progress", p);
        },
    )
    .await
}

/// Connect this device to a cloud family with a one-time code.
#[tauri::command]
pub async fn cloud_connect(
    state: State<'_, AppState>,
    url: String,
    code: String,
    device_name: String,
) -> Result<(), String> {
    crate::cloud::connect(
        &state,
        &url,
        &code,
        &device_name,
        crate::cloud::JoinMode::Auto,
    )
    .await
}

/// Continues a `foreign_data` connect: the user chose to replace local data.
#[tauri::command]
pub async fn cloud_connect_replace(state: State<'_, AppState>) -> Result<(), String> {
    crate::cloud::connect_replace(&state).await
}

/// Onboarding join: connect an empty db to the cloud family and drain it.
#[tauri::command]
pub async fn cloud_join(
    state: State<'_, AppState>,
    url: String,
    code: String,
    device_name: String,
) -> Result<(), String> {
    crate::cloud::join(&state, &url, &code, &device_name).await
}

/// One-time Telegram linking code issued by the cloud bot.
#[tauri::command]
pub async fn cloud_tg_link_code(state: State<'_, AppState>) -> Result<Value, String> {
    let db = state.db.share();
    let lang = run(move || {
        db.with_read_conn(|c| repos::setting_get(c, "language"))
            .map_err(|e| e.to_string())
    })
    .await?
    .unwrap_or_else(|| "ru".into());
    crate::cloud::call(
        &state,
        reqwest::Method::POST,
        "/api/v1/cloud/tg/link-code",
        Some(json!({"lang": lang})),
    )
    .await
}

/// Whether this user's Telegram chat is linked on the server.
#[tauri::command]
pub async fn cloud_tg_status(state: State<'_, AppState>) -> Result<Value, String> {
    crate::cloud::call(&state, reqwest::Method::GET, "/api/v1/cloud/tg/link", None).await
}

/// Unlink this user's Telegram chat on the server.
#[tauri::command]
pub async fn cloud_tg_unlink(state: State<'_, AppState>) -> Result<(), String> {
    crate::cloud::call(
        &state,
        reqwest::Method::DELETE,
        "/api/v1/cloud/tg/link",
        None,
    )
    .await
    .map(|_| ())
}

/// Shared family settings stored on the server (whitelisted keys).
#[tauri::command]
pub async fn cloud_settings_get(state: State<'_, AppState>) -> Result<Value, String> {
    crate::cloud::call(&state, reqwest::Method::GET, "/api/v1/cloud/settings", None).await
}

/// Write one shared family setting on the server.
#[tauri::command]
pub async fn cloud_setting_set(
    state: State<'_, AppState>,
    key: String,
    value: String,
) -> Result<(), String> {
    crate::cloud::call(
        &state,
        reqwest::Method::PUT,
        "/api/v1/cloud/settings",
        Some(json!({"key": key, "value": value})),
    )
    .await
    .map(|_| ())
}

/// Paired (non-revoked) devices with last-seen times — host settings page.
#[tauri::command]
pub async fn devices_list(state: State<'_, AppState>) -> Result<Value, String> {
    let db = state.db.share();
    run(move || crate::sync::devices_list(&db).map(Value::Array)).await
}

/// ~2.5 s mDNS browse — must not run on the IPC thread.
#[tauri::command]
pub async fn discover_hosts() -> Result<Vec<Value>, String> {
    run(|| Ok(crate::sync::discover_hosts())).await
}

/// LAN URLs this device can be reached at when it acts as a host.
#[tauri::command]
pub fn host_addresses() -> Vec<String> {
    crate::sync::host_urls()
}

#[tauri::command]
pub async fn conflict_list(state: State<'_, AppState>) -> Result<Vec<Value>, String> {
    let db = state.db.share();
    run(move || crate::sync::conflict_list(&db)).await
}

#[tauri::command]
pub async fn conflict_resolve(
    state: State<'_, AppState>,
    conflict_id: String,
    winner: String,
) -> Result<(), String> {
    crate::sync::conflict_resolve(&state, &conflict_id, &winner).await
}

#[tauri::command]
pub async fn rates_refresh(state: State<'_, AppState>) -> Result<Value, String> {
    finance_engine::rates::refresh(&state.engine).await
}

/// Converts `amount_minor` between currencies using the rate in effect on `date`
/// (fetching it from NBRB when missing). Used by the operation form.
#[tauri::command]
pub async fn convert_at(
    state: State<'_, AppState>,
    amount_minor: i64,
    from: String,
    to: String,
    date: String,
) -> Result<Option<i64>, String> {
    for cur in [&from, &to] {
        let _ = finance_engine::rates::ensure(&state.engine, cur, &date).await;
    }
    let db = state.db.share();
    run(move || {
        db.with_read_conn(|c| repos::convert_minor_at(c, amount_minor, &from, &to, &date))
            .map_err(|e| e.to_string())
    })
    .await
}

/// Suggested converted amount for the operation form (BSB rate by rule,
/// NBRB on fallback or by choice).
#[tauri::command]
pub async fn fx_suggest(
    state: State<'_, AppState>,
    req: finance_engine::fx::SuggestReq,
) -> Result<Option<finance_engine::fx::Suggestion>, String> {
    finance_engine::fx::suggest(&state.engine, req).await
}

/// Current BSB (app/card) and NBRB rates for the settings screen.
#[tauri::command]
pub async fn rates_overview(
    state: State<'_, AppState>,
) -> Result<Vec<finance_engine::fx::RateOverview>, String> {
    finance_engine::fx::overview(&state.engine).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unescape_decodes_percent_encoded_utf8() {
        assert_eq!(unescape("receipt.jpg"), Some("receipt.jpg".to_string()));
        assert_eq!(
            unescape("%D1%87%D0%B5%D0%BA%2012%20%D0%BC%D0%B0%D1%8F.png"),
            Some("чек 12 мая.png".to_string())
        );
        assert_eq!(unescape("100%25.jpg"), Some("100%.jpg".to_string()));
        assert_eq!(unescape("truncated%"), None);
        assert_eq!(unescape("%zz"), None);
        assert_eq!(unescape("%ff%ff"), None); // invalid UTF-8
    }

    #[test]
    fn attachment_hash_validation() {
        let good = "a".repeat(64);
        assert!(valid_attachment_hash(&good));
        assert!(valid_attachment_hash(&("Ab0123".repeat(10) + "abcd")));
        for bad in [
            "",
            &"a".repeat(63),
            &"a".repeat(65),
            "../etc/passwd",
            "not-hex!",
            "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz",
        ] {
            assert!(!valid_attachment_hash(bad), "{bad}");
        }
    }

    #[test]
    fn protected_settings_rejected() {
        for key in ["theme", "language", "display_currency", "bot_daily_enabled"] {
            assert!(setting_writable(key), "{key}");
        }
        for key in PROTECTED_SETTINGS {
            assert!(!setting_writable(key), "{key}");
        }
        assert!(!setting_writable(""));
    }

    #[test]
    fn asset_scope_is_limited_to_attachments() {
        let conf: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let scope = &conf["app"]["security"]["assetProtocol"]["scope"];
        assert_eq!(scope["allow"], json!(["$APPDATA/attachments/**"]));
        let deny: Vec<&str> = scope["deny"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        for expected in [
            "$APPDATA/*.db",
            "$APPDATA/*.db-*",
            "$APPDATA/*.restore*",
            "$APPDATA/backups/**",
            "$APPDATA/logs/**",
        ] {
            assert!(deny.contains(&expected), "missing deny {expected}");
        }
    }
}
