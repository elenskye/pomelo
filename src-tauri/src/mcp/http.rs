//! 只读 MCP over HTTP (2.1 P4, roadmap「P4 Muse 实测」): `pomelo-mcp --http [addr]` serves the same `Server` as stdio, as
//! MCP's Streamable HTTP, for Muse (its servers call in through a tunnel: `cloudflared tunnel --url http://<addr>`).
//! - One endpoint (`/mcp`, `/` too): POST a JSON-RPC message (or an array) → `application/json` (no SSE: nothing is ever
//!   pushed); notifications / responses only → 202. GET → 405 (no stream); DELETE ends the session.
//! - Sessions: `initialize` makes one (`Mcp-Session-Id`, random), its own `Server` (pomelo_read's numbers); an unknown id
//!   → 404 (the client initializes again); no id → one shared session (lenient clients). At most `SESSIONS`, oldest out.
//! - No sign-in yet (P4 finds out what Muse wants; the OAuth paths answer 404 = none), so it only serves a scratch folder:
//!   `POMELO_DATA_DIR` set and not the installed app's (`scratch_only`). P5 brings the sign-in, the switch, the fixed address.
//! - Each request is told on stderr (method, path, headers' names, user agent, RPC methods / tools, status; no data, no
//!   header values but those), to see what a client sends.

use super::{rpc_error, Server};
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::path::{Path, PathBuf};

pub const DEFAULT_ADDR: &str = "127.0.0.1:8765";
const SESSIONS: usize = 32;
const BODY_MAX: u64 = 1 << 20;
const SESSION_HEADER: &str = "Mcp-Session-Id";

/// What a request gets back.
#[derive(Debug)]
pub struct Reply {
    pub status: u16,
    pub body: Option<String>,
    /// A new session's id (initialize).
    pub session: Option<String>,
    /// What the RPC asked for (stderr).
    pub asked: String,
}

impl Reply {
    fn plain(status: u16) -> Reply {
        Reply { status, body: None, session: None, asked: String::new() }
    }
}

/// The sessions of one HTTP server.
pub struct Http {
    root: PathBuf,
    sessions: HashMap<String, Server>,
    order: VecDeque<String>,
    shared: Server,
}

fn new_id() -> String {
    let mut b = [0u8; 16];
    let _ = getrandom::fill(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// "initialize(Muse 1.2, 2025-06-18)" · "tools/call(pomelo_todo)" · "notifications/initialized"
fn asked(msg: &Value) -> String {
    let m = msg["method"].as_str().unwrap_or("?");
    let p = &msg["params"];
    match m {
        "initialize" => format!("{m}({} {}, {})", p["clientInfo"]["name"].as_str().unwrap_or("?"), p["clientInfo"]["version"].as_str().unwrap_or(""), p["protocolVersion"].as_str().unwrap_or("?")),
        "tools/call" => format!("{m}({})", p["name"].as_str().unwrap_or("?")),
        _ => m.to_string(),
    }
}

impl Http {
    pub fn new(root: PathBuf) -> Http {
        Http { shared: Server::new(root.clone()), root, sessions: HashMap::new(), order: VecDeque::new() }
    }

    /// One request, apart from the socket.
    pub fn route(&mut self, method: &str, path: &str, session: Option<&str>, body: &[u8]) -> Reply {
        let path = path.split('?').next().unwrap_or("");
        if path != "/mcp" && path != "/" {
            return Reply::plain(404);
        }
        match method {
            "POST" => self.post(session, body),
            "DELETE" => match session {
                Some(id) if self.sessions.remove(id).is_some() => {
                    self.order.retain(|s| s != id);
                    Reply::plain(200)
                }
                _ => Reply::plain(404),
            },
            "GET" => Reply::plain(405),
            _ => Reply::plain(405),
        }
    }

    fn post(&mut self, session: Option<&str>, body: &[u8]) -> Reply {
        let parsed: Value = match serde_json::from_slice(body) {
            Ok(v) => v,
            Err(e) => return Reply { status: 400, body: Some(rpc_error(&Value::Null, -32700, &format!("读不懂：{e}")).to_string()), session: None, asked: "?".into() },
        };
        let batch = parsed.is_array();
        let msgs: Vec<Value> = if batch { parsed.as_array().cloned().unwrap_or_default() } else { vec![parsed] };
        let asked = msgs.iter().map(asked).collect::<Vec<_>>().join(" ");
        let opens = msgs.iter().any(|m| m["method"] == "initialize");
        let mut made = None;
        if opens {
            let id = new_id();
            if self.order.len() >= SESSIONS {
                if let Some(old) = self.order.pop_front() {
                    self.sessions.remove(&old);
                }
            }
            self.sessions.insert(id.clone(), Server::new(self.root.clone()));
            self.order.push_back(id.clone());
            made = Some(id);
        }
        let key = made.as_deref().or(session);
        let server = match key {
            Some(id) => match self.sessions.get_mut(id) {
                Some(s) => s,
                None => return Reply { status: 404, body: Some(rpc_error(&Value::Null, -32001, "会话不在了：重新 initialize。").to_string()), session: None, asked },
            },
            None => &mut self.shared,
        };
        let replies: Vec<Value> = msgs.iter().filter_map(|m| server.handle(m)).collect();
        let body = match (batch, replies.len()) {
            (_, 0) => None,
            (false, _) => Some(replies[0].to_string()),
            (true, _) => Some(Value::Array(replies).to_string()),
        };
        Reply { status: if body.is_some() { 200 } else { 202 }, body, session: made, asked }
    }
}

/// P4 serves made-up data only: `POMELO_DATA_DIR` set, and not the installed app's folder.
pub fn scratch_only(root: &Path) -> Result<(), String> {
    let real = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support/Pomelo OS"));
    if std::env::var_os(crate::paths::DATA_DIR_ENV).is_none() || real.is_some_and(|r| r == root) {
        return Err(format!("HTTP 还没有登录，只给临时数据：设 {} 指一个临时文件夹。", crate::paths::DATA_DIR_ENV));
    }
    Ok(())
}

fn header<'a>(req: &'a tiny_http::Request, name: &str) -> Option<&'a str> {
    req.headers().iter().find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name)).map(|h| h.value.as_str())
}

/// Serves until the process ends; the address it listens on is the first stderr line.
pub fn serve(root: PathBuf, addr: &str) -> Result<(), String> {
    scratch_only(&root)?;
    let server = tiny_http::Server::http(addr).map_err(|e| format!("{addr} 开不了：{e}"))?;
    let at = server.server_addr().to_ip().map(|a| a.to_string()).unwrap_or_else(|| addr.to_string());
    eprintln!("pomelo-mcp http://{at}/mcp · {}", root.display());
    let mut http = Http::new(root);
    for mut req in server.incoming_requests() {
        let method = req.method().as_str().to_string();
        let url = req.url().to_string();
        let mut body = Vec::new();
        let too_big = req.as_reader().take(BODY_MAX + 1).read_to_end(&mut body).map_or(true, |n| n as u64 > BODY_MAX);
        let session = header(&req, SESSION_HEADER).map(str::to_string);
        let reply = if too_big { Reply::plain(413) } else { http.route(&method, &url, session.as_deref(), &body) };
        let names: Vec<String> = req.headers().iter().map(|h| h.field.as_str().as_str().to_ascii_lowercase()).collect();
        eprintln!(
            "{} {method} {url} · {} · ua={} · proto={} · session={} · [{}] → {}",
            chrono_now(),
            reply.asked,
            header(&req, "User-Agent").unwrap_or("-"),
            header(&req, "MCP-Protocol-Version").unwrap_or("-"),
            session.as_deref().map_or("-", |s| &s[..s.len().min(8)]),
            names.join(","),
            reply.status
        );
        let mut res = tiny_http::Response::from_string(reply.body.unwrap_or_default()).with_status_code(reply.status);
        if reply.status == 200 {
            res.add_header(tiny_http::Header::from_bytes(&b"Content-Type"[..], &b"application/json"[..]).expect("ascii"));
        }
        if let Some(id) = reply.session {
            res.add_header(tiny_http::Header::from_bytes(SESSION_HEADER.as_bytes(), id.as_bytes()).expect("ascii"));
        }
        if reply.status == 405 {
            res.add_header(tiny_http::Header::from_bytes(&b"Allow"[..], &b"POST, DELETE"[..]).expect("ascii"));
        }
        let _ = req.respond(res);
    }
    Ok(())
}

/// The time of day for stderr (UTC: no clock crate).
fn chrono_now() -> String {
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) % 86_400;
    format!("{:02}:{:02}:{:02}Z", s / 3600, s / 60 % 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn post(h: &mut Http, session: Option<&str>, msg: Value) -> Reply {
        h.route("POST", "/mcp", session, msg.to_string().as_bytes())
    }

    #[test]
    fn sessions_over_http() {
        let dir = std::env::temp_dir().join(format!("pomelo-test-{}-mcp-http", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        crate::mcp::sample(&dir, true).unwrap();
        let mut h = Http::new(dir.clone());

        let r = post(&mut h, None, json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "clientInfo": { "name": "Muse", "version": "1" } } }));
        assert_eq!(r.status, 200);
        assert_eq!(r.asked, "initialize(Muse 1, 2025-06-18)");
        let id = r.session.clone().unwrap();
        assert_eq!(id.len(), 32);
        let v: Value = serde_json::from_str(r.body.as_deref().unwrap()).unwrap();
        assert_eq!(v["result"]["serverInfo"]["name"], "pomelo");

        // a notification: 202, nothing back
        let r = post(&mut h, Some(&id), json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        assert_eq!((r.status, r.body.is_none()), (202, true));

        // search, then read [1] in the same session; another session hasn't searched
        let r = post(&mut h, Some(&id), json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "pomelo_search", "arguments": { "query": "开题报告" } } }));
        assert!(r.body.as_deref().unwrap().contains("交开题报告"), "{r:?}");
        let read = json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "pomelo_read", "arguments": { "n": 1 } } });
        let r = post(&mut h, Some(&id), read.clone());
        let v: Value = serde_json::from_str(r.body.as_deref().unwrap()).unwrap();
        assert_eq!(v["result"]["isError"], false, "{v}");
        let other = post(&mut h, None, json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} })).session.unwrap();
        let v: Value = serde_json::from_str(post(&mut h, Some(&other), read).body.as_deref().unwrap()).unwrap();
        assert_eq!(v["result"]["isError"], true, "{v}");

        // a batch; an unknown session; GET; another path; DELETE ends it
        let r = post(&mut h, Some(&id), json!([{ "jsonrpc": "2.0", "id": 4, "method": "ping" }, { "jsonrpc": "2.0", "method": "notifications/cancelled" }]));
        assert_eq!(serde_json::from_str::<Value>(r.body.as_deref().unwrap()).unwrap().as_array().unwrap().len(), 1);
        assert_eq!(post(&mut h, Some("nope"), json!({ "jsonrpc": "2.0", "id": 5, "method": "ping" })).status, 404);
        assert_eq!(h.route("GET", "/mcp", Some(&id), b"").status, 405);
        assert_eq!(h.route("POST", "/.well-known/oauth-protected-resource", None, b"").status, 404);
        assert_eq!(h.route("POST", "/mcp", None, b"{").status, 400);
        assert_eq!(h.route("DELETE", "/mcp", Some(&id), b"").status, 200);
        assert_eq!(post(&mut h, Some(&id), json!({ "jsonrpc": "2.0", "id": 6, "method": "ping" })).status, 404);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
