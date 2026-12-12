//! 钱来钱往's part of the data file: accounts (with balances, holdings), rates, fixed, entries, budgets.

use super::*;

// v7 and older files: snapshots by `month`, holdings as `value` (+ optional quantity), entries and
// 固定支出 with an `account` (ignored now).

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BalanceRecord {
    #[serde(alias = "month")]
    pub day: String,
    pub amount: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HoldingRecord {
    #[serde(alias = "month")]
    pub day: String,
    pub name: String,
    #[serde(default)]
    pub quantity: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<f64>,
    /// v7 and older: market value in cents.
    #[serde(default, skip_serializing)]
    pub value: Option<i64>,
}

impl HoldingRecord {
    /// Old rows: price = value ÷ quantity (no quantity → 1 × value), as migration 18 did.
    fn input(&self) -> Result<HoldingInput, String> {
        let (quantity, price) = match (self.price, self.value) {
            (Some(p), _) => (self.quantity.ok_or_else(|| format!("「{}」缺少数量", self.name.trim()))?, p),
            (None, Some(v)) => match self.quantity.filter(|q| *q > 0.0) {
                Some(q) => (q, v as f64 / 100.0 / q),
                None => (1.0, v as f64 / 100.0),
            },
            (None, None) => return Err(format!("「{}」缺少单价", self.name.trim())),
        };
        Ok(HoldingInput { name: self.name.clone(), quantity, price })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AccountRecord {
    pub name: String,
    #[serde(default)]
    pub kind: AccountKind,
    pub currency: Currency,
    #[serde(default, skip_serializing_if = "is_false")]
    pub closed: bool,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub balances: Vec<BalanceRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holdings: Vec<HoldingRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RateRecord {
    #[serde(alias = "month")]
    pub day: String,
    pub currency: Currency,
    pub rate: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FixedRecord {
    pub name: String,
    #[serde(default)]
    pub flow: Flow,
    pub amount: i64,
    pub currency: Currency,
    #[serde(default)]
    pub category: Option<String>,
    /// v7 and older; ignored.
    #[allow(dead_code)]
    #[serde(default, skip_serializing)]
    pub account: Option<String>,
    pub rule: String,
    pub next_day: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub stopped: bool,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EntryRecord {
    #[serde(default, skip_serializing_if = "is_false")]
    pub is_refund: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refund_of: Option<usize>,
    #[serde(default)]
    pub flow: Flow,
    pub amount: i64,
    pub currency: Currency,
    pub day: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_day: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    /// v7 and older; ignored.
    #[allow(dead_code)]
    #[serde(default, skip_serializing)]
    pub account: Option<String>,
    /// Name of the 固定支出 that posted it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BudgetRecord {
    pub category: String,
    pub currency: Currency,
    pub amount: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FinanceRecord {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub imports: Vec<import::BatchRecord>,
    #[serde(default)]
    pub accounts: Vec<AccountRecord>,
    #[serde(default)]
    pub rates: Vec<RateRecord>,
    #[serde(default)]
    pub fixed: Vec<FixedRecord>,
    #[serde(default)]
    pub entries: Vec<EntryRecord>,
    #[serde(default)]
    pub budgets: Vec<BudgetRecord>,
}

impl FinanceRecord {
    /// Records counted in import summaries: accounts, 固定支出, entries, budgets.
    pub fn len(&self) -> usize {
        self.accounts.len() + self.fixed.len() + self.entries.len() + self.budgets.len() + self.imports.len()
    }
}

pub fn validate_records(rec: &FinanceRecord) -> Result<(), String> {
    let e = |what: String| move |msg: String| format!("{LABEL}{what}：{msg}");
    let mut names = HashSet::new();
    for a in &rec.accounts {
        let name = common::require(&a.name, "账户名", 30).map_err(e("的账户".into()))?;
        if !names.insert(name.clone()) {
            return Err(format!("{LABEL}：账户「{name}」重复了"));
        }
        let mut days = HashSet::new();
        for b in &a.balances {
            let day = day_or_month_end(&b.day);
            check_day(&day, "日期").map_err(e(format!("「{name}」的余额")))?;
            if !days.insert(day.clone()) {
                return Err(format!("{LABEL}「{name}」：{day} 的余额重复了"));
            }
        }
        for h in &a.holdings {
            check_day(&day_or_month_end(&h.day), "日期").map_err(e(format!("「{name}」的持仓")))?;
            h.input().and_then(|i| check_holding(&i)).map_err(e(format!("「{name}」的持仓")))?;
        }
        if !a.holdings.is_empty() && a.kind != AccountKind::Broker {
            return Err(format!("{LABEL}「{name}」：只有券商账户能记持仓"));
        }
    }
    let mut rate_keys = HashSet::new();
    for r in &rec.rates {
        let day = day_or_month_end(&r.day);
        check_day(&day, "日期").map_err(e("的汇率".into()))?;
        check_rate(r.rate).map_err(e("的汇率".into()))?;
        if !rate_keys.insert((day.clone(), r.currency.as_str())) {
            return Err(format!("{LABEL}：{day} {} 的汇率重复了", r.currency.as_str()));
        }
    }
    let mut fixed_names = HashSet::new();
    for f in &rec.fixed {
        let name = common::require(&f.name, "名称", 50).map_err(e("的固定支出".into()))?;
        if !fixed_names.insert(name.clone()) {
            return Err(format!("{LABEL}：固定支出「{name}」重复了"));
        }
        let ctx = e(format!("的固定支出「{name}」"));
        check_amount(f.amount, "金额").map_err(&ctx)?;
        FixedRule::parse(&f.rule).map_err(&ctx)?;
        check_day(&f.next_day, "下次日期").map_err(&ctx)?;
        kinds::check_name(&f.category).map_err(&ctx)?;
    }
    for (index, x) in rec.entries.iter().enumerate() {
        if x.is_refund && (x.flow != Flow::Out || x.end_day.is_some()) { return Err("退款必须是单日支出冲减".into()); }
        if let Some(n) = x.refund_of {
            let original = n.checked_sub(1).and_then(|n| rec.entries.get(n)).ok_or("退款关联不存在")?;
            if !x.is_refund || n == index + 1 || original.is_refund || original.flow != Flow::Out || original.currency != x.currency || original.day > x.day || original.category != x.category || original.end_day.is_some() { return Err("退款关联不正确".into()); }
            let refunded: i128 = rec.entries.iter().filter(|r| r.refund_of == Some(n)).map(|r| r.amount as i128).sum();
            if refunded > original.amount as i128 { return Err("累计退款超过原支出金额".into()); }
        }
        let ctx = e(format!("{} 的记录", x.day));
        check_amount(x.amount, "金额").map_err(&ctx)?;
        check_period(&x.day, &x.end_day).map_err(&ctx)?;
        kinds::check_name(&x.category).map_err(&ctx)?;
        if let Some(f) = x.fixed.as_deref().filter(|f| !fixed_names.contains(f.trim())) {
            return Err(ctx(format!("找不到固定支出「{f}」")));
        }
    }
    import::validate_records(&rec.imports, rec.entries.len())?;
    let mut budget_keys = HashSet::new();
    for b in &rec.budgets {
        let name = common::require(&b.category, "分类", 20).map_err(e("的预算".into()))?;
        check_amount(b.amount, "预算").map_err(e(format!("「{name}」的预算")))?;
        if !budget_keys.insert((name.clone(), b.currency.as_str())) {
            return Err(format!("{LABEL}：「{name}」{} 的预算重复了", b.currency.as_str()));
        }
    }
    Ok(())
}

pub fn count(conn: &Connection) -> Result<i64, String> {
    conn.query_row(
        "SELECT (SELECT count(*) FROM fin_accounts) + (SELECT count(*) FROM fin_fixed) + (SELECT count(*) FROM fin_entries)
           + (SELECT count(*) FROM fin_budgets) + (SELECT count(*) FROM fin_imports)",
        [],
        |r| r.get(0),
    )
    .map_err(err)
}

/// Replaces all finance data (kinds lists are handled by transfer.rs). Caller owns the transaction.
pub fn replace_all(conn: &Connection, rec: &FinanceRecord) -> Result<usize, String> {
    validate_records(rec)?;
    for t in ["fin_import_rows", "fin_imports", "fin_entries", "fin_fixed", "fin_budgets", "fin_holdings", "fin_balances", "fin_rates", "fin_accounts"] {
        conn.execute(&format!("DELETE FROM {t}"), []).map_err(err)?;
    }
    for (i, a) in rec.accounts.iter().enumerate() {
        conn.execute(
            &format!(
                "INSERT INTO fin_accounts (name, kind, currency, closed, note, sort_order, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, coalesce(?7, {NOW}), coalesce(?8, ?7, {NOW}))"
            ),
            params![a.name.trim(), a.kind, a.currency, a.closed, common::clean(a.note.clone()), i as i64 + 1, a.created_at, a.updated_at],
        )
        .map_err(err)?;
        let id = conn.last_insert_rowid();
        for b in &a.balances {
            conn.execute("INSERT INTO fin_balances (account_id, day, amount) VALUES (?1, ?2, ?3)", params![id, day_or_month_end(&b.day), b.amount])
                .map_err(err)?;
        }
        for (j, h) in a.holdings.iter().enumerate() {
            let input = h.input()?;
            conn.execute(
                "INSERT INTO fin_holdings (account_id, day, name, quantity, price, sort_order) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![id, day_or_month_end(&h.day), h.name.trim(), input.quantity, input.price, j as i64 + 1],
            )
            .map_err(err)?;
        }
    }
    for r in &rec.rates {
        conn.execute("INSERT INTO fin_rates (day, currency, rate) VALUES (?1, ?2, ?3)", params![day_or_month_end(&r.day), r.currency, r.rate])
            .map_err(err)?;
    }
    let mut fixed_ids: HashMap<String, i64> = HashMap::new();
    for (i, f) in rec.fixed.iter().enumerate() {
        let kind_id = kinds::resolve(conn, f.flow.kinds_module(), f.category.as_deref())?;
        conn.execute(
            &format!(
                "INSERT INTO fin_fixed (name, flow, amount, currency, kind_id, rule, next_day, stopped, note, sort_order, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, coalesce(?11, {NOW}), coalesce(?12, ?11, {NOW}))"
            ),
            params![
                f.name.trim(), f.flow, f.amount, f.currency, kind_id, f.rule, f.next_day, f.stopped, common::clean(f.note.clone()), i as i64 + 1,
                f.created_at, f.updated_at
            ],
        )
        .map_err(err)?;
        fixed_ids.insert(f.name.trim().to_string(), conn.last_insert_rowid());
    }
    let mut entry_ids = Vec::new();
    for x in &rec.entries {
        let kind_id = kinds::resolve(conn, x.flow.kinds_module(), x.category.as_deref())?;
        conn.execute(
            &format!(
                "INSERT INTO fin_entries (flow, amount, currency, day, end_day, kind_id, fixed_id, note, created_at, updated_at, is_refund)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, coalesce(?9, {NOW}), coalesce(?10, ?9, {NOW}), ?11)"
            ),
            params![
                x.flow, x.amount, x.currency, x.day, x.end_day.as_deref().filter(|e| *e != x.day), kind_id,
                x.fixed.as_deref().map(|f| fixed_ids[f.trim()]), common::clean(x.note.clone()), x.created_at, x.updated_at, x.is_refund
            ],
        )
        .map_err(err)?;
        entry_ids.push(conn.last_insert_rowid());
    }
    for (i, x) in rec.entries.iter().enumerate() {
        if let Some(n) = x.refund_of { conn.execute("UPDATE fin_entries SET refund_of = ?1 WHERE id = ?2", params![entry_ids[n - 1], entry_ids[i]]).map_err(err)?; }
    }
    import::replace_records(conn, &rec.imports, &entry_ids)?;
    for b in &rec.budgets {
        let kind_id = kinds::resolve(conn, OUT_KINDS, Some(&b.category))?.ok_or("预算缺少分类")?;
        conn.execute("INSERT INTO fin_budgets (kind_id, currency, amount) VALUES (?1, ?2, ?3)", params![kind_id, b.currency, b.amount])
            .map_err(err)?;
    }
    Ok(rec.len())
}

pub fn export(conn: &Connection) -> Result<FinanceRecord, String> {
    let out_names = kinds::name_map(conn, OUT_KINDS)?;
    let in_names = kinds::name_map(conn, IN_KINDS)?;
    let cat = |flow: Flow, id: Option<i64>| id.and_then(|id| if flow == Flow::Out { &out_names } else { &in_names }.get(&id).cloned());
    let all = assets(conn)?;
    let all_holdings = holdings(conn)?;
    let accounts = accounts(conn)?
        .iter()
        .map(|a| AccountRecord {
            name: a.name.clone(),
            kind: a.kind,
            currency: a.currency,
            closed: a.closed,
            note: a.note.clone(),
            balances: all.balances.iter().filter(|b| b.account_id == a.id).map(|b| BalanceRecord { day: b.day.clone(), amount: b.amount }).collect(),
            holdings: all_holdings
                .iter()
                .filter(|h| h.account_id == a.id)
                .map(|h| HoldingRecord { day: h.day.clone(), name: h.name.clone(), quantity: Some(h.quantity), price: Some(h.price), value: None })
                .collect(),
            created_at: Some(a.created_at.clone()),
            updated_at: Some(a.updated_at.clone()),
        })
        .collect();
    let rates = all.rates.into_iter().map(|r| RateRecord { day: r.day, currency: r.currency, rate: r.rate }).collect();
    let fixed_all = fixed_list(conn)?;
    let fixed_name: HashMap<i64, String> = fixed_all.iter().map(|f| (f.id, f.name.clone())).collect();
    let fixed = fixed_all
        .iter()
        .map(|f| FixedRecord {
            name: f.name.clone(),
            flow: f.flow,
            amount: f.amount,
            currency: f.currency,
            category: cat(f.flow, f.kind_id),
            account: None,
            rule: f.rule.clone(),
            next_day: f.next_day.clone(),
            stopped: f.stopped,
            note: f.note.clone(),
            created_at: Some(f.created_at.clone()),
            updated_at: Some(f.updated_at.clone()),
        })
        .collect();
    let mut st = conn.prepare(&format!("SELECT {ENTRY_COLS} FROM fin_entries ORDER BY day, id")).map_err(err)?;
    let entry_ids: Vec<i64> = conn.prepare("SELECT id FROM fin_entries ORDER BY day, id").map_err(err)?.query_map([], |r| r.get(0)).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
    let entries = st
        .query_map([], entry_row)
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?
        .into_iter()
        .map(|x| EntryRecord {
            is_refund: x.is_refund,
            refund_of: x.refund_of.and_then(|id| entry_ids.iter().position(|i| *i == id).map(|n| n + 1)),
            flow: x.flow,
            amount: x.amount,
            currency: x.currency,
            day: x.day,
            end_day: x.end_day,
            category: cat(x.flow, x.kind_id),
            account: None,
            fixed: x.fixed_id.and_then(|id| fixed_name.get(&id).cloned()),
            note: x.note,
            created_at: Some(x.created_at),
            updated_at: Some(x.updated_at),
        })
        .collect();
    let budgets = budgets(conn)?
        .into_iter()
        .filter_map(|b| out_names.get(&b.kind_id).map(|n| BudgetRecord { category: n.clone(), currency: b.currency, amount: b.amount }))
        .collect();
    Ok(FinanceRecord { accounts, rates, fixed, entries, budgets, imports: import::export_records(conn, &entry_ids)? })
}
