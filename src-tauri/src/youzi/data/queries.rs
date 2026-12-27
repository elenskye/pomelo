//! youzi.db: what a reply looked up (run_queries).

use super::*;
use crate::youzi::act::card::{fates, Fate};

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

/// A stored lookup with the call that made it: what later questions get again (context.rs `with_lookups`).
#[derive(Debug, Clone, PartialEq)]
pub struct Past {
    pub round: i64,
    pub call: ToolCall,
    pub q: Query,
    /// What became of the card's items it put in (act/card.rs `fates`): (编号, it).
    pub later: Vec<(String, Fate)>,
}

impl Past {
    /// The page the question was asked on, not a call.
    pub fn is_page(&self) -> bool {
        self.call.id == PAGE_CALL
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

/// A run's rows in order: (round, the call, what it came to).
fn select_queries(conn: &Connection, run_id: i64) -> Result<Vec<(i64, ToolCall, Query)>, String> {
    let mut st = conn.prepare_cached("SELECT round, call_id, tool, arguments, module, label, state, result, records FROM run_queries WHERE run_id = ?1 ORDER BY position").map_err(common::err)?;
    let rows = st
        .query_map([run_id], |r| {
            let records: String = r.get(8)?;
            Ok((
                r.get(0)?,
                ToolCall { id: r.get(1)?, name: r.get(2)?, arguments: r.get(3)? },
                Query { module: r.get(4)?, label: r.get(5)?, state: r.get(6)?, result: r.get(7)?, records: serde_json::from_str(&records).unwrap_or_default() },
            ))
        })
        .map_err(common::err)?;
    rows.collect::<Result<_, _>>().map_err(common::err)
}

/// An engine call's `module`: the files it was given (`kb`: the 知识库's, by the name the model writes) — "files", or
/// `kb:3,8` with the sources they are of, so it goes again only while each is still there and open (`kb_sources`).
pub fn from_files<'a>(arguments: &str, kb: impl Iterator<Item = (&'a str, i64)>) -> String {
    let args: Value = serde_json::from_str(arguments).unwrap_or_default();
    let mut said = vec![];
    fn texts<'v>(v: &'v Value, out: &mut Vec<&'v str>) {
        match v {
            Value::String(s) => out.push(s),
            Value::Array(a) => a.iter().for_each(|x| texts(x, out)),
            Value::Object(o) => o.values().for_each(|x| texts(x, out)),
            _ => {}
        }
    }
    texts(&args, &mut said);
    // a file goes by its listed path, its name or a part of either (enginekit.rs `resolve`)
    let named = |id: &str| said.iter().any(|t| !t.trim().is_empty() && (id.contains(t.trim()) || t.contains(id.rsplit('/').next().unwrap_or(id))));
    let ids: std::collections::BTreeSet<i64> = kb.filter(|(id, _)| named(id)).map(|(_, source)| source).collect();
    if ids.is_empty() { FILES.into() } else { format!("{KB_FILES}{}", ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")) }
}
pub const FILES: &str = "files";
const KB_FILES: &str = "kb:";

/// The 知识库 sources an engine call's files were of (None: not such a call).
pub fn kb_sources(q: &Query) -> Option<Vec<i64>> {
    q.module.as_deref()?.strip_prefix(KB_FILES).map(|ids| ids.split(',').map(|i| i.parse().unwrap_or(-1)).collect())
}

/// What a run looked up (shown above the reply), without the page, silent preloads and what shows as a card.
pub fn lookups_of(conn: &Connection, run_id: i64) -> Result<Vec<Query>, String> {
    let shown = |(_, c, _): &(i64, ToolCall, Query)| c.id != PAGE_CALL && c.id != crate::youzi::tools::load::PRELOAD_CALL;
    Ok(select_queries(conn, run_id)?.into_iter().filter(|r| shown(r) && !crate::youzi::tools::silent(&r.1.name, &r.2.state)).map(|r| r.2).collect())
}

pub fn page_of(conn: &Connection, run_id: i64) -> Result<Option<Query>, String> {
    Ok(select_queries(conn, run_id)?.into_iter().find(|r| r.1.id == PAGE_CALL).map(|r| r.2))
}

pub fn queries_of_message(conn: &Connection, message_id: i64) -> Result<Vec<Past>, String> {
    let run: Option<i64> = conn.query_row("SELECT run_id FROM messages WHERE id = ?1", [message_id], |r| r.get(0)).map_err(common::err)?;
    run.map_or(Ok(vec![]), |r| queries_of(conn, r))
}

/// Everything a run looked at and did (its page first), with the calls: what follow-ups get.
pub fn queries_of(conn: &Connection, run_id: i64) -> Result<Vec<Past>, String> {
    select_queries(conn, run_id)?.into_iter().map(|(round, call, q)| Ok(Past { later: if q.state == "ok" { fates(conn, &q.result)? } else { vec![] }, round, call, q })).collect()
}
