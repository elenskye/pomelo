//! 柚子查数据 · 一步一步、钱来钱往、投石问路: each module's views as text for the model (rules: data.rs).

use super::*;

pub(super) fn rule_text(rule: &str) -> String {
    let (kind, v) = rule.split_once(':').unwrap_or((rule, ""));
    let list = |s: &str, f: &dyn Fn(&str) -> String| s.split(',').map(f).collect::<Vec<_>>().join("、");
    match kind {
        "daily" => "每天".into(),
        "weekly" => format!("每周{}", list(v, &|d| common::WEEKDAYS.get(d.parse::<usize>().unwrap_or(1).saturating_sub(1)).unwrap_or(&"?").to_string())),
        "monthly" => format!("每月 {} 号", list(v, &|d| d.to_string())),
        "yearly" => {
            let (md, every) = v.split_once('/').unwrap_or((v, "1"));
            if every == "1" { format!("每年 {md}") } else { format!("每 {every} 年的 {md}") }
        }
        "every" => format!("每 {} {}", &v[..v.len().saturating_sub(1)], if v.ends_with('w') { "周" } else { "天" }),
        "after" => {
            let unit = match v.chars().last() {
                Some('w') => "周",
                Some('m') => "个月",
                Some('y') => "年",
                _ => "天",
            };
            format!("做完后过 {} {unit}", &v[..v.len().saturating_sub(1)])
        }
        _ => rule.into(),
    }
}

pub(super) fn task_rec(p: &todo::PlacedTask) -> Rec {
    let t = &p.task;
    Rec { parent: Some(t.goal_id.map_or(t.group_id, |g| -g)), day: t.due_date.clone(), ..rec("todo", "task", t.id, &plain(&t.title)) }
}

pub(super) fn place(p: &todo::PlacedTask) -> String {
    let mut s = p.group_name.clone();
    if let Some(g) = &p.goal_name {
        s.push_str(&format!(" / {g}"));
    }
    if let Some(parent) = &p.parent_title {
        s.push_str(&format!(" / {}", plain(parent)));
    }
    s
}

pub(super) fn task_line(p: &todo::PlacedTask, today: &str) -> String {
    let t = &p.task;
    let mut bits = vec![];
    match (&t.start_date, &t.due_date) {
        (Some(s), Some(d)) => bits.push(format!("{s} 至 {d}")),
        (None, Some(d)) => bits.push(format!("截止 {d}")),
        _ => {}
    }
    if let Some(d) = t.due_date.as_deref().filter(|d| !t.done && *d < today) {
        bits.push(format!("过期 {} 天", common::day_number(today) - common::day_number(d)));
    }
    match t.task_type {
        todo::TaskType::Repeat => bits.push(format!("重复：{}，已做 {} 次{}", rule_text(t.repeat_rule.as_deref().unwrap_or("")), t.count, t.repeat_total.map(|n| format!(" / 共 {n} 次")).unwrap_or_default())),
        todo::TaskType::Checkin => bits.push(format!("打卡：{}，连续 {} 天", rule_text(t.repeat_rule.as_deref().unwrap_or("")), t.streak)),
        todo::TaskType::Progress => bits.push(format!("进度 {} / {}{}", t.count, t.target.unwrap_or(0), t.unit.as_deref().map(|u| format!(" {u}")).unwrap_or_default())),
        todo::TaskType::Normal => {}
    }
    let note = t.note.as_deref().map(|n| format!("内容：{}", clip(&plain(n), 60))).unwrap_or_default();
    format!("- {}（{}）{}", plain(&t.title), join_bits(vec![join_bits(bits), place(p)]), if note.is_empty() { String::new() } else { format!(" {note}") })
}

/// 「拖着」: no due date, not done, added at least this many days ago; a goal 「没动」 when nothing in it
/// got done for this long.
pub const STUCK_DAYS: i64 = 14;

pub(super) fn todo_view(conn: &Connection, a: &Args, today: &str) -> Result<Found, String> {
    match a.view(&["today", "done", "stuck", "open", "goals"])? {
        "stuck" => {
            let open = todo::open_tasks(conn, today)?;
            let goals = todo::goals(conn)?;
            let status: HashMap<i64, todo::GoalStatus> = goals.iter().map(|g| (g.id, g.status)).collect();
            let live = |p: &todo::PlacedTask| p.task.goal_id.and_then(|g| status.get(&g)).is_none_or(|s| *s == todo::GoalStatus::Active);
            let mut overdue: Vec<(&todo::PlacedTask, i64)> = open
                .iter()
                .filter(|p| live(p))
                .filter_map(|p| p.task.due_date.as_deref().filter(|d| *d < today).map(|d| (p, common::day_number(today) - common::day_number(d))))
                .collect();
            overdue.sort_by_key(|x| std::cmp::Reverse(x.1));
            let since = common::add_days(today, -STUCK_DAYS);
            let mut old: Vec<(&todo::PlacedTask, String)> = open
                .iter()
                .filter(|p| live(p) && p.task.due_date.is_none() && p.task.task_type == todo::TaskType::Normal)
                .map(|p| (p, local_day(conn, &p.task.created_at)))
                .filter(|(_, d)| d.as_str() <= since.as_str())
                .collect();
            old.sort_by(|x, y| x.1.cmp(&y.1));
            let last = todo::goals_last_done(conn)?;
            let groups: HashMap<i64, String> = todo::groups(conn)?.into_iter().map(|g| (g.id, g.name)).collect();
            let idle: Vec<&todo::Goal> = goals.iter().filter(|g| g.status == todo::GoalStatus::Active && last.get(&g.id).is_none_or(|d| d.as_str() < since.as_str())).collect();
            let head = vec![format!(
                "今天 {today}。过期 = 截止日期已过还没做完；久没动 = 没有截止日期、加了 {STUCK_DAYS} 天以上还没做；没动的目标 = 进行中、最近 {STUCK_DAYS} 天里面没有完成任何东西。暂停或已完成的目标里的任务不算。"
            )];
            Ok(Found::new(format!("拖着的任务和没动的目标（过期 {} 件，久没动 {} 件，目标 {} 个）", overdue.len(), old.len(), idle.len()), head)
                .section("过期的（过期久的在前）", overdue.iter().map(|(p, _)| Row { text: task_line(p, today), rec: Some(task_rec(p)) }).collect())
                .section("久没动的（加得早的在前）", old.iter().map(|(p, d)| Row { text: format!("{} · 加入于 {d}，{} 天了", task_line(p, today), common::day_number(today) - common::day_number(d)), rec: Some(task_rec(p)) }).collect())
                .section(
                    "没动的目标",
                    idle.iter()
                        .map(|g| {
                            let bits = vec![
                                format!("进度 {} / {}", g.done, g.total),
                                last.get(&g.id).map(|d| format!("最近一次有完成：{d}（{} 天前）", common::day_number(today) - common::day_number(d))).unwrap_or_else(|| "还没有完成过".into()),
                                g.end_date.clone().map(|e| format!("结束 {e}")).unwrap_or_default(),
                                groups.get(&g.group_id).cloned().unwrap_or_default(),
                            ];
                            Row { text: format!("- {}（{}）", g.name, join_bits(bits)), rec: Some(Rec { parent: Some(g.group_id), ..rec("todo", "goal", g.id, &g.name) }) }
                        })
                        .collect(),
                ))
        }
        "today" => {
            let ag = todo::agenda(conn, today)?;
            let line = |p: &todo::PlacedTask| Row { text: task_line(p, today), rec: Some(task_rec(p)) };
            Ok(Found::new(format!("今天（{} 件要做，过期 {} 件）", ag.due.len() + ag.overdue.len(), ag.overdue.len()), vec![format!("今天 {today}。暂停或已完成的目标里的任务不算。")])
                .section("已过期", ag.overdue.iter().map(line).collect())
                .section("今天要做", ag.due.iter().map(line).collect())
                .section("今天做完的", ag.done_today.iter().map(line).collect()))
        }
        "done" => {
            let (from, to) = a.range(common::add_days(today, -6), today.to_string())?;
            let items = todo::done_between(conn, &from, &to)?;
            let mut by_group: BTreeMap<String, usize> = BTreeMap::new();
            for i in &items {
                *by_group.entry(i.task.group_name.clone()).or_default() += 1;
            }
            let groups = by_group.iter().map(|(g, n)| format!("{g} {n}")).collect::<Vec<_>>().join("、");
            let head = vec![format!("{}（{from} 至 {to}）做完 {} 件{}。每次重复、打卡、进度记录各算一件。", span(&from, &to), items.len(), if groups.is_empty() { String::new() } else { format!("，按分组：{groups}") })];
            let rows = items
                .iter()
                .map(|i| Row { text: format!("- {} {}{}（{}）", i.day, plain(&i.task.task.title), i.detail.as_deref().map(|d| format!(" · {d}")).unwrap_or_default(), place(&i.task)), rec: Some(task_rec(&i.task)) })
                .collect();
            Ok(Found::new(format!("{}做完的（{} 件）", span(&from, &to), items.len()), head).rows(rows))
        }
        "open" => {
            let kw = a.str("keyword").map(|k| k.to_lowercase());
            let mut open: Vec<todo::PlacedTask> = todo::open_tasks(conn, today)?
                .into_iter()
                .filter(|p| kw.as_ref().is_none_or(|k| p.task.title.to_lowercase().contains(k) || p.task.note.as_deref().is_some_and(|n| n.to_lowercase().contains(k))))
                .collect();
            open.sort_by(|x, y| {
                let key = |p: &todo::PlacedTask| (p.task.due_date.is_none(), p.task.due_date.clone(), p.task.created_at.clone());
                key(x).cmp(&key(y))
            });
            let overdue = open.iter().filter(|p| p.task.due_date.as_deref().is_some_and(|d| d < today)).count();
            let goals: HashMap<i64, todo::GoalStatus> = todo::goals(conn)?.into_iter().map(|g| (g.id, g.status)).collect();
            let rows = open
                .iter()
                .map(|p| {
                    let paused = p.task.goal_id.and_then(|g| goals.get(&g)).is_some_and(|s| *s != todo::GoalStatus::Active);
                    Row { text: format!("{} · 加入于 {}{}", task_line(p, today), local_day(conn, &p.task.created_at), if paused { " · 目标已暂停或完成" } else { "" }), rec: Some(task_rec(p)) }
                })
                .collect();
            Ok(Found::new(format!("没完成的任务（{} 件）", open.len()), vec![format!("今天 {today}。没完成的任务 {} 件，其中过期 {overdue} 件（按截止日期排，没截止日期的在后）。", open.len())]).rows(rows))
        }
        _ => {
            let groups: HashMap<i64, String> = todo::groups(conn)?.into_iter().map(|g| (g.id, g.name)).collect();
            let last = todo::goals_last_done(conn)?;
            let goals = todo::goals(conn)?;
            let status = |s: todo::GoalStatus| match s {
                todo::GoalStatus::Active => "进行中",
                todo::GoalStatus::Paused | todo::GoalStatus::Abandoned => "暂停",
                todo::GoalStatus::Done => "已完成",
            };
            let rows = goals
                .iter()
                .map(|g| {
                    let dates = match (&g.start_date, &g.end_date) {
                        (Some(s), Some(e)) => format!("{s} 至 {e}"),
                        (None, Some(e)) => format!("到 {e}"),
                        (Some(s), None) => format!("从 {s}"),
                        _ => String::new(),
                    };
                    let bits = vec![
                        status(g.status).to_string(),
                        dates,
                        format!("进度 {} / {}", g.done, g.total),
                        last.get(&g.id).map(|d| format!("最近一次有完成：{d}")).unwrap_or_else(|| "还没有完成过".into()),
                        groups.get(&g.group_id).cloned().unwrap_or_default(),
                    ];
                    Row { text: format!("- {}（{}）{}", g.name, join_bits(bits), g.review.as_deref().map(|r| format!(" 复盘：{}", clip(r, 80))).unwrap_or_default()), rec: Some(Rec { parent: Some(g.group_id), ..rec("todo", "goal", g.id, &g.name) }) }
                })
                .collect();
            Ok(Found::new(format!("目标（{} 个）", goals.len()), vec![format!("今天 {today}。进度 = 完成的最底层任务 / 全部最底层任务。")]).rows(rows))
        }
    }
}

// ---------- 钱来钱往 ----------

pub(super) fn account_kind(k: AccountKind) -> &'static str {
    match k {
        AccountKind::Bank => "银行",
        AccountKind::Wallet => "钱包",
        AccountKind::Broker => "券商",
    }
}

pub(super) fn flow_text(f: Flow) -> &'static str {
    match f {
        Flow::Out => "支出",
        Flow::In => "收入",
    }
}

pub(super) fn month_start(d: &str) -> String {
    format!("{}-01", &d[..7])
}

pub(super) const FINANCE_VIEWS: [&str; 5] = ["assets", "entries", "months", "budgets", "fixed"];

pub(super) fn finance_view(conn: &Connection, a: &Args, today: &str) -> Result<Found, String> {
    match a.view(&FINANCE_VIEWS)? {
        "assets" => assets_view(conn, a, today),
        "entries" => entries_view(conn, a, today),
        "months" => months_view(conn, a, today),
        "budgets" => budgets_view(conn, a, today),
        _ => {
            let out_k = kinds::name_map(conn, finance::OUT_KINDS)?;
            let in_k = kinds::name_map(conn, finance::IN_KINDS)?;
            let list = finance::fixed_list(conn)?;
            let rows = list
                .iter()
                .map(|f| {
                    let kind = f.kind_id.and_then(|k| if f.flow == Flow::Out { out_k.get(&k) } else { in_k.get(&k) }).cloned().unwrap_or_else(|| "未分类".into());
                    let rule = match finance::FixedRule::parse(&f.rule) {
                        Ok(finance::FixedRule::Monthly(d)) => format!("每月 {d} 号"),
                        Ok(finance::FixedRule::Yearly(m, d)) => format!("每年 {m} 月 {d} 日"),
                        Err(_) => f.rule.clone(),
                    };
                    let bits = vec![flow_text(f.flow).to_string(), money(f.amount, f.currency), rule, kind, if f.stopped { "已停用".into() } else { format!("下次 {}", f.next_day) }];
                    Row { text: format!("- {}（{}）", f.name, join_bits(bits)), rec: Some(rec("finance", "fixed", f.id, &f.name)) }
                })
                .collect();
            Ok(Found::new(format!("固定支出（{} 项）", list.len()), vec!["到了日子自动记一笔。".into()]).rows(rows))
        }
    }
}

pub(super) fn assets_view(conn: &Connection, a: &Args, today: &str) -> Result<Found, String> {
    let (from, to) = a.range(common::add_days(today, -182), today.to_string())?;
    let all = finance::assets(conn)?;
    let accounts = finance::accounts(conn)?;
    let inside: Vec<&finance::DayTotal> = all.totals.iter().filter(|t| t.day >= from && t.day <= to).collect();
    let full: Vec<(&str, i64)> = inside.iter().filter_map(|t| t.total_cny.map(|v| (t.day.as_str(), v))).collect();
    let before = all.totals.iter().rfind(|t| t.day < from && t.total_cny.is_some());
    let mut head = vec![format!("总资产 = 每次更新余额那天各账户最近的余额按汇率折成人民币。{}（{from} 至 {to}）更新过 {} 次。", span(&from, &to), inside.len())];
    if let (Some(first), Some(last)) = (full.first(), full.last()) {
        let hi = full.iter().max_by_key(|x| x.1).unwrap_or(first);
        let lo = full.iter().min_by_key(|x| x.1).unwrap_or(first);
        head.push(format!(
            "最早 {} {}，最近 {} {}，变化 {}（{}）；最高 {} {}，最低 {} {}。",
            first.0,
            money(first.1, Currency::Cny),
            last.0,
            money(last.1, Currency::Cny),
            signed(last.1 - first.1, Currency::Cny),
            percent(last.1 - first.1, first.1),
            hi.0,
            money(hi.1, Currency::Cny),
            lo.0,
            money(lo.1, Currency::Cny)
        ));
    }
    if let Some(b) = before {
        head.push(format!("这段时间之前最后一次：{} {}。", b.day, money(b.total_cny.unwrap_or(0), Currency::Cny)));
    }
    let mut prev = before.and_then(|b| b.total_cny);
    let totals = inside
        .iter()
        .map(|t| {
            row(match t.total_cny {
                Some(v) => {
                    let change = prev.map(|p| format!("（比上次 {}）", signed(v - p, Currency::Cny))).unwrap_or_default();
                    prev = Some(v);
                    format!("- {} {}{change}", t.day, money(v, Currency::Cny))
                }
                None => format!("- {} 缺{}的汇率，没算总数", t.day, t.missing.iter().map(|c| currency_name(*c)).collect::<Vec<_>>().join("、")),
            })
        })
        .collect();
    // a change in CNY at the end day's rate, to rank accounts / holdings in different currencies
    let in_cny = |cents: i64, c: Currency, day: &str| finance::rate_on(&all.rates, c, day).map(|r| (cents as f64 * r).round() as i64);
    let ranked_text = |name: &str, change: i64, c: Currency, cny: Option<i64>| {
        let approx = if c == Currency::Cny { String::new() } else { cny.map(|v| format!("（约 {}）", signed(v, Currency::Cny))).unwrap_or_default() };
        format!("{name} {}{approx}", signed(change, c))
    };
    // each account: its balance as of `from` (or its first one inside) → as of `to`
    let mut accs: Vec<(Option<i64>, String, Row)> = vec![];
    for acc in &accounts {
        let mine: Vec<&finance::Balance> = all.balances.iter().filter(|b| b.account_id == acc.id && b.day <= to).collect();
        let Some(end) = mine.last() else { continue };
        let start = mine.iter().rev().find(|b| b.day <= from).or_else(|| mine.iter().find(|b| b.day >= from)).copied().unwrap_or(end);
        let bits = vec![account_kind(acc.kind).to_string(), currency_name(acc.currency).to_string(), if acc.closed { "已停用".into() } else { String::new() }];
        let (text, change_cny) = if start.day == end.day {
            (format!("- {}（{}）：{} {}，这段时间没更新", acc.name, join_bits(bits), end.day, money(end.amount, acc.currency)), None)
        } else {
            let change = end.amount - start.amount;
            let cny = in_cny(change, acc.currency, &end.day);
            let approx = if acc.currency == Currency::Cny { String::new() } else { cny.map(|v| format!("，约 {}", signed(v, Currency::Cny))).unwrap_or_default() };
            (
                format!(
                    "- {}（{}）：{} {} → {} {}，变化 {}（{}{approx}）",
                    acc.name,
                    join_bits(bits),
                    start.day,
                    money(start.amount, acc.currency),
                    end.day,
                    money(end.amount, acc.currency),
                    signed(change, acc.currency),
                    percent(change, start.amount)
                ),
                cny,
            )
        };
        let summary = change_cny.map(|v| ranked_text(&acc.name, end.amount - start.amount, acc.currency, Some(v))).unwrap_or_default();
        accs.push((change_cny, summary, Row { text, rec: Some(rec("finance", "account", acc.id, &acc.name)) }));
    }
    // holdings: per broker account, the snapshot as of `from` (or the first inside) → as of `to`
    let holdings = finance::holdings(conn)?;
    let mut holds: Vec<(Option<i64>, String, Row)> = vec![];
    for acc in accounts.iter().filter(|x| x.kind == AccountKind::Broker) {
        let mut days: Vec<&str> = holdings.iter().filter(|h| h.account_id == acc.id && h.day.as_str() <= to.as_str()).map(|h| h.day.as_str()).collect();
        days.dedup();
        let Some(&end) = days.last() else { continue };
        let start = days.iter().rev().find(|d| **d <= from.as_str()).or_else(|| days.iter().find(|d| **d >= from.as_str())).copied().unwrap_or(end);
        let at = |day: &str| holdings.iter().filter(|h| h.account_id == acc.id && h.day == day).collect::<Vec<_>>();
        let (old, new) = (at(start), at(end));
        let mut names: Vec<&str> = new.iter().map(|h| h.name.as_str()).collect();
        names.extend(old.iter().map(|h| h.name.as_str()).filter(|n| !new.iter().any(|h| h.name == *n)));
        for n in names {
            let b = old.iter().find(|h| h.name == n);
            let e = new.iter().find(|h| h.name == n);
            let now = e.map(|h| format!("{} × {} = {}", number(h.quantity), number(h.price), money(h.value, acc.currency))).unwrap_or_else(|| "已不持有".into());
            let change = match (b, e) {
                _ if start == end => None,
                (Some(b), Some(e)) => Some(e.value - b.value),
                (None, Some(e)) => Some(e.value),
                (Some(b), None) => Some(-b.value),
                (None, None) => None,
            };
            let detail = match (b, e) {
                _ if start == end => String::new(),
                (Some(b), Some(e)) => format!("，{start} {} → {end} {}，变化 {}（{}）", money(b.value, acc.currency), money(e.value, acc.currency), signed(e.value - b.value, acc.currency), percent(e.value - b.value, b.value)),
                (None, Some(_)) => format!("，{start} 之后新买入"),
                (Some(b), None) => format!("，{start} 时 {}", money(b.value, acc.currency)),
                (None, None) => String::new(),
            };
            let cny = change.and_then(|c| in_cny(c, acc.currency, end));
            let summary = change.map(|c| ranked_text(&format!("{} · {n}", acc.name), c, acc.currency, cny)).unwrap_or_default();
            holds.push((cny, summary, Row { text: format!("- {} · {}：{end} {now}{detail}", acc.name, n), rec: Some(rec("finance", "account", acc.id, &acc.name)) }));
        }
    }
    // biggest changes first
    for list in [&mut accs, &mut holds] {
        list.sort_by_key(|x| std::cmp::Reverse(x.0.map(i64::abs)));
    }
    let top = |list: &[(Option<i64>, String, Row)]| list.iter().filter(|x| x.0.is_some_and(|v| v != 0)).take(3).map(|x| x.1.clone()).collect::<Vec<_>>().join("、");
    let (ta, th) = (top(&accs), top(&holds));
    if !ta.is_empty() || !th.is_empty() {
        head.push(format!(
            "按人民币折算（期末汇率）变化最大的{}{}。",
            if ta.is_empty() { String::new() } else { format!("账户：{ta}") },
            if th.is_empty() { String::new() } else { format!("{}持仓：{th}", if ta.is_empty() { "" } else { "；" }) }
        ));
    }
    Ok(Found::new(format!("总资产 {}（{} 次更新）", span(&from, &to), inside.len()), head)
        .section("每次更新的总资产", totals)
        .section("各账户余额（各自的币种，期初 → 期末，变化大的在前）", accs.into_iter().map(|x| x.2).collect())
        .section("持仓市值（各自的币种，变化大的在前）", holds.into_iter().map(|x| x.2).collect()))
}

pub(super) fn entries_view(conn: &Connection, a: &Args, today: &str) -> Result<Found, String> {
    let (from, to) = a.range(month_start(today), today.to_string())?;
    let flow = match a.str("flow").as_deref() {
        None => None,
        Some("out" | "支出") => Some(Flow::Out),
        Some("in" | "收入") => Some(Flow::In),
        Some(x) => return Err(format!("flow 只能是 out 或 in，不是 {x}")),
    };
    let kw = a.str("keyword").map(|k| k.to_lowercase());
    let out_k = kinds::name_map(conn, finance::OUT_KINDS)?;
    let in_k = kinds::name_map(conn, finance::IN_KINDS)?;
    let kind_of = |e: &finance::Entry| e.kind_id.and_then(|k| if e.flow == Flow::Out { out_k.get(&k) } else { in_k.get(&k) }).cloned().unwrap_or_else(|| "未分类".into());
    let list: Vec<finance::Entry> = finance::entries_between(conn, &from, &to)?
        .into_iter()
        .filter(|e| flow.is_none_or(|f| e.flow == f))
        .filter(|e| kw.as_ref().is_none_or(|k| kind_of(e).to_lowercase().contains(k) || e.note.as_deref().is_some_and(|n| n.to_lowercase().contains(k))))
        .collect();
    // sums of the parts inside the range, by flow · currency (· 分类)
    let mut sums: BTreeMap<(&str, &str), (Flow, Currency, i64)> = BTreeMap::new();
    let mut by_kind: BTreeMap<(&str, &str, String), i64> = BTreeMap::new();
    let mut periods = false;
    for e in &list {
        let part = finance::share_between(e.amount, &e.day, e.end_day.as_deref(), &from, &to) * if e.is_refund { -1 } else { 1 };
        periods |= e.end_day.is_some();
        sums.entry((e.flow.as_str(), e.currency.as_str())).or_insert((e.flow, e.currency, 0)).2 += part;
        *by_kind.entry((e.flow.as_str(), e.currency.as_str(), kind_of(e))).or_default() += part;
    }
    let what = flow.map_or("收支", flow_text);
    let mut head = vec![format!("{}（{from} 至 {to}）{what} {} 笔。", span(&from, &to), list.len())];
    for (f, c, total) in sums.values() {
        let mut kinds: Vec<(&String, i64)> = by_kind.iter().filter(|((kf, kc, _), _)| *kf == f.as_str() && *kc == c.as_str()).map(|((_, _, k), v)| (k, *v)).collect();
        kinds.sort_by(|x, y| y.1.cmp(&x.1));
        let parts = kinds.iter().map(|(k, v)| format!("{k} {}（{}）", money(*v, *c), percent(*v, *total).trim_start_matches('+'))).collect::<Vec<_>>().join("、");
        head.push(format!("{}（{}）合计 {}；按分类：{parts}", flow_text(*f), currency_name(*c), money(*total, *c)));
    }
    if periods {
        head.push("「记小额」是一段时间的合计，按天平摊，合计里只算落在这段时间里的部分。".into());
    }
    let rows = list
        .iter()
        .map(|e| {
            let when = match &e.end_day {
                Some(end) => format!("{} – {}（记小额）", e.day, end),
                None => e.day.clone(),
            };
            let part = finance::share_between(e.amount, &e.day, e.end_day.as_deref(), &from, &to) * if e.is_refund { -1 } else { 1 };
            let share = if part != e.amount { format!("，算进这段的 {}", money(part, e.currency)) } else { String::new() };
            let note = e.note.as_deref().map(|n| format!(" · {}", clip(n, 40))).unwrap_or_default();
            let title = e.note.clone().unwrap_or_else(|| kind_of(e));
            Row {
                text: format!("- {when} {} {} {}{share}{note}{}", flow_text(e.flow), kind_of(e), money(e.signed_amount(), e.currency), if e.fixed_id.is_some() { " · 固定支出" } else { "" }),
                rec: Some(Rec { day: Some(e.day.clone()), ..rec("finance", "entry", e.id, &title) }),
            }
        })
        .collect();
    Ok(Found::new(format!("{}{what}（{} 笔）", span(&from, &to), list.len()), head).rows(rows))
}

pub(super) fn months_view(conn: &Connection, a: &Args, today: &str) -> Result<Found, String> {
    let six = month_start(&common::add_days(&month_start(today), -150));
    let (from, to) = a.range(six, today.to_string())?;
    let (m0, m1) = (&from[..7], &to[..7]);
    let out_k = kinds::name_map(conn, finance::OUT_KINDS)?;
    let in_k = kinds::name_map(conn, finance::IN_KINDS)?;
    let totals: Vec<finance::Total> = finance::totals(conn)?.into_iter().filter(|t| t.month.as_str() >= m0 && t.month.as_str() <= m1).collect();
    let mut months: BTreeMap<(&str, &str), Vec<&finance::Total>> = BTreeMap::new();
    for t in &totals {
        months.entry((t.month.as_str(), t.currency.as_str())).or_default().push(t);
    }
    let rows = months
        .iter()
        .rev()
        .map(|((month, _), ts)| {
            let c = ts[0].currency;
            let sum = |f: Flow| ts.iter().filter(|t| t.flow == f).map(|t| t.amount).sum::<i64>();
            let mut outs: Vec<&&finance::Total> = ts.iter().filter(|t| t.flow == Flow::Out).collect();
            outs.sort_by(|x, y| y.amount.cmp(&x.amount));
            let kinds = outs.iter().take(6).map(|t| format!("{} {}", t.kind_id.and_then(|k| out_k.get(&k)).map_or("未分类", |s| s.as_str()), money(t.amount, c))).collect::<Vec<_>>().join("、");
            let ins = ts.iter().filter(|t| t.flow == Flow::In).map(|t| format!("{} {}", t.kind_id.and_then(|k| in_k.get(&k)).map_or("未分类", |s| s.as_str()), money(t.amount, c))).collect::<Vec<_>>().join("、");
            let (o, i) = (sum(Flow::Out), sum(Flow::In));
            row(format!("- {} {}：支出 {}{}，收入 {}{}，结余 {}", month_text(month), currency_name(c), money(o, c), if kinds.is_empty() { String::new() } else { format!("（{kinds}）") }, money(i, c), if ins.is_empty() { String::new() } else { format!("（{ins}）") }, money(i - o, c)))
        })
        .collect();
    Ok(Found::new(format!("每月收支 {} – {}", month_text(m0), month_text(m1)), vec!["按币种分开算，不换算；「记小额」按天平摊到各月。新的月份在前。".into()]).rows(rows))
}

pub(super) fn budgets_view(conn: &Connection, a: &Args, today: &str) -> Result<Found, String> {
    let month = a.str("from").map(|s| day_of(&s, false)).transpose()?.unwrap_or_else(|| today.to_string())[..7].to_string();
    let names = kinds::name_map(conn, finance::OUT_KINDS)?;
    let spent: HashMap<(Option<i64>, &str), i64> = finance::totals(conn)?
        .iter()
        .filter(|t| t.month == month && t.flow == Flow::Out)
        .map(|t| ((t.kind_id, t.currency.as_str()), t.amount))
        .collect();
    let budgets = finance::budgets(conn)?;
    let rows = budgets
        .iter()
        .map(|b| {
            let used = spent.get(&(Some(b.kind_id), b.currency.as_str())).copied().unwrap_or(0);
            let state = if used > b.amount {
                format!("超出 {}", money(used - b.amount, b.currency))
            } else if used * 10 >= b.amount * 9 {
                format!("快到了，还剩 {}", money(b.amount - used, b.currency))
            } else {
                format!("还剩 {}", money(b.amount - used, b.currency))
            };
            row(format!("- {}（{}）：预算 {}，已用 {}（{}），{state}", names.get(&b.kind_id).map_or("?", |s| s.as_str()), currency_name(b.currency), money(b.amount, b.currency), money(used, b.currency), percent(used, b.amount).trim_start_matches('+')))
        })
        .collect();
    Ok(Found::new(format!("{}预算（{} 项）", month_text(&month), budgets.len()), vec![format!("{}：每个「支出分类 + 币种」的月预算和这个月这个币种已经花的（记小额按天平摊）。", month_text(&month))]).rows(rows))
}

// ---------- 投石问路 ----------

pub(super) fn job_title(j: &jobs::Job) -> String {
    match &j.position {
        Some(p) => format!("{} · {p}", j.company),
        None => j.company.clone(),
    }
}

pub(super) fn job_rec(j: &jobs::Job) -> Rec {
    rec("jobs", "job", j.id, &job_title(j))
}

pub(super) fn jobs_view(conn: &Connection, a: &Args, today: &str) -> Result<Found, String> {
    let view = a.view(&["follow_up", "moves", "list", "stats"])?;
    let sts = jobs::statuses(conn)?;
    let name_of = |id: Option<i64>| id.and_then(|i| sts.iter().find(|s| s.id == i)).map_or("想投".to_string(), |s| s.name.clone());
    let all = jobs::jobs(conn, today)?;
    match view {
        "follow_up" => {
            let sunday = common::add_days(&jobs::week_start(today), 6);
            let mut now: Vec<&jobs::Job> = all.iter().filter(|j| j.follow_up).collect();
            now.sort_by_key(|j| std::cmp::Reverse(j.waiting_days));
            let mut soon: Vec<(&jobs::Job, String)> = all
                .iter()
                .filter(|j| !j.follow_up && j.stage == Stage::Applied)
                .filter_map(|j| j.waiting_days.map(|w| (j, common::add_days(today, jobs::FOLLOW_UP_DAYS - w))))
                .filter(|(_, due)| due.as_str() <= sunday.as_str())
                .collect();
            soon.sort_by(|x, y| x.1.cmp(&y.1));
            let line = |j: &jobs::Job| {
                let since = j.steps.iter().rev().find(|s| s.done).and_then(|s| s.done_on.clone()).unwrap_or_default();
                format!("- {}{}：{} {since}，等了 {} 天{}", job_title(j), j.location.as_deref().map(|l| format!(" · {l}")).unwrap_or_default(), name_of(j.status_id), j.waiting_days.unwrap_or(0), j.followed_on.as_deref().map(|d| format!("（{d} 跟进过）")).unwrap_or_default())
            };
            let head = vec![format!("今天 {today}。在等回音的投递，离那一步（或上次跟进）满 {} 天就该跟进。现在该跟进 {} 份；本周内（到 {sunday}）还会到期 {} 份。", jobs::FOLLOW_UP_DAYS, now.len(), soon.len())];
            Ok(Found::new(format!("该跟进的投递（{} 份{}）", now.len(), if soon.is_empty() { String::new() } else { format!("，本周还有 {} 份", soon.len()) }), head)
                .section("现在该跟进", now.iter().map(|j| Row { text: line(j), rec: Some(job_rec(j)) }).collect())
                .section("本周内会到期", soon.iter().map(|(j, due)| Row { text: format!("{}，{due} 到期", line(j)), rec: Some(job_rec(j)) }).collect()))
        }
        "moves" => {
            let (from, to) = a.range(common::add_days(today, -13), today.to_string())?;
            let mut moves: Vec<(&str, &jobs::Job, String)> = vec![];
            for j in &all {
                for st in j.steps.iter().filter(|x| x.done) {
                    if let Some(d) = st.done_on.as_deref().filter(|d| *d >= from.as_str() && *d <= to.as_str()) {
                        moves.push((d, j, name_of(Some(st.status_id))));
                    }
                }
            }
            moves.sort_by(|x, y| y.0.cmp(x.0).then(y.1.id.cmp(&x.1.id)));
            let mut touched: Vec<i64> = moves.iter().map(|m| m.1.id).collect();
            touched.sort_unstable();
            touched.dedup();
            let new = all.iter().filter(|j| j.applied_on.as_deref().is_some_and(|d| d >= from.as_str() && d <= to.as_str())).count();
            let head = vec![format!("{}（{from} 至 {to}）时间线上勾了 {} 步，涉及 {} 份投递；其中新投出 {new} 份。新的在前。", span(&from, &to), moves.len(), touched.len())];
            let rows = moves.iter().map(|(d, j, st)| Row { text: format!("- {d} {}：{st}（现在：{}）", job_title(j), name_of(j.status_id)), rec: Some(job_rec(j)) }).collect();
            Ok(Found::new(format!("{}的进展（{} 步）", span(&from, &to), moves.len()), head).rows(rows))
        }
        "list" => {
            let channels = kinds::name_map(conn, jobs::CHANNELS)?;
            let status = a.str("status");
            let kw = a.str("keyword").map(|k| k.to_lowercase());
            let dated = a.str("from").is_some() || a.str("to").is_some();
            let (from, to) = a.range("1900-01-01".into(), "2100-12-31".into())?;
            let list: Vec<&jobs::Job> = all
                .iter()
                .filter(|j| status.as_ref().is_none_or(|s| name_of(j.status_id).contains(s.as_str())))
                .filter(|j| {
                    kw.as_ref().is_none_or(|k| {
                        [Some(&j.company), j.position.as_ref(), j.location.as_ref(), j.note.as_ref()].into_iter().flatten().any(|x| x.to_lowercase().contains(k))
                    })
                })
                .filter(|j| !dated || j.applied_on.as_deref().is_some_and(|d| d >= from.as_str() && d <= to.as_str()))
                .collect();
            let rows = list
                .iter()
                .map(|j| {
                    let timeline = j.steps.iter().map(|s| format!("{} {}", name_of(Some(s.status_id)), if s.done { s.done_on.clone().unwrap_or_else(|| "✓".into()) } else { "—".into() })).collect::<Vec<_>>().join(" → ");
                    let bits = vec![
                        j.location.clone().unwrap_or_default(),
                        j.kind_id.and_then(|k| channels.get(&k).cloned()).unwrap_or_default(),
                        format!("现在：{}", name_of(j.status_id)),
                        j.applied_on.as_deref().map(|d| format!("投递 {d}")).unwrap_or_else(|| "还没投".into()),
                        if j.follow_up { format!("该跟进（等了 {} 天）", j.waiting_days.unwrap_or(0)) } else { j.waiting_days.map(|w| format!("等了 {w} 天")).unwrap_or_default() },
                    ];
                    let extra = [
                        (!timeline.is_empty()).then(|| format!("时间线：{timeline}")),
                        j.resume.as_deref().map(|r| format!("简历：{r}")),
                        j.note.as_deref().map(|n| format!("备注：{}", clip(n, 80))),
                    ];
                    Row { text: format!("- {}（{}）{}", job_title(j), join_bits(bits), extra.into_iter().flatten().map(|x| format!(" {x}")).collect::<String>()), rec: Some(job_rec(j)) }
                })
                .collect();
            let mut filters = vec![];
            if let Some(s) = &status {
                filters.push(format!("状态含「{s}」"));
            }
            if let Some(k) = a.str("keyword") {
                filters.push(format!("含「{k}」"));
            }
            if dated {
                filters.push(format!("投递日期 {from} 至 {to}"));
            }
            let f = if filters.is_empty() { String::new() } else { format!("（{}）", filters.join("，")) };
            Ok(Found::new(format!("投递{}（{} 份）", if filters.is_empty() { String::new() } else { format!(" · {}", filters.join("，")) }, list.len()), vec![format!("今天 {today}。投递{f} {} 份，按现在的状态排。", list.len())]).rows(rows))
        }
        _ => {
            let s = jobs::stats_of(&all, &sts, today);
            let head = vec![format!("今天 {today}。投出 {} 份（有投递日期的），本周投了 {} 份，进行中 {} 份，拿到 {} 份。", s.applied, s.this_week, s.ongoing, s.got)];
            let funnel = s.funnel.iter().map(|f| row(format!("- {}：{} / {} 份（勾上的 / 时间线上有这一步的）", f.name, f.done, f.have))).collect();
            let weeks = s.weeks.iter().rev().map(|b| row(format!("- {} 那一周：{} 份", b.from, b.count))).collect();
            let now = s.statuses.iter().map(|x| row(format!("- {}：{} 份", x.name, x.count))).collect();
            Ok(Found::new("统计".into(), head).section("漏斗（只看至少勾了一步的投递）", funnel).section("现在的状态", now).section("最近 12 周每周投了几份（新的在前）", weeks))
        }
    }
}
