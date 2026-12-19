//! Tauri-free services shared by the desktop app and the sync host:
//! the Telegram bot, NBRB/BSB exchange rates and FX suggestions.

pub mod bot;
pub mod fx;
pub mod rates;

mod blocking;

use std::sync::OnceLock;

use finance_storage::db::Db;

/// What the services need from their host process.
pub struct Engine {
    /// Shared handle to the database (see `Db::share`).
    pub db: Db,
    pub http: reqwest::Client,
}

type LogSink = Box<dyn Fn(&str, &str) + Send + Sync>;
static LOG_SINK: OnceLock<LogSink> = OnceLock::new();

/// Where text logs go: (file name, message). Installed once per process.
pub fn install_log_sink(f: impl Fn(&str, &str) + Send + Sync + 'static) {
    let _ = LOG_SINK.set(Box::new(f));
}

pub(crate) fn applog(file: &str, message: &str) {
    if let Some(f) = LOG_SINK.get() {
        f(file, message);
    }
}

#[cfg(test)]
pub(crate) fn block_on<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(f)
}
