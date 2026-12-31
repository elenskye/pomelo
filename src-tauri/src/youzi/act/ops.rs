//! What a card item does when confirmed (`Op`, saved as `card_items.input`) and how a record reads on
//! the card. `apply` is the only way a card writes: the same call runs in the rolled-back trial when
//! proposing and in the real write, through each module's own functions (the rules of doing it by hand).
//! - `fingerprint`: an edited record (with its logs / steps / items) as it is, to tell later whether the
//!   edit was taken back (⌘Z restores it exactly). A new record that is gone was taken back too.
//! - `show`: the record's lines on the card; an edit shows the changed ones as 改前 → 改后 and the
//!   lines that name the record (`IDENTITY`), a new one shows everything filled in.
//! - 见字如面: a locked article is refused, and trash requires restore (`writable_article`), when proposing and confirming.

use super::Field;
use crate::modules::common::{err, Tx};
use crate::modules::{articles, books, custom, days, lists, progress, drawing, films, finance, jobs, kinds, notes, packing, todo};
use crate::records::{self, Kind};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    Fixed { id: Option<i64>, patch: Value },
    AddEntry { patch: Value },
    EditEntry { id: i64, patch: Value },
    SetBalance { account: i64, day: String, amount: i64 },
    /// (AddTask, EditTask, AddWork, EditWork: cards from before 2.2.7 only)
    /// A subtask when the patch has `parentId`.
    AddTask { patch: Value },
    /// `done`: the list's circle (完成 / 打卡 / 进度 +1); `log`: progress + n today.
    EditTask {
        id: i64,
        #[serde(default)]
        patch: Option<Value>,
        #[serde(default)]
        done: bool,
        #[serde(default)]
        log: Option<i64>,
    },
    AddJob { patch: Value },
    EditJob { id: i64, patch: Value, #[serde(default)] step: Option<jobs::Step>, #[serde(default)] append: Option<String>, #[serde(default)] follow_up: bool },
    AddWork { module: String, patch: Value },
    EditWork { module: String, id: i64, patch: Value },
    EditLesson { id: i64, patch: Value },
    AddTrip { patch: Value, template: Option<i64> },
    /// New items by name; trip item ids to mark packed.
    EditTrip { id: i64, #[serde(default, skip_serializing_if = "Option::is_none")] patch: Option<Value>, add: Vec<String>, pack: Vec<i64>, #[serde(default)] unpack: Vec<i64> },
    AddNote { patch: Value },
    EditNote { id: i64, patch: Value },
    /// 见字如面: the patch is the whole new text.
    AddArticle { patch: Value },
    /// The change itself, applied to the text as it is when written (a card's two items on one article follow each other).
    EditArticle { id: i64, edit: Rewrite },
    /// 待办, 书影游, 网址 (record.rs): the shared tool's calls, run in order.
    Record { tool: String, calls: Vec<Value> },
    /// days.rs, made.rs: `id` None = a new one; the patch is that file's.
    Day { id: Option<i64>, patch: Value },
    /// `module`: list/编号 or progress/编号.
    Item { module: String, id: Option<i64>, patch: Value },
    Delete(super::delete::Doom),
}

/// How an article's text changes: the whole new text, or 润色 (`old` → `new`, once), and / or 续写 (`append`
/// as new paragraphs after the line where `after` ends, else at the end).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Rewrite {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old: Option<String>,
    #[serde(default)]
    pub new: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub append: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    #[serde(default)]
    pub pinned: Option<bool>,
    #[serde(default)]
    pub archived: Option<bool>,
    #[serde(default)]
    pub restore: bool,
}

impl Rewrite {
    /// polish | continue | "" (the whole text given).
    pub fn how(&self) -> &'static str {
        if self.content.is_some() || (self.old.is_none() && self.append.is_none()) {
            ""
        } else if self.old.is_some() {
            "polish"
        } else {
            "continue"
        }
    }

    /// The text after it; None when what it names isn't in `text`.
    pub fn apply(&self, text: &str) -> Option<String> {
        if let Some(c) = &self.content {
            return Some(c.clone());
        }
        let mut t = text.to_string();
        if let Some(old) = &self.old {
            // as given, else both trimmed (models add a newline)
            t = if t.contains(old.as_str()) {
                t.replacen(old.as_str(), &self.new, 1)
            } else {
                let o = old.trim();
                if o.is_empty() || !t.contains(o) {
                    return None;
                }
                t.replacen(o, self.new.trim(), 1)
            };
        }
        if let Some(add) = &self.append {
            t = match &self.after {
                None if t.trim().is_empty() => add.clone(),
                None => format!("{}\n\n{add}{}", t.trim_end(), if t.ends_with('\n') { "\n" } else { "" }),
                Some(at) => {
                    let (at, i) = match t.find(at.as_str()) {
                        Some(i) => (at.as_str(), i),
                        None => (at.trim(), t.find(at.trim()).filter(|_| !at.trim().is_empty())?),
                    };
                    let end = i + at.len();
                    let line_end = t[end..].find('\n').map_or(t.len(), |k| end + k);
                    format!("{}\n\n{add}{}", &t[..line_end], &t[line_end..])
                }
            };
        }
        Some(t)
    }
}

/// A record a card wrote or will change, opened like a 全局搜索 hit.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Written {
    pub module: String,
    pub kind: String,
    pub id: i64,
    pub parent: Option<i64>,
    pub day: Option<String>,
    /// Not there any more, or (an edit) back to how it was: ⌘Z, deleted.
    pub gone: bool,
    /// An edit: the record's fingerprint before it.
    #[serde(skip)]
    pub before: Option<String>,
}

pub(super) fn rec(module: &str, kind: &str, id: i64, parent: Option<i64>, day: Option<String>) -> Written {
    Written { module: module.into(), kind: kind.into(), id, parent, day, gone: false, before: None }
}

pub(super) fn task_rec(t: &todo::Task) -> Written {
    rec("todo", "task", t.id, Some(t.goal_id.map_or(t.group_id, |g| -g)), t.due_date.clone())
}

pub fn work_kind(module: &str) -> &'static str {
    if module == "books" { "book" } else { "film" }
}

pub(super) fn patch<T: serde::de::DeserializeOwned>(v: &Value) -> Result<T, String> {
    serde_json::from_value(v.clone()).map_err(|e| format!("参数不对：{e}"))
}

impl Op {
    /// The record an edit changes (kind, id); None for a new one.
    pub fn target(&self) -> Option<(&'static str, i64)> {
        Some(match self {
            Op::Fixed { id: Some(id), .. } => ("fixed", *id),
            Op::EditEntry { id, .. } => ("entry", *id),
            Op::SetBalance { account, .. } => ("account", *account),
            Op::EditTask { id, .. } => ("task", *id),
            Op::EditJob { id, .. } => ("job", *id),
            Op::EditWork { module, id, .. } => (work_kind(module), *id),
            Op::EditLesson { id, .. } => ("lesson", *id),
            Op::EditTrip { id, .. } => ("trip", *id),
            Op::EditNote { id, .. } => ("note", *id),
            Op::EditArticle { id, .. } => ("article", *id),
            Op::Record { tool, calls } => super::record::target(tool, calls).map(|(k, id)| (k.key(), id))?,
            Op::Day { id: Some(id), .. } => ("day", *id),
            Op::Item { module, id: Some(id), patch } => (if module.starts_with("list/") { "list_item" } else if patch["isCourse"] == true { "progress_course" } else { "progress_lesson" }, *id),
            _ => return None,
        })
    }

    /// The edited record as a card line source (a balance reads on its day).
    pub fn before(&self, c: &Connection) -> Result<Option<Written>, String> {
        let Some((kind, id)) = self.target() else { return Ok(None) };
        Ok(Some(match self {
            Op::SetBalance { day, .. } => rec("finance", "account", id, None, Some(day.clone())),
            Op::Record { .. } => super::record::written(c, Kind::parse(kind).ok_or("不认识的记录")?, id)?,
            Op::EditTask { .. } => task_rec(&todo::task(c, id)?),
            Op::EditLesson { .. } => rec("drawing", "lesson", id, Some(drawing::lesson(c, id)?.course_id), None),
            Op::Item { module, .. } | Op::EditWork { module, .. } => rec(module, kind, id, None, None),
            _ => rec(module_of(kind), kind, id, None, None),
        }))
    }
}

fn module_of(kind: &str) -> &'static str {
    match kind {
        "entry" | "account" | "fixed" => "finance",
        "day" => "days",
        "bookmark" => "bookmarks",
        "task" => "todo",
        "job" => "jobs",
        "book" => "books",
        "film" => "films",
        "lesson" => "drawing",
        "trip" => "packing",
        "article" => "articles",
        _ => "notes",
    }
}

/// 柚子 never writes a locked article or one in the trash (nor reads them: data.rs `readable_articles`).
/// Restoration is explicit and never unlocks an article.
pub(crate) fn writable_article(c: &Connection, id: i64, restore: bool) -> Result<(), String> {
    let s = articles::list(c, &articles::Filter { view: Some("any".into()), id: Some(id), ..Default::default() })?.pop().ok_or("找不到这篇文章，可能已经被删除了")?;
    if s.locked {
        return Err("这篇加密了：柚子不看也不改加密的文章".into());
    }
    if restore && !s.trashed { return Err("这篇不在废纸篓，请去掉 restore".into()) }
    if s.trashed && !restore {
        return Err("这篇在废纸篓里：先捡回来再改".into());
    }
    Ok(())
}

/// Writes one item with the module's own functions; the record it wrote.
pub fn apply(c: &Connection, op: &Op, today: &str) -> Result<Written, String> {
    Ok(match op {
        Op::Record { tool, calls } => super::record::apply(c, tool, calls, today)?,
        Op::Day { .. } => super::days::apply(c, op, today)?,
        Op::Item { .. } => super::made::apply(c, op, today)?,
        Op::Delete(_) => super::delete::apply(c, op, today)?,
        Op::Fixed { id, patch: p } => {
            let f = match id {
                Some(id) => finance::update_fixed(c,*id,patch(p)?,today)?,
                None => finance::create_fixed(c,patch(p)?,today)?,
            };
            rec("finance","fixed",f.id,None,None)
        }
        Op::AddEntry { patch: p } => {
            let e = finance::create_entry(c, patch(p)?)?;
            rec("finance", "entry", e.id, None, Some(e.day))
        }
        Op::EditEntry { id, patch: p } => {
            let e = finance::update_entry(c, *id, patch(p)?)?;
            rec("finance", "entry", e.id, None, Some(e.day))
        }
        Op::SetBalance { account, day, amount } => {
            finance::save_balances(c, day, &[finance::BalanceInput { account_id: *account, amount: Some(*amount) }], &[])?;
            rec("finance", "account", *account, None, Some(day.clone()))
        }
        Op::AddTask { patch: p } => task_rec(&todo::create_task_on(c, patch(p)?, today)?),
        Op::EditTask { id, patch: p, done, log } => {
            let tx = Tx::begin(c)?;
            if let Some(p) = p {
                todo::update_task_on(&tx, *id, patch(p)?, today)?;
            }
            if *done {
                todo::set_done_on(&tx, *id, true, today)?;
            }
            if let Some(n) = log {
                todo::log_on(&tx, *id, today, *n, today)?;
            }
            tx.commit()?;
            task_rec(&todo::task(c, *id)?)
        }
        Op::AddJob { patch: p } => rec("jobs", "job", jobs::create_job(c, patch(p)?, today)?.id, None, None),
        Op::EditJob { id, patch: p, step, append, follow_up } => {
            // Earlier items on this card may already have changed another step.
            let j = jobs::job(c, *id, today)?;
            let mut update: jobs::JobPatch = patch(p)?;
            if let Some(step) = step {
                let mut steps = j.steps;
                match steps.iter_mut().find(|s| s.status_id == step.status_id) {
                    Some(s) if s.done || step.done => *s = step.clone(),
                    None if step.done => steps.push(step.clone()),
                    _ => return Err("没有勾上这一步，请核对 status".into()),
                }
                update.steps = Some(steps);
            }
            if let Some(note) = append {
                update.note = Some(Some(match j.note {
                    Some(old) => format!("{old}\n{note}"),
                    None => note.clone(),
                }));
            }
            if step.is_some() || append.is_some() || p != &json!({}) { jobs::update_job(c, *id, update, today)?; }
            if *follow_up { jobs::follow_up(c, *id, today)?; }
            rec("jobs", "job", *id, None, None)
        }
        Op::AddWork { module, patch: p } => {
            let id = if module == "books" { books::create(c, patch(p)?)?.id } else { films::create(c, patch(p)?)?.id };
            rec(module, work_kind(module), id, None, None)
        }
        Op::EditWork { module, id, patch: p } => {
            if module == "books" {
                books::update(c, *id, patch(p)?)?;
            } else {
                films::update(c, *id, patch(p)?)?;
            }
            rec(module, work_kind(module), *id, None, None)
        }
        Op::EditLesson { id, patch: p } => {
            let l = drawing::update_lesson(c, *id, patch(p)?)?;
            rec("drawing", "lesson", l.id, Some(l.course_id), None)
        }
        Op::AddTrip { patch: p, template } => rec("packing", "trip", packing::create_trip(c, patch(p)?, *template)?.id, None, None),
        Op::EditTrip { id, patch: p, add, pack, unpack } => {
            packing::trip(c, *id)?;
            let tx = Tx::begin(c)?;
            if let Some(p) = p {
                packing::update_trip(&tx, *id, patch(p)?)?;
            }
            for name in add {
                packing::create_item(&tx, packing::List::Trip, *id, packing::ItemPatch { name: Some(name.clone()), ..Default::default() })?;
            }
            for item in pack.iter().chain(unpack) {
                if packing::item(&tx, packing::List::Trip, *item)?.parent_id != *id {
                    return Err("这件物品不在这次出行里".into());
                }
                packing::update_item(&tx, packing::List::Trip, *item, packing::ItemPatch { packed: Some(pack.contains(item)), ..Default::default() })?;
            }
            tx.commit()?;
            rec("packing", "trip", *id, None, None)
        }
        Op::AddNote { patch: p } => rec("notes", "note", notes::create(c, patch(p)?)?.id, None, None),
        Op::EditNote { id, patch: p } => rec("notes", "note", notes::update(c, *id, patch(p)?)?.id, None, None),
        Op::AddArticle { patch: p } => rec("articles", "article", articles::create(c, patch(p)?)?.id, None, None),
        Op::EditArticle { id, edit } => {
            writable_article(c, *id, edit.restore)?;
            if edit.restore { articles::restore(c, *id)?; }
            let now = articles::get(c, *id, None)?.content;
            let next = edit.apply(&now).ok_or("文章里已经没有要改的那一段了（可能刚改过）：再说一次要改哪里")?;
            if next != now || edit.pinned.is_some() || edit.archived.is_some() {
                articles::update(c, *id, articles::Patch { content: (next != now).then_some(next), pinned: edit.pinned, archived: edit.archived, ..Default::default() }, None)?;
            }
            rec("articles", "article", *id, None, None)
        }
    })
}

// ---------- fingerprints ----------

/// The record's rows (first query: the record itself; None when it is gone), hashed (FNV-1a).
pub fn fingerprint(c: &Connection, kind: &str, id: i64) -> Option<String> {
    let sqls: &[&str] = match kind {
        "fixed" => &["SELECT * FROM fin_fixed WHERE id = ?1"],
        "day" => &["SELECT * FROM days WHERE id = ?1", "SELECT * FROM day_gifts WHERE day_id = ?1 ORDER BY id"],
        "list_item" => &["SELECT * FROM list_items WHERE id = ?1"],
        "progress_course" => &["SELECT * FROM progress_courses WHERE id = ?1"],
        "progress_lesson" => &["SELECT * FROM progress_lessons WHERE id = ?1"],
        "entry" => &["SELECT * FROM fin_entries WHERE id = ?1"],
        "account" => &["SELECT id FROM fin_accounts WHERE id = ?1", "SELECT * FROM fin_balances WHERE account_id = ?1 ORDER BY day"],
        "task" => &["SELECT * FROM todo_tasks WHERE id = ?1", "SELECT * FROM todo_logs WHERE task_id = ?1 ORDER BY id"],
        "log" => &["SELECT * FROM todo_logs WHERE id = ?1"],
        "goal" => &["SELECT * FROM todo_goals WHERE id = ?1"],
        "group" => &["SELECT * FROM todo_groups WHERE id = ?1"],
        "bookmark" => &["SELECT id, parent_id, kind, title, url, on_home FROM bookmarks WHERE id = ?1"],
        "game" => &["SELECT * FROM games WHERE id = ?1", "SELECT * FROM game_replays WHERE game_id = ?1 ORDER BY id"],
        "job" => &["SELECT * FROM jobs WHERE id = ?1", "SELECT * FROM job_steps WHERE job_id = ?1 ORDER BY id"],
        "book" => &["SELECT * FROM books WHERE id = ?1", "SELECT * FROM book_rereads WHERE book_id = ?1 ORDER BY id"],
        "film" => &["SELECT * FROM films WHERE id = ?1", "SELECT * FROM film_rereads WHERE film_id = ?1 ORDER BY id"],
        "lesson" => &["SELECT * FROM drawing_lessons WHERE id = ?1"],
        "trip" => &["SELECT * FROM trips WHERE id = ?1", "SELECT * FROM trip_items WHERE trip_id = ?1 ORDER BY id"],
        "note" => &["SELECT * FROM notes WHERE id = ?1"],
        "article" => &["SELECT * FROM articles WHERE id = ?1", "SELECT * FROM article_tags WHERE article_id = ?1 ORDER BY tag"],
        _ => return None,
    };
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |b: &[u8]| {
        for x in b {
            h = (h ^ *x as u64).wrapping_mul(0x0100_0000_01b3);
        }
    };
    for (i, sql) in sqls.iter().enumerate() {
        let mut st = c.prepare(sql).ok()?;
        let n = st.column_count();
        let mut rows = st.query([id]).ok()?;
        let mut any = false;
        while let Ok(Some(r)) = rows.next() {
            any = true;
            for k in 0..n {
                eat(format!("{:?}\u{1f}", r.get_ref(k).ok()?).as_bytes());
            }
            eat(b"\n");
        }
        if i == 0 && !any {
            return None;
        }
    }
    Some(format!("{h:016x}"))
}

// ---------- how a record reads ----------

/// One line of a record on the card (None = empty).
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub label: String,
    pub value: Option<String>,
    /// Long text (shown with its changes marked).
    pub long: bool,
}

pub(super) fn line(label: &'static str, value: Option<String>) -> Line {
    Line { label: label.into(), value, long: false }
}

fn slash(d: &str) -> String {
    d.replace('-', "/")
}

fn status_label(module: &str, s: crate::modules::common::Status) -> Option<String> {
    use crate::modules::common::Status;
    let verb = match module {
        "books" => "读",
        "films" => "看",
        "games" => "玩",
        _ => "画",
    };
    match s {
        Status::Unmarked => None,
        Status::Todo => Some(format!("想{verb}")),
        Status::Doing => Some(format!("在{verb}")),
        Status::Done => Some(format!("{verb}完了")),
    }
}

fn when(t: &todo::Task) -> Option<String> {
    match (&t.task_type, &t.start_date, &t.due_date) {
        (todo::TaskType::Repeat, _, Some(d)) => Some(format!("下一次 {}", slash(d))),
        (_, Some(s), Some(d)) => Some(format!("{} 至 {}", slash(s), slash(d))),
        (_, Some(s), None) => Some(format!("{} 起", slash(s))),
        (_, None, Some(d)) => Some(format!("截止 {}", slash(d))),
        _ => None,
    }
}

fn task_state(c: &Connection, t: &todo::Task) -> String {
    let on = records::done_day(c, t).map(|d| slash(&d));
    match t.task_type {
        // (3 / 3 may still go to 4 / 3)
        todo::TaskType::Progress if t.done => format!("已完成（{}{}{}）", t.count, t.target.map(|n| format!(" / {n}")).unwrap_or_default(), on.map(|d| format!("，{d}")).unwrap_or_default()),
        _ if t.done => format!("已完成{}", on.map(|d| format!("（{d}）")).unwrap_or_default()),
        todo::TaskType::Normal => "没完成".into(),
        todo::TaskType::Repeat => format!("做了 {} 次", t.count),
        todo::TaskType::Checkin => format!("打卡 {} 天{}", t.count, if t.logged_today { "，今天打过了" } else { "" }),
        todo::TaskType::Progress => match t.target {
            Some(n) => format!("{} / {n}{}", t.count, t.unit.as_deref().unwrap_or("")),
            None => format!("{}{}", t.count, t.unit.as_deref().unwrap_or("")),
        },
    }
}

/// What kind of task, for one that isn't 普通: 「重复：每 3 天，一共 5 次」.
fn task_type(t: &todo::Task) -> Option<String> {
    let rule = t.repeat_rule.as_deref().map(super::super::data::rule_text).unwrap_or_default();
    match t.task_type {
        todo::TaskType::Normal => None,
        todo::TaskType::Repeat => Some(format!("重复：{rule}{}{}", t.repeat_total.map(|n| format!("，一共 {n} 次")).unwrap_or_default(), t.plan_date.as_deref().map(|d| format!("，从 {} 起", slash(d))).unwrap_or_default())),
        todo::TaskType::Checkin => Some(format!("打卡：{rule}")),
        todo::TaskType::Progress => Some(format!("进度：一共 {}{}", t.target.unwrap_or(0), t.unit.as_deref().unwrap_or(""))),
    }
}

/// The record's lines on the card (`fresh`: just made — a new task's 没完成 isn't worth a line).
pub fn show(c: &Connection, w: &Written, today: &str, fresh: bool) -> Result<Vec<Line>, String> {
    let yes = |b: bool| Some(if b { "是" } else { "否" }.to_string());
    Ok(match w.kind.as_str() {
        "day" => {
            let d = days::get(c,today,w.id)?;
            let repeat = match d.repeat { days::Repeat::None => "不重复", days::Repeat::Year => "每年", days::Repeat::Month => "每月", days::Repeat::Week => "每周" };
            vec![line("名称",Some(d.name)), line("类型",Some(d.kind.label().into())), line("日期",Some(d.date)), line("重复",Some(repeat.into())),
                line("提前提醒",(!d.remind.is_empty()).then(|| d.remind.iter().map(|n| format!("{n}天")).collect::<Vec<_>>().join("、"))),
                line("置顶",yes(d.pinned)), line("备注",d.note), line("点子",d.ideas),
                line("礼物",(!d.gifts.is_empty()).then(|| d.gifts.iter().map(|g| format!("{} {}",g.year,g.gift)).collect::<Vec<_>>().join("\n")))]
        }
        "list_item" => {
            let i = lists::item(c,w.id)?;
            let mut v = vec![line("模块",Some(custom::get(c,i.module_id)?.name)),line("名称",Some(i.name))];
            for f in lists::fields(c,i.module_id)? {
                let value = i.values.get(&f.id.to_string()).map(|x| lists::value_text(&f,x));
                v.push(Line { label: format!("字段 · {}", f.name), value, long: false });
            }
            v
        }
        "progress_course" => {
            let co = progress::course(c,w.id)?;
            vec![line("模块",Some(custom::get(c,co.module_id)?.name)),line("课程",Some(co.name)),line("备注",co.note)]
        }
        "progress_lesson" => {
            let l = progress::lesson(c,w.id)?;
            let co = progress::course(c,l.course_id)?;
            let names = kinds::name_map(c,&w.module)?;
            let status = match l.status.as_str() { "done" => "已完成", "doing" => "进行中", _ => "未开始" };
            vec![line("模块",Some(custom::get(c,co.module_id)?.name)),line("课程",Some(co.name)),line("编号",l.code),line("标题",Some(l.title)),
                line("类型",l.kind_id.and_then(|k| names.get(&k).cloned())),line("状态",Some(status.into())),line("完成月份",l.finished_month),line("备注",l.note)]
        }
        "fixed" => {
            let f = finance::fixed(c,w.id)?;
            let income = f.flow == finance::Flow::In;
            let names = kinds::name_map(c,if income { finance::IN_KINDS } else { finance::OUT_KINDS })?;
            vec![line("名称",Some(f.name)),line("收支",Some(if income { "收入" } else { "支出" }.into())),line("金额",Some(super::data::money(f.amount,f.currency))),
                line("分类",f.kind_id.and_then(|k| names.get(&k).cloned())),line("周期",Some(f.rule)),line("下次",Some(f.next_day)),line("停用",yes(f.stopped)),line("备注",f.note),
                // a past 「下次」 books what is due at once: said on the card
                line("已入账",{
                    let (n, last): (i64, Option<String>) = c.query_row("SELECT count(*), max(day) FROM fin_entries WHERE fixed_id=?1",[w.id],|r| Ok((r.get(0)?,r.get(1)?))).map_err(err)?;
                    last.map(|d| format!("{n} 笔，到 {}",slash(&d)))
                })]
        }
        "entry" => {
            let e = finance::entry(c, w.id)?;
            let original = e.refund_of.map(|id| finance::entry(c,id)).transpose()?.map(|o| {
                format!("{} {} {}〔entry {}〕",o.day,o.note.unwrap_or_default(),super::data::money(o.amount,o.currency),o.id)
            });
            let inflow = e.flow == finance::Flow::In;
            let names = kinds::name_map(c, if inflow { finance::IN_KINDS } else { finance::OUT_KINDS })?;
            let day = match &e.end_day {
                Some(end) => format!("{} 至 {}", slash(&e.day), slash(end)),
                None => slash(&e.day),
            };
            vec![
                line("原支出", original),
                line("收支", Some(if e.is_refund { "退款" } else if inflow { "收入" } else { "支出" }.into())),
                line("金额", Some(super::super::data::money(e.amount, e.currency))),
                line("日期", Some(day)),
                line("分类", Some(e.kind_id.and_then(|k| names.get(&k).cloned()).unwrap_or_else(|| "未分类".into()))),
                line("备注", e.note),
            ]
        }
        "account" => {
            let a = finance::account(c, w.id)?;
            let day = w.day.clone().unwrap_or_else(|| today.to_string());
            let last: Option<(String, i64)> = c
                .query_row("SELECT day, amount FROM fin_balances WHERE account_id = ?1 AND day <= ?2 ORDER BY day DESC LIMIT 1", rusqlite::params![w.id, day], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()
                .map_err(err)?;
            let balance = last.map(|(d, n)| {
                let m = super::super::data::money(n, a.currency);
                if d == day { m } else { format!("{m}（{}）", slash(&d)) }
            });
            vec![line("账户", Some(a.name)), line("日期", Some(slash(&day))), line("余额", balance)]
        }
        "task" => {
            let t = todo::task_view(c, w.id)?;
            let mut place = vec![todo::group(c, t.group_id)?.name];
            if let Some(g) = t.goal_id {
                place.push(todo::goal(c, g)?.name);
            }
            if let Some(p) = t.parent_id {
                place.push(todo::task(c, p)?.title);
            }
            let mut v = vec![line("任务", Some(t.title.clone())), line("在", Some(place.join(" / "))), line("时间", when(&t)), Line { label: "内容".into(), value: t.note.clone(), long: true }, line("链接", t.link.clone()), line("类型", task_type(&t))];
            if !fresh || t.done {
                v.push(line("状态", Some(task_state(c, &t))));
            }
            v
        }
        // one time a task was done: its day, and what of the task hangs on it
        "log" => {
            let l = todo::log(c, w.id)?;
            let t = todo::task_view(c, l.task_id)?;
            let next = t.due_date.as_deref().filter(|_| t.task_type == todo::TaskType::Repeat && !t.done).map(slash);
            vec![line("任务", Some(t.title.clone())), line("日期", Some(slash(&l.day))), line("数量", (t.task_type == todo::TaskType::Progress).then(|| format!("+{}", l.amount))), line("下一次", next), line("状态", t.done.then(|| task_state(c, &t)))]
        }
        "job" => {
            let j = jobs::job(c, w.id, today)?;
            let sts = jobs::statuses(c)?;
            let channels = kinds::name_map(c, jobs::CHANNELS)?;
            let progress = j.status_id.and_then(|s| sts.iter().find(|x| x.id == s)).map(|s| {
                let day = j.steps.iter().find(|x| x.status_id == s.id && x.done).and_then(|x| x.done_on.clone());
                [Some(s.name.clone()), day.map(|d| slash(&d))].into_iter().flatten().collect::<Vec<_>>().join(" · ")
            });
            vec![
                line("公司", Some(j.company)),
                line("岗位", j.position),
                line("地点", j.location),
                line("渠道", j.kind_id.and_then(|k| channels.get(&k).cloned())),
                line("链接",j.link),
                line("跟进",j.followed_on),
                line("时间线",Some(j.steps.iter().filter(|x| x.done).filter_map(|x| sts.iter().find(|s| s.id == x.status_id).map(|s| format!("{} {}",s.name,x.done_on.as_deref().unwrap_or("")))).collect::<Vec<_>>().join("、"))),
                line("进度", progress),
                Line { label: "备注".into(), value: j.note, long: true },
            ]
        }
        "goal" => {
            let g = todo::goal(c, w.id)?;
            let state = match g.status {
                todo::GoalStatus::Active => "进行中",
                todo::GoalStatus::Done => "已完成",
                todo::GoalStatus::Paused | todo::GoalStatus::Abandoned => "暂停",
            };
            let days = [g.start_date.as_deref().map(|d| format!("{} 起", slash(d))), g.end_date.as_deref().map(|d| format!("截止 {}", slash(d)))].into_iter().flatten().collect::<Vec<_>>().join("，");
            let mut v = vec![line("名称", Some(g.name)), line("在", Some(todo::group(c, g.group_id)?.name)), line("时间", Some(days).filter(|d| !d.is_empty())), Line { label: "备注".into(), value: g.note, long: true }, Line { label: "复盘".into(), value: g.review, long: true }];
            if !fresh || g.status != todo::GoalStatus::Active {
                v.push(line("状态", Some(state.into())));
            }
            v
        }
        "group" => vec![line("名称", Some(todo::group(c, w.id)?.name))],
        "bookmark" => super::bookmarks::show(c, w.id)?,
        "book" | "film" | "game" => {
            let kind = Kind::parse(&w.kind).ok_or("不认识的记录")?;
            let r = records::work(c, kind, w.id)?;
            let names = kinds::name_map(c, kind.module())?;
            let (by, done, again) = match kind {
                Kind::Book => ("作者", "读完", "重读"),
                Kind::Film => ("导演", "看完", "重看"),
                _ => ("平台", "通关", "二周目起"),
            };
            let times: Vec<String> = r.again.iter().map(|x| [x.year.as_ref().map(|y| format!("{y} 年")), x.rating.map(|n| format!("{n} 星"))].into_iter().flatten().collect::<Vec<_>>().join(" ")).collect();
            vec![
                line("名称", Some(r.title)),
                line(by, r.by),
                line("国家", r.country),
                line("类型", r.kind_id.and_then(|k| names.get(&k).cloned())),
                line("状态", status_label(kind.module(), r.status)),
                line("星级", r.rating.map(|r| format!("{r} 星"))),
                line(done, r.year.map(|y| format!("{y} 年"))),
                line(again, (!times.is_empty()).then(|| times.join("、"))),
                Line { label: "备注".into(), value: r.note, long: true },
            ]
        }
        "lesson" => {
            let l = drawing::lesson(c, w.id)?;
            let name = [l.code.clone(), Some(l.title.clone())].into_iter().flatten().collect::<Vec<_>>().join(" ");
            vec![
                line("课程", Some(drawing::course(c, l.course_id)?.name)),
                line("课节", Some(name)),
                line("状态", status_label("drawing", l.status)),
                line("备注", l.note),
                line("画完", l.finished_month.map(|m| slash(&m))),
            ]
        }
        "trip" => {
            let t = packing::trip(c, w.id)?;
            vec![
                line("出行", Some(t.name)),
                line("备注", t.note),
                line("出发", t.depart_on.map(|d| slash(&d))),
                line("模板", t.template_name),
                line("物品", Some(format!("共 {} 件 · 装好 {} 件", t.total, t.packed))),
            ]
        }
        "note" => {
            let n = notes::get(c,w.id)?;
            vec![Line { label: "内容".into(), value: Some(n.content), long: true },line("置顶",yes(n.pinned))]
        }
        // an edit's 内容 is the part it changes (make.rs `changed_part`), not the whole text twice
        "article" => {
            let a = articles::get(c, w.id, None)?;
            let words = articles::plain_text(&a.content).chars().filter(|x| !x.is_whitespace()).count();
            let mut v = vec![
                line("标题", Some(super::super::data::article_title(&a.title))),
                line("标签", (!a.tags.is_empty()).then(|| a.tags.iter().map(|t| format!("#{t}")).collect::<Vec<_>>().join(" "))),
                line("置顶",yes(a.pinned)), line("归档",yes(a.archived)), line("废纸篓",yes(a.trashed_at.is_some())),
                line("字数", Some(format!("{words} 字"))),
            ];
            if fresh {
                v.push(Line { label: "内容".into(), value: Some(a.content), long: true });
            }
            v
        }
        k => return Err(format!("不认识的记录：{k}")),
    })
}

/// The lines that name a record (kept on an edit even when unchanged).
const IDENTITY: &[(&str, &[&str])] = &[
    ("day", &["名称","日期"]),
    ("bookmark", &["名称","网址"]),
    ("fixed", &["名称"]),
    ("list_item", &["模块","名称"]),
    ("progress_course", &["模块","课程"]),
    ("progress_lesson", &["模块","课程","标题"]),
    ("entry", &["日期", "备注", "金额"]),
    ("account", &["账户"]),
    ("task", &["任务", "在"]),
    ("log", &["任务", "日期", "数量"]),
    ("job", &["公司", "岗位"]),
    ("book", &["名称"]),
    ("film", &["名称"]),
    ("game", &["名称", "平台"]),
    ("goal", &["名称"]),
    ("group", &["名称"]),
    ("lesson", &["课程", "课节"]),
    ("note", &["内容"]),
    ("trip", &["出行"]),
    ("article", &["标题"]),
];

fn value<'a>(lines: &'a [Line], label: &str) -> Option<&'a str> {
    lines.iter().find(|l| l.label == label).and_then(|l| l.value.as_deref())
}

/// A short name for the record (option labels, the model's answer, exports).
pub fn name_of(kind: &str, lines: &[Line]) -> String {
    let v = |l: &str| value(lines, l);
    let s = match kind {
        "entry" => {
            let day = v("日期").map(|d| d.get(5..).unwrap_or(d).to_string());
            [day.as_deref(), v("备注").or(v("分类")), v("金额"), v("原支出")].into_iter().flatten().collect::<Vec<_>>().join(" ")
        }
        "list_item" | "progress_course" | "progress_lesson" => [v("模块"),v("课程"),v("名称").or(v("标题"))].into_iter().flatten().collect::<Vec<_>>().join(" · "),
        "day" => [v("名称"),v("日期")].into_iter().flatten().collect::<Vec<_>>().join(" · "),
        "bookmark" => v("名称").filter(|n| !n.is_empty()).or(v("网址")).unwrap_or_default().into(),
        "account" => v("账户").unwrap_or_default().to_string(),
        "task" => v("任务").unwrap_or_default().to_string(),
        "log" => [v("任务"), v("日期"), v("数量")].into_iter().flatten().collect::<Vec<_>>().join(" "),
        "job" => [v("公司"), v("岗位")].into_iter().flatten().collect::<Vec<_>>().join(" · "),
        "lesson" => [v("课程"), v("课节")].into_iter().flatten().collect::<Vec<_>>().join(" · "),
        "trip" => v("出行").unwrap_or_default().to_string(),
        "article" => format!("《{}》", v("标题").unwrap_or_default()),
        "note" => crate::youzi::data::clip(v("内容").unwrap_or_default(), 30),
        _ => v("名称").map(|n| if kind == "book" || kind == "game" { format!("《{n}》") } else { n.to_string() }).unwrap_or_default(),
    };
    s.replace('\n', " ")
}

const EMPTY: &str = "（空）";

/// The card's fields: everything filled in (new), or what changes plus what names it (edit).
pub fn fields(kind: &str, before: Option<&[Line]>, after: &[Line]) -> Vec<Field> {
    let Some(before) = before else {
        return after.iter().filter_map(|l| l.value.clone().map(|v| Field { label: l.label.clone(), before: None, after: v, long: l.long })).collect();
    };
    let names = IDENTITY.iter().find(|(k, _)| *k == kind).map_or(&[][..], |(_, n)| *n);
    after
        .iter()
        .filter_map(|l| {
            let b = value(before, &l.label);
            let a = l.value.as_deref();
            if b != a {
                Some(Field { label: l.label.clone(), before: Some(b.unwrap_or(EMPTY).into()), after: a.unwrap_or(EMPTY).into(), long: l.long })
            } else {
                a.filter(|_| names.contains(&l.label.as_str())).map(|a| Field { label: l.label.clone(), before: None, after: a.into(), long: l.long })
            }
        })
        .collect()
}

/// What changes, in a line: 「金额 ¥35 → ¥40；分类 餐饮 → 交通」 (long text: 「内容改了」).
pub fn changes(fields: &[Field]) -> String {
    fields
        .iter()
        .filter_map(|f| {
            let b = f.before.as_deref()?;
            Some(if f.long { format!("{}改了", f.label) } else { format!("{} {b} → {}", f.label, f.after) })
        })
        .collect::<Vec<_>>()
        .join("；")
}
