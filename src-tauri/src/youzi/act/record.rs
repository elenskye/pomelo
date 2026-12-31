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
        (TASK, Some(_)) if is("object", "log") => "改记录".into(),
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

/// A call's arguments under today's names, nulls left out (another tool's: as they are).
pub fn aliased(tool: &str, args: Value) -> Value {
    let Value::Object(mut o) = args else { return args };
    if !write::is(tool) {
        return Value::Object(o);
    }
    // (an empty value is the shared code's to refuse)
    o.retain(|_, v| !v.is_null());
    let add = o.get("action").is_some_and(|a| a == "add");
    match tool {
        TASK => {
            renamed(&mut o, "task", "find");
            renamed(&mut o, "title", "name");
            // an edit can't take it: left empty, it says nothing
            if !add && o.get("parent").is_some_and(|p| p == "") {
                o.remove("parent");
            }
            // 「done: true」 on a task's edit: what the list's circle does; `amount`: a log
            if !on_task(&o) {
                return Value::Object(o);
            }
            if o.get("done").is_some_and(|d| d == false) {
                o.remove("done");
            }
            // done and when: 「day」 whichever it was written as
            if o.contains_key("done") || o.get("action").is_some_and(|a| a == "done") {
                renamed(&mut o, "done_date", "day");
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

fn on_task(o: &Map<String, Value>) -> bool {
    o.get("object").is_none_or(|x| x == "task")
}

fn has(o: &Map<String, Value>, k: &str) -> bool {
    o.contains_key(k)
}

fn word(o: &Map<String, Value>, k: &str) -> Option<String> {
    o.get(k).and_then(Value::as_str).map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// A 类型 / 平台 half said, as its whole name. One that fits none stays as said (`write::run` answers with what there is).
fn whole(o: &mut Map<String, Value>, k: &str, list: &[(i64, String)]) {
    let Some(w) = word(o, k).filter(|w| !list.iter().any(|x| x.1 == *w)) else { return };
    if let Some((_, name)) = pick(Some(w), list).and_then(|id| list.iter().find(|x| x.0 == id)) {
        o.insert(k.into(), json!(name));
    }
}

/// A place said by name, as its tag: the card keeps the id, so a rename before confirming changes nothing. `find`: the
/// shared look-up (whole name, path, tag); only when it has none of that name, the one of `list` it can only be half of.
fn fixed(o: &mut Map<String, Value>, k: &str, kind: Kind, list: &[(i64, String)], find: impl Fn(&str) -> Result<i64, String>) -> Result<Option<i64>, String> {
    let Some(w) = word(o, k) else { return Ok(None) };
    let id = find(&w).or_else(|e| {
        if w.starts_with('〔') || w.contains('/') || list.iter().any(|x| norm(&x.1) == norm(&w)) {
            return Err(e);
        }
        let near = fit(list.to_vec(), |x| x.1.clone(), &w);
        match near.as_slice() {
            [one] => Ok(one.0),
            [] => pick(Some(w.clone()), list).ok_or(e),
            _ => Err(e),
        }
    })?;
    o.insert(k.into(), json!(kind.tag(id)));
    Ok(Some(id))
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
    if has(&o, TODAY) {
        return Err(format!("没有 {TODAY} 这个字段：哪天写 day"));
    }
    let mut left: Vec<String> = vec![];
    let log = tool == TASK && word(&o, "object").as_deref() == Some("log");
    // (what a `find` means, its records by name in the order to try them)
    let (what, pools): (&str, Vec<Vec<(i64, String)>>) = match tool {
        TASK => task_args(c, &mut o, add, question, today)?,
        WORK => work_args(c, &mut o, add, &mut left)?,
        _ => bookmark_args(c, &mut o)?,
    };
    let find = o.remove("find").and_then(|f| f.as_str().map(|s| s.trim().trim_matches(['《', '》', '「', '」']).to_string())).filter(|f| !f.is_empty());
    let mut ids: Vec<i64> = vec![];
    if add && (find.is_some() || has(&o, "id")) {
        return Err("新加不写 id 和 find".into());
    }
    if find.is_some() && has(&o, "id") {
        return Err("id 和 find 只写一个".into());
    }
    if let (false, Some(f)) = (add, &find) {
        // a whole name anywhere goes before a part of one, then the pools' order
        ids = pools.iter().map(|p| p.iter().filter(|x| !norm(f).is_empty() && norm(&x.1) == norm(f)).map(|x| x.0).collect::<Vec<_>>()).find(|v| !v.is_empty()).unwrap_or_default();
        for pool in pools {
            if ids.is_empty() {
                ids = fit(pool, |x| x.1.clone(), f).into_iter().map(|x| x.0).collect();
            }
        }
        if ids.is_empty() {
            return Err(if log { format!("没有叫「{f}」的任务的记录：请问 Elen 是哪一次") } else { format!("没找到叫「{f}」的{what}：请问 Elen 是哪一个，要新加就用 action=add") });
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
    let ops: Vec<(Op, Vec<Field>)> = variants.into_iter().map(|v| Ok((Op::Record { tool: tool.into(), calls: calls_of(c, tool, v, today)? }, vec![]))).collect::<Result<_, String>>()?;
    // what the shared code has to say of it (a second one of that name or address)
    if let [(Op::Record { calls, .. }, _)] = ops.as_slice() {
        let tx = Tx::begin(c)?;
        if let Ok(Some(n)) = run(&tx, tool, calls, today).map(|x| x.1) {
            left.push(n);
        }
    }
    Ok(Plan { ops, more: beyond, note: (!left.is_empty()).then(|| left.join("；")) })
}

/// Kept in a call that means 「today」 without saying a day: the day it was proposed. Never the model's to write; `run`
/// takes it out and runs the call as of that day.
const TODAY: &str = "today";

/// One call, or a task's edit with 「done」 / 「amount」 along: the edit, then that.
fn calls_of(c: &Connection, tool: &str, mut o: Map<String, Value>, today: &str) -> Result<Vec<Value>, String> {
    // (a goal or group with those: the shared code refuses them)
    if tool != TASK || !on_task(&o) {
        return Ok(vec![Value::Object(o)]);
    }
    let action = word(&o, "action").unwrap_or_default();
    let done = matches!(action.as_str(), "edit" | "done" | "log") && o.get("done").is_some_and(|d| d == true) && o.remove("done").is_some();
    let dated = |mut o: Map<String, Value>| {
        if o.get("action").is_some_and(|a| a != "add" && a != "edit") && !has(&o, "day") {
            o.insert(TODAY.into(), json!(today));
        }
        Value::Object(o)
    };
    let id = o.get("id").cloned();
    let progress = match id.as_ref().and_then(Value::as_i64) {
        // (one that is done, with a day: its completion moves there)
        Some(id) if done => { let t = todo::task(c, id)?; t.task_type == todo::TaskType::Progress && !(t.done && has(&o, "day") && !has(&o, "amount")) }
        _ => false,
    };
    if action == "done" && progress {
        o.insert("action".into(), json!("log"));
    }
    if action != "edit" || !(done || has(&o, "amount")) {
        return Ok(vec![dated(o)]);
    }
    let amount = o.remove("amount");
    let day = o.remove("day");
    let mut then = Map::from_iter([("object".to_string(), json!("task")), ("action".into(), json!(if progress || amount.is_some() { "log" } else { "done" })), ("id".into(), json!(id))]);
    then.extend([("amount", amount), ("day", day)].into_iter().filter_map(|(k, v)| Some((k.to_string(), v?))));
    Ok(vec![Value::Object(o), dated(then)])
}

/// Tasks by completion, recently touched first: (id, title).
fn tasks(c: &Connection, done: bool) -> Result<Vec<(i64, String)>, String> {
    use crate::modules::common::err;
    let mut st = c.prepare("SELECT id, title FROM todo_tasks WHERE done = ?1 ORDER BY updated_at DESC, id DESC").map_err(err)?;
    let rows = st.query_map([done], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

/// The records of the tasks, the last first: (id, the task's title).
fn logged(c: &Connection) -> Result<Vec<(i64, String)>, String> {
    use crate::modules::common::err;
    let mut st = c.prepare("SELECT l.id, t.title FROM todo_logs l JOIN todo_tasks t ON t.id = l.task_id ORDER BY l.day DESC, l.id DESC").map_err(err)?;
    let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

type Pools = (&'static str, Vec<Vec<(i64, String)>>);

fn task_args(c: &Connection, o: &mut Map<String, Value>, add: bool, question: &str, today: &str) -> Result<Pools, String> {
    o.entry("object").or_insert(json!("task"));
    let (object, action) = (word(o, "object").unwrap_or_default(), word(o, "action").unwrap_or_default());
    days(o, if object != "log" && matches!(action.as_str(), "add" | "edit") { &["start_date", "due_date", "done_date"] } else { &["day"] }, question, today);
    if object == "log" {
        return Ok(("记录", vec![logged(c)?]));
    }
    let groups: Vec<(i64, String)> = todo::groups(c)?.into_iter().map(|g| (g.id, g.name)).collect();
    let goals = todo::goals(c)?;
    let named = |active: bool| goals.iter().filter(|g| (g.status == todo::GoalStatus::Active) == active).map(|g| (g.id, g.name.clone())).collect::<Vec<_>>();
    let group = if object == "group" { None } else { fixed(o, "group", Kind::Group, &groups, |w| records::find_group(c, w).map(|g| g.id))? };
    if object == "task" {
        let there: Vec<(i64, String)> = goals.iter().filter(|g| g.status == todo::GoalStatus::Active && group.is_none_or(|x| x == g.group_id)).map(|g| (g.id, g.name.clone())).collect();
        fixed(o, "goal", Kind::Goal, &there, |w| records::find_goal(c, w, group).map(|g| g.id))?;
    }
    if object != "task" {
        return Ok(if object == "goal" { ("目标", vec![named(true), named(false)]) } else { ("分组", vec![groups]) });
    }
    if add {
        // a 打卡 may only start; for the others one day said is the day it's due
        if word(o, "type").as_deref() != Some("checkin") {
            renamed(o, "start_date", "due_date");
        }
        if !["group", "goal", "parent"].iter().any(|k| has(o, k)) {
            let first = groups.first().ok_or("还没有分组：先用 object=group 建一个")?;
            o.insert("group".into(), json!(Kind::Group.tag(first.0)));
        }
    }
    Ok(match action.as_str() {
        "undone" => ("任务", vec![tasks(c, true)?, tasks(c, false)?]),
        // (one done already, with a day: moved there)
        "done" | "edit" if has(o, "day") => ("任务", vec![tasks(c, false)?, tasks(c, true)?]),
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
    whole(o, "type", &types);
    // 书单检索 brings types of its own
    if add && word(o, "type").is_some_and(|t| !types.iter().any(|x| norm(&x.1) == norm(&t))) {
        drop(o, "type", "没有这个类型");
    }
    if kind == Kind::Game {
        whole(o, "platform", &kind_names(c, games::PLATFORMS)?);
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
    fixed(o, "folder", Kind::Bookmark, &folders, |w| records::find_folder(c, w))?;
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
        let mut a = args_of(call)?;
        let on = a.given.remove(TODAY).and_then(|d| d.as_str().map(String::from));
        match write::run(c, tool, &a, on.as_deref().unwrap_or(today)) {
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

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: &str = "2027-02-16";

    fn db() -> Connection {
        let c = crate::db::tests::memory_db();
        for (tool, args) in [
            (TASK, json!({"object":"group","action":"add","name":"家务"})),
            (TASK, json!({"object":"goal","action":"add","name":"搬家","group":"家务"})),
            (TASK, json!({"action":"add","name":"跑步","group":"家务","type":"progress","target":100})),
            (TASK, json!({"action":"add","name":"交租","group":"家务"})),
            (TASK, json!({"action":"add","name":"交租提醒","group":"家务"})),
            (TASK, json!({"action":"add","name":"早起","group":"家务","type":"checkin","repeat":"daily"})),
        ] {
            direct(&c, tool, args);
        }
        c
    }

    fn direct(c: &Connection, tool: &str, args: Value) -> i64 {
        match write::run(c, tool, &Args::parse(&args.to_string()).unwrap(), DAY) {
            Ok(d) => d.id,
            Err(Stop::Bad(e) | Stop::Same(e)) => panic!("{args}: {e}"),
        }
    }

    fn calls(c: &Connection, tool: &str, args: Value) -> Result<Vec<Vec<Value>>, String> {
        let p = plan(c, tool, &aliased(tool, args), "", DAY)?;
        Ok(p.ops.into_iter().map(|(op, _)| match op { Op::Record { calls, .. } => calls, _ => panic!() }).collect())
    }

    /// Proposed and tried, as a card is.
    fn tried(c: &Connection, tool: &str, args: Value) -> Result<(), String> {
        let all = calls(c, tool, args)?;
        let tx = Tx::begin(c)?;
        run(&tx, tool, &all[0], DAY).map(|_| ())
    }

    fn task_id(c: &Connection, title: &str) -> i64 {
        c.query_row("SELECT id FROM todo_tasks WHERE title = ?1", [title], |r| r.get(0)).unwrap()
    }

    #[test]
    fn a_goal_or_group_takes_no_progress_or_done() {
        let c = db();
        let id = task_id(&c, "跑步");
        for args in [json!({"object":"group","action":"edit","id":id,"name":"x","amount":3}), json!({"object":"goal","action":"edit","id":id,"amount":3}), json!({"object":"goal","action":"edit","id":1,"name":"x","done":true})] {
            assert!(tried(&c, TASK, args.clone()).is_err(), "{args}");
        }
        assert_eq!(calls(&c, TASK, json!({"action":"edit","id":id,"name":"慢跑","amount":3})).unwrap()[0].len(), 2);
    }

    #[test]
    fn places_are_kept_by_id_and_two_of_a_name_are_asked() {
        let c = db();
        let top = |t: &str| direct(&c, BOOKMARK, json!({"object":"folder","action":"add","title":t}));
        let (a, b) = (top("甲"), top("乙"));
        let one = direct(&c, BOOKMARK, json!({"object":"folder","action":"add","title":"Work","folder":Kind::Bookmark.tag(a)}));
        direct(&c, BOOKMARK, json!({"object":"folder","action":"add","title":"Work","folder":Kind::Bookmark.tag(b)}));
        let link = |f: &str| json!({"action":"add","url":"example.com","folder":f});
        assert!(calls(&c, BOOKMARK, link("work")).unwrap_err().contains("对得上 2 个"));
        assert_eq!(calls(&c, BOOKMARK, link("甲 / Work")).unwrap()[0][0]["folder"], Kind::Bookmark.tag(one));

        // renamed before confirming, another one takes the name: still the one proposed; gone → refused
        let all = calls(&c, TASK, json!({"action":"add","name":"订车","goal":"搬家"})).unwrap();
        let goal: i64 = c.query_row("SELECT id FROM todo_goals WHERE name = '搬家'", [], |r| r.get(0)).unwrap();
        direct(&c, TASK, json!({"object":"goal","action":"edit","id":goal,"name":"旧的"}));
        direct(&c, TASK, json!({"object":"goal","action":"add","name":"搬家","group":"家务"}));
        let ((_, id), _) = run(&c, TASK, &all[0], DAY).unwrap();
        assert_eq!(todo::task(&c, id).unwrap().goal_id, Some(goal));
        todo::delete_goal(&c, goal).unwrap();
        assert!(run(&c, TASK, &all[0], DAY).is_err());
    }

    #[test]
    fn a_whole_name_goes_before_a_part_and_id_excludes_find() {
        let c = db();
        let id = task_id(&c, "交租");
        direct(&c, TASK, json!({"action":"done","id":id}));
        let all = calls(&c, TASK, json!({"action":"edit","find":"交租","note":"x"})).unwrap();
        assert_eq!((all.len(), all[0][0]["id"].as_i64()), (1, Some(id)));
        assert!(calls(&c, TASK, json!({"action":"edit","id":id,"find":"跑步","note":"x"})).unwrap_err().contains("只写一个"));
    }

    #[test]
    fn nothing_given_is_dropped_silently() {
        let c = db();
        let id = task_id(&c, "跑步");
        assert_eq!(calls(&c, TASK, json!({"action":"edit","id":id,"note":"未知"})).unwrap()[0][0]["note"], "未知");
        let book = direct(&c, WORK, json!({"kind":"book","action":"add","title":"山"}));
        assert!(tried(&c, WORK, json!({"kind":"book","action":"edit","id":book,"note":"x","again":[]})).unwrap_err().contains("clear"));
        assert!(tried(&c, TASK, json!({"action":"add","name":"反了","group":"家务","start_date":"2027-03-05","due_date":"2027-03-01"})).is_err());
    }

    #[test]
    fn today_is_the_day_it_was_proposed() {
        let c = db();
        for (args, title) in [(json!({"action":"done","find":"早起"}), "早起"), (json!({"action":"log","find":"跑步","amount":5}), "跑步")] {
            let all = calls(&c, TASK, args).unwrap();
            run(&c, TASK, &all[0], "2027-02-17").unwrap();
            assert_eq!(todo::logs(&c, task_id(&c, title)).unwrap()[0].day, DAY);
        }
        assert!(calls(&c, TASK, json!({"action":"done","find":"早起","today":"2027-01-01"})).is_err());
        // a plain one too: the card said which day
        let all = calls(&c, TASK, json!({"action":"done","find":"交租"})).unwrap();
        run(&c, TASK, &all[0], "2027-02-17").unwrap();
        let t = todo::task(&c, task_id(&c, "交租")).unwrap();
        assert_eq!((t.done, records::done_day(&c, &t).as_deref()), (true, Some(DAY)));
    }
}
