//! Conversations (projects / attachments come in later phases):
//! - A session's displayed path starts at `active_root_id` and follows each message's
//!   `active_child_id`; versions are siblings. Damaged links fall back to the newest child.
//! - Sending appends a question and an empty streaming reply to the end of that path in one
//!   transaction (a new session is created in the same step: drafts never leave empty sessions),
//!   then one background task streams the reply: deltas go to the page, the text is checkpointed
//!   every 0.75 s, and the run is finished exactly once (completed / failed / cancelled /
//!   interrupted on quit). One reply (or summary) at a time per conversation; different conversations,
//!   定时任务 and assistants run side by side (cloud models answer together; the local server takes
//!   requests in turn, provider.rs `local_turn`, and a waiting reply shows 排队中).
//! - Versions (phase 2): editing a question adds a sibling question + reply; regenerate / retry add
//!   a sibling reply under the same question. Each version keeps its own continuation; switching
//!   just repoints the path (not undoable: it is navigation). A version's request only carries the
//!   question's ancestors.
//! - Title = the first non-empty line of the first question (40 chars) unless the user renamed it
//!   (editing the first question re-titles an auto title).
//! - What the model gets (phase 4, context.rs): the composed instructions, the applicable summary,
//!   the history after it and the question, fitted into the model's window when the reply starts.
//!   A new session saves the draft's own instructions / preset with its first question.
//! - Files (phase 5): a question keeps its attachments and the project files (versions) it used;
//!   an edited question keeps them too. The material goes with the question, or is read in
//!   segments when it doesn't fit (reading.rs). Retrieved passages are kept with the run.
//! - Memories (phase 6) chosen before the question is saved go with the run (memory.rs).
//! - Looking things up in Pomelo (v0.3.5, data.rs): a reply may call the modules' read-only tools
//!   for up to `data::MAX_ROUNDS` rounds, then must answer. Room is kept for the definitions and the
//!   results (cut to fit); each lookup is saved with the run (run_queries) and shown as it happens.
//!   A service that refuses tools gets the question again without them (one 「不支持查数据」 entry).
//!   Not with material read in segments.
//! - Writing (v0.4, act/): write tools only propose; proposals join the reply's card (saved and
//!   sent as it grows) and are not 「查了」 lookups. Confirming happens later, from the page. After the
//!   lookup rounds one more round offers only the write tools (looking up the record took them all —
//!   seen on the real model), then the reply must answer.
//! - Skills (v0.4 phase 6, skills/): the ones on and automatic are offered with every reply, the ones
//!   a question asks for (runs.skills, copied to its new versions) too. 联网 asked for: Rust searches
//!   with the question before the first round and puts the results after it (no `tool_choice:
//!   required` — a service that refuses it left nothing searched); the tool stays for more searches.
//!   Their results are web sources and 「查了」 entries. A 新书影 proposal takes its creator / country /
//!   类型 from 书单 / 影单检索 first.
//! - Citations (v0.4, cite.rs): retrieved passages and what 柚子's search finds are numbered as
//!   the reply goes (saved and sent as they grow); the reply cites them as [n].
//! - 知识库 (v0.4.5, knowledge.rs): its passages come like project file passages (the page retrieves
//!   them before sending); a new conversation keeps the draft's switch and libraries. A folder's
//!   passage has no stored copy, so reading in segments keeps no note row for it.
//! - Work (v0.4.5 阶段 9, work.rs): a question may carry a file to change (改文件; its new versions keep
//!   it); its reply proposes changes paragraph by paragraph into a card instead of answering. Any reply
//!   can be saved as Word.
//! - Asking me (ASK, ask.rs): a cloud model's reply may stop at a card of questions and wait, its task suspended, until I
//!   answer on the card; the answer goes on as a tool result. The conversation stays busy meanwhile.
//! - Tools (2.0 P1, tools/): what a reply is offered comes from `tools::offer` only (by its scene: a conversation, a
//!   定时任务, the 复盘 record, DevJanitor's Agent); a call runs by its entry's `Handler`.
//! - 2.0 P3 (talk.rs): sessions have a kind. The main conversation (one, no title, never deleted) has no versions: only
//!   its last question can be regenerated or edited and resent, and the old one goes (`begin_version`). Its replies end
//!   with a mood line Rust takes off (talk.rs `split_mood`). A batch (the queue, talk.rs) is several questions saved in
//!   a row and answered by one reply. What a session is told comes from its kind (`context::request`): the persona for
//!   the main conversation, temp sessions and schedules' runs; a 子对话's own prompt (no tools, no memories).
//! - Sending / generating / switching are not undoable. No branch changes in a conversation while
//!   its reply or summary is written (they share its slot).

use super::act;
use super::ask;
use super::assistants::janitor::agent as janitor;
use super::assistants::rater::record;
use super::knowledge;
use super::work;
use super::skills;
use super::tools;
use super::cite::{self, Sources};
use super::context::{self, Counter, Request, Sizes, SummaryJob, Turn};
use super::data::{self, Query};
use super::files::{self, MessageFile};
use super::index::Passage;
use super::memory::{self, UsedMemory};
use super::reading::{self, Reader};
use super::provider::{self, Event, Image, Msg, Options, Target, ToolCall};
use super::store::NOW;
use super::Route;
use crate::modules::common::{err, Tx};
use crate::AppState;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State};

/// A call left without what it needs (tools::missing).
const MISSING: &str = "missing";

pub const NEW_TITLE: &str = "新对话";
const CHECKPOINT: Duration = Duration::from_millis(750);

pub fn auto_title(prompt: &str) -> String {
    let line = prompt.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).find(|l| !l.is_empty()).unwrap_or_default();
    if line.is_empty() { NEW_TITLE.into() } else { data::clip(&line, 40) }
}

// ---------- reads ----------

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: i64,
    pub role: String,
    pub content: String,
    pub reasoning: String,
    pub reasoning_ms: Option<i64>,
    /// complete | streaming | cancelled | failed | interrupted
    pub state: String,
    pub created_at: String,
    /// Replies: the model's name at the time.
    pub model: Option<String>,
    /// Failed replies: why (user-facing).
    pub error: Option<String>,
    /// 1-based position among its versions, and how many there are.
    pub version_index: i64,
    pub version_count: i64,
    /// Questions: attachments, then project files.
    pub files: Vec<MessageFile>,
    /// Replies: notes from reading material in segments.
    pub notes: Vec<Note>,
    /// 年度总结: Atlas's scenes, folded under the letter (atlas.rs `preview`).
    pub atlas: Option<Note>,
    /// Replies: the memories their run was given.
    pub memories: Vec<UsedMemory>,
    /// Replies: what their run looked up in Pomelo.
    pub queries: Vec<Query>,
    /// Replies: what their run was given, numbered for its [n] citations.
    pub sources: Vec<cite::Source>,
    /// Replies: the confirmation card of what 柚子 proposed to write.
    pub card: Option<act::Card>,
    /// Questions asked in the 小窗: the page they went with.
    pub page: Option<Query>,
    /// Questions: the skills they asked for (「/书单检索」, 联网), as names.
    pub skills: Vec<String>,
    /// Questions: the file they asked to change (改文件).
    pub edit_file: Option<work::Target>,
    /// Replies: the changes they proposed to it.
    pub edit: Option<work::FileEdit>,
    /// Replies: what they asked me (ASK).
    pub asks: Vec<ask::Ask>,
    /// Replies in DevJanitor's conversation: its cards (移到废纸篓、跑命令、加进一键清理).
    pub janitor: Vec<janitor::Card>,
    /// Replies: what they delegated (their 委派卡, 2.0 P7).
    pub delegations: Vec<super::delegate::Delegation>,
    /// Joined from elsewhere: 「定时 · 名称」 (talk.rs), unseen until the main conversation is looked at.
    pub tag: Option<String>,
    pub unseen: bool,
    /// The main conversation's replies: the mood their last line gave (talk.rs).
    pub mood: Option<String>,
    /// The main conversation's replies: what their question recalled from long ago (recall.rs), or why nothing could be.
    pub recalls: Vec<super::recall::Recalled>,
    pub recall_note: Option<String>,
    #[serde(skip)]
    active_child: Option<i64>,
    #[serde(skip)]
    parent: Option<i64>,
    #[serde(skip)]
    run_id: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Note {
    /// 文件名 · 第 3 页
    pub label: String,
    pub content: String,
}

const MESSAGE_COLS: &str = "m.id, m.role, m.content, m.reasoning, m.reasoning_ms, m.state, m.created_at, \
     CASE WHEN m.role = 'assistant' THEN r.model_name END, CASE WHEN m.role = 'assistant' THEN r.error END, m.active_child_id, m.parent_id, m.run_id, m.tag, m.unseen, m.mood";

fn message_row(r: &rusqlite::Row) -> rusqlite::Result<Message> {
    Ok(Message {
        id: r.get(0)?,
        role: r.get(1)?,
        content: r.get(2)?,
        reasoning: r.get(3)?,
        reasoning_ms: r.get(4)?,
        state: r.get(5)?,
        created_at: r.get(6)?,
        model: r.get(7)?,
        error: r.get(8)?,
        active_child: r.get(9)?,
        parent: r.get(10)?,
        run_id: r.get(11)?,
        tag: r.get(12)?,
        unseen: r.get(13)?,
        mood: r.get(14)?,
        version_index: 1,
        version_count: 1,
        files: vec![],
        notes: vec![],
        atlas: None,
        memories: vec![],
        queries: vec![],
        sources: vec![],
        card: None,
        page: None,
        skills: vec![],
        edit_file: None,
        asks: vec![],
        janitor: vec![],
        delegations: vec![],
        edit: None,
        recalls: vec![],
        recall_note: None,
    })
}

/// The displayed path of a session, oldest first.
pub fn path(conn: &Connection, session_id: i64) -> Result<Vec<Message>, String> {
    let mut out = bare_path(conn, session_id)?;
    fill(conn, session_id, &mut out)?;
    Ok(out)
}

/// The last `limit` messages of the path before `before` (None: its end), and whether there are earlier ones (the main
/// conversation loads by pages, talk.rs).
pub fn page(conn: &Connection, session_id: i64, before: Option<i64>, limit: usize) -> Result<(Vec<Message>, bool), String> {
    let (mut out, more) = bare_page(conn, session_id, before, limit)?;
    fill(conn, session_id, &mut out)?;
    Ok((out, more))
}

/// `page` without what goes with the messages. The main conversation walks back from where the page ends (`main_leaf`).
fn bare_page(conn: &Connection, session_id: i64, before: Option<i64>, limit: usize) -> Result<(Vec<Message>, bool), String> {
    if let Some(leaf) = main_leaf(conn, session_id)? {
        // before one of its messages: from the one before it; else from its end (as the path does)
        let start = match before.map(|b| bare_one(conn, session_id, b)).transpose()?.flatten() {
            Some(b) => b.parent,
            None => leaf,
        };
        if let Some((mut back, next)) = walk_back(conn, session_id, start, |got| got.len() >= limit)? {
            back.reverse();
            return Ok((back, next.is_some()));
        }
    }
    let mut all = bare_path(conn, session_id)?;
    let end = before.and_then(|b| all.iter().position(|m| m.id == b)).unwrap_or(all.len());
    all.truncate(end);
    let start = end.saturating_sub(limit);
    let out = all.split_off(start);
    Ok((out, start > 0))
}

/// The shown path from message `from` on (by id, as tidy.rs's recent text), oldest first, with what goes with them; and
/// the path's last message. The main conversation reads only those (`main_leaf`), any other walks its whole path.
pub(crate) fn path_from(conn: &Connection, session_id: i64, from: i64) -> Result<(Vec<Message>, Option<i64>), String> {
    let (mut out, leaf) = bare_tail(conn, session_id, from)?;
    fill(conn, session_id, &mut out)?;
    Ok((out, leaf))
}

fn bare_tail(conn: &Connection, session_id: i64, from: i64) -> Result<(Vec<Message>, Option<i64>), String> {
    if let Some(leaf) = main_leaf(conn, session_id)? {
        let want: i64 = conn.query_row("SELECT count(*) FROM messages WHERE session_id = ?1 AND id >= ?2", [session_id, from], |r| r.get(0)).map_err(err)?;
        let mut got = 0;
        let walked = walk_back(conn, session_id, leaf, |back| {
            if back.last().is_some_and(|m| m.id >= from) {
                got += 1;
            }
            got >= want
        })?;
        if let Some((back, _)) = walked {
            let out: Vec<Message> = back.into_iter().rev().filter(|m| m.id >= from).collect();
            // all of them on its one line (else walk the path as for any other)
            if out.len() as i64 == want {
                return Ok((out, leaf));
            }
        }
    }
    let all = bare_path(conn, session_id)?;
    let leaf = all.last().map(|m| m.id);
    Ok((all.into_iter().filter(|m| m.id >= from).collect(), leaf))
}

/// The path's last message (where a new one goes).
pub(crate) fn leaf(conn: &Connection, session_id: i64) -> Result<Option<i64>, String> {
    match main_leaf(conn, session_id)? {
        Some(leaf) => Ok(leaf),
        None => Ok(bare_path(conn, session_id)?.last().map(|m| m.id)),
    }
}

/// The main conversation is one line (no versions; `begin_version` and `retire` keep it so): its shown path is everything
/// from its one root to its one leaf, so it is walked back from there reading only what is wanted, not whole (months of
/// talk made each sentence and each page walk and fill thousands). The leaf: Some(None) when it is empty; None when the
/// session isn't the main conversation, or isn't one line after all (then the path is walked as for any other).
fn main_leaf(conn: &Connection, session_id: i64) -> Result<Option<Option<i64>>, String> {
    let kind: Option<String> = conn.query_row("SELECT kind FROM sessions WHERE id = ?1", [session_id], |r| r.get(0)).optional().map_err(err)?;
    if kind.as_deref() != Some(super::talk::MAIN) {
        return Ok(None);
    }
    let mut st = conn.prepare("SELECT id FROM messages m WHERE m.session_id = ?1 AND NOT EXISTS (SELECT 1 FROM messages c WHERE c.parent_id = m.id) LIMIT 2").map_err(err)?;
    let leaves: Vec<i64> = st.query_map([session_id], |r| r.get(0)).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
    Ok(match leaves.as_slice() {
        [one] => Some(Some(*one)),
        [] if !conn.query_row("SELECT EXISTS (SELECT 1 FROM messages WHERE session_id = ?1)", [session_id], |r| r.get::<_, bool>(0)).map_err(err)? => Some(None),
        _ => None,
    })
}

/// Walks back from `start` (read) through the parents until `enough` says so (asked before each step, with what was read,
/// newest first): those, and the one it would read next. None: a link left the session or looped.
fn walk_back(conn: &Connection, session_id: i64, start: Option<i64>, mut enough: impl FnMut(&[Message]) -> bool) -> Result<Option<(Vec<Message>, Option<i64>)>, String> {
    let mut out: Vec<Message> = vec![];
    let mut seen = HashSet::new();
    let mut next = start;
    while let Some(id) = next {
        if enough(&out) {
            break;
        }
        if !seen.insert(id) {
            return Ok(None);
        }
        let Some(m) = bare_one(conn, session_id, id)? else { return Ok(None) };
        next = m.parent;
        out.push(m);
    }
    Ok(Some((out, next)))
}

// Tests: messages read one by one, and filled (the main conversation must read only what it needs).
#[cfg(test)]
thread_local! {
    pub(crate) static READS: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

/// One message of the session without what goes with it.
fn bare_one(conn: &Connection, session_id: i64, id: i64) -> Result<Option<Message>, String> {
    #[cfg(test)]
    READS.with(|r| r.set((r.get().0 + 1, r.get().1)));
    conn.query_row(&format!("SELECT {MESSAGE_COLS} FROM messages m LEFT JOIN runs r ON r.id = m.run_id WHERE m.id = ?1 AND m.session_id = ?2"), [id, session_id], message_row).optional().map_err(err)
}

/// The path's messages without what goes with them.
pub(crate) fn bare_path(conn: &Connection, session_id: i64) -> Result<Vec<Message>, String> {
    let root: Option<Option<i64>> = conn.query_row("SELECT active_root_id FROM sessions WHERE id = ?1", [session_id], |r| r.get(0)).optional().map_err(err)?;
    let Some(root) = root else { return Err("找不到这个对话，可能已经被删除了".into()) };
    let one = |id: i64| bare_one(conn, session_id, id);
    // newest child of `parent` (NULL = roots): the fallback when a link is missing or broken
    let newest = |parent: Option<i64>| -> Result<Option<i64>, String> {
        conn.query_row(
            "SELECT id FROM messages WHERE session_id = ?1 AND parent_id IS ?2 ORDER BY created_at DESC, id DESC LIMIT 1",
            params![session_id, parent],
            |r| r.get(0),
        )
        .optional()
        .map_err(err)
    };
    let mut out: Vec<Message> = vec![];
    let mut seen = HashSet::new();
    let mut next = match root {
        Some(id) if one(id)?.is_some_and(|m| m.parent.is_none()) => Some(id),
        _ => newest(None)?,
    };
    while let Some(id) = next {
        if !seen.insert(id) {
            break; // a cycle: stop rather than loop
        }
        let Some(m) = one(id)? else { break };
        let parent = Some(m.id);
        next = match m.active_child {
            Some(c) if conn.query_row("SELECT 1 FROM messages WHERE id = ?1 AND parent_id = ?2", [c, m.id], |_| Ok(())).optional().map_err(err)?.is_some() => Some(c),
            _ => newest(parent)?,
        };
        out.push(m);
    }
    Ok(out)
}

/// What goes with each message: versions, files, lookups, cards…
fn fill(conn: &Connection, session_id: i64, out: &mut [Message]) -> Result<(), String> {
    #[cfg(test)]
    READS.with(|r| r.set((r.get().0, r.get().1 + out.len())));
    for m in out.iter_mut() {
        let list = siblings(conn, session_id, m.parent, &m.role)?;
        m.version_count = list.len().max(1) as i64;
        m.version_index = list.iter().position(|x| *x == m.id).map_or(1, |i| i as i64 + 1);
        if m.role == "user" {
            m.files = files::message_files(conn, m.id)?;
            m.edit_file = work::target_of(conn, m.id)?;
            if let Some(run) = m.run_id {
                m.page = data::page_of(conn, run)?;
                m.skills = skills_of(conn, run)?.iter().filter_map(|k| skills::skill(k)).map(|s| s.name.to_string()).collect();
            }
        } else if let Some(run) = m.run_id {
            m.notes = reading::notes_of(conn, run)?.into_iter().chain(super::yearly::notes_of(conn, run)?).map(|(label, content)| Note { label, content }).collect();
            m.atlas = super::atlas::preview(conn, run)?.map(|(label, content)| Note { label, content });
            m.memories = memory::used_of(conn, run)?;
            m.queries = data::lookups_of(conn, run)?;
            m.sources = cite::of_run(conn, run)?;
            m.card = act::card_of(conn, run)?;
            m.edit = work::edit_of(conn, run)?;
            m.asks = ask::of_run(conn, run)?;
            m.janitor = janitor::cards_of(conn, run)?;
            m.delegations = super::delegate::of_run(conn, run)?;
            (m.recalls, m.recall_note) = super::recall::of_run(conn, run)?;
        }
    }
    Ok(())
}

// ---------- writes ----------

#[derive(Debug, Clone)]
pub struct Begun {
    pub session_id: i64,
    pub run_id: i64,
    pub user_id: i64,
    pub reply_id: i64,
    /// What the model gets, before fitting into its window.
    pub request: Request,
}

/// What a question brings besides its text: attachments (stored copies) and passages retrieved for it.
#[derive(Debug, Clone, Default)]
pub struct Extras {
    pub attachments: Vec<i64>,
    pub passages: Vec<Passage>,
    /// Memories chosen for it (memory.rs).
    pub memories: Vec<UsedMemory>,
    /// The page it was asked on (the 小窗), and the page's own report.
    pub page: Option<(Query, String)>,
    /// Skills it asked for (keys, checked).
    pub skills: Vec<String>,
    /// 第一次见面 (2.0 P5): the prompt is no message of mine; the reply opens the conversation.
    pub greeting: bool,
    /// Joined from elsewhere (2.0 P7, a 委派's conclusion): the question is tagged so, unseen until looked at.
    pub tag: Option<String>,
    /// The window the reply will work in: a tidied conversation's recent text fits it (context.rs `recent_from`); None:
    /// tidy.rs's RAW as it is.
    pub window: Option<i64>,
}

/// The skills a run's question asked for.
fn skills_of(conn: &Connection, run: i64) -> Result<Vec<String>, String> {
    let raw: Option<String> = conn.query_row("SELECT skills FROM runs WHERE id = ?1", [run], |r| r.get(0)).optional().map_err(err)?.flatten();
    Ok(raw.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default())
}

/// Tests: a question in `session`, or in a new 子对话 (None).
#[cfg(test)]
pub fn begin_run(conn: &Connection, session: Option<i64>, prompt: &str, model: &str, model_name: &str) -> Result<Begun, String> {
    let session = match session {
        Some(s) => s,
        None => super::library::create(conn, NEW_TITLE, "", None)?,
    };
    begin_run_in(conn, session, &[prompt.to_string()], model, model_name, &Extras::default())
}

/// A turn of the path as the model gets it: a message joined from elsewhere says where from.
fn turn_of(conn: &Connection, m: &Message) -> Result<Turn, String> {
    let queries = if m.role == "assistant" { data::queries_of_message(conn, m.id)? } else { vec![] };
    let content = match &m.tag {
        Some(tag) => format!("【{tag}】\n{}", m.content),
        None => m.content.clone(),
    };
    Ok(Turn { id: m.id, role: m.role.clone(), content, state: m.state.clone(), queries, asks: m.asks.clone(), cards: janitor::in_history(&m.janitor) })
}

/// Saves `prompts` (one question, or a batch from the queue: several in a row, talk.rs) and an empty reply at the end
/// of the session's path in one step. The attachments go with the last one.
pub fn begin_run_in(conn: &Connection, session_id: i64, prompts: &[String], model: &str, model_name: &str, extras: &Extras) -> Result<Begun, String> {
    let prompts: Vec<&str> = prompts.iter().map(|p| p.trim()).filter(|p| !p.is_empty()).collect();
    if prompts.is_empty() {
        return Err("问题不能为空".into());
    }
    let tx = Tx::begin(conn)?;
    tx.query_row("SELECT id FROM sessions WHERE id = ?1", [session_id], |r| r.get::<_, i64>(0)).optional().map_err(err)?.ok_or("找不到这个对话，可能已经被删除了")?;
    ask::cancel_in_session(&tx, session_id)?;
    // the main conversation and a 子对话: only the recent text is history (2.0 P4, P6; tidy.rs), and only it is read
    let kind = super::talk::kind(&tx, session_id)?;
    let prompt = prompts.join("\n\n");
    let from = context::recent_from(&tx, session_id, &prompt, extras.window)?;
    let (shown, leaf) = path_from(&tx, session_id, from)?;
    let turns = shown.iter().map(|m| turn_of(&tx, m)).collect::<Result<Vec<_>, _>>()?;
    let mut request = context::request_at(&tx, session_id, &turns, &prompt, Some(from))?;
    // the main conversation's attachments go with their own question only (a 子对话's within its recent text, a temp one's
    // all keep going)
    let earlier: Vec<i64> = if kind == super::talk::MAIN { vec![] } else { shown.iter().filter(|m| m.role == "user").map(|m| m.id).collect() };
    request.sources = reading::sources(&tx, &earlier, &extras.attachments, &[], &extras.passages)?;

    tx.execute("INSERT INTO runs (session_id, model, model_name, state) VALUES (?1, ?2, ?3, 'running')", params![session_id, model, model_name]).map_err(err)?;
    let run_id = tx.last_insert_rowid();
    let mut leaf = leaf;
    let mut user_id = 0;
    for p in prompts.iter().filter(|_| !extras.greeting) {
        tx.execute("INSERT INTO messages (session_id, run_id, parent_id, role, content, state, tag, unseen) VALUES (?1, ?2, ?3, 'user', ?4, 'complete', ?5, ?6)", params![session_id, run_id, leaf, p, extras.tag, extras.tag.is_some()]).map_err(err)?;
        user_id = tx.last_insert_rowid();
        match leaf {
            Some(l) => tx.execute("UPDATE messages SET active_child_id = ?1 WHERE id = ?2", [user_id, l]),
            None => tx.execute("UPDATE sessions SET active_root_id = ?1 WHERE id = ?2", [user_id, session_id]),
        }
        .map_err(err)?;
        leaf = Some(user_id);
    }
    files::attach(&tx, user_id, &extras.attachments)?;
    reading::record_passages(&tx, run_id, &extras.passages)?;
    memory::record_used(&tx, run_id, &extras.memories)?;
    if let Some((q, report)) = &extras.page {
        data::save_page(&tx, run_id, report, q)?;
        request.page = Some(q.clone());
    }
    if !extras.skills.is_empty() {
        tx.execute("UPDATE runs SET skills = ?1 WHERE id = ?2", params![serde_json::to_string(&extras.skills).map_err(err)?, run_id]).map_err(err)?;
        request.skills = extras.skills.clone();
    }
    tx.execute("INSERT INTO messages (session_id, run_id, parent_id, role, state) VALUES (?1, ?2, ?3, 'assistant', 'streaming')", params![session_id, run_id, leaf]).map_err(err)?;
    let reply_id = tx.last_insert_rowid();
    match leaf {
        Some(l) => tx.execute("UPDATE messages SET active_child_id = ?1 WHERE id = ?2", [reply_id, l]),
        None => tx.execute("UPDATE sessions SET active_root_id = ?1 WHERE id = ?2", [reply_id, session_id]),
    }
    .map_err(err)?;
    tx.execute(&format!("UPDATE sessions SET updated_at = {NOW} WHERE id = ?1"), [session_id]).map_err(err)?;
    tx.commit()?;
    Ok(Begun { session_id, run_id, user_id, reply_id, request })
}

// ---------- versions ----------

/// Messages one step from the same parent with the same role, oldest first (the versions of `id`).
fn siblings(conn: &Connection, session_id: i64, parent: Option<i64>, role: &str) -> Result<Vec<i64>, String> {
    let mut st = conn.prepare("SELECT id FROM messages WHERE session_id = ?1 AND parent_id IS ?2 AND role = ?3 ORDER BY created_at, id").map_err(err)?;
    let rows = st.query_map(params![session_id, parent, role], |r| r.get(0)).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

#[derive(Debug, Clone)]
struct Node {
    id: i64,
    session_id: i64,
    parent: Option<i64>,
    role: String,
    content: String,
    state: String,
}

fn node(conn: &Connection, id: i64) -> Result<Node, String> {
    conn.query_row("SELECT id, session_id, parent_id, role, content, state FROM messages WHERE id = ?1", [id], |r| {
        Ok(Node { id: r.get(0)?, session_id: r.get(1)?, parent: r.get(2)?, role: r.get(3)?, content: r.get(4)?, state: r.get(5)? })
    })
    .optional()
    .map_err(err)?
    .ok_or_else(|| "找不到这条消息，可能已经被删除了".into())
}

/// Points every ancestor of `id` (and the session's root) at it, so this version and its own
/// remembered continuation are displayed.
pub fn show_path(conn: &Connection, id: i64) -> Result<(), String> {
    let tx = Tx::begin(conn)?;
    let mut cur = node(&tx, id)?;
    let session_id = cur.session_id;
    let mut seen = HashSet::new();
    loop {
        if !seen.insert(cur.id) {
            return Err("这个对话的消息链接坏了".into());
        }
        match cur.parent {
            None => {
                tx.execute("UPDATE sessions SET active_root_id = ?1 WHERE id = ?2", [cur.id, session_id]).map_err(err)?;
                break;
            }
            Some(p) => {
                tx.execute("UPDATE messages SET active_child_id = ?1 WHERE id = ?2 AND session_id = ?3", [cur.id, p, session_id]).map_err(err)?;
                cur = node(&tx, p)?;
            }
        }
    }
    tx.commit()
}

/// `delta` -1 / +1 among the message's versions; no wrapping. Returns the shown version.
pub fn switch_version(conn: &Connection, id: i64, delta: i64) -> Result<i64, String> {
    let n = node(conn, id)?;
    let list = siblings(conn, n.session_id, n.parent, &n.role)?;
    let i = list.iter().position(|x| *x == id).ok_or("找不到这条消息")? as i64;
    let Some(target) = usize::try_from(i + delta).ok().and_then(|j| list.get(j)) else { return Ok(id) };
    show_path(conn, *target)?;
    Ok(*target)
}

/// A new version: `edited` = a new sibling of a (finished) question plus its reply; otherwise a new
/// reply under the reply's question (regenerate / retry — the question is never duplicated).
/// The model only gets the question's ancestors: later messages of any branch never leak in.
/// The question's attachments come along; `passages` were retrieved for this run.
/// The main conversation (2.0 P3) has no versions: only its last question, and the old question or reply goes (what was
/// joined after it moves under the new reply).
#[cfg(test)]
pub fn begin_version(conn: &Connection, source: i64, edited: Option<&str>, model: &str, model_name: &str, passages: &[Passage], memories: &[UsedMemory]) -> Result<Begun, String> {
    begin_version_in(conn, source, edited, model, model_name, passages, memories, None)
}

/// `begin_version` with the window the reply will work in (`Extras::window`).
#[allow(clippy::too_many_arguments)]
pub fn begin_version_in(conn: &Connection, source: i64, edited: Option<&str>, model: &str, model_name: &str, passages: &[Passage], memories: &[UsedMemory], window: Option<i64>) -> Result<Begun, String> {
    let tx = Tx::begin(conn)?;
    let src = node(&tx, source)?;
    let main = super::talk::kind(&tx, src.session_id)? == super::talk::MAIN;
    let (question, prompt) = match edited {
        Some(text) => {
            if src.role != "user" || src.state != "complete" {
                return Err("只能修改自己的问题".into());
            }
            // a 委派's conclusion came back as a question (tagged): it isn't mine to change
            let tagged: bool = tx.query_row("SELECT tag IS NOT NULL FROM messages WHERE id = ?1", [src.id], |r| r.get(0)).map_err(err)?;
            if tagged {
                return Err("只能修改自己的问题".into());
            }
            let p = text.trim();
            if p.is_empty() {
                return Err("问题不能为空".into());
            }
            (None, p.to_string())
        }
        None => {
            if src.role != "assistant" || src.state == "streaming" {
                return Err("这条回复还在写，等它写完".into());
            }
            let q = src.parent.map(|p| node(&tx, p)).transpose()?.filter(|q| q.role == "user").ok_or("这条回复找不到它的问题")?;
            let p = q.content.clone();
            (Some(q), p)
        }
    };
    let asked = question.as_ref().map_or(src.id, |q| q.id);
    // the main conversation: its last question only (edited: the last of mine; regenerated: the last one asked, a 委派's
    // conclusion too)
    if main {
        let last = if edited.is_some() { super::talk::last_question(&tx, src.session_id)? } else { super::talk::last_asked(&tx, src.session_id)? };
        if last != Some(asked) {
            return Err("主对话里只能动最后一问".into());
        }
    }
    let from = context::recent_from(&tx, src.session_id, &prompt, window)?;
    // the question's ancestors from `from` on, oldest first: the main conversation's path up to it (only the recent part
    // read), any other's walked up from it
    let fast = if main {
        let (shown, _) = bare_tail(&tx, src.session_id, from)?;
        shown.iter().position(|m| m.id == asked).map(|i| shown[..i].iter().map(|m| Node { id: m.id, session_id: src.session_id, parent: m.parent, role: m.role.clone(), content: m.content.clone(), state: m.state.clone() }).collect::<Vec<_>>())
    } else {
        None
    };
    let chain = match fast {
        Some(chain) => chain,
        None => {
            let mut chain = vec![];
            let mut seen = HashSet::new();
            let mut up = match &question {
                Some(q) => q.parent,
                None => src.parent,
            };
            while let Some(id) = up {
                if !seen.insert(id) {
                    return Err("这个对话的消息链接坏了".into());
                }
                let n = node(&tx, id)?;
                up = n.parent;
                chain.push(n);
            }
            chain.reverse();
            chain.retain(|m| m.id >= from);
            chain
        }
    };
    let earlier: Vec<i64> = if main { vec![] } else { chain.iter().filter(|m| m.role == "user").map(|m| m.id).collect() };
    let mut turns = vec![];
    for m in chain {
        let queries = if m.role == "assistant" { data::queries_of_message(&tx, m.id)? } else { vec![] };
        let asks = if m.role == "assistant" { ask::of_message(&tx, m.id)? } else { vec![] };
        let cards = if m.role == "assistant" { janitor::in_history(&janitor::of_message(&tx, m.id)?) } else { String::new() };
        turns.push(Turn { id: m.id, role: m.role, content: m.content, state: m.state, queries, asks, cards });
    }
    ask::cancel_in_session(&tx, src.session_id)?;
    let mut request = context::request_at(&tx, src.session_id, &turns, &prompt, Some(from))?;
    let attachments: Vec<i64> = files::attachments_of(&tx, asked)?.into_iter().map(|f| f.id).collect();
    request.sources = reading::sources(&tx, &earlier, &attachments, &[], passages)?;

    let session_id = src.session_id;
    tx.execute("INSERT INTO runs (session_id, model, model_name, state) VALUES (?1, ?2, ?3, 'running')", params![session_id, model, model_name]).map_err(err)?;
    let run_id = tx.last_insert_rowid();
    let user_id = match &question {
        Some(q) => q.id,
        None => {
            tx.execute("INSERT INTO messages (session_id, run_id, parent_id, role, content, state) VALUES (?1, ?2, ?3, 'user', ?4, 'complete')", params![session_id, run_id, src.parent, prompt])
                .map_err(err)?;
            let id = tx.last_insert_rowid();
            files::attach(&tx, id, &attachments)?;
            if let Some(t) = work::target_of(&tx, asked)? {
                work::record_target(&tx, id, &t)?;
            }
            id
        }
    };
    request.edit = work::target_of(&tx, asked)?;
    reading::record_passages(&tx, run_id, passages)?;
    memory::record_used(&tx, run_id, memories)?;
    // the question keeps the page it was asked on (an edit's copy shows on the new question)
    let asked_run: Option<i64> = tx.query_row("SELECT run_id FROM messages WHERE id = ?1", [asked], |r| r.get(0)).map_err(err)?;
    if let Some(from) = asked_run.filter(|r| *r != run_id) {
        request.page = data::copy_page(&tx, from, run_id)?;
        request.skills = skills_of(&tx, from)?;
        if !request.skills.is_empty() {
            tx.execute("UPDATE runs SET skills = (SELECT skills FROM runs WHERE id = ?1) WHERE id = ?2", [from, run_id]).map_err(err)?;
        }
    }
    tx.execute("INSERT INTO messages (session_id, run_id, parent_id, role, state) VALUES (?1, ?2, ?3, 'assistant', 'streaming')", params![session_id, run_id, user_id]).map_err(err)?;
    let reply_id = tx.last_insert_rowid();
    show_path(&tx, reply_id)?;
    tx.execute(&format!("UPDATE sessions SET updated_at = {NOW} WHERE id = ?1"), [session_id]).map_err(err)?;
    if main {
        retire(&tx, src.id, reply_id)?;
    }
    tx.commit()?;
    Ok(Begun { session_id, run_id, user_id, reply_id, request })
}

/// The main conversation's old question or reply, once its new version is begun: what was joined after it (a 定时
/// result) moves under `reply`, then it goes (an old question with its replies). The 记忆本's history keeps pointing at
/// it (an undoable step wrote that row: changing it would block ⌘Z) and is led on to `reply` (memory.rs `replaced`).
fn retire(conn: &Connection, old: i64, reply: i64) -> Result<(), String> {
    let ends: Vec<i64> = match node(conn, old)?.role.as_str() {
        "assistant" => vec![old],
        _ => {
            let mut st = conn.prepare("SELECT id FROM messages WHERE parent_id = ?1").map_err(err)?;
            let rows = st.query_map([old], |r| r.get(0)).map_err(err)?;
            rows.collect::<Result<_, _>>().map_err(err)?
        }
    };
    for e in &ends {
        conn.execute("UPDATE messages SET parent_id = ?1 WHERE parent_id = ?2 AND id <> ?1", [reply, *e]).map_err(err)?;
    }
    // the 记忆本's history that pointed at the reply going now leads to the new one (「跳到那句话」)
    let mut gone = ends;
    gone.push(old);
    memory::replaced(conn, &gone, reply)?;
    conn.execute("DELETE FROM messages WHERE id = ?1", [old]).map(|_| ()).map_err(err)
}

pub fn checkpoint(conn: &Connection, reply_id: i64, content: &str, reasoning: &str) -> Result<(), String> {
    conn.execute("UPDATE messages SET content = ?1, reasoning = ?2 WHERE id = ?3 AND state = 'streaming'", params![content, reasoning, reply_id]).map(|_| ()).map_err(err)
}

#[derive(Debug, Clone, Default)]
pub struct Outcome {
    pub content: String,
    pub reasoning: String,
    pub reasoning_ms: Option<i64>,
    /// completed | failed | cancelled | interrupted
    pub state: &'static str,
    pub error: Option<String>,
    pub usage: Option<(i64, i64)>,
    pub window: Option<i64>,
}

pub fn finish(conn: &Connection, run_id: i64, reply_id: i64, o: &Outcome) -> Result<(), String> {
    let tx = Tx::begin(conn)?;
    let msg_state = if o.state == "completed" { "complete" } else { o.state };
    tx.execute(
        "UPDATE messages SET content = ?1, reasoning = ?2, reasoning_ms = ?3, state = ?4 WHERE id = ?5",
        params![o.content, o.reasoning, o.reasoning_ms, msg_state, reply_id],
    )
    .map_err(err)?;
    tx.execute(
        &format!("UPDATE runs SET state = ?1, error = ?2, ended_at = {NOW}, prompt_tokens = ?3, completion_tokens = ?4, context_window = ?5 WHERE id = ?6 AND state = 'running'"),
        params![o.state, o.error, o.usage.map(|u| u.0), o.usage.map(|u| u.1), o.window, run_id],
    )
    .map_err(err)?;
    tx.commit()
}

// ---------- the running reply ----------

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum StreamEvent {
    Reasoning { text: String },
    Content { text: String },
    /// Reading material in segments: the n-th of `total` steps.
    Reading { current: usize, total: usize, label: String },
    /// A segment's notes so far (replaces earlier text for the same label).
    Note { label: String, content: String },
    /// One lookup in Pomelo, done.
    Query(Query),
    /// The reply's numbered sources so far (all of them).
    Sources { list: Vec<cite::Source> },
    /// The reply's confirmation card, after each proposal.
    Card { card: act::Card },
    /// An earlier reply's pending card, after one of its items was changed (`replace`).
    EarlierCard { card: act::Card },
    /// 改文件: the changes the reply proposes.
    Edit { edit: work::FileEdit },
    /// ASK: a card of questions, then again once answered.
    Ask { ask: ask::Ask },
    /// DevJanitor: the reply's cards so far, after each proposal.
    Janitor { cards: Vec<janitor::Card> },
    /// 委派 (2.0 P7): the reply's 委派卡 so far, after each one.
    Delegations { list: Vec<super::delegate::Delegation> },
    /// Waiting for the local model (it is answering something else) / its turn now.
    Queued { on: bool },
    /// The main conversation: what the question recalled from long ago (recall.rs), or why nothing was.
    Recalled { list: Vec<super::recall::Recalled>, note: Option<String>, memories: Vec<UsedMemory> },
    #[serde(rename_all = "camelCase")]
    Done { state: String, error: Option<String>, reasoning_ms: Option<i64> },
}

#[derive(Default)]
struct Buf {
    content: String,
    reasoning: String,
    reasoning_started: Option<Instant>,
    reasoning_ms: Option<i64>,
    usage: Option<(i64, i64)>,
    /// Tokens used while reading in segments, added to the reply's.
    extra: (i64, i64),
    window: Option<i64>,
}

impl Buf {
    fn close_reasoning(&mut self) {
        if let (Some(t), None) = (self.reasoning_started, self.reasoning_ms) {
            self.reasoning_ms = Some(t.elapsed().as_millis() as i64);
        }
    }
}

pub struct Shared {
    run_id: i64,
    reply_id: i64,
    session_id: i64,
    /// The main conversation: its mood line comes off, then the queue goes (talk.rs).
    main: bool,
    buf: Mutex<Buf>,
    /// Saved and over (finished, failed, 停止): also what ends an engine call still running (skills/enginekit.rs).
    done: Arc<AtomicBool>,
    channel: Channel<StreamEvent>,
    /// Reading in segments now (also in the status: a page that lost the stream still shows it).
    reading: Mutex<Option<Reading>>,
    /// Waiting for the local model's turn (also in the status).
    queued: AtomicBool,
    /// ASK: waiting for my answer (also in the status).
    ask: ask::Gate,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reading {
    pub current: usize,
    pub total: usize,
    pub label: String,
}

/// What holds the slot: a reply or a summary.
pub enum Job {
    Reply(Arc<Shared>),
    Summary(Arc<SummaryJob>),
}

struct Active {
    run_id: i64,
    session_id: i64,
    /// "local:<key>" | "cloud:<id>"
    model: String,
    job: Job,
    task: Option<tauri::async_runtime::JoinHandle<()>>,
}

/// A reply or summary being written (the status: what the pages show and can stop).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveRun {
    pub run: i64,
    pub session: i64,
    /// reply | summary
    pub kind: &'static str,
    pub model: String,
    /// Reading material in segments: where it is.
    pub reading: Option<Reading>,
    /// Waiting for the local model.
    pub queued: bool,
    /// ASK: waiting for my answer.
    pub asking: bool,
}

/// Model work being written: one slot per conversation (a reply or a summary).
#[derive(Default)]
pub struct Runs {
    active: Mutex<Vec<Active>>,
}

impl Runs {
    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Active>> {
        self.active.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Anything at all being written.
    pub fn busy(&self) -> bool {
        !self.lock().is_empty()
    }
    /// The conversation's slot is taken.
    pub fn busy_in(&self, session_id: i64) -> bool {
        self.lock().iter().any(|a| a.session_id == session_id)
    }
    /// Some run uses `model` ("cloud:<id>"), or with "local", any local model.
    pub fn using(&self, model: &str) -> bool {
        self.lock().iter().any(|a| if model == "local" { a.model.starts_with("local:") } else { a.model == model })
    }
    pub fn holds(&self, run_id: i64) -> bool {
        self.lock().iter().any(|a| a.run_id == run_id)
    }
    /// What is being written in `session`.
    pub fn run_in(&self, session_id: i64) -> Option<i64> {
        self.lock().iter().find(|a| a.session_id == session_id).map(|a| a.run_id)
    }
    pub fn list(&self) -> Vec<ActiveRun> {
        self.lock()
            .iter()
            .map(|a| {
                let (kind, reading, queued, asking) = match &a.job {
                    Job::Reply(s) => ("reply", s.reading.lock().unwrap_or_else(|e| e.into_inner()).clone(), s.queued.load(Ordering::SeqCst), s.ask.waiting()),
                    Job::Summary(_) => ("summary", None, false, false),
                };
                ActiveRun { run: a.run_id, session: a.session_id, kind, model: a.model.clone(), reading, queued, asking }
            })
            .collect()
    }
    pub fn occupy(&self, run_id: i64, session_id: i64, model: &str, job: Job) {
        self.lock().push(Active { run_id, session_id, model: model.to_string(), job, task: None });
    }
    pub fn attach(&self, run_id: i64, task: tauri::async_runtime::JoinHandle<()>) {
        if let Some(a) = self.lock().iter_mut().find(|a| a.run_id == run_id) {
            a.task = Some(task);
        }
    }
    /// Frees `run_id`'s slot if it still holds one.
    pub fn release(&self, run_id: i64) {
        self.lock().retain(|a| a.run_id != run_id);
    }
    /// ASK: my answer, to the reply waiting for it; that reply, if one was.
    fn answer(&self, run_id: i64, ask_id: i64, text: String) -> Option<Arc<Shared>> {
        match self.lock().iter().find(|a| a.run_id == run_id).map(|a| &a.job) {
            Some(Job::Reply(s)) if s.ask.answer(ask_id, text) => Some(s.clone()),
            _ => None,
        }
    }
    fn take(&self, run_id: i64) -> Option<Active> {
        let mut g = self.lock();
        let i = g.iter().position(|a| a.run_id == run_id)?;
        Some(g.remove(i))
    }
    fn take_all(&self) -> Vec<Active> {
        std::mem::take(&mut *self.lock())
    }
}

/// Ends whatever holds the slot (stop / quit).
fn end_active(app: &AppHandle, a: Active, state: &'static str) {
    if let Some(t) = &a.task {
        t.abort();
    }
    match &a.job {
        Job::Reply(shared) => finalize(app, shared, state, None),
        Job::Summary(job) => context::end(app, job, state, None, 0, None),
    }
}

/// 插话 (talk.rs): the reply being written in `session` stops, kept and marked interrupted; its open card goes.
pub(crate) fn interrupt(app: &AppHandle, session: i64) {
    let st = app.state::<AppState>();
    let run = st.youzi.runs.run_in(session);
    if let Some(a) = run.and_then(|r| st.youzi.runs.take(r)) {
        let run = a.run_id;
        end_active(app, a, "interrupted");
        let _ = st.youzi.with_db(|c| ask::cancel_run(c, run));
    }
}

/// Saves the outcome once, tells the page, frees the slot. The main conversation's reply loses its mood line, then
/// the queue may go (talk.rs).
fn finalize(app: &AppHandle, shared: &Shared, state: &'static str, error: Option<String>) {
    if shared.done.swap(true, Ordering::SeqCst) {
        return;
    }
    let st = app.state::<AppState>();
    let mut mood = None;
    let outcome = {
        let mut b = shared.buf.lock().unwrap_or_else(|e| e.into_inner());
        b.close_reasoning();
        let usage = match (b.usage, b.extra) {
            (u, (0, 0)) => u,
            (Some((p, k)), (ep, ek)) => Some((p + ep, k + ek)),
            (None, e) => Some(e),
        };
        let content = if shared.main {
            let (text, m) = super::talk::split_mood(&b.content);
            mood = m;
            text
        } else {
            b.content.clone()
        };
        Outcome { content, reasoning: b.reasoning.clone(), reasoning_ms: b.reasoning_ms, state, error, usage, window: b.window }
    };
    let saved = st.youzi.with_db(|c| {
        finish(c, shared.run_id, shared.reply_id, &outcome)?;
        if mood.is_some() {
            super::talk::set_mood(c, shared.reply_id, mood)?;
        }
        Ok(())
    });
    // quitting leaves its card open (answered later, it goes as a new message)
    if state != "interrupted" {
        let _ = st.youzi.with_db(|c| ask::cancel_run(c, shared.run_id));
    }
    let error = match (&saved, outcome.error.clone()) {
        (Err(e), None) => Some(format!("回复没能保存：{e}")),
        (_, e) => e,
    };
    // the slot is free before the page hears it ended (it may send the queue at once)
    st.youzi.runs.release(shared.run_id);
    let _ = shared.channel.send(StreamEvent::Done { state: state.into(), error, reasoning_ms: outcome.reasoning_ms });
    st.youzi.changed();
    if shared.main && state != "interrupted" {
        super::talk::after_reply(app, shared.session_id);
    } else if state != "interrupted" {
        // a 定时 result waiting for this 子对话's reply joins now (talk.rs)
        super::talk::flush_joins(app);
    }
}

/// The messages for the reply and its cap: the question with its material when that fits;
/// otherwise, with 读文件 offered (`reads_files`), the files' outline and the segments picked for the
/// question (the material sent: the last value); else notes from reading the material in segments.
async fn compose(app: &AppHandle, shared: &Shared, route: &Route, request: &Request, window: i64, reads_files: bool) -> Result<(Vec<provider::Msg>, i64, bool, Option<Vec<reading::Source>>), String> {
    let counter = Counter::for_target(&route.target);
    let sizes = Sizes::of(request, &counter).await;
    let plain = context::fit(request, &sizes, window)?; // the question itself must fit
    if request.sources.is_empty() {
        return Ok((plain.0, plain.1, false, None));
    }
    // images go to cloud models only; the text says which (a local model tells the user it can't see them)
    let vision = route.model.starts_with("cloud:");
    let sources: Vec<reading::Source> = request
        .sources
        .iter()
        .cloned()
        .map(|mut s| {
            if s.kind == reading::Kind::Image {
                s.content = (if vision { IMAGE_SENT } else { IMAGE_NOT_SEEN }).into();
            }
            s
        })
        .collect();
    let mut images = if vision { load_images(app, &sources).await? } else { vec![] };
    let mut sources = sources;
    if vision {
        with_pages(app, &mut sources, &mut images).await;
    }
    let image_cost = images.len() as i64 * IMAGE_TOKENS;
    let attach = |mut msgs: Vec<Msg>| {
        if let Some(m) = msgs.iter_mut().rev().find(|m| m.role == "user") {
            m.images = images.clone();
        }
        msgs
    };
    let with = |prompt: i64| Sizes { prompt: prompt + image_cost, ..sizes.clone() };
    let full = reading::prompt(&request.prompt, &sources);
    if let Some(sel) = context::select(&with(counter.count(&full).await), window) {
        return Ok((attach(request.messages_with(sel.dropped, &full)), sel.max_tokens, false, None));
    }
    // 读文件: the outline and the picked segments (smaller until they fit), the rest read with the tool
    if reads_files && sources.iter().any(|s| matches!(s.kind, reading::Kind::Attachment | reading::Kind::ProjectFile)) {
        let st = app.state::<AppState>();
        let kept: Vec<reading::Source> = sources.iter().filter(|s| !matches!(s.kind, reading::Kind::Attachment | reading::Kind::ProjectFile)).cloned().collect();
        let mut budget = window / 2;
        while budget >= 400 {
            let (directory, picked) = st.youzi.with_db(|c| skills::files::excerpts(c, &request.prompt, &sources, budget))?;
            let mut sent = kept.clone();
            sent.extend(picked);
            let prompt = reading::prompt(&skills::files::long_prompt(&request.prompt, &directory), &sent);
            if let Some(sel) = context::select(&with(counter.count(&prompt).await), window) {
                return Ok((attach(request.messages_with(sel.dropped, &prompt)), sel.max_tokens, false, Some(sent)));
            }
            budget /= 2;
        }
    }
    let (pictures, sources): (Vec<reading::Source>, Vec<reading::Source>) = sources.into_iter().partition(|s| s.kind == reading::Kind::Image);
    let pictures = if pictures.is_empty() { String::new() } else { format!("\n\n{}", reading::prompt("", &pictures).trim()) };
    let st = app.state::<AppState>();
    st.youzi.with_db(|c| c.execute("UPDATE runs SET kind = 'reading' WHERE id = ?1 AND state = 'running'", [shared.run_id]).map(|_| ()).map_err(err))?;
    let artifacts_of = |label: &str, content: &str| {
        let _ = shared.channel.send(StreamEvent::Note { label: label.to_string(), content: content.to_string() });
    };
    let reader = Reader {
        target: &route.target,
        counter: &counter,
        window,
        instructions: &request.system,
        progress: &|current, total, label: String| {
            *shared.reading.lock().unwrap_or_else(|e| e.into_inner()) = Some(Reading { current, total, label: label.clone() });
            let _ = shared.channel.send(StreamEvent::Reading { current, total, label });
        },
        note: &|artifact, ordinal, label, content| {
            if artifact > 0 {
                let _ = app.state::<AppState>().youzi.with_db(|c| reading::save_note(c, shared.run_id, artifact, ordinal, content));
            }
            artifacts_of(label, content);
        },
        usage: Default::default(),
        thinking: request.thinking,
        tasks: st.youzi.with_db(|c| Ok(reading::tasks(c)))?,
    };
    let kinds = reading::kinds(&sources);
    let earlier = reading::earlier_names(&sources);
    let mut material = reader.read(&request.prompt, &sources).await?;
    let picked = loop {
        let notes = material.join("\n\n");
        let prompt = format!("{}{pictures}", reading::notes_prompt(&request.prompt, &notes, &kinds, &earlier));
        if let Some(sel) = context::select(&with(counter.count(&prompt).await), window) {
            break (attach(request.messages_with(sel.dropped, &prompt)), sel.max_tokens);
        }
        let before = counter.count(&notes).await;
        material = reader.compress(&request.prompt, &material).await?;
        if counter.count(&material.join("\n\n")).await >= before {
            return Err("阅读要点仍太长，无法放进当前上下文。已读要点已保存，请缩短问题或指令，或切换上下文更大的模型后重试。".into());
        }
    };
    let used = *reader.usage.lock().unwrap_or_else(|e| e.into_inner());
    shared.buf.lock().unwrap_or_else(|e| e.into_inner()).extra = used;
    *shared.reading.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let _ = shared.channel.send(StreamEvent::Reading { current: 0, total: 0, label: String::new() });
    Ok((picked.0, picked.1, true, None))
}

/// 知识库 passages of a PDF bring their page (knowledge.rs `plan_shots`), numbered after the question's own images.
async fn with_pages(app: &AppHandle, sources: &mut [reading::Source], images: &mut Vec<Image>) {
    let kb: Vec<(usize, (i64, String, String))> =
        sources.iter().enumerate().filter_map(|(i, s)| s.kb.as_ref().filter(|_| s.kind == reading::Kind::Knowledge).map(|k| (i, (k.source, k.path.clone(), s.label.clone())))).collect();
    if kb.is_empty() {
        return;
    }
    let (marks, pages) = knowledge::page_images(app, kb.iter().map(|(_, p)| p.clone()).collect(), knowledge::MAX_PAGE_IMAGES).await;
    let base = images.len();
    for ((i, _), m) in kb.iter().zip(marks) {
        if let Some(k) = m {
            sources[*i].content.push_str(&page_note(base + k + 1));
        }
    }
    images.extend(pages);
}

/// What a passage says when its page goes along (the `n`th image of the message).
fn page_note(n: usize) -> String {
    format!("
（这一页的页图随这条消息附上：第 {n} 张图）")
}

const IMAGE_SENT: &str = "（图片随这条消息附上）";
const IMAGE_NOT_SEEN: &str = "（现在用的是本地模型，看不了图片：只知道附了这张图，看不到内容。请在回答开头说明这一点，并提醒换成云端模型再问。）";
/// What an image takes in the window (a 1568-px image is about this many tokens).
const IMAGE_TOKENS: i64 = 1600;
/// Images sent with one question at most (the latest).
const MAX_IMAGES: usize = 8;

/// The question's images as sent (shrunk; the latest `MAX_IMAGES`).
async fn load_images(app: &AppHandle, sources: &[reading::Source]) -> Result<Vec<provider::Image>, String> {
    let st = app.state::<AppState>();
    let dir = st.youzi.files_dir().to_path_buf();
    let ids: Vec<i64> = sources.iter().filter(|s| s.kind == reading::Kind::Image).map(|s| s.artifact).collect();
    let skip = ids.len().saturating_sub(MAX_IMAGES);
    let mut found = vec![];
    for id in &ids[skip..] {
        let (path, media) = st.youzi.with_db(|c| Ok((files::path_of(c, &dir, *id)?, files::media_of(c, *id)?)))?;
        found.push((path, media));
    }
    let tmp = std::env::temp_dir().join("pomelo-youzi-images");
    tauri::async_runtime::spawn_blocking(move || {
        found.iter().map(|(p, m)| super::office::image_for_model(p, m, &tmp).map(|(media_type, data)| provider::Image { media_type, data })).collect::<Result<Vec<_>, String>>()
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Big tables the question carries (attachments and project files): (artifact, name).
fn big_tables(conn: &Connection, sources: &[reading::Source]) -> Vec<(i64, String)> {
    let mut out: Vec<(i64, String)> = vec![];
    for s in sources.iter().filter(|s| matches!(s.kind, reading::Kind::Attachment | reading::Kind::ProjectFile)) {
        if out.iter().any(|t| t.0 == s.artifact) {
            continue;
        }
        if let Ok(Some(f)) = files::info(conn, s.artifact) {
            if f.row_count.unwrap_or(0) > super::office::BIG_ROWS as i64 {
                out.push((f.id, f.name));
            }
        }
    }
    out
}

/// pomelo_table: rows of one of the question's big tables (read again from its stored copy).
fn table_lookup(app: &AppHandle, tables: &[(i64, String)], arguments: &str, budget: i64) -> data::Answer {
    let args: serde_json::Value = serde_json::from_str(arguments).unwrap_or_default();
    let want = args["file"].as_str().unwrap_or("").trim().to_string();
    let pick = tables.iter().find(|(_, n)| !want.is_empty() && (*n == want || n.contains(&want) || want.contains(n.as_str()))).or(if tables.len() == 1 { tables.first() } else { None });
    let failed = |label: String, e: String| data::Answer { module: None, label, state: "failed", text: format!("没查成：{e}"), records: vec![] };
    let Some((id, name)) = pick else {
        return failed("查表 · 没有这个文件".into(), format!("要用 file 说是哪个表格（有：{}）", tables.iter().map(|t| t.1.as_str()).collect::<Vec<_>>().join("、")));
    };
    let st = app.state::<AppState>();
    let dir = st.youzi.files_dir().to_path_buf();
    let result = st.youzi.with_db(|c| files::path_of(c, &dir, *id)).and_then(|p| {
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        super::office::read_table(&p, &ext)
    });
    match result.and_then(|sheets| super::office::table_query(&sheets, &args)) {
        Ok(text) => {
            let mut lines: Vec<&str> = text.lines().collect();
            while lines.len() > 3 && context::estimate(&lines.join("\n")) > budget.min(data::MAX_RESULT) {
                lines.pop();
            }
            let cut = if lines.len() < text.lines().count() { "\n……后面的行放不下了，可以缩小范围再查" } else { "" };
            data::Answer { module: None, label: format!("查表 · {name}"), state: "ok", text: format!("{}{cut}", lines.join("\n")), records: vec![] }
        }
        Err(e) => failed(format!("查表 · {name} · 没查成"), e),
    }
}

/// What this answer may look up in Pomelo; None = nothing to offer (every module hidden…).
pub(crate) struct Lookup {
    access: data::Access,
    today: String,
    /// The writing part of the system message (act/; empty: nothing may be written).
    writing: String,
    /// The skills part (skills/), and whether recommendations get checked.
    skilled: String,
    verify: bool,
    /// The tools of the skills the question asked for.
    forced: Vec<String>,
    tools: Vec<serde_json::Value>,
    /// Tokens the definitions take.
    cost: i64,
    /// 读文件 is offered: long material goes as an outline and excerpts (skills/files.rs).
    reads_files: bool,
    /// DevJanitor's conversation: its own tools, no Pomelo data.
    own: bool,
}

impl Lookup {
    /// The lookup part of the system message.
    pub(crate) fn instructions(&self) -> String {
        let data = if self.own { String::new() } else { data::instructions(&self.today, &self.access, self.verify) };
        [data, self.writing.clone(), self.skilled.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n")
    }
    /// The tools offered (their names) and the tokens their definitions take.
    pub(crate) fn definitions(&self) -> (Vec<String>, i64) {
        (self.tools.iter().filter_map(|t| t["function"]["name"].as_str().map(String::from)).collect(), self.cost)
    }
    /// Room kept in the window: the definitions and the results.
    pub(crate) fn kept(&self, window: i64) -> i64 {
        self.cost + context::reserve(window)
    }
}

/// Template tokens around the tool definitions.
const TOOLS_OVERHEAD: i64 = 64;
/// Below this the next request must answer (no more lookups).
const MIN_ROOM: i64 = 256;

/// Who may be read this time, and today (None: the databases couldn't say — then nothing is read).
pub(crate) fn access_for(app: &AppHandle, route: &Route) -> Option<(data::Access, String)> {
    let st = app.state::<AppState>();
    let (hidden, today, made) = st.with_db(|c| Ok((data::hidden(c), crate::modules::todo::today(c)?, data::made(c)))).ok()?;
    let keys: Vec<String> = made.iter().map(|m| m.key.clone()).collect();
    let mut allowed = st.youzi.with_db(|c| Ok(data::cloud_allowed(c, &keys))).ok()?;
    // Seeker and Rater go to the cloud only when Seeker allows it
    if st.youzi.with_db(|c| super::assistants::seeker::cloud_allowed(c)).unwrap_or(false) {
        allowed.push(data::SEEKER.into());
    }
    Some((data::Access { hidden, cloud: route.model.starts_with("cloud:"), cloud_allowed: allowed, made }, today))
}

/// What this reply is offered (tools/), with the definitions' cost; None = nothing to offer.
pub(crate) async fn lookup_plan(app: &AppHandle, access: data::Access, today: String, counter: &Counter, scene: tools::Scene, situation: &tools::Situation) -> Option<Lookup> {
    let st = app.state::<AppState>();
    let mut plan = st.youzi.with_db(|y| Ok(tools::offer(y, st.youzi.env(), &access, scene, situation))).ok().flatten()?;
    let _ = st.with_db(|p| Ok(tools::with_writing(&mut plan, p, &access, &today, scene, situation)));
    let cost = counter.count(&serde_json::to_string(&plan.tools).unwrap_or_default()).await + TOOLS_OVERHEAD;
    let tools::Plan { tools, writing, skilled, verify, forced, reads_files, own } = plan;
    Some(Lookup { access, today, writing, skilled, verify, forced, tools, cost, reads_files, own })
}

/// A session's tool groups (a 子对话's ticks; None: whatever its scene gets) and the 记忆本's groups when it writes it
/// (the main conversation; a 子对话 with 写记忆).
pub(crate) fn session_tools(c: &Connection, session: i64) -> Result<(Option<Vec<tools::Group>>, Option<Vec<String>>), String> {
    let kind = super::talk::kind(c, session)?;
    let memo = || -> Result<Option<Vec<String>>, String> { Ok(Some(memory::groups(c)?.into_iter().map(|g| g.name).collect())) };
    match kind.as_str() {
        super::talk::MAIN => Ok((None, memo()?)),
        super::talk::SIDE => {
            let setup = super::library::setup(c, session)?;
            Ok((Some(setup.groups()), if setup.memo_write { memo()? } else { None }))
        }
        _ => Ok((None, None)),
    }
}

/// A 临时会话 (the 小窗, 速记's 问柚子): no 委派 (its conclusion joins the main conversation, so only that one delegates).
pub(crate) fn is_temp(c: &Connection, session: i64) -> bool {
    super::talk::kind(c, session).is_ok_and(|k| k == super::talk::TEMP)
}

/// Nobody may be there to answer — 备份's automatic look, a 委派's own conversation (2.0 P7) — so no 问我.
pub(crate) fn unattended(prompt: &str, delegated: bool) -> bool {
    delegated || prompt.starts_with(super::assistants::janitor::backup::look::MARK)
}

/// The PDF 工具箱 for this question: a 知识库, or a PDF among its files; not a 定时任务's (read only, no files of its
/// own), but Worker's (read only too: the PDFs it was handed).
pub(crate) fn offers_pdf(read_only: bool, worker: bool, kb: bool, materials: &[skills::files::Material]) -> bool {
    (!read_only || worker) && (kb || materials.iter().any(|m| skills::files::ext_of(&m.name) == "pdf"))
}

/// What a draft's next question would be offered, as sending will put it together (context.rs measures with it): the
/// conversation's scene, 知识库 and groups; the draft's own files aren't known yet.
pub(crate) fn draft_situation(app: &AppHandle, session_id: i64, cloud: bool) -> (tools::Scene, tools::Situation) {
    let st = app.state::<AppState>();
    let (scene, kb, (groups, memo_groups), temp) = st
        .youzi
        .with_db(|c| {
            let scene = if janitor::is_chat(c, session_id)? { tools::Scene::Janitor } else if record::is_record(c, session_id)? { tools::Scene::Record } else { tools::Scene::Chat };
            Ok((scene, knowledge::tool_scope(c, session_id, cloud).ok().flatten(), session_tools(c, session_id).unwrap_or((None, None)), is_temp(c, session_id)))
        })
        .unwrap_or((tools::Scene::Chat, None, (None, None), false));
    let text = kb.is_some() && st.youzi.with_db(|c| st.search.with_db(|s| Ok(!skills::toolbox::editable(c, Some(s), &[], None, kb.as_ref(), false).is_empty()))).unwrap_or(false);
    let ctx = skills::Ctx { files: false, kb: kb.is_some(), text, scheduled: false, pdf: kb.is_some() };
    (scene, tools::Situation { ctx, groups, memo_groups, temp, ..Default::default() })
}

/// What one request streamed besides the shared buffer.
#[derive(Default)]
struct Round {
    calls: Vec<ToolCall>,
    content: String,
    reasoning: String,
    /// OpenRouter's reasoning blocks (go back with the calls).
    details: Vec<serde_json::Value>,
}

/// Streams one request into the reply (later rounds continue after a blank line).
async fn stream_round(app: &AppHandle, shared: &Shared, target: &Target, messages: Vec<Msg>, opts: Options, last: &mut Instant) -> (Result<(), String>, Round) {
    let mut r = Round::default();
    let on = |e: Event| {
        let mut b = shared.buf.lock().unwrap_or_else(|e| e.into_inner());
        match e {
            Event::Reasoning(t) => {
                b.reasoning_started.get_or_insert_with(Instant::now);
                if r.reasoning.is_empty() && !b.reasoning.is_empty() {
                    b.reasoning.push_str("\n\n");
                    let _ = shared.channel.send(StreamEvent::Reasoning { text: "\n\n".into() });
                }
                r.reasoning.push_str(&t);
                b.reasoning.push_str(&t);
                let _ = shared.channel.send(StreamEvent::Reasoning { text: t });
            }
            Event::Content(t) => {
                b.close_reasoning();
                if r.content.is_empty() && !b.content.is_empty() {
                    b.content.push_str("\n\n");
                    let _ = shared.channel.send(StreamEvent::Content { text: "\n\n".into() });
                }
                r.content.push_str(&t);
                b.content.push_str(&t);
                let _ = shared.channel.send(StreamEvent::Content { text: t });
            }
            Event::ToolCalls(c) => r.calls = c,
            Event::ReasoningDetails(d) => r.details = d,
            Event::Usage { prompt, completion, .. } => b.usage = Some((prompt, completion)),
            Event::Finished(_) => {}
            Event::Queued(on) => {
                shared.queued.store(on, Ordering::SeqCst);
                let _ = shared.channel.send(StreamEvent::Queued { on });
                app.state::<AppState>().youzi.changed();
            }
        }
        if last.elapsed() >= CHECKPOINT {
            *last = Instant::now();
            let _ = app.state::<AppState>().youzi.with_db(|c| checkpoint(c, shared.reply_id, &b.content, &b.reasoning));
        }
    };
    let result = provider::stream(target.clone(), messages, opts, on).await;
    (result, r)
}

/// A call id where the server gave none (9 letters / digits: Mistral templates need that shape).
fn call_id() -> String {
    const A: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let mut b = [0u8; 9];
    let _ = getrandom::fill(&mut b);
    b.iter().map(|x| A[*x as usize % A.len()] as char).collect()
}

/// The system message without the lookup part (no tools after all).
fn without_lookups(messages: &mut Vec<Msg>, request: &Request) {
    if messages.first().is_some_and(|m| m.role == "system") && !request.data.is_empty() {
        let text = Request { data: String::new(), ..request.clone() }.system_text();
        if text.is_empty() {
            messages.remove(0);
        } else {
            messages[0].content = text;
        }
    }
}

/// What the lookup loop needs around it: the app (`AppHost`) or a test.
trait Host {
    async fn stream(&mut self, messages: Vec<Msg>, opts: Options) -> (Result<(), String>, Round);
    /// Runs one call within `budget` tokens.
    async fn lookup(&mut self, call: &ToolCall, budget: i64) -> data::Answer;
    /// Saves a lookup with the run and shows it.
    fn record(&self, position: usize, round: usize, call: &ToolCall, q: Query);
    /// A round that asked for lookups: its usage joins the total.
    fn fold_usage(&self);
    /// Images a lookup looked at (查知识库's look), sent after the round's results.
    fn take_images(&mut self) -> Vec<Image>;
}

struct AppHost<'a> {
    app: &'a AppHandle,
    shared: &'a Shared,
    target: Target,
    last: Instant,
    access: data::Access,
    today: String,
    sources: Sources,
    /// The question as asked (date words for proposals).
    question: String,
    /// Its big tables (pomelo_table).
    tables: Vec<(i64, String)>,
    /// Its files (读文件) and the 知识库 it may search (查知识库).
    materials: Vec<skills::files::Material>,
    kb: Option<knowledge::Scope>,
    /// What Word 工具箱 / 文本工具箱 may change.
    word_files: Vec<skills::toolbox::Editable>,
    text_files: Vec<skills::toolbox::Editable>,
    excel_files: Vec<skills::toolbox::Editable>,
    /// 查知识库's look: images waiting to be sent, and how many this reply looked at.
    images: Vec<Image>,
    looked: usize,
    /// The earlier replies on the shown path (their pending cards' items can be replaced).
    cards: Vec<i64>,
    /// Rater 复盘 · 记录: the session whose table `record::TOOL` fills.
    record: Option<i64>,
    /// Worker (2.0 P7): the toolboxes only list and read.
    reads_only: bool,
}

/// The runs of the earlier replies on the conversation's shown path (the main conversation: its last page only).
fn earlier_runs(c: &Connection, run_id: i64) -> Result<Vec<i64>, String> {
    let session: i64 = c.query_row("SELECT session_id FROM runs WHERE id = ?1", [run_id], |r| r.get(0)).map_err(err)?;
    let shown = if super::talk::kind(c, session)? == super::talk::MAIN {
        // one page back, within the recent text the model sees
        let (mut shown, _) = bare_page(c, session, None, super::talk::PAGE)?;
        let from = super::tidy::raw_start(c, session)?;
        shown.retain(|m| m.id >= from);
        shown
    } else {
        bare_path(c, session)?
    };
    Ok(shown.into_iter().filter(|m| m.role == "assistant").filter_map(|m| m.run_id).filter(|r| *r != run_id).collect())
}

impl AppHost<'_> {
    /// Sends a card that changed: this reply's, or an earlier reply's.
    fn send_card(&self, run: i64) {
        if let Ok(Some(card)) = self.app.state::<AppState>().youzi.with_db(|c| act::card_of(c, run)) {
            let _ = self.shared.channel.send(if run == self.shared.run_id { StreamEvent::Card { card } } else { StreamEvent::EarlierCard { card } });
        }
    }

    /// ASK: the card goes to the page and this reply stops here until I answer (or 停止 ends its task).
    async fn ask_me(&self, call: &ToolCall) -> data::Answer {
        let not_asked = |text: String| data::Answer { module: None, label: "没问成".into(), state: "failed", text, records: vec![] };
        let questions = match ask::parse(&call.arguments) {
            Ok(q) => q,
            Err(e) => return not_asked(e),
        };
        match self.ask_questions(&questions).await {
            Ok(text) => data::Answer { module: None, label: "问了你".into(), state: "ok", text, records: vec![] },
            Err(e) => not_asked(e),
        }
    }

    /// A 问我 card (the model's, or a paid call's question): the reply waits for my answer.
    async fn ask_questions(&self, questions: &[ask::Question]) -> Result<String, String> {
        let st = self.app.state::<AppState>();
        let card = st.youzi.with_db(|c| ask::save(c, self.shared.run_id, questions))?;
        // what it wrote so far is safe while it waits
        {
            let b = self.shared.buf.lock().unwrap_or_else(|e| e.into_inner());
            let _ = st.youzi.with_db(|c| checkpoint(c, self.shared.reply_id, &b.content, &b.reasoning));
        }
        let answer = self.shared.ask.open(card.id);
        let _ = self.shared.channel.send(StreamEvent::Ask { ask: card });
        st.youzi.changed();
        let text = answer.await.map_err(|_| "没等到回答。".to_string())?;
        st.youzi.changed();
        Ok(text)
    }

    /// The files this question may hand the engine: its own files (stored copies) and its 知识库's.
    fn engine_files(&self) -> Vec<skills::enginekit::Allowed> {
        let st = self.app.state::<AppState>();
        let dir = st.youzi.files_dir().to_path_buf();
        let mut out: Vec<skills::enginekit::Allowed> = st
            .youzi
            .with_db(|c| Ok(self.materials.iter().filter_map(|m| files::path_of(c, &dir, m.artifact).ok().map(|path| skills::enginekit::Allowed { id: m.name.clone(), path, artifact: Some(m.artifact), kb: None })).collect()))
            .unwrap_or_default();
        if let Some(scope) = &self.kb {
            let listed = st.search.with_db(|c| knowledge::listed(c, scope)).unwrap_or_default();
            out.extend(listed.into_iter().filter(|l| l.source.kind == "folder").filter_map(|l| {
                let path = knowledge::file_path(&l.source, &l.path).ok()?;
                Some(skills::enginekit::Allowed { id: l.shown.clone(), path, artifact: None, kb: Some(knowledge::KbRef { source: l.source.id, path: l.path.clone(), library: l.library.clone() }) })
            }));
        }
        out
    }

    /// 引擎工具 (skills/enginekit.rs): one `engine call` on the question's files, off the main thread. A paid call the
    /// engine's spend rule asks about waits for a 问我 card first; no sends nothing.
    async fn engine(&mut self, call: &ToolCall, budget: i64) -> data::Answer {
        use skills::enginekit;
        let name = call.name.clone();
        let failed = |text: String| data::Answer { module: None, label: format!("引擎 · {name} · 没成"), state: "failed", text: format!("没成：{text}"), records: vec![] };
        let cloud = matches!(self.target, Target::Cloud { .. });
        let room = MAX_IMAGES.saturating_sub(self.looked);
        let args = match enginekit::adjust(&name, serde_json::from_str(&call.arguments).unwrap_or_default(), cloud, room) {
            Ok(a) => a,
            Err(e) => return failed(e),
        };
        let allowed = self.engine_files();
        let file = args["file"].as_str().and_then(|f| enginekit::resolve(&allowed, f).ok()).cloned();
        let st = self.app.state::<AppState>();
        let mode = st.youzi.mode;
        let read = |account: &str| st.youzi.keys.read(account).ok().map(zeroize::Zeroizing::new);
        let keys = enginekit::Keys {
            mathpix: if enginekit::MATHPIX.contains(&name.as_str()) { read(enginekit::ID_ACCOUNT).zip(read(enginekit::KEY_ACCOUNT)) } else { None },
            tavily: if enginekit::metered(&name) && !enginekit::MATHPIX.contains(&name.as_str()) { read(skills::web::ACCOUNT) } else { None },
        };
        let run = |yes: bool| {
            let (a, n, k, keys, done) = (allowed.clone(), name.clone(), args.clone(), keys.clone(), self.shared.done.clone());
            tauri::async_runtime::spawn_blocking(move || enginekit::call(&n, &k, &a, &keys, mode, yes, &done))
        };
        let mut result = run(false).await;
        // the engine's spend rule: asked when it says so (a card that waits for me), then again with yes
        if let Ok(Ok(engine_core::runtime::Called::Quote { quote, why })) = &result {
            let q = enginekit::ask_question(&name, file.as_ref().map_or("文件", |f| f.id.as_str()), quote.as_ref(), why.as_deref().unwrap_or(""));
            let yes = match self.ask_questions(&[q]).await {
                Ok(answer) => enginekit::said_yes(&answer),
                Err(e) => return failed(e),
            };
            if !yes {
                return data::Answer { module: None, label: format!("引擎 · {name} · 你没同意"), state: "failed", text: format!("用户没同意，没有上传，一个请求都没发。别再试这一次的 {name}。"), records: vec![] };
            }
            result = run(true).await;
        }
        match result {
            Ok(Ok(engine_core::runtime::Called::Done(out))) => {
                let before = self.sources.0.len();
                let (a, images) = enginekit::answer(&name, file.as_ref(), &allowed, &out, &mut self.sources, cloud, room, self.images.len(), budget);
                publish(self.app, self.shared, &self.sources, before);
                self.looked += images.len();
                self.images.extend(images);
                a
            }
            Ok(Ok(engine_core::runtime::Called::Quote { why, .. })) => failed(why.unwrap_or_else(|| "说了好还是要先问".into())),
            Ok(Ok(engine_core::runtime::Called::Failed(e))) => enginekit::failed(&name, &e),
            Ok(Err(e)) => failed(e),
            Err(e) => failed(e.to_string()),
        }
    }

    /// 读文件's `images` and `look`: a file's stored copy read off the database's lock; what a cloud model looks
    /// at goes after this round's results, numbered as a source.
    async fn file_images(&mut self, args: &serde_json::Value) -> data::Answer {
        let failed = |label: String, why: String| data::Answer { module: None, label: format!("读文件 · {label}"), state: "failed", text: format!("没成：{why}"), records: vec![] };
        let look = args["view"] == "look";
        if look && !matches!(self.target, Target::Cloud { .. }) {
            return failed("看图".into(), "只有云端模型能看图片（现在用的是本地模型，告诉用户换云端模型再问）".into());
        }
        if look && self.looked >= MAX_IMAGES {
            return failed("看图 · 太多了".into(), format!("这条回答已经看了 {MAX_IMAGES} 张图片，不能再看了。"));
        }
        let m = match skills::files::pick_one(&self.materials, args) {
            Ok(m) => m.clone(),
            Err(e) => return failed("没有这个文件".into(), e),
        };
        let st = self.app.state::<AppState>();
        let dir = st.youzi.files_dir().to_path_buf();
        let path = match st.youzi.with_db(|c| files::path_of(c, &dir, m.artifact)) {
            Ok(p) => p,
            Err(e) => return failed(format!("《{}》", m.name), e),
        };
        let ext = skills::files::ext_of(&m.name);
        // PDFs are the PDF 工具箱's while it can read them (else their images are read here like the other files')
        if let Some(hint) = skills::files::pdf_hint().filter(|_| ext == "pdf") {
            return failed(format!("《{}》", m.name), hint);
        }
        if !super::office::holds_images(&ext) {
            return failed(format!("《{}》", m.name), "这种文件里的图片看不了（能看 .docx、.pptx、.pdf 的）".into());
        }
        let name = m.name.clone();
        let wanted = args.clone();
        let tmp = std::env::temp_dir().join("pomelo-youzi-images");
        let read = tauri::async_runtime::spawn_blocking(move || {
            let data = std::fs::read(&path).map_err(|e| format!("读不了：{e}"))?;
            if look {
                let (place, media_type, data) = super::office::look_at(&data, &ext, &wanted, &tmp)?;
                Ok((place, Some(provider::Image { media_type, data })))
            } else {
                Ok::<_, String>((super::office::images_text(&name, &data, &ext)?, None))
            }
        })
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r);
        match read {
            Ok((text, None)) => data::Answer { module: None, label: format!("读文件 · 《{}》里的图片", m.name), state: "ok", text, records: vec![] },
            Ok((place, Some(image))) => {
                let before = self.sources.0.len();
                let number = args["image"].as_i64().or_else(|| args["page"].as_i64()).unwrap_or(0);
                let n = self.sources.passage(m.artifact, skills::files::IMAGE_SEGMENT + number, &format!("{} · {place}", m.name), "附件和资料", &format!("（看的是图片：{place}）"));
                publish(self.app, self.shared, &self.sources, before);
                self.looked += 1;
                self.images.push(image);
                data::Answer { module: None, label: format!("读文件 · 看《{}》{place}", m.name), state: "ok", text: format!("[{n}] 《{}》{place} 附在下面那条消息里：看了再回答，用到时标 [{n}]。", m.name), records: vec![] }
            }
            Err(e) => failed(format!("《{}》", m.name), e),
        }
    }

    /// A write tool: checked, then into the reply's card (sent to the page), or with `replace` in a
    /// pending item's place (this reply's card or an earlier one's). A 新书影 gets its creator /
    /// country / 类型 from 书单 / 影单检索 first (when on).
    async fn propose(&self, call: &ToolCall) -> data::Answer {
        if let Some(refusal) = act::refused(&self.access, &call.name, &call.arguments) {
            return refusal;
        }
        let st = self.app.state::<AppState>();
        let (replace, arguments) = act::replacing(&call.arguments);
        let target = match replace {
            Some(r) => match st.youzi.with_db(|c| act::card::find_ref(c, &self.cards, self.shared.run_id, &r)) {
                Ok((run, pos, tool)) if act::is_act(&tool) => Some((run, pos)),
                Ok(_) => return act::answer(&call.name, Err(format!("编号 {r} 是题库的题：用题库的工具加 replace 改")), false),
                Err(e) => return act::answer(&call.name, Err(e), false),
            },
            None => None,
        };
        let arguments = match act::work_to_look_up(&call.name, &arguments) {
            Some((module, title, hint)) => act::with_work(&arguments, skills::work(self.app, module, &title, hint.as_deref()).await.as_ref()),
            None => arguments,
        };
        let proposal = st.with_db(|c| act::propose(c, &call.name, &arguments, &self.question, &self.today));
        let placed = proposal.and_then(|p| {
            let (run, n) = match target {
                Some((run, pos)) => {
                    st.youzi.with_db(|c| act::card::replace(c, run, pos, &p))?;
                    (run, pos as usize + 1)
                }
                None => (self.shared.run_id, st.youzi.with_db(|c| act::add(c, self.shared.run_id, &p))?),
            };
            self.send_card(run);
            Ok((act::card::reference(run, n as i64 - 1), n, p))
        });
        act::answer(&call.name, placed.as_ref().map(|(r, n, p)| (r.as_str(), *n, p)).map_err(|e| e.clone()), target.is_some())
    }
}

impl AppHost<'_> {
    /// 往知识库加: checked, then into the reply's card (a web page is fetched now, its copy saved when confirmed).
    async fn kb_add(&self, call: &ToolCall) -> data::Answer {
        let args: serde_json::Value = serde_json::from_str(&call.arguments).unwrap_or_default();
        let page = match args["url"].as_str().map(str::trim).filter(|u| !u.is_empty() && args["folder"].as_str().is_none_or(|f| f.trim().is_empty())) {
            Some(u) => match super::files::web_page(self.app, u).await {
                Ok((url, title, text)) => Some(act::kb::Page { url, title, text }),
                Err(e) => return act::kb::answer(Err(format!("网页没打开：{e}")), self.shared.run_id),
            },
            None => None,
        };
        let st = self.app.state::<AppState>();
        let root = st.paths.root.clone();
        let run = self.shared.run_id;
        let placed = st.youzi.with_db(|c| {
            let (item, title, fields) = act::kb::prepare(c, &args, &root, page)?;
            let n = act::kb::add(c, run, &item, &title, &fields)?;
            Ok((n, title, fields))
        });
        if placed.is_ok() {
            self.send_card(run);
        }
        act::kb::answer(placed, run)
    }

    /// 开子对话: checked, then into the reply's card (or in place of a pending item of it, `replace`).
    fn side_open(&self, call: &ToolCall) -> data::Answer {
        let st = self.app.state::<AppState>();
        let (replace, arguments) = act::replacing(&call.arguments);
        let args: serde_json::Value = serde_json::from_str(&arguments).unwrap_or_default();
        let run = self.shared.run_id;
        let placed = st.youzi.with_db(|c| {
            let target = match &replace {
                Some(r) => match act::card::find_ref(c, &self.cards, run, r)? {
                    (run, pos, tool) if tool == act::side::TOOL => Some((run, pos)),
                    _ => return Err(format!("编号 {r} 不是开子对话的那一条")),
                },
                None => None,
            };
            let (item, title, fields) = act::side::prepare(c, &args)?;
            let (at, n) = match target {
                Some((at, pos)) => {
                    act::side::replace(c, at, pos, &item, &title, &fields)?;
                    (at, pos as usize + 1)
                }
                None => (run, act::side::add(c, run, &item, &title, &fields)?),
            };
            Ok((at, n, title, fields))
        });
        match placed {
            Ok((at, n, title, fields)) => {
                self.send_card(at);
                act::side::answer(Ok((n, title, fields)), at, replace.is_some())
            }
            Err(e) => act::side::answer(Err(e), run, false),
        }
    }
}

/// Saves the sources from `from` on and sends the whole list.
fn publish(app: &AppHandle, shared: &Shared, sources: &Sources, from: usize) {
    if sources.0.len() <= from {
        return;
    }
    let _ = app.state::<AppState>().youzi.with_db(|c| sources.0[from..].iter().try_for_each(|s| cite::save(c, shared.run_id, s)));
    let _ = shared.channel.send(StreamEvent::Sources { list: sources.0.clone() });
}

impl Host for AppHost<'_> {
    async fn stream(&mut self, messages: Vec<Msg>, opts: Options) -> (Result<(), String>, Round) {
        stream_round(self.app, self.shared, &self.target, messages, opts, &mut self.last).await
    }
    async fn lookup(&mut self, call: &ToolCall, budget: i64) -> data::Answer {
        use tools::Handler as H;
        match tools::handler(&call.name) {
            Some(H::Search) => {
                let before = self.sources.0.len();
                let a = cite::search(self.app, &self.access, &mut self.sources, &call.arguments, budget).await;
                publish(self.app, self.shared, &self.sources, before);
                a
            }
            Some(H::Recall) => {
                let before = self.sources.0.len();
                let a = super::recall::search(self.app, &self.access, &mut self.sources, &call.arguments, budget).await;
                publish(self.app, self.shared, &self.sources, before);
                a
            }
            Some(H::Memory) => memory::run_tool(self.app, &call.name, &call.arguments, self.shared.reply_id).await,
            Some(H::Mine) => {
                let on = self.app.state::<AppState>().youzi.with_db(|c| skills::mine::list(c)).unwrap_or_default().into_iter().filter(|m| m.enabled).collect::<Vec<_>>();
                let text = skills::mine::read(&on, &call.arguments);
                let found = text.starts_with("# /") || text.contains("没写做法");
                data::Answer { module: None, label: format!("我的技能 · {}", serde_json::from_str::<serde_json::Value>(&call.arguments).ok().and_then(|v| v["name"].as_str().map(|n| n.trim().trim_start_matches('/').to_string())).unwrap_or_default()), state: if found { "ok" } else { "failed" }, text, records: vec![] }
            }
            Some(H::Read) => cite::read(self.app, &self.access, &self.sources, &call.arguments, &self.today, budget),
            Some(H::Table) => table_lookup(self.app, &self.tables, &call.arguments, budget),
            Some(H::File) if matches!(serde_json::from_str::<serde_json::Value>(&call.arguments).unwrap_or_default()["view"].as_str(), Some("images" | "look")) => {
                let args: serde_json::Value = serde_json::from_str(&call.arguments).unwrap_or_default();
                self.file_images(&args).await
            }
            Some(H::File) => {
                let before = self.sources.0.len();
                let (mats, sources) = (&self.materials, &mut self.sources);
                let a = self.app.state::<AppState>().youzi.with_db(|c| Ok(skills::files::run(c, mats, sources, &call.arguments, budget))).unwrap_or_else(|e| data::Answer { module: None, label: "读文件 · 没读成".into(), state: "failed", text: format!("没读成：{e}"), records: vec![] });
                publish(self.app, self.shared, &self.sources, before);
                a
            }
            Some(H::Kb) => {
                let before = self.sources.0.len();
                let args: serde_json::Value = serde_json::from_str(&call.arguments).unwrap_or_default();
                let a = match &self.kb {
                    // a cloud model looks at an image (at most MAX_IMAGES a reply)
                    Some(scope) if args["view"] == "look" && matches!(self.target, Target::Cloud { .. }) => {
                        if self.looked >= MAX_IMAGES {
                            data::Answer { module: None, label: "知识库 · 看图 · 太多了".into(), state: "failed", text: format!("这条回答已经看了 {MAX_IMAGES} 张图片，不能再看了。"), records: vec![] }
                        } else {
                            let (a, image) = knowledge::look(self.app, scope, &mut self.sources, &args).await;
                            if let Some(i) = image {
                                self.looked += 1;
                                self.images.push(i);
                            }
                            a
                        }
                    }
                    Some(scope) => {
                        let mut a = knowledge::kb_tool(self.app, scope, &mut self.sources, &call.arguments, budget).await;
                        // passages it found on a PDF's page bring the page (a cloud model; at most MAX_IMAGES a reply)
                        let room = MAX_IMAGES.saturating_sub(self.looked).min(knowledge::MAX_PAGE_IMAGES);
                        if a.state == "ok" && matches!(args["view"].as_str(), None | Some("search")) && matches!(self.target, Target::Cloud { .. }) && room > 0 {
                            let found: Vec<(i64, (i64, String, String))> = self.sources.0[before..].iter().filter_map(|s| Some((s.n, (s.kb_source?, s.kb_path.clone()?, s.title.clone())))).collect();
                            let (marks, pages) = knowledge::page_images(self.app, found.iter().map(|f| f.1.clone()).collect(), room).await;
                            let base = self.images.len();
                            let notes: Vec<String> = found.iter().zip(&marks).filter_map(|((n, _), m)| m.map(|k| format!("[{n}] 所在那一页的页图是下面那条消息里的第 {} 张图", base + k + 1))).collect();
                            if !notes.is_empty() {
                                a.text.push_str(&format!("

{}", notes.join("
")));
                            }
                            self.looked += pages.len();
                            self.images.extend(pages);
                        }
                        a
                    }
                    None => data::Answer { module: None, label: "查知识库 · 没有可查的".into(), state: "failed", text: "这个对话没有可以查的知识库。".into(), records: vec![] },
                };
                publish(self.app, self.shared, &self.sources, before);
                a
            }
            Some(H::Word | H::Text | H::Excel) if self.reads_only && !matches!(serde_json::from_str::<serde_json::Value>(&call.arguments).unwrap_or_default()["view"].as_str(), Some("files" | "read")) => {
                data::Answer { module: None, label: "工具箱 · 只能读".into(), state: "failed", text: "你只能列出和读文件（view 用 files 或 read），不能改或新建。".into(), records: vec![] }
            }
            Some(h @ (H::Word | H::Text)) => {
                let word = h == H::Word;
                let files = if word { &self.word_files } else { &self.text_files };
                let st = self.app.state::<AppState>();
                let (a, changed) = st
                    .youzi
                    .with_db(|c| Ok(skills::toolbox::run(c, self.shared.run_id, files, word, &call.arguments, budget)))
                    .unwrap_or_else(|e| (data::Answer { module: None, label: "工具箱 · 没成".into(), state: "failed", text: format!("没成：{e}"), records: vec![] }, false));
                if changed {
                    if let Ok(Some(edit)) = st.youzi.with_db(|c| work::edit_of(c, self.shared.run_id)) {
                        let _ = self.shared.channel.send(StreamEvent::Edit { edit });
                    }
                }
                a
            }
            // a big workbook is read outside the database's lock
            Some(H::Excel) => {
                let (files, arguments) = (self.excel_files.clone(), call.arguments.clone());
                let step = tauri::async_runtime::spawn_blocking(move || skills::toolbox::excel_plan(&files, &arguments, budget)).await;
                let st = self.app.state::<AppState>();
                let (a, changed) = match step {
                    Ok(step) => st.youzi.with_db(|c| Ok(skills::toolbox::excel_commit(c, self.shared.run_id, step))),
                    Err(e) => Err(e.to_string()),
                }
                .unwrap_or_else(|e| (data::Answer { module: None, label: "Excel 工具箱 · 没成".into(), state: "failed", text: format!("没成：{e}"), records: vec![] }, false));
                if changed {
                    if let Ok(Some(edit)) = st.youzi.with_db(|c| work::edit_of(c, self.shared.run_id)) {
                        let _ = self.shared.channel.send(StreamEvent::Edit { edit });
                    }
                }
                a
            }
            Some(H::JanitorLook) => {
                let (app, args) = (self.app.clone(), call.arguments.clone());
                tauri::async_runtime::spawn_blocking(move || janitor::look(&app, &args, budget)).await.unwrap_or_else(|e| data::Answer { module: None, label: "DevJanitor · 没看成".into(), state: "failed", text: e.to_string(), records: vec![] })
            }
            Some(H::BackupLook) => {
                let (app, args) = (self.app.clone(), call.arguments.clone());
                tauri::async_runtime::spawn_blocking(move || super::assistants::janitor::backup::look::tool(&app, &args, budget)).await.unwrap_or_else(|e| data::Answer { module: None, label: "备份 · 没看成".into(), state: "failed", text: e.to_string(), records: vec![] })
            }
            Some(H::JanitorRun) => {
                let (app, args) = (self.app.clone(), call.arguments.clone());
                tauri::async_runtime::spawn_blocking(move || janitor::run_readonly(&app, &args, budget)).await.unwrap_or_else(|e| data::Answer { module: None, label: "DevJanitor · 没跑成".into(), state: "failed", text: e.to_string(), records: vec![] })
            }
            Some(H::JanitorPropose) => {
                let (app, name, args, run) = (self.app.clone(), call.name.clone(), call.arguments.clone(), self.shared.run_id);
                let a = tauri::async_runtime::spawn_blocking(move || janitor::propose(&app, run, &name, &args)).await.unwrap_or_else(|e| data::Answer { module: None, label: "DevJanitor · 没提议成".into(), state: "failed", text: e.to_string(), records: vec![] });
                // the cards show while the reply goes on (and while it waits on 问我)
                if a.state == "ok" {
                    if let Ok(cards) = self.app.state::<AppState>().youzi.with_db(|c| janitor::cards_of(c, run)) {
                        let _ = self.shared.channel.send(StreamEvent::Janitor { cards });
                    }
                }
                a
            }
            Some(H::JanitorInfo) => janitor::info(self.app, &call.arguments, budget),
            Some(H::Act) => self.propose(call).await,
            Some(H::KbAdd) => self.kb_add(call).await,
            Some(H::SideOpen) => self.side_open(call),
            Some(H::Delegate) => {
                let a = super::delegate::start(self.app, self.shared.run_id, &call.arguments, &self.materials);
                if a.state == "ok" {
                    if let Ok(list) = self.app.state::<AppState>().youzi.with_db(|c| super::delegate::of_run(c, self.shared.run_id)) {
                        let _ = self.shared.channel.send(StreamEvent::Delegations { list });
                    }
                }
                a
            }
            Some(H::Schedule) => {
                let a = super::own::run_schedule(&self.app.state::<AppState>(), &call.name, &call.arguments);
                if a.state == super::own::DONE {
                    let _ = self.app.emit("youzi-schedules", ());
                }
                a
            }
            Some(H::Open) => super::own::open(self.app, &self.access, &call.arguments),
            Some(H::Ask) => self.ask_me(call).await,
            Some(H::Qbank) => {
                let (a, run) = skills::qbank::run(self.app, &self.access, self.shared.run_id, &self.cards, &call.name, &call.arguments).await;
                self.send_card(run);
                a
            }
            Some(H::Record) => match self.record {
                Some(session) => self.app.state::<AppState>().youzi.with_db(|c| record::fill(c, session, &call.arguments)).map_or_else(
                    |e| data::Answer { module: None, label: "复盘表 · 没填上".into(), state: "failed", text: format!("没填上：{e}"), records: vec![] },
                    |(d, text)| data::Answer { module: None, label: format!("填复盘表（{} 个问题{}）", d.review.items.len(), if d.ready { "，填好了" } else { "" }), state: "ok", text, records: vec![] },
                ),
                None => data::Answer { module: None, label: "复盘表 · 没填上".into(), state: "failed", text: "这个对话不是复盘记录。".into(), records: vec![] },
            },
            Some(H::Seeker) => self
                .app
                .state::<AppState>()
                .youzi
                .with_db(|c| Ok(skills::seeker::run(c, self.app.state::<AppState>().youzi.mode, &self.access, &call.arguments, budget)))
                .unwrap_or_else(|e| data::Answer { module: None, label: "Seeker 资料 · 没读成".into(), state: "failed", text: format!("没读成：{e}"), records: vec![] }),
            Some(H::Engine) => self.engine(call, budget).await,
            Some(H::Lookup) => {
                let before = self.sources.0.len();
                let a = skills::run(self.app, &mut self.sources, &call.name, &call.arguments, budget).await;
                publish(self.app, self.shared, &self.sources, before);
                a
            }
            // a module's views; an unknown name gets data.rs's 「没有这个查询」 (Pub2MD's tools are never offered here)
            Some(H::Data | H::Pub2md) | None => self
                .app
                .state::<AppState>()
                .with_db(|c| Ok(data::run(c, &self.access, &call.name, &call.arguments, &self.today, budget)))
                .unwrap_or_else(|e| data::Answer { module: None, label: "没查成".into(), state: "failed", text: format!("没查成：{e}"), records: vec![] }),
        }
    }
    fn record(&self, position: usize, round: usize, call: &ToolCall, q: Query) {
        use tools::Handler as H;
        let h = tools::handler(&call.name);
        if matches!(h, Some(H::Act | H::Ask)) || (matches!(h, Some(H::JanitorPropose | H::KbAdd | H::SideOpen | H::Delegate)) && q.state == "ok") || q.state == MISSING {
            return; // proposals and questions show as their cards, not as 「查了」 (a proposal that didn't make it does); 「缺」 not at all
        }
        let _ = self.app.state::<AppState>().youzi.with_db(|c| data::save_query(c, self.shared.run_id, position, round, call, &q));
        let _ = self.shared.channel.send(StreamEvent::Query(q));
    }
    fn fold_usage(&self) {
        let mut b = self.shared.buf.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((p, c)) = b.usage.take() {
            b.extra = (b.extra.0 + p, b.extra.1 + c);
        }
    }
    fn take_images(&mut self) -> Vec<Image> {
        std::mem::take(&mut self.images)
    }
}

/// Answers, looking things up for up to `data::MAX_ROUNDS` rounds (then the request must answer).
/// `used`: what `messages` take; `cost`: the definitions. Ok = completed.
/// `forced`: the tools of the skills the question asked for; `question`: as asked (联网 searches it).
#[allow(clippy::too_many_arguments)]
async fn answer_with_lookups(host: &mut impl Host, tools: &[serde_json::Value], forced: &[String], question: &str, cost: i64, counter: &Counter, request: &Request, mut messages: Vec<Msg>, window: i64, mut used: i64) -> Result<(), String> {
    let (mut round, mut position) = (0usize, 0usize);
    let writes: Vec<serde_json::Value> = tools.iter().filter(|t| t["function"]["name"].as_str().and_then(tools::effect).is_some_and(|e| e != tools::Effect::Read)).cloned().collect();
    let max_rounds = request.rounds.unwrap_or(data::MAX_ROUNDS);
    let can_ask = tools.iter().any(|t| t["function"]["name"] == ask::TOOL);
    // 联网 asked for: the question searched first, the results after it
    if forced.iter().any(|f| f == skills::WEB_TOOL) {
        let q: String = question.trim().chars().take(300).collect();
        let call = ToolCall { id: "web0".into(), name: skills::WEB_TOOL.into(), arguments: serde_json::json!({ "query": q }).to_string() };
        let a = host.lookup(&call, (window - used - cost - context::reserve(window)).max(0)).await;
        host.record(position, 0, &call, Query::of(&a));
        position += 1;
        if let Some(last) = messages.last_mut() {
            let block = format!("\n\n{}{}\n{}", skills::SEARCHED_FIRST, q, a.text);
            used += counter.count(&block).await;
            last.content.push_str(&block);
        }
    }
    loop {
        // lookups and writes, then writes only, then the answer
        let (answer_now, offered) = match round {
            r if r < max_rounds => (false, tools.to_vec()),
            r if r == max_rounds && !writes.is_empty() => (false, writes.clone()),
            _ => (true, tools.to_vec()),
        };
        let names: Vec<&str> = offered.iter().filter_map(|t| t["function"]["name"].as_str()).collect();
        let opts = Options { max_tokens: Some(window - used - cost), thinking: Some(request.thinking), effort: request.effort.clone(), room_fixed: true, search: false, tools: offered.clone(), no_calls: answer_now, one_off: false, single_attempt: false };
        let (result, r) = host.stream(messages.clone(), opts).await;
        if let Err(e) = result {
            if round == 0 && provider::rejected(&e) && r.content.is_empty() && r.reasoning.is_empty() {
                // the service doesn't take tools: say so, ask again without them
                host.record(position, 0, &ToolCall::default(), Query::unsupported());
                without_lookups(&mut messages, request);
                return host.stream(messages, Options { max_tokens: Some(window - used), thinking: Some(request.thinking), effort: request.effort.clone(), room_fixed: true, ..Default::default() }).await.0;
            }
            return Err(e);
        }
        if r.calls.is_empty() || answer_now {
            return Ok(());
        }
        host.fold_usage();
        round += 1;
        let calls: Vec<ToolCall> = r.calls.into_iter().map(|c| if c.id.is_empty() { ToolCall { id: call_id(), ..c } } else { c }).collect();
        let args: String = calls.iter().map(|c| format!("{}{}", c.name, c.arguments)).collect();
        used += counter.count(&r.content).await + counter.count(&args).await + context::PER_MESSAGE;
        messages.push(Msg { role: "assistant".into(), content: r.content, tool_calls: calls.clone(), reasoning: Some(r.reasoning), reasoning_details: r.details, ..Default::default() });
        let room = window - used - cost - context::reserve(window);
        let mut spent = 0;
        let mut only_asked = true;
        for (i, call) in calls.iter().enumerate() {
            let budget = (room - spent) / (calls.len() - i) as i64 - context::PER_MESSAGE;
            let answer = if budget < 64 {
                data::Answer { module: None, label: "放不下更多查到的内容了".into(), state: "failed", text: "上下文放不下更多查到的内容了，请根据已经查到的回答。".into(), records: vec![] }
            } else if !names.contains(&call.name.as_str()) {
                data::Answer { module: None, label: "不能再查了".into(), state: "failed", text: "已经查了好几轮，不能再查了，请根据已经查到的回答。".into(), records: vec![] }
            } else if let Some(text) = tools::missing(&call.name, &call.arguments, can_ask) {
                // a 自己做 / 提议 call without what it needs: not run; the model asks
                data::Answer { module: None, label: "缺信息".into(), state: MISSING, text, records: vec![] }
            } else {
                host.lookup(call, budget).await
            };
            // saved before anything else awaits (a local model's count does): a reply stopped by 插话 right after a call
            // (a memo written) still shows what it did
            host.record(position, round, call, Query::of(&answer));
            position += 1;
            let c = counter.count(&answer.text).await + context::PER_MESSAGE;
            used += c;
            spent += c;
            only_asked &= (call.name == ask::TOOL && answer.state == "ok") || answer.state == MISSING;
            messages.push(Msg::tool(&call.id, &answer.text));
        }
        // a round spent asking me (or told to ask) takes nothing from its lookups
        if only_asked {
            round -= 1;
        }
        // images looked at: a user message after the results (tool results carry text only)
        let images = host.take_images();
        if !images.is_empty() {
            let n = images.len() as i64;
            messages.push(Msg { role: "user".into(), content: format!("（这是刚才看的 {n} 张图片）"), images, ..Default::default() });
            used += n * IMAGE_TOKENS + context::PER_MESSAGE;
            spent += n * IMAGE_TOKENS;
        }
        if room - spent < MIN_ROOM {
            round = max_rounds + 1;
        }
    }
}

async fn generate(app: AppHandle, shared: Arc<Shared>, route: Route, mut request: Request) {
    // 思考 and 思考强度 are the profile's (v1.2.5), whatever the conversation kept
    request.thinking = route.level.thinking();
    request.effort = route.level.effort();
    let window = context::window(&route).await;
    {
        let mut b = shared.buf.lock().unwrap_or_else(|e| e.into_inner());
        b.window = Some(window);
        if !request.notice.is_empty() {
            b.content = request.notice.clone();
            let _ = shared.channel.send(StreamEvent::Content { text: request.notice.clone() });
        }
    }
    // 年度总结: the year read whole (or month by month) instead of answering with lookups
    if let Some(year) = request.yearly.clone() {
        let _ = app.state::<AppState>().youzi.with_db(|c| super::yearly::mark_year(c, shared.run_id, &year));
        let result = match access_for(&app, &route) {
            Some((access, today)) => {
                let mut sink = YearSink { app: &app, shared: &shared, target: route.target.clone(), last: Instant::now() };
                super::yearly::compose(&mut sink, &route.target, (&route.model, &route.name), window, request.thinking, request.effort.as_deref(), &access, &year, &today, &request.system, &request.prompt).await
            }
            None => Err("读不到柚儿园的数据。".to_string()),
        };
        return match result {
            Ok(()) => finalize(&app, &shared, "completed", None),
            Err(e) => finalize(&app, &shared, "failed", Some(e)),
        };
    }
    let counter = Counter::for_target(&route.target);
    let question = request.prompt.clone(); // before the page joins it
    // the main conversation (2.0 P4): what this question recalls from long ago (recall.rs) and its memories go after it,
    // not into the history, so the cached prefix holds
    if let Some(from) = request.main_from.filter(|_| question != memory::GREETING) {
        let q = super::recall::query_text(&question, &request.history);
        let (found, note) = match super::recall::find(&app, &q, from).await {
            Ok(f) => (f, None),
            Err(e) => (vec![], Some(e)),
        };
        // the archive memos for it (2.0 P5, memory.rs); the pinned ones are in the system message
        let memos = memory::find_archive(&app, &q, memory::LIMIT).await.unwrap_or_default();
        let _ = app.state::<AppState>().youzi.with_db(|c| {
            super::recall::record(c, shared.run_id, &found, note.as_deref())?;
            memory::record_used(c, shared.run_id, &memos)
        });
        if !found.is_empty() || note.is_some() || !memos.is_empty() {
            let _ = shared.channel.send(StreamEvent::Recalled { list: found.clone(), note: note.clone(), memories: memos.clone() });
        }
        // 用到: which pinned memos this sentence matches (in the background)
        tauri::async_runtime::spawn(memory::track_uses(app.clone(), question.clone()));
        let aside: Vec<String> = [memory::archive_block(&memos), super::recall::block(&found)].into_iter().filter(|x| !x.is_empty()).collect();
        if !aside.is_empty() {
            request.prompt = format!("{}\n\n{}", request.prompt, aside.join("\n\n"));
        }
    } else if request.archive {
        // a 子对话 with 读记忆 (2.0 P6): its archive memos too (nothing recalled)
        let q = super::recall::query_text(&question, &request.history);
        let memos = memory::find_archive(&app, &q, memory::LIMIT).await.unwrap_or_default();
        let _ = app.state::<AppState>().youzi.with_db(|c| memory::record_used(c, shared.run_id, &memos));
        if !memos.is_empty() {
            let _ = shared.channel.send(StreamEvent::Recalled { list: vec![], note: None, memories: memos.clone() });
            request.prompt = format!("{}\n\n{}", request.prompt, memory::archive_block(&memos));
        }
        tauri::async_runtime::spawn(memory::track_uses(app.clone(), question.clone()));
    }
    // Rater 复盘 · 记录: its task and table go with 柚子's instructions; its tool with the lookups
    let rec = app.state::<AppState>().youzi.with_db(|c| {
        let session: i64 = c.query_row("SELECT session_id FROM runs WHERE id = ?1", [shared.run_id], |r| r.get(0)).map_err(err)?;
        Ok(record::is_record(c, session)?.then_some(session))
    });
    let rec = match rec.and_then(|s| s.map(|s| record::system_now(&app.state::<AppState>(), s).map(|t| (s, t))).transpose()) {
        Ok(r) => r,
        Err(e) => return finalize(&app, &shared, "failed", Some(e)),
    };
    if let Some((_, task)) = &rec {
        request.system = [request.system.as_str(), task.as_str()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("\n\n");
    }
    // DevJanitor's conversation: its SKILL and the scan's situation, more rounds to look a folder at a time
    // a 委派's own conversation (2.0 P7): DevJanitor's as its page's, Worker's with its own tools
    let delegated = app.state::<AppState>().youzi.with_db(|c| Ok(super::delegate::agent_of(c, shared.session_id))).ok().flatten();
    let worker = delegated.as_deref() == Some("worker");
    let jan = delegated.as_deref() == Some("janitor")
        || app.state::<AppState>().youzi.with_db(|c| {
            let session: i64 = c.query_row("SELECT session_id FROM runs WHERE id = ?1", [shared.run_id], |r| r.get(0)).map_err(err)?;
            janitor::is_chat(c, session)
        }).unwrap_or(false);
    if jan {
        let task = janitor::system(&app.state::<AppState>(), &app.state::<super::assistants::janitor::Janitor>());
        request.system = [request.system.as_str(), task.as_str()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("\n\n");
        request.rounds = Some(janitor::ROUNDS);
    }
    let tables = app.state::<AppState>().youzi.with_db(|c| Ok(big_tables(c, &request.sources))).unwrap_or_default();
    // 读文件: the question's files; 查知识库: the conversation's libraries under this model's rules
    let materials = skills::files::materials(&request.sources);
    let kb = if worker { None } else { app
        .state::<AppState>()
        .youzi
        .with_db(|c| {
            let session: i64 = c.query_row("SELECT session_id FROM runs WHERE id = ?1", [shared.run_id], |r| r.get(0)).map_err(err)?;
            knowledge::tool_scope(c, session, route.model.starts_with("cloud:"))
        })
        .ok()
        .flatten() };
    // Word 工具箱 / 文本工具箱: the files with an original (attachments from disk, an older question's
    // file) and the 知识库's
    let (word_files, text_files) = {
        let st = app.state::<AppState>();
        let lists = |word: bool| -> Vec<skills::toolbox::Editable> {
            st.youzi.with_db(|c| Ok(st.search.with_db(|s| Ok(skills::toolbox::editable(c, Some(s), &request.sources, request.edit.as_ref(), kb.as_ref(), word))).unwrap_or_else(|_| skills::toolbox::editable(c, None, &request.sources, request.edit.as_ref(), None, word)))).unwrap_or_default()
        };
        (lists(true), lists(false))
    };
    let excel_files = {
        let st = app.state::<AppState>();
        st.youzi.with_db(|c| Ok(st.search.with_db(|s| Ok(skills::toolbox::editable_excel(c, Some(s), &request.sources, kb.as_ref()))).unwrap_or_else(|_| skills::toolbox::editable_excel(c, None, &request.sources, None)))).unwrap_or_default()
    };
    let ctx = skills::Ctx { files: !materials.is_empty(), kb: kb.is_some(), text: !text_files.is_empty(), scheduled: request.read_only, pdf: offers_pdf(request.read_only, worker, kb.is_some(), &materials) };
    // earlier lookups go with their questions only where this model may still see them
    let scene = if jan { tools::Scene::Janitor } else if worker { tools::Scene::Worker } else if rec.is_some() { tools::Scene::Record } else if request.read_only { tools::Scene::Scheduled } else { tools::Scene::Chat };
    // 问我 not in 备份's automatic look (nobody may be there to answer)
    // the 记忆本 is written in the main conversation and a 子对话 with 写记忆 (2.0 P5, P6); a 子对话 has the groups it ticked
    // a 委派's own conversation has nobody to answer 问我 either; a 临时会话 doesn't delegate
    let ((groups, memo_groups), temp) = app.state::<AppState>().youzi.with_db(|c| Ok((session_tools(c, shared.session_id)?, is_temp(c, shared.session_id)))).unwrap_or(((None, None), false));
    let situation = tools::Situation { asked: request.skills.clone(), ctx, tables: !tables.is_empty(), unattended: unattended(&request.prompt, delegated.is_some()), memo_groups, groups, temp };
    let mut lookup = match access_for(&app, &route) {
        Some((access, today)) => {
            if jan {
                request.with_page(|_| false);
            } else {
                request.with_lookups(|q| access.may_send(q));
                request.with_page(|q| access.may_send(q));
            }
            lookup_plan(&app, access, today, &counter, scene, &situation).await
        }
        None => {
            request.looked.clear();
            request.with_page(|_| false);
            None
        }
    };
    // the earlier replies' cards still pending: listed with their 编号 (their items can be replaced)
    let mut cards = vec![];
    if let (Some(l), false) = (&mut lookup, request.read_only) {
        let listed = app.state::<AppState>().youzi.with_db(|c| {
            let runs = earlier_runs(c, shared.run_id)?;
            let text = act::card::pending_text(c, &runs, |m| l.access.allows(m))?;
            Ok((runs, text))
        });
        if let Ok((runs, text)) = listed {
            if !text.is_empty() {
                l.writing = [l.writing.as_str(), text.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n");
            }
            cards = runs;
        }
    }
    if let Some(l) = &mut lookup {
        let st = app.state::<AppState>();
        let dir = st.youzi.files_dir().to_path_buf();
        let images = if route.model.starts_with("cloud:") && l.reads_files { st.youzi.with_db(|c| Ok(skills::files::images_note(c, &dir, &materials))).unwrap_or_default() } else { String::new() };
        for files in [skills::toolbox::note(&l.tools, &word_files, &text_files), skills::toolbox::excel_note(&l.tools, &excel_files), images] {
            if !files.is_empty() {
                l.skilled = format!("{}\n{files}", l.skilled);
            }
        }
        request.data = l.instructions();
        // the definitions and room for results come first; a question that only fits without them goes without
        if context::select(&Sizes::of(&request, &counter).await, window - l.kept(window)).is_none() {
            request.data.clear();
            lookup = None;
        }
    }
    let kept = lookup.as_ref().map_or(0, |l| l.kept(window));
    let reads_files = lookup.as_ref().is_some_and(|l| l.reads_files);
    let (mut messages, max_tokens, read, sent) = match compose(&app, &shared, &route, &request, window - kept, reads_files).await {
        Ok(x) => x,
        Err(e) => return finalize(&app, &shared, "failed", Some(e)),
    };
    // passages sent with the question are [1]…; material read in segments went as notes instead
    let sources = if read { Sources::default() } else { Sources::of_material(sent.as_deref().unwrap_or(&request.sources)) };
    publish(&app, &shared, &sources, 0);
    let result = match lookup {
        Some(l) if !read => {
            let mut host = AppHost { app: &app, shared: &shared, target: route.target.clone(), last: Instant::now(), access: l.access, today: l.today, sources, question: question.clone(), tables, materials, kb, word_files, text_files, excel_files, images: vec![], looked: 0, cards, record: rec.map(|(s, _)| s), reads_only: worker };
            answer_with_lookups(&mut host, &l.tools, &l.forced, &question, l.cost, &counter, &request, messages, window, window - kept - max_tokens).await
        }
        _ => {
            without_lookups(&mut messages, &request);
            let opts = Options { max_tokens: Some(max_tokens + kept), thinking: Some(request.thinking), effort: request.effort.clone(), room_fixed: true, ..Default::default() };
            stream_round(&app, &shared, &route.target, messages, opts, &mut Instant::now()).await.0
        }
    };
    match result {
        Ok(()) => finalize(&app, &shared, "completed", None),
        Err(e) => finalize(&app, &shared, "failed", Some(e)),
    }
}

/// 年度总结 into the run's reply: progress as reading, months as notes, the year streamed.
struct YearSink<'a> {
    app: &'a AppHandle,
    shared: &'a Shared,
    target: Target,
    last: Instant,
}

impl super::yearly::Sink for YearSink<'_> {
    fn with_pomelo<T>(&self, f: impl FnOnce(&Connection) -> Result<T, String>) -> Result<T, String> {
        self.app.state::<AppState>().with_db(|c| f(c))
    }
    fn with_youzi<T>(&self, f: impl FnOnce(&Connection) -> Result<T, String>) -> Result<T, String> {
        self.app.state::<AppState>().youzi.with_db(|c| f(c))
    }
    fn progress(&self, at: Option<(usize, usize, String)>) {
        let (current, total, label) = at.clone().unwrap_or((0, 0, String::new()));
        *self.shared.reading.lock().unwrap_or_else(|e| e.into_inner()) = at.map(|(current, total, label)| Reading { current, total, label });
        let _ = self.shared.channel.send(StreamEvent::Reading { current, total, label });
    }
    fn month(&self, month: &str, content: &str) {
        let _ = self.with_youzi(|c| super::yearly::record(c, self.shared.run_id, month, content));
        let _ = self.shared.channel.send(StreamEvent::Note { label: super::data::month_label(month), content: content.to_string() });
    }
    fn asked(&self, usage: Option<(i64, i64)>) {
        if let Some((p, c)) = usage {
            let mut b = self.shared.buf.lock().unwrap_or_else(|e| e.into_inner());
            b.extra = (b.extra.0 + p, b.extra.1 + c);
        }
    }
    fn say(&self, text: &str) {
        let mut b = self.shared.buf.lock().unwrap_or_else(|e| e.into_inner());
        let piece = if b.content.is_empty() { text.to_string() } else { format!("\n\n{text}") };
        b.content.push_str(&piece);
        let _ = self.shared.channel.send(StreamEvent::Content { text: piece });
    }
    async fn article(&mut self, messages: Vec<Msg>, opts: Options) -> Result<String, String> {
        let start = self.shared.buf.lock().unwrap_or_else(|e| e.into_inner()).content.len();
        stream_round(self.app, self.shared, &self.target, messages, opts, &mut self.last).await.0?;
        let b = self.shared.buf.lock().unwrap_or_else(|e| e.into_inner());
        Ok(b.content.get(start..).unwrap_or("").trim().to_string())
    }
    fn run_id(&self) -> Option<i64> {
        Some(self.shared.run_id)
    }
}

/// App quitting: keep what arrived, marked interrupted.
pub fn shutdown(app: &AppHandle) {
    let st = app.state::<AppState>();
    for a in st.youzi.runs.take_all() {
        end_active(app, a, "interrupted");
    }
}

// ---------- commands ----------

#[tauri::command]
pub fn youzi_messages(state: State<AppState>, session_id: i64) -> Result<Vec<Message>, String> {
    let mut shown = state.youzi.with_db(|c| path(c, session_id))?;
    let _ = state.with_db(|c| {
        shown.iter_mut().filter_map(|m| m.card.as_mut()).for_each(|card| act::mark_gone(c, card));
        Ok(())
    });
    Ok(shown)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sent {
    pub session_id: i64,
    pub run_id: i64,
    pub user_message_id: i64,
    pub message_id: i64,
}

const BUSY_HERE: &str = "这个对话正在生成回复，等它写完或先停止。";

/// What a new question / version needs before anything is saved: the conversation's slot is free
/// (None: a new one), and where it goes (the selected model; a Rater 复盘 · 记录: Rater's) resolves.
async fn prepare(app: &AppHandle, session_id: i64) -> Result<Route, String> {
    let st = app.state::<AppState>();
    if st.youzi.runs.busy_in(session_id) {
        return Err(BUSY_HERE.into());
    }
    if st.youzi.with_db(|c| janitor::is_chat(c, session_id)).unwrap_or(false) {
        return janitor::route(app, session_id).await;
    }
    if st.youzi.with_db(|c| record::is_record(c, session_id)).unwrap_or(false) {
        return record::route(app, session_id).await;
    }
    // a 子对话's own 模型预设 (2.0 P6; a deleted one: 柚子现在选的)
    let own = st.youzi.with_db(|c| Ok(if super::talk::kind(c, session_id)? == super::talk::SIDE { super::library::setup(c, session_id)?.profile } else { None })).ok().flatten();
    match own {
        // a local one is started when it isn't running (as picking it in the header does)
        Some(code) => super::schedule::route(&st.youzi, Some(&code)).await.map(|r| r.0),
        None => st.youzi.target(),
    }
}

fn session_of_message(app: &AppHandle, message_id: i64) -> Result<i64, String> {
    app.state::<AppState>().youzi.with_db(|c| c.query_row("SELECT session_id FROM messages WHERE id = ?1", [message_id], |r| r.get(0)).map_err(|_| "找不到这条消息，可能已经被删除了".to_string()))
}

/// Streams the begun reply over `on_event` (reasoning / content deltas, then one `done`).
pub(crate) fn start(app: &AppHandle, b: Begun, route: Route, on_event: Channel<StreamEvent>) -> Sent {
    let st = app.state::<AppState>();
    let main = st.youzi.with_db(|c| super::talk::kind(c, b.session_id)).is_ok_and(|k| k == super::talk::MAIN);
    let shared = Arc::new(Shared { run_id: b.run_id, reply_id: b.reply_id, session_id: b.session_id, main, buf: Mutex::default(), done: Arc::default(), channel: on_event, reading: Mutex::default(), queued: AtomicBool::new(false), ask: Default::default() });
    st.youzi.runs.occupy(b.run_id, b.session_id, &route.model, Job::Reply(shared.clone()));
    let task = tauri::async_runtime::spawn(generate(app.clone(), shared, route, b.request));
    st.youzi.runs.attach(b.run_id, task);
    st.youzi.changed();
    Sent { session_id: b.session_id, run_id: b.run_id, user_message_id: b.user_id, message_id: b.reply_id }
}

/// ASK: my answer to a card. A reply waiting for it goes on; one that ended (the app quit) can't: `followUp` is what the
/// page sends as a new message instead.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Answered {
    follow_up: Option<String>,
}

#[tauri::command]
pub fn youzi_ask_answer(app: AppHandle, ask_id: i64, answers: Vec<ask::Answer>) -> Result<Answered, String> {
    let st = app.state::<AppState>();
    let (run, text) = st.youzi.with_db(|c| ask::record_answer(c, ask_id, &answers))?;
    let reply = st.youzi.runs.answer(run, ask_id, text.clone());
    if let Some(s) = &reply {
        if let Ok(a) = st.youzi.with_db(|c| ask::get(c, ask_id)) {
            let _ = s.channel.send(StreamEvent::Ask { ask: a });
        }
    }
    st.youzi.changed();
    Ok(Answered { follow_up: reply.is_none().then_some(text) })
}

/// Saves the question and an empty reply at the end of the session's path, then streams the reply. Returns at once.
/// (The main conversation while it writes: the page puts the line in the queue instead, talk.rs.)
#[tauri::command]
pub async fn youzi_send(
    app: AppHandle,
    session_id: i64,
    text: String,
    attachments: Vec<i64>,
    passages: Vec<Passage>,
    memories: Vec<UsedMemory>,
    page: Option<data::PageContext>,
    skills: Option<Vec<String>>,
    on_event: Channel<StreamEvent>,
) -> Result<Sent, String> {
    let prompt = match text.trim() {
        "" if !attachments.is_empty() => "请总结这些附件。",
        "" => return Err("问题不能为空".into()),
        t => t,
    };
    let route = prepare(&app, session_id).await?;
    // the page it was asked on (the 小窗): Rust fetches what it may, under this model's rules
    let page = page.and_then(|ctx| {
        let (access, today) = access_for(&app, &route)?;
        let q = app.state::<AppState>().with_db(|c| Ok(data::page_query(c, &access, &today, &ctx))).ok().flatten()?;
        Some((q, serde_json::to_string(&ctx).unwrap_or_default()))
    });
    let st = app.state::<AppState>();
    let skills = st.youzi.with_db(|c| skills::checked_forced(c, st.youzi.env(), &skills.unwrap_or_default()))?;
    // a 子对话's memories come with 读记忆 only (2.0 P6)
    let side = st.youzi.with_db(|c| Ok(super::talk::kind(c, session_id)? == super::talk::SIDE && !super::library::setup(c, session_id)?.memo_read))?;
    let memories = if side { vec![] } else { memories };
    let window = Some(context::window(&route).await);
    let extras = Extras { attachments, passages, memories, page, skills, greeting: false, tag: None, window };
    let (b, sent_files) = st.youzi.with_db(|c| begin_after_queue(c, session_id, prompt, &route.model, &route.name, extras))?;
    let sent = start(&app, b, route, on_event);
    // the attachments go into the Inbox too (2.0 P6)
    knowledge::attach_to_inbox(&app, session_id, &sent_files);
    Ok(sent)
}

/// A question sent while nothing is written. The main conversation's lines still queued (a restart left them, talk.rs)
/// go first, in one batch with it, so it never jumps ahead of them; the attachments sent.
pub(crate) fn begin_after_queue(c: &Connection, session_id: i64, prompt: &str, model: &str, model_name: &str, extras: Extras) -> Result<(Begun, Vec<i64>), String> {
    let tx = Tx::begin(c)?;
    let (mut lines, mut files) = if super::talk::kind(&tx, session_id)? == super::talk::MAIN { super::talk::take_queue(&tx, session_id)? } else { (vec![], vec![]) };
    lines.push(prompt.to_string());
    files.extend(extras.attachments.iter().copied());
    let b = begin_run_in(&tx, session_id, &lines, model, model_name, &Extras { attachments: files.clone(), ..extras })?;
    tx.commit()?;
    Ok((b, files))
}

/// A new version of a question (edited text) and its reply.
#[tauri::command]
pub async fn youzi_edit(app: AppHandle, message_id: i64, text: String, passages: Vec<Passage>, memories: Vec<UsedMemory>, on_event: Channel<StreamEvent>) -> Result<Sent, String> {
    let route = prepare(&app, session_of_message(&app, message_id)?).await?;
    let window = Some(context::window(&route).await);
    let b = app.state::<AppState>().youzi.with_db(|c| begin_version_in(c, message_id, Some(&text), &route.model, &route.name, &passages, &memories, window))?;
    Ok(start(&app, b, route, on_event))
}

/// A new version of a reply (regenerate, or retry a failed / stopped / interrupted one).
#[tauri::command]
pub async fn youzi_regenerate(app: AppHandle, message_id: i64, passages: Vec<Passage>, memories: Vec<UsedMemory>, on_event: Channel<StreamEvent>) -> Result<Sent, String> {
    let route = prepare(&app, session_of_message(&app, message_id)?).await?;
    let window = Some(context::window(&route).await);
    let b = app.state::<AppState>().youzi.with_db(|c| begin_version_in(c, message_id, None, &route.model, &route.name, &passages, &memories, window))?;
    Ok(start(&app, b, route, on_event))
}

/// Shows the previous (-1) / next (+1) version of a message. Returns the shown version's id.
#[tauri::command]
pub fn youzi_switch_version(state: State<AppState>, message_id: i64, delta: i64) -> Result<i64, String> {
    let session: Option<i64> = state.youzi.with_db(|c| Ok(c.query_row("SELECT session_id FROM messages WHERE id = ?1", [message_id], |r| r.get(0)).ok()))?;
    if session.is_some_and(|s| state.youzi.runs.busy_in(s)) {
        return Err("这个对话正在生成，等它写完再切换版本。".into());
    }
    if delta != -1 && delta != 1 {
        return Err("只能切到上一个或下一个版本".into());
    }
    state.youzi.with_db(|c| switch_version(c, message_id, delta))
}

/// Stops the reply (what arrived so far is kept, marked cancelled) or the summary (nothing saved).
#[tauri::command]
pub fn youzi_stop(app: AppHandle, run_id: i64) -> Result<(), String> {
    let st = app.state::<AppState>();
    if let Some(a) = st.youzi.runs.take(run_id) {
        end_active(&app, a, "cancelled");
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::youzi::provider::Msg;
    use crate::youzi::store::tests::memory_db;

    fn reply(c: &Connection, b: &Begun, text: &str) {
        finish(c, b.run_id, b.reply_id, &Outcome { content: text.into(), state: "completed", ..Default::default() }).unwrap();
    }

    /// The listed conversations' titles, newest first.
    fn listed_titles(c: &Connection) -> Vec<String> {
        let mut st = c.prepare(concat!("SELECT title FROM sessions WHERE id NOT IN ", crate::youzi::library::unlisted!(), " ORDER BY updated_at DESC, id DESC")).unwrap();
        st.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
    }

    /// One slot per conversation: others write beside it; the local model in use is known.
    #[test]
    fn a_slot_per_conversation() {
        let runs = Runs::default();
        let job = |run_id| Job::Reply(Arc::new(Shared { run_id, reply_id: run_id, session_id: 0, main: false, buf: Mutex::default(), done: Arc::default(), channel: Channel::new(|_| Ok(())), reading: Mutex::default(), queued: AtomicBool::new(false), ask: Default::default() }));
        runs.occupy(1, 10, "cloud:claude", job(1));
        runs.occupy(2, 20, "local:qwen", job(2));
        assert!(runs.busy_in(10) && runs.busy_in(20) && !runs.busy_in(30));
        assert!(runs.using("local") && runs.using("cloud:claude") && !runs.using("cloud:deepseek"));
        assert_eq!(runs.list().iter().map(|a| (a.run, a.session, a.kind, a.queued)).collect::<Vec<_>>(), [(1, 10, "reply", false), (2, 20, "reply", false)]);
        runs.release(2);
        assert!(!runs.using("local") && runs.holds(1) && !runs.holds(2));
        assert!(runs.take(1).is_some() && !runs.busy());
    }

    /// Without the cache marks (a 子对话's history has them, as the main conversation's).
    fn uncached(m: Vec<Msg>) -> Vec<Msg> {
        m.into_iter().map(|m| Msg { cache: false, ..m }).collect()
    }

    #[test]
    fn titles() {
        assert_eq!(auto_title("\n\n  你好   世界 \n第二行"), "你好 世界");
        assert_eq!(auto_title("   "), NEW_TITLE);
        let long = "字".repeat(50);
        assert_eq!(auto_title(&long), format!("{}…", "字".repeat(40)));
    }

    #[test]
    fn send_builds_the_path_and_history() {
        let c = memory_db();
        let b1 = begin_run(&c, None, "第一问\n细节", "local:qwen14b", "Qwen3 14B").unwrap();
        assert_eq!(uncached(b1.request.messages()), [Msg::new("user", "第一问\n细节")]);
        let p = path(&c, b1.session_id).unwrap();
        assert_eq!((p.len(), p[1].state.as_str(), p[1].model.as_deref()), (2, "streaming", Some("Qwen3 14B")));
        assert_eq!(p[0].model, None);
        reply(&c, &b1, "第一答");
        let b2 = begin_run(&c, Some(b1.session_id), "第二问", "cloud:deepseek-flash", "DeepSeek Flash").unwrap();
        assert_eq!(uncached(b2.request.messages()), [Msg::new("user", "第一问\n细节"), Msg::new("assistant", "第一答"), Msg::new("user", "第二问")]);
        let ids: Vec<i64> = path(&c, b1.session_id).unwrap().iter().map(|m| m.id).collect();
        assert_eq!(ids, [b1.user_id, b1.reply_id, b2.user_id, b2.reply_id]);
        assert_eq!(listed_titles(&c), [NEW_TITLE, ""]); // the 子对话, then the main conversation
    }

    /// 「《巴比伦塔》是特德·姜写的」 after a reply whose card got the wrong author: the earlier pending card
    /// is listed for the model, and its item is replaced in place (refine R4).
    #[test]
    fn a_follow_up_changes_the_earlier_replys_pending_card() {
        let c = memory_db();
        let b1 = begin_run(&c, None, "读完了《巴比伦塔》三星", "local:x", "X").unwrap();
        let book = |creator: &str| act::Proposal {
            tool: act::ADD_WORK.into(),
            module: "books".into(),
            label: "新书".into(),
            choices: vec![act::Choice { title: "巴比伦塔".into(), fields: vec![act::Field { label: "作者".into(), before: None, after: creator.into(), long: false }], op: act::Op::AddWork { module: "books".into(), patch: serde_json::json!({ "title": "巴比伦塔", "creator": creator }) } }],
            more: 0,
            note: None,
        };
        act::add(&c, b1.run_id, &book("Moses Maimonides")).unwrap();
        reply(&c, &b1, "放进卡片了");
        let b2 = begin_run(&c, Some(b1.session_id), "《巴比伦塔》是特德·姜写的", "local:x", "X").unwrap();
        let runs = earlier_runs(&c, b2.run_id).unwrap();
        assert_eq!(runs, [b1.run_id]);
        let listed = act::card::pending_text(&c, &runs, |_| true).unwrap();
        let system = format!("今天是 2026-10-14\n{listed}");
        let calls = data::mock_calls("《巴比伦塔》是特德·姜写的", &system, &[act::ADD_WORK]);
        let (r, args) = act::replacing(&calls[0].arguments);
        assert_eq!(r, Some(format!("{}-1", b1.run_id)));
        let (run, pos, tool) = act::card::find_ref(&c, &runs, b2.run_id, r.as_deref().unwrap()).unwrap();
        assert_eq!((run, pos, tool.as_str()), (b1.run_id, 0, act::ADD_WORK));
        assert!(args.contains("特德·姜") && !args.contains("replace"));
        act::card::replace(&c, run, pos, &book("特德·姜")).unwrap();
        let card = act::card_of(&c, b1.run_id).unwrap().unwrap();
        assert_eq!((card.items.len(), card.items[0].fields[0].after.as_str()), (1, "特德·姜"));
        // another conversation's card can't be named
        let other = begin_run(&c, None, "x", "local:x", "X").unwrap();
        assert!(act::card::find_ref(&c, &earlier_runs(&c, other.run_id).unwrap(), other.run_id, &format!("{}-1", b1.run_id)).is_err());
    }

    #[test]
    fn failed_or_empty_replies_stay_out_of_history_and_errors_show() {
        let c = memory_db();
        let b1 = begin_run(&c, None, "a", "local:x", "X").unwrap();
        finish(&c, b1.run_id, b1.reply_id, &Outcome { state: "failed", error: Some("连不上本地模型".into()), ..Default::default() }).unwrap();
        let p = path(&c, b1.session_id).unwrap();
        assert_eq!((p[1].state.as_str(), p[1].error.as_deref()), ("failed", Some("连不上本地模型")));
        let b2 = begin_run(&c, Some(b1.session_id), "b", "local:x", "X").unwrap();
        assert_eq!(uncached(b2.request.messages()), [Msg::new("user", "a"), Msg::new("user", "b")]);
        // a cancelled reply with text is kept as context
        finish(&c, b2.run_id, b2.reply_id, &Outcome { content: "半句".into(), state: "cancelled", ..Default::default() }).unwrap();
        let b3 = begin_run(&c, Some(b1.session_id), "c", "local:x", "X").unwrap();
        assert_eq!(b3.request.messages().iter().filter(|m| m.role == "assistant").count(), 1);
    }

    #[test]
    fn checkpoint_only_while_streaming_and_finish_records_usage() {
        let c = memory_db();
        let b = begin_run(&c, None, "q", "local:x", "X").unwrap();
        checkpoint(&c, b.reply_id, "部分", "想").unwrap();
        assert_eq!(path(&c, b.session_id).unwrap()[1].content, "部分");
        finish(&c, b.run_id, b.reply_id, &Outcome { content: "全部".into(), reasoning: "想好了".into(), reasoning_ms: Some(1200), state: "completed", error: None, usage: Some((10, 20)), window: Some(8192) }).unwrap();
        checkpoint(&c, b.reply_id, "迟到的", "").unwrap(); // ignored after finishing
        let m = &path(&c, b.session_id).unwrap()[1];
        assert_eq!((m.content.as_str(), m.reasoning.as_str(), m.reasoning_ms, m.state.as_str()), ("全部", "想好了", Some(1200), "complete"));
        let (state, p, k): (String, i64, i64) = c.query_row("SELECT state, prompt_tokens, completion_tokens FROM runs", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        assert_eq!((state.as_str(), p, k), ("completed", 10, 20));
        // a run is finished once: a second finish doesn't change the run's state
        finish(&c, b.run_id, b.reply_id, &Outcome { state: "cancelled", ..Default::default() }).unwrap();
        let state: String = c.query_row("SELECT state FROM runs", [], |r| r.get(0)).unwrap();
        assert_eq!(state, "completed");
    }

    #[test]
    fn damaged_links_fall_back_to_the_newest_child() {
        let c = memory_db();
        let b = begin_run(&c, None, "q", "local:x", "X").unwrap();
        reply(&c, &b, "a");
        c.execute("UPDATE messages SET active_child_id = 9999 WHERE id = ?1", [b.user_id]).unwrap();
        c.execute("UPDATE sessions SET active_root_id = 8888", []).unwrap();
        let ids: Vec<i64> = path(&c, b.session_id).unwrap().iter().map(|m| m.id).collect();
        assert_eq!(ids, [b.user_id, b.reply_id]);
        // a cycle never loops
        c.execute("UPDATE messages SET active_child_id = ?1 WHERE id = ?2", [b.user_id, b.reply_id]).unwrap();
        assert_eq!(path(&c, b.session_id).unwrap().len(), 2);
        assert!(begin_run(&c, Some(4242), "x", "local:x", "X").is_err());
        assert!(path(&c, 4242).is_err());
    }

    fn ids(c: &Connection, s: i64) -> Vec<i64> {
        path(c, s).unwrap().iter().map(|m| m.id).collect()
    }

    #[test]
    fn regenerate_adds_a_sibling_reply_and_versions_keep_their_continuations() {
        let c = memory_db();
        let b1 = begin_run(&c, None, "q1", "local:a", "A").unwrap();
        reply(&c, &b1, "a1");
        let b2 = begin_run(&c, Some(b1.session_id), "q2", "local:a", "A").unwrap();
        reply(&c, &b2, "a2");

        // regenerate the first reply: only q1 goes to the model, q2/a2 stay on the old branch
        let r = begin_version(&c, b1.reply_id, None, "cloud:x", "X", &[], &[]).unwrap();
        assert_eq!(uncached(r.request.messages()), [Msg::new("user", "q1")]);
        assert_eq!(r.user_id, b1.user_id); // the question is not duplicated
        assert_eq!(ids(&c, b1.session_id), [b1.user_id, r.reply_id]);
        let p = path(&c, b1.session_id).unwrap();
        assert_eq!((p[1].version_index, p[1].version_count, p[1].model.as_deref()), (2, 2, Some("X")));
        reply(&c, &r, "a1 again");

        // back to version 1: its continuation (q2, a2) comes back
        assert_eq!(switch_version(&c, r.reply_id, -1).unwrap(), b1.reply_id);
        assert_eq!(ids(&c, b1.session_id), [b1.user_id, b1.reply_id, b2.user_id, b2.reply_id]);
        assert_eq!(switch_version(&c, b1.reply_id, -1).unwrap(), b1.reply_id); // no wrapping
        assert_eq!(switch_version(&c, b1.reply_id, 1).unwrap(), r.reply_id);
        assert_eq!(ids(&c, b1.session_id), [b1.user_id, r.reply_id]);
    }

    #[test]
    fn edit_adds_a_sibling_question() {
        let c = memory_db();
        let b1 = begin_run(&c, None, "第一问", "local:a", "A").unwrap();
        reply(&c, &b1, "答");
        let e = begin_version(&c, b1.user_id, Some("  改过的第一问  "), "local:a", "A", &[], &[]).unwrap();
        assert_ne!(e.user_id, b1.user_id);
        assert_eq!(uncached(e.request.messages()), [Msg::new("user", "改过的第一问")]);
        let p = path(&c, b1.session_id).unwrap();
        assert_eq!((p[0].content.as_str(), p[0].version_index, p[0].version_count), ("改过的第一问", 2, 2));

        // editing a later question keeps the earlier turns as context
        reply(&c, &e, "新答");
        let b2 = begin_run(&c, Some(b1.session_id), "第二问", "local:a", "A").unwrap();
        reply(&c, &b2, "答二");
        let e2 = begin_version(&c, b2.user_id, Some("第二问改"), "local:a", "A", &[], &[]).unwrap();
        assert_eq!(uncached(e2.request.messages()), [Msg::new("user", "改过的第一问"), Msg::new("assistant", "新答"), Msg::new("user", "第二问改")]);

        assert!(begin_version(&c, b2.user_id, Some("   "), "local:a", "A", &[], &[]).is_err());
        assert!(begin_version(&c, b2.reply_id, Some("x"), "local:a", "A", &[], &[]).is_err()); // replies aren't edited
        assert!(begin_version(&c, e2.reply_id, None, "local:a", "A", &[], &[]).is_err()); // still streaming
        assert!(begin_version(&c, b2.user_id, None, "local:a", "A", &[], &[]).is_err()); // questions aren't regenerated
    }

    #[test]
    fn the_main_conversation_has_the_persona_batches_and_only_its_last_question_changes() {
        use crate::youzi::{prompts, talk};
        let c = memory_db();
        let main = talk::main_id(&c).unwrap();
        let b1 = begin_run_in(&c, main, &["早".to_string()], "local:x", "X", &Extras::default()).unwrap();
        let sys = &b1.request.messages()[0].content;
        // 2.0 P5: the 记忆本's rules (the first meeting's while it's empty) and its pinned layer
        assert!(sys.starts_with(prompts::FLOOR) && sys.contains("你是柚子") && sys.contains(memory::RULES) && sys.contains(memory::FIRST_MEETING) && sys.contains(talk::MOOD_RULE), "{sys}");
        assert!(sys.ends_with("【记忆本 · 常驻】柚子记下的关于我的事（方括号里是编号，改、合并、挪、删时用）：\n记忆本还是空的。"), "{sys}");
        reply(&c, &b1, "早呀");
        // three lines from the queue: three questions in a row, one reply that gets them together
        let lines: Vec<String> = ["一", "二", "三"].map(String::from).to_vec();
        let b2 = begin_run_in(&c, main, &lines, "local:x", "X", &Extras::default()).unwrap();
        assert_eq!(b2.request.messages().last().unwrap(), &Msg::new("user", "一\n\n二\n\n三"));
        let p = path(&c, main).unwrap();
        assert_eq!(p.iter().map(|m| (m.role.as_str(), m.content.as_str())).collect::<Vec<_>>(), [("user", "早"), ("assistant", "早呀"), ("user", "一"), ("user", "二"), ("user", "三"), ("assistant", "")]);
        reply(&c, &b2, "都收到");
        // a schedule's result joins after it
        let joined = talk::append(&c, "定时 · 早报", "今天三件事", None).unwrap();
        // an earlier reply can't be regenerated; the last one can, and the old one goes (the joined message follows)
        assert_eq!(begin_version(&c, b1.reply_id, None, "local:x", "X", &[], &[]).unwrap_err(), "主对话里只能动最后一问");
        let r = begin_version(&c, b2.reply_id, None, "local:x", "X", &[], &[]).unwrap();
        reply(&c, &r, "再说一遍");
        let p = path(&c, main).unwrap();
        assert_eq!(p.iter().map(|m| m.id).collect::<Vec<_>>()[5..], [r.reply_id, joined]);
        assert!(p.iter().all(|m| m.version_count == 1));
        assert!(node(&c, b2.reply_id).is_err());
        // edited and resent: the old question (and its reply) go
        let e = begin_version(&c, p[4].id, Some("三，改了"), "local:x", "X", &[], &[]).unwrap();
        reply(&c, &e, "好");
        let p = path(&c, main).unwrap();
        assert_eq!(p.iter().map(|m| m.content.as_str()).collect::<Vec<_>>(), ["早", "早呀", "一", "二", "三，改了", "好", "今天三件事"]);
        assert_eq!(p[6].tag.as_deref(), Some("定时 · 早报"));
        assert!(p[6].unseen);
        talk::seen(&c).unwrap();
        assert_eq!(talk::unseen(&c), 0);
    }

    #[test]
    fn the_main_conversation_looks_back_one_page_for_pending_cards() {
        use crate::youzi::talk;
        let c = memory_db();
        let main = talk::main_id(&c).unwrap();
        let mut runs = vec![];
        for i in 0..25 {
            let b = begin_run_in(&c, main, &[format!("问{i}")], "local:x", "X", &Extras::default()).unwrap();
            reply(&c, &b, "好");
            runs.push(b.run_id);
        }
        let back = earlier_runs(&c, runs[24]).unwrap();
        assert_eq!(back.len(), talk::PAGE / 2 - 1);
        assert!(!back.contains(&runs[0]) && back.contains(&runs[23]));
    }

    fn reads() -> (usize, usize) {
        READS.with(|r| r.replace((0, 0)))
    }

    /// 2.0 review: a main conversation of thousands of messages; sending, a page, the last question read only what they use
    /// (the old whole-path walk is the reference), even after a regenerated reply moved a joined one under it.
    #[test]
    fn the_main_conversation_reads_only_its_recent_part() {
        use crate::youzi::{store, talk};
        let c = memory_db();
        let main = talk::main_id(&c).unwrap();
        let tx = Tx::begin(&c).unwrap();
        let mut parent: Option<i64> = None;
        let mut ids = vec![];
        for i in 0..3000 {
            let role = if i % 2 == 0 { "user" } else { "assistant" };
            tx.execute("INSERT INTO messages (session_id, parent_id, role, content, state) VALUES (?1, ?2, ?3, ?4, 'complete')", params![main, parent, role, format!("第 {i} 句")]).unwrap();
            let id = tx.last_insert_rowid();
            match parent {
                Some(p) => tx.execute("UPDATE messages SET active_child_id = ?1 WHERE id = ?2", [id, p]),
                None => tx.execute("UPDATE sessions SET active_root_id = ?1 WHERE id = ?2", [id, main]),
            }
            .unwrap();
            parent = Some(id);
            ids.push(id);
        }
        tx.commit().unwrap();
        // a 定时 result joined, then the last reply regenerated: the joined one now follows a reply with a larger id
        let joined = talk::append(&c, "定时 · 早报", "今天三件事", None).unwrap();
        let r = begin_version(&c, ids[2999], None, "local:x", "X", &[], &[]).unwrap();
        reply(&c, &r, "第 2999 句，重写的");
        let from = ids[2900];
        store::pref_set(&c, "talk.raw_from", &from).unwrap();
        let all = path(&c, main).unwrap();
        assert_eq!(all.iter().rev().take(2).map(|m| m.id).collect::<Vec<_>>(), [joined, r.reply_id]);
        assert_eq!(all.len(), 3001);

        // pages, as the whole path cuts them
        reads();
        let (p, more) = page(&c, main, None, talk::PAGE).unwrap();
        assert_eq!((p.as_slice(), more), (&all[all.len() - talk::PAGE..], true));
        let (n, filled) = reads();
        assert!(n <= talk::PAGE + 1 && filled == talk::PAGE, "{n} {filled}");
        assert_eq!(page(&c, main, Some(all[100].id), talk::PAGE).unwrap(), (all[60..100].to_vec(), true));
        assert_eq!(page(&c, main, Some(all[10].id), talk::PAGE).unwrap(), (all[..10].to_vec(), false));
        assert_eq!(page(&c, main, Some(all[0].id), talk::PAGE).unwrap(), (vec![], false));
        // the last question and the end, without walking
        assert_eq!(talk::last_question(&c, main).unwrap(), all.iter().rev().find(|m| m.role == "user").map(|m| m.id));
        assert_eq!(leaf(&c, main).unwrap(), Some(joined));

        // sending: the request is what the whole path gave, and only the recent part was read
        let recent: Vec<&Message> = all.iter().filter(|m| m.id >= from).collect();
        let turns = recent.iter().map(|m| turn_of(&c, m)).collect::<Result<Vec<_>, _>>().unwrap();
        let want = context::request_at(&c, main, &turns, "新的一句", Some(from)).unwrap();
        reads();
        let b = begin_run_in(&c, main, &["新的一句".to_string()], "local:x", "X", &Extras::default()).unwrap();
        let (n, filled) = reads();
        assert_eq!((b.request.history.clone(), b.request.main_from), (want.history, Some(from)));
        assert!(n <= recent.len() + 1 && filled == recent.len(), "read {n}, filled {filled} of {}", recent.len());
        // it went at the end (after the joined one)
        let q: Option<i64> = c.query_row("SELECT parent_id FROM messages WHERE id = ?1", [b.user_id], |x| x.get(0)).unwrap();
        assert_eq!(q, Some(joined));
        reply(&c, &b, "好");

        // regenerating it: its history is the path up to the question, from `from` on
        let all = path(&c, main).unwrap();
        let at = all.iter().position(|m| m.id == b.user_id).unwrap();
        let before: Vec<String> = all[..at].iter().filter(|m| m.id >= from && !m.content.trim().is_empty()).map(|m| m.content.clone()).collect();
        reads();
        let v = begin_version(&c, b.reply_id, None, "local:x", "X", &[], &[]).unwrap();
        let (n, _) = reads();
        assert_eq!(v.request.history.iter().map(|m| m.content.clone()).collect::<Vec<_>>(), before);
        assert!(n < 200, "{n}");
    }

    /// 2.0 review: a line sent while the queue isn't empty (a restart left it) goes behind the queued ones, in one batch.
    #[test]
    fn a_new_line_goes_behind_the_queue() {
        use crate::youzi::talk;
        let c = memory_db();
        let main = talk::main_id(&c).unwrap();
        talk::enqueue(&c, main, "一", &[]).unwrap();
        talk::enqueue(&c, main, "二", &[]).unwrap();
        let (b, files) = begin_after_queue(&c, main, "三", "local:x", "X", Extras::default()).unwrap();
        assert!(files.is_empty());
        assert_eq!(b.request.messages().last().unwrap().content, "一\n\n二\n\n三");
        assert_eq!(path(&c, main).unwrap().iter().map(|m| m.content.as_str()).collect::<Vec<_>>(), ["一", "二", "三", ""]);
        assert!(talk::queue(&c, main).unwrap().is_empty());
        // nothing queued: just the line
        reply(&c, &b, "好");
        let (b, _) = begin_after_queue(&c, main, "四", "local:x", "X", Extras::default()).unwrap();
        assert_eq!(b.request.messages().last().unwrap().content, "四");
    }

    /// 2.0 review: a 委派's conclusion (a tagged question) isn't mine to edit, nor the last question of mine; its reply is
    /// regenerated as the last one.
    #[test]
    fn a_conclusion_that_came_back_is_no_question_of_mine() {
        use crate::youzi::talk;
        let c = memory_db();
        let main = talk::main_id(&c).unwrap();
        let q = begin_run_in(&c, main, &["查一查".to_string()], "local:x", "X", &Extras::default()).unwrap();
        reply(&c, &q, "交给 Worker 了");
        let d = begin_run_in(&c, main, &["委派的事：查一查\n\n做完了".to_string()], "local:x", "X", &Extras { tag: Some("委派 · Worker".into()), ..Default::default() }).unwrap();
        reply(&c, &d, "Worker 做完了");
        assert_eq!(talk::last_question(&c, main).unwrap(), Some(q.user_id));
        assert_eq!(talk::last_asked(&c, main).unwrap(), Some(d.user_id));
        assert_eq!(begin_version(&c, d.user_id, Some("改"), "local:x", "X", &[], &[]).unwrap_err(), "只能修改自己的问题");
        assert_eq!(begin_version(&c, q.reply_id, None, "local:x", "X", &[], &[]).unwrap_err(), "主对话里只能动最后一问");
        let again = begin_version(&c, d.reply_id, None, "local:x", "X", &[], &[]).unwrap();
        reply(&c, &again, "再说一遍");
        // my own last question may still be changed and resent
        let e = begin_version(&c, q.user_id, Some("查一查，改了"), "local:x", "X", &[], &[]).unwrap();
        assert_eq!(e.request.prompt, "查一查，改了");
    }

    /// 2.0 review: the 记忆本's history pointing at a reply that was regenerated (or whose question was edited) leads to
    /// the new reply; the row itself stays as the undoable step wrote it.
    #[test]
    fn the_memo_history_follows_a_regenerated_reply() {
        use crate::youzi::{memory, talk};
        let c = memory_db();
        let main = talk::main_id(&c).unwrap();
        let b = begin_run_in(&c, main, &["记住我不吃香菜".to_string()], "local:x", "X", &Extras::default()).unwrap();
        let g = memory::groups(&c).unwrap()[0].id;
        let m = memory::add(&c, g, "不吃香菜", "pinned", memory::By::youzi(Some(b.reply_id))).unwrap();
        reply(&c, &b, "记下了");
        let r = begin_version(&c, b.reply_id, None, "local:x", "X", &[], &[]).unwrap();
        reply(&c, &r, "记下了。");
        assert_eq!(memory::history(&c, m).unwrap()[0].message_id, Some(r.reply_id));
        let r2 = begin_version(&c, r.reply_id, None, "local:x", "X", &[], &[]).unwrap();
        reply(&c, &r2, "好");
        assert_eq!(memory::history(&c, m).unwrap()[0].message_id, Some(r2.reply_id));
        let e = begin_version(&c, b.user_id, Some("记住我不吃香菜和葱"), "local:x", "X", &[], &[]).unwrap();
        assert_eq!(memory::history(&c, m).unwrap()[0].message_id, Some(e.reply_id));
        let row: Option<i64> = c.query_row("SELECT message_id FROM memo_history WHERE memo_id = ?1", [m], |x| x.get(0)).unwrap();
        assert_eq!(row, Some(b.reply_id));
    }

    #[test]
    fn attachments_go_with_their_own_question_in_the_main_conversation() {
        use crate::youzi::files::tests::add;
        use crate::youzi::talk;
        let c = memory_db();
        let dir = crate::db::tests::temp_dir("youzi-chat-files");
        let att = add(&c, &dir, "初稿.md", b"# Intro\nhello");
        let passage = Passage { file_id: 99, artifact_id: 98, segment_ordinal: 0, label: "别的.md · 第 1 段".into(), content: "检索到的".into(), kb: None };
        let extras = Extras { attachments: vec![att], passages: vec![passage.clone()], ..Default::default() };
        let main = talk::main_id(&c).unwrap();
        let b = begin_run_in(&c, main, &["看看".to_string()], "local:x", "X", &extras).unwrap();
        assert_eq!(b.request.sources.iter().map(|s| s.kind).collect::<Vec<_>>(), [reading::Kind::Attachment, reading::Kind::Passage]);
        assert_eq!(reading::passages_of(&c, b.run_id).unwrap(), [passage]);
        assert_eq!(path(&c, main).unwrap()[0].files.iter().map(|x| x.file.name.as_str()).collect::<Vec<_>>(), ["初稿.md"]);
        reply(&c, &b, "好");
        // the next question goes without it in the main conversation, with it in a 子对话
        let b2 = begin_run_in(&c, main, &["继续".to_string()], "local:x", "X", &Extras::default()).unwrap();
        assert!(b2.request.sources.is_empty());
        let s = begin_run(&c, None, "看看", "local:x", "X").unwrap();
        files::attach(&c, s.user_id, &[att]).unwrap();
        reply(&c, &s, "好");
        let s2 = begin_run(&c, Some(s.session_id), "继续", "local:x", "X").unwrap();
        assert_eq!(s2.request.sources.iter().map(|s| s.kind).collect::<Vec<_>>(), [reading::Kind::Attachment]);
        // a deleted copy can't be sent
        c.execute("UPDATE artifacts SET deleted_at = 'x' WHERE id = ?1", [att]).unwrap();
        let bad = Extras { attachments: vec![att], ..Default::default() };
        assert!(begin_run_in(&c, main, &["q".to_string()], "local:x", "X", &bad).unwrap_err().contains("已删除"));
    }

    #[test]
    fn memories_stay_with_the_run() {
        let c = memory_db();
        let side = crate::youzi::library::create(&c, "考官", "你是考官", None).unwrap();
        let used = vec![UsedMemory { memory_id: Some(1), content: "住在新加坡".into(), noted_on: "2026-10-01".into() }];
        let extras = Extras { memories: used.clone(), ..Default::default() };
        let b = begin_run_in(&c, side, &["天气".to_string()], "local:x", "X", &extras).unwrap();
        // 2.0 P5: a 子对话 gets no 记忆本; memories found for a run (the archive's) stay with it
        assert_eq!(b.request.messages()[0].content, "你是考官");
        reply(&c, &b, "晴");
        assert_eq!(path(&c, side).unwrap()[1].memories, used);
    }

    /// The lookup loop with the mock model (or a scripted one) over an in-memory pomelo.db.
    struct TestHost {
        pomelo: Connection,
        access: data::Access,
        /// Every request: its messages and options.
        requests: Vec<(Vec<Msg>, Options)>,
        recorded: std::cell::RefCell<Vec<(usize, usize, ToolCall, Query)>>,
        content: String,
        /// Always ask for one more lookup.
        greedy: bool,
        /// The first round asks for these.
        script: Vec<ToolCall>,
        /// 查知识库's look: images waiting for the next request; a real image to look at (else a stand-in).
        images: Vec<Image>,
        kb_image: Option<std::path::PathBuf>,
        /// Offer ASK too (a cloud model's).
        with_ask: bool,
        /// What each coming round calls.
        rounds: std::collections::VecDeque<ToolCall>,
        /// Refuse requests with tools (like a model without tool support).
        reject_tools: bool,
        /// Mock by default; the real-model harness points it at 8080.
        target: Target,
        reasoning: String,
        /// The reply's numbered sources (pomelo_search here finds by words in a search.db made from `pomelo`).
        sources: Sources,
        /// What the write tools proposed (the card), and the question they read dates from.
        proposals: Vec<act::Proposal>,
        question: String,
        /// Skills the question asks for (keys).
        asked: Vec<String>,
        /// 读文件: youzi.db with the question's files.
        youzi: Option<Connection>,
        materials: Vec<skills::files::Material>,
        /// Word 工具箱 / 文本工具箱: what they may change, the reply whose card they fill (in `youzi`).
        word_files: Vec<skills::toolbox::Editable>,
        text_files: Vec<skills::toolbox::Editable>,
        excel_files: Vec<skills::toolbox::Editable>,
        run_id: i64,
        /// 读文件's images / look: where `youzi`'s stored copies are, and how many this reply looked at.
        files_dir: Option<std::path::PathBuf>,
        looked: usize,
    }

    impl TestHost {
        /// 引擎工具 as AppHost runs them, through the installed `engine` (on the question's stored files; no ledger in
        /// mock mode, nothing paid). POMELO_MATHPIX_KEY_FILE (real_pdf_toolkit): the real Mathpix, into the shared
        /// ledger, and a quote the spend rule asks about is answered no.
        fn engine(&mut self, name: &str, arguments: &str, budget: i64) -> data::Answer {
            use skills::enginekit;
            let failed = |text: String| data::Answer { module: None, label: format!("引擎 · {name} · 没成"), state: "failed", text, records: vec![] };
            let (Some(youzi), Some(dir)) = (&self.youzi, &self.files_dir) else { return failed("没有文件".into()) };
            let Some(cat) = enginekit::installed_for_tests() else { return failed("没装 engine".into()) };
            let allowed: Vec<enginekit::Allowed> = self.materials.iter().filter_map(|m| files::path_of(youzi, dir, m.artifact).ok().map(|path| enginekit::Allowed { id: m.name.clone(), path, artifact: Some(m.artifact), kb: None })).collect();
            let cloud = matches!(self.target, Target::Cloud { .. });
            let room = MAX_IMAGES.saturating_sub(self.looked);
            let args = match enginekit::adjust(name, serde_json::from_str(arguments).unwrap_or_default(), cloud, room) {
                Ok(a) => a,
                Err(e) => return failed(e),
            };
            let file = args["file"].as_str().and_then(|f| enginekit::resolve(&allowed, f).ok()).cloned();
            let mathpix = std::env::var("POMELO_MATHPIX_KEY_FILE").ok().map(|f| {
                let lines: Vec<String> = std::fs::read_to_string(f).expect("the Mathpix key file").lines().map(|l| l.trim().rsplit('=').next().unwrap_or("").trim().to_string()).filter(|l| !l.is_empty()).collect();
                (zeroize::Zeroizing::new(lines[0].clone()), zeroize::Zeroizing::new(lines[1].clone()))
            });
            let who = if mathpix.is_some() { (enginekit::TEST_APP.to_string(), None) } else { enginekit::app_and_ledger(crate::youzi::Mode::Mock) };
            match enginekit::call_with(&cat, name, &args, &allowed, &enginekit::Keys { mathpix, tavily: None }, who, false, &|| false) {
                Ok(engine_core::runtime::Called::Done(out)) => {
                    let (a, images) = enginekit::answer(name, file.as_ref(), &allowed, &out, &mut self.sources, cloud, room, self.images.len(), budget);
                    self.looked += images.len();
                    self.images.extend(images);
                    a
                }
                Ok(engine_core::runtime::Called::Quote { why, .. }) => failed(format!("要先问用户（{}），测试里答否，没发请求。", why.unwrap_or_default())),
                Ok(engine_core::runtime::Called::Failed(e)) => enginekit::failed(name, &e),
                Err(e) => failed(e),
            }
        }

        /// 读文件's images / look as AppHost does them, on the stored copy.
        fn file_images(&mut self, arguments: &str) -> data::Answer {
            let failed = |label: String, why: String| data::Answer { module: None, label: format!("读文件 · {label}"), state: "failed", text: format!("没成：{why}"), records: vec![] };
            let args: serde_json::Value = serde_json::from_str(arguments).unwrap_or_default();
            let look = args["view"] == "look";
            if look && !matches!(self.target, Target::Cloud { .. }) {
                return failed("看图".into(), "只有云端模型能看图片".into());
            }
            if look && self.looked >= MAX_IMAGES {
                return failed("看图 · 太多了".into(), format!("这条回答已经看了 {MAX_IMAGES} 张图片，不能再看了。"));
            }
            let m = match skills::files::pick_one(&self.materials, &args) {
                Ok(m) => m.clone(),
                Err(e) => return failed("没有这个文件".into(), e),
            };
            let (Some(p), Some(dir)) = (&self.youzi, &self.files_dir) else { return failed("没有文件".into(), "没有文件".into()) };
            let data = std::fs::read(files::path_of(p, dir, m.artifact).unwrap()).unwrap();
            let ext = skills::files::ext_of(&m.name);
            if !look {
                return match crate::youzi::office::images_text(&m.name, &data, &ext) {
                    Ok(text) => data::Answer { module: None, label: format!("读文件 · 《{}》里的图片", m.name), state: "ok", text, records: vec![] },
                    Err(e) => failed(format!("《{}》", m.name), e),
                };
            }
            match crate::youzi::office::look_at(&data, &ext, &args, &std::env::temp_dir().join("pomelo-test-images")) {
                Ok((place, media_type, b64)) => {
                    let number = args["image"].as_i64().or_else(|| args["page"].as_i64()).unwrap_or(0);
                    let n = self.sources.passage(m.artifact, skills::files::IMAGE_SEGMENT + number, &format!("{} · {place}", m.name), "附件和资料", &format!("（看的是图片：{place}）"));
                    self.looked += 1;
                    self.images.push(Image { media_type, data: b64 });
                    data::Answer { module: None, label: format!("读文件 · 看《{}》{place}", m.name), state: "ok", text: format!("[{n}] 《{}》{place} 附在下面那条消息里：看了再回答，用到时标 [{n}]。", m.name), records: vec![] }
                }
                Err(e) => failed(format!("《{}》", m.name), e),
            }
        }
        fn new(pomelo: Connection, access: data::Access) -> Self {
            TestHost { pomelo, access, requests: vec![], recorded: Default::default(), content: String::new(), greedy: false, with_ask: false, rounds: Default::default(), script: vec![], images: vec![], kb_image: None, reject_tools: false, target: Target::Mock { thinking: false, bill: None }, reasoning: String::new(), sources: Sources::default(), proposals: vec![], question: String::new(), asked: vec![], youzi: None, materials: vec![], word_files: vec![], text_files: vec![], excel_files: vec![], run_id: 0, files_dir: None, looked: 0 }
        }
    }

    impl Host for TestHost {
        async fn stream(&mut self, messages: Vec<Msg>, opts: Options) -> (Result<(), String>, Round) {
            self.requests.push((messages.clone(), opts.clone()));
            let mut r = Round::default();
            if self.reject_tools && !opts.tools.is_empty() {
                return (Err(provider::failure::REQUEST.into()), r);
            }
            if !opts.no_calls {
                if let Some(call) = self.rounds.pop_front() {
                    r.calls = vec![call];
                    return (Ok(()), r);
                }
            }
            if !self.script.is_empty() && !opts.no_calls {
                r.calls = std::mem::take(&mut self.script);
                return (Ok(()), r);
            }
            if self.greedy && !opts.no_calls {
                r.calls = vec![ToolCall { id: String::new(), name: "pomelo_jobs".into(), arguments: r#"{"view":"stats"}"#.into() }];
                r.details = vec![serde_json::json!({ "type": "reasoning.encrypted", "data": format!("sig{}", self.requests.len()) })];
                return (Ok(()), r);
            }
            let res = provider::stream(self.target.clone(), messages, opts, |e| match e {
                Event::Content(t) => r.content.push_str(&t),
                Event::Reasoning(t) => r.reasoning.push_str(&t),
                Event::ToolCalls(c) => r.calls = c,
                _ => {}
            })
            .await;
            self.content.push_str(&r.content);
            self.reasoning.push_str(&r.reasoning);
            (res, r)
        }
        async fn lookup(&mut self, call: &ToolCall, budget: i64) -> data::Answer {
            match call.name.as_str() {
                // ASK: answered at once here (the Gate has its own test)
                ask::TOOL => match ask::parse(&call.arguments) {
                    Ok(q) => data::Answer { module: None, label: "问了你".into(), state: "ok", text: ask::answer_text(&q, &q.iter().map(|x| ask::Answer { picked: vec![x.options[0].clone()], other: String::new() }).collect::<Vec<_>>()).unwrap(), records: vec![] },
                    Err(e) => data::Answer { module: None, label: "没问成".into(), state: "failed", text: e, records: vec![] },
                },
                cite::SEARCH => {
                    let req = match cite::request(&self.access, &call.arguments) {
                        Ok(r) => r,
                        Err(a) => return a,
                    };
                    let s = crate::search::store::tests::memory_db();
                    for (i, src) in crate::search::sources::SOURCES.iter().enumerate().filter(|(_, x)| x.db == crate::search::sources::Db::Pomelo) {
                        crate::search::indexer::apply(&s, i, crate::search::sources::read(&self.pomelo, src).unwrap()).unwrap();
                    }
                    let mask = crate::search::query::allowed(&req.modules, &[], &self.access.hidden, self.access.cloud.then_some(&self.access.cloud_allowed[..]));
                    let exclude = crate::search::query::excluded(&data::custom_keys(&self.pomelo), &req.modules, &self.access.hidden, self.access.cloud.then_some(&self.access.cloud_allowed[..]));
                    let found = crate::search::query::found_by_words(&s, &req.text, mask, &exclude, 12).unwrap();
                    cite::results(&req.text, &crate::search::query::Answer { found, note: None }, &mut self.sources, budget)
                }
                name if skills::enginekit::is_tool(name) => self.engine(name, &call.arguments, budget),
                skills::files::TOOL if matches!(serde_json::from_str::<serde_json::Value>(&call.arguments).unwrap_or_default()["view"].as_str(), Some("images" | "look")) => self.file_images(&call.arguments),
                skills::files::TOOL => match &self.youzi {
                    Some(p) => skills::files::run(p, &self.materials, &mut self.sources, &call.arguments, budget),
                    None => data::Answer { module: None, label: "读文件 · 没有文件".into(), state: "failed", text: "没有文件".into(), records: vec![] },
                },
                skills::KB_TOOL if call.arguments.contains("files") && self.kb_image.is_some() => {
                    data::Answer { module: None, label: "知识库 · 文件（1 个）".into(), state: "ok", text: "知识库（资料）里一共 1 个文件：\n- 资料/The World This Week.png（图片，用 look 看 · 80 KB · 2026-10-18）".into(), records: vec![] }
                }
                skills::KB_TOOL if call.arguments.contains("look") => {
                    let image = match &self.kb_image {
                        Some(p) => {
                            let (media_type, data) = crate::youzi::office::image_for_model(p, "image/png", &std::env::temp_dir().join("pomelo-test-images")).unwrap();
                            Image { media_type, data }
                        }
                        None => Image { media_type: "image/png".into(), data: "iVBOR".into() },
                    };
                    self.images.push(image);
                    data::Answer { module: None, label: "知识库 · 看图《白板.png》".into(), state: "ok", text: "[1] 图片《白板.png》附在下面那条消息里".into(), records: vec![] }
                }
                skills::toolbox::WORD_TOOL | skills::toolbox::TEXT_TOOL => {
                    let word = call.name == skills::toolbox::WORD_TOOL;
                    match &self.youzi {
                        Some(p) => skills::toolbox::run(p, self.run_id, if word { &self.word_files } else { &self.text_files }, word, &call.arguments, budget).0,
                        None => data::Answer { module: None, label: "工具箱 · 没有文件".into(), state: "failed", text: "没有文件".into(), records: vec![] },
                    }
                }
                skills::toolbox::EXCEL_TOOL => match &self.youzi {
                    Some(p) => skills::toolbox::run_excel(p, self.run_id, &self.excel_files, &call.arguments, budget).0,
                    None => data::Answer { module: None, label: "工具箱 · 没有文件".into(), state: "failed", text: "没有文件".into(), records: vec![] },
                },
                cite::READ => cite::read_with(&self.access, &self.sources, &call.arguments, budget, |_, kind, id| {
                    data::record_text(&self.pomelo, data::tests::TODAY, &data::PageRef { kind: kind.into(), id }).map(|(_, t, _)| t)
                }),
                // the SKILL itself is tested in rater/qbank.rs: here what the conversation asked for, as if carded
                name if skills::qbank::category(name).is_some() => data::Answer { module: Some(data::RATER.into()), label: format!("题库 · {}（测试）", skills::qbank::category(name).unwrap_or_default()), state: "ok", text: format!("已放进确认卡片（测试，没真的出题）：{}。回答里简单说出了哪些、请用户在卡片里确认。", call.arguments), records: vec![] },
                skills::SEEKER_TOOL => match &self.youzi {
                    Some(p) => skills::seeker::run(p, crate::youzi::Mode::Mock, &self.access, &call.arguments, budget),
                    None => data::Answer { module: None, label: "Seeker 资料 · 没有".into(), state: "failed", text: "没有资料".into(), records: vec![] },
                },
                // POMELO_REAL_WEB=1: real book / film lookups (web search stays mocked)
                name if skills::is_tool(name) => {
                    let reach = skills::works::Reach { tmdb: std::env::var("POMELO_TMDB_TOKEN").ok(), contact: std::env::var("POMELO_CONTACT").ok() };
                    skills::run_with(!real_web(), None, reach, &mut self.sources, name, &call.arguments, budget).await
                }
                name if act::is_act(name) => {
                    if let Some(r) = act::refused(&self.access, name, &call.arguments) {
                        return r;
                    }
                    // `replace`: an item of this reply's card (the test's card is `proposals`)
                    let (replace, arguments) = act::replacing(&call.arguments);
                    let arguments = match act::work_to_look_up(name, &arguments) {
                        Some((module, title, hint)) => {
                            let which = if module == "books" { skills::works::Which::Books } else { skills::works::Which::Films };
                            act::with_work(&arguments, skills::works::find(which, &title, hint.as_deref(), skills::works::Reach::default(), !real_web()).await.ok().flatten().as_ref())
                        }
                        None => arguments,
                    };
                    let at = replace.as_deref().and_then(|r| r.rsplit('-').next()?.trim().parse::<usize>().ok()).filter(|n| *n >= 1 && *n <= self.proposals.len());
                    if replace.is_some() && at.is_none() {
                        return act::answer(name, Err("卡片里没有这一条".into()), false);
                    }
                    match act::propose(&self.pomelo, name, &arguments, &self.question, data::tests::TODAY) {
                        Ok(p) => {
                            let n = match at {
                                Some(n) => {
                                    self.proposals[n - 1] = p;
                                    n
                                }
                                None => {
                                    self.proposals.push(p);
                                    self.proposals.len()
                                }
                            };
                            act::answer(name, Ok((&act::card::reference(self.run_id, n as i64 - 1), n, &self.proposals[n - 1])), at.is_some())
                        }
                        Err(e) => act::answer(name, Err(e), false),
                    }
                }
                _ => data::run(&self.pomelo, &self.access, &call.name, &call.arguments, data::tests::TODAY, budget),
            }
        }
        fn record(&self, position: usize, round: usize, call: &ToolCall, q: Query) {
            self.recorded.borrow_mut().push((position, round, call.clone(), q));
        }
        fn fold_usage(&self) {}
        fn take_images(&mut self) -> Vec<Image> {
            std::mem::take(&mut self.images)
        }
    }

    fn real_web() -> bool {
        std::env::var("POMELO_REAL_WEB").as_deref() == Ok("1")
    }

    /// A window like a cloud model's (the tool definitions alone take most of a small one).
    fn ask(host: &mut TestHost, question: &str) -> Result<(), String> {
        ask_in(host, question, 131_072)
    }

    fn ask_in(host: &mut TestHost, question: &str, window: i64) -> Result<(), String> {
        ask_after(host, Request::default(), question, window)
    }

    /// `before`: earlier turns (history + what they looked up), as chat.rs builds them.
    fn ask_after(host: &mut TestHost, before: Request, question: &str, window: i64) -> Result<(), String> {
        // skills as by default (books / films automatic), plus what the question asked for
        let youzi = crate::youzi::store::tests::memory_db();
        let all: Vec<&skills::Skill> = skills::SKILLS.iter().filter(|s| skills::switch(&youzi, s.key).auto || host.asked.iter().any(|a| a == s.key)).collect();
        // POMELO_SCHEDULED=1: asked as a 定时任务 (read-only, its note in the system message)
        let scheduled = std::env::var("POMELO_SCHEDULED").as_deref() == Ok("1");
        let mut tools = data::tools(&host.access);
        if scheduled {
            tools.retain(|t| !t["function"]["name"].as_str().is_some_and(act::is_act));
        }
        tools.extend(skills::tools(&all));
        let forced: Vec<String> = all.iter().filter(|s| host.asked.iter().any(|a| a == s.key)).map(|s| s.tool.to_string()).collect();
        let writing = if scheduled { String::new() } else { act::instructions(&host.pomelo, &host.access, data::tests::TODAY).unwrap() };
        let data_text = [data::instructions(data::tests::TODAY, &host.access, skills::verifies(&all)), writing, skills::instructions(&all, &host.asked)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n");
        let mut request = Request { data: data_text, prompt: question.into(), ..before };
        if scheduled {
            let rule = crate::youzi::schedule::Rule { every: "week".into(), day: Some(1), month: None, at: "09:00".into() };
            request.system = crate::youzi::schedule::note("每周回顾", &rule, &format!("{} 09:00", data::tests::TODAY));
        }
        host.question = question.into();
        let access = host.access.clone();
        request.with_lookups(|q| access.may_send(q));
        // POMELO_PAGE='jobs:job:甲公司' (module:kind:title words): asked in the 小窗 on that record
        if let Some(spec) = std::env::var("POMELO_PAGE").ok().filter(|_| request.history.is_empty()) {
            let parts: Vec<&str> = spec.splitn(3, ':').collect();
            let id: i64 = host.pomelo.query_row("SELECT id FROM jobs WHERE company LIKE '%' || ?1 || '%' LIMIT 1", [parts.get(2).copied().unwrap_or("")], |r| r.get(0)).unwrap_or(0);
            let ctx = data::PageContext { module: parts[0].into(), page: Some("投递".into()), record: Some(data::PageRef { kind: parts.get(1).copied().unwrap_or("job").into(), id }), ..Default::default() };
            request.page = data::page_query(&host.pomelo, &host.access, data::tests::TODAY, &ctx);
            request.with_page(|q| access.may_send(q));
        }
        let mut tools = tools;
        if host.with_ask {
            tools.push(ask::tool());
        }
        let messages = request.messages_with(0, question);
        let est = |s: &str| context::estimate(s);
        let cost = est(&serde_json::to_string(&tools).unwrap()) + TOOLS_OVERHEAD;
        let used = context::PROMPT_OVERHEAD + messages.iter().map(|m| est(&m.content) + context::PER_MESSAGE).sum::<i64>();
        tauri::async_runtime::block_on(answer_with_lookups(host, &tools, &forced, question, cost, &Counter::for_target(&host.target), &request, messages, window, used))
    }

    pub(crate) fn real_pomelo() -> Connection {
        real_db()
    }

    /// The real import files (local only) with made-up finance and jobs around 2026-10-12.
    fn real_db() -> Connection {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../prototype");
        let mut c = crate::db::tests::memory_db();
        let scratch = crate::db::tests::temp_dir("real-llm");
        for f in ["pomelo-import.json", "todo-import.json", "jobs-import.json", "notes-import.json"] {
            if let Ok(text) = std::fs::read_to_string(dir.join(f)) {
                crate::transfer::apply(&mut c, &text, true, &scratch).unwrap();
            }
        }
        data::tests::seed_jobs(&c);
        data::tests::seed_finance(&c);
        seed_more(&c);
        c
    }

    /// Made-up data only (what a cloud model may be sent in a test).
    fn made_up_db() -> Connection {
        let c = crate::db::tests::memory_db();
        data::tests::seed_jobs(&c);
        data::tests::seed_finance(&c);
        seed_more(&c);
        c
    }

    /// What the import files lack for the seven questions: holdings, recent task activity, a trip.
    fn seed_more(c: &Connection) {
        use crate::modules::{finance, packing, todo};
        let v = |j: serde_json::Value| j;
        let ib = finance::create_account(c, serde_json::from_value(v(serde_json::json!({ "name": "盈透", "kind": "broker", "currency": "USD" }))).unwrap()).unwrap().id;
        let h = |n: &str, q: f64, p: f64| -> finance::HoldingInput { serde_json::from_value(serde_json::json!({ "name": n, "quantity": q, "price": p })).unwrap() };
        finance::save_holdings(c, ib, "2026-05-01", &[h("VOO", 10.0, 480.0), h("AAPL", 20.0, 190.0)]).unwrap();
        finance::save_holdings(c, ib, "2026-10-01", &[h("VOO", 12.0, 530.0), h("AAPL", 20.0, 170.0), h("NVDA", 5.0, 150.0)]).unwrap();
        let bal = |id: i64, amount: i64| -> finance::BalanceInput { serde_json::from_value(serde_json::json!({ "accountId": id, "amount": amount })).unwrap() };
        let usd = |r: f64| -> finance::RateInput { serde_json::from_value(serde_json::json!({ "currency": "USD", "rate": r })).unwrap() };
        finance::save_balances(c, "2026-05-01", &[bal(ib, 860_000)], &[usd(7.2)]).unwrap();
        finance::save_balances(c, "2026-10-01", &[bal(ib, 1_051_000)], &[usd(7.1)]).unwrap();

        let g = todo::create_group(c, "毕业").unwrap().id;
        let goal = |name: &str| todo::create_goal(c, serde_json::from_value(serde_json::json!({ "groupId": g, "name": name, "endDate": "2026-12-31" })).unwrap()).unwrap().id;
        let (thesis, gym) = (goal("论文初稿"), goal("考雅思"));
        let task = |title: &str, goal: Option<i64>, due: Option<&str>| todo::create_task_on(c, serde_json::from_value(serde_json::json!({ "groupId": g, "goalId": goal, "title": title, "dueDate": due })).unwrap(), "2026-09-01").unwrap().id;
        for (t, day) in [("读完三篇相关文献", "2026-10-06"), ("整理实验数据", "2026-10-08"), ("和导师开会", "2026-10-09")] {
            let id = task(t, Some(thesis), None);
            todo::set_done_on(c, id, true, day).unwrap();
            c.execute("UPDATE todo_tasks SET done_at = ?1 WHERE id = ?2", (format!("{day}T06:00:00Z"), id)).unwrap();
        }
        task("交开题报告", Some(thesis), Some("2026-10-01"));
        task("背单词 List 5", Some(gym), Some("2026-09-20"));
        let old = task("整理书架", None, None);
        c.execute("UPDATE todo_tasks SET created_at = '2026-08-20T04:00:00Z' WHERE id = ?1", [old]).unwrap();

        if let Some(tp) = packing::templates(c).unwrap().first() {
            let trip = packing::create_trip(c, serde_json::from_value(serde_json::json!({ "name": "东京五天", "departOn": "2026-10-24" })).unwrap(), Some(tp.id)).unwrap().id;
            for it in packing::items(c, packing::List::Trip, trip).unwrap().into_iter().take(3) {
                packing::delete_item(c, packing::List::Trip, it.id).unwrap();
            }
        }
    }

    /// The real local model (8080) through the lookup loop: what it looked up and what it said.
    /// Opt-in: POMELO_REAL_LLM=1 [POMELO_MODEL=qwen3.5-9b] [POMELO_AS_CLOUD=1] [POMELO_ASK='问题1|问题2']
    ///   cargo test real_local_model -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_local_model() {
        let cloud = cloud_target();
        if std::env::var("POMELO_REAL_LLM").as_deref() != Ok("1") && cloud.is_none() {
            return;
        }
        let model = std::env::var("POMELO_MODEL").unwrap_or_else(|_| "qwen3.5-9b".into());
        let window = match &cloud {
            Some((_, w)) => *w,
            None => tauri::async_runtime::block_on(provider::local_window()).unwrap_or(16384),
        };
        // '|' separates conversations, '>>' follow-ups in one conversation
        let asks = std::env::var("POMELO_ASK").unwrap_or_else(|_| "这周该跟进哪些投递|总资产这半年怎么变的".into());
        for conversation in asks.split('|') {
            let mut access = data::Access::default();
            if std::env::var("POMELO_AS_CLOUD").as_deref() == Ok("1") {
                access = data::Access { cloud: true, cloud_allowed: data::MODULES.iter().filter(|m| m.key != "finance").map(|m| m.key.to_string()).collect(), ..access };
            }
            // a cloud model gets made-up data only (the import files are real)
            let mut h = TestHost::new(if cloud.is_some() { made_up_db() } else { real_db() }, access);
            // a made-up note to change (the real ones aren't read here)
            h.pomelo.execute("INSERT INTO notes (content, created_at) VALUES ('周末去看了两套房，押一付三，月租 4500。#租房', '2026-10-11T03:00:00.000Z')", []).unwrap();
            h.target = cloud.as_ref().map_or_else(|| Target::Local { model: model.clone() }, |c| c.0.clone());
            h.asked = std::env::var("POMELO_SKILLS").map(|s| s.split(',').map(String::from).collect()).unwrap_or_default();
            let mut before = Request::default();
            for q in conversation.split(">>") {
                (h.requests, h.content, h.reasoning) = (vec![], String::new(), String::new());
                h.recorded.borrow_mut().clear();
                let t = std::time::Instant::now();
                let proposed = h.proposals.len();
                let r = ask_after(&mut h, before.clone(), q, window);
                println!("\n==================== {q}  ({:.1}s, {} requests, {r:?})", t.elapsed().as_secs_f64(), h.requests.len());
                for (_, round, call, q) in h.recorded.borrow().iter() {
                    println!("  [{round}] {} {} → {} ({})", call.name, call.arguments, q.label, q.state);
                    if std::env::var("POMELO_SHOW").as_deref() == Ok("1") {
                        println!("{}", q.result);
                    }
                }
                for p in &h.proposals[proposed..] {
                    for c in &p.choices {
                        let fields: Vec<String> = c.fields.iter().map(|f| match &f.before { Some(b) => format!("{} {b} → {}", f.label, f.after), None => format!("{} {}", f.label, f.after) }).collect();
                        println!("  ▸ 卡片 {}：{}  [{}]", p.label, c.title, fields.join("；"));
                    }
                }
                println!("--- reasoning: {} chars\n{}", h.reasoning.chars().count(), h.content);
                // this turn joins the history with what it looked up
                let queries: Vec<Query> = h.recorded.borrow().iter().map(|r| r.3.clone()).collect();
                before.history.push(Msg::new("user", q));
                if !queries.is_empty() {
                    before.looked.push((before.history.len() - 1, queries));
                }
                before.history.push(Msg::new("assistant", &h.content));
            }
        }
    }

    /// 读文件 with the real local model: a long made-up manual goes as its outline and the passages that
    /// share words with the question; the answer is in a chapter only the outline points to.
    ///   POMELO_REAL_LLM=1 [POMELO_THINK=1] [POMELO_ASK='问题1|问题2'] cargo test real_read_file -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_read_file() {
        if std::env::var("POMELO_REAL_LLM").as_deref() != Ok("1") {
            return;
        }
        let model = std::env::var("POMELO_MODEL").unwrap_or_else(|_| "qwen3.5-9b".into());
        let window = tauri::async_runtime::block_on(provider::local_window()).unwrap_or(16384);
        let topics = ["垃圾分类", "快递代收", "停车位", "电梯维保", "水电缴费", "宠物管理", "装修报备", "访客登记", "消防通道", "绿化养护", "噪音投诉", "公共维修"];
        let mut manual = String::from("# 物业手册\n\n这是小区物业整理的住户手册，按章节列出常见事项。\n\n");
        for i in 1..=60 {
            let (title, body) = match i {
                47 => ("进不了门怎么办".to_string(), "如果把自己关在门外，先别着急：工作日 8 点到 20 点可以到物业前台借备用门卡；夜里打值班的王师傅电话 138-0000-4827，他十五分钟内会到。换锁需要带身份证到前台登记。".to_string()),
                52 => ("年底大扫除".to_string(), "每年 12 月 20 日前后，物业会安排外墙清洗和楼道消毒，届时请关好窗户，阳台上不要晾衣服。".to_string()),
                _ => (format!("{}（{}）", topics[i % topics.len()], i), format!("关于{}的规定：请住户按照物业公告执行，有疑问可在工作时间咨询前台。", topics[i % topics.len()]).repeat(6)),
            };
            manual.push_str(&format!("## 第 {i} 章 · {title}\n\n{body}\n\n"));
        }
        let asks = std::env::var("POMELO_ASK").unwrap_or_else(|_| "我把自己锁在外面了，大半夜该找谁？|年底物业会做什么，我要注意什么？".into());
        for q in asks.split('|') {
            let youzi = crate::youzi::store::tests::memory_db();
            let dir = crate::db::tests::temp_dir("real-read-file");
            let a = files::tests::add(&youzi, &dir, "物业手册.md", manual.as_bytes());
            let sources = reading::sources(&youzi, &[], &[a], &[], &[]).unwrap();
            let total: i64 = sources.iter().map(|s| context::estimate(&s.content)).sum();
            let (directory, picked) = skills::files::excerpts(&youzi, q, &sources, window / 3).unwrap();
            println!("\n==================== {q}\nmanual ≈ {total} tokens, window {window}; picked: {:?}", picked.iter().map(|p| p.label.clone()).collect::<Vec<_>>());
            let prompt = reading::prompt(&skills::files::long_prompt(q, &directory), &picked);
            let mut h = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
            h.target = Target::Local { model: model.clone() };
            h.materials = skills::files::materials(&sources);
            h.youzi = Some(youzi);
            h.sources = Sources::of_material(&picked);
            let tools = vec![skills::files::tool()];
            let think = std::env::var("POMELO_THINK").as_deref() == Ok("1");
            let request = Request { data: skills::instructions(&[skills::skill(skills::FILES).unwrap()], &[]), prompt: prompt.clone(), thinking: think, ..Request::default() };
            let messages = request.messages_with(0, &prompt);
            let cost = context::estimate(&serde_json::to_string(&tools).unwrap()) + TOOLS_OVERHEAD;
            let used: i64 = messages.iter().map(|m| context::estimate(&m.content) + context::PER_MESSAGE).sum();
            let counter = Counter::for_target(&h.target);
            let t = std::time::Instant::now();
            let r = tauri::async_runtime::block_on(answer_with_lookups(&mut h, &tools, &[], q, cost, &counter, &request, messages, window, used));
            println!("({:.1}s, {} requests, {r:?})", t.elapsed().as_secs_f64(), h.requests.len());
            for (_, round, call, a) in h.recorded.borrow().iter() {
                println!("  [{round}] {} {} → {} ({})", call.name, call.arguments, a.label, a.state);
            }
            println!("--- answer (cites {:?})\n{}", cite::cited(&h.content, &h.sources.0), h.content);
        }
    }

    /// A case of real_toolbox: files (name, bytes, in the 知识库 rather than attached) and the
    /// questions of one conversation ('>>' between them).
    struct TbCase {
        name: &'static str,
        files: Vec<(String, Vec<u8>, bool)>,
        ask: String,
    }

    /// A .docx made by macOS (TextEdit's writer) from HTML: another program's XML than ours.
    fn cocoa_docx(dir: &std::path::Path, name: &str, html: &str) -> Vec<u8> {
        let src = dir.join(format!("{name}.html"));
        let out = dir.join(format!("{name}.docx"));
        std::fs::write(&src, html).unwrap();
        let ok = std::process::Command::new("textutil").args(["-convert", "docx", "-output"]).arg(&out).arg(&src).status().unwrap();
        assert!(ok.success());
        std::fs::read(&out).unwrap()
    }

    fn toolbox_cases(dir: &std::path::Path) -> Vec<TbCase> {
        let make = dir.join("made");
        std::fs::create_dir_all(&make).unwrap();
        let report = cocoa_docx(&make, "report", r#"<html><body>
<h1>SA62 Week 4 Report</h1>
<p><b>Name:</b> Alex Chen&nbsp;&nbsp;<b>Mentor:</b> Dr. Wang</p>
<p><b>1. Work Completed</b></p>
<ul><li>Finished the data-cleaning scripts for the FX-trading RPA project.</li><li>Joined three requirement meetings with the business users and wrote the minutes.</li><li>Fixed two bugs in the reconciliation bot reported by the operations team.</li></ul>
<p><b>2. Milestones to Be Met</b></p>
<ul><li>Complete the private-banking FX-trading RPA project and confirm completion with the mentor and business users.</li><li>Complete the carried-over AI-training deck support and the AI-platform usage data analysis.</li><li>Confirm next-stage RPA tasks and priorities with the mentor.</li></ul>
<p><b>3. Problems and Support Needed</b></p>
<p>The test environment was down for two days, which delayed <i>user acceptance testing</i>. I need access to the new <u>staging server</u> before Friday.</p>
<table border="1"><tr><td>Task</td><td>Status</td></tr><tr><td>Data cleaning</td><td>Done</td></tr><tr><td>UAT</td><td>Delayed</td></tr></table>
<p>Thanks for your support this week.</p>
</body></html>"#);
        let resume = crate::youzi::word::markdown_to_docx("# 张小柚\n\n三年产品经验，负责过两个 App 从零到上线。我擅长和工程师一起把模糊的需求拆成能做的小步。\n\n## 工作经历\n\n**柚子科技** · 产品经理 · 2023–2026\n\n- 负责记账 App 的会员体系，付费转化提升 30%。\n- 带三个人的小组做用户访谈。\n\n## 技能\n\n熟悉数据分析，会用一点 SQL。\n\n| 技能 | 程度 |\n|---|---|\n| SQL | 熟练 |\n| Figma | 一般 |\n\n## 其他\n\n爱好：跑步、做饭。\n\n以上信息真实有效。", &[]).unwrap();
        let letter = crate::youzi::word::markdown_to_docx("# 求职信\n\n您好：\n\n我在招聘网站上看到贵公司招聘产品经理，很感兴趣。我有三年产品经验，做过记账和健身两个 App。\n\n我希望能加入贵公司，和团队一起把产品做好。期待您的回复。\n\n张小柚\n\n2026 年 10 月 19 日", &[]).unwrap();
        let mut long = String::from("# 客户服务手册\n\n");
        for i in 1..=90 {
            long.push_str(&format!("第 {i} 条：客户来电时，先确认客户的姓名和订单号；{}。\n\n", ["客户情绪激动时先道歉", "客户要求退款时按流程登记", "客户投诉物流时联系仓库", "客户询问发票时转财务"][i % 4]));
        }
        let manual = crate::youzi::word::markdown_to_docx(&long, &[]).unwrap();
        let plan = crate::youzi::word::markdown_to_docx("# 十月计划\n\n| 项目 | 负责人 | 截止 |\n|---|---|---|\n| 官网改版 |  |  |\n| 年度总结 | 小王 | 10 月 25 日 |\n| 招聘 |  |  |\n\n有问题找小王。", &[]).unwrap();
        let questionnaire = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/archive/Questionnaire-round7.docx")).unwrap();
        let notes = "# 周末计划\n\n周六上午去超市，买牛奶、鸡蛋、面包。\n\n周六下午 打扫房间 洗衣服 给妈妈打电话\n\n周日看一部电影。\n\n（这段是草稿，可以删掉）\n".as_bytes().to_vec();
        let crlf = "第一段：这周的工作很多。\r\n\r\n第二段：周三之前要交季度报告，需要和财务确认数字。\r\n\r\n第三段：周五团建。\r\n".as_bytes().to_vec();
        let budget = crate::youzi::excel::tests::sample_xlsx();
        let f = |n: &str, b: &Vec<u8>, kb: bool| (n.to_string(), b.clone(), kb);
        vec![
            TbCase { name: "translate", files: vec![f("SA62_Week4_Report.docx", &report, false)], ask: "把这份周报翻译成中文，格式不要变".into() },
            TbCase { name: "translate-file", files: vec![f("SA62_Week4_Report.docx", &report, false)], ask: "把这份 Word 直接改成中文版，格式不要变".into() },
            TbCase { name: "format", files: vec![f("简历.docx", &resume, false)], ask: "简历里：第一段的第一句加粗；「其他」改成「兴趣爱好」；在「熟悉数据分析」那段后面加一段「英语：CET-6，能读英文文档」；删掉最后一段「以上信息真实有效」".into() },
            TbCase { name: "kb", files: vec![f("求职信.docx", &letter, true)], ask: "知识库里那封求职信，把开头的称呼改成「尊敬的招聘经理：」，结尾那句写得更正式一点".into() },
            TbCase { name: "table", files: vec![f("简历.docx", &resume, false)], ask: "把简历表格里 Figma 的程度改成熟练".into() },
            TbCase { name: "table-fill", files: vec![f("十月计划.docx", &plan, false)], ask: "表格里空着的负责人都填成我（张小柚），空着的截止日期都写 10 月 31 日".into() },
            TbCase { name: "long", files: vec![f("客户服务手册.docx", &manual, false)], ask: "把这份手册里所有的「客户」都改成「用户」".into() },
            TbCase { name: "create", files: vec![], ask: "帮我写一份东京三天的行程（每天上午、下午、晚上），存成 Word".into() },
            TbCase { name: "two", files: vec![f("简历.docx", &resume, false), f("求职信.docx", &letter, false)], ask: "求职信里的「三年产品经验」改成「三年多产品经验」".into() },
            TbCase { name: "word-made", files: vec![f("问卷.docx", &questionnaire, false)], ask: "把问卷 0.3 题的题目改短一点，再把 1.2 题第二个选项的说明改得更清楚".into() },
            TbCase { name: "md", files: vec![f("周末计划.md", &notes, false)], ask: "把周六下午那段改成列表，删掉最后那段草稿".into() },
            TbCase { name: "crlf", files: vec![f("周报.txt", &crlf, false)], ask: "第二段写得更口语一点".into() },
            TbCase { name: "followup", files: vec![f("求职信.docx", &letter, false)], ask: "求职信第二段写得更具体一点>>第三段也改一下，语气更自信".into() },
            TbCase { name: "advice", files: vec![f("简历.docx", &resume, false)], ask: "帮我看看这份简历有什么问题".into() },
            // Excel 工具箱: 预算 表 is 十月预算 (merged title), a header, 房租 / 水电 / 网费 with a shared formula and a 合计
            TbCase { name: "excel-cells", files: vec![f("十月预算.xlsx", &budget, false)], ask: "预算表里房租改成 3200，网费的日期改成 10 月 25 日".into() },
            TbCase { name: "excel-rows", files: vec![f("十月预算.xlsx", &budget, false)], ask: "在网费后面加一行：物业费 150，日期 10 月 28 日，两倍那一格照上面的公式算；再把水电那一行删掉".into() },
            TbCase { name: "excel-formula", files: vec![f("十月预算.xlsx", &budget, false)], ask: "合计下面加一行「平均」，用公式算房租、水电、网费三项金额的平均".into() },
            TbCase { name: "excel-kb", files: vec![f("十月预算.xlsx", &budget, true)], ask: "知识库里的十月预算，把网费的比例填成 5%".into() },
            TbCase { name: "excel-new", files: vec![], ask: "把东京三天的预算列成表存成 Excel：每天住宿、交通、吃饭各多少（日元），最后一行用公式算合计".into() },
            TbCase { name: "excel-read", files: vec![f("十月预算.xlsx", &budget, false)], ask: "这份预算一共多少钱？最贵的是哪一项？".into() },
        ]
    }

    fn short(s: &str, n: usize) -> String {
        let one = s.replace('\n', "⏎");
        if one.chars().count() > n { format!("{}…", one.chars().take(n).collect::<String>()) } else { one }
    }

    fn run_toolbox_case(target: &Target, window: i64, dir: &std::path::Path, case: TbCase) {
        let here = dir.join(case.name);
        std::fs::create_dir_all(here.join("资料")).unwrap();
        let youzi = memory_db();
        let (mut ids, mut kb_word, mut kb_text, mut kb_excel) = (vec![], vec![], vec![], vec![]);
        for (name, bytes, kb) in &case.files {
            let path = if *kb { here.join("资料").join(name) } else { here.join(name) };
            std::fs::write(&path, bytes).unwrap();
            if *kb {
                let e = skills::toolbox::Editable { name: format!("资料/{name}"), path: path.display().to_string(), from: "知识库 · 测试".into() };
                if name.ends_with(".docx") {
                    kb_word.push(e)
                } else if name.ends_with(".xlsx") {
                    kb_excel.push(e)
                } else {
                    kb_text.push(e)
                }
            } else {
                let a = files::tests::add(&youzi, &here.join("store"), name, bytes);
                files::remember_source(&youzi, a, &path).unwrap();
                ids.push(a);
            }
        }
        let sources = reading::sources(&youzi, &[], &ids, &[], &[]).unwrap();
        let mut word = skills::toolbox::editable(&youzi, None, &sources, None, None, true);
        word.extend(kb_word);
        let mut text = skills::toolbox::editable(&youzi, None, &sources, None, None, false);
        text.extend(kb_text);
        let mut excel = skills::toolbox::editable_excel(&youzi, None, &sources, None);
        excel.extend(kb_excel);
        // POMELO_TB_DUMP=1: how the files read (paragraphs as the model gets them), nothing asked
        if std::env::var("POMELO_TB_DUMP").as_deref() == Ok("1") {
            for (f, w) in word.iter().map(|f| (f, true)).chain(text.iter().map(|f| (f, false))) {
                let rid = begin_run(&youzi, None, "x", "cloud:test", "Test").unwrap().run_id;
                println!("
==== [{}] {}
{}", case.name, f.name, skills::toolbox::run(&youzi, rid, std::slice::from_ref(f), w, r#"{"view":"read"}"#, 100_000).0.text);
            }
            return;
        }
        let mut h = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
        h.target = target.clone();
        h.materials = skills::files::materials(&sources);
        h.word_files = word;
        h.text_files = text.clone();
        h.excel_files = excel;
        let mut keys = vec![skills::BOOKS, skills::FILMS, skills::WORD, skills::EXCEL];
        if !text.is_empty() {
            keys.push(skills::TEXT);
        }
        if !h.materials.is_empty() {
            keys.push(skills::FILES);
        }
        let all: Vec<&skills::Skill> = keys.iter().filter_map(|k| skills::skill(k)).collect();
        let mut tools = data::tools(&h.access);
        tools.extend(skills::tools(&all));
        let thinking = std::env::var("POMELO_THINK").as_deref() == Ok("1");
        let skilled = format!("{}\n{}\n{}", skills::instructions(&all, &[]), skills::toolbox::note(&tools, &h.word_files, &h.text_files), skills::toolbox::excel_note(&tools, &h.excel_files));
        let data_text = [data::instructions(data::tests::TODAY, &h.access, skills::verifies(&all)), act::instructions(&h.pomelo, &h.access, data::tests::TODAY).unwrap(), skilled].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n");
        h.youzi = Some(youzi);
        let mut before = Request::default();
        for (turn, q) in case.ask.split(">>").enumerate() {
            let p = h.youzi.as_ref().unwrap();
            h.run_id = begin_run(p, None, q, "cloud:test", "Test").unwrap().run_id;
            let shown: Vec<reading::Source> = sources.iter().cloned().map(|mut s| { s.earlier = turn > 0; s }).collect();
            let prompt = reading::prompt(q, &shown);
            let request = Request { data: data_text.clone(), prompt: prompt.clone(), thinking, ..before.clone() };
            let messages = request.messages_with(0, &prompt);
            let cost = context::estimate(&serde_json::to_string(&tools).unwrap()) + TOOLS_OVERHEAD;
            let used = context::PROMPT_OVERHEAD + messages.iter().map(|m| context::estimate(&m.content) + context::PER_MESSAGE).sum::<i64>();
            (h.requests, h.content, h.reasoning) = (vec![], String::new(), String::new());
            h.recorded.borrow_mut().clear();
            let t = std::time::Instant::now();
            let counter = Counter::for_target(&h.target);
            let r = tauri::async_runtime::block_on(answer_with_lookups(&mut h, &tools, &[], q, cost, &counter, &request, messages, window, used));
            println!("\n==================== [{}] {q}  ({:.1}s, {} requests, {r:?})", case.name, t.elapsed().as_secs_f64(), h.requests.len());
            for (_, round, call, a) in h.recorded.borrow().iter() {
                println!("  [{round}] {} {} → {} ({})", call.name, short(&call.arguments, 160), a.label, a.state);
                if a.state != "ok" || std::env::var("POMELO_SHOW").as_deref() == Ok("1") {
                    println!("      {}", short(&a.result, 400));
                }
            }
            println!("--- answer ({} chars reasoning)\n{}", h.reasoning.chars().count(), h.content.trim());
            let p = h.youzi.as_ref().unwrap();
            match work::edit_of(p, h.run_id).unwrap() {
                None => println!("--- no card"),
                Some(card) if card.kind == work::NEW_EXCEL => {
                    println!("--- card: 新建 {}\n{}", card.name, card.items.first().map(|i| i.after.as_str()).unwrap_or(""));
                    let saved = work::create_word(p, h.run_id, &here.display().to_string(), "").unwrap();
                    let b = crate::youzi::excel::Book::open(&std::fs::read(&saved.path).unwrap()).unwrap();
                    println!("    saved {}\n    {}\n{}", saved.path, b.outline(), b.read_rows(b.first_sheet(), 1, 40, "", 4000).unwrap().1);
                }
                Some(card) if card.kind == work::EXCEL => {
                    println!("--- card: {} ({} items)", card.name, card.items.len());
                    for it in &card.items {
                        println!("    {}: {} ⟶ {}", it.label.as_deref().unwrap_or(""), short(&it.before, 100), short(&it.after, 140));
                    }
                    let positions: Vec<i64> = card.items.iter().map(|i| i.position).collect();
                    match work::write(p, h.run_id, &positions) {
                        Err(e) => println!("    ✗ write failed: {e}"),
                        Ok(_) => {
                            let b = crate::youzi::excel::Book::open(&std::fs::read(&card.path).unwrap()).unwrap();
                            println!("    written:\n    {}\n{}", b.outline(), b.read_rows(b.first_sheet(), 1, 40, "", 4000).unwrap().1);
                        }
                    }
                }
                Some(card) if card.kind == work::NEW_WORD => {
                    println!("--- card: 新建 {}", card.name);
                    let saved = work::create_word(p, h.run_id, &here.display().to_string(), "").unwrap();
                    let doc = crate::youzi::word::read_docx(&std::fs::read(&saved.path).unwrap()).unwrap();
                    println!("    saved {} ({} paragraphs): {}", saved.path, doc.items.len(), doc.items.iter().take(6).map(|i| short(&i.text, 40)).collect::<Vec<_>>().join(" | "));
                }
                Some(card) => {
                    println!("--- card: {} ({}, {} items)", card.name, card.kind, card.items.len());
                    for it in &card.items {
                        println!("    第 {} 段: {}\n        ⟶ {}", it.paragraph, short(&it.before, 120), short(&it.after, 160));
                    }
                    let positions: Vec<i64> = card.items.iter().map(|i| i.position).collect();
                    match work::write(p, h.run_id, &positions) {
                        Err(e) => println!("    ✗ write failed: {e}"),
                        Ok(_) => {
                            let doc = work::read(std::path::Path::new(&card.path)).unwrap();
                            let now: Vec<&str> = doc.items.iter().map(|(t, _)| t.trim_end()).collect();
                            let mut bad = 0;
                            for it in &card.items {
                                for piece in it.after.split("\n\n").map(|x| x.trim_matches('\n')).filter(|x| !x.trim().is_empty()) {
                                    if !now.contains(&piece) {
                                        bad += 1;
                                        println!("    ✗ not in the file as written: {}", short(piece, 120));
                                    }
                                }
                            }
                            let opens = std::process::Command::new("textutil").args(["-convert", "txt", "-stdout"]).arg(&card.path).output().map(|o| o.status.success()).unwrap_or(false);
                            println!("    written: {} paragraphs now, {} mismatches, opens in textutil: {opens} ({})", doc.items.len(), bad, card.path);
                        }
                    }
                }
            }
            let queries: Vec<Query> = h.recorded.borrow().iter().map(|r| r.3.clone()).collect();
            before.history.push(Msg::new("user", q));
            if !queries.is_empty() {
                before.looked.push((before.history.len() - 1, queries));
            }
            before.history.push(Msg::new("assistant", &h.content));
        }
    }

    /// A real cloud model for the opt-in tests: POMELO_CLOUD_KEY_FILE=<a file holding the key>
    /// [POMELO_CLOUD_SERVICE=deepseek|meta|openai|anthropic|google|aliyun] [POMELO_CLOUD_MODEL=<api model>]
    /// [POMELO_CLOUD_WINDOW=<context>] [POMELO_CLOUD_MAX_OUT=<max output>]. Never the keychain.
    pub(crate) fn cloud_target() -> Option<(Target, i64)> {
        let f = std::env::var("POMELO_CLOUD_KEY_FILE").ok()?;
        let key = std::fs::read_to_string(f).expect("the key file").trim().to_string();
        let mut m = crate::youzi::cloud::defaults().remove(0);
        use crate::youzi::cloud::Service;
        // its 思考强度: POMELO_CLOUD_EFFORTS=low,high,max [POMELO_CLOUD_DEFAULT_EFFORT=max]
        if let Ok(list) = std::env::var("POMELO_CLOUD_EFFORTS") {
            m.efforts = list.split(',').map(str::to_string).collect();
        }
        m.default_effort = std::env::var("POMELO_CLOUD_DEFAULT_EFFORT").ok();
        let service = match std::env::var("POMELO_CLOUD_SERVICE").as_deref() {
            Ok("meta") => Some(Service::Meta),
            Ok("openai") => Some(Service::OpenAi),
            Ok("anthropic") => Some(Service::Anthropic),
            Ok("google") => Some(Service::Google),
            Ok("aliyun") => Some(Service::Aliyun),
            _ => None,
        };
        if let Some(s) = service {
            m.service = s;
            (m.context_window, m.max_output_tokens) = (262_144, 32_768);
        }
        if let Ok(api) = std::env::var("POMELO_CLOUD_MODEL") {
            (m.id, m.name, m.api_model) = ("test".into(), api.clone(), api);
        }
        if let Some(w) = std::env::var("POMELO_CLOUD_WINDOW").ok().and_then(|w| w.parse().ok()) {
            m.context_window = w;
        }
        if let Some(n) = std::env::var("POMELO_CLOUD_MAX_OUT").ok().and_then(|w| w.parse().ok()) {
            m.max_output_tokens = n;
        }
        // a model that can't stop thinking (Muse) or can't think
        match std::env::var("POMELO_CLOUD_THINK").as_deref() {
            Ok("always") => m.thinking = crate::youzi::cloud::Think::Always,
            Ok("never") => m.thinking = crate::youzi::cloud::Think::Never,
            _ => {}
        }
        let w = m.context_window;
        Some((Target::Cloud { model: m, key }, w))
    }

    /// 查知识库's look with a real cloud model: a made-up page as a PNG in the 知识库; it should list,
    /// look, and say what the image shows (see cloud_target for the switches).
    ///   POMELO_CLOUD_KEY_FILE=… cargo test real_kb_image -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_kb_image() {
        let Some((target, window)) = cloud_target() else { return };
        let dir = crate::db::tests::temp_dir("real-kb-image");
        let pdf = dir.join("page.pdf");
        std::fs::write(&pdf, crate::youzi::pdf::tests::sample_pdf(&["The World This Week: the central bank held rates at 4.25%. A heatwave closed schools in Madrid."])).unwrap();
        let png = dir.join("The World This Week.png");
        assert!(std::process::Command::new("/usr/bin/sips").args(["-s", "format", "png"]).arg(&pdf).arg("--out").arg(&png).output().unwrap().status.success());
        let mut h = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
        h.target = target;
        h.kb_image = Some(png);
        let q = std::env::var("POMELO_ASK").unwrap_or_else(|_| "知识库里那张 The World This Week 的图片上写了什么？".into());
        let r = ask_in(&mut h, &q, window);
        println!("\n==================== {q} ({} requests, {r:?})", h.requests.len());
        for (_, round, call, a) in h.recorded.borrow().iter() {
            println!("  [{round}] {} {} → {} ({})", call.name, call.arguments, a.label, a.state);
        }
        println!("--- answer\n{}", h.content);
    }

    /// A picture of a few lines of English (a one-page PDF drawn by sips), as PNG bytes.
    fn picture(dir: &std::path::Path, name: &str, lines: &[&str]) -> Vec<u8> {
        let stream: String = lines.iter().enumerate().map(|(i, l)| format!("BT /F1 16 Tf 24 {} Td ({l}) Tj ET\n", 270 - i as i64 * 26)).collect();
        let objs = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [4 0 R] /Count 1 >>".into(),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 520 300] /Contents 5 0 R /Resources << /Font << /F1 3 0 R >> >> >>".into(),
            format!("<< /Length {} >>\nstream\n{stream}endstream", stream.len()),
        ];
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offsets = vec![];
        for (i, o) in objs.iter().enumerate() {
            offsets.push(out.len());
            out.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
        }
        let xref = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
        for o in offsets {
            out.extend(format!("{o:010} 00000 n \n").as_bytes());
        }
        out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).as_bytes());
        let (pdf, png) = (dir.join(format!("{name}.pdf")), dir.join(format!("{name}.png")));
        std::fs::write(&pdf, out).unwrap();
        assert!(std::process::Command::new("/usr/bin/sips").args(["-s", "format", "png"]).arg(&pdf).arg("--out").arg(&png).output().unwrap().status.success());
        std::fs::read(&png).unwrap()
    }

    /// A zip with some parts changed and some added (a .docx / .pptx).
    fn rezip(data: &[u8], change: impl Fn(&str, Vec<u8>) -> Vec<u8>, extra: &[(&str, &[u8])]) -> Vec<u8> {
        use std::io::{Read as _, Write as _};
        let mut zin = zip::ZipArchive::new(std::io::Cursor::new(data)).unwrap();
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for i in 0..zin.len() {
            let mut part = zin.by_index(i).unwrap();
            let name = part.name().unwrap().to_string();
            let mut bytes = vec![];
            part.read_to_end(&mut bytes).unwrap();
            w.start_file(name.as_str(), opts).unwrap();
            w.write_all(&change(&name, bytes)).unwrap();
        }
        for (name, bytes) in extra {
            w.start_file(*name, opts).unwrap();
            w.write_all(bytes).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    /// An inline picture as Word writes one (`rid`: its relationship).
    fn drawing(rid: &str, id: u32) -> String {
        format!(r#"<w:r><w:drawing><wp:inline xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" distT="0" distB="0" distL="0" distR="0"><wp:extent cx="4953000" cy="2857500"/><wp:docPr id="{id}" name="Picture {id}"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:nvPicPr><pic:cNvPr id="{id}" name="image{id}.png"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:embed="{rid}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="4953000" cy="2857500"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#)
    }

    /// 读文件's images with a real cloud model: made-up pictures inside a Word file (two charts), a PowerPoint
    /// file (a slide's picture) and a scanned PDF (no text at all). It should list, look, and say what they show.
    ///   POMELO_CLOUD_KEY_FILE=… [POMELO_IMG_CASE=docx,pptx,pdf] [POMELO_THINK=1] cargo test real_file_images -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_file_images() {
        let out = std::env::var("POMELO_IMG_OUT").ok(); // only write the made-up files there (to try them in the app)
        let cloud = cloud_target();
        if cloud.is_none() && out.is_none() {
            return;
        }
        let dir = crate::db::tests::temp_dir("real-file-images");
        let sales = picture(&dir, "sales", &["Q3 sales by region (million CNY)", "North  4.2", "South  3.1", "West   2.7", "Total 10.0, up 18% from Q2"]);
        let staff = picture(&dir, "staff", &["Headcount by team, end of Q3", "Product 12", "Engineering 31", "Sales 9"]);
        let roadmap = picture(&dir, "roadmap", &["Roadmap 2027", "Jan: public beta", "Apr: payments", "Sep: launch in Japan"]);
        picture(&dir, "receipt", &["Receipt No. 58213   2026-10-28", "Coffee beans  2 x 68.00", "Milk          1 x 12.50", "Total CNY 148.50   Paid by card"]);
        // Word: our own document with two pictures, each after the paragraph that introduces it
        let md = "# 季度报告\n\n下面是第三季度各区域的销售额。\n\n[图一]\n\n各团队的人数见下图。\n\n[图二]\n\n下一季度的计划另附。";
        let base = crate::youzi::word::markdown_to_docx(md, &[]).unwrap();
        let docx = rezip(
            &base,
            |name, bytes| {
                let text = String::from_utf8_lossy(&bytes).to_string();
                match name {
                    "word/document.xml" => {
                        let mut t = text;
                        for (mark, rid, id) in [("[图一]", "rIdPic1", 101), ("[图二]", "rIdPic2", 102)] {
                            let at = t.find(mark).unwrap();
                            let end = at + t[at..].find("</w:r>").unwrap() + "</w:r>".len();
                            t.insert_str(end, &drawing(rid, id));
                            t = t.replacen(mark, "", 1);
                        }
                        t.into_bytes()
                    }
                    "word/_rels/document.xml.rels" => text.replace("</Relationships>", r#"<Relationship Id="rIdPic1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image1.png"/><Relationship Id="rIdPic2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image2.png"/></Relationships>"#).into_bytes(),
                    "[Content_Types].xml" if !text.contains(r#"Extension="png""#) => text.replacen("<Default ", r#"<Default Extension="png" ContentType="image/png"/><Default "#, 1).into_bytes(),
                    _ => bytes,
                }
            },
            &[("word/media/image1.png", &sales), ("word/media/image2.png", &staff)],
        );
        // PowerPoint: slide 1 words only, slide 2 a title and a picture
        let sld = |body: &str| format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree>{body}</p:spTree></p:cSld></p:sld>"#);
        let title = |t: &str| format!(r#"<p:sp><p:txBody><a:p><a:r><a:t>{t}</a:t></a:r></a:p></p:txBody></p:sp>"#);
        let s1 = sld(&title("柚子科技 · 2026 年度回顾"));
        let s2 = sld(&format!(r#"{}<p:pic><p:blipFill><a:blip r:embed="rId2"/></p:blipFill></p:pic>"#, title("明年的路线图")));
        let rels2 = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image1.png"/></Relationships>"#;
        let pptx = {
            use std::io::Write as _;
            let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            let opts = zip::write::SimpleFileOptions::default();
            for (name, bytes) in [("ppt/slides/slide1.xml", s1.as_bytes()), ("ppt/slides/slide2.xml", s2.as_bytes()), ("ppt/slides/_rels/slide2.xml.rels", rels2.as_bytes()), ("ppt/media/image1.png", &roadmap[..])] {
                w.start_file(name, opts).unwrap();
                w.write_all(bytes).unwrap();
            }
            w.finish().unwrap().into_inner()
        };
        // a scanned PDF: the receipt as an image, no text
        let png = dir.join("receipt.png");
        let scan = dir.join("收据扫描.pdf");
        assert!(std::process::Command::new("/usr/bin/sips").args(["-s", "format", "pdf"]).arg(&png).arg("--out").arg(&scan).output().unwrap().status.success());
        let scan = std::fs::read(&scan).unwrap();
        let cases: Vec<(&str, &str, Vec<u8>, &str)> = vec![
            ("docx", "季度报告.docx", docx, "报告里两张图分别讲了什么？各区域的销售额和各团队的人数是多少？"),
            ("pptx", "年度回顾.pptx", pptx, "幻灯片里路线图那页，明年各个月份计划做什么？"),
            ("pdf", "收据扫描.pdf", scan, "这张收据一共多少钱？买了什么？"),
        ];
        if let Some(out) = out {
            let out = std::path::Path::new(&out);
            for (_, name, bytes, _) in &cases {
                std::fs::write(out.join(name), bytes).unwrap();
            }
            std::fs::write(out.join("十月预算.xlsx"), crate::youzi::excel::tests::sample_xlsx()).unwrap();
            return;
        }
        let (target, window) = cloud.unwrap();
        let pick = std::env::var("POMELO_IMG_CASE").unwrap_or_else(|_| "all".into());
        let thinking = std::env::var("POMELO_THINK").as_deref() == Ok("1");
        for (case, name, bytes, q) in cases.into_iter().filter(|c| pick == "all" || pick.split(',').any(|p| p == c.0)) {
            let here = dir.join(case);
            let youzi = memory_db();
            let a = files::tests::add(&youzi, &here, name, &bytes);
            let sources = reading::sources(&youzi, &[], &[a], &[], &[]).unwrap();
            let mut h = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
            h.target = target.clone();
            h.materials = skills::files::materials(&sources);
            let note = skills::files::images_note(&youzi, &here.join("files"), &h.materials);
            h.youzi = Some(youzi);
            h.files_dir = Some(here.join("files"));
            let all = vec![skills::skill(skills::FILES).unwrap()];
            let tools = skills::tools(&all);
            let prompt = reading::prompt(q, &sources);
            let request = Request { data: format!("{}\n{note}", skills::instructions(&all, &[])), prompt: prompt.clone(), thinking, ..Request::default() };
            let messages = request.messages_with(0, &prompt);
            let cost = context::estimate(&serde_json::to_string(&tools).unwrap()) + TOOLS_OVERHEAD;
            let used = context::PROMPT_OVERHEAD + messages.iter().map(|m| context::estimate(&m.content) + context::PER_MESSAGE).sum::<i64>();
            let counter = Counter::for_target(&h.target);
            let t = std::time::Instant::now();
            let r = tauri::async_runtime::block_on(answer_with_lookups(&mut h, &tools, &[], q, cost, &counter, &request, messages, window, used));
            println!("\n==================== [{case}] {q}  ({:.1}s, {} requests, {r:?})\nnote: {note}", t.elapsed().as_secs_f64(), h.requests.len());
            for (_, round, call, a) in h.recorded.borrow().iter() {
                println!("  [{round}] {} {} → {} ({})", call.name, call.arguments, a.label, a.state);
            }
            println!("--- answer (cites {:?})\n{}", cite::cited(&h.content, &h.sources.0), h.content.trim());
        }
    }

    /// PDF 工具箱 with a real cloud model on engine-pdf's 10-page sample (text, scans on pages 2 and 5, blank pages, a
    /// picture on 6, a formula on 8): a scan, 繁體 and a sentence across lines found, a page looked at, and Mathpix on
    /// one page for real with POMELO_MATHPIX_KEY_FILE (the engine's spend rule; real uploads go into the shared ledger
    /// as 「Pomelo（测试）」). Prints each call, the answer and the pages it cites.
    ///   POMELO_CLOUD_KEY_FILE=… [POMELO_MATHPIX_KEY_FILE=…] [POMELO_PDF_CASE=scan,trad,lines,look,mathpix] cargo test real_pdf_toolkit -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_pdf_toolkit() {
        let Some((target, window)) = cloud_target() else { return };
        let dir = crate::db::tests::temp_dir("real-pdf-toolkit");
        let bytes = engine_pdf::samples::Sample::Mixed.generate().unwrap();
        let cases = [
            ("scan", "样本里扫描的那页中文，早上几点有列车驶过北面的山脊？站里的时钟慢了几分钟？"),
            ("trad", "樣本裡「觀測站編號」寫在哪一頁？編號是什麼？"),
            ("lines", "英文里 “with the morning tide. The keeper records” 这句话在第几页？说的是什么？"),
            ("look", "样本第 6 页是一张图，图上画的是什么？"),
            ("mathpix", "样本第 8 页是公式，自带的文字读不准：用 Mathpix 识别第 8 页，把公式写出来。"),
        ];
        let pick = std::env::var("POMELO_PDF_CASE").unwrap_or_else(|_| "all".into());
        for (case, q) in cases.into_iter().filter(|c| pick == "all" || pick.split(',').any(|p| p == c.0)) {
            let here = dir.join(case);
            let youzi = memory_db();
            let a = files::tests::add(&youzi, &here, "样本.pdf", &bytes);
            let sources = reading::sources(&youzi, &[], &[a], &[], &[]).unwrap();
            let mut h = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
            h.target = target.clone();
            h.materials = skills::files::materials(&sources);
            h.youzi = Some(youzi);
            h.files_dir = Some(here.join("files"));
            let all = vec![skills::skill(skills::PDF).unwrap()];
            let tools = skills::tools(&all);
            let prompt = reading::prompt(q, &sources);
            let request = Request { data: skills::instructions(&all, &[]), prompt: prompt.clone(), ..Request::default() };
            let messages = request.messages_with(0, &prompt);
            let cost = context::estimate(&serde_json::to_string(&tools).unwrap()) + TOOLS_OVERHEAD;
            let used = context::PROMPT_OVERHEAD + messages.iter().map(|m| context::estimate(&m.content) + context::PER_MESSAGE).sum::<i64>();
            let counter = Counter::for_target(&h.target);
            let t = std::time::Instant::now();
            let r = tauri::async_runtime::block_on(answer_with_lookups(&mut h, &tools, &[], q, cost, &counter, &request, messages, window, used));
            println!("\n==================== [{case}] {q}  ({:.1}s, {} requests, {} images, {r:?})", t.elapsed().as_secs_f64(), h.requests.len(), h.images.len());
            for (_, round, call, a) in h.recorded.borrow().iter() {
                println!("  [{round}] {} {} → {} ({})", call.name, call.arguments, a.label, a.state);
            }
            let cited: Vec<String> = cite::cited(&h.content, &h.sources.0).iter().filter_map(|n| h.sources.0.iter().find(|s| s.n == *n)).map(|s| format!("[{}] {} (page {:?}, label {:?})", s.n, s.title, s.pdf_page, s.pdf_label)).collect();
            println!("--- answer (cites {cited:?})\n{}", h.content.trim());
        }
    }

    /// A 定时任务 with a real model, as `lookup_plan` gives it one: read-only data, 联网搜索 without 联网 pressed
    /// (simulated pages unless POMELO_REAL_WEB=1), Word / Excel 工具箱 that only propose. Prints what it called, the
    /// answer and the card it left (a new workbook is saved in a temp folder and read back).
    ///   POMELO_CLOUD_KEY_FILE=… [POMELO_ASK=<the task's prompt>] [POMELO_THINK=1] cargo test real_schedule -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_schedule() {
        let Some((target, window)) = cloud_target() else { return };
        let q = std::env::var("POMELO_ASK").unwrap_or_else(|_| "联网查一下这周有什么值得关注的科技新闻，挑 5 条整理成表（日期、标题、一句话摘要、来源），存成 Excel。".into());
        let access = data::Access { cloud: true, cloud_allowed: data::MODULES.iter().filter(|m| m.key != "finance").map(|m| m.key.to_string()).collect(), ..data::Access::default() };
        let mut h = TestHost::new(made_up_db(), access);
        h.target = target;
        let youzi = memory_db();
        h.run_id = begin_run(&youzi, None, &q, "cloud:test", "Test").unwrap().run_id;
        h.youzi = Some(youzi);
        let all: Vec<&skills::Skill> = [skills::BOOKS, skills::FILMS, skills::WEB, skills::WORD, skills::EXCEL].iter().filter_map(|k| skills::skill(k)).collect();
        let mut tools = data::tools(&h.access);
        tools.retain(|t| !t["function"]["name"].as_str().is_some_and(act::is_act));
        tools.extend(skills::tools(&all));
        let skilled = [skills::instructions(&all, &[]), skills::toolbox::note(&tools, &[], &[]), skills::toolbox::excel_note(&tools, &[])].join("\n");
        let data_text = [data::instructions(data::tests::TODAY, &h.access, skills::verifies(&all)), skilled].join("\n\n");
        let rule = crate::youzi::schedule::Rule { every: "week".into(), day: Some(1), month: None, at: "09:00".into() };
        let thinking = std::env::var("POMELO_THINK").as_deref() == Ok("1");
        let request = Request { system: crate::youzi::schedule::note("科技周报", &rule, &format!("{} 09:00", data::tests::TODAY)), data: data_text, prompt: q.clone(), thinking, ..Request::default() };
        h.question = q.clone();
        let messages = request.messages_with(0, &q);
        let cost = context::estimate(&serde_json::to_string(&tools).unwrap()) + TOOLS_OVERHEAD;
        let used = context::PROMPT_OVERHEAD + messages.iter().map(|m| context::estimate(&m.content) + context::PER_MESSAGE).sum::<i64>();
        let counter = Counter::for_target(&h.target);
        let t = std::time::Instant::now();
        let r = tauri::async_runtime::block_on(answer_with_lookups(&mut h, &tools, &[], &q, cost, &counter, &request, messages, window, used));
        println!("\n==================== {q}  ({:.1}s, {} requests, {r:?})", t.elapsed().as_secs_f64(), h.requests.len());
        for (_, round, call, a) in h.recorded.borrow().iter() {
            println!("  [{round}] {} {} → {} ({})", call.name, short(&call.arguments, 200), a.label, a.state);
        }
        println!("--- answer ({} chars reasoning, cites {:?})\n{}", h.reasoning.chars().count(), cite::cited(&h.content, &h.sources.0), h.content.trim());
        assert!(h.proposals.is_empty(), "a 定时任务 proposes no records");
        let p = h.youzi.as_ref().unwrap();
        match work::edit_of(p, h.run_id).unwrap() {
            None => println!("--- no card"),
            Some(card) => {
                println!("--- card: {} {} ({})\n{}", card.kind, card.name, card.state, card.items.first().map(|i| i.after.as_str()).unwrap_or(""));
                if card.kind == work::NEW_EXCEL || card.kind == work::NEW_WORD {
                    let dir = crate::db::tests::temp_dir("real-schedule");
                    let saved = work::create_word(p, h.run_id, &dir.display().to_string(), "").unwrap();
                    println!("    saved {}", saved.path);
                    if card.kind == work::NEW_EXCEL {
                        let b = crate::youzi::excel::Book::open(&std::fs::read(&saved.path).unwrap()).unwrap();
                        println!("    {}\n{}", b.outline(), b.read_rows(b.first_sheet(), 1, 40, "", 4000).unwrap().1);
                    }
                }
            }
        }
    }

    /// Word 工具箱 / 文本工具箱 with a real model on made-up files in a temp folder (each case a
    /// conversation): what it called, the card, and the file after writing all of the card.
    ///   POMELO_CLOUD_KEY_FILE=<a file holding the key> [POMELO_CLOUD_MODEL=<api model>]  (DeepSeek)
    ///   or POMELO_REAL_LLM=1 [POMELO_MODEL=…]  (local);  [POMELO_TB_CASE=translate,kb,…] [POMELO_THINK=1] [POMELO_SHOW=1]
    ///   cargo test real_toolbox -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_toolbox() {
        let (target, window) = if let Some(t) = cloud_target() {
            t
        } else if std::env::var("POMELO_REAL_LLM").as_deref() == Ok("1") {
            let model = std::env::var("POMELO_MODEL").unwrap_or_else(|_| "qwen3.5-9b".into());
            (Target::Local { model }, tauri::async_runtime::block_on(provider::local_window()).unwrap_or(16384))
        } else if std::env::var("POMELO_TB_MOCK").as_deref() == Ok("1") {
            (Target::Mock { thinking: false, bill: None }, context::MOCK_WINDOW)
        } else {
            return;
        };
        let pick = std::env::var("POMELO_TB_CASE").unwrap_or_else(|_| "all".into());
        let dir = crate::db::tests::temp_dir("real-toolbox");
        println!("files in {}", dir.display());
        for case in toolbox_cases(&dir) {
            if pick == "all" || pick.split(',').any(|p| p == case.name) {
                run_toolbox_case(&target, window, &dir, case);
            }
        }
    }

    /// 「我关于租房记过什么」: 柚子 searches across modules, the results are numbered and the answer cites them.
    #[test]
    fn a_search_numbers_what_it_found_and_the_answer_cites_it() {
        let pomelo = crate::db::tests::memory_db();
        pomelo.execute_batch(
            "INSERT INTO notes (content, created_at) VALUES ('周末去看了两套租房的公寓，押一付三', '2026-10-01T01:00:00.000Z'), ('读完了一本小说', '2026-10-02T01:00:00.000Z');
             INSERT INTO todo_groups (name, sort_order) VALUES ('生活', 1);
             INSERT INTO todo_tasks (group_id, title, sort_order) VALUES (1, '续签租房合同', 1);",
        )
        .unwrap();
        let mut h = TestHost::new(pomelo, data::Access::default());
        ask(&mut h, "我关于租房记过什么").unwrap();
        let rec = h.recorded.borrow();
        let (_, _, call, q) = &rec[0];
        assert_eq!((call.name.as_str(), call.arguments.as_str(), q.state.as_str()), (cite::SEARCH, r#"{"query":"租房"}"#, "ok"));
        assert_eq!(q.label, "搜索「租房」· 2 条");
        assert!(q.result.contains("[1] ") && q.result.contains("[2] ") && q.result.contains("押一付三"), "{}", q.result);
        assert_eq!(h.sources.0.len(), 2);
        assert!(h.sources.0.iter().all(|s| s.kind == "record" && s.module.is_some()));
        assert!(h.content.contains("[1][2]"), "{}", h.content);
        assert_eq!(cite::cited(&h.content, &h.sources.0), [1, 2]);
        // reading one in full
        let n = h.sources.0.iter().find(|s| s.record_kind.as_deref() == Some("task")).unwrap().n;
        let a = cite::read_with(&h.access, &h.sources, &format!(r#"{{"n":{n}}}"#), 2000, |_, kind, id| data::record_text(&h.pomelo, data::tests::TODAY, &data::PageRef { kind: kind.into(), id }).map(|(_, t, _)| t));
        assert!(a.state == "ok" && a.text.contains("续签租房合同") && a.text.contains("生活"), "{a:?}");
        assert_eq!(cite::read_with(&h.access, &h.sources, r#"{"n":9}"#, 2000, |_, _, _| Ok(String::new())).state, "failed");
        // a hidden module is neither found nor read
        let hidden = data::Access { hidden: vec!["notes".into()], ..data::Access::default() };
        let note = h.sources.0.iter().find(|s| s.module.as_deref() == Some("notes")).unwrap().n;
        assert_eq!(cite::read_with(&hidden, &h.sources, &format!(r#"{{"n":{note}}}"#), 2000, |_, _, _| Ok("x".into())).state, "blocked");
    }

    /// 「午饭 35」: 柚子 proposes (a card, nothing written, not a 「查了」); a cloud model is refused.
    #[test]
    fn writing_is_proposed_into_a_card_and_refused_for_the_cloud() {
        let pomelo = crate::db::tests::memory_db();
        pomelo.execute_batch("INSERT INTO todo_groups (name, sort_order) VALUES ('生活', 1);").unwrap();
        let mut h = TestHost::new(pomelo, data::Access::default());
        ask(&mut h, "午饭 35，昨天打车 20").unwrap();
        assert_eq!(h.proposals.len(), 2, "{}", h.content);
        let patch = |p: &act::Proposal| match &p.choices[0].op {
            act::Op::AddEntry { patch } | act::Op::AddTask { patch } => patch.clone(),
            other => panic!("{other:?}"),
        };
        let (lunch, taxi) = (&h.proposals[0], &h.proposals[1]);
        assert_eq!((patch(lunch)["amount"].as_i64(), patch(lunch)["day"].as_str()), (Some(3500), Some(data::tests::TODAY)));
        assert_eq!(lunch.choices[0].title, "10/12 午饭 ¥35");
        assert!(lunch.choices[0].fields.iter().any(|f| f.label == "分类" && f.after == "餐饮"));
        assert_eq!(patch(taxi)["day"].as_str(), Some(crate::modules::common::add_days(data::tests::TODAY, -1).as_str()));
        assert!(h.content.contains("确认卡片"), "{}", h.content);
        assert_eq!(h.pomelo.query_row("SELECT count(*) FROM fin_entries", [], |r| r.get::<_, i64>(0)).unwrap(), 0);

        ask(&mut h, "提醒我下周五前交开题报告").unwrap();
        let t = patch(h.proposals.last().unwrap());
        assert_eq!((t["title"].as_str(), t["dueDate"].as_str()), (Some("交开题报告"), Some("2026-10-23")));
        // an edit nothing fits: told to ask
        ask(&mut h, "把晚饭改成 40").unwrap();
        assert!(h.content.contains("没找到") && h.content.contains("请问用户"), "{}", h.content);

        let cloud = data::Access { cloud: true, cloud_allowed: vec!["todo".into()], ..data::Access::default() };
        let mut h = TestHost::new(crate::db::tests::memory_db(), cloud);
        ask(&mut h, "午饭 35").unwrap();
        assert!(h.proposals.is_empty());
        assert!(h.content.starts_with("钱来钱往 · 收支不发给云端，这次不能记"), "{}", h.content);
    }

    /// 联网 / 「/书单检索」: the asked-for skill alone first (a call required), its pages numbered; on its
    /// own 柚子 checks a book with 书单检索; a 新书影 takes the lookup's creator and country.
    #[test]
    fn skills_asked_for_and_on_their_own() {
        let mut h = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
        h.asked = vec![skills::WEB.into()];
        ask(&mut h, "今天有什么新闻").unwrap();
        // searched before the model was asked: the results go after the question; the tool stays
        let (first, opts) = &h.requests[0];
        assert!(first.last().unwrap().content.contains(skills::SEARCHED_FIRST) && first.last().unwrap().content.contains("[1] 模拟网页 1"));
        assert!(opts.tools.iter().any(|t| t["function"]["name"] == "pomelo_web_search"));
        let rec = h.recorded.borrow();
        assert_eq!((rec[0].2.name.as_str(), rec[0].2.arguments.as_str(), rec[0].3.module.as_deref()), ("pomelo_web_search", r#"{"query":"今天有什么新闻"}"#, Some(data::WEB)));
        assert!(h.sources.0.iter().all(|s| s.kind == "web" && s.url.is_some()) && h.sources.0.len() == 3);
        assert!(h.content.contains("[1]"), "{}", h.content);
        drop(rec);

        // not asked: web search isn't offered (not automatic), 书单检索 is and gets used
        let mut h = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
        ask(&mut h, "查一下《三体》的作者").unwrap();
        assert!(!h.requests[0].1.tools.iter().any(|t| t["function"]["name"] == "pomelo_web_search"));
        assert!(h.requests[0].0[0].content.contains("推荐的每一部先用书单检索"));
        assert_eq!(h.recorded.borrow()[0].3.label, "书单检索「三体」 · 查到 1 个");
        assert_eq!(h.sources.0[0].url.as_deref(), Some("https://openlibrary.org/works/OL17267881W"));

        // a 新书影: author, country and 类型 from the lookup
        let mut h = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
        ask(&mut h, "想读《三体》").unwrap();
        let p = h.proposals.last().expect("a card");
        let f = |l: &str| p.choices[0].fields.iter().find(|x| x.label == l).map(|x| x.after.clone());
        assert_eq!((f("作者").as_deref(), f("国家").as_deref(), f("类型").as_deref()), (Some("刘慈欣"), Some("中国"), Some("虚构")));
    }

    #[test]
    fn a_reply_looks_things_up_then_answers() {
        let pomelo = crate::db::tests::memory_db();
        data::tests::seed_jobs(&pomelo);
        let mut h = TestHost::new(pomelo, data::Access::default());
        ask(&mut h, "这周该跟进哪些投递").unwrap();
        let rec = h.recorded.borrow();
        assert_eq!(rec.len(), 1);
        let (position, round, call, q) = &rec[0];
        assert_eq!((*position, *round, call.name.as_str(), q.state.as_str()), (0, 1, "pomelo_jobs", "ok"));
        assert_eq!(q.label, "投石问路 · 该跟进的投递（1 份，本周还有 1 份）");
        // the second request carries the call and its result; the answer quotes it
        assert_eq!(h.requests.len(), 2);
        let second = &h.requests[1].0;
        let n = second.len();
        assert_eq!((second[n - 2].role.as_str(), second[n - 2].tool_calls.len()), ("assistant", 1));
        assert_eq!((second[n - 1].role.as_str(), second[n - 1].tool_call_id.as_deref()), ("tool", Some(call.id.as_str())));
        assert!(second[n - 1].content.contains("甲公司"));
        assert!(h.content.contains("模拟回答") && h.content.contains("现在该跟进 1 份"), "{}", h.content);
        assert!(second[0].content.contains("【查数据】"));
    }

    #[test]
    fn a_cloud_model_is_told_what_it_cannot_see() {
        let pomelo = crate::db::tests::memory_db();
        data::tests::seed_finance(&pomelo);
        let access = data::Access { cloud: true, cloud_allowed: vec!["jobs".into()], ..Default::default() };
        let mut h = TestHost::new(pomelo, access);
        ask(&mut h, "总资产这半年怎么变的").unwrap();
        let q = &h.recorded.borrow()[0].3;
        assert_eq!((q.state.as_str(), q.label.as_str()), ("blocked", "钱来钱往 · 不发给云端，没看"));
        assert!(!h.requests[1].0.iter().any(|m| m.content.contains("¥")), "no amount reaches the cloud model");
        assert!(h.content.starts_with("钱来钱往不发给云端，这部分没看。"), "{}", h.content);
    }

    /// PDF 工具箱: an attached PDF found by pdf_find, cited by its physical page with the boxes; a local model reads it
    /// without page images.
    #[test]
    fn an_attached_pdf_is_read_with_the_pdf_tools_and_cited_by_page() {
        let dir = crate::db::tests::temp_dir("chat-pdf");
        let youzi = memory_db();
        let a = files::tests::add(&youzi, &dir, "合同.pdf", &crate::youzi::pdf::tests::sample_pdf(&["Lease terms overview", "Deposit returned within seven days"]));
        let sources = reading::sources(&youzi, &[], &[a], &[], &[]).unwrap();
        let mut h = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
        h.materials = skills::files::materials(&sources);
        h.youzi = Some(youzi);
        h.files_dir = Some(dir.join("files"));
        h.script = vec![ToolCall { id: "p1".into(), name: "pdf_find".into(), arguments: r#"{"file":"合同.pdf","query":"returned within"}"#.into() }];
        ask(&mut h, "押金几天退？").unwrap();
        let (state, label) = { let r = h.recorded.borrow(); (r[0].3.state.clone(), r[0].3.label.clone()) };
        assert_eq!((state.as_str(), label.as_str()), ("ok", "PDF · 在《合同.pdf》里找 · 1 处"));
        let hit = h.sources.0.iter().find(|s| s.pdf_page.is_some()).unwrap();
        assert_eq!((hit.pdf_page, hit.artifact_id, hit.title.as_str()), (Some(2), Some(a), "合同.pdf · 第 2 页"));
        assert!(hit.pdf_rects.as_ref().is_some_and(|r| !r.is_empty()));
        let tool = h.requests[1].0.iter().rev().find(|m| m.role == "tool").unwrap();
        assert!(tool.content.contains(&format!("第 1 处（第 2 页）[{}]", hit.n)), "{}", tool.content);
        // the mock is a local model: pdf_read goes without images, pdf_render is refused
        h.script = vec![ToolCall { id: "p2".into(), name: "pdf_read".into(), arguments: r#"{"file":"合同.pdf","pages":[2]}"#.into() }, ToolCall { id: "p3".into(), name: "pdf_render".into(), arguments: r#"{"file":"合同.pdf","page":2}"#.into() }];
        let before = h.recorded.borrow().len();
        ask(&mut h, "第二页写了什么").unwrap();
        let rec = h.recorded.borrow();
        assert_eq!((rec[before].3.state.as_str(), rec[before + 1].3.state.as_str()), ("ok", "failed"));
        assert!(h.images.is_empty());
    }

    /// 查知识库's look: the image goes in a user message after the round's results, then the answer.
    #[test]
    fn an_image_looked_at_follows_the_results() {
        let mut h = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
        h.script = vec![ToolCall { id: "k1".into(), name: skills::KB_TOOL.into(), arguments: r#"{"view":"look","file":"白板.png"}"#.into() }];
        ask(&mut h, "知识库里的白板照片写了什么").unwrap();
        let sent = &h.requests[1].0;
        let n = sent.len();
        assert_eq!((sent[n - 2].role.as_str(), sent[n - 1].role.as_str(), sent[n - 1].images.len()), ("tool", "user", 1), "{sent:?}");
        assert!(sent[n - 1].content.contains("1 张图片"));
        // the window counts it
        assert!(h.requests[1].1.max_tokens.unwrap() <= h.requests[0].1.max_tokens.unwrap() - IMAGE_TOKENS);
    }

    #[test]
    fn asking_me_goes_on_with_my_answer_and_takes_no_lookup_round() {
        let mut h = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
        h.with_ask = true;
        ask(&mut h, "问我测试").unwrap();
        // the card's round, then the answer with what I said (first option of each, TestHost)
        assert_eq!(h.requests.len(), 2);
        let tool = h.requests[1].0.last().unwrap();
        assert_eq!(tool.role, "tool");
        assert!(tool.content.starts_with(ask::ANSWER_HEAD) && tool.content.contains("→ 简单做") && tool.content.contains("→ 是"));
        assert!(h.content.contains("收到了你的回答") && h.content.contains("简单做"));
        // not offered: no question, an ordinary answer
        let mut plain = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
        ask(&mut plain, "问我测试").unwrap();
        assert_eq!(plain.requests.len(), 1);
        // asks take no lookup round; a broken one does (it can't loop for ever)
        let mut h = TestHost::new(crate::db::tests::memory_db(), data::Access::default());
        h.with_ask = true;
        let good = ToolCall { id: "a".into(), name: ask::TOOL.into(), arguments: r#"{"questions":[{"question":"对吗？","kind":"judge"}]}"#.into() };
        let bad = ToolCall { id: "b".into(), name: ask::TOOL.into(), arguments: "不是 JSON".into() };
        h.rounds = std::iter::repeat_n(good, 6).chain(std::iter::repeat_n(bad, 20)).collect();
        ask_in(&mut h, "随便", context::MOCK_WINDOW * 2).unwrap();
        // six asks, then the usual rounds, then it must answer
        assert!(h.requests.iter().take(6 + data::MAX_ROUNDS).all(|(_, o)| !o.no_calls && o.tools.iter().any(|t| t["function"]["name"] == ask::TOOL)));
        assert!(h.requests.len() <= 6 + data::MAX_ROUNDS + 2 && h.requests.last().unwrap().1.no_calls);
    }

    #[test]
    fn at_most_four_rounds_then_it_must_answer() {
        let pomelo = crate::db::tests::memory_db();
        let mut h = TestHost::new(pomelo, data::Access::default());
        h.greedy = true;
        // room for every round (the limit is what's tested, not the window)
        ask_in(&mut h, "随便", context::MOCK_WINDOW * 2).unwrap();
        assert_eq!(h.requests.len(), data::MAX_ROUNDS + 2);
        assert!(h.requests[..data::MAX_ROUNDS].iter().all(|(_, o)| !o.no_calls && !o.tools.is_empty()));
        // each round's reasoning blocks go back with its calls (OpenRouter: Gemini's thought signatures)
        let sent: Vec<String> = h.requests[2].0.iter().filter(|m| !m.tool_calls.is_empty()).map(|m| m.reasoning_details[0]["data"].as_str().unwrap().to_string()).collect();
        assert_eq!(sent, ["sig1", "sig2"]);
        // then a round for writing only — proposals and the toolboxes (the lookup it still asks for is
        // turned away), then the answer
        let last_call = &h.requests[data::MAX_ROUNDS].1;
        let names: Vec<&str> = last_call.tools.iter().map(|t| t["function"]["name"].as_str().unwrap()).collect();
        assert!(!last_call.no_calls && names.iter().all(|n| act::is_act(n) || skills::toolbox::is_tool(n) || skills::qbank::category(n).is_some()) && names.contains(&skills::toolbox::WORD_TOOL), "{names:?}");
        assert!(h.requests[data::MAX_ROUNDS + 1].1.no_calls);
        let rec = h.recorded.borrow();
        assert_eq!(rec.iter().map(|r| r.0).collect::<Vec<_>>(), [0, 1, 2, 3, 4]);
        assert_eq!(rec[4].3.label, "不能再查了");
        // calls without an id get one (letters / digits, 9 long)
        assert!(rec.iter().all(|r| r.2.id.len() == 9 && r.2.id.chars().all(|c| c.is_ascii_alphanumeric())));
        // the reply's cap shrinks as results come in
        let caps: Vec<i64> = h.requests.iter().map(|(_, o)| o.max_tokens.unwrap()).collect();
        assert!(caps.windows(2).all(|w| w[1] < w[0]), "{caps:?}");
    }

    #[test]
    fn a_service_without_tools_gets_the_question_again() {
        let pomelo = crate::db::tests::memory_db();
        let mut h = TestHost::new(pomelo, data::Access::default());
        h.reject_tools = true;
        ask(&mut h, "你好").unwrap();
        assert_eq!(h.requests.len(), 2);
        assert!(h.requests[1].1.tools.is_empty());
        assert!(!h.requests[1].0.iter().any(|m| m.content.contains("【查数据】")));
        assert_eq!(h.recorded.borrow()[0].3.state, "unsupported");
        assert!(h.content.contains("排版自检"));
    }

    #[test]
    fn renamed_titles_are_kept() {
        let c = memory_db();
        let b = begin_run(&c, None, "q", "local:x", "X").unwrap();
        c.execute("UPDATE sessions SET title = '我的', title_source = 'user'", []).unwrap();
        reply(&c, &b, "a");
        begin_run(&c, Some(b.session_id), "另一个问题", "local:x", "X").unwrap();
        assert_eq!(listed_titles(&c)[0], "我的");
    }
/// DevJanitor's Agent on 备份 with a real model, against the fake Mac and drive in a temp folder (nothing real
    /// is read): the automatic look's question, what it looked at, its cards (each checked the way the App does), and
    /// which of the clues it acted on. Opt-in:
    ///   POMELO_CLOUD_KEY_FILE=… [POMELO_CLOUD_MODEL=…] (cloud) or POMELO_REAL_LLM=1 [POMELO_MODEL=…] (local)  [POMELO_THINK=1]
    ///   cargo test real_backup_look -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_backup_look() {
        use crate::youzi::assistants::janitor::{self as jn, agent as ja, backup};
        let (target, window) = if let Some(t) = cloud_target() {
            t
        } else if std::env::var("POMELO_REAL_LLM").as_deref() == Ok("1") {
            let model = std::env::var("POMELO_MODEL").unwrap_or_else(|_| "qwen3.5-9b".into());
            (Target::Local { model }, tauri::async_runtime::block_on(provider::local_window()).unwrap_or(16384))
        } else {
            return eprintln!("needs POMELO_REAL_LLM=1 or POMELO_CLOUD_KEY_FILE");
        };
        struct JanitorHost {
            target: Target,
            j: jn::Janitor,
            bs: backup::Settings,
            cards: Vec<ja::Card>,
            calls: std::cell::RefCell<Vec<(usize, String, String, String)>>,
            content: String,
            reasoning: String,
        }
        const SITE: &str = "/Users/me/Documents/Forge/personal-website";
        impl Host for JanitorHost {
            async fn stream(&mut self, messages: Vec<Msg>, opts: Options) -> (Result<(), String>, Round) {
                let mut r = Round::default();
                let res = provider::stream(self.target.clone(), messages, opts, |e| match e {
                    Event::Content(t) => r.content.push_str(&t),
                    Event::Reasoning(t) => r.reasoning.push_str(&t),
                    Event::ToolCalls(c) => r.calls = c,
                    _ => {}
                })
                .await;
                self.content.push_str(&r.content);
                self.reasoning.push_str(&r.reasoning);
                (res, r)
            }
            async fn lookup(&mut self, call: &ToolCall, budget: i64) -> data::Answer {
                let failed = |label: &str, e: String| data::Answer { module: None, label: label.into(), state: "failed", text: format!("没提议成：{e}"), records: vec![] };
                match call.name.as_str() {
                    ja::LOOK => ja::look_with(&self.j, &Default::default(), &[], SITE, &call.arguments, budget),
                    ja::RUN => ja::run_readonly_with(&self.j, &call.arguments, budget),
                    backup::look::BACKUP => backup::look::tool_with(&self.j, &self.bs, &call.arguments, budget),
                    n if backup::cards::is_tool(n) => match backup::cards::build(&self.j, &self.bs, n, &call.arguments) {
                        Ok(c) => {
                            let a = ja::proposed(&c);
                            self.cards.push(c);
                            a
                        }
                        Err(e) => failed("DevJanitor · 没提议成", e),
                    },
                    n if ja::is_proposal(n) => match ja::build_card(&self.j, SITE, n, &call.arguments) {
                        Ok(c) => {
                            let a = ja::proposed(&c);
                            self.cards.push(c);
                            a
                        }
                        Err(e) => failed("DevJanitor · 没提议成", e),
                    },
                    other => data::Answer { module: None, label: "没有这个工具".into(), state: "failed", text: format!("没有 {other}"), records: vec![] },
                }
            }
            fn record(&self, _position: usize, round: usize, call: &ToolCall, q: Query) {
                self.calls.borrow_mut().push((round, call.name.clone(), call.arguments.clone(), format!("{} ({})", q.label, q.state)));
            }
            fn fold_usage(&self) {}
            fn take_images(&mut self) -> Vec<Image> {
                vec![]
            }
        }
        // the fake Mac and drive, the 清单 ticking all but 作品: four cases (小柚 under another name, 作品 not ticked, 照片/其它 renamed, 回忆_2606 a copy)
        let dir = crate::db::tests::temp_dir("real-backup-look");
        let j = jn::Janitor::new(jn::Mode::Sandbox, std::path::Path::new("/Users/nobody"), &dir);
        backup::ensure_fake(&j).unwrap();
        let picked = ["资料", "照片", "小柚", "回忆", "回忆_2606", "影音"].map(String::from).to_vec();
        let bs = backup::settled(&j, &backup::Settings { drive: Some(backup::DriveId { uuid: jn::fake::DRIVE_UUID.into(), name: jn::fake::DRIVE.into() }), picked: Some(picked), ..Default::default() });
        backup::compare_all(&j, &bs);
        let p = ja::prompt_with(&j, &Default::default(), &[], ja::builtin_skill(), false, &bs);
        let thinking = std::env::var("POMELO_THINK").as_deref() == Ok("1");
        let q = backup::look::question(jn::fake::DRIVE);
        let request = Request { system: ja::system_of(&p), prompt: q.clone(), rounds: Some(ja::ROUNDS), thinking, ..Request::default() };
        let tools = ja::tools();
        let messages = request.messages_with(0, &q);
        let cost = context::estimate(&serde_json::to_string(&tools).unwrap()) + TOOLS_OVERHEAD;
        let used = context::PROMPT_OVERHEAD + messages.iter().map(|m| context::estimate(&m.content) + context::PER_MESSAGE).sum::<i64>();
        let mut h = JanitorHost { target, j: j.clone(), bs: bs.clone(), cards: vec![], calls: Default::default(), content: String::new(), reasoning: String::new() };
        let counter = Counter::for_target(&h.target);
        let t = std::time::Instant::now();
        let r = tauri::async_runtime::block_on(answer_with_lookups(&mut h, &tools, &[], &q, cost, &counter, &request, messages, window, used));
        println!("\n==================== 自动看一眼（{:.1}s, {r:?}）", t.elapsed().as_secs_f64());
        for (round, name, args, a) in h.calls.borrow().iter() {
            println!("  [{round}] {name} {} → {a}", args.chars().take(160).collect::<String>());
        }
        println!("--- answer ({} chars reasoning)\n{}", h.reasoning.chars().count(), h.content.trim());
        println!("--- cards");
        let mut done: Vec<String> = Vec::new();
        for c in &h.cards {
            let what = match c.kind.as_str() {
                "task" => c.task.as_ref().map(|t| format!("{} {} → {}（{}）", c.title, t.source, t.target, t.why)).unwrap_or_default(),
                "move" => c.items.iter().map(|i| format!("{}{}（{}）", i.path, i.to.as_ref().map(|t| format!(" → {t}")).unwrap_or_default(), i.why)).collect::<Vec<_>>().join("；"),
                _ => c.title.clone(),
            };
            println!("  {} · {what}", c.kind);
            match c.kind.as_str() {
                "task" => done.extend(c.task.iter().map(|t| format!("task:{}", t.source.rsplit('/').next().unwrap_or_default()))),
                "move" => done.extend(c.items.iter().map(|i| format!("move:{}", i.path))),
                _ => {}
            }
        }
        let want = ["move:回忆/小柚", "move:照片/其它"];
        let hit: Vec<&&str> = want.iter().filter(|w| done.iter().any(|d| d == **w)).collect();
        println!("--- 两张该出的卡片出了 {} 张：{hit:?}；多出来的：{:?}；说到没勾的作品：{}；说到归档的影音：{}", hit.len(), done.iter().filter(|d| !want.contains(&d.as_str())).collect::<Vec<_>>(), h.content.contains("作品"), h.content.contains("影音"));
        assert!(r.is_ok(), "{r:?}");
        assert!(!h.content.to_lowercase().contains("vault") && h.cards.iter().all(|c| !serde_json::to_string(c).unwrap().to_lowercase().contains("vault")));
    }
}
