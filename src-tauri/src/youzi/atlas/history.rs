//! Atlas's page: every run kept (history), opened with the design it was made for.

use super::*;

/// A row of the history.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: i64,
    pub year: String,
    pub until: Option<String>,
    pub created_at: String,
    /// `<id>@<version>`; rows from before designs had names count as the first one.
    pub design: String,
    /// Scenes told (0: that step failed, `error`).
    pub scenes: i64,
    pub error: Option<String>,
    pub model_name: String,
    /// Its conversation under 定时 (None once deleted).
    pub session_id: Option<i64>,
}

/// Rows written before `design` existed were made for the first design.
pub(super) const FIRST_DESIGN: &str = "tabloid@1.0.0";

pub fn list(c: &Connection) -> Result<Vec<Entry>, String> {
    rows(
        c,
        "SELECT a.id, a.year, a.until, a.created_at, a.design, a.scenes, a.error, a.model_name, r.session_id
         FROM year_atlas a LEFT JOIN runs r ON r.id = a.run_id ORDER BY a.year DESC, a.id DESC",
        [],
        |r| {
            let scenes: Option<String> = r.get(5)?;
            Ok(Entry {
                id: r.get(0)?,
                year: r.get(1)?,
                until: r.get(2)?,
                created_at: r.get(3)?,
                design: r.get::<_, Option<String>>(4)?.unwrap_or_else(|| FIRST_DESIGN.into()),
                scenes: scenes.and_then(|s| serde_json::from_str::<Vec<serde_json::Value>>(&s).ok()).map_or(0, |v| v.len() as i64),
                error: r.get(6)?,
                model_name: r.get(7)?,
                session_id: r.get(8)?,
            })
        },
    )
}

/// One run in full, as a design draws it (visual-atelier schemes/pomelo/atlas/README.md「数据」).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Full {
    pub id: i64,
    pub year: String,
    pub until: Option<String>,
    pub created_at: String,
    pub design: String,
    pub model_name: String,
    pub letter: String,
    pub snapshot: Snapshot,
    pub scenes: Option<Vec<Scene>>,
    pub error: Option<String>,
}

pub fn get(c: &Connection, id: i64) -> Result<Full, String> {
    let row = c
        .query_row("SELECT year, until, created_at, design, model_name, letter, snapshot, scenes, error FROM year_atlas WHERE id = ?1", [id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?, r.get::<_, String>(6)?, r.get::<_, Option<String>>(7)?, r.get::<_, Option<String>>(8)?))
        })
        .optional()
        .map_err(err)?
        .ok_or("找不到这一份年度小报，可能已经被删除了")?;
    Ok(Full {
        id,
        year: row.0,
        until: row.1,
        created_at: row.2,
        design: row.3.unwrap_or_else(|| FIRST_DESIGN.into()),
        model_name: row.4,
        letter: row.5,
        snapshot: serde_json::from_str(&row.6).map_err(|e| format!("Atlas 的快照读不出来：{e}"))?,
        scenes: row.7.map(|s| serde_json::from_str(&s).map_err(|e| format!("Atlas 的各幕读不出来：{e}"))).transpose()?,
        error: row.8,
    })
}

pub fn delete(c: &Connection, id: i64) -> Result<(), String> {
    match c.execute("DELETE FROM year_atlas WHERE id = ?1", [id]).map_err(err)? {
        0 => Err("找不到这一份年度小报，可能已经被删除了".into()),
        _ => Ok(()),
    }
}

/// A year with records and how many (notes, things done, trips): what 补做 can be asked for.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YearCount {
    pub year: String,
    pub records: i64,
}

pub fn years(c: &Connection) -> Result<Vec<YearCount>, String> {
    rows(
        c,
        "SELECT y, count(*) FROM (
           SELECT strftime('%Y', created_at, 'localtime') AS y FROM notes
           UNION ALL SELECT strftime('%Y', done_at, 'localtime') FROM todo_tasks WHERE done = 1 AND done_at IS NOT NULL
           UNION ALL SELECT substr(depart_on, 1, 4) FROM trips WHERE depart_on IS NOT NULL)
         WHERE y IS NOT NULL GROUP BY y ORDER BY y DESC",
        [],
        |r| Ok(YearCount { year: r.get(0)?, records: r.get(1)? }),
    )
}

/// 首页's envelope in the new year's first week (1 月 1～7 日): the newest whole-year run of the year just ended
/// (id, year). None on other days, or when that year has none.
pub fn envelope(c: &Connection, today: &str) -> Result<Option<(i64, String)>, String> {
    if &today[5..7] != "01" || &today[8..10] > "07" {
        return Ok(None);
    }
    let last = (today[..4].parse::<i64>().unwrap_or(1970) - 1).to_string();
    c.query_row("SELECT id, year FROM year_atlas WHERE year = ?1 AND until IS NULL ORDER BY id DESC LIMIT 1", [&last], |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(err)
}

/// The year a 年度总结 is being written for right now (schedule.rs sets it around the run).
pub(super) static WRITING: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub(crate) fn set_writing(year: Option<String>) {
    *WRITING.lock().unwrap_or_else(|e| e.into_inner()) = year;
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub entries: Vec<Entry>,
    pub years: Vec<YearCount>,
    pub writing: Option<String>,
    pub today: String,
    /// The design new runs are made for.
    pub design: String,
    /// The run 首页's envelope opens (the new year's first week).
    pub envelope: Option<i64>,
}

#[tauri::command]
pub fn atlas_overview(state: tauri::State<crate::AppState>) -> Result<Overview, String> {
    let (today, years) = state.with_db(|c| Ok((todo::today(c)?, years(c)?)))?;
    let (entries, envelope) = state.youzi.with_db(|c| Ok((list(c)?, envelope(c, &today)?.map(|e| e.0))))?;
    Ok(Overview { entries, years, writing: WRITING.lock().unwrap_or_else(|e| e.into_inner()).clone(), today, design: DESIGN.into(), envelope })
}

#[tauri::command]
pub fn atlas_get(state: tauri::State<crate::AppState>, id: i64) -> Result<Full, String> {
    state.youzi.with_db(|c| get(c, id))
}

/// Only from Atlas's page (the user): never an AI tool, never a schedule.
#[tauri::command]
pub fn atlas_delete(state: tauri::State<crate::AppState>, id: i64) -> Result<(), String> {
    state.with_youzi_undo("删除年度小报", |c| delete(c, id))
}

/// Folded under the letter: (label, Markdown).
pub fn preview(c: &Connection, run_id: i64) -> Result<Option<(String, String)>, String> {
    let Some(saved) = of_run(c, run_id)? else { return Ok(None) };
    let Some(scenes) = saved.scenes else {
        return Ok(Some(("Atlas · 各幕没写成".into(), format!("{}\n\n数字和记录的快照已经存下。", saved.error.unwrap_or_default()))));
    };
    let records: HashMap<&str, &Record> = saved.snapshot.records.iter().map(|r| (r.key.as_str(), r)).collect();
    let blocks: Vec<String> = scenes
        .iter()
        .filter(|s| !s.lines.is_empty() || !s.refs.is_empty())
        .map(|s| {
            let title = SCENES.iter().find(|x| x.0 == s.key).map_or(s.key.as_str(), |x| x.1);
            let mut out = format!("**{title}**　{}", s.lines.join(""));
            for r in s.refs.iter().filter_map(|r| records.get(r.as_str())) {
                let day = r.day.as_deref().map(|d| format!("（{} 年 {}）", &d[..4], md(d))).unwrap_or_default();
                out.push_str(&format!("\n> {}{day}", if r.kind == "note" { clip(&r.text, 60) } else { r.text.clone() }));
            }
            out
        })
        .collect();
    Ok(Some((format!("Atlas · {} 幕", scenes.len()), blocks.join("\n\n"))))
}

/// The mock model's scenes: every offered one, quoting the first records that fit.
pub fn mock_reply(user: &str) -> String {
    let section = |name: &str| user.split(&format!("【{name}】")).nth(1).map(|s| s.split("\n\n【").next().unwrap_or("").to_string()).unwrap_or_default();
    let keys: Vec<String> = section("可以写的幕").lines().filter_map(|l| l.strip_prefix("- ")?.split(' ').next().map(String::from)).collect();
    let refs: Vec<String> = section("可以引用的记录").lines().filter_map(|l| l.strip_prefix("- ")?.split(['（', ' ']).next().map(String::from)).collect();
    let first = |kinds: &[&str], n: usize| refs.iter().filter(|r| kinds.iter().any(|k| r.starts_with(&format!("{k}:")))).take(n).cloned().collect::<Vec<_>>();
    let echo: Vec<String> = section("两年同一天").lines().find(|l| l.starts_with("- ")).map(|l| l.split(['：', '；', '、', ' ']).filter(|x| x.contains(':')).map(|x| x.trim_start_matches("今年").trim_start_matches("去年").to_string()).collect()).unwrap_or_default();
    let scenes: Vec<serde_json::Value> = keys
        .iter()
        .map(|k| {
            let refs = match k.as_str() {
                "days" => first(&["note"], 1),
                "moments" => first(&["goal", "trip", "offer", "day"], 4),
                "works" => first(&["book", "film"], 2),
                "writing-moments" => first(&["article"], 4),
                "drawing" => first(&["course"], 1),
                "talks" => first(&["talk"], 2),
                "echo" => echo.iter().take(2).cloned().collect(),
                "prologue" => first(&["note", "day", "trip"], 3),
                _ => vec![],
            };
            let mut scene = serde_json::json!({ "key": k, "lines": [format!("（模拟）这是「{k}」这一幕的话。")], "refs": refs });
            if k == "talks" {
                // the conversations dealt out to three topics: one with its own bubble, one unknown kind, one other
                let talks = first(&["talk"], usize::MAX);
                let group = |i: usize| talks.iter().enumerate().filter(|(j, _)| j % 3 == i).map(|(_, r)| r.clone()).collect::<Vec<_>>();
                scene["topics"] = serde_json::json!([{ "name": "做饭", "kind": "cook", "refs": group(0) }, { "name": "塔罗", "kind": "tarot", "refs": group(1) }, { "name": "闲聊", "kind": "other", "refs": group(2) }]);
            }
            scene
        })
        .collect();
    serde_json::json!({ "scenes": scenes }).to_string()
}
