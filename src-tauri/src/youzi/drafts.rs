//! Every engine write tool (`effects.writes == new_bytes`, enginekit.rs) lands through the reply's card, decided by the
//! list's facts, not the tools' names (the few names that matter are in enginekit.rs):
//! - `revises` (the parameter naming the file it changes, `file`): it changes that file — one the question may change
//!   (skills/toolbox.rs `editable`: an attachment's original, a 知识库 file, of the kinds its engine changes: Excel
//!   .xlsx/.xlsm/.csv/.tsv, Word .docx/.docm, PPT .pptx/.pptm, PDF, Markdown / plain text), named as there; or the new file this reply
//!   made. No `revises`: it makes a new file (excel_create, word_create, word_compare, word_fill, pdf_split,
//!   pdf_assemble, pdf_compose_images, image_prep, image_render_svg, audio_prep), saved onto the Desktop or a folder
//!   allowed (`folder`, chat.rs), never over a file; the files it reads (the list's `files`) are the question's. Such a
//!   tool called for the rest of its list (`after`: word_compare) hands back no file: chat.rs answers it like a read
//!   (`Catalog::continues`).
//! - The card's items: the result's `items` (Excel, Word; word_create's as one row showing the request's Markdown,
//!   excel_create's sheets with their first rows); else its `changes` (txt_edit: one row each, the text before and
//!   after); else one row saying what was done (the PDF, picture and recording tools: the tool's title and the page
//!   count, the size, the length).
//! - `confirm: always` (pdf_redact): never written without a click (the card is held, `fileundo::CONFIRM`); the
//!   engine's own question is that click, so its calls here go with yes.
//! - Each call really runs, on the reply's latest version of it (`Draft`: the original first, then each step's output
//!   in a temporary folder that goes with the reply — chat.rs keeps it with the reply's `Shared`, so 停止 still lands
//!   it). A batch with something rejected, or no file, makes no card: the model gets the engine's words as they are; so
//!   does `check_only` (a preview). Otherwise the step goes into the card (`file_edit_steps`: the tool and its
//!   arguments without the file it changes, the files it reads as their real paths; `file_edit_items`: one row each,
//!   `step` set, the item as `payload`), and later calls in the reply (reading too) see the file as the card leaves it.
//!   Excel's `delete_rows` / `delete_cols` listing several are split first (one item, one tick, each).
//! - Writing without a click (站主 2026-12-10, fileundo.rs): the first step decides (`fileundo::Gate`): a file
//!   that isn't open, protected, too big or (mock mode) outside its folders is `direct`, and at the reply's end — done,
//!   failed or 停止 — `land` writes the draft's last version over it (one write a reply; the file copied first for
//!   撤销); a new file is saved into its folder. Changed since step 1, or open by then: not written, the card waits
//!   (`direct` off, why on it). Only Word, PowerPoint and Excel files have a lock file to say they're open (PDF, text: never).
//! - A held card (`held`) is written on 写入文件 (`job`, `replay`, `finish`): refused when the original changed since step
//!   1 or is still open. Only the last step's items can be unticked, and only where the request has the entry to take
//!   out (`removable`; a unit: `op` + `index`, its `follow` items go with it; entries Word says share an item,
//!   `shared`, are one unit: `link_units`. The list an `op` and `index` are in: `list_key`); the rest are locked (an
//!   earlier step's, a new file's first step, a whole-call item: word_format, word_style, word_clean, the PDF tools).
//!   Replayed from the original: each step without its unticked items (a step left with none is skipped), `check_only`
//!   and `recalc` taken out; any step failing writes nothing and the card says why. Written as fileundo.rs writes, with
//!   撤销 too.
//! - Once at a time (`Writing`): a second 写入 / 保存 / 撤销 of a card being written is refused; 取消 during the replay wins
//!   (`commit` finds it no longer pending and writes nothing); from `commit` until written, 取消 is refused. The file is
//!   read and written off the youzi.db lock (`put`), only the card's state in it (`commit`, `done`).
//! - A file written whose card couldn't be updated then (the disk full): `UNSAID` keeps what was written, the card reads
//!   as written (work.rs `edit_of`), and the next 保存 / 写入 / 取消 / 撤销 only updates it (`catch_up`), never writes again.
//!   Pomelo quitting then too: what is about to be written is noted first (`Note`, youzi-undo/<run>/writing.json, gone
//!   once the card says so), and the next start goes by it (`recover`).
//! - A card whose request is in the engine's shape from before 1.7.0: unticked by its own lists, then turned into
//!   today's request (drafts/old.rs).
//! - A card from before (items without `step`: Pomelo's own 文本工具箱 `pomelo_text` and Word 工具箱, gone) still shows
//!   and its 撤销 works; writing one still waiting is refused (work.rs `OLD`).

pub mod old;

use super::skills::enginekit::{self, Allowed, Catalog, Keys, Who};
use super::skills::toolbox::{self, Editable};
use super::fileundo::{self, Gate, Place};
use super::work::{self, FileEdit};
use crate::modules::common::{err, Tx};
use engine_core::runtime::{Called, Done};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashMap;
use std::sync::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Shown on the card in their own way: excel_create's sheets with their first rows, word_create's Markdown.
pub const CREATE: &str = "excel_create";
pub const WORD_CREATE: &str = "word_create";
const EXCEL_KINDS: [&str; 4] = ["xlsx", "xlsm", "csv", "tsv"];
const WORD_KINDS: [&str; 2] = ["docx", "docm"];
const TEXT_KINDS: [&str; 4] = ["md", "markdown", "txt", "text"];
/// What the picture and recording tools make (they change no file).
const IMAGE_KINDS: [&str; 3] = ["png", "jpg", "jpeg"];
const AUDIO_KINDS: [&str; 2] = ["wav", "m4a"];

/// What the model is told after a step (〔名字〕 the file's): written at the reply's end.
pub const CARDED: &str = "改好了：这条回答结束时写进「〔名字〕」，Elen 能一键撤销\n- 接着读、改「〔名字〕」都照改完的样子，行号、段落编号、页码、图表编号也按改完的算";
/// A file held for a click (〔为什么〕: open, protected…).
pub const CARDED_HELD: &str = "「〔名字〕」〔为什么〕，这次不直接改：改动放进确认卡片，Elen 确认后才写进文件\n- 回答里说明为什么要 Elen 确认，不说已经写进文件\n- 接着读、改「〔名字〕」都照卡片改完的样子，行号、段落编号、页码、图表编号也按改完的算";
/// After a tool that makes a new file (〔文件夹〕 where it goes).
pub const CARDED_NEW: &str = "新建好了：这条回答结束时存进〔文件夹〕，名字「〔名字〕」，Elen 能一键撤销\n- 保存「〔名字〕」时遇到重名就加序号\n- 文件名和保存位置以实际保存结果为准";
/// A new file held for a click.
pub const CARDED_NEW_HELD: &str = "新建的「〔名字〕」〔为什么〕，这次不直接存：放进确认卡片，Elen 确认后才存进〔文件夹〕\n- 回答里说等 Elen 确认，不说已经存好";
/// A batch with something not done (Word's tools do the rest and say what wasn't): nothing kept.
pub const NOT_CARDED: &str = "这次调用里的改动都没做\n- 照上面的原因改好或去掉那几处，把这次的整批再交一次\n- 前面几次已经做成的还在，不用再交";

/// Why a card is held, for the model (〔为什么〕).
pub fn held_why(held: &str) -> &'static str {
    match held {
        fileundo::OPEN => "正在 Word、Excel 或 PowerPoint 里开着",
        fileundo::PROTECTED => "在受保护的地方",
        fileundo::BIG => "太大了",
        fileundo::CONFIRM => "是每次都要 Elen 先确认的改动",
        _ => "在开发版能直接改的文件夹外面",
    }
}

/// A folder as the model is told it (~ for home).
pub fn shown_folder(folder: &str) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    if !home.is_empty() && folder.starts_with(&home) { format!("~{}", &folder[home.len()..]) } else { folder.to_string() }
}

pub(crate) fn ext(p: &str) -> String {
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

pub fn fits_ppt(p: &str) -> bool {
    matches!(ext(p).as_str(), "pptx" | "pptm")
}

/// A file 文本工具箱 may change: Markdown, plain text.
pub fn fits_text(p: &str) -> bool {
    TEXT_KINDS.contains(&ext(p).as_str())
}

/// A file PDF 工具箱 may change.
pub fn fits_pdf(p: &str) -> bool {
    ext(p) == "pdf"
}

/// A file an engine's write tools may change.
pub fn fits_engine(engine: &str, p: &str) -> bool {
    match engine {
        "excel" => fits_excel(p),
        "word" => fits_word(p),
        "ppt" => fits_ppt(p),
        "txt" => fits_text(p),
        "pdf" => fits_pdf(p),
        _ => false,
    }
}

/// A file some engine's write tools hand back.
fn fits(p: &str) -> bool {
    kind(p).is_some()
}

fn kind(p: &str) -> Option<&'static str> {
    let e = ext(p);
    match e.as_str() {
        _ if fits_ppt(p) => Some(work::PPT),
        _ if fits_word(p) => Some(work::WORD),
        _ if fits_excel(p) => Some(work::EXCEL),
        _ if fits_pdf(p) => Some(work::PDF),
        _ if fits_text(p) => Some(work::TEXT),
        e if IMAGE_KINDS.contains(&e) => Some(work::IMAGE),
        e if AUDIO_KINDS.contains(&e) => Some(work::AUDIO),
        _ => None,
    }
}

/// The card's kind for a file: word | ppt | excel | pdf | text | image | audio (a new one: new-…).
pub fn kind_of(p: &str, new: bool) -> String {
    let k = kind(p).unwrap_or(work::TEXT);
    if new { format!("new-{k}") } else { k.to_string() }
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
    /// The 知识库 sources it holds something of.
    pub kb: Vec<i64>,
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

    fn stage(&mut self, file: &str, made: &Path) -> Result<PathBuf, String> {
        self.steps += 1;
        kept_in(&self.dir.join(self.steps.to_string()), file, made).map_err(|e| format!("没能放草稿：{e}"))
    }
}

/// What a call handed back, copied into `dir` as `file` before the call's own temporary folder goes (on this disk a
/// clone: a long recording isn't written twice).
fn kept_in(dir: &Path, file: &str, made: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(file);
    std::fs::copy(made, &path)?;
    Ok(path)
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
    /// The file (a new one: its folder).
    path: String,
    /// The file's name (a new one: given when its bytes come back, `settle`).
    name: String,
    sha256: String,
    gate: Gate,
}

/// One write call, ready to run.
#[derive(Debug, Clone)]
pub struct Plan {
    pub tool: String,
    /// For the engine (the changed file's parameter its target's id).
    pub args: Value,
    /// The file it changes (None: a tool that makes a new file).
    pub target: Option<Allowed>,
    /// The list's facts: the parameter naming the changed file, its engine, its title, whether it asks every time.
    revises: Option<String>,
    engine: String,
    title: String,
    asks: bool,
    /// Its result lists `items` (result_schema): the card's rows are the engine's.
    itemized: bool,
    check_only: bool,
    open: Option<Open>,
}

/// `delete_rows` / `delete_cols` listing several: one entry each (one item, one tick).
fn split_deletes(args: &mut Value) {
    let Some(ops) = args.get_mut("ops").and_then(Value::as_array_mut) else { return };
    let mut out = vec![];
    for entry in ops.drain(..) {
        let key = match entry["action"].as_str() {
            Some("delete_rows") => "row_numbers",
            Some("delete_cols") => "columns",
            _ => "",
        };
        match entry[key].as_array().filter(|a| a.len() > 1) {
            Some(many) => out.extend(many.iter().map(|one| {
                let mut e = entry.clone();
                e[key] = json!([one]);
                e
            })),
            None => out.push(entry),
        }
    }
    *ops = out;
}

/// Which file a write call changes, checked against the reply's card (one file per reply), and (its first step) whether
/// 柚子 writes it itself (`place`; never a tool that asks every time). `files`: what the question may change (only its
/// engine's kinds count). A new file goes into `args.folder` (Pomelo's own: chat.rs resolves it, allowed or asked; taken
/// out here), else the Desktop.
pub fn plan(conn: &Connection, draft: &Draft, files: &[Editable], tool: &str, args: &Value, place: &Place, cat: &Catalog) -> Result<Plan, String> {
    let (engine, spec) = cat.get(tool).filter(|_| cat.lands(tool)).map(|(e, s)| (e.clone(), s)).ok_or("这个工具不改文件")?;
    let files: Vec<Editable> = files.iter().filter(|f| fits_engine(&engine, &f.path)).cloned().collect();
    let revises = cat.revises(tool).map(String::from);
    let asks = cat.always_asks(tool);
    let mut args = if args.is_object() { args.clone() } else { json!({}) };
    let folder = args.as_object_mut().and_then(|o| o.remove("folder")).and_then(|f| f.as_str().map(str::to_string)).filter(|f| !f.trim().is_empty());
    if let Some(e) = work::edit_of(conn, draft.run_id)?.filter(|e| e.state != "pending") {
        return Err(format!("这条回答对《{}》的改动已经处理过了", e.name));
    }
    if engine == "excel" {
        split_deletes(&mut args);
    }
    if let Some(author) = cat.overrides.get(tool).and_then(|change| change.defaults.as_ref()).and_then(|values| values.get("author")) {
        args["author"] = author.clone();
    }
    let check_only = args["check_only"].as_bool().unwrap_or(false);
    let card = work::edit_of(conn, draft.run_id)?;
    let busy = |e: &FileEdit| if work::is_new(&e.kind) { format!("这条回答已经在新建《{}》了：一条回答只做一件", e.name) } else { format!("这条回答已经在改《{}》了：一条回答只做一件", e.name) };
    let gate = |path: Option<&Path>| if asks { Gate::Held(fileundo::CONFIRM) } else { path.map_or(Gate::Direct, |p| place.gate(p)) };
    let base = Plan { tool: tool.into(), args: Value::Null, target: None, revises: revises.clone(), engine: engine.clone(), title: spec.title.clone(), asks, itemized: cat.itemized(tool), check_only, open: None };
    let Some(key) = revises else {
        // a new file: one a reply; its name the model's (a tool with `name`), else what the engine calls it
        if let Some(e) = &card {
            return Err(busy(e));
        }
        if spec.params["properties"].get("name").is_some() {
            let given = [&args["name"], &args["title"]].into_iter().filter_map(Value::as_str).map(str::trim).find(|n| !n.is_empty());
            if let Some(n) = given {
                let n = n.rsplit_once('.').filter(|(_, e)| fits(&format!("x.{e}"))).map_or(n, |(stem, _)| stem);
                args["name"] = json!(work::clean_name(n));
            }
        }
        let open = Open { path: folder.unwrap_or_else(|| place.desktop.display().to_string()), name: String::new(), sha256: String::new(), gate: gate(None) };
        return Ok(Plan { args, open: Some(open), ..base });
    };
    let want = args[&key].as_str().unwrap_or("").trim().to_string();
    let new_ext = |s: &Staged| format!("{want}.{}", ext(&s.id));
    let staged = draft.staged.as_ref().filter(|s| fits_engine(&engine, &s.id)).filter(|s| (s.new && (want == s.id || new_ext(s) == s.id || want.is_empty())) || (!s.new && toolbox::pick(&files, &want).is_ok_and(|f| f.name == s.id)));
    let (target, open) = match staged {
        Some(s) => (Allowed { id: s.id.clone(), path: s.path.clone(), artifact: None, kb: None }, None),
        None => {
            let f = toolbox::pick(&files, &want)?;
            match &card {
                Some(e) if work::is_new(&e.kind) || e.path != f.path => return Err(if work::is_new(&e.kind) { busy(e) } else { format!("一条回答只改一个文件（已经在改《{}》）", e.name) }),
                _ => {}
            }
            let open = if card.is_none() && !check_only {
                let bytes = std::fs::read(&f.path).map_err(|_| "读不了这个文件，可能已经移走或删除了".to_string())?;
                // (the card: the file's own name, whatever the model calls it: 「周报 (2).md」 for a second 「周报.md」)
                let own = Path::new(&f.path).file_name().filter(|_| !f.name.contains('/')).map_or_else(|| f.name.clone(), |n| n.to_string_lossy().to_string());
                Some(Open { path: f.path.clone(), name: own, sha256: super::pdf::sha256_hex(&bytes), gate: gate(Some(Path::new(&f.path))) })
            } else {
                None
            };
            (Allowed { id: f.name.clone(), path: PathBuf::from(&f.path), artifact: None, kb: None }, open)
        }
    };
    args[&key] = json!(target.id);
    Ok(Plan { args, target: Some(target), open, ..base })
}

/// A preview (`check_only`): never into the card.
pub fn previewed(plan: &Plan) -> bool {
    plan.check_only
}

/// The files the call may read: the target first, then the question's (what a new file is made from, pictures,
/// templates).
fn reads(plan: &Plan, allowed: &[Allowed]) -> Vec<Allowed> {
    plan.target.iter().cloned().chain(allowed.iter().filter(|a| plan.target.as_ref().is_none_or(|t| t.id != a.id)).cloned()).collect()
}

/// Runs the call (slow: off youzi.db's lock and the main thread). A tool that asks every time goes with yes: nothing
/// it makes is written before the card is clicked.
pub fn call(cat: &Catalog, plan: &Plan, allowed: &[Allowed], who: Who, stopped: &(dyn Fn() -> bool + Sync)) -> Result<Called, String> {
    enginekit::call_with(cat, &plan.tool, &plan.args, &reads(plan, allowed), &Keys::default(), who, plan.asks && !enginekit::metered(&plan.tool), stopped)
}

/// The new file a call handed back: its name and where it is while `out` is kept (the one the result names, else the
/// first that fits).
fn output(out: &Done) -> Option<(String, &Path)> {
    let named = [&out.data["name"], &out.data["attachment"]].into_iter().filter_map(Value::as_str).find(|n| !n.is_empty());
    let a = out.attachments.iter().find(|a| named.is_some_and(|n| a.filename() == n) && fits(a.filename())).or_else(|| out.attachments.iter().find(|a| fits(a.filename())))?;
    Some((a.filename().to_string(), a.path.as_ref()))
}

/// The engine names what it makes after the file it read; an attachment is read from Pomelo's copy, whose name is its
/// hash: put the name the user knows back.
fn as_named(file: &str, list: &[Allowed]) -> String {
    let stem = |s: &str| Path::new(s).file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    list.iter()
        .filter(|a| a.artifact.is_some())
        .find_map(|a| file.strip_prefix(&stem(&a.path.to_string_lossy())).filter(|rest| rest.starts_with(['.', '-', '_', ' '])).map(|rest| format!("{}{rest}", stem(&a.id))))
        .unwrap_or_else(|| file.to_string())
}

fn rejected(out: &Done) -> bool {
    out.data["rejected"].as_array().is_some_and(|r| !r.is_empty()) || out.data["items"].as_array().is_some_and(|i| i.iter().any(|x| matches!(x["status"].as_str(), Some("rejected" | "refused" | "batch_not_applied"))))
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

/// The card's rows for a step: the result's `items`; else its `changes` (txt_edit: each the text before and after, in
/// the request's `edits`, `edit` counted from 1); else one row saying what was done.
fn items_of(plan: &Plan, out: &Done) -> Vec<Value> {
    let data = &out.data;
    // a whole-call change that lists nothing (word_style…): one row saying what was done
    if let Some(items) = data["items"].as_array().filter(|i| plan.itemized && !i.is_empty()) {
        if plan.tool == WORD_CREATE {
            let n = data["paragraphs"].as_u64().unwrap_or(items.len() as u64);
            return vec![json!({ "op": "create", "index": 0, "kind": "added", "label": format!("{n} 段"), "preview": doc_preview(&plan.args, items) })];
        }
        return items.clone();
    }
    if let Some(changes) = data["changes"].as_array() {
        return changes
            .iter()
            .map(|c| json!({ "op": "edits", "index": c["edit"].as_u64().unwrap_or(1).saturating_sub(1), "kind": "text", "label": c["label"], "before": c["old"], "after": c["new"], "notes": data["warnings"] }))
            .collect();
    }
    let what = match (data["page_count"].as_u64().or_else(|| data["pages_total"].as_u64()), data["width"].as_u64().zip(data["height"].as_u64()), data["duration_ms"].as_u64()) {
        (Some(n), ..) => format!(" · {n} 页"),
        (_, Some((w, h)), _) => format!(" · {w} × {h}"),
        (.., Some(ms)) => format!(" · {}", enginekit::clock(ms)),
        _ => String::new(),
    };
    vec![json!({ "op": plan.tool, "index": 0, "kind": plan.engine, "label": format!("{}{what}", plan.title) })]
}

/// What came back: into the card (a step) or only told to the model. The text for the model; true when the card
/// changed.
pub fn settle(conn: &Connection, draft: &mut Draft, plan: &Plan, allowed: &[Allowed], out: &Done, cat: &Catalog) -> Result<(String, bool), String> {
    let list = reads(plan, allowed);
    let mut text = format!("{}{}", enginekit::back_to_names(out.text.trim_end(), &list), enginekit::go_on(&plan.tool, out, &list));
    if !plan.check_only && rejected(out) {
        return Ok((format!("{text}\n\n{NOT_CARDED}"), false));
    }
    let Some((made_as, made)) = output(out).filter(|_| !plan.check_only) else { return Ok((text, false)) };
    let new = plan.target.is_none();
    let file = if new { as_named(&made_as, &list) } else { made_as.clone() };
    if file != made_as {
        text = text.replace(&made_as, &file);
    }
    // a new file: the model's name (cleaned) with the extension of what came back, else the engine's name
    let new_name = || {
        let stem = plan.args["name"].as_str().map(str::trim).filter(|n| !n.is_empty()).map(String::from).unwrap_or_else(|| Path::new(&file).file_stem().map_or_else(|| file.clone(), |n| n.to_string_lossy().to_string()));
        format!("{}.{}", work::clean_name(&stem), ext(&file))
    };
    let id = match &plan.target {
        Some(t) => t.id.clone(),
        None => new_name(),
    };
    if new && crate::youzi::assistants::janitor::rules::sealed_name(&id) {
        return Err("这个名字不能用，换一个再新建".into());
    }
    // kept: the arguments without the file it changes; the files it reads as their real paths
    let mut stored = plan.args.clone();
    if let Some(o) = stored.as_object_mut() {
        if let Some(k) = &plan.revises {
            o.remove(k);
        }
        o.remove("check_only");
    }
    let mut kb: Vec<i64> = draft.staged.as_ref().map(|s| s.kb.clone()).unwrap_or_default();
    kb.extend(plan.target.as_ref().and_then(|t| allowed.iter().find(|a| a.id == t.id)).and_then(|a| a.kb.as_ref()).map(|k| k.source));
    for at in cat.inputs_mut(&plan.tool, &mut stored) {
        if let Some(a) = at.as_str().and_then(|w| enginekit::resolve(&list, w).ok()) {
            kb.extend(a.kb.as_ref().map(|k| k.source));
            *at = json!(a.path.to_string_lossy());
        }
    }
    let path = draft.stage(&file, made)?;
    let tx = Tx::begin(conn)?;
    if let Some(o) = &plan.open {
        let (direct, held) = work::gate_columns(o.gate);
        let name = if new { id.clone() } else { o.name.clone() };
        tx.execute("INSERT INTO file_edits (run_id, path, name, kind, sha256, total, direct, held) VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, ?7)", params![draft.run_id, o.path, name, kind_of(&name, new), o.sha256, direct, held]).map_err(err)?;
    }
    // a later step that asks every time: the card waits for a click after all
    if plan.asks {
        tx.execute("UPDATE file_edits SET direct = 0, held = coalesce(held, ?2) WHERE run_id = ?1", params![draft.run_id, fileundo::CONFIRM]).map_err(err)?;
    }
    let step: i64 = tx.query_row("SELECT coalesce(max(step), 0) + 1 FROM file_edit_steps WHERE run_id = ?1", [draft.run_id], |r| r.get(0)).map_err(err)?;
    tx.execute("INSERT INTO file_edit_steps (run_id, step, tool, args) VALUES (?1, ?2, ?3, ?4)", params![draft.run_id, step, plan.tool, stored.to_string()]).map_err(err)?;
    let s = |v: &Value| match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    for item in items_of(plan, out) {
        // a new workbook's sheet: its first rows too, for the card
        let mut item = item;
        if plan.engine == "ppt" {
            // PPT items index pages or edits directly and have no op or label.
            item["op"] = json!(if plan.tool == "ppt_create" { "pages" } else { "edits" });
            let mut label = format!("第 {} 页", item["page"]);
            if let Some(cell) = item["cell"].as_str() {
                label.push_str(&format!(" · {cell}"));
            }
            item["label"] = json!(label);
        }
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
    let (folder, held): (String, Option<String>) = tx.query_row("SELECT path, held FROM file_edits WHERE run_id = ?1", [draft.run_id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?;
    tx.commit()?;
    draft.staged = Some(Staged { id: id.clone(), path, new: draft.staged.as_ref().map_or(new, |s| s.new || new), kb });
    let first_new = new && step == 1;
    let note = match held {
        Some(h) if first_new => CARDED_NEW_HELD.replace("〔为什么〕", held_why(&h)).replace("〔文件夹〕", &shown_folder(&folder)),
        Some(h) => CARDED_HELD.replace("〔为什么〕", held_why(&h)),
        None if first_new => CARDED_NEW.replace("〔文件夹〕", &shown_folder(&folder)),
        None => CARDED.to_string(),
    };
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

/// A card to write: its steps without what was unticked, from the original (None: a new file).
#[derive(Debug, Clone)]
pub struct Job {
    pub run_id: i64,
    pub name: String,

    pub original: Option<PathBuf>,
    pub sha256: String,
    pub steps: Vec<(i64, String, Value)>,
    /// The positions written (the ticked units, with their follow items).
    pub kept: Vec<i64>,
}

use fileundo::changed;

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
    // the units: (step, unit) → (its own positions, its follow items' positions, the request's entries in it, locked)
    type Entry = (String, i64);
    let mut units: Vec<((i64, String), Vec<i64>, Vec<i64>, Vec<Entry>, bool)> = vec![];
    for it in &e.items {
        let (Some(step), Some(op)) = (it.step, it.op.clone()) else { continue };
        let own = (op, it.index.unwrap_or(0));
        let key = (step, it.unit.clone().unwrap_or_else(|| unit_name(&own)));
        let i = match units.iter().position(|u| u.0 == key) {
            Some(i) => i,
            None => {
                units.push((key, vec![], vec![], vec![], false));
                units.len() - 1
            }
        };
        units[i].4 |= it.locked;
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
    for (key, own, follow, entries, locked) in &units {
        if ticked(own, follow) {
            kept.extend(own.iter().chain(follow));
        } else if *locked {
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
    Ok(Some(Job { run_id, name: e.name, original, sha256: sha, steps: out, kept }))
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

/// The request's list a unit's entry is in; None: it has none (a whole-call item). The engine's items say only `op` +
/// `index`, so this is the one place that knows the lists:
/// - Word: the `op` is the entry's own, in `edits` (word_edit; a `move` in `moves`), `accept` / `reject` (word_revise) or `ops` (the others).
/// - Excel: the entry's `action`, in `ops` or `edits` (excel_chart); a list of its own (`conditional`, `validation`,
///   `add_pivots`) by its name, whose `op` for the last is `add_pivot`.
/// - txt_edit, and Excel's from before (drafts/old.rs): the list's name.
fn list_key<'a>(tool: &str, args: &Value, op: &'a str, index: usize) -> Option<&'a str> {
    let entry = |list: &str| args[list].as_array().and_then(|l| l.get(index));
    let key = match tool {
        "word_edit" if op == "move" => "moves",
        "word_edit" => "edits",
        "word_revise" => op,
        t if t.starts_with("word_") => "ops",
        t if t.starts_with("excel_") => match ["ops", "edits"].into_iter().find(|l| entry(l).is_some_and(|e| e["action"] == op)) {
            Some(list) => list,
            None if op == "add_pivot" => "add_pivots",
            None => op,
        },
        _ => op,
    };
    entry(key).map(|_| key)
}

/// A unit the request can do without: its entry is there to take out (word_revise's `all`, an entry of a list). A
/// whole-call item (word_format, the PDF tools…) isn't.
pub fn removable(tool: &str, args: &Value, op: &str, index: i64) -> bool {
    if tool == "word_revise" && op == "all" {
        return args.get("all").is_some();
    }
    usize::try_from(index).is_ok_and(|i| list_key(tool, args, op, i).is_some())
}

/// An unticked unit out of its step's request (`removable`).
fn drop_entry(tool: &str, args: &mut Value, op: &str, index: usize) -> Result<(), String> {
    if tool == "word_revise" && op == "all" {
        args.as_object_mut().map(|o| o.remove("all"));
        return Ok(());
    }
    let key = list_key(tool, args, op, index).ok_or("这一处取消不了：全勾上再写，或者让柚子重新改")?;
    if let Some(list) = args[key].as_array_mut() {
        list.remove(index);
        // (word_edit wants its `edits` even when only `moves` are left)
        if list.is_empty() && (tool, key) != ("word_edit", "edits") {
            args.as_object_mut().map(|o| o.remove(key));
        }
    }
    Ok(())
}

/// What a replay made: the new file, in its temporary folder (gone with this).
#[derive(Debug)]
pub struct Made {
    pub path: PathBuf,
    _dir: Scratch,
}

/// A temporary folder for a replay.
#[derive(Debug)]
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `replay` for a click on a card: the engine's list is read now if it wasn't yet (a card from an earlier run of the
/// app, clicked right after it starts), and what is wrong with it said if it can't be.
pub fn replay_clicked(job: &Job, who: Who) -> Result<Made, String> {
    replay(&enginekit::catalog(), job, who, &|| false)
}

/// The steps again from the original (slow: off the lock and the main thread): the new file.
pub fn replay(cat: &Catalog, job: &Job, who: Who, stopped: &(dyn Fn() -> bool + Sync)) -> Result<Made, String> {
    let dir = Scratch(Draft::new(job.run_id).dir.clone());
    let mut current = job.original.clone();
    let mut made = false;
    for (k, (_, tool, args)) in job.steps.iter().enumerate() {
        let k = k + 1;
        let fail = |why: &str| format!("第 {k} 步没成，没写：{why}");
        let mut args = args.clone();
        if let Some(o) = args.as_object_mut() {
            o.remove("check_only");
            o.remove("recalc");
        }
        // stored before engine 1.7.0: today's request, its charts' series counted in the file as it is by now
        let mut args = old::convert(tool, args, &mut |chart| series_of(cat, current.as_deref(), chart, &who, stopped)).map_err(|e| fail(&e))?;
        let mut list = vec![];
        let revises = cat.revises(tool).map(String::from);
        if let (Some(p), Some(key)) = (&current, &revises) {
            args[key] = json!("file");
            list.push(Allowed { id: "file".into(), path: p.clone(), artifact: None, kb: None });
        }
        let named: Vec<String> = cat.inputs_mut(tool, &mut args.clone()).into_iter().filter_map(|v| v.as_str().map(String::from)).collect();
        // (one picture put in twice is one file)
        for p in named {
            if !list.iter().any(|a| a.id == p) {
                list.push(Allowed { id: p.clone(), path: PathBuf::from(p), artifact: None, kb: None });
            }
        }
        let yes = cat.always_asks(tool) && !enginekit::metered(tool);
        match enginekit::call_with(cat, tool, &args, &list, &Keys::default(), who.clone(), yes, stopped)? {
            Called::Done(out) => {
                let Some((file, new)) = output(&out).filter(|_| !rejected(&out)) else {
                    let why = first_rejected(&out).unwrap_or_else(|| out.text.lines().next().unwrap_or("").to_string());
                    return Err(fail(&why));
                };
                current = Some(kept_in(&dir.0.join(k.to_string()), &file, new).map_err(|e| fail(&e.to_string()))?);
                made = true;
            }
            Called::Failed(e) => return Err(fail(&e.message)),
            Called::Quote { .. } => return Err(fail("要先问花钱")),
        }
    }
    current.filter(|_| made).map(|path| Made { path, _dir: dir }).ok_or_else(|| "没有要写的改动".into())
}

/// A chart's series names in order, as the engine reads them back (old.rs).
fn series_of(cat: &Catalog, file: Option<&Path>, chart: old::Chart, who: &Who, stopped: &(dyn Fn() -> bool + Sync)) -> Result<Vec<String>, String> {
    let ask = |tool: &str, args: Value, path: &Path| match enginekit::call_with(cat, tool, &args, &[Allowed { id: "file".into(), path: path.into(), artifact: None, kb: None }], &Keys::default(), who.clone(), false, stopped)? {
        Called::Done(out) => Ok(out),
        _ => Err("读不了这张图".to_string()),
    };
    let file = file.ok_or("没有文件")?;
    // new data: the chart made by itself first (its file goes with `made`)
    let made = match chart {
        old::Chart::After(edits) => Some(ask("excel_chart", json!({ "file": "file", "edits": edits }), file)?),
        old::Chart::There { .. } => None,
    };
    let (path, sheet, id) = match (&made, chart) {
        (Some(out), _) => {
            let item = &out.data["items"][0];
            (output(out).ok_or("没出文件")?.1, item["sheet"].as_str().map(String::from), item["at"].as_str().and_then(|n| n.parse().ok()).unwrap_or(0))
        }
        (None, old::Chart::There { sheet, id }) => (file, sheet.map(String::from), id),
        _ => return Err("读不了这张图".into()),
    };
    let mut args = json!({ "file": "file" });
    if let Some(s) = sheet.filter(|s| !s.trim().is_empty()) {
        args["sheet"] = json!(s);
    }
    let outline = ask("excel_outline", args, path)?;
    let charts: Vec<&Value> = outline.data["charts"].as_array().into_iter().flatten().filter(|c| c["chart"].as_u64() == Some(id)).collect();
    match charts.as_slice() {
        [one] => Ok(one["series"].as_array().into_iter().flatten().map(|s| s["name"].as_str().unwrap_or("").to_string()).collect()),
        _ => Err("找不到这张图".into()),
    }
}

/// The cards being written now: run id → past `commit` (the file is being written). Tests: each its own in-memory
/// youzi.db with run ids from 1, run in parallel, so the key is the run id on that test's thread (`key`).
static WRITING: Mutex<Option<HashMap<String, bool>>> = Mutex::new(None);

fn writing() -> std::sync::MutexGuard<'static, Option<HashMap<String, bool>>> {
    WRITING.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(not(test))]
fn key(run_id: i64) -> String {
    run_id.to_string()
}

#[cfg(test)]
fn key(run_id: i64) -> String {
    format!("{:?}/{run_id}", std::thread::current().id())
}

/// One card being written (a second 写入 / 保存 of it meanwhile is refused); gone when dropped.
#[derive(Debug)]
pub struct Writing(i64);

impl Writing {
    pub fn begin(run_id: i64) -> Result<Writing, String> {
        let mut w = writing();
        let map = w.get_or_insert_with(HashMap::new);
        if map.contains_key(&key(run_id)) {
            return Err("正在写".into());
        }
        map.insert(key(run_id), false);
        Ok(Writing(run_id))
    }
}

impl Drop for Writing {
    fn drop(&mut self) {
        if let Some(map) = writing().as_mut() {
            map.remove(&key(self.0));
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
        map.insert(key(w.0), true);
    }
    Ok(())
}

/// 取消 (in the lock): refused while the file is being written, too late once it is, else as `work::cancel`.
pub fn cancel(conn: &Connection, run_id: i64) -> Result<FileEdit, String> {
    if writing().as_ref().is_some_and(|m| m.get(&key(run_id)) == Some(&true)) {
        return Err("正在写".into());
    }
    match catch_up(conn, run_id)? {
        Some(written) => Ok(written),
        None => work::cancel(conn, run_id),
    }
}

/// A replay that failed: the reason on the card.
pub fn failed(conn: &Connection, job: &Job, e: &str) -> Result<(), String> {
    conn.execute("UPDATE file_edits SET error = ?2 WHERE run_id = ?1", params![job.run_id, e]).map_err(err)?;
    Ok(())
}

/// What `put` wrote.
#[derive(Debug, Clone)]
pub enum Put {
    /// The original replaced: its sha256 after, the copy from before (fileundo.rs).
    Replaced(String, String),
    /// A new file: its path, its sha256.
    New(String, String),
}

/// A written file whose card doesn't say so yet.
#[derive(Debug, Clone)]
struct Unsaid {
    put: Put,
    /// Its items' positions.
    kept: Vec<i64>,
    /// Its `Note`.
    note: PathBuf,
}

/// By run id (`key`).
static UNSAID: Mutex<Option<HashMap<String, Unsaid>>> = Mutex::new(None);

fn unsaid_now() -> std::sync::MutexGuard<'static, Option<HashMap<String, Unsaid>>> {
    UNSAID.lock().unwrap_or_else(|e| e.into_inner())
}

/// What card `run_id` wrote without saying so (a new file gone since: nothing, it can be saved again).
fn unsaid(run_id: i64) -> Option<Unsaid> {
    unsaid_now().as_ref()?.get(&key(run_id)).filter(|u| !matches!(&u.put, Put::New(path, _) if !Path::new(path).exists())).cloned()
}

/// Right after a file is written, before its card is told.
fn wrote(run_id: i64, put: Put, kept: &[i64], note: PathBuf) -> Put {
    unsaid_now().get_or_insert_with(HashMap::new).insert(key(run_id), Unsaid { put: put.clone(), kept: kept.to_vec(), note });
    put
}

/// The card says it, or there is nothing to say.
fn said(run_id: i64) {
    if let Some(u) = unsaid_now().as_mut().and_then(|map| map.remove(&key(run_id))) {
        Note::drop(&u.note);
    }
}

const NOTE: &str = "writing.json";

/// What is about to be written for a card, on the disk before it is (youzi-undo/<run>/writing.json).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Note {
    /// Empty: a new file without a name yet.
    path: String,
    /// What is written.
    sha256: String,
    kept: Vec<i64>,
    /// A new file is made whole as this one beside it, then given its name.
    staged: Option<PathBuf>,
    /// A changed file: the copy from before (fileundo.rs).
    copy: Option<String>,
    /// A changed file: it is written (its bytes say so too, unless another program changes them after).
    written: bool,
}

impl Note {
    fn at(undo: &Path, run_id: i64) -> PathBuf {
        undo.join(run_id.to_string()).join(NOTE)
    }

    fn keep(&self, at: &Path) -> Result<(), String> {
        let write = || -> std::io::Result<()> {
            use std::io::Write;
            std::fs::create_dir_all(at.parent().unwrap_or(at))?;
            let new = at.with_extension("new");
            let mut f = std::fs::File::create(&new)?;
            f.write_all(&serde_json::to_vec(self)?)?;
            f.sync_all()?;
            std::fs::rename(&new, at)
        };
        write().map_err(|e| format!("没能保存：{e}"))
    }

    fn drop(at: &Path) {
        let _ = std::fs::remove_file(at);
        let _ = at.parent().map(std::fs::remove_dir); // (only an empty one goes)
    }

    /// What came of it; None: nothing was written (what was half made is taken away), or the new file is gone again.
    fn came_to(&self) -> Option<Put> {
        let path = Path::new(&self.path);
        if let Some(staged) = &self.staged {
            if staged.exists() {
                let _ = std::fs::remove_file(staged);
                if std::fs::metadata(path).is_ok_and(|m| m.len() == 0) {
                    let _ = std::fs::remove_file(path); // its name was taken for it
                }
                return None;
            }
            return path.exists().then(|| Put::New(self.path.clone(), self.sha256.clone()));
        }
        let written = self.written || super::pdf::sha256_file(path).is_ok_and(|now| now == self.sha256);
        self.copy.clone().filter(|_| written).map(|copy| Put::Replaced(self.sha256.clone(), copy))
    }
}

/// At the start (mod.rs): the files the last run wrote without their cards saying so. The cards are told now; one that
/// still can't be reads as written (`as_written`).
pub fn recover(conn: &Connection, undo: &Path) {
    for d in std::fs::read_dir(undo).into_iter().flatten().flatten() {
        let at = d.path().join(NOTE);
        let Some(run_id) = d.file_name().to_str().and_then(|n| n.parse::<i64>().ok()) else { continue };
        let Some(note) = std::fs::read(&at).ok().and_then(|b| serde_json::from_slice::<Note>(&b).ok()) else { continue };
        let Some(put) = note.came_to() else {
            Note::drop(&at);
            continue;
        };
        wrote(run_id, put, &note.kept, at);
        if let Ok(None) = catch_up(conn, run_id) {
            said(run_id);
        }
    }
}

/// The card told what was written, all of it or nothing (then it still reads as written, `as_written`).
fn say(conn: &Connection, run_id: i64, put: &Put, kept: &[i64]) -> Result<FileEdit, String> {
    let said = (|| {
        let tx = Tx::begin(conn)?;
        let card = match put {
            Put::Replaced(after, snap) => work::written(&tx, run_id, kept, Some((after, Some(snap)))),
            Put::New(path, after) => work::saved_new(&tx, run_id, path, kept, after),
        }?;
        tx.commit()?;
        Ok(card)
    })();
    match said {
        Ok(card) => {
            self::said(run_id);
            Ok(card)
        }
        Err(e) => work::edit_of(conn, run_id)?.filter(|c| c.state == "written").ok_or(e),
    }
}

/// A card whose file is written without it saying so: told now, and the card (nothing is written again). None: any
/// other card.
pub fn catch_up(conn: &Connection, run_id: i64) -> Result<Option<FileEdit>, String> {
    let Some(Unsaid { put, kept, .. }) = unsaid(run_id) else { return Ok(None) };
    let state: Option<String> = conn.query_row("SELECT state FROM file_edits WHERE run_id = ?1", [run_id], |r| r.get(0)).optional().map_err(err)?;
    if state.as_deref() != Some("pending") {
        return Ok(None);
    }
    say(conn, run_id, &put, &kept).map(Some)
}

/// A waiting card as read (work.rs `edit_of`): written, if its file is.
pub fn as_written(e: &mut FileEdit) {
    let Some(Unsaid { put, kept, .. }) = unsaid(e.run_id).filter(|_| e.state == "pending") else { return };
    if let Put::New(path, _) = put {
        e.name = Path::new(&path).file_name().map_or_else(|| path.clone(), |n| n.to_string_lossy().to_string());
        e.path = path;
    }
    (e.state, e.error, e.held, e.undoable) = ("written".into(), None, None, true);
    e.items.iter_mut().for_each(|i| i.checked = kept.contains(&i.position));
}

/// The file written, off the lock: the original replaced (unless changed since it was read; copied first for 撤销), or a
/// new file saved in `folder` (never over a file).
pub fn put(place: &Place, job: &Job, made: &Made, folder: Option<&str>) -> Result<Put, String> {
    match (&job.original, folder) {
        (Some(p), _) => change(place, job.run_id, p, &job.name, &job.sha256, &made.path, &job.kept),
        (None, Some(folder)) => save_new(place, job.run_id, folder, &job.name, &made.path, &job.kept),
        (None, None) => Err("找不到这份文档".into()),
    }
}

/// `made` over the original `path` (`expected`: its sha256 as it was read).
fn change(place: &Place, run_id: i64, path: &Path, name: &str, expected: &str, made: &Path, kept: &[i64]) -> Result<Put, String> {
    let bytes = std::fs::read(made).map_err(|e| format!("没找到改好的那份：{e}"))?;
    let at = Note::at(&place.undo, run_id);
    let mut note = Note { path: path.display().to_string(), kept: kept.to_vec(), ..Default::default() };
    let done = place.replace(run_id, path, name, expected, &bytes, |after, copy| {
        (note.sha256, note.copy) = (after.into(), Some(copy.into()));
        note.keep(&at)
    });
    let (after, copy) = done.inspect_err(|_| Note::drop(&at))?;
    note.written = true;
    let _ = note.keep(&at);
    Ok(wrote(run_id, Put::Replaced(after, copy), kept, at))
}

/// `made` saved in `folder` as the new file `name`: whole at once. Its sha256 is of what was read, not of the file read
/// back: another program may have written to it by then, and 撤销 has to see that.
fn save_new(place: &Place, run_id: i64, folder: &str, name: &str, made: &Path, kept: &[i64]) -> Result<Put, String> {
    let from = std::fs::File::open(made).map_err(|e| format!("没找到改好的那份：{e}"))?;
    let e = ext(name);
    let stem = name.strip_suffix(&format!(".{e}")).unwrap_or(name);
    let at = Note::at(&place.undo, run_id);
    let staged = Path::new(folder).join(format!(".pomelo-{run_id}-{}", std::process::id()));
    let mut note = Note { kept: kept.to_vec(), staged: Some(staged.clone()), ..Default::default() };
    let done = (|| {
        note.keep(&at)?;
        let mut from = super::pdf::Hashed::new(from);
        std::fs::File::create(&staged).and_then(|mut f| std::io::copy(&mut from, &mut f).and_then(|_| f.sync_all())).map_err(|e| format!("没能保存：{e}"))?;
        note.sha256 = from.finish();
        work::name_new(folder, stem, &e, &staged, |path| {
            note.path = path.display().to_string();
            note.keep(&at)
        })
    })();
    match done {
        Ok(()) => Ok(wrote(run_id, Put::New(note.path, note.sha256), kept, at)),
        Err(e) => {
            // half a file isn't left behind (the disk full)
            let _ = std::fs::remove_file(&staged);
            Note::drop(&at);
            Err(e)
        }
    }
}

/// The card after `put` (in the lock).
pub fn done(conn: &Connection, job: &Job, put: &Put) -> Result<FileEdit, String> {
    say(conn, job.run_id, put, &job.kept)
}

/// After the replay, all in one (tests): the file written (or saved, a new workbook: in `folder`), or the reason on the
/// card. The app does these steps apart (work.rs `replayed`: the file off the lock).
#[cfg(test)]
pub fn finish(conn: &Connection, place: &Place, job: &Job, made: Result<Made, String>, folder: Option<&str>) -> Result<FileEdit, String> {
    if let Some(card) = catch_up(conn, job.run_id)? {
        return Ok(card);
    }
    let made = match made {
        Ok(m) => m,
        Err(e) => {
            failed(conn, job, &e)?;
            return Err(e);
        }
    };
    if let Some(app) = job.original.as_deref().and_then(|p| place.open(p)) {
        return Err(format!("先关 {app}"));
    }
    let w = Writing::begin(job.run_id)?;
    commit(conn, &w)?;
    let put = put(place, job, &made, folder)?;
    done(conn, job, &put)
}

// ---------- the reply's end: writing without a click ----------

/// A `direct` card to write at the reply's end (read in the lock).
#[derive(Debug, Clone)]
pub struct Landing {
    pub run_id: i64,
    pub edit: FileEdit,
    sha256: String,
    /// The draft's last version.
    staged: PathBuf,
}

/// Why landing didn't write.
#[derive(Debug, Clone)]
pub enum Missed {
    /// Held after all (open by now…): `fileundo` HELD.
    Held(&'static str),
    Failed(String),
}

/// The reply's card if 柚子 writes it now (pending, `direct`, this reply's draft); None: nothing to write.
pub fn landing(conn: &Connection, draft: &Draft) -> Result<Option<Landing>, String> {
    let Some(edit) = work::edit_of(conn, draft.run_id)?.filter(|e| e.state == "pending" && e.direct && e.items.iter().any(|i| i.step.is_some())) else { return Ok(None) };
    let Some(staged) = draft.staged.as_ref().map(|s| s.path.clone()) else { return Ok(None) };
    let sha256: String = conn.query_row("SELECT sha256 FROM file_edits WHERE run_id = ?1", [draft.run_id], |r| r.get(0)).map_err(err)?;
    Ok(Some(Landing { run_id: draft.run_id, edit, sha256, staged }))
}

/// Writes a landing (off the lock): the original (unless changed or held by now), or a new file into its folder.
pub fn write_landing(place: &Place, l: &Landing) -> Result<Put, Missed> {
    let e = &l.edit;
    let all: Vec<i64> = e.items.iter().map(|i| i.position).collect();
    let failed = Missed::Failed;
    if work::is_new(&e.kind) {
        let folder = if Path::new(&e.path).is_dir() { e.path.clone() } else { place.desktop.display().to_string() };
        if !Path::new(&folder).is_dir() {
            std::fs::create_dir_all(&folder).map_err(|x| failed(format!("没能保存：{x}")))?;
        }
        return save_new(place, l.run_id, &folder, &e.name, &l.staged, &all).map_err(failed);
    }
    let path = Path::new(&e.path);
    if let Gate::Held(why) = place.gate(path) {
        return Err(Missed::Held(why));
    }
    change(place, l.run_id, path, &e.name, &l.sha256, &l.staged, &all).map_err(failed)
}

/// The card after landing (in the lock): written, or waiting for a click with why.
pub fn landed(conn: &Connection, l: &Landing, r: &Result<Put, Missed>) -> Result<FileEdit, String> {
    match r {
        Ok(put) => say(conn, l.run_id, put, &l.edit.items.iter().map(|i| i.position).collect::<Vec<_>>()),
        Err(m) => {
            let (held, error) = match m {
                Missed::Held(h) => (Some(h), None),
                Missed::Failed(e) => (None, Some(e)),
            };
            conn.execute("UPDATE file_edits SET direct = 0, held = coalesce(?2, held), error = ?3 WHERE run_id = ?1", params![l.run_id, held, error]).map_err(err)?;
            work::edit_of(conn, l.run_id)?.ok_or_else(|| "找不到这些改动".into())
        }
    }
}

/// All in one (tests, and chat.rs's test host): the reply's card written if it is `direct`.
#[cfg(test)]
pub fn land(conn: &Connection, place: &Place, draft: &Draft) -> Result<Option<FileEdit>, String> {
    let Some(l) = landing(conn, draft)? else { return Ok(None) };
    let w = Writing::begin(l.run_id)?;
    let r = write_landing(place, &l);
    drop(w);
    landed(conn, &l, &r).map(Some)
}

#[cfg(test)]
pub mod tests;
