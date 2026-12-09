//! 只读 MCP over HTTP (2.1 P4–P5): the same `Server` as stdio, as MCP's Streamable HTTP, behind the sign-in of
//! `oauth.rs`. Served by Pomelo for Muse (`remote.rs`, through the tunnel), or by `pomelo-mcp --http [addr]` on a
//! scratch folder (made-up data, sign-ins approved at once; `scratch_only`) for trying a client.
//! - `/mcp` (`/` too) needs `Authorization: Bearer <access token>`; without one → 401 and `WWW-Authenticate` pointing at
//!   the resource metadata, which is how a client finds the sign-in. POST a JSON-RPC message (or an array) →
//!   `application/json` (no SSE: nothing is ever pushed); notifications / responses only → 202. GET → 405; DELETE ends
//!   the session.
//! - Sessions: `initialize` makes one (`Mcp-Session-Id`, random), its own `Server` (pomelo_read's numbers); an unknown id
//!   → 404 (the client initializes again); no id → one shared session (lenient clients). At most `SESSIONS`, oldest out.
//! - The sign-in's paths: `/.well-known/oauth-protected-resource`, `/.well-known/oauth-authorization-server` (and
//!   `openid-configuration`), `/register`, `/authorize` (+ `/authorize/status`), `/token`. Its addresses are built from
//!   the request (`X-Forwarded-Proto` + `Host`: the tunnel's name for it).
//! - The scratch server tells each request on stderr (method, path, headers' names, user agent, RPC methods / tools,
//!   status; no data, no header values but those).

use super::oauth::{self, Auth};
use super::{rpc_error, Server};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::path::{Path, PathBuf};

pub const DEFAULT_ADDR: &str = "127.0.0.1:8765";
const SESSIONS: usize = 32;
const BODY_MAX: u64 = 1 << 20;
const SESSION_HEADER: &str = "Mcp-Session-Id";

/// A request, apart from the socket.
#[derive(Debug, Default)]
pub struct Req {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Req {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    /// `https://mcp.example.com` as the client reached it.
    fn base(&self) -> String {
        let proto = self.header("X-Forwarded-Proto").unwrap_or("http");
        format!("{proto}://{}", self.header("Host").unwrap_or("127.0.0.1"))
    }
}

/// What a request gets back.
#[derive(Debug)]
pub struct Reply {
    pub status: u16,
    pub body: Option<String>,
    pub content_type: &'static str,
    pub headers: Vec<(&'static str, String)>,
    /// What the RPC asked for (stderr).
    pub asked: String,
}

impl Reply {
    fn plain(status: u16) -> Reply {
        Reply { status, body: None, content_type: "application/json", headers: vec![], asked: String::new() }
    }
    fn json(status: u16, v: &Value) -> Reply {
        Reply { body: Some(v.to_string()), ..Reply::plain(status) }
    }
    fn html(status: u16, page: String) -> Reply {
        Reply { body: Some(page), content_type: "text/html; charset=utf-8", ..Reply::plain(status) }
    }
    fn header(mut self, k: &'static str, v: String) -> Reply {
        self.headers.push((k, v));
        self
    }
    pub fn session(&self) -> Option<&str> {
        self.headers.iter().find(|(k, _)| *k == SESSION_HEADER).map(|(_, v)| v.as_str())
    }
}

/// The sessions and the sign-in of one HTTP server.
pub struct Http {
    root: PathBuf,
    sessions: HashMap<String, Server>,
    order: VecDeque<String>,
    shared: Server,
    pub auth: Auth,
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
    pub fn new(root: PathBuf, auth: Auth) -> Http {
        Http { shared: Server::remote(root.clone()), root, sessions: HashMap::new(), order: VecDeque::new(), auth }
    }

    pub fn route(&mut self, req: &Req) -> Reply {
        let (path, query) = req.url.split_once('?').unwrap_or((&req.url, ""));
        let base = req.base();
        let get = req.method == "GET";
        match path {
            p if get && p.starts_with("/.well-known/oauth-protected-resource") => Reply::json(200, &Auth::resource_metadata(&base)),
            p if get && (p.starts_with("/.well-known/oauth-authorization-server") || p.starts_with("/.well-known/openid-configuration")) => Reply::json(200, &Auth::server_metadata(&base)),
            "/register" if req.method == "POST" => {
                let (s, v) = self.auth.register(&req.body);
                Reply::json(s, &v)
            }
            "/authorize" if get => match self.auth.authorize(query) {
                Ok(id) => Reply::html(200, oauth::wait_page(&id)).header("Cache-Control", "no-store".into()),
                Err(e) => Reply::html(400, oauth::message_page(&e)),
            },
            "/authorize/status" if get => {
                let id = oauth::form(query).remove("id").unwrap_or_default();
                Reply::json(200, &self.auth.status(&id)).header("Cache-Control", "no-store".into())
            }
            "/token" if req.method == "POST" => {
                let (s, v) = self.auth.token(&req.body);
                Reply::json(s, &v).header("Cache-Control", "no-store".into())
            }
            "/mcp" | "/" => {
                let token = req.header("Authorization").and_then(|a| a.strip_prefix("Bearer ").or_else(|| a.strip_prefix("bearer "))).map(str::trim);
                if !token.is_some_and(|t| self.auth.check(t)) {
                    let error = if token.is_some() { ", error=\"invalid_token\"" } else { "" };
                    return Reply::json(401, &json!({ "error": "unauthorized" })).header("WWW-Authenticate", format!("Bearer resource_metadata=\"{base}/.well-known/oauth-protected-resource\"{error}"));
                }
                self.mcp(req)
            }
            _ => Reply::plain(404),
        }
    }

    fn mcp(&mut self, req: &Req) -> Reply {
        let session = req.header(SESSION_HEADER);
        match req.method.as_str() {
            "POST" => self.post(session, &req.body),
            "DELETE" => match session {
                Some(id) if self.sessions.remove(id).is_some() => {
                    self.order.retain(|s| s != id);
                    Reply::plain(200)
                }
                _ => Reply::plain(404),
            },
            _ => Reply::plain(405).header("Allow", "POST, DELETE".into()),
        }
    }

    fn post(&mut self, session: Option<&str>, body: &[u8]) -> Reply {
        let parsed: Value = match serde_json::from_slice(body) {
            Ok(v) => v,
            Err(e) => return Reply { asked: "?".into(), ..Reply::json(400, &rpc_error(&Value::Null, -32700, &format!("读不懂：{e}"))) },
        };
        let batch = parsed.is_array();
        let msgs: Vec<Value> = if batch { parsed.as_array().cloned().unwrap_or_default() } else { vec![parsed] };
        let asked = msgs.iter().map(asked).collect::<Vec<_>>().join(" ");
        let mut made = None;
        if msgs.iter().any(|m| m["method"] == "initialize") {
            let id = oauth::random()[..32].to_string();
            if self.order.len() >= SESSIONS {
                if let Some(old) = self.order.pop_front() {
                    self.sessions.remove(&old);
                }
            }
            self.sessions.insert(id.clone(), Server::remote(self.root.clone()));
            self.order.push_back(id.clone());
            made = Some(id);
        }
        let server = match made.as_deref().or(session) {
            Some(id) => match self.sessions.get_mut(id) {
                Some(s) => s,
                None => return Reply { asked, ..Reply::json(404, &rpc_error(&Value::Null, -32001, "会话不在了：重新 initialize。")) },
            },
            None => &mut self.shared,
        };
        let replies: Vec<Value> = msgs.iter().filter_map(|m| server.handle(m)).collect();
        let mut reply = match (batch, replies.len()) {
            (_, 0) => Reply::plain(202),
            (false, _) => Reply::json(200, &replies[0]),
            (true, _) => Reply::json(200, &Value::Array(replies)),
        };
        reply.asked = asked;
        if let Some(id) = made {
            reply = reply.header(SESSION_HEADER, id);
        }
        reply
    }
}

/// The scratch server serves made-up data only: `POMELO_DATA_DIR` set, and not the installed app's folder.
pub fn scratch_only(root: &Path) -> Result<(), String> {
    let real = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support/Pomelo OS"));
    if std::env::var_os(crate::paths::DATA_DIR_ENV).is_none() || real.is_some_and(|r| r == root) {
        return Err(format!("pomelo-mcp --http 只给临时数据：设 {} 指一个临时文件夹（柚儿园自己的在手册「MCP」里给 Muse 开）。", crate::paths::DATA_DIR_ENV));
    }
    Ok(())
}

/// A request read off the socket (None: too big, answered 413).
pub fn read(req: &mut tiny_http::Request) -> Option<Req> {
    let mut body = Vec::new();
    let too_big = req.as_reader().take(BODY_MAX + 1).read_to_end(&mut body).map_or(true, |n| n as u64 > BODY_MAX);
    if too_big {
        return None;
    }
    let headers = req.headers().iter().map(|h| (h.field.as_str().as_str().to_string(), h.value.as_str().to_string())).collect();
    Some(Req { method: req.method().as_str().to_string(), url: req.url().to_string(), headers, body })
}

pub fn respond(req: tiny_http::Request, reply: Reply) {
    let status = reply.status;
    let mut res = tiny_http::Response::from_string(reply.body.unwrap_or_default()).with_status_code(status);
    if status != 202 && status != 405 {
        res.add_header(tiny_http::Header::from_bytes(&b"Content-Type"[..], reply.content_type.as_bytes()).expect("ascii"));
    }
    for (k, v) in reply.headers {
        if let Ok(h) = tiny_http::Header::from_bytes(k.as_bytes(), v.as_bytes()) {
            res.add_header(h);
        }
    }
    let _ = req.respond(res);
}

/// The scratch server: serves until the process ends; the address it listens on is the first stderr line.
pub fn serve(root: PathBuf, addr: &str) -> Result<(), String> {
    scratch_only(&root)?;
    let server = tiny_http::Server::http(addr).map_err(|e| format!("{addr} 开不了：{e}"))?;
    let at = server.server_addr().to_ip().map(|a| a.to_string()).unwrap_or_else(|| addr.to_string());
    eprintln!("pomelo-mcp http://{at}/mcp · {}", root.display());
    let mut http = Http::new(root, Auth::new(oauth::Saved::default(), true));
    for mut raw in server.incoming_requests() {
        let Some(req) = read(&mut raw) else {
            respond(raw, Reply::plain(413));
            continue;
        };
        let reply = http.route(&req);
        let names: Vec<String> = req.headers.iter().map(|(k, _)| k.to_ascii_lowercase()).collect();
        eprintln!(
            "{} {} {} · {} · ua={} · proto={} · auth={} · session={} · [{}] → {}",
            clock(),
            req.method,
            req.url.split('?').next().unwrap_or(""),
            reply.asked,
            req.header("User-Agent").unwrap_or("-"),
            req.header("MCP-Protocol-Version").unwrap_or("-"),
            if req.header("Authorization").is_some() { "yes" } else { "-" },
            req.header(SESSION_HEADER).map_or("-", |s| &s[..s.len().min(8)]),
            names.join(","),
            reply.status
        );
        respond(raw, reply);
    }
    Ok(())
}

/// The time of day for stderr (UTC: no clock crate).
fn clock() -> String {
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) % 86_400;
    format!("{:02}:{:02}:{:02}Z", s / 3600, s / 60 % 60, s % 60)
}

/// A client's whole way in, as a test drives it: register, authorize (approved at once), token → the access token.
#[doc(hidden)]
pub fn sign_in_for_tests(h: &mut Http) -> String {
    let req = |method: &str, url: &str, body: &str| Req { method: method.into(), url: url.into(), headers: vec![("Host".into(), "mcp.test".into()), ("X-Forwarded-Proto".into(), "https".into())], body: body.as_bytes().to_vec() };
    let r = h.route(&req("POST", "/register", r#"{"client_name":"Muse","redirect_uris":["https://muse.example/cb"]}"#));
    let client = serde_json::from_str::<Value>(r.body.as_deref().unwrap()).unwrap()["client_id"].as_str().unwrap().to_string();
    let verifier = "verifier-0123456789-0123456789-0123456789-abc";
    let r = h.route(&req("GET", &format!("/authorize?response_type=code&client_id={client}&code_challenge={}&code_challenge_method=S256&state=s", oauth::s256(verifier)), ""));
    let page = r.body.unwrap();
    let id = page.split("const id=\"").nth(1).unwrap().split('"').next().unwrap().to_string();
    let r = h.route(&req("GET", &format!("/authorize/status?id={id}"), ""));
    let to = serde_json::from_str::<Value>(r.body.as_deref().unwrap()).unwrap()["to"].as_str().unwrap().to_string();
    let code = oauth::form(to.split_once('?').unwrap().1)["code"].clone();
    let r = h.route(&req("POST", "/token", &format!("grant_type=authorization_code&code={code}&client_id={client}&code_verifier={verifier}")));
    serde_json::from_str::<Value>(r.body.as_deref().unwrap()).unwrap()["access_token"].as_str().unwrap().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(method: &str, url: &str, headers: &[(&str, &str)], body: &str) -> Req {
        let mut h: Vec<(String, String)> = vec![("Host".into(), "mcp.test".into()), ("X-Forwarded-Proto".into(), "https".into())];
        h.extend(headers.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        Req { method: method.into(), url: url.into(), headers: h, body: body.as_bytes().to_vec() }
    }

    #[test]
    fn signs_in_then_reads_in_sessions() {
        let dir = std::env::temp_dir().join(format!("pomelo-test-{}-mcp-http", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        crate::mcp::sample(&dir, true).unwrap();
        let mut h = Http::new(dir.clone(), Auth::new(oauth::Saved::default(), true));

        // no token: 401 pointing at the metadata, which points at the sign-in
        let r = h.route(&req("POST", "/mcp", &[], r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#));
        assert_eq!(r.status, 401);
        assert_eq!(r.headers[0].1, "Bearer resource_metadata=\"https://mcp.test/.well-known/oauth-protected-resource\"");
        let r = h.route(&req("GET", "/.well-known/oauth-protected-resource/mcp", &[], ""));
        assert_eq!(serde_json::from_str::<Value>(r.body.as_deref().unwrap()).unwrap()["authorization_servers"][0], "https://mcp.test");
        let r = h.route(&req("GET", "/.well-known/oauth-authorization-server", &[], ""));
        assert_eq!(serde_json::from_str::<Value>(r.body.as_deref().unwrap()).unwrap()["token_endpoint"], "https://mcp.test/token");
        assert_eq!(h.route(&req("POST", "/mcp", &[("Authorization", "Bearer nope")], "{}")).status, 401);

        let token = sign_in_for_tests(&mut h);
        let auth = format!("Bearer {token}");
        let call = |h: &mut Http, session: Option<&str>, msg: Value| {
            let mut hs = vec![("Authorization", auth.as_str())];
            if let Some(s) = session {
                hs.push((SESSION_HEADER, s));
            }
            h.route(&req("POST", "/mcp", &hs, &msg.to_string()))
        };
        let r = call(&mut h, None, json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "clientInfo": { "name": "Muse", "version": "1" } } }));
        assert_eq!((r.status, r.asked.as_str()), (200, "initialize(Muse 1, 2025-06-18)"));
        let id = r.session().unwrap().to_string();
        assert_eq!(id.len(), 32);
        let r = call(&mut h, Some(&id), json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        assert_eq!((r.status, r.body.is_none()), (202, true));

        // search, then read [1] in the same session; another session hasn't searched
        let r = call(&mut h, Some(&id), json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "pomelo_search", "arguments": { "query": "开题报告" } } }));
        assert!(r.body.as_deref().unwrap().contains("交开题报告"), "{r:?}");
        let read = json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "pomelo_read", "arguments": { "n": 1 } } });
        let v: Value = serde_json::from_str(call(&mut h, Some(&id), read.clone()).body.as_deref().unwrap()).unwrap();
        assert_eq!(v["result"]["isError"], false, "{v}");
        let other = call(&mut h, None, json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} })).session().unwrap().to_string();
        let v: Value = serde_json::from_str(call(&mut h, Some(&other), read).body.as_deref().unwrap()).unwrap();
        assert_eq!(v["result"]["isError"], true, "{v}");
        // logged as Muse's
        let log = crate::mcp::recent(&dir, 5);
        assert!(log.iter().all(|e| e.via.as_deref() == Some("muse")), "{log:?}");

        // a batch; an unknown session; GET; another path; bad JSON; DELETE ends it
        let r = call(&mut h, Some(&id), json!([{ "jsonrpc": "2.0", "id": 4, "method": "ping" }, { "jsonrpc": "2.0", "method": "notifications/cancelled" }]));
        assert_eq!(serde_json::from_str::<Value>(r.body.as_deref().unwrap()).unwrap().as_array().unwrap().len(), 1);
        assert_eq!(call(&mut h, Some("nope"), json!({ "jsonrpc": "2.0", "id": 5, "method": "ping" })).status, 404);
        assert_eq!(h.route(&req("GET", "/mcp", &[("Authorization", &auth)], "")).status, 405);
        assert_eq!(h.route(&req("GET", "/elsewhere", &[], "")).status, 404);
        assert_eq!(h.route(&req("POST", "/mcp", &[("Authorization", &auth)], "{")).status, 400);
        assert_eq!(h.route(&req("DELETE", "/mcp", &[("Authorization", &auth), (SESSION_HEADER, &id)], "")).status, 200);
        assert_eq!(call(&mut h, Some(&id), json!({ "jsonrpc": "2.0", "id": 6, "method": "ping" })).status, 404);

        // Muse's switch off: it says so (the Agents' switch is another)
        let youzi = crate::youzi::store::open(&dir.join("youzi.db"), &dir.join("backups")).unwrap();
        crate::youzi::store::pref_set(&youzi, crate::mcp::REMOTE, &false).unwrap();
        let r = call(&mut h, None, json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": { "name": "pomelo_days", "arguments": { "view": "list" } } }));
        assert!(r.body.as_deref().unwrap().contains("没给 Muse 开"), "{r:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
