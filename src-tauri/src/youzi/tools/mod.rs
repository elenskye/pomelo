//! 柚子's tools: every tool a model may be given is one entry here (`SPECS`, plus the
//! installed engine's, enginekit.rs). An entry says what it is called, its group, its effect (只读 · 自己做 · 提议 · 直接改文件; what is never
//! a tool has no entry: CLAUDE.md「柚子（AI）」), whether it costs money, which switch governs it, who may get it
//! (`Scene`), its skill, how chat.rs runs it (`Handler`) and how its definition is made for this reply (`define`, which
//! also says whether it is offered: hidden modules, the 问我 rules, the question's files…).
//! - What a reply gets goes through `offer` only; chat.rs dispatches a call by its entry (`handler`). The 手册 lists
//!   the same entries (`handbook`), so the two never disagree.
//! - The definitions' texts live with their modules (data.rs, act/, cite.rs, skills/…); entries only point at them.
//! - Every tool is part of a 技能 (`Group`): off in the 手册, none of its tools is offered anywhere but by the MCP (mcp.rs).
//!   Skills (skills/) also decide which of their tools are offered (keys, the question's `Ctx`); a
//!   skill reaches a scene only when its tool's entry lists that scene.
//! - Order is the definitions' order in the request (first set as 1.3 sent them). DevJanitor's 问我 goes last, after its
//!   联网搜索. tests.rs keeps what each of a dozen-odd scenes is offered in snapshots/ (one file a scene, none left over);
//!   they are rewritten only when what is offered is meant to change (docs/testing.md「柚子」).
//! - Every 自己做 / 提议 tool has a field list (`fields`): what it needs from me. A call that leaves out a
//!   required one isn't run: the model is told 「缺：…」 and to ask (问我 when offered, else in its reply), never to
//!   make it up (`missing`); that round doesn't count as a lookup round (chat.rs).
//! - One tool for one family: 记忆本 (`pomelo_memory`), 定时任务 (`pomelo_schedule`) by `action`; the 题库 SKILLs
//!   (`pomelo_qbank`) by `category`; 书单 / 影单检索 (`pomelo_find_work`) by `kind`. That parameter is the entry's
//!   `selector`: its enum holds only what this reply has (a skill that is off, a read-only place), a call outside it
//!   isn't run (`outside`); media checks its real module in data::run. A field that belongs to one action says so (`Field::when`).
//! - Every tool's name starts with pomelo_ (the engine's are its own). Old model names are in `LEGACY`, the only
//!   table of them: 我的技能's ticks, cards, the prompts I changed and a model that still writes one go through it
//!   (`current`, `current_call`, `modern`); cards use `card_name` to preserve stored write operations.

#[cfg(test)]
mod tests;

use super::act;
use super::ask;
use super::assistants::janitor::agent as janitor;
use super::assistants::janitor::backup;
use super::assistants::pub2md::search as pub2md;
use super::assistants::rater::record;
use super::cite;
use super::data;
use super::own;
use super::skills::{self, enginekit, mine, qbank, transcribe, Env, Skill};
use crate::modules::custom::Template;
use rusqlite::Connection;
use serde::Serialize;
use serde_json::Value;

/// Where a model is given tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scene {
    /// A conversation (柚子's page, the 小窗, 速记's 问柚子).
    Chat,
    /// A 定时任务's run: reads, no Pomelo writes, no one to ask.
    Scheduled,
    /// Rater 复盘 · 记录: a conversation that fills its table.
    Record,
    /// DevJanitor's Agent: its own tools, no Pomelo data.
    Janitor,
    /// Pub2MD looking terms up (its own loop, search.rs).
    Pub2md,
    /// Worker (a 委派): reads what it was given, the web and Pomelo's data; no writes, no one to ask.
    Worker,
    /// MCP (mcp.rs): an Agent on this Mac or Muse; the modules' views, 搜索 (by words) and 读整条 only.
    Mcp,
}

impl Scene {
    pub fn label(self) -> &'static str {
        match self {
            Scene::Chat => "对话",
            Scene::Scheduled => "定时任务",
            Scene::Record => "复盘记录",
            Scene::Janitor => "DevJanitor",
            Scene::Pub2md => "Pub2MD",
            Scene::Worker => "Worker",
            Scene::Mcp => "MCP",
        }
    }
}

/// A 技能 as the 手册 lists it: its name, its switch (skills/mod.rs `on`), what a 子对话 ticks. Every tool is part of one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Data,
    Write,
    Search,
    Memory,
    Kb,
    /// 读文件 (Pomelo's own reader).
    Files,
    Schedule,
    Open,
    /// 开子对话, 委派.
    Side,
    Ask,
    /// 书单 / 影单检索.
    Works,
    /// Seeker 资料, the 题库.
    Career,
    // 插件: the engine's tools and outside services
    Web,
    Pdf,
    Office,
    /// ppt_*, txt_*.
    Text,
    /// image_*, audio_*.
    Media,
    /// What makes the rest work (加载工具, reading my own skills): always on, listed nowhere.
    Mine,
    /// The 助手's own (in their own 手册).
    Agent,
}

/// The 手册's order.
pub const GROUPS: [Group; 17] = [
    Group::Data, Group::Write, Group::Search, Group::Memory, Group::Kb, Group::Files, Group::Schedule, Group::Open, Group::Side, Group::Ask, Group::Works, Group::Career,
    Group::Web, Group::Pdf, Group::Office, Group::Text, Group::Media,
];

/// What a 子对话 can tick, in this order. Not 知识库 (the Inbox and the libraries it chose), 记忆本 (its 写记忆 switch), nor
/// 开子对话 and 委派 (the main conversation's).
pub const SIDE_GROUPS: [Group; 14] = [
    Group::Data, Group::Write, Group::Search, Group::Files, Group::Schedule, Group::Open, Group::Ask, Group::Works, Group::Career,
    Group::Web, Group::Pdf, Group::Office, Group::Text, Group::Media,
];

impl Group {
    pub fn label(self) -> &'static str {
        match self {
            Group::Data => "查数据",
            Group::Write => "记和改",
            Group::Search => "搜索和回想",
            Group::Memory => "记忆本",
            Group::Kb => "知识库",
            Group::Files => "读文件",
            Group::Schedule => "定时任务",
            Group::Open => "打开页面",
            Group::Side => "子对话 · 委派",
            Group::Ask => "问我",
            Group::Works => "书影检索",
            Group::Career => "求职资料 · 出题",
            Group::Web => "联网搜索",
            Group::Pdf => "PDF",
            Group::Office => "Word · Excel",
            Group::Text => "PPT · 文本",
            Group::Media => "图片 · 录音",
            Group::Mine => "我的技能",
            Group::Agent => "各助手自己的",
        }
    }

    /// As the switches and a 子对话 store it (the words that meant something else in a 子对话 before 2.2.2 aren't reused:
    /// `OLD_TICKS`).
    pub fn key(self) -> &'static str {
        match self {
            Group::Data => "records",
            Group::Write => "changes",
            Group::Search => "search",
            Group::Memory => "memory",
            Group::Kb => "kb",
            Group::Files => "reader",
            Group::Schedule => "schedule",
            Group::Open => "open",
            Group::Side => "side",
            Group::Ask => "ask",
            Group::Works => "works",
            Group::Career => "career",
            Group::Web => "online",
            Group::Pdf => "pdf",
            Group::Office => "office",
            Group::Text => "text",
            Group::Media => "media",
            Group::Mine => "mine",
            Group::Agent => "agent",
        }
    }

    pub fn of_key(key: &str) -> Option<Group> {
        GROUPS.into_iter().find(|g| g.key() == key)
    }

    /// 插件: from the engine or an outside service (else 内置).
    pub fn plugin(self) -> bool {
        matches!(self, Group::Web | Group::Pdf | Group::Office | Group::Text | Group::Media)
    }
}

/// What a 子对话 ticked before 2.2.2 → today's 技能. 问我 came along with any of them then.
const OLD_TICKS: &[(&str, &[Group])] = &[
    ("data", &[Group::Data, Group::Career, Group::Ask]),
    ("write", &[Group::Write, Group::Career, Group::Ask]),
    ("web", &[Group::Web, Group::Works, Group::Ask]),
    ("files", &[Group::Files, Group::Pdf, Group::Office, Group::Text, Group::Media, Group::Ask]),
];

/// What a 子对话 ticks: 技能 and my own skills.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ticked {
    pub groups: Vec<Group>,
    pub mine: Vec<i64>,
}

impl From<Vec<Group>> for Ticked {
    fn from(groups: Vec<Group>) -> Ticked {
        Ticked { groups, mine: vec![] }
    }
}

/// Stored ticks as today's keys: old ones as what they stood for, once each, in the 手册's order, my own skills last.
pub fn ticks(stored: &[String]) -> Vec<String> {
    let on = |g: &Group| stored.iter().any(|k| k == g.key() || OLD_TICKS.iter().any(|(old, now)| old == k && now.contains(g)));
    let mut out: Vec<String> = SIDE_GROUPS.iter().filter(|g| on(g)).map(|g| g.key().to_string()).collect();
    for k in stored.iter().filter(|k| mine::id_of(k).is_some()) {
        if !out.contains(k) {
            out.push(k.clone());
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    /// Changes nothing.
    Read,
    /// Changes only 柚子's own things (a 复盘 table being filled).
    Own,
    /// A card; nothing happens until I click.
    Propose,
    /// Changes a file itself at the reply's end, with 撤销 on its card (an open or protected one waits for a click:
    /// fileundo.rs).
    Direct,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cost {
    Free,
    /// Needs this Key (paid by it).
    Key(&'static str),
    /// Paid by the call; this rule says when it asks first.
    Asks(&'static str),
}

/// How chat.rs runs a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handler {
    Load,
    /// data.rs: a module's views, a made module's.
    Data,
    Search,
    Read,
    /// act/: into the reply's card.
    Act,
    JanitorInfo,
    Record,
    Ask,
    File,
    Kb,
    Seeker,
    Qbank,
    /// 书单 / 影单检索 (skills::run).
    Lookup,
    Engine,
    JanitorLook,
    JanitorRun,
    JanitorPropose,
    BackupLook,
    /// Run by Pub2MD's own loop, never by a reply.
    Pub2md,
    /// 定时任务 (own.rs).
    Schedule,
    /// 打开页面 (own.rs).
    Open,
    /// 往知识库加: into the reply's card (act/kb.rs).
    KbAdd,
    /// 开子对话: into the reply's card (act/side.rs).
    SideOpen,
    /// 委派 (delegate.rs): a 子代理 starts in the background.
    Delegate,
    /// 翻旧对话 (recall.rs).
    Recall,
    /// 记忆本 (memory.rs).
    Memory,
    /// 读我的技能 (skills/mine.rs).
    Mine,
}

/// One thing a 自己做 / 提议 tool needs from me: its parameter (`a|b`: any of them will do), what it is called, whether
/// the call must have it, how to ask for it, and the actions it is for (`a|b`; empty: all of them).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Field {
    pub name: &'static str,
    pub label: &'static str,
    pub required: bool,
    #[serde(skip_serializing_if = "str::is_empty")]
    pub ask: &'static str,
    #[serde(skip_serializing_if = "str::is_empty")]
    pub when: &'static str,
}

const fn need(name: &'static str, label: &'static str, ask: &'static str) -> Field {
    Field { name, label, required: true, ask, when: "" }
}
const fn may(name: &'static str, label: &'static str) -> Field {
    Field { name, label, required: false, ask: "", when: "" }
}

impl Field {
    /// Only for these actions (`a|b`).
    const fn on(mut self, when: &'static str) -> Field {
        self.when = when;
        self
    }
}

/// The parameter that picks what a merged tool does.
pub const ACTION: &str = "action";

/// What `define` gets: this reply's access, scene, situation and the skills it has.
pub struct Offering<'a> {
    pub access: &'a data::Access,
    pub situation: &'a Situation,
    pub skills: &'a [&'static Skill],
    /// My skills in use this reply.
    pub mine: &'a [mine::Mine],
    /// Some module or made module has a tool (else no searching and no writing either).
    any: bool,
}

pub struct Spec {
    pub name: &'static str,
    /// Its name in Chinese (the 手册).
    pub label: &'static str,
    pub group: Group,
    pub effect: Effect,
    pub cost: Cost,
    /// The switch that governs it (发给云端, hidden), as the 手册 names it.
    pub gate: Option<&'static str>,
    pub scenes: &'static [Scene],
    /// The skills it belongs to (keys of skills::SKILLS; 书单 and 影单检索 share one tool, so do the three 题库 SKILLs).
    pub skills: &'static [&'static str],
    /// A merged tool's parameter that picks what it does (`action`, `category`, `kind`): its enum is what this reply has.
    pub selector: Option<&'static str>,
    pub handler: Handler,
    /// What it needs from me (自己做 / 提议; tests.rs checks every one has a list).
    pub fields: &'static [Field],
    /// Its definition for this reply; None = not offered this time.
    define: fn(&Offering) -> Option<Value>,
}

const CHAT: &[Scene] = &[Scene::Chat, Scene::Scheduled, Scene::Record];
/// Reads Worker has too (Pomelo's data, files, the toolboxes' 列出 and 读).
const READS: &[Scene] = &[Scene::Chat, Scene::Scheduled, Scene::Record, Scene::Worker];
/// The modules' views, 搜索 and 读整条: what READS has, and the MCP.
const MODULE_READS: &[Scene] = &[Scene::Chat, Scene::Scheduled, Scene::Record, Scene::Worker, Scene::Mcp];
const WRITES: &[Scene] = &[Scene::Chat, Scene::Record];
const ANYWHERE: &[Scene] = &[Scene::Chat, Scene::Scheduled, Scene::Record, Scene::Janitor, Scene::Worker];
const JANITOR: &[Scene] = &[Scene::Janitor];
/// A conversation only (no 定时任务, no 复盘记录).
const MAIN: &[Scene] = &[Scene::Chat];
/// The PDF 工具箱 (all the engine's): not for a 定时任务 (it has no files of its own); Worker's free ones.
/// 联网搜索 (the engine's web_* tools; web_tavily stands for the old pomelo_web_search): wherever it was.
const WEB_SCENES: &[Scene] = ANYWHERE;
const PDF_SCENES: &[Scene] = &[Scene::Chat, Scene::Record, Scene::Worker];
/// Excel 工具箱, Word 工具箱 and 文本工具箱 (the engine's excel_*, word_*, txt_*): a 定时任务 too (its cards wait in
/// its conversation); Worker reads only (`enginekit::Offer::writes`).
const EXCEL_SCENES: &[Scene] = READS;

const fn spec(name: &'static str, label: &'static str, group: Group, effect: Effect, scenes: &'static [Scene], handler: Handler, define: fn(&Offering) -> Option<Value>) -> Spec {
    Spec { name, label, group, effect, cost: Cost::Free, gate: None, scenes, skills: &[], selector: None, handler, fields: &[], define }
}

impl Spec {
    const fn gate(mut self, g: &'static str) -> Spec {
        self.gate = Some(g);
        self
    }
    const fn skills(mut self, k: &'static [&'static str]) -> Spec {
        self.skills = k;
        self
    }
    const fn selector(mut self, p: &'static str) -> Spec {
        self.selector = Some(p);
        self
    }
    const fn fields(mut self, f: &'static [Field]) -> Spec {
        self.fields = f;
        self
    }
}

// the field lists (the parameters' names as their definitions have them)
const F_WRITE_ENTRY: &[Field] = &[need(ACTION, "做什么", ""), need("amount", "金额", "问多少钱").on("add"), may("flow", "收入还是支出").on("add|edit"), may("kind", "分类").on("add|edit"), may("day", "日期").on("add|edit"), may("currency", "币种").on("add|edit"), may("note", "备注").on("add|edit"), may("object","对象"), may("name","固定名称"), may("rule","周期"), may("next_day","下次日期"), may("stopped","停用"), may("refund_of","原支出"), may("end_day","结束日"), need("id|find|on|was", "哪一笔", "问是哪天、多少钱的那笔").on("edit"), may("amount", "新金额").on("edit")];
const F_SET_BALANCE: &[Field] = &[need("account", "账户", ""), need("amount", "余额", "问现在余额多少"), may("day", "日期")];
const F_WRITE_TASK: &[Field] = &[need(ACTION, "做什么", ""), may("object", "任务、目标、分组还是记录"), need("name", "叫什么", "").on("add"), may("name", "新名称").on("edit"), need("id|find", "哪一个", "").on("edit|done|undone|log|skip"), may("group|goal", "放在哪").on("add|edit"), may("parent", "上一层任务").on("add"), may("start_date|due_date", "日期").on("add|edit"), may("done_date", "哪天完成").on("add|edit"), may("note|link", "内容、链接").on("add|edit"), may("type|repeat|repeat_total|repeat_done|repeat_start|target|unit", "重复 / 打卡 / 进度").on("add|edit"), may("status|review", "目标的状态、复盘").on("add|edit"), may("amount", "记多少").on("log"), may("day", "哪天").on("done|undone|log|edit"), may("clear", "清空什么").on("edit")];
const F_WRITE_JOB: &[Field] = &[need(ACTION, "做什么", ""), need("company", "公司", "").on("add"), may("company", "新公司").on("edit"), may("position", "岗位").on("add|edit"), may("status", "走到哪一步").on("add|edit"), may("day", "日期").on("add|edit"), may("channel", "渠道").on("add|edit"), may("location", "城市").on("add|edit"), may("note", "备注").on("add|edit"), may("new_note", "替换备注").on("edit"), may("link","链接"), may("undo","撤掉步骤").on("edit"), may("follow_up","跟进").on("edit"), need("id|job", "哪一条投递", "").on("edit")];
const F_WRITE_WORK: &[Field] = &[need(ACTION, "做什么", ""), need("kind", "书、影视还是游戏", ""), need("title", "名称", "").on("add"), may("title", "新名称").on("edit"), need("id|find", "哪一个", "").on("edit"), may("status", "想 / 在 / 完").on("add|edit"), may("rating", "星").on("add|edit"), may("year", "年份").on("add|edit"), may("creator|platform", "作者 / 导演 / 平台").on("add|edit"), may("country", "国家").on("add|edit"), may("type", "类型").on("add|edit"), may("note", "备注").on("add|edit"), may("again_add|again", "重读 / 重看 / 二周目").on("add|edit"), may("clear", "清空什么").on("edit")];
const F_FINISH_LESSON: &[Field] = &[may("id","编号"), may("status","状态"), may("note","备注"), may("course", "课程"), may("lesson", "哪一节")];
const F_WRITE_TRIP: &[Field] = &[need(ACTION, "做什么", ""), need("name", "去哪、几天", "").on("add"), may("name", "新名称").on("edit"), may("depart_on", "出发日期").on("add|edit"), may("template", "模板").on("add"), may("id","编号").on("edit"), may("note","备注").on("add"), need("add|pack|unpack|note|name|depart_on", "改什么", "").on("edit"), may("trip", "哪次出行").on("edit")];
const F_WRITE_NOTE: &[Field] = &[need(ACTION, "做什么", ""), need("content", "内容", "").on("add"), may("pinned","置顶").on("add"), need("id|find", "哪条笔记", "").on("edit"), need("content|new|pinned", "改成什么", "").on("edit"), may("old", "原文").on("edit")];
const F_WRITE_ARTICLE: &[Field] = &[need(ACTION, "做什么", ""), need("content", "全文", "").on("add"), need("id|find", "哪篇", "").on("edit"), may("pinned","置顶").on("add"), may("archived","归档").on("add"), need("content|new|append|pinned|archived|restore", "改什么", "").on("edit"), may("old", "原文").on("edit"), may("after", "接在哪段后").on("edit")];
const F_WRITE_BOOKMARK: &[Field] = &[need(ACTION, "做什么", ""), may("object", "网址还是文件夹"), need("url|title", "网址，或文件夹的名称", "").on("add"), may("title|url", "新名称、新网址").on("edit"), need("id|find", "哪一个", "").on("edit"), may("folder", "放在哪个文件夹").on("add|edit"), may("home", "放首页").on("add|edit"), may("clear", "移到最外层").on("edit")];
const F_WRITE_DAY: &[Field] = &[need(ACTION,"做什么",""), need("name","名称","").on("add"), need("date","日期","").on("add"), need("id|find","哪个日子","").on("edit"), may("name","新名称").on("edit"), may("date","新日期").on("edit"), may("kind","类型"), may("repeat","重复"), may("remind","提醒"), may("note","备注"), may("pinned","置顶"), may("ideas","点子"), may("gifts","礼物"), may("add_idea","追加点子"), may("add_gift","追加礼物")];
const F_WRITE_ITEM: &[Field] = &[need(ACTION,"做什么",""), need("module","模块名",""), need("id|find","哪一条","").on("edit"), may("object","对象"), may("name","名称"), may("fields","字段"), may("course","课程"), may("title","标题"), may("code","编号"), may("kind","类型"), may("status","状态"), may("finished_month","完成月份"), may("note","备注")];
const F_DELETE: &[Field] = &[need("kind", "删哪一种", ""), may("in", "范围"), may("where", "条件"), may("items", "逐条点名")];
const F_REVIEW: &[Field] = &[need("items", "问了什么", ""), may("form", "形式"), may("result", "结果"), may("feedback", "反馈"), may("thoughts", "自己的判断")];
const F_TRASH: &[Field] = &[need("items", "移哪些", "")];
const F_COMMAND: &[Field] = &[need("command", "命令", ""), need("what", "做什么", ""), need("deletes", "会删掉什么", ""), need("recoverable", "能不能恢复", "")];
const F_RULE: &[Field] = &[need("name", "叫什么", ""), need("path", "在哪", ""), need("recognize", "怎么认出来", ""), need("rebuild", "删了怎么重建", "")];
const F_MOVE: &[Field] = &[need("items", "改名或挪哪些", "")];
const F_QBANK: &[Field] = &[need("category", "哪类题", ""), may("request", "要什么题"), may("count", "几道"), may("materials", "哪些经历").on("resume"), may("job", "哪个岗位").on("job")];
const F_SCHEDULE: &[Field] = &[
    need(ACTION, "做什么", ""),
    need("name", "名称", "").on("add"),
    need("every", "多久一次", "问每天、每周几还是每月几号").on("add"),
    need("at", "几点", "问几点，给 08:00、20:00 这样的选项或用填空题").on("add"),
    need("prompt", "到点做什么", "").on("add"),
    need("id", "哪个定时任务", "先用 action=list 认编号").on("edit|delete"),
    may("name", "名称").on("edit"),
    may("every|day|month|at", "什么时候").on("edit"),
    may("prompt", "到点做什么").on("edit"),
    may("profile", "预设").on("add|edit"),
    may("into", "写进哪个子对话").on("add|edit"),
    may("enabled", "开关").on("edit"),
];
const F_OPEN: &[Field] = &[need("page", "打开哪里", ""), may("find", "哪一条"), may("month", "哪个月")];
const F_MEMORY: &[Field] = &[
    need(ACTION, "做什么", ""),
    need("group", "哪个组", "").on("add"),
    need("content", "记什么", "").on("add"),
    need("content", "合并成什么", "").on("merge"),
    need("id", "哪一条", "").on("edit|move|delete"),
    need("ids", "哪几条", "").on("merge"),
    need("layer", "常驻还是档案", "").on("move"),
    may("content", "改成什么").on("edit"),
    may("group", "换到哪个组").on("edit"),
    may("group", "哪个组").on("merge"),
];
const F_SIDE_OPEN: &[Field] = &[need("name|template", "名字", "问这个子对话叫什么"), may("prompt", "提示词"), may("template", "从哪个模板开")];
const F_DELEGATE: &[Field] = &[need("agent", "交给谁", ""), need("task", "做什么", ""), may("text", "材料"), may("files", "文件"), may("to", "译成什么语言")];
const F_KB_ADD: &[Field] = &[need("folder|url", "文件夹或网页", "问要加哪个文件夹或网页"), may("library", "加到哪个库")];

fn module(o: &Offering, key: &str) -> Option<Value> {
    o.access.offered().into_iter().find(|m| m.key == key).map(data::definition)
}
fn made(o: &Offering, t: Template) -> Option<Value> {
    (!o.access.made_offered(t).is_empty()).then(|| data::made_definition(t))
}
fn act_of(o: &Offering, tool: &str) -> Option<Value> {
    o.any.then(|| act::definition(tool, o.access)).flatten()
}
/// The tool of these skills, as far as this reply has them (a merged tool's selector lists only those).
fn skill_of(o: &Offering, keys: &[&str]) -> Option<Value> {
    let have: Vec<&Skill> = o.skills.iter().filter(|s| keys.contains(&s.key)).copied().collect();
    skills::definition(&have)
}
/// 记忆本: only where it is written (its groups are known then).
fn memo(o: &Offering) -> Option<Value> {
    o.situation.memo_groups.as_ref().map(|g| super::memory::definition(g))
}
fn janitor_tool(name: &str) -> Option<Value> {
    janitor::tools().into_iter().find(|t| t["function"]["name"] == name)
}

const TAVILY: Cost = Cost::Key("Tavily API Key");
const MATHPIX: Cost = Cost::Asks("Mathpix：一次超过 $3 或 24 小时合计超过 $20 先问");
const TRANSCRIPTION: Cost = Cost::Asks("百炼或 OpenAI：每次先问");

pub mod load;

pub const SPECS: &[Spec] = &[
    spec(load::TOOL, "加载工具", Group::Mine, Effect::Read, &[Scene::Chat, Scene::Scheduled, Scene::Worker], Handler::Load, |_| Some(load::definition(""))),
    // the modules' views (data.rs MODULES' order)
    spec("pomelo_todo", "一步一步", Group::Data, Effect::Read, MODULE_READS, Handler::Data, |o| module(o, "todo")).gate("一步一步"),
    spec(data::MEDIA_TOOL, "书影游", Group::Data, Effect::Read, MODULE_READS, Handler::Data, |o| data::media_definition(o.access)).gate("摸鱼读读 · 好奇看看 · 玩物有志").selector("kind"),
    spec("pomelo_drawing", "随意画画", Group::Data, Effect::Read, MODULE_READS, Handler::Data, |o| module(o, "drawing")).gate("随意画画"),
    spec("pomelo_packing", "出门走走", Group::Data, Effect::Read, MODULE_READS, Handler::Data, |o| module(o, "packing")).gate("出门走走"),
    spec("pomelo_finance", "钱来钱往", Group::Data, Effect::Read, MODULE_READS, Handler::Data, |o| module(o, "finance")).gate("钱来钱往"),
    spec("pomelo_jobs", "投石问路", Group::Data, Effect::Read, MODULE_READS, Handler::Data, |o| module(o, "jobs")).gate("投石问路"),
    spec("pomelo_notes", "念念不忘", Group::Data, Effect::Read, MODULE_READS, Handler::Data, |o| module(o, "notes")).gate("念念不忘"),
    spec("pomelo_articles", "见字如面", Group::Data, Effect::Read, MODULE_READS, Handler::Data, |o| module(o, "articles")).gate("见字如面"),
    spec("pomelo_days", "来日方长", Group::Data, Effect::Read, MODULE_READS, Handler::Data, |o| module(o, "days")).gate("来日方长"),
    spec("pomelo_bookmarks", "一网打尽", Group::Data, Effect::Read, MODULE_READS, Handler::Data, |o| module(o, "bookmarks")).gate("一网打尽"),
    spec(data::LISTS_TOOL, "五花八门", Group::Data, Effect::Read, MODULE_READS, Handler::Data, |o| made(o, Template::List)).gate("五花八门"),
    spec(data::PROGRESS_TOOL, "循序渐进", Group::Data, Effect::Read, MODULE_READS, Handler::Data, |o| made(o, Template::Progress)).gate("循序渐进"),
    spec(cite::SEARCH, "搜索", Group::Search, Effect::Read, MODULE_READS, Handler::Search, |o| o.any.then(|| cite::search_tool(o.access))).gate("各模块"),
    spec(super::recall::TOOL, "翻旧对话", Group::Search, Effect::Read, MAIN, Handler::Recall, |_| Some(super::recall::tool())),
    spec(cite::READ, "读整条", Group::Search, Effect::Read, MODULE_READS, Handler::Read, |o| o.any.then(cite::read_tool)).gate("各模块"),
    // act/ (ACTS' order)
    spec("pomelo_write_entry", "记 / 改收支", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, "pomelo_write_entry")).gate("钱来钱往 · 收支").fields(F_WRITE_ENTRY).selector(ACTION),
    spec(act::SET_BALANCE, "更新余额", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, act::SET_BALANCE)).gate("钱来钱往 · 资产").fields(F_SET_BALANCE),
    spec("pomelo_write_task", "新 / 改待办", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, "pomelo_write_task")).gate("一步一步").fields(F_WRITE_TASK).selector(ACTION),
    spec("pomelo_write_job", "新 / 改投递", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, "pomelo_write_job")).gate("投石问路").fields(F_WRITE_JOB).selector(ACTION),
    spec("pomelo_write_work", "新 / 改书影游", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, "pomelo_write_work")).gate("摸鱼读读 · 好奇看看 · 玩物有志").fields(F_WRITE_WORK).selector(ACTION),
    spec(act::FINISH_LESSON, "更新画画课节", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, act::FINISH_LESSON)).gate("随意画画").fields(F_FINISH_LESSON),
    spec("pomelo_write_trip", "新 / 改出行", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, "pomelo_write_trip")).gate("出门走走").fields(F_WRITE_TRIP).selector(ACTION),
    spec("pomelo_write_note", "记 / 改笔记", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, "pomelo_write_note")).gate("念念不忘").fields(F_WRITE_NOTE).selector(ACTION),
    spec("pomelo_write_article", "写 / 改文章", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, "pomelo_write_article")).gate("见字如面").fields(F_WRITE_ARTICLE).selector(ACTION),
    spec(act::bookmarks::TOOL, "收 / 改网址", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, act::bookmarks::TOOL)).gate("一网打尽").fields(F_WRITE_BOOKMARK).selector(ACTION),
    spec(act::days::TOOL, "记 / 改日子", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, act::days::TOOL)).gate("来日方长").fields(F_WRITE_DAY).selector(ACTION),
    spec(act::made::TOOL, "记 / 改条目", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, act::made::TOOL)).gate("五花八门 · 循序渐进").fields(F_WRITE_ITEM).selector(ACTION),
    spec(act::delete::TOOL, "删除", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, act::delete::TOOL)).gate("各模块").fields(F_DELETE),
    // DevJanitor's results: not when hidden, to the cloud only when allowed
    spec(janitor::INFO, "DevJanitor 的扫描结果", Group::Data, Effect::Read, READS, Handler::JanitorInfo, |o| {
        let a = o.access;
        (!a.hidden.iter().any(|h| h == janitor::MODULE) && (!a.cloud || a.cloud_allowed.iter().any(|x| x == janitor::MODULE))).then(janitor::info_tool)
    })
    .gate("DevJanitor"),
    spec(record::TOOL, "填复盘表", Group::Agent, Effect::Own, &[Scene::Record], Handler::Record, |_| Some(record::tool())).fields(F_REVIEW),
    // a cloud model, someone there to answer
    spec(mine::TOOL, "读我的技能", Group::Mine, Effect::Read, &[Scene::Chat, Scene::Scheduled], Handler::Mine, |o| (!o.mine.is_empty()).then(mine::tool)),
    spec(ask::TOOL, "问我", Group::Ask, Effect::Read, &[Scene::Chat, Scene::Janitor], Handler::Ask, |o| (o.access.cloud && !o.situation.unattended).then(ask::tool)),
    spec(janitor::LOOK, "看磁盘", Group::Agent, Effect::Read, JANITOR, Handler::JanitorLook, |_| janitor_tool(janitor::LOOK)),
    spec(janitor::RUN, "跑只读命令", Group::Agent, Effect::Read, JANITOR, Handler::JanitorRun, |_| janitor_tool(janitor::RUN)),
    spec(janitor::TRASH, "移到废纸篓", Group::Agent, Effect::Propose, JANITOR, Handler::JanitorPropose, |_| janitor_tool(janitor::TRASH)).fields(F_TRASH),
    spec(janitor::COMMAND, "跑命令", Group::Agent, Effect::Propose, JANITOR, Handler::JanitorPropose, |_| janitor_tool(janitor::COMMAND)).fields(F_COMMAND),
    spec(janitor::RULE, "加进一键清理", Group::Agent, Effect::Propose, JANITOR, Handler::JanitorPropose, |_| janitor_tool(janitor::RULE)).fields(F_RULE),
    spec(backup::look::BACKUP, "看备份", Group::Agent, Effect::Read, JANITOR, Handler::BackupLook, |_| janitor_tool(backup::look::BACKUP)),
    spec(backup::cards::MOVE, "在硬盘上改名或挪", Group::Agent, Effect::Propose, JANITOR, Handler::JanitorPropose, |_| janitor_tool(backup::cards::MOVE)).fields(F_MOVE),
    // skills (SKILLS' order; the PDF 工具箱's are the engine's)
    spec(skills::WORKS_TOOL, "书单 · 影单检索", Group::Works, Effect::Read, CHAT, Handler::Lookup, |o| skill_of(o, &[skills::BOOKS, skills::FILMS])).skills(&[skills::BOOKS, skills::FILMS]).selector("kind"),
    spec(skills::files::TOOL, "读文件", Group::Files, Effect::Read, READS, Handler::File, |o| skill_of(o, &[skills::FILES])).skills(&[skills::FILES]),
    spec(skills::KB_TOOL, "查知识库", Group::Kb, Effect::Read, CHAT, Handler::Kb, |o| skill_of(o, &[skills::KB])).skills(&[skills::KB]).gate("知识库的文件夹"),
    spec(act::kb::TOOL, "往知识库加", Group::Kb, Effect::Propose, MAIN, Handler::KbAdd, |_| Some(act::kb::definition())).fields(F_KB_ADD),
    spec(act::side::TOOL, "开子对话", Group::Side, Effect::Propose, MAIN, Handler::SideOpen, |_| Some(act::side::definition())).fields(F_SIDE_OPEN),
    spec(super::delegate::TOOL, "委派", Group::Side, Effect::Own, MAIN, Handler::Delegate, |_| Some(super::delegate::definition())).fields(F_DELEGATE),
    // 记忆本 (memory.rs): where it is written (the main conversation, a 子对话 with 写记忆)
    spec(super::memory::TOOL, "记忆本", Group::Memory, Effect::Own, MAIN, Handler::Memory, memo).fields(F_MEMORY).selector(ACTION),
    // 自己做 (own.rs): a conversation only
    spec(own::SCHEDULE, "定时任务", Group::Schedule, Effect::Own, MAIN, Handler::Schedule, |_| Some(own::definition())).fields(F_SCHEDULE).selector(ACTION),
    spec(own::OPEN, "打开页面", Group::Open, Effect::Own, MAIN, Handler::Open, |o| Some(own::open_definition(o.access))).fields(F_OPEN).gate("隐藏的模块；芝麻开门不开"),
    spec(skills::SEEKER_TOOL, "Seeker 资料", Group::Career, Effect::Read, READS, Handler::Seeker, |o| skill_of(o, &[skills::SEEKER])).skills(&[skills::SEEKER]).gate("Seeker"),
    spec(qbank::TOOL, "出面试题", Group::Career, Effect::Propose, WRITES, Handler::Qbank, |o| skill_of(o, &qbank::SKILLS)).skills(&qbank::SKILLS).gate("Seeker · Rater").fields(F_QBANK).selector(qbank::SELECTOR),
    // Pub2MD's term lookup (its own loop)
    spec(pub2md::SEARCH_TERMS, "查术语", Group::Agent, Effect::Read, &[Scene::Pub2md], Handler::Pub2md, |_| pub2md::definition(pub2md::SEARCH_TERMS)),
    spec(pub2md::FETCH_PAGE, "读网页", Group::Agent, Effect::Read, &[Scene::Pub2md], Handler::Pub2md, |_| pub2md::definition(pub2md::FETCH_PAGE)),
];

pub fn spec_of(name: &str) -> Option<&'static Spec> {
    SPECS.iter().find(|s| s.name == name)
}

/// A switch (发给云端, a hidden module, …) governs what this tool sees, or it isn't a tool any more. The engine's: its file may be the
/// 知识库's (data/queries.rs `from_files` says which).
pub fn gated(name: &str) -> bool {
    spec_of(name).is_none_or(|s| s.gate.is_some())
}

/// How a call is run: its entry's, or the engine's for an engine tool; None = no such tool.
pub fn handler(name: &str) -> Option<Handler> {
    spec_of(name).map(|s| s.handler).or_else(|| enginekit::is_tool(name).then_some(Handler::Engine))
}

/// What a call does (an engine tool only reads); None = no such tool.
pub fn effect(name: &str) -> Option<Effect> {
    spec_of(name).map(|s| s.effect).or_else(|| enginekit::is_tool(name).then_some(if enginekit::writes(name) { Effect::Direct } else { Effect::Read }))
}

/// The call came to something by itself (done, or put in a card): a reply with it isn't empty though it says nothing.
pub fn acted(name: &str, state: &str) -> bool {
    state == own::DONE || (state == "ok" && (effect(name) == Some(Effect::Propose) || matches!(handler(name), Some(Handler::Ask | Handler::Delegate | Handler::Record))))
}

/// Shows as its own card, not as 「查了」 (a proposal that didn't make it does, but for act/'s): saved with the reply for
/// the next requests only (context.rs `with_lookups`).
pub fn silent(name: &str, state: &str) -> bool {
    match handler(name) {
        Some(Handler::Act | Handler::Ask) => true,
        Some(Handler::JanitorPropose | Handler::KbAdd | Handler::SideOpen | Handler::Delegate) => state == "ok",
        _ => false,
    }
}

/// Saved with the reply: all but questions to me (in its text) and calls with something missing (柚子 asks then).
pub fn kept(name: &str, state: &str) -> bool {
    handler(name) != Some(Handler::Ask) && state != super::chat::MISSING
}

/// A call's arguments say it (an empty text or list doesn't).
fn present(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::String(t) => !t.trim().is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
        _ => true,
    }
}

/// The internal write operation supplies the action, including for calls under a legacy name.
pub fn unsupported_act(tool: &str, args: &Value) -> Result<(), String> {
    let Some(s) = spec_of(current(tool)).filter(|s| s.handler == Handler::Act) else { return Ok(()) };
    let picked = renamed(tool).map_or_else(|| args[ACTION].as_str().unwrap_or("").trim(), |r| r.with.1);
    let unsupported: Vec<&str> = args.as_object().into_iter().flatten().filter(|(k, v)| {
        present(v) && k.as_str() != "replace" && !s.fields.iter().any(|f| (f.when.is_empty() || f.when.split('|').any(|w| w == picked)) && f.name.split('|').any(|name| name == k.as_str()))
    }).map(|(k, _)| k.as_str()).collect();
    if unsupported.is_empty() { Ok(()) } else { Err(format!("不支持的参数：{}。请按工具的 action 和字段重新调用。", unsupported.join("、"))) }
}

/// How a 「缺」 answer starts.
pub const MISSING: &str = "缺：";

/// The required fields a call leaves out, as the model is told (None: nothing missing, or its arguments aren't an
/// object: its own check says so). `can_ask`: 问我 is offered this reply.
pub fn missing(name: &str, arguments: &str, can_ask: bool) -> Option<String> {
    let s = spec_of(name)?;
    let args: Value = act::record::aliased(name, serde_json::from_str(arguments).ok().filter(Value::is_object)?);
    // a field of one action counts only for that action
    let picked = args[s.selector.unwrap_or(ACTION)].as_str().map(str::trim).unwrap_or("");
    let applies = |f: &&Field| f.when.is_empty() || f.when.split('|').any(|w| w == picked);
    let mut left: Vec<(&str, &str)> = s.fields.iter().filter(applies).filter(|f| f.required && !f.name.split('|').any(|k| present(&args[k]))).map(|f| (f.label, f.ask)).collect();
    // 「换成空的」 is a value: what `old` names goes
    if present(&args["old"]) && args["new"].is_string() {
        left.retain(|(l, _)| !matches!(*l, "改成什么" | "改什么"));
    }
    left.extend(also_needed(name, &args));
    if left.is_empty() {
        return None;
    }
    let labels = left.iter().map(|(l, _)| *l).collect::<Vec<_>>().join("、");
    let hints: Vec<&str> = left.iter().map(|(_, a)| *a).filter(|a| !a.is_empty()).collect();
    let hint = if hints.is_empty() { String::new() } else { format!("（{}）", hints.join("；")) };
    Some(if can_ask {
        format!("{MISSING}{labels}\n这次没有调用\n- 对方没说的、你拿不准的，先用 {} 问清楚{hint}，不要自己编\n- 问到了再调用一次", ask::TOOL)
    } else {
        format!("{MISSING}{labels}\n这次没有调用\n- 在回复里直接问对方{hint}，不要自己编\n- 对方答了再调用")
    })
}

/// What a call needs beyond its field list, by what else it says (label, how to ask): a new 定时任务 every week / month /
/// year needs its day.
fn also_needed(name: &str, args: &Value) -> Vec<(&'static str, &'static str)> {
    let every = args["every"].as_str().map(str::trim);
    if name == own::SCHEDULE && args[ACTION] == "add" && matches!(every, Some("week" | "month" | "year")) && !present(&args["day"]) {
        return vec![("哪天", "问每周几还是每月几号")];
    }
    vec![]
}

/// A merged tool called with what this reply doesn't have (a skill that is off): its selector's value isn't in the
/// enum it was offered with (`offered`: this round's definitions). None: fine, or not a merged tool.
pub fn outside(name: &str, arguments: &str, offered: &[Value]) -> Option<String> {
    let key = spec_of(name)?.selector?;
    let args: Value = serde_json::from_str(arguments).ok()?;
    let given = args[key].as_str()?.trim();
    let def = offered.iter().find(|t| t["function"]["name"] == name)?;
    let allowed: Vec<&str> = def["function"]["parameters"]["properties"][key]["enum"].as_array()?.iter().filter_map(Value::as_str).collect();
    (!allowed.contains(&given)).then(|| format!("没有调用：{key} 这次只能是 {}（「{given}」这次没有）。", allowed.join(" / ")))
}

// ---------- old names ----------

/// A tool's name before 2.1.4 and what it is now: the tool, and for a merged one the selector's value it stands for.
pub struct Renamed {
    pub old: &'static str,
    pub new: &'static str,
    /// (selector, value); ("", "") for a plain rename.
    pub with: (&'static str, &'static str),
}

const fn was(old: &'static str, new: &'static str, key: &'static str, value: &'static str) -> Renamed {
    Renamed { old, new, with: (key, value) }
}

/// Every old name, the only table of them: 我的技能's ticks, the cards that kept an old name, the prompts I changed, the mock
/// model and a model that still writes one go through it. MCP accepts the old media names too; card_name preserves stored write operations.
pub const LEGACY: &[Renamed] = &[
    was(act::ADD_ENTRY, "pomelo_write_entry", ACTION, "add"),
    was(act::EDIT_ENTRY, "pomelo_write_entry", ACTION, "edit"),
    was(act::ADD_TASK, "pomelo_write_task", ACTION, "add"),
    was(act::EDIT_TASK, "pomelo_write_task", ACTION, "edit"),
    was(act::ADD_JOB, "pomelo_write_job", ACTION, "add"),
    was(act::EDIT_JOB, "pomelo_write_job", ACTION, "edit"),
    was(act::ADD_WORK, "pomelo_write_work", ACTION, "add"),
    was(act::EDIT_WORK, "pomelo_write_work", ACTION, "edit"),
    was(act::ADD_TRIP, "pomelo_write_trip", ACTION, "add"),
    was(act::EDIT_TRIP, "pomelo_write_trip", ACTION, "edit"),
    was(act::ADD_NOTE, "pomelo_write_note", ACTION, "add"),
    was(act::EDIT_NOTE, "pomelo_write_note", ACTION, "edit"),
    was(act::ADD_ARTICLE, "pomelo_write_article", ACTION, "add"),
    was(act::EDIT_ARTICLE, "pomelo_write_article", ACTION, "edit"),
    was("pomelo_books", data::MEDIA_TOOL, "kind", "books"),
    was("pomelo_films", data::MEDIA_TOOL, "kind", "films"),
    was("pomelo_games", data::MEDIA_TOOL, "kind", "games"),
    was("memory_add", super::memory::TOOL, ACTION, "add"),
    was("memory_edit", super::memory::TOOL, ACTION, "edit"),
    was("memory_merge", super::memory::TOOL, ACTION, "merge"),
    was("memory_move", super::memory::TOOL, ACTION, "move"),
    was("memory_delete", super::memory::TOOL, ACTION, "delete"),
    was("memory_find", super::memory::TOOL, ACTION, "find"),
    was("memory_tidy", super::memory::TOOL, ACTION, "tidy"),
    was("pomelo_schedules", own::SCHEDULE, ACTION, "list"),
    was("pomelo_schedule_add", own::SCHEDULE, ACTION, "add"),
    was("pomelo_schedule_edit", own::SCHEDULE, ACTION, "edit"),
    was("pomelo_schedule_delete", own::SCHEDULE, ACTION, "delete"),
    was("pomelo_qbank_resume", qbank::TOOL, qbank::SELECTOR, "resume"),
    was("pomelo_qbank_general", qbank::TOOL, qbank::SELECTOR, "general"),
    was("pomelo_qbank_job", qbank::TOOL, qbank::SELECTOR, "job"),
    was("pomelo_find_book", skills::WORKS_TOOL, "kind", "book"),
    was("pomelo_find_film", skills::WORKS_TOOL, "kind", "film"),
    was("talk_recall", super::recall::TOOL, "", ""),
    was("talk_side_open", act::side::TOOL, "", ""),
    was("search_terms", pub2md::SEARCH_TERMS, "", ""),
    was("fetch_page", pub2md::FETCH_PAGE, "", ""),
    was(skills::web::OLD_TOOL, skills::web::TOOL, "", ""),
    was("word_check", "word_count", "", ""),
];

pub fn renamed(name: &str) -> Option<&'static Renamed> {
    LEGACY.iter().find(|r| r.old == name)
}

/// A card stores its internal operation; only other legacy names are normalized when reading it.
pub fn card_name(name: &str) -> &str {
    if act::is_act(name) { name } else { current(name) }
}

/// Resolve the model-facing write selector back to the stored operation.
pub fn write_operation<'a>(name: &'a str, arguments: &str) -> Option<&'a str> {
    if matches!(name, act::days::TOOL | act::made::TOOL) {
        let args: Value = serde_json::from_str(arguments).ok()?;
        return matches!(args[ACTION].as_str(), Some("add" | "edit")).then_some(name);
    }
    if act::is_act(name) {
        return Some(name);
    }
    let args: Value = serde_json::from_str(arguments).ok()?;
    LEGACY.iter().find(|r| r.new == name && act::is_act(r.old) && args[ACTION].as_str().is_some_and(|a| a.trim() == r.with.1)).map(|r| r.old)
}

/// A tool's name as it is now.
pub fn current(name: &str) -> &str {
    renamed(name).map_or(name, |r| r.new)
}

/// A call under an old name as the tool it is now (media aliases always select their original module; other merged
/// tools get their selector unless the call gave one). None: not an old name.
pub fn current_call(name: &str, arguments: &str) -> Option<(String, String)> {
    let r = renamed(name)?;
    let mut args: Value = serde_json::from_str(arguments).ok().filter(Value::is_object).unwrap_or_else(|| serde_json::json!({}));
    if !r.with.0.is_empty() && (r.new == data::MEDIA_TOOL || !present(&args[r.with.0])) {
        args[r.with.0] = Value::String(r.with.1.into());
    }
    Some((r.new.to_string(), args.to_string()))
}

/// A text written with old tool names (a prompt or skill I changed before 2.1.4) with today's: 「用 memory_edit 改写」 →
/// 「用 pomelo_memory（action=edit）改写」. Only whole names (letters, digits and _ around them don't belong to one).
pub fn modern(text: &str) -> std::borrow::Cow<'_, str> {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    if !LEGACY.iter().any(|r| text.contains(r.old)) {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + 32);
    let mut rest = text;
    while let Some(start) = rest.find(word) {
        let len = rest[start..].find(|c: char| !word(c)).unwrap_or(rest.len() - start);
        let w = &rest[start..start + len];
        out.push_str(&rest[..start]);
        match renamed(w) {
            Some(r) if r.with.0.is_empty() => out.push_str(r.new),
            Some(r) => out.push_str(&format!("{}（{}={}）", r.new, r.with.0, r.with.1)),
            None => out.push_str(w),
        }
        rest = &rest[start + len..];
    }
    out.push_str(rest);
    std::borrow::Cow::Owned(out)
}

/// Who may get a skill's tools: its tool's entry's scenes (the PDF 工具箱's, which has no entry of its own: `PDF_SCENES`).
fn skill_scenes(key: &str) -> &'static [Scene] {
    if key == skills::WEB {
        return WEB_SCENES;
    }
    if key == skills::PDF {
        return PDF_SCENES;
    }
    if [skills::EXCEL, skills::WORD, skills::TEXT, skills::SLIDES, skills::MEDIA].contains(&key) {
        return EXCEL_SCENES;
    }
    SPECS.iter().find(|s| s.skills.contains(&key)).map_or(&[], |s| s.scenes)
}

/// What a reply has around it besides the scene.
#[derive(Debug, Clone, Default)]
pub struct Situation {
    /// What it has for 读文件 / 查知识库 / the toolboxes.
    pub ctx: skills::Ctx,
    /// Nobody may be there to answer (备份's automatic look): no 问我.
    pub unattended: bool,
    /// It writes the 记忆本 (the main conversation, a 子对话 with 写记忆): its groups' names, for the memory tools.
    pub memo_groups: Option<Vec<String>>,
    /// A 子对话: what it ticked — only their tools, plus 查知识库 and (with `memo_groups`) the memory
    /// tools. None: whatever the scene gets.
    pub ticked: Option<Ticked>,
    /// A 临时会话 (the 小窗, 速记's 问柚子): no 委派 (only the main conversation delegates).
    pub temp: bool,
    pub page: Option<String>,
    pub attachment_engines: Vec<String>,
    pub loaded: load::Loaded,
}

impl Situation {
    /// This reply may have tools of this group.
    pub fn has(&self, g: Group) -> bool {
        self.ticked.as_ref().is_none_or(|t| t.groups.contains(&g))
    }

    /// The question (or one before it) carries a file of this engine's.
    fn carries(&self, engine: &str) -> bool {
        self.attachment_engines.iter().chain(&self.loaded.attachments).any(|e| e == engine)
    }

    fn allows(&self, sp: &Spec) -> bool {
        if sp.name == super::delegate::TOOL && self.temp {
            return false;
        }
        self.has(sp.group) || sp.name == skills::KB_TOOL || sp.group == Group::Mine || (sp.group == Group::Memory && self.memo_groups.is_some())
    }
}

/// The 技能 a skill is part of (skills::SLIDES and MEDIA: the engine's tools without one).
fn skill_group(key: &str) -> Group {
    match key {
        skills::SLIDES => Group::Text,
        skills::MEDIA => Group::Media,
        _ => skills::skill(key).map_or(Group::Files, |s| s.group),
    }
}

/// Some module or made module has a tool (`Offering::any`).
fn any_data(access: &data::Access) -> bool {
    !access.offered().is_empty() || [Template::List, Template::Progress].iter().any(|t| !access.made_offered(*t).is_empty())
}

/// Tests' shortcut to one family of tools: what the entries `keep` picks define for this access and these skills,
/// whatever the scene (no situation: no 记忆, 问我…; no engine tools).
#[cfg(test)]
pub fn defined(access: &data::Access, skills: &[&'static Skill], keep: impl Fn(&Spec) -> bool) -> Vec<Value> {
    let situation = Situation::default();
    let o = Offering { access, situation: &situation, skills, mine: &[], any: any_data(access) };
    SPECS.iter().filter(|sp| keep(sp)).filter_map(|sp| (sp.define)(&o)).collect()
}

/// What a reply is offered.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    pub tools: Vec<Value>,
    pub deferred: Vec<Value>,
    pub preloaded: load::Loaded,
    /// The writing part of the system message (act/; empty: nothing may be written).
    pub writing: String,
    /// The skills part (skills/).
    pub skilled: String,
    /// 读文件 is offered: long material goes as an outline and excerpts (skills/files.rs).
    pub reads_files: bool,
    /// No Pomelo data (DevJanitor's conversation, a 子对话 without 查数据, 查数据 switched off): no 查数据 part.
    pub own: bool,
    /// The 技能 this reply has (on, and ticked in a 子对话).
    pub has: Vec<Group>,
}

/// The skills this reply has: on, ready, with something to work on (skills::offered), and meant for this scene.
/// DevJanitor's has no files: only 联网搜索. `also`: built-in skills a skill of mine ticked a tool of (a 子对话 needn't
/// have ticked them too).
fn chosen(youzi: &Connection, env: Env, access: &data::Access, scene: Scene, s: &Situation, also: &[String]) -> Vec<&'static Skill> {
    let mut ctx = if scene == Scene::Janitor { skills::Ctx::default() } else { s.ctx };
    ctx.files |= s.loaded.files;
    ctx.pdf |= s.loaded.attachments.iter().any(|e| e == "pdf");
    ctx.text |= s.loaded.attachments.iter().any(|e| e == "txt");
    let mut offered = skills::offered(youzi, env, ctx);
    offered.retain(|sk| skill_scenes(sk.key).contains(&scene));
    // a 子对话: the skills it ticked (查知识库 always)
    offered.retain(|sk| sk.key == skills::KB || s.has(sk.group) || also.iter().any(|a| a == sk.key));
    // 「Seeker 资料」: not when both Seeker and Rater are hidden; the 题库 SKILLs not when Rater is
    offered.retain(|sk| sk.key != skills::SEEKER || [data::SEEKER, data::RATER].iter().any(|m| !access.hidden.iter().any(|h| h == m)));
    offered.retain(|sk| !qbank::SKILLS.contains(&sk.key) || !access.hidden.iter().any(|h| h == data::RATER));
    offered
}

/// The tools and their parts of the system message for one reply; None = nothing to offer (every module hidden…).
/// The writing part needs pomelo.db: `with_writing` adds it (the two databases' locks are never held together).
pub fn offer(youzi: &Connection, env: Env, access: &data::Access, scene: Scene, s: &Situation) -> Option<Plan> {
    let used = mine_in_use(youzi, scene, s);
    // (which of their tools are the engine's: its list has to be there)
    if used.iter().any(|m| !m.tools.is_empty()) {
        enginekit::catalog();
    }
    let ticked: Vec<&str> = used.iter().flat_map(|m| m.tools.iter().map(String::as_str)).collect();
    // a built-in skill's tool (the engine's too) comes with its skill
    let also: Vec<String> = SPECS.iter().filter(|sp| ticked.contains(&sp.name)).flat_map(|sp| sp.skills.iter().copied()).chain(ticked.iter().filter(|n| enginekit::is_tool(n)).map(|n| enginekit::skill_of(n))).map(String::from).collect();
    let skills_now = chosen(youzi, env, access, scene, s, &also);
    let any = any_data(access);
    let o = Offering { access, situation: s, skills: &skills_now, mine: &used, any };
    // a skill of mine brings the tools it ticked (as far as the scene has them; a 子对话 needn't tick their groups)
    let on: Vec<Group> = GROUPS.into_iter().filter(|g| skills::on(youzi, *g)).collect();
    let is_on = |g: Group| !GROUPS.contains(&g) || on.contains(&g);
    let mut tools: Vec<Value> = SPECS.iter().filter(|sp| sp.name != load::TOOL && is_on(sp.group)).filter(|sp| sp.scenes.contains(&scene) && (s.allows(sp) || ticked.contains(&sp.name))).filter_map(|sp| (sp.define)(&o)).collect();
    // the installed engine's tools that go with these skills (this is where a reply reads its list)
    let mut keys: Vec<&str> = skills_now.iter().map(|sk| sk.key).collect();
    // A picture alone can use the PDF composer without the PDF reading instructions.
    let compose_only = s.carries("image") && !s.ctx.pdf && !s.carries("pdf");
    keys.extend([skills::SLIDES, skills::MEDIA, skills::PDF].into_iter().filter(|k| (*k != skills::PDF || compose_only) && skill_scenes(k).contains(&scene) && is_on(skill_group(k)) && (s.has(skill_group(k)) || also.iter().any(|a| a == k))));
    tools.extend(enginekit::offered(&keys, enginekit::Offer { real: env.mode == super::Mode::Real, cloud: access.cloud, writes: scene != Scene::Worker, tables: s.ctx.tables || s.loaded.attachments.iter().any(|e| e == "excel"), docs: s.ctx.docs || s.loaded.attachments.iter().any(|e| e == "word"), slides: s.ctx.slides || s.ctx.kb || s.carries("ppt"), images: s.ctx.kb || s.carries("image"), audio: s.carries("audio"), subtitles: s.ctx.kb || s.carries("subtitles") }));
    // a toolbox a 子对话 has only through a skill of mine: just the tools that skill ticked
    tools.retain(|t| {
        let n = load::name(t);
        if compose_only && n.starts_with("pdf_") && n != "pdf_compose_images" {
            return false;
        }
        !enginekit::is_tool(n) || ticked.contains(&n) || s.has(skill_group(enginekit::skill_of(n)))
    });
    keep_payable(env, transcribe::SCENES.contains(&scene) && !s.unattended, &mut tools);
    if scene == Scene::Worker {
        // Worker: the toolboxes list and read only; nothing that costs money by the call (nobody to ask) but 联网搜索's
        // search, which it always had (a search the engine would ask about first fails: nobody can say yes)
        tools.retain(|t| t["function"]["name"].as_str().is_none_or(|n| !enginekit::metered(n) || n == skills::web::TOOL));
    }
    if scene == Scene::Janitor {
        // 1.3's order: DevJanitor's 问我 after its 联网搜索
        if let Some(i) = tools.iter().position(|t| t["function"]["name"] == ask::TOOL) {
            let a = tools.remove(i);
            tools.push(a);
        }
    }
    if tools.is_empty() {
        return None;
    }
    let names: Vec<&str> = tools.iter().filter_map(|t| t["function"]["name"].as_str()).collect();
    let recall = if names.contains(&super::recall::TOOL) { "找以前聊过的话、核对更早摘要的细节用 pomelo_recall" } else { "" };
    let web = if scene == Scene::Scheduled && names.contains(&skills::web::TOOL) { "任务需要网上的新信息时用 web_tavily 搜" } else { "" };
    let skilled = [recall.to_string(), web.to_string(), skills::instructions_in(youzi, &skills_now, &names), mine::instructions(&used), skills::file_rules(&|n| names.contains(&n), scene == Scene::Scheduled)].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n");
    let reads_files = names.contains(&skills::files::TOOL);
    let pdf = names.contains(&skills::files::PDF_READ);
    let read = names.contains(&cite::READ);
    for t in &mut tools {
        let f = &mut t["function"];
        if f["name"] == cite::SEARCH {
            let mut description = f["description"].as_str().unwrap().to_string();
            if !recall.is_empty() {
                description.push_str("\n- 以前聊过的话用 pomelo_recall");
            }
            if read {
                description.push_str("\n- 看某条的全部内容用 pomelo_read");
            }
            f["description"] = description.into();
        }
        if read && f["name"] == super::recall::TOOL {
            f["description"] = format!("{}\n- 看某条前后的原话用 pomelo_read", f["description"].as_str().unwrap()).into();
        }
        if pdf && (f["name"] == skills::files::TOOL || f["name"] == skills::KB_TOOL) {
            f["parameters"]["properties"]["page"]["description"] = "PDF 改用 pdf_read，不在这里填页码".into();
            f["description"] = f["description"].as_str().unwrap().replace(skills::files::IMAGES, "- view=images 列出 Word、PowerPoint 里的图片\n- view=look 看一张，image 写图号\n  - 一次一张，只有云端模型能看").into();
        }
        if let Some(folder) = f["parameters"]["properties"].get_mut("folder").filter(|p| p["description"] == enginekit::FOLDER) {
            match scene {
                Scene::Scheduled => folder["description"] = "定时任务只存到桌面，不写 folder".into(),
                Scene::Record => folder["description"] = "用户指定的完整文件夹路径，默认桌面".into(),
                _ => {}
            }
        }
    }
    let mut deferred = vec![];
    let mut preloaded = load::Loaded::default();
    if matches!(scene, Scene::Chat | Scene::Scheduled | Scene::Worker) {
        let (mut resident, rest): (Vec<_>, Vec<_>) = tools.into_iter().partition(|d| {
            let n = load::name(d);
            load::resident(n, s.temp)
        });
        deferred = rest;
        let always_preloaded = |n: &str| matches!(n, skills::KB_TOOL | skills::files::TOOL | mine::TOOL);
        let directory: Vec<_> = deferred.iter().filter(|d| !always_preloaded(load::name(d))).cloned().collect();
        if !directory.is_empty() {
            // what only shows with a file of its kind: said here, or the model takes it for something it can't do
            let missing: Vec<&str> = [(skills::SLIDES, "ppt", "已有 PPT"), (skills::MEDIA, "image", "图片"), (skills::MEDIA, "audio", "录音转写和剪辑")].into_iter()
                .filter(|(k, e, _)| keys.contains(k) && !s.carries(e) && (*e == "audio" || !s.ctx.kb && !(*e == "ppt" && s.ctx.slides))).map(|(.., n)| n).collect();
            let mut note = String::new();
            if scene == Scene::Chat && !missing.is_empty() {
                note = format!("\n{}需要附件，没带进来就请 Elen 拖进对话，别说没有工具", missing.join("、"));
            }
            if s.ctx.kb && keys.contains(&skills::MEDIA) {
                note.push_str("\n知识库里的图片和字幕，file 填 files 列出的路径");
            }
            resident.push(load::definition(&format!("{}{note}", load::directory(&directory))));
        }
        for n in &s.loaded.names {
            if let Some(d) = deferred.iter().find(|d| load::name(d) == n) {
                if !resident.iter().any(|d| load::name(d) == n) {
                    resident.push(d.clone());
                }
            }
        }
        let cat = enginekit::known();
        for d in &deferred {
            let n = load::name(d);
            let attached = cat.engine_of(n).is_some_and(|e| s.attachment_engines.iter().any(|a| a == e || (e == "audio" && a == "subtitles")) && load::with_attachment(e).iter().any(|suffix| n == format!("{e}_{suffix}")));
            let page = s.temp && s.page.as_deref().is_some_and(|m| load::page_tools(m).contains(&n));
            if (attached || page || ticked.contains(&n) || always_preloaded(n)) && !resident.iter().any(|d| load::name(d) == n) {
                resident.push(d.clone());
                if !always_preloaded(n) || n == skills::files::TOOL {
                    preloaded.names.push(n.to_string());
                }
            }
        }
        preloaded.attachments = s.attachment_engines.iter().filter(|e| !s.loaded.attachments.contains(e) && deferred.iter().any(|d| cat.engine_of(load::name(d)) == Some(if e.as_str() == "subtitles" { "audio" } else { e.as_str() }))).cloned().collect();
        preloaded.files = s.ctx.files && !s.loaded.files && skills_now.iter().any(|sk| sk.key == skills::FILES);
        tools = resident;
    }
    let has: Vec<Group> = on.into_iter().filter(|g| s.has(*g)).collect();
    Some(Plan { tools, deferred, preloaded, writing: String::new(), skilled, reads_files, own: scene == Scene::Janitor || !has.contains(&Group::Data), has })
}

/// The MCP's reading tools (mcp.rs): every entry listing `Scene::Mcp`, defined as for a reply with this access (hidden
/// modules have none; cloud-refused ones are listed and say so when called, as in a conversation).
pub fn for_mcp(access: &data::Access) -> Vec<(&'static Spec, Value)> {
    let any = any_data(access);
    let situation = Situation::default();
    let o = Offering { access, situation: &situation, skills: &[], mine: &[], any };
    SPECS.iter().filter(|sp| sp.scenes.contains(&Scene::Mcp)).filter_map(|sp| (sp.define)(&o).map(|def| (sp, def))).collect()
}

/// My skills in a reply (conversations and 定时任务): the ones on; a 子对话's, the ones it ticked.
pub fn mine_in_use(youzi: &Connection, scene: Scene, s: &Situation) -> Vec<mine::Mine> {
    if !matches!(scene, Scene::Chat | Scene::Scheduled) {
        return vec![];
    }
    mine::in_use(youzi).into_iter().filter(|m| s.ticked.as_ref().is_none_or(|t| t.mine.contains(&m.id))).collect()
}

/// The 底线 of the 自己做 tools and of asking for what is missing (a conversation).
pub const OWN_RULES: &str = "【自己做和缺了要问】你可以自己新建、修改、打开关掉、删掉定时任务，在窗口里打开柚儿园的某一页或某条记录，也可以提议把文件夹或网页加进知识库
- 这些工具和记数据的工具缺了信息时，先问 Elen，不要自己编
  - 指几点、多久一次、提示词、哪个库、金额这些，Elen 没说、你拿不准的都算
  - 有「问我」就用它，填空题适合问几点、叫什么
  - 没有就在回复里直接问，Elen 答了再调用
  - 工具回「缺：…」时也这样做
- 定时任务和打开页面做了就算数，回复下面会冒一行，Elen 能撤销
  - 回答里简单说一句做了什么
- 往知识库加只是放进确认卡片，等 Elen 确认
- Elen 明确要删时才删定时任务
- 芝麻开门打不开";

/// `OWN_RULES` for the ones this reply has.
fn own_rules(has: &[Group]) -> String {
    let [schedule, open, kb] = [Group::Schedule, Group::Open, Group::Kb].map(|g| has.contains(&g));
    if schedule && open && kb {
        return OWN_RULES.into();
    }
    let own: Vec<&str> = [(schedule, "新建、修改、打开关掉、删掉定时任务"), (open, "在窗口里打开柚儿园的某一页或某条记录")].into_iter().filter(|x| x.0).map(|x| x.1).collect();
    let can: Vec<String> = [(!own.is_empty()).then(|| format!("可以自己{}", own.join("，"))), kb.then(|| "可以提议把文件夹或网页加进知识库".into())].into_iter().flatten().collect();
    // a line of OWN_RULES and what's under it
    let rule = |start: &str| OWN_RULES.lines().skip_while(|l| !l.starts_with(start)).enumerate().take_while(|(i, l)| *i == 0 || l.starts_with("  ")).map(|(_, l)| l.to_string()).collect::<Vec<_>>();
    let mut lines = vec![if can.is_empty() { "【缺了要问】".to_string() } else { format!("【自己做和缺了要问】你{}", can.join("，也")) }];
    lines.extend(rule("- 这些工具"));
    if !own.is_empty() {
        lines.push("- 自己做的做了就算数，回复下面会冒一行，Elen 能撤销".into());
        lines.push("  - 回答里简单说一句做了什么".into());
    }
    if kb {
        lines.extend(rule("- 往知识库加"));
    }
    if schedule {
        lines.extend(rule("- Elen 明确要删时"));
    }
    if open {
        lines.extend(rule("- 芝麻开门"));
    }
    lines.join("\n")
}

/// The writing part of the system message: the names to pick from, for a scene that may propose Pomelo writes; a
/// conversation also gets the 自己做 rules (a 子对话: only with 记和改 / 定时任务 / 打开页面 ticked).
pub fn with_writing(plan: &mut Plan, pomelo: &Connection, access: &data::Access, today: &str, scene: Scene) {
    if WRITES.contains(&scene) && plan.has.contains(&Group::Write) {
        plan.writing = act::instructions(pomelo, access, today).unwrap_or_default();
    }
    if scene == Scene::Chat && [Group::Write, Group::Schedule, Group::Open].iter().any(|g| plan.has.contains(g)) {
        plan.writing = [plan.writing.clone(), own_rules(&plan.has)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n");
    }
}

/// The engine tools that cost money stay only in the real app (mock mode has no simulated service through the engine):
/// Mathpix with its keys, Tavily's with 联网搜索's, 云端转写 with 设置's (Aliyun, OpenAI) and only where someone answers
/// (`asks`). Mock mode keeps web_tavily: Pomelo makes its results up (web.rs).
fn keep_payable(env: Env, asks: bool, tools: &mut Vec<Value>) {
    let keys = env.keys;
    let real = env.mode == super::Mode::Real;
    let mathpix = real && keys.has(enginekit::ID_ACCOUNT) && keys.has(enginekit::KEY_ACCOUNT);
    let tavily = real && keys.has(skills::web::ACCOUNT);
    let transcription = transcribe::Saved::of(keys);
    tools.retain(|t| {
        let Some(n) = t["function"]["name"].as_str() else { return true };
        match enginekit::paid(n) {
            None => true,
            Some(enginekit::Paid::Mathpix) => mathpix,
            Some(enginekit::Paid::Tavily) => tavily || (!real && n == skills::web::TOOL),
            Some(enginekit::Paid::Transcription) => real && asks && transcription.any(),
        }
    });
    for t in tools.iter_mut().filter(|t| t["function"]["name"] == enginekit::CLOUD_TRANSCRIPTION) {
        transcription.fit(t);
    }
}

// ---------- the 手册 ----------

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Param {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub required: bool,
    pub description: String,
}

/// One tool as the 手册 lists it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Listed {
    pub name: String,
    pub label: String,
    pub group: &'static str,
    pub effect: Effect,
    pub cost: Option<String>,
    pub gate: Option<&'static str>,
    pub who: Vec<&'static str>,
    /// The skills' names (general-pdf-toolkit…; a merged tool's joined by 「 · 」).
    pub skill: Option<String>,
    pub description: String,
    pub params: Vec<Param>,
    /// 自己做 / 提议: what it needs from me.
    pub fields: Vec<Field>,
    /// Loading mode in conversations (常驻 / 预带 / 按需); None for assistant-only tools.
    pub loading: Option<&'static str>,
}

fn params_of(def: &Value) -> Vec<Param> {
    let p = &def["function"]["parameters"];
    let required: Vec<&str> = p["required"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    p["properties"]
        .as_object()
        .map(|props| {
            props
                .iter()
                .map(|(name, v)| {
                    let base = v["type"].as_str().unwrap_or("").to_string();
                    let kind = match (v["enum"].as_array(), v["items"]["enum"].as_array()) {
                        (Some(e), _) | (_, Some(e)) => format!("{base}：{}", e.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" / ")),
                        _ => base,
                    };
                    Param { name: name.clone(), kind, required: required.contains(&name.as_str()), description: v["description"].as_str().unwrap_or("").to_string() }
                })
                .collect()
        })
        .unwrap_or_default()
}

fn skill_name(key: &str) -> Option<&'static str> {
    skills::skill(key).map(|s| s.name)
}

#[allow(clippy::too_many_arguments)]
fn listed(name: &str, label: &str, group: Group, effect: Effect, cost: Cost, gate: Option<&'static str>, scenes: &[Scene], skills: &[&str], fields: &[Field], def: &Value) -> Listed {
    Listed {
        name: name.to_string(),
        label: label.to_string(),
        group: group.label(),
        effect,
        cost: match cost {
            Cost::Free => None,
            Cost::Key(k) | Cost::Asks(k) => Some(k.to_string()),
        },
        gate,
        who: scenes.iter().map(|s| s.label()).collect(),
        skill: Some(skills.iter().filter_map(|k| skill_name(k)).collect::<Vec<_>>().join(" · ")).filter(|s| !s.is_empty()),
        description: def["function"]["description"].as_str().unwrap_or("").to_string(),
        params: params_of(def),
        fields: fields.to_vec(),
        loading: load::handbook_loading(name, scenes),
    }
}

/// Every tool, as the 手册 shows it: definitions as a reply that may read everything gets them; then the engine's
/// (`cat`: its list as read).
pub fn handbook(cat: &enginekit::Catalog) -> Vec<Listed> {
    let made = vec![
        data::Made { key: "list/0".into(), name: String::new(), template: Template::List },
        data::Made { key: "progress/0".into(), name: String::new(), template: Template::Progress },
    ];
    let access = data::Access { hidden: vec![], cloud: true, cloud_allowed: vec![janitor::MODULE.into(), "books".into(), "films".into(), "games".into()], made };
    let situation = Situation { memo_groups: Some(super::memory::START_GROUPS.map(String::from).to_vec()), ..Default::default() };
    let all: Vec<&'static Skill> = skills::SKILLS.iter().collect();
    let one = [mine::Mine { id: 0, name: String::new(), description: String::new(), body: String::new(), skill: String::new(), tools: vec![], enabled: true }];
    let o = Offering { access: &access, situation: &situation, skills: &all, mine: &one, any: true };
    let mut out: Vec<Listed> = SPECS.iter().filter_map(|s| (s.define)(&o).map(|def| listed(s.name, s.label, s.group, s.effect, s.cost, s.gate, s.scenes, s.skills, s.fields, &def))).collect();
    for (_, spec) in &cat.tools {
        let skill = enginekit::skill_of(&spec.name);
        let def = engine_core::overrides::to_openai(std::slice::from_ref(spec)).into_iter().next().unwrap_or_default();
        let group = skill_group(skill);
        let cost = match enginekit::paid(&spec.name) {
            Some(enginekit::Paid::Mathpix) => MATHPIX,
            Some(enginekit::Paid::Tavily) => TAVILY,
            Some(enginekit::Paid::Transcription) => TRANSCRIPTION,
            None => Cost::Free,
        };
        let effect = if enginekit::writes(&spec.name) { Effect::Direct } else { Effect::Read };
        // its name in Chinese is the engine's own short name (`engine callers` shows the same)
        out.push(listed(&spec.name, &spec.title, group, effect, cost, None, if cost == TRANSCRIPTION { transcribe::SCENES } else { skill_scenes(skill) }, &[skill], &[], &def));
    }
    out
}
