//! One document through Pub2MD. Each step is saved in `<folder>/.pub2md/job.json` as it ends (and after
//! every chunk's step), so 继续 goes on from where a stop, an error or a quit left it:
//! 1. 提取: an earlier Mathpix result of the same files is used again (its 「Mathpix 原始结果.zip」 still
//!    there); else the file goes to Mathpix once through engine-pdf (`submit` / `submit_file`, the `Submitted`
//!    saved at once; a job of before 1.2 kept its own pdf_id: `Submitted::uploaded`), then wait and download.
//!    Before the upload the engine's spend rule (more than $0.5, a Word file without its page count, or all apps'
//!    last 24 hours past $5) stops the document until 「上传」 (`confirm`); every upload goes into the engine's
//!    ledger. The remote job isn't deleted: 另存为 needs Mathpix's image links (30 days).
//!    Written for the user: 原文.mmd (images pointed at assets/), assets/, Mathpix 原始结果.zip. A text file
//!    (MD / MMD / TXT) is taken as it is (copied into .pub2md) and only translated.
//! 2. 只提取 ends here. Else: the models (schedule.rs `route`), 原页图 (PDF pages, or the images packed into
//!    one PDF, as JPEGs, drawn and saved a page at a time, gone on from on 继续; Word and text have none), the term list started beside the cut (英文 → 中文: the
//!    Supervisor, looking terms up per search.rs), the cut (draft → the Supervisor's review, chunk.rs).
//! 3. Each chunk goes 整理 → (精修) → 翻译 → (精修), `parallel` chunk steps at a time, the earliest chunk
//!    first; a chunk is translated once it is cleaned and the term list is there (简繁: OpenCC, then the
//!    Worker looks the draft over). Parts not translated are copied as they are; 前置信息 gets only its
//!    title translated. Each step: the Worker (with its pages' images in 整理, when it's a cloud model) →
//!    the program's checks; a failed request is asked once more; a failed check goes to the Supervisor
//!    (retry with a hint / split (整理 only) / think / do it itself / accept / stop), at most twice a chunk
//!    a step and six times a document; then it stops, keeping what's done. 精修: the Supervisor's fixes
//!    (find → replace, applied when the words are there exactly once).
//! 4. 通读: the Supervisor reads the whole translation (in windows when it doesn't fit) for what spans
//!    chunks; its fixes applied the same way. Then the results in order (an article a file when the
//!    Supervisor found several): 译文, 整理稿, 术语表, the work log (工作日志.md); `.pub2md` removed. A stop
//!    or a failure keeps `.pub2md` and writes the log so far.
//! 5. 另存为 (the formats picked): 译文 and 整理稿 (只提取: 原文) go to Mathpix's converter (the engine's
//!    `convert`: not charged, decisions 0024), their assets/
//!    images given back Mathpix's links (kept 30 days after 提取; images without one are left out and
//!    noted). Not fatal: a failure is noted in the log, the MMD results stay.
//! Steps 2–4 report progress through `Report` (the page's line; nothing in tests). 停止 aborts the run and
//! cancels its `Cancel`, which stops the engine's work in the blocking pool (Mathpix's waits, the page images).
//! Mock: the same code against the engine's simulated Mathpix (skills/enginekit.rs `options`).

use super::chunk::{self, Article, Budget, Chunk, Plan};
use super::mmd::{self, Block, Part};
use super::prompts::{self, TranslateAsk, WorkerAsk};
use super::search::{self, Lookup};
use super::source::{self, Kind};
use super::{check, script, set_recent, Format, Lang, Level, Settings, Steps, Waiting};
use engine_pdf::mathpix::{self, MathpixErrorKind, Submitted};
use engine_pdf::{Cancel, Error as EngineError};
use crate::youzi::provider::{self, Event, Image, Msg, Options, Target};
use crate::youzi::{context, office, pdf, schedule, skills, Mode, Route};
use crate::AppState;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tokio::task::JoinSet;

mod extract;
mod pages;
mod steps;
mod results;
mod convert;
pub use extract::*;
pub use pages::*;
pub use steps::*;
pub use results::*;
pub use convert::*;

pub const JOB_FILE: &str = "job.json";
const WORK: &str = ".pub2md";
pub const RAW_ZIP: &str = "Mathpix 原始结果.zip";
pub const ORIGINAL: &str = "原文.mmd";
pub const LOG: &str = "工作日志.md";
pub const TERMS_FILE: &str = "术语表.md";
const ASSETS: &str = "assets";
/// Tokens a chunk (less for a small window).
pub(crate) const TARGET: i64 = 2400;
const PAGE_SIDE: u32 = 1568;
const IMAGES_A_CHUNK: usize = 6;
const FIXES_PER_CHUNK: u32 = 2;
const FIXES_PER_DOC: u32 = 6;

/// The Supervisor's troubleshooting a document may have: 6, or one for every three chunks of a long one
/// (Pargent's 26 chunks used all 6).
fn fixes_cap(chunks: usize) -> u32 {
    FIXES_PER_DOC.max(chunks as u32 / 3)
}
const BEFORE_CHARS: usize = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    #[default]
    Pending,
    Done,
    /// The check didn't pass, the Supervisor accepted it.
    Accepted,
    /// Not translated (its part is kept as it is).
    Skipped,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChunkJob {
    pub chunk: Chunk,
    pub pages: (usize, usize),
    pub tokens: i64,
    /// 整理, and its 精修.
    pub state: State,
    pub reviewed: bool,
    /// 翻译, and its 精修.
    pub tr: State,
    pub tr_reviewed: bool,
    pub requests: u32,
    /// The Supervisor's troubleshooting, in 整理 and in 翻译.
    pub fixes: u32,
    pub tr_fixes: u32,
    pub seconds: u64,
    /// What happened (checks, the Supervisor's choices), for the log.
    pub notes: Vec<String>,
    pub by_supervisor: bool,
}

/// A line of the term list.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Term {
    pub source: String,
    pub target: String,
    pub note: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Job {
    pub name: String,
    pub sources: Vec<String>,
    pub kind: Option<Kind>,
    pub fingerprint: String,
    // what was asked for (kept for 继续; the models, levels and 同时几块 are the page's at each run)
    pub steps: Steps,
    pub md: bool,
    pub english_only: bool,
    pub lang: Lang,
    pub style: String,
    #[serde(alias = "domain", deserialize_with = "super::domains_of")]
    pub domains: Vec<String>,
    pub prompt: String,
    pub web: Option<bool>,
    pub refine: bool,
    pub skip: Vec<Part>,
    pub formats: Vec<Format>,
    /// "YYYY-MM-DD HH:MM"
    pub started: String,
    /// What a job of before 1.2 kept of its upload (the whole file): taken over as `submitted`.
    pub pdf_id: Option<String>,
    /// The upload as the engine keeps it (its id, pages, bill): saved at once, so 继续 never uploads again.
    pub submitted: Option<Submitted>,
    /// Stopped before the upload by the spend rule: what it would cost and why (until 「上传」).
    pub confirm: Option<String>,
    /// 「上传」 was pressed for it.
    pub approved: bool,
    pub reused: bool,
    /// "YYYY-MM-DD" of Mathpix's result, and its images: (assets/ name, Mathpix's link).
    pub extracted_on: String,
    pub images: Vec<(String, String)>,
    /// 另存为 done, and what didn't go.
    pub converted: bool,
    pub convert_notes: Vec<String>,
    pub extracted: bool,
    pub pages: usize,
    pub rendered: usize,
    pub planned: bool,
    pub chunks: Vec<ChunkJob>,
    pub articles: Vec<Article>,
    /// What of the Supervisor's cut wasn't taken.
    pub plan_notes: Vec<String>,
    /// None until the Supervisor's term list is there (an empty list when it couldn't be made).
    pub terms: Option<Vec<Term>>,
    pub terms_note: String,
    pub read_through: bool,
    pub read_notes: Vec<String>,
    pub fixes: u32,
    pub worker_requests: u32,
    pub supervisor_requests: u32,
    /// Seconds of work so far (stops not counted).
    pub elapsed: u64,
    pub models: String,
    /// "HH:MM:SS what happened"
    pub events: Vec<String>,
}

pub fn work_dir(folder: &Path) -> PathBuf {
    folder.join(WORK)
}

fn save(folder: &Path, job: &Job) -> Result<(), String> {
    let dir = work_dir(folder);
    std::fs::create_dir_all(&dir).map_err(|e| format!("没能写中间结果：{e}"))?;
    let tmp = dir.join("job.json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(job).map_err(|e| e.to_string())?).map_err(|e| format!("没能写中间结果：{e}"))?;
    std::fs::rename(&tmp, dir.join(JOB_FILE)).map_err(|e| format!("没能写中间结果：{e}"))
}

pub fn load_job(folder: &Path) -> Result<Job, String> {
    let data = std::fs::read(work_dir(folder).join(JOB_FILE)).map_err(|_| "找不到这份文档的中间结果".to_string())?;
    serde_json::from_slice(&data).map_err(|_| "这份文档的中间结果读不懂了".into())
}

/// Local time by SQLite's clock (`fmt`: strftime).
fn clock(fmt: &str) -> String {
    rusqlite::Connection::open_in_memory().and_then(|c| c.query_row("SELECT strftime(?1, 'now', 'localtime')", [fmt], |r| r.get(0))).unwrap_or_default()
}

fn event(job: &mut Job, what: impl Into<String>) {
    job.events.push(format!("{} {}", clock("%H:%M:%S"), what.into()));
}

/// A file or folder name from a title.
fn safe_name(name: &str) -> String {
    let n: String = name.chars().map(|c| if "/:\\".contains(c) || c.is_control() { '-' } else { c }).collect();
    let n: String = n.trim().trim_start_matches('.').chars().take(80).collect();
    if n.trim().is_empty() { "文档".into() } else { n.trim().to_string() }
}

fn unique_dir(base: &Path, name: &str) -> PathBuf {
    let stem = format!("{} · {}", safe_name(name), clock("%Y-%m-%d"));
    let mut dir = base.join(&stem);
    let mut n = 2;
    while dir.exists() {
        dir = base.join(format!("{stem} ({n})"));
        n += 1;
    }
    dir
}

// ---------- progress ----------

pub enum Change {
    Step(String),
    Counts { chunks: usize, done: usize, worker: u32, supervisor: u32 },
    Models(String),
}

/// Where progress goes: the page's line for the document at work (nothing in tests).
#[derive(Clone)]
pub struct Report(Arc<dyn Fn(Change) + Send + Sync>);

impl Report {
    #[cfg(test)]
    pub fn none() -> Report {
        Report(Arc::new(|_| {}))
    }
    fn of(app: &AppHandle, token: u64) -> Report {
        let app = app.clone();
        Report(Arc::new(move |c| {
            app.state::<AppState>().youzi.assistants.pub2md.update(token, |p| match c {
                Change::Step(s) => p.step = s,
                Change::Counts { chunks, done, worker, supervisor } => (p.chunks, p.done, p.worker_requests, p.supervisor_requests) = (chunks, done, worker, supervisor),
                Change::Models(m) => p.models = Some(m),
            })
        }))
    }
    fn step(&self, s: &str) {
        (self.0)(Change::Step(s.to_string()));
    }
    fn counts(&self, job: &Job) {
        let done = job.chunks.iter().filter(|c| finished(job, c)).count();
        (self.0)(Change::Counts { chunks: job.chunks.len(), done, worker: job.worker_requests, supervisor: job.supervisor_requests });
    }
}

// ---------- a run ----------

/// The document's folder and job (new, or the saved one for 继续).
fn prepare(st: &AppState, settings: &Settings, what: &Waiting) -> Result<(PathBuf, Job), String> {
    match what {
        Waiting::New(paths) => {
            let name = source::name_of(paths);
            let fingerprint = source::fingerprint(paths)?;
            let folder = unique_dir(&super::out_dir(settings), &name);
            std::fs::create_dir_all(work_dir(&folder)).map_err(|e| format!("没能在输出文件夹里建文件夹：{e}"))?;
            let kind = source::kind_of(paths);
            let mut job = Job {
                name: name.clone(),
                sources: paths.iter().map(|p| p.display().to_string()).collect(),
                kind: Some(kind),
                fingerprint: fingerprint.clone(),
                // a text file is only translated
                steps: if kind == Kind::Text { Steps::Translate } else { settings.steps },
                md: settings.md,
                english_only: settings.english_only,
                lang: settings.lang,
                style: settings.style.clone(),
                domains: settings.domains.clone(),
                prompt: settings.prompt.clone(),
                web: settings.web,
                refine: settings.refine,
                skip: settings.skip.clone(),
                formats: settings.formats.clone(),
                started: clock("%Y-%m-%d %H:%M"),
                ..Default::default()
            };
            event(&mut job, format!("开始：{}", paths.iter().map(|p| p.file_name().and_then(|n| n.to_str()).unwrap_or("")).collect::<Vec<_>>().join("、")));
            save(&folder, &job)?;
            let at = job.started.clone();
            st.youzi.with_db(|c| set_recent(c, &folder.display().to_string(), |r| (r.name, r.at, r.state, r.message, r.fingerprint) = (name, at, "running".into(), None, fingerprint)))?;
            Ok((folder, job))
        }
        Waiting::Resume(folder) => {
            let mut job = load_job(folder)?;
            event(&mut job, "继续");
            save(folder, &job)?;
            st.youzi.with_db(|c| set_recent(c, &folder.display().to_string(), |r| (r.state, r.message) = ("running".into(), None)))?;
            Ok((folder.clone(), job))
        }
    }
}

pub async fn run(app: &AppHandle, token: u64, what: Waiting, cancel: Cancel) {
    let st = app.state::<AppState>();
    let report = Report::of(app, token);
    let settings = st.youzi.with_db(|c| Ok(super::load(c).settings)).unwrap_or_default();
    let (folder, mut job) = match prepare(&st, &settings, &what) {
        Ok(x) => x,
        Err(e) => {
            report.step(&format!("没能开始：{e}"));
            tokio::time::sleep(Duration::from_secs(4)).await;
            return;
        }
    };
    let (name, before) = (job.name.clone(), job.elapsed);
    st.youzi.assistants.pub2md.update(token, |p| (p.folder, p.name, p.before) = (folder.display().to_string(), name, before));
    report.counts(&job);
    let started = Instant::now();
    let result = steps(app, &report, &folder, &mut job, &settings, &cancel).await;
    job.elapsed += started.elapsed().as_secs();
    finish(&st, &folder, &mut job, result);
}

/// After 停止: the saved job gets the time and a line, the log what's done.
pub fn stopped(app: &AppHandle, folder: &Path, elapsed: u64) {
    let st = app.state::<AppState>();
    if let Ok(mut job) = load_job(folder) {
        job.elapsed = elapsed.max(job.elapsed);
        event(&mut job, "停止");
        let _ = save(folder, &job);
        let _ = std::fs::write(folder.join(LOG), log(&job, "停下了，点「继续」从停下的地方接着做"));
    }
    let _ = st.youzi.with_db(|c| set_recent(c, &folder.display().to_string(), |r| (r.state, r.message) = ("stopped".into(), Some("已停止".into()))));
}

fn finish(st: &AppState, folder: &Path, job: &mut Job, result: Result<Vec<String>, String>) {
    let key = folder.display().to_string();
    match result {
        Ok(mut outputs) => {
            event(job, "完成");
            let _ = std::fs::write(folder.join(LOG), log(job, "完成"));
            outputs.push(LOG.into());
            let _ = std::fs::remove_dir_all(work_dir(folder));
            let _ = st.youzi.with_db(|c| set_recent(c, &key, |r| (r.state, r.message, r.outputs) = ("done".into(), None, outputs)));
        }
        // the spend rule stopped it before the upload: it waits for 「上传」
        Err(e) if job.confirm.is_some() => {
            let _ = save(folder, job);
            let _ = std::fs::write(folder.join(LOG), log(job, &format!("停在上传前：{e}")));
            let _ = st.youzi.with_db(|c| set_recent(c, &key, |r| (r.state, r.message) = ("confirm".into(), Some(e))));
        }
        Err(e) => {
            event(job, format!("出错停下：{e}"));
            let _ = save(folder, job);
            let _ = std::fs::write(folder.join(LOG), log(job, &format!("出错停下：{e}。点「继续」从停下的地方接着做")));
            let _ = st.youzi.with_db(|c| set_recent(c, &key, |r| (r.state, r.message) = ("failed".into(), Some(e))));
        }
    }
}

async fn steps(app: &AppHandle, report: &Report, folder: &Path, job: &mut Job, settings: &Settings, cancel: &Cancel) -> Result<Vec<String>, String> {
    let st = app.state::<AppState>();
    let text_input = job.kind == Some(Kind::Text);
    if !job.extracted {
        if text_input {
            take_text(folder, job)?;
        } else {
            let earlier = earlier(&st, &job.fingerprint, folder);
            extract(report, folder, job, Extraction { mathpix: Mathpix::of(&st)?, earlier, cancel: cancel.clone() }).await?;
            let key = folder.display().to_string();
            st.youzi.with_db(|c| set_recent(c, &key, |r| (r.extracted, r.images) = (job.extracted_on.clone(), job.images.clone())))?;
        }
    }
    let mut outputs = vec![];
    if !text_input {
        outputs.push(ORIGINAL.to_string());
        if folder.join(ASSETS).is_dir() {
            outputs.push(ASSETS.into());
        }
        outputs.push(RAW_ZIP.into());
    }
    if job.steps == Steps::Extract {
        outputs.extend(another_format(&st, report, folder, job, &[ORIGINAL.to_string()], cancel).await);
        return Ok(outputs);
    }
    report.step("准备模型…");
    let worker = schedule::route(&st.youzi, settings.worker.as_deref())?;
    let sup = schedule::route(&st.youzi, settings.supervisor.as_deref())?;
    // the backup: a cloud profile with its key (none when it's gone or has no key)
    let p = &st.youzi;
    let backup = crate::youzi::profiles::id_of(&settings.backup).and_then(|id| p.with_db(|c| crate::youzi::profiles::get(c, id)).ok().flatten()).filter(|x| x.cloud_id().is_some()).and_then(|x| p.route_of(&x, true).ok());
    let spare = backup.as_ref().map_or(String::new(), |b| format!("　备用：{}", b.name));
    job.models = format!("Worker：{}（{}）　Supervisor：{}（{}）{spare}", worker.name, worker.level.name(), sup.name, sup.level.name());
    (report.0)(Change::Models(job.models.clone()));
    if job.rendered == 0 && !matches!(job.kind, Some(Kind::Word) | Some(Kind::Text)) {
        report.step("画原页图…");
        match render(report, folder, job, cancel).await {
            Ok(n) => {
                job.rendered = n;
                event(job, format!("画了 {n} 页原页图"));
            }
            Err(e) => event(job, format!("没有原页图：{e}")),
        }
        save(folder, job)?;
    }
    let text = std::fs::read_to_string(original(folder, job)).map_err(|_| "找不到原文".to_string())?;
    let (blocks, _) = mmd::blocks(&text);
    if blocks.is_empty() {
        return Err("没有识别出文字".into());
    }
    let blocks = Arc::new(blocks);
    let (wl, sl) = (worker.level.clone(), sup.level.clone());
    let parts = p.with_db(|c| Ok(prompts::Parts::read(c))).unwrap_or_default();
    let models = Models { worker, sup, wl, sl, parallel: settings.parallel as usize, backup, parts };
    // the term list starts now, beside the cut and 整理
    let mut set = JoinSet::new();
    if needs_terms(job) && job.terms.is_none() {
        let tavily = st.youzi.keys.read(skills::web::ACCOUNT).ok();
        let lookup = search::lookup(job.web, &models.sup, tavily);
        set.spawn(terms_task(job, &text, &models, lookup));
        job.supervisor_requests += 1;
        event(job, "开始定术语表");
    }
    if !job.planned {
        plan(report, folder, job, &blocks, &models).await?;
    }
    work(report, folder, job, &blocks, &models, set).await?;
    if job.steps == Steps::Translate && !job.read_through {
        read_through(report, folder, job, &models).await?;
    }
    let mut written = assemble(folder, job)?;
    let results: Vec<String> = written.iter().filter(|f| *f != TERMS_FILE && (f.ends_with(".mmd") || f.ends_with(".md"))).cloned().collect();
    written.extend(another_format(&st, report, folder, job, &results, cancel).await);
    written.extend(outputs);
    Ok(written)
}

/// 另存为, with the keys (none needed in the mock).
async fn another_format(st: &AppState, report: &Report, folder: &Path, job: &mut Job, files: &[String], cancel: &Cancel) -> Vec<String> {
    if job.formats.is_empty() || job.converted {
        return vec![];
    }
    let Ok(m) = Mathpix::of(st) else {
        job.convert_notes.push("没有 Mathpix 的 Key，没能另存".into());
        job.converted = true;
        return vec![];
    };
    let made = convert(report, folder, job, &m, files, cancel).await;
    let _ = save(folder, job);
    made
}

/// Where the document's text is: 原文.mmd, or a text file's copy.
fn original(folder: &Path, job: &Job) -> PathBuf {
    if job.kind == Some(Kind::Text) { work_dir(folder).join("source.md") } else { folder.join(ORIGINAL) }
}

/// A text file, taken as it is.
pub fn take_text(folder: &Path, job: &mut Job) -> Result<(), String> {
    let src = job.sources.first().ok_or("没有文件")?;
    let text = std::fs::read_to_string(src).map_err(|_| "读不了这个文本文件（要 UTF-8 的 MD、MMD 或 TXT）".to_string())?;
    if text.trim().is_empty() {
        return Err("这个文件是空的".into());
    }
    std::fs::write(work_dir(folder).join("source.md"), &text).map_err(|e| format!("没能写中间结果：{e}"))?;
    job.pages = 1;
    job.extracted = true;
    event(job, "读了文本文件");
    save(folder, job)
}

#[cfg(test)]
pub(crate) mod tests;
