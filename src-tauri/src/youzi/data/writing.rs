//! 柚子查数据 · 见字如面、来日方长、一网打尽、五花八门 · 循序渐进: each module's views as text for the model (rules: data.rs).

use super::*;

/// An article's title as shown (「无标题」 when it has no words of its own).
pub(crate) fn article_title(t: &str) -> String {
    if t.trim().is_empty() { "无标题".into() } else { t.to_string() }
}

/// The articles `f` lists that 柚子 may read (articles.rs `readable`: never a locked one or the trash), with their text.
pub(crate) fn readable_articles(conn: &Connection, f: &articles::Filter) -> Result<Vec<(articles::Summary, String)>, String> {
    let mut texts: HashMap<i64, String> = articles::readable(conn)?.into_iter().map(|(id, _, text)| (id, text)).collect();
    Ok(articles::list(conn, f)?.into_iter().filter_map(|s| texts.remove(&s.id).map(|t| (s, t))).collect())
}

/// The plain text after the title, in one line, at most `n` characters.
pub(super) fn article_excerpt(title: &str, text: &str, n: usize) -> String {
    let plain = articles::plain_text(text);
    let mut lines = plain.lines().map(str::trim).filter(|l| !l.is_empty()).peekable();
    if lines.peek() == Some(&title.trim()) {
        lines.next();
    }
    clip(&lines.collect::<Vec<_>>().join(" "), n)
}

/// One article per row: its 编号, title, tags, when it was last changed, and `body` (else its preview).
pub(super) fn article_row(conn: &Connection, s: &articles::Summary, today: &str, body: Option<String>) -> Row {
    let title = article_title(&s.title);
    let tags: String = s.tags.iter().map(|t| format!(" #{t}")).collect();
    let day = local_day(conn, &s.updated_at);
    let marks: String = [s.pinned.then_some(" · 置顶"), s.archived.then_some(" · 归档")].into_iter().flatten().collect();
    let body = body.unwrap_or_else(|| s.preview.clone());
    let body = if body.is_empty() { String::new() } else { format!("：{body}") };
    Row { text: format!("- 编号 {}《{title}》{tags} · 改于 {day}（{}）{marks}{body}", s.id, ago(&day, today)), rec: Some(rec("articles", "article", s.id, &title)) }
}

/// The page's list a call asks for (柚子 never gets 废纸篓 or 加密的); none: every readable one, archived too.
pub(super) fn article_list(a: &Args) -> Result<(&'static str, &'static str), String> {
    Ok(match a.str("list").as_deref() {
        None => ("any", ""),
        Some("all") => ("all", "全部（不含归档）"),
        Some("pinned") => ("pinned", "置顶的"),
        Some("untagged") => ("untagged", "没标签的"),
        Some("archived") => ("archived", "归档的"),
        Some(_) => return Err("list 只能是 all / pinned / untagged / archived".into()),
    })
}

pub(super) fn articles_view(conn: &Connection, a: &Args, today: &str, budget: i64) -> Result<Found, String> {
    let tag = a.str("tag").map(|t| t.trim_start_matches('#').to_string());
    let tag_text = tag.as_ref().map(|t| format!("#{t} ")).unwrap_or_default();
    let (list, list_text) = article_list(a)?;
    let filter = |from: Option<String>, to: Option<String>| articles::Filter { view: Some(list.into()), tag: tag.clone(), from, to, ..Default::default() };
    let dated = a.str("from").is_some() || a.str("to").is_some();
    match a.view(&["search", "recent", "list", "tags", "read"])? {
        "search" => {
            let q = a.str("keyword").ok_or("search 要填 keyword")?;
            let words: Vec<String> = q.split_whitespace().take(8).map(str::to_lowercase).collect();
            let (from, to) = a.range("1900-01-01".into(), today.to_string())?;
            // any word counts; more words found first, then the latest changed; the first line with one shows where
            let mut hits: Vec<(usize, articles::Summary, Option<String>)> = readable_articles(conn, &filter(dated.then(|| from.clone()), dated.then(|| to.clone())))?
                .into_iter()
                .filter_map(|(s, text)| {
                    let plain = articles::plain_text(&text);
                    let all = format!("{}\n{plain}", s.title).to_lowercase();
                    let k = words.iter().filter(|w| all.contains(w.as_str())).count();
                    let line = plain.lines().filter(|l| l.trim() != s.title.trim()).find(|l| words.iter().any(|w| l.to_lowercase().contains(w.as_str()))).map(|l| clip(l, 120));
                    (k > 0).then_some((k, s, line))
                })
                .collect();
            hits.sort_by(|x, y| y.0.cmp(&x.0).then_with(|| y.1.updated_at.cmp(&x.1.updated_at)));
            let when = if dated { format!("{}改过的、", span(&from, &to)) } else { String::new() };
            let mut head = vec![format!("{when}{list_text}{tag_text}标题或正文含「{}」里任意一个词的文章 {} 篇，含的词多的在前；要看全文用 view read 和编号。", words.join(" "), hits.len())];
            if hits.is_empty() {
                head.push("没找到：可以换几个相关的词、或者去掉时间和标签再查。".into());
            }
            let rows = hits.iter().map(|(_, s, line)| article_row(conn, s, today, line.clone())).collect();
            Ok(Found::new(format!("「{q}」{tag_text}相关的文章（{} 篇）", hits.len()), head).rows(rows))
        }
        "recent" => {
            let (from, to) = a.range(common::add_days(today, -29), today.to_string())?;
            let mut found = readable_articles(conn, &filter(Some(from.clone()), Some(to.clone())))?;
            found.sort_by(|x, y| y.0.updated_at.cmp(&x.0.updated_at));
            let mut head = vec![format!("{}（{from} 至 {to}）改过的{list_text}{tag_text}文章 {} 篇，最近改的在前；要看全文用 view read 和编号。", span(&from, &to), found.len())];
            if found.is_empty() {
                let latest = readable_articles(conn, &filter(None, None))?.into_iter().map(|(s, _)| s.updated_at).max();
                head.push(match latest {
                    Some(t) => format!("这段时间没改过文章；最近一次改于 {}，可以把时间段往前放再查。", local_day(conn, &t)),
                    None => "还没有文章。".into(),
                });
            }
            let rows = found.iter().map(|(s, _)| article_row(conn, s, today, None)).collect();
            Ok(Found::new(format!("{}{tag_text}改过的文章（{} 篇）", span(&from, &to), found.len()), head).rows(rows))
        }
        "list" => {
            let (from, to) = a.range("1900-01-01".into(), today.to_string())?;
            let found = readable_articles(conn, &filter(dated.then(|| from.clone()), dated.then(|| to.clone())))?;
            let when = if dated { format!("{}改过的", span(&from, &to)) } else { String::new() };
            let head = vec![format!("{when}{}{tag_text}文章 {} 篇，置顶的在前，然后按最后修改排；要看全文用 view read 和编号。", if list_text.is_empty() { "全部（含归档）" } else { list_text }, found.len())];
            let rows = found.iter().map(|(s, _)| article_row(conn, s, today, None)).collect();
            Ok(Found::new(format!("{}{tag_text}文章（{} 篇）", if list_text.is_empty() { "全部" } else { list_text }, found.len()), head).rows(rows))
        }
        "tags" => {
            // like the page's tag tree (not archived), without what 柚子 may not read
            let found = readable_articles(conn, &articles::Filter { view: Some("all".into()), ..Default::default() })?;
            let mut by: BTreeMap<String, std::collections::HashSet<i64>> = BTreeMap::new();
            for (s, _) in &found {
                for t in &s.tags {
                    let mut path = String::new();
                    for seg in t.split('/') {
                        if !path.is_empty() {
                            path.push('/');
                        }
                        path.push_str(seg);
                        by.entry(path.clone()).or_default().insert(s.id);
                    }
                }
            }
            let mut tags: Vec<(String, usize)> = by.into_iter().map(|(t, ids)| (t, ids.len())).collect();
            tags.sort_by(|x, y| y.1.cmp(&x.1).then(x.0.cmp(&y.0)));
            let rows = tags.iter().map(|(t, n)| row(format!("- #{t}：{n} 篇"))).collect();
            Ok(Found::new(format!("文章的标签（{} 个）", tags.len()), vec![format!("一共 {} 篇文章（不算归档的）；标签的数字含下一级，多的在前。", found.len())]).rows(rows))
        }
        _ => {
            let id = a.int("id").ok_or("read 要填 id（结果里的编号）")?;
            let Some((s, text)) = readable_articles(conn, &articles::Filter { view: Some("any".into()), id: Some(id), ..Default::default() })?.pop() else {
                return Err(format!("没有编号 {id} 的文章（加密的、废纸篓里的读不到，也可能已经删了）"));
            };
            let title = article_title(&s.title);
            let tags: String = s.tags.iter().map(|t| format!(" #{t}")).collect();
            let marks: String = [s.pinned.then_some(" · 置顶"), s.archived.then_some(" · 归档")].into_iter().flatten().collect();
            let mut head = vec![format!("编号 {id}《{title}》{tags} · 写于 {} · 改于 {}{marks}", local_minute(conn, &s.created_at), local_minute(conn, &s.updated_at))];
            let lines: Vec<&str> = text.lines().collect();
            let total = lines.len();
            let start = (a.int("start").unwrap_or(1).max(1) as usize).min(total.max(1));
            // from `start` while it fits, room kept for the last line
            let est = super::super::context::estimate;
            let mut used = est(&head[0]) + 120;
            let mut body: Vec<String> = vec![];
            for l in lines.iter().skip(start - 1) {
                let cost = est(l) + 1;
                if used + cost > budget {
                    if body.is_empty() {
                        body.push(format!("{}……（这一行后面略）", l.chars().take((budget - used).max(100) as usize).collect::<String>()));
                    }
                    break;
                }
                used += cost;
                body.push(l.to_string());
            }
            let end = start - 1 + body.len();
            if total == 0 {
                head.push("正文是空的。".into());
            } else {
                head.push(format!("正文（Markdown，第 {start}～{end} 行，共 {total} 行）：\n{}", body.join("\n")));
            }
            let tail = if end < total { format!("……后面还有 {} 行没读：接着读用 view read、id {id}、start {}。", total - end, end + 1) } else { "（全文到这里）".into() };
            Ok(Found::new(format!("读《{title}》"), head).rows(vec![Row { text: tail, rec: Some(rec("articles", "article", s.id, &title)) }]))
        }
    }
}

/// 年度总结: the readable articles written in [from, to] (新写), and older ones last changed in it (改了), by day:
/// (day, line).
pub(super) fn articles_between(conn: &Connection, from: &str, to: &str) -> Result<Vec<(String, String)>, String> {
    let mut out = vec![];
    for (s, text) in readable_articles(conn, &articles::Filter { view: Some("any".into()), ..Default::default() })? {
        let (made, changed) = (local_day(conn, &s.created_at), local_day(conn, &s.updated_at));
        let (day, what) = if made.as_str() >= from && made.as_str() <= to {
            (made, "新写".to_string())
        } else if made.as_str() < from && changed.as_str() >= from && changed.as_str() <= to {
            (changed, format!("改了（写于 {made}）"))
        } else {
            continue;
        };
        let title = article_title(&s.title);
        let tags: String = s.tags.iter().map(|t| format!(" #{t}")).collect();
        let excerpt = article_excerpt(&s.title, &text, 200);
        out.push((day.clone(), format!("- {} {what}《{title}》{tags}{}", &day[5..], if excerpt.is_empty() { String::new() } else { format!("：{excerpt}") })));
    }
    out.sort();
    Ok(out)
}

/// 写下的字 (Atlas, Tabloid 1.1.1): the readable articles (never a locked one or the trash) written in a year, by the
/// day they were made. Tags: 主标签 is the part before the first `/`, 子标签 the next part; an article counts once in each.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct YearWriting {
    pub n: i64,
    /// Characters of the plain text, whitespace not counted.
    pub chars: i64,
    /// Last year up to the same day (None: nothing written then).
    pub last: Option<WritingCount>,
    pub untagged: i64,
    pub months: Vec<i64>,
    /// Most articles first.
    pub tags: Vec<WritingTag>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WritingCount {
    pub n: i64,
    pub chars: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WritingTag {
    pub name: String,
    pub n: i64,
    pub kids: Vec<WritingCountOf>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WritingCountOf {
    pub name: String,
    pub n: i64,
}

/// An article written in the year: its plain text is for picking a line from (never stored with the Atlas).
#[derive(Debug, Clone, PartialEq)]
pub struct Written {
    pub id: i64,
    pub day: String,
    pub title: String,
    pub tags: Vec<String>,
    pub text: String,
}

/// The year's 写下的字 (None when nothing was written in [from, to]) and the articles, oldest first.
pub(crate) fn year_writing(conn: &Connection, from: &str, to: &str) -> Result<(Option<YearWriting>, Vec<Written>), String> {
    let year: i64 = from[..4].parse().unwrap_or(1970);
    let (last_from, last_to) = (format!("{}{}", year - 1, &from[4..]), format!("{}{}", year - 1, &to[4..]));
    let mut mine = vec![];
    let mut last = WritingCount::default();
    for (s, content) in readable_articles(conn, &articles::Filter { view: Some("any".into()), ..Default::default() })? {
        let day = local_day(conn, &s.created_at);
        let text = articles::plain_text(&content);
        let chars = text.chars().filter(|c| !c.is_whitespace()).count() as i64;
        if day.as_str() >= from && day.as_str() <= to {
            mine.push((Written { id: s.id, day, title: article_title(&s.title), tags: s.tags.clone(), text }, chars));
        } else if day.as_str() >= last_from.as_str() && day.as_str() <= last_to.as_str() {
            last.n += 1;
            last.chars += chars;
        }
    }
    if mine.is_empty() {
        return Ok((None, vec![]));
    }
    mine.sort_by(|a, b| a.0.day.cmp(&b.0.day).then(a.0.id.cmp(&b.0.id)));
    let mut w = YearWriting { n: mine.len() as i64, last: (last.n > 0).then_some(last), months: vec![0; 12], ..Default::default() };
    let mut tags: BTreeMap<String, (i64, BTreeMap<String, i64>)> = BTreeMap::new();
    for (a, chars) in &mine {
        w.chars += chars;
        w.months[a.day[5..7].parse::<usize>().unwrap_or(1).clamp(1, 12) - 1] += 1;
        if a.tags.is_empty() {
            w.untagged += 1;
        }
        let mut mains = std::collections::HashSet::new();
        let mut kids = std::collections::HashSet::new();
        for t in &a.tags {
            let mut parts = t.split('/').map(str::trim).filter(|p| !p.is_empty());
            let Some(main) = parts.next() else { continue };
            let e = tags.entry(main.to_string()).or_default();
            if mains.insert(main.to_string()) {
                e.0 += 1;
            }
            if let Some(kid) = parts.next() {
                if kids.insert((main.to_string(), kid.to_string())) {
                    *e.1.entry(kid.to_string()).or_default() += 1;
                }
            }
        }
    }
    let mut list: Vec<WritingTag> = tags
        .into_iter()
        .map(|(name, (n, kids))| {
            let mut kids: Vec<WritingCountOf> = kids.into_iter().map(|(name, n)| WritingCountOf { name, n }).collect();
            kids.sort_by(|a, b| b.n.cmp(&a.n).then(a.name.cmp(&b.name)));
            WritingTag { name, n, kids }
        })
        .collect();
    list.sort_by(|a, b| b.n.cmp(&a.n).then(a.name.cmp(&b.name)));
    w.tags = list;
    Ok((Some(w), mine.into_iter().map(|(a, _)| a).collect()))
}

// ---------- 来日方长 ----------

pub(super) fn remind_text(r: &[i64]) -> String {
    if r.is_empty() {
        return String::new();
    }
    let leads: Vec<String> = r.iter().map(|n| if *n == 0 { "当天".into() } else { format!("提前 {n} 天") }).collect();
    format!("{}提醒", leads.join("、"))
}

/// One day, on one line. 证件: name and expiry only (its note never goes to 柚子).
pub(super) fn day_bits(d: &days::Day) -> Vec<String> {
    let date = match (d.kind, d.date.strip_prefix("--")) {
        (_, Some(m)) => format!("每年 {}（不知道哪年）", md(&format!("0000-{m}"))),
        (days::Kind::Document, None) => format!("{} 到期", d.date),
        (days::Kind::Birthday, None) => format!("{} 出生", d.date),
        _ => d.date.clone(),
    };
    let repeat = match (d.kind, d.repeat) {
        (days::Kind::Day, days::Repeat::Year) => "每年",
        (days::Kind::Day, days::Repeat::Month) => "每月",
        (days::Kind::Day, days::Repeat::Week) => "每周",
        _ => "",
    };
    let next = if d.next != d.date { format!("下一次 {}", d.next) } else { String::new() };
    let nth = match (d.kind, d.nth) {
        (days::Kind::Birthday, Some(n)) => format!("满 {n} 岁"),
        (_, Some(n)) => format!("第 {n} 周年"),
        _ => String::new(),
    };
    let mut bits = vec![d.kind.label().to_string(), date, repeat.into(), next, days::when(d), nth, remind_text(&d.remind), if d.pinned { "置顶".into() } else { String::new() }];
    if d.kind != days::Kind::Document {
        bits.push(d.note.as_deref().map(|n| format!("备注：{}", clip(n, 200))).unwrap_or_default());
    }
    if d.kind == days::Kind::Birthday {
        bits.push(d.ideas.as_deref().map(|n| format!("礼物点子：{}", clip(n, 200))).unwrap_or_default());
        bits.push(if d.gifts.is_empty() { String::new() } else { format!("送过：{}", d.gifts.iter().take(10).map(|g| format!("{} {}", g.year, clip(&g.gift, 30))).collect::<Vec<_>>().join("、")) });
    }
    bits
}

pub(super) fn day_row(d: &days::Day) -> Row {
    Row { text: format!("- {}：{}", d.name, join_bits(day_bits(d))), rec: Some(rec("days", "day", d.id, &d.name)) }
}

pub(super) fn days_view(conn: &Connection, a: &Args, today: &str) -> Result<Found, String> {
    let all = days::list(conn, today)?;
    match a.view(&["soon", "list"])? {
        "soon" => {
            let until = 60;
            let (now, later): (Vec<&days::Day>, Vec<&days::Day>) = all.iter().filter(|d| d.soon || (0..=until).contains(&d.days)).partition(|d| d.soon);
            let head = vec![format!("今天 {today}。「快到的」是已经到了提前提醒天数的（首页也在提醒）和过期的证件。")];
            Ok(Found::new(format!("快到的日子（{} 个）", now.len()), head)
                .section("快到的", now.into_iter().map(day_row).collect())
                .section(&format!("接下来 {until} 天里的其他日子"), later.into_iter().map(day_row).collect()))
        }
        _ => {
            let kind = a.str("kind").map(|k| days::Kind::parse(&k).ok_or("kind 只能是 day / birthday / document")).transpose()?;
            let word = a.str("keyword").map(|w| w.to_lowercase());
            let hit = |d: &days::Day| {
                let Some(w) = &word else { return true };
                let mut hay = vec![d.name.clone()];
                if d.kind != days::Kind::Document {
                    hay.extend(d.note.clone());
                    hay.extend(d.ideas.clone());
                    hay.extend(d.gifts.iter().map(|g| g.gift.clone()));
                }
                hay.join("\n").to_lowercase().contains(w.as_str())
            };
            let list: Vec<&days::Day> = all.iter().filter(|d| kind.is_none_or(|k| d.kind == k) && hit(d)).collect();
            let what = kind.map_or("日子", |k| k.label());
            let head = vec![format!("今天 {today}。{what} {} 个：过期的证件在前，再按还有几天，已经过去的放最后。", list.len())];
            Ok(Found::new(format!("{what}（{} 个）", list.len()), head).rows(list.into_iter().map(day_row).collect()))
        }
    }
}

// ---------- 一网打尽 ----------

pub(super) fn bookmark_row(b: &bookmarks::Bookmark, path: &[&str], indent: bool) -> Row {
    let at = if indent || path.is_empty() { String::new() } else { format!("（在 {}）", path.join(" / ")) };
    let pad = if indent { "  ".repeat(path.len()) } else { String::new() };
    if b.is_folder() {
        Row { text: format!("{pad}- 文件夹「{}」{at}", b.title), rec: Some(rec("bookmarks", "bookmark", b.id, &b.title)) }
    } else {
        Row { text: format!("{pad}- {}：{}{at}{}", b.title, b.url, if b.on_home { "（放首页）" } else { "" }), rec: Some(rec("bookmarks", "bookmark", b.id, &b.title)) }
    }
}

pub(super) fn bookmarks_view(conn: &Connection, a: &Args) -> Result<Found, String> {
    let all = bookmarks::list(conn)?;
    let rows = bookmarks::in_order(&all);
    let links = all.iter().filter(|b| !b.is_folder()).count();
    match a.view(&["tree", "search"])? {
        "search" => {
            let words: Vec<String> = a.str("keyword").ok_or("search 要写 keyword")?.to_lowercase().split_whitespace().map(str::to_string).collect();
            let hits: Vec<Row> = rows
                .iter()
                .filter(|(b, p)| {
                    let hay = format!("{} {} {}", b.title, b.url, p.join(" ")).to_lowercase();
                    words.iter().all(|w| hay.contains(w.as_str()))
                })
                .map(|(b, p)| bookmark_row(b, p, false))
                .collect();
            Ok(Found::new(format!("找网址（{} 条）", hits.len()), vec![format!("名称、网址或所在文件夹里有「{}」的，按收藏夹里的顺序：", words.join(" "))]).rows(hits))
        }
        _ => {
            let head = vec![format!("{} 个文件夹、{links} 个网址，按文件夹分层（缩进是在上面那个文件夹里）：", all.len() - links)];
            Ok(Found::new(format!("全部网址（{links} 个）"), head).rows(rows.iter().map(|(b, p)| bookmark_row(b, p, true)).collect()))
        }
    }
}

// ---------- 五花八门 · 循序渐进 ----------

/// One tool over every made module of `t`: hidden ones aren't there, ones this cloud model may not
/// get are named (the answer starts with the sentence).
pub(super) fn made_run(conn: &Connection, access: &Access, t: Template, arguments: &str, today: &str, budget: i64, tags: Tags) -> Answer {
    let label = t.label();
    let mine = access.made_offered(t);
    let refused: Vec<&str> = mine.iter().filter(|m| access.check_made(&m.key).is_err()).map(|m| m.name.as_str()).collect();
    let readable: Vec<&Made> = mine.iter().copied().filter(|m| access.check_made(&m.key).is_ok()).collect();
    let answer = |state: &'static str, l: String, text: String| Answer { module: Some(t.as_str().into()), label: l, state, text, records: vec![] };
    if mine.is_empty() {
        return answer("blocked", format!("{label} · 没有能读的"), format!("没有查：还没有用{label}建的模块，或者都在模块坞里隐藏了。"));
    }
    let sentence = cloud_sentence(&refused);
    if readable.is_empty() {
        return answer("blocked", format!("{label} · 不发给云端，没看"), format!("没有查：这些数据不发给云端模型。请在回答开头写明「{sentence}」。"));
    }
    let found = Args::parse(arguments).and_then(|a| match t {
        Template::List => lists_view(conn, &a, &readable),
        Template::Progress => progress_view(conn, &a, &readable, today),
    });
    match found {
        Ok((mut f, key)) => {
            if !refused.is_empty() {
                f.head.insert(0, format!("{}的数据不发给云端模型，没有查。请在回答开头写明「{sentence}」。", refused.join("、")));
            }
            let l = format!("{label} · {}", f.label);
            let (text, records) = f.render_as(budget.min(MAX_RESULT), tags);
            Answer { module: Some(key.unwrap_or_else(|| t.as_str().into())), label: l, state: "ok", text, records }
        }
        Err(e) => answer("failed", format!("{label} · 没查成"), format!("没查成：{e}")),
    }
}

/// The made module whose name contains `word` (the only one when there's no word).
pub(super) fn pick_made<'a>(readable: &[&'a Made], word: Option<String>, what: &str) -> Result<&'a Made, String> {
    let names = readable.iter().map(|m| m.name.as_str()).collect::<Vec<_>>().join("、");
    match word.map(|w| w.to_lowercase()) {
        Some(w) => readable.iter().find(|m| m.name.to_lowercase().contains(&w) || w.contains(&m.name.to_lowercase())).copied().ok_or_else(|| format!("没有名字含「{w}」的{what}（有：{names}）")),
        None if readable.len() == 1 => Ok(readable[0]),
        None => Err(format!("要说是哪个{what}（有：{names}）")),
    }
}

pub(super) fn field_text(f: &lists::Field) -> String {
    match f.kind {
        lists::FieldType::Select | lists::FieldType::Multi if !f.options.is_empty() => format!("{}（{}：{}）", f.name, f.kind.label(), f.options.join("、")),
        _ => format!("{}（{}）", f.name, f.kind.label()),
    }
}

pub(super) fn item_line(it: &lists::Item, fs: &[lists::Field]) -> String {
    let bits: Vec<String> = fs
        .iter()
        .filter_map(|f| it.values.get(&f.id.to_string()).map(|v| {
            let text = lists::value_text(f, v);
            format!("{} {}", f.name, if f.kind == lists::FieldType::LongText { clip(&text, 300) } else { text })
        }))
        .collect();
    if bits.is_empty() { format!("- {}", it.name) } else { format!("- {}：{}", it.name, bits.join(" · ")) }
}

pub(super) fn lists_view(conn: &Connection, a: &Args, readable: &[&Made]) -> Result<(Found, Option<String>), String> {
    match a.view(&["lists", "items"])? {
        "lists" => {
            let mut rows = vec![];
            for m in readable {
                let id = custom::parse_key(&m.key).map_or(0, |k| k.1);
                let fs = lists::fields(conn, id)?;
                let n = lists::items(conn, id)?.len();
                let fields = if fs.is_empty() { "只有名称".to_string() } else { format!("名称、{}", fs.iter().map(field_text).collect::<Vec<_>>().join("、")) };
                rows.push(row(format!("- {}（{n} 条）：字段 {fields}", m.name)));
            }
            Ok((Found::new(format!("清单（{} 个）", readable.len()), vec!["要看某个清单的条目用 view items。".into()]).rows(rows), None))
        }
        _ => {
            let m = pick_made(readable, a.str("list"), "清单")?;
            let id = custom::parse_key(&m.key).map_or(0, |k| k.1);
            let fs = lists::fields(conn, id)?;
            let word = a.str("keyword").map(|w| w.to_lowercase());
            let all = lists::items(conn, id)?;
            let hit = |it: &lists::Item| {
                word.as_ref().is_none_or(|w| {
                    let mut hay = it.name.to_lowercase();
                    for f in &fs {
                        if let Some(v) = it.values.get(&f.id.to_string()) {
                            hay.push('\n');
                            hay.push_str(&lists::value_text(f, v).to_lowercase());
                        }
                    }
                    hay.contains(w.as_str())
                })
            };
            let list: Vec<&lists::Item> = all.iter().filter(|it| hit(it)).collect();
            let rows = list.iter().map(|it| Row { text: item_line(it, &fs), rec: Some(rec(&m.key, "list_item", it.id, &it.name)) }).collect();
            let head = vec![format!(
                "{}：{} 条{}，按清单里的顺序。字段：{}。没写的字段是没填。",
                m.name,
                list.len(),
                word.as_ref().map(|w| format!("含「{w}」")).unwrap_or_default(),
                if fs.is_empty() { "只有名称".to_string() } else { fs.iter().map(field_text).collect::<Vec<_>>().join("、") }
            )];
            Ok((Found::new(format!("{}（{} 条）", m.name, list.len()), head).rows(rows), Some(m.key.clone())))
        }
    }
}

pub(super) fn plesson_title(l: &progress::Lesson) -> String {
    format!("{}{}", l.code.as_deref().map(|c| format!("{c} ")).unwrap_or_default(), l.title)
}

pub(super) fn progress_view(conn: &Connection, a: &Args, readable: &[&Made], today: &str) -> Result<(Found, Option<String>), String> {
    let words_of = |m: &Made| custom::get(conn, custom::parse_key(&m.key).map_or(0, |k| k.1)).map(|c| (c.course_word, c.lesson_word));
    match a.view(&["overview", "lessons"])? {
        "overview" => {
            let mut sections = vec![];
            for m in readable {
                let (cw, lw) = words_of(m)?;
                let mut rows = vec![];
                for c in progress::courses(conn, custom::parse_key(&m.key).map_or(0, |k| k.1))? {
                    let ls = progress::lessons(conn, c.id)?;
                    let next = progress::next(&ls).map(|l| format!("；下一{lw} {}", plesson_title(l))).unwrap_or_default();
                    let doing = if c.doing > 0 { format!("，进行中 {}", c.doing) } else { String::new() };
                    let pace = pace_words(&progress::pace(&ls, today), &lw, "完成");
                    rows.push(Row { text: format!("- {}：完成 {} / {} {lw}{doing}{next}；{pace}", c.name, c.done, c.total), rec: Some(rec(&m.key, "progress_course", c.id, &c.name)) });
                }
                sections.push((format!("{}（{cw} → {lw}）", m.name), rows));
            }
            let mut f = Found::new(format!("进度（{} 个）", readable.len()), vec![format!("今天 {today}。")]);
            for (title, rows) in sections {
                f = f.section(&title, rows);
            }
            Ok((f, None))
        }
        _ => {
            let w = a.str("name").map(|w| w.to_lowercase()).ok_or("lessons 要填 name")?;
            let status = a.str("status").map(|s| Mark::parse(&s).filter(|s| *s != Mark::Unmarked).ok_or("status 只能是 todo / doing / done")).transpose()?;
            let mut all = vec![];
            for m in readable {
                for c in progress::courses(conn, custom::parse_key(&m.key).map_or(0, |k| k.1))? {
                    all.push((*m, c));
                }
            }
            let (m, c) = all
                .iter()
                .find(|(_, c)| c.name.to_lowercase().contains(&w))
                .or_else(|| all.iter().find(|(m, c)| format!("{} {}", m.name, c.name).to_lowercase().contains(&w) || w.contains(&c.name.to_lowercase())))
                .ok_or_else(|| format!("没有名字含「{w}」的一项（有：{}）", all.iter().map(|(m, c)| format!("{} · {}", m.name, c.name)).collect::<Vec<_>>().join("、")))?;
            let (_, lw) = words_of(m)?;
            let ls = progress::lessons(conn, c.id)?;
            let kind_names = kinds::name_map(conn, &m.key)?;
            let shown: Vec<&progress::Lesson> = ls.iter().filter(|l| status.is_none_or(|s| l.status == s)).collect();
            let rows = shown
                .iter()
                .map(|l| {
                    let done = l.finished_month.as_deref().filter(|_| l.status == Mark::Done).map(|mo| format!("（{mo}）")).unwrap_or_default();
                    let note = l.note.as_deref().map(|n| format!(" · 备注：{}", clip(n, 80))).unwrap_or_default();
                    let kind = l.kind_id.and_then(|k| kind_names.get(&k)).map(|k| format!("（{k}）")).unwrap_or_default();
                    Row { text: format!("- {}{kind}：{}{done}{note}", plesson_title(l), lesson_status(l.status)), rec: Some(Rec { parent: Some(c.id), ..rec(&m.key, "progress_lesson", l.id, &plesson_title(l)) }) }
                })
                .collect();
            let head = vec![format!("{} · {}：完成 {} / {} {lw}，按顺序列出{}。", m.name, c.name, c.done, c.total, status.map(|s| format!("{}的", lesson_status(s))).unwrap_or_default())];
            Ok((Found::new(format!("{} · {}（{} {lw}）", m.name, c.name, shown.len()), head).rows(rows), Some(m.key.clone())))
        }
    }
}
