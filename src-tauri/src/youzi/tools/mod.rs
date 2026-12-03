//! 柚子's tools (2.0 P1; v2-plan「工具层」): every tool a model may be given is one entry here (`SPECS`, plus the
//! installed engine's, `all`). An entry says what it is called, its group, its effect (只读 · 自己做 · 提议; what is never
//! a tool has no entry: CLAUDE.md「柚子（AI）」), whether it costs money, which switch governs it, who may get it
//! (`Scene`), its skill, how chat.rs runs it (`Handler`) and how its definition is made for this reply (`define`, which
//! also says whether it is offered: hidden modules, the 问我 rules, the question's files…).
//! - What a reply gets goes through `offer` only; chat.rs dispatches a call by its entry (`handler`). The 手册 lists
//!   the same entries (`handbook`), so the two never disagree.
//! - The definitions' texts live with their modules (data.rs, act/, cite.rs, skills/…); entries only point at them.
//! - Skills (skills/) decide which of their tools are offered (switches, keys, the question's `Ctx`, asked for); a
//!   skill reaches a scene only when its tool's entry lists that scene.
//! - Order is the definitions' order in the request, as 1.3 sent them (snapshots/; tests.rs). DevJanitor's 问我 goes
//!   last, after its 联网搜索.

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
use super::skills::{self, enginekit, qbank, toolbox, Env, Skill};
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
}

impl Scene {
    pub fn label(self) -> &'static str {
        match self {
            Scene::Chat => "对话",
            Scene::Scheduled => "定时任务",
            Scene::Record => "复盘记录",
            Scene::Janitor => "DevJanitor",
            Scene::Pub2md => "Pub2MD",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Data,
    Write,
    Search,
    Web,
    Files,
    Kb,
    Ask,
    Agent,
}

/// The 手册's order.
pub const GROUPS: [Group; 8] = [Group::Data, Group::Write, Group::Search, Group::Web, Group::Files, Group::Kb, Group::Ask, Group::Agent];

impl Group {
    pub fn label(self) -> &'static str {
        match self {
            Group::Data => "查数据",
            Group::Write => "记和改",
            Group::Search => "搜索和回想",
            Group::Web => "联网",
            Group::Files => "文件和工具箱",
            Group::Kb => "知识库",
            Group::Ask => "问我",
            Group::Agent => "各助手自己的",
        }
    }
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
    /// data.rs: a module's views, a made module's.
    Data,
    Search,
    Read,
    /// act/: into the reply's card.
    Act,
    JanitorInfo,
    Table,
    Record,
    Ask,
    File,
    Kb,
    Word,
    Text,
    Excel,
    Seeker,
    Qbank,
    /// 书单 / 影单检索, 联网搜索 (skills::run).
    Lookup,
    Engine,
    JanitorLook,
    JanitorRun,
    JanitorPropose,
    BackupLook,
    /// Run by Pub2MD's own loop, never by a reply.
    Pub2md,
}

/// What `define` gets: this reply's access, scene, situation and the skills it has.
pub struct Offering<'a> {
    pub access: &'a data::Access,
    pub situation: &'a Situation,
    pub skills: &'a [&'static Skill],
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
    /// The skill it belongs to (a key of skills::SKILLS).
    pub skill: Option<&'static str>,
    pub handler: Handler,
    /// Its definition for this reply; None = not offered this time.
    define: fn(&Offering) -> Option<Value>,
}

const CHAT: &[Scene] = &[Scene::Chat, Scene::Scheduled, Scene::Record];
const WRITES: &[Scene] = &[Scene::Chat, Scene::Record];
const ANYWHERE: &[Scene] = &[Scene::Chat, Scene::Scheduled, Scene::Record, Scene::Janitor];
const JANITOR: &[Scene] = &[Scene::Janitor];
/// The PDF 工具箱 (all the engine's): not for a 定时任务 (it has no files of its own).
const PDF_SCENES: &[Scene] = WRITES;

const fn spec(name: &'static str, label: &'static str, group: Group, effect: Effect, scenes: &'static [Scene], handler: Handler, define: fn(&Offering) -> Option<Value>) -> Spec {
    Spec { name, label, group, effect, cost: Cost::Free, gate: None, scenes, skill: None, handler, define }
}

impl Spec {
    const fn gate(mut self, g: &'static str) -> Spec {
        self.gate = Some(g);
        self
    }
    const fn cost(mut self, c: Cost) -> Spec {
        self.cost = c;
        self
    }
    const fn skill(mut self, k: &'static str) -> Spec {
        self.skill = Some(k);
        self
    }
}

fn module(o: &Offering, key: &str) -> Option<Value> {
    o.access.offered().into_iter().find(|m| m.key == key).map(data::definition)
}
fn made(o: &Offering, t: Template) -> Option<Value> {
    (!o.access.made_offered(t).is_empty()).then(|| data::made_definition(t))
}
fn act_of(o: &Offering, tool: &str) -> Option<Value> {
    o.any.then(|| act::definition(tool, o.access)).flatten()
}
fn skill_of(o: &Offering, key: &str) -> Option<Value> {
    o.skills.iter().find(|s| s.key == key).and_then(|s| skills::definition(s))
}
fn janitor_tool(name: &str) -> Option<Value> {
    janitor::tools().into_iter().find(|t| t["function"]["name"] == name)
}

const TAVILY: Cost = Cost::Key("Tavily API Key");
const MATHPIX: Cost = Cost::Asks("Mathpix：一次超过 $0.5 或 24 小时合计超过 $5 先问");

pub const SPECS: &[Spec] = &[
    // the modules' views (data.rs MODULES' order)
    spec("pomelo_todo", "一步一步", Group::Data, Effect::Read, CHAT, Handler::Data, |o| module(o, "todo")).gate("一步一步"),
    spec("pomelo_books", "摸鱼读读", Group::Data, Effect::Read, CHAT, Handler::Data, |o| module(o, "books")).gate("摸鱼读读"),
    spec("pomelo_films", "好奇看看", Group::Data, Effect::Read, CHAT, Handler::Data, |o| module(o, "films")).gate("好奇看看"),
    spec("pomelo_games", "玩物有志", Group::Data, Effect::Read, CHAT, Handler::Data, |o| module(o, "games")).gate("玩物有志"),
    spec("pomelo_drawing", "随意画画", Group::Data, Effect::Read, CHAT, Handler::Data, |o| module(o, "drawing")).gate("随意画画"),
    spec("pomelo_packing", "出门走走", Group::Data, Effect::Read, CHAT, Handler::Data, |o| module(o, "packing")).gate("出门走走"),
    spec("pomelo_finance", "钱来钱往", Group::Data, Effect::Read, CHAT, Handler::Data, |o| module(o, "finance")).gate("钱来钱往"),
    spec("pomelo_jobs", "投石问路", Group::Data, Effect::Read, CHAT, Handler::Data, |o| module(o, "jobs")).gate("投石问路"),
    spec("pomelo_notes", "念念不忘", Group::Data, Effect::Read, CHAT, Handler::Data, |o| module(o, "notes")).gate("念念不忘"),
    spec("pomelo_articles", "见字如面", Group::Data, Effect::Read, CHAT, Handler::Data, |o| module(o, "articles")).gate("见字如面"),
    spec("pomelo_days", "来日方长", Group::Data, Effect::Read, CHAT, Handler::Data, |o| module(o, "days")).gate("来日方长"),
    spec("pomelo_bookmarks", "一网打尽", Group::Data, Effect::Read, CHAT, Handler::Data, |o| module(o, "bookmarks")).gate("一网打尽"),
    spec(data::LISTS_TOOL, "五花八门", Group::Data, Effect::Read, CHAT, Handler::Data, |o| made(o, Template::List)).gate("五花八门"),
    spec(data::PROGRESS_TOOL, "循序渐进", Group::Data, Effect::Read, CHAT, Handler::Data, |o| made(o, Template::Progress)).gate("循序渐进"),
    spec(cite::SEARCH, "搜索", Group::Search, Effect::Read, CHAT, Handler::Search, |o| o.any.then(|| cite::search_tool(o.access))).gate("各模块"),
    spec(cite::READ, "读整条", Group::Search, Effect::Read, CHAT, Handler::Read, |o| o.any.then(cite::read_tool)).gate("各模块"),
    // act/ (ACTS' order)
    spec(act::ADD_ENTRY, "记一笔收支", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, act::ADD_ENTRY)).gate("钱来钱往 · 收支"),
    spec(act::EDIT_ENTRY, "改一笔收支", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, act::EDIT_ENTRY)).gate("钱来钱往 · 收支"),
    spec(act::SET_BALANCE, "更新余额", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, act::SET_BALANCE)).gate("钱来钱往 · 资产"),
    spec(act::ADD_TASK, "新任务", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, act::ADD_TASK)).gate("一步一步"),
    spec(act::EDIT_TASK, "改任务", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, act::EDIT_TASK)).gate("一步一步"),
    spec(act::ADD_JOB, "新投递", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, act::ADD_JOB)).gate("投石问路"),
    spec(act::EDIT_JOB, "改投递", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, act::EDIT_JOB)).gate("投石问路"),
    spec(act::ADD_WORK, "新书影", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, act::ADD_WORK)).gate("摸鱼读读 · 好奇看看"),
    spec(act::EDIT_WORK, "改书影", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, act::EDIT_WORK)).gate("摸鱼读读 · 好奇看看"),
    spec(act::FINISH_LESSON, "画完一节", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, act::FINISH_LESSON)).gate("随意画画"),
    spec(act::ADD_TRIP, "新出行", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, act::ADD_TRIP)).gate("出门走走"),
    spec(act::EDIT_TRIP, "改出行清单", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, act::EDIT_TRIP)).gate("出门走走"),
    spec(act::ADD_NOTE, "记一条笔记", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, act::ADD_NOTE)).gate("念念不忘"),
    spec(act::EDIT_NOTE, "改笔记", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, act::EDIT_NOTE)).gate("念念不忘"),
    spec(act::ADD_ARTICLE, "写一篇文章", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, act::ADD_ARTICLE)).gate("见字如面"),
    spec(act::EDIT_ARTICLE, "改文章", Group::Write, Effect::Propose, WRITES, Handler::Act, |o| act_of(o, act::EDIT_ARTICLE)).gate("见字如面"),
    // DevJanitor's results: not when hidden, to the cloud only when allowed
    spec(janitor::INFO, "DevJanitor 的扫描结果", Group::Data, Effect::Read, CHAT, Handler::JanitorInfo, |o| {
        let a = o.access;
        (!a.hidden.iter().any(|h| h == janitor::MODULE) && (!a.cloud || a.cloud_allowed.iter().any(|x| x == janitor::MODULE))).then(janitor::info_tool)
    })
    .gate("DevJanitor"),
    spec(super::office::TABLE_TOOL, "查表", Group::Files, Effect::Read, CHAT, Handler::Table, |o| o.situation.tables.then(super::office::table_tool)),
    spec(record::TOOL, "填复盘表", Group::Agent, Effect::Own, &[Scene::Record], Handler::Record, |_| Some(record::tool())),
    // a cloud model, someone there to answer
    spec(ask::TOOL, "问我", Group::Ask, Effect::Read, &[Scene::Chat, Scene::Janitor], Handler::Ask, |o| (o.access.cloud && !o.situation.unattended).then(ask::tool)),
    spec(janitor::LOOK, "看磁盘", Group::Agent, Effect::Read, JANITOR, Handler::JanitorLook, |_| janitor_tool(janitor::LOOK)),
    spec(janitor::RUN, "跑只读命令", Group::Agent, Effect::Read, JANITOR, Handler::JanitorRun, |_| janitor_tool(janitor::RUN)),
    spec(janitor::TRASH, "移到废纸篓", Group::Agent, Effect::Propose, JANITOR, Handler::JanitorPropose, |_| janitor_tool(janitor::TRASH)),
    spec(janitor::COMMAND, "跑命令", Group::Agent, Effect::Propose, JANITOR, Handler::JanitorPropose, |_| janitor_tool(janitor::COMMAND)),
    spec(janitor::RULE, "加进一键清理", Group::Agent, Effect::Propose, JANITOR, Handler::JanitorPropose, |_| janitor_tool(janitor::RULE)),
    spec(backup::look::BACKUP, "看备份", Group::Agent, Effect::Read, JANITOR, Handler::BackupLook, |_| janitor_tool(backup::look::BACKUP)),
    spec(backup::cards::MOVE, "在硬盘上改名或挪", Group::Agent, Effect::Propose, JANITOR, Handler::JanitorPropose, |_| janitor_tool(backup::cards::MOVE)),
    // skills (SKILLS' order; the PDF 工具箱's are the engine's)
    spec("pomelo_find_book", "书单检索", Group::Web, Effect::Read, CHAT, Handler::Lookup, |o| skill_of(o, skills::BOOKS)).skill(skills::BOOKS),
    spec("pomelo_find_film", "影单检索", Group::Web, Effect::Read, CHAT, Handler::Lookup, |o| skill_of(o, skills::FILMS)).skill(skills::FILMS),
    spec(skills::WEB_TOOL, "联网搜索", Group::Web, Effect::Read, ANYWHERE, Handler::Lookup, |o| skill_of(o, skills::WEB)).skill(skills::WEB).cost(TAVILY),
    spec(skills::files::TOOL, "读文件", Group::Files, Effect::Read, CHAT, Handler::File, |o| skill_of(o, skills::FILES)).skill(skills::FILES),
    spec(skills::KB_TOOL, "查知识库", Group::Kb, Effect::Read, CHAT, Handler::Kb, |o| skill_of(o, skills::KB)).skill(skills::KB).gate("知识库的文件夹"),
    spec(toolbox::WORD_TOOL, "Word 工具箱", Group::Files, Effect::Propose, CHAT, Handler::Word, |o| skill_of(o, skills::WORD)).skill(skills::WORD),
    spec(toolbox::TEXT_TOOL, "文本工具箱", Group::Files, Effect::Propose, CHAT, Handler::Text, |o| skill_of(o, skills::TEXT)).skill(skills::TEXT),
    spec(toolbox::EXCEL_TOOL, "Excel 工具箱", Group::Files, Effect::Propose, CHAT, Handler::Excel, |o| skill_of(o, skills::EXCEL)).skill(skills::EXCEL),
    spec(skills::SEEKER_TOOL, "Seeker 资料", Group::Data, Effect::Read, CHAT, Handler::Seeker, |o| skill_of(o, skills::SEEKER)).skill(skills::SEEKER).gate("Seeker"),
    spec(qbank::RESUME_TOOL, "出简历题", Group::Write, Effect::Propose, WRITES, Handler::Qbank, |o| skill_of(o, skills::QBANK_RESUME)).skill(skills::QBANK_RESUME).gate("Seeker · Rater"),
    spec(qbank::GENERAL_TOOL, "出通用题", Group::Write, Effect::Propose, WRITES, Handler::Qbank, |o| skill_of(o, skills::QBANK_GENERAL)).skill(skills::QBANK_GENERAL).gate("Seeker · Rater"),
    spec(qbank::JOB_TOOL, "出突击题", Group::Write, Effect::Propose, WRITES, Handler::Qbank, |o| skill_of(o, skills::QBANK_JOB)).skill(skills::QBANK_JOB).gate("Seeker · Rater"),
    // Pub2MD's term lookup (its own loop)
    spec(pub2md::SEARCH_TERMS, "查术语", Group::Agent, Effect::Read, &[Scene::Pub2md], Handler::Pub2md, |_| pub2md::definition(pub2md::SEARCH_TERMS)),
    spec(pub2md::FETCH_PAGE, "读网页", Group::Agent, Effect::Read, &[Scene::Pub2md], Handler::Pub2md, |_| pub2md::definition(pub2md::FETCH_PAGE)),
];

pub fn spec_of(name: &str) -> Option<&'static Spec> {
    SPECS.iter().find(|s| s.name == name)
}

/// How a call is run: its entry's, or the engine's for an engine tool; None = no such tool.
pub fn handler(name: &str) -> Option<Handler> {
    spec_of(name).map(|s| s.handler).or_else(|| enginekit::is_tool(name).then_some(Handler::Engine))
}

/// What a call does (an engine tool only reads); None = no such tool.
pub fn effect(name: &str) -> Option<Effect> {
    spec_of(name).map(|s| s.effect).or_else(|| enginekit::is_tool(name).then_some(Effect::Read))
}

/// Who may get a skill's tools: its tool's entry's scenes (the PDF 工具箱's, which has no entry of its own: `PDF_SCENES`).
fn skill_scenes(key: &str) -> &'static [Scene] {
    if key == skills::PDF {
        return PDF_SCENES;
    }
    SPECS.iter().find(|s| s.skill == Some(key)).map_or(&[], |s| s.scenes)
}

/// What a reply has around it besides the scene.
#[derive(Debug, Clone, Default)]
pub struct Situation {
    /// The skills the question asked for (keys).
    pub asked: Vec<String>,
    /// What it has for 读文件 / 查知识库 / the toolboxes.
    pub ctx: skills::Ctx,
    /// It carries big tables (查表).
    pub tables: bool,
    /// Nobody may be there to answer (备份's automatic look): no 问我.
    pub unattended: bool,
}

/// What a reply is offered.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    pub tools: Vec<Value>,
    /// The writing part of the system message (act/; empty: nothing may be written).
    pub writing: String,
    /// The skills part (skills/), and whether recommendations get checked.
    pub skilled: String,
    pub verify: bool,
    /// The tools of the skills the question asked for.
    pub forced: Vec<String>,
    /// 读文件 is offered: long material goes as an outline and excerpts (skills/files.rs).
    pub reads_files: bool,
    /// DevJanitor's conversation: its own tools, no Pomelo data.
    pub own: bool,
}

/// The skills this reply has: on, ready, automatic or asked for, with something to work on (skills::offered), and
/// meant for this scene. DevJanitor's asks for none and has no files: 联网搜索 on its own judgment (like a 定时任务).
fn chosen(youzi: &Connection, env: Env, access: &data::Access, scene: Scene, s: &Situation) -> Vec<&'static Skill> {
    let janitor = skills::Ctx { files: false, kb: false, text: false, scheduled: true, pdf: false };
    let (asked, ctx) = if scene == Scene::Janitor { (&[][..], janitor) } else { (&s.asked[..], s.ctx) };
    let mut offered = skills::offered(youzi, env, asked, ctx);
    offered.retain(|sk| skill_scenes(sk.key).contains(&scene));
    // 「Seeker 资料」: not when both Seeker and Rater are hidden; the 题库 SKILLs not when Rater is
    offered.retain(|sk| sk.key != skills::SEEKER || [data::SEEKER, data::RATER].iter().any(|m| !access.hidden.iter().any(|h| h == m)));
    offered.retain(|sk| qbank::category(sk.tool).is_none() || !access.hidden.iter().any(|h| h == data::RATER));
    offered
}

/// The tools and their parts of the system message for one reply; None = nothing to offer (every module hidden…).
/// The writing part needs pomelo.db: `with_writing` adds it (the two databases' locks are never held together).
pub fn offer(youzi: &Connection, env: Env, access: &data::Access, scene: Scene, s: &Situation) -> Option<Plan> {
    let skills_now = chosen(youzi, env, access, scene, s);
    let any = !access.offered().is_empty() || [Template::List, Template::Progress].iter().any(|t| !access.made_offered(*t).is_empty());
    let o = Offering { access, situation: s, skills: &skills_now, any };
    let mut tools: Vec<Value> = SPECS.iter().filter(|sp| sp.scenes.contains(&scene)).filter_map(|sp| (sp.define)(&o)).collect();
    // the installed engine's tools that go with these skills (this is where a reply reads its list)
    let keys: Vec<&str> = skills_now.iter().map(|sk| sk.key).collect();
    tools.extend(enginekit::definitions(&keys));
    keep_payable(env, &mut tools);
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
    let asked: &[String] = if scene == Scene::Janitor { &[] } else { &s.asked };
    let forced: Vec<String> = skills_now.iter().filter(|sk| asked.iter().any(|a| a == sk.key)).map(|sk| sk.tool.to_string()).collect();
    let skilled = skills::instructions(&skills_now, asked);
    let verify = scene != Scene::Janitor && skills::verifies(&skills_now);
    let reads_files = skills_now.iter().any(|sk| sk.key == skills::FILES);
    Some(Plan { tools, writing: String::new(), skilled, verify, forced, reads_files, own: scene == Scene::Janitor })
}

/// The writing part of the system message: the names to pick from, for a scene that may propose Pomelo writes.
pub fn with_writing(plan: &mut Plan, pomelo: &Connection, access: &data::Access, today: &str, scene: Scene) {
    if WRITES.contains(&scene) {
        plan.writing = act::instructions(pomelo, access, today).unwrap_or_default();
    }
}

/// The engine tools that cost money stay only in the real app (mock mode has no simulated service through the engine):
/// Mathpix with its keys, Tavily's with 联网搜索's.
fn keep_payable(env: Env, tools: &mut Vec<Value>) {
    let keys = env.keys;
    let real = env.mode == super::Mode::Real;
    let mathpix = real && keys.has(enginekit::ID_ACCOUNT) && keys.has(enginekit::KEY_ACCOUNT);
    let tavily = real && keys.has(skills::web::ACCOUNT);
    tools.retain(|t| {
        let Some(n) = t["function"]["name"].as_str() else { return true };
        !enginekit::metered(n) || if enginekit::MATHPIX.contains(&n) { mathpix } else { tavily }
    });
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
    /// The skill's name (general-pdf-toolkit…).
    pub skill: Option<&'static str>,
    pub description: String,
    pub params: Vec<Param>,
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

fn listed(name: &str, label: &str, group: Group, effect: Effect, cost: Cost, gate: Option<&'static str>, scenes: &[Scene], skill: Option<&str>, def: &Value) -> Listed {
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
        skill: skill.and_then(skill_name),
        description: def["function"]["description"].as_str().unwrap_or("").to_string(),
        params: params_of(def),
    }
}

/// Every tool, as the 手册 shows it: definitions as a reply that may read everything gets them; then the engine's
/// (`cat`: its list as read).
pub fn handbook(cat: &enginekit::Catalog) -> Vec<Listed> {
    let made = vec![
        data::Made { key: "list/0".into(), name: String::new(), template: Template::List },
        data::Made { key: "progress/0".into(), name: String::new(), template: Template::Progress },
    ];
    let access = data::Access { hidden: vec![], cloud: true, cloud_allowed: vec![janitor::MODULE.into()], made };
    let situation = Situation { tables: true, ..Default::default() };
    let all: Vec<&'static Skill> = skills::SKILLS.iter().collect();
    let o = Offering { access: &access, situation: &situation, skills: &all, any: true };
    let mut out: Vec<Listed> = SPECS.iter().filter_map(|s| (s.define)(&o).map(|def| listed(s.name, s.label, s.group, s.effect, s.cost, s.gate, s.scenes, s.skill, &def))).collect();
    for (_, spec) in &cat.tools {
        let skill = enginekit::skill_of(&spec.name);
        let def = engine_core::overrides::to_openai(std::slice::from_ref(spec)).into_iter().next().unwrap_or_default();
        let group = if skill == skills::WEB { Group::Web } else { Group::Files };
        let cost = match (enginekit::metered(&spec.name), enginekit::MATHPIX.contains(&spec.name.as_str())) {
            (true, true) => MATHPIX,
            (true, false) => TAVILY,
            _ => Cost::Free,
        };
        out.push(listed(&spec.name, &spec.name, group, Effect::Read, cost, None, skill_scenes(skill), Some(skill), &def));
    }
    out
}
