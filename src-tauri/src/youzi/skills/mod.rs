//! 插件库: skills 柚子 and Pomelo's other model features use.
//! - Built in: 书单检索 (books), 影单检索 (films) in Rust; 联网搜索 (web) is the engine's web_tavily (web.rs). Each has 启用 and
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

pub(crate) mod library;
mod mock;
pub use mock::*;

/// What goes before the results 联网 searched first (after the question).
pub const SEARCHED_FIRST: &str = "【用户要求联网：已经先搜了这个问题，结果如下，回答里用到时标出编号】";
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
        tool: WORKS_TOOL,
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
        features: &["查电影、剧集、动漫的导演、国家、类型，回答标出处", "书影面板的「补全」「一句话填好」，柚子提议新影视时补上", "没填 TMDb Token 时电影、剧集只用 Wikidata", "发出去的只有名称（和导演）"],
        keys: &[KeySpec { account: works::TMDB_ACCOUNT, label: "TMDb Read Access Token", required: false }],
        auto: true,
    },
    Skill {
        key: WEB,
        name: "general-web-search",
        tool: web::TOOL,
        flow: &[
            s("问题"),
            check("用了斜杠命令或「联网」？", "是", &["先拿问题直接搜一次，结果和问题一起给柚子"], "柚子写搜索词", "否"),
            s("柚子写搜索词"),
            s("引擎用 Tavily 搜（web_tavily），读搜到的网页摘要"),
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
            check("问到文档里的图？", "是", &["列出 Word、PowerPoint、PDF 里的图片", "云端模型看一张（PDF 看整页）"], "回答标出处", "否"),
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
            check("是图片、扫描件或文档里的图？", "是", &["字在这台 Mac 上认，认完能找；样子云端模型能看"], "回答标出处", "否"),
            again("不够就再查（一条回答最多查 4 轮）", "找段落 / 列文件 / 读整篇"),
            s("回答标出处"),
        ],
        features: &["按问题在知识库里找相关的段落", "列出库里有哪些文件，整篇读一个文件（看目录、按段读、按字找）", "图片和扫描件里的字在这台 Mac 上认，认完能找；样子云端模型能看，Word、PowerPoint、PDF 里嵌的图片也能看", "用云端模型时不查不发给云端的文件夹"],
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
            check("要看某一页的样子？", "是", &["现画那一页给云端模型"], "回答按页标出处", "否"),
            again("不够就再读（一条回答最多查 4 轮）", "柚子按页读 / 按字找 / 看目录 / 看信息"),
            check("公式、复杂排版要准（Mathpix）？", "是", &["先报价", "一次超过 $3 或所有 App 最近 24 小时合计超过 $20：问你", "只上传那几页，记进引擎的账本"], "回答按页标出处", "否"),
            check("要改 PDF 或做新的 PDF？", "是", &["柚子交一步：改页序、标注、表单、目录，永久涂黑，做成可搜索的，拆出几页、拼几份、图片打包成 PDF", "新建的存桌面（说了文件夹没允许过的先问你）", "永久涂黑、受保护、开发版不能直接改的 → 确认卡片（做了什么、几页），你点「写入文件」才从原文件重做、写入", "别的回答结束时留一份原来的、写入；文件被改过就不写", "卡片上「已写入」和「撤销」（30 天内）"], "回答按页标出处", "否"),
            s("回答按页标出处"),
        ],
        features: &[
            "读附件和知识库里的 PDF：按页读、按字找（繁简、跨行也找得到）、看目录和信息",
            "扫描的页在这台 Mac 上识别，云端模型能看某一页的样子",
            "出处按原文件的页码，点开直接看那一页（找到的字画出来）",
            "公式、复杂排版能交给 Mathpix（用 Pub2MD 填的 Key）：一次超过 $3 或所有 App 最近 24 小时合计超过 $20 才问你",
            "改 PDF：页序、旋转、标注、表单、目录、信息，做成可搜索的；直接改、回答结束时写进去，卡片上一键撤销（30 天）",
            "永久涂黑每次都先进确认卡片，你点了才写；受保护的地方的也是",
            "拆出几页、拼几份 PDF、图片打包成 PDF：存到桌面，你说了文件夹就问一次、记住",
            "只读、只改这次能读的 PDF，不碰别的文件；改文件的工具要先在 Pith 设置 › 引擎工具里给 Pomelo 打开",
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
        features: &["读 Markdown、纯文本、字幕、EPUB：看目录、按行号或章节读、按字找", "改几处字：编码（GBK 这些也行）、BOM、换行照原样，没改的一个字节不动", "直接改、回答结束时写进去，卡片上一键撤销（30 天）；受保护的地方的先进确认卡片", "只改附件和知识库里的 .md、.txt；文件被改过就不写；改要先在 Pith 设置 › 引擎工具里给 Pomelo 打开 txt_edit", "定时任务也能用：一样直接改，撤销在那次的对话里"],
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
        features: &["按经历出面试官会追问的题，配口述稿答案", "给已有的简历题重写答案", "读选的经历（没说就是简历草稿里的）和经历档案", "照 Rater 规则里「简历题」的工作流，一步撤销", "用 Rater 选的模型写；云端模型要 Seeker 允许发给云端"],
        keys: &[],
        auto: true,
    },
    Skill {
        key: QBANK_GENERAL,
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
        features: &["自我介绍、为什么投、优缺点、行为题、职业规划、反问", "配口述稿答案", "照 Rater 规则里「通用题」的工作流，一步撤销", "用 Rater 选的模型写；云端模型要 Seeker 允许发给云端"],
        keys: &[],
        auto: true,
    },
    Skill {
        key: QBANK_JOB,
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
    /// Markdown / text to read or change: the question carries one, or there is a 知识库 (文本工具箱, the engine's txt_*).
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

/// The skill a tool is (a shared one: its first, 书单检索 or the 简历题 SKILL).
#[cfg(test)]
fn by_tool(tool: &str) -> Option<&'static Skill> {
    SKILLS.iter().find(|s| s.tool == tool || (enginekit::is_tool(tool) && s.key == enginekit::skill_of(tool)))
}

/// A skill of a shared tool: its parameter and value (书单检索: kind book; the 简历题 SKILL: category resume).
pub fn selected(key: &str) -> Option<(&'static str, &'static str)> {
    match key {
        BOOKS => Some(("kind", "book")),
        FILMS => Some(("kind", "film")),
        k => qbank::value_of(k).map(|v| (qbank::SELECTOR, v)),
    }
}

/// How a skill is called: its tool, a shared one with its parameter (「pomelo_find_work（kind=book）」).
pub fn call_of(sk: &Skill) -> String {
    match selected(sk.key) {
        Some((k, v)) => format!("{}（{k}={v}）", sk.tool),
        None => sk.tool.to_string(),
    }
}

#[cfg(test)]
pub fn is_tool(name: &str) -> bool {
    by_tool(name).is_some()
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
/// name (`shown`) holds it, else the one whose name it holds (a path written out). Nothing said: the only one.
pub fn pick_file<'a, T>(all: &'a [T], want: &str, is: impl Fn(&T, &str) -> bool, shown: impl Fn(&T) -> &str) -> Picked<'a, T> {
    let want = want.trim();
    if want.is_empty() {
        return if all.len() == 1 { Picked::One(&all[0]) } else { Picked::Unsaid };
    }
    if let Some(t) = all.iter().find(|t| is(t, want)) {
        return Picked::One(t);
    }
    let base = |t: &T| shown(t).rsplit('/').next().unwrap_or("").to_string();
    let tiers: [&dyn Fn(&T) -> bool; 3] = [&|t| base(t) == want, &|t| shown(t).contains(want), &|t| !shown(t).is_empty() && want.contains(shown(t))];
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
    let mut out = super::tools::defined(&super::data::Access::default(), skills, |s| !s.skills.is_empty());
    // the installed engine's tools that go with these skills (enginekit.rs; chat.rs drops the paid ones it can't pay for)
    let keys: Vec<&str> = skills.iter().map(|sk| sk.key).collect();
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
        lines.push("- book：书的作者、国家、类型、出版年（Wikidata、Open Library）");
    }
    if films {
        kinds.push("film");
        lines.push("- film：电影、剧集、动漫的导演、国家、类型、年份（Wikidata、TMDb、Jikan）");
    }
    let mut props = json!({ "kind": { "type": "string", "enum": kinds }, "titles": { "type": "array", "items": { "type": "string" }, "description": "名称（中文名或原名），最多 5 个" } });
    if books {
        props["author"] = s("book：作者（知道的话，帮着分辨同名的）");
    }
    if films {
        props["director"] = s("film：导演（知道的话）");
    }
    json!({ "type": "function", "function": { "name": WORKS_TOOL, "description": format!("按名称查书或影视的信息。补信息、核对推荐的书和片子时用，一次可以查几个。\n{}", lines.join("\n")), "parameters": { "type": "object", "properties": props, "required": ["kind", "titles"] } } })
}

/// The part of the system message about skills (empty when none is offered), from the built-in SKILL.md (tests; a
/// reply uses `instructions_in`). The engine's tools are named as far as the list read has them (enginekit.rs).
#[cfg(test)]
pub fn instructions(skills: &[&Skill], forced: &[String]) -> String {
    let cat = enginekit::known();
    instructions_with(skills, forced, &|name| cat.has(name), &|k| md::default(k).to_string())
}

/// `instructions` with each SKILL.md as I changed it (a reply); the toolboxes' tools (Excel, Word, text, and every tool
/// that changes a file) named as this reply has them (`offered`: depends on its files, the mode, the model, the scene).
pub fn instructions_in(conn: &Connection, skills: &[&Skill], forced: &[String], offered: &[&str]) -> String {
    let cat = enginekit::known();
    instructions_with(skills, forced, &|name| if cat.lands(name) || ["excel_", "word_", "txt_", "image_", "audio_"].iter().any(|p| name.starts_with(p)) { offered.contains(&name) } else { cat.has(name) }, &|k| super::prompts::part(conn, &md::key(k)))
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
    let cat = enginekit::known();
    let writes = carded_names(&cat, "pdf", has);
    let write = if writes.is_empty() { String::new() } else { format!("改 PDF、做新的 PDF 用 {}：改的直接改，这条回答结束时写进文件，用户能一键撤销（在受保护的地方、或工具要先确认时放进确认卡片，工具结果会说）；新做的存到桌面，用户在对话里明确说了文件夹才写 folder。", writes.join("、")) };
    format!("{instead}\n  能用的：{}。file 写附件的文件名，知识库里的写查知识库 view=files 列出的路径。页码一律是原文件的物理页码（第 1 页是文件的第一页，不是印在页上的页码），回答按结果里给的编号标出处。{mathpix}{write}", tools.join("，"))
}

/// An engine's write tools this reply has.
fn carded_names<'a>(cat: &'a enginekit::Catalog, engine: &str, has: &dyn Fn(&str) -> bool) -> Vec<&'a str> {
    cat.tools.iter().filter(|(group, spec)| group == engine && cat.lands(&spec.name) && has(&spec.name)).map(|(_, spec)| spec.name.as_str()).collect()
}

/// 文本工具箱's line: what this reply has of it (`has`).
fn text_line(cat: &enginekit::Catalog, has: &dyn Fn(&str) -> bool) -> String {
    let reads: Vec<&str> = [("txt_info", "txt_info 看编码和信息"), ("txt_outline", "txt_outline 看目录"), ("txt_read", "txt_read 按行号或章节读"), ("txt_find", "txt_find 按字找")].into_iter().filter(|(n, _)| has(n)).map(|(_, t)| t).collect();
    let writes = carded_names(cat, "txt", has);
    if reads.is_empty() && writes.is_empty() {
        return String::new();
    }
    let write = if writes.is_empty() {
        "这次只能读，改不了。".to_string()
    } else {
        format!("改用 {}：每处写原文 old（照读出的原样抄）和新的 new，直接改，这条回答结束时写进文件，用户能一键撤销（在受保护的地方时放进确认卡片，工具结果会说）；check_only 只预览。", writes.join("、"))
    };
    format!("\n  {}。file 写附件的文件名，知识库里的写查知识库 view=files 列出的路径。行号一律是文件里的物理行号。{write}", reads.join("，"))
}

/// Excel 工具箱's line: what this reply has of it (`has`).
fn excel_line(cat: &enginekit::Catalog, has: &dyn Fn(&str) -> bool) -> String {
    let writes = carded_names(cat, "excel", has);
    let reads = has("excel_read");
    if !reads && writes.iter().all(|n| *n == "excel_create") {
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
    let read = if reads { "先 excel_outline 看结构，再按行号 excel_read、按字 excel_find。" } else { "" };
    format!("\n  {read}file 写附件的文件名，知识库里的写查知识库 view=files 列出的路径。行号、列字母一律是文件里的物理位置。{write}{calc}{pages}")
}

/// Word 工具箱's line: what this reply has of it (`has`).
fn word_line(cat: &enginekit::Catalog, has: &dyn Fn(&str) -> bool) -> String {
    let writes = carded_names(cat, "word", has);
    let reads = has("word_read");
    if !reads && writes.iter().all(|n| *n == "word_create") {
        // no document this time: only a new one
        return if has("word_create") { "\n  这次没有 Word 可读，只能用 word_create 新建：存到桌面，用户在对话里明确说了文件夹才写 folder。".into() } else { String::new() };
    }
    let write = if writes.is_empty() {
        "这次只能读，改不了。".to_string()
    } else {
        format!("改用 {}：直接改，这条回答结束时写进文件，用户能一键撤销（文件开着或在受保护的地方时放进确认卡片，工具结果会说）；check_only 只预览。修订、批注署名「{}」。", writes.join("、"), enginekit::AUTHOR)
    };
    let pages = if has("word_pages") { "看排出来的样子用 word_pages（页图）。" } else { "" };
    let read = if reads { "先 word_outline 看结构，再按段落编号 word_read、按字 word_find。" } else { "" };
    format!("\n  {read}file 写附件的文件名，知识库里的写查知识库 view=files 列出的路径。段落编号一律是文件里的物理位置。{write}{pages}")
}

/// What this reply has for the pictures and the recordings attached (`has`): a line each, no skill's of their own.
fn media_lines(cat: &enginekit::Catalog, has: &dyn Fn(&str) -> bool) -> String {
    let make = |engine: &str| {
        let writes = carded_names(cat, engine, has);
        if writes.is_empty() { String::new() } else { format!("出新文件用 {}（原件不动）：存到桌面，用户能一键撤销；用户在对话里明确说了文件夹才写 folder。", writes.join("、")) }
    };
    let named = |tools: &[(&str, &'static str)]| tools.iter().filter(|(n, _)| has(n)).map(|(_, t)| *t).collect::<Vec<_>>().join("，");
    let mut s = String::new();
    let looks = named(&[("image_ocr", "image_ocr 在本机取图里的字"), ("image_find", "image_find 在图里找字"), ("image_crop", "image_crop 放大看局部"), ("image_info", "image_info 看尺寸、拍摄信息和 AI 生成标识")]);
    if !looks.is_empty() {
        s.push_str(&format!("\n- 图片（image_*）：{looks}。file 写附件的文件名。{}", make("image")));
    }
    let hears = named(&[("audio_info", "audio_info 看时长和有没有转好的逐字稿"), ("audio_transcribe", "audio_transcribe 在本机转成逐字稿（不花钱；长的一次转不完，照结果说的接着调）"), ("audio_read", "audio_read 读逐字稿"), ("audio_find", "audio_find 在逐字稿里找")]);
    if !hears.is_empty() {
        s.push_str(&format!("\n- 录音、视频和字幕（audio_*）：{hears}。file 写附件的文件名。{}", make("audio")));
    }
    s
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
    let cat = enginekit::known();
    for sk in skills {
        let tools = match sk.key {
            PDF => pdf_line(has),
            EXCEL => excel_line(&cat, has),
            WORD => word_line(&cat, has),
            TEXT => text_line(&cat, has),
            _ => String::new(),
        };
        if ([PDF, EXCEL, WORD, TEXT].contains(&sk.key) && tools.is_empty()) || (sk.key == WEB && !has(web::TOOL)) {
            continue;
        }
        let (description, body) = md::split(sk.key, &skill_md(sk.key));
        let tool = match sk.key {
            PDF => "pdf_*".to_string(),
            EXCEL => "excel_*".to_string(),
            WORD => "word_*".to_string(),
            TEXT => "txt_*".to_string(),
            _ => selected(sk.key).map_or_else(|| sk.tool.to_string(), |(k, v)| format!("{}，{k}={v}", sk.tool)),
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
    s.push_str(&media_lines(&cat, has));
    let qbank: Vec<String> = skills.iter().filter_map(|sk| qbank::value_of(sk.key).and_then(|v| qbank::category(v).map(|c| format!("category={v} {c}")))).collect();
    if !qbank.is_empty() {
        s.push_str(&format!("\n- 题库（{}：{}）：出的题进确认卡片，确认后才写进 Rater 题库；不要自己在回答里写一整套题代替它。卡片里还没确认的题要改答案：同一个工具加上 replace（编号）和 request。", qbank::TOOL, qbank.join("、")));
    }
    for f in forced.iter().filter_map(|f| skill(f)) {
        s.push_str(&if f.key == WEB {
            format!("\n- 这一条用户要求联网：已经用问题先搜了一次（结果在问题后面）；不够的话换个说法再用 {} 搜。", web::TOOL)
        } else {
            format!("\n- 这一条用户要求用「{}」：先调用 {}，再回答。", f.name, call_of(f))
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

#[cfg(test)]
mod tests;
