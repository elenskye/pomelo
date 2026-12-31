//! Writing 待办, 书影游 and 网址 by hand of an AI: one set of tools (`TASK`, `WORK`, `BOOKMARK`), one set of fields, one
//! code, for 柚子 (youzi/act/record.rs: a card first) and Muse (mcp/write.rs: at once). Rules:
//! - `run` writes one call on the connection given (the caller's transaction), through the modules' own functions: what
//!   is valid is theirs to say. Here: names → records (`find_*`), and nothing dropped silently: an unknown field, or one
//!   that doesn't belong to this action or this type of task, is an error that says so.
//! - A field left out or null stays as it is (some clients send every field, empty ones as null); clearing is said with
//!   `clear`, the fields' names. An empty string or list is an error pointing there.
//! - A record is said by its id. Only 柚子 may say it in words (`find`, `Definition::find`): act/record.rs turns them
//!   into ids before it gets here.

use super::*;
use crate::modules::bookmarks;
use serde_json::Map;

pub const TASK: &str = "pomelo_write_task";
pub const WORK: &str = "pomelo_write_work";
pub const BOOKMARK: &str = "pomelo_write_bookmark";

pub fn is(tool: &str) -> bool {
    [TASK, WORK, BOOKMARK].contains(&tool)
}

// ---------- the tools ----------

/// A tool as its caller lists it.
pub struct Definition {
    pub description: String,
    pub props: Value,
    pub required: &'static [&'static str],
}

/// `kinds`: the 书影游 it may write. `find`: records may be named in words too, and the write is a proposal (柚子).
pub fn definition(tool: &str, kinds: &[Kind], find: bool) -> Option<Definition> {
    let s = |d: &str| json!({ "type": "string", "description": d });
    let n = |d: &str| json!({ "type": "integer", "description": d });
    let one = |of: &[&str], d: &str| json!({ "type": "string", "enum": of, "description": d });
    let bare = json!({ "type": "string" });
    let (what, mut props, required): (&str, Value, &'static [&'static str]) = match tool {
        TASK => (
            "待办：分组 → 目标 → 任务 → 子任务\n- add 新加，edit 只写要改的字段\n- 任务\n  - done 完成、打卡或做完这一次，undone 取消\n  - log 记进度，skip 跳过这一次\n  - 不是今天做的写 day，改完成日用 edit 的 done_date\n- object=log 用 edit 改某次的 day",
            json!({
                "object": one(&["task", "goal", "group", "log"], "默认 task"),
                "action": { "type": "string", "enum": ["add", "edit", "done", "undone", "log", "skip"] },
                "name": s("名称，去掉时间词"),
                "group": bare,
                "goal": bare,
                "parent": s("上一层任务"),
                "note": s("备注，整段换掉"),
                "link": bare,
                "start_date": s("YYYY-MM-DD，任务要有截止"),
                "due_date": s("截止日，重复的不写"),
                "done_date": s("完成日，写了就算做完"),
                "status": one(&["active", "paused", "done"], "目标状态"),
                "review": s("目标复盘"),
                "type": { "type": "string", "enum": ["normal", "repeat", "checkin", "progress"] },
                "repeat": s("daily、weekly:1,3、monthly:1,15、yearly:10-01（每两年加 /2）、every:3d / 2w\n- 做完再过多久 after:3d / 1w / 1m / 1y\n- 打卡只能前两种"),
                "repeat_total": { "type": "integer" },
                "repeat_done": n("做了几次"),
                "repeat_start": s("after 从哪天起"),
                "target": n("进度目标"),
                "unit": bare,
                "amount": n("默认 1"),
                "day": s("哪天，默认今天"),
            }),
            &["action"],
        ),
        WORK if !kinds.is_empty() => (
            "书单、影单、游戏单\n- add 新加，edit 只写要改的字段",
            json!({
                "kind": { "type": "string", "enum": kinds.iter().map(|k| k.key()).collect::<Vec<_>>() },
                "action": { "type": "string", "enum": ["add", "edit"] },
                "title": s("名称，edit 时是新名称"),
                "creator": s("书的作者、影视的导演"),
                "platform": s("游戏的平台"),
                "country": bare,
                "type": bare,
                "status": one(&["todo", "doing", "done", "unmarked"], "想 / 在 / 完 / 待标记（游戏没有）"),
                "rating": n("1～5 星"),
                "year": s("第一次完成的年份"),
                "note": s("备注，整段换掉"),
                "again_add": { "type": "object", "description": "再加一次 {year, rating}" },
                "again": { "type": "array", "items": { "type": "object" }, "description": "重读、重看、周目，整串换掉" },
            }),
            &["kind", "action"],
        ),
        BOOKMARK => (
            "网址收藏夹「一网打尽」\n- add 新加，edit 只写要改的字段",
            json!({
                "object": one(&["link", "folder"], "网址（默认）/ 文件夹"),
                "action": { "type": "string", "enum": ["add", "edit"] },
                "title": s("名称，网址不写就用域名"),
                "url": s("加网址必填"),
                "folder": s("放在或移到哪个文件夹，重名写路径「工作 / 邮箱」\n- 网址必须在文件夹里\n- 文件夹移到最外层，把 folder 写进 clear"),
                "home": { "type": "boolean", "description": "网址放首页" },
            }),
            &["action"],
        ),
        _ => return None,
    };
    props["id"] = n(if find { "要改的编号" } else { "要改的那条的编号，〔task 12〕里的 12" });
    if find {
        props["find"] = s("没有编号时写现在的名称");
    }
    props["clear"] = json!({ "type": "array", "items": { "type": "string" }, "description": "edit 要清空的字段名" });
    Some(Definition { description: format!("{}{what}", if find { "提议新加或改一条" } else { "当场新加或改一条" }), props, required })
}

// ---------- arguments ----------

/// A call's fields: the ones given (null = not given).
pub struct Args {
    pub given: Map<String, Value>,
    pub clear: Vec<String>,
}

impl Args {
    pub fn parse(arguments: &str) -> Result<Args, String> {
        let v: Value = serde_json::from_str(arguments).map_err(|_| "参数不是有效的 JSON".to_string())?;
        let Value::Object(mut given) = v else { return Err("参数要是一个 JSON 对象".into()) };
        given.retain(|_, v| !v.is_null());
        let clear = match given.remove("clear") {
            None => vec![],
            Some(Value::Array(a)) => a.iter().map(|x| x.as_str().map(|s| s.trim().to_string()).ok_or("clear 里要写字段名")).collect::<Result<_, _>>()?,
            Some(_) => return Err("clear 要是一串字段名，比如 [\"note\"]".into()),
        };
        Ok(Args { given, clear })
    }

    /// Only these are known here; these may be cleared.
    pub fn only(&self, what: &str, known: &[&str], clearable: &[&str]) -> Result<(), String> {
        let extra: Vec<&str> = self.given.keys().map(String::as_str).filter(|k| !known.contains(k)).collect();
        if !extra.is_empty() {
            let parent = if extra.contains(&"parent") { "（上一层任务只能在新加时定，不能改）" } else { "" };
            return Err(format!("{what}用不了：{}{parent}。能用的：{}", extra.join("、"), known.join("、")));
        }
        for c in &self.clear {
            if !clearable.contains(&c.as_str()) {
                return Err(if clearable.is_empty() { format!("{what}不能用 clear") } else { format!("{what}不能清空 {c}；能清空的：{}", clearable.join("、")) });
            }
            if self.given.contains_key(c) {
                return Err(format!("{c} 又写了新的又写在 clear 里，只能选一个"));
            }
        }
        Ok(())
    }

    pub fn has(&self, k: &str) -> bool {
        self.given.contains_key(k)
    }

    pub fn text(&self, k: &str) -> Result<Option<String>, String> {
        match self.given.get(k) {
            None => Ok(None),
            Some(Value::String(s)) if s.trim().is_empty() => Err(format!("{k} 是空的：不改就不要写；要清空，把 {k} 写进 clear")),
            Some(Value::String(s)) => Ok(Some(s.trim().to_string())),
            Some(Value::Number(n)) => Ok(Some(n.to_string())),
            Some(_) => Err(format!("{k} 要是文字")),
        }
    }

    pub fn int(&self, k: &str) -> Result<Option<i64>, String> {
        let Some(v) = self.given.get(k) else { return Ok(None) };
        let n = v.as_i64().or_else(|| v.as_f64().filter(|f| f.fract() == 0.0 && f.abs() < 1e15).map(|f| f as i64)).or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()));
        n.map(Some).ok_or_else(|| format!("{k} 要是整数"))
    }

    pub fn choice(&self, k: &str, of: &[&'static str]) -> Result<Option<&'static str>, String> {
        let Some(s) = self.text(k)? else { return Ok(None) };
        of.iter().find(|o| **o == s).map(|o| Some(*o)).ok_or_else(|| format!("{k} 只能是 {}", of.join(" / ")))
    }

    pub fn needed<T>(v: Option<T>, k: &str) -> Result<T, String> {
        v.ok_or_else(|| format!("缺 {k}"))
    }

    pub fn id(&self) -> Result<i64, String> {
        self.int("id")?.ok_or_else(|| "缺 id：先查到那一条，用〔task 12〕里的编号".into())
    }

    /// `[{year, rating}]` as the modules take them.
    fn times(&self, k: &str) -> Result<Option<Vec<Value>>, String> {
        let shape = || format!("{k} 里只能写 year（年份）和 rating（1～5）");
        let list = match self.given.get(k) {
            None => return Ok(None),
            Some(Value::Array(a)) if a.is_empty() => return Err(format!("{k} 是空的：要清空，把 {k} 写进 clear")),
            Some(Value::Array(a)) => a.clone(),
            Some(o @ Value::Object(_)) => vec![o.clone()],
            Some(_) => return Err(shape()),
        };
        list.into_iter()
            .map(|v| {
                let Value::Object(mut given) = v else { return Err(shape()) };
                given.retain(|_, v| !v.is_null());
                if given.is_empty() || given.keys().any(|k| k != "year" && k != "rating") {
                    return Err(shape());
                }
                let one = Args { given, clear: vec![] };
                Ok(json!({ "year": one.text("year")?, "rating": one.int("rating")? }))
            })
            .collect::<Result<_, _>>()
            .map(Some)
    }
}

/// The module's patch from the fields' names here and there: given → its value, cleared → null, else left out.
fn patch(a: &Args, names: &[(&str, &str)], ints: &[&str]) -> Result<Map<String, Value>, String> {
    let mut p = Map::new();
    for (here, there) in names {
        if a.clear.iter().any(|c| c == here) {
            p.insert(there.to_string(), Value::Null);
        } else if ints.contains(here) {
            if let Some(n) = a.int(here)? {
                p.insert(there.to_string(), json!(n));
            }
        } else if let Some(s) = a.text(here)? {
            p.insert(there.to_string(), json!(s));
        }
    }
    Ok(p)
}

fn read_patch<T: serde::de::DeserializeOwned>(p: Map<String, Value>) -> Result<T, String> {
    serde_json::from_value(Value::Object(p)).map_err(|e| format!("参数不对：{e}"))
}

// ---------- writing ----------

/// A write that didn't happen.
pub enum Stop {
    /// Can't be done: why, and how to put it right.
    Bad(String),
    /// Nothing to change.
    Same(String),
}

impl From<String> for Stop {
    fn from(e: String) -> Stop {
        Stop::Bad(e)
    }
}
impl From<&str> for Stop {
    fn from(e: &str) -> Stop {
        Stop::Bad(e.into())
    }
}

/// A write that did: 「新任务「交房租」」 (the undo step and the log), and what is stored now.
pub struct Change {
    pub kind: Kind,
    pub id: i64,
    pub what: String,
    pub text: String,
    /// Worth telling the user: one like it is there already.
    pub note: Option<String>,
}

/// Writes one call. `today`: the day it is for the caller.
pub fn run(c: &Connection, tool: &str, a: &Args, today: &str) -> Result<Change, Stop> {
    match tool {
        TASK => write_task(c, a, today),
        WORK => write_work(c, a),
        BOOKMARK => write_bookmark(c, a),
        _ => Err("没有这个工具".into()),
    }
}

/// The record a call edits (None: it adds one).
pub fn target(tool: &str, a: &Args) -> Result<Option<(Kind, i64)>, String> {
    if a.text("action")?.as_deref() == Some("add") {
        return Ok(None);
    }
    let kind = match tool {
        TASK => a.text("object")?.unwrap_or("task".into()),
        WORK => a.text("kind")?.unwrap_or_default(),
        _ => "bookmark".into(),
    };
    Ok(Some((Kind::parse(&kind).ok_or("不认识的种类")?, a.id()?)))
}

/// `f` changes the record `id`; the same as before → nothing written.
fn changed(c: &Connection, kind: Kind, id: i64, what: String, f: impl FnOnce() -> Result<(), String>) -> Result<Change, Stop> {
    let before = show(c, kind, id, true)?;
    let done = if kind.module() == todo::KEY { Some(todo::done_ids(c)?) } else { None };
    f()?;
    if show(c, kind, id, true)? == before {
        return Err(Stop::Same(format!("没有变化，本来就是这样：\n{}", show(c, kind, id, false)?)));
    }
    stored(c, kind, id, what, done)
}

/// 「已写好…」 with the record as it is, and the tasks that got checked or unchecked along with it.
fn stored(c: &Connection, kind: Kind, id: i64, what: String, done_before: Option<HashSet<i64>>) -> Result<Change, Stop> {
    let mut text = format!("已写好（{what}）：\n{}", show(c, kind, id, false)?);
    if let Some(before) = done_before {
        let after = todo::done_ids(c)?;
        let mut also: Vec<i64> = before.symmetric_difference(&after).copied().filter(|x| !(kind == Kind::Task && *x == id)).collect();
        also.sort_unstable();
        if !also.is_empty() {
            let n = also.len();
            let names = also.iter().take(20).map(|x| Ok(format!("{}{}{}", Kind::Task.tag(*x), name(c, Kind::Task, *x)?, if after.contains(x) { "完成了" } else { "变回没完成" }))).collect::<Result<Vec<_>, String>>()?;
            text.push_str(&format!("\n跟着变的：{}{}", names.join("、"), if n > 20 { format!("……一共 {n} 个") } else { String::new() }));
        }
    }
    Ok(Change { kind, id, what, text, note: None })
}

// ---------- 待办 ----------

pub const TASK_FIELDS: &[(&str, &str)] = &[
    ("name", "title"),
    ("note", "note"),
    ("link", "link"),
    ("start_date", "startDate"),
    ("due_date", "dueDate"),
    ("done_date", "doneOn"),
    ("type", "taskType"),
    ("repeat", "repeatRule"),
    ("repeat_total", "repeatTotal"),
    ("repeat_done", "doneCount"),
    ("repeat_start", "planDate"),
    ("target", "target"),
    ("unit", "unit"),
];
const TASK_INTS: &[&str] = &["repeat_total", "repeat_done", "target"];
pub const GOAL_FIELDS: &[(&str, &str)] = &[("name", "name"), ("status", "status"), ("start_date", "startDate"), ("due_date", "endDate"), ("note", "note"), ("review", "review")];

pub fn known(own: &[(&'static str, &str)], more: &[&'static str]) -> Vec<&'static str> {
    ["object", "action"].into_iter().chain(more.iter().copied()).chain(own.iter().map(|f| f.0)).collect()
}

fn write_task(c: &Connection, a: &Args, today: &str) -> Result<Change, Stop> {
    let object = a.choice("object", &["task", "goal", "group", "log"])?.unwrap_or("task");
    let action = Args::needed(a.choice("action", &["add", "edit", "done", "undone", "log", "skip"])?, "action")?;
    match (object, action) {
        ("task", "add") => add_task(c, a, today),
        ("task", "edit") => edit_task(c, a, today),
        ("task", _) => act_on_task(c, a, action, today),
        ("goal", "add") => {
            a.only("加目标", &known(GOAL_FIELDS, &["group"]), &[])?;
            let mut p = patch(a, GOAL_FIELDS, &[])?;
            a.choice("status", &["active", "paused", "done"])?;
            Args::needed(p.get("name"), "name（目标的名称）")?;
            let group = match a.text("group")? {
                Some(g) => find_group(c, &g)?,
                None => return Err(format!("缺 group（放在哪个分组）；有：{}", group_names(c)?).into()),
            };
            p.insert("groupId".into(), json!(group.id));
            let g = todo::create_goal(c, read_patch(p)?)?;
            stored(c, Kind::Goal, g.id, format!("新目标{}", name(c, Kind::Goal, g.id)?), None)
        }
        ("goal", "edit") => {
            a.only("改目标", &known(GOAL_FIELDS, &["id", "group"]), &["start_date", "due_date", "note", "review"])?;
            let id = a.id()?;
            let mut p = patch(a, GOAL_FIELDS, &[])?;
            a.choice("status", &["active", "paused", "done"])?;
            if let Some(g) = a.text("group")? {
                p.insert("groupId".into(), json!(find_group(c, &g)?.id));
            }
            something(&p)?;
            let p = read_patch(p)?;
            changed(c, Kind::Goal, id, format!("改目标{}", name(c, Kind::Goal, id)?), || todo::update_goal(c, id, p).map(|_| ()))
        }
        ("group", "add") => {
            a.only("加分组", &["object", "action", "name"], &[])?;
            let g = todo::create_group_with(c, &Args::needed(a.text("name")?, "name（分组的名称）")?, None)?;
            stored(c, Kind::Group, g.id, format!("新分组{}", name(c, Kind::Group, g.id)?), None)
        }
        ("group", "edit") => {
            a.only("改分组", &["object", "action", "id", "name"], &[])?;
            let (id, name) = (a.id()?, Args::needed(a.text("name")?, "name（新名称）")?);
            changed(c, Kind::Group, id, format!("改分组{}", super::name(c, Kind::Group, id)?), || todo::update_group(c, id, &name, None).map(|_| ()))
        }
        ("log", "edit") => edit_log(c, a, today),
        ("log", _) => Err("object=log 只能 edit 改日期：新记一次用任务的 done 或 log，删用 pomelo_delete".into()),
        (_, other) => Err(format!("{other} 只给任务；目标做完用 edit 把 status 改成 done").into()),
    }
}

/// An edit that says nothing.
fn something(p: &Map<String, Value>) -> Result<(), String> {
    if p.is_empty() { Err("没说要改什么".into()) } else { Ok(()) }
}

/// The fields given belong to a task of this type (the module would quietly leave them out).
fn fits(a: &Args, ty: todo::TaskType, rule: Option<&str>) -> Result<(), String> {
    use todo::TaskType as T;
    let after = matches!(rule.map(todo::Rule::parse), Some(Ok(todo::Rule::After(..))));
    let no = |fields: &[&str], why: &str| match fields.iter().find(|f| a.has(f)) {
        Some(f) => Err(format!("{f} 用不上：{why}")),
        None => Ok(()),
    };
    match ty {
        T::Normal => no(&["repeat", "repeat_total", "repeat_done", "repeat_start", "target", "unit"], "这是普通任务，要变成别的先写 type（repeat / checkin / progress）"),
        T::Progress => no(&["repeat", "repeat_total", "repeat_done", "repeat_start"], "这是进度任务，只有目标数量、单位和日期"),
        T::Checkin => no(&["repeat_total", "repeat_done", "repeat_start", "target", "unit"], "打卡任务只有规则和起止日期"),
        T::Repeat => {
            no(&["start_date", "due_date"], "重复任务的日期由规则算")?;
            no(&["target", "unit"], "这是重复任务")?;
            if after { no(&["repeat_total", "repeat_done"], "after 规则没有次数") } else { no(&["repeat_start"], "只有 after 规则要写从哪天开始") }
        }
    }
}

fn type_of(a: &Args) -> Result<Option<todo::TaskType>, String> {
    Ok(a.choice("type", &["normal", "repeat", "checkin", "progress"])?.and_then(todo::TaskType::parse))
}

/// The group and goal said (a goal of another group than the one said isn't found).
fn place(c: &Connection, a: &Args) -> Result<(Option<i64>, Option<i64>), String> {
    let group = a.text("group")?.map(|g| find_group(c, &g)).transpose()?.map(|g| g.id);
    let goal = a.text("goal")?.map(|g| find_goal(c, &g, group)).transpose()?.map(|g| g.id);
    Ok((group, goal))
}

fn add_task(c: &Connection, a: &Args, today: &str) -> Result<Change, Stop> {
    a.only("加任务", &known(TASK_FIELDS, &["group", "goal", "parent"]), &[])?;
    let mut p = patch(a, TASK_FIELDS, TASK_INTS)?;
    Args::needed(p.get("title"), "name（任务的标题）")?;
    fits(a, type_of(a)?.unwrap_or_default(), a.text("repeat")?.as_deref())?;
    let (group, goal) = place(c, a)?;
    let sub = match a.text("parent")? {
        Some(word) => {
            p.insert("parentId".into(), json!(find_task(c, &word, group, goal)?.id));
            true
        }
        None => {
            if group.is_none() && goal.is_none() {
                return Err(format!("没说放在哪里：写 group、goal 或 parent。有的分组：{}", group_names(c)?).into());
            }
            p.insert("groupId".into(), json!(group));
            p.insert("goalId".into(), json!(goal));
            false
        }
    };
    let done = todo::done_ids(c)?;
    let t = todo::create_task_on(c, read_patch(p)?, today)?;
    stored(c, Kind::Task, t.id, format!("{}{}", if sub { "新子任务" } else { "新任务" }, name(c, Kind::Task, t.id)?), Some(done))
}

fn edit_task(c: &Connection, a: &Args, today: &str) -> Result<Change, Stop> {
    a.only("改任务", &known(TASK_FIELDS, &["id", "group", "goal"]), &["note", "link", "start_date", "due_date", "done_date", "goal", "repeat_total", "repeat_start", "unit"])?;
    let id = a.id()?;
    let old = todo::task(c, id)?;
    let mut p = patch(a, TASK_FIELDS, TASK_INTS)?;
    let rule = a.text("repeat")?.or(old.repeat_rule);
    let ty = type_of(a)?.unwrap_or(old.task_type);
    fits(a, ty, rule.as_deref())?;
    if a.has("done_date") && !old.done {
        match ty {
            todo::TaskType::Normal => {}
            todo::TaskType::Progress => return Err("进度任务还没记满，没有 done_date：用 log 写 day 和 amount，记满了自动完成".into()),
            _ => return Err("重复、打卡任务还没结束，没有 done_date：用 done 写 day，是这一次哪天做的".into()),
        }
    }
    let (group, goal) = place(c, a)?;
    if let Some(g) = group {
        p.insert("groupId".into(), json!(g));
    }
    // a group alone: out of its goal, unless that goal is in it already (the module goes by the goal first)
    if goal.is_some() {
        p.insert("goalId".into(), json!(goal));
    } else if a.clear.iter().any(|x| x == "goal") || group.is_some_and(|g| g != old.group_id) {
        p.insert("goalId".into(), Value::Null);
    }
    something(&p)?;
    let p = read_patch(p)?;
    changed(c, Kind::Task, id, format!("改任务{}", name(c, Kind::Task, id)?), || todo::update_task_on(c, id, p, today).map(|_| ()))
}

/// Another day for one time it was done (〔log 5〕), and what of its task moves with it.
fn edit_log(c: &Connection, a: &Args, today: &str) -> Result<Change, Stop> {
    a.only("改记录", &["object", "action", "id", "day"], &[])?;
    let id = a.int("id")?.ok_or("缺 id：读到那个任务，用它记录里〔log 5〕的编号")?;
    let day = Args::needed(a.text("day")?, "day（改成哪天）")?;
    let what = format!("改记录{} → {day}", name(c, Kind::Log, id)?);
    let of = |c: &Connection| -> Result<[(&'static str, Option<String>); 2], String> {
        let t = todo::task(c, todo::log(c, id)?.task_id)?;
        Ok([("下一次", next_day(&t)), ("完成时间", done_day(c, &t))])
    };
    let before = of(c)?;
    let mut change = changed(c, Kind::Log, id, what, || todo::move_log(c, id, &day, today))?;
    for ((label, was), (_, now)) in before.into_iter().zip(of(c)?) {
        if let (Some(was), Some(now)) = (was, now) {
            if was != now {
                change.text.push_str(&format!("\n{label}跟着变了：{was} → {now}"));
            }
        }
    }
    Ok(change)
}

fn act_on_task(c: &Connection, a: &Args, action: &str, today: &str) -> Result<Change, Stop> {
    use todo::TaskType as T;
    let more: &[&str] = match action {
        "log" => &["object", "action", "id", "amount", "day"],
        "skip" => &["object", "action", "id"],
        "done" => &["object", "action", "id", "day", "done_date"],
        _ => &["object", "action", "id", "day"],
    };
    a.only(action, more, &[])?;
    let id = a.id()?;
    let (t, view) = (todo::task(c, id)?, todo::task_view(c, id)?);
    // (done_date: meant as the day)
    let day = match (a.text("day")?, a.text("done_date")?) {
        (Some(d), Some(other)) if d != other => return Err("day 和 done_date 不一样，只写 day".into()),
        (d, other) => d.or(other),
    };
    common::check_date(&day, "日期")?;
    let name = name(c, Kind::Task, id)?;
    let on = day.clone().unwrap_or_else(|| today.to_string());
    let when = if on == today { String::new() } else { format!("（{on}）") };
    match (action, t.task_type) {
        ("log", T::Progress) => {
            let n = a.int("amount")?.unwrap_or(1);
            changed(c, Kind::Task, id, format!("记进度{name} +{n}{when}"), || todo::log_on(c, id, &on, n, today))
        }
        ("log", _) => Err("log 只给进度任务；打卡、重复任务用 done".into()),
        ("skip", _) => changed(c, Kind::Task, id, format!("跳过一次{name}"), || todo::skip_on(c, id, today)),
        // over already: no day, nothing to do (it keeps its own); a day is when it was done
        ("done", _) if t.done && day.is_none() => changed(c, Kind::Task, id, format!("完成{name}"), || Ok(())),
        ("done", T::Normal | T::Repeat | T::Progress) if t.done => changed(c, Kind::Task, id, format!("改完成日{name} → {on}"), || todo::set_done_day(c, id, true, Some(&on), today)),
        ("done", T::Progress) => Err("进度任务用 log 记数量，记满了自动完成；不是今天的写 day".into()),
        // checking a day twice would uncheck it (the module's toggle): only when it isn't as asked yet
        (_, T::Checkin) => {
            let that_day = todo::logs(c, id)?.into_iter().filter(|l| l.day == on).collect::<Vec<_>>();
            let checked = !that_day.is_empty();
            // what was logged while it was a 进度任务 would all go at once
            if action == "undone" && that_day.len() > 1 {
                return Err(format!("{on} 有 {} 条记录（{}），取消打卡会一起删掉：问 Elen 要删哪条，用 pomelo_delete 删", that_day.len(), that_day.iter().map(|l| format!("{}+{}", Kind::Log.tag(l.id), l.amount)).collect::<Vec<_>>().join("、")).into());
            }
            // over, and nothing to fill in on that day: it is meant as the 完成日
            if action == "done" && t.done && (checked || todo::check_scheduled(&t, &on).is_err()) {
                return Err("打卡任务已经结束，done 只补没打的那天：改完成日用 edit 写 done_date".into());
            }
            let what = format!("{}{name}{when}", if action == "done" { "打卡" } else { "取消打卡" });
            changed(c, Kind::Task, id, what, || if checked == (action == "done") { Ok(()) } else if on == today && action == "undone" { todo::set_done_on(c, id, false, today) } else { todo::log_on(c, id, &on, 1, today) })
        }
        ("undone", _) if day.is_some() => Err("undone 的 day 只给打卡任务；重复任务做错了的那一次，用 pomelo_delete 删它的记录".into()),
        ("done", T::Repeat) => changed(c, Kind::Task, id, format!("完成这一次{name}{when}"), || todo::set_done_day(c, id, true, Some(&on), today)),
        ("undone", T::Repeat) if !t.done => Err("这个重复任务还没结束，没有可以取消的；做错了的那一次，在它的记录里找到〔log …〕，用 pomelo_delete 删".into()),
        ("undone", T::Repeat) if t.repeat_total.is_some_and(|n| view.count >= n) => Err(format!("已经做满 {} 次，直接打开会多出一次：做错了的那一次，在它的记录里找到〔log …〕，用 pomelo_delete 删", view.count).into()),
        ("done", _) => changed(c, Kind::Task, id, format!("完成{name}{when}"), || todo::set_done_day(c, id, true, day.as_deref(), today)),
        _ => changed(c, Kind::Task, id, format!("取消完成{name}"), || todo::set_done_on(c, id, false, today)),
    }
}

// ---------- 书影游 ----------

fn write_work(c: &Connection, a: &Args) -> Result<Change, Stop> {
    let kind = Args::needed(a.choice("kind", &["book", "film", "game"])?, "kind")?;
    let kind = Kind::parse(kind).unwrap_or(Kind::Book);
    let add = Args::needed(a.choice("action", &["add", "edit"])?, "action")? == "add";
    // (field here, the module's)
    let mut names = vec![("title", "title"), ("country", "country"), ("status", "status"), ("rating", "rating"), ("year", "finishedYear"), ("note", "note")];
    match kind {
        Kind::Book => names.push(("creator", "author")),
        Kind::Film => names.push(("creator", "director")),
        _ => {}
    }
    let times = if kind == Kind::Game { "replays" } else { "rereads" };
    let mut fields = vec!["kind", "action", "type", "again", "again_add"];
    fields.extend(names.iter().map(|n| n.0));
    let mut clearable = vec!["country", "type", "rating", "year", "note", "again"];
    if kind == Kind::Game {
        fields.push("platform");
        clearable.push("platform");
    } else {
        clearable.push("creator");
    }
    if !add {
        fields.push("id");
    }
    a.only(&format!("{}{}", if add { "加" } else { "改" }, kind.label()), &fields, if add { &[] } else { &clearable })?;
    a.choice("status", if kind == Kind::Game { &["todo", "doing", "done"] } else { &["todo", "doing", "done", "unmarked"] })?;
    let mut p = patch(a, &names, &["rating"])?;
    for (here, there, module, what) in [("type", "kindId", kind.module(), "类型"), ("platform", "platformId", games::PLATFORMS, "平台")] {
        if a.clear.iter().any(|x| x == here) {
            p.insert(there.into(), Value::Null);
        } else if let Some(word) = a.text(here)? {
            p.insert(there.into(), json!(find_type(c, module, &word, what)?));
        }
    }
    let id = if add { None } else { Some(a.id()?) };
    let old = id.map(|id| work(c, kind, id)).transpose()?;
    match (a.times("again")?, a.times("again_add")?) {
        (Some(_), Some(_)) => return Err("again 和 again_add 只能写一个".into()),
        (Some(all), None) => {
            p.insert(times.into(), json!(all));
        }
        (None, Some(one)) => {
            if a.clear.iter().any(|x| x == "again") {
                return Err("again_add 和清空 again 只能选一个".into());
            }
            let mut all: Vec<Value> = old.iter().flat_map(|w| &w.again).map(|r| json!(r)).collect();
            all.extend(one);
            p.insert(times.into(), json!(all));
        }
        (None, None) if a.clear.iter().any(|x| x == "again") => {
            p.insert(times.into(), json!([]));
        }
        _ => {}
    }
    let Some(id) = id else {
        Args::needed(p.get("title"), "title（名称）")?;
        let id = match kind {
            Kind::Book => books::create(c, read_patch(p)?)?.id,
            Kind::Film => films::create(c, read_patch(p)?)?.id,
            _ => games::create(c, read_patch(p)?)?.id,
        };
        let mut done = stored(c, kind, id, format!("新{}{}", kind.label(), name(c, kind, id)?), None)?;
        // the modules take two of one name: it is said, not refused
        let title = common::norm(&work(c, kind, id)?.title);
        let twins: Vec<String> = works(c, kind, None)?.into_iter().filter(|w| w.id != id && !title.is_empty() && common::norm(&w.title) == title).map(|w| format!("{}《{}》{}", kind.tag(w.id), w.title, w.by.map(|b| format!("（{b}）")).unwrap_or_default())).collect();
        if !twins.is_empty() {
            done.note = Some(format!("单子里本来就有同名的：{}", twins.join("、")));
        }
        return Ok(done);
    };
    something(&p)?;
    changed(c, kind, id, format!("改{}{}", kind.label(), name(c, kind, id)?), || match kind {
        Kind::Book => books::update(c, id, read_patch(p)?).map(|_| ()),
        Kind::Film => films::update(c, id, read_patch(p)?).map(|_| ()),
        _ => games::update(c, id, read_patch(p)?).map(|_| ()),
    })
}


// ---------- 一网打尽 ----------

/// The same address: a slash at the end aside.
fn same_url(a: &str, b: &str) -> bool {
    a.trim_end_matches('/') == b.trim_end_matches('/')
}

fn write_bookmark(c: &Connection, a: &Args) -> Result<Change, Stop> {
    let add = Args::needed(a.choice("action", &["add", "edit"])?, "action")? == "add";
    let said = a.choice("object", &["link", "folder"])?;
    let old = if add { None } else { Some(bookmarks::get(c, a.id()?)?) };
    let folder = old.as_ref().map_or(said == Some("folder"), |b| b.is_folder());
    if !add && said.is_some_and(|s| (s == "folder") != folder) {
        return Err(format!("编号 {} 是{}", a.id()?, if folder { "文件夹" } else { "网址" }).into());
    }
    let mut fields = vec!["object", "action", "title", "folder"];
    if !folder {
        fields.extend(["url", "home"]);
    }
    if !add {
        fields.push("id");
    }
    let what = if folder { "文件夹" } else { "网址" };
    a.only(&format!("{}{what}", if add { "加" } else { "改" }), &fields, if !add && folder { &["folder"] } else { &[] })?;
    let title = a.text("title")?;
    let url = a.text("url")?.map(|u| bookmarks::normalize_url(&u)).transpose()?;
    let home = a.given.get("home").map(|v| v.as_bool().ok_or("home 要是 true 或 false")).transpose()?;
    let into = a.text("folder")?.map(|f| find_folder(c, &f)).transpose()?;
    let note = match &url {
        Some(u) => {
            let all = bookmarks::list(c)?;
            let twins: Vec<String> = bookmarks::in_order(&all).into_iter().filter(|(b, _)| !b.is_folder() && same_url(&b.url, u) && old.as_ref().is_none_or(|o| o.id != b.id)).map(|(b, path)| format!("{}{}（在 {}）", Kind::Bookmark.tag(b.id), b.title, path.join(" / "))).collect();
            (!twins.is_empty()).then(|| format!("这个网址本来就有：{}", twins.join("、")))
        }
        None => None,
    };
    let mut done = match old {
        None => {
            if folder {
                Args::needed(title.as_ref(), "title（文件夹的名称）")?;
            } else {
                Args::needed(url.as_ref(), "url（网址）")?;
                if into.is_none() {
                    return Err(format!("缺 folder（放在哪个文件夹）；有：{}", folder_names(c)?).into());
                }
            }
            let new = bookmarks::NewBookmark { parent_id: into, kind: if folder { "folder" } else { "link" }.into(), title: title.unwrap_or_default(), url: url.unwrap_or_default(), on_home: home.unwrap_or(false) };
            let b = bookmarks::create(c, new)?;
            stored(c, Kind::Bookmark, b.id, format!("新{what}{}", name(c, Kind::Bookmark, b.id)?), None)?
        }
        Some(b) => {
            let to_top = a.clear.iter().any(|x| x == "folder");
            if title.is_none() && url.is_none() && home.is_none() && into.is_none() && !to_top {
                return Err("没说要改什么".into());
            }
            let patch = bookmarks::BookmarkPatch { title, url, on_home: home };
            changed(c, Kind::Bookmark, b.id, format!("改{what}{}", name(c, Kind::Bookmark, b.id)?), || {
                bookmarks::update(c, b.id, patch)?;
                // already there: keeps its place among the others
                let parent = if to_top { None } else { into.or(b.parent_id) };
                if parent == b.parent_id { Ok(()) } else { bookmarks::place(c, &[b.id], parent, None) }
            })?
        }
    };
    done.note = note;
    Ok(done)
}
