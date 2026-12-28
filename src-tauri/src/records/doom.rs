//! What a delete takes (`doomed`), and doing it (`delete`).

use super::*;

// ---------- what a delete takes ----------

pub struct Doomed {
    /// What is deleted itself; the rest goes along (an item inside another of them isn't listed twice).
    pub roots: Vec<(Kind, i64)>,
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
            _ => return Err(format!("{}还不能删", kind.label())),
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
            _ => Err(format!("{}还不能删", kind.label())),
        }?;
    }
    Ok(())
}
