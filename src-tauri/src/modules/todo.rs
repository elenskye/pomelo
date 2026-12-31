//! 一步一步 (todo, modeled on the app GoalMap): groups → goals → tasks → multi-level subtasks.
//! Placement: every task has group_id (+ goal_id under a goal); subtasks inherit both from their root
//! and only root tasks can be moved. Siblings are ordered by sort_order (new ones append).
//! Completion (`set_done`): checking a task checks its whole subtree, and a parent whose children are
//! all done is checked too (recursively); unchecking a task (or adding an undone subtask) unchecks
//! its ancestors. When: done_at, shown and set as a day (完成时间, never a future one): today is now, another day its
//! local noon. A parent checked by its children was done when the last of them was, and follows them (`redate`) while
//! that is its day; what records complete, on the last record's day (tasks.rs `set_done_day`, `put_done_on`,
//! `move_log`, `delete_log`). Goal status stays manual; progress = done leaf tasks / leaf tasks.
//! Dates: normal / progress tasks have none or a [start, due] range (start optional); a repeat task's
//! due date is its current occurrence, derived from the rule (see `TaskFields::validated`).
//! 今天 (`agenda`): undone tasks outside paused/closed goals that are due today or earlier, or have
//! today inside their [start, due] range; check-ins on their scheduled days. 已过期: due before today.
//! (plan_date on normal tasks only exists in data older than v10 and is read as a range start.)

use super::attachments::{self, AttachmentRecord, Owner};
use super::common::{self, err, gone, is_false, NOW, some, str_enum};
use crate::AppState;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use tauri::State;

mod tasks;
mod agenda;
mod transfer;
pub use tasks::*;
pub use agenda::*;
pub use transfer::*;

pub const KEY: &str = "todo";
pub const LABEL: &str = "一步一步";
/// A leaf = a task without subtasks (progress counts leaves).
const IS_LEAF: &str = "NOT EXISTS (SELECT 1 FROM todo_tasks c WHERE c.parent_id = t.id)";

// ---------- groups ----------

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub id: i64,
    pub name: String,
    /// `i:<key>` from the icon library (see `common::clean_icon`), or none.
    pub icon: Option<String>,
    pub sort_order: i64,
    /// Undone leaf tasks in the group (including its goals).
    pub open: i64,
    pub created_at: String,
    pub updated_at: String,
}

fn group_sql() -> String {
    format!(
        "SELECT g.id, g.name, g.sort_order,
           (SELECT count(*) FROM todo_tasks t WHERE t.group_id = g.id AND t.done = 0 AND {IS_LEAF}),
           g.created_at, g.updated_at, g.icon
         FROM todo_groups g"
    )
}

fn group_row(r: &Row) -> rusqlite::Result<Group> {
    Ok(Group { id: r.get(0)?, name: r.get(1)?, icon: r.get(6)?, sort_order: r.get(2)?, open: r.get(3)?, created_at: r.get(4)?, updated_at: r.get(5)? })
}

pub fn groups(conn: &Connection) -> Result<Vec<Group>, String> {
    let mut st = conn.prepare(&format!("{} ORDER BY g.sort_order, g.id", group_sql())).map_err(err)?;
    let rows = st.query_map([], group_row).map_err(err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(err)
}

pub fn group(conn: &Connection, id: i64) -> Result<Group, String> {
    conn.query_row(&format!("{} WHERE g.id = ?1", group_sql()), [id], group_row)
        .optional()
        .map_err(err)?
        .ok_or_else(|| gone("分组"))
}

fn clean_group_name(conn: &Connection, name: &str, except: Option<i64>) -> Result<String, String> {
    let name = common::require(name, "分组名", 30)?;
    let dup: i64 = conn
        .query_row(
            "SELECT count(*) FROM todo_groups WHERE name = ?1 AND id != coalesce(?2, -1)",
            params![name, except],
            |r| r.get(0),
        )
        .map_err(err)?;
    if dup > 0 {
        return Err(format!("已经有叫「{name}」的分组了"));
    }
    Ok(name)
}

/// (tests: a group without an icon)
#[cfg(test)]
pub fn create_group(conn: &Connection, name: &str) -> Result<Group, String> {
    create_group_with(conn, name, None)
}

pub fn create_group_with(conn: &Connection, name: &str, icon: Option<String>) -> Result<Group, String> {
    let name = clean_group_name(conn, name, None)?;
    let icon = common::clean_icon(icon)?;
    conn.execute(
        "INSERT INTO todo_groups (name, icon, sort_order) VALUES (?1, ?2, (SELECT coalesce(max(sort_order), 0) + 1 FROM todo_groups))",
        params![name, icon],
    )
    .map_err(err)?;
    group(conn, conn.last_insert_rowid())
}

#[cfg(test)]
pub fn rename_group(conn: &Connection, id: i64, name: &str) -> Result<Group, String> {
    update_group(conn, id, name, None)
}

/// A group's name and, when given, its icon (`Some(None)` takes it off).
pub fn update_group(conn: &Connection, id: i64, name: &str, icon: Option<Option<String>>) -> Result<Group, String> {
    let old = group(conn, id)?;
    let name = clean_group_name(conn, name, Some(id))?;
    let icon = match icon {
        Some(i) => common::clean_icon(i)?,
        None => old.icon,
    };
    conn.execute(&format!("UPDATE todo_groups SET name = ?1, icon = ?2, updated_at = {NOW} WHERE id = ?3"), params![name, icon, id])
        .map_err(err)?;
    group(conn, id)
}

/// Deletes the group with its goals and tasks (FK cascade).
pub fn delete_group(conn: &Connection, id: i64) -> Result<(), String> {
    match conn.execute("DELETE FROM todo_groups WHERE id = ?1", [id]).map_err(err)? {
        0 => Err(gone("分组")),
        _ => attachments::prune(conn),
    }
}

// ---------- goals ----------

str_enum!(GoalStatus, default = Active, {
    Active => "active",
    Paused => "paused",
    Done => "done",
    // gone since v16 (an unwanted goal is deleted); still parsed so old data files import (as paused)
    Abandoned => "abandoned",
});

impl GoalStatus {
    /// Old 「已放弃」 reads as 暂停.
    fn current(self) -> Self {
        if self == GoalStatus::Abandoned {
            GoalStatus::Paused
        } else {
            self
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Goal {
    pub id: i64,
    pub group_id: i64,
    pub name: String,
    /// `i:<key>` from the icon library, or none.
    pub icon: Option<String>,
    pub status: GoalStatus,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub note: Option<String>,
    pub review: Option<String>,
    pub sort_order: i64,
    /// Leaf tasks / done leaf tasks.
    pub total: i64,
    pub done: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GoalPatch {
    #[serde(default)]
    pub group_id: Option<i64>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "some")]
    pub icon: Option<Option<String>>,
    #[serde(default)]
    pub status: Option<GoalStatus>,
    #[serde(default, deserialize_with = "some")]
    pub start_date: Option<Option<String>>,
    #[serde(default, deserialize_with = "some")]
    pub end_date: Option<Option<String>>,
    #[serde(default, deserialize_with = "some")]
    pub note: Option<Option<String>>,
    #[serde(default, deserialize_with = "some")]
    pub review: Option<Option<String>>,
    /// Attachment file ids, in order (replaces the list).
    #[serde(default)]
    pub attachments: Option<Vec<i64>>,
}

fn goal_sql() -> String {
    format!(
        "SELECT g.id, g.group_id, g.name, g.status, g.start_date, g.end_date, g.note, g.review, g.sort_order,
           (SELECT count(*) FROM todo_tasks t WHERE t.goal_id = g.id AND {IS_LEAF}),
           (SELECT count(*) FROM todo_tasks t WHERE t.goal_id = g.id AND t.done = 1 AND {IS_LEAF}),
           g.created_at, g.updated_at, g.icon
         FROM todo_goals g"
    )
}

fn goal_row(r: &Row) -> rusqlite::Result<Goal> {
    Ok(Goal {
        id: r.get(0)?,
        group_id: r.get(1)?,
        name: r.get(2)?,
        icon: r.get(13)?,
        status: r.get(3)?,
        start_date: r.get(4)?,
        end_date: r.get(5)?,
        note: r.get(6)?,
        review: r.get(7)?,
        sort_order: r.get(8)?,
        total: r.get(9)?,
        done: r.get(10)?,
        created_at: r.get(11)?,
        updated_at: r.get(12)?,
    })
}

/// All goals, each group's in order.
pub fn goals(conn: &Connection) -> Result<Vec<Goal>, String> {
    let mut st = conn.prepare(&format!("{} ORDER BY g.sort_order, g.id", goal_sql())).map_err(err)?;
    let rows = st.query_map([], goal_row).map_err(err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(err)
}

pub fn goal(conn: &Connection, id: i64) -> Result<Goal, String> {
    conn.query_row(&format!("{} WHERE g.id = ?1", goal_sql()), [id], goal_row)
        .optional()
        .map_err(err)?
        .ok_or_else(|| gone("目标"))
}

struct GoalFields {
    group_id: i64,
    name: String,
    icon: Option<String>,
    status: GoalStatus,
    start_date: Option<String>,
    end_date: Option<String>,
    note: Option<String>,
    review: Option<String>,
}

fn check_range(start: &Option<String>, end: &Option<String>, what: &str) -> Result<(), String> {
    match (start, end) {
        (Some(s), Some(e)) if s > e => Err(format!("{what}的开始日期不能晚于结束日期")),
        _ => Ok(()),
    }
}

fn validate_goal(f: GoalFields) -> Result<GoalFields, String> {
    if f.status == GoalStatus::Abandoned {
        return Err("目标没有「已放弃」了，不要的目标直接删除".into());
    }
    let f = GoalFields {
        name: common::require(&f.name, "目标名", 100)?,
        icon: common::clean_icon(f.icon)?,
        start_date: common::clean(f.start_date),
        end_date: common::clean(f.end_date),
        note: common::clean(f.note),
        review: common::clean(f.review),
        ..f
    };
    common::check_date(&f.start_date, "开始日期")?;
    common::check_date(&f.end_date, "结束日期")?;
    check_range(&f.start_date, &f.end_date, "目标")?;
    common::check_len(&f.note, "备注", 5000)?;
    common::check_len(&f.review, "复盘", 5000)?;
    Ok(f)
}

pub fn create_goal(conn: &Connection, patch: GoalPatch) -> Result<Goal, String> {
    let group_id = patch.group_id.ok_or("请选择分组")?;
    group(conn, group_id)?;
    let f = validate_goal(GoalFields {
        group_id,
        name: patch.name.unwrap_or_default(),
        icon: patch.icon.flatten(),
        status: patch.status.unwrap_or_default(),
        start_date: patch.start_date.flatten(),
        end_date: patch.end_date.flatten(),
        note: patch.note.flatten(),
        review: patch.review.flatten(),
    })?;
    let files = attachments::clean_ids(conn, &patch.attachments.unwrap_or_default())?;
    let tx = common::Tx::begin(conn)?;
    tx.execute(
        "INSERT INTO todo_goals (group_id, name, status, start_date, end_date, note, review, icon, sort_order)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, (SELECT coalesce(max(sort_order), 0) + 1 FROM todo_goals WHERE group_id = ?1))",
        params![f.group_id, f.name, f.status, f.start_date, f.end_date, f.note, f.review, f.icon],
    )
    .map_err(err)?;
    let id = tx.last_insert_rowid();
    attachments::set(&tx, Owner::Goal, id, &files)?;
    tx.commit().map_err(err)?;
    goal(conn, id)
}

/// Moving a goal to another group moves its tasks along and appends it there.
pub fn update_goal(conn: &Connection, id: i64, patch: GoalPatch) -> Result<Goal, String> {
    let old = goal(conn, id)?;
    let f = validate_goal(GoalFields {
        group_id: patch.group_id.unwrap_or(old.group_id),
        name: patch.name.unwrap_or(old.name),
        icon: patch.icon.unwrap_or(old.icon),
        status: patch.status.unwrap_or(old.status),
        start_date: patch.start_date.unwrap_or(old.start_date),
        end_date: patch.end_date.unwrap_or(old.end_date),
        note: patch.note.unwrap_or(old.note),
        review: patch.review.unwrap_or(old.review),
    })?;
    let tx = common::Tx::begin(conn)?;
    if f.group_id != old.group_id {
        group(&tx, f.group_id)?;
        tx.execute(
            "UPDATE todo_goals SET group_id = ?1,
               sort_order = (SELECT coalesce(max(sort_order), 0) + 1 FROM todo_goals WHERE group_id = ?1) WHERE id = ?2",
            params![f.group_id, id],
        )
        .map_err(err)?;
        tx.execute("UPDATE todo_tasks SET group_id = ?1 WHERE goal_id = ?2", params![f.group_id, id]).map_err(err)?;
    }
    tx.execute(
        &format!(
            "UPDATE todo_goals SET name = ?1, status = ?2, start_date = ?3, end_date = ?4, note = ?5, review = ?6, icon = ?8,
               updated_at = {NOW} WHERE id = ?7"
        ),
        params![f.name, f.status, f.start_date, f.end_date, f.note, f.review, id, f.icon],
    )
    .map_err(err)?;
    if let Some(files) = &patch.attachments {
        attachments::set(&tx, Owner::Goal, id, files)?;
    }
    tx.commit().map_err(err)?;
    goal(conn, id)
}

/// Deletes the goal and its tasks (FK cascade).
pub fn delete_goal(conn: &Connection, id: i64) -> Result<(), String> {
    match conn.execute("DELETE FROM todo_goals WHERE id = ?1", [id]).map_err(err)? {
        0 => Err(gone("目标")),
        _ => attachments::prune(conn),
    }
}

// ---------- task types & repeat rules ----------

str_enum!(TaskType, default = Normal, {
    Normal => "normal",
    Repeat => "repeat",
    Checkin => "checkin",
    Progress => "progress",
});

str_enum!(Period, default = All, {
    All => "all",
    Day => "day",
    Week => "week",
    Month => "month",
});

/// Parsed `repeat_rule`: daily | weekly:<1-7,…> (Mon=1) | monthly:<1-31,…> | yearly:<MM-DD>[/<n> years]
/// | every:<n>d | every:<n>w | after:<n><d|w|m|y>. Monthly days past a month's end fall on its last
/// day; yearly 02-29 falls on 02-28 in other years; after-months keep the day (or the month's end).
#[derive(Debug, Clone, PartialEq)]
pub enum Rule {
    Daily,
    Weekly(Vec<u32>),
    Monthly(Vec<u32>),
    /// Month, day, every how many years.
    Yearly(u32, u32, i64),
    EveryDays(i64),
    EveryWeeks(i64),
    /// 完成后: n of a unit (d / w / m / y) after the day it was done.
    After(i64, char),
}

use common::{add_months, on_year};

impl Rule {
    pub fn parse(s: &str) -> Result<Rule, String> {
        let bad = || format!("重复规则不对：{s}");
        let num = |v: &str, max: i64| v.parse::<i64>().ok().filter(|n| (1..=max).contains(n)).ok_or_else(bad);
        let unit = |v: &str, u: char| v.strip_suffix(u).map(str::to_string);
        let days = |v: &str, max: i64| -> Result<Vec<u32>, String> {
            let mut ds = v.split(',').map(|d| num(d, max).map(|n| n as u32)).collect::<Result<Vec<_>, _>>()?;
            ds.sort_unstable();
            ds.dedup();
            Ok(ds)
        };
        Ok(match s.split_once(':') {
            None if s == "daily" => Rule::Daily,
            Some(("weekly", ds)) => Rule::Weekly(days(ds, 7)?),
            Some(("monthly", ds)) => Rule::Monthly(days(ds, 31)?),
            Some(("yearly", v)) => {
                let (md, every) = v.split_once('/').map_or((v, "1"), |(a, b)| (a, b));
                let (m, d) = md.split_once('-').ok_or_else(bad)?;
                let m = num(m, 12)? as u32;
                let d = num(d, common::days_in_month(2000, m) as i64)? as u32; // 2000: leap, so 02-29 is fine
                Rule::Yearly(m, d, num(every, 50)?)
            }
            Some(("every", n)) => match (unit(n, 'd'), unit(n, 'w')) {
                (Some(d), _) => Rule::EveryDays(num(&d, 365)?),
                (_, Some(w)) => Rule::EveryWeeks(num(&w, 52)?),
                _ => return Err(bad()),
            },
            Some(("after", n)) => {
                let u = n.chars().last().ok_or_else(bad)?;
                let max = match u {
                    'd' => 365,
                    'w' => 52,
                    'm' => 120,
                    'y' => 20,
                    _ => return Err(bad()),
                };
                Rule::After(num(&n[..n.len() - 1], max)?, u)
            }
            _ => return Err(bad()),
        })
    }

    /// Next occurrence after `anchor` (after-rules count from `completed`).
    pub fn next(&self, anchor: &str, completed: &str) -> String {
        match self {
            Rule::Daily => common::add_days(anchor, 1),
            Rule::Weekly(days) => (1..=7).map(|i| common::add_days(anchor, i)).find(|d| days.contains(&common::weekday(d))).unwrap(),
            Rule::Monthly(days) => {
                let (mut y, mut m) = (anchor[..4].parse::<i64>().unwrap(), anchor[5..7].parse::<u32>().unwrap());
                loop {
                    let last = common::days_in_month(y, m);
                    if let Some(d) = days.iter().map(|d| format!("{y:04}-{m:02}-{:02}", (*d).min(last))).find(|d| d.as_str() > anchor) {
                        return d;
                    }
                    (y, m) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
                }
            }
            Rule::Yearly(m, d, every) => {
                // the first MM-DD after the anchor, then every-1 more years
                let y = anchor[..4].parse::<i64>().unwrap();
                let first = if on_year(y, *m, *d).as_str() > anchor { y } else { y + 1 };
                on_year(first + every - 1, *m, *d)
            }
            Rule::EveryDays(n) => common::add_days(anchor, *n),
            Rule::EveryWeeks(n) => common::add_days(anchor, 7 * n),
            Rule::After(n, u) => match u {
                'w' => common::add_days(completed, 7 * n),
                'm' => add_months(completed, *n),
                'y' => add_months(completed, 12 * n),
                _ => common::add_days(completed, *n),
            },
        }
    }

    /// First occurrence on or after `day` (interval rules start on `day` itself).
    pub fn first_from(&self, day: &str) -> String {
        match self {
            Rule::Weekly(_) | Rule::Monthly(_) => self.next(&common::add_days(day, -1), day),
            Rule::Yearly(m, d, _) => Rule::Yearly(*m, *d, 1).next(&common::add_days(day, -1), day),
            _ => day.to_string(),
        }
    }

    /// Series that end by count (一共几次); after-rules (完成后) run from a start date and never end.
    fn counted(&self) -> bool {
        !matches!(self, Rule::After(..))
    }

    /// Check-in schedule (daily / weekly rules only).
    fn scheduled(&self, day: &str) -> bool {
        match self {
            Rule::Daily => true,
            Rule::Weekly(ds) => ds.contains(&common::weekday(day)),
            _ => false,
        }
    }
}

// ---------- order (drag and drop) ----------

pub fn reorder_groups(conn: &Connection, ids: &[i64]) -> Result<(), String> {
    common::reorder(conn, "todo_groups", "1 = 1", &[], ids)
}

pub fn reorder_goals(conn: &Connection, group_id: i64, ids: &[i64]) -> Result<(), String> {
    common::reorder(conn, "todo_goals", "group_id = ?1", &[&group_id], ids)
}

/// `ids` = all siblings of one parent (or one place's top level), in the new order.
pub fn reorder_tasks(conn: &Connection, ids: &[i64]) -> Result<(), String> {
    let first = task(conn, *ids.first().ok_or("列表是空的")?)?;
    common::reorder(
        conn,
        "todo_tasks",
        "group_id = ?1 AND goal_id IS ?2 AND parent_id IS ?3",
        &[&first.group_id, &first.goal_id, &first.parent_id],
        ids,
    )
}

// ---------- commands ----------

#[tauri::command]
pub fn todo_groups(state: State<AppState>) -> Result<Vec<Group>, String> {
    state.with_db(|c| groups(c))
}
#[tauri::command]
pub fn todo_group_create(state: State<AppState>, name: String, icon: Option<String>) -> Result<Group, String> {
    state.with_undo("添加分组", |c| create_group_with(c, &name, icon))
}
/// `icon`: left out = as it is; `""` = none.
#[tauri::command]
pub fn todo_group_rename(state: State<AppState>, id: i64, name: String, icon: Option<String>) -> Result<Group, String> {
    state.with_undo("修改分组", |c| update_group(c, id, &name, icon.map(Some)))
}
#[tauri::command]
pub fn todo_group_delete(state: State<AppState>, id: i64) -> Result<(), String> {
    state.with_undo("删除分组", |c| delete_group(c, id))
}
#[tauri::command]
pub fn todo_goals(state: State<AppState>) -> Result<Vec<Goal>, String> {
    state.with_db(|c| goals(c))
}
#[tauri::command]
pub fn todo_goal_create(state: State<AppState>, patch: GoalPatch) -> Result<Goal, String> {
    state.with_undo("添加目标", |c| create_goal(c, patch))
}
#[tauri::command]
pub fn todo_goal_update(state: State<AppState>, id: i64, patch: GoalPatch) -> Result<Goal, String> {
    state.with_undo("修改目标", |c| update_goal(c, id, patch))
}
#[tauri::command]
pub fn todo_goal_delete(state: State<AppState>, id: i64) -> Result<(), String> {
    state.with_undo("删除目标", |c| delete_goal(c, id))
}
#[tauri::command]
pub fn todo_tasks(state: State<AppState>, group_id: Option<i64>, goal_id: Option<i64>) -> Result<Vec<Task>, String> {
    state.with_db(|c| tasks(c, group_id, goal_id))
}
#[tauri::command]
pub fn todo_task_create(state: State<AppState>, patch: TaskPatch) -> Result<Task, String> {
    state.with_undo("添加任务", |c| create_task(c, patch))
}
#[tauri::command]
pub fn todo_task_update(state: State<AppState>, id: i64, patch: TaskPatch) -> Result<Task, String> {
    state.with_undo("修改任务", |c| update_task(c, id, patch))
}
/// A task as it is now.
#[tauri::command]
pub fn todo_task(state: State<AppState>, id: i64) -> Result<Task, String> {
    state.with_db(|c| task_view(c, id))
}
/// `day`: when it was done (none: now).
#[tauri::command]
pub fn todo_task_set_done(state: State<AppState>, id: i64, done: bool, day: Option<String>) -> Result<(), String> {
    state.with_undo(if done { "完成任务" } else { "取消完成" }, |c| set_done_day(c, id, done, day.as_deref(), &today(c)?))
}
#[tauri::command]
pub fn todo_task_skip(state: State<AppState>, id: i64) -> Result<(), String> {
    state.with_undo("跳过一次", |c| skip_on(c, id, &today(c)?))
}
#[tauri::command]
pub fn todo_logs(state: State<AppState>, task_id: i64) -> Result<Vec<Log>, String> {
    state.with_db(|c| logs(c, task_id))
}
/// `day` defaults to today.
#[tauri::command]
pub fn todo_log(state: State<AppState>, task_id: i64, day: Option<String>, amount: Option<i64>) -> Result<(), String> {
    state.with_undo("记录", |c| {
        let t = today(c)?;
        log_on(c, task_id, day.as_deref().unwrap_or(&t), amount.unwrap_or(1), &t)
    })
}
#[tauri::command]
pub fn todo_log_delete(state: State<AppState>, id: i64) -> Result<(), String> {
    state.with_undo("删除记录", |c| delete_log(c, id))
}
#[tauri::command]
pub fn todo_log_move(state: State<AppState>, id: i64, day: String) -> Result<(), String> {
    state.with_undo("修改记录", |c| move_log(c, id, &day, &today(c)?))
}
#[tauri::command]
pub fn todo_month(state: State<AppState>, from: String, to: String) -> Result<Vec<CalItem>, String> {
    state.with_db(|c| month(c, &from, &to))
}
#[tauri::command]
pub fn todo_groups_reorder(state: State<AppState>, ids: Vec<i64>) -> Result<(), String> {
    state.with_undo("调整顺序", |c| reorder_groups(c, &ids))
}
#[tauri::command]
pub fn todo_goals_reorder(state: State<AppState>, group_id: i64, ids: Vec<i64>) -> Result<(), String> {
    state.with_undo("调整顺序", |c| reorder_goals(c, group_id, &ids))
}
#[tauri::command]
pub fn todo_tasks_reorder(state: State<AppState>, ids: Vec<i64>) -> Result<(), String> {
    state.with_undo("调整顺序", |c| reorder_tasks(c, &ids))
}
#[tauri::command]
pub fn todo_task_delete(state: State<AppState>, id: i64) -> Result<(), String> {
    state.with_undo("删除任务", |c| delete_task(c, id))
}
/// `today` defaults to the Mac's local date.
#[tauri::command]
pub fn todo_agenda(state: State<AppState>, today: Option<String>) -> Result<Agenda, String> {
    state.with_db(|c| {
        let d = match today {
            Some(d) => d,
            None => self::today(c)?,
        };
        agenda(c, &d)
    })
}
#[tauri::command]
pub fn todo_done_between(state: State<AppState>, from: String, to: String) -> Result<Vec<DoneItem>, String> {
    state.with_db(|c| done_between(c, &from, &to))
}

#[cfg(test)]
mod tests;
