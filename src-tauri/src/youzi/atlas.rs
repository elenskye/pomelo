//! Atlas's groundwork (requirements「Atlas（年度总结）」): each
//! 年度总结 keeps its 「呈现结果」 (youzi.db `year_atlas`), written once right after the letter:
//! - `Snapshot` (Rust): the year's numbers and last year's up to the same day, the 之最, each day's
//!   records (heatmap / star map), check-ins, 钱来钱往 (data.rs `year_money`), the records the scenes
//!   may show (`Record`, keyed `note:12` …: notes in full, goals done, trips, offers, 来日方长's days,
//!   books / films, courses, conversations with 柚子) and the days both years have notes on (`Echo`).
//!   Only what this run could read (hidden modules, 「发给云端」), kept as it was then.
//! - The scenes (the same model, after the letter): which of the offered scenes to tell (a scene is
//!   offered only when there's something for it; 序章 and 终章 always), a line or two each and the
//!   records it quotes, only from the snapshot (回声: one note of each year, same day). Words only:
//!   numbers, dates and ranks are Rust's. Unknown scenes / records are dropped; scenes keep SCENES' order.
//!   序章's records are the few that moved the user most this year (dated this year): the design draws their days as
//!   pink stars on the star map, joined with the brightest days (Tabloid 1.0.2 on; older runs picked none).
//! - 和柚子聊的事: the model also sorts the conversations into topics, each with a kind from TOPIC_KINDS
//!   (else `other`). It never picks a drawing: the design draws a kind's own bubble when it has one and a
//!   plain one otherwise, so any year's topics can be drawn. How often is counted here (the refs).
//! - Never fails the letter: a failed scenes step keeps the snapshot with the error.
//! - Every run keeps its own row (history): `design` is the design it was made for (DESIGN then). Atlas draws it
//!   with the newest release of that line (same first two numbers: a patch replaces the earlier ones, visual-atelier
//!   schemes/pomelo/atlas/README.md), so the row is never rewritten; a new line (1.1.0) leaves older rows alone. A
//!   year done again (补做) is one more row. Only the user deletes rows (`atlas_delete`, undoable): no AI tool, no schedule.
//! - Also shown folded under the letter (`preview`).
//! - Tabloid 1.1.0: 玩物有志 (`games`, the scene after 书影相遇; data.rs `year_games`) and a page per made
//!   module with something this year (`made`, made.rs: 柚子 lays each out in its own step after the scenes; a run
//!   whose scenes failed draws each one's default layout). Older rows have neither and read as they were.
//! - Tabloid 1.1.1 (Phase 7 第三轮): 见字如面's two scenes after 留下的日子. 写下的字 (`writing`) is Rust's numbers only
//!   (data.rs `year_writing`): kept whenever offered, the model writes nothing for it. 重要的时刻 (`writing-moments`): the
//!   model picks 3–5 articles, a line copied from each (`quotes`, checked against the article's text here, else its first
//!   sentence) and a postscript (`lines`). The articles' text is only in memory for this (`Snapshot::texts`), never saved.
//! - Tabloid 1.1.2 (2.1.5): the same scenes; 钱 knows 日元 (JP¥). Runs made with 1.1.x are drawn with it.

use super::context::{self, size, Counter};
use super::data::{self, clip, md, rows, Access, YearMoney};
use super::provider::{Msg, Target};
use super::yearly::{Facts, Sink};
use crate::modules::common::err;
use crate::modules::{days, jobs, todo};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

pub(crate) mod history;
pub use history::*;

/// Starts the scenes' system message (the mock model answers by it).
pub const MARK: &str = "【Atlas · 各幕】";

/// The design new runs are made for: `<id>@<version>` of a release in src/vendor/pomelo/atlas/ (synced from
/// visual-atelier schemes/pomelo/atlas/releases/). Changed when a newer design is adopted; old rows keep theirs (and are
/// drawn with the newest release of their line, src/modules/atlas/designs.ts `resolve`).
pub const DESIGN: &str = "tabloid@1.1.2";
/// Records 序章 marks at most (pink stars).
const MOVED: usize = 5;

/// What a year's talks with 柚子 are sorted into (key, what belongs). A design draws each its own way.
pub const TOPIC_KINDS: &[(&str, &str)] = &[
    ("cook", "做饭、吃喝"),
    ("work", "求职、面试、工作"),
    ("code", "代码、技术"),
    ("travel", "旅行、出门"),
    ("pet", "宠物"),
    ("sleep", "睡眠、熬夜"),
    ("love", "感情、亲密关系"),
    ("money", "钱、理财、消费"),
    ("study", "学习、读书、考试"),
    ("health", "身体、运动、健康"),
    ("mood", "心情、烦恼"),
    ("family", "家人、朋友"),
];
/// Topics a year shows at most; characters of a topic's name.
const TOPICS: usize = 6;
const TOPIC_CHARS: usize = 6;

/// (key, title, what it shows), in the journey's order.
pub const SCENES: &[(&str, &str, &str)] = &[
    ("prologue", "序章", "生活星图、年份、一句开场"),
    ("days", "留下的日子", "一年的笔记热力图，配一句原话"),
    ("writing", "写下的字", "见字如面这一年写了几篇、多少字、标签和每个月（程序画，你不用写）"),
    ("writing-moments", "重要的时刻", "从这一年写的文章里挑几篇、各抄一句，再写一段附言"),
    ("works", "书影相遇", "读完的书、看完的电影和剧"),
    ("games", "玩物有志", "这一年通关的游戏"),
    ("moments", "几个具体时刻", "完成的目标、出行、拿到的 Offer、来日方长的重要日子，沿时间排"),
    ("echo", "去年的回声", "两年同一天写下的话，和去年比"),
    ("drawing", "创作", "画完的课程和课节"),
    ("jobs", "求职这一年", "投了几份、走到了哪一步"),
    ("habits", "身体和习惯", "打卡的天数、最长的连续"),
    ("talks", "和柚子聊的事", "这一年常聊的话题"),
    ("money", "钱", "这一年花在哪、总资产怎么变"),
    ("finale", "终章", "柚子的来信"),
];

/// The reply's room (thinking extra): the scenes, and for every conversation the topics name (up to TALKS_MOST).
const SCENE_TOKENS: i64 = 6000;
const TALK_TOKENS: i64 = 10;
const TALKS_MOST: i64 = 20_000;
/// A cloud model's room for thinking on the first try (doubled on each later one).
const CLOUD_THINK: i64 = 24_576;
/// How often the scenes are asked for before giving up (a reply that can't be read is asked for again).
const TRIES: usize = 3;
const ANSWER_LIMIT: std::time::Duration = std::time::Duration::from_secs(600);
/// Characters of a note the model sees (the snapshot keeps it whole).
const NOTE_CHARS: usize = 100;
/// Same-day pairs offered at most.
const ECHO_DAYS: usize = 40;
/// 重要的时刻: articles picked at most, characters of a copied line, of the postscript, of an article the model sees.
const PIECES: usize = 5;
const QUOTE_CHARS: usize = 36;
const PS_CHARS: usize = 60;
const ARTICLE_CHARS: usize = 240;
/// Lines per scene, characters per line.
const LINES: usize = 3;
const LINE_CHARS: usize = 80;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Number {
    pub label: String,
    pub unit: String,
    pub n: i64,
    /// Last year up to the same day (None: nothing to compare with).
    pub last: Option<i64>,
}

/// A day with records: notes, and everything (notes, things done, goals, application steps, trips, conversations).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Heat {
    pub day: String,
    pub notes: i64,
    pub all: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Habit {
    pub title: String,
    pub days: i64,
    pub longest: i64,
    /// The day the longest run starts on.
    #[serde(default)]
    pub longest_from: Option<String>,
    /// Days checked in each week of the year (week 0 = January 1–7 …).
    #[serde(default)]
    pub weeks: Vec<i64>,
}

/// A stone of 求职这一年: how many applications got that far (投出 → the 进行中 statuses most reached → Offer).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobStage {
    pub label: String,
    pub n: i64,
    pub unit: String,
    #[serde(default)]
    pub got: bool,
}

/// A record a scene may show: `kind` note / goal / trip / offer / day / book / film / course / talk / game / made /
/// article (1.1.1: `text` its title, `tags` its tags).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub key: String,
    pub kind: String,
    pub day: Option<String>,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

/// A month-day (MM-DD) with notes in both years.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Echo {
    pub day: String,
    pub this: Vec<String>,
    pub last: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Snapshot {
    pub year: String,
    pub until: Option<String>,
    pub numbers: Vec<Number>,
    pub extras: Vec<String>,
    pub heat: Vec<Heat>,
    pub habits: Vec<Habit>,
    pub money: Option<YearMoney>,
    pub records: Vec<Record>,
    pub echo: Vec<Echo>,
    /// The scenes there's something for (keys, SCENES' order).
    pub offered: Vec<String>,
    pub job_stages: Vec<JobStage>,
    /// 玩物有志 (1.1.0): the games gone through this year; last year's count (None: not read).
    pub games: Vec<data::YearGame>,
    pub games_last: Option<i64>,
    /// The made modules with something this year (1.1.0, made.rs); their keys follow the scenes in `offered`.
    pub made: Vec<super::made::MadeYear>,
    /// 写下的字 (1.1.1).
    pub writing: Option<data::YearWriting>,
    /// The articles' plain text by key, for 重要的时刻 (this run only, not saved).
    #[serde(skip)]
    pub texts: HashMap<String, String>,
}

/// A line copied from an article (重要的时刻).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Quote {
    pub key: String,
    pub text: String,
}

/// A topic of the year's talks: `kind` from TOPIC_KINDS or "other"; `n` conversations (`refs`, talk keys).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Topic {
    pub name: String,
    pub kind: String,
    pub n: i64,
    pub refs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scene {
    pub key: String,
    pub lines: Vec<String>,
    pub refs: Vec<String>,
    /// 和柚子聊的事 only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub topics: Vec<Topic>,
    /// A made module's page (1.1.0): the layout 柚子 gave, filled (made.rs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<super::made::Plan>,
    /// 重要的时刻 (1.1.1): a line of each article picked.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quotes: Vec<Quote>,
}

/// (id, day, text) rows.
fn id_day_text(r: &rusqlite::Row) -> rusqlite::Result<(i64, String, String)> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
}

/// What pomelo.db gives: records, each day's counts, check-ins, money, same-day pairs.
#[derive(Default)]
struct Pomelo {
    records: Vec<Record>,
    heat: BTreeMap<String, (i64, i64)>,
    habits: Vec<Habit>,
    money: Option<YearMoney>,
    echo: Vec<Echo>,
    job_stages: Vec<JobStage>,
    games: Vec<data::YearGame>,
    games_last: Option<i64>,
    made: Vec<super::made::MadeYear>,
    writing: Option<data::YearWriting>,
    texts: HashMap<String, String>,
}

/// Days checked per week of the year (week 0 = January 1–7).
fn weeks_of(days: &[String]) -> Vec<i64> {
    let mut out = vec![0; 53];
    for d in days {
        let (y, m, day): (i64, u32, usize) = (d[..4].parse().unwrap_or(1970), d[5..7].parse().unwrap_or(1), d[8..10].parse().unwrap_or(1));
        let before: usize = (1..m).map(|x| crate::modules::common::days_in_month(y, x) as usize).sum();
        out[((before + day - 1) / 7).min(52)] += 1;
    }
    out
}

fn rec(kind: &str, id: i64, day: Option<String>, text: String) -> Record {
    Record { key: format!("{kind}:{id}"), kind: kind.into(), day, text, tags: vec![] }
}

fn pomelo_part(c: &Connection, access: &Access, year: &str, from: &str, to: &str) -> Result<Pomelo, String> {
    let mut p = Pomelo::default();
    let bump = |p: &mut Pomelo, day: &str, note: bool| {
        let e = p.heat.entry(day.to_string()).or_default();
        e.0 += note as i64;
        e.1 += 1;
    };
    if access.allows("notes") {
        let notes_in = |from: &str, to: &str| rows(c, "SELECT id, date(created_at, 'localtime'), content FROM notes WHERE date(created_at, 'localtime') BETWEEN ?1 AND ?2 ORDER BY created_at, id", [from, to], id_day_text);
        let mine = notes_in(from, to)?;
        let prev = (year.parse::<i64>().unwrap_or(1971) - 1).to_string();
        let before = notes_in(&format!("{prev}-01-01"), &format!("{prev}-12-31"))?;
        let mut pairs: BTreeMap<String, (Vec<String>, Vec<String>)> = BTreeMap::new();
        for (id, day, _) in &mine {
            pairs.entry(day[5..].to_string()).or_default().0.push(format!("note:{id}"));
        }
        let mut last_used = HashSet::new();
        for (id, day, _) in &before {
            if let Some(x) = pairs.get_mut(&day[5..]) {
                x.1.push(format!("note:{id}"));
                last_used.insert(*id);
            }
        }
        p.echo = pairs.into_iter().filter(|(_, (a, b))| !a.is_empty() && !b.is_empty()).take(ECHO_DAYS).map(|(day, (this, last))| Echo { day, this, last }).collect();
        for (id, day, content) in mine {
            bump(&mut p, &day, true);
            p.records.push(rec("note", id, Some(day), content));
        }
        for (id, day, content) in before.into_iter().filter(|x| last_used.contains(&x.0)) {
            p.records.push(rec("note", id, Some(day), content));
        }
    }
    if access.allows("articles") {
        let (writing, written) = data::year_writing(c, from, to)?;
        p.writing = writing;
        for a in written {
            let key = format!("article:{}", a.id);
            p.texts.insert(key.clone(), a.text);
            p.records.push(Record { key, kind: "article".into(), day: Some(a.day), text: a.title, tags: a.tags });
        }
    }
    if access.allows("todo") {
        for d in todo::done_between(c, from, to)? {
            bump(&mut p, &d.day, false);
        }
        for (id, day, name) in rows(c, "SELECT id, end_date, name FROM todo_goals WHERE status = 'done' AND end_date BETWEEN ?1 AND ?2 ORDER BY end_date, id", [from, to], id_day_text)? {
            bump(&mut p, &day, false);
            p.records.push(rec("goal", id, Some(day), name));
        }
        p.habits = todo::checkins_between(c, from, to)?.into_iter().map(|h| Habit { title: h.title, days: h.days, longest: h.longest, longest_from: h.longest_from, weeks: weeks_of(&h.on) }).collect();
    }
    if access.allows("jobs") {
        let statuses = jobs::statuses(c)?;
        let (mut moved, mut got) = (0, 0);
        let mut reached: HashMap<i64, i64> = HashMap::new();
        for j in jobs::jobs(c, to)? {
            let inside: Vec<(&str, bool)> = j
                .steps
                .iter()
                .filter(|s| s.done)
                .filter_map(|s| s.done_on.as_deref().filter(|d| *d >= from && *d <= to).map(|d| (d, statuses.iter().any(|x| x.id == s.status_id && x.stage == jobs::Stage::Got))))
                .collect();
            for (d, _) in &inside {
                bump(&mut p, d, false);
            }
            if !inside.is_empty() {
                moved += 1;
                got += inside.iter().any(|x| x.1) as i64;
                let mut seen = HashSet::new();
                for s in j.steps.iter().filter(|s| s.done && s.done_on.as_deref().is_some_and(|d| d >= from && d <= to)) {
                    if seen.insert(s.status_id) {
                        *reached.entry(s.status_id).or_default() += 1;
                    }
                }
            }
            if let Some((d, _)) = inside.iter().filter(|x| x.1).max() {
                let title = [Some(j.company.trim()), j.position.as_deref().map(str::trim).filter(|x| !x.is_empty())].into_iter().flatten().collect::<Vec<_>>().join(" · ");
                p.records.push(rec("offer", j.id, Some(d.to_string()), title));
            }
        }
        // 投出 → the two 进行中 statuses most applications reached (in the status list's order) → Offer
        if moved > 0 {
            p.job_stages.push(JobStage { label: "有进展".into(), n: moved, unit: "份".into(), got: false });
            let mut active: Vec<&jobs::Status> = statuses.iter().filter(|s| s.stage == jobs::Stage::Active && reached.get(&s.id).is_some_and(|n| *n > 0)).collect();
            active.sort_by_key(|s| std::cmp::Reverse(reached[&s.id]));
            active.truncate(2);
            active.sort_by_key(|s| s.sort_order);
            p.job_stages.extend(active.into_iter().map(|s| JobStage { label: s.name.clone(), n: reached[&s.id], unit: "份".into(), got: false }));
            if got > 0 {
                p.job_stages.push(JobStage { label: "Offer".into(), n: got, unit: "个".into(), got: true });
            }
        }
    }
    if access.allows("packing") {
        for (id, day, name) in rows(c, "SELECT id, depart_on, name FROM trips WHERE depart_on BETWEEN ?1 AND ?2 ORDER BY depart_on, id", [from, to], id_day_text)? {
            bump(&mut p, &day, false);
            p.records.push(rec("trip", id, Some(day), name));
        }
    }
    if access.allows("days") {
        for h in days::happened(c, from, to)? {
            let nth = data::nth_text(&h);
            let text = if nth.is_empty() { h.name.clone() } else { format!("{}（{nth}）", h.name) };
            p.records.push(rec("day", h.id, Some(h.on.clone()), text));
        }
    }
    for (kind, table, rereads, fk) in [("book", "books", "book_rereads", "book_id"), ("film", "films", "film_rereads", "film_id")] {
        if access.allows(&format!("{kind}s")) {
            let sql = format!("SELECT x.id, x.title FROM {table} x WHERE (x.status = 'done' AND x.finished_year = ?1) OR EXISTS (SELECT 1 FROM {rereads} r WHERE r.{fk} = x.id AND r.year = ?1) ORDER BY x.id");
            for (id, title) in rows(c, &sql, [year], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
                p.records.push(rec(kind, id, None, format!("《{title}》")));
            }
        }
    }
    if access.allows("drawing") {
        let sql = "SELECT c.id, c.name, count(*) FROM drawing_lessons l JOIN drawing_courses c ON c.id = l.course_id
                   WHERE l.status = 'done' AND l.finished_month BETWEEN ?1 AND ?2 GROUP BY c.id ORDER BY c.sort_order, c.id";
        for (id, name, n) in rows(c, sql, [&from[..7], &to[..7]], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))? {
            p.records.push(rec("course", id, None, format!("{name}（这一年画完 {n} 节）")));
        }
    }
    if access.allows("games") {
        p.games = data::year_games(c, year)?;
        p.games_last = Some(data::games_done(c, &(year.parse::<i64>().unwrap_or(1971) - 1).to_string())?);
        for g in &p.games {
            p.records.push(Record { key: g.key.clone(), kind: "game".into(), day: None, text: format!("《{}》", g.title), tags: vec![] });
        }
    }
    // the made modules' items and courses open from their pages (kind `made`; the scenes' request leaves them out)
    p.made = super::made::made_years(c, access, year, from, to)?;
    for m in &p.made {
        for it in &m.year.items {
            p.records.push(Record { key: it.key.clone(), kind: "made".into(), day: it.day.clone(), text: it.title.clone(), tags: vec![] });
        }
        for co in &m.year.courses {
            p.records.push(Record { key: co.key.clone(), kind: "made".into(), day: None, text: co.name.clone(), tags: vec![] });
        }
    }
    p.money = data::year_money(c, access, from, to)?;
    Ok(p)
}

/// The snapshot of `year` (up to `facts.until`) as this run could read it.
pub(crate) fn snapshot(sink: &impl Sink, access: &Access, year: &str, facts: &Facts) -> Result<Snapshot, String> {
    let (from, to) = (format!("{year}-01-01"), facts.until.clone().unwrap_or_else(|| format!("{year}-12-31")));
    let mut p = sink.with_pomelo(|c| pomelo_part(c, access, year, &from, &to))?;
    // 和柚子聊的: the 子对话 by name (not 私密), the main conversation a month at a time (its topics; `talk:m<first message>`)
    let talks = sink.with_youzi(|c| {
        rows(c, "SELECT id, date(created_at, 'localtime'), title FROM sessions WHERE kind = 'side' AND NOT private AND date(created_at, 'localtime') BETWEEN ?1 AND ?2 ORDER BY created_at, id", [&from, &to], id_day_text)
    })?;
    for (id, day, title) in talks {
        let e = p.heat.entry(day.clone()).or_default();
        e.1 += 1;
        p.records.push(rec("talk", id, Some(day), title));
    }
    let main = sink.with_youzi(|c| {
        let days = rows(c, "SELECT 0, date(m.created_at, 'localtime'), '' FROM messages m JOIN sessions s ON s.id = m.session_id WHERE s.kind = 'main' AND m.role = 'user' AND date(m.created_at, 'localtime') BETWEEN ?1 AND ?2 GROUP BY 2", [&from, &to], id_day_text)?;
        let mut months: Vec<(String, super::tidy::Month)> = vec![];
        for m in (1..=12).map(|m| format!("{year}-{m:02}")).filter(|m| *m <= to[..7].to_string()) {
            if let Some(x) = super::tidy::month(c, &m)? {
                months.push((m, x));
            }
        }
        Ok((days, months))
    })?;
    for (_, day, _) in &main.0 {
        p.heat.entry(day.clone()).or_default().1 += 1;
    }
    for (m, x) in main.1 {
        let topics = if x.topics.is_empty() { data::clip(&x.summary, 60) } else { x.topics.iter().take(6).cloned().collect::<Vec<_>>().join("、") };
        let text = format!("{} 月和柚子聊了：{}", m[5..].trim_start_matches('0'), if topics.is_empty() { "些日常".to_string() } else { topics });
        p.records.push(Record { key: format!("talk:m{}", x.first_id), kind: "talk".into(), day: Some(format!("{m}-01")), text, tags: vec![] });
    }
    let numbers: Vec<Number> = facts
        .this
        .iter()
        .map(|c| Number { label: c.label.into(), unit: c.unit.into(), n: c.n, last: facts.compare.as_ref().map(|_| facts.last.iter().find(|l| l.label == c.label).map_or(0, |l| l.n)) })
        .collect();
    let has = |kinds: &[&str]| p.records.iter().any(|r| kinds.contains(&r.kind.as_str()) && r.day.as_deref().is_none_or(|d| d >= from.as_str()));
    let count = |label: &str| numbers.iter().find(|n| n.label == label).is_some_and(|n| n.n > 0);
    let offered = SCENES
        .iter()
        .map(|s| s.0)
        .filter(|k| match *k {
            "days" => has(&["note"]),
            "works" => has(&["book", "film"]),
            "moments" => has(&["goal", "trip", "offer", "day"]),
            "echo" => !p.echo.is_empty() || facts.compare.is_some(),
            "drawing" => has(&["course"]),
            "jobs" => count("有进展的投递"),
            "habits" => !p.habits.is_empty(),
            "talks" => has(&["talk"]),
            "money" => p.money.is_some(),
            "games" => !p.games.is_empty(),
            "writing" => p.writing.as_ref().is_some_and(|w| w.n > 0),
            "writing-moments" => has(&["article"]),
            _ => true,
        })
        .map(String::from)
        .chain(p.made.iter().map(|m| m.year.key.clone()))
        .collect();
    Ok(Snapshot {
        year: year.into(),
        until: facts.until.clone(),
        numbers,
        extras: facts.extras.clone(),
        heat: p.heat.into_iter().map(|(day, (notes, all))| Heat { day, notes, all }).collect(),
        habits: p.habits,
        money: p.money,
        records: p.records,
        echo: p.echo,
        offered,
        job_stages: p.job_stages,
        games: p.games,
        games_last: p.games_last,
        made: p.made,
        writing: p.writing,
        texts: p.texts,
    })
}

/// A record as the model sees it.
fn record_line(r: &Record) -> String {
    let day = r.day.as_deref().map(|d| format!("（{} 年 {}）", &d[..4], md(d))).unwrap_or_default();
    format!("{}{day} {}", r.key, if r.kind == "note" { clip(&r.text, NOTE_CHARS) } else { r.text.clone() })
}

/// An article as the model sees it: title, tags and the start of its text (the title line left out).
fn article_line(r: &Record, text: &str) -> String {
    let day = r.day.as_deref().map(|d| format!("（{} 年 {}）", &d[..4], md(d))).unwrap_or_default();
    let tags: String = r.tags.iter().map(|t| format!(" #{t}")).collect();
    let body = body_of(&r.text, text);
    format!("{}{day}《{}》{tags}{}", r.key, r.text, if body.is_empty() { String::new() } else { format!("：{}", clip(&body, ARTICLE_CHARS)) })
}

/// An article's text after its title line (lines of tags only left out).
fn body_of(title: &str, text: &str) -> String {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.split_whitespace().all(|w| w.starts_with('#'))).peekable();
    if lines.peek() == Some(&title.trim()) {
        lines.next();
    }
    lines.collect::<Vec<_>>().join("\n")
}

/// Text compared for copying: no whitespace, no quotation marks.
fn bare(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace() && !"「」『』“”\"'‘’".contains(*c)).collect()
}

/// The line for an article: the model's when it's really in the text, else the first sentence.
fn quote_for(said: Option<&str>, title: &str, text: &str) -> Option<String> {
    if let Some(q) = said.map(|q| q.trim().trim_matches(|c| "「」『』“”\"'".contains(c)).trim()).filter(|q| !q.is_empty()) {
        if bare(text).contains(&bare(q)) {
            return Some(clip(q, QUOTE_CHARS * 2));
        }
    }
    let mut sentence = String::new();
    for c in body_of(title, text).chars() {
        if c == '\n' {
            if sentence.trim().chars().count() >= 4 {
                break;
            }
            sentence.clear();
            continue;
        }
        sentence.push(c);
        if "。！？!?".contains(c) && sentence.trim().chars().count() >= 4 {
            break;
        }
    }
    let s = sentence.trim();
    (!s.is_empty()).then(|| clip(s, QUOTE_CHARS))
}

/// The request; notes thinned (every `stride`-th, the same-day ones kept) when the year doesn't fit.
pub(crate) fn messages(snap: &Snapshot, facts: &Facts, letter: &str, stride: usize) -> Vec<Msg> {
    let system = format!(
        "{MARK}你是柚子，用户自己的生活记录 App「柚儿园」里的助手。你刚给用户写完 {} 年的年度总结（在最后）。Atlas 会把这一年做成一段往下走的视觉旅程，一幕讲一件事；每一幕的数字、日期、图和列表都由程序画，你只写话、挑记录。\n\
         - 从【可以写的幕】里挑这一年值得讲的，按给的顺序；序章和终章一定要有，没什么可说的幕就不写。\n\
         - 每一幕写 1～2 句话，每句不超过 40 个字，口吻和信一样，对着「你」说；不写数字、日期、排名和百分比（程序会显示），只根据给你的内容，不要编。\n\
         - 每一幕可以从【可以引用的记录】里挑几条，写编号（像 note:12）。页上只画这一幕认的那几类，别的类挑了也不出现，所以话也只说挑中的这几条：「留下的日子」（days）挑 1 条最能代表这一年的笔记 note；「书影相遇」（works）挑 1～3 条 book、film；「玩物有志」（games）挑 1 条最喜欢的 game（评分一样的几个里由你挑）；「几个具体时刻」（moments）只挑 goal、trip、offer、day，2～6 条，笔记里写的事不算；「去年的回声」（echo）从【两年同一天】里挑同一天的今年 1 条、去年 1 条；「创作」（drawing）挑 course；「求职这一年」（jobs）挑 offer；「和柚子聊的事」（talks）挑 talk；「重要的时刻」（writing-moments）挑 3～{PIECES} 篇 article，最好的那篇放第一个（它抄的那句会一格一个字写进稿纸）；每篇再在 quotes 里写一句从这篇原文里原样抄下的话（不超过 {QUOTE_CHARS} 个字，只从给你看的那部分里抄，一个字都别改）；这一幕的话是写给你的附言，1～2 句，合起来不超过 {PS_CHARS} 个字。「写下的字」（writing）不用写，程序画。「序章」（prologue）挑 3～{MOVED} 条这一年对你最重要、最触动你的记录（哪一类都行，要有今年的日子：和亲近的人之间的事、家人、离别和重逢、做成的大事、让你哭或笑的那天这类；它们会在星图上画成粉色的星星，和记得最多的几天连在一起），序章的话不用一条条说它们；别的幕不用挑。\n\
         - 「和柚子聊的事」（talks）的话印在柚子的一个小泡泡里：只写 1 句，不超过 28 个字。\n\
         - 写了「和柚子聊的事」（talks）时，再给它一个 topics：把【可以引用的记录】里 talk 开头的对话按话题归成 2～{TOPICS} 组（每个对话最多进一组，归不进去的不管），每组写名字 name（不超过 {TOPIC_CHARS} 个字，像「做饭」「面试」）、类别 kind（只能从这些里挑：{kinds}；都不合适就写 other）、这一组的对话编号 refs。\n\
         - 「终章」可以写 2～4 句，像一封短信的开头、中间和结尾。\n\
         - 话里要引用原话、书名时用「」或《》，不要用英文双引号（会把 JSON 弄坏）。\n\
         - 只输出一个 JSON 对象，从 {{ 开始、到 }} 结束，不要代码块、不要别的文字：{{\"scenes\":[{{\"key\":\"prologue\",\"lines\":[\"……\"],\"refs\":[]}},{{\"key\":\"writing-moments\",\"lines\":[\"……\"],\"refs\":[\"article:5\",\"article:9\"],\"quotes\":[{{\"key\":\"article:5\",\"text\":\"……\"}},{{\"key\":\"article:9\",\"text\":\"……\"}}]}},{{\"key\":\"talks\",\"lines\":[\"……\"],\"refs\":[],\"topics\":[{{\"name\":\"做饭\",\"kind\":\"cook\",\"refs\":[\"talk:3\",\"talk:8\"]}}]}}]}}",
        snap.year,
        kinds = TOPIC_KINDS.iter().map(|(k, what)| format!("{k}（{what}）")).collect::<Vec<_>>().join("、")
    );
    let echo_keys: HashSet<&str> = snap.echo.iter().flat_map(|e| e.this.iter().chain(&e.last)).map(String::as_str).collect();
    let mut n = 0;
    let lines: Vec<String> = snap
        .records
        .iter()
        .filter(|r| r.kind != "made")
        .filter(|r| {
            if !matches!(r.kind.as_str(), "note" | "article") || echo_keys.contains(r.key.as_str()) {
                return true;
            }
            n += 1;
            (n - 1) % stride == 0
        })
        .map(|r| format!("- {}", if r.kind == "article" { article_line(r, snap.texts.get(&r.key).map_or("", String::as_str)) } else { record_line(r) }))
        .collect();
    let scenes: Vec<String> = SCENES.iter().filter(|s| snap.offered.iter().any(|k| k == s.0)).map(|(k, t, what)| format!("- {k} {t}：{what}")).collect();
    let mut parts = vec![format!("【可以写的幕】\n{}", scenes.join("\n"))];
    if !facts.numbers.is_empty() {
        parts.push(format!("【这一年的数字】（程序会显示，你不用写）\n{}", facts.numbers));
    }
    parts.push(format!("【可以引用的记录】\n{}", if lines.is_empty() { "（没有）".into() } else { lines.join("\n") }));
    if !snap.echo.is_empty() {
        parts.push(format!("【两年同一天】\n{}", snap.echo.iter().map(|e| format!("- {}：今年 {}；去年 {}", md(&format!("0000-{}", e.day)), e.this.join("、"), e.last.join("、"))).collect::<Vec<_>>().join("\n")));
    }
    parts.push(format!("【刚写的信】\n{letter}"));
    vec![Msg::new("system", &system), Msg::new("user", &parts.join("\n\n"))]
}

/// A scene as the model wrote it, whatever shape it chose (read leniently: `raw_scenes`).
struct RawScene {
    key: String,
    lines: Vec<String>,
    refs: Vec<String>,
    topics: Vec<RawTopic>,
    /// (article key, line)
    quotes: Vec<(String, String)>,
}
struct RawTopic {
    name: String,
    kind: String,
    refs: Vec<String>,
}

/// A scene's key from what the model called it: the key, or its title (「序章」).
fn scene_key(s: &str) -> Option<&'static str> {
    let s = s.trim();
    SCENES.iter().find(|x| x.0.eq_ignore_ascii_case(s) || x.1 == s).map(|x| x.0)
}

/// A string, a number, or a list of them, as strings (anything else: nothing).
fn strings(v: &serde_json::Value) -> Vec<String> {
    match v {
        serde_json::Value::String(s) => vec![s.clone()],
        serde_json::Value::Number(n) => vec![n.to_string()],
        serde_json::Value::Array(a) => a.iter().flat_map(strings).collect(),
        _ => vec![],
    }
}

fn field<'a>(o: &'a serde_json::Map<String, serde_json::Value>, names: &[&str]) -> Option<&'a serde_json::Value> {
    names.iter().find_map(|n| o.get(*n))
}

fn raw_scene(key: Option<&str>, v: &serde_json::Value) -> Option<RawScene> {
    let o = match v {
        serde_json::Value::Object(o) => o,
        // `"prologue": "一句话"` / `"prologue": ["一句", "两句"]`
        serde_json::Value::String(_) | serde_json::Value::Array(_) => return key.map(|k| RawScene { key: k.into(), lines: strings(v), refs: vec![], topics: vec![], quotes: vec![] }),
        _ => return None,
    };
    let key = key.map(String::from).or_else(|| field(o, &["key", "scene", "id"]).and_then(|k| k.as_str()).map(String::from))?;
    let topics = field(o, &["topics"])
        .and_then(|t| t.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|t| t.as_object())
                .map(|t| RawTopic {
                    name: field(t, &["name", "topic", "title"]).map(strings).unwrap_or_default().join(""),
                    kind: field(t, &["kind", "type", "category"]).and_then(|k| k.as_str()).unwrap_or_default().trim().to_lowercase(),
                    // `3` for `talk:3`
                    refs: field(t, &["refs", "talks", "ids"]).map(strings).unwrap_or_default().into_iter().map(|r| if !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit()) { format!("talk:{r}") } else { r }).collect(),
                })
                .collect()
        })
        .unwrap_or_default();
    // {"article:3": "…"} or [{"key": "article:3", "text": "…"}] (3 for article:3)
    let article = |k: &str| if !k.is_empty() && k.bytes().all(|b| b.is_ascii_digit()) { format!("article:{k}") } else { k.trim().to_string() };
    let quotes = match field(o, &["quotes", "quote"]) {
        Some(serde_json::Value::Object(m)) => m.iter().map(|(k, v)| (article(k), strings(v).join(""))).collect(),
        Some(serde_json::Value::Array(a)) => a
            .iter()
            .filter_map(|q| q.as_object())
            .filter_map(|q| Some((article(&field(q, &["key", "ref", "id", "article"]).map(strings)?.join("")), field(q, &["text", "quote", "line"]).map(strings)?.join(""))))
            .collect(),
        _ => vec![],
    };
    Some(RawScene {
        key,
        lines: field(o, &["lines", "line", "text", "words"]).map(strings).unwrap_or_default().iter().flat_map(|l| l.lines().map(String::from).collect::<Vec<_>>()).collect(),
        refs: field(o, &["refs", "ref", "records"]).map(strings).unwrap_or_default(),
        topics,
        quotes,
    })
}

/// The scenes in a JSON value: `{"scenes": [...]}` (what's asked for), the list alone, or scenes by their key.
/// A lone scene, a list of words or of topics holds none.
fn raw_scenes(v: &serde_json::Value) -> Vec<RawScene> {
    match v {
        serde_json::Value::Object(o) => match o.get("scenes") {
            Some(serde_json::Value::Array(a)) => a.iter().filter_map(|x| raw_scene(None, x)).collect(),
            Some(serde_json::Value::Object(m)) => m.iter().filter_map(|(k, x)| raw_scene(Some(k), x)).collect(),
            _ => o.iter().filter(|(k, _)| scene_key(k).is_some()).filter_map(|(k, x)| raw_scene(Some(k), x)).collect(),
        },
        serde_json::Value::Array(a) if a.iter().any(|x| x.get("key").is_some_and(|k| k.is_string())) => a.iter().filter_map(|x| raw_scene(None, x)).collect(),
        _ => vec![],
    }
}

/// Mends what models most often get wrong in JSON: a `"` inside a sentence (it closes the string only before
/// `,` `}` `]` `:` or the end), a line break inside a string, a comma before a closing bracket, 「“ ”」 around a string.
fn repair(text: &str) -> String {
    let cs: Vec<char> = text.chars().collect();
    let solid = |from: usize| cs.get(from..).and_then(|rest| rest.iter().copied().find(|c| !c.is_whitespace()));
    let mut out = String::with_capacity(text.len() + 16);
    // the character that closes the string we're in
    let mut closer: Option<char> = None;
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        match closer {
            Some(end) => match c {
                '\\' => {
                    out.push(c);
                    if let Some(n) = cs.get(i + 1) {
                        out.push(*n);
                        i += 1;
                    }
                }
                c if c == end && matches!(solid(i + 1), None | Some(',' | '}' | ']' | ':')) => {
                    closer = None;
                    out.push('"');
                }
                '"' => out.push_str("\\\""),
                '\n' => out.push_str("\\n"),
                '\t' => out.push_str("\\t"),
                c if (c as u32) < 0x20 => {}
                _ => out.push(c),
            },
            None => match c {
                '"' => {
                    closer = Some('"');
                    out.push('"');
                }
                '“' => {
                    closer = Some('”');
                    out.push('"');
                }
                ',' if matches!(solid(i + 1), Some('}' | ']')) => {}
                _ => out.push(c),
            },
        }
        i += 1;
    }
    out
}

/// The first JSON value in `text` that holds scenes: models put words or a code fence around it, and a `{` may
/// come before it. Err: why the first try at it didn't read.
fn scenes_in(text: &str) -> Result<Vec<RawScene>, String> {
    let mut why = None;
    for (i, _) in text.char_indices().filter(|(_, c)| *c == '{' || *c == '[').take(60) {
        match serde_json::Deserializer::from_str(&text[i..]).into_iter::<serde_json::Value>().next() {
            Some(Ok(v)) => {
                let found = raw_scenes(&v);
                if !found.is_empty() {
                    return Ok(found);
                }
            }
            Some(Err(e)) if why.is_none() => why = Some(e.to_string()),
            _ => {}
        }
    }
    Err(why.unwrap_or_else(|| "里面没有各幕".into()))
}

pub(crate) const NOT_JSON: &str = "模型写的各幕读不出来（不是要的 JSON）";

/// The model's scenes, checked against the snapshot.
pub fn parse(reply: &str, snap: &Snapshot) -> Result<Vec<Scene>, String> {
    let raw = scenes_in(reply).or_else(|_| scenes_in(&repair(reply))).map_err(|_| NOT_JSON.to_string())?;
    let records: HashMap<&str, &Record> = snap.records.iter().map(|r| (r.key.as_str(), r)).collect();
    let mut out = vec![];
    for (key, _, _) in SCENES.iter().filter(|s| snap.offered.iter().any(|k| k == s.0)) {
        // the numbers only: drawn whenever there's something (and another scene was told)
        if *key == "writing" {
            out.push(Scene { key: key.to_string(), lines: vec![], refs: vec![], topics: vec![], plan: None, quotes: vec![] });
            continue;
        }
        let Some(s) = raw.iter().find(|s| scene_key(&s.key) == Some(*key)) else { continue };
        let lines: Vec<String> = s.lines.iter().map(|l| clip(l.trim(), LINE_CHARS)).filter(|l| !l.is_empty()).take(if *key == "finale" { LINES + 1 } else { LINES }).collect();
        let mut seen = HashSet::new();
        let mut refs: Vec<String> = s.refs.iter().map(|r| r.trim().to_string()).filter(|r| records.contains_key(r.as_str()) && seen.insert(r.clone())).collect();
        match *key {
            // one note of each year, from the same day
            "echo" => {
                refs = snap
                    .echo
                    .iter()
                    .find_map(|e| {
                        let this = refs.iter().find(|r| e.this.contains(r))?;
                        let last = refs.iter().find(|r| e.last.contains(r))?;
                        Some(vec![this.clone(), last.clone()])
                    })
                    .unwrap_or_default();
            }
            "writing-moments" => {
                refs.retain(|r| records[r.as_str()].kind == "article");
                refs.truncate(PIECES);
            }
            "games" => {
                refs.retain(|r| records[r.as_str()].kind == "game");
                refs.truncate(1);
            }
            "moments" => {
                refs.retain(|r| ["goal", "trip", "offer", "day"].contains(&records[r.as_str()].kind.as_str()));
                refs.truncate(6);
                refs.sort_by(|x, y| records[x.as_str()].day.cmp(&records[y.as_str()].day));
            }
            // the ones that moved you: a day of this year each (they go on the star map), by date
            "prologue" => {
                refs.retain(|r| records[r.as_str()].day.as_deref().is_some_and(|d| d.starts_with(snap.year.as_str())));
                refs.truncate(MOVED);
                refs.sort_by(|x, y| records[x.as_str()].day.cmp(&records[y.as_str()].day));
            }
            _ => refs.truncate(3),
        }
        // topics: only talks, each conversation in one topic; how often = the conversations it names
        let mut topics = vec![];
        if *key == "talks" {
            let mut taken = HashSet::new();
            for t in &s.topics {
                let name: String = t.name.split_whitespace().collect::<String>().chars().take(TOPIC_CHARS).collect();
                let refs: Vec<String> = t.refs.iter().map(|r| r.trim().to_string()).filter(|r| records.get(r.as_str()).is_some_and(|x| x.kind == "talk") && taken.insert(r.clone())).collect();
                if name.is_empty() || refs.is_empty() {
                    continue;
                }
                let kind = TOPIC_KINDS.iter().find(|k| k.0 == t.kind).map_or("other", |k| k.0);
                topics.push(Topic { name, kind: kind.into(), n: refs.len() as i64, refs });
            }
            topics.sort_by_key(|t| std::cmp::Reverse(t.n));
            topics.truncate(TOPICS);
        }
        // 重要的时刻: a line of each article (the model's when it's really there), the postscript up to PS_CHARS
        let mut quotes = vec![];
        let mut lines = lines;
        if *key == "writing-moments" {
            for r in &refs {
                let said = s.quotes.iter().find(|q| &q.0 == r).map(|q| q.1.as_str());
                if let Some(text) = quote_for(said, &records[r.as_str()].text, snap.texts.get(r).map_or("", String::as_str)) {
                    quotes.push(Quote { key: r.clone(), text });
                }
            }
            let mut ps = String::new();
            for l in &lines {
                if !ps.is_empty() && ps.chars().count() + l.chars().count() > PS_CHARS {
                    break;
                }
                ps.push_str(l);
            }
            lines = if ps.is_empty() { vec![] } else { vec![clip(&ps, PS_CHARS)] };
        }
        if !lines.is_empty() || !refs.is_empty() || !topics.is_empty() {
            out.push(Scene { key: key.to_string(), lines, refs, topics, plan: None, quotes });
        }
    }
    for (key, title) in [("prologue", "序章"), ("finale", "终章")] {
        if snap.offered.iter().any(|k| k == key) && !out.iter().any(|s| s.key == key && !s.lines.is_empty()) {
            return Err(format!("模型没有写出{title}。"));
        }
    }
    if out.iter().all(|s| s.key == "writing") {
        return Err("模型没写出任何一幕。".into());
    }
    Ok(out)
}

/// A reply read, or why not: (what the user is told, what the model is told before it tries again).
fn read(reply: &str, finish: &str, snap: &Snapshot) -> Result<Vec<Scene>, (String, String)> {
    if reply.trim().is_empty() {
        let cut = if finish == "length" { "，回复的长度都用在思考上了" } else { "" };
        return Err((format!("模型没有写出各幕（回复是空的{cut}）。"), "上一次你什么都没输出。这次直接输出 JSON。".into()));
    }
    if let Err(e) = super::provider::check_finish(finish) {
        return Err((e, "上一次回复没有写完。这次写短一些，每幕一句话，直接输出完整 JSON。".into()));
    }
    parse(reply, snap).map_err(|e| {
        let hint = format!("上一次的输出读不出来：{}。这次只输出一个合法的 JSON 对象，从 {{ 开始、到 }} 结束，不要代码块和别的文字；话里要引用原话时用「」，不要用英文双引号。", e.trim_end_matches('。'));
        // what it did write, so the reason can be told from Atlas's page
        let shown = if e == NOT_JSON { format!("{NOT_JSON}，它回的开头是：{}", clip(reply, 60)) } else { e };
        (shown, hint)
    })
}

/// One answer, whole: the text, why it stopped (`stop`, `length`…) and what it used.
async fn say(target: &Target, messages: Vec<Msg>, max_tokens: i64, thinking: bool, effort: Option<String>) -> Result<(String, String, Option<(i64, i64)>), String> {
    let (mut out, mut finish, mut usage) = (String::new(), String::new(), None);
    // room_fixed: the cap already has the thinking's room
    let streamed = super::provider::stream(target.clone(), messages, super::provider::Options { max_tokens: Some(max_tokens), thinking: Some(thinking), effort, room_fixed: true, ..Default::default() }, |e| match e {
        super::provider::Event::Content(t) => out.push_str(&t),
        super::provider::Event::Finished(r) => finish = r,
        super::provider::Event::Usage { prompt, completion, .. } => usage = Some((prompt, completion)),
        _ => {}
    });
    match tokio::time::timeout(ANSWER_LIMIT, streamed).await {
        Ok(r) => r?,
        Err(_) => return Err("模型 10 分钟都没写完各幕（云端可能正忙）。".into()),
    }
    Ok((out.trim().to_string(), finish, usage))
}

/// Testing with real models (docs/testing.md「Atlas」): POMELO_ATLAS_DUMP=<folder> keeps every request and what
/// came back. Never set in everyday use.
fn dump(attempt: usize, messages: &[Msg], reply: &Result<(String, String, Option<(i64, i64)>), String>) {
    let Some(dir) = std::env::var_os("POMELO_ATLAS_DUMP").map(std::path::PathBuf::from) else { return };
    let _ = std::fs::create_dir_all(&dir);
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let _ = std::fs::write(dir.join(format!("{at}-{attempt}-request.txt")), messages.iter().map(|m| format!("[{}]\n{}", m.role, m.content)).collect::<Vec<_>>().join("\n\n"));
    let text = match reply {
        Ok((out, finish, usage)) => format!("finish: {finish}\nusage: {usage:?}\n\n{out}"),
        Err(e) => format!("error: {e}"),
    };
    let _ = std::fs::write(dir.join(format!("{at}-{attempt}-reply.txt")), text);
}

/// Asks the model for the scenes (thinning the notes it sees until the request fits). A reply that can't be read
/// (empty, cut off, not JSON) is asked for again, told what went wrong and without thinking, `TRIES` times in all.
async fn ask(sink: &impl Sink, target: &Target, window: i64, thinking: bool, snap: &Snapshot, facts: &Facts, letter: &str) -> Result<Vec<Scene>, String> {
    let counter = Counter::for_target(target);
    // the topics name every conversation they hold
    let talks = snap.records.iter().filter(|r| r.kind == "talk").count() as i64;
    // (a small window gives a third of itself at most: the year has to fit too)
    let answer = (SCENE_TOKENS + (talks * TALK_TOKENS).min(TALKS_MOST)).min((window / 3).max(2048));
    // Thinking is counted in the reply's cap. A cloud model that can't switch it off (GLM, GPT) thinks as long as it
    // likes: with a small cap the whole reply went on thinking and nothing was written. So: room for it on every try
    // that thinks, more on the later ones, which also ask for as little thinking as the model can do.
    let thinks = |on: bool| match target {
        Target::Cloud { model, .. } => model.thinking.thinks(on),
        _ => on,
    };
    let think_room = |attempt: usize| match (thinks(thinking && attempt == 0), target) {
        (false, _) => 0,
        (true, Target::Cloud { .. }) => CLOUD_THINK << attempt.min(2),
        (true, _) => context::think_room(window),
    };
    let notes = snap.records.iter().filter(|r| r.kind == "note" || r.kind == "article").count();
    let mut stride = 1;
    let request = loop {
        let m = messages(snap, facts, letter, stride);
        if size(&counter, &m).await + answer + think_room(0) <= window {
            break m;
        }
        if notes / stride < 10 {
            return Err("这一年的记录放不下这个模型的上下文，各幕没写。".into());
        }
        stride *= 2;
    };
    let mut missed = String::new();
    for attempt in 0..TRIES {
        let mut m = request.clone();
        let think = thinking && attempt == 0;
        if attempt > 0 {
            m[1].content.push_str(&format!("\n\n【再写一次】{missed}"));
        }
        let reply = say(target, m.clone(), answer + think_room(attempt), think, (attempt > 0).then(|| "low".to_string())).await;
        dump(attempt, &m, &reply);
        let (out, finish, usage) = reply?;
        sink.asked(usage);
        match read(&out, &finish, snap) {
            Ok(scenes) => return Ok(scenes),
            Err((shown, hint)) => {
                eprintln!("Atlas scenes of {}, try {}: {shown}", snap.year, attempt + 1);
                missed = hint;
                if attempt + 1 == TRIES {
                    return Err(format!("{}（试了 {TRIES} 次）", shown.trim_end_matches('。')));
                }
            }
        }
    }
    Err(NOT_JSON.into())
}

/// After the letter: the snapshot, then the scenes; saved either way (a failed step with its error).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn write(sink: &mut impl Sink, target: &Target, model: (&str, &str), window: i64, thinking: bool, access: &Access, year: &str, facts: &Facts, letter: &str) {
    if letter.trim().is_empty() {
        return;
    }
    let snap = match snapshot(sink, access, year, facts) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Atlas snapshot of {year}: {e}");
            return;
        }
    };
    sink.progress(Some((1, 1, "正在给 Atlas 写各幕".into())));
    let mut scenes = ask(sink, target, window, thinking, &snap, facts, letter).await;
    // the made modules: 柚子 lays each out (or skips it); the ones it can't get right get their default layout
    if let (Ok(list), false) = (&mut scenes, snap.made.is_empty()) {
        sink.progress(Some((1, 1, "正在给 Atlas 排自建模块".into())));
        let (laid, used) = super::made::arrange(target, thinking, &snap.made, letter).await;
        for u in used {
            sink.asked(u);
        }
        for (key, page) in laid {
            if let Some((lines, plan)) = page {
                list.push(Scene { key, lines, refs: vec![], topics: vec![], plan: Some(plan), quotes: vec![] });
            }
        }
    }
    sink.progress(None);
    let run = sink.run_id();
    if let Err(e) = sink.with_youzi(|c| save(c, run, &snap, letter, &scenes, model)) {
        eprintln!("Atlas of {year}: {e}");
    }
}

/// One more row of history (the same run writing again replaces its own).
pub fn save(c: &Connection, run_id: Option<i64>, snap: &Snapshot, letter: &str, scenes: &Result<Vec<Scene>, String>, model: (&str, &str)) -> Result<(), String> {
    let snapshot = serde_json::to_string(snap).map_err(err)?;
    let (scenes, error) = match scenes {
        Ok(s) => (Some(serde_json::to_string(s).map_err(err)?), None),
        Err(e) => (None, Some(e.clone())),
    };
    c.execute(
        "INSERT INTO year_atlas (run_id, year, until, letter, snapshot, scenes, error, model, model_name, design) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT (run_id) DO UPDATE SET year = excluded.year, until = excluded.until, letter = excluded.letter, snapshot = excluded.snapshot,
           scenes = excluded.scenes, error = excluded.error, model = excluded.model, model_name = excluded.model_name, design = excluded.design, created_at = excluded.created_at",
        params![run_id, snap.year, snap.until, letter, snapshot, scenes, error, model.0, model.1, DESIGN],
    )
    .map(|_| ())
    .map_err(err)
}

/// A saved 「呈现结果」.
#[derive(Debug, Clone, PartialEq)]
pub struct Saved {
    pub snapshot: Snapshot,
    pub scenes: Option<Vec<Scene>>,
    pub error: Option<String>,
}

pub fn of_run(c: &Connection, run_id: i64) -> Result<Option<Saved>, String> {
    let row: Option<(String, Option<String>, Option<String>)> =
        c.query_row("SELECT snapshot, scenes, error FROM year_atlas WHERE run_id = ?1", [run_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional().map_err(err)?;
    row.map(|(snap, scenes, error)| {
        Ok(Saved {
            snapshot: serde_json::from_str(&snap).map_err(|e| format!("Atlas 的快照读不出来：{e}"))?,
            scenes: scenes.map(|s| serde_json::from_str(&s).map_err(|e| format!("Atlas 的各幕读不出来：{e}"))).transpose()?,
            error,
        })
    })
    .transpose()
}

#[cfg(test)]
mod tests;
