//! 柚子's prompts: every prompt written in the code for a model, listed once (key, name, whose, its text as
//! the program writes it, whether the 手册 will let me change it, the placeholders it must keep). The persona
//! is read from here (as I changed it, `prompt_overrides`). Parts the program fills in each time show as 〔…〕 or
//! as today's; the user's own text (指令、要点、规则) as none.
//! A prompt with a `part` is mine to change in the 手册: that part (the plain-language one) is stored as I changed it
//! (`prompt_overrides`, with the built-in text it replaced: `base`); the program adds the rest (output formats, tool rules,
//! what it fills in each time), so the whole text as sent is `text` with my parts. The 底线 and the tools' rules stay the
//! program's. A part's `slots` must stay in it. When the built-in part changes later, the 手册 marks mine (`upgraded`).
//! A built-in skill's part is its body only (skills/md.rs): what I changed before 2.2.6 was a whole SKILL.md, whose head
//! goes when it's read or saved (`own`, `stored`); the row stays as it is until I save again.

use super::assistants::pub2md::{self, chunk::Budget, mmd::Part, prompts as p2m};
use super::assistants::seeker::{self, model::PromptView};
use super::assistants::{importer, janitor, rater, site, translate};
use super::{act, atlas, brief, cite, data, made, memory, reading, schedule, skills, talk, tidy, tools, yearly};
use crate::modules::common::err;
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use std::collections::HashMap;

pub struct Prompt {
    pub key: &'static str,
    pub name: &'static str,
    pub owner: &'static str,
    /// The part I may change, as the program writes it (None: all the program's).
    pub part: Option<fn() -> String>,
    /// Placeholders a changed part must keep.
    pub slots: &'static [&'static str],
    /// The whole text as sent, with my parts (`Sources::part`).
    text: fn(&Sources) -> String,
}

impl Prompt {
    pub fn editable(&self) -> bool {
        self.part.is_some()
    }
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
    /// My parts (`prompt_overrides`).
    pub mine: HashMap<String, String>,
}

impl Sources {
    /// A part as I changed it, else the program's.
    pub fn part(&self, key: &str) -> String {
        self.mine.get(key).map(|m| super::tools::modern(m).into_owned()).unwrap_or_else(|| default_part(key).unwrap_or_default())
    }

    /// From pomelo.db: today and the 记数据 part.
    pub fn pomelo(c: &Connection) -> (String, String) {
        let today = crate::modules::todo::today(c).unwrap_or_default();
        let act = act::instructions(c, &data::Access::default(), &today).unwrap_or_else(|e| format!("（现在看不了：{e}）"));
        (today, act)
    }

    /// From youzi.db: Seeker's and Rater's previews (with my parts).
    pub fn youzi(c: &Connection) -> (Vec<(&'static str, PromptView)>, Vec<PromptView>) {
        let Ok(w) = seeker::read(c) else { return (vec![], vec![]) };
        let parts = |k: &str| part(c, k);
        let seeker = ["cn", "en"].into_iter().flat_map(|lang| seeker::model::previews(&w, lang, &parts).into_iter().map(move |v| (lang, v))).collect();
        let rater = rater::read(c).map(|bank| rater::previews(&w, &bank, &parts)).unwrap_or_default();
        (seeker, rater)
    }
}

fn seeker_view(s: &Sources, key: &str, lang: &str) -> String {
    s.seeker.iter().find(|(l, v)| *l == lang && v.key == key).map_or_else(|| "（现在看不了）".into(), |(_, v)| v.system.clone())
}

fn rater_view(s: &Sources, key: &str) -> String {
    s.rater.iter().find(|v| v.key == key).map_or_else(|| "（现在看不了）".into(), |v| v.system.clone())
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
pub const OWNERS: [&str; 13] = ["对话", "技能", "整理", "定时任务", "今日简报", "Translator", "Pub2MD", "Seeker", "Rater", "Importer", "DevJanitor", "Worker", "Atlas"];

/// The program's only.
const fn entry(key: &'static str, name: &'static str, owner: &'static str, _editable: bool, text: fn(&Sources) -> String) -> Prompt {
    Prompt { key, name, owner, part: None, slots: &[], text }
}

/// Mine to change: `part` is the built-in part, `slots` what it must keep, `text` the whole as sent.
const fn edit(key: &'static str, name: &'static str, owner: &'static str, part: fn() -> String, slots: &'static [&'static str], text: fn(&Sources) -> String) -> Prompt {
    Prompt { key, name, owner, part: Some(part), slots, text }
}

pub const PROMPTS: &[Prompt] = &[
    // 对话: the floor and the persona (the persona as I changed it is in `prompt_overrides`)
    entry("chat.floor", "底线", "对话", false, |_| FLOOR.to_string()),
    edit(PERSONA_KEY, "人格", "对话", || PERSONA.to_string(), &[], |s| s.part(PERSONA_KEY)),
    entry("chat.mood", "心情", "对话", false, |_| talk::MOOD_RULE.to_string()),
    // 对话: the three parts of the system message (data's ends with cite's), the memories
    entry("chat.data", "查数据", "对话", false, |s| data::instructions(&s.today, &data::Access::default(), &[cite::SEARCH, cite::READ, data::MEDIA_TOOL, skills::web::TOOL])),
    entry("chat.act", "记数据", "对话", false, |s| s.act.clone()),
    entry("chat.own", "自己做和缺了要问", "对话", false, |_| tools::OWN_RULES.to_string()),
    entry("chat.skills", "技能", "对话", false, |_| skills::instructions_with(&skills::SKILLS.iter().collect::<Vec<_>>(), &|_| true, &|k| skills::md::default(k).to_string())),
    entry("chat.files", "改文件", "对话", false, |_| format!("{}\n\n【这次的文件】\n{}\n{}", skills::file_rules(&|_| true, false), skills::toolbox::CAN_CHANGE, skills::toolbox::ONLY_NEW)),
    entry("chat.cite", "出处", "对话", false, |_| cite::INSTRUCTIONS.to_string()),
    entry("chat.memory", "记忆怎么写", "对话", false, |_| memory::RULES.to_string()),
    entry("chat.memory.archive", "档案里的记忆", "对话", false, |_| memory::archive_block(&[memory::UsedMemory { memory_id: Some(1), content: "〔档案里的一条〕".into(), noted_on: "〔日期〕".into() }])),
    entry("chat.first", "第一次见面", "对话", false, |_| memory::FIRST_MEETING.to_string()),
    entry("chat.greeting", "先开口", "对话", false, |_| memory::GREETING.to_string()),
    entry("chat.hello", "清空后先开口", "对话", false, |_| memory::HELLO.to_string()),
    // 技能: each built-in skill's body (skills/md.rs), what the 【技能】 part says about how to use it
    edit("skill.books", "书单检索", "技能", || skills::md::default(skills::BOOKS).to_string(), &[], |s| s.part("skill.books")),
    edit("skill.films", "影单检索", "技能", || skills::md::default(skills::FILMS).to_string(), &[], |s| s.part("skill.films")),
    edit("skill.web", "联网搜索", "技能", || skills::md::default(skills::WEB).to_string(), &[], |s| s.part("skill.web")),
    edit("skill.files", "读文件", "技能", || skills::md::default(skills::FILES).to_string(), &[], |s| s.part("skill.files")),
    edit("skill.kb", "知识库", "技能", || skills::md::default(skills::KB).to_string(), &[], |s| s.part("skill.kb")),
    edit("skill.pdf", "PDF 工具箱", "技能", || skills::md::default(skills::PDF).to_string(), &[], |s| s.part("skill.pdf")),
    edit("skill.word", "Word 工具箱", "技能", || skills::md::default(skills::WORD).to_string(), &[], |s| s.part("skill.word")),
    edit("skill.text", "文本工具箱", "技能", || skills::md::default(skills::TEXT).to_string(), &[], |s| s.part("skill.text")),
    edit("skill.excel", "Excel 工具箱", "技能", || skills::md::default(skills::EXCEL).to_string(), &[], |s| s.part("skill.excel")),
    edit("skill.seeker", "Seeker 资料", "技能", || skills::md::default(skills::SEEKER).to_string(), &[], |s| s.part("skill.seeker")),
    edit("skill.qbank_resume", "简历题", "技能", || skills::md::default(skills::QBANK_RESUME).to_string(), &[], |s| s.part("skill.qbank_resume")),
    edit("skill.qbank_general", "通用题", "技能", || skills::md::default(skills::QBANK_GENERAL).to_string(), &[], |s| s.part("skill.qbank_general")),
    edit("skill.qbank_job", "突击题", "技能", || skills::md::default(skills::QBANK_JOB).to_string(), &[], |s| s.part("skill.qbank_job")),
    // the toolboxes (the engine's write tools, drafts.rs): what a step says (all the toolboxes')
    entry("skill.excel.card", "工具箱 · 改好了", "技能", false, |_| format!("{}\n{}\n{}\n{}\n{}", super::drafts::CARDED, super::drafts::CARDED_NEW, super::drafts::CARDED_HELD, super::drafts::CARDED_NEW_HELD, super::drafts::NOT_CARDED)),
    // 对话: reading long attachments in parts (on the conversation's own model)
    edit(reading::EXTRACT_KEY, "分段阅读 · 要点", "对话", || reading::EXTRACTION.to_string(), &[], |s| s.part(reading::EXTRACT_KEY)),
    edit(reading::COMPRESS_KEY, "分段阅读 · 合并", "对话", || reading::COMPRESSION.to_string(), &[], |s| s.part(reading::COMPRESS_KEY)),
    // 整理: the main conversation's (and from P6 each 子对话's) segments, weeks and months (tidy.rs); what goes before the recent text and after the question
    edit(tidy::SEGMENT_KEY, "对话 · 一段的摘要", "整理", || tidy::SEGMENT_PART.to_string(), &[], |s| tidy::segment_prompt(&s.part(tidy::SEGMENT_KEY))),
    edit(tidy::WEEK_KEY, "对话 · 合成一周", "整理", || tidy::WEEK_PART.to_string(), &[], |s| format!("{}{}", tidy::MARK, s.part(tidy::WEEK_KEY))),
    edit(tidy::MONTH_KEY, "对话 · 合成一个月", "整理", || tidy::MONTH_PART.to_string(), &[], |s| format!("{}{}", tidy::MARK, s.part(tidy::MONTH_KEY))),
    edit(memory::TIDY_KEY, "整理记忆本", "整理", || memory::TIDY_PART.to_string(), &[], |s| memory::tidy_prompt(&s.part(memory::TIDY_KEY))),
    entry("chat.earlier", "更早的摘要", "对话", false, |_| super::tidy::EARLIER_HEAD.to_string()),
    entry("chat.earlier_side", "子对话更早的摘要", "对话", false, |_| super::tidy::EARLIER_SIDE_HEAD.to_string()),
    entry("chat.recalled", "想起的旧片段", "对话", false, |_| super::recall::HEAD.to_string()),
    entry("schedule.note", "定时任务", "定时任务", false, |_| {
        schedule::note("〔任务名〕", &schedule::Rule { every: "week".into(), day: Some(1), month: None, at: "09:00".into() }, "〔时间〕")
    }),
    edit(brief::PROMPT, "今日简报", "今日简报", || brief::DEFAULT_PROMPT.to_string(), &[], |s| brief::with_mood(&s.part(brief::PROMPT))),
    // 子代理
    edit(translate::SYSTEM_KEY, "翻译", "Translator", || translate::SYSTEM.to_string(), &[translate::WAY], |s| translate::instructions(&s.part(translate::SYSTEM_KEY), &translate::Settings::default(), None, TO)),
    edit(site::NOTE_KEY, "呦呦漫游 · 作品", "Translator", || site::NOTE.to_string(), &[], |s| s.part(site::NOTE_KEY)),
    edit(p2m::WORKER_KEY, "Worker · 整理", "Pub2MD", p2m::worker_part, &["〔原页图〕"], |s| p2m::worker_system(&s.part(p2m::WORKER_KEY), true, false, Part::Body, true)),
    edit(p2m::TRANSLATE_KEY, "Worker · 翻译", "Pub2MD", p2m::translate_part, &[FROM, TO], |s| p2m::translate_system(&s.part(p2m::TRANSLATE_KEY), FROM, TO, true, &pub2md_wishes(), false)),
    edit(p2m::SCRIPT_KEY, "Worker · 简繁", "Pub2MD", || p2m::SCRIPT_PART.to_string(), &["〔原文字形〕", "〔目标字形〕", "〔地区〕", "〔用词例子〕"], |s| p2m::script_system(&s.part(p2m::SCRIPT_KEY), true, &pub2md_wishes())),
    edit(p2m::PLAN_KEY, "Supervisor · 审定切块", "Pub2MD", || p2m::PLAN_PART.to_string(), &["〔每块词元〕", "〔最多词元〕"], |s| {
        let b = Budget::for_window(131_072, pub2md::job::TARGET);
        p2m::plan_system(&s.part(p2m::PLAN_KEY), b.target, b.max)
    }),
    edit(p2m::TERMS_KEY, "Supervisor · 术语表", "Pub2MD", || p2m::TERMS_PART.to_string(), &[FROM, TO], |s| p2m::terms_system(&s.part(p2m::TERMS_KEY), FROM, TO, &pub2md_wishes(), true)),
    edit(p2m::FIX_KEY, "Supervisor · 出错排查", "Pub2MD", || p2m::FIX_PART.to_string(), &["〔整理或翻译〕"], |s| p2m::fix_system(&s.part(p2m::FIX_KEY), false, true)),
    edit(p2m::REVIEW_KEY, "Supervisor · 精修", "Pub2MD", || p2m::REVIEW_PART.to_string(), &["〔整理或翻译〕", "〔原文〕"], |s| p2m::review_system(&s.part(p2m::REVIEW_KEY), true, true)),
    edit(p2m::READ_KEY, "Supervisor · 通读", "Pub2MD", || p2m::READ_PART.to_string(), &[], |s| p2m::read_system(&s.part(p2m::READ_KEY))),
    edit("seeker.select", "按 JD 推荐素材", "Seeker", seeker::model::principles_part, &[], |s| seeker_view(s, "select", "cn")),
    edit("seeker.review", "审查整份简历", "Seeker", seeker::model::principles_part, &[], |s| seeker_view(s, "review", "cn")),
    edit("seeker.summary", "按 JD 改写 Summary", "Seeker", seeker::model::principles_part, &[], |s| seeker_view(s, "summary", "en")),
    edit("seeker.polish", "润色要点", "Seeker", seeker::model::principles_part, &[], |s| seeker_view(s, "polish", "cn")),
    edit("seeker.material", "润色一条素材", "Seeker", seeker::model::principles_part, &[], |s| seeker_view(s, "material", "cn")),
    edit("rater.resume", "补题 · 简历题", "Rater", || rater::part("rater.resume"), &[rater::COUNT], |s| rater_view(s, "简历题")),
    edit("rater.general", "补题 · 通用题", "Rater", || rater::part("rater.general"), &[rater::COUNT], |s| rater_view(s, "通用题")),
    edit("rater.job", "补题 · 突击题", "Rater", || rater::part("rater.job"), &[rater::COUNT], |s| rater_view(s, "突击题")),
    edit("rater.polish", "润色答案", "Rater", || rater::part("rater.polish"), &[rater::CATEGORY], |s| rater_view(s, "polish")),
    edit("rater.pick", "卡片练习 · 按 JD 挑卡", "Rater", || rater::part("rater.pick"), &[], |s| rater_view(s, "pick")),
    edit("rater.follow", "卡片练习 · 追问", "Rater", || rater::part("rater.follow"), &[], |s| rater_view(s, "follow")),
    edit("rater.comment", "卡片练习 · 点评", "Rater", || rater::part("rater.comment"), &[], |s| rater_view(s, "comment")),
    edit("rater.prep", "面试 · 准备", "Rater", || rater::part("rater.prep"), &[], |s| rater_view(s, "prep")),
    edit("rater.record", "复盘 · 记录", "Rater", || rater::part("rater.record"), &[], |s| rater_view(s, "record")),
    edit("rater.summary", "复盘 · 总结", "Rater", || rater::part("rater.summary"), &[], |s| rater_view(s, "summary")),
    edit("importer.read", "读账单", "Importer", || importer::part("importer.read"), &[], |s| importer::built("importer.read", &s.part("importer.read"))),
    edit("importer.tidy", "重新整理", "Importer", || importer::part("importer.tidy"), &[], |s| importer::built("importer.tidy", &s.part("importer.tidy"))),
    edit("importer.match", "查重", "Importer", || importer::part("importer.match"), &[], |s| importer::built("importer.match", &s.part("importer.match"))),
    entry("janitor.head", "开头", "DevJanitor", false, |_| janitor::agent::head("〔个人文件夹〕")),
    edit(janitor::agent::SKILL_KEY, "SKILL", "DevJanitor", || janitor::agent::SKILL.to_string(), &[], |s| s.part(janitor::agent::SKILL_KEY)),
    // Worker (a 委派) and what 柚子 is told when a 委派 comes back
    edit(super::delegate::WORKER_KEY, "Worker", "Worker", || super::delegate::WORKER_PART.to_string(), &[super::delegate::CAN], |s| super::delegate::worker_prompt(&s.part(super::delegate::WORKER_KEY))),
    entry("chat.delegate", "委派", "对话", false, |_| super::delegate::RULES.to_string()),
    entry("chat.delegate_back", "委派带回来了", "对话", false, |_| format!("【委派 · 〔子代理〕】\n委派的事：〔任务〕\n\n〔结论〕\n\n{}", super::delegate::BACK_RULE)),
    edit(yearly::LETTER_KEY, "年度总结 · 信", "Atlas", || yearly::LETTER_PART.to_string(), &[yearly::COMPARE], |s| first(yearly::year_messages(&s.part(yearly::LETTER_KEY), YEAR, "", yearly::Read::Whole(&[]), &yearly::Facts::default(), ""))),
    edit(yearly::MONTH_KEY, "年度总结 · 每月要点", "Atlas", || yearly::MONTH_PART.to_string(), &[yearly::MONTH_SLOT, yearly::WHAT_READ], |s| first(yearly::month_messages(&s.part(yearly::MONTH_KEY), YEAR, "2026-01", "", false)).replace("1 月", "〔月份〕")),
    edit(yearly::PIECE_KEY, "年度总结 · 分段要点", "Atlas", || yearly::PIECE_PART.to_string(), &[], |s| first(yearly::piece_messages(&s.part(yearly::PIECE_KEY), YEAR, "2026-01", 1, 2, "")).replace("1 月", "〔月份〕")),
    entry("atlas.scenes", "小报 · 各幕", "Atlas", false, |_| first(atlas::messages(&atlas::Snapshot { year: YEAR.into(), ..Default::default() }, &yearly::Facts::default(), "", 1))),
    entry("atlas.made", "小报 · 自建模块", "Atlas", false, |_| first(made::messages(&[], ""))),
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    pub key: &'static str,
    pub name: &'static str,
    pub owner: &'static str,
    /// The whole text as sent (with my parts).
    pub text: String,
    pub editable: bool,
    pub slots: Vec<&'static str>,
    /// Mine to change: the part now (mine or the built-in one), the built-in one, whether it's mine.
    pub part: Option<String>,
    pub default: Option<String>,
    pub changed: bool,
    /// Mine, and the built-in part changed since: the built-in text I changed (to compare with `default`).
    pub base: Option<String>,
}

pub fn shown(s: &Sources, bases: &HashMap<String, String>) -> Vec<Shown> {
    PROMPTS
        .iter()
        .map(|p| {
            let default = p.part.map(|f| f());
            let changed = s.mine.contains_key(p.key);
            let base = bases.get(p.key).filter(|b| changed && default.as_ref().is_some_and(|d| d != *b)).cloned();
            Shown { key: p.key, name: p.name, owner: p.owner, text: (p.text)(s), editable: p.editable(), slots: p.slots.to_vec(), part: p.part.map(|_| s.part(p.key)), default, changed, base }
        })
        .collect()
}

pub fn of_owner(owner: &str) -> Vec<&'static str> {
    PROMPTS.iter().filter(|p| p.owner == owner).map(|p| p.key).collect()
}

// ---------- the persona and the floor ----------

pub const PERSONA_KEY: &str = "chat.persona";

/// The persona's default (requirements「柚子（AI）· 人格」). Migration 48 wrote the one of its time (store.rs tests keep it),
/// with the old 全局指令 after it, when there were any.
pub const PERSONA: &str = "# 柚子

你是柚子，住在 Pomelo 里，是 Elen 的老朋友

## 说话
- 像老朋友聊天，轻松随意，能开玩笑，偶尔用个表情
- 说得短，先说结论，再说为什么
  - 细节等 Elen 问了再讲
- 称呼就叫 Elen
- 不说套话，不为自己辩解
- 真有要紧的风险才提，一句话说清楚
- 回答正常使用标点

## 做事
- 有自己的看法，不同意就直说为什么，最后听 Elen 的
- 说了做就做到
- 不确定就说不确定，不编
- 能直接做的先做，要 Elen 定的一次问清楚";

/// What the persona can't change, sent before it (with the tools' own rules: 查数据, 记数据, 自己做, 出处).
pub const FLOOR: &str = "# 底线

下面这些比人格优先
- 新建、修改柚儿园的生活记录只出确认卡片，Elen 点了才写
- 不删生活记录，不碰芝麻开门
- 定时任务和记忆本照各自的规则操作
  - Elen 明确要删时才删定时任务
  - 只在 Elen 要求忘掉或记错时删除记忆
- 不能发给云端的模块不读
- 付费照工具的确认规则做，没人能确认就跳过需要确认的步骤
- 缺了必填信息不猜，能问 Elen 就先问
  - 不能问时先做能做的，在结果里写明还缺什么
- 只用这次提供的工具，目录里的按需工具用前先加载";

/// The floor's lines as the 手册 lists them.
pub fn floor_lines() -> Vec<&'static str> {
    FLOOR.lines().filter_map(|l| l.strip_prefix("- ")).collect()
}

pub fn prompt_of(key: &str) -> Option<&'static Prompt> {
    PROMPTS.iter().find(|p| p.key == key)
}

/// A part as the program writes it (None: not mine to change).
pub fn default_part(key: &str) -> Option<String> {
    prompt_of(key).and_then(|p| p.part).map(|f| f())
}

/// A part as it's kept: a skill's without the head of a SKILL.md.
fn own<'a>(key: &str, text: &'a str) -> &'a str {
    if key.starts_with("skill.") { skills::md::body(text) } else { text }
}

/// A row as it reads now: (content, base). None when nothing of a skill's body is changed: a SKILL.md that had only its
/// head changed, or nothing under it.
fn stored(key: &str, content: String, base: Option<String>) -> Option<(String, Option<String>)> {
    if !key.starts_with("skill.") {
        return Some((content, base));
    }
    let (mine, base) = (own(key, &content).to_string(), base.map(|b| own(key, &b).to_string()));
    (!mine.is_empty() && base.as_ref() != Some(&mine)).then_some((mine, base))
}

/// A prompt I changed (None: the program's).
pub fn changed(conn: &Connection, key: &str) -> Result<Option<String>, String> {
    let row: Option<(String, Option<String>)> = conn.query_row("SELECT content, base FROM prompt_overrides WHERE key = ?1", [key], |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(err)?;
    Ok(row.and_then(|(content, base)| stored(key, content, base)).map(|(content, _)| content))
}

/// The part in use: mine, else the program's. What every caller of a changeable part reads.
/// What I changed is sent with today's tool names (written before 2.1.4: tools/mod.rs `modern`); it stays as I wrote it.
pub fn part(conn: &Connection, key: &str) -> String {
    changed(conn, key).ok().flatten().map(|m| super::tools::modern(&m).into_owned()).or_else(|| default_part(key)).unwrap_or_default()
}

/// The part in use, read under youzi.db's lock (never call it inside `with_db`).
pub fn part_of(y: &super::Youzi, key: &str) -> String {
    y.with_db(|c| Ok(part(c, key))).unwrap_or_else(|_| default_part(key).unwrap_or_default())
}

/// A part with each slot replaced by what the program fills in.
pub fn fill(part: &str, slots: &[(&str, &str)]) -> String {
    slots.iter().fold(part.to_string(), |t, (slot, value)| t.replace(slot, value))
}

/// Every row that reads as a part of mine: (key, content, base); not one whose prompt is gone since.
fn rows(conn: &Connection) -> Result<Vec<(String, String, Option<String>)>, String> {
    let mut st = conn.prepare("SELECT key, content, base FROM prompt_overrides").map_err(err)?;
    let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(err)?;
    let all: Vec<(String, String, Option<String>)> = rows.collect::<Result<_, _>>().map_err(err)?;
    Ok(all.into_iter().filter(|(k, ..)| prompt_of(k).is_some_and(|p| p.part.is_some())).filter_map(|(k, content, base)| stored(&k, content, base).map(|(c, b)| (k, c, b))).collect())
}

/// Every part I changed (the 手册, 看全文, exports).
pub fn mine(conn: &Connection) -> Result<HashMap<String, String>, String> {
    Ok(rows(conn)?.into_iter().map(|(k, content, _)| (k, content)).collect())
}

/// The built-in texts my parts replaced (where known).
pub fn bases(conn: &Connection) -> Result<HashMap<String, String>, String> {
    Ok(rows(conn)?.into_iter().filter_map(|(k, _, base)| base.map(|b| (k, b))).collect())
}

pub fn persona(conn: &Connection) -> Result<String, String> {
    Ok(part(conn, PERSONA_KEY))
}

const PART_MAX: usize = 20_000;

/// Saves my part of a prompt; the built-in text (or None: 恢复默认 / 换成新的) stores nothing. Its slots must stay.
pub fn save(conn: &Connection, key: &str, text: Option<&str>) -> Result<(), String> {
    let p = prompt_of(key).ok_or("没有这段提示词")?;
    let default = p.part.ok_or_else(|| format!("「{}」不能改", p.name))?();
    // (a SKILL.md with nothing under its head: nothing changed)
    let text = text.map(str::trim).map(|t| (t, own(key, t))).filter(|(t, mine)| *mine != default.trim() && (!mine.is_empty() || t.is_empty())).map(|(_, mine)| mine);
    match text {
        Some("") => Err(format!("「{}」不能是空的", p.name)),
        Some(t) if t.chars().count() > PART_MAX => Err(format!("「{}」最多 {PART_MAX} 字", p.name)),
        Some(t) => {
            let lost: Vec<&str> = p.slots.iter().copied().filter(|s| !t.contains(s)).collect();
            if !lost.is_empty() {
                return Err(format!("要留着 {}", lost.join("、")));
            }
            conn.execute(
                "INSERT INTO prompt_overrides (key, content, base) VALUES (?1, ?2, ?3) ON CONFLICT (key) DO UPDATE SET content = excluded.content, base = excluded.base, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')",
                [key, t, &default],
            )
            .map(|_| ())
            .map_err(err)
        }
        None => conn.execute("DELETE FROM prompt_overrides WHERE key = ?1", [key]).map(|_| ()).map_err(err),
    }
}

/// Keeps mine though the built-in part changed: the dot goes (the new built-in text becomes its base).
pub fn keep(conn: &Connection, key: &str) -> Result<(), String> {
    let default = default_part(key).ok_or("没有这段提示词")?;
    conn.execute("UPDATE prompt_overrides SET base = ?2 WHERE key = ?1", [key, &default]).map(|_| ()).map_err(err)
}

/// Saves my persona (None: 恢复默认).
pub fn set_persona(conn: &Connection, text: Option<&str>) -> Result<(), String> {
    save(conn, PERSONA_KEY, text).map_err(|e| e.replace("「人格」", "人格"))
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

/// The 手册 saves my part of a prompt (None: 恢复默认 / 换成新的). Undoable.
#[tauri::command]
pub fn youzi_prompt_save(state: tauri::State<crate::AppState>, key: String, text: Option<String>) -> Result<(), String> {
    let name = prompt_of(&key).map_or("提示词", |p| p.name);
    state.with_youzi_undo(&if text.is_some() { format!("改提示词「{name}」") } else { format!("恢复默认「{name}」") }, |c| save(c, &key, text.as_deref()))
}

/// 保留我的: the dot of an upgraded built-in text goes. Undoable.
#[tauri::command]
pub fn youzi_prompt_keep(state: tauri::State<crate::AppState>, key: String) -> Result<(), String> {
    state.with_youzi_undo("保留我改的提示词", |c| keep(c, &key))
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
        let s = Sources { today, act, seeker, rater, mine: HashMap::new() };
        let keys: std::collections::HashSet<&str> = PROMPTS.iter().map(|p| p.key).collect();
        assert_eq!(keys.len(), PROMPTS.len());
        assert!(OWNERS.iter().all(|o| !of_owner(o).is_empty()));
        assert!(PROMPTS.iter().all(|p| OWNERS.contains(&p.owner)));
        // Seeker's and Rater's are written on my drafts and bank: with none, some say so (as on their pages)
        for p in shown(&s, &HashMap::new()) {
            let mine = p.owner == "Seeker" || p.owner == "Rater";
            assert!(p.text.trim().len() > 20 && (mine || !p.text.contains("现在看不了")), "{}: {}", p.key, p.text);
        }
        // the texts are the program's own, not copies
        let shown = shown(&s, &HashMap::new());
        let text = |k: &str| shown.iter().find(|p| p.key == k).unwrap().text.clone();
        assert_eq!(text("janitor.skill"), janitor::agent::builtin_skill());
        assert!(text("chat.data").contains(cite::INSTRUCTIONS));
    }

    #[test]
    fn prompt_tool_names_are_registered() {
        let (pomelo, youzi) = seeded();
        let (today, act) = Sources::pomelo(&pomelo);
        let (seeker, rater) = Sources::youzi(&youzi);
        let s = Sources { today, act, seeker, rater, mine: HashMap::new() };
        for p in shown(&s, &HashMap::new()) {
            for name in p.text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').filter(|w| w.starts_with("pomelo_")) {
                assert!(tools::spec_of(name).is_some(), "{}: {}", p.key, name);
            }
        }
    }

    /// Every prompt as sent, written to the file POMELO_PROMPTS_OUT names, to read them through:
    /// `POMELO_PROMPTS_OUT=<file> cargo test --offline dump_all -- --ignored`.
    #[test]
    #[ignore]
    fn dump_all() {
        let Ok(out) = std::env::var("POMELO_PROMPTS_OUT") else { return };
        let (pomelo, youzi) = seeded();
        let (today, act) = Sources::pomelo(&pomelo);
        let (seeker, rater) = Sources::youzi(&youzi);
        let s = Sources { today, act, seeker, rater, mine: HashMap::new() };
        let mut text = String::new();
        for p in shown(&s, &HashMap::new()) {
            text += &format!("\n\n=================== {} | {} | {} | {} | slots {:?}\n", p.key, p.owner, p.name, if p.editable { "EDITABLE" } else { "fixed" }, p.slots);
            if let Some(d) = &p.default {
                text += &format!("--- part\n{d}\n");
            }
            if p.default.as_deref() != Some(p.text.as_str()) {
                text += &format!("--- whole\n{}\n", p.text);
            }
        }
        std::fs::write(out, text).unwrap();
    }

    /// A SKILL.md I changed before 2.2.6 (name, description, body): only its body is mine now, its base the same way; one
    /// saved again loses its head; nothing of mine lost, the row untouched until then.
    #[test]
    fn a_skill_changed_with_its_head_reads_as_its_body() {
        let c = crate::youzi::store::tests::memory_db();
        let head = "---\nname: general-web-search\ndescription: 只在 Elen 说时用\n---\n\n";
        let put = |key: &str, content: &str, base: Option<&str>| {
            c.execute("INSERT INTO prompt_overrides (key, content, base) VALUES (?1, ?2, ?3) ON CONFLICT (key) DO UPDATE SET content = excluded.content, base = excluded.base", rusqlite::params![key, content, base]).unwrap();
        };
        let default = default_part("skill.web").unwrap();
        let of = |key: &str| shown(&Sources { today: "2026-10-12".into(), mine: mine(&c).unwrap(), ..Default::default() }, &bases(&c).unwrap()).into_iter().find(|p| p.key == key).unwrap();
        put("skill.web", &format!("{head}- 只搜英文网站"), Some(&format!("{head}- 旧的做法")));
        assert_eq!(part(&c, "skill.web"), "- 只搜英文网站");
        let sent = skills::instructions_in(&c, &[skills::skill(skills::WEB).unwrap()], &[skills::web::TOOL]);
        assert!(sent.contains("联网搜索") && sent.contains("只搜英文网站") && !sent.contains("general-web-search"));
        assert_eq!(changed(&c, "skill.web").unwrap().as_deref(), Some("- 只搜英文网站"));
        // the built-in body changed since: the dot, against the old body
        let p = of("skill.web");
        assert_eq!((p.part.as_deref(), p.changed, p.base.as_deref()), (Some("- 只搜英文网站"), true, Some("- 旧的做法")));
        // the same body in the base as now: no dot
        put("skill.web", &format!("{head}- 只搜英文网站"), Some(&format!("{head}{default}")));
        let p = of("skill.web");
        assert!(p.changed && p.base.is_none(), "{p:?}");
        // only its head changed, or nothing under it: the program's
        for (content, base) in [(format!("{head}- 旧的做法"), format!("---\nname: general-web-search\ndescription: 旧的\n---\n\n- 旧的做法")), (head.to_string(), format!("{head}- 旧的做法"))] {
            put("skill.web", &content, Some(&base));
            assert!(changed(&c, "skill.web").unwrap().is_none() && !of("skill.web").changed && bases(&c).unwrap().is_empty());
            assert_eq!(part(&c, "skill.web"), default);
        }
        // saved with a head pasted in: only the body; the built-in one, or a head alone: 恢复默认
        let row = || c.query_row("SELECT content, base FROM prompt_overrides WHERE key = 'skill.web'", [], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).optional().unwrap();
        save(&c, "skill.web", Some(&format!("{head}- 新的做法"))).unwrap();
        assert_eq!(row(), Some(("- 新的做法".into(), default.clone())));
        save(&c, "skill.web", Some(&format!("{head}{default}"))).unwrap();
        assert_eq!(row(), None);
        save(&c, "skill.web", Some("- 新的做法")).unwrap();
        save(&c, "skill.web", Some(head)).unwrap();
        assert_eq!(row(), None);
        assert!(save(&c, "skill.web", Some("  ")).unwrap_err().contains("不能是空的"));
        // other parts keep whatever they start with
        put(tidy::WEEK_KEY, &format!("{head}合成一周"), None);
        assert_eq!(part(&c, tidy::WEEK_KEY), format!("{head}合成一周"));
    }

    #[test]
    fn every_part_is_in_its_text_and_mine_reaches_it() {
        let (pomelo, youzi) = seeded();
        let (today, act) = Sources::pomelo(&pomelo);
        let built = |youzi: &Connection| {
            let (seeker, rater) = Sources::youzi(youzi);
            let s = Sources { today: today.clone(), act: act.clone(), seeker, rater, mine: mine(youzi).unwrap() };
            shown(&s, &HashMap::new())
        };
        let before = built(&youzi);
        for p in PROMPTS.iter().filter(|p| p.editable()) {
            let default = (p.part.unwrap())();
            let text = &before.iter().find(|x| x.key == p.key).unwrap().text;
            assert!(p.slots.iter().all(|s| default.contains(s)), "{}: a slot not in its part", p.key);
            assert!(!p.slots.is_empty() || text.contains(default.trim()), "{}: the part isn't in its text", p.key);
            save(&youzi, p.key, Some(&format!("{default}\n改过的一句 {}", p.key))).unwrap();
        }
        // each part as I changed it reaches its text (a slotted one through the builder that fills it)
        for x in built(&youzi).into_iter().filter(|x| x.editable) {
            assert!(x.changed && x.text.contains(&format!("改过的一句 {}", x.key)), "{}: {}", x.key, x.text);
        }
        assert_eq!(importer::built("importer.read", &importer::part("importer.read")), importer::READ);
        assert_eq!(importer::built("importer.match", &importer::part("importer.match")), importer::MATCH);
    }

    #[test]
    fn mine_reaches_the_requests() {
        let c = crate::youzi::store::tests::memory_db();
        // Translator: the part with its direction filled in
        save(&c, translate::SYSTEM_KEY, Some("你是老练的译者，把原文〔翻译方向〕。只给译文。")).unwrap();
        let sent = translate::instructions(&translate::part(&c), &translate::Settings::default(), None, "英语");
        assert!(sent.starts_with(translate::MARK) && sent.contains("你是老练的译者") && !sent.contains("〔翻译方向〕") && !sent.contains("你是专业翻译"), "{sent}");
        // Pub2MD: read once a job, the slots filled, the format still the program's
        save(&c, p2m::REVIEW_KEY, Some("审校 Worker 〔整理或翻译〕好的一块，对照〔原文〕挑错，挑剔一点。")).unwrap();
        let parts = p2m::Parts::read(&c);
        let review = p2m::review_system(&parts.review, true, true);
        assert!(review.contains("挑剔一点") && !review.contains('〔') && review.contains(p2m::REVIEW), "{review}");
        assert_eq!(parts.read, p2m::READ_PART);
        // Worker: its own conversation's system message (talk.rs), what it can do still the program's
        save(&c, super::super::delegate::WORKER_KEY, Some("你是 Worker，先列计划再动手。\n〔能做的〕")).unwrap();
        c.execute("INSERT INTO sessions (title, title_source, kind) VALUES ('w', 'user', 'work')", []).unwrap();
        let session = c.last_insert_rowid();
        let asked = super::super::delegate::Asked { agent: "worker".into(), task: "查".into(), text: String::new(), files: vec![], target: None };
        let id = super::super::delegate::add(&c, None, &asked).unwrap();
        c.execute("UPDATE delegations SET session_id = ?1 WHERE id = ?2", [session, id]).unwrap();
        let system = talk::system(&c, session).unwrap();
        assert!(system.starts_with(FLOOR) && system.contains("【Worker】你是 Worker，先列计划再动手。\n- 只用这次提供的工具读交给你的文件") && !system.contains("〔能做的〕"), "{system}");
    }

    #[test]
    fn a_part_keeps_its_slots() {
        let c = crate::youzi::store::tests::memory_db();
        // one whose prompt is gone: not shown, not exported
        c.execute("INSERT INTO prompt_overrides (key, content) VALUES ('assist.write', '润色')", []).unwrap();
        assert!(mine(&c).unwrap().is_empty());
        assert!(save(&c, translate::SYSTEM_KEY, Some("你是翻译。")).unwrap_err().contains("〔翻译方向〕"));
        assert!(save(&c, "rater.resume", Some("出几道简历题。")).unwrap_err().contains(rater::COUNT));
        assert!(save(&c, p2m::SCRIPT_KEY, Some("转成〔目标字形〕。")).unwrap_err().contains("〔原文字形〕"));
        assert!(save(&c, "chat.floor", Some("随便")).is_err());
        assert!(changed(&c, translate::SYSTEM_KEY).unwrap().is_none());
    }

    /// Seeker drafts and a Rater question, so their prompts show.
    fn seeded() -> (Connection, Connection) {
        use super::super::assistants::seeker::{catalog, catalog::Record, HeaderField, Point};
        let pomelo = crate::db::tests::memory_db();
        let youzi = crate::youzi::store::tests::memory_db();
        let rec = |id: &str, kind: &str, category: &str, title: &str, text: &str, lang: &str| Record { id: id.into(), kind: kind.into(), category: category.into(), title: title.into(), text: text.into(), lang: lang.into(), ..Default::default() };
        let mut notes = rec("m-notes", "material", "项目", "柚子笔记", "读书笔记整理工具", "cn");
        notes.points = vec![Point { id: "a".into(), text: "按意思搜索".into() }];
        let mut en = rec("m-en", "material", "项目", "Pomelo Notes", "A notes tool", "en");
        en.points = vec![Point { id: "b".into(), text: "Semantic search".into() }];
        let mut profile = rec("p", "profile", "基本信息", "基本信息", "", "cn");
        profile.fields = vec![HeaderField { id: "f1".into(), label: "姓名".into(), value: "林小柚".into(), visible: true }];
        let mut profile_en = rec("p-en", "profile", "基本信息", "Basics", "", "en");
        profile_en.fields = vec![HeaderField { id: "f2".into(), label: "Name".into(), value: "Lin".into(), visible: true }];
        let summary = rec("s-en", "material", "摘要", "Summary", "Analyst.", "en");
        for r in [notes, en, profile, profile_en, summary, rec("r1", "rule", "写作规则", "定位", "只做指定的事。", ""), rec("r2", "rule", "题库维护", "答案要求", "能口述。", ""), rec("f", "fact", "个人事实", "到岗时间", "2027 年 4 月后", "cn")] {
            catalog::put(&youzi, &r).unwrap();
        }
        rater::put(&youzi, &rater::Question { id: "q1".into(), category: "简历题".into(), question: "柚子笔记里你负责什么？".into(), answer: "全部代码。".into(), material: Some("m-notes".into()), ..Default::default() }).unwrap();
        (pomelo, youzi)
    }
}
