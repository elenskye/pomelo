//! Pomelo's MCP (requirements「柚子（AI）· MCP」): read only for the Agents on this Mac; Muse (云端) may write too (below). `pomelo-mcp` (src/bin) is started by an Agent on
//! this Mac (Claude Code…) and speaks MCP over stdin / stdout: JSON-RPC, one message a line; only initialize, ping,
//! tools/list and tools/call (notifications are taken and dropped). Nothing else is printed to stdout.
//! - The databases are opened read only (`SQLITE_OPEN_READ_ONLY`), each call anew, so it works with Pomelo closed and sees
//!   what Pomelo wrote a moment ago. A database of another version than this build's is refused (open Pomelo once).
//! - What it gives: the tools whose entry lists `Scene::Mcp` (tools/mod.rs `for_mcp`): the modules' views, the made
//!   modules', 搜索 by words only (search.db as it is; by meaning needs the vector service) and 读整条 of a result of
//!   this process's searches. Gated as a cloud model's reply is, by its own switches: hidden modules have no tool, the
//!   「发给 MCP」 ones (youzi.db `data::MCP_KEY`, 2.1; the 手册 sets them) refuse. Never: 芝麻开门, the 记忆本, conversations, the 知识库, Seeker (no entry lists Mcp).
//! - The switch is youzi.db pref `mcp.enabled`, off by default: initialize, tools/list and every call say it is off.
//!   Set from the 手册 (`youzi_mcp_set`; a setting: no undo).
//! - Over HTTP too: `pomelo-mcp --http` (`http.rs`, scratch data only) and the app's own 云端 MCP (`remote.rs`: the real data, a tunnel, OAuth).
//! - The 云端 one (`Server::remote`) also writes 待办、书单、影单、游戏单、一网打尽 (`write.rs`, through a `Desk`), so what it reads of
//!   those says each record's kind and id (`records.rs`). A server without a desk has none of it.
//! - Every call is logged in `<data dir>/mcp.log` (JSON lines appended, cut to the last `LOG_KEEP`; tool, label, state — no data but the names in a label), not
//!   in a database; the 手册 shows it (`youzi_mcp`).

use crate::db;
use crate::paths::DataPaths;
use crate::search::query;
use crate::youzi::{cite, data, store, tools};
use crate::AppState;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub mod http;
pub mod oauth;
pub mod remote;
pub mod write;

use crate::records;

/// youzi.db pref: the switch (Agents on this Mac).
pub const ENABLED: &str = "mcp.enabled";
/// youzi.db pref: Muse's own switch (over HTTP through the tunnel, `remote.rs`).
pub const REMOTE: &str = "mcp.remote";
/// The log, in the data folder.
pub const LOG: &str = "mcp.log";
const LOG_KEEP: usize = 200;
/// The executable, beside Pomelo's own in the app.
pub const COMMAND: &str = "pomelo-mcp";
/// The protocol versions answered as asked (else the newest).
const PROTOCOLS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// What a result may take (as a reply's lookups).
const BUDGET: i64 = data::MAX_RESULT;
const SEARCH_RESULTS: usize = 12;
const TODO_READ: &str = "pomelo_todo";

pub const OFF: &str = "柚儿园的 MCP 没开：在柚子手册「服务」里打开。";
/// What `initialize` tells an Agent on this Mac.
const INSTRUCTIONS: &str = "柚儿园（Pomelo OS）里 Elen 的个人记录，只读：各模块的查询、按字搜索和读整条。有的模块 Elen 设成不给（会说明），不要猜它的内容。";
const REMOTE_OFF: &str = "柚儿园没开云端 MCP：在柚子手册「服务」里打开。";

/// The two databases, read only.
pub struct Dbs {
    pub pomelo: Connection,
    pub youzi: Connection,
}

fn open_ro(path: &Path, what: &str) -> Result<Connection, String> {
    if !path.exists() {
        return Err(format!("没有找到{what}：先打开一次柚儿园。"));
    }
    let c = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX | OpenFlags::SQLITE_OPEN_URI).map_err(|e| format!("{what}打不开：{e}"))?;
    let _ = c.busy_timeout(std::time::Duration::from_secs(5));
    Ok(c)
}

fn same_version(c: &Connection, latest: i64, what: &str) -> Result<(), String> {
    match db::user_version(c)? {
        v if v == latest => Ok(()),
        v if v < latest => Err(format!("{what}还是旧版本：先打开一次柚儿园，让它升级。")),
        _ => Err(format!("{what}比这个命令新：用新版柚儿园里带的 {COMMAND}。")),
    }
}

pub fn open(paths: &DataPaths) -> Result<Dbs, String> {
    let pomelo = open_ro(&paths.db, "柚儿园的数据")?;
    same_version(&pomelo, db::MIGRATIONS.last().map_or(0, |m| m.version), "柚儿园的数据")?;
    let youzi = open_ro(&paths.youzi_db, "柚子的数据")?;
    same_version(&youzi, store::MIGRATIONS.last().map_or(0, |m| m.version), "柚子的数据")?;
    Ok(Dbs { pomelo, youzi })
}

pub fn enabled(youzi: &Connection) -> bool {
    switch(youzi, ENABLED)
}

pub fn switch(youzi: &Connection, key: &str) -> bool {
    store::pref_get::<bool>(youzi, key).ok().flatten().unwrap_or(false)
}

/// What an Agent may read now: as a cloud model's reply, by 「发给 MCP」 (and hidden modules).
pub fn access(pomelo: &Connection, youzi: &Connection) -> data::Access {
    access_with(data::hidden(pomelo), data::made(pomelo), youzi)
}

/// `access` from what pomelo.db said (the app reads it first and takes one lock at a time).
fn access_with(hidden: Vec<String>, made: Vec<data::Made>, youzi: &Connection) -> data::Access {
    let keys: Vec<String> = made.iter().map(|m| m.key.clone()).collect();
    data::Access { hidden, cloud: true, cloud_allowed: data::mcp_allowed(youzi, &keys), made }
}

/// pomelo_search's description here: by words only, no conversations.
const SEARCH_DESCRIPTION: &str = "按字跨模块搜 Elen 在柚儿园里的记录\n内容分散在各处时用，如「有没有提到过某某」\n- 范围：待办、书影游、绘画、出行、记账、投递、笔记、文章\n  - 重要的日子、收藏的网址、自建的清单 list 和进度 progress\n- 只按字找，换几个关键词多搜几次\n- 结果带编号 [n]，看某条的全部内容用 pomelo_read";

/// The tools as MCP lists them.
pub fn list(access: &data::Access) -> Vec<Value> {
    tools::for_mcp(access)
        .into_iter()
        .map(|(spec, def)| {
            let f = &def["function"];
            let mut input = f["parameters"].clone();
            let mut description = f["description"].as_str().unwrap_or("");
            if spec.name == cite::SEARCH {
                description = SEARCH_DESCRIPTION;
                input["properties"]["query"]["description"] = json!("要找的字，如「租房」，空格隔开几个词");
            }
            json!({
                "name": spec.name,
                "title": spec.label,
                "description": description,
                "inputSchema": input,
                "annotations": { "title": spec.label, "readOnlyHint": true, "openWorldHint": false },
            })
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogEntry {
    pub at: String,
    pub tool: String,
    pub label: String,
    /// ok · blocked · failed · off; Muse's writes: wrote · asked (a delete listed for the 站主's yes, nothing deleted) · deleted
    pub state: String,
    /// Who read: none = an Agent on this Mac, `muse` = over HTTP.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
}

/// The last `n` reads (at most `LOG_KEEP`), newest first.
pub fn recent(root: &Path, n: usize) -> Vec<LogEntry> {
    let text = std::fs::read_to_string(root.join(LOG)).unwrap_or_default();
    text.lines().rev().filter_map(|l| serde_json::from_str(l).ok()).take(n.min(LOG_KEEP)).collect()
}

/// One line appended (several MCP processes may log at once: an append of one line doesn't lose another's); past
/// twice `LOG_KEEP` lines it is cut back to the last `LOG_KEEP` through a temporary file renamed over it.
fn log(root: &Path, e: &LogEntry) {
    let path = root.join(LOG);
    let line = serde_json::to_string(e).unwrap_or_default() + "\n";
    let appended = std::fs::OpenOptions::new().create(true).append(true).open(&path).and_then(|mut f| f.write_all(line.as_bytes()));
    if appended.is_err() {
        return;
    }
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.len() <= LOG_KEEP * 2 {
        return;
    }
    let keep = lines[lines.len() - LOG_KEEP..].join("\n") + "\n";
    let tmp = root.join(format!("{LOG}.{}.tmp", std::process::id()));
    if std::fs::write(&tmp, keep).is_ok() && std::fs::rename(&tmp, &path).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

fn now(c: &Connection) -> String {
    c.query_row("SELECT strftime('%Y-%m-%d %H:%M:%S', 'now', 'localtime')", [], |r| r.get(0)).unwrap_or_default()
}

/// One Agent's session (one process, or one HTTP session): its searches' numbers, for pomelo_read.
pub struct Server {
    paths: DataPaths,
    sources: cite::Sources,
    /// Over HTTP: what Muse writes with. None = an Agent on this Mac (read only). Also says which switch it answers by
    /// (`REMOTE` / `ENABLED`) and who it logs as.
    desk: Option<Arc<write::Desk>>,
    /// Whose request this is (the sign-in's grant; http.rs sets it before each one).
    grant: String,
}

fn rpc_error(id: &Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}
fn rpc_result(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}
fn text_result(text: &str, error: bool) -> Value {
    json!({ "content": [{ "type": "text", "text": text }], "isError": error })
}

impl Server {
    pub fn new(root: PathBuf) -> Server {
        Server { paths: DataPaths::new(root), sources: cite::Sources::default(), desk: None, grant: String::new() }
    }

    /// Over HTTP: Muse's switch, logged as Muse, may write.
    pub fn remote(root: PathBuf, desk: Arc<write::Desk>) -> Server {
        Server { desk: Some(desk), ..Server::new(root) }
    }

    /// Whose the next messages are (a shared session serves several).
    pub fn for_grant(&mut self, grant: &str) -> &mut Server {
        self.grant = grant.to_string();
        self
    }

    fn on(&self, youzi: &Connection) -> Result<(), String> {
        let remote = self.desk.is_some();
        match (remote, switch(youzi, if remote { REMOTE } else { ENABLED })) {
            (_, true) => Ok(()),
            (false, false) => Err(OFF.into()),
            (true, false) => Err(REMOTE_OFF.into()),
        }
    }

    /// The databases, and whether the switch is on.
    fn ready(&self) -> Result<Dbs, String> {
        let dbs = open(&self.paths)?;
        self.on(&dbs.youzi)?;
        Ok(dbs)
    }

    /// One message; None for a notification (or a response from the client).
    pub fn handle(&mut self, msg: &Value) -> Option<Value> {
        let method = msg["method"].as_str()?;
        let Some(id) = msg.get("id").filter(|v| !v.is_null()) else { return None };
        Some(match method {
            "initialize" => match self.ready() {
                Ok(_) => {
                    let asked = msg["params"]["protocolVersion"].as_str().unwrap_or("");
                    let version = PROTOCOLS.into_iter().find(|v| *v == asked).unwrap_or(PROTOCOLS[0]);
                    rpc_result(
                        id,
                        json!({
                            "protocolVersion": version,
                            "capabilities": { "tools": {} },
                            "serverInfo": { "name": "pomelo", "title": "柚儿园", "version": env!("CARGO_PKG_VERSION") },
                            "instructions": if self.desk.is_some() { write::INSTRUCTIONS } else { INSTRUCTIONS },
                        }),
                    )
                }
                Err(e) => rpc_error(id, -32000, &e),
            },
            "ping" => rpc_result(id, json!({})),
            "tools/list" => match self.ready() {
                Ok(dbs) => {
                    let access = access(&dbs.pomelo, &dbs.youzi);
                    let mut tools = list(&access);
                    if self.desk.is_some() {
                        write::extend_reads(&mut tools, &access);
                        tools.extend(write::tools(&access));
                    }
                    rpc_result(id, json!({ "tools": tools }))
                }
                Err(e) => rpc_error(id, -32000, &e),
            },
            "tools/call" => {
                let name = msg["params"]["name"].as_str().unwrap_or("");
                let args = msg["params"].get("arguments").filter(|a| a.is_object()).cloned().unwrap_or_else(|| json!({}));
                rpc_result(id, self.call(name, &args.to_string()))
            }
            _ => rpc_error(id, -32601, &format!("不支持 {method}")),
        })
    }

    /// tools/call's result (a refusal is a result too, with isError).
    pub fn call(&mut self, name: &str, arguments: &str) -> Value {
        let dbs = match open(&self.paths) {
            Ok(d) => d,
            Err(e) => return text_result(&e, true),
        };
        let via = self.desk.is_some().then(|| "muse".to_string());
        let entry = |label: &str, state: &str| LogEntry { at: now(&dbs.pomelo), tool: name.to_string(), label: label.to_string(), state: state.to_string(), via: via.clone() };
        if let Err(off) = self.on(&dbs.youzi) {
            log(&self.paths.root, &entry("没开", "off"));
            if let Some(desk) = &self.desk {
                desk.forget();
            }
            return text_result(&off, true);
        }
        if let Some(desk) = self.desk.as_deref().filter(|_| write::is(name)) {
            let done = write::run(&write::Call { desk, grant: &self.grant, pomelo: &dbs.pomelo, youzi: &dbs.youzi }, name, arguments);
            log(&self.paths.root, &entry(&done.label, done.state));
            // nothing was written, whatever the reason: an error, so it can't be taken for done
            return text_result(&done.text, matches!(done.state, "failed" | "blocked" | "off"));
        }
        let access = access(&dbs.pomelo, &dbs.youzi);
        let alias = tools::current_call(name, arguments).filter(|(n, _)| n == data::MEDIA_TOOL);
        let (name, arguments) = alias.as_ref().map_or((name, arguments), |(n, a)| (n.as_str(), a.as_str()));
        let offered = name == data::MEDIA_TOOL || tools::for_mcp(&access).into_iter().any(|(s, _)| s.name == name);
        let direct = self.desk.as_ref().and_then(|_| read_directly(&dbs.pomelo, &access, name, arguments));
        let answer = if let Some(a) = direct {
            a
        } else if !offered {
            data::Answer::failed(format!("没有这个工具：{}", data::clip(name, 40)), format!("没有叫 {name} 的工具（隐藏了的模块没有工具），只能用 tools/list 列出的这些。"))
        } else {
            let today = crate::modules::todo::today(&dbs.pomelo).unwrap_or_default();
            match tools::handler(name) {
                Some(tools::Handler::Search) => {
                    let mut a = self.search(&dbs.pomelo, &access, arguments);
                    if self.desk.is_some() {
                        a.text = records::tag_found(&a.text, &self.sources, data::Tags::Muse);
                    }
                    a
                }
                Some(tools::Handler::Read) => cite::read_with(&access, &self.sources, arguments, BUDGET, |module, kind, id| {
                    if module == "youzi" {
                        return Err("和柚子的对话不给".into());
                    }
                    if let Some(k) = records::Kind::parse(kind).filter(|k| self.desk.is_some() && records::Kind::MCP.contains(k) && k.module() == module) {
                        return records::show(&dbs.pomelo, k, id, true);
                    }
                    data::record_text(&dbs.pomelo, &today, &data::PageRef { kind: kind.into(), id }).map(|(_, text, _)| text)
                }),
                _ => data::run_as(&dbs.pomelo, &access, name, arguments, &today, BUDGET, if self.desk.is_some() { data::Tags::Muse } else { data::Tags::None }),
            }
        };
        log(&self.paths.root, &entry(&answer.label, answer.state));
        let text = if answer.state == "blocked" { blocked_text(&answer) } else { answer.text };
        text_result(&text, answer.state == "failed")
    }

    /// pomelo_search by words, over search.db as it is.
    fn search(&mut self, pomelo: &Connection, access: &data::Access, arguments: &str) -> data::Answer {
        let req = match cite::request(access, arguments) {
            Ok(r) => r,
            Err(a) => return a,
        };
        let failed = |e: String| data::Answer::failed(format!("搜索「{}」· 没搜成", data::clip(&req.text, 20)), format!("没搜成：{e}"));
        let search = match open_ro(&self.paths.search_db, "搜索索引").and_then(|c| same_version(&c, crate::search::store::VERSION, "搜索索引").map(|_| c)) {
            Ok(c) => c,
            Err(e) => return failed(e),
        };
        let customs = data::custom_keys(pomelo);
        let mask = search_mask(&req.modules, access);
        let exclude = query::excluded(&customs, &req.modules, &access.hidden, Some(&access.cloud_allowed));
        match query::found_by_words(&search, &req.text, mask, &exclude, SEARCH_RESULTS) {
            Ok(found) => cite::results(&req.text, &query::Answer { found, note: None }, &mut self.sources, BUDGET),
            Err(e) => failed(e),
        }
    }
}

/// Muse's own ways to read what it may write: pomelo_todo's `tree`, pomelo_read by `kind` and `id`. None: not one of them.
fn read_directly(pomelo: &Connection, access: &data::Access, name: &str, arguments: &str) -> Option<data::Answer> {
    let a: Value = serde_json::from_str(arguments).ok()?;
    let word = |k: &str| a[k].as_str().map(|s| s.trim().to_string()).or_else(|| a[k].as_i64().map(|n| n.to_string())).filter(|s| !s.is_empty());
    let failed = |label: String, e: String| data::Answer::failed(label, format!("没读成：{e}"));
    match name {
        // (refused modules answer as every view of theirs does)
        TODO_READ if a["view"] == "tree" && access.allows("todo") => Some(match records::tree(pomelo, word("group").as_deref(), word("goal").as_deref(), BUDGET) {
            Ok((label, text)) => data::Answer { module: Some("todo".into()), label: format!("{} · {label}", records::module_label("todo")), state: "ok", text, records: vec![] },
            Err(e) => failed(format!("{} · 没读成", records::module_label("todo")), e),
        }),
        cite::READ if a["n"].is_null() && !(a["kind"].is_null() && a["id"].is_null()) => {
            let (Some(kind), Some(id)) = (word("kind").and_then(|k| records::Kind::parse(&k)).filter(|k| records::Kind::MCP.contains(k)), word("id").and_then(|i| i.parse::<i64>().ok())) else {
                return Some(failed("读全文 · 没读成".into(), "kind（task / goal / group / log / book / film / game / bookmark）和 id 要一起写".into()));
            };
            let module = records::module_label(kind.module());
            if !access.allows(kind.module()) {
                return Some(data::Answer { module: Some(kind.module().into()), label: format!("{module} · 没读"), state: "blocked", text: "没读".into(), records: vec![] });
            }
            Some(match records::show(pomelo, kind, id, true).and_then(|text| Ok((records::name(pomelo, kind, id)?, text))) {
                Ok((called, text)) => {
                    let whole = crate::youzi::context::estimate(&text) <= BUDGET;
                    let text = if whole { text } else { text.chars().take(BUDGET as usize).collect::<String>() + "……（后面略）" };
                    data::Answer { module: Some(kind.module().into()), label: format!("{module} · 读了{called}"), state: "ok", text, records: vec![] }
                }
                Err(e) => failed(format!("{module} · 没读成"), e),
            })
        }
        _ => None,
    }
}

/// The sources pomelo_search looks in: as a cloud model's search, without 柚子's own (conversations are never given), so
/// they take none of the results' places.
fn search_mask(modules: &[String], access: &data::Access) -> u32 {
    let youzi = crate::search::sources::SOURCES.iter().enumerate().filter(|(_, s)| s.module == "youzi").fold(0u32, |m, (i, _)| m | 1 << i);
    query::allowed(modules, &[], &access.hidden, Some(&access.cloud_allowed)) & !youzi
}

/// A refused module, said for an Agent (not the wording a reply starts with).
fn blocked_text(a: &data::Answer) -> String {
    let what = a.label.split(" · ").next().unwrap_or("这个模块");
    if a.label.contains("隐藏") {
        format!("没有查：「{what}」在柚儿园里隐藏了，MCP 不给。")
    } else if a.text.starts_with("没读") {
        "没有读：这条记录所在的模块现在不给（隐藏了，或在柚儿园里设成不发给 MCP）。".into()
    } else {
        format!("没有查：「{what}」在柚儿园里设成不发给 MCP，不给。")
    }
}

/// Serves one Agent until its input ends.
pub fn serve(root: PathBuf, input: impl BufRead, mut output: impl Write) -> std::io::Result<()> {
    let mut server = Server::new(root);
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(msg) => server.handle(&msg),
            Err(e) => Some(rpc_error(&Value::Null, -32700, &format!("读不懂：{e}"))),
        };
        if let Some(r) = reply {
            writeln!(output, "{r}")?;
            output.flush()?;
        }
    }
    Ok(())
}

/// `pomelo-mcp`'s main: the data folder as Pomelo's own (this build's; `POMELO_DATA_DIR` overrides). `--http [addr]`:
/// over HTTP (`http.rs`), else stdin / stdout.
pub fn main() {
    let Some(root) = crate::paths::root_at_start() else {
        eprintln!("找不到用户文件夹");
        std::process::exit(1);
    };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match args.iter().position(|a| a == "--http") {
        Some(i) => http::serve(root, args.get(i + 1).map_or(http::DEFAULT_ADDR, String::as_str)),
        None => serve(root, std::io::stdin().lock(), std::io::stdout().lock()).map_err(|e| e.to_string()),
    };
    if let Err(e) = done {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

// ---------- the 手册 ----------

#[derive(Debug, Clone, Serialize)]
pub struct McpState {
    pub enabled: bool,
    /// The executable beside this one.
    pub command: String,
    /// The lines that add it to each Agent (Claude Code, Muse Code).
    pub lines: Vec<AgentLine>,
    /// 「发给 MCP」 per module (hidden ones left out: never given).
    pub rules: Vec<data::CloudSetting>,
    pub log: Vec<LogEntry>,
    /// Muse over HTTP.
    pub remote: remote::RemoteView,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentLine {
    pub agent: String,
    pub line: String,
}

/// The line for Claude Code (a scratch data folder goes along).
pub fn line(command: &str, overridden: Option<&Path>) -> String {
    let env = overridden.map(|p| format!("-e {}=\"{}\" ", crate::paths::DATA_DIR_ENV, p.display())).unwrap_or_default();
    format!("claude mcp add pomelo {env}-- \"{command}\"")
}

/// The line for Muse Code (`muse mcp add <name> -- <command>`; a scratch data folder through `env`).
pub fn muse_line(command: &str, overridden: Option<&Path>) -> String {
    let env = overridden.map(|p| format!("env {}=\"{}\" ", crate::paths::DATA_DIR_ENV, p.display())).unwrap_or_default();
    format!("muse mcp add pomelo -- {env}\"{command}\"")
}

/// 「发给 MCP」 as the 手册 lists them (hidden modules left out: never given).
pub fn shown_rules(state: &AppState) -> Result<Vec<data::CloudSetting>, String> {
    let (hidden, made) = state.with_db(|c| Ok((data::hidden(c), data::made(c))))?;
    let rules = state.youzi.with_db(|c| data::mcp_settings(c, &made))?;
    Ok(rules.into_iter().filter(|r| !hidden.iter().any(|h| *h == r.module || (h == "finance" && data::part_label(&r.module).is_some()))).collect())
}

#[tauri::command]
pub async fn youzi_mcp(app: tauri::AppHandle) -> Result<McpState, String> {
    tauri::async_runtime::spawn_blocking(move || mcp_state(&app)).await.map_err(|e| e.to_string())?
}

fn mcp_state(app: &tauri::AppHandle) -> Result<McpState, String> {
    use tauri::Manager;
    let state = app.state::<AppState>();
    let enabled = state.youzi.with_db(|c| Ok(enabled(c)))?;
    let rules = shown_rules(&state)?;
    let command = std::env::current_exe().map(|p| p.with_file_name(COMMAND).display().to_string()).unwrap_or_default();
    let overridden = std::env::var_os(crate::paths::DATA_DIR_ENV).map(PathBuf::from);
    let lines = vec![
        AgentLine { agent: "Claude Code".into(), line: line(&command, overridden.as_deref()) },
        AgentLine { agent: "Muse Code".into(), line: muse_line(&command, overridden.as_deref()) },
    ];
    Ok(McpState { enabled, lines, command, rules, log: recent(&state.paths.root, 50), remote: remote::view(app)? })
}

/// 「发给 MCP」 for one module (a setting: no undo).
#[tauri::command]
pub fn youzi_mcp_rule_set(state: tauri::State<AppState>, module: String, allowed: bool) -> Result<(), String> {
    let made = state.with_db(|c| Ok(data::made(c)))?;
    state.youzi.with_db(|c| data::set_mcp(c, &module, allowed, &made))
}

#[tauri::command]
pub fn youzi_mcp_set(state: tauri::State<AppState>, on: bool) -> Result<(), String> {
    state.youzi.with_db(|c| store::pref_set(c, ENABLED, &on))
}

/// Made-up data in an empty folder, for the tests (here and tests/mcp.rs, which starts the real executable): a task due
/// today, a birthday, a book; 摸鱼读读 not given to MCP, 念念不忘 hidden; the search index built; both switches `on`.
#[doc(hidden)]
pub fn sample(root: &Path, on: bool) -> Result<(), String> {
    let paths = DataPaths::new(root.to_path_buf());
    paths.ensure()?;
    let mut pomelo = db::open(&paths.db)?;
    db::migrate_with(&mut pomelo, db::MIGRATIONS, None)?;
    let today = crate::modules::todo::today(&pomelo)?;
    fn from<T: serde::de::DeserializeOwned>(v: Value) -> Result<T, String> {
        serde_json::from_value(v).map_err(|e| e.to_string())
    }
    let g = crate::modules::todo::create_group_with(&pomelo, "学习", None)?.id;
    crate::modules::todo::create_task_on(&pomelo, from(json!({ "groupId": g, "title": "交开题报告", "dueDate": today }))?, &today)?;
    crate::modules::days::create(&pomelo, from(json!({ "kind": "birthday", "name": "妈妈", "date": "1965-10-19" }))?, &today)?;
    pomelo.execute("INSERT INTO books (title, status) VALUES ('小王子', 'done')", []).map_err(|e| e.to_string())?;
    crate::settings::set(&pomelo, data::HIDDEN_KEY, &json!(["notes"]))?;
    let youzi = store::open(&paths.youzi_db, &paths.backups)?;
    data::set_mcp(&youzi, "books", false, &[])?;
    store::pref_set(&youzi, ENABLED, &on)?;
    store::pref_set(&youzi, REMOTE, &on)?;
    let search = crate::search::store::open(&paths.search_db)?;
    for (i, s) in crate::search::sources::SOURCES.iter().enumerate().filter(|(_, s)| s.db == crate::search::sources::Db::Pomelo) {
        crate::search::indexer::apply(&search, i, crate::search::sources::read(&pomelo, s)?)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
