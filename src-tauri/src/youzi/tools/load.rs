//! The model's on-demand directory and explicit load records.
use super::*;
use crate::modules::common;

pub const TOOL: &str = "pomelo_tools";
pub const STATE: &str = "loaded";
/// Silent preload record in `run_queries` (hidden from 「查了」 like PAGE_CALL, read back by `records`).
pub const PRELOAD_CALL: &str = "__preload__";

pub fn name(tool: &Value) -> &str {
    tool["function"]["name"].as_str().unwrap_or("")
}

pub fn definition(directory: &str) -> Value {
    let description = if directory.is_empty() {
        "按名加载按需工具，下次请求起可用".to_string()
    } else {
        format!("按名加载下列工具，下次请求起可用\n{directory}")
    };
    serde_json::json!({"type":"function","function":{
        "name":TOOL,"description":description,
        "parameters":{"type":"object","properties":{"names":{"type":"array","items":{"type":"string"},"minItems":1,"maxItems":8}},"required":["names"]}
    }})
}

pub fn resident(n: &str, temp: bool) -> bool {
    if temp {
        return matches!(n, "pomelo_search" | "pomelo_read" | "pomelo_ask_user" | "pomelo_open" | TOOL);
    }
    matches!(n, "pomelo_todo" | "pomelo_media" | "pomelo_drawing" | "pomelo_packing" | "pomelo_finance" | "pomelo_jobs" | "pomelo_notes" | "pomelo_articles" | "pomelo_days" | "pomelo_bookmarks" | "pomelo_lists" | "pomelo_progress" | "pomelo_search" | "pomelo_recall" | "pomelo_read" | "pomelo_write_entry" | "pomelo_set_balance" | "pomelo_write_task" | "pomelo_write_job" | "pomelo_write_work" | "pomelo_write_trip" | "pomelo_write_note" | "pomelo_write_article" | "pomelo_seeker" | "pomelo_ask_user" | "pomelo_find_work" | "pomelo_memory" | "pomelo_delegate" | "pomelo_open" | skills::web::TOOL | TOOL)
}

/// How the 手册 labels a tool's loading mode in conversations (None for assistant-only tools).
pub fn handbook_loading(n: &str, scenes: &[Scene]) -> Option<&'static str> {
    if !scenes.iter().any(|s| matches!(s, Scene::Chat | Scene::Scheduled | Scene::Worker)) {
        return None;
    }
    if resident(n, false) {
        Some("常驻")
    } else if matches!(n, skills::KB_TOOL | skills::files::TOOL | mine::TOOL) {
        Some("预带")
    } else {
        Some("按需")
    }
}

/// One-line summary (≤ 30 chars) for every Pomelo tool that may appear in a directory.
pub fn summary_of(n: &str) -> Option<&'static str> {
    Some(match n {
        "pomelo_todo" => "查待办、日程、目标和完成情况",
        "pomelo_media" => "查书、影视、游戏的清单和口味",
        "pomelo_drawing" => "查画画课程和练习进度",
        "pomelo_packing" => "查出行清单和打包状态",
        "pomelo_finance" => "查收支明细、预算、固定支出和资产",
        "pomelo_jobs" => "查求职投递、进展和跟进",
        "pomelo_notes" => "查笔记和标签",
        "pomelo_articles" => "查文章和长笔记",
        "pomelo_days" => "查生日、纪念日和证件到期",
        "pomelo_bookmarks" => "查收藏的网址和分类",
        "pomelo_lists" => "查自建清单模块的内容",
        "pomelo_progress" => "查自建进度模块的进展",
        "pomelo_recall" => "翻以前聊过的话",
        "pomelo_write_entry" => "提议记或改收支、退款、固定收支",
        "pomelo_set_balance" => "提议更新资产余额",
        "pomelo_write_task" => "提议新建或修改待办任务",
        "pomelo_write_job" => "提议新建或修改求职投递",
        "pomelo_write_work" => "提议新增或修改书、影视记录",
        "pomelo_finish_lesson" => "提议更新画画课节状态和备注",
        "pomelo_write_trip" => "提议新建出行或改打包清单",
        "pomelo_write_note" => "提议记一条或改一条笔记",
        "pomelo_write_article" => "提议新建或修改文章",
        "pomelo_write_bookmark" => "提议收一个网址、建文件夹或改动",
        "pomelo_write_day" => "提议记一个日子或改动",
        "pomelo_write_item" => "提议给自建清单、进度模块加改条目和课程",
        "pomelo_delete" => "提议删除任何模块里的记录",
        "pomelo_janitor_info" => "查磁盘扫描结果和开发环境",
        "pomelo_seeker" => "查简历、求职素材、面试题库和练习",
        "pomelo_find_work" => "上网核对书或影视的作者、导演和年份",
        "pomelo_schedule" => "新建、修改或管理定时任务",
        "pomelo_side_open" => "提议新建子对话",
        "pomelo_kb_add" => "提议往知识库添加文件夹或网页",
        "pomelo_qbank" => "依据资料生成或改写面试题",
        "pomelo_skill" => "读「我的技能」全文",
        _ => return None,
    })
}

pub fn directory(defs: &[Value]) -> String {
    let cat = enginekit::known();
    let mut lines = vec![];
    for n in defs.iter().map(name) {
        if let Some(s) = spec_of(n) {
            let summary = summary_of(n).unwrap_or(s.label);
            lines.push(format!("{n}：{summary}"));
        }
    }
    lines.push(engine_core::tool::index(cat.tools.iter().filter(|(_, s)| defs.iter().any(|d| name(d) == s.name)).map(|(_, s)| s)));
    lines.into_iter().filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

/// An engine's tools given at once with an attachment of its kind (`<engine>_<this>`); its others are in the directory.
pub fn with_attachment(engine: &str) -> &'static [&'static str] {
    match engine {
        "ppt" => &["read", "find"],
        "image" => &["info", "ocr", "find", "crop"],
        "audio" => &["info", "read", "find", "transcribe"],
        _ => &["read", "find", "outline"],
    }
}

pub fn page_tools(module: &str) -> &[&str] {
    match module {
        "todo" => &["pomelo_todo", "pomelo_write_task", "pomelo_delete"],
        "finance" => &["pomelo_finance", "pomelo_write_entry", "pomelo_set_balance", "pomelo_delete"],
        "books" | "films" | "games" => &["pomelo_media", "pomelo_write_work", "pomelo_delete"],
        "drawing" => &["pomelo_drawing", "pomelo_finish_lesson", "pomelo_delete"],
        "packing" => &["pomelo_packing", "pomelo_write_trip", "pomelo_delete"],
        "jobs" => &["pomelo_jobs", "pomelo_write_job", "pomelo_delete"],
        "notes" => &["pomelo_notes", "pomelo_write_note", "pomelo_delete"],
        "articles" => &["pomelo_articles", "pomelo_write_article", "pomelo_delete"],
        "days" => &["pomelo_days", "pomelo_write_day", "pomelo_delete"],
        "bookmarks" => &["pomelo_bookmarks", "pomelo_write_bookmark", "pomelo_delete"],
        "janitor" => &["pomelo_janitor_info"],
        "seeker" | "rater" => &["pomelo_seeker"],
        m if m.starts_with("list/") => &["pomelo_lists", "pomelo_write_item", "pomelo_delete"],
        m if m.starts_with("progress/") => &["pomelo_progress", "pomelo_write_item", "pomelo_delete"],
        _ => &[],
    }
}

/// The record's successful names, separate from its display text and from the model's requested names.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Loaded {
    pub names: Vec<String>,
    #[serde(default)]
    pub attachments: Vec<String>,
    #[serde(default)]
    pub files: bool,
}

pub fn records(conn: &Connection, message: i64) -> Result<Vec<Loaded>, String> {
    let mut st = conn.prepare("SELECT q.arguments FROM run_queries q JOIN messages m ON m.run_id = q.run_id WHERE m.id = ?1 AND q.tool = ?2 AND q.state = ?3 ORDER BY q.position").map_err(common::err)?;
    let rows = st.query_map(rusqlite::params![message, TOOL, STATE], |r| r.get::<_, String>(0)).map_err(common::err)?;
    let mut out = vec![];
    for r in rows {
        let raw = r.map_err(common::err)?;
        out.push(serde_json::from_str(&raw).map_err(common::err)?);
    }
    Ok(out)
}

pub fn requested(arguments: &str) -> Result<Vec<String>, String> {
    let v: Value = serde_json::from_str(arguments).map_err(|_| "names 必须是工具名数组（1–8 个）".to_string())?;
    let names = v["names"].as_array().filter(|a| (1..=8).contains(&a.len())).ok_or("names 必须是工具名数组（1–8 个）")?;
    names.iter().map(|n| n.as_str().filter(|n| !n.is_empty()).map(|n| current(n).to_string()).ok_or("names 必须是工具名数组（1–8 个）".to_string())).collect()
}

/// Combine the records in path and call order; a name keeps its first position.
pub fn restored(records: impl IntoIterator<Item = Loaded>) -> Loaded {
    let mut out = Loaded::default();
    for record in records {
        for (dst, src) in [(&mut out.names, record.names), (&mut out.attachments, record.attachments)] {
            for n in src {
                if !dst.contains(&n) {
                    dst.push(n);
                }
            }
        }
        out.files |= record.files;
    }
    out
}

/// The nearest names in this scene's directory (a typo may be anywhere in the name).
pub fn near(want: &str, defs: &[Value]) -> String {
    let mut names: Vec<_> = defs.iter().map(name).collect();
    names.sort_by_key(|n| {
        let mut row: Vec<usize> = (0..=n.len()).collect();
        for (i, a) in want.bytes().enumerate() {
            let mut prev = row[0];
            row[0] = i + 1;
            for (j, b) in n.bytes().enumerate() {
                let old = row[j + 1];
                row[j + 1] = (prev + usize::from(a != b)).min(row[j] + 1).min(old + 1);
                prev = old;
            }
        }
        row[n.len()]
    });
    names.into_iter().take(3).collect::<Vec<_>>().join("、")
}
