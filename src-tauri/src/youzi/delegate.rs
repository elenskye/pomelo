//! 委派 (requirements「柚子（AI）· 子代理和委派」): the main conversation hands a task to a 子代理 in the background
//! and keeps talking. One row of `delegations` a task; its 委派卡 hangs under the reply that delegated (chat.rs `fill`).
//! - Who: Translator (text → `translate::translate_with`, its own settings and preset; `to` overrides the target),
//!   Pub2MD (the question's files → its own queue, one document at a time, its spend rule as on its page: a document
//!   stopped before the upload waits for 「上传」 on the card), DevJanitor (its Agent's tools, SKILL and preset in a
//!   conversation of its own; its cards show under the 委派卡) and Worker (no workbench: reads the files it was given,
//!   searches the web, queries Pomelo's data; no persona, memory, 知识库, cards or writes; its preset `WORKER_PREF`).
//!   Worker and DevJanitor run as a background conversation (kind 'work', like a 定时任务's run; talk.rs `system`).
//!   Worker's prompt is mine to change in the 手册 but for what it can do (`WORKER_PART`, prompts.rs).
//! - 柚子 delegates on its own (`TOOL`, 自己做): only the task and the materials it names go (text, the question's files).
//! - At most `MAX_RUNNING` at once; more wait (`queued`) and start as one ends (`pump`, claimed in one statement).
//! - 停止 any time: a waiting one at once; a conversation's run is stopped (what it wrote is the conclusion); a
//!   translation keeps what it wrote; Pub2MD stops its document (继续 on its page goes on).
//! - Its end (done, stopped, failed) joins the main conversation as a message tagged 「委派 · 名字」 (the conclusion, cut at
//!   `SHOWN`; the card has it all) and 柚子 answers it with a line (`deliver`): when the main conversation is free, after
//!   its own queue. An App quit stops what was running (never delivered).
//! - Nothing here is undone (it is conversation).

use super::assistants::janitor::agent as janitor;
use super::assistants::{pub2md, translate};
use super::chat::{self, Extras};
use super::data::Answer;
use super::store::{pref_get, pref_set, NOW};
use super::{schedule, skills, talk};
use crate::modules::common::{err, Tx};
use crate::AppState;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State};

pub const TOOL: &str = "pomelo_delegate";
pub const MAX_RUNNING: i64 = 3;
/// Worker's preset: `{ "model": "profile:<id>" }` (none = 柚子现在选的).
pub const WORKER_PREF: &str = "assistant.worker";
/// The window's event when a delegation changes.
pub const EVENT: &str = "youzi-delegations";
/// The conclusion's characters that join the main conversation.
const SHOWN: usize = 3000;
/// Lines kept in a delegation's log.
const LOG_LINES: usize = 200;

/// (id, name) in the order the tool lists them.
pub const AGENTS: [(&str, &str); 4] = [("translate", "Translator"), ("pub2md", "Pub2MD"), ("janitor", "DevJanitor"), ("worker", "Worker")];

pub fn name_of(agent: &str) -> &'static str {
    AGENTS.iter().find(|(a, _)| *a == agent).map_or("子代理", |(_, n)| n)
}

/// Starts Worker's system message (the mock model answers by it).
pub const WORKER_MARK: &str = "【Worker】";
pub const WORKER_KEY: &str = "worker.system";
/// Where what a Worker can do (its tools: the program's) stands in its part.
pub const CAN: &str = "〔能做的〕";
const CAN_DO: &str = "- 只用这次提供的工具读交给你的文件、联网搜索或查柚儿园的数据
- 缺工具或权限时，在结论里写明哪些内容没查到
- 不能记录、修改任何东西，也没有卡片可提
- 不能问人，拿不准的写进结论";
/// Worker's part as built in (mine to change in the 手册).
pub const WORKER_PART: &str = "你是柚子派出去的帮手 Worker，在后台做一件交给你的事，做完写一份结论带回去
〔能做的〕
- 只做交代的这件事，不闲聊
- 结论先用一两句话说结果，再写要点和依据
  - 用到的出处照常标 [n]
  - 做不到的直说缺什么
  - 正常使用标点";

/// Worker's prompt with `part` (the mark first, for the mock model).
pub fn worker_prompt(part: &str) -> String {
    format!("{WORKER_MARK}{}", part.replace(CAN, CAN_DO))
}

/// After a conclusion (the end of the message 柚子 answers).
pub const BACK_RULE: &str = "（上面是你委派出去的活带回来的结果，不是 Elen 说的话\n- 用一两句话告诉 Elen 结果、要不要接着做什么\n- 不复述全文，全文在委派卡上）";

// ---------- the rows ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Given {
    pub artifact: i64,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Delegation {
    pub id: i64,
    pub agent: String,
    pub name: &'static str,
    pub task: String,
    pub text: String,
    pub files: Vec<String>,
    pub target: Option<String>,
    /// queued | running | done | stopped | failed
    pub state: String,
    pub progress: String,
    pub output: String,
    pub error: Option<String>,
    pub folder: Option<String>,
    /// Pub2MD's spend rule stopped the document before its upload: 「上传」 goes on.
    pub confirm: bool,
    pub session_id: Option<i64>,
    /// DevJanitor's cards (under the 委派卡).
    pub janitor: Vec<janitor::Card>,
    pub created_at: String,
    pub ended_at: Option<String>,
}

const COLS: &str = "id, agent, task, text, files, target, state, progress, output, error, folder, session_id, created_at, ended_at";

fn row(r: &rusqlite::Row) -> rusqlite::Result<Delegation> {
    let agent: String = r.get(1)?;
    let files: String = r.get(4)?;
    let progress: String = r.get(7)?;
    Ok(Delegation {
        id: r.get(0)?,
        name: name_of(&agent),
        agent,
        task: r.get(2)?,
        text: r.get(3)?,
        files: serde_json::from_str::<Vec<Given>>(&files).unwrap_or_default().into_iter().map(|g| g.name).collect(),
        target: r.get(5)?,
        state: r.get(6)?,
        confirm: progress == CONFIRM,
        progress,
        output: r.get(8)?,
        error: r.get(9)?,
        folder: r.get(10)?,
        session_id: r.get(11)?,
        janitor: vec![],
        created_at: r.get(12)?,
        ended_at: r.get(13)?,
    })
}

/// Its DevJanitor cards: those of its conversation's runs.
fn with_cards(c: &Connection, mut d: Delegation) -> Result<Delegation, String> {
    if let Some(s) = d.session_id.filter(|_| d.agent == "janitor") {
        let runs: Vec<i64> = c.prepare("SELECT id FROM runs WHERE session_id = ?1 ORDER BY id").map_err(err)?.query_map([s], |r| r.get(0)).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
        for r in runs {
            d.janitor.extend(janitor::cards_of(c, r)?);
        }
    }
    Ok(d)
}

pub fn get(c: &Connection, id: i64) -> Result<Delegation, String> {
    let d = c.query_row(&format!("SELECT {COLS} FROM delegations WHERE id = ?1"), [id], row).optional().map_err(err)?.ok_or("找不到这次委派")?;
    with_cards(c, d)
}

/// The delegations a reply made (its 委派卡).
pub fn of_run(c: &Connection, run: i64) -> Result<Vec<Delegation>, String> {
    let list: Vec<Delegation> = c.prepare(&format!("SELECT {COLS} FROM delegations WHERE run_id = ?1 ORDER BY id")).map_err(err)?.query_map([run], row).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
    list.into_iter().map(|d| with_cards(c, d)).collect()
}

/// Who a background conversation works for (None: not a delegation's).
pub fn agent_of(c: &Connection, session: i64) -> Option<String> {
    c.query_row("SELECT agent FROM delegations WHERE session_id = ?1", [session], |r| r.get(0)).optional().ok().flatten()
}

/// How many are running now (the big pomelo, the status).
pub fn running(c: &Connection) -> i64 {
    c.query_row("SELECT count(*) FROM delegations WHERE state = 'running'", [], |r| r.get(0)).unwrap_or(0)
}

pub fn worker_model(c: &Connection) -> Option<String> {
    pref_get::<Value>(c, WORKER_PREF).ok().flatten().and_then(|v| v["model"].as_str().map(String::from))
}

pub fn set_worker_model(c: &Connection, model: Option<&str>) -> Result<(), String> {
    pref_set(c, WORKER_PREF, &json!({ "model": model }))
}

/// An App quit: what waited or ran is stopped, and not told to 柚子 afterwards.
pub fn recover(c: &Connection) -> Result<(), String> {
    c.execute(&format!("UPDATE delegations SET state = 'stopped', error = '中途退出了 App', progress = '', delivered = coalesce(delivered, 0), ended_at = {NOW} WHERE state IN ('queued', 'running')"), []).map(|_| ()).map_err(err)
}

fn set_progress(c: &Connection, id: i64, progress: &str) -> Result<(), String> {
    c.execute("UPDATE delegations SET progress = ?1 WHERE id = ?2 AND state = 'running'", params![progress, id]).map(|_| ()).map_err(err)
}

/// Adds a line to its log (the same line twice in a row once).
fn log(c: &Connection, id: i64, line: &str) -> Result<(), String> {
    let raw: String = c.query_row("SELECT log FROM delegations WHERE id = ?1", [id], |r| r.get(0)).map_err(err)?;
    let mut lines: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();
    if lines.last().map(String::as_str) == Some(line) {
        return Ok(());
    }
    lines.push(line.to_string());
    let over = lines.len().saturating_sub(LOG_LINES);
    lines.drain(..over);
    c.execute("UPDATE delegations SET log = ?1 WHERE id = ?2", params![serde_json::to_string(&lines).map_err(err)?, id]).map(|_| ()).map_err(err)
}

pub fn log_of(c: &Connection, id: i64) -> Result<Vec<String>, String> {
    let raw: String = c.query_row("SELECT log FROM delegations WHERE id = ?1", [id], |r| r.get(0)).map_err(err)?;
    Ok(serde_json::from_str(&raw).unwrap_or_default())
}

// ---------- the tool ----------

pub const RULES: &str = "【委派】把活交给子代理，不用先问 Elen
- 同时最多 3 个，多的排队
- 只交所需材料，text 放文字，files 放这次问题的附件名
- task 写清任务和结论要求
  - Worker 和 DevJanitor 看得到 task 和交给它们的材料，看不到主对话
- 委派后简单说一声，结论接回主对话时用一两句话告诉 Elen

## 子代理
- Translator 的原文放进 text，Elen 指定的目标语言写进 to，没指定就照 Translator 的设置
- Pub2MD 的附件名放进 files，按自己的设置处理，task 里的额外要求不改变转换设置
  - 结果存在文件夹里，花钱照它的规矩，超了等 Elen 点上传
- DevJanitor 只提议，Elen 确认才做";

pub fn definition() -> Value {
    json!({ "type": "function", "function": {
        "name": TOOL,
        "description": "把活交给后台的子代理\n- translate：翻译\n- pub2md：PDF、Word、图片或 MD / TXT 转 Markdown 并翻译\n- janitor：查磁盘、开发环境、备份\n- worker：只读文件、联网、查柚儿园数据，写出结论",
        "parameters": { "type": "object", "properties": {
            "agent": { "type": "string", "enum": AGENTS.iter().map(|(a, _)| *a).collect::<Vec<_>>(), "description": "交给谁" },
            "task": { "type": "string", "description": "做什么、交什么结果" },
            "text": { "type": "string", "description": "文字材料，要翻译的原文也放这里" },
            "files": { "type": "array", "items": { "type": "string" }, "description": "本问附件名" },
            "to": { "type": "string", "enum": translate::LANGS.iter().map(|l| l.code).collect::<Vec<_>>(), "description": "Translator 译成什么语言，不写照它自己的设置" }
        }, "required": ["agent", "task"] }
    }})
}

#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    pub agent: String,
    pub task: String,
    pub text: String,
    pub files: Vec<Given>,
    pub target: Option<String>,
}

/// The call checked against what the question has (its files).
pub fn parse(arguments: &str, materials: &[skills::files::Material]) -> Result<Asked, String> {
    let a: Value = serde_json::from_str(arguments).map_err(|_| "参数不是 JSON".to_string())?;
    let agent = a["agent"].as_str().unwrap_or("").trim().to_string();
    if !AGENTS.iter().any(|(x, _)| *x == agent) {
        return Err(format!("没有这个子代理：{agent}（能交给 {}）", AGENTS.iter().map(|(x, _)| *x).collect::<Vec<_>>().join("、")));
    }
    let task = a["task"].as_str().unwrap_or("").trim().to_string();
    if task.is_empty() {
        return Err("task 不能是空的：写清要它做什么".into());
    }
    let text = a["text"].as_str().unwrap_or("").trim().to_string();
    let mut files: Vec<Given> = vec![];
    for f in a["files"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::trim).filter(|f| !f.is_empty()) {
        match skills::pick_file(materials, f, |m, w| m.name == w, |m| m.name.as_str()) {
            skills::Picked::One(m) if !files.iter().any(|g| g.artifact == m.artifact) => files.push(Given { artifact: m.artifact, name: m.name.clone() }),
            skills::Picked::One(_) => {}
            skills::Picked::Many(many) => return Err(format!("有 {} 个文件对得上「{f}」，files 写完整的名字：{}", many.len(), many.iter().map(|m| m.name.as_str()).collect::<Vec<_>>().join("、"))),
            _ if materials.is_empty() => return Err(format!("这个问题没有附文件，交不了「{f}」")),
            _ => return Err(format!("没有这个文件：{f}（这个问题附的有：{}）", materials.iter().map(|m| m.name.as_str()).collect::<Vec<_>>().join("、"))),
        }
    }
    let target = a["to"].as_str().map(str::trim).filter(|t| !t.is_empty()).map(String::from);
    if let Some(t) = &target {
        if !translate::LANGS.iter().any(|l| l.code == t) {
            return Err(format!("不认识这个语言：{t}"));
        }
    }
    match agent.as_str() {
        "translate" if text.is_empty() => return Err("Translator 要原文：放进 text（整个文件要翻译交给 pub2md）".into()),
        "pub2md" if files.is_empty() => return Err("Pub2MD 要文件：files 写这个问题附的文件名".into()),
        "pub2md" if files.iter().any(|f| !pub2md::source::takes(&f.name)) => return Err(format!("Pub2MD 只收 PDF、Word、图片和 MD / MMD / TXT：{}", files.iter().filter(|f| !pub2md::source::takes(&f.name)).map(|f| f.name.as_str()).collect::<Vec<_>>().join("、"))),
        _ => {}
    }
    Ok(Asked { agent, task, text, files, target })
}

pub fn add(c: &Connection, run: Option<i64>, a: &Asked) -> Result<i64, String> {
    c.execute(
        "INSERT INTO delegations (run_id, agent, task, text, files, target) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![run, a.agent, a.task, a.text, serde_json::to_string(&a.files).map_err(err)?, a.target],
    )
    .map_err(err)?;
    Ok(c.last_insert_rowid())
}

/// Only the main conversation delegates (the conclusion joins it); a reply anywhere else is refused (tools::offer
/// doesn't offer it there either).
fn from_main(c: &Connection, run: i64) -> Result<(), String> {
    let session: i64 = c.query_row("SELECT session_id FROM runs WHERE id = ?1", [run], |r| r.get(0)).map_err(err)?;
    if talk::kind(c, session)? == talk::MAIN {
        Ok(())
    } else {
        Err("委派只在主对话里用".into())
    }
}

/// The tool: saved (waiting), then started when there's room.
pub fn start(app: &AppHandle, run: i64, arguments: &str, materials: &[skills::files::Material]) -> Answer {
    let failed = |text: String| Answer::failed("委派 · 没交出去", format!("没交出去：{text}"));
    let asked = match parse(arguments, materials) {
        Ok(a) => a,
        Err(e) => return failed(e),
    };
    let st = app.state::<AppState>();
    let added = st.youzi.with_db(|c| {
        from_main(c, run)?;
        let id = add(c, Some(run), &asked)?;
        Ok((id, running(c) >= MAX_RUNNING))
    });
    let (id, waits) = match added {
        Ok(x) => x,
        Err(e) => return failed(e),
    };
    pump(app);
    changed(app);
    let who = name_of(&asked.agent);
    let wait = if waits { format!("已经有 {MAX_RUNNING} 个在做，它先排队。") } else { String::new() };
    Answer {
        module: None,
        label: format!("委派给 {who}"),
        state: "ok",
        text: format!("交给 {who} 了（委派 {id}）。{wait}它在后台做，结论回来会接在这个对话里，到时再告诉 Elen。现在简单说一句交出去了就行，别等它。"),
        records: vec![],
    }
}

// ---------- running ----------

/// What a running delegation holds (to stop it).
#[derive(Default)]
struct Hold {
    task: Option<tauri::async_runtime::JoinHandle<()>>,
    /// Its conversation's run (Worker, DevJanitor).
    run: Option<i64>,
    /// What a translation wrote so far.
    out: Arc<Mutex<String>>,
    /// Pub2MD's document.
    doc: Option<pub2md::Waiting>,
}

#[derive(Default)]
pub struct Live {
    held: Mutex<HashMap<i64, Hold>>,
}

impl Live {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<i64, Hold>> {
        self.held.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn changed(app: &AppHandle) {
    let _ = app.emit(EVENT, ());
    app.state::<AppState>().youzi.changed();
}

/// Starts waiting ones while fewer than `MAX_RUNNING` run.
pub fn pump(app: &AppHandle) {
    let st = app.state::<AppState>();
    loop {
        let claimed: Option<i64> = st
            .youzi
            .with_db(|c| {
                c.query_row(
                    &format!(
                        "UPDATE delegations SET state = 'running', started_at = {NOW}, progress = '开始了' \
                         WHERE id = (SELECT id FROM delegations WHERE state = 'queued' ORDER BY id LIMIT 1) \
                           AND (SELECT count(*) FROM delegations WHERE state = 'running') < ?1 RETURNING id"
                    ),
                    [MAX_RUNNING],
                    |r| r.get(0),
                )
                .optional()
                .map_err(err)
            })
            .ok()
            .flatten();
        let Some(id) = claimed else { return };
        st.youzi.delegations.lock().insert(id, Hold::default());
        let app2 = app.clone();
        let task = tauri::async_runtime::spawn(async move { run(app2, id).await });
        if let Some(h) = st.youzi.delegations.lock().get_mut(&id) {
            h.task = Some(task);
        }
        changed(app);
    }
}

async fn run(app: AppHandle, id: i64) {
    let st = app.state::<AppState>();
    let d = match st.youzi.with_db(|c| get(c, id)) {
        Ok(d) => d,
        Err(e) => return finish(&app, id, "failed", String::new(), Some(e)),
    };
    let _ = st.youzi.with_db(|c| log(c, id, &format!("交给 {}：{}", d.name, d.task)));
    match d.agent.as_str() {
        "translate" => run_translate(&app, &d).await,
        "pub2md" => run_pub2md(&app, &d).await,
        _ => run_talk(&app, &d).await,
    }
}

/// The run's end as a delegation's: completed → done; cancelled, interrupted → stopped.
fn state_of(run_state: &str) -> &'static str {
    match run_state {
        "completed" => "done",
        "failed" => "failed",
        _ => "stopped",
    }
}

/// What Worker / DevJanitor is asked (the task, then the materials).
pub fn prompt_of(d: &Delegation) -> String {
    let mut p = d.task.clone();
    if !d.text.is_empty() {
        p.push_str(&format!("\n\n【材料】\n{}", d.text));
    }
    if !d.files.is_empty() {
        p.push_str(&format!("\n\n（交给你的文件：{}）", d.files.join("、")));
    }
    p
}

/// Worker and DevJanitor: a background conversation of its own.
async fn run_talk(app: &AppHandle, d: &Delegation) {
    let st = app.state::<AppState>();
    let id = d.id;
    let route = if d.agent == "janitor" {
        janitor::route(app, 0).await
    } else {
        let model = st.youzi.with_db(|c| Ok(worker_model(c))).ok().flatten();
        schedule::route(&st.youzi, model.as_deref())
    };
    let route = match route {
        Ok(r) => r,
        Err(e) => return finish(app, id, "failed", String::new(), Some(e)),
    };
    let files: Vec<(i64, String)> = st.youzi.with_db(|c| Ok(c.query_row("SELECT files FROM delegations WHERE id = ?1", [id], |r| r.get::<_, String>(0)).map_err(err)?)).ok().and_then(|f| serde_json::from_str::<Vec<Given>>(&f).ok()).unwrap_or_default().into_iter().map(|g| (g.artifact, g.name)).collect();
    let begun = st.youzi.with_db(|c| {
        let tx = Tx::begin(c)?;
        let title: String = d.task.chars().take(30).collect();
        tx.execute("INSERT INTO sessions (title, title_source, kind) VALUES (?1, 'user', 'work')", [&title]).map_err(err)?;
        let session = tx.last_insert_rowid();
        tx.execute("UPDATE delegations SET session_id = ?1 WHERE id = ?2", [session, id]).map_err(err)?;
        let b = chat::begin_run_in(&tx, session, &[prompt_of(d)], &route.model, &route.name, &Extras { attachments: files.iter().map(|f| f.0).collect(), ..Default::default() })?;
        tx.commit()?;
        Ok(b)
    });
    let mut b = match begun {
        Ok(b) => b,
        Err(e) => return finish(app, id, "failed", String::new(), Some(e)),
    };
    super::reading::rename(&mut b.request.sources, &files);
    // Worker reads, and nobody is there to ask; DevJanitor proposes its cards
    b.request.read_only = d.agent == "worker";
    let run_id = b.run_id;
    if let Some(h) = st.youzi.delegations.lock().get_mut(&id) {
        h.run = Some(run_id);
    }
    let _ = st.youzi.with_db(|c| log(c, id, &format!("用 {}", route.name)));
    chat::start(app, b, route, Channel::new(|_| Ok(())));
    let mut seen = 0usize;
    while st.youzi.runs.holds(run_id) {
        tokio::time::sleep(Duration::from_millis(600)).await;
        let _ = st.youzi.with_db(|c| {
            let looked = super::data::lookups_of(c, run_id)?;
            for q in looked.iter().skip(seen) {
                log(c, id, &format!("查了 · {}", q.label))?;
            }
            seen = seen.max(looked.len());
            let wrote: i64 = c.query_row("SELECT length(content) FROM messages WHERE run_id = ?1 AND role = 'assistant' ORDER BY id DESC LIMIT 1", [run_id], |r| r.get::<_, Option<i64>>(0)).optional().map_err(err)?.flatten().unwrap_or(0);
            let line = if wrote > 0 { "在写结论".to_string() } else if looked.is_empty() { "在想".to_string() } else { format!("查了 {} 次", looked.len()) };
            set_progress(c, id, &line)
        });
        changed(app);
    }
    let ended = st.youzi.with_db(|c| {
        let (state, error): (String, Option<String>) = c.query_row("SELECT state, error FROM runs WHERE id = ?1", [run_id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?;
        let content: String = c.query_row("SELECT content FROM messages WHERE run_id = ?1 AND role = 'assistant' ORDER BY id DESC LIMIT 1", [run_id], |r| r.get(0)).optional().map_err(err)?.unwrap_or_default();
        Ok((state, error, content))
    });
    match ended {
        Ok((state, error, content)) => finish(app, id, state_of(&state), content, error),
        Err(e) => finish(app, id, "failed", String::new(), Some(e)),
    }
}

/// Translator: the text with its own settings (and preset); `target` overrides where it goes.
async fn run_translate(app: &AppHandle, d: &Delegation) {
    let st = app.state::<AppState>();
    let id = d.id;
    let (mut settings, head) = st.youzi.with_db(|c| Ok((translate::load(c).settings, translate::part(c)))).unwrap_or_else(|_| (Default::default(), translate::SYSTEM.into()));
    if let Some(t) = &d.target {
        settings.target = t.clone();
    }
    let route = match schedule::route(&st.youzi, settings.model.as_deref()) {
        Ok(r) => r,
        Err(e) => return finish(app, id, "failed", String::new(), Some(e)),
    };
    let out = st.youzi.delegations.lock().get(&id).map(|h| h.out.clone()).unwrap_or_default();
    let _ = st.youzi.with_db(|c| log(c, id, &format!("用 {}", route.name)));
    let mut last = Instant::now();
    let result = translate::translate_with(&route, &head, &settings, &d.text, |u| match u {
        translate::Update::Status(s) => {
            let _ = st.youzi.with_db(|c| {
                log(c, id, &s)?;
                set_progress(c, id, &s)
            });
            changed(app);
        }
        translate::Update::Content(t) => {
            out.lock().unwrap_or_else(|e| e.into_inner()).push_str(&t);
            if last.elapsed() > Duration::from_secs(1) {
                last = Instant::now();
                let now = out.lock().unwrap_or_else(|e| e.into_inner()).clone();
                let _ = st.youzi.with_db(|c| c.execute("UPDATE delegations SET output = ?1 WHERE id = ?2", params![now, id]).map(|_| ()).map_err(err));
            }
        }
    })
    .await;
    let text = out.lock().unwrap_or_else(|e| e.into_inner()).clone();
    match result {
        Ok(()) => finish(app, id, "done", text, None),
        Err(e) => finish(app, id, "failed", text, Some(e)),
    }
}

/// The marker progress of a Pub2MD document stopped before its upload.
const CONFIRM: &str = "等你点上传";

/// Pub2MD: the files (copied under their own names) into its queue; watched until the document ends.
async fn run_pub2md(app: &AppHandle, d: &Delegation) {
    let st = app.state::<AppState>();
    let id = d.id;
    let given: Vec<Given> = st.youzi.with_db(|c| Ok(c.query_row("SELECT files FROM delegations WHERE id = ?1", [id], |r| r.get::<_, String>(0)).map_err(err)?)).ok().and_then(|f| serde_json::from_str(&f).ok()).unwrap_or_default();
    let dir = std::env::temp_dir().join("pomelo-delegate").join(id.to_string());
    let copied = (|| -> Result<Vec<PathBuf>, String> {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let files_dir = st.youzi.files_dir().to_path_buf();
        given
            .iter()
            .map(|g| {
                let from = st.youzi.with_db(|c| super::files::path_of(c, &files_dir, g.artifact))?;
                let to = dir.join(&g.name);
                std::fs::copy(&from, &to).map_err(|e| format!("复制「{}」没成：{e}", g.name))?;
                Ok(to)
            })
            .collect()
    })();
    let docs = match copied.and_then(|paths| pub2md::enqueue(app, paths)) {
        Ok(d) => d,
        Err(e) => return finish(app, id, "failed", String::new(), Some(e)),
    };
    let Some(doc) = docs.into_iter().next() else { return finish(app, id, "failed", String::new(), Some("没有能处理的文件".into())) };
    if let Some(h) = st.youzi.delegations.lock().get_mut(&id) {
        h.doc = Some(doc.clone());
    }
    let mut folder: Option<String> = None;
    let mut last_step = String::new();
    loop {
        tokio::time::sleep(Duration::from_millis(800)).await;
        let w = pub2md::watch(&st, &doc, folder.as_deref());
        let line = match w {
            pub2md::Watch::Queued => "排队（Pub2MD 一次做一份）".to_string(),
            pub2md::Watch::Running { folder: f, step, done, chunks } => {
                if folder.is_none() && !f.is_empty() {
                    let _ = st.youzi.with_db(|c| c.execute("UPDATE delegations SET folder = ?1 WHERE id = ?2", params![f, id]).map(|_| ()).map_err(err));
                    if let Some(h) = st.youzi.delegations.lock().get_mut(&id) {
                        h.doc = Some(pub2md::Waiting::Resume(PathBuf::from(&f)));
                    }
                    folder = Some(f);
                }
                if chunks > 0 { format!("{step} {done}/{chunks}") } else { step }
            }
            pub2md::Watch::Ended(r) if r.state == "confirm" => {
                if let Some(h) = st.youzi.delegations.lock().get_mut(&id) {
                    h.doc = Some(pub2md::Waiting::Resume(PathBuf::from(&r.folder)));
                }
                CONFIRM.to_string()
            }
            pub2md::Watch::Ended(r) => {
                let state = match r.state.as_str() {
                    "done" => "done",
                    "failed" => "failed",
                    _ => "stopped",
                };
                let output = if r.outputs.is_empty() { format!("文件夹：{}", r.folder) } else { format!("文件夹：{}\n结果：{}", r.folder, r.outputs.join("、")) };
                return finish(app, id, state, output, r.message);
            }
            pub2md::Watch::Gone => return finish(app, id, "stopped", String::new(), Some("Pub2MD 那边没有这份文档了".into())),
        };
        if line != last_step {
            let _ = st.youzi.with_db(|c| {
                log(c, id, &line)?;
                set_progress(c, id, &line)
            });
            last_step = line;
            changed(app);
        }
    }
}

/// Saves how it ended (once), frees its place, starts the next and tells the main conversation.
fn finish(app: &AppHandle, id: i64, state: &str, output: String, error: Option<String>) {
    let st = app.state::<AppState>();
    let ended = st.youzi.with_db(|c| {
        let n = c
            .execute(&format!("UPDATE delegations SET state = ?1, output = ?2, error = ?3, progress = '', ended_at = {NOW} WHERE id = ?4 AND state IN ('queued', 'running')"), params![state, output, error, id])
            .map_err(err)?;
        if n > 0 {
            let line = match state {
                "done" => "做完了".to_string(),
                "stopped" => "停了".to_string(),
                _ => format!("没做成：{}", error.as_deref().unwrap_or("")),
            };
            log(c, id, &line)?;
        }
        Ok(n > 0)
    });
    st.youzi.delegations.lock().remove(&id);
    // Pub2MD's copies stay unless it finished: 继续 on its page reads them.
    if state == "done" {
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join("pomelo-delegate").join(id.to_string()));
    }
    if ended.unwrap_or(false) {
        changed(app);
        deliver(app);
    }
    pump(app);
}

/// 停止: a waiting one at once; a running one through what it runs.
pub fn stop(app: &AppHandle, id: i64) -> Result<(), String> {
    let st = app.state::<AppState>();
    let state: String = st.youzi.with_db(|c| c.query_row("SELECT state FROM delegations WHERE id = ?1", [id], |r| r.get(0)).optional().map_err(err))?.ok_or("找不到这次委派")?;
    match state.as_str() {
        "queued" => finish(app, id, "stopped", String::new(), None),
        "running" => {
            let (agent, run, doc, out) = {
                let held = st.youzi.delegations.lock();
                let h = held.get(&id);
                (st.youzi.with_db(|c| Ok(c.query_row("SELECT agent FROM delegations WHERE id = ?1", [id], |r| r.get::<_, String>(0)).map_err(err)?))?, h.and_then(|h| h.run), h.and_then(|h| h.doc.clone()), h.map(|h| h.out.clone()))
            };
            match agent.as_str() {
                // the conversation's run ends; its loop finishes the delegation
                "worker" | "janitor" => match run {
                    Some(r) => chat::youzi_stop(app.clone(), r)?,
                    None => {
                        abort(&st, id);
                        finish(app, id, "stopped", String::new(), None);
                    }
                },
                "translate" => {
                    abort(&st, id);
                    let text = out.map(|o| o.lock().unwrap_or_else(|e| e.into_inner()).clone()).unwrap_or_default();
                    finish(app, id, "stopped", text, None);
                }
                _ => {
                    abort(&st, id);
                    if let Some(doc) = doc {
                        pub2md::stop_doc(app, &doc);
                    }
                    finish(app, id, "stopped", String::new(), None);
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn abort(st: &State<AppState>, id: i64) {
    if let Some(t) = st.youzi.delegations.lock().get_mut(&id).and_then(|h| h.task.take()) {
        t.abort();
    }
}

// ---------- back in the main conversation ----------

/// What joins the main conversation for an ended delegation.
pub fn back_text(d: &Delegation) -> String {
    let cut = |t: &str| {
        let t = t.trim();
        if t.chars().count() > SHOWN {
            format!("{}……（后面还有，全文在委派卡上）", t.chars().take(SHOWN).collect::<String>())
        } else {
            t.to_string()
        }
    };
    let head = format!("委派的事：{}", d.task);
    let body = match d.state.as_str() {
        "done" if d.output.trim().is_empty() => "做完了，没写结论。".to_string(),
        "done" => cut(&d.output),
        "stopped" if d.output.trim().is_empty() => "停了，什么都还没写。".to_string(),
        "stopped" => format!("停了。停之前写到：\n{}", cut(&d.output)),
        _ => format!("没做成：{}", d.error.as_deref().unwrap_or("不知道为什么")),
    };
    format!("{head}\n\n{body}")
}

pub fn tag_of(d: &Delegation) -> String {
    format!("委派 · {}", d.name)
}

/// The oldest ended delegation not told yet joins the main conversation and 柚子 answers it — when the main conversation
/// is free and its own queue is empty (one at a time: the next after that reply, talk.rs `after_reply`).
pub fn deliver(app: &AppHandle) {
    let st = app.state::<AppState>();
    let Ok(main) = st.youzi.with_db(|c| talk::main_id(c)) else { return };
    if st.youzi.runs.busy_in(main) {
        return;
    }
    let Ok(route) = st.youzi.target() else { return };
    let begun = st.youzi.with_db(|c| {
        if st.youzi.runs.busy_in(main) || !talk::queue(c, main)?.is_empty() {
            return Ok(None);
        }
        let Some(id) = c.query_row("SELECT id FROM delegations WHERE delivered IS NULL AND state IN ('done', 'stopped', 'failed') ORDER BY ended_at, id LIMIT 1", [], |r| r.get::<_, i64>(0)).optional().map_err(err)? else { return Ok(None) };
        let d = get(c, id)?;
        let tx = Tx::begin(c)?;
        let b = chat::begin_run_in(&tx, main, &[back_text(&d)], &route.model, &route.name, &Extras { tag: Some(tag_of(&d)), window: Some(route.window), ..Default::default() })?;
        tx.execute("UPDATE delegations SET delivered = ?1 WHERE id = ?2", [b.user_id, id]).map_err(err)?;
        tx.commit()?;
        Ok(Some((b, d)))
    });
    if let Ok(Some((mut b, d))) = begun {
        b.request.prompt = format!("【{}】\n{}\n\n{BACK_RULE}", tag_of(&d), b.request.prompt);
        chat::start(app, b, route, Channel::new(|_| Ok(())));
        changed(app);
    }
}

// ---------- mock model (dev builds, tests; mockIpc.ts mirrors it) ----------

/// The text in 「…」 / “…” of a question.
fn quoted(q: &str) -> Option<String> {
    for (open, close) in [('「', '」'), ('“', '”'), ('"', '"')] {
        if let Some(rest) = q.split_once(open).map(|x| x.1) {
            if let Some((t, _)) = rest.split_once(close) {
                if !t.trim().is_empty() {
                    return Some(t.trim().to_string());
                }
            }
        }
    }
    None
}

/// The mock model's 委派: only when the question says 委派 / 交给 / 后台; a translation of the quoted text, a disk look,
/// a Worker task, each its own call.
pub fn mock_calls(q: &str) -> Vec<Value> {
    if !["委派", "交给", "后台"].iter().any(|w| q.contains(w)) {
        return vec![];
    }
    let mut out = vec![];
    if q.contains('翻') || q.contains('译') {
        if let Some(text) = quoted(q) {
            let to = if q.contains("英") { Some("en") } else if q.contains("日") { Some("ja") } else { None };
            let mut a = json!({ "agent": "translate", "task": "翻译这段文字", "text": text });
            if let Some(t) = to {
                a["to"] = json!(t);
            }
            out.push(a);
        }
    }
    if ["磁盘", "硬盘", "清理", "空间"].iter().any(|w| q.contains(w)) {
        out.push(json!({ "agent": "janitor", "task": "看看这台 Mac 的磁盘：哪些占地方、哪些能清，能清的提议出来" }));
    }
    if q.contains("Worker") || q.contains("查一查") {
        out.push(json!({ "agent": "worker", "task": q.split_once('：').map_or(q, |x| x.1).trim() }));
    }
    out
}

/// Worker's mock conclusion.
pub fn mock_worker(task: &str) -> String {
    let t: String = task.lines().next().unwrap_or("").chars().take(40).collect();
    format!("这是开发版的**模拟结论**（Worker）：

- 交代的事：{t}
- 结果：查过了，没发现要担心的。
- 依据：模拟的数据。")
}

/// 柚子's mock line after a conclusion came back.
pub fn mock_back(last: &str) -> String {
    let who = last.split_once("【委派 · ").and_then(|x| x.1.split_once('】')).map_or("子代理", |x| x.0);
    let stopped = last.contains("\n\n停了") || last.contains("没做成");
    if stopped {
        format!("{who} 那边停了，没做完。要的话我再交一次。")
    } else {
        format!("{who} 做完了，结论在上面那张委派卡上，要我接着做什么吗？")
    }
}

// ---------- commands ----------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Process {
    pub delegation: Delegation,
    pub log: Vec<String>,
    /// Its conversation (Worker, DevJanitor).
    pub messages: Vec<chat::Message>,
}

#[tauri::command]
pub fn youzi_delegation(state: State<AppState>, id: i64) -> Result<Delegation, String> {
    state.youzi.with_db(|c| get(c, id))
}

#[tauri::command]
pub fn youzi_delegation_process(state: State<AppState>, id: i64) -> Result<Process, String> {
    state.youzi.with_db(|c| {
        let d = get(c, id)?;
        let messages = match d.session_id {
            Some(s) => chat::path(c, s)?,
            None => vec![],
        };
        Ok(Process { log: log_of(c, id)?, messages, delegation: d })
    })
}

#[tauri::command]
pub fn youzi_delegation_stop(app: AppHandle, id: i64) -> Result<(), String> {
    stop(&app, id)
}

/// Pub2MD's 「上传」 for a delegated document its spend rule stopped.
#[tauri::command]
pub fn youzi_delegation_upload(app: AppHandle, id: i64) -> Result<(), String> {
    let folder: Option<String> = app.state::<AppState>().youzi.with_db(|c| c.query_row("SELECT folder FROM delegations WHERE id = ?1 AND state = 'running'", [id], |r| r.get(0)).optional().map_err(err).map(Option::flatten))?;
    let folder = folder.ok_or("这份文档现在不用上传")?;
    pub2md::youzi_pub2md_resume(app, folder, Some(true)).map(|_| ())
}

#[tauri::command]
pub fn youzi_worker_profile(state: State<AppState>, model: Option<String>) -> Result<(), String> {
    let model = model.filter(|m| !m.is_empty());
    schedule::check_model(&state.youzi, &model)?;
    state.youzi.with_db(|c| set_worker_model(c, model.as_deref()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youzi::store::tests::memory_db;

    fn mats() -> Vec<skills::files::Material> {
        vec![skills::files::Material { artifact: 7, name: "论文.pdf".into() }, skills::files::Material { artifact: 8, name: "notes.txt".into() }]
    }

    #[test]
    fn calls_are_checked_against_the_question() {
        let a = parse(r#"{"agent":"translate","task":"译成英文","text":"你好","to":"en"}"#, &[]).unwrap();
        assert_eq!((a.agent.as_str(), a.target.as_deref()), ("translate", Some("en")));
        assert!(parse(r#"{"agent":"translate","task":"译"}"#, &[]).unwrap_err().contains("原文"));
        assert!(parse(r#"{"agent":"seeker","task":"x"}"#, &[]).unwrap_err().contains("没有这个子代理"));
        assert!(parse(r#"{"agent":"worker","task":" "}"#, &[]).is_err());
        let p = parse(r#"{"agent":"pub2md","task":"转","files":["论文"]}"#, &mats()).unwrap();
        assert_eq!(p.files, vec![Given { artifact: 7, name: "论文.pdf".into() }]);
        assert!(parse(r#"{"agent":"pub2md","task":"转","files":["别的.pdf"]}"#, &mats()).unwrap_err().contains("论文.pdf"));
        assert!(parse(r#"{"agent":"pub2md","task":"转"}"#, &mats()).unwrap_err().contains("要文件"));
        assert!(parse(r#"{"agent":"translate","task":"x","text":"y","to":"xx"}"#, &[]).is_err());
    }

    #[test]
    fn at_most_three_run_and_an_app_quit_stops_the_rest() {
        let c = memory_db();
        let a = Asked { agent: "worker".into(), task: "查".into(), text: String::new(), files: vec![], target: None };
        let ids: Vec<i64> = (0..4).map(|_| add(&c, None, &a).unwrap()).collect();
        // the same claim pump makes
        let claim = |c: &Connection| -> Option<i64> {
            c.query_row(
                "UPDATE delegations SET state = 'running' WHERE id = (SELECT id FROM delegations WHERE state = 'queued' ORDER BY id LIMIT 1) AND (SELECT count(*) FROM delegations WHERE state = 'running') < ?1 RETURNING id",
                [MAX_RUNNING],
                |r| r.get(0),
            )
            .optional()
            .unwrap()
        };
        assert_eq!([claim(&c), claim(&c), claim(&c), claim(&c)], [Some(ids[0]), Some(ids[1]), Some(ids[2]), None]);
        assert_eq!(running(&c), 3);
        assert_eq!(get(&c, ids[3]).unwrap().state, "queued");
        recover(&c).unwrap();
        let d = get(&c, ids[3]).unwrap();
        assert_eq!((d.state.as_str(), d.error.as_deref()), ("stopped", Some("中途退出了 App")));
        let delivered: Option<i64> = c.query_row("SELECT delivered FROM delegations WHERE id = ?1", [ids[0]], |r| r.get(0)).unwrap();
        assert_eq!(delivered, Some(0));
    }

    #[test]
    fn what_joins_the_main_conversation() {
        let c = memory_db();
        let id = add(&c, None, &Asked { agent: "translate".into(), task: "译成英文".into(), text: "你好".into(), files: vec![], target: None }).unwrap();
        let mut d = get(&c, id).unwrap();
        d.state = "done".into();
        d.output = "Hello".into();
        assert_eq!(tag_of(&d), "委派 · Translator");
        assert_eq!(back_text(&d), "委派的事：译成英文\n\nHello");
        d.state = "stopped".into();
        d.output = String::new();
        assert!(back_text(&d).contains("停了"));
        d.output = "x".repeat(SHOWN + 10);
        assert!(back_text(&d).contains("全文在委派卡上"));
    }

    #[test]
    fn only_the_main_conversation_delegates() {
        let c = memory_db();
        let main = chat::begin_run(&c, Some(talk::main_id(&c).unwrap()), "q", "mock", "M").unwrap();
        assert!(from_main(&c, main.run_id).is_ok());
        let temp = chat::begin_run(&c, Some(talk::open_temp(&c, "side").unwrap()), "q", "mock", "M").unwrap();
        let other = chat::begin_run(&c, None, "q", "mock", "M").unwrap();
        for run in [temp.run_id, other.run_id] {
            assert_eq!(from_main(&c, run).unwrap_err(), "委派只在主对话里用");
        }
    }

    #[test]
    fn worker_keeps_its_own_preset() {
        let c = memory_db();
        assert_eq!(worker_model(&c), None);
        set_worker_model(&c, Some("profile:3")).unwrap();
        assert_eq!(worker_model(&c).as_deref(), Some("profile:3"));
        set_worker_model(&c, None).unwrap();
        assert_eq!(worker_model(&c), None);
    }
}
