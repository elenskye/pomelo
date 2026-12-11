//! 2.0 P4 回想: what a question in the main conversation brings back from long ago, the 翻旧对话 tool, and the days the
//! calendar marks (requirements「柚子（AI）· 主对话」).
//! - Every question (no model): the question and the two turns before it are embedded and matched against the chunks
//!   of closed segments (tidy.rs, search.db `talk_chunks`) that end before the recent text; the POOL best at POOL_MIN
//!   or more go to the rerank model, which keeps KEEP. Each comes with the piece before and after it in its segment.
//!   They go after the question only (never into the history), and the reply's run keeps them (`run_recalls`) for its
//!   「想起了」 line. With the embedding or rerank service down nothing is recalled and the run says why
//!   (`runs.recall_note`).
//! - 翻旧对话 (`talk_recall`, read-only): 柚子 searching what was said before, by words and meaning (search.db's
//!   messages), in the main conversation and the 子对话 that aren't 私密, optionally within dates; numbered like
//!   pomelo_search's results (pomelo_read reads one with the messages around it). pomelo_search no longer covers
//!   conversations.
//! - Days: the main conversation's days with messages, by month (the calendar), and the first message of a day.

use super::cite::{self, Sources};
use super::data::{Access, Answer};
use super::embed::{self, cosine, Input, Space};
use super::tidy;
use crate::modules::common::err;
use crate::search::query::{self, Way};
use crate::AppState;
use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Manager, State};

pub const POOL: usize = super::rerank::CANDIDATES;
pub const POOL_MIN: f32 = 0.30;
pub const KEEP: usize = 6;
pub const TOOL: &str = "talk_recall";
const RESULTS: usize = 12;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Recalled {
    pub segment_id: Option<i64>,
    pub message_id: Option<i64>,
    /// Local day (YYYY-MM-DD).
    pub day: String,
    pub topic: String,
    /// The piece with the ones around it.
    pub text: String,
}

/// A chunk as recall reads it.
#[derive(Debug, Clone)]
pub struct Chunk {
    pub segment: i64,
    pub ordinal: i64,
    pub message: i64,
    pub text: String,
    pub vector: Vec<f32>,
}

/// The chunks in `space` of messages before `before`.
pub fn chunks(search: &Connection, space: &Space, before: i64) -> Result<Vec<Chunk>, String> {
    let mut st = search
        .prepare("SELECT segment_id, ordinal, message_id, text, vector FROM talk_chunks WHERE model = ?1 AND dimension = ?2 AND chunk_version = ?3 AND message_id > 0 AND message_id < ?4 ORDER BY segment_id, ordinal")
        .map_err(err)?;
    let rows = st
        .query_map(params![space.model, space.dimension, space.chunks, before], |r| {
            let b: Vec<u8> = r.get(4)?;
            Ok(Chunk { segment: r.get(0)?, ordinal: r.get(1)?, message: r.get(2)?, text: r.get(3)?, vector: b.chunks_exact(4).map(|x| f32::from_le_bytes([x[0], x[1], x[2], x[3]])).collect() })
        })
        .map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

/// The POOL most similar (POOL_MIN or more), best first.
pub fn pool(q: &[f32], all: &[Chunk]) -> Vec<usize> {
    let mut scored: Vec<(f32, usize)> = all.iter().enumerate().map(|(i, c)| (cosine(q, &c.vector), i)).filter(|x| x.0 >= POOL_MIN).collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().take(POOL).map(|x| x.1).collect()
}

/// `picked` (indexes into `all`) with the pieces around them, as recalled: in the order the conversation had them.
pub fn around(conn: &Connection, all: &[Chunk], picked: &[usize]) -> Result<Vec<Recalled>, String> {
    let mut picked = picked.to_vec();
    picked.sort_by_key(|i| (all[*i].segment, all[*i].ordinal));
    let mut out: Vec<Recalled> = vec![];
    let mut last: Option<(i64, i64)> = None;
    for i in picked {
        let c = &all[i];
        // next to the one before in the same segment: one passage
        let joined = last.is_some_and(|(s, o)| s == c.segment && c.ordinal <= o + 2);
        let at = |o: i64| all.iter().find(|x| x.segment == c.segment && x.ordinal == o);
        if joined {
            let r = out.last_mut().expect("joined to one");
            for x in [Some(c), at(c.ordinal + 1)].into_iter().flatten() {
                if !r.text.contains(&x.text) {
                    r.text = format!("{}\n{}", r.text, x.text);
                }
            }
        } else {
            let seg = tidy::segment(conn, c.segment)?;
            let day: String = match &seg {
                Some(s) => conn.query_row("SELECT date(?1, 'localtime')", [&s.started_at], |r| r.get(0)).map_err(err)?,
                None => String::new(),
            };
            let text = [at(c.ordinal - 1), Some(c), at(c.ordinal + 1)].into_iter().flatten().map(|x| x.text.as_str()).collect::<Vec<_>>().join("\n");
            out.push(Recalled { segment_id: Some(c.segment), message_id: Some(c.message), day, topic: seg.map(|s| s.topic).unwrap_or_default(), text });
        }
        last = Some((c.segment, c.ordinal));
    }
    Ok(out)
}

pub const HEAD: &str = "【想起的旧片段：很久以前聊过的、和这句话可能有关的几段原话（不在上面的对话里）。用得上就用，用不上就别提】";

/// What follows the question.
pub fn block(recalled: &[Recalled]) -> String {
    if recalled.is_empty() {
        return String::new();
    }
    let parts: Vec<String> = recalled.iter().map(|r| format!("### {}{}\n{}", tidy::md(&r.day), if r.topic.is_empty() { String::new() } else { format!(" · {}", r.topic) }, r.text)).collect();
    format!("{HEAD}\n\n{}", parts.join("\n\n"))
}

/// What a question is matched by: it and the two turns before it (the history's last four messages).
pub fn query_text(question: &str, history: &[super::provider::Msg]) -> String {
    let mut parts: Vec<String> = history.iter().rev().take(4).rev().map(|m| m.content.chars().take(300).collect()).collect();
    parts.push(question.to_string());
    parts.join("\n")
}

/// Recalls for `query` among the chunks before `before` (the recent text's start). Err: why nothing could be.
pub async fn find(app: &AppHandle, query: &str, before: i64) -> Result<Vec<Recalled>, String> {
    let st = app.state::<AppState>();
    // nothing to look through: no service is started for it
    let space = embed::space(&st.youzi, tidy::CHUNKS);
    let all = st.search.with_db(|s| chunks(s, &space, before))?;
    if all.is_empty() {
        return Ok(vec![]);
    }
    let model = embed::prepare(app).await.map_err(|_| "向量服务没开，这次没回想以前的对话".to_string())?;
    let q = embed::embed(&st.youzi.runtime, &model, &[query.to_string()], Input::TalkQuery).await.map_err(|_| "向量服务没回应，这次没回想以前的对话".to_string())?.pop().unwrap_or_default();
    let pool = pool(&q, &all);
    if pool.is_empty() {
        return Ok(vec![]);
    }
    let rerank = super::rerank::prepare(app).await.map_err(|_| "重排服务没开，这次没回想以前的对话".to_string())?;
    let texts: Vec<String> = pool.iter().map(|i| all[*i].text.clone()).collect();
    let scores = super::rerank::scores(&st.youzi.runtime, &rerank, query, &texts).await.map_err(|_| "重排服务没回应，这次没回想以前的对话".to_string())?;
    let picked = super::rerank::order(&pool, &scores, KEEP);
    st.youzi.with_db(|c| around(c, &all, &picked))
}

pub fn record(conn: &Connection, run: i64, recalled: &[Recalled], note: Option<&str>) -> Result<(), String> {
    for (i, r) in recalled.iter().enumerate() {
        conn.execute("INSERT OR REPLACE INTO run_recalls (run_id, position, segment_id, message_id, day, topic, text) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)", params![run, i as i64, r.segment_id, r.message_id, r.day, r.topic, r.text])
            .map_err(err)?;
    }
    conn.execute("UPDATE runs SET recall_note = ?1 WHERE id = ?2", params![note, run]).map(|_| ()).map_err(err)
}

pub fn of_run(conn: &Connection, run: i64) -> Result<(Vec<Recalled>, Option<String>), String> {
    let mut st = conn.prepare("SELECT segment_id, message_id, day, topic, text FROM run_recalls WHERE run_id = ?1 ORDER BY position").map_err(err)?;
    let rows = st.query_map([run], |r| Ok(Recalled { segment_id: r.get(0)?, message_id: r.get(1)?, day: r.get(2)?, topic: r.get(3)?, text: r.get(4)? })).map_err(err)?;
    let list = rows.collect::<Result<Vec<_>, _>>().map_err(err)?;
    let note: Option<String> = conn.query_row("SELECT recall_note FROM runs WHERE id = ?1", [run], |r| r.get(0)).unwrap_or(None);
    Ok((list, note))
}

// ---------- 翻旧对话 ----------

pub fn tool() -> Value {
    json!({ "type": "function", "function": {
        "name": TOOL,
        "description": "翻以前和 Elen 聊过的话（主对话和不私密的子对话），按字和按意思一起找。系统消息里的摘要不够细、或想确认当时的原话时用；可以限定日期。结果带编号 [n]：回答里用到时标出编号；要看某条前后的原话用 pomelo_read。",
        "parameters": { "type": "object", "properties": {
            "query": { "type": "string", "description": "要找的事，用自然的说法（比如「雅思目标」「租房预算」）" },
            "since": { "type": "string", "description": "从哪天起，YYYY-MM-DD；不填就不限" },
            "until": { "type": "string", "description": "到哪天为止，YYYY-MM-DD；不填就不限" },
        }, "required": ["query"] },
    } })
}

fn answer(label: String, state: &'static str, text: String) -> Answer {
    Answer { module: None, label, state, text, records: vec![] }
}

fn day_arg(v: &Value) -> Option<String> {
    v.as_str().map(str::trim).filter(|d| d.len() == 10 && d.as_bytes()[4] == b'-' && d.as_bytes()[7] == b'-').map(String::from)
}

/// Runs 翻旧对话: what it finds joins `sources` like pomelo_search's results.
pub async fn search(app: &AppHandle, access: &Access, sources: &mut Sources, arguments: &str, budget: i64) -> Answer {
    let args: Value = serde_json::from_str(arguments).unwrap_or(Value::Null);
    let q = args["query"].as_str().unwrap_or("").trim().to_string();
    if q.is_empty() {
        return answer("翻旧对话 · 没有要找的".into(), "failed", "没找：query 不能为空。".into());
    }
    let (since, until) = (day_arg(&args["since"]), day_arg(&args["until"]));
    let req = query::Request { text: q.clone(), way: Way::Both, modules: vec!["youzi".into()], kinds: vec!["message".into()], for_cloud: access.cloud, limit: Some(RESULTS * 3) };
    let private = app.state::<AppState>().youzi.with_db(|c| super::library::private_ids(c)).unwrap_or_default();
    match query::search(app, &req).await {
        Ok(mut found) => {
            cite::leave_private(&mut found.found, &private);
            found.found.retain(|f| f.day.as_deref().is_none_or(|d| since.as_deref().is_none_or(|s| d >= s) && until.as_deref().is_none_or(|u| d <= u)));
            found.found.truncate(RESULTS);
            let mut a = cite::results(&q, &found, sources, budget);
            a.label = a.label.replacen("搜索", "翻旧对话", 1);
            a
        }
        Err(e) => answer(format!("翻旧对话「{}」· 没找成", q.chars().take(20).collect::<String>()), "failed", format!("没找成：{e}")),
    }
}

// ---------- days ----------

/// The main conversation's days with messages in `month` (YYYY-MM), local.
pub fn days(conn: &Connection, month: &str) -> Result<Vec<String>, String> {
    let main = super::talk::main_id(conn)?;
    // the month's local start and end as UTC times, so `messages_by_day` finds its messages (not the whole conversation
    // turned into local days)
    let mut st = conn
        .prepare(
            "SELECT DISTINCT date(created_at, 'localtime') AS d FROM messages WHERE session_id = ?1 AND state <> 'streaming'
             AND created_at >= strftime('%Y-%m-%dT%H:%M:%fZ', ?2, 'utc') AND created_at < strftime('%Y-%m-%dT%H:%M:%fZ', ?2, '+1 month', 'utc') ORDER BY d",
        )
        .map_err(err)?;
    let rows = st.query_map(params![main, format!("{month}-01")], |r| r.get(0)).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

/// The first message of `day` (or the first after it) in the main conversation.
pub fn first_of(conn: &Connection, day: &str) -> Result<Option<i64>, String> {
    let main = super::talk::main_id(conn)?;
    conn.query_row("SELECT min(id) FROM messages WHERE session_id = ?1 AND date(created_at, 'localtime') >= ?2", params![main, day], |r| r.get(0)).map_err(err)
}

#[tauri::command]
pub fn youzi_main_days(state: State<AppState>, month: String) -> Result<Vec<String>, String> {
    state.youzi.with_db(|c| days(c, &month))
}

#[tauri::command]
pub fn youzi_main_day(state: State<AppState>, day: String) -> Result<Option<i64>, String> {
    state.youzi.with_db(|c| first_of(c, &day))
}
