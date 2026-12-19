//! Desktop glue for the shared Telegram bot (finance-engine): the token lives
//! in the OS keyring, polling runs on the Tauri runtime, the UI gets status.

use serde_json::Value;
use tauri::{AppHandle, Manager};

use crate::state::AppState;

pub fn save_token(token: &str) -> Result<(), String> {
    crate::keystore::write(crate::keystore::BOT_TOKEN, token.as_bytes())
}

fn read_token() -> Option<String> {
    crate::keystore::read_string(crate::keystore::BOT_TOKEN)
}

pub fn delete_token() {
    crate::keystore::delete(crate::keystore::BOT_TOKEN);
}

pub fn start_polling(app: AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let engine = state.engine.clone();
    tauri::async_runtime::spawn(finance_engine::bot::run_polling(engine, read_token));
}

pub async fn tg_connect(state: &AppState, token: String) -> Result<(String, String), String> {
    let token = token.trim().to_string();
    let (username, id) = finance_engine::bot::check_token(&state.engine.http, &token).await?;
    save_token(&token)?;
    let db = state.db.share();
    let name = username.clone();
    crate::blocking::run(move || finance_engine::bot::tg_enable(&db, &name)).await?;
    Ok((username, id))
}

pub fn tg_pair_code(db: &finance_storage::db::Db, user_id: &str) -> Result<String, String> {
    finance_engine::bot::tg_pair_code(db, user_id)
}

pub fn tg_status(db: &finance_storage::db::Db) -> Value {
    let mut v = finance_engine::bot::tg_status(db);
    v["logPath"] = crate::applog::path("bot.log")
        .map(|p| p.to_string_lossy().into_owned())
        .into();
    v
}

pub fn tg_disconnect(db: &finance_storage::db::Db) -> Result<(), String> {
    delete_token();
    finance_engine::bot::tg_disconnect(db)
}

/// Minute tick of scheduled bot notifications.
pub async fn notify_tick(state: &AppState) {
    let Some(token) = read_token() else {
        return;
    };
    let tg = finance_engine::bot::Tg {
        http: state.engine.http.clone(),
        token,
    };
    finance_engine::bot::notify::tick(&state.engine, &tg).await;
}
