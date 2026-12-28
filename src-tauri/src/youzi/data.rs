//! 柚子查数据 (「问我的数据」): read-only lookups the model asks for while answering (tool calls).
//! Rules (requirements.md「柚子 · 懂 Pomelo」, architecture.md「柚子」):
//! - One tool per module (`pomelo_todo` …). Each view runs the module's own read functions, so totals
//!   and derived numbers are the pages' (jobs::stats, finance::assets / totals, todo::agenda …); only
//!   the wording for the model is here. Results are compact Chinese text cut to the room left in the
//!   window ("还有 N 条没列出"); the records shown are kept so the answer can link them.
//! - Never read: 芝麻开门 (no tool exists) and modules hidden in the 模块坞 (no tool offered; a call
//!   anyway is refused). For a cloud model, modules not allowed to go to the cloud (设置 → 柚子,
//!   `data.cloud`) are refused with the sentence the answer starts with. 钱来钱往 goes in two parts, each
//!   with its own switch: 收支 (entries, 固定支出, 预算, monthly totals; allowed by default, 导入账单
//!   is 收支's) and 资产 (accounts, balances, holdings; not sent by default, it keeps the old 钱来钱往
//!   switch). A view, page, record or card goes by its part (`cloud_key`).
//! - 五花八门 / 循序渐进: one tool each (`pomelo_lists`, `pomelo_progress`) for every module made from
//!   it; each made module is hidden / allowed for the cloud on its own (key "list/3"), like a module.
//! - Tool definitions carry no user data (no names, categories, amounts).
//! - 呦呦漫游 (HELP_ONLY): 柚子 drafts its English versions (assistants/site.rs) but never reads it — no tool,
//!   only its 「发给云端」 switch (allowed by default: the site is public once published).
//! - 见字如面: only articles.rs `readable` ones (never a locked one or the trash) are listed, read, quoted or
//!   counted; a page with a locked / trashed one open says only its title.
//! - Nothing here writes Pomelo data.

use super::provider::{Msg, ToolCall};
use super::store::{pref_get, pref_set};
use crate::modules::common::{self, Status as Mark};
use crate::modules::finance::{self, AccountKind, Currency, Flow};
use crate::modules::jobs::{self, Stage};
use crate::modules::custom::{self, Template};
use crate::modules::{articles, bookmarks, books, days, drawing, films, games, kinds, lists, notes, packing, progress, todo};
use crate::AppState;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use tauri::State;

mod life;
mod collections;
mod writing;
mod mock;
mod page;
mod queries;
mod digest;
mod year;
pub use life::*;
use collections::*;
pub(crate) use collections::status_text;
pub use writing::*;
pub use mock::*;
pub use page::*;
pub use queries::*;
pub use digest::*;
pub use year::*;

pub const CLOUD_KEY: &str = "data.cloud";
pub const HIDDEN_KEY: &str = "ui.module_hidden";
/// Rounds of lookups per answer; the next request must answer.
pub const MAX_ROUNDS: usize = 12;
/// At most this much of the window per lookup result.
pub const MAX_RESULT: i64 = 3000;

pub struct Module {
    pub key: &'static str,
    pub label: &'static str,
    pub tool: &'static str,
    cloud: bool,
}

pub const MEDIA_TOOL: &str = "pomelo_media";
const MEDIA_KINDS: &[&str] = &["books", "films", "games"];

pub const MODULES: &[Module] = &[
    Module { key: "todo", label: "一步一步", tool: "pomelo_todo", cloud: true },
    Module { key: "books", label: "摸鱼读读", tool: "pomelo_books", cloud: true },
    Module { key: "films", label: "好奇看看", tool: "pomelo_films", cloud: true },
    Module { key: "games", label: "玩物有志", tool: "pomelo_games", cloud: true },
    Module { key: "drawing", label: "随意画画", tool: "pomelo_drawing", cloud: true },
    Module { key: "packing", label: "出门走走", tool: "pomelo_packing", cloud: true },
    Module { key: "finance", label: "钱来钱往", tool: "pomelo_finance", cloud: false },
    Module { key: "jobs", label: "投石问路", tool: "pomelo_jobs", cloud: true },
    Module { key: "notes", label: "念念不忘", tool: "pomelo_notes", cloud: true },
    Module { key: "articles", label: "见字如面", tool: "pomelo_articles", cloud: true },
    Module { key: "days", label: "来日方长", tool: "pomelo_days", cloud: true },
    Module { key: "bookmarks", label: "一网打尽", tool: "pomelo_bookmarks", cloud: true },
];

/// Modules 柚子 only helps in, never reads: no tool, only a 「发给云端」 switch.
pub const HELP_ONLY: &[Module] = &[Module { key: "site", label: "呦呦漫游", tool: "", cloud: true }, Module { key: "janitor", label: "DevJanitor", tool: "", cloud: true }];

/// 钱来钱往's two parts for the cloud (keys in `data.cloud` and `cloud_allowed`, never "finance").
pub const FIN_FLOW: &str = "finance/flow";
pub const FIN_ASSETS: &str = "finance/assets";
/// (key, label, allowed by default)
const FIN_PARTS: [(&str, &str, bool); 2] = [(FIN_FLOW, "钱来钱往 · 收支", true), (FIN_ASSETS, "钱来钱往 · 资产", false)];

/// The cloud key of a record kind or view of `module`: 钱来钱往's part (account / assets → 资产, the
/// rest → 收支), else the module.
pub fn cloud_key<'a>(module: &'a str, kind: &str) -> &'a str {
    match (module, kind) {
        ("finance", "account" | "assets") => FIN_ASSETS,
        ("finance", _) => FIN_FLOW,
        _ => module,
    }
}

/// 「钱来钱往 · 资产」 for a part's key.
pub fn part_label(key: &str) -> Option<&'static str> {
    FIN_PARTS.iter().find(|p| p.0 == key).map(|p| p.1)
}

/// The `module` of what a skill (skills/) brought from the web.
pub const WEB: &str = "web";
/// Seeker and Rater (assistants, read by the 「Seeker 资料」 skill): each hidden on its own, both for a
/// cloud model only when Seeker's 「允许发给云端」 is on (`access_for` adds SEEKER to `cloud_allowed`).
pub const SEEKER: &str = "seeker";
pub const RATER: &str = "rater";

/// A module 柚子 knows (reads or helps in).
pub fn module(key: &str) -> Option<&'static Module> {
    MODULES.iter().chain(HELP_ONLY).find(|m| m.key == key)
}

// ---------- 设置 → 柚子: 允许发给云端 ----------

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudSetting {
    pub module: String,
    pub label: String,
    pub allowed: bool,
}

/// youzi.db pref: 「发给 MCP」 (pomelo-mcp: local agents, Muse), its own set since 2.1 (youzi 55 copied 「发给云端」 into
/// it); same shape and defaults as `CLOUD_KEY`, without the help-only modules (MCP never helps in them).
pub const MCP_KEY: &str = "mcp.allowed";

/// Per module (youzi.db preferences), then the made ones (allowed unless turned off); unset ones keep
/// their default.
pub fn cloud_settings(conn: &Connection, made: &[Made]) -> Result<Vec<CloudSetting>, String> {
    rules(conn, CLOUD_KEY, made)
}

/// 「发给 MCP」, as `cloud_settings`.
pub fn mcp_settings(conn: &Connection, made: &[Made]) -> Result<Vec<CloudSetting>, String> {
    rules(conn, MCP_KEY, made)
}

fn rules(conn: &Connection, pref: &str, made: &[Made]) -> Result<Vec<CloudSetting>, String> {
    let saved: HashMap<String, bool> = pref_get(conn, pref).ok().flatten().unwrap_or_default();
    let help: &[Module] = if pref == MCP_KEY { &[] } else { HELP_ONLY };
    let fixed = MODULES.iter().chain(help).flat_map(|m| match m.key {
        // 资产 keeps what the one 钱来钱往 switch was
        "finance" => FIN_PARTS
            .iter()
            .map(|(key, label, on)| CloudSetting { module: key.to_string(), label: label.to_string(), allowed: saved.get(*key).or(if *key == FIN_ASSETS { saved.get(m.key) } else { None }).copied().unwrap_or(*on) })
            .collect::<Vec<_>>(),
        _ => vec![CloudSetting { module: m.key.into(), label: m.label.into(), allowed: saved.get(m.key).copied().unwrap_or(m.cloud) }],
    });
    let made = made.iter().map(|m| CloudSetting { module: m.key.clone(), label: m.name.clone(), allowed: saved.get(&m.key).copied().unwrap_or(true) });
    Ok(fixed.chain(made).collect())
}

pub fn set_cloud(conn: &Connection, key: &str, allowed: bool, made: &[Made]) -> Result<(), String> {
    set_rule(conn, CLOUD_KEY, key, allowed, made)
}

pub fn set_mcp(conn: &Connection, key: &str, allowed: bool, made: &[Made]) -> Result<(), String> {
    if HELP_ONLY.iter().any(|m| m.key == key) {
        return Err(format!("没有这个模块：{key}"));
    }
    set_rule(conn, MCP_KEY, key, allowed, made)
}

fn set_rule(conn: &Connection, pref: &str, key: &str, allowed: bool, made: &[Made]) -> Result<(), String> {
    if (module(key).is_none() || key == "finance") && part_label(key).is_none() && !made.iter().any(|m| m.key == key) {
        return Err(format!("没有这个模块：{key}"));
    }
    let mut saved: HashMap<String, bool> = pref_get(conn, pref).ok().flatten().unwrap_or_default();
    saved.insert(key.to_string(), allowed);
    pref_set(conn, pref, &saved)
}

// ---------- what this answer may read ----------

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Access {
    /// Modules hidden in the 模块坞 (pomelo.db `ui.module_hidden`).
    pub hidden: Vec<String>,
    /// The answer comes from a cloud model.
    pub cloud: bool,
    /// Modules that may go to cloud models (made ones by key).
    pub cloud_allowed: Vec<String>,
    /// The modules made from 五花八门 / 循序渐进.
    pub made: Vec<Made>,
}

/// A module made from 五花八门 / 循序渐进, as 柚子 sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct Made {
    pub key: String,
    pub name: String,
    pub template: Template,
}

/// The made modules (pomelo.db).
pub fn made(pomelo: &Connection) -> Vec<Made> {
    custom::all(pomelo).map(|v| v.into_iter().map(|m| Made { key: m.key, name: m.name, template: m.template }).collect()).unwrap_or_default()
}

pub fn custom_keys(pomelo: &Connection) -> Vec<String> {
    made(pomelo).into_iter().map(|m| m.key).collect()
}

pub enum Blocked {
    Hidden,
    Cloud,
}

/// Modules hidden in the 模块坞 (pomelo.db).
pub fn hidden(pomelo: &Connection) -> Vec<String> {
    crate::settings::get(pomelo, HIDDEN_KEY).ok().flatten().and_then(|v| serde_json::from_value::<Vec<String>>(v).ok()).unwrap_or_default()
}

/// Modules allowed to go to cloud models (youzi.db), with the made ones among `customs` (keys).
pub fn cloud_allowed(youzi: &Connection, customs: &[String]) -> Vec<String> {
    let made: Vec<Made> = customs.iter().map(|k| Made { key: k.clone(), name: String::new(), template: Template::List }).collect();
    cloud_settings(youzi, &made).unwrap_or_default().into_iter().filter(|s| s.allowed).map(|s| s.module).collect()
}

/// Modules pomelo-mcp may give (youzi.db 「发给 MCP」), as `cloud_allowed`.
pub fn mcp_allowed(youzi: &Connection, customs: &[String]) -> Vec<String> {
    let made: Vec<Made> = customs.iter().map(|k| Made { key: k.clone(), name: String::new(), template: Template::List }).collect();
    mcp_settings(youzi, &made).unwrap_or_default().into_iter().filter(|s| s.allowed).map(|s| s.module).collect()
}

impl Access {
    fn sends(&self, key: &str) -> bool {
        self.cloud_allowed.iter().any(|a| a == key)
    }
    /// 钱来钱往 as a whole: blocked for the cloud only when neither part may go.
    fn check(&self, m: &Module) -> Result<(), Blocked> {
        if self.hidden.iter().any(|h| h == m.key) {
            Err(Blocked::Hidden)
        } else if self.cloud && !(if m.key == "finance" { self.sends(FIN_FLOW) || self.sends(FIN_ASSETS) } else { self.sends(m.key) }) {
            Err(Blocked::Cloud)
        } else {
            Ok(())
        }
    }
    /// A made module (by key): hidden, or not for this cloud model.
    fn check_made(&self, key: &str) -> Result<(), Blocked> {
        if self.hidden.iter().any(|h| h == key) {
            Err(Blocked::Hidden)
        } else if self.cloud && !self.cloud_allowed.iter().any(|a| a == key) {
            Err(Blocked::Cloud)
        } else {
            Ok(())
        }
    }
    /// This answer may read `module` (柚子's own conversations always).
    pub fn allows(&self, module: &str) -> bool {
        module == "youzi" || self.check_key(module)
    }
    fn check_key(&self, key: &str) -> bool {
        if key == SEEKER || key == RATER {
            return !self.hidden.iter().any(|h| h == key) && (!self.cloud || self.cloud_allowed.iter().any(|a| a == SEEKER));
        }
        // a part by its key; "finance" alone (a lookup from before the split): both parts
        if key == "finance" || part_label(key).is_some() {
            let parts: &[&str] = if key == "finance" { &[FIN_FLOW, FIN_ASSETS] } else { &[key] };
            return !self.hidden.iter().any(|h| h == "finance") && (!self.cloud || parts.iter().all(|p| self.sends(p)));
        }
        match (custom::parse_key(key), Template::parse(key)) {
            (Some(_), _) => self.check_made(key).is_ok(),
            // a result about several made modules: all of them must be readable
            (None, Some(t)) => self.made.iter().filter(|m| m.template == t).all(|m| self.check_made(&m.key).is_ok()),
            _ => module(key).is_some_and(|m| self.check(m).is_ok()),
        }
    }
    /// An earlier result may go to this model (its module is readable and allowed here).
    pub fn may_send(&self, q: &Query) -> bool {
        // what a skill found on the web is no one's private data: it always goes along; files sent with a question too
        // (the 知识库's: chat/generate.rs, by each source)
        q.module.as_deref().is_some_and(|m| m == WEB || m == FILES || self.allows(m))
    }
    /// Made modules of `t` with a tool this time (hidden ones don't count).
    pub(crate) fn made_offered(&self, t: Template) -> Vec<&Made> {
        self.made.iter().filter(|m| m.template == t && !self.hidden.contains(&m.key)).collect()
    }
    /// Modules that have a tool this time (hidden ones don't; cloud-refused ones do, to say so).
    pub fn offered(&self) -> Vec<&'static Module> {
        MODULES.iter().filter(|m| !self.hidden.iter().any(|h| h == m.key)).collect()
    }
    /// Labels of the modules this cloud model may not get (made ones by name).
    fn refused(&self) -> Vec<String> {
        let fixed = self.offered().into_iter().flat_map(|m| match m.key {
            "finance" if self.cloud => {
                let parts: Vec<String> = FIN_PARTS.iter().filter(|p| !self.sends(p.0)).map(|p| p.1.to_string()).collect();
                if parts.len() == FIN_PARTS.len() { vec![m.label.to_string()] } else { parts }
            }
            _ if matches!(self.check(m), Err(Blocked::Cloud)) => vec![m.label.to_string()],
            _ => vec![],
        });
        let made = self.made.iter().filter(|m| matches!(self.check_made(&m.key), Err(Blocked::Cloud))).map(|m| m.name.clone());
        fixed.chain(made).collect()
    }
}

/// 「钱来钱往不发给云端，这部分没看」
fn cloud_sentence(labels: &[&str]) -> String {
    format!("{}不发给云端，这部分没看", labels.join("、"))
}

/// The part of the system message about looking things up.
pub fn instructions(today: &str, access: &Access, names: &[&str]) -> String {
    let wd = common::WEEKDAYS[(common::weekday(today) as usize + 6) % 7];
    let monday = jobs::week_start(today);
    let (last_mon, last_sun) = (common::add_days(&monday, -7), common::add_days(&monday, -1));
    let sunday = common::add_days(&monday, 6);
    let month = &today[..7];
    let mut check = vec![];
    if names.contains(&MEDIA_TOOL) {
        check.push("先用 pomelo_media 的 view=taste 看口味");
    }
    if names.contains(&super::skills::WORKS_TOOL) {
        check.push("支持检索的书影逐部用 pomelo_find_work 核对后再推荐");
    }
    check.push("没有对应作品检索的，用自己的知识推荐，说明可能不准");
    if names.contains(&super::skills::web::TOOL) {
        check.push("明确要联网时用 web_tavily 搜，搜索词不带私人内容");
    }
    let check = check.join("\n  - ");
    let mut s = format!(
        "【查数据】可以用工具查柚儿园里的数据，只能读\n- 柚儿园就是 Pomelo，个人生活记录 App\n\
         - 今天是 {today}（周{wd}）\n\
         - 本周是 {monday} 至 {sunday}，上周是 {last_mon} 至 {last_sun}，本月从 {month}-01 开始\n\
         \n\
         ## 怎么查\n\
         - 问题和这些数据有关时先查再答，可以连查几次，无关的直接回答\n\
         - 没指定时间时，自己选一段时间，在回答里写明看的是哪段\n\
         - 问题后面附了【我正在看的页面】时，「这条」「这个」「这些」指那里打开或选中的记录\n  \
           - 先用它回答，不够再查\n\
         \n\
         ## 怎么答\n\
         - 用提问的语言回答，调用工具前后说的话也一样\n\
         - 合计、平均、占比、变化、天数、预计完成这类数字直接引用查到的，不自己加总或推算\n\
         - 查到的内容里没有的，就说没有记录，不编\n\
         - 提到具体的记录时写出它的完整名称\n  \
           - 结果里的〔task 12〕是种类和编号，只在调用工具时用，回答里不写\n\
         - 推荐书、电影、剧或游戏时，推荐单子里还没有的新作品，不只列读过看过的\n  \
           - {check}\n\
         - 出行清单可能漏了什么，除了查到的，也可以按目的地和天数用常识补充\n\
         \n\
         {}",
        super::cite::INSTRUCTIONS.lines().filter(|line| [super::cite::SEARCH, super::cite::READ].iter().all(|n| !line.contains(*n) || names.contains(n))).collect::<Vec<_>>().join("\n")
    );
    let refused = access.refused();
    if !refused.is_empty() {
        let sentence = cloud_sentence(&refused.iter().map(String::as_str).collect::<Vec<_>>());
        s.push_str(&format!("\n\n## 这次不能看的\n- 这些模块的数据不能发给现在用的云端模型：{}\n- 问题涉及它们时不查，在回答开头写明「{sentence}」", refused.join("、")));
    }
    s
}

// ---------- tool definitions (no user data) ----------

fn tool(name: &str, description: &str, views: &[&str], extra: Value) -> Value {
    let mut props = json!({ "view": { "type": "string", "enum": views } });
    for (k, v) in extra.as_object().into_iter().flatten() {
        props[k] = v.clone();
    }
    json!({ "type": "function", "function": { "name": name, "description": description, "parameters": { "type": "object", "properties": props, "required": ["view"] } } })
}

fn date_param(what: &str) -> Value {
    json!({ "type": "string", "description": format!("{what}，YYYY-MM-DD / YYYY-MM / YYYY") })
}

pub fn media_definition(access: &Access) -> Option<Value> {
    let text = |d: &str| json!({ "type": "string", "description": d });
    let kinds: Vec<&str> = MEDIA_KINDS.iter().copied().filter(|m| access.allows(m)).collect();
    if kinds.is_empty() {
        return None;
    }
    let mut def = tool(MEDIA_TOOL, "查书、影视、游戏的记录和口味\n- taste：4 星以上的、偏好的类型和国家、单中全部名称\n- list：列出作品\n  - 作者、导演或平台，国家、类型、状态、星级\n  - 完成年份、重读、重看、周目、备注\n- stats：按状态、年份、星级统计", &["taste", "list", "stats"], json!({
        "kind": { "type": "string", "enum": kinds },
        "status": { "type": "string", "enum": ["todo", "doing", "done", "unmarked"], "description": "todo 想，doing 在，done 完，unmarked 待标记，只有书影有" },
        "min_rating": { "type": "integer", "description": "最低星级 1～5" },
        "year": text("完成年份 YYYY，重读、重看、周目也算"),
        "keyword": text("名称、作者、导演、平台、国家、类型或备注里的字")
    }));
    def["function"]["parameters"]["required"] = json!(["kind", "view"]);
    Some(def)
}

pub(crate) fn definition(m: &Module) -> Value {
    let text = |d: &str| json!({ "type": "string", "description": d });
    match m.key {
        "todo" => tool(
            m.tool,
            "查「一步一步」的待办，层级是分组 → 目标 → 任务\n- today：今天要做的和今天做完的，含已过期\n- done：一段时间里做完的，默认最近 7 天\n  - 每次重复、打卡、进度记录都算\n- stuck：过期或加了很久还没做的任务，最近没动的目标\n- open：全部没完成的任务\n  - 截止日期、过期天数、加入日期、分组和目标\n- goals：目标的状态、时间段、进度、最近一次有完成的日子",
            &["today", "done", "stuck", "open", "goals"],
            json!({ "from": date_param("done：开始日期"), "to": date_param("done：结束日期"), "keyword": text("open：标题或内容里的字") }),
        ),
        "finance" => tool(
            m.tool,
            "查「钱来钱往」的账\n金额按币种分开：人民币、新加坡元、港币、美元、日元\n只有总资产折成人民币\n- assets：总资产的变化，默认最近半年\n  - 每次更新余额那天的总数、各账户余额、持仓市值\n- entries：收支明细和分类合计，默认本月\n- months：每月按币种、分类的收支合计，默认最近 6 个月\n- budgets：某月的预算和已用，默认本月\n- fixed：固定支出和订阅",
            &["assets", "entries", "months", "budgets", "fixed"],
            json!({
                "from": date_param("开始日期"),
                "to": date_param("结束日期"),
                "flow": { "type": "string", "enum": ["out", "in"], "description": "entries：out 支出，in 收入，不填两种都要" },
                "keyword": text("entries：备注或分类里的字"),
            }),
        ),
        "jobs" => tool(
            m.tool,
            "查「投石问路」的求职投递，等回音满 14 天就该跟进\n- follow_up：现在该跟进的和本周内到期的\n- moves：哪天哪份投递走到哪一步，默认最近 14 天\n- list：投递的现在状态、时间线、渠道、备注\n  - 可按状态、关键词、投递日期筛\n- stats：投出、本周投了、进行中、拿到、漏斗\n  - 最近 12 周每周投了几份、现在的状态分布",
            &["follow_up", "moves", "list", "stats"],
            json!({ "status": text("list：状态名称，如 面试"), "keyword": text("list：公司、岗位、地点或备注里的字"), "from": date_param("moves / list：开始日期，list 按投递日期"), "to": date_param("moves / list：结束日期") }),
        ),
        "drawing" => tool(
            m.tool,
            "查「随意画画」的绘画课，课程下面是课节\n- courses：各门课和全部的进度、下一节\n  - 完成几节、剩几节、最近 6 个月的速度、预计哪个月画完\n- lessons：某门课的课节，可按状态筛",
            &["courses", "lessons"],
            json!({ "course": text("lessons：课程名里的字"), "status": { "type": "string", "enum": ["todo", "doing", "done"], "description": "todo 未开始，doing 进行中，done 已完成" } }),
        ),
        "packing" => tool(
            m.tool,
            "查「出门走走」的出行清单\n- trips：每次出行的出发日期、装好几件\n- trip：某次出行的清单，不填 name 就是最近要出发的\n  - 带上模板和以前出行常带、这次没有的\n- templates：场景模板和里面的物品",
            &["trips", "trip", "templates"],
            json!({ "name": text("trip：出行名里的字") }),
        ),
        "notes" => tool(
            m.tool,
            "查「念念不忘」的随手笔记，正文里写 #标签\n- search：找和某件事有关的笔记，keyword 必填\n  - 含任意一个词就算，命中多的在前\n- recent：一段时间里的笔记全文和常用标签，默认最近 30 天\n- tags：全部标签和各有几条笔记",
            &["search", "recent", "tags"],
            json!({ "keyword": text("search：几个相关的词，空格隔开，如找读书的写「读书 书 阅读 摘抄」"), "tag": text("只看这个标签，含下一级"), "from": date_param("开始日期"), "to": date_param("结束日期") }),
        ),
        "articles" => tool(
            m.tool,
            "查「见字如面」的 Markdown 文章和长笔记\n- search：按词找标题或正文，命中多的在前\n- recent：最近改过的，默认 30 天\n- list：按 list、tag 筛，置顶在前\n- tags：标签和各有几篇\n- read：按 id 读全文，长文用 start 接着读\nread 以外只给标题、标签、日期、开头",
            &["search", "recent", "list", "tags", "read"],
            json!({
                "keyword": text("search：几个相关的词，空格隔开"),
                "tag": text("只看这个标签，含下一级"),
                "list": { "type": "string", "enum": ["all", "pinned", "untagged", "archived"], "description": "all 不含归档的全部，pinned 置顶，untagged 没标签，archived 归档，不填是全部加归档" },
                "from": date_param("最后修改日期的起点"),
                "to": date_param("最后修改日期的终点"),
                "id": { "type": "integer", "description": "read：文章的编号" },
                "start": { "type": "integer", "description": "read：从第几行读起，默认 1" },
            }),
        ),
        "days" => tool(
            m.tool,
            "查「来日方长」的日子：纪念日、倒数日、亲友生日、证件到期\n天数、第几周年、几岁都已算好\n- soon：进了提醒期的、过期的证件、接下来 60 天里的\n- list：全部日子，可按类型、关键词筛\n  - 日期、下一次、还有或已经几天、重复、提醒、备注\n  - 生日还有礼物点子和送过的礼物",
            &["soon", "list"],
            json!({ "kind": { "type": "string", "enum": ["day", "birthday", "document"], "description": "list：day 纪念日和倒数日，birthday 生日，document 证件" }, "keyword": text("list：名称、备注或礼物里的字") }),
        ),
        "bookmarks" => tool(
            m.tool,
            "查「一网打尽」的网址收藏夹，文件夹可以套文件夹\n- tree：按文件夹分层列出全部\n  - 名称、网址、放没放首页\n- search：按名称、网址或文件夹名找，keyword 必填\n  - 空格隔开的词都要有",
            &["tree", "search"],
            json!({ "keyword": text("search：名称、网址或文件夹名里的字") }),
        ),
        _ => Value::Null,
    }
}

pub const LISTS_TOOL: &str = "pomelo_lists";
pub const PROGRESS_TOOL: &str = "pomelo_progress";

pub(crate) fn made_definition(t: Template) -> Value {
    let text = |d: &str| json!({ "type": "string", "description": d });
    match t {
        Template::List => tool(
            LISTS_TOOL,
            "查「五花八门」里自建的清单，如游戏、想去的地方\n每个清单有自己的字段\n- lists：全部清单的名称、字段和类型、条数\n- items：某个清单的条目和每个字段的值",
            &["lists", "items"],
            json!({ "list": text("items：清单名里的字"), "keyword": text("items：名称或文字里的字") }),
        ),
        Template::Progress => tool(
            PROGRESS_TOOL,
            "查「循序渐进」里自建的进度\n分两层，如课程 → 课节、季 → 集，各进度叫法不同\n- overview：每一项完成几节、进行中的、下一节\n  - 最近 6 个月的速度和照此哪个月完成\n- lessons：某一项的每一节，可按状态筛\n  - name 前面可以加进度的名字",
            &["overview", "lessons"],
            json!({ "name": text("lessons：那一项的名字里的字"), "status": { "type": "string", "enum": ["todo", "doing", "done"], "description": "todo 未开始，doing 进行中，done 已完成" } }),
        ),
    }
}

/// The modules' views, then searching across them and reading a result (cite.rs), then the writes (act/): their
/// entries in tools/mod.rs `SPECS`.
#[cfg(test)]
pub fn tools(access: &Access) -> Vec<Value> {
    use super::tools::Handler;
    super::tools::defined(access, &[], |s| matches!(s.handler, Handler::Data | Handler::Search | Handler::Read | Handler::Act))
}

// ---------- running a call ----------

/// A record in a result (opened like a 全局搜索 hit).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rec {
    pub module: String,
    pub kind: String,
    pub id: i64,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day: Option<String>,
}

fn rec(module: &str, kind: &str, id: i64, title: &str) -> Rec {
    Rec { module: module.into(), kind: kind.into(), id, title: title.into(), parent: None, day: None }
}

/// The modules Muse may write (mcp/write.rs), each by its own key.
pub const WRITABLE: [&str; 5] = ["todo", "books", "films", "games", "bookmarks"];

/// Whose lines say which record they are (`tag`): what is written by kind and id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tags {
    None,
    /// `WRITABLE`'s (the 云端 MCP).
    Muse,
    /// Every record's (柚子, where she may propose).
    All,
}

impl Tags {
    pub fn on(self, module: &str) -> bool {
        match self {
            Tags::None => false,
            Tags::Muse => WRITABLE.contains(&module),
            Tags::All => true,
        }
    }
}

/// 「〔task 12〕」: which record a line is, for a reader that writes by kind and id.
pub fn tag(kind: &str, id: i64) -> String {
    format!("〔{kind} {id}〕")
}

/// What a call produced. state: ok | blocked | failed (a write of Muse's, mcp/write.rs: wrote | asked | deleted too).
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub module: Option<String>,
    pub label: String,
    pub state: &'static str,
    /// What the model gets.
    pub text: String,
    pub records: Vec<Rec>,
}

impl Answer {
    /// A call that didn't work: no module, no records.
    pub fn failed(label: impl Into<String>, text: impl Into<String>) -> Answer {
        Answer { module: None, label: label.into(), state: "failed", text: text.into(), records: vec![] }
    }
}

pub(crate) struct Row {
    text: String,
    rec: Option<Rec>,
}

pub(crate) fn row(text: String) -> Row {
    Row { text, rec: None }
}

struct Section {
    title: String,
    rows: Vec<Row>,
}

/// A view's result before cutting: the head always goes, rows while they fit.
pub(crate) struct Found {
    label: String,
    head: Vec<String>,
    sections: Vec<Section>,
}

impl Found {
    pub(crate) fn new(label: String, head: Vec<String>) -> Found {
        Found { label, head, sections: vec![] }
    }
    fn section(mut self, title: &str, rows: Vec<Row>) -> Found {
        self.sections.push(Section { title: title.into(), rows });
        self
    }
    pub(crate) fn rows(self, rows: Vec<Row>) -> Found {
        self.section("", rows)
    }

    pub(crate) fn render(self, budget: i64) -> (String, Vec<Rec>) {
        self.render_as(budget, Tags::None)
    }

    /// `tags`: whose lines say which record they are.
    pub(crate) fn render_as(self, budget: i64, tags: Tags) -> (String, Vec<Rec>) {
        let est = super::context::estimate;
        let mut out: Vec<String> = self.head.clone();
        let mut used: i64 = out.iter().map(|l| est(l) + 1).sum();
        let mut recs = vec![];
        let total: usize = self.sections.iter().map(|s| s.rows.len()).sum();
        let mut shown = 0;
        'all: for s in self.sections {
            if !s.title.is_empty() {
                let t = if s.rows.is_empty() { format!("{}：没有", s.title) } else { format!("{}：", s.title) };
                used += est(&t) + 1;
                out.push(t);
            }
            for mut r in s.rows {
                if let Some(rec) = r.rec.as_ref().filter(|rec| tags.on(&rec.module)) {
                    // (a bookmark's line is indented by its folder)
                    let pad = r.text.len() - r.text.trim_start_matches(' ').len();
                    r.text = format!("{}- {}{}", &r.text[..pad], tag(&rec.kind, rec.id), r.text[pad..].trim_start_matches("- "));
                }
                let cost = est(&r.text) + 1;
                if used + cost > budget {
                    break 'all;
                }
                used += cost;
                out.push(r.text);
                recs.extend(r.rec);
                shown += 1;
            }
        }
        if shown < total {
            out.push(format!("……还有 {} 条没列出（可以缩短时间段或加条件再查）", total - shown));
        }
        (out.join("\n"), recs)
    }
}

/// Runs one call for the model. `budget`: tokens the result may take.
pub fn run(conn: &Connection, access: &Access, name: &str, arguments: &str, today: &str, budget: i64) -> Answer {
    run_as(conn, access, name, arguments, today, budget, Tags::None)
}

/// `run`, with the kind and id before the records of `tags`.
pub fn run_as(conn: &Connection, access: &Access, name: &str, arguments: &str, today: &str, budget: i64, tags: Tags) -> Answer {
    if name == LISTS_TOOL || name == PROGRESS_TOOL {
        return made_run(conn, access, if name == LISTS_TOOL { Template::List } else { Template::Progress }, arguments, today, budget, tags);
    }
    let media_kind = if name == MEDIA_TOOL {
        match Args::parse(arguments).ok().and_then(|a| a.str("kind")).filter(|k| MEDIA_KINDS.contains(&k.as_str())) {
            Some(kind) => Some(kind),
            None => return Answer::failed("没有这个查询", "没有查：kind 只能是 books / films / games。"),
        }
    } else { None };
    let Some(m) = MODULES.iter().find(|m| media_kind.as_ref().map_or(m.tool == name, |k| m.key == k)) else {
        return Answer::failed(format!("没有这个查询：{}", clip(name, 40)), format!("没有叫 {name} 的工具，只能用给出的这些。"));
    };
    match access.check(m) {
        Err(Blocked::Hidden) => {
            return Answer { module: Some(m.key.into()), label: format!("{} · 已隐藏，没看", m.label), state: "blocked", text: format!("没有查：{}在模块坞里隐藏了，柚子不读它的数据。", m.label), records: vec![] }
        }
        Err(Blocked::Cloud) => {
            let sentence = cloud_sentence(&[m.label]);
            return Answer {
                module: Some(m.key.into()),
                label: format!("{} · 不发给云端，没看", m.label),
                state: "blocked",
                text: format!("没有查：{}的数据不发给云端模型。请在回答开头写明「{sentence}」。", m.label),
                records: vec![],
            };
        }
        Ok(()) => {}
    }
    let args = match Args::parse(arguments) {
        Ok(a) => a,
        Err(e) => return failed(m, e),
    };
    let key = cloud_key(m.key, args.view(&FINANCE_VIEWS).unwrap_or(""));
    if access.cloud && !access.allows(key) {
        let label = part_label(key).unwrap_or(m.label);
        let sentence = cloud_sentence(&[label]);
        return Answer {
            module: Some(key.into()),
            label: format!("{label} · 不发给云端，没看"),
            state: "blocked",
            text: format!("没有查：{label}的数据不发给云端模型。请在回答开头写明「{sentence}」。"),
            records: vec![],
        };
    }
    let found = match m.key {
        "todo" => todo_view(conn, &args, today),
        "finance" => finance_view(conn, &args, today),
        "jobs" => jobs_view(conn, &args, today),
        "books" => books_view(conn, &args),
        "films" => films_view(conn, &args),
        "games" => games_view(conn, &args),
        "drawing" => drawing_view(conn, &args, today),
        "packing" => packing_view(conn, &args, today),
        "notes" => notes_view(conn, &args, today),
        "articles" => articles_view(conn, &args, today, budget.min(MAX_RESULT)),
        "days" => days_view(conn, &args, today),
        "bookmarks" => bookmarks_view(conn, &args),
        _ => Err("没有这个模块".into()),
    };
    match found {
        Ok(f) => {
            let label = format!("{} · {}", m.label, f.label);
            let (text, records) = f.render_as(budget.min(MAX_RESULT), tags);
            Answer { module: Some(key.into()), label, state: "ok", text, records }
        }
        Err(e) => failed(m, e),
    }
}

fn failed(m: &Module, e: String) -> Answer {
    Answer { module: Some(m.key.into()), label: format!("{} · 没查成", m.label), state: "failed", text: format!("没查成：{e}"), records: vec![] }
}

struct Args(Value);

impl Args {
    fn parse(s: &str) -> Result<Args, String> {
        if s.trim().is_empty() {
            return Ok(Args(json!({})));
        }
        let v: Value = serde_json::from_str(s).map_err(|_| "参数不是有效的 JSON".to_string())?;
        if v.is_object() {
            Ok(Args(v))
        } else {
            Err("参数要是一个 JSON 对象".into())
        }
    }
    fn str(&self, k: &str) -> Option<String> {
        match &self.0[k] {
            Value::String(s) => Some(s.trim().to_string()).filter(|s| !s.is_empty()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        }
    }
    fn int(&self, k: &str) -> Option<i64> {
        self.0[k].as_i64().or_else(|| self.str(k).and_then(|s| s.parse().ok()))
    }
    fn view<'a>(&self, views: &[&'a str]) -> Result<&'a str, String> {
        match self.str("view") {
            None => Ok(views[0]),
            Some(v) => views.iter().find(|x| **x == v).copied().ok_or_else(|| format!("view 只能是 {}", views.join(" / "))),
        }
    }
    /// [from, to] as days; YYYY-MM / YYYY widen to the whole month / year.
    fn range(&self, from: String, to: String) -> Result<(String, String), String> {
        let f = self.str("from").map(|s| day_of(&s, false)).transpose()?.unwrap_or(from);
        let t = self.str("to").map(|s| day_of(&s, true)).transpose()?.unwrap_or(to);
        if f > t {
            return Err(format!("开始日期 {f} 晚于结束日期 {t}"));
        }
        Ok((f, t))
    }
}

fn day_of(s: &str, end: bool) -> Result<String, String> {
    let s = s.replace('/', "-");
    if !s.is_ascii() {
        return Err(bad_day(&s)); // the model's text: never slice inside a character
    }
    let d = match s.len() {
        4 => format!("{s}-{}", if end { "12-31" } else { "01-01" }),
        7 => {
            let (y, m) = (s[..4].parse::<i64>().map_err(|_| bad_day(&s))?, s[5..].parse::<u32>().map_err(|_| bad_day(&s))?);
            if !(1..=12).contains(&m) {
                return Err(bad_day(&s));
            }
            format!("{s}-{:02}", if end { common::days_in_month(y, m) } else { 1 })
        }
        _ => s.clone(),
    };
    common::check_date(&Some(d.clone()), "日期").map(|_| d).map_err(|_| bad_day(&s))
}

fn bad_day(s: &str) -> String {
    format!("日期格式不对：{s}（应为 2026-10-01 这样的日期）")
}

// ---------- wording ----------

/// One line, at most `n` characters (「…」 when cut).
pub(crate) fn clip(s: &str, n: usize) -> String {
    let flat = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() > n {
        format!("{}…", flat.chars().take(n).collect::<String>())
    } else {
        flat
    }
}

fn plain(s: &str) -> String {
    s.replace("**", "")
}

fn month_text(m: &str) -> String {
    format!("{} 年 {} 月", &m[..4], m[5..7].trim_start_matches('0'))
}

/// 「3 月 12 日」
pub(crate) fn md(d: &str) -> String {
    format!("{} 月 {} 日", d[5..7].trim_start_matches('0'), d[8..10].trim_start_matches('0'))
}

/// 2026 年 9 月 / 2026 年 / 2026 年 9 月 3 日 – 10 月 12 日 …
pub fn span(from: &str, to: &str) -> String {
    let month_end = |d: &str| format!("{}-{:02}", &d[..7], common::days_in_month(d[..4].parse().unwrap_or(2000), d[5..7].parse().unwrap_or(1)));
    if from == to {
        format!("{} 年 {}", &from[..4], md(from))
    } else if from[..4] == to[..4] && &from[4..] == "-01-01" && &to[4..] == "-12-31" {
        format!("{} 年", &from[..4])
    } else if from[..7] == to[..7] && &from[8..] == "01" && to == month_end(to) {
        month_text(from)
    } else if from[..4] == to[..4] {
        format!("{} 年 {} – {}", &from[..4], md(from), md(to))
    } else {
        format!("{} 年 {} – {} 年 {}", &from[..4], md(from), &to[..4], md(to))
    }
}

fn symbol(c: Currency) -> &'static str {
    match c {
        Currency::Cny => "¥",
        Currency::Sgd => "S$",
        Currency::Hkd => "HK$",
        Currency::Usd => "US$",
        Currency::Jpy => "JP¥",
    }
}

fn currency_name(c: Currency) -> &'static str {
    match c {
        Currency::Cny => "人民币",
        Currency::Sgd => "新加坡元",
        Currency::Hkd => "港币",
        Currency::Usd => "美元",
        Currency::Jpy => "日元",
    }
}

/// ¥1,234 / S$12.50 / -¥3 (cents in).
pub fn money(cents: i64, c: Currency) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let a = cents.unsigned_abs();
    let grouped = grouped((a / 100) as i64);
    let frac = if a.is_multiple_of(100) { String::new() } else { format!(".{:02}", a % 100) };
    format!("{sign}{}{grouped}{frac}", symbol(c))
}

fn signed(cents: i64, c: Currency) -> String {
    if cents > 0 {
        format!("+{}", money(cents, c))
    } else {
        money(cents, c)
    }
}

fn percent(part: i64, whole: i64) -> String {
    if whole == 0 {
        return "—".into();
    }
    let p = part as f64 / whole as f64 * 100.0;
    format!("{}{:.1}%", if p > 0.0 { "+" } else { "" }, p)
}

fn number(x: f64) -> String {
    let s = format!("{x:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn stars(r: Option<i64>) -> String {
    r.map(|n| format!("★{n}")).unwrap_or_default()
}

fn join_bits(bits: Vec<String>) -> String {
    bits.into_iter().filter(|b| !b.is_empty()).collect::<Vec<_>>().join(" · ")
}

/// Local "2026-10-01 14:39" of a UTC timestamp.
fn local_minute(conn: &Connection, ts: &str) -> String {
    conn.query_row("SELECT strftime('%Y-%m-%d %H:%M', ?1, 'localtime')", [ts], |r| r.get::<_, Option<String>>(0)).ok().flatten().unwrap_or_else(|| ts.chars().take(16).collect())
}

fn local_day(conn: &Connection, ts: &str) -> String {
    local_minute(conn, ts).chars().take(10).collect()
}

// ---------- commands ----------

#[tauri::command]
pub fn youzi_data_cloud(state: State<AppState>) -> Result<Vec<CloudSetting>, String> {
    let made = state.with_db(|c| Ok(made(c)))?;
    state.youzi.with_db(|c| cloud_settings(c, &made))
}

#[tauri::command]
pub fn youzi_data_cloud_set(state: State<AppState>, module: String, allowed: bool) -> Result<(), String> {
    let made = state.with_db(|c| Ok(made(c)))?;
    state.youzi.with_db(|c| set_cloud(c, &module, allowed, &made))
}

#[cfg(test)]
pub mod tests;
