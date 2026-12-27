//! What Muse (the 云端 MCP) sees of the four modules it may write (write.rs): 待办 (group, goal, task, and a task's log),
//! 书单, 影单, 游戏单. The local MCP and 柚子 get none of this.
//! - A record is always said by its kind and id, 「〔task 12〕」 (`data::tag`): in the modules' views (`data::run_as`), the
//!   search's results (`tag_found`) and here; edits and deletes take exactly those.
//! - `show`: one record as it is, every field Muse can set (what pomelo_read gives, and what a write answers with, long
//!   texts cut). `tree`: the groups and goals, or every task of one of them (done ones and subtasks too), so nothing
//!   there is out of reach.
//! - Names Muse writes (分组, 目标, 上一层任务, 类型, 平台) are matched here (`find_*`): the same name, or an id; none or
//!   several → an error listing what there is, nothing guessed.
//! - `doomed`: what a delete would take, in words with counts, and `print`: a hash of all of it as stored, so a
//!   confirmation holds only while nothing in it changed.

use crate::modules::attachments::{self, Owner};
use crate::modules::common::{self, Reread, Status};
use crate::modules::{books, films, games, kinds, todo};
use crate::youzi::cite;
use crate::youzi::data::{self, clip, tag};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::collections::HashSet;

/// Names listed in one line before 「等 N 个」.
const NAMES: usize = 30;
/// A task's logs shown (the newest); read whole, enough to find an old one's 编号.
const LOGS: usize = 10;
const ALL_LOGS: usize = 400;
/// A long text in a write's answer.
const LONG: usize = 200;

/// In the order a delete takes them (what holds others first).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Group,
    Goal,
    Task,
    Log,
    Book,
    Film,
    Game,
}

impl Kind {
    pub const ALL: [Kind; 7] = [Kind::Group, Kind::Goal, Kind::Task, Kind::Log, Kind::Book, Kind::Film, Kind::Game];
    pub const MEDIA: [Kind; 3] = [Kind::Book, Kind::Film, Kind::Game];

    pub fn key(self) -> &'static str {
        match self {
            Kind::Group => "group",
            Kind::Goal => "goal",
            Kind::Task => "task",
            Kind::Log => "log",
            Kind::Book => "book",
            Kind::Film => "film",
            Kind::Game => "game",
        }
    }

    pub fn parse(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.key() == s)
    }

    /// The module (its key governs: hidden, 「发给 MCP」).
    pub fn module(self) -> &'static str {
        match self {
            Kind::Group | Kind::Goal | Kind::Task | Kind::Log => todo::KEY,
            Kind::Book => books::KEY,
            Kind::Film => films::KEY,
            Kind::Game => games::KEY,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Group => "分组",
            Kind::Goal => "目标",
            Kind::Task => "任务",
            Kind::Log => "记录",
            Kind::Book => "书",
            Kind::Film => "影视",
            Kind::Game => "游戏",
        }
    }

    pub fn tag(self, id: i64) -> String {
        tag(self.key(), id)
    }
}

/// 「一步一步」
pub fn module_label(key: &str) -> &'static str {
    data::module(key).map_or("", |m| m.label)
}

fn joined(names: Vec<String>, max: usize) -> String {
    let n = names.len();
    let mut s = names.into_iter().take(max).collect::<Vec<_>>().join("、");
    if n > max {
        s.push_str(&format!("……等 {n} 个"));
    }
    s
}

// ---------- one record ----------

/// 「〔task 12〕交房租」, then a line for each field that has something.
fn sheet(kind: Kind, id: i64, name: &str, lines: Vec<(&str, Option<String>)>) -> String {
    let mut out = vec![format!("{}{name}", kind.tag(id))];
    out.extend(lines.into_iter().filter_map(|(k, v)| v.filter(|v| !v.trim().is_empty()).map(|v| format!("{k}：{v}"))));
    out.join("\n")
}

fn long(s: &Option<String>, full: bool) -> Option<String> {
    let s = s.as_deref()?;
    let n = s.chars().count();
    Some(if full || n <= LONG { s.to_string() } else { format!("{}（一共 {n} 个字）", clip(s, LONG)) })
}

fn days(from: &Option<String>, to: &Option<String>) -> Option<String> {
    match (from, to) {
        (Some(s), Some(e)) => Some(format!("{s} 至 {e}")),
        (None, Some(e)) => Some(format!("到 {e}")),
        (Some(s), None) => Some(format!("从 {s}")),
        _ => None,
    }
}

fn files(c: &Connection, owner: Owner, id: i64) -> Result<Option<String>, String> {
    let n = attachments::of(c, owner, id)?.len();
    Ok((n > 0).then(|| format!("{n} 个")))
}

fn goal_status(s: todo::GoalStatus) -> &'static str {
    match s {
        todo::GoalStatus::Active => "active 进行中",
        todo::GoalStatus::Done => "done 已完成",
        todo::GoalStatus::Paused | todo::GoalStatus::Abandoned => "paused 暂停",
    }
}

fn task_type(t: &todo::Task) -> String {
    let rule = t.repeat_rule.as_deref().map(|r| format!("{r}（{}）", data::rule_text(r))).unwrap_or_default();
    match t.task_type {
        todo::TaskType::Normal => "normal 普通".into(),
        todo::TaskType::Repeat => format!("repeat 重复，{rule}，做了 {} 次{}{}", t.count, t.repeat_total.map(|n| format!(" / 一共 {n} 次")).unwrap_or_default(), t.plan_date.as_deref().map(|d| format!("，从 {d} 起")).unwrap_or_default()),
        todo::TaskType::Checkin => format!("checkin 打卡，{rule}，打了 {} 天，连续 {} 天{}", t.count, t.streak, if t.logged_today { "，今天打了" } else { "" }),
        todo::TaskType::Progress => format!("progress 进度，{} / {}{}", t.total_amount, t.target.unwrap_or(0), t.unit.as_deref().map(|u| format!(" {u}")).unwrap_or_default()),
    }
}

fn mark(done: bool) -> &'static str {
    if done { "（已完成）" } else { "" }
}

fn task(c: &Connection, id: i64, full: bool) -> Result<String, String> {
    let t = todo::task_view(c, id)?;
    let mut place = vec![format!("{}{}", Kind::Group.tag(t.group_id), todo::group(c, t.group_id)?.name)];
    if let Some(g) = t.goal_id {
        place.push(format!("{}{}", Kind::Goal.tag(g), todo::goal(c, g)?.name));
    }
    if let Some(p) = t.parent_id {
        place.push(format!("{}{}", Kind::Task.tag(p), todo::task(c, p)?.title));
    }
    let subs: Vec<String> = todo::tasks(c, Some(t.group_id), t.goal_id)?.into_iter().filter(|x| x.parent_id == Some(id)).map(|x| format!("{}{}{}", Kind::Task.tag(x.id), x.title, mark(x.done))).collect();
    let logs = todo::logs(c, id)?;
    let logged = logs.len();
    let amount = |n: i64| if t.task_type == todo::TaskType::Progress { format!(" +{n}") } else { String::new() };
    let most = if full { ALL_LOGS } else { LOGS };
    let mut listed = logs.iter().take(most).map(|l| format!("{}{}{}", Kind::Log.tag(l.id), l.day, amount(l.amount))).collect::<Vec<_>>().join("、");
    if logged > most {
        listed.push_str(&format!("……一共 {logged} 条"));
    }
    let done_on = t.done_at.as_deref().and_then(|d| c.query_row("SELECT date(?1, 'localtime')", [d], |r| r.get::<_, Option<String>>(0)).ok().flatten());
    Ok(sheet(
        Kind::Task,
        id,
        &t.title,
        vec![
            ("在", Some(place.join(" / "))),
            ("类型", Some(task_type(&t))),
            (if t.task_type == todo::TaskType::Repeat && !t.done { "下一次" } else { "日期" }, if t.task_type == todo::TaskType::Repeat { t.due_date.clone().filter(|_| !t.done) } else { days(&t.start_date, &t.due_date) }),
            ("状态", Some(if t.done { format!("已完成{}", done_on.map(|d| format!("（{d}）")).unwrap_or_default()) } else { "没完成".into() })),
            ("内容", long(&t.note, full)),
            ("链接", t.link.clone()),
            ("子任务", Some(joined(subs, NAMES))),
            ("记录", Some(listed)),
            ("附件", files(c, Owner::Task, id)?),
        ],
    ))
}

fn goal(c: &Connection, id: i64, full: bool) -> Result<String, String> {
    let g = todo::goal(c, id)?;
    let tasks: Vec<String> = if full { todo::tasks(c, None, Some(id))?.into_iter().filter(|t| t.parent_id.is_none()).map(|t| format!("{}{}{}", Kind::Task.tag(t.id), t.title, mark(t.done))).collect() } else { vec![] };
    Ok(sheet(
        Kind::Goal,
        id,
        &g.name,
        vec![
            ("在", Some(format!("{}{}", Kind::Group.tag(g.group_id), todo::group(c, g.group_id)?.name))),
            ("状态", Some(goal_status(g.status).into())),
            ("日期", days(&g.start_date, &g.end_date)),
            ("进度", Some(format!("{} / {}", g.done, g.total))),
            ("备注", long(&g.note, full)),
            ("复盘", long(&g.review, full)),
            ("任务", Some(joined(tasks, NAMES))),
            ("附件", files(c, Owner::Goal, id)?),
        ],
    ))
}

fn group(c: &Connection, id: i64) -> Result<String, String> {
    let g = todo::group(c, id)?;
    let goals: Vec<String> = todo::goals(c)?.into_iter().filter(|x| x.group_id == id).map(|x| format!("{}{}", Kind::Goal.tag(x.id), x.name)).collect();
    Ok(sheet(Kind::Group, id, &g.name, vec![("没完成的任务", Some(format!("{} 件", g.open))), ("目标", Some(joined(goals, NAMES)))]))
}

/// A book, film or game, the same way.
pub struct Work {
    pub id: i64,
    pub title: String,
    /// 作者 / 导演 / 平台.
    pub by: Option<String>,
    country: Option<String>,
    kind_id: Option<i64>,
    status: Status,
    rating: Option<i64>,
    year: Option<String>,
    note: Option<String>,
    pub again: Vec<Reread>,
}

/// All of them (`Kind::MEDIA`), or the one with `id`.
pub fn works(c: &Connection, kind: Kind, id: Option<i64>) -> Result<Vec<Work>, String> {
    Ok(match kind {
        Kind::Book => match id { Some(id) => vec![books::get(c, id)?], None => books::list(c)? }
            .into_iter()
            .map(|b| Work { id: b.id, title: b.title, by: b.author, country: b.country, kind_id: b.kind_id, status: b.status, rating: b.rating, year: b.finished_year, note: b.note, again: b.rereads })
            .collect(),
        Kind::Film => match id { Some(id) => vec![films::get(c, id)?], None => films::list(c)? }
            .into_iter()
            .map(|f| Work { id: f.id, title: f.title, by: f.director, country: f.country, kind_id: f.kind_id, status: f.status, rating: f.rating, year: f.finished_year, note: f.note, again: f.rereads })
            .collect(),
        Kind::Game => {
            let platforms = kinds::name_map(c, games::PLATFORMS)?;
            match id { Some(id) => vec![games::get(c, id)?], None => games::list(c)? }
                .into_iter()
                .map(|g| Work { id: g.id, title: g.title, by: g.platform_id.and_then(|p| platforms.get(&p).cloned()), country: g.country, kind_id: g.kind_id, status: g.status, rating: g.rating, year: g.finished_year, note: g.note, again: g.replays })
                .collect()
        }
        _ => return Err("不是书影游".into()),
    })
}

pub fn work(c: &Connection, kind: Kind, id: i64) -> Result<Work, String> {
    works(c, kind, Some(id))?.pop().ok_or_else(|| "找不到".into())
}

fn media(c: &Connection, kind: Kind, id: i64, full: bool) -> Result<String, String> {
    let w = work(c, kind, id)?;
    let (verb, by, again) = match kind {
        Kind::Book => ("读", "作者", "重读"),
        Kind::Film => ("看", "导演", "重看"),
        _ => ("玩", "平台", "二周目起"),
    };
    let ty = w.kind_id.map(|k| kinds::name_map(c, kind.module()).map(|m| m.get(&k).cloned())).transpose()?.flatten();
    let times: Vec<String> = w.again.iter().map(|r| format!("{}{}", r.year.as_deref().unwrap_or("没写年份"), r.rating.map(|n| format!(" {n} 星")).unwrap_or_default())).collect();
    Ok(sheet(
        kind,
        id,
        &format!("《{}》", w.title),
        vec![
            (by, w.by),
            ("国家", w.country),
            ("类型", ty),
            ("状态", Some(format!("{} {}", w.status.as_str(), data::status_text(w.status, verb)))),
            ("星级", w.rating.map(|n| format!("{n} 星"))),
            ("完成年份", w.year),
            (again, Some(times.join("、"))),
            ("备注", long(&w.note, full)),
        ],
    ))
}

/// One record as it is now. `full`: long texts whole, a goal's tasks too.
pub fn show(c: &Connection, kind: Kind, id: i64, full: bool) -> Result<String, String> {
    match kind {
        Kind::Group => group(c, id),
        Kind::Goal => goal(c, id, full),
        Kind::Task => task(c, id, full),
        Kind::Log => {
            let l = todo::log(c, id)?;
            Ok(sheet(kind, id, &format!("{} +{}", l.day, l.amount), vec![("任务", Some(format!("{}{}", Kind::Task.tag(l.task_id), todo::task(c, l.task_id)?.title)))]))
        }
        _ => media(c, kind, id, full),
    }
}

/// What a record is called: 「交房租」, 《小王子》.
pub fn name(c: &Connection, kind: Kind, id: i64) -> Result<String, String> {
    Ok(match kind {
        Kind::Group => format!("「{}」", clip(&todo::group(c, id)?.name, 20)),
        Kind::Goal => format!("「{}」", clip(&todo::goal(c, id)?.name, 20)),
        Kind::Task => format!("「{}」", clip(&todo::task(c, id)?.title.replace("**", ""), 20)),
        Kind::Log => {
            let l = todo::log(c, id)?;
            format!("「{}」{}", clip(&todo::task(c, l.task_id)?.title.replace("**", ""), 20), l.day)
        }
        _ => format!("《{}》", clip(&work(c, kind, id)?.title, 20)),
    })
}

/// The search's lines with the kind and id of what Muse may write: 「[1] 〔task 12〕任务 · …」.
pub fn tag_found(text: &str, sources: &cite::Sources) -> String {
    let line = |l: &str| -> Option<String> {
        let (n, rest) = l.strip_prefix('[')?.split_once("] ")?;
        let s = sources.get(n.parse().ok()?)?;
        let kind = Kind::parse(s.record_kind.as_deref()?).filter(|k| s.module.as_deref() == Some(k.module()))?;
        Some(format!("[{n}] {}{rest}", kind.tag(s.id?)))
    };
    text.lines().map(|l| line(l).unwrap_or_else(|| l.to_string())).collect::<Vec<_>>().join("\n")
}

// ---------- the tree ----------

/// Without a place: the groups, the goals in them, how many loose tasks. With one: every task there.
pub fn tree(c: &Connection, group: Option<&str>, goal: Option<&str>, budget: i64) -> Result<(String, String), String> {
    let group = group.map(|g| find_group(c, g)).transpose()?;
    let goal = goal.map(|g| find_goal(c, g, group.as_ref().map(|g| g.id))).transpose()?;
    let goals = todo::goals(c)?;
    let goal_line = |g: &todo::Goal| format!("  - {}{}（{}，进度 {} / {}{}）", Kind::Goal.tag(g.id), g.name, goal_status(g.status), g.done, g.total, days(&g.start_date, &g.end_date).map(|d| format!("，{d}")).unwrap_or_default());
    let mut rows = vec![];
    let label = match (&group, &goal) {
        (_, Some(g)) => {
            rows.extend(tasks_of(&todo::tasks(c, None, Some(g.id))?));
            format!("目标「{}」", clip(&g.name, 20))
        }
        (Some(g), None) => {
            rows.extend(goals.iter().filter(|x| x.group_id == g.id).map(goal_line));
            rows.extend(tasks_of(&todo::tasks(c, Some(g.id), None)?));
            format!("分组「{}」", clip(&g.name, 20))
        }
        (None, None) => {
            for g in todo::groups(c)? {
                let loose = todo::tasks(c, Some(g.id), None)?.len();
                rows.push(format!("- {}{}（没完成 {} 件，不在目标里的任务一共 {loose} 件）", Kind::Group.tag(g.id), g.name, g.open));
                rows.extend(goals.iter().filter(|x| x.group_id == g.id).map(goal_line));
            }
            "全部分组和目标".into()
        }
    };
    let head = match (&group, &goal) {
        (_, Some(g)) => format!("目标 {}{} 里的全部任务（[x] 做完的，缩进的是子任务）：", Kind::Goal.tag(g.id), g.name),
        (Some(g), None) => format!("分组 {}{} 里的目标，和不在目标里的全部任务（[x] 做完的，缩进的是子任务）：", Kind::Group.tag(g.id), g.name),
        _ => "全部分组和目标：".into(),
    };
    let empty = rows.is_empty();
    let (mut text, _) = data::Found::new(String::new(), vec![head]).rows(rows.into_iter().map(data::row).collect()).render(budget);
    if empty {
        text.push_str("\n（没有）");
    }
    Ok((label, text))
}

/// A place's tasks, each under the one it belongs to.
fn tasks_of(all: &[todo::Task]) -> Vec<String> {
    fn walk(all: &[todo::Task], parent: Option<i64>, depth: usize, out: &mut Vec<String>) {
        for t in all.iter().filter(|t| t.parent_id == parent) {
            let mut bits = vec![];
            if t.task_type != todo::TaskType::Normal {
                bits.push(task_type(t));
            }
            bits.extend(if t.task_type == todo::TaskType::Repeat { t.due_date.as_ref().filter(|_| !t.done).map(|d| format!("下一次 {d}")) } else { days(&t.start_date, &t.due_date) });
            let bits = if bits.is_empty() { String::new() } else { format!("（{}）", bits.join("，")) };
            out.push(format!("{}- {}[{}] {}{bits}", "  ".repeat(depth), Kind::Task.tag(t.id), if t.done { "x" } else { " " }, clip(&t.title, 80)));
            walk(all, Some(t.id), depth + 1, out);
        }
    }
    let mut out = vec![];
    walk(all, None, 0, &mut out);
    out
}

// ---------- names → records ----------

/// One that can be named: its id, its name, how it is listed when several are called that.
struct Named {
    id: i64,
    name: String,
    shown: String,
}

/// The one called `word` (the same name; case, spaces and punctuation aside when none is exactly it), or with that id
/// (`12`, 「〔goal 12〕」).
fn pick(all: &[Named], word: &str, what: &str, kind: Option<Kind>) -> Result<i64, String> {
    let word = word.trim();
    let bare = |s: &str| s.replace("**", "").trim().to_string();
    let tagged = kind.and_then(|k| word.strip_prefix('〔')?.strip_suffix('〕')?.strip_prefix(k.key())?.trim().parse::<i64>().ok());
    if let Some(id) = tagged {
        return all.iter().find(|n| n.id == id).map(|n| n.id).ok_or_else(|| format!("没有 {word}"));
    }
    let mut hits: Vec<&Named> = all.iter().filter(|n| n.name == word || bare(&n.name) == bare(word)).collect();
    let norm = common::norm(word);
    if hits.is_empty() && !norm.is_empty() {
        hits = all.iter().filter(|n| common::norm(&n.name) == norm).collect();
    }
    // a bare number: an id, unless one is called that too (then it is asked which)
    if let Some(n) = word.parse::<i64>().ok().filter(|_| kind.is_some()).and_then(|id| all.iter().find(|n| n.id == id)) {
        if hits.iter().all(|h| h.id != n.id) {
            hits.push(n);
        }
    }
    match hits.as_slice() {
        [one] => Ok(one.id),
        [] => {
            let near: Vec<String> = all.iter().filter(|n| !norm.is_empty() && common::norm(&n.name).contains(&norm)).map(|n| n.shown.clone()).collect();
            let listed = if near.is_empty() { all.iter().map(|n| n.shown.clone()).collect() } else { near };
            Err(if listed.is_empty() { format!("没有叫「{}」的{what}（现在一个都没有）", clip(word, 40)) } else { format!("没有叫「{}」的{what}；有：{}", clip(word, 40), joined(listed, NAMES)) })
        }
        many => Err(format!("「{}」对得上 {} 个{what}，写〔〕里的编号说是哪一个：{}", clip(word, 40), many.len(), joined(many.iter().map(|n| n.shown.clone()).collect(), NAMES))),
    }
}

pub fn find_group(c: &Connection, word: &str) -> Result<todo::Group, String> {
    let all: Vec<Named> = todo::groups(c)?.into_iter().map(|g| Named { id: g.id, shown: format!("{}{}", Kind::Group.tag(g.id), g.name), name: g.name }).collect();
    todo::group(c, pick(&all, word, "分组", Some(Kind::Group))?)
}

/// The groups by name, for one that wasn't said.
pub fn group_names(c: &Connection) -> Result<String, String> {
    Ok(joined(todo::groups(c)?.into_iter().map(|g| g.name).collect(), NAMES))
}

pub fn find_goal(c: &Connection, word: &str, group: Option<i64>) -> Result<todo::Goal, String> {
    let groups = todo::groups(c)?;
    let all: Vec<Named> = todo::goals(c)?
        .into_iter()
        .filter(|g| group.is_none_or(|x| x == g.group_id))
        .map(|g| Named { id: g.id, shown: format!("{}{}（{}）", Kind::Goal.tag(g.id), g.name, groups.iter().find(|x| x.id == g.group_id).map_or("", |x| x.name.as_str())), name: g.name })
        .collect();
    todo::goal(c, pick(&all, word, if group.is_some() { "目标（在那个分组里）" } else { "目标" }, Some(Kind::Goal))?)
}

/// A task (a subtask's 上一层), looked for in `goal` or `group` when said.
pub fn find_task(c: &Connection, word: &str, group: Option<i64>, goal: Option<i64>) -> Result<todo::Task, String> {
    let goals = todo::goals(c)?;
    let mut all = vec![];
    for g in todo::groups(c)?.into_iter().filter(|g| group.is_none_or(|x| x == g.id)) {
        let mut add = |place: String, tasks: Vec<todo::Task>| all.extend(tasks.into_iter().map(|t| Named { id: t.id, shown: format!("{}{}（{place}）{}", Kind::Task.tag(t.id), clip(&t.title, 40), mark(t.done)), name: t.title }));
        if goal.is_none() {
            add(g.name.clone(), todo::tasks(c, Some(g.id), None)?);
        }
        for x in goals.iter().filter(|x| x.group_id == g.id && goal.is_none_or(|y| y == x.id)) {
            add(format!("{} / {}", g.name, x.name), todo::tasks(c, None, Some(x.id))?);
        }
    }
    todo::task(c, pick(&all, word, "任务", Some(Kind::Task))?)
}

/// A 类型 or 平台 by name (Muse makes none).
pub fn find_type(c: &Connection, module: &str, word: &str, what: &str) -> Result<i64, String> {
    let all: Vec<Named> = kinds::list(c, module)?.into_iter().map(|k| Named { id: k.id, shown: k.name.clone(), name: k.name }).collect();
    pick(&all, word, what, None).map_err(|e| format!("{e}（新的{what}只能由用户自己在柚儿园里加）"))
}

// ---------- what a delete takes ----------

pub struct Doomed {
    /// What is deleted itself; the rest goes along (an item inside another of them isn't listed twice).
    roots: Vec<(Kind, i64)>,
    /// For the user, one item a line.
    pub text: String,
    /// All of it as stored, hashed.
    pub print: String,
    /// 「删除目标「搬家」」, 「删除「甲」等 3 条」
    pub what: String,
}

/// 「3 个任务（2 个没完成）、5 条记录、1 个附件」
struct Along {
    tasks: usize,
    open: usize,
    logs: usize,
    files: usize,
}

/// Counts these tasks (and what hangs on them) and adds them, raw, to `raw`.
fn along(c: &Connection, tasks: &[todo::Task], raw: &mut Vec<Value>) -> Result<Along, String> {
    let mut a = Along { tasks: tasks.len(), open: tasks.iter().filter(|t| !t.done).count(), logs: 0, files: 0 };
    for t in tasks {
        let (logs, files) = (todo::logs(c, t.id)?, attachments::of(c, Owner::Task, t.id)?);
        a.logs += logs.len();
        a.files += files.len();
        // `task`: as stored, without what is counted from today (a midnight in between isn't a change)
        raw.push(json!([todo::task(c, t.id)?, logs, files.iter().map(|f| f.id).collect::<Vec<_>>()]));
    }
    Ok(a)
}

fn counted(goals: usize, a: &Along, tasks: &str) -> String {
    let mut bits = vec![];
    if goals > 0 {
        bits.push(format!("{goals} 个目标"));
    }
    if a.tasks > 0 {
        bits.push(format!("{} 个{tasks}{}", a.tasks, if a.open > 0 { format!("（{} 个没完成）", a.open) } else { String::new() }));
    }
    if a.logs > 0 {
        bits.push(format!("{} 条记录", a.logs));
    }
    if a.files > 0 {
        bits.push(format!("{} 个附件", a.files));
    }
    if bits.is_empty() { String::new() } else { format!("，连里面的 {}", bits.join("、")) }
}

fn under(tasks: &[todo::Task], root: i64) -> Vec<todo::Task> {
    let mut ids = vec![root];
    let mut i = 0;
    while i < ids.len() {
        let up = Some(ids[i]);
        ids.extend(tasks.iter().filter(|t| t.parent_id == up).map(|t| t.id));
        i += 1;
    }
    tasks.iter().filter(|t| t.id != root && ids.contains(&t.id)).cloned().collect()
}

pub fn doomed(c: &Connection, items: &[(Kind, i64)]) -> Result<Doomed, String> {
    let mut items = items.to_vec();
    items.sort();
    items.dedup();
    let (mut goals_gone, mut tasks_gone): (HashSet<i64>, HashSet<i64>) = Default::default();
    // a task under another listed one goes with it, whichever comes first
    let listed: HashSet<i64> = items.iter().filter(|(k, _)| *k == Kind::Task).map(|x| x.1).collect();
    let (mut roots, mut lines, mut raw) = (vec![], vec![], vec![]);
    for (kind, id) in items {
        let missing = |e: String| format!("{}：{e}", kind.tag(id));
        let mut names: Vec<String> = vec![];
        let with = match kind {
            Kind::Group => {
                let g = todo::group(c, id).map_err(missing)?;
                let goals: Vec<todo::Goal> = todo::goals(c)?.into_iter().filter(|x| x.group_id == id).collect();
                let mut tasks = todo::tasks(c, Some(id), None)?;
                for x in &goals {
                    tasks.extend(todo::tasks(c, None, Some(x.id))?);
                }
                raw.push(json!([g, goals]));
                let mut a = along(c, &tasks, &mut raw)?;
                for x in &goals {
                    let files = attachments::of(c, Owner::Goal, x.id)?;
                    a.files += files.len();
                    raw.push(json!(files.iter().map(|f| f.id).collect::<Vec<_>>()));
                }
                goals_gone.extend(goals.iter().map(|x| x.id));
                tasks_gone.extend(tasks.iter().map(|t| t.id));
                names.extend(goals.iter().map(|x| format!("目标「{}」", clip(&x.name, 100))));
                names.extend(tasks.iter().map(|t| format!("「{}」", clip(&t.title, 100))));
                counted(goals.len(), &a, "任务")
            }
            Kind::Goal => {
                if goals_gone.contains(&id) {
                    continue;
                }
                let g = todo::goal(c, id).map_err(missing)?;
                let tasks = todo::tasks(c, None, Some(id))?;
                let files = attachments::of(c, Owner::Goal, id)?;
                raw.push(json!([g, files.iter().map(|f| f.id).collect::<Vec<_>>()]));
                let mut a = along(c, &tasks, &mut raw)?;
                a.files += files.len();
                tasks_gone.extend(tasks.iter().map(|t| t.id));
                names.extend(tasks.iter().map(|t| format!("「{}」", clip(&t.title, 100))));
                counted(0, &a, "任务")
            }
            Kind::Task => {
                let t = todo::task(c, id).map_err(missing)?;
                let mut up = t.parent_id;
                let mut inside = tasks_gone.contains(&id);
                while let Some(p) = up.filter(|_| !inside) {
                    inside = listed.contains(&p);
                    up = todo::task(c, p)?.parent_id;
                }
                if inside {
                    continue;
                }
                let place = todo::tasks(c, Some(t.group_id), t.goal_id)?;
                let subs = under(&place, id);
                let own = along(c, std::slice::from_ref(&t), &mut raw)?;
                let mut a = along(c, &subs, &mut raw)?;
                (a.logs, a.files) = (a.logs + own.logs, a.files + own.files);
                tasks_gone.insert(id);
                tasks_gone.extend(subs.iter().map(|t| t.id));
                names.extend(subs.iter().map(|t| format!("「{}」", clip(&t.title, 100))));
                counted(0, &a, "子任务")
            }
            Kind::Log => {
                let l = todo::log(c, id).map_err(missing)?;
                // with its task, wherever that one stands (a listed task's subtasks were added above: tasks come first)
                if tasks_gone.contains(&l.task_id) {
                    continue;
                }
                let t = todo::task(c, l.task_id)?;
                let amount = if t.task_type == todo::TaskType::Progress { format!("，+{}", l.amount) } else { String::new() };
                // what the log means and whether its going opens the task again hang on the task
                raw.push(json!([l, t]));
                amount
            }
            Kind::Book => {
                raw.push(json!(books::get(c, id).map_err(missing)?));
                again(c, kind, id)?
            }
            Kind::Film => {
                raw.push(json!(films::get(c, id).map_err(missing)?));
                again(c, kind, id)?
            }
            Kind::Game => {
                raw.push(json!(games::get(c, id).map_err(missing)?));
                again(c, kind, id)?
            }
        };
        lines.push(format!("- {}{}{}{with}", kind.tag(id), kind.label(), name(c, kind, id)?));
        if !names.is_empty() {
            lines.push(format!("  里面有：{}", joined(names, usize::MAX)));
        }
        roots.push((kind, id));
    }
    let first = roots.first().ok_or("没有要删的")?;
    let called = name(c, first.0, first.1)?;
    let what = if roots.len() == 1 { format!("删除{}{called}", first.0.label()) } else { format!("删除{called}等 {} 条", roots.len()) };
    Ok(Doomed { print: crate::youzi::pdf::sha256_hex(Value::Array(raw).to_string().as_bytes()), text: lines.join("\n"), roots, what })
}

fn again(c: &Connection, kind: Kind, id: i64) -> Result<String, String> {
    let n = work(c, kind, id)?.again.len();
    Ok(match (n, kind) {
        (0, _) => String::new(),
        (n, Kind::Book) => format!("，连 {n} 次重读"),
        (n, Kind::Film) => format!("，连 {n} 次重看"),
        (n, _) => format!("，连后面的 {n} 个周目"),
    })
}

/// Deletes it, each through its module (the caller's transaction).
pub fn delete(c: &Connection, d: &Doomed) -> Result<(), String> {
    for (kind, id) in &d.roots {
        match kind {
            Kind::Group => todo::delete_group(c, *id),
            Kind::Goal => todo::delete_goal(c, *id),
            Kind::Task => todo::delete_task(c, *id),
            Kind::Log => todo::delete_log(c, *id),
            Kind::Book => books::delete(c, *id),
            Kind::Film => films::delete(c, *id),
            Kind::Game => games::delete(c, *id),
        }?;
    }
    Ok(())
}
