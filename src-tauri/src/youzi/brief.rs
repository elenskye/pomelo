//! 今日简报 (v0.4 phase 8; requirements「柚子 · 定时任务、今日简报、年度总结」):
//! - A card at the top of 首页: a few sentences 柚子 writes the first time 首页 is shown each day
//!   (the page asks for it), kept for the day; 「重写」 writes it again. On / off and its model are set
//!   in 柚子's 定时 subpage (preferences `brief.enabled`, default on; `brief.model`, a 模型预设, None = 柚子现在选的, which also
//!   says whether and how hard it thinks). Its prompt is mine to change there and in the 手册 (prompts.rs, key `PROMPT`;
//!   None = `DEFAULT_PROMPT`); the mood line's rule is the program's (`with_mood`).
//! - Reads only: 今天的待办、快到期的（3 天内）和过期的；今天该提醒的日子（提前提醒的那几天和当天）；该跟进
//!   的投递、在笔试面试的；最近两周的笔记里常在想什么；最近两周写、改过的文章（见字如面, 2.1: titles and openings). Rust reads them first (data.rs `brief_parts`, each part capped) and sends them in one request:
//!   the prompt (+ 柚子's persona for the tone, 2.0 P3), then the day and what was read (thinking as set, with room for it). It writes nothing but the brief.
//! - Notes come with their day and how long ago, and a line on when the last one was written (a feeling
//!   noted days ago isn't today's); the built-in prompt says so too.
//! - Its last line (the built-in prompt asks for it) gives the day's mood (轻松 / 很忙 / 有好消息 / 有烦心事 / 一般 →
//!   calm / busy / good / worry / plain; plain is the pomelo's usual face),
//!   kept in `briefs.mood` (not in the text) for the pomelo's face in the top bar, for an hour after the
//!   brief is done (`mood_at`); then, and without one, a random face that isn't sad.
//! - Model as 定时任务 (schedule.rs `route`): a stopped local model is started and stopped after (only
//!   when it started it and nothing else is using it); another running local model is used; cloud
//!   rules (modules not sent to cloud are left out and named under the card; hidden ones quietly).
//! - One per local day in youzi.db `briefs`; a rewrite keeps the old text until the new one is done,
//!   a failure keeps it too and says why. Not undoable, not exported. Doesn't take the reply slot
//!   (a local server queues requests).

use super::data::{self, Part};
use super::provider::{self, Event, Msg, Options};
use super::store::{pref_get, pref_set, NOW};
use super::{schedule, Youzi};
use crate::modules::common::{err, weekday, WEEKDAYS};
use crate::AppState;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Manager, State};

/// Starts the brief's system message (the mock model answers by it).
pub const MARK: &str = "【今日简报】";
const ENABLED: &str = "brief.enabled";
const MODEL: &str = "brief.model";
/// Its key in the prompts' list (prompts.rs; 手册 changes it).
pub const PROMPT: &str = "brief.prompt";
/// Tokens each part (待办, 日子, 投递, 笔记, 文章) may take.
const PART_BUDGET: i64 = 1200;
const MAX_TOKENS: i64 = 800;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Brief {
    pub enabled: bool,
    /// profile:<id>; None = 柚子现在选的.
    pub model: Option<String>,
    /// The prompt in use (`custom`: the user's own, else `DEFAULT_PROMPT`).
    pub prompt: String,
    pub custom: bool,
    pub day: String,
    /// The text (the last good one while rewriting or after a failure).
    pub content: String,
    /// none | writing | done | failed
    pub state: String,
    pub error: Option<String>,
    pub model_name: Option<String>,
    /// Modules not read (not sent to this cloud model).
    pub left_out: Vec<String>,
    /// While writing: starting (the local model) | writing.
    pub phase: Option<&'static str>,
    /// calm | busy | good | worry | plain (the last good brief's).
    pub mood: Option<String>,
    /// When the brief with that mood was done (UTC); None while rewriting or after a failure.
    pub mood_at: Option<String>,
}

/// The mood line's words and keys (一般: nothing in particular, the pomelo's usual face).
const MOODS: [(&str, &str); 5] = [("轻松", "calm"), ("很忙", "busy"), ("有好消息", "good"), ("有烦心事", "worry"), ("一般", "plain")];

/// The text without its last 「心情：…」 line, and that mood (a line the model got wrong stays as text).
pub fn split_mood(text: &str) -> (String, Option<&'static str>) {
    let trimmed = text.trim_end();
    let (head, last) = trimmed.rsplit_once('\n').unwrap_or(("", trimmed));
    let line: String = last.chars().filter(|c| !matches!(c, '*' | '「' | '」' | ' ' | '　' | '。')).collect();
    let Some(word) = line.strip_prefix("心情").map(|r| r.trim_start_matches(['：', ':'])) else {
        return (trimmed.to_string(), None);
    };
    match MOODS.iter().find(|(w, _)| *w == word) {
        Some((_, key)) => (head.trim_end().to_string(), Some(key)),
        None => (trimmed.to_string(), None),
    }
}

static WRITING: AtomicBool = AtomicBool::new(false);
static PHASE: Mutex<Option<&'static str>> = Mutex::new(None);

/// A brief is being written (a local model it started mustn't be stopped by others).
pub fn writing() -> bool {
    WRITING.load(Ordering::SeqCst)
}

fn set_phase(p: Option<&'static str>) {
    *PHASE.lock().unwrap_or_else(|e| e.into_inner()) = p;
}

/// (on, model)
pub fn settings(conn: &Connection) -> (bool, Option<String>) {
    (pref_get::<bool>(conn, ENABLED).ok().flatten().unwrap_or(true), pref_get::<Option<String>>(conn, MODEL).ok().flatten().flatten())
}

pub fn set_settings(conn: &Connection, enabled: bool, model: Option<&str>) -> Result<(), String> {
    pref_set(conn, ENABLED, &enabled)?;
    pref_set(conn, MODEL, &model)
}

/// Today's brief as the card shows it. A row left `writing` by a quit app reads as failed.
pub fn get(conn: &Connection, day: &str) -> Result<Brief, String> {
    let (enabled, model) = settings(conn);
    let (prompt, custom) = prompt_of(conn);
    type Row = (String, String, Option<String>, Option<String>, Option<String>, Option<String>, String);
    let row: Option<Row> = conn
        .query_row("SELECT content, state, error, model_name, left_out, mood, updated_at FROM briefs WHERE day = ?1", [day], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))
        .optional()
        .map_err(err)?;
    let mut b = Brief { enabled, model, prompt, custom, day: day.into(), content: String::new(), state: "none".into(), error: None, model_name: None, left_out: vec![], phase: None, mood: None, mood_at: None };
    if let Some((content, state, error, model_name, left_out, mood, at)) = row {
        let stale = state == "writing" && !writing();
        let mood_at = (state == "done" && mood.is_some()).then_some(at);
        b = Brief {
            content,
            state: if stale { "failed".into() } else { state },
            error: if stale { Some("上次没写完。".into()) } else { error },
            model_name,
            left_out: left_out.and_then(|l| serde_json::from_str(&l).ok()).unwrap_or_default(),
            mood,
            mood_at,
            ..b
        };
    }
    if b.state == "writing" {
        b.phase = *PHASE.lock().unwrap_or_else(|e| e.into_inner());
    }
    Ok(b)
}

/// Whether to write now: none yet, or a rewrite (`force`), or one a quit app left unfinished.
fn needs(b: &Brief, force: bool) -> bool {
    b.enabled && !writing() && (force || b.state == "none" || (b.state == "failed" && b.error.as_deref() == Some("上次没写完。")))
}

fn mark_writing(conn: &Connection, day: &str) -> Result<(), String> {
    conn.execute(
        &format!("INSERT INTO briefs (day, state) VALUES (?1, 'writing') ON CONFLICT (day) DO UPDATE SET state = 'writing', error = NULL, updated_at = {NOW}"),
        [day],
    )
    .map(|_| ())
    .map_err(err)
}

fn save_done(conn: &Connection, day: &str, text: &str, model: &str, model_name: &str, left_out: &[&str]) -> Result<(), String> {
    let (content, mood) = split_mood(text);
    conn.execute(
        &format!("UPDATE briefs SET content = ?2, state = 'done', error = NULL, model = ?3, model_name = ?4, left_out = ?5, mood = ?6, updated_at = {NOW} WHERE day = ?1"),
        params![day, content, model, model_name, serde_json::to_string(left_out).map_err(err)?, mood],
    )
    .map(|_| ())
    .map_err(err)
}

fn save_failed(conn: &Connection, day: &str, error: &str) -> Result<(), String> {
    conn.execute(&format!("UPDATE briefs SET state = 'failed', error = ?2, updated_at = {NOW} WHERE day = ?1"), params![day, error]).map(|_| ()).map_err(err)
}

/// The prompt 定时 and the 手册 show and I may rewrite (None = this); `with_mood` adds the mood line's rule (without a
/// mood line the face goes by the hour).
pub const DEFAULT_PROMPT: &str = "你是柚子，用户自己的生活记录 App「柚儿园」里的助手，在帮用户写今天的简报。
- 根据读到的数据写 3～6 句话，可以分两三小段；称呼用户「你」；不要标题、不要开场白和客套话。
- 只写这几件事：今天要做的、快到期的和过期的待办（看【一步一步】）；快到的日子，还有几天或者就是今天（看【来日方长】）；该跟进的投递、正在笔试面试的（看【投石问路】）；最近两周的笔记里常在想什么，一两句，像朋友一样提一下（看【念念不忘】）；最近在写的文章，提一句写到哪了或者在想什么（看【见字如面】）。
- 笔记都带着日期，写的是记下那天的想法和心情，不代表今天。几天前的笔记里有低落、烦心的情绪，之后好几天没再记，不要当成用户现在还不开心；可以轻轻问一句最近心境有没有变化。
- 没读到的就一个字都不要提（比如没读到笔记，就不要说笔记）。
- 提到具体的事照抄它的名称；不要编，也不要建议用户去记录什么。";
/// What `split_mood` reads, added after a prompt that doesn't ask for it already (an old one of mine may).
const MOOD_RULE: &str = "- 最后单独一行写今天的心情，只能是这五个之一：心情：轻松 / 心情：很忙 / 心情：有好消息 / 心情：有烦心事 / 心情：一般（看今天的事多不多、有没有好消息或烦心的事；烦心事只看今天和最近一两天的；没什么特别的就写「一般」）。";
#[cfg(test)]
const PROMPT_MAX: usize = 2000;

/// The prompt in use, and whether it's the user's own (手册 → 提示词, prompts.rs).
pub fn prompt_of(conn: &Connection) -> (String, bool) {
    match super::prompts::changed(conn, PROMPT).ok().flatten() {
        Some(p) => (p, true),
        None => (DEFAULT_PROMPT.into(), false),
    }
}

/// None or the built-in text = back to the built-in one.
#[cfg(test)]
pub fn set_prompt(conn: &Connection, prompt: Option<&str>) -> Result<(), String> {
    if let Some(p) = prompt {
        crate::modules::common::require(p, "提示词", PROMPT_MAX)?;
    }
    super::prompts::save(conn, PROMPT, prompt)
}

/// The prompt as sent: `part` (mine or `DEFAULT_PROMPT`) and the mood line's rule, unless it asks for that already.
pub fn with_mood(part: &str) -> String {
    if part.contains("心情：轻松") { part.to_string() } else { format!("{}\n{MOOD_RULE}", part.trim_end()) }
}

/// The request: the prompt (and 柚子's persona, for the tone), then the day and what was read.
pub fn prompt(written: &str, parts: &[Part], today: &str, persona: &str) -> Vec<Msg> {
    let wd = WEEKDAYS[(weekday(today) as usize).clamp(1, 7) - 1];
    let tone = if persona.trim().is_empty() { String::new() } else { format!("\n\n下面是你的人格，只管语气：\n\n{}", persona.trim()) };
    let system = format!("{MARK}{}{tone}", with_mood(written).trim());
    let read: Vec<String> = parts.iter().map(|p| format!("【{}】\n{}", p.title, p.text)).collect();
    let user = if read.is_empty() {
        format!("今天是 {today}（周{wd}）。这次什么数据都不能读，就写一句今天没什么要提醒的。")
    } else {
        let titles: String = parts.iter().map(|p| format!("【{}】", p.title)).collect();
        format!("今天是 {today}（周{wd}）。这次读到了：{titles}。\n\n{}", read.join("\n\n"))
    };
    vec![Msg::new("system", &system), Msg::new("user", &format!("{user}\n\n请写今天的简报。"))]
}

/// How long one whole answer may take (a busy cloud service may only send keep-alives for ~15 min).
const ANSWER_LIMIT: std::time::Duration = std::time::Duration::from_secs(300);

/// One answer, whole, within `ANSWER_LIMIT` (`max_tokens` already has room for thinking).
pub(crate) async fn ask(target: &provider::Target, messages: Vec<Msg>, max_tokens: i64, thinking: bool, effort: Option<String>) -> Result<(String, Option<(i64, i64)>), String> {
    let (mut out, mut usage) = (String::new(), None);
    let streamed = provider::stream(target.clone(), messages, Options { max_tokens: Some(max_tokens), thinking: Some(thinking), effort, ..Default::default() }, |e| match e {
        Event::Content(t) => out.push_str(&t),
        Event::Usage { prompt, completion, .. } => usage = Some((prompt, completion)),
        _ => {}
    });
    match tokio::time::timeout(ANSWER_LIMIT, streamed).await {
        Ok(r) => r?,
        Err(_) => return Err("模型 5 分钟都没写完（云端可能正忙），请稍后再试。".into()),
    }
    Ok((out.trim().to_string(), usage))
}

/// Writes `day`'s brief (the row is already `writing`).
async fn write(app: &AppHandle, day: &str) -> Result<(), String> {
    let st = app.state::<AppState>();
    let p: &Youzi = &st.youzi;
    let ((_, model), (written, _)) = p.with_db(|c| Ok((settings(c), prompt_of(c))))?;
    let local = p.profile(model.as_deref()).is_ok_and(|x| x.local_key().is_some());
    if local && p.runtime.ready_model().is_none() {
        set_phase(Some("starting"));
    }
    let (route, _, started) = schedule::route(p, model.as_deref()).await?;
    set_phase(Some("writing"));
    let result = async {
        let (access, today) = super::chat::access_for(app, &route).ok_or("读不到柚儿园的数据。")?;
        let (parts, left_out) = st.with_db(|c| data::brief_parts(c, &access, &today, PART_BUDGET))?;
        let persona = p.with_db(|c| super::prompts::persona(c)).unwrap_or_default();
        let thinking = route.level.thinking();
        let max = if thinking { MAX_TOKENS + super::context::think_room(route.window) } else { MAX_TOKENS };
        let (text, _) = ask(&route.target, prompt(&written, &parts, &today, &persona), max, thinking, route.level.effort()).await?;
        if split_mood(&text).0.is_empty() {
            return Err("模型没有写出内容。".to_string());
        }
        p.with_db(|c| save_done(c, day, &text, &route.model, &route.name, &left_out))
    }
    .await;
    if let Some(key) = started {
        if !p.runs.using("local") && !schedule::running() && p.runtime.local_status().active.is_some_and(|m| m.key == key) {
            p.runtime.stop().await;
        }
    }
    result
}

/// Starts writing today's brief when needed (`force`: 重写 / 重试). Returns at once.
fn start(app: &AppHandle, force: bool) -> Result<Brief, String> {
    let st = app.state::<AppState>();
    let day = st.with_db(|c| crate::modules::todo::today(c))?;
    let b = st.youzi.with_db(|c| get(c, &day))?;
    if force && !b.enabled {
        return Err("今日简报关着（柚子 → 定时）。".into());
    }
    if !needs(&b, force) || WRITING.swap(true, Ordering::SeqCst) {
        return Ok(b);
    }
    if let Err(e) = st.youzi.with_db(|c| mark_writing(c, &day)) {
        WRITING.store(false, Ordering::SeqCst);
        return Err(e);
    }
    let app2 = app.clone();
    let day2 = day.clone();
    tauri::async_runtime::spawn(async move {
        let r = write(&app2, &day2).await;
        let p = &app2.state::<AppState>().youzi;
        if let Err(e) = r {
            let _ = p.with_db(|c| save_failed(c, &day2, &e));
        }
        set_phase(None);
        WRITING.store(false, Ordering::SeqCst);
        p.changed();
    });
    st.youzi.with_db(|c| get(c, &day))
}

#[tauri::command]
pub fn youzi_brief(state: State<AppState>) -> Result<Brief, String> {
    let day = state.with_db(|c| crate::modules::todo::today(c))?;
    state.youzi.with_db(|c| get(c, &day))
}

/// 首页 asks on showing (`force` false: only when there's none today); 重写 / 重试 force it.
#[tauri::command]
pub fn youzi_brief_write(app: AppHandle, force: bool) -> Result<Brief, String> {
    start(&app, force)
}

/// 柚子 → 定时: on / off, the profile (None = 柚子现在选的).
#[tauri::command]
pub fn youzi_brief_set(state: State<AppState>, enabled: bool, model: Option<String>) -> Result<Brief, String> {
    let model = model.filter(|m| !m.trim().is_empty());
    let old = state.youzi.with_db(|c| Ok(settings(c).1))?;
    schedule::check_model_change(&state.youzi, old.as_deref(), &model)?;
    let day = state.with_db(|c| crate::modules::todo::today(c))?;
    state.youzi.with_db(|c| {
        set_settings(c, enabled, model.as_deref())?;
        get(c, &day)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youzi::store::tests::memory_db;

    #[test]
    fn one_a_day_rewrites_keep_the_old_text_and_settings_default_on() {
        let c = memory_db();
        assert_eq!(settings(&c), (true, None));
        let b = get(&c, "2026-10-15").unwrap();
        assert_eq!((b.state.as_str(), b.content.as_str()), ("none", ""));
        assert!(needs(&b, false));
        mark_writing(&c, "2026-10-15").unwrap();
        // not being written in this process: a quit app left it, so it's written again
        let b = get(&c, "2026-10-15").unwrap();
        assert_eq!((b.state.as_str(), b.error.as_deref()), ("failed", Some("上次没写完。")));
        assert!(needs(&b, false));
        save_done(&c, "2026-10-15", "今天有两件事。\n\n**心情：很忙**", "local:x", "X", &["投石问路"]).unwrap();
        let b = get(&c, "2026-10-15").unwrap();
        assert_eq!((b.state.as_str(), b.left_out.clone()), ("done", vec!["投石问路".to_string()]));
        assert_eq!((b.content.as_str(), b.mood.as_deref()), ("今天有两件事。", Some("busy")));
        assert!(!needs(&b, false) && needs(&b, true));
        // a rewrite that fails keeps the text
        mark_writing(&c, "2026-10-15").unwrap();
        save_failed(&c, "2026-10-15", "本地模型没能启动").unwrap();
        let b = get(&c, "2026-10-15").unwrap();
        assert_eq!((b.state.as_str(), b.content.as_str(), b.error.as_deref()), ("failed", "今天有两件事。", Some("本地模型没能启动")));
        assert!(!needs(&b, false));
        // another day starts empty; off = never written
        assert_eq!(get(&c, "2026-10-16").unwrap().state, "none");
        set_settings(&c, false, Some("profile:terra")).unwrap();
        let b = get(&c, "2026-10-16").unwrap();
        assert_eq!((b.enabled, b.model.as_deref()), (false, Some("profile:terra")));
        assert!(!needs(&b, true));
        // the prompt: the built-in one until rewritten; the built-in text or None goes back to it
        assert_eq!((b.prompt.as_str(), b.custom), (DEFAULT_PROMPT, false));
        set_prompt(&c, Some(" 写短一点。\n- 心情：轻松 \n")).unwrap();
        let b = get(&c, "2026-10-16").unwrap();
        assert_eq!((b.prompt.as_str(), b.custom), ("写短一点。\n- 心情：轻松", true));
        assert!(set_prompt(&c, Some("  ")).is_err());
        set_prompt(&c, Some(DEFAULT_PROMPT)).unwrap();
        assert_eq!(prompt_of(&c), (DEFAULT_PROMPT.to_string(), false));
        set_prompt(&c, Some("写短一点。")).unwrap();
        set_prompt(&c, None).unwrap();
        assert!(!prompt_of(&c).1);
    }

    #[test]
    fn the_brief_reads_three_parts_under_the_models_rules() {
        let pomelo = crate::db::tests::memory_db();
        data::tests::seed_jobs(&pomelo);
        let today = data::tests::TODAY;
        // no notes in two weeks: no part for them
        let (parts, _) = data::brief_parts(&pomelo, &data::Access::default(), today, PART_BUDGET).unwrap();
        assert_eq!(parts.len(), 2);
        pomelo.execute("INSERT INTO notes (content, created_at) VALUES ('又在想要不要换城市 #生活', '2026-10-10T02:00:00.000Z')", []).unwrap();
        let (parts, left) = data::brief_parts(&pomelo, &data::Access::default(), today, PART_BUDGET).unwrap();
        assert_eq!(parts.iter().map(|p| p.title.as_str()).collect::<Vec<_>>(), ["一步一步", "投石问路", "念念不忘"]);
        assert!(left.is_empty());
        // 文章: changed in two weeks, not locked or trashed; an older one alone is no part
        pomelo.execute("INSERT INTO articles (title, content, created_at, updated_at) VALUES ('去年的游记', '# 去年的游记\n\n很久以前写的', '2026-09-01T02:00:00.000Z', '2026-09-01T02:00:00.000Z')", []).unwrap();
        assert_eq!(data::brief_parts(&pomelo, &data::Access::default(), today, PART_BUDGET).unwrap().0.len(), 3);
        pomelo.execute("INSERT INTO articles (title, content, created_at, updated_at) VALUES ('换城市这件事', '# 换城市这件事\n\n列了三个城市的房租和通勤', '2026-10-11T02:00:00.000Z', '2026-10-11T02:00:00.000Z')", []).unwrap();
        let (with_articles, _) = data::brief_parts(&pomelo, &data::Access::default(), today, PART_BUDGET).unwrap();
        let a = with_articles.iter().find(|p| p.title == "见字如面").unwrap();
        assert!(a.text.contains("换城市这件事") && a.text.contains("列了三个城市") && !a.text.contains("去年的游记"), "{}", a.text);
        assert!(parts[2].text.contains("又在想要不要换城市"));
        // each note says when, and the part says nothing came after
        assert!(parts[2].text.contains("2 天前）：又在想要不要换城市") && parts[2].text.contains("最近一条记于 2026-10-10（2 天前），之后没有再记。"), "{}", parts[2].text);
        // cloud without 投石问路; 念念不忘 hidden: quietly left out
        let cloud = data::Access { cloud: true, cloud_allowed: vec!["todo".into(), "notes".into()], hidden: vec!["notes".into()], ..Default::default() };
        let (parts, left) = data::brief_parts(&pomelo, &cloud, today, PART_BUDGET).unwrap();
        assert_eq!((parts.len(), left), (1, vec!["来日方长", "投石问路", "见字如面"]));
        let msgs = prompt(DEFAULT_PROMPT, &parts, today, "叫我小柚");
        assert!(msgs[0].content.starts_with(MARK) && msgs[0].content.contains("叫我小柚") && msgs[0].content.contains("心情：轻松"));
        assert!(msgs[1].content.contains("这次读到了：【一步一步】。") && msgs[1].content.contains("周一"));
        assert!(!prompt(DEFAULT_PROMPT, &[], today, "").iter().any(|m| m.content.contains("指令") || m.content.contains("读到了")));
        // the mock model answers it
        let (text, _) = tauri::async_runtime::block_on(ask(&provider::Target::Mock { thinking: false, bill: None }, msgs, MAX_TOKENS, true, None)).unwrap();
        assert!(text.contains("模拟简报"));
        assert_eq!(split_mood(&text).1, Some("busy"));
    }

    #[test]
    fn the_mood_line_comes_off_the_text() {
        assert_eq!(split_mood("今天很空。\n心情：轻松"), ("今天很空。".into(), Some("calm")));
        assert_eq!(split_mood("好消息！\n\n心情: 有好消息。\n"), ("好消息！".into(), Some("good")));
        assert_eq!(split_mood("一堆事。\n「心情：有烦心事」"), ("一堆事。".into(), Some("worry")));
        assert_eq!(split_mood("还行。\n心情：一般"), ("还行。".into(), Some("plain")));
        // no line, or a mood it doesn't know: the text stays whole
        assert_eq!(split_mood("今天没什么。"), ("今天没什么。".into(), None));
        assert_eq!(split_mood("还行。\n心情：凑合"), ("还行。\n心情：凑合".into(), None));
        assert_eq!(split_mood("心情：很忙"), ("".into(), Some("busy")));
    }

    /// The real brief on the local model (ask first), on the import files, today = 2026-10-12 or
    /// POMELO_TODAY: POMELO_REAL_LLM=1 [POMELO_MODEL=qwen3.5-9b]. POMELO_SHOW=1 prints what it read.
    /// Cloud models are the user's to test (in the installed app).
    #[test]
    #[ignore]
    fn real_brief() {
        if std::env::var("POMELO_REAL_LLM").as_deref() != Ok("1") {
            return;
        }
        let (target, access) = (provider::Target::Local { model: std::env::var("POMELO_MODEL").unwrap_or_else(|_| "qwen3.5-9b".into()) }, data::Access::default());
        let pomelo = crate::youzi::chat::tests::real_pomelo();
        let today = std::env::var("POMELO_TODAY").unwrap_or_else(|_| data::tests::TODAY.into());
        let (parts, left) = data::brief_parts(&pomelo, &access, &today, PART_BUDGET).unwrap();
        if std::env::var("POMELO_SHOW").is_ok() {
            for p in &parts {
                println!("【{}】\n{}\n", p.title, p.text);
            }
        }
        let t = std::time::Instant::now();
        let r = tauri::async_runtime::block_on(ask(&target, prompt(DEFAULT_PROMPT, &parts, &today, ""), MAX_TOKENS + 8192, true, None));
        println!("==== 今日简报 ({:.1}s, left out {left:?})\n{r:?}", t.elapsed().as_secs_f64());
        if let Ok((text, _)) = r {
            println!("\n{text}");
        }
    }
}
