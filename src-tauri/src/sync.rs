//! LAN sync: host serves the HTTP API; clients pair, push outbox, pull changes.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use tauri::AppHandle;
use tauri::Manager;

use finance_storage::{db as dbm, repos, Error};

use crate::state::AppState;

pub const API_PORT: u16 = 45322;

/// The last sync_once outcome, for the settings UI (esp. schema mismatches).
static LAST_ERROR: Mutex<Option<Value>> = Mutex::new(None);

fn last_error_set(v: Option<Value>) {
    *LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = v;
}

/// Moves a pre-keyring `settings.device_token` into the OS keyring. The row is
/// deleted only after the keyring write succeeds — a failure keeps the value
/// where the old code can still read it. Testable with a fake `save`.
fn migrate_legacy_token(
    c: &finance_storage::rusqlite::Connection,
    save: impl Fn(&str) -> Result<(), String>,
) -> Result<bool, Error> {
    let Some(token) = repos::setting_get(c, "device_token")? else {
        return Ok(false);
    };
    if token.is_empty() {
        return Ok(false);
    }
    if save(&token).is_err() {
        return Ok(false); // keep the settings row for the next attempt
    }
    c.execute("DELETE FROM settings WHERE key = 'device_token'", [])?;
    Ok(true)
}

/// One-shot migration at startup; failures are logged, never fatal.
pub fn migrate_device_token(state: &AppState) {
    let r = state.db.with_conn(|c| {
        migrate_legacy_token(c, |t| {
            crate::keystore::write(crate::keystore::DEVICE_TOKEN, t.as_bytes())
        })
    });
    match r {
        Ok(true) => crate::applog::append("sync.log", "device token migrated to the OS keyring"),
        Ok(false) => {}
        Err(e) => crate::applog::append("sync.log", &format!("device token migration failed: {e}")),
    }
}

/// RFC1918 only: loopback, link-local, unspecified and public/CGNAT
/// addresses can never host the sync API. Sorted for stable UI/tests.
pub(crate) fn lan_ipv4s(
    all: impl IntoIterator<Item = std::net::Ipv4Addr>,
) -> Vec<std::net::Ipv4Addr> {
    let mut ips: Vec<std::net::Ipv4Addr> = all.into_iter().filter(|ip| ip.is_private()).collect();
    ips.sort();
    ips.dedup();
    ips
}

/// All IPv4 addresses currently assigned to local interfaces.
fn current_ipv4s() -> Vec<std::net::Ipv4Addr> {
    let mut ips: Vec<std::net::Ipv4Addr> = Vec::new();
    if let Ok(std::net::IpAddr::V4(ip)) = local_ip_address::local_ip() {
        ips.push(ip);
    }
    if let Ok(ifas) = local_ip_address::list_afinet_netifas() {
        for (_, addr) in ifas {
            if let std::net::IpAddr::V4(ip) = addr {
                ips.push(ip);
            }
        }
    }
    ips
}

/// The pairing hub shared by the host API server and the pairing commands.
/// Managed as `Arc<PairingHub>` — every lookup must go through `hub()`; the
/// plain `PairingHub` type is never registered.
pub(crate) fn manage_hub<R: tauri::Runtime>(app: &AppHandle<R>) -> Arc<finance_api::PairingHub> {
    let hub = Arc::new(finance_api::PairingHub::new());
    app.manage(hub.clone());
    hub
}

pub(crate) fn hub<R: tauri::Runtime>(app: &AppHandle<R>) -> Option<Arc<finance_api::PairingHub>> {
    app.try_state::<Arc<finance_api::PairingHub>>()
        .map(|h| h.inner().clone())
}

/// Start the host HTTP server (if mode == "host") + mDNS announcement.
/// Binds one listener per private IPv4 — never 0.0.0.0 — and re-reads the
/// interface list every 30 s so network changes pick up/drop listeners.
pub fn start_host(app: &AppHandle) {
    let state = app.state::<AppState>();
    if !state.db.is_host() {
        return;
    }
    announce_mdns(&state.db.instance_id);
    let db = Arc::new(clone_db(&state.db));
    let hub = manage_hub(app);
    tauri::async_runtime::spawn(async move {
        let mut listeners: std::collections::HashMap<
            std::net::Ipv4Addr,
            tauri::async_runtime::JoinHandle<()>,
        > = std::collections::HashMap::new();
        loop {
            let want = lan_ipv4s(current_ipv4s());
            // Drop listeners whose address vanished.
            listeners.retain(|ip, h| {
                if want.contains(ip) {
                    true
                } else {
                    h.abort();
                    false
                }
            });
            for ip in want {
                let alive = listeners.get(&ip).is_some_and(|h| !h.inner().is_finished());
                if alive {
                    continue;
                }
                let api_state = finance_api::ApiState {
                    db: db.clone(),
                    hub: hub.clone(),
                };
                let handle = tauri::async_runtime::spawn(async move {
                    match tokio::net::TcpListener::bind(std::net::SocketAddr::from((ip, API_PORT)))
                        .await
                    {
                        Ok(l) => {
                            let _ = finance_api::serve(api_state, l).await;
                        }
                        Err(e) => crate::applog::append(
                            "sync.log",
                            &format!("sync: bind {ip}:{API_PORT} failed: {e}"),
                        ),
                    }
                });
                listeners.insert(ip, handle);
            }
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
    });
}

const MDNS_SERVICE: &str = "_finance._tcp.local.";

fn announce_mdns(instance_id: &str) {
    let daemon = match mdns_sd::ServiceDaemon::new() {
        Ok(d) => d,
        Err(_) => return,
    };
    let host = hostname::get()
        .map(|h| h.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "finance-host".into());
    let info = mdns_sd::ServiceInfo::new(
        MDNS_SERVICE,
        &format!("finance-{}", &instance_id[..8]),
        &format!("{host}.local."),
        "",
        API_PORT,
        Option::<std::collections::HashMap<String, String>>::None,
    );
    if let Ok(info) = info {
        let _ = daemon.register(info);
        std::mem::forget(daemon); // keep announcing for the process lifetime
    }
}

/// Client: browse for hosts on the LAN for ~2.5s.
pub fn discover_hosts() -> Vec<Value> {
    let mut out = Vec::new();
    let Ok(daemon) = mdns_sd::ServiceDaemon::new() else {
        return out;
    };
    let Ok(receiver) = daemon.browse(MDNS_SERVICE) else {
        return out;
    };
    let deadline = std::time::Instant::now() + Duration::from_millis(2500);
    while let Ok(event) =
        receiver.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
    {
        if let mdns_sd::ServiceEvent::ServiceResolved(info) = event {
            for addr in info.get_addresses() {
                out.push(json!({
                    "name": info.get_fullname(),
                    "host": info.get_hostname(),
                    "url": format!("http://{addr}:{}", info.get_port()),
                }));
            }
        }
    }
    out.dedup_by(|a, b| a["url"] == b["url"]);
    out
}

/// Cheap clone handle for the API task (shares the same connection).
fn clone_db(db: &dbm::Db) -> dbm::Db {
    db.share()
}

/// Normal poll interval between sync attempts.
const IDLE: Duration = Duration::from_secs(20);
/// Error backoff ceiling.
const MAX_BACKOFF: Duration = Duration::from_secs(120);

/// Only one sync exchange may run at a time — the periodic loop and the
/// manual "Sync now" button both take this lock.
fn sync_lock() -> &'static tokio::sync::Mutex<()> {
    static L: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    L.get_or_init(|| tokio::sync::Mutex::new(()))
}

/// Outcome of one push+pull exchange.
#[derive(Debug, Default)]
pub struct SyncReport {
    /// Ops the host accepted (conflicts included — they left the outbox).
    pub pushed: usize,
    /// Changes applied from the pull response.
    pub pulled: usize,
    /// Host says another page is waiting — sync again immediately.
    pub has_more: bool,
}

/// (sleep before the next attempt, remembered backoff). Pure, testable.
fn next_delay(r: &Result<SyncReport, String>, backoff: Duration) -> (Duration, Duration) {
    match r {
        Ok(rep) if rep.has_more || rep.pulled > 0 || rep.pushed > 0 => (Duration::ZERO, IDLE),
        Ok(_) => (IDLE, IDLE),
        Err(_) => (backoff, (backoff * 2).min(MAX_BACKOFF)),
    }
}

/// Client loop: push outbox → pull changes → apply. Any successful exchange
/// (even an empty one) returns to the normal interval; failures back off to
/// MAX_BACKOFF. A busy page loops with no delay until drained.
pub fn start_client(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut backoff = Duration::from_secs(5);
        loop {
            let state = app.state::<AppState>();
            if !state.db.is_client() {
                return;
            }
            let r = sync_once(&state).await;
            let (sleep, nb) = next_delay(&r, backoff);
            backoff = nb;
            if !sleep.is_zero() {
                tokio::time::sleep(sleep).await;
            }
        }
    });
}

pub(crate) fn client_cfg(state: &AppState) -> Result<(String, String), Error> {
    // Keyring first; a pre-keyring settings row is the fallback until the
    // startup migration moves it over. Keyring read stays outside the db lock.
    let kr = crate::keystore::read_string(crate::keystore::DEVICE_TOKEN);
    state.db.with_read_conn(|c| {
        let get = |k: &str| repos::setting_get(c, k);
        let token = kr
            .or(get("device_token").ok().flatten())
            .ok_or_else(|| Error::Other("no device_token".into()))?;
        let host = get("host_url")?.ok_or_else(|| Error::Other("no host_url".into()))?;
        let host = if get("sync_kind")?.as_deref() == Some("cloud") {
            crate::cloud::normalize_url(&host).map_err(|_| Error::Other("insecure_url".into()))?
        } else {
            host
        };
        Ok((host, token))
    })
}

/// What went wrong, in a shape the UI can translate.
enum SyncError {
    /// Connect / timeout / DNS — host likely off, asleep or VPN/firewall-blocked.
    Unreachable(String),
    /// 401 — device revoked or token stale; needs re-pairing.
    Unauthorized,
    /// 409 client_outdated / host_outdated, carrying both schema versions.
    Schema {
        code: String,
        host: Value,
        client: Value,
    },
    /// Other non-2xx from the host.
    Http(u16),
    /// Db, parse or join errors.
    Other(String),
}

impl SyncError {
    fn code(&self) -> String {
        match self {
            SyncError::Unreachable(_) => "host_unreachable".into(),
            SyncError::Unauthorized => "unauthorized".into(),
            SyncError::Schema { code, .. } => code.clone(),
            SyncError::Http(_) => "host_error".into(),
            SyncError::Other(_) => "error".into(),
        }
    }

    fn message(&self) -> String {
        match self {
            SyncError::Unreachable(m) | SyncError::Other(m) => m.clone(),
            SyncError::Unauthorized => "401".into(),
            SyncError::Schema { code, .. } => code.clone(),
            SyncError::Http(s) => format!("HTTP {s}"),
        }
    }

    fn to_json(&self) -> Value {
        let mut v = json!({"code": self.code(), "message": self.message(), "at": dbm::now_iso()});
        if let SyncError::Schema { host, client, .. } = self {
            v["hostSchema"] = host.clone();
            v["clientSchema"] = client.clone();
        }
        v
    }
}

/// Transport errors never expose the URL or token; connect/timeout get their
/// own code so the UI can explain "check VPN / same network".
fn net_err(e: reqwest::Error) -> SyncError {
    if e.is_connect() || e.is_timeout() {
        SyncError::Unreachable(e.without_url().to_string())
    } else {
        SyncError::Other(e.without_url().to_string())
    }
}

/// One failed sync is logged once; repeats stay silent until the error
/// changes or sync recovers — the log stays readable.
static LAST_LOGGED: Mutex<Option<String>> = Mutex::new(None);

/// Plain fns so the std MutexGuard never crosses an .await.
fn log_sync_error(line: &str) {
    let mut last = LAST_LOGGED.lock().unwrap_or_else(|x| x.into_inner());
    if last.as_deref() != Some(line) {
        crate::applog::append("sync.log", line);
        *last = Some(line.to_string());
    }
}

fn log_recovered() {
    let mut last = LAST_LOGGED.lock().unwrap_or_else(|x| x.into_inner());
    if last.is_some() {
        crate::applog::append("sync.log", "sync recovered");
        *last = None;
    }
}

/// One push+pull exchange with the host. Holds the sync lock so a manual
/// sync and the periodic loop cannot interleave. On success stamps
/// `last_sync_at` (even when nothing changed) and clears the error state.
pub(crate) async fn sync_once(state: &AppState) -> Result<SyncReport, String> {
    let _guard = sync_lock().lock().await;
    match sync_once_inner(state).await {
        Err(e) => {
            last_error_set(Some(e.to_json()));
            log_sync_error(&format!("sync failed: {}: {}", e.code(), e.message()));
            Err(e.code())
        }
        Ok(rep) => {
            last_error_set(None);
            log_recovered();
            let db = state.db.share();
            let _ = crate::blocking::run(move || {
                db.write(|c| repos::setting_set(c, "last_sync_at", &dbm::now_iso()))
                    .map_err(|e| e.to_string())
            })
            .await;
            Ok(rep)
        }
    }
}

async fn sync_once_inner(state: &AppState) -> Result<SyncReport, SyncError> {
    let (host, token) = client_cfg(state).map_err(|e| SyncError::Other(e.to_string()))?;
    let http = crate::net::client();

    // 1. Push outbox.
    let db = state.db.share();
    let ops: Vec<Value> = crate::blocking::run(move || {
        db.with_read_conn(|c| {
            let mut st = c.prepare("SELECT op_id, entity, entity_id, op, base_version, payload_json FROM outbox ORDER BY created_at")?;
            let v = st
                .query_map([], |r| {
                    Ok(json!({
                        "opId": r.get::<_, String>(0)?, "entity": r.get::<_, String>(1)?, "id": r.get::<_, String>(2)?,
                        "op": r.get::<_, String>(3)?, "baseVersion": r.get::<_, Option<i64>>(4)?,
                        "payload": r.get::<_, Option<String>>(5)?.and_then(|s| serde_json::from_str::<Value>(&s).ok()),
                    }))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(v)
        })
        .map_err(|e| e.to_string())
    })
    .await
    .map_err(SyncError::Other)?;

    if !ops.is_empty() {
        let resp = http
            .post(format!("{host}/api/v1/push"))
            .bearer_auth(&token)
            .json(
                &json!({"ops": ops, "schemaVersion": finance_storage::migrations::SCHEMA_VERSION}),
            )
            .send()
            .await
            .map_err(net_err)?;
        if resp.status().as_u16() == 409 {
            // Schema mismatch — keep both versions so the UI can explain it.
            let status = resp.status().as_u16();
            let body: Value = resp.json().await.unwrap_or(json!({}));
            let code = body["error"].as_str().unwrap_or("").to_string();
            if code == "client_outdated" || code == "host_outdated" {
                return Err(SyncError::Schema {
                    code,
                    host: body["hostSchema"].clone(),
                    client: body["clientSchema"].clone(),
                });
            }
            return Err(SyncError::Http(status));
        }
        if resp.status().as_u16() == 401 {
            return Err(SyncError::Unauthorized);
        }
        if !resp.status().is_success() {
            return Err(SyncError::Http(resp.status().as_u16()));
        }
        let body: Value = resp
            .json()
            .await
            .map_err(|e| SyncError::Other(e.to_string()))?;
        let ok_ids: Vec<String> = body["results"]
            .as_array()
            .map(|r| {
                r.iter()
                    .filter(|x| x["status"] == "ok")
                    .map(|x| x["id"].as_str().unwrap_or("").to_string())
                    .collect()
            })
            .unwrap_or_default();
        let conflict_ids: Vec<String> = body["results"]
            .as_array()
            .map(|r| {
                r.iter()
                    .filter(|x| x["status"] == "conflict")
                    .map(|x| x["id"].as_str().unwrap_or("").to_string())
                    .collect()
            })
            .unwrap_or_default();
        let db = state.db.share();
        let ops_c = ops.clone();
        let ok_ids_c = ok_ids.clone();
        let conflict_ids_c = conflict_ids.clone();
        crate::blocking::run(move || {
            db.write(|c| {
                for op in &ops_c {
                    let id = op["id"].as_str().unwrap_or("");
                    // A conflicted op leaves the queue but the row stays dirty
                    // until the user picks a winner — pull must not overwrite it.
                    if conflict_ids_c.iter().any(|x| x == id) {
                        c.execute(
                            "DELETE FROM outbox WHERE op_id = ?1",
                            [op["opId"].as_str().unwrap_or("")],
                        )?;
                        continue;
                    }
                    if !ok_ids_c.iter().any(|x| x == id) {
                        continue;
                    }
                    let Some(e) = op["entity"]
                        .as_str()
                        .and_then(finance_storage::Entity::parse)
                    else {
                        continue;
                    };
                    c.execute(
                        "DELETE FROM outbox WHERE op_id = ?1",
                        [op["opId"].as_str().unwrap_or("")],
                    )?;
                    c.execute(
                        &format!(
                            "UPDATE {} SET local_dirty=0 WHERE id=?1 AND NOT EXISTS (SELECT 1 FROM outbox WHERE entity_id=?1)",
                            e.table()
                        ),
                        [id],
                    )?;
                }
                Ok(())
            })
            .map_err(|e| e.to_string())
        })
        .await
        .map_err(SyncError::Other)?;
    }

    // 2. Pull changes.
    let db = state.db.share();
    let last: i64 = crate::blocking::run(move || {
        db.with_read_conn(|c| {
            Ok(repos::setting_get(c, "last_seq")?
                .and_then(|v| v.parse().ok())
                .unwrap_or(0))
        })
        .map_err(|e| e.to_string())
    })
    .await
    .map_err(SyncError::Other)?;
    let resp = http
        .get(format!("{host}/api/v1/pull?since={last}&limit=2000"))
        .bearer_auth(&token)
        .send()
        .await
        .map_err(net_err)?;
    if resp.status().as_u16() == 401 {
        return Err(SyncError::Unauthorized);
    }
    if !resp.status().is_success() {
        return Err(SyncError::Http(resp.status().as_u16()));
    }
    let epoch = resp
        .headers()
        .get("x-sync-epoch")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let body: Value = resp
        .json()
        .await
        .map_err(|e| SyncError::Other(e.to_string()))?;
    let pulled = body["changes"].as_array().map(|a| a.len()).unwrap_or(0);
    let has_more = body["hasMore"].as_bool().unwrap_or(false);

    let db = state.db.share();
    let body_c = body.clone();
    let applied = crate::blocking::run(move || {
        db.write(|c| apply_pull(c, &body_c, epoch.as_deref(), last))
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(SyncError::Other)?;

    if matches!(applied, Applied::Restart) {
        // The server's family was re-imported: the epoch switch is stored and
        // the next round pulls everything from zero under reconcile.
        return Ok(SyncReport {
            pushed: ops.len(),
            pulled: 0,
            has_more: true,
        });
    }

    sync_attachments(state, http, &host, &token).await;

    Ok(SyncReport {
        pushed: ops.len(),
        pulled,
        has_more,
    })
}

/// Outcome of applying one pull page.
pub(crate) enum Applied {
    Done,
    Restart,
}

/// Applies one pull response inside the caller's transaction.
pub(crate) fn apply_pull(
    c: &finance_storage::rusqlite::Connection,
    body: &Value,
    epoch: Option<&str>,
    since: i64,
) -> Result<Applied, Error> {
    use finance_storage::rusqlite::OptionalExtension;

    // 1. Epoch switch: the server's family was re-imported — every device
    // restarts from zero and reconciles its rows against the fresh journal.
    if let Some(e) = epoch {
        let stored = repos::setting_get(c, "sync_epoch")?;
        if stored.as_deref() != Some(e) {
            repos::setting_set(c, "sync_epoch", e)?;
            if stored.is_some() {
                repos::setting_set(c, "last_seq", "0")?;
                repos::setting_set(c, "sync_reconcile", "1")?;
                c.execute("DROP TABLE IF EXISTS sync_seen", [])?;
                return Ok(Applied::Restart);
            }
        }
    }

    // 2. While reconciling, every server row id is remembered so the final
    // sweep can re-queue clean local rows the server never sent.
    let reconcile = repos::setting_get(c, "sync_reconcile")?.as_deref() == Some("1");
    if reconcile {
        c.execute(
            "CREATE TABLE IF NOT EXISTS sync_seen (entity TEXT NOT NULL, id TEXT NOT NULL, PRIMARY KEY (entity, id)) WITHOUT ROWID",
            [],
        )?;
    }

    // 3. Page rows.
    for ch in body["changes"].as_array().cloned().unwrap_or_default() {
        let entity = ch["entity"].as_str().unwrap_or("");
        let Some(e) = finance_storage::Entity::parse(entity) else {
            continue;
        };
        let Some(row) = ch["row"].clone().as_object().cloned() else {
            continue;
        };
        let id = row["id"].as_str().unwrap_or("").to_string();
        // Remote rows arrive fully stamped; skip locally-dirty rows that are
        // still queued (host will resolve via conflict on next push).
        let local: Option<(i64, i64)> = c
            .query_row(
                &format!("SELECT local_dirty, version FROM {} WHERE id=?1", e.table()),
                [id.as_str()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if local.map(|(d, _)| d) == Some(1) {
            continue;
        }
        if reconcile {
            c.execute(
                "INSERT OR IGNORE INTO sync_seen (entity, id) VALUES (?1, ?2)",
                finance_storage::rusqlite::params![entity, id],
            )?;
            let server_ver = row["version"].as_i64().unwrap_or(0);
            if let Some((_, local_ver)) = local {
                if server_ver < local_ver {
                    dbm::enqueue_existing(c, e, &id, Some(server_ver))?;
                    continue;
                }
            }
        }
        dbm::write_row(c, e.table(), &Value::Object(row))?;
    }

    // 4. Journal position and the host's authoritative conflict list.
    let max_seq = body["maxSeq"].as_i64().unwrap_or(since);
    repos::setting_set(c, "last_seq", &max_seq.to_string())?;
    mirror_conflicts(c, &body["conflicts"])?;

    // 5. Last page of the reconcile: clean local rows the server never
    // mentioned are re-queued for push as-is (rates and the audit log flow
    // on their own and are not re-sent).
    if reconcile && !body["hasMore"].as_bool().unwrap_or(false) {
        for e in finance_storage::Entity::all().iter().copied() {
            if matches!(
                e,
                finance_storage::Entity::AuditLog | finance_storage::Entity::ExchangeRates
            ) {
                continue;
            }
            if !dbm::table_has_id(c, e.table())? {
                continue;
            }
            let ids: Vec<String> = c
                .prepare(&format!(
                    "SELECT id FROM {} WHERE local_dirty = 0 AND id NOT IN (SELECT id FROM sync_seen WHERE entity = ?1)",
                    e.table()
                ))?
                .query_map([e.table()], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            for id in ids {
                dbm::enqueue_existing(c, e, &id, None)?;
            }
        }
        c.execute("DROP TABLE sync_seen", [])?;
        c.execute("DELETE FROM settings WHERE key = 'sync_reconcile'", [])?;
    }

    Ok(Applied::Done)
}

/// The host's unresolved list is authoritative: upsert what it reports,
/// mark resolved what it no longer lists, and release the rows those stale
/// conflicts kept dirty (unless the outbox still holds an op for them).
fn mirror_conflicts(
    c: &finance_storage::rusqlite::Connection,
    host: &Value,
) -> Result<(), finance_storage::rusqlite::Error> {
    let arr: Vec<Value> = host.as_array().cloned().unwrap_or_default();
    for cf in &arr {
        c.execute(
            "INSERT OR REPLACE INTO conflicts (id, entity, entity_id, local_payload, server_payload, created_at)
             VALUES (?1,?2,?3,?4,?5,?6)",
            finance_storage::rusqlite::params![
                cf["id"].as_str().unwrap_or(""), cf["entity"].as_str().unwrap_or(""),
                cf["entityId"].as_str().unwrap_or(""), cf["local"].as_str().unwrap_or(""),
                cf["server"].as_str().unwrap_or(""), dbm::now_iso()
            ],
        )?;
    }
    let ids = Value::Array(
        arr.iter()
            .filter_map(|cf| cf["id"].as_str().map(|s| Value::String(s.to_string())))
            .collect(),
    );
    let stale: Vec<(String, String, String)> = c
        .prepare(
            "SELECT id, entity, entity_id FROM conflicts WHERE resolved_at IS NULL
             AND id NOT IN (SELECT value FROM json_each(?1))",
        )?
        .query_map([ids.to_string()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    for (id, entity, entity_id) in stale {
        c.execute(
            "UPDATE conflicts SET resolved_at=?1 WHERE id=?2",
            finance_storage::rusqlite::params![dbm::now_iso(), id],
        )?;
        if let Some(e) = finance_storage::Entity::parse(&entity) {
            c.execute(
                &format!(
                    "UPDATE {} SET local_dirty=0 WHERE id=?1 AND NOT EXISTS (SELECT 1 FROM outbox WHERE entity_id=?1)",
                    e.table()
                ),
                [&entity_id],
            )?;
        }
    }
    Ok(())
}

/// Files for the `attachments` rows ride beside the journal sync: whatever
/// the host has but we lack is downloaded, whatever we have but it lacks is
/// uploaded. Failures are logged, never fatal — a missing photo retries on
/// the next cycle.
async fn sync_attachments(state: &AppState, http: &reqwest::Client, host: &str, token: &str) {
    // 1. Which files the host currently stores.
    let remote: std::collections::HashSet<String> = match http
        .get(format!("{host}/api/v1/attachments"))
        .bearer_auth(token)
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => resp.json::<Value>().await.unwrap_or_default()
            ["shas"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
        _ => return,
    };

    // 2. Local live attachment rows + whether the file is on disk.
    let db = state.db.share();
    let rows: Vec<String> = match crate::blocking::run(move || {
        db.with_read_conn(|c| {
            let mut st = c.prepare("SELECT sha256 FROM attachments WHERE deleted_at IS NULL")?;
            let v = st
                .query_map([], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(v)
        })
        .map_err(|e| e.to_string())
    })
    .await
    {
        Ok(v) => v,
        Err(e) => {
            crate::applog::append("sync.log", &format!("attachments list failed: {e}"));
            return;
        }
    };

    let dir = state.db.attachments_dir.clone();
    for sha in rows {
        let local = dir.join(&sha);
        match (remote.contains(&sha), local.exists()) {
            // 3a. Host lacks the file — upload ours.
            (false, true) => {
                let Ok(bytes) = std::fs::read(&local) else {
                    continue;
                };
                if let Err(e) = http
                    .put(format!("{host}/api/v1/attachments/{sha}"))
                    .bearer_auth(token)
                    .body(bytes)
                    .send()
                    .await
                {
                    crate::applog::append("sync.log", &format!("attachment upload {sha}: {e}"));
                }
            }
            // 3b. We lack the file — download it (tmp + rename keeps it atomic).
            (true, false) => {
                if let Ok(resp) = http
                    .get(format!("{host}/api/v1/attachments/{sha}"))
                    .bearer_auth(token)
                    .send()
                    .await
                {
                    if resp.status().is_success() {
                        if let Ok(bytes) = resp.bytes().await {
                            let tmp = dir.join(format!("{sha}.tmp"));
                            if std::fs::write(&tmp, &bytes).is_ok() {
                                let _ = std::fs::rename(&tmp, &local);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// Candidate URLs clients can reach this host at — the same private
/// addresses the API binds to, shown in Settings so the user doesn't have to
/// run ipconfig/ifconfig.
pub fn host_urls() -> Vec<String> {
    lan_ipv4s(current_ipv4s())
        .into_iter()
        .map(|ip| format!("http://{ip}:{API_PORT}"))
        .collect()
}

// ---------- commands ----------

/// Host: create a 6-digit pairing code for a device (valid 10 min).
/// Generating a fresh code also lifts the failed-attempts lock.
pub fn pair_code<R: tauri::Runtime>(
    app: &AppHandle<R>,
    db: &dbm::Db,
    user_id: &str,
) -> Result<String, String> {
    if let Some(hub) = hub(app) {
        hub.reset_failures();
    }
    let code = finance_storage::secrets::numeric_code(6);
    let exp = (chrono::Utc::now() + chrono::Duration::minutes(10)).to_rfc3339();
    db.with_conn(|c| {
        c.execute(
            "INSERT OR REPLACE INTO device_pair_codes (code, user_id, expires_at) VALUES (?1,?2,?3)",
            finance_storage::rusqlite::params![code, user_id, exp],
        )?;
        Ok(())
    }).map_err(|e| e.to_string())?;
    Ok(code)
}

/// What a successful pairing hands back to the client.
#[derive(Debug)]
pub struct PairGrant {
    pub token: String,
    pub user_id: String,
    #[allow(dead_code)]
    pub device_id: String,
}

/// Pure network half of pair_client: POST the code, then poll the status
/// endpoint until the host user decides. No db, no keyring — testable
/// against a bare finance_api server.
pub(crate) async fn request_pairing(
    http: &reqwest::Client,
    host: &str,
    code: &str,
    name: &str,
    poll: Duration,
    timeout: Duration,
) -> Result<PairGrant, String> {
    let resp = http
        .post(format!("{host}/api/v1/pair"))
        .json(&json!({
            "code": code,
            "name": name,
            "platform": std::env::consts::OS,
            "schemaVersion": finance_storage::migrations::SCHEMA_VERSION,
        }))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = resp.status();
    let body: Value = resp.json().await.unwrap_or(json!({}));
    if status.as_u16() == 202 {
        let request_id = body["requestId"].as_str().ok_or("pairing failed")?;
        let deadline = std::time::Instant::now() + timeout;
        loop {
            tokio::time::sleep(poll).await;
            let st_resp = http
                .get(format!("{host}/api/v1/pair/status"))
                .query(&[("requestId", request_id)])
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if st_resp.status() == reqwest::StatusCode::NOT_FOUND {
                return Err("pair_expired".into());
            }
            let st: Value = st_resp.json().await.unwrap_or(json!({}));
            match st["status"].as_str() {
                Some("pending") => {}
                Some("approved") => {
                    return Ok(PairGrant {
                        token: st["token"].as_str().unwrap_or("").to_string(),
                        user_id: st["userId"].as_str().unwrap_or("").to_string(),
                        device_id: st["deviceId"].as_str().unwrap_or("").to_string(),
                    });
                }
                Some("denied") => return Err("pair_denied".into()),
                Some("expired") | None => return Err("pair_expired".into()),
                Some(_) => return Err("pair_expired".into()),
            }
            if std::time::Instant::now() >= deadline {
                return Err("pair_timeout".into());
            }
        }
    }
    if status.as_u16() == 409 {
        return Err(body["error"]
            .as_str()
            .unwrap_or("schema_mismatch")
            .to_string());
    }
    if status.as_u16() == 429 {
        return Err("pairing_locked".into());
    }
    if status == reqwest::StatusCode::FORBIDDEN {
        if body["error"] == "bad_code" {
            return Err(format!(
                "bad_code:{}",
                body["attemptsLeft"].as_u64().unwrap_or(0)
            ));
        }
        return Err(body["error"].as_str().unwrap_or("forbidden").to_string());
    }
    Err(format!(
        "host returned {}: {}",
        status,
        body["error"].as_str().unwrap_or("")
    ))
}

/// Client: pair with a host using URL + code → store token + switch mode.
/// Returns the host-side user id this device paired as.
pub async fn pair_client(
    state: &AppState,
    host: &str,
    code: &str,
    name: &str,
) -> Result<String, String> {
    let http = crate::net::client();
    let grant = request_pairing(
        http,
        host,
        code,
        name,
        Duration::from_secs(2),
        Duration::from_secs(180),
    )
    .await?;
    // The device token is a secret — keyring only, never a settings row.
    crate::keystore::write(crate::keystore::DEVICE_TOKEN, grant.token.as_bytes())?;
    let user_id = grant.user_id;
    let db = state.db.share();
    let host_s = host.to_string();
    let user_id_c = user_id.clone();
    crate::blocking::run(move || {
        db.write(|c| {
            repos::setting_set(c, "host_url", &host_s)?;
            repos::setting_set(c, "last_seq", "0")?;
            if !user_id_c.is_empty() {
                repos::setting_set(c, "current_user_id", &user_id_c)?;
            }
            Ok(())
        })
        .map_err(|e| e.to_string())
    })
    .await?;
    state
        .db
        .set_mode(finance_storage::db::Mode::Client)
        .map_err(|e| e.to_string())?;
    Ok(user_id)
}

/// Onboarding join: pair + drain the host journal + mark onboarding done.
/// The app must relaunch afterwards — `db.mode` is read once at open, so the
/// process keeps running as "host" (server + no client loop) until restart.
pub async fn join_host(state: &AppState, host: &str, code: &str, name: &str) -> Result<(), String> {
    pair_client(state, host, code, name).await?;
    for _ in 0..50 {
        match sync_once(state).await {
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

/// Client: unresolved conflicts (id, entity, both versions).
pub fn conflict_list(db: &dbm::Db) -> Result<Vec<Value>, String> {
    db.with_read_conn(|c| {
        let mut st = c.prepare("SELECT id, entity, entity_id, local_payload, server_payload FROM conflicts WHERE resolved_at IS NULL")?;
        let v = st
            .query_map([], |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?, "entity": r.get::<_, String>(1)?, "entityId": r.get::<_, String>(2)?,
                    "local": r.get::<_, String>(3)?, "server": r.get::<_, String>(4)?
                }))
            })?
            .collect::<Result<_, _>>()?;
        Ok(v)
    }).map_err(|e| e.to_string())
}

/// Client: pick a winner and tell the host.
pub async fn conflict_resolve(
    state: &AppState,
    conflict_id: &str,
    winner: &str,
) -> Result<(), String> {
    let (host, token) = client_cfg(state).map_err(|e| e.to_string())?;
    let resp = crate::net::client()
        .post(format!("{host}/api/v1/resolve"))
        .bearer_auth(&token)
        .json(&json!({"conflictId": conflict_id, "winner": winner}))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("resolve {}", resp.status()));
    }
    let db = state.db.share();
    let conflict_id = conflict_id.to_string();
    let winner = winner.to_string();
    crate::blocking::run(move || {
        db.write(|c| {
            let (entity, entity_id, server): (String, String, String) = c.query_row(
                "SELECT entity, entity_id, server_payload FROM conflicts WHERE id=?1",
                [&conflict_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            if let Some(e) = finance_storage::Entity::parse(&entity) {
                if winner == "server" {
                    let row: Value = serde_json::from_str(&server)?;
                    if row.is_object() && row.get("id").is_some() {
                        dbm::write_row(c, e.table(), &row)?;
                    }
                }
                c.execute(
                    &format!("UPDATE {} SET local_dirty=0 WHERE id=?1", e.table()),
                    [&entity_id],
                )?;
            }
            c.execute(
                "UPDATE conflicts SET resolved_at=?1 WHERE id=?2",
                finance_storage::rusqlite::params![dbm::now_iso(), &conflict_id],
            )?;
            Ok(())
        })
        .map_err(|e| e.to_string())
    })
    .await
}

pub fn sync_status(db: &dbm::Db) -> Value {
    db.with_read_conn(|c| {
        let host = repos::setting_get(c, "host_url")?;
        let seq = repos::setting_get(c, "last_seq")?;
        let unresolved: i64 = c.query_row("SELECT COUNT(*) FROM conflicts WHERE resolved_at IS NULL", [], |r| r.get(0)).unwrap_or(0);
        let pending: i64 = c.query_row("SELECT COUNT(*) FROM outbox", [], |r| r.get(0))?;
        let devices: i64 = c.query_row("SELECT COUNT(*) FROM devices WHERE revoked_at IS NULL", [], |r| r.get(0)).unwrap_or(0);
        let last_sync_at = repos::setting_get(c, "last_sync_at")?;
        let last_error = LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let kind = if repos::setting_get(c, "sync_kind")?.as_deref() == Some("cloud") {
            "cloud"
        } else {
            "lan"
        };
        let reconcile = repos::setting_get(c, "sync_reconcile")?.as_deref() == Some("1");
        Ok(json!({"mode": db.mode().as_str(), "kind": kind, "reconcile": reconcile, "hostUrl": host, "lastSeq": seq, "pendingOps": pending, "pairedDevices": devices, "conflicts": unresolved, "lastError": last_error, "deviceId": db.device_id.as_str(), "lastSyncAt": last_sync_at}))
    }).unwrap_or(json!({}))
}

/// Where this device syncs to. The LAN host and the cloud server share the
/// same transport, so one variant covers both.
enum SyncTarget {
    LanHost,
}

fn sync_target(db: &dbm::Db) -> Option<SyncTarget> {
    db.is_client().then_some(SyncTarget::LanHost)
}

/// Manual "Sync now". On a host there is nothing to exchange (clients pull
/// from us) — returns {"mode":"host"} so the UI just refetches status. On a
/// client it drains push+pull until the host reports no more pages
/// (max 20 rounds ≈ 40k changes as a runaway guard).
pub async fn sync_now(state: &AppState) -> Result<Value, String> {
    match sync_target(&state.db) {
        None => Ok(json!({"mode": "host"})),
        Some(SyncTarget::LanHost) => {
            let mut total = SyncReport::default();
            for _ in 0..20 {
                let r = sync_once(state).await?;
                total.pushed += r.pushed;
                total.pulled += r.pulled;
                if !r.has_more {
                    break;
                }
            }
            Ok(json!({
                "mode": "client",
                "pushed": total.pushed,
                "pulled": total.pulled,
                "at": dbm::now_iso(),
            }))
        }
    }
}

/// Non-revoked paired devices, newest last — for the host settings page.
pub fn devices_list(db: &dbm::Db) -> Result<Vec<Value>, String> {
    db.with_read_conn(|c| {
        let mut st = c.prepare(
            "SELECT id, name, platform, paired_at, last_seen_at FROM devices WHERE revoked_at IS NULL ORDER BY paired_at",
        )?;
        let v = st
            .query_map([], |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?,
                    "platform": r.get::<_, String>(2)?, "pairedAt": r.get::<_, String>(3)?,
                    "lastSeenAt": r.get::<_, Option<String>>(4)?,
                }))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(v)
    })
    .map_err(|e| e.to_string())
}

/// Startup cleanup: resolves conflicts that carry no real change (mostly
/// stale exchange-rate noise from before idempotent push). Runs on every
/// device — clients keep their own copies of conflict rows from pulls.
/// Idempotent; failures are logged, never fatal.
pub fn prune_conflicts(state: &AppState) {
    let r = state.db.write(|c| dbm::prune_noop_conflicts(c));
    match r {
        Ok(0) => {}
        Ok(n) => crate::applog::append("sync.log", &format!("pruned {n} no-op conflicts")),
        Err(e) => crate::applog::append("sync.log", &format!("conflict prune failed: {e}")),
    }
    // Same startup pass: rows wedged dirty by the pre-fix payload leak would
    // be skipped by pull forever, so flags without any backing op/conflict
    // are cleared here. Idempotent; failures are logged, never fatal.
    let r = state.db.write(|c| dbm::heal_dirty_flags(c));
    match r {
        Ok(0) => {}
        Ok(n) => crate::applog::append("sync.log", &format!("healed {n} stuck dirty flags")),
        Err(e) => crate::applog::append("sync.log", &format!("dirty heal failed: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> finance_storage::rusqlite::Connection {
        let c = finance_storage::rusqlite::Connection::open_in_memory().unwrap();
        c.execute(
            "CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL)",
            [],
        )
        .unwrap();
        c
    }

    #[test]
    fn migrate_moves_token_and_deletes_row() {
        let c = conn();
        repos::setting_set(&c, "device_token", "secret-tok").unwrap();
        let saved = std::cell::RefCell::new(String::new());
        let moved = migrate_legacy_token(&c, |t| {
            *saved.borrow_mut() = t.to_string();
            Ok(())
        })
        .unwrap();
        assert!(moved);
        assert_eq!(*saved.borrow(), "secret-tok");
        assert_eq!(repos::setting_get(&c, "device_token").unwrap(), None);
    }

    #[test]
    fn migrate_keeps_row_when_save_fails() {
        let c = conn();
        repos::setting_set(&c, "device_token", "secret-tok").unwrap();
        let moved = migrate_legacy_token(&c, |_| Err("keyring down".into())).unwrap();
        assert!(!moved);
        assert_eq!(
            repos::setting_get(&c, "device_token").unwrap(),
            Some("secret-tok".into())
        );
    }

    #[test]
    fn migrate_noop_without_token() {
        let c = conn();
        let called = std::cell::Cell::new(false);
        let moved = migrate_legacy_token(&c, |_| {
            called.set(true);
            Ok(())
        })
        .unwrap();
        assert!(!moved);
        assert!(!called.get());
        // An empty value migrates nothing either.
        repos::setting_set(&c, "device_token", "").unwrap();
        assert!(!migrate_legacy_token(&c, |_| Ok(())).unwrap());
    }

    /// Regression for the hub-wiring bug: the report a command returns must
    /// reflect a pending request on the hub it was built from. (tauri::test's
    /// MockRuntime crashes the test binary on Windows — STATUS_ENTRYPOINT_NOT_FOUND
    /// — so the report itself is tested here without an AppHandle.)
    #[test]
    fn pairing_report_reflects_pending() {
        let hub = finance_api::PairingHub::new();
        let id = hub.new_request("u1", "dev", "test", "192.168.1.9".into());
        let report = crate::commands::pairing_report(Some(&hub));
        assert_eq!(report["requests"][0]["id"], id);
        assert_eq!(report["requests"][0]["name"], "dev");
        assert_eq!(report["requests"][0]["ip"], "192.168.1.9");
        assert_eq!(report["locked"], false);
        assert_eq!(report["failures"], 0);
        assert_eq!(
            crate::commands::pairing_report(None),
            json!({"requests": [], "locked": false, "failures": 0})
        );
    }

    #[test]
    fn lan_ipv4s_keeps_only_rfc1918() {
        use std::net::Ipv4Addr;
        let v4 = |a, b, c, d| Ipv4Addr::new(a, b, c, d);
        let got = lan_ipv4s(vec![
            v4(192, 168, 1, 5),
            v4(10, 0, 0, 1),
            v4(8, 8, 8, 8),     // public
            v4(127, 0, 0, 1),   // loopback
            v4(169, 254, 1, 1), // link-local
            v4(100, 64, 0, 1),  // CGNAT
            v4(0, 0, 0, 0),     // unspecified
            v4(192, 168, 1, 5), // duplicate
        ]);
        assert_eq!(got, vec![v4(10, 0, 0, 1), v4(192, 168, 1, 5)]);
    }

    /// The browse window is a fixed ~2.5 s scan — long enough that running it
    /// on the IPC thread froze the window; the command runs on spawn_blocking.
    /// This guards the total duration from growing unnoticed.
    #[test]
    fn discover_hosts_completes_within_browse_window() {
        let t = std::time::Instant::now();
        let _ = discover_hosts();
        assert!(t.elapsed() < Duration::from_secs(4));
    }

    /// End-to-end: a real finance_api server on loopback, a code in an
    /// in-memory db, and request_pairing polling until the hub decides.
    #[test]
    fn request_pairing_e2e() {
        tauri::async_runtime::block_on(async {
            finance_storage::secrets::install_key_store(|_| Ok(Some(vec![7u8; 32])), |_, _| Ok(()));
            let db = Arc::new(dbm::Db::open_memory(Some(&[7u8; 32])).unwrap());
            let hub = Arc::new(finance_api::PairingHub::new());
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let state = finance_api::ApiState {
                db: db.clone(),
                hub: hub.clone(),
            };
            tauri::async_runtime::spawn(async move {
                let _ = finance_api::serve(state, listener).await;
            });

            let exp = {
                let t: chrono::DateTime<chrono::Utc> =
                    (std::time::SystemTime::now() + Duration::from_secs(600)).into();
                t.to_rfc3339()
            };
            db.with_conn(|c| {
                c.execute(
                    "INSERT INTO users (id, name, created_at, updated_at) VALUES ('u1','Иван',?1,?1)",
                    [dbm::now_iso()],
                )?;
                c.execute(
                    "INSERT INTO device_pair_codes (code, user_id, expires_at) VALUES ('424242','u1',?1),('555555','u1',?1)",
                    [&exp],
                )?;
                Ok(())
            })
            .unwrap();

            let http = reqwest::Client::new();
            let host = format!("http://{addr}");

            // Approver: grants the request named dev-ok.
            {
                let hub = hub.clone();
                let db = db.clone();
                tauri::async_runtime::spawn(async move {
                    for _ in 0..200 {
                        if let Some(p) = hub.pending().iter().find(|p| p.name == "dev-ok") {
                            hub.decide(&db, &p.id, true).unwrap();
                            return;
                        }
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                });
            }
            let grant = request_pairing(
                &http,
                &host,
                "424242",
                "dev-ok",
                Duration::from_millis(100),
                Duration::from_secs(10),
            )
            .await
            .unwrap();
            assert_eq!(grant.user_id, "u1");
            let hash = {
                use sha2::Digest;
                sha2::Sha256::digest(grant.token.as_bytes())
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>()
            };
            let stored: String = db
                .with_conn(|c| {
                    Ok(c.query_row(
                        "SELECT token_hash FROM devices WHERE id=?1",
                        [&grant.device_id],
                        |r| r.get(0),
                    )?)
                })
                .unwrap();
            assert_eq!(stored, hash);

            // Denier: rejects the request named dev-no.
            {
                let hub = hub.clone();
                let db = db.clone();
                tauri::async_runtime::spawn(async move {
                    for _ in 0..200 {
                        if let Some(p) = hub.pending().iter().find(|p| p.name == "dev-no") {
                            hub.decide(&db, &p.id, false).unwrap();
                            return;
                        }
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                });
            }
            let err = request_pairing(
                &http,
                &host,
                "555555",
                "dev-no",
                Duration::from_millis(100),
                Duration::from_secs(10),
            )
            .await
            .unwrap_err();
            assert_eq!(err, "pair_denied");

            let err = request_pairing(
                &http,
                &host,
                "000000",
                "dev-x",
                Duration::from_millis(100),
                Duration::from_secs(10),
            )
            .await
            .unwrap_err();
            assert!(err.starts_with("bad_code:"), "{err}");
        });
    }

    fn conflict_conn() -> finance_storage::rusqlite::Connection {
        let c = finance_storage::rusqlite::Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE conflicts (id TEXT PRIMARY KEY, entity TEXT, entity_id TEXT,
              local_payload TEXT, server_payload TEXT, created_at TEXT, resolved_at TEXT);
             CREATE TABLE outbox (op_id TEXT PRIMARY KEY, entity_id TEXT);
             CREATE TABLE accounts (id TEXT PRIMARY KEY, local_dirty INTEGER DEFAULT 0);",
        )
        .unwrap();
        c
    }

    /// Stale host-side cleanup reaches the client: a conflict the host no
    /// longer reports is resolved, and the row it kept dirty is released so
    /// the next pull can overwrite it. An outbox op protects the row.
    #[test]
    fn mirror_resolves_missing_and_clears_dirty() {
        let c = conflict_conn();
        let ins = |id: &str, eid: &str| {
            c.execute(
                "INSERT INTO conflicts (id, entity, entity_id, local_payload, server_payload, created_at)
                 VALUES (?1,'accounts',?2,'{}','{}','t')",
                finance_storage::rusqlite::params![id, eid],
            )
            .unwrap();
        };
        ins("c-kept", "a1");
        ins("c-gone", "a2");
        ins("c-dirty", "a3");
        c.execute(
            "INSERT INTO accounts (id, local_dirty) VALUES ('a1',1),('a2',1),('a3',1)",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO outbox (op_id, entity_id) VALUES ('o1','a3')",
            [],
        )
        .unwrap();
        mirror_conflicts(
            &c,
            &json!([{"id":"c-kept","entity":"accounts","entityId":"a1","local":"{}","server":"{}"}]),
        )
        .unwrap();
        let resolved = |cid: &str| -> bool {
            c.query_row::<Option<String>, _, _>(
                "SELECT resolved_at FROM conflicts WHERE id=?1",
                [cid],
                |r| r.get(0),
            )
            .unwrap()
            .is_some()
        };
        let dirty = |aid: &str| -> i64 {
            c.query_row("SELECT local_dirty FROM accounts WHERE id=?1", [aid], |r| {
                r.get(0)
            })
            .unwrap_or(0)
        };
        assert!(!resolved("c-kept") && dirty("a1") == 1); // open, dirty untouched
        assert!(resolved("c-gone") && dirty("a2") == 0); // resolved, dirty released
        assert!(resolved("c-dirty") && dirty("a3") == 1); // resolved, outbox keeps dirty
    }

    // ---- apply_pull: epoch switch and reconcile (pure, conn-level) ----

    fn pull_db() -> dbm::Db {
        dbm::Db::open_memory(Some(&[9u8; 32])).unwrap()
    }

    /// Server-shaped camelCase row of the pull page.
    fn account_row(id: &str, name: &str, version: i64) -> Value {
        json!({
            "id": id, "name": name, "kind": "cash", "currency": "BYN",
            "color": "#059669", "includeInTotal": 1, "archived": 0, "sort": 0,
            "version": version, "createdAt": "2026-01-01T00:00:00", "updatedAt": "2026-01-01T00:00:00",
            "updatedByDevice": "srv", "deletedAt": null, "seq": 1, "localDirty": 0
        })
    }

    fn add_account(c: &finance_storage::rusqlite::Connection, id: &str, version: i64, dirty: i64) {
        c.execute(
            "INSERT INTO accounts (id, name, currency, created_at, updated_at, version, local_dirty)
             VALUES (?1, ?2, 'BYN', '2026-01-01T00:00:00', '2026-01-01T00:00:00', ?3, ?4)",
            finance_storage::rusqlite::params![id, format!("local-{id}"), version, dirty],
        )
        .unwrap();
    }

    fn pull_page(rows: Vec<Value>, max_seq: i64, has_more: bool) -> Value {
        let changes: Vec<Value> = rows
            .into_iter()
            .map(|r| {
                json!({"seq": 1, "entity": "accounts", "id": r["id"], "op": "upsert", "row": r})
            })
            .collect();
        json!({"changes": changes, "conflicts": [], "maxSeq": max_seq, "hasMore": has_more})
    }

    fn table_exists(c: &finance_storage::rusqlite::Connection, name: &str) -> bool {
        c.query_row::<i64, _, _>(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
            [name],
            |r| r.get(0),
        )
        .unwrap()
            == 1
    }

    #[test]
    fn epoch_change_restarts_from_zero_with_reconcile() {
        let db = pull_db();
        db.write(|c| {
            repos::setting_set(c, "sync_epoch", "e1")?;
            repos::setting_set(c, "last_seq", "40")?;
            let body = pull_page(vec![account_row("a1", "srv-a1", 2)], 44, false);
            let r = apply_pull(c, &body, Some("e2"), 40)?;
            assert!(matches!(r, Applied::Restart));
            assert_eq!(repos::setting_get(c, "sync_epoch")?.as_deref(), Some("e2"));
            assert_eq!(repos::setting_get(c, "last_seq")?.as_deref(), Some("0"));
            assert_eq!(
                repos::setting_get(c, "sync_reconcile")?.as_deref(),
                Some("1")
            );
            let n: i64 = c.query_row("SELECT COUNT(*) FROM accounts", [], |r| r.get(0))?;
            assert_eq!(n, 0, "page rows not written on restart");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn first_epoch_is_just_stored() {
        let db = pull_db();
        db.write(|c| {
            let body = pull_page(vec![account_row("a1", "srv-a1", 2)], 44, false);
            let r = apply_pull(c, &body, Some("e1"), 40)?;
            assert!(matches!(r, Applied::Done));
            assert_eq!(repos::setting_get(c, "sync_epoch")?.as_deref(), Some("e1"));
            assert_eq!(repos::setting_get(c, "last_seq")?.as_deref(), Some("44"));
            let n: i64 = c.query_row("SELECT COUNT(*) FROM accounts", [], |r| r.get(0))?;
            assert_eq!(n, 1, "page applied normally");
            assert_eq!(repos::setting_get(c, "sync_reconcile")?, None);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn pull_payload_cannot_infect_local_dirty() {
        // Regression for the wedged-convergence bug: a row pushed while dirty
        // used to carry localDirty onto the server, and every replica pulling
        // the echo marked its copy dirty — after which pull skipped the row
        // forever and the devices never converged again.
        let db = pull_db();
        db.write(|c| {
            let mut infected = account_row("a1", "srv-a1", 2);
            infected["localDirty"] = json!(1);
            let body = pull_page(vec![infected], 7, false);
            let r = apply_pull(c, &body, None, 0)?;
            assert!(matches!(r, Applied::Done));
            let dirty: i64 =
                c.query_row("SELECT local_dirty FROM accounts WHERE id='a1'", [], |r| {
                    r.get(0)
                })?;
            assert_eq!(dirty, 0, "pulled rows never land dirty");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn pulled_update_overwrites_clean_local_echo() {
        // The convergence path the bug broke: local row pushed and cleaned,
        // server then advances the version — the next pull must apply it even
        // when the payload still carries a stray localDirty (old senders).
        let db = pull_db();
        db.write(|c| {
            add_account(c, "a1", 2, 0);
            let mut newer = account_row("a1", "srv-renamed", 3);
            newer["localDirty"] = json!(1);
            let body = pull_page(vec![newer], 8, false);
            let r = apply_pull(c, &body, None, 7)?;
            assert!(matches!(r, Applied::Done));
            let (v, name, dirty): (i64, String, i64) = c.query_row(
                "SELECT version, name, local_dirty FROM accounts WHERE id='a1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            assert_eq!(v, 3);
            assert_eq!(name, "srv-renamed");
            assert_eq!(dirty, 0);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn lan_host_without_epoch_header_changes_nothing() {
        let db = pull_db();
        db.write(|c| {
            let body = pull_page(vec![account_row("a1", "srv-a1", 2)], 7, false);
            let r = apply_pull(c, &body, None, 3)?;
            assert!(matches!(r, Applied::Done));
            assert_eq!(repos::setting_get(c, "sync_epoch")?, None);
            assert_eq!(repos::setting_get(c, "last_seq")?.as_deref(), Some("7"));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn reconcile_keeps_newer_local_and_pushes_missing() {
        let db = pull_db();
        db.write(|c| {
            repos::setting_set(c, "sync_epoch", "e2")?;
            repos::setting_set(c, "sync_reconcile", "1")?;
            add_account(c, "a", 5, 0);
            add_account(c, "b", 2, 0);
            add_account(c, "c", 1, 0);
            let body = pull_page(
                vec![account_row("a", "srv-a", 3), account_row("b", "srv-b", 4)],
                10,
                false,
            );
            let r = apply_pull(c, &body, Some("e2"), 0)?;
            assert!(matches!(r, Applied::Done));

            // A: local newer — untouched, queued with the server base version.
            let (av, an): (i64, String) =
                c.query_row("SELECT version, name FROM accounts WHERE id='a'", [], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?;
            assert_eq!((av, an.as_str()), (5, "local-a"));
            let base: Option<i64> = c.query_row(
                "SELECT base_version FROM outbox WHERE entity_id='a'",
                [],
                |r| r.get(0),
            )?;
            assert_eq!(base, Some(3));

            // B: server newer — overwritten.
            let (bv, bn): (i64, String) =
                c.query_row("SELECT version, name FROM accounts WHERE id='b'", [], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?;
            assert_eq!((bv, bn.as_str()), (4, "srv-b"));

            // C: missing on the server — queued without a base version.
            let base_c: Option<i64> = c.query_row(
                "SELECT base_version FROM outbox WHERE entity_id='c'",
                [],
                |r| r.get(0),
            )?;
            assert_eq!(base_c, None);

            assert!(!table_exists(c, "sync_seen"), "sweep drops sync_seen");
            assert_eq!(repos::setting_get(c, "sync_reconcile")?, None);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn reconcile_waits_for_last_page() {
        let db = pull_db();
        db.write(|c| {
            repos::setting_set(c, "sync_epoch", "e2")?;
            repos::setting_set(c, "sync_reconcile", "1")?;
            add_account(c, "c", 1, 0);
            let body = pull_page(vec![account_row("a", "srv-a", 3)], 10, true);
            let r = apply_pull(c, &body, Some("e2"), 0)?;
            assert!(matches!(r, Applied::Done));
            let n: i64 = c.query_row("SELECT COUNT(*) FROM outbox", [], |r| r.get(0))?;
            assert_eq!(n, 0, "nothing re-queued before the last page");
            assert!(table_exists(c, "sync_seen"), "sync_seen survives paging");
            assert_eq!(
                repos::setting_get(c, "sync_reconcile")?.as_deref(),
                Some("1")
            );
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn next_delay_ok_resets_err_grows() {
        let ok = Ok(SyncReport::default());
        assert_eq!(next_delay(&ok, Duration::from_secs(60)), (IDLE, IDLE));
        let busy = Ok(SyncReport {
            has_more: true,
            ..SyncReport::default()
        });
        assert_eq!(
            next_delay(&busy, Duration::from_secs(60)),
            (Duration::ZERO, IDLE)
        );
        let err: Result<SyncReport, String> = Err("x".into());
        assert_eq!(
            next_delay(&err, Duration::from_secs(60)),
            (Duration::from_secs(60), MAX_BACKOFF)
        );
        assert_eq!(next_delay(&err, MAX_BACKOFF), (MAX_BACKOFF, MAX_BACKOFF));
    }

    #[test]
    fn sync_error_to_json() {
        let v = SyncError::Unreachable("timed out".into()).to_json();
        assert_eq!(v["code"], "host_unreachable");
        assert_eq!(v["message"], "timed out");
        assert!(v["at"].is_string());
        let v = SyncError::Schema {
            code: "client_outdated".into(),
            host: json!(7),
            client: json!(6),
        }
        .to_json();
        assert_eq!(v["code"], "client_outdated");
        assert_eq!(v["hostSchema"], 7);
        assert_eq!(v["clientSchema"], 6);
        assert_eq!(SyncError::Http(502).code(), "host_error");
        assert_eq!(SyncError::Unauthorized.code(), "unauthorized");
        assert_eq!(SyncError::Other("x".into()).code(), "error");
    }
}
