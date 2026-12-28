//! 技能: what 柚子 can do beyond answering. One 手册 chapter lists them (tools/mod.rs `Group`: 内置 and 插件, then my own,
//! mine.rs), each with one switch; on means offered, and 柚子 uses it when the question needs it — nothing to press.
//! - Here are the ones with a text of their own (md.rs) and a flow (`SKILLS`), each part of a 技能 (`Skill::group`): 书单 / 影单检索 in Rust,
//!   联网搜索 the engine's web_tavily (web.rs)… Their keys live only in the keychain (KeyStore); one that lacks a required
//!   key isn't offered. The switches live in youzi.db `preferences` (`skills`, by `Group::key`; `on` reads the older ones).
//! - 联网搜索: 柚子 writes the search words itself; its text (md.rs) keeps private content out of them.
//! - Results are numbered web sources (cite.rs) saved with the run; their 「查了」 entries go along with
//!   later questions (data::WEB is never private).
//! - Elsewhere (`work`): a 新书影 柚子 proposes takes the creator / country / 类型 from the lookup when
//!   the skill is on.
//! - v0.4.5 阶段 9: 读文件 (files.rs: the question's own files — outline, read, find) and 查知识库 (the
//!   conversation's 知识库, knowledge.rs), on by default, offered only where there is
//!   something to read (`Ctx`); chat.rs runs them (they need the question). Saving a reply as Word is mine to
//!   click (work.rs).
//! - v0.7 阶段 ④: 「Seeker 资料」 (seeker.rs) reads Seeker and Rater; on by default, not
//!   offered when both are hidden; chat.rs runs it with the answer's `Access` (cloud, hidden).
//! - v0.7 阶段 ⑤: the three 题库 SKILLs (qbank.rs; 简历题 / 通用题 / 突击题) propose questions for Rater:
//!   they write (a card), never for 定时任务; not offered when Rater is hidden.
//! - v0.8: Excel 工具箱 (v2.1.0: the engine's excel_*, its write tools proposing into the card: drafts.rs; reads only
//!   with a table or a 知识库, `Ctx::tables`). Word 工具箱 the same way (v2.1.0: the engine's word_*, `Ctx::docs`).
//!   定时任务 get 联网搜索 and the file toolboxes (their cards wait in the conversation they wrote); not the 题库 SKILLs.
//! - 文本工具箱 is the engine's txt_* (Pomelo's own `pomelo_text` is gone; its old cards still show, work.rs), PDF 工具箱
//!   changes PDFs too (pdf_edit…, drafts.rs); both offered only where there is a file of theirs (`Ctx::text`, `Ctx::pdf`).
//! - Not a tool, ever: starting / stopping models, 芝麻开门, import / export, backups (act/).

pub mod files;
pub mod md;
pub mod mine;
pub mod enginekit;
pub mod qbank;
pub mod seeker;
pub mod toolbox;
pub mod transcribe;
pub mod web;
pub mod works;

use super::cite::Sources;
use super::data::{self, clip, Answer};
use super::store::{pref_get, pref_set};
use super::tools::Group;
use crate::AppState;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use tauri::{AppHandle, Manager, State};
use works::{Which, Work};

pub(crate) mod library;
mod mock;
pub use mock::*;

pub const BOOKS: &str = "books";
pub const FILMS: &str = "films";
/// 书单 and 影单检索's one tool; `kind` (book / film, those switched on) picks which.
pub const WORKS_TOOL: &str = "pomelo_find_work";
pub const WEB: &str = "web";
pub const FILES: &str = "files";
pub const KB: &str = "kb";
pub const KB_TOOL: &str = super::knowledge::TOOL;
pub const WORD: &str = "word";
pub const TEXT: &str = "text";
pub const SEEKER: &str = "seeker";
pub const SEEKER_TOOL: &str = seeker::TOOL;
pub const QBANK_RESUME: &str = "qbank_resume";
pub const QBANK_GENERAL: &str = "qbank_general";
pub const QBANK_JOB: &str = "qbank_job";
pub const EXCEL: &str = "excel";
pub const PDF: &str = "pdf";
/// The engine's ppt_*, and its image_* and audio_*: no SKILL.md of their own, only tools (enginekit.rs `skill_of`).
pub const SLIDES: &str = "slides";
pub const MEDIA: &str = "media";
const PREF: &str = "skills";
/// The contact Wikidata / Open Library get (the user sets it in the 手册).
const CONTACT: &str = "skills.contact";
/// Titles one call looks up.
const TITLES: usize = 5;

pub struct KeySpec {
    pub account: &'static str,
    pub label: &'static str,
    /// Without it the skill can't work (else it only checks less).
    pub required: bool,
}

/// One node of a skill's flow (the 手册 draws it): what happens, in order, with the checks and the
/// loops the code really has.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Flow {
    Step { text: &'static str },
    /// `ask`: the check; `yes`: its label and the steps on that side (`join`: the step it goes on at,
    /// "" = it ends there); `no`: the label of the way on down.
    Check { ask: &'static str, yes: &'static str, side: &'static [&'static str], join: &'static str, no: &'static str },
    /// Goes back to the step `back` while `text` says so.
    Again { text: &'static str, back: &'static str },
}

pub(crate) const fn s(text: &'static str) -> Flow {
    Flow::Step { text }
}

pub(crate) const fn check(ask: &'static str, yes: &'static str, side: &'static [&'static str], join: &'static str, no: &'static str) -> Flow {
    Flow::Check { ask, yes, side, join, no }
}

pub(crate) const fn again(text: &'static str, back: &'static str) -> Flow {
    Flow::Again { text, back }
}

/// 题库 SKILLs: a pending card's question (`replace`) or a bank question (`question`) first.
const REWRITE_PENDING: Flow = check("改卡片里还没确认的题？", "是", &["Rater 的模型按你的话重写那道题的答案", "换掉卡片里那一条"], "你勾选、确认", "否");
const CHECKED: &str = "检查模型的回答（素材、改自对得上，去掉重复，条数不超）";
const POLISH_BANK: Flow = check("说了题库里哪道题？", "是", &["按字找那道题（没找到或有几道 → 问你）", "Rater 的模型重写它的答案"], CHECKED, "否");
const QBANK_END: [Flow; 5] = [
    s(CHECKED),
    check("回答用不了？", "是", &["告诉柚子没出成"], "", "否"),
    s("放进确认卡片"),
    s("你勾选、确认"),
    s("写进题库（一步撤销）"),
];

pub struct Skill {
    pub key: &'static str,
    /// The 技能 of the 手册 it is part of (one switch for all of them).
    pub group: Group,
    pub name: &'static str,
    pub tool: &'static str,
    /// Its flow (the 手册 draws it as a chart).
    pub flow: &'static [Flow],
    pub keys: &'static [KeySpec],
}

pub const SKILLS: &[Skill] = &[
    Skill {
        key: BOOKS,
        group: Group::Works,
        name: "general-book-lookup",
        tool: WORKS_TOOL,
        flow: &[
            s("书名（和作者）"),
            s("Wikidata 按书名找，作者对得上的优先"),
            check("Wikidata 没找到？", "是", &["Open Library 按书名找", "也没有就说查不到，不编"], "作者 · 国家 · 类型", "找到了"),
            s("Open Library 核对作者"),
            check("作者对不上？", "是", &["以 Wikidata 为准，注明不一样"], "作者 · 国家 · 类型", "对得上"),
            s("作者 · 国家 · 类型"),
        ],
        keys: &[],
    },
    Skill {
        key: FILMS,
        group: Group::Works,
        name: "general-film-lookup",
        tool: WORKS_TOOL,
        flow: &[
            s("名称（和导演）"),
            s("Wikidata 按名称找，导演对得上的优先"),
            check("Wikidata 没找到？", "是", &["TMDb（填了 Token）或 Jikan 按名称找", "也没有就说查不到，不编"], "导演 · 国家 · 类型", "找到了"),
            check("电影、剧集，填了 TMDb Token？", "是", &["TMDb 核对导演"], "导演 · 国家 · 类型", "否"),
            check("是动漫？", "是", &["Jikan 核对"], "导演 · 国家 · 类型", "否"),
            s("不核对，只用 Wikidata"),
            s("导演 · 国家 · 类型"),
        ],
        keys: &[KeySpec { account: works::TMDB_ACCOUNT, label: "TMDb Read Access Token", required: false }],
    },
    Skill {
        key: WEB,
        group: Group::Web,
        name: "general-web-search",
        tool: web::TOOL,
        flow: &[
            s("问题"),
            s("柚子写搜索词"),
            s("引擎用 Tavily 搜（web_tavily），读搜到的网页摘要"),
            again("不够就换个词再搜（一条回答最多查 12 轮）", "柚子写搜索词"),
            s("回答带来源"),
        ],
        keys: &[KeySpec { account: web::ACCOUNT, label: "Tavily API Key", required: true }],
    },
    Skill {
        key: FILES,
        group: Group::Files,
        name: "general-file-reader",
        tool: files::TOOL,
        flow: &[
            s("这个问题带的文件"),
            check("放得进这次的篇幅？", "是", &["全文随问题发给模型"], "回答标出处", "放不下"),
            s("先给目录和按问题挑出的段落"),
            s("柚子按段号读 / 按字找"),
            again("不够就再读（一条回答最多查 12 轮）", "柚子按段号读 / 按字找"),
            check("问到文档里的图？", "是", &["列出 Word、PowerPoint、PDF 里的图片", "云端模型看一张（PDF 看整页）"], "回答标出处", "否"),
            s("回答标出处"),
        ],
        keys: &[],
    },
    Skill {
        key: KB,
        group: Group::Kb,
        name: "general-knowledge-base",
        tool: KB_TOOL,
        flow: &[
            s("问题"),
            s("选库：对话选的和 Inbox，没选就全部"),
            check("用的是云端模型？", "是", &["跳过设成不发给云端的文件夹"], "找段落 / 列文件 / 读整篇", "否"),
            s("找段落 / 列文件 / 读整篇"),
            check("是图片、扫描件或文档里的图？", "是", &["字在这台 Mac 上认，认完能找；样子云端模型能看"], "回答标出处", "否"),
            again("不够就再查（一条回答最多查 12 轮）", "找段落 / 列文件 / 读整篇"),
            s("回答标出处"),
        ],
        keys: &[],
    },
    Skill {
        key: PDF,
        group: Group::Pdf,
        name: "general-pdf-toolkit",
        tool: "pdf_read",
        flow: &[
            s("这个问题带的 PDF、知识库里的 PDF"),
            s("柚子按页读 / 按字找 / 看目录 / 看信息"),
            check("扫描的页？", "是", &["在这台 Mac 上识别（断网也行）"], "回答按页标出处", "有字"),
            check("要看某一页的样子？", "是", &["现画那一页给云端模型"], "回答按页标出处", "否"),
            again("不够就再读（一条回答最多查 12 轮）", "柚子按页读 / 按字找 / 看目录 / 看信息"),
            check("公式、复杂排版要准（Mathpix）？", "是", &["先报价", "一次超过 $3 或所有 App 最近 24 小时合计超过 $20：问你", "只上传那几页，记进引擎的账本"], "回答按页标出处", "否"),
            check("要改 PDF 或做新的 PDF？", "是", &["柚子交一步：改页序、标注、表单、目录，永久涂黑，做成可搜索的，拆出几页、拼几份、图片打包成 PDF", "新建的存桌面（说了文件夹没允许过的先问你）", "永久涂黑、受保护、开发版不能直接改的 → 确认卡片（做了什么、几页），你点「写入文件」才从原文件重做、写入", "别的回答结束时留一份原来的、写入；文件被改过就不写", "卡片上「已写入」和「撤销」（30 天内）"], "回答按页标出处", "否"),
            s("回答按页标出处"),
        ],
        keys: &[],
    },
    Skill {
        key: WORD,
        group: Group::Office,
        name: "general-word-toolkit",
        tool: "word_read",
        flow: &[
            s("这个问题带的 Word、知识库里的 Word（.docx 能改）"),
            s("先看结构、按段落编号读或按字找（读的是原文件现在的样子）"),
            check("要改或新建？", "否", &["回答标出处"], "", "是"),
            check("装着的 engine 能改？", "否", &["只读，手册里说要新的 engine"], "", "能"),
            s("柚子交一批改动：改字、表格、批注、修订、照模板填、图片、更新目录页码，或新建"),
            check("有一处没做成？", "是", &["整批不做，原因交给柚子"], "柚子交一批改动：改字、表格、批注、修订、照模板填、图片、更新目录页码，或新建", "没有"),
            check("新建、写了文件夹？", "是", &["没允许过的问你（允许了记住；不允许或没人能问 → 桌面）"], "改好这一步，接着改就照改完的样子", "否"),
            s("改好这一步，接着改就照改完的样子"),
            again("还要改（一条回答只改一个文件）", "柚子交一批改动：改字、表格、批注、修订、照模板填、图片、更新目录页码，或新建"),
            check("Word 里开着、受保护、开发版不能直接改？", "是", &["放进确认卡片（第几步、每一段改前改后），标上为什么", "你勾选（只能取消最后一步的）、点「写入文件」", "还开着 → 先关；文件被改过 → 不写", "从原文件照勾的重做、留一份原来的、写入"], "卡片上「已写入」和「撤销」（30 天内）", "否"),
            check("回答结束时文件被改过？", "是", &["不写，卡片上写原因"], "", "没有"),
            s("留一份原来的，写入文件（新建的存进桌面或那个文件夹，同名加序号）"),
            s("卡片上「已写入」和「撤销」（30 天内）"),
            check("点「撤销」时文件又被改过？", "是", &["问你「改过 · 照样撤销」：照样撤就先留一份现在的"], "回到这条回答之前（新建的移到废纸篓）", "没有"),
            s("回到这条回答之前（新建的移到废纸篓）"),
        ],
        keys: &[],
    },
    Skill {
        key: TEXT,
        group: Group::Text,
        name: "general-text-toolkit",
        tool: "txt_read",
        flow: &[
            s("这个问题带的 Markdown / 文本、知识库里的（.md、.txt 能改）"),
            s("先看信息、目录，按行号、章节读或按字找（读的是原文件现在的样子）"),
            check("要改？", "否", &["回答标出处"], "", "是"),
            s("柚子交一批改动：每处原文怎么换成新的"),
            check("有一处不行？", "是", &["整批不做，原因交给柚子"], "柚子交一批改动：每处原文怎么换成新的", "没有"),
            s("改好这一步（编码、换行照原样），接着改就照改完的样子"),
            again("还要改（一条回答只改一个文件）", "柚子交一批改动：每处原文怎么换成新的"),
            check("在受保护的地方、开发版不能直接改？", "是", &["放进确认卡片（每处改前改后），标上为什么", "你勾选（只能取消最后一步的）、点「写入文件」", "文件被改过 → 不写", "从原文件照勾的重做、留一份原来的、写入"], "卡片上「已写入」和「撤销」（30 天内）", "否"),
            check("回答结束时文件被改过？", "是", &["不写，卡片上写原因"], "", "没有"),
            s("留一份原来的，写入文件"),
            s("卡片上「已写入」和「撤销」（30 天内）"),
            check("点「撤销」时文件又被改过？", "是", &["问你「改过 · 照样撤销」：照样撤就先留一份现在的"], "回到这条回答之前", "没有"),
            s("回到这条回答之前"),
        ],
        keys: &[],
    },
    Skill {
        key: EXCEL,
        group: Group::Office,
        name: "general-excel-toolkit",
        tool: "excel_read",
        flow: &[
            s("这个问题带的表格、知识库里的表格（.xlsx、.xlsm、.csv、.tsv 能改）"),
            s("先看结构、按行号读或按字找（读的是原文件现在的样子）"),
            check("要改或新建？", "否", &["回答标出处"], "", "是"),
            check("装着的 engine 能改？", "否", &["只读，手册里说要新的 engine"], "", "能"),
            s("柚子交一批改动：改格子、增删行列、格式、表、图表、图片、表格对象"),
            check("有一处被拒绝？", "是", &["整批不做，原因交给柚子"], "柚子交一批改动：改格子、增删行列、格式、表、图表、图片、表格对象", "没有"),
            check("新建、写了文件夹？", "是", &["没允许过的问你（允许了记住；不允许或没人能问 → 桌面）"], "改好这一步，接着改就照改完的样子", "否"),
            s("改好这一步，接着改就照改完的样子"),
            again("还要改（一条回答只改一个文件）", "柚子交一批改动：改格子、增删行列、格式、表、图表、图片、表格对象"),
            check("Excel 里开着、受保护、开发版不能直接改？", "是", &["放进确认卡片（第几步、每一处改动），标上为什么", "你勾选（只能取消最后一步的）、点「写入文件」", "还开着 → 先关；文件被改过 → 不写", "从原文件照勾的重做、留一份原来的、写入"], "卡片上「已写入」和「撤销」（30 天内）", "否"),
            check("回答结束时文件被改过？", "是", &["不写，卡片上写原因"], "", "没有"),
            s("留一份原来的，写入文件（新建的存进桌面或那个文件夹，同名加序号）"),
            s("卡片上「已写入」和「撤销」（30 天内）"),
            check("点「撤销」时文件又被改过？", "是", &["问你「改过 · 照样撤销」：照样撤就先留一份现在的"], "回到这条回答之前（新建的移到废纸篓）", "没有"),
            s("回到这条回答之前（新建的移到废纸篓）"),
        ],
        keys: &[],
    },
    Skill {
        key: SEEKER,
        group: Group::Career,
        name: "seeker-toolkit",
        tool: seeker::TOOL,
        flow: &[
            s("问到求职资料"),
            check("Seeker / Rater 隐藏了，或云端模型没被允许？", "是", &["不读，告诉柚子为什么"], "", "否"),
            s("挑一种查法：素材、草稿、导出、题库、练习、面试、cv/ 的文件、一份简历的正文"),
            s("只读启用的，按剩下的篇幅截短"),
            again("不够就换一种查法（一条回答最多查 12 轮）", "挑一种查法：素材、草稿、导出、题库、练习、面试、cv/ 的文件、一份简历的正文"),
            s("回答"),
        ],
        keys: &[],
    },
    Skill {
        key: QBANK_RESUME,
        group: Group::Career,
        name: "rater-qbank-resume",
        tool: qbank::TOOL,
        flow: &[
            s("柚子写出经历、题目里的字或卡片编号"),
            REWRITE_PENDING,
            POLISH_BANK,
            s("找经历：没说就用简历草稿里的（找不到 → 问你）"),
            s("读这些经历、经历档案和已有的简历题"),
            s("Rater 的模型照「简历题」工作流出题（一次调用）"),
            QBANK_END[0], QBANK_END[1], QBANK_END[2], QBANK_END[3], QBANK_END[4],
        ],
        keys: &[],
    },
    Skill {
        key: QBANK_GENERAL,
        group: Group::Career,
        name: "rater-qbank-general",
        tool: qbank::TOOL,
        flow: &[
            s("柚子写出题目里的字或卡片编号"),
            REWRITE_PENDING,
            POLISH_BANK,
            s("读基本信息、已确认事实、经历一览和已有的通用题"),
            s("Rater 的模型照「通用题」工作流出题（一次调用）"),
            QBANK_END[0], QBANK_END[1], QBANK_END[2], QBANK_END[3], QBANK_END[4],
        ],
        keys: &[],
    },
    Skill {
        key: QBANK_JOB,
        group: Group::Career,
        name: "rater-qbank-job",
        tool: qbank::TOOL,
        flow: &[
            s("柚子写出岗位、题目里的字或卡片编号"),
            REWRITE_PENDING,
            POLISH_BANK,
            check("投石问路里对不上一个岗位？", "是", &["没说、没找到或有几个 → 问你"], "", "对上了"),
            s("读 JD、knowledge/ 里这家公司的资料、已有的简历题和通用题"),
            s("Rater 的模型照「突击题」工作流出题，也改写已有的题（记着改自哪道）"),
            QBANK_END[0], QBANK_END[1], QBANK_END[2], QBANK_END[3], QBANK_END[4],
        ],
        keys: &[],
    },
];

/// What a question has for the context-bound skills: files to read, a 知识库 to search.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Ctx {
    pub files: bool,
    pub kb: bool,
    /// Markdown / text to read or change: the question carries one, or there is a 知识库 (文本工具箱, the engine's txt_*).
    pub text: bool,
    /// A PDF to read: the question carries one, or there is a 知识库 (PDF 工具箱).
    pub pdf: bool,
    /// A table to read or change: the question carries one, or there is a 知识库 (Excel 工具箱's tools but
    /// excel_create).
    pub tables: bool,
    /// A Word document to read or change: the question carries one, or there is a 知识库 (Word 工具箱's tools but
    /// word_create).
    pub docs: bool,
    pub slides: bool,
}

pub fn skill(key: &str) -> Option<&'static Skill> {
    SKILLS.iter().find(|s| s.key == key)
}

/// A skill of a shared tool: its parameter and value (书单检索: kind book; the 简历题 SKILL: category resume).
pub fn selected(key: &str) -> Option<(&'static str, &'static str)> {
    match key {
        BOOKS => Some(("kind", "book")),
        FILMS => Some(("kind", "film")),
        k => qbank::value_of(k).map(|v| (qbank::SELECTOR, v)),
    }
}

#[cfg(test)]
pub fn is_tool(name: &str) -> bool {
    SKILLS.iter().any(|s| s.tool == name) || enginekit::is_tool(name)
}

// ---------- which file a call names ----------

/// What a call's `file` names among the files it may use (读文件's, the toolboxes', the engine's, the 知识库's).
#[derive(Debug, PartialEq)]
pub enum Picked<'a, T> {
    One(&'a T),
    /// Nothing said and more than one to choose from (or none).
    Unsaid,
    Nothing,
    Many(Vec<&'a T>),
}

/// The one file `want` names: one it is (`is`: its id or full path), else one whose file name it is, else the one whose
/// name (`shown`) holds it, else the one whose name it holds (a path written out); an extension only whole (「报告.ppt」
/// isn't 「报告.pptx」). Several alike: `Many`, never a guess.
/// Nothing said: the only one.
pub fn pick_file<'a, T>(all: &'a [T], want: &str, is: impl Fn(&T, &str) -> bool, shown: impl Fn(&T) -> &str) -> Picked<'a, T> {
    let want = want.trim();
    if want.is_empty() {
        return if all.len() == 1 { Picked::One(&all[0]) } else { Picked::Unsaid };
    }
    let base = |t: &T| shown(t).rsplit('/').next().unwrap_or("").to_string();
    let holds = |all: &str, part: &str| !part.is_empty() && all.match_indices(part).any(|(i, _)| !part.contains('.') || !all[i + part.len()..].starts_with(|c: char| c.is_ascii_alphanumeric()));
    let tiers: [&dyn Fn(&T) -> bool; 4] = [&|t| is(t, want), &|t| base(t) == want, &|t| holds(shown(t), want), &|t| holds(want, shown(t))];
    for tier in tiers {
        let found: Vec<&T> = all.iter().filter(|t| tier(t)).collect();
        match found.len() {
            0 => continue,
            1 => return Picked::One(found[0]),
            _ => return Picked::Many(found),
        }
    }
    Picked::Nothing
}

// ---------- switches ----------

/// A 技能's switch as saved (before 2.2.2 there was one per skill, with an 「自动用」 beside it: that one is ignored).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Switch {
    enabled: bool,
}

fn switches(conn: &Connection) -> HashMap<String, Switch> {
    pref_get::<HashMap<String, Switch>>(conn, PREF).ok().flatten().unwrap_or_default()
}

/// The skills with a SKILL.md that are part of this 技能.
pub fn of_group(g: Group) -> impl Iterator<Item = &'static Skill> {
    SKILLS.iter().filter(move |s| s.group == g)
}

/// Is this 技能 on: as I set it; before 2.2.2 its skills had a switch each (on while any of them was); on by default.
pub fn on(conn: &Connection, g: Group) -> bool {
    let all = switches(conn);
    if let Some(s) = all.get(g.key()) {
        return s.enabled;
    }
    let mut old = of_group(g).map(|s| all.get(s.key).is_none_or(|x| x.enabled)).peekable();
    old.peek().is_none() || old.any(|on| on)
}

pub fn set_on(conn: &Connection, key: &str, enabled: bool) -> Result<(), String> {
    let g = Group::of_key(key).ok_or("没有这个技能")?;
    let mut all = switches(conn);
    all.insert(g.key().into(), Switch { enabled });
    pref_set(conn, PREF, &all)
}

/// What says whether a skill is ready: the run's mode and its keys (tests make their own).
#[derive(Clone, Copy)]
pub struct Env<'a> {
    pub mode: super::Mode,
    pub keys: &'a super::cloud::KeyStore,
}

impl super::Youzi {
    pub fn env(&self) -> Env<'_> {
        Env { mode: self.mode, keys: &self.keys }
    }
}

/// Its required keys are there (mock mode needs none).
fn ready(p: Env, s: &Skill) -> bool {
    p.mode == super::Mode::Mock || s.keys.iter().filter(|k| k.required).all(|k| p.keys.has(k.account))
}

/// Every skill of this 技能 has its keys.
pub fn group_ready(p: Env, g: Group) -> bool {
    of_group(g).all(|s| ready(p, s))
}

/// The skills a reply gets: on and ready; 读文件, 查知识库, 文本工具箱 and PDF 工具箱 only where `ctx` has something for them.
pub fn offered(conn: &Connection, p: Env, ctx: Ctx) -> Vec<&'static Skill> {
    SKILLS
        .iter()
        .filter(|s| (s.key != FILES || ctx.files) && (s.key != KB || ctx.kb) && (s.key != TEXT || ctx.text) && (s.key != PDF || ctx.pdf))
        .filter(|s| ready(p, s) && on(conn, s.group))
        .collect()
}

// ---------- tools and instructions ----------

/// These skills' tools (their entries in tools/mod.rs `SPECS`).
#[cfg(test)]
pub fn tools(skills: &[&'static Skill]) -> Vec<Value> {
    let mut out = super::tools::defined(&super::data::Access::default(), skills, |s| !s.skills.is_empty());
    // the installed engine's tools that go with these skills (enginekit.rs; chat.rs drops the paid ones it can't pay for)
    let keys: Vec<&str> = skills.iter().map(|sk| sk.key).chain([SLIDES, MEDIA]).collect();
    out.extend(enginekit::definitions(&keys));
    out
}

/// The tool of these skills (one tool: the 书单 / 影单检索 pair, the three 题库 SKILLs, or one skill's own), with what
/// this reply has of them. None: none of them, or the PDF 工具箱, Excel 工具箱, Word 工具箱, 文本工具箱 and 联网搜索,
/// whose tools are all the engine's.
pub fn definition(have: &[&Skill]) -> Option<Value> {
    let keys: Vec<&str> = have.iter().map(|sk| sk.key).collect();
    let first = *keys.first()?;
    match first {
        BOOKS | FILMS => Some(works_tool(keys.contains(&BOOKS), keys.contains(&FILMS))),
        QBANK_RESUME | QBANK_GENERAL | QBANK_JOB => Some(qbank::tool(&keys)),
        FILES => Some(files::tool()),
        SEEKER => Some(seeker::tool()),
        KB => Some(super::knowledge::tool()),
        _ => None,
    }
}

/// 书单 / 影单检索's tool: `kind` lists the ones switched on.
fn works_tool(books: bool, films: bool) -> Value {
    let s = |d: &str| json!({ "type": "string", "description": d });
    let mut kinds = vec![];
    let mut lines = vec![];
    if books {
        kinds.push("book");
        lines.push("- book：书的作者、国家、类型、出版年，来自 Wikidata、Open Library");
    }
    if films {
        kinds.push("film");
        lines.push("- film：电影、剧集、动漫的导演、国家、类型、年份，来自 Wikidata、TMDb、Jikan");
    }
    let mut props = json!({ "kind": { "type": "string", "enum": kinds }, "titles": { "type": "array", "items": { "type": "string" }, "description": "中文名或原名，最多 5 个" } });
    if books {
        props["author"] = s("book：知道作者就写，帮着分辨同名的");
    }
    if films {
        props["director"] = s("film：知道导演就写");
    }
    json!({ "type": "function", "function": { "name": WORKS_TOOL, "description": format!("按名称查书或影视的信息，一次可以查几个\n补信息、核对推荐的书和片子时用\n{}", lines.join("\n")), "parameters": { "type": "object", "properties": props, "required": ["kind", "titles"] } } })
}

/// The part of the system message about skills (empty when none is offered), from the built-in texts (tests; a reply
/// uses `instructions_in`). The engine's tools are named as far as the list read has them (enginekit.rs).
#[cfg(test)]
pub fn instructions(skills: &[&Skill]) -> String {
    let cat = enginekit::known();
    let has = |name: &str| cat.has(name);
    [instructions_with(skills, &has, &|k| md::default(k).to_string()), file_rules(&has, false)].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n")
}

/// Use the saved bodies and only the tools offered for this reply.
pub fn instructions_in(conn: &Connection, skills: &[&Skill], offered: &[&str]) -> String {
    instructions_with(skills, &|name| offered.contains(&name), &|k| super::prompts::part(conn, &md::key(k)))
}

/// `head` and the tools this reply has under it, a line each (`tools`: name, what it's for); none of them, nothing.
fn tool_lines(head: &str, tools: &[(&str, &str)], has: &dyn Fn(&str) -> bool) -> Vec<String> {
    let lines: Vec<String> = tools.iter().filter(|(n, _)| has(n)).map(|(n, t)| format!("  - {n} {t}")).collect();
    if lines.is_empty() { lines } else { [vec![format!("- {head}")], lines].concat() }
}

/// An engine's write tools this reply has: the ones that change a file, the ones that make a new one.
fn write_tools<'a>(cat: &'a enginekit::Catalog, engine: &str, has: &dyn Fn(&str) -> bool) -> (Vec<&'a str>, Vec<&'a str>) {
    cat.tools.iter().filter(|(group, spec)| group == engine && cat.lands(&spec.name) && has(&spec.name)).map(|(_, spec)| spec.name.as_str()).partition(|n| !cat.makes_new(n))
}

/// Which tools change `what` and which make a new one (how they write: `file_rules`).
fn write_lines(what: &str, (changes, makes): &(Vec<&str>, Vec<&str>)) -> Vec<String> {
    let mut lines = vec![];
    if !changes.is_empty() {
        lines.push(format!("- 改{what}用 {}", changes.join("、")));
    }
    if !makes.is_empty() {
        lines.push(format!("- 出新的{what}用 {}", makes.join("、")));
        if !changes.is_empty() {
            lines.push("  - 新建后接着改时，file 写新文件名".into());
        }
    }
    if lines.is_empty() {
        lines.push("- 这次只能读，改不了".into());
    }
    lines
}

/// PDF 工具箱's lines: only the tools this reply has (`has`); no reading tool, no line.
fn pdf_line(cat: &enginekit::Catalog, has: &dyn Fn(&str) -> bool) -> Vec<String> {
    let mut lines = tool_lines(
        "能用的",
        &[
            ("pdf_read", "按页读，扫描页在本机识别"),
            ("pdf_find", "按字找，繁简、跨行都找得到"),
            ("pdf_outline", "看目录"),
            ("pdf_info", "看页数和信息"),
            ("pdf_render", "看某一页的样子，只有云端模型能看"),
        ],
        has,
    );
    if lines.is_empty() {
        return lines;
    }
    lines.push("- 页码一律是原文件的物理页码，第 1 页是文件的第一页，不是印在页上的页码".into());
    lines.push("- 按结果里给的编号标出处".into());
    lines.push("- 公式、复杂排版要逐字准时，先用本机读到的内容核对".into());
    if has("pdf_mathpix") {
        lines.push("- 仍读不准时可以用 pdf_mathpix".into());
        if has("pdf_mathpix_quote") {
            lines.push("  - 先用 pdf_mathpix_quote 看价钱和要不要先问 Elen".into());
        }
        lines.push("  - Elen 没同意就不上传".into());
    }
    lines.push("- 仍看不清的地方写明页码和哪里拿不准".into());
    let writes = write_tools(cat, "pdf", has);
    if !writes.0.is_empty() || !writes.1.is_empty() {
        lines.extend(write_lines(" PDF ", &writes));
    }
    lines
}

/// 文本工具箱's lines: what this reply has of it (`has`).
fn text_line(cat: &enginekit::Catalog, has: &dyn Fn(&str) -> bool) -> Vec<String> {
    let mut lines = tool_lines("能用的", &[("txt_info", "看编码和信息"), ("txt_outline", "看目录"), ("txt_read", "按行号或章节读"), ("txt_find", "按字找")], has);
    let writes = write_tools(cat, "txt", has);
    if lines.is_empty() && writes.0.is_empty() {
        return vec![];
    }
    lines.push("- 行号一律是文件里的物理行号".into());
    lines.extend(write_lines("文字文件", &writes));
    if !writes.0.is_empty() {
        lines.push("  - 每处写原文 old 和新的 new，old 照读出的原样抄".into());
    }
    lines
}

/// Excel 工具箱's lines: what this reply has of it (`has`).
fn excel_line(cat: &enginekit::Catalog, has: &dyn Fn(&str) -> bool) -> Vec<String> {
    let writes = write_tools(cat, "excel", has);
    if !has("excel_read") && writes.0.is_empty() && writes.1.iter().all(|n| *n == "excel_create") {
        // no table this time: only a new workbook
        return if has("excel_create") { vec!["- 这次没有表格可读，只能用 excel_create 新建".into()] } else { vec![] };
    }
    let mut lines = tool_lines("能用的", &[("excel_outline", "看结构"), ("excel_read", "按行号读"), ("excel_find", "按字找"), ("excel_calc", "算公式的新结果"), ("excel_pages", "看打印的样子，给页图")], has);
    lines.push("- 行号、列字母一律是文件里的物理位置".into());
    lines.extend(write_lines("表格", &writes));
    lines
}

/// Word 工具箱's lines: what this reply has of it (`has`).
fn word_line(cat: &enginekit::Catalog, has: &dyn Fn(&str) -> bool) -> Vec<String> {
    let writes = write_tools(cat, "word", has);
    if !has("word_read") && writes.0.is_empty() && writes.1.iter().all(|n| *n == "word_create") {
        // no document this time: only a new one
        return if has("word_create") { vec!["- 这次没有 Word 可读，只能用 word_create 新建".into()] } else { vec![] };
    }
    let mut lines = tool_lines("能用的", &[("word_outline", "看结构"), ("word_read", "按段落编号读"), ("word_find", "按字找"), ("word_pages", "看排出来的样子，给页图")], has);
    lines.push("- 段落编号一律是文件里的物理位置".into());
    lines.extend(write_lines(" Word ", &writes));
    if !writes.0.is_empty() || !writes.1.is_empty() {
        lines.push(format!("- 修订、批注署名「{}」", enginekit::AUTHOR));
    }
    lines
}

/// What this reply has for decks (`has`): a part of its own, no skill's.
fn slides_lines(cat: &enginekit::Catalog, has: &dyn Fn(&str) -> bool) -> Vec<String> {
    let mut lines = tool_lines("能用的", &[("ppt_read", "按页读"), ("ppt_find", "按字找"), ("ppt_template_info", "看模板的版式和占位符"), ("ppt_pages", "看页图")], has);
    let writes = write_tools(cat, "ppt", has);
    if lines.is_empty() && writes.0.is_empty() && writes.1.is_empty() {
        return lines;
    }
    lines.extend(write_lines(" PPT ", &writes));
    if has("ppt_create") {
        if has("ppt_template_info") {
            lines.push("  - 新建前先用 ppt_template_info 看版式".into());
        }
        lines.push("  - 没指定模板就省略 template".into());
    }
    lines.extend(tool_lines("编辑分工", &[("ppt_edit", "改文字、备注和页序"), ("ppt_chart", "改图表"), ("ppt_object", "改元素")], has));
    if has("ppt_pages") && !writes.0.is_empty() {
        lines.push("- 改完用 ppt_pages 看内容能不能装下".into());
    }
    lines
}

/// What this reply has for the pictures and the recordings attached (`has`): a part each, no skill's of their own.
fn media_lines(cat: &enginekit::Catalog, has: &dyn Fn(&str) -> bool) -> Vec<(&'static str, Vec<String>)> {
    let part = |engine: &str, tools: &[(&str, &str)]| {
        let mut lines = tool_lines("能用的", tools, has);
        let (_, makes) = write_tools(cat, engine, has);
        if !lines.is_empty() && !makes.is_empty() {
            lines.push(format!("- 出新文件用 {}，原件不动", makes.join("、")));
        }
        if engine == "audio" && has(enginekit::CLOUD_TRANSCRIPTION) {
            lines.push(format!("- {} 只在 Elen 要分清谁说的，或本机转得不准、Elen 要重转时用", enginekit::CLOUD_TRANSCRIPTION));
            lines.push("  - 花钱前程序会先问 Elen，不用另问".into());
        }
        lines
    };
    [
        ("图片（image_*）", part("image", &[("image_ocr", "在本机取图里的字"), ("image_find", "在图里找字"), ("image_crop", "放大看局部"), ("image_info", "看尺寸、拍摄信息和 AI 生成标识")])),
        (
            "录音、视频和字幕（audio_*）",
            part("audio", &[("audio_info", "看时长和有没有转好的逐字稿"), ("audio_transcribe", "在本机转成逐字稿，不花钱，长的分几次，照结果说的接着调"), (enginekit::CLOUD_TRANSCRIPTION, "送到云端转，要花钱"), ("audio_read", "读逐字稿"), ("audio_find", "在逐字稿里找")]),
        ),
    ]
    .into_iter()
    .filter(|(_, lines)| !lines.is_empty())
    .collect()
}

/// The 题库 skills' shared part: what `category` picks, where the questions go.
fn qbank_lines(skills: &[&Skill]) -> Option<(String, Vec<String>)> {
    let kinds: Vec<String> = skills.iter().filter_map(|sk| qbank::value_of(sk.key).and_then(|v| qbank::category(v).map(|c| format!("category={v} {c}")))).collect();
    (!kinds.is_empty()).then(|| {
        let lines = ["- 出的题进确认卡片，确认后才写进 Rater 题库", "- 要出题就调用工具，不在回答里自己写一整套题代替", "- 重写卡片里还没确认的答案仍用 pomelo_qbank", "  - category 照原题写，取值见上面题库分类", "  - replace 写卡片编号，request 写要改什么"];
        (format!("题库（{}：{}）", qbank::TOOL, kinds.join("、")), lines.map(String::from).to_vec())
    })
}

/// `instructions` with the engine tools this reply has (`has`: by name) and the body of each (`how`: by key).
/// Each skill a part: its name and tool, when to use it, how (its body), then what the program adds (a toolbox: its lines
/// above). What every toolbox shares is said once: `file` here, how a change is written in `file_rules`.
pub fn instructions_with(skills: &[&Skill], has: &dyn Fn(&str) -> bool, how: &dyn Fn(&str) -> String) -> String {
    // PDFs are the PDF 工具箱's only while it can read one (files.rs `run`, knowledge.rs)
    let pdf = has("pdf_read");
    let cat = enginekit::known();
    let mut parts: Vec<String> = vec![];
    let mut toolboxes = false;
    for sk in skills {
        let toolbox = match sk.key {
            PDF => Some(("pdf_*", pdf_line(&cat, has))),
            EXCEL => Some(("excel_*", excel_line(&cat, has))),
            WORD => Some(("word_*", word_line(&cat, has))),
            TEXT => Some(("txt_*", text_line(&cat, has))),
            _ => None,
        };
        if toolbox.as_ref().is_some_and(|(_, lines)| lines.is_empty()) || (sk.key == WEB && !has(web::TOOL)) {
            continue;
        }
        // (one line: only a new file to make, no `file` to name)
        toolboxes |= toolbox.as_ref().is_some_and(|(_, lines)| lines.len() > 1);
        let (tool, mut can) = toolbox.map_or_else(|| (selected(sk.key).map_or_else(|| sk.tool.to_string(), |(k, v)| format!("{}，{k}={v}", sk.tool)), vec![]), |(t, lines)| (t.to_string(), lines));
        if !pdf && matches!(sk.key, FILES | KB) {
            can.push(format!("- PDF 也用 {tool} 读，读不到就说明原因"));
        }
        if pdf && sk.key == FILES {
            can.push("- PDF 不用它，用 pdf_read 按页读".into());
        }
        if pdf && sk.key == KB {
            can.push("- 知识库里的 PDF 用 pdf_read 按页读".into());
        }
        let body = how(sk.key);
        let body = body.lines().map(str::trim_end).filter(|l| !l.is_empty()).map(String::from);
        parts.push(format!("## {}（{tool}）\n{}\n{}", sk.name, md::description(sk.key), body.chain(can).collect::<Vec<_>>().join("\n")));
    }
    let slides = slides_lines(&cat, has);
    if !slides.is_empty() {
        // (only a new deck to make: no `file` to name)
        toolboxes |= has("ppt_read");
        parts.push(format!("## PPT（ppt_*）\n{}", slides.join("\n")));
    }
    for (name, lines) in media_lines(&cat, has) {
        toolboxes = true;
        parts.push(format!("## {name}\n{}", lines.join("\n")));
    }
    if let Some((name, lines)) = qbank_lines(skills) {
        parts.push(format!("## {name}\n{}", lines.join("\n")));
    }
    if parts.is_empty() {
        return String::new();
    }
    let mut head = String::from("【技能】查到的结果带编号 [n]，回答里用到时标出来，查不到的不编");
    if toolboxes {
        head.push_str("\n- 文件工具的 file 写附件的文件名");
        if skills.iter().any(|sk| sk.key == KB) {
            head.push_str(&format!("，知识库里的写 {KB_TOOL} 的 view=files 列出的路径"));
        }
    }
    format!("{head}\n\n{}", parts.join("\n\n"))
}

/// How files are changed and made, for every tool that writes one (each engine's and my skills'): said once, and only
/// when this reply has such a tool (drafts.rs does it, fileundo.rs decides what waits for a click).
pub fn file_rules(has: &dyn Fn(&str) -> bool, scheduled: bool) -> String {
    let cat = enginekit::known();
    let names: Vec<&str> = cat.tools.iter().map(|(_, spec)| spec.name.as_str()).filter(|n| cat.lands(n) && has(n)).collect();
    if names.is_empty() {
        return String::new();
    }
    let changes = names.iter().any(|n| !cat.makes_new(n));
    let mut lines = vec!["【改文件】上面改文件、出新文件的工具都照这些做".to_string()];
    lines.push("- 要改、要存就调用工具，只在回答里写出来不算".into());
    lines.push("- 直接做，这条回答结束时写进文件，支持一键撤销".into());
    if changes {
        lines.push("- 有的改动先放进确认卡片，点了才写，工具结果会说".into());
        lines.push("  - 文件正开着、太大、在受保护的地方时会这样".into());
        let asks: Vec<&str> = names.iter().copied().filter(|n| cat.always_asks(n)).collect();
        if !asks.is_empty() {
            lines.push(format!("  - {} 每次都这样", asks.join("、")));
        }
        lines.push("  - 这时说明为什么需要确认，不说已经改好".into());
        lines.push("- 同一个工具能一起改的地方，一次交齐\n- 一次调用里有一处没做成，这次调用里的改动都不做\n  - 照原因改好，把这次的整批再交一次\n  - 前面几次已经做成的还在，不用再交".into());
    }
    lines.push(if changes { "- 一条回答只改一个文件，或只新建一个" } else { "- 一条回答只新建一个文件" }.into());
    if names.iter().any(|n| cat.get(n).is_some_and(|(_, spec)| !spec.params["properties"]["check_only"].is_null())) {
        lines.push("- check_only 只预览，不写进文件".into());
    }
    if names.iter().any(|n| cat.makes_new(n)) {
        lines.push(if scheduled { "- 定时任务只存到桌面，不写 folder" } else { "- 新文件默认存到桌面，对话里明确指定了文件夹才写 folder" }.into());
        lines.push("  - 保存位置和文件名以工具返回的结果为准".into());
    }
    lines.join("\n")
}

// ---------- running a call ----------

fn mock(app: &AppHandle) -> bool {
    app.state::<AppState>().youzi.mode == super::Mode::Mock
}

fn key_of(app: &AppHandle, account: &str) -> Option<String> {
    app.state::<AppState>().youzi.keys.read(account).ok()
}

pub fn contact(conn: &Connection) -> Option<String> {
    pref_get::<String>(conn, CONTACT).ok().flatten().filter(|c| !c.is_empty())
}

/// An email or a web address (empty clears it).
pub fn set_contact(conn: &Connection, value: &str) -> Result<(), String> {
    let v = value.trim();
    if !v.is_empty() && (v.len() > 200 || !(v.contains('@') || v.starts_with("https://") || v.starts_with("http://")) || v.chars().any(|c| c.is_whitespace() || c.is_control())) {
        return Err("填一个邮箱或网址".into());
    }
    pref_set(conn, CONTACT, &v)
}

fn reach(app: &AppHandle) -> works::Reach {
    let st = app.state::<AppState>();
    works::Reach { tmdb: key_of(app, works::TMDB_ACCOUNT), contact: st.youzi.with_db(|c| Ok(contact(c))).ok().flatten() }
}

fn answer(label: String, state: &'static str, text: String) -> Answer {
    Answer { module: Some(data::WEB.into()), label, state, text, records: vec![] }
}

/// One work as the model reads it.
pub fn work_line(which: Which, w: &Work) -> String {
    let who = if which == Which::Books { "作者" } else { "导演" };
    let name = if which == Which::Books { format!("《{}》", w.title) } else { w.title.clone() };
    let bits: Vec<String> = [
        w.original.as_ref().map(|o| format!("原名 {o}")),
        w.creator.as_ref().map(|c| format!("{who} {c}")),
        w.country.as_ref().map(|c| format!("国家 {c}")),
        w.kind.as_ref().map(|k| format!("类型 {k}")),
        w.year.as_ref().map(|y| format!("{y} 年")),
    ]
    .into_iter()
    .flatten()
    .collect();
    format!("{name}：{}。核对：{}", bits.join("；"), w.note)
}

/// Runs 书单 / 影单检索's call (the model asked for it): numbered sources, text for the model.
pub async fn run(app: &AppHandle, sources: &mut Sources, tool: &str, arguments: &str, budget: i64) -> Answer {
    run_with(mock(app), reach(app), sources, tool, arguments, budget).await
}

/// `run` with the mode given (tests use the mock).
pub async fn run_with(mock: bool, reach: works::Reach, sources: &mut Sources, tool: &str, arguments: &str, budget: i64) -> Answer {
    let args: Value = serde_json::from_str(arguments).unwrap_or(Value::Null);
    if super::tools::current(tool) != WORKS_TOOL {
        return answer("技能 · 没有这个技能".into(), "failed", "没有这个技能。".into());
    }
    let which = match args["kind"].as_str().map(str::trim) {
        Some("book") => Which::Books,
        Some("film") => Which::Films,
        _ => return answer("书单 · 影单检索 · 没说查什么".into(), "failed", "没查：kind 写 book 或 film。".into()),
    };
    let titles: Vec<String> = match &args["titles"] {
        Value::Array(v) => v.iter().filter_map(Value::as_str).map(String::from).collect(),
        Value::String(s) => vec![s.clone()],
        _ => args["title"].as_str().map(|s| vec![s.to_string()]).unwrap_or_default(),
    };
    let titles: Vec<String> = titles.into_iter().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).take(TITLES).collect();
    if titles.is_empty() {
        return answer(format!("{} · 没有名称", if which == Which::Books { "书单检索" } else { "影单检索" }), "failed", "没查：titles 不能为空。".into());
    }
    let hint = args[if which == Which::Books { "author" } else { "director" }].as_str().map(String::from);
    // side by side (Wikidata's pacing still holds its own requests apart)
    let tasks: Vec<_> = titles
        .iter()
        .map(|t| {
            let (t, hint, reach) = (t.clone(), hint.clone(), reach.clone());
            tauri::async_runtime::spawn(async move { works::find(which, &t, hint.as_deref(), reach, mock).await })
        })
        .collect();
    let mut found = vec![];
    for (t, task) in titles.iter().zip(tasks) {
        found.push((t.clone(), task.await.unwrap_or_else(|_| Err("查的时候出错了".into()))));
    }
    works_results(which, &found, sources, budget)
}

/// web_tavily in mock mode (dev builds, tests): web.rs `mock`'s pages, at one basic search's price; never Tavily.
pub fn mock_web(args: &Value, sources: &mut Sources, budget: i64) -> Answer {
    match web::mock(args["query"].as_str().unwrap_or("")) {
        Ok(data) => tavily_results(&data, web::MOCK_USD, sources, budget),
        Err(e) => enginekit::failed(web::TOOL, &engine_core::call::ToolError::new("network", e, "", true)),
    }
}

/// web_tavily's result (the engine's `data`; mock mode's: web.rs `mock`) as the model gets it: each page a numbered web
/// source; `usd`: what the call spent (its own service and the others it fell back to).
pub fn tavily_results(data: &Value, usd: f64, sources: &mut Sources, budget: i64) -> Answer {
    let q = data["query"].as_str().unwrap_or("").trim();
    let mut a = web_results(q, &web::pages(data), sources, budget);
    if usd > 0.0 {
        a.label = format!("{} · ${usd:.3}", a.label);
    }
    a
}

/// What the model gets for web pages, while they fit `budget`.
pub fn web_results(q: &str, pages: &[web::Page], sources: &mut Sources, budget: i64) -> Answer {
    let budget = budget.min(data::MAX_RESULT);
    let mut lines = vec![if pages.is_empty() { format!("网上没搜到和「{q}」有关的。") } else { format!("网上搜「{q}」找到的（按相关程度排）：") }];
    let mut used = super::context::estimate(&lines[0]);
    for p in pages {
        let site = web::site(&p.url);
        let text = clip(&p.content, 300);
        let n = sources.peek_web(&p.url);
        let line = format!("[{n}] {}（{site}）：{text}", clip(&p.title, 60));
        let cost = super::context::estimate(&line) + 1;
        if used + cost > budget {
            break;
        }
        used += cost;
        sources.web(&p.url, &p.title, &site, &text);
        lines.push(line);
    }
    answer(format!("联网搜索「{}」· {} 条", clip(q, 20), lines.len() - 1), "ok", lines.join("\n"))
}

fn works_results(which: Which, found: &[(String, Result<Option<Work>, String>)], sources: &mut Sources, budget: i64) -> Answer {
    let budget = budget.min(data::MAX_RESULT);
    let mut lines = vec![];
    let mut hits = 0;
    let mut used = 0;
    for (t, r) in found {
        let line = match r {
            Ok(Some(w)) => {
                let n = sources.web(&w.url, &if which == Which::Books { format!("《{}》", w.title) } else { w.title.clone() }, &w.site, &work_line(which, w));
                hits += 1;
                format!("[{n}] {}", work_line(which, w))
            }
            Ok(None) => format!("「{t}」：没查到（{}都没有这一{}）。不要编它的信息。", if which == Which::Books { "Wikidata、Open Library " } else { "Wikidata、TMDb、Jikan " }, if which == Which::Books { "本" } else { "部" }),
            Err(e) => format!("「{t}」：没查成（{e}）。"),
        };
        used += super::context::estimate(&line) + 1;
        if used > budget {
            break;
        }
        lines.push(line);
    }
    let first = clip(&found.first().map(|f| f.0.clone()).unwrap_or_default(), 12);
    let what = if which == Which::Books { "书单检索" } else { "影单检索" };
    let label = if found.len() > 1 { format!("{what}「{first}」等 {} {}", found.len(), if which == Which::Books { "本" } else { "部" }) } else { format!("{what}「{first}」") };
    answer(format!("{label} · 查到 {hits} 个"), if hits > 0 { "ok" } else { "failed" }, lines.join("\n"))
}

// ---------- elsewhere: 新书影 ----------

/// A book / film looked up for a proposal, when its skill is on; None = off or not found.
pub async fn work(app: &AppHandle, module: &str, title: &str, hint: Option<&str>) -> Option<Work> {
    let st = app.state::<AppState>();
    if !st.youzi.with_db(|c| Ok(on(c, Group::Works))).unwrap_or(false) {
        return None;
    }
    let which = if module == "books" { Which::Books } else { Which::Films };
    works::find(which, title, hint, reach(app), mock(app)).await.ok().flatten()
}

#[cfg(test)]
mod tests;
