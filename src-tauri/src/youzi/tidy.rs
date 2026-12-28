//! 整理: the main conversation in segments, their summaries, and those folded by week and month (requirements
//! 「柚子（AI）· 主对话」). Every 子对话 the same way (its own segments, digests and recent text; no chunks, so
//! nothing is recalled from it: the main conversation finds it with pomelo_recall).
//! - Segments (`talk_segments`) cover message ids first_id..=last_id (ids run in order along a path; a 子对话 with versions
//!   counts only the messages on its shown path, `lines`; segments made before a version switch stay as they were). `sync` keeps them in step: a gap of GAP_MIN minutes starts a new one; one whose text passes
//!   SEGMENT_TOKENS closes at its next reply; the open one closes once GAP_MIN minutes pass with nothing said.
//! - A closed segment gets a topic (≤ 8 字) and a summary (≤ 300 字) from the 整理 preset (preference `tidy.model`, default
//!   Flash 快答) in the background (`run`: every minute from youzi/mod.rs, one at a time); after 3 failures it counts as
//!   done with no summary; its original text goes into earlier context and is never folded. Calls are billed like any other (provider.rs).
//! - Folding: done segments more than 14 days old and before the recent text merge into their week (`talk_digests`
//!   week, by the local Monday); weeks more than 12 weeks old into their month (the month of their Thursday). A digest
//!   that exists merges with what is new. The segments and weeks keep pointing at what they went into.
//! - Chunks: closed segments are cut into pieces (`pieces`: a message's sentences up to PIECE chars, with who said it)
//!   and embedded into search.db (`talk_chunks`) for recall.rs. Derived: a rebuilt search.db is refilled by `run`.
//! - The recent text (`raw_from`, preference `talk.raw_from` / `talk.raw_from.<session>` for a 子对话, a message id): about RAW tokens; it moves forward only
//!   once the text from it passes 1.25× that, to the start of a done segment (earlier ones all done), so the cached
//!   prefix holds between messages. A window too small for RAW beside the rest gets a smaller budget (context.rs
//!   `raw_budget`), so what doesn't fit is summarised and recalled rather than dropped by `fit`.
//! - What a request gets before the recent text (`earlier`): months, unfolded weeks, unfolded summaries of segments
//!   before it, oldest dropped past EARLIER_TOKENS.
//! - Times are compared in SQL (UTC ISO strings, days in local time); `now` is a parameter so tests can move the clock.
//! - Not undoable, not exported (conversation, like sending).
//! - What a segment, week and month are told is mine to change (prompts.rs `SEGMENT_KEY`…; the 话题 line stays the program's).

use super::context::estimate;
use super::embed::Space;
use super::provider::{self, Event, Msg, Options, Target};
use super::store::{pref_get, pref_set};
use crate::modules::common::{err, Tx};
use crate::AppState;
use rusqlite::{params, Connection, OptionalExtension};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter, Manager};

pub const GAP_MIN: f64 = 30.0;
pub const SEGMENT_TOKENS: i64 = 8000;
pub const WEEK_AFTER_DAYS: f64 = 14.0;
pub const MONTH_AFTER_DAYS: f64 = 12.0 * 7.0;
pub const EARLIER_TOKENS: i64 = 10_000;
/// The recent text sent as is (context::estimate tokens).
pub const RAW: i64 = 40_000;
/// The 整理 preset (a profile code); none = DEFAULT_PROFILE.
pub const PREF: &str = "tidy.model";
pub const DEFAULT_PROFILE: &str = "profile:flash-quick";
const RAW_FROM: &str = "talk.raw_from";
const TRIES: i64 = 3;
/// A chunk's longest text (chars).
pub const PIECE: usize = 240;
/// Version of how a segment is cut into pieces for its vectors (`pieces`): search.db `talk_chunks.chunk_version`.
pub const CHUNKS: i64 = 1;

pub const MARK: &str = "【整理】";
/// Their keys in the prompts' list (prompts.rs) and the parts I may change; the program adds `MARK` and the 话题 line.
pub const SEGMENT_KEY: &str = "tidy.segment";
pub const WEEK_KEY: &str = "tidy.week";
pub const MONTH_KEY: &str = "tidy.month";
pub const SEGMENT_PART: &str = "下面是 Elen 和柚子（你）的一段对话，写一份摘要，留给你以后自己看
- 写聊了什么、结论、定下的事、没做完的、提到的记录
- 书名、人名、地名、日期、数字照原样写
- 说法前后变了的，以后来的为准
- 只写对话里有的，不写客套
- 300 字以内，正常使用标点";
/// What `save_summary` reads.
const SEGMENT_FORMAT: &str = "第一行写「话题：」加 8 个字以内的话题名，第二行起写摘要";
pub const WEEK_PART: &str = "下面是同一周里几段对话的摘要，可能还有这一周已经合好的摘要，把它们合成这一周的摘要
- 同一件事归在一起
- 留下结论、定下的事、没做完的、具体的名字、日期和数字
- 说法前后变了的，以后来的为准，并写明改过
- 只写摘要里有的，不编
- 500 字以内，正常使用标点，只输出摘要正文";
pub const MONTH_PART: &str = "下面是同一个月里几周的摘要，可能还有这个月已经合好的摘要，把它们合成这个月的摘要
- 同一件事归在一起
- 留下结论、定下的事、还没做完的、具体的名字、日期和数字
- 说法前后变了的，以后来的为准
- 只写摘要里有的，不编
- 600 字以内，正常使用标点，只输出摘要正文";

#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    pub id: i64,
    pub first_id: i64,
    pub last_id: i64,
    pub started_at: String,
    pub ended_at: String,
    pub state: String,
    pub topic: String,
    pub summary: String,
}

const SEG_COLS: &str = "id, first_id, last_id, started_at, ended_at, state, topic, summary";

fn seg_row(r: &rusqlite::Row) -> rusqlite::Result<Segment> {
    Ok(Segment { id: r.get(0)?, first_id: r.get(1)?, last_id: r.get(2)?, started_at: r.get(3)?, ended_at: r.get(4)?, state: r.get(5)?, topic: r.get(6)?, summary: r.get(7)? })
}

pub fn segments(conn: &Connection, session: i64) -> Result<Vec<Segment>, String> {
    let mut st = conn.prepare(&format!("SELECT {SEG_COLS} FROM talk_segments WHERE session_id = ?1 ORDER BY first_id")).map_err(err)?;
    let rows = st.query_map([session], seg_row).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

pub fn segment(conn: &Connection, id: i64) -> Result<Option<Segment>, String> {
    conn.query_row(&format!("SELECT {SEG_COLS} FROM talk_segments WHERE id = ?1"), [id], seg_row).optional().map_err(err)
}

fn minutes(conn: &Connection, from: &str, to: &str) -> Result<f64, String> {
    conn.query_row("SELECT (julianday(?2) - julianday(?1)) * 1440.0", [from, to], |r| r.get::<_, Option<f64>>(0)).map(|m| m.unwrap_or(0.0)).map_err(err)
}

/// Now as messages write it.
pub fn now(conn: &Connection) -> Result<String, String> {
    conn.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now')", [], |r| r.get(0)).map_err(err)
}

/// A finished message of the session: id, role, text as the model got it (a joined one says where from), time.
#[derive(Debug, Clone)]
pub struct Line {
    pub id: i64,
    pub role: String,
    pub text: String,
    pub at: String,
}

/// Messages with text after `after` up to `upto`, in order, stopping before one still being written (a 子对话: on its
/// shown path only).
pub fn lines(conn: &Connection, session: i64, after: i64, upto: i64) -> Result<Vec<Line>, String> {
    let on_path: Option<std::collections::HashSet<i64>> = if super::talk::kind(conn, session)? == super::talk::SIDE { Some(super::chat::bare_path(conn, session)?.into_iter().map(|m| m.id).collect()) } else { None };
    let mut st = conn.prepare("SELECT id, role, content, state, created_at, tag FROM messages WHERE session_id = ?1 AND id > ?2 AND id <= ?3 ORDER BY id").map_err(err)?;
    let rows = st
        .query_map(params![session, after, upto], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, Option<String>>(5)?)))
        .map_err(err)?;
    let mut out = vec![];
    for row in rows {
        let (id, role, content, state, at, tag) = row.map_err(err)?;
        if state == "streaming" {
            break;
        }
        if content.trim().is_empty() || (role != "user" && role != "assistant") || on_path.as_ref().is_some_and(|p| !p.contains(&id)) {
            continue;
        }
        let text = match tag {
            Some(t) => format!("【{t}】{content}"),
            None => content,
        };
        out.push(Line { id, role, text, at });
    }
    Ok(out)
}

fn close(conn: &Connection, id: i64) -> Result<(), String> {
    conn.execute("UPDATE talk_segments SET state = 'closed' WHERE id = ?1 AND state = 'open'", [id]).map(|_| ()).map_err(err)
}

/// Brings the session's segments up to date with its messages (see the head).
pub fn sync(conn: &Connection, session: i64, now: &str) -> Result<(), String> {
    let tx = Tx::begin(conn)?;
    let all = segments(&tx, session)?;
    let after = all.iter().map(|s| s.last_id).max().unwrap_or(0);
    let mut open: Option<(Segment, i64)> = match all.last().filter(|s| s.state == "open") {
        Some(s) => {
            let size = lines(&tx, session, s.first_id - 1, s.last_id)?.iter().map(|l| estimate(&l.text)).sum();
            Some((s.clone(), size))
        }
        None => None,
    };
    for l in lines(&tx, session, after, i64::MAX)? {
        if let Some((s, _)) = &open {
            if minutes(&tx, &s.ended_at, &l.at)? > GAP_MIN {
                close(&tx, s.id)?;
                open = None;
            }
        }
        match &mut open {
            Some((s, size)) => {
                tx.execute("UPDATE talk_segments SET last_id = ?1, ended_at = ?2 WHERE id = ?3", params![l.id, l.at, s.id]).map_err(err)?;
                s.last_id = l.id;
                s.ended_at = l.at.clone();
                *size += estimate(&l.text);
            }
            None => {
                tx.execute("INSERT INTO talk_segments (session_id, first_id, last_id, started_at, ended_at) VALUES (?1, ?2, ?2, ?3, ?3)", params![session, l.id, l.at]).map_err(err)?;
                let id = tx.last_insert_rowid();
                open = Some((Segment { id, first_id: l.id, last_id: l.id, started_at: l.at.clone(), ended_at: l.at.clone(), state: "open".into(), topic: String::new(), summary: String::new() }, estimate(&l.text)));
            }
        }
        if let Some((s, size)) = &open {
            if l.role == "assistant" && *size > SEGMENT_TOKENS {
                close(&tx, s.id)?;
                open = None;
            }
        }
    }
    if let Some((s, _)) = &open {
        if minutes(&tx, &s.ended_at, now)? > GAP_MIN {
            close(&tx, s.id)?;
        }
    }
    tx.commit()
}

// ---------- the recent text ----------

/// Where the recent text starts for a budget of `budget` tokens (moves the stored start forward when it has to).
pub fn raw_from(conn: &Connection, session: i64, budget: i64) -> Result<i64, String> {
    let key = raw_key(conn, session)?;
    let from: i64 = pref_get(conn, &key)?.unwrap_or(0);
    let sizes: Vec<(i64, i64)> = lines(conn, session, from - 1, i64::MAX)?.iter().map(|l| (l.id, estimate(&l.text))).collect();
    let total: i64 = sizes.iter().map(|s| s.1).sum();
    if total <= budget * 5 / 4 {
        return Ok(from);
    }
    // the starts it may move to: done segments' firsts, while every segment before is done
    let mut starts = vec![];
    for s in segments(conn, session)?.iter().filter(|s| s.last_id >= from) {
        if s.state != "done" {
            break;
        }
        if s.last_id < i64::MAX {
            starts.push(s.last_id + 1);
        }
    }
    let after = |start: i64| sizes.iter().filter(|(id, _)| *id >= start).map(|s| s.1).sum::<i64>();
    let Some(&best) = starts.iter().find(|s| after(**s) <= budget).or(starts.last()) else { return Ok(from) };
    if best <= from {
        return Ok(from);
    }
    pref_set(conn, &key, &best)?;
    Ok(best)
}

/// Where a session keeps its recent text's start.
fn raw_key(conn: &Connection, session: i64) -> Result<String, String> {
    Ok(if super::talk::kind(conn, session)? == super::talk::MAIN { RAW_FROM.to_string() } else { format!("{RAW_FROM}.{session}") })
}

/// The stored start, as it is.
pub fn raw_start(conn: &Connection, session: i64) -> Result<i64, String> {
    Ok(pref_get(conn, &raw_key(conn, session)?)?.unwrap_or(0))
}

/// The sessions kept in segments: the main conversation and every 子对话.
pub fn tidied(kind: &str) -> bool {
    kind == super::talk::MAIN || kind == super::talk::SIDE
}

// ---------- what goes before it ----------

#[derive(Debug, Clone, PartialEq)]
pub struct Earlier {
    /// A heading (when and what) and the text, oldest first.
    pub items: Vec<(String, String)>,
    /// Left out (the oldest) to stay within EARLIER_TOKENS.
    pub dropped: usize,
}

pub const EARLIER_HEAD: &str = "【更早聊过的】整理成了摘要，原文还在，要细节用 pomelo_recall 找";
/// A 子对话's (it may have no pomelo_recall).
pub const EARLIER_SIDE_HEAD: &str = "【这个对话更早聊过的】整理成了摘要";

impl Earlier {
    pub fn text(&self) -> Option<String> {
        self.text_under(EARLIER_HEAD)
    }

    pub fn text_under(&self, head: &str) -> Option<String> {
        if self.items.is_empty() {
            return None;
        }
        let body: Vec<String> = self.items.iter().map(|(h, t)| format!("### {h}\n{t}")).collect();
        Some(format!("{head}\n\n{}", body.join("\n\n")))
    }
}

const WEEK: [&str; 7] = ["日", "一", "二", "三", "四", "五", "六"];

/// The summaries before the recent text (from `from`), oldest first, within EARLIER_TOKENS.
pub fn earlier(conn: &Connection, session: i64, from: i64) -> Result<Earlier, String> {
    let mut items: Vec<(String, String)> = vec![];
    let mut st = conn.prepare("SELECT period, content FROM talk_digests WHERE session_id = ?1 AND level = 'month' ORDER BY period").map_err(err)?;
    for r in st.query_map([session], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).map_err(err)? {
        let (p, c) = r.map_err(err)?;
        items.push((format!("{} 年 {} 月", &p[..4], p[5..7].trim_start_matches('0')), c));
    }
    let mut st = conn.prepare("SELECT period, content FROM talk_digests WHERE session_id = ?1 AND level = 'week' AND month_id IS NULL ORDER BY period").map_err(err)?;
    for r in st.query_map([session], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).map_err(err)? {
        let (p, c) = r.map_err(err)?;
        items.push((format!("{} 那一周", md(&p)), c));
    }
    let mut st = conn
        .prepare("SELECT date(started_at, 'localtime'), strftime('%w', started_at, 'localtime'), strftime('%H:%M', started_at, 'localtime'), topic, summary, first_id, last_id FROM talk_segments WHERE session_id = ?1 AND state = 'done' AND (digest_id IS NULL OR summary = '') AND last_id < ?2 ORDER BY first_id")
        .map_err(err)?;
    for r in st.query_map(params![session, from], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, i64>(5)?, r.get::<_, i64>(6)?))).map_err(err)? {
        let (day, w, hm, topic, summary, first, last) = r.map_err(err)?;
        let w = WEEK[w.parse::<usize>().unwrap_or(0) % 7];
        let (topic, text) = if summary.is_empty() {
            let raw = lines(conn, session, first - 1, last)?.iter().map(|l| format!("{}：{}", who(&l.role), l.text)).collect::<Vec<_>>().join("\n\n");
            // its end only: one long segment mustn't push the other summaries out
            let raw = if estimate(&raw) > EARLIER_TOKENS / 4 {
                let tail: String = raw.chars().rev().take((EARLIER_TOKENS / 4) as usize).collect::<Vec<_>>().into_iter().rev().collect();
                format!("……{tail}")
            } else { raw };
            (" · 原文".into(), raw)
        } else {
            (if topic.is_empty() { String::new() } else { format!(" · {topic}") }, summary)
        };
        items.push((format!("{} 周{w} {hm}{topic}", md(&day)), text));
    }
    let mut dropped = 0;
    while items.iter().map(|(h, t)| estimate(h) + estimate(t)).sum::<i64>() > EARLIER_TOKENS && !items.is_empty() {
        items.remove(0);
        dropped += 1;
    }
    Ok(Earlier { items, dropped })
}

/// 「2026-10-03」 → 「10 月 3 日」 (with the year when it isn't this one).
pub fn md(day: &str) -> String {
    let (y, m, d) = (&day[..4], day[5..7].trim_start_matches('0'), day[8..10].trim_start_matches('0'));
    if y != this_year() {
        format!("{y} 年 {m} 月 {d} 日")
    } else {
        format!("{m} 月 {d} 日")
    }
}

/// This year (UTC; a day off at New Year doesn't matter here).
fn this_year() -> String {
    let days = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86_400) as i64;
    // civil from days (Howard Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2)).to_string()
}

// ---------- jobs ----------

#[derive(Debug, Clone, PartialEq)]
pub enum Job {
    /// A closed segment to summarise: it, and its text (who said what) as sent.
    Summary(Segment, String),
    /// A week (its Monday) to (re)write: what it had, the segments' summaries to add (ids, text).
    Week { period: String, had: Option<String>, ids: Vec<i64>, text: String },
    /// A month (YYYY-MM): what it had, the weeks to add.
    Month { period: String, had: Option<String>, ids: Vec<i64>, text: String },
}

/// A segment's text for its summary: its day, then who said what.
pub fn segment_text(conn: &Connection, session: i64, s: &Segment) -> Result<String, String> {
    let (day, w, from, to): (String, String, String, String) = conn
        .query_row("SELECT date(?1, 'localtime'), strftime('%w', ?1, 'localtime'), strftime('%H:%M', ?1, 'localtime'), strftime('%H:%M', ?2, 'localtime')", [&s.started_at, &s.ended_at], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .map_err(err)?;
    let lines = lines(conn, session, s.first_id - 1, s.last_id)?;
    let body: Vec<String> = lines.iter().map(|l| format!("{}：{}", who(&l.role), l.text)).collect();
    Ok(format!("（{day} 周{} {from}–{to}）\n\n{}", WEEK[w.parse::<usize>().unwrap_or(0) % 7], body.join("\n\n")))
}

pub fn who(role: &str) -> &'static str {
    if role == "user" {
        "Elen"
    } else {
        "柚子"
    }
}

/// What needs doing now (summaries first, oldest first; at most one of each fold).
pub fn jobs(conn: &Connection, session: i64, now: &str) -> Result<Vec<Job>, String> {
    let mut out = vec![];
    for s in segments(conn, session)?.into_iter().filter(|s| s.state == "closed") {
        let text = segment_text(conn, session, &s)?;
        out.push(Job::Summary(s, text));
    }
    let from = raw_start(conn, session)?;
    // weeks: done segments more than 14 days old, before the recent text, not folded yet
    let mut st = conn
        .prepare(
            "SELECT id, date(ended_at, 'localtime', '-6 days', 'weekday 1'), date(started_at, 'localtime'), topic, summary FROM talk_segments
             WHERE session_id = ?1 AND state = 'done' AND summary <> '' AND digest_id IS NULL AND last_id < ?2 AND julianday(?3) - julianday(ended_at) > ?4 ORDER BY first_id",
        )
        .map_err(err)?;
    let rows: Vec<(i64, String, String, String, String)> = st.query_map(params![session, from, now, WEEK_AFTER_DAYS], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
    if let Some(period) = rows.first().map(|r| r.1.clone()) {
        let mine: Vec<&(i64, String, String, String, String)> = rows.iter().filter(|r| r.1 == period).collect();
        let had = digest(conn, session, "week", &period)?.map(|d| d.1);
        let text = mine.iter().filter(|r| !r.4.is_empty()).map(|r| format!("### {} · {}\n{}", md(&r.2), r.3, r.4)).collect::<Vec<_>>().join("\n\n");
        out.push(Job::Week { period, had, ids: mine.iter().map(|r| r.0).collect(), text });
    }
    // months: weeks more than 12 weeks old, not folded yet; a week is its Thursday's month (most of its days)
    let mut st = conn
        .prepare("SELECT id, period, content, strftime('%Y-%m', period, '+3 days') FROM talk_digests WHERE session_id = ?1 AND level = 'week' AND month_id IS NULL AND julianday(?2) - julianday(period) > ?3 ORDER BY period")
        .map_err(err)?;
    let rows: Vec<(i64, String, String, String)> = st.query_map(params![session, now, MONTH_AFTER_DAYS + 7.0], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
    if let Some(month) = rows.first().map(|r| r.3.clone()) {
        let mine: Vec<&(i64, String, String, String)> = rows.iter().filter(|r| r.3 == month).collect();
        let had = digest(conn, session, "month", &month)?.map(|d| d.1);
        let text = mine.iter().map(|r| format!("### {} 那一周\n{}", md(&r.1), r.2)).collect::<Vec<_>>().join("\n\n");
        out.push(Job::Month { period: month, had, ids: mine.iter().map(|r| r.0).collect(), text });
    }
    Ok(out)
}

fn digest(conn: &Connection, session: i64, level: &str, period: &str) -> Result<Option<(i64, String)>, String> {
    conn.query_row("SELECT id, content FROM talk_digests WHERE session_id = ?1 AND level = ?2 AND period = ?3", params![session, level, period], |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(err)
}

/// The model's reply to a segment: its topic (first line 「话题：…」, ≤ 8 chars) and the summary (≤ 400 chars).
pub fn parse_summary(reply: &str) -> (String, String) {
    let reply = reply.trim();
    let (first, rest) = reply.split_once('\n').unwrap_or((reply, ""));
    let head = first.trim().trim_matches(|c| c == '*' || c == '#' || c == ' ');
    match head.strip_prefix("话题").map(|t| t.trim_start_matches(['：', ':', ' ']).trim()) {
        Some(t) => (clip(t.trim_matches(['「', '」', '《', '》']), 8), clip(rest.trim(), 400)),
        None => (String::new(), clip(reply, 400)),
    }
}

fn clip(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

pub fn save_summary(conn: &Connection, id: i64, reply: &str) -> Result<(), String> {
    let (topic, summary) = parse_summary(reply);
    if summary.is_empty() {
        failed(conn, id)?;
        return Err("模型没有写出摘要".into());
    }
    conn.execute("UPDATE talk_segments SET state = 'done', topic = ?1, summary = ?2 WHERE id = ?3 AND state = 'closed'", params![topic, summary, id]).map(|_| ()).map_err(err)
}

/// A summary that didn't come: tried again later, given up after TRIES.
pub fn failed(conn: &Connection, id: i64) -> Result<(), String> {
    conn.execute("UPDATE talk_segments SET tries = tries + 1, state = CASE WHEN tries + 1 >= ?1 THEN 'done' ELSE state END WHERE id = ?2 AND state = 'closed'", params![TRIES, id]).map(|_| ()).map_err(err)
}

pub fn save_fold(conn: &Connection, session: i64, job: &Job, content: &str) -> Result<(), String> {
    let content = content.trim();
    if content.is_empty() {
        return Err("模型没有写出摘要".into());
    }
    let (level, period, ids) = match job {
        Job::Week { period, ids, .. } => ("week", period, ids),
        Job::Month { period, ids, .. } => ("month", period, ids),
        Job::Summary(..) => return Err("不是合并".into()),
    };
    let tx = Tx::begin(conn)?;
    tx.execute(
        "INSERT INTO talk_digests (session_id, level, period, content) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (session_id, level, period) DO UPDATE SET content = excluded.content, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')",
        params![session, level, period, content],
    )
    .map_err(err)?;
    let id = digest(&tx, session, level, period)?.ok_or("合并没存上")?.0;
    for x in ids {
        if level == "week" {
            tx.execute("UPDATE talk_segments SET digest_id = ?1 WHERE id = ?2", [id, *x]).map_err(err)?;
        } else {
            tx.execute("UPDATE talk_digests SET month_id = ?1 WHERE id = ?2", [id, *x]).map_err(err)?;
        }
    }
    tx.commit()
}

/// A segment's instructions: `part` (mine or `SEGMENT_PART`) and the 话题 line.
pub fn segment_prompt(part: &str) -> String {
    format!("{MARK}{part}\n{SEGMENT_FORMAT}")
}

/// The parts in use (mine or the built-in ones), read once a pass.
#[derive(Debug, Clone)]
pub struct Parts {
    pub segment: String,
    pub week: String,
    pub month: String,
}

impl Default for Parts {
    fn default() -> Self {
        Parts { segment: SEGMENT_PART.into(), week: WEEK_PART.into(), month: MONTH_PART.into() }
    }
}

impl Parts {
    pub fn read(conn: &Connection) -> Self {
        let p = |k| super::prompts::part(conn, k);
        Parts { segment: p(SEGMENT_KEY), week: p(WEEK_KEY), month: p(MONTH_KEY) }
    }
}

/// What a job sends: the instructions and the material.
pub fn request(job: &Job, parts: &Parts) -> (String, String) {
    match job {
        Job::Summary(_, text) => (segment_prompt(&parts.segment), text.clone()),
        Job::Week { had, text, .. } | Job::Month { had, text, .. } => {
            let part = if matches!(job, Job::Week { .. }) { &parts.week } else { &parts.month };
            (format!("{MARK}{part}"), match had {
                Some(h) => format!("【已经合好的】\n{h}\n\n【新加的】\n{text}"),
                None => text.clone(),
            })
        }
    }
}

/// One model call for a job: its text.
pub async fn write(target: &Target, opts: Options, job: &Job, parts: &Parts) -> Result<String, String> {
    let (system, user) = request(job, parts);
    let (mut out, mut finish) = (String::new(), String::new());
    provider::stream(target.clone(), vec![Msg::new("system", &system), Msg::new("user", &user)], opts, |e| {
        match e {
            Event::Content(t) => out.push_str(&t),
            Event::Finished(r) => finish = r,
            _ => {}
        }
    })
    .await?;
    provider::check_finish(&finish)?;
    Ok(out)
}

/// Saves a job's outcome.
pub fn save(conn: &Connection, session: i64, job: &Job, r: Result<String, String>) -> Result<(), String> {
    match (job, r) {
        (Job::Summary(s, _), Ok(text)) => save_summary(conn, s.id, &text),
        (Job::Summary(s, _), Err(e)) => {
            failed(conn, s.id)?;
            Err(e)
        }
        (_, Ok(text)) => save_fold(conn, session, job, &text),
        (_, Err(e)) => Err(e),
    }
}

/// The mock model's replies (provider.rs).
pub fn mock_reply(system: &str, user: &str) -> String {
    let says = |l: &str| l.strip_prefix("Elen：").map(|t| t.split(['。', '！', '？', '\n']).next().unwrap_or("").to_string());
    if system.ends_with(SEGMENT_FORMAT) {
        let asked: Vec<String> = user.lines().filter_map(says).filter(|s| !s.is_empty()).collect();
        let topic: String = asked.first().map(|s| s.chars().take(6).collect()).unwrap_or_else(|| "闲聊".into());
        format!("话题：{topic}\n模拟摘要：{}。", asked.join("；"))
    } else {
        // what was merged and what is new, kept
        let said: Vec<&str> = user.split("摘要：").skip(1).map(|p| p.split('。').next().unwrap_or("")).filter(|p| !p.is_empty()).collect();
        format!("模拟{}摘要：{}。", if system.contains("同一个月") { "月" } else { "周" }, said.join("；"))
    }
}

// ---------- chunks ----------

/// A segment's pieces for recall: (message, text with who said it), in order.
pub fn pieces(lines: &[Line]) -> Vec<(i64, String)> {
    let mut out = vec![];
    for l in lines {
        let mut cur = String::new();
        let flush = |cur: &mut String, out: &mut Vec<(i64, String)>| {
            let t = cur.trim();
            if !t.is_empty() {
                out.push((l.id, format!("{}：{t}", who(&l.role))));
            }
            cur.clear();
        };
        for c in l.text.chars() {
            cur.push(c);
            let end = matches!(c, '。' | '！' | '？' | '\n' | '!' | '?');
            if (end && cur.chars().count() >= PIECE / 3) || cur.chars().count() >= PIECE {
                flush(&mut cur, &mut out);
            }
        }
        flush(&mut cur, &mut out);
    }
    out
}

/// Closed or done segments with no chunks in `space` in search.db.
pub fn unchunked(conn: &Connection, search: &Connection, session: i64, space: &Space) -> Result<Vec<Segment>, String> {
    let mut st = search.prepare("SELECT DISTINCT segment_id FROM talk_chunks WHERE model = ?1 AND dimension = ?2 AND chunk_version = ?3").map_err(err)?;
    let have: std::collections::HashSet<i64> = st.query_map(params![space.model, space.dimension, space.chunks], |r| r.get(0)).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
    Ok(segments(conn, session)?.into_iter().filter(|s| s.state != "open" && !have.contains(&s.id)).collect())
}

pub fn save_chunks(search: &Connection, segment: i64, space: &Space, pieces: &[(i64, String)], vectors: &[Vec<f32>]) -> Result<(), String> {
    let tx = Tx::begin(search)?;
    tx.execute("DELETE FROM talk_chunks WHERE segment_id = ?1", [segment]).map_err(err)?;
    for (i, ((msg, text), v)) in pieces.iter().zip(vectors).enumerate() {
        let bytes: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
        tx.execute(
            "INSERT INTO talk_chunks (segment_id, ordinal, message_id, model, dimension, chunk_version, text, vector) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![segment, i as i64, msg, space.model, space.dimension, space.chunks, text, bytes],
        )
        .map_err(err)?;
    }
    // a segment with nothing to embed still counts as done
    if pieces.is_empty() {
        tx.execute(
            "INSERT INTO talk_chunks (segment_id, ordinal, message_id, model, dimension, chunk_version, text, vector) VALUES (?1, 0, 0, ?2, ?3, ?4, '', x'')",
            params![segment, space.model, space.dimension, space.chunks],
        )
        .map_err(err)?;
    }
    tx.commit()
}

// ---------- in the background ----------

static RUNNING: AtomicBool = AtomicBool::new(false);

/// The 整理 preset's code.
pub fn profile(conn: &Connection) -> Result<String, String> {
    Ok(pref_get::<String>(conn, PREF)?.filter(|p| !p.is_empty()).unwrap_or_else(|| DEFAULT_PROFILE.into()))
}

/// What a thinking summary gets for its reasoning on top of the text: a strong level (Haiku 5.5 at max) thinks 9K+
/// tokens over one segment and the usual 8K room (context::think_room) leaves it no text; local windows stay small.
pub fn room(window: i64) -> i64 {
    (window / 4).clamp(1024, 32_000)
}

/// One pass: segments in step, then the jobs, then the chunks (each step skipped when it can't be done now).
pub async fn run(app: AppHandle) {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = pass(&app).await.map_err(|e| eprintln!("[tidy] {e}"));
    RUNNING.store(false, Ordering::SeqCst);
}

/// The 记忆本 page reads the book again after every try, and says why once it has given up.
fn memo_tried(app: &AppHandle, result: &Result<(), String>) {
    if let Err(e) = result {
        eprintln!("[tidy] 记忆本：{e}");
    }
    let gave_up = app.state::<AppState>().youzi.with_db(|c| super::memory::tidy_tried(c, result)).unwrap_or_else(Some);
    let _ = app.emit("youzi-memo", gave_up);
}

async fn pass(app: &AppHandle) -> Result<(), String> {
    let st = app.state::<AppState>();
    if !st.youzi.is_open() {
        return Ok(());
    }
    // the main conversation, then each 子对话 (not while it writes)
    let (session, sessions) = st.youzi.with_db(|c| {
        let main = super::talk::main_id(c)?;
        let mut all = vec![main];
        let mut q = c.prepare("SELECT id FROM sessions WHERE kind = 'side' AND EXISTS (SELECT 1 FROM messages m WHERE m.session_id = sessions.id) ORDER BY id").map_err(err)?;
        let sides = q.query_map([], |r| r.get::<_, i64>(0)).map_err(err)?.collect::<Result<Vec<_>, _>>().map_err(err)?;
        all.extend(sides);
        Ok((main, all))
    })?;
    let mut todo: Vec<(i64, Job)> = vec![];
    for s in sessions.into_iter().filter(|s| *s == session || !st.youzi.runs.busy_in(*s)) {
        let mine = st.youzi.with_db(|c| {
            sync(c, s, &now(c)?)?;
            jobs(c, s, &now(c)?)
        })?;
        todo.extend(mine.into_iter().map(|j| (s, j)));
    }
    let jobs = todo;
    // the 记忆本 too: when I asked, or 常驻 is over its size
    let memo = st.youzi.with_db(|c| super::memory::tidy_needed(c))?;
    if !jobs.is_empty() || memo.is_some() {
        let (code, parts) = st.youzi.with_db(|c| Ok((profile(c)?, Parts::read(c))))?;
        let route = match super::schedule::route(&st.youzi, Some(&code)) {
            Ok(r) => r,
            Err(e) => {
                if memo.is_some() { memo_tried(app, &Err(e.clone())); }
                return Err(e);
            }
        };
        // thinking and 强度 as the 整理 preset says (each job a call of its own)
        let opts = Options { thinking: Some(route.level.thinking()), effort: route.level.effort(), max_tokens: Some(2000 + if route.level.thinking() { room(route.window) } else { 0 }), ..Default::default() };
        for (s, job) in &jobs {
            let r = write(&route.target, opts.clone(), job, &parts).await;
            if let Err(e) = st.youzi.with_db(|c| save(c, *s, job, r)) {
                eprintln!("[tidy] {e}");
            }
        }
        if memo.is_some() {
            let opts = Options { max_tokens: Some(4000 + if route.level.thinking() { room(route.window) } else { 0 }), ..opts.clone() };
            let result = super::memory::tidy_pass(app, &route.target, opts).await;
            memo_tried(app, &result);
        }
        st.youzi.changed();
    }
    // chunks: the embedding service is started for them when some are missing
    if crate::search::indexer::quiet() {
        return Ok(());
    }
    let space = super::embed::space(&st.youzi, CHUNKS);
    if space.is_empty() || st.youzi.with_db(|c| st.search.with_db(|s| unchunked(c, s, session, &space)))?.is_empty() {
        return Ok(());
    }
    let model = match super::embed::prepare(app).await {
        Ok(m) => m,
        Err(_) => return Ok(()),
    };
    let space = Space::of(&model, CHUNKS);
    let todo = st.youzi.with_db(|c| st.search.with_db(|s| unchunked(c, s, session, &space)))?;
    for seg in todo {
        let ps = st.youzi.with_db(|c| Ok(pieces(&lines(c, session, seg.first_id - 1, seg.last_id)?)))?;
        let texts: Vec<String> = ps.iter().map(|p| p.1.clone()).collect();
        let vectors = if texts.is_empty() { vec![] } else { super::embed::embed(&st.youzi.runtime, &model, &texts, super::embed::Input::Document).await.map_err(String::from)? };
        if vectors.len() != texts.len() {
            return Err("向量服务返回的数量不对。".into());
        }
        st.search.with_db(|s| save_chunks(s, seg.id, &space, &ps, &vectors))?;
    }
    Ok(())
}

// ---------- a month, for 年度总结 and Atlas ----------

/// The main conversation in a month (YYYY-MM), as 年度总结 and Atlas read it.
#[derive(Debug, Clone, PartialEq)]
pub struct Month {
    /// Its first message (Atlas opens there).
    pub first_id: i64,
    /// The segments' topics, most talked about first.
    pub topics: Vec<String>,
    /// Its summary: the month's when folded, else its weeks' (a week is its Thursday's month), else its segments'.
    pub summary: String,
}

pub fn month(conn: &Connection, month: &str) -> Result<Option<Month>, String> {
    let session = super::talk::main_id(conn)?;
    let first: Option<i64> = conn
        .query_row("SELECT min(id) FROM messages WHERE session_id = ?1 AND state = 'complete' AND strftime('%Y-%m', created_at, 'localtime') = ?2", params![session, month], |r| r.get(0))
        .map_err(err)?;
    let Some(first_id) = first else { return Ok(None) };
    let mut st = conn
        .prepare("SELECT topic FROM talk_segments WHERE session_id = ?1 AND topic <> '' AND strftime('%Y-%m', started_at, 'localtime') = ?2 GROUP BY topic ORDER BY count(*) DESC, min(first_id)")
        .map_err(err)?;
    let topics: Vec<String> = st.query_map(params![session, month], |r| r.get(0)).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
    let summary = match digest(conn, session, "month", month)? {
        Some((_, text)) => text,
        None => {
            let mut st = conn.prepare("SELECT content FROM talk_digests WHERE session_id = ?1 AND level = 'week' AND strftime('%Y-%m', period, '+3 days') = ?2 ORDER BY period").map_err(err)?;
            let weeks: Vec<String> = st.query_map(params![session, month], |r| r.get(0)).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
            let mut st = conn
                .prepare("SELECT topic, summary FROM talk_segments WHERE session_id = ?1 AND summary <> '' AND digest_id IS NULL AND strftime('%Y-%m', started_at, 'localtime') = ?2 ORDER BY first_id")
                .map_err(err)?;
            let segs: Vec<String> = st
                .query_map(params![session, month], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
                .map_err(err)?
                .map(|x| x.map(|(t, s)| if t.is_empty() { s } else { format!("{t}：{s}") }))
                .collect::<Result<_, _>>()
                .map_err(err)?;
            weeks.into_iter().chain(segs).collect::<Vec<_>>().join("\n")
        }
    };
    Ok(Some(Month { first_id, topics, summary }))
}

// ---------- commands ----------

/// 手册 → 预设: the 整理 preset.
#[tauri::command]
pub fn youzi_tidy_profile(state: tauri::State<AppState>) -> Result<String, String> {
    state.youzi.with_db(|c| profile(c))
}

#[tauri::command]
pub fn youzi_tidy_profile_set(state: tauri::State<AppState>, model: String) -> Result<String, String> {
    super::schedule::check_model(&state.youzi, &Some(model.clone()))?;
    state.youzi.with_db(|c| {
        pref_set(c, PREF, &model)?;
        profile(c)
    })
}

/// One block of what the next message sends (手册 → 看全文).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Block {
    /// system | earlier | raw | recalled; a 子代理's: prompt (with its name in `label`).
    pub key: &'static str,
    pub label: Option<String>,
    pub tokens: i64,
    /// How many (messages, summaries, snippets); 0 for one text.
    pub count: usize,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Whole {
    pub blocks: Vec<Block>,
    /// Summaries left out (the oldest), and the day the recent text starts.
    pub dropped: usize,
    pub raw_day: Option<String>,
}

/// The main conversation (None) or a 子对话.
fn session_of(conn: &Connection, side: Option<i64>) -> Result<i64, String> {
    match side {
        Some(id) if super::talk::kind(conn, id)? == super::talk::SIDE => Ok(id),
        Some(_) => Err("找不到这个对话，可能已经被删除了".into()),
        None => super::talk::main_id(conn),
    }
}

/// The 记忆本 block's label, and the rules-and-tools block's (both `prompt` blocks: 看全文 shows their label).
pub const MEMORY_LABEL: &str = "记忆本";
pub const RULES_LABEL: &str = "规矩和工具";

/// What the next message of the main conversation (None) or a 子对话 sends before its own text, as `context::request`
/// puts it together for sending: its system message, the 记忆本 (when it goes), the earlier summaries, the recent text;
/// and what the last reply recalled. The lookup / writing / skill parts and the tools' definitions need the databases'
/// other lock and a model's access: `youzi_whole` adds them (`RULES_LABEL`).
#[cfg(test)]
pub fn whole(conn: &Connection, side: Option<i64>) -> Result<Whole, String> {
    whole_in(conn, side, None)
}

/// `whole` for the window the next reply would work in (its recent text fits it: context.rs `recent_from`); only that
/// recent text is read.
pub fn whole_in(conn: &Connection, side: Option<i64>, window: Option<i64>) -> Result<Whole, String> {
    let session = session_of(conn, side)?;
    let from = super::context::recent_from(conn, session, "", window)?;
    let (_, turns) = super::context::turns_from(conn, session, from)?;
    let req = super::context::request_at(conn, session, &turns, "", Some(from))?;
    let from = req.main_from.or(req.side_from).map_or_else(|| raw_from(conn, session, RAW), Ok)?;
    let earlier = earlier(conn, session, from)?;
    let raw_text: Vec<String> = req.history.iter().map(|m| format!("{}：{}", who(&m.role), m.content)).collect();
    let raw_text = raw_text.join("\n\n");
    let raw_day: Option<String> = conn.query_row("SELECT date(min(created_at), 'localtime') FROM messages WHERE session_id = ?1 AND id >= ?2", params![session, from], |r| r.get(0)).optional().map_err(err)?.flatten();
    let last: Option<i64> = conn.query_row("SELECT max(run_id) FROM messages WHERE session_id = ?1 AND role = 'assistant'", [session], |r| r.get(0)).map_err(err)?;
    let recalled = match last {
        Some(run) => super::recall::of_run(conn, run)?.0,
        None => vec![],
    };
    let earlier_text = req.summary.clone().unwrap_or_default();
    let earlier_count = if earlier_text.is_empty() { 0 } else { earlier.items.len().max(1) };
    let recall_text = super::recall::block(&recalled);
    Ok(Whole {
        blocks: vec![
            Block { key: "system", label: None, tokens: estimate(&req.system), count: 0, text: req.system.clone() },
            Block { key: "prompt", label: Some(MEMORY_LABEL.into()), tokens: estimate(&req.memory), count: 0, text: req.memory.clone() },
            Block { key: "earlier", label: None, tokens: estimate(&earlier_text), count: earlier_count, text: earlier_text },
            Block { key: "raw", label: None, tokens: estimate(&raw_text), count: req.history.len(), text: raw_text },
            Block { key: "recalled", label: None, tokens: estimate(&recall_text), count: recalled.len(), text: recall_text },
        ],
        dropped: earlier.dropped,
        raw_day,
    })
}

/// The rules-and-tools block: the lookup, writing and skill parts of the system message and the tools' definitions (their
/// names; their size counted as sending counts it), as the next question there would be offered them now.
fn rules(instructions: String, tools: &[String], cost: i64) -> Block {
    let list = if tools.is_empty() { String::new() } else { format!("工具 {} 个（定义约 {cost} tokens）：{}", tools.len(), tools.join("、")) };
    let text = [instructions, list].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n");
    Block { key: "prompt", label: Some(RULES_LABEL.into()), tokens: estimate(&text) + cost, count: tools.len(), text }
}

/// 手册 → 看全文: `main`, `side:<id>` or `agent:<id>` (a 子代理: each of its prompts as sent, handbook.rs). Async: it reads
/// the whole recent text, and counts the tools as sending does.
#[tauri::command]
pub async fn youzi_whole(app: AppHandle, target: String) -> Result<Whole, String> {
    let st = app.state::<AppState>();
    if let Some(id) = target.strip_prefix("agent:") {
        let blocks = super::handbook::agent_prompts(&st, id)?.into_iter().map(|(name, text)| Block { key: "prompt", label: Some(name), tokens: estimate(&text), count: 0, text }).collect();
        return Ok(Whole { blocks, dropped: 0, raw_day: None });
    }
    let side = match target.strip_prefix("side:") {
        Some(id) => Some(id.parse::<i64>().map_err(|_| "找不到这个对话，可能已经被删除了")?),
        None => None,
    };
    // one lock at a time: the text first (its recent part as the next reply's window holds it), then (as sending would)
    // what the next question would be offered
    let route = st.youzi.measure_route();
    let window = match &route {
        Ok(r) => Some(super::context::window(r).await),
        Err(_) => None,
    };
    let (session, mut w) = st.youzi.with_db(|c| Ok((session_of(c, side)?, whole_in(c, side, window)?)))?;
    if let Ok(route) = route {
        let counter = super::context::Counter::for_target(&route.target);
        let (scene, situation) = super::chat::draft_situation(&app, session, route.model.starts_with("cloud:"));
        if let Some((access, today)) = super::chat::access_for(&app, &route) {
            if let Some(l) = super::chat::lookup_plan(&app, access, today, &counter, scene, &situation).await {
                let (tools, cost) = l.definitions();
                // after the 记忆本, where the system message has it
                w.blocks.insert(2, rules(l.instructions(), &tools, cost));
            }
        }
    }
    Ok(w)
}

#[cfg(test)]
pub(crate) mod tests;
#[cfg(test)]
mod longtalk;
