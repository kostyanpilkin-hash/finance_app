//! Card-based bot UI: one active inline card per chat. Callbacks edit the card in
//! place; typed input and commands move a fresh card to the bottom of the chat.

use super::report;
use super::text::*;
use super::*;
use serde::Serialize;

/// Bump to resend the persistent reply keyboard to every chat.
const KEYBOARD_VERSION: u32 = 2;
const PAGE: usize = 10;
/// Currencies offered at the currency step (the account currency always comes first).
const ENTRY_CURRENCIES: [&str; 4] = ["BYN", "USD", "EUR", "RUB"];

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
enum Step {
    #[default]
    Menu,
    Amount,
    Account,
    Currency,
    ConvAmount,
    Category,
    Spender,
    ToAccount,
    ToAmount,
    Date,
    CustomDate,
    Time,
    Comment,
    Photo,
    Review,
    Edit,
    Cancel,
    Summary,
    Balance,
    Rates,
    Goals,
    Goal,
    GoalInput,
    History,
    HistDate,
    HistCustom,
    TxView,
    TxDelete,
    Help,
    Undo,
    Settings,
    Done,
}

fn is_entry(step: Step) -> bool {
    use Step::*;
    matches!(
        step,
        Amount
            | Account
            | Currency
            | ConvAmount
            | Category
            | Spender
            | ToAccount
            | ToAmount
            | Date
            | CustomDate
            | Time
            | Comment
            | Photo
            | Review
            | Edit
    )
}

/// A bank-rate suggestion for the current amount step.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
struct FxCache {
    amount: i64,
    currency: String,
    /// Rate kind applied (`bsb_app|bsb_card|nbrb`).
    kind: String,
    /// The same amount at the NBRB rate, when the main one is a BSB rate.
    nbrb: Option<i64>,
    /// Shown for reference only (RUB income) — no fill button.
    reference: bool,
    /// BSB was asked for but NBRB was used.
    fallback: bool,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(default)]
struct Draft {
    step: Step,
    previous: Step,
    editing: bool,
    existing: bool,
    id: String,
    revision: u64,
    message_id: i64,
    kind: String,
    /// Amount as entered (in `currency`, or the account currency when None).
    amount: i64,
    account: String,
    /// Entry currency when it differs from the account currency.
    currency: Option<String>,
    /// Amount in the account currency for a foreign-currency entry.
    converted: Option<i64>,
    destination: Option<String>,
    credited: Option<i64>,
    /// Rate suggestion for the ConvAmount / ToAmount step (computed before render).
    fx: Option<FxCache>,
    /// Which rate filled `converted` / `credited` (`bsb_app|bsb_card|nbrb|manual`).
    rate_source: Option<String>,
    category: Option<String>,
    /// User the entry belongs to (defaults to the linked bot user).
    spender: Option<String>,
    /// Whether to ask whose entry it is (per-user bot setting, default on).
    ask_owner: bool,
    date: String,
    time: String,
    dated: bool,
    comment: String,
    photo: Option<String>,
    has_receipt: bool,
    page: usize,
    notice: String,
    undo_id: Option<String>,
    period: String,
    goal: Option<String>,
    goal_op: String,
    /// ISO date restricting the history list ("" = latest entries).
    filter_date: String,
    tx: Option<String>,
    pending: String,
    keyboard: u32,
    /// Text of the card on screen, kept to take its buttons off when retired.
    card: String,
    /// Look this user chose (buttons inside the message) and the look the card on screen was sent in.
    rich: bool,
    card_rich: bool,
}

fn now_hm() -> String {
    super::zone().now().format("%H:%M").to_string()
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            step: Step::Menu,
            previous: Step::Menu,
            editing: false,
            existing: false,
            id: finance_storage::db::new_id(),
            revision: 0,
            message_id: 0,
            kind: "expense".into(),
            amount: 0,
            account: String::new(),
            currency: None,
            converted: None,
            destination: None,
            credited: None,
            fx: None,
            rate_source: None,
            category: None,
            spender: None,
            ask_owner: true,
            date: report::today().to_string(),
            time: now_hm(),
            dated: false,
            comment: String::new(),
            photo: None,
            has_receipt: false,
            page: 0,
            notice: String::new(),
            undo_id: None,
            period: String::new(),
            goal: None,
            goal_op: String::new(),
            filter_date: String::new(),
            tx: None,
            pending: String::new(),
            keyboard: 0,
            card: String::new(),
            rich: true,
            card_rich: true,
        }
    }
}

impl Draft {
    /// A clean draft that keeps the card identity and keyboard state.
    fn fresh(&self) -> Draft {
        Draft {
            message_id: self.message_id,
            revision: self.revision,
            keyboard: self.keyboard,
            card: self.card.clone(),
            rich: self.rich,
            card_rich: self.card_rich,
            ask_owner: self.ask_owner,
            ..Draft::default()
        }
    }
}

fn load(state: &Engine, chat: i64) -> Result<Draft, String> {
    state
        .db
        .with_read_conn(|c| {
            use finance_storage::rusqlite::OptionalExtension;
            let raw: Option<String> = c
                .query_row(
                    "SELECT state_json FROM tg_sessions WHERE chat_id=?1",
                    [chat],
                    |r| r.get(0),
                )
                .optional()?;
            Ok(raw
                .and_then(|s| serde_json::from_str::<Draft>(&s).ok())
                .unwrap_or_default())
        })
        .map_err(|_| "session read failed".into())
}

fn store(state: &Engine, chat: i64, draft: &Draft) -> Result<(), String> {
    let raw = serde_json::to_string(draft).map_err(|_| "session encoding failed")?;
    state.db.with_conn(|c| {
        c.execute("INSERT OR REPLACE INTO tg_sessions (chat_id,state_json,updated_at) VALUES (?1,?2,?3)", finance_storage::rusqlite::params![chat, raw, now_iso()])?;
        Ok(())
    }).map_err(|_| "session write failed".into())
}

/// Non-deleted rows of any entity (not every table has a `sort` column).
fn rows(state: &Engine, entity: Entity) -> Result<Vec<Value>, String> {
    state
        .db
        .with_read_conn(|c| repos::list_rows(c, entity, true))
        .map(|v| v.into_iter().filter(|r| r["deletedAt"].is_null()).collect())
        .map_err(|_| "lookup failed".into())
}

fn find(state: &Engine, entity: Entity, id: &str) -> Result<Option<Value>, String> {
    Ok(rows(state, entity)?.into_iter().find(|r| r["id"] == id))
}

fn active(r: &Value) -> bool {
    r["archived"].as_i64().unwrap_or(0) == 0
}

/// Active account used for writes.
fn account(state: &Engine, id: &str) -> Result<Value, String> {
    find(state, Entity::Accounts, id)?
        .filter(active)
        .ok_or_else(|| "account unavailable".into())
}

fn account_label(row: &Value) -> String {
    let last4 = row["last4"]
        .as_str()
        .map(|l| format!(" ·{l}"))
        .unwrap_or_default();
    format!(
        "{} {}{last4} ({})",
        account_emoji(row["kind"].as_str().unwrap_or("")),
        row["name"].as_str().unwrap_or("—"),
        row["currency"].as_str().unwrap_or("")
    )
}

fn category_label(row: &Value) -> String {
    format!(
        "{} {}",
        category_emoji(row["icon"].as_str().unwrap_or("")),
        row["name"].as_str().unwrap_or("—")
    )
}

fn user_name(state: &Engine, id: Option<&str>) -> String {
    id.and_then(|id| find(state, Entity::Users, id).ok().flatten())
        .and_then(|u| u["name"].as_str().map(str::to_string))
        .unwrap_or_default()
}

/// Text key for the owner label by entry kind: spent / received / whose.
fn whose_key(kind: &str) -> &'static str {
    match kind {
        "income" => "received_by",
        "transfer" => "whose_op",
        _ => "spent_by",
    }
}

/// Category ids used most often for this kind during the last 90 days.
fn favourites(state: &Engine, kind: &str) -> Result<Vec<String>, String> {
    let since = (report::today() - chrono::Duration::days(90)).to_string();
    state
        .db
        .with_read_conn(|c| {
            let mut st = c.prepare(
                "SELECT category_id FROM transactions WHERE deleted_at IS NULL AND kind=?1
                 AND category_id IS NOT NULL AND occurred_at >= ?2
                 GROUP BY category_id ORDER BY COUNT(*) DESC, MAX(occurred_at) DESC LIMIT 4",
            )?;
            let v = st
                .query_map(finance_storage::rusqlite::params![kind, since], |r| {
                    r.get(0)
                })?
                .collect::<Result<Vec<String>, _>>()?;
            Ok(v)
        })
        .map_err(|_| "favourites failed".into())
}

fn choices(state: &Engine, d: &Draft) -> Result<Vec<Value>, String> {
    let mut values: Vec<Value> = match d.step {
        Step::Category => {
            let mut all: Vec<Value> = rows(state, Entity::Categories)?
                .into_iter()
                .filter(|r| r["kind"] == d.kind && active(r))
                .collect();
            all.sort_by_key(|r| r["sort"].as_i64().unwrap_or(0));
            let favs = favourites(state, &d.kind)?;
            let mut out: Vec<Value> = favs
                .iter()
                .filter_map(|id| all.iter().find(|r| r["id"] == *id).cloned())
                .map(|mut r| {
                    r["fav"] = true.into();
                    r
                })
                .collect();
            out.extend(
                all.into_iter()
                    .filter(|r| !favs.iter().any(|f| r["id"] == *f)),
            );
            return Ok(out);
        }
        Step::Goals => rows(state, Entity::Goals)?
            .into_iter()
            .filter(active)
            .collect(),
        Step::Spender => rows(state, Entity::Users)?.into_iter().collect(),
        Step::History => {
            let day = (!d.filter_date.is_empty()).then(|| d.filter_date.clone());
            return state
                .db
                .with_read_conn(|c| {
                    repos::transaction_list(
                        c,
                        &repos::TransactionFilter {
                            from: day.clone(),
                            to: day,
                            limit: Some(50),
                            ..Default::default()
                        },
                    )
                })
                .map_err(|_| "history failed".into());
        }
        _ => rows(state, Entity::Accounts)?
            .into_iter()
            .filter(|r| active(r) && (d.step != Step::ToAccount || r["id"] != d.account))
            .collect(),
    };
    values.sort_by_key(|r| r["sort"].as_i64().unwrap_or(0));
    Ok(values)
}

fn button(d: &Draft, lang: &str, key: &str, action: &str) -> Btn {
    Btn::new(tr(lang, key), format!("{}:{action}", d.revision))
}

fn back_step(d: &Draft) -> Step {
    use Step::*;
    match d.step {
        Account => Amount,
        Currency | ToAccount => Account,
        ConvAmount => Currency,
        Category if d.kind == "transfer" => Account,
        Category if d.currency.is_some() => ConvAmount,
        Category => Currency,
        ToAmount => ToAccount,
        Date if d.ask_owner => Spender,
        Date if d.kind == "transfer" => {
            if d.credited.is_some() {
                ToAmount
            } else {
                ToAccount
            }
        }
        Date => Category,
        Spender if d.kind == "transfer" => {
            if d.credited.is_some() {
                ToAmount
            } else {
                ToAccount
            }
        }
        Spender => Category,
        CustomDate | Time => Date,
        Comment => Time,
        Photo => Comment,
        Review if d.existing => Edit,
        Review => Photo,
        Edit if d.existing => TxView,
        Edit => Review,
        Cancel => d.previous,
        Goal => Goals,
        GoalInput => Goal,
        HistDate => History,
        HistCustom => HistDate,
        TxView => History,
        TxDelete => TxView,
        _ => Menu,
    }
}

fn advance(d: &mut Draft, step: Step) {
    d.step = if d.editing {
        d.editing = false;
        Step::Review
    } else {
        step
    };
    d.page = 0;
}

/// Move forward to the owner step, or straight to the date when the user
/// turned the question off (the entry then stays with the author).
fn advance_owner(d: &mut Draft) {
    advance(
        d,
        if d.ask_owner {
            Step::Spender
        } else {
            Step::Date
        },
    );
}

/// Total wizard steps: the owner step drops out when the question is off.
fn total_steps(d: &Draft) -> i64 {
    if d.ask_owner {
        10
    } else {
        9
    }
}

fn step_number(d: &Draft) -> i64 {
    use Step::*;
    // The owner step sits before the date; when it is switched off, the
    // following steps move up by one so the counter has no gap.
    let shift = i64::from(!d.ask_owner);
    match d.step {
        Amount => 1,
        Account => 2,
        Currency | ConvAmount => 3,
        Category | ToAccount | ToAmount => 4,
        Spender => 5,
        Date | CustomDate => 6 - shift,
        Time => 7 - shift,
        Comment => 8 - shift,
        Photo => 9 - shift,
        _ => total_steps(d),
    }
}

fn account_currency(state: &Engine, d: &Draft) -> Result<String, String> {
    if d.account.is_empty() {
        return Ok(String::new());
    }
    Ok(find(state, Entity::Accounts, &d.account)?
        .and_then(|a| a["currency"].as_str().map(str::to_string))
        .unwrap_or_default())
}

/// Before rendering: on the ConvAmount / ToAmount steps asks `fx::suggest`
/// (rate by rule, plus the NBRB alternative) and caches it in the draft; on
/// the rates screen warms the BSB quote cache `rates_text` reads.
async fn prepare_fx(state: &Engine, d: &mut Draft) {
    use finance_storage::core::fx::{Mode, RateKind};
    if d.step == Step::Rates {
        let _ = crate::fx::overview(state).await;
    }
    let (entered, to) = match d.step {
        Step::ConvAmount => (d.currency.clone(), None),
        Step::ToAmount => (None, d.destination.clone()),
        _ => {
            d.fx = None;
            return;
        }
    };
    let req = crate::fx::SuggestReq {
        kind: d.kind.clone(),
        account_id: d.account.clone(),
        to_account_id: to,
        entered_currency: entered,
        amount_minor: d.amount,
        occurred_at: format!("{}T{}:00", d.date, d.time),
        rate_kind: None,
    };
    let main = crate::fx::suggest(state, req.clone()).await.ok().flatten();
    let nbrb = match &main {
        Some(m) if m.rate_kind != RateKind::Nbrb && m.mode == Mode::Fill => {
            let alt = crate::fx::SuggestReq {
                rate_kind: Some(RateKind::Nbrb),
                ..req
            };
            crate::fx::suggest(state, alt)
                .await
                .ok()
                .flatten()
                .map(|s| s.amount_minor)
                .filter(|n| *n != m.amount_minor)
        }
        _ => None,
    };
    d.fx = main.map(|m| FxCache {
        amount: m.amount_minor,
        currency: m.currency,
        kind: m.rate_kind.as_str().into(),
        nbrb,
        reference: m.mode == Mode::Reference,
        fallback: m.fallback,
    });
}

/// Suggestion text and buttons for the ConvAmount ("conv") / ToAmount ("credit") step.
fn fx_view(d: &Draft, l: &str, text: &mut String, keys: &mut Vec<Vec<Btn>>) {
    let Some(fx) = &d.fx else {
        return;
    };
    let prefix = if d.step == Step::ToAmount {
        "credit"
    } else {
        "conv"
    };
    let label = tr(l, &format!("rate_{}", fx.kind));
    let amount = money(fx.amount, &fx.currency);
    if fx.reference {
        text.push_str(&format!(
            "\n{}: ≈ {amount} · {label}",
            tr(l, "for_reference")
        ));
        return;
    }
    keys.push(vec![Btn::new(
        format!("≈ {amount} · {label}"),
        format!("{}:{prefix}:rate", d.revision),
    )]);
    if let Some(n) = fx.nbrb {
        keys.push(vec![Btn::new(
            format!("{}: {}", tr(l, "by_nbrb"), money(n, &fx.currency)),
            format!("{}:{prefix}:nbrb", d.revision),
        )]);
    }
    if fx.fallback {
        text.push_str(&format!("\n<i>{}</i>", tr(l, "bsb_unavailable")));
    }
}

/// Amount and rate source for a pressed suggestion button.
fn fx_pick(d: &Draft, which: &str) -> Option<(i64, String)> {
    let fx = d.fx.as_ref().filter(|f| !f.reference)?;
    match which {
        "rate" => Some((fx.amount, fx.kind.clone())),
        "nbrb" => fx.nbrb.map(|n| (n, "nbrb".to_string())),
        _ => None,
    }
}

/// Field lines of the entry card.
fn entry_lines(state: &Engine, d: &Draft, lang: &str) -> Result<String, String> {
    let mut lines = Vec::new();
    let acc = if d.account.is_empty() {
        None
    } else {
        find(state, Entity::Accounts, &d.account)?
    };
    let cur = acc
        .as_ref()
        .and_then(|a| a["currency"].as_str())
        .unwrap_or("")
        .to_string();
    if d.amount > 0 {
        lines.push(format!(
            "{}: <b>{}</b>",
            tr(lang, "amount"),
            signed(&d.kind, d.amount, d.currency.as_deref().unwrap_or(&cur))
        ));
    }
    if let Some(a) = &acc {
        lines.push(format!(
            "{}: {}",
            tr(lang, "account"),
            escape(&account_label(a))
        ));
    }
    if let (Some(_), Some(n)) = (&d.currency, d.converted) {
        lines.push(format!("{}: {}", tr(lang, "on_account"), money(n, &cur)));
    }
    if let Some(id) = &d.destination {
        if let Some(a) = find(state, Entity::Accounts, id)? {
            lines.push(format!(
                "{}: {}",
                tr(lang, "destination"),
                escape(&account_label(&a))
            ));
            if let Some(n) = d.credited {
                lines.push(format!(
                    "{}: {}",
                    tr(lang, "credited"),
                    money(n, a["currency"].as_str().unwrap_or(""))
                ));
            }
        }
    }
    if let Some(id) = &d.category {
        let name = find(state, Entity::Categories, id)?
            .map(|r| category_label(&r))
            .unwrap_or_else(|| "—".into());
        lines.push(format!("{}: {}", tr(lang, "category"), escape(&name)));
    }
    {
        let name = user_name(state, d.spender.as_deref());
        let name = if name.is_empty() { "—".into() } else { name };
        lines.push(format!(
            "{}: {}",
            tr(lang, whose_key(&d.kind)),
            escape(&name)
        ));
    }
    if d.dated {
        lines.push(format!(
            "{}: {}",
            tr(lang, "date"),
            iso_date_label(lang, &d.date)
        ));
        lines.push(format!("{}: {}", tr(lang, "time"), d.time));
    }
    if !d.comment.is_empty() {
        lines.push(format!(
            "{}: <blockquote>{}</blockquote>",
            tr(lang, "comment"),
            escape(&d.comment)
        ));
    }
    if d.photo.is_some() || d.has_receipt {
        lines.push(format!("{}: {}", tr(lang, "photo"), tr(lang, "attached")));
    }
    Ok(lines.join("\n"))
}

fn goal_text(g: &Value, lang: &str) -> String {
    let cur = g["currency"].as_str().unwrap_or("BYN");
    let (done, target) = (
        g["currentMinor"].as_i64().unwrap_or(0),
        g["targetMinor"].as_i64().unwrap_or(0),
    );
    let deadline = g["deadline"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(|s| format!(" · {} {}", tr(lang, "goal_until"), full_date(s)))
        .unwrap_or_default();
    format!(
        "🎯 <b>{}</b>\n{} {} %\n{} / {}{deadline}{}",
        escape(g["name"].as_str().unwrap_or("—")),
        progress(done, target, 10),
        percent(done, target),
        money(done, cur),
        money(target, cur),
        if target > 0 && done >= target {
            format!("\n{}", tr(lang, "goal_reached"))
        } else {
            String::new()
        }
    )
}

fn tx_button(state: &Engine, r: &Value, lang: &str) -> String {
    let what = if r["kind"] == "transfer" {
        format!(
            "{} → {}",
            r["aName"].as_str().unwrap_or("—"),
            r["a2Name"].as_str().unwrap_or("—")
        )
    } else {
        format!(
            "{} {}",
            category_emoji(r["cIcon"].as_str().unwrap_or("")),
            r["cName"].as_str().unwrap_or("—")
        )
    };
    let who = r["uName"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(|s| format!(" · {s}"))
        .unwrap_or_default();
    let _ = (state, lang);
    format!(
        "{} {} · {what} · {}{who}",
        kind_icon(r["kind"].as_str().unwrap_or("")),
        money(
            r["amountMinor"].as_i64().unwrap_or(0),
            r["aCurrency"].as_str().unwrap_or("")
        ),
        short_date(r["occurredAt"].as_str().unwrap_or(""))
    )
}

fn tx_details(state: &Engine, id: &str, lang: &str) -> Result<Option<String>, String> {
    let Some(row) = state
        .db
        .with_read_conn(|c| finance_storage::db::row_json(c, "transactions", id))
        .map_err(|_| "lookup failed")?
        .filter(|r| r["deletedAt"].is_null())
    else {
        return Ok(None);
    };
    let receipts: i64 = state
        .db
        .with_read_conn(|c| {
            Ok(c.query_row(
                "SELECT COUNT(*) FROM attachments WHERE transaction_id=?1 AND deleted_at IS NULL",
                [id],
                |r| r.get(0),
            )?)
        })
        .unwrap_or(0);
    let d = draft_from_row(&row, receipts > 0);
    let mut s = format!(
        "<b>{} · {}</b>\n{}",
        tr(lang, "tx_title"),
        tr(lang, &d.kind),
        entry_lines(state, &d, lang)?
    );
    let author = user_name(state, row["createdByUserId"].as_str());
    if !author.is_empty() {
        s.push_str(&format!("\n{}: {}", tr(lang, "author"), escape(&author)));
    }
    let spender = user_name(state, row["spentByUserId"].as_str());
    let spender = if spender.is_empty() {
        &author
    } else {
        &spender
    };
    if !spender.is_empty() {
        let whose_key = whose_key(row["kind"].as_str().unwrap_or(""));
        s.push_str(&format!("\n{}: {}", tr(lang, whose_key), escape(spender)));
    }
    let source = match row["source"].as_str().unwrap_or("") {
        "bot" => "src_bot",
        "desktop" => "src_desktop",
        "reminder" => "src_reminder",
        _ => "src_other",
    };
    s.push_str(&format!("\n{}: {}", tr(lang, "source"), tr(lang, source)));
    let created = row["createdAt"].as_str().unwrap_or("");
    let updated = row["updatedAt"].as_str().unwrap_or("");
    if !created.is_empty() {
        s.push_str(&format!(
            "\n{}: {}",
            tr(lang, "created"),
            tg_time(created, &local_stamp(created))
        ));
    }
    if !updated.is_empty() && updated.get(..19) != created.get(..19) {
        s.push_str(&format!(
            "\n{}: {}",
            tr(lang, "changed"),
            tg_time(updated, &local_stamp(updated))
        ));
    }
    Ok(Some(s))
}

fn draft_from_row(row: &Value, has_receipt: bool) -> Draft {
    let occurred = row["occurredAt"].as_str().unwrap_or("");
    let amount = row["amountMinor"].as_i64().unwrap_or(0);
    let orig = match (
        row["origCurrency"].as_str(),
        row["origAmountMinor"].as_i64(),
    ) {
        (Some(c), Some(n)) => Some((c.to_string(), n)),
        _ => None,
    };
    Draft {
        id: row["id"].as_str().unwrap_or("").into(),
        existing: true,
        kind: row["kind"].as_str().unwrap_or("expense").into(),
        amount: orig.as_ref().map_or(amount, |o| o.1),
        currency: orig.as_ref().map(|o| o.0.clone()),
        converted: orig.as_ref().map(|_| amount),
        account: row["accountId"].as_str().unwrap_or("").into(),
        destination: row["toAccountId"].as_str().map(str::to_string),
        credited: row["toAmountMinor"].as_i64(),
        rate_source: row["rateSource"].as_str().map(str::to_string),
        category: row["categoryId"].as_str().map(str::to_string),
        spender: row["spentByUserId"].as_str().map(str::to_string),
        date: occurred.get(..10).unwrap_or("").into(),
        time: occurred.get(11..16).unwrap_or("12:00").into(),
        dated: true,
        comment: row["comment"].as_str().unwrap_or("").into(),
        has_receipt,
        ..Draft::default()
    }
}

fn view(state: &Engine, d: &Draft, ctx: &Ctx) -> Result<(String, Value), String> {
    use Step::*;
    let l = ctx.lang.as_str();
    let b = |key: &str, action: &str| button(d, l, key, action);
    let mut keys: Vec<Vec<Btn>> = Vec::new();
    let mut text = format!("<b>{}</b>\n", tr(l, "title"));
    match d.step {
        Menu => {
            let name = user_name(state, ctx.db_user.as_deref());
            let greeting = if name.is_empty() {
                tr(l, "welcome")
            } else {
                format!("{}, {}", escape(&name), tr(l, "choose"))
            };
            text.push_str(&format!("{greeting}\n\n{}", report::dashboard(state, l)?));
            keys.extend([
                vec![
                    b("expense", "kind:expense").danger(),
                    b("income", "kind:income").success(),
                ],
                vec![
                    b("transfer", "kind:transfer").primary(),
                    b("balance", "balance"),
                ],
                vec![b("summary", "summary"), b("history", "history")],
                vec![b("goals", "goals"), b("rates", "rates")],
                vec![b("undo", "undo"), b("help", "help")],
                vec![b("settings", "settings")],
            ]);
        }
        Done => text.push_str(&format!(
            "\n<b>{}</b>\n{}",
            tr(l, if d.existing { "updated" } else { "saved" }),
            entry_lines(state, d, l)?
        )),
        Summary => {
            text.push_str(&format!("<b>{}</b>\n\n", tr(l, "summary")));
            if d.period.is_empty() {
                text.push_str(&tr(l, "summary_pick"));
            } else {
                let (from, to) = report::period(&d.period, report::today());
                text.push_str(&report::summary_text(state, l, from, to)?);
            }
            keys.push(vec![b("today", "sum:day"), b("yesterday", "sum:yesterday")]);
            keys.push(vec![b("week", "sum:week"), b("month", "sum:month")]);
            if !d.period.is_empty() {
                keys.push(vec![b("chart", "chart")]);
            }
        }
        Balance => text.push_str(&format!(
            "<b>{}</b>\n\n{}",
            tr(l, "balance"),
            report::balances_text(state, l)?
        )),
        Rates => {
            text.push_str(&format!(
                "<b>{}</b>\n\n{}",
                tr(l, "rates_title"),
                report::rates_text(state, l)?
            ));
            keys.push(vec![b("refresh", "refresh")]);
        }
        Help => text.push_str(&tr(l, "help_text")),
        Settings => {
            let on = d.ask_owner;
            text.push_str(&format!(
                "<b>{}</b>\n\n{}\n\n{}: <b>{}</b>\n\n{}\n\n{}: <b>{}</b>",
                tr(l, "settings"),
                tr(l, "ask_owner_hint"),
                tr(l, "ask_owner"),
                tr(l, if on { "yes" } else { "no" }),
                tr(l, "view_hint"),
                tr(l, "view_style"),
                tr(l, if d.rich { "view_new" } else { "view_old" }),
            ));
            keys.push(vec![b(
                if on { "ask_off" } else { "ask_on" },
                if on { "ask_owner:off" } else { "ask_owner:on" },
            )]);
            keys.push(vec![b(
                if d.rich { "view_to_old" } else { "view_to_new" },
                if d.rich { "view:classic" } else { "view:rich" },
            )]);
        }
        Undo => {
            let found = d.undo_id.is_some();
            text.push_str(&tr(l, if found { "undo_question" } else { "no_undo" }));
            if found {
                keys.push(vec![b("undo_confirm", "undo_yes").danger()]);
            }
        }
        Cancel => {
            text.push_str(&tr(l, "cancel_question"));
            keys.push(vec![
                b("discard", "discard").danger(),
                b("continue", "continue").primary(),
            ]);
        }
        Goals | History => {
            let all = choices(state, d)?;
            text.push_str(&format!(
                "<b>{}{}</b>\n",
                tr(
                    l,
                    if d.step == Goals {
                        "goals"
                    } else {
                        "history_title"
                    }
                ),
                if d.step == History && !d.filter_date.is_empty() {
                    format!(" · {}", iso_date_label(l, &d.filter_date))
                } else {
                    String::new()
                }
            ));
            if all.is_empty() {
                text.push_str(&tr(l, "empty"));
            }
            for r in all.iter().skip(d.page * PAGE).take(PAGE) {
                let id = r["id"].as_str().unwrap_or("");
                if d.step == Goals {
                    text.push_str(&format!("\n{}\n", goal_text(r, l)));
                    keys.push(vec![Btn::new(
                        format!("🎯 {}", r["name"].as_str().unwrap_or("—")),
                        format!("{}:goal:{id}", d.revision),
                    )]);
                } else {
                    keys.push(vec![Btn::new(
                        tx_button(state, r, l),
                        format!("{}:tx:{id}", d.revision),
                    )]);
                }
            }
            if d.step == History {
                keys.push(vec![if d.filter_date.is_empty() {
                    b("hist_pick", "hist:pick")
                } else {
                    b("hist_all", "hist:clear")
                }]);
            }
            push_pages(d, all.len(), &mut keys);
        }
        HistDate | HistCustom => {
            text.push_str(&format!("<b>{}</b>\n", tr(l, "history_title")));
            if d.step == HistDate {
                text.push_str(&format!("<b>{}</b>", tr(l, "hist_date_pick")));
                keys.push(vec![
                    b("today", "hdate:today"),
                    b("yesterday", "hdate:yesterday"),
                ]);
                keys.push(vec![
                    b("tomorrow", "hdate:tomorrow"),
                    b("other", "hdate:other"),
                ]);
            } else {
                text.push_str(&format!("<b>{}</b>", tr(l, "date_hint")));
            }
            keys.push(vec![b("back", "back")]);
        }
        Goal | GoalInput => {
            let goal = d
                .goal
                .as_deref()
                .and_then(|id| find(state, Entity::Goals, id).ok().flatten())
                .ok_or("goal unavailable")?;
            text.push_str(&goal_text(&goal, l));
            if d.step == Goal {
                keys.push(vec![
                    b("goal_add", "gop:add").success(),
                    b("goal_sub", "gop:sub"),
                ]);
                keys.push(vec![
                    b("goal_target", "gop:target"),
                    b("goal_rename", "gop:rename"),
                ]);
                keys.push(vec![b("goal_archive", "gop:archive")]);
            } else {
                text.push_str(&format!(
                    "\n\n<b>{}</b>",
                    tr(
                        l,
                        if d.goal_op == "rename" {
                            "goal_name_hint"
                        } else {
                            "goal_amount_hint"
                        }
                    )
                ));
            }
            keys.push(vec![b("back", "back")]);
        }
        TxView | TxDelete => {
            let id = d.tx.as_deref().unwrap_or("");
            match tx_details(state, id, l)? {
                Some(s) => text.push_str(&s),
                None => text.push_str(&tr(l, "tx_missing")),
            }
            if d.step == TxView {
                keys.push(vec![
                    b("edit", "txedit").primary(),
                    b("delete", "txdel").danger(),
                ]);
            } else {
                text.push_str(&format!("\n\n<b>{}</b>", tr(l, "delete_question")));
                keys.push(vec![b("delete_yes", "txdel_yes").danger()]);
            }
            keys.push(vec![b("back", "back")]);
        }
        _ => {
            let n = step_number(d);
            let steps = total_steps(d);
            let lines = entry_lines(state, d, l)?;
            text.push_str(&format!(
                "<b>{}{}</b>\n{} {n}/{steps}\n{}{}\n\n",
                if d.existing { "✏️ " } else { "" },
                tr(l, &d.kind),
                progress(n, steps, steps as usize),
                lines,
                if lines.is_empty() { "" } else { "\n" }
            ));
            let acc_cur = account_currency(state, d)?;
            let prompt = match d.step {
                Amount => "amount_hint",
                Account if d.kind == "income" => "account_to",
                Account => "account_from",
                Currency => "currency_pick",
                ConvAmount if d.kind == "income" => "conv_in",
                ConvAmount => "conv_out",
                Category => "category_pick",
                Spender if d.kind == "income" => "receiver_pick",
                Spender if d.kind == "transfer" => "whose_pick",
                Spender => "spender_pick",
                ToAccount => "destination_pick",
                ToAmount => "credited_hint",
                Date => "date_pick",
                CustomDate => "date_hint",
                Time => "time_hint",
                Comment => "comment_hint",
                Photo => "photo_hint",
                Edit => "edit_pick",
                _ => "review",
            };
            if d.step == ConvAmount {
                text.push_str(&format!("<b>{} {acc_cur}?</b>", tr(l, prompt)));
            } else {
                text.push_str(&format!("<b>{}</b>", tr(l, prompt)));
            }
            match d.step {
                Currency => {
                    keys.push(vec![Btn::new(
                        format!(
                            "{} {acc_cur} · {}",
                            currency_flag(&acc_cur),
                            tr(l, "account_currency")
                        ),
                        format!("{}:cur:{acc_cur}", d.revision),
                    )]);
                    let others: Vec<Btn> = ENTRY_CURRENCIES
                        .iter()
                        .filter(|c| **c != acc_cur)
                        .map(|c| {
                            Btn::new(
                                format!("{} {c}", currency_flag(c)),
                                format!("{}:cur:{c}", d.revision),
                            )
                        })
                        .collect();
                    keys.extend(others.chunks(3).map(|c| c.to_vec()));
                }
                ConvAmount | ToAmount => fx_view(d, l, &mut text, &mut keys),
                Account | ToAccount | Category | Spender => {
                    let all = choices(state, d)?;
                    if all.is_empty() {
                        text.push_str(&format!("\n{}", tr(l, "empty")));
                    }
                    let page: Vec<&Value> = all.iter().skip(d.page * PAGE).take(PAGE).collect();
                    for chunk in page.chunks(usize::from(matches!(d.step, Category | Spender)) + 1)
                    {
                        keys.push(
                            chunk
                                .iter()
                                .map(|r| {
                                    let label = match d.step {
                                        Category => format!(
                                            "{}{}",
                                            if r["fav"] == true { "⭐" } else { "" },
                                            category_label(r)
                                        ),
                                        Spender => {
                                            // No pick yet means the author will spend it.
                                            let marked =
                                                d.spender.as_deref().or(ctx.db_user.as_deref());
                                            format!(
                                                "{}{}",
                                                if r["id"].as_str() == marked {
                                                    "✓ "
                                                } else {
                                                    ""
                                                },
                                                r["name"].as_str().unwrap_or("?")
                                            )
                                        }
                                        _ => account_label(r),
                                    };
                                    Btn::new(
                                        label,
                                        format!(
                                            "{}:pick:{}",
                                            d.revision,
                                            r["id"].as_str().unwrap_or("")
                                        ),
                                    )
                                })
                                .collect(),
                        );
                    }
                    push_pages(d, all.len(), &mut keys);
                }
                Date => {
                    keys.push(vec![
                        b("today", "date:today"),
                        b("yesterday", "date:yesterday"),
                    ]);
                    keys.push(vec![b("other", "date:other")]);
                }
                Time => {
                    keys.push(vec![Btn::new(
                        format!("{} {}", tr(l, "now"), now_hm()),
                        format!("{}:time:now", d.revision),
                    )]);
                    if !d.editing {
                        keys.push(vec![b("save_now", "save_now").success()]);
                    }
                }
                Comment | Photo => {
                    keys.push(vec![b("skip", "skip")]);
                    if !d.editing {
                        keys.push(vec![b("save_now", "save_now").success()]);
                    }
                }
                Review => keys.push(vec![b("save", "save").success(), b("edit", "edit")]),
                Edit => {
                    let choice = if d.kind == "transfer" {
                        "destination"
                    } else {
                        "category"
                    };
                    keys.push(vec![
                        b("amount", "edit:amount"),
                        b("account", "edit:account"),
                    ]);
                    keys.push(vec![b(choice, "edit:choice"), b("date", "edit:date")]);
                    keys.push(vec![b("time", "edit:time"), b("comment", "edit:comment")]);
                    let whose_key = whose_key(&d.kind);
                    if d.kind == "transfer" {
                        keys.push(vec![b(whose_key, "edit:spender"), b("photo", "edit:photo")]);
                    } else {
                        keys.push(vec![
                            b("currency", "edit:currency"),
                            b(whose_key, "edit:spender"),
                            b("photo", "edit:photo"),
                        ]);
                    }
                    if d.existing {
                        keys.push(vec![b("save", "save").success()]);
                    }
                }
                _ => {}
            }
            keys.push(vec![b("back", "back"), b("cancel", "cancel").danger()]);
        }
    }
    if matches!(
        d.step,
        Summary
            | Balance
            | Rates
            | Help
            | Undo
            | Settings
            | Goals
            | Goal
            | History
            | HistDate
            | HistCustom
            | TxView
    ) {
        keys.push(vec![b("menu", "menu")]);
    }
    if !d.notice.is_empty() {
        text.push_str(&format!("\n\n{}", escape(&d.notice)));
    }
    Ok((text, kb(keys)))
}

fn push_pages(d: &Draft, len: usize, keys: &mut Vec<Vec<Btn>>) {
    if len <= PAGE {
        return;
    }
    let prev = Btn::new(
        "◀️".into(),
        format!("{}:page:{}", d.revision, d.page.saturating_sub(1)),
    );
    let next = Btn::new("▶️".into(), format!("{}:page:{}", d.revision, d.page + 1));
    keys.push(vec![
        if d.page == 0 { prev.disabled() } else { prev },
        if (d.page + 1) * PAGE >= len {
            next.disabled()
        } else {
            next
        },
    ]);
}

/// Edits the active card in place, or (with `fresh`) retires it and sends a new one
/// at the bottom of the chat.
async fn render(
    state: &Engine,
    ctx: &Ctx,
    chat: i64,
    d: &mut Draft,
    fresh: bool,
) -> Result<(), String> {
    d.revision = d.revision.checked_add(1).ok_or("revision overflow")?;
    let (text, keyboard) = view(state, d, ctx)?;
    store(state, chat, d)?;
    // A changed look never edits a card sent in the other one: a new card goes to the bottom.
    let fresh = fresh || (d.message_id != 0 && d.card_rich != d.rich);
    if d.message_id != 0 {
        if fresh {
            ctx.tg
                .card_retire(chat, d.message_id, &d.card, d.card_rich)
                .await;
        } else {
            match ctx
                .tg
                .card_edit(chat, d.message_id, &text, &keyboard, d.rich)
                .await
            {
                Ok(()) => {
                    d.card = text;
                    return store(state, chat, d);
                }
                Err(e)
                    if e.contains("message to edit not found")
                        || e.contains("message can't be edited") => {}
                Err(e) => return Err(e),
            }
        }
    }
    d.message_id = ctx.tg.card_send(chat, &text, &keyboard, d.rich).await?;
    d.card = text;
    d.card_rich = d.rich;
    store(state, chat, d)
}

fn reply_keyboard(lang: &str) -> Value {
    json!({
        "keyboard": [
            [
                {"text": tr(lang, "expense"), "style": "danger"},
                {"text": tr(lang, "income"), "style": "success"},
            ],
            [
                {"text": tr(lang, "balance"), "style": "primary"},
                {"text": tr(lang, "menu"), "style": "primary"},
            ],
        ],
        "resize_keyboard": true,
        "is_persistent": true,
    })
}

async fn send_keyboard(ctx: &Ctx, chat: i64, d: &mut Draft) -> Result<(), String> {
    ctx.tg
        .call::<Value>(
            "sendMessage",
            &json!({"chat_id":chat,"text":tr(&ctx.lang, "keyboard_on"),"reply_markup":reply_keyboard(&ctx.lang)}),
        )
        .await?;
    d.keyboard = KEYBOARD_VERSION;
    Ok(())
}

/// Maps slash commands and reply-keyboard labels to card actions.
fn command(text: &str) -> Option<&'static str> {
    let text = text.trim();
    let cmd = text.split('@').next().unwrap_or(text);
    let action = match cmd {
        "/start" | "/menu" | "/меню" | "/cancel" => "menu",
        "/expense" => "kind:expense",
        "/income" => "kind:income",
        "/transfer" => "kind:transfer",
        "/balance" => "balance",
        "/summary" => "summary",
        "/today" => "sum:day",
        "/week" => "sum:week",
        "/month" => "sum:month",
        "/history" => "history",
        "/goals" => "goals",
        "/rates" => "rates",
        "/undo" => "undo",
        "/settings" | "/настройки" => "settings",
        "/help" => "help",
        _ => {
            return ["ru", "be", "en"].iter().find_map(|l| {
                [
                    ("menu", "menu"),
                    ("expense", "kind:expense"),
                    ("income", "kind:income"),
                    ("balance", "balance"),
                ]
                .into_iter()
                .find(|(key, _)| tr(l, key) == text)
                .map(|(_, a)| a)
            })
        }
    };
    Some(action)
}

fn apply_text(d: &mut Draft, lang: &str, text: &str) -> bool {
    match d.step {
        Step::Amount | Step::ToAmount | Step::ConvAmount => {
            let Some(n) = super::parse_minor(text).filter(|n| *n > 0) else {
                return false;
            };
            if d.step == Step::Amount {
                d.amount = n;
                if d.editing && d.currency.is_some() {
                    // A new entered amount needs a new account-currency amount.
                    d.converted = None;
                    d.rate_source = None;
                    d.step = Step::ConvAmount;
                } else {
                    advance(d, Step::Account);
                }
            } else if d.step == Step::ConvAmount {
                d.converted = Some(n);
                d.rate_source = Some("manual".into());
                advance(d, Step::Category);
            } else {
                d.credited = Some(n);
                d.rate_source = Some("manual".into());
                advance_owner(d);
            }
        }
        Step::CustomDate => {
            let Some(date) = date_input(text) else {
                return false;
            };
            // Operations may not be dated in the future (calendar day).
            if date > report::today().to_string() {
                d.notice = tr(lang, "date_future");
                return true;
            }
            d.date = date;
            d.dated = true;
            advance(d, Step::Time);
        }
        Step::HistDate | Step::HistCustom => {
            let Some(date) = date_input(text) else {
                return false;
            };
            d.filter_date = date;
            d.page = 0;
            d.step = Step::History;
        }
        Step::Time => {
            let Some(time) = time_input(text) else {
                return false;
            };
            d.time = time;
            advance(d, Step::Comment);
        }
        Step::Comment => {
            d.comment = if text.trim() == "-" {
                String::new()
            } else {
                text.trim().chars().take(500).collect()
            };
            advance(d, Step::Photo);
        }
        Step::Photo if text.trim() == "-" => {
            d.photo = None;
            advance(d, Step::Review);
        }
        _ => return false,
    }
    true
}

fn accepts(d: &Draft, action: &str) -> bool {
    use Step::*;
    match action {
        "back" => !matches!(d.step, Menu | Done | Cancel),
        "cancel" => is_entry(d.step),
        "menu" => matches!(
            d.step,
            Summary
                | Balance
                | Rates
                | Help
                | Undo
                | Settings
                | Goals
                | Goal
                | History
                | HistDate
                | HistCustom
                | TxView
        ),
        _ => match d.step {
            Menu => {
                matches!(
                    action,
                    "balance"
                        | "summary"
                        | "history"
                        | "goals"
                        | "rates"
                        | "undo"
                        | "settings"
                        | "help"
                ) || matches!(action, "kind:expense" | "kind:income" | "kind:transfer")
            }
            Settings => action.starts_with("ask_owner:") || action.starts_with("view:"),
            Account | ToAccount | Category | Spender => {
                action.starts_with("pick:") || action.starts_with("page:")
            }
            Currency => action.starts_with("cur:"),
            ConvAmount => matches!(action, "conv:rate" | "conv:nbrb"),
            ToAmount => matches!(action, "credit:rate" | "credit:nbrb"),
            Date => matches!(action, "date:today" | "date:yesterday" | "date:other"),
            Time => action == "time:now" || (action == "save_now" && !d.editing),
            Comment | Photo => action == "skip" || (action == "save_now" && !d.editing),
            Review => matches!(action, "save" | "edit"),
            Edit => {
                (d.existing && action == "save")
                    || matches!(
                        action,
                        "edit:amount"
                            | "edit:account"
                            | "edit:choice"
                            | "edit:date"
                            | "edit:time"
                            | "edit:comment"
                            | "edit:photo"
                    )
                    || (action == "edit:currency" && d.kind != "transfer")
                    || action == "edit:spender"
            }
            Summary => {
                matches!(
                    action,
                    "sum:day" | "sum:yesterday" | "sum:week" | "sum:month"
                ) || (action == "chart" && !d.period.is_empty())
            }
            Rates => action == "refresh",
            Undo => action == "undo_yes" && d.undo_id.is_some(),
            Goals => action.starts_with("goal:") || action.starts_with("page:"),
            Goal => matches!(
                action,
                "gop:add" | "gop:sub" | "gop:target" | "gop:rename" | "gop:archive"
            ),
            History => {
                action.starts_with("tx:")
                    || action.starts_with("page:")
                    || matches!(action, "hist:pick" | "hist:clear")
            }
            HistDate => matches!(
                action,
                "hdate:today" | "hdate:yesterday" | "hdate:tomorrow" | "hdate:other"
            ),
            TxView => matches!(action, "txedit" | "txdel"),
            TxDelete => action == "txdel_yes",
            Cancel => matches!(action, "discard" | "continue"),
            _ => false,
        },
    }
}

async fn download(ctx: &Ctx, id: &str) -> Result<Vec<u8>, String> {
    let file = ctx
        .tg
        .call::<Value>("getFile", &json!({"file_id":id}))
        .await?
        .ok_or("missing file")?;
    if file["file_size"].as_u64().unwrap_or(0) > 10 * 1024 * 1024 {
        return Err("file too large".into());
    }
    let path = file["file_path"].as_str().ok_or("missing file path")?;
    let mut response = ctx
        .tg
        .http
        .get(format!(
            "https://api.telegram.org/file/bot{}/{}",
            ctx.tg.token, path
        ))
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .map_err(|_| "download failed")?
        .error_for_status()
        .map_err(|_| "download failed")?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "download failed")? {
        if bytes.len() + chunk.len() > 10 * 1024 * 1024 {
            return Err("file too large".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

async fn save(state: &Engine, ctx: &Ctx, chat: i64, d: &mut Draft) -> Result<(), String> {
    account(state, &d.account)?;
    if let Some(id) = &d.destination {
        account(state, id)?;
    }
    let bytes = match &d.photo {
        Some(id) => Some(download(ctx, id).await?),
        None => None,
    };
    persist_entry(state, ctx, chat, d, bytes.as_deref())
}

fn bot_actor(state: &Engine, ctx: &Ctx) -> Actor {
    Actor {
        user_id: ctx.db_user.clone(),
        device_id: Some(state.db.device_id.clone()),
        source: Source::Bot,
    }
}

fn persist_entry(
    state: &Engine,
    ctx: &Ctx,
    chat: i64,
    d: &mut Draft,
    bytes: Option<&[u8]>,
) -> Result<(), String> {
    if !(d.step == Step::Review || (d.existing && d.step == Step::Edit)) {
        return Err("confirmation required".into());
    }
    let actor = bot_actor(state, ctx);
    let mut done = d.clone();
    done.step = Step::Done;
    let occurred = format!("{}T{}:00", d.date, d.time);
    // Foreign-currency entry: the account gets `converted`, the entered amount is kept as orig_*.
    let (amount, orig_amount) = match (&d.currency, d.converted) {
        (None, _) => (d.amount, None),
        (Some(_), Some(converted)) if d.kind != "transfer" => (converted, Some(d.amount)),
        (Some(_), _) => return Err("account amount required".into()),
    };
    let rate_source = if orig_amount.is_some() || d.credited.is_some() {
        d.rate_source.clone()
    } else {
        None
    };
    state.db.write(|tx| {
        let alive: i64 = tx.query_row("SELECT COUNT(*) FROM transactions WHERE id=?1 AND deleted_at IS NULL", [&d.id], |r| r.get(0))?;
        let exists: i64 = tx.query_row("SELECT COUNT(*) FROM transactions WHERE id=?1", [&d.id], |r| r.get(0))?;
        let mut payload = json!({"id":d.id,"kind":d.kind,"occurredAt":occurred,"accountId":d.account,"amountMinor":amount,"categoryId":d.category,"spentByUserId":d.spender,"toAccountId":d.destination,"toAmountMinor":d.credited,"comment":d.comment,"origAmountMinor":orig_amount,"origCurrency":orig_amount.and(d.currency.clone()),"rateSource":rate_source});
        let write = if d.existing {
            if alive == 0 { return Err(finance_storage::Error::NotFound("transaction".into())); }
            true
        } else {
            payload["source"] = "bot".into();
            payload["createdByUserId"] = json!(ctx.db_user);
            exists == 0
        };
        if write {
            repos::transaction_upsert(tx, &state.db, &actor, payload)?;
            if let Some(bytes) = &bytes { repos::attachment_add(tx, &state.db, &actor, &d.id, "receipt.jpg", "image/jpeg", bytes)?; }
        }
        tx.execute("UPDATE tg_sessions SET state_json=?1, updated_at=?2 WHERE chat_id=?3", finance_storage::rusqlite::params![serde_json::to_string(&done)?, now_iso(), chat])?;
        Ok(())
    }).map_err(|e| format!("save failed: {e}"))?;
    *d = done;
    Ok(())
}

fn undo_id(state: &Engine, ctx: &Ctx) -> Result<Option<String>, String> {
    state.db.with_read_conn(|c| {
        use finance_storage::rusqlite::OptionalExtension;
        Ok(c.query_row("SELECT id FROM transactions WHERE source='bot' AND created_by_user_id=?1 AND deleted_at IS NULL AND julianday(created_at) >= julianday(?2) ORDER BY created_at DESC LIMIT 1", finance_storage::rusqlite::params![ctx.db_user, (chrono::Utc::now()-chrono::Duration::minutes(10)).to_rfc3339()], |r| r.get(0)).optional()?)
    }).map_err(|_| "undo lookup failed".into())
}

fn current_screen(d: &Draft, message_id: i64, revision: u64, action: &str) -> bool {
    d.message_id == message_id && d.revision == revision && accepts(d, action)
}

/// Opens a top-level screen on a fresh draft (menu buttons, commands, pending actions).
fn open_screen(state: &Engine, ctx: &Ctx, d: &mut Draft, action: &str) -> Result<(), String> {
    match action {
        "balance" => d.step = Step::Balance,
        "summary" => d.step = Step::Summary,
        "history" => d.step = Step::History,
        "goals" => d.step = Step::Goals,
        "rates" => d.step = Step::Rates,
        "help" => d.step = Step::Help,
        "settings" => d.step = Step::Settings,
        "undo" => {
            d.undo_id = undo_id(state, ctx)?;
            d.step = Step::Undo;
        }
        _ if action.starts_with("kind:") => {
            d.kind = action[5..].into();
            d.spender = ctx.db_user.clone();
            d.step = Step::Amount;
        }
        _ if action.starts_with("sum:") => {
            d.step = Step::Summary;
            d.period = action[4..].into();
        }
        _ => d.step = Step::Menu,
    }
    Ok(())
}

pub(super) async fn callback(state: &Engine, ctx: &Ctx, cb: &TgCallback) -> Result<(), String> {
    let Some(message) = &cb.message else {
        ctx.tg.answer(&cb.id, "").await;
        return Ok(());
    };
    if cb.data.as_deref().is_some_and(|s| s.starts_with("rem:")) {
        return super::notify::reminder_callback(state, ctx, cb).await;
    }
    let chat = message.chat.id;
    let mut d = load(state, chat)?;
    d.ask_owner = ctx.ask_owner;
    d.rich = ctx.rich;
    let parsed = cb
        .data
        .as_deref()
        .and_then(|s| s.split_once(':'))
        .and_then(|(r, a)| r.parse::<u64>().ok().map(|r| (r, a)));
    let Some((revision, action)) = parsed else {
        ctx.tg.answer(&cb.id, &tr(&ctx.lang, "stale")).await;
        return Ok(());
    };
    if ctx.db_user.is_none()
        || cb.from.id != chat
        || !current_screen(&d, message.message_id, revision, action)
    {
        ctx.tg.answer(&cb.id, &tr(&ctx.lang, "stale")).await;
        return Ok(());
    }
    ctx.tg.answer(&cb.id, "").await;
    d.notice.clear();
    if let Err(e) = action_apply(state, ctx, chat, &mut d, action).await {
        super::log(&format!("callback {action}: {e}"));
        d.notice = tr(&ctx.lang, "failed");
    }
    prepare_fx(state, &mut d).await;
    render(state, ctx, chat, &mut d, false).await?;
    if d.step == Step::Done {
        let mut menu = d.fresh();
        menu.message_id = 0;
        render(state, ctx, chat, &mut menu, true).await?;
    }
    Ok(())
}

fn update_goal(state: &Engine, ctx: &Ctx, id: &str, patch: Value) -> Result<(), String> {
    let mut patch = patch;
    patch["id"] = id.into();
    let actor = bot_actor(state, ctx);
    state
        .db
        .write(|tx| {
            repos::goal_upsert(tx, &state.db, &actor, patch)?;
            Ok(())
        })
        .map_err(|e| format!("goal update failed: {e}"))
}

async fn action_apply(
    state: &Engine,
    ctx: &Ctx,
    chat: i64,
    d: &mut Draft,
    action: &str,
) -> Result<(), String> {
    match action {
        "menu" => *d = d.fresh(),
        "discard" => {
            let pending = std::mem::take(&mut d.pending);
            *d = d.fresh();
            open_screen(state, ctx, d, &pending)?;
        }
        "back" => {
            d.step = if d.editing {
                d.editing = false;
                Step::Review
            } else {
                back_step(d)
            };
            if d.step == Step::Menu && d.amount > 0 && !d.existing {
                d.previous = Step::Amount;
                d.step = Step::Cancel;
            }
            d.page = 0;
        }
        "cancel" => {
            d.previous = d.step;
            d.step = Step::Cancel;
        }
        "continue" => {
            d.pending.clear();
            d.step = d.previous;
        }
        "balance" | "summary" | "history" | "goals" | "rates" | "help" | "settings" | "undo" => {
            *d = d.fresh();
            open_screen(state, ctx, d, action)?;
        }
        _ if action.starts_with("ask_owner:") => {
            let user = ctx.db_user.clone().ok_or("unlinked chat")?;
            let on = action.ends_with(":on");
            state
                .db
                .write(|tx| {
                    repos::setting_set(
                        tx,
                        &format!("bot_ask_owner_{user}"),
                        if on { "1" } else { "0" },
                    )
                })
                .map_err(|e| format!("setting write failed: {e}"))?;
            d.ask_owner = on;
            d.notice = tr(&ctx.lang, "setting_saved");
        }
        _ if action.starts_with("view:") => {
            let user = ctx.db_user.clone().ok_or("unlinked chat")?;
            let rich = action.ends_with(":rich");
            state
                .db
                .write(|tx| {
                    repos::setting_set(
                        tx,
                        &format!("bot_view_{user}"),
                        if rich { "rich" } else { "classic" },
                    )
                })
                .map_err(|e| format!("setting write failed: {e}"))?;
            d.rich = rich;
            d.notice = tr(&ctx.lang, "setting_saved");
        }
        _ if action.starts_with("kind:") => {
            *d = d.fresh();
            open_screen(state, ctx, d, action)?;
        }
        _ if action.starts_with("sum:") => {
            d.period = action[4..].into();
        }
        "chart" => {
            let (from, to) = report::period(&d.period, report::today());
            match report::chart(state, &ctx.lang, from, to)? {
                Some((png, caption)) => ctx.tg.send_photo(chat, png, &caption).await?,
                None => d.notice = tr(&ctx.lang, "chart_empty"),
            }
        }
        "refresh" => {
            crate::rates::refresh(state).await?;
        }
        "undo_yes" => {
            if let Some(id) = &d.undo_id {
                let actor = bot_actor(state, ctx);
                let removed = state.db.write(|tx| {
                    let valid: i64 = tx.query_row("SELECT COUNT(*) FROM transactions WHERE id=?1 AND created_by_user_id=?2 AND source='bot' AND deleted_at IS NULL AND julianday(created_at)>=julianday(?3)", finance_storage::rusqlite::params![id,ctx.db_user,(chrono::Utc::now()-chrono::Duration::minutes(10)).to_rfc3339()], |r|r.get(0))?;
                    if valid == 1 { repos::apply(&state.db,tx,&actor,Entity::Transactions,finance_storage::Op::Delete,id,None)?; }
                    Ok(valid == 1)
                }).map_err(|_|"undo failed")?;
                *d = d.fresh();
                d.notice = tr(&ctx.lang, if removed { "undone" } else { "no_undo" });
            }
        }
        "skip" => {
            if d.step == Step::Comment {
                d.comment.clear();
                advance(d, Step::Photo);
            } else {
                d.photo = None;
                advance(d, Step::Review);
            }
        }
        "save_now" => {
            d.step = Step::Review;
            save(state, ctx, chat, d).await?;
        }
        "save" => save(state, ctx, chat, d).await?,
        "edit" => d.step = Step::Edit,
        "time:now" => {
            d.time = now_hm();
            advance(d, Step::Comment);
        }
        _ if action.starts_with("edit:") => {
            d.editing = true;
            d.step = match &action[5..] {
                "amount" => Step::Amount,
                "account" => Step::Account,
                "choice" if d.kind == "transfer" => Step::ToAccount,
                "choice" => Step::Category,
                "currency" => Step::Currency,
                "spender" => Step::Spender,
                "date" => Step::Date,
                "time" => Step::Time,
                "comment" => Step::Comment,
                _ => Step::Photo,
            };
        }
        _ if action.starts_with("cur:") => {
            let cur = &action[4..];
            if cur.len() != 3 || !cur.chars().all(|c| c.is_ascii_uppercase()) {
                return Err("bad currency".into());
            }
            if cur == account_currency(state, d)? {
                d.currency = None;
                d.converted = None;
                d.rate_source = None;
                advance(d, Step::Category);
            } else {
                d.currency = Some(cur.into());
                d.converted = None;
                d.rate_source = None;
                d.step = Step::ConvAmount;
            }
        }
        "conv:rate" | "conv:nbrb" | "credit:rate" | "credit:nbrb" => {
            let (prefix, which) = action.split_once(':').ok_or("bad action")?;
            let (n, source) = fx_pick(d, which).ok_or("no rate")?;
            d.rate_source = Some(source);
            if prefix == "conv" {
                d.converted = Some(n);
                advance(d, Step::Category);
            } else {
                d.credited = Some(n);
                advance_owner(d);
            }
        }
        _ if action.starts_with("date:") => {
            if action == "date:other" {
                d.step = Step::CustomDate;
            } else {
                d.date = relative_date(action, report::today()).ok_or("invalid date action")?;
                d.dated = true;
                advance(d, Step::Time);
            }
        }
        _ if action.starts_with("page:") => {
            let page = action[5..].parse::<usize>().map_err(|_| "bad page")?;
            if page.saturating_mul(PAGE) < choices(state, d)?.len() {
                d.page = page;
            }
        }
        _ if action.starts_with("pick:") => {
            let id = &action[5..];
            if !choices(state, d)?.iter().any(|r| r["id"] == id) {
                return Err("unavailable choice".into());
            }
            match d.step {
                Step::Account => {
                    d.account = id.into();
                    if d.kind == "transfer" {
                        d.destination = None;
                        d.credited = None;
                        d.rate_source = None;
                        d.editing = false;
                        d.step = Step::ToAccount;
                    } else {
                        // The currency step follows every account choice (also while editing).
                        d.step = Step::Currency;
                    }
                }
                Step::Category => {
                    d.category = Some(id.into());
                    advance_owner(d);
                }
                Step::Spender => {
                    d.spender = Some(id.into());
                    advance(d, Step::Date);
                }
                Step::ToAccount => {
                    d.destination = Some(id.into());
                    d.credited = None;
                    d.rate_source = None;
                    let different =
                        account(state, &d.account)?["currency"] != account(state, id)?["currency"];
                    if different {
                        d.step = Step::ToAmount;
                    } else {
                        advance_owner(d);
                    }
                }
                _ => {}
            }
            d.page = 0;
        }
        _ if action.starts_with("goal:") => {
            let id = &action[5..];
            find(state, Entity::Goals, id)?
                .filter(active)
                .ok_or("goal unavailable")?;
            d.goal = Some(id.into());
            d.step = Step::Goal;
        }
        "gop:archive" => {
            let id = d.goal.clone().ok_or("goal unavailable")?;
            update_goal(state, ctx, &id, json!({"archived": 1}))?;
            d.goal = None;
            d.step = Step::Goals;
            d.notice = tr(&ctx.lang, "goal_archived");
        }
        _ if action.starts_with("gop:") => {
            d.goal_op = action[4..].into();
            d.step = Step::GoalInput;
        }
        "hist:pick" => d.step = Step::HistDate,
        "hist:clear" => {
            d.filter_date.clear();
            d.page = 0;
        }
        _ if action.starts_with("hdate:") => {
            if action == "hdate:other" {
                d.step = Step::HistCustom;
            } else {
                d.filter_date =
                    relative_date(&action[1..], report::today()).ok_or("invalid date action")?;
                d.page = 0;
                d.step = Step::History;
            }
        }
        _ if action.starts_with("tx:") => {
            d.tx = Some(action[3..].into());
            d.step = Step::TxView;
        }
        "txedit" => {
            let id = d.tx.clone().ok_or("transaction unavailable")?;
            let row = state
                .db
                .with_read_conn(|c| finance_storage::db::row_json(c, "transactions", &id))
                .map_err(|_| "lookup failed")?
                .filter(|r| r["deletedAt"].is_null())
                .ok_or("transaction unavailable")?;
            let receipts: i64 = state
                .db
                .with_read_conn(|c| {
                    Ok(c.query_row(
                        "SELECT COUNT(*) FROM attachments WHERE transaction_id=?1 AND deleted_at IS NULL",
                        [&id],
                        |r| r.get(0),
                    )?)
                })
                .unwrap_or(0);
            let mut edit = draft_from_row(&row, receipts > 0);
            edit.message_id = d.message_id;
            edit.revision = d.revision;
            edit.keyboard = d.keyboard;
            edit.tx = Some(id);
            edit.filter_date = d.filter_date.clone();
            edit.step = Step::Edit;
            *d = edit;
        }
        "txdel" => d.step = Step::TxDelete,
        "txdel_yes" => {
            let id = d.tx.clone().ok_or("transaction unavailable")?;
            let actor = bot_actor(state, ctx);
            state
                .db
                .write(|tx| {
                    repos::apply(
                        &state.db,
                        tx,
                        &actor,
                        Entity::Transactions,
                        finance_storage::Op::Delete,
                        &id,
                        None,
                    )?;
                    Ok(())
                })
                .map_err(|e| format!("delete failed: {e}"))?;
            d.tx = None;
            d.step = Step::History;
            d.notice = tr(&ctx.lang, "deleted");
        }
        _ => {}
    }
    Ok(())
}

fn goal_input(state: &Engine, ctx: &Ctx, d: &mut Draft, text: &str) -> Result<bool, String> {
    let id = d.goal.clone().ok_or("goal unavailable")?;
    let goal = find(state, Entity::Goals, &id)?.ok_or("goal unavailable")?;
    let patch = if d.goal_op == "rename" {
        let name: String = text.trim().chars().take(100).collect();
        if name.is_empty() {
            return Ok(false);
        }
        json!({"name": name})
    } else {
        let Some(n) = super::parse_minor(text).filter(|n| *n > 0) else {
            return Ok(false);
        };
        let current = goal["currentMinor"].as_i64().unwrap_or(0);
        match d.goal_op.as_str() {
            "add" => json!({"currentMinor": current.checked_add(n).ok_or("overflow")?}),
            "sub" => json!({"currentMinor": current.saturating_sub(n).max(0)}),
            _ => json!({"targetMinor": n}),
        }
    };
    update_goal(state, ctx, &id, patch)?;
    d.step = Step::Goal;
    d.notice = tr(&ctx.lang, "goal_saved");
    Ok(true)
}

/// Fresh menu card for a linked chat (used right after linking).
pub(super) async fn open_menu(state: &Engine, tg: &Tg, chat: i64) -> Result<(), String> {
    let user = linked_user(state, chat);
    if user.is_none() {
        return Ok(());
    }
    let ctx = Ctx {
        tg: tg.clone(),
        lang: user_lang(state, user.as_ref()),
        ask_owner: ask_owner(state, user.as_ref()),
        rich: rich_view(state, user.as_ref()),
        db_user: user,
    };
    let mut d = load(state, chat)?.fresh();
    if d.keyboard < KEYBOARD_VERSION {
        send_keyboard(&ctx, chat, &mut d).await?;
    }
    render(state, &ctx, chat, &mut d, true).await
}

pub(super) async fn message(state: &Engine, tg: &Tg, m: &TgMessage) -> Result<(), String> {
    let chat = m.chat.id;
    let user = linked_user(state, chat);
    if user.is_none() {
        return Ok(());
    }
    let ctx = Ctx {
        tg: tg.clone(),
        lang: user_lang(state, user.as_ref()),
        ask_owner: ask_owner(state, user.as_ref()),
        rich: rich_view(state, user.as_ref()),
        db_user: user,
    };
    let mut d = load(state, chat)?;
    d.ask_owner = ctx.ask_owner;
    d.rich = ctx.rich;
    let text = m.text.as_deref().unwrap_or("");
    d.notice.clear();
    if text.trim().starts_with("/start") || d.keyboard < KEYBOARD_VERSION {
        send_keyboard(&ctx, chat, &mut d).await?;
    }
    if let Some(action) = command(text) {
        let busy = is_entry(d.step) && (d.amount > 0 || d.existing);
        if busy {
            d.previous = d.step;
            d.step = Step::Cancel;
            d.pending = if action == "menu" {
                String::new()
            } else {
                action.into()
            };
        } else if d.step == Step::Cancel {
            d.pending = if action == "menu" {
                String::new()
            } else {
                action.into()
            };
        } else {
            d = d.fresh();
            open_screen(state, &ctx, &mut d, action)?;
        }
    } else if d.step == Step::Photo && m.photo.is_some() {
        if let Some(photo) = m.photo.as_ref().and_then(|p| p.last()) {
            match download(&ctx, &photo.file_id).await {
                Ok(_) => {
                    d.photo = Some(photo.file_id.clone());
                    advance(&mut d, Step::Review);
                }
                Err(e) => {
                    super::log(&format!("receipt download: {e}"));
                    d.notice = tr(&ctx.lang, "photo_failed");
                }
            }
        }
    } else if d.step == Step::GoalInput {
        if !goal_input(state, &ctx, &mut d, text)? {
            d.notice = tr(
                &ctx.lang,
                if d.goal_op == "rename" {
                    "goal_name_hint"
                } else {
                    "goal_amount_hint"
                },
            );
        }
    } else if !apply_text(&mut d, &ctx.lang, text) {
        d.notice = tr(
            &ctx.lang,
            match d.step {
                Step::CustomDate | Step::HistDate | Step::HistCustom => "date_hint",
                Step::Time => "time_hint",
                Step::Amount | Step::ToAmount | Step::ConvAmount => "amount_hint",
                _ => "welcome",
            },
        );
    }
    prepare_fx(state, &mut d).await;
    render(state, &ctx, chat, &mut d, true).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amount_time_and_navigation() {
        let mut d = Draft {
            step: Step::Amount,
            ..Draft::default()
        };
        assert!(!apply_text(&mut d, "ru", "0"));
        assert!(!apply_text(&mut d, "ru", "-2"));
        assert!(apply_text(&mut d, "ru", "12,50"));
        assert_eq!(d.amount, 1250);
        assert_eq!(d.step, Step::Account);
        assert_eq!(back_step(&d), Step::Amount);
        d.step = Step::Time;
        assert!(!apply_text(&mut d, "ru", "25:00"));
        assert!(apply_text(&mut d, "ru", "9:05"));
        assert_eq!((d.time.as_str(), d.step), ("09:05", Step::Comment));
        assert_eq!(back_step(&d), Step::Time);
        assert!(apply_text(&mut d, "ru", "-"));
        assert_eq!(d.step, Step::Photo);
        assert!(accepts(&d, "save_now"));
        assert!(apply_text(&mut d, "ru", "-"));
        assert_eq!(d.step, Step::Review);
        assert!(accepts(&d, "save"));
        assert!(!accepts(&d, "date:today"));
        assert!(!accepts(&d, "save_now"));
    }

    #[test]
    fn date_buttons_and_custom_dates() {
        let mut d = Draft {
            step: Step::Date,
            ..Draft::default()
        };
        for a in ["date:today", "date:yesterday", "date:other"] {
            assert!(accepts(&d, a));
        }
        // Future dates are rejected: no "tomorrow" button or crafted callback.
        assert!(!accepts(&d, "date:tomorrow") && !accepts(&d, "date:unknown"));
        for kind in ["expense", "income"] {
            d = Draft {
                kind: kind.into(),
                step: Step::CustomDate,
                ..Draft::default()
            };
            assert!(apply_text(&mut d, "ru", "04.11"));
            assert_eq!(d.step, Step::Time);
            assert!(d.dated && d.date.ends_with("-11-04"));
        }
        // A typed future date is consumed with a notice, staying on the step.
        d = Draft {
            step: Step::CustomDate,
            ..Draft::default()
        };
        let tomorrow = report::today() + chrono::Duration::days(1);
        let input = tomorrow.format("%d.%m.%Y").to_string();
        assert!(apply_text(&mut d, "ru", &input));
        assert_eq!(d.step, Step::CustomDate);
        assert!(!d.dated && !d.notice.is_empty());
        assert!(apply_text(&mut d, "ru", "04.11"));
        assert_eq!(d.step, Step::Time);
        d.step = Step::Time;
        assert!(accepts(&d, "time:now") && accepts(&d, "save_now"));
        d.editing = true;
        assert!(!accepts(&d, "save_now"));
    }

    #[test]
    fn history_date_filter() {
        let mut d = Draft {
            step: Step::History,
            ..Draft::default()
        };
        assert!(accepts(&d, "hist:pick") && accepts(&d, "tx:x") && accepts(&d, "page:1"));
        assert!(!accepts(&d, "hdate:today"));
        d.step = Step::HistDate;
        assert_eq!(back_step(&d), Step::History);
        for a in [
            "hdate:today",
            "hdate:yesterday",
            "hdate:tomorrow",
            "hdate:other",
        ] {
            assert!(accepts(&d, a));
        }
        assert!(!accepts(&d, "hdate:unknown") && !accepts(&d, "tx:x"));
        assert!(accepts(&d, "menu"));
        assert!(apply_text(&mut d, "ru", "05.11"));
        assert_eq!(d.step, Step::History);
        assert!(d.filter_date.ends_with("-11-05"));
        assert!(accepts(&d, "hist:clear") && accepts(&d, "menu"));
        d.step = Step::HistCustom;
        assert_eq!(back_step(&d), Step::HistDate);
        assert!(!apply_text(&mut d, "ru", "32.13"));
        assert!(apply_text(&mut d, "ru", "01.02.2025"));
        assert_eq!(
            (d.step, d.filter_date.as_str()),
            (Step::History, "2025-02-01")
        );
        d.step = Step::TxView;
        assert_eq!(back_step(&d), Step::History);
    }

    #[test]
    fn obsolete_callbacks_never_change_a_draft() {
        let mut d = Draft {
            step: Step::Date,
            message_id: 17,
            revision: 3,
            ..Draft::default()
        };
        assert!(current_screen(&d, 17, 3, "date:today"));
        assert!(!current_screen(&d, 16, 3, "date:today"));
        assert!(!current_screen(&d, 17, 2, "date:today"));
        assert!(!current_screen(&d, 17, 3, "save"));
        d.step = Step::Review;
        assert!(current_screen(&d, 17, 3, "save"));
        d.step = Step::Done;
        assert!(!current_screen(&d, 17, 3, "save"));
        assert!(!current_screen(&d, 17, 3, "menu"));
    }

    #[test]
    fn commands_and_reply_keyboard() {
        assert_eq!(command("/menu"), Some("menu"));
        assert_eq!(command("/menu@FinanceBot"), Some("menu"));
        assert_eq!(command("/week"), Some("sum:week"));
        assert_eq!(command(&tr("ru", "expense")), Some("kind:expense"));
        assert_eq!(command(&tr("en", "balance")), Some("balance"));
        assert_eq!(command(&tr("be", "menu")), Some("menu"));
        assert_eq!(command("12,50"), None);
        let kb = reply_keyboard("ru");
        assert_eq!(kb["is_persistent"], true);
        assert_eq!(kb["keyboard"][0][0]["text"], tr("ru", "expense"));
    }

    #[test]
    fn screens_navigation() {
        let mut d = Draft {
            step: Step::Goal,
            ..Draft::default()
        };
        assert_eq!(back_step(&d), Step::Goals);
        assert!(accepts(&d, "gop:add") && accepts(&d, "menu") && !accepts(&d, "cancel"));
        d.step = Step::GoalInput;
        assert_eq!(back_step(&d), Step::Goal);
        assert!(!accepts(&d, "menu"));
        d.step = Step::TxDelete;
        assert_eq!(back_step(&d), Step::TxView);
        assert!(accepts(&d, "txdel_yes") && !accepts(&d, "txedit"));
        d.step = Step::Summary;
        assert!(!accepts(&d, "chart"));
        d.period = "week".into();
        assert!(accepts(&d, "chart"));
        d.step = Step::Undo;
        assert!(!accepts(&d, "undo_yes"));
        d.existing = true;
        d.step = Step::Edit;
        assert_eq!(back_step(&d), Step::TxView);
        assert!(accepts(&d, "save") && accepts(&d, "edit:time"));
        let fresh = Draft {
            message_id: 5,
            revision: 9,
            keyboard: 1,
            amount: 100,
            ..Draft::default()
        }
        .fresh();
        assert_eq!(
            (
                fresh.message_id,
                fresh.revision,
                fresh.keyboard,
                fresh.amount
            ),
            (5, 9, 1, 0)
        );
    }

    #[test]
    fn transfer_back_and_edit() {
        let mut d = Draft {
            kind: "transfer".into(),
            step: Step::Date,
            ..Draft::default()
        };
        assert_eq!(back_step(&d), Step::Spender);
        d.step = Step::Spender;
        assert_eq!(back_step(&d), Step::ToAccount);
        d.credited = Some(200);
        assert_eq!(back_step(&d), Step::ToAmount);
        d.editing = true;
        d.step = Step::Amount;
        assert!(apply_text(&mut d, "ru", "4"));
        assert_eq!(d.step, Step::Review);
        assert!(!d.editing);
        d.step = Step::Done;
        assert!(!accepts(&d, "save"));
        assert!(!accepts(&d, "kind:income"));
    }

    struct Fixture {
        state: Option<Engine>,
        dir: std::path::PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = std::env::temp_dir()
                .join(format!("finance-wizard-{}", finance_storage::db::new_id()));
            let db = finance_storage::db::Db::open(&dir.join("test.db"), Some(&[7; 32])).unwrap();
            Self {
                state: Some(Engine {
                    db,
                    http: reqwest::Client::new(),
                }),
                dir,
            }
        }
        fn state(&self) -> &Engine {
            self.state.as_ref().unwrap()
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            drop(self.state.take());
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn setup(f: &Fixture) -> (Ctx, Draft) {
        let state = f.state();
        let (user, acc, cat) = state
            .db
            .with_conn(|c| {
                let actor = Actor {
                    user_id: None,
                    device_id: Some(state.db.device_id.clone()),
                    source: Source::Bot,
                };
                let u = repos::user_upsert(c, &state.db, &actor, json!({"name":"<Alice>"}))?;
                let a = repos::account_upsert(
                    c,
                    &state.db,
                    &actor,
                    json!({"name":"Cash","kind":"cash","currency":"BYN"}),
                )?;
                let cat = repos::category_upsert(
                    c,
                    &state.db,
                    &actor,
                    json!({"name":"Food","kind":"expense","icon":"shopping-cart"}),
                )?;
                Ok((
                    u["id"].as_str().unwrap().to_string(),
                    a["id"].as_str().unwrap().to_string(),
                    cat["id"].as_str().unwrap().to_string(),
                ))
            })
            .unwrap();
        let ctx = Ctx {
            tg: Tg {
                http: reqwest::Client::new(),
                token: String::new(),
            },
            db_user: Some(user),
            lang: "en".into(),
            ask_owner: true,
            rich: true,
        };
        let d = Draft {
            step: Step::Review,
            account: acc,
            category: Some(cat),
            amount: 1250,
            dated: true,
            time: "14:35".into(),
            ..Draft::default()
        };
        (ctx, d)
    }

    fn count(state: &Engine, sql: &str) -> i64 {
        state
            .db
            .with_conn(|c| Ok(c.query_row(sql, [], |r| r.get::<_, i64>(0))?))
            .unwrap()
    }

    #[test]
    fn confirmation_is_atomic_and_idempotent() {
        let f = Fixture::new();
        let state = f.state();
        let (ctx, mut d) = setup(&f);
        store(state, 42, &d).unwrap();
        assert_eq!(count(state, "SELECT COUNT(*) FROM transactions"), 0);
        d.step = Step::Photo;
        assert!(persist_entry(state, &ctx, 42, &mut d, None).is_err());
        assert_eq!(count(state, "SELECT COUNT(*) FROM transactions"), 0);
        d.step = Step::Review;
        let mut retry = d.clone();
        persist_entry(state, &ctx, 42, &mut d, None).unwrap();
        assert_eq!(d.step, Step::Done);
        assert_eq!(load(state, 42).unwrap().step, Step::Done);
        persist_entry(state, &ctx, 42, &mut retry, None).unwrap();
        assert_eq!(count(state, "SELECT COUNT(*) FROM transactions"), 1);
        assert_eq!(
            count(
                state,
                "SELECT COUNT(*) FROM transactions WHERE occurred_at LIKE '%T14:35:00'"
            ),
            1
        );
        assert_eq!(undo_id(state, &ctx).unwrap(), Some(d.id));
    }

    #[test]
    fn editing_an_existing_entry_updates_in_place() {
        let f = Fixture::new();
        let state = f.state();
        let (ctx, mut d) = setup(&f);
        store(state, 42, &d).unwrap();
        persist_entry(state, &ctx, 42, &mut d, None).unwrap();
        let row = state
            .db
            .with_conn(|c| finance_storage::db::row_json(c, "transactions", &d.id))
            .unwrap()
            .unwrap();
        let mut edit = draft_from_row(&row, false);
        assert_eq!((edit.amount, edit.time.as_str()), (1250, "14:35"));
        edit.step = Step::Edit;
        edit.amount = 990;
        edit.comment = "fixed".into();
        persist_entry(state, &ctx, 42, &mut edit, None).unwrap();
        assert_eq!(count(state, "SELECT COUNT(*) FROM transactions"), 1);
        assert_eq!(
            count(
                state,
                "SELECT amount_minor FROM transactions WHERE comment='fixed'"
            ),
            990
        );
        assert!(
            count(
                state,
                "SELECT COUNT(*) FROM audit_log WHERE entity='transactions'"
            ) >= 2
        );
        let details = tx_details(state, &d.id, "en").unwrap().unwrap();
        assert!(details.contains("🤖 bot") && details.contains("&lt;Alice&gt;"));
        state
            .db
            .with_conn(|c| {
                repos::apply(
                    &state.db,
                    c,
                    &bot_actor(state, &ctx),
                    Entity::Transactions,
                    finance_storage::Op::Delete,
                    &d.id,
                    None,
                )?;
                Ok(())
            })
            .unwrap();
        edit.step = Step::Edit;
        assert!(persist_entry(state, &ctx, 42, &mut edit, None).is_err());
        assert!(tx_details(state, &d.id, "en").unwrap().is_none());
    }

    fn add_account(state: &Engine, ctx: &Ctx, kind: &str, cur: &str) -> String {
        state
            .db
            .with_conn(|c| {
                let a = repos::account_upsert(
                    c,
                    &state.db,
                    &bot_actor(state, ctx),
                    json!({"name":"Card","kind":kind,"currency":cur}),
                )?;
                Ok(a["id"].as_str().unwrap().to_string())
            })
            .unwrap()
    }

    fn nbrb_today(state: &Engine, cur: &str, rate: i64) {
        state
            .db
            .write(|c| repos::rate_upsert(c, &state.db, &report::today().to_string(), cur, rate, 1))
            .unwrap();
    }

    #[test]
    fn conv_step_offers_bsb_and_nbrb() {
        use finance_storage::core::fx::RateKind;
        let f = Fixture::new();
        let state = f.state();
        let (ctx, mut d) = setup(&f);
        let usd = add_account(state, &ctx, "card", "USD");
        crate::fx::tests::cache(state, RateKind::BsbApp, &[("USD", 2_988_000, 3_010_000)]);
        nbrb_today(state, "USD", 3_000_000);
        d.account = usd;
        d.amount = 5000;
        d.currency = Some("BYN".into());
        d.step = Step::ConvAmount;
        crate::block_on(prepare_fx(state, &mut d));
        let (_, keys) = view(state, &d, &ctx).unwrap();
        let k = keys.to_string();
        assert!(k.contains("BSB app") && k.contains("conv:rate"), "{k}");
        assert!(k.contains("At NBRB") && k.contains("conv:nbrb"), "{k}");
        assert!(accepts(&d, "conv:nbrb") && !accepts(&d, "credit:rate"));
        let mut nb = d.clone();
        crate::block_on(action_apply(state, &ctx, 42, &mut d, "conv:rate")).unwrap();
        assert_eq!(
            (d.converted, d.rate_source.as_deref()),
            (Some(1673), Some("bsb_app"))
        );
        crate::block_on(action_apply(state, &ctx, 42, &mut nb, "conv:nbrb")).unwrap();
        assert_eq!(
            (nb.converted, nb.rate_source.as_deref()),
            (Some(1667), Some("nbrb"))
        );
        let rates = report::rates_text(state, "en").unwrap();
        assert!(
            rates.contains("BSB, buy / sell") && rates.contains("2,9880 / 3,0100 · —"),
            "{rates}"
        );
    }

    #[test]
    fn rub_income_shows_reference_only() {
        use finance_storage::core::fx::RateKind;
        let f = Fixture::new();
        let state = f.state();
        let (ctx, mut d) = setup(&f);
        let byn = add_account(state, &ctx, "card", "BYN");
        crate::fx::tests::cache(state, RateKind::BsbApp, &[("RUB", 34_753, 36_440)]);
        d.kind = "income".into();
        d.account = byn;
        d.amount = 300_000;
        d.currency = Some("RUB".into());
        d.step = Step::ConvAmount;
        crate::block_on(prepare_fx(state, &mut d));
        let (text, keys) = view(state, &d, &ctx).unwrap();
        assert!(
            text.contains("For reference") && text.contains("104,26"),
            "{text}"
        );
        assert!(!keys.to_string().contains("conv:rate"));
        assert!(fx_pick(&d, "rate").is_none());
    }

    #[test]
    fn transfer_credited_suggestion() {
        use finance_storage::core::fx::RateKind;
        let f = Fixture::new();
        let state = f.state();
        let (ctx, mut d) = setup(&f);
        let usd = add_account(state, &ctx, "card", "USD");
        let byn = add_account(state, &ctx, "card", "BYN");
        crate::fx::tests::cache(state, RateKind::BsbApp, &[("USD", 2_990_500, 3_010_000)]);
        d.kind = "transfer".into();
        d.category = None;
        d.account = usd;
        d.destination = Some(byn);
        d.amount = 20723;
        d.step = Step::ToAmount;
        crate::block_on(prepare_fx(state, &mut d));
        let (_, keys) = view(state, &d, &ctx).unwrap();
        assert!(keys.to_string().contains("credit:rate"));
        crate::block_on(action_apply(state, &ctx, 42, &mut d, "credit:rate")).unwrap();
        assert_eq!(
            (d.credited, d.rate_source.as_deref()),
            (Some(61972), Some("bsb_app"))
        );
        assert_eq!(d.step, Step::Spender);
    }

    #[test]
    fn typed_amount_marks_manual() {
        let mut d = Draft {
            step: Step::ToAmount,
            ..Draft::default()
        };
        assert!(apply_text(&mut d, "ru", "29,91"));
        assert_eq!(
            (d.credited, d.rate_source.as_deref()),
            (Some(2991), Some("manual"))
        );
    }

    #[test]
    fn foreign_currency_income_on_a_usd_card() {
        let f = Fixture::new();
        let state = f.state();
        let (ctx, mut d) = setup(&f);
        let usd = state
            .db
            .with_conn(|c| {
                let actor = bot_actor(state, &ctx);
                repos::rate_upsert(c, &state.db, "2026-11-04", "USD", 3_250_000, 1)?;
                let a = repos::account_upsert(
                    c,
                    &state.db,
                    &actor,
                    json!({"name":"Visa","kind":"card","currency":"USD","last4":"1234"}),
                )?;
                Ok(a["id"].as_str().unwrap().to_string())
            })
            .unwrap();
        // 65,00 BYN arrive on the USD card.
        d.step = Step::Account;
        d.amount = 6500;
        d.account = usd.clone();
        d.step = Step::Currency;
        assert!(accepts(&d, "cur:BYN") && !accepts(&d, "pick:x"));
        let (_, keys) = view(state, &d, &ctx).unwrap();
        let first = &keys["inline_keyboard"][0][0];
        assert!(first["text"].as_str().unwrap().contains("USD"));
        assert!(keys.to_string().contains("cur:BYN"));
        d.currency = Some("BYN".into());
        d.step = Step::ConvAmount;
        // No BSB quote cached in tests → NBRB fallback (3.25 on 2026-11-04).
        crate::block_on(prepare_fx(state, &mut d));
        let fx = d.fx.clone().unwrap();
        assert_eq!(
            (fx.amount, fx.kind.as_str(), fx.fallback, fx.nbrb),
            (2000, "nbrb", true, None)
        );
        let (text, keys) = view(state, &d, &ctx).unwrap();
        assert!(text.contains("BSB rate unavailable"));
        assert!(text.contains("USD?") && keys.to_string().contains("conv:rate"));
        assert_eq!(back_step(&d), Step::Currency);
        assert!(!apply_text(&mut d, "ru", "abc"));
        assert!(apply_text(&mut d, "ru", "19,90"));
        assert_eq!((d.converted, d.step), (Some(1990), Step::Category));
        assert_eq!(back_step(&d), Step::ConvAmount);
        d.step = Step::Review;
        let (text, _) = view(state, &d, &ctx).unwrap();
        assert!(text.contains("65,00\u{a0}BYN") && text.contains("19,90\u{a0}USD"));
        persist_entry(state, &ctx, 42, &mut d, None).unwrap();
        state
            .db
            .with_conn(|c| {
                let (amount, orig, cur): (i64, i64, String) = c.query_row(
                    "SELECT amount_minor, orig_amount_minor, orig_currency FROM transactions",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )?;
                assert_eq!((amount, orig, cur.as_str()), (1990, 6500, "BYN"));
                let src: Option<String> =
                    c.query_row("SELECT rate_source FROM transactions", [], |r| r.get(0))?;
                assert_eq!(src.as_deref(), Some("manual"));
                Ok(())
            })
            .unwrap();
        let row = state
            .db
            .with_conn(|c| finance_storage::db::row_json(c, "transactions", &d.id))
            .unwrap()
            .unwrap();
        let mut edit = draft_from_row(&row, false);
        assert_eq!(
            (edit.amount, edit.currency.as_deref(), edit.converted),
            (6500, Some("BYN"), Some(1990))
        );
        // Editing the amount asks for the account amount again.
        edit.editing = true;
        edit.step = Step::Amount;
        assert!(apply_text(&mut edit, "ru", "70"));
        assert_eq!((edit.step, edit.converted), (Step::ConvAmount, None));
        edit.step = Step::Review;
        assert!(persist_entry(state, &ctx, 42, &mut edit, None).is_err());
    }

    #[test]
    fn receipt_uses_exact_id_and_failure_keeps_draft() {
        let f = Fixture::new();
        let state = f.state();
        let (ctx, mut d) = setup(&f);
        store(state, 42, &d).unwrap();
        let mut bad = d.clone();
        bad.category = Some("missing".into());
        assert!(persist_entry(state, &ctx, 42, &mut bad, None).is_err());
        assert_eq!(load(state, 42).unwrap().step, Step::Review);
        persist_entry(state, &ctx, 42, &mut d, Some(b"receipt-test")).unwrap();
        state
            .db
            .with_conn(|c| {
                let id: String =
                    c.query_row("SELECT transaction_id FROM attachments", [], |r| r.get(0))?;
                assert_eq!(id, d.id);
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn goals_are_editable() {
        let f = Fixture::new();
        let state = f.state();
        let (ctx, _) = setup(&f);
        let id = state
            .db
            .with_conn(|c| {
                let g = repos::goal_upsert(
                    c,
                    &state.db,
                    &bot_actor(state, &ctx),
                    json!({"name":"Trip","targetMinor":100000}),
                )?;
                Ok(g["id"].as_str().unwrap().to_string())
            })
            .unwrap();
        let mut d = Draft {
            step: Step::GoalInput,
            goal: Some(id.clone()),
            goal_op: "add".into(),
            ..Draft::default()
        };
        assert!(!goal_input(state, &ctx, &mut d, "abc").unwrap());
        assert!(goal_input(state, &ctx, &mut d, "400").unwrap());
        assert_eq!(d.step, Step::Goal);
        d.goal_op = "sub".into();
        assert!(goal_input(state, &ctx, &mut d, "1000").unwrap());
        assert_eq!(count(state, "SELECT current_minor FROM goals"), 0);
        d.goal_op = "rename".into();
        assert!(goal_input(state, &ctx, &mut d, "Sea").unwrap());
        let (text, _) = view(state, &d, &ctx).unwrap();
        assert!(text.contains("Sea") && text.contains("▱▱▱▱▱▱▱▱▱▱"));
    }

    #[test]
    fn rendering_favourites_and_locales() {
        let f = Fixture::new();
        let state = f.state();
        let (mut ctx, mut d) = setup(&f);
        let cat = d.category.clone().unwrap();
        persist_entry(state, &ctx, 42, &mut d.clone(), None).unwrap();
        for lang in ["ru", "be", "en"] {
            ctx.lang = lang.into();
            for step in [
                Step::Menu,
                Step::Balance,
                Step::Rates,
                Step::Summary,
                Step::History,
                Step::Goals,
                Step::Help,
                Step::Review,
                Step::Edit,
                Step::Time,
            ] {
                d.step = step;
                d.period = "month".into();
                let (text, keys) = view(state, &d, &ctx).unwrap();
                if step == Step::Menu {
                    assert!(text.contains("&lt;Alice&gt;"));
                }
                if step == Step::Review {
                    assert!(text.contains("🔴 −12,50") && text.contains("🛒 Food"));
                }
                for row in keys["inline_keyboard"].as_array().unwrap() {
                    for b in row.as_array().unwrap() {
                        assert!(b["callback_data"].as_str().unwrap().len() <= 64);
                    }
                }
            }
        }
        state
            .db
            .with_conn(|c| {
                for n in 0..12 {
                    repos::category_upsert(
                        c,
                        &state.db,
                        &bot_actor(state, &ctx),
                        json!({"name":format!("Category {n}"),"kind":"expense"}),
                    )?;
                }
                Ok(())
            })
            .unwrap();
        d.step = Step::Category;
        let all = choices(state, &d).unwrap();
        assert_eq!(all[0]["id"], cat.as_str());
        assert_eq!(all[0]["fav"], true);
        let (_, first) = view(state, &d, &ctx).unwrap();
        assert!(first.to_string().contains("page:1") && first.to_string().contains("⭐"));
        d.page = 1;
        let (_, last) = view(state, &d, &ctx).unwrap();
        assert!(last.to_string().contains("page:0"));
        d.step = Step::ToAccount;
        assert!(choices(state, &d).unwrap().is_empty());
        assert!(parse_minor("9223372036854775807").is_none());
    }

    fn style_of(keys: &Value, action: &str) -> Option<String> {
        keys["inline_keyboard"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|r| r.as_array().unwrap())
            .find(|b| {
                b["callback_data"]
                    .as_str()
                    .is_some_and(|c| c.ends_with(&format!(":{action}")))
            })
            .unwrap_or_else(|| panic!("no button {action}"))["style"]
            .as_str()
            .map(str::to_string)
    }

    #[test]
    fn info_screens_have_one_blank_line_after_heading() {
        let f = Fixture::new();
        let state = f.state();
        let (ctx, mut d) = setup(&f);
        for (step, heading) in [
            (Step::Summary, "📊 Summary"),
            (Step::Rates, "💱 NBRB rates"),
        ] {
            d.step = step;
            let (text, _) = view(state, &d, &ctx).unwrap();
            assert!(
                text.contains(&format!("<b>{heading}</b>\n\n")) && !text.contains("</b>\n\n\n"),
                "{text}"
            );
        }
    }

    #[test]
    fn comment_is_a_quote_and_stays_escaped() {
        let f = Fixture::new();
        let state = f.state();
        let (ctx, mut d) = setup(&f);
        d.comment = "milk <b> & bread".into();
        let (text, _) = view(state, &d, &ctx).unwrap();
        assert!(text.contains("<blockquote>milk &lt;b&gt; &amp; bread</blockquote>"));
        assert!(text.contains("Note: <blockquote>"));
    }

    #[test]
    fn menu_buttons_carry_styles() {
        let f = Fixture::new();
        let state = f.state();
        let (ctx, mut d) = setup(&f);
        d.step = Step::Menu;
        let (_, keys) = view(state, &d, &ctx).unwrap();
        assert_eq!(style_of(&keys, "kind:expense").as_deref(), Some("danger"));
        assert_eq!(style_of(&keys, "kind:income").as_deref(), Some("success"));
        assert_eq!(style_of(&keys, "kind:transfer").as_deref(), Some("primary"));
        for nav in [
            "balance", "summary", "history", "goals", "rates", "undo", "help", "settings",
        ] {
            assert_eq!(style_of(&keys, nav).as_deref(), Some("primary"), "{nav}");
        }
        let reply = reply_keyboard("en");
        let row = &reply["keyboard"][0];
        assert_eq!(row[0]["style"], "danger");
        assert_eq!(row[1]["style"], "success");
        assert_eq!(reply["keyboard"][1][0]["style"], "primary");
    }

    #[test]
    fn wizard_action_buttons_carry_styles() {
        let f = Fixture::new();
        let state = f.state();
        let (ctx, mut d) = setup(&f);
        let styled = |d: &Draft, action: &str| {
            let (_, keys) = view(state, d, &ctx).unwrap();
            style_of(&keys, action)
        };
        assert_eq!(styled(&d, "save").as_deref(), Some("success"));
        assert_eq!(styled(&d, "cancel").as_deref(), Some("danger"));
        assert_eq!(styled(&d, "edit").as_deref(), Some("primary"));
        assert_eq!(styled(&d, "back").as_deref(), Some("primary"));
        d.step = Step::Time;
        assert_eq!(styled(&d, "save_now").as_deref(), Some("success"));
        assert_eq!(styled(&d, "time:now").as_deref(), Some("primary"));
        d.step = Step::Cancel;
        assert_eq!(styled(&d, "discard").as_deref(), Some("danger"));
        assert_eq!(styled(&d, "continue").as_deref(), Some("primary"));
        d.step = Step::Undo;
        d.undo_id = Some("x".into());
        assert_eq!(styled(&d, "undo_yes").as_deref(), Some("danger"));
    }

    #[test]
    fn tx_and_goal_buttons_carry_styles() {
        let f = Fixture::new();
        let state = f.state();
        let (ctx, mut d) = setup(&f);
        let styled = |d: &Draft, action: &str| {
            let (_, keys) = view(state, d, &ctx).unwrap();
            style_of(&keys, action)
        };
        d.step = Step::TxView;
        d.tx = Some("missing".into());
        assert_eq!(styled(&d, "txedit").as_deref(), Some("primary"));
        assert_eq!(styled(&d, "txdel").as_deref(), Some("danger"));
        d.step = Step::TxDelete;
        assert_eq!(styled(&d, "txdel_yes").as_deref(), Some("danger"));
        let id = state
            .db
            .with_conn(|c| {
                let g = repos::goal_upsert(
                    c,
                    &state.db,
                    &bot_actor(state, &ctx),
                    json!({"name":"Trip","targetMinor":100000}),
                )?;
                Ok(g["id"].as_str().unwrap().to_string())
            })
            .unwrap();
        d.step = Step::Goal;
        d.goal = Some(id);
        assert_eq!(styled(&d, "gop:add").as_deref(), Some("success"));
        for (action, style) in [
            ("gop:sub", "danger"),
            ("gop:archive", "danger"),
            ("gop:target", "primary"),
            ("gop:rename", "primary"),
        ] {
            assert_eq!(styled(&d, action).as_deref(), Some(style), "{action}");
        }
    }

    #[test]
    fn pagination_row_is_stable() {
        let mut d = Draft {
            revision: 7,
            ..Draft::default()
        };
        let pages = |d: &Draft, len: usize| {
            let mut keys = Vec::new();
            push_pages(d, len, &mut keys);
            keys
        };
        let keys = pages(&d, PAGE + 1);
        assert_eq!(keys[0].len(), 2);
        assert!(keys[0][0].disabled && !keys[0][1].disabled);
        assert_eq!(keys[0][1].action, "7:page:1");
        d.page = 1;
        let keys = pages(&d, PAGE + 1);
        assert!(!keys[0][0].disabled && keys[0][1].disabled);
        assert_eq!(keys[0][0].action, "7:page:0");
        let keys = pages(&d, 2 * PAGE + 1);
        assert!(!keys[0][0].disabled && !keys[0][1].disabled);
        assert!(pages(&d, PAGE).is_empty());
        assert!(pages(&d, 0).is_empty());
    }

    #[test]
    fn settings_command_and_screen() {
        assert_eq!(command("/settings"), Some("settings"));
        assert_eq!(command("/настройки"), Some("settings"));
        assert_eq!(command("/settings@FinanceBot"), Some("settings"));
        let mut d = Draft {
            step: Step::Settings,
            ..Draft::default()
        };
        assert!(accepts(&d, "ask_owner:off") && accepts(&d, "ask_owner:on"));
        assert!(accepts(&d, "menu") && !accepts(&d, "cancel") && !accepts(&d, "save"));
        let menu = Draft::default();
        assert!(accepts(&menu, "settings"));
        d.step = Step::Menu;
        assert_eq!(
            back_step(&Draft {
                step: Step::Settings,
                ..Draft::default()
            }),
            Step::Menu
        );
    }

    #[test]
    fn step_numbers_shift_without_owner_question() {
        let mut d = Draft {
            step: Step::Date,
            ..Draft::default()
        };
        assert_eq!((step_number(&d), total_steps(&d)), (6, 10));
        d.ask_owner = false;
        assert_eq!((step_number(&d), total_steps(&d)), (5, 9));
        d.step = Step::Time;
        assert_eq!(step_number(&d), 6);
        d.step = Step::Photo;
        assert_eq!(step_number(&d), 8);
        d.step = Step::Review;
        assert_eq!(step_number(&d), 9);
        d.ask_owner = true;
        assert_eq!(step_number(&d), 10);
    }

    #[test]
    fn back_from_date_skips_owner_when_off() {
        // Expense: date goes back to the category.
        let mut d = Draft {
            step: Step::Date,
            ask_owner: false,
            ..Draft::default()
        };
        assert_eq!(back_step(&d), Step::Category);
        // Transfer: back to the recipient or to the credited amount.
        d.kind = "transfer".into();
        assert_eq!(back_step(&d), Step::ToAccount);
        d.credited = Some(200);
        assert_eq!(back_step(&d), Step::ToAmount);
        // With the question on nothing changes.
        d.ask_owner = true;
        assert_eq!(back_step(&d), Step::Spender);
        // fresh() keeps the flag across draft resets.
        let fresh = Draft {
            ask_owner: false,
            ..Draft::default()
        }
        .fresh();
        assert!(!fresh.ask_owner);
    }

    #[test]
    fn old_drafts_default_to_asking() {
        let d: Draft = serde_json::from_value(json!({"step": "Menu"})).unwrap();
        assert!(d.ask_owner);
    }

    #[test]
    fn expense_skips_owner_step_when_off() {
        let f = Fixture::new();
        let state = f.state();
        let (ctx, mut d) = setup(&f);
        let cat = d.category.clone().unwrap();
        // The real flow assigns the author when the entry starts (open_screen).
        d.spender = ctx.db_user.clone();
        // With the question on the category leads to the owner step.
        d.step = Step::Category;
        crate::block_on(action_apply(
            state,
            &ctx,
            42,
            &mut d,
            &format!("pick:{cat}"),
        ))
        .unwrap();
        assert_eq!(d.step, Step::Spender);
        // Off: straight to the date, owner stays with the linked user.
        let mut off = Draft {
            ask_owner: false,
            step: Step::Category,
            ..d.clone()
        };
        crate::block_on(action_apply(
            state,
            &ctx,
            42,
            &mut off,
            &format!("pick:{cat}"),
        ))
        .unwrap();
        assert_eq!(off.step, Step::Date);
        assert_eq!(off.spender.as_deref(), ctx.db_user.as_deref());
        // Editing a category still returns to the review card either way.
        let mut edit = Draft {
            ask_owner: false,
            step: Step::Category,
            editing: true,
            ..d.clone()
        };
        crate::block_on(action_apply(
            state,
            &ctx,
            42,
            &mut edit,
            &format!("pick:{cat}"),
        ))
        .unwrap();
        assert_eq!(edit.step, Step::Review);
        // The owner stays editable from the review card even when the question is off.
        crate::block_on(action_apply(state, &ctx, 42, &mut edit, "edit:spender")).unwrap();
        assert_eq!(edit.step, Step::Spender);
    }

    #[test]
    fn transfer_skips_owner_step_when_off() {
        let f = Fixture::new();
        let state = f.state();
        let (ctx, mut d) = setup(&f);
        let byn = add_account(state, &ctx, "card", "BYN");
        let usd = add_account(state, &ctx, "card", "USD");
        d.ask_owner = false;
        d.kind = "transfer".into();
        // Same currency: the recipient pick leads straight to the date.
        d.step = Step::ToAccount;
        crate::block_on(action_apply(
            state,
            &ctx,
            42,
            &mut d,
            &format!("pick:{byn}"),
        ))
        .unwrap();
        assert_eq!(d.step, Step::Date);
        // Cross-currency: the credited amount (typed or rate-picked) does the same.
        d.step = Step::ToAccount;
        crate::block_on(action_apply(
            state,
            &ctx,
            42,
            &mut d,
            &format!("pick:{usd}"),
        ))
        .unwrap();
        assert_eq!(d.step, Step::ToAmount);
        assert!(apply_text(&mut d, "en", "100"));
        assert_eq!(d.step, Step::Date);
    }

    #[test]
    fn view_setting_is_per_user() {
        let f = Fixture::new();
        let state = f.state();
        let (ctx, mut d) = setup(&f);
        let user = ctx.db_user.clone().unwrap();
        assert!(rich_view(state, Some(&user)) && rich_view(state, None));
        d.step = Step::Settings;
        assert!(accepts(&d, "view:classic") && accepts(&d, "view:rich"));
        let (text, keys) = view(state, &d, &ctx).unwrap();
        assert!(text.contains("Bot look: <b>new</b>"));
        assert!(keys.to_string().contains("view:classic"));
        crate::block_on(action_apply(state, &ctx, 42, &mut d, "view:classic")).unwrap();
        assert!(!d.rich && !rich_view(state, Some(&user)));
        assert!(rich_view(state, Some(&"another-user".to_string())));
        let (text, keys) = view(state, &d, &ctx).unwrap();
        assert!(text.contains("Bot look: <b>classic</b>"));
        assert!(keys.to_string().contains("view:rich"));
        crate::block_on(action_apply(state, &ctx, 42, &mut d, "view:rich")).unwrap();
        assert!(d.rich && rich_view(state, Some(&user)));
    }

    #[test]
    fn ask_owner_setting_is_per_user() {
        let f = Fixture::new();
        let state = f.state();
        let (ctx, mut d) = setup(&f);
        let user = ctx.db_user.clone().unwrap();
        // Default on, independent per user, on for unlinked chats.
        assert!(ask_owner(state, Some(&user)));
        assert!(ask_owner(state, Some(&"another-user".to_string())));
        assert!(ask_owner(state, None));
        // The toggle writes the setting, flips the draft and confirms.
        d.step = Step::Settings;
        crate::block_on(action_apply(state, &ctx, 42, &mut d, "ask_owner:off")).unwrap();
        assert!(!d.ask_owner);
        assert_eq!(d.notice, tr("en", "setting_saved"));
        assert!(!ask_owner(state, Some(&user)));
        assert!(ask_owner(state, Some(&"another-user".to_string())));
        // Back on, same round trip.
        crate::block_on(action_apply(state, &ctx, 42, &mut d, "ask_owner:on")).unwrap();
        assert!(d.ask_owner);
        assert!(ask_owner(state, Some(&user)));
    }
}
