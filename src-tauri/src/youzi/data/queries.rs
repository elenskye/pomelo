//! youzi.db: what a reply looked up (run_queries).

use super::*;

/// One lookup as stored and shown (「查了：…」, expanded: the result).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Query {
    pub module: Option<String>,
    pub label: String,
    /// ok | blocked | failed | unsupported
    pub state: String,
    pub result: String,
    pub records: Vec<Rec>,
}

impl Query {
    pub fn of(a: &Answer) -> Query {
        Query { module: a.module.clone(), label: a.label.clone(), state: a.state.into(), result: a.text.clone(), records: a.records.clone() }
    }
    /// The service refused tools: the reply went on without looking anything up.
    pub fn unsupported() -> Query {
        Query { module: None, label: "这个模型不支持查数据，这次没看柚儿园的数据".into(), state: "unsupported".into(), result: String::new(), records: vec![] }
    }
}

pub fn save_query(conn: &Connection, run_id: i64, position: usize, round: usize, call: &ToolCall, q: &Query) -> Result<(), String> {
    conn.execute(
        "INSERT INTO run_queries (run_id, position, round, call_id, tool, arguments, module, label, state, result, records) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        rusqlite::params![run_id, position as i64, round as i64, call.id, call.name, call.arguments, q.module, q.label, q.state, q.result, serde_json::to_string(&q.records).unwrap_or_else(|_| "[]".into())],
    )
    .map(|_| ())
    .map_err(common::err)
}

/// The page a question was asked on, kept with its run (`arguments` = the page's own report).
pub fn save_page(conn: &Connection, run_id: i64, arguments: &str, q: &Query) -> Result<(), String> {
    conn.execute(
        "INSERT INTO run_queries (run_id, position, round, call_id, tool, arguments, module, label, state, result, records) VALUES (?1, -1, 0, ?2, '', ?3, ?4, ?5, ?6, ?7, ?8)",
        rusqlite::params![run_id, PAGE_CALL, arguments, q.module, q.label, q.state, q.result, serde_json::to_string(&q.records).unwrap_or_else(|_| "[]".into())],
    )
    .map(|_| ())
    .map_err(common::err)
}

/// Copies a run's page to another run (a new version of the same question).
pub fn copy_page(conn: &Connection, from_run: i64, to_run: i64) -> Result<Option<Query>, String> {
    conn.execute(
        "INSERT INTO run_queries (run_id, position, round, call_id, tool, arguments, module, label, state, result, records)
         SELECT ?2, position, round, call_id, tool, arguments, module, label, state, result, records FROM run_queries WHERE run_id = ?1 AND call_id = ?3",
        rusqlite::params![from_run, to_run, PAGE_CALL],
    )
    .map_err(common::err)?;
    page_of(conn, to_run)
}

pub(super) fn select_queries(conn: &Connection, run_id: i64, which: &str) -> Result<Vec<Query>, String> {
    let mut st = conn.prepare(&format!("SELECT module, label, state, result, records FROM run_queries WHERE run_id = ?1 AND {which} ORDER BY position")).map_err(common::err)?;
    let rows = st
        .query_map(rusqlite::params![run_id, PAGE_CALL], |r| {
            let records: String = r.get(4)?;
            Ok(Query { module: r.get(0)?, label: r.get(1)?, state: r.get(2)?, result: r.get(3)?, records: serde_json::from_str(&records).unwrap_or_default() })
        })
        .map_err(common::err)?;
    rows.collect::<Result<_, _>>().map_err(common::err)
}

/// What a run looked up (shown above the reply), without the page or silent preloads.
pub fn lookups_of(conn: &Connection, run_id: i64) -> Result<Vec<Query>, String> {
    let mut st = conn.prepare("SELECT module, label, state, result, records FROM run_queries WHERE run_id = ?1 AND call_id NOT IN (?2, ?3) ORDER BY position").map_err(common::err)?;
    let rows = st
        .query_map(rusqlite::params![run_id, PAGE_CALL, crate::youzi::tools::load::PRELOAD_CALL], |r| {
            let records: String = r.get(4)?;
            Ok(Query { module: r.get(0)?, label: r.get(1)?, state: r.get(2)?, result: r.get(3)?, records: serde_json::from_str(&records).unwrap_or_default() })
        })
        .map_err(common::err)?;
    rows.collect::<Result<_, _>>().map_err(common::err)
}

pub fn page_of(conn: &Connection, run_id: i64) -> Result<Option<Query>, String> {
    Ok(select_queries(conn, run_id, "call_id = ?2")?.pop())
}

pub fn queries_of_message(conn: &Connection, message_id: i64) -> Result<Vec<Query>, String> {
    let run: Option<i64> = conn.query_row("SELECT run_id FROM messages WHERE id = ?1", [message_id], |r| r.get(0)).map_err(common::err)?;
    run.map_or(Ok(vec![]), |r| queries_of(conn, r))
}

/// Everything a run looked at (its page first): what follow-ups get.
pub fn queries_of(conn: &Connection, run_id: i64) -> Result<Vec<Query>, String> {
    select_queries(conn, run_id, "?2 = ?2")
}
