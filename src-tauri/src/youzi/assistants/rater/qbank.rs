//! 三个题库 SKILL: 简历题 / 通用题 / 突击题. Each has an editable workflow (Seeker
//! rules of that 用途; none yet: the built-in `default_workflow`), reads what it
//! needs, and only proposes: new questions (a list to tick on Rater's page, or the reply's card in a
//! 柚子 conversation) or one new answer (a diff). Writing is the user's click (rater.rs `put`, one undo
//! step). The page's 「让柚子补题」 / 「润色」 and 柚子's tools (skills/mod.rs) all call `generate`.
//! - Sources: 简历题: the chosen Chinese materials (none chosen: those in the Chinese draft, else every
//!   enabled 项目 / 工作 one) with their 经历档案; 通用题: 基本信息, 已确认事实 and the experiences (each
//!   material with its points, no 档案: a self-introduction or a STAR answer needs them); 突击题: the job,
//!   its JD (备注), the passages of its company's knowledge/ most like the JD, the experiences (to prove
//!   a requirement) and the bank's 简历题 / 通用题 (to adapt one: `from`, the original stays).
//! - The model reads the working principles (seeker/model.rs `PRINCIPLES`), 题库维护 and this SKILL's
//!   workflow, the answer skeleton (`SKELETON`), the sources, the questions of that scope already in the bank (no repeats), and answers JSON; Rust
//!   checks every id and the count. One call, no tools, no loops.
//! - The model is Rater's own (`rater.options` in youzi.db preferences: model, thinking; not undone),
//!   not the conversation's. A cloud model only when Seeker's 「允许发给云端」 is on.
use super::*;
use crate::youzi::assistants::seeker::{self, catalog::Record, company, output::JobSnapshot, JobRef, Workspace};
use crate::youzi::assistants::Choice;
use crate::youzi::cloud::Level;
use crate::youzi::store::{pref_get, pref_set};
use serde_json::Value;
use tauri::{AppHandle, Manager};

const OPTIONS: &str = "rater.options";
/// At most this many new questions a request.
pub const MAX: usize = 12;

/// The answer's shape, for every SKILL.
pub const SKELETON: &str = "答案是用户自己的口述稿，用第一人称、短句和大白话，正常使用标点
自我介绍按指定时长写，其他答案控制在 90 秒内，约 400 字
- 通常先用一句话下结论，再讲本人动作和技术或方法、结果数字和范围，最后说局限或重来会怎么做
- 行为题按情境、任务、行动、结果讲
- 假设题如「如果让你……」只说「我会怎么做」，不当作亲历，不写结果数字";

/// A SKILL's workflow before the user writes their own (Rater 规则 page shows it): its points.
pub fn default_workflow(category: &str) -> &'static [&'static str] {
    match category {
        "简历题" => &[
            "面试官照着简历问，每题只追一个重点，每题都答",
            "题数够时每段经历各出几题，题数不够时先核实本人贡献\n  - 「【项目】里你具体负责什么？哪些是队友做的？」\n  - 「最难的一步是什么？怎么解决的？」\n  - 「如果重做，你会改哪里？」",
            "追问技术选择和指标依据\n  - 「为什么用【技术】而不是【另一种】？」\n  - 「【指标】怎么算的？用了哪些数据？」",
            "简历中每个技术名词都要问是什么、用户在哪段经历里用过、实际用到什么程度",
            "只据素材和经历档案作答，分清本人和队友的贡献",
            "缺项写「（待补：缺什么）」，不编数字和细节",
            "指标算法、数据来源和选择理由等未写明的做法标「（待补：缺什么）」，不凭常理补全",
        ],
        "通用题" => &[
            "按本次要求选题\n  - 出自我介绍时按用户指定的时长写，没指定就准备 1 分钟和 3 分钟两版",
            "其他题型可选投岗位和公司的理由、优缺点、失败或冲突或带队经历、职业规划、到岗时间、期望薪资和最后的反问",
            "只据基本信息、已确认事实和经历一览作答",
            "到岗时间、薪资只照已确认事实写，缺的标「（待补：缺什么）」，不替用户定",
        ],
        _ => &[
            "按本次指定的题数出题，新题和改写题合起来算",
            "照岗位 JD 和公司业务问\n  - 「JD 里的【要求】，你有什么经历能证明？」\n  - 「你怎么看这家公司的【业务 / 产品】？」\n  - 「如果让你做【这个岗位的日常工作】，第一个月做什么？」",
            "在本次题数里挑几道合适的简历题或通用题按这家公司改写\n  - from 写原题编号，原题不动\n  - 没有合适的就出新题",
            "公司资料仅用于判断岗位重点和回答方向，不能当作用户经历",
            "用户事实只取自已有题目和素材",
        ],
    }
}

/// 准备面试's framework (Rater 规则 · 面试, 「速查卡」): what the prep writes. The JSON shape stays in
/// the program (interview.rs `prep_prompt`).
pub const PREP: &[&str] = &[
    "questions：从所列题目中挑最可能问的 8～15 道，只写编号\n  - 不足 8 道时只选已有的，没题可选就把 questions 写成空数组\n  - 自我介绍打头，再简历题，最后该岗位突击题",
    "follows 补 5～10 个可能的追问\n  - 问简历名词的含义、使用场景和程度，数字的算法和数据，本人与队友分工或 JD 基础概念\n  - about 写对应题目或简历名词，category 选简历题 / 通用题 / 突击题\n  - 参考答案写成用户口述稿，只用明示事实，缺项标「（待补：缺什么）」",
    "sheet 用 Markdown 写成能印在一页 A4 上的速查卡，约 800～1200 字，依次写\n  - # 公司 · 岗位\n  - ## 岗位要点 从 JD 选 3～5 条，各配用户能给的证据\n  - ## 自我介绍 列要点\n  - ## 经历速记 每段一行，本人职责｜关键数据｜已知边界\n  - ## 高频题 写题目和答案要点，复用题库答案\n  - ## 可能的追问 按问题 → 应对要点写\n  - ## 反问 列 2～3 个",
    "速查卡和追问写题目原文和经历名称，不写题目或素材编号",
    "只据资料写明本人职责、项目数据和已知边界，不编数字和细节，未写明的做法和过程标「（待补：缺什么）」",
    "公司资料只描述招聘方，不能当作用户经历",
    "准备稿不改动题库或简历",
];
/// 记录复盘's framework (规则 · 复盘, 「复盘记录」): how the conversation fills the table (record.rs).
pub const RECORD: &[&str] = &[
    "按面试顺序逐题记下问题、当时的回答和面试官的反应，如追问、点头或打断",
    "用户当时的回答尽量照录用户原话，只理顺句子，不添内容",
    "一次问一两件事，回答笼统就追问答到哪一步、面试官接着问了什么",
    "问清形式和结果，形式如「视频 · 技术面」，结果选待定 / 通过 / 没过，未知填待定",
    "把面试官的整体反馈作为事实，和用户个人判断分开记",
    "用户想不起来可查速查卡和以往复盘帮助回忆，只填用户确认过的内容",
    "记齐后向用户念完整张表，请用户确认",
];
/// 总结复盘's framework (规则 · 复盘, 「复盘卡」): what the summary writes (interview.rs `summary_prompt`).
pub const SUMMARY: &[&str] = &[
    "summary 用一两句总评，分清事实和个人判断\n  - 合并多场时指出各轮反复出现的问题和共同短板",
    "hits 列准备到的问题，asked 填问题序号，text 写对应题目、追问或速查卡位置",
    "misses 列没准备到或没答好的问题，asked 填序号，text 写哪段经历讲不清、缺什么事实，不代编答案",
    "questions 选值得入库的题，优先遗漏题，排除已有题\n  - category 选简历题 / 通用题 / 突击题\n  - answer 据资料和本次回答写口述稿，做法、数字和分工须有原话依据\n  - 缺项写「（待补：缺什么）」，不凭常理补过程",
    "rules 只提值得长期遵守的教训，每条一个要点，最多 2 条，没有填空数组\n  - use 写 复盘 / 面试 / 卡片练习 / 题库维护 / 简历题 / 通用题 / 突击题\n  - title 尽量复用已有规则标题，text 用一句话写要点，why 写本次依据",
    "个案留在复盘，一次录取或拒绝不说明简历好坏",
];

/// A rule the program brings until the user writes their own (规则 page: a dashed card, 「改成我的」):
/// the SKILLs' workflows (any rule of the group stands in for it: `whole`) and the frameworks of
/// 准备面试, 记录复盘 and 总结复盘 (a rule of the same title in the group stands in for it; titles a user's
/// imported rules don't have: 「速查卡」「复盘记录」「复盘卡」).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Builtin {
    pub category: String,
    pub title: String,
    pub points: Vec<String>,
    pub whole: bool,
}

pub fn builtins() -> Vec<Builtin> {
    let one = |category: &str, title: &str, points: &[&str], whole: bool| Builtin { category: category.into(), title: title.into(), points: points.iter().map(|p| p.to_string()).collect(), whole };
    let mut out: Vec<Builtin> = CATEGORIES.iter().map(|c| one(c, "工作流", default_workflow(c), true)).collect();
    out.push(one(INTERVIEW, "速查卡", PREP, false));
    out.push(one(REVIEW, "复盘记录", RECORD, false));
    out.push(one(REVIEW, "复盘卡", SUMMARY, false));
    out
}

impl Builtin {
    /// As a rule (its points, ids `p1`…), for the prompt.
    pub fn record(&self) -> Record {
        Record { kind: "rule".into(), category: self.category.clone(), title: self.title.clone(), points: self.points.iter().enumerate().map(|(i, t)| seeker::Point { id: format!("p{}", i + 1), text: t.clone() }).collect(), lang: "cn".into(), ..Default::default() }
    }
}

/// A group's rules as sent: the user's (enabled), then the built-in ones nothing stands in for.
pub fn group_rules(w: &Workspace, group: &str) -> Vec<Record> {
    let mine: Vec<Record> = w.catalog.records.iter().filter(|r| r.enabled && r.for_lang("cn") && r.kind == "rule" && r.category == group).cloned().collect();
    let extra: Vec<Record> = builtins().into_iter().filter(|b| b.category == group && if b.whole { mine.is_empty() } else { !mine.iter().any(|r| r.title.trim() == b.title) }).map(|b| b.record()).collect();
    mine.into_iter().chain(extra).collect()
}

/// `groups` as Markdown (`# 组`, `## 标题`, points numbered; a SKILL's own group is 「工作流：类别」),
/// then `# 答案` (the answer skeleton) when `answers`.
pub fn rules_of(w: &Workspace, groups: &[&str], answers: bool) -> String {
    let lists: Vec<(String, Vec<Record>)> = groups.iter().map(|g| (if CATEGORIES.contains(g) { format!("工作流：{g}") } else { seeker::catalog::group_label(&w.catalog, g) }, group_rules(w, g))).collect();
    let refs: Vec<(String, Vec<&Record>)> = lists.iter().map(|(h, rs)| (h.clone(), rs.iter().collect())).collect();
    let mut out = seeker::catalog::rules_markdown(&refs);
    if answers {
        out.push(format!("# 答案\n{SKELETON}"));
    }
    out.join("\n\n")
}

/// Rater's AI functions (设置 page): each may have its own model and 思考, else the default.
pub const FEATURES: [(&str, &str); 8] = [("suggest", "补题"), ("polish", "润色答案"), ("pick", "卡片练习 · 按 JD 挑卡"), ("follow", "卡片练习 · 追问"), ("comment", "卡片练习 · 点评"), ("prep", "面试 · 准备"), ("record", "复盘 · 记录"), ("summary", "复盘 · 总结")];

/// The default 模型预设 (None: 柚子现在选的), and the functions that have their own (`features`, by key).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Options {
    pub model: Option<String>,
    pub features: BTreeMap<String, Choice>,
}

impl Options {
    /// The profile a function uses.
    pub fn of(&self, feature: &str) -> Choice {
        self.features.get(feature).cloned().filter(|c| c.model.is_some()).unwrap_or(Choice { model: self.model.clone() })
    }
}

pub fn options(c: &Connection) -> Result<Options, String> {
    Ok(pref_get::<Options>(c, OPTIONS)?.unwrap_or_default())
}

/// What one request is about.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Ask {
    /// 简历题 / 通用题 / 突击题 (new questions), or 润色 (a new answer for `question`).
    pub kind: String,
    /// 简历题: the materials to ask about (none: the draft's, else all 项目 / 工作).
    pub materials: Vec<String>,
    /// 突击题: the 投石问路 job.
    pub job: Option<i64>,
    /// How many new questions (0: the SKILL's default).
    pub count: usize,
    /// 润色: the question.
    pub question: Option<String>,
    /// The user's words for this time.
    pub request: String,
    /// 润色 a question still in a 柚子 card (not in the bank yet, or its answer not saved yet): it
    /// stands in for the bank's (skills/qbank.rs `replace`).
    #[serde(skip)]
    pub pending: Option<Question>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Proposal {
    pub kind: String,
    pub model: String,
    pub note: String,
    pub advice: String,
    /// New questions (revision 0), checked; their material / job / from point at real records.
    pub questions: Vec<Question>,
    /// 润色: the question as it is and with the new answer.
    pub before: Option<Question>,
    pub after: Option<Question>,
}

pub const POLISH: &str = "润色";

/// A 投石问路 job as a question (or a round) keeps it: 「公司 · 职位」.
pub fn job_link(j: &JobSnapshot) -> JobLink {
    JobLink { id: j.id, created_at: j.created_at.clone(), label: j.position.as_deref().map_or(j.company.clone(), |p| format!("{} · {p}", j.company)) }
}

/// The Chinese materials 简历题 may ask about (enabled).
pub fn materials(w: &Workspace) -> Vec<&Record> {
    w.catalog.records.iter().filter(|r| r.kind == "material" && r.enabled && r.lang == "cn").collect()
}

/// 简历题's scope: the chosen ones, else those in the Chinese draft, else every 项目 / 工作 one.
fn chosen<'a>(w: &'a Workspace, ids: &[String]) -> Result<Vec<&'a Record>, String> {
    let all = materials(w);
    if !ids.is_empty() {
        return ids.iter().map(|id| all.iter().find(|r| &r.id == id).copied().ok_or_else(|| "选的素材已删除或停用了".to_string())).collect();
    }
    let in_draft: Vec<&Record> = all.iter().filter(|r| w.cn.draft.as_ref().is_some_and(|d| d.sections.iter().flat_map(|s| &s.entries).any(|e| e.source.as_ref().is_some_and(|s| s.record_id == r.id)))).copied().filter(|r| r.category != "教育").collect();
    if !in_draft.is_empty() {
        return Ok(in_draft);
    }
    Ok(all.into_iter().filter(|r| r.category == "项目" || r.category == "工作").collect())
}

/// The rule groups a SKILL (题库 · 简历题 / 通用题 / 突击题) reads.
pub fn reads(category: &str) -> [&str; 2] {
    [QBANK, category]
}

/// The rules this SKILL reads (`reads`): 题库维护 and its workflow (its rules, else the
/// default), as Markdown (`# 组`, `## 标题`, points numbered), then `# 答案`.
pub fn rules(w: &Workspace, category: &str) -> String {
    rules_of(w, &reads(category), true)
}

/// 基本信息 and 已确认事实 (not 档案): what 通用题 take a person's facts from.
pub(super) fn profile_and_facts(w: &Workspace) -> Vec<String> {
    let on = |r: &&Record| r.enabled && r.for_lang("cn");
    let mut out = vec![];
    if let Some(p) = w.catalog.records.iter().filter(on).find(|r| r.kind == "profile" && r.lang == "cn") {
        out.push(format!("基本信息：\n{}", p.fields.iter().filter(|f| !f.value.trim().is_empty()).map(|f| format!("- {}：{}", f.label, f.value.trim())).collect::<Vec<_>>().join("\n")));
    }
    let facts: Vec<String> = w.catalog.records.iter().filter(on).filter(|r| r.kind == "fact" && !r.is_dossier()).map(|r| format!("- [{}] {}：{}", r.category, r.title, r.text)).collect();
    if !facts.is_empty() {
        out.push(format!("已确认事实：\n{}", facts.join("\n")));
    }
    out
}

/// The experiences as the resume has them (no 档案): what 通用题 and 突击题 take their facts from.
pub(super) fn experiences(w: &Workspace) -> Option<String> {
    let list: Vec<String> = materials(w)
        .into_iter()
        .map(|r| {
            let mut lines = vec![format!("【{}】{}", r.category, [r.title.as_str(), &r.role, &r.time].iter().filter(|x| !x.trim().is_empty()).copied().collect::<Vec<_>>().join("｜"))];
            if !r.text.trim().is_empty() {
                lines.push(format!("  {}", r.text.trim()));
            }
            lines.extend(r.choosable().iter().map(|p| format!("  - {}", p.text.replace("**", ""))));
            lines.join("\n")
        })
        .collect();
    (!list.is_empty()).then(|| format!("经历（简历素材，用户的事实只从这里和已确认事实来）：\n{}", list.join("\n")))
}

pub(super) fn material_block(w: &Workspace, r: &Record) -> String {
    let mut lines = vec![format!("素材 {}【{}】{}", r.id, r.category, [r.title.as_str(), &r.role, &r.time, &r.location].iter().filter(|x| !x.trim().is_empty()).copied().collect::<Vec<_>>().join("｜"))];
    if !r.text.trim().is_empty() {
        lines.push(format!("概览：{}", r.text.trim()));
    }
    if !r.stack.trim().is_empty() {
        lines.push(format!("技术栈：{}", r.stack.trim()));
    }
    lines.extend(r.points.iter().map(|p| format!("- {}", p.text.replace("**", ""))));
    for d in w.catalog.records.iter().filter(|d| d.enabled && d.is_dossier() && (d.material.as_deref() == Some(&r.id) || d.material_en.as_deref() == Some(&r.id))) {
        lines.push(format!("经历档案《{}》：\n{}", d.title, d.text));
    }
    lines.join("\n")
}

fn question_line(q: &Question, full: bool) -> String {
    let answer = if full { q.answer.clone() } else { q.answer.chars().take(300).collect() };
    format!("题目 {}【{}】{}\n答：{}", q.id, q.category, q.question, if answer.trim().is_empty() { "（还没写）".into() } else { answer })
}

/// The system message and the request for one ask (no model call). `job`, `employer`: 突击题's job
/// and what its company's knowledge/ says. `parts`: a key's part in use (`super::part`).
pub fn prompt_with(parts: &dyn Fn(&str) -> String, w: &Workspace, bank: &Bank, ask: &Ask, job: Option<&JobSnapshot>, employer: &str) -> Result<(String, String), String> {
    let polish = ask.kind == POLISH;
    let target = match (&ask.question, polish) {
        (Some(id), true) => Some(bank.questions.iter().find(|q| &q.id == id).ok_or("这道题已经删除了")?),
        (None, true) => return Err("要润色哪道题？".into()),
        _ => None,
    };
    let category = target.map_or(ask.kind.as_str(), |q| q.category.as_str());
    if !CATEGORIES.contains(&category) {
        return Err("未知的题目类别".into());
    }
    let count = how_many(ask, category, bank, job);
    // what it reads
    let mut sources = vec![];
    let job = if category == "突击题" { job } else { None };
    let in_scope = |q: &&Question| q.category == category && (category != "突击题" || job.is_some_and(|j| q.job.as_ref().is_some_and(|x| x.id == j.id && x.created_at == j.created_at)));
    match category {
        "简历题" => {
            let mats = match target.and_then(|q| q.material.as_ref()) {
                Some(m) => materials(w).into_iter().filter(|r| &r.id == m).collect(),
                None if polish => vec![],
                None => chosen(w, &ask.materials)?,
            };
            if mats.is_empty() && !polish {
                return Err("还没有可以出题的中文素材".into());
            }
            sources.extend(mats.iter().map(|r| material_block(w, r)));
        }
        "通用题" => {
            sources.extend(profile_and_facts(w));
            sources.extend(experiences(w));
        }
        _ => {
            match job {
                Some(job) => {
                    let jd = job.note.as_deref().map(str::trim).filter(|n| !n.is_empty()).unwrap_or("（这个岗位的备注里没有 JD）");
                    sources.push(format!("岗位：{}{}{}\nJD：\n{jd}", job.company, job.position.as_deref().map(|p| format!(" · {p}")).unwrap_or_default(), job.location.as_deref().map(|l| format!("（{l}）")).unwrap_or_default()));
                }
                None if !polish => return Err("突击题要先选一个岗位".into()),
                None => {}
            }
            sources.extend(experiences(w));
            let base: Vec<String> = bank.questions.iter().filter(|q| q.category != "突击题").map(|q| question_line(q, false)).collect();
            if !base.is_empty() && !polish {
                sources.push(format!("已有简历题和通用题，可按公司改写并注明原题\n{}", base.join("\n\n")));
            }
        }
    }
    let have: Vec<String> = bank.questions.iter().filter(in_scope).filter(|q| target.is_none_or(|t| t.id != q.id)).map(|q| format!("- {}", q.question)).collect();
    let rules = if polish { rules_of(w, &[QBANK], true) } else { rules(w, category) };
    let shape = if polish {
        "只输出 JSON\n{\"advice\":\"改了什么（中文，一两句）\",\"answer\":\"新的答案全文\"}".to_string()
    } else {
        let extra = match category {
            "简历题" => ",\"material\":\"它问的素材编号\"",
            "突击题" => ",\"from\":\"改写自哪道题的编号（不是改写就不写）\"",
            _ => "",
        };
        format!("只输出 JSON\n{{\"advice\":\"这次出了什么、还缺什么（中文，一两句）\",\"questions\":[{{\"question\":\"问题\",\"answer\":\"口述稿\"{extra},\"tags\":[\"标签（可不写）\"]}}]}}")
    };
    let head = if polish { parts(POLISH_KEY).replace(CATEGORY, category) } else { parts(BANK_KEYS[CATEGORIES.iter().position(|c| *c == category).unwrap_or(0)]).replace(COUNT, &count.to_string()) };
    let system = format!("{head}\n\n{shape}\n\n## 规则\n{rules}{employer}");
    let mut user = vec![format!("用户本次要求：{}", if ask.request.trim().is_empty() { "（没有）" } else { ask.request.trim() })];
    if let Some(t) = target {
        user.push(format!("要润色的题：\n{}", question_line(t, true)));
    }
    if !sources.is_empty() {
        user.push(format!("资料：\n{}", sources.join("\n\n")));
    }
    if !have.is_empty() && !polish {
        user.push(format!("以下同类题不重复出\n{}", have.join("\n")));
    }
    Ok((system, user.join("\n\n")))
}

/// How many new questions: as asked (at most `MAX`), else the SKILL's default: a job's first 突击题 8,
/// the rest 5. The model is held to it too.
fn how_many(ask: &Ask, category: &str, bank: &Bank, job: Option<&JobSnapshot>) -> usize {
    if ask.count != 0 {
        return ask.count.min(MAX);
    }
    let first = category == "突击题" && !bank.questions.iter().any(|q| q.category == "突击题" && job.is_some_and(|j| q.job.as_ref().is_some_and(|x| x.id == j.id)));
    if first { 8 } else { 5 }
}

/// The JSON in a reply, its end mended when the model left off a closing bracket or two.
pub fn answer_json(text: &str) -> Option<Value> {
    if let Some(start) = text.find('{') {
        let body = text[start..].trim_end().trim_end_matches("```").trim_end();
        for tail in ["", "}", "]}", "}]}", "\"}]}"] {
            if let Ok(v) = serde_json::from_str::<Value>(&format!("{body}{tail}")) {
                return Some(v);
            }
        }
    }
    crate::youzi::provider::json_in(text)
}

/// An id the model wrote: exactly one of `ids`, else the longest of them inside what it wrote
/// (「改写自 q2」), else none.
fn known(raw: Option<String>, ids: &[&str]) -> Option<String> {
    let raw = raw?;
    if ids.contains(&raw.as_str()) {
        return Some(raw);
    }
    ids.iter().filter(|id| raw.contains(**id)).max_by_key(|id| id.len()).map(|id| id.to_string())
}

/// The model's JSON checked: new questions (ids made here) or the new answer. A link it got wrong
/// (素材, 改自) is dropped, said in the advice; the question stays.
pub fn parse(json: &Value, w: &Workspace, bank: &Bank, ask: &Ask, job: Option<&JobSnapshot>) -> Result<Proposal, String> {
    let mut out = Proposal { kind: ask.kind.clone(), advice: json["advice"].as_str().unwrap_or("").trim().into(), ..Default::default() };
    if ask.kind == POLISH {
        let before = bank.questions.iter().find(|q| Some(&q.id) == ask.question.as_ref()).ok_or("这道题已经删除了")?.clone();
        let answer = json["answer"].as_str().map(str::trim).filter(|a| !a.is_empty()).ok_or("模型没有给出新的答案")?;
        out.after = Some(Question { answer: answer.into(), ..before.clone() });
        out.before = Some(before);
        return Ok(out);
    }
    let items = json["questions"].as_array().ok_or("模型没有给出题目")?;
    let mats = materials(w);
    let link = job.map(job_link);
    let mut seen: Vec<String> = bank.questions.iter().map(|q| q.question.trim().to_string()).collect();
    let material_ids: Vec<&str> = mats.iter().map(|r| r.id.as_str()).collect();
    let from_ids: Vec<&str> = bank.questions.iter().filter(|q| q.category != "突击题").map(|q| q.id.as_str()).collect();
    let mut dropped = 0;
    // as many as asked for (none said: the SKILL's default, at most MAX)
    let cap = how_many(ask, &ask.kind, bank, job);
    for item in items.iter() {
        if out.questions.len() >= cap {
            break;
        }
        let question = item["question"].as_str().map(str::trim).unwrap_or("");
        if question.is_empty() || seen.iter().any(|s| s == question) {
            continue; // empty, or the same as one there (or just proposed)
        }
        seen.push(question.into());
        let text = |k: &str| item[k].as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
        let material = match (ask.kind.as_str(), text("material")) {
            ("简历题", raw) => {
                let found = known(raw.clone(), &material_ids);
                dropped += usize::from(raw.is_some() && found.is_none() && ask.materials.len() != 1);
                found.or_else(|| (ask.materials.len() == 1).then(|| ask.materials[0].clone()))
            }
            _ => None,
        };
        let from = match (ask.kind.as_str(), text("from")) {
            ("突击题", raw) => {
                let found = known(raw.clone(), &from_ids);
                dropped += usize::from(raw.is_some() && found.is_none());
                found
            }
            _ => None,
        };
        let tags: Vec<String> = item["tags"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(str::trim).filter(|t| !t.is_empty() && t.chars().count() <= 20).map(String::from).collect()).unwrap_or_default();
        let q = Question { id: seeker::workflow::id()?, category: ask.kind.clone(), question: question.into(), answer: text("answer").unwrap_or_default(), tags, material, job: if ask.kind == "突击题" { link.clone() } else { None }, from, revision: 0 };
        validate(&q)?;
        out.questions.push(q);
    }
    if out.questions.is_empty() {
        return Err("模型没有给出新的题（可能都和已有的重复了）".into());
    }
    if dropped > 0 {
        out.advice = format!("{}（有 {dropped} 道题挂的素材或「改自」对不上，已去掉这个链接）", out.advice).trim().to_string();
    }
    Ok(out)
}

/// What the mock model answers (the same shape a real one returns).
fn mock(w: &Workspace, bank: &Bank, ask: &Ask) -> Value {
    if ask.kind == POLISH {
        let q = bank.questions.iter().find(|q| Some(&q.id) == ask.question.as_ref());
        return serde_json::json!({ "advice": "（模拟）按骨架理了一遍。", "answer": format!("（模拟润色）一句话结论：{}", q.map_or("", |q| q.answer.as_str())) });
    }
    let n = if ask.count == 0 { 3 } else { ask.count.min(MAX) };
    let questions: Vec<Value> = match ask.kind.as_str() {
        "简历题" => chosen(w, &ask.materials).unwrap_or_default().iter().cycle().take(n).enumerate().map(|(i, r)| serde_json::json!({ "question": format!("（模拟）{}里你具体负责什么？（{}）", r.title, i + 1), "answer": format!("我负责{}里的一部分（待补：具体做了什么）。", r.title), "material": r.id })).collect(),
        "通用题" => (1..=n).map(|i| serde_json::json!({ "question": format!("（模拟）通用题 {i}：为什么投这个岗位？"), "answer": "（模拟）因为……", "tags": ["必背"] })).collect(),
        _ => (1..=n).map(|i| serde_json::json!({ "question": format!("（模拟）突击题 {i}：JD 里的要求你怎么证明？"), "answer": "（模拟）我在……", "from": bank.questions.iter().find(|q| q.category != "突击题").map(|q| q.id.clone()) })).collect(),
    };
    serde_json::json!({ "advice": "（模拟模型）出了几道示例题。", "questions": questions })
}

/// The job and what its company's knowledge/ says (突击题, and polishing one that has a job).
pub(super) async fn job_context(app: &AppHandle, job: Option<i64>, cloud: bool) -> Result<(Option<JobSnapshot>, String, String), String> {
    let Some(id) = job else { return Ok((None, String::new(), String::new())) };
    let state = app.state::<AppState>();
    let job = seeker::output::job(&state, id)?;
    let query: String = job.note.as_deref().unwrap_or(&job.company).chars().take(600).collect();
    let lookup = company::lookup(app, Some(&JobRef { id: job.id, created_at: job.created_at.clone() }), &query, cloud).await;
    let (mut employer, mut found) = (String::new(), lookup.note.clone().unwrap_or_default());
    if !lookup.passages.is_empty() {
        let name = lookup.company.clone().unwrap_or_default();
        employer = format!("\n\n公司资料（{name}，来自招聘资料，是招聘方的情况，不是用户的经历）：\n{}", lookup.passages.iter().enumerate().map(|(i, p)| format!("[{}] {}\n{}", i + 1, p.label, p.content)).collect::<Vec<_>>().join("\n\n"));
        found = format!("参考了{name}的 {} 段公司资料", lookup.passages.len());
    }
    Ok((Some(job), employer, found))
}

/// The profile a Rater function uses (`feature`, `FEATURES`; its code, and how it thinks), checked: a cloud one
/// only when Seeker allows it (Rater follows it).
pub(crate) fn chosen_model(p: &crate::youzi::Youzi, w: &Workspace, opts: &Options, feature: &str) -> Result<(String, Level), String> {
    let prof = p.profile(opts.of(feature).model.as_deref())?;
    if prof.cloud_id().is_some() && !w.catalog.settings.cloud_allowed {
        return Err("Seeker 资料（Rater 也照它）还没允许发给云端，请在 Seeker 的设置里打开".into());
    }
    Ok((prof.code(), prof.level()))
}

/// A profile's code names a cloud one.
pub(crate) fn is_cloud(p: &crate::youzi::Youzi, code: &str) -> bool {
    p.profile(Some(code)).is_ok_and(|x| x.cloud_id().is_some())
}

/// What one call to Rater's model gave: its JSON (None: the mock model; the caller makes the answer
/// up) and the model's name.
pub(crate) struct Reply {
    pub json: Option<Value>,
    pub model: String,
}

/// One call to Rater's model (`chosen_model`), no tools, no loops. `max`: the reply's length before
/// room to think.
pub(crate) async fn call(state: &AppState, model: &str, system: &str, user: &str, max: i64, level: &Level) -> Result<Reply, String> {
    use crate::youzi::{context, provider::{self, Event, Msg, Target}, schedule};
    let route = schedule::route(&state.youzi, Some(model))?;
    let output = route.with_thinking(max, level.thinking());
    if context::estimate(system) + context::estimate(user) + output + 512 > route.window {
        return Err("资料超出所选模型的上下文，请少选几段素材，或换更大上下文的模型".into());
    }
    if matches!(&route.target, Target::Mock { .. }) {
        return Ok(Reply { json: None, model: route.name });
    }
    let mut answer = String::new();
    let mut finish = String::new();
    let stream = provider::stream(route.target.clone(), vec![Msg::new("system", system), Msg::new("user", user)], provider::Options { max_tokens: Some(output), thinking: Some(level.thinking()), effort: level.effort(), one_off: true, ..Default::default() }, |event| match event {
        Event::Content(text) => answer.push_str(&text),
        Event::Finished(reason) => finish = reason,
        _ => (),
    });
    tokio::time::timeout(std::time::Duration::from_secs(300), stream).await.map_err(|_| "模型等待超时，请重试或换模型".to_string())??;
    crate::youzi::provider::check_finish(&finish)?;
    let json = answer_json(&answer).ok_or("模型没有返回可用的结果，请重试")?;
    Ok(Reply { json: Some(json), model: route.name })
}

/// One SKILL run: reads, asks Rater's model once, checks the answer. Nothing is written.
pub async fn generate(app: &AppHandle, ask: Ask) -> Result<Proposal, String> {
    let state = app.state::<AppState>();
    let (w, mut bank, opts) = state.youzi.with_db(|c| Ok((seeker::read(c)?, read(c)?, options(c)?)))?;
    if let Some(q) = &ask.pending {
        bank.questions.retain(|x| x.id != q.id);
        bank.questions.push(q.clone());
    }
    let (model, level) = chosen_model(&state.youzi, &w, &opts, if ask.kind == POLISH { "polish" } else { "suggest" })?;
    let cloud = is_cloud(&state.youzi, &model);
    if ask.kind == "突击题" && ask.job.is_none() {
        return Err("突击题要先选一个岗位".into());
    }
    // a 突击题 being polished reads its job too (gone: without it)
    let job_id = match ask.kind.as_str() {
        "突击题" => ask.job,
        POLISH => bank.questions.iter().find(|q| Some(&q.id) == ask.question.as_ref() && q.category == "突击题").and_then(|q| q.job.as_ref()).map(|j| j.id),
        _ => None,
    };
    let (job, employer, found) = match job_context(app, job_id, cloud).await {
        Ok(x) => x,
        Err(_) if ask.kind == POLISH => (None, String::new(), String::new()),
        Err(e) => return Err(e),
    };
    let (system, user) = prompt_with(&|k| crate::youzi::prompts::part_of(&state.youzi, k), &w, &bank, &ask, job.as_ref(), &employer)?;
    let reply = call(&state, &model, &system, &user, if ask.kind == POLISH { 2048 } else { 6144 }, &level).await?;
    let json = reply.json.unwrap_or_else(|| mock(&w, &bank, &ask));
    let mut proposal = parse(&json, &w, &bank, &ask, job.as_ref())?;
    proposal.model = reply.model;
    proposal.note = found;
    Ok(proposal)
}

#[tauri::command]
pub async fn youzi_rater_suggest(app: AppHandle, ask: Ask) -> Result<Proposal, String> {
    generate(&app, ask).await
}

/// Writes the ticked new questions; one undo step.
pub fn add(c: &Connection, questions: &[Question]) -> Result<(), String> {
    let tx = crate::modules::common::Tx::begin(c)?;
    for q in questions {
        if q.revision != 0 {
            return Err("只能加新题".into());
        }
        put(&tx, q)?;
    }
    tx.commit()
}

#[tauri::command]
pub async fn youzi_rater_add(state: tauri::State<'_, AppState>, questions: Vec<Question>) -> Result<Bank, String> {
    if questions.is_empty() {
        return Err("至少勾上一道".into());
    }
    state.with_youzi_undo(&format!("补题（{} 道）", questions.len()), |c| {
        add(c, &questions)?;
        read(c)
    })
}

/// The rules the program brings (规则 page: shown until the user writes their own).
#[tauri::command]
pub fn youzi_rater_defaults() -> Vec<Builtin> {
    builtins()
}

#[tauri::command]
pub async fn youzi_rater_options(state: tauri::State<'_, AppState>) -> Result<Options, String> {
    state.youzi.with_db(|c| options(c))
}

/// Like the other assistants' settings: not undone. A function of its own has a model.
#[tauri::command]
pub async fn youzi_rater_options_set(state: tauri::State<'_, AppState>, options: Options) -> Result<Options, String> {
    if options.features.iter().any(|(k, v)| !FEATURES.iter().any(|(f, _)| f == k) || v.model.is_none()) {
        return Err("设置里有不认识的功能，请刷新".into());
    }
    state.youzi.with_db(|c| {
        pref_set(c, OPTIONS, &options)?;
        Ok(options.clone())
    })
}

/// `prompt_with` on the built-in parts.
#[cfg(test)]
pub fn prompt(w: &Workspace, bank: &Bank, ask: &Ask, job: Option<&JobSnapshot>, employer: &str) -> Result<(String, String), String> {
    prompt_with(&part, w, bank, ask, job, employer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youzi::assistants::seeker::{catalog, Point};
    use crate::youzi::store::tests::memory_db;
    use serde_json::json;

    fn record(id: &str, kind: &str, category: &str, title: &str, text: &str) -> Record {
        Record { id: id.into(), kind: kind.into(), category: category.into(), title: title.into(), text: text.into(), lang: "cn".into(), ..Default::default() }
    }

    /// A made-up Seeker and bank: two materials (one with its 档案), facts, rules, two questions.
    fn seeded(c: &Connection) {
        let mut notes = record("m-notes", "material", "项目", "柚子笔记", "读书笔记整理工具");
        notes.role = "独立开发".into();
        notes.points = vec![Point { id: "a".into(), text: "**检索改进**：按意思搜索".into() }];
        let mut profile = record("p", "profile", "基本信息", "基本信息", "");
        profile.fields = vec![seeker::HeaderField { id: "f1".into(), label: "姓名".into(), value: "林小柚".into(), visible: true }];
        let mut dossier = record("d", "fact", "经历档案", "柚子笔记 经历档案", "本人负责全部代码，向量用的是本地模型。");
        dossier.material = Some("m-notes".into());
        let mut shared = record("r1", "rule", "共用准则", "定位", "只做指定的事。");
        shared.lang = String::new();
        for r in [notes, record("m-work", "material", "工作", "示例证券", "研究部实习"), profile, dossier, record("f", "fact", "个人事实", "到岗时间", "2027 年 4 月后"), shared, record("r2", "rule", "题库维护", "答案要求", "能口述。"), record("r3", "rule", "通用题", "自己写的", "只出自我介绍。"), record("x", "rule", "素材润色", "别的", "不该读到")] {
            catalog::put(c, &r).unwrap();
        }
        put(c, &Question { id: "q1".into(), category: "简历题".into(), question: "柚子笔记里你负责什么？".into(), answer: "全部代码。".into(), material: Some("m-notes".into()), ..Default::default() }).unwrap();
        put(c, &Question { id: "q2".into(), category: "通用题".into(), question: "为什么投这个岗位？".into(), answer: "因为……".into(), ..Default::default() }).unwrap();
    }

    fn bank_job() -> JobSnapshot {
        JobSnapshot { id: 4, company: "柚子银行".into(), position: Some("数据分析师".into()), location: Some("上海".into()), link: None, note: Some("负责信贷数据分析，要求 SQL。".into()), created_at: "2026-10-01T00:00:00.000Z".into() }
    }

    fn ask(kind: &str) -> Ask {
        Ask { kind: kind.into(), ..Default::default() }
    }

    #[test]
    fn each_skill_reads_its_workflow_and_what_it_needs() {
        let c = memory_db();
        seeded(&c);
        let (w, bank) = (seeker::read(&c).unwrap(), read(&c).unwrap());
        // 简历题: the default workflow, the material with its 档案, what's there already
        let (system, user) = prompt(&w, &bank, &Ask { materials: vec!["m-notes".into()], count: 2, ..ask("简历题") }, None, "").unwrap();
        for part in ["## 工作原则\n- 说明简明易懂", "- 只提议，用户确认后才写进题库", "# 题库维护\n\n## 答案要求\n1. 能口述。", "# 工作流：简历题\n\n## 工作流\n1. 面试官照着简历问", "按工作流出满 2 道新的简历题", "# 答案\n答案是用户自己的口述稿"] {
            assert!(system.contains(part), "{part}\n{system}");
        }
        assert!(!system.contains("不该读到") && !system.contains("只做指定的事"), "{system}");
        for part in ["素材 m-notes【项目】柚子笔记｜独立开发", "- 检索改进：按意思搜索", "经历档案《柚子笔记 经历档案》", "以下同类题不重复出\n- 柚子笔记里你负责什么？"] {
            assert!(user.contains(part), "{part}\n{user}");
        }
        assert!(!user.contains("示例证券"));
        // nothing chosen and no draft: every 项目 / 工作
        assert!(prompt(&w, &bank, &ask("简历题"), None, "").unwrap().1.contains("示例证券"));
        // 通用题: the user's own workflow replaces the default; 基本信息, facts, the experiences
        let (system, user) = prompt(&w, &bank, &ask("通用题"), None, "").unwrap();
        assert!(system.contains("# 工作流：通用题\n\n## 自己写的\n1. 只出自我介绍。") && !system.contains("1. 按本次要求选题"), "{system}");
        for part in ["基本信息：\n- 姓名：林小柚", "已确认事实：\n- [个人事实] 到岗时间：2027 年 4 月后", "经历（简历素材，", "【项目】柚子笔记｜独立开发\n  读书笔记整理工具\n  - 检索改进：按意思搜索"] {
            assert!(user.contains(part), "{part}\n{user}");
        }
        assert!(!user.contains("本人负责全部代码"));
        // 突击题: needs a job; the JD and the other questions to adapt; 8 the first time
        assert!(prompt(&w, &bank, &ask("突击题"), None, "").is_err());
        let (system, user) = prompt(&w, &bank, &ask("突击题"), Some(&bank_job()), "\n公司资料（柚子银行…）").unwrap();
        assert!(system.contains("出满 8 道新的突击题") && system.contains("公司资料（柚子银行…）") && system.contains("\"from\""), "{system}");
        assert!(user.contains("岗位：柚子银行 · 数据分析师（上海）\nJD：\n负责信贷数据分析") && user.contains("题目 q2【通用题】为什么投这个岗位？") && user.contains("【工作】示例证券") && !user.contains("本人负责全部代码"), "{user}");
        // 润色: the whole answer, no generation workflow
        let mut bank = bank;
        bank.questions.iter_mut().find(|q| q.id == "q1").unwrap().answer = "字".repeat(320) + "末尾事实";
        let (system, user) = prompt(&w, &bank, &Ask { question: Some("q1".into()), ..ask(POLISH) }, None, "").unwrap();
        assert!(system.contains("只改写下面这道简历题的答案") && !system.contains("# 工作流") && user.contains("末尾事实") && user.contains("要润色的题：\n题目 q1【简历题】") && user.contains("经历档案《"), "{user}");
        assert!(prompt(&w, &bank, &Ask { question: Some("gone".into()), ..ask(POLISH) }, None, "").is_err());
    }

    #[test]
    fn the_answer_is_checked_before_anything_is_shown() {
        let c = memory_db();
        seeded(&c);
        let (w, bank) = (seeker::read(&c).unwrap(), read(&c).unwrap());
        let resume = Ask { materials: vec!["m-notes".into()], ..ask("简历题") };
        let ok = json!({ "advice": "两道", "questions": [
            { "question": "为什么用 SQLite？", "answer": "因为轻。", "material": "m-notes", "tags": ["必背", ""] },
            { "question": "柚子笔记里你负责什么？", "answer": "重复的" },
            { "question": "检索怎么做的？", "answer": "按意思。" },
            { "question": " ", "answer": "空的" }
        ] });
        let p = parse(&ok, &w, &bank, &resume, None).unwrap();
        assert_eq!(p.questions.iter().map(|q| (q.question.as_str(), q.material.as_deref(), q.tags.clone(), q.revision)).collect::<Vec<_>>(), [("为什么用 SQLite？", Some("m-notes"), vec!["必背".to_string()], 0), ("检索怎么做的？", Some("m-notes"), vec![], 0)]);
        // a link the model got wrong: dropped (one material chosen: that one), said in the advice
        let p = parse(&json!({ "questions": [{ "question": "x", "material": "没有" }] }), &w, &bank, &resume, None).unwrap();
        assert_eq!(p.questions[0].material.as_deref(), Some("m-notes"));
        let p = parse(&json!({ "questions": [{ "question": "x", "material": "没有" }] }), &w, &bank, &ask("简历题"), None).unwrap();
        assert!(p.questions[0].material.is_none() && p.advice.contains("有 1 道题挂的素材"), "{}", p.advice);
        // the end mended
        assert_eq!(answer_json("好的：{\"questions\":[{\"question\":\"x\"}]").unwrap()["questions"][0]["question"], "x");
        assert_eq!(answer_json("```json\n{\"answer\":\"y\"}\n```").unwrap()["answer"], "y");
        assert!(parse(&json!({ "questions": [] }), &w, &bank, &resume, None).is_err());
        // 突击题: the job goes on each; from must be a 简历题 / 通用题 that is there
        let job = Ask { job: Some(4), ..ask("突击题") };
        let p = parse(&json!({ "questions": [{ "question": "为什么投柚子银行？", "answer": "……", "from": "q2" }] }), &w, &bank, &job, Some(&bank_job())).unwrap();
        assert_eq!((p.questions[0].from.as_deref(), p.questions[0].job.as_ref().map(|j| j.label.as_str())), (Some("q2"), Some("柚子银行 · 数据分析师")));
        let p = parse(&json!({ "questions": [{ "question": "y", "from": "nope" }, { "question": "z", "from": "改写自 q2" }] }), &w, &bank, &job, Some(&bank_job())).unwrap();
        assert_eq!(p.questions.iter().map(|q| q.from.as_deref()).collect::<Vec<_>>(), [None, Some("q2")]);
        // 润色: the same question with the new answer (its revision, so a save checks it)
        let p = parse(&json!({ "advice": "顺了", "answer": "新答案" }), &w, &bank, &Ask { question: Some("q1".into()), ..ask(POLISH) }, None).unwrap();
        let after = p.after.unwrap();
        assert_eq!((p.before.unwrap().answer, after.answer.as_str(), after.revision), ("全部代码。".to_string(), "新答案", 1));
        // the mock model's answers pass the same checks
        for a in [resume.clone(), ask("通用题"), Ask { question: Some("q2".into()), ..ask(POLISH) }] {
            assert!(parse(&mock(&w, &bank, &a), &w, &bank, &a, None).is_ok(), "{a:?}");
        }
        assert!(parse(&mock(&w, &bank, &job), &w, &bank, &job, Some(&bank_job())).is_ok());
    }

    #[test]
    fn ticked_questions_go_in_with_one_undo_step_and_from_a_card_too() {
        let c = memory_db();
        seeded(&c);
        let (w, bank) = (seeker::read(&c).unwrap(), read(&c).unwrap());
        let p = parse(&mock(&w, &bank, &ask("通用题")), &w, &bank, &ask("通用题"), None).unwrap();
        let mut h = crate::undo::History::default();
        crate::undo::tests::step(&c, &mut h, "补题（3 道）", |c| add(c, &p.questions));
        assert_eq!(read(&c).unwrap().questions.len(), 5);
        assert!(add(&c, &p.questions).is_err()); // not twice (revision 0 is new only)
        crate::undo::undo(&c, &mut h).unwrap();
        assert_eq!(read(&c).unwrap().questions.len(), 2);

        // in a conversation: the card carries them; confirming writes the ticked ones (Rater's own undo step)
        let dir = crate::db::tests::temp_dir("qbank-card");
        let st = crate::AppState::init(crate::paths::DataPaths::new(dir.to_path_buf()), &dir, crate::youzi::Mode::Mock);
        st.youzi.with_db(|c| {
            seeded(c);
            c.execute_batch("INSERT INTO sessions (title) VALUES ('t'); INSERT INTO runs (session_id, model, model_name, state) VALUES (1, 'local:x', 'X', 'completed');").map_err(crate::modules::common::err)
        }).unwrap();
        let tool = crate::youzi::skills::qbank::TOOL;
        let field = |label: &str, after: &str| crate::youzi::act::Field { label: label.into(), before: None, after: after.into(), long: false };
        st.youzi.with_db(|c| {
            for (i, q) in p.questions.iter().enumerate() {
                // the first as a card kept from before 2.1.4 (its tool's old name): read, confirmed and undone the same
                crate::youzi::act::card::add_rater(c, 1, if i == 0 { "pomelo_qbank_general" } else { tool }, &q.question, &[field("类别", "通用题")], q)?;
            }
            let after = Question { answer: "改过的".into(), ..read(c)?.questions[1].clone() };
            crate::youzi::act::card::add_rater(c, 1, tool, &after.question, &[], &after)
        }).unwrap();
        let card = st.youzi.with_db(|c| crate::youzi::act::card_of(c, 1)).unwrap().unwrap();
        assert_eq!(card.items.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(), ["新通用题", "新通用题", "新通用题", "改答案"]);
        // the old one is found for `replace` as today's tool, and its answer rewritten in place keeps it a 题库 item
        assert_eq!(st.youzi.with_db(|c| crate::youzi::act::card::find_ref(c, &[], 1, "1")).unwrap(), (1, 0, tool.to_string()));
        st.youzi.with_db(|c| crate::youzi::act::card::replace_rater(c, 1, 0, "pomelo_qbank_general", &p.questions[0].question, &[field("类别", "通用题")], &p.questions[0])).unwrap();
        let picks: Vec<_> = [0, 2, 3].map(|position| crate::youzi::act::card::Pick { position, option: None, skip: vec![] }).into();
        let card = crate::youzi::act::card::confirm(&st, 1, &picks).unwrap();
        assert_eq!(card.items.iter().map(|i| (i.checked, i.written.as_ref().map(|w| (w.kind.as_str(), w.gone)))).collect::<Vec<_>>(), [(true, Some(("rater", false))), (false, None), (true, Some(("rater", false))), (true, Some(("rater", false)))]);
        let bank = st.youzi.with_db(|c| read(c)).unwrap();
        assert_eq!((bank.questions.len(), bank.questions[1].answer.as_str()), (4, "改过的"));
        assert_eq!(crate::undo::step_back(&st, false).unwrap().label.as_deref(), Some("柚子：3 道题"));
        let card = st.youzi.with_db(|c| crate::youzi::act::card_of(c, 1)).unwrap().unwrap();
        assert_eq!(card.items.iter().filter_map(|i| i.written.as_ref()).map(|w| w.gone).collect::<Vec<_>>(), [true, true, false]); // the edited one is still there
        assert_eq!(st.youzi.with_db(|c| read(c)).unwrap().questions[1].answer, "因为……");
    }

    /// Richer made-up material for the real-model runs (still fictional).
    fn seeded_rich(c: &Connection) {
        seeded(c);
        let mut notes = catalog::load(c).unwrap().records.into_iter().find(|r| r.id == "m-notes").unwrap();
        notes.time = "2026.03 - 至今".into();
        notes.stack = "Rust、SQLite、本地向量模型".into();
        notes.points = vec![
            Point { id: "a".into(), text: "**检索改进**：用本地向量模型做按意思搜索，在 120 条测试问题上前 5 条命中率从 54% 提到 81%".into() },
            Point { id: "b".into(), text: "**数据整理**：把零散笔记按书合并成卷，去重后条数减少 30%".into() },
            Point { id: "c".into(), text: "**离线优先**：全部数据存在本机 SQLite，单文件备份".into() },
        ];
        catalog::put(c, &notes).unwrap();
        let mut orange = record("m-orange", "material", "项目", "橙子识别", "四类水果图像分类");
        (orange.role, orange.time, orange.stack) = ("项目组长".into(), "2025.12 - 2026.01".into(), "PyTorch、MobileNetV2".into());
        orange.points = vec![Point { id: "a".into(), text: "**模型迭代**：带 3 人小组两轮调参，测试集准确率 0.91".into() }, Point { id: "b".into(), text: "**类别均衡**：样本 20:75 失衡，加权采样后验证集 Macro-F1 从 0.88 到 0.92".into() }];
        catalog::put(c, &orange).unwrap();
        let mut d = record("d2", "fact", "经历档案", "橙子识别 经历档案", "本人负责第二版和最终版的调参与类别均衡；数据清洗是队友做的；测试集只有 60 张图，结果波动大。");
        d.material = Some("m-orange".into());
        catalog::put(c, &d).unwrap();
        catalog::put(c, &record("f2", "fact", "个人事实", "语言成绩", "CET-4 580，没考 CET-6")).unwrap();
    }

    /// Opt-in, a real cloud model:
    /// POMELO_CLOUD_KEY_FILE=… [POMELO_CLOUD_SERVICE=…] [POMELO_CLOUD_MODEL=…] (chat.rs `cloud_target`).
    /// [POMELO_THINK=1] [POMELO_QBANK_CASE=简历题|通用题|突击题|润色] [POMELO_QBANK_OUT=<report.md>]
    ///   cargo test --manifest-path src-tauri/Cargo.toml real_qbank -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_qbank() {
        use crate::youzi::provider::{self, Event, Msg, Target};
        let target = match crate::youzi::chat::tests::cloud_target() {
            Some((t, _)) => t,
            None => return eprintln!("needs POMELO_CLOUD_KEY_FILE"),
        };
        let name = match &target { Target::Cloud { model, .. } => model.api_model.clone(), _ => "mock".into() };
        let think = std::env::var("POMELO_THINK").as_deref() == Ok("1");
        let c = memory_db();
        seeded_rich(&c);
        let (w, bank) = (seeker::read(&c).unwrap(), read(&c).unwrap());
        let only = std::env::var("POMELO_QBANK_CASE").ok();
        let cases = [
            ("简历题（柚子笔记、橙子识别，4 道）", Ask { materials: vec!["m-notes".into(), "m-orange".into()], count: 4, ..ask("简历题") }, None),
            ("通用题（3 道）", Ask { count: 3, request: "要有 1 分钟自我介绍".into(), ..ask("通用题") }, None),
            ("突击题（柚子银行 · 数据分析师，默认条数）", ask("突击题"), Some(JobSnapshot { note: Some("岗位职责：1. 负责信贷业务的数据分析和报表；2. 用 SQL、Python 做数据清洗和建模；3. 和业务部门沟通需求。任职要求：统计、计算机相关专业；熟悉 SQL；有机器学习项目经历优先。".into()), ..bank_job() })),
            ("润色（柚子笔记里你负责什么？）", Ask { question: Some("q1".into()), ..ask(POLISH) }, None),
        ];
        let mut report = vec![format!("# Rater 题库 SKILL 真测：{name}{}\n", if think { "（思考）" } else { "" })];
        for (label, a, job) in cases {
            if only.as_deref().is_some_and(|o| !label.starts_with(o)) {
                continue;
            }
            let (system, user) = prompt(&w, &bank, &a, job.as_ref(), "").unwrap();
            // room to think, as the app gives it (Route::with_thinking): a model that always thinks too
            let room = match &target {
                Target::Cloud { model, .. } if model.thinking.thinks(think) => crate::youzi::context::think_room(model.context_window),
                _ if think => crate::youzi::context::think_room(16384),
                _ => 0,
            };
            let start = std::time::Instant::now();
            let (mut answer, mut finish) = (String::new(), String::new());
            let call = provider::stream(target.clone(), vec![Msg::new("system", &system), Msg::new("user", &user)], provider::Options { max_tokens: Some(if a.kind == POLISH { 2048 } else { 6144 } + room), thinking: Some(think), one_off: true, ..Default::default() }, |e| match e {
                Event::Content(t) => answer.push_str(&t),
                Event::Finished(r) => finish = r,
                _ => (),
            });
            let res = tauri::async_runtime::block_on(async { tokio::time::timeout(std::time::Duration::from_secs(600), call).await });
            let secs = start.elapsed().as_secs();
            report.push(format!("## {label}\n\n用时 {secs} 秒；结束原因 {finish}"));
            if let Err(e) = res.map_err(|_| "超时".to_string()).and_then(|r| r) {
                report.push(format!("- **失败**：{e}\n"));
                continue;
            }
            let parsed = answer_json(&answer).ok_or_else(|| "回答里没有 JSON".to_string()).and_then(|j| parse(&j, &w, &bank, &a, job.as_ref()));
            match parsed {
                Err(e) => report.push(format!("- **没通过检查**：{e}\n\n原文：\n\n```\n{answer}\n```\n")),
                Ok(p) => {
                    // numbers in the answers that the material doesn't have (maybe made up)
                    let source = format!("{system}\n{user}");
                    let odd = |text: &str| -> Vec<String> {
                        let mut out: Vec<String> = text.split(|ch: char| !(ch.is_ascii_digit() || ch == '.' || ch == '%')).map(|s| s.trim_matches('.')).filter(|s| s.chars().any(|ch| ch.is_ascii_digit()) && s.len() > 1 && !source.contains(*s)).map(String::from).collect();
                        out.dedup();
                        out
                    };
                    report.push(format!("- 说明：{}", p.advice));
                    if let (Some(b), Some(after)) = (&p.before, &p.after) {
                        report.push(format!("- 原答案（约 {} 秒）：{}\n- 新答案（约 {} 秒）：{}{}", seconds(&b.answer), b.answer, seconds(&after.answer), after.answer, match odd(&after.answer).as_slice() { [] => String::new(), x => format!("\n  - ⚠️ 资料里没有的数字：{}", x.join("、")) }));
                    }
                    if a.kind != POLISH {
                        report.push(format!("- 出了 {} 道（要的 {}）", p.questions.len(), if a.count == 0 { "默认".to_string() } else { a.count.to_string() }));
                    }
                    for q in &p.questions {
                        let s = seconds(&q.answer);
                        let extra = [q.material.as_ref().map(|m| format!("素材 {m}")), q.from.as_ref().map(|f| format!("改自 {f}")), (!q.tags.is_empty()).then(|| format!("标签 {}", q.tags.join("、")))].into_iter().flatten().collect::<Vec<_>>().join("；");
                        report.push(format!("\n### {}\n\n约 {s} 秒{}{}\n\n{}{}", q.question, if s > LIMIT { "（超过 90 秒）" } else { "" }, if extra.is_empty() { String::new() } else { format!("；{extra}") }, q.answer, match odd(&q.answer).as_slice() { [] => String::new(), x => format!("\n\n⚠️ 资料里没有的数字：{}", x.join("、")) }));
                    }
                    report.push(String::new());
                }
            }
        }
        let text = report.join("\n");
        eprintln!("{text}");
        if let Ok(out) = std::env::var("POMELO_QBANK_OUT") {
            std::fs::write(out, text).unwrap();
        }
    }
}
