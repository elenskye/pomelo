//! Conversations:
//! - A session's displayed path starts at `active_root_id` and follows each message's
//!   `active_child_id`; versions are siblings. Damaged links fall back to the newest child.
//! - Sending appends a question and an empty streaming reply to the end of that path in one
//!   transaction (a new session is created in the same step: drafts never leave empty sessions),
//!   then one background task streams the reply: deltas go to the page, the text is checkpointed
//!   every 0.75 s, and the run is finished exactly once (completed / failed / cancelled /
//!   interrupted on quit). One reply at a time per conversation; different conversations,
//!   定时任务 and assistants run side by side.
//! - Versions: editing a question adds a sibling question + reply; regenerate / retry add
//!   a sibling reply under the same question. Each version keeps its own continuation; switching
//!   just repoints the path (not undoable: it is navigation). A version's request only carries the
//!   question's ancestors.
//! - Title = the first non-empty line of the first question (40 chars) unless the user renamed it
//!   (editing the first question re-titles an auto title).
//! - What the model gets (context.rs): the composed instructions, the summaries of what came before the recent text
//!   (tidy.rs), the recent text and the question, fitted into the model's window when the reply starts.
//! - Files: a question keeps its attachments; an edited question keeps them too. The material goes with the question, or is read in
//!   segments when it doesn't fit (reading.rs). Retrieved passages are kept with the run.
//! - The 记忆本's archive memos found for the question (`generate`, memory.rs) are kept with the run.
//! - Looking things up in Pomelo (data.rs): a reply may call the modules' read-only tools
//!   for up to `data::MAX_ROUNDS` rounds, then must answer. Room is kept for the definitions and the
//!   results (cut to fit); each lookup is saved with the run (run_queries) and shown as it happens.
//!   A service that refuses tools gets the question again without them (one 「不支持查数据」 entry).
//!   Not with material read in segments.
//! - Writing (act/): write tools only propose; proposals join the reply's card (saved and
//!   sent as it grows) and are not 「查了」 lookups. Confirming happens later, from the page. After the
//!   lookup rounds one more round offers only the write tools (looking up the record took them all —
//!   seen on the real model), then the reply must answer.
//! - Skills (skills/): the ones on and automatic are offered with every reply, the ones
//!   a question asks for (runs.skills, copied to its new versions) too. 联网 asked for: Rust searches
//!   with the question before the first round and puts the results after it (no `tool_choice:
//!   required` — a service that refuses it left nothing searched); the tool stays for more searches.
//!   Their results are web sources and 「查了」 entries. A 新书影 proposal takes its creator / country /
//!   类型 from 书单 / 影单检索 first.
//! - Citations (cite.rs): retrieved passages and what 柚子's search finds are numbered as
//!   the reply goes (saved and sent as they grow); the reply cites them as [n].
//! - 知识库 (knowledge.rs): its passages go with the question (the page retrieves them before sending,
//!   `youzi_retrieve`); a new conversation keeps the draft's switch and libraries. A folder's
//!   passage has no stored copy, so reading in segments keeps no note row for it.
//! - Work (work.rs): a question may carry a file to change (改文件; its new versions keep
//!   it); its reply proposes changes paragraph by paragraph into a card instead of answering. Any reply
//!   can be saved as Word.
//! - Asking me (ASK, ask.rs): a cloud model's reply may stop at a card of questions and wait, its task suspended, until I
//!   answer on the card; the answer goes on as a tool result. The conversation stays busy meanwhile.
//! - Tools (tools/): what a reply is offered comes from `tools::offer` only (by its scene: a conversation, a
//!   定时任务, the 复盘 record, DevJanitor's Agent); a call runs by its entry's `Handler`.
//! - Sessions have a kind (talk.rs). The main conversation (one, no title, never deleted) has no versions: only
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

mod runs;
mod compose;
mod lookups;
mod gate;
mod host;
mod generate;
pub use runs::*;
use compose::*;
pub(crate) use lookups::*;
use gate::*;
use host::*;
use generate::*;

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
    /// Replies: what they delegated (their 委派卡).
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
    /// 第一次见面: the prompt is no message of mine; the reply opens the conversation.
    pub greeting: bool,
    /// Joined from elsewhere (a 委派's conclusion): the question is tagged so, unseen until looked at.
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
    Ok(Turn { id: m.id, role: m.role.clone(), content, state: m.state.clone(), queries, asks: m.asks.clone(), cards: format!("{}{}", janitor::in_history(&m.janitor), work::in_history(m.edit.as_ref())) })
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
    // the main conversation and a 子对话: only the recent text is history (tidy.rs), and only it is read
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
/// The main conversation has no versions: only its last question, and the old question or reply goes (what was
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
        let cards = if m.role == "assistant" { format!("{}{}", janitor::in_history(&janitor::of_message(&tx, m.id)?), work::in_history(work::of_message(&tx, m.id)?.as_ref())) } else { String::new() };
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
    // a 子对话's own 模型预设 (a deleted one: 柚子现在选的)
    let own = st.youzi.with_db(|c| Ok(if super::talk::kind(c, session_id)? == super::talk::SIDE { super::library::setup(c, session_id)?.profile } else { None })).ok().flatten();
    match own {
        Some(code) => super::schedule::route(&st.youzi, Some(&code)),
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
    let reply = st.youzi.runs.answer(run, ask_id, ask::Said { answers, text: text.clone() });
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
    // the attachments go into the Inbox too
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
