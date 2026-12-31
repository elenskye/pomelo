//! The page a question was asked on (小窗).

use super::*;

// The page says where it is and which records are open / picked (ids only); Rust fetches the content
// under the same rules: 芝麻开门 (and unknown pages) never; a hidden module, or one this cloud model may
// not get, only says where. Stored as a run_queries row (call_id "page", position -1) with the run.

pub const PAGE_CALL: &str = "page";
pub(super) const MAX_PICKED: usize = 20;
/// An article's text as one record goes up to this many characters (the rest: pomelo_articles read).
pub(super) const ARTICLE_CHARS: usize = 20_000;
/// A task's records given with it, the last ones.
const TASK_LOGS: usize = 10;

/// A locked article or one in the trash as a page may say it: its title only.
pub(super) fn shut_article(conn: &Connection, r: &PageRef) -> Option<String> {
    if r.kind != "article" {
        return None;
    }
    let s = articles::list(conn, &articles::Filter { view: Some("any".into()), id: Some(r.id), ..Default::default() }).ok()?.pop()?;
    let why = if s.locked { "加密了" } else if s.trashed { "在废纸篓里" } else { return None };
    Some(format!("《{}》（{why}，内容柚子看不到）", article_title(&s.title)))
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageRef {
    pub kind: String,
    pub id: i64,
}

/// What a page tells the 小窗 (ids only).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageContext {
    /// Route id: a module, "home" or "settings".
    pub module: String,
    /// The view inside it (收支, 统计…).
    #[serde(default)]
    pub page: Option<String>,
    /// Filters as shown (2026 年 9 月 · 餐饮).
    #[serde(default)]
    pub filter: Option<String>,
    /// The record whose editor is open.
    #[serde(default)]
    pub record: Option<PageRef>,
    /// Records picked in 多选.
    #[serde(default)]
    pub selected: Vec<PageRef>,
}

pub(super) fn short(s: &Option<String>, n: usize) -> Option<String> {
    s.as_deref().map(|x| clip(x, n)).filter(|x| !x.is_empty())
}

/// Which module a record kind lives in.
pub(super) fn kind_module(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "task" | "goal" | "group" => "todo",
        "book" => "books",
        "film" => "films",
        "game" => "games",
        "course" | "lesson" => "drawing",
        "trip" | "template" => "packing",
        "day" => "days",
        "bookmark" => "bookmarks",
        "entry" | "account" | "fixed" => "finance",
        "job" => "jobs",
        "note" => "notes",
        "article" => "articles",
        _ => return None,
    })
}

pub(crate) fn kind_label(kind: &str) -> &'static str {
    match kind {
        "task" => "任务",
        "goal" => "目标",
        "group" => "分组",
        "book" => "书",
        "film" => "影视",
        "game" => "游戏",
        "course" => "课程",
        "lesson" => "课节",
        "trip" => "出行",
        "template" => "模板",
        "entry" => "收支",
        "account" => "账户",
        "fixed" => "固定支出",
        "job" => "投递",
        "note" => "笔记",
        "article" => "文章",
        "day" => "日子",
        "bookmark" => "网址",
        "list_item" => "条目",
        "progress_course" => "一项进度",
        "progress_lesson" => "一节",
        _ => "记录",
    }
}

/// A made module's record in full (五花八门 条目, 循序渐进 一项 / 一节); None for other kinds.
pub(super) fn made_record(conn: &Connection, today: &str, r: &PageRef) -> Option<Result<(String, String, Rec), String>> {
    let item = || -> Result<(String, String, Rec), String> {
        let it = lists::item(conn, r.id)?;
        let m = custom::get(conn, it.module_id)?;
        let fs = lists::fields(conn, it.module_id)?;
        let mut lines = vec![format!("清单：{}", m.name), format!("名称：{}", it.name)];
        lines.extend(fs.iter().filter_map(|f| it.values.get(&f.id.to_string()).map(|v| format!("{}：{}", f.name, lists::value_text(f, v)))));
        Ok((it.name.clone(), lines.join("\n"), rec(&m.key, "list_item", it.id, &it.name)))
    };
    let course = || -> Result<(String, String, Rec), String> {
        let c = progress::course(conn, r.id)?;
        let m = custom::get(conn, c.module_id)?;
        let ls = progress::lessons(conn, c.id)?;
        let lw = &m.lesson_word;
        let list = ls.iter().map(|l| format!("{}（{}）", plesson_title(l), lesson_status(l.status))).collect::<Vec<_>>().join("、");
        let mut lines = vec![format!("{}：{}", m.name, c.name), format!("进度：完成 {} / {} {lw}，{}", c.done, c.total, pace_words(&progress::pace(&ls, today), lw, "完成"))];
        lines.extend(progress::next(&ls).map(|l| format!("下一{lw}：{}", plesson_title(l))));
        lines.extend(c.note.as_ref().map(|n| format!("备注：{n}")));
        lines.extend((!list.is_empty()).then(|| format!("全部：{list}")));
        Ok((c.name.clone(), lines.join("\n"), rec(&m.key, "progress_course", c.id, &c.name)))
    };
    let lesson = || -> Result<(String, String, Rec), String> {
        let l = progress::lesson(conn, r.id)?;
        let c = progress::course(conn, l.course_id)?;
        let m = custom::get(conn, c.module_id)?;
        let title = plesson_title(&l);
        let mut lines = vec![format!("{} · {}：{title}", m.name, c.name), format!("状态：{}", lesson_status(l.status))];
        lines.extend(l.finished_month.as_ref().filter(|_| l.status == Mark::Done).map(|mo| format!("完成时间：{mo}")));
        lines.extend(l.note.as_ref().map(|n| format!("备注：{n}")));
        Ok((title.clone(), lines.join("\n"), Rec { parent: Some(c.id), ..rec(&m.key, "progress_lesson", l.id, &title) }))
    };
    match r.kind.as_str() {
        "list_item" => Some(item()),
        "progress_course" => Some(course()),
        "progress_lesson" => Some(lesson()),
        _ => None,
    }
}

/// One record in full: (title, text, record).
pub(crate) fn record_text(conn: &Connection, today: &str, r: &PageRef) -> Result<(String, String, Rec), String> {
    if let Some(x) = made_record(conn, today, r) {
        return x;
    }
    let module = kind_module(&r.kind).ok_or("不认识这种记录")?;
    let line = |k: &str, v: Option<String>| v.filter(|v| !v.trim().is_empty()).map(|v| format!("{k}：{v}"));
    let (title, lines, mut rc): (String, Vec<Option<String>>, Rec) = match r.kind.as_str() {
        "task" => {
            let t = todo::task_view(conn, r.id)?;
            let group = todo::group(conn, t.group_id)?.name;
            let goal = t.goal_id.and_then(|g| todo::goal(conn, g).ok()).map(|g| g.name);
            let parent = t.parent_id.and_then(|p| todo::task(conn, p).ok()).map(|p| plain(&p.title));
            let kind = match t.task_type {
                todo::TaskType::Normal => "普通".to_string(),
                todo::TaskType::Repeat => format!("重复（{}，已做 {} 次）", rule_text(t.repeat_rule.as_deref().unwrap_or("")), t.count),
                todo::TaskType::Checkin => format!("打卡（{}，连续 {} 天）", rule_text(t.repeat_rule.as_deref().unwrap_or("")), t.streak),
                todo::TaskType::Progress => format!("进度条（{} / {}{}）", t.count, t.target.unwrap_or(0), t.unit.as_deref().map(|u| format!(" {u}")).unwrap_or_default()),
            };
            let subs: Vec<String> = todo::tasks(conn, Some(t.group_id), t.goal_id)?.into_iter().filter(|x| x.parent_id == Some(t.id)).map(|x| format!("{}{}", plain(&x.title), if x.done { "（已完成）" } else { "" })).collect();
            // (their ids: what a record's day is changed by)
            let logs = todo::logs(conn, t.id)?;
            let mut logged: Vec<String> = logs.iter().take(TASK_LOGS).map(|l| format!("{}{}{}", tag("log", l.id), l.day, if t.task_type == todo::TaskType::Progress { format!(" +{}", l.amount) } else { String::new() })).collect();
            if logs.len() > TASK_LOGS {
                logged.push(format!("……一共 {} 条", logs.len()));
            }
            let title = plain(&t.title);
            (
                title.clone(),
                vec![
                    line("任务", Some(title.clone())),
                    line("在", Some([Some(group), goal, parent].into_iter().flatten().collect::<Vec<_>>().join(" / "))),
                    line("类型", Some(kind)),
                    line("时间", match (&t.start_date, &t.due_date) {
                        (Some(s), Some(d)) => Some(format!("{s} 至 {d}")),
                        (None, Some(d)) => Some(format!("截止 {d}")),
                        _ => None,
                    }),
                    line("状态", Some(if t.done { format!("已完成{}", t.done_at.as_deref().map(|d| format!("（{}）", local_day(conn, d))).unwrap_or_default()) } else { "没完成".into() })),
                    line("内容", t.note.as_deref().map(plain)),
                    line("链接", t.link.clone()),
                    line("来自笔记", t.from_note.and_then(|n| notes::get(conn, n).ok()).map(|n| notes::excerpt(&n.content))),
                    line("子任务", (!subs.is_empty()).then(|| subs.join("、"))),
                    line("记录", Some(logged.join("、"))),
                ],
                Rec { parent: Some(t.goal_id.map_or(t.group_id, |g| -g)), day: t.due_date.clone(), ..rec(module, "task", t.id, &title) },
            )
        }
        "goal" => {
            let g = todo::goal(conn, r.id)?;
            let tasks: Vec<String> = todo::tasks(conn, None, Some(g.id))?.into_iter().filter(|x| x.parent_id.is_none()).map(|x| format!("{}{}", plain(&x.title), if x.done { "（已完成）" } else { "" })).collect();
            (
                g.name.clone(),
                vec![
                    line("目标", Some(g.name.clone())),
                    line("分组", todo::group(conn, g.group_id).ok().map(|x| x.name)),
                    line("状态", Some(match g.status { todo::GoalStatus::Active => "进行中", todo::GoalStatus::Done => "已完成", _ => "暂停" }.to_string())),
                    line("时间", match (&g.start_date, &g.end_date) {
                        (Some(s), Some(e)) => Some(format!("{s} 至 {e}")),
                        (None, Some(e)) => Some(format!("到 {e}")),
                        (Some(s), None) => Some(format!("从 {s}")),
                        _ => None,
                    }),
                    line("进度", Some(format!("{} / {}", g.done, g.total))),
                    line("备注", g.note.clone()),
                    line("复盘", g.review.clone()),
                    line("任务", (!tasks.is_empty()).then(|| tasks.join("、"))),
                ],
                Rec { parent: Some(g.group_id), ..rec(module, "goal", g.id, &g.name) },
            )
        }
        "group" => {
            let g = todo::group(conn, r.id)?;
            (g.name.clone(), vec![line("分组", Some(g.name.clone())), line("没完成的任务", Some(format!("{} 件", g.open)))], rec(module, "group", g.id, &g.name))
        }
        "book" | "film" => {
            let (w, kind) = if r.kind == "book" {
                let names = kinds::name_map(conn, "books")?;
                let b = books::get(conn, r.id)?;
                (Work { id: b.id, kind: b.kind_id.and_then(|k| names.get(&k).cloned()).unwrap_or_else(|| "未分类".into()), title: b.title, by: b.author, country: b.country, status: b.status, rating: b.rating, year: b.finished_year, note: b.note, rereads: b.rereads }, "book")
            } else {
                let names = kinds::name_map(conn, "films")?;
                let f = films::get(conn, r.id)?;
                (Work { id: f.id, kind: f.kind_id.and_then(|k| names.get(&k).cloned()).unwrap_or_else(|| "未分类".into()), title: f.title, by: f.director, country: f.country, status: f.status, rating: f.rating, year: f.finished_year, note: f.note, rereads: f.rereads }, "film")
            };
            let (verb, by) = if kind == "book" { ("读", "作者") } else { ("看", "导演") };
            let text = work_line(&w, verb, by).trim_start_matches("- ").to_string();
            (w.title.clone(), vec![Some(text), line("备注（全文）", w.note.clone())], rec(module, kind, w.id, &w.title))
        }
        "game" => {
            let names = kinds::name_map(conn, games::KEY)?;
            let platforms = kinds::name_map(conn, games::PLATFORMS)?;
            let g = games::get(conn, r.id)?;
            let w = Work { id: g.id, kind: g.kind_id.and_then(|k| names.get(&k).cloned()).unwrap_or_else(|| "未分类".into()), title: g.title, by: g.platform_id.and_then(|p| platforms.get(&p).cloned()), country: g.country, status: g.status, rating: g.rating, year: g.finished_year, note: g.note, rereads: g.replays };
            let text = work_line(&w, "玩", "平台").trim_start_matches("- ").to_string();
            (w.title.clone(), vec![Some(text), line("备注（全文）", w.note.clone())], rec(module, "game", w.id, &w.title))
        }
        "course" => {
            let c = drawing::course(conn, r.id)?;
            let lessons = drawing::lessons(conn, c.id)?;
            let next = lessons.iter().find(|l| l.status == Mark::Doing).or_else(|| lessons.iter().find(|l| l.status != Mark::Done));
            (
                c.name.clone(),
                vec![
                    line("课程", Some(c.name.clone())),
                    line("进度", Some(format!("完成 {} / {} 节，{}", c.done, c.total, pace_text(&drawing::pace(&lessons, today))))),
                    line("下一节", next.map(lesson_title)),
                    line("备注", c.note.clone()),
                ],
                rec(module, "course", c.id, &c.name),
            )
        }
        "lesson" => {
            let l = drawing::lesson(conn, r.id)?;
            let c = drawing::course(conn, l.course_id)?;
            let names = kinds::name_map(conn, "drawing")?;
            let title = lesson_title(&l);
            (
                title.clone(),
                vec![
                    line("课节", Some(title.clone())),
                    line("课程", Some(c.name)),
                    line("类型", l.kind_id.and_then(|k| names.get(&k).cloned())),
                    line("状态", Some(lesson_status(l.status).into())),
                    line("完成时间", l.finished_month.clone()),
                    line("备注", l.note.clone()),
                ],
                Rec { parent: Some(l.course_id), ..rec(module, "lesson", l.id, &title) },
            )
        }
        "trip" | "template" => {
            let names = kinds::name_map(conn, "packing")?;
            if r.kind == "trip" {
                let t = packing::trip(conn, r.id)?;
                let items = items_by_kind(&packing::items(conn, packing::List::Trip, t.id)?, &names).into_iter().map(|x| x.text).collect::<Vec<_>>().join("\n");
                (
                    t.name.clone(),
                    vec![line("出行", Some(t.name.clone())), line("出发", t.depart_on.clone()), line("模板", t.template_name.clone()), line("进度", Some(format!("{} 件，已装好 {} 件（✓ 是装好的）", t.total, t.packed))), line("备注", t.note.clone()), line("清单", Some(format!("\n{items}")))],
                    rec(module, "trip", t.id, &t.name),
                )
            } else {
                let t = packing::template(conn, r.id)?;
                let items = items_by_kind(&packing::items(conn, packing::List::Template, t.id)?, &names).into_iter().map(|x| x.text).collect::<Vec<_>>().join("\n");
                (t.name.clone(), vec![line("模板", Some(t.name.clone())), line("备注", t.note.clone()), line("物品", Some(format!("\n{items}")))], rec(module, "template", t.id, &t.name))
            }
        }
        "entry" => {
            let e = finance::entry(conn, r.id)?;
            let kinds = kinds::name_map(conn, if e.flow == Flow::Out { finance::OUT_KINDS } else { finance::IN_KINDS })?;
            let kind = e.kind_id.and_then(|k| kinds.get(&k).cloned()).unwrap_or_else(|| "未分类".into());
            let title = e.note.clone().unwrap_or_else(|| kind.clone());
            (
                title.clone(),
                vec![
                    line(flow_text(e.flow), Some(money(e.signed_amount(), e.currency))),
                    line("日期", Some(match &e.end_day { Some(end) => format!("{} 至 {end}（记小额）", e.day), None => e.day.clone() })),
                    line("分类", Some(kind)),
                    line("备注", e.note.clone()),
                    e.fixed_id.map(|_| "由固定支出自动记的".to_string()),
                ],
                Rec { day: Some(e.day.clone()), ..rec(module, "entry", e.id, &title) },
            )
        }
        "account" => {
            let a = finance::account(conn, r.id)?;
            let recent: Vec<String> = finance::assets(conn)?.balances.into_iter().filter(|b| b.account_id == a.id).rev().take(6).map(|b| format!("{} {}", b.day, money(b.amount, a.currency))).collect();
            (
                a.name.clone(),
                vec![
                    line("账户", Some(a.name.clone())),
                    line("类型", Some(format!("{} · {}{}", account_kind(a.kind), currency_name(a.currency), if a.closed { " · 已停用" } else { "" }))),
                    line("最近的余额", (!recent.is_empty()).then(|| recent.join("、"))),
                    line("备注", a.note.clone()),
                ],
                rec(module, "account", a.id, &a.name),
            )
        }
        "fixed" => {
            let f = finance::fixed(conn, r.id)?;
            (f.name.clone(), vec![line("固定支出", Some(f.name.clone())), line(flow_text(f.flow), Some(money(f.amount, f.currency))), line("周期", Some(f.rule.clone())), line("下次", Some(f.next_day.clone())), line("状态", Some(if f.stopped { "已停用" } else { "在用" }.into())), line("备注", f.note.clone())], rec(module, "fixed", f.id, &f.name))
        }
        "job" => {
            let j = jobs::job(conn, r.id, today)?;
            let sts = jobs::statuses(conn)?;
            let name = |id: i64| sts.iter().find(|s| s.id == id).map_or("?".to_string(), |s| s.name.clone());
            let channels = kinds::name_map(conn, jobs::CHANNELS)?;
            let timeline = j.steps.iter().map(|s| format!("{} {}", name(s.status_id), if s.done { s.done_on.clone().unwrap_or_else(|| "✓".into()) } else { "—".into() })).collect::<Vec<_>>().join(" → ");
            let title = job_title(&j);
            (
                title.clone(),
                vec![
                    line("投递", Some(title.clone())),
                    line("地点", j.location.clone()),
                    line("渠道", j.kind_id.and_then(|k| channels.get(&k).cloned())),
                    line("现在", Some(j.status_id.map(name).unwrap_or_else(|| "想投".into()))),
                    line("投递日期", j.applied_on.clone()),
                    line("跟进", j.waiting_days.map(|w| format!("等了 {w} 天{}{}", if j.follow_up { "，该跟进了（满 14 天）" } else { "" }, j.followed_on.as_deref().map(|d| format!("；{d} 跟进过")).unwrap_or_default()))),
                    line("时间线", (!timeline.is_empty()).then_some(timeline)),
                    line("JD", j.link.clone()),
                    line("简历", j.resume.clone()),
                    line("备注", j.note.clone()),
                ],
                rec(module, "job", j.id, &title),
            )
        }
        "note" => {
            let n = notes::get(conn, r.id)?;
            let title = notes::excerpt(&n.content);
            (title.clone(), vec![line("记于", Some(local_minute(conn, &n.created_at))), line("正文", Some(format!("\n{}", n.content.trim())))], rec(module, "note", n.id, &title))
        }
        "article" => {
            // never a locked one or the trash (the page says only its title: `shut_article`)
            let Some((s, text)) = readable_articles(conn, &articles::Filter { view: Some("any".into()), id: Some(r.id), ..Default::default() })?.pop() else {
                return Err("这篇读不到（加密的、废纸篓里的柚子不看，也可能已经删了）".into());
            };
            let title = article_title(&s.title);
            let tags = (!s.tags.is_empty()).then(|| s.tags.iter().map(|t| format!("#{t}")).collect::<Vec<_>>().join(" "));
            let n = text.chars().count();
            let body = if n > ARTICLE_CHARS { format!("{}……（后面略，共 {n} 字；全文用 pomelo_articles 的 read 分段读）", text.trim_start().chars().take(ARTICLE_CHARS).collect::<String>()) } else { text.trim().to_string() };
            (
                title.clone(),
                vec![
                    line("文章", Some(format!("《{title}》（编号 {}）", s.id))),
                    line("标签", tags),
                    line("写于", Some(local_minute(conn, &s.created_at))),
                    line("改于", Some(local_minute(conn, &s.updated_at))),
                    s.pinned.then(|| "置顶".to_string()),
                    s.archived.then(|| "已归档".to_string()),
                    line("正文（Markdown）", Some(format!("\n{body}"))),
                ],
                rec(module, "article", s.id, &title),
            )
        }
        "day" => {
            let d = days::get(conn, today, r.id)?;
            (d.name.clone(), vec![line("日子", Some(d.name.clone())), Some(join_bits(day_bits(&d)))], rec(module, "day", d.id, &d.name))
        }
        "bookmark" => {
            let all = bookmarks::list(conn)?;
            let (b, path) = bookmarks::in_order(&all).into_iter().find(|(b, _)| b.id == r.id).ok_or("找不到这一条，可能已经被删除了")?;
            let folder = (!path.is_empty()).then(|| path.join(" / "));
            let lines = if b.is_folder() {
                vec![line("文件夹", Some(b.title.clone())), line("在", folder), line("里面", Some(format!("{} 条", all.iter().filter(|x| x.parent_id == Some(b.id)).count())))]
            } else {
                vec![line("名称", Some(b.title.clone())), line("网址", Some(b.url.clone())), line("在", folder), b.on_home.then(|| "放在首页".to_string())]
            };
            (b.title.clone(), lines, rec(module, "bookmark", b.id, &b.title))
        }
        _ => return Err("不认识这种记录".into()),
    };
    rc.title = title.clone();
    Ok((title, lines.into_iter().flatten().collect::<Vec<_>>().join("\n"), rc))
}

/// What a question sends about its page; None = nothing at all (芝麻开门, 柚子, unknown pages).
/// Which part of 钱来钱往 a page shows: 资产, or 报表 on its 资产 tab → "assets"; else 收支.
pub(super) fn finance_page_part(ctx: &PageContext) -> &'static str {
    let page = ctx.page.as_deref().unwrap_or("");
    if page == "资产" || (page == "报表" && ctx.filter.as_deref().is_some_and(|f| f.starts_with("资产"))) { "assets" } else { "entries" }
}

pub fn page_query(conn: &Connection, access: &Access, today: &str, ctx: &PageContext) -> Option<Query> {
    if let Some(m) = custom::by_key(conn, &ctx.module) {
        return Some(made_page(conn, access, today, ctx, &m));
    }
    let (m, label) = match ctx.module.as_str() {
        "home" => (None, "首页"),
        "settings" => (None, "设置"),
        key => {
            let m = module(key)?;
            (Some(m), m.label)
        },
    };
    let place = match short(&ctx.page, 20) {
        Some(p) => format!("{label} · {p}"),
        None => label.to_string(),
    };
    let key = m.map(|m| cloud_key(m.key, finance_page_part(ctx)));
    let only_where = |why: &str| Query { module: key.map(str::to_string), label: format!("{place}{why}"), state: "ok".into(), result: format!("页面：{place}"), records: vec![] };
    let Some(m) = m else { return Some(only_where("")) };
    match access.check(m) {
        Err(Blocked::Hidden) => return Some(Query { state: "blocked".into(), ..only_where("（隐藏的模块，只带了在哪一页）") }),
        Err(Blocked::Cloud) => return Some(Query { state: "blocked".into(), ..only_where("（不发给云端，只带了在哪一页）") }),
        Ok(()) if access.cloud && !access.allows(key.unwrap_or(m.key)) => return Some(Query { state: "blocked".into(), ..only_where("（不发给云端，只带了在哪一页）") }),
        Ok(()) => {}
    }
    let mut lines = vec![format!("页面：{place}")];
    let filter = short(&ctx.filter, 60);
    if let Some(f) = &filter {
        lines.push(format!("筛选：{f}"));
    }
    let mut records = vec![];
    let mut title_line = None;
    let mine = |r: &&PageRef| kind_module(&r.kind) == Some(m.key);
    if let Some(r) = ctx.record.as_ref().filter(mine) {
        match record_text(conn, today, r) {
            Ok((title, text, rc)) => {
                title_line = Some(format!("{}：{title}", kind_label(&r.kind)));
                lines.push(format!("打开的{}：\n{text}", kind_label(&r.kind)));
                records.push(rc);
            }
            Err(_) => {
                if let Some(t) = shut_article(conn, r) {
                    title_line = Some(format!("{}：{t}", kind_label(&r.kind)));
                    lines.push(format!("打开的{}：{t}", kind_label(&r.kind)));
                }
            }
        }
    }
    let picked: Vec<&PageRef> = ctx.selected.iter().filter(mine).take(MAX_PICKED).collect();
    if !picked.is_empty() {
        let parts: Vec<String> = picked
            .iter()
            .filter_map(|r| match record_text(conn, today, r) {
                Ok((_, text, rc)) => {
                    records.push(rc);
                    // several articles: each one's start (one opened goes whole)
                    let text = if r.kind == "article" { clip(&text, 3000) } else { text };
                    Some(format!("- {}", text.replace('\n', "；")))
                }
                Err(_) => shut_article(conn, r).map(|t| format!("- {t}")),
            })
            .collect();
        if title_line.is_none() {
            title_line = Some(format!("{label} · 选中的 {} 条", parts.len()));
        }
        lines.push(format!("选中的 {} 条{}：\n{}", parts.len(), kind_label(&picked[0].kind), parts.join("\n")));
    }
    let label = title_line.unwrap_or_else(|| [Some(place.clone()), filter].into_iter().flatten().collect::<Vec<_>>().join(" · "));
    Some(Query { module: Some(m.key.into()), label, state: "ok".into(), result: lines.join("\n"), records })
}

/// page_query for a made module: its records are this module's 条目 / 一项 / 一节.
pub(super) fn made_page(conn: &Connection, access: &Access, today: &str, ctx: &PageContext, m: &custom::Custom) -> Query {
    let place = match short(&ctx.page, 20) {
        Some(p) => format!("{} · {p}", m.name),
        None => m.name.clone(),
    };
    let only_where = |why: &str| Query { module: Some(m.key.clone()), label: format!("{place}{why}"), state: "blocked".into(), result: format!("页面：{place}"), records: vec![] };
    match access.check_made(&m.key) {
        Err(Blocked::Hidden) => return only_where("（隐藏的模块，只带了在哪一页）"),
        Err(Blocked::Cloud) => return only_where("（不发给云端，只带了在哪一页）"),
        Ok(()) => {}
    }
    let mut lines = vec![format!("页面：{place}（{}）", m.template.label())];
    let filter = short(&ctx.filter, 60);
    if let Some(f) = &filter {
        lines.push(format!("筛选：{f}"));
    }
    let read = |r: &PageRef| made_record(conn, today, r).and_then(Result::ok).filter(|(_, _, rc)| rc.module == m.key);
    let mut records = vec![];
    let mut title_line = None;
    if let Some((title, text, rc)) = ctx.record.as_ref().and_then(read) {
        title_line = Some(format!("{}：{title}", m.name));
        lines.push(format!("打开的{}：\n{text}", kind_label(&rc.kind)));
        records.push(rc);
    }
    let picked: Vec<(String, String, Rec)> = ctx.selected.iter().take(MAX_PICKED).filter_map(read).collect();
    if !picked.is_empty() {
        title_line.get_or_insert(format!("{} · 选中的 {} 条", m.name, picked.len()));
        lines.push(format!("选中的 {} 条：\n{}", picked.len(), picked.iter().map(|(_, t, _)| format!("- {}", t.replace('\n', "；"))).collect::<Vec<_>>().join("\n")));
        records.extend(picked.into_iter().map(|x| x.2));
    }
    let label = title_line.unwrap_or_else(|| [Some(place.clone()), filter].into_iter().flatten().collect::<Vec<_>>().join(" · "));
    Query { module: Some(m.key.clone()), label, state: "ok".into(), result: lines.join("\n"), records }
}

/// The page part of a question as sent: everything when `full`, else only where it was.
pub fn page_block(q: &Query, full: bool) -> String {
    let text = match (full, &q.module) {
        (true, _) => q.result.clone(),
        (false, Some(_)) => format!("{}（这一页的内容这次不能给你，只说在哪一页；别替 Elen 查这个模块）", q.result.lines().next().unwrap_or("")),
        (false, None) => q.result.lines().next().unwrap_or("").to_string(),
    };
    format!("【我正在看的页面】\n{text}")
}
