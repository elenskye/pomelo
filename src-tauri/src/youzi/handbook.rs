//! 柚子手册 (2.0 P1, read only): every tool (tools/), the prompts (prompts.rs) and each 子代理 with the profiles it uses,
//! its prompts and its tools, as the program has them. Nothing here is stored.

use super::assist::{self, Helper};
use super::assistants::rater::qbank;
use super::assistants::seeker::model as seeker_model;
use super::profiles;
use super::prompts;
use super::skills::enginekit;
use super::tools::{self, Scene};
use crate::AppState;
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, Serialize)]
pub struct Use {
    /// Where in the 子代理 it is used (「翻译」「备用」).
    pub label: String,
    /// The profile's name; None = 柚子现在选的.
    pub profile: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Agent {
    /// Its module id (helper-write / helper-fill for the panels' two helpers).
    pub id: &'static str,
    pub name: &'static str,
    pub profiles: Vec<Use>,
    /// prompts.rs keys.
    pub prompts: Vec<&'static str>,
    pub tools: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Handbook {
    pub groups: Vec<&'static str>,
    pub owners: Vec<&'static str>,
    pub tools: Vec<tools::Listed>,
    pub prompts: Vec<prompts::Shown>,
    pub agents: Vec<Agent>,
}

/// A JSON path of a youzi.db preference (None: not set, or not a string).
fn pref_at(c: &Connection, key: &str, path: &str) -> Option<String> {
    c.query_row("SELECT json_extract(value, ?2) FROM preferences WHERE key = ?1 AND json_valid(value)", [key, path], |r| r.get::<_, Option<String>>(0)).optional().ok().flatten().flatten()
}

fn seeker_at(c: &Connection, path: &str) -> Option<String> {
    c.query_row("SELECT json_extract(options, ?1) FROM seeker_settings WHERE json_valid(options) LIMIT 1", [path], |r| r.get::<_, Option<String>>(0)).optional().ok().flatten().flatten()
}

/// The 子代理, as they are set now.
fn agents(c: &Connection) -> Vec<Agent> {
    let names: Vec<(String, String)> = profiles::list(c).unwrap_or_default().into_iter().map(|p| (p.code(), p.name)).collect();
    let name = |code: Option<String>| code.and_then(|code| names.iter().find(|(c, _)| *c == code).map(|(_, n)| n.clone()));
    let one = |label: &str, code: Option<String>| Use { label: label.to_string(), profile: name(code) };
    let tools_of = |scene: Scene| tools::SPECS.iter().filter(|s| s.scenes == [scene]).map(|s| s.name.to_string()).collect::<Vec<_>>();
    let yearly: Option<String> = c.query_row("SELECT model FROM schedules WHERE builtin = 'yearly'", [], |r| r.get(0)).optional().ok().flatten().flatten();
    // Seeker / Rater: the default, then each function that has its own
    let seeker = std::iter::once(one("默认", seeker_at(c, "$.model"))).chain(seeker_model::FUNCTIONS.iter().filter_map(|(k, label)| seeker_at(c, &format!("$.features.{k}.model")).map(|m| one(label, Some(m))))).collect();
    let rater = std::iter::once(one("默认", pref_at(c, "rater.options", "$.model"))).chain(qbank::FEATURES.iter().filter_map(|(k, label)| pref_at(c, "rater.options", &format!("$.features.{k}.model")).map(|m| one(label, Some(m))))).collect();
    let mut janitor_tools = tools_of(Scene::Janitor);
    janitor_tools.extend([super::skills::WEB_TOOL.to_string(), super::ask::TOOL.to_string()]);
    vec![
        Agent { id: "translate", name: "Translator", profiles: vec![one("翻译", pref_at(c, "assistant.translate", "$.settings.model"))], prompts: prompts::of_owner("Translator"), tools: vec![] },
        Agent {
            id: "pub2md",
            name: "Pub2MD",
            profiles: vec![one("工作", pref_at(c, "assistant.pub2md", "$.settings.worker")), one("把关", pref_at(c, "assistant.pub2md", "$.settings.supervisor")), one("备用", pref_at(c, "assistant.pub2md", "$.settings.backup").filter(|b| !b.is_empty()))],
            prompts: prompts::of_owner("Pub2MD"),
            tools: tools_of(Scene::Pub2md),
        },
        Agent { id: "seeker", name: "Seeker", profiles: seeker, prompts: prompts::of_owner("Seeker"), tools: vec![] },
        Agent { id: "rater", name: "Rater", profiles: rater, prompts: prompts::of_owner("Rater"), tools: tools_of(Scene::Record) },
        Agent { id: "importer", name: "Importer", profiles: vec![one("识别账单", pref_at(c, "assistant.importer", "$.model"))], prompts: prompts::of_owner("Importer"), tools: vec![] },
        Agent { id: "janitor", name: "DevJanitor", profiles: vec![one("Agent", pref_at(c, "assistant.janitor", "$.agent.model"))], prompts: prompts::of_owner("DevJanitor"), tools: janitor_tools },
        Agent { id: "atlas", name: "Atlas", profiles: vec![one("年度总结", yearly)], prompts: prompts::of_owner("Atlas"), tools: vec![] },
        Agent { id: "tidy", name: "整理", profiles: vec![one("整理", super::tidy::profile(c).ok())], prompts: prompts::of_owner("整理"), tools: vec![] },
        Agent { id: "helper-write", name: "写", profiles: vec![one("写", assist::model_choice(c, Helper::Write))], prompts: prompts::of_owner("面板帮手 · 写"), tools: vec![] },
        Agent { id: "helper-fill", name: "填", profiles: vec![one("填", assist::model_choice(c, Helper::Fill))], prompts: prompts::of_owner("面板帮手 · 填"), tools: vec![] },
    ]
}

/// The whole 手册. The engine's list is read off the main thread (it may start `engine`).
#[tauri::command]
pub async fn youzi_handbook(app: AppHandle) -> Result<Handbook, String> {
    let cat = tauri::async_runtime::spawn_blocking(enginekit::catalog).await.map_err(|e| e.to_string())?;
    let st = app.state::<AppState>();
    // one lock at a time
    let (today, act) = st.with_db(|c| Ok(prompts::Sources::pomelo(c)))?;
    let (agents, (seeker, rater)) = st.youzi.with_db(|c| Ok((agents(c), prompts::Sources::youzi(c))))?;
    let shown = prompts::shown(&prompts::Sources { today, act, seeker, rater });
    let listed = tools::handbook(&cat);
    let groups = tools::GROUPS.iter().map(|g| g.label()).filter(|g| listed.iter().any(|t| t.group == *g)).collect();
    Ok(Handbook { groups, owners: prompts::OWNERS.to_vec(), tools: listed, prompts: shown, agents })
}
