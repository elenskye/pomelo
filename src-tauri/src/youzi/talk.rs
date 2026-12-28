//! the main conversation and what goes with it (requirements「柚子（AI）· 主对话」).
//! - Kinds (`sessions.kind`): main (one; migration 48 makes it, `main_id` again if it's missing; no title, never deleted,
//!   no versions: chat.rs `begin_version`) · side (子对话, library.rs) · temp (the 小窗's and 速记's 问柚子: one each, in
//!   no list, preference `temp.<slot>`; 新对话 drops it, 存成子对话 makes it a side one) · agent (Rater 复盘记录,
//!   DevJanitor's Agent) · work (a schedule's run, schedule.rs; or a 委派 to Worker / DevJanitor, delegate.rs).
//! - The queue (`chat_queue`): what I send while the main conversation's reply is being written waits there (kept across
//!   a restart) and goes as one batch once it is done (chat.rs `begin_run_in`): the page sends it at once (`youzi_send_queued`);
//!   with no page to do it Rust does a moment later. 插话 (`youzi_interrupt`) stops the reply (what it wrote stays, marked
//!   interrupted) and sends the queue with the new line. A line sent while the queue isn't empty goes behind it in the
//!   same batch (chat.rs `begin_after_queue`); a queue nobody sent (a restart) goes once nothing is written (`resume`).
//! - Joined messages: a schedule's result is appended to the main conversation as a reply tagged 「定时 · 名称」, with its
//!   run (sources, cards); unseen until the main conversation is looked at (the dot on 柚子). It (and the 记忆本's 整理
//!   line) never joins under a reply being written: it waits in line (`post`, kept across a restart) until that ends.
//! - Mood: the main conversation's replies end with 「心情：…」 (`MOOD_RULE`); Rust takes the line off and keeps the mood
//!   (`messages.mood`) for the big pomelo. A line the model got wrong stays as text.
//! - Pages: `PAGE` messages at a time, earlier ones when scrolled up.
//! - None of this is undoable (it is conversation, like sending).

use super::chat::{self, Message, Sent, StreamEvent};
use super::files::{self, FileInfo};
use super::store::{pref_get, pref_set, NOW};
use crate::modules::common::{err, Tx};
use crate::AppState;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};

pub const MAIN: &str = "main";
pub const SIDE: &str = "side";
pub const TEMP: &str = "temp";
pub const WORK: &str = "work";

/// Messages per page.
pub const PAGE: usize = 40;

pub fn kind(conn: &Connection, session: i64) -> Result<String, String> {
    conn.query_row("SELECT kind FROM sessions WHERE id = ?1", [session], |r| r.get(0)).optional().map_err(err)?.ok_or_else(|| "找不到这个对话，可能已经被删除了".into())
}

/// The main conversation (made when missing).
pub fn main_id(conn: &Connection) -> Result<i64, String> {
    if let Some(id) = conn.query_row("SELECT id FROM sessions WHERE kind = 'main' ORDER BY id LIMIT 1", [], |r| r.get(0)).optional().map_err(err)? {
        return Ok(id);
    }
    conn.execute("INSERT INTO sessions (title, title_source, kind) VALUES ('', 'user', 'main')", []).map_err(err)?;
    Ok(conn.last_insert_rowid())
}

/// The main conversation's last question of mine (the only one it lets me change; a 委派's conclusion joins as a tagged
/// question and isn't one). It is one line and a new question is always its newest: no path to walk.
pub fn last_question(conn: &Connection, session: i64) -> Result<Option<i64>, String> {
    conn.query_row("SELECT id FROM messages WHERE session_id = ?1 AND role = 'user' AND tag IS NULL ORDER BY id DESC LIMIT 1", [session], |r| r.get(0)).optional().map_err(err)
}

/// The main conversation's last question, mine or a 委派's conclusion (the last reply's: the one regenerated).
pub fn last_asked(conn: &Connection, session: i64) -> Result<Option<i64>, String> {
    conn.query_row("SELECT id FROM messages WHERE session_id = ?1 AND role = 'user' ORDER BY id DESC LIMIT 1", [session], |r| r.get(0)).optional().map_err(err)
}

// ---------- temp sessions ----------

fn temp_key(slot: &str) -> Result<String, String> {
    match slot {
        "side" | "capture" => Ok(format!("temp.{slot}")),
        _ => Err(format!("不认识的小窗：{slot}")),
    }
}

/// The slot's temp session, if it has one.
pub fn temp(conn: &Connection, slot: &str) -> Result<Option<i64>, String> {
    let Some(id) = pref_get::<i64>(conn, &temp_key(slot)?)? else { return Ok(None) };
    let there: bool = conn.query_row("SELECT EXISTS (SELECT 1 FROM sessions WHERE id = ?1 AND kind = 'temp')", [id], |r| r.get(0)).map_err(err)?;
    Ok(there.then_some(id))
}

/// The slot's temp session, made when missing.
pub fn open_temp(conn: &Connection, slot: &str) -> Result<i64, String> {
    if let Some(id) = temp(conn, slot)? {
        return Ok(id);
    }
    let tx = Tx::begin(conn)?;
    tx.execute("INSERT INTO sessions (title, title_source, kind, private) VALUES ('', 'user', 'temp', 1)", []).map_err(err)?;
    let id = tx.last_insert_rowid();
    pref_set(&tx, &temp_key(slot)?, &id)?;
    tx.commit()?;
    Ok(id)
}

/// 新对话: the slot's temp session goes.
pub fn drop_temp(conn: &Connection, slot: &str) -> Result<(), String> {
    if let Some(id) = temp(conn, slot)? {
        conn.execute("DELETE FROM sessions WHERE id = ?1", [id]).map_err(err)?;
    }
    conn.execute("DELETE FROM preferences WHERE key = ?1", [temp_key(slot)?]).map(|_| ()).map_err(err)
}

/// 存成子对话: the slot's temp session becomes a 子对话 (named by its first question, first in the list; set up to do what
/// it did: `Setup::of_temp`). Its id.
pub fn keep_temp(conn: &Connection, slot: &str) -> Result<Option<i64>, String> {
    let Some(id) = temp(conn, slot)? else { return Ok(None) };
    let first = chat::bare_path(conn, id)?.into_iter().find(|m| m.role == "user").map(|m| m.content).unwrap_or_default();
    let tx = Tx::begin(conn)?;
    tx.execute(
        "UPDATE sessions SET kind = 'side', private = 0, title = ?1, title_source = 'auto', sort_order = (SELECT coalesce(min(sort_order), 0) - 1 FROM sessions WHERE kind = 'side') WHERE id = ?2",
        params![chat::auto_title(&first), id],
    )
    .map_err(err)?;
    tx.execute("DELETE FROM preferences WHERE key = ?1", [temp_key(slot)?]).map_err(err)?;
    super::library::set_setup(&tx, id, &super::library::Setup::of_temp(&tx))?;
    tx.commit()?;
    Ok(Some(id))
}

// ---------- the queue ----------

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Queued {
    pub id: i64,
    pub content: String,
    pub files: Vec<FileInfo>,
    pub created_at: String,
}

pub fn enqueue(conn: &Connection, session: i64, text: &str, attachments: &[i64]) -> Result<i64, String> {
    let text = text.trim();
    if text.is_empty() && attachments.is_empty() {
        return Err("问题不能为空".into());
    }
    conn.execute("INSERT INTO chat_queue (session_id, content, attachments) VALUES (?1, ?2, ?3)", params![session, text, serde_json::to_string(attachments).map_err(err)?]).map_err(err)?;
    Ok(conn.last_insert_rowid())
}

fn queue_rows(conn: &Connection, session: i64) -> Result<Vec<(i64, String, Vec<i64>, String)>, String> {
    let mut st = conn.prepare("SELECT id, content, attachments, created_at FROM chat_queue WHERE session_id = ?1 ORDER BY id").map_err(err)?;
    let rows = st.query_map([session], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?, r.get(3)?))).map_err(err)?;
    rows.map(|r| r.map(|(id, c, a, at)| (id, c, serde_json::from_str(&a).unwrap_or_default(), at))).collect::<Result<_, _>>().map_err(err)
}

pub fn queue(conn: &Connection, session: i64) -> Result<Vec<Queued>, String> {
    queue_rows(conn, session)?
        .into_iter()
        .map(|(id, content, ids, created_at)| Ok(Queued { id, content, files: ids.iter().filter_map(|a| files::info(conn, *a).ok().flatten()).collect(), created_at }))
        .collect()
}

/// Takes the whole queue: its lines (an attachment-only one asks for a summary) and their attachments.
pub fn take_queue(conn: &Connection, session: i64) -> Result<(Vec<String>, Vec<i64>), String> {
    let rows = queue_rows(conn, session)?;
    conn.execute("DELETE FROM chat_queue WHERE session_id = ?1", [session]).map_err(err)?;
    let mut lines = vec![];
    let mut attachments = vec![];
    for (_, content, ids, _) in rows {
        lines.push(if content.is_empty() { "请总结这些附件。".to_string() } else { content });
        attachments.extend(ids);
    }
    Ok((lines, attachments))
}

pub fn unqueue(conn: &Connection, id: i64) -> Result<(), String> {
    conn.execute("DELETE FROM chat_queue WHERE id = ?1", [id]).map(|_| ()).map_err(err)
}

// ---------- joined messages ----------

/// Appends a reply from elsewhere to the main conversation (unseen), tagged; `run`: the run it came from (its sources,
/// cards). Its id. (What arrives on its own goes through `post`: never under a reply being written.)
#[cfg(test)]
pub fn append(conn: &Connection, tag: &str, content: &str, run: Option<i64>) -> Result<i64, String> {
    append_to(conn, main_id(conn)?, tag, content, run)
}

/// The same at the end of a session's shown path (a 子对话 a 定时任务 writes into).
pub fn append_to(conn: &Connection, main: i64, tag: &str, content: &str, run: Option<i64>) -> Result<i64, String> {
    let leaf = chat::leaf(conn, main)?;
    let tx = Tx::begin(conn)?;
    tx.execute(
        "INSERT INTO messages (session_id, run_id, parent_id, role, content, state, tag, unseen) VALUES (?1, ?2, ?3, 'assistant', ?4, 'complete', ?5, 1)",
        params![main, run, leaf, content, tag],
    )
    .map_err(err)?;
    let id = tx.last_insert_rowid();
    match leaf {
        Some(l) => tx.execute("UPDATE messages SET active_child_id = ?1 WHERE id = ?2", [id, l]),
        None => tx.execute("UPDATE sessions SET active_root_id = ?1 WHERE id = ?2", [id, main]),
    }
    .map_err(err)?;
    tx.execute(&format!("UPDATE sessions SET updated_at = {NOW} WHERE id = ?1"), [main]).map_err(err)?;
    tx.commit()?;
    Ok(id)
}

pub fn seen(conn: &Connection) -> Result<(), String> {
    conn.execute("UPDATE messages SET unseen = 0 WHERE unseen AND session_id = ?1", [main_id(conn)?]).map(|_| ()).map_err(err)
}

/// Unseen joined messages (the dot on 柚子 in the sticker book).
pub fn unseen(conn: &Connection) -> i64 {
    conn.query_row("SELECT count(*) FROM messages WHERE unseen", [], |r| r.get(0)).unwrap_or(0)
}

/// What waits to join (a preference: kept across a restart, never undone).
const JOINS: &str = "talk.joins";

/// A reply from elsewhere waiting to join: `session` None = the main conversation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Join {
    session: Option<i64>,
    tag: String,
    content: String,
    run: Option<i64>,
}

/// A reply from elsewhere (a 定时 result, the 记忆本's 整理 line) for the main conversation (`session` None) or a 子对话: it
/// waits in line behind what came before it and joins once nothing is being written there (`busy`) — never under a reply
/// still being written; then the line goes on when that reply ends (`flush_joins`), or after a restart (`resume`).
pub fn post(conn: &Connection, session: Option<i64>, tag: &str, content: &str, run: Option<i64>, busy: &dyn Fn(i64) -> bool) -> Result<(), String> {
    let tx = Tx::begin(conn)?;
    let mut list: Vec<Join> = pref_get(&tx, JOINS)?.unwrap_or_default();
    list.push(Join { session, tag: tag.into(), content: content.into(), run });
    pref_set(&tx, JOINS, &list)?;
    flush(&tx, busy)?;
    tx.commit()
}

/// Joins what waits where nothing is being written, in order (one waiting keeps those after it for the same session
/// waiting too). A 子对话 deleted meanwhile: the main conversation; a run gone: without it. How many joined.
pub fn flush(conn: &Connection, busy: &dyn Fn(i64) -> bool) -> Result<usize, String> {
    let list: Vec<Join> = pref_get(conn, JOINS)?.unwrap_or_default();
    if list.is_empty() {
        return Ok(0);
    }
    let tx = Tx::begin(conn)?;
    let main = main_id(&tx)?;
    let (mut held, mut kept, mut n) = (std::collections::HashSet::new(), vec![], 0);
    for j in list {
        let side = match j.session {
            Some(s) => tx.query_row("SELECT id FROM sessions WHERE id = ?1 AND kind = 'side'", [s], |r| r.get::<_, i64>(0)).optional().map_err(err)?,
            None => None,
        };
        let to = side.unwrap_or(main);
        if held.contains(&to) || busy(to) {
            held.insert(to);
            kept.push(j);
            continue;
        }
        let run = match j.run {
            Some(r) => tx.query_row("SELECT id FROM runs WHERE id = ?1", [r], |x| x.get::<_, i64>(0)).optional().map_err(err)?,
            None => None,
        };
        append_to(&tx, to, &j.tag, &j.content, run)?;
        n += 1;
    }
    pref_set(&tx, JOINS, &kept)?;
    tx.commit()?;
    Ok(n)
}

/// `flush` as the app runs it (each session's slot says whether it is being written).
pub fn flush_joins(app: &AppHandle) {
    let st = app.state::<AppState>();
    match st.youzi.with_db(|c| flush(c, &|s| st.youzi.runs.busy_in(s))) {
        Ok(n) if n > 0 => st.youzi.changed(),
        Ok(_) => {}
        Err(e) => eprintln!("[talk] {e}"),
    }
}

/// What still waits for the main conversation once nothing is being written there (the monitor, every 30 s; a restart
/// left it): the queue goes, else what waits to join, then a 委派's conclusion.
pub async fn resume(app: AppHandle) {
    let st = app.state::<AppState>();
    let Ok(main) = st.youzi.with_db(|c| main_id(c)) else { return };
    if st.youzi.runs.busy_in(main) {
        return;
    }
    if let Ok(None) = send_queued(&app, main, Channel::new(|_| Ok(()))).await {
        flush_joins(&app);
        super::delegate::deliver(&app);
    }
}

// ---------- what each kind is told ----------

/// The system message's own part by kind: the floor, the persona (and the mood line) for the main conversation; the floor
/// and the persona for temp sessions and schedules' runs; for a 子对话 the floor when it ticked any tools, the
/// persona when 柚子的人格 is on, how to write the 记忆本 when 写记忆 is, then its own prompt; nothing for an agent's (they
/// add theirs).
pub fn system(conn: &Connection, session: i64) -> Result<String, String> {
    let (kind, own): (String, String) = conn.query_row("SELECT kind, instructions FROM sessions WHERE id = ?1", [session], |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(err)?.ok_or("找不到这个对话，可能已经被删除了")?;
    let persona = || super::prompts::persona(conn);
    Ok(match kind.as_str() {
        // how it writes the 记忆本 (and, while the book is empty, that we've just met)
        MAIN => {
            let mut parts = vec![super::prompts::FLOOR.to_string(), persona()?];
            // (their tools' rules only while they are on)
            if super::skills::on(conn, super::tools::Group::Memory) {
                parts.push(super::memory::RULES.into());
                if super::memory::list(conn)?.is_empty() {
                    parts.push(super::memory::FIRST_MEETING.into());
                }
            }
            if super::skills::on(conn, super::tools::Group::Side) {
                parts.push(super::delegate::RULES.into());
            }
            parts.push(MOOD_RULE.into());
            parts.join("\n\n")
        }
        // a 委派's own conversation: Worker the floor and its own prompt, DevJanitor nothing (its own is added)
        WORK => match super::delegate::agent_of(conn, session).as_deref() {
            Some("worker") => format!("{}\n\n{}", super::prompts::FLOOR, super::delegate::worker_prompt(&super::prompts::part(conn, super::delegate::WORKER_KEY))),
            Some(_) => String::new(),
            None => format!("{}\n\n{}", super::prompts::FLOOR, persona()?),
        },
        TEMP => format!("{}\n\n{}", super::prompts::FLOOR, persona()?),
        SIDE => {
            let setup = super::library::setup(conn, session)?;
            let floor = (!setup.tools.is_empty()).then_some(super::prompts::FLOOR.to_string());
            let persona = if setup.persona { Some(persona()?) } else { None };
            let rules = (setup.memo_write && super::skills::on(conn, super::tools::Group::Memory)).then_some(super::memory::RULES.to_string());
            [floor, persona, rules, Some(own.trim().to_string())].into_iter().flatten().filter(|p| !p.is_empty()).collect::<Vec<_>>().join("\n\n")
        }
        _ => String::new(),
    })
}

// ---------- mood ----------

/// The mood words and the big pomelo's faces they give.
const MOODS: [(&str, &str); 6] = [("开心", "success"), ("调皮", "wink"), ("惊讶", "surprised"), ("担心", "worried"), ("困", "sleepy"), ("平常", "idle")];

/// Told to the main conversation after its persona.
pub const MOOD_RULE: &str = "每条回复最后单独一行写你此刻的心情\n- 只能是这几个之一：心情：开心 / 心情：调皮 / 心情：惊讶 / 心情：担心 / 心情：困 / 心情：平常\n- 这一行 Elen 看不到";

/// The text without its 「心情：…」 line, and that mood's face (a line the model got wrong stays). The line is looked for
/// among the last three: a skill asking for its own last line (「—— week-review」) pushes the mood up one.
pub fn split_mood(text: &str) -> (String, Option<&'static str>) {
    let lines: Vec<&str> = text.trim_end().split('\n').collect();
    let filled: Vec<usize> = (0..lines.len()).rev().filter(|&i| !lines[i].trim().is_empty()).take(3).collect();
    for i in filled {
        let line = lines[i].trim().trim_matches(|c| c == '*' || c == '_' || c == '「' || c == '」' || c == '（' || c == '）' || c == '(' || c == ')');
        let Some(word) = line.strip_prefix("心情").map(|r| r.trim_start_matches(['：', ':', ' ']).trim()) else { continue };
        let Some((_, face)) = MOODS.iter().find(|(w, _)| *w == word) else { continue };
        let head = lines[..i].join("\n");
        let tail = lines[i + 1..].join("\n");
        let rest = if tail.trim().is_empty() { head.trim_end().to_string() } else { format!("{}\n{}", head.trim_end(), tail.trim_start_matches('\n')) };
        return (rest.trim_start_matches('\n').to_string(), Some(*face));
    }
    (text.to_string(), None)
}

/// The face the main conversation's last finished reply gave, and when.
pub fn mood(conn: &Connection) -> Result<Option<(String, String)>, String> {
    conn.query_row(
        "SELECT mood, created_at FROM messages WHERE session_id = ?1 AND role = 'assistant' AND state = 'complete' AND tag IS NULL ORDER BY id DESC LIMIT 1",
        [main_id(conn)?],
        |r| Ok(r.get::<_, Option<String>>(0)?.map(|m| (m, r.get(1).unwrap_or_default()))),
    )
    .optional()
    .map(Option::flatten)
    .map_err(err)
}

pub fn set_mood(conn: &Connection, reply: i64, mood: Option<&str>) -> Result<(), String> {
    conn.execute("UPDATE messages SET mood = ?1 WHERE id = ?2", params![mood, reply]).map(|_| ()).map_err(err)
}

// ---------- after a reply ----------

/// The main conversation's reply ended: with no page sending the queue, Rust does a moment later; then what waited to join
/// behind the reply (`post`) and a 委派's conclusion (delegate.rs).
pub fn after_reply(app: &AppHandle, session: i64) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        if let Ok(None) = send_queued(&app, session, Channel::new(|_| Ok(()))).await {
            flush_joins(&app);
            super::delegate::deliver(&app);
        }
    });
}

/// Sends the session's queue as one batch, if there is one and nothing is being written there.
pub async fn send_queued(app: &AppHandle, session: i64, on_event: Channel<StreamEvent>) -> Result<Option<Sent>, String> {
    let st = app.state::<AppState>();
    if st.youzi.runs.busy_in(session) || st.youzi.with_db(|c| Ok(queue_rows(c, session)?.is_empty()))? {
        return Ok(None);
    }
    let route = st.youzi.target()?;
    let window = Some(super::context::window(&route).await);
    let b = st.youzi.with_db(|c| {
        if st.youzi.runs.busy_in(session) {
            return Ok(None);
        }
        let tx = Tx::begin(c)?;
        let (lines, attachments) = take_queue(&tx, session)?;
        if lines.is_empty() {
            return Ok(None);
        }
        let b = chat::begin_run_in(&tx, session, &lines, &route.model, &route.name, &chat::Extras { attachments: attachments.clone(), window, ..Default::default() })?;
        tx.commit()?;
        Ok(Some((b, attachments)))
    })?;
    Ok(b.map(|(b, files)| {
        let sent = chat::start(app, b, route, on_event);
        super::knowledge::attach_to_inbox(app, session, &files);
        sent
    }))
}

// ---------- commands ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MainInfo {
    pub id: i64,
    pub unseen: i64,
    /// The last reply's mood (a face) and when it was written.
    pub mood: Option<(String, String)>,
}

#[tauri::command]
pub fn youzi_main(state: State<AppState>) -> Result<MainInfo, String> {
    state.youzi.with_db(|c| Ok(MainInfo { id: main_id(c)?, unseen: unseen(c), mood: mood(c)? }))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub messages: Vec<Message>,
    /// Earlier messages to load when scrolled up.
    pub more: bool,
}

/// A page of a conversation's messages, ending before `before` (None: its end).
#[tauri::command]
pub async fn youzi_page(app: AppHandle, session_id: i64, before: Option<i64>) -> Result<Page, String> {
    let st = app.state::<AppState>();
    let (mut messages, more) = st.youzi.with_db(|c| chat::page(c, session_id, before, PAGE))?;
    let _ = st.with_db(|c| {
        messages.iter_mut().filter_map(|m| m.card.as_mut()).for_each(|card| super::act::mark_gone(c, card));
        Ok(())
    });
    Ok(Page { messages, more })
}

#[tauri::command]
pub fn youzi_main_seen(state: State<AppState>) -> Result<(), String> {
    state.youzi.with_db(|c| seen(c))?;
    state.youzi.changed();
    Ok(())
}

#[tauri::command]
pub fn youzi_queue(state: State<AppState>, session_id: i64) -> Result<Vec<Queued>, String> {
    state.youzi.with_db(|c| queue(c, session_id))
}

/// Enter while the reply is being written: waits in the queue.
#[tauri::command]
pub fn youzi_queue_add(state: State<AppState>, session_id: i64, text: String, attachments: Vec<i64>) -> Result<i64, String> {
    let id = state.youzi.with_db(|c| {
        if kind(c, session_id)? != MAIN {
            return Err("只有主对话能排着发".into());
        }
        enqueue(c, session_id, &text, &attachments)
    })?;
    state.youzi.changed();
    Ok(id)
}

#[tauri::command]
pub fn youzi_unqueue(state: State<AppState>, id: i64) -> Result<(), String> {
    state.youzi.with_db(|c| unqueue(c, id))?;
    state.youzi.changed();
    Ok(())
}

/// The reply ended: what waited goes now (None: nothing did, or Rust already sent it).
#[tauri::command]
pub async fn youzi_send_queued(app: AppHandle, session_id: i64, on_event: Channel<StreamEvent>) -> Result<Option<Sent>, String> {
    send_queued(&app, session_id, on_event).await
}

/// What 柚子 is asked to open the main conversation with: by whether the 记忆本 knows me.
fn greeting(conn: &Connection) -> Result<&'static str, String> {
    Ok(if super::memory::list(conn)?.is_empty() { super::memory::GREETING } else { super::memory::HELLO })
}

/// The main conversation is empty (never used, or cleared) — 柚子 opens it, the model writing its own greeting (no
/// message of mine before it): 第一次见面 when the 记忆本 is empty too, else an old friend's hello. None: there is
/// something already.
#[tauri::command]
pub async fn youzi_greet(app: AppHandle, on_event: Channel<StreamEvent>) -> Result<Option<Sent>, String> {
    let st = app.state::<AppState>();
    let session = st.youzi.with_db(|c| main_id(c))?;
    let empty = |c: &Connection| -> Result<bool, String> { Ok(!st.youzi.runs.busy_in(session) && chat::leaf(c, session)?.is_none() && queue_rows(c, session)?.is_empty()) };
    if !st.youzi.with_db(|c| empty(c))? {
        return Ok(None);
    }
    let route = st.youzi.target()?;
    let window = Some(super::context::window(&route).await);
    let b = st.youzi.with_db(|c| {
        if !empty(c)? {
            return Ok(None);
        }
        chat::begin_run_in(c, session, &[greeting(c)?.to_string()], &route.model, &route.name, &chat::Extras { greeting: true, window, ..Default::default() }).map(Some)
    })?;
    Ok(b.map(|b| chat::start(&app, b, route, on_event)))
}

/// 插话 (⌘Enter): the reply being written stops (kept, interrupted), then the queue goes with this line.
#[tauri::command]
pub async fn youzi_interrupt(app: AppHandle, session_id: i64, text: String, attachments: Vec<i64>, on_event: Channel<StreamEvent>) -> Result<Option<Sent>, String> {
    let st = app.state::<AppState>();
    st.youzi.with_db(|c| {
        if kind(c, session_id)? != MAIN {
            return Err("只有主对话能插话".into());
        }
        enqueue(c, session_id, &text, &attachments).map(|_| ())
    })?;
    chat::interrupt(&app, session_id);
    send_queued(&app, session_id, on_event).await
}

/// The slot's temp session (`side`: the 小窗; `capture`: 速记's 问柚子), made when missing.
#[tauri::command]
pub fn youzi_temp(state: State<AppState>, slot: String) -> Result<i64, String> {
    state.youzi.with_db(|c| open_temp(c, &slot))
}

/// 新对话: the slot's temp session goes (not while it is writing).
#[tauri::command]
pub fn youzi_temp_clear(state: State<AppState>, slot: String) -> Result<(), String> {
    if state.youzi.with_db(|c| temp(c, &slot))?.is_some_and(|id| state.youzi.runs.busy_in(id)) {
        return Err("还在回复，等它写完或先停止。".into());
    }
    state.youzi.with_db(|c| drop_temp(c, &slot))?;
    state.youzi.changed();
    Ok(())
}

/// 存成子对话. The new 子对话's id.
#[tauri::command]
pub fn youzi_temp_keep(state: State<AppState>, slot: String) -> Result<i64, String> {
    let id = state.youzi.with_db(|c| keep_temp(c, &slot))?.ok_or("还没聊过")?;
    state.youzi.changed();
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cleared, the main conversation is opened like a first meeting only while the 记忆本 is empty too.
    #[test]
    fn an_old_friend_is_greeted_as_one() {
        use super::super::memory;
        let c = super::super::store::tests::memory_db();
        assert_eq!(greeting(&c).unwrap(), memory::GREETING);
        let g = memory::groups(&c).unwrap()[0].id;
        memory::add(&c, g, "在准备雅思", "pinned", memory::By::me()).unwrap();
        assert_eq!(greeting(&c).unwrap(), memory::HELLO);
        assert!(memory::is_greeting(memory::GREETING) && memory::is_greeting(memory::HELLO) && !memory::is_greeting("早"));
        // 柚子 speaks first: no question of mine is kept, and it knows what the 记忆本 says
        let main = main_id(&c).unwrap();
        let b = chat::begin_run_in(&c, main, &[memory::HELLO.to_string()], "local:x", "X", &chat::Extras { greeting: true, ..Default::default() }).unwrap();
        assert_eq!(chat::path(&c, main).unwrap().iter().map(|m| m.role.as_str()).collect::<Vec<_>>(), ["assistant"]);
        assert!(b.request.memory.contains("在准备雅思") && !b.request.system.contains(memory::FIRST_MEETING));
    }

    #[test]
    fn the_queue_outlives_a_restart_and_goes_whole() {
        let dir = crate::db::tests::temp_dir("youzi-queue");
        let file = dir.join("youzi.db");
        let main = {
            let c = super::super::store::open(&file, &dir).unwrap();
            let main = main_id(&c).unwrap();
            enqueue(&c, main, "一", &[]).unwrap();
            let two = enqueue(&c, main, "二", &[]).unwrap();
            enqueue(&c, main, "三", &[]).unwrap();
            unqueue(&c, two).unwrap();
            assert!(enqueue(&c, main, "  ", &[]).is_err());
            main
        };
        let c = super::super::store::open(&file, &dir).unwrap();
        assert_eq!(queue(&c, main).unwrap().iter().map(|q| q.content.as_str()).collect::<Vec<_>>(), ["一", "三"]);
        assert_eq!(take_queue(&c, main).unwrap().0, ["一", "三"]);
        assert!(queue(&c, main).unwrap().is_empty());
    }

    /// 2.0 review: what joins on its own (a 定时 result, the 整理 line) waits while a reply is being written there, in order,
    /// across a restart, and joins after that reply once it ends; a 子对话 deleted meanwhile sends it to the main one.
    #[test]
    fn joins_wait_for_the_reply_being_written() {
        let dir = crate::db::tests::temp_dir("youzi-joins");
        let file = dir.join("youzi.db");
        let (main, side, reply) = {
            let c = super::super::store::open(&file, &dir).unwrap();
            let main = main_id(&c).unwrap();
            let side = super::super::library::create(&c, "晨读", "", None).unwrap();
            let b = chat::begin_run_in(&c, main, &["写一首诗".to_string()], "local:x", "X", &chat::Extras::default()).unwrap();
            // the main conversation is writing: both wait; the 子对话 isn't: its own joins at once
            let busy = |s: i64| s == main;
            post(&c, None, "定时 · 早报", "今天晴", Some(b.run_id), &busy).unwrap();
            post(&c, None, "记忆本 · 整理", "整理了一遍记忆本", None, &busy).unwrap();
            post(&c, Some(side), "定时 · 晨读", "第一篇", None, &busy).unwrap();
            assert_eq!(chat::path(&c, main).unwrap().len(), 2);
            assert_eq!(chat::path(&c, side).unwrap().iter().map(|m| m.content.as_str()).collect::<Vec<_>>(), ["第一篇"]);
            // one for the 子对话, deleted before it joins: the main conversation
            post(&c, Some(side), "定时 · 晨读", "第二篇", None, &|_| true).unwrap();
            super::super::library::delete(&c, &[side]).unwrap();
            assert_eq!(flush(&c, &busy).unwrap(), 0);
            chat::finish(&c, b.run_id, b.reply_id, &chat::Outcome { content: "诗".into(), state: "completed", ..Default::default() }).unwrap();
            (main, side, b.reply_id)
        };
        // after a restart, once the reply has ended
        let c = super::super::store::open(&file, &dir).unwrap();
        assert_eq!(flush(&c, &|_| false).unwrap(), 3);
        let shown = chat::path(&c, main).unwrap();
        assert_eq!(shown.iter().map(|m| (m.tag.as_deref(), m.content.as_str())).collect::<Vec<_>>()[1..], [(None, "诗"), (Some("定时 · 早报"), "今天晴"), (Some("记忆本 · 整理"), "整理了一遍记忆本"), (Some("定时 · 晨读"), "第二篇")]);
        assert_eq!(shown[1].id, reply);
        let run: Option<i64> = c.query_row("SELECT run_id FROM messages WHERE id = ?1", [shown[2].id], |r| r.get(0)).unwrap();
        assert!(run.is_some() && shown[3].unseen);
        assert_eq!(flush(&c, &|_| false).unwrap(), 0);
        assert!(kind(&c, side).is_err());
    }

    #[test]
    fn mood_line_comes_off() {
        assert_eq!(split_mood("好的，记下了。\n\n心情：开心"), ("好的，记下了。".to_string(), Some("success")));
        assert_eq!(split_mood("嗯\n**心情：担心**\n"), ("嗯".to_string(), Some("worried")));
        assert_eq!(split_mood("心情：开心"), (String::new(), Some("success")));
        assert_eq!(split_mood("好\n心情：糟透了").1, None);
        assert_eq!(split_mood("复盘写好了。\n心情：担心\n—— week-review"), ("复盘写好了。\n—— week-review".to_string(), Some("worried")));
        assert_eq!(split_mood("心情：开心\n一\n二\n三").1, None);
        assert_eq!(split_mood("没有心情这一行").1, None);
    }
}
