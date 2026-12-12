//! 柚子查数据 · 摸鱼读读 · 好奇看看、随意画画、出门走走、念念不忘: each module's views as text for the model (rules: data.rs).

use super::*;

pub(super) struct Work {
    pub(super) id: i64,
    pub(super) title: String,
    pub(super) by: Option<String>,
    pub(super) country: Option<String>,
    pub(super) kind: String,
    pub(super) status: Mark,
    pub(super) rating: Option<i64>,
    pub(super) year: Option<String>,
    pub(super) note: Option<String>,
    pub(super) rereads: Vec<common::Reread>,
}

pub(super) fn status_text(s: Mark, verb: &str) -> String {
    match s {
        Mark::Done if verb == "玩" => "通关".into(),
        Mark::Unmarked => "待标记".into(),
        Mark::Todo => format!("想{verb}"),
        Mark::Doing => format!("在{verb}"),
        Mark::Done => format!("已{verb}"),
    }
}

pub(super) fn parse_mark(s: &str) -> Option<Mark> {
    Mark::parse(s).or(match s {
        "想读" | "想看" | "想玩" => Some(Mark::Todo),
        "在读" | "在看" | "在玩" => Some(Mark::Doing),
        "已读" | "已看" | "读过" | "看过" | "通关" | "玩过" => Some(Mark::Done),
        "待标记" => Some(Mark::Unmarked),
        _ => None,
    })
}

pub(super) fn work_line(w: &Work, verb: &str, by_label: &str) -> String {
    let rereads = w.rereads.iter().map(|r| format!("{}{}", r.year.clone().unwrap_or_else(|| "?".into()), r.rating.map(|n| format!(" ★{n}")).unwrap_or_default())).collect::<Vec<_>>().join("、");
    let bits = vec![
        w.by.clone().map(|b| format!("{by_label} {b}")).unwrap_or_default(),
        w.country.clone().unwrap_or_default(),
        w.kind.clone(),
        status_text(w.status, verb),
        w.year.clone().map(|y| if verb == "玩" { format!("{y} 通关") } else { format!("{y} {verb}完") }).unwrap_or_default(),
        stars(w.rating),
        if rereads.is_empty() { String::new() } else if verb == "玩" { format!("二周目起：{rereads}") } else { format!("重{verb}：{rereads}") },
    ];
    format!("- 《{}》（{}）{}", w.title, join_bits(bits), w.note.as_deref().map(|n| format!(" 备注：{}", clip(n, 80))).unwrap_or_default())
}

/// The best rating a work got (first time or any reread).
pub(super) fn best(w: &Work) -> Option<i64> {
    w.rereads.iter().filter_map(|r| r.rating).chain(w.rating).max()
}

pub(super) fn works_view(a: &Args, works: Vec<Work>, module: &str, kind: &str, verb: &str, unit: &str, by_label: &str) -> Result<Found, String> {
    let view = a.view(&["taste", "list", "stats"])?;
    if view == "taste" {
        let mut high: Vec<&Work> = works.iter().filter(|w| w.status == Mark::Done && best(w).is_some_and(|r| r >= 4)).collect();
        high.sort_by(|x, y| best(y).cmp(&best(x)).then_with(|| y.year.cmp(&x.year)));
        let count = |f: &dyn Fn(&Work) -> Option<String>| {
            let mut m: BTreeMap<String, usize> = BTreeMap::new();
            for w in &high {
                if let Some(k) = f(w).filter(|k| !k.is_empty() && k != "未分类") {
                    *m.entry(k).or_default() += 1;
                }
            }
            let mut v: Vec<(String, usize)> = m.into_iter().collect();
            v.sort_by(|x, y| y.1.cmp(&x.1).then(x.0.cmp(&y.0)));
            v.iter().take(6).map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join("、")
        };
        let done = works.iter().filter(|w| w.status == Mark::Done).count();
        let head = vec![format!(
            "{verb}完的 {done} {unit}里，打了 4 星以上的 {} {unit}（含重{verb}的星级）。高分里的类型：{}；国家：{}。单子里一共 {} {unit}，下面「已经在单子里的」推荐时避开。",
            high.len(),
            if count(&|w| Some(w.kind.clone())).is_empty() { "—".into() } else { count(&|w| Some(w.kind.clone())) },
            if count(&|w| w.country.clone()).is_empty() { "—".into() } else { count(&|w| w.country.clone()) },
            works.len()
        )];
        let titles: Vec<String> = works.iter().map(|w| format!("《{}》", w.title)).collect();
        let listed = titles.chunks(20).map(|c| row(format!("- {}", c.join("、")))).collect();
        return Ok(Found::new(format!("口味（4 星以上 {} {unit}）", high.len()), head)
            .section("4 星以上的（星级高的在前）", high.iter().map(|w| Row { text: work_line(w, verb, by_label), rec: Some(rec(module, kind, w.id, &w.title)) }).collect())
            .section(&format!("已经在单子里的（全部 {} {unit}）", works.len()), listed));
    }
    if view == "stats" {
        let mut by_status: BTreeMap<String, usize> = BTreeMap::new();
        let mut by_year: BTreeMap<String, usize> = BTreeMap::new();
        let mut by_rating: BTreeMap<i64, usize> = BTreeMap::new();
        for w in &works {
            *by_status.entry(status_text(w.status, verb)).or_default() += 1;
            if w.status == Mark::Done {
                for y in w.year.iter().chain(w.rereads.iter().filter_map(|r| r.year.as_ref())) {
                    *by_year.entry(y.clone()).or_default() += 1;
                }
            }
            if let Some(r) = w.rating {
                *by_rating.entry(r).or_default() += 1;
            }
        }
        let rated: Vec<i64> = works.iter().filter_map(|w| w.rating).collect();
        let avg = if rated.is_empty() { "—".into() } else { format!("{:.1}", rated.iter().sum::<i64>() as f64 / rated.len() as f64) };
        let head = vec![format!("一共 {} {unit}；打过星的 {} {unit}，平均 {avg} 星。", works.len(), rated.len())];
        return Ok(Found::new(format!("统计（{} {unit}）", works.len()), head)
            .section("按状态", by_status.iter().map(|(k, v)| row(format!("- {k}：{v} {unit}"))).collect())
            .section(&format!("按{verb}完的年份（含重{verb}，一次算一次）"), by_year.iter().rev().map(|(k, v)| row(format!("- {k}：{v} {unit}"))).collect())
            .section("按星级", by_rating.iter().rev().map(|(k, v)| row(format!("- ★{k}：{v} {unit}"))).collect()));
    }
    let status = a.str("status").map(|s| parse_mark(&s).ok_or_else(|| format!("status 不对：{s}"))).transpose()?;
    let min = a.int("min_rating");
    let year = a.str("year");
    let kw = a.str("keyword").map(|k| k.to_lowercase());
    let mut list: Vec<&Work> = works
        .iter()
        .filter(|w| status.is_none_or(|s| w.status == s))
        .filter(|w| min.is_none_or(|m| w.rating.is_some_and(|r| r >= m) || w.rereads.iter().any(|x| x.rating.is_some_and(|r| r >= m))))
        .filter(|w| year.as_ref().is_none_or(|y| w.year.as_ref() == Some(y) || w.rereads.iter().any(|r| r.year.as_ref() == Some(y))))
        .filter(|w| {
            kw.as_ref().is_none_or(|k| {
                [Some(&w.title), w.by.as_ref(), w.country.as_ref(), Some(&w.kind), w.note.as_ref()].into_iter().flatten().any(|x| x.to_lowercase().contains(k))
            })
        })
        .collect();
    // highest rated, then the latest finished first
    list.sort_by(|x, y| y.rating.cmp(&x.rating).then_with(|| y.year.cmp(&x.year)).then(y.id.cmp(&x.id)));
    let rows = list.iter().map(|w| Row { text: work_line(w, verb, by_label), rec: Some(rec(module, kind, w.id, &w.title)) }).collect();
    let mut filters = vec![];
    if let Some(s) = status {
        filters.push(status_text(s, verb));
    }
    if let Some(m) = min {
        filters.push(format!("{m} 星以上"));
    }
    if let Some(y) = &year {
        filters.push(format!("{y} 年{verb}完"));
    }
    if let Some(k) = a.str("keyword") {
        filters.push(format!("含「{k}」"));
    }
    let f = filters.join("，");
    Ok(Found::new(format!("{}（{} {unit}）", if f.is_empty() { "全部".to_string() } else { f.clone() }, list.len()), vec![format!("{} {} {unit}，星级高的在前。", if f.is_empty() { "全部".to_string() } else { f }, list.len())]).rows(rows))
}

pub(super) fn books_view(conn: &Connection, a: &Args) -> Result<Found, String> {
    let names = kinds::name_map(conn, "books")?;
    let works = books::list(conn)?
        .into_iter()
        .map(|b| Work { id: b.id, kind: b.kind_id.and_then(|k| names.get(&k).cloned()).unwrap_or_else(|| "未分类".into()), title: b.title, by: b.author, country: b.country, status: b.status, rating: b.rating, year: b.finished_year, note: b.note, rereads: b.rereads })
        .collect();
    works_view(a, works, "books", "book", "读", "本", "作者")
}

pub(super) fn films_view(conn: &Connection, a: &Args) -> Result<Found, String> {
    let names = kinds::name_map(conn, "films")?;
    let works = films::list(conn)?
        .into_iter()
        .map(|f| Work { id: f.id, kind: f.kind_id.and_then(|k| names.get(&k).cloned()).unwrap_or_else(|| "未分类".into()), title: f.title, by: f.director, country: f.country, status: f.status, rating: f.rating, year: f.finished_year, note: f.note, rereads: f.rereads })
        .collect();
    works_view(a, works, "films", "film", "看", "部", "导演")
}

pub(super) fn games_view(conn: &Connection, a: &Args) -> Result<Found, String> {
    let names = kinds::name_map(conn, games::KEY)?;
    let platforms = kinds::name_map(conn, games::PLATFORMS)?;
    let works = games::list(conn)?
        .into_iter()
        .map(|g| Work { id: g.id, kind: g.kind_id.and_then(|k| names.get(&k).cloned()).unwrap_or_else(|| "未分类".into()), title: g.title, by: g.platform_id.and_then(|p| platforms.get(&p).cloned()), country: g.country, status: g.status, rating: g.rating, year: g.finished_year, note: g.note, rereads: g.replays })
        .collect();
    works_view(a, works, "games", "game", "玩", "个", "平台")
}

// ---------- 随意画画 ----------

pub(super) fn pace_text(p: &drawing::Pace) -> String {
    pace_words(p, "节", "画完")
}

/// `unit`: what a lesson is called; `verb`: 画完 / 完成.
pub(super) fn pace_words(p: &drawing::Pace, unit: &str, verb: &str) -> String {
    match (p.months_left, &p.finish) {
        (Some(0), _) => format!("全部{verb}了"),
        (Some(m), Some(f)) => format!("还剩 {} {unit}，最近 {} 个月{verb} {} {unit}（每月约 {:.1} {unit}），照这个速度还要约 {m} 个月，{}前后{verb}", p.remaining, drawing::PACE_MONTHS, p.recent, p.rate, month_text(f)),
        _ => format!("还剩 {} {unit}，最近 {} 个月没有{verb}的，没法估计什么时候{verb}", p.remaining, drawing::PACE_MONTHS),
    }
}

pub(super) fn lesson_status(s: Mark) -> &'static str {
    match s {
        Mark::Done => "已完成",
        Mark::Doing => "进行中",
        _ => "未开始",
    }
}

pub(super) fn lesson_title(l: &drawing::Lesson) -> String {
    match &l.code {
        Some(c) => format!("{c} {}", l.title),
        None => l.title.clone(),
    }
}

pub(super) fn drawing_view(conn: &Connection, a: &Args, today: &str) -> Result<Found, String> {
    let courses = drawing::courses(conn)?;
    match a.view(&["courses", "lessons"])? {
        "courses" => {
            let mut rows = vec![];
            let mut everything = vec![];
            for c in &courses {
                let lessons = drawing::lessons(conn, c.id)?;
                let next = lessons.iter().find(|l| l.status == Mark::Doing).or_else(|| lessons.iter().find(|l| l.status != Mark::Done));
                let bits = vec![
                    format!("完成 {} / {} 节", c.done, c.total),
                    if c.doing > 0 { format!("进行中 {} 节", c.doing) } else { String::new() },
                    next.map(|l| format!("下一节：{}", lesson_title(l))).unwrap_or_default(),
                    if c.total > 0 { pace_text(&drawing::pace(&lessons, today)) } else { "还没有课节".into() },
                ];
                rows.push(Row { text: format!("- {}（{}）", c.name, join_bits(bits)), rec: Some(rec("drawing", "course", c.id, &c.name)) });
                everything.extend(lessons);
            }
            let (done, total): (i64, i64) = courses.iter().fold((0, 0), |(d, t), c| (d + c.done, t + c.total));
            let head = vec![
                format!("今天 {today}。速度 = 最近 {} 个月（含本月）画完的节数 ÷ {}；预计 = 还剩的节数 ÷ 速度，向上取整。", drawing::PACE_MONTHS, drawing::PACE_MONTHS),
                format!("全部 {} 门课一共 {total} 节，完成 {done} 节，还剩 {} 节；一起算：{}。", courses.len(), total - done, pace_text(&drawing::pace(&everything, today))),
            ];
            Ok(Found::new(format!("课程进度（{} 门，还剩 {} 节）", courses.len(), total - done), head).rows(rows))
        }
        _ => {
            let want = a.str("course").map(|s| s.to_lowercase());
            let c = courses
                .iter()
                .find(|c| want.as_ref().is_none_or(|w| c.name.to_lowercase().contains(w)))
                .ok_or_else(|| format!("没有课程名含「{}」的课", a.str("course").unwrap_or_default()))?;
            let status = a.str("status").map(|s| parse_mark(&s).ok_or_else(|| format!("status 不对：{s}"))).transpose()?;
            let names = kinds::name_map(conn, "drawing")?;
            let lessons: Vec<drawing::Lesson> = drawing::lessons(conn, c.id)?.into_iter().filter(|l| status.is_none_or(|s| l.status == s)).collect();
            let rows = lessons
                .iter()
                .map(|l| {
                    let bits = vec![l.kind_id.and_then(|k| names.get(&k).cloned()).unwrap_or_default(), lesson_status(l.status).into(), l.finished_month.clone().map(|m| format!("{m} 完成")).unwrap_or_default()];
                    Row {
                        text: format!("- {}（{}）{}", lesson_title(l), join_bits(bits), l.note.as_deref().map(|n| format!(" 备注：{}", clip(n, 60))).unwrap_or_default()),
                        rec: Some(Rec { parent: Some(c.id), ..rec("drawing", "lesson", l.id, &lesson_title(l)) }),
                    }
                })
                .collect();
            Ok(Found::new(format!("{}的课节（{} 节）", c.name, lessons.len()), vec![format!("{}：完成 {} / {} 节，按课程里的顺序。", c.name, c.done, c.total)]).rows(rows))
        }
    }
}

// ---------- 出门走走 ----------

pub(super) fn items_by_kind(items: &[packing::Item], names: &HashMap<i64, String>) -> Vec<Row> {
    let mut groups: Vec<(String, Vec<String>)> = vec![];
    for i in items {
        let k = i.kind_id.and_then(|k| names.get(&k).cloned()).unwrap_or_else(|| "其他".into());
        let text = format!("{}{}{}", i.name, i.note.as_deref().map(|n| format!("（{}）", clip(n, 30))).unwrap_or_default(), if i.packed == Some(true) { " ✓" } else { "" });
        match groups.iter_mut().find(|(g, _)| *g == k) {
            Some((_, v)) => v.push(text),
            None => groups.push((k, vec![text])),
        }
    }
    groups.into_iter().map(|(k, v)| row(format!("- {k}：{}", v.join("、")))).collect()
}

pub(super) fn packing_view(conn: &Connection, a: &Args, today: &str) -> Result<Found, String> {
    let names = kinds::name_map(conn, "packing")?;
    let trips = packing::trips(conn)?;
    match a.view(&["trips", "trip", "templates"])? {
        "trips" => {
            let rows = trips
                .iter()
                .map(|t| {
                    let bits = vec![t.depart_on.clone().map(|d| format!("出发 {d}")).unwrap_or_else(|| "没定出发日期".into()), format!("{} 件，已装好 {} 件", t.total, t.packed), t.template_name.clone().map(|n| format!("模板 {n}")).unwrap_or_default()];
                    Row { text: format!("- {}（{}）", t.name, join_bits(bits)), rec: Some(rec("packing", "trip", t.id, &t.name)) }
                })
                .collect();
            Ok(Found::new(format!("出行（{} 次）", trips.len()), vec![format!("今天 {today}。")]).rows(rows))
        }
        "trip" => {
            let t = match a.str("name").map(|s| s.to_lowercase()) {
                Some(w) => trips.iter().find(|t| t.name.to_lowercase().contains(&w)).ok_or_else(|| format!("没有名字含「{}」的出行", a.str("name").unwrap_or_default()))?,
                None => trips
                    .iter()
                    .filter(|t| t.depart_on.as_deref().is_some_and(|d| d >= today))
                    .min_by_key(|t| t.depart_on.clone())
                    .or_else(|| trips.iter().max_by_key(|t| (t.depart_on.clone(), t.id)))
                    .ok_or("还没有出行")?,
            };
            let items = packing::items(conn, packing::List::Trip, t.id)?;
            let when = match t.depart_on.as_deref() {
                Some(d) if d >= today => format!("出发 {d}（还有 {} 天）", common::day_number(d) - common::day_number(today)),
                Some(d) => format!("{d} 出发的（已经过去了）"),
                None => "没定出发日期".into(),
            };
            let head = vec![format!(
                "{}：{when}，{} 件，已装好 {} 件（✓ 是装好的）{}{}。",
                t.name,
                t.total,
                t.packed,
                t.template_name.as_deref().map(|n| format!("；用的模板：{n}")).unwrap_or_default(),
                t.note.as_deref().map(|n| format!("；备注：{}", clip(n, 80))).unwrap_or_default()
            )];
            let mut rows = items_by_kind(&items, &names);
            if let Some(first) = rows.first_mut() {
                first.rec = Some(rec("packing", "trip", t.id, &t.name));
            }
            let missing = packing::maybe_missing(conn, t.id)?
                .into_iter()
                .map(|(name, kind, n, own)| {
                    let k = kind.and_then(|k| names.get(&k).cloned()).unwrap_or_else(|| "其他".into());
                    row(format!("- {name}（{k}，{n} 个清单里有{}）", if own { "，这次用的模板里有" } else { "" }))
                })
                .collect();
            Ok(Found::new(format!("{}的清单（{} 件）", t.name, t.total), head)
                .section("这次的清单", rows)
                .section("模板或以前的出行里有、这次清单里没有的（这次的模板里有的在前，再按出现次数）", missing))
        }
        _ => {
            let templates = packing::templates(conn)?;
            let mut rows = vec![];
            for tp in &templates {
                let items = packing::items(conn, packing::List::Template, tp.id)?;
                let inner = items_by_kind(&items, &names).into_iter().map(|r| r.text.replacen("- ", "", 1)).collect::<Vec<_>>().join("；");
                rows.push(Row { text: format!("- {}（{} 件）：{inner}", tp.name, tp.item_count), rec: Some(rec("packing", "template", tp.id, &tp.name)) });
            }
            Ok(Found::new(format!("场景模板（{} 个）", templates.len()), vec!["新出行的清单可以从模板复制。".into()]).rows(rows))
        }
    }
}

// ---------- 念念不忘 ----------

/// 今天 / 昨天 / N 天前 (a day before or on today).
pub(super) fn ago(day: &str, today: &str) -> String {
    match common::day_number(today) - common::day_number(day) {
        n if n <= 0 => "今天".into(),
        1 => "昨天".into(),
        n => format!("{n} 天前"),
    }
}

/// A note per row with when it was written (and how long ago: what it says was that day's, not today's).
pub(super) fn note_rows(conn: &Connection, list: &[notes::Note], today: &str) -> Vec<Row> {
    list.iter()
        .map(|n| {
            let body = n.content.trim().replace('\n', "\n  ");
            let body = if body.chars().count() > 600 { format!("{}…（后面略）", body.chars().take(600).collect::<String>()) } else { body };
            let at = local_minute(conn, &n.created_at);
            Row { text: format!("- {at}（{}）：{body}", ago(&at[..at.len().min(10)], today)), rec: Some(rec("notes", "note", n.id, &notes::excerpt(&n.content))) }
        })
        .collect()
}

pub(super) fn notes_view(conn: &Connection, a: &Args, today: &str) -> Result<Found, String> {
    let tag = a.str("tag").map(|t| t.trim_start_matches('#').to_string());
    let tag_text = tag.as_ref().map(|t| format!("#{t} ")).unwrap_or_default();
    match a.view(&["search", "recent", "tags"])? {
        "search" => {
            let q = a.str("keyword").ok_or("search 要填 keyword")?;
            let words: Vec<String> = q.split_whitespace().take(8).map(str::to_lowercase).collect();
            let dated = a.str("from").is_some() || a.str("to").is_some();
            let (from, to) = a.range("1900-01-01".into(), today.to_string())?;
            let f = notes::Filter { tag: tag.clone(), from: dated.then(|| from.clone()), to: dated.then(|| to.clone()), ..Default::default() };
            // any word counts; more words found first, then the newest
            let mut hits: Vec<(usize, notes::Note)> = notes::list(conn, &f)?
                .into_iter()
                .map(|n| {
                    let text = n.content.to_lowercase();
                    (words.iter().filter(|w| text.contains(w.as_str())).count(), n)
                })
                .filter(|(k, _)| *k > 0)
                .collect();
            hits.sort_by(|x, y| y.0.cmp(&x.0).then_with(|| y.1.created_at.cmp(&x.1.created_at)));
            let list: Vec<notes::Note> = hits.into_iter().map(|(_, n)| n).collect();
            let when = if dated { format!("{}，", span(&from, &to)) } else { String::new() };
            let mut head = vec![format!("{when}{tag_text}含「{}」里任意一个词的笔记 {} 条，含的词多的在前，同样多的新的在前。", words.join(" "), list.len())];
            if list.is_empty() {
                head.push("没找到：可以换几个相关的词、或者去掉时间和标签再查。".into());
            }
            Ok(Found::new(format!("「{q}」{tag_text}相关的笔记（{} 条）", list.len()), head).rows(note_rows(conn, &list, today)))
        }
        "recent" => {
            let (mut from, mut to) = a.range(common::add_days(today, -29), today.to_string())?;
            let mut list = notes::list(conn, &notes::Filter { tag: tag.clone(), from: Some(from.clone()), to: Some(to.clone()), ..Default::default() })?;
            let mut moved = None;
            // nothing in the default 30 days: the latest 30 days that have notes
            if list.is_empty() && a.str("from").is_none() && a.str("to").is_none() {
                if let Some(latest) = notes::list(conn, &notes::Filter { tag: tag.clone(), ..Default::default() })?.iter().map(|n| local_day(conn, &n.created_at)).max() {
                    moved = Some(format!("最近 30 天（{from} 至 {to}）没有笔记，下面是最近有笔记的 30 天。"));
                    (from, to) = (common::add_days(&latest, -29), latest);
                    list = notes::list(conn, &notes::Filter { tag: tag.clone(), from: Some(from.clone()), to: Some(to.clone()), ..Default::default() })?;
                }
            }
            let mut tags: BTreeMap<&str, usize> = BTreeMap::new();
            for n in &list {
                for t in &n.tags {
                    *tags.entry(t.as_str()).or_default() += 1;
                }
            }
            let mut tags: Vec<(&str, usize)> = tags.into_iter().collect();
            tags.sort_by(|x, y| y.1.cmp(&x.1).then(x.0.cmp(y.0)));
            let common_tags = tags.iter().take(10).map(|(t, n)| format!("#{t} {n}")).collect::<Vec<_>>().join("、");
            let mut head: Vec<String> = moved.into_iter().collect();
            head.push(format!(
                "{}（{from} 至 {to}）{tag_text}记了 {} 条，新的在前。这段时间用得最多的标签：{}。",
                span(&from, &to),
                list.len(),
                if common_tags.is_empty() { "没有".into() } else { common_tags }
            ));
            if list.is_empty() {
                let latest = notes::overview(conn)?.days.last().map(|d| d.day.clone());
                head.push(match latest {
                    Some(d) => format!("这段时间没有笔记；最近一条记于 {d}，可以把时间段往前放再查。"),
                    None => "还没有笔记。".into(),
                });
            }
            Ok(Found::new(format!("{}{tag_text}的笔记（{} 条）", span(&from, &to), list.len()), head).rows(note_rows(conn, &list, today)))
        }
        _ => {
            let o = notes::overview(conn)?;
            let mut tags: Vec<&notes::TagCount> = o.tags.iter().collect();
            tags.sort_by(|x, y| y.count.cmp(&x.count).then(x.tag.cmp(&y.tag)));
            let rows = tags.iter().map(|t| row(format!("- #{}：{} 条", t.tag, t.count))).collect();
            Ok(Found::new(format!("标签（{} 个）", tags.len()), vec![format!("一共 {} 条笔记，记了 {} 天；标签的数字含下一级，多的在前。", o.total, o.days.len())]).rows(rows))
        }
    }
}
