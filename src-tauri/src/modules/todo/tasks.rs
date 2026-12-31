//! 一步一步's tasks (subtasks, repeats, 打卡 and progress goals) and their logs (rules: todo.rs).

use super::*;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: i64,
    pub group_id: i64,
    pub goal_id: Option<i64>,
    pub parent_id: Option<i64>,
    pub title: String,
    pub note: Option<String>,
    pub link: Option<String>,
    pub plan_date: Option<String>,
    pub start_date: Option<String>,
    pub due_date: Option<String>,
    pub done: bool,
    pub done_at: Option<String>,
    pub collapsed: bool,
    pub sort_order: i64,
    pub created_at: String,
    pub updated_at: String,
    pub task_type: TaskType,
    pub repeat_rule: Option<String>,
    pub repeat_total: Option<i64>,
    pub repeat_until: Option<String>,
    pub target: Option<i64>,
    pub unit: Option<String>,
    pub period: Option<Period>,
    /// Repeat: occurrences done before logging started.
    pub done_before: i64,
    /// The note it was made from (念念不忘 转成待办).
    pub from_note: Option<i64>,
    /// Derived (`enrich`): repeat = occurrences done, checkin = days checked, progress = amount this period.
    pub count: i64,
    /// Derived, repeat series with a total: date of the last occurrence.
    pub last_date: Option<String>,
    /// Derived, progress: amount all-time.
    pub total_amount: i64,
    /// Derived: has a log today.
    pub logged_today: bool,
    /// Derived, checkin: consecutive scheduled days checked up to today (today may still be open).
    pub streak: i64,
}

/// Create: place by `parentId` > `goalId` > `groupId`. Update: `groupId` / `goalId` move a root task
/// (with its subtree); `parentId` is create-only. Completion goes through `set_done` / logs, or `doneOn`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaskPatch {
    #[serde(default)]
    pub group_id: Option<i64>,
    #[serde(default, deserialize_with = "some")]
    pub goal_id: Option<Option<i64>>,
    #[serde(default)]
    pub parent_id: Option<i64>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default, deserialize_with = "some")]
    pub note: Option<Option<String>>,
    #[serde(default, deserialize_with = "some")]
    pub link: Option<Option<String>>,
    #[serde(default, deserialize_with = "some")]
    pub plan_date: Option<Option<String>>,
    #[serde(default, deserialize_with = "some")]
    pub start_date: Option<Option<String>>,
    #[serde(default, deserialize_with = "some")]
    pub due_date: Option<Option<String>>,
    #[serde(default)]
    pub collapsed: Option<bool>,
    #[serde(default)]
    pub task_type: Option<TaskType>,
    #[serde(default, deserialize_with = "some")]
    pub repeat_rule: Option<Option<String>>,
    #[serde(default, deserialize_with = "some")]
    pub repeat_total: Option<Option<i64>>,
    #[serde(default, deserialize_with = "some")]
    pub repeat_until: Option<Option<String>>,
    #[serde(default, deserialize_with = "some")]
    pub target: Option<Option<i64>>,
    #[serde(default, deserialize_with = "some")]
    pub unit: Option<Option<String>>,
    #[serde(default, deserialize_with = "some")]
    pub period: Option<Option<Period>>,
    /// Repeat: occurrences done so far (sets `done_before` = this − logs).
    #[serde(default)]
    pub done_count: Option<i64>,
    /// Attachment file ids, in order (replaces the list).
    #[serde(default)]
    pub attachments: Option<Vec<i64>>,
    /// Create only: the note it is made from.
    #[serde(default)]
    pub from_note: Option<i64>,
    /// 完成时间 (a day, see `put_done_on`): checks a normal task as done that day or moves its day, null unchecks it;
    /// moves the day an ended repeat / progress / check-in ended.
    #[serde(default, deserialize_with = "some")]
    pub done_on: Option<Option<String>>,
}

pub(super) const TASK_COLS: &str = "t.id, t.group_id, t.goal_id, t.parent_id, t.title, t.note, t.link, t.plan_date, t.start_date,
  t.due_date, t.done, t.done_at, t.collapsed, t.sort_order, t.created_at, t.updated_at,
  t.task_type, t.repeat_rule, t.repeat_total, t.repeat_until, t.target, t.unit, t.period, t.done_before, t.from_note";
pub(super) const TASK_NCOLS: usize = 25;

pub(super) fn task_row(r: &Row) -> rusqlite::Result<Task> {
    Ok(Task {
        id: r.get(0)?,
        group_id: r.get(1)?,
        goal_id: r.get(2)?,
        parent_id: r.get(3)?,
        title: r.get(4)?,
        note: r.get(5)?,
        link: r.get(6)?,
        plan_date: r.get(7)?,
        start_date: r.get(8)?,
        due_date: r.get(9)?,
        done: r.get(10)?,
        done_at: r.get(11)?,
        collapsed: r.get(12)?,
        sort_order: r.get(13)?,
        created_at: r.get(14)?,
        updated_at: r.get(15)?,
        task_type: r.get(16)?,
        repeat_rule: r.get(17)?,
        repeat_total: r.get(18)?,
        repeat_until: r.get(19)?,
        target: r.get(20)?,
        unit: r.get(21)?,
        period: r.get(22)?,
        done_before: r.get(23)?,
        from_note: r.get(24)?,
        count: 0,
        last_date: None,
        total_amount: 0,
        logged_today: false,
        streak: 0,
    })
}

pub(super) fn count_of(conn: &Connection, sql: &str, args: &[&dyn rusqlite::ToSql]) -> Result<i64, String> {
    conn.query_row(sql, args, |r| r.get(0)).map_err(err)
}

/// Fills the derived counters (no-op for normal tasks).
pub(super) fn enrich(conn: &Connection, t: &mut Task, today: &str) -> Result<(), String> {
    if t.task_type == TaskType::Normal {
        return Ok(());
    }
    t.logged_today = count_of(conn, "SELECT count(*) FROM todo_logs WHERE task_id = ?1 AND day = ?2", &[&t.id, &today])? > 0;
    match t.task_type {
        TaskType::Repeat => {
            t.count = t.done_before + count_of(conn, "SELECT count(*) FROM todo_logs WHERE task_id = ?1", &[&t.id])?;
            t.last_date = last_date(t);
        }
        TaskType::Checkin => t.count = count_of(conn, "SELECT count(*) FROM todo_logs WHERE task_id = ?1", &[&t.id])?,
        TaskType::Progress => {
            t.total_amount = count_of(conn, "SELECT coalesce(sum(amount), 0) FROM todo_logs WHERE task_id = ?1", &[&t.id])?;
            t.count = t.total_amount;
        }
        TaskType::Normal => {}
    }
    if t.task_type == TaskType::Checkin {
        t.streak = streak(conn, t, today)?;
    }
    Ok(())
}

/// Open counted series: walk from the current occurrence to the last one.
pub(super) fn last_date(t: &Task) -> Option<String> {
    let rule = Rule::parse(t.repeat_rule.as_deref()?).ok().filter(Rule::counted)?;
    let left = t.repeat_total? - t.count - 1; // occurrences after the current one
    let mut d = t.due_date.clone().filter(|_| !t.done && left >= 0)?;
    for _ in 0..left {
        d = rule.next(&d, &d);
        if d.as_str() > "2100-12-31" {
            return None; // past any date a task can have (and, further on, the four digits of a year)
        }
    }
    Some(d)
}

pub(super) fn streak(conn: &Connection, t: &Task, today: &str) -> Result<i64, String> {
    let Some(rule) = t.repeat_rule.as_deref().and_then(|r| Rule::parse(r).ok()) else { return Ok(0) };
    let mut st = conn.prepare("SELECT day FROM todo_logs WHERE task_id = ?1").map_err(err)?;
    let days: std::collections::HashSet<String> =
        st.query_map([t.id], |r| r.get(0)).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
    let start = t.start_date.clone().unwrap_or_default();
    let mut n = 0;
    for i in 0..=730 {
        let d = common::add_days(today, -i);
        if d < start {
            break;
        }
        if !rule.scheduled(&d) {
            continue;
        }
        if days.contains(&d) {
            n += 1;
        } else if i > 0 {
            break; // today not checked yet doesn't break the streak
        }
    }
    Ok(n)
}

/// Raw row (no derived counters) — for internal rules.
pub fn task(conn: &Connection, id: i64) -> Result<Task, String> {
    conn.query_row(&format!("SELECT {TASK_COLS} FROM todo_tasks t WHERE t.id = ?1"), [id], task_row)
        .optional()
        .map_err(err)?
        .ok_or_else(|| gone("任务"))
}

/// Row with derived counters, as the UI sees it.
pub fn task_view(conn: &Connection, id: i64) -> Result<Task, String> {
    let mut t = task(conn, id)?;
    enrich(conn, &mut t, &today(conn)?)?;
    Ok(t)
}

/// Tasks of one place, flat (the UI builds the tree from parent_id): a group's loose tasks
/// (not under any goal), or a goal's tasks.
pub fn tasks(conn: &Connection, group_id: Option<i64>, goal_id: Option<i64>) -> Result<Vec<Task>, String> {
    let (sql, id) = match (goal_id, group_id) {
        (Some(g), _) => {
            goal(conn, g)?;
            ("t.goal_id = ?1", g)
        }
        (None, Some(g)) => {
            group(conn, g)?;
            ("t.group_id = ?1 AND t.goal_id IS NULL", g)
        }
        (None, None) => return Err("请选择分组或目标".into()),
    };
    let mut st = conn
        .prepare(&format!("SELECT {TASK_COLS} FROM todo_tasks t WHERE {sql} ORDER BY t.sort_order, t.id"))
        .map_err(err)?;
    let mut out = st.query_map([id], task_row).map_err(err)?.collect::<Result<Vec<_>, _>>().map_err(err)?;
    let today = today(conn)?;
    for t in &mut out {
        enrich(conn, t, &today)?;
    }
    Ok(out)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Place {
    pub(super) group_id: i64,
    pub(super) goal_id: Option<i64>,
    pub(super) parent_id: Option<i64>,
}

pub(super) fn resolve_place(conn: &Connection, group_id: Option<i64>, goal_id: Option<i64>, parent_id: Option<i64>) -> Result<Place, String> {
    if let Some(p) = parent_id {
        let parent = task(conn, p).map_err(|_| gone("上一层任务"))?;
        if parent.task_type != TaskType::Normal {
            return Err("重复、打卡、进度条任务下面不能加子任务".into());
        }
        return Ok(Place { group_id: parent.group_id, goal_id: parent.goal_id, parent_id: Some(p) });
    }
    if let Some(g) = goal_id {
        let goal = goal(conn, g)?;
        return Ok(Place { group_id: goal.group_id, goal_id: Some(g), parent_id: None });
    }
    let g = group_id.ok_or("请选择分组")?;
    group(conn, g)?;
    Ok(Place { group_id: g, goal_id: None, parent_id: None })
}

pub(super) fn next_sort(conn: &Connection, p: Place) -> Result<i64, String> {
    conn.query_row(
        "SELECT coalesce(max(sort_order), 0) + 1 FROM todo_tasks WHERE group_id = ?1 AND goal_id IS ?2 AND parent_id IS ?3",
        params![p.group_id, p.goal_id, p.parent_id],
        |r| r.get(0),
    )
    .map_err(err)
}

#[derive(Default)]
pub(super) struct TaskFields {
    pub(super) title: String,
    pub(super) note: Option<String>,
    pub(super) link: Option<String>,
    pub(super) plan_date: Option<String>,
    pub(super) start_date: Option<String>,
    pub(super) due_date: Option<String>,
    pub(super) task_type: TaskType,
    pub(super) repeat_rule: Option<String>,
    pub(super) repeat_total: Option<i64>,
    pub(super) repeat_until: Option<String>,
    pub(super) target: Option<i64>,
    pub(super) unit: Option<String>,
    pub(super) period: Option<Period>,
    pub(super) done_before: i64,
}

impl TaskFields {
    fn from_task(t: &Task) -> Self {
        Self {
            title: t.title.clone(),
            note: t.note.clone(),
            link: t.link.clone(),
            plan_date: t.plan_date.clone(),
            start_date: t.start_date.clone(),
            due_date: t.due_date.clone(),
            task_type: t.task_type,
            repeat_rule: t.repeat_rule.clone(),
            repeat_total: t.repeat_total,
            repeat_until: t.repeat_until.clone(),
            target: t.target,
            unit: t.unit.clone(),
            period: t.period,
            done_before: t.done_before,
        }
    }

    fn apply(mut self, p: &TaskPatch) -> Self {
        macro_rules! take {
            ($($f:ident),*) => { $( if let Some(v) = p.$f.clone() { self.$f = v; } )* };
        }
        take!(note, link, plan_date, start_date, due_date, repeat_rule, repeat_total, repeat_until, target, unit, period);
        if let Some(v) = p.title.clone() {
            self.title = v;
        }
        if let Some(v) = p.task_type {
            self.task_type = v;
        }
        self
    }

    /// Normalizes and checks; fields that don't belong to the type are cleared. Dates by type:
    /// normal / progress = optional [start, due] range; repeat = due (current occurrence, set by
    /// create / update) + plan as series start and until as end (monthly) or plan only (after);
    /// checkin = plan as start, until as end.
    pub(super) fn validated(self, has_children: bool) -> Result<Self, String> {
        let mut f = Self {
            title: common::require(&self.title, "标题", 500)?,
            note: common::clean(self.note),
            link: common::clean(self.link),
            plan_date: common::clean(self.plan_date),
            start_date: common::clean(self.start_date),
            due_date: common::clean(self.due_date),
            repeat_rule: common::clean(self.repeat_rule),
            repeat_until: common::clean(self.repeat_until),
            unit: common::clean(self.unit),
            ..self
        };
        common::check_len(&f.note, "内容", 5000)?;
        common::check_len(&f.link, "链接", 1000)?;
        common::check_date(&f.plan_date, "开始日期")?;
        common::check_date(&f.start_date, "开始日期")?;
        common::check_date(&f.due_date, "截止日期")?;
        common::check_date(&f.repeat_until, "结束日期")?;
        if f.task_type != TaskType::Normal && has_children {
            return Err("有子任务的任务只能是普通任务".into());
        }
        let total_ok = |n: Option<i64>, what: &str| match n {
            Some(n) if !(1..=10000).contains(&n) => Err(format!("{what}要在 1～10000 之间")),
            _ => Ok(()),
        };
        if f.task_type != TaskType::Repeat {
            f.done_before = 0;
        }
        match f.task_type {
            TaskType::Normal | TaskType::Progress => {
                // older data: a plan date folds into the range
                if let Some(p) = f.plan_date.take() {
                    if f.start_date.is_none() && f.due_date.as_deref().is_none_or(|d| p.as_str() <= d) {
                        f.start_date = Some(p.clone());
                    }
                    f.due_date.get_or_insert(p);
                }
                (f.repeat_rule, f.repeat_total, f.repeat_until) = (None, None, None);
                if f.task_type == TaskType::Normal {
                    (f.target, f.unit, f.period) = (None, None, None);
                } else {
                    match f.target {
                        Some(n) if (1..=100000).contains(&n) => {}
                        _ => return Err("请设置目标数量（1～100000）".into()),
                    }
                    common::check_len(&f.unit, "单位", 10)?;
                    f.period = Some(Period::All);
                }
            }
            TaskType::Repeat => {
                let rule = Rule::parse(f.repeat_rule.as_deref().ok_or("请设置重复规则")?)?;
                if rule.counted() {
                    total_ok(f.repeat_total, "一共几次")?;
                    f.plan_date = None;
                } else {
                    f.repeat_total = None;
                }
                f.repeat_until = None;
                if !(0..=10000).contains(&f.done_before) {
                    return Err("已经做了几次要在 0～10000 之间".into());
                }
                (f.start_date, f.target, f.unit, f.period) = (None, None, None, None);
            }
            TaskType::Checkin => {
                let rule = Rule::parse(f.repeat_rule.as_deref().ok_or("请设置打卡的日子")?)?;
                if !matches!(rule, Rule::Daily | Rule::Weekly(_)) {
                    return Err("打卡只能按每天或每周固定几天".into());
                }
                (f.plan_date, f.repeat_total, f.repeat_until, f.target, f.unit, f.period) = (None, None, None, None, None, None);
            }
        }
        if f.start_date.is_some() && f.due_date.is_none() {
            return Err("时间段要有结束日期".into());
        }
        check_range(&f.start_date, &f.due_date, "时间段")?;
        Ok(f)
    }

    /// Repeat: the current occurrence of a new or re-planned series — the first one from today, or
    /// from the series start if that is later.
    fn first_due(&self, today: &str) -> Result<String, String> {
        let rule = Rule::parse(self.repeat_rule.as_deref().unwrap_or_default())?;
        let from = self.plan_date.as_deref().filter(|s| *s > today).unwrap_or(today);
        let d = rule.first_from(from);
        if self.repeat_until.as_deref().is_some_and(|u| d.as_str() > u) {
            return Err("时间段里没有要做的日子".into());
        }
        Ok(d)
    }

    /// Repeat: `done_count` (occurrences done so far, None = unchanged) → done_before, given the
    /// occurrences already logged.
    fn set_done_count(&mut self, done_count: Option<i64>, logged: i64) -> Result<(), String> {
        if let Some(n) = done_count {
            if n < logged {
                return Err(format!("已经记了 {logged} 次，不能少于这个数"));
            }
            self.done_before = n - logged;
        }
        if !(0..=10000).contains(&self.done_before) {
            return Err("已经做了几次要在 0～10000 之间".into());
        }
        if self.repeat_total.is_some_and(|t| self.done_before + logged > t) {
            return Err("已经做了的次数不能多于一共几次".into());
        }
        Ok(())
    }
}

/// Unchecks every checked ancestor of `id` (a subtree below them is no longer all done).
pub(super) fn reopen_ancestors(conn: &Connection, id: i64) -> Result<(), String> {
    conn.execute(
        &format!(
            "WITH RECURSIVE up(id) AS (
               SELECT parent_id FROM todo_tasks WHERE id = ?1 AND parent_id IS NOT NULL
               UNION ALL SELECT t.parent_id FROM todo_tasks t JOIN up ON t.id = up.id WHERE t.parent_id IS NOT NULL)
             UPDATE todo_tasks SET done = 0, done_at = NULL, updated_at = {NOW} WHERE id IN (SELECT id FROM up) AND done = 1"
        ),
        [id],
    )
    .map_err(err)?;
    Ok(())
}

pub fn create_task(conn: &Connection, patch: TaskPatch) -> Result<Task, String> {
    create_task_on(conn, patch, &today(conn)?)
}

pub fn create_task_on(conn: &Connection, patch: TaskPatch, today: &str) -> Result<Task, String> {
    let place = resolve_place(conn, patch.group_id, patch.goal_id.flatten(), patch.parent_id)?;
    let mut f = TaskFields::default().apply(&patch).validated(false)?;
    let done_on = common::clean(patch.done_on.clone().flatten());
    if done_on.is_some() && f.task_type != TaskType::Normal {
        return Err("只有普通任务能直接加成已完成的".into());
    }
    if f.task_type == TaskType::Repeat {
        f.set_done_count(patch.done_count, 0)?;
        f.due_date = Some(f.first_due(today)?);
    }
    let files = attachments::clean_ids(conn, patch.attachments.as_deref().unwrap_or_default())?;
    if let Some(n) = patch.from_note {
        super::super::notes::get(conn, n).map_err(|_| "那条笔记找不到了，可能已经被删除了".to_string())?;
    }
    let tx = common::Tx::begin(conn)?;
    tx.execute(
        "INSERT INTO todo_tasks (group_id, goal_id, parent_id, title, note, link, plan_date, start_date, due_date, collapsed, sort_order,
           task_type, repeat_rule, repeat_total, repeat_until, target, unit, period, done_before, from_note)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)",
        params![
            place.group_id, place.goal_id, place.parent_id, f.title, f.note, f.link, f.plan_date, f.start_date, f.due_date,
            patch.collapsed.unwrap_or(false), next_sort(&tx, place)?, f.task_type, f.repeat_rule, f.repeat_total,
            f.repeat_until, f.target, f.unit, f.period, f.done_before, patch.from_note
        ],
    )
    .map_err(err)?;
    let id = tx.last_insert_rowid();
    attachments::set(&tx, Owner::Task, id, &files)?;
    match done_on {
        // a done parent stays done, on the day of what was done last under it (one given a day of its own keeps that)
        Some(_) => {
            let up = place.parent_id.map(|p| task(&tx, p)).transpose()?.filter(|p| p.done);
            let last: Option<String> = tx.query_row("SELECT max(done_at) FROM todo_tasks WHERE parent_id = ?1", [place.parent_id], |r| r.get(0)).map_err(err)?;
            put_done_on(&tx, id, done_on, today)?;
            let day = day_of(&tx, &task(&tx, id)?.done_at)?;
            if let (Some(p), Some(d)) = (up, &day) {
                let was = day_of(&tx, &p.done_at)?;
                if was.is_some() && was == day_of(&tx, &last)? && was < day {
                    redate(&tx, p.id, d)?;
                }
            }
        }
        None => reopen_ancestors(&tx, id)?,
    }
    settle(&tx, id, today)?;
    tx.commit().map_err(err)?;
    task_view(conn, id)
}

pub(super) fn has_children(conn: &Connection, id: i64) -> Result<bool, String> {
    Ok(count_of(conn, "SELECT count(*) FROM todo_tasks WHERE parent_id = ?1", &[&id])? > 0)
}

pub fn update_task(conn: &Connection, id: i64, patch: TaskPatch) -> Result<Task, String> {
    update_task_on(conn, id, patch, &today(conn)?)
}

pub fn update_task_on(conn: &Connection, id: i64, patch: TaskPatch, today: &str) -> Result<Task, String> {
    let old = task(conn, id)?;
    if patch.parent_id.is_some() {
        return Err("不能在这里改上一层任务".into());
    }
    let mut f = TaskFields::from_task(&old).apply(&patch).validated(has_children(conn, id)?)?;
    if f.task_type == TaskType::Repeat {
        f.set_done_count(patch.done_count, count_of(conn, "SELECT count(*) FROM todo_logs WHERE task_id = ?1", &[&id])?)?;
        let replanned = old.task_type != TaskType::Repeat || f.repeat_rule != old.repeat_rule || f.plan_date != old.plan_date;
        if replanned || f.due_date.is_none() {
            f.due_date = Some(f.first_due(today)?);
        }
    }
    let tx = common::Tx::begin(conn)?;
    let moving = patch.group_id.is_some_and(|g| g != old.group_id) || patch.goal_id.is_some_and(|g| g != old.goal_id);
    if moving {
        if old.parent_id.is_some() {
            return Err("子任务跟着上一层任务走，不能单独移动".into());
        }
        let goal_id = patch.goal_id.unwrap_or(old.goal_id);
        let place = resolve_place(&tx, Some(patch.group_id.unwrap_or(old.group_id)), goal_id, None)?;
        tx.execute(
            "UPDATE todo_tasks SET group_id = ?1, goal_id = ?2, sort_order = ?3 WHERE id = ?4",
            params![place.group_id, place.goal_id, next_sort(&tx, place)?, id],
        )
        .map_err(err)?;
        tx.execute(
            "WITH RECURSIVE sub(id) AS (
               SELECT id FROM todo_tasks WHERE parent_id = ?1
               UNION ALL SELECT t.id FROM todo_tasks t JOIN sub ON t.parent_id = sub.id)
             UPDATE todo_tasks SET group_id = ?2, goal_id = ?3 WHERE id IN (SELECT id FROM sub)",
            params![id, place.group_id, place.goal_id],
        )
        .map_err(err)?;
    }
    tx.execute(
        &format!(
            "UPDATE todo_tasks SET title = ?1, note = ?2, link = ?3, plan_date = ?4, start_date = ?5, due_date = ?6,
               collapsed = ?7, task_type = ?8, repeat_rule = ?9, repeat_total = ?10, repeat_until = ?11, target = ?12,
               unit = ?13, period = ?14, done_before = ?15, updated_at = {NOW} WHERE id = ?16"
        ),
        params![
            f.title, f.note, f.link, f.plan_date, f.start_date, f.due_date, patch.collapsed.unwrap_or(old.collapsed),
            f.task_type, f.repeat_rule, f.repeat_total, f.repeat_until, f.target, f.unit, f.period, f.done_before, id
        ],
    )
    .map_err(err)?;
    if let Some(files) = &patch.attachments {
        attachments::set(&tx, Owner::Task, id, files)?;
    }
    settle(&tx, id, today)?; // e.g. a lowered target may complete it
    if let Some(day) = patch.done_on {
        put_done_on(&tx, id, day, today)?;
    }
    tx.commit().map_err(err)?;
    task_view(conn, id)
}

/// `day` as a done_at (no day: now). Today is now, the day `had` already is on keeps `had`, another day is its local noon.
/// Today is the Mac's (not a caller's `today`): a timestamp has to land on the day it is for.
fn stamp(conn: &Connection, had: Option<&str>, day: Option<&str>) -> Result<String, String> {
    conn.query_row(
        &format!(
            "SELECT CASE WHEN date(?1, 'localtime') = ?2 THEN ?1 WHEN ?2 IS NULL OR ?2 = date('now', 'localtime') THEN {NOW}
               ELSE strftime('%Y-%m-%dT%H:%M:%fZ', ?2 || ' 12:00:00', 'utc') END"
        ),
        [had, day],
        |r| r.get(0),
    )
    .map_err(err)
}

/// The local day of a done_at.
fn day_of(conn: &Connection, at: &Option<String>) -> Result<Option<String>, String> {
    conn.query_row("SELECT date(?1, 'localtime')", [at], |r| r.get(0)).map_err(err)
}

/// The day something was done: a real date, not a future one.
fn check_done_day(day: &str, today: &str) -> Result<(), String> {
    common::check_date(&Some(day.to_string()), "完成时间")?;
    if day > today {
        return Err("不能是未来的日子".into());
    }
    Ok(())
}

/// The day of the last record.
fn last_log(conn: &Connection, id: i64) -> Result<Option<String>, String> {
    conn.query_row("SELECT max(day) FROM todo_logs WHERE task_id = ?1", [id], |r| r.get(0)).map_err(err)
}

/// Checks the task and its subtree as done `at` (what is already done keeps its own time), then any parent whose
/// children are now all done, as done when the last of them was.
pub(super) fn mark_done(conn: &Connection, id: i64, at: &str) -> Result<(), String> {
    conn.execute(
        &format!(
            "WITH RECURSIVE sub(id) AS (
               SELECT ?1 UNION ALL SELECT t.id FROM todo_tasks t JOIN sub ON t.parent_id = sub.id)
             UPDATE todo_tasks SET done = 1, done_at = ?2, updated_at = {NOW}
             WHERE id IN (SELECT id FROM sub) AND done = 0"
        ),
        params![id, at],
    )
    .map_err(err)?;
    let mut child = id;
    while let Some(parent) = task(conn, child)?.parent_id {
        if count_of(conn, "SELECT count(*) FROM todo_tasks WHERE parent_id = ?1 AND done = 0", &[&parent])? > 0 {
            break;
        }
        conn.execute(
            &format!(
                "UPDATE todo_tasks SET done = 1, updated_at = {NOW}, done_at = coalesce((SELECT max(c.done_at) FROM todo_tasks c WHERE c.parent_id = ?1), ?2)
                 WHERE id = ?1 AND done = 0"
            ),
            params![parent, at],
        )
        .map_err(err)?;
        child = parent;
    }
    Ok(())
}

/// Moves a done task's completion to `day`. A parent done on the day the last of its children was (as they were before
/// the change: it was checked along with them) moves to when the last of them is done now, level by level; one done on a
/// day of its own stays, and so does what is above it.
fn redate(conn: &Connection, id: i64, day: &str) -> Result<(), String> {
    let last = |parent: i64| -> Result<Option<String>, String> { conn.query_row("SELECT max(done_at) FROM todo_tasks WHERE parent_id = ?1", [parent], |r| r.get(0)).map_err(err) };
    let mut t = task(conn, id)?;
    let mut at = stamp(conn, t.done_at.as_deref(), Some(day))?;
    while t.done_at.as_ref() != Some(&at) {
        let mut parent = t.parent_id.map(|p| task(conn, p)).transpose()?.filter(|p| p.done && p.done_at.is_some());
        if let Some(p) = &parent {
            if day_of(conn, &p.done_at)? != day_of(conn, &last(p.id)?)? {
                parent = None;
            }
        }
        conn.execute(&format!("UPDATE todo_tasks SET done_at = ?2, updated_at = {NOW} WHERE id = ?1"), params![t.id, at]).map_err(err)?;
        let Some(p) = parent else { break };
        at = last(p.id)?.unwrap_or(at);
        t = p;
    }
    Ok(())
}

/// The 完成时间 field: see `TaskPatch::done_on`.
fn put_done_on(conn: &Connection, id: i64, day: Option<String>, today: &str) -> Result<(), String> {
    let t = task(conn, id)?;
    let day = common::clean(day);
    if let Some(d) = &day {
        check_done_day(d, today)?;
    }
    match (t.task_type, t.done, day) {
        (TaskType::Normal, false, Some(d)) => mark_done(conn, id, &stamp(conn, None, Some(&d))?),
        (_, true, Some(d)) => redate(conn, id, &d),
        (TaskType::Normal, true, None) => mark_undone(conn, id),
        (TaskType::Normal, false, None) => Ok(()),
        (_, true, None) => Err("只有普通任务能清空完成时间".into()),
        (TaskType::Repeat, ..) => Err("重复任务还没结束，没有完成时间：完成这一次，写是哪天做的".into()),
        (TaskType::Checkin, ..) => Err("打卡任务还没结束，没有完成时间：给那天打卡".into()),
        (TaskType::Progress, ..) => Err("进度条任务还没做满，没有完成时间：记那天的数量".into()),
    }
}

pub(super) fn mark_undone(conn: &Connection, id: i64) -> Result<(), String> {
    conn.execute(&format!("UPDATE todo_tasks SET done = 0, done_at = NULL, updated_at = {NOW} WHERE id = ?1"), [id])
        .map_err(err)?;
    reopen_ancestors(conn, id)
}

/// Completes / reopens a counted repeat or progress task from its count, and a check-in whose
/// 时间段 is over or fully checked (un-checking a day before the end reopens it). What the records complete was done on
/// the day of the last one; a 时间段 that is just over closes now.
pub(super) fn settle(conn: &Connection, id: i64, today: &str) -> Result<(), String> {
    let mut t = task(conn, id)?;
    enrich(conn, &mut t, today)?;
    let mut by_records = true;
    let reached = match t.task_type {
        TaskType::Repeat => match t.repeat_total {
            Some(n) => t.count >= n,
            None => return Ok(()),
        },
        TaskType::Checkin => match &t.due_date {
            Some(end) => {
                by_records = all_checked(conn, &t, end)?;
                by_records || end.as_str() < today // nothing left to check, or over
            }
            None => return Ok(()),
        },
        TaskType::Progress => t.total_amount >= t.target.unwrap_or(i64::MAX),
        TaskType::Normal => return Ok(()),
    };
    match (reached, t.done) {
        (true, false) => mark_done(conn, id, &stamp(conn, None, last_log(conn, id)?.filter(|_| by_records).as_deref())?),
        (false, true) => mark_undone(conn, id),
        _ => Ok(()),
    }
}

/// Check-in with an end: every scheduled day from the start (or the day it was added) to the end
/// has its check. A range without any scheduled day doesn't count (it ends with the range).
pub(super) fn all_checked(conn: &Connection, t: &Task, end: &str) -> Result<bool, String> {
    let Ok(rule) = Rule::parse(t.repeat_rule.as_deref().unwrap_or_default()) else { return Ok(false) };
    let start = match &t.start_date {
        Some(s) => s.clone(),
        None => conn.query_row("SELECT date(?1, 'localtime')", [&t.created_at], |r| r.get(0)).map_err(err)?,
    };
    let mut st = conn.prepare("SELECT day FROM todo_logs WHERE task_id = ?1").map_err(err)?;
    let logged: std::collections::HashSet<String> = st.query_map([t.id], |r| r.get(0)).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
    let (a, b) = (common::day_number(&start), common::day_number(end));
    let days: Vec<String> = (a..=b.min(a + 3660)).map(common::from_day_number).filter(|d| rule.scheduled(d)).collect();
    Ok(!days.is_empty() && days.iter().all(|d| logged.contains(d)))
}

/// Moves a repeat task (`count` occurrences done) to its next occurrence, or ends the series when
/// the total or end date is reached. The next one comes after both the current occurrence and the
/// day it was done / skipped, so a late finish doesn't leave a trail of overdue occurrences.
pub(super) fn advance(conn: &Connection, t: &Task, completed: &str, count: i64) -> Result<(), String> {
    let rule = Rule::parse(t.repeat_rule.as_deref().unwrap_or_default())?;
    let anchor = t.due_date.as_deref().ok_or("重复任务没有日期")?;
    let next = rule.next(anchor.max(completed), completed);
    let ended = t.repeat_total.is_some_and(|n| count >= n) || t.repeat_until.as_deref().is_some_and(|u| next.as_str() > u);
    if ended {
        return mark_done(conn, t.id, &stamp(conn, None, Some(completed))?);
    }
    conn.execute(&format!("UPDATE todo_tasks SET due_date = ?1, updated_at = {NOW} WHERE id = ?2"), params![next, t.id])
        .map_err(err)?;
    Ok(())
}

/// The circle in the list. normal: check / uncheck (cascades). repeat: finish this occurrence (logged,
/// dates move on). checkin: check in / undo today. progress: +1 today. Unchecking a finished
/// repeat / progress task reopens it.
pub fn set_done_on(conn: &Connection, id: i64, done: bool, today: &str) -> Result<(), String> {
    set_done_day(conn, id, done, None, today)
}

/// The same, done on `day` (none: `today`, the Mac's is now): this occurrence, this day's check, this +1. A task already done moves its
/// completion there (a check-in: back-fills that day). Unchecking has no day.
pub fn set_done_day(conn: &Connection, id: i64, done: bool, day: Option<&str>, today: &str) -> Result<(), String> {
    let t = task(conn, id)?;
    if let Some(d) = day.filter(|_| done) {
        check_done_day(d, today)?;
        if t.task_type == TaskType::Checkin {
            check_scheduled(&t, d)?;
        }
    }
    let on = day.filter(|_| done).unwrap_or(today);
    let tx = common::Tx::begin(conn)?;
    match (t.task_type, done) {
        (TaskType::Normal | TaskType::Repeat | TaskType::Progress, true) if t.done => {
            if let Some(d) = day {
                redate(&tx, id, d)?;
            }
        }
        (TaskType::Normal, true) => mark_done(&tx, id, &stamp(&tx, None, Some(on))?)?,
        (TaskType::Normal, false) => mark_undone(&tx, id)?,
        (TaskType::Repeat, true) => {
            tx.execute("INSERT INTO todo_logs (task_id, day) VALUES (?1, ?2)", params![id, on]).map_err(err)?;
            let count = t.done_before + count_of(&tx, "SELECT count(*) FROM todo_logs WHERE task_id = ?1", &[&id])?;
            // the last one done: an older one filled in late doesn't pull 完成后再过多久 back
            advance(&tx, &t, &last_log(&tx, id)?.unwrap_or_else(|| on.into()), count)?;
        }
        (TaskType::Checkin, true) => {
            tx.execute(
                "INSERT INTO todo_logs (task_id, day) SELECT ?1, ?2 WHERE NOT EXISTS (SELECT 1 FROM todo_logs WHERE task_id = ?1 AND day = ?2)",
                params![id, on],
            )
            .map_err(err)?;
            settle(&tx, id, today)?;
        }
        (TaskType::Checkin, false) => {
            tx.execute("DELETE FROM todo_logs WHERE task_id = ?1 AND day = ?2", params![id, today]).map_err(err)?;
            settle(&tx, id, today)?;
        }
        (TaskType::Progress, true) => {
            tx.execute("INSERT INTO todo_logs (task_id, day, amount) VALUES (?1, ?2, 1)", params![id, on]).map_err(err)?;
            settle(&tx, id, today)?;
        }
        (TaskType::Repeat | TaskType::Progress, false) if t.done => mark_undone(&tx, id)?,
        _ => {}
    }
    tx.commit().map_err(err)
}

/// Daily sweep: check-ins whose 时间段 ended before `today`, or whose every day is already checked
/// (e.g. checked in before that rule existed), are completed. Returns how many.
pub fn close_ended(conn: &Connection, today: &str) -> Result<usize, String> {
    let mut st = conn
        .prepare("SELECT id FROM todo_tasks WHERE task_type = 'checkin' AND done = 0 AND due_date IS NOT NULL")
        .map_err(err)?;
    let ids: Vec<i64> = st.query_map([], |r| r.get(0)).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
    let tx = common::Tx::begin(conn)?;
    for id in &ids {
        settle(&tx, *id, today)?;
    }
    let closed = ids.iter().map(|id| task(&tx, *id).map(|t| t.done)).filter(|d| matches!(d, Ok(true))).count();
    tx.commit().map_err(err)?;
    Ok(closed)
}

/// The tasks that are done (what else a change checked or unchecked: the subtasks, the ones above).
pub fn done_ids(conn: &Connection) -> Result<std::collections::HashSet<i64>, String> {
    let mut st = conn.prepare("SELECT id FROM todo_tasks WHERE done = 1").map_err(err)?;
    let rows = st.query_map([], |r| r.get(0)).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

#[cfg(test)]
pub fn set_done(conn: &Connection, id: i64, done: bool) -> Result<(), String> {
    set_done_on(conn, id, done, &today(conn)?)
}

/// Repeat tasks: move on to the next occurrence without counting this one.
pub fn skip_on(conn: &Connection, id: i64, today: &str) -> Result<(), String> {
    let t = task(conn, id)?;
    if t.task_type != TaskType::Repeat || t.done {
        return Err("只有没结束的重复任务能跳过".into());
    }
    let tx = common::Tx::begin(conn)?;
    let count = t.done_before + count_of(&tx, "SELECT count(*) FROM todo_logs WHERE task_id = ?1", &[&id])?;
    advance(&tx, &t, today, count)?;
    tx.commit().map_err(err)
}

/// Deletes the task and all its subtasks (FK cascade).
pub fn delete_task(conn: &Connection, id: i64) -> Result<(), String> {
    match conn.execute("DELETE FROM todo_tasks WHERE id = ?1", [id]).map_err(err)? {
        0 => Err(gone("任务")),
        _ => attachments::prune(conn),
    }
}

// ---------- logs (repeat occurrences, check-ins, progress amounts) ----------

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Log {
    pub id: i64,
    pub task_id: i64,
    pub day: String,
    pub amount: i64,
    pub created_at: String,
}

/// Newest first.
pub fn logs(conn: &Connection, task_id: i64) -> Result<Vec<Log>, String> {
    task(conn, task_id)?;
    let mut st = conn
        .prepare("SELECT id, task_id, day, amount, created_at FROM todo_logs WHERE task_id = ?1 ORDER BY day DESC, id DESC")
        .map_err(err)?;
    let rows = st
        .query_map([task_id], |r| Ok(Log { id: r.get(0)?, task_id: r.get(1)?, day: r.get(2)?, amount: r.get(3)?, created_at: r.get(4)? }))
        .map_err(err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(err)
}

/// Check-in: `day` is one of its days (scheduled, inside its 时间段).
pub fn check_scheduled(t: &Task, day: &str) -> Result<(), String> {
    let rule = Rule::parse(t.repeat_rule.as_deref().unwrap_or_default())?;
    if !rule.scheduled(day) || t.start_date.as_deref().is_some_and(|s| day < s) || t.due_date.as_deref().is_some_and(|e| day > e) {
        return Err("这天不用打卡".into());
    }
    Ok(())
}

/// Progress: count `amount` on `day`. Check-in: check in (or back-fill) `day` — a scheduled day
/// between the start and today; checking a checked day again un-checks it.
pub fn log_on(conn: &Connection, task_id: i64, day: &str, amount: i64, today: &str) -> Result<(), String> {
    let t = task(conn, task_id)?;
    common::check_date(&Some(day.to_string()), "日期")?;
    if day > today {
        return Err("不能记未来的日子".into());
    }
    let tx = common::Tx::begin(conn)?;
    match t.task_type {
        TaskType::Progress => {
            if !(1..=100000).contains(&amount) {
                return Err("数量要在 1～100000 之间".into());
            }
            tx.execute("INSERT INTO todo_logs (task_id, day, amount) VALUES (?1, ?2, ?3)", params![task_id, day, amount])
                .map_err(err)?;
        }
        TaskType::Checkin => {
            check_scheduled(&t, day)?;
            if tx.execute("DELETE FROM todo_logs WHERE task_id = ?1 AND day = ?2", params![task_id, day]).map_err(err)? == 0 {
                tx.execute("INSERT INTO todo_logs (task_id, day) VALUES (?1, ?2)", params![task_id, day]).map_err(err)?;
            }
        }
        _ => return Err("这个任务不用记数".into()),
    }
    settle(&tx, task_id, today)?;
    tx.commit().map_err(err)
}

pub fn log(conn: &Connection, id: i64) -> Result<Log, String> {
    conn.query_row("SELECT id, task_id, day, amount, created_at FROM todo_logs WHERE id = ?1", [id], |r| Ok(Log { id: r.get(0)?, task_id: r.get(1)?, day: r.get(2)?, amount: r.get(3)?, created_at: r.get(4)? }))
        .optional()
        .map_err(err)?
        .ok_or_else(|| gone("记录"))
}

/// A repeat / progress / check-in task that ended with the record `was` ends with the last one left; a progress one no
/// longer full on its day without it, on the day it was.
fn follow_logs(conn: &Connection, task_id: i64, was: &Log) -> Result<(), String> {
    let t = task(conn, task_id)?;
    let (true, Some(last), Some(done)) = (t.done, last_log(conn, task_id)?, day_of(conn, &t.done_at)?) else { return Ok(()) };
    if done == was.day {
        return redate(conn, task_id, &last);
    }
    let Some(target) = t.target.filter(|_| t.task_type == TaskType::Progress) else { return Ok(()) };
    let (mut sum, mut by_then, mut full) = (0, 0, None);
    for l in logs(conn, task_id)?.into_iter().rev() {
        sum += l.amount;
        if l.day <= done {
            by_then = sum;
        }
        if sum >= target && full.is_none() {
            full = Some(l.day);
        }
    }
    match full {
        Some(day) if was.day < done && by_then < target && by_then + was.amount >= target => redate(conn, task_id, &day),
        _ => Ok(()),
    }
}

/// An open after-rule (完成后再过多久) task whose next date came from the last time done (`before` its records changed)
/// counts it from the last time now; none left: due from its start, without one today. Skipped since, another rule: stays.
fn recount(conn: &Connection, task_id: i64, before: &str, today: &str) -> Result<(), String> {
    let t = task(conn, task_id)?;
    if t.task_type != TaskType::Repeat || t.done {
        return Ok(());
    }
    let rule = Rule::parse(t.repeat_rule.as_deref().unwrap_or_default())?;
    if !matches!(rule, Rule::After(..)) || t.due_date.as_deref() != Some(rule.next(before, before).as_str()) {
        return Ok(());
    }
    let next = match last_log(conn, task_id)? {
        Some(last) => rule.next(&last, &last),
        None => t.plan_date.unwrap_or_else(|| today.into()),
    };
    conn.execute(&format!("UPDATE todo_tasks SET due_date = ?2, updated_at = {NOW} WHERE id = ?1"), params![task_id, next]).map_err(err)?;
    Ok(())
}

/// Moves a record to another day; what follows from it: `recount`, `follow_logs`.
pub fn move_log(conn: &Connection, id: i64, day: &str, today: &str) -> Result<(), String> {
    let l = log(conn, id)?;
    check_done_day(day, today)?;
    if l.day == day {
        return Ok(());
    }
    let t = task(conn, l.task_id)?;
    if t.task_type == TaskType::Checkin {
        check_scheduled(&t, day)?;
        if count_of(conn, "SELECT count(*) FROM todo_logs WHERE task_id = ?1 AND day = ?2", &[&t.id, &day])? > 0 {
            return Err("这天已经打过卡了".into());
        }
    }
    let tx = common::Tx::begin(conn)?;
    let before = last_log(&tx, t.id)?.unwrap_or_else(|| l.day.clone());
    tx.execute("UPDATE todo_logs SET day = ?2 WHERE id = ?1", params![id, day]).map_err(err)?;
    recount(&tx, t.id, &before, today)?;
    follow_logs(&tx, t.id, &l)?;
    settle(&tx, t.id, today)?;
    tx.commit().map_err(err)
}

/// Deletes a record; what follows from it as when one moves.
pub fn delete_log(conn: &Connection, id: i64) -> Result<(), String> {
    delete_log_on(conn, id, &today(conn)?)
}

pub fn delete_log_on(conn: &Connection, id: i64, today: &str) -> Result<(), String> {
    let l = log(conn, id)?;
    let tx = common::Tx::begin(conn)?;
    let before = last_log(&tx, l.task_id)?.unwrap_or_else(|| l.day.clone());
    tx.execute("DELETE FROM todo_logs WHERE id = ?1", [id]).map_err(err)?;
    recount(&tx, l.task_id, &before, today)?;
    settle(&tx, l.task_id, today)?;
    follow_logs(&tx, l.task_id, &l)?; // still full without it
    tx.commit().map_err(err)
}
