//! 柚子's tools (2.0 P1): what a reply is offered, put together in one place (`offer`).

#[cfg(test)]
mod tests;

use super::act;
use super::ask;
use super::assistants::janitor::agent as janitor;
use super::assistants::rater::record;
use super::data;
use super::skills::{self, Env};
use rusqlite::Connection;
use serde_json::Value;

/// Where a reply is written.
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
}

/// What this reply has around it besides the scene.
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

/// The tools and their parts of the system message for one reply; None = nothing to offer (every module hidden…).
/// The writing part needs pomelo.db: `with_writing` adds it (the two databases' locks are never held together).
pub fn offer(youzi: &Connection, env: Env, access: &data::Access, scene: Scene, s: &Situation) -> Option<Plan> {
    if scene == Scene::Janitor {
        return Some(janitor_offer(youzi, env, access, s));
    }
    let read_only = scene == Scene::Scheduled;
    let asked = &s.asked;
    let mut offered = skills::offered(youzi, env, asked, s.ctx);
    // 定时任务: no 题库; the file toolboxes stay (their cards wait in the conversation)
    if read_only {
        offered.retain(|s| !s.writes || s.is_file_toolbox());
    }
    // 「Seeker 资料」: not when both Seeker and Rater are hidden; the 题库 SKILLs not when Rater is
    offered.retain(|s| s.key != skills::SEEKER || [data::SEEKER, data::RATER].iter().any(|m| !access.hidden.iter().any(|h| h == m)));
    offered.retain(|s| skills::qbank::category(s.tool).is_none() || !access.hidden.iter().any(|h| h == data::RATER));
    let reads_files = offered.iter().any(|s| s.key == skills::FILES);
    let mut tools = data::tools(access);
    // DevJanitor's results (read only): not when hidden, to the cloud only when allowed
    if !access.hidden.iter().any(|h| h == janitor::MODULE) && (!access.cloud || access.cloud_allowed.iter().any(|a| a == janitor::MODULE)) {
        tools.push(janitor::info_tool());
    }
    if s.tables {
        tools.push(super::office::table_tool());
    }
    if scene == Scene::Record {
        tools.push(record::tool());
    }
    // ASK: for me in a conversation (not a 定时任务, not the 复盘 record, which is a talk anyway), from a cloud model
    if access.cloud && scene == Scene::Chat {
        tools.push(ask::tool());
    }
    if read_only {
        tools.retain(|t| !t["function"]["name"].as_str().is_some_and(act::is_act));
    }
    tools.extend(skills::tools(&offered));
    keep_payable(env, &mut tools);
    if tools.is_empty() {
        return None;
    }
    let forced: Vec<String> = offered.iter().filter(|s| asked.iter().any(|a| a == s.key)).map(|s| s.tool.to_string()).collect();
    let skilled = skills::instructions(&offered, asked);
    Some(Plan { tools, writing: String::new(), skilled, verify: skills::verifies(&offered), forced, reads_files, own: false })
}

/// The writing part of the system message: the names to pick from, for a scene that may propose Pomelo writes.
pub fn with_writing(plan: &mut Plan, pomelo: &Connection, access: &data::Access, today: &str, scene: Scene) {
    if matches!(scene, Scene::Chat | Scene::Record) {
        plan.writing = act::instructions(pomelo, access, today).unwrap_or_default();
    }
}

/// The engine tools that cost money stay only in the real app (mock mode has no simulated service through the engine):
/// Mathpix with its keys, Tavily's with 联网搜索's.
fn keep_payable(env: Env, tools: &mut Vec<Value>) {
    let keys = env.keys;
    let real = env.mode == super::Mode::Real;
    let mathpix = real && keys.has(skills::enginekit::ID_ACCOUNT) && keys.has(skills::enginekit::KEY_ACCOUNT);
    let tavily = real && keys.has(skills::web::ACCOUNT);
    tools.retain(|t| {
        let Some(n) = t["function"]["name"].as_str() else { return true };
        !skills::enginekit::metered(n) || if skills::enginekit::MATHPIX.contains(&n) { mathpix } else { tavily }
    });
}

/// DevJanitor's conversation: its tools (look, the three proposals), 联网搜索 on its own judgment (on and
/// with its Key) and 问我 for a cloud model; no Pomelo data.
fn janitor_offer(youzi: &Connection, env: Env, access: &data::Access, s: &Situation) -> Plan {
    let ctx = skills::Ctx { files: false, kb: false, text: false, scheduled: true, pdf: false };
    let mut web = skills::offered(youzi, env, &[], ctx);
    web.retain(|s| s.key == skills::WEB);
    let mut tools = janitor::tools();
    tools.extend(skills::tools(&web));
    keep_payable(env, &mut tools);
    if access.cloud && !s.unattended {
        tools.push(ask::tool());
    }
    let skilled = skills::instructions(&web, &[]);
    Plan { tools, writing: String::new(), skilled, verify: false, forced: vec![], reads_files: false, own: true }
}
