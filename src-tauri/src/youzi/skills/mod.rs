//! 插件库 (v0.4 phase 6): skills 柚子 and Pomelo's other model features use.
//! - Built in (Rust): 书单检索 (books), 影单检索 (films), 联网搜索 (web). Each has 启用 and
//!   「柚子自己决定用」 (offered as a tool on every reply; off = only when a question asks for it with
//!   「/名称」 or the 联网 button), and its own keys (only in the keychain, KeyStore). Defaults: books /
//!   films on and automatic; web on, not automatic (it sends search words that may carry private
//!   content to Tavily). The switches live in youzi.db `preferences` (`skills`).
//! - A question that asks for skills (runs.skills, kept for its new versions): they are offered even
//!   when not automatic; 联网 searches the question before the model is asked (chat.rs).
//! - Results are numbered web sources (cite.rs) saved with the run; their 「查了」 entries go along with
//!   later questions (data::WEB is never private).
//! - Elsewhere (`work`): 补全 and 一句话填好 of a book / film, and a 新书影 柚子 proposes, take the
//!   creator / country / 类型 from the lookup when the skill is on.
//! - v0.4.5 阶段 9: 读文件 (files.rs: the question's own files — outline, read, find) and 查知识库 (the
//!   conversation's 知识库, knowledge.rs), on and automatic by default, offered only where there is
//!   something to read (`Ctx`); chat.rs runs them (they need the question). Writing files is not a tool:
//!   the user saves a reply as Word and confirms changes to a file (work.rs).
//! - v0.7 阶段 ④: 「Seeker 资料」 (seeker.rs) reads Seeker and Rater; on and automatic by default, not
//!   offered when both are hidden; chat.rs runs it with the answer's `Access` (cloud, hidden).
//! - v0.7 阶段 ⑤: the three 题库 SKILLs (qbank.rs; 简历题 / 通用题 / 突击题) propose questions for Rater:
//!   they write (a card), never for 定时任务; not offered when Rater is hidden.
//! - v0.8: Excel 工具箱 (v2.1.0: the engine's excel_*, its write tools proposing into the card: drafts.rs; reads only
//!   with a table or a 知识库, `Ctx::tables`). Word 工具箱 the same way (v2.1.0: the engine's word_*, `Ctx::docs`).
//!   定时任务 get 联网搜索 (no one to press 联网: on and with its Key is enough) and the file toolboxes (their cards wait
//!   in the conversation they wrote); not the 题库 SKILLs.
//! - Not a tool, ever: starting / stopping models, 芝麻开门, import / export, backups (act/).

pub mod files;
pub mod md;
pub mod mine;
pub mod enginekit;
pub mod qbank;
pub mod seeker;
pub mod toolbox;
pub mod web;
pub mod works;

use super::cite::Sources;
use super::data::{self, clip, Answer};
use super::store::{pref_get, pref_set};
use crate::AppState;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use tauri::{AppHandle, Manager, State};
use works::{Which, Work};

/// What goes before the results 联网 searched first (after the question).
pub const SEARCHED_FIRST: &str = "【用户要求联网：已经先搜了这个问题，结果如下，回答里用到时标出编号】";
pub const WEB_TOOL: &str = "pomelo_web_search";
pub const BOOKS: &str = "books";
pub const FILMS: &str = "films";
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
const PREF: &str = "skills";
/// The contact Wikidata / Open Library get (the user sets it in the 插件库).
const CONTACT: &str = "skills.contact";
/// Titles one call looks up.
const TITLES: usize = 5;

pub struct KeySpec {
    pub account: &'static str,
    pub label: &'static str,
    /// Without it the skill can't work (else it only checks less).
    pub required: bool,
}

/// One node of a skill's flow (the 插件库 draws it): what happens, in order, with the checks and the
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
    pub name: &'static str,
    pub tool: &'static str,
    /// Its flow (the 插件库 draws it as a chart).
    pub flow: &'static [Flow],
    /// What it can do (and what it sends where), one point each.
    pub features: &'static [&'static str],
    pub keys: &'static [KeySpec],
    pub auto: bool,
}

pub const SKILLS: &[Skill] = &[
    Skill {
        key: BOOKS,
        name: "general-book-lookup",
        tool: "pomelo_find_book",
        flow: &[
            s("书名（和作者）"),
            s("Wikidata 按书名找，作者对得上的优先"),
            check("Wikidata 没找到？", "是", &["Open Library 按书名找", "也没有就说查不到，不编"], "作者 · 国家 · 类型", "找到了"),
            s("Open Library 核对作者"),
            check("作者对不上？", "是", &["以 Wikidata 为准，注明不一样"], "作者 · 国家 · 类型", "对得上"),
            s("作者 · 国家 · 类型"),
        ],
        features: &["查书的作者、国家、类型，回答标出处", "书影面板的「补全」「一句话填好」", "柚子提议新书时补上作者、国家、类型", "发出去的只有书名（和作者）"],
        keys: &[],
        auto: true,
    },
    Skill {
        key: FILMS,
        name: "general-film-lookup",
        tool: "pomelo_find_film",
        flow: &[
            s("名称（和导演）"),
            s("Wikidata 按名称找，导演对得上的优先"),
            check("Wikidata 没找到？", "是", &["TMDb（填了 Token）或 Jikan 按名称找", "也没有就说查不到，不编"], "导演 · 国家 · 类型", "找到了"),
            check("电影、剧集，填了 TMDb Token？", "是", &["TMDb 核对导演"], "导演 · 国家 · 类型", "否"),
            check("是动漫？", "是", &["Jikan 核对"], "导演 · 国家 · 类型", "否"),
            s("不核对，只用 Wikidata"),
            s("导演 · 国家 · 类型"),
        ],
        features: &["查电影、剧集、动漫的导演、国家、类型，回答标出处", "书影面板的「补全」「一句话填好」，柚子提议新影视时补上", "没填 TMDb Token 时电影、剧集只用 Wikidata", "发出去的只有名称（和导演）"],
        keys: &[KeySpec { account: works::TMDB_ACCOUNT, label: "TMDb Read Access Token", required: false }],
        auto: true,
    },
    Skill {
        key: WEB,
        name: "general-web-search",
        tool: "pomelo_web_search",
        flow: &[
            s("问题"),
            check("用了斜杠命令或「联网」？", "是", &["先拿问题直接搜一次，结果和问题一起给柚子"], "柚子写搜索词", "否"),
            s("柚子写搜索词"),
            s("Tavily 搜索，读搜到的网页摘要"),
            again("不够就换个词再搜（一条回答最多查 4 轮）", "柚子写搜索词"),
            s("回答带来源"),
        ],
        features: &["上网查新的信息，回答带来源，点了用浏览器打开", "用斜杠命令时直接拿问题去搜（可能带上私人内容）", "搜到的存进对话，追问还用得上", "定时任务不用按「联网」，打开了、填了 Key 就能自己搜", "要填 Tavily API Key"],
        keys: &[KeySpec { account: web::ACCOUNT, label: "Tavily API Key", required: true }],
        auto: false,
    },
    Skill {
        key: FILES,
        name: "general-file-reader",
        tool: files::TOOL,
        flow: &[
            s("这个问题带的文件"),
            check("放得进这次的篇幅？", "是", &["全文随问题发给模型"], "回答标出处", "放不下"),
            s("先给目录和按问题挑出的段落"),
            s("柚子按段号读 / 按字找"),
            again("不够就再读（一条回答最多查 4 轮）", "柚子按段号读 / 按字找"),
            check("问到文档里的图？", "是", &["列出 Word、PowerPoint、PDF 里的图片", "云端模型看一张（PDF 看整页），本地模型看不了"], "回答标出处", "否"),
            s("回答标出处"),
        ],
        features: &["读附件：看目录、按段号读、按字找", "资料太长时先给目录和按问题挑出的段落，再读需要的部分", "云端模型能看 Word、PowerPoint 里的图片和 PDF 的整页，一个回答最多 8 张", "只读已经带上的文件，不碰别的文件", "内容只随这个问题发给你选的模型"],
        keys: &[],
        auto: true,
    },
    Skill {
        key: KB,
        name: "general-knowledge-base",
        tool: KB_TOOL,
        flow: &[
            s("问题"),
            s("选库：对话选的和 Inbox，没选就全部"),
            check("用的是云端模型？", "是", &["跳过设成不发给云端的文件夹"], "找段落 / 列文件 / 读整篇", "否"),
            s("找段落 / 列文件 / 读整篇"),
            check("是图片、扫描件或文档里的图？", "是", &["按意思找不到，只认文件名；云端模型能看"], "回答标出处", "否"),
            again("不够就再查（一条回答最多查 4 轮）", "找段落 / 列文件 / 读整篇"),
            s("回答标出处"),
        ],
        features: &["按问题在知识库里找相关的段落", "列出库里有哪些文件，整篇读一个文件（看目录、按段读、按字找）", "图片和扫描件按意思找不到，云端模型能看，Word、PowerPoint、PDF 里嵌的图片也能看", "用云端模型时不查不发给云端的文件夹"],
        keys: &[],
        auto: true,
    },
    Skill {
        key: PDF,
        name: "general-pdf-toolkit",
        tool: "pdf_read",
        flow: &[
            s("这个问题带的 PDF、知识库里的 PDF"),
            s("柚子按页读 / 按字找 / 看目录 / 看信息"),
            check("扫描的页？", "是", &["在这台 Mac 上识别（断网也行）"], "回答按页标出处", "有字"),
            check("要看某一页的样子？", "是", &["现画那一页给云端模型（本地模型看不了）"], "回答按页标出处", "否"),
            again("不够就再读（一条回答最多查 4 轮）", "柚子按页读 / 按字找 / 看目录 / 看信息"),
            check("公式、复杂排版要准（Mathpix）？", "是", &["先报价", "一次超过 $0.5 或所有 App 最近 24 小时合计超过 $5：问你", "只上传那几页，记进引擎的账本"], "回答按页标出处", "否"),
            s("回答按页标出处"),
        ],
        features: &[
            "读附件和知识库里的 PDF：按页读、按字找（繁简、跨行也找得到）、看目录和信息",
            "扫描的页在这台 Mac 上识别，云端模型能看某一页的样子",
            "出处按原文件的页码，点开直接看那一页（找到的字画出来）",
            "公式、复杂排版能交给 Mathpix（用 Pub2MD 填的 Key）：一次超过 $0.5 或所有 App 最近 24 小时合计超过 $5 才问你",
            "只读这次能读的 PDF，不碰别的文件",
        ],
        keys: &[],
        auto: true,
    },
    Skill {
        key: WORD,
        name: "general-word-toolkit",
        tool: "word_read",
        flow: &[
            s("这个问题带的 Word、知识库里的 Word（.docx 能改）"),
            s("先看结构、按段落编号读或按字找（读的是原文件现在的样子）"),
            check("要改或新建？", "否", &["回答标出处"], "", "是"),
            check("装着的 engine 能改？", "否", &["只读，插件库里说要新的 engine"], "", "能"),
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
        features: &[
            "读 .docx、.doc、.rtf、.odt：看结构、按段落编号读、按字找、读公式",
            "改字（格式原样，要留痕就写成修订）、表格、批注、接受或拒绝修订、照模板填、图片；修订和批注署名「柚子」",
            "新建一个 .docx：存到桌面，你说了文件夹就问一次、记住",
            "直接改、回答结束时写进去，卡片上一键撤销（30 天）；Word 里开着的、受保护的地方的先进确认卡片，你勾了才写；只改附件和知识库里的 .docx，文件被改过就不写",
            "开发版不借这台 Mac 的 Word；页图只给云端模型",
            "定时任务也能用：一样直接改，撤销在那次的对话里",
        ],
        keys: &[],
        auto: true,
    },
    Skill {
        key: TEXT,
        name: "general-text-toolkit",
        tool: toolbox::TEXT_TOOL,
        flow: &[
            s("附件或知识库里的 Markdown / 文本，读成编号的段落"),
            s("柚子改段（同一段再改就换掉）"),
            check("在受保护的地方、开发版不能直接改？", "是", &["放进确认卡片，标上为什么", "你勾选、点「写入文件」", "文件被改过 → 不写", "留一份原来的、写入"], "卡片上「已写入」和「撤销」（30 天内）", "否"),
            check("回答结束时文件被改过？", "是", &["不写，卡片上写原因"], "", "没有"),
            s("留一份原来的，写入文件（保留原来的换行和编码）"),
            s("卡片上「已写入」和「撤销」（30 天内）"),
            check("点「撤销」时文件又被改过？", "是", &["问你「改过 · 照样撤销」：照样撤就先留一份现在的"], "回到这条回答之前", "没有"),
            s("回到这条回答之前"),
        ],
        features: &["改段、删段", "保留原来的换行和编码", "直接改、回答结束时写进去，卡片上一键撤销（30 天）；受保护的地方的先进确认卡片", "只改附件和知识库里的这类文件；文件被改过就不写", "定时任务也能用：一样直接改，撤销在那次的对话里"],
        keys: &[],
        auto: true,
    },
    Skill {
        key: EXCEL,
        name: "general-excel-toolkit",
        tool: "excel_read",
        flow: &[
            s("这个问题带的表格、知识库里的表格（.xlsx、.xlsm、.csv、.tsv 能改）"),
            s("先看结构、按行号读或按字找（读的是原文件现在的样子）"),
            check("要改或新建？", "否", &["回答标出处"], "", "是"),
            check("装着的 engine 能改？", "否", &["只读，插件库里说要新的 engine"], "", "能"),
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
        features: &[
            "读 .xlsx、.xlsm、.xls、.xlsb、.ods、CSV、TSV：按行号读、按条件查、按字找",
            "改格子和公式、增删行列（下面的公式跟着挪）、排序、填充、格式、表、图表、图片、表格对象",
            "新建一个 .xlsx：存到桌面，你说了文件夹就问一次、记住",
            "直接改、回答结束时写进去，卡片上一键撤销（30 天）；Excel 里开着的、受保护的地方的先进确认卡片，你勾了才写；只改附件和知识库里的，文件被改过就不写",
            "开发版不借这台 Mac 的 Excel；页图只给云端模型",
            "定时任务也能用：一样直接改，撤销在那次的对话里",
        ],
        keys: &[],
        auto: true,
    },
    Skill {
        key: SEEKER,
        name: "seeker-toolkit",
        tool: seeker::TOOL,
        flow: &[
            s("问到求职资料"),
            check("Seeker / Rater 隐藏了，或云端模型没被允许？", "是", &["不读，告诉柚子为什么"], "", "否"),
            s("挑一种查法：素材、草稿、导出、题库、练习、面试、cv/ 的文件、一份简历的正文"),
            s("只读启用的，按剩下的篇幅截短"),
            again("不够就换一种查法（一条回答最多查 4 轮）", "挑一种查法：素材、草稿、导出、题库、练习、面试、cv/ 的文件、一份简历的正文"),
            s("回答"),
        ],
        features: &["Seeker：素材和基本信息、中英文简历草稿、导出过的 Word 和用在哪个岗位", "cv/ 的简历（列出来、读一份正文）和 material/ 的文件名", "Rater：题库和练习记录、最近几轮卡片练习、面试准备和复盘", "停用的素材和规则、档案、网申不读；云端模型要 Seeker 允许发给云端"],
        keys: &[],
        auto: true,
    },
    Skill {
        key: QBANK_RESUME,
        name: "rater-qbank-resume",
        tool: qbank::RESUME_TOOL,
        flow: &[
            s("柚子写出经历、题目里的字或卡片编号"),
            REWRITE_PENDING,
            POLISH_BANK,
            s("找经历：没说就用简历草稿里的（找不到 → 问你）"),
            s("读这些经历、经历档案和已有的简历题"),
            s("Rater 的模型照「简历题」工作流出题（一次调用）"),
            QBANK_END[0], QBANK_END[1], QBANK_END[2], QBANK_END[3], QBANK_END[4],
        ],
        features: &["按经历出面试官会追问的题，配口述稿答案", "给已有的简历题重写答案", "读选的经历（没说就是简历草稿里的）和经历档案", "照 Rater 规则里「简历题」的工作流，一步撤销", "用 Rater 选的模型写；云端模型要 Seeker 允许发给云端"],
        keys: &[],
        auto: true,
    },
    Skill {
        key: QBANK_GENERAL,
        name: "rater-qbank-general",
        tool: qbank::GENERAL_TOOL,
        flow: &[
            s("柚子写出题目里的字或卡片编号"),
            REWRITE_PENDING,
            POLISH_BANK,
            s("读基本信息、已确认事实、经历一览和已有的通用题"),
            s("Rater 的模型照「通用题」工作流出题（一次调用）"),
            QBANK_END[0], QBANK_END[1], QBANK_END[2], QBANK_END[3], QBANK_END[4],
        ],
        features: &["自我介绍、为什么投、优缺点、行为题、职业规划、反问", "配口述稿答案", "照 Rater 规则里「通用题」的工作流，一步撤销", "用 Rater 选的模型写；云端模型要 Seeker 允许发给云端"],
        keys: &[],
        auto: true,
    },
    Skill {
        key: QBANK_JOB,
        name: "rater-qbank-job",
        tool: qbank::JOB_TOOL,
        flow: &[
            s("柚子写出岗位、题目里的字或卡片编号"),
            REWRITE_PENDING,
            POLISH_BANK,
            check("投石问路里对不上一个岗位？", "是", &["没说、没找到或有几个 → 问你"], "", "对上了"),
            s("读 JD、knowledge/ 里这家公司的资料、已有的简历题和通用题"),
            s("Rater 的模型照「突击题」工作流出题，也改写已有的题（记着改自哪道）"),
            QBANK_END[0], QBANK_END[1], QBANK_END[2], QBANK_END[3], QBANK_END[4],
        ],
        features: &["按投石问路里一个岗位出突击题", "把已有的简历题、通用题按这家公司改写，记着改自哪道，原题不动", "照 Rater 规则里「突击题」的工作流，一步撤销", "用 Rater 选的模型写；云端模型要 Seeker 允许发给云端"],
        keys: &[],
        auto: true,
    },
];

/// What a question has for the context-bound skills: files to read, a 知识库 to search.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Ctx {
    pub files: bool,
    pub kb: bool,
    /// Markdown / text files 文本工具箱 may change.
    pub text: bool,
    /// A 定时任务: no one to press 联网, so 联网搜索 is offered whenever it is on and has its Key.
    pub scheduled: bool,
    /// A PDF to read: the question carries one, or there is a 知识库 (PDF 工具箱).
    pub pdf: bool,
    /// A table to read or change: the question carries one, or there is a 知识库 (Excel 工具箱's tools but
    /// excel_create).
    pub tables: bool,
    /// A Word document to read or change: the question carries one, or there is a 知识库 (Word 工具箱's tools but
    /// word_create).
    pub docs: bool,
}

pub fn skill(key: &str) -> Option<&'static Skill> {
    SKILLS.iter().find(|s| s.key == key)
}

fn by_tool(tool: &str) -> Option<&'static Skill> {
    SKILLS.iter().find(|s| s.tool == tool || (enginekit::is_tool(tool) && s.key == enginekit::skill_of(tool)))
}

#[cfg(test)]
pub fn is_tool(name: &str) -> bool {
    by_tool(name).is_some()
}

// ---------- switches ----------

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Switch {
    pub enabled: bool,
    pub auto: bool,
}

fn switches(conn: &Connection) -> HashMap<String, Switch> {
    pref_get::<HashMap<String, Switch>>(conn, PREF).ok().flatten().unwrap_or_default()
}

pub fn switch(conn: &Connection, key: &str) -> Switch {
    let d = skill(key).map_or(Switch { enabled: false, auto: false }, |s| Switch { enabled: true, auto: s.auto });
    switches(conn).get(key).copied().unwrap_or(d)
}

pub fn set_switch(conn: &Connection, key: &str, enabled: Option<bool>, auto: Option<bool>) -> Result<(), String> {
    skill(key).ok_or("没有这个技能")?;
    let mut all = switches(conn);
    let mut s = switch(conn, key);
    s.enabled = enabled.unwrap_or(s.enabled);
    s.auto = auto.unwrap_or(s.auto);
    all.insert(key.into(), s);
    pref_set(conn, PREF, &all)
}

/// Its required keys are there (mock mode needs none).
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

fn ready(p: Env, s: &Skill) -> bool {
    p.mode == super::Mode::Mock || s.keys.iter().filter(|k| k.required).all(|k| p.keys.has(k.account))
}

/// The skills a reply gets: on, ready, and automatic or asked for (`forced`: skill keys); 读文件 and
/// 查知识库 only where `ctx` has something for them.
pub fn offered(conn: &Connection, p: Env, forced: &[String], ctx: Ctx) -> Vec<&'static Skill> {
    SKILLS
        .iter()
        .filter(|s| (s.key != FILES || ctx.files) && (s.key != KB || ctx.kb) && (s.key != TEXT || ctx.text) && (s.key != PDF || ctx.pdf))
        .filter(|s| switch(conn, s.key).enabled && ready(p, s) && (switch(conn, s.key).auto || forced.iter().any(|f| f == s.key) || (ctx.scheduled && s.key == WEB)))
        .collect()
}

/// Checks what a question asks for: known, on and ready (an error says which isn't).
pub fn checked_forced(conn: &Connection, p: Env, asked: &[String]) -> Result<Vec<String>, String> {
    let mut out = vec![];
    for k in asked {
        if let Some(id) = mine::id_of(k) {
            let m = mine::get(conn, id)?.ok_or("这个技能已经删掉了")?;
            if !m.enabled {
                return Err(format!("「{}」在柚子手册的技能里关着", m.name));
            }
            if !out.contains(k) {
                out.push(k.clone());
            }
            continue;
        }
        let s = skill(k).ok_or_else(|| format!("没有「{k}」这个技能"))?;
        if !switch(conn, s.key).enabled {
            return Err(format!("「{}」在柚子手册的技能里关着", s.name));
        }
        if !ready(p, s) {
            return Err(format!("「{}」还没填 {}（柚子 → 手册 → 技能）", s.name, s.keys.iter().filter(|k| k.required).map(|k| k.label).collect::<Vec<_>>().join("、")));
        }
        if !out.contains(&s.key.to_string()) {
            out.push(s.key.to_string());
        }
    }
    Ok(out)
}

// ---------- tools and instructions ----------

/// These skills' tools (their entries in tools/mod.rs `SPECS`).
#[cfg(test)]
pub fn tools(skills: &[&'static Skill]) -> Vec<Value> {
    let mut out = super::tools::defined(&super::data::Access::default(), skills, |s| s.skill.is_some());
    // the installed engine's tools that go with these skills (enginekit.rs; chat.rs drops the paid ones it can't pay for)
    let keys: Vec<&str> = skills.iter().map(|sk| sk.key).collect();
    out.extend(enginekit::definitions(&keys));
    out
}

/// A skill's own tool (None: the PDF 工具箱, Excel 工具箱 and Word 工具箱, whose tools are all the engine's).
pub fn definition(sk: &Skill) -> Option<Value> {
    let s = |d: &str| json!({ "type": "string", "description": d });
    let titles = |d: &str| json!({ "type": "array", "items": { "type": "string" }, "description": d });
    Some(sk)
        .filter(|sk| sk.key != PDF && sk.key != EXCEL && sk.key != WORD)
        .map(|sk| {
            let (description, props, required): (&str, Value, Vec<&str>) = match sk.key {
                BOOKS => ("按书名查作者、国家、类型、出版年（Wikidata、Open Library）。补书的信息、核对推荐的书时用，一次可以查几本。", json!({ "titles": titles("书名（中文名或原名），最多 5 个"), "author": s("作者（知道的话，帮着分辨同名的书）") }), vec!["titles"]),
                FILMS => ("按名称查电影、剧集、动漫的导演、国家、类型、年份（Wikidata、TMDb、Jikan）。补影视的信息、核对推荐的片子时用，一次可以查几部。", json!({ "titles": titles("名称（中文名或原名），最多 5 个"), "director": s("导演（知道的话）") }), vec!["titles"]),
                FILES => return files::tool(),
                SEEKER => return seeker::tool(),
                QBANK_RESUME | QBANK_GENERAL | QBANK_JOB => return qbank::tool(sk.tool),
                TEXT => return toolbox::tool(),
                KB => return super::knowledge::tool(),
                _ => ("在网上搜（Tavily）。", json!({ "query": s("搜索词：说清要找什么，不要带用户的私人信息") }), vec!["query"]),
            };
            json!({ "type": "function", "function": { "name": sk.tool, "description": description, "parameters": { "type": "object", "properties": props, "required": required } } })
        })
}

/// The part of the system message about skills (empty when none is offered), from the built-in SKILL.md (tests; a
/// reply uses `instructions_in`). The engine's tools are named as far as the list read has them (enginekit.rs).
#[cfg(test)]
pub fn instructions(skills: &[&Skill], forced: &[String]) -> String {
    let cat = enginekit::known();
    instructions_with(skills, forced, &|name| cat.has(name), &|k| md::default(k).to_string())
}

/// `instructions` with each SKILL.md as I changed it (a reply); Excel 工具箱's and Word 工具箱's tools named as this
/// reply has them (`offered`: depends on its files, the mode, the model, the scene).
pub fn instructions_in(conn: &Connection, skills: &[&Skill], forced: &[String], offered: &[&str]) -> String {
    let cat = enginekit::known();
    instructions_with(skills, forced, &|name| if name.starts_with("excel_") || name.starts_with("word_") { offered.contains(&name) } else { cat.has(name) }, &|k| super::prompts::part(conn, &md::key(k)))
}

/// The PDF 工具箱's line: only the tools this reply has (`has`); none of them, no line.
fn pdf_line(has: &dyn Fn(&str) -> bool) -> String {
    let tools: Vec<&str> = [
        ("pdf_read", "pdf_read 按页读（扫描页会在本机识别）"),
        ("pdf_find", "pdf_find 按字找（繁简、跨行都找得到）"),
        ("pdf_outline", "pdf_outline 看目录"),
        ("pdf_info", "pdf_info 看页数和信息"),
        ("pdf_render", "pdf_render 看某一页的样子（只有云端模型能看）"),
    ]
    .into_iter()
    .filter(|(n, _)| has(n))
    .map(|(_, t)| t)
    .collect();
    if tools.is_empty() {
        return String::new();
    }
    let instead = if has("pdf_read") { "（读文件、查知识库不读 PDF）" } else { "" };
    let mathpix = match (has("pdf_mathpix"), has("pdf_mathpix_quote")) {
        (true, true) => "公式、复杂排版要逐字准时可用 pdf_mathpix（先用 pdf_mathpix_quote 看价钱和要不要先问用户；没同意就不上传）。",
        (true, false) => "公式、复杂排版要逐字准时可用 pdf_mathpix（没同意就不上传）。",
        _ => "",
    };
    format!("{instead}\n  能用的：{}。file 写附件的文件名，知识库里的写查知识库 view=files 列出的路径。页码一律是原文件的物理页码（第 1 页是文件的第一页，不是印在页上的页码），回答按结果里给的编号标出处。{mathpix}", tools.join("，"))
}

/// Excel 工具箱's line: what this reply has of it (`has`); no excel_read, no line.
fn excel_line(has: &dyn Fn(&str) -> bool) -> String {
    let writes = ["excel_edit", "excel_create", "excel_format", "excel_sheet", "excel_chart", "excel_image", "excel_table"].into_iter().filter(|n| has(n)).collect::<Vec<_>>();
    if !has("excel_read") {
        // no table this time: only a new workbook
        return if has("excel_create") { "\n  这次没有表格可读，只能用 excel_create 新建：存到桌面，用户在对话里明确说了文件夹才写 folder。".into() } else { String::new() };
    }
    let write = if writes.is_empty() {
        "这次只能读，改不了。".to_string()
    } else {
        format!("改用 {}：直接改，这条回答结束时写进文件，用户能一键撤销（文件开着或在受保护的地方时放进确认卡片，工具结果会说）；check_only 只预览。", writes.join("、"))
    };
    let calc = if has("excel_calc") { "要公式的新结果用 excel_calc。" } else { "" };
    let pages = if has("excel_pages") { "看打印的样子用 excel_pages（页图）。" } else { "" };
    format!("\n  先 excel_outline 看结构，再按行号 excel_read、按字 excel_find。file 写附件的文件名，知识库里的写查知识库 view=files 列出的路径。行号、列字母一律是文件里的物理位置。{write}{calc}{pages}")
}

/// Word 工具箱's line: what this reply has of it (`has`); no word_read and no word_create, no line.
fn word_line(has: &dyn Fn(&str) -> bool) -> String {
    let writes = enginekit::WORD_WRITES.into_iter().filter(|n| has(n)).collect::<Vec<_>>();
    if !has("word_read") {
        // no document this time: only a new one
        return if has("word_create") { "\n  这次没有 Word 可读，只能用 word_create 新建：存到桌面，用户在对话里明确说了文件夹才写 folder。".into() } else { String::new() };
    }
    let write = if writes.is_empty() {
        "这次只能读，改不了。".to_string()
    } else {
        format!("改用 {}：直接改，这条回答结束时写进文件，用户能一键撤销（文件开着或在受保护的地方时放进确认卡片，工具结果会说）；check_only 只预览。修订、批注署名「{}」。", writes.join("、"), enginekit::AUTHOR)
    };
    let pages = if has("word_pages") { "看排出来的样子用 word_pages（页图）。" } else { "" };
    format!("\n  先 word_outline 看结构，再按段落编号 word_read、按字 word_find。file 写附件的文件名，知识库里的写查知识库 view=files 列出的路径。段落编号一律是文件里的物理位置。{write}{pages}")
}

/// `instructions` with the engine tools this reply has (`has`: by name) and the SKILL.md of each (`skill_md`: by key).
/// Each skill: its name and tool, when to use it, how (its body, indented); then what the program adds.
pub fn instructions_with(skills: &[&Skill], forced: &[String], has: &dyn Fn(&str) -> bool, skill_md: &dyn Fn(&str) -> String) -> String {
    if skills.is_empty() {
        return String::new();
    }
    let mut s = String::from("【技能】查到的结果带编号 [n]，回答里用到时标出来；查不到的不要编。");
    // PDFs are the PDF 工具箱's only while it can read one (files.rs `run`, knowledge.rs)
    let pdf = has("pdf_read");
    for sk in skills {
        let tools = match sk.key {
            PDF => pdf_line(has),
            EXCEL => excel_line(has),
            WORD => word_line(has),
            _ => String::new(),
        };
        if [PDF, EXCEL, WORD].contains(&sk.key) && tools.is_empty() {
            continue;
        }
        let (description, body) = md::split(sk.key, &skill_md(sk.key));
        let tool = match sk.key {
            PDF => "pdf_*",
            EXCEL => "excel_*",
            WORD => "word_*",
            _ => sk.tool,
        };
        // the PDF 工具箱: what it stands in for after its description, the tools this reply has after its body
        let (instead, can) = tools.split_once('\n').unwrap_or(("", ""));
        s.push_str(&format!("\n- {}（{tool}）：{description}{instead}", sk.name));
        for line in body.lines().filter(|l| !l.trim().is_empty()) {
            s.push_str(&format!("\n  {}", line.trim_end()));
        }
        if !can.is_empty() {
            s.push_str(&format!("\n{can}"));
        }
        if pdf && sk.key == FILES {
            s.push_str("\n  PDF 不用它，用 pdf_*。");
        }
        if pdf && sk.key == KB {
            s.push_str("\n  知识库里的 PDF 要读整篇、按字找、看某一页时用 pdf_*（file 写 files 列出的路径）。");
        }
    }
    let qbank: Vec<String> = skills.iter().filter_map(|sk| qbank::category(sk.tool).map(|c| format!("{} {c}", sk.tool))).collect();
    if !qbank.is_empty() {
        s.push_str(&format!("\n- 题库（{}）：出的题进确认卡片，确认后才写进 Rater 题库；不要自己在回答里写一整套题代替它。卡片里还没确认的题要改答案：同一个工具加上 replace（编号）和 request。", qbank.join("、")));
    }
    for f in forced.iter().filter_map(|f| skill(f)) {
        s.push_str(&if f.key == WEB {
            "\n- 这一条用户要求联网：已经用问题先搜了一次（结果在问题后面）；不够的话换个说法再用 pomelo_web_search 搜。".to_string()
        } else {
            format!("\n- 这一条用户要求用「{}」：先调用 {}，再回答。", f.name, f.tool)
        });
    }
    s
}

/// Whether books / films can be checked against the sources this time (data.rs's 推荐 line).
pub fn verifies(skills: &[&Skill]) -> bool {
    skills.iter().any(|s| s.key == BOOKS || s.key == FILMS)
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

/// Runs a skill's call (the model asked for it): numbered sources, text for the model.
pub async fn run(app: &AppHandle, sources: &mut Sources, tool: &str, arguments: &str, budget: i64) -> Answer {
    run_with(mock(app), key_of(app, web::ACCOUNT), reach(app), sources, tool, arguments, budget).await
}

/// `run` with the mode and keys given (tests use the mock).
pub async fn run_with(mock: bool, tavily: Option<String>, reach: works::Reach, sources: &mut Sources, tool: &str, arguments: &str, budget: i64) -> Answer {
    let args: Value = serde_json::from_str(arguments).unwrap_or(Value::Null);
    let Some(sk) = by_tool(tool).filter(|s| ![FILES, KB, SEEKER, QBANK_RESUME, QBANK_GENERAL, QBANK_JOB, PDF].contains(&s.key)) else { return answer("技能 · 没有这个技能".into(), "failed", "没有这个技能。".into()) };
    if sk.key == WEB {
        let q = args["query"].as_str().unwrap_or("").trim().to_string();
        if q.is_empty() {
            return answer("联网搜索 · 没有搜索词".into(), "failed", "没搜：query 不能为空。".into());
        }
        return match web::search(tavily, &q, mock).await {
            Ok(pages) => web_results(&q, &pages, sources, budget),
            Err(e) => answer(format!("联网搜索「{}」· 没搜成", clip(&q, 20)), "failed", format!("没搜成：{e}")),
        };
    }
    let which = if sk.key == BOOKS { Which::Books } else { Which::Films };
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

// ---------- elsewhere: 补全, 一句话填好, 新书影 ----------

/// A book / film looked up for a panel or a proposal, when its skill is on; None = off or not found.
pub async fn work(app: &AppHandle, module: &str, title: &str, hint: Option<&str>) -> Option<Work> {
    let key = if module == "books" { BOOKS } else { FILMS };
    let st = app.state::<AppState>();
    if !st.youzi.with_db(|c| Ok(switch(c, key).enabled)).unwrap_or(false) {
        return None;
    }
    let which = if module == "books" { Which::Books } else { Which::Films };
    works::find(which, title, hint, reach(app), mock(app)).await.ok().flatten()
}

// ---------- the library page ----------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyInfo {
    pub account: &'static str,
    pub label: &'static str,
    pub required: bool,
    pub saved: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillInfo {
    pub key: String,
    pub name: String,
    pub command: String,
    pub flow: &'static [Flow],
    pub features: &'static [&'static str],
    pub enabled: bool,
    pub auto: bool,
    pub ready: bool,
    pub keys: Vec<KeyInfo>,
    /// Books / films send the contact to Wikidata / Open Library (one setting for both).
    pub uses_contact: bool,
    pub contact: Option<String>,
    /// PDF 工具箱: why it has nothing to read with (`engine` missing, too old, stuck), in a few words; Excel 工具箱 and
    /// Word 工具箱: that too, or that they only read (an `engine` before 1.2.0).
    pub problem: Option<String>,
    /// One of mine (2.0 P8).
    pub mine: Option<MineInfo>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MineInfo {
    pub id: i64,
    pub skill: String,
    pub tools: Vec<String>,
}

fn infos(conn: &Connection, p: Env) -> Vec<SkillInfo> {
    SKILLS
        .iter()
        .map(|s| {
            let sw = switch(conn, s.key);
            SkillInfo {
                key: s.key.into(),
                name: s.name.into(),
                command: format!("/{}", s.name),
                flow: s.flow,
                features: s.features,
                enabled: sw.enabled,
                auto: sw.auto,
                ready: ready(p, s),
                keys: s.keys.iter().map(|k| KeyInfo { account: k.account, label: k.label, required: k.required, saved: p.keys.has(k.account) }).collect(),
                uses_contact: s.key == BOOKS || s.key == FILMS,
                contact: contact(conn),
                problem: match s.key {
                    PDF => enginekit::pdf_problem(),
                    EXCEL => enginekit::write_problem("excel"),
                    WORD => enginekit::write_problem("word"),
                    _ => None,
                },
                mine: None,
            }
        })
        .chain(mine::list(conn).unwrap_or_default().into_iter().map(|m| SkillInfo {
            key: m.key(),
            command: format!("/{}", m.name),
            flow: &[],
            features: &[],
            enabled: m.enabled,
            auto: m.auto,
            ready: true,
            keys: vec![],
            uses_contact: false,
            contact: None,
            problem: None,
            mine: Some(MineInfo { id: m.id, skill: m.skill, tools: m.tools }),
            name: m.name,
        }))
        .collect()
}

fn key_spec(account: &str) -> Result<&'static KeySpec, String> {
    SKILLS.iter().flat_map(|s| s.keys.iter()).find(|k| k.account == account).ok_or_else(|| "没有这个 Key".to_string())
}

/// Also where the engine's list is read (again, when the last try failed) for the page: off the main thread, since
/// it starts `engine`.
#[tauri::command]
pub async fn youzi_skills(app: AppHandle) -> Result<Vec<SkillInfo>, String> {
    let _ = tauri::async_runtime::spawn_blocking(enginekit::catalog).await;
    let state = app.state::<AppState>();
    state.youzi.with_db(|c| Ok(infos(c, state.youzi.env())))
}

#[tauri::command]
pub fn youzi_skill_set(state: State<AppState>, key: String, enabled: Option<bool>, auto: Option<bool>) -> Result<Vec<SkillInfo>, String> {
    match mine::id_of(&key) {
        // mine: one ⌘Z step (the built-ins' switches are settings)
        Some(id) => state.with_youzi_undo("切换技能", |c| mine::set(c, id, enabled, auto))?,
        None => state.youzi.with_db(|c| set_switch(c, &key, enabled, auto))?,
    }
    state.youzi.with_db(|c| Ok(infos(c, state.youzi.env())))
}

/// Saves a skill of mine (None: a new one); its key.
#[tauri::command]
pub fn youzi_my_skill_save(state: State<AppState>, id: Option<i64>, skill: String, tools: Vec<String>) -> Result<String, String> {
    let label = if id.is_some() { "改技能" } else { "新建技能" };
    state.with_youzi_undo(label, |c| mine::save(c, id, &skill, &tools)).map(|id| format!("{}{id}", mine::PREFIX))
}

#[tauri::command]
pub fn youzi_my_skill_delete(state: State<AppState>, id: i64) -> Result<(), String> {
    state.with_youzi_undo("删除技能", |c| mine::delete(c, id))
}

#[tauri::command]
pub fn youzi_skill_key_save(state: State<AppState>, account: String, key: String) -> Result<Vec<SkillInfo>, String> {
    let spec = key_spec(&account)?;
    state.youzi.keys.save(spec.account, &key)?;
    state.youzi.with_db(|c| Ok(infos(c, state.youzi.env())))
}

#[tauri::command]
pub fn youzi_skill_contact_set(state: State<AppState>, contact: String) -> Result<Vec<SkillInfo>, String> {
    state.youzi.with_db(|c| {
        set_contact(c, &contact)?;
        Ok(infos(c, state.youzi.env()))
    })
}

#[tauri::command]
pub fn youzi_skill_key_remove(state: State<AppState>, account: String) -> Result<Vec<SkillInfo>, String> {
    let spec = key_spec(&account)?;
    state.youzi.keys.remove(spec.account)?;
    state.youzi.with_db(|c| Ok(infos(c, state.youzi.env())))
}

// ---------- mock model ----------

/// The mock model's skill calls: what the question asks for (「/联网搜索」 → the instructions say so),
/// or 「查一下《X》」 / 「X 的导演是谁」.
/// 「存到「/某个/文件夹」」: the folder a new file goes into (the mock's).
fn mock_folder(q: &str) -> Option<String> {
    q.split_once("存到「").and_then(|(_, r)| r.split_once('」')).map(|(f, _)| f.to_string()).filter(|f| !f.is_empty())
}

pub fn mock_calls(question: &str, system: &str) -> Vec<(&'static str, Value)> {
    let title = question.split_once('《').and_then(|(_, r)| r.split_once('》')).map(|(t, _)| t.to_string());
    let q = question.trim().to_string();
    let mut out = vec![];
    let film = ["电影", "导演", "片", "剧", "动漫", "看"].iter().any(|w| q.contains(w));
    let forced_book = system.contains("先调用 pomelo_find_book");
    let forced_film = system.contains("先调用 pomelo_find_film");
    let asked = title.is_some() && ["查一下", "作者", "导演", "是谁", "哪国"].iter().any(|w| q.contains(w));
    if forced_book || forced_film || asked {
        let titles = json!([title.unwrap_or_else(|| q.clone())]);
        if forced_film || (!forced_book && film) {
            out.push(("pomelo_find_film", json!({ "titles": titles })));
        } else {
            out.push(("pomelo_find_book", json!({ "titles": titles })));
        }
    }
    // PDF 工具箱 (enginekit.rs): a PDF named in the question — 「在 合同.pdf 里找「押金」」 finds, 「合同.pdf 第 2 页」 reads, else its info
    if let Some(file) = q.split(|c: char| c.is_whitespace() || "，。？！、「」《》".contains(c)).find(|w| w.to_lowercase().ends_with(".pdf") && w.len() > 4) {
        let page: Option<u64> = q.split_once(file).and_then(|(_, r)| r.split_once('页')).map(|(b, _)| b.chars().filter(char::is_ascii_digit).collect::<String>()).and_then(|d| d.parse().ok());
        match (q.split_once('「').and_then(|(_, r)| r.split_once('」')).map(|(t, _)| t.to_string()), page) {
            (Some(query), _) => out.push(("pdf_find", json!({ "file": file, "query": query }))),
            (None, Some(p)) => out.push(("pdf_read", json!({ "file": file, "pages": [p] }))),
            _ => out.push(("pdf_info", json!({ "file": file }))),
        }
    }
    // Excel 工具箱 (the engine's, offered only when the list has them): 「存成 Excel」 proposes a new workbook; a table
    // named in the question is read (「把 预算.xlsx 的 B3 改成 3200」: changed)
    if ["存成", "写成", "做成", "新建"].iter().any(|w| q.contains(&format!("{w} Excel")) || q.contains(&format!("{w}Excel"))) {
        let mut args = json!({ "name": "柚子的表格", "sheets": [{ "name": "十月", "rows": [["项目", "金额", "日期"], ["房租", "3000", "2026-10-01"]] }] });
        if let Some(f) = mock_folder(&q) {
            args["folder"] = json!(f);
        }
        out.push(("excel_create", args));
    }
    if let Some(file) = q.split(|c: char| c.is_whitespace() || "，。？！、「」《》".contains(c)).find(|w| crate::youzi::drafts::fits_excel(w) && w.contains('.')) {
        let cell = q.split_once(file).and_then(|(_, r)| r.split_whitespace().find(|w| w.len() >= 2 && w.chars().next().is_some_and(|c| c.is_ascii_uppercase()) && w[1..].chars().all(|c| c.is_ascii_digit())));
        let to = q.split_once("改成").map(|(_, r)| r.trim().trim_end_matches(['。', '！']).to_string());
        match (cell, to) {
            (Some(cell), Some(value)) => out.push(("excel_edit", json!({ "file": file, "changes": [{ "cell": cell, "value": value }] }))),
            _ => out.push(("excel_read", json!({ "file": file }))),
        }
    }
    // Word 工具箱 (the engine's, offered only when the list has them): 「存成 Word」 proposes a new document; a document
    // named in the question is read (「把 简历.docx 第 2 段改成 …」: changed)
    if ["存成", "写成", "做成", "新建"].iter().any(|w| q.contains(&format!("{w} Word")) || q.contains(&format!("{w}Word"))) {
        let mut args = json!({ "name": "柚子的文档", "markdown": "# 柚子的文档\n\n这是开发版的**模拟文档**。\n\n- 第一点\n- 第二点" });
        if let Some(f) = mock_folder(&q) {
            args["folder"] = json!(f);
        }
        out.push(("word_create", args));
    }
    if let Some(file) = q.split(|c: char| c.is_whitespace() || "，。？！、「」《》".contains(c)).find(|w| crate::youzi::drafts::fits_word(w) && w.len() > 5) {
        let para: Option<u64> = q.split_once(file).and_then(|(_, r)| r.split_once('段')).map(|(b, _)| b.chars().filter(char::is_ascii_digit).collect::<String>()).and_then(|d| d.parse().ok());
        let to = q.split_once("改成").map(|(_, r)| r.trim().trim_end_matches(['。', '！']).to_string());
        match (para, to) {
            (Some(para), Some(text)) => out.push(("word_edit", json!({ "file": file, "edits": [{ "para": para, "starts_with": "", "text": text }] }))),
            _ => out.push(("word_read", json!({ "file": file }))),
        }
    }
    // 「按柚子银行的 JD 出 5 道突击题」「补 3 道通用题」: the 题库 SKILLs (job: the words between 按 and 的)
    if (q.contains('出') || q.contains('补')) && q.contains("道") && q.contains('题') {
        let count: Option<u64> = q.split('道').next().map(|s| s.chars().rev().take_while(char::is_ascii_digit).collect::<Vec<_>>().into_iter().rev().collect::<String>()).and_then(|n| n.parse().ok());
        let job = q.split_once('按').and_then(|(_, r)| r.split_once('的')).map(|(j, _)| j.trim().to_string()).filter(|j| !j.is_empty());
        let (tool, mut args) = if q.contains("突击题") || q.contains("JD") {
            (qbank::JOB_TOOL, json!({ "job": job.unwrap_or_default() }))
        } else if q.contains("通用题") || q.contains("自我介绍") {
            (qbank::GENERAL_TOOL, json!({}))
        } else {
            (qbank::RESUME_TOOL, json!({}))
        };
        if let Some(n) = count {
            args["count"] = json!(n);
        }
        out.push((tool, args));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youzi::store::tests::memory_db;

    /// Each flow (the skills', 年度总结's, the 子代理's in 柚子手册) starts and ends with a step, and a branch goes on at / a loop
    /// goes back to one of its own steps.
    #[test]
    fn every_flow_joins_its_own_steps() {
        for (name, flow) in SKILLS.iter().map(|s| (s.name, s.flow)).chain([("年度总结", crate::youzi::yearly::FLOW)]).chain(crate::youzi::handbook::FLOWS) {
            let steps: Vec<&str> = flow.iter().filter_map(|f| if let Flow::Step { text } = f { Some(*text) } else { None }).collect();
            assert!(matches!(flow.first(), Some(Flow::Step { .. })) && matches!(flow.last(), Some(Flow::Step { .. })), "{name}");
            for f in flow {
                match f {
                    Flow::Check { join, side, .. } => assert!((join.is_empty() || steps.contains(join)) && !side.is_empty(), "{name}: {join}"),
                    Flow::Again { back, .. } => assert!(steps.contains(back), "{name}: {back}"),
                    Flow::Step { .. } => {}
                }
            }
        }
    }

    /// The flows as JSON for mockIpc.ts (`cargo test skill_flows_json -- --ignored --nocapture`).
    #[test]
    #[ignore]
    fn skill_flows_json() {
        for skill in SKILLS {
            println!("FLOW {} {}", skill.key, serde_json::to_string(skill.flow).unwrap());
        }
        println!("FLOW yearly {}", serde_json::to_string(crate::youzi::yearly::FLOW).unwrap());
    }

    #[test]
    fn switches_default_and_change() {
        let c = memory_db();
        assert_eq!(switch(&c, BOOKS), Switch { enabled: true, auto: true });
        assert_eq!(switch(&c, WEB), Switch { enabled: true, auto: false });
        set_switch(&c, WEB, None, Some(true)).unwrap();
        set_switch(&c, BOOKS, Some(false), None).unwrap();
        assert_eq!((switch(&c, WEB), switch(&c, BOOKS).enabled), (Switch { enabled: true, auto: true }, false));
        assert!(set_switch(&c, "vault", Some(true), None).is_err());
        assert_eq!(contact(&c), None);
        set_contact(&c, " me@example.com ").unwrap();
        assert_eq!(contact(&c).as_deref(), Some("me@example.com"));
        assert!(set_contact(&c, "not a contact").is_err());
        set_contact(&c, "").unwrap();
        assert_eq!(contact(&c), None);
    }

    #[test]
    fn results_are_numbered_web_sources() {
        let mut s = Sources::default();
        let pages = vec![web::Page { title: "台风「海燕」登陆".into(), url: "https://news.example.com/a".into(), content: "今天下午……".into() }];
        let a = web_results("台风", &pages, &mut s, 4000);
        assert!(a.text.contains("[1] 台风「海燕」登陆（news.example.com）：今天下午") && a.module.as_deref() == Some(data::WEB), "{}", a.text);
        let again = web_results("台风", &pages, &mut s, 4000);
        assert!(again.text.contains("[1] ")); // the same page keeps its number
        assert_eq!(s.0.len(), 1);
        let w = tauri::async_runtime::block_on(works::find(Which::Books, "三体", None, works::Reach::default(), true)).unwrap();
        let found = vec![("三体".to_string(), Ok(w)), ("没有这本".to_string(), Ok(None))];
        let a = works_results(Which::Books, &found, &mut s, 4000);
        assert!(a.text.contains("[2] 《三体》：原名 The Three-Body Problem；作者 刘慈欣；国家 中国；类型 虚构；2006 年") && a.text.contains("「没有这本」：没查到"), "{}", a.text);
        assert_eq!(a.label, "书单检索「三体」等 2 本 · 查到 1 个");
        assert_eq!(s.0[1].url.as_deref(), Some("https://openlibrary.org/works/OL17267881W"));
    }

    #[test]
    fn tools_instructions_and_the_mock() {
        let all: Vec<&Skill> = SKILLS.iter().collect();
        let defs = tools(&all);
        // ten skills of one tool each, and the engine's tools (in tests engine-pdf's and engine-excel's own lists: PDF
        // 工具箱, Excel 工具箱; Excel's write tools give `items` since agent-engine 1.2.0, so they are on)
        let cat = enginekit::catalog();
        let engine = &cat.tools;
        assert!(engine.iter().filter(|(e, _)| e == "pdf").count() >= 7 && engine.iter().all(|(e, _)| e == "pdf" || e == "excel"));
        assert!(cat.has("excel_read") && cat.has("excel_edit"));
        assert_eq!(defs.len(), 10 + engine.len());
        assert!(engine.iter().all(|(e, t)| is_tool(&t.name) && by_tool(&t.name).map(|s| s.key) == Some(if e == "pdf" { PDF } else { EXCEL }) && defs.iter().any(|d| d["function"]["name"] == t.name)));
        assert!(defs.iter().any(|t| t["function"]["name"] == files::TOOL) && defs.iter().any(|t| t["function"]["name"] == KB_TOOL));
        // 读文件 / 查知识库 / 文本工具箱 only where the question has something for them; Word 和 Excel 工具箱 always
        // (it can also make a new document)
        let c = crate::youzi::store::tests::memory_db();
        let dir = crate::db::tests::temp_dir("skills-ctx");
        let p = crate::youzi::Youzi::init(&crate::paths::DataPaths::new(dir.to_path_buf()), &dir, crate::youzi::Mode::Mock);
        let keys = |ctx| offered(&c, p.env(), &[], ctx).iter().map(|s| s.key).collect::<Vec<_>>();
        assert_eq!(keys(Ctx::default()), [BOOKS, FILMS, WORD, EXCEL, SEEKER, QBANK_RESUME, QBANK_GENERAL, QBANK_JOB]);
        assert_eq!(keys(Ctx { files: true, kb: true, text: true, scheduled: false, pdf: true, tables: true, docs: true }), [BOOKS, FILMS, FILES, KB, PDF, WORD, TEXT, EXCEL, SEEKER, QBANK_RESUME, QBANK_GENERAL, QBANK_JOB]);
        // 定时任务: 联网搜索 without pressing anything, once it has its Key
        assert!(keys(Ctx { scheduled: true, ..Ctx::default() }).contains(&WEB) && !keys(Ctx::default()).contains(&WEB));
        set_switch(&c, WEB, Some(false), None).unwrap();
        assert!(!keys(Ctx { scheduled: true, ..Ctx::default() }).contains(&WEB));
        set_switch(&c, WEB, Some(true), None).unwrap();
        let text = instructions(&all, &[WEB.into(), BOOKS.into()]);
        assert!(text.contains("已经用问题先搜了一次") && text.contains("先调用 pomelo_find_book"));
        assert!(instructions(&[], &[]).is_empty());
        // the engine's tools are named only when the reply has them: all of them here (the built-in list)…
        assert!(text.contains("PDF 不用它，用 pdf_*。") && text.contains("知识库里的 PDF 要读整篇") && text.contains("pdf_read 按页读") && text.contains("pdf_mathpix（先用 pdf_mathpix_quote"), "{text}");
        // …no Mathpix (no keys, or the dev app), no page images…
        let some = instructions_with(&all, &[], &|n| ["pdf_read", "pdf_find", "pdf_info"].contains(&n), &|k| md::default(k).to_string());
        assert!(some.contains("pdf_read 按页读（扫描页会在本机识别），pdf_find 按字找（繁简、跨行都找得到），pdf_info 看页数和信息。file 写") && !some.contains("pdf_render") && !some.contains("pdf_outline") && !some.contains("mathpix"), "{some}");
        // …and no `engine` at all: nothing points at pdf_*, 读文件 / 查知识库 read the PDFs
        let none = instructions_with(&all, &[], &|_| false, &|k| md::default(k).to_string());
        assert!(!none.contains("pdf_") && !none.contains("general-pdf-toolkit") && none.contains("general-file-reader（pomelo_file）") && none.contains("general-knowledge-base（pomelo_kb）"), "{none}");
        // a SKILL.md I changed is what goes; one that no longer parses: the default
        let mine = instructions_with(&all, &[], &|_| false, &|k| if k == WEB { "---\nname: general-web-search\ndescription: 只在我说时用\n---\n\n只搜英文网站。".into() } else { "坏的".into() });
        assert!(mine.contains("general-web-search（pomelo_web_search）：只在我说时用\n  只搜英文网站。") && mine.contains("先 search；问有哪些文件时用 files。"), "{mine}");
        assert!(mock_calls("今天有什么新闻", &text).iter().all(|c| c.0 != "pomelo_web_search")); // searched up front instead
        assert_eq!(mock_calls("查一下《三体》的作者", "")[0], ("pomelo_find_book", json!({ "titles": ["三体"] })));
        assert_eq!(mock_calls("《霸王别姬》的导演是谁", "")[0].0, "pomelo_find_film");
        assert_eq!(mock_calls("在 合同.pdf 里找「押金」", "")[0], ("pdf_find", json!({ "file": "合同.pdf", "query": "押金" })));
        assert_eq!(mock_calls("读一下 合同.pdf 第 2 页", "")[0], ("pdf_read", json!({ "file": "合同.pdf", "pages": [2] })));
        assert_eq!(mock_calls("合同.pdf 有几页", "")[0].0, "pdf_info");
        assert!(mock_calls("你好", "").is_empty());
        // Excel 工具箱: what this reply has of it, the mock's calls (kept only when offered: data.rs)
        assert!(text.contains("general-excel-toolkit（excel_*）") && text.contains("excel_outline 看结构") && text.contains("改用 excel_edit、excel_create、excel_format") && !text.contains("这次只能读"), "{text}");
        let reading = instructions_with(&all, &[], &|n| ["excel_outline", "excel_read", "excel_find"].contains(&n), &|k| md::default(k).to_string());
        assert!(reading.contains("这次只能读"), "{reading}");
        let writing = instructions_with(&all, &[], &|n| ["excel_read", "excel_edit", "excel_create"].contains(&n), &|k| md::default(k).to_string());
        assert!(writing.contains("改用 excel_edit、excel_create：直接改") && !writing.contains("excel_calc"), "{writing}");
        assert!(!none.contains("excel_"), "{none}");
        assert_eq!(mock_calls("把 预算.xlsx 的 B3 改成 3200", "")[0], ("excel_edit", json!({ "file": "预算.xlsx", "changes": [{ "cell": "B3", "value": "3200" }] })));
        assert_eq!(mock_calls("预算.xlsx 里最贵的是哪项", "")[0], ("excel_read", json!({ "file": "预算.xlsx" })));
        assert_eq!(mock_calls("把这些存成 Excel", "")[0].0, "excel_create");
        // Word 工具箱: no list has its tools here (engine-word isn't built in), so no line at all…
        assert!(!text.contains("general-word-toolkit") && !none.contains("word_"), "{text}");
        // …and as a reply with them has it
        let word = instructions_with(&all, &[], &|n| ["word_read", "word_edit", "word_create"].contains(&n), &|k| md::default(k).to_string());
        assert!(word.contains("general-word-toolkit（word_*）") && word.contains("word_outline 看结构") && word.contains("改用 word_edit、word_create：直接改") && word.contains("署名「柚子」") && !word.contains("word_pages"), "{word}");
        let new_only = instructions_with(&all, &[], &|n| n == "word_create", &|k| md::default(k).to_string());
        assert!(new_only.contains("这次没有 Word 可读，只能用 word_create 新建"), "{new_only}");
        assert_eq!(mock_calls("把这些存成 Word", "")[0].0, "word_create");
        assert_eq!(mock_calls("把这些存成 Word，存到「/tmp/报告」", "")[0].1["folder"], "/tmp/报告");
        assert_eq!(mock_calls("把 简历.docx 第 2 段改成 三年产品经验。", "")[0], ("word_edit", json!({ "file": "简历.docx", "edits": [{ "para": 2, "starts_with": "", "text": "三年产品经验" }] })));
        assert_eq!(mock_calls("简历.docx 写得怎么样", "")[0], ("word_read", json!({ "file": "简历.docx" })));
    }
}
