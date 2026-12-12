//! 面板帮手 · 补全: 书单 / 影单检索 first, the model fills the rest (rules: assist.rs).

use super::*;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SiteEnglish {
    pub title: Option<String>,
    pub summary: Option<String>,
}

pub const SITE_EN: &str = "你帮我给个人网站上一篇中文作品起草英文标题和英文摘要，它们显示在英文页上（读者还看不到英文全文）。标题译得自然、简洁，专有名词照常用的英文写法；摘要用一两句英文说这篇写了什么，不超过 50 个词，语气平实，不夸张。";
pub(super) const SITE_EN_FORMAT: &str = "只输出 JSON：{\"title\": \"…\", \"summary\": \"…\"}。";

/// `part` (mine or `SITE_EN`) and the JSON it answers in.
pub fn site_en(part: &str) -> String {
    format!("{part}{SITE_EN_FORMAT}")
}

pub fn parse_site_english(reply: &str) -> Result<SiteEnglish, String> {
    let v = json_in(reply).ok_or("模型没有给出英文标题和摘要，再试一次吧")?;
    let out = SiteEnglish { title: field(&v, "title", 200), summary: field(&v, "summary", 800) };
    if out.title.is_none() && out.summary.is_none() {
        return Err("模型没有给出英文标题和摘要，再试一次吧".into());
    }
    Ok(out)
}

/// 呦呦漫游: the English stub's title and summary, drafted from the Chinese.
#[tauri::command]
pub async fn youzi_site_english(app: AppHandle, title: String, summary: String, body: String) -> Result<SiteEnglish, String> {
    let (app, title, summary, body) = (&app, title.as_str(), summary.as_str(), body.as_str());
    if title.trim().is_empty() && body.trim().is_empty() {
        return Err("先写中文的标题或正文".into());
    }
    let p = &app.state::<AppState>().youzi;
    let route = route(p, Helper::Write).await?;
    check(p, &route, "site")?;
    site_english_with(&route, &route.level, &part(p, SITE_EN_KEY), title, summary, body).await
}

pub(crate) async fn site_english_with(route: &Route, level: &Level, part: &str, title: &str, summary: &str, body: &str) -> Result<SiteEnglish, String> {
    let body: String = body.trim().chars().take(3000).collect();
    let mut user = format!("标题：{}\n", title.trim());
    if !summary.trim().is_empty() {
        user += &format!("摘要：{}\n", summary.trim());
    }
    user += &format!("正文：\n{body}");
    parse_site_english(&ask(route, level, &site_en(part), &user, 600).await?)
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkFill {
    /// 作者 / 导演.
    pub creator: Option<String>,
    pub country: Option<String>,
    pub kind_id: Option<i64>,
}

/// 补全's parts (mine to change: `work_key`).
pub const WORK_BOOKS: &str = "用户给出一部书的名称，请用你自己的知识补全信息，不确定的留空字符串，不要编造。";
pub const WORK_FILMS: &str = "用户给出一部电影或剧的名称，请用你自己的知识补全信息，不确定的留空字符串，不要编造。";
pub const WORK_GAMES: &str = "用户给出一个游戏的名称，请用你自己的知识补全信息，不确定的留空字符串，不要编造。";

pub fn work_key(module: &str) -> &'static str {
    match module {
        "books" => "fill.books",
        "films" => "fill.films",
        _ => "fill.games",
    }
}

/// `part` (mine or `WORK_*`) and the JSON it answers in, with the module's 类型.
pub fn work_prompt(part: &str, module: &str, kinds: &[String]) -> String {
    if module == "games" {
        return format!(
            "{part}只输出一个 JSON 对象：{{\"country\": \"做这个游戏的公司所在的国家（中文，如 日本）\", \"kind\": \"从这些类型里选一个：{}；都不合适就留空\"}}",
            kinds.join("、")
        );
    }
    let who = if module == "books" { "作者" } else { "导演" };
    format!(
        "{part}只输出一个 JSON 对象：{{\"creator\": \"{who}（多人用「 / 」隔开，用常见的中文译名）\", \"country\": \"国家（中文，如 美国）\", \"kind\": \"从这些类型里选一个：{}；都不合适就留空\"}}",
        kinds.join("、")
    )
}

pub fn parse_work(reply: &str, kinds: &[(i64, String)]) -> Result<WorkFill, String> {
    let v = json_in(reply).filter(Value::is_object).ok_or("模型的回答看不懂，再试一次吧")?;
    let kind = field(&v, "kind", 20);
    Ok(WorkFill {
        creator: field(&v, "creator", 100),
        country: field(&v, "country", 30),
        kind_id: kind.and_then(|k| kinds.iter().find(|(_, n)| *n == k).map(|(id, _)| *id)),
    })
}

/// 补全: 书单 / 影单检索 first (when on); the model only fills what it didn't find
/// (and is not even started when it found everything). 玩物有志 has no lookup: the model fills 国家 and 类型.
#[tauri::command]
pub async fn youzi_fill_work(app: AppHandle, module: String, title: String) -> Result<WorkFill, String> {
    let (app, module, title) = (&app, module.as_str(), title.as_str());
    if !matches!(module, "books" | "films" | "games") {
        return Err("只能补全书、影视和游戏".into());
    }
    let title = title.trim();
    if title.is_empty() {
        return Err("先填名称".into());
    }
    let names: Vec<(i64, String)> = app.state::<AppState>().with_db(|c| Ok(kinds::list(c, module)?.into_iter().map(|k| (k.id, k.name)).collect()))?;
    let looked = if module == "games" { None } else { super::super::skills::work(app, module, title, None).await.map(|w| WorkFill { kind_id: super::super::skills::works::kind_id(&names, w.kind.as_deref()), creator: w.creator, country: w.country }) };
    if let Some(f) = looked.as_ref().filter(|f| f.creator.is_some() && f.country.is_some() && f.kind_id.is_some()) {
        return Ok(f.clone());
    }
    let p = &app.state::<AppState>().youzi;
    let by_model = async {
        let route = route(p, Helper::Fill).await?;
        check(p, &route, module)?;
        let system = work_prompt(&part(p, work_key(module)), module, &names.iter().map(|(_, n)| n.clone()).collect::<Vec<_>>());
        parse_work(&ask(&route, &route.level, &system, &format!("名称：{}", common::clean(Some(title.chars().take(200).collect())).unwrap_or_default()), 512).await?, &names)
    }
    .await;
    match (looked, by_model) {
        // what the lookup found wins
        (Some(l), Ok(m)) => Ok(WorkFill { creator: l.creator.or(m.creator), country: l.country.or(m.country), kind_id: l.kind_id.or(m.kind_id) }),
        (Some(l), Err(_)) => Ok(l),
        (None, m) => m,
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobFill {
    pub company: Option<String>,
    pub position: Option<String>,
    pub location: Option<String>,
}

pub const JOB: &str = "从用户贴的招聘信息（JD）里找出公司名称、岗位名称、工作地点。";
pub(super) const JOB_FORMAT: &str = "只输出一个 JSON 对象：{\"company\": \"公司\", \"position\": \"岗位\", \"location\": \"城市（几个城市用「 / 」隔开）\"}；找不到的写空字符串，不要编造。";

/// `part` (mine or `JOB`) and the JSON it answers in.
pub fn job_prompt(part: &str) -> String {
    format!("{part}{JOB_FORMAT}")
}

pub fn parse_job(reply: &str) -> Result<JobFill, String> {
    let v = json_in(reply).filter(Value::is_object).ok_or("模型的回答看不懂，再试一次吧")?;
    Ok(JobFill { company: field(&v, "company", 100), position: field(&v, "position", 100), location: field(&v, "location", 100) })
}

#[tauri::command]
pub async fn youzi_fill_job(app: AppHandle, jd: String) -> Result<JobFill, String> {
    let (app, jd) = (&app, jd.as_str());
    let jd = jd.trim();
    if jd.is_empty() {
        return Err("先贴进 JD".into());
    }
    let p = &app.state::<AppState>().youzi;
    let route = route(p, Helper::Fill).await?;
    check(p, &route, "jobs")?;
    let jd: String = jd.chars().take(8000).collect();
    parse_job(&ask(&route, &route.level, &job_prompt(&part(p, JOB_KEY)), &jd, 512).await?)
}

pub const SPLIT: &str = "把用户的任务拆成 3～8 个具体、一次能做完的子任务，按先后顺序，避开已经有的子任务。";
pub(super) const SPLIT_FORMAT: &str = "只输出一个 JSON 数组，每项是一个子任务标题（20 字以内，不要编号），比如 [\"查资料\", \"写提纲\"]。";

pub const NOTE_TASKS: &str = "用户要把一条笔记转成待办。先看笔记里有几件要做的事：可能只有一件（整条笔记说的是一件事，就写一张），也可能有好几件（每件一张，按笔记里的顺序）；笔记里没提到的事不要加，已经转成待办的不要再写。每张待办卡片照下面的字段写，只写能从笔记里确定的；笔记里的日期词按笔记记下的那天算。";
pub(super) const NOTE_TASKS_FORMAT: &str = "只输出一个 JSON 数组，每项是一个对象，比如 [{\"title\": \"交水电费\", \"due_date\": \"2026-10-20\"}]；没有要做的事就输出 []。";

/// `part` (mine or `SPLIT`) and the JSON it answers in.
pub fn split_prompt(part: &str) -> String {
    format!("{part}{SPLIT_FORMAT}")
}

/// `part` (mine or `NOTE_TASKS`) and the JSON it answers in (the calendar and fields go after).
pub fn note_tasks_prompt(part: &str) -> String {
    format!("{part}{NOTE_TASKS_FORMAT}")
}

/// A reply's list: its JSON array, else one item per line (small models sometimes write `[一项]` lines).
pub(super) fn list_in(reply: &str) -> Vec<Value> {
    if let Some(Value::Array(a)) = json_in(reply) {
        return a;
    }
    reply
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.starts_with("```"))
        .map(|l| l.trim_matches(|c: char| "[]\"「」“”,，*•-– ".contains(c)).to_string())
        .filter(|l| !l.is_empty())
        .map(Value::String)
        .collect()
}

pub fn parse_list(reply: &str, max: usize, have: &[String]) -> Result<Vec<String>, String> {
    let items = list_in(reply);
    let mut out: Vec<String> = vec![];
    for it in &items {
        let s = it.as_str().map(String::from).or_else(|| it.get("title").and_then(Value::as_str).map(String::from)).unwrap_or_default();
        let s: String = s.trim().trim_start_matches(|c: char| c.is_ascii_digit() || ".、) ".contains(c)).chars().take(60).collect();
        if !s.is_empty() && !out.contains(&s) && !have.iter().any(|h| h.trim() == s) {
            out.push(s);
        }
    }
    out.truncate(max);
    if out.is_empty() {
        return Err("没拆出新的子任务".into());
    }
    Ok(out)
}

#[tauri::command]
pub async fn youzi_split_task(app: AppHandle, task_id: i64) -> Result<Vec<String>, String> {
    let app = &app;
    let p = &app.state::<AppState>().youzi;
    let route = route(p, Helper::Fill).await?;
    check(p, &route, "todo")?;
    let (user, have) = app.state::<AppState>().with_db(|c| {
        let t = todo::task(c, task_id)?;
        if t.task_type != todo::TaskType::Normal {
            return Err("只有普通任务能拆子任务".into());
        }
        let place = todo::tasks(c, Some(t.group_id), t.goal_id)?;
        let have: Vec<String> = place.iter().filter(|x| x.parent_id == Some(t.id)).map(|x| x.title.replace("**", "")).collect();
        let goal = t.goal_id.and_then(|g| todo::goal(c, g).ok()).map(|g| g.name);
        let mut user = format!("任务：{}", t.title.replace("**", ""));
        if let Some(n) = &t.note {
            user.push_str(&format!("\n内容：{}", n.replace("**", "")));
        }
        if let Some(g) = goal {
            user.push_str(&format!("\n属于目标：{g}"));
        }
        if let Some(d) = &t.due_date {
            user.push_str(&format!("\n截止：{d}"));
        }
        if !have.is_empty() {
            user.push_str(&format!("\n已经有的子任务：{}", have.join("、")));
        }
        Ok((user, have))
    })?;
    parse_list(&ask(&route, &route.level, &split_prompt(&part(p, SPLIT_KEY)), &user, 1024).await?, 8, &have)
}

/// The cards the model wrote for a note: each read like 一句话填好's task (the model's 分组 / 目标 kept), without a
/// title or already made from it left out; at most 12.
pub fn parse_note_tasks(reply: &str, places: &TaskPlaces, note: &str, have: &[String]) -> Result<Vec<QuickFill>, String> {
    let items = match json_in(reply) {
        Some(Value::Array(a)) => a,
        Some(v @ Value::Object(_)) => vec![v],
        _ => return Err("模型的回答看不懂，再试一次吧".into()),
    };
    let norm = |s: &str| s.replace("**", "").trim().to_lowercase();
    let mut out: Vec<QuickFill> = vec![];
    for it in items.iter().filter(|v| v.is_object()) {
        let f = places.read(it, note, false, false);
        let Some(title) = f.title.as_deref().map(norm) else { continue };
        if have.iter().any(|h| norm(h) == title) || out.iter().any(|o| o.title.as_deref().map(norm).as_deref() == Some(title.as_str())) {
            continue;
        }
        out.push(f);
    }
    out.truncate(12);
    if out.is_empty() {
        return Err("这条笔记里没看出要做的事".into());
    }
    Ok(out)
}

/// 念念不忘 柚子转为待办: the model decides how many tasks a note holds and writes each card (内容, 类型, 规则,
/// 时间, 位置…); those already made from it are left out. Nothing is added until the user picks.
#[tauri::command]
pub async fn youzi_note_tasks(app: AppHandle, note_id: i64) -> Result<Vec<QuickFill>, String> {
    let app = &app;
    let p = &app.state::<AppState>().youzi;
    let route = route(p, Helper::Fill).await?;
    check(p, &route, "notes")?;
    check(p, &route, "todo")?;
    let tasks = note_tasks_prompt(&part(p, NOTE_TASKS_KEY));
    let (system, user, places, content, have) = app.state::<AppState>().with_db(|c| {
        let today = todo::today(c)?;
        let n = crate::modules::notes::get(c, note_id)?;
        let have: Vec<String> = n.tasks.iter().map(|t| t.title.replace("**", "")).collect();
        let written: String = c.query_row("SELECT strftime('%Y-%m-%d', ?1, 'localtime')", [&n.created_at], |r| r.get(0)).unwrap_or_else(|_| today.clone());
        let places = TaskPlaces::of(c)?;
        let system = format!("{tasks}\n{}\n每项的字段：{}", calendar(&today), places.fields(false));
        let mut user = format!("笔记（记于 {written}）：\n{}", n.content.trim());
        if !have.is_empty() {
            user.push_str(&format!("\n\n已经转成的待办：{}", have.join("、")));
        }
        Ok((system, user, places, n.content, have))
    })?;
    parse_note_tasks(&ask(&route, &route.level, &system, &user, 2048).await?, &places, &content, &have)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemIdea {
    pub name: String,
    pub kind_id: Option<i64>,
}

/// 可能漏带的's part (mine to change: `TRIP_KEY`).
pub const TRIP: &str = "用户要出门。按目的地、天数和季节，结合他以前常带的东西，建议这次清单里可能漏的东西（最多 12 件，最重要的在前），不要重复清单里已有的。";

/// `part` (mine or `TRIP`) and the JSON it answers in, with the 类别.
pub fn trip_prompt(part: &str, kinds: &[String]) -> String {
    format!(
        "{part}只输出一个 JSON 数组，每项 {{\"name\": \"物品名（10 字以内）\", \"kind\": \"从这些类别里选：{}\"}}。",
        kinds.join("、")
    )
}

pub fn parse_items(reply: &str, kinds: &[(i64, String)], have: &[String]) -> Result<Vec<ItemIdea>, String> {
    let v = json_in(reply).ok_or("模型的回答看不懂，再试一次吧")?;
    let items = v.as_array().ok_or("模型的回答看不懂，再试一次吧")?;
    let norm = |s: &str| s.trim().to_lowercase();
    let mut out: Vec<ItemIdea> = vec![];
    for it in items {
        let (name, kind) = match it {
            Value::String(s) => (s.clone(), None),
            v => (v.get("name").and_then(Value::as_str).unwrap_or("").to_string(), v.get("kind").and_then(Value::as_str).map(String::from)),
        };
        let name: String = name.trim().chars().take(40).collect();
        if name.is_empty() || have.iter().any(|h| norm(h) == norm(&name)) || out.iter().any(|o| norm(&o.name) == norm(&name)) {
            continue;
        }
        out.push(ItemIdea { name, kind_id: kind.and_then(|k| kinds.iter().find(|(_, n)| *n == k).map(|(id, _)| *id)) });
    }
    out.truncate(12);
    if out.is_empty() {
        return Err("没想到这次还缺什么".into());
    }
    Ok(out)
}

#[tauri::command]
pub async fn youzi_trip_missing(app: AppHandle, trip_id: i64) -> Result<Vec<ItemIdea>, String> {
    let app = &app;
    let p = &app.state::<AppState>().youzi;
    let route = route(p, Helper::Fill).await?;
    check(p, &route, "packing")?;
    let st = app.state::<AppState>();
    let (user, names, have) = st.with_db(|c| {
        let today = todo::today(c)?;
        let t = packing::trip(c, trip_id)?;
        let names: Vec<(i64, String)> = kinds::list(c, "packing")?.into_iter().map(|k| (k.id, k.name)).collect();
        let items = packing::items(c, packing::List::Trip, trip_id)?;
        let have: Vec<String> = items.iter().map(|i| i.name.clone()).collect();
        let usual: Vec<String> = packing::maybe_missing(c, trip_id)?.into_iter().take(30).map(|(n, _, k, _)| format!("{n}（{k} 次）")).collect();
        let mut user = format!("出行：{}", t.name);
        if let Some(d) = &t.depart_on {
            user.push_str(&format!("\n出发：{d}（今天 {today}）"));
        }
        if let Some(n) = &t.note {
            user.push_str(&format!("\n备注：{n}"));
        }
        user.push_str(&format!("\n这次的清单：{}", if have.is_empty() { "（还是空的）".to_string() } else { have.join("、") }));
        if !usual.is_empty() {
            user.push_str(&format!("\n模板和以前的出行里有、这次没有的：{}", usual.join("、")));
        }
        Ok((user, names, have))
    })?;
    let system = trip_prompt(&part(p, TRIP_KEY), &names.iter().map(|(_, n)| n.clone()).collect::<Vec<_>>());
    parse_items(&ask(&route, &route.level, &system, &user, 1024).await?, &names, &have)
}
