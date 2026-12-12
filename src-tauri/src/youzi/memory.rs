//! 记忆本 (2.0 P5; requirements「柚子（AI）· 记忆本」).
//! - Groups are mine (the 手册 adds, renames, orders, deletes an empty one); 柚子 files only into existing ones. A memo is
//!   one thing, 1–80 characters, pinned (常驻: the whole layer goes with every sentence of the main conversation, temp
//!   sessions and schedules' runs, `section`) or archive (档案: per sentence of the main conversation the vector service
//!   picks `POOL` (cosine ≥ 0.30), the rerank model keeps 6 (`find_archive`); they go after the sentence and are kept with
//!   the run in `run_memories`).
//! - 柚子 writes through its tools (自己做, main conversation only: `TOOLS`), one undoable step each, a 「记下了」 line
//!   under the reply. Rust turns down: over 80; relative time (今天、下周、最近… `RELATIVE`); what looks like a
//!   password, an ID or card number, a code (`secret`); the same text as another; a new one too like another (cosine ≥
//!   0.9: the answer names that one to rewrite). I edit anything in the 手册 (length and secrets checked).
//! - Every change writes `memo_history` (before, after, who, the reply, the tidy); a deleted or merged-away memo keeps
//!   its history.
//! - 「用到」: each sentence of the main conversation is scored against the pinned layer by the rerank model; those at
//!   USE_MIN or more get `memo_uses` (bookkeeping, never undone; nothing when the rerank model can't be used).
//! - 整理 (tidy.rs's pass, the 整理 preset): when the pinned layer is over PINNED_MAX or I asked (pref `memo.tidy`,
//!   the 手册 or memory_tidy). The model proposes merges, rewrites and moves as JSON; Rust checks each like a tool
//!   call and applies the good ones as one undoable step; pinned memos 60 days old and unused for 60 days (while 用到
//!   is being recorded at all) go to the archive too, then — still over PINNED_MAX — the longest unused, down to it. A line
//!   in the main conversation lists what changed (after the reply being written; none for a full book's 整理 that changed
//!   nothing). The history pointing at a reply regenerated away leads to its new one (`replaced`). What it is
//!   told is mine to change (prompts.rs `TIDY_KEY`; the JSON stays the program's).
//! - Vectors are a cache in search.db (`memory_vectors`, keyed by memo id with the text's hash and the space: embed.rs
//!   `Space`, `CHUNKS`).

use super::data::{Answer, Rec};
use super::embed::{self, Input, Space};
use super::store::{self, NOW};
use crate::modules::common::{err, Tx};
use crate::modules::todo::today;
use crate::AppState;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager, State};

/// The groups migration 50 starts with (the 手册 lists the tools with these).
pub const START_GROUPS: [&str; 6] = ["关于我", "正在进行", "偏好和口味", "相处方式", "人和关系", "定下的事"];
pub const MAX_CHARS: usize = 80;
pub const PINNED_MAX: usize = 80;
pub const STALE_DAYS: i64 = 60;
/// Archive memos per sentence: the pool and what is kept.
const POOL: usize = super::rerank::CANDIDATES;
const POOL_MIN: f32 = 0.30;
pub const LIMIT: usize = 6;
/// Without the rerank model.
const MIN_SCORE: f32 = 0.35;
/// A new memo this like another isn't added.
const SAME: f32 = 0.9;
/// A rerank score that counts as 用到 (jina-reranker-v3.5's cosine: related ≥ 0.19, unrelated 99th percentile −0.02).
const USE_MIN: f32 = 0.2;
/// Version of what a memo's vector is made from (its whole text): search.db `memory_vectors.chunk_version`.
pub const CHUNKS: i64 = 1;
/// I asked for a 整理 (a preference: not undone).
pub const TIDY_PREF: &str = "memo.tidy";

pub const ADD: &str = "memory_add";
pub const EDIT: &str = "memory_edit";
pub const MERGE: &str = "memory_merge";
pub const MOVE: &str = "memory_move";
pub const DELETE: &str = "memory_delete";
pub const FIND: &str = "memory_find";
pub const TIDY: &str = "memory_tidy";

/// What a memo must not say: time that goes stale.
/// (「下下周」「这周末」「今年年底」 are caught by what they contain; 「周末」「月底」「年底」「上次」「下次」 alone aren't here: 「每个
/// 周末去爬山」 is a habit, 「2026 年底」 a date, and 上次 / 下次 have no date to write instead.)
pub const RELATIVE: &[&str] = &[
    "今天", "明天", "昨天", "前天", "后天", "最近", "近期", "近来", "这几天", "前几天", "过几天", "刚才", "刚刚", "下周", "上周", "这周", "本周", "下个月", "上个月", "这个月", "本月", "下月", "上月", "明年", "去年", "今年", "下礼拜", "上礼拜",
    "今早", "今晨", "今晚", "昨晚", "明早", "明晚", "前年", "后年", "这两天", "前两天", "前阵子", "这阵子",
];

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub id: i64,
    pub name: String,
    pub position: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Memo {
    pub id: i64,
    pub group_id: i64,
    pub group: String,
    pub content: String,
    /// pinned | archive
    pub layer: String,
    pub created_at: String,
    pub updated_at: String,
    pub last_used: Option<String>,
}

impl Memo {
    pub fn pinned(&self) -> bool {
        self.layer == "pinned"
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct History {
    pub id: i64,
    pub memo_id: i64,
    pub action: String,
    pub before: Option<String>,
    pub after: Option<String>,
    pub by: String,
    pub message_id: Option<i64>,
    pub tidy_id: Option<i64>,
    pub created_at: String,
}

/// A memo as a reply's run received it (archive memos found for its sentence).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsedMemory {
    pub memory_id: Option<i64>,
    pub content: String,
    pub noted_on: String,
}

/// Who made a change and from where.
#[derive(Debug, Clone, Copy, Default)]
pub struct By {
    pub who: &'static str,
    pub message: Option<i64>,
    pub tidy: Option<i64>,
}

impl By {
    pub fn me() -> By {
        By { who: "me", ..Default::default() }
    }
    pub fn youzi(message: Option<i64>) -> By {
        By { who: "youzi", message, tidy: None }
    }
}

// ---------- reading ----------

pub fn groups(conn: &Connection) -> Result<Vec<Group>, String> {
    let mut st = conn.prepare("SELECT id, name, position FROM memo_groups ORDER BY position, id").map_err(err)?;
    let rows = st.query_map([], |r| Ok(Group { id: r.get(0)?, name: r.get(1)?, position: r.get(2)? })).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

/// All memos: by group, pinned first, oldest first.
pub fn list(conn: &Connection) -> Result<Vec<Memo>, String> {
    let mut st = conn
        .prepare(
            "SELECT m.id, m.group_id, g.name, m.content, m.layer, m.created_at, m.updated_at, u.last_used FROM memos m JOIN memo_groups g ON g.id = m.group_id
             LEFT JOIN memo_uses u ON u.memo_id = m.id ORDER BY g.position, g.id, m.layer = 'archive', m.id",
        )
        .map_err(err)?;
    let rows = st
        .query_map([], |r| Ok(Memo { id: r.get(0)?, group_id: r.get(1)?, group: r.get(2)?, content: r.get(3)?, layer: r.get(4)?, created_at: r.get(5)?, updated_at: r.get(6)?, last_used: r.get(7)? }))
        .map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

pub fn pinned(conn: &Connection) -> Result<Vec<Memo>, String> {
    Ok(list(conn)?.into_iter().filter(Memo::pinned).collect())
}

pub(crate) fn get(conn: &Connection, id: i64) -> Result<Memo, String> {
    list(conn)?.into_iter().find(|m| m.id == id).ok_or_else(|| format!("没有编号 {id} 的记忆"))
}

pub fn history(conn: &Connection, id: i64) -> Result<Vec<History>, String> {
    let mut st = conn.prepare("SELECT id, memo_id, action, before, after, by, message_id, tidy_id, created_at FROM memo_history WHERE memo_id = ?1 ORDER BY id DESC").map_err(err)?;
    let rows = st
        .query_map([id], |r| Ok(History { id: r.get(0)?, memo_id: r.get(1)?, action: r.get(2)?, before: r.get(3)?, after: r.get(4)?, by: r.get(5)?, message_id: r.get(6)?, tidy_id: r.get(7)?, created_at: r.get(8)? }))
        .map_err(err)?;
    let mut out: Vec<History> = rows.collect::<Result<_, _>>().map_err(err)?;
    let moved: std::collections::HashMap<String, i64> = store::pref_get(conn, REPLACED)?.unwrap_or_default();
    for h in out.iter_mut() {
        // a reply regenerated away: its new one (and that one's, if it went too)
        for _ in 0..32 {
            match h.message_id.and_then(|m| moved.get(&m.to_string())) {
                Some(next) => h.message_id = Some(*next),
                None => break,
            }
        }
    }
    Ok(out)
}

/// Replies regenerated away that the history points at → the reply that took their place (a preference: the rows
/// themselves were written by undoable steps, and changing them would block ⌘Z).
const REPLACED: &str = "memo.replaced";

/// The main conversation's `gone` messages (an old reply, an old question with its replies) make way for `reply`
/// (chat.rs `retire`): the history pointing at them leads there.
pub fn replaced(conn: &Connection, gone: &[i64], reply: i64) -> Result<(), String> {
    let mut moved: std::collections::HashMap<String, i64> = store::pref_get(conn, REPLACED)?.unwrap_or_default();
    let mut changed = false;
    for g in gone {
        // one led here earlier leads on
        for to in moved.values_mut().filter(|to| **to == *g) {
            *to = reply;
            changed = true;
        }
        if conn.query_row("SELECT EXISTS (SELECT 1 FROM memo_history WHERE message_id = ?1)", [g], |r| r.get::<_, bool>(0)).map_err(err)? {
            moved.insert(g.to_string(), reply);
            changed = true;
        }
    }
    if !changed {
        return Ok(());
    }
    store::pref_set(conn, REPLACED, &moved)
}

/// The pinned layer as the system message carries it ([编号] for the tools); empty groups left out.
pub fn section(conn: &Connection) -> Result<String, String> {
    let all = pinned(conn)?;
    let mut out = String::from("【记忆本 · 常驻】柚子记下的关于我的事（方括号里是编号，改、合并、挪、删时用）：");
    if all.is_empty() {
        out.push_str("\n记忆本还是空的。");
        return Ok(out);
    }
    let mut group = String::new();
    for m in &all {
        if m.group != group {
            group = m.group.clone();
            out.push_str(&format!("\n### {group}"));
        }
        out.push_str(&format!("\n- [{}] {}", m.id, m.content));
    }
    Ok(out)
}

pub const ARCHIVE_HEAD: &str = "【档案里的记忆：和这句话可能有关、从档案里找回来的（编号同上）。用得上就用，用不上就别提】";

/// The archive memos found for a sentence, as they go after it (empty for none).
pub fn archive_block(used: &[UsedMemory]) -> String {
    if used.is_empty() {
        return String::new();
    }
    let lines: Vec<String> = used.iter().map(|m| format!("- [{}] {}（记于 {}）", m.memory_id.unwrap_or(0), m.content, m.noted_on)).collect();
    format!("{ARCHIVE_HEAD}\n{}", lines.join("\n"))
}

/// The book as Markdown (导出).
pub fn markdown(conn: &Connection) -> Result<String, String> {
    let all = list(conn)?;
    let mut out = String::from("# 柚子的记忆本\n");
    for g in groups(conn)? {
        let mine: Vec<&Memo> = all.iter().filter(|m| m.group_id == g.id).collect();
        if mine.is_empty() {
            continue;
        }
        out.push_str(&format!("\n## {}\n", g.name));
        for (layer, title) in [("pinned", "常驻"), ("archive", "档案")] {
            let these: Vec<&&Memo> = mine.iter().filter(|m| m.layer == layer).collect();
            if !these.is_empty() {
                out.push_str(&format!("\n### {title}\n\n"));
                for m in these {
                    out.push_str(&format!("- {}（{}）\n", m.content, m.updated_at.get(..10).unwrap_or("")));
                }
            }
        }
    }
    Ok(out)
}

// ---------- the rules ----------

fn norm(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Looks like a password, a code, an ID or card number.
pub fn secret(text: &str) -> bool {
    // 15+ digits in a row (spaces and dashes between them allowed): an ID or card number
    let mut run = 0;
    for c in text.chars() {
        if c.is_ascii_digit() {
            run += 1;
            if run >= 15 {
                return true;
            }
        } else if c != ' ' && c != '-' {
            run = 0;
        }
    }
    // a code word with what could be one right after it (「密码是 abcd1234」), not anywhere in the text (「密码学课 2026 年」)
    code_after(text, &["密码", "验证码", "口令", "动态码", "password", "pin码", "pin 码", "cvv", "安全码"], 4) || code_after(text, &["身份证", "卡号", "护照号", "证件号", "银行卡"], 6)
}

/// Between a code word and its code: at most this many characters…
const CODE_GAP: usize = 6;
/// …of these (spaces, punctuation and ASCII words count too): 「是」「改成了」「设为」「：」.
const CODE_LINKS: &str = "是为成改设换用叫了都号码的：:=＝，,、 ";

/// One of `words` followed within CODE_GAP characters (only CODE_LINKS, punctuation or short ASCII words between) by a run
/// of `min` or more ASCII letters and digits.
fn code_after(text: &str, words: &[&str], min: usize) -> bool {
    let lower: Vec<char> = text.to_lowercase().chars().collect();
    words.iter().any(|w| {
        let w: Vec<char> = w.chars().collect();
        (0..lower.len().saturating_sub(w.len() - 1)).filter(|&i| lower[i..].starts_with(&w)).any(|i| {
            let rest = &lower[i + w.len()..];
            let mut j = 0;
            while j < rest.len() && j <= CODE_GAP {
                let c = rest[j];
                if c.is_ascii_alphanumeric() {
                    let run = rest[j..].iter().take_while(|c| c.is_ascii_alphanumeric()).count();
                    if run >= min {
                        return true;
                    }
                    j += run;
                } else if CODE_LINKS.contains(c) || c.is_ascii_punctuation() || c.is_whitespace() {
                    j += 1;
                } else {
                    return false;
                }
            }
            false
        })
    })
}

/// The relative time word `text` says, if any (「以前年轻时」「以后年纪大了」 aren't 前年 / 后年).
pub fn relative(text: &str) -> Option<&'static str> {
    RELATIVE.iter().copied().find(|w| {
        text.match_indices(*w).any(|(i, _)| !(matches!(*w, "前年" | "后年") && text[..i].ends_with(['以', '之', '然'])))
    })
}

/// A memo's text as it may be kept; `strict`: 柚子's (relative time turned down too).
pub fn check(text: &str, strict: bool) -> Result<String, String> {
    let t = text.trim().trim_start_matches(['-', '·', '*']).trim();
    let n = t.chars().count();
    if n == 0 {
        return Err("记忆不能是空的。".into());
    }
    if n > MAX_CHARS {
        return Err(format!("太长了（{n} 字）：一条只说一件事，{MAX_CHARS} 字以内。"));
    }
    if secret(t) {
        return Err("像是密码、证件号、卡号或验证码：这些永远不记。".into());
    }
    if strict {
        if let Some(w) = relative(t) {
            return Err(format!("写了「{w}」：换成具体的日期（看上面的「今天是」），记忆不写会过时的说法。"));
        }
    }
    Ok(t.to_string())
}

pub(crate) fn group_named(conn: &Connection, name: &str) -> Result<i64, String> {
    let all = groups(conn)?;
    let n = norm(name);
    all.iter().find(|g| norm(&g.name) == n).map(|g| g.id).ok_or_else(|| format!("没有叫「{}」的组，只能用：{}", name.trim(), all.iter().map(|g| g.name.as_str()).collect::<Vec<_>>().join("、")))
}

fn group_exists(conn: &Connection, id: i64) -> Result<(), String> {
    conn.query_row("SELECT id FROM memo_groups WHERE id = ?1", [id], |r| r.get::<_, i64>(0)).optional().map_err(err)?.map(|_| ()).ok_or_else(|| "这个组已经不在了".into())
}

/// Another memo with the same text (`but`: the one being changed).
fn same_text(conn: &Connection, text: &str, but: &[i64]) -> Result<Option<Memo>, String> {
    let n = norm(text);
    Ok(list(conn)?.into_iter().find(|m| !but.contains(&m.id) && norm(&m.content) == n))
}

fn log(conn: &Connection, memo: i64, action: &str, before: Option<&str>, after: Option<&str>, by: By) -> Result<(), String> {
    conn.execute(
        "INSERT INTO memo_history (memo_id, action, before, after, by, message_id, tidy_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![memo, action, before, after, by.who, by.message, by.tidy],
    )
    .map(|_| ())
    .map_err(err)
}

// ---------- changes (each its caller's undo step) ----------

pub fn add(conn: &Connection, group: i64, text: &str, layer: &str, by: By) -> Result<i64, String> {
    let content = check(text, by.who != "me")?;
    if let Some(m) = same_text(conn, &content, &[])? {
        return Err(format!("和编号 {} 那条一样：「{}」。", m.id, m.content));
    }
    let tx = Tx::begin(conn)?;
    group_exists(&tx, group)?;
    tx.execute("INSERT INTO memos (group_id, content, layer) VALUES (?1, ?2, ?3)", params![group, content, layer]).map_err(err)?;
    let id = tx.last_insert_rowid();
    log(&tx, id, "add", None, Some(&content), by)?;
    tx.commit()?;
    Ok(id)
}

/// A new text and / or another group.
pub fn edit(conn: &Connection, id: i64, text: Option<&str>, group: Option<i64>, by: By) -> Result<Memo, String> {
    let old = get(conn, id)?;
    let tx = Tx::begin(conn)?;
    if let Some(t) = text {
        let content = check(t, by.who != "me")?;
        if let Some(m) = same_text(&tx, &content, &[id])? {
            return Err(format!("和编号 {} 那条一样：「{}」：要合并就用 {MERGE}。", m.id, m.content));
        }
        if content != old.content {
            tx.execute(&format!("UPDATE memos SET content = ?1, updated_at = {NOW} WHERE id = ?2"), params![content, id]).map_err(err)?;
            log(&tx, id, "edit", Some(&old.content), Some(&content), by)?;
        }
    }
    if let Some(g) = group.filter(|g| *g != old.group_id) {
        group_exists(&tx, g)?;
        tx.execute(&format!("UPDATE memos SET group_id = ?1, updated_at = {NOW} WHERE id = ?2"), params![g, id]).map_err(err)?;
        let name: String = tx.query_row("SELECT name FROM memo_groups WHERE id = ?1", [g], |r| r.get(0)).map_err(err)?;
        log(&tx, id, "group", Some(&old.group), Some(&name), by)?;
    }
    tx.commit()?;
    get(conn, id)
}

/// Several memos become the first one (its group unless another is given; pinned if any was).
pub fn merge(conn: &Connection, ids: &[i64], text: &str, group: Option<i64>, by: By) -> Result<Memo, String> {
    let mut seen = vec![];
    for id in ids {
        if !seen.contains(id) {
            seen.push(*id);
        }
    }
    if seen.len() < 2 {
        return Err("合并要两条以上的编号。".into());
    }
    let content = check(text, by.who != "me")?;
    let olds: Vec<Memo> = seen.iter().map(|id| get(conn, *id)).collect::<Result<_, _>>()?;
    if let Some(m) = same_text(conn, &content, &seen)? {
        return Err(format!("和编号 {} 那条一样：「{}」：把它也放进来合并。", m.id, m.content));
    }
    let keep = &olds[0];
    let tx = Tx::begin(conn)?;
    let g = group.unwrap_or(keep.group_id);
    group_exists(&tx, g)?;
    let layer = if olds.iter().any(Memo::pinned) { "pinned" } else { "archive" };
    tx.execute(&format!("UPDATE memos SET content = ?1, group_id = ?2, layer = ?3, updated_at = {NOW} WHERE id = ?4"), params![content, g, layer, keep.id]).map_err(err)?;
    let before = olds.iter().map(|m| format!("「{}」", m.content)).collect::<Vec<_>>().join(" + ");
    log(&tx, keep.id, "merge", Some(&before), Some(&content), by)?;
    for m in &olds[1..] {
        tx.execute("DELETE FROM memos WHERE id = ?1", [m.id]).map_err(err)?;
        log(&tx, m.id, "merge", Some(&m.content), Some(&format!("并进编号 {}：{content}", keep.id)), by)?;
    }
    tx.commit()?;
    get(conn, keep.id)
}

pub fn set_layer(conn: &Connection, id: i64, layer: &str, by: By) -> Result<Memo, String> {
    if layer != "pinned" && layer != "archive" {
        return Err(format!("layer 只能是 pinned 或 archive，不是「{layer}」"));
    }
    let old = get(conn, id)?;
    if old.layer != layer {
        let tx = Tx::begin(conn)?;
        tx.execute(&format!("UPDATE memos SET layer = ?1, updated_at = {NOW} WHERE id = ?2"), params![layer, id]).map_err(err)?;
        log(&tx, id, if layer == "archive" { "archive" } else { "pin" }, None, Some(&old.content), by)?;
        tx.commit()?;
    }
    get(conn, id)
}

pub fn delete(conn: &Connection, id: i64, by: By) -> Result<Memo, String> {
    let old = get(conn, id)?;
    let tx = Tx::begin(conn)?;
    tx.execute("DELETE FROM memos WHERE id = ?1", [id]).map_err(err)?;
    log(&tx, id, "delete", Some(&old.content), None, by)?;
    tx.commit()?;
    Ok(old)
}

// groups: mine only

pub fn group_add(conn: &Connection, name: &str) -> Result<i64, String> {
    let name = group_name(conn, name, None)?;
    let pos: i64 = conn.query_row("SELECT coalesce(max(position), 0) + 1 FROM memo_groups", [], |r| r.get(0)).map_err(err)?;
    conn.execute("INSERT INTO memo_groups (name, position) VALUES (?1, ?2)", params![name, pos]).map_err(err)?;
    Ok(conn.last_insert_rowid())
}

fn group_name(conn: &Connection, name: &str, but: Option<i64>) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > 12 {
        return Err("组名要 1 至 12 个字。".into());
    }
    if groups(conn)?.iter().any(|g| Some(g.id) != but && norm(&g.name) == norm(n)) {
        return Err(format!("已经有「{n}」这个组了"));
    }
    Ok(n.to_string())
}

pub fn group_rename(conn: &Connection, id: i64, name: &str) -> Result<(), String> {
    group_exists(conn, id)?;
    let name = group_name(conn, name, Some(id))?;
    conn.execute("UPDATE memo_groups SET name = ?1 WHERE id = ?2", params![name, id]).map(|_| ()).map_err(err)
}

/// Only an empty group (move or delete its memos first); the last one stays.
pub fn group_delete(conn: &Connection, id: i64) -> Result<(), String> {
    group_exists(conn, id)?;
    let n: i64 = conn.query_row("SELECT count(*) FROM memos WHERE group_id = ?1", [id], |r| r.get(0)).map_err(err)?;
    if n > 0 {
        return Err("组里还有记忆".into());
    }
    if groups(conn)?.len() <= 1 {
        return Err("至少留一个组".into());
    }
    conn.execute("DELETE FROM memo_groups WHERE id = ?1", [id]).map(|_| ()).map_err(err)
}

pub fn group_order(conn: &Connection, ids: &[i64]) -> Result<(), String> {
    let tx = Tx::begin(conn)?;
    for (i, id) in ids.iter().enumerate() {
        tx.execute("UPDATE memo_groups SET position = ?1 WHERE id = ?2", params![i as i64 + 1, id]).map_err(err)?;
    }
    tx.commit()
}

/// Import (transfer.rs): the whole book replaced — groups in order, each with its memos (content, layer, created, updated);
/// history, tidies and uses go (their ids would point elsewhere).
pub fn replace_book(conn: &Connection, book: &[(String, Vec<(String, String, String, String)>)]) -> Result<(), String> {
    if book.is_empty() {
        return Err("至少留一个组".into());
    }
    let tx = Tx::begin(conn)?;
    tx.execute_batch("DELETE FROM memo_history; DELETE FROM memo_tidies; DELETE FROM memo_uses; DELETE FROM memos; DELETE FROM memo_groups;").map_err(err)?;
    for (i, (name, memos)) in book.iter().enumerate() {
        tx.execute("INSERT INTO memo_groups (name, position) VALUES (?1, ?2)", params![name, i as i64 + 1]).map_err(err)?;
        let g = tx.last_insert_rowid();
        for (content, layer, created, updated) in memos {
            tx.execute("INSERT INTO memos (group_id, content, layer, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)", params![g, content, layer, created, updated]).map_err(err)?;
        }
    }
    tx.commit()
}

// ---------- vectors ----------

fn hash(content: &str) -> String {
    super::pdf::sha256_hex(content.as_bytes())
}

fn cached(search: &Connection, space: &Space) -> Result<Vec<(i64, String, Vec<f32>)>, String> {
    let mut st = search.prepare("SELECT memory_id, content_hash, vector FROM memory_vectors WHERE model = ?1 AND dimension = ?2 AND chunk_version = ?3").map_err(err)?;
    let rows = st
        .query_map(params![space.model, space.dimension, space.chunks], |r| {
            let b: Vec<u8> = r.get(2)?;
            Ok((r.get(0)?, r.get(1)?, b.chunks_exact(4).map(|x| f32::from_le_bytes([x[0], x[1], x[2], x[3]])).collect()))
        })
        .map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

fn save_vector(search: &Connection, id: i64, space: &Space, content_hash: &str, v: &[f32]) -> Result<(), String> {
    let bytes: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
    search
        .execute(
            "INSERT INTO memory_vectors (memory_id, model, dimension, chunk_version, content_hash, vector) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(memory_id) DO UPDATE SET model = excluded.model, dimension = excluded.dimension, chunk_version = excluded.chunk_version, content_hash = excluded.content_hash, vector = excluded.vector",
            params![id, space.model, space.dimension, space.chunks, content_hash, bytes],
        )
        .map(|_| ())
        .map_err(err)
}

/// The memos' vectors (made for those missing or stale) and `query`'s.
async fn vectors(app: &AppHandle, memos: &[Memo], query: &str, input: Input) -> Result<(Vec<Vec<f32>>, Vec<f32>), String> {
    let st = app.state::<AppState>();
    let model = embed::prepare(app).await?;
    let space = Space::of(&model, CHUNKS);
    let have = st.search.with_db(|c| cached(c, &space))?;
    let mut out: Vec<Option<Vec<f32>>> = memos.iter().map(|m| have.iter().find(|h| h.0 == m.id && h.1 == hash(&m.content)).map(|h| h.2.clone())).collect();
    let missing: Vec<usize> = (0..memos.len()).filter(|i| out[*i].is_none()).collect();
    if !missing.is_empty() {
        let texts: Vec<String> = missing.iter().map(|i| memos[*i].content.clone()).collect();
        let made = embed::embed(&st.youzi.runtime, &model, &texts, Input::Document).await.map_err(String::from)?;
        if made.len() != missing.len() {
            return Err("向量服务返回的数量不对。".into());
        }
        st.search.with_db(|c| missing.iter().zip(&made).try_for_each(|(i, v)| save_vector(c, memos[*i].id, &space, &hash(&memos[*i].content), v)))?;
        for (i, v) in missing.into_iter().zip(made) {
            out[i] = Some(v);
        }
    }
    let q = embed::embed(&st.youzi.runtime, &model, &[query.to_string()], input).await.map_err(String::from)?.pop().ok_or("向量服务没有返回向量。")?;
    Ok((out.into_iter().map(Option::unwrap_or_default).collect(), q))
}

fn used(m: &Memo) -> UsedMemory {
    UsedMemory { memory_id: Some(m.id), content: m.content.clone(), noted_on: m.updated_at.get(..10).unwrap_or("").to_string() }
}

/// Best first among `scored` at `min` or more (ties keep their order), at most `keep`.
fn best(scored: Vec<(f32, &Memo)>, keep: usize, min: f32) -> Vec<Memo> {
    let mut s: Vec<(f32, usize, &Memo)> = scored.into_iter().enumerate().map(|(i, (x, m))| (x, i, m)).filter(|x| x.0 >= min).collect();
    s.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal).then(a.1.cmp(&b.1)));
    s.into_iter().take(keep).map(|x| x.2.clone()).collect()
}

/// The archive memos for a sentence: vectors pick POOL, the rerank model keeps LIMIT (without it, similarity alone).
/// Err: the vector service couldn't be used.
pub async fn find_archive(app: &AppHandle, query: &str, keep: usize) -> Result<Vec<UsedMemory>, String> {
    let archive: Vec<Memo> = app.state::<AppState>().youzi.with_db(|c| list(c))?.into_iter().filter(|m| !m.pinned()).collect();
    if archive.is_empty() || query.trim().is_empty() {
        return Ok(vec![]);
    }
    let (vs, q) = vectors(app, &archive, query, Input::MemoryQuery).await?;
    let scored = || archive.iter().zip(&vs).map(|(m, v)| (embed::cosine(&q, v), m)).collect::<Vec<_>>();
    let pool = best(scored(), POOL, POOL_MIN);
    let picked = match super::rerank::pick(app, query, &pool, |m| m.content.clone(), keep).await {
        Some(p) => p,
        None => best(scored(), keep, MIN_SCORE),
    };
    Ok(picked.iter().map(used).collect())
}

/// A new memo's text against the others: the one it is too like (the vector service off: none).
async fn too_like(app: &AppHandle, text: &str) -> Option<Memo> {
    let all = app.state::<AppState>().youzi.with_db(|c| list(c)).ok()?;
    if all.is_empty() {
        return None;
    }
    let (vs, q) = vectors(app, &all, text, Input::Document).await.ok()?;
    all.iter().zip(&vs).map(|(m, v)| (embed::cosine(&q, v), m)).filter(|x| x.0 >= SAME).max_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal)).map(|x| x.1.clone())
}

/// 用到: the pinned memos this sentence matches (the rerank model's score) get today.
pub async fn track_uses(app: AppHandle, sentence: String) {
    let st = app.state::<AppState>();
    let Ok(all) = st.youzi.with_db(|c| pinned(c)) else { return };
    if all.is_empty() || sentence.trim().is_empty() {
        return;
    }
    let Ok(model) = super::rerank::prepare(&app).await else { return };
    let texts: Vec<String> = all.iter().map(|m| m.content.clone()).collect();
    let Ok(scores) = super::rerank::scores(&st.youzi.runtime, &model, &sentence, &texts).await else { return };
    let hit: Vec<i64> = all.iter().zip(&scores).filter(|(_, s)| **s >= USE_MIN).map(|(m, _)| m.id).collect();
    let _ = st.youzi.with_db(|c| record_uses(c, &hit));
}

pub fn record_uses(conn: &Connection, ids: &[i64]) -> Result<(), String> {
    let day = today(conn)?;
    for id in ids {
        conn.execute("INSERT INTO memo_uses (memo_id, last_used, uses) VALUES (?1, ?2, 1) ON CONFLICT(memo_id) DO UPDATE SET last_used = excluded.last_used, uses = uses + 1", params![id, day])
            .map_err(err)?;
    }
    Ok(())
}

// ---------- runs ----------

pub fn record_used(conn: &Connection, run_id: i64, used: &[UsedMemory]) -> Result<(), String> {
    for (i, m) in used.iter().enumerate() {
        conn.execute("INSERT INTO run_memories (run_id, position, memory_id, content, noted_on) VALUES (?1, ?2, ?3, ?4, ?5)", params![run_id, i as i64, m.memory_id, m.content, m.noted_on])
            .map_err(err)?;
    }
    Ok(())
}

pub fn used_of(conn: &Connection, run_id: i64) -> Result<Vec<UsedMemory>, String> {
    let mut st = conn.prepare("SELECT memory_id, content, noted_on FROM run_memories WHERE run_id = ?1 ORDER BY position").map_err(err)?;
    let rows = st.query_map([run_id], |r| Ok(UsedMemory { memory_id: r.get(0)?, content: r.get(1)?, noted_on: r.get(2)? })).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

// ---------- 柚子's tools (自己做) ----------

/// How 柚子 writes memories (the main conversation's system message, after the persona).
pub const RULES: &str = "【记忆本】常驻的记忆见「记忆本 · 常驻」；档案里和这句话有关的会附在这句话后面（也能用 memory_find 找）。用记忆工具自己记、自己改，不用先问我；做了回复下面会冒一行，我能改、能撤。
- 记：以后还用得上的关于我的事：身体和健康、感情和家人、朋友同事是谁、工作上具体的公司和项目、偏好和口味、我们怎么相处、定下的事。
- 不记：收入、存款这类具体的数；一时的情绪和牢骚；柚儿园里查得到的（待办、账目、日子、书影……去查）；聊完就没用的小事。永远不记密码、证件号、卡号、验证码。
- 写法：一条只说一件事，80 字以内，不写主语（不写「用户」「我」「他」）；写具体的数和日期（今天是哪天见「今天是」），不写「最近」「下周」「今年」这类会过时的说法。
- 记过的有了变化（改口、有进展）：改写原来那条（memory_edit），写成现在的样子，不写「由 X 改成 Y」（旧说法自动留在这条的历史里），不另记一条；几条说的是同一件事就合并（memory_merge）；事情结束了、以后用不上了，挪到档案（memory_move）。
- 我说「记住…」或「/记住 …」：照这个写法记；我说「忘掉…」：删掉那条；我说「整理一下记忆」：用 memory_tidy。
- 组只能用已有的。";

/// While we're just getting to know each other (the book has nothing in it yet).
pub const FIRST_MEETING: &str = "【第一次见面】我们刚认识，记忆本还是空的。我说了怎么称呼、在忙什么、希望你怎么说话，就记下来；我不想答、说起别的，就顺着聊，别追问。";

/// The greeting's request (not saved as a question): 柚子 speaks first.
pub const GREETING: &str = "（这是我们第一次见面：主对话还是空的。你先开口，照你的人格打个招呼，自然地问我两三件事：怎么称呼我、最近在忙什么、希望你怎么跟我说话。简短，别写成问卷，也别调用工具。）";

pub fn definition(tool: &str, groups: &[String]) -> Option<Value> {
    let group = json!({ "type": "string", "enum": groups, "description": "放进哪个组（只能用已有的）" });
    let (description, props, required): (&str, Value, Vec<&str>) = match tool {
        ADD => ("记一条新的记忆（常驻）。一条一件事，80 字以内，不写主语，写具体的数和日期。和已有的某条说的是同一件事时别新记，改写那条。", json!({ "group": group, "content": { "type": "string", "description": "这一条，如「叫我小柚」「对芒果过敏」「2026-11-07 下午三点飞成都」" } }), vec!["group", "content"]),
        EDIT => ("改写一条记忆（改口、有进展），或换个组。写成现在的样子，不写原来是什么（旧说法会自动留在它的历史里）。", json!({ "id": { "type": "integer", "description": "记忆的编号" }, "content": { "type": "string", "description": "改成什么" }, "group": group }), vec!["id"]),
        MERGE => ("把说的是同一件事的几条合并成一条（留第一个编号）。", json!({ "ids": { "type": "array", "items": { "type": "integer" }, "description": "要合并的编号，两个以上" }, "content": { "type": "string", "description": "合并后的这一条" }, "group": group }), vec!["ids", "content"]),
        MOVE => ("把一条挪到档案（事情结束了、以后用不上了；说到相关的事时还能找回来），或从档案挪回常驻。", json!({ "id": { "type": "integer", "description": "记忆的编号" }, "layer": { "type": "string", "enum": ["archive", "pinned"], "description": "archive 档案，pinned 常驻" } }), vec!["id", "layer"]),
        DELETE => ("删掉一条记忆。只在我说忘掉、或它是记错了的时候用；过时的挪到档案。", json!({ "id": { "type": "integer", "description": "记忆的编号" } }), vec!["id"]),
        FIND => ("在档案里按意思找记忆（常驻的都在上面，不用找）。", json!({ "query": { "type": "string", "description": "找什么" } }), vec!["query"]),
        TIDY => ("现在整理记忆本：合并重复的、改写啰嗦的、把过时的挪到档案。在后台做，做完主对话里冒一行。我说「整理一下记忆」时用。", json!({}), vec![]),
        _ => return None,
    };
    Some(json!({ "type": "function", "function": { "name": tool, "description": description, "parameters": { "type": "object", "properties": props, "required": required } } }))
}

fn failed(label: &str, text: String) -> Answer {
    Answer { module: None, label: label.into(), state: "failed", text, records: vec![] }
}

fn done(label: String, text: String, m: &Memo) -> Answer {
    let rec = Rec { module: "youzi".into(), kind: "memo".into(), id: m.id, title: m.content.clone(), parent: None, day: None };
    Answer { module: Some("youzi".into()), label, state: super::own::DONE, text, records: vec![rec] }
}

fn ids_of(a: &Value) -> Vec<i64> {
    a["ids"].as_array().map(|v| v.iter().filter_map(|x| x.as_i64().or_else(|| x.as_str().and_then(|s| s.trim().parse().ok()))).collect()).unwrap_or_default()
}

fn int(a: &Value, k: &str) -> Option<i64> {
    a[k].as_i64().or_else(|| a[k].as_str().and_then(|s| s.trim().trim_matches(['[', ']']).parse().ok()))
}

fn text(a: &Value, k: &str) -> Option<String> {
    a[k].as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

/// Runs a memory tool for the reply `message` (each change one undoable step).
pub async fn run_tool(app: &AppHandle, tool: &str, arguments: &str, message: i64) -> Answer {
    let a: Value = serde_json::from_str(arguments).unwrap_or_default();
    let st = app.state::<AppState>();
    let by = By::youzi(Some(message));
    let group = |c: &Connection| text(&a, "group").map(|g| group_named(c, &g)).transpose();
    match tool {
        ADD => {
            let content = text(&a, "content").unwrap_or_default();
            if let Err(e) = check(&content, true) {
                return failed("记忆 · 没记", format!("没记：{e}"));
            }
            if let Some(m) = too_like(app, &content).await {
                return failed("记忆 · 没记", format!("没记：和编号 {} 那条很像：「{}」。是同一件事就用 {EDIT} 改写那条（或 {MERGE}）。", m.id, m.content));
            }
            let made = st.with_youzi_undo("柚子：记下一条记忆", |c| {
                let g = group(c)?.ok_or("要写 group（放进哪个组）")?;
                let id = add(c, g, &content, "pinned", by)?;
                get(c, id)
            });
            match made {
                Ok(m) => {
                    tidy_if_full(app);
                    done(format!("记下了：{}", m.content), format!("已记下（编号 {}，{}）。回复下面有一行，我能改、能撤。", m.id, m.group), &m)
                }
                Err(e) => failed("记忆 · 没记", format!("没记：{e}")),
            }
        }
        EDIT => {
            let Some(id) = int(&a, "id") else { return failed("记忆 · 没改", "要写 id（记忆的编号）".into()) };
            match st.with_youzi_undo("柚子：改写记忆", |c| {
                let g = group(c)?;
                let before = get(c, id)?;
                let after = edit(c, id, text(&a, "content").as_deref(), g, by)?;
                Ok((before, after))
            }) {
                Ok((b, m)) if b.content == m.content && b.group_id == m.group_id => Answer { module: None, label: "记忆 · 没变".into(), state: "ok", text: "和原来一样，没改。".into(), records: vec![] },
                Ok((_, m)) => done(format!("改了：{}", m.content), format!("已改（编号 {}）：{}。旧说法留在它的历史里。", m.id, m.content), &m),
                Err(e) => failed("记忆 · 没改", format!("没改：{e}")),
            }
        }
        MERGE => match st.with_youzi_undo("柚子：合并记忆", |c| {
            let g = group(c)?;
            merge(c, &ids_of(&a), &text(&a, "content").unwrap_or_default(), g, by)
        }) {
            Ok(m) => done(format!("合并成：{}", m.content), format!("已合并成编号 {}：{}。", m.id, m.content), &m),
            Err(e) => failed("记忆 · 没合并", format!("没合并：{e}")),
        },
        MOVE => {
            let Some(id) = int(&a, "id") else { return failed("记忆 · 没挪", "要写 id（记忆的编号）".into()) };
            let layer = text(&a, "layer").unwrap_or_default();
            match st.with_youzi_undo(if layer == "pinned" { "柚子：记忆挪回常驻" } else { "柚子：记忆挪到档案" }, |c| set_layer(c, id, &layer, by)) {
                Ok(m) => done(format!("{}：{}", if m.pinned() { "挪回常驻" } else { "挪到档案" }, m.content), format!("编号 {} 已在{}。", m.id, if m.pinned() { "常驻" } else { "档案" }), &m),
                Err(e) => failed("记忆 · 没挪", format!("没挪：{e}")),
            }
        }
        DELETE => {
            let Some(id) = int(&a, "id") else { return failed("记忆 · 没删", "要写 id（记忆的编号）".into()) };
            match st.with_youzi_undo("柚子：删掉记忆", |c| delete(c, id, by)) {
                Ok(m) => done(format!("忘掉了：{}", m.content), format!("已删掉编号 {}。⌘Z 能撤销。", m.id), &m),
                Err(e) => failed("记忆 · 没删", format!("没删：{e}")),
            }
        }
        FIND => {
            let q = text(&a, "query").unwrap_or_default();
            let found = match find_archive(app, &q, LIMIT).await {
                Ok(f) => f,
                Err(_) => {
                    // the vector service is off: by words
                    let n = norm(&q);
                    let grams: Vec<String> = n.chars().collect::<Vec<_>>().windows(2).map(|w| w.iter().collect()).collect();
                    st.youzi.with_db(|c| list(c)).unwrap_or_default().iter().filter(|m| !m.pinned() && grams.iter().any(|g| norm(&m.content).contains(g.as_str()))).take(LIMIT).map(used).collect()
                }
            };
            let body = if found.is_empty() { "档案里没找到。".to_string() } else { archive_block(&found) };
            Answer { module: None, label: format!("找档案（{} 条）", found.len()), state: "ok", text: body, records: vec![] }
        }
        TIDY => {
            let _ = st.youzi.with_db(|c| store::pref_set(c, TIDY_PREF, &true));
            let app = app.clone();
            tauri::async_runtime::spawn(async move { super::tidy::run(app).await });
            Answer { module: None, label: "开始整理记忆本".into(), state: "ok", text: "已经开始在后台整理，做完主对话里会冒一行。".into(), records: vec![] }
        }
        _ => failed("记忆", format!("不认识的工具：{tool}")),
    }
}

/// Over PINNED_MAX: a 整理 in the background.
fn tidy_if_full(app: &AppHandle) {
    let full = app.state::<AppState>().youzi.with_db(|c| Ok(pinned(c)?.len() > PINNED_MAX)).unwrap_or(false);
    if full {
        let app = app.clone();
        tauri::async_runtime::spawn(async move { super::tidy::run(app).await });
    }
}

/// The mock model's memory calls (only among `offered`): 「记住…」 / 「/记住 …」, 「忘掉…」, 「整理一下记忆」.
pub fn mock_calls(q: &str, system: &str, offered: &[&str]) -> Vec<(&'static str, Value)> {
    let q = q.trim();
    if offered.contains(&TIDY) && q.contains("整理一下记忆") {
        return vec![(TIDY, json!({}))];
    }
    if offered.contains(&DELETE) {
        if let Some(what) = q.strip_prefix("忘掉") {
            let what = what.trim().trim_end_matches(['。', '！', '!']);
            let id = system.lines().filter_map(|l| l.strip_prefix("- [")).find(|l| !what.is_empty() && l.contains(what)).and_then(|l| l.split(']').next()).and_then(|n| n.parse::<i64>().ok());
            if let Some(id) = id {
                return vec![(DELETE, json!({ "id": id }))];
            }
        }
    }
    if offered.contains(&ADD) {
        let rest = q.strip_prefix("/记住").or_else(|| q.strip_prefix("记住")).or_else(|| q.strip_prefix("叫我").map(|_| q));
        if let Some(r) = rest {
            let r = r.trim().trim_start_matches(['：', ':']).trim().trim_end_matches(['。', '！', '!']);
            if !r.is_empty() {
                let group = if r.starts_with("叫我") { "关于我" } else if r.contains("喜欢") || r.contains("不吃") { "偏好和口味" } else { "关于我" };
                return vec![(ADD, json!({ "group": group, "content": r }))];
            }
        }
    }
    vec![]
}

// ---------- 整理 ----------

pub const TIDY_MARK: &str = "【整理记忆本】";

/// Its key in the prompts' list (prompts.rs) and the part I may change; the program adds `TIDY_MARK` and the JSON it reads.
pub const TIDY_KEY: &str = "tidy.memo";
pub const TIDY_PART: &str = "你在整理柚子的记忆本：关于用户的、一条一件事的笔记，分常驻（每次都带上）和档案（说到相关的事才找回来）。常驻太多会挤，过时的会误导。
要做的：
- 说的是同一件事、或能并成一件事的几条：合并成一条（merge）。
- 啰嗦、写了主语、写了「最近」「下周」这类会过时的说法的：改写（edit）。
- 事情已经结束（日期已过的安排、做完的事、换掉的说法）、或标了「60 天没用到」的常驻：挪到档案（archive）。
- 档案里又变得常用的：挪回常驻（pin），一般不用。
- 不删任何一条；拿不准的别动。
规矩：一条一件事，80 字以内，不写主语，写具体的数和日期；组只能用列出来的。";
const TIDY_FORMAT: &str = "只输出一个 JSON，不要别的字：{\"ops\": [{\"op\": \"merge\", \"ids\": [3, 8], \"content\": \"合并后的一条\"}, {\"op\": \"edit\", \"id\": 5, \"content\": \"改写后\"}, {\"op\": \"archive\", \"id\": 9}, {\"op\": \"pin\", \"id\": 12}]}。没什么要整理的就输出 {\"ops\": []}。";

/// The 整理's instructions: `part` (mine or `TIDY_PART`) and the JSON it answers in.
pub fn tidy_prompt(part: &str) -> String {
    format!("{TIDY_MARK}{part}\n{TIDY_FORMAT}")
}

/// What needs a 整理 now: asked | full | None.
pub fn tidy_needed(conn: &Connection) -> Result<Option<&'static str>, String> {
    if store::pref_get::<bool>(conn, TIDY_PREF)?.unwrap_or(false) {
        return Ok(Some("asked"));
    }
    // full: once a day at most (a 整理 that kept them all waits)
    let last: Option<String> = conn.query_row("SELECT date(max(created_at), 'localtime') FROM memo_tidies", [], |r| r.get(0)).map_err(err)?;
    let today = today(conn)?;
    if last.is_some_and(|l| days_between(&l, &today) < 1) {
        return Ok(None);
    }
    Ok((pinned(conn)?.len() > PINNED_MAX).then_some("full"))
}

fn days_between(from: &str, to: &str) -> i64 {
    match (from.get(..10), to.get(..10)) {
        (Some(a), Some(b)) => crate::modules::common::day_number(b) - crate::modules::common::day_number(a),
        _ => 0,
    }
}

/// Pinned memos 60 days old and unused for 60 days (only while 用到 is being recorded: something was used in that time).
pub fn stale(conn: &Connection, day: &str) -> Result<Vec<i64>, String> {
    let alive: Option<String> = conn.query_row("SELECT max(last_used) FROM memo_uses", [], |r| r.get(0)).map_err(err)?;
    if alive.is_none_or(|l| days_between(&l, day) >= STALE_DAYS) {
        return Ok(vec![]);
    }
    Ok(pinned(conn)?.into_iter().filter(|m| days_between(&m.created_at, day) >= STALE_DAYS && m.last_used.as_deref().is_none_or(|l| days_between(l, day) >= STALE_DAYS)).map(|m| m.id).collect())
}

/// The book as the 整理 model reads it.
pub fn tidy_material(conn: &Connection, day: &str) -> Result<String, String> {
    let old = stale(conn, day)?;
    let mut out = format!("今天是 {day}。组：{}\n", groups(conn)?.iter().map(|g| g.name.as_str()).collect::<Vec<_>>().join("、"));
    for (layer, title) in [("pinned", "常驻"), ("archive", "档案")] {
        out.push_str(&format!("\n## {title}\n"));
        for m in list(conn)?.into_iter().filter(|m| m.layer == layer) {
            let note = if old.contains(&m.id) { " · 60 天没用到" } else { "" };
            out.push_str(&format!("- [{}] {}｜{}｜记于 {}{note}\n", m.id, m.group, m.content, m.updated_at.get(..10).unwrap_or("")));
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Tidied {
    pub changes: Vec<String>,
    pub skipped: Vec<String>,
}

/// The model's ops applied one by one (a bad one is skipped), then the stale ones archived: one undoable step by the caller.
pub fn apply_tidy(conn: &Connection, reason: &str, reply: &str, day: &str) -> Result<Tidied, String> {
    let json = reply.find('{').and_then(|a| reply.rfind('}').map(|b| &reply[a..=b])).unwrap_or("{}");
    let v: Value = serde_json::from_str(json).map_err(|e| format!("整理的结果读不懂：{e}"))?;
    let stale_now = stale(conn, day)?;
    let tx = Tx::begin(conn)?;
    tx.execute("INSERT INTO memo_tidies (reason) VALUES (?1)", [reason]).map_err(err)?;
    let by = By { who: "tidy", message: None, tidy: Some(tx.last_insert_rowid()) };
    let mut out = Tidied::default();
    for op in v["ops"].as_array().cloned().unwrap_or_default() {
        let kind = op["op"].as_str().unwrap_or("");
        let r = match kind {
            "merge" => merge(&tx, &ids_of(&op), op["content"].as_str().unwrap_or(""), op["group"].as_str().and_then(|g| group_named(&tx, g).ok()), by).map(|m| format!("合并成：{}", m.content)),
            "edit" => match int(&op, "id") {
                Some(id) => get(&tx, id).and_then(|b| edit(&tx, id, op["content"].as_str(), None, by).map(|m| format!("改写：{} → {}", b.content, m.content))),
                None => Err("没有编号".into()),
            },
            "archive" | "pin" => match int(&op, "id") {
                Some(id) => set_layer(&tx, id, if kind == "pin" { "pinned" } else { "archive" }, by).map(|m| format!("{}：{}", if m.pinned() { "挪回常驻" } else { "挪到档案" }, m.content)),
                None => Err("没有编号".into()),
            },
            _ => Err(format!("不认识的操作「{kind}」")),
        };
        match r {
            Ok(c) => out.changes.push(c),
            Err(e) => out.skipped.push(format!("{op}：{e}")),
        }
    }
    for id in stale_now {
        match get(&tx, id) {
            Ok(m) if m.pinned() => {
                set_layer(&tx, id, "archive", by)?;
                out.changes.push(format!("挪到档案（60 天没用到）：{}", m.content));
            }
            _ => {}
        }
    }
    // still over PINNED_MAX (the model moved too little): the longest unused (用到, else last changed) go to the archive
    let mut left = pinned(&tx)?;
    if left.len() > PINNED_MAX {
        let when = |m: &Memo| m.last_used.clone().unwrap_or_else(|| m.updated_at.clone()).chars().take(10).collect::<String>();
        left.sort_by(|a, b| when(a).cmp(&when(b)).then(a.id.cmp(&b.id)));
        let over = left.len() - PINNED_MAX;
        for m in left.into_iter().take(over) {
            set_layer(&tx, m.id, "archive", by)?;
            out.changes.push(format!("挪到档案（常驻满了，最久没用到）：{}", m.content));
        }
    }
    tx.commit()?;
    Ok(out)
}

/// A 整理 gets its line in the main conversation: always when I asked; when the book was full only if something changed
/// (else it said 「没有要改的」 every day).
pub fn says(reason: &str, t: &Tidied) -> bool {
    reason == "asked" || !t.changes.is_empty()
}

/// The main conversation's line about a 整理.
pub fn tidy_line(t: &Tidied) -> String {
    if t.changes.is_empty() {
        return "整理了一遍记忆本，没有要改的。".into();
    }
    format!("整理了一遍记忆本，改了 {} 处：\n\n{}", t.changes.len(), t.changes.iter().map(|c| format!("- {c}")).collect::<Vec<_>>().join("\n"))
}

/// The mock model's 整理: the first two pinned memos of a group merged.
pub fn mock_tidy(material: &str) -> String {
    let mut by_group: Vec<(String, Vec<(i64, String)>)> = vec![];
    for l in material.split("## 档案").next().unwrap_or("").lines().filter_map(|l| l.strip_prefix("- [")) {
        let (id, rest) = l.split_once("] ").unwrap_or(("", ""));
        let parts: Vec<&str> = rest.split('｜').collect();
        if let (Ok(id), [g, c, ..]) = (id.parse::<i64>(), parts.as_slice()) {
            match by_group.iter_mut().find(|x| x.0 == *g) {
                Some(x) => x.1.push((id, c.to_string())),
                None => by_group.push((g.to_string(), vec![(id, c.to_string())])),
            }
        }
    }
    let ops: Vec<Value> = by_group
        .iter()
        .find(|x| x.1.len() >= 2)
        .map(|x| vec![json!({ "op": "merge", "ids": [x.1[0].0, x.1[1].0], "content": format!("{}；{}", x.1[0].1, x.1[1].1).chars().take(MAX_CHARS).collect::<String>() })])
        .unwrap_or_default();
    json!({ "ops": ops }).to_string()
}

/// 整理 when needed (tidy.rs's pass): the 整理 preset reads the book, Rust applies what it may, a line in the main conversation.
pub async fn tidy_pass(app: &AppHandle, target: &super::provider::Target, opts: super::provider::Options) -> Result<(), String> {
    let st = app.state::<AppState>();
    let Some(reason) = st.youzi.with_db(|c| tidy_needed(c))? else { return Ok(()) };
    let day = st.youzi.with_db(|c| today(c))?;
    let (material, part) = st.youzi.with_db(|c| Ok((tidy_material(c, &day)?, super::prompts::part(c, TIDY_KEY))))?;
    let mut reply = String::new();
    super::provider::stream(target.clone(), vec![super::provider::Msg::new("system", &tidy_prompt(&part)), super::provider::Msg::new("user", &material)], opts, |e| {
        if let super::provider::Event::Content(t) = e {
            reply.push_str(&t);
        }
    })
    .await?;
    let t = st.with_youzi_undo("柚子：整理记忆本", |c| apply_tidy(c, reason, &reply, &day))?;
    st.youzi.with_db(|c| {
        store::pref_set(c, TIDY_PREF, &false)?;
        // after the reply being written, if one is (talk.rs `post`); a 整理 nobody asked for that changed nothing says nothing
        if !says(reason, &t) {
            return Ok(());
        }
        super::talk::post(c, None, "记忆本 · 整理", &tidy_line(&t), None, &|s| st.youzi.runs.busy_in(s))
    })?;
    if !t.skipped.is_empty() {
        eprintln!("[memo] 整理时跳过：{}", t.skipped.join("；"));
    }
    st.youzi.changed();
    Ok(())
}

// ---------- commands (the 手册's 记忆本) ----------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Book {
    pub groups: Vec<Group>,
    pub memos: Vec<Memo>,
    pub pinned_max: usize,
    pub tidy_asked: bool,
}

#[tauri::command]
pub fn youzi_memo_book(state: State<AppState>) -> Result<Book, String> {
    state.youzi.with_db(|c| Ok(Book { groups: groups(c)?, memos: list(c)?, pinned_max: PINNED_MAX, tidy_asked: store::pref_get::<bool>(c, TIDY_PREF)?.unwrap_or(false) }))
}

/// `id` None: a new pinned memo in `group_id`.
#[tauri::command]
pub fn youzi_memo_save(state: State<AppState>, id: Option<i64>, group_id: i64, content: String) -> Result<i64, String> {
    match id {
        Some(id) => state.with_youzi_undo("修改记忆", |c| edit(c, id, Some(&content), Some(group_id), By::me()).map(|m| m.id)),
        None => state.with_youzi_undo("新建记忆", |c| add(c, group_id, &content, "pinned", By::me())),
    }
}

#[tauri::command]
pub fn youzi_memo_layer(state: State<AppState>, id: i64, layer: String) -> Result<(), String> {
    state.with_youzi_undo(if layer == "pinned" { "记忆挪回常驻" } else { "记忆挪到档案" }, |c| set_layer(c, id, &layer, By::me()).map(|_| ()))
}

#[tauri::command]
pub fn youzi_memo_delete(state: State<AppState>, id: i64) -> Result<(), String> {
    state.with_youzi_undo("删除记忆", |c| delete(c, id, By::me()).map(|_| ()))
}

#[tauri::command]
pub fn youzi_memo_history(state: State<AppState>, id: i64) -> Result<Vec<History>, String> {
    state.youzi.with_db(|c| history(c, id))
}

#[tauri::command]
pub fn youzi_memo_group_add(state: State<AppState>, name: String) -> Result<i64, String> {
    state.with_youzi_undo("新建记忆的组", |c| group_add(c, &name))
}

#[tauri::command]
pub fn youzi_memo_group_rename(state: State<AppState>, id: i64, name: String) -> Result<(), String> {
    state.with_youzi_undo("改记忆的组名", |c| group_rename(c, id, &name))
}

#[tauri::command]
pub fn youzi_memo_group_delete(state: State<AppState>, id: i64) -> Result<(), String> {
    state.with_youzi_undo("删除记忆的组", |c| group_delete(c, id))
}

#[tauri::command]
pub fn youzi_memo_group_order(state: State<AppState>, ids: Vec<i64>) -> Result<(), String> {
    state.with_youzi_undo("记忆的组排序", |c| group_order(c, &ids))
}

/// 整理 now (a preference, then the background pass).
#[tauri::command]
pub fn youzi_memo_tidy(app: AppHandle) -> Result<(), String> {
    app.state::<AppState>().youzi.with_db(|c| store::pref_set(c, TIDY_PREF, &true))?;
    tauri::async_runtime::spawn(async move { super::tidy::run(app).await });
    Ok(())
}

#[tauri::command]
pub fn youzi_memo_export(state: State<AppState>, path: String) -> Result<(), String> {
    let text = state.youzi.with_db(|c| markdown(c))?;
    std::fs::write(&path, text).map_err(|e| format!("没存成：{e}"))
}

#[cfg(test)]
mod tests;
