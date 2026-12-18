//! 钱来钱往 (finance). Money is integer cents in the row's currency; currencies are never mixed
//! except for total assets, which converts balances with CNY rates.
//! - Accounts hold one currency each. Balances, rates and a broker's holdings are dated snapshots
//!   (更新余额 / 更新持仓 on some day). Total assets on a day with any balance = each account's latest
//!   balance up to that day (a closed account stops counting after its last one) × the latest rate
//!   up to that day.
//! - Holdings: quantity × unit price (currency units, not cents) = market value.
//! - 收支 entries: flow out / in, amount, currency, day (… `end_day` for a period: 记小额 before v0.8,
//!   kept and spread as ever; no new ones from the page), 分类.
//!   Monthly sums spread a period's amount evenly over its days (`spread`). No account.
//! - 固定支出 (`fin_fixed`): on `next_day` an entry is posted and `next_day` moves on by the rule
//!   (`post_due`: on create / update, and from the daily sweep). Entries keep `fixed_id`.
//! - Budgets: monthly amount per 支出分类 + currency.
//! 分类 = kinds.rs modules "fin_out" (支出) / "fin_in" (收入).

use super::common::{self, err, gone, is_false, NOW, some, str_enum};
use super::kinds;
use super::todo::today;
use crate::AppState;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use tauri::State;

pub mod import;

pub(crate) mod flows;
mod transfer;
pub use flows::*;
pub use transfer::*;

pub const KEY: &str = "finance";
pub const LABEL: &str = "钱来钱往";
pub const OUT_KINDS: &str = "fin_out";
pub const IN_KINDS: &str = "fin_in";
const MAX_CENTS: i64 = 1_000_000_000_000; // 100 亿

str_enum!(Currency, default = Cny, {
    Cny => "CNY",
    Sgd => "SGD",
    Hkd => "HKD",
    Usd => "USD",
    Jpy => "JPY",
});

str_enum!(AccountKind, default = Bank, {
    Bank => "bank",
    Wallet => "wallet",
    Broker => "broker",
});

str_enum!(Flow, default = Out, {
    Out => "out",
    In => "in",
});

impl Flow {
    pub(crate) fn kinds_module(self) -> &'static str {
        match self {
            Flow::Out => OUT_KINDS,
            Flow::In => IN_KINDS,
        }
    }
}

pub(crate) fn check_amount(n: i64, what: &str) -> Result<(), String> {
    if !(1..=MAX_CENTS).contains(&n) {
        return Err(format!("{what}要大于 0"));
    }
    Ok(())
}

pub(crate) fn check_day(d: &str, what: &str) -> Result<(), String> {
    common::check_date(&Some(d.to_string()), what)
}

/// v7 and older files dated snapshots by month (`YYYY-MM`): read as that month's last day.
fn day_or_month_end(s: &str) -> String {
    let s = s.trim();
    if s.len() == 7 && s.as_bytes()[4] == b'-' {
        if let (Ok(y), Ok(m)) = (s[..4].parse::<i64>(), s[5..].parse::<u32>()) {
            if (1..=12).contains(&m) {
                return format!("{s}-{:02}", common::days_in_month(y, m));
            }
        }
    }
    s.to_string()
}

// ---------- accounts ----------

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: i64,
    pub name: String,
    pub kind: AccountKind,
    pub currency: Currency,
    pub closed: bool,
    pub note: Option<String>,
    pub sort_order: i64,
    pub created_at: String,
    pub updated_at: String,
    /// Latest snapshot.
    pub last_day: Option<String>,
    pub last_amount: Option<i64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AccountPatch {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub kind: Option<AccountKind>,
    #[serde(default)]
    pub currency: Option<Currency>,
    #[serde(default)]
    pub closed: Option<bool>,
    #[serde(default, deserialize_with = "some")]
    pub note: Option<Option<String>>,
}

const ACCOUNT_SQL: &str = "SELECT a.id, a.name, a.kind, a.currency, a.closed, a.note, a.sort_order, a.created_at, a.updated_at,
    b.day, b.amount
  FROM fin_accounts a
  LEFT JOIN fin_balances b ON b.id = (SELECT id FROM fin_balances WHERE account_id = a.id ORDER BY day DESC LIMIT 1)";

fn account_row(r: &Row) -> rusqlite::Result<Account> {
    Ok(Account {
        id: r.get(0)?,
        name: r.get(1)?,
        kind: r.get(2)?,
        currency: r.get(3)?,
        closed: r.get(4)?,
        note: r.get(5)?,
        sort_order: r.get(6)?,
        created_at: r.get(7)?,
        updated_at: r.get(8)?,
        last_day: r.get(9)?,
        last_amount: r.get(10)?,
    })
}

pub fn accounts(conn: &Connection) -> Result<Vec<Account>, String> {
    let mut st = conn.prepare(&format!("{ACCOUNT_SQL} ORDER BY a.sort_order, a.id")).map_err(err)?;
    let rows = st.query_map([], account_row).map_err(err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(err)
}

pub fn account(conn: &Connection, id: i64) -> Result<Account, String> {
    conn.query_row(&format!("{ACCOUNT_SQL} WHERE a.id = ?1"), [id], account_row)
        .optional()
        .map_err(err)?
        .ok_or_else(|| gone("账户"))
}

fn clean_account_name(conn: &Connection, name: &str, except: Option<i64>) -> Result<String, String> {
    let name = common::require(name, "账户名", 30)?;
    let dup: i64 = conn
        .query_row("SELECT count(*) FROM fin_accounts WHERE name = ?1 AND id != coalesce(?2, -1)", params![name, except], |r| r.get(0))
        .map_err(err)?;
    if dup > 0 {
        return Err(format!("已经有叫「{name}」的账户了"));
    }
    Ok(name)
}

pub fn create_account(conn: &Connection, p: AccountPatch) -> Result<Account, String> {
    let name = clean_account_name(conn, p.name.as_deref().unwrap_or_default(), None)?;
    let currency = p.currency.ok_or("请选择币种")?;
    let note = common::clean(p.note.flatten());
    common::check_len(&note, "备注", 1000)?;
    conn.execute(
        "INSERT INTO fin_accounts (name, kind, currency, closed, note, sort_order)
         VALUES (?1, ?2, ?3, ?4, ?5, (SELECT coalesce(max(sort_order), 0) + 1 FROM fin_accounts))",
        params![name, p.kind.unwrap_or_default(), currency, p.closed.unwrap_or(false), note],
    )
    .map_err(err)?;
    account(conn, conn.last_insert_rowid())
}

fn account_used(conn: &Connection, id: i64) -> Result<bool, String> {
    let n: i64 = conn
        .query_row(
            "SELECT (SELECT count(*) FROM fin_balances WHERE account_id = ?1) + (SELECT count(*) FROM fin_holdings WHERE account_id = ?1)",
            [id],
            |r| r.get(0),
        )
        .map_err(err)?;
    Ok(n > 0)
}

pub fn update_account(conn: &Connection, id: i64, p: AccountPatch) -> Result<Account, String> {
    let old = account(conn, id)?;
    let name = match &p.name {
        Some(n) => clean_account_name(conn, n, Some(id))?,
        None => old.name.clone(),
    };
    let currency = p.currency.unwrap_or(old.currency);
    if currency != old.currency && account_used(conn, id)? {
        return Err("这个账户已经有记录了，不能改币种；可以新建一个账户".into());
    }
    let kind = p.kind.unwrap_or(old.kind);
    if old.kind == AccountKind::Broker && kind != AccountKind::Broker {
        let n: i64 = conn.query_row("SELECT count(*) FROM fin_holdings WHERE account_id = ?1", [id], |r| r.get(0)).map_err(err)?;
        if n > 0 {
            return Err("这个账户记过持仓，不能改成其他类型".into());
        }
    }
    let note = match p.note {
        Some(n) => common::clean(n),
        None => old.note.clone(),
    };
    common::check_len(&note, "备注", 1000)?;
    conn.execute(
        &format!("UPDATE fin_accounts SET name = ?1, kind = ?2, currency = ?3, closed = ?4, note = ?5, updated_at = {NOW} WHERE id = ?6"),
        params![name, kind, currency, p.closed.unwrap_or(old.closed), note, id],
    )
    .map_err(err)?;
    account(conn, id)
}

/// Deletes the account with its balances and holdings.
pub fn delete_account(conn: &Connection, id: i64) -> Result<(), String> {
    match conn.execute("DELETE FROM fin_accounts WHERE id = ?1", [id]).map_err(err)? {
        0 => Err(gone("账户")),
        _ => Ok(()),
    }
}

// ---------- balances, rates, total assets ----------

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Balance {
    pub account_id: i64,
    pub day: String,
    pub amount: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rate {
    pub day: String,
    pub currency: Currency,
    pub rate: f64,
}

/// Total assets on one day that has any balance.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DayTotal {
    pub day: String,
    /// In CNY cents; None while a currency has no rate yet.
    pub total_cny: Option<i64>,
    /// Currencies with balances but no rate up to that day.
    pub missing: Vec<Currency>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Assets {
    pub balances: Vec<Balance>,
    pub rates: Vec<Rate>,
    /// Days with any balance, oldest first.
    pub totals: Vec<DayTotal>,
}

pub fn assets(conn: &Connection) -> Result<Assets, String> {
    let mut st = conn.prepare("SELECT account_id, day, amount FROM fin_balances ORDER BY day, account_id").map_err(err)?;
    let balances: Vec<Balance> = st
        .query_map([], |r| Ok(Balance { account_id: r.get(0)?, day: r.get(1)?, amount: r.get(2)? }))
        .map_err(err)?
        .collect::<Result<_, _>>()
        .map_err(err)?;
    let mut st = conn.prepare("SELECT day, currency, rate FROM fin_rates ORDER BY day, currency").map_err(err)?;
    let rates: Vec<Rate> = st
        .query_map([], |r| Ok(Rate { day: r.get(0)?, currency: r.get(1)?, rate: r.get(2)? }))
        .map_err(err)?
        .collect::<Result<_, _>>()
        .map_err(err)?;
    let accs = accounts(conn)?;
    let mut days: Vec<&str> = balances.iter().map(|b| b.day.as_str()).collect();
    days.dedup();
    let (mut bi, mut ri) = (0, 0);
    let mut balance: HashMap<i64, i64> = HashMap::new();
    let mut rate: HashMap<&str, f64> = HashMap::new();
    let mut totals = Vec::with_capacity(days.len());
    for day in days {
        while bi < balances.len() && balances[bi].day.as_str() <= day {
            balance.insert(balances[bi].account_id, balances[bi].amount);
            bi += 1;
        }
        while ri < rates.len() && rates[ri].day.as_str() <= day {
            rate.insert(rates[ri].currency.as_str(), rates[ri].rate);
            ri += 1;
        }
        let mut sum = 0;
        let mut missing = Vec::new();
        for a in &accs {
            let Some(&amount) = balance.get(&a.id) else { continue };
            if a.closed && a.last_day.as_deref().is_some_and(|last| last < day) {
                continue;
            }
            match if a.currency == Currency::Cny { Some(1.0) } else { rate.get(a.currency.as_str()).copied() } {
                Some(r) => sum += (amount as f64 * r).round() as i64,
                None if !missing.contains(&a.currency) => missing.push(a.currency),
                None => {}
            }
        }
        totals.push(DayTotal { day: day.to_string(), total_cny: missing.is_empty().then_some(sum), missing });
    }
    Ok(Assets { balances, rates, totals })
}

/// 1 unit of `c` in CNY as of `day` (the latest rate up to it; CNY = 1).
pub fn rate_on(rates: &[Rate], c: Currency, day: &str) -> Option<f64> {
    if c == Currency::Cny {
        return Some(1.0);
    }
    rates.iter().filter(|r| r.currency == c && r.day.as_str() <= day).max_by(|a, b| a.day.cmp(&b.day)).map(|r| r.rate)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BalanceInput {
    pub account_id: i64,
    /// None = no snapshot for this account that day.
    pub amount: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RateInput {
    pub currency: Currency,
    pub rate: Option<f64>,
}

fn check_rate(rate: f64) -> Result<(), String> {
    if !(rate.is_finite() && rate > 0.0 && rate < 10_000.0) {
        return Err("汇率要大于 0".into());
    }
    Ok(())
}

/// 更新余额: one day's balances and rates in one go (None clears that row).
pub fn save_balances(conn: &Connection, day: &str, balances: &[BalanceInput], rates: &[RateInput]) -> Result<(), String> {
    check_day(day, "日期")?;
    let tx = common::Tx::begin(conn)?;
    for b in balances {
        account(&tx, b.account_id)?;
        match b.amount {
            Some(a) => {
                if a.abs() > MAX_CENTS {
                    return Err("余额太大了".into());
                }
                tx.execute(
                    &format!(
                        "INSERT INTO fin_balances (account_id, day, amount) VALUES (?1, ?2, ?3)
                         ON CONFLICT(account_id, day) DO UPDATE SET amount = excluded.amount, updated_at = {NOW}"
                    ),
                    params![b.account_id, day, a],
                )
                .map_err(err)?;
            }
            None => {
                tx.execute("DELETE FROM fin_balances WHERE account_id = ?1 AND day = ?2", params![b.account_id, day]).map_err(err)?;
            }
        }
    }
    for r in rates {
        if r.currency == Currency::Cny {
            continue;
        }
        match r.rate {
            Some(v) => {
                check_rate(v)?;
                tx.execute(
                    &format!(
                        "INSERT INTO fin_rates (day, currency, rate) VALUES (?1, ?2, ?3)
                         ON CONFLICT(day, currency) DO UPDATE SET rate = excluded.rate, updated_at = {NOW}"
                    ),
                    params![day, r.currency, v],
                )
                .map_err(err)?;
            }
            None => {
                tx.execute("DELETE FROM fin_rates WHERE day = ?1 AND currency = ?2", params![day, r.currency]).map_err(err)?;
            }
        }
    }
    tx.commit().map_err(err)
}

// ---------- holdings ----------

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Holding {
    pub id: i64,
    pub account_id: i64,
    pub day: String,
    pub name: String,
    pub quantity: f64,
    /// Unit price in the account's currency (not cents).
    pub price: f64,
    /// Market value in cents = quantity × price.
    pub value: i64,
}

fn market_value(quantity: f64, price: f64) -> i64 {
    (quantity * price * 100.0).round() as i64
}

/// All broker holdings, by account, day, then row order.
pub fn holdings(conn: &Connection) -> Result<Vec<Holding>, String> {
    let mut st = conn
        .prepare("SELECT id, account_id, day, name, quantity, price FROM fin_holdings ORDER BY account_id, day, sort_order, id")
        .map_err(err)?;
    let rows = st
        .query_map([], |r| {
            let (quantity, price): (f64, f64) = (r.get(4)?, r.get(5)?);
            Ok(Holding { id: r.get(0)?, account_id: r.get(1)?, day: r.get(2)?, name: r.get(3)?, quantity, price, value: market_value(quantity, price) })
        })
        .map_err(err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(err)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HoldingInput {
    pub name: String,
    pub quantity: f64,
    pub price: f64,
}

fn check_holding(h: &HoldingInput) -> Result<String, String> {
    let name = common::require(&h.name, "持仓名称", 50)?;
    if !(h.quantity.is_finite() && h.quantity > 0.0) {
        return Err(format!("「{name}」的数量要大于 0"));
    }
    if !(h.price.is_finite() && h.price >= 0.0) {
        return Err(format!("「{name}」的单价不对"));
    }
    if market_value(h.quantity, h.price) > MAX_CENTS {
        return Err(format!("「{name}」的市值太大了"));
    }
    Ok(name)
}

/// Replaces one broker account's holdings on one day.
pub fn save_holdings(conn: &Connection, account_id: i64, day: &str, rows: &[HoldingInput]) -> Result<(), String> {
    check_day(day, "日期")?;
    if account(conn, account_id)?.kind != AccountKind::Broker {
        return Err("只有券商账户能记持仓".into());
    }
    let tx = common::Tx::begin(conn)?;
    tx.execute("DELETE FROM fin_holdings WHERE account_id = ?1 AND day = ?2", params![account_id, day]).map_err(err)?;
    for (i, h) in rows.iter().enumerate() {
        let name = check_holding(h)?;
        tx.execute(
            "INSERT INTO fin_holdings (account_id, day, name, quantity, price, sort_order) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![account_id, day, name, h.quantity, h.price, i as i64 + 1],
        )
        .map_err(err)?;
    }
    tx.commit().map_err(err)
}

// ---------- budgets & reports ----------

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Budget {
    pub kind_id: i64,
    pub currency: Currency,
    pub amount: i64,
}

pub fn budgets(conn: &Connection) -> Result<Vec<Budget>, String> {
    let mut st = conn
        .prepare("SELECT b.kind_id, b.currency, b.amount FROM fin_budgets b JOIN kinds k ON k.id = b.kind_id ORDER BY k.sort_order, b.currency")
        .map_err(err)?;
    let rows = st.query_map([], |r| Ok(Budget { kind_id: r.get(0)?, currency: r.get(1)?, amount: r.get(2)? })).map_err(err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(err)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BudgetInput {
    pub kind_id: i64,
    /// None = no budget.
    pub amount: Option<i64>,
}

/// Sets one currency's monthly budgets (listed 支出分类 only; others unchanged).
pub fn save_budgets(conn: &Connection, currency: Currency, rows: &[BudgetInput]) -> Result<(), String> {
    let tx = common::Tx::begin(conn)?;
    for b in rows {
        kinds::check(&tx, OUT_KINDS, Some(b.kind_id)).map_err(|_| "预算只能按支出分类设".to_string())?;
        match b.amount {
            Some(a) => {
                check_amount(a, "预算")?;
                tx.execute(
                    &format!(
                        "INSERT INTO fin_budgets (kind_id, currency, amount) VALUES (?1, ?2, ?3)
                         ON CONFLICT(kind_id, currency) DO UPDATE SET amount = excluded.amount, updated_at = {NOW}"
                    ),
                    params![b.kind_id, currency, a],
                )
                .map_err(err)?;
            }
            None => {
                tx.execute("DELETE FROM fin_budgets WHERE kind_id = ?1 AND currency = ?2", params![b.kind_id, currency]).map_err(err)?;
            }
        }
    }
    tx.commit().map_err(err)
}

/// Entry sums by month × currency × flow × 分类 (reports pick what they need). A period counts in
/// every month it covers, with that month's share of its amount (`spread`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Total {
    pub month: String,
    pub currency: Currency,
    pub flow: Flow,
    pub kind_id: Option<i64>,
    pub amount: i64,
    pub count: i64,
}

pub fn totals(conn: &Connection) -> Result<Vec<Total>, String> {
    let mut st = conn.prepare("SELECT day, end_day, currency, flow, kind_id, CASE WHEN is_refund = 1 THEN -amount ELSE amount END FROM fin_entries").map_err(err)?;
    let rows = st
        .query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Currency>(2)?, r.get::<_, Flow>(3)?, r.get::<_, Option<i64>>(4)?, r.get::<_, i64>(5)?))
        })
        .map_err(err)?;
    // keyed by codes so the output sorts like the old GROUP BY (month, currency, flow, kind)
    let mut sums: BTreeMap<(String, &str, &str, Option<i64>), (Currency, Flow, i64, i64)> = BTreeMap::new();
    for row in rows {
        let (day, end_day, currency, flow, kind_id, amount) = row.map_err(err)?;
        let parts = match &end_day {
            Some(e) => spread(amount, &day, e),
            None => vec![(day[..7].to_string(), amount)],
        };
        for (month, part) in parts {
            let s = sums.entry((month, currency.as_str(), flow.as_str(), kind_id)).or_insert((currency, flow, 0, 0));
            s.2 += part;
            s.3 += 1;
        }
    }
    Ok(sums
        .into_iter()
        .map(|((month, _, _, kind_id), (currency, flow, amount, count))| Total { month, currency, flow, kind_id, amount, count })
        .collect())
}

// ---------- commands ----------

#[tauri::command]
pub fn fin_accounts(state: State<AppState>) -> Result<Vec<Account>, String> {
    state.with_db(|c| accounts(c))
}
#[tauri::command]
pub fn fin_account_create(state: State<AppState>, patch: AccountPatch) -> Result<Account, String> {
    state.with_undo("添加账户", |c| create_account(c, patch))
}
#[tauri::command]
pub fn fin_account_update(state: State<AppState>, id: i64, patch: AccountPatch) -> Result<Account, String> {
    state.with_undo("修改账户", |c| update_account(c, id, patch))
}
#[tauri::command]
pub fn fin_account_delete(state: State<AppState>, id: i64) -> Result<(), String> {
    state.with_undo("删除账户", |c| delete_account(c, id))
}
#[tauri::command]
pub fn fin_accounts_reorder(state: State<AppState>, ids: Vec<i64>) -> Result<(), String> {
    state.with_undo("调整顺序", |c| common::reorder(c, "fin_accounts", "1 = 1", &[], &ids))
}
#[tauri::command]
pub fn fin_assets(state: State<AppState>) -> Result<Assets, String> {
    state.with_db(|c| assets(c))
}
#[tauri::command]
pub fn fin_balances_save(state: State<AppState>, day: String, balances: Vec<BalanceInput>, rates: Vec<RateInput>) -> Result<(), String> {
    state.with_undo("更新余额", |c| save_balances(c, &day, &balances, &rates))
}
#[tauri::command]
pub fn fin_holdings(state: State<AppState>) -> Result<Vec<Holding>, String> {
    state.with_db(|c| holdings(c))
}
#[tauri::command]
pub fn fin_holdings_save(state: State<AppState>, account_id: i64, day: String, rows: Vec<HoldingInput>) -> Result<(), String> {
    state.with_undo("更新持仓", |c| save_holdings(c, account_id, &day, &rows))
}
#[tauri::command]
pub fn fin_entry_create(state: State<AppState>, patch: EntryPatch) -> Result<Entry, String> {
    state.with_undo("记一笔", |c| create_entry(c, patch))
}
#[tauri::command]
pub fn fin_entry_update(state: State<AppState>, id: i64, patch: EntryPatch) -> Result<Entry, String> {
    state.with_undo("修改记录", |c| update_entry(c, id, patch))
}
#[tauri::command]
pub fn fin_entry_delete(state: State<AppState>, id: i64) -> Result<(), String> {
    state.with_undo("删除记录", |c| delete_entry(c, id))
}
#[tauri::command]
pub fn fin_entries_update(state: State<AppState>, ids: Vec<i64>, patch: EntryPatch) -> Result<usize, String> {
    state.with_undo(&format!("修改 {} 笔记录", ids.len()), |c| update_entries(c, &ids, patch))
}
#[tauri::command]
pub fn fin_entries_delete(state: State<AppState>, ids: Vec<i64>) -> Result<usize, String> {
    state.with_undo(&format!("删除 {} 笔记录", ids.len()), |c| delete_entries(c, &ids))
}
#[tauri::command]
pub fn fin_fixed(state: State<AppState>) -> Result<Vec<Fixed>, String> {
    state.with_db(|c| fixed_list(c))
}
#[tauri::command]
pub fn fin_fixed_create(state: State<AppState>, patch: FixedPatch) -> Result<Fixed, String> {
    state.with_undo("添加固定支出", |c| create_fixed(c, patch, &today(c)?))
}
#[tauri::command]
pub fn fin_fixed_update(state: State<AppState>, id: i64, patch: FixedPatch) -> Result<Fixed, String> {
    state.with_undo("修改固定支出", |c| update_fixed(c, id, patch, &today(c)?))
}
#[tauri::command]
pub fn fin_fixed_delete(state: State<AppState>, id: i64) -> Result<(), String> {
    state.with_undo("删除固定支出", |c| delete_fixed(c, id))
}
#[tauri::command]
pub fn fin_fixed_reorder(state: State<AppState>, ids: Vec<i64>) -> Result<(), String> {
    state.with_undo("调整顺序", |c| common::reorder(c, "fin_fixed", "1 = 1", &[], &ids))
}
#[tauri::command]
pub fn fin_budgets(state: State<AppState>) -> Result<Vec<Budget>, String> {
    state.with_db(|c| budgets(c))
}
#[tauri::command]
pub fn fin_budgets_save(state: State<AppState>, currency: Currency, rows: Vec<BudgetInput>) -> Result<(), String> {
    state.with_undo("设预算", |c| save_budgets(c, currency, &rows))
}
#[tauri::command]
pub fn fin_totals(state: State<AppState>) -> Result<Vec<Total>, String> {
    state.with_db(|c| totals(c))
}

#[cfg(test)]
mod tests;
