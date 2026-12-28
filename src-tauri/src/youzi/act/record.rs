//! 待办, 书影游 and 网址: 柚子's side of the tools she shares with Muse (records/write.rs has the fields and the writing).
//! - `aliased`: the names these arguments had before 2.2.7 (`task`, `title`, `new_title`, `done`…), which models and my
//!   own prompts still write, as today's.
//! - `plan`: what only she may do, turned into what the shared code takes: a record in words (`find`) → its id (several →
//!   candidates to pick on the card), a 分组 / 目标 / 类型 half said → that one, a date word of the question → its day,
//!   a new task without a place → the first 分组. A value that can't be is left out and said (`note`).
//! - The card keeps the calls themselves (`Op::Record`): the trial and confirming run them through the same `write::run`.

use super::make::{dates, fit, kind_names, Plan, MAX};
use super::ops::{self, Written};
use super::read::pick;
use super::*;
use crate::modules::common::{norm, Tx};
use crate::modules::{bookmarks, games, todo};
use crate::records::write::{self, Args, Stop, BOOKMARK, TASK, WORK};
use crate::records::{self, Kind};
use serde_json::Map;

/// The kinds a tool writes that `access` offers, for its definition.
pub fn definition(tool: &str, access: &Access) -> Option<Value> {
    let offered: Vec<&str> = access.offered().iter().map(|m| m.key).collect();
    let media: Vec<Kind> = Kind::MEDIA.into_iter().filter(|k| offered.contains(&k.module())).collect();
    let module = match tool {
        TASK => Some("todo"),
        BOOKMARK => Some(bookmarks::KEY),
        _ => None,
    };
    if module.is_some_and(|m| !offered.contains(&m)) {
        return None;
    }
    let d = write::definition(tool, &media, true)?;
    let mut props = d.props;
    props["replace"] = json!({ "type": "string", "description": REPLACE });
    Some(json!({ "type": "function", "function": { "name": tool, "description": d.description, "parameters": { "type": "object", "properties": props, "required": d.required } } }))
}

pub fn label(tool: &str, op: Option<&Op>, module: &str) -> Option<String> {
    let call = match op {
        Some(Op::Record { calls, .. }) => calls.first(),
        _ => None,
    };
    let is = |k: &str, v: &str| call.is_some_and(|c| c[k] == v);
    let add = is("action", "add");
    Some(match (tool, op) {
        // cards from before 2.2.7
        (TASK, Some(Op::AddTask { patch })) => if patch.get("parentId").is_some() { "加子任务" } else { "新任务" }.into(),
        (TASK, Some(Op::EditTask { .. })) => "改任务".into(),
        (WORK, Some(Op::AddWork { .. } | Op::EditWork { .. } | Op::Record { .. })) => {
            let new = add || matches!(op, Some(Op::AddWork { .. }));
            format!("{}{}", if new { "新" } else { "改" }, Kind::MEDIA.into_iter().find(|k| k.module() == module).map_or("书影游", |k| k.label()))
        }
        (TASK, Some(_)) if is("object", "goal") || is("object", "group") => format!("{}{}", if add { "新" } else { "改" }, if is("object", "goal") { "目标" } else { "分组" }),
        (TASK, Some(_)) => match call.and_then(|c| c["action"].as_str()).unwrap_or("") {
            "add" if call.is_some_and(|c| c.get("parent").is_some()) => "加子任务",
            "add" => "新任务",
            "done" => "完成任务",
            "undone" => "取消完成",
            "log" => "记进度",
            "skip" => "跳过一次",
            _ => "改任务",
        }
        .into(),
        (BOOKMARK, Some(_)) => match (add, is("object", "folder")) {
            (true, true) => "新建文件夹",
            (true, false) => "收网址",
            (false, true) => "改文件夹",
            (false, false) => "改网址",
        }
        .into(),
        _ => return None,
    })
}

fn renamed(o: &mut Map<String, Value>, from: &str, to: &str) {
    if !o.contains_key(to) {
        if let Some(v) = o.remove(from) {
            o.insert(to.into(), v);
        }
    }
}

/// A call's arguments under today's names, what says nothing left out (another tool's: as they are).
pub fn aliased(tool: &str, args: Value) -> Value {
    let Value::Object(mut o) = args else { return args };
    if !write::is(tool) {
        return Value::Object(o);
    }
    o.retain(|_, v| match v {
        Value::Null => false,
        Value::String(s) => !matches!(s.trim(), "" | "无" | "未知"),
        Value::Array(a) => !a.is_empty(),
        _ => true,
    });
    let add = o.get("action").is_some_and(|a| a == "add");
    match tool {
        TASK => {
            renamed(&mut o, "task", "find");
            renamed(&mut o, "title", "name");
            // 「done: true」 on an edit: what the list's circle does; `amount`: a log
            if o.get("done").is_some_and(|d| d == false) {
                o.remove("done");
            }
            if o.get("action").is_some_and(|a| a == "edit") {
                let alone = !o.keys().any(|k| !["object", "action", "id", "find", "done", "amount", "day", "replace"].contains(&k.as_str()));
                if alone && (o.contains_key("done") || o.contains_key("amount")) {
                    o.insert("action".into(), json!(if o.contains_key("amount") { "log" } else { "done" }));
                    // (done kept: plan reads it as +1 on a 进度 task)
                }
            }
        }
        WORK => {
            if let Some(k) = o.get("kind").and_then(Value::as_str).and_then(media_kind) {
                o.insert("kind".into(), json!(k.key()));
            }
            if !add && (o.contains_key("new_title") || !(o.contains_key("id") || o.contains_key("find"))) {
                renamed(&mut o, "title", "find");
            }
            renamed(&mut o, "new_title", "title");
        }
        _ => renamed(&mut o, "name", "title"),
    }
    Value::Object(o)
}

pub fn media_kind(s: &str) -> Option<Kind> {
    Some(match s.trim() {
        "book" | "书" => Kind::Book,
        "film" | "影视" | "电影" | "剧" => Kind::Film,
        "game" | "游戏" => Kind::Game,
        _ => return None,
    })
}

fn has(o: &Map<String, Value>, k: &str) -> bool {
    o.contains_key(k)
}

fn word(o: &Map<String, Value>, k: &str) -> Option<String> {
    o.get(k).and_then(Value::as_str).map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// A name half said, as the one it can only be: its tag for what has ids here, else its whole name. One that fits none or
/// several stays as said (`write::run` answers with what there is).
fn whole(o: &mut Map<String, Value>, k: &str, kind: Option<Kind>, list: &[(i64, String)]) {
    let Some(w) = word(o, k).filter(|w| !list.iter().any(|x| x.1 == *w)) else { return };
    if let Some((id, name)) = pick(Some(w), list).and_then(|id| list.iter().find(|x| x.0 == id)) {
        o.insert(k.into(), json!(kind.map_or_else(|| name.clone(), |k| k.tag(*id))));
    }
}

/// The question's date word in place of the model's day, when it gave one; what isn't a date stays, to be refused.
fn days(o: &mut Map<String, Value>, keys: &[&str], question: &str, today: &str) {
    let found = dates(&Value::Object(o.clone()), keys, question, today);
    for (k, d) in keys.iter().zip(found) {
        if let Some(d) = d {
            o.insert((*k).into(), json!(d));
        }
    }
}

pub fn plan(c: &Connection, tool: &str, args: &Value, question: &str, today: &str) -> Result<Plan, String> {
    let Value::Object(mut o) = args.clone() else { return Err("参数要是一个 JSON 对象".into()) };
    let add = word(&o, "action").ok_or("缺 action")? == "add";
    let mut left: Vec<String> = vec![];
    // (what a `find` means, its records by name in the order to try them)
    let (what, pools): (&str, Vec<Vec<(i64, String)>>) = match tool {
        TASK => task_args(c, &mut o, add, question, today)?,
        WORK => work_args(c, &mut o, add, &mut left)?,
        _ => bookmark_args(c, &mut o)?,
    };
    let find = o.remove("find").and_then(|f| f.as_str().map(|s| s.trim().trim_matches(['《', '》', '「', '」']).to_string()));
    let mut ids: Vec<i64> = vec![];
    if add && (find.is_some() || has(&o, "id")) {
        return Err("新加不写 id 和 find".into());
    }
    if let (false, false, Some(f)) = (add, has(&o, "id"), &find) {
        for pool in pools {
            if ids.is_empty() {
                ids = fit(pool, |x| x.1.clone(), f).into_iter().map(|x| x.0).collect();
            }
        }
        if ids.is_empty() {
            return Err(format!("没找到叫「{f}」的{what}：请问 Elen 是哪一个，要新加就用 action=add"));
        }
    } else if !add && !has(&o, "id") {
        return Err(format!("没说是哪一个{what}：写 id 或 find"));
    }
    let more = ids.len().saturating_sub(MAX);
    // a subtask's 上一层 that fits several: one candidate each
    let mut variants: Vec<Map<String, Value>> = if ids.is_empty() { vec![o.clone()] } else { ids.iter().take(MAX).map(|id| { let mut v = o.clone(); v.insert("id".into(), json!(id)); v }).collect() };
    let mut beyond = more;
    if tool == TASK && add {
        if let Some(p) = word(&o, "parent").filter(|p| !p.starts_with('〔')) {
            let parents = fit(tasks(c, false)?, |t| t.1.clone(), &p);
            if parents.is_empty() {
                return Err(format!("没找到叫「{p}」的任务（只找没完成的）：请问 Elen 要加在哪个任务下面"));
            }
            beyond = parents.len().saturating_sub(MAX);
            variants = parents.into_iter().take(MAX).map(|(id, _)| { let mut v = o.clone(); v.insert("parent".into(), json!(Kind::Task.tag(id))); v }).collect();
        }
    }
    let ops: Vec<(Op, Vec<Field>)> = variants.into_iter().map(|v| Ok((Op::Record { tool: tool.into(), calls: calls_of(c, tool, v)? }, vec![]))).collect::<Result<_, String>>()?;
    // what the shared code has to say of it (a second one of that name or address)
    if let [(Op::Record { calls, .. }, _)] = ops.as_slice() {
        let tx = Tx::begin(c)?;
        if let Ok(Some(n)) = run(&tx, tool, calls, today).map(|x| x.1) {
            left.push(n);
        }
    }
    Ok(Plan { ops, more: beyond, note: (!left.is_empty()).then(|| left.join("；")) })
}

/// One call, or an edit with 「done」 / 「amount」 along: the edit, then that.
fn calls_of(c: &Connection, tool: &str, mut o: Map<String, Value>) -> Result<Vec<Value>, String> {
    if tool != TASK {
        return Ok(vec![Value::Object(o)]);
    }
    let (done, action) = (o.remove("done").is_some(), word(&o, "action").unwrap_or_default());
    let id = o.get("id").cloned();
    let progress = match id.as_ref().and_then(Value::as_i64) {
        Some(id) if done => todo::task(c, id)?.task_type == todo::TaskType::Progress,
        _ => false,
    };
    if action == "done" && progress {
        o.insert("action".into(), json!("log"));
    }
    if action != "edit" || !(done || has(&o, "amount")) {
        return Ok(vec![Value::Object(o)]);
    }
    let amount = o.remove("amount");
    let day = o.remove("day");
    let mut then = json!({ "object": "task", "action": if progress || amount.is_some() { "log" } else { "done" }, "id": id });
    for (k, v) in [("amount", amount), ("day", day)] {
        if let Some(v) = v {
            then[k] = v;
        }
    }
    Ok(vec![Value::Object(o), then])
}

/// Tasks by completion, recently touched first: (id, title).
fn tasks(c: &Connection, done: bool) -> Result<Vec<(i64, String)>, String> {
    use crate::modules::common::err;
    let mut st = c.prepare("SELECT id, title FROM todo_tasks WHERE done = ?1 ORDER BY updated_at DESC, id DESC").map_err(err)?;
    let rows = st.query_map([done], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

type Pools = (&'static str, Vec<Vec<(i64, String)>>);

fn task_args(c: &Connection, o: &mut Map<String, Value>, add: bool, question: &str, today: &str) -> Result<Pools, String> {
    o.entry("object").or_insert(json!("task"));
    let (object, action) = (word(o, "object").unwrap_or_default(), word(o, "action").unwrap_or_default());
    days(o, if matches!(action.as_str(), "add" | "edit") { &["start_date", "due_date"] } else { &["day"] }, question, today);
    let groups: Vec<(i64, String)> = todo::groups(c)?.into_iter().map(|g| (g.id, g.name)).collect();
    let goals = todo::goals(c)?;
    let named = |active: bool| goals.iter().filter(|g| (g.status == todo::GoalStatus::Active) == active).map(|g| (g.id, g.name.clone())).collect::<Vec<_>>();
    whole(o, "group", Some(Kind::Group), &groups);
    whole(o, "goal", Some(Kind::Goal), &named(true));
    if object != "task" {
        return Ok(if object == "goal" { ("目标", vec![named(true), named(false)]) } else { ("分组", vec![groups]) });
    }
    if add {
        // a 打卡 may only start; for the others one day said is the day it's due, and a start is before it
        if word(o, "type").as_deref() != Some("checkin") {
            renamed(o, "start_date", "due_date");
            if word(o, "start_date") >= word(o, "due_date") {
                o.remove("start_date");
            }
        }
        if !["group", "goal", "parent"].iter().any(|k| has(o, k)) {
            let first = groups.first().ok_or("还没有分组：先用 object=group 建一个")?;
            o.insert("group".into(), json!(Kind::Group.tag(first.0)));
        }
    }
    Ok(match action.as_str() {
        "undone" => ("任务", vec![tasks(c, true)?, tasks(c, false)?]),
        "edit" if !has(o, "done") && !has(o, "amount") => ("任务", vec![tasks(c, false)?, tasks(c, true)?]),
        _ => ("未完成任务", vec![tasks(c, false)?]),
    })
}

fn work_args(c: &Connection, o: &mut Map<String, Value>, add: bool, left: &mut Vec<String>) -> Result<Pools, String> {
    let kind = word(o, "kind").and_then(|k| media_kind(&k)).ok_or("没说是书（book）、影视（film）还是游戏（game）")?;
    if let Some(t) = word(o, "title") {
        o.insert("title".into(), json!(t.trim_matches(['《', '》'])));
    }
    if let Some(s) = word(o, "status") {
        let s = match s.as_str() {
            "想读" | "想看" | "想玩" => "todo",
            "在读" | "在看" | "在玩" => "doing",
            "读完" | "看完" | "已读" | "已看" | "通关" | "玩完" => "done",
            other => other,
        };
        o.insert("status".into(), json!(s));
    }
    let mut drop = |o: &mut Map<String, Value>, k: &str, why: &str| {
        if let Some(v) = o.remove(k) {
            left.push(format!("没写进去的：{k} {}（{why}）", v.as_str().map_or_else(|| v.to_string(), String::from)));
        }
    };
    if o.get("rating").is_some_and(|r| !r.as_f64().or_else(|| r.as_str().and_then(|s| s.parse().ok())).is_some_and(|n| (1.0..=5.0).contains(&n))) {
        drop(o, "rating", "星级是 1～5");
    }
    if let Some(n) = o.get("rating").and_then(Value::as_f64) {
        o.insert("rating".into(), json!(n.round() as i64));
    }
    if o.get("year").is_some_and(|y| !y.as_i64().or_else(|| y.as_str().and_then(|s| s.trim().parse().ok())).is_some_and(|y| (1900..=2100).contains(&y))) {
        drop(o, "year", "年份是 YYYY");
    }
    if add && matches!(word(o, "status").as_deref(), Some("todo" | "doing")) {
        drop(o, "year", "完成了才有年份");
    }
    let types = kind_names(c, kind.module())?;
    whole(o, "type", None, &types);
    // 书单检索 brings types of its own
    if add && word(o, "type").is_some_and(|t| !types.iter().any(|x| norm(&x.1) == norm(&t))) {
        drop(o, "type", "没有这个类型");
    }
    if kind == Kind::Game {
        whole(o, "platform", None, &kind_names(c, games::PLATFORMS)?);
    }
    let all: Vec<(i64, String)> = records::works(c, kind, None)?.into_iter().map(|w| (w.id, w.title)).collect();
    if let Some(t) = word(o, "title").filter(|t| add && all.iter().any(|x| norm(&x.1) == norm(t))) {
        return Err(format!("「{t}」已经在{}里了：要改状态、星级就用 action=edit", records::module_label(kind.module())));
    }
    Ok((kind.label(), vec![all]))
}

fn bookmark_args(c: &Connection, o: &mut Map<String, Value>) -> Result<Pools, String> {
    let all = bookmarks::list(c)?;
    let folders: Vec<(i64, String)> = all.iter().filter(|b| b.is_folder()).map(|b| (b.id, b.title.clone())).collect();
    if !word(o, "folder").is_some_and(|f| f.contains('/')) {
        whole(o, "folder", Some(Kind::Bookmark), &folders);
    }
    let said = word(o, "object");
    let pool = |by: fn(&bookmarks::Bookmark) -> String| all.iter().filter(|b| said.as_deref().is_none_or(|s| (s == "folder") == b.is_folder())).map(|b| (b.id, by(b))).collect::<Vec<_>>();
    Ok((if said.as_deref() == Some("folder") { "文件夹" } else { "网址" }, vec![pool(|b| b.title.clone()), pool(|b| b.url.clone())]))
}

// ---------- writing ----------

fn args_of(call: &Value) -> Result<Args, String> {
    Args::parse(&call.to_string())
}

/// The record an edit changes.
pub fn target(tool: &str, calls: &[Value]) -> Option<(Kind, i64)> {
    write::target(tool, &args_of(calls.first()?).ok()?).ok().flatten()
}

/// Runs the calls; the record written, and what to say of it.
fn run(c: &Connection, tool: &str, calls: &[Value], today: &str) -> Result<((Kind, i64), Option<String>), String> {
    let mut out = None;
    for call in calls {
        let a = args_of(call)?;
        match write::run(c, tool, &a, today) {
            Ok(d) => out = Some(((d.kind, d.id), d.note)),
            // as it was already: the card says so (or the other call changes something)
            Err(Stop::Same(_)) => out = Some((write::target(tool, &a)?.ok_or("没有可以写的")?, None)),
            Err(Stop::Bad(e)) => return Err(e),
        }
    }
    out.ok_or_else(|| "没有可以写的".into())
}

pub fn apply(c: &Connection, tool: &str, calls: &[Value], today: &str) -> Result<Written, String> {
    let tx = Tx::begin(c)?;
    let ((kind, id), _) = run(&tx, tool, calls, today)?;
    tx.commit()?;
    written(c, kind, id)
}

pub fn written(c: &Connection, kind: Kind, id: i64) -> Result<Written, String> {
    Ok(match kind {
        Kind::Task => ops::task_rec(&todo::task(c, id)?),
        Kind::Goal => ops::rec("todo", "goal", id, Some(todo::goal(c, id)?.group_id), None),
        Kind::Bookmark => ops::rec(bookmarks::KEY, "bookmark", id, bookmarks::get(c, id)?.parent_id, None),
        _ => ops::rec(kind.module(), kind.key(), id, None, None),
    })
}
