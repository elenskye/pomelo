//! 往知识库加 (2.0 P2): a folder or a web page proposed into a library, as an item of the reply's card (card.rs). The
//! item says which library. Proposing checks it the way the 知识库 page does (knowledge::add_folder / add_web: not
//! Pomelo's own data folder, folders of a library don't overlap, a page not twice) in a transaction rolled back; a web
//! page is fetched then and kept in the item (its copy is saved only when confirmed). Confirming adds them in one
//! `with_youzi_undo` step (Pomelo's items first, then Rater's, then these), then scans and builds them as adding on
//! the page does. 已撤销 = the source is not in the library any more.

use super::Field;
use crate::modules::common::{err, norm, Tx};
use crate::youzi::data::Answer;
use crate::youzi::files;
use crate::youzi::knowledge;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub const TOOL: &str = "pomelo_kb_add";
/// The item's module and written kind.
pub const MODULE: &str = "kb";
pub const KIND: &str = "kb";
pub const LABEL: &str = "加进知识库";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub url: String,
    pub title: String,
    pub text: String,
}

/// What confirming adds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub library: i64,
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub page: Option<Page>,
}

pub fn definition() -> Value {
    json!({ "type": "function", "function": {
        "name": TOOL,
        "description": "提议把一个文件夹或一个网页加进知识库（放进确认卡片，我点了才加）。写明加到哪个库；我没说加到哪个库、库又不止一个时，先问我。",
        "parameters": { "type": "object", "properties": {
            "library": { "type": "string", "description": "加到哪个库：库的名字" },
            "folder": { "type": "string", "description": "文件夹的完整路径（可以 ~/ 开头）" },
            "url": { "type": "string", "description": "网页的地址" },
        } },
    } })
}

fn home_expanded(p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => Path::new(&std::env::var("HOME").unwrap_or_default()).join(rest),
        None => PathBuf::from(p),
    }
}

/// The library the call names (one there and none named: that one).
fn library(conn: &Connection, named: Option<&str>) -> Result<(i64, String), String> {
    // the Inbox takes what is attached (and what I add on its page)
    let all: Vec<_> = knowledge::libraries(conn)?.into_iter().filter(|l| !l.inbox).collect();
    let names = || all.iter().map(|l| l.name.as_str()).collect::<Vec<_>>().join("、");
    match (named.map(str::trim).filter(|n| !n.is_empty()), all.as_slice()) {
        (_, []) => Err("还没有知识库：请用户先在「柚子 → 知识库」建一个库".into()),
        (None, [one]) => Ok((one.id, one.name.clone())),
        (None, _) => Err(format!("缺：加到哪个库（现有：{}）。先问我，不要自己挑", names())),
        (Some(n), _) => all.iter().find(|l| l.name == n).or_else(|| all.iter().find(|l| norm(&l.name) == norm(n))).map(|l| (l.id, l.name.clone())).ok_or_else(|| format!("没有叫「{n}」的库，现有：{}", names())),
    }
}

/// Checks a call (`page`: the web page, fetched) and makes its item: the item, its title, the card's lines.
pub fn prepare(conn: &Connection, args: &Value, data_root: &Path, page: Option<Page>) -> Result<(Item, String, Vec<Field>), String> {
    let (id, name) = library(conn, args["library"].as_str())?;
    let line = |label: &str, after: String| Field { label: label.into(), before: None, after, long: false };
    let tx = Tx::begin(conn)?; // rolled back: only checks
    let (item, title, what) = match (args["folder"].as_str().map(str::trim).filter(|s| !s.is_empty()), page) {
        (Some(f), _) => {
            let path = home_expanded(f);
            knowledge::add_folder(&tx, id, &path, data_root)?;
            let real = std::fs::canonicalize(&path).map_err(err)?.to_string_lossy().to_string();
            let title = Path::new(&real).file_name().map_or(real.clone(), |n| n.to_string_lossy().to_string());
            (Item { library: id, folder: Some(real.clone()), page: None }, title, vec![line("文件夹", real)])
        }
        (None, Some(p)) => {
            let dup: Option<i64> = tx
                .query_row("SELECT s.id FROM kb_sources s JOIN artifacts a ON a.id = s.artifact_id WHERE s.library_id = ?1 AND a.source_url = ?2", params![id, p.url], |r| r.get(0))
                .optional()
                .map_err(err)?;
            if dup.is_some() {
                return Err("这个库里已经有这个网页了".into());
            }
            let title = if p.title.trim().is_empty() { p.url.clone() } else { p.title.clone() };
            let lines = vec![line("网页", title.clone()), line("网址", p.url.clone())];
            (Item { library: id, folder: None, page: Some(p) }, title, lines)
        }
        (None, None) => return Err("缺：文件夹或网页。先问我要加哪个，不要编".into()),
    };
    drop(tx);
    Ok((item, title, [vec![line("库", name)], what].concat()))
}

/// Adds the item to the reply's card; its 1-based number.
pub fn add(conn: &Connection, run_id: i64, item: &Item, title: &str, fields: &[Field]) -> Result<usize, String> {
    let tx = Tx::begin(conn)?;
    tx.execute("INSERT OR IGNORE INTO cards (run_id) VALUES (?1)", [run_id]).map_err(err)?;
    let n: i64 = tx.query_row("SELECT count(*) FROM card_items WHERE run_id = ?1", [run_id], |r| r.get(0)).map_err(err)?;
    tx.execute(
        "INSERT INTO card_items (run_id, position, tool, module, title, fields, input) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![run_id, n, TOOL, MODULE, title, serde_json::to_string(fields).map_err(err)?, serde_json::to_string(item).map_err(err)?],
    )
    .map_err(err)?;
    tx.commit()?;
    Ok(n as usize + 1)
}

/// What the model is told.
pub fn answer(result: Result<(usize, String, Vec<Field>), String>, run_id: i64) -> Answer {
    match result {
        Ok((n, title, fields)) => Answer {
            module: None,
            label: format!("{LABEL} · {title}"),
            state: "ok",
            text: format!(
                "已放进确认卡片（第 {n} 条，编号 {}），等用户确认：{LABEL} · {title}（{}）。告诉用户已经放进卡片、请确认，不要说已经加好。",
                super::card::reference(run_id, n as i64 - 1),
                fields.iter().map(super::card::field_text).collect::<Vec<_>>().join("；")
            ),
            records: vec![],
        },
        Err(e) if e.starts_with("缺：") => Answer { module: None, label: format!("{LABEL} · 缺信息"), state: "missing", text: e, records: vec![] },
        Err(e) => Answer { module: None, label: format!("{LABEL} · 没提议"), state: "failed", text: format!("没有提议：{e}"), records: vec![] },
    }
}

/// Confirming one item (inside the card's undoable step): the source's id.
pub fn apply(conn: &Connection, files_dir: &Path, data_root: &Path, item: &Item) -> Result<i64, String> {
    match (&item.folder, &item.page) {
        (Some(f), _) => knowledge::add_folder(conn, item.library, Path::new(f), data_root),
        (None, Some(p)) => {
            let artifact = files::store(conn, files_dir, &files::prepare_web(&p.url, &p.title, &p.text))?;
            knowledge::add_web(conn, item.library, artifact)
        }
        (None, None) => Err("这一条没有文件夹也没有网页".into()),
    }
}

/// The source is not in the library any more (⌘Z, removed).
pub fn gone(conn: &Connection, source: i64) -> bool {
    conn.query_row("SELECT 1 FROM kb_sources WHERE id = ?1", [source], |_| Ok(())).optional().ok().flatten().is_none()
}

/// The mock model: 「把 ~/Documents/资料 加进知识库」「把 https://… 加进知识库」.
pub fn mock_call(q: &str) -> Option<Value> {
    let rest = q.trim().strip_prefix('把')?;
    let (what, tail) = rest.split_once("加进")?;
    if !tail.contains("知识库") {
        return None;
    }
    let what = what.trim().trim_matches(['「', '」']);
    let library = tail.split_once("知识库").and_then(|(_, r)| r.trim().trim_start_matches(['「', '的']).split(['」', '库']).next()).map(str::trim).filter(|s| !s.is_empty());
    let mut v = if what.starts_with("http") { json!({ "url": what }) } else { json!({ "folder": what }) };
    if let Some(l) = library {
        v["library"] = json!(l);
    }
    Some(v)
}
