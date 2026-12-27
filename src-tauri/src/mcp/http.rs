//! Pomelo's MCP over HTTP (2.1 P4–P5): the same `Server` as stdio (with a `Desk`: it writes too, write.rs), as MCP's Streamable HTTP, behind the sign-in of
//! `oauth.rs`. Served by Pomelo for Muse (`remote.rs`, through the tunnel), or by `pomelo-mcp --http [addr]` on a
//! scratch folder (made-up data, sign-ins approved at once; `scratch_only`) for trying a client.
//! - First, every request: `Host` must be one this server answers as (`Guard`: the 域名, 127.0.0.1 / localhost on its
//!   port, a quick tunnel's trycloudflare.com when allowed); an `Origin`, if sent, must be that same host — else 403
//!   (DNS rebinding: a web page on this Mac can't reach the sign-in). The addresses in the metadata are built from that
//!   checked host (https but for this Mac), never from `X-Forwarded-*`.
//! - `/mcp` (`/` too) needs `Authorization: Bearer <access token>`; without one → 401 and `WWW-Authenticate` pointing at
//!   the resource metadata, which is how a client finds the sign-in. POST a JSON-RPC message (or an array) →
//!   `application/json` (no SSE: nothing is ever pushed); notifications / responses only → 202. GET → 405; DELETE ends
//!   the session.
//! - Sessions: `initialize` makes one (`Mcp-Session-Id`, random) for that grant, its own `Server` (pomelo_read's
//!   numbers); an unknown id or another grant's → 404 (the client initializes again); no id → one shared session
//!   (lenient clients). At most `SESSIONS`, oldest out.
//! - Locks: `route` takes `&self`; the sign-in (`auth`) is locked only for its own step, a tool call only locks its
//!   session, so a slow read holds up neither the sign-in nor Pomelo's window (`remote.rs` serves each request on its
//!   own short thread).
//! - The sign-in's paths: `/.well-known/oauth-protected-resource`, `/.well-known/oauth-authorization-server` (and
//!   `openid-configuration`), `/register`, `/authorize` (+ `/authorize/status`, with the cookie `/authorize` set),
//!   `/token`.
//! - The scratch server tells each request on stderr (method, path, headers' names, user agent, RPC methods / tools,
//!   status; no data, no header values but those).

use super::oauth::{self, Auth};
use super::write::{Desk, Plain};
use super::{rpc_error, Server};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

/// The scratch server's address (not the real app's port: a cloudflared left running never reaches it).
pub const DEFAULT_ADDR: &str = "127.0.0.1:8767";
const SESSIONS: usize = 32;
pub const BODY_MAX: u64 = 1 << 20;
const SESSION_HEADER: &str = "Mcp-Session-Id";

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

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
}

/// The hosts a server answers as.
#[derive(Debug, Clone, Default)]
pub struct Guard {
    /// `mcp.example.com`, `127.0.0.1:8765`… (lowercase, port when not the default).
    pub hosts: Vec<String>,
    /// Any `*.trycloudflare.com` (a quick tunnel's address isn't known before it starts).
    pub quick: bool,
}

impl Guard {
    /// The 域名 (if any) and this Mac on `port`.
    pub fn new(domain: Option<&str>, port: u16, quick: bool) -> Guard {
        let mut hosts: Vec<String> = domain.into_iter().map(str::to_string).collect();
        hosts.extend([format!("127.0.0.1:{port}"), format!("localhost:{port}")]);
        Guard { hosts, quick }
    }

    /// The request's checked host (None: refused).
    fn host(&self, req: &Req) -> Option<String> {
        let host = req.header("Host")?.trim().to_ascii_lowercase();
        let ok = self.hosts.iter().any(|h| *h == host) || self.quick && host.ends_with(".trycloudflare.com") && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
        if !ok {
            return None;
        }
        match req.header("Origin") {
            None => Some(host),
            Some(o) => [format!("https://{host}"), format!("http://{host}")].contains(&o.trim().to_ascii_lowercase()).then_some(host),
        }
    }
}

fn local(host: &str) -> bool {
    let bare = host.rsplit_once(':').map_or(host, |(h, _)| h);
    ["127.0.0.1", "localhost", "[::1]"].contains(&bare)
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
    pub fn plain(status: u16) -> Reply {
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

#[derive(Default)]
struct Sessions {
    /// id → (the grant it was made by, its server)
    map: HashMap<String, (String, Arc<Mutex<Server>>)>,
    order: VecDeque<String>,
}

/// The sessions and the sign-in of one HTTP server.
pub struct Http {
    root: PathBuf,
    sessions: Mutex<Sessions>,
    shared: Arc<Mutex<Server>>,
    pub auth: Arc<Mutex<Auth>>,
    /// What its sessions write with (the codes of deletes waiting for a yes are here).
    pub desk: Arc<Desk>,
    guard: Guard,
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
    pub fn new(root: PathBuf, auth: Auth, guard: Guard, desk: Desk) -> Http {
        let desk = Arc::new(desk);
        Http { shared: Arc::new(Mutex::new(Server::remote(root.clone(), desk.clone()))), desk, root, sessions: Mutex::default(), auth: Arc::new(Mutex::new(auth)), guard }
    }

    pub fn route(&self, req: &Req) -> Reply {
        let Some(host) = self.guard.host(req) else { return Reply::plain(403) };
        let base = format!("{}://{host}", if local(&host) { "http" } else { "https" });
        let (path, query) = req.url.split_once('?').unwrap_or((&req.url, ""));
        let get = req.method == "GET";
        let no_store = |r: Reply| r.header("Cache-Control", "no-store".into());
        match path {
            p if get && p.starts_with("/.well-known/oauth-protected-resource") => Reply::json(200, &Auth::resource_metadata(&base)),
            p if get && (p.starts_with("/.well-known/oauth-authorization-server") || p.starts_with("/.well-known/openid-configuration")) => Reply::json(200, &Auth::server_metadata(&base)),
            "/register" if req.method == "POST" => {
                let (s, v) = lock(&self.auth).register(&req.body);
                Reply::json(s, &v)
            }
            "/authorize" if get => {
                let started = lock(&self.auth).authorize(query);
                match started {
                    Ok(w) => {
                        let secure = if local(&host) { "" } else { "; Secure" };
                        no_store(Reply::html(200, oauth::wait_page(&w.id, &w.pair)))
                            .header("Set-Cookie", format!("{}={}; Path=/authorize; Max-Age=600; HttpOnly; SameSite=Lax{secure}", oauth::COOKIE, w.cookie))
                            .header("X-Frame-Options", "DENY".into())
                    }
                    Err((status, e)) => Reply::html(status, oauth::message_page(&e)),
                }
            }
            "/authorize/status" if get => {
                let id = oauth::form(query).remove("id").unwrap_or_default();
                let cookie = req.header("Cookie").and_then(|c| oauth::cookie(c, oauth::COOKIE));
                no_store(Reply::json(200, &lock(&self.auth).status(&id, cookie.as_deref())))
            }
            "/token" if req.method == "POST" => {
                let (s, v) = lock(&self.auth).token(&req.body);
                no_store(Reply::json(s, &v))
            }
            "/mcp" | "/" => {
                let token = req.header("Authorization").and_then(|a| a.strip_prefix("Bearer ").or_else(|| a.strip_prefix("bearer "))).map(str::trim);
                let grant = token.and_then(|t| lock(&self.auth).check(t));
                let Some(grant) = grant else {
                    let error = if token.is_some() { ", error=\"invalid_token\"" } else { "" };
                    return Reply::json(401, &json!({ "error": "unauthorized" })).header("WWW-Authenticate", format!("Bearer resource_metadata=\"{base}/.well-known/oauth-protected-resource\"{error}"));
                };
                self.mcp(req, &grant)
            }
            _ => Reply::plain(404),
        }
    }

    fn mcp(&self, req: &Req, grant: &str) -> Reply {
        let session = req.header(SESSION_HEADER);
        match req.method.as_str() {
            "POST" => self.post(session, grant, &req.body),
            "DELETE" => {
                let mut s = lock(&self.sessions);
                match session {
                    Some(id) if s.map.get(id).is_some_and(|(g, _)| g == grant) => {
                        s.map.remove(id);
                        s.order.retain(|x| x != id);
                        Reply::plain(200)
                    }
                    _ => Reply::plain(404),
                }
            }
            _ => Reply::plain(405).header("Allow", "POST, DELETE".into()),
        }
    }

    fn post(&self, session: Option<&str>, grant: &str, body: &[u8]) -> Reply {
        let parsed: Value = match serde_json::from_slice(body) {
            Ok(v) => v,
            Err(e) => return Reply { asked: "?".into(), ..Reply::json(400, &rpc_error(&Value::Null, -32700, &format!("读不懂：{e}"))) },
        };
        let batch = parsed.is_array();
        let msgs: Vec<Value> = if batch { parsed.as_array().cloned().unwrap_or_default() } else { vec![parsed] };
        let asked = msgs.iter().map(asked).collect::<Vec<_>>().join(" ");
        let mut made = None;
        let server = {
            let mut s = lock(&self.sessions);
            if msgs.iter().any(|m| m["method"] == "initialize") {
                let id = oauth::random()[..32].to_string();
                if s.order.len() >= SESSIONS {
                    if let Some(old) = s.order.pop_front() {
                        s.map.remove(&old);
                    }
                }
                s.map.insert(id.clone(), (grant.to_string(), Arc::new(Mutex::new(Server::remote(self.root.clone(), self.desk.clone())))));
                s.order.push_back(id.clone());
                made = Some(id);
            }
            match made.as_deref().or(session) {
                Some(id) => match s.map.get(id).filter(|(g, _)| g == grant) {
                    Some((_, server)) => server.clone(),
                    None => return Reply { asked, ..Reply::json(404, &rpc_error(&Value::Null, -32001, "会话不在了：重新 initialize。")) },
                },
                None => self.shared.clone(),
            }
        };
        let replies: Vec<Value> = {
            let mut server = lock(&server);
            let server = server.for_grant(grant);
            msgs.iter().filter_map(|m| server.handle(m)).collect()
        };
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
        return Err(format!("pomelo-mcp --http 只给临时数据：设 {} 指一个临时文件夹（柚儿园自己的在手册「服务」里开云端 MCP）。", crate::paths::DATA_DIR_ENV));
    }
    Ok(())
}

/// A request read off the socket (None: too big, answered 413). A body said to be too big isn't read.
pub fn read(req: &mut tiny_http::Request) -> Option<Req> {
    if req.body_length().is_some_and(|n| n as u64 > BODY_MAX) {
        return None;
    }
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
    let port = server.server_addr().to_ip().map_or(0, |a| a.port());
    let desk = Desk::new(Plain::new(crate::paths::DataPaths::new(root.clone()).db));
    let http = Http::new(root, Auth::new(oauth::Saved::default(), true), Guard::new(None, port, true), desk);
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

/// A client's whole way in, as a test drives it (Host `mcp.test`; the window opened first): register, authorize,
/// 允许 (unless approved at once), the status with its cookie, token → the access token.
#[doc(hidden)]
pub fn sign_in_for_tests(h: &Http) -> String {
    let req = |method: &str, url: &str, cookie: Option<&str>, body: &str| {
        let mut headers = vec![("Host".to_string(), "mcp.test".to_string())];
        if let Some(c) = cookie {
            headers.push(("Cookie".into(), c.into()));
        }
        Req { method: method.into(), url: url.into(), headers, body: body.as_bytes().to_vec() }
    };
    lock(&h.auth).open();
    let r = h.route(&req("POST", "/register", None, r#"{"client_name":"Muse","redirect_uris":["https://agent.meta.ai/api/hatch/oauth/callback"]}"#));
    let client = serde_json::from_str::<Value>(r.body.as_deref().unwrap()).unwrap()["client_id"].as_str().unwrap().to_string();
    let verifier = "verifier-0123456789-0123456789-0123456789-abc";
    let r = h.route(&req("GET", &format!("/authorize?response_type=code&client_id={client}&code_challenge={}&code_challenge_method=S256&state=s", oauth::s256(verifier)), None, ""));
    let cookie = r.headers.iter().find(|(k, _)| *k == "Set-Cookie").unwrap().1.split(';').next().unwrap().to_string();
    let page = r.body.unwrap();
    let id = page.split("const id=\"").nth(1).unwrap().split('"').next().unwrap().to_string();
    for ask in lock(&h.auth).asks() {
        lock(&h.auth).answer(&ask.id, true);
    }
    let r = h.route(&req("GET", &format!("/authorize/status?id={id}"), Some(&cookie), ""));
    let to = serde_json::from_str::<Value>(r.body.as_deref().unwrap()).unwrap()["to"].as_str().unwrap().to_string();
    let code = oauth::form(to.split_once('?').unwrap().1)["code"].clone();
    let r = h.route(&req("POST", "/token", None, &format!("grant_type=authorization_code&code={code}&client_id={client}&code_verifier={verifier}")));
    serde_json::from_str::<Value>(r.body.as_deref().unwrap()).unwrap()["access_token"].as_str().unwrap().to_string()
}

#[cfg(test)]
mod tests;
