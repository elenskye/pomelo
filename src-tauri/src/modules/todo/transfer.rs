//! 一步一步's part of the data file: { groups: [{ name, goals: [{…, tasks }], tasks }] }, subtasks nested.

use super::*;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaskRecord {
    pub title: String,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub link: Option<String>,
    #[serde(default)]
    pub plan_date: Option<String>,
    #[serde(default)]
    pub start_date: Option<String>,
    #[serde(default)]
    pub due_date: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub done: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done_at: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub collapsed: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<TaskRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    #[serde(default, skip_serializing_if = "is_normal")]
    pub task_type: TaskType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat_rule: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat_total: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat_until: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period: Option<Period>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub done_before: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub logs: Vec<LogRecord>,
    /// v13 and older: none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<AttachmentRecord>,
    /// The note it was made from, by its createdAt (v15 and older: none; a note not in the file or
    /// the app: unlinked).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_note: Option<String>,
}

pub(super) fn is_normal(t: &TaskType) -> bool {
    *t == TaskType::Normal
}

pub(super) fn is_zero(n: &i64) -> bool {
    *n == 0
}

pub(super) fn one() -> i64 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LogRecord {
    pub day: String,
    #[serde(default = "one")]
    pub amount: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GoalRecord {
    pub name: String,
    /// v39 and older: none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default)]
    pub status: GoalStatus,
    #[serde(default)]
    pub start_date: Option<String>,
    #[serde(default)]
    pub end_date: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub review: Option<String>,
    #[serde(default)]
    pub tasks: Vec<TaskRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// v13 and older: none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<AttachmentRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GroupRecord {
    pub name: String,
    /// v39 and older: none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default)]
    pub goals: Vec<GoalRecord>,
    #[serde(default)]
    pub tasks: Vec<TaskRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TodoRecord {
    #[serde(default)]
    pub groups: Vec<GroupRecord>,
}

pub(super) fn walk<'a>(tasks: &'a [TaskRecord], out: &mut Vec<&'a TaskRecord>) {
    for t in tasks {
        out.push(t);
        walk(&t.children, out);
    }
}

impl TodoRecord {
    fn all_tasks(&self) -> Vec<&TaskRecord> {
        let mut out = Vec::new();
        for g in &self.groups {
            walk(&g.tasks, &mut out);
            for goal in &g.goals {
                walk(&goal.tasks, &mut out);
            }
        }
        out
    }

    /// Records of any kind (groups + goals + tasks), for import summaries.
    pub fn len(&self) -> usize {
        self.groups.len() + self.groups.iter().map(|g| g.goals.len()).sum::<usize>() + self.all_tasks().len()
    }
}

impl TaskRecord {
    fn fields(&self) -> Result<TaskFields, String> {
        let (mut plan_date, mut start_date, mut due_date) = (self.plan_date.clone(), self.start_date.clone(), self.due_date.clone());
        if self.task_type == TaskType::Repeat && due_date.is_none() {
            due_date = plan_date.take(); // format ≤ 3: the occurrence was the plan date
        }
        if self.task_type == TaskType::Checkin && due_date.is_none() && self.repeat_until.is_some() {
            // format ≤ 4: start / end were plan_date / repeat_until
            (start_date, due_date) = (plan_date.take(), self.repeat_until.clone());
        }
        let f = TaskFields {
            title: self.title.clone(),
            note: self.note.clone(),
            link: self.link.clone(),
            plan_date,
            start_date,
            due_date,
            task_type: self.task_type,
            repeat_rule: self.repeat_rule.clone(),
            repeat_total: self.repeat_total,
            repeat_until: self.repeat_until.clone(),
            target: self.target,
            unit: self.unit.clone(),
            period: self.period,
            done_before: self.done_before,
        }
        .validated(!self.children.is_empty())?;
        if f.task_type == TaskType::Repeat && f.due_date.is_none() {
            return Err("重复任务没有日期".into());
        }
        for l in &self.logs {
            common::check_date(&Some(l.day.clone()), "记录日期")?;
            if l.amount < 1 {
                return Err("记录的数量要大于 0".into());
            }
        }
        Ok(f)
    }
}

pub fn validate_records(rec: &TodoRecord) -> Result<(), String> {
    let mut names = std::collections::HashSet::new();
    for (i, g) in rec.groups.iter().enumerate() {
        let name = common::require(&g.name, "分组名", 30).map_err(|e| format!("{LABEL}第 {} 个分组：{e}", i + 1))?;
        common::clean_icon(g.icon.clone()).map_err(|e| format!("{LABEL}「{name}」：{e}"))?;
        if !names.insert(name.clone()) {
            return Err(format!("{LABEL}：分组「{name}」重复了"));
        }
        for goal in &g.goals {
            validate_goal(GoalFields {
                group_id: 0,
                name: goal.name.clone(),
                icon: goal.icon.clone(),
                status: goal.status.current(),
                start_date: goal.start_date.clone(),
                end_date: goal.end_date.clone(),
                note: goal.note.clone(),
                review: goal.review.clone(),
            })
            .map_err(|e| format!("{LABEL}「{name}」的目标「{}」：{e}", goal.name.trim()))?;
            attachments::check_records(&goal.attachments).map_err(|e| format!("{LABEL}「{name}」的目标「{}」：{e}", goal.name.trim()))?;
        }
        let mut all = Vec::new();
        walk(&g.tasks, &mut all);
        for goal in &g.goals {
            walk(&goal.tasks, &mut all);
        }
        for t in all {
            t.fields().map_err(|e| format!("{LABEL}「{name}」的任务「{}」：{e}", t.title.trim()))?;
            attachments::check_records(&t.attachments).map_err(|e| format!("{LABEL}「{name}」的任务「{}」：{e}", t.title.trim()))?;
        }
    }
    Ok(())
}

pub fn count(conn: &Connection) -> Result<i64, String> {
    conn.query_row(
        "SELECT (SELECT count(*) FROM todo_groups) + (SELECT count(*) FROM todo_goals) + (SELECT count(*) FROM todo_tasks)",
        [],
        |r| r.get(0),
    )
    .map_err(err)
}

pub(super) fn insert_tasks(conn: &Connection, place: Place, tasks: &[TaskRecord]) -> Result<(), String> {
    for (i, t) in tasks.iter().enumerate() {
        let f = t.fields()?;
        conn.execute(
            &format!(
                "INSERT INTO todo_tasks (group_id, goal_id, parent_id, title, note, link, plan_date, start_date, due_date,
                   done, done_at, collapsed, sort_order, created_at, updated_at,
                   task_type, repeat_rule, repeat_total, repeat_until, target, unit, period, done_before, from_note)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, coalesce(?14, {NOW}), coalesce(?15, ?14, {NOW}),
                   ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, (SELECT id FROM notes WHERE created_at = ?24))"
            ),
            params![
                place.group_id, place.goal_id, place.parent_id, f.title, f.note, f.link, f.plan_date, f.start_date, f.due_date,
                t.done, t.done_at, t.collapsed, i as i64 + 1, t.created_at, t.updated_at, f.task_type, f.repeat_rule,
                f.repeat_total, f.repeat_until, f.target, f.unit, f.period, f.done_before, t.from_note
            ],
        )
        .map_err(err)?;
        let id = conn.last_insert_rowid();
        let files = attachments::import_records(conn, &t.attachments, false)?;
        attachments::set(conn, Owner::Task, id, &files)?;
        for l in &t.logs {
            conn.execute(
                &format!("INSERT INTO todo_logs (task_id, day, amount, created_at) VALUES (?1, ?2, ?3, coalesce(?4, {NOW}))"),
                params![id, l.day, l.amount, l.created_at],
            )
            .map_err(err)?;
        }
        let child = Place { parent_id: Some(id), ..place };
        insert_tasks(conn, child, &t.children)?;
    }
    Ok(())
}

/// Replaces all groups, goals and tasks (as-is: done flags are not re-derived). Caller owns the transaction.
pub fn replace_all(conn: &Connection, rec: &TodoRecord) -> Result<usize, String> {
    validate_records(rec)?;
    conn.execute("DELETE FROM todo_groups", []).map_err(err)?; // goals + tasks cascade
    attachments::prune(conn)?;
    for (i, g) in rec.groups.iter().enumerate() {
        conn.execute(
            &format!(
                "INSERT INTO todo_groups (name, sort_order, created_at, updated_at, icon)
                 VALUES (?1, ?2, coalesce(?3, {NOW}), coalesce(?4, ?3, {NOW}), ?5)"
            ),
            params![g.name.trim(), i as i64 + 1, g.created_at, g.updated_at, common::clean_icon(g.icon.clone())?],
        )
        .map_err(err)?;
        let group_id = conn.last_insert_rowid();
        for (j, goal) in g.goals.iter().enumerate() {
            conn.execute(
                &format!(
                    "INSERT INTO todo_goals (group_id, name, status, start_date, end_date, note, review, sort_order, created_at, updated_at, icon)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, coalesce(?9, {NOW}), coalesce(?10, ?9, {NOW}), ?11)"
                ),
                params![
                    group_id, goal.name.trim(), goal.status.current(), common::clean(goal.start_date.clone()), common::clean(goal.end_date.clone()),
                    common::clean(goal.note.clone()), common::clean(goal.review.clone()), j as i64 + 1, goal.created_at, goal.updated_at,
                    common::clean_icon(goal.icon.clone())?
                ],
            )
            .map_err(err)?;
            let goal_id = conn.last_insert_rowid();
            let files = attachments::import_records(conn, &goal.attachments, false)?;
            attachments::set(conn, Owner::Goal, goal_id, &files)?;
            let place = Place { group_id, goal_id: Some(goal_id), parent_id: None };
            insert_tasks(conn, place, &goal.tasks)?;
        }
        insert_tasks(conn, Place { group_id, goal_id: None, parent_id: None }, &g.tasks)?;
    }
    Ok(rec.len())
}

pub(super) fn task_tree(conn: &Connection, all: &[Task]) -> Result<Vec<TaskRecord>, String> {
    let mut by_parent: HashMap<Option<i64>, Vec<&Task>> = HashMap::new();
    let mut logs: HashMap<i64, Vec<LogRecord>> = HashMap::new();
    let files = attachments::all_of(conn, Owner::Task)?;
    let mut atts: HashMap<i64, Vec<AttachmentRecord>> = HashMap::new();
    for t in all {
        by_parent.entry(t.parent_id).or_default().push(t);
        if let Some(fs) = files.get(&t.id) {
            atts.insert(t.id, attachments::records_of(fs, conn)?);
        }
        if t.task_type != TaskType::Normal {
            let mut st = conn
                .prepare("SELECT day, amount, created_at FROM todo_logs WHERE task_id = ?1 ORDER BY day, id")
                .map_err(err)?;
            let ls = st
                .query_map([t.id], |r| Ok(LogRecord { day: r.get(0)?, amount: r.get(1)?, created_at: r.get(2)? }))
                .map_err(err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(err)?;
            logs.insert(t.id, ls);
        }
    }
    // the note a task came from, by its createdAt
    let from: HashMap<i64, String> = {
        let mut st = conn.prepare("SELECT t.id, n.created_at FROM todo_tasks t JOIN notes n ON n.id = t.from_note").map_err(err)?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)?
    };
    type Atts = HashMap<i64, Vec<AttachmentRecord>>;
    fn build(parent: Option<i64>, by_parent: &HashMap<Option<i64>, Vec<&Task>>, logs: &HashMap<i64, Vec<LogRecord>>, atts: &Atts, from: &HashMap<i64, String>) -> Vec<TaskRecord> {
        by_parent
            .get(&parent)
            .map(|ts| {
                ts.iter()
                    .map(|t| TaskRecord {
                        title: t.title.clone(),
                        note: t.note.clone(),
                        link: t.link.clone(),
                        plan_date: t.plan_date.clone(),
                        start_date: t.start_date.clone(),
                        due_date: t.due_date.clone(),
                        done: t.done,
                        done_at: t.done_at.clone(),
                        collapsed: t.collapsed,
                        children: build(Some(t.id), by_parent, logs, atts, from),
                        created_at: Some(t.created_at.clone()),
                        updated_at: Some(t.updated_at.clone()),
                        task_type: t.task_type,
                        repeat_rule: t.repeat_rule.clone(),
                        repeat_total: t.repeat_total,
                        repeat_until: t.repeat_until.clone(),
                        target: t.target,
                        unit: t.unit.clone(),
                        period: t.period,
                        done_before: t.done_before,
                        logs: logs.get(&t.id).cloned().unwrap_or_default(),
                        attachments: atts.get(&t.id).cloned().unwrap_or_default(),
                        from_note: from.get(&t.id).cloned(),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
    Ok(build(None, &by_parent, &logs, &atts, &from))
}

pub fn export(conn: &Connection) -> Result<TodoRecord, String> {
    let all_goals = goals(conn)?;
    let goal_files = attachments::all_of(conn, Owner::Goal)?;
    let groups = groups(conn)?
        .into_iter()
        .map(|g| {
            let goals = all_goals
                .iter()
                .filter(|x| x.group_id == g.id)
                .map(|x| {
                    Ok(GoalRecord {
                        name: x.name.clone(),
                        icon: x.icon.clone(),
                        status: x.status,
                        start_date: x.start_date.clone(),
                        end_date: x.end_date.clone(),
                        note: x.note.clone(),
                        review: x.review.clone(),
                        tasks: task_tree(conn, &tasks(conn, None, Some(x.id))?)?,
                        created_at: Some(x.created_at.clone()),
                        updated_at: Some(x.updated_at.clone()),
                        attachments: attachments::records_of(goal_files.get(&x.id).map(Vec::as_slice).unwrap_or_default(), conn)?,
                    })
                })
                .collect::<Result<Vec<_>, String>>()?;
            Ok(GroupRecord {
                tasks: task_tree(conn, &tasks(conn, Some(g.id), None)?)?,
                name: g.name,
                icon: g.icon,
                goals,
                created_at: Some(g.created_at),
                updated_at: Some(g.updated_at),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(TodoRecord { groups })
}
