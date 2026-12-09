//! 「自己做」 tools (2.0 P2): 柚子 changes only its own things or the window, without a card. Each one
//! done shows as a 「做了」 line under the reply (a `run_queries` row with state `done`: icon, a few words, the place to
//! open); data changes are one `with_youzi_undo` step each, so ⌘Z takes them back.
//! - 定时任务: list (只读), add, edit (on / off too), delete: schedule.rs's own checks; a preset by its name (none =
//!   柚子现在选的). Not while a schedule runs (delete), as the 定时 page.
//! - 打开页面: a module, one of its pages, or a record found by ⌘K's search (search::search, that module's first hit);
//!   钱来钱往's 收支 of a month. The window opens it (`youzi-open`, the page's `useOpenRequest`). 芝麻开门 never; hidden
//!   modules not. For a cloud model a record of a module it may not read opens without its title in the answer.

use super::data::{self, Access, Answer, Rec};
use super::profiles;
use super::schedule::{self, ScheduleInput};
use crate::modules::common;
use crate::AppState;
use rusqlite::Connection;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};

pub const SCHEDULES: &str = "pomelo_schedules";
pub const SCHEDULE_ADD: &str = "pomelo_schedule_add";
pub const SCHEDULE_EDIT: &str = "pomelo_schedule_edit";
pub const SCHEDULE_DELETE: &str = "pomelo_schedule_delete";
pub const OPEN: &str = "pomelo_open";
/// The window's event: `{ path, hit }`.
pub const EVENT: &str = "youzi-open";
/// A done tool's answer state (the 「做了」 line).
pub const DONE: &str = "done";

fn failed(label: &str, text: String) -> Answer {
    Answer { module: None, label: label.into(), state: "failed", text, records: vec![] }
}

fn done(label: String, text: String, rec: Rec) -> Answer {
    Answer { module: Some(rec.module.clone()), label, state: DONE, text, records: vec![rec] }
}

// ---------- 定时任务 ----------

fn when_props() -> Value {
    json!({
        "every": { "type": "string", "enum": ["day", "week", "month", "year"], "description": "多久一次：day 每天，week 每周，month 每月，year 每年" },
        "day": { "type": "integer", "description": "week：星期几，1 是周一，7 是周日；month / year：几号" },
        "month": { "type": "integer", "description": "year：几月" },
        "at": { "type": "string", "description": "几点，24 小时制 HH:MM，如 20:00" },
    })
}

pub fn definition(tool: &str) -> Option<Value> {
    let (description, mut props, required): (&str, Value, Vec<&str>) = match tool {
        SCHEDULES => ("列出定时任务：编号、名称、什么时候、开着没有、预设、提示词。改、开关、删之前先列出来认编号。", json!({}), vec![]),
        SCHEDULE_ADD => (
            "新建一个定时任务：到点时柚子照提示词自己跑一次（结果在「定时」里，今日简报照旧）。名称、什么时候（多久一次和几点）、提示词都要有：我没说的不要编，先问我。建好会在回复下面冒一行，我能撤销。",
            json!({
                "name": { "type": "string", "description": "名称，30 字以内，如「下周计划」" },
                "prompt": { "type": "string", "description": "到点时要做的事，写成对柚子说的话，如「提醒我做下周计划：列出下周的待办和日子」" },
                "profile": { "type": "string", "description": "用哪个模型预设（手册「预设」里的名字）；我没说不写，跟柚子现在选的" },
                "into": { "type": "string", "description": "结果写进哪个子对话（它的名字）；我没说不写，接在主对话后面" },
            }),
            vec!["name", "every", "at", "prompt"],
        ),
        SCHEDULE_EDIT => (
            "改一个定时任务（只写要改的）：名称、什么时候、提示词、预设、结果写进哪，或者打开、关掉。编号用 pomelo_schedules 查。",
            json!({
                "id": { "type": "integer", "description": "定时任务的编号" },
                "name": { "type": "string", "description": "新名称" },
                "prompt": { "type": "string", "description": "新提示词" },
                "profile": { "type": "string", "description": "新预设的名字；写「柚子现在选的」就不再指定" },
                "into": { "type": "string", "description": "结果改写进哪个子对话（它的名字）；写「主对话」就接回主对话后面" },
                "enabled": { "type": "boolean", "description": "true 打开，false 关掉" },
            }),
            vec!["id"],
        ),
        SCHEDULE_DELETE => ("删掉一个定时任务（它跑出来的对话留着）。我明确要删时才用。", json!({ "id": { "type": "integer", "description": "定时任务的编号" } }), vec!["id"]),
        _ => return None,
    };
    if tool == SCHEDULE_ADD || tool == SCHEDULE_EDIT {
        if let (Some(p), Value::Object(w)) = (props.as_object_mut(), when_props()) {
            p.extend(w);
        }
    }
    Some(json!({ "type": "function", "function": { "name": tool, "description": description, "parameters": { "type": "object", "properties": props, "required": required } } }))
}

fn profile_text(c: &Connection, model: &Option<String>) -> String {
    let names = profiles::list(c).unwrap_or_default();
    model.as_deref().and_then(|m| names.iter().find(|p| p.code() == m)).map_or("柚子现在选的".into(), |p| p.name.clone())
}

/// A 子对话 named by the model (None = the main conversation). Private ones aren't named back when it isn't found.
fn side_of(c: &Connection, name: &str) -> Result<Option<i64>, String> {
    let name = name.trim();
    if name.is_empty() || name == "主对话" {
        return Ok(None);
    }
    let sides = super::library::list(c)?;
    let n = common::norm(name);
    sides.iter().find(|s| s.title == name).or_else(|| sides.iter().find(|s| common::norm(&s.title) == n)).map(|s| Some(s.id)).ok_or_else(|| {
        let names: Vec<&str> = sides.iter().filter(|s| !s.private).map(|s| s.title.as_str()).collect();
        if names.is_empty() { format!("没有叫「{name}」的子对话，现在一个子对话也没有") } else { format!("没有叫「{name}」的子对话，现有：{}", names.join("、")) }
    })
}

/// A preset named by the model: its code (None = 柚子现在选的).
fn profile_of(c: &Connection, name: &str) -> Result<Option<String>, String> {
    let name = name.trim();
    if name.is_empty() || name.contains("现在选的") {
        return Ok(None);
    }
    let list = profiles::list(c)?;
    let n = common::norm(name);
    list.iter().find(|p| common::norm(&p.name) == n).map(|p| Some(p.code())).ok_or_else(|| format!("没有叫「{name}」的预设，现有：{}", list.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join("、")))
}

fn listed(c: &Connection) -> Result<String, String> {
    let all = schedule::list(c, &schedule::now(c)?)?;
    if all.is_empty() {
        return Ok("还没有定时任务。".into());
    }
    let lines: Vec<String> = all
        .iter()
        .map(|s| {
            let prompt: String = if s.flow.is_some() { "（年度总结，按固定的流程写）".into() } else { s.prompt.chars().take(60).collect() };
            // a private 子对话 is not 柚子's to know: not by its name
            let private = s.target.is_some_and(|t| c.query_row("SELECT private FROM sessions WHERE id = ?1", [t], |r| r.get::<_, bool>(0)).unwrap_or(true));
            let into = match s.target_name.as_deref() {
                _ if private => "一个私密的子对话".to_string(),
                Some(n) => format!("子对话「{n}」"),
                None => "主对话".to_string(),
            };
            format!("- 编号 {} · {} · {} · {} · 预设 {} · 写进{into} · {prompt}", s.id, s.name, s.rule.text(), if s.enabled { "开着" } else { "关着" }, profile_text(c, &s.model))
        })
        .collect();
    Ok(format!("定时任务 {} 个：\n{}", all.len(), lines.join("\n")))
}

fn rec(id: i64, title: &str) -> Rec {
    Rec { module: "youzi".into(), kind: "schedule".into(), id, title: title.into(), parent: None, day: None }
}

fn int(a: &Value, k: &str) -> Option<i64> {
    a[k].as_i64().or_else(|| a[k].as_str().and_then(|s| s.trim().parse().ok()))
}

fn text(a: &Value, k: &str) -> Option<String> {
    a[k].as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

/// The rule parts the call gives, over `base`.
fn with_when(mut i: ScheduleInput, a: &Value) -> ScheduleInput {
    if let Some(e) = text(a, "every") {
        if e != i.every {
            (i.day, i.month) = (None, None);
        }
        i.every = e;
    }
    if let Some(d) = int(a, "day") {
        i.day = Some(d);
    }
    if let Some(m) = int(a, "month") {
        i.month = Some(m);
    }
    if let Some(t) = text(a, "at") {
        i.at = t;
    }
    i
}

/// Runs a 定时任务 tool (list reads; the others are one undoable step each).
pub fn run_schedule(st: &AppState, tool: &str, arguments: &str) -> Answer {
    let a: Value = serde_json::from_str(arguments).unwrap_or_default();
    match tool {
        SCHEDULES => st.youzi.with_db(|c| listed(c)).map_or_else(|e| failed("定时任务 · 没列出来", e), |text| Answer { module: Some("youzi".into()), label: "定时任务".into(), state: "ok", text, records: vec![] }),
        SCHEDULE_ADD => {
            let base = ScheduleInput { name: text(&a, "name").unwrap_or_default(), prompt: text(&a, "prompt").unwrap_or_default(), ..Default::default() };
            let input = with_when(base, &a);
            let made = st.with_youzi_undo("柚子：新建定时任务", |c| {
                let model = profile_of(c, &text(&a, "profile").unwrap_or_default())?;
                let target = side_of(c, &text(&a, "into").unwrap_or_default())?;
                let i = ScheduleInput { model, target, ..input.clone() };
                let id = schedule::create(c, &i)?;
                Ok((schedule::get(c, id)?, profile_text(c, &i.model)))
            });
            match made {
                Ok((s, p)) => done(
                    format!("新建定时任务「{}」· {}", s.name, s.rule.text()),
                    format!("已新建定时任务（编号 {}）：{} · {} · 预设 {p} · 提示词：{}。回复下面有一行，用户点了能看到它，⌘Z 能撤销。", s.id, s.name, s.rule.text(), s.prompt),
                    rec(s.id, &s.name),
                ),
                Err(e) => failed("定时任务 · 没建成", format!("没建成：{e}")),
            }
        }
        SCHEDULE_EDIT | SCHEDULE_DELETE => {
            let Some(id) = int(&a, "id") else { return failed("定时任务 · 没改成", "要写 id（定时任务的编号，用 pomelo_schedules 查）".into()) };
            if tool == SCHEDULE_DELETE {
                if schedule::current() == Some(id) {
                    return failed("定时任务 · 没删", "这个定时任务正在运行，等它写完再删。".into());
                }
                return match st.with_youzi_undo("柚子：删除定时任务", |c| {
                    let s = schedule::get(c, id)?;
                    schedule::delete(c, id)?;
                    Ok(s)
                }) {
                    Ok(s) => done(format!("删除定时任务「{}」", s.name), format!("已删除定时任务「{}」（它跑出来的对话还在）。⌘Z 能撤销。", s.name), rec(s.id, &s.name)),
                    Err(e) => failed("定时任务 · 没删", format!("没删：{e}")),
                };
            }
            let changed = st.with_youzi_undo("柚子：修改定时任务", |c| {
                let old = schedule::get(c, id)?;
                let base = ScheduleInput { name: old.name.clone(), prompt: old.prompt.clone(), every: old.rule.every.clone(), day: old.rule.day, month: old.rule.month, at: old.rule.at.clone(), model: old.model.clone(), keep_chat: old.keep_chat, target: old.target };
                let mut i = with_when(base, &a);
                if let Some(n) = text(&a, "name") {
                    i.name = n;
                }
                if let Some(p) = text(&a, "prompt") {
                    i.prompt = p;
                }
                if let Some(p) = a["profile"].as_str() {
                    i.model = profile_of(c, p)?;
                }
                if let Some(t) = a["into"].as_str() {
                    i.target = side_of(c, t)?;
                }
                schedule::update(c, id, &i)?;
                if let Some(on) = a["enabled"].as_bool() {
                    schedule::set_enabled(c, id, on)?;
                }
                Ok((old, schedule::get(c, id)?, profile_text(c, &i.model)))
            });
            match changed {
                Ok((old, s, p)) => {
                    let what = match (old.enabled, s.enabled) {
                        (false, true) => "打开",
                        (true, false) => "关掉",
                        _ => "修改",
                    };
                    done(
                        format!("{what}定时任务「{}」", s.name),
                        format!("已{what}定时任务（编号 {}）：{} · {} · {} · 预设 {p} · 提示词：{}。⌘Z 能撤销。", s.id, s.name, s.rule.text(), if s.enabled { "开着" } else { "关着" }, s.prompt),
                        rec(s.id, &s.name),
                    )
                }
                Err(e) => failed("定时任务 · 没改成", format!("没改成：{e}")),
            }
        }
        _ => failed("没有这个工具", format!("没有 {tool} 这个工具")),
    }
}

// ---------- 打开页面 ----------

/// Pages that open: the path (module, `module/page`), its name. src/app/modules.ts has the same modules and pages (a
/// page the window doesn't know opens the module). 芝麻开门 is not here.
pub const PAGES: &[(&str, &str)] = &[
    ("home", "首页"),
    ("calendar", "日历"),
    ("todo", "一步一步"),
    ("books", "摸鱼读读"),
    ("films", "好奇看看"),
    ("games", "玩物有志"),
    ("drawing", "随意画画"),
    ("packing", "出门走走"),
    ("finance", "钱来钱往"),
    ("finance/entries", "钱来钱往 · 收支"),
    ("finance/assets", "钱来钱往 · 资产"),
    ("finance/reports", "钱来钱往 · 报表"),
    ("finance/import", "钱来钱往 · 导入账单"),
    ("jobs", "投石问路"),
    ("jobs/table", "投石问路 · 投递"),
    ("jobs/stats", "投石问路 · 统计"),
    ("notes", "念念不忘"),
    ("articles", "见字如面"),
    ("days", "来日方长"),
    ("site", "呦呦漫游"),
    ("site/publish", "呦呦漫游 · 发布"),
    ("site/works", "呦呦漫游 · 作品"),
    ("canvas", "有板有眼"),
    ("bookmarks", "一网打尽"),
    ("youzi", "柚子"),
    ("youzi/sides", "柚子 · 子对话"),
    ("youzi/schedules", "柚子 · 定时"),
    ("youzi/kb", "柚子 · 知识库"),
    ("youzi/handbook", "柚子 · 手册"),
    ("translate", "Translator"),
    ("pub2md", "Pub2MD"),
    ("seeker", "Seeker"),
    ("rater", "Rater"),
    ("janitor", "DevJanitor"),
    ("janitor/backup", "DevJanitor · 备份"),
    ("atlas", "Atlas"),
    ("settings", "设置"),
];

/// The module a path belongs to (`list/3` is a made module's own key).
fn module_of(path: &str) -> &str {
    if path.starts_with("list/") || path.starts_with("progress/") {
        return path;
    }
    path.split('/').next().unwrap_or(path)
}

/// Hidden in the 模块坞 (柚子's 助手 with 柚子).
fn hidden(access: &Access, path: &str) -> bool {
    let m = module_of(path);
    access.hidden.iter().any(|h| h == m)
}

/// The pages this reply may open: built in, then made modules.
fn pages(access: &Access) -> Vec<(String, String)> {
    PAGES.iter().filter(|(p, _)| !hidden(access, p)).map(|(p, n)| (p.to_string(), n.to_string())).chain(access.made.iter().filter(|m| !access.hidden.contains(&m.key)).map(|m| (m.key.clone(), m.name.clone()))).collect()
}

pub fn open_definition(access: &Access) -> Value {
    let list = pages(access);
    let named: Vec<String> = list.iter().map(|(p, n)| format!("{p}={n}")).collect();
    json!({ "type": "function", "function": {
        "name": OPEN,
        "description": format!("在柚儿园里打开一页给我看（我说「打开…」「带我去…」时用）：某个模块、它的某一页，或者其中一条记录（写 find，按标题里的字找，打开找到的第一条），钱来钱往还能打开某个月的收支（写 month）。芝麻开门打不开。能打开的：{}", named.join("，")),
        "parameters": { "type": "object", "properties": {
            "page": { "type": "string", "enum": list.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>(), "description": "打开哪里" },
            "find": { "type": "string", "description": "打开其中一条：记录标题里的字（书名、任务名、公司、笔记里的字…）" },
            "month": { "type": "string", "description": "钱来钱往：哪个月的收支，YYYY-MM" },
        }, "required": ["page"] },
    } })
}

/// What the window opens: a path, or a record (`search::Hit`, as ⌘K sends it).
fn emit(app: &AppHandle, path: &str, hit: Option<&crate::search::Hit>) {
    let _ = app.emit_to("main", EVENT, json!({ "path": format!("/{}", if path == "home" { "" } else { path }), "hit": hit }));
}

/// What to open: the path and the record (None: refused or not found, the answer says why).
fn plan_open(access: &Access, arguments: &str, search: impl FnOnce(&str) -> Vec<crate::search::Hit>) -> (Option<(String, Option<crate::search::Hit>)>, Answer) {
    let no = |label: &str, text: String| (None, failed(label, text));
    let a: Value = serde_json::from_str(arguments).unwrap_or_default();
    let Some(path) = text(&a, "page").map(|p| p.trim_matches('/').to_string()) else { return no("打开 · 没写哪里", "要写 page（打开哪里）。".into()) };
    if module_of(&path) == "vault" {
        return no("打开 · 芝麻开门", "芝麻开门不能由柚子打开，请用户自己点。".into());
    }
    let Some((path, name)) = pages(access).into_iter().find(|(p, _)| *p == path) else {
        return no("打开 · 没有这一页", format!("没有「{path}」这一页（或在模块坞里隐藏了）。能打开的照 page 的列表写。"));
    };
    let module = module_of(&path).to_string();
    if let Some(m) = text(&a, "month") {
        if module != "finance" {
            return no("打开 · month 只给钱来钱往", "month 只用于钱来钱往的收支。".into());
        }
        let day = format!("{}-01", m.get(..7).unwrap_or(""));
        if common::check_date(&Some(day.clone()), "month").is_err() {
            return no("打开 · 月份不对", "month 写成 YYYY-MM，如 2026-11。".into());
        }
        let title = format!("{} 年 {} 月的收支", &day[..4], day[5..7].trim_start_matches('0'));
        let hit = crate::search::Hit { module: "finance".into(), kind: "month", id: 0, title: title.clone(), detail: None, parent: None, day: Some(day.clone()), amount: None, currency: None, flow: None };
        let answer = done(format!("打开了{title}"), format!("已在窗口里打开钱来钱往 {title}。"), Rec { module: "finance".into(), kind: "month".into(), id: 0, title, parent: None, day: Some(day) });
        return (Some(("finance".into(), Some(hit))), answer);
    }
    if let Some(words) = text(&a, "find") {
        let Some(hit) = search(&words).into_iter().find(|h| h.module == module) else {
            return no(&format!("打开 · {name}里没找到"), format!("在{name}里没找到标题含「{words}」的记录：换几个字再试，或者先查一下。"));
        };
        let said = if access.allows(data::cloud_key(&hit.module, hit.kind)) { format!("「{}」", hit.title) } else { "（这个模块不发给云端，没告诉你是哪一条）".into() };
        let r = Rec { module: hit.module.clone(), kind: hit.kind.into(), id: hit.id, title: hit.title.clone(), parent: hit.parent, day: hit.day.clone() };
        let answer = done(format!("打开了「{}」", hit.title), format!("已在窗口里打开{name}里的{said}。"), r);
        return (Some((path, Some(hit))), answer);
    }
    let answer = done(format!("打开了{name}"), format!("已在窗口里打开{name}。"), Rec { module: path.clone(), kind: "page".into(), id: 0, title: name, parent: None, day: None });
    (Some((path, None)), answer)
}

/// 打开页面: the window opens it (⌘K's search finds a record).
pub fn open(app: &AppHandle, access: &Access, arguments: &str) -> Answer {
    let st = app.state::<AppState>();
    let (target, answer) = plan_open(access, arguments, |words| st.with_db(|c| crate::search::search(c, words)).unwrap_or_default());
    if let Some((path, hit)) = target {
        emit(app, &path, hit.as_ref());
    }
    answer
}

// ---------- the mock model ----------

/// 「每周日晚上八点提醒我做下周计划」: (every, day, at, what). `at` None = no time said.
pub fn mock_schedule(q: &str) -> Option<(String, Option<i64>, Option<String>, String)> {
    let (head, what) = q.split_once("提醒我").or_else(|| q.split_once("定时"))?;
    let what = what.trim().trim_end_matches(['。', '！', '!']).to_string();
    let (every, day) = if head.contains("每天") {
        ("day", None)
    } else if let Some(rest) = head.split("每周").nth(1).or_else(|| head.split("每星期").nth(1)) {
        let c = rest.chars().next()?;
        let n = "一二三四五六日天".chars().position(|x| x == c).map(|i| (i as i64 + 1).min(7))?;
        ("week", Some(n))
    } else if let Some(rest) = head.split("每月").nth(1) {
        let d: String = rest.chars().take_while(char::is_ascii_digit).collect();
        ("month", Some(d.parse().ok()?))
    } else {
        return None;
    };
    Some((every.into(), day, mock_time(q), what))
}

/// 「晚上八点」「早上 9 点半」「20:30」 in what was said.
pub fn mock_time(q: &str) -> Option<String> {
    if let Some(i) = q.find(':').or_else(|| q.find('：')) {
        let h: String = q[..i].chars().rev().take_while(char::is_ascii_digit).collect::<Vec<_>>().into_iter().rev().collect();
        let m: String = q[i..].chars().skip(1).take_while(char::is_ascii_digit).collect();
        if let (Ok(h), Ok(m)) = (h.parse::<u32>(), m.parse::<u32>()) {
            return Some(format!("{h:02}:{m:02}"));
        }
    }
    let (before, after) = q.split_once('点')?;
    let num: String = before.trim_end().chars().rev().take_while(|c| c.is_ascii_digit() || "零一二两三四五六七八九十".contains(*c)).collect::<Vec<_>>().into_iter().rev().collect();
    let h = num.parse::<u32>().ok().or_else(|| {
        let v: Vec<u32> = num.chars().filter_map(|c| "零一二三四五六七八九".find(c).map(|i| (i / 3) as u32).or((c == '两').then_some(2)).or((c == '十').then_some(10))).collect();
        match v.as_slice() {
            [10] => Some(10),
            [10, d] => Some(10 + d),
            [d, 10] => Some(d * 10),
            [d, 10, e] => Some(d * 10 + e),
            [d] => Some(*d),
            _ => None,
        }
    })?;
    let pm = ["下午", "晚上", "傍晚", "夜里"].iter().any(|w| before.contains(w)) && h < 12;
    let m = if after.starts_with('半') { 30 } else { 0 };
    Some(format!("{:02}:{m:02}", if pm { h + 12 } else { h }))
}

/// The mock model's 自己做 calls for what was said (only among `offered`).
pub fn mock_calls(q: &str, offered: &[&str], today: &str) -> Vec<(&'static str, Value)> {
    if offered.contains(&SCHEDULE_ADD) {
        if let Some((every, day, at, what)) = mock_schedule(q) {
            let name: String = what.chars().take(12).collect();
            let mut v = json!({ "name": name, "every": every, "prompt": format!("提醒我{what}") });
            if let Some(d) = day {
                v["day"] = json!(d);
            }
            if let Some(t) = at {
                v["at"] = json!(t);
            }
            return vec![(SCHEDULE_ADD, v)];
        }
    }
    if offered.contains(&OPEN) {
        if let Some(rest) = q.trim().strip_prefix("打开").or_else(|| q.trim().strip_prefix("带我去")) {
            let rest = rest.trim().trim_end_matches(['。', '！', '!']);
            // 「打开 11 月的账」
            if rest.ends_with("的账") || rest.ends_with("的收支") {
                let m: String = rest.chars().filter(char::is_ascii_digit).collect();
                if let Ok(n) = m.parse::<u32>() {
                    return vec![(OPEN, json!({ "page": "finance", "month": format!("{}-{n:02}", today.get(..4).unwrap_or("2026")) }))];
                }
            }
            if let Some((_, t)) = rest.split_once('《').and_then(|(a, r)| r.split_once('》').map(|(t, _)| (a, t))) {
                return vec![(OPEN, json!({ "page": "books", "find": t }))];
            }
            if let Some((p, _)) = PAGES.iter().find(|(_, n)| rest == *n || n.ends_with(&format!(" · {rest}"))) {
                return vec![(OPEN, json!({ "page": p }))];
            }
        }
    }
    vec![]
}

/// After I answered its question (`answer`: 我的回答…): the 定时任务 it was making, with the time I gave.
pub fn mock_after_answer(asked: &str, answer: &str, offered: &[&str]) -> Vec<(&'static str, Value)> {
    let said: String = answer.lines().filter_map(|l| l.strip_prefix("→ ")).collect::<Vec<_>>().join(" ");
    let mut calls = mock_calls(asked, offered, "");
    match calls.first_mut() {
        Some((SCHEDULE_ADD, v)) if v.get("at").is_none() => match mock_time(&said) {
            Some(t) => {
                v["at"] = json!(t);
                calls
            }
            None => vec![],
        },
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_reads_when() {
        assert_eq!(mock_schedule("每周日晚上八点提醒我做下周计划"), Some(("week".into(), Some(7), Some("20:00".into()), "做下周计划".into())));
        assert_eq!(mock_schedule("每周一提醒我交周报"), Some(("week".into(), Some(1), None, "交周报".into())));
        assert_eq!(mock_schedule("每天早上 7 点半提醒我喝水").map(|s| s.2), Some(Some("07:30".into())));
        assert_eq!(mock_time("20:15"), Some("20:15".into()));
        assert_eq!(mock_time("下午三点"), Some("15:00".into()));
        assert_eq!(mock_time("十二点"), Some("12:00".into()));
        assert_eq!(mock_schedule("提醒我买牛奶"), None);
    }

    fn hit(module: &str, title: &str) -> crate::search::Hit {
        crate::search::Hit { module: module.into(), kind: "book", id: 7, title: title.into(), detail: None, parent: None, day: None, amount: None, currency: None, flow: None }
    }

    #[test]
    fn opening_never_reaches_the_vault_or_hidden_modules() {
        let access = Access { hidden: vec!["films".into()], cloud: true, cloud_allowed: vec![], made: vec![] };
        let open = |args: Value| plan_open(&access, &args.to_string(), |w| [hit("films", "沙丘"), hit("books", "三体")].into_iter().filter(|h| h.title.contains(w)).collect());
        for args in [json!({ "page": "vault" }), json!({ "page": "vault/x" }), json!({ "page": "films" }), json!({ "page": "nowhere" })] {
            let (target, a) = open(args.clone());
            assert!(target.is_none() && a.state == "failed", "{args}");
        }
        assert!(open(json!({ "page": "vault" })).1.text.contains("芝麻开门"));
        assert!(!open_definition(&access).to_string().contains("vault") && !open_definition(&access).to_string().contains("\"films\""));
        // a page; a month of 收支; a record by ⌘K (a cloud model that may not read 摸鱼读读 isn't told its title)
        let (t, a) = open(json!({ "page": "youzi/schedules" }));
        assert_eq!((t.unwrap().0, a.state, a.records[0].kind.as_str()), ("youzi/schedules".to_string(), DONE, "page"));
        let (t, a) = open(json!({ "page": "finance", "month": "2026-11" }));
        assert_eq!(t.unwrap().1.unwrap().day.as_deref(), Some("2026-11-01"));
        assert_eq!(a.label, "打开了2026 年 11 月的收支");
        let (t, a) = open(json!({ "page": "books", "find": "三体" }));
        assert_eq!(t.unwrap().1.unwrap().id, 7);
        assert!(a.text.contains("没告诉你") && a.label.contains("三体"));
        assert_eq!(open(json!({ "page": "books", "find": "沙丘" })).1.state, "failed"); // a hit of another module doesn't count
    }

    #[test]
    fn schedules_are_made_changed_and_deleted_one_undo_step_each() {
        let dir = crate::db::tests::temp_dir("own-schedules");
        let st = crate::AppState::init(crate::paths::DataPaths::new(dir.to_path_buf()), &dir, crate::youzi::Mode::Mock);
        let run = |tool: &str, args: Value| run_schedule(&st, tool, &args.to_string());
        let before = st.youzi.with_db(|c| schedule::list(c, &schedule::now(c)?)).unwrap().len();
        // the week needs its day; a preset that isn't there is refused (nothing made)
        assert_eq!(run(SCHEDULE_ADD, json!({ "name": "下周计划", "every": "week", "at": "20:00", "prompt": "提醒我做下周计划" })).state, "failed");
        assert!(run(SCHEDULE_ADD, json!({ "name": "下周计划", "every": "week", "day": 7, "at": "20:00", "prompt": "提醒我做下周计划", "profile": "没有这个" })).text.contains("没有叫「没有这个」的预设"));
        let a = run(SCHEDULE_ADD, json!({ "name": "下周计划", "every": "week", "day": 7, "at": "20:00", "prompt": "提醒我做下周计划" }));
        assert_eq!((a.state, a.label.as_str()), (DONE, "新建定时任务「下周计划」· 每周日 20:00"));
        let id = a.records[0].id;
        let s = st.youzi.with_db(|c| schedule::get(c, id)).unwrap();
        assert_eq!((s.enabled, s.model.clone(), s.prompt.as_str()), (true, None, "提醒我做下周计划"));
        assert!(run(SCHEDULES, json!({})).text.contains(&format!("编号 {id} · 下周计划 · 每周日 20:00 · 开着 · 预设 柚子现在选的")));
        // switched off and moved to 21:30 in one step; ⌘Z puts both back
        let a = run(SCHEDULE_EDIT, json!({ "id": id, "enabled": false, "at": "21:30" }));
        assert_eq!(a.label, "关掉定时任务「下周计划」");
        assert_eq!(crate::undo::step_back(&st, false).unwrap().label.as_deref(), Some("柚子：修改定时任务"));
        let s = st.youzi.with_db(|c| schedule::get(c, id)).unwrap();
        assert_eq!((s.enabled, s.rule.at.as_str()), (true, "20:00"));
        assert_eq!(run(SCHEDULE_DELETE, json!({ "id": id })).state, DONE);
        assert!(st.youzi.with_db(|c| schedule::get(c, id)).is_err());
        crate::undo::step_back(&st, false).unwrap();
        assert!(st.youzi.with_db(|c| schedule::get(c, id)).is_ok());
        // and the one that made it
        crate::undo::step_back(&st, false).unwrap();
        assert_eq!(st.youzi.with_db(|c| schedule::list(c, &schedule::now(c)?)).unwrap().len(), before);
    }

    /// A private 子对话's name never reaches 柚子: not in the list, not among 「现有」.
    #[test]
    fn private_sides_are_not_named() {
        let dir = crate::db::tests::temp_dir("own-private");
        let st = crate::AppState::init(crate::paths::DataPaths::new(dir.to_path_buf()), &dir, crate::youzi::Mode::Mock);
        let run = |tool: &str, args: Value| run_schedule(&st, tool, &args.to_string());
        let (_, secret) = st
            .youzi
            .with_db(|c| {
                let setup = super::super::library::Setup::default();
                Ok((super::super::library::create_with(c, "晨读", "", None, &setup)?, super::super::library::create_with(c, "心事本", "", None, &setup)?))
            })
            .unwrap();
        let a = run(SCHEDULE_ADD, json!({ "name": "晨读", "every": "day", "at": "07:00", "prompt": "读一段", "into": "晨读" }));
        assert_eq!(a.state, DONE);
        let b = run(SCHEDULE_ADD, json!({ "name": "记一笔", "every": "day", "at": "22:00", "prompt": "问我今天怎样", "into": "心事本" }));
        assert_eq!(b.state, DONE);
        st.youzi.with_db(|c| super::super::library::set_private(c, secret, true)).unwrap();
        let list = run(SCHEDULES, json!({})).text;
        assert!(list.contains("写进子对话「晨读」") && list.contains("写进一个私密的子对话") && !list.contains("心事本"), "{list}");
        let wrong = run(SCHEDULE_ADD, json!({ "name": "x", "every": "day", "at": "07:00", "prompt": "x", "into": "没有这个" })).text;
        assert!(wrong.contains("现有：晨读") && !wrong.contains("心事本"), "{wrong}");
    }

    /// The window's pages that 打开页面 doesn't open, on purpose. A page added to src/app/modules.ts goes into `PAGES`
    /// or here.
    const NOT_OPENED: &[&str] = &[
        "vault", "dock", "importer", "articles/write", "articles/settings", "site/now", "site/about", "site/career", "site/assets", "site/site", "youzi/chat", "translate/translate", "translate/prompt", "translate/handbook", "pub2md/work", "pub2md/prompt", "pub2md/settings",
        "seeker/resume", "seeker/library", "seeker/dossiers", "seeker/rules", "seeker/apply", "seeker/history", "seeker/settings", "rater/bank", "rater/cards", "rater/interview", "rater/rules", "rater/settings",
        "janitor/disk", "janitor/clean", "janitor/env", "janitor/agent", "janitor/settings", "settings/general", "settings/data", "settings/api", "settings/modules", "settings/health", "atlas/years", "atlas/handbook",
    ];

    /// A quoted value after `key: ` in a line of TypeScript.
    fn quoted<'a>(line: &'a str, key: &str) -> Option<&'a str> {
        let rest = &line[line.find(&format!("{key}: \""))? + key.len() + 3..];
        Some(&rest[..rest.find('"')?])
    }

    /// `PAGES` is what src/app/modules.ts calls these pages (首页 is its ""; a page reads 「模块 · 页」 as `pageName`
    /// says), every page there is in `PAGES` or `NOT_OPENED`, and the browser mock's copy (src/dev/ownMock.ts) is the same.
    #[test]
    fn pages_are_the_windows() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let ts = std::fs::read_to_string(root.join("src/app/modules.ts")).unwrap();
        let mut window: Vec<(String, String)> = vec![];
        let mut module: Option<(String, String)> = None;
        let mut id: Option<String> = None;
        for line in ts.lines() {
            if let Some(i) = quoted(line, "id") {
                id = Some(if i.is_empty() { "home".into() } else { i.into() });
            }
            if let (Some(i), Some(label), None) = (id.as_ref(), quoted(line, "label"), quoted(line, "value")) {
                window.push((i.clone(), label.into()));
                module = Some((i.clone(), label.into()));
                id = None;
            }
            if let (Some((m, label)), Some(v), Some(sub)) = (module.as_ref(), quoted(line, "value"), quoted(line, "label")) {
                window.push((format!("{m}/{v}"), if sub == label { label.clone() } else { format!("{label} · {sub}") }));
            }
        }
        assert!(window.len() > 60 && window.iter().any(|w| w.0 == "home") && window.iter().any(|w| w.0 == "janitor/backup"), "{window:?}");
        for (path, name) in PAGES {
            assert!(window.iter().any(|(p, n)| p == path && n == name), "{path} {name}: not in modules.ts by that name");
        }
        for (path, _) in &window {
            assert!(PAGES.iter().any(|(p, _)| p == path) != NOT_OPENED.contains(&path.as_str()), "{path}: in PAGES or NOT_OPENED (only one)");
        }
        assert!(NOT_OPENED.iter().all(|p| window.iter().any(|(w, _)| w == p)), "NOT_OPENED has a page modules.ts doesn't");
        let mock = std::fs::read_to_string(root.join("src/dev/ownMock.ts")).unwrap();
        let start = mock.find("OPEN_PAGES").unwrap();
        let list = &mock[start..start + mock[start..].find("];").unwrap()];
        let pairs: Vec<(String, String)> = list.split("[\"").skip(1).map(|p| {
            let mut q = p.split('"');
            (q.next().unwrap().to_string(), q.nth(1).unwrap().to_string())
        }).collect();
        assert_eq!(pairs, PAGES.iter().map(|(p, n)| (p.to_string(), n.to_string())).collect::<Vec<_>>(), "ownMock.ts OPEN_PAGES");
    }
}
