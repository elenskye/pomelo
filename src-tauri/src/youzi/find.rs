//! Finding things in conversations (plain substring matching like Pomelo's 全局搜索: every word must appear,
//! case-insensitive; the data is small):
//! - ⌘K (`global`, search/mod.rs): the main conversation and 子对话 — their titles and every finished message (all
//!   versions); one hit per 子对话 (a title match first, else its newest matching message), one per matching message in
//!   the main conversation (its snippet as the title); at most PER_SOURCE.
//! - ⌘F in the main conversation (`main_matches`): the ids of its messages with every word, for the page to step to.

use crate::modules::common::err;
use crate::search::{Hit, PER_SOURCE};
use crate::AppState;
use rusqlite::{params_from_iter, types::Value, Connection};
use tauri::Manager;

const MAX_WORDS: usize = 8;

#[derive(Debug, Clone, PartialEq)]
pub struct ChatHit {
    pub session_id: i64,
    pub title: String,
    /// The matching message (None: only the title matched).
    pub message_id: Option<i64>,
    pub snippet: Option<String>,
    /// When the message was written (or the session's last activity).
    pub at: String,
}

fn words(q: &str) -> Vec<String> {
    q.split_whitespace().take(MAX_WORDS).map(str::to_lowercase).collect()
}

/// About `radius` characters either side of the first word, whitespace flattened.
pub fn snippet(content: &str, needle: &str, radius: usize) -> String {
    // Markdown emphasis / code marks read as noise in a one-line snippet
    let plain = content.replace("**", "").replace("__", "").replace('`', "");
    let flat: String = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = flat.chars().collect();
    let lower: Vec<char> = flat.to_lowercase().chars().collect();
    let n: Vec<char> = needle.chars().collect();
    let at = if lower.len() == chars.len() { (0..lower.len()).find(|i| lower[*i..].starts_with(&n)).unwrap_or(0) } else { 0 };
    let start = at.saturating_sub(radius);
    let end = (at + n.len() + radius).min(chars.len());
    let mut s: String = chars[start..end].iter().collect();
    if start > 0 {
        s.insert(0, '…');
    }
    if end < chars.len() {
        s.push('…');
    }
    s
}

pub fn search(conn: &Connection, q: &str, limit: usize) -> Result<Vec<ChatHit>, String> {
    let ws = words(q);
    if ws.is_empty() {
        return Ok(vec![]);
    }
    let args: Vec<Value> = ws.iter().map(|w| Value::Text(w.clone())).collect();
    let cond = |col: &str| (1..=ws.len()).map(|i| format!("instr(lower({col}), ?{i}) > 0")).collect::<Vec<_>>().join(" AND ");

    // newest matching message per session
    let msg_sql = format!(
        concat!(
            "SELECT m.session_id, s.title, m.id, m.content, m.created_at, s.kind = 'main'
         FROM messages m JOIN sessions s ON s.id = m.session_id
         WHERE m.state <> 'streaming' AND s.id NOT IN ",
            super::library::unlisted!(),
            " AND {}
         ORDER BY m.created_at DESC, m.id DESC"
        ),
        cond("m.content")
    );
    let mut st = conn.prepare(&msg_sql).map_err(err)?;
    let rows = st
        .query_map(params_from_iter(args.iter()), |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, bool>(5)?)))
        .map_err(err)?;
    let mut by_message: Vec<ChatHit> = vec![];
    for row in rows {
        let (sid, title, mid, content, at, main) = row.map_err(err)?;
        if !main && by_message.iter().any(|h| h.session_id == sid) {
            continue;
        }
        let snip = snippet(&content, &ws[0], 28);
        by_message.push(ChatHit { session_id: sid, title: if main { snip.clone() } else { title }, message_id: Some(mid), snippet: (!main).then_some(snip), at });
    }

    let title_sql = format!(
        concat!(
            "SELECT s.id, s.title, s.updated_at FROM sessions s
         WHERE s.id NOT IN ",
            super::library::unlisted!(),
            " AND {}
         ORDER BY s.updated_at DESC, s.id DESC"
        ),
        cond("s.title")
    );
    let mut st = conn.prepare(&title_sql).map_err(err)?;
    let titles = st.query_map(params_from_iter(args.iter()), |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))).map_err(err)?;
    let mut out: Vec<ChatHit> = vec![];
    for t in titles {
        let (sid, title, at) = t.map_err(err)?;
        // a title match also shows its best message, when there is one
        match by_message.iter().position(|h| h.session_id == sid) {
            Some(i) => out.push(by_message.remove(i)),
            None => out.push(ChatHit { session_id: sid, title, message_id: None, snippet: None, at }),
        }
    }
    out.extend(by_message);
    out.truncate(limit);
    Ok(out)
}

/// For ⌘K: id = session, parent = the matching message, detail = snippet, day = its date.
pub fn global(conn: &Connection, q: &str) -> Result<Vec<Hit>, String> {
    Ok(search(conn, q, PER_SOURCE)?
        .into_iter()
        .map(|h| Hit {
            module: "youzi".into(),
            kind: "chat",
            id: h.session_id,
            title: h.title,
            detail: h.snippet,
            parent: h.message_id,
            day: Some(h.at.chars().take(10).collect()),
            amount: None,
            currency: None,
            flow: None,
        })
        .collect())
}

/// Page find in the main conversation: its finished messages with every word, oldest first (the page loads back to
/// the one it steps to).
pub fn main_matches(conn: &Connection, q: &str) -> Result<Vec<i64>, String> {
    let ws = words(q);
    if ws.is_empty() {
        return Ok(vec![]);
    }
    let main = super::talk::main_id(conn)?;
    let cond = (1..=ws.len()).map(|i| format!("instr(lower(content), ?{i}) > 0")).collect::<Vec<_>>().join(" AND ");
    let mut args: Vec<Value> = ws.iter().map(|w| Value::Text(w.clone())).collect();
    args.push(Value::Integer(main));
    let sql = format!("SELECT id FROM messages WHERE session_id = ?{} AND state <> 'streaming' AND role IN ('user', 'assistant') AND {cond} ORDER BY id", ws.len() + 1);
    let mut st = conn.prepare(&sql).map_err(err)?;
    let rows = st.query_map(params_from_iter(args.iter()), |r| r.get(0)).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

// ---------- commands ----------

/// Async: it reads the whole main conversation (off the main thread, which would hold the keyboard and trackpad meanwhile).
#[tauri::command]
pub async fn youzi_main_find(app: tauri::AppHandle, q: String) -> Result<Vec<i64>, String> {
    app.state::<AppState>().youzi.with_db(|c| main_matches(c, &q))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youzi::chat::{self, begin_run, begin_version, finish, Outcome};
    use crate::youzi::store::tests::memory_db;

    fn done(c: &Connection, b: &chat::Begun, text: &str) {
        finish(c, b.run_id, b.reply_id, &Outcome { content: text.into(), state: "completed", ..Default::default() }).unwrap();
    }

    #[test]
    fn finds_titles_and_messages_of_every_version() {
        let c = memory_db();
        let a = begin_run(&c, None, "向量数据库怎么选", "local:q", "Qwen3 14B").unwrap();
        c.execute("UPDATE sessions SET title = '向量数据库怎么选' WHERE id = ?1", [a.session_id]).unwrap();
        done(&c, &a, "可以看看 SQLite 的向量扩展。");
        let b = begin_run(&c, None, "周末去哪", "local:q", "Qwen3 14B").unwrap();
        done(&c, &b, "去公园，顺便想想向量");
        let v = begin_version(&c, b.reply_id, None, "cloud:d", "DeepSeek Flash", &[]).unwrap();
        done(&c, &v, "去博物馆");

        let hits = search(&c, "向量", 40).unwrap();
        assert_eq!(hits.iter().map(|h| h.session_id).collect::<Vec<_>>(), [a.session_id, b.session_id]); // title match first
        assert_eq!(hits[0].message_id, Some(a.reply_id)); // its best message comes along
        // the hit in session b is on the older version
        assert_eq!(hits[1].message_id, Some(b.reply_id));
        assert!(hits[1].snippet.as_deref().unwrap().contains("向量"));
        // every word must match
        assert_eq!(search(&c, "向量 SQLITE", 40).unwrap().len(), 1);
        let g = global(&c, "博物馆").unwrap();
        assert_eq!((g[0].module.as_str(), g[0].kind, g[0].id, g[0].parent), ("youzi", "chat", b.session_id, Some(v.reply_id)));
        // a temp session (the 小窗) stays out
        c.execute("UPDATE sessions SET kind = 'temp' WHERE id = ?1", [b.session_id]).unwrap();
        assert!(global(&c, "博物馆").unwrap().is_empty());
    }

    #[test]
    fn the_main_conversation_gives_a_hit_per_message() {
        let c = memory_db();
        let main = crate::youzi::talk::main_id(&c).unwrap();
        for t in ["雅思口语练了半小时", "今天没练", "雅思写作也要练"] {
            c.execute("INSERT INTO messages (session_id, role, content, state) VALUES (?1, 'user', ?2, 'complete')", rusqlite::params![main, t]).unwrap();
        }
        let hits = search(&c, "雅思 练", 10).unwrap();
        assert_eq!(hits.iter().map(|h| (h.session_id, h.message_id)).collect::<Vec<_>>(), [(main, Some(3)), (main, Some(1))]);
        assert_eq!((hits[0].title.as_str(), hits[0].snippet.as_deref()), ("雅思写作也要练", None));
        assert_eq!(main_matches(&c, "雅思 练").unwrap(), [1, 3]);
        assert_eq!(global(&c, "练").unwrap().len(), 3);
    }

    #[test]
    fn snippets() {
        assert_eq!(snippet("abc", "b", 28), "abc");
        let long = format!("{}关键{}", "前".repeat(40), "后".repeat(40));
        let s = snippet(&long, "关键", 5);
        assert_eq!(s, format!("…{}关键{}…", "前".repeat(5), "后".repeat(5)));
        assert_eq!(snippet("Hello  \n World", "world", 28), "Hello World");
        assert_eq!(snippet("看看 **SQLite** 的 `向量` 扩展", "sqlite", 28), "看看 SQLite 的 向量 扩展");
    }
}
