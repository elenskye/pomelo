//! Deleting records of any module: the model gives conditions (Rust finds what they fit) or names records one by one; the card lists every one and what goes along; one undo step.

use super::make::Plan;
use super::*;
use crate::modules::common::{check_date, err};
use crate::modules::{articles, custom::{self, Template}, notes, tags};
use crate::records::{self, Kind};
use std::collections::BTreeMap;

pub const TOOL: &str = "pomelo_delete";

/// What one card item deletes (stored as its input).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Doom {
    pub items: Vec<One>,
    /// The model picked them itself, one by one (the card says so); else a condition found them.
    #[serde(default)]
    pub judged: bool,
    /// What goes along or changes with them, a line each.
    #[serde(default)]
    pub notes: Vec<String>,
    /// All of it as stored when proposed, hashed: confirming deletes only that.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub print: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub module: String,
}

/// One record on the card.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct One {
    pub kind: String,
    pub id: i64,
    pub title: String,
    /// The model's reason (`judged`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// 「连 3 个子任务」
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub along: Option<String>,
}

const LIMIT: usize = 200;
const CATEGORIES: &[(&str, &str)] = &[
    ("books", "books"), ("films", "films"), ("games", "games"), ("game_platform", "games"),
    ("drawing", "drawing"), ("packing", "packing"), ("fin_out", "finance"), ("fin_in", "finance"), ("job_channel", "jobs"),
];

fn category(s: &str) -> Option<(&'static str, &'static str)> {
    let key = match s {
        "书" | "书单" | "摸鱼读读" => "books", "影视" | "影单" | "好奇看看" => "films",
        "游戏" | "玩物有志" => "games", "平台" | "游戏平台" => "game_platform",
        "绘画" | "随意画画" => "drawing", "出行" | "出门走走" => "packing",
        "支出" | "支出分类" => "fin_out", "收入" | "收入分类" => "fin_in", "渠道" | "投递渠道" | "投石问路" => "job_channel",
        _ => s,
    };
    CATEGORIES.iter().find(|(k, _)| *k == key).copied()
}

fn scope<'a>(kind: &str, name: &str, made: &'a [data::Made]) -> Result<&'a str, String> {
    let template = match kind {
        "note_tag" => return Ok("notes"),
        "article_tag" => return Ok("articles"),
        "category" => {
            if let Some((_, owner)) = category(name) { return Ok(owner); }
            Some(Template::Progress)
        }
        "module" => None,
        "list_field" | "list_item" => Some(Template::List),
        "progress_course" | "progress_lesson" => Some(Template::Progress),
        _ => return Kind::parse(kind).map(Kind::module).ok_or_else(|| "kind 要选工具列出的种类".into()),
    };
    let m = made.iter().find(|m| m.name == name && template.is_none_or(|t| t == m.template));
    if m.is_none() && kind == "progress_lesson" {
        if let Some((module, _)) = name.split_once('/') { return scope("progress_course", module, made); }
    }
    m.map(|m| m.key.as_str()).ok_or_else(|| if kind == "category" {
        "in 要写 books、films、games、游戏平台、绘画、出行、支出、收入、渠道或进度模块名".into()
    } else { "in 要写对应的自建模块全名".into() })
}

pub fn module_for<'a>(access: &'a Access, args: &Value) -> Result<&'a str, String> {
    scope(args["kind"].as_str().unwrap_or(""), args["in"].as_str().unwrap_or("").trim(), &access.made)
}

pub fn properties(keys: &[&str], mcp: bool) -> Value {
    let s = |d: &str| json!({"type":"string","description":d});
    let allowed: Vec<_> = keys.iter().filter_map(|key| Kind::parse(key)).flat_map(filters).collect();
    let mut filters = json!({"text":s("名称或备注含有的字"), "all":{"type":"boolean","description":"无其他条件时填 true"}});
    if allowed.contains(&"from") {
        filters["from"] = s("起日（含），任务按截止日");
        filters["to"] = s("止日（含）");
    }
    if allowed.contains(&"done_from") {
        filters["done_from"] = s("任务完成日的起日（含），没做完的不算");
        filters["done_to"] = s("完成日的止日（含）");
    }
    if allowed.contains(&"type") {
        filters["type"] = s("分类或类型名，网址 link/folder");
    }
    if allowed.contains(&"status") {
        filters["status"] = s(if mcp { "目标 active/paused/done，任务 todo/done，书影游 todo/doing/done" } else { "任务 todo/done，书影游课节 todo/doing/done，投递状态名，收支 normal/refund" });
    }
    if allowed.contains(&"min") {
        filters["min"] = json!({"type":"number","description":"最少（元）"});
        filters["max"] = json!({"type":"number","description":"最多（元）"});
        filters["flow"] = json!({"type":"string","enum":["out","in"]});
    }
    let mut props = json!({
        "kind":{"type":"string","enum":keys},
        "where":{"type":"object","properties":filters,"additionalProperties":false},
        "items":{"type":"array","maxItems":LIMIT,"items":{"type":"object","properties":{"id":{"type":"integer"},"why":s("判断理由")},"required":["id","why"],"additionalProperties":false}}
    });
    if [Kind::Goal, Kind::Task, Kind::Log, Kind::Bookmark, Kind::Lesson, Kind::TemplateItem, Kind::TripItem, Kind::Category, Kind::Custom, Kind::Field, Kind::Item, Kind::Step, Kind::Plan].into_iter().any(|k| keys.contains(&k.key())) {
        props["in"] = s(if mcp { "分组或目标名、记录所属任务名、文件夹名" } else { "分组或目标、任务、课程、模板、出行、文件夹、自建模块或模块/课程全名，category 写所属模块或收入/支出/平台/渠道" });
    }
    if mcp {
        props["confirm"] = s("Elen 同意后的确认码");
    } else {
        props["replace"] = s(REPLACE);
        if keys.iter().any(|k| k.ends_with("_tag")) {
            props["items"]["items"]["properties"]["id"] = json!({"type":["integer","string"],"description":"编号，标签写全名"});
        }
    }
    props
}

pub fn definition(access: &Access) -> Option<Value> {
    let made = |t| access.made.iter().any(|m| m.template == t && access.allows(&m.key));
    let mut keys: Vec<_> = Kind::ALL.into_iter().filter(|k| match k {
        Kind::Custom => made(Template::List) || made(Template::Progress),
        Kind::Field | Kind::Item => made(Template::List),
        Kind::Plan | Kind::Step => made(Template::Progress),
        Kind::Category => made(Template::Progress) || CATEGORIES.iter().any(|(_, m)| access.allows(data::cloud_key(m, "category"))),
        _ => access.allows(data::cloud_key(k.module(), k.key())),
    }).map(Kind::key).collect();
    if access.allows("notes") { keys.push("note_tag"); }
    if access.allows("articles") { keys.push("article_tag"); }
    if keys.is_empty() { return None; }
    Some(json!({"type":"function","function":{"name":TOOL,
        "description":"提议删除一批，列清单等确认\n- where 条件同时满足，或 items 逐条说明理由\n- 自建模块及其内容、category 必填 in\n- 标签用 text 写全名，保留正文；文章只移到废纸篓",
        "parameters":{"type":"object","properties":properties(&keys, false),"required":["kind"],"additionalProperties":false}
    }}))
}

fn word<'a>(v: &'a Value, field: &str) -> Result<&'a str, String> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| format!("{field} 要写非空文字"))
}

fn only(v: &Value, what: &str, keys: &[&str]) -> Result<(), String> {
    let fields = v.as_object().ok_or_else(|| format!("{what} 要写成对象"))?;
    for k in fields.keys() {
        if !keys.contains(&k.as_str()) { return Err(format!("{what} 用不了 {k}，可用：{}", keys.join("、"))); }
    }
    Ok(())
}

fn limit(n: usize) -> Result<(), String> {
    if n > LIMIT { return Err(format!("一次最多 {LIMIT} 条，请缩小条件")); }
    if n == 0 { return Err("items 里至少点名一条".into()); }
    Ok(())
}

fn filters(k: Kind) -> Vec<&'static str> {
    use Kind::*;
    let mut fields = vec!["text", "all"];
    if matches!(k, Goal | Task | Log | Fixed | Entry | Trip | Note | Article | Day | Job) { fields.extend(["from", "to"]); }
    if k == Task { fields.extend(["done_from", "done_to"]); }
    if matches!(k, Task | Book | Film | Game | Account | Fixed | Entry | Job | Lesson | TemplateItem | TripItem | Day | Bookmark | Step | Field) { fields.push("type"); }
    if matches!(k, Task | Goal | Book | Film | Game | Account | Fixed | Job | Lesson | Step | TripItem | Article | Entry) { fields.push("status"); }
    if matches!(k, Fixed | Entry) { fields.extend(["flow", "min", "max"]); }
    fields
}

fn conditions(a: &Value, fields: &[&str]) -> Result<(), String> {
    only(a, "删除", &["kind", "in", "where", "items"])?;
    match (a.get("where"), a.get("items")) {
        (Some(w), None) => {
            only(w, "这个 kind 的 where", fields)?;
            if w.get("all").is_some() && (w["all"] != true || w.as_object().unwrap().len() != 1) {
                return Err("all 只在没有其他条件时单独写 true".into());
            }
            if w.as_object().unwrap().is_empty() { return Err("请写 where 条件，确实要全删才写 all:true".into()); }
        }
        (None, Some(items)) => {
            let items = items.as_array().ok_or("items 要写成 [{id,why}]")?;
            limit(items.len())?;
            for one in items {
                only(one, "items 每条", &["id", "why"])?;
                word(&one["why"], "why")?;
            }
        }
        _ => return Err("where 和 items 必须二选一".into()),
    }
    Ok(())
}

// A name must identify a single parent. No fuzzy guesses for a destructive scope.
fn parent(c: &Connection, sql: &str, name: &str) -> Result<(String, i64), String> {
    let mut s = c.prepare(sql).map_err(err)?;
    let rows = s.query_map([name], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?.collect::<Result<Vec<_>, _>>().map_err(err)?;
    match rows.len() {
        1 => Ok(rows.into_iter().next().unwrap()),
        0 => Err(format!("找不到范围「{name}」，in 要写全名")),
        _ => Err(format!("范围「{name}」有重名，请先查询再用 items 点名")),
    }
}

/// Both callers use the same filters. Only fixed column names and integer ids enter SQL.
pub fn find(c: &Connection, k: Kind, a: &Value) -> Result<Vec<One>, String> {
    use Kind::*;
    conditions(a, &filters(k))?;
    let within = a.get("in").map(|v| word(v, "in")).transpose()?;
    let w = &a["where"];
    let mut clauses = vec!["1".to_string()];
    let mut params = Vec::<String>::new();
    if k == Article { clauses.push("sealed IS NULL AND trashed_at IS NULL".into()); }
    if matches!(k, Custom | Field | Item | Plan | Step | Category) {
        let name = within.ok_or("这个 kind 必须用 in 写所属模块名")?;
        let made = data::made(c);
        let owner = scope(k.key(), name, &made)?;
        if k == Category {
            params.push(category(name).map_or(owner, |x| x.0).to_string());
            clauses.push("module=?".into());
        } else {
            let (_, id) = custom::parse_key(owner).ok_or("找不到自建模块")?;
            clauses.push(match k {
                Custom => format!("id={id}"),
                Step if !made.iter().any(|m| m.name == name && m.key == owner) => {
                    let (_, course) = name.split_once('/').ok_or("in 要写模块/课程")?;
                    let sql = format!("SELECT 'course_id',id FROM progress_courses WHERE module_id={id} AND name=?1");
                    let (_, course_id) = parent(c, &sql, course)?;
                    format!("course_id={course_id}")
                }
                Step => format!("course_id IN (SELECT id FROM progress_courses WHERE module_id={id})"),
                _ => format!("module_id={id}"),
            });
        }
    } else if let Some(name) = within {
        let sql = match k {
            Goal => "SELECT 'group_id',id FROM todo_groups WHERE name=?1",
            Task => "SELECT 'group_id',id FROM todo_groups WHERE name=?1 UNION ALL SELECT 'goal_id',id FROM todo_goals WHERE name=?1",
            Log => "SELECT 'task_id',id FROM todo_tasks WHERE title=?1",
            Lesson => "SELECT 'course_id',id FROM drawing_courses WHERE name=?1",
            TemplateItem => "SELECT 'template_id',id FROM packing_templates WHERE name=?1",
            TripItem => "SELECT 'trip_id',id FROM trips WHERE name=?1",
            Bookmark => "SELECT 'parent_id',id FROM bookmarks WHERE kind='folder' AND title=?1",
            _ => return Err(format!("{}用不了 in，请去掉它，改用 where 或 items", k.label())),
        };
        let (col, id) = parent(c, sql, name)?;
        clauses.push(format!("{col}={id}"));
    }
    let mut reasons = BTreeMap::new();
    if let Some(items) = a["items"].as_array() {
        for item in items {
            let id = item["id"].as_i64().ok_or("id 要写查询里的整数编号")?;
            if reasons.insert(id, word(&item["why"], "why")?.to_string()).is_some() { return Err(format!("编号 {id} 重复，请只写一次")); }
        }
        clauses.push(format!("id IN ({})", reasons.keys().map(i64::to_string).collect::<Vec<_>>().join(",")));
    }
    if let Some(v) = w.get("text") {
        let text = word(v, "text")?;
        let cols = match k {
            Task | Book | Film | Game | Lesson | Step => "title,note",
            Log => "(SELECT title FROM todo_tasks WHERE todo_tasks.id=todo_logs.task_id)",
            Entry => "note", Job => "company,position,note", Note => "content", Article => "title", Bookmark => "title,url",
            Group | Status | Custom | Item | Field | Category => "name",
            _ => "name,note",
        };
        clauses.push(format!("({})", cols.split(',').map(|col| {
            params.push(text.into());
            format!("instr(lower({col}),lower(?))>0")
        }).collect::<Vec<_>>().join(" OR ")));
    }
    if let Some(v) = w.get("type") {
        let col = match k {
            Task => "task_type", Day | Account | Bookmark => "kind", Field => "type",
            _ => "(SELECT name FROM kinds WHERE id=kind_id)",
        };
        clauses.push(format!("{col}=?"));
        params.push(word(v, "type")?.into());
    }
    let between = |first: &str, last: &str| -> Result<[Option<String>; 2], String> {
        let day = |field: &str| { let d = w.get(field).map(|v| word(v, field).map(str::to_owned)).transpose()?; check_date(&d, field)?; Ok::<_, String>(d) };
        let (l, r) = (day(first)?, day(last)?);
        if matches!((&l, &r), (Some(l), Some(r)) if l > r) { return Err(format!("{first} 不能晚于 {last}")); }
        Ok([l, r])
    };
    let [from, to] = between("from", "to")?;
    // the task's own completion, whatever its type (one time of a repeat still going is a record, not this)
    for (op, d) in [">=", "<="].into_iter().zip(between("done_from", "done_to")?) {
        if let Some(d) = d { clauses.push(format!("done=1 AND date(done_at,'localtime'){op}?")); params.push(d); }
    }
    let status = w.get("status").map(|v| word(v, "status")).transpose()?;
    if k == Job && (status.is_some() || from.is_some() || to.is_some()) {
        let statuses = jobs::statuses(c)?;
        let jobs = jobs::jobs(c, &todo::today(c)?)?;
        let ids: Vec<_> = jobs.iter().filter(|j| {
            status.is_none_or(|s| statuses.iter().any(|st| Some(st.id) == j.status_id && st.name == s))
                && from.as_ref().is_none_or(|d| j.applied_on.as_ref().is_some_and(|v| v >= d))
                && to.as_ref().is_none_or(|d| j.applied_on.as_ref().is_some_and(|v| v <= d))
        }).map(|j| j.id.to_string()).collect();
        clauses.push(format!("id IN ({})", ids.join(",")));
    } else {
        let day = match k {
            Goal => "end_date", Task => "due_date", Fixed => "next_day", Trip => "depart_on", Day => "date",
            Note | Article => "date(created_at,'localtime')", _ => "day",
        };
        for (op, d) in [(">=", from), ("<=", to)] {
            if let Some(d) = d { clauses.push(format!("{day}{op}?")); params.push(d); }
        }
        if let Some(s) = status {
            let col = match k {
                Task => "CASE done WHEN 1 THEN 'done' ELSE 'todo' END",
                Account => "CASE closed WHEN 1 THEN 'closed' ELSE 'open' END",
                Fixed => "CASE stopped WHEN 1 THEN 'stopped' ELSE 'active' END",
                TripItem => "CASE packed WHEN 1 THEN 'packed' ELSE 'unpacked' END",
                Article => "CASE archived WHEN 1 THEN 'archived' ELSE 'active' END",
                Entry => "CASE is_refund WHEN 1 THEN 'refund' ELSE 'normal' END",
                _ => "status",
            };
            clauses.push(format!("{col}=?"));
            params.push(s.into());
        }
    }
    if let Some(v) = w.get("flow") {
        if v != "out" && v != "in" { return Err("flow 只能写 out 或 in".into()); }
        clauses.push("flow=?".into());
        params.push(v.as_str().unwrap().into());
    }
    for (field, op) in [("min", ">="), ("max", "<=")] {
        if w.get(field).is_some() {
            let cents = make::cents(w, field).filter(|x| *x >= 0).ok_or_else(|| format!("{field} 要写非负金额（元）"))?;
            clauses.push(format!("amount{op}{cents}"));
        }
    }
    let mut stmt = c.prepare(&format!("SELECT id FROM {} WHERE {} ORDER BY id LIMIT {}", k.table(), clauses.join(" AND "), LIMIT+1)).map_err(err)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(params), |r| r.get::<_, i64>(0)).map_err(err)?;
    let mut found = vec![];
    for row in rows {
        let id = row.map_err(err)?;
        found.push(One { kind: k.key().into(), id, why: reasons.remove(&id), ..Default::default() });
    }
    if let Some(id) = reasons.keys().next() { return Err(format!("范围内找不到可删的{}，请重新查询编号和范围", k.tag(*id))); }
    if found.is_empty() { return Err(format!("没找到符合条件的{}（范围：{}，条件：{w}），请核对范围和条件", k.label(), within.unwrap_or("全部"))); }
    limit(found.len())?;
    Ok(found)
}

fn find_tags(c: &Connection, key: &str, a: &Value) -> Result<Vec<One>, String> {
    conditions(a, &["text", "all"])?;
    if a.get("in").is_some() { return Err("标签用不了 in，请用 where.text 写标签全名".into()); }
    let mut names = BTreeMap::new();
    if let Some(items) = a["items"].as_array() {
        for item in items {
            let tag = tags::clean_tag(word(&item["id"], "标签 id")?)?;
            if names.insert(tag, Some(word(&item["why"], "why")?.to_string())).is_some() { return Err("标签重复，请只写一次".into()); }
        }
    } else if let Some(text) = a["where"].get("text") {
        names.insert(tags::clean_tag(word(text, "text")?)?, None);
    } else {
        let t = if key == "article_tag" { &articles::TABLES } else { &notes::TABLES };
        let mut s = c.prepare(&format!("SELECT DISTINCT tag FROM {} ORDER BY tag LIMIT {}", t.tags, LIMIT+1)).map_err(err)?;
        for row in s.query_map([], |r| r.get(0)).map_err(err)? { names.insert(row.map_err(err)?, None); }
    }
    if names.is_empty() { return Err("没有找到可删除的标签".into()); }
    limit(names.len())?;
    let mut items: Vec<One> = vec![];
    for (title, why) in names {
        if items.iter().any(|x| tags::under(&title, &x.title)) { continue; }
        items.push(One { kind: key.into(), title, why, ..Default::default() });
    }
    Ok(items)
}

impl Doom {
    pub fn title(&self) -> String {
        let first = &self.items[0];
        let n = self.items.len();
        if n == 1 { return first.title.clone(); }
        let unit = match first.kind.as_str() {
            "entry" => "笔收支", "fixed" => "笔固定收支", "book" => "本书", "film" => "部影视", "game" => "个游戏",
            "note" => "条笔记", "article" => "篇文章", "note_tag" | "article_tag" => "个标签", "job" => "条投递",
            "bookmark" => "项网址和文件夹", "trip_item" | "template_item" => "件物品", "log" => "条任务记录",
            _ => return format!("{n} 个{}", Kind::parse(&first.kind).unwrap().label()),
        };
        format!("{n} {unit}")
    }

    fn snapshot(&mut self, c: &Connection) -> Result<Option<records::Doomed>, String> {
        let first = self.items.first().ok_or("至少勾上一条要删除的记录")?;
        if matches!(first.kind.as_str(), "note_tag" | "article_tag") {
            self.print = records::doom::tag_print(c, first.kind == "article_tag", &mut self.items)?;
            self.notes = vec!["只去掉标签和子标签，保留内容".into()];
            return Ok(None);
        }
        let k = Kind::parse(&first.kind).ok_or("不认识这个种类")?;
        let ids: Vec<_> = self.items.iter().map(|x| (k, x.id)).collect();
        let mut d = records::doomed(c, &ids)?;
        self.print = std::mem::take(&mut d.print);
        self.notes = std::mem::take(&mut d.notes);
        let mut items = std::mem::take(&mut d.items);
        if self.judged {
            for one in &mut items { one.why = self.items.iter().find(|x| x.id == one.id).and_then(|x| x.why.clone()); }
        }
        self.items = items;
        Ok(Some(d))
    }

    /// The notes when `skip` are kept.
    pub fn notes_without(mut self, c: &Connection, skip: &[i64]) -> Result<Vec<String>, String> {
        self.items = std::mem::take(&mut self.items).into_iter().enumerate().filter_map(|(i, x)| (!skip.contains(&(i as i64))).then_some(x)).collect();
        if self.items.is_empty() { return Ok(vec![]); }
        self.snapshot(c)?;
        Ok(self.notes)
    }

    pub fn write(&mut self, c: &Connection, skip: &[i64]) -> Result<ops::Written, String> {
        const MOVED: &str = "有改动，重新让柚子提一次";
        let print = self.print.clone();
        let mut d = self.snapshot(c).map_err(|_| MOVED)?;
        if self.print != print { return Err(MOVED.into()); }
        // Validate even the unticked rows, then describe exactly what will be written.
        if !skip.is_empty() {
            if skip.iter().any(|&i| i < 0 || i as usize >= self.items.len()) { return Err("跳过的记录不在卡片里".into()); }
            self.items = std::mem::take(&mut self.items).into_iter().enumerate().filter_map(|(i, x)| (!skip.contains(&(i as i64))).then_some(x)).collect();
            d = self.snapshot(c)?;
        }
        if let Some(d) = d {
            records::delete(c, &d)?;
        } else {
            for one in &self.items {
                let (_, kept) = if one.kind == "article_tag" { articles::delete_tag(c, &one.title, false, None)? } else { notes::delete_tag(c, &one.title, false)? };
                if kept > 0 { return Err(format!("去掉「#{}」后有 {kept} 条笔记会变空，请先补上正文", one.title)); }
            }
        }
        let first = &self.items[0];
        Ok(ops::Written { module: self.module.clone(), kind: "deleted".into(), id: first.id, parent: None, day: None, gone: false, before: Some(json!(first).to_string()) })
    }
}

pub fn plan(c: &Connection, a: &Value, _question: &str, _today: &str) -> Result<Plan, String> {
    let key = word(&a["kind"], "kind")?;
    let module = scope(key, a["in"].as_str().unwrap_or("").trim(), &data::made(c))?.to_string();
    let items = match Kind::parse(key) {
        Some(k) => find(c, k, a)?,
        None => find_tags(c, key, a)?,
    };
    let mut d = Doom { items, module, judged: a.get("items").is_some(), ..Default::default() };
    d.snapshot(c)?;
    Ok(Plan { ops: vec![(Op::Delete(d), vec![])], ..Default::default() })
}

pub fn apply(c: &Connection, op: &Op, _today: &str) -> Result<ops::Written, String> {
    let Op::Delete(d) = op else { return Err("需要删除操作".into()); };
    d.clone().write(c, &[])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::tests::{memory_db, temp_dir};
    use crate::paths::DataPaths;

    #[test]
    fn every_kind_goes_through_trial_and_delete() {
        let c = memory_db();
        c.execute_batch(r#"
            INSERT INTO todo_groups(name,sort_order) VALUES ('生活',1);
            INSERT INTO todo_goals(group_id,name,sort_order) VALUES (1,'搬家',1);
            INSERT INTO todo_tasks(group_id,goal_id,title,parent_id,sort_order) VALUES (1,1,'搬家打包',NULL,1),(1,1,'收衣服',1,1);
            INSERT INTO todo_logs(task_id,day) VALUES (2,'2026-01-01');
            INSERT INTO books(title,kind_id) VALUES ('三体',1);
            INSERT INTO films(title) VALUES ('电影');
            INSERT INTO games(title) VALUES ('旅行');
            INSERT INTO fin_accounts(name,currency,sort_order) VALUES ('零钱','CNY',1);
            INSERT INTO fin_balances(account_id,day,amount) VALUES (1,'2026-01-01',100);
            INSERT INTO fin_fixed(name,amount,currency,rule,next_day,sort_order) VALUES ('房租',900,'CNY','monthly:1','2026-01-01',1);
            INSERT INTO fin_entries(flow,amount,currency,day,fixed_id) VALUES ('out',900,'CNY','2026-01-01',1);
            INSERT INTO jobs(company) VALUES ('某公司');
            INSERT INTO job_steps(job_id,status_id) VALUES (1,2);
            INSERT INTO drawing_courses(name,sort_order) VALUES ('入门',1);
            INSERT INTO drawing_lessons(course_id,title,sort_order,status) VALUES (1,'色彩',1,'todo');
            INSERT INTO packing_templates(name,sort_order) VALUES ('春游',1);
            INSERT INTO packing_template_items(template_id,name,sort_order) VALUES (1,'伞',1);
            INSERT INTO trips(name,template_id) VALUES ('春游',1);
            INSERT INTO trip_items(trip_id,name,sort_order) VALUES (1,'伞',1);
            INSERT INTO notes(content) VALUES ('内容 #水果/橙子');
            INSERT INTO note_tags(note_id,tag) VALUES (1,'水果/橙子');
            INSERT INTO articles(title,content) VALUES ('第一篇','第一篇 #橙子');
            INSERT INTO article_tags(article_id,tag) VALUES (1,'橙子');
            INSERT INTO days(kind,name,date) VALUES ('day','出发','2026-01-01');
            INSERT INTO day_gifts(day_id,year,gift) VALUES (1,2026,'花');
            INSERT INTO bookmarks(kind,title,sort_order,parent_id) VALUES ('folder','文件夹',1,NULL),('link','网站',1,1);
            INSERT INTO custom_modules(template,name,icon) VALUES ('list','清单甲','shapes'),('progress','进度乙','shapes');
            INSERT INTO list_fields(module_id,name,type,sort_order) VALUES (1,'价格','number',1);
            INSERT INTO list_items(module_id,name,data,sort_order) VALUES (1,'笔','{"1":4}',1);
            INSERT INTO progress_courses(module_id,name,sort_order) VALUES (2,'初级',1);
            INSERT INTO progress_lessons(course_id,title,sort_order) VALUES (1,'开始',1);
        "#).unwrap();
        for k in Kind::ALL {
            let tx = Tx::begin(&c).unwrap();
            let mut args = json!({"kind":k.key(),"where":{"all":true}});
            match k {
                Kind::Custom | Kind::Field | Kind::Item => args["in"] = json!("清单甲"),
                Kind::Plan => args["in"] = json!("进度乙"),
                Kind::Step => args["in"] = json!("进度乙/初级"),
                Kind::Category => args["in"] = json!("书单"),
                Kind::Status => args["where"] = json!({"text":"被拒"}),
                Kind::Task => args["in"] = json!("搬家"),
                Kind::Lesson => args["in"] = json!("入门"),
                _ => {}
            }
            let p = propose(&tx, TOOL, &args.to_string(), "", "2026-01-01").unwrap_or_else(|e| panic!("{k:?}: {e}"));
            let Op::Delete(d) = &p.choices[0].op else { panic!() };
            let first = &d.items[0];
            assert!(records::doom::restored(&tx, first));
            match k {
                Kind::Field => assert!(d.notes.join("").contains("字段的值")),
                Kind::Category => assert!(d.notes.join("").contains("1 本书")),
                Kind::Task => assert!(d.items.len() == 1 && first.along.as_ref().unwrap().contains("1 个子任务")),
                Kind::Bookmark => assert!(d.items.len() == 1 && first.along.as_ref().unwrap().contains("1 个网址")),
                Kind::Custom => assert_eq!(p.module, "list/1"),
                Kind::Step => assert_eq!(p.module, "progress/2"),
                _ => {}
            }
            ops::apply(&tx, &p.choices[0].op, "").unwrap();
            assert!(!records::doom::restored(&tx, first), "{k:?}");
            if k == Kind::Article { assert!(articles::get(&tx, 1, None).unwrap().trashed_at.is_some()); }
            if k == Kind::Group { assert!(todo::log(&tx, 1).is_err()); }
        }
        assert!(propose(&c, TOOL, r#"{"kind":"job_status","where":{"text":"已投递"}}"#, "", "2026-01-01").unwrap_err().contains("投递"));
        for (key, name) in [("note_tag", "水果"), ("article_tag", "橙子")] {
            let tx = Tx::begin(&c).unwrap();
            let p = propose(&tx, TOOL, &json!({"kind":key,"where":{"text":name}}).to_string(), "", "2026-01-01").unwrap();
            ops::apply(&tx, &p.choices[0].op, "").unwrap();
            let content = if key == "note_tag" { notes::get(&tx,1).unwrap().content } else { articles::get(&tx,1,None).unwrap().content };
            assert!(!content.contains('#') && !content.is_empty());
        }
        c.execute("UPDATE articles SET sealed=x'01',content=''", []).unwrap();
        for args in [json!({"kind":"article","where":{"all":true}}),json!({"kind":"article_tag","where":{"text":"橙子"}})] {
            assert!(propose(&c, TOOL, &args.to_string(), "", "2026-01-01").is_err());
        }
    }

    #[test]
    fn delete_conditions_judgement_and_boundaries() {
        let c = memory_db();
        c.execute_batch("INSERT INTO fin_entries(day,flow,amount,note,currency,kind_id) VALUES ('2026-04-01','out',3500,'车票','CNY',16),('2026-04-02','in',3500,'车票','CNY',NULL);
            INSERT INTO books(title) VALUES ('甲'),('乙');
            INSERT INTO custom_modules(template,name,icon) VALUES ('list','清单甲','shapes'),('list','清单乙','shapes');
            INSERT INTO list_items(module_id,name,sort_order) VALUES (1,'纸',1),(2,'笔',1);").unwrap();
        let args = json!({"kind":"entry","where":{"text":"票","from":"2026-04-01","to":"2026-04-01","min":35,"max":35,"type":"交通","flow":"out"}});
        assert_eq!(find(&c, Kind::Entry, &args).unwrap().len(),1);
        for bad in [
            json!({"where":{}}), json!({"where":{"all":false}}), json!({"where":{"all":true,"text":"甲"}}),
            json!({"where":{"min":0}}), json!({"where":{"text":""}}), json!({"where":{"oops":1}}),
            json!({"items":[{"id":1}]}), json!({"items":[{"id":1,"why":" "}]}), json!({"items":[{"id":1,"why":"疑似","x":2}]}),
            json!({"items":[],"where":{"all":true}}), json!({"in":"书架","where":{"all":true}}),
        ] { assert!(find(&c, Kind::Book, &bad).is_err(), "{bad}"); }
        let p = propose(&c, TOOL, r#"{"kind":"book","items":[{"id":2,"why":"疑似重复"}]}"#, "", "2026-01-01").unwrap();
        let Op::Delete(d) = &p.choices[0].op else { panic!() };
        assert!(d.judged);
        assert_eq!(d.items[0].why.as_deref(), Some("疑似重复"));
        let access = Access { hidden: vec!["books".into(), "list/2".into()], cloud: true, cloud_allowed: vec!["list/1".into(),data::FIN_FLOW.into()], made: data::made(&c) };
        for a in [json!({"kind":"book"}), json!({"kind":"category","in":"书单"}),json!({"kind":"list_item","in":"清单乙"}),json!({"kind":"account"})] {
            assert_eq!(refused(&access, TOOL, &a.to_string()).unwrap().state,"blocked");
        }
        assert!(crate::youzi::context::estimate(&definition(&Access::default()).unwrap().to_string()) <= 1000);
        let keys = definition(&access).unwrap()["function"]["parameters"]["properties"]["kind"]["enum"].clone();
        assert!(keys.as_array().unwrap().contains(&json!("entry")) && !keys.as_array().unwrap().contains(&json!("account")));
        assert!(propose(&c, TOOL, r#"{"kind":"list_item","in":"清单甲","items":[{"id":2,"why":"重了"}]}"#, "", "2026-01-01").is_err());
        c.execute_batch("WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<200) INSERT INTO books(title) SELECT '书'||i FROM n").unwrap();
        assert!(propose(&c, TOOL, r#"{"kind":"book","where":{"all":true}}"#, "", "2026-01-01").unwrap_err().contains("200"));
    }

    /// 「删掉上周做完的任务」: by the day each was done, both ends in; for both callers.
    #[test]
    fn tasks_are_found_by_the_day_they_were_done() {
        let c = memory_db();
        let g = todo::create_group(&c, "生活").unwrap().id;
        let today = "2026-10-20";
        let add = |title: &str, more: Value| {
            let mut p = json!({"groupId": g, "title": title});
            p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            todo::create_task_on(&c, serde_json::from_value(p).unwrap(), "2026-10-01").unwrap().id
        };
        let on = |id: i64, day: &str| todo::set_done_day(&c, id, true, Some(day), today).unwrap();
        for (title, day) in [("早", "2026-10-11"), ("头", "2026-10-12"), ("尾", "2026-10-18"), ("晚", "2026-10-19")] {
            on(add(title, json!({"dueDate": "2026-10-15"})), day);
        }
        // the last minute of the last day, here
        c.execute("UPDATE todo_tasks SET done_at = strftime('%Y-%m-%dT%H:%M:%fZ', '2026-10-18 23:59:30', 'utc') WHERE title = '尾'", []).unwrap();
        add("没做完", json!({"dueDate": "2026-10-15"}));
        // a series: over on its last time's day; one still going has only records
        let over = add("做满了", json!({"taskType": "repeat", "repeatRule": "daily", "repeatTotal": 2}));
        for day in ["2026-10-02", "2026-10-13"] { on(over, day); }
        on(add("还在做", json!({"taskType": "repeat", "repeatRule": "daily"})), "2026-10-14");
        let book = add("读完了", json!({"taskType": "progress", "target": 3}));
        todo::log_on(&c, book, "2026-10-14", 3, today).unwrap();
        let run = add("打完卡", json!({"taskType": "checkin", "repeatRule": "daily", "startDate": "2026-10-15", "dueDate": "2026-10-16"}));
        for day in ["2026-10-15", "2026-10-16"] { todo::log_on(&c, run, day, 1, "2026-10-16").unwrap(); }
        c.execute("INSERT INTO todo_tasks(group_id,title,done,sort_order) VALUES (1,'不知道哪天',1,99)", []).unwrap(); // old: done at no known time

        let titles = |w: Value| -> Vec<String> {
            find(&c, Kind::Task, &json!({"kind":"task","where":w})).map(|v| v.into_iter().map(|x| todo::task(&c, x.id).unwrap().title).collect()).unwrap_or_default()
        };
        assert_eq!(titles(json!({"done_from":"2026-10-12","done_to":"2026-10-18"})), ["头", "尾", "做满了", "读完了", "打完卡"]);
        assert_eq!(titles(json!({"done_from":"2026-10-19"})), ["晚"]);
        assert_eq!(titles(json!({"done_to":"2026-10-11"})), ["早"]);
        assert_eq!(titles(json!({"done_from":"2026-10-12","done_to":"2026-10-18","type":"normal","text":"尾"})), ["尾"]);
        // from / to stay the day it is due
        assert_eq!(titles(json!({"from":"2026-10-15","to":"2026-10-15","done_to":"2026-10-12"})), ["早", "头"]);
        assert!(titles(json!({"done_from":"2026-10-01","status":"todo"})).is_empty());
        for (k, w, says) in [
            (Kind::Task, json!({"done_from":"2026-10-18","done_to":"2026-10-12"}), "done_from 不能晚于 done_to"),
            (Kind::Task, json!({"done_from":"上周"}), "done_from"),
            (Kind::Task, json!({"done_to":""}), "done_to"),
            (Kind::Task, json!({"done_from":"2026-10-12","all":true}), "all"),
            (Kind::Goal, json!({"done_from":"2026-10-12"}), "用不了 done_from"),
            (Kind::Log, json!({"done_to":"2026-10-12"}), "用不了 done_to"),
        ] {
            let e = find(&c, k, &json!({"where":w})).unwrap_err();
            assert!(e.contains(says), "{e}");
        }
        let p = propose(&c, TOOL, r#"{"kind":"task","where":{"done_from":"2026-10-12","done_to":"2026-10-18"}}"#, "", today).unwrap();
        let Op::Delete(d) = &p.choices[0].op else { panic!() };
        assert!(d.items.len() == 5 && !d.judged);
        for (keys, mcp, has) in [(vec!["task", "goal"], true, true), (vec!["task"], false, true), (vec!["goal", "log"], true, false)] {
            assert_eq!(properties(&keys, mcp)["where"]["properties"].get("done_from").is_some(), has);
        }
    }

    #[test]
    fn delete_card_rechecks_before_skip_and_undo_restores_refunds() {
        let dir = temp_dir("delete-card");
        let st = crate::AppState::init(DataPaths::new(dir.to_path_buf()), &dir, crate::youzi::Mode::Mock);
        st.youzi.with_db(|c| c.execute_batch("INSERT INTO sessions(title) VALUES ('t'); INSERT INTO runs(session_id,model,model_name,state) VALUES (1,'local:x','X','completed');").map_err(err)).unwrap();
        let p = st.with_db(|c| {
            c.execute_batch("INSERT INTO fin_entries(day,flow,amount,currency,is_refund,refund_of) VALUES
                ('2026-02-01','out',800,'CNY',0,NULL),('2026-02-02','out',300,'CNY',1,1),('2026-02-03','out',900,'CNY',0,NULL);").map_err(err)?;
            propose(c, TOOL, r#"{"kind":"entry","where":{"all":true}}"#, "", "2026-01-01")
        }).unwrap();
        st.youzi.with_db(|c| add(c,1,&p)).unwrap();
        let pending = st.youzi.with_db(|c| card_of(c,1)).unwrap().unwrap();
        assert_eq!(pending.items[0].title, "3 笔收支");
        assert!(json!(pending)["items"][0]["doomed"].get("print").is_none());
        let picks = [card::Pick { position:0, option:None, skip:vec![1] }];
        st.with_db(|c| c.execute("UPDATE fin_entries SET amount=400 WHERE id=2", []).map_err(err)).unwrap();
        assert_eq!(card::confirm(&st,1,&picks).unwrap_err(), "有改动，重新让柚子提一次");
        st.with_db(|c| {
            assert_eq!(finance::entry(c,2)?.refund_of, Some(1));
            c.execute("UPDATE fin_entries SET amount=300 WHERE id=2", []).map_err(err)
        }).unwrap();
        let mut card = card::confirm(&st,1,&picks).unwrap();
        let d = card.items[0].doomed.as_ref().unwrap();
        assert_eq!(d.items.len(), 2);
        assert_eq!(d.notes, ["1 笔退款会留下，不再关联原来那笔"]);
        st.with_db(|c| {
            assert!(finance::entry(c,1).is_err() && finance::entry(c,3).is_err());
            assert_eq!(finance::entry(c,2)?.refund_of, None);
            Ok(mark_gone(c,&mut card))
        }).unwrap();
        assert!(!card.items[0].written.as_ref().unwrap().gone);
        crate::undo::step_back(&st,false).unwrap();
        st.with_db(|c| {
            assert_eq!(finance::entry(c,2)?.refund_of, Some(1));
            assert!(finance::entry(c,1).is_ok() && finance::entry(c,3).is_ok());
            Ok(mark_gone(c,&mut card))
        }).unwrap();
        assert!(card.items[0].written.as_ref().unwrap().gone);
    }

    /// One card deletes A (the highest id), adds B and edits A: B must not take A's id and the edit with it.
    #[test]
    fn a_deleted_records_id_is_not_written_to_and_notes_follow_what_is_kept() {
        let dir = temp_dir("delete-ids");
        let st = crate::AppState::init(DataPaths::new(dir.to_path_buf()), &dir, crate::youzi::Mode::Mock);
        st.youzi.with_db(|c| c.execute_batch("INSERT INTO sessions(title) VALUES ('t'); INSERT INTO runs(session_id,model,model_name,state) VALUES (1,'local:x','X','completed');").map_err(err)).unwrap();
        let (del, new) = st.with_db(|c| {
            c.execute_batch("INSERT INTO notes(content) VALUES ('甲');").map_err(err)?;
            Ok((propose(c, TOOL, r#"{"kind":"note","where":{"all":true}}"#, "", "2026-01-01")?, propose(c, ADD_NOTE, r#"{"content":"乙"}"#, "", "2026-01-01")?))
        }).unwrap();
        for p in [&del, &new] { st.youzi.with_db(|c| add(c,1,p)).unwrap(); }
        let pick = |position| card::Pick { position, option: None, skip: vec![] };
        let mut card = card::confirm(&st,1,&[pick(0),pick(1)]).unwrap();
        st.with_db(|c| {
            assert!(notes::get(c,1).is_err() && notes::get(c,2)?.content == "乙");
            c.execute_batch("DELETE FROM notes; INSERT INTO notes(id,content) VALUES (1,'丙');").map_err(err)?; // its id, another note
            Ok(mark_gone(c,&mut card))
        }).unwrap();
        assert!(!card.items[0].written.as_ref().unwrap().gone);

        let c = memory_db();
        c.execute_batch("INSERT INTO fin_entries(day,flow,amount,currency,is_refund,refund_of) VALUES ('2026-02-01','out',800,'CNY',0,NULL),('2026-02-02','out',300,'CNY',1,1);").unwrap();
        let p = propose(&c, TOOL, r#"{"kind":"entry","where":{"all":true}}"#, "", "2026-01-01").unwrap();
        let Op::Delete(d) = &p.choices[0].op else { panic!() };
        assert!(d.notes.is_empty());
        assert_eq!(d.clone().notes_without(&c,&[1]).unwrap(), ["1 笔退款会留下，不再关联原来那笔"]);
    }

    #[test]
    fn mcp_delete_uses_conditions_and_a_single_use_code() {
        use crate::mcp::{sample, Server, write::{Desk, Plain}};
        let dir = temp_dir("delete-mcp");
        sample(&dir,true).unwrap();
        let db = DataPaths::new(dir.to_path_buf()).db;
        let mut server = Server::remote(dir.to_path_buf(), std::sync::Arc::new(Desk::new(Plain::new(db.clone()))));
        server.for_grant("delete-test");
        let mut a = json!({"kind":"task","in":"学习","where":{"text":"报告"}});
        let reply = server.call(TOOL,&a.to_string());
        let text = reply["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("还没有删除") && text.contains("交开题报告"), "{text}");
        let c = crate::db::open(&db).unwrap();
        assert!(todo::task(&c,1).is_ok());
        a["confirm"] = json!(text.split("confirm \"").nth(1).unwrap().split('"').next().unwrap());
        assert_eq!(server.call(TOOL,&a.to_string())["isError"],false);
        assert!(todo::task(&c,1).is_err());
        assert_eq!(server.call(TOOL,&a.to_string())["isError"],true);
        assert_eq!(server.call(TOOL,r#"{"items":[{"kind":"day","id":1}]}"#)["isError"],true);
        // by the day it was done: listed first here too
        let id = todo::create_task(&c, serde_json::from_value(json!({"groupId":1,"title":"寄快递","doneOn":todo::today(&c).unwrap()})).unwrap()).unwrap().id;
        let day = todo::today(&c).unwrap();
        let mut a = json!({"kind":"task","where":{"done_from":day,"done_to":day}});
        let reply = server.call(TOOL,&a.to_string());
        let text = reply["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("还没有删除") && text.contains("寄快递") && todo::task(&c,id).is_ok(), "{text}");
        a["confirm"] = json!(text.split("confirm \"").nth(1).unwrap().split('"').next().unwrap());
        assert_eq!(server.call(TOOL,&a.to_string())["isError"],false);
        assert!(todo::task(&c,id).is_err());
    }
}
