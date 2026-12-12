//! 玩物有志 and the made modules, a year of each (年度总结 and Atlas share them).

use super::*;

/// A game gone through this year (玩物有志): the first time (`finished_year`) or again (`game_replays`, a 周目).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YearGame {
    /// `game:3`
    pub key: String,
    pub title: String,
    pub platform: Option<String>,
    /// 类型
    pub kind: Option<String>,
    /// The best of its ratings this year (the first time's, a 周目's).
    pub rating: Option<i64>,
    /// Times through up to this year (1 = once; 2 = 二周目 …).
    pub runs: i64,
}

pub(super) const GAMES_DONE: &str = "(g.status = 'done' AND g.finished_year = ?1) OR EXISTS (SELECT 1 FROM game_replays r WHERE r.game_id = g.id AND r.year = ?1)";

/// The games gone through in `year`, in the order they were added (a game has a year, not a day).
pub fn year_games(conn: &Connection, year: &str) -> Result<Vec<YearGame>, String> {
    let sql = format!(
        "SELECT g.id, g.title, p.name, k.name, max(coalesce(g.rating, 0), coalesce((SELECT max(r.rating) FROM game_replays r WHERE r.game_id = g.id AND r.year = ?1), 0)),
                1 + (SELECT count(*) FROM game_replays r WHERE r.game_id = g.id AND (r.year IS NULL OR r.year <= ?1))
         FROM games g LEFT JOIN kinds p ON p.id = g.platform_id LEFT JOIN kinds k ON k.id = g.kind_id
         WHERE {GAMES_DONE} ORDER BY g.id"
    );
    rows(conn, &sql, [year], |r| {
        let rating: i64 = r.get(4)?;
        Ok(YearGame { key: format!("game:{}", r.get::<_, i64>(0)?), title: r.get(1)?, platform: r.get(2)?, kind: r.get(3)?, rating: (rating > 0).then_some(rating), runs: r.get(5)? })
    })
}

/// How many games were gone through in `year`.
pub fn games_done(conn: &Connection, year: &str) -> Result<i64, String> {
    conn.query_row(&format!("SELECT count(*) FROM games g WHERE {GAMES_DONE}"), [year], |r| r.get(0)).map_err(common::err)
}

/// 二周目、三周目… (`runs` ≥ 2).
pub fn run_name(runs: i64) -> String {
    const NAMES: [&str; 9] = ["", "", "二", "三", "四", "五", "六", "七", "八"];
    NAMES.get(runs as usize).filter(|n| !n.is_empty()).map_or_else(|| format!("{runs} 周目"), |n| format!("{n}周目"))
}

/// A made module's year (五花八门 / 循序渐进), read by its own rules:
/// - 五花八门: an item belongs to the year of its first 年份 field, or (no such field) the day it was added;
///   `months` count by the day added (only the ones added in the year).
/// - 循序渐进: lessons done in the year (完成月份); a course is listed when some of it was done in the year.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct YearMade {
    /// `list/3`
    pub key: String,
    pub name: String,
    /// `list` / `progress`
    pub template: String,
    pub icon: String,
    /// 循序渐进's names of its two levels (课程 / 课节).
    pub course_word: String,
    pub lesson_word: String,
    pub fields: Vec<MadeField>,
    /// This year's items (五花八门), at most `MADE_ITEMS`.
    pub items: Vec<MadeItem>,
    pub courses: Vec<MadeCourse>,
    /// Items added / lessons done each month.
    pub months: Vec<i64>,
    /// This year's items / lessons done; last year's (to the same day when the year isn't over; by 年份 a whole year).
    pub n: i64,
    pub last: i64,
    /// What can be quoted: an item's 长文字, a done lesson's 备注.
    pub quotes: Vec<MadeQuote>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MadeField {
    pub name: String,
    /// lists.rs FieldType (`text`, `number`, `year`, `select`, `multi`, `rating` …)
    pub kind: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MadeItem {
    /// `list/3:41`
    pub key: String,
    pub title: String,
    /// The day it was added.
    pub day: Option<String>,
    /// By field name: as stored (单选 a name, 多选 names, 评分 1–5, 数字 a number …).
    pub values: serde_json::Map<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MadeCourse {
    /// `progress/2:21`
    pub key: String,
    pub name: String,
    /// Lessons done in all, of `total`; `year` of them this year.
    pub done: i64,
    pub total: i64,
    pub year: i64,
    /// YYYY-MM of its last lesson, when that was this year and all of it is done.
    pub finished: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MadeQuote {
    /// What it opens: the item, or the lesson's course.
    pub key: String,
    pub text: String,
    /// 「备注 · 江边的小窗咖啡」
    pub from: String,
}

/// Items a made module keeps for the year (the count goes on).
pub const MADE_ITEMS: usize = 200;
/// Quotes offered per module; their characters.
pub(super) const MADE_QUOTES: usize = 12;
pub(super) const QUOTE_CHARS: usize = 60;

/// Every made module `access` may read with something in [from, to] (`year`'s), oldest first.
pub fn year_made(conn: &Connection, access: &Access, year: &str, from: &str, to: &str) -> Result<Vec<YearMade>, String> {
    let prev = (year.parse::<i64>().unwrap_or(1971) - 1).to_string();
    let (pfrom, pto) = (format!("{prev}-01-01"), format!("{prev}{}", &to[4..]));
    let mut out = vec![];
    for m in custom::all(conn)? {
        if !access.allows(&m.key) {
            continue;
        }
        let mut y = YearMade { key: m.key.clone(), name: m.name.clone(), template: m.template.as_str().into(), icon: m.icon.clone(), course_word: m.course_word.clone(), lesson_word: m.lesson_word.clone(), months: vec![0; 12], ..Default::default() };
        let month = |d: &str| d[5..7].parse::<usize>().ok().filter(|x| (1..=12).contains(x)).map(|x| x - 1);
        match m.template {
            Template::List => {
                let fs = lists::fields(conn, m.id)?;
                y.fields = fs.iter().map(|f| MadeField { name: f.name.clone(), kind: f.kind.as_str().into() }).collect();
                let year_field = fs.iter().find(|f| f.kind == lists::FieldType::Year);
                for it in lists::items(conn, m.id)? {
                    let day = local_day(conn, &it.created_at);
                    let by_field = year_field.and_then(|f| it.values.get(&f.id.to_string())).and_then(Value::as_str);
                    let (mine, last) = match (year_field, by_field) {
                        (Some(_), Some(v)) => (v == year, v == prev),
                        (Some(_), None) => (false, false),
                        (None, _) => (day.as_str() >= from && day.as_str() <= to, day.as_str() >= pfrom.as_str() && day.as_str() <= pto.as_str()),
                    };
                    y.last += last as i64;
                    if !mine {
                        continue;
                    }
                    y.n += 1;
                    if day.starts_with(year) {
                        if let Some(i) = month(&day) {
                            y.months[i] += 1;
                        }
                    }
                    let key = format!("{}:{}", m.key, it.id);
                    for f in fs.iter().filter(|f| f.kind == lists::FieldType::LongText) {
                        if let Some(t) = it.values.get(&f.id.to_string()).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()) {
                            if y.quotes.len() < MADE_QUOTES {
                                y.quotes.push(MadeQuote { key: key.clone(), text: clip(t, QUOTE_CHARS), from: format!("{} · {}", f.name, it.name) });
                            }
                        }
                    }
                    if y.items.len() < MADE_ITEMS {
                        let values = fs.iter().filter_map(|f| it.values.get(&f.id.to_string()).map(|v| (f.name.clone(), v.clone()))).collect();
                        y.items.push(MadeItem { key, title: it.name.clone(), day: Some(day), values });
                    }
                }
            }
            Template::Progress => {
                let (ym0, ym1, pm0, pm1) = (&from[..7], &to[..7], &pfrom[..7], &pto[..7]);
                for c in progress::courses(conn, m.id)? {
                    let ls = progress::lessons(conn, c.id)?;
                    let done: Vec<&progress::Lesson> = ls.iter().filter(|l| l.status == Mark::Done).collect();
                    let this: Vec<&&progress::Lesson> = done.iter().filter(|l| l.finished_month.as_deref().is_some_and(|f| f >= ym0 && f <= ym1)).collect();
                    y.last += done.iter().filter(|l| l.finished_month.as_deref().is_some_and(|f| f >= pm0 && f <= pm1)).count() as i64;
                    if this.is_empty() {
                        continue;
                    }
                    let key = format!("{}:{}", m.key, c.id);
                    for l in &this {
                        if let Some(i) = l.finished_month.as_deref().and_then(|f| f[5..7].parse::<usize>().ok()).filter(|x| (1..=12).contains(x)) {
                            y.months[i - 1] += 1;
                        }
                        if let Some(t) = l.note.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
                            if y.quotes.len() < MADE_QUOTES {
                                let title = [l.code.as_deref(), Some(l.title.as_str())].into_iter().flatten().collect::<Vec<_>>().join(" ");
                                y.quotes.push(MadeQuote { key: key.clone(), text: clip(t, QUOTE_CHARS), from: format!("{} · {}", c.name, title) });
                            }
                        }
                    }
                    let last_month = done.iter().filter_map(|l| l.finished_month.clone()).max();
                    let finished = (done.len() == ls.len() && !ls.is_empty()).then_some(last_month).flatten().filter(|f| f.as_str() >= ym0 && f.as_str() <= ym1);
                    y.n += this.len() as i64;
                    y.courses.push(MadeCourse { key, name: c.name.clone(), done: done.len() as i64, total: ls.len() as i64, year: this.len() as i64, finished });
                }
            }
        }
        if y.n > 0 {
            out.push(y);
        }
    }
    Ok(out)
}

/// A made module's year for 年度总结.
pub(super) fn made_text(y: &YearMade) -> String {
    let unit = if y.template == "progress" { y.lesson_word.as_str() } else { "条" };
    let head = format!("【{} · {}】这一年{} {} {unit}（去年 {} {unit}）", if y.template == "progress" { "循序渐进" } else { "五花八门" }, y.name, if y.template == "progress" { "学完" } else { "记了" }, y.n, y.last);
    let lines: Vec<String> = if y.template == "progress" {
        y.courses.iter().map(|c| format!("- {}：这一年学完 {} {unit}，一共 {} / {} {unit}{}", c.name, c.year, c.done, c.total, c.finished.as_deref().map(|f| format!("（{} 月学完）", f[5..7].trim_start_matches('0'))).unwrap_or_default())).collect()
    } else {
        y.items
            .iter()
            .take(30)
            .map(|it| {
                let bits: Vec<String> = y
                    .fields
                    .iter()
                    .filter_map(|f| it.values.get(&f.name).map(|v| (f, v)))
                    .map(|(f, v)| {
                        let t = match v {
                            Value::Array(xs) => xs.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("、"),
                            Value::String(s) => clip(s, 60),
                            Value::Bool(_) => "是".into(),
                            Value::Number(n) if f.kind == "rating" => "★".repeat(n.as_u64().unwrap_or(0) as usize),
                            v => v.to_string(),
                        };
                        format!("{} {t}", f.name)
                    })
                    .collect();
                format!("- {}{}", it.title, if bits.is_empty() { String::new() } else { format!("：{}", bits.join("，")) })
            })
            .collect()
    };
    let more = if y.template == "list" && y.n as usize > lines.len() { format!("\n（还有 {} 条没列出）", y.n as usize - lines.len()) } else { String::new() };
    format!("{head}\n{}{more}", lines.join("\n"))
}

/// 玩物有志 and the made modules for 年度总结 (`year_part`).
pub(super) fn year_more(conn: &Connection, access: &Access, year: &str, from: &str, to: &str) -> Result<Vec<String>, String> {
    let mut out = vec![];
    if shown(access, "games") {
        let games = year_games(conn, year)?;
        let last = games_done(conn, &(year.parse::<i64>().unwrap_or(1971) - 1).to_string())?;
        out.push(if games.is_empty() {
            "【玩物有志】这一年没有通关的游戏".into()
        } else {
            let lines: Vec<String> = games
                .iter()
                .map(|g| {
                    let bits: Vec<String> = [g.platform.clone(), g.kind.clone(), g.rating.map(|n| format!("{n} 星")), (g.runs >= 2).then(|| run_name(g.runs))].into_iter().flatten().collect();
                    format!("- 《{}》{}", g.title, if bits.is_empty() { String::new() } else { format!("（{}）", bits.join("，")) })
                })
                .collect();
            format!("【玩物有志 · 这一年通关 {} 个】（去年 {last} 个）\n{}", games.len(), lines.join("\n"))
        });
    }
    out.extend(year_made(conn, access, year, from, to)?.iter().map(made_text));
    Ok(out)
}

/// A number 年度总结 states (Rust counts, the model only copies).
#[derive(Debug, Clone, PartialEq)]
pub struct Count {
    pub label: &'static str,
    pub unit: &'static str,
    pub n: i64,
}

/// The year's numbers over [from, to] (a whole year, or up to today for one not over yet).
pub fn year_counts(conn: &Connection, access: &Access, from: &str, to: &str) -> Result<Vec<Count>, String> {
    let c = |label, unit, n| Count { label, unit, n };
    let mut out = vec![];
    if shown(access, "notes") {
        let (n, chars, days): (i64, i64, i64) = conn
            .query_row(
                "SELECT count(*), coalesce(sum(length(content)), 0), count(DISTINCT date(created_at, 'localtime')) FROM notes WHERE date(created_at, 'localtime') BETWEEN ?1 AND ?2",
                [from, to],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(common::err)?;
        out.extend([c("笔记", "条", n), c("笔记的字数", "字", chars), c("写了笔记的日子", "天", days)]);
    }
    if shown(access, "articles") {
        // written in the span (readable ones), their words as the text reads (marks off)
        let made: Vec<String> = readable_articles(conn, &articles::Filter { view: Some("any".into()), ..Default::default() })?
            .into_iter()
            .filter(|(s, _)| (from..=to).contains(&local_day(conn, &s.created_at).as_str()))
            .map(|(_, text)| text)
            .collect();
        let words: usize = made.iter().map(|t| articles::plain_text(t).chars().filter(|c| !c.is_whitespace()).count()).sum();
        out.extend([c("新写的文章", "篇", made.len() as i64), c("新写的文章的字数", "字", words as i64)]);
    }
    if shown(access, "todo") {
        let done = todo::done_between(conn, from, to)?.len() as i64;
        let goals: i64 = conn.query_row("SELECT count(*) FROM todo_goals WHERE status = 'done' AND end_date BETWEEN ?1 AND ?2", [from, to], |r| r.get(0)).map_err(common::err)?;
        let checkins: i64 = todo::checkins_between(conn, from, to)?.iter().map(|c| c.days).sum();
        out.extend([c("做完的事", "件", done), c("做完的目标", "个", goals), c("打卡", "天", checkins)]);
    }
    let year = &from[..4];
    // books / films keep only the year they were finished in
    for (key, label, unit) in [("books", "读完的书", "本"), ("films", "看完的电影和剧", "部")] {
        if shown(access, key) {
            out.push(c(label, unit, year_works(conn, key, year)?.len() as i64));
        }
    }
    if shown(access, "drawing") {
        let n: i64 = conn
            .query_row("SELECT count(*) FROM drawing_lessons WHERE status = 'done' AND finished_month BETWEEN ?1 AND ?2", [&from[..7], &to[..7]], |r| r.get(0))
            .map_err(common::err)?;
        out.push(c("画完的课节", "节", n));
    }
    if shown(access, "jobs") {
        let moved = moved_jobs(conn, from, to)?;
        out.extend([c("有进展的投递", "份", moved.len() as i64), c("拿到的工作", "份", moved.iter().filter(|j| j.stage == Stage::Got).count() as i64)]);
    }
    if shown(access, "packing") {
        out.push(c("出行", "次", trips_between(conn, from, to)?.len() as i64));
    }
    Ok(out)
}

/// 12,345
pub(super) fn grouped(n: i64) -> String {
    let s = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// The year's 之最 Rust can tell: the month with most notes, the most used tags, tasks done each
/// month.
pub fn year_extras(conn: &Connection, access: &Access, from: &str, to: &str) -> Result<Vec<String>, String> {
    let mut out = vec![];
    if shown(access, "notes") {
        let busiest = rows(
            conn,
            "SELECT strftime('%Y-%m', created_at, 'localtime') AS m, count(*) AS c FROM notes WHERE date(created_at, 'localtime') BETWEEN ?1 AND ?2 GROUP BY m ORDER BY c DESC, m LIMIT 1",
            [from, to],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
        )?;
        if let Some((m, n)) = busiest.first() {
            out.push(format!("写笔记最多的月份：{}（{n} 条）", month_label(m)));
        }
        let tags = rows(
            conn,
            "SELECT t.tag, count(DISTINCT t.note_id) AS c FROM note_tags t JOIN notes n ON n.id = t.note_id WHERE date(n.created_at, 'localtime') BETWEEN ?1 AND ?2 GROUP BY t.tag ORDER BY c DESC, t.tag LIMIT 5",
            [from, to],
            |r| Ok(format!("#{}（{} 条）", r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
        )?;
        if !tags.is_empty() {
            out.push(format!("最常用的标签：{}", tags.join("、")));
        }
    }
    if shown(access, "todo") {
        let mut months = vec![];
        let mut m = from[..7].to_string();
        while m.as_str() <= &to[..7] {
            let (y, mo) = (m[..4].parse::<i64>().unwrap_or(2000), m[5..7].parse::<u32>().unwrap_or(1));
            let end = format!("{m}-{:02}", common::days_in_month(y, mo)).min(to.to_string());
            let n = todo::done_between(conn, &format!("{m}-01").max(from.to_string()), &end)?.len();
            months.push(format!("{} {n} 件", month_label(&m)));
            m = if mo == 12 { format!("{}-01", y + 1) } else { format!("{y}-{:02}", mo + 1) };
        }
        if months.iter().any(|x| !x.ends_with(" 0 件")) {
            out.push(format!("每月做完的事：{}", months.join(" · ")));
        }
    }
    Ok(out)
}

/// 「3 月」
pub fn month_label(month: &str) -> String {
    format!("{} 月", month[5..7].trim_start_matches('0'))
}

/// 【这一年的数字】: the counts that aren't zero, then the 之最.
pub fn numbers_text(counts: &[Count], extras: &[String]) -> String {
    counts.iter().filter(|c| c.n != 0).map(|c| format!("- {}：{} {}", c.label, grouped(c.n), c.unit)).chain(extras.iter().map(|e| format!("- {e}"))).collect::<Vec<_>>().join("\n")
}

/// 【和去年比】 (None: nothing to compare with last year): each number both years, and the difference.
pub fn compare_text(this: &[Count], last: &[Count]) -> Option<String> {
    if last.iter().all(|c| c.n == 0) {
        return None;
    }
    let lines: Vec<String> = this
        .iter()
        .filter_map(|c| {
            let before = last.iter().find(|l| l.label == c.label).map_or(0, |l| l.n);
            if c.n == 0 && before == 0 {
                return None;
            }
            let d = c.n - before;
            let diff = if d > 0 { format!("多 {} {}", grouped(d), c.unit) } else if d < 0 { format!("少 {} {}", grouped(-d), c.unit) } else { "一样多".into() };
            Some(format!("- {}：今年 {} {u}，去年 {} {u}，{diff}", c.label, grouped(c.n), grouped(before), u = c.unit))
        })
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}
