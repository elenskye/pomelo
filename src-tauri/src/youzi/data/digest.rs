//! 今日简报 and 年度总结 (brief.rs, yearly.rs): what they read.

use super::*;

/// A part of what a brief / summary reads.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub title: String,
    pub text: String,
}

/// Modules among `keys` this model may not read: hidden ones quietly, cloud-refused ones named (shown
/// as 没看). Returns (readable, left out).
pub(super) fn readable(access: &Access, keys: &[&str]) -> (Vec<&'static Module>, Vec<&'static str>) {
    let (mut ok, mut left) = (vec![], vec![]);
    for m in keys.iter().filter_map(|k| module(k)) {
        match access.check(m) {
            Ok(()) => ok.push(m),
            Err(Blocked::Cloud) => left.push(m.label),
            Err(Blocked::Hidden) => {}
        }
    }
    (ok, left)
}

/// 今日简报: 今天的待办、快到期的和过期的; 今天该提醒的日子 (a lead day or the day); 该跟进的投递、在笔试
/// 面试的; 最近两周的笔记; 最近两周改过的文章 (2.1: titles and openings; none locked or in the 废纸篓) (no part for 日子 /
/// 笔记 / 文章 when there are none). Each part within `budget` tokens. Also the modules left out (not sent to this cloud model).
pub fn brief_parts(conn: &Connection, access: &Access, today: &str, budget: i64) -> Result<(Vec<Part>, Vec<&'static str>), String> {
    let (ok, left) = readable(access, &["todo", "days", "jobs", "notes", "articles"]);
    let ask = |tool: &str, args: Value| run(conn, access, tool, &args.to_string(), today, budget).text;
    let mut parts = vec![];
    for m in ok {
        let text = match m.key {
            "todo" => {
                let soon_until = common::add_days(today, 3);
                let soon: Vec<String> = todo::open_tasks(conn, today)?
                    .iter()
                    .filter(|p| p.task.due_date.as_deref().is_some_and(|d| d > today && d <= soon_until.as_str()))
                    .map(|p| task_line(p, today))
                    .collect();
                let soon = if soon.is_empty() { "接下来 3 天没有快到期的。".into() } else { format!("接下来 3 天到期的：\n{}", soon.join("\n")) };
                format!("{}\n\n{soon}", ask(m.tool, json!({ "view": "today" })))
            }
            "jobs" => {
                let statuses = jobs::statuses(conn)?;
                let active: Vec<String> = jobs::jobs(conn, today)?
                    .iter()
                    .filter(|j| j.stage == Stage::Active)
                    .map(|j| {
                        let status = statuses.iter().find(|s| Some(s.id) == j.status_id).map_or("进行中", |s| s.name.as_str());
                        let since = j.steps.iter().rev().find(|s| s.done).and_then(|s| s.done_on.clone()).map(|d| format!("，{d} 起")).unwrap_or_default();
                        format!("- {}：{status}{since}", job_title(j))
                    })
                    .collect();
                let active = if active.is_empty() { "现在没有在笔试、面试的。".into() } else { format!("正在笔试、面试这一步的：\n{}", active.join("\n")) };
                format!("{}\n\n{active}", ask(m.tool, json!({ "view": "follow_up" })))
            }
            "days" => {
                let due: Vec<String> = days::list(conn, today)?.iter().filter(|d| d.today).map(|d| day_row(d).text).collect();
                if due.is_empty() {
                    continue;
                }
                format!("今天 {today}，到了提前提醒的那天或者就是今天的日子：\n{}", due.join("\n"))
            }
            "notes" => {
                // none in two weeks: nothing to say about them
                let from = common::add_days(today, -13);
                let list = notes::list(conn, &notes::Filter { from: Some(from.clone()), to: Some(today.to_string()), ..Default::default() })?;
                let Some(latest) = list.iter().map(|n| local_day(conn, &n.created_at)).max() else { continue };
                // what a note says was that day's: a feeling written days ago and nothing since isn't today's
                let quiet = common::day_number(today) - common::day_number(&latest);
                let since = if quiet >= 2 { format!("最近一条记于 {latest}（{quiet} 天前），之后没有再记。") } else { format!("最近一条记于 {latest}（{}）。", ago(&latest, today)) };
                format!("{}\n\n{since}每条笔记写的是记下那天的想法和心情，不一定是今天的。", ask(m.tool, json!({ "view": "recent", "from": from, "to": today })))
            }
            "articles" => {
                let from = common::add_days(today, -13);
                if readable_articles(conn, &articles::Filter { view: Some("any".into()), from: Some(from.clone()), to: Some(today.to_string()), ..Default::default() })?.is_empty() {
                    continue;
                }
                format!("{}\n\n日期是最后改的那天；文章写的是那时在想的事，不一定是今天的。", ask(m.tool, json!({ "view": "recent", "from": from, "to": today })))
            }
            _ => continue,
        };
        parts.push(Part { title: m.label.into(), text });
    }
    Ok((parts, left))
}

/// What 年度总结 reads (笔记; 见字如面的文章; 做完的事、目标和打卡; 画完的课; 投递的进展; 出行; 读完看完的书影;
/// 来日方长的日子; 钱来钱往的收支、资产, each by its own 「发给云端」; never 芝麻开门), and the ones left out this time.
pub fn year_left_out(access: &Access) -> Vec<&'static str> {
    let mut left = readable(access, &["notes", "articles", "todo", "drawing", "jobs", "packing", "books", "films", "days"]).1;
    if access.cloud && !access.hidden.iter().any(|h| h == "finance") {
        left.extend(FIN_PARTS.iter().filter(|p| !access.sends(p.0)).map(|p| p.1));
    }
    left
}

/// One category's spending in a year (in its currency's cents).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Spent {
    pub currency: Currency,
    pub kind: String,
    pub amount: i64,
}

/// Total assets (CNY cents, finance::assets) at the start and the end of a span.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetsSpan {
    pub from_day: String,
    pub from: i64,
    pub to_day: String,
    pub to: i64,
}

/// 钱来钱往 in 年度总结 / Atlas: spending by category (biggest first within a currency) and income by
/// currency (收支, the page's `finance::range`), total assets then and now (资产, `finance::assets`: the
/// last full total on or before the start, else the first inside, to the last inside). Each part only
/// when it may be read.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YearMoney {
    pub spent: Vec<Spent>,
    pub income: Vec<(Currency, i64)>,
    pub assets: Option<AssetsSpan>,
}

pub fn year_money(conn: &Connection, access: &Access, from: &str, to: &str) -> Result<Option<YearMoney>, String> {
    let (flow, assets) = (access.allows(FIN_FLOW), access.allows(FIN_ASSETS));
    if !flow && !assets {
        return Ok(None);
    }
    let mut out = YearMoney::default();
    if flow {
        let names = kinds::name_map(conn, finance::OUT_KINDS)?;
        for t in finance::range(conn, from, to, None, None, None, None)?.totals {
            match t.flow {
                Flow::Out => {
                    let kind = t.kind_id.and_then(|k| names.get(&k).cloned()).unwrap_or_else(|| "未分类".into());
                    match out.spent.iter_mut().find(|x| x.currency == t.currency && x.kind == kind) {
                        Some(x) => x.amount += t.amount,
                        None => out.spent.push(Spent { currency: t.currency, kind, amount: t.amount }),
                    }
                }
                Flow::In => match out.income.iter_mut().find(|x| x.0 == t.currency) {
                    Some(x) => x.1 += t.amount,
                    None => out.income.push((t.currency, t.amount)),
                },
            }
        }
        out.spent.retain(|x| x.amount > 0);
        out.spent.sort_by(|a, b| a.currency.as_str().cmp(b.currency.as_str()).then(b.amount.cmp(&a.amount)));
    }
    if assets {
        let full: Vec<(String, i64)> = finance::assets(conn)?.totals.into_iter().filter_map(|t| t.total_cny.map(|v| (t.day, v))).filter(|t| t.0.as_str() <= to).collect();
        let start = full.iter().rev().find(|t| t.0.as_str() <= from).or_else(|| full.iter().find(|t| t.0.as_str() >= from));
        if let (Some(a), Some(b)) = (start, full.last().filter(|t| t.0.as_str() >= from)) {
            if a.0 != b.0 {
                out.assets = Some(AssetsSpan { from_day: a.0.clone(), from: a.1, to_day: b.0.clone(), to: b.1 });
            }
        }
    }
    Ok((!out.spent.is_empty() || !out.income.is_empty() || out.assets.is_some()).then_some(out))
}

/// Categories listed per currency (the rest summed as 其他).
pub(super) const MONEY_KINDS: usize = 8;

pub(super) fn money_text(m: &YearMoney) -> String {
    let mut out = vec![];
    let mut currencies: Vec<Currency> = m.spent.iter().map(|x| x.currency).chain(m.income.iter().map(|x| x.0)).collect();
    currencies.dedup();
    currencies.sort_by_key(|c| c.as_str());
    currencies.dedup();
    let mut flow = vec![];
    for c in currencies {
        let mine: Vec<&Spent> = m.spent.iter().filter(|x| x.currency == c).collect();
        if !mine.is_empty() {
            let total: i64 = mine.iter().map(|x| x.amount).sum();
            let mut parts: Vec<String> = mine.iter().take(MONEY_KINDS).map(|x| format!("{} {}", x.kind, money(x.amount, c))).collect();
            if mine.len() > MONEY_KINDS {
                parts.push(format!("其他 {}", money(mine.iter().skip(MONEY_KINDS).map(|x| x.amount).sum(), c)));
            }
            flow.push(format!("- 支出（{}）{}：{}", currency_name(c), money(total, c), parts.join("、")));
        }
        if let Some((_, n)) = m.income.iter().find(|x| x.0 == c).filter(|x| x.1 != 0) {
            flow.push(format!("- 收入（{}）{}", currency_name(c), money(*n, c)));
        }
    }
    if !flow.is_empty() {
        out.push(format!("【钱来钱往 · 收支】（分类从多到少）\n{}", flow.join("\n")));
    }
    if let Some(a) = &m.assets {
        out.push(format!(
            "【钱来钱往 · 资产】总资产（按汇率折成人民币）：{} {} → {} {}，变化 {}（{}）",
            a.from_day,
            money(a.from, Currency::Cny),
            a.to_day,
            money(a.to, Currency::Cny),
            signed(a.to - a.from, Currency::Cny),
            percent(a.to - a.from, a.from)
        ));
    }
    out.join("\n\n")
}

/// 「第 2 周年」/「28 岁」/ nothing.
pub fn nth_text(h: &days::Happened) -> String {
    match (h.kind, h.nth) {
        (days::Kind::Birthday, Some(n)) => format!("{n} 岁"),
        (_, Some(n)) if n > 0 => format!("第 {n} 周年"),
        _ => String::new(),
    }
}

pub(super) fn shown(access: &Access, key: &str) -> bool {
    module(key).is_some_and(|m| access.check(m).is_ok())
}

/// Done tasks listed per month (more are only counted).
pub(super) const DONE_LINES: usize = 30;

pub(crate) fn rows<T>(conn: &Connection, sql: &str, args: impl rusqlite::Params, f: impl FnMut(&rusqlite::Row) -> rusqlite::Result<T>) -> Result<Vec<T>, String> {
    let mut st = conn.prepare(sql).map_err(common::err)?;
    let out = st.query_map(args, f).map_err(common::err)?.collect::<Result<_, _>>().map_err(common::err);
    out
}

/// One month (YYYY-MM) of 年度总结, all of it: notes in full (oldest first), articles written or changed
/// (title and how they start: `articles_between`), goals done (their end date in it), tasks done, lessons
/// finished in it, steps of applications taken in it. Empty = nothing that month.
pub fn month_part(conn: &Connection, access: &Access, month: &str) -> Result<String, String> {
    let (y, m) = (month[..4].parse::<i64>().map_err(|_| "月份不对")?, month[5..7].parse::<u32>().map_err(|_| "月份不对")?);
    let (from, to) = (format!("{month}-01"), format!("{month}-{:02}", common::days_in_month(y, m)));
    let mut out = vec![];
    if shown(access, "notes") {
        let mut list = notes::list(conn, &notes::Filter { from: Some(from.clone()), to: Some(to.clone()), ..Default::default() })?;
        list.sort_by(|a, b| a.created_at.cmp(&b.created_at));
        if !list.is_empty() {
            let lines: Vec<String> = list.iter().map(|n| format!("- {}：{}", &local_minute(conn, &n.created_at)[5..], n.content.trim().replace('\n', "\n  "))).collect();
            out.push(format!("【笔记 {} 条】\n{}", list.len(), lines.join("\n")));
        }
    }
    if shown(access, "articles") {
        let list = articles_between(conn, &from, &to)?;
        if !list.is_empty() {
            out.push(format!("【见字如面的文章 {} 篇】（这个月新写的、以前写的这个月又改过的；只有标题和开头）\n{}", list.len(), list.into_iter().map(|x| x.1).collect::<Vec<_>>().join("\n")));
        }
    }
    if shown(access, "todo") {
        let goals = rows(
            conn,
            "SELECT g.name, gr.name, g.start_date, g.end_date, g.review FROM todo_goals g JOIN todo_groups gr ON gr.id = g.group_id WHERE g.status = 'done' AND g.end_date BETWEEN ?1 AND ?2 ORDER BY g.end_date, g.id",
            [&from, &to],
            |r| {
                let (name, group, start, end, review): (String, String, Option<String>, Option<String>, Option<String>) = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?);
                Ok(format!("- {name}（{group}，{}～{}）{}", start.unwrap_or_default(), end.unwrap_or_default(), review.filter(|x| !x.trim().is_empty()).map(|x| format!("复盘：{}", x.trim())).unwrap_or_default()))
            },
        )?;
        if !goals.is_empty() {
            out.push(format!("【做完的目标】\n{}", goals.join("\n")));
        }
        // as the 做完的 view counts: each repeat, check-in and progress log is one; a task done
        // several times is one line
        let done = todo::done_between(conn, &from, &to)?;
        if !done.is_empty() {
            let mut by_task: Vec<(&todo::DoneItem, usize)> = vec![];
            for d in &done {
                match by_task.iter_mut().find(|(x, _)| x.task.task.id == d.task.task.id) {
                    Some((_, n)) => *n += 1,
                    None => by_task.push((d, 1)),
                }
            }
            let mut lines: Vec<String> = by_task
                .iter()
                .take(DONE_LINES)
                .map(|(d, n)| match n {
                    1 => format!("- {} {}{}（{}）", &d.day[5..], plain(&d.task.task.title), d.detail.as_deref().map(|x| format!(" · {x}")).unwrap_or_default(), place(&d.task)),
                    n => format!("- {} ×{n}（{}）", plain(&d.task.task.title), place(&d.task)),
                })
                .collect();
            if by_task.len() > DONE_LINES {
                lines.push(format!("……还有 {} 项没列出", by_task.len() - DONE_LINES));
            }
            out.push(format!("【做完的事 {} 件】（每次重复、打卡、进度记录各算一件）\n{}", done.len(), lines.join("\n")));
        }
    }
    if shown(access, "drawing") {
        let lessons = rows(
            conn,
            "SELECT c.name, l.code, l.title FROM drawing_lessons l JOIN drawing_courses c ON c.id = l.course_id WHERE l.status = 'done' AND l.finished_month = ?1 ORDER BY c.sort_order, c.id, l.sort_order, l.id",
            [month],
            |r| Ok(format!("- {} · {}{}", r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?.map(|c| format!("{c} ")).unwrap_or_default(), r.get::<_, String>(2)?)),
        )?;
        if !lessons.is_empty() {
            out.push(format!("【画完的课节 {} 节】\n{}", lessons.len(), lessons.join("\n")));
        }
    }
    if shown(access, "jobs") {
        let statuses = jobs::statuses(conn)?;
        let mut moves: Vec<String> = vec![];
        for j in jobs::jobs(conn, &to)? {
            for step in j.steps.iter().filter(|s| s.done) {
                if let Some(d) = step.done_on.as_deref().filter(|d| *d >= from.as_str() && *d <= to.as_str()) {
                    let name = statuses.iter().find(|s| s.id == step.status_id).map_or("", |s| s.name.as_str());
                    moves.push(format!("- {d} {}：{name}", job_title(&j)));
                }
            }
        }
        moves.sort();
        if !moves.is_empty() {
            out.push(format!("【求职进展 {} 步】\n{}", moves.len(), moves.join("\n")));
        }
    }
    Ok(out.join("\n\n"))
}

/// Books / films finished in `year` (rereads too; they keep only the year).
pub(super) fn year_works(conn: &Connection, key: &str, year: &str) -> Result<Vec<String>, String> {
    let (table, rereads, fk, who) = if key == "books" { ("books", "book_rereads", "book_id", "author") } else { ("films", "film_rereads", "film_id", "director") };
    let sql = format!(
        "SELECT x.title, x.{who}, x.country, x.rating, EXISTS (SELECT 1 FROM {rereads} r WHERE r.{fk} = x.id AND r.year = ?1) AND coalesce(x.finished_year, '') <> ?1, x.note
         FROM {table} x WHERE (x.status = 'done' AND x.finished_year = ?1) OR EXISTS (SELECT 1 FROM {rereads} r WHERE r.{fk} = x.id AND r.year = ?1)
         ORDER BY x.id"
    );
    rows(conn, &sql, [year], |r| {
        let (title, by, country, rating, again, note): (String, Option<String>, Option<String>, Option<i64>, bool, Option<String>) = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?);
        let bits: Vec<String> = [by, country, rating.map(|n| format!("{n} 星")), again.then(|| "重温".to_string()), note.filter(|n| !n.trim().is_empty()).map(|n| clip(n.trim(), 80))].into_iter().flatten().collect();
        Ok(format!("- 《{title}》{}", if bits.is_empty() { String::new() } else { format!("（{}）", bits.join("，")) }))
    })
}

/// Applications with a step taken in [from, to].
pub(super) fn moved_jobs(conn: &Connection, from: &str, to: &str) -> Result<Vec<jobs::Job>, String> {
    Ok(jobs::jobs(conn, to)?.into_iter().filter(|j| j.steps.iter().any(|s| s.done && s.done_on.as_deref().is_some_and(|d| d >= from && d <= to))).collect())
}

pub(super) fn trips_between(conn: &Connection, from: &str, to: &str) -> Result<Vec<(String, String, Option<String>)>, String> {
    rows(conn, "SELECT name, depart_on, note FROM trips WHERE depart_on BETWEEN ?1 AND ?2 ORDER BY depart_on, id", [from, to], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
}

/// The year as a whole for 年度总结: books / films finished in it, each course's lessons finished
/// this year, the year's applications (how far they got), check-ins, 来日方长's days in it, 钱来钱往
/// (year_money) and trips.
/// A year not over yet (`until`): what happened up to that day (books / films keep only the year).
pub fn year_part(conn: &Connection, access: &Access, year: &str, until: Option<&str>) -> Result<String, String> {
    let (from, to) = (format!("{year}-01-01"), until.map_or_else(|| format!("{year}-12-31"), String::from));
    let mut out = vec![];
    for (key, label) in [("books", "读完的书"), ("films", "看完的电影和剧")] {
        if shown(access, key) {
            let rows = year_works(conn, key, year)?;
            out.push(if rows.is_empty() { format!("【{label}】没有") } else { format!("【{label} {} 部】\n{}", rows.len(), rows.join("\n")) });
        }
    }
    if shown(access, "drawing") {
        let rows = rows(
            conn,
            "SELECT c.name, sum(l.status = 'done' AND substr(l.finished_month, 1, 4) = ?1), sum(l.status = 'done'), count(l.id) FROM drawing_courses c
             JOIN drawing_lessons l ON l.course_id = c.id GROUP BY c.id HAVING sum(l.status = 'done' AND substr(l.finished_month, 1, 4) = ?1) > 0 ORDER BY c.sort_order, c.id",
            [year],
            |r| Ok(format!("- {}：这一年画完 {} 节，一共画完 {} / {} 节", r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?)),
        )?;
        out.push(if rows.is_empty() { "【画画】这一年没有画完的课节".into() } else { format!("【画画】\n{}", rows.join("\n")) });
    }
    if shown(access, "jobs") {
        let statuses = jobs::statuses(conn)?;
        let mine = moved_jobs(conn, &from, &to)?;
        if mine.is_empty() {
            out.push("【求职】这一年没有投递的进展".into());
        } else {
            let lines: Vec<String> = mine
                .iter()
                .map(|j| {
                    let now = j.status_id.and_then(|id| statuses.iter().find(|s| s.id == id)).map_or("想投", |s| s.name.as_str());
                    format!("- {}：{}{now}", job_title(j), j.applied_on.as_deref().map(|d| format!("{d} 投出，现在 ")).unwrap_or_default())
                })
                .collect();
            let got = mine.iter().filter(|j| j.stage == Stage::Got).count();
            out.push(format!("【求职】这一年有进展的投递 {} 份，拿到 {got} 份\n{}", mine.len(), lines.join("\n")));
        }
    }
    if shown(access, "todo") {
        let c = todo::checkins_between(conn, &from, &to)?;
        if !c.is_empty() {
            out.push(format!("【打卡】\n{}", c.iter().map(|c| format!("- {}：这一年打卡 {} 天，最长连续打了 {} 次", c.title, c.days, c.longest)).collect::<Vec<_>>().join("\n")));
        }
    }
    if shown(access, "days") {
        let days = days::happened(conn, &from, &to)?;
        if !days.is_empty() {
            let lines: Vec<String> = days.iter().map(|h| format!("- {} {}（{}{}）", md(&h.on), h.name, h.kind.label(), Some(nth_text(h)).filter(|t| !t.is_empty()).map(|t| format!("，{t}")).unwrap_or_default())).collect();
            out.push(format!("【来日方长 · 这一年的重要日子】（记着的纪念日、生日，不是这一年做的事）\n{}", lines.join("\n")));
        }
    }
    if let Some(m) = year_money(conn, access, &from, &to)? {
        out.push(money_text(&m));
    }
    out.extend(year_more(conn, access, year, &from, &to)?);
    if shown(access, "packing") {
        let trips = trips_between(conn, &from, &to)?;
        out.push(if trips.is_empty() {
            "【出行】这一年没有出行".into()
        } else {
            let lines: Vec<String> =
                trips.iter().map(|(name, on, note)| format!("- {} 出发：{name}{}", md(on), note.as_deref().filter(|n| !n.trim().is_empty()).map(|n| format!("（{}）", clip(n, 80))).unwrap_or_default())).collect();
            format!("【出行 {} 次】\n{}", trips.len(), lines.join("\n"))
        });
    }
    Ok(out.join("\n\n"))
}
