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
//! - Model: two 模型预设 (设置 → 柚子 → 面板帮手), `Helper::Write` for writing (润色, 见字如面's 润色 and 续写,
//!   呦呦漫游's English title and summary; `assist.write`, unset = Sonnet 写作) and `Helper::Fill` for the rest
//!   (`assist.fill`, unset = 柚子现在选的); "" = 柚子现在选的. A module not sent to the cloud (钱来钱往 by default) is
//!   refused.
//! - Each help's plain-language part is mine to change in the 手册 (prompts.rs, `*_KEY`); the JSON each answers in stays here.

use super::cloud::Level;
use super::data::{self, Access};
use super::provider::{self, Event, Msg, Options};
use super::store::{pref_get, pref_set};
use super::{Youzi, Route};
use crate::modules::{common, kinds, packing, todo};
use crate::AppState;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Manager};

pub(crate) mod complete;
pub(crate) mod quick;
mod mock;
pub use complete::*;
pub use quick::*;
pub use mock::*;

/// Every assist system prompt starts with this (the mock model answers by it).
pub const MARK: &str = "【柚子帮忙】";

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

/// Where a help goes: its profile (a deleted one: 柚子现在选的).
async fn route(p: &Youzi, helper: Helper) -> Result<Route, String> {
    let code = p.with_db(|c| Ok(model_choice(c, helper))).unwrap_or(None);
    super::schedule::route(p, code.as_deref())
}

/// A module's data may go to the model (only the ones allowed to go to the cloud).
pub(crate) fn check(p: &Youzi, _route: &Route, module: &str) -> Result<(), String> {
    let m = data::module(module).ok_or_else(|| format!("没有这个模块：{module}"))?;
    let allowed = p.with_db(|c| Ok(data::cloud_allowed(c, &[])))?;
    let access = Access { cloud: true, cloud_allowed: allowed, ..Default::default() };
    // 钱来钱往's panels are 收支's
    let key = data::cloud_key(m.key, "entry");
    if access.may_send(&data::Query { module: Some(key.into()), label: String::new(), state: "ok".into(), result: String::new(), records: vec![] }) {
        Ok(())
    } else {
        Err(format!("{}不发给云端。", data::part_label(key).unwrap_or(m.label)))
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

#[cfg(test)]
mod tests;
