//! Conversations:
//! - A session's displayed path starts at `active_root_id` and follows each message's
//!   `active_child_id`; versions are siblings. Damaged links fall back to the newest child.
//! - Sending appends a question and an empty streaming reply to the end of that path in one
//!   transaction (a new session is created in the same step: drafts never leave empty sessions),
//!   then one background task streams the reply: deltas go to the page, the text is checkpointed
//!   every 0.75 s, and the run is finished exactly once (completed / failed / cancelled /
//!   interrupted on quit). One reply at a time per conversation; different conversations,
//!   定时任务 and assistants run side by side (cloud models answer together; the local server takes
//!   requests in turn, provider.rs `local_turn`, and a waiting reply shows 排队中).
//! - Versions (phase 2): editing a question adds a sibling question + reply; regenerate / retry add
//!   a sibling reply under the same question. Each version keeps its own continuation; switching
//!   just repoints the path (not undoable: it is navigation). A version's request only carries the
//!   question's ancestors.
//! - Title = the first non-empty line of the first question (40 chars) unless the user renamed it
//!   (editing the first question re-titles an auto title).
//! - What the model gets (context.rs): the composed instructions, the summaries of what came before the recent text
//!   (tidy.rs), the recent text and the question, fitted into the model's window when the reply starts.
//! - Files (phase 5): a question keeps its attachments; an edited question keeps them too. The material goes with the question, or is read in
//!   segments when it doesn't fit (reading.rs). Retrieved passages are kept with the run.
//! - The 记忆本's archive memos found for the question (`generate`, memory.rs) are kept with the run.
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
//! - 知识库 (v0.4.5, knowledge.rs): its passages go with the question (the page retrieves them before sending,
//!   `youzi_retrieve`); a new conversation keeps the draft's switch and libraries. A folder's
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
//!   the main conversation, temp sessions and schedules' runs; a 子对话's own prompt and its setup (library.rs).
//! - Sending / generating / switching are not undoable. No branch changes in a conversation while
//!   its reply is written.

use super::act;
use super::ask;
use super::assistants::janitor::agent as janitor;
use super::assistants::rater::record;
use super::knowledge;
use super::work;
use super::skills;
use super::tools;
use super::cite::{self, Sources};
use super::context::{self, Counter, Request, Sizes, Turn};
use super::data::{self, Query};
use super::files::{self, FileInfo};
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
    /// Questions: their attachments.
    pub files: Vec<FileInfo>,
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
            m.files = files::attachments_of(conn, m.id)?;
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
    request.sources = reading::sources(&tx, &earlier, &extras.attachments, &extras.passages)?;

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
pub fn begin_version(conn: &Connection, source: i64, edited: Option<&str>, model: &str, model_name: &str, passages: &[Passage]) -> Result<Begun, String> {
    begin_version_in(conn, source, edited, model, model_name, passages, None)
}

/// `begin_version` with the window the reply will work in (`Extras::window`).
pub fn begin_version_in(conn: &Connection, source: i64, edited: Option<&str>, model: &str, model_name: &str, passages: &[Passage], window: Option<i64>) -> Result<Begun, String> {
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
    request.sources = reading::sources(&tx, &earlier, &attachments, passages)?;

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
    /// Excel 工具箱's and Word 工具箱's changes so far in this reply (drafts.rs): kept here, not with the task, so the
    /// reply's end lands them even after 停止 (`finalize`). Locked inside youzi.db's `with_db`, never around it.
    draft: Mutex<super::drafts::Draft>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reading {
    pub current: usize,
    pub total: usize,
    pub label: String,
}

struct Active {
    run_id: i64,
    session_id: i64,
    /// "local:<key>" | "cloud:<id>"
    model: String,
    shared: Arc<Shared>,
    task: Option<tauri::async_runtime::JoinHandle<()>>,
}

/// A reply being written (the status: what the pages show and can stop).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveRun {
    pub run: i64,
    pub session: i64,
    /// Always "reply" (the page's type still has "summary", which no longer runs).
    pub kind: &'static str,
    pub model: String,
    /// Reading material in segments: where it is.
    pub reading: Option<Reading>,
    /// Waiting for the local model.
    pub queued: bool,
    /// ASK: waiting for my answer.
    pub asking: bool,
}

/// Replies being written: one slot per conversation.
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
                let s = &a.shared;
                ActiveRun { run: a.run_id, session: a.session_id, kind: "reply", model: a.model.clone(), reading: s.reading.lock().unwrap_or_else(|e| e.into_inner()).clone(), queued: s.queued.load(Ordering::SeqCst), asking: s.ask.waiting() }
            })
            .collect()
    }
    pub fn occupy(&self, run_id: i64, session_id: i64, model: &str, shared: Arc<Shared>) {
        self.lock().push(Active { run_id, session_id, model: model.to_string(), shared, task: None });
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
        self.lock().iter().find(|a| a.run_id == run_id).map(|a| a.shared.clone()).filter(|s| s.ask.answer(ask_id, text))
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
    finalize(app, &a.shared, state, None);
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

/// The reply's end (done, failed or 停止): its file written if 柚子 writes it itself (drafts.rs `land`), the card to the
/// page.
fn land(app: &AppHandle, shared: &Shared) {
    use super::drafts;
    let st = app.state::<AppState>();
    let place = super::fileundo::Place::of(app);
    let Ok(Some(l)) = st.youzi.with_db(|c| drafts::landing(c, &shared.draft.lock().unwrap_or_else(|e| e.into_inner()))) else { return };
    let Ok(w) = drafts::Writing::begin(l.run_id) else { return };
    let r = drafts::write_landing(&place, &l);
    if let Ok(edit) = st.youzi.with_db(|c| drafts::landed(c, &l, r)) {
        let _ = shared.channel.send(StreamEvent::Edit { edit });
    }
    drop(w);
}

/// Saves the outcome once, tells the page, frees the slot. The main conversation's reply loses its mood line, then
/// the queue may go (talk.rs).
fn finalize(app: &AppHandle, shared: &Shared, state: &'static str, error: Option<String>) {
    if shared.done.swap(true, Ordering::SeqCst) {
        return;
    }
    land(app, shared);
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
    if reads_files && sources.iter().any(|s| s.kind == reading::Kind::Attachment) {
        let st = app.state::<AppState>();
        let kept: Vec<reading::Source> = sources.iter().filter(|s| s.kind != reading::Kind::Attachment).cloned().collect();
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
    let text = kb.is_some() && st.youzi.with_db(|c| st.search.with_db(|s| Ok(!skills::toolbox::editable(c, Some(s), &[], None, kb.as_ref()).is_empty()))).unwrap_or(false);
    let ctx = skills::Ctx { files: false, kb: kb.is_some(), text, scheduled: false, pdf: kb.is_some(), tables: kb.is_some(), docs: kb.is_some() };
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
    /// Its files (读文件) and the 知识库 it may search (查知识库).
    materials: Vec<skills::files::Material>,
    kb: Option<knowledge::Scope>,
    /// What Word 工具箱 / 文本工具箱 may change.
    word_files: Vec<skills::toolbox::Editable>,
    text_files: Vec<skills::toolbox::Editable>,
    excel_files: Vec<skills::toolbox::Editable>,
    /// Where files are written without a click, and what holds them (fileundo.rs).
    place: super::fileundo::Place,
    /// Someone may answer a 问我 card (a new file's folder): not a 定时任务, a 委派, 备份's look.
    can_ask: bool,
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

    /// The files this question may hand the engine: its own files (stored copies; a table or document Excel 工具箱 /
    /// Word 工具箱 may change: the original) and its 知识库's; the file this reply proposed changes to as the card leaves
    /// it.
    fn engine_files(&self) -> Vec<skills::enginekit::Allowed> {
        let st = self.app.state::<AppState>();
        let dir = st.youzi.files_dir().to_path_buf();
        let mut out: Vec<skills::enginekit::Allowed> = st
            .youzi
            .with_db(|c| {
                Ok(self
                    .materials
                    .iter()
                    .filter_map(|m| {
                        // a file Excel 工具箱 / Word 工具箱 may change: its original as it is now (else the stored copy, read only)
                        let original = self.excel_files.iter().chain(&self.word_files).any(|f| f.name == m.name).then(|| files::source_of(c, m.artifact).ok().flatten()).flatten().map(std::path::PathBuf::from);
                        let path = original.or_else(|| files::path_of(c, &dir, m.artifact).ok())?;
                        Some(skills::enginekit::Allowed { id: m.name.clone(), path, artifact: Some(m.artifact), kb: None })
                    })
                    .collect())
            })
            .unwrap_or_default();
        if let Some(scope) = &self.kb {
            let listed = st.search.with_db(|c| knowledge::listed(c, scope)).unwrap_or_default();
            out.extend(listed.into_iter().filter(|l| l.source.kind == "folder").filter_map(|l| {
                let path = knowledge::file_path(&l.source, &l.path).ok()?;
                Some(skills::enginekit::Allowed { id: l.shown.clone(), path, artifact: None, kb: Some(knowledge::KbRef { source: l.source.id, path: l.path.clone(), library: l.library.clone() }) })
            }));
        }
        self.shared.draft.lock().unwrap_or_else(|e| e.into_inner()).over(&mut out);
        out
    }

    /// A new file's folder (word_create, excel_create's `folder`): one allowed before (or the Desktop) as it is; one not
    /// allowed yet is asked about with a 问我 card (yes: remembered); otherwise the Desktop and why. (the folder, a word
    /// for the model)
    async fn new_folder(&self, asked: Option<&str>) -> (Option<String>, Option<String>) {
        use super::fileundo::{self, Folder};
        let st = self.app.state::<AppState>();
        let to_desktop = |why: &str| (None, Some(format!("没存到「{}」（{why}），存到桌面。", asked.unwrap_or_default())));
        match st.youzi.with_db(|c| Ok(self.place.folder_for(c, asked))).unwrap_or(Folder::Desktop("读不了设置")) {
            Folder::Use(p) => (Some(p.display().to_string()), None),
            Folder::Desktop(why) => to_desktop(why),
            Folder::Ask(_) if !self.can_ask => to_desktop("没人能答应存到别的文件夹"),
            Folder::Ask(p) => match self.ask_questions(&[fileundo::ask_folder(&p)]).await {
                Ok(answer) if skills::enginekit::said_yes(&answer) => {
                    let _ = st.youzi.with_db(|c| fileundo::allow_folder(c, &p));
                    (Some(p.display().to_string()), None)
                }
                _ => to_desktop("用户没同意"),
            },
        }
    }

    /// 引擎工具 (skills/enginekit.rs): one `engine call` on the question's files, off the main thread. A paid call the
    /// engine's spend rule asks about waits for a 问我 card first; no sends nothing.
    async fn engine(&mut self, call: &ToolCall, budget: i64) -> data::Answer {
        use skills::enginekit;
        let name = call.name.clone();
        let failed = |text: String| data::Answer { module: None, label: format!("引擎 · {name} · 没成"), state: "failed", text: format!("没成：{text}"), records: vec![] };
        let cloud = matches!(self.target, Target::Cloud { .. });
        let room = MAX_IMAGES.saturating_sub(self.looked);
        let real = self.app.state::<AppState>().youzi.mode == super::Mode::Real;
        let args = match enginekit::adjust(&name, serde_json::from_str(&call.arguments).unwrap_or_default(), cloud, room, real) {
            Ok(a) => a,
            Err(e) => return failed(e),
        };
        let allowed = self.engine_files();
        if enginekit::writes(&name) {
            return self.engine_write(&name, &args, &allowed).await;
        }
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

    /// Excel 工具箱's and Word 工具箱's write tools (drafts.rs): the call runs off the lock on the reply's latest version;
    /// what it made goes into the card (or, rejected or a preview, only to the model).
    async fn engine_write(&mut self, name: &str, args: &serde_json::Value, allowed: &[skills::enginekit::Allowed]) -> data::Answer {
        use skills::enginekit;
        let (what, files) = if name.starts_with("word_") { ("Word 工具箱", &self.word_files) } else { ("Excel 工具箱", &self.excel_files) };
        let failed = |text: String| data::Answer { module: None, label: format!("{what} · {name} · 没成"), state: "failed", text: format!("没成：{text}"), records: vec![] };
        if self.reads_only {
            return failed("你只能读文件，不能改或新建。".into());
        }
        // a new file's folder: Pomelo's own argument, decided (asked) here
        let mut args = args.clone();
        let mut folder_note = None;
        if name == super::drafts::CREATE || name == super::drafts::WORD_CREATE {
            let asked = args.as_object_mut().and_then(|o| o.remove("folder")).and_then(|f| f.as_str().map(str::to_string));
            let (folder, note) = self.new_folder(asked.as_deref()).await;
            if let Some(f) = folder {
                args["folder"] = serde_json::json!(f);
            }
            folder_note = note;
        }
        let args = &args;
        let st = self.app.state::<AppState>();
        let place = &self.place;
        let shared = self.shared;
        let plan = match st.youzi.with_db(|c| super::drafts::plan(c, &shared.draft.lock().unwrap_or_else(|e| e.into_inner()), files, name, args, place)) {
            Ok(p) => p,
            Err(e) => return failed(e),
        };
        let who = enginekit::app_and_ledger(st.youzi.mode);
        let (p, a, done) = (plan.clone(), allowed.to_vec(), self.shared.done.clone());
        let called = tauri::async_runtime::spawn_blocking(move || super::drafts::call(&enginekit::known(), &p, &a, who, &|| done.load(std::sync::atomic::Ordering::SeqCst))).await;
        let out = match called {
            Ok(Ok(engine_core::runtime::Called::Done(out))) => out,
            Ok(Ok(engine_core::runtime::Called::Failed(e))) => return enginekit::failed(name, &e),
            Ok(Ok(engine_core::runtime::Called::Quote { .. })) => return failed("要先问花钱".into()),
            Ok(Err(e)) => return failed(e),
            Err(e) => return failed(e.to_string()),
        };
        match st.youzi.with_db(|c| super::drafts::settle(c, &mut shared.draft.lock().unwrap_or_else(|e| e.into_inner()), &plan, allowed, &out)) {
            Ok((text, carded)) => {
                let text = match &folder_note {
                    Some(n) if carded => format!("{n}\n{text}"),
                    _ => text,
                };
                if carded {
                    if let Ok(Some(edit)) = st.youzi.with_db(|c| work::edit_of(c, self.shared.run_id)) {
                        let _ = self.shared.channel.send(StreamEvent::Edit { edit });
                    }
                }
                let file = plan.target.as_ref().map_or_else(|| args["name"].as_str().unwrap_or("").to_string(), |t| t.id.clone());
                let did = if carded { "改了" } else if super::drafts::previewed(&plan) { "预览" } else { "没改" };
                data::Answer { module: None, label: format!("{what} · {name} · {file} · {did}"), state: if carded || super::drafts::previewed(&plan) { "ok" } else { "failed" }, text, records: vec![] }
            }
            Err(e) => failed(e),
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
            Some(H::Text) if self.reads_only && !matches!(serde_json::from_str::<serde_json::Value>(&call.arguments).unwrap_or_default()["view"].as_str(), Some("files" | "read")) => {
                data::Answer { module: None, label: "工具箱 · 只能读".into(), state: "failed", text: "你只能列出和读文件（view 用 files 或 read），不能改或新建。".into(), records: vec![] }
            }
            Some(H::Text) => {
                let files = &self.text_files;
                let st = self.app.state::<AppState>();
                let place = &self.place;
                let (a, changed) = st
                    .youzi
                    .with_db(|c| Ok(skills::toolbox::run(c, self.shared.run_id, files, &call.arguments, budget, place)))
                    .unwrap_or_else(|e| (data::Answer { module: None, label: "工具箱 · 没成".into(), state: "failed", text: format!("没成：{e}"), records: vec![] }, false));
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
        let word = st.youzi.with_db(|c| Ok(st.search.with_db(|s| Ok(skills::toolbox::editable_word(c, Some(s), &request.sources, request.edit.as_ref(), kb.as_ref()))).unwrap_or_else(|_| skills::toolbox::editable_word(c, None, &request.sources, request.edit.as_ref(), None)))).unwrap_or_default();
        let text = st.youzi.with_db(|c| Ok(st.search.with_db(|s| Ok(skills::toolbox::editable(c, Some(s), &request.sources, request.edit.as_ref(), kb.as_ref()))).unwrap_or_else(|_| skills::toolbox::editable(c, None, &request.sources, request.edit.as_ref(), None)))).unwrap_or_default();
        (word, text)
    };
    let excel_files = {
        let st = app.state::<AppState>();
        st.youzi.with_db(|c| Ok(st.search.with_db(|s| Ok(skills::toolbox::editable_excel(c, Some(s), &request.sources, kb.as_ref()))).unwrap_or_else(|_| skills::toolbox::editable_excel(c, None, &request.sources, None)))).unwrap_or_default()
    };
    let ctx = skills::Ctx { files: !materials.is_empty(), kb: kb.is_some(), text: !text_files.is_empty(), scheduled: request.read_only, pdf: offers_pdf(request.read_only, worker, kb.is_some(), &materials), tables: kb.is_some() || materials.iter().any(|m| super::office::is_table(&skills::files::ext_of(&m.name))), docs: kb.is_some() || !word_files.is_empty() || materials.iter().any(|m| super::office::is_doc(&skills::files::ext_of(&m.name))) };
    // earlier lookups go with their questions only where this model may still see them
    let scene = if jan { tools::Scene::Janitor } else if worker { tools::Scene::Worker } else if rec.is_some() { tools::Scene::Record } else if request.read_only { tools::Scene::Scheduled } else { tools::Scene::Chat };
    // 问我 not in 备份's automatic look (nobody may be there to answer)
    // the 记忆本 is written in the main conversation and a 子对话 with 写记忆 (2.0 P5, P6); a 子对话 has the groups it ticked
    // a 委派's own conversation has nobody to answer 问我 either; a 临时会话 doesn't delegate
    let ((groups, memo_groups), temp) = app.state::<AppState>().youzi.with_db(|c| Ok((session_tools(c, shared.session_id)?, is_temp(c, shared.session_id)))).unwrap_or(((None, None), false));
    let situation = tools::Situation { asked: request.skills.clone(), ctx, unattended: unattended(&request.prompt, delegated.is_some()), memo_groups, groups, temp };
    // 第一次见面's greeting: no tools nor how to look things up (12-06 正式版: 26K of them, and Flash Max wrote a reply to a
    // conversation it made up)
    let mut lookup = match access_for(&app, &route).filter(|_| question != memory::GREETING) {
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
        for files in [skills::toolbox::note(&l.tools, &text_files), skills::toolbox::engine_note(&l.tools, "word", &word_files), skills::toolbox::engine_note(&l.tools, "excel", &excel_files), images] {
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
            let place = super::fileundo::Place::of(&app);
            let can_ask = matches!(scene, tools::Scene::Chat | tools::Scene::Record) && !situation.unattended;
            let mut host = AppHost { app: &app, shared: &shared, target: route.target.clone(), last: Instant::now(), access: l.access, today: l.today, sources, question: question.clone(), materials, kb, word_files, text_files, excel_files, place, can_ask, images: vec![], looked: 0, cards, record: rec.map(|(s, _)| s), reads_only: worker };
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
    let shared = Arc::new(Shared { run_id: b.run_id, reply_id: b.reply_id, session_id: b.session_id, main, buf: Mutex::default(), done: Arc::default(), channel: on_event, reading: Mutex::default(), queued: AtomicBool::new(false), ask: Default::default(), draft: Mutex::new(super::drafts::Draft::new(b.run_id)) });
    st.youzi.runs.occupy(b.run_id, b.session_id, &route.model, shared.clone());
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
    let window = Some(context::window(&route).await);
    let extras = Extras { attachments, passages, page, skills, greeting: false, tag: None, window };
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
pub async fn youzi_edit(app: AppHandle, message_id: i64, text: String, passages: Vec<Passage>, on_event: Channel<StreamEvent>) -> Result<Sent, String> {
    let route = prepare(&app, session_of_message(&app, message_id)?).await?;
    let window = Some(context::window(&route).await);
    let b = app.state::<AppState>().youzi.with_db(|c| begin_version_in(c, message_id, Some(&text), &route.model, &route.name, &passages, window))?;
    Ok(start(&app, b, route, on_event))
}

/// A new version of a reply (regenerate, or retry a failed / stopped / interrupted one).
#[tauri::command]
pub async fn youzi_regenerate(app: AppHandle, message_id: i64, passages: Vec<Passage>, on_event: Channel<StreamEvent>) -> Result<Sent, String> {
    let route = prepare(&app, session_of_message(&app, message_id)?).await?;
    let window = Some(context::window(&route).await);
    let b = app.state::<AppState>().youzi.with_db(|c| begin_version_in(c, message_id, None, &route.model, &route.name, &passages, window))?;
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

/// Stops the reply (what arrived so far is kept, marked cancelled).
#[tauri::command]
pub fn youzi_stop(app: AppHandle, run_id: i64) -> Result<(), String> {
    let st = app.state::<AppState>();
    if let Some(a) = st.youzi.runs.take(run_id) {
        end_active(&app, a, "cancelled");
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests;
