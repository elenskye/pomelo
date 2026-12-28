//! 月度账单: what the cloud models cost, from what each call's API says it used × the model's price
//! (cloud.rs `Price`). Kept in youzi.db `bill`, one row per call (the cost as priced then: a later price change never
//! rewrites the past); never undone, not in the data file export (a log, like 柚子's storage figures).
//! - Every model call goes through provider.rs `stream`; a cloud target (or a mock one standing for a cloud profile)
//!   carries its model, so `Tally` there sees the usage and records it when the call ends, also when it's stopped or
//!   cut (then estimated from what was sent and received, if nothing was reported: rather more than less). 云端转写 goes
//!   through the engine with 设置's keys: skills/transcribe.rs asks `allow` and hands in what the engine says it cost.
//! - Prices: DeepSeek and Aliyun in CNY (their China sites), the rest USD; the bill is in USD, CNY at `bill.fx`
//!   (default 6.7, as Peck). DeepSeek costs twice in its peak hours (Beijing, weekdays 9–12 and 14–18, as Peck);
//!   Anthropic writes its cache at 1.25× the input price. Above-a-size tiers aren't priced (the profiles keep under them).
//! - 月度限额 (`bill.limit`, USD; none = none): at 80% the bill says so (the home note, 设置, the pomelo); at the limit
//!   no cloud request goes out (`allow`) until it's raised or the month turns. The mock model isn't billed.
//! - The month's total is kept in memory (`METER`: provider.rs has no database), loaded at launch; rows are written
//!   by a thread of their own (`sink`), never under a caller's lock.

use super::cloud::{CloudModel, Service};
use super::provider::{Event, Msg};
use super::store::{pref_get, pref_set};
use crate::modules::common::err;
use crate::AppState;
use rusqlite::{params, Connection};
use serde::Serialize;
use std::sync::{mpsc, Mutex};
use tauri::{AppHandle, Manager, State};

const LIMIT: &str = "bill.limit";
const FX: &str = "bill.fx";
pub const FX_DEFAULT: f64 = 6.7;
/// The share of the limit that warns.
pub const NEAR: f64 = 0.8;

/// What a call used (tokens): `prompt` counts all it sent, cache reads and writes included.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Usage {
    pub prompt: i64,
    pub completion: i64,
    pub cached: i64,
    pub written: i64,
}

/// Beijing's weekday 9–12 and 14–18 (DeepSeek's peak), for a time in ms since the epoch.
pub fn peak(at_ms: i64) -> bool {
    let local = at_ms + 8 * 3_600_000;
    let weekday = (local.div_euclid(86_400_000) + 3).rem_euclid(7); // 1970-01-01 was a Thursday; Monday = 0
    let hour = local.rem_euclid(86_400_000) / 3_600_000;
    weekday < 5 && ((9..12).contains(&hour) || (14..18).contains(&hour))
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// What `u` costs on `m`, in its service's currency (None: not priced).
pub fn cost(m: &CloudModel, u: &Usage, at_ms: i64) -> Option<f64> {
    let p = m.price?;
    let fresh = (u.prompt - u.cached - u.written).max(0) as f64;
    let write = if m.service == Service::Anthropic { 1.25 } else { 1.0 };
    let native = (fresh * p.input + u.cached.max(0) as f64 * p.cache_read + u.written.max(0) as f64 * p.input * write + u.completion.max(0) as f64 * p.output) / 1_000_000.0;
    Some(if m.service == Service::DeepSeek && peak(at_ms) { native * 2.0 } else { native })
}

/// One call, as kept.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub service: Service,
    pub model: String,
    pub model_name: String,
    pub profile: String,
    pub usage: Usage,
    /// In `currency`; None: not priced.
    pub cost: Option<f64>,
    /// CNY | USD
    pub currency: &'static str,
    pub usd: f64,
    pub estimated: bool,
    pub mock: bool,
}

// ---------- the month in memory ----------

#[derive(Debug, Default)]
struct Meter {
    month: String,
    usd: f64,
    limit: Option<f64>,
    fx: f64,
    sink: Option<mpsc::Sender<Entry>>,
}

static METER: Mutex<Meter> = Mutex::new(Meter { month: String::new(), usd: 0.0, limit: None, fx: FX_DEFAULT, sink: None });

fn meter() -> std::sync::MutexGuard<'static, Meter> {
    METER.lock().unwrap_or_else(|e| e.into_inner())
}

/// This month, "YYYY-MM" (local time).
pub fn this_month() -> String {
    Connection::open_in_memory().and_then(|c| c.query_row("SELECT strftime('%Y-%m', 'now', 'localtime')", [], |r| r.get(0))).unwrap_or_default()
}

impl Meter {
    /// A new month starts at nothing.
    fn turn(&mut self, month: &str) {
        if self.month != month {
            self.month = month.to_string();
            self.usd = 0.0;
        }
    }
    fn fx(&self) -> f64 {
        if self.fx.is_finite() && self.fx > 0.1 { self.fx } else { FX_DEFAULT }
    }
}

/// The month's total, the limit and the rate, from youzi.db (at launch).
pub fn load(conn: &Connection) {
    let month = this_month();
    let usd: f64 = conn.query_row("SELECT COALESCE(SUM(usd), 0) FROM bill WHERE substr(at, 1, 7) = ?1", [&month], |r| r.get(0)).unwrap_or(0.0);
    let (limit, fx) = settings(conn);
    let mut m = meter();
    m.month = month;
    m.usd = usd;
    m.limit = limit;
    m.fx = fx;
}

/// Rows go to youzi.db from a thread of their own.
pub fn sink(app: &AppHandle) {
    let (tx, rx) = mpsc::channel::<Entry>();
    meter().sink = Some(tx);
    let app = app.clone();
    std::thread::spawn(move || {
        while let Ok(e) = rx.recv() {
            let st = app.state::<AppState>();
            if let Err(why) = st.youzi.with_db(|c| insert(c, &e)) {
                eprintln!("bill: {why}");
            }
        }
    });
}

pub const OVER: &str = "本月云端花费已经到了月度限额，这次没有发送。可以在「柚子 → 手册 → 预设」调高限额，或者等到下个月。";

/// Whether a cloud request may go out (the month's total under the limit).
pub fn allow() -> Result<(), String> {
    let mut m = meter();
    m.turn(&this_month());
    match m.limit {
        Some(l) if m.usd >= l => Err(OVER.into()),
        _ => Ok(()),
    }
}

/// Counts a call: in memory now, in youzi.db by the sink.
pub fn record(model: &CloudModel, usage: Usage, estimated: bool, mock: bool) {
    let at = now_ms();
    let cost = cost(model, &usage, at);
    let fx = meter().fx();
    let (currency, usd) = if model.service.yuan() { ("CNY", cost.map_or(0.0, |c| c / fx)) } else { ("USD", cost.unwrap_or(0.0)) };
    keep(Entry { service: model.service, model: model.api_model.clone(), model_name: model.name.clone(), profile: model.profile.clone(), usage, cost, currency, usd, estimated, mock });
}

/// Counts what is already priced (`record`'s, and the engine's 云端转写: transcribe.rs, in USD as it came). Less than
/// nothing: an estimate counted before, put right.
pub fn keep(e: Entry) {
    let month = this_month();
    let mut m = meter();
    m.turn(&month);
    m.usd += e.usd;
    if let Some(s) = &m.sink {
        let _ = s.send(e);
    }
}

pub fn insert(conn: &Connection, e: &Entry) -> Result<(), String> {
    conn.execute(
        "INSERT INTO bill (at, service, model, model_name, profile, prompt, completion, cached, written, currency, cost, usd, estimated, mock)
         VALUES (strftime('%Y-%m-%d %H:%M:%S', 'now', 'localtime'), ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![e.service.code(), e.model, e.model_name, e.profile, e.usage.prompt, e.usage.completion, e.usage.cached, e.usage.written, e.currency, e.cost, e.usd, e.estimated, e.mock],
    )
    .map(|_| ())
    .map_err(err)
}

/// Watches one call's events and records it when dropped (ended, stopped or cut). None: not billed.
pub struct Tally {
    model: Option<CloudModel>,
    mock: bool,
    sent: i64,
    received: i64,
    usage: Option<Usage>,
}

impl Tally {
    pub fn new(model: Option<&CloudModel>, mock: bool, messages: &[Msg]) -> Tally {
        let sent = if model.is_some() { messages.iter().map(|m| super::context::estimate(&m.content) + m.images.len() as i64 * 1500).sum() } else { 0 };
        Tally { model: model.cloned(), mock, sent, received: 0, usage: None }
    }
    pub fn see(&mut self, e: &Event) {
        if self.model.is_none() {
            return;
        }
        match e {
            Event::Usage { prompt, completion, cached, written } => self.usage = Some(Usage { prompt: *prompt, completion: *completion, cached: *cached, written: *written }),
            Event::Content(t) | Event::Reasoning(t) => self.received += super::context::estimate(t),
            Event::ToolCalls(calls) => self.received += calls.iter().map(|c| super::context::estimate(&c.arguments) + 8).sum::<i64>(),
            _ => {}
        }
    }
}

impl Drop for Tally {
    fn drop(&mut self) {
        let Some(m) = self.model.take() else { return };
        match self.usage {
            Some(u) => record(&m, u, false, self.mock),
            // cut before the usage came: what was sent, if anything came back (a request turned down costs nothing)
            None if self.received > 0 => record(&m, Usage { prompt: self.sent, completion: self.received, ..Usage::default() }, true, self.mock),
            None => {}
        }
    }
}

// ---------- settings and the summary ----------

/// (limit in USD, CNY per USD).
pub fn settings(conn: &Connection) -> (Option<f64>, f64) {
    let limit = pref_get::<Option<f64>>(conn, LIMIT).ok().flatten().flatten().filter(|l| l.is_finite() && *l > 0.0);
    let fx = pref_get::<f64>(conn, FX).ok().flatten().filter(|f| f.is_finite() && (0.1..100.0).contains(f)).unwrap_or(FX_DEFAULT);
    (limit, fx)
}

pub fn set_settings(conn: &Connection, limit: Option<f64>, fx: f64) -> Result<(), String> {
    if limit.is_some_and(|l| !l.is_finite() || l <= 0.0 || l > 1_000_000.0) {
        return Err("月度限额写大于 0 的美元数（不限就留空）。".into());
    }
    if !fx.is_finite() || !(0.1..100.0).contains(&fx) {
        return Err("汇率写 1 美元换多少人民币（如 6.7）。".into());
    }
    pref_set(conn, LIMIT, &limit)?;
    pref_set(conn, FX, &fx)
}

/// The settings now in force (after `set_settings`).
fn apply(limit: Option<f64>, fx: f64) {
    let mut m = meter();
    m.limit = limit;
    m.fx = fx;
}

/// The month in memory (the top bar's status, polled): its total, the limit and how near.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gauge {
    pub month: String,
    pub usd: f64,
    pub limit: Option<f64>,
    /// ok | near (80%) | over
    pub level: &'static str,
}

fn level(usd: f64, limit: Option<f64>) -> &'static str {
    match limit {
        Some(l) if usd >= l => "over",
        Some(l) if usd >= l * NEAR => "near",
        _ => "ok",
    }
}

pub fn gauge() -> Gauge {
    let mut m = meter();
    m.turn(&this_month());
    Gauge { month: m.month.clone(), usd: m.usd, limit: m.limit, level: level(m.usd, m.limit) }
}

/// One line of the bill: a model or a profile.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub name: String,
    pub service: String,
    pub usd: f64,
    /// What it cost in CNY (DeepSeek, Aliyun).
    pub yuan: Option<f64>,
    pub calls: i64,
    pub prompt: i64,
    pub completion: i64,
    pub cached: i64,
    /// Calls with no price.
    pub unpriced: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bill {
    pub month: String,
    pub usd: f64,
    pub limit: Option<f64>,
    pub fx: f64,
    pub level: &'static str,
    pub calls: i64,
    pub models: Vec<Line>,
    pub profiles: Vec<Line>,
    /// The month's days with spending ("YYYY-MM-DD", USD).
    pub days: Vec<(String, f64)>,
    /// The last 12 months with any calls, newest first ("YYYY-MM", USD).
    pub months: Vec<(String, f64)>,
}

/// `month` ("YYYY-MM"; None: this one).
pub fn summary(conn: &Connection, month: Option<&str>) -> Result<Bill, String> {
    let month = month.map(String::from).unwrap_or_else(this_month);
    let (limit, fx) = settings(conn);
    let lines = |by: &str| -> Result<Vec<Line>, String> {
        let sql = format!(
            "SELECT {by}, service, SUM(usd), SUM(CASE WHEN currency = 'CNY' THEN cost END), COUNT(*), SUM(prompt), SUM(completion), SUM(cached), SUM(cost IS NULL)
             FROM bill WHERE substr(at, 1, 7) = ?1 GROUP BY {by}, service ORDER BY SUM(usd) DESC, COUNT(*) DESC"
        );
        let mut st = conn.prepare(&sql).map_err(err)?;
        let rows = st.query_map([&month], |r| Ok(Line { name: r.get(0)?, service: r.get(1)?, usd: r.get(2)?, yuan: r.get(3)?, calls: r.get(4)?, prompt: r.get(5)?, completion: r.get(6)?, cached: r.get(7)?, unpriced: r.get(8)? })).map_err(err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(err)
    };
    let models = lines("model_name")?;
    let profiles = lines("CASE WHEN profile = '' THEN model_name ELSE profile END")?;
    let pairs = |sql: &str, arg: &str| -> Result<Vec<(String, f64)>, String> {
        let mut st = conn.prepare(sql).map_err(err)?;
        let rows = st.query_map([arg], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(err)
    };
    let days = pairs("SELECT substr(at, 1, 10), SUM(usd) FROM bill WHERE substr(at, 1, 7) = ?1 GROUP BY 1 ORDER BY 1", &month)?;
    let months = pairs("SELECT substr(at, 1, 7), SUM(usd) FROM bill WHERE substr(at, 1, 7) <= ?1 GROUP BY 1 ORDER BY 1 DESC LIMIT 12", &month)?;
    let usd: f64 = models.iter().map(|l| l.usd).sum();
    let calls = models.iter().map(|l| l.calls).sum();
    Ok(Bill { month, usd, limit, fx, level: level(usd, limit), calls, models, profiles, days, months })
}

// ---------- commands ----------

#[tauri::command]
pub fn youzi_bill(state: State<AppState>, month: Option<String>) -> Result<Bill, String> {
    if month.as_deref().is_some_and(|m| m.len() != 7 || m.as_bytes().get(4) != Some(&b'-')) {
        return Err("月份要写成 2026-12 这样".into());
    }
    state.youzi.with_db(|c| summary(c, month.as_deref()))
}

#[tauri::command]
pub fn youzi_bill_set(state: State<AppState>, limit: Option<f64>, fx: f64) -> Result<Bill, String> {
    let bill = state.youzi.with_db(|c| {
        set_settings(c, limit, fx)?;
        summary(c, None)
    })?;
    apply(bill.limit, bill.fx);
    state.youzi.changed();
    Ok(bill)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youzi::cloud::{self, Price};
    use crate::youzi::store::tests::memory_db;

    fn model(id: &str) -> CloudModel {
        cloud::defaults().into_iter().find(|m| m.id == id).unwrap()
    }

    #[test]
    fn peak_hours_are_beijing_weekdays() {
        // 2026-11-30 is a Monday; 02:00 UTC = 10:00 Beijing
        let monday_10 = 1_795_996_800_000 + 2 * 3_600_000;
        assert!(peak(monday_10));
        assert!(!peak(monday_10 + 3 * 3_600_000)); // 13:00
        assert!(peak(monday_10 + 5 * 3_600_000)); // 15:00
        assert!(!peak(monday_10 + 9 * 3_600_000)); // 19:00
        assert!(!peak(monday_10 - 2 * 86_400_000)); // Saturday
    }

    #[test]
    fn costs_follow_the_price_cache_and_peak() {
        let night = 1_795_996_800_000 - 3 * 3_600_000; // Monday 05:00 Beijing
        let u = Usage { prompt: 1_000_000, completion: 1_000_000, cached: 500_000, written: 0 };
        // DeepSeek Flash: ¥1 in, ¥4 out, ¥0.02 cached; twice in the peak hours
        let ds = model("deepseek-flash");
        assert!((cost(&ds, &u, night).unwrap() - (0.5 + 4.0 + 0.01)).abs() < 1e-9);
        assert!((cost(&ds, &u, night + 5 * 3_600_000).unwrap() - 2.0 * 4.51).abs() < 1e-9);
        // Anthropic: cache writes at 1.25× the input price
        let opus = model("claude-opus-5-5");
        let w = Usage { prompt: 1_000_000, completion: 0, cached: 0, written: 1_000_000 };
        assert!((cost(&opus, &w, night).unwrap() - 5.0).abs() < 1e-9);
        assert_eq!(cost(&CloudModel { price: None, ..opus.clone() }, &u, night), None);
        let _ = Price::default();
    }

    #[test]
    fn the_summary_adds_up_by_model_and_profile() {
        let c = memory_db();
        let e = |name: &str, profile: &str, service: Service, cost: Option<f64>, usd: f64| Entry { service, model: name.to_lowercase(), model_name: name.into(), profile: profile.into(), usage: Usage { prompt: 100, completion: 10, cached: 40, written: 0 }, cost, currency: if service.yuan() { "CNY" } else { "USD" }, usd, estimated: false, mock: false };
        insert(&c, &e("Flash", "Flash Max", Service::DeepSeek, Some(6.7), 1.0)).unwrap();
        insert(&c, &e("Flash", "Flash 快答", Service::DeepSeek, Some(0.67), 0.1)).unwrap();
        insert(&c, &e("Opus", "", Service::Anthropic, Some(2.0), 2.0)).unwrap();
        insert(&c, &e("Odd", "", Service::OpenAi, None, 0.0)).unwrap();
        c.execute("INSERT INTO bill (at, service, model, model_name, profile, prompt, completion, currency, cost, usd) VALUES ('2026-01-05 10:00:00', 'openAI', 'x', 'X', '', 1, 1, 'USD', 9, 9)", []).unwrap();
        set_settings(&c, Some(3.5), 7.0).unwrap();
        let b = summary(&c, None).unwrap();
        assert!((b.usd - 3.1).abs() < 1e-9);
        assert_eq!((b.calls, b.level, b.limit, b.fx), (4, "near", Some(3.5), 7.0));
        assert_eq!(b.models.iter().map(|l| (l.name.as_str(), l.calls)).collect::<Vec<_>>(), [("Opus", 1), ("Flash", 2), ("Odd", 1)]);
        assert!((b.models[1].yuan.unwrap() - 7.37).abs() < 1e-9 && b.models[0].yuan.is_none());
        assert_eq!((b.models[2].unpriced, b.models[1].cached), (1, 80));
        assert_eq!(b.profiles.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["Opus", "Flash Max", "Flash 快答", "Odd"]);
        assert_eq!((b.days.len(), b.months.len(), b.months.last().map(|m| m.0.as_str())), (1, 2, Some("2026-01")));
        assert_eq!(summary(&c, Some("2026-01")).unwrap().usd, 9.0);
        assert!(set_settings(&c, Some(-1.0), 6.7).is_err() && set_settings(&c, None, 0.0).is_err());
        set_settings(&c, None, FX_DEFAULT).unwrap();
        assert_eq!(settings(&c), (None, FX_DEFAULT));
    }

    #[test]
    fn a_meter_stops_at_the_limit_and_turns_with_the_month() {
        let mut m = Meter { month: "2026-11".into(), usd: 12.0, limit: Some(10.0), fx: 0.0, sink: None };
        assert_eq!((level(m.usd, m.limit), level(8.0, m.limit), level(7.9, m.limit), level(100.0, None)), ("over", "near", "ok", "ok"));
        m.turn("2026-12");
        assert_eq!((m.usd, m.fx()), (0.0, FX_DEFAULT));
    }

    #[test]
    fn a_call_is_billed_when_it_ends() {
        use crate::youzi::provider::{self, Options, Target};
        let ember = CloudModel { profile: "Ember".into(), ..model("muse-ember-1.0") };
        let before = gauge().usd;
        let target = Target::Mock { thinking: false, bill: Some(Box::new(ember.clone())) };
        tauri::async_runtime::block_on(provider::stream(target, vec![Msg::new("user", "你好")], Options::default(), |_| {})).unwrap();
        assert!(gauge().usd > before);
        // a call cut before its usage came: estimated from what went and came
        let mut t = Tally::new(Some(&ember), true, &[Msg::new("user", &"字".repeat(300))]);
        t.see(&Event::Content("回答".repeat(50)));
        assert!(t.sent > 0 && t.received > 0 && t.usage.is_none());
        let before = gauge().usd;
        drop(t);
        assert!(gauge().usd > before);
        // a request turned down before anything came costs nothing
        let before = gauge().usd;
        drop(Tally::new(Some(&ember), true, &[Msg::new("user", "x")]));
        drop(Tally::new(None, false, &[Msg::new("user", "x")]));
        assert_eq!(gauge().usd, before);
    }
}
