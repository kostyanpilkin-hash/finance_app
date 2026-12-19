//! NBRB rate fetching and storage — shared by commands, the bot and the
//! scheduler. Lives outside the command layer so non-UI callers don't reach
//! into `commands.rs`.

use finance_storage::repos;
use serde_json::{json, Value};

use crate::{blocking::run, Engine};

/// Account currencies of this db plus USD, EUR, RUB.
pub async fn currencies(state: &Engine) -> Result<Vec<String>, String> {
    let db = state.db.share();
    run(move || {
        db.with_read_conn(|c| {
            let mut stmt = c.prepare_cached(
                "SELECT DISTINCT currency FROM accounts WHERE deleted_at IS NULL",
            )?;
            let mut v: Vec<String> = stmt
                .query_map([], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            for c in ["USD", "EUR", "RUB"] {
                if !v.iter().any(|x| x == c) {
                    v.push(c.into());
                }
            }
            Ok(v)
        })
        .map_err(|e| e.to_string())
    })
    .await
}

/// One NBRB request per currency, in parallel; failures are skipped.
/// Each entry is (currency, per-unit scaled, date).
pub async fn fetch_latest(
    http: &reqwest::Client,
    currencies: &[String],
) -> Vec<(String, i64, String)> {
    let mut fetches = Vec::new();
    for cur in currencies {
        let cur = cur.clone();
        let http = http.clone();
        fetches.push(tokio::spawn(async move {
            let url = format!("https://api.nbrb.by/exrates/rates/{cur}?parammode=2");
            let resp = http
                .get(&url)
                .timeout(std::time::Duration::from_secs(15))
                .send()
                .await
                .map_err(|e| e.to_string())?;
            let rate = resp
                .json::<finance_storage::nbrb::NbrbRate>()
                .await
                .map_err(|e| e.to_string())?;
            Ok::<_, String>((
                cur,
                finance_storage::nbrb::per_unit_scaled(&rate),
                finance_storage::nbrb::date_of(&rate).to_string(),
            ))
        }));
    }
    let mut fetched = Vec::new();
    for f in fetches {
        if let Ok(Ok(v)) = f.await {
            fetched.push(v);
        }
    }
    fetched
}

/// Stores fetched rates in one transaction.
pub async fn store(state: &Engine, fetched: &[(String, i64, String)]) -> Result<(), String> {
    // Writes still serialize on the single write conn.
    let db = state.db.share();
    let fetched2 = fetched.to_vec();
    run(move || {
        db.write(|c| {
            for (cur, scaled, date) in &fetched2 {
                repos::rate_upsert(c, &db, date, cur, *scaled, 1)?;
            }
            Ok(())
        })
        .map_err(|e| e.to_string())
    })
    .await
}

/// Fetches NBRB rates for account currencies plus USD/EUR (used by the UI,
/// scheduler and bot). Currencies are fetched in parallel on the shared client;
/// unknown ones are skipped.
pub async fn refresh(state: &Engine) -> Result<Value, String> {
    let currencies = currencies(state).await?;
    let fetched = fetch_latest(&state.http, &currencies).await;
    store(state, &fetched).await?;
    let updated: Vec<String> = fetched.iter().map(|f| f.0.clone()).collect();
    let fetched_set: std::collections::HashSet<&String> = fetched.iter().map(|f| &f.0).collect();
    let skipped: Vec<String> = currencies
        .iter()
        .filter(|c| !fetched_set.contains(*c))
        .cloned()
        .collect();
    Ok(json!({"updated": updated, "skipped": skipped}))
}

/// Fetches and stores the NBRB rate for `currency` on `date` when it is not in
/// the table yet. Past dates only — future dates and BYN are a no-op; fetch
/// errors are silently ignored so the caller can fall back to the latest rate.
pub async fn ensure(state: &Engine, currency: &str, date: &str) -> Result<(), String> {
    if currency.eq_ignore_ascii_case("BYN") || date.is_empty() {
        return Ok(());
    }
    let cur = currency.to_uppercase();
    let today = state.db.zone.today().to_string();
    if date > today.as_str() {
        return Ok(());
    }
    let db = state.db.share();
    let cc = cur.clone();
    let dd = date.to_string();
    let have = run(move || {
        db.with_read_conn(|c| repos::has_rate_on(c, &cc, &dd))
            .map_err(|e| e.to_string())
    })
    .await?;
    if have {
        return Ok(());
    }
    if cfg!(test) {
        return Ok(());
    }
    let url = format!("https://api.nbrb.by/exrates/rates/{cur}?parammode=2&ondate={date}");
    let Ok(resp) = state
        .http
        .get(&url)
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
    else {
        return Ok(());
    };
    let Ok(rate) = resp.json::<finance_storage::nbrb::NbrbRate>().await else {
        return Ok(());
    };
    let scaled = finance_storage::nbrb::per_unit_scaled(&rate);
    if scaled <= 0 {
        return Ok(());
    }
    let stored_date = finance_storage::nbrb::date_of(&rate).to_string();
    let db = state.db.share();
    run(move || {
        db.write(|c| repos::rate_upsert(c, &db, &stored_date, &cur, scaled, 1))
            .map_err(|e| e.to_string())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_writes_rates_without_network() {
        let e = crate::Engine {
            db: finance_storage::db::Db::open_memory(Some(&[7; 32])).unwrap(),
            http: reqwest::Client::new(),
        };
        crate::block_on(store(&e, &[("USD".into(), 3_250_000, "2026-12-01".into())])).unwrap();
        let latest =
            e.db.with_read_conn(finance_storage::repos::rates_latest)
                .unwrap();
        assert_eq!(latest.len(), 1);
        assert_eq!(latest[0]["currency"], "USD");
    }
}
