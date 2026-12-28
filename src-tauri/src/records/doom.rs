//! What a delete takes (`doomed`), and doing it (`delete`).

use super::*;
use crate::modules::{articles, bookmarks, custom, days, drawing, finance, jobs, lists, notes, packing, progress};
use crate::modules::common::err;
use crate::youzi::act::delete::One;
use std::collections::BTreeMap;

impl Kind {
    pub fn table(self) -> &'static str {
        use Kind::*;
        match self {
            Group => "todo_groups", Goal => "todo_goals", Task => "todo_tasks", Log => "todo_logs",
            Book => "books", Film => "films", Game => "games", Account => "fin_accounts", Fixed => "fin_fixed", Entry => "fin_entries",
            Status => "job_statuses", Job => "jobs", Course => "drawing_courses", Lesson => "drawing_lessons",
            Template => "packing_templates", TemplateItem => "packing_template_items", Trip => "trips", TripItem => "trip_items",
            Note => "notes", Article => "articles", Day => "days", Bookmark => "bookmarks", Custom => "custom_modules",
            Field => "list_fields", Item => "list_items", Plan => "progress_courses", Step => "progress_lessons", Category => "kinds",
        }
    }
}

// Fingerprint stored rows, including children and references that survive with a changed value.
fn snapshot(c: &Connection, raw: &mut Vec<Value>, query: &str, key: &dyn rusqlite::ToSql) -> Result<usize, String> {
    let mut s = c.prepare_cached(query).map_err(err)?;
    let n = s.column_count();
    let rows = s.query_map([key], |r| {
        use rusqlite::types::ValueRef;
        let mut row = Vec::with_capacity(n);
        for i in 0..n {
            row.push(match r.get_ref(i)? {
                ValueRef::Null => Value::Null,
                ValueRef::Integer(v) => json!(v),
                ValueRef::Real(v) => json!(v),
                ValueRef::Text(_) => Value::String(r.get(i)?),
                ValueRef::Blob(v) => json!(v),
            });
        }
        Ok(Value::Array(row))
    }).map_err(err)?;
    let start = raw.len();
    for row in rows {
        raw.push(row.map_err(err)?);
    }
    Ok(raw.len() - start)
}

// ---------- what a delete takes ----------

pub struct Doomed {
    pub items: Vec<One>,
    pub notes: Vec<String>,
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
        raw.push(json!([todo::task(c, t.id)?, logs, files]));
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
    let listed_folders: HashSet<i64> = items.iter().filter(|(k, _)| *k == Kind::Bookmark).map(|x| x.1).collect();
    let selected = items.iter().map(|x| x.1.to_string()).collect::<Vec<_>>().join(",");
    let mut effects: BTreeMap<String, usize> = BTreeMap::new();
    let mut notes = std::collections::BTreeSet::new();
    let mut ones = vec![];
    let mut logged = HashSet::new();
    'root: for (kind, id) in items {
        if kind == Kind::Bookmark {
            let mut up = bookmarks::get(c, id)?.parent_id;
            while let Some(parent) = up {
                if listed_folders.contains(&parent) { continue 'root; }
                up = bookmarks::get(c, parent)?.parent_id;
            }
        }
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
                    raw.push(json!(files));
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
                raw.push(json!([g, files]));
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
                if logged.insert(t.id) {
                    raw.push(json!([t, todo::logs(c, t.id)?]));
                    notes.insert("任务会留下，进度和完成状态会重新计算".to_string());
                }
                raw.push(json!(l));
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
            _ => {
                if kind == Kind::Article {
                    crate::youzi::act::writable_article(c, id, false)?;
                }
                if snapshot(c, &mut raw, &format!("SELECT * FROM {} WHERE id=?1", kind.table()), &id)? == 0 {
                    return Err(missing("找不到，先重新查询".into()));
                }
                let mut bits = vec![];
                let mut related = |table: &str, filter: &str, unit: &str, stays: bool| -> Result<(), String> {
                    let n = snapshot(c, &mut raw, &format!("SELECT * FROM {table} WHERE {filter} ORDER BY rowid"), &id)?;
                    if n > 0 {
                        if stays {
                            *effects.entry(unit.to_string()).or_default() += n;
                        } else {
                            bits.push(format!("{n} {unit}"));
                        }
                    }
                    Ok(())
                };
                use Kind::*;
                match kind {
                    Account => {
                        related("fin_balances", "account_id=?1", "条余额", false)?;
                        related("fin_holdings", "account_id=?1", "条持仓", false)?;
                    }
                    Entry => {
                        related("fin_entries", &format!("refund_of=?1 AND id NOT IN ({selected})"), "笔退款会留下，不再关联原来那笔", true)?;
                        related("fin_import_rows", "entry_id=?1", "条导入记录会留下，不再关联这笔收支", true)?;
                    }
                    Fixed => related("fin_entries", "fixed_id=?1", "笔已记收支会留下，不再关联固定收支", true)?,
                    Status => { snapshot(c, &mut raw, "SELECT * FROM job_steps WHERE status_id=?1 ORDER BY id", &id)?; }
                    Job => related("job_steps", "job_id=?1", "个投递步骤", false)?,
                    Course => related("drawing_lessons", "course_id=?1", "个课节", false)?,
                    Template => {
                        related("packing_template_items", "template_id=?1", "件物品", false)?;
                        related("trips", "template_id=?1", "次出行会留下，不再关联模板", true)?;
                    }
                    Trip => related("trip_items", "trip_id=?1", "件物品", false)?,
                    Note => {
                        related("attachments", "owner='note' AND record_id=?1", "个附件", false)?;
                        related("note_tags", "note_id=?1", "个标签关联", false)?;
                        related("note_refs", "note_id=?1", "条引用", false)?;
                        related("note_refs", &format!("ref_id=?1 AND note_id NOT IN ({selected})"), "条其他笔记里的引用会移除", true)?;
                        related("todo_tasks", "from_note=?1", "个任务会留下，不再关联原笔记", true)?;
                    }
                    Article => {
                        snapshot(c, &mut raw, "SELECT * FROM article_tags WHERE article_id=?1 ORDER BY tag", &id)?;
                        snapshot(c, &mut raw, "SELECT * FROM attachments WHERE owner='article' AND record_id=?1 ORDER BY id", &id)?;
                        notes.insert("文章只移到废纸篓".to_string());
                    }
                    Day => related("day_gifts", "day_id=?1", "条礼物记录", false)?,
                    Bookmark => {
                        if bookmarks::get(c, id)?.is_folder() {
                            let mut s = c.prepare("WITH RECURSIVE kids(id) AS (SELECT id FROM bookmarks WHERE parent_id=?1 UNION ALL SELECT b.id FROM bookmarks b JOIN kids ON b.parent_id=kids.id) SELECT id FROM kids ORDER BY id").map_err(err)?;
                            let mut folders = 0;
                            for row in s.query_map([id], |r| r.get(0)).map_err(err)? {
                                let child = bookmarks::get(c, row.map_err(err)?)?;
                                folders += usize::from(child.is_folder());
                                names.push(format!("「{}」", clip(&child.title, 100)));
                                raw.push(json!(child));
                            }
                            if folders > 0 { bits.push(format!("{folders} 个文件夹")); }
                            if names.len() > folders { bits.push(format!("{} 个网址", names.len() - folders)); }
                        }
                    }
                    Custom => {
                        related("list_fields", "module_id=?1", "个字段", false)?;
                        related("list_items", "module_id=?1", "条记录", false)?;
                        related("progress_courses", "module_id=?1", "门课程", false)?;
                        related("progress_lessons", "course_id IN (SELECT id FROM progress_courses WHERE module_id=?1)", "个进度条目", false)?;
                        related("kinds", "module='progress/' || ?1", "个类型", false)?;
                    }
                    Field => related("list_items", "module_id=(SELECT module_id FROM list_fields WHERE id=?1) AND EXISTS (SELECT 1 FROM json_each(list_items.data) WHERE key=CAST(?1 AS TEXT))", "条记录会留下，这个字段的值会一起删", true)?,
                    Plan => related("progress_lessons", "course_id=?1", "个进度条目", false)?,
                    Category => {
                        for (table, unit) in [
                            ("books", "本书的类型会变成空"), ("films", "部影视的类型会变成空"), ("games", "个游戏的类型会变成空"),
                            ("drawing_lessons", "个课节的类型会变成空"), ("packing_template_items", "件模板物品的类别会变成空"),
                            ("trip_items", "件出行物品的类别会变成空"), ("fin_entries", "笔收支的分类会变成空"),
                            ("fin_fixed", "笔固定收支的分类会变成空"), ("jobs", "条投递的渠道会变成空"), ("progress_lessons", "个进度条目的类型会变成空"),
                        ] {
                            related(table, "kind_id=?1", unit, true)?;
                        }
                        related("games", "platform_id=?1", "个游戏的平台会变成空", true)?;
                        related("fin_budgets", "kind_id=?1", "项预算也会一起删", true)?;
                    }
                    _ => {}
                }
                if bits.is_empty() { String::new() } else { format!("，连{}", bits.join("、")) }
            }
        };
        let title = title(c, kind, id)?;
        let along = with.strip_prefix("，连").map(|s| format!("连 {}", s.trim_start_matches("里面的 ").trim()));
        let shown = if kind == Kind::Log { format!("{title}{with}") } else { title.clone() };
        ones.push(One { kind: kind.key().into(), id, title: shown, why: None, along });
        lines.push(format!("- {}{}{title}{with}", kind.tag(id), kind.label()));
        if !names.is_empty() {
            lines.push(format!("  里面有：{}", joined(names, usize::MAX)));
        }
        roots.push((kind, id));
    }
    let first = roots.first().ok_or("没有要删的")?;
    let called = &ones[0].title;
    let mut notes: Vec<_> = notes.into_iter().collect();
    notes.extend(effects.into_iter().map(|(unit, n)| format!("{n} {unit}")));
    lines.extend(notes.iter().cloned());
    let what = if roots.len() == 1 { format!("删除{}{called}", first.0.label()) } else { format!("删除{called}等 {} 条", roots.len()) };
    Ok(Doomed { items: ones, notes, print: crate::youzi::pdf::sha256_hex(Value::Array(raw).to_string().as_bytes()), text: lines.join("\n"), roots, what })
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
            Kind::Account => finance::delete_account(c, *id),
            Kind::Fixed => finance::delete_fixed(c, *id),
            Kind::Entry => finance::delete_entry(c, *id),
            Kind::Status => jobs::delete_status(c, *id),
            Kind::Job => jobs::delete_job(c, *id),
            Kind::Course => drawing::delete_course(c, *id),
            Kind::Lesson => drawing::delete_lesson(c, *id),
            Kind::Template => packing::delete_template(c, *id),
            Kind::TemplateItem => packing::delete_item(c, packing::List::Template, *id),
            Kind::Trip => packing::delete_trip(c, *id),
            Kind::TripItem => packing::delete_item(c, packing::List::Trip, *id),
            Kind::Note => notes::delete(c, *id),
            Kind::Article => articles::trash(c, *id),
            Kind::Day => days::delete(c, *id),
            Kind::Bookmark => bookmarks::delete(c, &[*id]).map(|_| ()),
            Kind::Custom => custom::delete(c, *id),
            Kind::Field => lists::delete_field(c, *id),
            Kind::Item => lists::delete_item(c, *id),
            Kind::Plan => progress::delete_course(c, *id),
            Kind::Step => progress::delete_lesson(c, *id),
            Kind::Category => kinds::delete(c, *id),
        }?;
    }
    Ok(())
}

fn title(c: &Connection, kind: Kind, id: i64) -> Result<String, String> {
    use Kind::*;
    let field = match kind {
        Group | Goal | Task | Log | Book | Film | Game => return name(c, kind, id),
        Entry => {
            let e = finance::entry(c, id)?;
            let flow = if e.is_refund { "退款" } else if e.flow == finance::Flow::In { "收入" } else { "支出" };
            return Ok(format!("{} {flow} {} {}", e.day, data::money(e.amount, e.currency), clip(e.note.as_deref().unwrap_or_default(), 50)).trim_end().into());
        }
        Article | Lesson | Step => "title",
        Bookmark => "CASE WHEN kind='folder' THEN '文件夹「'||title||'」' ELSE title||' '||url END",
        Note => "content",
        Job => "company || coalesce(' '||position,'')",
        Day => "name || ' ' || date",
        Trip => "name || coalesce(' '||depart_on,'')",
        _ => "name",
    };
    let text: String = c.query_row(&format!("SELECT {field} FROM {} WHERE id=?1", kind.table()), [id], |r| r.get(0)).map_err(err)?;
    Ok(if text.trim().is_empty() { format!("{} {id}", kind.label()) } else { clip(&text.replace('\n', " "), 80) })
}

// Tags have no stable id. Their full path is the identity, including descendants.
pub fn tag_print(c: &Connection, articles: bool, items: &mut [One]) -> Result<String, String> {
    let t = if articles { &articles::TABLES } else { &notes::TABLES };
    let mut raw = vec![];
    for one in items {
        let tag = &one.title;
        let under = "tag=?1 OR substr(tag,1,length(?1)+1)=?1||'/'";
        let filter = format!("id IN (SELECT {} FROM {} WHERE {under})", t.fk, t.tags);
        if articles && c.query_row(&format!("SELECT EXISTS(SELECT 1 FROM articles WHERE {filter} AND (sealed IS NOT NULL OR trashed_at IS NOT NULL))"), [tag], |r| r.get::<_, bool>(0)).map_err(err)? {
            return Err("标签涉及加密或废纸篓里的文章，不能删除".into());
        }
        let n = snapshot(c, &mut raw, &format!("SELECT * FROM {} WHERE {filter} ORDER BY id", t.items), tag)?;
        if n == 0 { return Err(format!("找不到标签「#{tag}」")); }
        snapshot(c, &mut raw, &format!("SELECT * FROM {} WHERE {under} ORDER BY tag", t.meta), tag)?;
        let unit = if articles { "篇文章" } else { "条笔记" };
        one.along = Some(format!("从 {n} {unit}去掉标签和子标签"));
    }
    Ok(crate::youzi::pdf::sha256_hex(Value::Array(raw).to_string().as_bytes()))
}

pub fn restored(c: &Connection, one: &One) -> bool {
    if let Some(k) = Kind::parse(&one.kind) {
        let live = if k == Kind::Article { " AND trashed_at IS NULL" } else { "" };
        c.query_row(&format!("SELECT 1 FROM {} WHERE id=?1{live}", k.table()), [one.id], |_| Ok(())).is_ok()
            // (its id may have gone to a newer record)
            && (k == Kind::Article || doomed(c, &[(k, one.id)]).is_ok_and(|d| d.items.first().is_some_and(|x| x.title == one.title)))
    } else {
        let t = if one.kind == "article_tag" { &articles::TABLES } else { &notes::TABLES };
        c.query_row(&format!("SELECT 1 FROM {} WHERE tag=?1 OR substr(tag,1,length(?1)+1)=?1||'/'", t.tags), [&one.title], |_| Ok(())).is_ok()
    }
}
