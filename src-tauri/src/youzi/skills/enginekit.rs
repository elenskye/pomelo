//! 引擎工具 (agent-engine ≥ `MIN_VERSION`, Pith `decisions/0053`): 柚子's tools from the installed `engine` command (agent-engine, engine-core's
//! runtime), not built into Pomelo: the first reply that offers them (or the 手册) reads `engine tools`, so a
//! reinstalled `engine` brings new tools without changing Pomelo. A list that was read is kept until Pomelo quits (new
//! tools show after a restart); one that wasn't is read again after `RETRY`. Each engine's tools go with the 手册 skill for that kind of file
//! (`skill_of`): pdf → PDF 工具箱 (general-pdf-toolkit, 1.2.0), word → Word 工具箱, txt → 文本工具箱, excel → Excel 工具箱,
//! web → 联网搜索; ppt → PPT · 文本, image and audio → 图片 · 录音 (no skill of their own), a new engine → 读文件. They are offered when their skill is (its switch, its keys).
//! - The engine's switches decide what's in the catalog (`caller: "pomelo"` on lists and calls; the engine turns
//!   Pomelo's PDF, txt_edit, image_prep, image_render_svg, audio_prep and some Word write tools off until the user turns
//!   them on in Pith 设置 › 引擎工具). What Pomelo never takes from the list, whatever the switches say: `taken`.
//!   Every write tool (`effects.writes == new_bytes`) lands through the reply's card (drafts.rs), decided by the
//!   list's own facts: `revises` (changes that file; none: a new file), `result_schema.items`, `confirm`. Word's
//!   author defaults to 「柚子」 where it signs changes, and drafts.rs uses that name when writing. The paid ones
//!   (Mathpix, Tavily, 云端转写) only in the real app (mock mode has no simulated service here; web_tavily it makes up:
//!   web.rs), Mathpix only with its keys (Pub2MD's), Tavily's with 联网搜索's key, 云端转写 with 设置's Aliyun or OpenAI
//!   key (transcribe.rs), and only while the month's bill allows.
//! - Borrowing this Mac's Office or Keynote (`BORROWS`, and `recalc` on any tool) only in the real app: mock mode (the dev
//!   app, tests, a `POMELO_DATA_DIR` build) never opens them. excel_pages', word_pages', ppt_pages' and image_crop's images are like
//!   pdf_render's: a cloud model's only, counted with the reply's others.
//! - Files (`Allowed`): only the question's attachments (their stored copies; a table Excel 工具箱 may change: the
//!   original, as it is now) and the 知识库's files (read in place); the model names one by its file name or the path
//!   查知识库 view=files lists (`resolve`), Pomelo hands the engine the real path and lets it read only those (`read`).
//!   Which arguments name a file is the list's own `files` (`ToolSpec::file_args`), never a list of names here.
//!   A file this reply already proposed changes to is read as the card leaves it (drafts.rs `Draft::over`).
//! - Page images go to a cloud model, counted with the reply's others (chat.rs `MAX_IMAGES`); the mock model gets
//!   pdf_read without images and no pdf_render. pdf_read recognizes scanned pages (`ocr` on by default).
//! - What a pdf_* tool reads is numbered as sources with the PDF place (cite.rs `pdf`: physical page, label, pdf_find's
//!   boxes). Long text the engine put in a text attachment comes inline as far as the budget goes.
//! - Paid calls: the engine's spend rule (engine-core `spend`) decides when to ask: the call comes back as a quote,
//!   chat.rs asks with a 问我 card and calls again with yes (no sends nothing). 云端转写 is quoted first and asked about
//!   whatever it costs (transcribe.rs; `call_within` turns it down without a cap). Real uploads go into the engine's
//!   ledger shared by every app, as 「Pomelo」 (the tests' real Mathpix as 「Pomelo（测试）」).
//! - A call stops with the reply (停止: `stopped`) and after `CALL_TIMEOUT`. One that isn't done says how to go on
//!   (`next`: a long recording's transcription, pages not read yet): that goes to the model whole, whatever else is cut
//!   to fit (`answer`).
//! - A transcription's .vtt is neither kept nor shown (the user's choice): the engine keeps the transcript, audio_read and audio_find
//!   read it.
//! - `engine` not installed / too old / its list unreadable: no engine tools (`Catalog::problem`, shown in the 手册
//!   on PDF 工具箱), and 读文件 / 查知识库 read PDFs from their stored text again (`pdf_hint`). Sentences for the model
//!   name an engine tool only when the list has it.

use crate::youzi::cite::Sources;
use crate::youzi::data::{clip, Answer};
use crate::youzi::knowledge::{self, KbRef};
use crate::youzi::provider::Image;
use crate::youzi::Mode;
use engine_core::call::{Quote, ToolError, Zeroizing};
use engine_core::overrides::{self, Override, Overrides};
use engine_core::runtime::{Called, Context, Done, Engine, Manifest, Options, Quoted};
use engine_core::tool::{Confirm, Cost, ToolSpec, Writes};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const MATHPIX: [&str; 2] = ["pdf_mathpix_quote", "pdf_mathpix"];
/// The tools that borrow this Mac's Office or Keynote (only in the real app).
pub const BORROWS: [&str; 5] = ["excel_calc", "excel_pages", "word_pages", "word_update", "ppt_pages"];
/// 云端转写: by the second, at one of two services; asked about each time it costs anything (transcribe.rs).
pub const CLOUD_TRANSCRIPTION: &str = "audio_transcribe_cloud";
/// The paid services Pomelo has keys, a bill and a label for (`Cost::Metered`'s `service`).
const MATHPIX_SERVICE: &str = "Mathpix";
const TAVILY_SERVICE: &str = "tavily";
/// 云端转写's (also the engine's names for their keys). Only that tool's: another one billed there has nothing here that
/// asks first.
pub const BAILIAN: &str = "bailian";
pub const OPENAI: &str = "openai";
/// What a transcription hands back besides its text (`answer` leaves it out).
const SUBTITLES: &str = "text/vtt";
/// The tools that hand back images to look at (a cloud model's only).
const PAGES: [&str; 4] = ["excel_pages", "word_pages", "ppt_pages", "image_crop"];
/// Tools that work without an input file.
const FROM_NOTHING: [&str; 4] = ["excel_create", "word_create", "ppt_create", "ppt_template_info"];
/// Who Word's revisions and comments are by.
pub const AUTHOR: &str = "柚子";
/// The account names of the Mathpix keys in the keychain (filled in on Pub2MD's page, used by both).
pub const ID_ACCOUNT: &str = "mathpix-id";
pub const KEY_ACCOUNT: &str = "mathpix-key";
/// The lowest `engine` this Pomelo works with.
pub const MIN_VERSION: &str = "1.7.0";
/// A page's text attachment inlined at most (characters).
const INLINE_CHARS: usize = 6000;
/// A list that couldn't be read is read again after this long.
const RETRY: Duration = Duration::from_secs(10);
/// One call runs at most this long (then it is stopped like 停止 does): a stuck `engine` can't hold the reply forever.
const CALL_TIMEOUT: Duration = Duration::from_secs(600);
/// The name the tests' real Mathpix goes into the shared ledger with (chat.rs `real_pdf_toolkit`).
#[cfg(test)]
pub const TEST_APP: &str = "Pomelo（测试）";

/// The engine tools of this run of Pomelo.
#[derive(Debug, Default)]
pub struct Catalog {
    pub engine: Option<Engine>,
    /// `engine`'s version.
    #[cfg_attr(not(test), allow(dead_code))]
    pub version: Option<String>,
    /// (engine, spec with Pomelo's overrides), in the list's order
    pub tools: Vec<(String, ToolSpec)>,
    /// Handed to the engine with each call (pdf_read's defaults).
    pub overrides: Overrides,
    /// Why there are none (a few words: the 手册 shows it).
    pub problem: Option<String>,
}

impl Catalog {
    fn unavailable(problem: impl Into<String>) -> Catalog {
        Catalog { problem: Some(problem.into()), ..Catalog::default() }
    }

    pub fn from_manifest(engine: Option<Engine>, manifest: &Manifest) -> Result<Catalog, String> {
        let raw: Vec<ToolSpec> = manifest.tools.iter().map(|t| t.spec.clone()).filter(taken).collect();
        let mut o = Overrides::new();
        // pdf_read's default, when the list has the tool (an override for a tool that isn't there spoils the whole list)
        if manifest.get("pdf_read").is_some_and(|t| t.spec.effects.writes == Writes::None) {
            o.insert("pdf_read".into(), Override { defaults: json!({ "ocr": true }).as_object().cloned(), ..Override::default() });
        }
        // Word's revisions and comments: 柚子's
        for t in &manifest.tools {
            if t.engine == "word" && lands(&t.spec) && t.spec.params["properties"].get("author").is_some() {
                o.insert(t.spec.name.clone(), Override { defaults: json!({ "author": AUTHOR }).as_object().cloned(), ..Override::default() });
            }
        }
        // the engine changed a tool so that Pomelo's override no longer fits it: only that override goes, the tools stay
        if overrides::apply(&raw, &o).is_err() {
            o.retain(|name, change| overrides::apply(&raw, &Overrides::from([(name.clone(), change.clone())])).is_ok());
        }
        let specs = overrides::apply(&raw, &o).map_err(|e| format!("Pomelo 对引擎工具的覆盖和清单对不上：{e:?}"))?;
        let tools = specs.into_iter().filter_map(|s| Some((manifest.get(&s.name)?.engine.clone(), s))).collect();
        Ok(Catalog { engine, version: Some(manifest.version.clone()), tools, overrides: o, problem: None })
    }

    pub fn get(&self, name: &str) -> Option<&(String, ToolSpec)> {
        self.tools.iter().find(|(_, s)| s.name == name)
    }

    pub fn has(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    /// A write tool whose new file drafts.rs lands (into the reply's card).
    pub fn lands(&self, name: &str) -> bool {
        self.get(name).is_some_and(|(_, s)| lands(s))
    }

    /// The parameter naming the file a write tool changes (`revises`); None: it makes a new file (or doesn't write).
    pub fn revises(&self, name: &str) -> Option<&str> {
        self.get(name).filter(|(_, s)| lands(s)).and_then(|(_, s)| s.revises.as_deref())
    }

    /// A write tool that makes a new file (no `revises`): saved onto the Desktop or a folder allowed.
    pub fn makes_new(&self, name: &str) -> bool {
        self.lands(name) && self.revises(name).is_none()
    }

    /// A tool that makes a new file, asked only for the rest of its list (`after`: word_compare's changes): a read, no
    /// file comes back.
    pub fn continues(&self, name: &str, args: &Value) -> bool {
        self.makes_new(name) && !args["after"].is_null()
    }

    /// The list says to ask the user every time (`confirm: always`): its change never lands without a click.
    pub fn always_asks(&self, name: &str) -> bool {
        self.get(name).is_some_and(|(_, s)| matches!(s.confirm, Confirm::Always))
    }

    /// Its result lists the changes (`result_schema.items`): the card shows those; else drafts.rs makes them.
    pub fn itemized(&self, name: &str) -> bool {
        self.get(name).is_some_and(|(_, s)| s.result_schema["properties"].get("items").is_some())
    }

    /// The engine a tool is in (pdf, word, txt, excel, web).
    pub fn engine_of(&self, name: &str) -> Option<&str> {
        self.get(name).map(|(e, _)| e.as_str())
    }
}

/// What Pomelo takes from the list: nothing paid whose service it doesn't know (no key for it, nothing to bill it as).
fn taken(spec: &ToolSpec) -> bool {
    // Report comparisons belong to another app.
    !matches!(spec.name.as_str(), "ppt_readback" | "word_readback") && match &spec.cost {
        Cost::Metered { service, .. } if spec.name == CLOUD_TRANSCRIPTION => [BAILIAN, OPENAI].contains(&service.as_str()),
        Cost::Metered { service, .. } => [MATHPIX_SERVICE, TAVILY_SERVICE].contains(&service.as_str()),
        // (云端转写 without a price: nothing to ask with)
        _ => spec.name != CLOUD_TRANSCRIPTION,
    }
}

/// A write tool hands back the new file's bytes (`new_bytes`), which Pomelo puts into the reply's card (drafts.rs).
fn lands(spec: &ToolSpec) -> bool {
    spec.effects.writes == Writes::NewBytes
}

/// Finds `engine`, checks its version, reads its list.
fn load(engine: Option<Engine>, mode: Mode) -> Catalog {
    let Some(engine) = engine else {
        return Catalog::unavailable("没装 engine");
    };
    let read = || -> Result<Catalog, String> {
        // (a stuck `engine` comes back as an error after 15 s: engine-core's runtime ends it)
        let (version, _) = engine.version()?;
        if !engine_core::runtime::at_least(&version, MIN_VERSION) {
            return Err(format!("engine {version} 太旧"));
        }
        let context = Context { caller: Some("pomelo".into()), ledger: app_and_ledger(mode).1, ..Default::default() };
        Catalog::from_manifest(Some(engine.clone()), &engine.manifest(&context)?)
    };
    read().unwrap_or_else(Catalog::unavailable)
}

/// The list as last read, and when.
static CATALOG: Mutex<Option<(Arc<Catalog>, Instant)>> = Mutex::new(None);

/// This run's engine tools: read the first time they're needed (slow, it starts `engine`: never on the main thread)
/// and kept for the run; a list that couldn't be read (not installed, too old, stuck) is read again after `RETRY`, so
/// an `engine` installed meanwhile is there for the next question. Tests: engine-pdf's own list (built in), whatever
/// is installed; the tests that really call the engine use `installed_for_tests`.
pub fn catalog() -> Arc<Catalog> {
    #[cfg(test)]
    if let Some(c) = COLD.with_borrow(Clone::clone) {
        return c;
    }
    static READING: Mutex<()> = Mutex::new(());
    let usable = || CATALOG.lock().unwrap_or_else(|e| e.into_inner()).as_ref().filter(|(c, at)| c.problem.is_none() || at.elapsed() < RETRY).map(|(c, _)| c.clone());
    if let Some(c) = usable() {
        return c;
    }
    // one reads at a time (the list's own lock stays free for `known`); who waited takes what that one read
    let _one = READING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = usable() {
        return c;
    }
    #[cfg(test)]
    let c = Arc::new(built_in());
    #[cfg(not(test))]
    let c = Arc::new(load(Engine::find(), super::super::mode(std::env::var_os(crate::paths::DATA_DIR_ENV).is_some())));
    *CATALOG.lock().unwrap_or_else(|e| e.into_inner()) = Some((c.clone(), Instant::now()));
    c
}

/// The list as last read, without reading it (where nothing may wait for `engine`: commands on the main thread, a
/// reply's calls after its tools were put together). None was read yet: an empty one.
pub fn known() -> Arc<Catalog> {
    #[cfg(test)]
    return if COLD.with_borrow(Option::is_some) { Default::default() } else { catalog() };
    #[cfg(not(test))]
    CATALOG.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(c, _)| c.clone()).unwrap_or_default()
}

// A test's app just started: what `catalog` finds when it reads (`known` has nothing yet).
#[cfg(test)]
thread_local!(pub static COLD: std::cell::RefCell<Option<Arc<Catalog>>> = const { std::cell::RefCell::new(None) });

/// Tests: the engine crates' own lists as pinned (`built_in_manifest`), the same tools as the installed `engine` of that version.
#[cfg(test)]
fn built_in() -> Catalog {
    Catalog::from_manifest(None, &built_in_manifest()).expect("the engine crates' own lists")
}

#[cfg(test)]
pub fn built_in_manifest() -> Manifest {
    use engine_core::runtime::RemoteSpec;
    let remote = |engine: &str, specs: Vec<ToolSpec>| specs.into_iter().map(|spec| RemoteSpec { spec, engine: engine.into() }).collect::<Vec<_>>();
    let kit = engine_pdf::tools::toolkit_with_mathpix(engine_pdf::mathpix::Options::default());
    // The installed `engine`'s order: pdf, web, word, txt, excel, ppt, image, audio.
    let mut tools = remote("pdf", kit.manifest().to_vec());
    tools.extend(remote("web", engine_web::tools::manifest()));
    tools.extend(remote("word", engine_word::tools::manifest()));
    tools.extend(remote("txt", engine_txt::tools::manifest()));
    tools.extend(remote("excel", engine_excel::tools::manifest()));
    tools.extend(remote("ppt", engine_ppt::tools::manifest()));
    tools.extend(remote("image", engine_image::tools::manifest()));
    tools.extend(remote("audio", engine_audio::tools::manifest()));
    Manifest { version: engine_core::VERSION.into(), features: Default::default(), tools, skipped: vec![] }
}

/// The installed engine's list for the tests that propose into a card.
#[cfg(test)]
pub fn carding_for_tests() -> Option<Catalog> {
    let c = installed_for_tests()?;
    let missing: Vec<&str> = TEST_ON.iter().chain(&["excel_edit", "word_edit"]).copied().filter(|name| if matches!(*name, "ppt_template_info" | "ppt_pages") { !c.has(name) } else { !c.lands(name) }).collect();
    assert!(missing.is_empty(), "装着的 engine 清单里没有这些工具（开关文件没生效？）：{missing:?}");
    Some(c)
}

/// Tools enabled in the tests' own ledger folder (`test_ledger`), never the user's.
#[cfg(test)]
const TEST_ON: [&str; 22] = ["ppt_template_info", "ppt_create", "ppt_edit", "ppt_object", "ppt_chart", "ppt_pages", "pdf_edit", "pdf_redact", "pdf_searchable", "pdf_compose_images", "pdf_assemble", "pdf_split", "txt_edit", "word_format", "word_style", "word_math_edit", "word_clean", "word_compare", "word_note", "image_prep", "image_render_svg", "audio_prep"];

/// The tests' ledger folder (the engine's switches, ledger and call log under it, §14.5): `TEST_ON` switched on for
/// Pomelo, as `engine callers set` would write it.
#[cfg(test)]
fn test_ledger() -> String {
    static DIR: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("pomelo-test-{}-engine", std::process::id()));
        std::fs::create_dir_all(dir.join("engine")).expect("the tests' ledger folder");
        let on: serde_json::Map<String, Value> = TEST_ON.iter().map(|n| (n.to_string(), json!(true))).collect();
        std::fs::write(dir.join("engine/callers.json"), json!({ "version": 1, "callers": { "pomelo": on } }).to_string()).expect("the tests' switches");
        dir.display().to_string()
    })
    .clone()
}

/// `POMELO_SKIP_ENGINE_TESTS` is set: the tests that need the installed `engine` pass without running.
#[cfg(test)]
pub fn skip_engine_tests() -> bool {
    std::env::var_os("POMELO_SKIP_ENGINE_TESTS").is_some()
}

/// The installed `engine`'s list, for the tests that really call it. They fail when it isn't installed or is older
/// than the engine-core built in here (agent-engine's `scripts/install.sh` installs it); None (the test returns at
/// once) only with `POMELO_SKIP_ENGINE_TESTS`.
#[cfg(test)]
pub fn installed_for_tests() -> Option<Catalog> {
    if skip_engine_tests() {
        eprintln!("skipped: POMELO_SKIP_ENGINE_TESTS");
        return None;
    }
    const HOW: &str = "装：agent-engine 的 scripts/install.sh；不跑要它的测试：POMELO_SKIP_ENGINE_TESTS=1";
    let c = load(Engine::find(), Mode::Mock);
    if let Some(why) = &c.problem {
        panic!("这个测试要装好的 engine：{why}。{HOW}");
    }
    let version = c.version.clone().unwrap_or_default();
    assert!(engine_core::runtime::at_least(&version, engine_core::VERSION), "装着的 engine 是 {version}，比编进来的 engine-core {} 旧。{HOW}", engine_core::VERSION);
    Some(c)
}

pub fn is_tool(name: &str) -> bool {
    known().has(name)
}

/// The PDF 工具箱's tools 读文件 and 查知识库 point at for a PDF, as far as this list has them. None: it can't read one
/// (no pdf_read), so they read PDFs themselves, from the stored text.
pub fn pdf_hint(cat: &Catalog) -> Option<String> {
    if !cat.has("pdf_read") {
        return None;
    }
    let tools: Vec<&str> = [("pdf_read", "pdf_read 按页读"), ("pdf_find", "pdf_find 按字找"), ("pdf_outline", "pdf_outline 看目录"), ("pdf_render", "pdf_render 看某一页")].into_iter().filter(|(n, _)| cat.has(n)).map(|(_, t)| t).collect();
    Some(format!("PDF 用 PDF 工具箱读：{}（file 写同一个文件名或路径）", tools.join("、")))
}

/// Why the PDF 工具箱 has nothing to read with, in a few words (the 手册 shows it). None: it has, or the list wasn't
/// read yet.
pub fn pdf_problem() -> Option<String> {
    let c = CATALOG.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(c, _)| c.clone())?;
    problem_of(&c)
}

/// What the 手册 says under Excel 工具箱 (`engine` "excel") or Word 工具箱 ("word"): no `engine` (or nothing to read
/// with), or one too old to change a file.
pub fn write_problem(engine: &str) -> Option<String> {
    let c = CATALOG.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(c, _)| c.clone())?;
    write_problem_of(&c, engine)
}

fn write_problem_of(cat: &Catalog, engine: &str) -> Option<String> {
    let (read, edit) = (format!("{engine}_read"), format!("{engine}_edit"));
    if !cat.has(&read) {
        return Some(cat.problem.as_deref().map_or_else(|| format!("engine 里没有 {read}"), |p| clip(p, 40)));
    }
    (!cat.has(&edit)).then(|| "只能读：改要新的 engine".to_string())
}

fn problem_of(cat: &Catalog) -> Option<String> {
    if cat.has("pdf_read") {
        return None;
    }
    Some(cat.problem.as_deref().map_or_else(|| "engine 里没有 pdf_read".to_string(), |p| clip(p, 40)))
}

/// The 手册 skill an engine's tools go with.
pub fn skill_of(name: &str) -> &'static str {
    use super::{EXCEL, FILES, MEDIA, PDF, SLIDES, TEXT, WEB, WORD};
    match known().get(name).map(|(e, _)| e.as_str()) {
        Some("pdf") => PDF,
        Some("word") => WORD,
        Some("txt") => TEXT,
        Some("excel") => EXCEL,
        Some("web") => WEB,
        Some("ppt") => SLIDES,
        Some("image" | "audio") => MEDIA,
        _ => FILES,
    }
}

/// A tool that changes a file, whether or not Pomelo can handle its output.
pub fn writes(name: &str) -> bool {
    known().get(name).is_some_and(|(_, s)| s.effects.writes != Writes::None)
}

/// Who a paid call is paid to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paid {
    Mathpix,
    Tavily,
    /// 云端转写: 百炼 or OpenAI, by the call's arguments (transcribe.rs `route`).
    Transcription,
}

/// The service a tool costs money at; None: it is free (one at any other service isn't in the list, `taken`).
pub fn paid(name: &str) -> Option<Paid> {
    match known().get(name).map(|(_, s)| &s.cost) {
        Some(Cost::Metered { service, .. }) if service == MATHPIX_SERVICE => Some(Paid::Mathpix),
        Some(Cost::Metered { service, .. }) if service == TAVILY_SERVICE => Some(Paid::Tavily),
        Some(Cost::Metered { .. }) if name == CLOUD_TRANSCRIPTION => Some(Paid::Transcription),
        _ => None,
    }
}

/// A tool that costs money (Mathpix, Tavily, 云端转写).
pub fn metered(name: &str) -> bool {
    paid(name).is_some()
}

/// The definitions of the engine tools that go with these skills. This is where a reply reads the list (`catalog`).
pub fn definitions(skill_keys: &[&str]) -> Vec<Value> {
    let specs: Vec<ToolSpec> = catalog().tools.iter().filter(|(_, s)| skill_keys.contains(&skill_of(&s.name))).map(|(_, s)| s.clone()).collect();
    engine_core::overrides::to_openai(&specs)
}

/// What a reply may be given of them.
#[derive(Debug, Clone, Copy)]
pub struct Offer {
    /// The real app: may borrow this Mac's Excel.
    pub real: bool,
    /// A cloud model: may look at page images.
    pub cloud: bool,
    /// May propose changes to files (not Worker).
    pub writes: bool,
    /// Has a table to read or change (`skills::Ctx::tables`): else Excel 工具箱 only makes a new one (excel_create).
    pub tables: bool,
    /// Has a Word document to read or change (`skills::Ctx::docs`): else Word 工具箱 only makes a new one (word_create).
    pub docs: bool,
    /// A deck is available for reading or editing.
    pub slides: bool,
    /// Has a picture among them: else none of its image_* tools.
    pub images: bool,
    /// Recordings and videos allow transcription and clipping.
    pub audio: bool,
    pub subtitles: bool,
}

/// `definitions` for this reply: mock mode without what borrows Office or Keynote (`BORROWS`, `recalc`), a model that can't
/// see images without page images, a scene that may not propose without the write tools, no table without Excel's but
/// excel_create, no document without Word's but word_create, and media tools according to the available inputs.
pub fn offered(skill_keys: &[&str], o: Offer) -> Vec<Value> {
    let mut defs = definitions(skill_keys);
    defs.retain(|d| {
        let n = d["function"]["name"].as_str().unwrap_or("");
        let engine = known().get(n).map(|(e, _)| e.clone()).unwrap_or_default();
        (o.real || !BORROWS.contains(&n)) && (o.cloud || !PAGES.contains(&n)) && (o.writes || !writes(n)) && match engine.as_str() {
            "excel" => o.tables || FROM_NOTHING.contains(&n),
            "word" => o.docs || FROM_NOTHING.contains(&n),
            "ppt" => o.slides || FROM_NOTHING.contains(&n),
            "image" => o.images,
            "audio" => o.audio || (o.subtitles && matches!(n, "audio_info" | "audio_read" | "audio_find")),
            _ => true,
        }
    });
    if !o.real {
        for d in &mut defs {
            if let Some(p) = d["function"]["parameters"]["properties"].as_object_mut() {
                p.remove("recalc");
            }
        }
    }
    // a new file goes onto the Desktop; Pomelo's own `folder` (chat.rs takes it off before the engine sees the call)
    let cat = known();
    for d in defs.iter_mut().filter(|d| cat.makes_new(d["function"]["name"].as_str().unwrap_or(""))) {
        if let Some(p) = d["function"]["parameters"]["properties"].as_object_mut() {
            p.insert("folder".into(), serde_json::json!({ "type": "string", "description": FOLDER }));
        }
    }
    // Keep the two large schemas within the deferred budget, including folder.
    for d in &mut defs {
        match d["function"]["name"].as_str() {
            Some("ppt_create") => d["function"]["description"] = json!("按版式逐页生成 .pptx，返回文件和体检结果"),
            Some("ppt_chart") => d["function"]["description"] = json!("增改原生图表，移动和删除用 ppt_object"),
            _ => {}
        }
    }
    defs
}

/// A write tool that makes a new file (Pomelo adds `folder` to it).
pub fn makes_new(name: &str) -> bool {
    known().makes_new(name)
}

/// `Catalog::continues` with the list there is.
pub fn continues(name: &str, args: &Value) -> bool {
    known().continues(name, args)
}
/// `folder`'s description.
pub const FOLDER: &str = "Elen 指定的完整文件夹路径，默认桌面";

/// The ledger and the name Pomelo calls the engine with (`Who`): the real app into the shared ledger as 「Pomelo」;
/// mock mode into its own data folder (`LEDGERS`), never the shared one: the engine keeps a long recording's transcript
/// there, and its default switches hold. Tests: their own ledger folder, with the write tools switched on
/// (`test_ledger`).
pub fn app_and_ledger(mode: Mode) -> Who {
    match mode {
        Mode::Real => ("Pomelo".into(), None),
        #[cfg(not(test))]
        Mode::Mock => ("Pomelo（开发版）".into(), Some(crate::paths::root_at_start().map_or_else(|| "off".into(), |root| root.join(LEDGERS).display().to_string()))),
        #[cfg(test)]
        Mode::Mock => ("Pomelo（开发版）".into(), Some(test_ledger())),
    }
}

/// Mock mode's ledger folder, in its data folder.
const LEDGERS: &str = "ledgers";

/// Mathpix as this run of Pomelo uses it for Pub2MD (built in): real uploads into the shared ledger, or (mock) the
/// simulated service.
pub fn options(mode: Mode, data: &Path) -> engine_pdf::mathpix::Options {
    use engine_pdf::mathpix::{self, spend::Ledger};
    match mode {
        Mode::Real => mathpix::Options { app: "Pomelo".into(), ..mathpix::Options::default() },
        Mode::Mock => mathpix::Options {
            app: "Pomelo（开发版）".into(),
            transport: simulated(),
            ledger: Ledger::At(data.join(LEDGERS)),
            ..mathpix::Options::default()
        },
    }
}

/// The engine's simulated Mathpix, one for the whole run of the app: what was handed to it (Pub2MD's upload) is
/// still there when asked about later (继续 after 停止).
fn simulated() -> std::sync::Arc<dyn engine_pdf::mathpix::Transport> {
    static FAKE: std::sync::OnceLock<std::sync::Arc<engine_pdf::mathpix::FakeTransport>> = std::sync::OnceLock::new();
    FAKE.get_or_init(|| std::sync::Arc::new(engine_pdf::mathpix::FakeTransport::echo())).clone()
}

// ---------- the files it may read ----------

/// A file this question may read: its name for the model, its bytes' place, and where a citation points.
#[derive(Debug, Clone, PartialEq)]
pub struct Allowed {
    /// What the model writes as `file`: an attachment's name, a 知识库 file's listed path (「文件夹/相对路径」).
    pub id: String,
    pub path: PathBuf,
    /// An attachment.
    pub artifact: Option<i64>,
    pub kb: Option<KbRef>,
}

impl Allowed {
    pub fn from_kb(l: knowledge::Listed, dir: &Path) -> Option<Self> {
        let file = l.source.file(&l.path);
        if l.source.kind != "folder" && !(l.source.kind == "file" && (knowledge::is_image(file) || crate::youzi::files::is_subtitles(&super::files::ext_of(file)))) {
            return None;
        }
        let path = l.source.on_disk(dir, &l.path).ok()?;
        Some(Self { id: l.shown, path, artifact: None, kb: Some(KbRef { source: l.source.id, path: l.path, library: l.library }) })
    }

    fn name(&self) -> &str {
        self.id.rsplit('/').next().unwrap_or(&self.id)
    }
    fn detail(&self) -> String {
        match &self.kb {
            Some(k) => format!("知识库 · {}", k.library),
            None => "附件和资料".into(),
        }
    }
}

/// The file the model named: its id, else its file name, else the one id containing it (skills/mod.rs `pick_file`).
pub fn resolve<'a>(all: &'a [Allowed], want: &str) -> Result<&'a Allowed, String> {
    let want = want.trim().trim_start_matches('/');
    if want.is_empty() {
        return Err("file 写文件名（附件），或查知识库 view=files 列出的路径".into());
    }
    match super::pick_file(all, want, |a, w| a.id == w, |a| a.id.as_str()) {
        super::Picked::One(a) => Ok(a),
        super::Picked::Many(many) => Err(format!("有 {} 份文件对得上，file 写完整的路径：{}", many.len(), many.iter().take(8).map(|a| a.id.as_str()).collect::<Vec<_>>().join("、"))),
        _ => Err(format!("这次能读的文件里没有「{}」（附件写文件名；知识库里的用查知识库 view=files 找路径）", clip(want, 60))),
    }
}

/// The keys a call may use: Mathpix's pair, Tavily's, 云端转写's (`BAILIAN` or `OPENAI`, and the key).
#[derive(Clone, Default)]
pub struct Keys {
    pub mathpix: Option<(Zeroizing<String>, Zeroizing<String>)>,
    pub tavily: Option<Zeroizing<String>>,
    pub transcription: Option<(&'static str, Zeroizing<String>)>,
}

/// The model's arguments as this target may run them: a model that can't see images (the mock) reads without images and can't render a page; a
/// cloud model's images are capped at `room`; mock mode (`real` false) never borrows Excel nor fetches a page. Err: what to tell the model
/// instead.
pub fn adjust(name: &str, mut args: Value, cloud: bool, room: usize, real: bool) -> Result<Value, String> {
    // (pdf_read named only when the list has it)
    let read = if known().has("pdf_read") { "用 pdf_read 读" } else { "读" };
    if !real {
        if name == "ppt_pages" {
            return Err("开发版借不了 PowerPoint 或 Keynote".into());
        }
        if BORROWS.contains(&name) && name.starts_with("word_") {
            return Err("开发版借不了这台 Mac 的 Word：用 word_read 读（页数、目录页码请 Elen 在 Word 里看）。".into());
        }
        if BORROWS.contains(&name) {
            return Err("开发版借不了这台 Mac 的 Excel：用 excel_read 读文件里存的值。".into());
        }
        if let Some(o) = args.as_object_mut() {
            o.remove("recalc");
        }
        if name == CLOUD_TRANSCRIPTION {
            return Err("开发版不做云端转写：用 audio_transcribe 在本机转。".into());
        }
        // mock mode never goes online: web_find only in a saved page
        if name == "web_find" && args["file"].as_str().is_none_or(|f| f.trim().is_empty()) {
            return Err("开发版不联网：web_find 只能在存好的网页（file）里找。".into());
        }
    }
    match name {
        "ppt_pages" if !cloud => Err("现在的模型看不了页图".into()),
        "ppt_pages" if room == 0 => Err("这条回答已用完图片额度".into()),
        "excel_pages" if !cloud => Err("现在的模型看不了页图：用 excel_read 读格子。".into()),
        "excel_pages" if room == 0 => Err("这条回答已经看了够多的图片，不能再看了：用 excel_read 读格子。".into()),
        "excel_pages" => {
            let asked = args["limit"].as_u64().unwrap_or(4);
            args["limit"] = json!(asked.clamp(1, room as u64));
            Ok(args)
        }
        // (word_pages hands back at most 5 pages; `answer` takes only as many as there's room for)
        "word_pages" if !cloud => Err("现在的模型看不了页图：用 word_read 读文字。".into()),
        "word_pages" if room == 0 => Err("这条回答已经看了够多的图片，不能再看了：用 word_read 读文字。".into()),
        "image_crop" if !cloud => Err("现在的模型看不了图片：用 image_ocr 取图里的字。".into()),
        "image_crop" if room == 0 => Err("这条回答已经看了够多的图片，不能再看了：用 image_ocr 取图里的字。".into()),
        "pdf_render" if !cloud => Err(format!("现在的模型看不了页图：{read}这一页的文字。")),
        "pdf_render" if room == 0 => Err(format!("这条回答已经看了够多的图片，不能再看了：{read}文字。")),
        "pdf_read" => {
            if !cloud || room == 0 {
                args["images"] = json!(false);
            } else {
                let asked = args["max_images"].as_u64().unwrap_or(room as u64);
                args["max_images"] = json!(asked.min(room as u64));
            }
            Ok(args)
        }
        _ => Ok(args),
    }
}

/// (the name in the ledger, the ledger: None = the one every app shares, "off" = none)
pub type Who = (String, Option<String>);

/// Runs one call through `engine` (slow: off the main thread). The model's file names become the real paths, the only
/// files the engine may read. `yes`: the user said yes to what this call costs (after `Called::Quote`). `stopped`:
/// the reply's 停止 (chat.rs `Shared`), which ends the call too.
pub fn call(name: &str, args: &Value, allowed: &[Allowed], keys: &Keys, mode: Mode, yes: bool, stopped: &AtomicBool) -> Result<Called, String> {
    // (Pub2MD's queue goes on right after a start: nothing has read the list yet)
    call_with(&catalog(), name, args, allowed, keys, app_and_ledger(mode), yes, &|| stopped.load(Ordering::SeqCst))
}

/// `call` with a given list (tests: the installed engine's) and name in the ledger.
#[allow(clippy::too_many_arguments)]
pub fn call_with(cat: &Catalog, name: &str, args: &Value, allowed: &[Allowed], keys: &Keys, who: Who, yes: bool, stopped: &(dyn Fn() -> bool + Sync)) -> Result<Called, String> {
    call_within(cat, name, args, allowed, keys, who, yes, None, stopped)
}

/// `call_with`, not run when it would cost more than `max_usd`. 云端转写 always comes with one (what its card said).
#[allow(clippy::too_many_arguments)]
pub fn call_within(cat: &Catalog, name: &str, args: &Value, allowed: &[Allowed], keys: &Keys, who: Who, yes: bool, max_usd: Option<f64>, stopped: &(dyn Fn() -> bool + Sync)) -> Result<Called, String> {
    if name == CLOUD_TRANSCRIPTION && max_usd.is_none() {
        return Err("云端转写要先报价、问过 Elen".into());
    }
    let (engine, args, context) = ready(cat, name, args, allowed, keys, who)?;
    match engine.call(name, &args, &context, &Options { yes, max_usd, cancelled: Some(stopped), timeout: Some(CALL_TIMEOUT), ..Options::default() })? {
        // ended by the time limit, not by 停止: say so
        Called::Failed(e) if e.kind == "cancelled" && !stopped() => Ok(Called::Failed(late())),
        other => Ok(other),
    }
}

/// What a call would cost: worked out on this Mac, nothing sent.
pub fn quote_with(cat: &Catalog, name: &str, args: &Value, allowed: &[Allowed], keys: &Keys, who: Who, stopped: &(dyn Fn() -> bool + Sync)) -> Result<Quoted, String> {
    let (engine, args, context) = ready(cat, name, args, allowed, keys, who)?;
    match engine.quote(name, &args, &context, &Options { cancelled: Some(stopped), timeout: Some(CALL_TIMEOUT), ..Options::default() })? {
        Quoted::Failed(e) if e.kind == "cancelled" && !stopped() => Ok(Quoted::Failed(late())),
        other => Ok(other),
    }
}

fn late() -> ToolError {
    ToolError::new("timeout", format!("跑了 {} 分钟还没完，停掉了", CALL_TIMEOUT.as_secs() / 60), "把范围缩小（少几页、短一点）再试", false)
}

/// A call as the engine gets it: the real paths in its arguments, and only those files, its own keys and the ledger.
fn ready<'a>(cat: &'a Catalog, name: &str, args: &Value, allowed: &[Allowed], keys: &Keys, who: Who) -> Result<(&'a Engine, Value, Context), String> {
    let engine = cat.engine.as_ref().ok_or_else(|| cat.problem.clone().unwrap_or_else(|| "没有 engine".into()))?;
    let (_, spec) = cat.get(name).ok_or_else(|| format!("引擎里没有 {name}"))?;
    let mut args = args.clone();
    let mut read: Vec<PathBuf> = vec![];
    for (_, at) in spec.file_args(&mut args) {
        let a = resolve(allowed, at.as_str().unwrap_or_default())?;
        if who.1.is_some() && name.starts_with("ppt_") && matches!(super::super::drafts::ext(&a.id).as_str(), "ppt" | "key") {
            return Err("读取 .ppt 和 .key 需要正式版借用 PowerPoint 或 Keynote".into());
        }
        *at = json!(a.path.to_string_lossy());
        read.push(a.path.clone());
    }
    let (app, ledger) = who;
    let mut context = Context { app: Some(app), caller: Some("pomelo".into()), read, ledger, overrides: cat.overrides.clone(), ..Default::default() };
    if let Some((id, key)) = &keys.mathpix {
        context.keys.insert("mathpix_app_id".into(), id.clone());
        context.keys.insert("mathpix_app_key".into(), key.clone());
    }
    if let Some(t) = &keys.tavily {
        context.keys.insert("tavily".into(), t.clone());
    }
    if let Some((service, key)) = keys.transcription.as_ref().filter(|_| name == CLOUD_TRANSCRIPTION) {
        context.keys.insert((*service).into(), key.clone());
        // the Aliyun key is the China site's
        context.audio.insert("bailian_region".into(), json!("beijing"));
    }
    Ok((engine, args, context))
}

impl Catalog {
    /// Every file a call reads besides the one it changes (`revises`).
    pub fn inputs_mut<'a>(&self, name: &str, args: &'a mut Value) -> Vec<&'a mut Value> {
        let Some((_, spec)) = self.get(name) else { return vec![] };
        spec.file_args(args).into_iter().filter(|(at, _)| spec.revises.as_deref() != Some(*at)).map(|(_, v)| v).collect()
    }
}

/// The real paths in what the engine said, back to the names the model knows.
pub fn back_to_names(text: &str, allowed: &[Allowed]) -> String {
    let mut t = text.to_string();
    for a in allowed {
        t = t.replace(&*a.path.to_string_lossy(), &a.id);
    }
    t
}

/// What a call spent: its `usage` and the other services' (`extra_usage`, 1.5.0: web_fetch's paid fallbacks…).
pub fn spent(usage: Option<&engine_core::call::Usage>, extra: &[engine_core::call::Usage]) -> f64 {
    usage.into_iter().chain(extra).map(|u| u.usd).sum()
}

/// What a failed call tells the model (and the 「查了」 entry).
pub fn failed(name: &str, e: &ToolError) -> Answer {
    let usd = spent(e.usage.as_deref(), &e.extra_usage);
    let spent = if usd > 0.0 { format!("（已花 ${usd:.3}）") } else { String::new() };
    let what = match name {
        n if n.starts_with("pdf_") => "PDF",
        n if n.starts_with("image_") => "图片",
        n if n.starts_with("audio_") => "录音",
        super::web::TOOL => "联网搜索",
        _ => "引擎",
    };
    // a call that had to be ended after 停止 says nothing itself
    let why = if e.message.is_empty() && e.kind == "cancelled" { "停了，没跑完" } else { e.message.as_str() };
    let next = if e.hint.is_empty() { String::new() } else { format!("\n下一步：{}", e.hint) };
    Answer::failed(format!("{what} · {name} · 没成{spent}"), format!("没成：{why}{spent}{next}"))
}

fn base64(bytes: &[u8]) -> String {
    crate::youzi::office::base64(bytes)
}

/// Hits of pdf_find that say where they are, for a mark.
const MARK_PLACES: usize = 20;

/// The rects as pdf_edit takes them, to a tenth of a point.
fn mark_rects(rects: &[[f64; 4]]) -> Value {
    let r = |n: f64| (n * 10.0).round() / 10.0;
    rects.iter().map(|[x, y, w, h]| json!({ "x": r(*x), "y": r(*y), "width": r(*w), "height": r(*h) })).collect()
}

fn rects_of(v: &Value) -> Option<Vec<[f64; 4]>> {
    let list: Vec<[f64; 4]> = v.as_array()?.iter().filter_map(|r| Some([r["x"].as_f64()?, r["y"].as_f64()?, r["width"].as_f64()?, r["height"].as_f64()?])).collect();
    (!list.is_empty()).then_some(list)
}

/// A call's result as the model gets it: the engine's text, its long pages inline, what it read numbered as sources
/// (with the PDF place), and its page images (at most `room`, for a cloud model; `before`: images already queued for
/// the next message, so the numbers say which ones are these).
pub fn answer(name: &str, file: Option<&Allowed>, allowed: &[Allowed], out: &Done, sources: &mut Sources, cloud: bool, room: usize, before: usize, budget: i64) -> (Answer, Vec<Image>) {
    // 联网搜索: its pages numbered as web sources, like Pomelo's own search before
    if name == super::web::TOOL {
        return (super::tavily_results(&out.data, spent(out.usage.as_ref(), &out.extra_usage), sources, budget), vec![]);
    }
    let mut text = back_to_names(out.text.trim_end(), allowed);
    let data = &out.data;
    let cite = |sources: &mut Sources, page: i64, label: Option<&str>, rects: Option<Vec<[f64; 4]>>, content: &str| -> Option<i64> {
        let f = file?;
        let title = format!("{} · 第 {page} 页", f.name());
        Some(sources.pdf(f.artifact, f.kb.as_ref(), &title, &f.detail(), page, label, rects, content))
    };
    let mut numbers: Vec<String> = vec![];
    let mut label = match known().get(name).map(|(e, _)| e.as_str()) {
        Some("pdf") => format!("PDF · {name}"),

        _ => format!("{} · {name}", file.map(Allowed::name).unwrap_or("引擎")),
    };
    match name {
        "pdf_read" => {
            let pages = data["pages"].as_array().cloned().unwrap_or_default();
            for p in &pages {
                let page = p["index"].as_i64().unwrap_or(0);
                let content = p["text"].as_str().unwrap_or("");
                if let Some(n) = cite(sources, page, p["label"].as_str(), None, &clip(content, 600)) {
                    numbers.push(format!("第 {page} 页 [{n}]"));
                }
            }
            let range = match (pages.first().and_then(|p| p["index"].as_i64()), pages.last().and_then(|p| p["index"].as_i64())) {
                (Some(a), Some(b)) if a != b => format!("第 {a}–{b} 页"),
                (Some(a), _) => format!("第 {a} 页"),
                _ => String::new(),
            };
            label = format!("PDF · 读《{}》{range}", file.map(Allowed::name).unwrap_or(""));
        }
        "pdf_find" => {
            let hits = data["hits"].as_array().cloned().unwrap_or_default();
            for (i, h) in hits.iter().enumerate() {
                let page = h["location"]["page"].as_i64().unwrap_or(0);
                let content = format!("{}{}{}", h["before"].as_str().unwrap_or(""), h["matched"].as_str().unwrap_or(""), h["after"].as_str().unwrap_or(""));
                if let Some(n) = cite(sources, page, h["location"]["label"].as_str(), rects_of(&h["location"]["rects"]), &content) {
                    numbers.push(format!("第 {} 处（第 {page} 页）[{n}]", i + 1));
                }
            }
            // what pdf_edit / pdf_redact want as they are (the engine only has them in its data)
            let places: Vec<String> = hits.iter().take(MARK_PLACES).enumerate().filter_map(|(i, h)| rects_of(&h["location"]["rects"]).map(|r| format!("第 {} 处 page {} rects {}", i + 1, h["location"]["page"], mark_rects(&r)))).collect();
            if !places.is_empty() {
                text.push_str(&format!("\n\n位置（标注、涂黑时原样填，source 填 0）：\n{}", places.join("\n")));
            }
            label = format!("PDF · 在《{}》里找 · {} 处", file.map(Allowed::name).unwrap_or(""), data["total"].as_u64().unwrap_or(hits.len() as u64));
        }
        "pdf_render" => {
            let page = data["page"].as_i64().unwrap_or(0);
            if let Some(n) = cite(sources, page, None, None, "（看的是这一页的页图）") {
                numbers.push(format!("第 {page} 页 [{n}]"));
            }
            label = format!("PDF · 看《{}》第 {page} 页", file.map(Allowed::name).unwrap_or(""));
        }
        "pdf_mathpix" => {
            // the engine's text has a part per page (「## 第 3 页」 and how it starts)
            for part in text.split("\n## 第 ").skip(1) {
                let (head, body) = part.split_once('\n').unwrap_or((part, ""));
                if let Some(page) = head.split(' ').next().and_then(|n| n.parse::<i64>().ok()) {
                    if let Some(n) = cite(sources, page, None, None, &clip(body.trim(), 600)) {
                        numbers.push(format!("第 {page} 页 [{n}]"));
                    }
                }
            }
            let usd = spent(out.usage.as_ref(), &out.extra_usage);
            label = format!("PDF · Mathpix 识别《{}》{} 页 · ${usd:.3}", file.map(Allowed::name).unwrap_or(""), data["pages"].as_array().map_or(0, Vec::len));
        }
        CLOUD_TRANSCRIPTION => {
            let usd = spent(out.usage.as_ref(), &out.extra_usage);
            let cost = if usd > 0.0 { format!(" · ${usd:.3}") } else { String::new() };
            label = format!("录音 · 云端转写《{}》· {}{cost}", file.map(Allowed::name).unwrap_or(""), if data["status"] == "partial" { progress(data) } else { "转完了".into() });
        }
        "pdf_mathpix_quote" => label = format!("PDF · Mathpix 报价 · ${:.3}", data["usd"].as_f64().unwrap_or(0.0)),
        // what any other paid call spent (its own service and the others it fell back to)
        _ if spent(out.usage.as_ref(), &out.extra_usage) > 0.0 => label = format!("{label} · ${:.3}", spent(out.usage.as_ref(), &out.extra_usage)),
        "pdf_outline" => label = format!("PDF · 《{}》的目录", file.map(Allowed::name).unwrap_or("")),
        "pdf_info" => label = format!("PDF · 《{}》的信息", file.map(Allowed::name).unwrap_or("")),
        "image_info" => label = format!("图片 · 《{}》的信息", file.map(Allowed::name).unwrap_or("")),
        "image_crop" => label = format!("图片 · 看《{}》的局部", file.map(Allowed::name).unwrap_or("")),
        "image_ocr" => label = format!("图片 · 取《{}》里的字", file.map(Allowed::name).unwrap_or("")),
        "image_find" => label = format!("图片 · 在《{}》里找 · {} 处", file.map(Allowed::name).unwrap_or(""), data["total"].as_u64().unwrap_or(0)),
        "audio_info" => label = format!("录音 · 《{}》的信息", file.map(Allowed::name).unwrap_or("")),
        "audio_read" => label = format!("录音 · 读《{}》的逐字稿", file.map(Allowed::name).unwrap_or("")),
        "audio_find" => label = format!("录音 · 在《{}》里找 · {} 处", file.map(Allowed::name).unwrap_or(""), data["total"].as_u64().unwrap_or(0)),
        "audio_transcribe" => label = format!("录音 · 转写《{}》· {}", file.map(Allowed::name).unwrap_or(""), if data["status"] == "partial" { progress(data) } else { "转完了".into() }),
        _ => {}
    }
    // attachments: page images to a cloud model; long text inline
    let mut images = vec![];
    let mut used = crate::youzi::context::estimate(&text);
    for a in &out.attachments {
        let Ok(bytes) = std::fs::read(&a.path) else { continue };
        if a.mime_type.starts_with("image/") {
            if cloud && images.len() < room {
                images.push(Image { media_type: a.mime_type.clone(), data: base64(&bytes) });
                text.push_str(&format!("\n`{}` 是下面那条消息里的第 {} 张图。", a.filename(), before + images.len()));
            }
        } else if a.mime_type.starts_with("text/") && a.mime_type != SUBTITLES {
            let full = back_to_names(&String::from_utf8_lossy(&bytes), allowed);
            let piece = format!("\n\n`{}`：\n{}", a.filename(), clip(&full, INLINE_CHARS));
            let cost = crate::youzi::context::estimate(&piece);
            if used + cost <= budget {
                used += cost;
                text.push_str(&piece);
            } else {
                text.push_str(&format!("\n\n`{}` 太长放不下：用 *_find 找需要的地方。", a.filename()));
            }
        }
    }
    // how to go on and the source numbers: kept whole, the text above them cut to what is left
    let mut tail = go_on(name, out, allowed);
    if let Some(after) = data["read_after"].as_str().filter(|_| transcribes(name)) {
        tail.push_str(&format!("\n\n逐字稿后面的用 audio_read 接着读，after 填 {after}；按字找用 audio_find。"));
    }
    if !numbers.is_empty() {
        tail.push_str(&format!("\n\n引用时标：{}", numbers.join("、")));
    }
    let left = budget - crate::youzi::context::estimate(&tail);
    if crate::youzi::context::estimate(&text) > left {
        text = shortened(name, data, &text, (left.max(200) * 2) as usize);
    }
    text.push_str(&tail);
    (Answer { module: None, label, state: "ok", text, records: vec![] }, images)
}

fn transcribes(name: &str) -> bool {
    name == "audio_transcribe" || name == CLOUD_TRANSCRIPTION
}

/// How to call again for the rest (the engine's `next`), for the model; empty: that was all.
pub fn go_on(name: &str, out: &Done, allowed: &[Allowed]) -> String {
    match &out.next {
        Some(next) if transcribes(name) => format!("\n\n还没转完（{}）：把这些参数并进原来的，再调用一次 {name}：{next}", progress(&out.data)),
        Some(next) => format!("\n\n后面还有：接着读把这些参数原样并进原来的（空字符串也要带上），再调用一次 {name}：{}", back_to_names(&next.to_string(), allowed)),
        None => String::new(),
    }
}

/// 12:30, 1:02:03.
pub fn clock(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// 「转到 12:30，共 1:02:03」: how far a transcription got.
fn progress(data: &Value) -> String {
    format!("转到 {}，共 {}", clock(data["done_ms"].as_u64().unwrap_or(0)), clock(data["end_ms"].as_u64().unwrap_or(0)))
}

/// A result cut to `chars`. Of a transcript whole segments (a line each, 「[时间] …」), and which ones were left out:
/// `next` and `read_after` go on after what the engine gave, not after what was kept here.
fn shortened(name: &str, data: &Value, text: &str, chars: usize) -> String {
    let segments = data["segments"].as_array().map(Vec::as_slice).unwrap_or_default();
    if !(name == "audio_read" || transcribes(name)) || segments.is_empty() {
        return clip(text, chars);
    }
    let kept: String = text.chars().take(chars).collect();
    let kept = kept.rsplit_once('\n').map_or(kept.as_str(), |(whole, _)| whole);
    let given = kept.lines().filter(|l| l.starts_with('[')).count().min(segments.len() - 1);
    format!("{kept}\n（第 {}–{} 段放不下，没给：{}用 audio_read 读，segments 填 {0}-{1}。）", segments[given]["n"], segments[segments.len() - 1]["n"], if data["status"] == "partial" { "转完以后" } else { "" })
}

/// The 问我 card before a paid call the spend rule asks about.
pub fn ask_question(name: &str, file: &str, quote: Option<&Quote>, why: &str) -> crate::youzi::ask::Question {
    let question = match quote {
        Some(q) if MATHPIX.contains(&name) => format!("送 Mathpix 识别《{file}》的 {} 页？预计 ${:.3}。{why}", q.units, q.usd),
        Some(q) => format!("用 {} 做这一次（{name}）？预计 ${:.3}。{why}", q.service, q.usd),
        None => format!("让柚子用 {name}？{why}"),
    };
    crate::youzi::ask::Question {
        question,
        kind: "judge".into(),
        options: vec!["是".into(), "否".into()],
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn allowed(dir: &Path) -> Vec<Allowed> {
        let pdf = crate::youzi::pdf::tests::sample_pdf(&["Annual leave policy details", "Unused days carry over until March"]);
        std::fs::write(dir.join("a.pdf"), &pdf).unwrap();
        std::fs::write(dir.join("b.pdf"), &pdf).unwrap();
        vec![
            Allowed { id: "合同.pdf".into(), path: dir.join("a.pdf"), artifact: Some(7), kb: None },
            Allowed { id: "资料/2026/合同.pdf".into(), path: dir.join("b.pdf"), artifact: None, kb: Some(KbRef { source: 3, path: "2026/合同.pdf".into(), library: "工作".into() }) },
            Allowed { id: "资料/假期.pdf".into(), path: dir.join("a.pdf"), artifact: None, kb: Some(KbRef { source: 3, path: "假期.pdf".into(), library: "工作".into() }) },
        ]
    }

    #[test]
    fn only_the_questions_and_the_knowledge_bases_files_are_named() {
        let dir = crate::db::tests::temp_dir("enginekit-files");
        let all = allowed(&dir);
        assert_eq!(resolve(&all, "资料/2026/合同.pdf").unwrap().kb.as_ref().unwrap().source, 3);
        assert_eq!(resolve(&all, "假期.pdf").unwrap().id, "资料/假期.pdf");
        assert!(resolve(&all, "合同.pdf").is_ok()); // the attachment's own name wins as an id
        assert!(resolve(&all, "2026").is_ok());
        assert!(resolve(&all, "/etc/passwd").unwrap_err().contains("没有"));
        assert!(resolve(&all, "资料").unwrap_err().contains("对得上"));
    }

    #[test]
    fn a_model_without_eyes_reads_without_images_and_a_cloud_one_within_the_room_left() {
        assert!(adjust("pdf_render", json!({}), false, 8, false).is_err());
        assert!(adjust("pdf_render", json!({}), true, 0, false).is_err());
        assert_eq!(adjust("pdf_read", json!({ "file": "a" }), false, 8, false).unwrap()["images"], false);
        assert_eq!(adjust("pdf_read", json!({ "max_images": 9 }), true, 3, false).unwrap()["max_images"], 3);
        assert_eq!(adjust("pdf_find", json!({ "query": "x" }), false, 0, false).unwrap()["query"], "x");
        // mock mode: web_find only in a saved page (the real app may fetch the url)
        assert!(adjust("web_find", json!({ "url": "https://example.com", "query": "x" }), true, 8, false).is_err());
        assert!(adjust("web_find", json!({ "file": "a.html", "query": "x" }), true, 8, false).is_ok() && adjust("web_find", json!({ "url": "https://example.com", "query": "x" }), true, 8, true).is_ok());
    }

    #[test]
    fn the_engines_tools_go_with_their_skills_even_if_they_write() {
        use crate::youzi::skills::{MEDIA, PDF, SLIDES};
        let defs = definitions(&[PDF]);
        let names: Vec<&str> = defs.iter().filter_map(|d| d["function"]["name"].as_str()).collect();
        assert!(names.contains(&"pdf_read") && names.contains(&"pdf_find") && names.contains(&"pdf_mathpix"), "{names:?}");
        assert!(names.contains(&"pdf_edit") && names.contains(&"pdf_split"), "{names:?}");
        // the deck's, pictures' and recordings' tools: given only with one (`Offer`)
        let offer = Offer { real: false, cloud: true, writes: true, tables: false, docs: false, slides: false, images: false, audio: false, subtitles: false };
        let with = |o: Offer| -> Vec<String> { offered(&[SLIDES, MEDIA], o).iter().filter_map(|d| d["function"]["name"].as_str().map(String::from)).collect() };
        assert_eq!(with(offer), ["ppt_template_info", "ppt_create"]);
        assert!(!known().has("word_readback") && !known().has("ppt_readback"));
        assert!(with(Offer { slides: true, real: true, ..offer }).contains(&"ppt_pages".into()));
        assert!(!with(Offer { slides: true, ..offer }).contains(&"ppt_pages".into()));
        assert!(!with(Offer { slides: true, real: true, cloud: false, ..offer }).contains(&"ppt_pages".into()));
        for (o, prefix, has) in [
            (Offer { slides: true, ..offer }, "ppt_", ["ppt_read", "ppt_find", "ppt_edit", "ppt_chart", "ppt_object"].as_slice()),
            (Offer { images: true, ..offer }, "image_", &["image_info", "image_ocr", "image_crop", "image_prep"]),
            (Offer { audio: true, ..offer }, "audio_", &["audio_info", "audio_read", "audio_transcribe", "audio_prep"]),
        ] {
            let names: Vec<_> = with(o).into_iter().filter(|n| !FROM_NOTHING.contains(&n.as_str())).collect();
            assert!(names.iter().all(|n| n.starts_with(prefix)) && has.iter().all(|n| names.iter().any(|w| w == n)), "{names:?}");
        }
        // a model that can't see: no image_crop; a Worker makes no file
        assert!(!with(Offer { images: true, cloud: false, ..offer }).contains(&"image_crop".to_string()));
        let worker = with(Offer { images: true, audio: true, writes: false, ..offer });
        assert!(worker.contains(&"audio_transcribe".into()) && ["image_prep", "image_render_svg", "audio_prep"].iter().all(|n| !worker.contains(&n.to_string())), "{worker:?}");
        // (who gets 云端转写: transcribe/tests.rs)
        assert!(with(Offer { audio: true, ..offer }).contains(&CLOUD_TRANSCRIPTION.to_string()));
        assert_eq!((skill_of("ppt_read"), skill_of("image_ocr"), skill_of("audio_read")), (SLIDES, MEDIA, MEDIA));
        assert_eq!(skill_of("pdf_read"), PDF);
        assert!(metered("pdf_mathpix") && !metered("pdf_mathpix_quote"));
    }

    /// A paid tool whose service Pomelo has no key and no bill for doesn't come in; nor does another one billed where
    /// 云端转写 is, or 云端转写 billed elsewhere.
    #[test]
    fn a_paid_service_pomelo_does_not_know_is_not_taken() {
        let list = built_in_manifest();
        assert!(list.tools.iter().any(|t| t.spec.name == CLOUD_TRANSCRIPTION), "the engine has it");
        let mut m = manifest_without(&[]);
        let mut new = m.tools[0].spec.clone();
        (new.name, new.cost) = ("pdf_new".into(), Cost::Metered { service: "someone".into(), unit: "page".into(), usd_per_unit: 0.1 });
        m.tools.push(engine_core::runtime::RemoteSpec { spec: new.clone(), engine: "pdf".into() });
        (new.name, new.cost) = ("pdf_bailian".into(), Cost::Metered { service: BAILIAN.into(), unit: "page".into(), usd_per_unit: 0.1 });
        m.tools.push(engine_core::runtime::RemoteSpec { spec: new, engine: "pdf".into() });
        m.tools.extend(list.tools.into_iter().filter(|t| t.engine == "audio" || t.engine == "web"));
        let mut elsewhere = m.clone();
        elsewhere.tools.iter_mut().find(|t| t.spec.name == CLOUD_TRANSCRIPTION).unwrap().spec.cost = Cost::Metered { service: "someone".into(), unit: "second".into(), usd_per_unit: 0.1 };
        assert!(!Catalog::from_manifest(None, &elsewhere).unwrap().has(CLOUD_TRANSCRIPTION));
        let cat = Catalog::from_manifest(None, &m).unwrap();
        assert!(!cat.has("pdf_new") && !cat.has("pdf_bailian") && cat.has(CLOUD_TRANSCRIPTION) && cat.has("audio_transcribe") && cat.has("pdf_mathpix") && cat.has(crate::youzi::skills::web::TOOL));
        assert_eq!((paid("pdf_mathpix"), paid(crate::youzi::skills::web::TOOL), paid(CLOUD_TRANSCRIPTION), paid("audio_transcribe"), paid("没有这个")), (Some(Paid::Mathpix), Some(Paid::Tavily), Some(Paid::Transcription), None, None));
    }

    /// An `engine` that answers every call with `reply`, with the built-in list.
    #[cfg(unix)]
    pub fn answering(dir: &Path, reply: &Value) -> Catalog {
        use std::os::unix::fs::PermissionsExt;
        let bin = dir.join("engine");
        std::fs::write(dir.join("reply.json"), reply.to_string()).unwrap();
        std::fs::write(&bin, "#!/bin/sh\ncat > /dev/null\ncat \"$(dirname \"$0\")/reply.json\"\n").unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o700)).unwrap();
        Catalog::from_manifest(Some(Engine::at(&bin)), &built_in_manifest()).unwrap()
    }

    /// A long recording's transcription: however little fits, how to go on is whole; its subtitles are nowhere.
    #[cfg(unix)]
    #[test]
    fn how_to_go_on_is_never_cut() {
        let dir = crate::db::tests::temp_dir("enginekit-next");
        let all = [Allowed { id: "会议.m4a".into(), path: dir.join("a.m4a"), artifact: Some(1), kb: None }];
        std::fs::write(&all[0].path, b"x").unwrap();
        let vtt = dir.join("会议.vtt");
        std::fs::write(&vtt, "WEBVTT\n\n00:00.000 --> 00:01.000\n字幕里的话\n").unwrap();
        let segments: Vec<Value> = (1..=200).map(|n| json!({ "n": n, "start_ms": n * 1000, "end_ms": n * 1000 + 900, "text": "这一段说了很多很多很多的话" })).collect();
        let text = std::iter::once("第 1–200 段".to_string()).chain(segments.iter().map(|s| format!("[0:{:02}] {}", s["n"].as_u64().unwrap() % 60, s["text"].as_str().unwrap()))).collect::<Vec<_>>().join("\n");
        let next = json!({ "after": "很长的续转记号".repeat(20), "fresh": false });
        let reply = |status: &str, next: Value| json!({ "text": text, "data": { "status": status, "done_ms": 480000, "end_ms": 3723000, "segments": segments, "read_after": "seg-200", "attachment": "会议.vtt" }, "next": next, "attachments": [{ "path": vtt, "mime_type": "text/vtt" }] });
        let told = |reply: Value, budget: i64| {
            let cat = answering(&dir, &reply);
            let Ok(Called::Done(out)) = run(&cat, "audio_transcribe", &json!({ "file": "会议.m4a" }), &all, &Keys::default()) else { panic!("audio_transcribe") };
            answer("audio_transcribe", all.first(), &all, &out, &mut Sources::default(), true, 4, 0, budget).0
        };
        for budget in [100, 1000, 100_000] {
            let a = told(reply("partial", next.clone()), budget);
            assert!(a.text.contains(&next.to_string()) && a.text.contains("还没转完（转到 8:00，共 1:02:03）") && a.text.contains("after 填 seg-200"), "{budget}: {}", a.text);
            assert!(!a.text.contains("字幕里的话"), "{}", a.text);
            assert_eq!(a.label, "录音 · 转写《会议.m4a》· 转到 8:00，共 1:02:03");
            assert_eq!(a.text.contains("放不下，没给"), budget < 100_000, "{budget}: {}", a.text);
        }
        // what was cut says which segments, so audio_read can give them
        let a = told(reply("done", Value::Null), 1000);
        let kept = a.text.lines().filter(|l| l.starts_with('[')).count();
        assert!(kept > 5 && a.text.contains(&format!("第 {}–200 段放不下", kept + 1)) && a.text.contains(&format!("segments 填 {}-200", kept + 1)) && !a.text.contains("还没转完"), "{}", a.text);
        assert_eq!(a.label, "录音 · 转写《会议.m4a》· 转完了");
        // any other tool's too
        let cat = answering(&dir, &json!({ "text": "字".repeat(5000), "data": {}, "next": { "cursor": "接着这里".repeat(30) } }));
        let Ok(Called::Done(out)) = run(&cat, "pdf_info", &json!({}), &[], &Keys::default()) else { panic!("pdf_info") };
        let a = answer("pdf_info", None, &[], &out, &mut Sources::default(), true, 4, 0, 300).0;
        assert!(a.text.contains(&"接着这里".repeat(30)) && a.text.chars().count() < 1200, "{}", a.text);
    }

    /// 本机转写 for real (`say` speaks it; skipped without that voice or the engine's audio parts, `ENGINE_AUDIO_DIR`): the
    /// transcript stays in this run's own ledger folder, so audio_read and audio_find go on with it.
    #[test]
    fn a_recording_becomes_text_on_this_mac() {
        let Some(cat) = installed_for_tests() else { return };
        let dir = crate::db::tests::temp_dir("enginekit-speech");
        let file = dir.join("周会.aiff");
        let spoke = std::process::Command::new("/usr/bin/say").args(["-v", "Tingting", "-o"]).arg(&file).arg("今天先说分工。下周三之前把方案定下来。").status().is_ok_and(|s| s.success());
        if std::env::var_os("ENGINE_AUDIO_DIR").is_none() || !spoke || std::fs::metadata(&file).map_or(0, |m| m.len()) < 10_000 {
            eprintln!("没有语音可转，跳过");
            return;
        }
        let all = [Allowed { id: "周会.aiff".into(), path: file, artifact: Some(1), kb: None }];
        let call = |tool: &str, args: Value| match run(&cat, tool, &args, &all, &Keys::default()) {
            Ok(Called::Done(out)) => (answer(tool, all.first(), &all, &out, &mut Sources::default(), true, 4, 0, 50_000).0, out),
            Ok(Called::Failed(e)) => panic!("{tool}: {} {:?}", e.message, e.hint),
            other => panic!("{tool}: {:?}", other.err()),
        };
        let (a, out) = call("audio_transcribe", json!({ "file": "周会.aiff" }));
        assert!(a.text.contains("方案") && !a.text.contains("WEBVTT") && !a.text.contains(".vtt"), "{}", a.text);
        assert!(out.attachments.iter().any(|a| a.mime_type == "text/vtt"), "it hands one back");
        assert_eq!(a.label, "录音 · 转写《周会.aiff》· 转完了");
        assert!(call("audio_read", json!({ "file": "周会.aiff" })).0.text.contains("方案"));
        assert!(call("audio_find", json!({ "file": "周会.aiff", "query": "方案" })).0.text.contains("方案"));
        assert!(Path::new(&test_ledger()).join("engine").read_dir().unwrap().count() > 0);
    }

    /// The engine's own PDF list without some tools.
    fn manifest_without(gone: &[&str]) -> Manifest {
        let kit = engine_pdf::tools::toolkit_with_mathpix(engine_pdf::mathpix::Options::default());
        let tools = kit.manifest().iter().filter(|s| !gone.contains(&s.name.as_str())).map(|spec| engine_core::runtime::RemoteSpec { spec: spec.clone(), engine: "pdf".into() }).collect();
        Manifest { version: "9.9.9".into(), features: Default::default(), tools, skipped: vec![] }
    }

    #[test]
    fn a_list_without_pdf_read_still_offers_the_other_tools() {
        let cat = Catalog::from_manifest(None, &manifest_without(&["pdf_read"])).unwrap();
        assert!(!cat.has("pdf_read") && cat.has("pdf_find") && cat.has("pdf_info") && !cat.overrides.contains_key("pdf_read"), "{:?}", cat.tools.iter().map(|(_, s)| &s.name).collect::<Vec<_>>());
        assert_eq!((cat.version.as_deref(), cat.problem.as_deref()), (Some("9.9.9"), None));
        // nothing reads a PDF: 读文件 / 查知识库 aren't told to send it to the toolkit, and the 手册 says why
        assert_eq!(pdf_hint(&cat), None);
        assert_eq!(problem_of(&cat).as_deref(), Some("engine 里没有 pdf_read"));
        assert_eq!(problem_of(&Catalog::unavailable("没装 engine")).as_deref(), Some("没装 engine"));
        // the whole list: the hint names what is there, pdf_read keeps its default
        let all = Catalog::from_manifest(None, &manifest_without(&[])).unwrap();
        assert_eq!(all.overrides["pdf_read"].defaults.as_ref().unwrap()["ocr"], true);
        assert_eq!(problem_of(&all), None);
        assert_eq!(pdf_hint(&all).as_deref(), Some("PDF 用 PDF 工具箱读：pdf_read 按页读、pdf_find 按字找、pdf_outline 看目录、pdf_render 看某一页（file 写同一个文件名或路径）"));
        assert_eq!(pdf_hint(&Catalog::from_manifest(None, &manifest_without(&["pdf_render", "pdf_outline"])).unwrap()).as_deref(), Some("PDF 用 PDF 工具箱读：pdf_read 按页读、pdf_find 按字找（file 写同一个文件名或路径）"));
    }

    #[test]
    fn an_override_that_no_longer_fits_goes_alone() {
        // pdf_read as a newer engine might have it: no `ocr` to give a default to
        let mut m = manifest_without(&[]);
        let read = m.tools.iter_mut().find(|t| t.spec.name == "pdf_read").unwrap();
        read.spec.params["properties"].as_object_mut().unwrap().remove("ocr");
        read.spec.examples.clear();
        let cat = Catalog::from_manifest(None, &m).unwrap();
        assert!(cat.has("pdf_read") && cat.has("pdf_find") && !cat.overrides.contains_key("pdf_read"));
        assert!(cat.has("pdf_edit") && !cat.overrides.contains_key("pdf_edit"));
    }

    #[cfg(unix)]
    #[test]
    fn lists_and_calls_send_pomelo_and_the_runs_ledger() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::db::tests::temp_dir("enginekit-context");
        let bin = dir.join("engine");
        // (its list: the one tool that is called)
        let info = manifest_without(&[]).tools.into_iter().find(|t| t.spec.name == "pdf_info").unwrap();
        let mut spec = serde_json::to_value(&info.spec).unwrap();
        spec["engine"] = json!("pdf");
        std::fs::write(dir.join("list.json"), json!({ "version": MIN_VERSION, "tools": [spec] }).to_string()).unwrap();
        std::fs::write(&bin, r#"#!/bin/sh
case "$1" in
    version) printf '%s\n' '{"version":"MIN"}' ;;
    tools) cat > "$0.tools.json"; cat "$(dirname "$0")/list.json" ;;
    call) cat > "$0.call.json"; printf '%s\n' '{"text":"ok"}' ;;
    *) exit 1 ;;
esac
"#.replace("MIN", MIN_VERSION)).unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o700)).unwrap();
        for (mode, ledger) in [(Mode::Mock, app_and_ledger(Mode::Mock).1), (Mode::Real, None)] {
            let cat = load(Some(Engine::at(&bin)), mode);
            assert!(cat.problem.is_none(), "{:?}", cat.problem);
            let out = call_with(&cat, "pdf_info", &json!({}), &[], &Keys::default(), app_and_ledger(mode), false, &|| false).unwrap();
            assert!(matches!(out, Called::Done(_)), "{out:?}");
            for file in ["engine.tools.json", "engine.call.json"] {
                let context: Value = serde_json::from_slice(&std::fs::read(dir.join(file)).unwrap()).unwrap();
                assert_eq!(context["caller"], "pomelo", "{file}");
                assert_eq!(context.get("ledger").and_then(Value::as_str), ledger.as_deref(), "{file}");
            }
        }
    }

    #[test]
    fn a_stopped_call_and_one_out_of_time_say_so() {
        let stopped = failed("pdf_read", &ToolError::of("cancelled"));
        assert_eq!((stopped.state, stopped.text.as_str()), ("failed", "没成：停了，没跑完"));
        let late = failed("word_read", &ToolError::new("timeout", "跑了 10 分钟还没完，停掉了", "把范围缩小（少几页、短一点）再试", false));
        assert_eq!((late.label.as_str(), late.text.as_str()), ("引擎 · word_read · 没成", "没成：跑了 10 分钟还没完，停掉了\n下一步：把范围缩小（少几页、短一点）再试"));
        // no engine: the call says why instead of running anything
        let none = call_with(&Catalog::unavailable("没装 engine"), "pdf_info", &json!({}), &[], &Keys::default(), app_and_ledger(Mode::Mock), false, &|| false);
        assert_eq!(none.unwrap_err(), "没装 engine");
    }

    /// Through the installed `engine` (`installed_for_tests`): reads and finds become page citations with boxes and images.
    #[test]
    fn reads_and_finds_become_page_citations_with_boxes_and_images() {
        let Some(cat) = installed_for_tests() else { return };
        assert!(cat.get("pdf_read").is_some() && cat.get("word_read").is_some());
        assert!(cat.has("pdf_edit"), "the tests' own switches turn it on (test_ledger)");
        let dir = crate::db::tests::temp_dir("enginekit-run");
        let all = allowed(&dir);
        let done = |c: Result<Called, String>| match c.unwrap() {
            Called::Done(d) => d,
            other => panic!("{other:?}"),
        };
        let keys = Keys::default();
        let mut sources = Sources::default();
        // read two pages with images (a cloud model with room for one)
        let args = adjust("pdf_read", json!({ "file": "假期.pdf", "pages": [1, 2] }), true, 1, false).unwrap();
        let out = done(run(&cat, "pdf_read", &args, &all, &keys));
        let (a, images) = answer("pdf_read", resolve(&all, "假期.pdf").ok(), &all, &out, &mut sources, true, 1, 2, 4000);
        assert_eq!(a.label, "PDF · 读《假期.pdf》第 1–2 页");
        assert!(a.text.contains("第 1 页 [1]、第 2 页 [2]") && a.text.contains("第 3 张图"), "{}", a.text);
        assert!(!a.text.contains(&*dir.to_string_lossy()), "no real path: {}", a.text);
        assert_eq!(images.len(), 1);
        assert_eq!((sources.0[0].pdf_page, sources.0[0].kb_source, sources.0[0].title.as_str()), (Some(1), Some(3), "假期.pdf · 第 1 页"));
        // find: the hit's boxes go with its citation
        let out = done(run(&cat, "pdf_find", &json!({ "file": "合同.pdf", "query": "Unused days" }), &all, &keys));
        let (a, _) = answer("pdf_find", resolve(&all, "合同.pdf").ok(), &all, &out, &mut sources, false, 0, 0, 4000);
        assert!(a.text.contains("第 1 处（第 2 页）[3]"), "{}", a.text);
        assert!(a.text.contains("source 填 0") && a.text.contains("page 2 rects [{"), "{}", a.text);
        let hit = &sources.0[2];
        assert_eq!((hit.artifact_id, hit.pdf_page), (Some(7), Some(2)));
        assert!(hit.pdf_rects.as_ref().is_some_and(|r| !r.is_empty() && r[0][2] > 0.0));
        // a model that can't see images: none is sent
        let out = done(run(&cat, "pdf_read", &adjust("pdf_read", json!({ "file": "合同.pdf", "pages": [1] }), false, 8, false).unwrap(), &all, &keys));
        let (_, images) = answer("pdf_read", resolve(&all, "合同.pdf").ok(), &all, &out, &mut sources, false, 8, 0, 4000);
        assert!(images.is_empty());
        // a file that isn't this question's: not even handed to the engine
        assert!(run(&cat, "pdf_info", &json!({ "file": "/etc/hosts" }), &all, &keys).unwrap_err().contains("没有"));
        // 停止 before it starts: the call ends as cancelled, nothing is read
        let stopped = super::call_with(&cat, "pdf_read", &json!({ "file": "合同.pdf", "pages": [1] }), &all, &keys, app_and_ledger(Mode::Mock), false, &|| true).unwrap();
        assert!(matches!(&stopped, Called::Failed(e) if e.kind == "cancelled"), "{stopped:?}");
    }

    /// ppt_read and ppt_find on engine-ppt's sample deck, by the name the model was given.
    #[test]
    fn reads_and_finds_in_a_deck() {
        let Some(cat) = installed_for_tests() else { return };
        let dir = crate::db::tests::temp_dir("enginekit-deck");
        let (_, deck) = engine_ppt::samples::all().into_iter().find(|(n, _)| *n == "report.pptx").unwrap();
        std::fs::write(dir.join("a.pptx"), deck).unwrap();
        let all = vec![Allowed { id: "汇报.pptx".into(), path: dir.join("a.pptx"), artifact: Some(1), kb: None }];
        let Ok(Called::Done(read)) = run(&cat, "ppt_read", &json!({ "file": "汇报.pptx" }), &all, &Keys::default()) else { panic!("ppt_read") };
        assert!(read.text.contains("潮间带沉积物调查") && read.text.contains("12 页"), "{}", read.text);
        let Ok(Called::Done(found)) = run(&cat, "ppt_find", &json!({ "file": "汇报.pptx", "query": "潮位与含水率" }), &all, &Keys::default()) else { panic!("ppt_find") };
        assert!(found.data["hits"].as_array().is_some_and(|h| h.iter().any(|x| x["location"]["page"] == 5)), "{}", found.text);
    }

    /// pdf_find on engine-pdf's sample: 繁體 against 简体, a sentence across a line break, and a scanned page
    /// (recognized on this Mac) all land on their physical pages.
    #[test]
    fn finds_traditional_across_lines_and_on_scans() {
        let Some(cat) = installed_for_tests() else { return };
        let dir = crate::db::tests::temp_dir("enginekit-find");
        std::fs::write(dir.join("mixed.pdf"), engine_pdf::samples::Sample::Mixed.generate().unwrap()).unwrap();
        let all = vec![Allowed { id: "样本.pdf".into(), path: dir.join("mixed.pdf"), artifact: Some(1), kb: None }];
        // (Vision reads page 5's 「北面的山脊」 as 「北面山脊」: a phrase it keeps)
        for (query, page) in [("觀測站編號", 4), ("with the morning tide. The keeper records", 1), ("第一班列車", 5)] {
            let Ok(Called::Done(out)) = run(&cat, "pdf_find", &json!({ "file": "样本.pdf", "query": query }), &all, &Keys::default()) else { panic!("{query}") };
            let pages: Vec<i64> = out.data["hits"].as_array().unwrap().iter().filter_map(|h| h["location"]["page"].as_i64()).collect();
            assert!(pages.contains(&page), "{query}: {pages:?}\n{}", out.text);
        }
    }

    /// The engine's spend rule asks first: a quote comes back, the card's 是 calls again with yes.
    #[test]
    fn a_quote_becomes_a_question_and_yes_runs_it() {
        let Some(mut cat) = installed_for_tests() else { return };
        // a free tool told to ask first stands in for a paid one (no real money, no network)
        cat.overrides.insert("pdf_info".into(), serde_json::from_value(json!({ "confirm": { "kind": "always" } })).unwrap());
        let dir = crate::db::tests::temp_dir("enginekit-ask");
        let all = allowed(&dir);
        let asked = run(&cat, "pdf_info", &json!({ "file": "合同.pdf" }), &all, &Keys::default()).unwrap();
        assert!(matches!(asked, Called::Quote { .. }), "{asked:?}");
        let yes = super::call_with(&cat, "pdf_info", &json!({ "file": "合同.pdf" }), &all, &Keys::default(), app_and_ledger(Mode::Mock), true, &|| false).unwrap();
        assert!(matches!(yes, Called::Done(_)));
        let q = ask_question(MATHPIX[1], "合同.pdf", Some(&Quote { service: "Mathpix".into(), unit: "page".into(), units: 3.0, usd: 0.015 }), "最近 24 小时已花 $4.99。");
        assert!(q.question.contains("送 Mathpix 识别《合同.pdf》的 3 页") && q.question.contains("最近 24 小时"), "{}", q.question);

    }

    fn run(cat: &Catalog, name: &str, args: &Value, allowed: &[Allowed], keys: &Keys) -> Result<Called, String> {
        super::call_with(cat, name, args, allowed, keys, app_and_ledger(Mode::Mock), false, &|| false)
    }
}

/// Real files: `POMELO_PDF_FILE` searched for `POMELO_PDF_QUERY` with pdf_find, the first hit's page drawn with its
/// boxes → `POMELO_PDF_DUMP` (an HTML page to look at).
#[cfg(test)]
mod real {
    use super::*;

    #[test]
    #[ignore]
    fn find_and_draw() {
        let (Ok(file), Ok(query), Ok(out)) = (std::env::var("POMELO_PDF_FILE"), std::env::var("POMELO_PDF_QUERY"), std::env::var("POMELO_PDF_DUMP")) else { return };
        let all = vec![Allowed { id: "x.pdf".into(), path: PathBuf::from(&file), artifact: Some(1), kb: None }];
        let Some(cat) = installed_for_tests() else { return };
        let Ok(Called::Done(found)) = call_with(&cat, "pdf_find", &json!({ "file": "x.pdf", "query": query }), &all, &Keys::default(), app_and_ledger(Mode::Mock), false, &|| false) else { panic!() };
        let mut sources = Sources::default();
        let (a, _) = answer("pdf_find", all.first(), &all, &found, &mut sources, false, 0, 0, 8000);
        println!("{}\n{}", a.label, a.text);
        let s = &sources.0[0];
        let page = crate::youzi::cite::pdf_page(&all[0].path, s.pdf_page.unwrap() as u32, s.pdf_rects.as_deref().unwrap_or(&[])).unwrap();
        let boxes: String = page.boxes.iter().map(|b| format!("<span style=\"position:absolute;left:{}%;top:{}%;width:{}%;height:{}%;background:rgba(255,220,0,.45);outline:1px solid red\"></span>", b[0] * 100.0, b[1] * 100.0, b[2] * 100.0, b[3] * 100.0)).collect();
        std::fs::write(out, format!("<!doctype html><meta charset=utf-8><p>{} · 第 {} 页 · {:?}</p><div style=\"position:relative;width:900px\"><img src=\"{}\" style=\"width:100%;display:block\">{boxes}</div>", s.title, s.pdf_page.unwrap(), page.label, page.image)).unwrap();
    }
}
