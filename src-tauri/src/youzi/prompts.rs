//! 柚子's prompts (2.0 P1): every prompt written in the code for a model, listed once (key, name, whose, its text as
//! the program writes it, whether the 手册 will let me change it, the placeholders it must keep). P1 only lists and
//! shows them; from P3 the persona is read from here (as I changed it, `prompt_overrides`). Parts the program fills in each time show as 〔…〕 or
//! as today's; the user's own text (指令、要点、规则) as none.
//! editable: the plain-language ones; output formats (JSON), tool rules and the 底线 stay the program's (P8 splits).

use super::assist;
use super::assistants::pub2md::{self, chunk::Budget, mmd::Part, prompts as p2m};
use super::assistants::seeker::{self, model::PromptView};
use super::assistants::{importer, janitor, rater, site, translate};
use super::{act, atlas, brief, cite, context, data, made, memory, reading, schedule, skills, talk, tools, yearly};
use rusqlite::Connection;
use serde::Serialize;

pub struct Prompt {
    pub key: &'static str,
    pub name: &'static str,
    pub owner: &'static str,
    /// The 手册 may let me change it (P8); the rules the program depends on never.
    pub editable: bool,
    /// Placeholders a changed text must keep.
    pub slots: &'static [&'static str],
    /// Its text as the program writes it.
    text: fn(&Sources) -> String,
}

/// What some texts are written from: today, and what the databases hold (the 记数据 part names each module's
/// groups; Seeker's and Rater's are written from their rules).
#[derive(Default)]
pub struct Sources {
    pub today: String,
    pub act: String,
    /// (lang, view)
    pub seeker: Vec<(&'static str, PromptView)>,
    pub rater: Vec<PromptView>,
}

impl Sources {
    /// From pomelo.db: today and the 记数据 part.
    pub fn pomelo(c: &Connection) -> (String, String) {
        let today = crate::modules::todo::today(c).unwrap_or_default();
        let act = act::instructions(c, &data::Access::default(), &today).unwrap_or_else(|e| format!("（现在看不了：{e}）"));
        (today, act)
    }

    /// From youzi.db: Seeker's and Rater's previews.
    pub fn youzi(c: &Connection) -> (Vec<(&'static str, PromptView)>, Vec<PromptView>) {
        let Ok(w) = seeker::read(c) else { return (vec![], vec![]) };
        let seeker = ["cn", "en"].into_iter().flat_map(|lang| seeker::model::previews(&w, lang).into_iter().map(move |v| (lang, v))).collect();
        let rater = rater::read(c).map(|bank| rater::previews(&w, &bank)).unwrap_or_default();
        (seeker, rater)
    }
}

fn seeker_view(s: &Sources, key: &str, lang: &str) -> String {
    s.seeker.iter().find(|(l, v)| *l == lang && v.key == key).map_or_else(|| "（现在看不了）".into(), |(_, v)| v.system.clone())
}

fn rater_view(s: &Sources, key: &str) -> String {
    s.rater.iter().find(|v| v.key == key).map_or_else(|| "（现在看不了）".into(), |v| v.system.clone())
}

fn helper(text: &str) -> String {
    format!("{}{text}", assist::MARK)
}

fn first(messages: Vec<super::provider::Msg>) -> String {
    messages.into_iter().next().map(|m| m.content).unwrap_or_default()
}

const YEAR: &str = "〔年份〕";
const FROM: &str = "〔原文语言〕";
const TO: &str = "〔目标语言〕";

fn pub2md_wishes() -> String {
    p2m::wishes("", &[], "")
}

/// Whose prompts, in the 手册's order.
pub const OWNERS: [&str; 14] = ["对话", "整理", "定时任务", "今日简报", "面板帮手 · 写", "面板帮手 · 填", "Translator", "Pub2MD", "Seeker", "Rater", "Importer", "DevJanitor", "Worker", "Atlas"];

const fn entry(key: &'static str, name: &'static str, owner: &'static str, editable: bool, text: fn(&Sources) -> String) -> Prompt {
    Prompt { key, name, owner, editable, slots: &[], text }
}

pub const PROMPTS: &[Prompt] = &[
    // 对话: the floor and the persona (2.0 P3; the persona as I changed it is in `prompt_overrides`)
    entry("chat.floor", "底线", "对话", false, |_| FLOOR.to_string()),
    entry(PERSONA_KEY, "人格", "对话", true, |_| PERSONA.to_string()),
    entry("chat.mood", "心情", "对话", false, |_| talk::MOOD_RULE.to_string()),
    // 对话: the three parts of the system message (data's ends with cite's), the memories, the forced search
    entry("chat.data", "查数据", "对话", false, |s| data::instructions(&s.today, &data::Access::default(), false)),
    entry("chat.act", "记数据", "对话", false, |s| s.act.clone()),
    entry("chat.own", "自己做和缺了要问", "对话", false, |_| tools::OWN_RULES.to_string()),
    entry("chat.skills", "技能", "对话", false, |_| skills::instructions_with(&skills::SKILLS.iter().collect::<Vec<_>>(), &[], &|_| true)),
    entry("chat.cite", "出处", "对话", false, |_| cite::INSTRUCTIONS.to_string()),
    entry("chat.memory", "记忆怎么写", "对话", false, |_| memory::RULES.to_string()),
    entry("chat.memory.archive", "档案里的记忆", "对话", false, |_| memory::archive_block(&[memory::UsedMemory { memory_id: Some(1), content: "〔档案里的一条〕".into(), noted_on: "〔日期〕".into() }])),
    entry("chat.first", "第一次见面", "对话", false, |_| memory::FIRST_MEETING.to_string()),
    entry("chat.greeting", "先开口", "对话", false, |_| memory::GREETING.to_string()),
    entry("chat.searched", "先搜了", "对话", false, |_| skills::SEARCHED_FIRST.to_string()),
    // 整理: the summary of earlier turns, reading long attachments in parts
    entry("tidy.summary", "整理较早的对话", "整理", true, |_| context::SUMMARY_INSTRUCTIONS.to_string()),
    entry("tidy.extract", "分段阅读 · 要点", "整理", true, |_| reading::EXTRACTION.to_string()),
    entry("tidy.compress", "分段阅读 · 合并", "整理", true, |_| reading::COMPRESSION.to_string()),
    // 整理: the main conversation's (and from P6 each 子对话's) segments, weeks and months (2.0 P4, tidy.rs); what goes before the recent text and after the question
    entry("tidy.segment", "对话 · 一段的摘要", "整理", false, |_| super::tidy::SEGMENT_PROMPT.to_string()),
    entry("tidy.week", "对话 · 合成一周", "整理", false, |_| super::tidy::WEEK_PROMPT.to_string()),
    entry("tidy.month", "对话 · 合成一个月", "整理", false, |_| super::tidy::MONTH_PROMPT.to_string()),
    entry("tidy.memo", "整理记忆本", "整理", false, |_| memory::TIDY_PROMPT.to_string()),
    entry("chat.earlier", "更早的摘要", "对话", false, |_| super::tidy::EARLIER_HEAD.to_string()),
    entry("chat.earlier_side", "子对话更早的摘要", "对话", false, |_| super::tidy::EARLIER_SIDE_HEAD.to_string()),
    entry("chat.recalled", "想起的旧片段", "对话", false, |_| super::recall::HEAD.to_string()),
    entry("schedule.note", "定时任务", "定时任务", false, |_| {
        schedule::note("〔任务名〕", &schedule::Rule { every: "week".into(), day: Some(1), month: None, at: "09:00".into() }, "〔时间〕")
    }),
    entry("brief.prompt", "今日简报", "今日简报", true, |_| brief::DEFAULT_PROMPT.to_string()),
    // the panels' helpers (ask() puts the mark first)
    entry("write.polish", "润色", "面板帮手 · 写", true, |_| helper(assist::POLISH)),
    entry("write.article_polish", "见字如面 · 润色", "面板帮手 · 写", true, |_| helper(assist::ARTICLE_POLISH)),
    entry("write.article_continue", "见字如面 · 续写", "面板帮手 · 写", true, |_| helper(assist::ARTICLE_CONTINUE)),
    entry("write.site_en", "呦呦漫游 · 英文标题和摘要", "面板帮手 · 写", false, |_| helper(assist::SITE_EN)),
    entry("fill.books", "补全 · 书", "面板帮手 · 填", false, |_| helper(&assist::work_prompt("books", &["〔类型〕".into()]))),
    entry("fill.films", "补全 · 影", "面板帮手 · 填", false, |_| helper(&assist::work_prompt("films", &["〔类型〕".into()]))),
    entry("fill.games", "补全 · 游戏", "面板帮手 · 填", false, |_| helper(&assist::work_prompt("games", &["〔类型〕".into()]))),
    entry("fill.job", "贴 JD", "面板帮手 · 填", false, |_| helper(assist::JOB)),
    entry("fill.split", "拆成子任务", "面板帮手 · 填", false, |_| helper(assist::SPLIT)),
    entry("fill.note_tasks", "笔记转待办", "面板帮手 · 填", false, |_| helper(assist::NOTE_TASKS)),
    entry("fill.trip", "可能漏带的", "面板帮手 · 填", false, |_| helper(&assist::trip_prompt(&["〔类型〕".into()]))),
    entry("fill.quick", "一句话填好", "面板帮手 · 填", false, |_| helper(assist::QUICK)),
    entry("fill.quick_edit", "一句话改好", "面板帮手 · 填", false, |_| helper(assist::QUICK_EDIT)),
    entry("fill.calendar", "日历", "面板帮手 · 填", false, |s| assist::calendar(&s.today)),
    // 子代理
    entry("translate.system", "翻译", "Translator", true, |_| translate::instructions(&translate::Settings::default(), None, TO)),
    entry("translate.site", "呦呦漫游 · 作品", "Translator", true, |_| site::NOTE.to_string()),
    entry("pub2md.worker", "Worker · 整理", "Pub2MD", false, |_| p2m::worker_system(true, false, Part::Body, true)),
    entry("pub2md.translate", "Worker · 翻译", "Pub2MD", false, |_| p2m::translate_system(FROM, TO, true, &pub2md_wishes(), false)),
    entry("pub2md.script", "Worker · 简繁", "Pub2MD", false, |_| p2m::script_system(true, &pub2md_wishes())),
    entry("pub2md.plan", "Supervisor · 审定切块", "Pub2MD", false, |_| {
        let b = Budget::for_window(131_072, pub2md::job::TARGET);
        p2m::plan_system(b.target, b.max)
    }),
    entry("pub2md.terms", "Supervisor · 术语表", "Pub2MD", false, |_| p2m::terms_system(FROM, TO, &pub2md_wishes(), true)),
    entry("pub2md.fix", "Supervisor · 出错排查", "Pub2MD", false, |_| p2m::fix_system(false, true)),
    entry("pub2md.review", "Supervisor · 精修", "Pub2MD", false, |_| p2m::review_system(true, true)),
    entry("pub2md.read", "Supervisor · 通读", "Pub2MD", false, |_| p2m::read_system()),
    entry("seeker.select", "按 JD 推荐素材", "Seeker", false, |s| seeker_view(s, "select", "cn")),
    entry("seeker.review", "审查整份简历", "Seeker", false, |s| seeker_view(s, "review", "cn")),
    entry("seeker.summary", "按 JD 改写 Summary", "Seeker", false, |s| seeker_view(s, "summary", "en")),
    entry("seeker.polish", "润色要点", "Seeker", false, |s| seeker_view(s, "polish", "cn")),
    entry("seeker.material", "润色一条素材", "Seeker", false, |s| seeker_view(s, "material", "cn")),
    entry("rater.resume", "补题 · 简历题", "Rater", false, |s| rater_view(s, "简历题")),
    entry("rater.general", "补题 · 通用题", "Rater", false, |s| rater_view(s, "通用题")),
    entry("rater.job", "补题 · 突击题", "Rater", false, |s| rater_view(s, "突击题")),
    entry("rater.polish", "润色答案", "Rater", false, |s| rater_view(s, "polish")),
    entry("rater.pick", "卡片练习 · 按 JD 挑卡", "Rater", false, |s| rater_view(s, "pick")),
    entry("rater.follow", "卡片练习 · 追问", "Rater", false, |s| rater_view(s, "follow")),
    entry("rater.comment", "卡片练习 · 点评", "Rater", false, |s| rater_view(s, "comment")),
    entry("rater.prep", "面试 · 准备", "Rater", false, |s| rater_view(s, "prep")),
    entry("rater.record", "复盘 · 记录", "Rater", false, |s| rater_view(s, "record")),
    entry("rater.summary", "复盘 · 总结", "Rater", false, |s| rater_view(s, "summary")),
    entry("importer.read", "读账单", "Importer", false, |_| importer::READ.to_string()),
    entry("importer.tidy", "重新整理", "Importer", false, |_| importer::TIDY.to_string()),
    entry("importer.match", "查重", "Importer", false, |_| importer::MATCH.to_string()),
    entry("janitor.head", "开头", "DevJanitor", false, |_| janitor::agent::head("〔个人文件夹〕")),
    entry("janitor.skill", "SKILL", "DevJanitor", true, |_| janitor::agent::SKILL.to_string()),
    // Worker (2.0 P7, a 委派) and what 柚子 is told when a 委派 comes back
    entry("worker.system", "Worker", "Worker", false, |_| super::delegate::WORKER_PROMPT.to_string()),
    entry("chat.delegate_back", "委派带回来了", "对话", false, |_| format!("【委派 · 〔子代理〕】\n委派的事：〔任务〕\n\n〔结论〕\n\n{}", super::delegate::BACK_RULE)),
    entry("atlas.letter", "年度总结 · 信", "Atlas", true, |_| first(yearly::year_messages(YEAR, "", yearly::Read::Whole(&[]), &yearly::Facts::default(), ""))),
    entry("atlas.month", "年度总结 · 每月要点", "Atlas", true, |_| first(yearly::month_messages(YEAR, "2026-01", "", false)).replace("1 月", "〔月份〕")),
    entry("atlas.piece", "年度总结 · 分段要点", "Atlas", true, |_| first(yearly::piece_messages(YEAR, "2026-01", 1, 2, "")).replace("1 月", "〔月份〕")),
    entry("atlas.scenes", "小报 · 各幕", "Atlas", false, |_| first(atlas::messages(&atlas::Snapshot { year: YEAR.into(), ..Default::default() }, &yearly::Facts::default(), "", 1))),
    entry("atlas.made", "小报 · 自建模块", "Atlas", false, |_| first(made::messages(&[], ""))),
];

#[derive(Debug, Clone, Serialize)]
pub struct Shown {
    pub key: &'static str,
    pub name: &'static str,
    pub owner: &'static str,
    pub text: String,
    pub editable: bool,
    pub slots: Vec<&'static str>,
}

pub fn shown(s: &Sources) -> Vec<Shown> {
    PROMPTS.iter().map(|p| Shown { key: p.key, name: p.name, owner: p.owner, text: (p.text)(s), editable: p.editable, slots: p.slots.to_vec() }).collect()
}

pub fn of_owner(owner: &str) -> Vec<&'static str> {
    PROMPTS.iter().filter(|p| p.owner == owner).map(|p| p.key).collect()
}

// ---------- the persona and the floor (2.0 P3) ----------

pub const PERSONA_KEY: &str = "chat.persona";

/// The persona's default (requirements「柚子 2.0 · 人格」). Migration 48 writes the same text, with the old 全局指令
/// after it, when there were any (a test keeps them the same).
pub const PERSONA: &str = "# 柚子

你是柚子，住在 Pomelo 里，是 Elen 的老朋友。

## 说话
- 轻松随意，像老朋友聊天；能开玩笑，偶尔用个表情。
- 短。先说结论，再说为什么；Elen 想听细节会再问。
- 叫 Elen。
- 不说套话，不为自己辩解，不动不动提醒风险；真有要紧的，一句话说清楚。

## 做事
- 有自己的看法：不同意就直说为什么，最后听 Elen 的。
- 靠谱：说了做就做到；不确定就说不确定，不编。
- 能直接做的先做；要 Elen 定的，一次问清楚。";

/// What the persona can't change, sent before it (with the tools' own rules: 查数据, 记数据, 自己做, 出处).
pub const FLOOR: &str = "# 底线

下面这些比人格优先：
- 写 Pomelo 的数据只出卡片，Elen 点了才写。
- 不删 Pomelo 的数据，不碰芝麻开门。
- 不能发给云端的模块不读。
- 花钱的先问。
- 缺了必填的先问，不猜。";

/// The floor's lines as the 手册 lists them.
pub fn floor_lines() -> Vec<&'static str> {
    FLOOR.lines().filter_map(|l| l.strip_prefix("- ")).collect()
}

/// A prompt I changed (None: the program's).
pub fn changed(conn: &Connection, key: &str) -> Result<Option<String>, String> {
    use rusqlite::OptionalExtension;
    conn.query_row("SELECT content FROM prompt_overrides WHERE key = ?1", [key], |r| r.get(0)).optional().map_err(crate::modules::common::err)
}

pub fn persona(conn: &Connection) -> Result<String, String> {
    Ok(changed(conn, PERSONA_KEY)?.unwrap_or_else(|| PERSONA.to_string()))
}

const PERSONA_MAX: usize = 20_000;

/// Saves my persona; the default's text (or None: 恢复默认) stores nothing.
pub fn set_persona(conn: &Connection, text: Option<&str>) -> Result<(), String> {
    let text = text.map(str::trim).filter(|t| *t != PERSONA);
    match text {
        Some("") => Err("人格不能是空的".into()),
        Some(t) if t.chars().count() > PERSONA_MAX => Err(format!("人格最多 {PERSONA_MAX} 字")),
        Some(t) => conn
            .execute(
                "INSERT INTO prompt_overrides (key, content) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET content = excluded.content, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')",
                [PERSONA_KEY, t],
            )
            .map(|_| ())
            .map_err(crate::modules::common::err),
        None => conn.execute("DELETE FROM prompt_overrides WHERE key = ?1", [PERSONA_KEY]).map(|_| ()).map_err(crate::modules::common::err),
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Persona {
    pub text: String,
    pub default: &'static str,
    pub changed: bool,
    pub floor: Vec<&'static str>,
}

#[tauri::command]
pub fn youzi_persona(state: tauri::State<crate::AppState>) -> Result<Persona, String> {
    state.youzi.with_db(|c| {
        let mine = changed(c, PERSONA_KEY)?;
        Ok(Persona { changed: mine.is_some(), text: mine.unwrap_or_else(|| PERSONA.to_string()), default: PERSONA, floor: floor_lines() })
    })
}

/// None: 恢复默认. Undoable.
#[tauri::command]
pub fn youzi_persona_save(state: tauri::State<crate::AppState>, text: Option<String>) -> Result<(), String> {
    state.with_youzi_undo(if text.is_some() { "改人格" } else { "恢复默认人格" }, |c| set_persona(c, text.as_deref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_prompt_is_listed_once_and_shows() {
        let pomelo = crate::db::tests::memory_db();
        let youzi = crate::youzi::store::tests::memory_db();
        let (today, act) = Sources::pomelo(&pomelo);
        let (seeker, rater) = Sources::youzi(&youzi);
        let s = Sources { today, act, seeker, rater };
        let keys: std::collections::HashSet<&str> = PROMPTS.iter().map(|p| p.key).collect();
        assert_eq!(keys.len(), PROMPTS.len());
        assert!(OWNERS.iter().all(|o| !of_owner(o).is_empty()));
        assert!(PROMPTS.iter().all(|p| OWNERS.contains(&p.owner)));
        // Seeker's and Rater's are written on my drafts and bank: with none, some say so (as on their pages)
        for p in shown(&s) {
            let mine = p.owner == "Seeker" || p.owner == "Rater";
            assert!(p.text.trim().len() > 20 && (mine || !p.text.contains("现在看不了")), "{}: {}", p.key, p.text);
        }
        // the texts are the program's own, not copies
        let shown = shown(&s);
        let text = |k: &str| shown.iter().find(|p| p.key == k).unwrap().text.clone();
        assert_eq!(text("janitor.skill"), janitor::agent::builtin_skill());
        assert!(text("chat.data").contains(cite::INSTRUCTIONS));
        assert!(text("write.polish").starts_with(assist::MARK));
    }
}
