//! 柚子 helps in the edit panels (润色和补全): one model call each, thinking as its 模型预设 says (面板帮手),
//! nothing kept in 柚子's conversations. Results only go into the panel or a list to pick from — the
//! user saves / adds (undoable as usual); nothing here writes Pomelo data.
//! - 润色: a note rewritten to this time's request (任务内容、目标复盘、投递备注、书影 / 课节 / 出行 /
//!   收支的备注; never 念念不忘).
//! - 补全: 书影 (作者 / 导演、国家、类型 from the model's own knowledge), JD (公司、岗位、地点), a task's
//!   子任务, what a trip may have forgotten (names + 类别), a website work's English title and summary
//!   (呦呦漫游, from its Chinese title, summary and the start of its body).
//! - 见字如面 (`article_assist`): 润色 the passage picked, 续写 at the caret (what is before it and after it);
//!   only the proposed text comes back (the page shows it on a card and writes it). A locked article or one
//!   in the trash is refused before any model.
//! - Model (v1.2.5): two 模型预设 (设置 → 柚子 → 面板帮手), `Helper::Write` for writing (润色, 见字如面's 润色 and 续写,
//!   呦呦漫游's English title and summary; `assist.write`, unset = Sonnet 写作) and `Helper::Fill` for the rest
//!   (`assist.fill`, unset = 柚子现在选的); "" = 柚子现在选的. A stopped local model is started first (schedule.rs
//!   `route`). A module a cloud model may not get (钱来钱往 by default) is refused.
//! - Each help's plain-language part is mine to change in the 手册 (prompts.rs, `*_KEY`); the JSON each answers in stays here.

use super::cloud::Level;
use super::data::{self, Access};
use super::provider::{self, Event, Msg, Options};
use super::store::{pref_get, pref_set};
use super::{Mode, Youzi, Route};
use crate::modules::{common, kinds, packing, todo};
use crate::AppState;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;
use tauri::{AppHandle, Manager};

/// The local model picked last (started when a help is asked with none running).
pub const LAST_LOCAL: &str = "model.last_local";
/// Every assist system prompt starts with this (the mock model answers by it).
pub const MARK: &str = "【柚子帮忙】";
const START_WAIT: Duration = Duration::from_secs(180);

// ---------- the model ----------

/// The two kinds of help, each with its own profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Helper {
    Write,
    Fill,
}

impl Helper {
    fn key(self) -> &'static str {
        match self {
            Helper::Write => "assist.write",
            Helper::Fill => "assist.fill",
        }
    }
}

/// Where a help goes: its profile (a deleted one: 柚子现在选的); a stopped local model is started.
async fn route(p: &Youzi, helper: Helper) -> Result<Route, String> {
    let code = p.with_db(|c| Ok(model_choice(c, helper))).unwrap_or(None);
    Ok(super::schedule::route(p, code.as_deref()).await?.0)
}

/// A local model ready for work: the running one (or the one starting), else `want` (if listed),
/// the last used or the first listed, started. Returns the key it started (None: one was there).
pub async fn ready_local(p: &Youzi, want: Option<&str>) -> Result<Option<String>, String> {
    if p.runtime.ready_model().is_some() {
        return Ok(None);
    }
    let status = p.runtime.local_status();
    let mut started = None;
    if !status.working {
        let listed = |k: &String| status.models.iter().any(|m| &m.key == k);
        let last: Option<String> = p.with_db(|c| pref_get(c, LAST_LOCAL)).ok().flatten();
        let key = want.map(String::from).filter(listed).or(last.filter(listed)).or_else(|| status.models.first().map(|m| m.key.clone())).ok_or("没有可用的本地模型")?;
        p.runtime.activate(&key).await;
        p.changed();
        started = Some(key);
    }
    let since = std::time::Instant::now();
    while p.runtime.ready_model().is_none() {
        if since.elapsed() > START_WAIT {
            return Err("本地模型还没准备好，等它就绪再试。".into());
        }
        if let Some(issue) = p.runtime.local_status().issue {
            return Err(format!("本地模型没能启动：{}", issue.title));
        }
        tokio::time::sleep(Duration::from_millis(if p.mode == Mode::Mock { 50 } else { 1000 })).await;
        p.runtime.refresh(false).await;
    }
    Ok(started)
}

/// A module's data may go to this model (a cloud model only gets the allowed ones).
pub(crate) fn check(p: &Youzi, route: &Route, module: &str) -> Result<(), String> {
    let m = data::module(module).ok_or_else(|| format!("没有这个模块：{module}"))?;
    if !route.model.starts_with("cloud:") {
        return Ok(());
    }
    let allowed = p.with_db(|c| Ok(data::cloud_allowed(c, &[])))?;
    let access = Access { cloud: true, cloud_allowed: allowed, ..Default::default() };
    // 钱来钱往's panels are 收支's
    let key = data::cloud_key(m.key, "entry");
    if access.may_send(&data::Query { module: Some(key.into()), label: String::new(), state: "ok".into(), result: String::new(), records: vec![] }) {
        Ok(())
    } else {
        Err(format!("选了云端模型：{}不发给云端。换成本地模型再用。", data::part_label(key).unwrap_or(m.label)))
    }
}

/// A helper's profile code (None: 柚子现在选的). Unset, 写 is Sonnet 写作.
pub fn model_choice(c: &rusqlite::Connection, helper: Helper) -> Option<String> {
    match pref_get::<String>(c, helper.key()).ok().flatten() {
        Some(m) => Some(m).filter(|m| !m.is_empty()),
        None if helper == Helper::Write => Some(format!("{}sonnet-write", super::profiles::CODE)),
        None => None,
    }
}

/// A help's part in use (mine or the built-in one).
fn part(p: &Youzi, key: &str) -> String {
    super::prompts::part_of(p, key)
}

/// One answer, whole, at `level` (with room for it).
async fn ask(route: &Route, level: &Level, system: &str, user: &str, max_tokens: i64) -> Result<String, String> {
    let mut out = String::new();
    let messages = vec![Msg::new("system", &format!("{MARK}{system}")), Msg::new("user", user)];
    provider::stream(route.target.clone(), messages, Options { max_tokens: Some(route.with_thinking(max_tokens, level.thinking())), thinking: Some(level.thinking()), effort: level.effort(), ..Default::default() }, |e| {
        if let Event::Content(t) = e {
            out.push_str(&t);
        }
    })
    .await?;
    Ok(out.trim().to_string())
}

/// The first JSON value (object or array) in a reply, fences and chatter around it ignored.
pub fn json_in(text: &str) -> Option<Value> {
    let starts: Vec<usize> = text.char_indices().filter(|(_, c)| *c == '{' || *c == '[').map(|(i, _)| i).collect();
    for s in starts {
        let mut de = serde_json::Deserializer::from_str(&text[s..]).into_iter::<Value>();
        if let Some(Ok(v)) = de.next() {
            return Some(v);
        }
    }
    None
}

pub(crate) fn field(v: &Value, k: &str, max: usize) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(|s| s.trim().chars().take(max).collect::<String>()).filter(|s| !s.is_empty() && s != "无" && s != "未知")
}

/// A reply that should be just text: no fences, quotes or a leading 「改好的：」.
pub fn clean_text(reply: &str) -> String {
    let mut t = reply.trim();
    if let Some(inner) = t.strip_prefix("```").and_then(|r| r.split_once('\n')).map(|(_, rest)| rest.trim_end().trim_end_matches("```")) {
        t = inner.trim();
    }
    for prefix in ["改好的：", "润色后：", "修改后："] {
        t = t.strip_prefix(prefix).unwrap_or(t).trim();
    }
    for (a, b) in [("「", "」"), ("“", "”"), ("\"", "\"")] {
        if t.starts_with(a) && t.ends_with(b) && t.chars().count() > 2 && !t[a.len()..t.len() - b.len()].contains(b) {
            t = &t[a.len()..t.len() - b.len()];
        }
    }
    t.to_string()
}

// ---------- 润色 ----------

/// The helps' keys in the prompts' list (prompts.rs).
pub const POLISH_KEY: &str = "write.polish";
pub const ARTICLE_POLISH_KEY: &str = "write.article_polish";
pub const ARTICLE_CONTINUE_KEY: &str = "write.article_continue";
pub const SITE_EN_KEY: &str = "write.site_en";
pub const JOB_KEY: &str = "fill.job";
pub const SPLIT_KEY: &str = "fill.split";
pub const NOTE_TASKS_KEY: &str = "fill.note_tasks";
pub const TRIP_KEY: &str = "fill.trip";
pub const QUICK_KEY: &str = "fill.quick";
pub const QUICK_EDIT_KEY: &str = "fill.quick_edit";

pub const POLISH: &str = "你是文字润色助手。按用户这次的要求改写原文，保持原意和原来的语言，保留原文的换行和列表；只输出改好的全文，不要解释，不要加引号或标题。";

#[tauri::command]
pub async fn youzi_polish(app: AppHandle, module: String, text: String, request: String) -> Result<String, String> {
    let (app, module, text, request) = (&app, module.as_str(), text.as_str(), request.as_str());
    if module == "notes" {
        return Err("念念不忘的笔记不润色".into());
    }
    let text = text.trim();
    if text.is_empty() {
        return Err("没有可以润色的文字".into());
    }
    if text.chars().count() > 5000 {
        return Err("文字太长了（最多 5000 字）".into());
    }
    let p = &app.state::<AppState>().youzi;
    let route = route(p, Helper::Write).await?;
    check(p, &route, module)?;
    let request = match request.trim() {
        "" => "改得更通顺、自然，意思不变",
        r => r,
    };
    let user = format!("这次的要求：{request}\n\n原文：\n{text}");
    let out = clean_text(&ask(&route, &route.level, &part(p, POLISH_KEY), &user, (super::context::estimate(text) * 2 + 256).clamp(256, 8192)).await?);
    if out.is_empty() {
        return Err("模型没有给出改好的文字，再试一次吧".into());
    }
    Ok(out)
}

// ---------- 见字如面: 润色、续写 ----------

/// What a help proposes (the page shows it on a card and writes it itself).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistOut {
    pub text: String,
}

pub const ARTICLE_POLISH: &str = "你是文字润色助手。按用户这次的要求改写原文，保持原意和原来的语言。原文是一篇文章里的一段 Markdown：标题、列表、引用、代码、链接、图片、#标签和 [[互链]] 的写法照原样保留，换行也照原文；只输出改好的这段，不要解释，不要加引号或标题。";
pub const ARTICLE_CONTINUE: &str = "你帮用户接着往下写一篇文章。从光标处接着写一两段：顺着前文的意思、语气和语言，和光标后面的内容接得上，用和原文一样的 Markdown 写法。只输出要插在光标处的新文字，不要重复前文，不要解释，不要加引号或标题。";
/// The most a passage to polish may have; what goes along before / after the caret.
const ARTICLE_PASSAGE: usize = 20_000;
const BEFORE_CARET: usize = 6000;
const AFTER_CARET: usize = 1500;

/// 见字如面's 润色 (`text`: the passage picked) and 续写 (`text`: what is before the caret, `after`: after it).
async fn article_assist_on(st: &AppState, id: i64, mode: &str, text: &str, after: Option<&str>, request: Option<&str>) -> Result<AssistOut, String> {
    if mode != "polish" && mode != "continue" {
        return Err(format!("不认识的帮忙：{mode}"));
    }
    let title = st.with_db(|c| {
        let s = crate::modules::articles::list(c, &crate::modules::articles::Filter { view: Some("any".into()), id: Some(id), ..Default::default() })?.pop().ok_or("找不到这篇文章，可能已经被删除了")?;
        if s.locked {
            return Err("这篇加密了：柚子不看加密的文章".to_string());
        }
        if s.trashed {
            return Err("这篇在废纸篓里：先捡回来再让柚子帮忙".to_string());
        }
        Ok(s.title)
    })?;
    let after = after.unwrap_or("");
    let request = request.map(str::trim).filter(|r| !r.is_empty());
    let passage = text.trim();
    if mode == "polish" {
        if passage.is_empty() {
            return Err("没有可以润色的文字".into());
        }
        if passage.chars().count() > ARTICLE_PASSAGE {
            return Err(format!("这段太长了（最多 {ARTICLE_PASSAGE} 字），选短一点再润色"));
        }
    } else if passage.is_empty() && after.trim().is_empty() {
        return Err("先写几句，柚子再接着写".into());
    }
    let p = &st.youzi;
    let route = route(p, Helper::Write).await?;
    check(p, &route, "articles")?;
    let named = if title.trim().is_empty() { String::new() } else { format!("文章：《{title}》\n") };
    let reply = if mode == "polish" {
        let user = format!("{named}这次的要求：{}\n\n原文：\n{passage}", request.unwrap_or("改得更通顺、自然，意思不变"));
        ask(&route, &route.level, &part(p, ARTICLE_POLISH_KEY), &user, (super::context::estimate(passage) * 2 + 256).clamp(256, 16384)).await?
    } else {
        let n = text.chars().count();
        let before: String = text.chars().skip(n.saturating_sub(BEFORE_CARET)).collect();
        let mut user = format!("{named}光标前：\n{before}");
        if !after.trim().is_empty() {
            user.push_str(&format!("\n\n光标后：\n{}", after.chars().take(AFTER_CARET).collect::<String>()));
        }
        if let Some(r) = request {
            user.push_str(&format!("\n\n这次的要求：{r}"));
        }
        ask(&route, &route.level, &part(p, ARTICLE_CONTINUE_KEY), &user, 1536).await?
    };
    let out = clean_text(&reply);
    if out.is_empty() {
        return Err("模型没有写出文字，再试一次吧".into());
    }
    Ok(AssistOut { text: out })
}

// ---------- 补全 ----------

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SiteEnglish {
    pub title: Option<String>,
    pub summary: Option<String>,
}

pub const SITE_EN: &str = "你帮我给个人网站上一篇中文作品起草英文标题和英文摘要，它们显示在英文页上（读者还看不到英文全文）。标题译得自然、简洁，专有名词照常用的英文写法；摘要用一两句英文说这篇写了什么，不超过 50 个词，语气平实，不夸张。";
const SITE_EN_FORMAT: &str = "只输出 JSON：{\"title\": \"…\", \"summary\": \"…\"}。";

/// `part` (mine or `SITE_EN`) and the JSON it answers in.
pub fn site_en(part: &str) -> String {
    format!("{part}{SITE_EN_FORMAT}")
}

pub fn parse_site_english(reply: &str) -> Result<SiteEnglish, String> {
    let v = json_in(reply).ok_or("模型没有给出英文标题和摘要，再试一次吧")?;
    let out = SiteEnglish { title: field(&v, "title", 200), summary: field(&v, "summary", 800) };
    if out.title.is_none() && out.summary.is_none() {
        return Err("模型没有给出英文标题和摘要，再试一次吧".into());
    }
    Ok(out)
}

/// 呦呦漫游: the English stub's title and summary, drafted from the Chinese.
#[tauri::command]
pub async fn youzi_site_english(app: AppHandle, title: String, summary: String, body: String) -> Result<SiteEnglish, String> {
    let (app, title, summary, body) = (&app, title.as_str(), summary.as_str(), body.as_str());
    if title.trim().is_empty() && body.trim().is_empty() {
        return Err("先写中文的标题或正文".into());
    }
    let p = &app.state::<AppState>().youzi;
    let route = route(p, Helper::Write).await?;
    check(p, &route, "site")?;
    site_english_with(&route, &route.level, &part(p, SITE_EN_KEY), title, summary, body).await
}

pub(crate) async fn site_english_with(route: &Route, level: &Level, part: &str, title: &str, summary: &str, body: &str) -> Result<SiteEnglish, String> {
    let body: String = body.trim().chars().take(3000).collect();
    let mut user = format!("标题：{}\n", title.trim());
    if !summary.trim().is_empty() {
        user += &format!("摘要：{}\n", summary.trim());
    }
    user += &format!("正文：\n{body}");
    parse_site_english(&ask(route, level, &site_en(part), &user, 600).await?)
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkFill {
    /// 作者 / 导演.
    pub creator: Option<String>,
    pub country: Option<String>,
    pub kind_id: Option<i64>,
}

/// 补全's parts (mine to change: `work_key`).
pub const WORK_BOOKS: &str = "用户给出一部书的名称，请用你自己的知识补全信息，不确定的留空字符串，不要编造。";
pub const WORK_FILMS: &str = "用户给出一部电影或剧的名称，请用你自己的知识补全信息，不确定的留空字符串，不要编造。";
pub const WORK_GAMES: &str = "用户给出一个游戏的名称，请用你自己的知识补全信息，不确定的留空字符串，不要编造。";

pub fn work_key(module: &str) -> &'static str {
    match module {
        "books" => "fill.books",
        "films" => "fill.films",
        _ => "fill.games",
    }
}

/// `part` (mine or `WORK_*`) and the JSON it answers in, with the module's 类型.
pub fn work_prompt(part: &str, module: &str, kinds: &[String]) -> String {
    if module == "games" {
        return format!(
            "{part}只输出一个 JSON 对象：{{\"country\": \"做这个游戏的公司所在的国家（中文，如 日本）\", \"kind\": \"从这些类型里选一个：{}；都不合适就留空\"}}",
            kinds.join("、")
        );
    }
    let who = if module == "books" { "作者" } else { "导演" };
    format!(
        "{part}只输出一个 JSON 对象：{{\"creator\": \"{who}（多人用「 / 」隔开，用常见的中文译名）\", \"country\": \"国家（中文，如 美国）\", \"kind\": \"从这些类型里选一个：{}；都不合适就留空\"}}",
        kinds.join("、")
    )
}

pub fn parse_work(reply: &str, kinds: &[(i64, String)]) -> Result<WorkFill, String> {
    let v = json_in(reply).filter(Value::is_object).ok_or("模型的回答看不懂，再试一次吧")?;
    let kind = field(&v, "kind", 20);
    Ok(WorkFill {
        creator: field(&v, "creator", 100),
        country: field(&v, "country", 30),
        kind_id: kind.and_then(|k| kinds.iter().find(|(_, n)| *n == k).map(|(id, _)| *id)),
    })
}

/// 补全: 书单 / 影单检索 first (v0.4 phase 6, when on); the model only fills what it didn't find
/// (and is not even started when it found everything). 玩物有志 has no lookup: the model fills 国家 and 类型.
#[tauri::command]
pub async fn youzi_fill_work(app: AppHandle, module: String, title: String) -> Result<WorkFill, String> {
    let (app, module, title) = (&app, module.as_str(), title.as_str());
    if !matches!(module, "books" | "films" | "games") {
        return Err("只能补全书、影视和游戏".into());
    }
    let title = title.trim();
    if title.is_empty() {
        return Err("先填名称".into());
    }
    let names: Vec<(i64, String)> = app.state::<AppState>().with_db(|c| Ok(kinds::list(c, module)?.into_iter().map(|k| (k.id, k.name)).collect()))?;
    let looked = if module == "games" { None } else { super::skills::work(app, module, title, None).await.map(|w| WorkFill { kind_id: super::skills::works::kind_id(&names, w.kind.as_deref()), creator: w.creator, country: w.country }) };
    if let Some(f) = looked.as_ref().filter(|f| f.creator.is_some() && f.country.is_some() && f.kind_id.is_some()) {
        return Ok(f.clone());
    }
    let p = &app.state::<AppState>().youzi;
    let by_model = async {
        let route = route(p, Helper::Fill).await?;
        check(p, &route, module)?;
        let system = work_prompt(&part(p, work_key(module)), module, &names.iter().map(|(_, n)| n.clone()).collect::<Vec<_>>());
        parse_work(&ask(&route, &route.level, &system, &format!("名称：{}", common::clean(Some(title.chars().take(200).collect())).unwrap_or_default()), 512).await?, &names)
    }
    .await;
    match (looked, by_model) {
        // what the lookup found wins
        (Some(l), Ok(m)) => Ok(WorkFill { creator: l.creator.or(m.creator), country: l.country.or(m.country), kind_id: l.kind_id.or(m.kind_id) }),
        (Some(l), Err(_)) => Ok(l),
        (None, m) => m,
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobFill {
    pub company: Option<String>,
    pub position: Option<String>,
    pub location: Option<String>,
}

pub const JOB: &str = "从用户贴的招聘信息（JD）里找出公司名称、岗位名称、工作地点。";
const JOB_FORMAT: &str = "只输出一个 JSON 对象：{\"company\": \"公司\", \"position\": \"岗位\", \"location\": \"城市（几个城市用「 / 」隔开）\"}；找不到的写空字符串，不要编造。";

/// `part` (mine or `JOB`) and the JSON it answers in.
pub fn job_prompt(part: &str) -> String {
    format!("{part}{JOB_FORMAT}")
}

pub fn parse_job(reply: &str) -> Result<JobFill, String> {
    let v = json_in(reply).filter(Value::is_object).ok_or("模型的回答看不懂，再试一次吧")?;
    Ok(JobFill { company: field(&v, "company", 100), position: field(&v, "position", 100), location: field(&v, "location", 100) })
}

#[tauri::command]
pub async fn youzi_fill_job(app: AppHandle, jd: String) -> Result<JobFill, String> {
    let (app, jd) = (&app, jd.as_str());
    let jd = jd.trim();
    if jd.is_empty() {
        return Err("先贴进 JD".into());
    }
    let p = &app.state::<AppState>().youzi;
    let route = route(p, Helper::Fill).await?;
    check(p, &route, "jobs")?;
    let jd: String = jd.chars().take(8000).collect();
    parse_job(&ask(&route, &route.level, &job_prompt(&part(p, JOB_KEY)), &jd, 512).await?)
}

pub const SPLIT: &str = "把用户的任务拆成 3～8 个具体、一次能做完的子任务，按先后顺序，避开已经有的子任务。";
const SPLIT_FORMAT: &str = "只输出一个 JSON 数组，每项是一个子任务标题（20 字以内，不要编号），比如 [\"查资料\", \"写提纲\"]。";

pub const NOTE_TASKS: &str = "用户要把一条笔记转成待办。先看笔记里有几件要做的事：可能只有一件（整条笔记说的是一件事，就写一张），也可能有好几件（每件一张，按笔记里的顺序）；笔记里没提到的事不要加，已经转成待办的不要再写。每张待办卡片照下面的字段写，只写能从笔记里确定的；笔记里的日期词按笔记记下的那天算。";
const NOTE_TASKS_FORMAT: &str = "只输出一个 JSON 数组，每项是一个对象，比如 [{\"title\": \"交水电费\", \"due_date\": \"2026-10-20\"}]；没有要做的事就输出 []。";

/// `part` (mine or `SPLIT`) and the JSON it answers in.
pub fn split_prompt(part: &str) -> String {
    format!("{part}{SPLIT_FORMAT}")
}

/// `part` (mine or `NOTE_TASKS`) and the JSON it answers in (the calendar and fields go after).
pub fn note_tasks_prompt(part: &str) -> String {
    format!("{part}{NOTE_TASKS_FORMAT}")
}

/// A reply's list: its JSON array, else one item per line (small models sometimes write `[一项]` lines).
fn list_in(reply: &str) -> Vec<Value> {
    if let Some(Value::Array(a)) = json_in(reply) {
        return a;
    }
    reply
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.starts_with("```"))
        .map(|l| l.trim_matches(|c: char| "[]\"「」“”,，*•-– ".contains(c)).to_string())
        .filter(|l| !l.is_empty())
        .map(Value::String)
        .collect()
}

pub fn parse_list(reply: &str, max: usize, have: &[String]) -> Result<Vec<String>, String> {
    let items = list_in(reply);
    let mut out: Vec<String> = vec![];
    for it in &items {
        let s = it.as_str().map(String::from).or_else(|| it.get("title").and_then(Value::as_str).map(String::from)).unwrap_or_default();
        let s: String = s.trim().trim_start_matches(|c: char| c.is_ascii_digit() || ".、) ".contains(c)).chars().take(60).collect();
        if !s.is_empty() && !out.contains(&s) && !have.iter().any(|h| h.trim() == s) {
            out.push(s);
        }
    }
    out.truncate(max);
    if out.is_empty() {
        return Err("没拆出新的子任务".into());
    }
    Ok(out)
}

#[tauri::command]
pub async fn youzi_split_task(app: AppHandle, task_id: i64) -> Result<Vec<String>, String> {
    let app = &app;
    let p = &app.state::<AppState>().youzi;
    let route = route(p, Helper::Fill).await?;
    check(p, &route, "todo")?;
    let (user, have) = app.state::<AppState>().with_db(|c| {
        let t = todo::task(c, task_id)?;
        if t.task_type != todo::TaskType::Normal {
            return Err("只有普通任务能拆子任务".into());
        }
        let place = todo::tasks(c, Some(t.group_id), t.goal_id)?;
        let have: Vec<String> = place.iter().filter(|x| x.parent_id == Some(t.id)).map(|x| x.title.replace("**", "")).collect();
        let goal = t.goal_id.and_then(|g| todo::goal(c, g).ok()).map(|g| g.name);
        let mut user = format!("任务：{}", t.title.replace("**", ""));
        if let Some(n) = &t.note {
            user.push_str(&format!("\n内容：{}", n.replace("**", "")));
        }
        if let Some(g) = goal {
            user.push_str(&format!("\n属于目标：{g}"));
        }
        if let Some(d) = &t.due_date {
            user.push_str(&format!("\n截止：{d}"));
        }
        if !have.is_empty() {
            user.push_str(&format!("\n已经有的子任务：{}", have.join("、")));
        }
        Ok((user, have))
    })?;
    parse_list(&ask(&route, &route.level, &split_prompt(&part(p, SPLIT_KEY)), &user, 1024).await?, 8, &have)
}

/// The cards the model wrote for a note: each read like 一句话填好's task (the model's 分组 / 目标 kept), without a
/// title or already made from it left out; at most 12.
pub fn parse_note_tasks(reply: &str, places: &TaskPlaces, note: &str, have: &[String]) -> Result<Vec<QuickFill>, String> {
    let items = match json_in(reply) {
        Some(Value::Array(a)) => a,
        Some(v @ Value::Object(_)) => vec![v],
        _ => return Err("模型的回答看不懂，再试一次吧".into()),
    };
    let norm = |s: &str| s.replace("**", "").trim().to_lowercase();
    let mut out: Vec<QuickFill> = vec![];
    for it in items.iter().filter(|v| v.is_object()) {
        let f = places.read(it, note, false, false);
        let Some(title) = f.title.as_deref().map(norm) else { continue };
        if have.iter().any(|h| norm(h) == title) || out.iter().any(|o| o.title.as_deref().map(norm).as_deref() == Some(title.as_str())) {
            continue;
        }
        out.push(f);
    }
    out.truncate(12);
    if out.is_empty() {
        return Err("这条笔记里没看出要做的事".into());
    }
    Ok(out)
}

/// 念念不忘 柚子转为待办: the model decides how many tasks a note holds and writes each card (内容, 类型, 规则,
/// 时间, 位置…); those already made from it are left out. Nothing is added until the user picks.
#[tauri::command]
pub async fn youzi_note_tasks(app: AppHandle, note_id: i64) -> Result<Vec<QuickFill>, String> {
    let app = &app;
    let p = &app.state::<AppState>().youzi;
    let route = route(p, Helper::Fill).await?;
    check(p, &route, "notes")?;
    check(p, &route, "todo")?;
    let tasks = note_tasks_prompt(&part(p, NOTE_TASKS_KEY));
    let (system, user, places, content, have) = app.state::<AppState>().with_db(|c| {
        let today = todo::today(c)?;
        let n = crate::modules::notes::get(c, note_id)?;
        let have: Vec<String> = n.tasks.iter().map(|t| t.title.replace("**", "")).collect();
        let written: String = c.query_row("SELECT strftime('%Y-%m-%d', ?1, 'localtime')", [&n.created_at], |r| r.get(0)).unwrap_or_else(|_| today.clone());
        let places = TaskPlaces::of(c)?;
        let system = format!("{tasks}\n{}\n每项的字段：{}", calendar(&today), places.fields(false));
        let mut user = format!("笔记（记于 {written}）：\n{}", n.content.trim());
        if !have.is_empty() {
            user.push_str(&format!("\n\n已经转成的待办：{}", have.join("、")));
        }
        Ok((system, user, places, n.content, have))
    })?;
    parse_note_tasks(&ask(&route, &route.level, &system, &user, 2048).await?, &places, &content, &have)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemIdea {
    pub name: String,
    pub kind_id: Option<i64>,
}

/// 可能漏带的's part (mine to change: `TRIP_KEY`).
pub const TRIP: &str = "用户要出门。按目的地、天数和季节，结合他以前常带的东西，建议这次清单里可能漏的东西（最多 12 件，最重要的在前），不要重复清单里已有的。";

/// `part` (mine or `TRIP`) and the JSON it answers in, with the 类别.
pub fn trip_prompt(part: &str, kinds: &[String]) -> String {
    format!(
        "{part}只输出一个 JSON 数组，每项 {{\"name\": \"物品名（10 字以内）\", \"kind\": \"从这些类别里选：{}\"}}。",
        kinds.join("、")
    )
}

pub fn parse_items(reply: &str, kinds: &[(i64, String)], have: &[String]) -> Result<Vec<ItemIdea>, String> {
    let v = json_in(reply).ok_or("模型的回答看不懂，再试一次吧")?;
    let items = v.as_array().ok_or("模型的回答看不懂，再试一次吧")?;
    let norm = |s: &str| s.trim().to_lowercase();
    let mut out: Vec<ItemIdea> = vec![];
    for it in items {
        let (name, kind) = match it {
            Value::String(s) => (s.clone(), None),
            v => (v.get("name").and_then(Value::as_str).unwrap_or("").to_string(), v.get("kind").and_then(Value::as_str).map(String::from)),
        };
        let name: String = name.trim().chars().take(40).collect();
        if name.is_empty() || have.iter().any(|h| norm(h) == norm(&name)) || out.iter().any(|o| norm(&o.name) == norm(&name)) {
            continue;
        }
        out.push(ItemIdea { name, kind_id: kind.and_then(|k| kinds.iter().find(|(_, n)| *n == k).map(|(id, _)| *id)) });
    }
    out.truncate(12);
    if out.is_empty() {
        return Err("没想到这次还缺什么".into());
    }
    Ok(out)
}

#[tauri::command]
pub async fn youzi_trip_missing(app: AppHandle, trip_id: i64) -> Result<Vec<ItemIdea>, String> {
    let app = &app;
    let p = &app.state::<AppState>().youzi;
    let route = route(p, Helper::Fill).await?;
    check(p, &route, "packing")?;
    let st = app.state::<AppState>();
    let (user, names, have) = st.with_db(|c| {
        let today = todo::today(c)?;
        let t = packing::trip(c, trip_id)?;
        let names: Vec<(i64, String)> = kinds::list(c, "packing")?.into_iter().map(|k| (k.id, k.name)).collect();
        let items = packing::items(c, packing::List::Trip, trip_id)?;
        let have: Vec<String> = items.iter().map(|i| i.name.clone()).collect();
        let usual: Vec<String> = packing::maybe_missing(c, trip_id)?.into_iter().take(30).map(|(n, _, k, _)| format!("{n}（{k} 次）")).collect();
        let mut user = format!("出行：{}", t.name);
        if let Some(d) = &t.depart_on {
            user.push_str(&format!("\n出发：{d}（今天 {today}）"));
        }
        if let Some(n) = &t.note {
            user.push_str(&format!("\n备注：{n}"));
        }
        user.push_str(&format!("\n这次的清单：{}", if have.is_empty() { "（还是空的）".to_string() } else { have.join("、") }));
        if !usual.is_empty() {
            user.push_str(&format!("\n模板和以前的出行里有、这次没有的：{}", usual.join("、")));
        }
        Ok((user, names, have))
    })?;
    let system = trip_prompt(&part(p, TRIP_KEY), &names.iter().map(|(_, n)| n.clone()).collect::<Vec<_>>());
    parse_items(&ask(&route, &route.level, &system, &user, 1024).await?, &names, &have)
}

// ---------- 一句话填好 ----------
// A new-record panel's top line: the model splits one sentence into fields; Rust checks every value
// (dates real, 分类 / 渠道 / 状态 / 模板 / 分组 / 目标 matched by name, 币种 known, amounts in cents)
// and the panel fills what came back. One thing per sentence (several are v0.5).

pub const QUICK: &str = "用户用一句话说要新建的一条记录，你把它拆成各个字段。";
const QUICK_FORMAT: &str = "只输出一个 JSON 对象，只写这句话里说到的、或能确定的字段，其他的不要写，不要编造。日期写成 YYYY-MM-DD，按下面的日历算。";

/// Today and the weeks around it written as the words people use (这周五 / 下周五 / 上周三…), so a
/// small model copies the date instead of counting.
pub fn calendar(today: &str) -> String {
    let monday = crate::modules::jobs::week_start(today);
    let week = |word: &str, start: &str| (0..7).map(|i| format!("{word}{} {}", common::WEEKDAYS[i as usize], common::add_days(start, i))).collect::<Vec<_>>().join("、");
    format!(
        "今天是 {today}（周{}），昨天 {}，明天 {}，后天 {}。{}。{}。{}。",
        common::WEEKDAYS[(common::weekday(today) as usize + 6) % 7],
        common::add_days(today, -1),
        common::add_days(today, 1),
        common::add_days(today, 2),
        week("这周", &monday),
        week("下周", &common::add_days(&monday, 7)),
        week("上周", &common::add_days(&monday, -7))
    )
}

/// The one date a sentence names, worked out from `today`: 今天 / 明天 / 后天 / 大后天 / 昨天 / 前天,
/// (这|本|下|下下|上)(个)?(周|星期|礼拜)X, X月X日 / X月X号, X号. None when there is none or more than one
/// (then the model's dates stand). Small models get 「下周五」 wrong; this doesn't.
pub fn date_in(sentence: &str, today: &str) -> Option<String> {
    let c: Vec<char> = sentence.chars().collect();
    let at = |i: usize, w: &str| w.chars().enumerate().all(|(k, x)| c.get(i + k) == Some(&x));
    let digits = |i: usize| -> (Option<u32>, usize) {
        let n: String = c[i..].iter().take_while(|x| x.is_ascii_digit()).take(2).collect();
        (n.parse().ok(), n.len())
    };
    let monday = crate::modules::jobs::week_start(today);
    let (y, m) = (&today[..4], &today[5..7]);
    let real = |d: String| common::check_date(&Some(d.clone()), "").is_ok().then_some(d);
    let mut found: Vec<String> = vec![];
    let mut i = 0;
    'scan: while i < c.len() {
        for (w, n) in [("大后天", 3), ("后天", 2), ("明天", 1), ("今天", 0), ("昨天", -1), ("前天", -2)] {
            if at(i, w) {
                found.push(common::add_days(today, n));
                i += w.chars().count();
                continue 'scan;
            }
        }
        let (shift, mut j) = [("下下", 14), ("这", 0), ("本", 0), ("下", 7), ("上", -7)].iter().find(|(p, _)| at(i, p)).map_or((0, i), |(p, n)| (*n, i + p.chars().count()));
        if at(j, "个") {
            j += 1;
        }
        if let Some(word) = ["星期", "礼拜", "周"].iter().find(|w| at(j, w)) {
            let k = j + word.chars().count();
            if let Some(wd) = c.get(k).and_then(|x| "一二三四五六日天".find(*x)).map(|b| (b / 3).min(6) as i64) {
                found.push(common::add_days(&monday, shift + wd));
                i = k + 1;
                continue;
            }
        }
        if let (Some(a), la) = digits(i) {
            let k = i + la;
            if at(k, "月") {
                if let (Some(b), lb) = digits(k + 1) {
                    if let Some(d) = real(format!("{y}-{a:02}-{b:02}")) {
                        found.push(d);
                    }
                    i = k + 1 + lb + usize::from(at(k + 1 + lb, "日") || at(k + 1 + lb, "号"));
                    continue;
                }
            } else if at(k, "号") || at(k, "日") {
                if let Some(d) = real(format!("{y}-{m}-{a:02}")) {
                    found.push(d);
                }
                i = k + 1;
                continue;
            }
            i = k;
            continue;
        }
        i += 1;
    }
    (found.len() == 1).then(|| found.remove(0))
}

/// The date fields take the sentence's own date when Rust can read one.
pub fn fix_dates(module: &str, f: &mut QuickFill, sentence: &str, today: &str) {
    let Some(d) = date_in(sentence, today) else { return };
    match module {
        "finance" => f.day = Some(d),
        "todo" if f.start_date.is_none() => f.due_date = Some(d),
        "jobs" if f.status_id.is_some() => f.day = Some(d),
        "packing" => f.depart_on = Some(d),
        _ => {}
    }
}

/// What a sentence filled in (only the fields of its module; ids checked against the database).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickFill {
    // 收支
    pub flow: Option<String>,
    /// Cents.
    pub amount: Option<i64>,
    pub currency: Option<String>,
    pub day: Option<String>,
    pub kind_id: Option<i64>,
    /// 收支 / 投递 / 书影 / 出行的备注, a task's 内容 (改好: the whole new text).
    pub note: Option<String>,
    /// 退款 (冲减支出).
    pub refund: Option<bool>,
    // 任务
    pub title: Option<String>,
    pub start_date: Option<String>,
    pub due_date: Option<String>,
    pub group_id: Option<i64>,
    pub goal_id: Option<i64>,
    /// normal | repeat | checkin | progress
    pub task_type: Option<String>,
    /// todo.rs `Rule` (checked; a check-in's only daily / weekly).
    pub rule: Option<String>,
    /// 一共几次 (重复).
    pub repeat_total: Option<i64>,
    /// 进度条: 目标数量 and 单位.
    pub target: Option<i64>,
    pub unit: Option<String>,
    /// A task's 链接, an application's JD 链接: only one written in the sentence.
    pub link: Option<String>,
    // 投递
    pub company: Option<String>,
    pub position: Option<String>,
    pub location: Option<String>,
    pub status_id: Option<i64>,
    // 书影 (title, kind_id above)
    pub creator: Option<String>,
    pub country: Option<String>,
    /// unmarked | todo | doing | done
    pub status: Option<String>,
    pub rating: Option<i64>,
    pub finished_year: Option<String>,
    // 新出行
    pub name: Option<String>,
    pub depart_on: Option<String>,
    pub template_id: Option<i64>,
    /// 一句话改好: the fields the sentence empties (keys as in the prompt: note, link, due_date, …).
    pub clear: Vec<String>,
}

/// Which fields 改好 may empty, by module (the prompt's keys).
fn clearable(module: &str) -> &'static [&'static str] {
    match module {
        "finance" => &["note", "kind"],
        "todo" => &["note", "link", "due_date", "times", "unit"],
        "jobs" => &["position", "location", "channel", "link", "note"],
        "books" | "films" => &["creator", "country", "kind", "rating", "year", "note"],
        "packing" => &["depart_on", "note"],
        _ => &[],
    }
}

/// The keys of `"clear"` this module allows.
fn cleared(v: &Value, module: &str) -> Vec<String> {
    let ok = clearable(module);
    let mut out: Vec<String> = v.get("clear").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).filter(|k| ok.contains(k)).map(String::from).collect();
    out.dedup();
    out
}

/// A link the model wrote, only when the sentence has it (with or without its https://).
fn said_link(v: &Value, said: &str) -> Option<String> {
    field(v, "link", 1000).filter(|l| {
        let bare = l.trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/');
        !bare.is_empty() && said.contains(bare)
    })
}

/// A whole number in [min, max] (a numeral string too).
fn int(v: &Value, k: &str, max: i64) -> Option<i64> {
    v.get(k).and_then(|x| x.as_i64().or_else(|| x.as_f64().map(|f| f.round() as i64)).or_else(|| x.as_str().and_then(|s| s.trim().parse().ok()))).filter(|n| (1..=max).contains(n))
}

/// 一步一步's 分组 and the 进行中 目标 (with their 分组), for the prompt and to read names back.
pub(crate) struct TaskPlaces {
    groups: Vec<(i64, String)>,
    goals: Vec<(i64, String, i64)>,
}

impl TaskPlaces {
    pub(crate) fn of(c: &rusqlite::Connection) -> Result<Self, String> {
        Ok(Self {
            groups: todo::groups(c)?.into_iter().map(|g| (g.id, g.name)).collect(),
            goals: todo::goals(c)?.into_iter().filter(|g| g.status == todo::GoalStatus::Active).map(|g| (g.id, g.name, g.group_id)).collect(),
        })
    }

    fn goal_names(&self) -> Vec<(i64, String)> {
        self.goals.iter().map(|(id, n, _)| (*id, n.clone())).collect()
    }

    /// The task card's fields for a prompt (`editing`: what can be emptied too).
    fn fields(&self, editing: bool) -> String {
        let goals = self.goals.iter().map(|(_, n, g)| format!("{n}（{}）", self.groups.iter().find(|x| x.0 == *g).map_or("", |x| x.1.as_str()))).collect::<Vec<_>>().join("、");
        let mut s = format!(
            "{{\"title\": \"任务标题（简短，去掉时间词）\", \"note\": \"内容：标题之外的细节、要点、步骤（有才写，照原意，不要编）\", \"type\": \"类型之一：普通 / 重复 / 打卡 / 进度条（按时重复做的事是重复；说了打卡、每天坚持是打卡；有要完成的总数量（读 300 页、跑 100 公里）是进度条；其他都是普通，没提到就不写）\", \"rule\": \"重复和打卡的规则：daily（每天）、weekly:1,3,5（每周哪几天，周一是 1、周日是 7）、monthly:1,15（每月几号）、yearly:03-08（每年几月几号）、every:3d（每隔 3 天）、every:2w（每隔 2 周）、after:1w（做完后隔多久再做一次，单位 d 天、w 周、m 月、y 年）；打卡只能用 daily 或 weekly\", \"times\": 重复一共几次（说了才写，整数）, \"target\": 进度条的目标数量（整数）, \"unit\": \"进度条的单位（页、公里……，10 字以内）\", \"start_date\": \"开始日期（说了从哪天到哪天才写）\", \"due_date\": \"截止日期或要做的那天（只说了一天就写这里；打卡、进度条是到哪天为止）\", \"link\": \"链接（句子里有网址才写，照抄）\", \"group\": \"分组之一：{}（说到了才写）\", \"goal\": \"进行中的目标之一：{goals}（说到了才写）\"}}",
            joined(&self.groups)
        );
        if editing {
            s.push_str("；能清空的：note、link、due_date（不设时间）、times、unit");
        }
        s
    }

    /// One task card the model wrote, every value checked. `named`: a 分组 / 目标 only when `said` names it
    /// (一句话填好: the panel keeps where it was opened), else the model's pick (柚子转为待办).
    fn read(&self, v: &Value, said: &str, named: bool, editing: bool) -> QuickFill {
        let goal_names = self.goal_names();
        let keep = |id: Option<i64>, list: &[(i64, String)]| id.filter(|id| !named || list.iter().any(|(x, n)| x == id && mentions(said, n)));
        let goal_id = keep(pick(field(v, "goal", 60), &goal_names), &goal_names);
        let group_id = goal_id.and_then(|g| self.goals.iter().find(|x| x.0 == g).map(|x| x.2)).or_else(|| keep(pick(field(v, "group", 60), &self.groups), &self.groups));
        let (start, due) = match (date(v, "start_date"), date(v, "due_date")) {
            (Some(s), None) => (None, Some(s)), // one day said: that's the day it's due
            (s, d) => (s.filter(|s| d.as_ref().is_some_and(|d| s < d)), d), // a start only before an end
        };
        let rule = field(v, "rule", 40).map(|r| r.to_lowercase().replace(' ', "")).filter(|r| todo::Rule::parse(r).is_ok());
        let task_type = field(v, "type", 10).and_then(|t| match t.as_str() {
            "normal" | "普通" => Some("normal"),
            "repeat" | "重复" => Some("repeat"),
            "checkin" | "打卡" => Some("checkin"),
            "progress" | "进度条" | "进度" => Some("progress"),
            _ => None,
        });
        // a rule alone is a 重复 one (a new task; an edit keeps its type)
        let task_type = task_type.or_else(|| (rule.is_some() && !editing).then_some("repeat"));
        let rule = rule.filter(|r| task_type != Some("checkin") || r == "daily" || r.starts_with("weekly:"));
        QuickFill {
            title: field(v, "title", 200),
            note: field(v, "note", 5000),
            task_type: task_type.map(String::from),
            rule,
            repeat_total: int(v, "times", 10000),
            target: int(v, "target", 100000),
            unit: field(v, "unit", 10),
            link: said_link(v, said),
            start_date: start,
            due_date: due,
            group_id,
            goal_id,
            clear: if editing { cleared(v, "todo") } else { vec![] },
            ..Default::default()
        }
    }
}

/// By name: exact, else the one name that contains it (or it contains).
pub(crate) fn pick(name: Option<String>, list: &[(i64, String)]) -> Option<i64> {
    let n = name?.trim().to_lowercase();
    if n.is_empty() {
        return None;
    }
    if let Some((id, _)) = list.iter().find(|(_, x)| x.to_lowercase() == n) {
        return Some(*id);
    }
    let near: Vec<i64> = list.iter().filter(|(_, x)| { let x = x.to_lowercase(); x.contains(&n) || n.contains(&x) }).map(|(id, _)| *id).collect();
    (near.len() == 1).then(|| near[0])
}

pub(crate) fn date(v: &Value, k: &str) -> Option<String> {
    field(v, k, 10).filter(|d| common::check_date(&Some(d.clone()), "").is_ok())
}

fn currency_code(s: &str) -> Option<&'static str> {
    let s = s.trim().to_uppercase();
    Some(match s.as_str() {
        "CNY" | "RMB" | "人民币" | "元" | "块" | "¥" => "CNY",
        "SGD" | "新币" | "新加坡元" | "S$" | "新元" => "SGD",
        "HKD" | "港币" | "港元" | "HK$" => "HKD",
        "USD" | "美元" | "美金" | "刀" | "US$" | "$" => "USD",
        _ => return None,
    })
}

/// Whether a sentence names a 分组 / 目标: two characters in a row of its name (emoji, spaces left out).
fn mentions(sentence: &str, name: &str) -> bool {
    let core: Vec<char> = name.chars().filter(|c| c.is_alphanumeric()).collect();
    match core.len() {
        0 => false,
        1 => sentence.contains(core[0]),
        _ => core.windows(2).any(|w| sentence.contains(&w.iter().collect::<String>())),
    }
}

fn names(list: impl IntoIterator<Item = (i64, String)>) -> Vec<(i64, String)> {
    list.into_iter().collect()
}

fn joined(list: &[(i64, String)]) -> String {
    if list.is_empty() { "（没有）".into() } else { list.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>().join("、") }
}

/// The module's fields for the prompt, and how to read the answer back (with the sentence). `editing`
/// (一句话改好): nothing defaults (no today, no usual currency), and `"clear"` empties fields.
pub(crate) fn quick_fields(c: &rusqlite::Connection, module: &str, today: &str, editing: bool) -> Result<(String, Box<dyn Fn(&Value, &str) -> QuickFill + Send + Sync>), String> {
    let text = |v: &Value, k: &str, n: usize| field(v, k, n);
    let clears = move |v: &Value, m: &str| if editing { cleared(v, m) } else { vec![] };
    let can_clear = |m: &str| if editing { format!("；能清空的：{}", clearable(m).join("、")) } else { String::new() };
    match module {
        "finance" => {
            let outs = names(kinds::list(c, crate::modules::finance::OUT_KINDS)?.into_iter().map(|k| (k.id, k.name)));
            let ins = names(kinds::list(c, crate::modules::finance::IN_KINDS)?.into_iter().map(|k| (k.id, k.name)));
            // no currency said: the one used most lately
            let usual: Option<String> = c
                .query_row("SELECT currency FROM fin_entries WHERE day >= date(?1, '-60 days') GROUP BY currency ORDER BY count(*) DESC LIMIT 1", [today], |r| r.get(0))
                .ok();
            let fields = format!(
                "字段：{{\"flow\": \"out（支出）或 in（收入）\", \"amount\": 金额数字（单位元）, \"currency\": \"CNY / SGD / HKD / USD（人民币、新币、港币、美元；没说就不写）\", \"day\": \"日期{}\", \"kind\": \"支出分类之一：{}；或收入分类之一：{}\", \"refund\": true（是退款、退回来的钱才写，冲减支出）, \"note\": \"备注（吃了什么、买了什么、在哪，简短）\"}}{}",
                if editing { "" } else { "（没说就是今天）" },
                joined(&outs),
                joined(&ins),
                can_clear("finance")
            );
            let today = today.to_string();
            Ok((
                fields,
                Box::new(move |v, _| {
                    let kind = text(v, "kind", 20);
                    let out_kind = pick(kind.clone(), &outs);
                    let in_kind = pick(kind, &ins);
                    let refund = v.get("refund").and_then(Value::as_bool).filter(|r| *r);
                    // said, else what its 分类 is, else (new) a 支出
                    let flow = match text(v, "flow", 10).as_deref() {
                        _ if refund.is_some() => Some("out"),
                        Some("in" | "收入") => Some("in"),
                        Some("out" | "支出") => Some("out"),
                        _ if in_kind.is_some() && out_kind.is_none() => Some("in"),
                        _ if out_kind.is_some() || !editing => Some("out"),
                        _ => None,
                    };
                    let amount = v.get("amount").and_then(|a| a.as_f64().or_else(|| a.as_str().and_then(|s| s.trim().trim_start_matches(['¥', '$']).parse().ok())));
                    QuickFill {
                        flow: flow.map(String::from),
                        amount: amount.filter(|a| a.is_finite() && *a > 0.0 && *a < 1e10).map(|a| (a * 100.0).round() as i64),
                        currency: text(v, "currency", 10).and_then(|s| currency_code(&s).map(String::from)).or_else(|| (!editing).then(|| usual.clone()).flatten()),
                        day: date(v, "day").or_else(|| (!editing).then(|| today.clone())),
                        kind_id: if flow == Some("in") { in_kind } else { out_kind },
                        note: text(v, "note", 1000),
                        refund,
                        clear: clears(v, "finance"),
                        ..Default::default()
                    }
                }),
            ))
        }
        "todo" => {
            let places = TaskPlaces::of(c)?;
            let fields = format!("字段：{}", places.fields(editing));
            // a 分组 / 目标 only when the sentence names it (else the panel keeps where it was opened)
            Ok((fields, Box::new(move |v, said| places.read(v, said, true, editing))))
        }
        "jobs" => {
            let channels = names(kinds::list(c, crate::modules::jobs::CHANNELS)?.into_iter().map(|k| (k.id, k.name)));
            let statuses = names(crate::modules::jobs::statuses(c)?.into_iter().filter(|s| s.stage != crate::modules::jobs::Stage::Wish).map(|s| (s.id, s.name)));
            let fields = format!(
                "字段：{{\"company\": \"公司\", \"position\": \"岗位\", \"location\": \"城市\", \"channel\": \"渠道之一：{}（说了才写）\", \"status\": \"走到了哪一步，状态之一：{}（说投了就是第一个；只是想投就不写）\", \"day\": \"那一步的日期（没说就是今天）\", \"link\": \"JD 链接（句子里有网址才写，照抄）\", \"note\": \"备注（JD 要点、联系人、要准备的，有才写）\"}}{}",
                joined(&channels),
                joined(&statuses),
                can_clear("jobs")
            );
            let today = today.to_string();
            Ok((
                fields,
                Box::new(move |v, said| {
                    let status_id = pick(text(v, "status", 20), &statuses);
                    QuickFill {
                        company: text(v, "company", 100),
                        position: text(v, "position", 100),
                        location: text(v, "location", 50),
                        kind_id: pick(text(v, "channel", 20), &channels),
                        status_id,
                        day: status_id.map(|_| date(v, "day").unwrap_or_else(|| today.clone())),
                        link: said_link(v, said),
                        note: text(v, "note", 5000),
                        clear: clears(v, "jobs"),
                        ..Default::default()
                    }
                }),
            ))
        }
        "books" | "films" => {
            let kinds_list = names(kinds::list(c, module)?.into_iter().map(|k| (k.id, k.name)));
            let (verb, who) = if module == "books" { ("读", "作者") } else { ("看", "导演") };
            let fields = format!(
                "字段：{{\"title\": \"名称（不要书名号）\", \"creator\": \"{who}（你确定才写，常见中文译名）\", \"country\": \"国家（你确定才写，中文）\", \"kind\": \"类型之一：{}\", \"status\": \"todo（想{verb}）/ doing（在{verb}）/ done（{verb}完了）\", \"rating\": 星级 1～5 的整数（说了几星、几分才写）, \"year\": \"{verb}完的年份（{verb}完了没说哪年就是今年）\", \"note\": \"备注（感想、谁推荐的，有才写）\"}}{}",
                joined(&kinds_list),
                can_clear(module)
            );
            let year = today[..4].to_string();
            let module = module.to_string();
            Ok((
                fields,
                Box::new(move |v, _| {
                    let status = text(v, "status", 10).and_then(|s| match s.as_str() {
                        "todo" | "想读" | "想看" => Some("todo"),
                        "doing" | "在读" | "在看" => Some("doing"),
                        "done" | "已读" | "已看" | "读完" | "看完" => Some("done"),
                        _ => None,
                    });
                    let finished = field(v, "year", 4).filter(|y| y.len() == 4 && y.chars().all(|c| c.is_ascii_digit()) && ("1900".."2101").contains(&y.as_str()));
                    QuickFill {
                        title: text(v, "title", 200).map(|t| t.trim_matches(|c| c == '《' || c == '》').to_string()),
                        creator: text(v, "creator", 100),
                        country: text(v, "country", 30),
                        kind_id: pick(text(v, "kind", 20), &kinds_list),
                        status: status.map(String::from),
                        rating: v.get("rating").and_then(|r| r.as_i64().or_else(|| r.as_f64().map(|f| f.round() as i64))).filter(|r| (1..=5).contains(r)),
                        finished_year: if matches!(status, Some("todo" | "doing")) { None } else { finished.or_else(|| (status == Some("done")).then(|| year.clone())) },
                        note: text(v, "note", 5000),
                        clear: clears(v, &module),
                        ..Default::default()
                    }
                }),
            ))
        }
        "packing" => {
            let templates = names(packing::templates(c)?.into_iter().map(|t| (t.id, t.name)));
            let template = if editing { String::new() } else { format!(", \"template\": \"最合适的场景模板之一：{}（都不合适就不写）\"", joined(&templates)) };
            let fields = format!("字段：{{\"name\": \"出行名称（目的地加天数，比如 东京五天）\", \"depart_on\": \"出发日期\"{template}, \"note\": \"备注（同行的人、住哪、要办的事，有才写）\"}}{}", can_clear("packing"));
            Ok((
                fields,
                Box::new(move |v, _| QuickFill {
                    name: text(v, "name", 100),
                    depart_on: date(v, "depart_on"),
                    template_id: if editing { None } else { pick(text(v, "template", 60), &templates) },
                    note: text(v, "note", 2000),
                    clear: clears(v, "packing"),
                    ..Default::default()
                }),
            ))
        }
        _ => Err(format!("这里不能一句话填好：{module}")),
    }
}

/// The kind of record each 一句话填好 module's edit panel shows (data.rs `record_text`).
fn record_kind(module: &str) -> Option<&'static str> {
    Some(match module {
        "finance" => "entry",
        "todo" => "task",
        "jobs" => "job",
        "books" => "book",
        "films" => "film",
        "packing" => "trip",
        _ => return None,
    })
}

/// 一句话改好's prompt head: change only what the sentence says.
pub const QUICK_EDIT: &str = "用户用一句话说要怎么改一条已有的记录（最后是它现在的样子），你写出要改的字段。";
const QUICK_EDIT_FORMAT: &str = "只输出一个 JSON 对象，只写这句话要改的字段，没提到的不要写，不要编造；要清空的字段把字段名放进 \"clear\" 数组（比如 {\"clear\": [\"link\"]}）；改内容、备注这类长文字时写改好后的全文。日期写成 YYYY-MM-DD，按下面的日历算。";

/// 一句话填好's (`edit` false) or 改好's instructions: `part` (mine or `QUICK` / `QUICK_EDIT`) and the JSON it answers in.
pub fn quick_prompt(part: &str, edit: bool) -> String {
    format!("{part}{}", if edit { QUICK_EDIT_FORMAT } else { QUICK_FORMAT })
}

/// 一句话填好 (`record` None: a new one) or 改好 (the record the panel edits).
#[tauri::command]
pub async fn youzi_quick_fill(app: AppHandle, module: String, sentence: String, record: Option<i64>) -> Result<QuickFill, String> {
    let (app, module, sentence) = (&app, module.as_str(), sentence.as_str());
    let sentence = sentence.trim();
    if sentence.is_empty() {
        return Err("先写一句话".into());
    }
    let p = &app.state::<AppState>().youzi;
    let route = route(p, Helper::Fill).await?;
    check(p, &route, module)?;
    let editing = record.is_some();
    let head = quick_prompt(&part(p, if editing { QUICK_EDIT_KEY } else { QUICK_KEY }), editing);
    let (system, read, today) = app.state::<AppState>().with_db(|c| {
        let today = todo::today(c)?;
        let (fields, read) = quick_fields(c, module, &today, editing)?;
        let system = match record {
            None => format!("{head}\n{}\n{fields}", calendar(&today)),
            Some(id) => {
                let kind = record_kind(module).ok_or_else(|| format!("这里不能一句话改好：{module}"))?;
                let (_, now, _) = data::record_text(c, &today, &data::PageRef { kind: kind.into(), id })?;
                format!("{head}\n{}\n{fields}\n\n现在的样子：\n{now}", calendar(&today))
            }
        };
        Ok((system, read, today))
    })?;
    let reply = ask(&route, &route.level, &system, &sentence.chars().take(300).collect::<String>(), 1024).await?;
    let v = json_in(&reply).filter(Value::is_object).ok_or("没看懂这句话，换个说法试试")?;
    let mut f = read(&v, sentence);
    fix_dates(module, &mut f, sentence, &today);
    // 书影 (new): the creator / country / 类型 from 书单 / 影单检索 (when on and found)
    if let (true, false, Some(title)) = (module == "books" || module == "films", editing, f.title.clone()) {
        if let Some(w) = super::skills::work(app, module, &title, f.creator.as_deref()).await {
            let names: Vec<(i64, String)> = app.state::<AppState>().with_db(|c| Ok(kinds::list(c, module)?.into_iter().map(|k| (k.id, k.name)).collect()))?;
            f.creator = w.creator.or(f.creator);
            f.country = w.country.or(f.country);
            f.kind_id = super::skills::works::kind_id(&names, w.kind.as_deref()).or(f.kind_id);
        }
    }
    Ok(f)
}

// ---------- mock model (dev builds, tests; mockIpc.ts mirrors it) ----------

/// What the mock model answers to an assist prompt.
pub fn mock_reply(system: &str, user: &str) -> String {
    let first_kind = |s: &str| s.split("里选：").nth(1).or_else(|| s.split("里选一个：").nth(1)).and_then(|r| r.split(['、', '；', '"']).next()).unwrap_or("").to_string();
    if system.contains("拆成各个字段") || system.contains("要改的字段") {
        return mock_quick(system, user);
    }
    if system.contains("英文标题和英文摘要") {
        let title = user.lines().next().and_then(|l| l.strip_prefix("标题：")).unwrap_or("");
        format!("{{\"title\": \"[Mock] {title}\", \"summary\": \"A mock summary of this piece.\"}}")
    } else if system.contains("润色") {
        let text = user.split("原文：\n").nth(1).unwrap_or(user);
        format!("{}（模拟润色）", text.replace('很', "非常"))
    } else if system.contains("补全信息") {
        format!("{{\"creator\": \"模拟作者\", \"country\": \"美国\", \"kind\": \"{}\"}}", first_kind(system))
    } else if system.contains("招聘信息") {
        "```json\n{\"company\": \"模拟公司\", \"position\": \"产品经理\", \"location\": \"上海\"}\n```".into()
    } else if system.contains("子任务") {
        "[\"列出要做的步骤\", \"先做第一步\", \"检查一遍\"]".into()
    } else if system.contains("转成待办") {
        mock_note_tasks(user)
    } else if system.contains("出门") {
        let k = first_kind(system);
        format!("[{{\"name\": \"充电宝\", \"kind\": \"{k}\"}}, {{\"name\": \"雨伞\", \"kind\": \"{k}\"}}, {{\"name\": \"常用药\", \"kind\": \"{k}\"}}]")
    } else if system.contains("接着往下写") {
        "接着写下去的一段。（模拟续写）".into()
    } else {
        "（模拟）".into()
    }
}

/// The mock model's 一句话填好 / 改好: a few plain rules (a number is the amount, 下周X a date, what follows
/// 「：」 the 内容 / 备注, a word starting http the link, 每天 a daily rule…); 改好 writes only what it finds.
fn mock_quick(system: &str, sentence: &str) -> String {
    let editing = system.contains("要改的字段");
    let after = |key: &str| system.split(key).nth(1).map(|r| r.split(['、', '；', '（', '"']).next().unwrap_or("").to_string()).unwrap_or_default();
    let next_week = |day: &str| system.split(&format!("下周{day} ")).nth(1).map(|r| r.chars().take(10).collect::<String>());
    let date = ["一", "二", "三", "四", "五", "六", "日"].iter().find(|d| sentence.contains(&format!("下周{d}"))).and_then(|d| next_week(d));
    let number: String = sentence.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    let url = sentence.split_whitespace().find(|w| w.starts_with("http")).map(String::from);
    let without_url = url.as_ref().map_or(sentence.to_string(), |u| sentence.replace(u.as_str(), "")).trim().to_string();
    let (head, note) = match without_url.split_once('：') {
        Some((h, n)) if !n.trim().is_empty() => (h.trim().to_string(), Some(n.trim().to_string())),
        _ => (without_url.clone(), None),
    };
    let mut v = serde_json::Map::new();
    let mut put = |k: &str, x: Value| {
        v.insert(k.into(), x);
    };
    if let Some(n) = &note {
        put("note", n.as_str().into());
    }
    if let Some(u) = &url {
        put("link", u.as_str().into());
    }
    if editing && (sentence.contains("不要链接") || sentence.contains("删掉链接")) {
        put("clear", serde_json::json!(["link"]));
    }
    if system.contains("支出分类") {
        if let Ok(n) = number.parse::<f64>() {
            put("amount", n.into());
        }
        if !editing {
            put("flow", "out".into());
            put("kind", after("支出分类之一：").into());
            put("note", sentence.split(|c: char| c.is_ascii_digit() || c.is_whitespace()).next().unwrap_or("").into());
        }
        if sentence.contains("退款") {
            put("refund", true.into());
        }
        for (word, code) in [("新币", "SGD"), ("港币", "HKD"), ("美元", "USD"), ("人民币", "CNY")] {
            if sentence.contains(word) {
                put("currency", code.into());
            }
        }
    } else if system.contains("截止日期") {
        if !editing {
            put("title", head.trim_start_matches(|c: char| "下周一二三四五六日前每天".contains(c)).trim().into());
            put("group", after("分组之一：").into());
        }
        if let Some(d) = date {
            put("due_date", d.into());
        }
        if sentence.contains("每天") {
            put("type", if sentence.contains("打卡") { "打卡" } else { "重复" }.into());
            put("rule", "daily".into());
        }
    } else if system.contains("渠道之一") {
        if !editing {
            let rest = head.split("投了").nth(1).unwrap_or(&head);
            let mut parts = rest.split(['，', ',']);
            let first = parts.next().unwrap_or("");
            let (company, position) = first.split_once('的').unwrap_or((first, ""));
            put("company", company.trim().into());
            put("position", position.trim().into());
            put("location", parts.next().unwrap_or("").trim().into());
            put("channel", parts.next().unwrap_or("").trim().into());
            put("status", after("状态之一：").into());
        }
    } else if system.contains("出发日期") {
        if !editing {
            put("name", head.trim_start_matches(|c: char| "下周一二三四五六日去".contains(c)).trim().into());
            put("template", after("模板之一：").into());
        }
        if let Some(d) = date {
            put("depart_on", d.into());
        }
    } else {
        if !editing {
            let title = head.split(['，', ',']).next().unwrap_or(&head).trim_start_matches("看完了").trim_start_matches("读完了").trim();
            put("title", title.into());
        }
        if sentence.contains('完') {
            put("status", "done".into());
        }
        for (word, n) in [("五星", 5), ("四星", 4), ("三星", 3), ("两星", 2), ("一星", 1)] {
            if sentence.contains(word) {
                put("rating", n.into());
            }
        }
    }
    Value::Object(v).to_string()
}

/// The mock model's 柚子转为待办: a card per line of the note (its list items or sentences), up to 5; what
/// follows 「：」 is its 内容, 每天 a daily check-in.
fn mock_note_tasks(user: &str) -> String {
    let note = user.split_once("：\n").map_or(user, |(_, n)| n).split("\n\n已经转成的待办").next().unwrap_or("");
    let cards: Vec<Value> = note
        .split(['\n', '；', '。'])
        .map(|l| l.trim().trim_start_matches(|c: char| c == '-' || c.is_ascii_digit() || c == '.').trim().to_string())
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .take(5)
        .map(|l| {
            let (title, body) = l.split_once('：').map_or((l.as_str(), None), |(t, b)| (t, Some(b.trim())));
            let mut card = serde_json::json!({ "title": title.trim() });
            if let Some(b) = body.filter(|b| !b.is_empty()) {
                card["note"] = b.into();
            }
            if l.contains("每天") {
                card["type"] = "打卡".into();
                card["rule"] = "daily".into();
            }
            card
        })
        .collect();
    Value::Array(cards).to_string()
}

// ---------- commands ----------

/// 设置 → 柚子 → 面板帮手: the two profiles (None: 柚子现在选的).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Helpers {
    pub write: Option<String>,
    pub fill: Option<String>,
}

fn helpers(c: &rusqlite::Connection) -> Helpers {
    Helpers { write: model_choice(c, Helper::Write), fill: model_choice(c, Helper::Fill) }
}

#[tauri::command]
pub fn youzi_assist_models(state: tauri::State<AppState>) -> Result<Helpers, String> {
    state.youzi.with_db(|c| Ok(helpers(c)))
}

#[tauri::command]
pub fn youzi_assist_model_set(state: tauri::State<AppState>, helper: Helper, model: Option<String>) -> Result<Helpers, String> {
    let model = model.filter(|m| !m.is_empty());
    super::schedule::check_model(&state.youzi, &model)?;
    state.youzi.with_db(|c| {
        pref_set(c, helper.key(), &model.clone().unwrap_or_default())?;
        Ok(helpers(c))
    })
}

/// 见字如面: `mode` polish (`text` the passage picked) | continue (`text` before the caret, `after` after it);
/// `request` this time's ask (optional). Only the proposed text: the page confirms and writes it.
#[tauri::command]
pub async fn article_assist(app: AppHandle, id: i64, mode: String, text: String, after: Option<String>, request: Option<String>) -> Result<AssistOut, String> {
    article_assist_on(&app.state::<AppState>(), id, &mode, &text, after.as_deref(), request.as_deref()).await
}

/// Remembers the local model picked (select() calls it), for starting it when a help needs one.
pub fn remember_local(conn: &rusqlite::Connection, key: &str) {
    let _ = pref_set(conn, LAST_LOCAL, key);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::tests::memory_db;

    #[test]
    fn site_english_from_the_reply() {
        let reply = mock_reply(&format!("{MARK}{}", site_en(SITE_EN)), "标题：春天的散步\n正文：\n沿着河边走了一圈");
        assert_eq!(parse_site_english(&reply).unwrap(), SiteEnglish { title: Some("[Mock] 春天的散步".into()), summary: Some("A mock summary of this piece.".into()) });
        assert_eq!(parse_site_english("{\"title\": \"Big Fish\"}").unwrap().summary, None);
        assert!(parse_site_english("Sorry").is_err() && parse_site_english("{\"title\": \"\"}").is_err());
    }

    #[test]
    fn replies_are_read_through_fences_and_chatter() {
        assert_eq!(json_in("好的：\n```json\n{\"a\": 1}\n```\n希望有用"), Some(serde_json::json!({ "a": 1 })));
        assert_eq!(json_in("[\"x\", \"y\"] 以上"), Some(serde_json::json!(["x", "y"])));
        assert_eq!(json_in("{不是 json} 然后 {\"b\": 2}"), Some(serde_json::json!({ "b": 2 })));
        assert_eq!(json_in("没有"), None);
        assert_eq!(clean_text("```\n改好的文字\n```"), "改好的文字");
        assert_eq!(clean_text("改好的：「今天很好。」"), "今天很好。");
        assert_eq!(clean_text("“他说「好」”"), "他说「好」");
        assert_eq!(clean_text("「一」和「二」"), "「一」和「二」"); // not one quoted block
    }

    #[test]
    fn fills_keep_only_what_makes_sense() {
        let kinds = vec![(1, "虚构".to_string()), (2, "非虚构".to_string())];
        let w = parse_work("{\"creator\": \"弗兰克·赫伯特\", \"country\": \"美国\", \"kind\": \"虚构\"}", &kinds).unwrap();
        assert_eq!(w, WorkFill { creator: Some("弗兰克·赫伯特".into()), country: Some("美国".into()), kind_id: Some(1) });
        let w = parse_work("{\"creator\": \"\", \"country\": \"未知\", \"kind\": \"科幻\"}", &kinds).unwrap();
        assert_eq!(w, WorkFill::default());
        assert!(parse_work("我不知道", &kinds).is_err());
        let j = parse_job("{\"company\": \"字节跳动\", \"position\": \"产品经理\", \"location\": \"\"}").unwrap();
        assert_eq!((j.company.as_deref(), j.position.as_deref(), j.location), (Some("字节跳动"), Some("产品经理"), None));
        let l = parse_list("[\"1. 查资料\", \"写提纲\", \"写提纲\", \"已经有的\", {\"title\": \"交稿\"}]", 8, &["已经有的".into()]).unwrap();
        assert_eq!(l, ["查资料", "写提纲", "交稿"]);
        // what Qwen3.5 9B wrote once: one bracketed item per line
        assert_eq!(parse_list("[确定选题]\n[收集资料]\n\n- 写初稿", 8, &[]).unwrap(), ["确定选题", "收集资料", "写初稿"]);
        assert!(parse_list("[]", 8, &[]).is_err());
        let items = parse_items("[{\"name\": \"护照\", \"kind\": \"重要物品\"}, {\"name\": \"牙刷\", \"kind\": \"护理\"}, \"雨伞\", {\"name\": \"雨伞\"}]", &[(5, "重要物品".into())], &["牙刷".into()]).unwrap();
        assert_eq!(items, [ItemIdea { name: "护照".into(), kind_id: Some(5) }, ItemIdea { name: "雨伞".into(), kind_id: None }]);
    }

    #[test]
    fn the_mock_model_answers_every_help() {
        let ask = |system: &str, user: &str| mock_reply(&format!("{MARK}{system}"), user);
        assert_eq!(clean_text(&ask(POLISH, "这次的要求：通顺\n\n原文：\n很好")), "非常好（模拟润色）");
        let kinds = vec![(1, "虚构".to_string())];
        assert_eq!(parse_work(&ask(&work_prompt(WORK_BOOKS, "books", &["虚构".into()]), "名称：沙丘"), &kinds).unwrap().kind_id, Some(1));
        assert_eq!(parse_job(&ask(&job_prompt(JOB), "招聘")).unwrap().company.as_deref(), Some("模拟公司"));
        assert_eq!(parse_list(&ask(&split_prompt(SPLIT), "任务：写论文"), 8, &[]).unwrap().len(), 3);
        let c = memory_db();
        let places = TaskPlaces::of(&c).unwrap();
        let note = "周末要做的 #生活\n- 交水电费\n- 给房东打电话：问续租\n- 每天背单词";
        let todos = parse_note_tasks(&ask(&note_tasks_prompt(NOTE_TASKS), &format!("笔记（记于 2026-10-10）：\n{note}\n\n已经转成的待办：交水电费")), &places, note, &["交水电费".into()]).unwrap();
        assert_eq!(todos.iter().map(|t| t.title.as_deref().unwrap()).collect::<Vec<_>>(), ["周末要做的 #生活", "给房东打电话", "每天背单词"]);
        assert_eq!((todos[1].note.as_deref(), todos[2].task_type.as_deref(), todos[2].rule.as_deref()), (Some("问续租"), Some("checkin"), Some("daily")));
        let items = parse_items(&ask(&trip_prompt(TRIP, &["随身".into()]), "出行：东京"), &[(9, "随身".into())], &[]).unwrap();
        assert_eq!((items.len(), items[0].kind_id), (3, Some(9)));
    }

    /// Every help on the real local model (8080), thinking off. Opt-in:
    ///   POMELO_REAL_LLM=1 [POMELO_MODEL=qwen3.5-9b] cargo test real_assist -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_assist() {
        if std::env::var("POMELO_REAL_LLM").as_deref() != Ok("1") {
            return;
        }
        let model = std::env::var("POMELO_MODEL").unwrap_or_else(|_| "qwen3.5-9b".into());
        let route = Route { target: crate::youzi::provider::Target::Local { model }, model: "local:x".into(), name: "X".into(), window: 32768, think: crate::youzi::cloud::Think::Switch, level: crate::youzi::cloud::Level::on() };
        let run = |label: &str, system: &str, user: &str| {
            let t = std::time::Instant::now();
            let out = tauri::async_runtime::block_on(ask(&route, &Level::on(), system, user, 1024)).unwrap();
            println!("\n===== {label} ({:.1}s)\n{out}", t.elapsed().as_secs_f64());
            out
        };
        let text = "今天开会讨论了很多东西，但是其实没有什么结论，大家都在说自己的想法，下次要早点准备一下资料，不然又浪费时间";
        println!("--> {}", clean_text(&run("润色：更简洁", POLISH, &format!("这次的要求：更简洁\n\n原文：\n{text}"))));
        println!("--> {}", clean_text(&run("润色：默认", POLISH, &format!("这次的要求：改得更通顺、自然，意思不变\n\n原文：\n{text}"))));
        let books: Vec<(i64, String)> = ["虚构", "非虚构", "漫画", "其他"].iter().enumerate().map(|(i, n)| (i as i64, n.to_string())).collect();
        let names: Vec<String> = books.iter().map(|b| b.1.clone()).collect();
        println!("--> {:?}", parse_work(&run("书：沙丘", &work_prompt(WORK_BOOKS, "books", &names), "名称：沙丘"), &books));
        println!("--> {:?}", parse_work(&run("书：人类简史", &work_prompt(WORK_BOOKS, "books", &names), "名称：人类简史"), &books));
        let films: Vec<(i64, String)> = ["电影", "剧集", "动漫"].iter().enumerate().map(|(i, n)| (i as i64, n.to_string())).collect();
        println!("--> {:?}", parse_work(&run("影：星际穿越", &work_prompt(WORK_FILMS, "films", &films.iter().map(|b| b.1.clone()).collect::<Vec<_>>()), "名称：星际穿越"), &films));
        let jd = "【字节跳动】产品经理-抖音电商（北京/上海）\n岗位职责：\n1. 负责抖音电商商家端产品规划\n2. 分析用户需求，推动产品迭代\n任职要求：本科及以上，2027 届毕业生";
        println!("--> {:?}", parse_job(&run("JD", &job_prompt(JOB), jd)));
        println!("--> {:?}", parse_list(&run("拆子任务", &split_prompt(SPLIT), "任务：写毕业论文开题报告\n内容：下周五前交给导师，要有研究背景、方法和时间安排\n截止：2026-10-23"), 8, &[]));
        let packing: Vec<(i64, String)> = ["重要物品", "随身", "护理", "兴趣"].iter().enumerate().map(|(i, n)| (i as i64, n.to_string())).collect();
        println!(
            "--> {:?}",
            parse_items(
                &run("出门漏带", &trip_prompt(TRIP, &packing.iter().map(|b| b.1.clone()).collect::<Vec<_>>()), "出行：东京五天\n出发：2026-11-01（今天 2026-10-12）\n这次的清单：身份证、手机、充电器、牙刷、换洗衣服\n模板和以前的出行里有、这次没有的：护照（2 次）、转换插头（2 次）、画本（1 次）"),
                &packing,
                &["身份证".into(), "手机".into(), "充电器".into(), "牙刷".into(), "换洗衣服".into()]
            )
        );
    }

    #[test]
    fn a_stopped_local_model_starts_and_cloud_rules_hold() {
        use crate::paths::DataPaths;
        let dir = crate::db::tests::temp_dir("youzi-assist");
        let p = Youzi::init(&DataPaths::new(dir.to_path_buf()), &dir, Mode::Mock);
        p.with_db(|c| Ok(remember_local(c, "ministral14b"))).unwrap();
        assert!(p.runtime.ready_model().is_none());
        // 填 follows 柚子现在选的 (Flash Max), 写 is Sonnet 写作 until changed
        p.keys.save(super::super::cloud::Service::DeepSeek.code(), "x").unwrap();
        p.keys.save(super::super::cloud::Service::Anthropic.code(), "x").unwrap();
        assert_eq!(tauri::async_runtime::block_on(route(&p, Helper::Fill)).unwrap().model, "cloud:deepseek-flash");
        assert_eq!(tauri::async_runtime::block_on(route(&p, Helper::Write)).unwrap().name, "Sonnet 写作");
        // a local profile: its model is started (the one picked last)
        let local = p.with_db(|c| super::super::profiles::save(c, super::super::profiles::Profile { id: String::new(), name: "本地".into(), model: "local:ministral14b".into(), thinking: false, effort: None, max_input: None, max_output: None, note: String::new() }, Some(&super::super::profiles::Fits::local(false, 32_768)))).unwrap();
        p.with_db(|c| pref_set(c, Helper::Fill.key(), &local.code())).unwrap();
        let r = tauri::async_runtime::block_on(route(&p, Helper::Fill)).unwrap();
        assert_eq!(r.model, "local:ministral14b");
        // one deleted since goes back to 柚子现在选的; "" is 柚子现在选的
        p.with_db(|c| pref_set(c, Helper::Write.key(), &"profile:gone".to_string())).unwrap();
        assert_eq!(tauri::async_runtime::block_on(route(&p, Helper::Write)).unwrap().name, "Flash Max");
        p.with_db(|c| pref_set(c, Helper::Write.key(), &String::new())).unwrap();
        assert_eq!(p.with_db(|c| Ok(model_choice(c, Helper::Write))).unwrap(), None);
        assert!(check(&p, &r, "finance").is_ok()); // local: everything
        let cloud = Route { model: "cloud:deepseek-flash".into(), ..r };
        assert!(check(&p, &cloud, "finance").is_ok()); // 收支 goes by default
        p.with_db(|c| data::set_cloud(c, data::FIN_FLOW, false, &[])).unwrap();
        assert_eq!(check(&p, &cloud, "finance").unwrap_err(), "选了云端模型：钱来钱往 · 收支不发给云端。换成本地模型再用。");
        assert!(check(&p, &cloud, "jobs").is_ok());
        assert!(check(&p, &cloud, "vault").is_err());
    }

    /// 见字如面 on the mock model: 润色 a passage, 续写 at the caret; a locked article or one in the trash never.
    #[test]
    fn articles_are_polished_and_continued_but_never_locked_ones() {
        use crate::modules::articles;
        let dir = crate::db::tests::temp_dir("youzi-article-assist");
        let st = AppState::init(crate::paths::DataPaths::new(dir.to_path_buf()), &dir, Mode::Mock);
        st.youzi.keys.save(super::super::cloud::Service::Anthropic.code(), "x").unwrap(); // 写: Sonnet 写作
        let make = |content: &str| st.with_db(|c| Ok(articles::create(c, serde_json::from_value(serde_json::json!({ "content": content })).unwrap())?.id)).unwrap();
        let id = make("# 东京的第三天\n早上很早就醒了。");
        let run = |id: i64, mode: &str, text: &str, after: Option<&str>| tauri::async_runtime::block_on(article_assist_on(&st, id, mode, text, after, None));
        assert_eq!(run(id, "polish", "早上很早就醒了。", None).unwrap(), AssistOut { text: "早上非常早就醒了。（模拟润色）".into() });
        assert_eq!(run(id, "continue", "# 东京的第三天\n早上很早就醒了。", Some("")).unwrap().text, "接着写下去的一段。（模拟续写）");
        assert_eq!(tauri::async_runtime::block_on(article_assist_on(&st, id, "polish", "很好", None, Some("更口语"))).unwrap().text, "非常好（模拟润色）");
        assert!(run(id, "polish", "  ", None).unwrap_err().contains("没有可以润色"));
        assert!(run(id, "continue", " ", Some(" ")).is_err());
        assert!(run(id, "rewrite", "x", None).is_err());
        // locked / in the trash: refused before any model
        st.with_db(|c| articles::set_locked(c, id, true, &crate::modules::vault::test_key()).map(|_| ())).unwrap();
        assert!(run(id, "polish", "早上", None).unwrap_err().contains("加密"));
        let gone = make("扔掉的");
        st.with_db(|c| articles::trash(c, gone)).unwrap();
        assert!(run(gone, "continue", "扔掉的", None).unwrap_err().contains("废纸篓"));
        assert!(run(9999, "polish", "x", None).is_err());
    }

    const TODAY: &str = "2026-10-12";

    /// One sentence through the mock model, read back like the command does.
    fn quick(c: &rusqlite::Connection, module: &str, sentence: &str) -> QuickFill {
        let (fields, read) = quick_fields(c, module, TODAY, false).unwrap();
        let system = format!("{MARK}{}\n{}\n{fields}", quick_prompt(QUICK, false), calendar(TODAY));
        let mut f = read(&json_in(&mock_reply(&system, sentence)).unwrap(), sentence);
        fix_dates(module, &mut f, sentence, TODAY);
        f
    }

    /// 一句话改好 through the mock model, on the record's text.
    fn change(c: &rusqlite::Connection, module: &str, id: i64, sentence: &str) -> QuickFill {
        let (fields, read) = quick_fields(c, module, TODAY, true).unwrap();
        let (_, now, _) = data::record_text(c, TODAY, &data::PageRef { kind: record_kind(module).unwrap().into(), id }).unwrap();
        let system = format!("{MARK}{}\n{}\n{fields}\n\n现在的样子：\n{now}", quick_prompt(QUICK_EDIT, true), calendar(TODAY));
        let mut f = read(&json_in(&mock_reply(&system, sentence)).unwrap(), sentence);
        fix_dates(module, &mut f, sentence, TODAY);
        f
    }

    #[test]
    fn date_words_are_read_from_today() {
        let d = |s: &str| date_in(s, TODAY);
        assert_eq!(d("下周五前交开题报告").as_deref(), Some("2026-10-23"));
        assert_eq!(d("这周五交").as_deref(), Some("2026-10-16"));
        assert_eq!(d("周日去爬山").as_deref(), Some("2026-10-18"));
        assert_eq!(d("上周三面试了").as_deref(), Some("2026-10-07"));
        assert_eq!(d("下个星期一开会").as_deref(), Some("2026-10-19"));
        assert_eq!(d("下下周二").as_deref(), Some("2026-10-27"));
        assert_eq!(d("大后天出发").as_deref(), Some("2026-10-15"));
        assert_eq!(d("昨天打车 28").as_deref(), Some("2026-10-11"));
        assert_eq!(d("11月3日去东京").as_deref(), Some("2026-11-03"));
        assert_eq!(d("20号交房租").as_deref(), Some("2026-10-20"));
        assert_eq!(d("午饭 35 新币"), None); // a number isn't a date
        assert_eq!(d("从明天到下周五"), None); // two dates: the model decides
        assert_eq!(d("2月30号"), None);
    }

    #[test]
    fn the_calendar_names_the_days() {
        let cal = calendar(TODAY);
        assert!(cal.starts_with("今天是 2026-10-12（周一），昨天 2026-10-11，明天 2026-10-13，后天 2026-10-14。这周一 2026-10-12、"), "{cal}");
        assert!(cal.contains("下周一 2026-10-19、下周二 2026-10-20、下周三 2026-10-21、下周四 2026-10-22、下周五 2026-10-23、下周六 2026-10-24、下周日 2026-10-25。"), "{cal}");
        assert!(cal.contains("上周三 2026-10-07"), "{cal}");
    }

    #[test]
    fn one_sentence_fills_each_new_panel() {
        let c = memory_db();
        let id = |module: &str, name: &str| kinds::list(&c, module).unwrap().into_iter().find(|k| k.name == name).unwrap().id;
        // 收支
        let f = quick(&c, "finance", "午饭 35 新币");
        assert_eq!((f.flow.as_deref(), f.amount, f.currency.as_deref(), f.day.as_deref(), f.kind_id, f.note.as_deref()), (Some("out"), Some(3500), Some("SGD"), Some(TODAY), Some(id("fin_out", "餐饮")), Some("午饭")));
        // 任务: 下周五 from the calendar; a 分组 the sentence doesn't name stays out
        let g = todo::create_group(&c, "🖥️ 学业").unwrap().id;
        let f = quick(&c, "todo", "下周五前交开题报告");
        assert_eq!((f.title.as_deref(), f.due_date.as_deref(), f.group_id), (Some("交开题报告"), Some("2026-10-23"), None));
        let f = quick(&c, "todo", "下周五前交学业报告");
        assert_eq!(f.group_id, Some(g));
        // 投递: 渠道 and 状态 by name, the step today
        let f = quick(&c, "jobs", "投了某公司的产品经理，北京，内推");
        let applied = crate::modules::jobs::statuses(&c).unwrap().into_iter().find(|s| s.name == "已投递").unwrap().id;
        assert_eq!((f.company.as_deref(), f.position.as_deref(), f.location.as_deref()), (Some("某公司"), Some("产品经理"), Some("北京")));
        assert_eq!((f.kind_id, f.status_id, f.day.as_deref()), (Some(id("job_channel", "内推")), Some(applied), Some(TODAY)));
        // 书影: done without a year → this year
        let f = quick(&c, "films", "看完了沙丘，四星");
        assert_eq!((f.title.as_deref(), f.status.as_deref(), f.rating, f.finished_year.as_deref()), (Some("沙丘"), Some("done"), Some(4), Some("2026")));
        // 新出行: the template by name
        let tp = packing::create_template(&c, serde_json::from_value(serde_json::json!({ "name": "出国" })).unwrap()).unwrap().id;
        let f = quick(&c, "packing", "下周六去东京五天");
        assert_eq!((f.name.as_deref(), f.depart_on.as_deref(), f.template_id), (Some("东京五天"), Some("2026-10-24"), Some(tp)));
        assert!(quick_fields(&c, "notes", TODAY, false).is_err());
        // more of a card: a task's 内容, 打卡 and its rule, its link; a 退款
        let f = quick(&c, "todo", "每天打卡背单词：先背 20 个 https://example.com/words");
        assert_eq!((f.title.as_deref(), f.note.as_deref(), f.task_type.as_deref(), f.rule.as_deref(), f.link.as_deref()), (Some("打卡背单词"), Some("先背 20 个"), Some("checkin"), Some("daily"), Some("https://example.com/words")));
        assert_eq!(quick(&c, "finance", "退款 35").refund, Some(true));
        let f = quick(&c, "jobs", "投了某公司的运营：JD 写着要会剪辑");
        assert_eq!(f.note.as_deref(), Some("JD 写着要会剪辑"));
    }

    #[test]
    fn one_sentence_changes_an_open_record() {
        let c = memory_db();
        let g = todo::create_group(&c, "生活").unwrap().id;
        let t = todo::create_task_on(&c, serde_json::from_value(serde_json::json!({ "groupId": g, "title": "交房租", "dueDate": "2026-10-14", "link": "https://example.com/pay" })).unwrap(), TODAY).unwrap().id;
        // only what the sentence says; nothing defaults
        let f = change(&c, "todo", t, "改到下周五，内容：记得要收据");
        assert_eq!((f.title, f.due_date.as_deref(), f.note.as_deref(), f.group_id, f.clear.len()), (None, Some("2026-10-23"), Some("记得要收据"), None, 0));
        assert_eq!(change(&c, "todo", t, "不要链接了").clear, ["link"]);
        let e = crate::modules::finance::create_entry(&c, serde_json::from_value(serde_json::json!({ "flow": "out", "amount": 3500, "currency": "SGD", "day": "2026-10-01" })).unwrap()).unwrap().id;
        let f = change(&c, "finance", e, "其实是 42");
        assert_eq!((f.amount, f.flow, f.day, f.currency), (Some(4200), None, None, None));
        // a key the module can't empty is dropped; a rule alone keeps the type when editing
        let (_, read) = quick_fields(&c, "todo", TODAY, true).unwrap();
        let f = read(&serde_json::json!({ "clear": ["title", "link"], "rule": "weekly:1" }), "");
        assert_eq!((f.clear, f.task_type, f.rule.as_deref()), (vec!["link".to_string()], None, Some("weekly:1")));
        let (_, read) = quick_fields(&c, "todo", TODAY, false).unwrap();
        let f = read(&serde_json::json!({ "rule": "every:3d", "times": "5", "link": "https://made.up/x" }), "每三天一次，五次");
        assert_eq!((f.task_type.as_deref(), f.repeat_total, f.link, f.clear.len()), (Some("repeat"), Some(5), None, 0)); // a link not in the sentence: made up
        let f = read(&serde_json::json!({ "type": "打卡", "rule": "monthly:1" }), "");
        assert_eq!((f.task_type.as_deref(), f.rule), (Some("checkin"), None)); // a check-in: daily / weekly only
        let f = read(&serde_json::json!({ "type": "进度条", "target": 300.4, "unit": "页" }), "");
        assert_eq!((f.target, f.unit.as_deref()), (Some(300), Some("页")));
        assert!(read(&serde_json::json!({ "rule": "hourly" }), "").rule.is_none());
    }

    #[test]
    fn filled_values_are_checked() {
        let c = memory_db();
        let (_, read) = quick_fields(&c, "finance", TODAY, false).unwrap();
        let f = read(&serde_json::json!({ "amount": "12.5", "currency": "港币", "day": "2026-02-30", "kind": "不存在", "flow": "支出" }), "");
        assert_eq!((f.amount, f.currency.as_deref(), f.day.as_deref(), f.kind_id), (Some(1250), Some("HKD"), Some(TODAY), None));
        assert_eq!(read(&serde_json::json!({ "amount": -3 }), "").amount, None);
        assert_eq!(read(&serde_json::json!({ "kind": "津贴" }), "").flow.as_deref(), Some("in")); // an income 分类 means income
        let (_, read) = quick_fields(&c, "books", TODAY, false).unwrap();
        let f = read(&serde_json::json!({ "title": "《沙丘》", "rating": 9, "year": "公元前", "status": "想读" }), "");
        assert_eq!((f.title.as_deref(), f.rating, f.finished_year, f.status.as_deref()), (Some("沙丘"), None, None, Some("todo")));
        assert_eq!(read(&serde_json::json!({ "status": "todo", "year": "2026" }), "").finished_year, None); // a year only once finished
        let (_, read) = quick_fields(&c, "todo", TODAY, false).unwrap();
        let f = read(&serde_json::json!({ "title": "x", "start_date": "2026-11-01", "due_date": "2026-10-20" }), "");
        assert_eq!((f.start_date, f.due_date.as_deref()), (None, Some("2026-10-20"))); // a start after the end is dropped
        let f = read(&serde_json::json!({ "title": "x", "start_date": "2026-10-13" }), "");
        assert_eq!((f.start_date, f.due_date.as_deref()), (None, Some("2026-10-13"))); // one day: the day it's due
        assert_eq!(read(&serde_json::json!({ "start_date": "2026-10-13", "due_date": "2026-10-13" }), "").start_date, None);
        let g = todo::create_group(&c, "学业").unwrap().id;
        let o = todo::create_goal(&c, serde_json::from_value(serde_json::json!({ "groupId": g, "name": "毕业论文" })).unwrap()).unwrap().id;
        let (_, read) = quick_fields(&c, "todo", TODAY, false).unwrap();
        let guess = serde_json::json!({ "title": "x", "group": "学业", "goal": "毕业论文" });
        assert_eq!((read(&guess, "交开题报告").group_id, read(&guess, "交开题报告").goal_id), (None, None)); // guessed: not filled
        assert_eq!((read(&guess, "论文开题报告").group_id, read(&guess, "论文开题报告").goal_id), (Some(g), Some(o)));
        assert!(mentions("个人网站写首页", "📌 个人网站上线") && !mentions("背单词", "学日语"));
        assert_eq!(pick(Some("餐".into()), &[(1, "餐饮".into()), (2, "交通".into())]), Some(1));
        assert_eq!(pick(Some("其".into()), &[(1, "其他".into()), (2, "其它".into())]), None); // ambiguous
    }

    /// 一句话填好 on the real local model (8080). Opt-in like real_assist:
    ///   POMELO_REAL_LLM=1 cargo test real_quick -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_quick() {
        if std::env::var("POMELO_REAL_LLM").as_deref() != Ok("1") {
            return;
        }
        let model = std::env::var("POMELO_MODEL").unwrap_or_else(|_| "qwen3.5-9b".into());
        let route = Route { target: crate::youzi::provider::Target::Local { model }, model: "local:x".into(), name: "X".into(), window: 32768, think: crate::youzi::cloud::Think::Switch, level: crate::youzi::cloud::Level::on() };
        let c = memory_db();
        let g = todo::create_group(&c, "学业").unwrap().id;
        todo::create_group(&c, "个人项目").unwrap();
        todo::create_goal(&c, serde_json::from_value(serde_json::json!({ "groupId": g, "name": "毕业论文" })).unwrap()).unwrap();
        for n in ["国内游 3～7 天", "出国", "周末短途"] {
            packing::create_template(&c, serde_json::from_value(serde_json::json!({ "name": n })).unwrap()).unwrap();
        }
        let cases = [
            ("finance", "午饭 35 新币"),
            ("finance", "昨天打车回家花了 28 块"),
            ("finance", "这个月奖学金到账 2000 新币"),
            ("todo", "下周五前交开题报告"),
            ("todo", "明天给导师发邮件约时间"),
            ("todo", "毕业论文这周四前改完第二章"),
            ("jobs", "投了字节跳动的产品经理，北京，内推"),
            ("jobs", "腾讯后台开发上周三面试了"),
            ("films", "看完了沙丘，四星"),
            ("books", "想读人类简史"),
            ("packing", "下周六去东京五天"),
        ];
        for (module, sentence) in cases {
            let (fields, read) = quick_fields(&c, module, TODAY, false).unwrap();
            let system = format!("{}\n{}\n{fields}", quick_prompt(QUICK, false), calendar(TODAY));
            let t = std::time::Instant::now();
            let reply = tauri::async_runtime::block_on(ask(&route, &Level::on(), &system, sentence, 512)).unwrap();
            let got = json_in(&reply).filter(Value::is_object).map(|v| {
                let mut f = read(&v, sentence);
                fix_dates(module, &mut f, sentence, TODAY);
                f
            });
            println!("\n== {module}: {sentence} ({:.1}s)\n{}\n--> {got:?}", t.elapsed().as_secs_f64(), reply.trim());
        }
    }

    #[test]
    fn picked_subtasks_and_items_are_added_in_one_go() {
        let c = memory_db();
        let today = todo::today(&c).unwrap();
        let g = todo::create_group(&c, "学习").unwrap().id;
        let parent = todo::create_task_on(&c, serde_json::from_value(serde_json::json!({ "groupId": g, "title": "写论文" })).unwrap(), &today).unwrap().id;
        let made = todo::create_subtasks(&c, parent, &["查资料".into(), "写提纲".into()], &today).unwrap();
        assert!(made.iter().all(|t| t.parent_id == Some(parent)));
        let kids: Vec<String> = todo::tasks(&c, Some(g), None).unwrap().into_iter().filter(|t| t.parent_id == Some(parent)).map(|t| t.title).collect();
        assert_eq!(kids, ["查资料", "写提纲"]);
        assert!(todo::create_subtasks(&c, parent, &[], &today).is_err());
        // a bad one stops the whole step
        assert!(todo::create_subtasks(&c, parent, &["好的".into(), "  ".into()], &today).is_err());
        assert_eq!(todo::tasks(&c, Some(g), None).unwrap().len(), 3);

        let trip = packing::create_trip(&c, serde_json::from_value(serde_json::json!({ "name": "东京" })).unwrap(), None).unwrap().id;
        let items: Vec<packing::ItemPatch> = ["充电宝", "雨伞"].iter().map(|n| serde_json::from_value(serde_json::json!({ "name": n })).unwrap()).collect();
        assert_eq!(packing::create_items(&c, packing::List::Trip, trip, items).unwrap().len(), 2);
        assert_eq!(packing::items(&c, packing::List::Trip, trip).unwrap().iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), ["充电宝", "雨伞"]);
    }
}
