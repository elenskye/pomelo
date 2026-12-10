//! 定时任务 (v0.4 phase 7; requirements「柚子 · 定时任务、今日简报、年度总结」):
//! - A schedule: 名称, when (every day / a weekday / a day of the month / a day of a month, at HH:MM local time; a month
//!   without that day uses its last), the 模型预设, 提示词 (the question it asks; a workflow — 年度总结 — shows its
//!   `flow` instead), where the result goes (`target`: a 子对话, None = the main conversation), on / off. Ready-made
//!   (`builtin`, editable and deletable, never put back): 每周回顾, 每月回顾, 年度总结.
//! - Due = enabled and its latest time (≤ now) is after both the last time it ran for
//!   (`schedule_state`) and `since` (made / time changed / switched on: never runs for the past).
//!   The monitor checks every 30 s, so Pomelo closed at the time runs it when next open — once, for
//!   the latest time missed. Several due run one after another.
//! - A run: a background conversation (kind work, 2.0 P3; titled 「名称 · MM/DD」; what it wrote joins the main
//!   conversation tagged 「定时 · 名称」, unseen until looked at, `join`; 年度总结 only a line, Atlas keeps the letter) asking
//!   `prompt` under the model's rules (cloud rules for a cloud model), Pomelo's data read-only (no write tools), the
//!   记忆本's pinned layer with it (context.rs `reads_memory`); it runs beside replies being written (a local model takes turns). It may search the web (联网搜索 on
//!   and with its Key, chat.rs) and use the file toolboxes, whose cards wait in that conversation until the user
//!   ticks them (v0.8). Can't get a model → the conversation holds a failed reply saying why.
//! - Its 模型预设 (`model`: `profile:<id>`; None or a deleted one = 柚子现在选的, taken at run time) says the model and
//!   whether and how hard it thinks (`route`). A local one that isn't running is started and stopped after if this run
//!   started it and nothing else is writing; another local model running → that one is used and the result says so at
//!   the top.
//! - 立即运行 runs it now without touching its times. One schedule runs at a time.
//! - Edits are undoable (`with_youzi_undo`); the bookkeeping (`schedule_state`, the joined message) is
//!   not, and undoable edits never touch it.

use super::chat::{self, Extras, Outcome};
use super::store::NOW;
use super::{assist, profiles, Youzi, Route};
use crate::modules::common::{self, err, require, Tx};
use crate::AppState;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};

const NAME_MAX: usize = 30;
const PROMPT_MAX: usize = 2000;

/// When a schedule runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    /// day | week | month | year
    pub every: String,
    /// week: 1 (周一) … 7; month / year: 1 … 31; day: None.
    pub day: Option<i64>,
    /// year: 1 … 12; otherwise None.
    #[serde(default)]
    pub month: Option<i64>,
    /// HH:MM
    pub at: String,
}

impl Rule {
    fn runs_on(&self, date: &str) -> bool {
        match self.every.as_str() {
            "day" => true,
            "week" => common::weekday(date) as i64 == self.day.unwrap_or(1),
            every => {
                let (y, m, d) = (date[..4].parse::<i64>().unwrap_or(1970), date[5..7].parse::<u32>().unwrap_or(1), date[8..10].parse::<i64>().unwrap_or(1));
                (every != "year" || m as i64 == self.month.unwrap_or(1)) && d == self.day.unwrap_or(1).min(common::days_in_month(y, m) as i64)
            }
        }
    }
    /// 「每周一 09:00」
    pub fn text(&self) -> String {
        match (self.every.as_str(), self.day) {
            ("week", Some(d)) => format!("每周{} {}", common::WEEKDAYS[(d.clamp(1, 7) - 1) as usize], self.at),
            ("month", Some(d)) => format!("每月 {d} 号 {}", self.at),
            ("year", Some(d)) => format!("每年 {} 月 {d} 日 {}", self.month.unwrap_or(1), self.at),
            _ => format!("每天 {}", self.at),
        }
    }
}

/// Days looked back / ahead for a time (a year and a bit).
const SPAN: i64 = 400;

/// The latest time ("YYYY-MM-DD HH:MM") at or before `now` it runs at.
pub fn latest(rule: &Rule, now: &str) -> String {
    let today = &now[..10];
    (0..=SPAN)
        .map(|back| common::add_days(today, -back))
        .filter(|d| rule.runs_on(d))
        .map(|d| format!("{d} {}", rule.at))
        .find(|s| s.as_str() <= now)
        .unwrap_or_else(|| format!("{} {}", common::add_days(today, -SPAN - 1), rule.at))
}

/// The first time after `now` it runs at.
pub fn next(rule: &Rule, now: &str) -> String {
    let today = &now[..10];
    (0..=SPAN)
        .map(|fwd| common::add_days(today, fwd))
        .filter(|d| rule.runs_on(d))
        .map(|d| format!("{d} {}", rule.at))
        .find(|s| s.as_str() > now)
        .unwrap_or_else(|| format!("{} {}", common::add_days(today, SPAN + 1), rule.at))
}

/// Local time now, "YYYY-MM-DD HH:MM".
pub fn now(conn: &Connection) -> Result<String, String> {
    conn.query_row("SELECT strftime('%Y-%m-%d %H:%M', 'now', 'localtime')", [], |r| r.get(0)).map_err(err)
}

// ---------- records ----------

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    pub id: i64,
    pub name: String,
    pub prompt: String,
    #[serde(flatten)]
    pub rule: Rule,
    pub model: Option<String>,
    pub enabled: bool,
    pub builtin: Option<String>,
    /// 年度总结: a run keeps its conversation under 定时 (off: it goes once the letter is written, `drop_chat`).
    pub keep_chat: bool,
    /// The 子对话 its result goes into (2.0 P6), and its name; None: the main conversation.
    pub target: Option<i64>,
    pub target_name: Option<String>,
    /// A workflow (年度总结): how it goes, drawn in 定时 instead of its prompt.
    pub flow: Option<&'static [super::skills::Flow]>,
    /// The next time it runs ("YYYY-MM-DD HH:MM"; None when off).
    pub next: Option<String>,
    /// The conversation it wrote last, and when.
    pub last_session: Option<i64>,
    pub last_at: Option<String>,
    /// Running now (or waiting for its model).
    pub running: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleInput {
    pub name: String,
    pub prompt: String,
    pub every: String,
    #[serde(default)]
    pub day: Option<i64>,
    #[serde(default)]
    pub month: Option<i64>,
    pub at: String,
    #[serde(default)]
    pub model: Option<String>,
    /// 年度总结 only (the others write into their conversation, so it always stays).
    #[serde(default)]
    pub keep_chat: bool,
    /// A 子对话 to write into (None: the main conversation).
    #[serde(default)]
    pub target: Option<i64>,
}

/// Cleaned, or what's wrong.
pub fn check_input(i: &ScheduleInput) -> Result<(), String> {
    checked(i).map(|_| ())
}

fn checked(i: &ScheduleInput) -> Result<ScheduleInput, String> {
    let name = require(&i.name, "名称", NAME_MAX)?;
    let prompt = require(&i.prompt, "提示词", PROMPT_MAX)?;
    let (day, month) = match i.every.as_str() {
        "day" => (None, None),
        "week" => (Some(i.day.filter(|d| (1..=7).contains(d)).ok_or("请选星期几")?), None),
        "month" => (Some(i.day.filter(|d| (1..=31).contains(d)).ok_or("请选几号")?), None),
        "year" => (Some(i.day.filter(|d| (1..=31).contains(d)).ok_or("请选几号")?), Some(i.month.filter(|m| (1..=12).contains(m)).ok_or("请选几月")?)),
        _ => return Err("请选什么时候运行".into()),
    };
    let at = {
        let (h, m) = i.at.trim().split_once(':').ok_or("时间要写成 09:00 这样")?;
        match (h.parse::<u32>(), m.parse::<u32>()) {
            (Ok(h), Ok(m)) if h < 24 && m < 60 && m.to_string().len() <= 2 && h.to_string().len() <= 2 => format!("{h:02}:{m:02}"),
            _ => return Err("时间要写成 09:00 这样".into()),
        }
    };
    let model = i.model.as_deref().map(str::trim).filter(|m| !m.is_empty()).map(String::from);
    if model.as_deref().is_some_and(|m| profiles::id_of(m).is_none()) {
        return Err("不认识这个预设".into());
    }
    Ok(ScheduleInput { name, prompt, every: i.every.clone(), day, month, at, model, keep_chat: i.keep_chat, target: i.target })
}

/// A target has to be a 子对话 that is there.
fn check_target(conn: &Connection, target: Option<i64>) -> Result<(), String> {
    let Some(id) = target else { return Ok(()) };
    match conn.query_row("SELECT kind FROM sessions WHERE id = ?1", [id], |r| r.get::<_, String>(0)).optional().map_err(err)? {
        Some(k) if k == super::talk::SIDE => Ok(()),
        _ => Err("要写进的子对话不在了".into()),
    }
}

const COLS: &str = "s.id, s.name, s.prompt, s.every, s.day, s.at, s.model, s.enabled, s.builtin, \
    (SELECT max(x.id) FROM sessions x WHERE x.schedule_id = s.id), \
    (SELECT x.created_at FROM sessions x WHERE x.schedule_id = s.id ORDER BY x.id DESC LIMIT 1), \
    st.last_slot, strftime('%Y-%m-%d %H:%M', s.since, 'localtime'), s.month, s.keep_chat, \
    s.target, (SELECT x.title FROM sessions x WHERE x.id = s.target)";

struct Row {
    s: Schedule,
    last_slot: Option<String>,
    since: String,
}

fn rows(conn: &Connection, filter: &str, args: &[&dyn rusqlite::ToSql]) -> Result<Vec<Row>, String> {
    let sql = format!("SELECT {COLS} FROM schedules s LEFT JOIN schedule_state st ON st.schedule_id = s.id {filter} ORDER BY s.sort_order, s.id");
    let mut st = conn.prepare(&sql).map_err(err)?;
    let out = st
        .query_map(args, |r| {
            Ok(Row {
                s: Schedule {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    prompt: r.get(2)?,
                    rule: Rule { every: r.get(3)?, day: r.get(4)?, month: r.get(13)?, at: r.get(5)? },
                    model: r.get(6)?,
                    enabled: r.get(7)?,
                    flow: (r.get::<_, Option<String>>(8)?.as_deref() == Some(super::yearly::BUILTIN)).then_some(super::yearly::FLOW),
                    builtin: r.get(8)?,
                    keep_chat: r.get(14)?,
                    target: r.get(15)?,
                    target_name: r.get(16)?,
                    next: None,
                    last_session: r.get(9)?,
                    last_at: r.get(10)?,
                    running: false,
                },
                last_slot: r.get(11)?,
                since: r.get(12)?,
            })
        })
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    Ok(out)
}

pub fn list(conn: &Connection, now: &str) -> Result<Vec<Schedule>, String> {
    let running = current();
    Ok(rows(conn, "", &[])?
        .into_iter()
        .map(|r| {
            let mut s = r.s;
            s.next = s.enabled.then(|| next(&s.rule, now));
            s.running = running == Some(s.id);
            s
        })
        .collect())
}

pub fn get(conn: &Connection, id: i64) -> Result<Schedule, String> {
    rows(conn, "WHERE s.id = ?1", &[&id as &dyn rusqlite::ToSql])?.into_iter().next().map(|r| r.s).ok_or_else(|| "这个定时任务已经被删除了".into())
}

pub fn create(conn: &Connection, input: &ScheduleInput) -> Result<i64, String> {
    let i = checked(input)?;
    check_target(conn, i.target)?;
    conn.execute(
        "INSERT INTO schedules (name, prompt, every, day, month, at, model, keep_chat, target, sort_order) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, (SELECT coalesce(max(sort_order), -1) + 1 FROM schedules))",
        params![i.name, i.prompt, i.every, i.day, i.month, i.at, i.model, i.keep_chat, i.target],
    )
    .map_err(err)?;
    Ok(conn.last_insert_rowid())
}

/// A changed time counts only from now on.
pub fn update(conn: &Connection, id: i64, input: &ScheduleInput) -> Result<(), String> {
    let i = checked(input)?;
    check_target(conn, i.target)?;
    let old = get(conn, id)?;
    let rule = Rule { every: i.every.clone(), day: i.day, month: i.month, at: i.at.clone() };
    let since = if rule != old.rule { NOW } else { "since" };
    conn.execute(
        &format!("UPDATE schedules SET name = ?1, prompt = ?2, every = ?3, day = ?4, month = ?5, at = ?6, model = ?7, keep_chat = ?9, target = ?10, since = {since}, updated_at = {NOW} WHERE id = ?8"),
        params![i.name, i.prompt, i.every, i.day, i.month, i.at, i.model, id, i.keep_chat, i.target],
    )
    .map_err(err)?;
    Ok(())
}

/// Switched on: times missed while off don't run.
pub fn set_enabled(conn: &Connection, id: i64, on: bool) -> Result<(), String> {
    get(conn, id)?;
    conn.execute(
        &format!("UPDATE schedules SET enabled = ?1, since = CASE WHEN ?1 THEN {NOW} ELSE since END, updated_at = {NOW} WHERE id = ?2 AND enabled <> ?1"),
        params![on, id],
    )
    .map(|_| ())
    .map_err(err)
}

/// Its conversations stay (under 定时).
pub fn delete(conn: &Connection, id: i64) -> Result<(), String> {
    if conn.execute("DELETE FROM schedules WHERE id = ?1", [id]).map_err(err)? == 0 {
        return Err("这个定时任务已经被删除了".into());
    }
    Ok(())
}

/// The ones to run now, each with the time it runs for, in list order.
pub fn due(conn: &Connection, now: &str) -> Result<Vec<(i64, String)>, String> {
    Ok(rows(conn, "WHERE s.enabled", &[])?
        .into_iter()
        .filter_map(|r| {
            let slot = latest(&r.s.rule, now);
            let start = latest(&r.s.rule, &r.since).max(r.last_slot.unwrap_or_default());
            (slot > start).then_some((r.s.id, slot))
        })
        .collect())
}

/// It ran (or started running) for `slot`.
pub fn mark(conn: &Connection, id: i64, slot: &str) -> Result<(), String> {
    conn.execute(
        "INSERT INTO schedule_state (schedule_id, last_slot) SELECT id, ?2 FROM schedules WHERE id = ?1 ON CONFLICT (schedule_id) DO UPDATE SET last_slot = excluded.last_slot",
        params![id, slot],
    )
    .map(|_| ())
    .map_err(err)
}

/// 「每周回顾 · 10/19」
fn title(name: &str, now: &str) -> String {
    format!("{name} · {}/{}", now[5..7].trim_start_matches('0'), now[8..10].trim_start_matches('0'))
}

/// After a run: 年度总结 without 留对话 drops the conversation it wrote in (its run goes with it; the Atlas row keeps
/// the letter and the tabloid, run_id set null). A failed run keeps it, so why can be read. True when dropped.
pub fn drop_chat(conn: &Connection, s: &Schedule, session: i64, outcome: &Option<Result<(), String>>) -> Result<bool, String> {
    if s.builtin.as_deref() != Some(super::yearly::BUILTIN) || s.keep_chat || !matches!(outcome, Some(Ok(()))) {
        return Ok(false);
    }
    super::library::delete(conn, &[session])?;
    Ok(true)
}

/// Saves the question and an empty reply in a new background conversation (kind work, 2.0 P3: in no list; what it
/// writes joins the main conversation, `join`).
pub fn begin(conn: &Connection, s: &Schedule, now: &str, model: &str, model_name: &str) -> Result<chat::Begun, String> {
    let tx = Tx::begin(conn)?;
    tx.execute("INSERT INTO sessions (title, title_source, kind, scheduled, schedule_id) VALUES (?1, 'user', 'work', 1, ?2)", params![title(&s.name, now), s.id]).map_err(err)?;
    let session = tx.last_insert_rowid();
    let b = chat::begin_run_in(&tx, session, &[s.prompt.clone()], model, model_name, &Extras::default())?;
    tx.commit()?;
    Ok(b)
}

/// A run that couldn't get its model: the conversation (its id) and its run say why.
fn failed(conn: &Connection, s: &Schedule, now: &str, model: &str, model_name: &str, error: &str) -> Result<(i64, i64), String> {
    let b = begin(conn, s, now, model, model_name)?;
    chat::finish(conn, b.run_id, b.reply_id, &Outcome { state: "failed", error: Some(error.into()), ..Default::default() })?;
    Ok((b.session_id, b.run_id))
}

/// What a run wrote joins the main conversation — or the 子对话 it writes into (2.0 P6; one deleted since: the main
/// conversation) — tagged 「定时 · 名称」 (with its run: sources, cards); 年度总结 only says where the letter is (Atlas
/// keeps it). A failed or stopped run says so. Not under a reply still being written there (`busy`): it waits for it to
/// end (talk.rs `post`).
pub fn join(conn: &Connection, s: &Schedule, run: i64, year: Option<&str>, busy: &dyn Fn(i64) -> bool) -> Result<(), String> {
    let (state, error): (String, Option<String>) = conn.query_row("SELECT state, error FROM runs WHERE id = ?1", [run], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?;
    let content: String = conn.query_row("SELECT content FROM messages WHERE run_id = ?1 AND role = 'assistant' ORDER BY id DESC LIMIT 1", [run], |r| r.get(0)).optional().map_err(err)?.unwrap_or_default();
    let tag = format!("定时 · {}", s.name);
    let (text, keep_run) = match (state.as_str(), year) {
        ("completed", Some(y)) => (format!("{y} 年的年度总结写好了，在 Atlas 里。"), false),
        ("completed", None) => (content, true),
        ("failed", _) => (format!("这次没写成：{}", error.unwrap_or_default()), false),
        _ if content.trim().is_empty() => ("这次停下了，什么都没写。".to_string(), false),
        _ => (content, true),
    };
    let side: Option<i64> = match s.target {
        Some(t) => conn.query_row("SELECT id FROM sessions WHERE id = ?1 AND kind = 'side'", [t], |r| r.get(0)).optional().map_err(err)?,
        None => None,
    };
    super::talk::post(conn, side, &tag, &text, keep_run.then_some(run), busy)
}

/// How a run ended, for 系统通知: written, failed (why), or stopped (None).
fn ended(conn: &Connection, run_id: i64) -> Result<Option<Result<(), String>>, String> {
    let (state, error): (String, Option<String>) = conn.query_row("SELECT state, error FROM runs WHERE id = ?1", [run_id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?;
    Ok(match state.as_str() {
        "completed" => Some(Ok(())),
        "failed" => Some(Err(error.unwrap_or_default())),
        _ => None,
    })
}

// ---------- running ----------

/// The schedule running now (one at a time).
static CURRENT: Mutex<Option<i64>> = Mutex::new(None);
/// The monitor's check is going on.
static CHECKING: AtomicBool = AtomicBool::new(false);

pub(crate) fn current() -> Option<i64> {
    *CURRENT.lock().unwrap_or_else(|e| e.into_inner())
}

/// A schedule is running (or waiting for its model): a model it started mustn't be stopped by others.
pub fn running() -> bool {
    current().is_some()
}

/// The year a 年度总结 writes about: its time's year (one in January = the year just ended).
pub fn year_of(slot: &str) -> String {
    let y: i64 = slot[..4].parse().unwrap_or(1970);
    if &slot[5..7] == "01" { (y - 1).to_string() } else { y.to_string() }
}

/// Holds the one-at-a-time slot; freed when dropped.
struct Claim;

impl Claim {
    fn take(id: i64) -> Option<Claim> {
        let mut c = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
        if c.is_some() {
            return None;
        }
        *c = Some(id);
        Some(Claim)
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        *CURRENT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// What a run sends to: its profile (`model`: a profile's code; None or a deleted one = 柚子现在选的). A local profile's
/// model gets started if none is running (returns its key, to stop after); another running local model is used
/// instead, said in the notice.
pub(crate) async fn route(p: &Youzi, model: Option<&str>) -> Result<(Route, String, Option<String>), String> {
    let prof = p.profile(model)?;
    let Some(want) = prof.local_key().map(String::from) else { return Ok((p.route_of(&prof, true)?, String::new(), None)) };
    let started = assist::ready_local(p, Some(&want)).await?;
    let route = p.route_of(&prof, true)?;
    let used = route.model.strip_prefix("local:").unwrap_or_default();
    let notice = if want != used {
        let name = |k: &str| p.runtime.local_status().models.into_iter().find(|m| m.key == k).map_or(k.to_string(), |m| m.name);
        format!("（「{}」用的是 {}，到点时正在运行的是 {}，用了它。）", prof.name, name(&want), name(used))
    } else {
        String::new()
    };
    Ok((route, notice, started))
}

/// Starts the note (the mock model answers by it).
pub const NOTE_MARK: &str = "【定时任务】";

/// What the model is told besides the question (end of the system message).
pub(crate) fn note(name: &str, rule: &Rule, now: &str) -> String {
    format!("{NOTE_MARK}这是用户设的定时任务「{name}」（{}），{now} 自动运行，用户现在不在：不要反问，直接查数据写好。柚儿园的数据只能读，不能记录或修改。任务要用到网上的新信息时可以联网搜索（有这个工具的话）；任务要改文件、存成 Word 或 Excel 时用工具箱：直接改，这次运行结束时写进文件（新建的存到桌面），用户能在这个对话里一键撤销；文件正开着或在受保护的地方时改动放进确认卡片，回答里写明等用户确认。", rule.text())
}

/// Runs `id` for `slot` (None = 立即运行, now): writes the conversation (in its own slot, beside
/// whatever else is written; a local model takes turns), then stops a local model it started and posts 系统通知 (notify.rs).
/// 年度总结 (builtin yearly) reads the year month by month (yearly.rs).
async fn run(app: &AppHandle, id: i64, slot: Option<String>) -> Result<(), String> {
    let st = app.state::<AppState>();
    let p = &st.youzi;
    let s = p.with_db(|c| get(c, id))?;
    let routed = route(p, s.model.as_deref()).await;
    let at = p.with_db(|c| now(c))?;
    let mut started = None;
    let yearly = s.builtin.as_deref() == Some(super::yearly::BUILTIN);
    let outcome = match routed {
        Ok((route, notice, by_us)) => {
            started = by_us;
            let mut b = p.with_db(|c| begin(c, &s, &at, &route.model, &route.name))?;
            b.request.read_only = true;
            b.request.notice = notice;
            if yearly {
                let year = year_of(slot.as_deref().unwrap_or(&at));
                super::atlas::set_writing(Some(year.clone()));
                b.request.yearly = Some(year);
            } else {
                b.request.system = [b.request.system.as_str(), &note(&s.name, &s.rule, &at)].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("\n\n");
            }
            let (run_id, session) = (b.run_id, b.session_id);
            chat::start(app, b, route, Channel::new(|_| Ok(())));
            while p.runs.holds(run_id) {
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            if yearly {
                super::atlas::set_writing(None);
            }
            let ended = p.with_db(|c| ended(c, run_id))?;
            let year = yearly.then(|| year_of(slot.as_deref().unwrap_or(&at)));
            p.with_db(|c| join(c, &s, run_id, year.as_deref(), &|x| p.runs.busy_in(x)))?;
            p.with_db(|c| drop_chat(c, &s, session, &ended))?;
            (session, ended)
        }
        Err(e) => {
            let code = p.profile(s.model.as_deref()).map(|x| x.code()).unwrap_or_default();
            let (session, run) = p.with_db(|c| failed(c, &s, &at, &code, &model_name(p, &code), &e))?;
            p.with_db(|c| join(c, &s, run, None, &|x| p.runs.busy_in(x)))?;
            (session, Some(Err(e)))
        }
    };
    if let Some(key) = started {
        if !p.runs.using("local") && !super::brief::writing() && p.runtime.local_status().active.is_some_and(|m| m.key == key) {
            p.runtime.stop().await;
        }
    }
    p.changed();
    // its notification opens the main conversation, where the result joined
    let main = p.with_db(|c| super::talk::main_id(c)).unwrap_or(outcome.0);
    crate::notify::schedule_done(app, &s.name, main, yearly, outcome.1);
    Ok(())
}

pub(crate) fn model_name(p: &Youzi, code: &str) -> String {
    match code.split_once(':') {
        Some(("profile", id)) => p.with_db(|c| profiles::get(c, id)).ok().flatten().map_or(id.to_string(), |x| x.name),
        Some(("cloud", id)) => p.with_db(|c| super::cloud::model(c, id)).ok().flatten().map_or(id.to_string(), |m| m.name),
        Some((_, key)) => p.runtime.local_status().models.into_iter().find(|m| m.key == key).map_or(key.to_string(), |m| m.name),
        None => "本地模型".into(),
    }
}

/// The monitor's check (every 30 s): runs what's due, one after another (beside replies being written).
pub async fn check(app: AppHandle) {
    if CHECKING.swap(true, Ordering::SeqCst) {
        return;
    }
    loop {
        let st = app.state::<AppState>();
        if !st.youzi.is_open() || current().is_some() {
            break;
        }
        let Some((id, slot)) = st.youzi.with_db(|c| due(c, &now(c)?)).ok().and_then(|d| d.into_iter().next()) else { break };
        let Some(claim) = Claim::take(id) else { break };
        let _ = st.youzi.with_db(|c| mark(c, id, &slot));
        if let Err(e) = run(&app, id, Some(slot)).await {
            eprintln!("schedule {id} failed: {e}");
        }
        drop(claim);
    }
    CHECKING.store(false, Ordering::SeqCst);
}

// ---------- commands ----------

/// `model` names a profile that's there (None = 柚子现在选的: taken as it is at run time).
pub(crate) fn check_model(p: &Youzi, model: &Option<String>) -> Result<(), String> {
    check_model_change(p, None, model)
}

/// As `check_model`, but the profile it had (`old`) passes even if deleted since: the rest of that setting must
/// still save (the run says the profile is gone).
pub(crate) fn check_model_change(p: &Youzi, old: Option<&str>, model: &Option<String>) -> Result<(), String> {
    if model.is_some() && model.as_deref() == old {
        return Ok(());
    }
    match model.as_deref() {
        None => Ok(()),
        Some(m) => match profiles::id_of(m) {
            Some(id) if p.with_db(|c| profiles::get(c, id))?.is_some() => Ok(()),
            Some(_) => Err("这个预设已经被删除了，换一个".into()),
            None => Err("不认识这个预设".into()),
        },
    }
}

#[tauri::command]
pub fn youzi_schedules(state: State<AppState>) -> Result<Vec<Schedule>, String> {
    state.youzi.with_db(|c| list(c, &now(c)?))
}

/// `id` None = a new one. Returns its id.
#[tauri::command]
pub fn youzi_schedule_save(state: State<AppState>, id: Option<i64>, input: ScheduleInput) -> Result<i64, String> {
    let old = match id {
        Some(id) => state.youzi.with_db(|c| get(c, id))?.model,
        None => None,
    };
    let model = input.model.as_deref().map(str::trim).filter(|m| !m.is_empty()).map(String::from);
    check_model_change(&state.youzi, old.as_deref(), &model)?;
    match id {
        Some(id) => state.with_youzi_undo("修改定时任务", |c| update(c, id, &input).map(|_| id)),
        None => state.with_youzi_undo("新建定时任务", |c| create(c, &input)),
    }
}

#[tauri::command]
pub fn youzi_schedule_enable(state: State<AppState>, id: i64, enabled: bool) -> Result<(), String> {
    state.with_youzi_undo(if enabled { "打开定时任务" } else { "关闭定时任务" }, |c| set_enabled(c, id, enabled))
}

#[tauri::command]
pub fn youzi_schedule_delete(state: State<AppState>, id: i64) -> Result<(), String> {
    if current() == Some(id) {
        return Err("这个定时任务正在运行，等它写完再删除。".into());
    }
    state.with_youzi_undo("删除定时任务", |c| delete(c, id))
}

/// 立即运行: starts in the background (the model may need starting); the conversation appears under 定时.
#[tauri::command]
pub fn youzi_schedule_run(app: AppHandle, id: i64) -> Result<(), String> {
    let st = app.state::<AppState>();
    st.youzi.with_db(|c| get(c, id))?;
    let claim = Claim::take(id).ok_or("有一个定时任务正在运行，等它写完再试。")?;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = run(&app, id, None).await {
            eprintln!("schedule {id} failed: {e}");
        }
        drop(claim);
    });
    Ok(())
}

/// Atlas: writes 年度总结 for `year` now (None = this year up to today; a past year = 补做, the whole year), with the
/// 年度总结 schedule's model and settings. One more row of Atlas's history either way.
#[tauri::command]
pub fn atlas_run(app: AppHandle, year: Option<String>) -> Result<(), String> {
    let st = app.state::<AppState>();
    let today = st.with_db(|c| crate::modules::todo::today(c))?;
    let slot = match year {
        Some(y) => {
            if y.len() != 4 || y.parse::<i64>().is_err() || y.as_str() > &today[..4] || y.as_str() < "2000" {
                return Err("这一年做不了年度总结。".into());
            }
            // a past year: as if run on its last evening (year_of); this year: now, up to today
            (y.as_str() < &today[..4]).then(|| format!("{y}-12-31 21:00"))
        }
        None => None,
    };
    let id = st.youzi.with_db(|c| list(c, &now(c)?))?.into_iter().find(|s| s.builtin.as_deref() == Some(super::yearly::BUILTIN)).map(|s| s.id).ok_or("「年度总结」这个定时任务被删掉了，Atlas 靠它写。在柚子的「定时」里把它恢复回来再试。")?;
    let claim = Claim::take(id).ok_or("有一个定时任务正在运行，等它写完再试。")?;
    tauri::async_runtime::spawn(async move {
        if let Err(e) = run(&app, id, slot).await {
            eprintln!("atlas run failed: {e}");
        }
        super::atlas::set_writing(None);
        drop(claim);
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youzi::store::tests::memory_db;

    fn rule(every: &str, day: Option<i64>, at: &str) -> Rule {
        Rule { every: every.into(), day, month: None, at: at.into() }
    }
    fn input(name: &str, every: &str, day: Option<i64>, at: &str) -> ScheduleInput {
        ScheduleInput { name: name.into(), prompt: "回顾一下".into(), every: every.into(), day, month: None, at: at.into(), model: None, keep_chat: false, target: None }
    }

    #[test]
    fn times_before_and_after_now() {
        // 2026-10-14 is a Wednesday
        let daily = rule("day", None, "10:02");
        assert_eq!(latest(&daily, "2026-10-14 10:01"), "2026-10-13 10:02");
        assert_eq!(latest(&daily, "2026-10-14 10:02"), "2026-10-14 10:02");
        assert_eq!(next(&daily, "2026-10-14 10:02"), "2026-10-15 10:02");
        let monday = rule("week", Some(1), "09:00");
        assert_eq!(latest(&monday, "2026-10-14 08:00"), "2026-10-12 09:00");
        assert_eq!(next(&monday, "2026-10-14 08:00"), "2026-10-19 09:00");
        assert_eq!(latest(&monday, "2026-10-12 08:59"), "2026-10-05 09:00");
        // the 31st in a 30-day month is its last day; February too
        let end = rule("month", Some(31), "21:00");
        assert_eq!(latest(&end, "2026-10-14 12:00"), "2026-09-30 21:00");
        assert_eq!(next(&end, "2027-02-01 00:00"), "2027-02-28 21:00");
        let first = rule("month", Some(1), "09:00");
        assert_eq!(latest(&first, "2027-01-01 08:00"), "2026-12-01 09:00");
        assert_eq!(monday.text(), "每周一 09:00");
        assert_eq!(end.text(), "每月 31 号 21:00");
    }

    #[test]
    fn inputs_are_checked() {
        let ok = checked(&input(" 早报 ", "day", Some(3), "9:5")).unwrap();
        assert_eq!((ok.name.as_str(), ok.day, ok.at.as_str()), ("早报", None, "09:05"));
        assert!(checked(&input("", "day", None, "09:00")).is_err());
        assert!(checked(&input("a", "week", Some(8), "09:00")).is_err());
        assert!(checked(&input("a", "month", None, "09:00")).is_err());
        assert!(checked(&input("a", "day", None, "24:00")).is_err());
        assert!(checked(&input("a", "day", None, "0900")).is_err());
        assert!(checked(&input("a", "year", None, "09:00")).is_err());
        assert!(checked(&ScheduleInput { model: Some("gpt".into()), ..input("a", "day", None, "09:00") }).is_err());
    }

    /// `since` set to a local time (the test's "now" is made up, so it's set directly).
    fn set_since(c: &Connection, id: i64, local: &str) {
        c.execute("UPDATE schedules SET since = strftime('%Y-%m-%dT%H:%M:%fZ', ?1, 'utc') WHERE id = ?2", params![format!("{local}:00"), id]).unwrap();
    }

    #[test]
    fn due_once_for_the_latest_missed_and_never_for_the_past() {
        let c = memory_db();
        // the ready-made two
        let all = list(&c, "2026-10-14 10:00").unwrap();
        assert_eq!(all.iter().map(|s| (s.name.as_str(), s.builtin.as_deref())).collect::<Vec<_>>(), [("每周回顾", Some("weekly")), ("每月回顾", Some("monthly")), ("年度总结", Some("yearly"))]);
        assert_eq!(all[2].next.as_deref(), Some("2026-12-31 21:00"));
        assert_eq!(all[2].rule.text(), "每年 12 月 31 日 21:00");
        // 年度总结 is a workflow: its flow is shown, the others' prompts
        assert!(all[2].flow == Some(crate::youzi::yearly::FLOW) && all[0].flow.is_none() && all[1].flow.is_none());
        assert_eq!(all[0].next.as_deref(), Some("2026-10-19 09:00"));
        for s in &all {
            set_since(&c, s.id, "2026-10-14 10:00");
        }
        // made at 10:00 for 10:02: not before, due at 10:02
        let id = create(&c, &input("两分钟后", "day", None, "10:02")).unwrap();
        set_since(&c, id, "2026-10-14 10:00");
        assert!(due(&c, "2026-10-14 10:01").unwrap().is_empty());
        assert_eq!(due(&c, "2026-10-14 10:02").unwrap(), [(id, "2026-10-14 10:02".to_string())]);
        mark(&c, id, "2026-10-14 10:02").unwrap();
        assert!(due(&c, "2026-10-14 10:30").unwrap().is_empty());
        // closed for three days: once, for the latest
        assert_eq!(due(&c, "2026-10-17 11:00").unwrap(), [(id, "2026-10-17 10:02".to_string())]);
        // the 每周回顾 too, once 周一 09:00 has passed
        let weekly = all[0].id;
        assert_eq!(due(&c, "2026-10-19 09:30").unwrap().iter().map(|d| d.0).collect::<Vec<_>>(), [weekly, id]);
        mark(&c, weekly, "2026-10-19 09:00").unwrap();

        // changing the time only counts from then on; switching on doesn't run what was missed while off
        update(&c, id, &input("两分钟后", "day", None, "09:00")).unwrap();
        set_since(&c, id, "2026-10-17 11:00");
        assert!(due(&c, "2026-10-17 11:05").unwrap().iter().all(|d| d.0 != id));
        assert_eq!(due(&c, "2026-10-18 09:00").unwrap(), [(id, "2026-10-18 09:00".to_string())]);
        set_enabled(&c, id, false).unwrap();
        assert!(due(&c, "2026-10-18 09:00").unwrap().is_empty());
        set_enabled(&c, id, true).unwrap();
        set_since(&c, id, "2026-10-20 12:00");
        assert!(due(&c, "2026-10-20 12:00").unwrap().is_empty());
        // a rename keeps a pending time
        update(&c, id, &ScheduleInput { prompt: "换个说法".into(), ..input("改名了", "day", None, "09:00") }).unwrap();
        assert_eq!(due(&c, "2026-10-21 09:01").unwrap(), [(id, "2026-10-21 09:00".to_string())]);
        delete(&c, id).unwrap();
        assert!(get(&c, id).is_err());
        assert!(delete(&c, id).is_err());
    }

    #[test]
    fn the_model_is_a_profile() {
        let c = memory_db();
        let id = create(&c, &ScheduleInput { model: Some(" profile:terra ".into()), ..input("早报", "day", None, "08:00") }).unwrap();
        assert_eq!(get(&c, id).unwrap().model.as_deref(), Some("profile:terra"));
        assert_eq!(create(&c, &ScheduleInput { model: Some("cloud:deepseek-flash".into()), ..input("晚报", "day", None, "20:00") }).unwrap_err(), "不认识这个预设");
        // a file from before 思考 (format 12) still reads; its 思考 is the profile's now
        let old: ScheduleInput = serde_json::from_str(r#"{"name":"a","prompt":"b","every":"day","at":"09:00","thinking":false,"effort":"high"}"#).unwrap();
        assert!(old.model.is_none() && !old.keep_chat);
        let b = begin(&c, &get(&c, id).unwrap(), "2026-10-14 10:00", "cloud:gpt-6.1-terra", "Terra").unwrap();
        assert_eq!(super::super::talk::kind(&c, b.session_id).unwrap(), super::super::talk::WORK);
    }

    #[test]
    fn yearly_drops_its_conversation_unless_kept() {
        let c = memory_db();
        let yearly = list(&c, "2026-10-14 10:00").unwrap().into_iter().find(|s| s.builtin.as_deref() == Some(crate::youzi::yearly::BUILTIN)).unwrap();
        assert!(!yearly.keep_chat, "off unless switched on");
        let write = |s: &Schedule| {
            let b = begin(&c, s, "2026-12-31 22:00", "local:x", "X").unwrap();
            c.execute("INSERT INTO year_atlas (run_id, year, letter, snapshot, model, model_name) VALUES (?1, '2026', '见字如面', '{}', 'local:x', 'X')", [b.run_id]).unwrap();
            b.session_id
        };
        let atlas_runs = || c.query_row("SELECT count(*), count(run_id) FROM year_atlas", [], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))).unwrap();
        // written: the conversation and its run go, the tabloid and the letter stay
        let session = write(&yearly);
        assert!(drop_chat(&c, &yearly, session, &Some(Ok(()))).unwrap());
        assert!(c.query_row("SELECT count(*) FROM sessions WHERE id = ?1", [session], |r| r.get::<_, i64>(0)).unwrap() == 0);
        assert_eq!(atlas_runs(), (1, 0));
        // failed or stopped: kept, so why can be read
        let session = write(&yearly);
        assert!(!drop_chat(&c, &yearly, session, &Some(Err("模型没回".into()))).unwrap());
        assert!(!drop_chat(&c, &yearly, session, &None).unwrap());
        // 留对话 on: kept (saved with the rest, one step)
        update(&c, yearly.id, &ScheduleInput { keep_chat: true, month: yearly.rule.month, ..input(&yearly.name, &yearly.rule.every, yearly.rule.day, &yearly.rule.at) }).unwrap();
        let kept = get(&c, yearly.id).unwrap();
        assert!(kept.keep_chat);
        let session = write(&kept);
        assert!(!drop_chat(&c, &kept, session, &Some(Ok(()))).unwrap());
        // the others always keep theirs (it's where they write)
        let weekly = list(&c, "2026-10-14 10:00").unwrap().into_iter().find(|s| s.builtin.as_deref() == Some("weekly")).unwrap();
        let session = begin(&c, &weekly, "2026-10-14 10:00", "local:x", "X").unwrap().session_id;
        assert!(!drop_chat(&c, &weekly, session, &Some(Ok(()))).unwrap());
    }

    #[test]
    fn runs_join_the_main_conversation_unseen() {
        let c = memory_db();
        let id = create(&c, &input("早报", "day", None, "08:00")).unwrap();
        let s = get(&c, id).unwrap();
        let b = begin(&c, &s, "2026-10-14 08:00", "local:x", "X").unwrap();
        assert_eq!(super::super::talk::kind(&c, b.session_id).unwrap(), super::super::talk::WORK);
        assert_eq!(get(&c, id).unwrap().last_session, Some(b.session_id));
        chat::finish(&c, b.run_id, b.reply_id, &Outcome { state: "completed", content: "今天晴".into(), ..Default::default() }).unwrap();
        join(&c, &s, b.run_id, None, &|_| false).unwrap();
        assert_eq!(super::super::talk::unseen(&c), 1);
        let main = super::super::talk::main_id(&c).unwrap();
        let shown = chat::path(&c, main).unwrap();
        assert_eq!((shown[0].tag.as_deref(), shown[0].content.as_str(), shown[0].unseen), (Some("定时 · 早报"), "今天晴", true));
        super::super::talk::seen(&c).unwrap();
        assert_eq!(super::super::talk::unseen(&c), 0);
        // a failed one says why
        let (_, run) = failed(&c, &s, "2026-10-15 08:00", "local:x", "X", "本地模型没能启动：x").unwrap();
        join(&c, &s, run, None, &|_| false).unwrap();
        let shown = chat::path(&c, main).unwrap();
        assert_eq!(shown[1].content, "这次没写成：本地模型没能启动：x");
        // 年度总结 leaves one line
        join(&c, &s, b.run_id, Some("2026"), &|_| false).unwrap();
        assert_eq!(chat::path(&c, main).unwrap()[2].content, "2026 年的年度总结写好了，在 Atlas 里。");
        // a reply being written there: it waits for it to end (2.0 review)
        join(&c, &s, b.run_id, None, &|_| true).unwrap();
        assert_eq!(chat::path(&c, main).unwrap().len(), 3);
        super::super::talk::flush(&c, &|_| false).unwrap();
        assert_eq!(chat::path(&c, main).unwrap()[3].content, "今天晴");
    }

    /// 2.0 P6: one set to a 子对话 writes there, run after run; deleting that 子对话 sends it back to the main conversation.
    #[test]
    fn runs_go_on_in_the_side_conversation_they_write_into() {
        use super::super::{library, talk};
        let c = memory_db();
        let side = library::create(&c, "晨读", "", None).unwrap();
        assert!(create(&c, &ScheduleInput { target: Some(talk::main_id(&c).unwrap()), ..input("早报", "day", None, "08:00") }).unwrap_err().contains("子对话"));
        let id = create(&c, &ScheduleInput { target: Some(side), ..input("早报", "day", None, "08:00") }).unwrap();
        let s = get(&c, id).unwrap();
        assert_eq!((s.target, s.target_name.as_deref()), (Some(side), Some("晨读")));
        for (day, text) in [("2026-10-14", "第一篇"), ("2026-10-15", "第二篇")] {
            let b = begin(&c, &s, &format!("{day} 08:00"), "local:x", "X").unwrap();
            chat::finish(&c, b.run_id, b.reply_id, &Outcome { state: "completed", content: text.into(), ..Default::default() }).unwrap();
            join(&c, &s, b.run_id, None, &|_| false).unwrap();
        }
        let shown = chat::path(&c, side).unwrap();
        assert_eq!(shown.iter().map(|m| (m.tag.as_deref(), m.content.as_str(), m.unseen)).collect::<Vec<_>>(), [(Some("定时 · 早报"), "第一篇", true), (Some("定时 · 早报"), "第二篇", true)]);
        assert!(chat::path(&c, talk::main_id(&c).unwrap()).unwrap().is_empty());
        assert_eq!(library::list(&c).unwrap()[0].unseen, 2);
        library::seen(&c, side).unwrap();
        assert_eq!(library::list(&c).unwrap()[0].unseen, 0);
        // the 子对话 deleted: back to the main conversation
        library::delete(&c, &[side]).unwrap();
        let s = get(&c, id).unwrap();
        assert_eq!(s.target, None);
        let b = begin(&c, &s, "2026-10-16 08:00", "local:x", "X").unwrap();
        chat::finish(&c, b.run_id, b.reply_id, &Outcome { state: "completed", content: "第三篇".into(), ..Default::default() }).unwrap();
        join(&c, &s, b.run_id, None, &|_| false).unwrap();
        assert_eq!(chat::path(&c, talk::main_id(&c).unwrap()).unwrap()[0].content, "第三篇");
    }
}
