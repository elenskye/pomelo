//! 一步一步's 今天, 回看 and 月历 (rules: todo.rs).

use super::*;

/// A task with where it lives, for cross-place lists.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlacedTask {
    #[serde(flatten)]
    pub task: Task,
    pub group_name: String,
    pub goal_name: Option<String>,
    pub parent_title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Agenda {
    pub today: String,
    pub overdue: Vec<PlacedTask>,
    pub due: Vec<PlacedTask>,
    pub done_today: Vec<PlacedTask>,
}

pub(super) const PLACE_ORDER: &str = "g.sort_order, g.id, go.sort_order, go.id, t.sort_order, t.id";

pub(super) fn placed(conn: &Connection, filter: &str, order: &str, args: &[&dyn rusqlite::ToSql], today: &str) -> Result<Vec<PlacedTask>, String> {
    let mut st = conn
        .prepare(&format!(
            "SELECT {TASK_COLS}, g.name, go.name, p.title
             FROM todo_tasks t JOIN todo_groups g ON g.id = t.group_id
               LEFT JOIN todo_goals go ON go.id = t.goal_id LEFT JOIN todo_tasks p ON p.id = t.parent_id
             WHERE {filter} ORDER BY {order}"
        ))
        .map_err(err)?;
    let n = TASK_NCOLS;
    let mut out = st
        .query_map(args, |r| Ok(PlacedTask { task: task_row(r)?, group_name: r.get(n)?, goal_name: r.get(n + 1)?, parent_title: r.get(n + 2)? }))
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    for p in &mut out {
        enrich(conn, &mut p.task, today)?;
    }
    Ok(out)
}

/// Dated tasks (normal / repeat / progress): due today or earlier, or today inside [start, due].
/// A repeat task's plan date is its series start, not a day to do it.
pub(super) fn dated_hit(t: &Task, today: &str) -> bool {
    let le = |d: &Option<String>| d.as_deref().is_some_and(|d| d <= today);
    (t.task_type != TaskType::Repeat && le(&t.plan_date))
        || le(&t.due_date)
        || (le(&t.start_date) && t.due_date.as_deref().is_some_and(|d| today <= d))
}

pub(super) fn is_overdue(t: &Task, today: &str) -> bool {
    match (&t.due_date, &t.plan_date) {
        (Some(d), _) => d.as_str() < today,
        (None, Some(p)) => p.as_str() < today,
        (None, None) => false,
    }
}

/// Check-ins: today inside their optional [start, due] range.
pub(super) fn started(t: &Task, today: &str) -> bool {
    t.start_date.as_deref().is_none_or(|s| s <= today) && t.due_date.as_deref().is_none_or(|e| today <= e)
}

pub fn agenda(conn: &Connection, today: &str) -> Result<Agenda, String> {
    common::check_date(&Some(today.to_string()), "日期")?;
    let open = placed(conn, "t.done = 0 AND (go.id IS NULL OR go.status = 'active')", PLACE_ORDER, &[], today)?;
    let (mut overdue, mut due, mut done_today) = (Vec::new(), Vec::new(), Vec::new());
    for p in open {
        let t = &p.task;
        match t.task_type {
            TaskType::Checkin => {
                let rule = Rule::parse(t.repeat_rule.as_deref().unwrap_or_default())?;
                if t.logged_today {
                    done_today.push(p);
                } else if started(t, today) && rule.scheduled(today) {
                    due.push(p);
                }
            }
            _ => {
                if t.logged_today {
                    done_today.push(p.clone()); // an occurrence / amount done today
                }
                if dated_hit(t, today) {
                    if is_overdue(t, today) { overdue.push(p) } else { due.push(p) }
                }
            }
        }
    }
    overdue.sort_by(|a, b| {
        let key = |p: &PlacedTask| p.task.due_date.clone().or(p.task.plan_date.clone());
        key(a).cmp(&key(b))
    });
    let finished = placed(conn, "t.done = 1 AND date(t.done_at, 'localtime') = ?1", "t.done_at", &[&today], today)?;
    for p in finished {
        if !done_today.iter().any(|d: &PlacedTask| d.task.id == p.task.id) {
            done_today.push(p);
        }
    }
    Ok(Agenda { today: today.into(), overdue, due, done_today })
}

/// Several new subtasks under `parent_id`, in order, as one step (柚子's 拆成子任务 the user picked).
pub fn create_subtasks(conn: &Connection, parent_id: i64, titles: &[String], today: &str) -> Result<Vec<Task>, String> {
    if titles.is_empty() || titles.len() > 20 {
        return Err("一次加 1～20 个子任务".into());
    }
    let tx = common::Tx::begin(conn)?;
    let mut out = Vec::with_capacity(titles.len());
    for t in titles {
        out.push(create_task_on(&tx, TaskPatch { parent_id: Some(parent_id), title: Some(t.clone()), ..Default::default() }, today)?);
    }
    tx.commit()?;
    Ok(out)
}

/// Several new root tasks from a note, in order, as one step (柚子转为待办: the cards the user picked, each
/// with its own place and fields, checked as the task panel's are).
pub fn create_from_note(conn: &Connection, note_id: i64, tasks: Vec<TaskPatch>, today: &str) -> Result<Vec<Task>, String> {
    if tasks.is_empty() || tasks.len() > 20 {
        return Err("一次加 1～20 个待办".into());
    }
    let tx = common::Tx::begin(conn)?;
    let mut out = Vec::with_capacity(tasks.len());
    for t in tasks {
        out.push(create_task_on(&tx, TaskPatch { parent_id: None, from_note: Some(note_id), attachments: None, done_count: None, ..t }, today)?);
    }
    tx.commit()?;
    Ok(out)
}

/// A check-in task's days in a span (柚子's 年度总结).
#[derive(Debug, Clone, PartialEq)]
pub struct Checkins {
    pub title: String,
    pub days: i64,
    /// The longest run of scheduled days all checked.
    pub longest: i64,
    /// The day that run starts on.
    pub longest_from: Option<String>,
    /// The days checked, in order.
    pub on: Vec<String>,
}

/// Check-in tasks with days checked in [from, to], most days first.
pub fn checkins_between(conn: &Connection, from: &str, to: &str) -> Result<Vec<Checkins>, String> {
    let mut st = conn
        .prepare("SELECT t.id, t.title, t.repeat_rule FROM todo_tasks t WHERE t.task_type = 'checkin' AND EXISTS (SELECT 1 FROM todo_logs l WHERE l.task_id = t.id AND l.day BETWEEN ?1 AND ?2) ORDER BY t.id")
        .map_err(err)?;
    let tasks: Vec<(i64, String, Option<String>)> = st.query_map([from, to], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
    let mut days_of = conn.prepare("SELECT DISTINCT day FROM todo_logs WHERE task_id = ?1 AND day BETWEEN ?2 AND ?3 ORDER BY day").map_err(err)?;
    let mut out = vec![];
    for (id, title, rule) in tasks {
        let days: Vec<String> = days_of.query_map(params![id, from, to], |r| r.get(0)).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
        let rule = rule.as_deref().and_then(|r| Rule::parse(r).ok());
        let (mut run, mut longest, mut d) = (0, 0, days[0].clone());
        let (mut run_from, mut longest_from) = (None, None);
        let last = days[days.len() - 1].clone();
        while d <= last {
            if rule.as_ref().is_none_or(|r| r.scheduled(&d)) {
                if days.binary_search(&d).is_ok() {
                    if run == 0 {
                        run_from = Some(d.clone());
                    }
                    run += 1;
                } else {
                    run = 0;
                }
                if run > longest {
                    longest = run;
                    longest_from = run_from.clone();
                }
            }
            d = common::add_days(&d, 1);
        }
        out.push(Checkins { title, days: days.len() as i64, longest, longest_from, on: days });
    }
    out.sort_by(|a, b| (b.days, b.longest).cmp(&(a.days, a.longest)));
    Ok(out)
}

/// Unfinished tasks everywhere (any goal status), in place order (柚子).
pub fn open_tasks(conn: &Connection, today: &str) -> Result<Vec<PlacedTask>, String> {
    placed(conn, "t.done = 0", PLACE_ORDER, &[], today)
}

/// Per goal: the last local day something in it got done (a checked task or a log).
pub fn goals_last_done(conn: &Connection) -> Result<HashMap<i64, String>, String> {
    let mut st = conn
        .prepare(
            "SELECT goal_id, max(day) FROM (
               SELECT goal_id, date(done_at, 'localtime') AS day FROM todo_tasks WHERE done = 1 AND goal_id IS NOT NULL AND done_at IS NOT NULL
               UNION ALL SELECT t.goal_id, l.day FROM todo_logs l JOIN todo_tasks t ON t.id = l.task_id WHERE t.goal_id IS NOT NULL)
             GROUP BY goal_id",
        )
        .map_err(err)?;
    let rows = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

/// Something finished on a day: a checked task, or one log of a repeat / check-in / progress task.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DoneItem {
    pub day: String,
    /// Sort key within the day (UTC timestamp).
    pub at: String,
    /// 第 3 次 / 打卡 / +2 本; None for plain checks.
    pub detail: Option<String>,
    #[serde(flatten)]
    pub task: PlacedTask,
}

/// What got done between two local dates (inclusive), in order.
pub fn done_between(conn: &Connection, from: &str, to: &str) -> Result<Vec<DoneItem>, String> {
    common::check_date(&Some(from.to_string()), "开始日期")?;
    common::check_date(&Some(to.to_string()), "结束日期")?;
    let today = today(conn)?;
    let mut out: Vec<DoneItem> = placed(conn, "t.done = 1 AND date(t.done_at, 'localtime') BETWEEN ?1 AND ?2", "t.done_at", &[&from, &to], &today)?
        .into_iter()
        .map(|p| {
            let at = p.task.done_at.clone().unwrap_or_default();
            let day = conn.query_row("SELECT date(?1, 'localtime')", [&at], |r| r.get(0)).unwrap_or_default();
            DoneItem { day, at, detail: (p.task.task_type != TaskType::Normal).then(|| "全部完成".into()), task: p }
        })
        .collect();
    let mut st = conn
        .prepare(
            "SELECT l.task_id, l.day, l.created_at, l.amount,
               (SELECT count(*) FROM todo_logs x WHERE x.task_id = l.task_id AND (x.day < l.day OR (x.day = l.day AND x.id <= l.id)))
             FROM todo_logs l WHERE l.day BETWEEN ?1 AND ?2 ORDER BY l.id",
        )
        .map_err(err)?;
    let logs: Vec<(i64, String, String, i64, i64)> = st
        .query_map([from, to], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
        .map_err(err)?
        .collect::<Result<_, _>>()
        .map_err(err)?;
    for (task_id, day, at, amount, nth) in logs {
        let Some(p) = placed(conn, "t.id = ?1", "t.id", &[&task_id], &today)?.pop() else { continue };
        let detail = match p.task.task_type {
            TaskType::Repeat => format!("第 {} 次", p.task.done_before + nth),
            TaskType::Checkin => "打卡".into(),
            _ => format!("+{amount}{}", p.task.unit.as_deref().map(|u| format!(" {u}")).unwrap_or_default()),
        };
        out.push(DoneItem { day, at, detail: Some(detail), task: p });
    }
    out.sort_by(|a, b| (&a.day, &a.at).cmp(&(&b.day, &b.at)));
    Ok(out)
}

/// One entry in the month grid.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalItem {
    pub day: String,
    /// due | range | next (a later occurrence of a repeat task) | done
    pub what: String,
    pub detail: Option<String>,
    #[serde(flatten)]
    pub task: PlacedTask,
}

/// Dated work between two local dates: open tasks by their dates (time ranges on every day, repeat
/// tasks with their upcoming occurrences), plus what got done. Check-ins are left out (every day).
pub fn month(conn: &Connection, from: &str, to: &str) -> Result<Vec<CalItem>, String> {
    let done = done_between(conn, from, to)?;
    let today = today(conn)?;
    let open = placed(conn, "t.done = 0 AND t.task_type != 'checkin' AND (go.id IS NULL OR go.status = 'active')", PLACE_ORDER, &[], &today)?;
    let inside = |d: &str| from <= d && d <= to;
    let mut out = Vec::new();
    let mut push = |day: String, what: &str, detail: Option<String>, p: &PlacedTask| {
        out.push(CalItem { day, what: what.into(), detail, task: p.clone() })
    };
    for p in &open {
        let t = &p.task;
        match (&t.start_date, &t.due_date) {
            (Some(s), Some(d)) => {
                let (a, b) = (common::day_number(s.max(&from.to_string())), common::day_number(d.min(&to.to_string())));
                for n in a..=b.min(a + 62) {
                    push(common::from_day_number(n), "range", None, p);
                }
            }
            (None, Some(d)) if inside(d) => push(d.clone(), "due", None, p),
            _ => {}
        }
        if t.task_type == TaskType::Repeat {
            let Ok(rule) = Rule::parse(t.repeat_rule.as_deref().unwrap_or_default()) else { continue };
            let Some(mut anchor) = t.due_date.clone() else { continue };
            for k in 1..=62 {
                let next = rule.next(&anchor, &anchor);
                let n = t.count + k + 1; // occurrence number of `next`
                if next.as_str() > to || t.repeat_total.is_some_and(|tot| n > tot) || t.repeat_until.as_deref().is_some_and(|u| next.as_str() > u) {
                    break;
                }
                if inside(&next) {
                    push(next.clone(), "next", Some(format!("第 {n} 次")), p);
                }
                anchor = next;
            }
        }
    }
    for d in done {
        let DoneItem { day, detail, task, .. } = d;
        out.push(CalItem { day, what: "done".into(), detail, task });
    }
    Ok(out)
}

pub fn today(conn: &Connection) -> Result<String, String> {
    conn.query_row("SELECT date('now', 'localtime')", [], |r| r.get(0)).map_err(err)
}
