//! 柚子动手 (v0.4 phases 4–5): 柚子 proposes, the user confirms, Rust writes.
//! - A write tool only proposes. Its arguments are read by Rust (read.rs, make.rs: names matched to
//!   existing 分类 / 分组 / 状态 / 模板, a date word in the question worked out by Rust); an edit names
//!   its record with words and Rust finds it (one → it, several → candidates to pick on the card, none
//!   → the model is told to ask). Each candidate runs through the module's own functions in a
//!   transaction that is rolled back (ops.rs `apply`): what passes is exactly what confirming writes.
//!   The proposal joins the reply's card (one card per reply, items in order).
//! - Confirming writes the ticked items (the picked candidate) with the same `apply` in one
//!   `with_undo` step (one ⌘Z); cancelling writes nothing. The card, what was ticked and what got
//!   written stay in youzi.db (card.rs), so reopening and exporting show them; a record that is gone or
//!   (an edit) back to how it was shows as 已撤销.
//! - Same rules as reading: hidden modules are refused; for a cloud model, modules not allowed there
//!   (钱来钱往 by default) are refused with the sentence the reply starts with. Deletes need confirmation.
//!   芝麻开门, starting / stopping models, import / export and backups have no tools.
//! - Tool definitions carry no user data; the names to pick from and the calendar go in the system
//!   message (`instructions`), only for modules this model may write.
//! - A pending item can be changed (card.rs): the same tool again with `replace` = its 编号.
//! - 书单 / 影单检索 fills a 新书影's creator / country / 类型, unless the model named a creator the
//!   found work doesn't have (another work of that title): then the model's arguments stay.
//! - 见字如面: a new article, or 润色 (a passage swapped) / 续写 (text added) / the whole text of one 柚子 may
//!   read (never a locked one or the trash); the card shows only the part that changes.

pub mod bookmarks;
pub mod card;
pub mod days;
pub mod delete;
pub mod made;
pub mod kb;
pub mod side;
mod make;
mod ops;
mod read;

pub use card::{add, card_of, mark_gone, Card};
pub use ops::Op;
pub(crate) use ops::writable_article;

use super::data::{self, Access, Answer};
use crate::modules::common::Tx;
use crate::modules::{drawing, finance, jobs, kinds, packing, todo};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const ADD_ENTRY: &str = "pomelo_add_entry";
pub const EDIT_ENTRY: &str = "pomelo_edit_entry";
pub const SET_BALANCE: &str = "pomelo_set_balance";
pub const ADD_TASK: &str = "pomelo_add_task";
pub const EDIT_TASK: &str = "pomelo_edit_task";
pub const ADD_JOB: &str = "pomelo_add_job";
pub const EDIT_JOB: &str = "pomelo_edit_job";
pub const ADD_WORK: &str = "pomelo_add_work";
pub const EDIT_WORK: &str = "pomelo_edit_work";
pub const FINISH_LESSON: &str = "pomelo_finish_lesson";
pub const ADD_TRIP: &str = "pomelo_add_trip";
pub const EDIT_TRIP: &str = "pomelo_edit_trip";
pub const ADD_NOTE: &str = "pomelo_add_note";
pub const EDIT_NOTE: &str = "pomelo_edit_note";
pub const ADD_ARTICLE: &str = "pomelo_add_article";
pub const EDIT_ARTICLE: &str = "pomelo_edit_article";

struct Act {
    tool: &'static str,
    /// 书影: books, or films by the `kind` argument.
    module: &'static str,
    /// 「记一笔收支」
    label: &'static str,
}

const ACTS: &[Act] = &[
    Act { tool: ADD_ENTRY, module: "finance", label: "记一笔收支" },
    Act { tool: EDIT_ENTRY, module: "finance", label: "改一笔收支" },
    Act { tool: SET_BALANCE, module: "finance", label: "更新余额" },
    Act { tool: ADD_TASK, module: "todo", label: "新任务" },
    Act { tool: EDIT_TASK, module: "todo", label: "改任务" },
    Act { tool: ADD_JOB, module: "jobs", label: "新投递" },
    Act { tool: EDIT_JOB, module: "jobs", label: "改投递" },
    Act { tool: ADD_WORK, module: "books", label: "新书影" },
    Act { tool: EDIT_WORK, module: "books", label: "改书影" },
    Act { tool: FINISH_LESSON, module: "drawing", label: "画完一节" },
    Act { tool: ADD_TRIP, module: "packing", label: "新出行" },
    Act { tool: EDIT_TRIP, module: "packing", label: "改出行清单" },
    Act { tool: ADD_NOTE, module: "notes", label: "记一条笔记" },
    Act { tool: EDIT_NOTE, module: "notes", label: "改笔记" },
    Act { tool: ADD_ARTICLE, module: "articles", label: "写一篇文章" },
    Act { tool: EDIT_ARTICLE, module: "articles", label: "改文章" },
    Act { tool: bookmarks::TOOL, module: "bookmarks", label: "收网址" },
    Act { tool: days::TOOL, module: "days", label: "记日子" },
    // (their module is in the call: made.rs, delete.rs)
    Act { tool: made::TOOL, module: "", label: "记条目" },
    Act { tool: delete::TOOL, module: "", label: "删除" },
];

fn act(tool: &str) -> Option<&'static Act> {
    ACTS.iter().find(|a| a.tool == tool)
}

pub fn is_act(tool: &str) -> bool {
    act(tool).is_some()
}

fn is_work(tool: &str) -> bool {
    tool == ADD_WORK || tool == EDIT_WORK
}

/// The module a call writes (书影 by its `kind`; None: not said yet).
fn module_for<'a>(tool: &str, args: &Value, made: &'a [data::Made]) -> Option<&'a str> {
    if tool == made::TOOL {
        let name = args["module"].as_str()?.trim();
        return made.iter().find(|m| m.name == name).map(|m| m.key.as_str());
    }
    let a = act(tool)?;
    if !is_work(tool) {
        return Some(a.module);
    }
    match args.get("kind").and_then(Value::as_str) {
        Some("book" | "书") => Some("books"),
        Some("film" | "影视" | "电影" | "剧") => Some("films"),
        _ => None,
    }
}

/// What a card item is called: 「新任务」, 「加子任务」, 「新书」, 「改影视」.
fn label_of(tool: &str, module: &str, op: Option<&Op>) -> String {
    match (tool, module) {
        (ADD_TASK, _) if matches!(op, Some(Op::AddTask { patch }) if patch.get("parentId").is_some()) => "加子任务".into(),
        (ADD_WORK, "books") => "新书".into(),
        (ADD_WORK, _) => "新影视".into(),
        (EDIT_WORK, "books") => "改书".into(),
        (EDIT_WORK, _) => "改影视".into(),
        (ADD_ENTRY | EDIT_ENTRY, _) if matches!(op, Some(Op::Fixed { .. })) => "固定收支".into(),
        (FINISH_LESSON, _) if matches!(op, Some(Op::EditLesson { patch, .. }) if patch["status"] != "done") => "改画画课节".into(),
        (EDIT_ARTICLE, _) if matches!(op, Some(Op::EditArticle { edit, .. }) if edit.restore) => "恢复文章".into(),
        (EDIT_ARTICLE, _) if matches!(op, Some(Op::EditArticle { edit, .. }) if edit.how() == "polish") => "润色文章".into(),
        (EDIT_ARTICLE, _) if matches!(op, Some(Op::EditArticle { edit, .. }) if edit.how() == "continue") => "续写文章".into(),
        _ => act(tool).map_or("提议", |a| a.label).into(),
    }
}

// ---------- tools and instructions ----------

/// The write tools of modules this answer is offered (hidden ones aren't; cloud-refused ones are, to say so): their
/// entries in tools/mod.rs `SPECS`.
#[cfg(test)]
pub fn tools(access: &Access) -> Vec<Value> {
    super::tools::defined(access, &[], |s| s.handler == super::tools::Handler::Act)
}

/// One write tool's definition, when this answer is offered its module (None: not offered).
pub fn definition(tool: &str, access: &Access) -> Option<Value> {
    match tool {
        bookmarks::TOOL => return bookmarks::definition(access),
        days::TOOL => return days::definition(access),
        made::TOOL => return made::definition(access),
        delete::TOOL => return delete::definition(access),
        _ => {}
    }
    let offered: Vec<&str> = access.offered().iter().map(|m| m.key).collect();
    let s = |d: &str| json!({ "type": "string", "description": d });
    let n = |d: &str| json!({ "type": "number", "description": d });
    let id = json!({ "type": "integer" });
    let string = json!({ "type": "string" });
    let flag = json!({"type":"boolean"});
    let words = json!({ "type": "array", "items": string });
    let kinds: Vec<&str> = [("books", "book"), ("films", "film")].iter().filter(|(m, _)| offered.contains(m)).map(|(_, k)| *k).collect();
    let kind = json!({ "type": "string", "enum": kinds });
    let (module, description, props, required): (&str, &str, Value, Vec<&str>) = match tool {
        "pomelo_write_entry" => ("finance", "提议记或改收支（默认 entry）\n- 退款跟随原支出分类\n- 固定收支用 fixed、name、rule", json!({
            "object": { "type": "string", "enum": ["entry", "fixed"] }, "id": id, "flow": { "type": "string", "enum": ["out", "in"] },
            "amount": n("元"), "currency": string, "day": string, "end_day": string, "kind": string, "note": s("空串清空"),
            "refund_of": { "type": ["integer","string"], "description": "原支出编号，新增也可用备注" },
            "name": string, "rule": s("monthly:日 或 yearly:MM-DD"), "next_day": string, "stopped": flag,
            "find": s("原备注、分类或固定名称"), "on": s("原日期"), "was": n("原金额")
        }), vec!["action"]),
        SET_BALANCE => ("finance", "提议更新账户余额", json!({ "account": s("账户"), "amount": n("余额（元）"), "day": s("日期") }), vec!["account", "amount"]),
        "pomelo_write_task" => ("todo", "提议新建任务、子任务\n改任务、完成、打卡、记进度也用它", json!({
            "title": s("标题，去掉时间词，编辑时写新标题"), "due_date": s("截止或要做的那天"), "start_date": s("开始日"), "group": s("分组"), "goal": s("目标"), "parent": s("新加时上一层任务名"), "note": s("说明"),
            "task": s("改时任务名"), "done": { "type": "boolean", "description": "改时完成、今天打卡或进度 +1" }, "amount": n("改时进度记几")
        }), vec!["action"]),
        "pomelo_write_job" => ("jobs", "提议新建或改投递\n- status 加 day 改日期，undo 撤掉该步\n- follow_up 记今天跟进过", json!({
            "id": id, "job": s("原公司或岗位"), "company": string, "position": string, "location": string, "channel": string, "link": string,
            "status": s("走到哪一步"), "day": string, "undo": flag, "follow_up": flag, "note": s("追加"), "new_note": s("替换，空串清空")
        }), vec!["action"]),
        "pomelo_write_work" => ("books", "提议新加或改书影", json!({
            "kind": kind, "title": s("名称，编辑时原名称"), "new_title": s("编辑时新名称"), "creator": s("作者 / 导演"), "country": s("国家"), "type": s("类型"), "status": s("todo 想，doing 在，done 完"), "rating": n("1～5 星"), "year": s("读完看完的年份")
        }), vec!["action", "kind", "title"]),
        FINISH_LESSON => ("drawing", "提议更新画画课节，默认画完", json!({ "id":id, "status":{"type":"string","enum":["done","doing","todo"]}, "note":s("备注"), "course": s("课程"), "lesson": s("课节编号或名称，默认下一节") }), vec![]),
        "pomelo_write_trip" => ("packing", "提议新建或改出行\n- 加物品、装好、取消装好、去掉都写物品名", json!({
            "name": string, "depart_on": string, "template": string, "note": string, "id": id, "trip": s("原名称，默认未出发"),
            "add": words, "pack": words, "unpack": words, "remove": words
        }), vec!["action"]),
        "pomelo_write_note" => ("notes", "提议记或改随手笔记，全文用 content，局部用 old 换成 new", json!({
            "id": id, "pinned": flag, "content": string, "find": s("原文里的字"), "old": string, "new": string
        }), vec!["action"]),
        "pomelo_write_article" => ("articles", "提议写或改见字如面的文章\n- 全文用 Markdown，首行标题\n- 用 pomelo_articles 读原文，old、after 照抄", json!({
            "pinned": flag, "archived": flag, "restore": flag, "content": string, "id": id, "find": s("原标题"),
            "old": string, "new": string, "append": string, "after": s("续写接在哪段后，默认文末")
        }), vec!["action"]),
        _ => return None,
    };
    if !offered.contains(&module) && !(tool == "pomelo_write_work" && !kinds.is_empty()) {
        return None;
    }
    let mut props = props;
    if required.contains(&"action") {
        props["action"] = json!({ "type": "string", "enum": ["add", "edit"] });
    }
    props["replace"] = s(REPLACE);
    Some(json!({ "type": "function", "function": { "name": tool, "description": description, "parameters": { "type": "object", "properties": props, "required": required } } }))
}

/// The `replace` argument of every tool that proposes into the card.
pub const REPLACE: &str = "待确认项编号";

/// A call's `replace` (a string, or a bare number = this reply's item) and its arguments without it.
pub fn replacing(arguments: &str) -> (Option<String>, String) {
    let Ok(mut args) = serde_json::from_str::<Value>(arguments) else { return (None, arguments.to_string()) };
    let Some(r) = args.as_object_mut().and_then(|o| o.remove("replace")) else { return (None, arguments.to_string()) };
    let r = match r {
        Value::String(s) => Some(s.trim().to_string()).filter(|s| !s.is_empty()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    };
    (r, args.to_string())
}

fn joined(v: Vec<String>) -> String {
    if v.is_empty() { "（没有）".into() } else { v.join("、") }
}

/// What a write goes to the cloud as: 钱来钱往's part (更新余额 → 资产, the rest 收支), else the module.
pub fn cloud_key<'a>(tool: &str, module: &'a str) -> &'a str {
    data::cloud_key(module, if tool == SET_BALANCE { "account" } else { "entry" })
}

/// The names a module's tools pick from (钱来钱往 by part).
fn names(c: &Connection, module: &str, today: &str) -> Result<String, String> {
    let kind_names = |m: &str| -> Result<String, String> { Ok(joined(kinds::list(c, m)?.into_iter().map(|k| k.name).collect())) };
    Ok(match module {
        data::FIN_FLOW => format!("钱来钱往：支出分类 {}；收入分类 {}", kind_names(finance::OUT_KINDS)?, kind_names(finance::IN_KINDS)?),
        data::FIN_ASSETS => format!("钱来钱往：账户 {}", joined(finance::accounts(c)?.into_iter().filter(|a| !a.closed).map(|a| a.name).collect())),
        "todo" => {
            let groups = todo::groups(c)?;
            let goals: Vec<String> = todo::goals(c)?
                .into_iter()
                .filter(|g| g.status == todo::GoalStatus::Active)
                .map(|g| format!("{}（{}）", g.name, groups.iter().find(|x| x.id == g.group_id).map_or("", |x| x.name.as_str())))
                .collect();
            format!("一步一步：分组 {}；进行中的目标 {}", joined(groups.iter().map(|g| g.name.clone()).collect()), joined(goals))
        }
        "jobs" => format!(
            "投石问路：时间线的状态（按先后）{}；渠道 {}",
            joined(jobs::statuses(c)?.into_iter().filter(|s| s.stage != jobs::Stage::Wish).map(|s| s.name).collect()),
            kind_names(jobs::CHANNELS)?
        ),
        "books" => format!("摸鱼读读：类型 {}", kind_names("books")?),
        "films" => format!("好奇看看：类型 {}", kind_names("films")?),
        "drawing" => format!("随意画画：课程 {}", joined(drawing::courses(c)?.into_iter().map(|x| x.name).collect())),
        "packing" => format!(
            "出门走走：模板 {}；还没出发的出行 {}",
            joined(packing::templates(c)?.into_iter().map(|t| t.name).collect()),
            joined(packing::trips(c)?.into_iter().filter(|t| t.depart_on.as_deref().is_none_or(|d| d >= today)).map(|t| t.name).collect())
        ),
        key if crate::modules::custom::parse_key(key).is_some() => {
            let Some(m) = crate::modules::custom::by_key(c,key) else { return Ok(String::new()) };
            match m.template {
                crate::modules::custom::Template::List => format!("清单「{}」字段 {}",m.name,joined(crate::modules::lists::fields(c,m.id)?.into_iter().map(|f| f.name).collect())),
                crate::modules::custom::Template::Progress => format!("进度「{}」{} / {}，类型 {}",m.name,m.course_word,m.lesson_word,kind_names(key)?),
            }
        }
        _ => String::new(),
    })
}

/// The part of the system message about writing: what may be proposed, the calendar and the names
/// of the modules this model may write (empty when none).
pub fn instructions(conn: &Connection, access: &Access, today: &str) -> Result<String, String> {
    let writable: Vec<&Act> = ACTS.iter().filter(|a| (a.tool == delete::TOOL && delete::definition(access).is_some()) || (a.tool == made::TOOL && access.made.iter().any(|m| access.allows(&m.key))) || access.allows(cloud_key(a.tool, a.module)) || (is_work(a.tool) && access.allows("films"))).collect();
    if writable.is_empty() {
        return Ok(String::new());
    }
    let mut s = format!(
        "【记数据】你可以在柚儿园里提议：{}\n\
         - 用对应的工具提议，柚儿园检查后放进回复下面的确认卡片，点「确认」才会写进去\n\
         - 提议后说明已经放进卡片、请确认，不说已经记好、改好\n\
         - 明确要删才用 pomelo_delete，按 kind 和范围 in 分批，一批一条卡片项\n  \
           - 优先写 where 条件让柚儿园查，不抄编号；范围内全删才写 all:true\n  \
           - 只有需要你判断时才先查，再用 items 逐条写〔task 12〕里的编号和理由 why，说明是你判断的\n\
         \n\
         ## 什么时候提议\n\
         - 明确要记、要改时才提议，「午饭 35」「想读《三体》」「甲公司进面试了」「交房租做完了」都是要记\n\
         - 一句话里有几件事就调用几次\n\
         - 缺了必须的信息（比如金额）就先问，不编\n\
         \n\
         ## 怎么写\n\
         - 改、完成、勾上已有的记录时，用名称里的字说是哪一条，柚儿园来找\n  \
           - 可以用任务名、公司、书名、笔记里的字、文章的编号或标题、收支的备注\n  \
           - 找到几条会列在卡片里供选择\n  \
           - 一条都没找到会告诉你，那就先问清楚\n\
         - 日期写 YYYY-MM-DD，没说的不写\n\
         - 分类、分组、目标、状态、渠道、类型、课程、模板、账户的名称从下面列出的里选\n\
         \n\
         ## 改卡片\n\
         - 卡片里还没确认的一条可以改，比如收到纠正、检索填错了\n  \
           - 用同一个工具重新调用，有 action 的也照旧，加上 replace 写它的编号\n  \
           - 编号在工具结果和【还没确认的卡片】里\n  \
           - 参数写全，没变的照抄，那一条会被换掉\n\
         - 编号只用来改卡片，回答里不提\n\
         \n\
         ## 日期和名称\n\
         - {}",
        writable.iter().map(|a| a.label).collect::<Vec<_>>().join("、"),
        read::calendar(today)
    );
    let mut modules: Vec<&str> = writable.iter().map(|a| cloud_key(a.tool, a.module)).collect();
    if writable.iter().any(|a| is_work(a.tool)) {
        modules.push("films");
    }
    modules.extend(access.made.iter().map(|m| m.key.as_str()));
    modules.dedup();
    for m in modules.into_iter().filter(|m| access.allows(m)) {
        let line = names(conn, m, today)?;
        if !line.is_empty() {
            s.push_str(&format!("\n- {line}"));
        }
    }
    Ok(s)
}

// ---------- proposing ----------

/// One line of an item: a value, or 改前 → 改后.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Field {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    pub after: String,
    /// Long text: shown with its changes marked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub long: bool,
}

/// One way to do it: what the card shows and what confirming runs.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub title: String,
    pub fields: Vec<Field>,
    pub op: Op,
}

/// A checked proposal: one choice, or several records the words fit (the user picks).
#[derive(Debug, Clone, PartialEq)]
pub struct Proposal {
    pub tool: String,
    pub module: String,
    pub label: String,
    pub choices: Vec<Choice>,
    /// Candidates beyond the listed ones.
    pub more: usize,
    /// Told to the model (items it couldn't find…).
    pub note: Option<String>,
}

/// One candidate tried in a rolled-back transaction: its lines before and after.
fn trial(c: &Connection, op: &Op, extra: Vec<Field>, today: &str) -> Result<(Choice, String), String> {
    if let Op::Delete(d) = op {
        let tx = Tx::begin(c)?;
        let w = ops::apply(&tx, op, today)?;
        return Ok((Choice { title: d.title(), fields: extra, op: op.clone() }, w.module));
    }
    let target = op.before(c)?;
    let before = match &target {
        Some(w) => Some(ops::show(c, w, today, false)?),
        None => None,
    };
    let (w, after) = {
        let tx = Tx::begin(c)?; // never committed: a trial
        let w = ops::apply(&tx, op, today)?;
        let after = ops::show(&tx, &w, today, target.is_none())?;
        (w, after)
    };
    let mut fields = ops::fields(&w.kind, before.as_deref(), &after);
    let title = match &before {
        None => ops::name_of(&w.kind, &after),
        Some(b) => {
            let changed = ops::changes(&fields);
            if changed.is_empty() && extra.is_empty() {
                return Err(format!("「{}」已经是这样了，不用改", ops::name_of(&w.kind, b)));
            }
            let what = [changed, extra.iter().map(|f| if f.long { format!("{}改了", f.label) } else { format!("{} {}", f.label, f.after) }).collect::<Vec<_>>().join("；")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("；");
            format!("{}：{what}", ops::name_of(&w.kind, b))
        }
    };
    fields.extend(extra);
    Ok((Choice { title, fields, op: op.clone() }, w.module))
}

/// Checks a call against the module's own rules (rolled-back trials); what the card will show.
pub fn propose(conn: &Connection, tool: &str, arguments: &str, question: &str, today: &str) -> Result<Proposal, String> {
    act(tool).ok_or("没有这个工具")?;
    let args: Value = serde_json::from_str(arguments).map_err(|_| "参数不是有效的 JSON".to_string())?;
    if !args.is_object() {
        return Err("参数要是一个 JSON 对象".into());
    }
    super::tools::unsupported_act(tool, &args)?;
    let mut plan = make::plan(conn, tool, &args, question, today)?;
    // a date the model worked out differently: say which one counts (else it argues with the card)
    if let Some(d) = read::date_in(question, today) {
        let differs = args.as_object().is_some_and(|o| o.values().filter_map(Value::as_str).any(|v| v.len() == 10 && v.as_bytes()[4] == b'-' && v != d && v != today));
        if differs {
            let said = format!("问题里的日期是 {d}（按日历算的，卡片用的是它）");
            plan.note = Some(plan.note.map_or(said.clone(), |n| format!("{n}；{said}")));
        }
    }
    let (mut choices, mut module, mut first_err) = (vec![], None, None);
    for (op, extra) in plan.ops {
        match trial(conn, &op, extra, today) {
            Ok((ch, m)) => {
                module.get_or_insert(m);
                choices.push(ch);
            }
            Err(e) => {
                first_err.get_or_insert(e);
            }
        }
    }
    let module = module.ok_or_else(|| first_err.unwrap_or_else(|| "没有可以提议的".into()))?;
    let label = label_of(tool, &module, choices.first().map(|c| &c.op));
    Ok(Proposal { tool: tool.into(), module, label, choices, more: plan.more, note: plan.note })
}

/// What the model gets back (and whether the proposal went into the card): `at` = the item's 编号 and
/// its number in its card; `replaced`: it took a pending item's place.
pub fn answer(tool: &str, result: Result<(&str, usize, &Proposal), String>, replaced: bool) -> Answer {
    let a = act(tool);
    match result {
        Ok((r, n, p)) => {
            let note = p.note.as_deref().map(|x| format!("（{x}）")).unwrap_or_default();
            let place = if replaced { format!("已把卡片里编号 {r} 那一条换成") } else { format!("已放进确认卡片（第 {n} 条，编号 {r}）") };
            let text = match p.choices.as_slice() {
                // the card's own lines, so the reply says what will really be written
                [one] if tool == delete::TOOL => format!("{place}，等 Elen 确认：删除{}{}", one.title, note),
                [one] => format!("{place}，等 Elen 确认：{} · {}（{}）{note}", p.label, one.title, one.fields.iter().map(card::field_text).collect::<Vec<_>>().join("；")),
                many => format!(
                    "{place}，等 Elen 在卡片里选是哪一条再确认：找到 {} 条可能是的{}：{}{note}",
                    many.len() + p.more,
                    if p.more > 0 { format!("，列了最相关的 {} 条", many.len()) } else { String::new() },
                    many.iter().map(|c| c.title.as_str()).collect::<Vec<_>>().join("；")
                ),
            };
            Answer { module: a.map(|_| match &p.choices[0].op {
                Op::Delete(d) => data::cloud_key(&p.module, &d.items[0].kind),
                _ => cloud_key(tool, &p.module),
            }.to_string()), label: format!("提议{} · {}", p.label, p.choices[0].title), state: "ok", text, records: vec![] }
        }
        Err(e) => Answer { module: a.map(|a| cloud_key(tool, a.module).to_string()), label: format!("提议{} · 没成", a.map_or("", |a| a.label)), state: "failed", text: format!("没放进卡片：{e}"), records: vec![] },
    }
}

/// Hidden / cloud rules for a write call: None = allowed, else the answer that refuses.
pub fn refused(access: &Access, tool: &str, arguments: &str) -> Option<Answer> {
    let args: Value = serde_json::from_str(arguments).unwrap_or_default();
    let module = if tool == delete::TOOL {
        match delete::module_for(access, &args) {
            Ok(m) => m,
            Err(text) => return Some(Answer { module: None, label: "提议删除 · 没成".into(), state: "failed", text, records: vec![] }),
        }
    } else {
        match module_for(tool, &args, &access.made) {
            Some(m) => m,
            None if tool == made::TOOL => return Some(Answer { module: None, label: "提议条目".into(), state: "failed", text: "请用已有自建模块的完整名称 module".into(), records: vec![] }),
            None => return None,
        }
    };
    let name = match data::MODULES.iter().find(|m| m.key == module).map(|m| m.label).or_else(|| access.made.iter().find(|m| m.key == module).map(|m| m.name.as_str())) {
        Some(n) => n,
        None if tool == delete::TOOL => "这个模块",
        None => return None,
    };
    let label = label_of(tool, module, None);
    if access.hidden.iter().any(|h| h == module) {
        return Some(Answer { module: Some(module.into()), label: format!("提议{label} · 已隐藏"), state: "blocked", text: format!("没有提议：{}在模块坞里隐藏了，柚子不改它的数据。", name), records: vec![] });
    }
    let key = if tool == delete::TOOL { data::cloud_key(module, args["kind"].as_str()?) } else { cloud_key(tool, module) };
    if !access.allows(key) {
        let what = data::part_label(key).unwrap_or(name);
        return Some(Answer {
            module: Some(key.into()),
            label: format!("提议{label} · 不发给云端"),
            state: "blocked",
            text: format!("没有提议：{0}的数据不发给云端模型，所以用云端模型时不能记、不能改。请在回答开头写明「{0}不发给云端，这次不能记」。", what),
            records: vec![],
        });
    }
    None
}

/// A 新书影 call to look up first (书单 / 影单检索): (module, title, creator hint).
pub fn work_to_look_up(tool: &str, arguments: &str) -> Option<(&'static str, String, Option<String>)> {
    if tool != ADD_WORK {
        return None;
    }
    let args: Value = serde_json::from_str(arguments).ok()?;
    let module = module_for(tool, &args, &[])?;
    let title = args["title"].as_str()?.trim().trim_matches(|c| c == '《' || c == '》').to_string();
    (!title.is_empty()).then(|| (module, title, args["creator"].as_str().map(String::from)))
}

/// The call's arguments with what the lookup found (it wins over the model's own knowledge), unless the
/// model named a creator the found work doesn't have: another work of that title (同名书), so the
/// model's own arguments stay.
pub fn with_work(arguments: &str, w: Option<&super::skills::works::Work>) -> String {
    let Some(w) = w else { return arguments.to_string() };
    let mut args: Value = serde_json::from_str(arguments).unwrap_or_else(|_| json!({}));
    let said = args["creator"].as_str().map(str::trim).filter(|s| !s.is_empty());
    if let (Some(said), Some(found)) = (said, w.creator.as_deref()) {
        if !super::skills::works::same_person(said, found) {
            return arguments.to_string();
        }
    }
    for (k, v) in [("creator", &w.creator), ("country", &w.country), ("type", &w.kind)] {
        if let Some(v) = v {
            args[k] = json!(v);
        }
    }
    args.to_string()
}

// ---------- mock model ----------

/// Leading date words of a mock title (「明天」「下周五前」).
fn without_date_words(s: &str) -> &str {
    let mut s = s.trim_start_matches(['：', ':', '，', ',', ' ']);
    for w in ["大后天", "后天", "明天", "今天", "昨天", "前天"] {
        s = s.strip_prefix(w).unwrap_or(s);
    }
    for w in ["下下周", "下周", "这周", "本周", "周", "星期"] {
        if let Some(r) = s.strip_prefix(w).and_then(|rest| rest.strip_prefix(|c: char| "一二三四五六日天".contains(c))) {
            s = r;
            break;
        }
    }
    s.trim_start_matches(['前', '之', '的', '：', ':', ' ']).trim()
}

fn items_in(s: &str) -> Vec<String> {
    s.split(['、', '，', ',', '和']).map(|x| x.trim().trim_end_matches(['。', '了']).to_string()).filter(|x| !x.is_empty()).collect()
}

fn after<'a>(q: &'a str, w: &str) -> Option<&'a str> {
    q.split_once(w).map(|(_, r)| r.trim()).filter(|r| !r.is_empty())
}

/// The mock model's write calls, by a few plain patterns (mockIpc.ts mirrors them). `system` lists the
/// 分类 (an entry picks one by a few words) and the earlier replies' pending cards (「《X》是Y写的」
/// replaces that book's item).
pub fn mock_calls(question: &str, system: &str, today: &str) -> Vec<(&'static str, Value)> {
    let q = question.trim().trim_end_matches(['。', '！', '!']);
    let date = read::date_in(q, today);
    let with_day = |mut v: Value, k: &str| {
        if let Some(d) = &date {
            v[k] = json!(d);
        }
        v
    };
    // 见字如面: 「续写《X》：…」「把文章《X》里的A改成B」「写一篇文章：…」
    if let Some((t, rest)) = q.strip_prefix("续写《").and_then(|r| r.split_once('》')) {
        let add = rest.trim_start_matches(['：', ':']).trim();
        return vec![("pomelo_write_article", json!({ "action": "edit", "find": t, "append": if add.is_empty() { "（模拟续写）接着写下去的一段。" } else { add } }))];
    }
    if let Some((t, rest)) = q.strip_prefix("把文章《").and_then(|r| r.split_once('》')) {
        if let Some((old, new)) = rest.trim_start_matches("里的").split_once("改成") {
            return vec![("pomelo_write_article", json!({ "action": "edit", "find": t, "old": old.trim(), "new": new.trim() }))];
        }
    }
    if let Some(rest) = after(q, "写一篇文章") {
        return vec![("pomelo_write_article", json!({ "action": "add", "content": rest.trim_start_matches(['：', ':']) }))];
    }
    if let Some((what, to)) = q.trim_start_matches('把').split_once("改成") {
        if let Some((name, field)) = what.rsplit_once('的') {
            for (prefix, tool, target, fields) in [
                ("任务", "pomelo_write_task", "task", &[("标题", "title"), ("说明", "note")][..]),
                ("投递", "pomelo_write_job", "job", &[("公司", "company"), ("岗位", "position"), ("城市", "location"), ("渠道", "channel"), ("备注", "new_note")][..]),
                ("出行", "pomelo_write_trip", "trip", &[("名称", "name"), ("出发日期", "depart_on")][..]),
                ("书《", "pomelo_write_work", "title", &[("名称", "new_title"), ("作者", "creator"), ("国家", "country"), ("类型", "type")][..]),
                ("影视《", "pomelo_write_work", "title", &[("名称", "new_title"), ("导演", "creator"), ("国家", "country"), ("类型", "type")][..]),
            ] {
                if let (Some(name), Some((_, key))) = (name.strip_prefix(prefix), fields.iter().find(|(f, _)| *f == field)) {
                    let mut v = json!({"action":"edit"});
                    v[target] = json!(name.trim_end_matches('》').trim());
                    v[*key] = json!(to.trim());
                    if *key == "depart_on" {
                        v = with_day(v, "depart_on");
                    }
                    if tool == "pomelo_write_work" {
                        v["kind"] = json!(if prefix == "书《" { "book" } else { "film" });
                    }
                    return vec![(tool, v)];
                }
            }

        }
    }
    // 一步一步
    if let (Some(parent), Some(title)) = (q.split_once("加个子任务").and_then(|(h, _)| h.strip_prefix('给')), after(q, "加个子任务")) {
        return vec![("pomelo_write_task", json!({ "action": "add", "parent": parent.trim(), "title": title.trim_start_matches(['：', ':']) }))];
    }
    for w in ["提醒我", "新任务", "加个任务", "加一个任务", "添加任务", "加个待办", "记个待办"] {
        if let Some(rest) = after(q, w) {
            let title = without_date_words(rest);
            return if title.is_empty() { vec![] } else { vec![("pomelo_write_task", with_day(json!({ "action": "add", "title": title }), "due_date"))] };
        }
    }
    if let Some(t) = q.strip_prefix("完成了").or_else(|| q.strip_suffix("做完了")).or_else(|| q.strip_suffix("打卡了")).or_else(|| q.strip_suffix("打卡")) {
        return vec![("pomelo_write_task", json!({ "action": "edit", "task": without_date_words(t), "done": true }))];
    }
    if let Some((t, _)) = q.split_once("推到") {
        return vec![("pomelo_write_task", with_day(json!({ "action": "edit", "task": t.trim_start_matches('把').trim() }), "due_date"))];
    }
    // 投石问路
    if let Some(rest) = after(q, "投了") {
        let (company, position) = rest.split_once('的').unwrap_or((rest, ""));
        return vec![("pomelo_write_job", json!({ "action": "add", "company": company, "position": position, "status": "已投递" }))];
    }
    if let (Some(job), Some(note)) = (q.split_once("加个备注").and_then(|(h, _)| h.strip_prefix('给')), after(q, "加个备注")) {
        return vec![("pomelo_write_job", json!({ "action": "edit", "job": job.trim_end_matches("的投递").trim(), "note": note.trim_start_matches(['：', ':']) }))];
    }
    if let Some((job, status)) = q.strip_suffix('了').and_then(|x| x.rsplit_once('进')) {
        if !job.is_empty() && !status.is_empty() && !job.contains(['把', '给']) {
            return vec![("pomelo_write_job", json!({ "action": "edit", "job": job.trim_start_matches("这个"), "status": status }))];
        }
    }
    // 改卡片: 「《X》是Y写的」 — the pending item of that book again, with that author
    if let Some((t, who)) = q.split_once('《').and_then(|(_, r)| r.split_once('》')).and_then(|(t, r)| r.strip_prefix('是').and_then(|w| w.strip_suffix("写的")).map(|w| (t, w.trim()))) {
        let mut v = json!({ "action": "add", "kind": "book", "title": t, "creator": who });
        let listed = system.lines().find(|l| l.starts_with("- 编号 ") && (l.contains(&format!(" · 《{t}》：")) || l.contains(&format!(" · {t}：")))).and_then(|l| l.trim_start_matches("- 编号 ").split(' ').next());
        if let Some(r) = listed {
            v["replace"] = json!(r);
        }
        return vec![("pomelo_write_work", v)];
    }
    // 书影
    let title = q.split_once('《').and_then(|(_, r)| r.split_once('》')).map(|(t, _)| t).filter(|_| ["想读", "想看", "在读", "在看", "完了", "星"].iter().any(|w| q.contains(w)));
    if let Some(t) = title {
        let kind = if q.contains('看') { "film" } else { "book" };
        let rating = q.chars().find(|c| "12345一二三四五两".contains(*c) && q.contains(&format!("{c}星"))).map(|c| "12345一二三四五两".chars().position(|x| x == c).map_or(0, |i| [1, 2, 3, 4, 5, 1, 2, 3, 4, 5, 2][i]));
        let mut v = json!({ "kind": kind, "title": t });
        if let Some(r) = rating {
            v["rating"] = json!(r);
        }
        if q.contains("想读") || q.contains("想看") {
            v["action"] = json!("add");
            v["status"] = json!("todo");
            return vec![("pomelo_write_work", v)];
        }
        if q.contains("完了") {
            v["status"] = json!("done");
        }
        v["action"] = json!("edit");
        return vec![("pomelo_write_work", v)];
    }
    // 随意画画
    if let Some(course) = after(q, "画完了") {
        let (course, lesson) = course.split_once("的").map_or((course, None), |(c, l)| (c, Some(l)));
        let mut v = json!({ "course": course });
        if let Some(l) = lesson {
            v["lesson"] = json!(l);
        }
        return vec![(FINISH_LESSON, v)];
    }
    // 出门走走
    if let Some(name) = after(q, "新出行") {
        return vec![("pomelo_write_trip", with_day(json!({ "action": "add", "name": without_date_words(name) }), "depart_on"))];
    }
    if let Some(rest) = after(q, "装好了") {
        return vec![("pomelo_write_trip", json!({ "action": "edit", "pack": items_in(rest) }))];
    }
    if let Some(rest) = after(q, "加上").or_else(|| after(q, "带上")) {
        return vec![("pomelo_write_trip", json!({ "action": "edit", "add": items_in(rest) }))];
    }
    // 念念不忘
    for w in ["记一下", "记个笔记", "记笔记"] {
        if let Some(rest) = after(q, w) {
            return vec![("pomelo_write_note", json!({ "action": "add", "content": rest.trim_start_matches(['：', ':']) }))];
        }
    }
    if let Some((old, new)) = after(q, "笔记里的").and_then(|r| r.split_once("改成")) {
        return vec![("pomelo_write_note", json!({ "action": "edit", "find": old, "old": old, "new": new }))];
    }
    // 钱来钱往
    if let Some((account, amount)) = q.split_once("余额") {
        if let Ok(n) = amount.trim_start_matches(['是', '：', ':', ' ']).trim_end_matches(['元', '块']).parse::<f64>() {
            return vec![(SET_BALANCE, json!({ "account": account.trim(), "amount": n }))];
        }
    }
    if let Some((what, to)) = q.trim_start_matches('把').split_once("改成") {
        if let Some((name, field)) = what.rsplit_once('的') {
            if field == "备注" {
                return items_in(name).into_iter().map(|find| ("pomelo_write_entry", with_day(json!({"action":"edit","find":without_date_words(&find),"note":to.trim()}), "on"))).collect();
            }
            if let Some(key) = match field { "币种" => Some("currency"), "方向" => Some("flow"), _ => None } {
                let mut v = json!({"action":"edit","find":without_date_words(name)});
                v[key] = json!(to.trim());
                return vec![("pomelo_write_entry", with_day(v, "on"))];
            }
        }
        if let Ok(n) = to.trim().trim_end_matches(['元', '块']).parse::<f64>() {
            return vec![("pomelo_write_entry", with_day(json!({ "action": "edit", "find": without_date_words(what), "amount": n }), "on"))];
        }
    }
    let kinds: Vec<&str> = system.split("支出分类 ").nth(1).map(|r| r.split(['；', '\n']).next().unwrap_or("").split('、').collect()).unwrap_or_default();
    let mut out = vec![];
    for part in q.split(['，', ',', '；', ';', '、', '\n']) {
        let mut rest = part.trim();
        let mut currency = None;
        for (word, code) in [("日元", "JPY"), ("日币", "JPY"), ("円", "JPY"), ("JPY", "JPY"), ("yen", "JPY"), ("新币", "SGD"), ("港币", "HKD"), ("美元", "USD"), ("人民币", "CNY"), ("块钱", ""), ("块", ""), ("元", "")] {
            if let Some(r) = rest.strip_suffix(word) {
                rest = r.trim_end();
                if !code.is_empty() {
                    currency = Some(code);
                }
            }
        }
        let digits = rest.chars().rev().take_while(|c| c.is_ascii_digit() || *c == '.').count();
        let (head, number) = rest.split_at(rest.len() - digits); // ASCII digits: byte count = char count
        let note = without_date_words(head.trim()).trim();
        let Ok(amount) = number.parse::<f64>() else { continue };
        if note.is_empty() || note.ends_with(['？', '?']) {
            continue;
        }
        let income = ["工资", "收入", "报销", "退款", "红包", "奖学金"].iter().any(|w| note.contains(w));
        let mut args = json!({ "action": "add", "flow": if income { "in" } else { "out" }, "amount": amount, "note": note });
        let kind = [("餐饮", &["饭", "餐", "咖啡", "奶茶", "菜", "水果"][..]), ("交通", &["车", "地铁", "公交", "机票"][..])].iter().find(|(_, words)| words.iter().any(|w| note.contains(w))).map(|(k, _)| *k);
        if let Some(k) = kind.filter(|k| !income && kinds.contains(k)) {
            args["kind"] = json!(k);
        }
        if let Some(c) = currency {
            args["currency"] = json!(c);
        }
        if let Some(d) = read::date_in(part, today) {
            args["day"] = json!(d);
        }
        out.push(("pomelo_write_entry", args));
    }
    out
}

#[cfg(test)]
mod tests;
