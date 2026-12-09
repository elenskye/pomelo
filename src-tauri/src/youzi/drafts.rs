//! Excel 工具箱's and Word 工具箱's changes (v2.1.0): the installed engine's write tools (excel_edit, excel_create,
//! excel_format, excel_sheet, excel_chart, excel_image, excel_table; word_edit, word_create, word_table, word_comment,
//! word_revise, word_fill, word_image, word_update: enginekit.rs `WORD_WRITES`; agent-engine 1.2.0, each result's
//! `items` is what the card shows) only propose. A reply changes one file (work.rs `file_edits`, one per reply):
//! - The file: one the question may change (skills/toolbox.rs `editable_excel`: .xlsx/.xlsm/.csv/.tsv; `editable_word`:
//!   .docx/.docm; an attachment's original, a 知识库 file), named as there; or the workbook / document this reply's
//!   excel_create / word_create made (its `<name>.xlsx` / `<name>.docx`). A Word tool never takes a workbook, nor the
//!   other way round.
//! - Word: word_edit's and word_comment's `author` is always 「柚子」; word_create's items (one per paragraph) go into the
//!   card as one row showing the request's Markdown (`preview`). word_fill changes the template it fills, like any
//!   other file.
//! - Each call really runs, on the reply's latest version of it (`Draft`: the original first, then each step's output
//!   in a temporary folder that goes when the reply ends). A batch with something rejected, or no file, makes no card:
//!   the model gets the engine's words as they are; so does `check_only` (a preview). Otherwise the step goes into
//!   the card (`file_edit_steps`: the tool and its arguments without `file`; `file_edit_items`: the engine's items, one
//!   row each, `step` set, the item as `payload`), and later calls in the reply (reading too) see the file as the card
//!   leaves it. `delete_rows` / `delete_cols` listing several are split first (one item, one tick, each).
//! - Writing (`job`, `replay`, `finish`): refused when the original changed since step 1. Only the last step's items
//!   can be unticked (a unit: `op` + `index`, its `follow` items go with it; entries Word says share an item, `shared`,
//!   are one unit: `link_units`. Excel's `op` names the request's list, Word's
//!   is the entry's own and `index` its place in `edits` / `ops` / `accept` / `reject`: `drop_entry`); the earlier ones
//!   and a new file's create are locked, here too. Replayed from the original: each step without its unticked items (a step left
//!   with none is skipped), `check_only` and `recalc` taken out; any step failing writes nothing and the card says
//!   why. Written as work.rs writes (a temporary file in the same folder, renamed over it, its permissions kept); a
//!   new workbook is saved where the user picks, never over a file. Not undoable (outside Pomelo's data).
//! - Once at a time (`Writing`): a second 写入 / 保存 of a card being written is refused; 取消 during the replay wins
//!   (`commit` finds it no longer pending and writes nothing); from `commit` until written, 取消 is refused. The file is
//!   read and written off the youzi.db lock (`put`), only the card's state in it (`commit`, `done`).
//! - An Excel or Word card from before (items without `step`) still shows; writing it is refused (work.rs).

use super::skills::enginekit::{self, Allowed, Catalog, Keys, Who};
use super::skills::toolbox::{self, Editable};
use super::work::{self, FileEdit};
use crate::modules::common::{err, Tx};
use engine_core::runtime::{Called, Done};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashMap;
use std::sync::Mutex;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub const CREATE: &str = "excel_create";
pub const WORD_CREATE: &str = "word_create";
const EXCEL_KINDS: [&str; 4] = ["xlsx", "xlsm", "csv", "tsv"];
const WORD_KINDS: [&str; 2] = ["docx", "docm"];

/// What the model is told after a step went into the card (〔名字〕 the file's).
pub const CARDED: &str = "已放进确认卡片，还没写进文件：用户勾选、点「写入文件」才写，回答里不要说已经改好了。这条回答之后读、改「〔名字〕」都照卡片改完的样子（行号、段落编号、图表编号这些都照改完的算）。";
/// After excel_create / word_create.
pub const CARDED_NEW: &str = "已放进确认卡片：新建「〔名字〕」，还没存：用户点「保存」才存（可以换文件夹），回答里不要说已经存好了。这条回答之后接着改它，file 写「〔名字〕」。";
/// A batch with something not done (Word's tools do the rest and say what wasn't): nothing into the card.
pub const NOT_CARDED: &str = "有没做成的，这一批整批没放进确认卡片（文件没动）：照上面的原因改好或去掉那几处，再整批交一次。";

fn ext(p: &str) -> String {
    Path::new(p).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// A file Excel 工具箱 may change.
pub fn fits_excel(p: &str) -> bool {
    EXCEL_KINDS.contains(&ext(p).as_str())
}

/// A file Word 工具箱 may change.
pub fn fits_word(p: &str) -> bool {
    WORD_KINDS.contains(&ext(p).as_str())
}

/// A file either may change (what a write tool hands back).
fn fits(p: &str) -> bool {
    fits_excel(p) || fits_word(p)
}

fn is_word(tool: &str) -> bool {
    tool.starts_with("word_")
}

/// A file this tool may change.
fn fits_tool(tool: &str, p: &str) -> bool {
    if is_word(tool) { fits_word(p) } else { fits_excel(p) }
}

// ---------- the reply's latest version ----------

/// The file this reply proposes changes to, as the card leaves it.
#[derive(Debug, Clone)]
pub struct Staged {
    /// The name the model writes as `file`.
    pub id: String,
    pub path: PathBuf,
    /// A workbook excel_create / a document word_create made.
    pub new: bool,
}

/// A reply's drafts: a temporary folder (gone with the reply) and its latest version of the file.
pub struct Draft {
    run_id: i64,
    dir: PathBuf,
    steps: usize,
    pub staged: Option<Staged>,
}

impl Draft {
    pub fn new(run_id: i64) -> Draft {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Draft { run_id, dir: std::env::temp_dir().join(format!("pomelo-draft-{}-{run_id}-{n}", std::process::id())), steps: 0, staged: None }
    }

    /// The files a call may read, this reply's draft in its original's place (a new workbook: added).
    pub fn over(&self, allowed: &mut Vec<Allowed>) {
        let Some(s) = &self.staged else { return };
        match allowed.iter_mut().find(|a| a.id == s.id) {
            Some(a) => a.path = s.path.clone(),
            None => allowed.push(Allowed { id: s.id.clone(), path: s.path.clone(), artifact: None, kb: None }),
        }
    }

    fn stage(&mut self, file: &str, bytes: &[u8]) -> Result<PathBuf, String> {
        self.steps += 1;
        let dir = self.dir.join(self.steps.to_string());
        std::fs::create_dir_all(&dir).map_err(|e| format!("没能放草稿：{e}"))?;
        let path = dir.join(file);
        std::fs::write(&path, bytes).map_err(|e| format!("没能放草稿：{e}"))?;
        Ok(path)
    }
}

impl Drop for Draft {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

// ---------- proposing ----------

/// The card a first step opens.
#[derive(Debug, Clone)]
struct Open {
    path: String,
    name: String,
    kind: &'static str,
    sha256: String,
}

/// One write call, ready to run.
#[derive(Debug, Clone)]
pub struct Plan {
    pub tool: String,
    /// For the engine (`file` the target's id).
    pub args: Value,
    /// The file it runs on (None: excel_create, word_create).
    pub target: Option<Allowed>,
    check_only: bool,
    open: Option<Open>,
}

/// `delete_rows` / `delete_cols` listing several: one entry each (one item, one tick).
fn split_deletes(args: &mut Value) {
    for key in ["delete_rows", "delete_cols"] {
        let Some(list) = args.get_mut(key).and_then(Value::as_array_mut) else { continue };
        let mut out = vec![];
        for entry in list.drain(..) {
            let many = ["rows", "cols", "columns"].into_iter().find(|k| entry[*k].as_array().is_some_and(|a| a.len() > 1));
            match many {
                Some(k) => {
                    for one in entry[k].as_array().cloned().unwrap_or_default() {
                        let mut e = entry.clone();
                        e[k] = json!([one]);
                        out.push(e);
                    }
                }
                None => out.push(entry),
            }
        }
        *list = out;
    }
}

/// Which file a write call changes, checked against the reply's card (one file per reply). `files`: what this tool's
/// toolbox may change (Excel's or Word's).
pub fn plan(conn: &Connection, draft: &Draft, files: &[Editable], tool: &str, args: &Value) -> Result<Plan, String> {
    let mut args = if args.is_object() { args.clone() } else { json!({}) };
    if !is_word(tool) {
        split_deletes(&mut args);
    }
    if enginekit::AUTHORED.contains(&tool) {
        args["author"] = json!(enginekit::AUTHOR);
    }
    let check_only = args["check_only"].as_bool().unwrap_or(false);
    let card = work::edit_of(conn, draft.run_id)?;
    let busy = |e: &FileEdit| if work::is_new(&e.kind) { format!("这条回答已经在新建《{}》了：一条回答只做一件", e.name) } else { format!("这条回答已经在改《{}》了：一条回答只做一件", e.name) };
    if tool == CREATE || tool == WORD_CREATE {
        if let Some(e) = &card {
            return Err(busy(e));
        }
        let (ext, kind) = if is_word(tool) { ("docx", work::NEW_WORD) } else { ("xlsx", work::NEW_EXCEL) };
        // a document without a name: its title's
        let given = [&args["name"], &args["title"]].into_iter().filter_map(Value::as_str).map(str::trim).find(|n| !n.is_empty()).unwrap_or("");
        let name = work::clean_name(given.trim_end_matches(&format!(".{ext}")));
        args["name"] = json!(name);
        let open = Open { path: work::default_folder(conn), name: format!("{name}.{ext}"), kind, sha256: String::new() };
        return Ok(Plan { tool: tool.into(), args, target: None, check_only, open: Some(open) });
    }
    let want = args["file"].as_str().unwrap_or("").trim().to_string();
    let new_ext = |s: &Staged| format!("{want}.{}", ext(&s.id));
    let staged = draft.staged.as_ref().filter(|s| fits_tool(tool, &s.id)).filter(|s| (s.new && (want == s.id || new_ext(s) == s.id || want.is_empty())) || (!s.new && toolbox::pick(files, &want).is_ok_and(|f| f.name == s.id)));
    let (target, open) = match staged {
        Some(s) => (Allowed { id: s.id.clone(), path: s.path.clone(), artifact: None, kb: None }, None),
        None => {
            let f = toolbox::pick(files, &want)?;
            match &card {
                Some(e) if work::is_new(&e.kind) || e.path != f.path => return Err(if work::is_new(&e.kind) { busy(e) } else { format!("一条回答只改一个文件（已经在改《{}》）", e.name) }),
                _ => {}
            }
            let open = if card.is_none() && !check_only {
                let bytes = std::fs::read(&f.path).map_err(|_| "读不了这个文件，可能已经移走或删除了".to_string())?;
                Some(Open { path: f.path.clone(), name: f.name.clone(), kind: if is_word(tool) { work::WORD } else { work::EXCEL }, sha256: super::pdf::sha256_hex(&bytes) })
            } else {
                None
            };
            (Allowed { id: f.name.clone(), path: PathBuf::from(&f.path), artifact: None, kb: None }, open)
        }
    };
    args["file"] = json!(target.id);
    Ok(Plan { tool: tool.into(), args, target: Some(target), check_only, open })
}

/// A preview (`check_only`): never into the card.
pub fn previewed(plan: &Plan) -> bool {
    plan.check_only
}

/// The files the call may read: the target first, then the question's (excel_image's and word_image's pictures,
/// word_create's template).
fn reads(plan: &Plan, allowed: &[Allowed]) -> Vec<Allowed> {
    plan.target.iter().cloned().chain(allowed.iter().filter(|a| plan.target.as_ref().is_none_or(|t| t.id != a.id)).cloned()).collect()
}

/// Runs the call (slow: off youzi.db's lock and the main thread).
pub fn call(cat: &Catalog, plan: &Plan, allowed: &[Allowed], who: Who, stopped: &(dyn Fn() -> bool + Sync)) -> Result<Called, String> {
    enginekit::call_with(cat, &plan.tool, &plan.args, &reads(plan, allowed), &Keys::default(), who, false, stopped)
}

/// The new file a call handed back: its name and bytes.
fn output(out: &Done) -> Option<(String, Vec<u8>)> {
    let a = out.attachments.iter().find(|a| fits(a.filename()))?;
    Some((a.filename().to_string(), std::fs::read(&a.path).ok()?))
}

fn rejected(out: &Done) -> bool {
    out.data["rejected"].as_array().is_some_and(|r| !r.is_empty()) || out.data["items"].as_array().is_some_and(|i| i.iter().any(|x| x["status"] == "rejected"))
}

/// Why the first thing wasn't done (a replay's step that failed).
fn first_rejected(out: &Done) -> Option<String> {
    let r = out.data["rejected"].as_array()?.first()?;
    r.as_str().or_else(|| r["why"].as_str()).map(String::from)
}

/// word_create's card row: the request's Markdown (else the new paragraphs as the engine read them back).
fn doc_preview(args: &Value, items: &[Value]) -> String {
    let md = args["markdown"].as_str().map(str::trim).filter(|m| !m.is_empty()).map(String::from);
    let md = md.unwrap_or_else(|| items.iter().filter_map(|i| i["after"].as_str()).collect::<Vec<_>>().join("\n\n"));
    clip(&md, PREVIEW_CHARS)
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() > n { format!("{}…", s.chars().take(n).collect::<String>()) } else { s.to_string() }
}

/// What came back: into the card (a step) or only told to the model. The text for the model; true when the card
/// changed.
pub fn settle(conn: &Connection, draft: &mut Draft, plan: &Plan, allowed: &[Allowed], out: &Done) -> Result<(String, bool), String> {
    let list = reads(plan, allowed);
    let text = enginekit::back_to_names(out.text.trim_end(), &list);
    let file = output(out);
    if !plan.check_only && rejected(out) {
        return Ok((format!("{text}\n\n{NOT_CARDED}"), false));
    }
    if plan.check_only || file.is_none() {
        return Ok((text, false));
    }
    let (file, bytes) = file.unwrap_or_default();
    let new = plan.target.is_none();
    let id = match (&plan.target, &plan.open) {
        (Some(t), _) => t.id.clone(),
        (None, Some(o)) => o.name.clone(),
        (None, None) => file.clone(),
    };
    // kept: the arguments without the file; pictures and templates as their real paths
    let mut stored = plan.args.clone();
    if let Some(o) = stored.as_object_mut() {
        o.remove("file");
        o.remove("check_only");
    }
    for at in enginekit::paths_mut(&plan.tool, &mut stored) {
        if let Some(a) = at.as_str().and_then(|w| enginekit::resolve(&list, w).ok()) {
            *at = json!(a.path.to_string_lossy());
        }
    }
    let path = draft.stage(&file, &bytes)?;
    let tx = Tx::begin(conn)?;
    if let Some(o) = &plan.open {
        tx.execute("INSERT INTO file_edits (run_id, path, name, kind, sha256, total) VALUES (?1, ?2, ?3, ?4, ?5, 0)", params![draft.run_id, o.path, o.name, o.kind, o.sha256]).map_err(err)?;
    }
    let step: i64 = tx.query_row("SELECT coalesce(max(step), 0) + 1 FROM file_edit_steps WHERE run_id = ?1", [draft.run_id], |r| r.get(0)).map_err(err)?;
    tx.execute("INSERT INTO file_edit_steps (run_id, step, tool, args) VALUES (?1, ?2, ?3, ?4)", params![draft.run_id, step, plan.tool, stored.to_string()]).map_err(err)?;
    let s = |v: &Value| match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let items = out.data["items"].as_array().cloned().unwrap_or_default();
    // a new document: one row, its Markdown
    let items = if plan.tool == WORD_CREATE {
        let n = out.data["paragraphs"].as_u64().unwrap_or(items.len() as u64);
        vec![json!({ "op": "create", "index": 0, "kind": "added", "label": format!("{n} 段"), "preview": doc_preview(&plan.args, &items) })]
    } else {
        items
    };
    for item in &items {
        // a new workbook's sheet: its first rows too, for the card
        let mut item = item.clone();
        if plan.tool == CREATE && item["op"] == "sheets" {
            let rows = &plan.args["sheets"][item["index"].as_u64().unwrap_or(0) as usize]["rows"];
            if let Some(md) = sheet_preview(rows) {
                item["preview"] = json!(md);
            }
        }
        let item = &item;
        tx.execute(
            "INSERT INTO file_edit_items (run_id, position, paragraph, label, before, after, payload, step) VALUES (?1, (SELECT coalesce(max(position) + 1, 0) FROM file_edit_items WHERE run_id = ?1), ?2, ?3, ?4, ?5, ?6, ?2)",
            params![draft.run_id, step, if item["text"].is_null() { s(&item["label"]) } else { s(&item["text"]) }, s(&item["before"]), s(&item["after"]), item.to_string()],
        )
        .map_err(err)?;
    }
    tx.execute("UPDATE file_edits SET total = ?2 WHERE run_id = ?1", params![draft.run_id, step]).map_err(err)?;
    tx.commit()?;
    draft.staged = Some(Staged { id: id.clone(), path, new });
    let note = if new && step == 1 { CARDED_NEW } else { CARDED };
    Ok((format!("{text}\n\n{}", note.replace("〔名字〕", &id)), true))
}

const PREVIEW_ROWS: usize = 20;
const PREVIEW_COLS: usize = 12;
/// A new document's Markdown on its card, at most.
const PREVIEW_CHARS: usize = 20_000;

/// A new sheet's first rows (excel_create's `rows`) as a Markdown table, the first row its header; None when empty.
fn sheet_preview(rows: &Value) -> Option<String> {
    let rows = rows.as_array().filter(|r| !r.is_empty())?;
    let cell = |v: &Value| match v {
        Value::String(s) => s.replace('|', "\\|").replace(['\n', '\r'], " "),
        Value::Null => String::new(),
        other => other.to_string(),
    };
    let wide = rows.iter().take(PREVIEW_ROWS).map(|r| r.as_array().map_or(0, Vec::len)).max().unwrap_or(0);
    let cols = wide.clamp(1, PREVIEW_COLS);
    let line = |r: &Value| {
        let cells: Vec<String> = (0..cols).map(|i| r.get(i).map(cell).unwrap_or_default()).collect();
        format!("| {} |{}", cells.join(" | "), if wide > cols { " … |" } else { "" })
    };
    let mut out = vec![line(&rows[0]), format!("|{}{}", " --- |".repeat(cols), if wide > cols { " --- |" } else { "" })];
    out.extend(rows.iter().skip(1).take(PREVIEW_ROWS - 1).map(line));
    let mut md = out.join("\n");
    if rows.len() > PREVIEW_ROWS {
        md.push_str(&format!("\n\n共 {} 行", rows.len()));
    }
    Some(md)
}

// ---------- writing ----------

/// A card to write: its steps without what was unticked, from the original (None: a new workbook / document).
#[derive(Debug, Clone)]
pub struct Job {
    pub run_id: i64,
    pub name: String,
    /// A new file's extension (xlsx, docx).
    pub ext: String,
    pub original: Option<PathBuf>,
    pub sha256: String,
    pub steps: Vec<(i64, String, Value)>,
    /// The positions written (the ticked units, with their follow items).
    pub kept: Vec<i64>,
}

fn changed(name: &str) -> String {
    format!("「{name}」在这之间被改过了，没写进去：让柚子重新改一次")
}

/// What writing a card means; None: not an engine card (work.rs writes it). `positions`: the ticked items.
pub fn job(conn: &Connection, run_id: i64, positions: &[i64]) -> Result<Option<Job>, String> {
    let Some(e) = work::edit_of(conn, run_id)? else { return Err("找不到这些改动".into()) };
    let mut st = conn.prepare("SELECT step, tool, args FROM file_edit_steps WHERE run_id = ?1 ORDER BY step").map_err(err)?;
    let steps: Vec<(i64, String, String)> = st.query_map([run_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
    if steps.is_empty() {
        return Ok(None);
    }
    if e.state != "pending" {
        return Err("这些改动已经处理过了".into());
    }
    let new = work::is_new(&e.kind);
    let last = steps.last().map_or(0, |s| s.0);
    // the units: (step, unit) → (its own positions, its follow items' positions, the request's entries in it)
    type Entry = (String, i64);
    let mut units: Vec<((i64, String), Vec<i64>, Vec<i64>, Vec<Entry>)> = vec![];
    for it in &e.items {
        let (Some(step), Some(op)) = (it.step, it.op.clone()) else { continue };
        let own = (op, it.index.unwrap_or(0));
        let key = (step, it.unit.clone().unwrap_or_else(|| unit_name(&own)));
        let i = match units.iter().position(|u| u.0 == key) {
            Some(i) => i,
            None => {
                units.push((key, vec![], vec![], vec![]));
                units.len() - 1
            }
        };
        if it.follow { units[i].2.push(it.position) } else { units[i].1.push(it.position) }
        for entry in std::iter::once(&own).chain(&it.shared) {
            if !units[i].3.contains(entry) {
                units[i].3.push(entry.clone());
            }
        }
    }
    let ticked = |own: &[i64], follow: &[i64]| if own.is_empty() { follow.iter().any(|p| positions.contains(p)) } else { own.iter().any(|p| positions.contains(p)) };
    let mut kept = vec![];
    let mut off: Vec<(i64, String, i64)> = vec![];
    for (key, own, follow, entries) in &units {
        let locked = key.0 < last || (new && key.0 == 1);
        if ticked(own, follow) {
            kept.extend(own.iter().chain(follow));
        } else if locked {
            return Err("只能取消最后一步的改动".into());
        } else {
            off.extend(entries.iter().map(|(op, index)| (key.0, op.clone(), *index)));
        }
    }
    if kept.is_empty() {
        return Err("至少勾上一处".into());
    }
    let mut out = vec![];
    for (step, tool, args) in steps {
        let mut args: Value = serde_json::from_str(&args).map_err(err)?;
        let mut gone: Vec<&(i64, String, i64)> = off.iter().filter(|k| k.0 == step).collect();
        let all: usize = units.iter().filter(|u| u.0 .0 == step).map(|u| u.3.len()).sum();
        if all > 0 && gone.len() == all {
            continue;
        }
        gone.sort_by(|a, b| b.2.cmp(&a.2));
        for (_, op, index) in gone {
            drop_entry(&tool, &mut args, op, *index as usize)?;
        }
        out.push((step, tool, args));
    }
    let sha: String = conn.query_row("SELECT sha256 FROM file_edits WHERE run_id = ?1", [run_id], |r| r.get(0)).map_err(err)?;
    let original = (!new).then(|| PathBuf::from(&e.path));
    if let Some(p) = &original {
        let bytes = std::fs::read(p).map_err(|_| "读不了这个文件，可能已经移走或删除了".to_string())?;
        if super::pdf::sha256_hex(&bytes) != sha {
            return Err(changed(&e.name));
        }
    }
    let ext = ext(&e.name);
    Ok(Some(Job { run_id, name: e.name, ext, original, sha256: sha, steps: out, kept }))
}

fn unit_name(entry: &(String, i64)) -> String {
    format!("{}|{}", entry.0, entry.1)
}

/// Entries of a step that share an item (the engine's `shared`: changes it can't tell apart) become one unit, and so
/// do the entries those share with: every item of theirs gets the same `unit`, the card ticks them as one, `job`
/// takes them out of the request together. Items of entries that share nothing keep `unit` empty.
pub fn link_units(items: &mut [work::EditItem]) {
    type Key = (i64, String, i64);
    let own = |it: &work::EditItem| Some((it.step?, it.op.clone()?, it.index.unwrap_or(0)));
    let mut groups: Vec<Vec<Key>> = vec![];
    for it in items.iter() {
        let Some(key) = own(it) else { continue };
        if it.shared.is_empty() {
            continue;
        }
        let mut group = vec![key.clone()];
        group.extend(it.shared.iter().map(|(op, index)| (key.0, op.clone(), *index)));
        // merge with every group it touches
        let (touching, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut groups).into_iter().partition(|g| g.iter().any(|k| group.contains(k)));
        groups = rest;
        for g in touching {
            group.extend(g);
        }
        group.sort();
        group.dedup();
        groups.push(group);
    }
    for it in items.iter_mut() {
        let Some(key) = own(it) else { continue };
        it.unit = groups.iter().find(|g| g.len() > 1 && g.contains(&key)).map(|g| unit_name(&(g[0].1.clone(), g[0].2)));
    }
}

/// An unticked unit out of its step's request: Excel's `op` names the list (`changes`, `add_rows`…); Word's is the
/// entry's own, in `edits` (word_edit), `accept` / `reject` / `all` (word_revise) or `ops` (the others).
fn drop_entry(tool: &str, args: &mut Value, op: &str, index: usize) -> Result<(), String> {
    let key = match tool {
        "word_edit" => "edits",
        "word_revise" if op == "all" => {
            args.as_object_mut().map(|o| o.remove("all"));
            return Ok(());
        }
        "word_revise" => op,
        t if is_word(t) => "ops",
        _ => op,
    };
    let list = args.get_mut(key).and_then(Value::as_array_mut).ok_or("这一处取消不了：全勾上再写，或者让柚子重新改")?;
    if index < list.len() {
        list.remove(index);
    }
    Ok(())
}

/// A temporary folder for a replay.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The steps again from the original (slow: off the lock and the main thread): the new file's bytes.
pub fn replay(cat: &Catalog, job: &Job, who: Who, stopped: &(dyn Fn() -> bool + Sync)) -> Result<Vec<u8>, String> {
    let dir = Scratch(Draft::new(job.run_id).dir.clone());
    let mut current = job.original.clone();
    let mut last = None;
    for (k, (_, tool, args)) in job.steps.iter().enumerate() {
        let k = k + 1;
        let mut args = args.clone();
        if let Some(o) = args.as_object_mut() {
            o.remove("check_only");
            o.remove("recalc");
        }
        let mut list = vec![];
        if let Some(p) = &current {
            args["file"] = json!("file");
            list.push(Allowed { id: "file".into(), path: p.clone(), artifact: None, kb: None });
        }
        let named: Vec<String> = enginekit::paths_mut(tool, &mut args.clone()).into_iter().filter_map(|v| v.as_str().map(String::from)).collect();
        list.extend(named.into_iter().map(|p| Allowed { id: p.clone(), path: PathBuf::from(p), artifact: None, kb: None }));
        let fail = |why: &str| format!("第 {k} 步没成，没写：{why}");
        match enginekit::call_with(cat, tool, &args, &list, &Keys::default(), who.clone(), false, stopped)? {
            Called::Done(out) => {
                let Some((file, bytes)) = output(&out).filter(|_| !rejected(&out)) else {
                    let why = first_rejected(&out).unwrap_or_else(|| out.text.lines().next().unwrap_or("").to_string());
                    return Err(fail(&why));
                };
                let step_dir = dir.0.join(k.to_string());
                std::fs::create_dir_all(&step_dir).map_err(|e| fail(&e.to_string()))?;
                let path = step_dir.join(&file);
                std::fs::write(&path, &bytes).map_err(|e| fail(&e.to_string()))?;
                current = Some(path);
                last = Some(bytes);
            }
            Called::Failed(e) => return Err(fail(&e.message)),
            Called::Quote { .. } => return Err(fail("要先问花钱")),
        }
    }
    last.ok_or_else(|| "没有要写的改动".into())
}

/// The cards being written now: run id → past `commit` (the file is being written).
static WRITING: Mutex<Option<HashMap<i64, bool>>> = Mutex::new(None);

fn writing() -> std::sync::MutexGuard<'static, Option<HashMap<i64, bool>>> {
    WRITING.lock().unwrap_or_else(|e| e.into_inner())
}

/// One card being written (a second 写入 / 保存 of it meanwhile is refused); gone when dropped.
#[derive(Debug)]
pub struct Writing(i64);

impl Writing {
    pub fn begin(run_id: i64) -> Result<Writing, String> {
        let mut w = writing();
        let map = w.get_or_insert_with(HashMap::new);
        if map.contains_key(&run_id) {
            return Err("正在写".into());
        }
        map.insert(run_id, false);
        Ok(Writing(run_id))
    }
}

impl Drop for Writing {
    fn drop(&mut self) {
        if let Some(map) = writing().as_mut() {
            map.remove(&self.0);
        }
    }
}

/// Just before the file is touched (in the lock): the card is still waiting (a 取消 during the replay wins), and from
/// now 取消 is refused until it is written.
pub fn commit(conn: &Connection, w: &Writing) -> Result<(), String> {
    let state: Option<String> = conn.query_row("SELECT state FROM file_edits WHERE run_id = ?1", [w.0], |r| r.get(0)).optional().map_err(err)?;
    if state.as_deref() != Some("pending") {
        return Err("这些改动已经处理过了".into());
    }
    if let Some(map) = writing().as_mut() {
        map.insert(w.0, true);
    }
    Ok(())
}

/// 取消 (in the lock): refused while the file is being written, else as `work::cancel`.
pub fn cancel(conn: &Connection, run_id: i64) -> Result<FileEdit, String> {
    if writing().as_ref().is_some_and(|m| m.get(&run_id) == Some(&true)) {
        return Err("正在写".into());
    }
    work::cancel(conn, run_id)
}

/// A replay that failed: the reason on the card.
pub fn failed(conn: &Connection, job: &Job, e: &str) -> Result<(), String> {
    conn.execute("UPDATE file_edits SET error = ?2 WHERE run_id = ?1", params![job.run_id, e]).map_err(err)?;
    Ok(())
}

/// What `put` wrote.
#[derive(Debug)]
pub enum Put {
    Replaced,
    /// A new workbook / document: (its folder, its path).
    New(String, String),
}

/// The file written, off the lock: the original replaced (unless changed since it was read), or a new workbook /
/// document saved in `folder` as `name` (never over a file).
pub fn put(job: &Job, bytes: &[u8], save_as: Option<(&str, &str)>) -> Result<Put, String> {
    match (&job.original, save_as) {
        (Some(p), _) => {
            let now = std::fs::read(p).map_err(|_| "读不了这个文件，可能已经移走或删除了".to_string())?;
            if super::pdf::sha256_hex(&now) != job.sha256 {
                return Err(changed(&job.name));
            }
            work::replace_file(p, &job.name, bytes)?;
            Ok(Put::Replaced)
        }
        (None, Some((folder, name))) => {
            let dot = format!(".{}", job.ext);
            let name = if name.trim().is_empty() { job.name.trim_end_matches(&dot).to_string() } else { name.trim().trim_end_matches(&dot).to_string() };
            Ok(Put::New(folder.to_string(), work::create_new(folder, &name, &job.ext, bytes)?))
        }
        (None, None) => Err("找不到这份文档".into()),
    }
}

/// The card after `put` (in the lock).
pub fn done(conn: &Connection, job: &Job, put: Put) -> Result<FileEdit, String> {
    match put {
        Put::Replaced => work::written(conn, job.run_id, &job.kept),
        Put::New(folder, path) => work::saved_new(conn, job.run_id, &folder, &path, &job.kept),
    }
}

/// After the replay, all in one (tests): the file written (or saved, a new workbook: in `folder` as `name`), or the
/// reason on the card. The app does these steps apart (work.rs `replayed`: the file off the lock).
#[cfg(test)]
pub fn finish(conn: &Connection, job: &Job, made: Result<Vec<u8>, String>, save_as: Option<(&str, &str)>) -> Result<FileEdit, String> {
    let bytes = match made {
        Ok(b) => b,
        Err(e) => {
            failed(conn, job, &e)?;
            return Err(e);
        }
    };
    let w = Writing::begin(job.run_id)?;
    commit(conn, &w)?;
    let put = put(job, &bytes, save_as)?;
    done(conn, job, put)
}

#[cfg(test)]
pub mod tests;
