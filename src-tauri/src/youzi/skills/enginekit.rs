//! 引擎工具 (1.3.0, Pith `decisions/0053`): 柚子's tools from the installed `engine` command (agent-engine, engine-core's
//! runtime), not built into Pomelo: the first reply that offers them reads `engine tools` once, so a reinstalled
//! `engine` brings new tools without changing Pomelo. Each engine's tools go with the 插件库 skill for that kind of file
//! (`skill_of`): pdf → PDF 工具箱 (general-pdf-toolkit, 1.2.0), word → Word 工具箱, txt → 文本工具箱, excel → Excel 工具箱,
//! web → 联网搜索; a new engine → 读文件. They are offered when their skill is (its switches, its keys).
//! - Only the tools that change no file (`effects.writes = none`); the paid ones (Mathpix, Tavily) only in the real app
//!   (mock mode has no simulated service here), Mathpix only with its keys (Pub2MD's), Tavily's with 联网搜索's key.
//! - Files (`Allowed`): only the question's attachments and project files (their stored copies) and the 知识库's files
//!   (read in place); the model names one by its file name or the path 查知识库 view=files lists (`resolve`), Pomelo
//!   hands the engine the real path and lets it read only those (`read`).
//! - Page images go to a cloud model, counted with the reply's others (chat.rs `MAX_IMAGES`); a local model gets
//!   pdf_read without images and no pdf_render. pdf_read recognizes scanned pages (`ocr` on by default).
//! - What a pdf_* tool reads is numbered as sources with the PDF place (cite.rs `pdf`: physical page, label, pdf_find's
//!   boxes). Long text the engine put in a text attachment comes inline as far as the budget goes.
//! - Paid calls: the engine's spend rule (engine-core `spend`) decides when to ask: the call comes back as a quote,
//!   chat.rs asks with a 问我 card and calls again with yes (no sends nothing). Real uploads go into the engine's
//!   ledger shared by every app, as 「Pomelo」.
//! - `engine` not installed / too old / its list unreadable: no engine tools (`Catalog::problem`).

use crate::youzi::cite::Sources;
use crate::youzi::data::{clip, Answer};
use crate::youzi::knowledge::KbRef;
use crate::youzi::provider::Image;
use crate::youzi::Mode;
use engine_core::call::{Quote, ToolError, Zeroizing};
use engine_core::overrides::{self, Override, Overrides};
use engine_core::runtime::{Called, Context, Done, Engine, Manifest, Options};
use engine_core::tool::{Cost, ToolSpec, Writes};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const MATHPIX: [&str; 2] = ["pdf_mathpix_quote", "pdf_mathpix"];
/// The account names of the Mathpix keys in the keychain (filled in on Pub2MD's page, used by both).
pub const ID_ACCOUNT: &str = "mathpix-id";
pub const KEY_ACCOUNT: &str = "mathpix-key";
/// The lowest `engine` this Pomelo works with.
pub const MIN_VERSION: &str = "1.0.0";
/// A page's text attachment inlined at most (characters).
const INLINE_CHARS: usize = 6000;

/// The engine tools of this run of Pomelo.
#[derive(Debug, Default)]
pub struct Catalog {
    pub engine: Option<Engine>,
    /// (engine, spec with Pomelo's overrides), in the list's order
    pub tools: Vec<(String, ToolSpec)>,
    /// Handed to the engine with each call (pdf_read's defaults).
    pub overrides: Overrides,
    /// Why there are none.
    pub problem: Option<String>,
}

impl Catalog {
    pub fn from_manifest(engine: Option<Engine>, manifest: &Manifest) -> Result<Catalog, String> {
        let raw: Vec<ToolSpec> = manifest.tools.iter().map(|t| t.spec.clone()).collect();
        let mut o = Overrides::new();
        for t in &manifest.tools {
            if t.spec.effects.writes != Writes::None {
                o.insert(t.spec.name.clone(), Override { disabled: true, ..Override::default() });
            }
        }
        o.insert("pdf_read".into(), Override { defaults: json!({ "ocr": true }).as_object().cloned(), ..Override::default() });
        let specs = overrides::apply(&raw, &o).map_err(|e| format!("Pomelo 对引擎工具的覆盖和清单对不上：{e:?}"))?;
        let tools = specs.into_iter().filter_map(|s| Some((manifest.get(&s.name)?.engine.clone(), s))).collect();
        Ok(Catalog { engine, tools, overrides: o, problem: None })
    }

    pub fn get(&self, name: &str) -> Option<&(String, ToolSpec)> {
        self.tools.iter().find(|(_, s)| s.name == name)
    }
}

/// Finds `engine`, checks its version, reads its list.
pub fn load() -> Catalog {
    let Some(engine) = Engine::find() else {
        return Catalog { problem: Some("没装 engine（agent-engine 的 scripts/install.sh）".into()), ..Catalog::default() };
    };
    let read = || -> Result<Catalog, String> {
        let (version, _) = engine.version()?;
        if !engine_core::runtime::at_least(&version, MIN_VERSION) {
            return Err(format!("engine {version} 太旧，要 {MIN_VERSION} 以上"));
        }
        Catalog::from_manifest(Some(engine.clone()), &engine.manifest(&Context::default())?)
    };
    read().unwrap_or_else(|e| Catalog { problem: Some(e), ..Catalog::default() })
}

/// This run's engine tools (read the first time they're needed). Tests: engine-pdf's own list (built in), whatever is
/// installed; the tests that really call the engine use `installed_for_tests`.
pub fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| if cfg!(test) { built_in() } else { load() })
}

fn built_in() -> Catalog {
    let kit = engine_pdf::tools::toolkit_with_mathpix(engine_pdf::mathpix::Options::default());
    let tools = kit.manifest().iter().map(|spec| engine_core::runtime::RemoteSpec { spec: spec.clone(), engine: "pdf".into() }).collect();
    Catalog::from_manifest(None, &Manifest { version: engine_core::VERSION.into(), features: Default::default(), tools }).expect("engine-pdf's own list")
}

#[cfg(test)]
pub fn installed_for_tests() -> Option<Catalog> {
    let c = load();
    if let Some(why) = &c.problem {
        eprintln!("skipped: {why}");
        return None;
    }
    Some(c)
}

pub fn is_tool(name: &str) -> bool {
    catalog().get(name).is_some()
}

/// The 插件库 skill an engine's tools go with.
pub fn skill_of(name: &str) -> &'static str {
    use super::{EXCEL, FILES, PDF, TEXT, WEB, WORD};
    match catalog().get(name).map(|(e, _)| e.as_str()) {
        Some("pdf") => PDF,
        Some("word") => WORD,
        Some("txt") => TEXT,
        Some("excel") => EXCEL,
        Some("web") => WEB,
        _ => FILES,
    }
}

/// A tool that costs money (Mathpix, Tavily).
pub fn metered(name: &str) -> bool {
    catalog().get(name).is_some_and(|(_, s)| matches!(s.cost, Cost::Metered { .. }))
}

/// The definitions of the engine tools that go with these skills.
pub fn definitions(skill_keys: &[&str]) -> Vec<Value> {
    let specs: Vec<ToolSpec> = catalog().tools.iter().filter(|(_, s)| skill_keys.contains(&skill_of(&s.name))).map(|(_, s)| s.clone()).collect();
    engine_core::overrides::to_openai(&specs)
}

/// The ledger and the name Pomelo calls the engine with: the real app into the shared ledger as 「Pomelo」; mock mode
/// records nothing (its paid tools aren't offered anyway).
pub fn app_and_ledger(mode: Mode) -> (String, Option<String>) {
    match mode {
        Mode::Real => ("Pomelo".into(), None),
        Mode::Mock => ("Pomelo（开发版）".into(), Some("off".into())),
    }
}

/// Mathpix as this run of Pomelo uses it for Pub2MD (built in): real uploads into the shared ledger, or (mock) the
/// simulated service.
pub fn options(mode: Mode, data: &Path) -> engine_pdf::mathpix::Options {
    use engine_pdf::mathpix::{self, spend::Ledger};
    match mode {
        Mode::Real => mathpix::Options { app: "Pomelo".into(), ..mathpix::Options::default() },
        Mode::Mock => mathpix::Options {
            app: "Pomelo（开发版）".into(),
            transport: simulated(),
            ledger: Ledger::At(data.join("ledgers")),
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
    /// An attachment or project file.
    pub artifact: Option<i64>,
    pub kb: Option<KbRef>,
}

impl Allowed {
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

/// The file the model named: its id, else its file name, else the one id containing it.
pub fn resolve<'a>(all: &'a [Allowed], want: &str) -> Result<&'a Allowed, String> {
    let want = want.trim().trim_start_matches('/');
    if want.is_empty() {
        return Err("file 写文件名（附件），或查知识库 view=files 列出的路径".into());
    }
    if let Some(a) = all.iter().find(|a| a.id == want) {
        return Ok(a);
    }
    let by_name: Vec<&Allowed> = all.iter().filter(|a| a.name() == want).collect();
    let found = if by_name.is_empty() { all.iter().filter(|a| a.id.contains(want)).collect() } else { by_name };
    match found.as_slice() {
        [one] => Ok(one),
        [] => Err(format!("这次能读的文件里没有「{}」（附件写文件名；知识库里的用查知识库 view=files 找路径）", clip(want, 60))),
        many => Err(format!("有 {} 份文件对得上，file 写完整的路径：{}", many.len(), many.iter().take(8).map(|a| a.id.as_str()).collect::<Vec<_>>().join("、"))),
    }
}

/// The keys a call may use: Mathpix's pair, Tavily's.
#[derive(Clone, Default)]
pub struct Keys {
    pub mathpix: Option<(Zeroizing<String>, Zeroizing<String>)>,
    pub tavily: Option<Zeroizing<String>>,
}

/// The model's arguments as this target may run them: a local model reads without images and can't render a page; a
/// cloud model's images are capped at `room`. Err: what to tell the model instead.
pub fn adjust(name: &str, mut args: Value, cloud: bool, room: usize) -> Result<Value, String> {
    match name {
        "pdf_render" if !cloud => Err("现在用的是本地模型，看不了页图：用 pdf_read 读这一页的文字（告诉用户要看图得换云端模型）。".into()),
        "pdf_render" if room == 0 => Err("这条回答已经看了够多的图片，不能再看了：用 pdf_read 读文字。".into()),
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

/// Runs one call through `engine` (slow: off the main thread). The model's file names become the real paths, the only
/// files the engine may read. `yes`: the user said yes to what this call costs (after `Called::Quote`).
pub fn call(name: &str, args: &Value, allowed: &[Allowed], keys: &Keys, mode: Mode, yes: bool) -> Result<Called, String> {
    call_with(catalog(), name, args, allowed, keys, mode, yes)
}

/// `call` with a given list (tests: the installed engine's).
pub fn call_with(cat: &Catalog, name: &str, args: &Value, allowed: &[Allowed], keys: &Keys, mode: Mode, yes: bool) -> Result<Called, String> {
    let engine = cat.engine.as_ref().ok_or_else(|| cat.problem.clone().unwrap_or_else(|| "没有 engine".into()))?;
    let mut args = args.clone();
    let mut read: Vec<PathBuf> = vec![];
    if let Some(o) = args.as_object_mut() {
        for key in ["file", "files"] {
            let Some(v) = o.get_mut(key) else { continue };
            let ids: Vec<&mut Value> = match v {
                Value::Array(a) => a.iter_mut().collect(),
                one => vec![one],
            };
            for id in ids {
                let Some(want) = id.as_str() else { continue };
                let a = resolve(allowed, want)?;
                *id = json!(a.path.to_string_lossy());
                read.push(a.path.clone());
            }
        }
    }
    let (app, ledger) = app_and_ledger(mode);
    let mut context = Context { app: Some(app), read: Some(read), ledger, overrides: cat.overrides.clone(), ..Context::default() };
    if let Some((id, key)) = &keys.mathpix {
        context.keys.insert("mathpix_app_id".into(), id.clone());
        context.keys.insert("mathpix_app_key".into(), key.clone());
    }
    if let Some(t) = &keys.tavily {
        context.keys.insert("tavily".into(), t.clone());
    }
    engine.call(name, &args, &context, &Options { yes, ..Options::default() })
}

/// The real paths in what the engine said, back to the names the model knows.
fn back_to_names(text: &str, allowed: &[Allowed]) -> String {
    let mut t = text.to_string();
    for a in allowed {
        t = t.replace(&*a.path.to_string_lossy(), &a.id);
    }
    t
}

/// What a failed call tells the model (and the 「查了」 entry).
pub fn failed(name: &str, e: &ToolError) -> Answer {
    let spent = e.usage.as_ref().filter(|u| u.usd > 0.0).map(|u| format!("（已花 ${:.3}）", u.usd)).unwrap_or_default();
    let what = if name.starts_with("pdf_") { "PDF" } else { "引擎" };
    Answer { module: None, label: format!("{what} · {name} · 没成{spent}"), state: "failed", text: format!("没成：{}{spent}\n下一步：{}", e.message, e.hint), records: vec![] }
}

fn base64(bytes: &[u8]) -> String {
    crate::youzi::office::base64(bytes)
}

fn rects_of(v: &Value) -> Option<Vec<[f64; 4]>> {
    let list: Vec<[f64; 4]> = v.as_array()?.iter().filter_map(|r| Some([r["x"].as_f64()?, r["y"].as_f64()?, r["width"].as_f64()?, r["height"].as_f64()?])).collect();
    (!list.is_empty()).then_some(list)
}

/// A call's result as the model gets it: the engine's text, its long pages inline, what it read numbered as sources
/// (with the PDF place), and its page images (at most `room`, for a cloud model; `before`: images already queued for
/// the next message, so the numbers say which ones are these).
pub fn answer(name: &str, file: Option<&Allowed>, allowed: &[Allowed], out: &Done, sources: &mut Sources, cloud: bool, room: usize, before: usize, budget: i64) -> (Answer, Vec<Image>) {
    let mut text = back_to_names(out.text.trim_end(), allowed);
    let data = &out.data;
    let cite = |sources: &mut Sources, page: i64, label: Option<&str>, rects: Option<Vec<[f64; 4]>>, content: &str| -> Option<i64> {
        let f = file?;
        let title = format!("{} · 第 {page} 页", f.name());
        Some(sources.pdf(f.artifact, f.kb.as_ref(), &title, &f.detail(), page, label, rects, content))
    };
    let mut numbers: Vec<String> = vec![];
    let mut label = match catalog().get(name).map(|(e, _)| e.as_str()) {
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
            let usd = out.usage.as_ref().map_or(0.0, |u| u.usd);
            label = format!("PDF · Mathpix 识别《{}》{} 页 · ${usd:.3}", file.map(Allowed::name).unwrap_or(""), data["pages"].as_array().map_or(0, Vec::len));
        }
        "pdf_mathpix_quote" => label = format!("PDF · Mathpix 报价 · ${:.3}", data["usd"].as_f64().unwrap_or(0.0)),
        "pdf_outline" => label = format!("PDF · 《{}》的目录", file.map(Allowed::name).unwrap_or("")),
        "pdf_info" => label = format!("PDF · 《{}》的信息", file.map(Allowed::name).unwrap_or("")),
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
        } else if a.mime_type.starts_with("text/") {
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
    if let Some(next) = &out.next {
        text.push_str(&format!("\n\n后面还有：接着读把这些参数原样再调用一次 {name}：{}", back_to_names(&next.to_string(), allowed)));
    }
    if !numbers.is_empty() {
        text.push_str(&format!("\n\n引用时标：{}", numbers.join("、")));
    }
    if crate::youzi::context::estimate(&text) > budget {
        text = clip(&text, (budget.max(200) * 2) as usize);
    }
    (Answer { module: None, label, state: "ok", text, records: vec![] }, images)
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

/// The card was answered 是.
pub fn said_yes(answer: &str) -> bool {
    answer.lines().any(|l| l.trim() == "→ 是")
}

#[cfg(test)]
mod tests {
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
    fn a_local_model_reads_without_images_and_a_cloud_one_within_the_room_left() {
        assert!(adjust("pdf_render", json!({}), false, 8).is_err());
        assert!(adjust("pdf_render", json!({}), true, 0).is_err());
        assert_eq!(adjust("pdf_read", json!({ "file": "a" }), false, 8).unwrap()["images"], false);
        assert_eq!(adjust("pdf_read", json!({ "max_images": 9 }), true, 3).unwrap()["max_images"], 3);
        assert_eq!(adjust("pdf_find", json!({ "query": "x" }), false, 0).unwrap()["query"], "x");
    }

    #[test]
    fn the_engines_tools_go_with_their_skills_and_change_no_file() {
        use crate::youzi::skills::{FILES, PDF};
        let defs = definitions(&[PDF]);
        let names: Vec<&str> = defs.iter().filter_map(|d| d["function"]["name"].as_str()).collect();
        assert!(names.contains(&"pdf_read") && names.contains(&"pdf_find") && names.contains(&"pdf_mathpix"), "{names:?}");
        assert!(!names.contains(&"pdf_edit") && !names.contains(&"pdf_split"), "no tool that writes: {names:?}");
        assert!(definitions(&[FILES]).is_empty());
        assert_eq!(skill_of("pdf_read"), PDF);
        assert!(metered("pdf_mathpix") && !metered("pdf_mathpix_quote"));
    }

    /// Through the installed `engine` (skipped when it isn't): reads and finds become page citations with boxes and images.
    #[test]
    fn reads_and_finds_become_page_citations_with_boxes_and_images() {
        let Some(cat) = installed_for_tests() else { return };
        assert!(cat.get("pdf_read").is_some() && cat.get("word_read").is_some());
        let dir = crate::db::tests::temp_dir("enginekit-run");
        let all = allowed(&dir);
        let done = |c: Result<Called, String>| match c.unwrap() {
            Called::Done(d) => d,
            other => panic!("{other:?}"),
        };
        let keys = Keys::default();
        let mut sources = Sources::default();
        // read two pages with images (a cloud model with room for one)
        let args = adjust("pdf_read", json!({ "file": "假期.pdf", "pages": [1, 2] }), true, 1).unwrap();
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
        let hit = &sources.0[2];
        assert_eq!((hit.artifact_id, hit.pdf_page), (Some(7), Some(2)));
        assert!(hit.pdf_rects.as_ref().is_some_and(|r| !r.is_empty() && r[0][2] > 0.0));
        // a local model: no image is sent
        let out = done(run(&cat, "pdf_read", &adjust("pdf_read", json!({ "file": "合同.pdf", "pages": [1] }), false, 8).unwrap(), &all, &keys));
        let (_, images) = answer("pdf_read", resolve(&all, "合同.pdf").ok(), &all, &out, &mut sources, false, 8, 0, 4000);
        assert!(images.is_empty());
        // a file that isn't this question's: not even handed to the engine
        assert!(run(&cat, "pdf_info", &json!({ "file": "/etc/hosts" }), &all, &keys).unwrap_err().contains("没有"));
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
        let yes = super::call_with(&cat, "pdf_info", &json!({ "file": "合同.pdf" }), &all, &Keys::default(), Mode::Mock, true).unwrap();
        assert!(matches!(yes, Called::Done(_)));
        let q = ask_question(MATHPIX[1], "合同.pdf", Some(&Quote { service: "Mathpix".into(), unit: "page".into(), units: 3.0, usd: 0.015 }), "最近 24 小时已花 $4.99。");
        assert!(q.question.contains("送 Mathpix 识别《合同.pdf》的 3 页") && q.question.contains("最近 24 小时"), "{}", q.question);
        assert!(said_yes("我的回答：\n送 Mathpix …？\n→ 是") && !said_yes("我的回答：\n送 Mathpix …？\n→ 否"));
    }

    fn run(cat: &Catalog, name: &str, args: &Value, allowed: &[Allowed], keys: &Keys) -> Result<Called, String> {
        super::call_with(cat, name, args, allowed, keys, Mode::Mock, false)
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
        let Ok(Called::Done(found)) = call_with(&cat, "pdf_find", &json!({ "file": "x.pdf", "query": query }), &all, &Keys::default(), Mode::Mock, false) else { panic!() };
        let mut sources = Sources::default();
        let (a, _) = answer("pdf_find", all.first(), &all, &found, &mut sources, false, 0, 0, 8000);
        println!("{}\n{}", a.label, a.text);
        let s = &sources.0[0];
        let page = crate::youzi::cite::pdf_page(&all[0].path, s.pdf_page.unwrap() as u32, s.pdf_rects.as_deref().unwrap_or(&[])).unwrap();
        let boxes: String = page.boxes.iter().map(|b| format!("<span style=\"position:absolute;left:{}%;top:{}%;width:{}%;height:{}%;background:rgba(255,220,0,.45);outline:1px solid red\"></span>", b[0] * 100.0, b[1] * 100.0, b[2] * 100.0, b[3] * 100.0)).collect();
        std::fs::write(out, format!("<!doctype html><meta charset=utf-8><p>{} · 第 {} 页 · {:?}</p><div style=\"position:relative;width:900px\"><img src=\"{}\" style=\"width:100%;display:block\">{boxes}</div>", s.title, s.pdf_page.unwrap(), page.label, page.image)).unwrap();
    }
}
