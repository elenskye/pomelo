//! 出处: what a reply is given gets a number — the question's retrieved 知识库 passages first
//! (reading::prompt shows them as 【[1] 文件 · 第 3 页】; they keep their source and file to open), then the records
//! 柚子's search finds — and the reply marks what it used with [n]. The list is kept per run (`run_sources`) as it
//! grows; the page shows the cited ones under the reply and opens them (records like a 全局搜索 hit,
//! passages as their text). Memories are not numbered (they keep their own list).
//! - pomelo_search: words and meaning together, reranked (search::query, Way::Both), within what
//!   this answer may read (hidden modules never; for a cloud model only modules allowed there).
//!   私密 conversations never (library.rs).
//!   A record found again keeps its number.
//! - pomelo_read: the whole of a numbered record (data::record_text; items open their trip /
//!   template; 柚子 messages from youzi.db), checked again against the same rules (见字如面: an article
//!   locked or put in the trash since it was found is not read).
//! - Earlier results re-sent with a later question lose their numbers (`unnumbered`): numbers
//!   belong to their own reply.
//! - Web pages (skills/: 联网搜索, 书单 / 影单检索) are numbered too (kind web, with
//!   their url; the same url keeps its number) and open in the browser.
//! - PDF pages (1.2.0, skills/enginekit.rs): what the pdf_* tools read or found keeps its place — the physical page, its
//!   label, pdf_find's boxes (`pdf_*` columns) — and opens as that page drawn with the boxes on it (`youzi_pdf_page`).

use super::data::{self, clip, Access, Answer, PageRef};
use super::reading::{self, Kind};
use crate::modules::common::err;
use crate::modules::custom::Template;
use crate::search::query::{self, Found, Way};
use crate::search::sources as index_sources;
use crate::AppState;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

pub const SEARCH: &str = "pomelo_search";
pub const READ: &str = "pomelo_read";
const RESULTS: usize = 12;
const SNIPPET_CHARS: usize = 120;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub n: i64,
    /// record | passage | web
    pub kind: String,
    pub module: Option<String>,
    pub record_kind: Option<String>,
    pub id: Option<i64>,
    pub parent: Option<i64>,
    pub day: Option<String>,
    pub artifact_id: Option<i64>,
    pub segment: Option<i64>,
    /// A record's title, or a passage's 「资料名 · 第 3 页」.
    pub title: String,
    /// What kind of record and where (「笔记 · 2026/10/01」).
    pub detail: Option<String>,
    /// What the model was given.
    pub content: String,
    /// A web page (kind web).
    #[serde(default)]
    pub url: Option<String>,
    /// A 知识库 passage: its source and file (relative to the folder; "" for a web page).
    #[serde(default)]
    pub kb_source: Option<i64>,
    #[serde(default)]
    pub kb_path: Option<String>,
    /// A PDF page (柚子's pdf_* tools, 1.2.0): the physical page (from 1), the label printed on it, the boxes pdf_find
    /// matched ([x, y, w, h] in PDF points, bottom-left origin, CropBox offset kept).
    #[serde(default)]
    pub pdf_page: Option<i64>,
    #[serde(default)]
    pub pdf_label: Option<String>,
    #[serde(default)]
    pub pdf_rects: Option<Vec<[f64; 4]>>,
}

/// One reply's numbered list.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sources(pub Vec<Source>);

/// 「笔记」「出行物品」「柚子对话」…
fn label(module: &str, kind: &str) -> &'static str {
    index_sources::source(module, kind).map_or("记录", |(_, s)| s.label)
}

/// 「笔记 · 2026/10/01」「任务 · 学业 · 已完成」
fn detail(f: &Found) -> String {
    let day = f.day.as_deref().map(|d| d.replace('-', "/"));
    [Some(label(&f.module, f.kind).to_string()), f.detail.clone(), day].into_iter().flatten().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ")
}

/// A passage that is one page of a PDF (「x.pdf · 第 3 页」, 「… · 本机识别」) opens as that page: a 知识库 file by its
/// path, a stored file (artifact, also one in the Inbox) by its name. Not a page range, a PowerPoint slide or anything else.
fn pdf_page_of(label: &str, kb: Option<&super::knowledge::KbRef>, artifact: i64) -> Option<i64> {
    let name = match kb {
        Some(k) if !k.path.is_empty() => k.path.as_str(),
        _ if artifact > 0 => &label[..label.rfind(" · 第 ")?],
        _ => return None,
    };
    super::files::page_of(label).filter(|_| super::scans::is_pdf(name))
}

impl Sources {
    /// The question's retrieved passages (the 知识库's), then excerpts, numbered in the order reading::prompt shows them.
    pub fn of_material(material: &[reading::Source]) -> Sources {
        Sources(
            material
                .iter()
                .filter(|s| s.kind == Kind::Knowledge)
                .chain(material.iter().filter(|s| s.kind == Kind::Excerpt))
                .enumerate()
                .map(|(i, s)| Source {
                    n: i as i64 + 1,
                    kind: "passage".into(),
                    module: None,
                    record_kind: None,
                    id: None,
                    parent: None,
                    day: None,
                    artifact_id: Some(s.artifact).filter(|a| *a > 0),
                    segment: Some(s.ordinal),
                    title: s.label.clone(),
                    detail: Some(match &s.kb {
                        Some(k) => format!("知识库 · {}", k.library),
                        None => "附件和资料".into(),
                    }),
                    content: s.content.clone(),
                    url: None,
                    kb_source: s.kb.as_ref().map(|k| k.source),
                    kb_path: s.kb.as_ref().map(|k| k.path.clone()),
                    pdf_page: pdf_page_of(&s.label, s.kb.as_ref(), s.artifact),
                    pdf_label: None,
                    pdf_rects: None,
                })
                .collect(),
        )
    }

    fn known(&self, f: &Found) -> Option<i64> {
        self.0.iter().find(|s| s.kind == "record" && s.module.as_deref() == Some(f.module.as_str()) && s.record_kind.as_deref() == Some(f.kind) && s.id == Some(f.id)).map(|s| s.n)
    }

    /// The number a found record has or would get.
    fn peek(&self, f: &Found) -> i64 {
        self.known(f).unwrap_or(self.0.len() as i64 + 1)
    }

    /// A found record's number; `true` when it is new.
    fn number(&mut self, f: &Found) -> (i64, bool) {
        if let Some(n) = self.known(f) {
            return (n, false);
        }
        let n = self.0.len() as i64 + 1;
        self.0.push(Source {
            n,
            kind: "record".into(),
            module: Some(f.module.clone()),
            record_kind: Some(f.kind.into()),
            id: Some(f.id),
            parent: f.parent,
            day: f.day.clone(),
            artifact_id: None,
            segment: None,
            title: f.title.clone(),
            detail: Some(detail(f)),
            content: f.snippet.clone(),
            url: None,
            kb_source: None,
            kb_path: None,
            pdf_page: None,
            pdf_label: None,
            pdf_rects: None,
        });
        (n, true)
    }

    /// A stored file's segment (读文件): its number (the same segment keeps its first one).
    pub fn passage(&mut self, artifact: i64, segment: i64, title: &str, detail: &str, content: &str) -> i64 {
        if let Some(s) = self.0.iter().find(|s| s.kind == "passage" && s.kb_source.is_none() && s.artifact_id == Some(artifact) && s.segment == Some(segment)) {
            return s.n;
        }
        let n = self.0.len() as i64 + 1;
        self.0.push(Source { n, kind: "passage".into(), module: None, record_kind: None, id: None, parent: None, day: None, artifact_id: Some(artifact), segment: Some(segment), title: title.into(), detail: Some(detail.into()), content: content.into(), url: None, kb_source: None, kb_path: None, pdf_page: None, pdf_label: None, pdf_rects: None });
        n
    }

    /// A PDF page the pdf_* tools read (1.2.0): `artifact` (an attachment) or `kb` (a 知识库 file), the
    /// physical page, its label, pdf_find's boxes. The same place (page and boxes) keeps its first number.
    #[allow(clippy::too_many_arguments)]
    pub fn pdf(&mut self, artifact: Option<i64>, kb: Option<&super::knowledge::KbRef>, title: &str, detail: &str, page: i64, label: Option<&str>, rects: Option<Vec<[f64; 4]>>, content: &str) -> i64 {
        let (kb_source, kb_path) = (kb.map(|k| k.source), kb.map(|k| k.path.clone()));
        if let Some(s) = self.0.iter().find(|s| s.segment.is_none() && s.pdf_page == Some(page) && s.artifact_id == artifact && s.kb_source == kb_source && s.kb_path == kb_path && s.pdf_rects == rects) {
            return s.n;
        }
        let n = self.0.len() as i64 + 1;
        self.0.push(Source {
            n,
            kind: "passage".into(),
            module: None,
            record_kind: None,
            id: None,
            parent: None,
            day: None,
            artifact_id: artifact,
            segment: None,
            title: title.into(),
            detail: Some(detail.into()),
            content: content.into(),
            url: None,
            kb_source,
            kb_path,
            pdf_page: Some(page),
            pdf_label: label.map(String::from),
            pdf_rects: rects,
        });
        n
    }

    /// A 知识库 passage (查知识库): its number (the same passage keeps its first one).
    pub fn knowledge(&mut self, p: &super::index::Passage) -> i64 {
        let Some(k) = &p.kb else { return self.passage(p.artifact_id, p.segment_ordinal, &p.label, "知识库", &p.content) };
        if let Some(s) = self.0.iter().find(|s| s.kb_source == Some(k.source) && s.kb_path.as_deref() == Some(k.path.as_str()) && s.content == p.content) {
            return s.n;
        }
        let n = self.0.len() as i64 + 1;
        self.0.push(Source {
            n,
            kind: "passage".into(),
            module: None,
            record_kind: None,
            id: None,
            parent: None,
            day: None,
            artifact_id: Some(p.artifact_id).filter(|a| *a > 0),
            segment: Some(p.segment_ordinal),
            title: p.label.clone(),
            detail: Some(format!("知识库 · {}", k.library)),
            content: p.content.clone(),
            url: None,
            kb_source: Some(k.source),
            kb_path: Some(k.path.clone()),
            pdf_page: pdf_page_of(&p.label, Some(k), p.artifact_id),
            pdf_label: None,
            pdf_rects: None,
        });
        n
    }

    /// The number a web page has or would get.
    pub fn peek_web(&self, url: &str) -> i64 {
        self.0.iter().find(|s| s.kind == "web" && s.url.as_deref() == Some(url)).map_or(self.0.len() as i64 + 1, |s| s.n)
    }

    /// A web page's number (the same url keeps its first one); `detail`: the site.
    pub fn web(&mut self, url: &str, title: &str, detail: &str, content: &str) -> i64 {
        if let Some(s) = self.0.iter().find(|s| s.kind == "web" && s.url.as_deref() == Some(url)) {
            return s.n;
        }
        let n = self.0.len() as i64 + 1;
        self.0.push(Source {
            n,
            kind: "web".into(),
            module: None,
            record_kind: None,
            id: None,
            parent: None,
            day: None,
            artifact_id: None,
            segment: None,
            title: title.into(),
            detail: Some(detail.into()),
            content: content.into(),
            url: Some(url.into()),
            kb_source: None,
            kb_path: None,
            pdf_page: None,
            pdf_label: None,
            pdf_rects: None,
        });
        n
    }

    pub fn get(&self, n: i64) -> Option<&Source> {
        self.0.iter().find(|s| s.n == n)
    }
}

// ---------- tools ----------

/// The modules pomelo_search may look in for this answer (conversations are 翻旧对话's, recall.rs).
fn searchable(access: &Access) -> Vec<&'static str> {
    let mut modules: Vec<&'static str> = access.offered().iter().map(|m| m.key).collect();
    for t in [Template::List, Template::Progress] {
        if !access.made_offered(t).is_empty() {
            modules.push(t.as_str());
        }
    }
    modules
}

/// pomelo_search, over the modules this answer may search.
pub fn search_tool(access: &Access) -> Value {
    let modules = searchable(access);
    json!({ "type": "function", "function": {
        "name": SEARCH,
        "description": "按字和按意思一起，跨模块搜 Elen 在柚儿园里的记录\n内容分散在各处时用，如「有没有提到过某某」\n- 范围：待办、书影、绘画、出行、记账、投递、笔记、文章\n  - 重要的日子、收藏的网址、自建的清单 list 和进度 progress\n- 以前聊过的话用 pomelo_recall\n- 结果带编号 [n]，回答里用到时在那句话后面标出\n- 看某条的全部内容用 pomelo_read",
        "parameters": { "type": "object", "properties": {
            "query": { "type": "string", "description": "要找的事，用自然的说法，如「租房」「找工作时的焦虑」" },
            "modules": { "type": "array", "items": { "type": "string", "enum": modules }, "description": "只在这些模块里找，不填就是全部" },
        }, "required": ["query"] },
    } })
}

/// pomelo_read: a search result in full.
pub fn read_tool() -> Value {
    json!({ "type": "function", "function": {
        "name": READ,
        "description": "读某条搜索结果的全部内容",
        "parameters": { "type": "object", "properties": { "n": { "type": "integer", "description": "结果的编号" } }, "required": ["n"] },
    } })
}

/// The part of the system message about searching and citing.
/// (chat/lookups.rs drops the lines naming pomelo_search when it isn't offered.)
pub const INSTRUCTIONS: &str = "## 搜索和出处
- 找分散在各处的内容用 pomelo_search，按意思也能找到，比如「关于某件事记过什么」「有没有提到过」
  - 要看 pomelo_search 某条结果的全部内容，用 pomelo_read
- 回答里用到搜到的记录、检索到的资料段落时，在那句话后面标出它的编号，比如 [2]
  - 只标真的用到的，编号照结果里的写";

fn answer(label: String, state: &'static str, text: String) -> Answer {
    Answer { module: None, label, state, text, records: vec![] }
}

fn est(s: &str) -> i64 {
    super::context::estimate(s) + 1
}

/// pomelo_search's request (None + the answer when the arguments don't make one).
pub fn request(access: &Access, arguments: &str) -> Result<query::Request, Answer> {
    let args: Value = serde_json::from_str(arguments).unwrap_or(Value::Null);
    let q = args["query"].as_str().unwrap_or("").trim().to_string();
    if q.is_empty() {
        return Err(answer("搜索 · 没有要找的内容".into(), "failed", "没搜：query 不能为空。".into()));
    }
    let allowed = searchable(access);
    let mut modules: Vec<String> = args["modules"].as_array().into_iter().flatten().filter_map(|v| v.as_str()).filter(|m| allowed.contains(m)).map(String::from).collect();
    if modules.is_empty() {
        modules = allowed.into_iter().map(String::from).collect();
    }
    Ok(query::Request { text: q, way: Way::Both, modules, kinds: vec![], for_cloud: access.cloud, limit: Some(RESULTS) })
}

/// Runs pomelo_search: new records join `sources`. 私密 conversations are left out.
pub async fn search(app: &AppHandle, access: &Access, sources: &mut Sources, arguments: &str, budget: i64) -> Answer {
    let mut req = match request(access, arguments) {
        Ok(r) => r,
        Err(a) => return a,
    };
    let private = app.state::<AppState>().youzi.with_db(|c| super::library::private_ids(c)).unwrap_or_default();
    if !private.is_empty() {
        req.limit = Some(RESULTS * 2);
    }
    match query::search(app, &req).await {
        Ok(mut found) => {
            leave_private(&mut found.found, &private);
            found.found.truncate(RESULTS);
            results(&req.text, &found, sources, budget)
        }
        Err(e) => answer(format!("搜索「{}」· 没搜成", clip(&req.text, 20)), "failed", format!("没搜成：{e}")),
    }
}

/// Drops results from 私密 conversations (a message's parent is its conversation).
pub fn leave_private(found: &mut Vec<Found>, private: &std::collections::HashSet<i64>) {
    found.retain(|f| f.module != "youzi" || !private.contains(&if f.kind == "session" { f.id } else { f.parent.unwrap_or_default() }));
}

/// What the model gets for `found`: numbered lines while they fit `budget`.
pub fn results(q: &str, found: &query::Answer, sources: &mut Sources, budget: i64) -> Answer {
    let budget = budget.min(data::MAX_RESULT);
    let head = if found.found.is_empty() { format!("没有找到和「{q}」有关的记录。") } else { format!("和「{q}」有关的记录（按相关程度排）：") };
    let mut lines = vec![head];
    let mut used = est(&lines[0]);
    let mut shown = 0;
    for f in &found.found {
        let n = sources.peek(f);
        let snippet = clip(&f.snippet, SNIPPET_CHARS);
        let line = if snippet.is_empty() || snippet == clip(&f.title, SNIPPET_CHARS) {
            format!("[{n}] {}「{}」", detail(f), clip(&f.title, 60))
        } else {
            format!("[{n}] {}「{}」：{snippet}", detail(f), clip(&f.title, 60))
        };
        if used + est(&line) > budget {
            break;
        }
        used += est(&line);
        sources.number(f);
        lines.push(line);
        shown += 1;
    }
    if shown < found.found.len() {
        lines.push(format!("……还有 {} 条没列出（可以换个更具体的说法再搜）", found.found.len() - shown));
    }
    if let Some(note) = &found.note {
        lines.push(format!("（{note}）"));
    }
    answer(format!("搜索「{}」· {shown} 条", clip(&q, 20)), "ok", lines.join("\n"))
}

/// Runs pomelo_read.
pub fn read(app: &AppHandle, access: &Access, sources: &Sources, arguments: &str, today: &str, budget: i64) -> Answer {
    let st = app.state::<AppState>();
    read_with(access, sources, arguments, budget, |module, kind, id| {
        if module == "youzi" {
            st.youzi.with_db(|c| conversation_text(c, kind, id))
        } else {
            st.with_db(|c| data::record_text(c, today, &PageRef { kind: kind.into(), id }).map(|(_, text, _)| text))
        }
    })
}

/// The source pomelo_read's `n` asks for.
pub fn numbered<'a>(sources: &'a Sources, arguments: &str) -> Option<&'a Source> {
    let args: Value = serde_json::from_str(arguments).unwrap_or(Value::Null);
    let n = args["n"].as_i64().or_else(|| args["n"].as_str().and_then(|s| s.trim_matches(|c| c == '[' || c == ']').parse().ok()))?;
    sources.get(n)
}

/// pomelo_read with `fetch` (module, kind, id → the whole text) doing the reading.
pub fn read_with(access: &Access, sources: &Sources, arguments: &str, budget: i64, fetch: impl FnOnce(&str, &str, i64) -> Result<String, String>) -> Answer {
    let Some(s) = numbered(sources, arguments) else {
        return answer("读全文 · 没有这个编号".into(), "failed", "没有这个编号的结果：先用 pomelo_search 搜，再用结果前面的编号。".into());
    };
    let label = format!("读了 [{}] {}", s.n, clip(&s.title, 20));
    if s.kind == "passage" || s.kind == "web" {
        return answer(label, "ok", format!("[{}] {}\n{}", s.n, s.title, s.content));
    }
    let (module, kind, id) = (s.module.clone().unwrap_or_default(), s.record_kind.clone().unwrap_or_default(), s.id.unwrap_or_default());
    if !access.allows(super::data::cloud_key(&module, &kind)) {
        return answer(label, "blocked", "没读：这个模块现在不能读（隐藏了，或不发给现在用的云端模型）。".into());
    }
    // an item opens its trip / template
    let (kind, id) = match kind.as_str() {
        "trip_item" => ("trip".to_string(), s.parent.unwrap_or(id)),
        "template_item" => ("template".to_string(), s.parent.unwrap_or(id)),
        _ => (kind, id),
    };
    let full = fetch(&module, &kind, id);
    match full {
        Ok(text) => {
            let text = format!("[{}] {}\n{}", s.n, s.title, text);
            let cut: String = if est(&text) > budget.min(data::MAX_RESULT) { text.chars().take((budget.min(data::MAX_RESULT) as usize).max(200)).collect::<String>() + "……（后面略）" } else { text };
            answer(label, "ok", cut)
        }
        Err(e) => answer(label, "failed", format!("没读成：{e}")),
    }
}

/// A 柚子 conversation (title) or one of its messages, as text.
fn conversation_text(c: &Connection, kind: &str, id: i64) -> Result<String, String> {
    let private: Option<bool> = if kind == "session" {
        c.query_row("SELECT private FROM sessions WHERE id = ?1", [id], |r| r.get(0)).ok()
    } else {
        c.query_row("SELECT s.private FROM messages m JOIN sessions s ON s.id = m.session_id WHERE m.id = ?1", [id], |r| r.get(0)).ok()
    };
    if private == Some(true) {
        return Err("这个对话是私密的".into());
    }
    if kind == "session" {
        return c.query_row("SELECT title FROM sessions WHERE id = ?1", [id], |r| r.get::<_, String>(0)).map(|t| format!("对话：{t}")).map_err(|_| "这个对话已经删了".to_string());
    }
    let (session, title, kind): (i64, String, String) = c
        .query_row("SELECT s.id, s.title, s.kind FROM messages m JOIN sessions s ON s.id = m.session_id WHERE m.id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .map_err(|_| "这条消息已经删了".to_string())?;
    // with the two messages before and after it
    let mut st = c
        .prepare(
            "SELECT id, role, content, date(created_at, 'localtime') FROM (
               SELECT * FROM (SELECT * FROM messages WHERE session_id = ?1 AND id < ?2 AND state = 'complete' AND role IN ('user', 'assistant') ORDER BY id DESC LIMIT 2)
               UNION ALL SELECT * FROM messages WHERE id = ?2
               UNION ALL SELECT * FROM (SELECT * FROM messages WHERE session_id = ?1 AND id > ?2 AND state = 'complete' AND role IN ('user', 'assistant') ORDER BY id LIMIT 2)
             ) ORDER BY id",
        )
        .map_err(err)?;
    let rows = st.query_map(params![session, id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?))).map_err(err)?;
    let mut parts = vec![];
    for row in rows {
        let (mid, role, content, day) = row.map_err(err)?;
        let who = if role == "user" { "Elen" } else { "你" };
        parts.push(format!("{}{who}（{day}）：\n{content}", if mid == id { "▶ " } else { "" }));
    }
    let name = if kind == super::talk::MAIN { "主对话".to_string() } else { title };
    Ok(format!("对话：{name}（▶ 是搜到的那条，前后各两条一起给）\n\n{}", parts.join("\n\n")))
}

// ---------- youzi.db ----------

pub fn save(conn: &Connection, run_id: i64, s: &Source) -> Result<(), String> {
    conn.execute(
        "INSERT OR REPLACE INTO run_sources (run_id, n, kind, module, record_kind, ref_id, parent, day, artifact_id, segment_ordinal, title, detail, content, url, kb_source, kb_path, pdf_page, pdf_label, pdf_rects)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)",
        params![run_id, s.n, s.kind, s.module, s.record_kind, s.id, s.parent, s.day, s.artifact_id, s.segment, s.title, s.detail, s.content, s.url, s.kb_source, s.kb_path, s.pdf_page, s.pdf_label, s.pdf_rects.as_ref().map(|r| serde_json::to_string(r).unwrap_or_default())],
    )
    .map(|_| ())
    .map_err(err)
}

pub fn of_run(conn: &Connection, run_id: i64) -> Result<Vec<Source>, String> {
    let mut st = conn
        .prepare("SELECT n, kind, module, record_kind, ref_id, parent, day, artifact_id, segment_ordinal, title, detail, content, url, kb_source, kb_path, pdf_page, pdf_label, pdf_rects FROM run_sources WHERE run_id = ?1 ORDER BY n")
        .map_err(err)?;
    let rows = st
        .query_map([run_id], |r| {
            Ok(Source {
                n: r.get(0)?,
                kind: r.get(1)?,
                module: r.get(2)?,
                record_kind: r.get(3)?,
                id: r.get(4)?,
                parent: r.get(5)?,
                day: r.get(6)?,
                artifact_id: r.get(7)?,
                segment: r.get(8)?,
                title: r.get(9)?,
                detail: r.get(10)?,
                content: r.get(11)?,
                url: r.get(12)?,
                kb_source: r.get(13)?,
                kb_path: r.get(14)?,
                pdf_page: r.get(15)?,
                pdf_label: r.get(16)?,
                pdf_rects: r.get::<_, Option<String>>(17)?.and_then(|j| serde_json::from_str(&j).ok()),
            })
        })
        .map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

/// The numbers [n] a reply's text cites, in order of first use.
pub fn cited(text: &str, sources: &[Source]) -> Vec<i64> {
    let mut out = vec![];
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        // [n], or the full-width ［n］ some models write in Chinese
        if let Some(end) = match chars[i] { '[' => Some(']'), '［' => Some('］'), _ => None } {
            let digits: String = chars[i + 1..].iter().take_while(|c| c.is_ascii_digit()).collect();
            let close = i + 1 + digits.len();
            if !digits.is_empty() && chars.get(close) == Some(&end) && chars.get(close + 1) != Some(&'(') {
                if let Ok(n) = digits.parse::<i64>() {
                    if sources.iter().any(|s| s.n == n) && !out.contains(&n) {
                        out.push(n);
                    }
                }
            }
        }
        i += 1;
    }
    out
}

/// Earlier results for a later question: "[3] 笔记…" lines become "- 笔记…".
pub fn unnumbered(text: &str) -> String {
    text.lines()
        .map(|l| match l.strip_prefix('[').and_then(|r| r.split_once("] ")).filter(|(d, _)| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit())) {
            Some((_, rest)) => format!("- {rest}"),
            None => l.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(module: &'static str, kind: &'static str, id: i64, title: &str) -> Found {
        Found { module: module.into(), kind, id, title: title.into(), detail: None, parent: None, day: Some("2026-10-01".into()), snippet: format!("{title}的片段"), score: 1.0, by: Way::Both }
    }

    #[test]
    fn passages_first_then_records_keep_their_numbers() {
        let material = vec![
            reading::Source { kind: Kind::Attachment, artifact: 9, ordinal: 0, name: "附件".into(), label: "附件".into(), content: "x".into(), kb: None, earlier: false },
            reading::Source { kind: Kind::Excerpt, artifact: 3, ordinal: 2, name: "租房.md".into(), label: "租房.md · 押金".into(), content: "押金怎么退".into(), kb: None, earlier: false },
            reading::Source { kind: Kind::Knowledge, artifact: 0, ordinal: 1, name: String::new(), label: "合同.md · 第 2 段".into(), content: "合同".into(), kb: Some(super::super::knowledge::KbRef { source: 4, path: "合同.md".into(), library: "生活".into() }), earlier: false },
        ];
        let mut s = Sources::of_material(&material);
        // the 知识库 passage first, with what opens its file; then the excerpt
        let k = &s.0[0];
        assert_eq!((s.0.len(), k.n, k.kind.as_str(), k.segment), (2, 1, "passage", Some(1)));
        assert_eq!((k.artifact_id, k.kb_source, k.kb_path.as_deref(), k.detail.as_deref()), (None, Some(4), Some("合同.md"), Some("知识库 · 生活")));
        assert_eq!((s.0[1].n, s.0[1].artifact_id, s.0[1].detail.as_deref()), (2, Some(3), Some("附件和资料")));
        assert_eq!(s.number(&found("notes", "note", 7, "看房")), (3, true));
        assert_eq!(s.number(&found("books", "book", 7, "小王子")), (4, true));
        assert_eq!(s.number(&found("notes", "note", 7, "看房")), (3, false)); // found again: same number
        assert_eq!(s.get(3).unwrap().detail.as_deref(), Some("笔记 · 2026/10/01"));
    }

    /// A cited passage that is one page of a PDF opens as that page (requirements「出处」); other passages as their text.
    #[test]
    fn passages_of_one_pdf_page_open_as_that_page() {
        let kb = |path: &str| Some(super::super::knowledge::KbRef { source: 4, path: path.into(), library: "生活".into() });
        let one = |kind, artifact, label: &str, kb| reading::Source { kind, artifact, ordinal: 0, name: String::new(), label: label.into(), content: "x".into(), kb, earlier: false };
        let material = vec![
            one(Kind::Excerpt, 3, "合同 · 附录.pdf · 第 4 页", None),
            one(Kind::Excerpt, 3, "讲稿.pptx · 第 2 页", None),
            one(Kind::Knowledge, 0, "简报.pdf · 第 2 页", kb("2026/简报.pdf")),
            one(Kind::Knowledge, 0, "扫描.PDF · 第 5 页 · 本机识别", kb("扫描.PDF")),
            one(Kind::Knowledge, 0, "简报.pdf · 第 3–4 页", kb("简报.pdf")),
            one(Kind::Knowledge, 0, "合同.md · 第 2 段", kb("合同.md")),
            one(Kind::Excerpt, 0, "长文.pdf · 第 7 页", None),
            one(Kind::Knowledge, 6, "租约.pdf · 第 2 页 · 本机识别", kb("")),
            one(Kind::Knowledge, 7, "收据.png · 本机识别", kb("")),
        ];
        let s = Sources::of_material(&material);
        assert_eq!(s.0.iter().map(|x| x.pdf_page).collect::<Vec<_>>(), vec![Some(2), Some(5), None, None, Some(2), None, Some(4), None, None]);
        // 查知识库 the same way; a pdf_* page of that file still gets its own number
        let mut s = Sources::default();
        let p = super::super::index::Passage { artifact_id: 0, segment_ordinal: 1, label: "简报.pdf · 第 2 页".into(), content: "游客".into(), kb: kb("2026/简报.pdf") };
        let n = s.knowledge(&p);
        assert_eq!((s.0[0].pdf_page, s.0[0].kb_path.as_deref()), (Some(2), Some("2026/简报.pdf")));
        assert_ne!(s.pdf(None, kb("2026/简报.pdf").as_ref(), "简报.pdf · 第 2 页", "知识库 · 生活", 2, None, None, "游客"), n);
    }

    #[test]
    fn cited_numbers_and_unnumbered_results() {
        let s = Sources(vec![Source { n: 1, kind: "record".into(), module: None, record_kind: None, id: None, parent: None, day: None, artifact_id: None, segment: None, title: "t".into(), detail: None, content: String::new(), url: None, kb_source: None, kb_path: None, pdf_page: None, pdf_label: None, pdf_rects: None }; 2]
            .into_iter()
            .enumerate()
            .map(|(i, mut x)| {
                x.n = i as i64 + 1;
                x
            })
            .collect());
        assert_eq!(cited("租房要注意押金 [2]，看房记录见 [1][2]。[9] 不算，[链接](x) 和 [3](y) 也不算", &s.0), [2, 1]);
        assert_eq!(cited("全角的也算：［1］，［3］(y) 不算", &s.0), [1]);
        assert_eq!(unnumbered("和「租房」有关：\n[1] 笔记「看房」\n[12] 书「x」\n[a] 不是"), "和「租房」有关：\n- 笔记「看房」\n- 书「x」\n[a] 不是");
    }

    #[test]
    fn private_conversations_are_not_found_or_read() {
        let c = super::super::store::tests::memory_db();
        c.execute_batch(
            "INSERT INTO sessions (title) VALUES ('租房'), ('秘密');
             INSERT INTO messages (session_id, role, content, state) VALUES (1, 'user', '哪里便宜', 'complete'), (2, 'user', '不能说', 'complete');",
        )
        .unwrap();
        super::super::library::set_private(&c, 2, true).unwrap();
        let private = super::super::library::private_ids(&c).unwrap();
        let mut list = vec![found("youzi", "session", 1, "租房"), found("youzi", "session", 2, "秘密"), Found { parent: Some(2), ..found("youzi", "message", 2, "秘密") }, found("notes", "note", 2, "笔记")];
        leave_private(&mut list, &private);
        assert_eq!(list.iter().map(|f| (f.kind, f.id)).collect::<Vec<_>>(), [("session", 1), ("note", 2)]);
        assert!(conversation_text(&c, "message", 1).unwrap().contains("哪里便宜"));
        assert_eq!(conversation_text(&c, "message", 2), Err("这个对话是私密的".into()));
        assert_eq!(conversation_text(&c, "session", 2), Err("这个对话是私密的".into()));
    }

    #[test]
    fn stored_with_the_run() {
        let c = super::super::store::tests::memory_db();
        c.execute_batch("INSERT INTO sessions (title) VALUES ('t'); INSERT INTO runs (session_id, model, model_name, state) VALUES (1, 'local:x', 'X', 'completed');").unwrap();
        let mut s = Sources::default();
        s.number(&found("notes", "note", 7, "看房"));
        save(&c, 1, &s.0[0]).unwrap();
        save(&c, 1, &s.0[0]).unwrap(); // saved again as it grows: no duplicate
        assert_eq!(of_run(&c, 1).unwrap(), s.0);
        // a PDF page (pdf_* tools): its place comes back as it was; the same place keeps its number
        let kb = super::super::knowledge::KbRef { source: 3, path: "2026/合同.pdf".into(), library: "工作".into() };
        let n = s.pdf(None, Some(&kb), "合同.pdf · 第 4 页", "知识库 · 工作", 4, Some("iv"), Some(vec![[72.0, 700.5, 120.0, 14.0]]), "押金七天内退还");
        assert_eq!(s.pdf(None, Some(&kb), "合同.pdf · 第 4 页", "知识库 · 工作", 4, Some("iv"), Some(vec![[72.0, 700.5, 120.0, 14.0]]), "押金七天内退还"), n);
        assert_ne!(s.pdf(Some(9), None, "合同.pdf · 第 4 页", "附件和资料", 4, None, None, "押金"), n);
        for one in &s.0 {
            save(&c, 1, one).unwrap();
        }
        let back = of_run(&c, 1).unwrap();
        assert_eq!(back, s.0);
        assert_eq!((back[1].pdf_page, back[1].pdf_label.as_deref(), back[1].pdf_rects.as_ref().map(|r| r[0][1])), (Some(4), Some("iv"), Some(700.5)));
    }

    #[test]
    fn a_cited_pdf_page_is_drawn_with_its_boxes_on_it() {
        let dir = crate::db::tests::temp_dir("cite-pdf-page");
        let file = dir.join("a.pdf");
        std::fs::write(&file, crate::youzi::pdf::tests::sample_pdf(&["First words here", "Second page words"])).unwrap();
        // sample pages are 300 × 200 pt; a box at the text line (x 20, y 100)
        let p = pdf_page(&file, 2, &[[20.0, 95.0, 150.0, 20.0], [0.0, 0.0, 0.0, 0.0]]).unwrap();
        assert!(p.image.starts_with("data:image/jpeg;base64,"));
        assert_eq!(p.boxes.len(), 1);
        let b = p.boxes[0];
        assert!((b[0] - 20.0 / 300.0).abs() < 1e-6 && (b[1] - 85.0 / 200.0).abs() < 1e-6 && (b[3] - 0.1).abs() < 1e-6, "{b:?}");
        assert!(pdf_page(&dir.join("gone.pdf"), 1, &[]).unwrap_err().contains("找不到"));
        assert!(pdf_page(&file, 9, &[]).is_err());
    }

    /// 见字如面: found while readable, then locked or put in the trash: not read; hidden / not for this cloud model: blocked.
    #[test]
    fn an_article_locked_or_trashed_since_is_not_read() {
        use crate::modules::articles;
        let c = crate::db::tests::memory_db();
        let add = |t: &str| articles::create(&c, serde_json::from_value(json!({ "content": t })).unwrap()).unwrap().id;
        let (open, shut, gone) = (add("# 东京\n早上被香味叫醒。"), add("# 信\n生日快乐"), add("# 草稿\n不要了"));
        let mut s = Sources::default();
        for (id, t) in [(open, "东京"), (shut, "信"), (gone, "草稿")] {
            s.number(&found("articles", "article", id, t));
        }
        articles::set_locked(&c, shut, true, &crate::modules::vault::test_key()).unwrap();
        articles::trash(&c, gone).unwrap();
        let read = |access: &Access, n: i64| read_with(access, &s, &format!(r#"{{"n":{n}}}"#), 2000, |_, kind, id| data::record_text(&c, "2026-10-12", &PageRef { kind: kind.into(), id }).map(|(_, t, _)| t));
        let a = read(&Access::default(), 1);
        assert!(a.state == "ok" && a.text.contains("早上被香味叫醒。") && a.text.contains("正文（Markdown）"), "{}", a.text);
        for n in [2, 3] {
            let a = read(&Access::default(), n);
            assert!(a.state == "failed" && !a.text.contains("生日") && !a.text.contains("不要了"), "{}", a.text);
        }
        assert_eq!(read(&Access { hidden: vec!["articles".into()], ..Default::default() }, 1).state, "blocked");
        assert_eq!(read(&Access { cloud: true, cloud_allowed: vec!["notes".into()], ..Default::default() }, 1).state, "blocked");
        assert_eq!(read(&Access { cloud: true, cloud_allowed: vec!["articles".into()], ..Default::default() }, 1).state, "ok");
    }
}

// ---------- a cited PDF page ----------

/// A cited PDF page as the dialog shows it: the page drawn (a data URL), pdf_find's boxes on it (left, top, width,
/// height as fractions of the image), the label printed on it.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfPage {
    pub image: String,
    pub boxes: Vec<[f64; 4]>,
    pub label: Option<String>,
}

/// Draws page `page` of the PDF at `path`, its boxes (PDF points) placed on the image. Slow: off the main thread.
pub fn pdf_page(path: &std::path::Path, page: u32, rects: &[[f64; 4]]) -> Result<PdfPage, String> {
    let data = std::fs::read(path).map_err(|_| "原文件找不到了，可能已经移走或删除".to_string())?;
    let doc = super::pdf::open(&data)?;
    let image = doc.render(page, engine_pdf::ImageFormat::Jpeg, 1400).map_err(super::pdf::error_text)?;
    let geometry = doc.page_box(page).map_err(super::pdf::error_text)?;
    let boxes = rects
        .iter()
        .map(|r| {
            let on = geometry.on_image(&engine_pdf::edit::Rect { x: r[0], y: r[1], width: r[2], height: r[3] });
            [on.x, on.y, on.width, on.height]
        })
        .filter(|b| b[2] > 0.0 && b[3] > 0.0)
        .collect();
    Ok(PdfPage { image: format!("data:image/jpeg;base64,{}", super::office::base64(&image.bytes)), boxes, label: doc.label(page) })
}

/// A cited PDF page (an attachment or a stored copy by `artifact_id`, a 知识库 folder's file by `kb_source` and `kb_path`).
#[tauri::command]
pub async fn youzi_pdf_page(app: tauri::AppHandle, artifact_id: Option<i64>, kb_source: Option<i64>, kb_path: Option<String>, page: u32, rects: Option<Vec<[f64; 4]>>) -> Result<PdfPage, String> {
    use tauri::Manager;
    let st = app.state::<crate::AppState>();
    let path = match (kb_source, kb_path, artifact_id) {
        (Some(source), Some(rel), _) if !rel.is_empty() => {
            let src = st.youzi.with_db(|c| super::knowledge::source(c, source))?;
            super::knowledge::file_path(&src, &rel)?
        }
        (_, _, Some(id)) => {
            let dir = st.youzi.files_dir().to_path_buf();
            st.youzi.with_db(|c| super::files::path_of(c, &dir, id))?
        }
        _ => return Err("找不到这一页的文件".into()),
    };
    tauri::async_runtime::spawn_blocking(move || pdf_page(&path, page, &rects.unwrap_or_default())).await.map_err(|e| e.to_string())?
}
