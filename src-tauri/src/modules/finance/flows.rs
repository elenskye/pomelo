//! 钱来钱往's 收支: entries and 固定支出 (rules: finance.rs).

use super::*;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: i64,
    pub flow: Flow,
    pub amount: i64,
    pub currency: Currency,
    /// The day, or a period's first day.
    pub day: String,
    /// A period's last day (after `day`).
    pub end_day: Option<String>,
    pub kind_id: Option<i64>,
    pub fixed_id: Option<i64>,
    pub is_refund: bool,
    pub refund_of: Option<i64>,
    pub note: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EntryPatch {
    #[serde(default)]
    pub is_refund: Option<bool>,
    #[serde(default, deserialize_with = "some")]
    pub refund_of: Option<Option<i64>>,
    #[serde(default)]
    pub flow: Option<Flow>,
    #[serde(default)]
    pub amount: Option<i64>,
    #[serde(default)]
    pub currency: Option<Currency>,
    #[serde(default)]
    pub day: Option<String>,
    /// null / same as `day` = a single day.
    #[serde(default, deserialize_with = "some")]
    pub end_day: Option<Option<String>>,
    #[serde(default, deserialize_with = "some")]
    pub kind_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "some")]
    pub note: Option<Option<String>>,
}

pub(super) const ENTRY_COLS: &str = "id, flow, amount, currency, day, end_day, kind_id, fixed_id, note, created_at, updated_at, is_refund, refund_of";

pub(super) fn entry_row(r: &Row) -> rusqlite::Result<Entry> {
    Ok(Entry {
        id: r.get(0)?,
        flow: r.get(1)?,
        amount: r.get(2)?,
        currency: r.get(3)?,
        day: r.get(4)?,
        end_day: r.get(5)?,
        kind_id: r.get(6)?,
        fixed_id: r.get(7)?,
        note: r.get(8)?,
        created_at: r.get(9)?,
        updated_at: r.get(10)?,
        is_refund: r.get(11)?,
        refund_of: r.get(12)?,
    })
}

pub fn entry(conn: &Connection, id: i64) -> Result<Entry, String> {
    conn.query_row(&format!("SELECT {ENTRY_COLS} FROM fin_entries WHERE id = ?1"), [id], entry_row)
        .optional()
        .map_err(err)?
        .ok_or_else(|| gone("记录"))
}

/// Shared by entries and 固定支出: the 分类 matches the flow.
pub(super) fn check_kind(conn: &Connection, flow: Flow, kind_id: Option<i64>) -> Result<(), String> {
    kinds::check(conn, flow.kinds_module(), kind_id).map_err(|_| "选择的分类不存在，或者不是这一类（支出 / 收入）的".to_string())
}

pub(super) fn check_period(day: &str, end_day: &Option<String>) -> Result<(), String> {
    check_day(day, "日期")?;
    if let Some(e) = end_day {
        check_day(e, "结束日期")?;
        if e.as_str() < day {
            return Err("结束日期不能早于开始日期".into());
        }
    }
    Ok(())
}

pub(super) struct EntryFields {
    is_refund: bool,
    refund_of: Option<i64>,
    flow: Flow,
    amount: i64,
    currency: Currency,
    day: String,
    end_day: Option<String>,
    kind_id: Option<i64>,
    note: Option<String>,
}

impl EntryFields {
    fn from_patch(old: Option<&Entry>, p: EntryPatch) -> Result<Self, String> {
        let flow = p.flow.or(old.map(|e| e.flow)).unwrap_or_default();
        let amount = p.amount.or(old.map(|e| e.amount)).ok_or("请填金额")?;
        let currency = p.currency.or(old.map(|e| e.currency)).ok_or("请选择币种")?;
        let day = p.day.or(old.map(|e| e.day.clone())).ok_or("请选择日期")?;
        let end_day = common::clean(p.end_day.unwrap_or(old.and_then(|e| e.end_day.clone()))).filter(|e| *e != day);
        let kind_id = p.kind_id.unwrap_or(old.and_then(|e| e.kind_id));
        let note = common::clean(p.note.unwrap_or(old.and_then(|e| e.note.clone())));
        Ok(Self { flow, amount, currency, day, end_day, kind_id, note, is_refund: p.is_refund.unwrap_or(old.is_some_and(|e| e.is_refund)), refund_of: p.refund_of.unwrap_or(old.and_then(|e| e.refund_of)) })
    }

    fn check(&self, conn: &Connection) -> Result<(), String> {
        if self.is_refund && (self.flow != Flow::Out || self.end_day.is_some()) { return Err("退款必须是单日支出冲减".into()); }
        if !self.is_refund && self.refund_of.is_some() { return Err("只有退款可以关联原支出".into()); }
        check_amount(self.amount, "金额")?;
        check_period(&self.day, &self.end_day)?;
        common::check_len(&self.note, "备注", 1000)?;
        check_kind(conn, self.flow, self.kind_id)
    }
}

pub(super) fn insert_entry(conn: &Connection, f: &EntryFields, fixed_id: Option<i64>) -> Result<i64, String> {
    conn.execute(
        "INSERT INTO fin_entries (flow, amount, currency, day, end_day, kind_id, fixed_id, note, is_refund, refund_of)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![f.flow, f.amount, f.currency, f.day, f.end_day, f.kind_id, fixed_id, f.note, f.is_refund, f.refund_of],
    )
    .map_err(err)?;
    Ok(conn.last_insert_rowid())
}

pub(super) fn validate_refund(conn: &Connection, id: Option<i64>, f: &mut EntryFields) -> Result<(), String> {
    if let Some(original_id) = f.refund_of {
        if id == Some(original_id) { return Err("退款不能关联自己".into()); }
        let original = entry(conn, original_id)?;
        if original.flow != Flow::Out || original.is_refund || original.end_day.is_some() || original.currency != f.currency || original.day > f.day {
            return Err("原支出须为同币种、退款日期之前的逐笔支出".into());
        }
        let refunded: i64 = conn.query_row("SELECT coalesce(sum(amount), 0) FROM fin_entries WHERE refund_of = ?1 AND id != coalesce(?2, -1)", params![original_id, id], |r| r.get(0)).map_err(err)?;
        if refunded + f.amount > original.amount { return Err("累计退款超过原支出金额".into()); }
        f.kind_id = original.kind_id;
    }
    if let Some(id) = id {
        let children: (i64, Option<String>, Option<String>) = conn.query_row("SELECT coalesce(sum(amount), 0), min(day), min(currency) FROM fin_entries WHERE refund_of = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(err)?;
        if children.0 > 0 && (f.flow != Flow::Out || f.is_refund || f.end_day.is_some() || f.amount < children.0 || children.1.is_some_and(|d| d < f.day) || children.2.as_deref() != Some(f.currency.as_str())) {
            return Err("这笔支出已关联退款，请先调整退款关联".into());
        }
    }
    Ok(())
}

impl Entry {
    pub fn signed_amount(&self) -> i64 { if self.is_refund { -self.amount } else { self.amount } }
}

pub fn create_entry(conn: &Connection, p: EntryPatch) -> Result<Entry, String> {
    let mut f = EntryFields::from_patch(None, p)?;
    validate_refund(conn, None, &mut f)?;
    f.check(conn)?;
    let id = insert_entry(conn, &f, None)?;
    entry(conn, id)
}

pub fn update_entry(conn: &Connection, id: i64, p: EntryPatch) -> Result<Entry, String> {
    let old = entry(conn, id)?;
    if old.is_refund && old.refund_of.is_some() && p.refund_of.is_none() && p.kind_id.is_some_and(|k| k != old.kind_id) { return Err("退款分类跟随原支出，请修改原支出的分类".into()); }
    let mut f = EntryFields::from_patch(Some(&old), p)?;
    validate_refund(conn, Some(id), &mut f)?;
    f.check(conn)?;
    let tx = common::Tx::begin(conn)?;
    conn.execute(
        &format!(
            "UPDATE fin_entries SET flow = ?1, amount = ?2, currency = ?3, day = ?4, end_day = ?5, kind_id = ?6, note = ?7,
               updated_at = {NOW}, is_refund = ?9, refund_of = ?10 WHERE id = ?8"
        ),
        params![f.flow, f.amount, f.currency, f.day, f.end_day, f.kind_id, f.note, id, f.is_refund, f.refund_of],
    )
    .map_err(err)?;
    conn.execute("UPDATE fin_entries SET kind_id = ?1 WHERE refund_of = ?2", params![f.kind_id, id]).map_err(err)?;
    tx.commit().map_err(err)?;
    entry(conn, id)
}

pub fn delete_entry(conn: &Connection, id: i64) -> Result<(), String> {
    match conn.execute("DELETE FROM fin_entries WHERE id = ?1", [id]).map_err(err)? {
        0 => Err(gone("记录")),
        _ => Ok(()),
    }
}

/// 多选: the same change (e.g. 分类 or 币种) on several entries, all or nothing.
pub fn update_entries(conn: &Connection, ids: &[i64], p: EntryPatch) -> Result<usize, String> {
    if ids.is_empty() {
        return Err("没有选中的记录".into());
    }
    let tx = common::Tx::begin(conn)?;
    for &id in ids {
        update_entry(&tx, id, p.clone())?;
    }
    tx.commit().map_err(err)?;
    Ok(ids.len())
}

pub fn delete_entries(conn: &Connection, ids: &[i64]) -> Result<usize, String> {
    if ids.is_empty() {
        return Err("没有选中的记录".into());
    }
    let tx = common::Tx::begin(conn)?;
    for &id in ids {
        delete_entry(&tx, id)?;
    }
    tx.commit().map_err(err)?;
    Ok(ids.len())
}

/// A period's amount by month, in proportion to its days there (each day = amount ÷ days); the
/// parts are rounded so they add up to the amount exactly.
pub fn spread(amount: i64, day: &str, end_day: &str) -> Vec<(String, i64)> {
    let (first, last) = (common::day_number(day), common::day_number(end_day));
    let days = last - first + 1;
    let mut out = Vec::new();
    let (mut d, mut covered, mut given) = (first, 0, 0);
    while d <= last {
        let date = common::from_day_number(d);
        let (y, m) = (date[..4].parse::<i64>().unwrap(), date[5..7].parse::<u32>().unwrap());
        let to = last.min(d - date[8..10].parse::<i64>().unwrap() + common::days_in_month(y, m) as i64);
        covered += to - d + 1;
        let upto = (2 * amount * covered + days) / (2 * days); // amount × covered ÷ days, rounded
        out.push((date[..7].to_string(), upto - given));
        given = upto;
        d = to + 1;
    }
    out
}

/// The part of an entry falling in [from, to] (a period counts by its days there, rounded like
/// `spread` so whole months match it).
pub fn share_between(amount: i64, day: &str, end_day: Option<&str>, from: &str, to: &str) -> i64 {
    let end = end_day.unwrap_or(day);
    let (first, last) = (common::day_number(day), common::day_number(end));
    let (a, b) = (first.max(common::day_number(from)), last.min(common::day_number(to)));
    if a > b {
        return 0;
    }
    let days = last - first + 1;
    let upto = |covered: i64| (2 * amount * covered + days) / (2 * days);
    upto(b - first + 1) - upto(a - first)
}

/// Entries touching [from, to] (local dates), latest first.
pub fn entries_between(conn: &Connection, from: &str, to: &str) -> Result<Vec<Entry>, String> {
    check_day(from, "开始日期")?;
    check_day(to, "结束日期")?;
    if from > to { return Err("结束日期不能早于开始日期".into()); }
    let mut st = conn
        .prepare(&format!(
            "SELECT {ENTRY_COLS} FROM fin_entries WHERE day <= ?2 AND coalesce(end_day, day) >= ?1
             ORDER BY coalesce(end_day, day) DESC, day DESC, id DESC"
        ))
        .map_err(err)?;
    let rows = st.query_map([from, to], entry_row).map_err(err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(err)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RangeResult { pub entries: Vec<Entry>, pub totals: Vec<Total> }

#[tauri::command]
pub fn fin_range(state: State<AppState>, from: String, to: String, flow: Option<Flow>, currency: Option<Currency>, kind: Option<String>, q: Option<String>) -> Result<RangeResult, String> {
    state.with_db(|c| range(c, &from, &to, flow, currency, kind.as_deref(), q.as_deref()))
}

/// `q`: words that all have to be in the 备注 (case ignored); the totals are of what is left.
pub fn range(conn: &Connection, from: &str, to: &str, flow: Option<Flow>, currency: Option<Currency>, kind: Option<&str>, q: Option<&str>) -> Result<RangeResult, String> {
    let words: Vec<String> = q.unwrap_or("").split_whitespace().map(str::to_lowercase).collect();
    let noted = |e: &Entry| words.is_empty() || { let note = e.note.as_deref().unwrap_or("").to_lowercase(); words.iter().all(|w| note.contains(w.as_str())) };
    let entries: Vec<_> = entries_between(conn, from, to)?.into_iter().filter(|e| flow.is_none_or(|f| e.flow == f) && currency.is_none_or(|c| e.currency == c) && match kind { None | Some("all") => true, Some("none") => e.kind_id.is_none(), Some(k) => k.parse::<i64>().ok().is_some_and(|id| e.kind_id == Some(id)) } && noted(e)).collect();
    let mut groups: BTreeMap<(&str, &str, Option<i64>), Total> = BTreeMap::new();
    for e in &entries {
        let total = groups.entry((e.currency.as_str(), e.flow.as_str(), e.kind_id)).or_insert(Total { month: from[..7].into(), currency: e.currency, flow: e.flow, kind_id: e.kind_id, amount: 0, count: 0 });
        // Historical period entries retain their existing allocation; new refunds are single-day.
        total.amount += if e.is_refund { -e.amount } else { share_between(e.amount, &e.day, e.end_day.as_deref(), from, to) };
        total.count += 1;
    }
    Ok(RangeResult { entries, totals: groups.into_values().collect() })
}

// ---------- 固定支出 ----------

/// `monthly:<1-31>` (past a month's end → its last day) | `yearly:<MM-DD>` (02-29 → 02-28 off leap years).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FixedRule {
    Monthly(u32),
    Yearly(u32, u32),
}

impl FixedRule {
    pub fn parse(s: &str) -> Result<Self, String> {
        let bad = || format!("周期不对：{s}");
        match s.split_once(':') {
            Some(("monthly", d)) => d.parse::<u32>().ok().filter(|d| (1..=31).contains(d)).map(FixedRule::Monthly).ok_or_else(bad),
            Some(("yearly", md)) => {
                let (m, d) = md.split_once('-').ok_or_else(bad)?;
                let (m, d) = (m.parse::<u32>().map_err(|_| bad())?, d.parse::<u32>().map_err(|_| bad())?);
                if !(1..=12).contains(&m) || d < 1 || d > common::days_in_month(2024, m) {
                    return Err(bad());
                }
                Ok(FixedRule::Yearly(m, d))
            }
            _ => Err(bad()),
        }
    }

    /// First occurrence on or after `day`.
    pub fn on_or_after(&self, day: &str) -> String {
        let (mut y, mut m) = (day[..4].parse::<i64>().unwrap(), day[5..7].parse::<u32>().unwrap());
        loop {
            let d = match *self {
                FixedRule::Monthly(d) => Some(format!("{y:04}-{m:02}-{:02}", d.min(common::days_in_month(y, m)))),
                FixedRule::Yearly(fm, fd) if fm == m => Some(format!("{y:04}-{m:02}-{:02}", fd.min(common::days_in_month(y, m)))),
                FixedRule::Yearly(..) => None,
            };
            if let Some(d) = d.filter(|d| d.as_str() >= day) {
                return d;
            }
            (y, m) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
        }
    }

    pub fn after(&self, day: &str) -> String {
        self.on_or_after(&common::add_days(day, 1))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fixed {
    pub id: i64,
    pub name: String,
    pub flow: Flow,
    pub amount: i64,
    pub currency: Currency,
    pub kind_id: Option<i64>,
    pub rule: String,
    pub next_day: String,
    pub stopped: bool,
    pub note: Option<String>,
    pub sort_order: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FixedPatch {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub flow: Option<Flow>,
    #[serde(default)]
    pub amount: Option<i64>,
    #[serde(default)]
    pub currency: Option<Currency>,
    #[serde(default, deserialize_with = "some")]
    pub kind_id: Option<Option<i64>>,
    #[serde(default)]
    pub rule: Option<String>,
    /// Next day to post; omitted on create / rule change = the rule's first day from today.
    #[serde(default)]
    pub next_day: Option<String>,
    #[serde(default)]
    pub stopped: Option<bool>,
    #[serde(default, deserialize_with = "some")]
    pub note: Option<Option<String>>,
}

pub(super) const FIXED_COLS: &str = "id, name, flow, amount, currency, kind_id, rule, next_day, stopped, note, sort_order, created_at, updated_at";

pub(super) fn fixed_row(r: &Row) -> rusqlite::Result<Fixed> {
    Ok(Fixed {
        id: r.get(0)?,
        name: r.get(1)?,
        flow: r.get(2)?,
        amount: r.get(3)?,
        currency: r.get(4)?,
        kind_id: r.get(5)?,
        rule: r.get(6)?,
        next_day: r.get(7)?,
        stopped: r.get(8)?,
        note: r.get(9)?,
        sort_order: r.get(10)?,
        created_at: r.get(11)?,
        updated_at: r.get(12)?,
    })
}

pub fn fixed_list(conn: &Connection) -> Result<Vec<Fixed>, String> {
    let mut st = conn.prepare(&format!("SELECT {FIXED_COLS} FROM fin_fixed ORDER BY sort_order, id")).map_err(err)?;
    let rows = st.query_map([], fixed_row).map_err(err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(err)
}

pub fn fixed(conn: &Connection, id: i64) -> Result<Fixed, String> {
    conn.query_row(&format!("SELECT {FIXED_COLS} FROM fin_fixed WHERE id = ?1"), [id], fixed_row)
        .optional()
        .map_err(err)?
        .ok_or_else(|| gone("固定支出"))
}

pub(super) struct FixedFields {
    name: String,
    flow: Flow,
    amount: i64,
    currency: Currency,
    kind_id: Option<i64>,
    rule: String,
    next_day: String,
    stopped: bool,
    note: Option<String>,
}

pub(super) fn fixed_fields(conn: &Connection, old: Option<&Fixed>, p: FixedPatch, today: &str) -> Result<FixedFields, String> {
    let name = common::require(p.name.as_deref().or(old.map(|f| f.name.as_str())).unwrap_or_default(), "名称", 50)?;
    let dup: i64 = conn
        .query_row("SELECT count(*) FROM fin_fixed WHERE name = ?1 AND id != coalesce(?2, -1)", params![name, old.map(|f| f.id)], |r| r.get(0))
        .map_err(err)?;
    if dup > 0 {
        return Err(format!("已经有叫「{name}」的固定支出了"));
    }
    let rule_text = p.rule.clone().or(old.map(|f| f.rule.clone())).ok_or("请设置周期")?;
    let rule = FixedRule::parse(&rule_text)?;
    let next_day = match (&p.next_day, old) {
        (Some(d), _) => d.clone(),
        (None, Some(o)) if p.rule.as_deref().is_none_or(|r| r == o.rule) => o.next_day.clone(),
        _ => rule.on_or_after(today),
    };
    check_day(&next_day, "下次日期")?;
    let f = FixedFields {
        name,
        flow: p.flow.or(old.map(|f| f.flow)).unwrap_or_default(),
        amount: p.amount.or(old.map(|f| f.amount)).ok_or("请填金额")?,
        currency: p.currency.or(old.map(|f| f.currency)).ok_or("请选择币种")?,
        kind_id: p.kind_id.unwrap_or(old.and_then(|f| f.kind_id)),
        rule: rule_text,
        next_day,
        stopped: p.stopped.or(old.map(|f| f.stopped)).unwrap_or(false),
        note: common::clean(p.note.unwrap_or(old.and_then(|f| f.note.clone()))),
    };
    check_amount(f.amount, "金额")?;
    common::check_len(&f.note, "备注", 1000)?;
    check_kind(conn, f.flow, f.kind_id)?;
    Ok(f)
}

/// Posts every running 固定支出 due on or before `today`, moving `next_day` past today.
pub fn post_due(conn: &Connection, today: &str) -> Result<usize, String> {
    let tx = common::Tx::begin(conn)?;
    let n = post_due_in(&tx, today)?;
    tx.commit().map_err(err)?;
    Ok(n)
}

/// `post_due` inside the caller's transaction.
pub(super) fn post_due_in(conn: &Connection, today: &str) -> Result<usize, String> {
    let mut st = conn
        .prepare(&format!("SELECT {FIXED_COLS} FROM fin_fixed WHERE stopped = 0 AND next_day <= ?1 ORDER BY sort_order, id"))
        .map_err(err)?;
    let due: Vec<Fixed> = st.query_map([today], fixed_row).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
    let mut posted = 0;
    for f in due {
        let rule = FixedRule::parse(&f.rule)?;
        let mut day = f.next_day.clone();
        for _ in 0..240 {
            if day.as_str() > today {
                break;
            }
            let e = EntryFields {
                is_refund: false, refund_of: None,
                flow: f.flow,
                amount: f.amount,
                currency: f.currency,
                day: day.clone(),
                end_day: None,
                kind_id: f.kind_id,
                note: Some(f.name.clone()),
            };
            insert_entry(conn, &e, Some(f.id))?;
            posted += 1;
            day = rule.after(&day);
        }
        conn.execute("UPDATE fin_fixed SET next_day = ?1 WHERE id = ?2", params![day, f.id]).map_err(err)?;
    }
    Ok(posted)
}

pub fn create_fixed(conn: &Connection, p: FixedPatch, today: &str) -> Result<Fixed, String> {
    let f = fixed_fields(conn, None, p, today)?;
    let tx = common::Tx::begin(conn)?;
    tx.execute(
        "INSERT INTO fin_fixed (name, flow, amount, currency, kind_id, rule, next_day, stopped, note, sort_order)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, (SELECT coalesce(max(sort_order), 0) + 1 FROM fin_fixed))",
        params![f.name, f.flow, f.amount, f.currency, f.kind_id, f.rule, f.next_day, f.stopped, f.note],
    )
    .map_err(err)?;
    let id = tx.last_insert_rowid();
    post_due_in(&tx, today)?;
    tx.commit().map_err(err)?;
    fixed(conn, id)
}

pub fn update_fixed(conn: &Connection, id: i64, p: FixedPatch, today: &str) -> Result<Fixed, String> {
    let old = fixed(conn, id)?;
    let f = fixed_fields(conn, Some(&old), p, today)?;
    let tx = common::Tx::begin(conn)?;
    tx.execute(
        &format!(
            "UPDATE fin_fixed SET name = ?1, flow = ?2, amount = ?3, currency = ?4, kind_id = ?5, rule = ?6,
               next_day = ?7, stopped = ?8, note = ?9, updated_at = {NOW} WHERE id = ?10"
        ),
        params![f.name, f.flow, f.amount, f.currency, f.kind_id, f.rule, f.next_day, f.stopped, f.note, id],
    )
    .map_err(err)?;
    post_due_in(&tx, today)?;
    tx.commit().map_err(err)?;
    fixed(conn, id)
}

/// Entries it already posted stay (as plain entries).
pub fn delete_fixed(conn: &Connection, id: i64) -> Result<(), String> {
    match conn.execute("DELETE FROM fin_fixed WHERE id = ?1", [id]).map_err(err)? {
        0 => Err(gone("固定支出")),
        _ => Ok(()),
    }
}
